// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds the positions where a match can start.
//!
//! Most of the time spent with a regular expression that is searched in a large text goes
//! into positions where it doesn't match. What is known about the start of a match, and
//! strings that every match contains, are used to skip them.

use super::class::{self, ByteSet};
use super::parser::{Assert, INFINITE, Node, Verb};
use super::program::{
    byte_set, byte_width, char_set, folded_run, run_length, scan_single, walk, width, First, Scan, Traces,
};
use crate::unicode::utf8::push_char;
use memchr::memmem::Finder;

/// Where a match can start.
#[derive(Debug)]
pub(super) enum Start {
    Anywhere,
    /// At the start of the text
    Text,
    /// At the start of a line
    Line,
    /// Only at the first position that is tried
    Once,
    Byte(u8),
    Bytes2(u8, u8),
    Bytes3(u8, u8, u8),
    /// Any byte but this one
    Not(u8),
    Set(Box<[bool; 256]>),
}

/// A string that is part of every match.
#[derive(Debug)]
pub(super) struct Literal {
    pub finder: Finder<'static>,
    /// Its distance from the start of the match.
    pub min: usize,
    pub max: usize,
}

/// What is known about the matches of an expression.
#[derive(Debug)]
pub(super) struct Search {
    pub start: Start,
    pub literal: Option<Literal>,
    /// The match can't be shorter than this.
    pub min_len: usize,
    /// If there is no match that starts at some position, there is none that starts in the
    /// run of these bytes after it either.
    pub run: Option<Scan>,
    /// The whole expression is the string in `literal`.
    pub whole: bool,
    pub from: From,
    /// The expression has verbs, which see all attempts.
    pub verbs: bool,
}

impl From {
    /// Distance of `\G` from the start of the match. A match of this length counts as empty.
    pub fn offset(self) -> usize {
        match self {
            From::Before(n) | From::BeforePos(n) => n,
            From::Text => 0,
        }
    }
}

/// The first position that is tried. If the expression contains `\G`, a match can start
/// before the position of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum From {
    /// That many bytes before the end of the last match.
    Before(usize),
    /// That many bytes before the position of `\G`. This is the only one that is tried.
    BeforePos(usize),
    /// The start of the text.
    Text,
}

impl Search {
    pub fn new(root: &Node) -> Search {
        let mut special = false;
        let mut verbs = false;
        let mut references = Vec::new();
        walk(root, &mut |n| match n {
            Node::Recurse(_) => special = true,
            Node::Verb(_) => {
                special = true;
                verbs = true;
            }
            Node::Ref { groups, .. } => references.extend(groups),
            Node::Cond { .. } => special = true,
            _ => {}
        });
        let accept = {
            let mut found = false;
            walk(root, &mut |n| found |= matches!(n, Node::Verb(Verb::Accept) | Node::Recurse(_)));
            found
        };
        let mut literals = Literals::default();
        if !accept {
            literals.add(root);
            literals.flush();
        }
        let first = if special { First::ANY } else { First::new(root, First::ANY, Traces::Ignore) };
        let mut study = PosStudy::default();
        study.add(root, &mut Before::default(), true);
        let from = match study {
            PosStudy { seen: false, .. } => From::Before(0),
            PosStudy { floating: true, .. } => From::Text,
            PosStudy { fixed: true, offset, .. } => From::BeforePos(offset),
            PosStudy { offset, .. } => From::Before(offset),
        };
        let start = anchor(root).filter(|_| !special || study.fixed).unwrap_or_else(|| {
            let bytes: Vec<u8> = first.set.iter().take(4).collect();
            match bytes[..] {
                _ if first.end || first.set == ByteSet::ALL => Start::Anywhere,
                [a] => Start::Byte(a),
                [a, b] => Start::Bytes2(a, b),
                [a, b, c] => Start::Bytes3(a, b, c),
                _ if first.set.len() == 255 => Start::Not(first.set.not().iter().next().unwrap_or(0)),
                _ => Start::Set(Box::new(first.set.table())),
            }
        });
        Search {
            start: if matches!(from, From::BeforePos(_)) { Start::Once } else { start },
            literal: literals.best,
            min_len: if accept { 0 } else { byte_width(root).0 },
            run: if special { None } else { leading_run(root, &references, false) },
            whole: is_string(root),
            from,
            verbs,
        }
    }
}

/// Is the start of a match fixed by an assertion?
fn anchor(node: &Node) -> Option<Start> {
    match node {
        Node::Assert(Assert::Start) => Some(Start::Text),
        Node::Assert(Assert::LineStart) => Some(Start::Line),
        Node::Group(_, n) | Node::Atomic(n) => anchor(n),
        Node::Cat(list) => list.first().and_then(anchor),
        Node::Repeat { node, min: 1.., .. } => anchor(node),
        Node::Alt(list) => {
            let all = |s: fn(&Start) -> bool| list.iter().all(|n| anchor(n).is_some_and(|a| s(&a)));
            if all(|s| matches!(s, Start::Text)) {
                Some(Start::Text)
            } else if all(|s| matches!(s, Start::Line | Start::Text)) {
                Some(Start::Line)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The bytes of an unlimited loop at the start of the expression, if everything that can
/// follow it was tried when there is no match.
fn leading_run(node: &Node, references: &[u16], atomic: bool) -> Option<Scan> {
    match node {
        Node::Group(n, inner) if !references.contains(n) => leading_run(inner, references, atomic),
        Node::Atomic(n) => leading_run(n, references, true),
        Node::Cat(list) => list.first().and_then(|n| leading_run(n, references, atomic)),
        // (a lazy loop in an atomic group ends where the next start would be)
        Node::Repeat { node, max: INFINITE, lazy, .. } if !(*lazy && atomic) => {
            scan_single(node).map(|(scan, ..)| scan).filter(|scan| !matches!(scan, Scan::Sequence(_)))
        }
        _ => None,
    }
}

/// Is the expression just a string?
fn is_string(node: &Node) -> bool {
    match node {
        Node::Byte(_, false) | Node::Char(_) => true,
        Node::Cat(list) => list.iter().all(|n| matches!(n, Node::Byte(_, false) | Node::Char(_))),
        _ => false,
    }
}

/// Finds out where `\G` is. This follows what Perl does, because it has an influence on
/// which matches are found: it only tries earlier positions if `\G` isn't in one of several
/// alternatives or in an optional part.
#[derive(Clone, Copy, Debug, Default)]
struct PosStudy {
    seen: bool,
    /// The distance from the start isn't always the same.
    floating: bool,
    /// Every match contains `\G`.
    fixed: bool,
    /// Largest distance from the start.
    offset: usize,
}

/// What comes before a node.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    /// Minimum length
    min: usize,
    /// The length can vary.
    varies: bool,
    /// So it can because of an unlimited loop over one character. Perl treats these
    /// differently.
    unlimited: bool,
    /// There is a character before it.
    started: bool,
    /// So can the length of what comes before the node that contains it.
    outer: bool,
}

impl PosStudy {
    /// `always` tells if the node is part of every match.
    fn add(&mut self, node: &Node, at: &mut Before, always: bool) {
        match node {
            Node::Assert(Assert::Pos) => {
                self.seen = true;
                if self.floating || at.varies || at.unlimited || at.outer {
                    self.floating = true;
                    self.offset = 0;
                } else {
                    self.fixed |= always;
                    self.offset = self.offset.max(at.min);
                }
                return;
            }
            Node::Group(_, n) | Node::Atomic(n) => return self.add(n, at, always),
            Node::Cat(list) => return list.iter().for_each(|n| self.add(n, at, always)),
            Node::Repeat { max: 0, .. } => return,
            Node::Repeat { node, min: min @ 0..=1, max: INFINITE, .. }
                if at.started && !matches!(**node, Node::Alt(_)) && char_set(node).is_some() =>
            {
                at.min += *min as usize;
                at.unlimited = true;
                return;
            }
            Node::Repeat { node, min, .. } => {
                let outer = at.outer || (always && at.varies);
                let unlimited = always && *min > 0 && at.unlimited;
                self.add(node, &mut Before { outer, unlimited, started: at.started, ..Before::default() }, always && *min > 0);
            }
            Node::Alt(_) | Node::Look { .. } | Node::Cond { .. } => {
                let start = Before { outer: at.varies, started: at.started, ..Before::default() };
                match node {
                    Node::Alt(list) => list.iter().for_each(|n| self.add(n, &mut start.clone(), false)),
                    Node::Look { node, behind, negative } => {
                        self.add(node, &mut Before { started: start.started || *behind || *negative, ..start }, false);
                    }
                    Node::Cond { yes, no, .. } => {
                        self.add(yes, &mut start.clone(), false);
                        self.add(no, &mut start.clone(), false);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        let (min, max) = width(node);
        at.min = at.min.saturating_add(min);
        at.varies |= min != max;
        at.started |= min > 0;
    }
}

/// Collects the strings that are part of every match.
#[derive(Default)]
struct Literals {
    best: Option<Literal>,
    current: Vec<u8>,
    /// Distance of the current string from the start of the match.
    start: (usize, usize),
    /// Distance of the end of what was examined.
    end: (usize, usize),
}

impl Literals {
    fn advance(&mut self, (min, max): (usize, usize)) {
        self.end = (self.end.0.saturating_add(min), self.end.1.saturating_add(max));
    }

    /// The current string ends here.
    fn flush(&mut self) {
        let text = std::mem::take(&mut self.current);
        let better = match &self.best {
            None => !text.is_empty(),
            Some(best) => {
                let len = best.finder.needle().len();
                // a string at a fixed distance is more useful
                let fixed = |min: usize, max: usize| usize::from(min == max);
                let old = (len.min(2), fixed(best.min, best.max), len);
                (text.len().min(2), fixed(self.start.0, self.start.1), text.len()) > old
            }
        };
        if better {
            let finder = Finder::new(&text).into_owned();
            self.best = Some(Literal { finder, min: self.start.0, max: self.start.1 });
        }
    }

    fn add(&mut self, node: &Node) {
        if let Some(set) = byte_set(node) {
            if set.len() == 1 {
                if self.current.is_empty() {
                    self.start = self.end;
                }
                self.current.extend(set.iter());
            } else {
                self.flush();
            }
            self.advance((1, 1));
            return;
        }
        match node {
            Node::Char(c) => {
                if self.current.is_empty() {
                    self.start = self.end;
                }
                let len = self.current.len();
                push_char(&mut self.current, *c);
                let len = self.current.len() - len;
                self.advance((len, len));
            }
            Node::Empty | Node::Assert(_) | Node::Keep | Node::Look { .. } => {}
            Node::Group(_, n) | Node::Atomic(n) => self.add(n),
            Node::Cat(list) => {
                let mut i = 0;
                while i < list.len() {
                    // (one character can stand for several of these letters)
                    if let Some((n, width)) = folded_run(&list[i..], true) {
                        self.flush();
                        self.advance(width);
                        i += n;
                    } else {
                        self.add(&list[i]);
                        i += 1;
                    }
                }
            }
            Node::Repeat { node: inner, min, max, .. } if *min > 0 => {
                let times = if min == max && *min <= 16 { *min } else { 1 };
                (0..times).for_each(|_| self.add(inner));
                if min != max || times != *min {
                    self.flush();
                    let (a, b) = byte_width(inner);
                    let rest = if *max == INFINITE { usize::MAX } else { (*max - times) as usize };
                    let longest = if b == 0 { 0 } else { b.saturating_mul(rest) };
                    self.advance((a.saturating_mul((*min - times) as usize), longest));
                }
            }
            node => {
                self.flush();
                self.advance(byte_width(node));
            }
        }
    }
}

impl Start {
    /// The next position where a match can start, at or after `from`.
    pub fn next(&self, text: &[u8], from: usize) -> Option<usize> {
        let rest = text.get(from..)?;
        let found = match self {
            Start::Anywhere | Start::Once => Some(0),
            Start::Text => (from == 0).then_some(0),
            Start::Line => {
                if from == 0 || (text[from - 1] == b'\n' && !rest.is_empty()) {
                    Some(0)
                } else {
                    // (not after a newline at the end)
                    memchr::memchr(b'\n', rest).map(|n| n + 1).filter(|&n| n < rest.len())
                }
            }
            Start::Byte(a) => memchr::memchr(*a, rest),
            Start::Bytes2(a, b) => memchr::memchr2(*a, *b, rest),
            Start::Bytes3(a, b, c) => memchr::memchr3(*a, *b, *c, rest),
            Start::Not(b) => Some(run_length(rest, *b)).filter(|&n| n < rest.len()),
            Start::Set(table) => rest.iter().position(|&b| table[b as usize]),
        };
        found.map(|n| from + n)
    }
}

/// Is this a word character? Outside of the text it isn't.
pub(super) fn is_word(text: &[u8], pos: Option<usize>, unicode: bool) -> bool {
    let set = if unicode { class::word(true) } else { class::WORD };
    pos.and_then(|i| text.get(i)).is_some_and(|&b| set.contains(b))
}
