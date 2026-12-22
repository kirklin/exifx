// SPDX-License-Identifier: GPL-3.0-or-later
//! Names of characters (`\N{EURO SIGN}`, the module `charnames`).

use super::{hex, normalize, properties};
use crate::codec::zlib::{inflate, Wrap};
use rustc_hash::FxHashMap;
use std::sync::LazyLock;

/// Names of characters, compressed by zlib. A line has the distance from the character before (or the character with "="),
/// more characters if this is a sequence, a tab, and the name.
static TABLE: &[u8] = include_bytes!("names.z");

struct Names {
    chars: FxHashMap<&'static str, Vec<u32>>,
    names: FxHashMap<u32, &'static str>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    // (this is needed until the end of the program)
    let text: &'static str = text().leak();
    let mut names = Names { chars: FxHashMap::default(), names: FxHashMap::default() };
    for (chars, name) in entries(text) {
        if let [c] = chars[..] {
            names.names.entry(c).or_insert(name);
        }
        names.chars.entry(name).or_insert(chars);
    }
    names
});

fn text() -> String {
    inflate(TABLE, Wrap::Zlib).and_then(|t| String::from_utf8(t).ok()).unwrap_or_default()
}

/// All characters with their names.
fn entries(text: &str) -> impl Iterator<Item = (Vec<u32>, &str)> {
    let mut last = 0;
    text.lines().filter_map(|line| line.split_once('\t')).map(move |(chars, name)| {
        let (chars, is_absolute) = chars.strip_suffix('=').map_or((chars, false), |c| (c, true));
        let mut chars: Vec<u32> = chars.split(' ').map(hex).collect();
        if let Some(first) = chars.first_mut() {
            *first += if is_absolute { 0 } else { last };
            last = *first;
        }
        (chars, name)
    })
}

/// The names in the form that the module `_charnames` reads: the numbers of the characters, the name on the next line,
/// and an empty line.
pub fn table() -> String {
    let numbers = |chars: Vec<u32>| chars.iter().map(|c| format!("{c:05X}")).collect::<Vec<_>>().join(" ");
    entries(&text()).map(|(chars, name)| format!("{}\n{name}\n\n", numbers(chars))).collect()
}

/// Names that end with the number of the character: the start of the name, and a property of these characters
const NUMBERED: [(&str, &str); 3] = [
    ("CJK UNIFIED IDEOGRAPH-", "uideo"),
    ("CJK COMPATIBILITY IDEOGRAPH-", "ideo"),
    ("TANGUT IDEOGRAPH-", "sc=tang"),
];

/// Names of the letters in syllables of Hangul
const LEADING: [&str; 19] =
    ["G", "GG", "N", "D", "DD", "R", "M", "B", "BB", "S", "SS", "", "J", "JJ", "C", "K", "T", "P", "H"];
const VOWELS: [&str; 21] = [
    "A", "AE", "YA", "YAE", "EO", "E", "YEO", "YE", "O", "WA", "WAE", "OE", "YO", "U", "WEO", "WE", "WI", "YU", "EU", "YI", "I",
];
const TRAILING: [&str; 28] = [
    "", "G", "GG", "GS", "N", "NJ", "NH", "D", "L", "LG", "LM", "LB", "LS", "LT", "LP", "LH", "M", "B", "BS", "S", "SS", "NG",
    "J", "C", "K", "T", "P", "H",
];

/// The characters with a name. There is more than one for sequences such as "KEYCAP DIGIT ONE".
pub fn by_name(name: &str) -> Option<Vec<u32>> {
    if let Some(chars) = NAMES.chars.get(name) {
        return Some(chars.clone());
    }
    for (start, property) in NUMBERED {
        if let Some(digits) = name.strip_prefix(start) {
            let c = u32::from_str_radix(digits, 16).ok()?;
            let is_same = format!("{c:04X}") == digits && NAMES.names.get(&c).is_none_or(|n| *n == name);
            return (is_same && properties::has(property, c.into())).then(|| vec![c]);
        }
    }
    let syllable = name.strip_prefix("HANGUL SYLLABLE ")?;
    (0xac00..0xd7a4).find(|c| hangul(*c) == syllable).map(|c| vec![c])
}

/// Name of a syllable of Hangul
fn hangul(c: u32) -> String {
    let i = (c - 0xac00) as usize;
    let part = |l: &[&'static str], i: usize| l.get(i).copied().unwrap_or("");
    [part(&LEADING, i / 588), part(&VOWELS, i % 588 / 28), part(&TRAILING, i % 28)].concat()
}

/// The name of a character.
pub fn name_of(c: u32) -> Option<String> {
    if let Some(name) = NAMES.names.get(&c) {
        return Some(name.to_string());
    }
    if (0xac00..0xd7a4).contains(&c) {
        return Some(format!("HANGUL SYLLABLE {}", hangul(c)));
    }
    let is_compatible = normalize::is_singleton(c);
    let numbered = NUMBERED.iter().find(|(start, property)| {
        properties::has(property, c.into()) && start.contains("COMPATIBILITY") == is_compatible
    });
    numbered.map(|(start, _)| format!("{start}{c:04X}"))
}

/// The characters for what is in `\N{...}`, following the rules of `use charnames qw(:full :short)`: a name, or a
/// script and the name of a letter ("greek:alpha").
pub fn lookup(name: &[u8]) -> Option<Vec<u32>> {
    let name = std::str::from_utf8(name).ok()?;
    by_name(name).or_else(|| {
        let (script, letter) = name.split_once(':')?;
        by_script(script, letter)
    })
}

/// A letter of a script, which is a capital letter unless the name is in lower case.
pub fn by_script(script: &str, letter: &str) -> Option<Vec<u32>> {
    let script = script.to_ascii_uppercase();
    let case = if letter.chars().any(|c| c.is_ascii_uppercase()) { "CAPITAL" } else { "SMALL" };
    let letter = letter.to_ascii_uppercase();
    by_name(&format!("{script} {case} LETTER {letter}")).or_else(|| by_name(&format!("{script} LETTER {letter}")))
}

/// The characters with a name that isn't written exactly like in the table (`use charnames ':loose'`).
pub fn loosely(name: &str) -> Option<Vec<u32>> {
    static LOOSE: LazyLock<FxHashMap<String, &'static str>> =
        LazyLock::new(|| NAMES.chars.keys().map(|name| (loose(name), *name)).collect());
    let key = loose(name);
    LOOSE.get(&key).and_then(|name| by_name(name)).or_else(|| by_name(&name.to_ascii_uppercase()))
}

/// Remove what doesn't matter in a name.
fn loose(name: &str) -> String {
    let name = name.to_ascii_uppercase();
    let chars: Vec<char> = name.chars().collect();
    let is_word = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_ascii_alphanumeric());
    // (hyphens matter unless they are inside of a word)
    let keep = |i: usize| match chars[i] {
        ' ' | '_' => false,
        '-' => !(is_word(i.checked_sub(1)) && is_word(Some(i + 1))),
        _ => true,
    };
    (0..chars.len()).filter(|i| keep(*i)).map(|i| chars[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Results of `charnames::vianame` and `charnames::viacode` in Perl.
    #[test]
    fn known_names() {
        for (name, c) in [
            ("EURO SIGN", 0x20ac),
            ("LATIN SMALL LETTER E WITH ACUTE", 0xe9),
            ("CJK UNIFIED IDEOGRAPH-4E2D", 0x4e2d),
            ("HANGUL SYLLABLE GAG", 0xac01),
            ("NO-BREAK SPACE", 0xa0),
            ("CJK COMPATIBILITY IDEOGRAPH-F900", 0xf900),
        ] {
            assert_eq!(by_name(name), Some(vec![c]), "{name}");
            assert_eq!(name_of(c).as_deref(), Some(name));
        }
        assert_eq!(by_name("NBSP"), Some(vec![0xa0]));
        assert_eq!(by_name("KEYCAP DIGIT ONE"), Some(vec![0x31, 0xfe0f, 0x20e3]));
        assert_eq!(lookup(b"greek:alpha"), Some(vec![0x3b1]));
        assert_eq!(lookup(b"Greek:Alpha"), Some(vec![0x391]));
        assert_eq!(loosely("euro-sign"), Some(vec![0x20ac]));
        assert!(by_name("CJK UNIFIED IDEOGRAPH-41").is_none() && by_name("Euro sign").is_none() && lookup(b"x:y").is_none());
        assert!(name_of(0x378).is_none());
    }
}
