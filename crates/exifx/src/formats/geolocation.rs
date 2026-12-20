// SPDX-License-Identifier: GPL-3.0-or-later
//! Cities of the world: the nearest city for a position, and the position of a city. Port of
//! `Geolocation.pm`.
//!
//! The database is built in. Another version of `Geolocation.dat` is used if the GeoDir option
//! names a directory that contains one. This directory may also have a file with alternate names
//! (`AltNames.dat`, entries in the same order as in the database, each a list of names separated
//! by newlines and terminated by a null byte) and translations (`GeoLang/LANG.pm`).
//!
//! The database is based on data from geonames.org (Creative Commons license). Its format:
//!
//! ```text
//! Header:
//!     "GeolocationV.VV\tNNNN\n"  (V.VV=version, NNNN=num city entries)
//!     "# <comment>\n"
//! NNNN City entries:
//!   Offset Format   Description
//!      0   int16u - latitude high 16 bits (converted to 0-0x100000 range)
//!      2   int8u  - latitude low 4 bits, longitude low 4 bits
//!      3   int16u - longitude high 16 bits
//!      5   int8u  - index of country in country list
//!      6   int8u  - 0xf0 = population E exponent (in format "N.Fe+0E"), 0x0f = population N digit
//!      7   int16u - 0xf000 = population F digit, 0x0fff = index in region list (admin1)
//!      9   int16u - v1.02: 0x7fff = index in subregion (admin2), 0x8000 = high bit of time zone
//!      9   int16u - v1.03: index in subregion (admin2)
//!     11   int8u  - low byte of time zone index
//!     12   int8u  - 0x3f = feature code index (see below), v1.03: 0x80 = high bit of time zone
//!     13   string - UTF8 City name, terminated by newline
//! "\0\0\0\0\x01"
//! Country entries: 2-character country code, country name, terminated by newline
//! "\0\0\0\0\x02"
//! Region entries: name, terminated by newline
//! "\0\0\0\0\x03"
//! Subregion entries: name, terminated by newline
//! "\0\0\0\0\x04"
//! Time zone entries: name, terminated by newline
//! "\0\0\0\0\x05" (feature codes added in v1.03)
//! Feature codes: code, optional space followed by feature name, then newline
//! "\0\0\0\0\0"
//! ```

use crate::engine::files;
use crate::engine::options::Options;
use crate::engine::ExifTool;
use crate::perl::num::{f64_to_uv, parse_num};
use crate::perl::symtab::{self, Glob};
use crate::perl::{eval, warn, EtPart, HashRef, PStr, Regex, Sv};
use crate::{pdata, psprintf, rx};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

crate::subs! { "Image::ExifTool::Geolocation" =>
    Val ReadDatabase = |_, a| Sv::bool(read_database(&arg(a, 0).to_pstr()));
    Val ReadAltNames = |_, _| Sv::bool(read_alt_names());
    Val SortDatabase = |_, a| Sv::from(i64::from(sort_database(&arg(a, 0).to_pstr())));
    Val AddEntry = |_, a| Sv::from(i64::from(add_entry(a)));
    List GetEntry = |_, a| match usize::try_from(arg(a, 0).to_int()) {
        Ok(n) => get_entry(n, &arg(a, 1).to_pstr(), arg(a, 2).truthy()).map_or_else(Vec::new, Entry::into_list),
        Err(_) => Vec::new(),
    };
    Val GetAltNames = |_, a| match usize::try_from(arg(a, 0).to_int()) {
        Ok(n) => get_alt_names(n, arg(a, 1).truthy()).into(),
        Err(_) => "".into(),
    };
    List Geolocate = |et, a| match geolocate(&arg(a, 0).to_pstr(), &SearchOptions::from_hash(et, &arg(a, 1))) {
        Some(found) => found.into_list(),
        None => Vec::new(),
    };
}

fn arg(args: &[Sv], i: usize) -> Sv {
    args.get(i).cloned().unwrap_or_default()
}

/// `Geolocation.dat` of the ExifTool distribution.
static BUILT_IN: &[u8] = include_bytes!("../../data/Geolocation.dat");

const PI: f64 = 3.1415926536;
/// Radius of the earth in km.
const EARTH_RADIUS: f64 = 6371.0;
/// Latitudes and longitudes in the database are multiples of 1/0x100000 of their range.
const UNITS: f64 = 1_048_576.0;
/// Length of the binary data at the start of the entry of a city.
const HEADER_LEN: usize = 13;

/// List of names that are referred to by their number.
#[derive(Default)]
struct Names {
    list: Vec<PStr>,
    /// Numbers by lower-case name (made when first needed).
    index: FxHashMap<Vec<u8>, usize>,
}

impl Names {
    fn get(&self, i: usize) -> &[u8] {
        self.list.get(i).map_or(&[], |n| n)
    }

    /// Make the lookup, using part of the names only if a length is given.
    fn make_index(&mut self, len: Option<usize>) {
        let key = |n: &PStr| n[..len.unwrap_or(n.len()).min(n.len())].to_ascii_lowercase();
        self.index = self.list.iter().enumerate().map(|(i, n)| (key(n), i)).collect();
    }

    fn find(&self, name: &[u8]) -> Option<usize> {
        self.index.get(&name.to_ascii_lowercase()).copied()
    }

    /// Add an entry, returning its number.
    fn add(&mut self, key: &[u8], entry: PStr) -> usize {
        let n = self.list.len();
        self.list.push(entry);
        self.index.insert(key.to_ascii_lowercase(), n);
        n
    }
}

/// Order of the entries for `sort_order`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Order {
    #[default]
    Latitude,
    City,
    Country,
    /// Entries have been added since the database was sorted.
    Unknown,
}

/// The cities found last. The search by name takes long, and the same city is often asked for
/// again, for the next file.
#[derive(Default)]
struct LastMatches {
    /// Arguments of this search.
    args: Option<Vec<u8>>,
    /// Numbers and population codes of the cities.
    found: Vec<(usize, PStr)>,
    /// Numbers ordered by population.
    by_pop: Vec<usize>,
    /// Numbers ordered by latitude.
    by_lat: Vec<usize>,
}

/// The contents of the database.
#[derive(Default)]
struct Database {
    /// The database has version 1.02, which has no list of feature codes.
    is_v102: bool,
    /// Number of cities in the file.
    num_cities: usize,
    cities: Vec<PStr>,
    countries: Names,
    regions: Names,
    subregions: Names,
    time_zones: Names,
    feature_codes: Names,
    /// Names of the features by code.
    feature_types: FxHashMap<PStr, PStr>,
    /// Numbers of the cities in the order given by `sorted_by`, if they have been sorted.
    sort_order: Vec<usize>,
    sorted_by: Order,
    /// Alternate names for each city.
    alt_names: Vec<PStr>,
    last: LastMatches,
}

thread_local! {
    static DATABASE: RefCell<Database> = RefCell::default();
    /// Translated names for each language used so far (`None` if there are none).
    static LANGUAGES: RefCell<FxHashMap<PStr, Option<HashRef>>> = RefCell::default();
}

/// The package variables of the module, which may also be set in a configuration file.
///
/// - `geoDir`: directory of the database, "" to use none
/// - `altDir`: directory of `AltNames.dat`
/// - `dbInfo`: name, version and size of the loaded database
fn variable(name: &str) -> Rc<Glob> {
    symtab::glob(format!("Image::ExifTool::Geolocation::{name}").as_bytes())
}

/// Use the database, loading it first if necessary.
fn with<R>(f: impl FnOnce(&mut Database) -> R) -> R {
    load();
    DATABASE.with_borrow_mut(f)
}

/// Load the database, unless this has been done (`require Image::ExifTool::Geolocation`).
pub fn load() {
    crate::engine::table::require("Image::ExifTool::Geolocation");
}

/// What the module does when it is loaded.
pub(crate) fn on_load() {
    let (geo_dir, alt_dir) = (variable("geoDir").get(), variable("altDir"));
    // read the Geolocation database unless the directory is set to an empty string
    if geo_dir.is_undef() || geo_dir.truthy() {
        let path = [&geo_dir.to_pstr()[..], b"/Geolocation.dat"].concat().into();
        if geo_dir.is_undef() || !read_database(&path) {
            read_data(&PStr::from_static(BUILT_IN), b"Geolocation.dat");
        }
    }
    if alt_dir.get().is_undef() && geo_dir.truthy() {
        let path = [&geo_dir.to_pstr()[..], b"/AltNames.dat"].concat();
        if files::path(&path).exists() {
            alt_dir.set(geo_dir);
        }
    }
    // add user-defined entries to the database
    if let Some(cities) = symtab::find(b"Image::ExifTool::UserDefined::Geolocation") {
        for city in cities.array().borrow().iter() {
            if let Sv::Array(args) = city {
                let result = DATABASE.with_borrow_mut(|db| db.add_entry(&args.borrow()));
                result.unwrap_or_else(warn);
            }
        }
    }
}

/// `$geoDir`: directory of the geolocation database. This has no effect on the database after it
/// has been loaded, but the translations are looked for in the new directory.
pub fn set_geo_dir(dir: Sv) {
    variable("geoDir").set(dir);
}

/// `$dbInfo`: name, version and size of the loaded database, or `None` if there is none.
pub fn db_info() -> Option<PStr> {
    load();
    variable("dbInfo").get().defined().map(|v| v.to_pstr())
}

/// `ReadDatabase($file)`: load another database. Returns false after a warning if it can't be
/// read.
pub fn read_database(file: &PStr) -> bool {
    match std::fs::read(files::path(file)) {
        Ok(data) => read_data(&data.into(), file),
        Err(_) => {
            warn([b"Error reading ", &file[..], b"\n"].concat());
            false
        }
    }
}

/// Load a database from the contents of a file with this name.
fn read_data(data: &PStr, file: &[u8]) -> bool {
    DATABASE.with_borrow_mut(|db| db.read(data, file)).unwrap_or_else(|e| {
        warn(e);
        false
    })
}

/// The lines of the database file.
struct Lines<'a> {
    data: &'a PStr,
    pos: usize,
}

impl Lines<'_> {
    /// The next line, including the newline. `None` at the end of the file.
    fn next(&mut self) -> Option<PStr> {
        self.next_with(0)
    }

    /// The next line, which continues after a newline if this is within the first `min` bytes.
    fn next_with(&mut self, min: usize) -> Option<PStr> {
        let rest = self.data.get(self.pos..).filter(|r| !r.is_empty())?;
        let from = min.min(rest.len());
        let len = rest[from..].iter().position(|&b| b == b'\n').map_or(rest.len(), |i| from + i + 1);
        self.pos += len;
        Some(self.data.slice(self.pos - len..self.pos))
    }

    /// The entry of the next city, or the end of the section. (There may be newlines in the binary
    /// data.)
    fn next_city(&mut self) -> Option<PStr> {
        let start = self.pos;
        let line = self.next()?;
        if line.len() > HEADER_LEN || is_end(&line) {
            return Some(line);
        }
        self.pos = start;
        self.next_with(HEADER_LEN)
    }

    /// The names in a section, without the newlines. `None` if the file ends before the section.
    fn names(&mut self) -> Option<Names> {
        let mut list = Vec::new();
        loop {
            let line = self.next()?;
            if is_end(&line) {
                return Some(Names { list, index: FxHashMap::default() });
            }
            list.push(chomp(line));
        }
    }
}

/// Is this the line between two sections?
fn is_end(line: &[u8]) -> bool {
    line.len() == 6 && line.windows(4).any(|w| w == [0; 4])
}

fn chomp(line: PStr) -> PStr {
    let len = line.strip_suffix(b"\n").map_or(line.len(), <[u8]>::len);
    line.slice(..len)
}

/// `s/^\s+//; s/\s+$//`
fn trim(s: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(b, b' ' | 9..=13);
    let start = s.iter().position(|b| !is_space(b)).unwrap_or(s.len());
    let end = s.iter().rposition(|b| !is_space(b)).map_or(start, |i| i + 1);
    &s[start..end]
}

/// Is this string true in Perl?
fn is_true(s: &[u8]) -> bool {
    !s.is_empty() && s != b"0"
}

/// Digit of a number as text (0 for other characters).
fn digit(c: Option<&u8>) -> u8 {
    c.filter(|c| c.is_ascii_digit()).map_or(0, |c| c - b'0')
}

/// Population as it is stored in the database: exponent and two digits ("N.Fe+0E"). These two
/// bytes have the same order as the numbers.
fn population_code(population: &Sv) -> [u8; 2] {
    let s = psprintf!("%.1e", population.clone()); // format: "3.1e+04" or "3.1e+004"
    [digit(s.last()) << 4 | digit(s.first()), digit(s.get(2)) << 4]
}

/// Reduce a latitude (range 180) or longitude (range 360) to the range 0-0x100000.
fn to_units(degrees: f64, range: f64) -> i64 {
    let n = ((degrees + range / 2.0) / range * UNITS + 0.5).trunc();
    (f64_to_uv(n) & 0xfffff) as i64
}

/// Latitude and longitude of a city.
fn position(city: &[u8]) -> (i64, i64) {
    let Some(&[a, b, low, c, d]) = city.first_chunk() else { return (0, 0) };
    let high = |a, b| i64::from(u16::from_be_bytes([a, b])) << 4;
    (high(a, b) | i64::from(low >> 4), high(c, d) | i64::from(low & 0x0f))
}

/// The coordinates as they are at the start of an entry.
fn position_code(lat: i64, lon: i64) -> [u8; 5] {
    let ([a, b], [c, d]) = (((lat >> 4) as u16).to_be_bytes(), ((lon >> 4) as u16).to_be_bytes());
    [a, b, ((lat & 0x0f) << 4 | lon & 0x0f) as u8, c, d]
}

/// The other binary data of a city: numbers in the lists of the database.
struct Header {
    country: usize,
    population: [u8; 2],
    region: usize,
    subregion: usize,
    time_zone: usize,
    feature_code: usize,
}

impl Database {
    /// Read the database from the contents of a file. Returns false if it isn't usable, or an
    /// error with the text of the warning.
    ///
    /// @perl Image::ExifTool::Geolocation::ReadDatabase
    fn read(&mut self, data: &PStr, file: &[u8]) -> Result<bool, PStr> {
        // verify the header
        let mut lines = Lines { data, pos: 0 };
        let line = lines.next().unwrap_or_default();
        let Some(m) = rx!(r"^Geolocation(\d+\.\d+)\t(\d+)").captures(&line) else {
            return Err("Bad format Geolocation database\n".into());
        };
        let (version, num) = (m.pstr(1), m.int(2));
        self.is_v102 = version == "1.02";
        self.num_cities = num as usize;
        if !self.is_v102 && version != "1.03" {
            let which = if parse_num(&version).to_num() < 1.03 { "database" } else { "ExifTool" };
            return Err(format!("Incompatible Geolocation database (update your {which})\n").into());
        }
        let comment = lines.next().unwrap_or_default();
        let Some(m) = rx!(r" (\d+) ").captures(&comment) else { return Ok(false) };
        let mut info = [file, b" v", &version].concat();
        info.extend_from_slice(format!(": {num} cities with population > {}", m.text(1)).as_bytes());
        variable("dbInfo").set(PStr::from(info));
        self.alt_names.clear();
        // read city database
        self.cities.clear();
        self.cities.reserve(self.num_cities.min(data.len() / (HEADER_LEN + 1)));
        let mut complete = false;
        while let Some(line) = lines.next_city() {
            if is_end(&line) {
                complete = true;
                break;
            }
            self.cities.push(chomp(line));
        }
        if self.cities.len() != self.num_cities {
            return Err("Bad number of entries in Geolocation database\n".into());
        }
        // read the lists of names
        for list in [&mut self.countries, &mut self.regions, &mut self.subregions, &mut self.time_zones] {
            *list = Names::default();
            match lines.names() {
                Some(names) => *list = names,
                None => complete = false,
            }
        }
        if !complete || !self.read_feature_codes(&mut lines) {
            return Err([b"Error reading ", file, b" (truncated file?)\n"].concat().into());
        }
        // initialize lookup of feature codes
        self.feature_codes.make_index(None);
        Ok(true)
    }

    /// Read feature codes if available.
    fn read_feature_codes(&mut self, lines: &mut Lines) -> bool {
        self.feature_codes = Names::default();
        if lines.data.get(..lines.pos).is_some_and(|d| d.ends_with(b"\0\0\0\0\x05\n")) {
            let Some(mut names) = lines.names() else { return false };
            for code in &mut names.list {
                self.split_feature_code(code);
            }
            self.feature_codes = names;
        } else {
            // hard-coded feature codes for v1.02 database
            self.feature_codes.list = pdata!("@Geolocation.pm/defFeatureCodes").items().map(|n| n.to_pstr()).collect();
        }
        true
    }

    /// Remember and remove the name of the feature after its code.
    fn split_feature_code(&mut self, code: &mut PStr) {
        if let Some(i) = code.iter().position(|&b| b == b' ') {
            let name = code.slice(i + 1..);
            *code = code.slice(..i);
            self.feature_types.insert(code.clone(), name);
        }
    }

    fn header(&self, city: &[u8]) -> Header {
        let d: [u8; HEADER_LEN] = city.first_chunk().copied().unwrap_or_default();
        let (region, subregion) = (u16::from_be_bytes([d[7], d[8]]), u16::from_be_bytes([d[9], d[10]]));
        let (subregion, high) = if self.is_v102 { (subregion & 0x7fff, subregion & 0x8000) } else { (subregion, 0) };
        let high = high != 0 || !self.is_v102 && d[12] & 0x80 != 0;
        Header {
            country: d[5].into(),
            population: [d[6], (region >> 8) as u8 & 0xf0],
            region: (region & 0x0fff).into(),
            subregion: subregion.into(),
            time_zone: usize::from(d[11]) + if high { 256 } else { 0 },
            feature_code: (d[12] & 0x3f).into(),
        }
    }

    /// Clear last city matches cache.
    ///
    /// @perl Image::ExifTool::Geolocation::ClearLastMatches
    fn clear_last_matches(&mut self) {
        self.last = LastMatches::default();
    }

    /// @perl Image::ExifTool::Geolocation::SortDatabase
    fn sort(&mut self, order: Order) {
        if order == self.sorted_by {
            return; // already sorted
        }
        let mut list: Vec<usize> = (0..self.cities.len()).collect();
        let name = |i: usize| self.cities[i].get(HEADER_LEN..).unwrap_or(&[]);
        match order {
            Order::City => list.sort_by_key(|&i| name(i)),
            Order::Country => list.sort_by_cached_key(|&i| {
                let country = self.countries.get(self.header(&self.cities[i]).country);
                [country.get(2..).unwrap_or(&[]), b" ", name(i)].concat()
            }),
            _ => list.sort_by_key(|&i| &self.cities[i][..]),
        }
        self.sort_order = list;
        self.sorted_by = order;
        self.clear_last_matches();
    }

    /// Number of the entry at this position of the sorted database.
    fn sorted(&self, i: usize) -> usize {
        self.sort_order.get(i).copied().unwrap_or(i)
    }
}

/// `SortDatabase($field)`: sort the database by "Latitude", "City" or "Country". Returns false
/// for other fields.
pub fn sort_database(field: &[u8]) -> bool {
    let order = match field {
        b"Latitude" => Order::Latitude,
        b"City" => Order::City,
        b"Country" => Order::Country,
        b"" if with(|db| db.sorted_by == Order::Unknown) => return true,
        _ => {
            // (the cities aren't sorted any more, although the database says so)
            with(|db| db.sort_order.clear());
            return false;
        }
    };
    with(|db| db.sort(order));
    true
}

/// `ReadAltNames()`: read the alternate names of the cities. Returns true if this was successful.
/// (They are only read once: later calls return false.)
///
/// @perl Image::ExifTool::Geolocation::ReadAltNames
pub fn read_alt_names() -> bool {
    load();
    let dir = variable("altDir").get();
    let count = DATABASE.with_borrow(|db| db.num_cities);
    if !dir.truthy() || count == 0 {
        return false;
    }
    variable("altDir").set(Sv::Undef);
    let file = [&dir.to_pstr()[..], b"/AltNames.dat"].concat();
    let Ok(data) = std::fs::read(files::path(&file)) else {
        warn([b"Error reading ", &file[..], b"\n"].concat());
        return false;
    };
    let data = PStr::from(data);
    let mut names = Vec::with_capacity(count);
    let mut pos = 0;
    while let Some(rest) = data.get(pos..).filter(|r| !r.is_empty()) {
        // (the last byte is removed even if it isn't a null byte)
        let len = rest.iter().position(|&b| b == 0).unwrap_or(rest.len() - 1);
        names.push(data.slice(pos..pos + len));
        pos += len + 1;
    }
    let ok = names.len() == count;
    if !ok {
        warn("Bad number of entries in AltNames database\n");
        names.clear();
    }
    DATABASE.with_borrow_mut(|db| {
        if ok && db.alt_names.len() > count {
            names.extend(db.alt_names.drain(count..)); // (names of cities that were added)
        }
        db.alt_names = names;
    });
    ok
}

/// `AddEntry($city, $region, $subregion, $countryCode, $country, $timezone, $featureCode,
/// $population, $lat, $lon, $altNames)`: add a city to the database. Returns false after a
/// warning if there is a problem.
///
/// @perl Image::ExifTool::Geolocation::AddEntry
pub fn add_entry(args: &[Sv]) -> bool {
    match with(|db| db.add_entry(args)) {
        Ok(()) => true,
        Err(e) => {
            warn(e);
            false
        }
    }
}

impl Database {
    fn add_entry(&mut self, args: &[Sv]) -> Result<(), PStr> {
        let text = |i: usize| arg(args, i).to_pstr();
        let (city, region, subregion, country_code) = (text(0), text(1), text(2), text(3));
        let (country, time_zone, mut feature_code) = (text(4), text(5), text(6));
        if args.len() < 10 {
            let msg = [b"Too few arguments in ", &city[..], b" definition (check for updated format)\n"];
            return Err(msg.concat().into());
        }
        if country_code.len() != 2 {
            return Err([b"Country code '", &country_code[..], b"' is not 2 characters\n"].concat().into());
        }
        self.split_feature_code(&mut feature_code);
        let mut feature = match self.feature_codes.find(&feature_code) {
            Some(n) => n,
            None if self.is_v102 || self.feature_codes.list.len() > 0x3f || feature_code.is_empty() => 0,
            None => self.feature_codes.add(&feature_code, feature_code.to_ascii_uppercase().into()),
        };
        // create reverse lookups for country/region/subregion/timezone if not done already
        if self.countries.index.is_empty() {
            self.countries.make_index(Some(2));
            self.regions.make_index(None);
            self.subregions.make_index(None);
            self.time_zones.make_index(None);
        }
        let country_entry = PStr::from([&country_code[..], &country].concat());
        let country_num = match self.countries.find(&country_code) {
            Some(n) => {
                if is_true(&country) {
                    self.countries.list[n] = country_entry; // (override existing country name)
                }
                n
            }
            None if self.countries.list.len() > 0xff => return Err("AddEntry: Too many countries\n".into()),
            None => self.countries.add(&country_code, country_entry),
        };
        let max_subregion = if self.is_v102 { 0x7fff } else { 0xffff };
        let number = |list: &mut Names, name: &PStr, max: usize, what: &str| match list.find(name) {
            Some(n) => Ok(n),
            None if list.list.len() > max => Err(PStr::from(format!("AddEntry: Too many {what}\n"))),
            None => Ok(list.add(name, name.clone())),
        };
        let mut time_zone = number(&mut self.time_zones, &time_zone, 0x1ff, "time zones")?;
        let region = number(&mut self.regions, &region, 0xfff, "regions")?;
        let mut subregion = number(&mut self.subregions, &subregion, max_subregion, "subregions")?;
        // store high bit of timezone index
        if time_zone > 255 {
            if self.is_v102 {
                subregion |= 0x8000;
            } else {
                feature |= 0x80;
            }
            time_zone -= 256;
        }
        let population = population_code(&arg(args, 7));
        let lat = to_units(arg(args, 8).to_num(), 180.0);
        let lon = to_units(arg(args, 9).to_num(), 360.0);
        let mut entry = position_code(lat, lon).to_vec();
        entry.extend_from_slice(&[country_num as u8, population[0]]);
        entry.extend_from_slice(&(u16::from(population[1]) << 8 | region as u16).to_be_bytes());
        entry.extend_from_slice(&(subregion as u16).to_be_bytes());
        entry.extend_from_slice(&[time_zone as u8, feature as u8]);
        entry.extend_from_slice(&city);
        self.cities.push(entry.into());
        // add alternate names if provided (separated by commas, or as more arguments)
        if arg(args, 10).truthy() {
            let mut names = chomp(text(10)).to_vec();
            names.iter_mut().filter(|b| **b == b',').for_each(|b| *b = b'\n');
            for i in 11..args.len() {
                names.push(b'\n');
                names.extend_from_slice(&chomp(text(i)));
            }
            self.alt_names.resize(self.cities.len(), PStr::EMPTY);
            self.alt_names[self.cities.len() - 1] = names.into();
        }
        self.sorted_by = Order::Unknown;
        self.last.args = None; // (faster than clearing the matches)
        Ok(())
    }
}

/// Information about a city. (Names are missing if the database is damaged.)
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub city: PStr,
    pub region: Option<PStr>,
    pub subregion: Option<PStr>,
    pub country_code: PStr,
    pub country: Option<PStr>,
    pub time_zone: Option<PStr>,
    pub feature_code: PStr,
    /// Population, rounded to two digits.
    pub population: Sv,
    /// Latitude and longitude with 4 decimals.
    pub latitude: PStr,
    pub longitude: PStr,
    /// Name of the feature.
    pub feature_type: Option<PStr>,
}

impl Entry {
    /// The values in the order they are returned by `GetEntry` in Perl.
    pub fn into_list(self) -> Vec<Sv> {
        let optional = |name: Option<PStr>| name.map_or(Sv::Undef, Sv::Str);
        vec![
            Sv::Str(self.city),
            optional(self.region),
            optional(self.subregion),
            Sv::Str(self.country_code),
            optional(self.country),
            optional(self.time_zone),
            Sv::Str(self.feature_code),
            self.population,
            Sv::Str(self.latitude),
            Sv::Str(self.longitude),
            optional(self.feature_type),
        ]
    }
}

/// `GetEntry($num, $lang, $sorted)`: information about a city. The number is the position in the
/// sorted database if `sorted` is set. `None` if it is too large.
///
/// @perl Image::ExifTool::Geolocation::GetEntry
pub fn get_entry(num: usize, lang: &[u8], sorted: bool) -> Option<Entry> {
    let mut entry = with(|db| db.entry(num, sorted))?;
    if is_true(lang) && lang != b"en" {
        if let Some(names) = translations(lang) {
            entry.translate(&names);
        }
    }
    Some(entry)
}

impl Database {
    fn entry(&self, num: usize, sorted: bool) -> Option<Entry> {
        if num >= self.cities.len() {
            return None;
        }
        let city = self.cities.get(if sorted { self.sorted(num) } else { num })?;
        let h = self.header(city);
        let name = |list: &Names, i: usize| list.list.get(i).cloned();
        let country = name(&self.countries, h.country);
        // convert population digits back into exponent format
        let population = format!("{}.{}e+{}", h.population[0] & 0x0f, h.population[1] >> 4, h.population[0] >> 4);
        let (lat, lon) = position(city);
        let feature_code = name(&self.feature_codes, h.feature_code).filter(|c| is_true(c));
        let feature_code = feature_code.unwrap_or_else(|| "Other".into());
        Some(Entry {
            city: city.slice(HEADER_LEN..),
            region: name(&self.regions, h.region),
            subregion: name(&self.subregions, h.subregion),
            country_code: country.as_ref().map(|c| c.slice(..2)).unwrap_or_default(),
            country: country.map(|c| c.slice(2..)),
            time_zone: name(&self.time_zones, h.time_zone),
            population: parse_num(population.as_bytes()),
            latitude: psprintf!("%.4f", (lat * 180) as f64 / UNITS - 90.0),
            longitude: psprintf!("%.4f", (lon * 360) as f64 / UNITS - 180.0),
            feature_type: self.feature_types.get(&feature_code).cloned(),
            feature_code,
        })
    }
}

impl Entry {
    /// Translate the names. The keys of the translations are, from the most specific to the least:
    ///
    /// - for a city: "CCRgn,Sub,City", "CCRgn,City", "CC,City", ",City" and "City"
    /// - for a subregion: "CCRgn,Sub," and "Sub"
    /// - for a region: "CCRgn," and "Rgn"
    /// - for a country: "CC," and the country name
    fn translate(&mut self, names: &HashRef) {
        let names = names.borrow();
        let find = |parts: &[&[u8]]| names.get(&parts.concat()[..]).filter(|v| v.truthy()).map(Sv::to_pstr);
        let (cc, city) = (&self.country_code[..], &self.city[..]);
        let [region, sub, country] =
            [&self.region, &self.subregion, &self.country].map(|name| name.as_deref().unwrap_or_default());
        let new_city = find(&[cc, region, b",", sub, b",", city])
            .or_else(|| find(&[cc, region, b",", city]))
            .or_else(|| find(&[cc, b",", city]))
            .or_else(|| find(&[b",", city]))
            .or_else(|| find(&[city]));
        let new_sub = find(&[cc, region, b",", sub, b","]).or_else(|| find(&[sub]));
        let new_region = find(&[cc, region, b","]).or_else(|| find(&[region]));
        let new_country = find(&[cc, b","]).or_else(|| find(&[country]));
        let new_type = find(&[&self.feature_code]);
        if let Some(name) = new_city {
            self.city = name;
        }
        for (old, new) in [
            (&mut self.subregion, new_sub),
            (&mut self.region, new_region),
            (&mut self.country, new_country),
            (&mut self.feature_type, new_type),
        ] {
            if new.is_some() {
                *old = new;
            }
        }
    }
}

/// The translations for a language, if there are any.
fn translations(lang: &[u8]) -> Option<HashRef> {
    if let Some(names) = LANGUAGES.with_borrow(|l| l.get(lang).cloned()) {
        return names;
    }
    let as_hash = |v: Sv| match v {
        Sv::Hash(h) if !h.borrow().is_empty() => Some(h),
        _ => None,
    };
    let mut names = None;
    let dir = variable("geoDir").get();
    if dir.is_defined() {
        let file = [&dir.to_pstr()[..], b"/GeoLang/", lang, b".pm"].concat();
        if let Ok(src) = std::fs::read(files::path(&file)) {
            if eval::run_file(&mut ExifTool::new(), &String::from_utf8_lossy(&file), &src).is_ok_and(|v| v.truthy()) {
                let name = format!("Image::ExifTool::GeoLang::{}::Translate", String::from_utf8_lossy(lang));
                names = eval::package_hash(&name).and_then(as_hash);
            }
        }
    }
    // read user-defined language translations
    let user = eval::package_hash("Image::ExifTool::Geolocation::geoLang");
    if let Some(user) = user.and_then(as_hash).and_then(|h| h.borrow().get(lang).cloned()).and_then(as_hash) {
        match &names {
            // add user-defined entries to main lookup
            Some(names) => names.borrow_mut().extend(user.borrow().iter().map(|(k, v)| (k.clone(), v.clone()))),
            None => names = Some(user),
        }
    }
    LANGUAGES.with_borrow_mut(|l| l.insert(lang.into(), names.clone()));
    names
}

/// `GetAltNames($num, $sorted)`: alternate names of a city, separated by commas. They must have
/// been read with [`read_alt_names`].
///
/// @perl Image::ExifTool::Geolocation::GetAltNames
pub fn get_alt_names(num: usize, sorted: bool) -> PStr {
    with(|db| {
        let names = db.alt_names.get(if sorted { db.sorted(num) } else { num }).filter(|n| is_true(n));
        let names = names.cloned().unwrap_or_default();
        names.iter().map(|&b| if b == b'\n' { b',' } else { b }).collect::<Vec<u8>>().into()
    })
}

/// Options of [`geolocate`].
#[derive(Clone, Default)]
pub struct SearchOptions {
    /// Minimum population of the cities.
    pub min_pop: Sv,
    /// Maximum distance in km when searching for the city at a position.
    pub max_dist: Sv,
    /// Feature codes of the cities to search for, separated by commas. These are excluded if
    /// the list starts with a dash.
    pub features: Sv,
    /// Also search for alternate names, if they are available.
    pub alt_names: Sv,
}

impl From<&Options> for SearchOptions {
    fn from(o: &Options) -> Self {
        SearchOptions {
            min_pop: o.geoloc_min_pop.clone(),
            max_dist: o.geoloc_max_dist.clone(),
            features: o.geoloc_feature.clone(),
            alt_names: o.geoloc_alt_names.clone(),
        }
    }
}

impl SearchOptions {
    /// The options of ExifTool with these names in a hash. This is usually `$$self{OPTIONS}`.
    fn from_hash(et: &ExifTool, h: &Sv) -> Self {
        if let Sv::EtPart(EtPart::Options) = h {
            return SearchOptions::from(&et.options);
        }
        SearchOptions {
            min_pop: h.get("GeolocMinPop"),
            max_dist: h.get("GeolocMaxDist"),
            features: h.get("GeolocFeature"),
            alt_names: h.get("GeolocAltNames"),
        }
    }
}

/// The cities that were found by [`geolocate`].
#[derive(Clone, Debug)]
pub struct Found {
    /// Their numbers.
    pub cities: Vec<usize>,
    /// Distance in km and bearing in degrees of each city, if a position was given.
    pub distances: Option<Vec<(PStr, i64)>>,
}

impl Found {
    /// The values returned in Perl: one or two references to lists.
    fn into_list(self) -> Vec<Sv> {
        let mut list = vec![Sv::list(self.cities.into_iter().map(|n| Sv::Int(n as i64)).collect())];
        if let Some(d) = self.distances {
            list.push(Sv::list(d.into_iter().map(|(km, b)| Sv::list(vec![Sv::Str(km), Sv::Int(b)])).collect()));
        }
        list
    }
}

/// Which name a regular expression is for.
#[derive(Clone, Copy, PartialEq)]
enum Target {
    /// One of the names returned by [`Database::place_names`].
    Place(usize),
    City,
    Any,
}

/// A regular expression in the arguments of the search.
struct Pattern {
    target: Target,
    /// The name must not match.
    negative: bool,
    re: Regex,
}

/// The arguments of the search.
struct Query {
    /// Name of the city in lower case, or "" if the city may have any name.
    city: Option<Vec<u8>>,
    /// Other place names in lower case, which must match exactly.
    exact: Vec<Vec<u8>>,
    patterns: Vec<Pattern>,
    /// Latitude and longitude.
    coords: Vec<f64>,
    /// Use both the names and the position.
    both: bool,
    /// Number of cities to return.
    num: usize,
    /// The names and expressions, to recognize the same search.
    names: Vec<PStr>,
    /// Minimum population as in the database, if there is one.
    min_pop: Option<[u8; 2]>,
    /// The allowed feature codes, if there is a restriction.
    features: Option<[bool; 64]>,
    max_dist: Option<f64>,
}

/// `Geolocate($arg, $opts)`: find cities by position ("lat,lon") or by name
/// ("city,region,country": the city comes first, the other names are optional and may be region,
/// subregion, country code and country in any order). Regular expressions may be used for the
/// names ("/expr/"), with a prefix (ci, re, sr, cc or co) to match only one kind of name. More
/// arguments are "both", to use the position and the names, and "num=##", to return this number
/// of nearby cities. Returns `None` after a warning if nothing was found.
pub fn geolocate(arg: &[u8], opts: &SearchOptions) -> Option<Found> {
    let result = with(|db| {
        if db.cities.is_empty() {
            return Err("No Geolocation database\n".into());
        }
        db.parse_query(arg, opts)
    });
    let found = result.and_then(|query| {
        // read alternate names database if an exact city match is specified
        let by_name = query.coords.len() != 2 || query.both;
        if by_name && opts.alt_names.truthy() && query.city.as_ref().is_some_and(|c| !c.is_empty()) {
            read_alt_names();
        }
        with(|db| db.search(query, opts))
    });
    match found {
        Ok(found) => Some(found),
        Err(e) => {
            warn(e);
            None
        }
    }
}

/// The bytes with the population. (The last four bits belong to the number of the region.)
fn population_bytes(entry: &[u8]) -> &[u8] {
    entry.get(6..8).unwrap_or(&[])
}

impl Query {
    /// Does the city have one of the allowed feature codes?
    fn has_feature(&self, entry: &[u8]) -> bool {
        self.features.is_none_or(|ok| entry.get(12).is_some_and(|b| ok[usize::from(b & 0x3f)]))
    }

    /// The result of the search by name depends on this.
    fn cache_key(&self, opts: &SearchOptions) -> Vec<u8> {
        let pop = if self.min_pop.is_some() { psprintf!("%.1e", opts.min_pop.clone()) } else { PStr::EMPTY };
        // (excluding a feature isn't distinguished from searching for it)
        let features = opts.features.to_pstr();
        let features = PStr::from(features.strip_prefix(b"-").unwrap_or(&features));
        let mut key = self.names.clone();
        key.extend([pop, or_empty(&opts.max_dist), or_empty(&features.into())]);
        key.join(&b',')
    }
}

/// `$val || ''`
fn or_empty(v: &Sv) -> PStr {
    if v.truthy() { v.to_pstr() } else { PStr::EMPTY }
}

/// @perl Image::ExifTool::Geolocation::Geolocate
impl Database {
    /// Process the arguments and options of the search.
    fn parse_query(&self, arg: &[u8], opts: &SearchOptions) -> Result<Query, PStr> {
        let mut q = Query {
            city: None,
            exact: Vec::new(),
            patterns: Vec::new(),
            coords: Vec::new(),
            both: false,
            num: 1,
            names: Vec::new(),
            min_pop: opts.min_pop.truthy().then(|| population_code(&opts.min_pop)),
            features: self.allowed_features(&or_empty(&opts.features)),
            max_dist: opts.max_dist.truthy().then(|| opts.max_dist.to_num()),
        };
        for a in rx!(r"\s*,\s*").split(trim(arg), 0) {
            // allow regular expressions optionally prefixed by "ci", "cc", "co", "re" or "sr"
            if let Some(m) = rx!(r"^(-)?(\w{2})?/(.*)/(i?)$").captures(&a) {
                let re = Regex::new(&m[3], if m[4].is_empty() { "m" } else { "im" })?;
                let target = match &m[2] {
                    b"cc" => Target::Place(0),
                    b"co" => Target::Place(1),
                    b"re" => Target::Place(2),
                    b"sr" => Target::Place(3),
                    b"ci" => Target::City,
                    b"" => {
                        // (this is an error when writing the Geolocate tag)
                        warn("Use of uninitialized value $2 in hash element\n");
                        Target::Any
                    }
                    _ => continue,
                };
                q.patterns.push(Pattern { target, negative: m.get(1).is_some(), re });
                q.names.push(a.clone());
                q.city.get_or_insert_default();
            } else if rx!(r"^[-+]?\d+(\.\d+)?$").is_match(&a) {
                // coordinate format
                if q.coords.len() < 2 {
                    q.coords.push(parse_num(&a).to_num());
                }
            } else if let Some(m) =
                rx!(r"^([-+]?\d+(?:\.\d+)?) *(([NS])[A-Z]*)? +([-+]?\d+(?:\.\d+)?) *(([EW])[A-Z]*)?"; "i").captures(&a)
            {
                // "lat lon" format
                if q.coords.is_empty() {
                    let coord = |i: usize, negative: &[u8]| {
                        let n = parse_num(&m[i]).to_num();
                        if m[if i == 1 { 3 } else { 6 }].eq_ignore_ascii_case(negative) { -n.abs() } else { n }
                    };
                    q.coords = vec![coord(1, b"S"), coord(4, b"W")];
                }
            } else if a.eq_ignore_ascii_case(b"both") {
                q.both = true;
            } else if let Some(m) = rx!(r"^num=(\d+)$"; "i").captures(&a) {
                q.num = usize::try_from(m.int(1)).unwrap_or(usize::MAX);
            } else if is_true(&a) {
                q.names.push(a.clone());
                let name = a.to_ascii_lowercase();
                match &mut q.city {
                    Some(city) if !city.is_empty() => q.exact.push(name),
                    city => *city = Some(name),
                }
            }
        }
        if q.city.is_none() && q.coords.len() != 2 {
            return Err("Insufficient information to determine geolocation\n".into());
        }
        Ok(q)
    }

    /// The feature codes to search for. `None` if there is no restriction.
    fn allowed_features(&self, features: &[u8]) -> Option<[bool; 64]> {
        let (negative, list) = match features.strip_prefix(b"-") {
            Some(list) => (true, list),
            None => (false, features),
        };
        if !is_true(list) {
            return None;
        }
        let mut ok = [false; 64];
        ok.iter_mut().take(self.feature_codes.list.len()).for_each(|ok| *ok = negative);
        // (allow leading dash on subsequent codes)
        for code in rx!(r"\s*,-?\s*").split(list, 0) {
            if let Some(ok) = self.feature_codes.find(&code).and_then(|n| ok.get_mut(n)) {
                *ok = !negative;
            }
        }
        Some(ok)
    }

    /// Search for the cities.
    fn search(&mut self, mut q: Query, opts: &SearchOptions) -> Result<Found, PStr> {
        // sort database by latitude if finding entry based on coordinates
        if q.coords.len() == 2 && (q.both || q.city.is_none()) {
            self.sort(Order::Latitude);
        }
        // determine GPS based on city, country, etc.
        if q.city.is_some() && (q.coords.len() != 2 || q.both) {
            self.find_names(&q, opts)?;
            if self.last.found.is_empty() {
                return Err("No such city in Geolocation database\n".into());
            }
            // (continue to use coordinates with last city matches)
            if q.coords.len() != 2 {
                if self.last.found.len() > 200 {
                    return Err("Too many matching cities\n".into());
                }
                // return nearby cities if "num=" is used and only one match found
                match self.last.found[..] {
                    [(i, _)] if q.num > 1 => {
                        let entry = self.entry(i, false).unwrap_or_default();
                        q.coords = [entry.latitude, entry.longitude].iter().map(|c| parse_num(c).to_num()).collect();
                        self.sort(Order::Latitude); // (make sure we are sorted by latitude)
                    }
                    _ => {
                        self.sort_by_population();
                        return Ok(Found { cities: self.last.by_pop.clone(), distances: None });
                    }
                }
            }
        }
        self.find_nearest(&q)
    }

    /// Country code, country, region and subregion of a city.
    fn place_names(&self, city: &[u8]) -> [&[u8]; 4] {
        let h = self.header(city);
        let country = self.countries.get(h.country);
        let (code, country) = country.split_at(country.len().min(2));
        [code, country, self.regions.get(h.region), self.subregions.get(h.subregion)]
    }

    /// Find all cities that match the names. The result is in `last`.
    fn find_names(&mut self, q: &Query, opts: &SearchOptions) -> Result<(), PStr> {
        let key = q.cache_key(opts);
        if self.last.args.as_ref() == Some(&key) {
            return Ok(()); // bypass search
        }
        self.clear_last_matches();
        self.last.args = Some(key);
        let city = q.city.as_deref().unwrap_or_default();
        let use_alt_names = opts.alt_names.truthy() && !city.is_empty() && !self.alt_names.is_empty();
        let alt_name = if use_alt_names { Some(Regex::new(&[b"^", city, b"$"].concat(), "im")?) } else { None };
        let mut found = Vec::new();
        for (i, entry) in self.cities.iter().enumerate() {
            let name = entry.get(HEADER_LEN..).unwrap_or(&[]);
            // test exact city name first
            if !city.is_empty() && !name.eq_ignore_ascii_case(city) {
                let names = self.alt_names.get(i).filter(|n| is_true(n));
                if !alt_name.as_ref().zip(names).is_some_and(|(re, names)| re.is_match(names)) {
                    continue;
                }
            }
            if self.matches(entry, name, q) {
                found.push((i, population_bytes(entry).into()));
            }
        }
        if q.coords.len() == 2 {
            self.last.by_lat = found.iter().map(|f| f.0).collect();
        }
        self.last.found = found;
        Ok(())
    }

    /// Test everything but the exact name of the city.
    fn matches(&self, entry: &[u8], name: &[u8], q: &Query) -> bool {
        let test = |p: &Pattern, text: &[u8]| p.re.is_match(text) != p.negative;
        // test with city-specific expressions
        if !q.patterns.iter().filter(|p| p.target == Target::City).all(|p| test(p, name)) {
            return false;
        }
        // test other arguments
        if !q.exact.is_empty() || !q.patterns.is_empty() {
            let places = self.place_names(entry);
            let is_place = |name: &Vec<u8>| places.iter().any(|p| is_true(p) && p.eq_ignore_ascii_case(name));
            if !q.exact.iter().all(is_place) {
                return false;
            }
            for p in &q.patterns {
                let ok = match p.target {
                    Target::City => true,
                    Target::Place(i) => test(p, places[i]),
                    Target::Any => {
                        test(p, &[name, places[0], places[1], places[2], places[3]].join(&b'\n'))
                    }
                };
                if !ok {
                    return false;
                }
            }
        }
        // test feature code and population
        q.has_feature(entry) && q.min_pop.is_none_or(|min| population_bytes(entry) >= &min[..])
    }

    /// Order the cities found by population, the largest first.
    fn sort_by_population(&mut self) {
        if self.last.by_pop.is_empty() {
            let mut list = self.last.found.clone();
            list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| self.cities[a.0].cmp(&self.cities[b.0])));
            self.last.by_pop = list.into_iter().map(|f| f.0).collect();
        }
    }

    /// Find the cities that are nearest to the position, among those found by name if there was
    /// such a search.
    fn find_nearest(&self, q: &Query) -> Result<Found, PStr> {
        let &[lat, lon] = &q.coords[..] else { return Err("No Geolocation database\n".into()) };
        let mut search = Nearest::new(q, lat, lon);
        // start from cached city matches if also using city information
        let by_lat = Some(&self.last.by_lat).filter(|l| !l.is_empty());
        let count = by_lat.map_or(self.cities.len(), Vec::len);
        let order = by_lat.or(Some(&self.sort_order).filter(|o| !o.is_empty()));
        let city = |n: usize| {
            let i = order.map_or(n, |o| o.get(n).copied().unwrap_or(0));
            (i, self.cities.get(i).cloned().unwrap_or_default())
        };
        // binary search to find closest latitude
        let code = position_code(search.lat, search.lon);
        let (mut n0, mut n1) = (0, count.saturating_sub(1));
        while n1 - n0 > 1 {
            let n = usize::midpoint(n0, n1);
            if code[..] < *city(n).1 {
                n1 = n;
            } else {
                n0 = n;
            }
        }
        // step backward then forward through database to find nearest city
        for n in (0..=n0).rev() {
            let (i, entry) = city(n);
            if !search.visit(i, &entry) {
                break;
            }
        }
        for n in if n0 == n1 { count..count } else { n1..count } {
            let (i, entry) = city(n);
            if !search.visit(i, &entry) {
                break;
            }
        }
        search.finish()
    }
}

/// A city near the position.
#[derive(Clone)]
struct Near {
    city: usize,
    /// Latitude and longitude in radians.
    lat: f64,
    lon: f64,
    /// Distance on unit sphere.
    dist: f64,
}

/// Search for the cities that are nearest to a position.
struct Nearest<'a> {
    query: &'a Query,
    /// Position in units of the database, and in radians.
    lat: i64,
    lon: i64,
    lat_rad: f64,
    lon_rad: f64,
    /// Maximum distance on unit sphere, and in units of the database.
    max_dist: f64,
    max_units: f64,
    /// The last city that was found.
    last: Option<Near>,
    /// The cities found so far if more than one is wanted, the nearest first.
    list: Vec<Near>,
}

/// Convert coordinates in units of the database to radians.
fn to_radians(lat: i64, lon: i64) -> (f64, f64) {
    (lat as f64 * PI / UNITS - PI / 2.0, lon as f64 * PI / (UNITS / 2.0) - PI)
}

impl<'a> Nearest<'a> {
    fn new(query: &'a Query, lat: f64, lon: f64) -> Self {
        let (max_dist, max_units) = match query.max_dist {
            Some(km) => (km / (2.0 * EARTH_RADIUS), km * UNITS / (PI * EARTH_RADIUS)),
            None => (PI, 2.0 * UNITS),
        };
        let (negative, mut lat, lon) = (lat < 0.0, to_units(lat, 180.0), to_units(lon, 360.0));
        if lat == 0 {
            lat = if negative { 1 } else { 0xfffff }; // (zero latitude is a problem for our calculations)
        }
        let (lat_rad, lon_rad) = to_radians(lat, lon);
        Nearest { query, lat, lon, lat_rad, lon_rad, max_dist, max_units, last: None, list: Vec::new() }
    }

    /// Look at the next city. Returns false if this and all cities that follow are too far away.
    fn visit(&mut self, city: usize, entry: &[u8]) -> bool {
        let (lat, lon) = position(entry);
        // searched far enough if latitude alone is further than best distance
        if (lat - self.lat).abs() as f64 > self.max_units {
            return false;
        }
        // ignore if population is below threshold
        if self.query.min_pop.is_some_and(|min| &min[..] >= population_bytes(entry)) || !self.query.has_feature(entry) {
            return true;
        }
        // calculate great circle distance to this city on unit sphere
        let (lat, lon) = to_radians(lat, lon);
        let (sin_lat, sin_lon) = (((lat - self.lat_rad) / 2.0).sin(), ((lon - self.lon_rad) / 2.0).sin());
        let a = sin_lat * sin_lat + self.lat_rad.cos() * lat.cos() * sin_lon * sin_lon;
        let dist = a.sqrt().atan2((1.0 - a).max(0.0).sqrt());
        if dist > self.max_dist {
            return true;
        }
        let near = Near { city, lat, lon, dist };
        self.last = Some(near.clone());
        if self.query.num <= 1 {
            self.max_dist = dist;
        } else {
            self.add(near);
        }
        self.max_units = self.max_dist * 2.0 * UNITS / PI; // distance in scaled coordinate units
        true
    }

    /// Add a city to the list, which is ordered by closest first.
    fn add(&mut self, near: Near) {
        let i = self.list.iter().position(|n| near.dist < n.dist).unwrap_or(self.list.len());
        if i + 1 < self.list.len() {
            self.list.insert(i, near);
        } else if let Some(last) = self.list.get_mut(i) {
            *last = near; // (ExifTool replaces the last one in this case)
        } else {
            self.list.push(near);
        }
        // restrict list to the specified number of nearest cities
        self.list.truncate(self.query.num);
        // update maximum distance with furthest match if we satisfied our quota
        if self.list.len() >= self.query.num {
            self.max_dist = self.list.last().map_or(self.max_dist, |n| n.dist);
        }
    }

    fn finish(self) -> Result<Found, PStr> {
        let Some(last) = &self.last else {
            return Err("No suitable location in Geolocation database\n".into());
        };
        let list = if self.list.len() > 1 { &self.list[..] } else { std::slice::from_ref(last) };
        Ok(Found {
            cities: list.iter().map(|n| n.city).collect(),
            distances: Some(list.iter().map(|n| self.distance(n)).collect()),
        })
    }

    /// Distance in km and bearing to a city.
    fn distance(&self, to: &Near) -> (PStr, i64) {
        let km = psprintf!("%.2f", 2.0 * EARTH_RADIUS * to.dist);
        let (d_lat, d_lon) = (to.lat - self.lat_rad, to.lon - self.lon_rad);
        let y = d_lon.sin() * d_lat.cos();
        let x = self.lat_rad.cos() * to.lat.sin() - self.lat_rad.sin() * to.lat.cos() * d_lon.cos();
        // convert from radians to integer degrees
        (km, (y.atan2(x) * 180.0 / PI + 360.5) as i64 % 360)
    }
}
