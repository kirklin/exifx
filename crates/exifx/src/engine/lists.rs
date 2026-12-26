// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of all tags and groups.

use super::{globals, ExifTool};
use super::modules::load_writer;
use super::table::{get_tag_table, Table};
use super::tag::{known_group, own_group, TagId, TagRef};
use crate::tables;
use crate::formats::xmp::add_flattened_tags;
use crate::regex::Regex;
use crate::value::{Str, Value};
use crate::warnings::warn;
use std::cell::Cell;
use std::collections::BTreeSet;

/// Groups of family 1 which aren't in the tables.
const OTHER_GROUPS: [&str; 9] = [
    "Garmin",
    "AudioItemList",
    "AudioUserData",
    "VideoItemList",
    "VideoUserData",
    "Track#Keys",
    "Track#ItemList",
    "Track#UserData",
    "KFIX",
];

thread_local! {
    /// Are all tables loaded?
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

/// Load all modules, and all tables that they refer to.
pub fn load_all_tables() {
    if LOADED.get() {
        return;
    }
    // load all of our non-referenced tables (first our modules)
    for name in tables::general::LOAD_ALL_TABLES {
        let main = if name.contains(':') { "" } else { "::Main" };
        get_tag_table(format!("{name}{main}"));
    }
    // (then our special tables)
    get_tag_table("Extra");
    get_tag_table("Composite");
    // load all tables referenced by the current tables, including those that are added
    // to the list while doing this
    let mut next = 0;
    while let Some(table) = globals::with(|g| g.table_order.get(next).copied()) {
        next += 1;
        load_writer(table);
        for tag in all_tags_of(table) {
            if let Some(sub) = tag.sub_dir() {
                sub.table();
            }
        }
    }
    LOADED.set(true);
}

/// All tables that are loaded.
fn all_tables() -> Vec<Table> {
    globals::with(|g| g.table_order.clone())
}

/// All definitions of a table.
fn all_tags_of(table: Table) -> Vec<TagRef> {
    table.keys().into_iter().flat_map(|id| table.info_list(id)).collect()
}

/// Names of all tags, sorted. `group` may have several names separated by colons. (Tags of specific IFDs can't be listed.)
pub fn get_all_tags(group: Option<&[u8]>) -> Vec<Str> {
    // don't list subdirectories unless they are writable
    tag_names(group, |_, tag| !tag.is_sub_dir() || tag.is_writable())
}

/// Names of all writable tags, sorted. `group` is the same as for [`get_all_tags`].
pub fn get_writable_tags(group: Option<&[u8]>) -> Vec<Str> {
    tag_names(group, |table, tag| match tag.writable() {
        Some(_) => tag.is_writable(),
        None => table.is_writable() && !tag.is_sub_dir(),
    })
}

/// Names of the tags in all tables which are in a group and fulfil a condition.
fn tag_names(group: Option<&[u8]>, wanted: impl Fn(Table, &TagRef) -> bool) -> Vec<Str> {
    let groups = group.filter(|g| !g.is_empty() && *g != b"0").map(group_patterns).unwrap_or_default();
    let et = ExifTool::new();
    load_all_tables();
    let mut names = BTreeSet::new();
    for table in all_tables() {
        // generate flattened tag names for structure fields if this is an XMP table
        if table.group(0) == "XMP" {
            add_flattened_tags(table, None, false, false);
        }
        for tag in all_tags_of(table) {
            let name = tag.name();
            if !name.truthy() {
                warn("no name for tag!\n");
                continue;
            }
            if !wanted(table, &tag) || tag.hidden().is_some_and(|h| h != 0) {
                continue;
            }
            if !groups.is_empty() {
                let names = et.get_all_groups_of(&tag, false);
                if !groups.iter().all(|g| names.iter().any(|n| g.matches(n))) {
                    continue;
                }
            }
            names.insert(name);
        }
    }
    names.into_iter().collect()
}

/// A group name given by the user, which may be a regular expression.
enum GroupPattern {
    Name(Str),
    Pattern(Str),
}

impl GroupPattern {
    fn matches(&self, name: &[u8]) -> bool {
        match self {
            GroupPattern::Name(n) => n.eq_ignore_ascii_case(name),
            GroupPattern::Pattern(p) => Regex::cached(p, "i").is_ok_and(|r| r.is_match(name)),
        }
    }
}

fn group_patterns(groups: &[u8]) -> Vec<GroupPattern> {
    let pattern = |name: &[u8]| {
        let name = known_group(name);
        if name.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            GroupPattern::Name(name.into())
        } else {
            GroupPattern::Pattern([b"^", name, b"$"].concat().into())
        }
    };
    groups.split(|&b| b == b':').map(pattern).collect()
}

/// Names of all groups in a family, sorted. With `hex_ids` (the `HexTagIDs` option), the numeric IDs in the names of
/// family 7 are hexadecimal.
pub fn get_all_groups(family: &str, hex_ids: bool) -> Vec<Str> {
    let family = if family.is_empty() { "0" } else { family };
    // (tables have groups only for the usual form of the number, not for "00")
    let family_index = family.parse().ok().filter(|n: &usize| n.to_string() == family).unwrap_or(usize::MAX);
    let family = Value::from(family).to_int();
    let fixed: &[&str] = match family {
        3 => &["Doc#", "Main"],
        4 => &["Copy#"],
        5 => &["[too many possibilities to list]"],
        6 => return format_names(),
        8 => &["File#"],
        _ => &[],
    };
    if !fixed.is_empty() {
        return fixed.iter().map(|&s| s.into()).collect();
    }
    load_all_tables(); // first load all our tables
    let mut groups: BTreeSet<Str> = BTreeSet::new();
    if family == 1 {
        groups.extend(OTHER_GROUPS.map(Str::from));
    }
    // loop through all tag tables and get all group names
    for table in all_tables() {
        groups.extend(table.groups().get(family_index).filter(Str::truthy));
        for tag in all_tags_of(table) {
            if family == 7 {
                groups.insert(id_group(&tag, hex_ids));
            } else {
                groups.extend(tag.groups().and_then(|g| g.get(family_index)).filter(Str::truthy));
            }
        }
    }
    groups.remove(&b"*"[..]); // (not a real group)
    let mut groups: Vec<Str> = groups.into_iter().collect();
    groups.sort_by_cached_key(|g| g.to_ascii_lowercase());
    groups
}

/// Names of the EXIF formats in the order of their numbers. ("binary" has the same number as "undef", which comes first in
/// the table. ExifTool lists these two in a random order.)
fn format_names() -> Vec<Str> {
    let mut formats = tables::exif::FORMAT_NUMBER.to_vec();
    formats.sort_by_key(|(name, n)| (*n, *name == "binary"));
    formats.into_iter().map(|(name, _)| name.into()).collect()
}

/// Group of family 7 for a tag: "ID-271", or "ID-0x10f".
fn id_group(tag: &TagRef, hex_ids: bool) -> Str {
    let mut name = b"ID-".to_vec();
    match tag.id() {
        TagId::Int(id) if hex_ids && id >= 0 => name.extend(format!("0x{id:x}").bytes()),
        id => {
            for &b in id.to_str().iter() {
                if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                    name.push(b);
                } else {
                    name.extend(format!("{b:02x}").bytes());
                }
            }
        }
    }
    name.into()
}

/// Names of all groups that can be deleted, sorted.
pub fn get_delete_groups() -> Vec<Str> {
    super::binary::init_order();
    let lists = [tables::writer::DEL_GROUPS, tables::writer::DEL_GROUP2];
    let own = |group: &'static str| if group == "ExifTool" { own_group() } else { group };
    let mut groups: Vec<Str> = lists.concat().into_iter().map(|g| own(g).into()).collect();
    groups.sort_by_cached_key(|g| g.to_ascii_lowercase());
    groups
}
