// SPDX-License-Identifier: GPL-3.0-or-later
//! Compiler for regular expressions: turns the syntax tree into a program.
//!
//! The program has the same structure as the one Perl compiles: there are different kinds
//! of loops, and which one is used decides what the groups in it contain when it matches
//! zero times. What is known about the text that has to follow is used to skip alternatives
//! and iterations that can't lead to a match, so that they don't need any space on the stack.

use super::class::{self, ByteSet, CharSet};
use super::parser::{Assert, Fold, Node, Test, Verb, INFINITE};
use super::search::Search;
use crate::perl::unicode::cases;
use crate::perl::utf8::{char_len, is_continuation, push_char};
use memchr::memmem::Finder;
use std::sync::Arc;

/// An instruction. The numbers are positions in the tables of the [`Program`].
#[derive(Clone, Copy, Debug)]
pub(super) enum Inst {
    /// The end of the expression.
    Match,
    Fail,
    Byte(u8),
    /// One of two bytes (a letter in both cases).
    Either(u8, u8),
    /// Any byte but this one.
    Not(u8),
    Set(u32),
    /// Any bytes, this many.
    Skip(u32),
    Lit(u32),
    /// A string that contains letters whose case doesn't matter.
    LitFold(u32),
    /// A character of a set. This and the next one are for texts of characters.
    Chars(u32),
    /// The same as `LitFold`, with any letters.
    Folded(u32),
    Assert(Assert),
    Keep,
    LineBreak,
    Cluster,
    Open(u16),
    Close(u16),
    Jump(u32),
    /// Save the groups after the given one, to restore them if the match fails.
    Save(u16),
    Alt(u32),
    Split(u32),
    /// Loop over single bytes, or strings of a fixed length.
    Curly(u32),
    /// Loop over an expression with a fixed length.
    Block(u32),
    BlockEnd,
    /// Loop over any expression.
    Loop(u32),
    LoopEnd,
    Look(u32),
    LookEnd,
    /// With the position after the group.
    Atomic(u32),
    AtomicEnd,
    Ref(u32),
    CondGroups(u32),
    CondRecursion(u32),
    Call(u32),
    Return,
    Verb(Verb),
    /// `(*THEN)` in an alternative of this `Alt`
    Then(u32),
}

/// What can come next in the text if the match is to succeed.
#[derive(Debug)]
pub(super) enum Next {
    Any,
    /// This byte
    Byte(u8),
    /// One of these bytes, or the end of the text
    Table(Box<[bool; 256]>, bool),
}

impl Next {
    fn new(first: First) -> Next {
        if first.is_any() {
            return Next::Any;
        }
        match first.set.iter().next() {
            Some(b) if first.set.len() == 1 && !first.end => Next::Byte(b),
            _ => Next::Table(Box::new(first.set.table()), first.end),
        }
    }

    #[inline(always)]
    pub fn allows(&self, text: &[u8], pos: usize) -> bool {
        match self {
            Next::Any => true,
            Next::Byte(b) => text.get(pos) == Some(b),
            Next::Table(table, end) => match text.get(pos) {
                Some(&b) => table[b as usize],
                None => *end,
            },
        }
    }
}

/// How to count the bytes that belong to a loop.
#[derive(Debug)]
pub(super) enum Scan {
    Any,
    Only(u8),
    /// All but these bytes
    Not1(u8),
    Not2(u8, u8),
    Not3(u8, u8, u8),
    Set(Box<[bool; 256]>),
    /// A string of bytes from these sets
    Sequence(Vec<Scan>),
    /// `\R`
    LineBreak,
    /// Characters of a set
    Chars(Arc<CharSet>),
}

impl Scan {
    pub fn new(set: ByteSet) -> Scan {
        let rest: Vec<u8> = set.not().iter().take(4).collect();
        match rest[..] {
            [] => Scan::Any,
            [a] => Scan::Not1(a),
            [a, b] => Scan::Not2(a, b),
            [a, b, c] => Scan::Not3(a, b, c),
            _ => match set.iter().next() {
                Some(b) if set.len() == 1 => Scan::Only(b),
                _ => Scan::Set(Box::new(set.table())),
            },
        }
    }

    /// Does the first byte of the text belong to the loop?
    #[inline(always)]
    pub fn matches(&self, b: u8) -> bool {
        match self {
            Scan::Any => true,
            Scan::Only(x) => b == *x,
            Scan::Not1(x) => b != *x,
            Scan::Not2(x, y) => b != *x && b != *y,
            Scan::Not3(x, y, z) => b != *x && b != *y && b != *z,
            Scan::Set(table) => table[b as usize],
            Scan::Sequence(_) | Scan::LineBreak | Scan::Chars(_) => false,
        }
    }

    /// Number of bytes at the start of the text that belong to the loop.
    #[inline]
    pub fn count(&self, text: &[u8]) -> usize {
        if let Scan::Chars(set) = self {
            let mut len = 0;
            while let Some(n) = set.len_at(text, len) {
                len += n;
            }
            return len.min(text.len());
        }
        // (most loops are short, for which it isn't worth to call another function)
        let short = text.iter().take(16).take_while(|&&b| self.matches(b)).count();
        if short < 16 || short == text.len() {
            return short;
        }
        let rest = &text[16..];
        let more = match self {
            Scan::Any => None,
            Scan::Only(b) => return 16 + run_length(rest, *b),
            Scan::Not1(a) => memchr::memchr(*a, rest),
            Scan::Not2(a, b) => memchr::memchr2(*a, *b, rest),
            Scan::Not3(a, b, c) => memchr::memchr3(*a, *b, *c, rest),
            _ => rest.iter().position(|&b| !self.matches(b)),
        };
        16 + more.unwrap_or(rest.len())
    }
}

/// Number of times a byte is repeated at the start of the text.
pub(super) fn run_length(text: &[u8], b: u8) -> usize {
    let block = [b; 64];
    let len = text.chunks_exact(block.len()).take_while(|&part| part == block).count() * block.len();
    len + text[len..].iter().take_while(|&&x| x == b).count()
}

/// A loop over single bytes or strings of a fixed length.
#[derive(Debug)]
pub(super) struct Curly {
    pub scan: Scan,
    /// Number of bytes in each iteration. 0 stands for one character of any length.
    pub step: usize,
    pub min: usize,
    pub max: usize,
    pub lazy: bool,
    /// Giving back something that was matched can't help.
    pub possessive: bool,
    /// Group that contains the last iteration (0 for none).
    pub group: u16,
    /// Forget the groups that were set after the loop when it is tried with another length.
    pub unwind: bool,
    pub next: Next,
    /// The string that has to follow a lazy loop, if it is longer than one byte.
    pub until: Option<Box<Finder<'static>>>,
    /// The instruction after the loop.
    pub exit: u32,
    /// Perl leaves a lazy loop at the last character of the text even if it isn't the one
    /// that has to follow.
    pub at_last: bool,
}

impl Curly {
    /// The start of the iteration that ends at a position.
    #[inline(always)]
    pub fn back(&self, text: &[u8], pos: usize) -> usize {
        if self.step == 0 { chars_back(text, pos, 1) } else { pos - self.step }
    }

    /// The length of the iteration that starts at a position.
    #[inline(always)]
    pub fn len_at(&self, text: &[u8], pos: usize) -> usize {
        if self.step == 0 { char_len(text[pos]).min(text.len() - pos) } else { self.step }
    }
}

/// The position that is a number of characters before another one.
pub(super) fn chars_back(text: &[u8], mut pos: usize, count: usize) -> usize {
    for _ in 0..count {
        pos = pos.saturating_sub(1);
        while pos > 0 && is_continuation(text[pos]) {
            pos -= 1;
        }
    }
    pos
}

/// The position that is a number of characters after another one, or the end of the text.
pub(super) fn chars_on(text: &[u8], mut pos: usize, count: usize) -> usize {
    for _ in 0..count {
        let Some(b) = text.get(pos) else { return text.len() };
        pos += char_len(*b);
    }
    pos.min(text.len())
}

/// A loop over an expression with a fixed length and no groups inside, except for some in
/// other loops.
#[derive(Debug)]
pub(super) struct Block {
    pub min: u32,
    pub max: u32,
    pub lazy: bool,
    pub group: u16,
    /// Number of characters
    pub len: usize,
    pub next: Next,
    pub body: u32,
    pub exit: u32,
}

/// Alternatives.
#[derive(Debug)]
pub(super) struct Alt {
    /// For each byte, the alternatives that can start with it, as bits.
    pub table: Box<[u64; 256]>,
    /// The alternatives that can match at the end of the text.
    pub end: u64,
    pub targets: Vec<u32>,
    /// Keep the entry on the stack while the last alternative is tried.
    pub keep: bool,
    /// All of them are strings.
    pub strings: bool,
}

/// Decide whether to run (again) an expression, or to continue after it.
#[derive(Debug)]
pub(super) struct Split {
    pub lazy: bool,
    pub body: u32,
    pub exit: u32,
    pub first: Next,
    pub next: Next,
    /// Restore the groups after this one if the expression doesn't match.
    pub save: Option<u16>,
    pub memo: Option<u32>,
}

/// A loop that counts its iterations, or where they can be empty.
#[derive(Debug)]
pub(super) struct Loop {
    pub min: u32,
    pub max: u32,
    pub lazy: bool,
    pub floor: u16,
    pub body: u32,
    pub exit: u32,
    pub first: Next,
    pub next: Next,
    pub memo: Option<u32>,
}

/// Look-around.
#[derive(Debug)]
pub(super) struct Look {
    pub negative: bool,
    /// Lengths to try for a look-behind, the longest first.
    pub behind: Option<(usize, usize)>,
    pub body: u32,
    pub next: u32,
    /// Where to go if this is a condition that isn't true.
    pub otherwise: Option<u32>,
}

/// Back reference.
#[derive(Debug)]
pub(super) struct Ref {
    pub groups: Vec<u16>,
    pub fold: Fold,
}

/// A condition other than a look-around.
#[derive(Debug)]
pub(super) struct Cond {
    pub groups: Vec<u16>,
    pub recursion: Option<u16>,
    pub otherwise: u32,
}

/// Text whose case doesn't matter, in the form that `fc` returns.
#[derive(Debug)]
pub(super) struct Folded {
    pub chars: Vec<u32>,
    /// ASCII letters are only the same as others of them.
    pub strict: bool,
}

/// A compiled expression.
#[derive(Debug)]
pub(super) struct Program {
    /// This is for texts of characters.
    pub chars: bool,
    pub charsets: Vec<Arc<CharSet>>,
    pub texts: Vec<Folded>,
    pub insts: Vec<Inst>,
    pub sets: Vec<[bool; 256]>,
    pub lits: Vec<Vec<u8>>,
    /// Pairs of the two cases of each character.
    pub folded: Vec<Vec<(u8, u8)>>,
    pub curlies: Vec<Curly>,
    pub blocks: Vec<Block>,
    pub alts: Vec<Alt>,
    pub splits: Vec<Split>,
    pub loops: Vec<Loop>,
    pub looks: Vec<Look>,
    pub refs: Vec<Ref>,
    pub conds: Vec<Cond>,
    /// Entry points of the groups that are called by `(?1)`, with their numbers.
    pub calls: Vec<(u16, u32)>,
    /// Number of loops where the matcher can remember that it has failed at a position.
    pub memos: u32,
    pub groups: u16,
    pub search: Search,
}

/// The bytes a match can start with, and whether it can be at the end of the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct First {
    pub set: ByteSet,
    pub end: bool,
}

/// Where groups that are set by an attempt that fails can be noticed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Traces {
    /// Nowhere, because all groups are reset afterwards.
    Ignore,
    /// After look-arounds and atomic groups only: these never restore groups.
    Look,
    /// In a loop, where the groups may have been set by an earlier iteration, or inside of
    /// a look-around.
    Loop,
}

impl First {
    pub const ANY: First = First { set: ByteSet::ALL, end: true };
    const NONE: First = First { set: ByteSet::EMPTY, end: false };

    fn of(set: ByteSet) -> First {
        First { set, end: false }
    }

    fn or(self, o: First) -> First {
        First { set: self.set.or(o.set), end: self.end || o.end }
    }

    pub fn is_any(self) -> bool {
        self == First::ANY
    }

    /// The first bytes of a node that is followed by something.
    ///
    /// Skipping an attempt that can't succeed must not change the result, but an attempt
    /// that sets a group before it fails can be seen if the group was set before: only
    /// groups that weren't are forgotten. `traces` tells what to do about these.
    pub fn new(node: &Node, follow: First, traces: Traces) -> First {
        let visible = match traces {
            Traces::Ignore => false,
            Traces::Look => match node {
                Node::Look { .. } => count_groups(node) > 0,
                Node::Atomic(n) => width(n).0 == 0 && count_groups(n) > 0,
                _ => false,
            },
            Traces::Loop => width(node).0 == 0 && count_groups(node) > 0,
        };
        if visible {
            return First::ANY;
        }
        let new = |node, follow| First::new(node, follow, traces);
        match node {
            Node::Empty | Node::Keep => follow,
            Node::Fail | Node::NoByte => First::NONE,
            Node::Byte(..) | Node::Set(_) => First::of(byte_set(node).unwrap_or(ByteSet::ALL)),
            Node::Char(c) => First::of(ByteSet::single(char_bytes(*c)[0])),
            Node::Chars(set) => First::of(set.first_bytes()),
            Node::Letter { c, strict } => First::of(class::letter_starts(*c, *strict)),
            Node::Assert(Assert::End | Assert::LineEnd) => {
                First { set: follow.set.and(ByteSet::single(b'\n')), end: follow.end }
            }
            Node::Assert(Assert::VeryEnd) => First { set: ByteSet::EMPTY, end: follow.end },
            Node::Assert(_) => follow,
            Node::LineBreak => First::of(class::VERTICAL),
            Node::Cluster => First::of(ByteSet::ALL),
            Node::Group(_, n) | Node::Atomic(n) => new(n, follow),
            Node::Cat(list) => list.iter().rev().fold(follow, |f, n| new(n, f)),
            Node::Alt(list) => list.iter().fold(First::NONE, |f, n| f.or(new(n, follow))),
            Node::Repeat { max: 0, .. } => follow,
            Node::Repeat { node, min, .. } => {
                let first = new(node, follow);
                if *min == 0 { first.or(follow) } else { first }
            }
            Node::Look { behind: false, negative: false, node } => {
                let first = new(node, First::ANY);
                First { set: first.set.and(follow.set), end: first.end && follow.end }
            }
            Node::Look { behind: false, negative: true, node } => match byte_set(node) {
                Some(set) => First { set: follow.set.and(set.not()), end: follow.end },
                None => follow,
            },
            Node::Look { .. } => follow,
            Node::Cond { yes, no, .. } => new(yes, follow).or(new(no, follow)),
            Node::Ref { .. } | Node::Recurse(_) | Node::Verb(_) => First::ANY,
        }
    }
}

/// The character that Perl compares before it leaves a simple loop.
#[derive(Clone, Copy, Debug)]
enum Literal {
    Found(ByteSet),
    /// It can be in the next node.
    Next,
    /// It is something else.
    None,
}

impl Literal {
    fn new(node: &Node) -> Literal {
        Literal::of_list(std::slice::from_ref(node))
    }

    fn of_list(list: &[Node]) -> Literal {
        for (i, node) in list.iter().enumerate() {
            let literal = match node {
                Node::Byte(a, true) if a.is_ascii_alphabetic() => {
                    let set = byte_set(node).unwrap_or(ByteSet::ALL);
                    // Perl doesn't treat a single letter as text if the case is ignored,
                    // unless it has a third form (Kelvin sign, long s). Neither does it
                    // look at letters that can be a ligature.
                    match (a.to_ascii_lowercase(), list.get(i + 1)) {
                        (b's', Some(Node::Byte(b's' | b't' | b'S' | b'T', true))) => Literal::None,
                        (b'f', Some(Node::Byte(b'f' | b'i' | b'l' | b'F' | b'I' | b'L', true))) => Literal::None,
                        (b'k' | b's', _) => Literal::Found(set),
                        (_, Some(Node::Byte(b, _))) if b.is_ascii_alphabetic() || *b >= 0x80 => Literal::Found(set),
                        _ => Literal::None,
                    }
                }
                Node::Byte(b, _) => Literal::Found(ByteSet::single(*b)),
                Node::Char(c) => Literal::Found(ByteSet::single(char_bytes(*c)[0])),
                Node::Letter { c, strict } => Literal::Found(class::letter_starts(*c, *strict)),
                Node::Set(set) if set.len() == 1 => Literal::Found(*set),
                Node::Keep => Literal::Next,
                Node::Group(_, n) if **n == Node::Empty => Literal::Next,
                Node::Group(_, n) => Literal::new(n),
                Node::Repeat { node: n, .. } if matches!(FixedLoop::new(n), Some(FixedLoop { group: 1.., .. })) => {
                    Literal::None
                }
                // (a common first letter of several strings is compared before the rest)
                Node::Alt(list) => match strings_start(list) {
                    Some(b) => Literal::Found(ByteSet::single(b)),
                    None => Literal::None,
                },
                Node::Atomic(n)
                | Node::Look { behind: false, negative: false, node: n }
                | Node::Repeat { node: n, min: 1.., .. } => match Literal::new(n) {
                    Literal::Next => Literal::None,
                    l => l,
                },
                Node::Look { behind: true, negative: false, .. } => Literal::Next,
                Node::Cat(list) => Literal::of_list(list),
                _ => Literal::None,
            };
            if !matches!(literal, Literal::Next) {
                return literal;
            }
        }
        Literal::Next
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum StringKind {
    Empty,
    Exact,
    IgnoreCase,
}

/// Is this node a string for Perl?
fn string_kind(node: &Node) -> Option<StringKind> {
    let list = match node {
        Node::Empty => return Some(StringKind::Empty),
        Node::Cat(list) => &list[..],
        node => std::slice::from_ref(node),
    };
    let is_letter = |n: &Node| match n {
        Node::Byte(b, true) => b.is_ascii_alphabetic(),
        n => matches!(n, Node::Letter { .. }),
    };
    if list.iter().all(|n| matches!(n, Node::Byte(..) | Node::Char(_)) && !is_letter(n)) {
        return Some(StringKind::Exact);
    }
    let single = matches!(list, [Node::Byte(b, _)] if !matches!(b, b'k' | b's' | b'K' | b'S'));
    (list.iter().all(is_letter) && !single).then_some(StringKind::IgnoreCase)
}

/// Are all of these alternatives strings? Perl compiles them to another structure then, and
/// doesn't forget the groups that are set after them.
fn is_trie(list: &[Node]) -> bool {
    let kind = list.first().and_then(string_kind);
    kind.is_some() && list.iter().map(string_kind).all(|k| k == kind || k == Some(StringKind::Empty))
}

/// The byte that all of these strings start with.
fn strings_start(list: &[Node]) -> Option<u8> {
    let start = |n: &Node| match if let Node::Cat(list) = n { list.first()? } else { n } {
        Node::Byte(b, _) => Some(u64::from(*b)),
        Node::Char(c) => Some(*c),
        _ => None,
    };
    let first = start(list.first()?)?;
    let same = list.iter().all(|n| string_kind(n) == Some(StringKind::Exact) && start(n) == Some(first));
    same.then(|| char_bytes(first)[0])
}

/// A character in UTF-8.
fn char_bytes(c: u64) -> Vec<u8> {
    let mut out = Vec::new();
    push_char(&mut out, c);
    out
}

/// The set of bytes that a node matches, if it always matches exactly one byte.
pub(super) fn byte_set(node: &Node) -> Option<ByteSet> {
    match node {
        Node::Byte(b, false) => Some(ByteSet::single(*b)),
        Node::Byte(b, true) => Some(ByteSet::of(&[*b, class::other_case(*b, true)])),
        Node::Set(set) => Some(*set),
        Node::Alt(list) => list.iter().try_fold(ByteSet::EMPTY, |set, n| Some(set.or(byte_set(n)?))),
        _ => None,
    }
}

/// The set of characters that a node matches in a text of characters, if it always matches exactly one.
pub(super) fn char_set(node: &Node) -> Option<CharSet> {
    match node {
        Node::Char(c) => u32::try_from(*c).ok().map(CharSet::single),
        Node::Chars(set) => Some(CharSet::clone(set)),
        Node::Letter { c, strict } => class::letter_set(*c, *strict),
        Node::Alt(list) => list.iter().try_fold(CharSet::EMPTY, |set, n| Some(set.or(char_set(n)?))),
        node => byte_set(node).map(CharSet::bytes),
    }
}

/// Number of nodes at the start of a list that are compared with the text at once.
fn text_run(list: &[Node]) -> usize {
    // Do letters have to be the same, or does their case not matter? A letter of the second kind can be a part of a
    // ligature, but only with others like it.
    let mut kind = None;
    let fits = |n: &&Node| {
        let new = match n {
            Node::Letter { .. } => Some(true),
            Node::Byte(b, false) if b.is_ascii_alphabetic() => Some(false),
            Node::Char(c) if u32::try_from(*c).is_ok_and(class::is_letter) => Some(false),
            Node::Byte(..) | Node::Char(_) => None,
            _ => return false,
        };
        let fits = new.is_none() || kind.is_none() || new == kind;
        kind = kind.or(new);
        fits
    };
    list.iter().take_while(fits).count()
}

/// If a list starts with text whose case doesn't matter and that must be compared as a whole: how many nodes this is,
/// and its width (see [`width`]).
pub(super) fn folded_run(list: &[Node], bytes: bool) -> Option<(usize, (usize, usize))> {
    let run = text_run(list);
    let (min, max) = folded_text(&list[..run])?.width();
    Some((run, (min, if bytes { max * 4 } else { max })))
}

/// Text that contains letters whose case doesn't matter, if they need a comparison of characters.
fn folded_text(list: &[Node]) -> Option<Folded> {
    let strict = list.iter().find_map(|n| if let Node::Letter { strict, .. } = n { Some(*strict) } else { None })?;
    let chars = list.iter().flat_map(|n| match n {
        Node::Byte(b, _) => vec![b.to_ascii_lowercase().into()],
        Node::Char(c) => vec![u32::try_from(*c).unwrap_or(u32::MAX)],
        Node::Letter { c, strict } => class::fold(*c, *strict),
        _ => Vec::new(),
    });
    Some(Folded { chars: chars.collect(), strict })
}

impl Folded {
    /// The smallest and the largest number of characters that are the same text.
    fn width(&self) -> (usize, usize) {
        let (mut min, mut i) = (0, 0);
        while i < self.chars.len() {
            let long = |(c, _): (u32, &'static [u32])| class::long_fold(c, self.strict);
            let here = |l: &&[u32]| self.chars[i..].starts_with(l);
            i += cases::long_folds().filter_map(long).filter(here).map(<[u32]>::len).max().unwrap_or(1);
            min += 1;
        }
        (min, self.chars.len())
    }
}

/// Minimum and maximum length of the text a node matches, in characters. `usize::MAX` if there is no limit.
pub(super) fn width(node: &Node) -> (usize, usize) {
    measure(node, false)
}

/// The same in bytes. The minimum can be smaller than what is possible, and the maximum larger.
pub(super) fn byte_width(node: &Node) -> (usize, usize) {
    measure(node, true)
}

fn measure(node: &Node, bytes: bool) -> (usize, usize) {
    let width = |n: &Node| measure(n, bytes);
    match node {
        Node::Empty | Node::Keep | Node::Assert(_) | Node::Look { .. } => (0, 0),
        Node::Fail => (0, 0),
        Node::Byte(..) | Node::Set(_) | Node::NoByte => (1, 1),
        Node::Char(c) if bytes => (char_bytes(*c).len(), char_bytes(*c).len()),
        Node::Chars(set) if bytes => set.byte_len(),
        Node::Char(_) | Node::Chars(_) => (1, 1),
        Node::Letter { .. } => folded_run(std::slice::from_ref(node), bytes).map_or((0, 0), |(_, width)| width),
        Node::LineBreak => (1, 2),
        Node::Cluster => (1, usize::MAX),
        Node::Group(_, n) | Node::Atomic(n) => width(n),
        Node::Cat(list) => {
            let mut sum = (0usize, 0usize);
            let mut i = 0;
            while i < list.len() {
                let (n, (min, max)) = folded_run(&list[i..], bytes).unwrap_or_else(|| (1, width(&list[i])));
                sum = (sum.0.saturating_add(min), sum.1.saturating_add(max));
                i += n;
            }
            sum
        }
        Node::Alt(list) => list.iter().map(width).fold((usize::MAX, 0), |(a, b), (min, max)| (a.min(min), b.max(max))),
        Node::Repeat { node, min, max, .. } => {
            let (a, b) = width(node);
            let max = if *max == INFINITE { usize::MAX } else { *max as usize };
            (a.saturating_mul(*min as usize), if b == 0 { 0 } else { b.saturating_mul(max) })
        }
        Node::Cond { test: Test::Define, .. } => (0, 0),
        Node::Cond { yes, no, .. } => {
            let (a, b) = (width(yes), width(no));
            (a.0.min(b.0), a.1.max(b.1))
        }
        Node::Ref { .. } | Node::Recurse(_) => (0, usize::MAX),
        Node::Verb(Verb::Accept) => (0, usize::MAX),
        Node::Verb(_) => (0, 0),
    }
}

/// Number of groups in a node.
fn count_groups(node: &Node) -> usize {
    let mut n = 0;
    walk(node, &mut |x| n += usize::from(matches!(x, Node::Group(..))));
    n
}

/// Call a function for a node and all the nodes in it.
pub(super) fn walk<'a>(node: &'a Node, f: &mut dyn FnMut(&'a Node)) {
    f(node);
    match node {
        Node::Group(_, n) | Node::Atomic(n) | Node::Repeat { node: n, .. } | Node::Look { node: n, .. } => walk(n, f),
        Node::Cat(list) | Node::Alt(list) => list.iter().for_each(|n| walk(n, f)),
        Node::Cond { test, yes, no } => {
            if let Test::Look(n) = test {
                walk(n, f);
            }
            walk(yes, f);
            walk(no, f);
        }
        _ => {}
    }
}

/// Does a node contain one that matches the condition?
pub(super) fn contains(node: &Node, condition: impl Fn(&Node) -> bool) -> bool {
    let mut found = false;
    walk(node, &mut |n| found |= condition(n));
    found
}

/// In Perl, "ss" can match a single character if the case is ignored, so its length
/// isn't fixed.
pub(super) fn is_double_s(list: &[Node]) -> bool {
    list.windows(2).any(|w| matches!(w, [Node::Byte(b's' | b'S', true), Node::Byte(b's' | b'S', true)]))
}

/// The length of the text a node matches, if it is always the same.
fn fixed_width(node: &Node) -> Option<usize> {
    let (min, max) = width(node);
    let variable = min != max || contains(node, |n| match n {
        Node::Cat(list) => is_double_s(list),
        // (Perl doesn't know that this is empty)
        Node::Repeat { node, max: 0, .. } => width(node).1 == usize::MAX,
        _ => false,
    });
    (!variable).then_some(min)
}

/// The body of a loop that has a fixed length. Perl has a special kind of loop for these, unless
/// there are groups in it.
struct FixedLoop<'a> {
    /// The expression without the group around all of it.
    body: &'a Node,
    /// The number of this group, or 0.
    group: u16,
    len: usize,
}

impl FixedLoop<'_> {
    fn new(node: &Node) -> Option<FixedLoop<'_>> {
        let (body, group) = match node {
            Node::Group(n, inner) => (&**inner, *n),
            node => (node, 0),
        };
        if loop_groups(node) == LoopGroups::Other {
            return None;
        }
        let len = fixed_width(body).filter(|&n| n > 0)?;
        Some(FixedLoop { body, group, len })
    }
}

/// The groups that Perl sees in the body of a loop.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LoopGroups {
    None,
    /// A single one that contains all of it.
    Single,
    Other,
}

/// Find out which groups there are in the body of a loop.
///
/// Perl keeps this in flags of the part of the expression that it examines. The flags aren't
/// reset after an inner loop, so the groups in it only count if another loop follows, or
/// if they aren't just a single one.
fn loop_groups(node: &Node) -> LoopGroups {
    fn add(node: &Node, count: &mut usize, flags: &mut LoopGroups) {
        let any = |n: &Node| usize::from(loop_groups(n) != LoopGroups::None);
        match node {
            Node::Group(_, n) => {
                *count += 1;
                add(n, count, flags);
            }
            Node::Atomic(n) => add(n, count, flags),
            Node::Cat(list) => list.iter().for_each(|n| add(n, count, flags)),
            Node::Repeat { node, .. } => {
                *count += usize::from(*flags != LoopGroups::None);
                *flags = loop_groups(node);
            }
            Node::Look { node, .. } => *count += any(node),
            Node::Alt(list) => *count += list.iter().map(any).sum::<usize>(),
            Node::Cond { test, yes, no } => {
                if let Test::Look(n) = test {
                    add(n, count, flags);
                }
                *count += any(yes) + any(no);
            }
            _ => {}
        }
    }
    let (mut count, mut flags) = (0, LoopGroups::None);
    add(node, &mut count, &mut flags);
    match count {
        0 => flags,
        1 if matches!(node, Node::Group(..)) => LoopGroups::Single,
        _ => LoopGroups::Other,
    }
}

/// Is there a reference to a group before its end? It can see what the group contained when
/// a longer part of the text was tried.
fn refers_ahead(node: &Node, closed: &mut Vec<u16>) -> bool {
    match node {
        Node::Ref { groups, .. } => groups.iter().any(|n| !closed.contains(n)),
        Node::Group(n, inner) => {
            let found = refers_ahead(inner, closed);
            closed.push(*n);
            found
        }
        Node::Atomic(n) | Node::Look { node: n, .. } | Node::Repeat { node: n, .. } => refers_ahead(n, closed),
        Node::Cat(list) | Node::Alt(list) => list.iter().any(|n| refers_ahead(n, closed)),
        Node::Cond { test, yes, no } => {
            let test = match test {
                Test::Look(n) => refers_ahead(n, closed),
                Test::Groups(groups) => groups.iter().any(|n| !closed.contains(n)),
                _ => false,
            };
            test || refers_ahead(yes, closed) || refers_ahead(no, closed)
        }
        _ => false,
    }
}

/// How to scan a loop over a node that matches single characters, the length of these in bytes (0 if it varies), and the
/// bytes they start with.
pub(super) fn scan_single(node: &Node) -> Option<(Scan, usize, ByteSet)> {
    if let Some(set) = byte_set(node) {
        return Some((Scan::new(set), 1, set));
    }
    if let Node::Char(c) = node {
        let bytes = char_bytes(*c);
        let scans = bytes.iter().map(|b| Scan::Only(*b)).collect();
        return Some((Scan::Sequence(scans), bytes.len(), ByteSet::single(bytes[0])));
    }
    let set = char_set(node)?;
    let first = set.first_bytes();
    // (no byte of a character that isn't ASCII ends the loop)
    let scan = if set.has_all_others() { Scan::new(set.low) } else { Scan::Chars(Arc::new(set)) };
    Some((scan, 0, first))
}

struct Compiler<'a> {
    prog: Program,
    root: &'a Node,
    /// Number of the group that was closed last.
    last_close: u16,
    /// Nothing is known about what follows, because parts of the expression are called
    /// from elsewhere.
    recursive: bool,
    /// Has the expression any verbs?
    verbs: bool,
    /// Groups that are called and still have to be compiled.
    pending: Vec<u16>,
    /// The groups that are open, for `(*ACCEPT)`.
    open: Vec<u16>,
    /// What ends the part that is being compiled.
    end: Inst,
    /// The innermost alternation, for `(*THEN)`.
    alt: Option<u32>,
    traces: Traces,
    /// It can be seen which groups are set by something that fails afterwards, because this
    /// is in a look-around or because of the kind of references.
    watched: bool,
    /// The character that follows the current node, even if groups are closed or opened
    /// before it. Perl doesn't try to leave a loop where it isn't found, so these groups
    /// stay unchanged.
    literal: Option<ByteSet>,
    /// The string that follows the current node. (Empty if setting a group before all of it
    /// was compared would have an effect.)
    text: Vec<u8>,
    /// What follows a loop only depends on the position.
    independent: bool,
}

/// Compile a parsed expression, for texts of characters (`chars`) or of bytes.
pub(super) fn compile(root: &Node, groups: u16, chars: bool) -> Program {
    let recursive = contains(root, |n| matches!(n, Node::Recurse(_)));
    let verbs = contains(root, |n| matches!(n, Node::Verb(_)));
    let prog = Program {
        chars,
        charsets: Vec::new(),
        texts: Vec::new(),
        insts: Vec::new(),
        sets: Vec::new(),
        lits: Vec::new(),
        folded: Vec::new(),
        curlies: Vec::new(),
        blocks: Vec::new(),
        alts: Vec::new(),
        splits: Vec::new(),
        loops: Vec::new(),
        looks: Vec::new(),
        refs: Vec::new(),
        conds: Vec::new(),
        calls: Vec::new(),
        memos: 0,
        groups,
        search: Search::new(root),
    };
    let watched = refers_ahead(root, &mut Vec::new());
    let mut c = Compiler {
        prog,
        root,
        last_close: 0,
        recursive,
        verbs,
        pending: Vec::new(),
        open: Vec::new(),
        end: Inst::Match,
        alt: None,
        traces: if watched { Traces::Loop } else { Traces::Look },
        watched,
        literal: None,
        text: Vec::new(),
        independent: !verbs && !contains(root, |n| {
            matches!(n, Node::Ref { .. } | Node::Recurse(_) | Node::Cond { test: Test::Groups(_) | Test::Recursion(_), .. })
        }),
    };
    c.emit(root, First::ANY);
    c.push(Inst::Match);
    c.emit_calls();
    c.prog
}

impl Compiler<'_> {
    fn first(&self, node: &Node, follow: First) -> First {
        First::new(node, follow, self.traces)
    }

    fn push(&mut self, inst: Inst) -> u32 {
        self.prog.insts.push(inst);
        self.prog.insts.len() as u32 - 1
    }

    /// Position of the next instruction.
    fn here(&self) -> u32 {
        self.prog.insts.len() as u32
    }

    /// The groups called by `(?1)` are compiled separately.
    fn emit_calls(&mut self) {
        while let Some(n) = self.pending.pop() {
            let start = self.here();
            if let Some(call) = self.prog.calls.iter_mut().find(|c| c.0 == n) {
                call.1 = start;
            }
            self.last_close = 0;
            self.open.clear();
            self.end = Inst::Return;
            let root = self.root;
            if n == 0 {
                self.emit(root, First::ANY);
            } else {
                let mut found = None;
                walk(root, &mut |x| {
                    if matches!(x, Node::Group(i, _) if *i == n) && found.is_none() {
                        found = Some(x);
                    }
                });
                if let Some(group) = found {
                    self.emit(group, First::ANY);
                }
            }
            self.push(Inst::Return);
        }
    }

    fn emit(&mut self, node: &Node, follow: First) {
        let follow = if self.recursive { First::ANY } else { follow };
        let text = std::mem::take(&mut self.text);
        match node {
            Node::Empty => {}
            Node::Fail | Node::NoByte => {
                self.push(Inst::Fail);
            }
            Node::Byte(b, false) => {
                self.push(Inst::Byte(*b));
            }
            Node::Byte(b, true) => {
                self.push(Inst::Either(*b, class::other_case(*b, true)));
            }
            Node::Set(set) => self.emit_set(*set),
            Node::Chars(set) => self.emit_char_set(set.clone()),
            Node::Char(_) => self.emit_string(std::slice::from_ref(node)),
            Node::Letter { .. } => match char_set(node) {
                Some(set) => self.emit_char_set(Arc::new(set)),
                None => self.emit_string(std::slice::from_ref(node)),
            },
            Node::Assert(a) => {
                self.push(Inst::Assert(*a));
            }
            Node::Keep => {
                self.push(Inst::Keep);
            }
            Node::LineBreak => {
                self.push(Inst::LineBreak);
            }
            Node::Cluster => {
                self.push(Inst::Cluster);
            }
            Node::Group(n, inner) => {
                self.push(Inst::Open(*n));
                self.open.push(*n);
                if self.can_look_through() {
                    self.text = text;
                }
                // (that the group is closed can be seen even if the rest doesn't match)
                self.emit(inner, if self.traces == Traces::Loop { First::ANY } else { follow });
                self.open.pop();
                self.push(Inst::Close(*n));
                self.last_close = *n;
            }
            Node::Cat(list) => self.emit_list(list, follow, &text),
            Node::Alt(list) if self.watched && !is_trie(list) => self.emit_alt(list, follow),
            Node::Alt(list) => match (byte_set(node), char_set(node)) {
                (Some(set), _) => self.emit_set(set),
                (_, Some(set)) => self.emit_char_set(Arc::new(set)),
                _ => self.emit_alt(list, follow),
            },
            Node::Repeat { node, min, max, lazy } => {
                self.text = text;
                self.emit_repeat(node, *min, *max, *lazy, follow);
            }
            Node::Atomic(inner) => self.emit_atomic(inner, follow),
            Node::Look { behind, negative, node } => {
                self.emit_look(node, *behind, *negative, None);
            }
            Node::Ref { groups, fold } => {
                self.prog.refs.push(Ref { groups: groups.clone(), fold: *fold });
                self.push(Inst::Ref(self.prog.refs.len() as u32 - 1));
            }
            Node::Cond { test, yes, no } => self.emit_cond(test, yes, no, follow),
            Node::Recurse(n) => {
                let i = self.prog.calls.iter().position(|c| c.0 == *n).unwrap_or_else(|| {
                    self.prog.calls.push((*n, 0));
                    self.pending.push(*n);
                    self.prog.calls.len() - 1
                });
                self.push(Inst::Call(i as u32));
            }
            Node::Verb(Verb::Accept) => {
                for i in (0..self.open.len()).rev() {
                    self.push(Inst::Close(self.open[i]));
                }
                self.push(self.end);
            }
            Node::Verb(verb @ Verb::Then(_)) => {
                match self.alt {
                    Some(alt) => self.push(Inst::Then(alt)),
                    None => self.push(Inst::Verb(*verb)),
                };
            }
            Node::Verb(verb) => {
                self.push(Inst::Verb(*verb));
            }
        }
    }

    fn emit_set(&mut self, set: ByteSet) {
        let rest = set.not();
        let inst = if rest.is_empty() {
            Inst::Skip(1)
        } else if rest.len() == 1 {
            Inst::Not(rest.iter().next().unwrap_or(0))
        } else if set.len() == 1 {
            Inst::Byte(set.iter().next().unwrap_or(0))
        } else {
            Inst::Set(self.set_index(set))
        };
        self.push(inst);
    }

    fn emit_char_set(&mut self, set: Arc<CharSet>) {
        self.prog.charsets.push(set);
        self.push(Inst::Chars(self.prog.charsets.len() as u32 - 1));
    }

    fn set_index(&mut self, set: ByteSet) -> u32 {
        let table = set.table();
        let i = self.prog.sets.iter().position(|t| *t == table).unwrap_or_else(|| {
            self.prog.sets.push(table);
            self.prog.sets.len() - 1
        });
        i as u32
    }

    /// Nobody can see that a group was set if what comes after it doesn't match.
    fn can_look_through(&self) -> bool {
        self.traces != Traces::Loop
    }

    /// Add the string that a list of nodes starts with. Returns true if there is nothing else.
    fn add_text(&self, list: &[Node], text: &mut Vec<u8>) -> bool {
        list.iter().all(|node| match node {
            Node::Byte(b, false) => {
                text.push(*b);
                true
            }
            Node::Char(c) => {
                text.extend(char_bytes(*c));
                true
            }
            Node::Group(_, n) if self.can_look_through() => self.add_text(std::slice::from_ref(n), text),
            Node::Cat(list) => self.add_text(list, text),
            _ => false,
        })
    }

    /// A sequence. Characters in a row are compared at once. `text` is the string after it.
    fn emit_list(&mut self, list: &[Node], follow: First, text: &[u8]) {
        let mut follows = vec![follow; list.len()];
        for i in (1..list.len()).rev() {
            follows[i - 1] = self.first(&list[i], follows[i]);
        }
        let outer = self.literal;
        let mut literals = vec![outer; list.len()];
        for (i, literal) in literals.iter_mut().enumerate().take(list.len().saturating_sub(1)) {
            *literal = match Literal::of_list(&list[i + 1..]) {
                Literal::Found(set) => Some(set),
                Literal::Next => outer,
                Literal::None => None,
            };
        }
        let mut i = 0;
        while i < list.len() {
            let run = text_run(&list[i..]);
            let any = list[i..].iter().take_while(|n| **n == Node::Set(ByteSet::ALL)).count();
            if run > 1 {
                self.emit_string(&list[i..i + run]);
                i += run;
            } else if any > 1 {
                self.push(Inst::Skip(any as u32));
                i += any;
            } else {
                self.literal = literals[i];
                self.text.clear();
                if matches!(list[i], Node::Group(..) | Node::Repeat { lazy: true, .. }) {
                    let mut after = Vec::new();
                    if self.add_text(&list[i + 1..], &mut after) {
                        after.extend_from_slice(text);
                    }
                    self.text = after;
                }
                self.emit(&list[i], follows[i]);
                i += 1;
            }
        }
        self.literal = outer;
    }

    fn emit_string(&mut self, list: &[Node]) {
        if let Some(text) = folded_text(list) {
            self.prog.texts.push(text);
            self.push(Inst::Folded(self.prog.texts.len() as u32 - 1));
            return;
        }
        let mut pairs = Vec::with_capacity(list.len());
        for n in list {
            match n {
                Node::Byte(b, fold) => pairs.push((*b, if *fold { class::other_case(*b, true) } else { *b })),
                Node::Char(c) => pairs.extend(char_bytes(*c).into_iter().map(|b| (b, b))),
                _ => {}
            }
        }
        if pairs.iter().any(|(a, b)| a != b) {
            self.prog.folded.push(pairs);
            self.push(Inst::LitFold(self.prog.folded.len() as u32 - 1));
        } else {
            self.prog.lits.push(pairs.into_iter().map(|(b, _)| b).collect());
            self.push(Inst::Lit(self.prog.lits.len() as u32 - 1));
        }
    }

    fn emit_alt(&mut self, list: &[Node], follow: First) {
        // (one table has room for 64 alternatives)
        if list.len() > 64 {
            let (a, b) = list.split_at(63);
            let mut parts = a.to_vec();
            parts.push(Node::Alt(b.to_vec()));
            return self.emit_alt(&parts, follow);
        }
        let mut table = Box::new([0u64; 256]);
        let mut end = 0;
        for (i, node) in list.iter().enumerate() {
            // (verbs have an effect even if the alternative can't match)
            let first = if self.recursive || self.verbs { First::ANY } else { self.first(node, follow) };
            for b in first.set.iter() {
                table[b as usize] |= 1 << i;
            }
            end |= u64::from(first.end) << i;
        }
        let index = self.prog.alts.len() as u32;
        let strings = !self.recursive && is_trie(list);
        // (groups that are set after the alternatives are only visible outside of a look-around)
        let keep = self.verbs || (self.watched && !strings) || list.iter().any(|n| count_groups(n) > 0);
        self.prog.alts.push(Alt { table, end, targets: Vec::new(), keep, strings });
        self.push(Inst::Alt(index));
        let outer = self.alt.replace(index);
        let mut targets = Vec::new();
        let mut jumps = Vec::new();
        for (i, node) in list.iter().enumerate() {
            targets.push(self.here());
            self.emit(node, follow);
            if i + 1 < list.len() {
                jumps.push(self.push(Inst::Jump(0)));
            }
        }
        self.alt = outer;
        self.prog.alts[index as usize].targets = targets;
        self.patch(&jumps);
    }

    /// Let jumps go to the next instruction.
    fn patch(&mut self, jumps: &[u32]) {
        let here = self.here();
        for &j in jumps {
            self.prog.insts[j as usize] = Inst::Jump(here);
        }
    }

    fn emit_atomic(&mut self, inner: &Node, follow: First) {
        // a loop that doesn't give back anything
        if let Node::Repeat { node, min, max, lazy: false } = inner {
            if let Some(mut curly) = self.simple_loop(node, *min, *max, false, follow) {
                if curly.group == 0 {
                    curly.possessive = true;
                    curly.next = Next::Any;
                    return self.push_curly(curly);
                }
            }
        }
        let start = self.push(Inst::Atomic(0));
        let end = std::mem::replace(&mut self.end, Inst::AtomicEnd);
        let alt = self.alt.take();
        let literal = self.literal.take();
        self.emit(inner, First::ANY);
        self.literal = literal;
        self.alt = alt;
        self.end = end;
        self.push(Inst::AtomicEnd);
        self.prog.insts[start as usize] = Inst::Atomic(self.here());
    }

    fn emit_look(&mut self, node: &Node, behind: bool, negative: bool, otherwise: Option<u32>) -> usize {
        let behind = behind.then(|| width(node));
        let index = self.prog.looks.len();
        let body = self.here() + 1;
        self.prog.looks.push(Look { negative, behind, body, next: 0, otherwise });
        self.push(Inst::Look(index as u32));
        let end = std::mem::replace(&mut self.end, Inst::LookEnd);
        let alt = self.alt.take();
        let literal = self.literal.take();
        let watched = std::mem::replace(&mut self.watched, true);
        let traces = std::mem::replace(&mut self.traces, Traces::Loop);
        // (a look-behind has to end at the right position)
        let independent = self.independent;
        self.independent &= behind.is_none();
        self.emit(node, First::ANY);
        self.independent = independent;
        self.traces = traces;
        self.watched = watched;
        self.literal = literal;
        self.alt = alt;
        self.end = end;
        self.push(Inst::LookEnd);
        self.prog.looks[index].next = self.here();
        index
    }

    fn emit_cond(&mut self, test: &Test, yes: &Node, no: &Node, follow: First) {
        let mut look = None;
        let mut cond = None;
        match test {
            Test::Define => {
                // only here to be called
                return;
            }
            Test::Look(node) => {
                if let Node::Look { behind, negative, node } = &**node {
                    look = Some(self.emit_look(node, *behind, *negative, Some(0)));
                }
            }
            Test::Groups(groups) => {
                cond = Some(self.prog.conds.len());
                self.prog.conds.push(Cond { groups: groups.clone(), recursion: None, otherwise: 0 });
                self.push(Inst::CondGroups(self.prog.conds.len() as u32 - 1));
            }
            Test::Recursion(group) => {
                cond = Some(self.prog.conds.len());
                self.prog.conds.push(Cond { groups: Vec::new(), recursion: *group, otherwise: 0 });
                self.push(Inst::CondRecursion(self.prog.conds.len() as u32 - 1));
            }
        }
        self.emit(yes, follow);
        let jump = self.push(Inst::Jump(0));
        let otherwise = self.here();
        if let Some(i) = look {
            self.prog.looks[i].otherwise = Some(otherwise);
        }
        if let Some(i) = cond {
            self.prog.conds[i].otherwise = otherwise;
        }
        self.emit(no, follow);
        self.patch(&[jump]);
    }

    // ---- loops -------------------------------------------------------------

    /// A loop over single bytes or strings of single bytes, if this is one.
    fn simple_loop(&mut self, node: &Node, min: u32, max: u32, lazy: bool, follow: First) -> Option<Curly> {
        let (inner, group) = match node {
            Node::Group(n, inner) => (&**inner, *n),
            node => (node, 0),
        };
        let (scan, step, set) = if let Some(single) = scan_single(inner) {
            single
        } else if *inner == Node::LineBreak && group == 0 {
            (Scan::LineBreak, 1, class::VERTICAL)
        } else if let Node::Cat(list) = inner {
            if is_double_s(list) {
                return None;
            }
            let mut sets = Vec::with_capacity(list.len());
            for n in list {
                match n {
                    Node::Char(c) => sets.extend(char_bytes(*c).into_iter().map(ByteSet::single)),
                    n => sets.push(byte_set(n)?),
                }
            }
            let first = *sets.first()?;
            (Scan::Sequence(sets.iter().map(|&s| Scan::new(s)).collect()), sets.len(), first)
        } else {
            return None;
        };
        // (in Perl this is another kind of loop, which doesn't look ahead at the end of the text)
        let other = matches!(inner, Node::Cat(_) | Node::Alt(_));
        let text = std::mem::take(&mut self.text);
        let until = lazy && text.len() > 1 && matches!(scan, Scan::Any | Scan::Not1(_));
        let precise = follow;
        let follow = self.after_loop(follow, other, group);
        let limit = |n: u32| if n == INFINITE { usize::MAX } else { n as usize };
        let disjoint = !set.intersects(follow.set) && !matches!(scan, Scan::LineBreak);
        Some(Curly {
            scan,
            step,
            min: limit(min),
            max: limit(max),
            lazy,
            possessive: !lazy && (min == max || disjoint) && group == 0 && !(other && self.watched),
            group,
            unwind: group != 0 || (other && self.watched),
            next: Next::new(follow),
            until: (until && follow == precise).then(|| Box::new(Finder::new(&text).into_owned())),
            exit: 0,
            at_last: lazy && !other && follow != precise && follow.set.len() == 1,
        })
    }

    /// What follows a simple loop.
    fn after_loop(&self, follow: First, end: bool, group: u16) -> First {
        // (the group of the loop is changed before what follows is tried)
        let visible = self.recursive || follow.is_any() || (group != 0 && self.traces == Traces::Loop);
        match self.literal {
            _ if !visible => follow,
            Some(set) => First { set, end },
            None => First::ANY,
        }
    }

    fn push_curly(&mut self, mut curly: Curly) {
        if curly.group != 0 {
            self.last_close = curly.group;
        }
        curly.exit = self.here() + 1;
        self.prog.curlies.push(curly);
        self.push(Inst::Curly(self.prog.curlies.len() as u32 - 1));
    }

    fn emit_repeat(&mut self, node: &Node, min: u32, max: u32, lazy: bool, follow: First) {
        if max == 0 {
            return;
        }
        // (Perl doesn't repeat something that is always empty)
        let (min, max) = if width(node) == (0, 0) { (min.min(1), max.min(1)) } else { (min, max) };
        let groups = count_groups(node);
        let looks_ahead = follow.is_any() && self.literal.is_some();
        if groups == 0 && min == max && !looks_ahead {
            match byte_set(node) {
                Some(ByteSet::ALL) => {
                    self.push(Inst::Skip(min));
                    return;
                }
                Some(set) if min <= 4 => {
                    (0..min).for_each(|_| self.emit_set(set));
                    return;
                }
                _ => {}
            }
        }
        if let Some(curly) = self.simple_loop(node, min, max, lazy, follow) {
            return self.push_curly(curly);
        }
        if let Some(fixed) = FixedLoop::new(node) {
            return self.emit_block(&fixed, min, max, lazy, follow);
        }
        let floor = self.last_close;
        let save = (self.prog.groups > floor).then_some(floor);
        let nullable = width(node).0 == 0;
        let traces = self.traces;
        if max > 1 {
            self.traces = Traces::Loop;
        }
        let literal = self.literal.take();
        self.text.clear();
        // (what follows a loop inside of one with a limit depends on the number of iterations)
        let independent = self.independent;
        self.independent &= max == 1 || (max == INFINITE && min <= 1);
        let memo = (self.independent && max == INFINITE).then(|| {
            self.prog.memos += 1;
            self.prog.memos - 1
        });
        if min == 1 && max == 1 {
            if let Some(n) = save {
                self.push(Inst::Save(n));
            }
            self.emit(node, follow);
        } else if min == 0 && max == 1 {
            let split = self.start_split(lazy, node, follow, follow, save);
            self.emit(node, follow);
            self.end_split(split);
        } else if max == INFINITE && min <= 1 && !nullable && !self.verbs {
            let again = self.first(node, First::NONE).or(follow);
            if min == 0 {
                let split = self.start_split(lazy, node, follow, again, save);
                let start = self.prog.splits[split].body - 1;
                self.emit(node, again);
                self.push(Inst::Jump(start));
                self.prog.splits[split].memo = memo;
                self.end_split(split);
            } else {
                if let Some(n) = save {
                    self.push(Inst::Save(n));
                }
                let start = self.here();
                self.emit(node, again);
                let split = self.start_split(lazy, node, follow, again, save);
                self.prog.splits[split].body = start;
                self.prog.splits[split].memo = memo;
                self.end_split(split);
            }
        } else {
            let first = self.first(node, follow);
            let again = first.or(follow);
            let index = self.prog.loops.len();
            self.prog.loops.push(Loop {
                min,
                max,
                lazy,
                floor,
                body: 0,
                exit: 0,
                first: Next::new(if self.recursive || self.verbs { First::ANY } else { first }),
                next: Next::new(if self.recursive { First::ANY } else { follow }),
                memo,
            });
            self.push(Inst::Loop(index as u32));
            self.prog.loops[index].body = self.here();
            self.emit(node, again);
            self.push(Inst::LoopEnd);
            self.prog.loops[index].exit = self.here();
        }
        self.traces = traces;
        self.literal = literal;
        self.independent = independent;
    }

    fn start_split(&mut self, lazy: bool, node: &Node, follow: First, again: First, save: Option<u16>) -> usize {
        let index = self.prog.splits.len();
        let known = !self.recursive && !self.verbs;
        self.push(Inst::Split(index as u32));
        self.prog.splits.push(Split {
            lazy,
            body: self.here(),
            exit: 0,
            first: Next::new(if known { self.first(node, again) } else { First::ANY }),
            next: Next::new(if known { follow } else { First::ANY }),
            save,
            memo: None,
        });
        index
    }

    fn end_split(&mut self, index: usize) {
        self.prog.splits[index].exit = self.here();
    }

    fn emit_block(&mut self, fixed: &FixedLoop<'_>, min: u32, max: u32, lazy: bool, follow: First) {
        let FixedLoop { body: node, group, len } = *fixed;
        let index = self.prog.blocks.len();
        let body = self.here() + 1;
        let next = Next::new(self.after_loop(follow, true, group));
        self.prog.blocks.push(Block { min, max, lazy, group, len, next, body, exit: 0 });
        self.push(Inst::Block(index as u32));
        let end = std::mem::replace(&mut self.end, Inst::BlockEnd);
        let literal = self.literal.take();
        self.text.clear();
        let independent = std::mem::replace(&mut self.independent, false);
        self.emit(node, First::ANY);
        self.independent = independent;
        self.literal = literal;
        self.end = end;
        self.push(Inst::BlockEnd);
        self.prog.blocks[index].exit = self.here();
        if group != 0 {
            self.last_close = group;
        }
    }
}
