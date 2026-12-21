// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl scalar values.
//!
//! [`Sv`] is the value type used throughout exifx: raw tag values, converted
//! values, object members and everything handled by the embedded expression
//! evaluator. It keeps Perl's distinctions that ExifTool relies on: integers
//! versus floats (they print differently), undef, and references to scalars
//! (which ExifTool uses to mark binary data), arrays (lists) and hashes
//! (structures).

use super::members::EtPart;
use super::num;
use super::pstr::{Joined, PStr};
use super::symtab::Glob;
use crate::engine::raf::Raf;
use crate::engine::table::Table;
use crate::engine::tag::TagRef;
use crate::engine::EtHandle;
use indexmap::IndexMap;
use std::cell::{Ref, RefCell};
use std::rc::Rc;

/// Storage behind a hash reference. Insertion order is preserved so that output
/// is deterministic where Perl's own hash order would be random.
pub type Hv = IndexMap<PStr, Sv>;

pub type ScalarRef = Rc<RefCell<Sv>>;
pub type ArrayRef = Rc<RefCell<Vec<Sv>>>;
pub type HashRef = Rc<RefCell<Hv>>;

/// A Perl scalar.
#[derive(Clone, Default)]
pub enum Sv {
    #[default]
    Undef,
    /// Integer (IV).
    Int(i64),
    /// Integer above `i64::MAX` (UV). Smaller values always use `Int`.
    Uint(u64),
    /// Floating point (NV).
    Num(f64),
    /// String (PV).
    Str(PStr),
    /// Reference to a scalar. ExifTool returns binary data this way.
    Ref(ScalarRef),
    /// Array reference (list-type values).
    Array(ArrayRef),
    /// Hash reference (structures).
    Hash(HashRef),
    /// Code reference.
    Code(super::CodeRef),
    /// Compiled regular expression (`qr//`).
    Regex(std::sync::Arc<super::regex::Regex>),
    /// `$self`: the ExifTool object that is currently running.
    Et,
    /// Another ExifTool object (an alternate file, or one created by a script).
    EtObj(EtHandle),
    /// A file that is being read (an object of `File::RandomAccess`).
    Raf(Raf),
    /// `$tagInfo` reference.
    Tag(TagRef),
    /// `$tagTablePtr` reference.
    Table(Table),
    /// A hash or array that belongs to the ExifTool object, but isn't stored as one here
    /// (`$$self{TAG_INFO}`).
    EtPart(EtPart),
    /// The same of another object: `$$et{VALUE}`.
    EtObjPart(Rc<(EtHandle, EtPart)>),
    /// An entry of the symbol table (`*FH`), which stands for a file handle.
    Glob(Rc<Glob>),
}

/// The address of these bytes identifies the result of comparisons that are false.
static FALSE: [u8; 6] = *b"\0false";

impl Sv {
    // ---- constructors -------------------------------------------------------

    pub fn str(s: impl Into<PStr>) -> Sv {
        Sv::Str(s.into())
    }

    /// Scalar reference to a byte string: how ExifTool represents binary data.
    pub fn bin(s: impl Into<PStr>) -> Sv {
        Sv::Ref(Rc::new(RefCell::new(Sv::Str(s.into()))))
    }

    /// Reference to an arbitrary scalar (`\$val`).
    pub fn new_ref(v: Sv) -> Sv {
        Sv::Ref(Rc::new(RefCell::new(v)))
    }

    pub fn list(v: Vec<Sv>) -> Sv {
        Sv::Array(Rc::new(RefCell::new(v)))
    }

    pub fn hash(h: Hv) -> Sv {
        Sv::Hash(Rc::new(RefCell::new(h)))
    }

    /// Unsigned integer, normalised so that `Uint` only holds large values.
    pub fn uint(u: u64) -> Sv {
        match i64::try_from(u) {
            Ok(i) => Sv::Int(i),
            Err(_) => Sv::Uint(u),
        }
    }

    /// Perl boolean result: 1 for true, the empty string for false.
    pub fn bool(b: bool) -> Sv {
        if b { Sv::Int(1) } else { Sv::Str(PStr::from_static(&FALSE[..0])) }
    }

    /// Is this the empty string that stands for false? Unlike others, it can be used as a number
    /// without a warning.
    pub fn is_false_string(s: &PStr) -> bool {
        s.is_empty() && s.as_ptr() == FALSE.as_ptr()
    }

    // ---- predicates ---------------------------------------------------------

    pub fn is_undef(&self) -> bool {
        matches!(self, Sv::Undef)
    }

    pub fn is_defined(&self) -> bool {
        !self.is_undef()
    }

    /// Perl truth: undef, "", "0" and 0 are false; everything else is true.
    pub fn truthy(&self) -> bool {
        match self {
            Sv::Undef => false,
            Sv::Int(i) => *i != 0,
            Sv::Uint(u) => *u != 0,
            Sv::Num(n) => *n != 0.0,
            Sv::Str(s) => !(s.is_empty() || s.as_bytes() == b"0"),
            _ => true,
        }
    }

    /// True for any kind of reference (Perl `ref $val`).
    pub fn is_ref(&self) -> bool {
        !matches!(
            self,
            Sv::Undef | Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) | Sv::Str(_) | Sv::Glob(_)
        )
    }

    /// `ref $val eq 'SCALAR'`: binary data. (A reference to another reference is a "REF".)
    pub fn is_scalar_ref(&self) -> bool {
        self.ref_type() == "SCALAR"
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Sv::Array(_))
    }

    pub fn is_hash(&self) -> bool {
        matches!(self, Sv::Hash(_))
    }

    pub fn is_code(&self) -> bool {
        matches!(self, Sv::Code(_))
    }

    /// The result of Perl's `ref` operator ("" for non-references).
    pub fn ref_type(&self) -> &'static str {
        match self {
            Sv::Undef | Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) | Sv::Str(_) | Sv::Glob(_) => "",
            Sv::Ref(r) if matches!(&*r.borrow(), Sv::Glob(_)) => "GLOB",
            Sv::Ref(r) if r.borrow().is_ref() => "REF",
            Sv::Ref(_) => "SCALAR",
            Sv::Array(_) => "ARRAY",
            Sv::Hash(_) | Sv::Tag(_) | Sv::Table(_) | Sv::EtPart(_) | Sv::EtObjPart(_) => "HASH",
            Sv::Code(_) => "CODE",
            Sv::Regex(_) => "Regexp",
            Sv::Et | Sv::EtObj(_) => "Image::ExifTool",
            Sv::Raf(_) => "File::RandomAccess",
        }
    }

    // ---- conversions --------------------------------------------------------

    /// Perl stringification.
    pub fn to_pstr(&self) -> PStr {
        match self {
            Sv::Undef => PStr::EMPTY,
            Sv::Str(s) => s.clone(),
            Sv::Int(i) => PStr::from(num::fmt_int(*i)),
            Sv::Uint(u) => PStr::from(u.to_string()),
            Sv::Num(n) => PStr::from(num::fmt_num(*n)),
            Sv::Regex(r) => r.to_pstr(),
            Sv::Glob(g) => PStr::from([b"*", &g.name[..]].concat()),
            Sv::Et | Sv::EtObj(_) | Sv::Raf(_) => PStr::from(format!("{}=HASH(0x{:x})", self.ref_type(), self.addr())),
            other => PStr::from(format!("{}(0x{:x})", other.ref_type(), other.addr())),
        }
    }

    /// Append the string value to a buffer: `$buff .= $val`.
    pub fn append_to(&self, out: &mut Vec<u8>) {
        use std::io::Write;
        // (writing to a vector can't fail)
        let _ = match self {
            Sv::Undef => Ok(()),
            Sv::Str(s) => out.write_all(s),
            Sv::Int(i) => write!(out, "{i}"),
            Sv::Uint(u) => write!(out, "{u}"),
            other => out.write_all(&other.to_pstr()),
        };
    }

    /// The same for a string that can have characters in UTF-8.
    pub fn add_to(&self, out: &mut Joined) {
        match self {
            Sv::Str(s) => out.push(s),
            Sv::Undef | Sv::Int(_) | Sv::Uint(_) => self.append_to(out.ascii()),
            other => out.push(&other.to_pstr()),
        }
    }

    /// `join($sep, @$items)`
    pub fn join<'a>(sep: impl AsRef<[u8]>, items: impl IntoIterator<Item = &'a Sv>) -> PStr {
        let mut out = Joined::default();
        for (i, v) in items.into_iter().enumerate() {
            if i > 0 {
                out.push_bytes(sep.as_ref());
            }
            v.add_to(&mut out);
        }
        out.finish()
    }

    /// Stringification as lossy UTF-8 text, for messages and names.
    pub fn to_text(&self) -> String {
        self.to_pstr().to_text().into_owned()
    }

    /// Numeric value (Perl `$val + 0`), parsing the leading number of a string.
    pub fn to_num(&self) -> f64 {
        match self {
            Sv::Int(i) => *i as f64,
            Sv::Uint(u) => *u as f64,
            Sv::Num(n) => *n,
            Sv::Str(s) => num::atof(s),
            _ => self.ref_number() as f64,
        }
    }

    /// Integer value (Perl `int($val)` as used for sizes, offsets and bit
    /// operations). Truncates toward zero and saturates at the i64 limits.
    pub fn to_int(&self) -> i64 {
        match self {
            Sv::Int(i) => *i,
            Sv::Uint(u) => *u as i64,
            Sv::Num(n) => *n as i64,
            _ => num::to_iv(self),
        }
    }

    /// Numeric form keeping the integer/float distinction: `Int`, `Uint` or `Num`.
    pub fn numify(&self) -> Sv {
        match self {
            Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) => self.clone(),
            Sv::Undef => Sv::Int(0),
            Sv::Str(s) => num::parse_num(s.as_bytes()),
            other => Sv::Int(other.ref_number() as i64),
        }
    }

    /// Address used for reference identity.
    pub fn addr(&self) -> usize {
        match self {
            Sv::Ref(r) => Rc::as_ptr(r) as *const u8 as usize,
            Sv::Array(r) => Rc::as_ptr(r) as *const u8 as usize,
            Sv::Hash(r) => Rc::as_ptr(r) as *const u8 as usize,
            Sv::Code(c) => c.addr(),
            Sv::Regex(r) => std::sync::Arc::as_ptr(r) as *const u8 as usize,
            Sv::EtObj(h) => h.addr(),
            Sv::EtObjPart(p) => Rc::as_ptr(p) as *const u8 as usize,
            Sv::Raf(r) => r.addr(),
            Sv::Tag(t) => crate::engine::addr(t),
            Sv::Table(t) => t.addr(),
            Sv::Glob(g) => Rc::as_ptr(g) as *const u8 as usize,
            _ => 0,
        }
    }

    /// The number of a reference, which is its address. (A glob isn't a reference, but like a string.)
    pub fn ref_number(&self) -> usize {
        if matches!(self, Sv::Glob(_)) { 0 } else { self.addr() }
    }

    // ---- access to contents -------------------------------------------------

    /// The string of a plain string scalar (no conversion).
    pub fn as_pstr(&self) -> Option<&PStr> {
        match self {
            Sv::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The bytes behind a scalar reference (`$$val`), or the string value itself
    /// if this isn't a reference.
    pub fn data(&self) -> PStr {
        match self {
            Sv::Ref(r) => r.borrow().to_pstr(),
            other => other.to_pstr(),
        }
    }

    /// Is this a reference to nothing? That's the value of binary data that couldn't be read.
    pub fn is_unreadable(&self) -> bool {
        matches!(self, Sv::Ref(r) if r.borrow().is_undef())
    }

    /// `length($$val)` as part of a text: empty, with a warning, if the data couldn't be read.
    pub fn data_len(&self) -> String {
        if self.is_unreadable() {
            super::num::warn_undef("concatenation (.) or string");
            return String::new();
        }
        self.data().len().to_string()
    }

    /// Borrow the items of an array reference.
    pub fn as_list(&self) -> Option<Ref<'_, Vec<Sv>>> {
        match self {
            Sv::Array(a) => Some(a.borrow()),
            _ => None,
        }
    }

    /// Borrow the contents of a hash reference.
    pub fn as_hash(&self) -> Option<Ref<'_, Hv>> {
        match self {
            Sv::Hash(h) => Some(h.borrow()),
            _ => None,
        }
    }

    /// `$$val{key}`: undef if this isn't a hash or the key doesn't exist.
    pub fn get(&self, key: &str) -> Sv {
        match self {
            Sv::Hash(h) => h.borrow().get(key.as_bytes()).cloned().unwrap_or_default(),
            _ => Sv::Undef,
        }
    }

    /// `$$val[i]`: undef if this isn't an array or the item doesn't exist.
    pub fn at(&self, i: usize) -> Sv {
        match self {
            Sv::Array(a) => a.borrow().get(i).cloned().unwrap_or_default(),
            _ => Sv::Undef,
        }
    }

    /// Append to a list held in this scalar, turning it into an array first if it
    /// is undefined (Perl autovivification for `push @$val, $item`).
    pub fn push(&mut self, item: Sv) {
        if self.is_undef() {
            *self = Sv::list(Vec::new());
        }
        if let Sv::Array(a) = self {
            a.borrow_mut().push(item);
        }
    }

    /// `$a eq $b`
    pub fn str_eq(&self, other: impl AsRef<[u8]>) -> bool {
        match self {
            Sv::Str(s) => s.as_bytes() == other.as_ref(),
            _ => self.to_pstr().as_bytes() == other.as_ref(),
        }
    }

    /// `$a == $b`
    pub fn num_eq(&self, other: &Sv) -> bool {
        num::cmp(self, other) == Some(std::cmp::Ordering::Equal)
    }

    /// Replace undef with the given default (`defined $a ? $a : $b`).
    pub fn or(self, default: impl Into<Sv>) -> Sv {
        if self.is_undef() { default.into() } else { self }
    }

    /// `Some(self)` when defined.
    pub fn defined(self) -> Option<Sv> {
        if self.is_undef() { None } else { Some(self) }
    }

    /// Independent deep copy of nested lists and structures.
    pub fn deep_clone(&self) -> Sv {
        match self {
            Sv::Ref(r) => Sv::new_ref(r.borrow().deep_clone()),
            Sv::Array(a) => Sv::list(a.borrow().iter().map(Sv::deep_clone).collect()),
            Sv::Hash(h) => Sv::hash(
                h.borrow()
                    .iter()
                    .map(|(k, v)| (k.clone(), v.deep_clone()))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

/// The value as it is shown to users: the items of lists are separated by commas, and only the
/// size of binary data is given. (This isn't the string that Perl makes from the value: see
/// [`Sv::to_pstr`].)
impl std::fmt::Display for Sv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Sv::Array(a) => {
                for (i, v) in a.borrow().iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{v}")?;
                }
                Ok(())
            }
            Sv::Hash(h) => {
                f.write_str("{")?;
                for (i, (k, v)) in h.borrow().iter().filter(|(k, _)| *k != "_ordered_keys_").enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    match v {
                        Sv::Array(_) => write!(f, "{k}=[{v}]")?,
                        _ => write!(f, "{k}={v}")?,
                    }
                }
                f.write_str("}")
            }
            // (some values are only descriptions of binary data)
            Sv::Ref(r) => match r.borrow().to_pstr() {
                s if s.starts_with(b"Binary data") => write!(f, "({s})"),
                s => write!(f, "(Binary data {} bytes)", s.len()),
            },
            v => std::fmt::Display::fmt(&v.to_pstr(), f),
        }
    }
}

impl std::fmt::Debug for Sv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Sv::Undef => f.write_str("undef"),
            Sv::Int(i) => write!(f, "{i}"),
            Sv::Uint(u) => write!(f, "{u}"),
            Sv::Num(n) => write!(f, "{n:?}"),
            Sv::Str(s) => write!(f, "{s:?}"),
            Sv::Ref(r) => write!(f, "\\{:?}", r.borrow()),
            Sv::Array(a) => f.debug_list().entries(a.borrow().iter()).finish(),
            Sv::Hash(h) => f.debug_map().entries(h.borrow().iter()).finish(),
            Sv::Tag(t) => write!(f, "tagInfo({})", t.name()),
            Sv::Table(t) => write!(f, "table({})", t.short_name()),
            other => write!(f, "{}(0x{:x})", other.ref_type(), other.addr()),
        }
    }
}

macro_rules! from_int {
    ($($t:ty),*) => { $(impl From<$t> for Sv { fn from(v: $t) -> Sv { Sv::Int(v as i64) } })* };
}
from_int!(i8, i16, i32, i64, u8, u16, u32);

impl From<u64> for Sv {
    fn from(v: u64) -> Sv {
        Sv::uint(v)
    }
}
impl From<usize> for Sv {
    fn from(v: usize) -> Sv {
        Sv::uint(v as u64)
    }
}
impl From<f32> for Sv {
    fn from(v: f32) -> Sv {
        Sv::Num(v as f64)
    }
}
impl From<f64> for Sv {
    fn from(v: f64) -> Sv {
        Sv::Num(v)
    }
}
impl From<PStr> for Sv {
    fn from(v: PStr) -> Sv {
        Sv::Str(v)
    }
}
impl From<&PStr> for Sv {
    fn from(v: &PStr) -> Sv {
        Sv::Str(v.clone())
    }
}
impl From<&Sv> for Sv {
    fn from(v: &Sv) -> Sv {
        v.clone()
    }
}
impl From<Vec<u8>> for Sv {
    fn from(v: Vec<u8>) -> Sv {
        Sv::Str(v.into())
    }
}
impl From<String> for Sv {
    fn from(v: String) -> Sv {
        Sv::Str(v.into())
    }
}
impl From<&String> for Sv {
    fn from(s: &String) -> Sv {
        Sv::Str(s.into())
    }
}
impl From<&str> for Sv {
    fn from(v: &str) -> Sv {
        Sv::Str(v.into())
    }
}
impl From<&[u8]> for Sv {
    fn from(v: &[u8]) -> Sv {
        Sv::Str(v.into())
    }
}
impl From<Vec<Sv>> for Sv {
    fn from(v: Vec<Sv>) -> Sv {
        Sv::list(v)
    }
}
impl<T: Into<Sv>> From<Option<T>> for Sv {
    fn from(v: Option<T>) -> Sv {
        v.map_or(Sv::Undef, Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_and_strings() {
        assert_eq!(Sv::bin("x").ref_type(), "SCALAR");
        assert_eq!(Sv::new_ref(Sv::Undef).ref_type(), "SCALAR");
        assert_eq!(Sv::new_ref(Sv::list(vec![])).ref_type(), "REF");
        assert_eq!(Sv::new_ref(Sv::bin("x")).ref_type(), "REF");
        assert!(Sv::list(vec![]).to_text().starts_with("ARRAY(0x"));
        assert!(Sv::Et.to_text().starts_with("Image::ExifTool=HASH(0x"));
        for (v, truth) in [
            (Sv::Undef, false),
            (Sv::from(""), false),
            (Sv::from("0"), false),
            (Sv::from("0.0"), true),
            (Sv::from("00"), true),
            (Sv::from(" "), true),
            (Sv::Num(-0.0), false),
            (Sv::Num(f64::NAN), true),
            (Sv::bin(""), true),
        ] {
            assert_eq!(v.truthy(), truth, "{v:?}");
        }
    }

    /// The flag of strings mustn't make values larger.
    #[test]
    fn size() {
        assert_eq!(size_of::<Sv>(), 40);
    }

    #[test]
    fn joining() {
        let l = [Sv::Int(-1), Sv::Uint(u64::MAX), Sv::Num(0.1), Sv::Undef, Sv::from("x")];
        assert_eq!(Sv::join(" ", &l), "-1 18446744073709551615 0.1  x");
        assert_eq!(Sv::join(", ", &[]), "");
    }
}
