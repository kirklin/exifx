// SPDX-License-Identifier: GPL-3.0-or-later
//! What ExifTool's own functions do with strings that are stored in UTF-8.
//!
//! ExifTool works with strings of bytes. There are only a few exceptions, such as the names of files in a ZIP archive
//! if they are marked as UTF-8, and values from the code of users: a module of Perl gives them as characters. That makes a
//! difference if such a text is escaped, or printed together with other strings: Perl takes the bytes of those for
//! characters then.

use super::pstr::{Joined, PStr};
use super::utf8::{push_char, upgrade};
use super::{unicode, warn};

/// Apply a function for bytes to a string. Of characters it gets the parts between those above 0xff, with one byte for
/// each character. (The functions for bytes don't touch other characters.)
pub fn map(s: &PStr, mut f: impl FnMut(PStr) -> PStr) -> PStr {
    if !s.is_utf8() {
        return f(s.clone());
    }
    let mut out = Vec::with_capacity(s.len());
    let mut part = Vec::new();
    for c in s.chars() {
        match u8::try_from(c) {
            Ok(b) => part.push(b),
            Err(_) => {
                out.extend(upgrade(&f(std::mem::take(&mut part).into())));
                push_char(&mut out, c);
            }
        }
    }
    out.extend(upgrade(&f(part.into())));
    PStr::utf8(out)
}

/// Is this true for all parts of a string, as described for [`map`]?
pub fn all(s: &PStr, f: impl Fn(&[u8]) -> bool) -> bool {
    let mut result = true;
    map(s, |part| {
        result &= f(&part);
        part
    });
    result
}

/// The lowest eight bits of each character, which is what `pack` uses to encode a text in lines of 45 bytes.
/// There is a warning for each line with other characters.
pub fn low_bytes(s: &PStr) -> PStr {
    if !s.is_utf8() {
        return s.clone();
    }
    let chars: Vec<u64> = s.chars().collect();
    for _ in chars.chunks(45).filter(|line| line.iter().any(|&c| c > 0xff)) {
        warn("Character(s) in 'u' format wrapped in pack\n");
    }
    chars.iter().map(|&c| c as u8).collect::<Vec<u8>>().into()
}

/// The bytes that a function made from `s`, which are stored like those.
pub fn changed(s: &PStr, new: impl Into<PStr>) -> PStr {
    new.into().with_utf8(s.is_utf8())
}

/// Is this white space (`\s`)?
fn is_space(c: u64) -> bool {
    matches!(c, 9..=13 | 0x20) || (c >= 0x80 && unicode::properties::has("space", c))
}

/// Remove white space at the end of a text in UTF-8. There is more than in a string of bytes.
pub fn trim_end(s: &PStr) -> PStr {
    let chars: Vec<u64> = s.chars().collect();
    let count = chars.iter().rposition(|&c| !is_space(c)).map_or(0, |i| i + 1);
    s.slice(..s.byte_position(count))
}

/// Does a text start or end with white space?
pub fn has_outer_space(s: &PStr) -> bool {
    s.chars().next().is_some_and(is_space) || s.chars().last().is_some_and(is_space)
}

/// Join strings like Perl: if one of them is in UTF-8, the bytes of the others are converted.
pub fn concat(parts: &[PStr]) -> PStr {
    join(&PStr::EMPTY, parts)
}

/// `join($sep, @items)`, see [`concat`].
pub fn join(sep: &PStr, items: &[PStr]) -> PStr {
    let mut out = Joined::default();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(sep);
        }
        out.push(item);
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        let bytes = PStr::from("\u{e9}\u{4e2d}");
        let text = PStr::utf8("\u{e9}\u{4e2d}");
        assert_eq!(low_bytes(&text), b"\xe9\x2d");
        assert_eq!((text.char_count(), bytes.char_count()), (2, 5));
        assert_eq!((text.substr(0, 1), bytes.substr(0, 1)), (PStr::utf8("\u{e9}"), PStr::copy_from(b"\xc3")));
        assert_eq!(low_bytes(&bytes), bytes);

        let double = |s: PStr| [&s[..], &s[..]].concat().into();
        assert_eq!(map(&text, double), PStr::utf8("\u{e9}\u{e9}\u{4e2d}"));
        assert_eq!(map(&bytes, double), PStr::from("\u{e9}\u{4e2d}\u{e9}\u{4e2d}"));
        assert!(all(&bytes, |s| std::str::from_utf8(s).is_ok()));
        assert!(!all(&text, |s| std::str::from_utf8(s).is_ok()));

        assert_eq!(concat(&[bytes.clone(), "\u{fc}".into()]), PStr::from("\u{e9}\u{4e2d}\u{fc}"));
        let joined = concat(&["\u{fc}".into(), text.clone()]);
        assert_eq!(joined, PStr::utf8("\u{c3}\u{bc}\u{e9}\u{4e2d}"));
        assert!(joined.is_utf8());
        assert_eq!(join(&"\u{e9}".into(), &[text, "".into()]), PStr::utf8("\u{e9}\u{4e2d}\u{c3}\u{a9}"));
    }

    /// The characters of `sprintf` and `chr`, and white space. The results are those of Perl.
    #[test]
    fn single_characters() {
        use crate::perl::{sprintf, Sv};
        let text = |c: i64| sprintf(b"%d%c", &[Sv::from(1), Sv::from(c)]);
        assert!(!text(0x41).is_utf8() && !text(0xe9).is_utf8());
        assert!(text(0x100).is_utf8() && text(0xd800).is_utf8());
        let long = trim_end(&concat(&[text(0x100), " \u{2003}".into(), text(0x3000)]));
        assert_eq!(long, PStr::utf8("\u{31}\u{100} \u{e2}\u{80}\u{83}1"));
        let edges = [0x3000, 0x2028, 0x100, 0xffff].map(|c| has_outer_space(&text(c)));
        assert_eq!(edges, [true, true, false, false]);
    }

    #[test]
    fn message_about_a_digit() {
        use crate::engine::globals;
        globals::set_warning(None);
        crate::perl::catch_warnings(|| crate::perl::num::hex(b"5\xfe"));
        let raw = globals::get_warning().unwrap();
        assert!(raw.is_utf8());
        let text = globals::clean_warning(None).unwrap();
        assert!(text.is_utf8());
        assert_eq!(text, b"Illegal hexadecimal digit '\xfe\x83\xbf\xbf\xbf\xbf\xbe' ignored");
        assert_eq!(text.char_count(), 37);
        let mut et = crate::engine::ExifTool::new();
        let line = et.printable(&concat(&["a\u{e9}: ".into(), text.clone()]).into(), None);
        assert_eq!(line, [b"a..: ", &text[..]].concat()[..]);
        globals::set_warning(None);
    }
}
