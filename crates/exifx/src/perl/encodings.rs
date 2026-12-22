// SPDX-License-Identifier: GPL-3.0-or-later
//! The character encodings of Perl's module `Encode` that are written in C there: those that consist of tables
//! (the class `Encode::XS`), UTF-8, and UTF-16 and UTF-32.
//!
//! Text is UTF-8 here. A conversion goes on until something can't be converted, because `Encode` has many ways to
//! treat that (see `modules::encode`), and the caller continues after it.

use super::utf8::{char_len, decode_char, is_noncharacter, is_start_of_char, push_char, MAX_UNICODE};
use super::zlib::{inflate, Wrap};
use rustc_hash::FxHashMap;
use std::sync::{LazyLock, OnceLock};

/// All encodings with tables. See `tools/encodings.pl` for the format.
static DATA: &[u8] = include_bytes!("encodings/tables.z");

/// Numbers from here on in the tables are several characters.
const SEVERAL: u32 = 0x11_0000;

/// Where a conversion has stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// Everything has been converted.
    End,
    /// The data ends within the character at this position.
    Partial(usize),
    /// The character at this position can't be converted, or the bytes there aren't one. Position and length.
    Bad(usize, usize),
}

/// An encoding with tables.
pub struct Encoding {
    pub name: &'static str,
    /// The module of Perl that defines it.
    pub module: &'static str,
    /// What stands for characters that the encoding doesn't have.
    pub replacement: &'static [u8],
    /// Other tables that this one is based on.
    based: Vec<Based>,
    data: &'static [u8],
    table: OnceLock<Table>,
}

struct Based {
    /// Length of the sequences.
    len: u32,
    index: usize,
    way: Way,
}

/// How to find the sequence of another table for the same character.
#[derive(Clone, Copy)]
enum Way {
    Same,
    /// The highest bits are set.
    High,
    ShiftJis,
}

/// Sequences of bytes and their characters. The sequences are numbers: a single byte is itself, two bytes start at
/// 0x100, and three bytes at 0x10100.
#[derive(Default)]
struct Table {
    chars: FxHashMap<u32, u32>,
    seqs: FxHashMap<u32, u32>,
    several: Vec<Vec<u32>>,
    /// Length of the sequences that start with a byte, or 0 if there are none.
    lengths: Vec<u8>,
    /// The first bytes of the characters that can be converted, in UTF-8.
    starts: OnceLock<[bool; 256]>,
}

const TWO: u32 = 0x100;
const THREE: u32 = 0x1_0100;

static ENCODINGS: LazyLock<Vec<Encoding>> = LazyLock::new(|| {
    let mut r = Reader(DATA);
    let mut all: Vec<Encoding> = Vec::new();
    let mut sizes = Vec::new();
    for _ in 0..r.number() {
        let name = r.text();
        let module = r.text();
        let replacement = r.string();
        sizes.push(r.number());
        let mut based = Vec::new();
        for _ in 0..r.number() {
            let (len, index) = (r.number(), r.number() as usize);
            let way = match r.number() {
                0 => Way::Same,
                1 => Way::High,
                _ => Way::ShiftJis,
            };
            based.push(Based { len, index, way });
        }
        all.push(Encoding { name, module, replacement, based, data: &[], table: OnceLock::new() });
    }
    for (e, size) in all.iter_mut().zip(sizes) {
        e.data = r.bytes(size as usize);
    }
    for (name, count) in [("null", 0), ("ascii", 0x80), ("ascii-ctrl", 0x20), ("iso-8859-1", 0x100)] {
        let table = OnceLock::new();
        let _ = table.set(Table::of((0..count).map(|c| (c, c)).collect()));
        all.push(Encoding { name, module: "Encode", replacement: b"?", based: Vec::new(), data: &[], table });
    }
    all
});

/// All encodings with tables.
pub fn all() -> &'static [Encoding] {
    &ENCODINGS
}

/// Reads the numbers and strings of the tables.
struct Reader(&'static [u8]);

impl Reader {
    fn number(&mut self) -> u32 {
        let (mut n, mut shift) = (0u32, 0);
        while let Some((&b, rest)) = self.0.split_first() {
            self.0 = rest;
            n |= u32::from(b & 0x7f).checked_shl(shift).unwrap_or(0);
            shift += 7;
            if b < 0x80 {
                break;
            }
        }
        n
    }

    fn signed(&mut self) -> i64 {
        let n = i64::from(self.number());
        if n & 1 == 0 { n >> 1 } else { -((n + 1) >> 1) }
    }

    fn bytes(&mut self, len: usize) -> &'static [u8] {
        let (a, b) = self.0.split_at(len.min(self.0.len()));
        self.0 = b;
        a
    }

    fn string(&mut self) -> &'static [u8] {
        let len = self.number() as usize;
        self.bytes(len)
    }

    fn text(&mut self) -> &'static str {
        std::str::from_utf8(self.string()).unwrap_or_default()
    }
}

impl Way {
    fn other(self, seq: u32) -> Option<u32> {
        let two = if seq >= THREE { seq - THREE } else { seq.checked_sub(TWO)? };
        let (a, b) = (two >> 8 & 0xff, two & 0xff);
        match self {
            Way::Same => Some(seq),
            Way::High => (a >= 0xa1 && b >= 0xa1).then(|| TWO + ((a - 0x80) << 8) + b - 0x80),
            Way::ShiftJis => {
                // (there are two rows for each first byte)
                if b == 0x7f || a >= 0xf0 {
                    return None;
                }
                let row = a.checked_sub(if a >= 0xe0 { 0xc1 } else { 0x81 })? * 2 + u32::from(b >= 0x9f);
                let col = b.checked_sub(if b >= 0x9f { 0x9f } else if b > 0x7f { 0x41 } else { 0x40 })?;
                Some(TWO + ((row + 0x21) << 8) + col + 0x21)
            }
        }
    }
}

impl Table {
    /// A table with a sequence for each character.
    fn of(chars: FxHashMap<u32, u32>) -> Table {
        let mut lengths = vec![0; 256];
        for &seq in chars.keys() {
            let (len, first) = match seq {
                0..TWO => (1, seq),
                TWO..THREE => (2, (seq - TWO) >> 8),
                _ => (3, (seq - THREE) >> 16),
            };
            if let Some(l) = lengths.get_mut(first as usize) {
                *l = len;
            }
        }
        let seqs = chars.iter().filter(|(_, c)| **c < SEVERAL).map(|(s, c)| (*c, *s)).collect();
        Table { chars, seqs, lengths, ..Table::default() }
    }

    fn read(e: &Encoding) -> Table {
        // (these tables stay until the end of the program anyway)
        let data = inflate(e.data, Wrap::Zlib).unwrap_or_default();
        let mut r = Reader(data.leak());
        let mut chars = FxHashMap::default();
        let (mut seq, mut last) = (0u32, -1i64);
        for _ in 0..r.number() {
            seq += r.number();
            for _ in 0..r.number() {
                let len = if seq < TWO { 1 } else if seq < THREE { 2 } else { 3 };
                let base = e.based.iter().find(|b| b.len == len);
                let other = base.and_then(|b| all().get(b.index)?.table().chars.get(&b.way.other(seq)?).copied());
                last = other.map_or(last + 1, i64::from) + r.signed();
                chars.insert(seq, last as u32);
                seq += 1;
            }
        }
        let several = (0..r.number()).map(|_| (0..r.number()).map(|_| r.number()).collect()).collect();
        let mut not_encoded = Vec::new();
        let mut next = 0;
        for _ in 0..r.number() {
            let first = next + r.number();
            next = first + r.number();
            not_encoded.push(first..next);
        }
        let mut used = chars.clone();
        used.retain(|s, _| !not_encoded.iter().any(|r| r.contains(s)));
        let mut table = Table { several, seqs: Table::of(used).seqs, ..Table::of(chars) };
        let mut c = 0;
        for _ in 0..r.number() {
            c += r.number();
            table.seqs.insert(c, r.number());
        }
        table
    }

    /// Does a character that starts with this byte exist?
    fn is_start(&self, first: u8) -> bool {
        let starts = self.starts.get_or_init(|| {
            let mut starts = [false; 256];
            let mut text = Vec::new();
            for c in self.seqs.keys() {
                text.clear();
                push_char(&mut text, (*c).into());
                starts[usize::from(text[0])] = true;
            }
            starts
        });
        starts[usize::from(first)]
    }
}

impl Encoding {
    fn table(&self) -> &Table {
        self.table.get_or_init(|| Table::read(self))
    }

    /// Length of the sequences that start with a byte, or 0 if there are none.
    pub fn sequence_len(&self, first: u8) -> usize {
        self.table().lengths.get(usize::from(first)).copied().unwrap_or(0).into()
    }

    /// Convert bytes to text.
    pub fn decode(&self, data: &[u8], out: &mut Vec<u8>) -> Stop {
        let table = self.table();
        let mut at = 0;
        while let Some(&first) = data.get(at) {
            let len = usize::from(table.lengths.get(usize::from(first)).copied().unwrap_or(0));
            let Some(bytes) = data.get(at..at + len) else { return Stop::Partial(at) };
            let seq = match *bytes {
                [a] => u32::from(a),
                [a, b] => TWO + u32::from_be_bytes([0, 0, a, b]),
                [a, b, c] => THREE + u32::from_be_bytes([0, a, b, c]),
                _ => return Stop::Bad(at, 1),
            };
            match table.chars.get(&seq) {
                Some(&c) if c < SEVERAL => push_char(out, c.into()),
                Some(&c) => {
                    let several = table.several.get((c - SEVERAL) as usize);
                    several.into_iter().flatten().for_each(|&c| push_char(out, c.into()));
                }
                None => return Stop::Bad(at, 1),
            }
            at += len;
        }
        Stop::End
    }

    /// Convert text to bytes.
    pub fn encode(&self, text: &[u8], out: &mut Vec<u8>) -> Stop {
        let table = self.table();
        let mut at = 0;
        while at < text.len() {
            let (c, len) = decode_char(&text[at..]);
            // (the first byte alone decides this in Perl)
            if c.is_none() && at + char_len(text[at]) > text.len() && table.is_start(text[at]) {
                return Stop::Partial(at);
            }
            let seq = c.and_then(|c| u32::try_from(c).ok()).and_then(|c| table.seqs.get(&c));
            match seq.copied() {
                Some(seq @ 0..TWO) => out.push(seq as u8),
                Some(seq @ TWO..THREE) => out.extend(&(seq - TWO).to_be_bytes()[2..]),
                Some(seq) => out.extend(&(seq - THREE).to_be_bytes()[1..]),
                None => return Stop::Bad(at, len.max(1)),
            }
            at += len;
        }
        Stop::End
    }
}

/// Is this a character that "UTF-8" (with a hyphen) doesn't allow?
fn is_illegal(c: u64) -> bool {
    matches!(c, 0xd800..=0xdfff) || c > MAX_UNICODE || is_noncharacter(c)
}

/// Check UTF-8 that comes from elsewhere, and copy the valid characters. If this isn't `strict`, all characters are
/// valid that Perl can have.
pub fn decode_utf8(data: &[u8], strict: bool, out: &mut Vec<u8>) -> Stop {
    let mut at = 0;
    while let Some(&first) = data.get(at) {
        let start = at;
        if first < 0x80 {
            let len = data[at..].iter().position(|b| *b >= 0x80).unwrap_or(data.len() - at);
            at += len;
            out.extend_from_slice(&data[start..at]);
            continue;
        }
        let (c, len) = decode_char(&data[at..]);
        match c {
            Some(c) if !(strict && is_illegal(c)) => out.extend_from_slice(&data[start..start + len]),
            Some(_) => return Stop::Bad(at, len),
            None => {
                let is_partial = is_start_of_char(&data[at..], strict);
                return if is_partial { Stop::Partial(at) } else { Stop::Bad(at, len.max(1)) };
            }
        }
        at += len;
    }
    Stop::End
}

/// Copy text whose characters are allowed in "UTF-8" (with a hyphen).
pub fn encode_utf8(text: &[u8], out: &mut Vec<u8>) -> Stop {
    let mut at = 0;
    while at < text.len() {
        let (c, len) = decode_char(&text[at..]);
        if c.is_none() && is_start_of_char(&text[at..], true) {
            return Stop::Partial(at);
        }
        if c.is_none_or(is_illegal) {
            return Stop::Bad(at, len.max(1));
        }
        out.extend_from_slice(&text[at..at + len]);
        at += len;
    }
    Stop::End
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(name: &str) -> &'static Encoding {
        all().iter().find(|e| e.name == name).unwrap()
    }

    /// Every character that a table has can be read again, and nothing panics for bytes that aren't in it.
    #[test]
    fn tables_in_both_directions() {
        assert_eq!(all().len(), 103);
        for e in all() {
            for first in 0..=255 {
                for rest in [&[][..], &[0x21], &[0xa1], &[0xa2, 0xa3]] {
                    let data = [&[first][..], rest].concat();
                    let (mut text, mut again, mut same) = (Vec::new(), Vec::new(), Vec::new());
                    e.decode(&data, &mut text);
                    e.encode(&text, &mut again);
                    e.decode(&again, &mut same);
                    assert!(text.starts_with(&same), "{} {data:x?}", e.name);
                }
            }
        }
    }

    /// perl -MEncode -e 'print encode("UTF-8", decode("cp437", "\x80\xe1"))'
    #[test]
    fn characters_of_tables() {
        let decode = |name: &str, data: &[u8]| {
            let mut out = Vec::new();
            find(name).decode(data, &mut out);
            String::from_utf8(out).unwrap()
        };
        assert_eq!(decode("cp437", b"\x80\xe1"), "\u{c7}\u{df}");
        assert_eq!(decode("koi8-r", b"\xf0\xd2"), "\u{41f}\u{440}");
        assert_eq!(decode("big5-eten", b"\xa4\x40"), "\u{4e00}");
        assert_eq!(decode("MacRoman", b"\x8e\xdb"), "\u{e9}\u{20ac}");
        assert_eq!(decode("cp37", b"\x81"), "a");
    }
}
