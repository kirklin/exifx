// SPDX-License-Identifier: GPL-3.0-or-later
//! New values from a CSV or JSON file with entries for many files (`-csv=FILE`, `-json=FILE`).

use super::bytes::{cat, is_word};
use super::names::abs_path;
use super::state::{Command, Database};
use crate::engine::ExifTool;
use crate::engine::value::{ordered_keys, ValueType};
use crate::value::{Hv, Str, Value};
use crate::warnings::catch_warnings;
use crate::write::writer::{SetArg, SetOpts};

/// Tags of a database entry, as if they had been read from a file. The names of tags with a
/// ValueConv value end with "#".
#[derive(Default)]
struct DatabaseTags {
    print_conv: Option<ExifTool>,
    value_conv: Option<ExifTool>,
}

impl Command {
    /// Set the new values for a file from the imported database. Returns false, after a warning,
    /// if there is no entry for this file.
    pub fn set_from_database(&mut self, et: &mut ExifTool, file: &Str) -> bool {
        let is_json = self.csv == Some(Database::Json);
        let db_name = self.csv.map_or("", Database::name);
        // force UTF-8 if the database was JSON
        let charset = et.option("Charset");
        if is_json {
            et.set_option("Charset", "UTF8");
        }
        let mut found = false;
        let mut selected = DatabaseTags::default();
        // read tags for SourceFile '*' plus the specific file
        for name in ["*".into(), self.convert_file_name(et, file)] {
            let Some(entry) = self.database_entry(&name, &et.options.windows_long_path) else { continue };
            found = true;
            if self.verbose() != 0 {
                self.say(format!("Setting new values from {db_name} database\n"));
                if !self.tags.is_empty() {
                    self.say(cat!["Including tags: ", self.tags.join(&b' '), "\n"]);
                }
                if !self.db_exclude.is_empty() {
                    self.say(cat!["Excluding tags: ", self.db_exclude.join(&b' '), "\n"]);
                }
            }
            if self.tags.is_empty() {
                self.set_all_values(et, &entry);
            } else {
                selected.add(&entry);
            }
        }
        // set specified tags now
        let mut opts = SetOpts { add_value: self.w.db_add, replace: Some(0), ..SetOpts::default() };
        let excluded = self.db_exclude.iter().map(|t| SetArg::Tag(cat!["-", t].into())); // add back leading dashes
        let tags: Vec<SetArg> = self.tags.iter().cloned().map(SetArg::Tag).chain(excluded).collect();
        for (source, ty) in [(selected.print_conv, None), (selected.value_conv, Some(ValueType::ValueConv))] {
            if let Some(mut source) = source {
                opts.ty = ty;
                let args: Vec<SetArg> = [SetArg::Opts(opts.clone())].into_iter().chain(tags.iter().cloned()).collect();
                catch_warnings(|| et.set_new_values_from(&mut source, &args));
            }
        }
        if is_json {
            et.set_option("Charset", charset);
        }
        if !found {
            self.warn(cat!["No SourceFile '", file, "' in imported ", db_name, " database\n"]);
            if let Some(path) = abs_path(file, &et.options.windows_long_path).filter(|p| p != file) {
                self.warn(cat!["(full path: '", path, "')\n"]);
            }
        }
        found
    }

    /// Entry of the database for a file, which may be under its absolute path or in lower case.
    fn database_entry(&self, name: &Str, long_path: &Value) -> Option<Hv> {
        let get = |name: &[u8]| self.w.database.get(name).filter(|v| v.truthy());
        let lower = |name: &Str| name.to_ascii_lowercase();
        let entry = get(name).or_else(|| {
            if *name == "*" {
                return None;
            }
            // (don't convert the file name here, so the path may be a mix of encodings)
            let path = abs_path(name, long_path);
            let path = path.as_ref();
            path.and_then(|p| get(p)).or_else(|| get(&lower(name))).or_else(|| get(&lower(path?)))
        })?;
        entry.as_hash().map(|h| h.clone())
    }

    /// Set all values of a database entry except for those that are excluded.
    fn set_all_values(&self, et: &mut ExifTool, entry: &Hv) {
        let excluded: Vec<Excluded> = self.db_exclude.iter().map(|t| Excluded::new(t)).collect();
        let opts = SetOpts {
            protected: 1,
            add_value: self.w.db_add,
            protect_saved: Some(self.w.db_save_count),
            ..SetOpts::default()
        };
        // run through tags in database order
        for tag in ordered_keys(entry) {
            if is_file_tag(&tag) || excluded.iter().any(|e| e.matches(&tag)) {
                continue;
            }
            let val = entry.get(&tag).cloned().unwrap_or_default();
            let (_, msg) = catch_warnings(|| et.set_new_value(&tag, val, &opts));
            if let Some(msg) = msg.filter(|_| self.verbose() != 0) {
                self.warn(cat![msg, "\n"]);
            }
        }
    }
}

impl DatabaseTags {
    /// Add the tags of a database entry.
    fn add(&mut self, entry: &Hv) {
        for tag in ordered_keys(entry) {
            if is_file_tag(&tag) {
                continue;
            }
            let mut groups: Vec<Str> = tag.split(|&b| b == b':').map(Str::from).collect();
            let name = groups.pop().unwrap_or_default();
            while groups.len() < 2 {
                groups.insert(0, "All".into());
            }
            // handle ValueConv tags separately
            let (et, name) = match name.strip_suffix(b"#") {
                Some(name) => (&mut self.value_conv, name.into()),
                None => (&mut self.print_conv, name),
            };
            let val = entry.get(&tag).cloned().unwrap_or_default();
            let mut groups = groups.into_iter();
            et.get_or_insert_with(ExifTool::new).found_tag_in(&name, val, groups.next(), groups.next());
        }
    }
}

/// Is this a tag for the name of the file, which must not be written?
fn is_file_tag(tag: &[u8]) -> bool {
    let mut parts = tag.rsplit(|&b| b == b':');
    let name = parts.next().unwrap_or_default();
    [&b"SourceFile"[..], b"Directory", b"FileName"].iter().any(|n| name.eq_ignore_ascii_case(n))
        && parts.all(|g| !g.is_empty() && g.iter().all(|&b| is_word(b) || b == b'-'))
}

/// A tag that isn't imported. All parts of the name may have wildcards.
struct Excluded {
    groups: Vec<Str>,
    name: Str,
}

impl Excluded {
    fn new(tag: &[u8]) -> Excluded {
        // remove illegal characters
        let tag: Vec<u8> = tag.iter().copied().filter(|&b| is_word(b) || b"-:#?*".contains(&b)).collect();
        let mut parts: Vec<&[u8]> = tag.split(|&b| b == b':').collect();
        let name = parts.pop().unwrap_or_default();
        parts.retain(|g| !g.eq_ignore_ascii_case(b"all")); // remove 'all' group names
        // convert 'all' tag name to '*'
        let name: &[u8] = match name.to_ascii_lowercase().as_slice() {
            b"all" => b"*",
            b"all#" => b"*#",
            _ => name,
        };
        Excluded { groups: parts.into_iter().map(Str::from).collect(), name: name.into() }
    }

    fn matches(&self, tag: &[u8]) -> bool {
        if self.groups.is_empty() {
            // no group specified, so match by tag name only (but the wildcards also match a part
            // of the name with groups: "e*" is the same as "exif:all")
            return without_groups(tag).any(|t| wildcard_match(&self.name, t));
        }
        let groups: Vec<&[u8]> = tag.split(|&b| b == b':').collect();
        let Some((name, groups)) = groups.split_last() else { return false };
        // tag name must match, and each specified group name must match a group of the entry
        wildcard_match(&self.name, name) && self.groups.iter().all(|e| groups.iter().any(|g| wildcard_match(e, g)))
    }
}

/// A tag with all of its groups, without the first one, without the first two, and so on.
fn without_groups(tag: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::successors(Some(tag), |tag| {
        let i = tag.iter().position(|&b| b == b':').filter(|&i| i > 0)?;
        tag[..i].iter().all(|&b| is_word(b) || b == b'-').then(|| &tag[i + 1..])
    })
}

/// Does a name match a pattern with the wildcards "?" and "*"? The case is ignored.
fn wildcard_match(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|i| wildcard_match(rest, &name[i..])),
        Some((&p, rest)) => {
            name.split_first().is_some_and(|(c, n)| (p == b'?' || p.eq_ignore_ascii_case(c)) && wildcard_match(rest, n))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_tags() {
        let excluded = |tag: &str, name: &str| Excluded::new(tag.as_bytes()).matches(name.as_bytes());
        assert!(excluded("artist", "EXIF:Artist"));
        assert!(excluded("*date*", "EXIF:CreateDate"));
        assert!(excluded("all:all", "XMP:Title"));
        assert!(excluded("exif:all", "EXIF:IFD0:Make"));
        assert!(excluded("All:EXIF:Mak?", "EXIF:Make"));
        assert!(!excluded("exif:all", "Make"));
        assert!(!excluded("xmp:exif:make", "EXIF:Make"));
        assert!(!excluded("mak", "Make"));
        assert!(excluded("e*", "EXIF:Make"));
        assert!(excluded("i*e", "EXIF:IFD0:Make"));
        assert!(excluded("exif?make", "EXIF:Make"));
        assert!(!excluded("xmp*", "EXIF:Make"));
        assert!(is_file_tag(b"System:Filename"));
        assert!(!is_file_tag(b"FileName2"));
    }
}
