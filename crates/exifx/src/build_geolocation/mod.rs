// SPDX-License-Identifier: GPL-3.0-or-later
//! The program `build_geolocation`: makes a database for the `Geolocation` option from the files of
//! [geonames.org](https://www.geonames.org/).
//!
//! It is a port of the script with the same name that comes with ExifTool, and writes the same files:
//! `Geolocation.dat` with the cities, `AltNames.dat` with their other names, and a module with translations
//! for each language in `GeoLang`. docs/GEOLOCATION.md describes how to use it.
//!
//! - [`options`]: the arguments.
//! - [`names`]: the names of features, countries, regions and other languages.
//! - [`cities`]: the cities of the databases.
//! - [`output`] and [`languages`]: the files that are written.

mod cities;
mod languages;
mod names;
mod options;
mod output;

use crate::engine::files::{path, path_bytes};
use crate::engine::out::{from_text, OutFile};
use crate::pcat;
use crate::perl::PStr;
use options::{Database, Settings};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter};

/// Version of the database that has the feature codes in the program.
const OLD_VERSION: &str = "1.02";
const NEW_VERSION: &str = "1.03";

const COUNTRY_FILE: &str = "countryInfo.txt";
const REGION_FILE: &str = "admin1CodesASCII.txt";
const SUBREGION_FILE: &str = "admin2Codes.txt";
const FEATURE_FILE: &str = "featureCodes_en.txt";
const NAMES_FILE: &str = "alternateNamesV2.txt";

const OUT_FILE: &str = "Geolocation.dat";
const OUT_NAMES: &str = "AltNames.dat";
const OUT_DIRECTORY: &str = "Geolocation_out";
const LANGUAGE_DIRECTORY: &str = "GeoLang";

/// The languages for which ExifTool can use translations.
const SUPPORTED_LANGUAGES: [&str; 18] = [
    "cs", "de", "en-ca", "en-gb", "es", "fi", "fr", "it", "ja", "ko", "nl", "pl", "ru", "sk", "sv", "tr", "zh-cn",
    "zh-tw",
];

/// The program ends early: with a message, or without one after the help.
struct Stop {
    message: PStr,
    status: i32,
}

type Step<T = ()> = Result<T, Stop>;

/// A place in the files of geonames.org.
#[derive(Default)]
struct Place {
    /// Its names in all languages
    alternates: Vec<PStr>,
    /// The best name for each language
    names: FxHashMap<PStr, PStr>,
}

/// A city in the database.
struct City {
    name: PStr,
    country: PStr,
    region: PStr,
    subregion: PStr,
    population: PStr,
    time_zone: PStr,
    feature: PStr,
    /// Other names, separated by commas
    alternates: PStr,
}

/// The feature codes, by their index in the database.
struct Features {
    codes: Vec<PStr>,
    index: FxHashMap<PStr, usize>,
    names: FxHashMap<PStr, PStr>,
    /// Names in other languages
    translated: FxHashMap<PStr, BTreeMap<PStr, PStr>>,
}

/// Position of the codes of countries, regions and subregions in the database.
#[derive(Default)]
struct Order {
    countries: FxHashMap<PStr, usize>,
    regions: FxHashMap<PStr, usize>,
    subregions: FxHashMap<PStr, usize>,
}

/// The codes of countries, regions and subregions with cities in the database.
#[derive(Default)]
struct Used {
    countries: FxHashSet<PStr>,
    regions: FxHashSet<PStr>,
    subregions: FxHashSet<PStr>,
}

/// Kind of a place.
#[derive(Clone, Copy)]
enum Kind {
    City,
    Region,
    Subregion,
    Country,
}

/// How often names have each combination of flags (preferred, short, colloquial, historic).
type FlagCounts = BTreeMap<u8, usize>;

/// Translations by language and name. Each has the codes of the place, a comma, and the name in this language.
type Translations = BTreeMap<&'static str, BTreeMap<PStr, Vec<PStr>>>;

/// Everything that is read from the input files.
struct Builder {
    settings: Settings,
    /// Directory of the input files
    dir: PStr,
    out_dir: PStr,
    features: Features,
    /// Places by their number in the database of geonames.org
    places: FxHashMap<PStr, Place>,
    /// Flags of the names of each place
    flags: FxHashMap<PStr, u8>,
    used: Used,
    order: Order,
    /// Cities by their coordinates
    cities: BTreeMap<[u8; 5], City>,
    translations: Translations,
    /// By [`Kind`]
    flag_counts: [FlagCounts; 4],
    time_zones: Vec<PStr>,
    /// The percentage that was printed last. (It stays the same at the end of a file.)
    percent: i64,
    out: Option<BufWriter<File>>,
    errors: Errors,
}

/// Number of the last system error (`$!`), which is the exit status of the program if it ends with a message.
#[derive(Clone, Copy, Default)]
struct Errors(i32);

/// "Inappropriate ioctl for device"
const ENOTTY: i32 = 25;

impl Errors {
    /// Remember the error of a system call.
    fn note<T>(&mut self, result: io::Result<T>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                self.0 = match e.kind() {
                    _ if cfg!(unix) => e.raw_os_error().unwrap_or(0),
                    io::ErrorKind::NotFound => 2,
                    io::ErrorKind::PermissionDenied => 13,
                    io::ErrorKind::AlreadyExists => 17,
                    _ => 0,
                };
                None
            }
        }
    }

    /// End the program with a message (`die`).
    fn die<T>(self, message: impl Into<PStr>) -> Step<T> {
        let status = if self.0 == 0 { 255 } else { self.0 };
        Err(Stop { message: message.into(), status })
    }

    /// Open a file for reading.
    fn open(&mut self, file: &[u8]) -> Option<Lines> {
        let lines = self.note(Lines::open(file))?;
        // (Perl resets it at the end of the file)
        self.0 = 0;
        Some(lines)
    }

    /// Create a file.
    fn create(&mut self, file: &[u8]) -> Option<BufWriter<File>> {
        let file = self.note(File::create(path(file)))?;
        // (Perl checks whether it is a terminal)
        self.0 = ENOTTY;
        Some(BufWriter::new(file))
    }

    fn exists(&mut self, file: &[u8]) -> bool {
        self.note(std::fs::metadata(path(file))).is_some()
    }

    fn is_directory(&mut self, file: &[u8]) -> bool {
        self.note(std::fs::metadata(path(file))).is_some_and(|m| m.is_dir())
    }
}

/// Run the program with the arguments of the process. Returns the exit status.
pub fn main() -> i32 {
    let mut args = std::env::args_os().map(|a| path_bytes(a.as_ref()));
    // the default database may be in the directory of the program, too
    let program = args.next().filter(|p| p.contains(&b'/'));
    let program = program.or_else(|| Some(path_bytes(&std::env::current_exe().ok()?))).unwrap_or_default();
    run(args.collect(), &program)
}

/// Run the program with these arguments. `program` is its path. Returns the exit status.
pub fn run(args: Vec<PStr>, program: &PStr) -> i32 {
    OutFile::buffer_stdout();
    let result = build(args, program);
    OutFile::stdout().flush();
    match result {
        Ok(()) => 0,
        Err(stop) => {
            OutFile::stderr().write(stop.message);
            stop.status
        }
    }
}

fn build(args: Vec<PStr>, program: &PStr) -> Step {
    let mut b = Builder::new(args, program)?;
    b.read_databases()?;
    b.read_feature_names();
    b.read_countries()?;
    b.read_regions()?;
    b.read_subregions()?;
    b.read_alternate_names();
    b.process_entries();
    b.write_files()
}

impl Builder {
    fn new(args: Vec<PStr>, program: &PStr) -> Step<Builder> {
        let mut errors = Errors::default();
        let mut settings = Settings::parse(args, program, &mut errors)?;
        let first = settings.databases.first().map(|d| d.file.clone()).unwrap_or_default();
        let dir = match first.iter().rposition(|b| *b == b'/') {
            Some(i) => first.slice(..i),
            None => ".".into(),
        };
        settings.find_regions(&dir, &mut errors)?;
        if settings.verbose {
            settings.print();
        }
        settings.use_region_codes();
        let out_dir = settings.out_dir.clone().unwrap_or_else(|| pcat![dir, "/", OUT_DIRECTORY]);
        if !errors.is_directory(&out_dir) && errors.note(std::fs::create_dir(path(&out_dir))).is_none() {
            return errors.die(pcat!["Error creating output directory '", out_dir, "'\n"]);
        }
        for name in [COUNTRY_FILE, REGION_FILE, SUBREGION_FILE] {
            let file = pcat![dir, "/", name];
            if !errors.exists(&file) {
                return errors.die(pcat!["Missing input file ", file, "\n"]);
            }
        }
        Ok(Builder {
            settings,
            dir,
            out_dir,
            features: Features::new(),
            places: FxHashMap::default(),
            flags: FxHashMap::default(),
            used: Used::default(),
            order: Order::default(),
            cities: BTreeMap::new(),
            translations: Translations::new(),
            flag_counts: Default::default(),
            time_zones: Vec::new(),
            percent: -1,
            out: None,
            errors,
        })
    }

    /// Is this the version that ExifTool 12.78 to 12.83 can read?
    fn is_old_version(&self) -> bool {
        self.settings.version == OLD_VERSION
    }

    /// Open a file in the directory of the input files.
    fn open(&mut self, name: &str) -> Option<Lines> {
        self.errors.open(&pcat![self.dir, "/", name])
    }

    /// Open a file that has to exist, and say so.
    fn open_needed(&mut self, name: &str) -> Step<Lines> {
        let Some(lines) = self.open(name) else {
            return self.errors.die(pcat!["Error opening ", self.dir, "/", name, "\n"]);
        };
        Ok(lines)
    }

    /// Collect the translations of the name of a place, and count the flags of its names.
    fn add_place(&mut self, kind: Kind, id: &PStr, name: &PStr, code: &[u8]) {
        let Some(place) = self.places.get(id) else { return };
        if let Some(flags) = self.flags.get(id) {
            *self.flag_counts[kind as usize].entry(*flags).or_default() += 1;
        }
        place.add_translations(name, code, &mut self.translations);
    }

    /// Show the progress in percent if it has changed.
    fn show_progress(&mut self, done: u64, total: u64) {
        let percent = (100.0 * done as f64 / total as f64 + 0.5) as i64;
        if self.percent != percent {
            self.percent = percent;
            say(format!("\x08\x08\x08\x08{percent:3}%"));
            OutFile::stdout().flush();
        }
    }
}

/// Print a message.
fn say(text: impl AsRef<[u8]>) {
    OutFile::stdout().write(text.as_ref());
}

/// Print a warning.
fn warn(text: impl AsRef<[u8]>) {
    OutFile::stderr().write(text.as_ref());
}

/// Remove all commas, which separate the names in the database.
fn without_commas(name: &[u8]) -> PStr {
    name.iter().copied().filter(|b| *b != b',').collect::<Vec<u8>>().into()
}

/// The lines of a text file.
struct Lines {
    file: BufReader<File>,
    size: u64,
    /// Position after the current line
    position: u64,
    line: Vec<u8>,
}

impl Lines {
    fn open(name: &[u8]) -> io::Result<Lines> {
        let file = File::open(path(name))?;
        let size = file.metadata()?.len();
        Ok(Lines { file: BufReader::with_capacity(1 << 16, file), size, position: 0, line: Vec::new() })
    }

    /// Read a line, with the line feed at its end.
    fn read(&mut self) -> Option<PStr> {
        self.line.clear();
        let n = self.file.read_until(b'\n', &mut self.line).ok().filter(|n| *n > 0)?;
        self.position += n as u64;
        Some(from_text(self.line.clone()).into())
    }
}

/// The columns of a line, which are separated by tabs. The last one has the line feed.
struct Items(Vec<PStr>);

impl Items {
    /// `split /\t/`: empty columns at the end are removed.
    fn new(line: &PStr) -> Items {
        let mut start = 0;
        let mut items = Vec::new();
        for i in memchr::memchr_iter(b'\t', line).chain([line.len()]) {
            items.push(line.slice(start..i));
            start = i + 1;
        }
        while items.last().is_some_and(|i| i.is_empty()) {
            items.pop();
        }
        Items(items)
    }

    /// The columns of a line without the line feed.
    fn chomped(line: &PStr) -> Items {
        Items::new(&line.strip_suffix(b"\n").map_or_else(|| line.clone(), PStr::from))
    }

    /// A column, or an empty string if there is none.
    fn get(&self, i: usize) -> PStr {
        self.0.get(i).cloned().unwrap_or_default()
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}
