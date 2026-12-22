// SPDX-License-Identifier: GPL-3.0-or-later
//! The tokens of Perl's own parser, for the messages after an error.
//!
//! This follows `yylex` of Perl: the same tokens in the same order, and the same positions, because the
//! text that a message shows ("near ...") starts at one of the last tokens and ends where Perl has stopped reading.
//! Perl reads a file line by line. Text of the lines before is gone, unless it has skipped the space after a token
//! to see what comes next.

mod quotes;
mod words;

use super::lex::{is_operator_word, is_space, is_word, is_word_start, name_end, normal_name};
use words::is_keyword;

/// What can come next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Expect {
    Operator,
    Term,
    /// An operand, or the operator `//`.
    TermOrDor,
    Statement,
    Block,
    AttrBlock,
    AttrTerm,
    TermBlock,
    /// A block whose end is followed by an operand (`map { ... } @list`).
    BlockAndTerm,
    /// A name, a block or an operand after a sigil or a function like `print`.
    Ref,
    /// What follows an arrow: `@*`, `%*`...
    PostDeref,
}

/// Something that Perl says about the source.
#[derive(Debug)]
pub enum Message {
    Warning(Vec<u8>),
    Error(Vec<u8>),
}

/// The end of the parser: an error after which Perl doesn't go on.
pub struct Fatal {
    pub text: Vec<u8>,
    /// Are the errors before it shown, too?
    pub is_last: bool,
}

impl Fatal {
    fn only(text: impl Into<Vec<u8>>) -> Fatal {
        Fatal { text: text.into(), is_last: false }
    }
}

type Result<T> = std::result::Result<T, Fatal>;

/// What the tokenizer has to know about names.
pub trait Names {
    /// The prototype of a subroutine if it exists.
    fn sub(&self, name: &[u8]) -> Option<Option<Vec<u8>>>;
    /// Is there a variable of the package with this name, so that "strict" allows it?
    fn is_declared(&self, sigil: u8, name: &[u8]) -> bool;
}

/// Lexical variables, and what a block restores at its end.
pub struct Scope {
    names: usize,
    strict: bool,
    /// Variables of the statement around the block, which can't be used yet.
    pending: Vec<Vec<u8>>,
}

pub struct Tokens<'a> {
    /// The source, and what Perl adds to it.
    src: Vec<u8>,
    /// Length of the source itself.
    len: usize,
    file: &'a str,
    /// Is the source read line by line?
    by_line: bool,
    names: &'a dyn Names,
    /// Position after the last token.
    at: usize,
    /// Start of the last token, and of the one before.
    old: usize,
    older: usize,
    line_start: usize,
    /// The furthest position that has been read, for the number of the line.
    seen: usize,
    /// Lines that Perl hasn't counted, because it has left a string with variables after an error in it.
    lost_lines: u32,
    /// Start of the last function with a list or with one argument.
    last_list: Option<usize>,
    last_unary: Option<usize>,
    last_function: Vec<u8>,
    pub expect: Expect,
    brackets: Vec<Expect>,
    /// Tokens that have been read already. The last one comes first.
    forced: Vec<(&'static str, Option<(u8, Vec<u8>)>)>,
    /// `my`, `our` or `state` before the variable
    pub in_my: Option<&'static str>,
    /// Lines and delimiters of the last quoted text.
    quoted: (u32, u32, u8, u8),
    /// Here-documents: the end of their first line, and their own end.
    heredocs: Vec<(usize, usize)>,
    pub messages: Vec<Message>,
    pub errors: usize,
    /// Is "strict vars" in effect, and are variables checked at all?
    pub strict: bool,
    variables: Vec<Vec<u8>>,
    pending: Vec<Vec<u8>>,
    /// The last token was `%`, `*` or `&` as an operator.
    was_sigil: bool,
    /// Start of the last `use`.
    pub use_at: usize,
    /// Name of the last subroutine.
    pub sub_name: Vec<u8>,
}

impl<'a> Tokens<'a> {
    pub fn new(src: &[u8], file: &'a str, by_line: bool, names: &'a dyn Names) -> Tokens<'a> {
        let mut text = src.to_vec();
        text.extend_from_slice(if by_line { b";" } else { b"\n;" });
        Tokens {
            len: src.len(),
            src: text,
            file,
            by_line,
            names,
            at: 0,
            old: 0,
            older: 0,
            line_start: 0,
            seen: 0,
            lost_lines: 0,
            last_list: None,
            last_unary: None,
            last_function: Vec::new(),
            expect: Expect::Statement,
            brackets: Vec::new(),
            forced: Vec::new(),
            in_my: None,
            quoted: (0, 0, 0, 0),
            heredocs: Vec::new(),
            messages: Vec::new(),
            errors: 0,
            strict: false,
            variables: Vec::new(),
            pending: Vec::new(),
            was_sigil: false,
            use_at: 0,
            sub_name: Vec::new(),
        }
    }

    fn peek(&self, i: usize) -> u8 {
        self.src.get(i).copied().unwrap_or(0)
    }

    /// The source from the start of the last `use` to the current position.
    pub fn use_text(&self) -> &[u8] {
        self.src.get(self.use_at..self.at).unwrap_or_default()
    }

    /// The current line. (The end of a file is in its last line.)
    fn line(&self) -> u32 {
        let end = self.seen.max(self.at).min(self.len);
        let mut lines = self.src[..end].iter().filter(|c| **c == b'\n').count() as u32 + 1;
        if self.by_line && end == self.len && self.src[..end].last() == Some(&b'\n') {
            lines -= 1;
        }
        lines.saturating_sub(self.lost_lines).max(1)
    }

    /// The start of a string has been ignored after an error: Perl goes on after its end, but in the line
    /// of the start.
    pub fn leave_string(&mut self) {
        while let Some((token, _)) = self.forced.pop() {
            if token == "SUBLEXEND" {
                break;
            }
        }
        self.lost_lines += self.quoted.1.saturating_sub(self.quoted.0);
        self.expect = Expect::Term;
    }

    // ---- variables -----------------------------------------------------------------

    pub fn start_scope(&mut self) -> Scope {
        Scope { names: self.variables.len(), strict: self.strict, pending: std::mem::take(&mut self.pending) }
    }

    pub fn end_scope(&mut self, scope: Scope) {
        self.variables.truncate(scope.names);
        self.leave_scope(scope);
    }

    /// A block is left after an error. (Its variables are still known.)
    pub fn leave_scope(&mut self, scope: Scope) {
        self.strict = scope.strict;
        self.pending = scope.pending;
    }

    /// Variables can be used after the statement that declares them.
    pub fn introduce(&mut self) {
        self.variables.append(&mut self.pending);
    }

    /// A variable that is known from the start.
    pub fn declare(&mut self, name: Vec<u8>) {
        self.variables.push(name);
    }

    /// The name of a variable has been read.
    fn variable(&mut self, sigil: u8, name: &[u8]) -> Result<()> {
        let shown = |sigil: u8, name: &[u8]| String::from_utf8_lossy(&[&[sigil], name].concat()).into_owned();
        let has_package = name.contains(&b':');
        if let Some(my) = self.in_my {
            if has_package && my == "our" {
                self.error(&format!("No package name allowed for variable {} in \"our\"", shown(sigil, name)), None)?;
            } else if has_package {
                self.error(&format!("\"{my}\" variable {} can't be in a package", shown(sigil, name)), None)?;
            }
            let is_name = name.first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_' && name.len() > 1);
            if !is_name && my != "our" {
                self.error(&format!("Can't use global {} in \"{my}\"", shown(sigil, name)), None)?;
            }
            self.pending.push([&[sigil], name].concat());
            return Ok(());
        }
        let is_special = !name.first().is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_') || name == b"_";
        let is_word = matches!(name, b"ENV" | b"ARGV" | b"INC" | b"STDIN" | b"STDOUT" | b"STDERR" | b"ARGVOUT");
        if !self.strict || has_package || is_special || is_word || sigil == b'$' && matches!(name, b"a" | b"b") {
            return Ok(());
        }
        let full = [&[sigil], name].concat();
        if !self.variables.contains(&full) && !self.names.is_declared(sigil, name) {
            let text = shown(sigil, name);
            let text = format!(
                "Global symbol \"{text}\" requires explicit package name (did you forget to declare \"my {text}\"?) \
                 at {} line {}.\n",
                self.file,
                self.line()
            );
            self.errors += 1;
            self.messages.push(Message::Error(text.into_bytes()));
        }
        Ok(())
    }

    // ---- messages ------------------------------------------------------------------

    /// An error at the current position. `token` is the one that the parser can't use, or `None` if it
    /// hasn't been read completely.
    pub fn error(&mut self, text: &str, token: Option<&str>) -> Result<()> {
        let text = self.with_place(text, token);
        self.errors += 1;
        self.messages.push(Message::Error(text));
        self.in_my = None;
        if self.errors < 10 {
            return Ok(());
        }
        Err(Fatal { text: format!("{} has too many errors.\n", self.file).into_bytes(), is_last: true })
    }

    pub fn fatal(&self, text: &str) -> Fatal {
        Fatal::only(format!("{text} at {} line {}.\n", self.file, self.line()))
    }

    fn with_place(&mut self, text: &str, token: Option<&str>) -> Vec<u8> {
        let line = self.line();
        let mut text = format!("{text} at {} line {line}, ", self.file).into_bytes();
        // (all of a string has been read from the start)
        let is_read = !self.by_line || self.seen.max(self.at) >= self.len;
        let is_end = token == Some("end") || token == Some(";") && is_read;
        let near = |from: usize, end: usize| end > from && end - from < 200;
        let skip = |mut i: usize| {
            while is_space(self.peek(i)) {
                i += 1;
            }
            i
        };
        let from = if is_end {
            None
        } else if near(self.older, self.at) && self.older != self.old && self.old != self.at {
            self.older = skip(self.older);
            Some(self.older)
        } else if near(self.old, self.at) {
            self.old = skip(self.old);
            Some(self.old)
        } else {
            None
        };
        match from {
            Some(from) => {
                text.extend_from_slice(b"near \"");
                text.extend_from_slice(self.src.get(from..self.at).unwrap_or_default());
                text.extend_from_slice(b"\"\n");
            }
            None if is_end => text.extend_from_slice(b"at EOF\n"),
            None if token.is_some() => text.extend_from_slice(b"next token ???\n"),
            None => text.extend_from_slice(b"at end of line\n"),
        }
        let (first, last, open, close) = self.quoted;
        if first < last && line.wrapping_sub(last) <= 1 {
            let (open, close) = (char::from(open), char::from(close));
            let hint = format!("  (Might be a runaway multi-line {open}{close} string starting on line {first})\n");
            text.extend(hint.bytes());
            self.quoted = (0, 0, 0, 0);
        }
        text
    }

    /// An operand where an operator is expected: Perl guesses what is missing.
    fn misplaced(&mut self, what: &str, end: usize) {
        let start = self.at;
        let is_first = self.old == self.line_start;
        self.at = end;
        let text = self.with_place(&format!("{what} found where operator expected"), None);
        self.messages.push(Message::Warning(text));
        self.in_my = None;
        let mut hint = Vec::new();
        if is_first {
            hint.extend_from_slice(b"\t(Missing semicolon on previous line?)\n");
        } else {
            let mut from = self.older;
            while from < self.at && is_space(self.peek(from)) {
                from += 1;
            }
            if is_word_start(self.peek(from)) {
                let word = name_end(&self.src, from, true);
                if word < self.at && is_space(self.peek(word)) {
                    hint = [b"\t(Do you need to predeclare ", &self.src[self.older..word], b"?)\n"].concat();
                }
            } else {
                hint = [b"\t(Missing operator before ", self.src.get(start..end).unwrap_or_default(), b"?)\n"].concat();
            }
        }
        if !hint.is_empty() {
            self.messages.push(Message::Warning(hint));
        }
        self.at = start;
    }

    // ---- reading -------------------------------------------------------------------

    /// The position after a line feed, or after the here-documents that follow it.
    fn after_line(&self, eol: usize) -> usize {
        self.heredocs.iter().find(|h| h.0 == eol).map_or(eol + 1, |h| h.1)
    }

    /// Skip space and comments after a token.
    fn space(&mut self, mut i: usize) -> usize {
        loop {
            match self.peek(i) {
                b'\n' => {
                    i = self.after_line(i);
                    self.line_start = i;
                }
                b'#' => {
                    while i < self.src.len() && self.peek(i) != b'\n' {
                        i += 1;
                    }
                }
                c if is_space(c) && i < self.src.len() => i += 1,
                _ => break,
            }
        }
        self.seen = self.seen.max(i);
        i
    }

    /// The previous lines of a file aren't known any more.
    fn new_line(&mut self, i: usize) {
        if self.by_line {
            (self.old, self.older, self.line_start) = (i, i, i);
            (self.last_list, self.last_unary) = (None, None);
        }
    }

    /// The end of quoted text that starts at `i`, or `None`.
    fn string(&mut self, i: usize) -> Option<usize> {
        let i = self.space(i);
        let open = self.peek(i);
        let close = match open {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            c => c,
        };
        let line_at = |t: &Self, i: usize| t.src[..i.min(t.len)].iter().filter(|c| **c == b'\n').count() as u32 + 1;
        let first = line_at(self, i);
        let (mut depth, mut at) = (1, i + 1);
        while at < self.len {
            match self.peek(at) {
                b'\\' if self.peek(at + 1) != b'\n' => at += 1,
                b'\n' => {
                    let next = self.after_line(at);
                    self.new_line(next);
                    at = next - 1;
                }
                c if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        self.quoted = (first, line_at(self, at), open, close);
                        self.seen = self.seen.max(at + 1);
                        return Some(at + 1);
                    }
                }
                c if c == open => depth += 1,
                _ => {}
            }
            at += 1;
        }
        self.quoted = (first, first, open, close);
        None
    }

    /// Same if the end has to exist.
    fn whole_string(&mut self, i: usize) -> Result<usize> {
        if let Some(end) = self.string(i) {
            return Ok(end);
        }
        let quote = char::from(self.quoted.3);
        let mark = if quote == '"' { '\'' } else { '"' };
        let text = format!(
            "Can't find string terminator {mark}{quote}{mark} anywhere before EOF at {} line {}.\n",
            self.file, self.quoted.0
        );
        Err(Fatal::only(text))
    }

    /// The end of the word or name at a position.
    fn word_end(&self, i: usize, package: bool) -> usize {
        name_end(&self.src, i, package)
    }

    /// Is the word that ends here followed by `=>`?
    fn is_key(&self, mut end: usize) -> bool {
        while is_space(self.peek(end)) && !(self.by_line && self.peek(end) == b'\n') {
            end += 1;
        }
        self.src[end.min(self.src.len())..].starts_with(b"=>")
    }

    fn force(&mut self, token: &'static str) {
        self.forced.push((token, None));
    }

    /// Read a name after a keyword. It is a token of its own.
    fn force_word(&mut self, from: usize, token: &'static str, no_keyword: bool, package: bool) -> usize {
        let from = self.space(from);
        if !is_word_start(self.peek(from)) && !(package && self.src[from..].starts_with(b"::")) {
            return from;
        }
        let mut end = self.word_end(from, package);
        if no_keyword && is_keyword(&self.src[from..end]) {
            return from;
        }
        if token == "METHOD" {
            end = self.space(end);
            self.expect = if self.peek(end) == b'(' { Expect::Term } else { Expect::Operator };
        }
        self.force(token);
        end
    }

    /// Read a version number. There is a token for it in any case.
    fn force_version(&mut self, from: usize) -> usize {
        let from = self.space(from);
        let mut end = from + usize::from(self.peek(from) == b'v');
        if self.peek(end).is_ascii_digit() {
            while self.peek(end).is_ascii_digit() || matches!(self.peek(end), b'_' | b'.') {
                end += 1;
            }
            let next = self.peek(end);
            if next == b';' || is_space(next) || matches!(next, b'{' | b'}') || next == 0 {
                self.force("BAREWORD");
                return end;
            }
        }
        self.force("BAREWORD");
        from
    }

    /// The name of a variable after its sigil. Without a name, a block or another variable follows.
    fn identifier(&mut self, sigil_at: usize) -> (usize, Option<Vec<u8>>) {
        let mut i = sigil_at + 1;
        if is_space(self.peek(i)) {
            i = self.space(i);
        }
        let c = self.peek(i);
        if c.is_ascii_digit() {
            let mut end = i;
            while self.peek(end).is_ascii_digit() {
                end += 1;
            }
            return (end, Some(self.src[i..end].to_vec()));
        }
        if is_word_start(c) || self.src[i.min(self.src.len())..].starts_with(b"::") && is_word_start(self.peek(i + 2)) {
            let end = self.word_end(i, true);
            return (end, Some(normal_name(&self.src[i..end]).to_vec()));
        }
        let next = self.peek(i + 1);
        if c == b'$' && (is_word_start(next) || next.is_ascii_digit() || matches!(next, b'$' | b'{' | b':')) {
            return (i, None);
        }
        let bracket = (c == b'{').then_some(i);
        if bracket.is_some() {
            i += 1;
            if is_space(self.peek(i)) {
                i = self.space(i);
            }
        }
        let start = i;
        let c = self.peek(i);
        let mut is_name = false;
        if c == b'^' && (self.peek(i + 1).is_ascii_uppercase() || b"[]\\^_?".contains(&self.peek(i + 1))) {
            i += 2;
            while bracket.is_some() && is_word(self.peek(i)) {
                i += 1;
            }
        } else if bracket.is_some() && is_word_start(c) {
            i = self.word_end(i, true);
            is_name = true;
        } else if bracket.is_some() && c.is_ascii_digit() {
            while self.peek(i).is_ascii_digit() {
                i += 1;
            }
        } else if c.is_ascii_graphic() {
            i += 1;
        }
        let name = self.src.get(start..i).unwrap_or_default().to_vec();
        let Some(bracket) = bracket else {
            return (i, Some(name).filter(|n| !n.is_empty()));
        };
        let seen = self.seen;
        let after = self.space(i);
        if self.peek(after) == b'}' && !name.is_empty() {
            return (after + 1, Some(name));
        }
        self.seen = seen;
        if is_name && (self.peek(after) == b'[' || self.peek(after) == b'{' && name != b"sub") {
            // ${name[0]}
            self.fake_bracket();
            return (after, Some(name));
        }
        (bracket, None)
    }

    /// `${name[0]}`: there are no tokens for the outer brackets.
    fn fake_bracket(&mut self) {
        self.brackets.push(Expect::PostDeref);
    }

    // ---- tokens --------------------------------------------------------------------

    fn token(&mut self, name: &'static str, end: usize) -> Result<&'static str> {
        self.at = end;
        self.seen = self.seen.max(end);
        Ok(name)
    }

    fn token_before(&mut self, name: &'static str, end: usize, expect: Expect) -> Result<&'static str> {
        self.expect = expect;
        self.token(name, end)
    }

    fn operator(&mut self, name: &'static str, end: usize) -> Result<&'static str> {
        // (an assignment operator like += or ||=)
        let is_assignment = matches!(
            name,
            "MULOP" | "ADDOP" | "POWOP" | "SHIFTOP" | "BITANDOP" | "BITOROP" | "ANDAND" | "OROR" | "DORDOR"
        );
        if is_assignment && self.peek(end) == b'=' && !matches!(self.peek(end + 1), b'=' | b'~') {
            return self.token_before("ASSIGNOP", end + 1, Expect::Term);
        }
        self.token_before(name, end, Expect::Term)
    }

    fn term(&mut self, name: &'static str, end: usize) -> Result<&'static str> {
        self.token_before(name, end, Expect::Operator)
    }

    /// The next token.
    pub fn next(&mut self) -> Result<&'static str> {
        if let Some((token, name)) = self.forced.pop() {
            if let Some((sigil, name)) = name {
                self.variable(sigil, &name)?;
            }
            return Ok(token);
        }
        let mut i = self.at;
        (self.older, self.old) = (self.old, i);
        loop {
            let c = self.peek(i);
            if i >= self.src.len() {
                self.at = i;
                if !self.brackets.is_empty() {
                    self.old = i;
                    self.older = i;
                    self.error("Missing right curly or square bracket", None)?;
                    self.brackets.clear();
                }
                return Ok("end");
            }
            match c {
                b'\n' => {
                    i = self.after_line(i);
                    self.new_line(i);
                    self.seen = self.seen.max(i);
                }
                b'#' => {
                    while i < self.src.len() && self.peek(i) != b'\n' {
                        i += 1;
                    }
                }
                _ if is_space(c) => i += 1,
                b'=' if self.expect == Expect::Statement
                    && self.peek(i + 1).is_ascii_alphabetic()
                    && (i == 0 || self.peek(i - 1) == b'\n') =>
                {
                    i = self.after_pod(i);
                    self.new_line(i);
                    self.seen = self.seen.max(i);
                }
                _ => break,
            }
        }
        if i >= self.len {
            // (the end of the file)
            self.seen = self.len;
            if self.by_line {
                self.new_line(self.len);
            }
        }
        let c = self.peek(i);
        let next = self.peek(i + 1);
        let is_operator = self.expect == Expect::Operator;
        let is_sigil = is_operator && matches!(c, b'%' | b'*' | b'&') && next != c;
        let was_sigil = std::mem::replace(&mut self.was_sigil, is_sigil);
        if was_sigil && i > 0 && i == self.old && (is_word_start(c) || c == b':' && next == b':') {
            self.sigil_before_word(i);
        }
        let is_deref = self.expect == Expect::PostDeref;
        match c {
            b'$' | b'@' | b'%' | b'&' | b'*' if is_deref => {
                if c == b'$' && next == b'#' {
                    return self.deref("DOLSHARP", i + 2);
                }
                self.deref(sigil_token(c), i + 1)
            }
            _ if is_word_start(c) => self.word(i),
            b':' if next == b':' => self.bareword(i, i),
            b'-' => self.minus(i),
            b'+' if next == b'+' => {
                if is_operator { self.term("POSTINC", i + 2) } else { self.operator("PREINC", i + 2) }
            }
            b'+' => self.operator(if is_operator { "ADDOP" } else { "+" }, i + 1),
            b'*' if !is_operator => {
                let (end, name) = self.identifier(i);
                self.sigil('*', end, name)
            }
            b'*' if next == b'*' => self.operator("POWOP", i + 2),
            b'*' => self.operator("MULOP", i + 1),
            b'%' if is_operator => self.operator("MULOP", i + 1),
            b'%' => {
                let (end, name) = self.identifier(i);
                self.sigil('%', end, name)
            }
            b'&' if next == b'&' => self.operator("ANDAND", i + 2),
            b'&' if is_operator => self.operator("BITANDOP", i + 1),
            b'&' => {
                let (end, name) = self.identifier(i);
                self.sigil('&', end, name)
            }
            b'|' if next == b'|' => self.operator("OROR", i + 2),
            b'|' | b'^' => self.operator("BITOROP", i + 1),
            b'[' => {
                self.brackets.push(Expect::Operator);
                self.operator("[", i + 1)
            }
            b']' => {
                if self.brackets.pop().is_none() {
                    self.error("Unmatched right square bracket", None)?;
                }
                self.term("]", i + 1)
            }
            b'~' if next == b'~' && (is_operator || self.expect == Expect::TermOrDor) => self.operator("NCEQOP", i + 2),
            b'~' => self.operator("~", i + 1),
            b',' => self.operator(",", i + 1),
            b':' => self.colon(i),
            b'(' => {
                let last = Some(self.older);
                if self.last_list == last || self.last_unary == last {
                    // (print(STDOUT 123) is allowed)
                    self.old = self.older;
                } else {
                    self.expect = Expect::Term;
                }
                let end = self.space(i + 1);
                self.token("(", end)
            }
            b';' => self.token_before(";", i + 1, Expect::Statement),
            b')' => {
                let end = self.space(i + 1);
                let expect = if self.peek(end) == b'{' { Expect::Block } else { Expect::Operator };
                self.token_before(")", end, expect)
            }
            b'{' => self.open_brace(i + 1),
            b'}' => self.close_brace(i + 1),
            b'=' => match next {
                b'=' => self.operator("CHEQOP", i + 2),
                b'>' => self.operator(",", i + 2),
                b'~' => self.operator("MATCHOP", i + 2),
                _ => self.operator("ASSIGNOP", i + 1),
            },
            b'!' => match next {
                b'=' => self.operator("CHEQOP", i + 2),
                b'~' => self.operator("MATCHOP", i + 2),
                _ => self.operator("!", i + 1),
            },
            b'<' if !is_operator => self.angle(i),
            b'<' if next == b'<' => {
                let end = i + 2;
                if self.peek(end) == b'=' { self.operator("ASSIGNOP", end + 1) } else { self.operator("SHIFTOP", end) }
            }
            b'<' if next == b'=' && self.peek(i + 2) == b'>' => self.operator("NCEQOP", i + 3),
            b'>' if next == b'>' => {
                let end = i + 2;
                if self.peek(end) == b'=' { self.operator("ASSIGNOP", end + 1) } else { self.operator("SHIFTOP", end) }
            }
            b'<' | b'>' => self.operator("CHRELOP", i + if next == b'=' { 2 } else { 1 }),
            b'$' => self.dollar(i),
            b'@' => {
                let (end, name) = self.identifier(i);
                if is_operator {
                    self.misplaced("Array", end);
                }
                let Some(name) = name else { return self.token_before("@", end, Expect::Ref) };
                let end = self.space(end);
                let is_whole = self.expect == Expect::Ref && self.last_list != Some(self.older);
                let sigil = if self.peek(end) == b'{' && !is_whole { b'%' } else { b'@' };
                self.forced.push(("PRIVATEREF", Some((sigil, name))));
                self.term("@", end)
            }
            b'/' if next == b'/' && (is_operator || self.expect == Expect::TermOrDor) => self.operator("DORDOR", i + 2),
            b'/' if is_operator => self.operator("MULOP", i + 1),
            b'/' => self.pattern(i, "Search pattern not terminated"),
            b'?' => self.operator("?", i + 1),
            b'.' if self.expect == Expect::Statement && next == b'.' && self.peek(i + 2) == b'.' => {
                self.operator("YADAYADA", i + 3)
            }
            b'.' if is_operator || !next.is_ascii_digit() => {
                if next == b'.' {
                    return self.operator("DOTDOT", i + if self.peek(i + 2) == b'.' { 3 } else { 2 });
                }
                self.operator("ADDOP", i + 1)
            }
            b'0'..=b'9' | b'.' => {
                let end = self.number(i);
                if is_operator {
                    self.misplaced("Number", end);
                }
                self.term("THING", end)
            }
            b'\'' | b'"' | b'`' => {
                let end = match self.string(i) {
                    Some(end) => end,
                    None => {
                        if is_operator && c != b'\'' {
                            self.misplaced(if c == b'`' { "Backticks" } else { "String" }, self.at);
                        }
                        self.whole_string(i)?
                    }
                };
                if is_operator {
                    // (the line is the first one, except for constant strings)
                    let lines = if c == b'\'' { 0 } else { self.quoted.1 - self.quoted.0 };
                    self.lost_lines += lines;
                    self.misplaced(if c == b'`' { "Backticks" } else { "String" }, end);
                    self.lost_lines -= lines;
                }
                if c == b'\'' { self.term("THING", end) } else { self.interpolated(i + 1, end - 1, end) }
            }
            b'\\' => {
                if is_operator {
                    self.misplaced("Backslash", i + 1);
                }
                self.operator("REFGEN", i + 1)
            }
            _ => Err(self.unknown_character(i)),
        }
    }

    /// A word directly after an operator like `%`: this may have been meant as a variable.
    fn sigil_before_word(&mut self, i: usize) {
        let end = self.word_end(i, true);
        let word = &self.src[i..end];
        if is_keyword(word) || self.names.sub(word).is_some() {
            return;
        }
        let (c, word) = (char::from(self.peek(i - 1)), String::from_utf8_lossy(word).into_owned());
        let place = format!("at {} line {}.\n", self.file, self.line());
        let first = format!("Operator or semicolon missing before {c}{word} {place}");
        let second = format!("Ambiguous use of {c} resolved as operator {c} {place}");
        self.messages.extend([first, second].map(|t| Message::Warning(t.into_bytes())));
    }

    fn unknown_character(&self, i: usize) -> Fatal {
        let before = &self.src[..i];
        let start = before.iter().rposition(|&c| c == b'\n').map_or(0, |n| n + 1);
        let shown = &before[start.max(i.saturating_sub(10))..];
        let first = format!("Unrecognized character \\x{:02X}; marked by <-- HERE after ", self.peek(i));
        let last = format!("<-- HERE near column {} at {} line {}.\n", i - start + 1, self.file, self.line());
        Fatal::only([first.as_bytes(), shown, last.as_bytes()].concat())
    }

    fn after_pod(&self, mut i: usize) -> usize {
        loop {
            let end = self.src[i..].iter().position(|c| *c == b'\n').map_or(self.len, |n| i + n + 1).min(self.len);
            let is_cut = self.src[i..].starts_with(b"=cut") && !is_word_start(self.peek(i + 4));
            if is_cut || end >= self.len {
                return end;
            }
            i = end;
        }
    }

    fn number(&self, start: usize) -> usize {
        let mut i = start;
        if self.peek(i) == b'0' && matches!(self.peek(i + 1), b'x' | b'X' | b'b' | b'B') {
            i += 2;
            while self.peek(i).is_ascii_hexdigit() || self.peek(i) == b'_' {
                i += 1;
            }
            return i;
        }
        let digits = |mut i: usize| {
            while self.peek(i).is_ascii_digit() || self.peek(i) == b'_' {
                i += 1;
            }
            i
        };
        i = digits(i);
        if self.peek(i) == b'.' && self.peek(i + 1) != b'.' {
            i = digits(i + 1);
        }
        if matches!(self.peek(i), b'e' | b'E') {
            let sign = usize::from(matches!(self.peek(i + 1), b'+' | b'-'));
            if self.peek(i + 1 + sign).is_ascii_digit() {
                i = digits(i + 1 + sign);
            }
        }
        i
    }

    /// `@*` and the like after an arrow
    fn deref(&mut self, name: &'static str, end: usize) -> Result<&'static str> {
        self.expect = Expect::Operator;
        if self.peek(end) == b'*' {
            self.force("*");
            return self.token(name, end + 1);
        }
        self.token(name, end)
    }

    fn sigil(&mut self, sigil: char, end: usize, name: Option<Vec<u8>>) -> Result<&'static str> {
        let token = sigil_token(sigil as u8);
        let Some(name) = name else { return self.token_before(token, end, Expect::Ref) };
        let is_variable = sigil == '%';
        self.forced.push(("PRIVATEREF", is_variable.then_some((b'%', name))));
        self.term(token, end)
    }

    fn dollar(&mut self, i: usize) -> Result<&'static str> {
        let is_operator = self.expect == Expect::Operator;
        let after = self.peek(i + 2);
        if self.peek(i + 1) == b'#' && (is_word_start(after) || matches!(after, b'{' | b'$')) {
            let (end, name) = self.identifier(i + 1);
            if is_operator {
                self.misplaced("Array length", end);
            }
            let Some(name) = name else { return self.token_before("DOLSHARP", end, Expect::Ref) };
            self.forced.push(("PRIVATEREF", Some((b'@', name))));
            return self.token_before("DOLSHARP", end, Expect::Operator);
        }
        let (end, name) = self.identifier(i);
        if is_operator {
            // (with space after the sign, only the name counts as the start)
            if is_space(self.peek(i + 1)) && name.is_some() {
                self.at = end - 1;
            }
            self.misplaced("Scalar", end);
        }
        let Some(name) = name else {
            if end >= self.len {
                self.error("Final $ should be \\$ or $name", None)?;
            }
            return self.token_before("$", end, Expect::Ref);
        };
        let has_space = is_space(self.peek(end));
        let end = self.space(end);
        // (in $$x[0] the subscript belongs to $$x)
        let is_whole = self.expect == Expect::Ref && self.last_list != Some(self.older);
        let sigil = match self.peek(end) {
            b'[' if !is_whole => b'@',
            b'{' if !is_whole => b'%',
            _ => b'$',
        };
        self.expect = Expect::Operator;
        if has_space && self.last_list == Some(self.older) && self.starts_operand(end) {
            self.expect = Expect::Term;
        }
        self.forced.push(("PRIVATEREF", Some((sigil, name))));
        self.token("$", end)
    }

    /// Is this the start of an operand after a file handle (`print $fh "text"`)?
    fn starts_operand(&self, i: usize) -> bool {
        let next = self.peek(i + 1);
        match self.peek(i) {
            b'$' | b'@' | b'"' | b'\'' | b'`' | b'0'..=b'9' => true,
            b'&' | b'*' | b'<' | b'%' if is_word_start(next) => true,
            c if is_word_start(c) => !is_operator_word(&self.src[i..self.word_end(i, false)]),
            b'.' => next.is_ascii_digit(),
            b'?' | b'-' | b'+' => !is_space(next) && next != b'=',
            b'/' => !is_space(next) && next != b'=' && next != b'/',
            b'<' => next == b'<' && !is_space(self.peek(i + 2)) && self.peek(i + 2) != b'=',
            _ => false,
        }
    }

    fn minus(&mut self, i: usize) -> Result<&'static str> {
        let next = self.peek(i + 1);
        if next.is_ascii_alphabetic() && !is_word(self.peek(i + 2)) {
            let mut end = i + 2;
            while matches!(self.peek(end), b' ' | b'\t') {
                end += 1;
            }
            if self.src[end..].starts_with(b"=>") {
                self.force("BAREWORD");
                return self.operator("-", i + 2);
            }
            if b"rwxoRWXOezsfdlpSugkbctTBAMC".contains(&next) {
                (self.last_unary, self.last_function) = (Some(self.old), b"-X".to_vec());
                return self.token_before("UNIOP", end, Expect::TermOrDor);
            }
        }
        let is_operator = self.expect == Expect::Operator;
        if next == b'-' {
            return if is_operator { self.term("POSTDEC", i + 2) } else { self.operator("PREDEC", i + 2) };
        }
        if next == b'>' {
            let end = self.space(i + 2);
            let (c, after) = (self.peek(end), self.peek(end + 1));
            let is_deref = matches!(c, b'$' | b'&') && after == b'*'
                || c == b'$' && after == b'#' && self.peek(end + 2) == b'*'
                || matches!(c, b'@' | b'%') && matches!(after, b'*' | b'[' | b'{')
                || c == b'*' && matches!(after, b'*' | b'{');
            if is_deref || c == 0 {
                return self.token_before("ARROW", end, Expect::PostDeref);
            }
            if is_word_start(c) {
                let end = self.force_word(end, "METHOD", false, true);
                return self.token("ARROW", end);
            }
            return if c == b'$' { self.operator("ARROW", end) } else { self.term("ARROW", end) };
        }
        self.operator(if is_operator { "ADDOP" } else { "-" }, i + 1)
    }

    fn colon(&mut self, i: usize) -> Result<&'static str> {
        let expect = match self.expect {
            Expect::Operator if self.in_my.is_some() => Expect::Operator,
            Expect::AttrBlock => Expect::Block,
            Expect::AttrTerm => Expect::TermBlock,
            _ => return self.operator(":", i + 1),
        };
        // attributes
        let mut end = self.space(i + 1);
        while is_word_start(self.peek(end)) {
            end = self.word_end(end, false);
            if self.peek(end) == b'(' {
                end = self.string(end).ok_or_else(|| self.fatal("Unterminated attribute parameter in attribute list"))?;
            }
            end = self.space(end);
            if self.peek(end) == b':' && self.peek(end + 1) != b':' {
                end = self.space(end + 1);
            }
        }
        self.force("THING");
        self.token_before("COLONATTR", end, expect)
    }

    fn open_brace(&mut self, i: usize) -> Result<&'static str> {
        let mut end = i;
        match self.expect {
            Expect::Term | Expect::TermOrDor => {
                self.brackets.push(Expect::Operator);
                return self.operator("HASHBRACK", end);
            }
            Expect::Operator => {
                while matches!(self.peek(end), b' ' | b'\t') {
                    end += 1;
                }
                let minus = usize::from(self.peek(end) == b'-');
                let word = end + minus;
                if is_word_start(self.peek(word)) {
                    let word_end = self.word_end(word, false);
                    let mut close = word_end;
                    while matches!(self.peek(close), b' ' | b'\t') {
                        close += 1;
                    }
                    if self.peek(close) == b'}' {
                        self.force("BAREWORD");
                        if minus == 1 {
                            self.force("-");
                        }
                        end = word_end;
                    }
                }
                self.brackets.push(Expect::Operator);
            }
            Expect::AttrTerm | Expect::TermBlock => self.brackets.push(Expect::Operator),
            Expect::AttrBlock | Expect::Block => self.brackets.push(Expect::Statement),
            Expect::BlockAndTerm => self.brackets.push(Expect::Term),
            Expect::Statement | Expect::Ref | Expect::PostDeref => {
                let is_ref = self.expect == Expect::Ref;
                let after_list = self.last_list == Some(self.older);
                self.brackets.push(if after_list { Expect::Term } else { Expect::Operator });
                end = self.space(end);
                if self.peek(end) == b'}' {
                    return self.operator("HASHBRACK", end);
                }
                if is_ref && !after_list {
                    // ${...}: a second bracket starts a hash
                    if self.peek(end) == b'{' {
                        self.expect = Expect::Term;
                        return self.token("{", end);
                    }
                } else if self.starts_hash(end) {
                    return self.operator("HASHBRACK", end);
                } else if !is_ref {
                    self.brackets.pop();
                    self.brackets.push(Expect::Statement);
                }
            }
        }
        self.token_before("{", end, Expect::Statement)
    }

    /// Does the first thing after a bracket look like the key of a hash?
    fn starts_hash(&self, start: usize) -> bool {
        let first = self.peek(start);
        let mut i = start;
        if matches!(first, b'\'' | b'"' | b'`') {
            i += 1;
            while i < self.len && self.peek(i) != first {
                i += if self.peek(i) == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else if is_word(first) {
            i = self.word_end(start, false).max(start + 1);
            while is_word(self.peek(i)) {
                i += 1;
            }
        }
        while is_space(self.peek(i)) {
            i += 1;
        }
        let is_arrow = self.peek(i) == b'=' && self.peek(i + 1) == b'>';
        is_arrow || self.peek(i) == b',' && (first == b'q' || !first.is_ascii_lowercase())
    }

    fn close_brace(&mut self, end: usize) -> Result<&'static str> {
        match self.brackets.pop() {
            Some(Expect::PostDeref) => {
                // the end of ${name[0]}
                self.expect = Expect::Operator;
                self.at = end;
                return self.next();
            }
            Some(expect) => self.expect = expect,
            None => self.error("Unmatched right curly bracket", None)?,
        }
        self.force("}");
        self.token(";", end)
    }
}

fn sigil_token(c: u8) -> &'static str {
    match c {
        b'$' => "$",
        b'@' => "@",
        b'%' => "%",
        b'&' => "&",
        _ => "*",
    }
}
