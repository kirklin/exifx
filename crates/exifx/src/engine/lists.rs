// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of all tags and groups (from `Writer.pl`).

use super::table::{get_tag_table, require, Table};
use super::tag::{TagId, TagRef};
use super::{globals, ExifTool};
use crate::data::Node;
use crate::formats::xmp::add_flattened_tags;
use crate::pdata;
use crate::perl::regex::Regex;
use crate::perl::{warn, CodeRef, PStr, Sv};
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
    /// `$loadedAllTables`
    static LOADED: Cell<bool> = const { Cell::new(false) };
}

/// `LoadAllTables()`: load all modules, and all tables that they refer to.
///
/// @perl Image::ExifTool::LoadAllTables
pub fn load_all_tables() {
    if LOADED.get() {
        return;
    }
    // (this subroutine is in Writer.pl, which adds user-defined tags to the lookup when it is loaded)
    super::lookup::update();
    // load all of our non-referenced tables (first our modules)
    for name in pdata!("@Image::ExifTool::loadAllTables").items() {
        let name = name.text();
        let main = if name.contains(':') { "" } else { "::Main" };
        get_tag_table(format!("Image::ExifTool::{name}{main}"));
    }
    // (then our special tables)
    get_tag_table("Image::ExifTool::Extra");
    get_tag_table("Image::ExifTool::Composite");
    // load all tables referenced by the current tables, including those that are added
    // to the list while doing this
    let mut next = 0;
    while let Some(name) = globals::with(|g| g.table_order.get(next).cloned()) {
        next += 1;
        let Some(table) = get_tag_table(&name) else { continue };
        load_writer(table);
        for tag in all_tags_of(table) {
            if let Some(name) = tag.sub_dir().and_then(|s| s.tag_table.clone()) {
                get_tag_table(&name);
            }
        }
    }
    LOADED.set(true);
}

/// Load the module with the writing functions of a table, in case it adds tags to the table
/// (done by a dummy call of the `WRITE_PROC` in Perl).
fn load_writer(table: Table) {
    if let Some(CodeRef::Native(sub)) = table.write_proc() {
        if let Some(file) = sub.name.rsplit_once("::").and_then(|(module, _)| write_module(module)) {
            require(&format!("Image/ExifTool/{file}"));
        }
    }
}

/// The file for a module: `Image::ExifTool::Exif` => `WriteExif.pl`, if there is one.
fn write_module(module: &str) -> Option<String> {
    let file = match module.strip_prefix("Image::ExifTool::") {
        Some(name) => format!("Write{name}.pl"),
        None => "Writer.pl".into(),
    };
    pdata!("module/package").contains(&file).then_some(file)
}

/// All tables that are loaded.
fn all_tables() -> Vec<Table> {
    let names = globals::with(|g| g.table_order.clone());
    names.iter().filter_map(get_tag_table).collect()
}

/// All definitions of a table.
fn all_tags_of(table: Table) -> Vec<TagRef> {
    table.keys().into_iter().flat_map(|id| table.info_list(id)).collect()
}

/// `GetAllTags($group)`: names of all tags, sorted. `group` may have several names separated by
/// colons. (Tags of specific IFDs can't be listed.)
///
/// @perl Image::ExifTool::GetAllTags
pub fn get_all_tags(group: Option<&[u8]>) -> Vec<PStr> {
    // don't list subdirectories unless they are writable
    tag_names(group, |_, tag| !tag.is_sub_dir() || tag.writable().is_some_and(|w| w.truthy()))
}

/// `GetWritableTags($group)`: names of all writable tags, sorted. `group` is the same as for
/// [`get_all_tags`].
///
/// @perl Image::ExifTool::GetWritableTags
pub fn get_writable_tags(group: Option<&[u8]>) -> Vec<PStr> {
    tag_names(group, |table, tag| match tag.writable() {
        Some(w) => w.truthy(),
        None => table.flag("WRITABLE") && !tag.is_sub_dir(),
    })
}

/// Names of the tags in all tables which are in a group and fulfil a condition.
fn tag_names(group: Option<&[u8]>, wanted: impl Fn(Table, &TagRef) -> bool) -> Vec<PStr> {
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

/// A group name given by the user, which is part of a regular expression in Perl.
enum GroupPattern {
    Name(PStr),
    Pattern(PStr),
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
        if name.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            GroupPattern::Name(name.into())
        } else {
            GroupPattern::Pattern([b"^", name, b"$"].concat().into())
        }
    };
    groups.split(|&b| b == b':').map(pattern).collect()
}

/// `GetAllGroups($self, $family)`: names of all groups in a family, sorted. With `hex_ids`
/// (the `HexTagIDs` option), the numeric IDs in the names of family 7 are hexadecimal.
///
/// @perl Image::ExifTool::GetAllGroups
pub fn get_all_groups(family: &str, hex_ids: bool) -> Vec<PStr> {
    let family = if family.is_empty() { "0" } else { family };
    // (tables have groups only for the usual form of the number, not for "00")
    let family_index = family.parse().ok().filter(|n: &usize| n.to_string() == family).unwrap_or(usize::MAX);
    let family = Sv::from(family).to_int();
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
    let mut groups: BTreeSet<PStr> = BTreeSet::new();
    if family == 1 {
        groups.extend(OTHER_GROUPS.map(PStr::from));
    }
    // loop through all tag tables and get all group names
    for table in all_tables() {
        groups.extend(table.groups().get(family_index).filter(PStr::truthy));
        for tag in all_tags_of(table) {
            if family == 7 {
                groups.insert(id_group(&tag, hex_ids));
            } else {
                groups.extend(tag.groups().and_then(|g| g.get(family_index)).filter(PStr::truthy));
            }
        }
    }
    groups.remove(&b"*"[..]); // (not a real group)
    let mut groups: Vec<PStr> = groups.into_iter().collect();
    groups.sort_by_cached_key(|g| g.to_ascii_lowercase());
    groups
}

/// Names of the EXIF formats in the order of their numbers. ("binary" has the same number as
/// "undef", which comes first in the table. The order of these two is random in Perl.)
fn format_names() -> Vec<PStr> {
    let mut formats: Vec<(i64, PStr)> =
        pdata!("Image::ExifTool::Exif::formatNumber").iter().map(|(name, n)| (n.to_int(), name.into())).collect();
    formats.sort_by_key(|(n, name)| (*n, *name == "binary"));
    formats.into_iter().map(|(_, name)| name).collect()
}

/// Group of family 7 for a tag: "ID-271", or "ID-0x10f".
fn id_group(tag: &TagRef, hex_ids: bool) -> PStr {
    let mut name = b"ID-".to_vec();
    match tag.id() {
        TagId::Int(id) if hex_ids && id >= 0 => name.extend(format!("0x{id:x}").bytes()),
        id => {
            for &b in id.to_pstr().iter() {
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

/// `GetDeleteGroups()`: names of all groups that can be deleted, sorted.
///
/// @perl Image::ExifTool::GetDeleteGroups
pub fn get_delete_groups() -> Vec<PStr> {
    super::binary::init_order();
    let lists = [pdata!("@Writer.pl/delGroups"), pdata!("@Writer.pl/delGroup2")];
    let mut groups: Vec<PStr> = lists.iter().flat_map(|l| l.items()).map(Node::to_pstr).collect();
    groups.sort_by_cached_key(|g| g.to_ascii_lowercase());
    groups
}
