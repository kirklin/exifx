// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl byte strings.
//!
//! ExifTool works on byte strings nearly everywhere, so exifx does the same: a
//! [`PStr`] is an immutable, cheaply cloneable run of bytes with no encoding
//! attached. Slicing shares the underlying buffer, which lets a directory hand a
//! sub-directory its data without copying.

use bytes::Bytes;
use memchr::memmem;
use std::borrow::{Borrow, Cow};
use std::fmt;
use std::ops::{Bound, Deref, RangeBounds};

/// An immutable Perl byte string.
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PStr(Bytes);

impl PStr {
    /// The empty string.
    pub const EMPTY: PStr = PStr(Bytes::new());

    /// Wrap static bytes without allocating.
    pub const fn from_static(b: &'static [u8]) -> Self {
        PStr(Bytes::from_static(b))
    }

    /// Copy the given bytes.
    pub fn copy_from(b: &[u8]) -> Self {
        PStr(Bytes::copy_from_slice(b))
    }

    /// Are there other copies that share the data?
    pub fn is_shared(&self) -> bool {
        !self.0.is_unique()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Is the string true in Perl: anything but "" and "0".
    pub fn truthy(&self) -> bool {
        !(self.0.is_empty() || &self.0[..] == b"0")
    }

    /// Sub-string sharing this string's buffer. Bounds are clipped, never panicking.
    pub fn slice(&self, range: impl RangeBounds<usize>) -> PStr {
        let len = self.0.len();
        let start = match range.start_bound() {
            Bound::Included(&n) => n,
            Bound::Excluded(&n) => n.saturating_add(1),
            Bound::Unbounded => 0,
        }
        .min(len);
        let end = match range.end_bound() {
            Bound::Included(&n) => n.saturating_add(1),
            Bound::Excluded(&n) => n,
            Bound::Unbounded => len,
        }
        .clamp(start, len);
        PStr(self.0.slice(start..end))
    }

    /// Perl `substr($s, $start, $len)`: negative values count from the end and
    /// the result is clipped to the string. Returns the empty string when the
    /// start lies outside the string (where Perl returns undef).
    pub fn substr(&self, start: i64, len: i64) -> PStr {
        match clip(self.0.len(), start, Some(len)) {
            Some((a, b)) => PStr(self.0.slice(a..b)),
            None => PStr::EMPTY,
        }
    }

    /// Same as [`PStr::substr`], with the warning that Perl gives if the start is outside of the string. The
    /// result is undefined then.
    pub fn try_substr(&self, start: i64, len: Option<i64>) -> Option<PStr> {
        let part = clip(self.0.len(), start, len);
        if part.is_none() && super::symtab::warnings_enabled() {
            super::warn("substr outside of string\n");
        }
        part.map(|(a, b)| PStr(self.0.slice(a..b)))
    }

    /// `substr($s, $start, $len) = $new`: a copy with a part replaced. The part is clipped to
    /// the string.
    pub fn splice(&self, start: i64, len: i64, new: impl AsRef<[u8]>) -> PStr {
        match clip(self.0.len(), start, Some(len)) {
            Some((a, b)) => [&self.0[..a], new.as_ref(), &self.0[b..]].concat().into(),
            None => self.clone(),
        }
    }

    /// `s/\0+$//`: remove null bytes from the end.
    pub fn trim_nulls(&self) -> PStr {
        let end = |d: &[u8]| d.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        match self.0.strip_suffix(b"\n") {
            // ("$" also matches in front of a newline at the end)
            Some(d) if d.last() == Some(&0) => [&d[..end(d)], b"\n"].concat().into(),
            _ => self.slice(..end(&self.0)),
        }
    }

    /// `s/\0.*//s`: remove everything from the first null byte on.
    pub fn before_null(&self) -> PStr {
        self.slice(..self.0.iter().position(|&b| b == 0).unwrap_or(self.0.len()))
    }

    /// `lc($s)`. In byte strings only ASCII characters are letters.
    pub fn lc(&self) -> PStr {
        if self.iter().any(u8::is_ascii_uppercase) { self.to_ascii_lowercase().into() } else { self.clone() }
    }

    /// `uc($s)`
    pub fn uc(&self) -> PStr {
        if self.iter().any(u8::is_ascii_lowercase) { self.to_ascii_uppercase().into() } else { self.clone() }
    }

    /// `ucfirst($s)`
    pub fn ucfirst(&self) -> PStr {
        self.change_first(u8::is_ascii_lowercase, u8::make_ascii_uppercase)
    }

    /// `lcfirst($s)`
    pub fn lcfirst(&self) -> PStr {
        self.change_first(u8::is_ascii_uppercase, u8::make_ascii_lowercase)
    }

    fn change_first(&self, test: fn(&u8) -> bool, change: fn(&mut u8)) -> PStr {
        match self.first() {
            Some(c) if test(c) => {
                let mut v = self.to_vec();
                change(&mut v[0]);
                PStr::from(v)
            }
            _ => self.clone(),
        }
    }

    /// `scalar reverse $s`: the bytes in the opposite order.
    pub fn reversed(&self) -> PStr {
        self.iter().rev().copied().collect::<Vec<u8>>().into()
    }

    /// Text for messages: UTF-8 with replacement characters where invalid.
    pub fn to_text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
    }

    pub fn into_bytes(self) -> Bytes {
        self.0
    }

    /// Owned, growable copy (reuses the allocation when it is not shared).
    pub fn into_vec(self) -> Vec<u8> {
        self.0.into()
    }
}

/// Resolve Perl `substr` bounds against a length: `Some((start, end))`, or `None`
/// when the start is outside the string.
pub fn clip(total: usize, start: i64, len: Option<i64>) -> Option<(usize, usize)> {
    let total = total as i64;
    let mut a = if start < 0 { total.saturating_add(start) } else { start };
    if a > total {
        return None;
    }
    let mut b = match len {
        None => total,
        Some(n) if n < 0 => total.saturating_add(n),
        Some(n) => a.saturating_add(n),
    };
    if a < 0 {
        if b < 0 {
            return None;
        }
        a = 0;
    }
    b = b.clamp(a, total);
    Some((a as usize, b as usize))
}

/// Perl `substr` on a plain slice, clipped to the data (empty when out of range).
pub fn substr(data: &[u8], start: i64, len: i64) -> &[u8] {
    match clip(data.len(), start, Some(len)) {
        Some((a, b)) => &data[a..b],
        None => &[],
    }
}

/// Perl `substr($data, $start)` on a plain slice (empty when out of range).
pub fn substr_from(data: &[u8], start: i64) -> &[u8] {
    match clip(data.len(), start, None) {
        Some((a, b)) => &data[a..b],
        None => &[],
    }
}

/// Perl `index($data, $what, $from)`: position of the first occurrence of a string at or
/// after a position.
pub fn index(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    memmem::find(data.get(from..)?, what).map(|i| from + i)
}

/// Perl `rindex($data, $what, $from)`: position of the last occurrence of a string that starts
/// at or before a position (`usize::MAX` for anywhere).
pub fn rindex(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    memmem::rfind(&data[..from.saturating_add(what.len()).min(data.len())], what)
}

/// Is this a whitespace character (`\s` in a pattern)?
pub fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// `s/^\s+//; s/\s+$//`: remove whitespace from both ends.
pub fn trim_space(data: &[u8]) -> &[u8] {
    let start = data.iter().position(|b| !is_space(*b)).unwrap_or(data.len());
    let end = data.iter().rposition(|b| !is_space(*b)).map_or(start, |i| i + 1);
    &data[start..end]
}

impl Deref for PStr {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl AsRef<[u8]> for PStr {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Borrow<[u8]> for PStr {
    fn borrow(&self) -> &[u8] {
        &self.0
    }
}

impl From<Bytes> for PStr {
    fn from(b: Bytes) -> Self {
        PStr(b)
    }
}
impl From<Vec<u8>> for PStr {
    fn from(v: Vec<u8>) -> Self {
        PStr(Bytes::from(v))
    }
}
impl From<String> for PStr {
    fn from(s: String) -> Self {
        PStr(Bytes::from(s.into_bytes()))
    }
}
impl From<&String> for PStr {
    fn from(s: &String) -> Self {
        PStr::copy_from(s.as_bytes())
    }
}
impl From<&str> for PStr {
    fn from(s: &str) -> Self {
        PStr::copy_from(s.as_bytes())
    }
}
impl From<Cow<'_, str>> for PStr {
    fn from(s: Cow<'_, str>) -> Self {
        PStr::from(s.into_owned())
    }
}
impl From<&[u8]> for PStr {
    fn from(b: &[u8]) -> Self {
        PStr::copy_from(b)
    }
}
impl From<&Vec<u8>> for PStr {
    fn from(b: &Vec<u8>) -> Self {
        PStr::copy_from(b)
    }
}
impl<const N: usize> From<&[u8; N]> for PStr {
    fn from(b: &[u8; N]) -> Self {
        PStr::copy_from(b)
    }
}
impl From<&PStr> for PStr {
    fn from(s: &PStr) -> Self {
        s.clone()
    }
}
impl From<char> for PStr {
    fn from(c: char) -> Self {
        PStr::from(c.to_string())
    }
}

impl PartialEq<str> for PStr {
    fn eq(&self, o: &str) -> bool {
        self.as_bytes() == o.as_bytes()
    }
}
impl PartialEq<&str> for PStr {
    fn eq(&self, o: &&str) -> bool {
        self.as_bytes() == o.as_bytes()
    }
}
impl PartialEq<String> for PStr {
    fn eq(&self, o: &String) -> bool {
        self.as_bytes() == o.as_bytes()
    }
}
impl PartialEq<[u8]> for PStr {
    fn eq(&self, o: &[u8]) -> bool {
        self.as_bytes() == o
    }
}
impl PartialEq<&[u8]> for PStr {
    fn eq(&self, o: &&[u8]) -> bool {
        self.as_bytes() == *o
    }
}
impl<const N: usize> PartialEq<&[u8; N]> for PStr {
    fn eq(&self, o: &&[u8; N]) -> bool {
        self.as_bytes() == *o
    }
}

/// Join strings and byte strings: `pcat!["Error opening ", file, "\n"]`.
#[macro_export]
macro_rules! pcat {
    ($($part:expr),+ $(,)?) => {{
        let mut out: Vec<u8> = Vec::new();
        $( out.extend_from_slice(::std::convert::AsRef::<[u8]>::as_ref(&$part)); )+
        $crate::perl::PStr::from(out)
    }};
}

impl fmt::Display for PStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.to_text())
    }
}

impl fmt::Debug for PStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "b\"{}\"", self.0.escape_ascii())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_bytes() {
        let s = |t: &'static [u8]| PStr::from_static(t);
        assert_eq!(s(b"a\0b\0\0").trim_nulls(), "a\0b");
        assert_eq!(s(b"a\0\0\n").trim_nulls(), "a\n");
        assert_eq!(s(b"a\0\n\0").trim_nulls(), "a\0\n");
        assert_eq!(s(b"\0\0").trim_nulls(), "");
        assert_eq!(s(b"a\n").trim_nulls(), "a\n");
        assert_eq!(s(b"a\0b\0").before_null(), "a");
        assert_eq!(s(b"ab").before_null(), "ab");
    }

    /// Results of `lc`, `uc`, `ucfirst`, `lcfirst` and `scalar reverse` in Perl.
    #[test]
    fn letters() {
        for (text, results) in [
            (&b""[..], [&b""[..]; 5]),
            (b"aBc", [b"abc", b"ABC", b"ABc", b"aBc", b"cBa"]),
            (b"Z\0y", [b"z\0y", b"Z\0Y", b"Z\0y", b"z\0y", b"y\0Z"]),
            (b"1a", [b"1a", b"1A", b"1a", b"1a", b"a1"]),
            (b"\xc9t\xe9 X", [b"\xc9t\xe9 x", b"\xc9T\xe9 X", b"\xc9t\xe9 X", b"\xc9t\xe9 X", b"X \xe9t\xc9"]),
        ] {
            let s = PStr::from(text);
            assert_eq!([s.lc(), s.uc(), s.ucfirst(), s.lcfirst(), s.reversed()], results.map(PStr::from));
        }
    }

    /// Results of `index` and `rindex` in Perl.
    #[test]
    fn find_strings() {
        for (text, what, from, first, last) in [
            ("abcabc", "bc", None, Some(1), Some(4)),
            ("abcabc", "bc", Some(2), Some(4), Some(1)),
            ("abcabc", "bc", Some(5), None, Some(4)),
            ("abcabc", "", None, Some(0), Some(6)),
            ("abcabc", "", Some(3), Some(3), Some(3)),
            ("abc", "abcd", None, None, None),
            ("", "", None, Some(0), Some(0)),
            ("abcabc", "x", None, None, None),
            ("a\0b\0\0c", "\0\0", None, Some(3), Some(3)),
            ("aaa", "aa", Some(1), Some(1), Some(1)),
            ("aaa", "aa", Some(2), None, Some(1)),
        ] {
            let (text, what) = (text.as_bytes(), what.as_bytes());
            assert_eq!(index(text, what, from.unwrap_or(0)), first, "{text:?} {what:?} {from:?}");
            assert_eq!(rindex(text, what, from.unwrap_or(usize::MAX)), last, "{text:?} {what:?} {from:?}");
        }
    }

    #[test]
    fn whitespace() {
        assert_eq!(trim_space(b" \t\n\x0b\x0c\r a b\x0b "), b"a b");
        assert_eq!(trim_space(b"\xa0a\0"), b"\xa0a\0");
        assert_eq!(trim_space(b" \n"), b"");
        assert_eq!(trim_space(b""), b"");
    }

    /// Results of `substr($s, $start, $len) = $new` in Perl.
    #[test]
    fn splice() {
        let s = PStr::from_static(b"abcdefgh");
        assert_eq!(s.splice(2, 3, b"XY"), "abXYfgh");
        assert_eq!(s.splice(-2, 1, b""), "abcdefh");
        assert_eq!(s.splice(8, 0, b"i"), "abcdefghi");
        assert_eq!(s.splice(6, 9, b"-"), "abcdef-");
        assert_eq!(s.splice(-3, 0, b"+"), "abcde+fgh");
    }

    /// Results of `substr($s, $start, $len)` in Perl.
    #[test]
    fn substr_bounds() {
        let d = b"abcdefgh";
        let get = |a, n| clip(d.len(), a, n).map(|(x, y)| std::str::from_utf8(&d[x..y]).unwrap());
        for (start, len, want) in [
            (0, Some(3), Some("abc")),
            (2, None, Some("cdefgh")),
            (-3, Some(2), Some("fg")),
            (-3, None, Some("fgh")),
            (8, Some(1), Some("")),
            (9, Some(1), None),
            (-9, Some(2), Some("a")),
            (-9, Some(1), Some("")),
            (-10, Some(1), None),
            (-10, Some(3), Some("a")),
            (2, Some(-3), Some("cde")),
            (2, Some(-6), Some("")),
            (2, Some(-7), Some("")),
            (-3, Some(-1), Some("fg")),
            (-3, Some(-4), Some("")),
            (-9, Some(-1), Some("abcdefg")),
            (8, Some(-1), Some("")),
            (0, Some(-9), Some("")),
            (0, Some(100), Some("abcdefgh")),
            (0, Some(i64::MAX), Some("abcdefgh")),
            (-100, Some(100), Some("abcdefgh")),
            (-100, Some(5), None),
            (-100, Some(-1), Some("abcdefg")),
        ] {
            assert_eq!(get(start, len), want, "substr({start}, {len:?})");
        }
        assert_eq!(clip(8, i64::MIN, Some(i64::MIN)), None);
        assert_eq!(clip(8, i64::MAX, Some(i64::MAX)), None);
    }

    #[test]
    #[allow(clippy::reversed_empty_ranges)]
    fn slices_are_clipped() {
        let s = PStr::from("abcdef");
        assert_eq!(s.slice(2..4), "cd");
        assert_eq!(s.slice(4..100), "ef");
        let (start, end) = (5, 2);
        assert_eq!(s.slice(start..end), "");
        assert_eq!(s.slice(..=1), "ab");
        assert_eq!(s.slice(..=usize::MAX), "abcdef");
        assert_eq!(s.substr(-2, 1), "e");
        assert_eq!(s.substr(7, 1), "");
        assert_eq!(substr_from(&s, -2), b"ef");
        assert_eq!(format!("{:>8}", PStr::from("ab")), "      ab");
    }
}
