// SPDX-License-Identifier: GPL-3.0-or-later
//! The cities of the databases.

use super::*;
use crate::rx;
use crate::value::{num, Value};

/// Codes that are stored as "Other" in version 1.02.
const NOT_IN_OLD_VERSION: [&str; 3] = ["PPLH", "PPLQ", "PPLW"];

impl Builder {
    /// Read the databases, and determine which countries, regions, subregions and feature codes are used.
    pub(super) fn read_databases(&mut self) -> Step {
        for i in 0..self.settings.databases.len() {
            let file = self.settings.databases[i].file.clone();
            say(strcat!["Reading ", file, "...   0%"]);
            OutFile::stdout().flush();
            let Some(mut lines) = self.errors.open(&file) else {
                return self.errors.die(strcat!["Error opening ", file, "\n"]);
            };
            // (the file exists from now on, so that an older one isn't used by mistake)
            self.out = self.errors.create(&strcat![self.out_dir, "/", OUT_FILE]);
            if self.out.is_none() {
                return self.errors.die(strcat!["Error creating ", OUT_FILE, " in ", self.out_dir, "\n"]);
            }
            self.percent = -1;
            let mut upgraded = false;
            while let Some(line) = lines.read() {
                self.show_progress(lines.position, lines.size);
                upgraded |= self.read_city(i, line);
            }
            say("\x08\x08\x08\x08Done.\n");
            if upgraded {
                warn("Some feature codes not supported by version 1.02, writing as 1.03 instead.\n");
            }
        }
        Ok(())
    }

    /// Remember a line of a database if the city is wanted. Returns true if another version has to be written
    /// because of its feature code.
    ///
    /// The columns are: ID, name, name in ASCII, other names, latitude, longitude, feature class, feature code,
    /// country, other countries, codes of the region and subregions (4), population, elevation (2), time zone,
    /// and date.
    fn read_city(&mut self, database: usize, line: Str) -> bool {
        let items = Items::new(&line);
        let (code, country, region) = (items.get(7), items.get(8), items.get(10));
        if items.len() <= 17 || !rx!(r"^[A-Z]{2}$").is_match(&country) {
            return false;
        }
        let database = &mut self.settings.databases[database];
        if !database.wants(&country, &region, &code, &items.get(14)) {
            return false;
        }
        database.kept.push(line);
        self.places.insert(items.get(0), Place::default());
        self.used.countries.insert(country.clone());
        self.used.regions.insert(strcat![country, region]);
        self.used.subregions.insert(strcat![country, region, ".", items.get(11)]);
        self.add_feature(&code)
    }

    /// Give a new feature code an index. Returns true if this isn't possible in the old version.
    fn add_feature(&mut self, code: &Str) -> bool {
        if self.features.index(code).is_some() || self.features.is_full() {
            return false;
        }
        let is_old = self.is_old_version();
        if is_old {
            if NOT_IN_OLD_VERSION.iter().any(|c| code == *c) {
                return false;
            }
            self.settings.version = NEW_VERSION.into();
        }
        self.features.add(code);
        is_old
    }

    /// Make the entries for all cities, and collect their names in other languages.
    pub(super) fn process_entries(&mut self) {
        for i in 0..self.settings.databases.len() {
            say("Processing database entries...   0%");
            let lines = std::mem::take(&mut self.settings.databases[i].kept);
            let mut done = 0;
            for line in &lines {
                // (duplicates aren't counted here)
                if self.process_city(&Items::new(line)) {
                    done += 1;
                    self.show_progress(done, lines.len() as u64);
                }
            }
            say("\x08\x08\x08\x08Done.\n");
        }
    }

    /// Add a city. Returns false if there is a larger one with the same coordinates.
    fn process_city(&mut self, items: &Items) -> bool {
        let key = coordinates(&items.get(4), &items.get(5));
        let population = items.get(14);
        if let Some(other) = self.cities.get(&key) {
            let order = num::cmp(&Value::Str(other.population.clone()), &Value::Str(population.clone()));
            if order.is_some_and(|o| o.is_ge()) {
                return false;
            }
        }
        let id = items.get(0);
        let city = City {
            name: items.get(1),
            country: items.get(8),
            region: items.get(10),
            subregion: items.get(11),
            population,
            time_zone: items.get(17),
            feature: items.get(7),
            alternates: self.places.get_mut(&id).map(Place::join_alternates).unwrap_or_default(),
        };
        if let Some(place) = self.places.get_mut(&id) {
            place.use_country_language(&city.country);
        }
        self.add_place(Kind::City, &id, &city.name, &strcat![city.country, city.region, ".", city.subregion]);
        self.cities.insert(key, city);
        true
    }
}

impl Place {
    /// All names, sorted and separated by commas.
    fn join_alternates(&mut self) -> Str {
        for name in &mut self.alternates {
            *name = without_commas(name);
        }
        let mut names = self.alternates.clone();
        names.sort();
        names.join(&b',').into()
    }

    /// Use names in Chinese and English for the variants of the language in this country.
    fn use_country_language(&mut self, country: &Str) {
        let (language, variant) = match &country[..] {
            b"TW" => ("zh", "zh-tw"),
            b"CN" => ("zh", "zh-cn"),
            b"CA" => ("en", "en-ca"),
            b"GB" => ("en", "en-gb"),
            _ => return,
        };
        let has_variant = self.names.get(variant.as_bytes()).is_some_and(Str::truthy);
        if let Some(name) = self.names.get(language.as_bytes()).filter(|n| n.truthy() && !has_variant).cloned() {
            self.names.insert(variant.into(), name);
        }
    }

    /// Add the names in other languages if they are different. `code` tells where the place is.
    pub(super) fn add_translations(&self, name: &Str, code: &[u8], translations: &mut Translations) {
        for language in SUPPORTED_LANGUAGES {
            if let Some(other) = self.names.get(language.as_bytes()).filter(|n| n.truthy() && *n != name) {
                let places = translations.entry(language).or_default().entry(name.clone()).or_default();
                places.push(strcat![code, ",", other]);
            }
        }
    }
}

/// The coordinates as they are stored in the database: 20 bits for each. Cities with the same are duplicates.
fn coordinates(latitude: &Str, longitude: &Str) -> [u8; 5] {
    let scale = |val: &Str, max: f64| {
        let n = (num::atof(val) + max) / (2.0 * max) * f64::from(0x10_0000) + 0.5;
        num::to_uv(&Value::Num(n.trunc())) as u32 & 0xf_ffff
    };
    let (latitude, longitude) = (scale(latitude, 90.0), scale(longitude, 180.0));
    let ([_, _, a, b], [_, _, c, d]) = ((latitude >> 4).to_be_bytes(), (longitude >> 4).to_be_bytes());
    [a, b, ((latitude & 15) << 4 | longitude & 15) as u8, c, d]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Results of the same expressions in Perl.
    #[test]
    fn coordinates_in_20_bits() {
        for (latitude, longitude, bytes) in [
            ("0", "0", [0x80, 0x0, 0x0, 0x80, 0x0]),
            ("44.22976", "-76.48098", [0xbe, 0xe7, 0x91, 0x49, 0x9d]),
            ("90", "180", [0x0, 0x0, 0x0, 0x0, 0x0]),
            ("-90", "-180", [0x0, 0x0, 0x0, 0x0, 0x0]),
            ("-100", "500.5", [0xf1, 0xc7, 0x34, 0xe3, 0xe9]),
            ("abc", "1e3", [0x80, 0x0, 0x7, 0x47, 0x1c]),
        ] {
            assert_eq!(coordinates(&latitude.into(), &longitude.into()), bytes, "{latitude} {longitude}");
        }
    }
}
