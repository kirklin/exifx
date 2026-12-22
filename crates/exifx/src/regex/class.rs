// SPDX-License-Identifier: GPL-3.0-or-later
//! Sets of bytes and characters: character classes, and the bytes a match can start with.

use crate::unicode::{cases, properties};
use crate::unicode::utf8::{decode_char, push_char};
use std::sync::{Arc, LazyLock};

/// A set of byte values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ByteSet([u64; 4]);

impl ByteSet {
    pub const EMPTY: ByteSet = ByteSet([0; 4]);
    pub const ALL: ByteSet = ByteSet([!0; 4]);

    pub const fn range(lo: u8, hi: u8) -> ByteSet {
        ByteSet::EMPTY.with_range(lo, hi)
    }

    pub const fn single(b: u8) -> ByteSet {
        ByteSet::range(b, b)
    }

    /// All the bytes of a string.
    pub const fn of(bytes: &[u8]) -> ByteSet {
        let mut set = ByteSet::EMPTY;
        let mut i = 0;
        while i < bytes.len() {
            set = set.with_range(bytes[i], bytes[i]);
            i += 1;
        }
        set
    }

    /// The set with a range of bytes added.
    pub const fn with_range(mut self, lo: u8, hi: u8) -> ByteSet {
        let mut b = lo as usize;
        while b <= hi as usize {
            self.0[b >> 6] |= 1 << (b & 63);
            b += 1;
        }
        self
    }

    pub const fn or(self, o: ByteSet) -> ByteSet {
        let (a, b) = (self.0, o.0);
        ByteSet([a[0] | b[0], a[1] | b[1], a[2] | b[2], a[3] | b[3]])
    }

    pub const fn and(self, o: ByteSet) -> ByteSet {
        let (a, b) = (self.0, o.0);
        ByteSet([a[0] & b[0], a[1] & b[1], a[2] & b[2], a[3] & b[3]])
    }

    pub const fn not(self) -> ByteSet {
        let a = self.0;
        ByteSet([!a[0], !a[1], !a[2], !a[3]])
    }

    pub fn insert(&mut self, b: u8) {
        self.0[(b >> 6) as usize] |= 1 << (b & 63);
    }

    pub const fn contains(self, b: u8) -> bool {
        self.0[(b >> 6) as usize] >> (b & 63) & 1 != 0
    }

    pub fn is_empty(self) -> bool {
        self == ByteSet::EMPTY
    }

    pub fn len(self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }

    pub fn intersects(self, o: ByteSet) -> bool {
        !self.and(o).is_empty()
    }

    /// The bytes in the set, in ascending order.
    pub fn iter(self) -> impl Iterator<Item = u8> {
        self.0.into_iter().enumerate().flat_map(|(i, mut word)| {
            std::iter::from_fn(move || {
                (word != 0).then(|| {
                    let bit = word.trailing_zeros();
                    word &= word - 1;
                    (i * 64) as u8 + bit as u8
                })
            })
        })
    }

    /// The set as a table, which is faster to use.
    pub fn table(self) -> [bool; 256] {
        std::array::from_fn(|b| self.contains(b as u8))
    }

    /// The set with the other case of all its letters added.
    pub fn folded(self, unicode: bool) -> ByteSet {
        let mut set = self;
        for b in self.iter() {
            set.insert(other_case(b, unicode));
        }
        set
    }
}

/// The same letter in the other case. Only ASCII letters have one, unless the
/// expression uses Unicode rules.
pub(super) const fn other_case(b: u8, unicode: bool) -> u8 {
    match b {
        b'a'..=b'z' | b'A'..=b'Z' => b ^ 0x20,
        0xc0..=0xd6 | 0xd8..=0xde | 0xe0..=0xf6 | 0xf8..=0xfe if unicode => b ^ 0x20,
        _ => b,
    }
}

/// A set of characters: those that fit into a byte, and the others as the starts of ranges that are in the set and of
/// those that aren't, in turns.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct CharSet {
    pub low: ByteSet,
    high: Vec<u32>,
}

impl CharSet {
    pub const EMPTY: CharSet = CharSet::bytes(ByteSet::EMPTY);

    /// A set without characters above 0xff.
    pub const fn bytes(low: ByteSet) -> CharSet {
        CharSet { low, high: Vec::new() }
    }

    /// These bytes, and all characters above 0xff.
    pub fn with_all_high(low: ByteSet) -> CharSet {
        CharSet { low, high: vec![0x100] }
    }

    pub fn single(c: u32) -> CharSet {
        let mut set = CharSet::EMPTY;
        set.add_range(c, c);
        set
    }

    /// The characters with a property.
    pub fn property(name: &[u8], fold: bool) -> Option<CharSet> {
        let ranges = properties::lookup(name, fold)?;
        let mut set = CharSet::bytes((0..=255u8).filter(|b| properties::contains(&ranges, (*b).into())).collect());
        if properties::contains(&ranges, 0x100) {
            set.high.push(0x100);
        }
        set.high.extend(ranges.iter().filter(|c| **c > 0x100));
        Some(set)
    }

    /// These bytes, and the characters above 0xff with a property.
    pub fn with_property(low: ByteSet, name: &str) -> CharSet {
        CharSet { low, ..CharSet::property(name.as_bytes(), false).unwrap_or(CharSet::EMPTY) }
    }

    pub fn add_range(&mut self, from: u32, to: u32) {
        if let Ok(from) = u8::try_from(from) {
            self.low = self.low.with_range(from, to.min(0xff) as u8);
        }
        if to > 0xff {
            let mut range = vec![from.max(0x100)];
            range.extend(to.checked_add(1));
            self.high = if self.high.is_empty() { range } else { union(&self.high, &range) };
        }
    }

    pub fn or(self, o: CharSet) -> CharSet {
        let high = match (self.high.is_empty(), o.high.is_empty()) {
            (_, true) => self.high,
            (true, _) => o.high,
            _ => union(&self.high, &o.high),
        };
        CharSet { low: self.low.or(o.low), high }
    }

    pub fn not(mut self) -> CharSet {
        if self.high.first() == Some(&0x100) {
            self.high.remove(0);
        } else {
            self.high.insert(0, 0x100);
        }
        CharSet { low: self.low.not(), high: self.high }
    }

    pub fn contains(&self, c: u64) -> bool {
        match u8::try_from(c) {
            Ok(b) => self.low.contains(b),
            Err(_) => properties::contains(&self.high, u32::try_from(c).unwrap_or(u32::MAX)),
        }
    }

    /// Are there only ASCII characters in the set?
    pub fn is_ascii(&self) -> bool {
        self.high.is_empty() && !self.low.intersects(ByteSet::range(0x80, 0xff))
    }

    /// Are all characters that aren't ASCII in the set?
    pub fn has_all_others(&self) -> bool {
        self.high == [0x100] && self.low.or(ByteSet::range(0, 0x7f)) == ByteSet::ALL
    }

    /// The set with the other forms of all letters added. `strict`: ASCII letters are only the same as others of them.
    pub fn folded(mut self, strict: bool) -> CharSet {
        let mut more = Vec::new();
        for letters in cases::groups() {
            for strict_part in 0..1 + usize::from(strict) {
                let part = |c: &&u32| !strict || (**c < 0x80) == (strict_part == 0);
                if letters.iter().filter(part).any(|c| self.contains((*c).into())) {
                    more.extend(letters.iter().filter(part));
                }
            }
        }
        more.iter().for_each(|c| self.add_range(*c, *c));
        self
    }

    /// The bytes that the characters start with in UTF-8.
    pub fn first_bytes(&self) -> ByteSet {
        let first = |c: u32| {
            let mut b = Vec::new();
            push_char(&mut b, c.into());
            b[0]
        };
        let mut set = self.low.and(ByteSet::range(0, 0x7f));
        self.low.iter().filter(|b| *b >= 0x80).for_each(|b| set.insert(first(b.into())));
        for range in self.high.chunks(2) {
            set = set.with_range(first(range[0]), range.get(1).map_or(0xff, |end| first(end - 1)));
        }
        set
    }

    /// The shortest and the longest character in bytes.
    pub fn byte_len(&self) -> (usize, usize) {
        let mut len = (usize::MAX, 0);
        for first in self.first_bytes().iter() {
            let n = crate::unicode::utf8::char_len(first);
            len = (len.0.min(n), len.1.max(n));
        }
        (len.0.min(len.1), len.1)
    }

    /// The length of the character at a position of a text in UTF-8, if it is in the set.
    #[inline]
    pub fn len_at(&self, text: &[u8], pos: usize) -> Option<usize> {
        let b = *text.get(pos)?;
        if b < 0x80 {
            return self.low.contains(b).then_some(1);
        }
        let (c, len) = decode_char(&text[pos..]);
        self.contains(c.unwrap_or(0xfffd)).then_some(len)
    }
}

impl FromIterator<u8> for ByteSet {
    fn from_iter<T: IntoIterator<Item = u8>>(bytes: T) -> ByteSet {
        let mut set = ByteSet::EMPTY;
        bytes.into_iter().for_each(|b| set.insert(b));
        set
    }
}

/// The union of two sets, which are given by the starts of ranges.
fn union(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut starts: Vec<(u32, bool)> = Vec::with_capacity(a.len() + b.len());
    for list in [a, b] {
        starts.extend(list.iter().enumerate().map(|(i, c)| (*c, i % 2 == 0)));
    }
    // (where one range ends and another one starts, there is no gap)
    starts.sort_by_key(|(c, is_start)| (*c, !is_start));
    let mut out = Vec::new();
    let mut open = 0;
    for (c, is_start) in starts {
        if is_start {
            open += 1;
            if open == 1 {
                out.push(c);
            }
        } else {
            open -= 1;
            if open == 0 {
                out.push(c);
            }
        }
    }
    out
}

/// The letters that are the same as this one if the case is ignored, or `None` if this is more than one letter then.
pub(super) fn letter_set(c: u32, strict: bool) -> Option<CharSet> {
    if long_fold(c, strict).is_some() {
        return None;
    }
    let mut set = CharSet::single(c);
    for same in cases::same_letters(c).into_iter().filter(|x| !strict || (*x < 0x80) == (c < 0x80)) {
        set.add_range(same, same);
    }
    Some(set)
}

/// What a character becomes if the case is ignored and this is more than one letter.
///
/// `strict`: ASCII letters are only the same as other ASCII letters. Perl gives sharp s another form then, two long s.
pub(super) fn long_fold(c: u32, strict: bool) -> Option<&'static [u32]> {
    match cases::map(c, cases::Case::Fold) {
        cases::Changed::More(l) if !strict => Some(l),
        cases::Changed::More([0x73, 0x73]) => Some(&[0x17f, 0x17f]),
        cases::Changed::More(l) if l.iter().all(|c| *c >= 0x80) => Some(l),
        _ => None,
    }
}

/// Is this a letter whose case can matter?
pub(super) fn is_letter(c: u32) -> bool {
    cases::same_letters(c).len() > 1 || long_fold(c, false).is_some() || (c >= 0x80 && is_inner_letter(c))
}

/// A character in the form in which texts are compared if the case is ignored.
pub(super) fn fold(c: u32, strict: bool) -> Vec<u32> {
    if let Some(long) = long_fold(c, strict) {
        return long.to_vec();
    }
    match cases::map(c, cases::Case::Fold) {
        // (these two are still the same as each other)
        _ if strict && matches!(c, 0xfb05 | 0xfb06) => vec![0xfb06],
        cases::Changed::One(folded) if !strict || c < 0x80 || folded >= 0x80 => vec![folded],
        _ => vec![c],
    }
}

/// The bytes that a text can start with if it is the same as one that starts with this letter.
pub(super) fn letter_starts(c: u32, strict: bool) -> ByteSet {
    let first = fold(c, strict)[0];
    let mut set = letter_set(first, strict).unwrap_or(CharSet::EMPTY);
    set.add_range(c, c);
    for (c, _) in cases::long_folds().filter(|(c, _)| long_fold(*c, strict).is_some_and(|l| l[0] == first)) {
        set.add_range(c, c);
    }
    set.first_bytes()
}

/// Is there a character that stands for several letters, and this is one of them after the first?
pub(super) fn is_inner_letter(c: u32) -> bool {
    static INNER: LazyLock<Vec<u32>> =
        LazyLock::new(|| cases::long_folds().flat_map(|(_, l)| l[1..].iter().copied()).collect());
    let folded = cases::map(c, cases::Case::Fold).chars().last().unwrap_or(c);
    INNER.contains(&folded)
}

/// Is there a character that stands for several letters, and this is the first of them?
pub(super) fn is_outer_letter(c: u32) -> bool {
    static OUTER: LazyLock<Vec<u32>> = LazyLock::new(|| cases::long_folds().map(|(_, l)| l[0]).collect());
    cases::map(c, cases::Case::Fold).chars().next().is_some_and(|c| OUTER.contains(&c))
}

/// `\w` in a text of characters
pub(super) static WORD_CHARS: LazyLock<CharSet> = LazyLock::new(|| CharSet::with_property(word(true), "word"));
/// `.` with the flag s
pub(super) static ANY_CHAR: LazyLock<Arc<CharSet>> =
    LazyLock::new(|| Arc::new(CharSet::with_all_high(ByteSet::ALL)));
/// `.` without it
pub(super) static NOT_NEWLINE_CHAR: LazyLock<Arc<CharSet>> =
    LazyLock::new(|| Arc::new(CharSet::with_all_high(NOT_NEWLINE)));

pub(super) const LOWER: ByteSet = ByteSet::range(b'a', b'z');
pub(super) const UPPER: ByteSet = ByteSet::range(b'A', b'Z');
pub(super) const ALPHA: ByteSet = LOWER.or(UPPER);
pub(super) const DIGIT: ByteSet = ByteSet::range(b'0', b'9');
pub(super) const ALNUM: ByteSet = ALPHA.or(DIGIT);
/// `\w`
pub(super) const WORD: ByteSet = ALNUM.with_range(b'_', b'_');
/// `\s`
pub(super) const SPACE: ByteSet = ByteSet::range(9, 13).with_range(b' ', b' ');
/// `\h`, which includes the no-break space without Unicode rules too.
pub(super) const HORIZONTAL: ByteSet = ByteSet::of(b"\t \xa0");
/// `\v`
pub(super) const VERTICAL: ByteSet = ByteSet::range(10, 13).with_range(0x85, 0x85);
/// `.` without the flag s, and `\N`
pub(super) const NOT_NEWLINE: ByteSet = ByteSet::single(b'\n').not();

/// White space that is ignored in expressions with the flag x.
pub(super) const PATTERN_SPACE: ByteSet = SPACE.with_range(0x85, 0x85);

// letters above 0x7f with Unicode rules
const LATIN_LOWER: ByteSet =
    ByteSet::of(b"\xaa\xb5\xba").with_range(0xdf, 0xf6).with_range(0xf8, 0xff);
const LATIN_UPPER: ByteSet = ByteSet::range(0xc0, 0xd6).with_range(0xd8, 0xde);

/// `\w`, with Unicode rules if `unicode` is set.
pub(super) fn word(unicode: bool) -> ByteSet {
    if unicode { WORD.or(LATIN_LOWER).or(LATIN_UPPER) } else { WORD }
}

/// `\s`, with Unicode rules if `unicode` is set.
pub(super) fn space(unicode: bool) -> ByteSet {
    if unicode { SPACE.or(ByteSet::of(b"\x85\xa0")) } else { SPACE }
}

/// POSIX class by its name (`alpha` for `[:alpha:]`). With the flag i, `upper` and
/// `lower` are the same.
pub(super) fn posix(name: &[u8], unicode: bool, fold: bool) -> Option<ByteSet> {
    let latin = |ascii: ByteSet, more: ByteSet| if unicode { ascii.or(more) } else { ascii };
    let graph = ByteSet::range(0x21, 0x7e);
    let set = match name {
        b"upper" | b"lower" if fold => latin(ALPHA, LATIN_LOWER.or(LATIN_UPPER)),
        b"alpha" => latin(ALPHA, LATIN_LOWER.or(LATIN_UPPER)),
        b"digit" => DIGIT,
        b"alnum" => latin(ALNUM, LATIN_LOWER.or(LATIN_UPPER)),
        b"lower" => latin(LOWER, LATIN_LOWER),
        b"upper" => latin(UPPER, LATIN_UPPER),
        b"space" => space(unicode),
        b"blank" => latin(ByteSet::of(b"\t "), ByteSet::single(0xa0)),
        b"cntrl" => latin(ByteSet::range(0, 0x1f).with_range(0x7f, 0x7f), ByteSet::range(0x80, 0x9f)),
        b"graph" => latin(graph, ByteSet::range(0xa1, 0xff)),
        b"print" => latin(graph.with_range(b' ', b' '), ByteSet::range(0xa0, 0xff)),
        b"punct" => latin(graph.and(ALNUM.not()), ByteSet::of(b"\xa1\xa7\xab\xb6\xb7\xbb\xbf")),
        b"word" => word(unicode),
        b"xdigit" => DIGIT.with_range(b'a', b'f').with_range(b'A', b'F'),
        b"ascii" => ByteSet::range(0, 0x7f),
        _ => return None,
    };
    Some(set)
}
