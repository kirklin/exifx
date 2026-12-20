// SPDX-License-Identifier: GPL-3.0-or-later
//! Sets of bytes: character classes, and the bytes a match can start with.

/// A set of byte values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ByteSet([u64; 4]);

impl ByteSet {
    pub const EMPTY: ByteSet = ByteSet([0; 4]);
    pub const ALL: ByteSet = ByteSet([!0; 4]);

    /// The set given by its bits, 64 in each word.
    pub const fn from_words(words: [u64; 4]) -> ByteSet {
        ByteSet(words)
    }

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
