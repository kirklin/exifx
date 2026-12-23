// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the database.

use super::*;
use super::names::{region_code, subregion_code};
use crate::sys::time;
use crate::value::num;
use std::io::Write;

/// Names of the places in the database by their code.
#[derive(Default)]
pub(super) struct Names {
    /// Codes of the countries by their name
    pub countries: FxHashMap<Str, Str>,
    pub regions: FxHashMap<Str, Str>,
    pub subregions: FxHashMap<Str, Str>,
}

/// A file that is written. An error isn't reported before the end.
pub(super) struct Output {
    file: BufWriter<File>,
    pub size: u64,
    error: Option<io::Error>,
}

impl Output {
    pub fn new(file: BufWriter<File>) -> Output {
        Output { file, size: 0, error: None }
    }

    pub fn write(&mut self, data: impl AsRef<[u8]>) {
        let data = data.as_ref();
        self.size += data.len() as u64;
        if let Err(e) = self.file.write_all(data) {
            self.error.get_or_insert(e);
        }
    }

    /// End of a section of the database.
    fn end_section(&mut self, number: u8) {
        self.write([0, 0, 0, 0, number, b'\n']);
    }

    /// Close the file. Returns its size.
    pub fn close(mut self, name: &[u8], errors: &mut Errors) -> Step<u64> {
        let result = self.error.take().map_or_else(|| self.file.flush(), Err);
        match errors.note(result) {
            Some(()) => Ok(self.size),
            None => errors.die(strcat!["Error writing ", name, "\n"]),
        }
    }
}

/// The time zones in the order of their index in the database.
#[derive(Default)]
struct TimeZones {
    names: Vec<Str>,
    index: FxHashMap<Str, usize>,
}

impl TimeZones {
    /// The index of a time zone, which is added if it is new. As in ExifTool the first one is added twice,
    /// because its index is 0.
    fn index(&mut self, name: &Str) -> usize {
        if let Some(i) = self.index.get(name).copied().filter(|i| *i != 0) {
            return i;
        }
        let i = self.names.len();
        self.names.push(name.clone());
        self.index.insert(name.clone(), i);
        i
    }
}

impl Builder {
    /// Write the database and the files with other names.
    pub(super) fn write_files(mut self) -> Step {
        let version = self.settings.version.clone();
        let with_names = !self.settings.no_languages;
        let also = if with_names { format!(" and {OUT_NAMES}") } else { String::new() };
        say(strcat!["Writing ", self.out_dir, "/", OUT_FILE, " (version ", version, ")", also, "...\n"]);
        let Some(mut out) = self.out.take().map(Output::new) else { return Ok(()) };
        let t = time::localtime(time::now() as i64);
        let date = format!("{:04}-{:02}-{:02}", t.year + 1900, t.mon + 1, t.mday);
        let min = self.settings.databases.first().map(Database::min_population).unwrap_or_default();
        out.write(strcat!["Geolocation", version, "\t", self.cities.len().to_string(), "\n"]);
        let license = "or greater from geonames.org with a Creative Commons license\n";
        out.write(strcat!["# ", date, " Cities with population ", min, " ", license]);

        let names_file = strcat![self.out_dir, "/", OUT_NAMES];
        let mut other = None;
        if with_names {
            other = self.errors.create(&names_file).map(Output::new);
        } else {
            self.errors.note(std::fs::remove_file(path(&names_file)));
        }
        self.write_cities(&mut out, other.as_mut())?;
        let names_size = match other {
            Some(file) => file.close(&names_file, &mut self.errors)?,
            None => 0,
        };
        let names = self.write_places(&mut out)?;
        let size = out.close(&strcat![self.out_dir, "/", OUT_FILE], &mut self.errors)?;
        let languages_size = self.write_languages(&names)?;
        self.print_sizes(size, names_size, languages_size);
        Ok(())
    }

    /// Write the cities, sorted by their coordinates, and their other names. Then print the features.
    fn write_cities(&mut self, out: &mut Output, mut other: Option<&mut Output>) -> Step {
        let mut zones = TimeZones::default();
        let mut features: BTreeMap<Str, usize> = BTreeMap::new();
        for (coordinates, city) in &self.cities {
            let Some(&country) = self.order.countries.get(&city.country) else {
                warn(strcat!["Unknown country code ", city.country, "\n"]);
                continue;
            };
            let zone = zones.index(&city.time_zone);
            *features.entry(city.feature.clone()).or_default() += 1;
            out.write(coordinates);
            out.write(self.city_codes(city, country, zone));
            out.write(without_commas(&city.name));
            out.write("\n");
            if let Some(other) = &mut other {
                let names: Vec<u8> = city.alternates.iter().map(|b| if *b == b',' { b'\n' } else { *b }).collect();
                other.write(names);
                other.write("\0");
            }
        }
        out.end_section(1);
        if zones.names.len() > 0x1ff {
            return self.errors.die("Too many time zones!\n");
        }
        if self.settings.verbose {
            say("Features kept:\n");
            for (code, count) in features {
                let index = self.features.index(&code).unwrap_or(0);
                say(strcat![format!("{count:6} ({index:2}) "), code, "\n"]);
            }
        }
        self.time_zones = zones.names;
        Ok(())
    }

    /// The numbers for a city that follow its coordinates (see [`crate::formats::geolocation`]).
    fn city_codes(&self, city: &City, country: usize, zone: usize) -> [u8; 8] {
        let index = |order: &FxHashMap<Str, usize>, code: Str| order.get(&code).copied().unwrap_or(0) as u32;
        let region = strcat![city.country, city.region];
        let mut subregion = index(&self.order.subregions, strcat![region, ".", city.subregion]) as u16;
        let region = index(&self.order.regions, region);
        let mut feature = self.features.index(&city.feature).unwrap_or(0) as u8;
        // store high bit of time zone index
        if zone > 255 {
            if self.is_old_version() {
                subregion |= 0x8000;
            } else {
                feature |= 0x80;
            }
        }
        let code = (country as u32) << 24 | population_code(&city.population) | region;
        let ([a, b, c, d], [e, f]) = (code.to_be_bytes(), subregion.to_be_bytes());
        [a, b, c, d, e, f, zone as u8, feature]
    }

    /// Write the names of countries, regions, subregions, time zones and features.
    fn write_places(&mut self, out: &mut Output) -> Step<Names> {
        let mut names = Names::default();
        let mut lines = self.open_needed(COUNTRY_FILE)?;
        while let Some(line) = lines.read() {
            let items = Items::new(&line);
            let (code, name) = (items.get(0), items.get(4));
            if line.starts_with(b"#") || !self.used.countries.contains(&code) {
                continue;
            }
            names.countries.insert(name.clone(), code.clone());
            let name = without_commas(&name);
            out.write(strcat![code, name, "\n"]);
            self.add_place(Kind::Country, &items.get(16), &name, b"");
        }
        out.end_section(2);

        out.write("\n"); // (null region)
        let mut lines = self.open_needed(REGION_FILE)?;
        while let Some(line) = lines.read() {
            let items = Items::chomped(&line);
            let code = region_code(&items.get(0));
            if !self.used.regions.contains(&code) {
                continue;
            }
            names.regions.insert(code.clone(), items.get(1));
            let name = without_commas(&items.get(1));
            out.write(strcat![name, "\n"]);
            self.add_place(Kind::Region, &items.get(3), &name, &code[..2.min(code.len())]);
        }
        out.end_section(3);

        out.write("\n"); // (null subregion)
        let mut lines = self.open_needed(SUBREGION_FILE)?;
        while let Some(line) = lines.read() {
            let items = Items::chomped(&line);
            let code = subregion_code(&items.get(0));
            if !self.used.subregions.contains(&code) {
                continue;
            }
            names.subregions.insert(code.clone(), items.get(1));
            let name = without_commas(&items.get(1));
            out.write(strcat![name, "\n"]);
            let region = code.split(|b| *b == b'.').next().unwrap_or_default();
            self.add_place(Kind::Subregion, &items.get(3), &name, region);
        }
        out.end_section(4);

        for zone in &self.time_zones {
            out.write(strcat![zone, "\n"]);
        }
        out.end_section(5);

        // feature codes and optional names
        for code in &self.features.codes {
            out.write(code);
            if let Some(name) = self.features.names.get(code).filter(|n| n.truthy()) {
                out.write(strcat![" ", name]);
            }
            out.write("\n");
        }
        out.end_section(0);
        Ok(names)
    }

    /// Print the sizes of the files.
    fn print_sizes(&self, database: u64, names: u64, languages: u64) {
        let size = |n: u64| format!("{:8.2} MB", n as f64 / 1e6);
        say("Output file size(s):\n");
        say(format!("{} {OUT_FILE} ({} entries)\n", size(database), self.cities.len()));
        if names != 0 {
            say(format!("{} {OUT_NAMES}\n", size(names)));
        }
        if languages != 0 {
            say(format!("{} {LANGUAGE_DIRECTORY}/*.pm\n", size(languages)));
        }
        if names != 0 || languages != 0 {
            say(format!("{} Total\n", size(database + names + languages)));
        }
    }
}

/// The population in the format of the database: its first two digits and the exponent, in bits 12 to 23.
fn population_code(population: &Str) -> u32 {
    let mut val = num::parse_num(population);
    // (5 is rounded to an even digit, so 34500 would become "3.4e+04")
    let is_multiple = || num::rem(&val, &10.into()).is_some_and(|r| !r.truthy());
    if val.to_num() > 100.0 && is_multiple() {
        val = num::add(&val, &1.into());
    }
    // (a number like "3.5e+04")
    let text = num::fmt_e(val.to_num(), 1, false, false);
    let digit = |i: usize| text.as_bytes().get(i).filter(|b| b.is_ascii_digit()).map_or(0, |b| u32::from(b - b'0'));
    digit(text.len().saturating_sub(1)) << 20 | digit(0) << 16 | digit(2) << 12
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Results of the same expressions in Perl.
    #[test]
    fn populations() {
        for (population, code) in [
            ("0", 0x0),
            ("", 0x0),
            ("7", 0x70000),
            ("100", 0x210000),
            ("150", 0x215000),
            ("34500", 0x435000),
            ("34501", 0x435000),
            ("44500", 0x445000),
            ("999", 0x310000),
            ("9950", 0x410000),
            ("18960744", 0x719000),
            ("12345678901234", 0x312000),
            ("-5", 0x0),
            ("12.5", 0x112000),
        ] {
            assert_eq!(population_code(&population.into()), code, "{population}");
        }
    }
}
