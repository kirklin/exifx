// SPDX-License-Identifier: GPL-3.0-or-later
//! Text with characters above 0xff.
//!
//! ExifTool works with strings of bytes, and so does exifx. There are only a few exceptions, such as the names
//! of files in a ZIP archive if they are marked as UTF-8: a module of Perl gives them as text. That makes a
//! difference if such a text is escaped, or printed together with other strings: Perl takes the bytes of
//! those for characters then, and converts them to UTF-8.
//!
//! Such a text is a [`PStr`] in UTF-8 that is registered here with [`mark`]. Copies of it are recognized by the
//! address of the data. All other operations make a string of bytes from it.

use super::pstr::PStr;
use super::warn;
use super::utf8::{decode_char, downgrade, push_char, upgrade};
use std::cell::RefCell;
use std::collections::HashMap;

/// Number of texts from which on those that aren't used any more are removed.
const MIN_LIMIT: usize = 256;

#[derive(Default)]
struct Texts {
    by_address: HashMap<usize, PStr>,
    limit: usize,
}

thread_local! {
    static TEXTS: RefCell<Texts> = RefCell::default();
}

fn address(s: &PStr) -> usize {
    s.as_ptr() as usize
}

/// Register a text in UTF-8 that has characters above 0xff.
pub fn mark(text: impl Into<PStr>) -> PStr {
    let text: PStr = text.into();
    TEXTS.with_borrow_mut(|t| {
        if t.by_address.len() >= t.limit {
            t.by_address.retain(|_, s| s.is_shared());
            t.limit = MIN_LIMIT.max(2 * t.by_address.len());
        }
        t.by_address.insert(address(&text), text.clone());
    });
    text
}

/// Does this text have characters above 0xff?
pub fn is_wide(s: &PStr) -> bool {
    TEXTS.with_borrow(|t| t.by_address.get(&address(s)).is_some_and(|t| t.len() == s.len()))
}

/// The characters of a text in UTF-8.
fn chars(s: &[u8]) -> impl Iterator<Item = u64> {
    let mut rest = s;
    std::iter::from_fn(move || {
        let first = *rest.first()?;
        let (c, len) = decode_char(rest);
        rest = rest.get(len.max(1)..).unwrap_or_default();
        Some(c.unwrap_or(first.into()))
    })
}

/// Apply a function to a string. Of a text it gets the parts between the characters above 0xff, with one byte
/// for each character. (The functions for bytes don't touch other characters.)
pub fn map(s: &PStr, mut f: impl FnMut(PStr) -> PStr) -> PStr {
    if !is_wide(s) {
        return f(s.clone());
    }
    let mut out = Vec::with_capacity(s.len());
    let mut part = Vec::new();
    for c in chars(s) {
        match u8::try_from(c) {
            Ok(b) => part.push(b),
            Err(_) => {
                out.extend(upgrade(&f(std::mem::take(&mut part).into())));
                push_char(&mut out, c);
            }
        }
    }
    out.extend(upgrade(&f(part.into())));
    mark(out)
}

/// Is this true for all parts of a text, as described for [`map`]?
pub fn all(s: &PStr, f: impl Fn(&[u8]) -> bool) -> bool {
    let mut result = true;
    map(s, |part| {
        result &= f(&part);
        part
    });
    result
}

/// Number of characters.
pub fn len(s: &PStr) -> usize {
    if is_wide(s) { chars(s).count() } else { s.len() }
}

/// The first characters of a string.
pub fn start(s: &PStr, count: usize) -> PStr {
    if !is_wide(s) {
        return s.slice(..count);
    }
    let mut out = Vec::new();
    chars(s).take(count).for_each(|c| push_char(&mut out, c));
    mark(out)
}

/// The lowest eight bits of each character, which is what `pack` uses to encode a text in lines of 45 bytes.
/// There is a warning for each line with other characters.
pub fn low_bytes(s: &PStr) -> PStr {
    if !is_wide(s) {
        return s.clone();
    }
    let chars: Vec<u64> = chars(s).collect();
    for _ in chars.chunks(45).filter(|line| line.iter().any(|&c| c > 0xff)) {
        warn("Character(s) in 'u' format wrapped in pack\n");
    }
    chars.iter().map(|&c| c as u8).collect::<Vec<u8>>().into()
}

/// A string that was made from `s`. If that was a text but all characters above 0xff have been removed, this
/// is a string of bytes again.
pub fn changed(s: &PStr, new: impl Into<PStr>) -> PStr {
    let new = new.into();
    if !is_wide(s) {
        return new;
    }
    downgrade(&new).map_or_else(|| mark(new), PStr::from)
}

/// Is this white space (`\s`) in a text?
fn is_space(c: u64) -> bool {
    u32::try_from(c).ok().and_then(char::from_u32).is_some_and(char::is_whitespace)
}

/// Remove white space at the end of a text. There is more than in a string of bytes.
pub fn trim_end(s: &PStr) -> PStr {
    let count = chars(s).collect::<Vec<_>>().iter().rposition(|&c| !is_space(c)).map_or(0, |i| i + 1);
    changed(s, start(s, count))
}

/// Does a text start or end with white space?
pub fn has_outer_space(s: &PStr) -> bool {
    chars(s).next().is_some_and(is_space) || chars(s).last().is_some_and(is_space)
}

/// Join strings like Perl: if one of them is a text, the bytes of the others are converted to UTF-8.
pub fn concat(parts: &[PStr]) -> PStr {
    if !parts.iter().any(is_wide) {
        return parts.iter().flat_map(|s| s.iter().copied()).collect::<Vec<u8>>().into();
    }
    mark(parts.iter().flat_map(|s| if is_wide(s) { s.to_vec() } else { upgrade(s) }).collect::<Vec<u8>>())
}

/// `join($sep, @items)`, see [`concat`].
pub fn join(sep: &PStr, items: &[PStr]) -> PStr {
    match items {
        [item] => item.clone(),
        _ if !items.iter().any(is_wide) => items.join(&sep[..]).into(),
        _ => {
            let ends = std::iter::repeat_n(sep.clone(), items.len() - 1).chain([PStr::EMPTY]);
            concat(&items.iter().cloned().zip(ends).flat_map(<[PStr; 2]>::from).collect::<Vec<_>>())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        let bytes = PStr::from("\u{e9}\u{4e2d}");
        let text = mark("\u{e9}\u{4e2d}");
        assert_eq!((is_wide(&bytes), is_wide(&text), is_wide(&text.clone())), (false, true, true));
        assert!(!is_wide(&text.slice(..2)));
        assert_eq!(low_bytes(&text), b"\xe9\x2d");
        assert_eq!((len(&text), len(&bytes)), (2, 5));
        assert_eq!((start(&text, 1), start(&bytes, 1)), ("\u{e9}".into(), PStr::copy_from(b"\xc3")));
        assert_eq!(low_bytes(&bytes), bytes);

        let double = |s: PStr| [&s[..], &s[..]].concat().into();
        assert_eq!(map(&text, double), "\u{e9}\u{e9}\u{4e2d}");
        assert_eq!(map(&bytes, double), "\u{e9}\u{4e2d}\u{e9}\u{4e2d}");
        assert!(all(&bytes, |s| std::str::from_utf8(s).is_ok()));
        assert!(!all(&text, |s| std::str::from_utf8(s).is_ok()));

        assert_eq!(concat(&[bytes.clone(), "\u{fc}".into()]), "\u{e9}\u{4e2d}\u{fc}");
        let joined = concat(&["\u{fc}".into(), text.clone()]);
        assert_eq!(joined, "\u{c3}\u{bc}\u{e9}\u{4e2d}");
        assert!(is_wide(&joined));
        assert_eq!(join(&"\u{e9}".into(), &[text, "".into()]), "\u{e9}\u{4e2d}\u{c3}\u{a9}");
    }

    /// The characters of `sprintf` and `chr`, and white space. The results are those of Perl.
    #[test]
    fn single_characters() {
        use crate::perl::{sprintf, Sv};
        let text = |c: i64| sprintf(b"%d%c", &[Sv::from(1), Sv::from(c)]);
        assert!(!is_wide(&text(0x41)) && !is_wide(&text(0xe9)));
        assert!(is_wide(&text(0x100)) && is_wide(&text(0xd800)));
        assert_eq!(trim_end(&concat(&[text(0x100), " \u{2003}".into(), text(0x3000)])), "\u{31}\u{100} \u{e2}\u{80}\u{83}1");
        let short = trim_end(&concat(&["\u{e9}".into(), text(0x3000)]));
        assert_eq!((is_wide(&short), short), (false, "\u{e9}1".into()));
        let edges = [0x3000, 0x2028, 0x100, 0xffff].map(|c| has_outer_space(&text(c)));
        assert_eq!(edges, [true, true, false, false]);
        let removed = changed(&text(0x100), "1");
        assert!(!is_wide(&removed));
    }

    #[test]
    fn message_about_a_digit() {
        use crate::engine::globals;
        globals::set_warning(None);
        crate::perl::catch_warnings(|| crate::perl::num::hex(b"5\xfe"));
        let raw = globals::get_warning().unwrap();
        assert!(is_wide(&raw));
        let text = globals::clean_warning(None).unwrap();
        assert!(is_wide(&text));
        assert_eq!(text, b"Illegal hexadecimal digit '\xfe\x83\xbf\xbf\xbf\xbf\xbe' ignored");
        assert_eq!(len(&text), 37);
        let mut et = crate::engine::ExifTool::new();
        let line = et.printable(&concat(&["a\u{e9}: ".into(), text.clone()]).into(), None);
        assert_eq!(line, [b"a..: ", &text[..]].concat()[..]);
        globals::set_warning(None);
    }

    #[test]
    fn forgets_unused_texts() {
        let kept = mark("\u{100}");
        for i in 0..3 * MIN_LIMIT {
            mark(format!("\u{100}{i}"));
        }
        assert!(is_wide(&kept));
        assert!(TEXTS.with_borrow(|t| t.by_address.len()) <= MIN_LIMIT);
    }
}
