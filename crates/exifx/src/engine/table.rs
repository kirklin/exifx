// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag tables: what Perl code calls `$tagTablePtr`.
//!
//! A [`Table`] is a copyable handle, valid for the life of the thread, just as
//! the package hashes it replaces are never freed. Tag definitions are converted
//! from the static data when they are first used, so loading a table with
//! thousands of tags is cheap.

use super::binary::init_order;
use super::globals;
use super::tag::{code_from_sv, Conv, Groups, GroupsRef, SubDir, TagId, TagInfo, TagRef};
use super::ExifTool;
use crate::data::{Kind, Node};
use crate::pdata;
use crate::perl::eval::{self, package_hash, Vars};
use crate::perl::{symtab, ArrayRef, CodeRef, HashRef, Hv, PStr, Sv, Var};
use indexmap::IndexMap;
use rustc_hash::FxBuildHasher;
use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

type TagMap = IndexMap<TagId, Slot, FxBuildHasher>;

/// A tag table (or the definition of a structure, which has the same form).
pub struct TagTable {
    name: RefCell<PStr>,
    short_name: RefCell<PStr>,
    groups: RefCell<GroupsRef>,
    process_proc: RefCell<Option<CodeRef>>,
    write_proc: RefCell<Option<CodeRef>>,
    check_proc: RefCell<Option<CodeRef>>,
    lang_info: RefCell<Option<CodeRef>>,
    format: RefCell<Option<PStr>>,
    priority: Cell<Option<i64>>,
    first_entry: Cell<Option<i64>>,
    tag_prefix: RefCell<Option<PStr>>,
    vars: RefCell<Option<Sv>>,
    /// All other special keys.
    special: RefCell<Vec<(PStr, Sv)>>,
    tags: RefCell<TagMap>,
    /// Results of [`TagTable::binary_order`] and [`TagTable::text_order`], until a tag is added or
    /// removed.
    binary_order: RefCell<Option<Rc<[TagId]>>>,
    text_order: RefCell<Option<Rc<[TagId]>>>,
    /// Tags belong to this table: `Table`, `TagID`, etc. are set in them.
    /// (Structure fields don't have these.)
    is_struct: bool,
}

/// Entry in a tag table.
#[derive(Clone)]
enum Slot {
    /// Not converted yet.
    Raw(Node),
    One(TagRef),
    /// Conditional list.
    List(Rc<Vec<TagRef>>),
}

/// The definition(s) stored under a tag ID.
#[derive(Clone)]
pub enum Entry {
    One(TagRef),
    /// Conditional list: the first one whose `Condition` is true applies.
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

    /// The definition, unless this is a conditional list (`ref $tagInfo eq 'HASH'`).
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

/// `$specialTags{$key}`: is this key a table attribute rather than a tag ID?
pub fn is_special(key: &[u8]) -> bool {
    key.first().is_some_and(u8::is_ascii_uppercase) && pdata!("Image::ExifTool::specialTags").contains(key)
}

/// Attributes of structures that aren't fields.
fn is_special_struct(key: &[u8]) -> bool {
    key.first().is_some_and(u8::is_ascii_uppercase) && pdata!("Image::ExifTool::XMP::specialStruct").contains(key)
}

impl TagTable {
    fn new(is_struct: bool) -> TagTable {
        TagTable {
            name: RefCell::default(),
            short_name: RefCell::default(),
            groups: RefCell::default(),
            process_proc: RefCell::default(),
            write_proc: RefCell::default(),
            check_proc: RefCell::default(),
            lang_info: RefCell::default(),
            format: RefCell::default(),
            priority: Cell::new(None),
            first_entry: Cell::new(None),
            tag_prefix: RefCell::default(),
            vars: RefCell::default(),
            special: RefCell::default(),
            tags: RefCell::default(),
            binary_order: RefCell::default(),
            text_order: RefCell::default(),
            is_struct,
        }
    }

    /// `$$table{TABLE_NAME}`: "Image::ExifTool::Exif::Main"
    pub fn name(&self) -> PStr {
        self.name.borrow().clone()
    }

    /// `$$table{SHORT_NAME}`: "Exif::Main"
    pub fn short_name(&self) -> PStr {
        self.short_name.borrow().clone()
    }

    /// `$$table{GROUPS}`
    pub fn groups(&self) -> GroupsRef {
        self.groups.borrow().clone()
    }

    /// `$$table{GROUPS}{$family}`
    pub fn group(&self, family: usize) -> PStr {
        self.groups.borrow().name(family)
    }

    pub fn process_proc(&self) -> Option<CodeRef> {
        self.process_proc.borrow().clone()
    }

    pub fn write_proc(&self) -> Option<CodeRef> {
        self.write_proc.borrow().clone()
    }

    pub fn check_proc(&self) -> Option<CodeRef> {
        self.check_proc.borrow().clone()
    }

    pub fn lang_info(&self) -> Option<CodeRef> {
        self.lang_info.borrow().clone()
    }

    /// `$$table{FORMAT}`: default format of the values.
    pub fn format(&self) -> Option<PStr> {
        self.format.borrow().clone()
    }

    pub fn priority(&self) -> Option<i64> {
        self.priority.get()
    }

    pub fn first_entry(&self) -> Option<i64> {
        self.first_entry.get()
    }

    pub fn tag_prefix(&self) -> PStr {
        self.tag_prefix.borrow().clone().unwrap_or_default()
    }

    /// `$$table{VARS}{$key}` (undef if there are no VARS)
    pub fn var(&self, key: &str) -> Sv {
        self.vars.borrow().as_ref().map_or(Sv::Undef, |v| v.get(key))
    }

    /// `$$table{VARS}{$key} = $val`
    pub fn set_var(&self, key: &str, val: impl Into<Sv>) {
        let mut vars = self.vars.borrow_mut();
        let v = vars.get_or_insert_with(|| Sv::hash(Hv::new()));
        if let Sv::Hash(h) = v {
            h.borrow_mut().insert(key.into(), val.into());
        }
    }

    /// Any table attribute by its Perl name (undef if it isn't set).
    pub fn get(&self, key: &str) -> Sv {
        let code = |c: &RefCell<Option<CodeRef>>| c.borrow().clone().map_or(Sv::Undef, Sv::Code);
        match key {
            "TABLE_NAME" => self.name().into(),
            "SHORT_NAME" => self.short_name().into(),
            "GROUPS" => self.groups().to_sv(),
            "PROCESS_PROC" => code(&self.process_proc),
            "WRITE_PROC" => code(&self.write_proc),
            "CHECK_PROC" => code(&self.check_proc),
            "LANG_INFO" => code(&self.lang_info),
            "FORMAT" => self.format().into(),
            "PRIORITY" => self.priority().into(),
            "FIRST_ENTRY" => self.first_entry().into(),
            "TAG_PREFIX" => self.tag_prefix.borrow().clone().into(),
            "VARS" => self.vars.borrow().clone().unwrap_or_default(),
            _ => self
                .special
                .borrow()
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(Sv::Undef, |(_, v)| v.clone()),
        }
    }

    /// Set any table attribute by its Perl name.
    pub fn set(&self, key: &str, v: impl Into<Sv>) {
        let v: Sv = v.into();
        match key {
            "TABLE_NAME" => *self.name.borrow_mut() = v.to_pstr(),
            "SHORT_NAME" => *self.short_name.borrow_mut() = v.to_pstr(),
            "GROUPS" => *self.groups.borrow_mut() = Rc::new(Groups::from_sv(&v)),
            "PROCESS_PROC" => *self.process_proc.borrow_mut() = code_from_sv(&v),
            "WRITE_PROC" => *self.write_proc.borrow_mut() = code_from_sv(&v),
            "CHECK_PROC" => *self.check_proc.borrow_mut() = code_from_sv(&v),
            "LANG_INFO" => *self.lang_info.borrow_mut() = code_from_sv(&v),
            "FORMAT" => *self.format.borrow_mut() = v.defined().map(|v| v.to_pstr()),
            "PRIORITY" => self.priority.set(v.defined().map(|v| v.to_int())),
            "FIRST_ENTRY" => self.first_entry.set(v.defined().map(|v| v.to_int())),
            "TAG_PREFIX" => *self.tag_prefix.borrow_mut() = v.defined().map(|v| v.to_pstr()),
            "VARS" => *self.vars.borrow_mut() = v.defined(),
            _ => {
                let mut s = self.special.borrow_mut();
                match s.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, old)) => *old = v,
                    None => s.push((key.into(), v)),
                }
            }
        }
    }

    /// Names of all table attributes.
    pub fn attributes(&self) -> Vec<PStr> {
        let names = if self.is_struct { &["GROUPS"][..] } else { &["TABLE_NAME", "SHORT_NAME", "GROUPS"] };
        let typed = [
            "PROCESS_PROC", "WRITE_PROC", "CHECK_PROC", "LANG_INFO", "FORMAT", "PRIORITY", "FIRST_ENTRY", "TAG_PREFIX",
            "VARS",
        ];
        let has_groups = (0..3).any(|i| self.groups().get(i).is_some());
        let names = names.iter().copied().filter(|k| *k != "GROUPS" || has_groups);
        let typed = names.chain(typed.into_iter().filter(|k| self.has(k)));
        let special = self.special.borrow();
        typed.map(PStr::from).chain(special.iter().map(|(k, _)| k.clone())).collect()
    }

    /// `defined $$table{$key}` for a table attribute.
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_defined()
    }

    /// `exists $$table{$key}` for a table attribute: `NAMESPACE` may be undefined on purpose.
    pub fn exists(&self, key: &str) -> bool {
        self.special.borrow().iter().any(|(k, _)| *k == key) || self.has(key)
    }

    /// `if ($$table{$key})` for a table attribute.
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).truthy()
    }

    /// A list attribute (DATAMEMBER, IS_OFFSET, IS_SUBDIR) as tag IDs.
    pub fn id_list(&self, key: &str) -> Vec<TagId> {
        self.get(key).as_list().map(|l| l.iter().map(TagId::from).collect()).unwrap_or_default()
    }

    /// `$$table{NAMESPACE}` once the namespace has been registered.
    pub fn namespace(&self) -> Option<PStr> {
        self.get("NAMESPACE").defined().map(|v| v.to_pstr())
    }

    /// `$$table{WRITABLE}`
    pub fn writable(&self) -> Option<PStr> {
        self.get("WRITABLE").defined().map(|v| v.to_pstr())
    }

    /// `$$table{WRITE_GROUP}`
    pub fn write_group(&self) -> Option<PStr> {
        self.get("WRITE_GROUP").defined().map(|v| v.to_pstr())
    }

    /// `$$table{PRINT_CONV}`: conversion for unknown tags.
    pub fn print_conv(&self) -> Option<Conv> {
        Conv::from_sv(&self.get("PRINT_CONV"))
    }

    // ---- tags --------------------------------------------------------------

    /// `defined $$table{$tagID}`
    pub fn contains(&self, id: impl Into<TagId>) -> bool {
        let id = id.into();
        self.tags.borrow().contains_key(&id) || self.attribute(&id).is_some()
    }

    /// Attribute of the table that has the same name as a tag ID.
    pub(crate) fn attribute(&self, id: &TagId) -> Option<Sv> {
        match id {
            TagId::Str(s) if &s[..] == b"NOTES" => self.has_notes().then_some(Sv::Int(1)),
            TagId::Str(s) if is_special(s) => self.get(&s.to_text()).defined(),
            _ => None,
        }
    }

    /// Has the table an attribute with notes? (These aren't part of our data. The answer is right for the
    /// tables that can get tags with any name.)
    fn has_notes(&self) -> bool {
        let name = self.name();
        let mut parts = name.split(|&b| b == b':').filter(|p| !p.is_empty()).skip(2);
        let (Some(module), Some(table)) = (parts.next(), parts.next()) else { return true };
        match (module, table) {
            (b"MIE", _) => matches!(table, b"Audio" | b"Doc" | b"Geo" | b"Lens" | b"Main" | b"MakerNotes" | b"Orient"),
            (b"PDF", _) => matches!(table, b"AF" | b"Encrypt" | b"F" | b"Im" | b"Info" | b"Perms" | b"Root"),
            (b"XMP", b"ACDSeeRegions" | b"ExifTool" | b"Main" | b"XML")
            | (b"Google", b"GAudio" | b"GImage")
            | (b"HTML", b"ncc" | b"prod" | b"vw96")
            | (b"Nikon", b"nine" | b"sdc")
            | (b"Torrent", b"Files" | b"Info" | b"Profiles")
            | (b"ASF", b"ExtendedDescr")
            | (b"Audible", b"tseg")
            | (b"FLIR", b"ParamInfo" | b"TextInfo")
            | (b"GIMP", b"Parasite")
            | (b"PostScript", b"Main")
            | (b"SigmaRaw", b"Properties")
            | (b"TNEF", b"MsgProps") => false,
            _ => true,
        }
    }

    /// `if ($$table{$tagID})`: unlike [`TagTable::contains`], false for a tag which is defined
    /// as 0 or an empty string, and true for the attributes of the table.
    pub fn is_true(&self, id: &TagId) -> bool {
        match self.tags.borrow().get(id) {
            Some(Slot::Raw(n)) => matches!(n.kind(), Kind::Hash | Kind::List) || n.to_sv().truthy(),
            Some(_) => true,
            None => self.attribute(id).is_some_and(|v| v.truthy()),
        }
    }

    /// `TagTableKeys`: IDs of all tags in the table.
    pub fn keys(&self) -> Vec<TagId> {
        self.tags.borrow().keys().cloned().collect()
    }

    /// `sort { $a <=> $b } TagTableKeys($table)`
    pub fn sorted_keys(&self) -> Vec<TagId> {
        let mut k = self.keys();
        k.sort_by(|a, b| a.num().total_cmp(&b.num()));
        k
    }

    /// IDs in the order in which `ProcessBinaryData` reads the values: numerically, with
    /// negative IDs (relative to the end of the data) last.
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

    /// `sort(TagTableKeys($table))`
    pub fn text_order(&self) -> Rc<[TagId]> {
        if let Some(l) = &*self.text_order.borrow() {
            return l.clone();
        }
        let mut l = self.keys();
        l.sort_by_cached_key(TagId::to_pstr);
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

    /// `delete $$table{$tagID}`
    pub fn remove(&self, id: impl Into<TagId>) {
        if self.tags.borrow_mut().shift_remove(&id.into()).is_some() {
            self.forget_order();
        }
    }

    /// `$$table{$tagID} = $tagInfo`
    pub fn insert(&self, id: impl Into<TagId>, tag: TagRef) {
        self.insert_slot(id.into(), Slot::One(tag));
    }

    /// `$$table{$tagID} = [ $tagInfo1, $tagInfo2 ... ]`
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
    pub fn new(name: impl Into<PStr>) -> Table {
        let t = TagTable::new(false);
        *t.name.borrow_mut() = name.into();
        Table::leak(t)
    }

    /// Placeholder passed to functions of type [`ProcessFn`](super::registry::ProcessFn) which
    /// are called without a table, because they process a whole file.
    pub fn none() -> Table {
        globals::with(|g| *g.no_table.get_or_insert_with(|| Table::new("")))
    }

    /// Is this the placeholder for a missing table?
    pub fn is_none(self) -> bool {
        self.name().is_empty()
    }

    /// `$$table{$tagID}`: the definition(s) for a tag ID.
    pub fn entry(self, id: impl Into<TagId>) -> Option<Entry> {
        let id = id.into();
        let slot = self.tags.borrow().get(&id).cloned()?;
        Some(match slot {
            Slot::One(t) => Entry::One(t),
            Slot::List(l) => Entry::List(l),
            Slot::Raw(n) => {
                let e = self.convert(&id, n)?;
                let slot = match &e {
                    Entry::One(t) => Slot::One(t.clone()),
                    Entry::List(l) => Slot::List(l.clone()),
                };
                self.tags.borrow_mut().insert(id, slot);
                e
            }
        })
    }

    /// `$$table{$tagID}` for Perl code, if there are several definitions: the same array each time, because the
    /// code can change it. [`use_changed_lists`] takes over the changes.
    pub fn shared_list(self, id: TagId, tags: &Rc<Vec<TagRef>>) -> Sv {
        let old = |g: &globals::Globals| g.shared_lists.iter().position(|l| l.table == self && l.id == id);
        if let Some(i) = globals::with(|g| old(g)) {
            let known = globals::with(|g| g.shared_lists[i].clone());
            if Rc::ptr_eq(&known.tags, tags) {
                return Sv::Array(known.array);
            }
            globals::with(|g| g.shared_lists.remove(i));
        }
        let array = Rc::new(Var::new(tags.iter().cloned().map(Sv::Tag).collect::<Vec<_>>()));
        let shared = SharedList { table: self, id, array, tags: tags.clone() };
        globals::with(|g| g.shared_lists.push(shared.clone()));
        Sv::Array(shared.array)
    }

    /// `GetTagInfoList`: all definitions for a tag ID (empty if there is none).
    pub fn info_list(self, id: impl Into<TagId>) -> Vec<TagRef> {
        self.entry(id).map_or_else(Vec::new, |e| e.as_slice().to_vec())
    }

    /// The definition for a tag ID, unless it is missing or a conditional list.
    pub fn info(self, id: impl Into<TagId>) -> Option<TagRef> {
        self.entry(id)?.single().cloned()
    }

    /// Does a tag have only a name instead of a definition? (This is known until the tag is used.)
    pub fn is_only_name(self, id: &TagId) -> bool {
        matches!(self.tags.borrow().get(id), Some(Slot::Raw(n)) if !matches!(n.kind(), Kind::Hash | Kind::List))
    }

    fn convert(self, id: &TagId, n: Node) -> Option<Entry> {
        let e = match n.kind() {
            Kind::List => {
                // (only definitions, not names, are expected in a list)
                Entry::List(Rc::new(n.items().map(|x| convert_info(x).into_ref()).collect()))
            }
            Kind::Undef => return None,
            Kind::Hash => Entry::One(convert_info(n).into_ref()),
            // a plain name (but false values are ignored)
            _ if self.is_struct || n.to_sv().truthy() => Entry::One(convert_info(n).into_ref()),
            _ => return None,
        };
        if !self.is_struct {
            self.setup_entry(id, &e);
        }
        Some(e)
    }

    /// `SetupTagTable` for the tags that were added by `INIT_TABLE` or Perl code. (The others are
    /// set up when they are used for the first time.)
    fn setup_added(self) {
        let entry = |(id, slot): (&TagId, &Slot)| match slot {
            Slot::One(t) => Some((id.clone(), Entry::One(t.clone()))),
            Slot::List(l) => Some((id.clone(), Entry::List(l.clone()))),
            _ => None,
        };
        let added: Vec<(TagId, Entry)> = self.tags.borrow().iter().filter_map(entry).collect();
        for (id, entry) in added {
            self.setup_entry(&id, &entry);
        }
    }

    /// The part of `SetupTagTable` that applies to one tag ID.
    fn setup_entry(self, id: &TagId, e: &Entry) {
        let avoid = self.get("AVOID").defined();
        for t in e.iter() {
            t.set_table(self);
            t.set_id(id.clone());
            if t.name().is_empty() || t.name() == "0" {
                t.set_name(make_tag_name(&id.to_pstr()));
            }
            expand_flags(t);
            if let Some(a) = &avoid {
                t.set("Avoid", a.clone());
            }
            calc_bit_shift(t);
        }
        if e.as_slice().len() > 1 {
            for (i, t) in e.iter().enumerate() {
                t.set_index(i as i64);
            }
        }
    }

    /// Table for the structure definition at a place in the static data.
    pub fn struct_from_node(n: Node) -> Table {
        if let Some(t) = globals::with(|g| g.struct_tables.get(&n).copied()) {
            return t;
        }
        let t = Table::leak(TagTable::new(true));
        globals::with(|g| g.struct_tables.insert(n, t));
        t.fill_from_node(n);
        t
    }

    /// A new structure without fields.
    pub fn empty_struct(name: &str) -> Table {
        let t = Table::leak(TagTable::new(true));
        t.set("STRUCT_NAME", name);
        t
    }

    /// Table for a structure defined by a Perl hash. Each hash is converted only once: a structure may
    /// contain itself, and the tags that share a structure also share what is remembered for it.
    pub fn struct_from_sv(v: &Sv) -> Table {
        let Sv::Hash(def) = v else { return Table::leak(TagTable::new(true)) };
        let known = globals::with(|g| g.user_structs.iter().find(|(h, _)| Rc::ptr_eq(h, def)).map(|(_, t)| *t));
        known.unwrap_or_else(|| {
            let t = Table::leak(TagTable::new(true));
            globals::with(|g| g.user_structs.push((def.clone(), t)));
            t.fill_from_sv(v);
            t
        })
    }

    fn is_key_special(self, key: &[u8]) -> bool {
        if self.is_struct { is_special_struct(key) || is_special(key) } else { is_special(key) }
    }

    fn fill_from_node(self, n: Node) {
        for (k, v) in n.iter() {
            if self.is_key_special(k) {
                let key = std::str::from_utf8(k).unwrap_or("");
                if key == "GROUPS" {
                    *self.0.groups.borrow_mut() = shared_groups(v);
                } else {
                    self.set(key, v.to_sv());
                }
            } else {
                self.insert_slot(TagId::new(PStr::from_static(k)), Slot::Raw(v));
            }
        }
    }

    fn fill_from_sv(self, v: &Sv) {
        let Some(h) = v.as_hash() else { return };
        for (k, v) in h.iter() {
            if self.is_key_special(k) {
                self.set(&k.to_text(), v.clone());
                continue;
            }
            let id = TagId::new(k.clone());
            let e = match v {
                Sv::Undef => continue,
                Sv::Array(a) => {
                    Entry::List(Rc::new(a.borrow().iter().map(|x| TagInfo::from_sv(x).into_ref()).collect()))
                }
                // (a definition that is used by reference stays the same one)
                Sv::Tag(t) => Entry::One(t.clone()),
                other => Entry::One(TagInfo::from_sv(other).into_ref()),
            };
            if !self.is_struct {
                self.setup_entry(&id, &e);
            }
            let slot = match e {
                Entry::One(t) => Slot::One(t),
                Entry::List(l) => Slot::List(l),
            };
            self.insert_slot(id, slot);
        }
    }
}

/// An array with the definitions of a tag that Perl code has got from a table.
#[derive(Clone)]
pub struct SharedList {
    table: Table,
    id: TagId,
    array: ArrayRef,
    /// The definitions in the table.
    tags: Rc<Vec<TagRef>>,
}

/// Use the lists of definitions that Perl code has changed:
/// `unshift @{$Image::ExifTool::Exif::Main{0x927c}}, { ... }`.
pub fn use_changed_lists() {
    for i in 0..globals::with(|g| g.shared_lists.len()) {
        let list = globals::with(|g| g.shared_lists[i].clone());
        let is_same = |(v, tag): (&Sv, &TagRef)| matches!(v, Sv::Tag(t) if Rc::ptr_eq(t, tag));
        let items = list.array.borrow().clone();
        if items.len() == list.tags.len() && items.iter().zip(list.tags.iter()).all(is_same) {
            continue;
        }
        let tags: Vec<TagRef> = items.iter().map(TagInfo::ref_from_sv).collect();
        *list.array.borrow_mut() = tags.iter().cloned().map(Sv::Tag).collect();
        let tags = Rc::new(tags);
        list.table.insert_slot(list.id.clone(), Slot::List(tags.clone()));
        list.table.setup_entry(&list.id, &Entry::List(tags.clone()));
        globals::with(|g| g.shared_lists[i].tags = tags);
    }
}

/// `@Image::ExifTool::MakerNotes::Main`: the definitions for all maker notes.
pub fn maker_notes() -> Option<ArrayRef> {
    let table = raw_table("Image::ExifTool::Exif::Main")?;
    let id = TagId::from(0x927c);
    match table.entry(id.clone())? {
        Entry::List(tags) => match table.shared_list(id, &tags) {
            Sv::Array(a) => Some(a),
            _ => None,
        },
        Entry::One(_) => None,
    }
}

fn convert_info(n: Node) -> TagInfo {
    let t = TagInfo::default();
    if n.kind() == Kind::Hash {
        for (k, v) in n.iter() {
            t.set_node(std::str::from_utf8(k).unwrap_or(""), v);
        }
    } else {
        t.set_name(n.to_pstr());
    }
    t
}

/// The `Groups` hash at a place in the static data (shared as it is in Perl).
pub(crate) fn shared_groups(n: Node) -> GroupsRef {
    if let Some(g) = globals::with(|g| g.shared_groups.get(&n).cloned()) {
        return g;
    }
    let g = Groups::default();
    for i in 0..3 {
        if let Some(v) = n.lookup_int(i) {
            g.set(i as usize, v.to_pstr());
        }
    }
    let g = Rc::new(g);
    globals::with(|x| x.shared_groups.insert(n, g.clone()));
    g
}

/// The `SubDirectory` at a place in the static data.
pub(crate) fn shared_sub_dir(n: Node) -> Rc<SubDir> {
    if let Some(s) = globals::with(|g| g.shared_sub_dirs.get(&n).cloned()) {
        return s;
    }
    let mut s = SubDir::default();
    for (k, v) in n.iter() {
        s.set(std::str::from_utf8(k).unwrap_or(""), v.to_sv());
    }
    let s = Rc::new(s);
    globals::with(|g| g.shared_sub_dirs.insert(n, s.clone()));
    s
}

/// `ExpandFlags`: turn the names listed in `Flags` into attributes of the tag.
///
/// @perl Image::ExifTool::ExpandFlags
pub fn expand_flags(tag: &TagInfo) {
    let flags = tag.get("Flags");
    match &flags {
        Sv::Undef => {}
        Sv::Array(a) => {
            for f in a.borrow().iter() {
                tag.set(&f.to_text(), 1);
            }
        }
        Sv::Hash(h) => {
            for (k, v) in h.borrow().iter() {
                tag.set(&k.to_text(), v.clone());
            }
        }
        f if f.truthy() => tag.set(&f.to_text(), 1),
        _ => {}
    }
}

fn calc_bit_shift(tag: &TagInfo) {
    if let Some(mask) = tag.mask() {
        if mask != 0 && tag.bit_shift().is_none() {
            tag.set_bit_shift(i64::from(mask.trailing_zeros()));
        }
    }
}

/// Generate a valid tag name from a tag ID or name.
///
/// @perl Image::ExifTool::MakeTagName
pub fn make_tag_name(name: &[u8]) -> PStr {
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

/// Change lower-case letters that follow something else than a letter to upper case:
/// `$name =~ s/([^A-Za-z])([a-z])/$1\u$2/g`.
pub fn capitalize_words(name: &mut [u8]) {
    for i in 1..name.len() {
        if !name[i - 1].is_ascii_alphabetic() {
            name[i].make_ascii_uppercase();
        }
    }
}

/// Remove the characters that aren't allowed in tag names: `$name =~ tr/-_a-zA-Z0-9//dc`.
pub fn remove_illegal(name: &mut Vec<u8>) {
    name.retain(|&b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
}

/// Make a description from a tag name: "ExifImageWidth" => "Exif Image Width".
///
/// @perl Image::ExifTool::MakeDescription
pub fn make_description(name: &[u8], tag_id: Option<&[u8]>) -> PStr {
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

/// Insert a space after the first character wherever a window of `n` characters
/// matches, continuing after the match (`s/(.)(..)/$1 $2/g`).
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

// ---- modules ----------------------------------------------------------------

/// File name of a module as used in the static data: "Image::ExifTool::Canon" and
/// "Image/ExifTool/Writer.pl" become "Canon.pm" and "Writer.pl".
fn module_file(module: &str) -> String {
    if let Some(f) = module.strip_prefix("Image/ExifTool/") {
        return f.into();
    }
    let m = module.strip_prefix("Image::ExifTool::").unwrap_or(module);
    format!("{}.pm", m.replace("::", "/"))
}

/// `require Image::ExifTool::X`: has no effect if the module is loaded already.
///
/// All code is built in, but loading a module makes its Composite tags available,
/// so ExifTool's output depends on which modules have been used so far.
pub fn require(module: &str) {
    let file = module_file(module);
    if !globals::with(|g| g.loaded.insert(file.clone())) {
        return;
    }
    // (there is no other path since the modules are a part of this program)
    let path = if file.starts_with("Image/") { file.clone() } else { format!("Image/ExifTool/{file}") };
    if let Sv::Hash(inc) = symtab::glob(b"main::INC").hash() {
        inc.borrow_mut().insert(path.as_str().into(), Sv::Str(path.into()));
    }
    if let Some(deps) = pdata!("module/deps").lookup(&file) {
        for d in deps.items() {
            require(d.text());
        }
    }
    if let Some(m) = file.strip_suffix(".pm") {
        let full = format!("Image::ExifTool::{m}");
        if pdata!("@module/composite").items().any(|c| c.text() == full) {
            add_composite_tags(CompositeSource::Module(&full), false);
        }
    }
    super::registry::on_load(&file);
}

/// `eval "require $module"` for a module of the user, which configuration files can refer to by the
/// names of their tables. An error is only a warning.
fn require_other(module: &str) {
    let code = eval::compile(format!("require {module}").as_bytes());
    let run = |code: Rc<eval::Program>| eval::run(&mut ExifTool::without_tables(), &code, &mut Vars::new());
    if let Err(message) = code.and_then(run) {
        crate::perl::warn(message);
    }
}

/// `$INC{"Image/ExifTool/X.pm"}`: has this module been loaded?
pub fn is_loaded(module: &str) -> bool {
    globals::with(|g| g.loaded.contains(&module_file(module)))
}

/// Has the module that defines this subroutine been loaded? A call from an expression fails
/// otherwise. (Expressions in the tables of `Kandao.pm` use functions of `GPS.pm`, but it doesn't
/// load this module.)
pub fn is_sub_loaded(name: &str) -> bool {
    let Some((package, _)) = name.rsplit_once("::") else { return true };
    if !package.starts_with("Image::") {
        return !crate::perl::modules::needs_loading(name);
    }
    let file = module_file(package);
    globals::with(|g| g.loaded.contains(&file)) || !pdata!("module/package").contains(&file)
}

/// `%$name`: is this table defined by a module that has been loaded?
pub fn is_defined(name: &str) -> bool {
    let module = name.rsplit_once("::").map_or("", |(module, _)| module);
    is_loaded(extra_file(name).unwrap_or(module)) && crate::data::Node::root(name).is_some()
}

/// The file with this table, if it isn't in the module of its name.
fn extra_file(name: &str) -> Option<&'static str> {
    ["Image/ExifTool/XMP2.pl", "Image/ExifTool/QuickTimeStream.pl"]
        .into_iter()
        .find(|f| f.rsplit_once('/').is_some_and(|(_, f)| defined_in(name, f)))
}

// ---- finding tables -----------------------------------------------------------

/// A table that hasn't been set up by [`get_tag_table`], by full name.
pub fn raw_table(name: &str) -> Option<Table> {
    if let Some(t) = globals::with(|g| g.raw_tables.get(name.as_bytes()).copied()) {
        return Some(t);
    }
    let t = Table::leak(TagTable::new(false));
    if let Some(n) = Node::root(name).filter(|n| n.kind() == Kind::Hash) {
        t.fill_from_node(n);
    } else {
        // tables may also be defined in configuration files
        let v = package_hash(name)?;
        t.fill_from_sv(&v);
    }
    globals::with(|g| g.raw_tables.insert(name.into(), t));
    Some(t)
}

/// Create an empty table that [`get_tag_table`] finds by its full name
/// (`%$tableName = ( ... )`), replacing any table of that name.
pub fn define_table(name: &str) -> Table {
    let t = Table::leak(TagTable::new(false));
    globals::with(|g| {
        g.raw_tables.insert(name.into(), t);
        g.tables.remove(name.as_bytes());
        g.short_names.clear();
    });
    t
}

/// A table of ExifTool by its name without the "Image::ExifTool::" prefix:
/// `table("Canon::Main")`. Its module is loaded if necessary.
///
/// # Panics
/// If there is no such table. The names in the source are checked by a test.
pub fn table(name: &str) -> Table {
    if let Some(t) = globals::with(|g| g.short_names.get(name.as_bytes()).copied()) {
        return t;
    }
    let t = get_tag_table(format!("Image::ExifTool::{name}")).unwrap_or_else(|| panic!("no tag table {name}"));
    // (GetTagTable has more to do each time for the Composite table)
    if name != "Composite" {
        globals::with(|g| g.short_names.insert(name.into(), t));
    }
    t
}

/// Get a tag table by its full name, loading its module if necessary.
///
/// @perl Image::ExifTool::GetTagTable
pub fn get_tag_table(name: impl AsRef<[u8]>) -> Option<Table> {
    let name = name.as_ref();
    let table = match globals::with(|g| g.tables.get(name).copied()) {
        Some(t) => t,
        None => {
            let text = std::str::from_utf8(name).ok()?;
            load_table(text)?
        }
    };
    // must check each time to add UserDefined Composite tags because the Composite
    // table may be loaded before the UserDefined tags are available
    if name == b"Image::ExifTool::Composite" {
        let defs = globals::with(|g| {
            if g.loaded_user_composite {
                return None;
            }
            g.user_defined.as_ref()?.borrow().get(name)?;
            g.loaded_user_composite = true;
            Some(())
        });
        if let Some(defs) = defs.and_then(|()| user_definitions(name)) {
            add_composite_tags(CompositeSource::User(&Sv::Hash(defs)), true);
        }
    }
    Some(table)
}

/// Table of a sub-directory. If there is no such table because its file isn't loaded, this is an
/// empty one without a name: ExifTool uses the undefined value as a hash, which creates it.
pub fn sub_dir_table(sub: &SubDir) -> Table {
    sub.tag_table.as_ref().and_then(get_tag_table).unwrap_or_else(|| Table::new(""))
}

fn load_table(name: &str) -> Option<Table> {
    if !PStr::from(name).truthy() {
        return None;
    }
    if let Some((module, _)) = name.rsplit_once("::").filter(|(m, _)| *m != "Image::ExifTool") {
        let known = Node::root(name).is_some();
        // (a few tables of JPEG and JFIF are in ExifTool.pm, others in configuration files)
        let loaded = if known { defined_in(name, "ExifTool.pm") } else { package_hash(name).is_some() };
        if !loaded {
            // load the module for this table
            if module.starts_with("Image::ExifTool") {
                if !is_loaded(module) {
                    eval::next_eval(); // (ExifTool evaluates "require $module")
                }
                require(module);
            } else {
                require_other(module);
            }
            // load additional modules if required
            if module == "Image::ExifTool::XMP" && (!known || defined_in(name, "XMP2.pl")) {
                require("Image/ExifTool/XMP2.pl");
            } else if name == "Image::ExifTool::QuickTime::Stream" {
                require("Image/ExifTool/QuickTimeStream.pl");
            }
        }
    }
    // (tables in QuickTimeStream.pl don't exist until something else needs this file)
    let exists = extra_file(name).is_none_or(is_loaded);
    let Some(t) = raw_table(name).filter(|_| exists) else {
        crate::perl::warn(format!("Can't find table {name}\n"));
        return None;
    };
    if let Sv::Code(c) = t.get("INIT_TABLE") {
        super::registry::call_init_table(&c, t);
    }
    t.setup_added();
    *t.0.name.borrow_mut() = name.into();
    *t.0.short_name.borrow_mut() = name.strip_prefix("Image::ExifTool::").unwrap_or(name).into();
    // set default group 0 and 1 from module name unless already specified
    let g = t.groups();
    let module = module_group(name);
    for i in 0..2 {
        if g.name(i).is_empty() {
            g.set(i, module);
        }
    }
    if g.name(2).is_empty() {
        g.set(2, "Other");
    }
    if g.name(0) == "XMP" || t.flag("NAMESPACE") {
        // initialize some XMP table defaults
        require("Image::ExifTool::XMP");
        crate::formats::xmp::register_namespace(t);
        let default = |slot: &RefCell<Option<CodeRef>>, f: &str| {
            if slot.borrow().is_none() {
                *slot.borrow_mut() = Some(super::registry::find_code(f));
            }
        };
        default(&t.0.write_proc, "Image::ExifTool::XMP::WriteXMP");
        default(&t.0.check_proc, "Image::ExifTool::XMP::CheckXMP");
        default(&t.0.lang_info, "Image::ExifTool::XMP::GetLangInfo");
    }
    // generate a tag prefix for unknown tags if necessary
    if t.0.tag_prefix.borrow().is_none() {
        *t.0.tag_prefix.borrow_mut() = Some(default_prefix(name).into());
    }
    // (SetupTagTable is done for each tag as it is used)
    add_user_tags(t, name);
    globals::with(|g| {
        g.table_order.push(name.into());
        g.tables.insert(name.into(), t);
    });
    Some(t)
}

/// Has `GetTagTable` set up a table?
pub fn is_set_up(name: &str) -> bool {
    globals::with(|g| g.tables.contains_key(name.as_bytes()))
}

/// Add any user-defined tags to a table (except Composite tags, which are handled specially).
fn add_user_tags(table: Table, name: &str) {
    if name == "Image::ExifTool::Composite" {
        return;
    }
    let Some(defs) = user_definitions(name.as_bytes()) else { return };
    for (id, def) in defs.borrow().iter() {
        if let Sv::Tag(tag) = def {
            table.remove(id);
            add_shared_tag(table, id, tag.clone(), true);
        }
    }
}

/// Add the user-defined tags to the tables that were loaded before the configuration file. (Perl
/// loads this file first, but the main table for EXIF is needed to make an ExifTool object.)
pub fn update_loaded_tables() {
    let tables: Vec<(PStr, Table)> = globals::with(|g| g.tables.iter().map(|(name, t)| (name.clone(), *t)).collect());
    for (name, table) in tables {
        add_user_tags(table, &name.to_text());
    }
}

/// Definitions of tags for a table in the configuration file (`$UserDefined{$tableName}`). They
/// are converted to tag definitions, which are shared by everything that uses them.
pub fn user_definitions(name: &[u8]) -> Option<HashRef> {
    let user = globals::with(|g| g.user_defined.clone())?;
    let Some(Sv::Hash(defs)) = user.borrow().get(name).cloned() else { return None };
    make_definitions(&mut defs.borrow_mut());
    Some(defs)
}

/// Convert the hashes and names of tags in Perl code to tag definitions.
pub(super) fn make_definitions(defs: &mut Hv) {
    for (_, def) in defs.iter_mut().filter(|(id, _)| !is_special(id)) {
        let tag = match def {
            Sv::Tag(_) => continue,
            Sv::Hash(_) => TagInfo::from_sv(def),
            // (a conditional list isn't a hash, so Perl uses it as a name)
            _ => TagInfo::named(def.to_pstr()),
        };
        *def = Sv::Tag(tag.into_ref());
    }
}

/// Is a table defined in this file? This is known for the files in `module/tables`: `.pl` files,
/// and ExifTool.pm for the tables of other modules.
fn defined_in(name: &str, file: &str) -> bool {
    pdata!("module/tables").lookup(file).is_some_and(|l| l.items().any(|n| n.text() == name))
}

/// The part of a table name after the main module: "Canon::Main" for
/// "Image::ExifTool::Canon::Main" (`/Image::.*?::(.*)/`).
fn after_module(name: &str) -> Option<&str> {
    let (_, rest) = name.split_once("Image::")?;
    rest.split_once("::").map(|(_, r)| r)
}

/// Default group name for a table: "Canon" for "Image::ExifTool::Canon::Main".
fn module_group(name: &str) -> &str {
    after_module(name).map_or(name, |r| r.split(':').next().unwrap_or(r))
}

/// Default prefix for the names of unknown tags: "Canon" for "Image::ExifTool::Canon::Main",
/// "Canon_ShotInfo" for "Image::ExifTool::Canon::ShotInfo".
fn default_prefix(name: &str) -> String {
    match after_module(name) {
        Some(r) => r.rfind("::Main").map_or(r, |i| &r[..i]).replace("::", "_"),
        None => name.to_string(),
    }
}

/// Add a tag to a table. An existing definition for the ID is not replaced.
/// `no_prefix` prevents adding the table's prefix to a name made from the ID.
///
/// @perl Image::ExifTool::AddTagToTable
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
    if tag.has("Flags") {
        expand_flags(&tag);
    }
    tag.set_got_groups(1);
    tag.set_table(table);
    tag.set_id(id.clone());
    if tag.hidden().is_none() {
        tag.set_hidden(1);
    }
    let avoid = table.get("AVOID");
    if avoid.is_defined() && tag.avoid_opt().is_none() {
        tag.set("Avoid", avoid);
    }
    let given = tag.name_opt();
    let src = given.clone().unwrap_or_else(|| id.to_pstr());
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
    if !table.contains(&id) && !is_special(&id.to_pstr()) {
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

/// `GetLangInfo($tagInfo, $langCode)`: definition of a tag for another language, which is
/// added to the table if it doesn't exist. `LangCode` is set in it, and `SrcTagInfo`
/// refers to the original. (Used by MIE, XMP, PNG and QuickTime.)
///
/// @perl Image::ExifTool::GetLangInfo
pub fn get_lang_info(tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    init_order();
    let table = tag.table()?;
    let id: PStr = [&tag.id().to_pstr()[..], b"-", lang].concat().into();
    if let Some(t) = table.info(&id) {
        return Some(t);
    }
    // (this subroutine is in Writer.pl, which adds user-defined tags to the lookup when it is loaded)
    super::lookup::update();
    // make a new entry for this locale
    let t = TagInfo::clone(tag);
    let name = tag.name();
    t.set_name([&name[..], b"-", lang].concat());
    t.set_description([&make_description(&name, None)[..], b" (", lang, b")"].concat());
    t.set_lang_code(lang);
    t.set("SrcTagInfo", tag); // save reference to original definition
    Some(add_tag_to_table(table, id, t, false))
}

/// `Purge`: forget temporary tags, and set the flag for keeping track of them.
///
/// @perl Image::ExifTool::Purge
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

/// `AddTagsToLookup(\%tagHash, $table)`: make the tags of a table available for writing. The
/// tags are found in `table`, maybe with another ID (`NewTagID`).
///
/// @perl Image::ExifTool::AddTagsToLookup
pub fn add_tags_to_lookup(tags: &str, table: &str) {
    let entry = (PStr::from(tags), PStr::from(table));
    globals::with(|g| {
        if !g.plugin_tags.contains(&entry) {
            g.plugin_tags.push(entry);
        }
    });
}

// ---- Composite tags -----------------------------------------------------------

pub enum CompositeSource<'a> {
    /// The `Composite` table of a module, by module name.
    Module(&'a str),
    /// Definitions from a configuration file.
    User(&'a Sv),
}

/// Let [`raw_table`] read the composite tags of a configuration file again if their variable has other tags now.
fn forget_replaced_tags(name: &str) {
    if Node::root(name).is_some() {
        return;
    }
    let Some(Sv::Hash(tags)) = package_hash(name) else { return };
    let new: Vec<Sv> = tags.borrow().values().filter(|v| v.is_ref()).cloned().collect();
    let addresses = |tags: &[Sv]| tags.iter().map(Sv::addr).collect::<Vec<_>>();
    let now = addresses(&new);
    globals::with(|g| {
        // (the old tags still exist, so a new one can't have the address of an old one)
        if g.user_composites.insert(name.into(), new).is_some_and(|old| addresses(&old) != now) {
            g.raw_tables.remove(name.as_bytes());
        }
    });
}

/// Add Composite tags to the main Composite table.
///
/// @perl Image::ExifTool::AddCompositeTags
pub fn add_composite_tags(add: CompositeSource<'_>, override_: bool) {
    let (table, module, prefix) = match add {
        CompositeSource::Module(m) => {
            let name = format!("{m}::Composite");
            forget_replaced_tags(&name);
            let Some(t) = raw_table(&name) else { return };
            (t, Some(m), format!("{}-", m.rsplit("::").next().unwrap_or(m)))
        }
        CompositeSource::User(v) => {
            let t = Table::leak(TagTable::new(false));
            t.fill_from_sv(v);
            (t, None, "UserDefined-".to_string())
        }
    };
    let Some(comp) = get_tag_table("Image::ExifTool::Composite") else { return };
    // make sure default groups are defined in families 0 and 1
    let defaults = table.groups();
    defaults.fill_from(&Groups::new(Some("Composite".into()), Some("Composite".into()), Some("Other".into())));

    let mut ids: Vec<TagId> = table.keys();
    ids.sort_by_key(TagId::to_pstr);
    for id in ids {
        let Some(tag) = table.info(&id) else { continue };
        let mut new: PStr = [prefix.as_bytes(), &id.to_pstr()].concat().into();
        if let Some(m) = module {
            if tag.is_writable() {
                tag.set("Module", m);
            }
        }
        if override_ && !tag.has("Override") {
            tag.set("Override", 1);
        }
        tag.set_is_composite(1);
        // handle Composite tags with the same name
        let same = globals::with(|g| g.composite_id.get(&id).cloned()).unwrap_or_default();
        if let Some(first) = same.first() {
            // determine if we want to override this tag
            // (=0 keep both, >0 override, <0 keep existing)
            let over = tag.int("Override") - comp.info(first).map_or(0, |t| t.int("Override"));
            if over < 0 {
                continue;
            }
            if over > 0 {
                // remove existing tags with this ID
                for t in &same {
                    comp.remove(t);
                }
                globals::with(|g| g.composite_id.remove(&id));
            }
        }
        // make sure new tag ID is unique by adding index if necessary
        // (could only happen for UserDefined tags now that module name is added to tag ID)
        let mut n = 0;
        while comp.contains(&new) {
            n += 1;
            if n > 1 {
                let cut = new.iter().rposition(|&b| b == b'-').unwrap_or(new.len());
                new = new.slice(..cut);
            }
            new = format!("{new}-{n}").into();
        }
        // use new ID and save it so we can use it in TagLookup
        if id.to_pstr() != new {
            tag.set("NewTagID", &new);
        }
        // add new ID to lookup of Composite tag IDs (most recent one first)
        globals::with(|g| g.composite_id.entry(id.clone()).or_default().insert(0, TagId::from(&new)));

        // give an index to scalar Require/Desire/Inhibit entries
        let mut used: Vec<usize> = [tag.require(), tag.desire(), tag.inhibit()]
            .iter()
            .flatten()
            .flat_map(|l| l.iter().map(|x| x.0).filter(|&i| i != usize::MAX).collect::<Vec<_>>())
            .collect();
        for key in ["Require", "Desire", "Inhibit"] {
            let l = match key {
                "Require" => tag.require(),
                "Desire" => tag.desire(),
                _ => tag.inhibit(),
            };
            let Some(l) = l else { continue };
            if let [(usize::MAX, name)] = &l[..] {
                let next = (0..).find(|i| !used.contains(i)).unwrap_or(0);
                used.push(next);
                let mut h = Hv::new();
                h.insert(next.to_string().into(), Sv::Str(name.clone()));
                tag.set(key, Sv::hash(h));
            }
        }
        // add this Composite tag to our main Composite table
        tag.set_table(comp);
        tag.set_id(&new);
        comp.insert(&new, tag.clone());
        // set all default groups in tag
        match tag.groups() {
            Some(g) => g.fill_from(&defaults),
            None => tag.set_groups(Rc::new(defaults.copy())),
        }
        tag.set_got_groups(1);
    }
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
        assert_eq!(de.id().to_pstr(), "Title-de_DE");
        assert_eq!(de.lang_code().unwrap(), "de_DE");
        assert!(t.lang_code().is_none());
        assert!(crate::engine::tag::same_tag(&de, &get_lang_info(&t, b"de_DE").unwrap()));
    }

    #[test]
    fn table_defaults() {
        assert_eq!(module_group("Image::ExifTool::Canon::Main"), "Canon");
        assert_eq!(module_group("Image::ExifTool::Extra"), "Extra");
        let t = get_tag_table("Image::ExifTool::Canon::CameraSettings").unwrap();
        assert_eq!(t.group(0), "MakerNotes");
        assert_eq!(t.group(1), "Canon");
        assert_eq!(t.tag_prefix(), "Canon_CameraSettings");
        assert_eq!(t.info(1).unwrap().name(), "MacroMode");
        assert_eq!(get_tag_table("Image::ExifTool::Canon::Main").unwrap().tag_prefix(), "Canon");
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
                    // (the full name is used for sub-directories: SubDir::table)
                    table(name.strip_prefix("Image::ExifTool::").filter(|_| before == ':').unwrap_or(name));
                }
            }
        }
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }

    #[test]
    fn composite_tags_come_with_their_module() {
        let comp = get_tag_table("Image::ExifTool::Composite").unwrap();
        require("Image::ExifTool::Exif");
        assert!(comp.contains("Exif-ImageSize"));
        assert!(!comp.contains("Canon-DriveMode"));
        require("Image::ExifTool::Canon");
        let t = comp.info("Canon-DriveMode").unwrap();
        assert_eq!(t.groups().unwrap().name(0), "Composite");
        assert_eq!(t.require().unwrap()[0].0, 0);
    }
}
