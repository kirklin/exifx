// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only access to the static data of ExifTool: tag tables, lookups and
//! constants extracted from the Perl modules (see `tools/extract.pl`).
//!
//! Data is addressed by the name of the Perl variable: `Image::ExifTool::X::name`
//! for package variables or `X.pm/name` for file-scope lexicals, preceded by `@`
//! for arrays and `$` for scalars. A [`Node`] is a position in the embedded data;
//! reading one costs nothing until its contents are used.
//!
//! ```
//! use exifx::pdata;
//! let lens = pdata!("Image::ExifTool::Canon::canonLensTypes");
//! assert_eq!(lens.lookup("1").unwrap().text(), "Canon EF 50mm f/1.8");
//! ```

use crate::perl::{CodeRef, Hv, PStr, Sv};
use rustc_hash::FxHashMap;
use std::cell::RefCell;

/// (aligned so that the words can be read efficiently)
#[repr(align(8))]
struct Aligned<T: ?Sized>(T);

static BLOB: &Aligned<[u8]> = &Aligned(*include_bytes!(concat!(env!("OUT_DIR"), "/data.bin")));

fn blob() -> &'static [u8] {
    &BLOB.0
}

fn word(at: usize) -> u32 {
    match blob().get(at..at + 4) {
        Some(b) => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        None => 0,
    }
}

fn string(at: u32) -> &'static [u8] {
    let at = at as usize;
    let n = word(at) as usize;
    blob().get(at + 4..at + 4 + n).unwrap_or(&[])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Undef,
    Int,
    /// Integer above `i64::MAX`.
    Uint,
    Num,
    Str,
    List,
    Hash,
    /// Reference to a named subroutine.
    Code,
    /// Source of an anonymous subroutine.
    Sub,
    /// Reference to a scalar.
    Scalar,
    /// File handle.
    Glob,
}

/// A value in the static data.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Node(u32);

impl Node {
    /// Find a variable by name.
    pub fn root(name: &str) -> Option<Node> {
        let (n, start) = (word(4) as usize, word(8) as usize);
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match string(word(start + mid * 8)).cmp(name.as_bytes()) {
                std::cmp::Ordering::Equal => return Some(Node(word(start + mid * 8 + 4))),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }

    /// Names and values of all variables, in order of name.
    pub fn roots() -> impl Iterator<Item = (&'static str, Node)> {
        let (n, start) = (word(4) as usize, word(8) as usize);
        (0..n).map(move |i| {
            let name = std::str::from_utf8(string(word(start + i * 8))).unwrap_or("");
            (name, Node(word(start + i * 8 + 4)))
        })
    }

    fn head(self) -> u32 {
        word(self.0 as usize)
    }

    fn arg(self, i: usize) -> u32 {
        word(self.0 as usize + 4 + i * 4)
    }

    pub fn kind(self) -> Kind {
        match self.head() & 15 {
            1 => Kind::Int,
            2 => Kind::Num,
            3 => Kind::Str,
            4 => Kind::List,
            5 => Kind::Hash,
            6 => Kind::Code,
            7 => Kind::Sub,
            8 => Kind::Scalar,
            9 => Kind::Glob,
            10 => Kind::Uint,
            _ => Kind::Undef,
        }
    }

    /// Number of items in a list or entries in a hash.
    pub fn len(self) -> usize {
        match self.kind() {
            Kind::List | Kind::Hash => (self.head() >> 4) as usize,
            _ => 0,
        }
    }

    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Is this true in a condition?
    pub fn truthy(self) -> bool {
        match self.kind() {
            Kind::Undef => false,
            Kind::Int | Kind::Uint => self.bits() != 0,
            Kind::Num => self.to_num() != 0.0,
            Kind::Str => !matches!(self.bytes(), b"" | b"0"),
            _ => true,
        }
    }

    /// Bytes of a string (or the name of a subroutine or file handle).
    pub fn bytes(self) -> &'static [u8] {
        match self.kind() {
            Kind::Str | Kind::Code | Kind::Sub | Kind::Glob => string(self.arg(0)),
            _ => &[],
        }
    }

    /// Text of a string. Returns "" if it isn't valid UTF-8.
    pub fn text(self) -> &'static str {
        std::str::from_utf8(self.bytes()).unwrap_or("")
    }

    /// The bits of a number.
    fn bits(self) -> u64 {
        u64::from(self.arg(0)) | u64::from(self.arg(1)) << 32
    }

    pub fn to_int(self) -> i64 {
        match self.kind() {
            Kind::Int => self.bits() as i64,
            _ => self.to_sv().to_int(),
        }
    }

    pub fn to_num(self) -> f64 {
        match self.kind() {
            Kind::Num => f64::from_bits(self.bits()),
            _ => self.to_sv().to_num(),
        }
    }

    pub fn to_pstr(self) -> PStr {
        match self.kind() {
            Kind::Str => PStr::from_static(self.bytes()),
            _ => self.to_sv().to_pstr(),
        }
    }

    /// The value that a scalar reference refers to.
    pub fn target(self) -> Option<Node> {
        (self.kind() == Kind::Scalar).then(|| Node(self.arg(0)))
    }

    /// Item of a list.
    pub fn at(self, i: usize) -> Option<Node> {
        (self.kind() == Kind::List && i < self.len()).then(|| Node(self.arg(i)))
    }

    /// Items of a list.
    pub fn items(self) -> impl ExactSizeIterator<Item = Node> {
        let n = if self.kind() == Kind::List { self.len() } else { 0 };
        (0..n).map(move |i| Node(self.arg(i)))
    }

    /// Keys and values of a hash (integers in numerical order, then strings).
    pub fn iter(self) -> impl ExactSizeIterator<Item = (&'static [u8], Node)> {
        let n = if self.kind() == Kind::Hash { self.len() } else { 0 };
        (0..n).map(move |i| (string(self.arg(i * 2)), Node(self.arg(i * 2 + 1))))
    }

    /// Value for a key of a hash.
    pub fn lookup(self, key: impl AsRef<[u8]>) -> Option<Node> {
        if self.kind() != Kind::Hash {
            return None;
        }
        let key = key.as_ref();
        let n = self.len();
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let i = self.arg(n * 2 + mid) as usize;
            match string(self.arg(i * 2)).cmp(key) {
                std::cmp::Ordering::Equal => return Some(Node(self.arg(i * 2 + 1))),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }

    /// Value for an integer key of a hash.
    pub fn lookup_int(self, key: i64) -> Option<Node> {
        self.lookup(key.to_string())
    }

    pub fn contains(self, key: impl AsRef<[u8]>) -> bool {
        self.lookup(key).is_some()
    }

    /// Convert to a Perl value. Lists and hashes that are the same reference in
    /// the Perl modules are the same reference here.
    pub fn to_sv(self) -> Sv {
        thread_local!(static SHARED: RefCell<FxHashMap<Node, Sv>> = RefCell::default());
        match self.kind() {
            Kind::Undef => Sv::Undef,
            Kind::Int => Sv::Int(self.to_int()),
            Kind::Uint => Sv::Uint(self.bits()),
            Kind::Num => Sv::Num(self.to_num()),
            Kind::Str => Sv::Str(PStr::from_static(self.bytes())),
            Kind::Code => Sv::Code(crate::engine::registry::find_code(self.text())),
            Kind::Sub => Sv::Code(CodeRef::Perl(crate::perl::eval::PerlSub::from_source(self.bytes()))),
            Kind::Glob => Sv::Str(PStr::from_static(self.bytes())),
            Kind::Scalar => Sv::new_ref(Node(self.arg(0)).to_sv()),
            Kind::List | Kind::Hash => {
                if let Some(v) = SHARED.with(|s| s.borrow().get(&self).cloned()) {
                    return v;
                }
                // (entered before the contents are converted, as they may refer back to it)
                if self.kind() == Kind::List {
                    let v = Sv::list(Vec::new());
                    SHARED.with(|s| s.borrow_mut().insert(self, v.clone()));
                    let items: Vec<Sv> = self.items().map(Node::to_sv).collect();
                    if let Sv::Array(a) = &v {
                        *a.borrow_mut() = items;
                    }
                    v
                } else {
                    let v = Sv::hash(Hv::new());
                    SHARED.with(|s| s.borrow_mut().insert(self, v.clone()));
                    let items: Hv = self.iter().map(|(k, x)| (PStr::from_static(k), x.to_sv())).collect();
                    if let Sv::Hash(h) = &v {
                        *h.borrow_mut() = items;
                    }
                    v
                }
            }
        }
    }
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind() {
            Kind::Undef => f.write_str("undef"),
            Kind::Int => write!(f, "{}", self.to_int()),
            Kind::Uint => write!(f, "{}", self.bits()),
            Kind::Num => write!(f, "{}", self.to_num()),
            Kind::Str => write!(f, "{:?}", String::from_utf8_lossy(self.bytes())),
            Kind::List => f.debug_list().entries(self.items()).finish(),
            Kind::Hash => f.debug_map().entries(self.iter().map(|(k, v)| (String::from_utf8_lossy(k), v))).finish(),
            Kind::Code => write!(f, "\\&{}", self.text()),
            Kind::Sub => f.write_str("sub {...}"),
            Kind::Scalar => write!(f, "\\{:?}", Node(self.arg(0))),
            Kind::Glob => write!(f, "\\*{}", self.text()),
        }
    }
}

/// Static data by the name of its Perl variable, looked up once.
#[macro_export]
macro_rules! pdata {
    ($name:literal) => {{
        static NODE: ::std::sync::OnceLock<$crate::data::Node> = ::std::sync::OnceLock::new();
        *NODE.get_or_init(|| {
            $crate::data::Node::root($name).unwrap_or_else(|| panic!(concat!("no static data named ", $name)))
        })
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        let limits = |t| pdata!("Writer.pl/intRange").lookup(t).unwrap();
        assert_eq!(limits("int64s").at(0).unwrap().to_sv().to_text(), "-9223372036854775808");
        assert_eq!(limits("int64u").at(1).unwrap().to_sv().to_text(), "18446744073709551615");
        assert_eq!(limits("int64u").at(1).unwrap().kind(), Kind::Uint);
        assert_eq!(pdata!("$Protobuf.pm/int64sMin").to_sv().to_text(), "18446744069414584320");
    }

    /// `pdata!` fails when it is used with a wrong name, which other tests may not notice.
    #[test]
    fn all_names_in_the_source_exist() {
        fn check(dir: &std::path::Path, missing: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    check(&path, missing);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let names = text.split("pdata!(\"").skip(1).filter_map(|s| s.split_once("\")")).map(|(name, _)| name);
                    let unknown = names.filter(|n| !n.contains(['"', '\n']) && Node::root(n).is_none());
                    missing.extend(unknown.map(|n| format!("{}: {n}", path.display())));
                }
            }
        }
        let mut missing = Vec::new();
        check(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut missing);
        assert!(missing.is_empty(), "no static data with these names: {missing:#?}");
    }
}
