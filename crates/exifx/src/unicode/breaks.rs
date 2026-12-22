// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a text can be divided: between characters as people see them (`\X`, `\b{gcb}`), words (`\b{wb}`), sentences
//! (`\b{sb}`) and lines (`\b{lb}`).

use super::lines;
use super::properties::{self, Ranges};
use crate::unicode::utf8::{char_start, decode_char};
use std::sync::LazyLock;

/// Kinds of characters (the property `Grapheme_Cluster_Break`), and pictures.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cluster {
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Joiner,
    Regional,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
    Picture,
}

/// Sets of characters with a value of a property, for all values that matter
pub(super) fn sets<T: Copy>(property: &str, values: &[(&str, T)]) -> Vec<(Ranges, T)> {
    let row = |(value, kind): &(&str, T)| {
        let name = if value.contains('=') { value.to_string() } else { format!("{property}={value}") };
        Some((properties::lookup(name.as_bytes(), false)?, *kind))
    };
    values.iter().filter_map(row).collect()
}

fn cluster_kind(c: u32) -> Cluster {
    static SETS: LazyLock<Vec<(Ranges, Cluster)>> = LazyLock::new(|| {
        sets("gcb", &[
            ("ex", Cluster::Extend),
            ("sm", Cluster::SpacingMark),
            ("cn", Cluster::Control),
            ("pp", Cluster::Prepend),
            ("ri", Cluster::Regional),
            ("l", Cluster::L),
            ("v", Cluster::V),
            ("t", Cluster::T),
            ("lv", Cluster::Lv),
            ("lvt", Cluster::Lvt),
            ("extpict=y", Cluster::Picture),
        ])
    });
    match c {
        0x0d => Cluster::Cr,
        0x0a => Cluster::Lf,
        0x20..=0x7e => Cluster::Other,
        0x200d => Cluster::Joiner,
        _ => SETS.iter().find(|(set, _)| properties::contains(set, c)).map_or(Cluster::Other, |s| s.1),
    }
}

/// Number of characters that belong to the first one of a text, which people see as one. (The text must not be
/// empty.)
pub fn cluster_len(chars: impl Iterator<Item = u32>) -> usize {
    use Cluster::*;
    let mut len = 0;
    let mut last = Other;
    // flags of countries consist of two characters, and pictures can be joined
    let mut regional = 0;
    let mut in_picture = false;
    for c in chars {
        let kind = cluster_kind(c);
        let joined = match (last, kind) {
            _ if len == 0 => true,
            (Cr, Lf) => true,
            (Cr | Lf | Control, _) | (_, Cr | Lf | Control) => false,
            (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T) => true,
            (_, Extend | Joiner | SpacingMark) | (Prepend, _) => true,
            (Joiner, Picture) => in_picture,
            (Regional, Regional) => regional % 2 == 1,
            _ => false,
        };
        if !joined {
            break;
        }
        regional = if kind == Regional { regional + 1 } else { 0 };
        in_picture = kind == Picture || (in_picture && matches!(kind, Extend | Joiner));
        last = kind;
        len += 1;
    }
    len
}

/// Where a text can be divided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    /// Between characters as people see them
    Cluster,
    Word,
    Sentence,
    /// Where a line can end
    Line,
}

/// Can a text (in UTF-8) be divided at a position?
pub fn is_break(kind: Break, text: &[u8], pos: usize) -> bool {
    if text.is_empty() {
        return false;
    }
    if pos == 0 || pos >= text.len() {
        return pos != 0 || kind != Break::Line;
    }
    let at = Place { text, pos };
    match kind {
        Break::Cluster => at.is_cluster_break(),
        Break::Word => at.is_word_break(),
        Break::Sentence => at.is_sentence_break(),
        Break::Line => lines::is_line_break(at),
    }
}

/// A position in a text.
#[derive(Clone, Copy)]
pub(super) struct Place<'t> {
    text: &'t [u8],
    pos: usize,
}

impl<'t> Place<'t> {
    /// The character after the position, and the position after it.
    pub fn next(self) -> Option<(u32, Place<'t>)> {
        let rest = self.text.get(self.pos..).filter(|t| !t.is_empty())?;
        let (c, len) = decode_char(rest);
        Some((c.map_or(0xfffd, |c| c as u32), Place { pos: self.pos + len, ..self }))
    }

    /// The character before the position, and the position before it.
    pub fn back(self) -> Option<(u32, Place<'t>)> {
        let pos = char_start(self.text, self.pos.checked_sub(1)?);
        let (c, _) = decode_char(&self.text[pos..]);
        Some((c.map_or(0xfffd, |c| c as u32), Place { pos, ..self }))
    }

    /// The kind of the next character that isn't skipped, and the position after it.
    fn next_kind<K: Copy>(mut self, kind: fn(u32) -> K, skip: fn(K) -> bool) -> Option<(K, Place<'t>)> {
        loop {
            let (c, place) = self.next()?;
            if !skip(kind(c)) {
                return Some((kind(c), place));
            }
            self = place;
        }
    }

    /// The same for the characters before the position.
    fn last_kind<K: Copy>(mut self, kind: fn(u32) -> K, skip: fn(K) -> bool) -> Option<(K, Place<'t>)> {
        loop {
            let (c, place) = self.back()?;
            if !skip(kind(c)) {
                return Some((kind(c), place));
            }
            self = place;
        }
    }

    /// Is the number of characters of a kind before the position odd?
    fn is_odd<K: Copy + PartialEq>(mut self, wanted: K, kind: fn(u32) -> K, skip: fn(K) -> bool) -> bool {
        let mut odd = false;
        while let Some((_, place)) = self.last_kind(kind, skip).filter(|(k, _)| *k == wanted) {
            odd = !odd;
            self = place;
        }
        odd
    }

    fn is_cluster_break(self) -> bool {
        use Cluster::*;
        let (Some((before, _)), Some((after, _))) = (self.back(), self.next()) else { return true };
        match (cluster_kind(before), cluster_kind(after)) {
            (Cr, Lf) => false,
            (Cr | Lf | Control, _) | (_, Cr | Lf | Control) => true,
            (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T) => false,
            (_, Extend | Joiner | SpacingMark) | (Prepend, _) => false,
            (Joiner, Picture) => {
                let start = self.last_kind(cluster_kind, |k| k == Joiner).map(|x| x.1);
                let is_picture = |(k, _)| k == Picture;
                // (exactly one joiner)
                let place = self.back().map_or(self, |x| x.1);
                start.is_none() || !place.last_kind(cluster_kind, |k| k == Extend).is_some_and(is_picture)
            }
            (Regional, Regional) => !self.is_odd(Regional, cluster_kind, |_| false),
            _ => true,
        }
    }

    fn is_word_break(self) -> bool {
        use Word::*;
        let (Some((c, _)), Some((d, after))) = (self.back(), self.next()) else { return true };
        let (last, next) = (word_kind(c), word_kind(d));
        match (last, next) {
            // (Perl doesn't divide white space)
            (Cr | Lf | Newline, Space) | (Cr | Lf | Newline | Space, Cr | Lf | Newline) => return false,
            (Cr | Lf | Newline, _) | (_, Cr | Lf | Newline) => return true,
            (Joiner, _) if cluster_kind(d) == Cluster::Picture => return false,
            (Space, Space) => {
                // (the last space belongs to a mark that follows it)
                return after.next().is_some_and(|(c, _)| is_ignored(word_kind(c)));
            }
            (_, Extend | Format | Joiner) => return false,
            _ => {}
        }
        let Some((before, start)) = self.last_kind(word_kind, is_ignored) else { return true };
        let after_next = || after.next_kind(word_kind, is_ignored).map(|x| x.0);
        let before_last = || start.last_kind(word_kind, is_ignored).map(|x| x.0);
        let is_letter = |k: Option<Word>| matches!(k, Some(Letter | Hebrew));
        match (before, next) {
            (Letter | Hebrew, Letter | Hebrew | Numeric) | (Numeric, Letter | Hebrew | Numeric) => false,
            (Hebrew, SingleQuote) => false,
            (Letter | Hebrew, MidLetter | MidNumLet | SingleQuote) => !is_letter(after_next()),
            (MidLetter | MidNumLet | SingleQuote, Letter | Hebrew) if is_letter(before_last()) => false,
            (Hebrew, DoubleQuote) => after_next() != Some(Hebrew),
            (DoubleQuote, Hebrew) => before_last() != Some(Hebrew),
            (MidNum | MidNumLet | SingleQuote, Numeric) => before_last() != Some(Numeric),
            (Numeric, MidNum | MidNumLet | SingleQuote) => after_next() != Some(Numeric),
            (Katakana, Katakana) => false,
            (Letter | Hebrew | Numeric | Katakana | ExtendNumLet, ExtendNumLet) => false,
            (ExtendNumLet, Letter | Hebrew | Numeric | Katakana) => false,
            (Regional, Regional) => !self.is_odd(Regional, word_kind, is_ignored),
            _ => true,
        }
    }

    fn is_sentence_break(self) -> bool {
        use Sentence::*;
        let (Some((c, _)), Some((d, _))) = (self.back(), self.next()) else { return true };
        let next = sentence_kind(d);
        match (sentence_kind(c), next) {
            (Cr, Lf) => return false,
            (Cr | Lf | Sep, _) => return true,
            (_, Extend) => return false,
            _ => {}
        }
        let is_extend = |k| k == Extend;
        // go back to the character that ends the sentence
        let mut at = self;
        let mut last = Other;
        let mut skipped = [false; 2];
        for (kind, skipped) in [Space, Close].into_iter().zip(&mut skipped) {
            while let Some((k, place)) = at.last_kind(sentence_kind, is_extend) {
                last = k;
                if k != kind {
                    break;
                }
                *skipped = true;
                at = place;
            }
        }
        let [has_space, has_close] = skipped;
        if !matches!(last, Stop | Terminator) {
            return false;
        }
        if last == Stop {
            if !has_space && !has_close {
                let before = at.last_kind(sentence_kind, is_extend).map(|x| x.1);
                let before = before.and_then(|p| p.last_kind(sentence_kind, is_extend)).map(|x| x.0);
                if next == Numeric || (next == Upper && matches!(before, Some(Upper | Lower))) {
                    return false;
                }
            }
            // is this an abbreviation in the middle of a sentence?
            let ends = |k| matches!(k, Letter | Upper | Lower | Sep | Cr | Lf | Stop | Terminator);
            let mut place = self;
            while let Some((c, p)) = place.next() {
                match sentence_kind(c) {
                    Lower => return false,
                    k if ends(k) => break,
                    _ => place = p,
                }
            }
        }
        match next {
            Continue | Stop | Terminator | Space | Sep | Cr | Lf => false,
            Close => has_space,
            _ => true,
        }
    }
}

/// Kinds of characters (the property `Word_Break`)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Word {
    Other,
    Cr,
    Lf,
    Newline,
    Extend,
    Joiner,
    Format,
    /// All horizontal white space. (This is a change that Perl made to the rules of Unicode.)
    Space,
    Letter,
    Hebrew,
    Katakana,
    Numeric,
    ExtendNumLet,
    SingleQuote,
    DoubleQuote,
    MidLetter,
    MidNum,
    MidNumLet,
    Regional,
}

fn is_ignored(k: Word) -> bool {
    matches!(k, Word::Extend | Word::Format | Word::Joiner)
}

fn word_kind(c: u32) -> Word {
    static SETS: LazyLock<Vec<(Ranges, Word)>> = LazyLock::new(|| {
        let mut sets = sets("wb", &[
            ("le", Word::Letter),
            ("nu", Word::Numeric),
            ("extend", Word::Extend),
            ("fo", Word::Format),
            ("nl", Word::Newline),
            ("hl", Word::Hebrew),
            ("ka", Word::Katakana),
            ("ex", Word::ExtendNumLet),
            ("ml", Word::MidLetter),
            ("mn", Word::MidNum),
            ("mb", Word::MidNumLet),
            ("ri", Word::Regional),
        ]);
        sets.extend(properties::lookup(b"horizspace", false).map(|set| (set, Word::Space)));
        sets
    });
    match c {
        0x0d => Word::Cr,
        0x0a => Word::Lf,
        0x09 | 0x20 => Word::Space,
        0x22 => Word::DoubleQuote,
        0x27 => Word::SingleQuote,
        0x200d => Word::Joiner,
        _ => SETS.iter().find(|(set, _)| properties::contains(set, c)).map_or(Word::Other, |s| s.1),
    }
}

/// Kinds of characters (the property `Sentence_Break`)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sentence {
    Other,
    Cr,
    Lf,
    Sep,
    /// Including `Format`, which is treated in the same way
    Extend,
    Space,
    Lower,
    Upper,
    Letter,
    Numeric,
    /// A full stop, which may be part of an abbreviation or number
    Stop,
    Continue,
    Terminator,
    Close,
}

fn sentence_kind(c: u32) -> Sentence {
    static SETS: LazyLock<Vec<(Ranges, Sentence)>> = LazyLock::new(|| {
        sets("sb", &[
            ("lo", Sentence::Lower),
            ("up", Sentence::Upper),
            ("sp", Sentence::Space),
            ("le", Sentence::Letter),
            ("nu", Sentence::Numeric),
            ("at", Sentence::Stop),
            ("sc", Sentence::Continue),
            ("st", Sentence::Terminator),
            ("cl", Sentence::Close),
            ("ex", Sentence::Extend),
            ("fo", Sentence::Extend),
            ("se", Sentence::Sep),
        ])
    });
    match c {
        0x0d => Sentence::Cr,
        0x0a => Sentence::Lf,
        _ => SETS.iter().find(|(set, _)| properties::contains(set, c)).map_or(Sentence::Other, |s| s.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lengths of `\X` in Perl.
    #[test]
    fn clusters() {
        for (text, want) in [
            ("ab", 1),
            ("\r\n\n", 2),
            ("\n\r", 1),
            ("e\u{301}\u{323}x", 3),
            ("\u{1f1e9}\u{1f1ea}\u{1f1eb}", 2),
            ("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}!", 5),
            ("\u{1f44d}\u{1f3fd}\u{1f44d}", 2),
            ("a\u{200d}\u{1f467}", 2),
            ("\u{1100}\u{1161}\u{11a8}\u{1100}", 3),
            ("\u{ac00}\u{11a8}x", 2),
            ("\u{600}1", 2),
            ("\u{301}\u{301}a", 2),
            ("\u{915}\u{93e}", 2),
        ] {
            assert_eq!(cluster_len(text.chars().map(u32::from)), want, "{text:?}");
        }
    }
}
