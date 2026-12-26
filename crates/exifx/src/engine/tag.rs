// SPDX-License-Identifier: GPL-3.0-or-later
//! The definitions of tags while the program runs.
//!
//! The tag tables in [`crate::tables`] are constant, but ExifTool changes definitions while it reads a file: it fills in
//! groups, adds tags that aren't in the tables, and adjusts conversions for odd files. Tags are identified by the address
//! of their definition. So a definition is a shared [`TagRef`] whose attributes can be changed.
//!
//! The attributes that are used often have functions of their own (`tag.name()`, `tag.unknown()`, `tag.print_conv()`).
//! Those with simple values can also be reached by their name with [`TagInfo::get`] and [`TagInfo::set`].

use super::table::Table;
use crate::sys::system::is_like_exiftool;
use crate::tables::Cx;
use crate::tables::def::{Attr, CondFn, Conv, ConvFn, CountFn, Data, Id, Info, SubDir};
use crate::value::{Str, Value};
use std::fmt;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Shared definition of a tag. Compare with [`Rc::ptr_eq`] or [`same_tag`].
pub type TagRef = Rc<TagInfo>;

/// Is this the same definition?
pub fn same_tag(a: &TagRef, b: &TagRef) -> bool {
    Rc::ptr_eq(a, b)
}

// ---- tag ID ----------------------------------------------------------------

/// The key of a tag in its table. Nearly all of them are numbers. A text that looks like a number is the same as the
/// number.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TagId {
    Int(i64),
    Str(Str),
}

impl TagId {
    /// The ID for a text: "12" is the same tag as 12, "012" isn't.
    pub fn new(key: Str) -> TagId {
        match canonical_int(&key) {
            Some(i) => TagId::Int(i),
            None => TagId::Str(key),
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            TagId::Int(i) => Some(*i),
            TagId::Str(_) => None,
        }
    }

    pub fn is_int(&self) -> bool {
        matches!(self, TagId::Int(_))
    }

    /// Does this consist of digits? Definitions are generated only for such IDs if they are unknown.
    pub fn is_digits(&self) -> bool {
        match self {
            TagId::Int(i) => *i >= 0,
            TagId::Str(s) => !s.is_empty() && s.iter().all(u8::is_ascii_digit),
        }
    }

    /// The hexadecimal number with at least 4 digits: "0x010f"
    pub fn to_hex(&self) -> String {
        format!("0x{:04x}", crate::value::num::to_uv(&self.to_value()))
    }

    pub fn to_str(&self) -> Str {
        match self {
            TagId::Int(i) => Str::from(i.to_string()),
            TagId::Str(s) => s.clone(),
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            TagId::Int(i) => Value::Int(*i),
            TagId::Str(s) => Value::Str(s.clone()),
        }
    }

    /// The number, for tables sorted by it (IDs may be like "586.1").
    pub fn num(&self) -> f64 {
        match self {
            TagId::Int(i) => *i as f64,
            TagId::Str(s) => crate::value::num::parse_num(s).to_num(),
        }
    }
}

/// The number if a text is written exactly like one.
fn canonical_int(s: &[u8]) -> Option<i64> {
    let digits = s.strip_prefix(b"-").unwrap_or(s);
    if digits.is_empty() || digits.len() > 19 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if digits[0] == b'0' && s.len() > 1 {
        return None;
    }
    std::str::from_utf8(s).ok()?.parse().ok()
}

impl fmt::Display for TagId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TagId::Int(i) => write!(f, "{i}"),
            TagId::Str(s) => write!(f, "{s}"),
        }
    }
}

impl fmt::Debug for TagId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TagId::Int(i) => write!(f, "{i}"),
            TagId::Str(s) => write!(f, "{s:?}"),
        }
    }
}

macro_rules! tag_id_int {
    ($($t:ty),*) => { $(impl From<$t> for TagId { fn from(v: $t) -> TagId { TagId::Int(v.into()) } })* };
}
tag_id_int!(i8, i16, i32, i64, u8, u16, u32);

impl From<u64> for TagId {
    fn from(v: u64) -> TagId {
        i64::try_from(v).map_or_else(|_| TagId::Str(v.to_string().into()), TagId::Int)
    }
}
impl From<usize> for TagId {
    fn from(v: usize) -> TagId {
        TagId::from(v as u64)
    }
}

impl From<Str> for TagId {
    fn from(s: Str) -> TagId {
        TagId::new(s)
    }
}
impl From<&Str> for TagId {
    fn from(s: &Str) -> TagId {
        TagId::new(s.clone())
    }
}
impl From<&str> for TagId {
    fn from(s: &str) -> TagId {
        TagId::new(s.into())
    }
}
impl From<String> for TagId {
    fn from(s: String) -> TagId {
        TagId::new(s.into())
    }
}
impl From<&[u8]> for TagId {
    fn from(s: &[u8]) -> TagId {
        TagId::new(s.into())
    }
}
impl From<&Value> for TagId {
    fn from(v: &Value) -> TagId {
        match v {
            Value::Int(i) => TagId::Int(*i),
            other => TagId::new(other.to_str()),
        }
    }
}
impl From<Value> for TagId {
    fn from(v: Value) -> TagId {
        TagId::from(&v)
    }
}
impl From<Id> for TagId {
    fn from(id: Id) -> TagId {
        match id {
            Id::Int(n) => TagId::Int(n),
            Id::Text(text) => TagId::Str(Str::from_static(text)),
        }
    }
}
impl From<&TagId> for TagId {
    fn from(v: &TagId) -> TagId {
        v.clone()
    }
}

// ---- groups ----------------------------------------------------------------

/// Names of the groups in the families 0, 1 and 2. Missing names are those of the table, and are filled in when the tag
/// is used.
#[derive(Default)]
pub struct Groups([RefCell<Option<Str>>; 3]);

pub type GroupsRef = Rc<Groups>;

/// Name of the groups of what comes from this program and not from the file: versions, warnings, places and so on. The
/// tables have the name that these groups have in ExifTool, which is "ExifTool".
pub fn own_group() -> &'static str {
    if is_like_exiftool() { "ExifTool" } else { "ExifX" }
}

/// The name of a group that the user has given, to compare it with the groups of tags. "ExifTool" is another name for
/// [`own_group`], which is in lower case here.
pub fn known_group(name: &[u8]) -> &[u8] {
    if name.eq_ignore_ascii_case(b"ExifTool") && !is_like_exiftool() { b"exifx" } else { name }
}

impl Groups {
    pub fn new(g0: Option<Str>, g1: Option<Str>, g2: Option<Str>) -> Groups {
        Groups([RefCell::new(g0), RefCell::new(g1), RefCell::new(g2)])
    }

    /// Name for a family (0-2), or `None` if not set.
    pub fn get(&self, family: usize) -> Option<Str> {
        self.0.get(family)?.borrow().clone()
    }

    /// Name for a family, or the empty string.
    pub fn name(&self, family: usize) -> Str {
        self.get(family).unwrap_or_default()
    }

    pub fn set(&self, family: usize, name: impl Into<Str>) {
        if let Some(g) = self.0.get(family) {
            *g.borrow_mut() = Some(name.into());
        }
    }

    /// Independent copy.
    pub fn copy(&self) -> Groups {
        Groups::new(self.get(0), self.get(1), self.get(2))
    }

    /// Fill in names that are missing or empty.
    pub fn fill_from(&self, defaults: &Groups) {
        for i in 0..3 {
            if self.get(i).is_none_or(|g| g.is_empty()) {
                *self.0[i].borrow_mut() = defaults.get(i);
            }
        }
    }
}

/// Build the groups of a tag: `groups!(2 => "Time")`.
#[macro_export]
macro_rules! groups {
    ($($f:literal => $n:expr),* $(,)?) => {{
        let g = $crate::engine::tag::Groups::default();
        $( g.set($f, $n); )*
        ::std::rc::Rc::new(g)
    }};
}

// ---- tag definition ---------------------------------------------------------

/// Whether the definition is used, if there are several for a tag.
#[derive(Clone, Copy)]
pub enum Condition {
    Any(CondFn),
    /// This depends on the data of the value, its format or the number of items.
    Data(CondFn),
    /// The data of the value must start with these bytes.
    Start(&'static [u8]),
}

/// Tags from which a composite tag is calculated: position in the lists of values, and name.
pub type Sources = &'static [(usize, &'static str)];

/// Marks an integer attribute that isn't defined.
const NONE: i64 = i64::MIN;

macro_rules! tag_info {
    (
        str { $( $sk:literal $sf:ident $ss:ident; )* }
        int { $( $ik:literal $if_:ident $is:ident; )* }
        conv { $( $(#[$doc:meta])* $cf:ident $cs:ident; )* }
    ) => {
        /// The definition of a tag. See the module documentation.
        #[derive(Clone)]
        pub struct TagInfo {
            $( $sf: RefCell<Option<Str>>, )*
            $( $if_: Cell<i64>, )*
            /// (`Conv::None` stands for one that is undefined on purpose.)
            $( $cf: Cell<Option<Conv>>, )*
            /// The constant definition, if there is one. Everything that is used rarely is only there.
            def: Cell<Option<&'static Info>>,
            /// The constant definition of the field, if this is one of a structure whose tag has a definition of its own.
            field: Cell<Option<&'static Info>>,
            id: RefCell<Option<TagId>>,
            table: Cell<Option<Table>>,
            groups: RefCell<Option<GroupsRef>>,
            condition: Cell<Option<Condition>>,
            sub_dir: RefCell<Option<Rc<SubDir>>>,
            struct_: Cell<Option<Table>>,
            /// The definition from which one for another language was made.
            source: RefCell<Option<TagRef>>,
            /// The structure that contains this field.
            parent: RefCell<Option<TagRef>>,
            extra: RefCell<Vec<(Str, Value)>>,
        }

        impl Default for TagInfo {
            fn default() -> TagInfo {
                TagInfo {
                    $( $sf: RefCell::new(None), )*
                    $( $if_: Cell::new(NONE), )*
                    $( $cf: Cell::new(None), )*
                    def: Cell::new(None),
                    field: Cell::new(None),
                    id: RefCell::new(None),
                    table: Cell::new(None),
                    groups: RefCell::new(None),
                    condition: Cell::new(None),
                    sub_dir: RefCell::new(None),
                    struct_: Cell::new(None),
                    source: RefCell::new(None),
                    parent: RefCell::new(None),
                    extra: RefCell::new(Vec::new()),
                }
            }
        }

        impl TagInfo {
            $(
                pub fn $sf(&self) -> Option<Str> { self.$sf.borrow().clone() }
                pub fn $ss(&self, v: impl Into<Str>) { *self.$sf.borrow_mut() = Some(v.into()); }
            )*
            $(
                /// `None` if undefined.
                pub fn $if_(&self) -> Option<i64> {
                    let v = self.$if_.get();
                    (v != NONE).then_some(v)
                }
                pub fn $is(&self, v: i64) { self.$if_.set(v); }
            )*
            $(
                $(#[$doc])*
                pub fn $cf(&self) -> Option<Conv> { self.$cf.get().filter(|c| !matches!(c, Conv::None)) }
                pub fn $cs(&self, v: Option<Conv>) { self.$cf.set(v); }
            )*

            /// An attribute with a simple value (undefined if it doesn't exist).
            pub fn get(&self, key: &str) -> Value {
                match key {
                    $( $sk => self.$sf().into(), )*
                    $( $ik => self.$if_().into(), )*
                    "TagID" => self.id.borrow().as_ref().map_or(Value::Undef, TagId::to_value),
                    _ => self.extra_get(key),
                }
            }

            /// Set an attribute with a simple value. An undefined value removes it.
            pub fn set(&self, key: &str, v: impl Into<Value>) {
                let v: Value = v.into();
                match key {
                    $( $sk => *self.$sf.borrow_mut() = v.defined().map(|v| v.to_str()), )*
                    $( $ik => self.$if_.set(if v.is_undef() { NONE } else { v.to_int() }), )*
                    "TagID" => *self.id.borrow_mut() = v.defined().map(TagId::from),
                    _ => self.extra_set(key, v),
                }
            }

            /// Take everything that isn't defined from the definition of a field, except the path of the property. The
            /// groups become independent.
            pub fn fill_from(&self, field: &TagInfo) {
                $( if self.$sf.borrow().is_none() { *self.$sf.borrow_mut() = field.$sf.borrow().clone(); } )*
                $( if self.$if_.get() == NONE { self.$if_.set(field.$if_.get()); } )*
                $( if self.$cf.get().is_none() { self.$cf.set(field.$cf.get()); } )*
                if self.groups.borrow().is_none() {
                    *self.groups.borrow_mut() = field.groups().map(|g| Rc::new(g.copy()));
                }
                if self.condition.get().is_none() {
                    self.condition.set(field.condition.get());
                }
                if self.sub_dir.borrow().is_none() {
                    *self.sub_dir.borrow_mut() = field.sub_dir.borrow().clone();
                }
                if self.struct_.get().is_none() {
                    self.struct_.set(field.struct_.get());
                }
                self.field.set(field.def.get());
                for (key, v) in &*field.extra.borrow() {
                    if *key != "PropertyPath" && self.extra_get(&key.to_text()).is_undef() {
                        self.extra.borrow_mut().push((key.clone(), v.clone()));
                    }
                }
            }

            /// Set an attribute from the constant tables.
            fn set_constant(&self, key: &'static str, v: Data) {
                match (key, v) {
                    $( ($sk, Data::Str(s)) => *self.$sf.borrow_mut() = Some(Str::from_static(s.as_bytes())), )*
                    $( ($ik, Data::Int(n)) => self.$if_.set(n), )*
                    _ => self.set(key, v.to_value()),
                }
            }
        }
    };
}

tag_info! {
    str {
        "Name" name_opt set_name;
        "Description" description set_description;
        "Format" format set_format;
        "Writable" writable set_writable;
        "WriteGroup" write_group set_write_group;
        "List" list set_list;
        "DataTag" data_tag set_data_tag;
        "LangCode" lang_code set_lang_code;
    }
    int {
        "Unknown" unknown_opt set_unknown;
        "Hidden" hidden set_hidden;
        "Binary" binary_opt set_binary;
        "Avoid" avoid_opt set_avoid;
        "Priority" priority set_priority;
        "Protected" protected_opt set_protected;
        "Permanent" permanent set_permanent;
        "Preferred" preferred set_preferred;
        "PrintHex" print_hex set_print_hex;
        "Mask" mask set_mask;
        "BitShift" bit_shift set_bit_shift;
        "Count" count set_count;
        "Flat" flat set_flat;
        "Index" index set_index;
        "MakerNotes" maker_notes set_maker_notes;
        "Signed" signed set_signed;
        "OffsetPair" offset_pair set_offset_pair;
        "IsComposite" is_composite_opt set_is_composite;
        "GotGroups" got_groups_opt set_got_groups;
        "AddedUnknown" added_unknown_opt set_added_unknown;
    }
    conv {
        raw_conv set_raw_conv;
        value_conv set_value_conv;
        print_conv set_print_conv;
        raw_conv_inv set_raw_conv_inv;
        value_conv_inv set_value_conv_inv;
        print_conv_inv set_print_conv_inv;
    }
}

/// Functions for the attributes that are only in the constant definition.
macro_rules! constant {
    ($( $(#[$doc:meta])* $name:ident $attr:ident $type:ty; )*) => {
        impl TagInfo {
            $(
                $(#[$doc])*
                pub fn $name(&self) -> Option<$type> {
                    self.constant().find_map(|a| match a {
                        Attr::$attr(v) => Some(*v),
                        _ => None,
                    })
                }
            )*
        }
    };
}

constant! {
    /// Is done before the value is read from binary data.
    hook Hook fn(&mut Cx<'_>);
    /// The value is an offset if this is true.
    is_offset_if IsOffsetIf ConvFn;
    /// Checks the value for the option `Validate`.
    validate Validate ConvFn;
    /// Checks a new value.
    write_check WriteCheck ConvFn;
    /// Checks whether the tag can be deleted.
    del_check DelCheck ConvFn;
    /// Other tags that are written together with this one.
    write_also WriteAlso &'static [(&'static str, ConvFn)];
    write_condition WriteCondition CondFn;
    write_hook WriteHook ConvFn;
    wrong_base WrongBase ConvFn;
    change_base ChangeBase fn(i64, i64) -> i64;
    /// Tags that a composite tag needs.
    require Require Sources;
    /// Tags that a composite tag uses if they exist.
    desire Desire Sources;
    /// A composite tag isn't calculated if one of these exists.
    inhibit Inhibit Sources;
    /// Units of the items in the value.
    units Units &'static [&'static str];
}

impl TagInfo {
    /// A definition with this name.
    pub fn new(name: impl Into<Str>) -> TagInfo {
        let t = TagInfo::default();
        t.set_name(name);
        t
    }

    /// The same for a name that may be empty: then it is made from the ID when the tag is added to a table.
    pub fn named(name: impl Into<Str>) -> TagInfo {
        let name = name.into();
        if name.truthy() { TagInfo::new(name) } else { TagInfo::default() }
    }

    /// The definition from a table in [`crate::tables`].
    pub fn of(info: &'static Info) -> TagInfo {
        let t = TagInfo::default();
        t.def.set(Some(info));
        if !info.name.is_empty() {
            *t.name_opt.borrow_mut() = Some(Str::from_static(info.name.as_bytes()));
        }
        let text = |s: &'static str| Str::from_static(s.as_bytes());
        let group = |family: usize, name: &'static str| {
            let name = if name == "ExifTool" { own_group() } else { name };
            t.groups.borrow_mut().get_or_insert_default().set(family, text(name));
        };
        let mut is_maker_note = false;
        for attribute in info.attributes {
            match *attribute {
                Attr::RawConv(f) => t.set_raw_conv(Some(Conv::Func(f))),
                Attr::ValueConv(f) => t.set_value_conv(Some(Conv::Func(f))),
                Attr::PrintConv(f) => t.set_print_conv(Some(Conv::Func(f))),
                Attr::RawConvInv(f) => t.set_raw_conv_inv(Some(Conv::Func(f))),
                Attr::ValueConvInv(f) => t.set_value_conv_inv(Some(Conv::Func(f))),
                Attr::PrintConvInv(f) => t.set_print_conv_inv(Some(Conv::Func(f))),
                Attr::PrintMap(names) => t.set_print_conv(Some(Conv::Map(names))),
                Attr::PrintText(names) => t.set_print_conv(Some(Conv::Text(names))),
                Attr::PrintLookup(lookup) => t.set_print_conv(Some(Conv::Lookup(lookup))),
                Attr::PrintBits(names) => t.set_print_conv(Some(Conv::Bits(names))),
                Attr::PrintConvs(list) => t.set_print_conv(Some(Conv::List(list))),
                Attr::PrintConvInvs(list) => t.set_print_conv_inv(Some(Conv::List(list))),
                Attr::ValueLookup(lookup) => t.set_value_conv(Some(Conv::Lookup(lookup))),
                Attr::ValueConvs(list) => t.set_value_conv(Some(Conv::List(list))),
                Attr::ValueConvInvs(list) => t.set_value_conv_inv(Some(Conv::List(list))),
                Attr::NoPrintConv => t.set_print_conv(Some(Conv::None)),
                Attr::NoPrintConvInv => t.set_print_conv_inv(Some(Conv::None)),
                Attr::Condition(f) => t.condition.set(Some(Condition::Any(f))),
                Attr::DataCondition(f) => t.condition.set(Some(Condition::Data(f))),
                Attr::StartsWith(start) => t.condition.set(Some(Condition::Start(start))),
                Attr::FormatOf(format, _) => *t.format.borrow_mut() = Some(text(format)),
                Attr::Group0(name) => group(0, name),
                Attr::Group1(name) => group(1, name),
                Attr::Group2(name) => group(2, name),
                Attr::MakerNote => {
                    is_maker_note = true;
                    group(1, "MakerNotes");
                    for (key, value) in [("Writable", "undef"), ("Format", "undef"), ("WriteGroup", "ExifIFD")] {
                        t.set_constant(key, Data::Str(value));
                    }
                }
                Attr::SubTable(table) => t.set_sub_dir(Some(SubDir::of(table))),
                Attr::SubDirectory(sub_dir) => t.set_sub_dir(Some(*sub_dir)),
                Attr::Struct(fields) => t.struct_.set(Some(Table::of_struct(fields))),
                Attr::MaxReal(n) => t.set("Max", n),
                Attr::MinReal(n) => t.set("Min", n),
                // (these are found in the definition when they are needed)
                Attr::Hook(_)
                | Attr::IsOffsetIf(_)
                | Attr::Validate(_)
                | Attr::WriteCheck(_)
                | Attr::DelCheck(_)
                | Attr::WriteAlso(_)
                | Attr::WriteCondition(_)
                | Attr::WriteHook(_)
                | Attr::WrongBase(_)
                | Attr::ChangeBase(_)
                | Attr::Require(_)
                | Attr::Desire(_)
                | Attr::Inhibit(_)
                | Attr::Units(_) => {}
                _ => {
                    if let Some((key, value)) = attribute.simple() {
                        t.set_constant(key, value);
                    }
                }
            }
        }
        if is_maker_note && t.is_sub_dir() {
            t.set_binary(1);
            t.set_maker_notes(1);
        }
        t
    }

    pub fn name(&self) -> Str {
        self.name_opt().unwrap_or_default()
    }

    /// `Unknown` as a number (0 if undefined).
    pub fn unknown(&self) -> i64 {
        self.unknown_opt().unwrap_or(0)
    }

    pub fn binary(&self) -> bool {
        self.binary_opt().unwrap_or(0) != 0
    }

    pub fn avoid(&self) -> bool {
        self.avoid_opt().unwrap_or(0) != 0
    }

    pub fn protected(&self) -> i64 {
        self.protected_opt().unwrap_or(0)
    }

    pub fn is_composite(&self) -> bool {
        self.is_composite_opt().unwrap_or(0) != 0
    }

    pub fn got_groups(&self) -> bool {
        self.got_groups_opt().unwrap_or(0) != 0
    }

    pub fn added_unknown(&self) -> bool {
        self.added_unknown_opt().unwrap_or(0) != 0
    }

    /// Is `Writable` set to a true value?
    pub fn is_writable(&self) -> bool {
        self.writable().is_some_and(|w| !w.is_empty() && w != "0")
    }

    /// Can the value be an offset?
    pub fn is_offset(&self) -> bool {
        self.flag("IsOffset") || self.is_offset_if().is_some()
    }

    /// Is `List` set to a true value?
    pub fn is_list(&self) -> bool {
        self.list().is_some_and(|w| !w.is_empty() && w != "0")
    }

    pub fn id(&self) -> TagId {
        self.id.borrow().clone().unwrap_or(TagId::Str(Str::EMPTY))
    }

    pub fn id_opt(&self) -> Option<TagId> {
        self.id.borrow().clone()
    }

    pub fn set_id(&self, id: impl Into<TagId>) {
        *self.id.borrow_mut() = Some(id.into());
    }

    /// The table with this tag.
    pub fn table(&self) -> Option<Table> {
        self.table.get()
    }

    /// The name of the sub-directory of this tag, if it has one.
    pub fn dir_name(&self, sub: &SubDir) -> Option<Str> {
        sub.dir_name().or_else(|| self.table().filter(|t| t.names_dirs.get()).map(|_| self.name()))
    }

    pub fn set_table(&self, t: Table) {
        self.table.set(Some(t));
    }

    pub fn groups(&self) -> Option<GroupsRef> {
        self.groups.borrow().clone()
    }

    pub fn set_groups(&self, g: GroupsRef) {
        *self.groups.borrow_mut() = Some(g);
    }

    /// Is this the definition of the maker notes of a camera?
    pub fn is_maker_note(&self) -> bool {
        self.def.get().is_some_and(Info::is_maker_note)
    }

    /// Use the groups of the table.
    pub fn remove_groups(&self) {
        *self.groups.borrow_mut() = None;
    }

    pub fn condition(&self) -> Option<Condition> {
        self.condition.get()
    }

    pub fn set_condition(&self, c: Option<Condition>) {
        self.condition.set(c);
    }

    /// The attributes in the constant definition.
    fn constant(&self) -> impl Iterator<Item = &'static Attr> {
        [self.def.get(), self.field.get()].into_iter().flatten().flat_map(|info| info.attributes)
    }

    /// The number of items in the value, if this depends on other values. ([`TagInfo::format`] is the format of the
    /// items then.)
    pub fn count_fn(&self) -> Option<CountFn> {
        self.constant().find_map(|a| match a {
            Attr::FormatOf(_, f) => Some(*f),
            _ => None,
        })
    }

    /// Is the print conversion defined, even if it is defined as none? Then the one of the table isn't used.
    pub fn has_print_conv(&self) -> bool {
        self.print_conv.get().is_some()
    }

    /// The same for the inverse print conversion.
    pub fn has_print_conv_inv(&self) -> bool {
        self.print_conv_inv.get().is_some()
    }

    pub fn sub_dir(&self) -> Option<Rc<SubDir>> {
        self.sub_dir.borrow().clone()
    }

    pub fn set_sub_dir(&self, s: Option<SubDir>) {
        *self.sub_dir.borrow_mut() = s.map(Rc::new);
    }

    pub fn is_sub_dir(&self) -> bool {
        self.sub_dir.borrow().is_some()
    }

    /// The table with the fields if the value is a structure.
    pub fn struct_table(&self) -> Option<Table> {
        self.struct_.get()
    }

    pub fn set_struct_table(&self, t: Option<Table>) {
        self.struct_.set(t);
    }

    pub fn is_struct(&self) -> bool {
        self.struct_.get().is_some()
    }

    /// The definition from which this one for another language was made.
    pub fn source(&self) -> Option<TagRef> {
        self.source.borrow().clone()
    }

    pub fn set_source(&self, tag: &TagRef) {
        *self.source.borrow_mut() = Some(tag.clone());
    }

    /// The structure that contains this field, if the tag stands for one.
    pub fn parent(&self) -> Option<TagRef> {
        self.parent.borrow().clone()
    }

    pub fn set_parent(&self, tag: &TagRef) {
        *self.parent.borrow_mut() = Some(tag.clone());
    }

    /// Is a simple attribute defined?
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_defined()
    }

    /// Is a simple attribute something else than 0 or an empty text?
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).truthy()
    }

    /// A simple attribute as an integer (0 if undefined).
    pub fn int(&self, key: &str) -> i64 {
        self.get(key).to_int()
    }

    /// A simple attribute as a text, if defined.
    pub fn str(&self, key: &str) -> Option<Str> {
        self.get(key).defined().map(|v| v.to_str())
    }

    /// Remove a simple attribute.
    pub fn delete(&self, key: &str) {
        self.set(key, Value::Undef);
    }

    /// Attributes that can't be read or changed by their name.
    const OTHER: &[&str] = &[
        "ChangeBase", "Condition", "DelCheck", "Desire", "Hook", "Inhibit", "PrintConv", "PrintConvInv", "RawConv",
        "RawConvInv", "Require", "Struct", "SubDirectory", "Table", "Validate", "ValueConv", "ValueConvInv", "WriteAlso",
        "WriteCheck", "WriteCondition", "WriteHook", "WrongBase",
    ];

    fn extra_get(&self, key: &str) -> Value {
        debug_assert!(!TagInfo::OTHER.contains(&key), "{key} has its own function");
        self.extra.borrow().iter().find(|(k, _)| *k == key).map_or(Value::Undef, |(_, v)| v.clone())
    }

    fn extra_set(&self, key: &str, v: Value) {
        debug_assert!(!TagInfo::OTHER.contains(&key), "{key} has its own function");
        let mut extra = self.extra.borrow_mut();
        match extra.iter().position(|(k, _)| *k == key) {
            Some(i) if v.is_undef() => {
                extra.remove(i);
            }
            Some(i) => extra[i].1 = v,
            None if v.is_undef() => {}
            None => extra.push((key.into(), v)),
        }
    }

    pub fn into_ref(self) -> TagRef {
        Rc::new(self)
    }
}

/// Build the definition of a tag: `taginfo! { "Name" => name, "Unknown" => 1 }`.
#[macro_export]
macro_rules! taginfo {
    ($($k:literal => $v:expr),* $(,)?) => {{
        let t = $crate::engine::tag::TagInfo::default();
        $( t.set($k, $v); )*
        t
    }};
}

impl fmt::Debug for TagInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TagInfo({:?} {})", self.id(), self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_texts_as_ids() {
        assert_eq!(TagId::from("12"), TagId::Int(12));
        assert_eq!(TagId::from("-3"), TagId::Int(-3));
        for s in ["012", "586.1", "", "-", "-0", "+1", "1e3", "abc"] {
            assert!(!TagId::from(s).is_int(), "{s}");
        }
        assert_eq!(TagId::from("0"), TagId::Int(0));
        assert_eq!(TagId::from("586.1").num(), 586.1);
        // a number is always the same ID as its text
        for n in [i64::MIN, -1, 999_999_999_999_999_999, 1_000_000_000_000_000_000, i64::MAX] {
            assert_eq!(TagId::from(n), TagId::from(n.to_string()));
        }
        for n in [0, i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX] {
            assert_eq!(TagId::from(n), TagId::from(n.to_string()));
            assert_eq!(TagId::from(n).to_str(), n.to_string());
        }
    }

    /// A conversion may be undefined to disable the one of the table.
    #[test]
    fn undefined_conversions() {
        // (this tag of Nikon is in a table with a conversion)
        let t = crate::engine::table::table("Nikon::Main").info(0x1d).unwrap();
        assert!(t.has_print_conv() && t.print_conv().is_none());
        t.set_print_conv(None);
        assert!(!t.has_print_conv());
    }

    #[test]
    fn hex_ids() {
        assert_eq!(TagId::from(254).to_hex(), "0x00fe");
        assert_eq!(TagId::from("012").to_hex(), "0x000c");
        assert!(TagId::from("012").is_digits() && TagId::from(0).is_digits());
        assert!(!TagId::from(-1).is_digits() && !TagId::from("1.0").is_digits() && !TagId::from("").is_digits());
    }

    #[test]
    fn attributes_by_name() {
        let t = taginfo! { "Name" => "Test", "Unknown" => 1, "SubIFD" => 2 };
        t.set_groups(crate::groups!(2 => "Time"));
        assert_eq!(t.name(), "Test");
        assert_eq!(t.unknown(), 1);
        assert_eq!(t.int("SubIFD"), 2);
        assert_eq!(t.groups().unwrap().name(2), "Time");
        assert!(t.hidden().is_none());
        t.delete("SubIFD");
        assert!(!t.has("SubIFD"));
    }
}
