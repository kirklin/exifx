// SPDX-License-Identifier: GPL-3.0-or-later
//! The lowest level of the parser: white space, names, quotes, numbers and messages.

use super::{Note, ParseError, Parser, Result};
use crate::perl::ast::Func;
use crate::perl::symtab::{Package, Sigil};
use crate::perl::features::Feature;
use crate::perl::utf8::{is_valid, MAX_CHAR};
use crate::perl::warnings::{Line, HINT_BYTES, HINT_UTF8};
use crate::perl::{num, PStr, Sv};

/// Kinds of numbers with digits of 1, 3 and 4 bits.
const KINDS: [&str; 3] = ["binary", "octal", "hexadecimal"];
/// Warning about an underscore that isn't between two digits.
const MISPLACED: &str = "Misplaced _ in number";

pub(super) fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

pub(super) fn is_word_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

pub(super) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// End of the name that starts at `i`. Package separators are part of the name if `package` is
/// set, including the old one ("Foo'bar").
pub(super) fn name_end(s: &[u8], mut i: usize, package: bool) -> usize {
    let at = |i: usize| s.get(i).copied().unwrap_or(0);
    let start = i;
    loop {
        while is_word(at(i)) {
            i += 1;
        }
        if !package {
            return i;
        }
        if at(i) == b':' && at(i + 1) == b':' && at(i + 2) != b'$' {
            i += 2;
        } else if at(i) == b'\'' && is_word_start(at(i + 1)) && i > start {
            i += 1;
        } else {
            return i;
        }
    }
}

/// A name with the usual package separator.
pub(super) fn normal_name(s: &[u8]) -> PStr {
    if !s.contains(&b'\'') {
        return s.into();
    }
    let mut v = Vec::with_capacity(s.len() + 2);
    for &c in s {
        if c == b'\'' { v.extend_from_slice(b"::") } else { v.push(c) }
    }
    v.into()
}

/// Text between delimiters.
pub(super) struct Quoted {
    pub text: PStr,
    /// Line on which the text starts.
    pub line: u32,
    /// The opening delimiter.
    pub open: u8,
}

/// What to do with a backslash in front of a delimiter.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Escapes {
    /// Leave it (in patterns).
    Keep,
    /// Remove it.
    Drop,
    /// Remove it, and also one of two backslashes (single quotes).
    Single,
}

/// State of the parser while it is working on another piece of source.
pub(super) struct Outer {
    src: PStr,
    pos: usize,
    line_at: (usize, u32),
    heredocs: Vec<(usize, usize)>,
    tokens: [usize; 2],
    brackets: i32,
    in_string: bool,
}

/// No token has been read.
pub(super) const NO_TOKENS: [usize; 2] = [usize::MAX; 2];

/// Can no token start with this character?
fn is_unknown(c: u8) -> bool {
    matches!(c, 1..=3 | 5..=8 | 14..=25 | 27..=31 | 127..)
}

impl Parser<'_> {
    /// The next character (0 at the end).
    pub(super) fn peek(&self) -> u8 {
        self.src.get(self.pos).copied().unwrap_or(0)
    }

    pub(super) fn peek_at(&self, n: usize) -> u8 {
        self.src.get(self.pos + n).copied().unwrap_or(0)
    }

    pub(super) fn eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    pub(super) fn rest(&self) -> &[u8] {
        self.src.get(self.pos..).unwrap_or(&[])
    }

    /// Line number of the current position.
    pub(super) fn line(&self) -> u32 {
        self.line_of(self.pos)
    }

    pub(super) fn line_of(&self, pos: usize) -> u32 {
        let pos = pos.min(self.src.len());
        let (at, line) = self.line_at.get();
        let count = |a: usize, b: usize| self.src[a..b].iter().filter(|&&c| c == b'\n').count() as u32;
        let line = if pos >= at { line + count(at, pos) } else { line.saturating_sub(count(pos, at)) };
        self.line_at.set((pos, line));
        line
    }

    /// Skip white space, comments, and the bodies of here-documents.
    pub(super) fn skip(&mut self) {
        loop {
            match self.peek() {
                b'\n' => self.newline(),
                c if is_space(c) => self.pos += 1,
                b'#' => {
                    while !self.eof() && self.peek() != b'\n' {
                        self.pos += 1;
                    }
                }
                _ => return,
            }
        }
    }

    fn newline(&mut self) {
        match self.heredocs.iter().find(|h| h.0 == self.pos) {
            Some(h) => self.pos = h.1,
            None => self.pos += 1,
        }
    }

    /// Skip documentation between statements (`=pod` to `=cut`).
    pub(super) fn skip_pod(&mut self) {
        loop {
            self.skip();
            let at_line_start = self.pos == 0 || self.src.get(self.pos - 1) == Some(&b'\n');
            if self.in_string || !(at_line_start && self.peek() == b'=' && self.peek_at(1).is_ascii_alphabetic()) {
                return;
            }
            let rest = self.rest();
            let mut end = rest.len();
            let mut start = 0;
            while let Some(n) = rest[start..].iter().position(|&c| c == b'\n') {
                let line = &rest[start..start + n];
                start += n + 1;
                if line.starts_with(b"=cut") {
                    end = start;
                    break;
                }
            }
            self.pos += end;
        }
    }

    /// Remember where a token starts.
    pub(super) fn mark(&mut self) {
        if self.tokens[1] != self.pos {
            self.tokens = [self.tokens[1], self.pos];
            match self.peek() {
                b'[' | b'{' => self.brackets += 1,
                b']' | b'}' => self.brackets -= 1,
                _ => {}
            }
        }
    }

    // Perl doesn't give a statement the line where it starts, but that of the first token of
    // certain kinds (`CLINE` in toke.c): variables, literals, list operators, names and closing
    // brackets. An opening brace makes it forget the line.

    /// A token that determines the line of the statement.
    pub(super) fn note_line(&mut self) {
        self.note(self.line());
    }

    pub(super) fn note(&mut self, line: u32) {
        self.statement_line = self.statement_line.min(line);
    }

    pub(super) fn forget_line(&mut self) {
        self.statement_line = u32::MAX;
    }

    /// The line of the statement that ends here.
    pub(super) fn take_line(&mut self) -> u32 {
        match std::mem::replace(&mut self.statement_line, u32::MAX) {
            u32::MAX => self.line(),
            n => n,
        }
    }

    /// Consume the given punctuation if it comes next.
    pub(super) fn eat(&mut self, s: &[u8]) -> bool {
        self.skip();
        let found = self.rest().starts_with(s);
        if found {
            self.mark();
            self.pos += s.len();
        }
        found
    }

    /// Consume a character that must come next.
    pub(super) fn expect(&mut self, c: u8) -> Result<()> {
        if self.eat(&[c]) {
            if c == b')' {
                self.operator_at = self.after_space(self.pos);
            }
            return Ok(());
        }
        // (the semicolon that Perl adds to the source is allowed before a brace)
        if c == b'}' && self.eof() {
            return Err(self.missing_brace());
        }
        Err(self.syntax_error())
    }

    /// The word at the current position, without package names. Empty if there is none.
    pub(super) fn word(&self) -> &[u8] {
        if !is_word_start(self.peek()) {
            return &[];
        }
        &self.src[self.pos..name_end(&self.src, self.pos, false)]
    }

    /// Does `=>` follow after the given position?
    pub(super) fn arrow_follows(&self, mut i: usize) -> bool {
        loop {
            match self.src.get(i) {
                Some(b'#') => {
                    while self.src.get(i).is_some_and(|&c| c != b'\n') {
                        i += 1;
                    }
                }
                Some(&c) if is_space(c) => i += 1,
                Some(b'=') => return self.src.get(i + 1) == Some(&b'>'),
                _ => return false,
            }
        }
    }

    /// The first position after white space.
    pub(super) fn after_space(&self, mut i: usize) -> usize {
        while self.src.get(i).is_some_and(|&c| is_space(c)) {
            i += 1;
        }
        i
    }

    /// Next character that isn't white space at or after a position.
    pub(super) fn next_char(&self, i: usize) -> u8 {
        self.src.get(self.after_space(i)).copied().unwrap_or(0)
    }

    /// Read text between delimiters. The position is at the first one.
    pub(super) fn quoted(&mut self, escapes: Escapes, what: &str) -> Result<Quoted> {
        let open = self.peek();
        let line = self.line();
        let close = match open {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            b'<' => b'>',
            c => c,
        };
        let mut i = self.pos + 1;
        let start = i;
        let mut depth = 0;
        // (only copied if characters are removed)
        let mut text: Option<Vec<u8>> = None;
        loop {
            let Some(&c) = self.src.get(i) else {
                self.pos = self.src.len();
                let msg = if what.is_empty() {
                    let q = if close == b'"' { '\'' } else { '"' };
                    format!("Can't find string terminator {q}{}{q} anywhere before EOF", close as char)
                } else if close == b'>' && what == "<>" {
                    "Unterminated <> operator".to_string()
                } else {
                    format!("{what} not terminated")
                };
                return Err(self.fatal_at(&msg, line));
            };
            if c == b'\\' && i + 1 < self.src.len() {
                let next = self.src[i + 1];
                let delimiter = next == open || next == close;
                if escapes != Escapes::Keep && delimiter || escapes == Escapes::Single && next == b'\\' {
                    text.get_or_insert_with(|| self.src[start..i].to_vec()).push(next);
                } else if let Some(t) = &mut text {
                    t.extend_from_slice(&[c, next]);
                }
                i += 2;
                continue;
            }
            if c == close && depth == 0 {
                break;
            }
            if c == close {
                depth -= 1;
            } else if c == open {
                depth += 1;
            }
            if let Some(t) = &mut text {
                t.push(c);
            }
            i += 1;
        }
        self.pos = i + 1;
        self.last_quoted = (line, self.line(), open, close);
        let text = text.map_or_else(|| self.src.slice(start..i), PStr::from);
        Ok(Quoted { text: self.source_text(text), line, open })
    }

    /// A part of the source. With `use utf8`, or if the source is a string of characters, it is one as well unless
    /// all characters are ASCII.
    pub(super) fn source_text(&self, text: PStr) -> PStr {
        let is_utf8 = !text.is_ascii() && self.reads_utf8() && is_valid(&text);
        text.with_utf8(is_utf8)
    }

    /// Is the source UTF-8?
    fn reads_utf8(&self) -> bool {
        self.src.is_utf8() || self.warnings.has_hint(HINT_UTF8)
    }

    /// Continue with the text of a string. [`Parser::leave`] returns to the old source.
    pub(super) fn enter(&mut self, text: PStr, line: u32) -> Outer {
        Outer {
            src: std::mem::replace(&mut self.src, text),
            pos: std::mem::take(&mut self.pos),
            line_at: self.line_at.replace((0, line)),
            heredocs: std::mem::take(&mut self.heredocs),
            tokens: std::mem::replace(&mut self.tokens, NO_TOKENS),
            brackets: std::mem::take(&mut self.brackets),
            in_string: std::mem::replace(&mut self.in_string, true),
        }
    }

    pub(super) fn leave(&mut self, outer: Outer) {
        self.src = outer.src;
        self.pos = outer.pos;
        self.line_at.set(outer.line_at);
        self.heredocs = outer.heredocs;
        self.tokens = outer.tokens;
        self.brackets = outer.brackets;
        self.in_string = outer.in_string;
    }

    /// Read a here-document. The position is after `<<`. Returns its text, and whether variables
    /// are replaced.
    pub(super) fn heredoc(&mut self) -> Result<(PStr, u32, bool)> {
        let indented = self.peek() == b'~';
        if indented {
            self.pos += 1;
        }
        let blanks = self.rest().iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
        let (tag, vars) = match self.peek_at(blanks) {
            q @ (b'"' | b'\'') => {
                self.pos += blanks;
                (self.quoted(Escapes::Drop, "")?.text, q == b'"')
            }
            _ => {
                let is_plain = self.peek() == b'\\';
                let start = self.pos + usize::from(is_plain);
                let end = name_end(&self.src, start, false);
                if end == start {
                    return Err(self.fatal("Use of bare << to mean <<\"\" is forbidden"));
                }
                self.pos = end;
                (self.src.slice(start..end), !is_plain)
            }
        };
        let missing = format!("Can't find string terminator \"{tag}\" anywhere before EOF");
        let Some(n) = self.rest().iter().position(|&c| c == b'\n') else {
            return Err(self.fatal(&missing));
        };
        let eol = self.pos + n;
        // (another here-document may start on the same line)
        let start = self.heredocs.iter().find(|h| h.0 == eol).map_or(eol + 1, |h| h.1);
        let mut at = start;
        let end = loop {
            if at >= self.src.len() {
                return Err(self.fatal(&missing));
            }
            let len = self.src[at..].iter().position(|&c| c == b'\n').unwrap_or(self.src.len() - at);
            let line = &self.src[at..at + len];
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let line = if indented { line.trim_ascii_start() } else { line };
            if line == &tag[..] {
                break at;
            }
            at += len + 1;
        };
        let next = self.src[end..].iter().position(|&c| c == b'\n').map_or(self.src.len(), |n| end + n + 1);
        self.heredocs.retain(|h| h.0 != eol);
        self.heredocs.push((eol, next));
        let mut text = self.src.slice(start..end);
        if indented {
            let indent = self.src[end..].iter().take_while(|c| is_space(**c)).count();
            let indent = self.src.slice(end..end + indent);
            let is_wrong = |l: &[u8]| !l.is_empty() && !l.starts_with(&indent) && !l.iter().all(|c| is_space(*c));
            if let Some(n) = text.split(|&c| c == b'\n').position(is_wrong) {
                return Err(self.fatal(&format!("Indentation on line {} of here-doc doesn't match delimiter", n + 1)));
            }
            text = remove_indent(&text);
        }
        Ok((self.source_text(text), self.line_of(start), vars))
    }

    /// Read a number. The position is at a digit, or at a decimal point followed by one.
    pub(super) fn number(&mut self) -> Result<Sv> {
        let start = self.pos;
        // (underscores are allowed between two digits)
        let mut misplaced = false;
        let mut digits = |p: &mut Self, ok: fn(u8) -> bool| {
            let mut v = Vec::new();
            while ok(p.peek()) || p.peek() == b'_' {
                if p.peek() != b'_' {
                    v.push(p.peek());
                } else if v.is_empty() || !ok(p.peek_at(1)) {
                    misplaced = true;
                }
                p.pos += 1;
            }
            v
        };
        if self.peek() == b'0' && matches!(self.peek_at(1), b'x' | b'X' | b'b' | b'B' | b'o' | b'O' | b'0'..=b'9' | b'_')
        {
            let (shift, skip) = match self.peek_at(1) {
                b'x' | b'X' => (4, 2),
                b'b' | b'B' => (1, 2),
                b'o' | b'O' => (3, 2),
                _ => (3, 1),
            };
            self.pos += skip;
            let text = match shift {
                4 => digits(self, |c| c.is_ascii_hexdigit()),
                _ => digits(self, |c| c.is_ascii_digit()),
            };
            if misplaced {
                self.warning(MISPLACED);
            }
            let max = 1 << shift;
            if let Some(&bad) = text.iter().find(|c| (**c as char).to_digit(16).is_none_or(|d| d >= max)) {
                let kind = if shift == 1 { "binary" } else { "octal" };
                return Err(self.error_at_line_end(&format!("Illegal {kind} digit '{}'", bad as char)));
            }
            if let Some(n) = self.hex_float(&text, shift as i32) {
                return Ok(Sv::Num(n));
            }
            if skip == 2 && text.is_empty() {
                // (the message shows the bad character)
                let end = self.pos + usize::from(!self.eof());
                return Err(self.error_to(end, &format!("No digits found for {} literal", KINDS[shift / 2])));
            }
            let mut n: Sv = Sv::Int(0);
            let mut exact = Some(0u64);
            for c in text {
                let d = (c as char).to_digit(16).unwrap_or(0);
                n = num::add(&num::mul(&n, &Sv::Int(i64::from(max))), &Sv::Int(d.into()));
                exact = exact.and_then(|n| n.checked_mul(max.into())?.checked_add(d.into()));
            }
            if n.to_num() > f64::from(u32::MAX) {
                if exact.is_none() && !self.replaces_numbers() {
                    self.warning(format!("Integer overflow in {} number", KINDS[shift / 2]));
                }
                let (kind, largest) = match shift {
                    4 => ("Hexadecimal", "0xffffffff"),
                    3 => ("Octal", "037777777777"),
                    _ => ("Binary", "0b11111111111111111111111111111111"),
                };
                self.warning(format!("{kind} number > {largest} non-portable"));
            }
            return Ok(n);
        }
        let mut text = digits(self, |c| c.is_ascii_digit());
        let whole = text.len();
        if self.peek() == b'.' && self.peek_at(1) != b'.' {
            // three numbers with two dots are a string of characters
            let mut end = self.pos + 1;
            while self.src.get(end).is_some_and(|c| c.is_ascii_digit() || *c == b'_') {
                end += 1;
            }
            let two_dots = self.src.get(end) == Some(&b'.') && self.src.get(end + 1).is_some_and(u8::is_ascii_digit);
            if two_dots && end > self.pos + 1 && !text.is_empty() {
                self.pos = start;
                return self.version_string();
            }
            self.pos += 1;
            text.push(b'.');
            text.extend(digits(self, |c| c.is_ascii_digit()));
        }
        if matches!(self.peek(), b'e' | b'E') {
            let before = self.src[self.pos + 1..].iter().take_while(|&&c| c == b'_').count();
            let sign = usize::from(matches!(self.peek_at(1 + before), b'+' | b'-'));
            let after = self.src[self.pos + 1 + before + sign..].iter().take_while(|&&c| c == b'_').count();
            if self.peek_at(1 + before + sign + after).is_ascii_digit() {
                text.push(b'e');
                text.extend_from_slice(&self.src[self.pos + 1 + before..self.pos + 1 + before + sign]);
                self.pos += 1 + before + sign;
                text.extend(digits(self, |c| c.is_ascii_digit()));
                misplaced |= before > 0;
            }
        }
        if misplaced {
            self.warning(MISPLACED);
        }
        let n = num::parse_num(&text);
        // (1e15 is a floating point number, which makes a difference when it is printed)
        Ok(if text.len() > whole { Sv::Num(n.to_num()) } else { n })
    }

    /// The rest of a number such as `0x1.8p3`, where each of the digits before it stands for
    /// `shift` bits. Returns `None` if there is no exponent.
    fn hex_float(&mut self, digits: &[u8], shift: i32) -> Option<f64> {
        let mut pos = self.pos;
        let at = |i: usize| self.src.get(i).copied().unwrap_or(0);
        let value = |c: u8| f64::from(char::from(c).to_digit(16).unwrap_or(0));
        let mut n = digits.iter().fold(0.0, |n, &c| n * 2f64.powi(shift) + value(c));
        if at(pos) == b'.' {
            pos += 1;
            let mut unit = 1.0;
            while at(pos).is_ascii_hexdigit() {
                unit /= 2f64.powi(shift);
                n += value(at(pos)) * unit;
                pos += 1;
            }
        }
        if !matches!(at(pos), b'p' | b'P') {
            return None;
        }
        pos += 1;
        let is_negative = at(pos) == b'-';
        pos += usize::from(matches!(at(pos), b'-' | b'+'));
        let start = pos;
        let mut exp = 0i32;
        while at(pos).is_ascii_digit() {
            exp = exp.saturating_mul(10).saturating_add(i32::from(at(pos) - b'0'));
            pos += 1;
        }
        if pos == start {
            return None;
        }
        self.pos = pos;
        Some(n * 2f64.powi(if is_negative { -exp } else { exp }))
    }

    /// `v1.2.3` or `1.2.3`: a string of characters with these codes.
    pub(super) fn version_string(&mut self) -> Result<Sv> {
        if self.peek() == b'v' {
            self.pos += 1;
        }
        let mut chars = Vec::new();
        loop {
            let mut n = 0u64;
            let mut overflow = false;
            while self.peek().is_ascii_digit() || self.peek() == b'_' {
                if self.peek() != b'_' {
                    let next = u128::from(n) * 10 + u128::from(self.peek() - b'0');
                    n = next as u64;
                    overflow |= u128::from(n) != next;
                }
                self.pos += 1;
            }
            if overflow {
                self.warning("Integer overflow in decimal number");
            }
            if n > MAX_CHAR {
                return Err(self.fatal(&format!(
                    "Use of code point 0x{n:X} is not allowed; the permissible max is 0x{MAX_CHAR:X}"
                )));
            }
            chars.push(n);
            if !(self.peek() == b'.' && self.peek_at(1).is_ascii_digit()) {
                break;
            }
            self.pos += 1;
        }
        Ok(Sv::Str(char_string(&chars)))
    }

    /// The current line for a statement.
    pub(super) fn here(&self) -> Line {
        Line {
            number: self.line(),
            warnings: self.warnings,
            package: Package::new(&self.package),
            strict_refs: self.strict.refs,
            unicode_strings: self.features.has(Feature::UnicodeStrings),
            bytes: self.warnings.has_hint(HINT_BYTES),
        }
    }

    // ---- messages ------------------------------------------------------------------

    /// A warning that is issued when the code is evaluated.
    pub(super) fn warning(&mut self, msg: impl AsRef<str>) {
        self.warning_at(self.line(), msg);
    }

    pub(super) fn warning_at(&mut self, line: u32, msg: impl AsRef<str>) {
        self.note_warning(format!("{} at {} line {line}.\n", msg.as_ref(), self.file));
    }

    /// Same for a complete text.
    pub(super) fn note_warning(&mut self, text: impl Into<PStr>) {
        let text = text.into();
        self.note_if(self.warnings.fixed_for_text(&text), text);
    }

    /// Same for a warning that may be enabled. (`None` if `$^W` decides later.)
    pub(super) fn note_if(&mut self, enabled: Option<bool>, text: impl Into<PStr>) {
        if enabled != Some(false) {
            self.notes.push(Note::Warning { text: text.into(), global: enabled.is_none() });
        }
    }

    /// An error after which Perl doesn't go on.
    pub(super) fn fatal(&self, msg: &str) -> Box<ParseError> {
        self.fatal_at(msg, self.line())
    }

    pub(super) fn fatal_at(&self, msg: &str, line: u32) -> Box<ParseError> {
        ParseError::fatal(format!("{msg} at {} line {line}.\n", self.file))
    }

    /// The token at the current position can't be used here.
    pub(super) fn syntax_error(&mut self) -> Box<ParseError> {
        self.skip();
        self.mark();
        if self.eof() || self.peek() == b';' && !self.reads_lines() {
            return self.unexpected_end();
        }
        if is_unknown(self.peek()) {
            return self.unknown_character();
        }
        let mut text = Vec::new();
        if self.brackets < 0 {
            let kind = match self.peek() {
                b']' => "square",
                _ => "curly",
            };
            text = self.error_at_line_end(&format!("Unmatched right {kind} bracket")).text;
        }
        let start = self.pos;
        let r = if self.operator_at == start { self.misplaced_operand() } else { self.skip_token() };
        if let Err(e) = r {
            return e;
        }
        // Perl skips the white space after some tokens before it looks at them
        if self.takes_space(start) {
            self.pos = self.after_space(self.pos);
        }
        text.extend(self.error("syntax error").text);
        ParseError::new(text)
    }

    /// The character at the current position can't be part of a program.
    fn unknown_character(&self) -> Box<ParseError> {
        let before = &self.src[..self.pos];
        let start = before.iter().rposition(|&c| c == b'\n').map_or(0, |n| n + 1);
        let column = self.pos - start + 1;
        let shown = &before[start.max(self.pos.saturating_sub(10))..];
        let first = format!("Unrecognized character \\x{:02X}; marked by <-- HERE after ", self.peek());
        let last = format!("<-- HERE near column {column} at {} line {}.\n", self.file, self.line());
        ParseError::fatal([first.as_bytes(), shown, last.as_bytes()].concat())
    }

    /// The source or statement ends within an expression.
    fn unexpected_end(&mut self) -> Box<ParseError> {
        if self.in_string && self.brackets > 0 {
            return self.missing_brace();
        }
        let line = if self.eof() { self.last_line() } else { self.line() };
        let mut text = format!("syntax error at {} line {line}, at EOF\n", self.file);
        // (Perl goes on to the end)
        let closed = self.rest().iter().filter(|c| matches!(c, b']' | b'}')).count();
        if self.brackets > closed as i32 {
            text += &self.missing_bracket();
        }
        ParseError::new(text)
    }

    fn missing_bracket(&self) -> String {
        let place = if self.in_string { self.kind_of_string() } else { "at end of line" };
        format!("Missing right curly or square bracket at {} line {}, {place}\n", self.file, self.last_line())
    }

    /// The line of the end of the source. A file ends with its last line feed.
    fn last_line(&self) -> u32 {
        let ends_with_line = self.reads_lines() && self.src.last() == Some(&b'\n');
        self.line_of(self.src.len() - usize::from(ends_with_line))
    }

    /// Does Perl read the source line by line? (It has all of an evaluated string from the start.)
    pub(super) fn reads_lines(&self) -> bool {
        self.in_file && !self.in_string
    }

    /// The source ends within a block or the subscript of a hash.
    pub(super) fn missing_brace(&self) -> Box<ParseError> {
        let end = format!("syntax error at {} line {}, at EOF\n", self.file, self.last_line());
        ParseError::new(self.missing_bracket() + &end)
    }

    /// Read the rest of the source after a syntax error. Perl still finds variables that aren't
    /// declared, and quotes without an end.
    pub(super) fn read_on(&mut self) -> Result<()> {
        loop {
            self.skip();
            let start = self.pos;
            let next = self.peek_at(1);
            match self.peek() {
                _ if self.eof() => return Ok(()),
                c @ (b'$' | b'@') if is_word_start(next) => {
                    self.pos = name_end(&self.src, start + 1, true);
                    let name = normal_name(&self.src[start + 1..self.pos]);
                    let sigil = match self.peek() {
                        b'[' => Sigil::Array,
                        b'{' => Sigil::Hash,
                        _ if c == b'$' => Sigil::Scalar,
                        _ => Sigil::Array,
                    };
                    if name != "_" {
                        self.variable(sigil, &name);
                    }
                }
                // (the end of the source, or a special variable)
                b'$' => self.pos = (start + 2).min(self.src.len()),
                // (words in curly brackets are strings)
                b'{' if self.next_char(name_end(&self.src, start + 1, false)) == b'}' => {
                    self.pos = name_end(&self.src, start + 1, false);
                }
                c if is_word_start(c) && self.arrow_follows(name_end(&self.src, start, true)) => {
                    self.pos = name_end(&self.src, start, true);
                }
                c if is_unknown(c) => return Err(self.unknown_character()),
                _ => self.skip_token()?,
            }
            self.pos = self.pos.max(start + 1);
        }
    }

    /// Is the token that starts at `start` of a kind after which Perl skips white space at once?
    fn takes_space(&self, start: usize) -> bool {
        let at = |i: usize| self.src.get(i).copied().unwrap_or(0);
        match at(start) {
            b'$' | b'@' | b'(' | b')' => true,
            b'{' => self.may_be_block(start),
            b'-' => at(start + 1) == b'>' && is_word_start(self.next_char(start + 2)),
            c if is_word_start(c) => {
                let end = name_end(&self.src, start, false);
                let word = &self.src[start..end];
                let is_name = || !is_quote_word(word) && !is_operator_word(word) && Func::find(word).is_none();
                match word {
                    b"for" | b"foreach" | b"my" | b"our" | b"sub" | b"do" => true,
                    b"if" | b"elsif" | b"else" | b"unless" | b"while" | b"until" | b"return" | b"local" | b"print"
                    | b"map" | b"grep" => false,
                    _ => is_name() && !self.is_key(end),
                }
            }
            _ => false,
        }
    }

    /// Is the word that ends here followed by `=>`? (Perl looks only at the same line of a file.)
    fn is_key(&self, end: usize) -> bool {
        let rest = &self.src[end..];
        let space = rest.iter().take_while(|&&c| is_space(c) && !(c == b'\n' && self.reads_lines())).count();
        rest[space..].starts_with(b"=>")
    }

    /// Does Perl have to find out whether this brace starts a block or a hash? It doesn't after most
    /// operators, where a hash is expected, and after `)` or words like `else`.
    fn may_be_block(&self, start: usize) -> bool {
        let before = self.src[..start].trim_ascii_end();
        let word = before.iter().rposition(|&c| !is_word(c)).map_or(before, |i| &before[i + 1..]);
        let is_start = matches!(before.last(), None | Some(b';' | b'{' | b'}'));
        is_start || matches!(word, b"map" | b"grep" | b"sort" | b"print")
    }

    /// Move behind the token at the current position.
    fn skip_token(&mut self) -> Result<()> {
        let at = |i: usize| self.src.get(i).copied().unwrap_or(0);
        let i = self.pos;
        match self.peek() {
            b'"' | b'`' => drop(self.quoted(Escapes::Drop, "")?),
            b'\'' => drop(self.quoted(Escapes::Single, "")?),
            b'0'..=b'9' => drop(self.number()?),
            b'$' | b'@' | b'%' | b'&' if is_word_start(at(i + 1)) => self.pos = name_end(&self.src, i + 1, true),
            b'-' if at(i + 1) == b'>' => {
                self.pos += 2;
                let next = self.after_space(self.pos);
                if is_word_start(at(next)) {
                    self.pos = name_end(&self.src, next, true);
                }
            }
            c if is_word_start(c) => {
                let word = self.word().to_vec();
                self.pos += word.len();
                if self.quote_like(&word)?.is_none() {
                    self.pos = name_end(&self.src, i, true);
                }
            }
            b'=' if at(i + 1) == b'>' => self.pos += 2,
            _ => self.pos += self.operator_len().unwrap_or(1),
        }
        Ok(())
    }

    /// Move behind an operand where an operator is expected, and warn like Perl.
    fn misplaced_operand(&mut self) -> Result<()> {
        let start = self.pos;
        let what = match self.peek() {
            c @ (b'"' | b'`' | b'\'') => {
                let what = if c == b'`' { "Backticks" } else { "String" };
                let line = self.line();
                if let Err(e) = self.skip_token() {
                    if c != b'\'' {
                        let text = format!("{what} found where operator expected at {} line {line}, at end of line\n", self.file);
                        self.note_warning(text);
                        self.note_warning("\t(Missing semicolon on previous line?)\n");
                    }
                    return Err(e);
                }
                what
            }
            b'0'..=b'9' => "Number",
            b'$' => "Scalar",
            b'@' => "Array",
            b'\\' => "Backslash",
            c if is_word_start(c) => {
                let end = name_end(&self.src, start, false);
                let word = &self.src[start..end];
                let is_known = is_quote_word(word) || is_operator_word(word) || Func::find(word).is_some();
                if is_known || self.is_keyword(word) || self.is_key(end) {
                    return self.skip_token();
                }
                "Bareword"
            }
            _ => return self.skip_token(),
        };
        if self.pos == start {
            self.skip_token()?;
        }
        // the space before this token, unless it has been skipped with the previous one
        let previous = self.tokens[0].min(start);
        let in_file = self.reads_lines();
        let mut from = start;
        while !self.takes_space(previous) && from > 0 && is_space(self.src[from - 1]) {
            if in_file && self.src[from - 1] == b'\n' {
                break;
            }
            from -= 1;
        }
        let at_line_start = |i: usize| i == 0 || self.src[i - 1] == b'\n';
        let line_start = at_line_start(from);
        if what == "Bareword" && line_start && at_line_start(start) {
            let line = self.line_of(from).saturating_sub(1);
            self.note_warning(format!("Semicolon seems to be missing at {} line {line}.\n", self.file));
        } else {
            let text = self.error(&format!("{what} found where operator expected")).text;
            self.note_warning(text);
            let word_end = name_end(&self.src, previous, true);
            if line_start {
                self.note_warning("\t(Missing semicolon on previous line?)\n");
            } else if !is_word_start(self.src[previous]) {
                let from = if what == "Bareword" { start } else { from };
                let text = [b"\t(Missing operator before ", &self.src[from..self.pos], b"?)\n"].concat();
                self.note_warning(text);
            } else if self.src.get(word_end).is_some_and(|&c| is_space(c)) {
                let text = [b"\t(Do you need to predeclare ", &self.src[previous..word_end], b"?)\n"].concat();
                self.note_warning(text);
            }
        }
        // two words in a row look like a method call
        let next = self.after_space(self.pos);
        if what == "Bareword" && self.src.get(next).is_some_and(|&c| is_word_start(c)) {
            let end = name_end(&self.src, next, true);
            if !is_operator_word(&self.src[next..end]) {
                self.pos = end;
            }
        }
        Ok(())
    }

    /// Where an error is in quoted text.
    fn kind_of_string(&self) -> &'static str {
        if self.in_pattern { "within pattern" } else { "within string" }
    }

    /// The previous token if it is still in Perl's buffer, and the current one. A line of a file
    /// replaces the previous one, unless Perl skips the white space after a token at once.
    fn known_tokens(&self) -> impl Iterator<Item = usize> {
        let [previous, current] = self.tokens;
        let between = self.src.get(previous..current).unwrap_or_default();
        let is_gone = self.reads_lines() && between.contains(&b'\n') && !self.takes_space(previous);
        [previous, current].into_iter().skip(is_gone.into())
    }

    /// An error with the source from the previous token to the current position.
    pub(super) fn error(&mut self, msg: &str) -> Box<ParseError> {
        self.error_to(self.pos, msg)
    }

    /// Same with the source up to the position `end`.
    fn error_to(&mut self, end: usize, msg: &str) -> Box<ParseError> {
        let line = self.line_of(self.pos);
        let mut text = format!("{msg} at {} line {line}, ", self.file).into_bytes();
        let from = |start: &usize| *start < end && end - *start < 200;
        match self.known_tokens().find(from) {
            // (there is a semicolon before each closing bracket for Perl)
            _ if self.tokens[1] >= self.src.len()
                || matches!(self.src[self.tokens[1]], b';' | b'}') && !self.reads_lines() =>
            {
                text.extend_from_slice(if self.in_string { self.kind_of_string() } else { "at EOF" }.as_bytes());
                text.push(b'\n');
            }
            Some(start) => {
                text.extend_from_slice(b"near \"");
                text.extend_from_slice(&self.src[start..end.min(self.src.len())]);
                if end >= self.src.len() && self.takes_space(self.tokens[1]) && !self.in_string {
                    // (Perl adds a line feed and a semicolon)
                    text.push(b'\n');
                }
                text.extend_from_slice(b"\"\n");
            }
            None => text.extend_from_slice(b"next token ???\n"),
        }
        let (first, last, open, close) = self.last_quoted;
        if first < last && line.wrapping_sub(last) <= 1 {
            let quotes = [open, close].map(char::from);
            let hint = format!(
                "  (Might be a runaway multi-line {}{} string starting on line {first})\n",
                quotes[0], quotes[1]
            );
            text.extend_from_slice(hint.as_bytes());
            self.last_quoted = (0, 0, 0, 0);
        }
        ParseError::new(text)
    }

    /// An error in a token that hasn't been read completely.
    pub(super) fn error_at_line_end(&self, msg: &str) -> Box<ParseError> {
        ParseError::new(format!("{msg} at {} line {}, at end of line\n", self.file, self.line()))
    }
}

/// Does this word start a quote?
pub(super) fn is_quote_word(w: &[u8]) -> bool {
    matches!(w, b"q" | b"qq" | b"qw" | b"qr" | b"qx" | b"m" | b"s" | b"tr" | b"y")
}

/// Words that are operators between operands, or that follow an expression.
pub(super) fn is_operator_word(w: &[u8]) -> bool {
    matches!(
        w,
        b"x" | b"eq" | b"ne" | b"lt" | b"gt" | b"le" | b"ge" | b"cmp" | b"and" | b"or" | b"xor" | b"if"
            | b"unless" | b"while" | b"until" | b"for" | b"foreach"
    )
}

/// A string of these characters: bytes if possible.
pub(super) fn char_string(chars: &[u64]) -> PStr {
    let bytes: Option<Vec<u8>> = chars.iter().map(|&c| u8::try_from(c).ok()).collect();
    bytes.map_or_else(|| PStr::from_chars(chars.iter().copied()), PStr::from)
}

/// Remove the indentation that all lines have in common (`<<~`).
fn remove_indent(text: &PStr) -> PStr {
    let indent = |l: &[u8]| l.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
    let lines = || text.split_inclusive(|&c| c == b'\n');
    let n = lines().filter(|l| !l.trim_ascii().is_empty()).map(indent).min().unwrap_or(0);
    let cut: Vec<&[u8]> = lines().map(|l| &l[n.min(indent(l))..]).collect();
    cut.concat().into()
}

#[cfg(test)]
mod tests {
    use crate::engine::ExifTool;
    use crate::perl::collect_warnings;
    use crate::perl::eval::{compile_cached, run, Vars};

    #[test]
    fn numbers() {
        let misplaced = "Misplaced _ in number";
        // code, its value and the warnings of Perl
        let cases: &[(&str, &str, &[&str])] = &[
            ("1_0.2_5", "10.25", &[]),
            ("1__0", "10", &[misplaced]),
            ("1_", "1", &[misplaced]),
            ("1_.5", "1.5", &[misplaced]),
            ("0x_f", "15", &[misplaced]),
            ("0o17", "15", &[]),
            ("0b1_1", "3", &[]),
            ("0x1.8p1", "3", &[]),
            ("0x1P-2", "0.25", &[]),
            ("0x1.8", "18", &[]),
            ("0x100000000", "4294967296", &["Hexadecimal number > 0xffffffff non-portable"]),
            (
                "02000000000000000000000",
                "1.84467440737096e+19",
                &["Integer overflow in octal number", "Octal number > 037777777777 non-portable"],
            ),
        ];
        for (code, value, warnings) in cases {
            let (result, given) = collect_warnings(|| {
                let prog = compile_cached(&(*code).into()).unwrap();
                run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap()
            });
            assert_eq!(result.to_text(), *value, "{code}");
            let given: Vec<_> = given.iter().map(|w| w.to_text().split(" at (eval ").next().map(String::from)).collect();
            assert_eq!(given, warnings.iter().map(|w| Some(w.to_string())).collect::<Vec<_>>(), "{code}");
        }
    }
}
