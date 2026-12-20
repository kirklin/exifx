// SPDX-License-Identifier: GPL-3.0-or-later
//! The lowest level of the parser: white space, names, quotes, numbers and messages.

use super::{ParseError, Parser, Result};
use crate::perl::{num, PStr, Sv};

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
    in_string: bool,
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
            return Ok(());
        }
        if self.eof() && !self.in_string && matches!(c, b'}' | b']') {
            return Err(self.fatal("Missing right curly or square bracket"));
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

    /// Next character that isn't white space at or after a position.
    pub(super) fn next_char(&self, mut i: usize) -> u8 {
        while self.src.get(i).is_some_and(|&c| is_space(c)) {
            i += 1;
        }
        self.src.get(i).copied().unwrap_or(0)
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
        let text = text.map_or_else(|| self.src.slice(start..i), PStr::from);
        Ok(Quoted { text, line, open })
    }

    /// Continue with the text of a string. [`Parser::leave`] returns to the old source.
    pub(super) fn enter(&mut self, text: PStr, line: u32) -> Outer {
        Outer {
            src: std::mem::replace(&mut self.src, text),
            pos: std::mem::replace(&mut self.pos, 0),
            line_at: self.line_at.replace((0, line)),
            heredocs: std::mem::take(&mut self.heredocs),
            tokens: std::mem::replace(&mut self.tokens, [0, 0]),
            in_string: std::mem::replace(&mut self.in_string, true),
        }
    }

    pub(super) fn leave(&mut self, outer: Outer) {
        self.src = outer.src;
        self.pos = outer.pos;
        self.line_at.set(outer.line_at);
        self.heredocs = outer.heredocs;
        self.tokens = outer.tokens;
        self.in_string = outer.in_string;
    }

    /// Read a here-document. The position is after `<<`. Returns its text, and whether variables
    /// are replaced.
    pub(super) fn heredoc(&mut self) -> Result<(PStr, u32, bool)> {
        let indented = self.peek() == b'~';
        if indented {
            self.pos += 1;
        }
        let (tag, vars) = match self.peek() {
            q @ (b'"' | b'\'') => (self.quoted(Escapes::Drop, "")?.text, q == b'"'),
            _ => {
                let end = name_end(&self.src, self.pos, false);
                let tag = self.src.slice(self.pos..end);
                self.pos = end;
                (tag, true)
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
            text = remove_indent(&text);
        }
        Ok((text, self.line_of(start), vars))
    }

    /// Read a number. The position is at a digit, or at a decimal point followed by one.
    pub(super) fn number(&mut self) -> Result<Sv> {
        let start = self.pos;
        let digits = |p: &mut Self, ok: fn(u8) -> bool| {
            let mut v = Vec::new();
            while ok(p.peek()) || p.peek() == b'_' && !v.is_empty() {
                if p.peek() != b'_' {
                    v.push(p.peek());
                }
                p.pos += 1;
            }
            v
        };
        if self.peek() == b'0' && matches!(self.peek_at(1), b'x' | b'X' | b'b' | b'B' | b'0'..=b'9' | b'_') {
            let (shift, skip) = match self.peek_at(1) {
                b'x' | b'X' => (4, 2),
                b'b' | b'B' => (1, 2),
                _ => (3, 1),
            };
            self.pos += skip;
            while self.peek() == b'_' {
                self.pos += 1;
            }
            let text = match shift {
                4 => digits(self, |c| c.is_ascii_hexdigit()),
                _ => digits(self, |c| c.is_ascii_digit()),
            };
            let max = 1 << shift;
            if let Some(&bad) = text.iter().find(|c| (**c as char).to_digit(16).is_none_or(|d| d >= max)) {
                let kind = if shift == 1 { "binary" } else { "octal" };
                return Err(self.error(&format!("Illegal {kind} digit '{}'", bad as char)));
            }
            let mut n: Sv = Sv::Int(0);
            for c in text {
                let d = i64::from((c as char).to_digit(16).unwrap_or(0));
                n = num::add(&num::mul(&n, &Sv::Int(i64::from(max))), &Sv::Int(d));
            }
            return Ok(n);
        }
        let mut text = digits(self, |c| c.is_ascii_digit());
        if self.peek() == b'.' && self.peek_at(1) != b'.' {
            // three numbers with two dots are a string of characters
            let mut end = self.pos + 1;
            while self.src.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
            }
            let two_dots = self.src.get(end) == Some(&b'.') && self.src.get(end + 1).is_some_and(u8::is_ascii_digit);
            if two_dots && end > self.pos + 1 && !text.is_empty() {
                self.pos = start;
                return Ok(self.version_string());
            }
            self.pos += 1;
            text.push(b'.');
            text.extend(digits(self, |c| c.is_ascii_digit()));
        }
        if matches!(self.peek(), b'e' | b'E') {
            let sign = usize::from(matches!(self.peek_at(1), b'+' | b'-'));
            if self.peek_at(1 + sign).is_ascii_digit() {
                text.extend_from_slice(&self.src[self.pos..self.pos + 1 + sign]);
                self.pos += 1 + sign;
                text.extend(digits(self, |c| c.is_ascii_digit()));
            }
        }
        Ok(num::parse_num(&text))
    }

    /// `v1.2.3` or `1.2.3`: a string of characters with these codes.
    pub(super) fn version_string(&mut self) -> Sv {
        if self.peek() == b'v' {
            self.pos += 1;
        }
        let mut chars = Vec::new();
        loop {
            let mut n = 0u32;
            while self.peek().is_ascii_digit() || self.peek() == b'_' {
                if self.peek() != b'_' {
                    n = n.saturating_mul(10).saturating_add(u32::from(self.peek() - b'0'));
                }
                self.pos += 1;
            }
            chars.push(n);
            if !(self.peek() == b'.' && self.peek_at(1).is_ascii_digit()) {
                break;
            }
            self.pos += 1;
        }
        Sv::Str(char_string(&chars))
    }

    // ---- messages ------------------------------------------------------------------

    /// A warning that is issued when the code is evaluated.
    pub(super) fn warning(&mut self, msg: impl AsRef<str>) {
        if self.warn {
            let text = format!("{} at {} line {}.\n", msg.as_ref(), self.file, self.line());
            self.warnings.push(text.into());
        }
    }

    /// An error after which Perl doesn't go on.
    pub(super) fn fatal(&self, msg: &str) -> Box<ParseError> {
        self.fatal_at(msg, self.line())
    }

    pub(super) fn fatal_at(&self, msg: &str, line: u32) -> Box<ParseError> {
        Box::new(ParseError(format!("{msg} at {} line {line}.\n", self.file).into_bytes()))
    }

    pub(super) fn syntax_error(&mut self) -> Box<ParseError> {
        // the text shown starts with the previous token and ends with the one that is wrong
        self.skip();
        self.mark();
        if let Some(e) = self.unterminated() {
            return e;
        }
        self.pos = self.token_end();
        self.error("syntax error")
    }

    /// The error for a pattern without an end at the current position (`$val m`). Perl reads
    /// all of a token before it finds out that it is in the wrong place.
    fn unterminated(&mut self) -> Option<Box<ParseError>> {
        let start = self.pos;
        let end = self.token_end();
        let what = match self.src.get(start..end)? {
            b"m" => "Search pattern",
            b"s" => "Substitution pattern",
            b"y" | b"tr" => "Transliteration pattern",
            _ => return None,
        };
        self.pos = end;
        self.skip();
        let result = if self.rest().starts_with(b"=>") { None } else { self.quoted(Escapes::Keep, what).err() };
        self.pos = start;
        result
    }

    /// An error with the source near the current position.
    pub(super) fn error(&self, msg: &str) -> Box<ParseError> {
        let mut text = format!("{msg} at {} line {}, ", self.file, self.line_of(self.tokens[1])).into_bytes();
        let start = self.tokens.iter().copied().find(|&t| t < self.pos && self.pos - t < 200);
        match start {
            _ if self.tokens[1] >= self.src.len() => {
                text.extend_from_slice(if self.in_string { b"within string\n" } else { b"at EOF\n" });
            }
            Some(start) => {
                text.extend_from_slice(b"near \"");
                text.extend_from_slice(&self.src[start..self.pos.min(self.src.len())]);
                text.extend_from_slice(b"\"\n");
            }
            None => text.extend_from_slice(b"at EOF\n"),
        }
        Box::new(ParseError(text))
    }

    /// End of the token at the current position.
    fn token_end(&self) -> usize {
        let s = &self.src;
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let i = self.pos;
        match at(i) {
            c if is_word(c) => name_end(s, i, true),
            b'$' | b'@' | b'%' | b'&' if is_word_start(at(i + 1)) => name_end(s, i + 1, true),
            _ => (i + 1).min(s.len()),
        }
    }
}

/// Characters as a byte string. Codes above 255 can't be represented, so if there are any the
/// whole string is encoded as UTF-8, which is what Perl writes for it.
pub(super) fn char_string(chars: &[u32]) -> PStr {
    if chars.iter().all(|&c| c < 256) {
        return chars.iter().map(|&c| c as u8).collect::<Vec<u8>>().into();
    }
    let text: String = chars.iter().map(|&c| char::from_u32(c).unwrap_or('\u{fffd}')).collect();
    text.into()
}

/// Remove the indentation that all lines have in common (`<<~`).
fn remove_indent(text: &PStr) -> PStr {
    let indent = |l: &[u8]| l.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
    let lines = || text.split_inclusive(|&c| c == b'\n');
    let n = lines().filter(|l| !l.trim_ascii().is_empty()).map(indent).min().unwrap_or(0);
    let cut: Vec<&[u8]> = lines().map(|l| &l[n.min(indent(l))..]).collect();
    cut.concat().into()
}
