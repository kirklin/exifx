// SPDX-License-Identifier: GPL-3.0-or-later
//! Tokens for quoted text: patterns, here-documents, and strings with variables.

use super::{sigil_token, Fatal, Result, Tokens};
use crate::perl::parser::lex::{is_word, is_word_start, normal_name};

impl Tokens<'_> {
    /// `<$fh>`, `<*.c>` or a here-document
    pub(super) fn angle(&mut self, i: usize) -> Result<&'static str> {
        if self.peek(i + 1) == b'<' && self.peek(i + 2) != b'>' {
            return self.heredoc(i + 2);
        }
        let end = self.src[i..].iter().position(|c| *c == b'>').map(|n| i + n + 1);
        let end = end.ok_or_else(|| self.fatal("Unterminated <> operator"))?;
        let end = if self.src[i..].starts_with(b"<<>>") { i + 4 } else { end };
        self.term("THING", end)
    }

    pub(super) fn heredoc(&mut self, start: usize) -> Result<&'static str> {
        let indented = self.peek(start) == b'~';
        let mut i = start + usize::from(indented);
        let mut quote = i;
        while matches!(self.peek(quote), b' ' | b'\t') {
            quote += 1;
        }
        let tag = if matches!(self.peek(quote), b'"' | b'\'' | b'`') {
            let end = self.whole_string(quote)?;
            i = end;
            self.src[quote + 1..end - 1].to_vec()
        } else {
            let from = i + usize::from(self.peek(i) == b'\\');
            i = self.word_end(from, false);
            if i == from {
                return Err(self.fatal("Use of bare << to mean <<\"\" is forbidden"));
            }
            self.src[from..i].to_vec()
        };
        let missing = |t: &Self| {
            let tag = String::from_utf8_lossy(&tag).into_owned();
            t.fatal(&format!("Can't find string terminator \"{tag}\" anywhere before EOF"))
        };
        let eol = self.src[i..self.len].iter().position(|c| *c == b'\n').map(|n| i + n).ok_or_else(|| missing(self))?;
        let mut at = self.after_line(eol);
        loop {
            if at >= self.len {
                return Err(missing(self));
            }
            let end = self.src[at..self.len].iter().position(|c| *c == b'\n').map_or(self.len, |n| at + n);
            let line = &self.src[at..end];
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let line = if indented { line.trim_ascii_start() } else { line };
            at = end + 1;
            if line == &tag[..] {
                break;
            }
        }
        self.heredocs.retain(|h| h.0 != eol);
        self.heredocs.push((eol, at.min(self.len)));
        self.term("THING", i)
    }

    pub(super) fn pattern(&mut self, i: usize, message: &str) -> Result<&'static str> {
        let start = self.space(i);
        let Some(mut end) = self.string(i) else { return Err(self.fatal_at_quote(message)) };
        let text = (start + 1, end - 1);
        end = self.modifiers(end)?;
        let quote = self.peek(start);
        self.force("SUBLEXEND");
        if quote != b'\'' {
            self.variables_in(text.0, text.1);
        }
        self.force("THING");
        self.force("SUBLEXSTART");
        self.term("PMFUNC", end)
    }

    /// The letters after a pattern.
    pub(super) fn modifiers(&mut self, mut i: usize) -> Result<usize> {
        while is_word(self.peek(i)) {
            let c = char::from(self.peek(i));
            if !"msixnpadlugceor".contains(c) {
                self.error(&format!("Unknown regexp modifier \"/{c}\""), None)?;
            }
            i += 1;
        }
        Ok(i)
    }

    pub(super) fn fatal_at_quote(&self, text: &str) -> Fatal {
        Fatal::only(format!("{text} at {} line {}.\n", self.file, self.quoted.0))
    }

    /// `s/.../.../` and `tr/.../.../`
    pub(super) fn substitution(&mut self, i: usize, is_tr: bool) -> Result<&'static str> {
        let what = if is_tr { "Transliteration" } else { "Substitution" };
        let Some(end) = self.string(i) else {
            return Err(self.fatal_at_quote(&format!("{what} pattern not terminated")));
        };
        let from = if self.quoted.2 == self.quoted.3 { end - 1 } else { end };
        let Some(mut end) = self.string(from) else {
            return Err(self.fatal_at_quote(&format!("{what} replacement not terminated")));
        };
        if is_tr {
            while b"cdsr".contains(&self.peek(end)) {
                end += 1;
            }
            return self.term("THING", end);
        }
        end = self.modifiers(end)?;
        self.force("SUBLEXEND");
        self.force("THING");
        self.force("/");
        self.force("THING");
        self.force("SUBLEXSTART");
        self.term("PMFUNC", end)
    }

    /// A string with variables. The tokens of its parts follow, so that they are counted like in Perl.
    pub(super) fn interpolated(&mut self, from: usize, to: usize, end: usize) -> Result<&'static str> {
        let text = self.src.get(from..to).unwrap_or_default();
        if !text.iter().any(|c| matches!(c, b'$' | b'@' | b'\\')) {
            return self.term("THING", end);
        }
        self.force("SUBLEXEND");
        self.variables_in(from, to);
        self.force("THING");
        self.force("SUBLEXSTART");
        self.term("FUNC", end)
    }

    /// The tokens for the variables in a string or pattern, except for the text before the first one.
    pub(super) fn variables_in(&mut self, from: usize, to: usize) {
        let mut found = Vec::new();
        let mut i = from;
        while i < to {
            let (c, next) = (self.peek(i), self.peek(i + 1));
            if c == b'\\' {
                i += 2;
                continue;
            }
            if !matches!(c, b'$' | b'@') || !(is_word_start(next) || next == b'{' && is_word_start(self.peek(i + 2))) {
                i += 1;
                continue;
            }
            let in_braces = next == b'{';
            let start = i + 1 + usize::from(in_braces);
            let name_end = self.word_end(start, true);
            let name = normal_name(&self.src[start..name_end]).to_vec();
            i = name_end + usize::from(in_braces && self.peek(name_end) == b'}');
            let mut tokens = vec!["ADDOP", sigil_token(c), "PRIVATEREF"];
            let mut sigil = c;
            // (in $$x[0] the subscript belongs to $$x)
            let mut is_first = !(i > from && self.peek(start - 2) == b'$' && !in_braces);
            loop {
                let arrow = self.src[i..].starts_with(b"->") && matches!(self.peek(i + 2), b'[' | b'{');
                let at = if arrow { i + 2 } else { i };
                let (open, close) = match self.peek(at) {
                    b'[' if is_word(self.peek(at + 1)) || matches!(self.peek(at + 1), b'$' | b'-') => (b'[', b']'),
                    b'{' => (b'{', b'}'),
                    _ => break,
                };
                let Some(n) = self.src[at..to].iter().position(|c| *c == close) else { break };
                if arrow {
                    tokens.push("ARROW");
                } else if is_first {
                    sigil = if open == b'[' { b'@' } else { b'%' };
                }
                is_first = false;
                tokens.extend(if open == b'[' { &["[", "THING", "]"][..] } else { &["{", "THING", ";", "}"][..] });
                i = at + n + 1;
            }
            found.extend(tokens.into_iter().map(|t| (t, (t == "PRIVATEREF").then(|| (sigil, name.clone())))));
            found.extend([("ADDOP", None), ("THING", None)]);
        }
        self.forced.extend(found.into_iter().rev());
    }
}
