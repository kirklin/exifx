// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers for byte strings. File names and arguments may have any encoding, so all
//! messages that contain them are byte strings, too.

/// Join strings and byte strings: `cat!["Error opening ", file, "\n"]`.
macro_rules! cat {
    ($($part:expr),+ $(,)?) => {{
        let mut v: Vec<u8> = Vec::new();
        $( v.extend_from_slice(::std::convert::AsRef::<[u8]>::as_ref(&$part)); )+
        v
    }};
}
pub(super) use cat;

/// Split a string after its leading digits.
pub fn split_digits(s: &[u8]) -> (&[u8], &[u8]) {
    s.split_at(s.iter().position(|b| !b.is_ascii_digit()).unwrap_or(s.len()))
}

/// Value of a string of digits (0 if it is empty).
pub fn number(digits: &[u8]) -> i64 {
    digits.iter().fold(0, |n: i64, d| n.saturating_mul(10).saturating_add(i64::from(d.wrapping_sub(b'0'))))
}

/// Remove a prefix, ignoring its case.
pub fn strip_prefix_nocase<'a>(s: &'a [u8], prefix: &str) -> Option<&'a [u8]> {
    let n = prefix.len();
    (s.len() >= n && s[..n].eq_ignore_ascii_case(prefix.as_bytes())).then(|| &s[n..])
}

/// Position of a string in another one.
pub fn find(s: &[u8], what: &[u8]) -> Option<usize> {
    s.windows(what.len()).position(|w| w == what)
}

/// Replace all occurrences of a string.
pub fn replace(s: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = find(rest, from) {
        out.extend_from_slice(&rest[..i]);
        out.extend_from_slice(to);
        rest = &rest[i + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// Is this a character of a word (`\w`)?
pub fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Is this white space (`\s`)?
pub fn is_space(b: u8) -> bool {
    matches!(b, b' ' | 9..=13)
}

/// Remove white space at the end (`s/\s+$//`).
pub fn trim_end(s: &[u8]) -> &[u8] {
    let n = s.iter().rposition(|&b| !is_space(b)).map_or(0, |i| i + 1);
    &s[..n]
}

/// Remove trailing line feeds and carriage returns.
pub fn trim_newline(s: &[u8]) -> &[u8] {
    let n = s.iter().rposition(|&b| b != b'\n' && b != b'\r').map_or(0, |i| i + 1);
    &s[..n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(cat!["a", b"b", String::from("c")], b"abc");
        assert_eq!(split_digits(b"12ab"), (&b"12"[..], &b"ab"[..]));
        assert_eq!(number(b"0120"), 120);
        assert_eq!(number(b""), 0);
        assert_eq!(strip_prefix_nocase(b"ALLtags", "all"), Some(&b"tags"[..]));
        assert_eq!(replace(b"a$b$", b"$", b"$$"), b"a$$b$$");
        assert_eq!(trim_end(b"a b \t\n"), b"a b");
        assert_eq!(trim_end(b" "), b"");
        assert_eq!(trim_newline(b"a \r\n\n"), b"a ");
    }
}
