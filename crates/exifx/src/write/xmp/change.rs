// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing the properties of XMP: the part of `WriteXMP` between reading and writing.

use super::path::{self, Names};
use super::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{BTreeSet, VecDeque};
use std::ops::Range;

/// The properties while they are changed.
pub(super) struct Changes<'a> {
    pub et: &'a mut ExifTool,
    pub capture: Capture,
    /// Namespaces of the existing XMP: URI by prefix.
    pub used_ns: NsMap,
    /// Number of changes.
    pub changed: i64,
    /// XMP is preferred over other metadata formats in this type of file.
    is_preferred: bool,
    lang: LangState,
}

/// The alternate languages of one tag have separate definitions. This is what must be known
/// about a tag while its other languages are changed.
#[derive(Default)]
struct LangState {
    /// `$delLangPath`: property path of the tag.
    path: Option<PStr>,
    /// `%delLangPaths`: paths of the deleted values by (lower case) language.
    del_paths: FxHashMap<PStr, Vec<PStr>>,
    /// `%delAllLang`: lists where all languages were deleted (paths without the last index).
    del_all: BTreeSet<PStr>,
    /// `$firstNewPath`: path of the first value that was added to an existing list.
    first_new: Option<PStr>,
}

/// Where the new values of a tag go.
#[derive(Default)]
struct Target {
    path: PStr,
    attrs: Attrs,
    /// Paths of deleted values, which are used for the new values.
    del_paths: VecDeque<PStr>,
    /// An existing value was deleted.
    is_deleted: bool,
    /// The new value is added to a list.
    is_added: bool,
}

/// What to do after existing values were deleted.
#[derive(PartialEq)]
enum Next {
    /// Add the new values.
    Add,
    /// Nothing else to do for this tag.
    Done,
}

fn is_lang_alt(tag: &TagRef) -> bool {
    tag.writable().is_some_and(|w| w == "lang-alt")
}

fn lang_code(tag: &TagRef) -> Option<PStr> {
    tag.lang_code().filter(PStr::truthy)
}

/// Language of a value in lower case.
fn language(attrs: &Attrs) -> PStr {
    let lang = attrs.get(&b"xml:lang"[..]).filter(|l| l.truthy());
    lang.map_or_else(|| "x-default".into(), |l| l.to_ascii_lowercase().into())
}

/// Groups of families 0 and 1 for the URI of a namespace in XML files that are written by
/// ExifTool: `m{^http://ns.exiftool.(?:ca|org)/(.*?)/(.*?)/}`
fn exiftool_groups(uri: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = exiftool_uri(uri)?;
    let i = rest.iter().position(|&b| b == b'/')?;
    let rest1 = &rest[i + 1..];
    Some((&rest[..i], &rest1[..rest1.iter().position(|&b| b == b'/')?]))
}

impl<'a> Changes<'a> {
    pub fn new(et: &'a mut ExifTool, capture: Capture, used_ns: NsMap, changed: i64, is_file: bool) -> Changes<'a> {
        // prefer XMP over other metadata formats in some types of files
        let is_preferred = is_file || et.str("PreferredGroup") == "XMP";
        Changes { et, capture, used_ns, changed, is_preferred, lang: LangState::default() }
    }

    /// Delete groups in family 1 if requested.
    pub fn delete_groups(&mut self) {
        let del = &self.et.w.del_group;
        // (logic is a bit more complex for group names in exiftool XML files)
        let is_group = |g: &PStr| g.len() > 4 && g.starts_with(b"XMP-");
        if !del.is_empty()
            && (del.keys().any(is_group) || self.used_ns.values().any(|uri| exiftool_uri(uri).is_some()))
        {
            let paths: Vec<PStr> = self.capture.keys().cloned().collect();
            for path in paths {
                let Some(name) = self.name_if_deleted(&path) else { continue };
                if let Some((val, _)) = self.capture.remove(&path) {
                    self.et.verbose_value([b"- ", &name[..]].concat(), &val.into(), "");
                }
                self.changed += 1;
            }
        }
        // delete HasExtendedXMP tag (we create it as needed)
        if let Some((val, _)) = self.capture.remove(&b"xmpNote:HasExtendedXMP"[..]) {
            self.et.verbose_value("- XMP-xmpNote:HasExtendedXMP", &val.into(), "");
        }
    }

    /// Group and name of a property if it is in a group that must be deleted.
    fn name_if_deleted(&self, path: &PStr) -> Option<Vec<u8>> {
        let (tag, ns) = get_xmp_tag_id(&path::split(path), None, None);
        let ns = std_ns(&ns); // translate namespace if necessary
        let w = &self.et.w;
        // is the first group deleted, or the second one without excluding the first?
        let deletes = |group: &[u8], all: &[u8]| {
            w.deletes(group) || (w.deletes(all) && !w.deletes([b"-", group].concat()))
        };
        // no "XMP-" added to most groups in exiftool RDF/XML output file
        let (group, is_deleted) = match self.used_ns.get(&ns).and_then(|uri| exiftool_groups(uri)) {
            Some((g0, g1)) if g1.first().is_some_and(u8::is_ascii_digit) => {
                let group = [b"XML-", g0].concat();
                // (all XML-* groups stored as uppercase DEL_GROUP key)
                let is_deleted = deletes(&group.to_ascii_uppercase(), b"XML-*");
                (group, is_deleted)
            }
            Some((g0, g1)) => (g1.to_vec(), deletes(g1, g0)),
            None => {
                let group = [b"XMP-", &ns[..]].concat();
                let is_deleted = deletes(&group.to_ascii_uppercase(), b"XMP-*");
                (group, is_deleted)
            }
        };
        is_deleted.then(|| {
            let tag = tag.unwrap_or_else(|| {
                num::warn_undef_var("$tag", "concatenation (.) or string");
                PStr::EMPTY
            });
            [&group[..], b":", &tag].concat()
        })
    }

    /// Add, delete or change information as specified.
    pub fn change_tags(&mut self, write_group: Option<PStr>) {
        let write_group = write_group.filter(PStr::truthy);
        // get all information we want to change
        // (sorted by tag name so alternate languages come last, but with structures
        // first so flattened tags may be used to override individual structure elements)
        let mut new_tags = self.et.get_new_tag_info_list(None);
        new_tags.sort_by_key(|t| t.name()); // @perl Image::ExifTool::XMP::ByTagName
        let (mut tags, mut structs, mut langs) = (Vec::new(), Vec::new(), Vec::new());
        for tag in new_tags {
            if self.et.get_group(&tag, 0) != "XMP" || tag.name() == "XMP" {
                continue; // (ignore full XMP block if we didn't write it already)
            }
            let Some(nv) = self.et.w.new_value.get(&addr(&tag)) else { continue };
            if write_group.as_ref().is_some_and(|g| *g != nv.write_group()) {
                continue;
            }
            if lang_code(&tag).is_some() {
                langs.push((nv.order.get(), tag));
            } else if tag.flag("Struct") {
                structs.push(tag);
            } else {
                tags.push(tag);
            }
        }
        // keep original order in which lang-alt entries were added
        langs.sort_by_key(|(order, _)| *order);
        for (_, tag) in langs {
            if tag.flag("Struct") { structs.push(tag) } else { tags.push(tag) }
        }
        for tag in structs.iter().chain(&tags) {
            self.change_tag(tag);
        }
    }

    fn change_tag(&mut self, tag: &TagRef) {
        let Some(path) = get_property_path(tag) else {
            let id = tag.id().to_pstr();
            self.et.warn([b"Can't write XMP:", &id[..], b" (namespace unknown)"].concat());
            return;
        };
        // skip tags that were handled specially
        if path == "rdf:about" || path == "x:xmptk" {
            self.changed += 1;
            return;
        }
        // change our property path namespace prefixes to conform
        // to the ones used in this file
        let mut to = Target { path: conform_path(&self.used_ns, &path), ..Target::default() };
        // find existing property
        let mut existing = self.capture.get(&to.path).map(|(_, attrs)| attrs.clone());
        if existing.is_none() {
            existing = self.fix_paths(tag, &mut to.path);
        }
        let Some(nv) = self.et.get_new_value_hash(tag, None) else { return };
        let overwrite = self.et.is_overwriting(&nv, None);
        let structure = struct_table(tag);
        if is_lang_alt(tag) {
            self.start_language(tag, &mut to);
        }
        // delete existing entry if necessary
        let has_existing = existing.is_some();
        if structure.is_some() {
            if self.delete_structure(tag, &nv, &mut to) == Next::Done {
                return;
            }
        } else if let Some(attrs) = existing {
            if nv.create_only.get() {
                return; // (necessary for List-type tags)
            }
            to.attrs = attrs; // take attributes from old values if they exist
            if self.delete_values(tag, &nv, overwrite, &mut to) == Next::Done {
                return;
            }
        }
        // check to see if we want to create this tag
        // (create non-avoided tags in XMP data files by default)
        let by_default = structure.is_some() || (self.is_preferred && !nv.shift.borrow().is_defined());
        let is_creating = nv.is_creating() || (by_default && !tag.avoid() && !nv.edit_only.get());
        // don't add new values unless tag existed before and was deleted, or we added it to a
        // list, or it didn't exist before and we are creating it
        if to.is_deleted || to.is_added || (!has_existing && is_creating) {
            self.add_values(tag, &nv, structure, to);
        }
    }

    // ---- wrong property paths -----------------------------------------------------------------

    /// MicrosoftPhoto screws up the case of some tags, and some other software, including Adobe
    /// software, has been known to write the wrong list type or not properly enclose properties
    /// in a list, so we check for this. Returns the attributes of the property if there is one
    /// after this; its path is changed if the list indices are different.
    fn fix_paths(&mut self, tag: &TagRef, path: &mut PStr) -> Option<Attrs> {
        let is_struct = tag.flag("Struct");
        let mut tags: VecDeque<TagRef> = VecDeque::new();
        // find and fix all incorrect property names if this is a structure or a flattened tag
        if is_struct || tag.flat().is_some() {
            // get tagInfo for all containing (possibly nested) structures
            let props = path::split(path);
            for n in (1..=props.len()).rev() {
                let id = get_xmp_tag_id(&props[..n], None, None).0;
                let info = id.and_then(|id| tag.table()?.info(id)).filter(|t| t.flag("Struct"));
                if let Some(info) = info.filter(|t| tags.front().is_none_or(|first| addr(first) != addr(t))) {
                    tags.push_front(info);
                }
            }
            if tags.is_empty() {
                self.et.warn([b"Error finding parent structure for ", &tag.name()[..]].concat());
            }
        }
        // fix property path for this tag (last in the list)
        if tags.is_empty() || !is_struct {
            tags.push_back(tag.clone());
        }
        // start from outermost containing structure, fixing incorrect list types, etc,
        // finally fixing the actual tag properties after all containing structures
        let mut found = None;
        let mut has_failed = false;
        while let Some(tag) = tags.pop_front() {
            let is_last = tags.is_empty();
            let correct = conform_path(&self.used_ns, &get_property_path(&tag).unwrap_or_default());
            let similar = Similar::new(&correct, is_last);
            // (in the order of the paths)
            let matches: Vec<PStr> = self.capture.keys().filter(|p| similar.matches(p)).cloned().collect();
            let Some(first) = matches.first() else { break };
            let is_correct = match path::match_start(first, &correct, Names::Same) {
                Some(n) => n == first.len() || (!is_last && first[n] == b'/'),
                None => false,
            };
            if is_correct {
                if is_last {
                    *path = first.clone();
                    found = self.capture.get(first).map(|(_, attrs)| attrs.clone());
                }
                continue;
            }
            // needs fixing...
            let fixed = self.correct_paths(&correct, &matches, similar.is_wrong_list, &mut has_failed);
            let Some(fixed_first) = fixed.first() else { break };
            let name = [&self.et.get_group(&tag, 1)[..], b":", &tag.name()].concat();
            let is_case = fixed_first.eq_ignore_ascii_case(first);
            let problem: &[u8] = if is_case { b"tag ID case" } else { b"list type" };
            if has_failed {
                self.et.warn([b"Incorrect ", problem, b" for existing ", &name, b" (not changed)"].concat());
                continue;
            }
            // fix the incorrect property paths for all values of this tag
            let mut did_fix = false;
            for (fixed, old) in fixed.iter().zip(&matches).filter(|(a, b)| a != b) {
                let Some((val, mut attrs)) = self.capture.remove(old) else { continue };
                // remove xml:lang attribute from incorrect lang-alt list if necessary
                if similar.is_wrong_list && !path::matches(old, &correct) {
                    attrs.shift_remove(&b"xml:lang"[..]);
                }
                self.capture.insert(fixed.clone(), (val, attrs));
                did_fix = true;
            }
            if is_last {
                let property = self.capture.get(path).or_else(|| self.capture.get(fixed_first));
                found = property.map(|(_, attrs)| attrs.clone());
            }
            if did_fix {
                self.et.warn_minor([b"Fixed incorrect ", problem, b" for ", &name].concat(), 1);
                self.changed += 1;
            }
        }
        found
    }

    /// The correct path for each of the given paths. `has_failed` is set if one of them exists
    /// already.
    fn correct_paths(&self, correct: &PStr, old: &[PStr], is_wrong_list: bool, has_failed: &mut bool) -> Vec<PStr> {
        let correct = path::split(correct);
        let mut fixed: Vec<PStr> = Vec::new();
        let mut done: FxHashSet<PStr> = FxHashSet::default();
        for old in old {
            let mut props = path::split(old);
            if is_wrong_list {
                props.truncate(correct.len()); // remove superfluous list properties if necessary
            }
            for (i, prop) in correct.iter().enumerate() {
                match props.get_mut(i) {
                    None => props.push(prop.clone()),
                    // (list items keep their index)
                    Some(p) if path::last_index(p).is_some_and(|at| at.end == p.len()) => {}
                    Some(p) => *p = prop.clone(),
                }
            }
            let new = path::join(&props);
            if !done.insert(new.clone()) || (new != *old && self.capture.contains_key(&new)) {
                *has_failed = true;
            }
            fixed.push(new);
        }
        fixed
    }

    // ---- deleting existing values ---------------------------------------------------------------

    /// Restore what is known about other languages of this tag.
    fn start_language(&mut self, tag: &TagRef, to: &mut Target) {
        if self.lang.path.as_ref() != Some(&to.path) {
            self.lang = LangState { path: Some(to.path.clone()), ..LangState::default() };
            return;
        }
        // restore paths of deleted entries for this language
        let lang = new_language(tag);
        let mut paths = self.lang.del_paths.get(&lang).cloned().unwrap_or_default();
        // add missing paths to delete list for entries where all languages were deleted
        let missing: Vec<PStr> = self.lang.del_all.iter().filter(|p| !paths.iter().any(|d| d.starts_with(p)))
            .map(|p| [&p[..], b"10"].concat().into()).collect();
        if !missing.is_empty() {
            paths.extend(missing);
            paths.sort();
        }
        to.del_paths = paths.into();
    }

    /// Delete an existing structure, or pseudo-structure.
    fn delete_structure(&mut self, tag: &TagRef, nv: &NvRef, to: &mut Target) -> Next {
        let deleted = delete_struct(self.et, &mut self.capture, &mut to.path, nv, &mut self.changed);
        // don't add if it didn't exist and not IsCreating and Avoid
        let is_added = deleted.is_added && (deleted.has_existed || nv.is_creating() || !tag.avoid());
        if !deleted.is_deleted && !is_added && self.et.is_overwriting(nv, None) == 0 {
            return Next::Done;
        }
        if deleted.has_existed && nv.create_only.get() {
            return Next::Done;
        }
        to.is_deleted = deleted.is_deleted;
        to.is_added = is_added;
        Next::Add
    }

    /// Delete the existing values of a tag as necessary, and find the place for new values.
    fn delete_values(&mut self, tag: &TagRef, nv: &NvRef, overwrite: i64, to: &mut Target) -> Next {
        let is_lang_alt = is_lang_alt(tag);
        let original = overwrite;
        let mut overwrite = original != 0;
        let added: Range<usize>;
        if overwrite {
            let found = self.delete_matching(tag, nv, original, to);
            if to.del_paths.is_empty() && !tag.is_list() && !found.add_lang {
                return Next::Done;
            }
            if let Some(path) = to.del_paths.pop_front() {
                to.path = self.unique_path(path);
                to.is_deleted = true;
                return Next::Add;
            }
            // don't change tag if we couldn't delete old copy
            // unless this is a list or an lang-alt tag
            if !tag.is_list() && !found.has_lang {
                return Next::Done;
            }
            // avoid adding duplicate entry to lang-alt in a list
            if is_lang_alt {
                self.skip_lists_with_language(tag, &found.langs, to);
            }
            // (match last index to put in same lang-alt list for Bag of lang-alt items)
            // (without an index, Perl executes the "next" in the arguments of "warn" before it warns)
            let Some(at) = path::last_index(&to.path) else { return Next::Done };
            added = at;
        } else {
            // we are never overwriting, so we must be adding to a list
            // match the last index unless this is a list of lang-alt lists
            let at = match &self.lang.first_new {
                Some(path) if is_lang_alt => {
                    to.path = path.clone();
                    overwrite = true; // necessary to put x-default entry first below
                    path::last_index(&to.path)
                }
                _ if is_lang_alt => path::outer_index(&to.path),
                _ => path::last_index(&to.path),
            };
            match at {
                Some(at) => added = at,
                None => return Next::Add,
            }
        }
        to.is_added = true;
        let mut number = path::index_number(&to.path[added.clone()]) + 1;
        // always insert x-default lang-alt entry first (as per XMP spec)
        // (need to test $overwrite because this will be a new lang-alt entry otherwise)
        if overwrite && is_lang_alt && lang_code(tag).is_none_or(|l| l == "x-default") {
            let mut saved = self.capture.get(&to.path).cloned();
            while let Some(property) = saved {
                // increment index in the path of the existing item
                let next = path::set_index(&to.path, &added, &path::index(number));
                saved = self.capture.insert(next, property);
                number += 1;
            }
        } else {
            // add to end of list
            let start = to.path.clone();
            while self.capture.contains_key(&to.path) {
                to.path = path::set_index(&start, &added, &path::index(number));
                number += 1;
            }
        }
        Next::Add
    }

    /// Delete the values that must be overwritten. Their paths are added to `to.del_paths`.
    fn delete_matching(&mut self, tag: &TagRef, nv: &NvRef, original: i64, to: &mut Target) -> Found {
        let is_lang_alt = is_lang_alt(tag);
        let new_lang = new_language(tag);
        let mut overwrite = original;
        let mut found = Found::default();
        let mut add_lang = None;
        let mut del_lang = false;
        let mut list: Option<PStr> = None; // the list of languages that contains the last value
        for path in self.matching_paths(&to.path) {
            let Some((val, attrs)) = self.capture.get(&path).cloned() else { continue };
            let mut val: Sv = val.into();
            let old_lang = language(&attrs); // get original language code (lc for comparisons)
            if is_lang_alt {
                found.has_lang = true;
                // revert to original overwrite flag if this is in a different structure
                let this_list = path::without_index(&path);
                if list.as_ref() != Some(&this_list) {
                    overwrite = original;
                    list = Some(this_list.clone());
                }
                // remember languages in this lang-alt list
                found.langs.entry(this_list).or_default().insert(old_lang.clone());
                // add to lang-alt list by default if creating this tag from scratch
                add_lang.get_or_insert_with(|| nv.is_creating());
                if overwrite < 0 {
                    if old_lang != new_lang {
                        continue;
                    }
                    // only add new tag if we are overwriting this one
                    // (note: this won't match if original XML contains CDATA!)
                    let is_same = self.is_overwriting(nv, &val);
                    add_lang = Some(is_same);
                    if !is_same {
                        continue;
                    }
                }
                // delete all if deleting "x-default" and writing with no LangCode
                // (XMP spec requires x-default language exist and be first in list)
                let code = lang_code(tag);
                if old_lang == "x-default" && code.is_none() {
                    del_lang = true; // delete all languages
                    overwrite = 1; // force overwrite
                } else if code.is_some_and(|c| !del_lang && old_lang[..] != c.to_ascii_lowercase()[..]) {
                    continue; // only overwrite specified language
                }
            } else if overwrite < 0 {
                // only overwrite specific values
                if nv.shift.borrow().truthy() {
                    // values to be shifted are checked (hence re-formatted) late,
                    // so we must un-format the to-be-shifted value for IsOverwriting()
                    unformat(tag, &mut val);
                }
                // (note: this won't match if original XML contains CDATA!)
                if !self.is_overwriting(nv, &val) {
                    continue;
                }
            }
            if self.et.verbose() > 1 {
                let name = [b"- ", &self.tag_name(tag, &attrs)[..]].concat();
                self.et.verbose_value(name, &val, "");
            }
            // save attributes and path from first deleted property
            // so we can replace it exactly
            if to.del_paths.is_empty() {
                to.attrs = attrs;
            }
            if is_lang_alt {
                // (lang was deleted)
                if let Some(langs) = list.as_ref().and_then(|l| found.langs.get_mut(l)) {
                    langs.remove(&old_lang);
                }
            }
            // keep track of paths where we deleted all languages of a lang-alt tag
            if del_lang {
                self.lang.del_all.insert(path::without_index(&path));
            }
            // delete this tag
            self.capture.remove(&path);
            self.changed += 1;
            self.delete_lonely_type(&path);
            // save deleted paths so we can replace the same elements
            // (separately for each language of a lang-alt list)
            if !is_lang_alt || old_lang == new_lang {
                to.del_paths.push_back(path);
            } else {
                self.lang.del_paths.entry(old_lang).or_default().push(path);
            }
        }
        found.add_lang = add_lang.unwrap_or(false);
        found
    }

    /// Paths of all items if this is a list.
    fn matching_paths(&self, path: &PStr) -> Vec<PStr> {
        if !path.contains(&b' ') {
            return vec![path.clone()];
        }
        self.capture.keys().filter(|p| path::matches(p, path)).cloned().collect()
    }

    /// `$et->IsOverwriting($nvHash, UnescapeXML($val))`
    fn is_overwriting(&mut self, nv: &NvRef, val: &Sv) -> bool {
        self.et.is_overwriting(nv, Some(&unescape_xml(&val.to_pstr()).into())) != 0
    }

    /// Group and name of a tag, with the language of this value.
    fn tag_name(&mut self, tag: &TagRef, attrs: &Attrs) -> Vec<u8> {
        let name = tag.name();
        let suffix = lang_code(tag).map(|l| [b"-", &l[..]].concat());
        let base = suffix.and_then(|s| name.strip_suffix(&s[..])).unwrap_or(&name);
        let mut out = [&self.et.get_group(tag, 1)[..], b":", base].concat();
        if let Some(lang) = attrs.get(&b"xml:lang"[..]).filter(|l| l.truthy()) {
            out.push(b'-');
            out.extend_from_slice(lang);
        }
        out
    }

    /// Delete the `rdf:type` of a structure if it is the only thing left after deleting one of
    /// its fields.
    fn delete_lonely_type(&mut self, path: &PStr) {
        let Some(end) = path.iter().rposition(|&b| b == b'/') else { return };
        let type_path = [&path[..end], b"/rdf:type"].concat();
        if !self.capture.contains_key(&type_path[..]) {
            return;
        }
        let start = path.slice(..end + 1);
        let fields = self.capture.range(start.clone()..).take_while(|(p, _)| p.starts_with(&start));
        if fields.filter(|(p, _)| p.get(start.len()).is_some_and(|b| *b != b'/')).nth(1).is_none() {
            self.capture.remove(&type_path[..]);
        }
    }

    /// Make sure that a path is unique by changing the last list index.
    fn unique_path(&self, mut path: PStr) -> PStr {
        while self.capture.contains_key(&path) && path::increment(&mut path) {}
        path
    }

    /// For a list of lists of languages: go to the first list without the new language.
    fn skip_lists_with_language(&mut self, tag: &TagRef, langs: &Languages, to: &mut Target) {
        let new_lang = new_language(tag);
        for (list, langs) in langs {
            if path::without_index(&to.path) != *list {
                continue;
            }
            if !langs.contains(&new_lang) {
                break;
            }
            let at = path::outer_index(&to.path).filter(|at| at.len() > 1 && is_index_at_end(&to.path));
            let Some(at) = at else {
                self.et.error("Internal error writing lang-alt list");
                break;
            };
            // step to next index
            let next = path::index_number(&to.path[at.clone()]) + 1;
            to.path = path::set_index(&to.path, &at, &path::index(next));
        }
    }

    // ---- adding new values ------------------------------------------------------------------------

    fn add_values(&mut self, tag: &TagRef, nv: &NvRef, structure: Option<Table>, mut to: Target) {
        // get list of new values (all done if no new values specified)
        let values = self.et.get_new_value_list(nv);
        if values.is_empty() {
            return;
        }
        // set language attribute for lang-alt lists
        let is_lang_alt = is_lang_alt(tag);
        if is_lang_alt {
            to.attrs.insert("xml:lang".into(), lang_code(tag).unwrap_or_else(|| "x-default".into()));
            if to.is_added {
                self.lang.first_new = Some(to.path.clone()); // save path of first lang-alt tag added
            }
        }
        // additional values which don't replace deleted ones get another index after the index of
        // the last one, so they follow it: "10", "1010", "1011"...
        let mut sub_index: Option<(PStr, Range<usize>, u64)> = None;
        let n = values.len();
        for (i, val) in values.into_iter().enumerate() {
            match structure {
                Some(fields) => {
                    let (used, path) = (&self.used_ns, &to.path);
                    if add_new_struct(Some(self.et), used, &mut self.capture, path, &val, fields) != 0 {
                        self.changed += 1;
                    }
                }
                None => self.add_value(tag, &val, &mut to),
            }
            if i + 1 == n {
                break;
            }
            if sub_index.is_none() {
                // match last index except for lang-alt items where we want to put each
                // item in a different lang-alt list (so match the 2nd-last for these)
                let at = if is_lang_alt { path::outer_index(&to.path) } else { path::last_index(&to.path) };
                let Some(at) = at else {
                    let id = tag.id().to_pstr();
                    let pattern: &[u8] = if is_lang_alt { br".* (\d+)(.*? \d+)" } else { br".* (\d+)" };
                    let msg = [b"Internal error: no list index for ", &id[..], b" (", &to.path, b") (", pattern];
                    warn([&msg.concat()[..], b")!\n"].concat());
                    continue;
                };
                if let Some(path) = to.del_paths.pop_front() {
                    to.path = self.unique_path(path);
                    continue;
                }
                sub_index = Some((to.path.clone(), at.end..at.end, 0));
            }
            if let Some((start, at, number)) = &mut sub_index {
                to.path = path::set_index(start, at, &path::index(*number));
                *number += 1;
            }
        }
        if tag.flat().is_some() {
            self.delete_empty_structures(&to.path);
        }
    }

    /// Add one value of a tag.
    fn add_value(&mut self, tag: &TagRef, val: &Sv, to: &mut Target) {
        let val = escape_xml(&val.to_pstr());
        // only store as a resource if it doesn't contain any illegal characters
        let is_uri = |b: &u8| b.is_ascii_alphanumeric() || b":/?#[]@!$&'()*+,;=.-_~".contains(b);
        let is_resource = tag.flag("Resource") && val.iter().all(is_uri);
        if is_resource {
            let mut attrs = to.attrs.clone();
            attrs.insert("rdf:resource".into(), val.clone());
            self.capture.insert(to.path.clone(), (PStr::EMPTY, attrs));
        } else {
            if tag.flag("Resource") {
                let name = [&self.et.get_group(tag, 1)[..], b":", &tag.name()].concat();
                let msg = [&name[..], b" written as a literal because value is not a valid URI"].concat();
                self.et.warn_minor(msg, 1);
                // fall through to write as a string literal
            }
            // remove existing value and/or resource attribute if they exist
            to.attrs.shift_remove(&b"rdf:value"[..]);
            to.attrs.shift_remove(&b"rdf:resource"[..]);
            self.capture.insert(to.path.clone(), (val.clone(), to.attrs.clone()));
        }
        if self.et.verbose() > 1 {
            let name = [b"+ ", &self.et.get_group(tag, 1)[..], b":", &tag.name()].concat();
            self.et.verbose_value(name, &val.into(), "");
        }
        self.changed += 1;
        // add rdf:type if necessary
        if let Some(table) = tag.table().filter(|_| tag.flag("StructType")) {
            add_struct_type(&self.used_ns, table, &mut self.capture, &to.path, None);
        }
    }

    /// Make sure any empty structures are deleted.
    /// (ExifTool shouldn't write these, but other software may)
    fn delete_empty_structures(&mut self, path: &PStr) {
        let mut path = path.clone();
        while let Some(end) = path.iter().rposition(|&b| b == b'/').filter(|end| end + 1 < path.len()) {
            path = path.slice(..end);
            let Some((val, _)) = self.capture.remove(&path) else { continue };
            // it is an error if this property has a value
            if val.iter().any(|b| !b.is_ascii_whitespace() && *b != 11) {
                self.et.error_minor([b"Improperly structured XMP (", &path[..], b")"].concat(), true);
            }
        }
    }
}

/// Languages in each list of languages by the path of the list (without index).
type Languages = std::collections::BTreeMap<PStr, BTreeSet<PStr>>;

/// What [`Changes::delete_matching`] found.
#[derive(Default)]
struct Found {
    /// There was a value with a language.
    has_lang: bool,
    /// Add the new language to the existing list.
    add_lang: bool,
    /// The languages that weren't deleted.
    langs: Languages,
}

/// The (lower case) language of a tag.
fn new_language(tag: &TagRef) -> PStr {
    lang_code(tag).map_or_else(|| "x-default".into(), |l| l.to_ascii_lowercase().into())
}

fn is_index_at_end(path: &PStr) -> bool {
    path::last_index(path).is_some_and(|at| at.end == path.len())
}

/// Convert a value that will be shifted from the format of XMP.
fn unformat(tag: &TagRef, val: &mut Sv) {
    let text = val.to_pstr();
    match tag.writable() {
        Some(w) if w == "rational" => {
            if let Some(v) = convert_rational(&text) {
                *val = v;
            }
        }
        Some(w) if w == "date" => *val = convert_xmp_date(&text, false).0.into(),
        _ => {}
    }
}

/// The property paths that are taken for the wrong path of a tag.
struct Similar<'a> {
    pattern: &'a [u8],
    rest: Rest,
    /// The property isn't a list, but there may be a list in the XMP.
    is_wrong_list: bool,
}

/// What may follow the pattern.
#[derive(PartialEq)]
enum Rest {
    Nothing,
    /// `(/.*)?`
    Anything,
    /// `(/rdf:(Bag|Seq|Alt)/rdf:li \d+)?`
    List,
}

impl<'a> Similar<'a> {
    /// `is_last` is false for a structure that contains the property.
    fn new(path: &'a [u8], is_last: bool) -> Similar<'a> {
        // check for incorrect list types
        let is_list = |i: usize| {
            let kind = path[i..].strip_prefix(b"/rdf:").and_then(|s| s.split_at_checked(3));
            matches!(kind, Some((b"Bag" | b"Seq" | b"Alt", [b'/', ..])))
        };
        let last_list = (0..path.len()).rev().find(|&i| is_list(i));
        // also look for missing bottom-level list
        let item = last_list.and_then(|i| path[i + 8..].strip_prefix(b"/rdf:li "));
        let is_at_end = item.is_some_and(|s| !s.is_empty() && s.iter().all(u8::is_ascii_digit));
        let pattern = if is_at_end { &path[..last_list.unwrap_or(path.len())] } else { path };
        // check for properties in lists that shouldn't be (ref forum4325)
        let is_wrong_list = last_list.is_none() && is_last;
        let rest = match () {
            _ if is_at_end || !is_last => Rest::Anything,
            _ if is_wrong_list => Rest::List,
            _ => Rest::Nothing,
        };
        Similar { pattern, rest, is_wrong_list }
    }

    fn matches(&self, path: &[u8]) -> bool {
        let Some(n) = path::match_start(path, self.pattern, Names::Similar) else { return false };
        let rest = &path[n..];
        rest.is_empty()
            || match self.rest {
                Rest::Nothing => false,
                Rest::Anything => rest[0] == b'/',
                Rest::List => {
                    path::match_start(rest, b"/rdf:Bag/rdf:li 10", Names::Similar) == Some(rest.len())
                }
            }
    }
}

/// `AddStructType($et, $table, $capture, $path, $basePath)`: add the necessary `rdf:type`
/// properties for the structures that contain a property. The base path is given for elements in
/// variable-namespace structures; it conforms already to the namespaces of the file.
///
/// @perl Image::ExifTool::XMP::AddStructType
pub(crate) fn add_struct_type(used: &NsMap, table: Table, capture: &mut Capture, path: &PStr, base: Option<&PStr>) {
    let props = path::split(path);
    let mut done = BTreeSet::new();
    for n in (1..props.len()).rev() {
        let id = get_xmp_tag_id(&props[..n], None, None).0.unwrap_or_default();
        if !done.insert(id.clone()) {
            continue;
        }
        let Some(tag) = table.info(id) else { break };
        let kind = struct_table(&tag).map(|t| t.get("TYPE").to_pstr()).filter(PStr::truthy);
        if let Some(kind) = kind {
            let Some(pattern) = tag.str("PropertyPath").filter(PStr::truthy) else {
                warn("Missing PropertyPath in AddStructType\n");
                break;
            };
            let Some(len) = path::match_start(path, &conform_path(used, &pattern), Names::Same) else {
                warn("Wrong path in AddStructType\n");
                break;
            };
            let mut type_path = [&path[..len], b"/rdf:type"].concat();
            if let Some(base) = base.filter(|b| b.truthy()) {
                type_path = [&base[..], b"/", &type_path].concat();
            }
            let attrs = || Attrs::from_iter([("rdf:resource".into(), kind)]);
            capture.entry(type_path.into()).or_insert_with(|| (PStr::EMPTY, attrs()));
        }
        if !tag.flag("StructType") {
            break;
        }
    }
}
