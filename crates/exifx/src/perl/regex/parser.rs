// SPDX-License-Identifier: GPL-3.0-or-later
//! Parser for regular expressions, with the errors and warnings of Perl 5.34.

use super::class::{self, ByteSet};
use crate::perl::utf8::{not_allowed_message, MAX_CHAR};
use crate::perl::PStr;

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
    Ref { groups: Vec<u16>, fold: bool },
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
    /// The expression ends with a comment that isn't terminated.
    pub open_comment: bool,
    /// The expression contains `\A`.
    pub uses_a: bool,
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

/// Parse an expression. This is repeated if it refers to groups that come later, or if it
/// turns out that Unicode rules apply.
pub(super) fn parse(src: &[u8], flags: Flags) -> Res<Parsed> {
    let (mut known, mut unicode) = (None, false);
    loop {
        let mut p = Parser {
            src,
            pos: 0,
            flags,
            next_group: 1,
            known: known.clone(),
            need_groups: false,
            unicode,
            utf8: false,
            depth: 0,
            in_look: 0,
            quantified: false,
            names: Vec::new(),
            marks: Vec::new(),
            open_comment: false,
            uses_a: false,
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
                return Ok(Parsed {
                    node,
                    groups: p.next_group - 1,
                    names: p.names,
                    utf8: p.utf8,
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
    pos: usize,
    flags: Flags,
    next_group: u16,
    /// All groups, if this isn't the first pass.
    known: Option<Groups>,
    /// All groups must be known to check a reference.
    need_groups: bool,
    unicode: bool,
    utf8: bool,
    depth: u32,
    in_look: u32,
    /// The last piece had a quantifier.
    quantified: bool,
    names: Names,
    marks: Vec<PStr>,
    open_comment: bool,
    uses_a: bool,
    warnings: Vec<PStr>,
}

/// An item in a character class.
enum Item {
    Byte(u8),
    /// A character above 0xff, which doesn't exist in byte strings.
    Wide(u32),
    Set(ByteSet),
}

impl Parser<'_> {
    // ---- messages ----------------------------------------------------------

    fn located(&self, msg: &str, pos: usize) -> PStr {
        let (a, b) = self.src.split_at(pos.min(self.src.len()));
        [msg.as_bytes(), b" in regex; marked by <-- HERE in m/", a, b" <-- HERE ", b, b"/"].concat().into()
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
    fn error_with<T>(&self, msg: impl AsRef<str>, pos: usize) -> Result<T, Stop> {
        Err(Stop::from(self.located(msg.as_ref(), pos).slice(..511)))
    }

    /// An error without a position.
    fn plain_error<T>(&self, msg: &str) -> Result<T, Stop> {
        Err(Stop::from(plain_message(msg, self.src)))
    }

    fn warn(&mut self, msg: &str, pos: usize) {
        let w = self.located(msg, pos);
        self.warnings.push(w);
    }

    fn text(&self, from: usize, to: usize) -> String {
        String::from_utf8_lossy(self.src.get(from..to).unwrap_or(&[])).into_owned()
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

    /// Use Unicode rules for the whole expression from now on.
    fn require_unicode(&mut self) -> Result<(), Stop> {
        if self.unicode || self.flags.charset != Charset::Default {
            self.unicode = true;
            return Ok(());
        }
        Err(Stop::Restart)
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
            let piece = self.piece()?;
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
            let msg = format!("{} is forbidden - matches null string many times", self.text(start, self.pos));
            return self.error_with(msg, self.pos);
        }
        if max == INFINITE && !has_width(&atom) {
            let msg = format!("{} matches null string many times", self.text(start, self.pos));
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
                Node::Set(if self.flags.dot_all { ByteSet::ALL } else { class::NOT_NEWLINE })
            }
            b'[' => {
                self.pos += 1;
                let set = self.class()?;
                self.advance()?;
                Node::Set(set)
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
                self.pos += 1;
                self.skip_ignored()?;
                self.literal(b)
            }
        };
        Ok(Some(node))
    }

    /// A character of the expression that stands for itself.
    fn literal(&self, b: u8) -> Node {
        let unicode = self.flags.unicode();
        if self.flags.fold && class::other_case(b, unicode) != b {
            Node::Byte(b, true)
        } else {
            Node::Byte(b, false)
        }
    }

    // ---- groups ------------------------------------------------------------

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
        self.advance()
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
                    Ok(GroupResult::Node(Node::Ref { groups, fold: self.flags.fold }))
                }
                next => {
                    if next.is_some() {
                        self.pos += 1;
                    }
                    let msg = format!("Sequence ({}...) not recognized", self.text(open, self.pos));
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
                    let msg = format!("Sequence ({}...) not recognized", self.text(open, self.pos));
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
            let msg = format!("Sequence ({}...) not recognized", p.text(open, p.pos));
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
                    let msg = format!("Verb pattern '{}' has a mandatory argument", String::from_utf8_lossy(verb));
                    return self.error_with(msg, self.pos);
                }
            },
            _ => {
                self.pos = end + 1;
                let name = String::from_utf8_lossy(verb);
                let msg = if verb.first().is_some_and(u8::is_ascii_lowercase) {
                    format!("Unknown '(*...)' construct '{name}'")
                } else {
                    format!("Unknown verb pattern '{name}'")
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
                if self.peek() == Some(b'{') {
                    self.bound_type()?;
                }
                Node::Assert(if b == b'b' { Assert::Word(unicode) } else { Assert::NotWord(unicode) })
            }
            b'R' => Node::LineBreak,
            b'X' => Node::Cluster,
            b'C' => {
                self.pos -= 1;
                return self.error("\\C no longer supported");
            }
            b'N' if self.peek() == Some(b'{') && !self.is_quantifier(self.pos) => match self.named_char()? {
                Item::Byte(b) => self.literal(b),
                Item::Wide(c) => self.wide(c)?,
                Item::Set(set) => Node::Set(set),
            },
            b'N' => Node::Set(class::NOT_NEWLINE),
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
                    return self.character(c);
                }
                return self.numbered_ref(n);
            }
            _ => {
                self.pos = start + 1;
                match self.class_escape(false)? {
                    Item::Byte(b) => self.literal(b),
                    Item::Wide(c) => self.wide(c)?,
                    Item::Set(set) => Node::Set(set),
                }
            }
        };
        Ok(node)
    }

    /// A character given by its number.
    fn character(&mut self, c: u32) -> Result<Node, Stop> {
        match u8::try_from(c) {
            Ok(b) => Ok(self.literal(b)),
            Err(_) => self.wide(c),
        }
    }

    /// A character above 0xff can't match in byte strings, unless it is the other case
    /// of an ASCII letter. It makes the expression use Unicode rules.
    fn wide(&mut self, c: u32) -> Result<Node, Stop> {
        self.require_unicode()?;
        self.utf8 = true;
        let folds = self.flags.fold && self.flags.charset != Charset::AsciiStrict;
        Ok(match c {
            0x17f if folds => Node::Byte(b's', true),
            0x212a if folds => Node::Byte(b'k', true),
            0x212b if folds => Node::Byte(0xe5, true),
            0x39c | 0x3bc if folds => Node::Byte(0xb5, false),
            0x178 if folds => Node::Byte(0xff, false),
            0x1e9e if folds => Node::Byte(0xdf, false),
            _ => Node::Fail,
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
        Ok(Node::Ref { groups: vec![n.min(0xffff) as u16], fold: self.flags.fold })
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
            let msg = format!("Sequence {}... not terminated", self.text(start, start + 3));
            return self.error_with(msg, self.pos);
        }
        let groups = self.named(&name)?;
        self.pos += 1;
        Ok(Node::Ref { groups, fold: self.flags.fold })
    }

    /// `\b{wb}` and the like. In byte strings these are approximately word boundaries.
    fn bound_type(&mut self) -> Result<(), Stop> {
        self.pos += 1;
        let start = self.pos;
        let Some(len) = self.src[start..].iter().position(|&b| b == b'}') else {
            return self.error("Missing right brace on \\b{}");
        };
        let end = start + len;
        let name = self.src[start..end].trim_ascii();
        if !matches!(name, b"gcb" | b"g" | b"lb" | b"sb" | b"wb") {
            let msg = format!("'{}' is an unknown bound type", String::from_utf8_lossy(name));
            return self.error_with(msg, end);
        }
        self.pos = end + 1;
        Ok(())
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
    fn hex(&mut self) -> Result<u32, Stop> {
        let digit = |b: Option<u8>| b.and_then(|b| (b as char).to_digit(16));
        if self.peek() != Some(b'{') {
            let mut n = 0;
            let mut count = 0;
            while let Some(d) = digit(self.peek()).filter(|_| count < 2) {
                n = n * 16 + d;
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
        // (texts don't have larger characters)
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// `\N{U+41}`, from the brace on.
    fn named_char(&mut self) -> Result<Item, Stop> {
        let start = self.pos + 1;
        let Some(len) = self.src[start..].iter().position(|&b| b == b'}') else {
            self.pos = start;
            return self.error("Missing right brace on \\N{}");
        };
        let end = start + len;
        let name = self.src[start..end].trim_ascii();
        let Some(hex) = name.strip_prefix(b"U+") else {
            let msg = format!("Unknown charname '{}'", String::from_utf8_lossy(name));
            return self.error_with(msg, end);
        };
        self.pos = end + 1;
        // ("U+41.42" is a sequence of characters, of which a class takes the first)
        let first = hex.split(|&b| b == b'.').next().unwrap_or(&[]);
        let code = std::str::from_utf8(first).ok().and_then(|s| u32::from_str_radix(s, 16).ok());
        let Some(code) = code else {
            return self.error("Invalid hexadecimal number in \\N{U+...}");
        };
        self.require_unicode()?;
        Ok(u8::try_from(code).map_or(Item::Wide(code), Item::Byte))
    }

    /// An escape that means the same inside and outside of a character class, after
    /// the backslash.
    fn class_escape(&mut self, in_class: bool) -> Result<Item, Stop> {
        let Some(b) = self.peek() else { return self.plain_error("Trailing \\") };
        let start = self.pos;
        self.pos += 1;
        let unicode = self.flags.unicode();
        let item = |c: u32| u8::try_from(c).map_or(Item::Wide(c), Item::Byte);
        Ok(match b {
            b'd' => Item::Set(class::DIGIT),
            b'D' => Item::Set(class::DIGIT.not()),
            b'w' => Item::Set(class::word(unicode)),
            b'W' => Item::Set(class::word(unicode).not()),
            b's' => Item::Set(class::space(unicode)),
            b'S' => Item::Set(class::space(unicode).not()),
            b'h' => Item::Set(class::HORIZONTAL),
            b'H' => Item::Set(class::HORIZONTAL.not()),
            b'v' => Item::Set(class::VERTICAL),
            b'V' => Item::Set(class::VERTICAL.not()),
            b'p' | b'P' => return self.property(b == b'P'),
            b'n' => Item::Byte(b'\n'),
            b'r' => Item::Byte(b'\r'),
            b't' => Item::Byte(b'\t'),
            b'f' => Item::Byte(0x0c),
            b'e' => Item::Byte(0x1b),
            b'a' => Item::Byte(0x07),
            b'b' if in_class => Item::Byte(0x08),
            b'x' => item(self.hex()?),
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
                    Item::Byte(c.to_ascii_uppercase() ^ 64)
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
            _ => {
                if b.is_ascii_alphanumeric() {
                    let msg = if in_class {
                        format!("Unrecognized escape \\{} in character class passed through", b as char)
                    } else {
                        format!("Unrecognized escape \\{} passed through", b as char)
                    };
                    self.warn(&msg, self.pos);
                }
                Item::Byte(b)
            }
        })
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
        let Some(set) = super::property::lookup(name, self.flags.fold) else {
            let msg = format!("Can't find Unicode property definition \"{}\"", String::from_utf8_lossy(name));
            return self.error_with(msg, self.pos);
        };
        self.require_unicode()?;
        Ok(Item::Set(if negate { set.not() } else { set }))
    }

    // ---- character classes -------------------------------------------------

    /// A character class, after the opening bracket and up to the closing one.
    fn class(&mut self) -> Result<ByteSet, Stop> {
        let open = self.pos;
        let unicode = self.flags.unicode();
        let mut set = ByteSet::EMPTY;
        // a set isn't affected by the flag i
        let mut fixed = ByteSet::EMPTY;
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
                    let msg = format!("False [] range \"{}\"", self.text(item_start, dash + 1));
                    self.warn(&msg, dash + 1);
                    fixed = fixed.or(s);
                    set.insert(b'-');
                    self.pos += 1;
                    blanks(self);
                    continue;
                }
                self.pos += 1;
                blanks(self);
                if self.peek() == Some(b']') || self.at_end() {
                    self.add_item(&mut set, &low);
                    set.insert(b'-');
                    continue;
                }
                let high = self.class_item(open)?;
                let end = self.pos;
                match high {
                    Item::Set(s) => {
                        let msg = format!("False [] range \"{}\"", self.text(item_start, end));
                        self.warn(&msg, end);
                        self.add_item(&mut set, &low);
                        set.insert(b'-');
                        fixed = fixed.or(s);
                    }
                    high => {
                        let (a, z) = (code(&low), code(&high));
                        if a > z {
                            let msg = format!("Invalid [] range \"{}\"", self.text(item_start, end));
                            return self.error_with(msg, end);
                        }
                        if z > 0xff {
                            self.require_unicode()?;
                        }
                        if a <= 0xff {
                            set = set.with_range(a as u8, z.min(0xff) as u8);
                        }
                        self.add_wide_folds(&mut set, a, z);
                    }
                }
                blanks(self);
                continue;
            }
            match low {
                Item::Set(s) => fixed = fixed.or(s),
                low => {
                    self.add_item(&mut set, &low);
                    if let Item::Wide(c) = low {
                        self.require_unicode()?;
                        // (Perl treats this as a character if it is the only one)
                        self.utf8 |= item_start == open && self.peek() == Some(b']');
                        self.add_wide_folds(&mut set, c, c);
                    }
                }
            }
        }
        self.warn_about_posix(open);
        if self.flags.fold {
            set = set.folded(unicode);
        }
        let set = set.or(fixed);
        Ok(if negate { set.not() } else { set })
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

    fn add_item(&self, set: &mut ByteSet, item: &Item) {
        if let Item::Byte(b) = item {
            set.insert(*b);
        }
    }

    /// Characters above 0xff that are the other case of one below.
    fn add_wide_folds(&self, set: &mut ByteSet, from: u32, to: u32) {
        if !self.flags.fold {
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
        self.pos += 1;
        match b {
            b'[' => {
                if let Some(kind @ (b':' | b'.' | b'=')) = self.peek() {
                    if let Some(item) = self.posix_class(kind)? {
                        return Ok(item);
                    }
                }
                Ok(Item::Byte(b))
            }
            b'\\' => {
                if self.at_end() {
                    return self.error("Unmatched [");
                }
                if self.peek() == Some(b'N') {
                    self.pos += 1;
                    if self.peek() == Some(b'{') {
                        return self.named_char();
                    }
                    return self.error("\\N in a character class must be a named character: \\N{...}");
                }
                self.class_escape(true)
            }
            _ => Ok(Item::Byte(b)),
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
            let msg = format!("POSIX class [:{}:] unknown", String::from_utf8_lossy(name));
            return self.error_with(msg, end);
        };
        self.pos = end;
        Ok(Some(Item::Set(if negate { set.not() } else { set })))
    }
}

enum GroupResult {
    Node(Node),
    /// Only flags were set, for the rest of the enclosing group.
    Flags,
}

fn code(item: &Item) -> u32 {
    match item {
        Item::Byte(b) => u32::from(*b),
        Item::Wide(c) => *c,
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
