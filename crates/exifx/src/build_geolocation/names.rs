// SPDX-License-Identifier: GPL-3.0-or-later
//! The names of features, countries and regions, and names in other languages.

use super::*;
use crate::perl::unicode::cases;
use crate::rx;

/// Codes of features with a fixed index in the database.
const FEATURES: [&str; 19] = [
    "Other", "PPL", "PPLA", "PPLA2", "PPLA3", "PPLA4", "PPLA5", "PPLC", "PPLCH", "PPLF", "PPLG", "PPLH", "PPLL", "PPLQ",
    "PPLR", "PPLS", "PPLW", "PPLX", "STLMT",
];

/// Largest index of a feature code.
const MAX_FEATURE: usize = 0x3f;

/// Flags of the names of a place, by their column in the file.
const FLAGS: [(usize, u8); 4] = [(4, 1), (5, 2), (6, 4), (7, 8)];

impl Features {
    pub(super) fn new() -> Features {
        let codes = FEATURES.map(PStr::from).to_vec();
        let index = codes.iter().cloned().zip(0..).collect();
        Features { codes, index, names: FxHashMap::default(), translated: FxHashMap::default() }
    }

    /// The index of a feature code. "Other" (0) isn't one, like all unknown codes.
    pub(super) fn index(&self, code: &PStr) -> Option<usize> {
        self.index.get(code).copied().filter(|i| *i != 0)
    }

    /// Are there as many codes as the database can have?
    pub(super) fn is_full(&self) -> bool {
        self.codes.len() > MAX_FEATURE
    }

    /// Add a new code.
    pub(super) fn add(&mut self, code: &PStr) {
        self.index.insert(code.clone(), self.codes.len());
        self.codes.push(code.clone());
    }
}

impl Place {
    /// Add a name, unless there is one that differs only in case.
    fn add_alternate(&mut self, name: &PStr) {
        // (names have a line feed if they are in the last column)
        let is_same = |n: &[u8]| n.eq_ignore_ascii_case(name);
        if !self.alternates.iter().any(|n| is_same(n) || n.strip_suffix(b"\n").is_some_and(is_same)) {
            self.alternates.push(name.clone());
        }
    }
}

impl Builder {
    /// Read the names of the features. They are optional.
    pub(super) fn read_feature_names(&mut self) {
        let Some(mut lines) = self.open(FEATURE_FILE) else {
            say(pcat!["Not found: ", self.dir, "/", FEATURE_FILE, "\n"]);
            say("--> Not storing feature type names\n");
            return;
        };
        say(pcat!["Reading ", self.dir, "/", FEATURE_FILE, "\n"]);
        while let Some(line) = lines.read() {
            let items = Items::new(&line);
            let code = without_class(&items.get(0));
            if self.features.index(&code).is_some() {
                self.features.names.insert(code, english_title(&items.get(1)));
            }
        }
    }

    /// Read the names of the features in the other languages.
    fn read_translated_features(&mut self) {
        if self.features.names.is_empty() {
            return;
        }
        for language in self.settings.languages.clone() {
            if language == "en" {
                continue;
            }
            let file = pcat![self.dir, "/", FEATURE_FILE];
            let Some(file) = rx!(r"_en\.").replace(&file, |_| pcat!["_", language, "."]) else { continue };
            let Some(mut lines) = self.errors.open(&file) else { continue };
            say(pcat!["Reading ", file, "\n"]);
            while let Some(line) = lines.read() {
                let items = Items::new(&line);
                let code = without_class(&items.get(0));
                let Some(english) = self.features.names.get(&code).filter(|n| n.truthy()) else { continue };
                let name = title(&items.get(1));
                if name != *english {
                    self.features.translated.entry(language.clone()).or_default().insert(code, name);
                }
            }
        }
    }

    /// Read the countries that have cities in the database.
    pub(super) fn read_countries(&mut self) -> Step {
        let mut lines = self.open_needed(COUNTRY_FILE)?;
        say(pcat!["Reading ", self.dir, "/", COUNTRY_FILE, "\n"]);
        let mut count = 0;
        while let Some(line) = lines.read() {
            if line.starts_with(b"#") {
                continue;
            }
            let items = Items::new(&line);
            if self.used.countries.contains(&items.get(0)) {
                self.places.insert(items.get(16), Place::default());
                self.order.countries.insert(items.get(0), count); // (entry 0 is the first country)
                count += 1;
            }
        }
        self.show_count(count, "countries ");
        if count > 0x100 {
            return self.errors.die("Too many countries!\n"); // (no default 0 entry)
        }
        Ok(())
    }

    /// Read the regions that have cities in the database.
    pub(super) fn read_regions(&mut self) -> Step {
        let mut lines = self.open_needed(REGION_FILE)?;
        say(pcat!["Reading ", self.dir, "/", REGION_FILE, "\n"]);
        let mut count = 0;
        while let Some(line) = lines.read() {
            let items = Items::chomped(&line);
            let code = region_code(&items.get(0));
            if self.used.regions.contains(&code) {
                self.places.insert(items.get(3), Place::default());
                count += 1; // (entry 0 is default "" region)
                self.order.regions.insert(code, count);
            }
        }
        self.show_count(count, "regions   ");
        if count > 0xfff {
            return self.errors.die("Too many regions!\n"); // (account for default 0 entry)
        }
        Ok(())
    }

    /// Read the subregions that have cities in the database.
    pub(super) fn read_subregions(&mut self) -> Step {
        let mut lines = self.open_needed(SUBREGION_FILE)?;
        say(pcat!["Reading ", self.dir, "/", SUBREGION_FILE, "\n"]);
        let mut count = 0;
        while let Some(line) = lines.read() {
            let items = Items::chomped(&line);
            let code = subregion_code(&items.get(0));
            if self.used.subregions.contains(&code) {
                self.places.insert(items.get(3), Place::default());
                count += 1; // (entry 0 is default "" subregion)
                self.order.subregions.insert(code, count);
            }
        }
        self.show_count(count, "subregions");
        if count > if self.is_old_version() { 0x7fff } else { 0xffff } {
            if count > 0xffff {
                return self.errors.die("Too many subregions!\n");
            }
            self.settings.version = NEW_VERSION.into();
            warn("Too many subregions for version 1.02, writing as 1.03 instead.\n");
        }
        Ok(())
    }

    fn show_count(&self, count: usize, what: &str) {
        if self.settings.verbose {
            say(format!("  {count:06} {what} (0x{count:04x})\n"));
        }
    }

    /// Read the names of all places in other languages, if there is a file with them.
    pub(super) fn read_alternate_names(&mut self) {
        let lines = if self.settings.no_languages { None } else { self.open(NAMES_FILE) };
        let Some(mut lines) = lines else {
            if !self.settings.no_languages {
                say(pcat!["Not found: ", self.dir, "/", NAMES_FILE, "\n--> "]);
            }
            say("Not writing alternate languages\n");
            self.settings.no_languages = true;
            return;
        };
        say(pcat!["Reading ", self.dir, "/", NAMES_FILE, "...   0%"]);
        let languages: FxHashSet<PStr> = self.settings.languages.iter().cloned().collect();
        // priority of the best name by language and place
        let mut priorities: FxHashMap<(PStr, PStr), u8> = FxHashMap::default();
        while let Some(line) = lines.read() {
            self.show_progress(lines.position, lines.size);
            self.add_name(&Items::new(&line), &languages, &mut priorities);
        }
        say("\x08\x08\x08\x08Done.\n");
        self.read_translated_features();
    }

    /// Add a name of a place in some language.
    ///
    /// The columns are: ID, ID of the place, language, name, and whether it is preferred, short, colloquial, and
    /// historic.
    fn add_name(&mut self, items: &Items, languages: &FxHashSet<PStr>, priorities: &mut FxHashMap<(PStr, PStr), u8>) {
        let (id, language, name) = (items.get(1), items.get(2).lc(), items.get(3));
        let Some(place) = self.places.get_mut(&id) else { return };
        if language.truthy() && !languages.contains(&language) {
            return;
        }
        place.add_alternate(&name);
        if !language.truthy() {
            return;
        }
        // keep only the best translation for this name for each language
        let is_set = |i: usize| items.get(i).truthy();
        let flags = FLAGS.iter().filter(|(i, _)| is_set(*i)).fold(0, |flags, (_, flag)| flags | flag);
        *self.flags.entry(id.clone()).or_default() |= flags;
        if is_set(6) || is_set(7) {
            return; // ignore colloquial and historic names
        }
        // give more weight to preferred name and less weight to short name
        let priority = if is_set(4) { 2 } else { 0 } + u8::from(!is_set(5));
        let best = priorities.entry((language.clone(), id)).or_default();
        if *best > priority {
            return;
        }
        *best = priority;
        // save language-specific name for this feature, removing commas
        place.names.insert(language, without_commas(&name));
    }
}

/// Remove the class of a feature ("P.PPL").
fn without_class(code: &PStr) -> PStr {
    rx!(r"^.\.").replace(code, |_| PStr::EMPTY).unwrap_or_else(|| code.clone())
}

/// The code of a region without the dot: "CA.08" is "CA08".
pub(super) fn region_code(code: &PStr) -> PStr {
    code.iter().copied().filter(|b| *b != b'.').collect::<Vec<u8>>().into()
}

/// The code of a subregion without the first dot: "CA.08.3510" is "CA08.3510".
pub(super) fn subregion_code(code: &PStr) -> PStr {
    match code.iter().position(|b| *b == b'.') {
        Some(i) => pcat![&code[..i], &code[i + 1..]],
        None => code.clone(),
    }
}

/// Write a name in English with capital letters, except for small words.
fn english_title(name: &PStr) -> PStr {
    let name = name.ucfirst();
    let name = rx!(" ([a-z])").replace_all(&name, |m| pcat![" ", m[1].to_ascii_uppercase()]).unwrap_or(name);
    let small = rx!(r"(.)\b(Of|Or|A|An|On|In|The|By|For|And)\b");
    small.replace_all(&name, |m| pcat![m[1], m[2].to_ascii_lowercase()]).unwrap_or(name)
}

/// Write a name in any language with a capital letter at the start of each word.
fn title(name: &PStr) -> PStr {
    let Ok(text) = std::str::from_utf8(name) else {
        // (only ASCII characters are letters if it isn't UTF-8)
        let name = name.ucfirst();
        return rx!(" (.)").replace_all(&name, |m| pcat![" ", m[1].to_ascii_uppercase()]).unwrap_or(name);
    };
    let mut chars = text.chars();
    let mut out: String = chars.next().map(cases::title_case).unwrap_or_default();
    // (after a space that isn't capitalized itself)
    let mut after_space = out == " ";
    for c in chars {
        if after_space && c != '\n' {
            out.extend(c.to_uppercase());
            after_space = false;
        } else {
            out.push(c);
            after_space = c == ' ';
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Results of the same expressions in Perl.
    #[test]
    fn titles() {
        for (name, english, other) in [
            ("populated place", "Populated Place", "Populated Place"),
            ("section of a town  or  the city", "Section of a Town  or  the City", "Section Of A Town  or  the City"),
            ("a an and or", "A an and or", "A An And Or"),
            ("the end-of the -a", "The End-of the -a", "The End-of The -a"),
            ("", "", ""),
            (" lead", " Lead", " Lead"),
            ("ßa ßb ǆ ǆ", "ßa ßb ǆ ǆ", "Ssa SSb Ǆ Ǆ"),
            ("ǆa élan été", "ǆa élan été", "ǅa Élan Été"),
        ] {
            let name = PStr::from(name);
            assert_eq!((english_title(&name), title(&name)), (english.into(), other.into()), "{name}");
        }
        assert_eq!(title(&PStr::from(&b"\xe9t\xe9 \xe9t\xe9 x"[..])), &b"\xe9t\xe9 \xe9t\xe9 X"[..]);
    }
}
