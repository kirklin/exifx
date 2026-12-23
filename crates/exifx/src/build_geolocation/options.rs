// SPDX-License-Identifier: GPL-3.0-or-later
//! The arguments of `build_geolocation`.

use super::*;
use crate::rx;
use crate::regex::Regex;
use crate::value::{num, Value};

/// Name of the default database.
const DATABASE: &str = "allCountries.txt";
const MIN_POPULATION: &str = "2000";
/// Features that are kept regardless of the population.
const KEEP: &str = "PPLA,PPLA2";
/// Features that are kept if the city is large enough.
const KEEP_POPULATED: &str =
    "PPL,PPLA,PPLA2,PPLA3,PPLA4,PPLA5,PPLC,PPLCH,PPLF,PPLG,PPLH,PPLL,PPLQ,PPLR,PPLS,PPLW,PPLX,STLMT";

/// The languages that are read by default.
const LANGUAGES: [&str; 20] = [
    "cs", "de", "en", "en-ca", "en-gb", "es", "fi", "fr", "it", "ja", "ko", "nl", "pl", "ru", "sk", "sv", "tr", "zh",
    "zh-cn", "zh-tw",
];

/// Key for the features of all countries.
const ANY: &str = "??";

/// Feature codes by country or region.
type Codes = FxHashMap<Str, FxHashSet<Str>>;

/// What is read from a database: the options that come before its name.
#[derive(Clone, Default)]
struct Filters {
    min_population: Option<Str>,
    /// Minimum population by country or region
    populations: Option<FxHashMap<Str, Str>>,
    /// Features that are kept regardless of the population
    keep: Option<Codes>,
    /// Features that are kept if the city is large enough
    keep_populated: Option<Codes>,
}

/// A database that is read.
pub(super) struct Database {
    pub file: Str,
    /// The lines of cities that are used
    pub kept: Vec<Str>,
    filters: Filters,
}

/// A region that is used in an option.
enum Region {
    /// It wasn't found yet. (This is also stored for its country.)
    Wanted,
    Found { code: Str, name: Str },
}

/// The settings from the arguments.
pub(super) struct Settings {
    pub databases: Vec<Database>,
    pub out_dir: Option<Str>,
    pub version: Str,
    pub verbose: bool,
    pub languages: Vec<Str>,
    /// Don't write files for other languages
    pub no_languages: bool,
    regions: FxHashMap<Str, Region>,
}

impl Filters {
    /// Replace the settings that `other` has.
    fn update(&mut self, other: Filters) {
        fn set<T>(old: &mut Option<T>, new: Option<T>) {
            if new.is_some() {
                *old = new;
            }
        }
        set(&mut self.min_population, other.min_population);
        set(&mut self.populations, other.populations);
        set(&mut self.keep, other.keep);
        set(&mut self.keep_populated, other.keep_populated);
    }
}

impl Database {
    fn new(file: Str, filters: Filters) -> Database {
        Database { file, kept: Vec::new(), filters }
    }

    /// The minimum population for all countries that have none of their own.
    pub fn min_population(&self) -> Str {
        self.filters.min_population.clone().unwrap_or_else(|| MIN_POPULATION.into())
    }

    /// Use the default features if none are given for all countries.
    fn set_default_features(&mut self) {
        for (codes, default) in
            [(&mut self.filters.keep, KEEP), (&mut self.filters.keep_populated, KEEP_POPULATED)]
        {
            codes.get_or_insert_default().entry(ANY.into()).or_insert_with(|| code_list(default));
        }
    }

    /// Is a city in the database if it has this feature code and population?
    ///
    /// The codes of regions have a dot in the options ("CA.08"), but here they are compared without it
    /// ("CA08"). So options for regions have no effect, as in ExifTool.
    pub fn wants(&self, country: &Str, region: &Str, code: &Str, population: &Str) -> bool {
        let region = strcat![country, region];
        let populations = self.filters.populations.as_ref();
        let min = populations.and_then(|p| p.get(&region).or_else(|| p.get(country))).cloned();
        let min = min.unwrap_or_else(|| self.min_population());
        let is_small = num::cmp(&Value::Str(population.clone()), &Value::Str(min)).is_some_and(|o| o.is_lt());
        // keep regardless of population
        let codes = if is_small { &self.filters.keep } else { &self.filters.keep_populated };
        let Some(codes) = codes else { return false };
        let codes = codes.get(&region).or_else(|| codes.get(country)).or_else(|| codes.get(ANY.as_bytes()));
        codes.is_some_and(|c| c.contains(code))
    }

    /// Print the settings.
    fn print(&self, regions: &FxHashMap<Str, Region>) {
        fn sorted<T>(map: Option<&FxHashMap<Str, T>>) -> Vec<(&Str, &T)> {
            let mut list: Vec<_> = map.into_iter().flatten().collect();
            list.sort_by(|a, b| b.0.cmp(a.0));
            list
        }
        let name = |key: &Str| match regions.get(key) {
            Some(Region::Found { name, .. }) => name.clone(),
            _ => key.clone(),
        };
        let list = |codes: &FxHashSet<Str>| {
            let mut codes: Vec<_> = codes.iter().cloned().collect();
            codes.sort();
            codes.join(&b',')
        };
        say(strcat!["Parameters for reading ", self.file, ":\n"]);
        say("  Minimum populations (??=any country):\n");
        say(strcat!["    ??=", self.min_population(), "\n"]);
        for (key, population) in sorted(self.filters.populations.as_ref()) {
            say(strcat!["    ", name(key), "=", population, "\n"]);
        }
        say("  Features to keep regardless of population:\n");
        for (key, codes) in sorted(self.filters.keep.as_ref()) {
            say(strcat!["    ", name(key), "=", list(codes), "\n"]);
        }
        say("  Features to keep for population >= minimum:\n");
        for (key, codes) in sorted(self.filters.keep_populated.as_ref()) {
            // (ExifTool doesn't show the name of the region here)
            say(strcat!["    ", key, "=", list(codes), "\n"]);
        }
    }

    /// Replace regions by their codes.
    fn use_region_codes(&mut self, regions: &FxHashMap<Str, Region>) {
        fn replace<T>(map: Option<&mut FxHashMap<Str, T>>, regions: &FxHashMap<Str, Region>) {
            let Some(map) = map else { return };
            let mut keys: Vec<Str> = map.keys().cloned().collect();
            keys.sort();
            for key in keys {
                let Some(Region::Found { code, .. }) = regions.get(&key) else { continue };
                if let Some(value) = map.remove(&key) {
                    map.insert(code.clone(), value);
                }
            }
        }
        replace(self.filters.populations.as_mut(), regions);
        replace(self.filters.keep.as_mut(), regions);
        replace(self.filters.keep_populated.as_mut(), regions);
    }
}

/// The codes in a list that is separated by commas.
fn code_list(codes: &str) -> FxHashSet<Str> {
    codes.split(',').map(Str::from).collect()
}

impl Settings {
    /// Process the arguments. `program` is the path of the program.
    pub fn parse(args: Vec<Str>, program: &Str, errors: &mut Errors) -> Step<Settings> {
        let mut s = Settings {
            databases: Vec::new(),
            out_dir: None,
            version: NEW_VERSION.into(),
            verbose: false,
            languages: LANGUAGES.map(Str::from).to_vec(),
            no_languages: false,
            regions: FxHashMap::default(),
        };
        let mut filters = Filters::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let Some(option) = arg.strip_prefix(b"-") else {
                let file = database_file(&arg, errors)?;
                s.databases.push(Database::new(file, std::mem::take(&mut filters)));
                continue;
            };
            let arg = match option {
                b"p" | b"c" | b"cp" | b"l" | b"o" | b"ver" => match args.next() {
                    Some(arg) => arg,
                    None => return errors.die(strcat!["Expecting argument for -", option, " option\n"]),
                },
                _ => Str::EMPTY,
            };
            match option {
                b"p" => s.set_population(&mut filters, &arg.uc(), *errors)?,
                b"c" => s.set_features(&mut filters.keep, KEEP, "c", &arg.uc(), *errors)?,
                b"cp" => s.set_features(&mut filters.keep_populated, KEEP_POPULATED, "cp", &arg.uc(), *errors)?,
                b"l" => s.set_languages(&arg.lc(), *errors)?,
                b"o" => s.out_dir = Some(arg),
                b"ver" => {
                    if ![OLD_VERSION, NEW_VERSION].iter().any(|v| arg == *v) {
                        return errors.die(strcat!["Unsupported version number ", arg, "\n"]);
                    }
                    s.version = arg;
                }
                b"v" => s.verbose = true,
                b"h" => {
                    s.print_help();
                    return Err(Stop { message: Str::EMPTY, status: 0 });
                }
                _ => return errors.die(strcat!["Unknown option '-", option, "'\n"]),
            }
        }
        match s.databases.last_mut() {
            // apply any remaining options to last database file
            Some(last) => last.filters.update(filters),
            None => s.databases.push(Database::new(default_database(program, errors)?, filters)),
        }
        s.databases.iter_mut().for_each(Database::set_default_features);
        Ok(s)
    }

    /// The `-p` option: "NUMBER" or "COUNTRIES=NUMBER".
    fn set_population(&mut self, filters: &mut Filters, arg: &Str, errors: Errors) -> Step {
        let is_number = |s: &[u8]| rx!(r"^\d+$").is_match(s);
        if !arg.contains(&b'=') {
            if !is_number(arg) {
                return errors.die("Expecting number for -p option\n");
            }
            filters.min_population = Some(arg.clone());
            return Ok(());
        }
        let mut parts = rx!("=").split(arg, 0).into_iter();
        let (countries, population) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        if !is_number(&population) {
            return errors.die("Expecting number on rhs of '=' for -p option\n");
        }
        for country in rx!(",").split(&countries, 0) {
            self.add_country(&country, "p", errors)?;
            filters.populations.get_or_insert_default().insert(country, population.clone());
        }
        Ok(())
    }

    /// The `-c` and `-cp` options: "CODES" or "COUNTRIES=CODES", where a sign in front of the codes means that they
    /// are added to the default ones, or removed from them.
    fn set_features(
        &mut self,
        keep: &mut Option<Codes>,
        default: &str,
        option: &str,
        arg: &Str,
        errors: Errors,
    ) -> Step {
        let mut parts = rx!("=").split(arg, 0).into_iter();
        let (countries, codes) = if arg.contains(&b'=') {
            (parts.next().unwrap_or_default(), parts.next().unwrap_or_default())
        } else {
            (ANY.into(), arg.clone())
        };
        let sign = codes.first().copied().filter(|b| b"-+".contains(b));
        let codes = rx!(",").split(&codes[usize::from(sign.is_some())..], 0);
        for country in rx!(",").split(&countries, 0) {
            if country != ANY {
                self.add_country(&country, option, errors)?;
            }
            let keep = keep.get_or_insert_default();
            if sign.is_none() {
                keep.insert(country.clone(), FxHashSet::default());
            }
            let keep = keep.entry(country).or_insert_with(|| code_list(default));
            for code in &codes {
                if sign == Some(b'-') {
                    keep.remove(code);
                } else {
                    keep.insert(code.clone());
                }
            }
        }
        Ok(())
    }

    /// Check the code of a country or region, and remember that the names of the regions are needed.
    fn add_country(&mut self, country: &Str, option: &str, errors: Errors) -> Step {
        let Some(m) = rx!(r"^([A-Z]{2}|\?\?)(\..+)?$").captures(country).filter(|m| option != "p" || &m[1] != b"??")
        else {
            return errors.die(strcat!["Invalid country/region '", country, "' for -", option, " option\n"]);
        };
        if country.len() > 2 {
            self.regions.insert(m.str(1), Region::Wanted);
            self.regions.insert(country.clone(), Region::Wanted);
        }
        Ok(())
    }

    /// The `-l` option: a list of languages, or of those to remove. ExifTool only removes the first one.
    fn set_languages(&mut self, arg: &Str, errors: Errors) -> Step {
        let languages = rx!(",").split(arg, 0);
        let Some(first) = languages.first() else {
            self.languages.clear();
            self.no_languages = true;
            return Ok(());
        };
        let Some(removed) = first.strip_prefix(b"-") else {
            self.languages = languages;
            return Ok(());
        };
        // (this may be a regular expression)
        match Regex::new(&strcat!["^", removed, "$"], "") {
            Ok(removed) => self.languages.retain(|l| !removed.is_match(l)),
            Err(e) => return errors.die(strcat![e, "\n"]),
        }
        Ok(())
    }

    /// Find the regions that are given by name or code.
    pub fn find_regions(&mut self, dir: &Str, errors: &mut Errors) -> Step {
        if self.regions.is_empty() {
            return Ok(());
        }
        let file = strcat![dir, "/", REGION_FILE];
        let Some(mut lines) = errors.open(&file) else {
            return errors.die(strcat!["Error opening ", file, "\n"]);
        };
        while let Some(line) = lines.read() {
            let items = Items::new(&line);
            let (code, name) = (items.get(0), items.get(1));
            let country = Str::from(code.split(|b| *b == b'.').next().unwrap_or_default());
            if !self.regions.contains_key(&country) {
                continue;
            }
            // allow the region code to be used, and also support the full name, with or without spaces
            let full = strcat![country, ".", name.uc()];
            let short = full.iter().copied().filter(|b| *b != b' ').collect::<Vec<u8>>().into();
            let Some(key) = [code.clone(), full, short].into_iter().find(|k| self.regions.contains_key(k)) else {
                continue;
            };
            self.regions.insert(key, Region::Found { code, name: strcat![country, ".", name] });
        }
        let missing = |(key, region): (&Str, &Region)| {
            (key.len() != 2 && matches!(region, Region::Wanted)).then(|| key.clone())
        };
        match self.regions.iter().filter_map(missing).min() {
            Some(region) => errors.die(strcat!["No matching region for ", region, "\n"]),
            None => Ok(()),
        }
    }

    /// Is an option for a region used?
    pub fn use_region_codes(&mut self) {
        for database in &mut self.databases {
            database.use_region_codes(&self.regions);
        }
    }

    /// Print all settings.
    pub fn print(&self) {
        let languages = Str::from(self.languages.join(&b','));
        let languages = if languages.truthy() { languages } else { "<none>".into() };
        say(strcat!["Languages to read from input database(s):\n  ", languages, "\n"]);
        for database in &self.databases {
            database.print(&self.regions);
        }
    }

    fn print_help(&self) {
        const INDENT: &str = "\n              ";
        let keep_populated = KEEP_POPULATED.replacen("PPLG,", &format!("{INDENT}PPLG,"), 1);
        let languages = Str::from(self.languages.join(&b','));
        let languages = languages.to_text().replacen("ja,", &format!("{INDENT}ja,"), 1);
        let version = &self.version;
        say(format!(
            "\
Description:  Build ExifTool Geolocation database.

Syntax:       build_geolocation [OPTIONS] [DBFILE] ...

Options:
  DBFILE    - Input database file name or directory.  Multiple input database
              files may be specified.  The -p, -c and -cp options apply to
              the database that comes after them on the command line.  The
              other input files are assumed to be in the same directory as
              the first database file.  Default is \"{DATABASE}\".
  -p POP    - Minimum population for cities to include.  POP may be a number
              or be of the form \"CC[,C2...]=###\" to set different limits for
              specific countries/regions, where CC and C2 are country codes
              with optional region name or code appended after a period (eg.
              \"CA.Ontario,US=500\" sets the minimum population to 500 for
              cities on Ontario Canada or the U.S.).  If a region is
              specified, either the full name or the geonames admin1 code may
              be used, and case and spaces are not significant.  May be
              multiple -p options for each input DBFILE.  Default is \"{MIN_POPULATION}\".
  -c CODE   - Feature codes to always include, regardless of population. CODE
              is a comma-separated list of feature codes, with an optional
              leading comma-separated list of country/region codes followed
              by an equals sign to apply only to specific countries.  The
              feature-code list may begin with a dash to remove entries from
              the default list, or a plus sign to add entries.  May be
              multiple -c options for each intput DBFILE.  Country/region and
              feature names are case insensitive.  Default is \"{KEEP}\".
  -cp CODE  - Additional features to include if above minimum population.
              Default is \"{keep_populated}\".
  -l LANG   - Alternate languages to read from {NAMES_FILE} if
              available.  These are used to generate {OUT_NAMES} an the
              {LANGUAGE_DIRECTORY} files.  LANG is a comma-separated list of language
              codes, starting with a dash to remove items from the default
              list.  May be set to an empty string to disable generation
              of alternate language files even if {NAMES_FILE}
              exists.  The same set of languages applies to all input
              database files.  Default is \"{languages}\".
  -o OUTDIR - Output directory name.  Default is the same directory as the
              first input database file.  A directory named {OUT_DIRECTORY}
              containing the output files will be created in this directory.
  -ver VER  - Version for output geolocation database (default is {version}).
  -v        - Verbose messages.
  -h        - Show this help.

Input files (download from https://download.geonames.org/export/dump/):
  {DATABASE}      - default database file (smaller files with names
                          like \"cities###.txt\" may be specified instead)
  {COUNTRY_FILE}       - mandatory country names file
  {REGION_FILE}  - mandatory region names file
  {SUBREGION_FILE}       - mandatory subregion names file
  {FEATURE_FILE}   - optional feature codes file(s)
  {NAMES_FILE}  - optional alternate names file (must exist to
                          to generate {OUT_NAMES} and {LANGUAGE_DIRECTORY} files)

Output files:
  {OUT_DIRECTORY}       - default output directory name
  {OUT_FILE}       - ExifTool database file
  {OUT_NAMES}          - alternate names file
  {LANGUAGE_DIRECTORY}               - directory for alternate language files

Author:
  Copyright 2024, Phil Harvey

  This is free software; you can redistribute it and/or modify it under the
  same terms as Perl itself.\n"
        ));
    }
}

/// The file for an argument: this may be the directory of the default database.
fn database_file(arg: &Str, errors: &mut Errors) -> Step<Str> {
    let file = if arg.is_empty() { b"." } else { &arg[..] };
    // use forward slashes
    let file: Vec<u8> = file.iter().map(|b| if *b == b'\\' { b'/' } else { *b }).collect();
    let file = Str::from(file.strip_suffix(b"/").unwrap_or(&file));
    let file = if errors.is_directory(&file) { strcat![file, "/", DATABASE] } else { file };
    if errors.exists(&file) {
        return Ok(file);
    }
    errors.die(strcat!["Error opening database ", file, "\n"])
}

/// The default database in the current directory, or in that of the program.
fn default_database(program: &Str, errors: &mut Errors) -> Step<Str> {
    if errors.exists(DATABASE.as_bytes()) {
        return Ok(DATABASE.into());
    }
    if let Some(i) = program.iter().rposition(|b| *b == b'/') {
        let file = strcat![&program[..=i], DATABASE];
        if errors.exists(&file) {
            return Ok(file);
        }
    }
    errors.die(format!("Database \"{DATABASE}\" not found.  Use -h option for help.\n"))
}
