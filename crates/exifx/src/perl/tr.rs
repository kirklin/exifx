// SPDX-License-Identifier: GPL-3.0-or-later
//! `tr///`: transliteration of byte strings.
//!
//! The lists of characters are written as in Perl, including ranges and escapes. In a raw
//! string this looks the same: `tr(&mut text, br"\0-\x1f\-", b" ", "s")`. Bytes that Rust has
//! unescaped are fine too, apart from backslashes.

use super::PStr;

/// The character isn't in the list.
const UNCHANGED: i32 = -1;
const DELETE: i32 = -2;

/// A compiled transliteration.
#[derive(Clone, Debug)]
pub struct Tr {
    /// What to do with each byte: the new character, or one of the constants above.
    map: [i32; 256],
    /// Replace runs of the same new character by a single one.
    squeeze: bool,
    /// The text doesn't change: this only counts characters.
    count_only: bool,
}

impl Tr {
    /// Compile `tr/from/to/flags`. Flags are c (complement the list), d (delete characters
    /// without replacement) and s (squeeze). `r` has no meaning here, because it only
    /// tells what the operator returns.
    pub fn new(from: &[u8], to: &[u8], flags: &str) -> Result<Tr, PStr> {
        let mut from = parse_list(from)?;
        let mut to = parse_list(to)?;
        let delete = flags.contains('d');
        let squeeze = flags.contains('s');
        if flags.contains('c') {
            let mut listed = [false; 256];
            for &c in from.iter().filter(|&&c| c < 256) {
                listed[c as usize] = true;
            }
            from = (0..256).filter(|&c| !listed[c as usize]).collect();
        }
        if to.is_empty() && !delete {
            to.clone_from(&from);
        }
        let mut map = [UNCHANGED; 256];
        let mut count_only = !squeeze;
        for (i, &c) in from.iter().enumerate() {
            let new = match (to.get(i), to.last()) {
                (Some(&new), _) => new as i32,
                (None, Some(&last)) if !delete => last as i32,
                _ => DELETE,
            };
            // (the first of several rules for a character counts)
            if let Some(slot) = map.get_mut(c as usize).filter(|slot| **slot == UNCHANGED) {
                *slot = new;
                count_only &= new == c as i32;
            }
        }
        Ok(Tr { map, squeeze, count_only })
    }

    /// Change the text. Returns the number of characters that were in the list.
    pub fn apply(&self, text: &mut Vec<u8>) -> usize {
        if self.count_only {
            return self.count(text);
        }
        let mut matches = 0;
        let mut out = Vec::with_capacity(text.len());
        // length of the result after the last character that was replaced
        let mut replaced = None;
        let mut last = 0;
        for &b in text.iter() {
            match self.map[b as usize] {
                UNCHANGED => out.push(b),
                DELETE => matches += 1,
                new => {
                    matches += 1;
                    if self.squeeze && replaced == Some(out.len()) && last == new {
                        continue;
                    }
                    match u8::try_from(new) {
                        Ok(b) => out.push(b),
                        Err(_) => push_char(&mut out, new),
                    }
                    replaced = Some(out.len());
                    last = new;
                }
            }
        }
        *text = out;
        matches
    }

    /// Number of characters in the text that are in the list.
    pub fn count(&self, text: &[u8]) -> usize {
        text.iter().filter(|&&b| self.map[b as usize] != UNCHANGED).count()
    }
}

/// A character that isn't a byte is written as UTF-8.
fn push_char(out: &mut Vec<u8>, c: i32) {
    let c = u32::try_from(c).ok().and_then(char::from_u32).unwrap_or(char::REPLACEMENT_CHARACTER);
    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

/// `$text =~ tr/from/to/flags`: replace bytes in place, and return the number of bytes that
/// matched. Nothing happens if a range is invalid, use [`Tr::new`] if this is possible.
pub fn tr(text: &mut Vec<u8>, from: &[u8], to: &[u8], flags: &str) -> usize {
    Tr::new(from, to, flags).map_or(0, |t| t.apply(text))
}

/// `$text =~ tr/chars//dc`: keep only the bytes listed.
pub fn keep(text: &[u8], chars: &[u8]) -> PStr {
    let mut v = text.to_vec();
    tr(&mut v, chars, b"", "dc");
    v.into()
}

/// Read a list of characters, with ranges.
fn parse_list(src: &[u8]) -> Result<Vec<u32>, PStr> {
    let mut list = Vec::new();
    let mut pos = 0;
    while pos < src.len() {
        let start = parse_char(src, &mut pos);
        // a minus at the end is a character
        if src.get(pos) != Some(&b'-') || pos + 1 >= src.len() {
            list.push(start);
            continue;
        }
        pos += 1;
        let end = parse_char(src, &mut pos);
        if start > end {
            let range = match (u8::try_from(start), u8::try_from(end)) {
                (Ok(a @ 0x20..=0x7e), Ok(b @ 0x20..=0x7e)) => format!("{}-{}", a as char, b as char),
                _ => format!("\\x{{{start:04X}}}-\\x{{{end:04X}}}"),
            };
            return Err(format!("Invalid range \"{range}\" in transliteration operator").into());
        }
        list.extend(start..=end);
        if src.get(pos) == Some(&b'-') && pos + 1 < src.len() {
            return Err("Ambiguous range in transliteration operator".into());
        }
    }
    Ok(list)
}

/// Read one character, which can be escaped.
fn parse_char(src: &[u8], pos: &mut usize) -> u32 {
    let Some(&b) = src.get(*pos) else { return 0 };
    *pos += 1;
    if b != b'\\' {
        return b.into();
    }
    let Some(&b) = src.get(*pos) else { return b'\\'.into() };
    *pos += 1;
    // digits at the current position
    let digits = |from: usize, radix: u32, max: usize| -> (u32, usize) {
        let digit = |b: &u8| (*b as char).to_digit(radix);
        let list = src[from.min(src.len())..].iter().map_while(digit).take(max);
        list.fold((0, 0), |(n, len), d| (n.wrapping_mul(radix).wrapping_add(d), len + 1))
    };
    // digits in braces
    let braces = |from: usize, radix: u32| -> Option<(u32, usize)> {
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
            (digits(*pos + 3, 16, 8).0, end)
        }
        b'c' => match src.get(*pos) {
            Some(c) => (u32::from(c.to_ascii_uppercase() ^ 0x40), 1),
            None => (b'c'.into(), 0),
        },
        b => (b.into(), 0),
    };
    *pos += len;
    c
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

    #[test]
    fn invalid_ranges() {
        let error = |from: &[u8]| Tr::new(from, b"", "").map(|_| ()).unwrap_err().to_string();
        assert_eq!(error(b"c-a"), "Invalid range \"c-a\" in transliteration operator");
        assert_eq!(error(br"b-\n"), r#"Invalid range "\x{0062}-\x{000A}" in transliteration operator"#);
        assert_eq!(error(b"a-b-c"), "Ambiguous range in transliteration operator");
        assert_eq!(run(b"abc-", b"a-c-", b"x", ""), (4, "xxxx".into()));
    }
}
