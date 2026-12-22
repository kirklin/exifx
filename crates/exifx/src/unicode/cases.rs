// SPDX-License-Identifier: GPL-3.0-or-later
//! Upper and lower case.

use super::hex;
use crate::unicode::utf8::{decode_char, push_char};
use crate::value::Str;
use rustc_hash::FxHashMap;
use std::sync::LazyLock;

/// Letters that change in upper case, lower case, at the start of words, and when the case is ignored: "first count step
/// new", or "char new..." if it becomes more than one character.
static TABLES: &str = include_str!("cases.txt");

/// How a letter is changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Case {
    /// `uc`
    Upper,
    /// `lc`
    Lower,
    /// `ucfirst`
    Title,
    /// `fc`, for comparing texts without regard to case
    Fold,
}

/// Letters that change, all of them in the same way.
struct Run {
    first: u32,
    count: u32,
    step: u32,
    /// The first letter after the change
    new: u32,
}

#[derive(Default)]
struct Map {
    runs: Vec<Run>,
    /// Letters that become more than one
    more: FxHashMap<u32, Vec<u32>>,
}

static MAPS: LazyLock<[Map; 4]> = LazyLock::new(|| {
    let mut maps = <[Map; 4]>::default();
    let mut current = 0;
    let mut started = false;
    for line in TABLES.lines() {
        if line.starts_with(['u', 'l', 't']) || line == "fold" {
            current += usize::from(std::mem::replace(&mut started, true));
            continue;
        }
        let numbers: Vec<u32> = line.split(' ').map(hex).collect();
        let map = &mut maps[current.min(3)];
        match numbers[..] {
            [first, count, step, new] if map.more.is_empty() && step <= 2 => map.runs.push(Run { first, count, step, new }),
            [c, ref new @ ..] => drop(map.more.insert(c, new.to_vec())),
            [] => {}
        }
    }
    maps
});

/// What becomes of a character.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Changed {
    One(u32),
    More(&'static [u32]),
}

impl Changed {
    /// The characters.
    pub fn chars(self) -> impl Iterator<Item = u32> {
        let (one, more) = match self {
            Changed::One(c) => (Some(c), &[][..]),
            Changed::More(l) => (None, l),
        };
        one.into_iter().chain(more.iter().copied())
    }
}

/// Change a character.
pub fn map(c: u32, case: Case) -> Changed {
    if c < 0x80 {
        let changed = match (c as u8, case) {
            (b'a'..=b'z', Case::Upper | Case::Title) | (b'A'..=b'Z', Case::Lower | Case::Fold) => c ^ 0x20,
            _ => c,
        };
        return Changed::One(changed);
    }
    let map = &MAPS[case as usize];
    let i = map.runs.partition_point(|r| r.first <= c);
    if let Some(r) = i.checked_sub(1).and_then(|i| map.runs.get(i)) {
        let distance = c - r.first;
        if distance.is_multiple_of(r.step.max(1)) && distance / r.step.max(1) < r.count {
            return Changed::One(r.new + distance);
        }
    }
    map.more.get(&c).map_or(Changed::One(c), |l| Changed::More(l))
}

/// Letters that become more than one if the case is ignored, and what they become.
pub fn long_folds() -> impl Iterator<Item = (u32, &'static [u32])> {
    MAPS[Case::Fold as usize].more.iter().map(|(c, l)| (*c, &l[..]))
}

/// The letters that are the same if the case is ignored, by the one that `fc` returns for them.
static GROUPS: LazyLock<FxHashMap<u32, Vec<u32>>> = LazyLock::new(|| {
    let mut groups: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
    for r in &MAPS[Case::Fold as usize].runs {
        for i in 0..r.count {
            let (from, to) = (r.first + i * r.step, r.new + i * r.step);
            groups.entry(to).or_insert_with(|| vec![to]).push(from);
        }
    }
    // (some that stand for several letters are the same as each other)
    for (c, l) in long_folds() {
        let others = long_folds().filter(|(other, m)| *other != c && *m == l).map(|(other, _)| other);
        let same: Vec<u32> = std::iter::once(c).chain(others).collect();
        if same.len() > 1 {
            groups.insert(c, same);
        }
    }
    groups
});

/// Groups of letters that are the same if the case is ignored.
pub fn groups() -> impl Iterator<Item = &'static Vec<u32>> {
    GROUPS.values()
}

/// All characters that are the same as this one if the case is ignored, including itself. (Those that become more
/// than one letter aren't considered here.)
pub fn same_letters(c: u32) -> Vec<u32> {
    let Changed::One(folded) = map(c, Case::Fold) else { return GROUPS.get(&c).cloned().unwrap_or_else(|| vec![c]) };
    GROUPS.get(&folded).cloned().unwrap_or_else(|| vec![c])
}

fn push_changed(out: &mut Vec<u8>, c: u64, case: Case) {
    match u32::try_from(c) {
        Ok(c) => map(c, case).chars().for_each(|c| push_char(out, c.into())),
        Err(_) => push_char(out, c),
    }
}

/// Change all characters of a string. The result is in UTF-8 unless nothing changes.
pub fn change(s: &Str, case: Case) -> Str {
    if s.is_ascii() {
        let is_upper = matches!(case, Case::Upper | Case::Title);
        let new = if is_upper { s.to_ascii_uppercase() } else { s.to_ascii_lowercase() };
        return Str::from(new).with_utf8(s.is_utf8());
    }
    let mut out = Vec::with_capacity(s.len() + 8);
    // (a small iota below a letter becomes a letter of its own, after the other marks)
    let mut has_iota = false;
    for c in s.chars() {
        if has_iota && !super::properties::has("m", c) {
            push_changed(&mut out, IOTA_BELOW, case);
            has_iota = false;
        }
        if c == IOTA_BELOW && case == Case::Upper {
            has_iota = true;
        } else {
            push_changed(&mut out, c, case);
        }
    }
    if has_iota {
        push_changed(&mut out, IOTA_BELOW, case);
    }
    Str::utf8(out)
}

/// COMBINING GREEK YPOGEGRAMMENI
const IOTA_BELOW: u64 = 0x345;

/// Change the first character of a string in UTF-8.
pub fn change_first(s: &Str, case: Case) -> Str {
    let (Some(c), len) = decode_char(s) else { return s.clone() };
    let mut out = Vec::with_capacity(s.len() + 8);
    push_changed(&mut out, c, case);
    out.extend_from_slice(&s[len..]);
    Str::utf8(out)
}

/// A letter at the start of a word (`ucfirst`).
pub fn title_case(c: char) -> String {
    map(c.into(), Case::Title).chars().filter_map(char::from_u32).collect()
}

/// `lc`, `uc`... for a string of bytes, if it has to follow the rules of Unicode (`use feature 'unicode_strings'`). The
/// result is in UTF-8 only if there is a character that doesn't fit into a byte.
pub fn change_bytes(s: &Str, case: Case, only_first: bool) -> Str {
    if s.is_utf8() || s.is_ascii() {
        return match (case, only_first) {
            (Case::Upper | Case::Title, true) => s.ucfirst(),
            (_, true) => s.lcfirst(),
            _ => change(s, case),
        };
    }
    let text = s.upgraded();
    let new = if only_first { change_first(&text, case) } else { change(&text, case) };
    new.downgraded().unwrap_or(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All characters up to U+1FFFF with another title case than upper case, as in Perl 5.34.
    #[test]
    fn title_cases() {
        let text = |c: u32, case| map(c, case).chars().filter_map(char::from_u32).collect::<String>();
        let all: Vec<(u32, String)> = (0x80..0x2_0000)
            .filter(|c| text(*c, Case::Title) != text(*c, Case::Upper))
            .map(|c| (c, text(c, Case::Title)))
            .collect();
        assert_eq!(all.len(), 135);
        // (a checksum of the list "df 53 73;1c4 1c5;...")
        let hex = |s: &str| s.chars().map(|c| format!("{:x}", c as u32)).collect::<Vec<_>>().join(" ");
        let list: String = all.iter().map(|(c, title)| format!("{c:x} {};", hex(title))).collect();
        assert_eq!(list.bytes().fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into())), 0xf17ad416);
    }

    /// Checksums of what `uc`, `lc`, `ucfirst` and `fc` make of all characters up to U+1FFFF in Perl 5.34.
    #[test]
    fn all_characters() {
        let sum = |case| {
            (0..0x2_0000).fold((0u32, 0u32), |(n, sum), c| {
                let mut l = map(c, case).chars().peekable();
                if l.peek() == Some(&c) {
                    return (n, sum);
                }
                (n + 1, l.fold(sum, |sum, c| sum.wrapping_mul(31).wrapping_add(c)))
            })
        };
        let sums = [Case::Upper, Case::Lower, Case::Title, Case::Fold].map(sum);
        assert_eq!(sums, SUMS);
    }

    /// Number of the characters whose result starts with another one, and a checksum of these results.
    const SUMS: [(u32, u32); 4] =
        [(1485, 3578479427), (1393, 2727156224), (1412, 2230444422), (1490, 3813892808)];

    #[test]
    fn letters() {
        assert_eq!(same_letters('k' as u32), [0x6b, 0x4b, 0x212a]);
        assert_eq!(same_letters(0x3a3), [0x3c3, 0x3a3, 0x3c2]);
        assert_eq!(same_letters('1' as u32), [0x31]);
        assert_eq!(same_letters(0xdf), [0xdf, 0x1e9e]);
        assert_eq!(title_case('\u{fb01}'), "Fi");
        let s = |t: &str| Str::utf8(t);
        assert_eq!(change(&s("Stra\u{df}e \u{3a3}"), Case::Upper), s("STRASSE \u{3a3}"));
        assert_eq!(change_first(&s("\u{e9}t\u{e9}"), Case::Title), s("\u{c9}t\u{e9}"));
        // bytes with the rules of Unicode
        let bytes = |b: &[u8]| Str::from(b);
        assert_eq!(change_bytes(&bytes(b"\xe9A"), Case::Upper, false), bytes(b"\xc9A"));
        assert!(!change_bytes(&bytes(b"\xe9A"), Case::Upper, false).is_utf8());
        assert_eq!(change_bytes(&bytes(b"\xff"), Case::Upper, false), s("\u{178}"));
    }
}
