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
use super::utf8::{decode_char, push_char, upgrade};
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

/// The lowest eight bits of each character, which is what `pack` uses.
pub fn low_bytes(s: &PStr) -> PStr {
    if is_wide(s) { chars(s).map(|c| c as u8).collect::<Vec<u8>>().into() } else { s.clone() }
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
