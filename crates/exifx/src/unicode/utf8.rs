// SPDX-License-Identifier: GPL-3.0-or-later
//! UTF-8 the way Perl understands it.
//!
//! Perl encodes any 63-bit number as a character, also surrogates and numbers that Unicode
//! doesn't allow, with sequences of up to 13 bytes. ExifTool doesn't check for them, so
//! they can appear in its output.

use crate::warnings::warn;

/// The largest character that Perl accepts.
pub const MAX_CHAR: u64 = i64::MAX as u64;
/// The last character of Unicode.
pub const MAX_UNICODE: u64 = 0x10_ffff;

/// What Perl says about a larger character. `digits` is its code as it is written, in base 8 or 16.
pub fn not_allowed_message(digits: &str, radix: u32) -> String {
    let (prefix, max) = if radix == 8 { ("0", format!("{MAX_CHAR:o}")) } else { ("0x", format!("{MAX_CHAR:X}")) };
    format!("Use of code point {prefix}{digits} is not allowed; the permissible max is {prefix}{max}")
}

/// Number of bytes needed for a character.
fn encoded_len(c: u64) -> usize {
    match c {
        0..=0x7f => 1,
        0x80..=0x7ff => 2,
        0x800..=0xffff => 3,
        0x1_0000..=0x1f_ffff => 4,
        0x20_0000..=0x3ff_ffff => 5,
        0x400_0000..=0x7fff_ffff => 6,
        0x8000_0000..=0xf_ffff_ffff => 7,
        _ => 13,
    }
}

/// Append a character. Numbers up to 0x10ffff give standard UTF-8.
pub fn push_char(out: &mut Vec<u8>, c: u64) {
    if c < 0x80 {
        return out.push(c as u8);
    }
    let more = encoded_len(c) - 1;
    out.push(match more {
        6 => 0xfe,
        12 => 0xff,
        n => (0xff00u16 >> (n + 1)) as u8 | (c >> (6 * n)) as u8,
    });
    for i in (0..more).rev() {
        out.push(0x80 | if 6 * i < 64 { (c >> (6 * i)) as u8 & 0x3f } else { 0 });
    }
}

/// Does this consist of complete characters only?
pub fn is_valid(mut d: &[u8]) -> bool {
    while !d.is_empty() {
        let (Some(_), len) = decode_char(d) else { return false };
        d = &d[len..];
    }
    true
}

/// The first byte that doesn't belong to a character.
pub fn first_mistake(mut d: &[u8]) -> Option<u8> {
    while !d.is_empty() {
        let (Some(_), len) = decode_char(d) else { return d.first().copied() };
        d = &d[len..];
    }
    None
}

/// Is this a number that Unicode will never use for a character?
pub fn is_noncharacter(c: u64) -> bool {
    c <= MAX_UNICODE && c & 0xfffe == 0xfffe || (0xfdd0..=0xfdef).contains(&c)
}

/// Is this a byte inside a character?
pub fn is_continuation(b: u8) -> bool {
    b & 0xc0 == 0x80
}

/// Length of a character according to its first byte.
pub fn char_len(first: u8) -> usize {
    match first {
        0..=0xbf => 1,
        0xff => 13,
        b => b.leading_ones() as usize,
    }
}

/// Number of characters.
pub fn char_count(d: &[u8]) -> usize {
    if std::str::from_utf8(d).is_ok() {
        return d.iter().filter(|b| !is_continuation(**b)).count();
    }
    let (count, end) = count_by_first_bytes(d);
    count - usize::from(end > d.len())
}

/// Count characters in the way of Perl if they may be malformed: the first byte tells how many bytes belong to one.
/// Also returns where the last one ends, which can be after the end of the data.
fn count_by_first_bytes(d: &[u8]) -> (usize, usize) {
    let (mut count, mut at) = (0, 0);
    while let Some(first) = d.get(at) {
        at += char_len(*first);
        count += 1;
    }
    (count, at)
}

/// Is the last character incomplete? It isn't counted then.
pub fn ends_early(d: &[u8]) -> bool {
    !d.is_ascii() && count_by_first_bytes(d).1 > d.len()
}

/// Can these bytes be the start of a character that isn't complete yet? If this is `strict`, only characters of Unicode
/// count.
pub fn is_start_of_char(d: &[u8], strict: bool) -> bool {
    let Some(&first) = d.first() else { return false };
    let is_legal = first <= 0xf4 && !matches!((first, d.get(1)), (0xed, Some(0xa0..)) | (0xf4, Some(0x90..)));
    first >= 0xc2
        && d.len() < char_len(first)
        && bytes_present(d) == d.len()
        && !is_overlong_start(d)
        && (is_legal || !strict)
}

/// Position of the character with this index, or the end of the data if there are fewer.
pub fn byte_position(d: &[u8], mut index: usize) -> usize {
    let mut at = 0;
    while index > 0 && at < d.len() {
        at += char_len(d[at]);
        index -= 1;
    }
    at.min(d.len())
}

/// Start of the character that contains the byte at `at`.
pub fn char_start(d: &[u8], at: usize) -> usize {
    let mut start = at.min(d.len());
    while start > 0 && d.get(start).is_some_and(|b| is_continuation(*b)) {
        start -= 1;
    }
    start
}

/// Number of bytes that belong to the character at the start of (non-empty) data: fewer than
/// its length if it isn't complete.
fn bytes_present(d: &[u8]) -> usize {
    let want = char_len(d[0]);
    1 + d[1..].iter().take(want - 1).take_while(|&&b| is_continuation(b)).count()
}

/// Number of the character encoded by these bytes, even if they are malformed.
fn char_value(d: &[u8]) -> u128 {
    let want = char_len(d[0]);
    let start = if want >= 7 { 0 } else { u128::from(d[0] & (0x7f >> want)) };
    d[1..].iter().fold(start, |v, &b| v << 6 | u128::from(b & 0x3f))
}

/// Decode the character at the start of (non-empty) data. The result is `None` if it is
/// malformed. Also returns its length, or the number of bytes to skip.
pub fn decode_char(d: &[u8]) -> (Option<u64>, usize) {
    let Some(&first) = d.first() else { return (None, 0) };
    if first < 0x80 {
        return (Some(u64::from(first)), 1);
    }
    if is_continuation(first) {
        return (None, 1);
    }
    let got = bytes_present(d);
    let val = u64::try_from(char_value(&d[..got])).ok().filter(|&v| {
        got == char_len(first) && v <= MAX_CHAR && got == encoded_len(v)
    });
    (val, got)
}

/// Texts of the warnings that Perl gives for a malformed character at the start of
/// (non-empty) data. There can be more than one thing wrong with it.
pub fn malformed_messages(d: &[u8]) -> Vec<String> {
    let dump = |b: &[u8]| b.iter().map(|b| format!("\\x{b:02x}")).collect::<String>();
    let first = d[0];
    let mut problems = Vec::new();
    if is_continuation(first) {
        let bytes = dump(&d[..1]);
        problems.push(format!("{bytes} (unexpected continuation byte 0x{first:02x}, with no preceding start byte)"));
    } else {
        let want = char_len(first);
        let got = bytes_present(d);
        let val = char_value(&d[..got]);
        let present = &d[..want.min(d.len())];
        // (this can be known before the character is complete)
        let overflow = want == 13 && val << (6 * (want - got)) > u128::from(MAX_CHAR);
        if overflow {
            problems.push(format!("{} (overflows)", dump(&d[..got])));
        }
        if d.len() < want {
            let n = d.len();
            let s = if n == 1 { "" } else { "s" };
            problems.push(format!("{} (too short; {n} byte{s} available, need {want})", dump(present)));
        }
        if got < present.len() {
            let after = if got == 1 { "immediately".to_string() } else { format!("{got} bytes") };
            // (Perl shows nothing after a null)
            let end = present[got..].iter().position(|&b| b == 0).map_or(present.len(), |i| got + i + 1);
            problems.push(format!(
                "{} (unexpected non-continuation byte 0x{:02x}, {after} after start byte 0x{first:02x}; need {want} \
                 bytes, got {got})",
                dump(&present[..end]),
                d[got]
            ));
        }
        if got == want && !overflow {
            let mut shortest = Vec::new();
            push_char(&mut shortest, val as u64);
            let prefix = if val > 0x10_ffff { "0x" } else { "U+" };
            problems.push(format!(
                "{} (overlong; instead use {} to represent {prefix}{val:02X})",
                dump(present),
                dump(&shortest)
            ));
        } else if !overflow && is_overlong_start(&d[..got]) {
            problems.push(format!(
                "{} (any UTF-8 sequence that starts with \"{}\" is overlong which can and should be represented with \
                 a different, shorter sequence)",
                dump(present),
                dump(&d[..got])
            ));
        }
    }
    problems.iter().map(|p| format!("Malformed UTF-8 character: {p}")).collect()
}

/// Does an incomplete character start with bytes that are only possible if it could be
/// encoded with fewer?
fn is_overlong_start(d: &[u8]) -> bool {
    match (d[0], d.get(1)) {
        (0xc0 | 0xc1, _) => true,
        (0xe0, Some(..0xa0)) | (0xf0, Some(..0x90)) | (0xf8, Some(..0x88)) => true,
        (0xfc, Some(..0x84)) | (0xfe, Some(..0x82)) => true,
        _ => d.starts_with(b"\xff\x80\x80\x80\x80\x80\x80"),
    }
}

/// Give the warnings for a malformed character at the start of `d`, found by an operation
/// like "unpack".
pub fn warn_malformed(d: &[u8], op: &str) {
    for m in malformed_messages(d) {
        warn(format!("{m} in {op}\n"));
    }
}

/// Position of the first malformed character.
pub fn find_malformed(d: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < d.len() {
        let (c, n) = decode_char(&d[i..]);
        if c.is_none() {
            return Some(i);
        }
        i += n;
    }
    None
}

/// Convert bytes to UTF-8, each being the character with the same number (`utf8::upgrade`).
pub fn upgrade(d: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len() + 8);
    for &b in d {
        push_char(&mut out, u64::from(b));
    }
    out
}

/// The opposite of [`upgrade`]: `None` if there is a character above 255.
pub fn downgrade(d: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(d.len());
    let mut i = 0;
    while i < d.len() {
        let (c, n) = decode_char(&d[i..]);
        out.push(u8::try_from(c?).ok()?);
        i += n;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters() {
        for (c, want) in [
            (0x41u64, &b"A"[..]),
            (0xe9, b"\xc3\xa9"),
            (0x263a, b"\xe2\x98\xba"),
            (0xd800, b"\xed\xa0\x80"),
            (0x1f600, b"\xf0\x9f\x98\x80"),
            (0x20_0000, b"\xf8\x88\x80\x80\x80"),
            (0x7fff_ffff, b"\xfd\xbf\xbf\xbf\xbf\xbf"),
            (0x8000_0000, b"\xfe\x82\x80\x80\x80\x80\x80"),
            (0x10_0000_0000, b"\xff\x80\x80\x80\x80\x80\x81\x80\x80\x80\x80\x80\x80"),
        ] {
            let mut out = Vec::new();
            push_char(&mut out, c);
            assert_eq!(out, want, "{c:x}");
            assert_eq!(decode_char(want), (Some(c), want.len()));
        }
    }

    #[test]
    fn malformed() {
        for (d, len, messages) in [
            (&b"\xe9"[..], 1, &["\\xe9 (too short; 1 byte available, need 3)"][..]),
            (b"\xe2\x98", 2, &["\\xe2\\x98 (too short; 2 bytes available, need 3)"]),
            (
                b"\xe9abc",
                1,
                &["\\xe9\\x61\\x62 (unexpected non-continuation byte 0x61, immediately after start byte 0xe9; need 3 \
                   bytes, got 1)"],
            ),
            (b"\x80a", 1, &["\\x80 (unexpected continuation byte 0x80, with no preceding start byte)"]),
            (b"\xc1\xbfa", 2, &["\\xc1\\xbf (overlong; instead use \\x7f to represent U+7F)"]),
            (
                b"\xff\x81a",
                2,
                &[
                    "\\xff\\x81 (overflows)",
                    "\\xff\\x81\\x61 (too short; 3 bytes available, need 13)",
                    "\\xff\\x81\\x61 (unexpected non-continuation byte 0x61, 2 bytes after start byte 0xff; need 13 \
                     bytes, got 2)",
                ],
            ),
        ] {
            assert_eq!(decode_char(d), (None, len));
            let messages: Vec<String> = messages.iter().map(|m| format!("Malformed UTF-8 character: {m}")).collect();
            assert_eq!(malformed_messages(d), messages);
        }
    }
}
