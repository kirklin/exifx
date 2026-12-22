// SPDX-License-Identifier: GPL-3.0-or-later
//! What the layers `:utf8` and `:encoding(...)` need to know about a file handle.

use super::{PStr, Sv};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How the characters of a file are stored.
#[derive(Clone, Default)]
pub enum Coding {
    /// The strings are the bytes of the file.
    #[default]
    Bytes,
    /// `:utf8`. Nobody checks that it really is UTF-8.
    Utf8,
    /// `:encoding(...)`
    Encoding(Rc<Encoding>),
}

/// An encoding of the module Encode for a file.
pub struct Encoding {
    pub object: Sv,
    pub name: PStr,
    /// What to do with mistakes, for the functions of Encode
    pub check: Sv,
    /// Only whole lines can be converted.
    pub needs_lines: bool,
    /// The layer `:crlf` was added after this one, so it works with characters.
    pub crlf: Cell<bool>,
}

/// The layers of a file handle that work with characters, and what has been read from the file for them.
#[derive(Default)]
pub struct Layers {
    coding: RefCell<Coding>,
    unread: RefCell<Unread>,
}

#[derive(Default)]
struct Unread {
    /// Text that has been decoded. It is used from this position on.
    text: Vec<u8>,
    pos: usize,
    /// Bytes that haven't been decoded.
    rest: Vec<u8>,
}

impl Layers {
    /// Do reading and writing need more than the bytes of the file?
    pub fn are_used(&self) -> bool {
        let unread = self.unread.borrow();
        self.is_text() || unread.pos < unread.text.len() || !unread.rest.is_empty()
    }

    /// Does the file consist of characters and not of bytes?
    pub fn is_text(&self) -> bool {
        !matches!(&*self.coding.borrow(), Coding::Bytes)
    }

    pub fn coding(&self) -> Coding {
        self.coding.borrow().clone()
    }

    pub fn set_coding(&self, coding: Coding) {
        *self.coding.borrow_mut() = coding;
    }

    /// Add text that has been decoded.
    pub fn add_text(&self, text: &[u8]) {
        let unread = &mut *self.unread.borrow_mut();
        unread.text.drain(..unread.pos);
        unread.pos = 0;
        unread.text.extend_from_slice(text);
    }

    /// `ungetc`: a character that is the next one again.
    pub fn give_back(&self, c: u64) {
        let unread = &mut *self.unread.borrow_mut();
        unread.text.splice(..unread.pos, PStr::from_chars([c]).upgraded().iter().copied());
        unread.pos = 0;
    }

    /// The text that hasn't been used, and the bytes that haven't been decoded. They aren't kept.
    pub fn take_unread(&self) -> (Vec<u8>, Vec<u8>) {
        let mut unread = std::mem::take(&mut *self.unread.borrow_mut());
        unread.text.drain(..unread.pos);
        (unread.text, unread.rest)
    }

    pub fn take_rest(&self) -> Vec<u8> {
        std::mem::take(&mut self.unread.borrow_mut().rest)
    }

    pub fn set_rest(&self, rest: Vec<u8>) {
        self.unread.borrow_mut().rest = rest;
    }

    pub fn rest_len(&self) -> usize {
        self.unread.borrow().rest.len()
    }

    /// Take the start of the text. The function gets all of it, and tells how long the part is.
    pub fn take_text(&self, len: impl FnOnce(&[u8]) -> Option<usize>) -> Option<Vec<u8>> {
        let unread = &mut *self.unread.borrow_mut();
        let text = &unread.text[unread.pos..];
        let part = text[..len(text)?.min(text.len())].to_vec();
        unread.pos += part.len();
        Some(part)
    }

    pub fn has_text(&self) -> bool {
        let unread = self.unread.borrow();
        unread.pos < unread.text.len()
    }
}

/// The names and arguments of layers in the second argument of `binmode`, or in the mode of `open`.
pub fn split_layers(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(|c: char| c == ':' || c.is_ascii_whitespace());
        if rest.is_empty() {
            return out;
        }
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
        // (another character is an error in Perl)
        let (name, after) = rest.split_at(end.max(rest.chars().next().map_or(0, char::len_utf8)));
        if after.starts_with('(') && !after.contains(')') {
            // (this isn't the name of a layer)
            out.push((rest, None));
            return out;
        }
        let arg = after.strip_prefix('(').and_then(|a| a.split_once(')'));
        out.push((name, arg.map(|a| a.0)));
        rest = arg.map_or(after, |a| a.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_layers() {
        let layers = [("raw", None), ("encoding", Some("UTF-8")), ("crlf", None)];
        assert_eq!(split_layers(":raw:encoding(UTF-8) :crlf"), layers);
        assert_eq!(split_layers("utf8"), [("utf8", None)]);
        assert_eq!(split_layers(" : "), []);
        assert_eq!(split_layers(":a(b"), [("a(b", None)]);
        assert_eq!(split_layers(":a,b"), [("a", None), (",", None), ("b", None)]);
    }

    #[test]
    fn text_is_used_from_the_start() {
        let l = Layers::default();
        assert!(!l.are_used());
        l.add_text(b"ab\ncd");
        assert_eq!(l.take_text(|t| t.iter().position(|c| *c == b'\n').map(|i| i + 1)).unwrap(), b"ab\n");
        l.add_text(b"e");
        l.set_rest(b"\xc3".to_vec());
        assert_eq!(l.take_text(|_| None), None);
        assert_eq!(l.take_unread(), (b"cde".to_vec(), b"\xc3".to_vec()));
        assert!(!l.are_used());
    }
}
