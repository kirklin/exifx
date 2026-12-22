// SPDX-License-Identifier: GPL-3.0-or-later
//! Tokens for words: keywords, functions, and names that can be anything.

use super::{Expect, Message, Result, Tokens};
use crate::perl::ast::{Func, FuncKind};
use crate::perl::parser::lex::{is_space, is_word_start, normal_name};

impl Tokens<'_> {
    pub(super) fn word(&mut self, i: usize) -> Result<&'static str> {
        self.at = i;
        let end = self.word_end(i, false);
        let word = self.src[i..end].to_vec();
        let takes_any = matches!(&word[..], b"q" | b"qq" | b"qw" | b"qr" | b"qx" | b"m" | b"s" | b"tr" | b"y");
        if !takes_any && self.src[end..].starts_with(b"::") && word != b"CORE" {
            return self.bareword(i, end);
        }
        if self.is_key(end) {
            return self.term("BAREWORD", end);
        }
        if !takes_any && self.expect == Expect::Statement {
            let mut colon = end;
            while is_space(self.peek(colon)) {
                colon += 1;
            }
            if self.peek(colon) == b':' && self.peek(colon + 1) != b':' {
                return self.token("LABEL", colon + 1);
            }
        }
        let is_operator = self.expect == Expect::Operator;
        match &word[..] {
            b"my" | b"our" | b"state" => self.declaration(&word, end),
            b"sub" => self.sub(end),
            b"if" => self.operator("IF", end),
            b"unless" => self.operator("UNLESS", end),
            b"while" => self.operator("WHILE", end),
            b"until" => self.operator("UNTIL", end),
            b"elsif" => self.operator("ELSIF", end),
            b"else" => self.token_before("ELSE", end, Expect::Block),
            b"for" | b"foreach" => {
                let next = self.space(end);
                if self.expect == Expect::Statement && is_word_start(self.peek(next)) {
                    let mut p = next;
                    for word in [&b"my"[..], b"our", b"state"] {
                        if self.word_end(p, false) == p + word.len() && self.src[p..].starts_with(word) {
                            p = self.space(p + word.len());
                        }
                    }
                    if is_word_start(self.peek(p)) {
                        p = self.word_end(p, true);
                        p = self.space(p);
                    }
                    if !matches!(self.peek(p), b'$' | b'\\') {
                        return Err(self.fatal("Missing $ on loop variable"));
                    }
                }
                self.operator("FOR", next)
            }
            b"and" => self.operator("ANDOP", end),
            b"or" | b"xor" => self.operator("OROP", end),
            b"x" if is_operator => self.operator("MULOP", end),
            b"eq" | b"ne" => self.operator("CHEQOP", end),
            b"cmp" => self.operator("NCEQOP", end),
            b"lt" | b"gt" | b"le" | b"ge" => self.operator("CHRELOP", end),
            b"not" => {
                let next = self.space(end);
                if self.peek(next) == b'(' { self.operator("FUNC1", next) } else { self.operator("NOTOP", next) }
            }
            b"local" => self.operator("LOCAL", end),
            b"package" => {
                let end = self.force_word(end, "BAREWORD", false, true);
                let end = self.space(end);
                let end = self.force_version(end);
                self.token_before("PACKAGE", end, Expect::Block)
            }
            b"use" | b"no" => {
                self.use_at = i;
                if self.expect != Expect::Statement {
                    let text = format!("\"{}\" not allowed in expression", String::from_utf8_lossy(&word));
                    self.error(&text, None)?;
                }
                let next = self.space(end);
                let is_version = self.peek(next).is_ascii_digit()
                    || self.peek(next) == b'v' && self.peek(next + 1).is_ascii_digit();
                let end = if is_version {
                    self.force("BAREWORD");
                    self.force_version(next)
                } else {
                    let end = self.force_word(next, "BAREWORD", false, true);
                    self.force_version(end)
                };
                self.operator("USE", end)
            }
            b"do" => {
                let next = self.space(end);
                if self.peek(next) == b'{' {
                    return self.token_before("DO", next, Expect::TermBlock);
                }
                self.operator("DO", next)
            }
            b"eval" => {
                let next = self.space(end);
                self.expect = if self.peek(next) == b'{' { Expect::TermBlock } else { Expect::Term };
                self.unary(&word, next)
            }
            b"return" => {
                self.last_function = word;
                self.token_before("LSTOP", end, Expect::Term)
            }
            b"last" | b"next" | b"redo" | b"goto" | b"dump" => {
                let before = self.forced.len();
                let end = self.force_word(end, "BAREWORD", true, false);
                let expect = if self.forced.len() > before { Expect::Operator } else { Expect::Term };
                self.token_before("LOOPEX", end, expect)
            }
            b"require" => {
                let next = self.space(end);
                let before = self.forced.len();
                let end = if self.peek(next).is_ascii_digit() {
                    self.force_version(next)
                } else {
                    self.force_word(next, "BAREWORD", true, true)
                };
                let expect = if self.forced.len() > before { Expect::Operator } else { Expect::Term };
                (self.last_unary, self.last_function) = (Some(self.old), word);
                self.space(end);
                self.token_before("REQUIRE", end, expect)
            }
            b"q" => {
                let end = self.whole_string(end)?;
                self.term("THING", end)
            }
            b"qq" | b"qx" => {
                let start = self.space(end);
                let end = self.whole_string(end)?;
                self.interpolated(start + 1, end - 1, end)
            }
            b"qw" => {
                let end = self.whole_string(end)?;
                self.term("QWLIST", end)
            }
            b"m" => self.pattern(end, "Search pattern not terminated"),
            b"qr" => self.pattern(end, "Search pattern not terminated"),
            b"s" => self.substitution(end, false),
            b"tr" | b"y" => self.substitution(end, true),
            b"continue" if self.expect == Expect::Statement => {
                let next = self.space(end);
                self.token_before("CONTINUE", next, Expect::Block)
            }
            b"print" | b"printf" | b"say" | b"grep" | b"map" | b"exec" | b"system" => {
                self.list(&word, end, Expect::Ref)
            }
            b"sort" => {
                let next = self.space(end);
                self.expect = Expect::Term;
                let end = self.force_word(next, "BAREWORD", true, true);
                self.list(&word, end, Expect::Ref)
            }
            b"__FILE__" | b"__LINE__" | b"__PACKAGE__" | b"__SUB__" => self.term("FUNC0OP", end),
            b"__END__" | b"__DATA__" => {
                // the rest isn't code
                self.src.truncate(i);
                self.len = i;
                self.src.push(b';');
                self.at = i;
                (self.old, self.older) = (self.older, self.older);
                self.next()
            }
            b"shift" | b"pop" | b"getc" | b"pos" | b"readline" | b"readlink" | b"undef" | b"umask" => {
                self.expect = Expect::TermOrDor;
                self.unary(&word, end)
            }
            b"BEGIN" | b"END" | b"INIT" | b"CHECK" | b"UNITCHECK" | b"AUTOLOAD" | b"DESTROY"
                if self.expect == Expect::Statement =>
            {
                // (without "sub")
                self.sub(i)
            }
            _ => match Func::find(&word) {
                Some(f) => match f.kind() {
                    FuncKind::List => self.list(&word, end, Expect::Term),
                    FuncKind::None => self.term("FUNC0", end),
                    FuncKind::Unary | FuncKind::Topic => {
                        self.expect = Expect::Term;
                        self.unary(&word, end)
                    }
                },
                None => self.bareword(i, end),
            },
        }
    }

    pub(super) fn unary(&mut self, word: &[u8], end: usize) -> Result<&'static str> {
        (self.last_unary, self.last_function) = (Some(self.old), word.to_vec());
        let is_call = self.peek(end) == b'(' || {
            let next = self.space(end);
            self.peek(next) == b'('
        };
        self.token(if is_call { "FUNC1" } else { "UNIOP" }, end)
    }

    pub(super) fn list(&mut self, word: &[u8], end: usize, expect: Expect) -> Result<&'static str> {
        (self.last_list, self.last_function) = (Some(self.old), word.to_vec());
        if !self.forced.is_empty() {
            return self.token("LSTOP", end);
        }
        self.expect = expect;
        let is_call = self.peek(end) == b'(' || {
            let next = self.space(end);
            self.peek(next) == b'('
        };
        self.token(if is_call { "FUNC" } else { "LSTOP" }, end)
    }

    pub(super) fn declaration(&mut self, word: &[u8], end: usize) -> Result<&'static str> {
        let word = match word {
            b"my" => "my",
            b"our" => "our",
            _ => "state",
        };
        if let Some(outer) = self.in_my {
            self.at = end;
            self.error(&format!("Can't redeclare \"{word}\" in \"{outer}\""), None)?;
        }
        self.in_my = Some(word);
        let mut next = self.space(end);
        if is_word_start(self.peek(next)) {
            let end = self.word_end(next, true);
            if &self.src[next..end] == b"sub" {
                return self.sub(end);
            }
            let class = String::from_utf8_lossy(&self.src[next..end]).into_owned();
            self.at = end;
            self.error(&format!("No such class {class}"), None)?;
            next = end;
        }
        self.operator("MY", next)
    }

    pub(super) fn sub(&mut self, end: usize) -> Result<&'static str> {
        let mut i = self.space(end);
        let is_named = is_word_start(self.peek(i)) || matches!(self.peek(i), b'\'') || self.src[i..].starts_with(b"::");
        self.sub_name.clear();
        if is_named {
            let end = self.word_end(i, true);
            self.sub_name = self.src[i..end].to_vec();
            i = self.space(end);
        }
        self.expect = if is_named { Expect::AttrBlock } else { Expect::AttrTerm };
        let has_prototype = self.peek(i) == b'(';
        if has_prototype {
            i = self.string(i).ok_or_else(|| self.fatal("Prototype not terminated"))?;
            i = self.space(i);
        }
        let c = self.peek(i);
        if !(c == b':' && self.peek(i + 1) != b':') && c != b'{' && c != b'(' {
            if !is_named {
                return Err(self.fatal("Illegal declaration of anonymous subroutine"));
            }
            if c != b';' && c != b'}' {
                let name = String::from_utf8_lossy(&self.sub_name).into_owned();
                let name = if name.contains("::") { name } else { format!("{}{name}", self.package_prefix()) };
                return Err(self.fatal(&format!("Illegal declaration of subroutine {name}")));
            }
        }
        if has_prototype {
            self.force("THING");
        }
        if !is_named {
            return self.token("ANONSUB", i);
        }
        self.force("BAREWORD");
        self.token("SUB", i)
    }

    /// (Perl leaves out the package if the name has none.)
    pub(super) fn package_prefix(&self) -> &'static str {
        ""
    }

    /// A word that isn't a keyword. `end` is the end of its first part.
    pub(super) fn bareword(&mut self, start: usize, mut end: usize) -> Result<&'static str> {
        self.at = start;
        let mut is_misplaced = false;
        if self.expect == Expect::Operator {
            if start == self.line_start {
                let line = self.line().saturating_sub(1);
                let text = format!("Semicolon seems to be missing at {} line {line}.\n", self.file);
                self.messages.push(Message::Warning(text.into_bytes()));
            } else {
                is_misplaced = true;
            }
        }
        let mut has_package = false;
        if self.peek(end) == b'\'' || self.src[end..].starts_with(b"::") {
            let full = self.word_end(start, true);
            if std::mem::take(&mut is_misplaced) {
                self.misplaced("Bareword", full);
            }
            if full == end {
                let word = String::from_utf8_lossy(&self.src[start..end]).into_owned();
                let mark = if self.peek(end) == b'\'' { "'" } else { "::" };
                if mark == "'" || !is_word_start(self.peek(start)) {
                    return Err(self.fatal(&format!("Bad name after {word}{mark}")));
                }
                end += 2;
            } else {
                end = full;
            }
            has_package = true;
        }
        if is_misplaced {
            self.misplaced("Bareword", end);
        }
        let name = normal_name(&self.src[start..end]).to_vec();
        if name.len() > 2 && name.ends_with(b"::") {
            return self.term("BAREWORD", end);
        }
        let sub = self.names.sub(&name);
        // a handle or class after a function
        let older = Some(self.older);
        if self.older < self.at && (self.last_list == older || self.last_unary == older) && self.takes_handle() {
            let is_call = self.peek(end) == b'(';
            let next = self.space(end);
            if is_word_start(self.peek(next)) || self.peek(next) == b'$' {
                if let Some(token) = self.method(&name, next, &sub) {
                    return Ok(token);
                }
            }
            let is_map = matches!(&self.last_function[..], b"map" | b"grep");
            if !is_call && (self.last_function == b"sort" || sub.is_none() && !is_map) {
                return self.token_before("BAREWORD", next, Expect::BlockAndTerm);
            }
        }
        self.expect = Expect::Operator;
        let next = self.space(end);
        if self.src[next..].starts_with(b"=>") && !has_package {
            return self.term("BAREWORD", next);
        }
        match self.peek(next) {
            b'(' => {
                self.force("BAREWORD");
                return self.token("&", next);
            }
            b'$' | b'{' if sub.is_none() => {
                (self.last_list, self.last_function) = (Some(self.old), b"method".to_vec());
                return self.token_before("METHOD", next, Expect::Block);
            }
            c if is_word_start(c) || c == b'$' => {
                if let Some(token) = self.method(&name, next, &sub) {
                    return Ok(token);
                }
            }
            _ => {}
        }
        let Some(prototype) = sub else { return self.token("BAREWORD", next) };
        (self.last_list, self.last_function) = (Some(self.old), b"sub".to_vec());
        if let Some(p) = prototype {
            let is_optional = p.starts_with(b";");
            let p = p.trim_ascii_start().strip_prefix(b";").unwrap_or(&p);
            match p {
                b"" if !is_optional => return self.term("FUNC0SUB", next),
                b"$" | b"_" | b"*" | b"+" => {
                    if is_optional {
                        self.last_unary = Some(self.old);
                    }
                    return self.operator("UNIOPSUB", next);
                }
                [b'\\', _] => return self.operator("UNIOPSUB", next),
                [b'&', ..] if self.peek(next) == b'{' => return self.token_before("LSTOPSUB", next, Expect::Block),
                _ => {}
            }
        }
        self.expect = Expect::Term;
        self.force("BAREWORD");
        self.token("NOAMP", next)
    }

    /// Does the last function have a file handle as its first argument?
    pub(super) fn takes_handle(&self) -> bool {
        self.expect == Expect::Ref
            || matches!(
                &self.last_function[..],
                b"-X" | b"open" | b"close" | b"binmode" | b"eof" | b"fileno" | b"seek" | b"tell" | b"read"
                    | b"sysread" | b"syswrite" | b"sysopen" | b"sysseek" | b"flock" | b"truncate" | b"opendir"
                    | b"readdir" | b"closedir" | b"rewinddir" | b"stat" | b"lstat" | b"getc" | b"select" | b"pipe"
                    | b"chdir"
            )
    }

    /// Two words in a row, or a word and a variable: a method call like `new Foo`?
    pub(super) fn method(&mut self, name: &[u8], next: usize, sub: &Option<Option<Vec<u8>>>) -> Option<&'static str> {
        if matches!(sub, Some(Some(p)) if p.trim_ascii_start().trim_start_matches_semicolon().starts_with(b"*")) {
            return None;
        }
        let result = |t: &Self, end: usize| if t.peek(end) == b'(' { "FUNCMETH" } else { "METHOD" };
        if self.peek(next) == b'$' {
            let is_print = matches!(&self.last_function[..], b"print" | b"say");
            if sub.is_some() || is_print || name.first().is_some_and(u8::is_ascii_uppercase) {
                return None;
            }
            let end = self.word_end(next + 1, true);
            (self.at, self.expect) = (next, Expect::Ref);
            return Some(result(self, end));
        }
        let end = self.word_end(next, true);
        let class = normal_name(&self.src[next..end]).to_vec();
        if is_keyword(&class) {
            return None;
        }
        if !class.ends_with(b"::") {
            if self.names.sub(&class).is_some() || sub.is_some() {
                return None;
            }
            let after = self.space(end);
            if self.src[after..].starts_with(b"=>") {
                return None;
            }
        }
        let end = self.space(end);
        self.expect = Expect::Term;
        self.force("BAREWORD");
        self.at = end;
        Some(result(self, end))
    }
}

trait Prototype {
    fn trim_start_matches_semicolon(&self) -> &[u8];
}

impl Prototype for [u8] {
    fn trim_start_matches_semicolon(&self) -> &[u8] {
        let n = self.iter().take_while(|c| **c == b';').count();
        &self[n..]
    }
}

/// Is this one of Perl's own words?
pub(super) fn is_keyword(word: &[u8]) -> bool {
    matches!(
        word,
        b"my" | b"our" | b"state" | b"sub" | b"if" | b"unless" | b"while" | b"until" | b"elsif" | b"else" | b"for"
            | b"foreach" | b"and" | b"or" | b"xor" | b"x" | b"eq" | b"ne" | b"lt" | b"gt" | b"le" | b"ge" | b"cmp"
            | b"not" | b"local" | b"package" | b"use" | b"no" | b"do" | b"eval" | b"return" | b"last" | b"next"
            | b"redo" | b"goto" | b"dump" | b"require" | b"q" | b"qq" | b"qx" | b"qw" | b"qr" | b"m" | b"s" | b"tr"
            | b"y" | b"continue" | b"print" | b"printf" | b"sort" | b"grep" | b"map" | b"exec" | b"system"
            | b"__FILE__" | b"__LINE__" | b"__PACKAGE__" | b"__END__" | b"__DATA__" | b"BEGIN" | b"END" | b"INIT"
            | b"CHECK" | b"UNITCHECK" | b"DESTROY" | b"AUTOLOAD" | b"format"
    ) || Func::find(word).is_some()
}
