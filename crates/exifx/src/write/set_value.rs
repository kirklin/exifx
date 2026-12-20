// SPDX-License-Identifier: GPL-3.0-or-later
//! `SetNewValue`: set the new value of a tag.
//!
//! A name such as "Artist" stands for all tags with this name. Which of them are written depends
//! on the requested groups. The others are only changed if they exist already, except for the one
//! in the preferred group, which is created. Setting a tag may also set related tags
//! (`WriteAlso`), with a call for each of them.

use super::new_value::{CreateGroups, NvRef};
use super::shift::check_shift;
use super::writer::SetOpts;
use crate::data::Node;
use crate::engine::info::is_same_id;
use crate::engine::lookup::{find_tags, tag_exists};
use crate::engine::methods::value_type;
use crate::engine::registry::load_writer;
use crate::engine::shortcuts;
use crate::engine::table::{get_tag_table, table};
use crate::engine::tag::TagRef;
use crate::engine::value::ValueType;
use crate::engine::{addr, convert, globals, ExifTool};
use crate::formats::xmp_struct::serialize_struct;
use crate::perl::eval::{OuterMatch, Vars};
use crate::perl::{catch_warnings, num, warn, Hv, PStr, Regex, Sv};
use crate::{pcat, pdata, rx};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;

/// The options of a call, with those that are only used internally.
#[derive(Clone, Default)]
struct Request {
    opts: SetOpts,
    /// `ListOnly`: set only tags with a list of values, or only the others.
    list_only: Option<bool>,
    /// `Sanitized`: character entities in the value have been resolved.
    is_sanitized: bool,
    /// `CreateGroups`: groups where related tags are created.
    create_groups: Option<CreateGroups>,
    /// `SetTags`: addresses of the tags that were set are added here.
    set_tags: Option<Rc<RefCell<FxHashSet<usize>>>>,
}

/// The result of a call.
#[derive(Default)]
struct Outcome {
    /// Number of tags set
    count: i64,
    error: Option<PStr>,
    /// The error isn't issued as a warning if the caller doesn't ask for it.
    is_quiet: bool,
}

impl Outcome {
    fn count(count: i64) -> Outcome {
        Outcome { count, ..Outcome::default() }
    }
}

/// The groups where a tag should be set.
#[derive(Default)]
struct Wanted {
    /// All of them as text, or `None` if the tag may be in any group.
    text: Option<PStr>,
    /// Family (if given) and lower case name of each group. For family 7 it is a tag ID.
    groups: Vec<(Option<i64>, PStr)>,
    /// Is one of them a family 2 group?
    has_family2: bool,
    /// Names of family 1 groups that depend on the place in the file: a directory with EXIF tags,
    /// a group in MIE information, and a track of a QuickTime file
    ifd: Option<PStr>,
    mie: Option<PStr>,
    track: Option<PStr>,
}

/// What may be done according to the options.
struct Mode {
    /// Don't change existing tags.
    create_only: bool,
    /// Don't create new tags.
    edit_only: bool,
    /// Don't create new groups.
    edit_group: bool,
}

/// A tag with the requested name in the requested groups.
struct Choice {
    tag: TagRef,
    /// Lower case name
    key: PStr,
    /// The group where it is written
    write_group: PStr,
    /// The tags with the highest priority are created.
    priority: i64,
    is_preferred: bool,
    /// Is it created even if it isn't the preferred tag?
    is_extra: bool,
}

/// State of a call while the tags are set one after the other.
struct Job {
    req: Request,
    value: Sv,
    ty: ValueType,
    want: Wanted,
    mode: Mode,
    /// Number of tags set
    count: i64,
    error: Option<PStr>,
    /// Was the preferred tag set?
    is_preferred_set: bool,
    /// Why was a tag not created?
    no_create: Option<&'static str>,
    /// A tag wasn't set because it is unsafe or protected.
    protection: Option<&'static str>,
    /// Was there a tag in the requested groups?
    is_found: bool,
    create_groups: Option<CreateGroups>,
    /// Related tags that were set
    also_set: Rc<RefCell<FxHashSet<usize>>>,
    /// Name of the last tag for messages
    name: PStr,
}

/// What follows after a tag was set.
enum Next {
    /// Go on with the next tag.
    Skip,
    /// Count this tag, and set the related tags for this raw value.
    Count(Option<Sv>),
    /// Return without setting other tags.
    Stop,
}

/// How a new value changes the existing one.
#[derive(Clone, Copy, Default)]
struct Change {
    /// Direction of a shift, or 0
    shift: i64,
    /// Add to a list
    add: i64,
}

fn lower(name: &[u8]) -> PStr {
    name.to_ascii_lowercase().into()
}

/// `$hash{$name}` for a hash in the static data, if it is true.
fn lookup(map: Node, name: &PStr) -> Option<PStr> {
    map.lookup(name).filter(|n| n.truthy()).map(Node::to_pstr)
}

/// Does all of the text match a regular expression given by the user?
fn matches_all(pattern: &PStr, text: impl AsRef<[u8]>) -> Result<bool, PStr> {
    Ok(Regex::cached(&pcat!["^", pattern, "$"], "i")?.is_match(text.as_ref()))
}

/// The `Permanent` attribute of a tag, or the default for its table.
fn is_permanent(tag: &TagRef) -> Option<bool> {
    let default = || tag.table().and_then(|t| t.get("PERMANENT").defined()).map(|v| v.to_int());
    tag.permanent().or_else(default).map(|n| n != 0)
}

/// A string that is true in a condition.
fn truthy(text: Option<PStr>) -> Option<PStr> {
    text.filter(PStr::truthy)
}

impl Wanted {
    /// Split the group names. `None` if a family isn't allowed here.
    fn new(group: Option<&PStr>) -> Option<Wanted> {
        let mut want = Wanted::default();
        let Some(group) = group.filter(|g| g.truthy()) else { return Some(want) };
        for part in group.split(|&b| b == b':').filter(|p| !p.is_empty()) {
            // separate family number and group name
            let (digits, name) = part.split_at(part.iter().take_while(|b| b.is_ascii_digit()).count());
            let family = (!digits.is_empty()).then(|| Sv::from(digits).to_int());
            let lc = lower(name);
            if let Some(id) = lc.strip_prefix(b"id-") {
                // family 7 is a tag ID (the case is preserved)
                if !matches!(digits, b"" | b"7") {
                    return None;
                }
                want.groups.push((Some(7), PStr::from(&name[name.len() - id.len()..])));
                continue;
            }
            // only allow family 0, 1 or 2
            match family {
                Some(3..) => return None,
                Some(2) => want.has_family2 = true,
                None if pdata!("Writer.pl/family2groups").contains(&lc) => want.has_family2 = true,
                _ => {}
            }
            // save group/family unless '*' or 'all'
            if lc != "*" && lc != "all" {
                want.groups.push((family, lc));
            }
        }
        want.text = (!want.groups.is_empty()).then(|| group.clone());
        Some(want)
    }

    /// Set the names of family 1 groups, and fix the case of known groups in the text.
    fn find_family1(&mut self) {
        let numbered = |group: &PStr, prefix: &str, name: &str| -> Option<PStr> {
            let digits = group.strip_prefix(prefix.as_bytes())?;
            (!digits.is_empty() && digits.iter().all(u8::is_ascii_digit)).then(|| pcat![name, digits])
        };
        for i in 0..self.groups.len() {
            let (family, group) = &self.groups[i];
            if family.is_some_and(|f| f != 1) {
                continue;
            }
            let mut name = None;
            let ifd = [("ifd", "IFD"), ("subifd", "SubIFD"), ("version", "Version")];
            // (VersionIFD is from Sony IDC)
            if let Some(ifd) = ifd.iter().find_map(|(prefix, name)| numbered(group, prefix, name)) {
                self.ifd = Some(ifd.clone());
                name = Some(ifd);
            } else if let Some(dir) = lookup(pdata!("Writer.pl/exifDirs"), group) {
                if self.ifd.is_none() || lookup(pdata!("Writer.pl/allFam0"), group).is_none() {
                    self.ifd = Some(dir.clone());
                }
                name = Some(dir);
            } else if lookup(pdata!("Writer.pl/allFam0"), group).is_some() {
                // (the name in this lookup is a 1, which doesn't fix the case)
            } else if let Some(track) = numbered(group, "track", "Track") {
                self.track = Some(track.clone());
                name = Some(track);
            } else if let Some(m) = rx!(r"^mie(\d*-?)(\w+)$").captures(group) {
                let mie = pcat!["MIE", &m[1], m.pstr(2).ucfirst()];
                self.mie = Some(mie.clone());
                name = Some(mie);
            } else if self.ifd.is_none() && rx!(r"^xmp\b").is_match(group) {
                // must load XMP table to set group1 names
                if let Some(writer) = table("XMP::Main").write_proc() {
                    load_writer(&writer);
                }
            }
            if let (Some(name), Some(text)) = (name, &mut self.text) {
                if let Some(at) = text.windows(name.len()).position(|w| w.eq_ignore_ascii_case(&name)) {
                    *text = pcat![&text[..at], name, &text[at + name.len()..]];
                }
            }
        }
    }

    /// The requested groups in front of the name of a tag in messages.
    fn prefix(&self) -> PStr {
        self.text.as_ref().map_or(PStr::EMPTY, |t| pcat![t, ":"])
    }

    /// The group where a tag is written if it is in the requested groups.
    fn write_group(&self, et: &ExifTool, tag: &TagRef) -> Option<PStr> {
        let groups = [0, 1, 2].map(|family| et.get_group(tag, family));
        let is_in = |name: &PStr, family: usize| name.eq_ignore_ascii_case(&groups[family]);
        let is = |name: &PStr, group: &Option<PStr>| group.as_ref().is_some_and(|g| name.eq_ignore_ascii_case(g));
        // a WriteGroup of All is special
        let is_all = tag.write_group().is_some_and(|g| g == "All");
        let table_group = truthy(tag.table().and_then(|t| t.write_group()));
        let allowed = tag.get("AllowGroup").defined().filter(Sv::truthy).map(|v| v.to_pstr());
        let mut found = None;
        for (family, name) in &self.groups {
            let name = &lookup(pdata!("Writer.pl/translateWantGroup"), name).unwrap_or_else(|| name.clone());
            let family0 = || lookup(pdata!("Writer.pl/allFam0"), name);
            // only set tag in specified group
            match family {
                None if is_in(name, 0) => {
                    // don't go to more general write group of "All" if something more specific was
                    // wanted
                    if is_all && found.is_none() {
                        found = Some(groups[0].clone());
                    }
                    continue;
                }
                None if is_in(name, 2) => continue,
                Some(7) if is_same_id(&tag.id().to_pstr(), name) => continue,
                None | Some(7 | 1) => {}
                Some(_) if allowed.is_some() => {}
                Some(family) => {
                    if usize::try_from(*family).is_ok_and(|f| f < 3 && is_in(name, f)) {
                        continue;
                    }
                    let group = family0().filter(|_| is_all && *family == 0)?;
                    found = found.or(Some(group));
                    continue;
                }
            }
            // handle family 1 groups specially
            let is_family0 = family.is_none_or(|f| f == 0);
            if is_all || groups[0] == "EXIF" || groups[0] == "SonyIDC" {
                if !is(name, &self.ifd) {
                    let group = family0().filter(|_| is_all && is_family0)?;
                    found = found.or(Some(group));
                    continue;
                }
                if is_all && !is_family0 && family0().is_some() {
                    return None;
                }
                found = self.ifd.clone(); // write to the specified IFD
            } else if groups[0] == "QuickTime" {
                let group = if groups[1] == "Track#" { &self.track } else { &table_group };
                if !is(name, group) {
                    return None;
                }
                found = group.clone();
            } else if groups[0] == "MIE" {
                if !is(name, &self.mie) {
                    return None;
                }
                // write to specific MIE group
                // set specific write group with document number if specified
                found = self.mie.clone();
                let (Some(mie), Some(group)) = (&self.mie, &table_group) else { continue };
                if mie.len() > 3 && mie[3..].iter().all(u8::is_ascii_digit) {
                    found = Some(group.strip_prefix(b"MIE").map_or_else(|| group.clone(), |g| pcat![mie, g]));
                }
            } else {
                // allow group1 name to be specified
                let is_allowed = allowed.as_ref().is_some_and(|a| matches_all(a, name).unwrap_or(false));
                if !is_allowed && !is_in(name, 1) {
                    return None;
                }
            }
        }
        found.or_else(|| truthy(tag.write_group())).or(table_group).or_else(|| Some(groups[0].clone()))
    }
}

impl ExifTool {
    /// `$self->SetNewValue($tag, $value, %options)`: set the new value of a tag. The value
    /// may be a list; undef deletes the tag. Returns the number of tags set, and an error
    /// message if something went wrong.
    ///
    /// The name may have a trailing "#" to set the ValueConv value, and any number of groups in
    /// front of it, separated by colons. The name "\*" or "all" stands for all tags. Without a
    /// value, all tags in the group are deleted. For lists (such as Keywords), call this repeatedly
    /// for each value in the list.
    ///
    /// @perl Image::ExifTool::SetNewValue
    pub fn set_new_value(
        &mut self,
        tag: impl AsRef<[u8]>,
        value: impl Into<Sv>,
        opts: &SetOpts,
    ) -> (i64, Option<PStr>) {
        let req = Request { opts: opts.clone(), ..Request::default() };
        let result = self.set_value(tag.as_ref().into(), value.into(), req);
        (result.count, result.error)
    }

    /// Same as [`ExifTool::set_new_value`], with a [warning](warn) if something went wrong. This
    /// is what a call in Perl does if it doesn't use the error message. Returns the number of
    /// tags set.
    pub fn set_new_value_or_warn(&mut self, tag: impl AsRef<[u8]>, value: impl Into<Sv>, opts: &SetOpts) -> i64 {
        let req = Request { opts: opts.clone(), ..Request::default() };
        let result = self.set_value(tag.as_ref().into(), value.into(), req);
        if let Some(err) = truthy(result.error).filter(|_| !result.is_quiet) {
            warn(pcat![err, "\n"]);
        }
        result.count
    }

    /// `$self->SetNewValue()`: forget all new values.
    pub fn clear_new_values(&mut self) {
        self.w.new_value.clear();
        self.w.save_count = 0;
        self.w.nv_count = 0;
        self.w.del_group.clear();
    }

    fn set_value(&mut self, tag: PStr, value: Sv, req: Request) -> Outcome {
        let outer = self.outer_match.clone();
        let result = self.find_and_set(tag, value, req);
        self.outer_match = outer;
        result
    }

    fn find_and_set(&mut self, mut tag: PStr, value: Sv, mut req: Request) -> Outcome {
        let mut start = Outcome::default();
        // allow value to be scalar or list reference
        let mut value = match value {
            Sv::Array(items) => {
                let mut items = items.borrow().clone();
                if items.len() > 1 {
                    match self.set_list(&tag, &items, &mut req, &mut start) {
                        Some(value) => value,
                        None => return Outcome::count(start.count),
                    }
                } else {
                    match items.pop().unwrap_or_default() {
                        Sv::Ref(v) => v.borrow().clone(), // (handle single scalar ref in a list)
                        v => v,
                    }
                }
            }
            Sv::Ref(v) => v.borrow().clone(),
            v => v,
        };
        // un-escape as necessary
        if value.is_defined() && !value.is_ref() && !req.is_sanitized {
            value = self.sanitize(&value);
        }
        // set group name in options if specified
        if let Some(m) = rx!(r"(.*):(.+)").captures(&tag) {
            self.outer_match = OuterMatch::new(&[&m[1], &m[2]]);
            req.opts.group = Some(m.pstr(1));
            tag = m.pstr(2);
        }
        // allow trailing '#' for ValueConv value
        if let Some(name) = tag.strip_suffix(b"#") {
            req.opts.ty = Some(ValueType::ValueConv);
            tag = name.into();
            self.outer_match = OuterMatch::new(&[]);
        }
        let default = if self.options.print_conv.truthy() { ValueType::PrintConv } else { ValueType::ValueConv };
        let ty = req.opts.ty.unwrap_or(default);
        // filter value if necessary
        if ty == ValueType::PrintConv && !self.filter(&self.options.filter_w.clone(), &mut value) {
            return Outcome::default();
        }
        let Some(mut want) = Wanted::new(req.opts.group.as_ref()) else { return Outcome::default() };
        // convert from tag key to tag name if necessary
        if let Some(end) = tag.iter().position(|&b| b == b' ') {
            tag = tag.slice(..end);
            self.outer_match = OuterMatch::new(&[]);
        }
        if tag.eq_ignore_ascii_case(b"all") {
            tag = "*".into(); // use '*' instead of 'all'
        }
        if tag == "*" && value.is_undef() && !want.has_family2 && want.groups.len() < 2 {
            let is_excluding = req.opts.replace.is_some_and(|n| n > 1);
            // (but allow tags to be deleted by group2 name)
            if let Some((count, error)) = self.delete_groups(&want, is_excluding) {
                return Outcome { count: start.count + count, error: error.or(start.error), is_quiet: false };
            }
        }
        let Some(mode) = self.write_mode(&req.opts) else { return Outcome::default() };
        want.find_family1();
        // get list of tags we want to set
        let mut tags = find_tags(&tag);
        if tags.is_empty() {
            tags = match self.find_related(&tag, &value, &want, &mut req, start) {
                Ok((tags, outcome)) => {
                    start = outcome;
                    tags
                }
                Err(result) => return result,
            };
        }
        let mut job = Job {
            create_groups: None,
            req,
            value,
            ty,
            want,
            mode,
            count: start.count,
            error: start.error,
            is_preferred_set: false,
            no_create: None,
            protection: None,
            is_found: false,
            also_set: Rc::default(),
            name: tag.clone(),
        };
        let choices = self.choose_tags(&tags, &mut job);
        self.w.check_warn = None; // reset CHECK_PROC warnings
        // loop through all valid tags to find the one(s) to write
        for choice in &choices {
            // don't rewrite tags we already wrote
            if job.also_set.borrow().contains(&addr(&choice.tag)) {
                continue;
            }
            // only process List or non-List tags if specified
            if job.req.list_only.is_some_and(|l| l != choice.tag.is_list()) {
                continue;
            }
            job.name = choice.tag.name();
            // don't write Avoid-ed tags with side effect unless preferred
            if !choice.is_preferred && choice.tag.avoid() && choice.tag.flag("WriteAlso") {
                continue;
            }
            let mut change = Change { shift: 0, add: job.req.opts.add_value };
            match self.set_tag(choice, &mut change, &mut job) {
                Next::Skip => {}
                Next::Stop => return Outcome::default(),
                Next::Count(val) => {
                    job.count += 1;
                    self.set_related(choice, val, change, &mut job);
                }
            }
        }
        self.finish(&tag, job)
    }

    /// Set a list of values: both separately, for tags that are lists, and as a combined string,
    /// which is returned. `None` if they can't be combined.
    fn set_list(&mut self, tag: &PStr, items: &[Sv], req: &mut Request, result: &mut Outcome) -> Option<Sv> {
        // set all list-type tags first
        let replace = req.opts.replace;
        req.list_only = Some(true);
        for item in items {
            let one = self.set_value(tag.clone(), item.clone(), req.clone());
            if truthy(one.error.clone()).is_some() {
                result.error = one.error;
            }
            result.count += one.count;
            req.opts.replace = None; // don't replace earlier values in list
        }
        if items.iter().any(Sv::is_ref) {
            return None; // don't join if list contains objects
        }
        // and now set only non-list tags
        req.opts.replace = replace;
        req.list_only = Some(false);
        Some(Sv::join(self.options.list_sep.to_pstr(), items).into())
    }

    /// Delete all tags in a group (or in all groups), or exclude a group when deleting all.
    /// Returns the number of tags set, and an error. `None` if this is a family 2 group.
    fn delete_groups(&mut self, want: &Wanted, is_excluding: bool) -> Option<(i64, Option<PStr>)> {
        let all = || pdata!("@Writer.pl/delGroups").items().map(Node::to_pstr);
        let mut groups: Vec<PStr> = Vec::new();
        if let Some(want) = &want.text {
            let is_match = |group: &PStr| matches_all(want, group);
            if !want.eq_ignore_ascii_case(b"XMP-*") && !want.eq_ignore_ascii_case(b"XML-*") {
                for group in all() {
                    match is_match(&group) {
                        Ok(true) => groups.push(group),
                        Ok(false) => {}
                        Err(err) => return Some((0, Some(err))),
                    }
                }
            }
            // remove associated groups when excluding from mass delete
            if let (true, Some(first)) = (is_excluding, groups.first().cloned()) {
                groups.extend(associated_groups(&first));
            }
            // allow MIE groups to be deleted by number,
            // and allow any XMP family 1 group to be deleted
            if rx!(r"^(MIE\d+|XM[LP]-[-\w]*\w)$"; "i").is_match(want) {
                groups.push(want.to_ascii_uppercase().into());
            }
            if groups.is_empty() {
                let is_group2 = |n: Node| is_match(&n.to_pstr()).unwrap_or(false);
                if pdata!("@Writer.pl/delGroup2").items().any(is_group2) {
                    return None;
                }
                return Some((0, Some(pcat!["Not a deletable group: ", want])));
            }
        } else {
            // push all groups plus '*', except the protected groups
            let protected = pdata!("$Writer.pl/protectedGroups").to_pstr();
            let is_protected = Regex::cached(&pcat!["^", protected, "$"], "").ok()?;
            groups.extend(all().filter(|g| !is_protected.is_match(g)));
            groups.push("*".into());
        }
        let mut done = Vec::new();
        for group in groups {
            if is_excluding {
                self.exclude_group(group, &mut done);
            } else {
                self.delete_group(&group, &mut done);
            }
        }
        if self.verbose() > 1 && !done.is_empty() {
            done.sort();
            let what = if is_excluding { "Excluding from deletion" } else { "Deleting tags in" };
            self.vprint(1, format!("  {what}: {}\n", names(&done)));
        }
        Some((1, None))
    }

    /// Delete a group, and those that belong to it.
    fn delete_group(&mut self, group: &PStr, done: &mut Vec<PStr>) {
        self.w.del_group.insert(group.clone(), 1);
        // add extra groups to delete if necessary
        for more in pdata!("Writer.pl/delMore").lookup(group).into_iter().flat_map(Node::items) {
            self.w.del_group.insert(more.to_pstr(), 1);
            done.push(more.to_pstr());
        }
        // remove all of this group from previous new values
        self.remove_new_values_for_group(group);
        done.push(group.clone());
    }

    /// Don't delete a group although others are deleted.
    fn exclude_group(&mut self, group: PStr, done: &mut Vec<PStr>) {
        let deleted = &mut self.w.del_group;
        let mut is_excluded = false;
        // (for XMP, XML and their family 1 groups)
        if let Some(main) = group.get(..3).filter(|g| matches!(*g, b"XMP" | b"XML")).map(PStr::from) {
            let all = pcat![main, "-*"];
            let flag = pcat!["-", group];
            if group == main {
                // exclude all related family 1 groups too
                let prefix = pcat![main, "-"];
                deleted.retain(|name, _| {
                    let is_flag = name.starts_with(b"-");
                    let is_related = name.strip_prefix(b"-").unwrap_or(name).starts_with(&prefix);
                    if is_related && !is_flag {
                        done.push(name.clone());
                    }
                    !is_related
                });
            } else if deleted.get(&all).is_some_and(|n| *n != 0) && deleted.get(&flag).is_none_or(|n| *n == 0) {
                // must also exclude XMP or XML to prevent bulk delete
                if deleted.get(&main).is_some_and(|n| *n != 0) {
                    deleted.shift_remove(&main);
                    done.push(main);
                }
                // flag XMP/XML family 1 group for exclusion with leading '-'
                deleted.insert(flag, 1);
                is_excluded = true;
            }
        }
        if deleted.shift_remove(&group).is_some() || is_excluded {
            done.push(group);
        }
    }

    /// Initialize write/create flags. `None` if nothing may be written.
    fn write_mode(&self, opts: &SetOpts) -> Option<Mode> {
        let mut mode = Mode { create_only: false, edit_only: opts.edit_only, edit_group: opts.edit_group };
        let option = self.options.write_mode.to_pstr();
        let has = |c: u8| option.iter().any(|b| b.eq_ignore_ascii_case(&c));
        mode.create_only = !has(b'w'); // don't write existing tags
        if !has(b'c') {
            if mode.create_only {
                return None; // nothing to do unless writing existing tags
            }
            mode.edit_only = true; // don't create new tags
        } else if !has(b'g') {
            mode.edit_group = true; // don't create new groups
        }
        Some(mode)
    }

    /// Find a tag which isn't defined with this name: with a language code, or a shortcut.
    /// Returns the result if there is nothing left to do.
    fn find_related(
        &mut self,
        tag: &PStr,
        value: &Sv,
        want: &Wanted,
        req: &mut Request,
        mut result: Outcome,
    ) -> Result<(Vec<TagRef>, Outcome), Outcome> {
        let mut name = tag.clone();
        let mut is_language = false;
        if let Some((base, lang)) = split_language(tag) {
            name = base;
            is_language = true;
            let mut tags = Vec::new();
            for tag in find_tags(&name) {
                // only allow language codes in tables which support them
                let Some(lang_info) = tag.table().and_then(|t| t.lang_info()) else { continue };
                tags.extend(self.call_lang_info(&lang_info, &tag, &lang));
            }
            if !tags.is_empty() {
                return Ok((tags, result));
            }
        } else if !req.opts.no_shortcut {
            // look for a shortcut or alias
            result.error = None;
            if let Some(tags) = shortcuts::find(tag) {
                req.opts.no_shortcut = true;
                req.is_sanitized = true;
                for tag in tags {
                    let one = self.set_value(tag, value.clone(), req.clone());
                    result.count += one.count;
                    if truthy(one.error.clone()).is_some() {
                        result.error = one.error;
                    }
                }
                if result.count != 0 {
                    result.error = None; // no error if any set successfully
                }
                return Err(result);
            }
        }
        if req.list_only != Some(true) {
            let pre = want.prefix();
            let err = if !tag_exists(&name) {
                if rx!(r"^[-\w*?]+$").is_match(&name) {
                    let mut err = pcat!["Tag '", pre, tag, "' is not defined"].to_vec();
                    if tag.contains(&b'-') {
                        err.extend_from_slice(b" or has a bad language code");
                    }
                    if pre.is_empty() && tag.eq_ignore_ascii_case(b"TAG") {
                        err.extend(pcat![" (specify a writable tag name, not '", tag, "' literally)"].iter());
                    }
                    err.into()
                } else if name.starts_with(b"$") {
                    pcat!["Invalid tag name '", name, "' (remove the leading '$')"]
                } else {
                    pcat!["Invalid tag name '", name, "'"]
                }
            } else if is_language {
                pcat!["Tag '", name, "' does not support alternate languages"]
            } else if want.text.is_some() {
                pcat!["Sorry, ", pre, tag, " doesn't exist or isn't writable"]
            } else {
                pcat!["Sorry, ", tag, " is not writable"]
            };
            self.vprint(2, &err);
            result.error = Some(err);
        }
        Err(result)
    }

    // ---- choice of tags ------------------------------------------------------------------

    /// Determine the groups for all tags found, and the tag with the highest priority group.
    fn choose_tags(&mut self, tags: &[TagRef], job: &mut Job) -> Vec<Choice> {
        let (mut others, mut choices) = (Vec::new(), Vec::new());
        for tag in tags {
            job.name = tag.name(); // get tag name for warnings
            if let Some(choice) = self.check_tag(tag, job) {
                // store WriteAlso tags separately so we can set them first
                let list = if tag.flag("WriteAlso") { &mut choices } else { &mut others };
                list.push(choice);
            }
        }
        // sort tag info list in reverse order of priority (highest number last)
        // so we get the highest priority error message in the end
        others.sort_by_key(|c: &Choice| c.priority);
        // must write any tags which also write other tags first
        choices.append(&mut others);

        // check priorities for each set of tags we are writing
        let mut sets: FxHashMap<PStr, Vec<usize>> = FxHashMap::default();
        for (i, choice) in choices.iter().enumerate() {
            sets.entry(choice.key.clone()).or_default().push(i);
        }
        for set in sets.values() {
            self.find_preferred(&mut choices, set);
        }
        choices
    }

    /// Check if a tag is in the requested groups and may be written, and get its priority.
    fn check_tag(&mut self, tag: &TagRef, job: &mut Job) -> Option<Choice> {
        let table = tag.table()?;
        let own_group = truthy(tag.write_group());
        let level = || tag.preferred().or_else(|| table.get("PREFERRED").defined().map(|v| v.to_int())).unwrap_or(0);
        let preferred = level();
        let mut priority = 0;
        let mut write_group = None;
        if job.want.text.is_some() {
            write_group = Some(job.want.write_group(self, tag)?);
            // highest priority since group was specified (bump priority of preferred tag)
            priority = 1000 + preferred * job.want.groups.len() as i64;
        }
        job.is_found = true;
        // must do a dummy call to the write proc to autoload write package
        // before checking Writable flag
        // (use source table if this was a user-defined table)
        let source = || get_tag_table(table.get("SRC_TABLE").defined()?.to_pstr())?.write_proc();
        if table.write_proc().or_else(source).is_some_and(|writer| !load_writer(&writer)) {
            return None;
        }
        // must still check writable flags in case of UserDefined tags
        let is_writable = match tag.writable() {
            Some(format) => format.truthy(),
            None => truthy(table.writable()).is_some() && !tag.is_sub_dir(),
        };
        if !is_writable {
            return None;
        }
        // set specific write group (if we didn't already)
        let is_general = |g: &PStr| {
            pdata!("Writer.pl/translateWriteGroup").contains(g) && own_group.as_ref().is_none_or(|own| *own != "All")
        };
        let mut write_group = match write_group.filter(|g| !is_general(g)) {
            Some(group) => group,
            None => {
                // use default write group, or group 0 name if no WriteGroup specified
                let group0 = self.get_group(tag, 0);
                let group = own_group.clone().or_else(|| truthy(table.write_group())).unwrap_or_else(|| group0.clone());
                // get priority for this group
                if priority == 0 && !(tag.avoid() && tag.flag("WriteAlso")) {
                    let get = |g: &PStr| self.w.write_priority.get(&lower(g)).copied().filter(|n| *n != 0);
                    priority = get(&group).or_else(|| get(&group0)).unwrap_or(0);
                }
                // adjust priority based on Preferred level for this tag
                priority += preferred;
                group
            }
        };
        // don't write tag if protected
        let is_flat = job.req.opts.no_flat && tag.has("Flat");
        let protected = if is_flat { 1 } else { tag.protected() } & !job.req.opts.protected;
        if protected != 0 {
            let what = match protected {
                1 => "unsafe",
                2 => "protected",
                3 => "unsafe and protected",
                _ => "",
            };
            job.protection = Some(what).filter(|w| !w.is_empty());
            let group = self.write_group1(tag, &write_group);
            self.vprint(1, format!("Sorry, {group}:{} is {what} for writing\n", tag.name()));
            return None;
        }
        // special case to allow override of XMP WriteGroup
        if write_group == "XMP" {
            write_group = own_group.or_else(|| truthy(table.write_group())).unwrap_or(write_group);
        }
        let key = lower(&tag.name());
        // (the level may have changed when the write package was loaded)
        let is_extra = level() != 0;
        Some(Choice { tag: tag.clone(), key, write_group, priority, is_preferred: false, is_extra })
    }

    /// Decide which of the tags with the same name are created. The others are changed only if
    /// they already exist.
    fn find_preferred(&self, choices: &mut [Choice], set: &[usize]) {
        // hack to prefer only a single tag in the QuickTime group
        let is_quicktime = |c: &Choice| c.tag.table().is_some_and(|t| t.group(0) == "QuickTime");
        let highest_quicktime = set.iter().map(|&i| &choices[i]).filter(|c| is_quicktime(c)).map(|c| c.priority).max();
        for &i in set {
            if is_quicktime(&choices[i]) && Some(choices[i].priority) < highest_quicktime {
                choices[i].is_extra = false;
            }
        }
        // create all tags with highest priority
        let highest = set.iter().map(|&i| choices[i].priority).max().unwrap_or(0);
        // don't create tags with priority 0 if group priorities are set
        if highest == 0 && !self.w.write_priority.is_empty() {
            return;
        }
        let mut preferred: Vec<usize> = set.iter().copied().filter(|&i| choices[i].priority == highest).collect();
        // avoid creating tags with 'Avoid' flag set if there are other alternatives
        let avoided = preferred.iter().filter(|&&i| choices[i].tag.avoid()).count();
        if avoided > 0 && avoided < preferred.len() {
            // just remove the 'Avoid' tags since there are other preferred tags
            preferred.retain(|&i| !choices[i].tag.avoid());
        } else if avoided > 0 && highest < 1000 {
            // look for another priority tag to create instead
            let is_better = |c: &Choice| {
                c.priority > 0
                    && c.priority != highest
                    && !c.tag.avoid()
                    && is_permanent(&c.tag) != Some(true)
                    && c.write_group != "MakerNotes"
            };
            let others: Vec<usize> = set.iter().copied().filter(|&i| is_better(&choices[i])).collect();
            if let Some(next) = others.iter().map(|&i| choices[i].priority).max() {
                // change our preferred tags to the next best tags
                preferred = others.into_iter().filter(|&i| choices[i].priority == next).collect();
            }
        }
        for i in preferred {
            choices[i].is_preferred = true;
        }
    }

    /// `$self->GetWriteGroup1($tagInfo, $writeGroup)`: name of the write group or family 1 group
    /// for messages.
    ///
    /// @perl Image::ExifTool::GetWriteGroup1
    pub(super) fn write_group1(&self, tag: &TagRef, write_group: &PStr) -> PStr {
        match &write_group[..] {
            b"MakerNotes" | b"XMP" | b"Composite" | b"QuickTime" => self.get_group(tag, 1),
            _ => write_group.clone(),
        }
    }

    // ---- new values ----------------------------------------------------------------------

    /// Save an error of a tag. It is printed if the verbose level is higher than `level`.
    fn tag_error(&self, job: &mut Job, level: i64, err: PStr) -> Next {
        self.vprint(level, &err);
        job.error = Some(err);
        Next::Skip
    }

    /// Generate the new value for a tag.
    fn set_tag(&mut self, choice: &Choice, change: &mut Change, job: &mut Job) -> Next {
        let tag = &choice.tag;
        let permanent = is_permanent(tag).unwrap_or(choice.write_group == "MakerNotes");
        let id = format!("{}:{}", self.write_group1(tag, &choice.write_group), job.name);
        let deletes_value = job.req.opts.del_value != 0;
        let is_empty = job.value.is_undef() || (!job.value.is_ref() && job.value.to_pstr().is_empty());

        if let Some(shift) = job.req.opts.shift {
            change.shift = shift;
            // (can't currently shift list-type tags, but can add/delete)
            let shiftable = if tag.is_list() { Some(PStr::EMPTY) } else { tag.str("Shift") };
            if !tag.is_list() {
                if shift == 0 {
                    // set shift according to AddValue/DelValue
                    if change.add != 0 {
                        change.shift = 1;
                    }
                    // can shift a date/time with -=, but this is
                    // a conditional delete operation for other tags
                    if deletes_value && shiftable.as_ref().is_some_and(|s| *s == "Time") {
                        change.shift = -1;
                    }
                }
                if is_empty {
                    // (now allow -= to be used for shiftable tag - v8.05)
                    change.shift = 0;
                }
            }
            // can't shift List-type tag
            // and don't try to conditionally delete if Shift is "0"
            let is_fixed = shiftable.is_some_and(|s| {
                !s.truthy() && (change.shift != 0 || (s == "0" && deletes_value))
            });
            if is_fixed {
                return self.tag_error(job, 0, format!("{id} is not shiftable").into());
            }
        }
        let mut val = job.value.clone();
        let mut is_raw = false; // (no conversions)
        if val.is_defined() {
            // check to make sure this is a List or Shift tag if adding
            if change.add != 0 && change.shift == 0 && !tag.is_list() {
                if change.add != 2 {
                    return self.tag_error(job, 2, format!("Can't add {id} (not a List type)").into());
                }
                change.add = 0; // quietly reset this option
            }
            if change.shift != 0 {
                val = match shift_value(tag, val, change.shift) {
                    Ok(shift) => shift,
                    Err(None) => return self.tag_error(job, 2, format!("Shift value for {id} is not a number").into()),
                    Err(Some(err)) => return self.tag_error(job, 2, pcat![err, " for ", id]),
                };
                is_raw = true; // no conversions if shifting tag
            } else if is_empty && deletes_value {
                is_raw = true; // no conversions for deleting empty value
            } else if val.is_hash() && !tag.has("Struct") {
                return self.tag_error(job, 2, format!("Can't write a structure to {id}").into());
            }
        } else if permanent {
            if job.req.opts.ignore_permanent {
                return Next::Stop;
            }
            // can't delete permanent tags, so set them to DelValue or empty string instead
            match tag.get("DelValue").defined() {
                Some(raw) => {
                    val = raw;
                    is_raw = true; // DelValue is the raw value, so no conversion necessary
                }
                None => val = "".into(),
            }
        } else if change.add != 0 || deletes_value {
            return self.tag_error(job, 2, format!("No value to add or delete in {id}").into());
        } else {
            if let Some(check) = tag.get("DelCheck").defined().filter(Sv::truthy) {
                let mut vars = Vars::val(Sv::Undef);
                vars.set("tagInfo", tag);
                vars.set("wantGroup", job.want.text.clone());
                let err = self.eval_check(&check.to_pstr(), &mut vars, "DelCheck");
                val = vars.get("val");
                match err {
                    None => {}
                    // (allow other tags to be set using DelCheck as a hook)
                    Some(err) if !err.truthy() => return Next::Count(val.defined()),
                    Some(err) => {
                        let sep = if err.ends_with(b"delete") { " " } else { " for " };
                        return self.tag_error(job, 2, pcat![err, sep, id]);
                    }
                }
            }
            // set group delete flag if this tag represents an entire group
            if !deletes_value && tag.flag("DelGroup") {
                // (delete extra groups if necessary)
                let mut done = Vec::new();
                self.delete_group(&job.name, &mut done);
                done.rotate_right(1);
                self.vprint(0, format!("  Deleting tags in: {}\n", names(&done)));
                job.count += 1;
                return Next::Skip;
            }
            is_raw = true; // value is not defined, so don't do conversion
        }
        // apply inverse PrintConv and ValueConv conversions
        if !is_raw {
            // set default conversion type used by ConvInv() and CHECK_PROC routines
            self.w.conv_type = Some(job.ty);
            let group = self.write_group1(tag, &choice.write_group);
            let (raw, err) = self.conv_inv(val, tag, &job.name, &group, Some(job.ty), job.want.text.as_ref());
            val = raw;
            match err {
                None => {}
                // empty error string causes error to be ignored without setting the value
                Some(err) if !err.truthy() => return Next::Count(val.defined()),
                err => job.error = err,
            }
        }
        if val.is_undef() && job.value.is_defined() {
            // if value conversion failed, we must still add a NEW_VALUE
            // entry for this tag it it was a DelValue
            if !deletes_value {
                return Next::Skip;
            }
            val = "xxx never delete xxx".into();
        }
        if let Some(replace) = job.req.opts.replace.filter(|n| *n != 0) {
            self.forget_value(choice, job);
            if replace == 2 {
                job.count += 1;
                return Next::Skip;
            }
        }
        if val.is_defined() {
            // we are editing this tag, so create a NEW_VALUE hash entry
            if !self.add_value(choice, &val, *change, permanent, &id, job) {
                return Next::Skip;
            }
        } else if permanent {
            return self.tag_error(job, 1, format!("Can't delete Permanent tag {id}").into());
        } else if change.add != 0 || deletes_value {
            self.vprint(1, "Adding/Deleting nothing does nothing\n");
            return Next::Skip;
        } else {
            // create empty new value hash entry to delete this tag
            self.delete_new_value(tag, &choice.write_group, None);
            if let Some(nv) = self.create_new_value(tag, &choice.write_group, None, false) {
                *nv.want_group.borrow_mut() = job.want.text.clone();
            }
            self.vprint(1, format!("{}Deleting {id}\n", self.w.indent2));
        }
        if let Some(tags) = &job.req.set_tags {
            tags.borrow_mut().insert(addr(tag));
        }
        job.is_preferred_set |= choice.is_preferred;
        Next::Count(val.defined())
    }

    /// Delete the previous new value of a tag, and those of its related tags.
    fn forget_value(&mut self, choice: &Choice, job: &mut Job) {
        self.delete_new_value(&choice.tag, &choice.write_group, job.req.opts.protect_saved);
        // also delete related tag previous new values
        let related = related_tags(choice);
        if !related.is_empty() {
            self.w.indent2 = "+".into();
            for (tag, _) in related {
                let opts = SetOpts { replace: Some(2), ..SetOpts::default() };
                job.count += self.set_value(tag, Sv::Undef, Request { opts, ..Request::default() }).count;
            }
            self.w.indent2.clear();
        }
    }

    /// Add a value to the new values of a tag. False if the tag isn't written.
    fn add_value(
        &mut self,
        choice: &Choice,
        val: &Sv,
        change: Change,
        permanent: bool,
        id: &str,
        job: &mut Job,
    ) -> bool {
        let tag = &choice.tag;
        let opts = job.req.opts.clone();
        let deletes_value = opts.del_value != 0;
        let is_shifting = change.shift != 0;
        let deleting = deletes_value && !is_shifting;
        // ignore new values protected with ProtectSaved
        let Some(nv) = self.create_new_value(tag, &choice.write_group, opts.protect_saved, deleting) else {
            job.count += 1; // (to avoid warning)
            return false;
        };
        if tag.is_list() && opts.replace.is_none_or(|n| n == 0) {
            nv.no_replace.set(true);
        }
        *nv.want_group.borrow_mut() = job.want.text.clone();
        if job.mode.edit_only {
            nv.edit_only.set(true);
        }
        // save maker note fixup information if writing maker notes
        if tag.flag("MakerNotes") {
            *nv.maker_note_fixup.borrow_mut() = opts.fixup.clone();
        }
        if job.mode.create_only {
            // create only (never edit)
            // empty item in DelValue list to never edit existing value
            *nv.del_value.borrow_mut() = Some(vec!["".into()]);
            nv.create_only.set(true);
        } else if deletes_value || change.add != 0 || is_shifting {
            // flag any AddValue or DelValue by creating the DelValue list
            nv.del_value.borrow_mut().get_or_insert_default();
            if is_shifting {
                // add shift value to list
                *nv.shift.borrow_mut() = val.clone();
            } else if deletes_value {
                self.add_del_value(&nv, val, permanent, id);
            }
        }
        // set priority flag to add only the high priority info
        // (will only create the priority tag if it doesn't exist,
        //  others get changed only if they already exist)
        if choice.is_preferred || choice.is_extra {
            let is_newline = |v: &Sv| matches!(&v.to_pstr()[..], b"" | b"\n");
            // also create tag if any DelValue value is empty ('')
            let is_unconditional = nv.del_value.borrow().as_ref().is_none_or(|d| d.is_empty() || d.iter().any(is_newline));
            if permanent || is_shifting {
                // don't create permanent or Shift-ed tag but define IsCreating
                // so we know that it is the preferred tag
                nv.is_creating.set(Some(0));
            } else if (tag.is_list() && !deletes_value) || is_unconditional {
                nv.is_creating.set(Some(match &job.mode {
                    m if m.edit_only => 0,
                    m if m.edit_group => 2,
                    _ => 1,
                }));
                // add to hash of groups where this tag is being created
                let given = &job.req.create_groups;
                let groups = job.create_groups.get_or_insert_with(|| given.clone().unwrap_or_default());
                groups.borrow_mut().insert(self.get_group(tag, 0));
                *nv.create_groups.borrow_mut() = groups.clone();
            }
        }
        if nv.is_creating() {
            self.recreate_groups();
        } else if job.mode.create_only {
            let why = match () {
                () if permanent => "permanent",
                () if tag.avoid() => "avoided",
                () if is_shifting => "shifting",
                () => "not preferred",
            };
            job.no_create = Some(why);
            self.vprint(2, format!("Not creating {id} ({why})\n"));
            return false; // nothing to do (not creating and not editing)
        }
        if is_shifting || !deletes_value {
            add_items(&nv, val);
            if self.verbose() > 1 {
                let verb = match change {
                    Change { shift: 0, add: 0 } => "Writing",
                    Change { shift: 0, .. } => "Adding",
                    _ => "Shifting",
                };
                let when = condition(&nv, choice, job.mode.create_only);
                self.vprint(1, format!("{}{verb} {id}{when}\n", self.w.indent2));
            }
        }
        true
    }

    /// Add a value to those that are deleted.
    fn add_del_value(&self, nv: &NvRef, val: &Sv, permanent: bool, id: &str) {
        let is_list = nv.tag.is_list();
        // don't create if we are replacing a specific value
        let vals = match val {
            Sv::Array(vals) => vals.borrow().clone(),
            val => vec![val.clone()],
        };
        if !is_list && !val.str_eq("") {
            nv.is_creating.set(Some(0));
        }
        if self.verbose() > 1 {
            let verb = if permanent { "Replacing" } else { "Deleting" };
            let from_list = if is_list { " from list" } else { "" };
            for val in &vals {
                let text = if val.is_hash() { serialize_struct(self, val) } else { val.to_pstr() };
                let indent = &self.w.indent2;
                self.vprint(1, pcat![indent, verb, " ", id, from_list, " if value is '", text, "'\n"]);
            }
        }
        // add delete value to list
        nv.del_value.borrow_mut().get_or_insert_default().extend(vals);
    }

    /// Set flag indicating tags were written after groups were deleted.
    fn recreate_groups(&mut self) {
        let mut groups = Vec::new();
        for (group, flag) in &mut self.w.del_group {
            if *flag != 2 {
                *flag = 2;
                groups.push(group.clone());
            }
        }
        if self.verbose() > 1 && !groups.is_empty() {
            groups.sort();
            self.vprint(1, format!("  Writing new tags after deleting groups: {}\n", names(&groups)));
        }
    }

    // ---- related tags --------------------------------------------------------------------

    /// Also write related tags. `val` is the raw value of the tag, or `None` if it is deleted.
    fn set_related(&mut self, choice: &Choice, val: Option<Sv>, change: Change, job: &mut Job) {
        let related = related_tags(choice);
        if related.is_empty() {
            return;
        }
        self.w.indent2 = "+".into(); // indicate related tag with a leading "+"
        let opts = SetOpts {
            ty: Some(ValueType::ValueConv),
            protected: job.req.opts.protected | 2,
            add_value: change.add,
            del_value: job.req.opts.del_value,
            shift: job.req.opts.shift,
            replace: job.req.opts.replace, // handle lists properly
            ..SetOpts::default()
        };
        for (name, expr) in related {
            let mut vars = Vars::val(val.clone());
            vars.set("tagInfo", &choice.tag);
            vars.set_hash("opts", opts.to_hash());
            let result = self.eval_src(&expr, &mut vars);
            let mut warning = result.as_ref().err().cloned().or_else(globals::get_warning).filter(PStr::truthy);
            if warning.is_none() {
                // we wanted to do the eval in case there are side effect, but we
                // don't want to write a value for a tag that is being deleted:
                let val = result.unwrap_or_default().defined().filter(|_| val.is_some());
                let opts = vars.hash("opts").map_or_else(|| opts.clone(), |h| SetOpts::from_hash(&h.borrow()));
                let req = Request {
                    opts,
                    create_groups: job.create_groups.clone(),
                    set_tags: Some(job.also_set.clone()), // remember tags already written
                    ..Request::default()
                };
                let one = catch_warnings(|| self.set_value(name.clone(), val.into(), req));
                job.count += one.count;
                // count this as being set if any related tag is set
                job.is_preferred_set |= one.count != 0 && choice.is_preferred;
                warning = truthy(one.error);
            }
            let Some(warning) = warning.filter(|_| truthy(job.error.clone()).is_none() || self.verbose() > 2) else {
                continue;
            };
            let Some(mut text) = truthy(globals::clean_warning(Some(&warning))) else { continue };
            if !rx!(r" for [-\w:]+$").is_match(&text) {
                text = pcat![text, " for ", tag_name(&name)];
            }
            let group = self.write_group1(&choice.tag, &choice.write_group);
            text = pcat![text, " in ", group, ":", job.name, " (WriteAlso)"];
            self.vprint(2, &text);
            if truthy(job.error.clone()).is_none() {
                job.error = Some(text);
            }
        }
        self.w.indent2.clear();
    }

    /// Decide which error to return.
    fn finish(&self, tag: &PStr, job: Job) -> Outcome {
        let (count, error) = (job.count, job.error);
        if error.is_some() && !job.is_preferred_set {
            // return the error if we couldn't set our priority tag
            return Outcome { count, error, is_quiet: false };
        }
        if count == 0 {
            let pre = job.want.prefix();
            let name = &job.name;
            // (don't print messages again that were printed already)
            let (error, is_printed) = if let Some(what) = job.protection {
                let is_reset = job.req.opts.replace == Some(2);
                (if is_reset { error } else { Some(pcat!["Sorry, ", pre, name, " is ", what, " for writing"]) }, true)
            } else if job.req.list_only == Some(true) {
                (error, false)
            } else if tag.iter().any(|b| matches!(b, b'?' | b'*')) {
                if job.no_create.is_some() {
                    // (ExifTool forgot the "$" before the name of the variable with the group)
                    (Some(pcat!["No tags matching 'pre", tag, "' will be created"]), true)
                } else if job.is_found {
                    (Some(pcat!["Sorry, no writable tags matching '", pre, tag, "'"]), false)
                } else {
                    (Some(pcat!["No matching tags for '", pre, tag, "'"]), false)
                }
            } else if job.no_create.is_some() {
                (Some(pcat!["Not creating ", pre, name]), true)
            } else if job.is_found {
                (Some(pcat!["Sorry, ", pre, name, " is not writable"]), false)
            } else if job.want.text.is_some() {
                (Some(pcat!["Sorry, ", pre, name, " doesn't exist or isn't writable"]), false)
            } else {
                (Some(pcat!["Tag '", pre, name, "' is not defined"]), false)
            };
            if let Some(err) = truthy(error.clone()).filter(|_| !is_printed) {
                self.vprint(2, err);
            }
            return Outcome { count, error, is_quiet: false };
        }
        if let Some(warning) = truthy(self.w.check_warn.clone()) {
            self.vprint(2, &warning);
            return Outcome { count, error: Some(warning), is_quiet: true };
        }
        // (errors of tags that weren't preferred are only returned if verbose)
        let error = if truthy(error.clone()).is_some() && self.verbose() == 0 { None } else { error };
        Outcome { count, error, is_quiet: true }
    }
}

/// The options of a call in Perl code: `Type => 'PrintConv', Replace => 1`.
fn options_of(args: &[Sv]) -> SetOpts {
    let mut opts = SetOpts::default();
    for pair in args.chunks(2) {
        let [key, rest @ ..] = pair else { continue };
        let val = rest.first().cloned().unwrap_or_default();
        let number = val.is_defined().then(|| val.to_int());
        match &*key.to_text() {
            "Type" => opts.ty = value_type(&val),
            "AddValue" => opts.add_value = val.to_int(),
            "DelValue" => opts.del_value = val.to_int(),
            "Group" => opts.group = val.is_defined().then(|| val.to_pstr()),
            "Replace" => opts.replace = number,
            "Protected" => opts.protected = val.to_int(),
            "EditOnly" => opts.edit_only = val.truthy(),
            "EditGroup" => opts.edit_group = val.truthy(),
            "Shift" => opts.shift = number,
            "NoFlat" => opts.no_flat = val.truthy(),
            "NoShortcut" => opts.no_shortcut = val.truthy(),
            "ProtectSaved" => opts.protect_saved = number,
            "IgnorePermanent" => opts.ignore_permanent = val.truthy(),
            _ => (),
        }
    }
    opts
}

/// `$self->SetNewValue($tag, $value, %options)` in Perl code: the number of tags and the error
/// message, or only the number and a warning if the caller doesn't take the message.
fn call(et: &mut ExifTool, args: &[Sv], wants_error: bool) -> (i64, Option<PStr>) {
    let Some(tag) = args.get(1).filter(|t| t.is_defined()).map(Sv::to_pstr) else {
        et.clear_new_values();
        return (1, None);
    };
    let value = args.get(2).cloned().unwrap_or_default();
    let opts = options_of(args.get(3..).unwrap_or_default());
    if wants_error {
        et.set_new_value(tag, value, &opts)
    } else {
        (et.set_new_value_or_warn(tag, value, &opts), None)
    }
}

crate::subs! { "Image::ExifTool" =>
    Ctx SetNewValue = (|et, a| call(et, a, false).0.into(), |et, a| {
        let (count, error) = call(et, a, true);
        vec![count.into(), error.into()]
    });
}

/// Names separated by spaces.
fn names(list: &[PStr]) -> PStr {
    list.join(&b' ').into()
}

/// The name of a tag without its groups.
fn tag_name(tag: &PStr) -> &[u8] {
    tag.rsplit(|&b| b == b':').next().unwrap_or(tag)
}

/// Groups that can't be deleted if this one is kept.
fn associated_groups(group: &PStr) -> Vec<PStr> {
    // remove associated groups in other family
    let list = pdata!("Writer.pl/excludeGroups").lookup(group);
    let mut groups: Vec<PStr> = list.into_iter().flat_map(Node::items).map(Node::to_pstr).collect();
    // remove upstream groups according to JPEG map
    let mut group = Some(group.clone());
    let mut more = std::collections::VecDeque::new();
    while let Some(name) = group {
        let parent = pdata!("Writer.pl/jpegMap").lookup(&name);
        let parent = match parent.map(|p| p.items().map(Node::to_pstr).collect::<Vec<PStr>>()) {
            Some(parents) if !parents.is_empty() => {
                more.extend(parents);
                more.pop_back()
            }
            _ => parent.map(Node::to_pstr),
        };
        group = truthy(parent).or_else(|| more.pop_front());
        groups.extend(group.clone()); // exclude this too
    }
    groups
}

/// Split the name of a tag with a language suffix of the form "-en_CA" or "-<rfc3066>", with the
/// code in its normal case.
fn split_language(tag: &PStr) -> Option<(PStr, PStr)> {
    // (the first is for MIE, the other one for XMP, PNG and QuickTime)
    let m = rx!(r"^([?*\w]+)-([a-z]{2})(_[a-z]{2})$"; "i").captures(tag);
    let other = || rx!(r"^([?*\w]+)-([a-z]{2,3}|[xi])(-[a-z\d]{2,8}(-[a-z\d]{1,8})*)?$"; "i").captures(tag);
    let m = m.or_else(other)?;
    let country = if m[3].len() == 3 { m[3].to_ascii_uppercase() } else { m[3].to_ascii_lowercase() };
    Some((m.pstr(1), pcat![m[2].to_ascii_lowercase(), country]))
}

/// The amount by which a value is shifted, with its direction. The error is `None` if it isn't a
/// number.
fn shift_value(tag: &TagRef, mut val: Sv, shift: i64) -> Result<Sv, Option<PStr>> {
    let kind = truthy(tag.str("Shift")).filter(|k| *k == "Time");
    if let Some(kind) = kind {
        // add '+' or '-' prefix to indicate shift direction
        let val = pcat![if shift > 0 { "+" } else { "-" }, val.to_pstr()];
        // check the shift for validity
        check_shift(&kind.to_text(), &val).map_err(Some)?;
        return Ok(val.into());
    }
    if !convert::is_float(&mut val) {
        return Err(None);
    }
    Ok(num::mul(&val.numify(), &shift.into()))
}

/// Set the value of a tag, or add it to the values of a list.
fn add_items(nv: &NvRef, val: &Sv) {
    let mut values = nv.value.borrow_mut();
    let values = values.get_or_insert_default();
    if !nv.tag.is_list() {
        // not a List tag -- overwrite existing value
        values.clear();
        values.push(val.clone());
        return;
    }
    let items = match val {
        Sv::Array(items) => items.borrow().clone(),
        val => vec![val.clone()],
    };
    let at = match nv.add_before.get() {
        // values from a later argument have been added (ie. Replace=0)
        // to this list, so the new values should come before these
        Some(0) => 0,
        Some(n) if values.len() >= n => values.len() - n,
        // add at end of existing list
        _ => values.len(),
    };
    values.splice(at..at, items);
}

/// When is a new value written? (text for messages)
fn condition(nv: &NvRef, choice: &Choice, create_only: bool) -> String {
    let group = &choice.write_group;
    if nv.tag.is_composite() {
        // (composite tags don't technically exist in the file)
        let related = related_tags(choice);
        let tags: Vec<String> = related.iter().map(|(tag, _)| PStr::from(tag_name(tag)).to_string()).collect();
        return if tags.is_empty() { String::new() } else { format!(" (+{}):", tags.join(",+")) };
    }
    match nv.is_creating.get() {
        Some(2) if create_only => format!(" if {group} exists and tag doesn't"),
        Some(2) => format!(" if {group} exists"),
        Some(1) if create_only => " if tag doesn't exist".into(),
        Some(1) => String::new(),
        _ if nv.del_value.borrow().as_ref().is_some_and(|d| !d.is_empty()) => " if tag was deleted".into(),
        _ => " if tag exists".into(),
    }
}

/// `WriteAlso`: the names of related tags with their groups, and the expressions for their
/// values, sorted by name.
fn related_tags(choice: &Choice) -> Vec<(PStr, PStr)> {
    let also = choice.tag.get("WriteAlso");
    let Some(also) = also.as_hash() else { return Vec::new() };
    let is_all = choice.tag.write_group().is_some_and(|g| g == "All");
    let mut tags: Vec<(&PStr, PStr)> = also.iter().map(|(tag, expr)| (tag, expr.to_pstr())).collect();
    tags.sort_by(|a, b| a.0.cmp(b.0));
    let group = if is_all { pcat![choice.write_group, ":"] } else { PStr::EMPTY };
    tags.into_iter().map(|(tag, expr)| (pcat![group, tag], expr)).collect()
}

impl SetOpts {
    /// The options as they are in Perl, for expressions that change them.
    fn to_hash(&self) -> Hv {
        let ty = match self.ty {
            None => Sv::Undef,
            Some(ValueType::PrintConv) => "PrintConv".into(),
            Some(ValueType::ValueConv) => "ValueConv".into(),
            Some(_) => "Raw".into(),
        };
        let flag = |n: i64| if n == 0 { Sv::Undef } else { n.into() };
        let opts = [
            ("Type", ty),
            ("Protected", self.protected.into()),
            ("AddValue", flag(self.add_value)),
            ("DelValue", flag(self.del_value)),
            ("Shift", self.shift.into()),
            ("Replace", self.replace.into()),
        ];
        opts.into_iter().map(|(k, v)| (k.into(), v)).collect()
    }

    /// The options in the arguments of a call in Perl code.
    pub fn from_hash(opts: &Hv) -> SetOpts {
        let get = |name: &str| opts.get(name.as_bytes()).cloned().and_then(Sv::defined);
        let flag = |name: &str| get(name).is_some_and(|v| v.truthy());
        let int = |name: &str| get(name).map(|v| v.to_int());
        SetOpts {
            ty: get("Type").filter(Sv::truthy).map(|ty| match &ty.to_pstr()[..] {
                b"PrintConv" => ValueType::PrintConv,
                b"ValueConv" => ValueType::ValueConv,
                _ => ValueType::Raw,
            }),
            add_value: int("AddValue").unwrap_or(0),
            del_value: int("DelValue").unwrap_or(0),
            group: get("Group").map(|v| v.to_pstr()),
            replace: int("Replace"),
            protected: int("Protected").unwrap_or(0),
            edit_only: flag("EditOnly"),
            edit_group: flag("EditGroup"),
            shift: int("Shift"),
            no_flat: flag("NoFlat"),
            no_shortcut: flag("NoShortcut"),
            protect_saved: int("ProtectSaved"),
            ignore_permanent: flag("IgnorePermanent"),
            fixup: None,
        }
    }
}
