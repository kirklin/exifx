// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding writable tags by name (port of `TagLookup.pm`).
//!
//! The names of all writable tags are known in advance, with the tables and IDs where they are
//! defined, so only tables with a matching tag must be loaded. Tags from configuration files and
//! plug-in modules are added when they become known.

use super::globals;
use super::info::{glob_match, is_glob, wildcard_expression};
use super::registry::load_writer;
use super::table::{add_shared_tag, get_tag_table, is_loaded, is_special, make_definitions, make_tag_name};
use super::table::{raw_table, require, user_definitions, Table};
use super::tag::{TagId, TagRef};
use crate::data::{Kind, Node};
use crate::formats::xmp::{add_flattened_tags, struct_table};
use crate::pdata;
use crate::perl::regex::Variable;
use crate::perl::{self, warn, HashRef, PStr, Sv};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

/// IDs of the tags with some name in one table.
#[derive(Clone, Default)]
struct Ids {
    /// The tags are fields of this structure. They are added to the table with
    /// [`add_flattened_tags`] when they are used.
    root: Option<TagId>,
    ids: Vec<TagId>,
}

impl Ids {
    fn from_node(n: Node) -> Ids {
        let id = |n: Node| TagId::new(n.to_pstr());
        if n.kind() != Kind::List {
            return Ids { root: None, ids: vec![id(n)] };
        }
        let root = n.at(0).and_then(Node::target);
        Ids { root: root.map(id), ids: n.items().skip(usize::from(root.is_some())).map(id).collect() }
    }
}

/// Changes to the lookup since the start of the program.
#[derive(Default)]
struct Changes {
    /// `%UserDefined` and the names of its tables that were added.
    user: Option<HashRef>,
    user_tables: FxHashSet<PStr>,
    /// Names of tables that aren't in the static list.
    tables: Vec<PStr>,
    /// New and changed entries (by the number of the table).
    names: FxHashMap<PStr, BTreeMap<usize, Ids>>,
}

thread_local! {
    static CHANGES: RefCell<Changes> = RefCell::default();
}

/// `@tableList`: name of a table by its number.
fn table_name(i: usize) -> Option<PStr> {
    let list = pdata!("@TagLookup.pm/tableList");
    match list.at(i) {
        Some(n) => Some(n.to_pstr()),
        None => CHANGES.with_borrow(|c| c.tables.get(i - list.len()).cloned()),
    }
}

/// `%tableNumHash`: number of a table in the static list.
fn table_number(name: &[u8]) -> Option<usize> {
    thread_local!(static NUMBERS: FxHashMap<&'static [u8], usize> =
        pdata!("@TagLookup.pm/tableList").items().enumerate().map(|(i, n)| (n.bytes(), i)).collect());
    NUMBERS.with(|n| n.get(name).copied())
}

/// `$tagLookup{$lcTag}`: where the tags with a (lower case) name are.
fn entries(name: &[u8]) -> Option<BTreeMap<usize, Ids>> {
    if let Some(e) = CHANGES.with_borrow(|c| c.names.get(name).cloned()) {
        return Some(e);
    }
    let node = pdata!("TagLookup.pm/tagLookup").lookup(name)?;
    let number = |k: &[u8]| std::str::from_utf8(k).ok()?.parse().ok();
    Some(node.iter().filter_map(|(k, v)| Some((number(k)?, Ids::from_node(v)))).collect())
}

/// Add the tags that were defined since the last call.
pub(crate) fn update() {
    // user-defined tags
    let user = globals::with(|g| g.user_defined.clone());
    if let Some(user) = user {
        let mut names: Vec<PStr> = user.borrow().keys().cloned().collect();
        names.sort();
        let new = CHANGES.with_borrow_mut(|c| {
            if !c.user.as_ref().is_some_and(|u| Rc::ptr_eq(u, &user)) {
                c.user = Some(user);
                c.user_tables.clear();
            }
            names.retain(|n| c.user_tables.insert(n.clone()));
            names
        });
        for name in new {
            if let Some(defs) = user_definitions(&name) {
                add_tags(Defs::Hash(defs), &name);
            }
        }
    }
    // tags of plug-in modules
    let plugins = globals::with(|g| std::mem::take(&mut g.plugin_tags));
    for (tags, table) in plugins {
        if let Some(t) = raw_table(&tags.to_text()) {
            add_tags(Defs::Table(t), &table);
        }
    }
}

/// Definitions of tags that are added to the lookup.
pub enum Defs {
    /// Tag definitions by their ID.
    Hash(HashRef),
    Table(Table),
}

impl Defs {
    fn ids(&self) -> Vec<TagId> {
        match self {
            Defs::Hash(h) => h.borrow().keys().filter(|k| !is_special(k)).map(|k| TagId::new(k.clone())).collect(),
            Defs::Table(t) => t.keys(),
        }
    }

    fn get(&self, id: &TagId) -> Option<TagRef> {
        match self {
            Defs::Hash(h) => match h.borrow().get(&id.to_pstr()) {
                Some(Sv::Tag(t)) => Some(t.clone()),
                _ => None,
            },
            Defs::Table(t) => t.info(id),
        }
    }

    fn contains(&self, id: &TagId) -> bool {
        match self {
            Defs::Hash(h) => h.borrow().contains_key(&id.to_pstr()),
            Defs::Table(t) => t.contains(id),
        }
    }

    fn namespace(&self) -> Sv {
        match self {
            Defs::Hash(h) => h.borrow().get(&b"NAMESPACE"[..]).cloned().unwrap_or_default(),
            Defs::Table(t) => t.get("NAMESPACE"),
        }
    }
}

/// One of the fields of a structure, which becomes a tag of its own.
struct FlatTag {
    /// ID of the outermost structure
    root: TagId,
    id: TagId,
    /// lower case name
    name: PStr,
}

/// `AddFields($table, $tagID, $lcTag, ...)`: find the names of the flattened tags for all fields
/// of a user-defined structure.
///
/// @perl Image::ExifTool::TagLookup::AddFields
fn add_fields(defs: &Defs, tag: &TagRef, root: &TagId, id: &TagId, name: &PStr, out: &mut Vec<FlatTag>) {
    let _call = perl::enter("Image::ExifTool::TagLookup::AddFields");
    let id = id.to_pstr();
    if id.len() > 500 {
        return; // avoid deep recursion
    }
    let Some(fields) = struct_table(tag) else {
        warn(format!("No definition for structure '{}'\n", tag.get("Struct").to_pstr()));
        return;
    };
    // inherit NAMESPACE from parent table if it doesn't exist
    if !fields.exists("NAMESPACE") {
        fields.set("NAMESPACE", defs.namespace());
    }
    for field in fields.keys() {
        let field_name = field.to_pstr();
        let flat_id = TagId::new([&id[..], &field_name.ucfirst()].concat().into());
        let info = fields.info(&field);
        // use name of existing flattened tag if already defined
        let name = match defs.get(&flat_id).map(|t| t.name()).filter(PStr::truthy) {
            Some(n) => n.to_ascii_lowercase(),
            None => {
                let flat = info.as_ref().and_then(|t| t.str("FlatName")).filter(PStr::truthy);
                // remove illegal characters
                let field = field_name.iter().copied().filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
                let flat = flat.map_or_else(|| field.collect(), |n| n.to_vec());
                [&name[..], &flat.to_ascii_lowercase()].concat()
            }
        };
        let name = PStr::from(name);
        out.push(FlatTag { root: root.clone(), id: flat_id.clone(), name: name.clone() });
        // recursively add flattened tags for all sub-fields
        if let Some(info) = info.filter(|t| t.flag("Struct")) {
            add_fields(defs, &info, root, &flat_id, &name, out);
        }
    }
}

/// Change the entry of a name for one table.
fn change<R>(name: &PStr, table: usize, f: impl FnOnce(&mut Ids) -> R) -> R {
    let mut entry = entries(name).unwrap_or_default();
    let result = f(entry.entry(table).or_default());
    CHANGES.with_borrow_mut(|c| c.names.insert(name.clone(), entry));
    result
}

/// Add an ID to the entry for a name. True if it was there already.
fn add_id(name: &PStr, table: usize, id: &TagId) -> bool {
    change(name, table, |ids| {
        let known = ids.ids.contains(id);
        if !known {
            ids.ids.push(id.clone());
        }
        known
    })
}

/// Add a tag with all fields of its structure. True if it was in the lookup already.
fn add_tag(defs: &Defs, table: usize, id: &TagId, tag: &TagRef) -> bool {
    if !tag.name().truthy() {
        tag.set_name(make_tag_name(&id.to_pstr()));
    }
    let name = PStr::from(tag.name().to_ascii_lowercase());
    // use new ID of tag in Composite table in case it changed
    let id = tag.get("NewTagID").defined().map_or_else(|| id.clone(), |new| TagId::new(new.to_pstr()));
    // if this is a structure, add all flattened tag names to lookup
    let mut fields = Vec::new();
    if tag.flag("Struct") {
        let flat = tag.str("FlatName").filter(PStr::truthy).map_or_else(|| name.clone(), |n| n.to_ascii_lowercase().into());
        add_fields(defs, tag, &id, &id, &flat, &mut fields);
    }
    let known = add_id(&name, table, &id);
    for f in fields {
        // (there must be only one structure)
        change(&f.name, table, |ids| {
            ids.root.get_or_insert(f.root);
        });
        if !defs.contains(&f.id) {
            add_id(&f.name, table, &f.id);
        }
    }
    known
}

/// A table that exists before it is used for the first time: its module is loaded, or it is
/// defined in the configuration file.
fn existing_table(name: &PStr) -> Option<Table> {
    let name = name.to_text();
    let module = name.rsplit_once("::").map_or(&name[..], |(m, _)| m);
    if Node::root(&name).is_some() && !is_loaded(module) {
        return None;
    }
    raw_table(&name)
}

/// `AddTags(\%tags, $table)`: add tags to the lookup (for user-defined tags, etc). They are
/// added even though it isn't known if they are writable, to avoid loading the module.
///
/// @perl Image::ExifTool::TagLookup::AddTags
pub fn add_tags(defs: Defs, table: &PStr) {
    let mut queued = FxHashSet::default();
    let mut queue = VecDeque::from([(defs, table.clone())]);
    while let Some((defs, table)) = queue.pop_front() {
        let number = table_number(&table).unwrap_or_else(|| {
            // add new table to list
            CHANGES.with_borrow_mut(|c| {
                c.tables.push(table.clone());
                pdata!("@TagLookup.pm/tableList").len() + c.tables.len() - 1
            })
        });
        for id in defs.ids() {
            let Some(tag) = defs.get(&id) else { continue };
            if add_tag(&defs, number, &id, &tag) {
                continue;
            }
            // add any new subdirectory tables (unless done already)
            let Some(sub_name) = tag.sub_dir().and_then(|s| s.tag_table.clone()) else { continue };
            if table_number(&sub_name).is_some() || queued.contains(&sub_name) {
                continue;
            }
            if let Some(sub_table) = existing_table(&sub_name) {
                // save source table name so we can load it when necessary
                sub_table.set("SRC_TABLE", &table);
                queue.push_back((Defs::Table(sub_table), sub_name.clone()));
                queued.insert(sub_name);
            }
        }
    }
}

/// `AddUserDefinedTags($table, %tags)`: add tags to a table at run time. The keys are the tag IDs, and
/// the values are the definitions or names of the tags. Existing tags with these IDs are replaced.
/// Returns the number of tags that were added.
///
/// @perl Image::ExifTool::AddUserDefinedTags
pub fn add_user_defined_tags(table_name: &PStr, tags: HashRef) -> i64 {
    let Some(table) = get_tag_table(table_name) else { return 0 };
    make_definitions(&mut tags.borrow_mut());
    // add tags to writer lookup
    update();
    add_tags(Defs::Hash(tags.clone()), table_name);
    let mut count = 0;
    for (id, tag) in tags.borrow().iter() {
        let Sv::Tag(tag) = tag else { continue };
        table.remove(id); // delete old entry if it existed
        add_shared_tag(table, id, tag.clone(), true);
        if *table_name == "Image::ExifTool::Composite" {
            tag.set("IsComposite", 1);
        }
        count += 1;
    }
    count
}

/// `TagExists($tag)`: is there a tag with this name (writable or not)?
///
/// @perl Image::ExifTool::TagLookup::TagExists
pub fn tag_exists(tag: impl AsRef<[u8]>) -> bool {
    update();
    let name = tag.as_ref().to_ascii_lowercase();
    pdata!("TagLookup.pm/tagExists").contains(&name) || entries(&name).is_some()
}

/// Entries for all names that match a pattern, in the order of the names.
fn matching_entries(pattern: &[u8]) -> Vec<BTreeMap<usize, Ids>> {
    thread_local!(static PATTERN: Variable = const { Variable::new() });
    let re = if is_glob(pattern) {
        None
    } else {
        let re = [b"^", &wildcard_expression(pattern)[..], b"$"].concat();
        match PATTERN.with(|p| p.compile(&re, "")) {
            Ok(re) => Some(re),
            Err(_) => return Vec::new(),
        }
    };
    let matches = |name: &PStr| match &re {
        Some(re) => re.is_match(name),
        None => glob_match(pattern, name),
    };
    let fixed = pdata!("TagLookup.pm/tagLookup").iter().map(|(name, _)| PStr::from_static(name));
    let mut names: BTreeSet<PStr> = fixed.filter(|n| matches(n)).collect();
    CHANGES.with_borrow(|c| names.extend(c.names.keys().filter(|n| matches(n)).cloned()));
    names.iter().filter_map(|n| entries(n)).collect()
}

/// `FindTagInfo($tag)`: definitions of all writable tags with a name. The case isn't
/// significant. The name may contain the wildcards `*` and `?`.
///
/// @perl Image::ExifTool::TagLookup::FindTagInfo
pub fn find_tags(tag: impl AsRef<[u8]>) -> Vec<TagRef> {
    update();
    let name = tag.as_ref().to_ascii_lowercase();
    let found = match entries(&name) {
        Some(e) => vec![e],
        // allow wildcards in tag name
        None if name.iter().any(|b| matches!(b, b'*' | b'?')) => matching_entries(&name),
        None => Vec::new(),
    };
    let mut tags = Vec::new();
    for (number, ids) in found.into_iter().flatten() {
        let Some(table) = table_name(number).and_then(get_tag_table) else { continue };
        if let Some(root) = &ids.root {
            // this is a flattened tag, so now is the time to generate the flattened tags of the
            // top-level structure that contains it
            require("Image::ExifTool::XMP");
            add_flattened_tags(table, Some(root), false, false);
        }
        for id in &ids.ids {
            let mut list = table.info_list(id);
            if list.is_empty() {
                // load the writing code in case it adds tags to the table, and the module with
                // the composite tag
                if let Some(p) = table.write_proc() {
                    load_writer(&p);
                }
                if let Some(m) = pdata!("TagLookup.pm/compositeModules").lookup(&name) {
                    require(m.text());
                }
                list = table.info_list(id);
            }
            if list.len() > 1 {
                // must check tag list in case tags have different names
                list.retain(|t| t.name().eq_ignore_ascii_case(&name));
            }
            tags.append(&mut list);
        }
    }
    tags
}

/// `IsWritable($tag)`: can this tag be written? The group name is ignored. `None` if there is
/// no tag with this name.
///
/// @perl Image::ExifTool::IsWritable
pub fn is_writable(tag: &PStr) -> Option<bool> {
    // (the pattern is greedy, but doesn't match a newline)
    let name = match tag.split(|&b| b == b'\n').next().unwrap_or_default().iter().rposition(|&b| b == b':') {
        Some(i) => tag.slice(i + 1..),
        None => tag.clone(),
    };
    let tags = find_tags(&name);
    if tags.is_empty() {
        return tag_exists(&name).then_some(false);
    }
    for t in &tags {
        if let Some(w) = t.get("Writable").defined() {
            return Some(w.truthy());
        }
        let Some(table) = t.table() else { continue };
        if table.flag("WRITABLE") {
            return Some(true);
        }
        // the writing code may set the Writable flag
        if table.write_proc().is_some_and(|p| load_writer(&p)) && t.flag("Writable") {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ExifTool;
    use crate::perl::Hv;

    /// The tags as "TABLE ID NAME".
    fn found(tag: &str) -> Vec<String> {
        let describe = |t: &TagRef| {
            let table = t.table().map(|t| t.name().to_string()).unwrap_or_default();
            format!("{} {} {}", table.trim_start_matches("Image::ExifTool::"), t.id().to_pstr(), t.name())
        };
        find_tags(tag).iter().map(describe).collect()
    }

    /// The first tag, and the number of tags.
    fn first(tag: &str) -> (String, usize) {
        let all = found(tag);
        (all.first().cloned().unwrap_or_default(), all.len())
    }

    #[test]
    fn find_by_name() {
        let _et = ExifTool::new();
        assert_eq!(found("ExifVersion"), ["Exif::Main 36864 ExifVersion", "XMP::exif ExifVersion ExifVersion"]);
        assert_eq!(first("artist"), ("Exif::Main 315 Artist".into(), 9));
        assert_eq!(first("LENSTYPE"), ("Canon::CameraInfo1000D 226 LensType".into(), 53));
        // composite tags have the name of the module in their ID
        assert_eq!(found("SubSecCreateDate"), ["Composite Exif-SubSecCreateDate SubSecCreateDate"]);
        let images = found("JpgFromRaw");
        assert_eq!(images.len(), 3);
        assert_eq!(images[1], "Composite Exif-JpgFromRaw JpgFromRaw");
        // tags in a list of conditional definitions
        assert_eq!(first("FlashMode"), ("Casio::Main 4 FlashMode".into(), 32));
        assert!(found("NoSuchTag").is_empty());
        assert!(found("IFD0:Artist").is_empty());
        assert!(found("").is_empty());
    }

    #[test]
    fn find_with_wildcards() {
        let _et = ExifTool::new();
        assert_eq!(found("Da?e"), ["Pentax::Main 6 Date", "XMP::dc date Date"]);
        assert_eq!(
            found("*SubjectDistance*"),
            [
                "Exif::Main 37382 SubjectDistance",
                "Kodak::Main 62 SubjectDistance",
                "XMP::exif SubjectDistance SubjectDistance",
                "Exif::Main 41996 SubjectDistanceRange",
                "XMP::exif SubjectDistanceRange SubjectDistanceRange",
            ]
        );
        assert_eq!(first("camera*id"), ("Google::GCreations CameraBurstID CameraBurstID".into(), 5));
    }

    #[test]
    fn find_fields_of_structures() {
        let _et = ExifTool::new();
        assert_eq!(found("RegionAreaX"), ["MWG::Regions RegionsRegionListAreaX RegionAreaX"]);
        assert_eq!(found("ACDSeeRegionAppliedToDimensionsH").len(), 1);
        assert_eq!(first("ContainerDirectoryItemMime").1, 1);
        assert_eq!(is_writable(&"XMP:RegionAreaX".into()), Some(true));
    }

    #[test]
    fn existing_and_writable() {
        let _et = ExifTool::new();
        assert_eq!(is_writable(&"IFD0:Artist".into()), Some(true));
        assert_eq!(is_writable(&"FileType".into()), Some(false));
        assert_eq!(is_writable(&"NoSuchTag".into()), None);
        assert!(tag_exists("artist") && tag_exists("FileType") && !tag_exists("NoSuchTag"));
        // names with wildcards aren't looked up
        assert!(!tag_exists("Arti*"));
    }

    #[test]
    fn user_defined_tags() {
        // (each thread has its own tables)
        let run = || {
            let hash = |items: &[(&'static str, Sv)]| -> Sv {
                Sv::hash(items.iter().map(|(k, v)| (PStr::from(*k), v.clone())).collect::<Hv>())
            };
            let def = |name: &str| {
                hash(&[("Name", name.into()), ("Writable", "int16u".into()), ("WriteGroup", "IFD0".into())])
            };
            let exif = hash(&[
                ("53248", def("NewEXIFTag")),
                ("53249", "PlainTag".into()),
                ("53250", hash(&[("Writable", "string".into())])),
                ("315", def("Artist2")),
            ]);
            let sub = hash(&[("STRUCT_NAME", "S2".into()), ("q", hash(&[]))]);
            let fields = hash(&[
                ("STRUCT_NAME", "S1".into()),
                ("f1", hash(&[])),
                ("a.b", hash(&[("FlatName", "XyZ".into())])),
                ("sub", hash(&[("Struct", sub)])),
            ]);
            let xmp = hash(&[("NewXMPxmpTag", hash(&[])), ("S1", hash(&[("Struct", fields)]))]);
            let user = Hv::from_iter([
                (PStr::from("Image::ExifTool::Exif::Main"), exif),
                ("Image::ExifTool::XMP::xmp".into(), xmp),
            ]);
            globals::with(|g| g.user_defined = Some(Rc::new(RefCell::new(user))));
            let _et = ExifTool::new();
            assert_eq!(found("newexiftag"), ["Exif::Main 53248 NewEXIFTag"]);
            assert_eq!(found("plaintag"), ["Exif::Main 53249 PlainTag"]);
            assert_eq!(is_writable(&"PlainTag".into()), Some(false));
            assert_eq!(found("Tag53250"), ["Exif::Main 53250 Tag53250"]);
            assert_eq!(found("Artist2"), ["Exif::Main 315 Artist2"]);
            // the static lookup still has the ID under the old name
            assert_eq!(first("Artist"), ("Exif::Main 315 Artist2".into(), 9));
            let new = found("new*");
            assert_eq!(new[..2], ["Exif::Main 53248 NewEXIFTag", "Nikon::LensData0800 47 NewLensData"]);
            assert_eq!(new.last().unwrap(), "XMP::xmp NewXMPxmpTag NewXMPxmpTag");
            // fields of structures
            assert_eq!(found("S1SubQ"), ["XMP::xmp S1SubQ S1SubQ"]);
            assert_eq!(
                found("s1*"),
                [
                    "XMP::xmp S1 S1",
                    "XMP::xmp S1F1 S1F1",
                    "XMP::xmp S1Sub S1Sub",
                    "XMP::xmp S1SubQ S1SubQ",
                    "XMP::xmp S1A.b S1XyZ",
                ]
            );
            assert_eq!(is_writable(&"S1XyZ".into()), Some(true));
        };
        std::thread::spawn(run).join().unwrap();
    }
}
