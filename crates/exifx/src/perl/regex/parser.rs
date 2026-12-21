// SPDX-License-Identifier: GPL-3.0-or-later
//! Parser for regular expressions, with the errors and warnings of Perl 5.34.

use super::class::{self, ByteSet, CharSet};
use super::program::{contains, is_double_s};
use crate::perl::unicode::breaks::Break;
use crate::perl::unicode::cases::same_letters;
use crate::perl::unicode::names;
use crate::perl::utf8::{decode_char, not_allowed_message, MAX_CHAR};
use crate::perl::PStr;
use std::sync::Arc;

/// No upper limit in a quantifier.
pub(super) const INFINITE: u32 = u32::MAX;
/// Largest number allowed in a quantifier.
const MAX_COUNT: u32 = 65534;
/// Groups can be nested this deep.
const MAX_DEPTH: u32 = 1000;

/// A parsed expression.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Node {
    Empty,
    /// Never matches (`(*FAIL)`, `(?!)`).
    Fail,
    /// A byte. `true` if both cases of the letter match.
    Byte(u8, bool),
    /// One byte of a set.
    Set(ByteSet),
    /// A character that doesn't exist in texts of bytes.
    NoByte,
    /// A character that isn't ASCII. This and the next two only occur in expressions for texts of characters.
    Char(u64),
    /// A character of a set.
    Chars(Arc<CharSet>),
    /// A letter whose case doesn't matter. It may be a part of a character that stands for several letters, such as a
    /// ligature. (`strict`: ASCII letters are only the same as others of them.)
    Letter { c: u32, strict: bool },
    Assert(Assert),
    /// `\K`
    Keep,
    /// `\R`
    LineBreak,
    /// `\X`
    Cluster,
    /// `( )` with its number
    Group(u16, Box<Node>),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat { node: Box<Node>, min: u32, max: u32, lazy: bool },
    /// `(?> )` and possessive quantifiers
    Atomic(Box<Node>),
    Look { behind: bool, negative: bool, node: Box<Node> },
    /// Back reference to the first of these groups that is set.
    Ref { groups: Vec<u16>, fold: Fold },
    Cond { test: Test, yes: Box<Node>, no: Box<Node> },
    /// `(?1)`, `(?R)`, `(?&name)`
    Recurse(u16),
    Verb(Verb),
}

/// Assertions that look at the text around the current position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Assert {
    /// `^` or `\A`
    Start,
    /// `^` with the flag m
    LineStart,
    /// `$` or `\Z`
    End,
    /// `$` with the flag m
    LineEnd,
    /// `\z`
    VeryEnd,
    /// `\G`
    Pos,
    /// `\b`, with Unicode rules or not
    Word(bool),
    /// `\B`
    NotWord(bool),
    /// `\b` and `\B` (`true`) with Unicode rules in a text of characters
    CharWord(bool),
    /// `\b{gcb}` etc., and `\B{gcb}` etc. (`true`)
    Break(Break, bool),
}

/// How to compare the text of a group with what follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fold {
    None,
    /// The case of ASCII letters doesn't matter.
    Ascii,
    /// The case of letters doesn't matter.
    Unicode,
}

/// The condition of `(?(...)yes|no)`.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Test {
    /// One of these groups is set.
    Groups(Vec<u16>),
    /// Inside a recursion (into the given group).
    Recursion(Option<u16>),
    /// `(DEFINE)`: never true
    Define,
    /// A look-around.
    Look(Box<Node>),
}

/// Backtracking control verbs. The number is an index into the names of marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verb {
    Accept,
    Commit,
    Prune(Option<u16>),
    Skip(Option<u16>),
    Mark(u16),
    Then(Option<u16>),
}

/// How letters are compared, and what `\w`, `\d` and `\s` mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Charset {
    /// ASCII only, for byte strings
    #[default]
    Default,
    Locale,
    Unicode,
    Ascii,
    AsciiStrict,
}

/// The flags of an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) struct Flags {
    /// i: ignore the case of letters
    pub fold: bool,
    /// m: `^` and `$` match at every line
    pub multi_line: bool,
    /// s: `.` matches a newline too
    pub dot_all: bool,
    /// x: ignore white space and comments
    pub extended: bool,
    /// xx: ignore blanks in character classes too
    pub extended_more: bool,
    /// n: `( )` doesn't capture
    pub no_capture: bool,
    /// p: no effect (kept because it is printed)
    pub keep_copy: bool,
    /// a, aa, d, l, u
    pub charset: Charset,
}

impl Flags {
    /// Letters above 0x7f are letters.
    fn unicode(&self) -> bool {
        self.charset == Charset::Unicode
    }

    /// Letters above 0x7f have two cases.
    fn folds_all(&self) -> bool {
        !matches!(self.charset, Charset::Default | Charset::Locale)
    }
}

/// The result of parsing.
pub(super) struct Parsed {
    pub node: Node,
    /// Number of the last group.
    pub groups: u16,
    /// Names of groups with their numbers, in the order of the expression.
    pub names: Names,
    /// The expression contains characters above 0xff, so Perl stores it as UTF-8.
    pub utf8: bool,
    /// Something in the expression makes all of it use Unicode rules.
    pub unicode: bool,
    /// The number of warnings that Perl had written before it found the first of these characters.
    pub warnings_in_bytes: usize,
    /// The expression ends with a comment that isn't terminated.
    pub open_comment: bool,
    /// The expression contains `\A`.
    pub uses_a: bool,
    /// The expression contains characters that are the same as several others if the case is ignored.
    pub long_folds: bool,
    pub warnings: Vec<PStr>,
}

type Res<T> = Result<T, PStr>;

/// Why parsing stopped.
enum Stop {
    Error(Box<PStr>),
    /// Start again, with what is known now.
    Restart,
}

impl From<PStr> for Stop {
    fn from(e: PStr) -> Stop {
        Stop::Error(Box::new(e))
    }
}

/// Names of groups with their numbers.
pub(super) type Names = Vec<(PStr, Vec<u16>)>;

/// The groups of an expression, known after the first pass.
#[derive(Clone)]
struct Groups {
    /// Number of groups plus one
    total: u16,
    names: Names,
}

/// Parse an expression, for texts of characters (`chars`) or of bytes. This is repeated if it refers to groups that
/// come later, or if it turns out that Unicode rules apply.
pub(super) fn parse(src: &PStr, flags: Flags, chars: bool) -> Res<Parsed> {
    let (mut known, mut unicode) = (None, chars || src.is_utf8());
    loop {
        let mut p = Parser {
            src,
            src_utf8: src.is_utf8(),
            chars,
            pos: 0,
            flags,
            next_group: 1,
            known: known.clone(),
            need_groups: false,
            unicode,
            depends: false,
            class_depends: false,
            utf8: src.is_utf8(),
            warnings_in_bytes: 0,
            depth: 0,
            in_look: 0,
            quantified: false,
            names: Vec::new(),
            marks: Vec::new(),
            open_comment: false,
            uses_a: false,
            long_folds: false,
            warnings: Vec::new(),
        };
        if unicode && p.flags.charset == Charset::Default {
            p.flags.charset = Charset::Unicode;
        }
        match p.parse_all() {
            Ok(_) if p.need_groups && known.is_none() => {
                known = Some(Groups { total: p.next_group, names: p.names });
                unicode |= p.unicode;
            }
            Ok(node) => {
                let double_s = |n: &Node| matches!(n, Node::Cat(list) if is_double_s(list));
                return Ok(Parsed {
                    long_folds: p.long_folds || (p.flags.folds_all() && !p.is_strict() && contains(&node, double_s)),
                    node,
                    groups: p.next_group - 1,
                    names: p.names,
                    utf8: p.utf8,
                    unicode: unicode || p.utf8,
                    warnings_in_bytes: p.warnings_in_bytes,
                    open_comment: p.open_comment,
                    uses_a: p.uses_a,
                    warnings: p.warnings,
                });
            }
            Err(Stop::Restart) => unicode = true,
            Err(Stop::Error(e)) => return Err(*e),
        }
    }
}

struct Parser<'a> {
    src: &'a [u8],
    /// The expression is stored in UTF-8.
    src_utf8: bool,
    /// The texts are stored in UTF-8.
    chars: bool,
    pos: usize,
    flags: Flags,
    next_group: u16,
    /// All groups, if this isn't the first pass.
    known: Option<Groups>,
    /// All groups must be known to check a reference.
    need_groups: bool,
    unicode: bool,
    /// Something before this position, or in this character class, has another meaning with Unicode rules.
    depends: bool,
    class_depends: bool,
    utf8: bool,
    warnings_in_bytes: usize,
    depth: u32,
    in_look: u32,
    /// The last piece had a quantifier.
    quantified: bool,
    names: Names,
    marks: Vec<PStr>,
    /// The expression contains characters that are the same as several others if the case is ignored.
    long_folds: bool,
    open_comment: bool,
    uses_a: bool,
    warnings: Vec<PStr>,
}

/// An item in a character class.
enum Item {
    Char(u64),
    Set(CharSet),
}

impl Parser<'_> {
    // ---- messages ----------------------------------------------------------

    fn located(&self, msg: impl AsRef<[u8]>, pos: usize) -> PStr {
        let (a, b) = self.src.split_at(pos.min(self.src.len()));
        let text = [msg.as_ref(), b" in regex; marked by <-- HERE in m/", a, b" <-- HERE ", b, b"/"].concat();
        PStr::from(text).with_utf8(self.src_utf8)
    }

    /// An error with the position where it was found.
    fn error<T>(&self, msg: &str) -> Result<T, Stop> {
        Err(Stop::from(self.located(msg, self.pos)))
    }

    fn error_at<T>(&self, msg: &str, pos: usize) -> Result<T, Stop> {
        Err(Stop::from(self.located(msg, pos)))
    }

    /// An error whose message contains a part that isn't always the same. Perl cuts these off
    /// if the expression is very long.
    fn error_with<T>(&self, msg: impl AsRef<[u8]>, pos: usize) -> Result<T, Stop> {
        Err(Stop::from(self.located(msg, pos).slice(..511)))
    }

    /// An error without a position.
    fn plain_error<T>(&self, msg: &str) -> Result<T, Stop> {
        Err(Stop::from(plain_message(msg, self.src).with_utf8(self.src_utf8)))
    }

    fn warn(&mut self, msg: impl AsRef<[u8]>, pos: usize) {
        let w = self.located(msg, pos);
        self.warnings.push(w);
    }

    fn text(&self, from: usize, to: usize) -> &[u8] {
        self.src.get(from..to).unwrap_or(&[])
    }

    // ---- characters --------------------------------------------------------

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u8> {
        self.src.get(self.pos + n).copied()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.src.len()
    }

    /// Read the character `b` starts.
    fn take_char(&mut self, b: u8) -> u64 {
        if !self.src_utf8 || b < 0x80 {
            self.pos += 1;
            return b.into();
        }
        let (c, len) = decode_char(&self.src[self.pos..]);
        self.pos += len;
        c.unwrap_or(0xfffd)
    }

    fn starts_with(&self, s: &[u8]) -> bool {
        self.src[self.pos.min(self.src.len())..].starts_with(s)
    }

    /// Skip comments, and white space with the flag x.
    fn skip_ignored(&mut self) -> Result<(), Stop> {
        loop {
            if self.starts_with(b"(?#") {
                match self.src[self.pos..].iter().position(|&b| b == b')') {
                    Some(n) => self.pos += n + 1,
                    None => return self.plain_error("Sequence (?#... not terminated"),
                }
                continue;
            }
            if !self.flags.extended {
                return Ok(());
            }
            match self.peek() {
                Some(b'#') => match self.src[self.pos..].iter().position(|&b| b == b'\n') {
                    Some(n) => self.pos += n + 1,
                    None => {
                        self.pos = self.src.len();
                        self.open_comment = true;
                    }
                },
                Some(b) if self.src_utf8 && b >= 0x80 => match decode_char(&self.src[self.pos..]) {
                    (Some(0x85 | 0x200e | 0x200f | 0x2028 | 0x2029), len) => self.pos += len,
                    _ => return Ok(()),
                },
                Some(b) if class::PATTERN_SPACE.contains(b) => self.pos += 1,
                _ => return Ok(()),
            }
        }
    }

    /// Go to the next character that means something.
    fn advance(&mut self) -> Result<(), Stop> {
        self.pos += 1;
        self.skip_ignored()
    }

    fn skip_blanks(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    /// A decimal number (saturated).
    fn number(&mut self) -> Option<u32> {
        let start = self.pos;
        let mut n = 0u32;
        while let Some(d @ b'0'..=b'9') = self.peek() {
            n = n.saturating_mul(10).saturating_add((d - b'0').into());
            self.pos += 1;
        }
        (self.pos > start).then_some(n)
    }

    /// Use Unicode rules from here on, or for the whole expression if it makes a difference for what
    /// was before.
    fn require_unicode(&mut self) -> Result<(), Stop> {
        self.unicode = true;
        if self.flags.charset == Charset::Default {
            if self.depends {
                return Err(Stop::Restart);
            }
            self.flags.charset = Charset::Unicode;
        }
        Ok(())
    }

    /// There is a character that doesn't fit into a byte.
    fn require_utf8(&mut self) {
        if !self.utf8 {
            self.utf8 = true;
            self.warnings_in_bytes = self.warnings.len();
        }
    }

    // ---- structure ---------------------------------------------------------

    fn parse_all(&mut self) -> Result<Node, Stop> {
        self.skip_ignored()?;
        let node = self.alternatives()?;
        if !self.at_end() {
            self.pos += 1;
            return self.error("Unmatched )");
        }
        Ok(node)
    }

    fn alternatives(&mut self) -> Result<Node, Stop> {
        let first = self.branch()?;
        if self.peek() != Some(b'|') {
            return Ok(first);
        }
        let mut all = vec![first];
        while self.peek() == Some(b'|') {
            self.advance()?;
            all.push(self.branch()?);
        }
        Ok(Node::Alt(all))
    }

    /// `(?|...)`: groups in all alternatives have the same numbers.
    fn alternatives_reset(&mut self) -> Result<Node, Stop> {
        let first = self.next_group;
        let mut last = first;
        let mut all = Vec::new();
        loop {
            self.next_group = first;
            all.push(self.branch()?);
            last = last.max(self.next_group);
            if self.peek() != Some(b'|') {
                break;
            }
            self.advance()?;
        }
        self.next_group = last;
        Ok(if all.len() == 1 { all.remove(0) } else { Node::Alt(all) })
    }

    fn branch(&mut self) -> Result<Node, Stop> {
        self.skip_ignored()?;
        let mut items = Vec::new();
        self.quantified = false;
        // could a quantifier follow?
        let mut after_atom = false;
        while let Some(b) = self.peek() {
            if b == b'|' || b == b')' {
                break;
            }
            if b == b'{' && after_atom {
                if self.pos >= 2 && self.src[self.pos - 1].is_ascii_alphabetic() && self.src[self.pos - 2] == b'\\' {
                    self.pos += 1;
                    return self.error("Unescaped left brace in regex is illegal here");
                }
                self.warn("Unescaped left brace in regex is passed through", self.pos + 1);
            }
            let start = self.pos;
            let piece = self.piece()?;
            // ("ss" can be a sharp s)
            let is_s = |i: usize| self.src.get(i).is_some_and(|b| b.eq_ignore_ascii_case(&b's'));
            if self.flags.fold && self.by_default() && is_s(start) && self.pos == start + 1 && start > 0 && is_s(start - 1) {
                self.depends = true;
            }
            if piece.is_some() {
                after_atom = b != b'^' && !self.quantified;
            }
            match piece {
                Some(Node::Cat(list)) => items.extend(list),
                Some(Node::Empty) | None => {}
                Some(node) => items.push(node),
            }
        }
        Ok(match items.len() {
            0 => Node::Empty,
            1 => items.remove(0),
            _ => Node::Cat(items),
        })
    }

    /// An atom with its quantifier. `None` if there was only something like `(?i)`.
    fn piece(&mut self) -> Result<Option<Node>, Stop> {
        self.quantified = false;
        let start = self.pos;
        let Some(atom) = self.atom()? else { return Ok(None) };
        let (min, max) = match self.peek() {
            Some(b'*') => (0, INFINITE),
            Some(b'+') => (1, INFINITE),
            Some(b'?') => (0, 1),
            Some(b'{') => match self.braces()? {
                Some(limits) => limits,
                None => return Ok(Some(atom)),
            },
            _ => return Ok(Some(atom)),
        };
        // (this is the last character of the quantifier)
        self.advance()?;
        self.quantified = true;
        if min > max {
            self.warn("Quantifier {n,m} with n > m can't match", self.pos);
        }
        if max == INFINITE && self.src[start..].starts_with(b"\\K") {
            let msg = join(&[self.text(start, self.pos), b" is forbidden - matches null string many times"]);
            return self.error_with(msg, self.pos);
        }
        if max == INFINITE && !has_width(&atom) {
            let msg = join(&[self.text(start, self.pos), b" matches null string many times"]);
            self.warn(&msg, self.pos);
        }
        let mut lazy = false;
        let mut possessive = false;
        match self.peek() {
            Some(b'?') => {
                if min == max {
                    self.warn("Useless use of greediness modifier '?'", self.pos + 1);
                }
                lazy = true;
                self.advance()?;
            }
            Some(b'+') => {
                possessive = true;
                self.advance()?;
            }
            _ => {}
        }
        if let Some(b @ (b'*' | b'+' | b'?' | b'{')) = self.peek() {
            if b != b'{' || self.is_quantifier(self.pos) {
                self.pos += 1;
                return self.error("Nested quantifiers");
            }
        }
        if min > max {
            return Ok(Some(Node::Fail));
        }
        let node = Node::Repeat { node: Box::new(atom), min, max, lazy };
        Ok(Some(if possessive { Node::Atomic(Box::new(node)) } else { node }))
    }

    /// Is there a quantifier like `{2,3}` at this position?
    fn is_quantifier(&self, pos: usize) -> bool {
        parse_braces(self.src, pos).is_some()
    }

    /// Read `{2}`, `{2,}`, `{,3}` or `{2,3}`, up to the closing brace. `None` if this
    /// isn't a quantifier.
    fn braces(&mut self) -> Result<Option<(u32, u32)>, Stop> {
        let Some(b) = parse_braces(self.src, self.pos) else { return Ok(None) };
        for (n, end) in [(b.min, b.min_end), (b.max.unwrap_or(0), b.max_end)] {
            if n > MAX_COUNT {
                return self.error_with(format!("Quantifier in {{,}} bigger than {MAX_COUNT}"), end);
            }
        }
        self.pos = b.close;
        Ok(Some((b.min, b.max.unwrap_or(INFINITE))))
    }

    fn atom(&mut self) -> Result<Option<Node>, Stop> {
        let Some(b) = self.peek() else { return Ok(None) };
        let node = match b {
            b'^' => {
                self.advance()?;
                Node::Assert(if self.flags.multi_line { Assert::LineStart } else { Assert::Start })
            }
            b'$' => {
                self.advance()?;
                Node::Assert(if self.flags.multi_line { Assert::LineEnd } else { Assert::End })
            }
            b'.' => {
                self.advance()?;
                self.any(self.flags.dot_all)
            }
            b'[' => {
                self.pos += 1;
                let node = self.class()?;
                self.advance()?;
                node
            }
            b'(' => return self.group(),
            b'?' | b'+' | b'*' => {
                self.pos += 1;
                return self.error("Quantifier follows nothing");
            }
            b'\\' => {
                let node = self.escape()?;
                self.skip_ignored()?;
                node
            }
            b'{' => {
                self.pos += 1;
                self.skip_ignored()?;
                Node::Byte(b, false)
            }
            _ => {
                let c = self.take_char(b);
                self.skip_ignored()?;
                self.character(c)?
            }
        };
        Ok(Some(node))
    }

    /// `.` with the flag s or without it
    fn any(&self, newline: bool) -> Node {
        match (self.chars, newline) {
            (true, true) => Node::Chars(class::ANY_CHAR.clone()),
            (true, false) => Node::Chars(class::NOT_NEWLINE_CHAR.clone()),
            (false, true) => Node::Set(ByteSet::ALL),
            (false, false) => Node::Set(class::NOT_NEWLINE),
        }
    }

    /// A set of characters.
    fn set(&self, set: CharSet) -> Node {
        if self.chars && !set.is_ascii() { Node::Chars(Arc::new(set)) } else { Node::Set(set.low) }
    }

    /// How to compare what a reference refers to.
    fn ref_fold(&self) -> Fold {
        match self.flags.charset {
            _ if !self.flags.fold => Fold::None,
            Charset::AsciiStrict if self.chars => Fold::Ascii,
            _ if self.flags.folds_all() => Fold::Unicode,
            _ => Fold::Ascii,
        }
    }

    /// Does the flag of the text decide about the rules?
    fn by_default(&self) -> bool {
        self.flags.charset == Charset::Default
    }

    /// Are ASCII letters different from all others even if the case is ignored?
    fn is_strict(&self) -> bool {
        self.flags.charset == Charset::AsciiStrict
    }

    /// A character of the expression that stands for itself, in texts of characters.
    #[inline(never)]
    fn char_literal(&self, c: u64) -> Node {
        let strict = self.is_strict();
        if let Some(c) = u32::try_from(c).ok().filter(|_| self.flags.fold) {
            // (most ASCII letters have no other forms than two cases)
            let plain = |b: &u8| b.is_ascii_alphabetic() && (strict || !(class::is_outer_letter(c) || b"kKsS".contains(b)));
            if let Some(b) = u8::try_from(c).ok().filter(plain) {
                return Node::Byte(b, true);
            }
            let is_letter = same_letters(c).len() > 1 || class::long_fold(c, strict).is_some();
            if is_letter || (c >= 0x80 && class::is_inner_letter(c)) {
                return Node::Letter { c, strict };
            }
        }
        match u8::try_from(c) {
            Ok(b) if b < 0x80 => Node::Byte(b, false),
            _ => Node::Char(c),
        }
    }

    /// The same in byte strings.
    fn literal(&mut self, b: u8) -> Node {
        let unicode = self.flags.folds_all();
        self.long_folds |= self.flags.fold && unicode && !self.is_strict() && b == 0xdf;
        self.depends |= self.by_default() && self.flags.fold && class::other_case(b, true) != b && b >= 0x80;
        self.depends |= self.by_default() && self.flags.fold && b == 0xdf;
        if self.flags.fold && class::other_case(b, unicode) != b {
            Node::Byte(b, true)
        } else {
            Node::Byte(b, false)
        }
    }

    // ---- groups ------------------------------------------------------------
    // (for a group in a group in a group, these functions call themselves. What needs a lot of space on the stack must
    // not become a part of them)

    fn group(&mut self) -> Result<Option<Node>, Stop> {
        self.depth += 1;
        if self.depth >= MAX_DEPTH {
            self.pos += 1;
            return self.error("Too many nested open parens");
        }
        let (flags, look) = (self.flags, self.in_look);
        let result = self.group_inner()?;
        // flags set inside with (?i) end with the group, but "(?i)" itself isn't one
        if let GroupResult::Node(_) = result {
            self.flags = flags;
            if self.unicode && flags.charset == Charset::Default {
                self.flags.charset = Charset::Unicode;
            }
            // (they also decide if there can be white space after the group)
            self.skip_ignored()?;
        }
        self.in_look = look;
        self.depth -= 1;
        Ok(match result {
            GroupResult::Node(node) => Some(node),
            GroupResult::Flags => None,
        })
    }

    fn group_inner(&mut self) -> Result<GroupResult, Stop> {
        let open = self.pos + 1;
        self.pos += 1;
        if self.flags.extended {
            // white space isn't allowed between "(" and "?"
            let before = self.pos;
            self.skip_ignored()?;
            if self.pos > before && matches!(self.peek(), Some(b'?' | b'*')) {
                let c = if self.peek() == Some(b'?') { "?..." } else { "*VERB..." };
                self.pos += 1;
                let msg = format!("In '({c})', the '(' and '{}' must be adjacent", &c[..1]);
                return self.error_with(msg, self.pos);
            }
        } else {
            self.skip_ignored()?;
        }
        match self.peek() {
            Some(b'?') => self.special_group(open),
            Some(b'*') => self.verb(open),
            _ if self.flags.no_capture => self.finish(open, |n| n),
            _ => self.capture(open, None),
        }
    }

    /// Parse the contents of a group and its closing parenthesis.
    fn finish(&mut self, open: usize, wrap: impl FnOnce(Node) -> Node) -> Result<GroupResult, Stop> {
        let node = self.alternatives()?;
        self.close(open)?;
        Ok(GroupResult::Node(wrap(node)))
    }

    fn close(&mut self, open: usize) -> Result<(), Stop> {
        if self.peek() != Some(b')') {
            return self.error_at("Unmatched (", open);
        }
        self.pos += 1;
        Ok(())
    }

    fn capture(&mut self, open: usize, name: Option<PStr>) -> Result<GroupResult, Stop> {
        let n = self.next_group;
        if n == u16::MAX {
            return self.plain_error("Too many groups");
        }
        self.next_group += 1;
        if let Some(name) = name {
            match self.names.iter_mut().find(|(k, _)| *k == name) {
                Some((_, list)) if list.contains(&n) => {}
                Some((_, list)) => list.push(n),
                None => self.names.push((name, vec![n])),
            }
        }
        self.finish(open, |node| Node::Group(n, Box::new(node)))
    }

    fn look(&mut self, open: usize, behind: bool, negative: bool) -> Result<GroupResult, Stop> {
        self.in_look += 1;
        self.finish(open, |node| Node::Look { behind, negative, node: Box::new(node) })
    }

    /// `(?...`
    fn special_group(&mut self, open: usize) -> Result<GroupResult, Stop> {
        self.pos += 1;
        let Some(b) = self.peek() else { return self.error("Sequence (? incomplete") };
        let start = self.pos;
        self.pos += 1;
        match b {
            b':' => {
                self.skip_ignored()?;
                self.finish(open, |n| n)
            }
            b'|' => {
                self.need_groups = true;
                self.skip_ignored()?;
                let node = self.alternatives_reset()?;
                self.close(open)?;
                Ok(GroupResult::Node(node))
            }
            b'>' => {
                self.skip_ignored()?;
                self.finish(open, |n| Node::Atomic(Box::new(n)))
            }
            b'=' => self.look(open, false, false),
            b'!' => {
                self.skip_ignored()?;
                if self.peek() == Some(b')') {
                    self.advance()?;
                    return Ok(GroupResult::Node(Node::Fail));
                }
                self.look(open, false, true)
            }
            b'<' if matches!(self.peek(), Some(b'=' | b'!')) => {
                let negative = self.peek() == Some(b'!');
                self.pos += 1;
                if self.at_end() {
                    return self.error("Sequence (?... not terminated");
                }
                self.look(open, true, negative)
            }
            b'<' => self.named_group(open, b'>', "Sequence (?<... not terminated"),
            b'\'' => self.named_group(open, b'\'', "Sequence (?'... not terminated"),
            b'P' => match self.peek() {
                Some(b'<') => {
                    self.pos += 1;
                    if self.at_end() {
                        return self.error("Sequence (?P<... not terminated");
                    }
                    self.named_group(open, b'>', "Sequence (?<... not terminated")
                }
                Some(b'>') => {
                    self.pos += 1;
                    if self.at_end() {
                        return self.error("Sequence (?P>... not terminated");
                    }
                    self.named_recursion()
                }
                Some(b'=') => {
                    self.pos += 1;
                    let name = self.name()?;
                    if name.is_empty() || self.peek() != Some(b')') {
                        return self.error("Sequence ?P=... not terminated");
                    }
                    let groups = self.named(&name)?;
                    self.advance()?;
                    Ok(GroupResult::Node(Node::Ref { groups, fold: self.ref_fold() }))
                }
                next => {
                    if next.is_some() {
                        self.pos += 1;
                    }
                    let msg = join(&[b"Sequence (", self.text(open, self.pos), b"...) not recognized"]);
                    self.error_with(msg, self.pos)
                }
            },
            b'$' | b'@' => {
                let msg = format!("Sequence (?{}...) not implemented", b as char);
                self.error_with(msg, self.pos)
            }
            b'0' | b'R' => {
                if self.peek() != Some(b')') {
                    return self.plain_error("Sequence (?R) not terminated");
                }
                self.advance()?;
                Ok(GroupResult::Node(Node::Recurse(0)))
            }
            b'&' => self.named_recursion(),
            b'1'..=b'9' => {
                self.pos = start;
                self.recursion(None)
            }
            b'+' | b'-' if matches!(self.peek(), Some(b'1'..=b'9')) => self.recursion(Some(b)),
            b'+' => {
                self.pos += 1;
                self.error("Illegal pattern")
            }
            b'?' => {
                if self.peek() != Some(b'{') {
                    if !self.at_end() {
                        self.pos += 1;
                    }
                    let msg = join(&[b"Sequence (", self.text(open, self.pos), b"...) not recognized"]);
                    return self.error_with(msg, self.pos);
                }
                self.plain_error("Eval-group not allowed at runtime, use re 'eval'")
            }
            b'{' => self.plain_error("Eval-group not allowed at runtime, use re 'eval'"),
            b'(' => self.condition(),
            b'[' => self.error("The regex_sets feature is not supported"),
            0 => {
                self.pos -= 1;
                self.error("Sequence (? incomplete")
            }
            _ => {
                self.pos = start;
                self.inline_flags(open)
            }
        }
    }

    /// `(?i-s)` and `(?^i:...)`, from the first flag on.
    fn inline_flags(&mut self, open: usize) -> Result<GroupResult, Stop> {
        let mut flags = self.flags;
        let mut on = true;
        let mut charset: Option<u8> = None;
        let unknown = |p: &mut Self| {
            p.pos += 1;
            let msg = join(&[b"Sequence (", p.text(open, p.pos), b"...) not recognized"]);
            p.error_with(msg, p.pos)
        };
        let caret = self.peek() == Some(b'^');
        if caret {
            self.pos += 1;
            let charset = if self.unicode { Charset::Unicode } else { Charset::Default };
            flags = Flags { charset, keep_copy: flags.keep_copy, ..Flags::default() };
        }
        loop {
            let Some(b) = self.peek() else { return self.error("Sequence (?... not terminated") };
            match b {
                b'i' => flags.fold = on,
                b'm' => flags.multi_line = on,
                b's' => flags.dot_all = on,
                b'n' => flags.no_capture = on,
                b'x' => {
                    flags.extended = on;
                    flags.extended_more = on && self.src[..self.pos].last() == Some(&b'x');
                }
                b'p' => {
                    if on {
                        flags.keep_copy = true;
                    } else {
                        self.warn("Useless use of (?-p)", self.pos + 1);
                    }
                }
                b'a' | b'd' | b'l' | b'u' => {
                    let here = self.pos + 1;
                    if !on {
                        let msg = format!("Regexp modifier \"{}\" may not appear after the \"-\"", b as char);
                        return self.error_with(msg, here);
                    }
                    flags.charset = match (charset, b) {
                        (None, b'a') => Charset::Ascii,
                        (None, b'd') if self.unicode => Charset::Unicode,
                        (None, b'd') => Charset::Default,
                        (None, b'l') => Charset::Locale,
                        (None, _) => Charset::Unicode,
                        (Some(b'a'), b'a') if flags.charset == Charset::Ascii => Charset::AsciiStrict,
                        (Some(old), new) => return self.wrong_charset(old, new, here),
                    };
                    charset = Some(b);
                }
                b'o' | b'g' | b'c' => {
                    let (c, flag) = (b as char, if b == b'c' { "gc" } else if b == b'g' { "g" } else { "o" });
                    let msg = if on {
                        format!("Useless (?{c}) - use /{flag} modifier")
                    } else {
                        format!("Useless (?-{c}) - don't use /{flag} modifier")
                    };
                    self.warn(&msg, self.pos + 1);
                }
                b'-' => {
                    if !on || caret {
                        return unknown(self);
                    }
                    on = false;
                }
                b':' => {
                    self.flags = flags;
                    self.advance()?;
                    return self.finish(open, |n| n);
                }
                b')' => {
                    self.flags = flags;
                    self.advance()?;
                    return Ok(GroupResult::Flags);
                }
                _ => return unknown(self),
            }
            self.pos += 1;
        }
    }

    /// Several of the flags a, d, l and u.
    fn wrong_charset<T>(&self, old: u8, new: u8, pos: usize) -> Result<T, Stop> {
        let (a, b) = (old as char, new as char);
        let msg = if old == b'a' {
            "Regexp modifier \"a\" may appear a maximum of twice".to_string()
        } else if old == new {
            format!("Regexp modifier \"{a}\" may not appear twice")
        } else {
            format!("Regexp modifiers \"{a}\" and \"{b}\" are mutually exclusive")
        };
        self.error_with(msg, pos)
    }

    /// The name of a group. An error if it doesn't start with a letter.
    fn name(&mut self) -> Result<PStr, Stop> {
        let start = self.pos;
        match self.peek() {
            Some(b) if b == b'_' || b.is_ascii_alphabetic() => {
                while self.peek().is_some_and(|b| class::WORD.contains(b)) {
                    self.pos += 1;
                }
            }
            None => {}
            Some(_) => {
                self.pos += 1;
                return self.error("Group name must start with a non-digit word character");
            }
        }
        Ok(self.src[start..self.pos].into())
    }

    fn named_group(&mut self, open: usize, close: u8, unterminated: &str) -> Result<GroupResult, Stop> {
        let name = self.name()?;
        if name.is_empty() || self.peek() != Some(close) {
            return self.error(unterminated);
        }
        self.advance()?;
        self.capture(open, Some(name))
    }

    /// Number of groups plus one, if it is known.
    fn total(&self) -> Option<u16> {
        self.known.as_ref().map(|k| k.total)
    }

    /// The groups with a name. Some of them may come later.
    fn named(&mut self, name: &PStr) -> Result<Vec<u16>, Stop> {
        let Some(known) = &self.known else {
            self.need_groups = true;
            return Ok(Vec::new());
        };
        match known.names.iter().find(|(k, _)| k == name) {
            Some((_, list)) => Ok(list.clone()),
            None => self.error("Reference to nonexistent named group"),
        }
    }

    fn named_recursion(&mut self) -> Result<GroupResult, Stop> {
        let name = self.name()?;
        if name.is_empty() || self.at_end() {
            return self.error("Sequence (?&... not terminated");
        }
        let groups = self.named(&name)?;
        if self.peek() != Some(b')') {
            return self.error("Sequence (?&... not terminated");
        }
        self.advance()?;
        Ok(GroupResult::Node(Node::Recurse(groups.first().copied().unwrap_or(0))))
    }

    /// `(?1)`, `(?+1)`, `(?-1)`, from the number on.
    fn recursion(&mut self, sign: Option<u8>) -> Result<GroupResult, Stop> {
        let n = i64::from(self.number().unwrap_or(0));
        if self.peek() != Some(b')') {
            return self.error("Expecting close bracket");
        }
        let next = i64::from(self.next_group);
        let group = match sign {
            Some(b'-') => next - n,
            Some(_) => next + n - 1,
            None => n,
        };
        if group < 1 || self.total().is_some_and(|t| group >= i64::from(t)) {
            self.pos += 1;
            return self.error("Reference to nonexistent group");
        }
        if group >= next && self.total().is_none() {
            self.need_groups = true;
        }
        self.advance()?;
        Ok(GroupResult::Node(Node::Recurse(group.clamp(0, 0xffff) as u16)))
    }

    /// `(?(condition)yes|no)`, after the second parenthesis.
    #[inline(never)]
    fn condition(&mut self) -> Result<GroupResult, Stop> {
        let test = match self.peek() {
            Some(b'?') if matches!(self.peek_at(1), Some(b'=' | b'!' | b'<')) => self.look_condition()?,
            Some(b'?') if self.peek_at(1) == Some(b'{') => {
                return self.plain_error("Eval-group not allowed at runtime, use re 'eval'");
            }
            Some(b'*') if self.look_verb().is_some() => self.look_condition()?,
            Some(quote @ (b'<' | b'\'')) => {
                let close = if quote == b'<' { b'>' } else { b'\'' };
                self.pos += 1;
                let name = self.name()?;
                if name.is_empty() || self.at_end() {
                    let msg = format!("Sequence (?({}... not terminated", quote as char);
                    return self.error_with(msg, self.pos);
                }
                let groups = self.named(&name)?;
                if self.peek() != Some(close) {
                    let msg = format!("Sequence (?({}... not terminated", quote as char);
                    return self.error_with(msg, self.pos);
                }
                self.pos += 1;
                self.close_condition()?;
                Test::Groups(groups)
            }
            _ if self.starts_with(b"DEFINE") => {
                self.pos += 6;
                self.close_condition()?;
                Test::Define
            }
            Some(b'R') => {
                self.pos += 1;
                let group = match self.peek() {
                    Some(b'0') => {
                        self.pos += 1;
                        Some(0)
                    }
                    Some(b'1'..=b'9') => self.number().map(|n| n.min(0xffff) as u16),
                    Some(b'&') => {
                        self.pos += 1;
                        let name = self.name()?;
                        self.named(&name)?.first().copied().or(Some(0))
                    }
                    _ => None,
                };
                self.close_condition()?;
                Test::Recursion(group)
            }
            Some(b'1'..=b'9') => {
                let n = self.number().unwrap_or(0);
                self.close_condition()?;
                Test::Groups(vec![n.min(0xffff) as u16])
            }
            b => {
                if b.is_some() {
                    self.pos += 1;
                }
                return self.error("Unknown switch condition (?(...))");
            }
        };
        let yes = self.branch()?;
        let mut no = Node::Empty;
        if self.peek() == Some(b'|') {
            self.advance()?;
            if test == Test::Define {
                return self.error("(?(DEFINE)....) does not allow branches");
            }
            no = self.branch()?;
        }
        match self.peek() {
            Some(b')') => self.advance()?,
            None => return self.error("Switch (?(condition)... not terminated"),
            Some(_) => {
                self.advance()?;
                return self.error("Switch (?(condition)... contains too many branches");
            }
        }
        Ok(GroupResult::Node(Node::Cond { test, yes: Box::new(yes), no: Box::new(no) }))
    }

    fn close_condition(&mut self) -> Result<(), Stop> {
        if self.peek() != Some(b')') {
            if !self.at_end() {
                self.pos += 1;
            }
            return self.error("Switch condition not recognized");
        }
        self.advance()
    }

    /// A look-around used as a condition.
    fn look_condition(&mut self) -> Result<Test, Stop> {
        self.pos -= 1;
        match self.group()? {
            Some(node) => Ok(Test::Look(Box::new(node))),
            None => self.error("Unknown switch condition (?(...))"),
        }
    }

    // ---- verbs and look-around written as words ----------------------------

    /// `(*pla:...)` etc.: what kind of group this is, and the length of its name.
    fn look_verb(&self) -> Option<(usize, bool, bool)> {
        let names: [(&[u8], bool, bool); 8] = [
            (b"*pla:", false, false),
            (b"*positive_lookahead:", false, false),
            (b"*nla:", false, true),
            (b"*negative_lookahead:", false, true),
            (b"*plb:", true, false),
            (b"*positive_lookbehind:", true, false),
            (b"*nlb:", true, true),
            (b"*negative_lookbehind:", true, true),
        ];
        names.iter().find(|(n, ..)| self.starts_with(n)).map(|&(n, behind, negative)| (n.len(), behind, negative))
    }

    /// `(*...`
    fn verb(&mut self, open: usize) -> Result<GroupResult, Stop> {
        if let Some((n, behind, negative)) = self.look_verb() {
            self.pos += n;
            return self.look(open, behind, negative);
        }
        for name in [&b"*atomic:"[..], b"*asr:", b"*atomic_script_run:"] {
            if self.starts_with(name) {
                self.pos += name.len();
                return self.finish(open, |n| Node::Atomic(Box::new(n)));
            }
        }
        for name in [&b"*sr:"[..], b"*script_run:"] {
            // (bytes always belong to a single script)
            if self.starts_with(name) {
                self.pos += name.len();
                return self.finish(open, |n| n);
            }
        }
        let start = self.pos + 1;
        let Some(len) = self.src[start..].iter().position(|&b| b == b')') else {
            self.pos = self.src.len();
            return self.error("Unterminated '(*...' construct");
        };
        let end = start + len;
        let body = &self.src[start..end];
        let (verb, arg) = match body.iter().position(|&b| b == b':') {
            Some(n) => (&body[..n], Some(&body[n + 1..])),
            None => (body, None),
        };
        let mark = |p: &mut Self| {
            arg.map(|name| {
                let name = PStr::from(name);
                let i = p.marks.iter().position(|m| *m == name).unwrap_or_else(|| {
                    p.marks.push(name);
                    p.marks.len() - 1
                });
                i as u16
            })
        };
        let node = match verb {
            b"ACCEPT" => Node::Verb(Verb::Accept),
            b"COMMIT" => Node::Verb(Verb::Commit),
            b"F" | b"FAIL" => Node::Fail,
            b"PRUNE" => Node::Verb(Verb::Prune(mark(self))),
            b"SKIP" => Node::Verb(Verb::Skip(mark(self))),
            b"THEN" => Node::Verb(Verb::Then(mark(self))),
            b"" | b"MARK" => match mark(self) {
                Some(i) if arg != Some(b"") => Node::Verb(Verb::Mark(i)),
                _ => {
                    self.pos = end;
                    let msg = join(&[b"Verb pattern '", verb, b"' has a mandatory argument"]);
                    return self.error_with(msg, self.pos);
                }
            },
            _ => {
                self.pos = end + 1;
                let msg = if verb.first().is_some_and(u8::is_ascii_lowercase) {
                    join(&[b"Unknown '(*...)' construct '", verb, b"'"])
                } else {
                    join(&[b"Unknown verb pattern '", verb, b"'"])
                };
                return self.error_with(msg, self.pos);
            }
        };
        self.pos = end;
        self.advance()?;
        Ok(GroupResult::Node(node))
    }

    // ---- escapes -----------------------------------------------------------

    /// Something that starts with a backslash, outside of a character class.
    #[inline(never)]
    fn escape(&mut self) -> Result<Node, Stop> {
        let start = self.pos;
        self.pos += 1;
        let Some(b) = self.peek() else { return self.plain_error("Trailing \\") };
        let unicode = self.flags.unicode();
        self.pos += 1;
        let node = match b {
            b'A' => {
                self.uses_a = true;
                Node::Assert(Assert::Start)
            }
            b'Z' => Node::Assert(Assert::End),
            b'z' => Node::Assert(Assert::VeryEnd),
            b'G' => Node::Assert(Assert::Pos),
            b'K' if self.in_look > 0 => return self.error("\\K not permitted in lookahead/lookbehind"),
            b'K' => Node::Keep,
            b'b' | b'B' => {
                let negated = b == b'B';
                let kind = if self.peek() == Some(b'{') { Some(self.bound_type()?) } else { None };
                self.depends |= kind.is_none() && self.by_default();
                if let (Some(_), Charset::Ascii | Charset::AsciiStrict) = (kind, self.flags.charset) {
                    let flag: &[u8] = if self.is_strict() { b"/aa" } else { b"/a" };
                    let msg = join(&[b"Using /u for '", self.text(start, self.pos), b"' instead of ", flag]);
                    self.warn(msg, self.pos);
                }
                Node::Assert(match kind {
                    Some(kind) => Assert::Break(kind, negated),
                    None if self.chars && unicode => Assert::CharWord(negated),
                    None if negated => Assert::NotWord(unicode),
                    None => Assert::Word(unicode),
                })
            }
            b'R' if self.chars => {
                let crlf = Node::Cat(vec![Node::Byte(b'\r', false), Node::Byte(b'\n', false)]);
                let single = self.set(CharSet::with_property(class::VERTICAL, "vertspace"));
                Node::Atomic(Box::new(Node::Alt(vec![crlf, single])))
            }
            b'R' => Node::LineBreak,
            b'X' => Node::Cluster,
            b'C' => {
                self.pos -= 1;
                return self.error("\\C no longer supported");
            }
            b'N' if self.peek() == Some(b'{') && !self.is_quantifier(self.pos) => {
                let mut list = Vec::new();
                for c in self.named_chars()? {
                    list.push(self.character(c)?);
                }
                if list.len() == 1 { list.remove(0) } else { Node::Cat(list) }
            }
            b'N' => self.any(false),
            b'g' => return self.group_ref(start),
            b'k' => {
                let close = match self.peek() {
                    Some(b'<') => b'>',
                    Some(b'\'') => b'\'',
                    Some(b'{') => b'}',
                    _ => return self.error("Sequence \\k... not terminated"),
                };
                self.pos += 1;
                return self.named_ref(start, close);
            }
            b'1'..=b'9' => {
                self.pos = start + 1;
                let n = self.number().unwrap_or(0);
                // a larger number is an octal code if there aren't that many groups
                let groups = self.total().unwrap_or(self.next_group);
                if n > 9 && n >= u32::from(groups) && !matches!(b, b'8' | b'9') {
                    if self.total().is_none() {
                        self.need_groups = true;
                    }
                    self.pos = start + 1;
                    let c = self.octal(3);
                    return self.character(c.into());
                }
                return self.numbered_ref(n);
            }
            _ => {
                self.pos = start + 1;
                match self.class_escape(false)? {
                    Item::Char(c) => self.character(c)?,
                    Item::Set(set) => self.set(set),
                }
            }
        };
        Ok(node)
    }

    /// A character given by its number.
    fn character(&mut self, c: u64) -> Result<Node, Stop> {
        match u8::try_from(c) {
            _ if self.chars => Ok(self.char_literal(c)),
            Ok(b) => Ok(self.literal(b)),
            Err(_) => self.wide(c),
        }
    }

    /// A character above 0xff can't match in byte strings, unless it is the other case
    /// of an ASCII letter. It makes the expression use Unicode rules.
    fn wide(&mut self, c: u64) -> Result<Node, Stop> {
        self.require_utf8();
        self.require_unicode()?;
        let folds = self.flags.fold && self.flags.charset != Charset::AsciiStrict;
        self.long_folds |= self.flags.fold && u32::try_from(c).is_ok_and(|c| class::long_fold(c, false).is_some());
        Ok(match c {
            0x17f if folds => Node::Byte(b's', true),
            0x212a if folds => Node::Byte(b'k', true),
            0x212b if folds => Node::Byte(0xe5, true),
            0x39c | 0x3bc if folds => Node::Byte(0xb5, false),
            0x178 if folds => Node::Byte(0xff, false),
            _ => Node::NoByte,
        })
    }

    fn numbered_ref(&mut self, n: u32) -> Result<Node, Stop> {
        if n >= u32::from(self.next_group) {
            match self.total() {
                Some(total) if n >= u32::from(total) => return self.error("Reference to nonexistent group"),
                Some(_) => {}
                None => self.need_groups = true,
            }
        }
        self.depends |= self.by_default() && self.flags.fold;
        Ok(Node::Ref { groups: vec![n.min(0xffff) as u16], fold: self.ref_fold() })
    }

    /// `\g1`, `\g{1}`, `\g{-1}`, `\g{name}`, after the letter.
    fn group_ref(&mut self, start: usize) -> Result<Node, Stop> {
        let mut end = None;
        if self.peek() == Some(b'{') {
            let len = self.src[self.pos..].iter().position(|&b| b == b'}');
            let Some(len) = len else {
                self.pos += 1;
                if self.peek() == Some(b'-') {
                    self.pos += 1;
                }
                if !matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos = start + 3;
                    return self.named_ref(start, b'}');
                }
                self.number();
                return self.error("Unterminated \\g{...} pattern");
            };
            end = Some(self.pos + len);
            self.pos += 1;
            self.skip_blanks();
        }
        let number_start = self.pos;
        let relative = self.peek() == Some(b'-');
        if relative {
            self.pos += 1;
        }
        if end.is_some() && !matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos = number_start;
            return self.named_ref(start, b'}');
        }
        let digits = self.pos;
        let n = match self.number() {
            Some(0) => return self.error_at("Reference to invalid group 0", digits),
            Some(n) => n,
            None => return self.error("Unterminated \\g... pattern"),
        };
        let n = if relative {
            match u32::from(self.next_group).checked_sub(n) {
                Some(n) if n > 0 => n,
                _ => return self.error_at("Reference to nonexistent or unclosed group", digits),
            }
        } else {
            n
        };
        if let Some(end) = end {
            self.skip_blanks();
            if self.pos != end {
                return self.error("Unterminated \\g{...} pattern");
            }
            self.pos = end + 1;
        }
        self.numbered_ref(n)
    }

    /// `\k<name>` and the like, from the name on.
    fn named_ref(&mut self, start: usize, close: u8) -> Result<Node, Stop> {
        if close == b'}' {
            self.skip_blanks();
        }
        let name = self.name()?;
        if close == b'}' {
            self.skip_blanks();
        }
        if name.is_empty() || self.peek() != Some(close) {
            let msg = join(&[b"Sequence ", self.text(start, start + 3), b"... not terminated"]);
            return self.error_with(msg, self.pos);
        }
        let groups = self.named(&name)?;
        self.pos += 1;
        Ok(Node::Ref { groups, fold: self.ref_fold() })
    }

    /// `\b{wb}` and the like
    fn bound_type(&mut self) -> Result<Break, Stop> {
        self.pos += 1;
        let start = self.pos;
        let Some(len) = self.src[start..].iter().position(|&b| b == b'}') else {
            return self.error("Missing right brace on \\b{}");
        };
        let end = start + len;
        let kind = match self.src[start..end].trim_ascii() {
            b"gcb" | b"g" => Break::Cluster,
            b"lb" => Break::Line,
            b"sb" => Break::Sentence,
            b"wb" => Break::Word,
            name => {
                let msg = join(&[b"'", name, b"' is an unknown bound type"]);
                return self.error_with(msg, end);
            }
        };
        self.pos = end + 1;
        self.require_unicode()?;
        Ok(kind)
    }

    fn octal(&mut self, max: usize) -> u32 {
        let mut n = 0u32;
        for _ in 0..max {
            match self.peek() {
                Some(d @ b'0'..=b'7') => n = n.saturating_mul(8).saturating_add((d - b'0').into()),
                _ => break,
            }
            self.pos += 1;
        }
        n
    }

    /// `\x41`, `\x{263a}`, after the letter.
    fn hex(&mut self) -> Result<u64, Stop> {
        let digit = |b: Option<u8>| b.and_then(|b| (b as char).to_digit(16));
        if self.peek() != Some(b'{') {
            let mut n = 0;
            let mut count = 0;
            while let Some(d) = digit(self.peek()).filter(|_| count < 2) {
                n = n * 16 + u64::from(d);
                self.pos += 1;
                count += 1;
            }
            if let Some(c) = self.peek().filter(|b| count < 2 && b.is_ascii_alphanumeric()) {
                let c = c as char;
                let msg = format!("Non-hex character '{c}' terminates \\x early.  Resolved as \"\\x{{{n:02x}}}\"");
                self.warn(&msg, self.pos + 1);
            }
            return Ok(n);
        }
        let start = self.pos + 1;
        let Some(len) = self.src[start..].iter().position(|&b| b == b'}') else {
            self.pos = start;
            while digit(self.peek()).is_some() {
                self.pos += 1;
            }
            return self.error("Missing right brace on \\x{}");
        };
        let digits = self.src[start..start + len].trim_ascii().to_vec();
        self.pos = start + len + 1;
        let mut n = Some(0u64);
        for (i, &b) in digits.iter().enumerate() {
            match digit(Some(b)) {
                Some(d) => n = n.and_then(|n| n.checked_mul(16)?.checked_add(d.into())),
                None if b == b'_' && i > 0 => {}
                None => {
                    let read = String::from_utf8_lossy(&digits[..i]).replace('_', "");
                    let bad = char::from(b);
                    let quote = if b == b' ' || b.is_ascii_graphic() { "'" } else { "" };
                    let msg = format!(
                        "Non-hex character {quote}{bad}{quote} terminates \\x early.  Resolved as \"\\x{{{read:0>2}}}\""
                    );
                    self.warn(&msg, self.pos);
                    break;
                }
            }
        }
        if n.is_none() {
            self.warnings.push("Hexadecimal number > 0xffffffff non-portable".into());
        }
        let Some(n) = n.filter(|n| *n <= MAX_CHAR) else {
            let digits = String::from_utf8_lossy(&digits).replace('_', "");
            return self.error_with(not_allowed_message(&digits, 16), self.pos);
        };
        Ok(n)
    }

    /// `\N{U+41}`, from the brace on. ("U+41.42" is a sequence of characters.)
    fn named_chars(&mut self) -> Result<Vec<u64>, Stop> {
        let start = self.pos + 1;
        let Some(len) = self.src[start..].iter().position(|&b| b == b'}') else {
            self.pos = start;
            return self.error("Missing right brace on \\N{}");
        };
        let end = start + len;
        let name = self.src[start..end].trim_ascii();
        let Some(hex) = name.strip_prefix(b"U+") else {
            let Some(chars) = names::lookup(name) else {
                let msg = join(&[b"Unknown charname '", name, b"'"]);
                return self.error_with(msg, end);
            };
            self.pos = end + 1;
            self.require_unicode()?;
            return Ok(chars.into_iter().map(u64::from).collect());
        };
        self.pos = end + 1;
        let code = |s: &[u8]| u64::from_str_radix(std::str::from_utf8(s).ok()?, 16).ok();
        let Some(codes) = hex.split(|&b| b == b'.').map(code).collect() else {
            return self.error("Invalid hexadecimal number in \\N{U+...}");
        };
        self.require_unicode()?;
        Ok(codes)
    }

    /// An escape that means the same inside and outside of a character class, after
    /// the backslash.
    fn class_escape(&mut self, in_class: bool) -> Result<Item, Stop> {
        let Some(b) = self.peek() else { return self.plain_error("Trailing \\") };
        let start = self.pos;
        self.pos += 1;
        let unicode = self.flags.unicode();
        if self.by_default() && matches!(b, b'w' | b'W' | b's' | b'S') {
            *(if in_class { &mut self.class_depends } else { &mut self.depends }) = true;
        }
        let item = |c: u32| Item::Char(c.into());
        let set = |set: CharSet, negated: bool| Item::Set(if negated { set.not() } else { set });
        Ok(match b {
            b'd' | b'D' => set(self.by_charset(class::DIGIT, "digit"), b == b'D'),
            b'w' | b'W' => set(self.by_charset(class::word(unicode), "word"), b == b'W'),
            b's' | b'S' => set(self.by_charset(class::space(unicode), "xposixspace"), b == b'S'),
            b'h' | b'H' => set(self.with_high(class::HORIZONTAL, "horizspace"), b == b'H'),
            b'v' | b'V' => set(self.with_high(class::VERTICAL, "vertspace"), b == b'V'),
            b'p' | b'P' => return self.property(b == b'P'),
            b'n' => item(0x0a),
            b'r' => item(0x0d),
            b't' => item(0x09),
            b'f' => item(0x0c),
            b'e' => item(0x1b),
            b'a' => item(0x07),
            b'b' if in_class => item(0x08),
            b'x' => Item::Char(self.hex()?),
            b'o' => {
                if self.peek() != Some(b'{') {
                    return self.error("Missing braces on \\o{}");
                }
                self.pos += 1;
                let from = self.pos;
                let Some(len) = self.src[from..].iter().position(|&b| b == b'}') else {
                    return self.error("Missing right brace on \\o{}");
                };
                let end = from + len;
                self.skip_blanks();
                if self.pos == end {
                    self.pos = end + 1;
                    return self.error("Empty \\o{}");
                }
                let c = self.octal(usize::MAX);
                self.pos = end + 1;
                item(c)
            }
            b'c' => match self.peek() {
                Some(c @ 0x20..=0x7e) if c != b'{' && !(in_class && c == b']' && self.pos + 1 >= self.src.len()) => {
                    self.pos += 1;
                    item(u32::from(c.to_ascii_uppercase() ^ 64))
                }
                Some(b'{') => {
                    self.pos += 1;
                    return self.error("Use \";\" instead of \"\\c{\"");
                }
                _ => return self.error("Character following \"\\c\" must be printable ASCII"),
            },
            b'0'..=b'7' => {
                self.pos = start;
                item(self.octal(3))
            }
            _ if b >= 0x80 => {
                self.pos = start;
                Item::Char(self.take_char(b))
            }
            _ => {
                if b.is_ascii_alphanumeric() {
                    let msg = if in_class {
                        format!("Unrecognized escape \\{} in character class passed through", b as char)
                    } else {
                        format!("Unrecognized escape \\{} passed through", b as char)
                    };
                    self.warn(&msg, self.pos);
                }
                item(b.into())
            }
        })
    }

    /// These bytes, and in a text of characters those above 0xff that have a property.
    fn with_high(&self, bytes: ByteSet, property: &str) -> CharSet {
        if self.chars { CharSet::with_property(bytes, property) } else { CharSet::bytes(bytes) }
    }

    /// The same for a class that only has ASCII characters with the flag a.
    fn by_charset(&self, bytes: ByteSet, property: &str) -> CharSet {
        let ascii = matches!(self.flags.charset, Charset::Ascii | Charset::AsciiStrict);
        if ascii { CharSet::bytes(bytes) } else { self.with_high(bytes, property) }
    }

    /// `\pL`, `\p{Lu}`, `\P{L}`, `\p{^L}`, after the letter.
    fn property(&mut self, mut negate: bool) -> Result<Item, Stop> {
        let start = self.pos;
        let name = match self.peek() {
            None => return self.error("Empty \\p"),
            Some(b'{') => {
                let Some(len) = self.src[start..].iter().position(|&b| b == b'}') else {
                    self.pos += 1;
                    return self.error("Missing right brace on \\p{}");
                };
                self.pos = start + len + 1;
                &self.src[start + 1..start + len]
            }
            Some(_) => {
                self.pos += 1;
                &self.src[start..start + 1]
            }
        };
        let mut name = name.trim_ascii();
        if let Some(rest) = name.strip_prefix(b"^") {
            negate = !negate;
            name = rest.trim_ascii();
        }
        let Some(set) = CharSet::property(name, self.flags.fold) else {
            let msg = join(&[b"Can't find Unicode property definition \"", name, b"\""]);
            return self.error_with(msg, self.pos);
        };
        self.require_unicode()?;
        Ok(Item::Set(if negate { set.not() } else { set }))
    }

    // ---- character classes -------------------------------------------------

    /// A character class, after the opening bracket and up to the closing one.
    #[inline(never)]
    fn class(&mut self) -> Result<Node, Stop> {
        let (open, charset, warnings) = (self.pos, self.flags.charset, self.warnings.len());
        self.class_depends = false;
        let node = self.class_items(open)?;
        if self.flags.charset == charset {
            self.depends |= self.class_depends;
            return Ok(node);
        }
        // something in the class made it use Unicode rules, also for what was before
        self.warnings.truncate(warnings);
        self.pos = open;
        self.class_items(open)
    }

    fn class_items(&mut self, open: usize) -> Result<Node, Stop> {
        let mut set = CharSet::EMPTY;
        // a set isn't affected by the flag i
        let mut fixed = CharSet::EMPTY;
        // characters that stand for several letters
        let mut long = Vec::new();
        let dash_char = u32::from(b'-');
        let negate = self.peek() == Some(b'^');
        if negate {
            self.pos += 1;
        }
        let blanks = |p: &mut Self| {
            if p.flags.extended_more {
                p.skip_blanks();
            }
        };
        blanks(self);
        let mut first = true;
        loop {
            let item_start = self.pos;
            let Some(b) = self.peek() else { return self.error_at("Unmatched [", open) };
            if b == b']' && !first {
                break;
            }
            first = false;
            let low = self.class_item(open)?;
            blanks(self);
            // a range?
            if self.peek() == Some(b'-') && self.peek_at(1).is_some_and(|b| b != b']') {
                let dash = self.pos;
                if let Item::Set(s) = low {
                    let msg = join(&[b"False [] range \"", self.text(item_start, dash + 1), b"\""]);
                    self.warn(&msg, dash + 1);
                    fixed = fixed.or(s);
                    set.add_range(dash_char, dash_char);
                    self.pos += 1;
                    blanks(self);
                    continue;
                }
                self.pos += 1;
                blanks(self);
                if self.peek() == Some(b']') || self.at_end() {
                    self.add_item(&mut set, &low);
                    set.add_range(dash_char, dash_char);
                    continue;
                }
                let high = self.class_item(open)?;
                let end = self.pos;
                match high {
                    Item::Set(s) => {
                        let msg = join(&[b"False [] range \"", self.text(item_start, end), b"\""]);
                        self.warn(&msg, end);
                        self.add_item(&mut set, &low);
                        set.add_range(dash_char, dash_char);
                        fixed = fixed.or(s);
                    }
                    high => {
                        let (a, z) = (code(&low), code(&high));
                        if a > z {
                            let msg = join(&[b"Invalid [] range \"", self.text(item_start, end), b"\""]);
                            return self.error_with(msg, end);
                        }
                        if z > 0xff {
                            self.require_unicode()?;
                        }
                        set.add_range(a, z);
                        self.add_wide_folds(&mut set.low, a, z);
                    }
                }
                blanks(self);
                continue;
            }
            match low {
                Item::Set(s) => fixed = fixed.or(s),
                low => {
                    self.add_item(&mut set, &low);
                    let c = code(&low);
                    if c > 0xff {
                        // (Perl treats this as a character if it is the only one)
                        if item_start == open && self.peek() == Some(b']') {
                            self.require_utf8();
                        }
                        self.require_unicode()?;
                        self.add_wide_folds(&mut set.low, c, c);
                    }
                    let strict = self.is_strict();
                    if self.flags.fold && !negate && matches!(low, Item::Char(_)) && class::long_fold(c, strict).is_some() {
                        self.long_folds |= self.flags.folds_all();
                        if self.chars {
                            long.push(Node::Letter { c, strict });
                        }
                    }
                }
            }
        }
        self.warn_about_posix(open);
        if self.flags.fold {
            // (sharp s is the same as "ss", which a negated class doesn't care about)
            let other_letters = |b: u8| class::other_case(b, true) != b || (b == 0xdf && !negate);
            self.class_depends |= self.by_default() && (0x80..=0xff).any(|b| set.low.contains(b) && other_letters(b));
            if self.chars {
                set = set.folded(self.is_strict());
            } else {
                set.low = set.low.folded(self.flags.folds_all());
            }
        }
        let set = set.or(fixed);
        let set = self.set(if negate { set.not() } else { set });
        if long.is_empty() {
            return Ok(set);
        }
        long.push(set);
        Ok(Node::Alt(long))
    }

    /// Warn about `[:alpha:]` outside of a character class, at the end of a class.
    fn warn_about_posix(&mut self, open: usize) {
        let text = &self.src[open..self.pos];
        let (negated, text) = match text.strip_prefix(b"^") {
            Some(text) => (true, text),
            None => (false, text),
        };
        let [kind @ (b':' | b'=' | b'.'), name @ .., end] = text else { return };
        if kind != end || name.is_empty() {
            return;
        }
        let bare = name.strip_prefix(b"^").unwrap_or(name);
        let note = if *kind != b':' {
            " (but this one isn't implemented)"
        } else if negated || class::posix(bare, false, false).is_none() {
            " (but this one isn't fully valid)"
        } else {
            ""
        };
        let kind = *kind as char;
        let msg = format!("POSIX syntax [{kind} {kind}] belongs inside character classes{note}");
        self.warn(&msg, self.pos + 1);
    }

    fn add_item(&self, set: &mut CharSet, item: &Item) {
        if let Item::Char(_) = item {
            set.add_range(code(item), code(item));
        }
    }

    /// Characters above 0xff that are the other case of one below.
    fn add_wide_folds(&self, set: &mut ByteSet, from: u32, to: u32) {
        if !self.flags.fold || self.chars {
            return;
        }
        let mut add = |c: u32, b: u8| {
            if (from..=to).contains(&c) {
                set.insert(b);
            }
        };
        if self.flags.charset != Charset::AsciiStrict {
            add(0x17f, b's');
            add(0x212a, b'k');
        }
        add(0x212b, 0xe5);
        add(0x39c, 0xb5);
        add(0x3bc, 0xb5);
        add(0x178, 0xff);
    }

    /// One item of a class: a character, an escape or a POSIX class.
    fn class_item(&mut self, open: usize) -> Result<Item, Stop> {
        let Some(b) = self.peek() else { return self.error_at("Unmatched [", open) };
        let c = self.take_char(b);
        match b {
            b'[' => {
                if let Some(kind @ (b':' | b'.' | b'=')) = self.peek() {
                    if let Some(item) = self.posix_class(kind)? {
                        return Ok(item);
                    }
                }
                Ok(Item::Char(c))
            }
            b'\\' => {
                if self.at_end() {
                    return self.error("Unmatched [");
                }
                if self.peek() == Some(b'N') {
                    self.pos += 1;
                    if self.peek() == Some(b'{') {
                        // (of a sequence, a class takes the first)
                        return Ok(Item::Char(self.named_chars()?.first().copied().unwrap_or(0)));
                    }
                    return self.error("\\N in a character class must be a named character: \\N{...}");
                }
                self.class_escape(true)
            }
            _ => Ok(Item::Char(c)),
        }
    }

    /// `[:alpha:]`, after the bracket. `None` if it is something else.
    fn posix_class(&mut self, kind: u8) -> Result<Option<Item>, Stop> {
        let start = self.pos;
        let Some(len) = self.src[start + 1..].windows(2).position(|w| w == [kind, b']']) else {
            let name = self.src[start + 1..].iter().take_while(|b| b.is_ascii_lowercase()).count();
            let end = start + 1 + name;
            if kind == b':' && class::posix(&self.src[start + 1..end], false, false).is_some() {
                self.warn("Assuming NOT a POSIX class since there is no terminating ':'", end);
            }
            return Ok(None);
        };
        let name = &self.src[start + 1..start + 1 + len];
        if !name.iter().all(|&b| class::WORD.contains(b) || b == b'^') {
            return Ok(None);
        }
        let end = start + len + 3;
        if kind != b':' {
            let c = kind as char;
            let msg = format!("POSIX syntax [{c} {c}] is reserved for future extensions");
            return self.error_with(msg, end);
        }
        let (negate, bare) = match name.strip_prefix(b"^") {
            Some(rest) => (true, rest),
            None => (false, name),
        };
        let Some(set) = class::posix(bare, self.flags.unicode(), self.flags.fold) else {
            let msg = join(&[b"POSIX class [:", name, b":] unknown"]);
            return self.error_with(msg, end);
        };
        self.pos = end;
        self.class_depends |= self.by_default() && !matches!(bare, b"ascii" | b"digit" | b"xdigit");
        let property = match bare {
            b"upper" | b"lower" if self.flags.fold => "cased".to_string(),
            b"word" => "word".to_string(),
            _ => format!("xposix{}", String::from_utf8_lossy(bare)),
        };
        let set = if bare == b"ascii" { CharSet::bytes(set) } else { self.by_charset(set, &property) };
        Ok(Some(Item::Set(if negate { set.not() } else { set })))
    }
}

/// Text of a message with parts of the expression, which can be any bytes.
fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

enum GroupResult {
    Node(Node),
    /// Only flags were set, for the rest of the enclosing group.
    Flags,
}

fn code(item: &Item) -> u32 {
    match item {
        // (sets don't tell larger characters apart)
        Item::Char(c) => u32::try_from(*c).unwrap_or(u32::MAX),
        Item::Set(_) => 0,
    }
}

/// An error message without a position. Long expressions are cut.
pub(super) fn plain_message(msg: &str, src: &[u8]) -> PStr {
    let (shown, dots): (&[u8], &[u8]) = if src.len() > 127 { (&src[..117], b"...") } else { (src, b"") };
    [msg.as_bytes(), b" in regex m/", shown, dots, b"/"].concat().into()
}

/// A quantifier in braces.
struct Braces {
    min: u32,
    max: Option<u32>,
    /// Positions after the numbers, for errors.
    min_end: usize,
    max_end: usize,
    /// Position of the closing brace.
    close: usize,
}

/// Parse a quantifier in braces at a position. Blanks are allowed around the numbers,
/// and one of the numbers must be there.
fn parse_braces(src: &[u8], pos: usize) -> Option<Braces> {
    let mut i = pos + 1;
    let blanks = |i: &mut usize| {
        while matches!(src.get(*i), Some(b' ' | b'\t')) {
            *i += 1;
        }
    };
    let number = |i: &mut usize| {
        let start = *i;
        let mut n = 0u32;
        while let Some(d @ b'0'..=b'9') = src.get(*i) {
            n = n.saturating_mul(10).saturating_add((d - b'0').into());
            *i += 1;
        }
        (*i > start).then_some(n)
    };
    if src.get(pos) != Some(&b'{') {
        return None;
    }
    blanks(&mut i);
    let min = number(&mut i);
    let min_end = i;
    blanks(&mut i);
    let (mut max, mut max_end) = (min, min_end);
    if src.get(i) == Some(&b',') {
        i += 1;
        blanks(&mut i);
        max = number(&mut i);
        max_end = i;
        blanks(&mut i);
        min.or(max)?;
    }
    min.or(max)?;
    (src.get(i) == Some(&b'}')).then_some(Braces { min: min.unwrap_or(0), max, min_end, max_end, close: i })
}

/// May this match something other than the empty string?
fn has_width(node: &Node) -> bool {
    match node {
        Node::Empty | Node::Assert(_) | Node::Keep | Node::Look { .. } => false,
        Node::Verb(_) => false,
        Node::Fail => false,
        Node::Group(_, n) | Node::Atomic(n) => has_width(n),
        Node::Cat(list) | Node::Alt(list) => list.iter().any(has_width),
        Node::Repeat { node, max, .. } => *max > 0 && has_width(node),
        Node::Cond { yes, no, .. } => has_width(yes) || has_width(no),
        _ => true,
    }
}
