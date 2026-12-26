// SPDX-License-Identifier: GPL-3.0-or-later
//! Composite tags: values calculated from other tags.
//!
//! The raw value of a Composite tag is a hash with the keys of the tags it is calculated
//! from. Their values are only looked up when the Composite tag is converted.

use super::{globals, ExifTool};
use super::info::split_group;
use super::table::{get_tag_table, Table};
use super::tag::{TagId, TagRef};
use crate::value::ToSize;
use crate::value::{HashRef, Hv, Str, Value};
use crate::warnings::warn;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;

/// Definition of a Composite tag.
pub fn get_composite_tag_info(name: &str) -> Option<TagRef> {
    let id = globals::with(|g| g.composite_id.get(&TagId::from(name))?.first().cloned())?;
    get_tag_table("Composite")?.info(id)
}

/// State while Composite tags are built.
#[derive(Default)]
struct Builder {
    /// Names of the tags which haven't been built in this pass.
    not_built: FxHashSet<Str>,
    /// Try once more, ignoring Composite tags that would inhibit a tag.
    all_built: bool,
    /// Build only the tags that need others from alternate files.
    alt_only: bool,
    /// Tag keys by document number, for each tag used by a tag of sub-documents.
    by_doc: FxHashMap<Str, Vec<Option<Str>>>,
}

/// The tags that a Composite tag is calculated from.
#[derive(Default)]
struct Sources {
    keys: Vec<(usize, Str)>,
    /// Can the tag be built? `None` if none of the tags was found, but all are optional.
    found: Option<bool>,
    /// At least one of the tags is in an alternate file.
    needs_alt: bool,
}

type TagList = Option<&'static [(usize, &'static str)]>;

/// The tag with a number in one of the lists of a Composite tag.
fn item(list: TagList, index: usize) -> Option<&'static str> {
    list?.iter().find(|(i, _)| *i == index).map(|(_, tag)| *tag)
}

/// Remove a family 3 group name ("Main" or "Doc1") from a tag. Returns the number of the document.
fn split_doc(tag: &[u8]) -> Option<(usize, Str)> {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    (0..tag.len()).find_map(|i| {
        if i > 0 && is_word(tag[i - 1]) {
            return None;
        }
        let rest = &tag[i..];
        let (len, doc) = if rest.starts_with(b"Main:") {
            (5, 0)
        } else {
            let digits = rest.strip_prefix(b"Doc")?.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits == 0 || rest.get(3 + digits) != Some(&b':') {
                return None;
            }
            (4 + digits, Value::from(&rest[3..3 + digits]).to_int().to_size())
        };
        Some((doc, [&tag[..i], &rest[len..]].concat().into()))
    })
}

/// Name of a family 8 group ("File1") in a tag.
fn alt_file(tag: &[u8]) -> Option<&[u8]> {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    (0..tag.len()).find_map(|i| {
        let rest = tag.get(i..i + 4).filter(|s| s.eq_ignore_ascii_case(b"file"))?;
        let digits = tag[i + rest.len()..].iter().take_while(|b| b.is_ascii_digit()).count();
        let end = i + 4 + digits;
        let ok = digits > 0 && tag.get(end) == Some(&b':') && (i == 0 || !is_word(tag[i - 1]));
        ok.then(|| &tag[i..end])
    })
}

impl ExifTool {
    /// Calculate Composite tags. With `alt_only`, only those which require tags from alternate files.
    ///
    /// Tag values are calculated in alphabetical order unless a tag Require's or Desire's
    /// another Composite tag, in which case the calculation is deferred until after the
    /// other tag is calculated.
    pub fn build_composite_tags(&mut self, alt_only: bool) {
        let Some(table) = get_tag_table("Composite") else { return };
        self.set("BuildingComposite", 1);
        let mut tags = table.text_order();
        let mut b = Builder { alt_only, ..Builder::default() };
        for pass in 0.. {
            b.not_built = tags.iter().filter_map(|id| Some(table.info(id)?.name())).collect();
            let deferred: Vec<TagId> =
                tags.iter().filter(|id| self.build_composite(&mut b, table, id).is_none()).cloned().collect();
            if deferred.is_empty() {
                break;
            }
            if pass > 0 && deferred.len() == tags.len() {
                if b.all_built {
                    // everything was deferred in the last pass,
                    // must be a circular dependency
                    warn("Circular dependency in Composite tags\n");
                    break;
                }
                b.all_built = true; // try once more, ignoring Composite Inhibit tags
            }
            tags = deferred.into(); // calculate deferred tags now
        }
        self.delete("BuildingComposite");
    }

    /// Build a tag for the main document and all sub-documents, if possible. `None` if
    /// this has to wait until another tag is built.
    fn build_composite(&mut self, b: &mut Builder, table: Table, id: &TagId) -> Option<()> {
        let Some(info) = self.get_tag_info(table, id) else { return Some(()) };
        let name = info.name();
        let sub_doc = info.get("SubDoc");
        let has_docs = sub_doc.truthy() && self.doc_count != 0;
        let mut doc = 0;
        // loop through sub-documents if necessary
        loop {
            let src = self.source_keys(b, &info, has_docs.then_some(doc as usize))?;
            // stop now if this requires alternate tags and we aren't building them
            if src.needs_alt != b.alt_only {
                return Some(());
            }
            if doc > 0 {
                if src.found == Some(true) {
                    self.doc_num = Value::Int(doc);
                    self.store_composite(&info, src.keys);
                    self.doc_num = Value::Undef;
                }
                doc += 1;
                if doc > self.doc_count {
                    return Some(());
                }
                continue;
            }
            match src.found {
                Some(true) => {
                    b.not_built.remove(&name); // this tag is OK to build now
                    self.store_composite(&info, src.keys);
                }
                Some(false) => {}
                None => {
                    b.not_built.remove(&name); // tag can't be built anyway
                }
            }
            if !has_docs || !self.may_have_sub_docs(&info, &sub_doc) {
                return Some(());
            }
            doc = 1; // go ahead and process the 1st sub-document
        }
    }

    /// Is there a chance to build a tag for sub-documents? (Processing them can be very
    /// time-consuming if there are many.)
    fn may_have_sub_docs(&self, info: &TagRef, sub_doc: &Value) -> bool {
        let exists = |tag: &str| {
            let name = tag.rsplit(':').next().unwrap_or(tag);
            self.value.get(name.as_bytes()).is_some_and(Value::is_defined)
        };
        if let Some(require) = info.require() {
            return require.iter().all(|(_, tag)| exists(tag));
        }
        // at least one of the specified desire tags must exist
        let desire = info.desire();
        match sub_doc.as_list() {
            Some(l) => l.iter().filter_map(|i| item(desire, i.to_int().to_size())).any(exists),
            None => desire.unwrap_or_default().iter().any(|(_, tag)| exists(tag)),
        }
    }

    /// Find the Require'd and Desire'd tags of a Composite tag. `doc` is the number of the
    /// document if the tag may be built for sub-documents.
    fn source_keys(&mut self, b: &mut Builder, info: &TagRef, doc: Option<usize>) -> Option<Sources> {
        let (require, desire, inhibit) = (info.require(), info.desire(), info.inhibit());
        let mut src = Sources::default();
        for index in 0.. {
            let is_required = item(require, index).is_some();
            let inhibits = item(inhibit, index).is_some();
            let tag = item(require, index).or_else(|| item(desire, index)).or_else(|| item(inhibit, index));
            let Some(tag) = tag else {
                // allow Composite with no Require'd or Desire'd tags
                if index == 0 {
                    src.found = Some(true);
                }
                break;
            };
            let key = if let Some(doc) = doc {
                let (doc, tag) = split_doc(tag.as_bytes()).unwrap_or_else(|| (doc, tag.into()));
                self.key_in_doc(b, &tag, doc)
            } else if let Some((group, name)) = split_group(tag.as_bytes()) {
                // defer only until all other tags are built if
                // we are inhibiting based on another Composite tag
                if group == b"Composite" && b.not_built.contains(name) && !(inhibits && b.all_built) {
                    return None;
                }
                let key = self.key_in_group(group, name, alt_file(tag.as_bytes()), &mut src.needs_alt);
                key.unwrap_or_else(|| [name, b" (0)"].concat().into())
            } else if b.not_built.contains(tag.as_bytes()) && !inhibits {
                // calculate this tag later if it relies on another
                // Composite tag which hasn't been calculated yet
                return None;
            } else {
                tag.into()
            };
            if self.value.get(&key).is_some_and(Value::is_defined) {
                src.found = Some(!inhibits);
                if inhibits {
                    break;
                }
            } else if is_required {
                src.found = Some(false);
                break; // don't continue since we require this tag
            }
            src.keys.push((index, key));
        }
        Some(src)
    }

    /// Find a tag in one of several groups, or in an alternate file if a family 8 group
    /// was specified. This sets `needs_alt` if the file exists.
    fn key_in_group(&mut self, group: &[u8], name: &[u8], file: Option<&[u8]>, needs_alt: &mut bool) -> Option<Str> {
        let name = Str::from(name);
        let alt = file.and_then(|f| Some((Str::from(f), self.alt_exiftool.get(f)?.clone())));
        let keys = match alt {
            Some((file, alt)) => {
                // set flags indicating we require tags from alternate files
                self.set("DoAltComposite", 1);
                *needs_alt = true;
                let mut keys = alt.0.borrow().keys_by_priority(&name);
                // make sure the necessary information is available from the alternate file
                self.copy_alt_info(&file, &mut keys);
                keys
            }
            None => self.keys_by_priority(&name),
        };
        // find first matching tag
        self.first_group_match(group, &keys)
    }

    /// Key of a tag in a sub-document. Tag keys are cached for faster processing when there
    /// are a large number of sub-documents.
    fn key_in_doc(&self, b: &mut Builder, tag: &Str, doc: usize) -> Str {
        let (group, name) = match split_group(tag) {
            Some((g, n)) => (Some(g), Str::from(n)),
            None => (None, tag.clone()),
        };
        let by_doc = b.by_doc.entry(tag.clone()).or_insert_with(|| {
            // build list of tag keys in order of precedence
            let mut keys = self.keys_by_priority(&name);
            if let Some(g) = group {
                keys = self.group_matches(g, &keys);
            }
            // loop through tags in reverse order of precedence so the higher
            // priority tag will win in the case of duplicates within a doc
            let mut by_doc = Vec::new();
            for key in keys.into_iter().rev() {
                let doc = self.tag_extra.get(&key).and_then(|x| x.g3.clone()).map_or(0, |g| Value::Str(g).to_int());
                let doc = doc.clamp(0, self.doc_count.max(0)) as usize;
                if by_doc.len() <= doc {
                    by_doc.resize(doc + 1, None);
                }
                by_doc[doc] = Some(key);
            }
            by_doc
        });
        // (use a bogus key if not found)
        by_doc.get(doc).cloned().flatten().unwrap_or_else(|| [&name[..], b" (0)"].concat().into())
    }

    /// Store a Composite tag, with the keys of its source tags as value.
    fn store_composite(&mut self, info: &TagRef, keys: Vec<(usize, Str)>) {
        let hash: Hv = keys.iter().map(|(i, k)| (Str::from(i.to_string()), Value::Str(k.clone()))).collect();
        let hash: HashRef = Rc::new(RefCell::new(hash));
        // save pointers to all used tag keys
        for (i, key) in keys {
            self.comp_keys.entry(key).or_default().push((hash.clone(), i.to_string().into()));
        }
        self.found_tag(info, Value::Hash(hash));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_names() {
        assert_eq!(split_doc(b"Main:GPS:GPSLatitude"), Some((0, "GPS:GPSLatitude".into())));
        assert_eq!(split_doc(b"GPS:Doc12:GPSLatitude"), Some((12, "GPS:GPSLatitude".into())));
        assert_eq!(split_doc(b"XDoc12:GPSLatitude"), None);
        assert_eq!(split_doc(b"Doc:GPSLatitude"), None);
        assert_eq!(alt_file(b"EXIF:File2:Make"), Some(&b"File2"[..]));
        assert_eq!(alt_file(b"File:FileName"), None);
    }
}
