// SPDX-License-Identifier: GPL-3.0-or-later
//! `tr///`: transliteration.
//!
//! The lists of characters are written as in Perl, including ranges and escapes. In a raw
//! string this looks the same: `tr(&mut text, br"\0-\x1f\-", b" ", "s")`. Bytes that Rust has
//! unescaped are fine too, apart from backslashes.

use super::unicode::names;
use super::utf8::{decode_char, push_char};
use super::PStr;
use crate::pcat;

/// The character isn't in the list.
const UNCHANGED: i64 = -1;
const DELETE: i64 = -2;
/// The largest number of a character
const MAX: u64 = i64::MAX as u64;

/// A compiled transliteration.
#[derive(Clone, Debug)]
pub struct Tr {
    /// What to do with the characters that fit into a byte: the new character, or one of the constants above.
    map: [i64; 256],
    /// The same for all others in the list, in ascending order.
    rules: Vec<Rule>,
    /// Replace runs of the same new character by a single one.
    squeeze: bool,
    /// The text doesn't change: this only counts characters.
    count_only: bool,
}

/// What to do with the characters of a range.
#[derive(Clone, Copy, Debug)]
struct Rule {
    first: u64,
    last: u64,
    new: i64,
    /// The new characters are a range too, which starts with `new`.
    range: bool,
}

impl Rule {
    fn at(&self, c: u64) -> i64 {
        if self.range { self.new.saturating_add_unsigned(c - self.first) } else { self.new }
    }

    /// The same for a part of the range.
    fn part(&self, first: u64, last: u64) -> Rule {
        Rule { first, last, new: self.at(first), range: self.range }
    }
}

/// A list of characters: ranges, with the number of characters before each of them.
struct List(Vec<(u64, u64, u64)>);

impl List {
    fn new(ranges: impl IntoIterator<Item = (u64, u64)>) -> List {
        let mut count = 0u64;
        let with_count = |(first, last)| {
            let before = count;
            count = count.saturating_add(last - first + 1);
            (first, last, before)
        };
        List(ranges.into_iter().map(with_count).collect())
    }

    /// All characters that aren't in the list.
    fn complement(&self) -> List {
        let mut listed: Vec<(u64, u64)> = self.0.iter().map(|r| (r.0, r.1)).collect();
        listed.sort_unstable();
        let mut others = Vec::new();
        let mut next = 0;
        for (first, last) in listed {
            if first > next {
                others.push((next, first - 1));
            }
            next = next.max(last + 1);
        }
        if next <= MAX {
            others.push((next, MAX));
        }
        List::new(others)
    }
}

impl Tr {
    /// Compile `tr/from/to/flags`. Flags are c (complement the list), d (delete characters
    /// without replacement) and s (squeeze). `r` has no meaning here, because it only
    /// tells what the operator returns.
    pub fn new(from: &PStr, to: &PStr, flags: &str) -> Result<Tr, PStr> {
        let mut from = List::new(parse_list(from)?);
        let to = List::new(parse_list(to)?);
        let delete = flags.contains('d');
        let squeeze = flags.contains('s');
        if flags.contains('c') {
            from = from.complement();
        }
        // the rules for the characters of the first list, in its order
        let mut rules: Vec<Rule> = Vec::new();
        for &(first, last, before) in &from.0 {
            if to.0.is_empty() && !delete {
                rules.push(Rule { first, last, new: first as i64, range: true });
                continue;
            }
            let mut c = first;
            for &(new, new_last, new_before) in &to.0 {
                let count = new_last - new + 1;
                let index = before + (c - first);
                if index < new_before || index - new_before >= count {
                    continue;
                }
                let skipped = index - new_before;
                let end = last.min(c.saturating_add(count - skipped - 1));
                rules.push(Rule { first: c, last: end, new: (new + skipped) as i64, range: true });
                c = end + 1;
                if c > last {
                    break;
                }
            }
            if c <= last {
                let rest = to.0.last().filter(|_| !delete).map_or(DELETE, |r| r.1 as i64);
                rules.push(Rule { first: c, last, new: rest, range: false });
            }
        }
        let rules = without_overlap(rules);
        let mut map = [UNCHANGED; 256];
        for r in &rules {
            for c in r.first..=r.last.min(255) {
                map[c as usize] = r.at(c);
            }
        }
        let same = |r: &Rule| r.new == r.first as i64 && (r.range || r.first == r.last);
        let count_only = !squeeze && rules.iter().all(same);
        Ok(Tr { map, rules: rules.into_iter().filter(|r| r.last > 0xff).collect(), squeeze, count_only })
    }

    /// What to do with a character.
    fn change(&self, c: u64) -> i64 {
        if let Some(new) = self.map.get(c as usize) {
            return *new;
        }
        let i = self.rules.partition_point(|r| r.last < c);
        self.rules.get(i).filter(|r| r.first <= c).map_or(UNCHANGED, |r| r.at(c))
    }

    /// Change a text of bytes. Returns the number of characters that were in the list. A new character that isn't a
    /// byte is written as UTF-8.
    pub fn apply(&self, text: &mut Vec<u8>) -> usize {
        if self.count_only {
            return self.count(text);
        }
        let mut out = Vec::with_capacity(text.len());
        let push = |out: &mut Vec<u8>, c: u64| match u8::try_from(c) {
            Ok(b) => out.push(b),
            Err(_) => push_char(out, c),
        };
        let matches = self.replace(text.iter().map(|b| u64::from(*b)), &mut out, push);
        *text = out;
        matches
    }

    /// Replace the characters of a text. Returns the new one, and the number of characters that were in the list.
    pub fn apply_to(&self, text: &PStr) -> (PStr, usize) {
        // are there only bytes in the result?
        let is_wide = |new: i64| new > 0xff;
        if !text.is_utf8() && !text.iter().any(|b| is_wide(self.map[usize::from(*b)])) {
            let mut out = text.to_vec();
            let n = self.apply(&mut out);
            return (out.into(), n);
        }
        if self.count_only {
            return (text.clone(), self.count_chars(text));
        }
        let mut out = Vec::with_capacity(text.len());
        let n = self.replace(text.chars(), &mut out, push_char);
        (PStr::utf8(out), n)
    }

    fn replace(&self, text: impl Iterator<Item = u64>, out: &mut Vec<u8>, push: fn(&mut Vec<u8>, u64)) -> usize {
        let mut matches = 0;
        // length of the result after the last character that was replaced
        let mut replaced = None;
        let mut last = 0;
        for c in text {
            match self.change(c) {
                UNCHANGED => push(out, c),
                DELETE => matches += 1,
                new => {
                    matches += 1;
                    if self.squeeze && replaced == Some(out.len()) && last == new {
                        continue;
                    }
                    push(out, new as u64);
                    replaced = Some(out.len());
                    last = new;
                }
            }
        }
        matches
    }

    /// Number of bytes in the text that are in the list.
    pub fn count(&self, text: &[u8]) -> usize {
        text.iter().filter(|&&b| self.map[b as usize] != UNCHANGED).count()
    }

    /// Number of characters in the text that are in the list.
    pub fn count_chars(&self, text: &PStr) -> usize {
        if text.is_utf8() { text.chars().filter(|c| self.change(*c) != UNCHANGED).count() } else { self.count(text) }
    }
}

/// The same rules in ascending order. The first of several rules for a character counts.
fn without_overlap(rules: Vec<Rule>) -> Vec<Rule> {
    let mut sorted: Vec<Rule> = Vec::with_capacity(rules.len());
    for rule in rules {
        let mut i = sorted.partition_point(|r| r.last < rule.first);
        let mut first = rule.first;
        while first <= rule.last {
            let next = sorted.get(i).filter(|r| r.first <= rule.last).copied();
            let end = next.map_or(rule.last + 1, |r| r.first);
            if first < end {
                sorted.insert(i, rule.part(first, end - 1));
                i += 1;
            }
            let Some(next) = next else { break };
            first = next.last + 1;
            i += 1;
        }
    }
    sorted
}

/// `$text =~ tr/from/to/flags`: replace bytes in place, and return the number of bytes that
/// matched. Nothing happens if a range is invalid, use [`Tr::new`] if this is possible.
pub fn tr(text: &mut Vec<u8>, from: &[u8], to: &[u8], flags: &str) -> usize {
    Tr::new(&from.into(), &to.into(), flags).map_or(0, |t| t.apply(text))
}

/// `$text =~ tr/chars//dc`: keep only the bytes listed.
pub fn keep(text: &[u8], chars: &[u8]) -> PStr {
    let mut v = text.to_vec();
    tr(&mut v, chars, b"", "dc");
    v.into()
}

/// Read a list of characters, with ranges.
fn parse_list(src: &PStr) -> Result<Vec<(u64, u64)>, PStr> {
    let mut list = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let start = parse_char(src, &mut pos)?;
        // a minus at the end is a character
        if src.get(pos) != Some(&b'-') || pos + 1 >= src.len() {
            list.push((start, start));
            continue;
        }
        pos += 1;
        let end = parse_char(src, &mut pos)?;
        if start > end {
            let range = match (u8::try_from(start), u8::try_from(end)) {
                (Ok(a @ 0x20..=0x7e), Ok(b @ 0x20..=0x7e)) => format!("{}-{}", a as char, b as char),
                _ => format!("\\x{{{start:04X}}}-\\x{{{end:04X}}}"),
            };
            return Err(format!("Invalid range \"{range}\" in transliteration operator").into());
        }
        list.push((start, end));
        if src.get(pos) == Some(&b'-') && pos + 1 < src.len() {
            return Err("Ambiguous range in transliteration operator".into());
        }
    }
    Ok(list)
}

/// Read a character that stands for itself.
fn plain_char(src: &PStr, pos: &mut usize) -> u64 {
    match src[*pos] {
        b if !src.is_utf8() || b < 0x80 => {
            *pos += 1;
            b.into()
        }
        _ => {
            let (c, len) = decode_char(&src[*pos..]);
            *pos += len;
            c.unwrap_or(0xfffd)
        }
    }
}

/// Read one character, which can be escaped.
fn parse_char(src: &PStr, pos: &mut usize) -> Result<u64, PStr> {
    let Some(&b) = src.get(*pos) else { return Ok(0) };
    if b != b'\\' {
        return Ok(plain_char(src, pos));
    }
    *pos += 1;
    let Some(&b) = src.get(*pos) else { return Ok(b'\\'.into()) };
    if b >= 0x80 {
        return Ok(plain_char(src, pos));
    }
    *pos += 1;
    // digits at the current position
    let digits = |from: usize, radix: u32, max: usize| -> (u64, usize) {
        let digit = |b: &u8| (*b as char).to_digit(radix);
        let list = src[from.min(src.len())..].iter().map_while(digit).take(max);
        let add = |n: u64, d: u32| n.saturating_mul(radix.into()).saturating_add(d.into()).min(MAX);
        list.fold((0, 0), |(n, len), d| (add(n, d), len + 1))
    };
    // digits in braces
    let braces = |from: usize, radix: u32| -> Option<(u64, usize)> {
        let rest = src.get(from..).filter(|s| s.first() == Some(&b'{'))?;
        let end = rest.iter().position(|&b| b == b'}')?;
        Some((digits(from + 1, radix, end - 1).0, end + 1))
    };
    let (c, len) = match b {
        b'n' => (0x0a, 0),
        b'r' => (0x0d, 0),
        b't' => (0x09, 0),
        b'f' => (0x0c, 0),
        b'b' => (0x08, 0),
        b'a' => (0x07, 0),
        b'e' => (0x1b, 0),
        b'0'..=b'7' => {
            let (n, len) = digits(*pos - 1, 8, 3);
            (n, len - 1)
        }
        b'x' => braces(*pos, 16).unwrap_or_else(|| digits(*pos, 16, 2)),
        b'o' => braces(*pos, 8).unwrap_or((b'o'.into(), 0)),
        b'N' if src[*pos..].starts_with(b"{U+") => {
            let end = src[*pos..].iter().position(|&b| b == b'}').map_or(0, |n| n + 1);
            (digits(*pos + 3, 16, 16).0, end)
        }
        b'N' if src[*pos..].starts_with(b"{") => {
            let end = src[*pos..].iter().position(|&b| b == b'}').unwrap_or(src.len() - *pos);
            let name = &src[*pos + 1..*pos + end];
            let Some(chars) = names::lookup(name) else {
                return Err(pcat!["Unknown charname '", name, "'"]);
            };
            match chars[..] {
                [c] => (c.into(), end + 1),
                _ => return Err(pcat!["\\N{", name, "} must not be a named sequence in transliteration operator"]),
            }
        }
        b'c' => match src.get(*pos) {
            Some(c) => (u64::from(c.to_ascii_uppercase() ^ 0x40), 1),
            None => (b'c'.into(), 0),
        },
        b => (b.into(), 0),
    };
    *pos += len;
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &[u8], from: &[u8], to: &[u8], flags: &str) -> (usize, String) {
        let mut v = text.to_vec();
        let n = tr(&mut v, from, to, flags);
        (n, v.escape_ascii().to_string())
    }

    /// The expected values are from Perl.
    #[test]
    fn same_as_perl() {
        let cases: &[(&str, &str, &str, &str, usize, &str)] = &[
            ("hello world", "a-y", "b-z", "", 10, "ifmmp xpsme"),
            ("hello", "a-z", "", "", 5, "hello"),
            ("hello", "a-z", "A", "", 5, "AAAAA"),
            ("hello", "a-z", "A", "d", 5, ""),
            ("hello", "elo", "EL", "d", 4, "hELL"),
            ("hello", "elo", "EL", "", 4, "hELLL"),
            ("hello", "ll", "xy", "", 2, "hexxo"),
            ("aabbcc", "a-c", "", "s", 6, "abc"),
            ("aabbcc", "a-c", "xxy", "s", 6, "xy"),
            ("aabbcc", "ab", "", "cd", 2, "aabb"),
            ("aabbcc", "ab", "xyz", "c", 2, "aabbzz"),
            ("a\n\n\tb", "a-z", " ", "cs", 3, "a b"),
            ("a\n\n\tb", "a-z", "", "cs", 3, "a\\n\\tb"),
            ("a-b-c", "a-", "12", "", 3, "12b2c"),
            ("a-b-c", "-a", "12", "", 3, "21b1c"),
            ("a-b-c", "a\\-c", "123", "", 4, "12b23"),
            ("abcdef", "a-cc-f", "A-F", "", 6, "ABCEFF"),
            ("a\\b", "\\\\", "/", "", 1, "a/b"),
            ("a/b", "\\/", "\\\\", "", 1, "a\\\\b"),
            ("abc", "abc", "a-", "", 3, "a--"),
            ("aabbccdd", "a-d", "xy", "ds", 8, "xy"),
            ("aabbccdd", "a-d", "xx", "ds", 8, "x"),
            ("abc", "", "", "", 0, "abc"),
            ("abc", "", "x", "c", 3, "xxx"),
            ("aXbXc", "X", "\0", "", 2, "a\\x00b\\x00c"),
            ("--a", "--a", "x", "", 3, "xxx"),
            ("+-.", "+--", "abc", "", 2, "ac."),
            ("A1B2", "A-Z0-9", "a-z", "d", 4, "ab"),
            ("A\x1b\n", "\\101\\e\\cJ", "xyz", "", 3, "xyz"),
            ("AB", "\\x41\\x{42}", "xy", "", 2, "xy"),
            ("axxb", "a-z", "a-w", "s", 4, "awb"),
        ];
        for &(text, from, to, flags, count, result) in cases {
            assert_eq!(
                run(text.as_bytes(), from.as_bytes(), to.as_bytes(), flags),
                (count, result.to_string()),
                "tr/{from}/{to}/{flags}"
            );
        }
        assert_eq!(run(b"\x00\x01\xff", br"\0-\x01", b"ab", ""), (2, "ab\\xff".into()));
        assert_eq!(run(b"\xe9\xe8", br"\xe0-\xef", b"X", "s"), (2, "X".into()));
        assert_eq!(&keep(b"a.b c_1", b"a-zA-Z0-9_")[..], b"abc_1");
    }

    /// Texts of characters. The expected values are from Perl.
    #[test]
    fn characters() {
        let run = |text: &PStr, from: &str, to: &str, flags: &str| {
            let (new, n) = Tr::new(&from.into(), &to.into(), flags).unwrap().apply_to(text);
            let chars: String = new.chars().map(|c| char::from_u32(c as u32).unwrap()).collect();
            (new.is_utf8(), chars, n)
        };
        let (bytes, wide) = (PStr::from(b"cafe\xe9"), PStr::utf8("a\u{263a}\u{263a}b\u{e9}c"));
        for (text, from, to, flags, utf8, new, count) in [
            (&bytes, r"\x{e9}", "e", "", false, "cafee", 1),
            (&bytes, r"\x{263a}", "e", "", false, "cafe\u{e9}", 0),
            (&bytes, "e", r"\x{263a}", "", true, "caf\u{263a}\u{e9}", 1),
            (&bytes, "x", r"\x{263a}", "", false, "cafe\u{e9}", 0),
            (&bytes, r"\x{e0}-\x{10ffff}", r"\x{100}-\x{200}", "", true, "cafe\u{109}", 1),
            (&wide, r"\x{263a}", "e", "", true, "aeeb\u{e9}c", 2),
            (&wide, "a-c", "", "cd", true, "abc", 3),
            (&wide, "a-c", "", "c", true, "a\u{263a}\u{263a}b\u{e9}c", 3),
            (&wide, "a-c", "XYZ", "c", true, "aZZbZc", 3),
            (&wide, "a-c", "X", "cs", true, "aXbXc", 3),
            (&wide, r"\x{263a}", "", "s", true, "a\u{263a}b\u{e9}c", 2),
            (&wide, r"\x{80}-\x{ff}", "?", "", true, "a\u{263a}\u{263a}b?c", 1),
            (&wide, r"\N{WHITE SMILING FACE}", "12", "", true, "a11b\u{e9}c", 2),
            (&wide, r"\x{263a}a\x{2639}-\x{2640}", "123", "", true, "211b\u{e9}c", 3),
        ] {
            assert_eq!(run(text, from, to, flags), (utf8, new.to_string(), count), "tr/{from}/{to}/{flags}");
        }
        assert_eq!(run(&PStr::utf8("\u{ff}\u{100}\u{7fff}"), r"\0-\x{ff}", "", "c").2, 2);
    }

    #[test]
    fn invalid_ranges() {
        let error = |from: &[u8]| Tr::new(&from.into(), &PStr::EMPTY, "").map(|_| ()).unwrap_err().to_string();
        assert_eq!(error(b"c-a"), "Invalid range \"c-a\" in transliteration operator");
        assert_eq!(error(br"b-\n"), r#"Invalid range "\x{0062}-\x{000A}" in transliteration operator"#);
        assert_eq!(error(b"a-b-c"), "Ambiguous range in transliteration operator");
        assert_eq!(run(b"abc-", b"a-c-", b"x", ""), (4, "xxxx".into()));
    }
}
