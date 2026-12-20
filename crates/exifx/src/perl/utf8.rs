// SPDX-License-Identifier: GPL-3.0-or-later
//! UTF-8 the way Perl understands it.
//!
//! Perl encodes any 63-bit number as a character, also surrogates and numbers that Unicode
//! doesn't allow, with sequences of up to 13 bytes. ExifTool doesn't check for them, so
//! they can appear in its output.

/// The largest character that Perl accepts.
pub const MAX_CHAR: u64 = i64::MAX as u64;

/// Append a character. Numbers up to 0x10ffff give standard UTF-8.
pub fn push_char(out: &mut Vec<u8>, c: u64) {
    // number of bytes after the first
    let more = match c {
        0..=0x7f => return out.push(c as u8),
        0x80..=0x7ff => 1,
        0x800..=0xffff => 2,
        0x1_0000..=0x1f_ffff => 3,
        0x20_0000..=0x3ff_ffff => 4,
        0x400_0000..=0x7fff_ffff => 5,
        0x8000_0000..=0xf_ffff_ffff => 6,
        _ => 12,
    };
    out.push(match more {
        6 => 0xfe,
        12 => 0xff,
        n => (0xff00u16 >> (n + 1)) as u8 | (c >> (6 * n)) as u8,
    });
    for i in (0..more).rev() {
        out.push(0x80 | if 6 * i < 64 { (c >> (6 * i)) as u8 & 0x3f } else { 0 });
    }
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

/// What is wrong with a sequence of bytes that isn't a character.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Malformed {
    /// It starts with a continuation byte.
    Continuation,
    /// The data ends before the character does.
    Short,
    /// Another character starts before this one is complete.
    Incomplete,
    /// The number of the character is too large.
    Overflow,
    /// The character could be encoded with fewer bytes.
    Overlong,
}

/// Decode the character at the start of (non-empty) data. Returns its length as well: if
/// the character is malformed, this is the number of bytes to skip.
pub fn decode_char(d: &[u8]) -> (Result<u64, Malformed>, usize) {
    let Some(&first) = d.first() else { return (Err(Malformed::Short), 0) };
    if first < 0x80 {
        return (Ok(u64::from(first)), 1);
    }
    if is_continuation(first) {
        return (Err(Malformed::Continuation), 1);
    }
    let want = char_len(first);
    let got = 1 + d[1..].iter().take(want - 1).take_while(|&&b| is_continuation(b)).count();
    let start = if want >= 7 { 0 } else { u128::from(first & (0x7f >> want)) };
    let val = d[1..got].iter().fold(start, |v, &b| v << 6 | u128::from(b & 0x3f));
    let problem = if got < want {
        // (a sequence can be recognized as too large before it is complete)
        let rest = 6 * (want - got);
        if want == 13 && val << rest > u128::from(MAX_CHAR) {
            Malformed::Overflow
        } else if got == d.len() {
            Malformed::Short
        } else {
            Malformed::Incomplete
        }
    } else if val > u128::from(MAX_CHAR) {
        Malformed::Overflow
    } else {
        let mut shortest = Vec::with_capacity(13);
        push_char(&mut shortest, val as u64);
        if shortest.len() == want {
            return (Ok(val as u64), want);
        }
        Malformed::Overlong
    };
    (Err(problem), got)
}

/// Text of the warning that Perl gives for a malformed character at the start of `d`.
pub fn malformed_message(d: &[u8], problem: Malformed, len: usize) -> String {
    let dump = |b: &[u8]| b.iter().map(|b| format!("\\x{b:02x}")).collect::<String>();
    let want = d.first().map_or(1, |&b| char_len(b));
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let what = match problem {
        Malformed::Continuation => format!(
            "{} (unexpected continuation byte 0x{:02x}, with no preceding start byte)",
            dump(&d[..1]),
            d[0]
        ),
        Malformed::Short => {
            format!("{} (too short; {len} byte{} available, need {want})", dump(&d[..len]), plural(len))
        }
        Malformed::Incomplete => {
            let after = if len == 1 { "immediately".to_string() } else { format!("{len} bytes") };
            format!(
                "{} (unexpected non-continuation byte 0x{:02x}, {after} after start byte 0x{:02x}; need {want} bytes, \
                 got {len})",
                dump(&d[..want.min(d.len())]),
                d[len],
                d[0]
            )
        }
        Malformed::Overflow => format!("{} (overflows)", dump(&d[..len])),
        Malformed::Overlong => {
            let val = d[1..len].iter().fold(0u64, |v, &b| v << 6 | u64::from(b & 0x3f));
            let val = if want >= 7 { val } else { val | u64::from(d[0] & (0x7f >> want)) << (6 * (want - 1)) };
            let mut shortest = Vec::new();
            push_char(&mut shortest, val);
            format!("{} (overlong; instead use {} to represent U+{val:02X})", dump(&d[..len]), dump(&shortest))
        }
    };
    format!("Malformed UTF-8 character: {what}")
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
        out.push(u8::try_from(c.ok()?).ok()?);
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
            assert_eq!(decode_char(want), (Ok(c), want.len()));
        }
    }

    #[test]
    fn malformed() {
        use Malformed::*;
        for (d, problem, len, msg) in [
            (&b"\xe9"[..], Short, 1, "\\xe9 (too short; 1 byte available, need 3)"),
            (b"\xe2\x98", Short, 2, "\\xe2\\x98 (too short; 2 bytes available, need 3)"),
            (
                b"\xe9abc",
                Incomplete,
                1,
                "\\xe9\\x61\\x62 (unexpected non-continuation byte 0x61, immediately after start byte 0xe9; need 3 \
                 bytes, got 1)",
            ),
            (b"\x80a", Continuation, 1, "\\x80 (unexpected continuation byte 0x80, with no preceding start byte)"),
            (b"\xc1\xbfa", Overlong, 2, "\\xc1\\xbf (overlong; instead use \\x7f to represent U+7F)"),
        ] {
            assert_eq!(decode_char(d), (Err(problem), len));
            assert_eq!(malformed_message(d, problem, len), format!("Malformed UTF-8 character: {msg}"));
        }
    }
}
