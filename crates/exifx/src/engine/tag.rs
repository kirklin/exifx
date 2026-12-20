// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag definitions: what Perl code calls `$tagInfo`.
//!
//! ExifTool changes tag definitions while it runs (it fills in groups, adds
//! descriptions, adjusts conversions for odd files), and identifies tags by the
//! address of their definition. So a definition is a shared [`TagRef`] with
//! interior mutability, just like the hash reference it replaces.
//!
//! The attributes that matter for speed have typed accessors (`tag.name()`,
//! `tag.unknown()`, `tag.print_conv()`). Every attribute, typed or not, can also
//! be reached by its Perl name with [`TagInfo::get`] and [`TagInfo::set`].

use super::table::Table;
use crate::data::{Kind, Node};
use crate::perl::eval::Program;
use crate::perl::{CodeRef, HashRef, PStr, Sv};
use std::cell::{Cell, OnceCell, RefCell};
use std::fmt;
use std::rc::Rc;

/// Shared tag definition (`$tagInfo`). Compare with [`Rc::ptr_eq`] or [`same_tag`].
pub type TagRef = Rc<TagInfo>;

/// `$tagInfo1 eq $tagInfo2`
pub fn same_tag(a: &TagRef, b: &TagRef) -> bool {
    Rc::ptr_eq(a, b)
}

// ---- tag ID ----------------------------------------------------------------

/// The key of a tag in its table. Perl hash keys are strings, but nearly all tag
/// IDs are integers, so canonical decimal integers are stored as such.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TagId {
    Int(i64),
    Str(PStr),
}

impl TagId {
    /// The ID for a Perl hash key: "12" is the same tag as 12, "012" isn't.
    pub fn new(key: PStr) -> TagId {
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

    /// `$tagID =~ /^\d+$/`: definitions are generated only for such IDs if they are unknown.
    pub fn is_digits(&self) -> bool {
        match self {
            TagId::Int(i) => *i >= 0,
            TagId::Str(s) => !s.is_empty() && s.iter().all(u8::is_ascii_digit),
        }
    }

    /// `sprintf("0x%.4x", $tagID)`
    pub fn to_hex(&self) -> String {
        format!("0x{:04x}", crate::perl::num::to_uv(&self.to_sv()))
    }

    pub fn to_pstr(&self) -> PStr {
        match self {
            TagId::Int(i) => PStr::from(i.to_string()),
            TagId::Str(s) => s.clone(),
        }
    }

    pub fn to_sv(&self) -> Sv {
        match self {
            TagId::Int(i) => Sv::Int(*i),
            TagId::Str(s) => Sv::Str(s.clone()),
        }
    }

    /// Numeric value, for tables sorted with `<=>` (IDs may be like "586.1").
    pub fn num(&self) -> f64 {
        match self {
            TagId::Int(i) => *i as f64,
            TagId::Str(s) => crate::perl::num::parse_num(s).to_num(),
        }
    }
}

/// Value of a string that is exactly how Perl would print an integer.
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

impl From<PStr> for TagId {
    fn from(s: PStr) -> TagId {
        TagId::new(s)
    }
}
impl From<&PStr> for TagId {
    fn from(s: &PStr) -> TagId {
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
impl From<&Sv> for TagId {
    fn from(v: &Sv) -> TagId {
        match v {
            Sv::Int(i) => TagId::Int(*i),
            other => TagId::new(other.to_pstr()),
        }
    }
}
impl From<Sv> for TagId {
    fn from(v: Sv) -> TagId {
        TagId::from(&v)
    }
}
impl From<&TagId> for TagId {
    fn from(v: &TagId) -> TagId {
        v.clone()
    }
}

// ---- groups ----------------------------------------------------------------

/// A `Groups` hash: group names for families 0, 1 and 2. ExifTool shares these
/// between tags, and fills in missing names from the table as they are needed.
#[derive(Default)]
pub struct Groups([RefCell<Option<PStr>>; 3]);

pub type GroupsRef = Rc<Groups>;

impl Groups {
    pub fn new(g0: Option<PStr>, g1: Option<PStr>, g2: Option<PStr>) -> Groups {
        Groups([RefCell::new(g0), RefCell::new(g1), RefCell::new(g2)])
    }

    /// Name for a family (0-2), or `None` if not set.
    pub fn get(&self, family: usize) -> Option<PStr> {
        self.0.get(family)?.borrow().clone()
    }

    /// Name for a family, or the empty string.
    pub fn name(&self, family: usize) -> PStr {
        self.get(family).unwrap_or_default()
    }

    pub fn set(&self, family: usize, name: impl Into<PStr>) {
        if let Some(g) = self.0.get(family) {
            *g.borrow_mut() = Some(name.into());
        }
    }

    /// Independent copy (`{ %$groups }`).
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

    pub fn from_sv(v: &Sv) -> Groups {
        let g = Groups::default();
        if let Some(h) = v.as_hash() {
            for (k, v) in h.iter() {
                if let [d @ b'0'..=b'2'] = k.as_bytes() {
                    g.set((d - b'0') as usize, v.to_pstr());
                }
            }
        }
        g
    }

    pub fn to_sv(&self) -> Sv {
        let mut h = crate::perl::Hv::new();
        for i in 0..3 {
            if let Some(g) = self.get(i) {
                h.insert(PStr::from(i.to_string()), Sv::Str(g));
            }
        }
        Sv::hash(h)
    }
}

/// Build a `Groups` value for [`TagInfo::set`]: `groups!(2 => "Time")`.
#[macro_export]
macro_rules! groups {
    ($($f:literal => $n:expr),* $(,)?) => {{
        let g = $crate::engine::tag::Groups::default();
        $( g.set($f, $n); )*
        ::std::rc::Rc::new(g)
    }};
}

// ---- expressions and conversions -------------------------------------------

/// A Perl expression from a tag table, compiled when first used.
pub struct Expr {
    pub src: PStr,
    pub(crate) prog: OnceCell<Rc<Program>>,
    uses_value: OnceCell<bool>,
}

impl Expr {
    pub fn new(src: impl Into<PStr>) -> Rc<Expr> {
        Rc::new(Expr { src: src.into(), prog: OnceCell::new(), uses_value: OnceCell::new() })
    }

    /// Does a `Condition` depend on the value: `$condition =~ /\$(valPt|format|count)\b/`
    pub fn uses_value(&self) -> bool {
        *self.uses_value.get_or_init(|| {
            let src = &self.src;
            src.iter().enumerate().filter(|(_, b)| **b == b'$').any(|(i, _)| {
                ["valPt", "format", "count"].iter().any(|n| {
                    let rest = src[i + 1..].strip_prefix(n.as_bytes());
                    rest.is_some_and(|r| !r.first().is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_'))
                })
            })
        })
    }

    /// The compiled expression.
    pub fn program(&self) -> Result<Rc<Program>, PStr> {
        if let Some(p) = self.prog.get() {
            return Ok(p.clone());
        }
        let p = crate::perl::eval::compile_scalar(&self.src)?;
        Ok(self.prog.get_or_init(|| p).clone())
    }
}

impl fmt::Debug for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Expr({})", self.src)
    }
}

/// A conversion: the value of `PrintConv`, `ValueConv`, `RawConv` or one of
/// their inverses.
#[derive(Clone, Debug)]
pub enum Conv {
    /// Perl expression.
    Expr(Rc<Expr>),
    /// Code reference.
    Code(CodeRef),
    /// Lookup table. May contain the special keys `OTHER` and `BITMASK`.
    Hash(HashRef),
    /// Separate conversions for the items of a list.
    List(Rc<Vec<Option<Conv>>>),
}

impl Conv {
    pub fn expr(src: impl Into<PStr>) -> Conv {
        Conv::Expr(Expr::new(src))
    }

    pub fn from_sv(v: &Sv) -> Option<Conv> {
        Some(match v {
            Sv::Undef => return None,
            Sv::Hash(h) => Conv::Hash(h.clone()),
            Sv::Code(c) => Conv::Code(c.clone()),
            Sv::Array(a) => Conv::List(Rc::new(a.borrow().iter().map(Conv::from_sv).collect())),
            other => Conv::expr(other.to_pstr()),
        })
    }

    pub fn to_sv(&self) -> Sv {
        match self {
            Conv::Expr(e) => Sv::Str(e.src.clone()),
            Conv::Code(c) => Sv::Code(c.clone()),
            Conv::Hash(h) => Sv::Hash(h.clone()),
            Conv::List(l) => {
                Sv::list(l.iter().map(|c| c.as_ref().map_or(Sv::Undef, Conv::to_sv)).collect())
            }
        }
    }

    /// The lookup, if this is a hash conversion.
    pub fn as_hash(&self) -> Option<&HashRef> {
        match self {
            Conv::Hash(h) => Some(h),
            _ => None,
        }
    }

    /// The source of an expression.
    pub fn src(&self) -> Option<&PStr> {
        match self {
            Conv::Expr(e) => Some(&e.src),
            _ => None,
        }
    }
}

/// A `SubDirectory` attribute. To change one, store a modified copy in the tag.
#[derive(Clone, Default, Debug)]
pub struct SubDir {
    /// `TagTable`: full name of the table ("Image::ExifTool::Exif::Main").
    pub tag_table: Option<PStr>,
    /// `Start`: expression for the start of the directory.
    pub start: Option<Rc<Expr>>,
    /// `Base`: expression for the base of the offsets.
    pub base: Option<Rc<Expr>>,
    /// `Validate`: expression that must be true.
    pub validate: Option<Rc<Expr>>,
    pub byte_order: Option<PStr>,
    pub dir_name: Option<PStr>,
    pub process_proc: Option<CodeRef>,
    pub write_proc: Option<CodeRef>,
    pub max_subdirs: Option<i64>,
    pub decrypt_start: Option<i64>,
    pub dir_offset: Option<i64>,
    /// `FixBase`
    pub fix_base: Option<i64>,
    /// Everything else, by Perl name.
    pub extra: Vec<(PStr, Sv)>,
}

impl SubDir {
    /// `{ TagTable => $name }`
    pub fn table(name: impl Into<PStr>) -> SubDir {
        SubDir { tag_table: Some(name.into()), ..SubDir::default() }
    }

    /// Any attribute by its Perl name.
    pub fn get(&self, key: &str) -> Sv {
        let expr = |e: &Option<Rc<Expr>>| Sv::from(e.as_ref().map(|e| e.src.clone()));
        let code = |c: &Option<CodeRef>| c.clone().map_or(Sv::Undef, Sv::Code);
        match key {
            "TagTable" => self.tag_table.clone().into(),
            "Start" => expr(&self.start),
            "Base" => expr(&self.base),
            "Validate" => expr(&self.validate),
            "ByteOrder" => self.byte_order.clone().into(),
            "DirName" => self.dir_name.clone().into(),
            "ProcessProc" => code(&self.process_proc),
            "WriteProc" => code(&self.write_proc),
            "MaxSubdirs" => self.max_subdirs.into(),
            "DecryptStart" => self.decrypt_start.into(),
            "DirOffset" => self.dir_offset.into(),
            "FixBase" => self.fix_base.into(),
            _ => self
                .extra
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(Sv::Undef, |(_, v)| v.clone()),
        }
    }

    pub fn set(&mut self, key: &str, v: Sv) {
        let expr = |v: &Sv| v.is_defined().then(|| Expr::new(v.to_pstr()));
        match key {
            "TagTable" => self.tag_table = v.defined().map(|v| v.to_pstr()),
            "Start" => self.start = expr(&v),
            "Base" => self.base = expr(&v),
            "Validate" => self.validate = expr(&v),
            "ByteOrder" => self.byte_order = v.defined().map(|v| v.to_pstr()),
            "DirName" => self.dir_name = v.defined().map(|v| v.to_pstr()),
            "ProcessProc" => self.process_proc = code_from_sv(&v),
            "WriteProc" => self.write_proc = code_from_sv(&v),
            "MaxSubdirs" => self.max_subdirs = v.defined().map(|v| v.to_int()),
            "DecryptStart" => self.decrypt_start = v.defined().map(|v| v.to_int()),
            "DirOffset" => self.dir_offset = v.defined().map(|v| v.to_int()),
            "FixBase" => self.fix_base = v.defined().map(|v| v.to_int()),
            _ => match self.extra.iter_mut().find(|(k, _)| *k == key) {
                Some((_, old)) => *old = v,
                None => self.extra.push((key.into(), v)),
            },
        }
    }

    pub fn from_sv(v: &Sv) -> SubDir {
        let mut s = SubDir::default();
        if let Some(h) = v.as_hash() {
            for (k, v) in h.iter() {
                s.set(&k.to_text(), v.clone());
            }
        }
        s
    }

    pub fn to_sv(&self) -> Sv {
        let mut h = crate::perl::Hv::new();
        for k in [
            "TagTable", "Start", "Base", "Validate", "ByteOrder", "DirName", "ProcessProc", "WriteProc",
            "MaxSubdirs", "DecryptStart", "DirOffset", "FixBase",
        ] {
            let v = self.get(k);
            if v.is_defined() {
                h.insert(k.into(), v);
            }
        }
        for (k, v) in &self.extra {
            h.insert(k.clone(), v.clone());
        }
        Sv::hash(h)
    }
}

/// A subroutine given as a code reference or by name.
pub fn code_from_sv(v: &Sv) -> Option<CodeRef> {
    match v {
        Sv::Undef => None,
        Sv::Code(c) => Some(c.clone()),
        other => Some(super::registry::find_code(&other.to_text())),
    }
}

// ---- tag definition ---------------------------------------------------------

/// Marks an integer attribute that isn't defined.
const NONE: i64 = i64::MIN;

macro_rules! tag_info {
    (
        str { $( $sk:literal $sf:ident $ss:ident; )* }
        int { $( $ik:literal $if_:ident $is:ident; )* }
        conv { $( $ck:literal $cf:ident $cs:ident; )* }
    ) => {
        /// A tag definition. See the module documentation.
        #[derive(Clone)]
        pub struct TagInfo {
            $( $sf: RefCell<Option<PStr>>, )*
            $( $if_: Cell<i64>, )*
            $( $cf: RefCell<Option<Conv>>, )*
            id: RefCell<Option<TagId>>,
            table: Cell<Option<Table>>,
            groups: RefCell<Option<GroupsRef>>,
            condition: RefCell<Option<Rc<Expr>>>,
            sub_dir: RefCell<Option<Rc<SubDir>>>,
            struct_: Cell<Option<Table>>,
            require: RefCell<Option<Rc<Vec<(usize, PStr)>>>>,
            desire: RefCell<Option<Rc<Vec<(usize, PStr)>>>>,
            inhibit: RefCell<Option<Rc<Vec<(usize, PStr)>>>>,
            extra: RefCell<Vec<(PStr, Sv)>>,
        }

        impl Default for TagInfo {
            fn default() -> TagInfo {
                TagInfo {
                    $( $sf: RefCell::new(None), )*
                    $( $if_: Cell::new(NONE), )*
                    $( $cf: RefCell::new(None), )*
                    id: RefCell::new(None),
                    table: Cell::new(None),
                    groups: RefCell::new(None),
                    condition: RefCell::new(None),
                    sub_dir: RefCell::new(None),
                    struct_: Cell::new(None),
                    require: RefCell::new(None),
                    desire: RefCell::new(None),
                    inhibit: RefCell::new(None),
                    extra: RefCell::new(Vec::new()),
                }
            }
        }

        impl TagInfo {
            $(
                #[doc = concat!("`$$tagInfo{", $sk, "}`")]
                pub fn $sf(&self) -> Option<PStr> { self.$sf.borrow().clone() }
                pub fn $ss(&self, v: impl Into<PStr>) { *self.$sf.borrow_mut() = Some(v.into()); }
            )*
            $(
                #[doc = concat!("`$$tagInfo{", $ik, "}`: `None` if undefined.")]
                pub fn $if_(&self) -> Option<i64> {
                    let v = self.$if_.get();
                    (v != NONE).then_some(v)
                }
                pub fn $is(&self, v: i64) { self.$if_.set(v); }
            )*
            $(
                #[doc = concat!("`$$tagInfo{", $ck, "}`")]
                pub fn $cf(&self) -> Option<Conv> { self.$cf.borrow().clone() }
                pub fn $cs(&self, v: Option<Conv>) { *self.$cf.borrow_mut() = v; }
            )*

            /// Any attribute by its Perl name (undef if it doesn't exist).
            pub fn get(&self, key: &str) -> Sv {
                match key {
                    $( $sk => self.$sf().into(), )*
                    $( $ik => self.$if_().into(), )*
                    $( $ck => self.$cf().map_or(Sv::Undef, |c| c.to_sv()), )*
                    "TagID" => self.id.borrow().as_ref().map_or(Sv::Undef, TagId::to_sv),
                    "Table" => self.table.get().map_or(Sv::Undef, Sv::Table),
                    "Groups" => self.groups().map_or(Sv::Undef, |g| g.to_sv()),
                    "Condition" => self.condition().map_or(Sv::Undef, |e| Sv::Str(e.src.clone())),
                    "SubDirectory" => self.sub_dir().map_or(Sv::Undef, |s| s.to_sv()),
                    "Struct" => self.struct_.get().map_or_else(|| self.extra_get(key), Sv::Table),
                    "Require" => dep_sv(&self.require()),
                    "Desire" => dep_sv(&self.desire()),
                    "Inhibit" => dep_sv(&self.inhibit()),
                    _ => self.extra_get(key),
                }
            }

            /// Set any attribute by its Perl name. Setting undef removes it.
            pub fn set(&self, key: &str, v: impl Into<Sv>) {
                let v: Sv = v.into();
                self.extra_set(key, Sv::Undef);
                if key == "Hidden" {
                    let is_empty = v.is_defined() && v.str_eq("");
                    self.extra_set("HideValues", if is_empty { 1.into() } else { Sv::Undef });
                }
                match key {
                    $( $sk => *self.$sf.borrow_mut() = v.defined().map(|v| v.to_pstr()), )*
                    $( $ik => self.$if_.set(if v.is_undef() { NONE } else { v.to_int() }), )*
                    $( $ck => *self.$cf.borrow_mut() = Conv::from_sv(&v), )*
                    "TagID" => *self.id.borrow_mut() = v.defined().map(TagId::from),
                    "Table" => self.table.set(if let Sv::Table(t) = v { Some(t) } else { None }),
                    "Groups" => *self.groups.borrow_mut() = v.defined().map(|v| Rc::new(Groups::from_sv(&v))),
                    "Condition" => *self.condition.borrow_mut() = v.defined().map(|v| Expr::new(v.to_pstr())),
                    "SubDirectory" => *self.sub_dir.borrow_mut() = v.defined().map(|v| Rc::new(SubDir::from_sv(&v))),
                    "Struct" => match v {
                        Sv::Table(t) => self.struct_.set(Some(t)),
                        Sv::Hash(_) => self.struct_.set(Some(Table::struct_from_sv(&v))),
                        other => self.extra_set(key, other),
                    },
                    "Require" => *self.require.borrow_mut() = dep_list(&v),
                    "Desire" => *self.desire.borrow_mut() = dep_list(&v),
                    "Inhibit" => *self.inhibit.borrow_mut() = dep_list(&v),
                    _ => self.extra_set(key, v),
                }
            }

            /// Names of all attributes.
            pub fn keys(&self) -> Vec<PStr> {
                let mut k: Vec<PStr> = Vec::new();
                $( if self.$sf.borrow().is_some() { k.push($sk.into()); } )*
                $( if self.$if_.get() != NONE { k.push($ik.into()); } )*
                $( if self.$cf.borrow().is_some() { k.push($ck.into()); } )*
                for n in ["TagID", "Table", "Groups", "Condition", "SubDirectory", "Struct", "Require", "Desire", "Inhibit"] {
                    if n != "Struct" && self.has(n) || n == "Struct" && self.struct_.get().is_some() {
                        k.push(n.into());
                    }
                }
                for (n, _) in self.extra.borrow().iter() {
                    if !k.contains(n) {
                        k.push(n.clone());
                    }
                }
                k
            }

            /// Set an attribute from the static data.
            pub(crate) fn set_node(&self, key: &str, n: Node) {
                match key {
                    _ if n.kind() == Kind::Undef => self.set_undef(key),
                    $( $sk => *self.$sf.borrow_mut() = Some(n.to_pstr()), )*
                    $( $ik => self.$if_.set(n.to_int()), )*
                    $( $ck => *self.$cf.borrow_mut() = Conv::from_sv(&n.to_sv()), )*
                    "Groups" => *self.groups.borrow_mut() = Some(super::table::shared_groups(n)),
                    "Condition" => *self.condition.borrow_mut() = Some(Expr::new(n.to_pstr())),
                    "SubDirectory" => *self.sub_dir.borrow_mut() = Some(super::table::shared_sub_dir(n)),
                    "Struct" if n.kind() == Kind::Hash => self.struct_.set(Some(Table::struct_from_node(n))),
                    _ => self.set(key, n.to_sv()),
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
        "RawConv" raw_conv set_raw_conv;
        "ValueConv" value_conv set_value_conv;
        "PrintConv" print_conv set_print_conv;
        "RawConvInv" raw_conv_inv set_raw_conv_inv;
        "ValueConvInv" value_conv_inv set_value_conv_inv;
        "PrintConvInv" print_conv_inv set_print_conv_inv;
    }
}

impl TagInfo {
    /// `{ Name => $name }`
    pub fn new(name: impl Into<PStr>) -> TagInfo {
        let t = TagInfo::default();
        t.set_name(name);
        t
    }

    /// `$name ? { Name => $name } : { }`: a definition given by its name. Without one, the name
    /// is made from the ID when the tag is added to a table.
    pub fn named(name: impl Into<PStr>) -> TagInfo {
        let name = name.into();
        if name.truthy() { TagInfo::new(name) } else { TagInfo::default() }
    }

    pub fn name(&self) -> PStr {
        self.name_opt().unwrap_or_default()
    }

    /// `$$tagInfo{Unknown}` as a number (0 if undefined).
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

    /// `$$tagInfo{Hidden} eq ''`: the tag isn't hidden, but `-listx` doesn't show its values.
    /// (`Hidden` is stored as an integer.)
    pub fn hides_values(&self) -> bool {
        self.flag("HideValues")
    }

    /// Is `List` set to a true value?
    pub fn is_list(&self) -> bool {
        self.list().is_some_and(|w| !w.is_empty() && w != "0")
    }

    /// `$$tagInfo{TagID}`
    pub fn id(&self) -> TagId {
        self.id.borrow().clone().unwrap_or(TagId::Str(PStr::EMPTY))
    }

    pub fn id_opt(&self) -> Option<TagId> {
        self.id.borrow().clone()
    }

    pub fn set_id(&self, id: impl Into<TagId>) {
        *self.id.borrow_mut() = Some(id.into());
    }

    /// `$$tagInfo{Table}`
    pub fn table(&self) -> Option<Table> {
        self.table.get()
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

    pub fn condition(&self) -> Option<Rc<Expr>> {
        self.condition.borrow().clone()
    }

    /// `$$tagInfo{SubDirectory}`
    pub fn sub_dir(&self) -> Option<Rc<SubDir>> {
        self.sub_dir.borrow().clone()
    }

    pub fn set_sub_dir(&self, s: Option<SubDir>) {
        *self.sub_dir.borrow_mut() = s.map(Rc::new);
    }

    pub fn is_sub_dir(&self) -> bool {
        self.sub_dir.borrow().is_some()
    }

    /// `$$tagInfo{Struct}`: the table describing the fields of a structure.
    pub fn struct_table(&self) -> Option<Table> {
        self.struct_.get()
    }

    pub fn set_struct_table(&self, t: Option<Table>) {
        self.struct_.set(t);
    }

    /// `Require`: index in `@val` and name of each tag that a Composite tag needs.
    pub fn require(&self) -> Option<Rc<Vec<(usize, PStr)>>> {
        self.require.borrow().clone()
    }

    pub fn desire(&self) -> Option<Rc<Vec<(usize, PStr)>>> {
        self.desire.borrow().clone()
    }

    pub fn inhibit(&self) -> Option<Rc<Vec<(usize, PStr)>>> {
        self.inhibit.borrow().clone()
    }

    /// `defined $$tagInfo{$key}`
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_defined()
    }

    /// `exists $$tagInfo{$key}`: also true for attributes which are undefined on purpose, such
    /// as `PrintConv => undef` to avoid the default conversion of the table.
    pub fn exists(&self, key: &str) -> bool {
        self.extra.borrow().iter().any(|(k, _)| *k == key) || self.has(key)
    }

    /// Define an attribute as undef. (It is in `extra`, even if there is a field for it.)
    fn set_undef(&self, key: &str) {
        self.set(key, Sv::Undef);
        self.extra.borrow_mut().push((key.into(), Sv::Undef));
    }

    /// Truth of any attribute: `if ($$tagInfo{LongBinary})`.
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).truthy()
    }

    /// Any attribute as an integer (0 if undefined).
    pub fn int(&self, key: &str) -> i64 {
        self.get(key).to_int()
    }

    /// Any attribute as a string, if defined.
    pub fn str(&self, key: &str) -> Option<PStr> {
        self.get(key).defined().map(|v| v.to_pstr())
    }

    /// `delete $$tagInfo{$key}`
    pub fn delete(&self, key: &str) -> Sv {
        let old = self.get(key);
        self.set(key, Sv::Undef);
        old
    }

    fn extra_get(&self, key: &str) -> Sv {
        self.extra
            .borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(Sv::Undef, |(_, v)| v.clone())
    }

    fn extra_set(&self, key: &str, v: Sv) {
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

    /// The definition that Perl code has got from a table, or a new one from a hash.
    pub fn ref_from_sv(v: &Sv) -> TagRef {
        match v {
            Sv::Tag(t) => t.clone(),
            v => TagInfo::from_sv(v).into_ref(),
        }
    }

    /// Build a definition from a Perl hash (or a plain tag name).
    pub fn from_sv(v: &Sv) -> TagInfo {
        let t = TagInfo::default();
        match v {
            Sv::Hash(h) => {
                for (k, v) in h.borrow().iter() {
                    let k = k.to_text();
                    if v.is_undef() { t.set_undef(&k) } else { t.set(&k, v.clone()) }
                }
            }
            Sv::Tag(src) => return (**src).clone(),
            other => t.set_name(other.to_pstr()),
        }
        t
    }

    pub fn into_ref(self) -> TagRef {
        Rc::new(self)
    }
}

impl From<GroupsRef> for Sv {
    fn from(g: GroupsRef) -> Sv {
        g.to_sv()
    }
}

impl From<TagRef> for Sv {
    fn from(t: TagRef) -> Sv {
        Sv::Tag(t)
    }
}
impl From<&TagRef> for Sv {
    fn from(t: &TagRef) -> Sv {
        Sv::Tag(t.clone())
    }
}

/// Dependencies of a Composite tag: a hash of index => name, or a single name.
fn dep_list(v: &Sv) -> Option<Rc<Vec<(usize, PStr)>>> {
    match v {
        Sv::Undef => None,
        Sv::Hash(h) => {
            let mut l: Vec<(usize, PStr)> =
                h.borrow().iter().map(|(k, v)| (Sv::Str(k.clone()).to_int() as usize, v.to_pstr())).collect();
            l.sort_by_key(|x| x.0);
            Some(Rc::new(l))
        }
        // (index is assigned when the tag is added to the Composite table)
        other => Some(Rc::new(vec![(usize::MAX, other.to_pstr())])),
    }
}

fn dep_sv(l: &Option<Rc<Vec<(usize, PStr)>>>) -> Sv {
    let Some(l) = l else { return Sv::Undef };
    match &l[..] {
        [(usize::MAX, name)] => Sv::Str(name.clone()),
        _ => Sv::hash(l.iter().map(|(i, n)| (PStr::from(i.to_string()), Sv::Str(n.clone()))).collect()),
    }
}

/// Build a tag definition: `taginfo! { "Name" => name, "Unknown" => 1 }`.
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
        let mut m = f.debug_map();
        for k in self.keys() {
            let k = k.to_text();
            if k != "Table" {
                m.entry(&k, &self.get(&k));
            }
        }
        m.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_perl_hash_keys() {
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
            assert_eq!(TagId::from(n).to_pstr(), n.to_string());
        }
    }

    /// An attribute may be undefined to disable a default.
    #[test]
    fn undefined_attributes() {
        let mut h = crate::perl::Hv::new();
        h.insert("Name".into(), "Test".into());
        h.insert("PrintConv".into(), Sv::Undef);
        h.insert("Other".into(), Sv::Undef);
        let t = TagInfo::from_sv(&Sv::hash(h)).clone();
        assert!(t.exists("PrintConv") && !t.has("PrintConv") && t.print_conv().is_none());
        assert!(t.exists("Other") && !t.exists("ValueConv") && t.exists("Name"));
        assert_eq!(t.keys().len(), 3);
        t.set("PrintConv", "$val");
        assert_eq!(t.keys().len(), 3);
        assert!(t.has("PrintConv") && t.get("PrintConv").to_text() == "$val");
        t.delete("PrintConv");
        t.delete("Other");
        assert!(!t.exists("PrintConv") && !t.exists("Other"));
        // PrintConv of Nikon tag 0x001d, whose table has a PRINT_CONV
        let t = crate::engine::table::table("Nikon::Main").info(0x1d).unwrap();
        assert!(t.exists("PrintConv") && t.print_conv().is_none());
    }

    #[test]
    fn hex_ids() {
        assert_eq!(TagId::from(254).to_hex(), "0x00fe");
        assert_eq!(TagId::from("012").to_hex(), "0x000c");
        assert!(TagId::from("012").is_digits() && TagId::from(0).is_digits());
        assert!(!TagId::from(-1).is_digits() && !TagId::from("1.0").is_digits() && !TagId::from("").is_digits());
    }

    #[test]
    fn condition_variables() {
        assert!(Expr::new("$$valPt =~ /^x/").uses_value());
        assert!(Expr::new("$count == 3").uses_value());
        assert!(!Expr::new("$$self{Model} =~ /x/ and $counter").uses_value());
    }

    #[test]
    fn attributes_by_name() {
        let t = taginfo! { "Name" => "Test", "Unknown" => 1, "PrintConv" => "$val", "SubIFD" => 2, "Groups" => crate::groups!(2 => "Time") };
        assert_eq!(t.name(), "Test");
        assert_eq!(t.unknown(), 1);
        assert_eq!(t.get("PrintConv").to_text(), "$val");
        assert_eq!(t.int("SubIFD"), 2);
        assert_eq!(t.groups().unwrap().name(2), "Time");
        assert!(t.hidden().is_none());
        t.delete("SubIFD");
        assert!(!t.has("SubIFD"));
        assert_eq!(t.keys().len(), 4);
    }
}
