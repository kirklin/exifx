// SPDX-License-Identifier: GPL-3.0-or-later
//! Normal forms of Unicode (the module `Unicode::Normalize`).

use super::{hex, properties};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::LazyLock;

/// Canonical decompositions, compatible ones (with "<"), the class of characters that combine, and those that aren't
/// composed.
static TABLES: &str = include_str!("decompositions.txt");

#[derive(Default)]
struct Tables {
    /// What a character consists of, and whether this is only a compatible one
    parts: FxHashMap<u32, (Vec<u32>, bool)>,
    /// Classes of characters that combine with the one before, for ranges in ascending order
    classes: Vec<(u32, u32, u8)>,
    /// Characters that aren't composed
    excluded: FxHashSet<u32>,
    composed: FxHashMap<(u32, u32), u32>,
}

static DATA: LazyLock<Tables> = LazyLock::new(|| {
    let mut t = Tables::default();
    let mut section = "";
    for line in TABLES.lines() {
        let Some((first, rest)) = line.split_once(' ') else {
            section = line;
            continue;
        };
        let first = hex(first);
        match section {
            "decompositions" => {
                let chars = rest.trim_start_matches('<').split(' ').map(hex).collect();
                t.parts.insert(first, (chars, rest.starts_with('<')));
            }
            "classes" => {
                let (last, class) = rest.split_once(' ').unwrap_or((rest, ""));
                t.classes.push((first, hex(last), class.parse().unwrap_or(0)));
            }
            _ => t.excluded.extend(first..=hex(rest)),
        }
    }
    for (c, (parts, compatible)) in &t.parts {
        if let ([a, b], false, false) = (&parts[..], compatible, t.excluded.contains(c)) {
            t.composed.insert((*a, *b), *c);
        }
    }
    t
});

/// The first syllable of Hangul, and the first letters of each kind
const SYLLABLES: u32 = 0xac00;
const LEADING: u32 = 0x1100;
const VOWELS: u32 = 0x1161;
const TRAILING: u32 = 0x11a7;
const LEADING_COUNT: u32 = 19;
const VOWEL_COUNT: u32 = 21;
const TRAILING_COUNT: u32 = 28;
const SYLLABLE_COUNT: u32 = LEADING_COUNT * VOWEL_COUNT * TRAILING_COUNT;

/// A normal form.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    Nfd,
    Nfc,
    Nfkd,
    Nfkc,
}

impl Form {
    /// The form with a name such as "NFC" or "C".
    pub fn from_name(name: &[u8]) -> Option<Form> {
        Some(match name.strip_prefix(b"NF").unwrap_or(name) {
            b"D" => Form::Nfd,
            b"C" => Form::Nfc,
            b"KD" => Form::Nfkd,
            b"KC" => Form::Nfkc,
            _ => return None,
        })
    }

    fn is_compatible(self) -> bool {
        matches!(self, Form::Nfkd | Form::Nfkc)
    }

    fn is_composed(self) -> bool {
        matches!(self, Form::Nfc | Form::Nfkc)
    }
}

/// The class of a character that combines with the one before, or 0.
pub fn combining_class(c: u32) -> u8 {
    if c < 0x300 {
        return 0;
    }
    let i = DATA.classes.partition_point(|r| r.0 <= c);
    i.checked_sub(1).and_then(|i| DATA.classes.get(i)).filter(|r| c <= r.1).map_or(0, |r| r.2)
}

/// What a character consists of. `None` if it can't be decomposed.
pub fn parts(c: u32, compatible: bool) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    push_parts(&mut out, c, compatible);
    (out != [c]).then_some(out)
}

fn push_parts(out: &mut Vec<u32>, c: u32, compatible: bool) {
    if let Some(i) = c.checked_sub(SYLLABLES).filter(|i| *i < SYLLABLE_COUNT) {
        out.push(LEADING + i / (VOWEL_COUNT * TRAILING_COUNT));
        out.push(VOWELS + i % (VOWEL_COUNT * TRAILING_COUNT) / TRAILING_COUNT);
        out.extend(Some(TRAILING + i % TRAILING_COUNT).filter(|t| *t > TRAILING));
        return;
    }
    match DATA.parts.get(&c).filter(|(_, only_compatible)| compatible || !only_compatible) {
        // (parts can be made of parts, but only few times)
        Some((parts, _)) => parts.iter().for_each(|p| push_parts(out, *p, compatible)),
        None => out.push(c),
    }
}

/// Replace all characters by what they consist of.
pub fn decompose(chars: &[u32], compatible: bool) -> Vec<u32> {
    let mut out = Vec::with_capacity(chars.len() + 8);
    for &c in chars {
        if c < 0xa0 { out.push(c) } else { push_parts(&mut out, c, compatible) }
    }
    out
}

/// Put characters that combine with the same one into the standard order.
pub fn reorder(chars: &mut [u32]) {
    let mut i = 0;
    while i < chars.len() {
        if combining_class(chars[i]) == 0 {
            i += 1;
            continue;
        }
        let len = chars[i..].iter().take_while(|c| combining_class(**c) != 0).count();
        chars[i..i + len].sort_by_key(|c| combining_class(*c));
        i += len;
    }
}

/// The character that consists of two others.
pub fn composite(a: u32, b: u32) -> Option<u32> {
    if let (Some(l), Some(v)) = (a.checked_sub(LEADING), b.checked_sub(VOWELS)) {
        if l < LEADING_COUNT && v < VOWEL_COUNT {
            return Some(SYLLABLES + (l * VOWEL_COUNT + v) * TRAILING_COUNT);
        }
    }
    if let (Some(s), Some(t)) = (a.checked_sub(SYLLABLES), b.checked_sub(TRAILING)) {
        if s < SYLLABLE_COUNT && s % TRAILING_COUNT == 0 && (1..TRAILING_COUNT).contains(&t) {
            return Some(a + t);
        }
    }
    DATA.composed.get(&(a, b)).copied()
}

/// Combine characters with those before them. If `contiguous` is set, only with the one directly before.
pub fn compose(chars: &[u32], contiguous: bool) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::with_capacity(chars.len());
    // the last character with which others can combine, and the class of the last one that didn't
    let mut start: Option<usize> = None;
    let mut last_class = 0;
    for &c in chars {
        let class = combining_class(c);
        if let Some(at) = start {
            let is_next = out.len() == at + 1;
            let is_blocked = !is_next && (contiguous || last_class == 0 || last_class >= class);
            if let Some(new) = composite(out[at], c).filter(|_| !is_blocked) {
                out[at] = new;
                continue;
            }
        }
        if class == 0 {
            start = Some(out.len());
        }
        last_class = class;
        out.push(c);
    }
    out
}

/// Change characters to a normal form.
pub fn normalize(chars: &[u32], form: Form) -> Vec<u32> {
    let mut out = decompose(chars, form.is_compatible());
    reorder(&mut out);
    if form.is_composed() { compose(&out, false) } else { out }
}

/// Are characters in a normal form? `None` if this can't be known without changing them.
pub fn check(chars: &[u32], form: Form) -> Option<bool> {
    let property = match form {
        Form::Nfd => "nfdqc",
        Form::Nfc => "nfcqc",
        Form::Nfkd => "nfkdqc",
        Form::Nfkc => "nfkcqc",
    };
    let mut last_class = 0;
    let mut is_known = true;
    for &c in chars {
        let class = combining_class(c);
        if class != 0 && last_class > class {
            return Some(false);
        }
        last_class = class;
        if c < 0xa0 {
            continue;
        }
        if properties::has(&format!("{property}=n"), c.into()) {
            return Some(false);
        }
        if form.is_composed() && properties::has(&format!("{property}=m"), c.into()) {
            is_known = false;
        }
    }
    is_known.then_some(true)
}

/// Is this a character that isn't composed because of the list of exceptions in Unicode?
pub fn is_excluded(c: u32) -> bool {
    DATA.excluded.contains(&c) && !is_singleton(c) && !is_non_starter(c)
}

/// Does this character stand for exactly one other?
pub fn is_singleton(c: u32) -> bool {
    DATA.parts.get(&c).is_some_and(|(parts, compatible)| !compatible && parts.len() == 1)
}

/// Does this character combine with others, or does it start with one that does, although it consists of more
/// than one?
pub fn is_non_starter(c: u32) -> bool {
    let first = |parts: &Vec<u32>| parts.first().is_some_and(|p| combining_class(*p) != 0);
    DATA.parts.get(&c).is_some_and(|(parts, compatible)| {
        !compatible && parts.len() > 1 && (combining_class(c) != 0 || first(parts))
    })
}

/// Can this character be the second one of a composition?
pub fn is_second(c: u32) -> bool {
    let is_hangul = (VOWELS..VOWELS + VOWEL_COUNT).contains(&c) || (TRAILING + 1..TRAILING + TRAILING_COUNT).contains(&c);
    is_hangul || DATA.composed.keys().any(|(_, second)| *second == c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str, form: Form) -> String {
        let chars: Vec<u32> = s.chars().map(u32::from).collect();
        normalize(&chars, form).into_iter().filter_map(char::from_u32).collect()
    }

    /// Results of `NFD`, `NFC`, `NFKD` and `NFKC` in Perl.
    #[test]
    fn forms() {
        for (s, want) in [
            ("abc", ["abc"; 4]),
            ("\u{e9}", ["e\u{301}", "\u{e9}", "e\u{301}", "\u{e9}"]),
            ("e\u{301}\u{323}", ["e\u{323}\u{301}", "\u{1eb9}\u{301}", "e\u{323}\u{301}", "\u{1eb9}\u{301}"]),
            ("\u{1e14}", ["E\u{304}\u{300}", "\u{1e14}", "E\u{304}\u{300}", "\u{1e14}"]),
            ("\u{fb01}\u{b2}", ["\u{fb01}\u{b2}", "\u{fb01}\u{b2}", "fi2", "fi2"]),
            ("\u{ac01}", ["\u{1100}\u{1161}\u{11a8}", "\u{ac01}", "\u{1100}\u{1161}\u{11a8}", "\u{ac01}"]),
            ("\u{212b}", ["A\u{30a}", "\u{c5}", "A\u{30a}", "\u{c5}"]),
            ("\u{958}", ["\u{915}\u{93c}"; 4]),
        ] {
            let got = [Form::Nfd, Form::Nfc, Form::Nfkd, Form::Nfkc].map(|f| text(s, f));
            assert_eq!(got, want, "{s:?}");
        }
    }

    #[test]
    fn checks() {
        let check = |s: &str, form| super::check(&s.chars().map(u32::from).collect::<Vec<_>>(), form);
        assert_eq!(check("\u{e9}", Form::Nfd), Some(false));
        assert_eq!(check("\u{e9}", Form::Nfc), Some(true));
        assert_eq!(check("e\u{301}", Form::Nfc), None);
        assert_eq!(check("a\u{301}\u{323}", Form::Nfd), Some(false));
        assert_eq!((combining_class(0x301), combining_class(0x323), combining_class(0x41)), (230, 220, 0));
        assert!(is_singleton(0x212b) && is_excluded(0x958) && is_non_starter(0x344) && is_second(0x301));
    }
}
