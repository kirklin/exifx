// SPDX-License-Identifier: GPL-3.0-or-later
//! Properties of characters (`\p{L}`).

use super::hex;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

/// A line for each set of characters: the names of the properties that it stands for, a tab, and the lengths of the ranges
/// that belong to it and don't, in turns, starting with those that don't. A name with "!" stands for all other characters,
/// and one with "&i" is for patterns that ignore the case of letters. Lines with "@" at the start have the other names
/// for the properties that take a value.
static TABLES: &str = include_str!("properties.txt");

/// A set of characters: the first character of each range that belongs to it, and of each that doesn't, in turns.
pub type Ranges = Arc<[u32]>;

/// Where the lines of the table are.
struct Index {
    /// The lengths of the ranges by the name of a property, and whether it stands for all others
    sets: FxHashMap<&'static str, (&'static str, bool)>,
    /// Standard names of properties that have a value
    aliases: FxHashMap<&'static str, &'static str>,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let mut index = Index { sets: FxHashMap::default(), aliases: FxHashMap::default() };
    for line in TABLES.lines() {
        let (names, lengths) = line.split_once('\t').unwrap_or((line, ""));
        if let Some(name) = names.strip_prefix('@') {
            index.aliases.extend(lengths.split(' ').map(|alias| (alias, name)));
            continue;
        }
        for name in names.split(' ') {
            match name.strip_prefix('!') {
                Some(name) => index.sets.insert(name, (lengths, true)),
                None => index.sets.insert(name, (lengths, false)),
            };
        }
    }
    index
});

/// The characters with a property, given by its name or in the form "Script=Latin". `fold` is set if the case of
/// letters is ignored. `None` if there is no property with this name.
pub fn lookup(name: &[u8], fold: bool) -> Option<Ranges> {
    thread_local!(static USED: RefCell<FxHashMap<(Vec<u8>, bool), Option<Ranges>>> = RefCell::default());
    let key = (name.to_vec(), fold);
    if let Some(found) = USED.with_borrow(|used| used.get(&key).cloned()) {
        return found;
    }
    let found = find(&standard_name(name)?, fold);
    USED.with_borrow_mut(|used| used.insert(key, found.clone()));
    found
}

fn find(name: &str, fold: bool) -> Option<Ranges> {
    let sets = &INDEX.sets;
    let row = if fold { sets.get(&*format!("{name}&i")) } else { None };
    let Some((lengths, is_other)) = row.or_else(|| sets.get(name)) else {
        return find(name.strip_prefix("is")?, fold);
    };
    let mut at = 0u32;
    let mut starts: Vec<u32> = lengths
        .split(' ')
        .filter(|n| !n.is_empty())
        .map(|n| {
            at = at.saturating_add(hex(n));
            at
        })
        .collect();
    if *is_other {
        // (everything that was in the set isn't, and the other way round)
        if starts.first() == Some(&0) {
            starts.remove(0);
        } else {
            starts.insert(0, 0);
        }
    }
    Some(starts.into())
}

/// Remove what doesn't matter in a name.
fn loose(name: &str) -> String {
    // (Perl's own properties)
    if name.starts_with("_perl_") {
        return name.into();
    }
    name.chars().filter(|c| !matches!(c, '_' | '-') && !c.is_ascii_whitespace()).collect()
}

/// A name the way it is in the table.
fn standard_name(name: &[u8]) -> Option<String> {
    let name = std::str::from_utf8(name).ok()?.trim_ascii().to_ascii_lowercase();
    let Some((property, value)) = name.split_once(['=', ':']) else {
        // ("L_" is another name for "LC")
        let is_cased = matches!(&*name, "l_" | "isl_" | "is_l_");
        return Some(if is_cased { "l_".into() } else { loose(&name) });
    };
    let property = loose(property);
    let property = *INDEX.aliases.get(&*property).or_else(|| INDEX.aliases.get(property.strip_prefix("is")?))?;
    let value = value.trim_ascii();
    let value = match property {
        "gc" if value == "l_" => value.to_string(),
        "nv" | "age" | "in" | "ccc" => number(value, property == "nv").unwrap_or_else(|| loose(value)),
        _ => loose(value),
    };
    Some(format!("{property}={value}"))
}

/// A number in its standard form. A rational number can also be given with a decimal point.
fn number(value: &str, is_rational: bool) -> Option<String> {
    let (sign, digits) = match value.as_bytes().first()? {
        b'+' => ("", &value[1..]),
        b'-' => ("-", &value[1..]),
        _ => ("", value),
    };
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    let plain = |s: &str| {
        let s = s.trim_start_matches('0');
        if s.is_empty() || s.starts_with(['.', '/']) { format!("0{s}") } else { s.to_string() }
    };
    if let Some((n, d)) = digits.split_once('/') {
        return Some(format!("{sign}{}/{}", plain(n), plain(d)));
    }
    if !is_rational || digits.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("{sign}{}", plain(&digits)));
    }
    // (Perl compares three digits)
    let short = |n: f64| crate::value::num::fmt_e(n, 2, false, false);
    let wanted = digits.parse::<f64>().ok()?;
    if wanted.fract() == 0.0 {
        return Some(format!("{sign}{wanted}"));
    }
    let wanted = short(wanted);
    let is_same = |s: &&str| {
        let parts = s.split_once('/').and_then(|(n, d)| Some((n.parse::<f64>().ok()?, d.parse::<f64>().ok()?)));
        parts.is_some_and(|(n, d)| short(n / d) == wanted)
    };
    let found = INDEX.sets.keys().filter_map(|name| name.strip_prefix("nv=")).find(is_same)?;
    Some(format!("{sign}{found}"))
}

/// Is a character in a set?
pub fn contains(ranges: &[u32], c: u32) -> bool {
    ranges.partition_point(|start| *start <= c) % 2 == 1
}

/// Does a character have a property?
pub fn has(name: &str, c: u64) -> bool {
    let ranges = lookup(name.as_bytes(), false);
    ranges.is_some_and(|r| contains(&r, u32::try_from(c).unwrap_or(u32::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `chr($c) =~ /\p{$name}/` gives in Perl.
    #[test]
    fn known_properties() {
        for (name, yes, no) in [
            ("Lu", &['A', '\u{c9}', '\u{410}'][..], &['a', '1', '\u{1c5}'][..]),
            ("L_", &['A', 'a', '\u{1c5}'], &['1', '\u{aa}']),
            ("L&", &['A', 'a', '\u{1c5}'], &['1', '\u{aa}']),
            ("Script=Greek", &['\u{3b1}'], &['a', '\u{300}']),
            ("isGreek", &['\u{3b1}', '\u{342}'], &['a']),
            ("In Greek", &['\u{3b1}', '\u{378}'], &['a', '\u{1f00}']),
            ("Block: Basic_Latin", &['a', '\0'], &['\u{e9}']),
            ("Uppercase=No", &['a', '1'], &['A']),
            ("Numeric_Value: 0.5", &['\u{bd}'], &['5']),
            ("nv=1/2", &['\u{bd}'], &['5']),
            ("nv=05", &['5'], &['\u{bd}']),
            ("Age=1.1", &['a'], &['\u{20ac}']),
            ("Age=02.1", &['\u{20ac}'], &['a']),
            ("Present_In: 3.0", &['a', '\u{20ac}'], &['\u{220}']),
            ("ccc=230", &['\u{301}'], &['a']),
            ("ccc=Above", &['\u{301}'], &['a']),
            ("Any", &['a', '\u{10ffff}'], &[]),
            ("Cn", &['\u{378}'], &['a']),
            ("XPosixPunct", &['$', '\u{2013}'], &['a']),
        ] {
            for (list, want) in [(yes, true), (no, false)] {
                for c in list {
                    assert_eq!(has(name, u64::from(*c)), want, "{name} {c:?}");
                }
            }
        }
        assert!(contains(&lookup(b"Lu", true).unwrap(), 'a' as u32));
        assert!(lookup(b"Foo", false).is_none() && lookup(b"Script=Foo", false).is_none() && lookup(b"", false).is_none());
        assert!(lookup(b"nv=0.123", false).is_none());
    }
}
