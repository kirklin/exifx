// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the modules with the translations of names.

use super::*;
use super::output::{Names, Output};
use crate::value::sprintf::sprintf;
use crate::warnings::catch_warnings;

/// Labels of the flags of names, by their bits.
const FLAG_LABELS: [&str; 4] = ["preferred", "short", "colloquial", "historic"];

const KINDS: [(Kind, &str); 4] =
    [(Kind::City, "City"), (Kind::Region, "Region"), (Kind::Subregion, "Subregion"), (Kind::Country, "Country")];

impl Builder {
    /// Write a module for each language, and remove those that were there before. Returns their size.
    pub(super) fn write_languages(&mut self, names: &Names) -> Step<u64> {
        let dir = strcat![self.out_dir, "/", LANGUAGE_DIRECTORY];
        self.remove_modules(&dir);
        if self.settings.no_languages {
            self.errors.note(std::fs::remove_dir(path(&dir)));
            return Ok(0);
        }
        let count = self.translations.len();
        say(strcat!["Writing ", count.to_string(), " language files to ", dir, "...\n"]);
        self.errors.note(std::fs::create_dir(path(&dir)));
        let mut size = 0;
        for (language, translations) in std::mem::take(&mut self.translations) {
            let module = language.replace('-', "_");
            let file = strcat![dir, "/", module, ".pm"];
            let Some(out) = self.errors.create(&file) else {
                return self.errors.die(format!("Error creating {module}.pm\n"));
            };
            let mut out = Output::new(out);
            self.write_language(&mut out, &module, translations, names)?;
            if let Some(features) = self.features.translated.get(language.as_bytes()) {
                out.write("\n\t# feature types\n");
                for (code, name) in features {
                    out.write(strcat!["\t", code, " => '", escape(name), "',\n"]);
                }
            }
            out.write(");\n\n1; #end\n");
            size += out.close(&file, &mut self.errors)?;
        }
        if self.settings.verbose {
            self.print_flags();
        }
        Ok(size)
    }

    /// Remove the modules of the last run.
    fn remove_modules(&mut self, dir: &Str) {
        for entry in self.errors.note(std::fs::read_dir(path(dir))).into_iter().flatten().flatten() {
            let name = path_bytes(entry.file_name().as_ref());
            if name.ends_with(b".pm") && !name.starts_with(b".") {
                self.errors.note(std::fs::remove_file(entry.path()));
            }
        }
    }

    /// Write the translations into one language.
    fn write_language(
        &self,
        out: &mut Output,
        module: &str,
        translations: BTreeMap<Str, Vec<Str>>,
        names: &Names,
    ) -> Step {
        out.write(format!("# Geolocation language translations for {module}\n"));
        out.write("#\n# Based on Creative Commons database from geonames.org\n\n");
        out.write(format!("%Image::ExifTool::GeoLang::{module}::Translate = (\n"));
        for (name, mut places) in translations {
            places.sort();
            let places: Vec<(&[u8], &[u8])> = places.iter().map(|p| split_place(p)).collect();
            let mut is_first = true;
            // use the most common translation for all places, then add the others with the code of the place
            for translation in by_frequency(&places) {
                for (code, _) in places.iter().filter(|(_, t)| *t == translation) {
                    if translation.contains(&b'\\') {
                        return self.errors.die("Backslash in translated name\n");
                    }
                    // (don't add general translation if name is qualified with brackets)
                    if is_first && !translation.contains(&b'(') {
                        out.write(strcat!["\t'", escape(name.as_bytes()), "' => '", escape(translation), "',\n"]);
                        is_first = false;
                        break;
                    }
                    out.write(translation_of_place(&name, code, translation, names));
                }
            }
        }
        Ok(())
    }

    /// Print how many places have each kind of name.
    fn print_flags(&self) {
        for (kind, name) in KINDS {
            let counts = &self.flag_counts[kind as usize];
            say(format!("{name} flags:\n"));
            say(format!("  0x00 - {}\n", counts.get(&0).unwrap_or(&0)));
            // (ExifTool uses the labels in this order, also if there are none with one of the first flags)
            let mut labels = FLAG_LABELS.iter();
            for bit in 0..FLAG_LABELS.len() {
                let count: usize = counts.iter().filter(|(flags, _)| *flags >> bit & 1 == 1).map(|(_, n)| n).sum();
                if let Some(label) = (count != 0).then(|| labels.next()).flatten() {
                    say(format!("  0x{:02x} - {count} ({label})\n", 1 << bit));
                }
            }
        }
    }
}

/// The code of a place and the translation of its name.
fn split_place(place: &[u8]) -> (&[u8], &[u8]) {
    let end = place.iter().position(|b| *b == b',').unwrap_or(place.len());
    (&place[..end], place.get(end + 1..).unwrap_or_default())
}

/// All translations of a name: the most common one first, then the shortest one.
fn by_frequency<'a>(places: &[(&[u8], &'a [u8])]) -> Vec<&'a [u8]> {
    let mut counts: FxHashMap<&[u8], usize> = FxHashMap::default();
    for (_, translation) in places {
        *counts.entry(translation).or_default() += 1;
    }
    let mut all: Vec<_> = counts.into_iter().collect();
    all.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), name.len(), *name));
    all.into_iter().map(|(name, _)| name).collect()
}

/// The translation of the name of a single place. The key is one of
///
/// - "CCRegion,Subregion,City" for a city,
/// - "CCRegion," for a region, or "CCRR,", with the code of the region, for a subregion,
/// - "CC," for a country.
fn translation_of_place(name: &Str, code: &[u8], translation: &[u8], names: &Names) -> Str {
    let translation = escape(translation);
    if code.is_empty() {
        // (this is used as a format in ExifTool)
        let country = names.countries.get(name).cloned().unwrap_or_default();
        let line = strcat!["\t'", country, ",' => '", translation, "',\n"];
        return catch_warnings(|| sprintf(&line, &[]));
    }
    let Some(end) = code.iter().position(|b| *b == b'.') else {
        return strcat!["\t'", code, escape(name), ",' => '", translation, "',\n"];
    };
    // use the names of the region and subregion instead of the code
    let subregion = names.subregions.get(code).cloned().unwrap_or_default();
    let region = match names.regions.get(&code[..end]).filter(|n| n.truthy()) {
        Some(name) => strcat![&code[..2.min(end)], name],
        None => code[..end].into(),
    };
    strcat!["\t'", escape(&region), ",", escape(&subregion), ",", escape(name), "' => '", translation, "',\n"]
}

/// Escape the quotes in a string.
fn escape(text: &[u8]) -> Str {
    let mut out = Vec::with_capacity(text.len());
    for b in text {
        if *b == b'\'' {
            out.push(b'\\');
        }
        out.push(*b);
    }
    out.into()
}
