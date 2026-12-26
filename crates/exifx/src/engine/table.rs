// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag tables while the program runs.
//!
//! A [`Table`] is a copyable handle, valid for the life of the thread. It is made from the constant [`TableDef`] when it is
//! needed. The definitions of its tags are made when they are first used, so loading a table with thousands of tags is
//! cheap.

use super::{globals, ExifTool};
use super::binary::init_order;
use super::modules::{self, require};
use super::tag::{Groups, GroupsRef, TagId, TagInfo, TagRef};
use crate::sys::system::is_like_exiftool;
use crate::tables::index;
use crate::tables::def::{CheckFn, ConvFn, Data, Def, Id, LangFn, Namespace, ProcessFn, SubDir, TableDef, Tag, WriteFn};
use crate::value::{Str, Value};
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

type TagMap = IndexMap<TagId, Slot, FxBuildHasher>;

/// A tag table, or the definition of a structure, which has the same form.
pub struct TagTable {
    /// The constant definition. (A table that is made while the program runs has one of its own.)
    def: &'static TableDef,
    groups: GroupsRef,
    write: Cell<Option<WriteFn>>,
    check: Cell<Option<CheckFn>>,
    lang_info: Cell<Option<LangFn>>,
    tag_prefix: Str,
    /// Attributes that have changed.
    vars: RefCell<Vec<(&'static str, Value)>>,
    tags: RefCell<TagMap>,
    /// Results of [`TagTable::binary_order`] and [`TagTable::text_order`], until a tag is added or removed.
    binary_order: RefCell<Option<Rc<[TagId]>>>,
    /// Do sub-directories without a name have the names of their tags? (This is so after a directory was written.)
    pub(crate) names_dirs: Cell<bool>,
    text_order: RefCell<Option<Rc<[TagId]>>>,
    /// The fields of a structure don't know their table.
    is_struct: bool,
}

/// Entry in a tag table.
#[derive(Clone)]
enum Slot {
    /// Not used yet.
    Static(&'static Tag),
    One(TagRef),
    /// The first one whose condition is true applies.
    List(Rc<Vec<TagRef>>),
}

/// The definitions of a tag.
#[derive(Clone)]
pub enum Entry {
    One(TagRef),
    /// The first one whose condition is true applies.
    List(Rc<Vec<TagRef>>),
}

impl Entry {
    pub fn as_slice(&self) -> &[TagRef] {
        match self {
            Entry::One(t) => std::slice::from_ref(t),
            Entry::List(l) => l,
        }
    }

    pub fn iter(&self) -> std::slice::Iter<'_, TagRef> {
        self.as_slice().iter()
    }

    /// The definition, unless this is a list.
    pub fn single(&self) -> Option<&TagRef> {
        match self {
            Entry::One(t) => Some(t),
            Entry::List(_) => None,
        }
    }
}

/// Handle to a tag table.
#[derive(Clone, Copy)]
pub struct Table(&'static TagTable);

impl PartialEq for Table {
    fn eq(&self, other: &Table) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}
impl Eq for Table {}

impl std::hash::Hash for Table {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.addr().hash(h);
    }
}

impl Deref for Table {
    type Target = TagTable;
    fn deref(&self) -> &TagTable {
        self.0
    }
}

impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Table({})", self.name())
    }
}

/// Names that ExifTool uses for the attributes of tables, so there can't be tags with these IDs.
const SPECIAL: [&str; 28] = [
    "AVOID", "CHECK_PROC", "DATAMEMBER", "EXTRACT_UNKNOWN", "FIRST_ENTRY", "FORMAT", "GROUPS", "INIT_TABLE",
    "IS_OFFSET", "IS_SUBDIR", "LANG_INFO", "NAMESPACE", "NOTES", "PERMANENT", "PREFERRED", "PRINT_CONV", "PRIORITY",
    "PROCESS_PROC", "SET_GROUP1", "SHORT_NAME", "SRC_TABLE", "TABLE_DESC", "TABLE_NAME", "TAG_PREFIX", "VARS",
    "WRITABLE", "WRITE_GROUP", "WRITE_PROC",
];

/// Is this the name of an attribute of tables?
pub fn is_special(id: &[u8]) -> bool {
    id.first().is_some_and(u8::is_ascii_uppercase) && SPECIAL.iter().any(|s| s.as_bytes() == id)
}

fn text(s: &'static str) -> Option<Str> {
    (!s.is_empty()).then(|| Str::from_static(s.as_bytes()))
}

impl TagTable {
    fn new(def: &'static TableDef, groups: Groups, tag_prefix: Str, is_struct: bool) -> TagTable {
        let mut tags = TagMap::with_capacity_and_hasher(def.tags.len(), FxBuildHasher);
        tags.extend(def.tags.iter().map(|t| (TagId::from(t.id), Slot::Static(t))));
        TagTable {
            def,
            groups: Rc::new(groups),
            write: Cell::new(def.write),
            check: Cell::new(def.check),
            lang_info: Cell::new(def.lang_info),
            tag_prefix,
            vars: RefCell::default(),
            tags: RefCell::new(tags),
            binary_order: RefCell::default(),
            names_dirs: Cell::default(),
            text_order: RefCell::default(),
            is_struct,
        }
    }

    /// The constant definition.
    pub fn def(&self) -> &'static TableDef {
        self.def
    }

    /// The name of the table: "Exif::Main"
    pub fn name(&self) -> &'static str {
        self.def.name
    }

    /// The default groups of the tags.
    pub fn groups(&self) -> GroupsRef {
        self.groups.clone()
    }

    /// The default group in a family.
    pub fn group(&self, family: usize) -> Str {
        self.groups.name(family)
    }

    pub fn process(&self) -> Option<ProcessFn> {
        self.def.process
    }

    /// Does the table describe binary data with values at fixed positions?
    pub fn is_binary(&self) -> bool {
        self.process().is_some_and(|f| std::ptr::fn_addr_eq(f, ExifTool::process_binary_data as ProcessFn))
    }

    pub fn write(&self) -> Option<WriteFn> {
        self.write.get()
    }

    pub fn check(&self) -> Option<CheckFn> {
        self.check.get()
    }

    pub fn lang_info(&self) -> Option<LangFn> {
        self.lang_info.get()
    }

    /// Default format of the values.
    pub fn format(&self) -> Option<Str> {
        text(self.def.format)
    }

    pub fn priority(&self) -> Option<i64> {
        self.def.priority
    }

    pub fn first_entry(&self) -> Option<i64> {
        self.def.first_entry
    }

    pub fn tag_prefix(&self) -> Str {
        self.tag_prefix.clone()
    }

    /// The prefix of the XMP namespace. It is undefined if the names of the tags contain one.
    pub fn namespace(&self) -> Option<Str> {
        match self.def.namespace {
            Namespace::Prefix(prefix) | Namespace::New(prefix, _) => text(prefix),
            Namespace::None | Namespace::Undefined => None,
        }
    }

    /// The format in which tags without a format of their own are written.
    pub fn writable(&self) -> Option<Str> {
        text(self.def.writable)
    }

    pub fn is_writable(&self) -> bool {
        !matches!(self.def.writable, "" | "0")
    }

    pub fn write_group(&self) -> Option<Str> {
        text(self.def.write_group)
    }

    /// The conversion for unknown tags.
    pub fn print_conv(&self) -> Option<ConvFn> {
        self.def.print_conv
    }

    /// One of the attributes that only a few tables have.
    pub fn more(&self, name: &str) -> Option<Data> {
        self.def.more(name)
    }

    /// A special attribute. It may have been changed with [`TagTable::set_var`].
    pub fn var(&self, name: &str) -> Value {
        if let Some((_, v)) = self.vars.borrow().iter().find(|v| v.0 == name) {
            return v.clone();
        }
        self.more("VARS").and_then(|vars| vars.look_up(name)).map_or(Value::Undef, Data::to_value)
    }

    pub fn set_var(&self, name: &'static str, v: impl Into<Value>) {
        let mut vars = self.vars.borrow_mut();
        vars.retain(|v| v.0 != name);
        vars.push((name, v.into()));
    }

    // ---- tags --------------------------------------------------------------

    /// Is there a tag with this ID? (This is also true for the names of the attributes that the table has.)
    pub fn contains(&self, id: impl Into<TagId>) -> bool {
        let id = id.into();
        self.tags.borrow().contains_key(&id) || self.has_attribute(&id)
    }

    /// Has the table an attribute with this name? ExifTool keeps them together with the tags. So it finds them if a file
    /// has a tag with such a name.
    pub fn has_attribute(&self, id: &TagId) -> bool {
        let TagId::Str(name) = id else { return false };
        if !is_special(name) {
            return false;
        }
        let def = self.def;
        match &name[..] {
            b"NOTES" => self.has_notes(),
            b"TABLE_NAME" | b"SHORT_NAME" | b"GROUPS" | b"TAG_PREFIX" => !self.is_struct,
            b"PROCESS_PROC" => def.process.is_some(),
            b"WRITE_PROC" => self.write().is_some(),
            b"CHECK_PROC" => self.check().is_some(),
            b"LANG_INFO" => self.lang_info().is_some(),
            b"FORMAT" => !def.format.is_empty(),
            b"WRITABLE" => !def.writable.is_empty(),
            b"WRITE_GROUP" => !def.write_group.is_empty(),
            b"FIRST_ENTRY" => def.first_entry.is_some(),
            b"PRIORITY" => def.priority.is_some(),
            b"PRINT_CONV" => def.print_conv.is_some(),
            b"DATAMEMBER" => !def.data_members.is_empty(),
            b"IS_OFFSET" => !def.is_offset.is_empty(),
            b"IS_SUBDIR" => !def.is_sub_dir.is_empty(),
            b"NAMESPACE" => !matches!(def.namespace, Namespace::None),
            _ => std::str::from_utf8(name).is_ok_and(|name| self.more(name).is_some()),
        }
    }

    /// Has the table notes in ExifTool? (They aren't part of our data. The answer is right for the tables that can get tags
    /// with any name.)
    fn has_notes(&self) -> bool {
        let Some((module, table)) = self.name().split_once("::") else { return true };
        match (module, table) {
            ("MIE", _) => matches!(table, "Audio" | "Doc" | "Geo" | "Lens" | "Main" | "MakerNotes" | "Orient"),
            ("PDF", _) => matches!(table, "AF" | "Encrypt" | "F" | "Im" | "Info" | "Perms" | "Root"),
            ("XMP", "ACDSeeRegions" | "ExifTool" | "Main" | "XML")
            | ("Google", "GAudio" | "GImage")
            | ("HTML", "ncc" | "prod" | "vw96")
            | ("Nikon", "nine" | "sdc")
            | ("Torrent", "Files" | "Info" | "Profiles")
            | ("ASF", "ExtendedDescr")
            | ("Audible", "tseg")
            | ("FLIR", "ParamInfo" | "TextInfo")
            | ("GIMP", "Parasite")
            | ("PostScript", "Main")
            | ("SigmaRaw", "Properties")
            | ("TNEF", "MsgProps") => false,
            _ => true,
        }
    }

    /// IDs of all tags in the table: first the numbers and then the texts, and after them those that were added.
    pub fn keys(&self) -> Vec<TagId> {
        self.tags.borrow().keys().cloned().collect()
    }

    /// The IDs in the order of their numbers.
    pub fn sorted_keys(&self) -> Vec<TagId> {
        let mut k = self.keys();
        k.sort_by(|a, b| a.num().total_cmp(&b.num()));
        k
    }

    /// The IDs in the order in which binary data is read: those relative to the end of the data (which are negative) come
    /// last.
    pub fn binary_order(&self) -> Rc<[TagId]> {
        if let Some(l) = &*self.binary_order.borrow() {
            return l.clone();
        }
        let mut l: Vec<(f64, TagId)> = self
            .keys()
            .into_iter()
            .map(|k| (if k.num() < 0.0 { k.num() + 1e9 } else { k.num() }, k))
            .collect();
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        let l: Rc<[TagId]> = l.into_iter().map(|x| x.1).collect();
        *self.binary_order.borrow_mut() = Some(l.clone());
        l
    }

    /// The IDs in the order of their texts.
    pub fn text_order(&self) -> Rc<[TagId]> {
        if let Some(l) = &*self.text_order.borrow() {
            return l.clone();
        }
        let mut l = self.keys();
        l.sort_by_cached_key(TagId::to_str);
        let l: Rc<[TagId]> = l.into();
        *self.text_order.borrow_mut() = Some(l.clone());
        l
    }

    /// The tags have changed.
    fn forget_order(&self) {
        *self.binary_order.borrow_mut() = None;
        *self.text_order.borrow_mut() = None;
    }

    pub fn is_empty(&self) -> bool {
        self.tags.borrow().is_empty()
    }

    pub fn remove(&self, id: impl Into<TagId>) {
        if self.tags.borrow_mut().shift_remove(&id.into()).is_some() {
            self.forget_order();
        }
    }

    /// Add a tag, or replace its definition.
    pub fn insert(&self, id: impl Into<TagId>, tag: TagRef) {
        self.insert_slot(id.into(), Slot::One(tag));
    }

    /// The same with several definitions.
    pub fn insert_list(&self, id: impl Into<TagId>, tags: Vec<TagRef>) {
        self.insert_slot(id.into(), Slot::List(Rc::new(tags)));
    }

    fn insert_slot(&self, id: TagId, slot: Slot) {
        if self.tags.borrow_mut().insert(id, slot).is_none() {
            self.forget_order();
        }
    }
}

impl Table {
    pub fn addr(self) -> usize {
        self.0 as *const TagTable as usize
    }

    fn leak(t: TagTable) -> Table {
        Table(Box::leak(Box::new(t)))
    }

    /// Create an empty table that isn't one of ExifTool's.
    pub fn new(name: &str) -> Table {
        let def = TableDef::new(String::from(name).leak());
        Table::leak(TagTable::new(Box::leak(Box::new(def)), Groups::default(), Str::EMPTY, false))
    }

    /// Placeholder passed to functions that are called without a table because they process a whole file.
    pub fn none() -> Table {
        if let Some(t) = globals::with(|g| g.no_table) {
            return t;
        }
        let t = Table::new("");
        globals::with(|g| g.no_table = Some(t));
        t
    }

    /// Is this the placeholder for a missing table?
    pub fn is_none(self) -> bool {
        self.name().is_empty()
    }

    /// The table with the fields of a structure.
    pub fn of_struct(def: &'static TableDef) -> Table {
        let key = def as *const TableDef as usize;
        if let Some(t) = globals::with(|g| g.struct_tables.get(&key).copied()) {
            return t;
        }
        let [g0, g1, g2] = def.groups.map(text);
        let t = Table::leak(TagTable::new(def, Groups::new(g0, g1, g2), Str::EMPTY, true));
        globals::with(|g| g.struct_tables.insert(key, t));
        t
    }

    /// A new structure without fields.
    pub fn empty_struct(name: &'static str) -> Table {
        let def = Box::leak(Box::new(TableDef::new(name)));
        Table::of_struct(def)
    }

    /// The definitions of a tag.
    pub fn entry(self, id: impl Into<TagId>) -> Option<Entry> {
        let id = id.into();
        let slot = self.tags.borrow().get(&id).cloned()?;
        Some(match slot {
            Slot::One(t) => Entry::One(t),
            Slot::List(l) => Entry::List(l),
            Slot::Static(tag) => {
                let e = match &tag.def {
                    Def::One(info) => Entry::One(TagInfo::of(info).into_ref()),
                    Def::Choice(list) => Entry::List(Rc::new(list.iter().map(|i| TagInfo::of(i).into_ref()).collect())),
                };
                if !self.is_struct {
                    self.set_up(&id, &e);
                }
                let slot = match &e {
                    Entry::One(t) => Slot::One(t.clone()),
                    Entry::List(l) => Slot::List(l.clone()),
                };
                self.tags.borrow_mut().insert(id, slot);
                e
            }
        })
    }

    /// All definitions of a tag (none if it doesn't exist).
    pub fn info_list(self, id: impl Into<TagId>) -> Vec<TagRef> {
        self.entry(id).map_or_else(Vec::new, |e| e.as_slice().to_vec())
    }

    /// The definition of a tag, unless it doesn't exist or has several.
    pub fn info(self, id: impl Into<TagId>) -> Option<TagRef> {
        self.entry(id)?.single().cloned()
    }

    /// Complete the definitions of a tag.
    fn set_up(self, id: &TagId, e: &Entry) {
        let avoid = self.more("AVOID").map(|v| v.to_value().to_int());
        for t in e.iter() {
            t.set_table(self);
            t.set_id(id.clone());
            if t.name_opt().is_none() {
                t.set_name(make_tag_name(&id.to_str()));
            }
            // (the maker notes in a DNG file are in the group of the table)
            if self.group(0) == "MakerNotes" && t.is_maker_note() {
                t.remove_groups();
            }
            if let Some(avoid) = avoid {
                t.set_avoid(avoid);
            }
            if let Some(mask) = t.mask().filter(|m| *m != 0 && t.bit_shift().is_none()) {
                t.set_bit_shift(i64::from(mask.trailing_zeros()));
            }
        }
        if e.as_slice().len() > 1 {
            for (i, t) in e.iter().enumerate() {
                t.set_index(i as i64);
            }
        }
    }
}

/// Generate a valid tag name from a tag ID or name.
pub fn make_tag_name(name: &[u8]) -> Str {
    let mut n = name.to_vec();
    remove_illegal(&mut n);
    if let Some(c) = n.first_mut() {
        c.make_ascii_uppercase();
    }
    if n.len() < 2 || matches!(n[0], b'-' | b'0'..=b'9') {
        n.splice(0..0, *b"Tag");
    }
    n.into()
}

/// Change lower-case letters that follow something else than a letter to upper case.
pub fn capitalize_words(name: &mut [u8]) {
    for i in 1..name.len() {
        if !name[i - 1].is_ascii_alphabetic() {
            name[i].make_ascii_uppercase();
        }
    }
}

/// Remove the characters that aren't allowed in tag names.
pub fn remove_illegal(name: &mut Vec<u8>) {
    name.retain(|&b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
}

/// Make a description from a tag name: "ExifImageWidth" => "Exif Image Width".
pub fn make_description(name: &[u8], tag_id: Option<&[u8]>) -> Str {
    let mut d: Vec<u8> = name.iter().map(|&b| if b == b'_' { b' ' } else { b }).collect();
    if let Some(c) = d.first_mut() {
        c.make_ascii_uppercase();
    }
    // take a hex tag ID off the end to avoid inserting spaces in the number
    let mut id: Option<Vec<u8>> = tag_id.map(<[u8]>::to_vec);
    if id.is_none() {
        if let Some(p) = d.iter().rposition(|&b| b == b' ') {
            let w = &d[p + 1..];
            let hex = w.len() > 2 && w[0] == b'0' && w[1] | 32 == b'x' && w[2..].iter().all(u8::is_ascii_hexdigit);
            if hex {
                id = Some(w.to_vec());
                d.truncate(p);
            }
        }
    }
    // space between lower/UPPER case and lower/number combinations
    let d = insert_spaces(&d, 2, |w| w[0].is_ascii_lowercase() && (w[1].is_ascii_uppercase() || w[1].is_ascii_digit()));
    // space between acronyms and words
    let d = insert_spaces(&d, 3, |w| {
        w[0].is_ascii_uppercase() && w[1].is_ascii_uppercase() && w[2].is_ascii_lowercase()
    });
    // space after numbers (if more than one character follows the number)
    let mut d = insert_spaces(&d, 3, |w| {
        w[0].is_ascii_digit() && w[1].is_ascii_uppercase() && !matches!(w[2], b' ' | 9..=13)
    });
    if let Some(id) = id {
        d.push(b' ');
        d.extend_from_slice(&id);
    }
    d.into()
}

/// Insert a space after the first character wherever a window of `n` characters matches, continuing after the match.
fn insert_spaces(s: &[u8], n: usize, m: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 8);
    let mut i = 0;
    while i < s.len() {
        if i + n <= s.len() && m(&s[i..i + n]) {
            out.push(s[i]);
            out.push(b' ');
            out.extend_from_slice(&s[i + 1..i + n]);
            i += n;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

// ---- finding tables -----------------------------------------------------------

/// A table of ExifTool by its name: `table("Canon::Main")`. Its module is loaded if necessary.
///
/// # Panics
/// If there is no such table. The names in the source are checked by a test.
pub fn table(name: &str) -> Table {
    get_tag_table(name).unwrap_or_else(|| panic!("no tag table {name}"))
}

/// The table for a constant definition, unless ExifTool doesn't find it because its file isn't loaded.
pub fn table_of(def: &'static TableDef) -> Option<Table> {
    let key = def as *const TableDef as usize;
    match globals::with(|g| g.tables.get(&key).copied()) {
        Some(t) => Some(t),
        None => load_table(def),
    }
}

/// Get a table by its name. If there is none, a warning is given.
pub fn get_tag_table(name: impl AsRef<[u8]>) -> Option<Table> {
    let name = std::str::from_utf8(name.as_ref()).ok()?;
    if let Some(t) = globals::with(|g| g.named.get(name).copied()) {
        return Some(t);
    }
    if name.is_empty() || name == "0" {
        return None;
    }
    let Some(def) = index::find(name) else {
        // (ExifTool looks for it in these modules)
        if let Some((module, _)) = name.split_once("::") {
            require(module);
            if module == "XMP" {
                require("XMP2");
            }
        }
        return not_found(name);
    };
    let table = table_of(def)?;
    globals::with(|g| g.named.insert(def.name, table));
    Some(table)
}

fn not_found(name: &str) -> Option<Table> {
    crate::warnings::warn(format!("Can't find table Image::ExifTool::{name}\n"));
    None
}

impl SubDir {
    /// The table of a sub-directory, unless it isn't given or its file isn't loaded.
    pub fn table(&self) -> Option<Table> {
        self.table.and_then(table_of)
    }

    /// The same, but if there is no table, this is an empty one without a name.
    pub fn table_or_empty(&self) -> Table {
        self.table().unwrap_or_else(|| Table::new(""))
    }
}

/// A table that was created by [`define_table`] before.
pub fn defined_table(name: &str) -> Option<Table> {
    globals::with(|g| g.named.get(name).copied())
}

/// Create a table while the program runs. It can be found by its name.
pub fn define_table(def: TableDef) -> Table {
    let def: &'static TableDef = Box::leak(Box::new(def));
    let t = Table::leak(new_table(def));
    globals::with(|g| {
        g.tables.insert(def as *const TableDef as usize, t);
        g.named.insert(def.name, t);
        g.table_order.push(t);
    });
    t
}

/// The table with all defaults that depend on its name.
fn new_table(def: &'static TableDef) -> TagTable {
    let [g0, g1, g2] = def.groups.map(text);
    // (the default for the groups 0 and 1 is the name of the module)
    let module = || Some(Str::from_static(def.name.split("::").next().unwrap_or_default().as_bytes()));
    let groups = Groups::new(g0.or_else(module), g1.or_else(module), g2.or_else(|| Some("Other".into())));
    let prefix = def.tag_prefix.map_or_else(|| default_prefix(def.name).into(), |p| Str::from_static(p.as_bytes()));
    TagTable::new(def, groups, prefix, false)
}

fn load_table(def: &'static TableDef) -> Option<Table> {
    let name = def.name;
    if let Some((module, _)) = name.split_once("::").filter(|_| !modules::TABLES_OF_EXIFTOOL.contains(&name)) {
        require(module);
        // some tables are in other files
        if modules::TABLES_OF_XMP2.contains(&name) {
            require("XMP2");
        } else if name == "QuickTime::Stream" {
            require("QuickTimeStream");
        } else if modules::TABLES_OF_QUICKTIME_STREAM.contains(&name) && !modules::is_loaded("QuickTimeStream") {
            // (these don't exist until something else needs this file)
            return not_found(name);
        }
    }
    let t = Table::leak(new_table(def));
    if name == "Extra" && is_like_exiftool() {
        t.remove("ExifXVersion");
    }
    if t.group(0) == "XMP" || t.namespace().is_some() {
        // initialize some XMP table defaults
        require("XMP");
        crate::formats::xmp::register_namespace(t);
        t.write.set(def.write.or(Some(crate::write::xmp::write_xmp)));
        t.check.set(def.check.or(Some(crate::write::xmp::check_xmp_value)));
        t.lang_info.set(def.lang_info.or(Some(crate::formats::xmp::get_lang_info)));
    }
    globals::with(|g| {
        g.table_order.push(t);
        g.tables.insert(def as *const TableDef as usize, t);
    });
    Some(t)
}

/// Default prefix for the names of unknown tags: "Canon" for "Canon::Main", and "Canon_ShotInfo" for "Canon::ShotInfo".
fn default_prefix(name: &str) -> String {
    name.rfind("::Main").map_or(name, |i| &name[..i]).replace("::", "_")
}

// ---- adding tags --------------------------------------------------------------

/// Add a tag to a table. An existing definition for the ID is not replaced. `no_prefix` prevents adding the table's prefix
/// to a name made from the ID.
pub fn add_tag_to_table(table: Table, id: impl Into<TagId>, info: TagInfo, no_prefix: bool) -> TagRef {
    add_shared_tag(table, id, info.into_ref(), no_prefix)
}

/// Same as [`add_tag_to_table`] for a definition that is also used elsewhere.
pub fn add_shared_tag(table: Table, id: impl Into<TagId>, tag: TagRef, no_prefix: bool) -> TagRef {
    let id = id.into();
    match tag.groups() {
        Some(g) => g.fill_from(&table.groups()),
        None => tag.set_groups(Rc::new(table.groups().copy())),
    }
    tag.set_got_groups(1);
    tag.set_table(table);
    tag.set_id(id.clone());
    if tag.hidden().is_none() {
        tag.set_hidden(1);
    }
    if let Some(avoid) = table.more("AVOID").filter(|_| tag.avoid_opt().is_none()) {
        tag.set("Avoid", avoid.to_value());
    }
    let given = tag.name_opt();
    let src = given.clone().unwrap_or_else(|| id.to_str());
    let mut name = src.to_vec();
    remove_illegal(&mut name);
    if let Some(c) = name.first_mut() {
        c.make_ascii_uppercase();
    }
    let prefix = table.tag_prefix();
    if given.is_none() && !no_prefix && !prefix.is_empty() {
        // make description to prevent tag ID from getting mangled
        tag.set_description(make_description(&prefix, Some(&name)));
        name = [&prefix[..], b"_", &name].concat();
    }
    // tag names must be at least 2 characters long and prefer them to start with a letter
    if name.len() < 2 || !name[0].is_ascii_alphabetic() {
        name.splice(0..0, *b"Tag");
    }
    tag.set_name(name);
    let unknown = tag.unknown() != 0;
    if !table.contains(&id) && !is_special(&id.to_str()) {
        table.insert(id, tag.clone());
        if unknown && !tag.is_sub_dir() {
            globals::with(|g| {
                if g.purge_flag != 0 {
                    g.purge_tags.push(tag.clone());
                }
            });
        }
    }
    if unknown {
        tag.set_added_unknown(1);
    }
    tag
}

/// The definition of a tag for another language, which is added to the table if it doesn't exist. (Used by MIE, XMP, PNG
/// and QuickTime.)
pub fn get_lang_info(tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    init_order();
    let table = tag.table()?;
    let id: Str = [&tag.id().to_str()[..], b"-", lang].concat().into();
    if let Some(t) = table.info(&id) {
        return Some(t);
    }
    // make a new entry for this locale
    let t = TagInfo::clone(tag);
    let name = tag.name();
    t.set_name([&name[..], b"-", lang].concat());
    t.set_description([&make_description(&name, None)[..], b" (", lang, b")"].concat());
    t.set_lang_code(lang);
    t.set_source(tag);
    Some(add_tag_to_table(table, id, t, false))
}

/// Forget temporary tags, and set the flag for keeping track of them.
pub fn purge(flag: i64) {
    let tags = globals::with(|g| {
        g.purge_flag = flag;
        let n = g.purge_tags.len();
        if n > 0 && n.to_string().len() as i64 >= flag { std::mem::take(&mut g.purge_tags) } else { Vec::new() }
    });
    for t in tags {
        if !t.has("IsProtobuf") {
            if let Some(table) = t.table() {
                table.remove(t.id());
            }
        }
    }
}

// ---- Composite tags -----------------------------------------------------------

/// Add the composite tags of a module to the table of all composite tags.
pub fn add_composite_tags(module: &str) {
    let Some(def) = index::find(&format!("{module}::Composite")) else { return };
    let table = table("Composite");
    // make sure default groups are defined in families 0 and 1
    let [g0, g1, g2] = def.groups.map(text);
    let default = |g: Option<Str>, name: &str| g.or_else(|| Some(name.into()));
    let defaults = Groups::new(default(g0, "Composite"), default(g1, "Composite"), default(g2, "Other"));

    let mut tags: Vec<(TagId, &'static Tag)> = def.tags.iter().map(|t| (TagId::from(t.id), t)).collect();
    tags.sort_by_key(|(id, _)| id.to_str());
    for (id, tag) in tags {
        let Def::One(info) = &tag.def else { continue };
        let tag = TagInfo::of(info).into_ref();
        let new = composite_id(module, &id);
        if tag.name_opt().is_none() {
            tag.set_name(make_tag_name(&id.to_str()));
        }
        tag.set_is_composite(1);
        // handle Composite tags with the same name
        let same = globals::with(|g| g.composite_id.get(&id).cloned()).unwrap_or_default();
        if let Some(first) = same.first() {
            // determine if we want to override this tag
            // (=0 keep both, >0 override, <0 keep existing)
            let over = tag.int("Override") - table.info(first).map_or(0, |t| t.int("Override"));
            if over < 0 {
                continue;
            }
            if over > 0 {
                // remove existing tags with this ID
                for t in &same {
                    table.remove(t);
                }
                globals::with(|g| g.composite_id.remove(&id));
            }
        }
        // add new ID to lookup of Composite tag IDs (most recent one first)
        globals::with(|g| g.composite_id.entry(id.clone()).or_default().insert(0, new.clone()));
        // add this Composite tag to our main Composite table
        tag.set_table(table);
        tag.set_id(&new);
        table.insert(&new, tag.clone());
        // set all default groups in tag
        match tag.groups() {
            Some(g) => g.fill_from(&defaults),
            None => tag.set_groups(Rc::new(defaults.copy())),
        }
        tag.set_got_groups(1);
    }
}

/// The ID of a composite tag in the table of all composite tags.
pub fn composite_id(module: &str, id: &TagId) -> TagId {
    TagId::new([module.as_bytes(), b"-", &id.to_str()].concat().into())
}

/// Is this one of the IDs in a list?
pub fn has_id(ids: &[Id], id: &TagId) -> bool {
    ids.iter().any(|i| TagId::from(*i) == *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_descriptions() {
        assert_eq!(make_tag_name(b"some (tag)"), "Sometag");
        assert_eq!(make_tag_name(b"1st"), "Tag1st");
        for (n, d) in [
            ("ExifImageWidth", "Exif Image Width"),
            ("Canon_0x1234", "Canon 0x1234"),
            ("GPSLatitude", "GPS Latitude"),
            ("CFAPattern2", "CFA Pattern 2"),
            ("ISO2", "ISO2"),
            ("Flash2Foo", "Flash 2 Foo"),
        ] {
            assert_eq!(make_description(n.as_bytes(), None), d);
        }
        assert_eq!(make_description(b"Canon", Some(b"0x0001")), "Canon 0x0001");
    }

    #[test]
    fn languages() {
        let t = table("MIE::Doc").info("Title").unwrap();
        let de = get_lang_info(&t, b"de_DE").unwrap();
        assert_eq!(de.name(), "Title-de_DE");
        assert_eq!(de.description().unwrap(), "Title (de_DE)");
        assert_eq!(de.id().to_str(), "Title-de_DE");
        assert_eq!(de.lang_code().unwrap(), "de_DE");
        assert!(t.lang_code().is_none());
        assert!(crate::engine::tag::same_tag(&de, &get_lang_info(&t, b"de_DE").unwrap()));
    }

    #[test]
    fn table_defaults() {
        assert_eq!(default_prefix("Canon::Main"), "Canon");
        assert_eq!(default_prefix("Extra"), "Extra");
        let t = table("Canon::CameraSettings");
        assert_eq!(t.group(0), "MakerNotes");
        assert_eq!(t.group(1), "Canon");
        assert_eq!(t.tag_prefix(), "Canon_CameraSettings");
        assert_eq!(t.info(1).unwrap().name(), "MacroMode");
        assert_eq!(table("Canon::Main").tag_prefix(), "Canon");
    }

    /// All tables that are named in the source exist.
    #[test]
    fn named_tables() {
        fn scan(dir: &std::path::Path) {
            for f in std::fs::read_dir(dir).unwrap() {
                let f = f.unwrap().path();
                if f.is_dir() {
                    scan(&f);
                    continue;
                }
                if f.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&f).unwrap();
                for (i, _) in text.match_indices("table(\"") {
                    let before = text[..i].chars().next_back().unwrap_or(' ');
                    let name = text[i + 7..].split('"').next().unwrap();
                    if before.is_alphanumeric() || before == '_' || !text[i + 7 + name.len()..].starts_with("\")") {
                        continue;
                    }
                    table(name);
                }
            }
        }
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }

    #[test]
    fn composite_tags_come_with_their_module() {
        let comp = get_tag_table("Composite").unwrap();
        require("Exif");
        assert!(comp.contains("Exif-ImageSize"));
        assert!(!comp.contains("Canon-DriveMode"));
        require("Canon");
        let t = comp.info("Canon-DriveMode").unwrap();
        assert_eq!(t.groups().unwrap().name(0), "Composite");
        assert_eq!(t.require().unwrap()[0].0, 0);
    }
}
