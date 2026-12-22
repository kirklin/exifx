// SPDX-License-Identifier: GPL-3.0-or-later
//! The values of tags.
//!
//! [`Value`] is the value type used throughout exifx: raw tag values, converted values, and what is
//! remembered while a file is read. It keeps the distinctions that ExifTool relies on: integers
//! versus floats (they are written differently), nothing, and references to other values, which mark
//! binary data. A value may also be a list or a structure.

use super::num;
use super::string::{Joined, Str};
use indexmap::IndexMap;
use std::cell::{Ref, RefCell};
use std::rc::Rc;

/// The contents of a structure. Insertion order is preserved so that output is deterministic where
/// that of ExifTool is random.
pub type Hv = IndexMap<Str, Value>;

pub type ScalarRef = Rc<RefCell<Value>>;
pub type ArrayRef = Rc<RefCell<Vec<Value>>>;
pub type HashRef = Rc<RefCell<Hv>>;

/// The address of a value that is shared, which identifies it.
pub fn address<T>(r: &Rc<RefCell<T>>) -> usize {
    Rc::as_ptr(r).cast::<u8>() as usize
}

/// A value.
#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Undef,
    Int(i64),
    /// Integer above `i64::MAX`. Smaller values always use `Int`.
    Uint(u64),
    Num(f64),
    Str(Str),
    /// Reference to another value. Binary data is returned this way.
    Ref(ScalarRef),
    /// List
    Array(ArrayRef),
    /// Structure
    Hash(HashRef),
}

/// The address of these bytes identifies the result of comparisons that are false.
static FALSE: [u8; 6] = *b"\0false";

impl Value {
    // ---- constructors -------------------------------------------------------

    pub fn str(s: impl Into<Str>) -> Value {
        Value::Str(s.into())
    }

    /// Scalar reference to a byte string: how ExifTool represents binary data.
    pub fn bin(s: impl Into<Str>) -> Value {
        Value::Ref(Rc::new(RefCell::new(Value::Str(s.into()))))
    }

    /// Reference to an arbitrary scalar (`\$val`).
    pub fn new_ref(v: Value) -> Value {
        Value::Ref(Rc::new(RefCell::new(v)))
    }

    pub fn list(v: Vec<Value>) -> Value {
        Value::Array(Rc::new(RefCell::new(v)))
    }

    pub fn hash(h: Hv) -> Value {
        Value::Hash(Rc::new(RefCell::new(h)))
    }

    /// Unsigned integer, normalised so that `Uint` only holds large values.
    pub fn uint(u: u64) -> Value {
        match i64::try_from(u) {
            Ok(i) => Value::Int(i),
            Err(_) => Value::Uint(u),
        }
    }

    /// Perl boolean result: 1 for true, the empty string for false.
    pub fn bool(b: bool) -> Value {
        if b { Value::Int(1) } else { Value::Str(Str::from_static(&FALSE[..0])) }
    }

    /// Is this the empty string that stands for false? Unlike others, it can be used as a number
    /// without a warning.
    pub fn is_false_string(s: &Str) -> bool {
        s.is_empty() && s.as_ptr() == FALSE.as_ptr()
    }

    // ---- predicates ---------------------------------------------------------

    pub fn is_undef(&self) -> bool {
        matches!(self, Value::Undef)
    }

    pub fn is_defined(&self) -> bool {
        !self.is_undef()
    }

    /// Is the value true? Undefined values, "", "0" and 0 are false; everything else is true.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Undef => false,
            Value::Int(i) => *i != 0,
            Value::Uint(u) => *u != 0,
            Value::Num(n) => *n != 0.0,
            Value::Str(s) => !(s.is_empty() || s.as_bytes() == b"0"),
            _ => true,
        }
    }

    /// True for any kind of reference (Perl `ref $val`).
    pub fn is_ref(&self) -> bool {
        matches!(self, Value::Ref(_) | Value::Array(_) | Value::Hash(_))
    }

    /// `ref $val eq 'SCALAR'`: binary data. (A reference to another reference is a "REF".)
    pub fn is_scalar_ref(&self) -> bool {
        self.ref_type() == "SCALAR"
    }

    pub fn is_array(&self) -> bool {
        matches!(self, Value::Array(_))
    }

    pub fn is_hash(&self) -> bool {
        matches!(self, Value::Hash(_))
    }

    /// The result of Perl's `ref` operator ("" for non-references).
    pub fn ref_type(&self) -> &'static str {
        match self {
            Value::Undef | Value::Int(_) | Value::Uint(_) | Value::Num(_) | Value::Str(_) => "",
            Value::Ref(r) if r.borrow().is_ref() => "REF",
            Value::Ref(_) => "SCALAR",
            Value::Array(_) => "ARRAY",
            Value::Hash(_) => "HASH",
        }
    }

    // ---- conversions --------------------------------------------------------

    /// Perl stringification.
    pub fn to_str(&self) -> Str {
        match self {
            Value::Undef => Str::EMPTY,
            Value::Str(s) => s.clone(),
            Value::Int(i) => Str::from(num::fmt_int(*i)),
            Value::Uint(u) => Str::from(u.to_string()),
            Value::Num(n) => Str::from(num::fmt_num(*n)),
            other => Str::from(format!("{}(0x{:x})", other.ref_type(), other.addr())),
        }
    }

    /// Append the string value to a buffer: `$buff .= $val`.
    pub fn append_to(&self, out: &mut Vec<u8>) {
        use std::io::Write;
        // (writing to a vector can't fail)
        let _ = match self {
            Value::Undef => Ok(()),
            Value::Str(s) => out.write_all(s),
            Value::Int(i) => write!(out, "{i}"),
            Value::Uint(u) => write!(out, "{u}"),
            other => out.write_all(&other.to_str()),
        };
    }

    /// The same for a string that can have characters in UTF-8.
    pub fn add_to(&self, out: &mut Joined) {
        match self {
            Value::Str(s) => out.push(s),
            Value::Undef | Value::Int(_) | Value::Uint(_) => self.append_to(out.ascii()),
            other => out.push(&other.to_str()),
        }
    }

    /// `join($sep, @$items)`
    pub fn join<'a>(sep: impl AsRef<[u8]>, items: impl IntoIterator<Item = &'a Value>) -> Str {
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
        self.to_str().to_text().into_owned()
    }

    /// Numeric value (Perl `$val + 0`), parsing the leading number of a string.
    pub fn to_num(&self) -> f64 {
        match self {
            Value::Int(i) => *i as f64,
            Value::Uint(u) => *u as f64,
            Value::Num(n) => *n,
            Value::Str(s) => num::atof(s),
            _ => self.addr() as f64,
        }
    }

    /// Integer value (Perl `int($val)` as used for sizes, offsets and bit
    /// operations). Truncates toward zero and saturates at the i64 limits.
    pub fn to_int(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            Value::Uint(u) => *u as i64,
            Value::Num(n) => *n as i64,
            _ => num::to_iv(self),
        }
    }

    /// Numeric form keeping the integer/float distinction: `Int`, `Uint` or `Num`.
    pub fn numify(&self) -> Value {
        match self {
            Value::Int(_) | Value::Uint(_) | Value::Num(_) => self.clone(),
            Value::Undef => Value::Int(0),
            Value::Str(s) => num::parse_num(s.as_bytes()),
            other => Value::Int(other.addr() as i64),
        }
    }

    /// Address used for reference identity.
    pub fn addr(&self) -> usize {
        match self {
            Value::Ref(r) => address(r),
            Value::Array(r) => address(r),
            Value::Hash(r) => address(r),
            _ => 0,
        }
    }

    // ---- access to contents -------------------------------------------------

    /// The string of a plain string scalar (no conversion).
    pub fn as_pstr(&self) -> Option<&Str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The bytes behind a scalar reference, or the string value itself
    /// if this isn't a reference.
    pub fn data(&self) -> Str {
        match self {
            Value::Ref(r) => r.borrow().to_str(),
            other => other.to_str(),
        }
    }

    /// Is this a reference to nothing? That's the value of binary data that couldn't be read.
    pub fn is_unreadable(&self) -> bool {
        matches!(self, Value::Ref(r) if r.borrow().is_undef())
    }

    /// Length of the referenced data as part of a text: empty, with a warning, if the data couldn't be read.
    pub fn data_len(&self) -> String {
        if self.is_unreadable() {
            super::num::warn_undef("concatenation (.) or string");
            return String::new();
        }
        self.data().len().to_string()
    }

    /// Borrow the items of an array reference.
    pub fn as_list(&self) -> Option<Ref<'_, Vec<Value>>> {
        match self {
            Value::Array(a) => Some(a.borrow()),
            _ => None,
        }
    }

    /// Borrow the contents of a hash reference.
    pub fn as_hash(&self) -> Option<Ref<'_, Hv>> {
        match self {
            Value::Hash(h) => Some(h.borrow()),
            _ => None,
        }
    }

    /// The value for a key: undefined if this isn't a hash or the key doesn't exist.
    pub fn get(&self, key: &str) -> Value {
        match self {
            Value::Hash(h) => h.borrow().get(key.as_bytes()).cloned().unwrap_or_default(),
            _ => Value::Undef,
        }
    }

    /// An item of a list: undefined if this isn't an array or the item doesn't exist.
    pub fn at(&self, i: usize) -> Value {
        match self {
            Value::Array(a) => a.borrow().get(i).cloned().unwrap_or_default(),
            _ => Value::Undef,
        }
    }

    /// Append to a list held in this scalar, turning it into an array first if it
    /// is undefined (Perl autovivification for `push @$val, $item`).
    pub fn push(&mut self, item: Value) {
        if self.is_undef() {
            *self = Value::list(Vec::new());
        }
        if let Value::Array(a) = self {
            a.borrow_mut().push(item);
        }
    }

    /// `$a eq $b`
    pub fn str_eq(&self, other: impl AsRef<[u8]>) -> bool {
        match self {
            Value::Str(s) => s.as_bytes() == other.as_ref(),
            _ => self.to_str().as_bytes() == other.as_ref(),
        }
    }

    /// `$a == $b`
    pub fn num_eq(&self, other: &Value) -> bool {
        num::cmp(self, other) == Some(std::cmp::Ordering::Equal)
    }

    /// The value, or this one if it is undefined.
    pub fn or(self, default: impl Into<Value>) -> Value {
        if self.is_undef() { default.into() } else { self }
    }

    /// `Some(self)` when defined.
    pub fn defined(self) -> Option<Value> {
        if self.is_undef() { None } else { Some(self) }
    }

    /// Independent deep copy of nested lists and structures.
    pub fn deep_clone(&self) -> Value {
        match self {
            Value::Ref(r) => Value::new_ref(r.borrow().deep_clone()),
            Value::Array(a) => Value::list(a.borrow().iter().map(Value::deep_clone).collect()),
            Value::Hash(h) => Value::hash(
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
/// [`Value::to_str`].)
impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Array(a) => {
                for (i, v) in a.borrow().iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{v}")?;
                }
                Ok(())
            }
            Value::Hash(h) => {
                f.write_str("{")?;
                for (i, (k, v)) in h.borrow().iter().filter(|(k, _)| *k != "_ordered_keys_").enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    match v {
                        Value::Array(_) => write!(f, "{k}=[{v}]")?,
                        _ => write!(f, "{k}={v}")?,
                    }
                }
                f.write_str("}")
            }
            // (some values are only descriptions of binary data)
            Value::Ref(r) => match r.borrow().to_str() {
                s if s.starts_with(b"Binary data") => write!(f, "({s})"),
                s => write!(f, "(Binary data {} bytes)", s.len()),
            },
            v => std::fmt::Display::fmt(&v.to_str(), f),
        }
    }
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Undef => f.write_str("undef"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Uint(u) => write!(f, "{u}"),
            Value::Num(n) => write!(f, "{n:?}"),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Ref(r) => write!(f, "\\{:?}", r.borrow()),
            Value::Array(a) => f.debug_list().entries(a.borrow().iter()).finish(),
            Value::Hash(h) => f.debug_map().entries(h.borrow().iter()).finish(),
        }
    }
}

macro_rules! from_int {
    ($($t:ty),*) => { $(impl From<$t> for Value { fn from(v: $t) -> Value { Value::Int(v as i64) } })* };
}
from_int!(i8, i16, i32, i64, u8, u16, u32);

impl From<u64> for Value {
    fn from(v: u64) -> Value {
        Value::uint(v)
    }
}
impl From<usize> for Value {
    fn from(v: usize) -> Value {
        Value::uint(v as u64)
    }
}
impl From<f32> for Value {
    fn from(v: f32) -> Value {
        Value::Num(v as f64)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Value {
        Value::Num(v)
    }
}
impl From<Str> for Value {
    fn from(v: Str) -> Value {
        Value::Str(v)
    }
}
impl From<&Str> for Value {
    fn from(v: &Str) -> Value {
        Value::Str(v.clone())
    }
}
impl From<&Value> for Value {
    fn from(v: &Value) -> Value {
        v.clone()
    }
}
/// The value as a text.
impl From<Value> for Str {
    fn from(v: Value) -> Str {
        match v {
            Value::Str(s) => s,
            v => v.to_str(),
        }
    }
}
impl From<&Value> for Str {
    fn from(v: &Value) -> Str {
        v.to_str()
    }
}
impl From<Vec<u8>> for Value {
    fn from(v: Vec<u8>) -> Value {
        Value::Str(v.into())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Value {
        Value::Str(v.into())
    }
}
impl From<&String> for Value {
    fn from(s: &String) -> Value {
        Value::Str(s.into())
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Value {
        Value::Str(v.into())
    }
}
impl From<&[u8]> for Value {
    fn from(v: &[u8]) -> Value {
        Value::Str(v.into())
    }
}
impl From<Vec<Value>> for Value {
    fn from(v: Vec<Value>) -> Value {
        Value::list(v)
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Value {
        v.map_or(Value::Undef, Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_and_strings() {
        assert_eq!(Value::bin("x").ref_type(), "SCALAR");
        assert_eq!(Value::new_ref(Value::Undef).ref_type(), "SCALAR");
        assert_eq!(Value::new_ref(Value::list(vec![])).ref_type(), "REF");
        assert_eq!(Value::new_ref(Value::bin("x")).ref_type(), "REF");
        assert!(Value::list(vec![]).to_text().starts_with("ARRAY(0x"));
        for (v, truth) in [
            (Value::Undef, false),
            (Value::from(""), false),
            (Value::from("0"), false),
            (Value::from("0.0"), true),
            (Value::from("00"), true),
            (Value::from(" "), true),
            (Value::Num(-0.0), false),
            (Value::Num(f64::NAN), true),
            (Value::bin(""), true),
        ] {
            assert_eq!(v.truthy(), truth, "{v:?}");
        }
    }

    /// The flag of strings mustn't make values larger.
    #[test]
    fn size() {
        assert_eq!(size_of::<Value>(), 40);
    }

    #[test]
    fn joining() {
        let l = [Value::Int(-1), Value::Uint(u64::MAX), Value::Num(0.1), Value::Undef, Value::from("x")];
        assert_eq!(Value::join(" ", &l), "-1 18446744073709551615 0.1  x");
        assert_eq!(Value::join(", ", &[]), "");
    }
}
