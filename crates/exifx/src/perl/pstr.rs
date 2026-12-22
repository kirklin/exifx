// SPDX-License-Identifier: GPL-3.0-or-later
//! Strings of Perl.
//!
//! ExifTool works on strings of bytes nearly everywhere, so a [`PStr`] is an immutable,
//! cheaply cloneable run of bytes. Slicing shares the underlying buffer, which lets a
//! directory hand a sub-directory its data without copying.
//!
//! In Perl a string is a list of characters, and it has a flag that says how they are stored:
//! as bytes, or in UTF-8. A string with this flag comes from `decode`, `chr` with a number above
//! 255 and the like, so only few strings have it. Everything that treats a [`PStr`] as a slice sees
//! the bytes that are stored. What depends on the characters is here and in the modules
//! `unicode`, `regex`, `sprintf`...

use super::unicode::cases::{self, Case};
use super::utf8;
use bytes::Bytes;
use memchr::memmem;
use std::borrow::{Borrow, Cow};
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::{Bound, Deref, RangeBounds};
use std::sync::Arc;

/// An immutable string of Perl.
#[derive(Clone)]
pub struct PStr(Repr);

/// How a string is stored. This isn't larger than [`Bytes`], because the size of strings has much influence on
/// the speed, so there is one more step to the bytes of the few strings in UTF-8.
#[derive(Clone)]
enum Repr {
    /// Each byte is a character.
    Bytes(Bytes),
    /// The characters are stored in UTF-8 (Perl calls this the UTF-8 flag).
    Utf8(Arc<Bytes>),
}

impl Default for PStr {
    fn default() -> PStr {
        PStr::EMPTY
    }
}

impl PStr {
    /// The empty string.
    pub const EMPTY: PStr = PStr(Repr::Bytes(Bytes::new()));

    /// Wrap static bytes without allocating.
    pub const fn from_static(b: &'static [u8]) -> Self {
        PStr(Repr::Bytes(Bytes::from_static(b)))
    }

    /// Copy the given bytes.
    pub fn copy_from(b: &[u8]) -> Self {
        Bytes::copy_from_slice(b).into()
    }

    /// A string of characters that is given in UTF-8.
    pub fn utf8(text: impl Into<PStr>) -> PStr {
        text.into().with_utf8(true)
    }

    /// A string of characters given by their numbers.
    pub fn from_chars(chars: impl IntoIterator<Item = u64>) -> PStr {
        let mut out = Vec::new();
        chars.into_iter().for_each(|c| utf8::push_char(&mut out, c));
        PStr::utf8(out)
    }

    /// Is this stored in UTF-8, so that a character can have more than one byte?
    #[inline]
    pub fn is_utf8(&self) -> bool {
        matches!(self.0, Repr::Utf8(_))
    }

    #[inline]
    fn bytes(&self) -> &Bytes {
        match &self.0 {
            Repr::Bytes(bytes) => bytes,
            Repr::Utf8(bytes) => bytes,
        }
    }

    /// The same bytes with or without the flag for UTF-8.
    pub fn with_utf8(self, utf8: bool) -> PStr {
        match self.0 {
            Repr::Bytes(bytes) if utf8 => PStr(Repr::Utf8(Arc::new(bytes))),
            Repr::Utf8(_) if !utf8 => self.into_bytes().into(),
            _ => self,
        }
    }

    /// The same characters in UTF-8.
    pub fn upgraded(&self) -> PStr {
        if self.is_utf8() || self.is_ascii() { self.clone().with_utf8(true) } else { PStr::utf8(utf8::upgrade(self)) }
    }

    /// The same characters as bytes, or `None` if there is a character above 255.
    pub fn downgraded(&self) -> Option<PStr> {
        if !self.is_utf8() || self.is_ascii() {
            return Some(self.clone().with_utf8(false));
        }
        utf8::downgrade(self).map(PStr::from)
    }

    /// The numbers of the characters.
    pub fn chars(&self) -> impl Iterator<Item = u64> {
        let mut rest = self.as_bytes();
        std::iter::from_fn(move || {
            let first = *rest.first()?;
            let len = if !self.is_utf8() || first < 0x80 { 1 } else { utf8::char_len(first).min(rest.len()) };
            let c = if !self.is_utf8() || first < 0x80 { first.into() } else { utf8::decode_char(rest).0.unwrap_or(0) };
            rest = &rest[len..];
            Some(c)
        })
    }

    /// Number of characters.
    pub fn char_count(&self) -> usize {
        if self.is_utf8() { utf8::char_count(self.bytes()) } else { self.bytes().len() }
    }

    /// Position in bytes of the character with this index. The end of the string if there are fewer.
    pub fn byte_position(&self, index: usize) -> usize {
        if self.is_utf8() { utf8::byte_position(self.bytes(), index) } else { index.min(self.bytes().len()) }
    }

    /// Number of characters before a position in bytes.
    pub fn char_position(&self, at: usize) -> usize {
        if self.is_utf8() { utf8::char_count(&self.bytes()[..at.min(self.bytes().len())]) } else { at }
    }

    /// Are there other copies that share the data?
    pub fn is_shared(&self) -> bool {
        match &self.0 {
            Repr::Bytes(bytes) => !bytes.is_unique(),
            Repr::Utf8(bytes) => Arc::strong_count(bytes) > 1 || !bytes.is_unique(),
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.bytes()
    }

    /// Is the string true in Perl: anything but "" and "0".
    pub fn truthy(&self) -> bool {
        !(self.bytes().is_empty() || &self.bytes()[..] == b"0")
    }

    /// Sub-string sharing this string's buffer. Bounds are clipped, never panicking.
    pub fn slice(&self, range: impl RangeBounds<usize>) -> PStr {
        let len = self.bytes().len();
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
        let part = PStr::from(self.bytes().slice(start..end));
        if self.is_utf8() { part.with_utf8(true) } else { part }
    }

    /// The part of the string that `substr($s, $start, $len)` stands for, as a range of bytes. `None` if it
    /// starts outside of the string.
    pub fn clip(&self, start: i64, len: Option<i64>) -> Option<(usize, usize)> {
        if !self.is_utf8() {
            return clip(self.bytes().len(), start, len);
        }
        if let (0.., None | Some(0..)) = (start, len) {
            // (the number of characters isn't needed)
            let first = usize::try_from(start).unwrap_or(usize::MAX);
            let mut a = self.byte_position(first);
            if utf8::ends_early(self) && first >= self.char_count() {
                // (Perl doesn't count the incomplete character at the end)
                a = self.bytes().len();
            }
            if a == self.bytes().len() && self.char_count() < first {
                return None;
            }
            let rest = &self.bytes()[a..];
            let count = len.map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
            return Some((a, a + utf8::byte_position(rest, count)));
        }
        let (a, b) = clip(self.char_count(), start, len)?;
        let start = self.byte_position(a);
        Some((start, start + utf8::byte_position(&self.bytes()[start..], b - a)))
    }

    /// Perl `substr($s, $start, $len)`: negative values count from the end and
    /// the result is clipped to the string. Returns the empty string when the
    /// start lies outside the string (where Perl returns undef).
    pub fn substr(&self, start: i64, len: i64) -> PStr {
        match self.clip(start, Some(len)) {
            Some((a, b)) => self.slice(a..b),
            None => PStr::EMPTY,
        }
    }

    /// Same as [`PStr::substr`], with the warning that Perl gives if the start is outside of the string. The
    /// result is undefined then.
    pub fn try_substr(&self, start: i64, len: Option<i64>) -> Option<PStr> {
        let part = self.clip(start, len);
        if part.is_none() && super::symtab::warnings_enabled() {
            super::warn("substr outside of string\n");
        }
        part.map(|(a, b)| self.slice(a..b))
    }

    /// `substr($s, $start, $len) = $new`: a copy with a part replaced. The part is clipped to
    /// the string.
    pub fn splice(&self, start: i64, len: i64, new: impl AsRef<[u8]>) -> PStr {
        match clip(self.bytes().len(), start, Some(len)) {
            Some((a, b)) => [&self.bytes()[..a], new.as_ref(), &self.bytes()[b..]].concat().into(),
            None => self.clone(),
        }
    }

    /// `s/\0+$//`: remove null bytes from the end.
    pub fn trim_nulls(&self) -> PStr {
        let end = |d: &[u8]| d.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        match self.bytes().strip_suffix(b"\n") {
            // ("$" also matches in front of a newline at the end)
            Some(d) if d.last() == Some(&0) => [&d[..end(d)], b"\n"].concat().into(),
            _ => self.slice(..end(self.bytes())),
        }
    }

    /// `s/\0.*//s`: remove everything from the first null byte on.
    pub fn before_null(&self) -> PStr {
        self.slice(..self.bytes().iter().position(|&b| b == 0).unwrap_or(self.bytes().len()))
    }

    /// `lc($s)`. In strings of bytes only ASCII characters are letters.
    pub fn lc(&self) -> PStr {
        if self.is_utf8() {
            return cases::change(self, Case::Lower);
        }
        if self.iter().any(u8::is_ascii_uppercase) { self.to_ascii_lowercase().into() } else { self.clone() }
    }

    /// `uc($s)`
    pub fn uc(&self) -> PStr {
        if self.is_utf8() {
            return cases::change(self, Case::Upper);
        }
        if self.iter().any(u8::is_ascii_lowercase) { self.to_ascii_uppercase().into() } else { self.clone() }
    }

    /// `ucfirst($s)`
    pub fn ucfirst(&self) -> PStr {
        self.change_first(Case::Title, u8::is_ascii_lowercase, u8::make_ascii_uppercase)
    }

    /// `lcfirst($s)`
    pub fn lcfirst(&self) -> PStr {
        self.change_first(Case::Lower, u8::is_ascii_uppercase, u8::make_ascii_lowercase)
    }

    fn change_first(&self, case: Case, test: fn(&u8) -> bool, change: fn(&mut u8)) -> PStr {
        match self.first() {
            Some(0x80..) if self.is_utf8() => cases::change_first(self, case),
            Some(c) if test(c) => {
                let mut v = self.to_vec();
                change(&mut v[0]);
                PStr::from(v).with_utf8(self.is_utf8())
            }
            _ => self.clone(),
        }
    }

    /// `scalar reverse $s`: the characters in the opposite order.
    pub fn reversed(&self) -> PStr {
        if self.is_utf8() && !self.is_ascii() {
            let mut out = Vec::with_capacity(self.len());
            let mut end = self.len();
            while end > 0 {
                let start = utf8::char_start(self.bytes(), end - 1);
                out.extend_from_slice(&self.bytes()[start..end]);
                end = start;
            }
            return PStr::utf8(out);
        }
        PStr::from(self.iter().rev().copied().collect::<Vec<u8>>()).with_utf8(self.is_utf8())
    }

    /// What is written to a file: the characters as bytes, or all of them in UTF-8 if there is one that doesn't
    /// fit into a byte. The second value says if this is the case, because Perl warns about it.
    pub fn to_output(&self) -> (Cow<'_, [u8]>, bool) {
        if !self.is_utf8() || self.is_ascii() {
            return (Cow::Borrowed(self), false);
        }
        match utf8::downgrade(self) {
            Some(bytes) => (Cow::Owned(bytes), false),
            None => (Cow::Borrowed(self), true),
        }
    }

    /// Text for messages: UTF-8 with replacement characters where invalid.
    pub fn to_text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(self.bytes())
    }

    pub fn into_bytes(self) -> Bytes {
        match self.0 {
            Repr::Bytes(bytes) => bytes,
            Repr::Utf8(bytes) => Arc::unwrap_or_clone(bytes),
        }
    }

    /// Owned, growable copy (reuses the allocation when it is not shared).
    pub fn into_vec(self) -> Vec<u8> {
        self.into_bytes().into()
    }

    /// The order of strings that aren't both bytes.
    #[cold]
    #[inline(never)]
    fn cmp_mixed(&self, other: &PStr) -> Ordering {
        if self.is_utf8() == other.is_utf8() {
            // (the order of characters is that of their UTF-8)
            return self.as_bytes().cmp(other.as_bytes());
        }
        self.chars().cmp(other.chars())
    }
}

impl PartialEq for PStr {
    #[inline]
    fn eq(&self, other: &PStr) -> bool {
        match (&self.0, &other.0) {
            (Repr::Bytes(a), Repr::Bytes(b)) => a == b,
            _ => self.cmp_mixed(other).is_eq(),
        }
    }
}

impl Eq for PStr {}

impl Ord for PStr {
    #[inline]
    fn cmp(&self, other: &PStr) -> Ordering {
        match (&self.0, &other.0) {
            (Repr::Bytes(a), Repr::Bytes(b)) => a.cmp(b),
            _ => self.cmp_mixed(other),
        }
    }
}

impl PartialOrd for PStr {
    #[inline]
    fn partial_cmp(&self, other: &PStr) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The same characters have the same hash, no matter how they are stored.
impl Hash for PStr {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        match &self.0 {
            Repr::Bytes(bytes) => bytes.hash(state),
            Repr::Utf8(_) => self.hash_chars(state),
        }
    }
}

impl PStr {
    // (this is apart so that the usual case is small enough to become a part of the functions for hashes)
    #[cold]
    #[inline(never)]
    fn hash_chars<H: Hasher>(&self, state: &mut H) {
        self.to_output().0.hash(state);
    }
}

/// Builds a string from parts, some of which may be in UTF-8. The others are converted then.
#[derive(Default)]
pub struct Joined {
    bytes: Vec<u8>,
    utf8: bool,
}

impl Joined {
    pub fn with_capacity(size: usize) -> Joined {
        Joined { bytes: Vec::with_capacity(size), utf8: false }
    }

    /// Start with a string, whose memory is used again if nothing else refers to it.
    pub fn from_start(s: PStr) -> Joined {
        Joined { utf8: s.is_utf8(), bytes: s.into_vec() }
    }

    /// Add a string.
    #[inline]
    pub fn push(&mut self, s: &PStr) {
        if s.is_utf8() == self.utf8 { self.bytes.extend_from_slice(s) } else { self.push_mixed(s) }
    }

    #[cold]
    fn push_mixed(&mut self, s: &PStr) {
        if !self.utf8 {
            self.utf8 = true;
            if !self.bytes.is_ascii() {
                self.bytes = utf8::upgrade(&self.bytes);
            }
            self.bytes.extend_from_slice(s);
        } else {
            self.push_bytes(s);
        }
    }

    /// Add a part of a string, given by positions of bytes.
    #[inline]
    pub fn push_part(&mut self, s: &PStr, range: std::ops::Range<usize>) {
        let part = s.get(range).unwrap_or(&[]);
        match s.is_utf8() {
            utf8 if utf8 == self.utf8 => self.bytes.extend_from_slice(part),
            true => self.push_utf8(part),
            false => self.push_bytes(part),
        }
    }

    /// Add bytes, each of which is a character.
    pub fn push_bytes(&mut self, s: &[u8]) {
        if !self.utf8 || s.is_ascii() {
            self.bytes.extend_from_slice(s);
        } else {
            self.bytes.extend(utf8::upgrade(s));
        }
    }

    /// Add a part of a string in UTF-8.
    pub fn push_utf8(&mut self, s: &[u8]) {
        if !self.utf8 {
            self.push_mixed(&PStr::EMPTY.with_utf8(true));
        }
        self.bytes.extend_from_slice(s);
    }

    /// The buffer for text that consists of ASCII characters only.
    pub fn ascii(&mut self) -> &mut Vec<u8> {
        &mut self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Number of characters.
    pub fn char_count(&self) -> usize {
        if self.utf8 { utf8::char_count(&self.bytes) } else { self.bytes.len() }
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn finish(self) -> PStr {
        let s = PStr::from(self.bytes);
        if self.utf8 { s.with_utf8(true) } else { s }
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
        self.bytes()
    }
}

impl AsRef<[u8]> for PStr {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}

impl Borrow<[u8]> for PStr {
    fn borrow(&self) -> &[u8] {
        self.bytes()
    }
}

impl From<Bytes> for PStr {
    fn from(bytes: Bytes) -> Self {
        PStr(Repr::Bytes(bytes))
    }
}
impl From<Vec<u8>> for PStr {
    fn from(v: Vec<u8>) -> Self {
        Bytes::from(v).into()
    }
}
impl From<String> for PStr {
    fn from(s: String) -> Self {
        s.into_bytes().into()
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

/// Join strings: `pcat!["Error opening ", file, "\n"]`.
#[macro_export]
macro_rules! pcat {
    ($($part:expr),+ $(,)?) => {
        $crate::perl::pstr::join_parts(&[ $( &&$part ),+ ])
    };
}

/// Join strings of different types, see [`pcat!`].
pub fn join_parts(parts: &[&dyn Part]) -> PStr {
    let mut out = Joined::with_capacity(parts.iter().map(|p| p.size()).sum());
    parts.iter().for_each(|p| p.add_to(&mut out));
    out.finish()
}

/// What can be a part of a string that is made by [`pcat!`].
pub trait Part {
    fn add_to(&self, out: &mut Joined);

    /// Number of bytes.
    fn size(&self) -> usize;
}

impl Part for PStr {
    fn size(&self) -> usize {
        self.len()
    }

    fn add_to(&self, out: &mut Joined) {
        out.push(self);
    }
}

impl<T: Part + ?Sized> Part for &T {
    fn size(&self) -> usize {
        (**self).size()
    }

    fn add_to(&self, out: &mut Joined) {
        (**self).add_to(out);
    }
}

macro_rules! bytes_as_part {
    ($($type:ty),*) => { $(
        impl Part for $type {
            fn size(&self) -> usize {
                self.len()
            }

            fn add_to(&self, out: &mut Joined) {
                out.push_bytes(self.as_ref());
            }
        }
    )* };
}
bytes_as_part!([u8], str, String, Vec<u8>, Cow<'_, [u8]>);

impl Part for Cow<'_, str> {
    fn size(&self) -> usize {
        self.len()
    }

    fn add_to(&self, out: &mut Joined) {
        out.push_bytes(self.as_bytes());
    }
}

impl<const N: usize> Part for [u8; N] {
    fn size(&self) -> usize {
        N
    }

    fn add_to(&self, out: &mut Joined) {
        out.push_bytes(self);
    }
}

impl fmt::Display for PStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.to_text())
    }
}

impl fmt::Debug for PStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = if self.is_utf8() { "u" } else { "b" };
        write!(f, "{prefix}\"{}\"", self.bytes().escape_ascii())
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
