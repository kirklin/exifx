// SPDX-License-Identifier: GPL-3.0-or-later
//! Variables and escapes in strings and regular expressions.

use super::lex::{char_string, is_word, is_word_start, name_end, Quoted};
use super::{Note, Parser, Result};
use crate::perl::ast::{Expr, Func, Pattern};
use crate::perl::features::Feature;
use crate::perl::symtab;
use crate::perl::unicode::names;
use crate::perl::utf8::{decode_char, not_allowed_message, MAX_CHAR};
use crate::perl::warnings::HINT_LOCALE;
use crate::perl::{PStr, Sv};
use std::cell::{OnceCell, RefCell};
use std::sync::LazyLock;

/// The kind of text around a variable, which decides what belongs to the variable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Within {
    Code,
    String,
    /// The second part of `s///`: a string that can have references such as `\1`.
    Replacement,
    Pattern,
}

/// A character as it is in messages.
fn shown(c: u8) -> String {
    match c {
        b'\\' => "\\\\".into(),
        b' ' | b'!'..=b'~' => char::from(c).into(),
        _ => format!("\\x{{{c:02x}}}"),
    }
}

/// Part of a string to which a function such as `\U` applies.
struct Section {
    func: Option<Func>,
    parts: Vec<Expr>,
    /// Characters after the last variable.
    text: Vec<u64>,
    /// This text is a string of characters, even if all of them fit into bytes.
    utf8: bool,
}

impl Section {
    fn new(func: Option<Func>) -> Section {
        Section { func, parts: Vec::new(), text: Vec::new(), utf8: false }
    }

    fn push(&mut self, e: Expr) {
        self.flush();
        self.parts.push(e);
    }

    fn flush(&mut self) {
        if !self.text.is_empty() {
            let text = if self.utf8 { PStr::from_chars(self.text.drain(..)) } else { char_string(&self.text) };
            self.parts.push(Expr::Const(Sv::Str(text)));
            self.text.clear();
        }
        self.utf8 = false;
    }

    fn finish(mut self) -> Expr {
        self.flush();
        let e = match &self.parts[..] {
            [] => Expr::Const(Sv::Str(PStr::EMPTY)),
            [Expr::Const(_)] => self.parts.remove(0),
            _ => Expr::Interp(self.parts),
        };
        match self.func {
            Some(f) => Expr::Func(f, vec![e]),
            None => e,
        }
    }
}

impl Parser<'_> {
    /// The value of a string with variables and escapes.
    pub(super) fn interpolate(&mut self, q: Quoted) -> Result<Expr> {
        if !q.text.iter().any(|c| matches!(c, b'$' | b'@' | b'\\')) {
            return Ok(Expr::Const(Sv::Str(q.text)));
        }
        self.sections(q, Within::String, false)
    }

    /// Replace variables and escapes in the replacement of a substitution.
    pub(super) fn replacement(&mut self, q: Quoted) -> Result<Expr> {
        self.sections(q, Within::Replacement, false)
    }

    /// Make a pattern from its source and all of its modifiers.
    pub(super) fn pattern(&mut self, q: Quoted, modifiers: &str) -> Result<Pattern> {
        let modifiers = &self.with_pragmas(modifiers)[..];
        let has_vars = q.open != b'\'' && q.text.iter().any(|c| matches!(c, b'$' | b'@' | b'\\'));
        let src = if has_vars {
            self.sections(q, Within::Pattern, modifiers.contains('x'))?
        } else {
            Expr::Const(Sv::Str(q.text))
        };
        Ok(Pattern {
            constant: matches!(src, Expr::Const(_)),
            src,
            from_slashes: true,
            flags: pattern_flags(modifiers),
            compiled: OnceCell::new(),
            last: RefCell::new(None),
        })
    }

    /// The modifiers of a pattern, after those that pragmas add to all of them.
    fn with_pragmas(&self, modifiers: &str) -> String {
        let mut all = String::new();
        if self.features.has(Feature::UnicodeStrings) {
            all.push('u');
        }
        if self.warnings.has_hint(HINT_LOCALE) {
            all.push('l');
        }
        // `use re '/x'`
        let number = |name| self.warnings.hint_value(name).map(|v| v.to_int());
        if let Some(flags) = number("reflags") {
            let letters = ["m", "s", "i", "x", "xx", "n", "p"].iter().enumerate();
            all.extend(letters.filter(|(i, _)| flags >> i & 1 != 0).map(|(_, c)| *c));
        }
        if let Some(charset) = number("reflags_charset") {
            all.push_str(["d", "l", "u", "a", "aa"].get(charset as usize).unwrap_or(&""));
        }
        // (the letters for the character set replace the others)
        if modifiers.contains(['a', 'l', 'u', 'd']) {
            all.retain(|c| !matches!(c, 'a' | 'l' | 'u' | 'd'));
        }
        all + modifiers
    }

    fn sections(&mut self, q: Quoted, within: Within, extended: bool) -> Result<Expr> {
        let outer = self.enter(q.text, q.line);
        let old = std::mem::replace(&mut self.within, within);
        let was_pattern = std::mem::replace(&mut self.in_pattern, within == Within::Pattern);
        let had_brackets = std::mem::take(&mut self.has_brackets);
        let since = self.notes.len();
        let statement_line = self.statement_line;
        let r = self.string_parts(within, extended);
        self.statement_line = statement_line;
        let is_error = |n: &Note| matches!(n, Note::Error(_) | Note::Unknown { .. });
        if self.has_brackets && self.notes[since..].iter().any(is_error) {
            self.notes.push(Note::GiveUp { since });
        }
        self.has_brackets = had_brackets;
        self.within = old;
        self.in_pattern = was_pattern;
        self.leave(outer);
        r
    }

    fn string_parts(&mut self, within: Within, extended: bool) -> Result<Expr> {
        let mut stack = vec![Section::new(None)];
        let mut in_class = false;
        while !self.eof() {
            let c = self.peek();
            let var = match c {
                b'\\' => {
                    self.escape(&mut stack, within)?;
                    continue;
                }
                b'$' => self.string_scalar(within)?,
                b'@' => self.string_array(within)?,
                _ => None,
            };
            let top = last(&mut stack);
            if let Some(e) = var {
                top.push(e);
                continue;
            }
            if within == Within::Pattern && !in_class {
                // variables aren't replaced in comments
                let comment = match c {
                    b'(' if self.rest().starts_with(b"(?#") => Some(b')'),
                    b'#' if extended => Some(b'\n'),
                    _ => None,
                };
                if let Some(end) = comment {
                    let n = self.rest().iter().position(|&c| c == end).unwrap_or(self.rest().len());
                    let end = self.pos + n;
                    while self.pos < end {
                        let c = self.read_char();
                        let top = last(&mut stack);
                        top.utf8 |= c.1;
                        top.text.push(c.0);
                    }
                    continue;
                }
            }
            match c {
                b'[' => in_class = true,
                b']' => in_class = false,
                _ => {}
            }
            let c = self.read_char();
            let top = last(&mut stack);
            top.utf8 |= c.1;
            top.text.push(c.0);
        }
        while stack.len() > 1 {
            close_section(&mut stack);
        }
        Ok(stack.remove(0).finish())
    }

    /// Something that starts with a backslash.
    fn escape(&mut self, stack: &mut Vec<Section>, within: Within) -> Result<()> {
        let c = self.peek_at(1);
        // functions that apply to the following text
        let func = match c {
            b'L' => Some(Func::Lc),
            b'U' => Some(Func::Uc),
            b'Q' => Some(Func::Quotemeta),
            b'F' => Some(Func::Fc),
            b'l' => Some(Func::Lcfirst),
            b'u' => Some(Func::Ucfirst),
            _ => None,
        };
        if let Some(f) = func {
            self.pos += 2;
            let changes_case = |f: Func| matches!(f, Func::Lc | Func::Uc | Func::Fc);
            // "\L\u" is the same as "\u\L"
            let swapped = match (f, self.peek(), self.peek_at(1)) {
                (Func::Lc, b'\\', b'u') => Some(Func::Ucfirst),
                (Func::Uc, b'\\', b'l') => Some(Func::Lcfirst),
                _ => None,
            };
            if changes_case(f) && stack.iter().any(|s| s.func.is_some_and(changes_case)) {
                // these replace each other
                while let Some(f) = last(stack).func {
                    close_section(stack);
                    if changes_case(f) {
                        break;
                    }
                }
            }
            if let Some(first) = swapped {
                self.pos += 2;
                stack.push(Section::new(Some(first)));
            }
            stack.push(Section::new(Some(f)));
            return Ok(());
        }
        if c == b'E' {
            self.pos += 2;
            let mut is_used = false;
            while let (false, Some(f)) = (is_used, last(stack).func) {
                close_section(stack);
                is_used = !matches!(f, Func::Lcfirst | Func::Ucfirst);
            }
            if !is_used {
                self.warning("Useless use of \\E");
            }
            return Ok(());
        }
        if within == Within::Replacement && matches!(c, b'1'..=b'9') && !self.peek_at(2).is_ascii_digit() {
            // `\1` is another way to write `$1`
            let n = char::from(c);
            self.warning(format!("\\{n} better written as ${n}"));
            let var = self.dollar()?;
            last(stack).push(var);
            return Ok(());
        }
        if within == Within::Pattern {
            if c == b'N' && self.peek_at(2) == b'{' && !matches!(self.peek_at(3), b'0'..=b'9' | b',') {
                // names are looked up here
                self.pos += 2;
                let is_code = self.rest().starts_with(b"{U+");
                let start = self.pos;
                let chars = self.named_chars()?;
                let text = if is_code {
                    self.src[start..self.pos].to_vec()
                } else {
                    let codes: Vec<String> = chars.iter().map(|c| format!("{c:X}")).collect();
                    format!("{{U+{}}}", codes.join(".")).into_bytes()
                };
                last(stack).text.extend(b"\\N".iter().chain(&text).map(|c| u64::from(*c)));
                return Ok(());
            }
            // the regular expression engine takes care of all others
            self.pos += 1;
            let top = last(stack);
            top.text.push(u64::from(b'\\'));
            if !self.eof() {
                let c = self.read_char();
                let top = last(stack);
                top.utf8 |= c.1;
                top.text.push(c.0);
            }
            return Ok(());
        }
        self.pos += 1;
        if self.eof() {
            last(stack).text.push(u64::from(b'\\'));
        } else if self.rest().starts_with(b"N{") {
            self.pos += 1;
            let chars = self.named_chars()?;
            let top = last(stack);
            top.text.extend(chars);
            top.utf8 = true;
        } else if self.peek() >= 0x80 {
            let c = self.read_char();
            let top = last(stack);
            top.utf8 |= c.1;
            top.text.push(c.0);
        } else {
            let n = self.escaped_char()?;
            last(stack).text.push(n);
        }
        Ok(())
    }

    /// The next character of a string, and whether it is one that has several bytes in the source.
    fn read_char(&mut self) -> (u64, bool) {
        let c = self.peek();
        if c >= 0x80 && self.src.is_utf8() {
            if let (Some(c), len) = decode_char(self.rest()) {
                self.pos += len;
                return (c, true);
            }
        }
        self.pos += 1;
        (u64::from(c), false)
    }

    /// Give the warnings about escapes in a list of characters for `tr///`.
    pub(super) fn check_escapes(&mut self, q: &Quoted) -> Result<()> {
        if q.open == b'\'' {
            return Ok(());
        }
        let outer = self.enter(q.text.clone(), q.line);
        while !self.eof() {
            let is_escape = self.peek() == b'\\';
            self.pos += 1;
            if is_escape && !self.eof() {
                self.escaped_char()?;
            }
        }
        self.leave(outer);
        Ok(())
    }

    /// Code of the character given by an escape in a string. The position is after the backslash.
    fn escaped_char(&mut self) -> Result<u64> {
        let c = self.peek();
        self.pos += 1;
        Ok(match c {
            b'n' => 10,
            b't' => 9,
            b'r' => 13,
            b'f' => 12,
            b'b' => 8,
            b'a' => 7,
            b'e' => 27,
            b'0'..=b'7' => {
                self.pos -= 1;
                self.digits(8, 3)
            }
            b'o' if self.peek() == b'{' => self.braced_code('o')?,
            b'o' => return Err(self.error("Missing braces on \\o{}")),
            b'x' if self.peek() == b'{' => self.braced_code('x')?,
            b'x' => self.digits(16, 2),
            b'c' => self.control_char()?,
            // (`tr` replaces single characters)
            b'N' if self.peek() == b'{' => match self.named_chars()?[..] {
                [c] => c,
                _ => return Err(self.error("\\N{} here is restricted to one character")),
            },
            b'N' => return Err(self.error("Missing braces on \\N{}")),
            c => {
                if c.is_ascii_alphanumeric() {
                    self.warning(format!("Unrecognized escape \\{} passed through", char::from(c)));
                }
                u64::from(c)
            }
        })
    }

    /// An error after which Perl doesn't look at the rest of the code.
    fn give_up(&mut self, msg: &str) {
        let e = self.error(msg);
        let since = self.notes.len();
        self.notes.push(Note::Error(e.text.into()));
        self.notes.push(Note::GiveUp { since });
    }

    /// `\cA`: the position is after the letter `c`.
    fn control_char(&mut self) -> Result<u64> {
        if self.eof() {
            self.give_up("Missing control char name in \\c");
            return Ok(0);
        }
        let c = self.peek();
        if !(b' '..=b'~').contains(&c) {
            return Err(self.error("Character following \"\\c\" must be printable ASCII"));
        }
        self.pos += 1;
        if c == b'{' {
            self.give_up("Use \";\" instead of \"\\c{\"");
            return Ok(0);
        }
        let code = c.to_ascii_uppercase() ^ 64;
        if (b' '..=b'~').contains(&code) {
            let slash = if code.is_ascii_alphanumeric() { "" } else { "\\" };
            let (c, code) = (char::from(c), char::from(code));
            self.warning(format!("\"\\c{c}\" is more clearly written simply as \"{slash}{code}\""));
        }
        Ok(u64::from(code))
    }

    /// `\N{U+263A}` or `\N{WHITE SMILING FACE}`: the position is at the opening brace. A few names stand for more
    /// than one character.
    fn named_chars(&mut self) -> Result<Vec<u64>> {
        let Some(n) = self.rest().iter().position(|&c| c == b'}') else {
            self.give_up("Missing right brace on \\N{}");
            self.pos = self.src.len();
            return Ok(vec![0]);
        };
        let name = String::from_utf8_lossy(&self.rest()[1..n]).into_owned();
        let Some(digits) = name.strip_prefix("U+") else {
            // (`use charnames` installs a function for this)
            let chars = match self.warnings.hint_value("charnames") {
                Some(Sv::Code(code)) => {
                    let found = self.run_with(&code, vec![Sv::str(&name)])?.pop().unwrap_or_default();
                    found.defined().map(|v| v.to_pstr().chars().collect())
                }
                _ => names::lookup(name.as_bytes()).map(|c| c.into_iter().map(u64::from).collect()),
            };
            let Some(chars) = chars else {
                return Err(self.error(&format!("Unknown charname '{name}'")));
            };
            self.pos += n + 1;
            return Ok(chars);
        };
        let digits = digits.replace('_', "");
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(self.error("Invalid hexadecimal number in \\N{U+...}"));
        }
        let code = u64::from_str_radix(&digits, 16).ok();
        if code.is_none_or(|c| c > u64::from(u32::MAX)) {
            self.warning("Hexadecimal number > 0xffffffff non-portable");
        }
        self.pos += n + 1;
        self.allowed_code(code, &digits, 16).map(|c| vec![c])
    }

    /// A number without braces, such as `\101` or `\x41`.
    fn digits(&mut self, radix: u32, max: usize) -> u64 {
        let (start, mut n) = (self.pos, 0);
        while self.pos < start + max {
            let Some(d) = (self.peek() as char).to_digit(radix) else { break };
            n = n * u64::from(radix) + u64::from(d);
            self.pos += 1;
        }
        let is_short = self.pos < start + max && !self.eof();
        if is_short && (radix == 16 || self.peek().is_ascii_digit()) {
            let bad = shown(self.peek());
            let digits = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
            let (kind, sign) = if radix == 16 { ("hex", 'x') } else { ("octal", '0') };
            self.ends_early(kind, sign, &format!("{digits:0>2}{bad}"));
        }
        n
    }

    /// Warn about the character at the current position, which ends a number.
    fn ends_early(&mut self, kind: &str, sign: char, meaning: &str) {
        let c = self.peek();
        let quote = if c == b' ' || c.is_ascii_graphic() { "'" } else { "" };
        let c = shown(c);
        self.warning(format!(
            "Non-{kind} character {quote}{c}{quote} terminates \\{sign} early.  Resolved as \"\\{sign}{meaning}\""
        ));
    }

    /// `\x{263a}` or `\o{101}`: the position is at the opening brace.
    fn braced_code(&mut self, letter: char) -> Result<u64> {
        let radix = if letter == 'x' { 16 } else { 8 };
        let Some(n) = self.rest().iter().position(|&c| c == b'}') else {
            return Err(self.error(&format!("Missing right brace on \\{letter}{{}}")));
        };
        if radix == 8 && self.rest()[1..n].iter().all(|&c| c == b' ') {
            return Err(self.error("Empty \\o{}"));
        }
        let end = self.pos + n + 1;
        // (blanks are only allowed around the number)
        let blanks = |text: &[u8]| text.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
        self.pos += 1 + blanks(&self.rest()[1..n]);
        let mut code = Some(0u64);
        let mut digits = String::new();
        while self.pos + 1 < end {
            let c = char::from(self.peek());
            if let Some(d) = c.to_digit(radix) {
                digits.push(c);
                code = code.and_then(|n| n.checked_mul(radix.into())?.checked_add(d.into()));
            } else if self.pos + blanks(self.rest()) + 1 >= end {
                break;
            } else if c != '_' {
                match radix {
                    16 => self.ends_early("hex", 'x', &format!("{{{digits:0>2}}}")),
                    _ => self.ends_early("octal", 'o', &format!("{{{digits:0>3}}}")),
                }
                break;
            }
            self.pos += 1;
        }
        self.pos = end;
        if code.is_none() {
            self.warning(match radix {
                16 => "Hexadecimal number > 0xffffffff non-portable",
                _ => "Octal number > 037777777777 non-portable",
            });
        }
        self.allowed_code(code, &digits, radix)
    }

    /// Check the code of a character, which is `None` if it is larger than any number.
    fn allowed_code(&mut self, code: Option<u64>, digits: &str, radix: u32) -> Result<u64> {
        let Some(code) = code.filter(|n| *n <= MAX_CHAR) else {
            return Err(self.error(&not_allowed_message(digits, radix)));
        };
        if code > 0x7fff_ffff {
            self.warning(format!(
                "Code point 0x{code:X} is not Unicode, requires a Perl extension, and so is not portable"
            ));
        }
        Ok(code)
    }

    /// A variable that starts with `$`, or `None` if this is just a dollar sign.
    fn string_scalar(&mut self, within: Within) -> Result<Option<Expr>> {
        let next = self.peek_at(1);
        let last = self.pos + 1 >= self.src.len();
        if within == Within::Pattern && (last || matches!(next, b'(' | b')' | b'|' | b' ' | b'\r' | b'\n' | b'\t')) {
            return Ok(None); // end of the text
        }
        if last {
            self.mark();
            return Err(self.fatal("Final $ should be \\$ or $name"));
        }
        let e = self.dollar()?;
        // (`$x->@*`)
        let is_list = matches!(e, Expr::Array(_) | Expr::Slice(_) | Expr::KeySlice(_));
        Ok(Some(if is_list { Expr::Join(Box::new(e)) } else { e }))
    }

    /// An array that starts with `@`, or `None` if this is just an "at" sign.
    fn string_array(&mut self, within: Within) -> Result<Option<Expr>> {
        let next = self.peek_at(1);
        let is_array = is_word(next)
            || next == b':' && self.peek_at(2) == b':'
            || matches!(next, b'{' | b'$')
            || within != Within::Pattern && matches!(next, b'-' | b'+');
        if !is_array {
            return Ok(None);
        }
        Ok(Some(Expr::Join(Box::new(self.at_sign()?))))
    }

    /// Does the `[` or `{` at the current position belong to the variable before it?
    pub(super) fn is_subscript(&mut self) -> bool {
        match self.within {
            Within::Code => true,
            Within::String | Within::Replacement => true,
            Within::Pattern if self.peek() == b'{' => !is_quantifier(self.rest()),
            Within::Pattern => self.is_index_in_pattern(),
        }
    }

    /// Guess whether brackets after a variable in a pattern are a subscript or a character
    /// class, weighing the evidence in the same way as Perl does.
    fn is_index_in_pattern(&mut self) -> bool {
        let s = &self.src[self.pos + 1..];
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        if matches!(at(0), b']' | b'^') {
            return false;
        }
        let Some(end) = s.iter().position(|&c| c == b']') else { return true };
        let mut weight = 2i32;
        if at(0) == b'$' {
            weight -= 3;
        } else if at(0).is_ascii_digit() {
            if at(1) == b']' {
                weight -= 100;
            } else if at(1).is_ascii_digit() && at(2) == b']' {
                weight -= 10;
            }
        }
        let mut seen = [0i32; 256];
        let mut c = 255u8;
        let mut i = 0;
        while i < end {
            let before = c;
            c = at(i);
            match c {
                b'@' | b'&' | b'$' => {
                    weight -= seen[usize::from(c)] * 10;
                    if is_word(at(i + 1)) {
                        let name = &s[i + 1..name_end(s, i + 1, true)];
                        let known = symtab::find(&self.qualify(name)).is_some();
                        weight -= if name.len() > 1 && known { 100 } else { 10 };
                    } else if c == b'$' && b"[#!%*<>()-=".contains(&at(i + 1)) && b"])} =".contains(&at(i + 2)) {
                        weight -= 10;
                    }
                }
                b'\\' => {
                    c = 254;
                    match at(i + 1) {
                        0 => weight += 100,
                        b'w' | b'd' | b's' | b']' => weight += 100,
                        _ if seen[usize::from(b'\'')] > 0 || seen[usize::from(b'"')] > 0 => weight += 1,
                        n if b"rnftbxcav".contains(&n) => weight += 40,
                        n if n.is_ascii_digit() => {
                            weight += 40;
                            while at(i + 1).is_ascii_digit() {
                                i += 1;
                            }
                        }
                        _ => {}
                    }
                }
                b'-' => {
                    let next = at(i + 1);
                    if next == b'\\' {
                        weight += 50;
                    }
                    if b"aA01! ".contains(&before) {
                        weight += 30;
                    }
                    if b"zZ79~".contains(&next) {
                        weight += 30;
                    }
                    if before == 255 && (next.is_ascii_digit() || next == b'$') {
                        weight -= 5; // cope with negative subscript
                    }
                }
                _ => {
                    let word = is_word_start(c) && at(i + 1).is_ascii_alphabetic();
                    if !is_word(before) && !matches!(before, b'$' | b'@' | b'&') && word {
                        let mut e = i;
                        while at(e).is_ascii_alphabetic() {
                            e += 1;
                        }
                        if Func::find(&s[i..e]).is_some() {
                            weight -= 150;
                        }
                        i = e;
                    }
                    if c == before.wrapping_add(1) {
                        weight += 5;
                    }
                    weight -= seen[usize::from(c)];
                }
            }
            seen[usize::from(c)] += 1;
            i += 1;
        }
        weight < 0
    }
}

fn last(stack: &mut [Section]) -> &mut Section {
    stack.last_mut().expect("the first section is never closed")
}

/// End the innermost section.
fn close_section(stack: &mut Vec<Section>) {
    if stack.len() > 1 {
        if let Some(s) = stack.pop() {
            let e = s.finish();
            last(stack).push(e);
        }
    }
}

/// Is this the start of a quantifier (`{2}`, `{2,}` or `{2,5}`)?
fn is_quantifier(s: &[u8]) -> bool {
    let digits = |i: usize| i + s[i.min(s.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut i = digits(1);
    if i == 1 {
        return false;
    }
    if s.get(i) == Some(&b',') {
        i = digits(i + 1);
    }
    s.get(i) == Some(&b'}')
}

/// The modifiers that are passed on to the regular expression engine.
fn pattern_flags(modifiers: &str) -> &'static str {
    const LETTERS: [char; 6] = ['i', 'm', 's', 'n', 'p', 'x'];
    const CHARSETS: [&str; 5] = ["", "l", "u", "a", "aa"];
    /// All combinations. The number of one has a bit for each letter, and the character set after them.
    static ALL: LazyLock<Vec<String>> = LazyLock::new(|| {
        let letters = |n: usize| LETTERS.iter().enumerate().filter(move |(i, _)| n >> i & 1 != 0).map(|(_, c)| *c);
        let extended = ["", "x"];
        let sets = CHARSETS.iter().flat_map(|charset| extended.map(|x| [*charset, x]));
        sets.flat_map(|[charset, x]| (0..64).map(move |n| letters(n).chain(x.chars()).chain(charset.chars()).collect()))
            .collect()
    });
    let mut number = 0;
    for (i, c) in LETTERS.iter().enumerate() {
        number |= usize::from(modifiers.contains(*c)) << i;
    }
    // (the last one counts)
    let charset = match modifiers.rsplit(|c| !matches!(c, 'a' | 'l' | 'u' | 'd')).find(|c| !c.is_empty()) {
        Some(c) if c.ends_with('l') => 1,
        Some(c) if c.ends_with('u') => 2,
        Some(c) if c.ends_with('a') => if modifiers.matches('a').count() > 1 { 4 } else { 3 },
        _ => 0,
    };
    let is_twice = modifiers.matches('x').count() > 1;
    ALL.get(number | (usize::from(is_twice) | charset << 1) << 6).map_or("", String::as_str)
}

#[cfg(test)]
mod tests {
    use crate::engine::ExifTool;
    use crate::perl::collect_warnings;
    use crate::perl::eval::{compile_cached, run, Vars};

    /// The result of code with `$_ = "ab8"`, and all warnings without the position.
    fn eval(code: &str) -> (String, Vec<String>) {
        let (value, warnings) = collect_warnings(|| {
            let prog = compile_cached(&format!("no warnings 'uninitialized'; $_ = 'ab8'; {code}").as_str().into());
            run(&mut ExifTool::new(), &prog.unwrap(), &mut Vars::new()).unwrap()
        });
        let text = |w: &crate::perl::PStr| w.to_text().split(" at (eval ").next().unwrap_or_default().to_string();
        (value.to_pstr().to_text().into_owned(), warnings.iter().map(text).collect())
    }

    #[test]
    fn unusual_escapes() {
        // code, its result and the warnings of Perl
        let cases: &[(&str, &str, &[&str])] = &[
            (r#""\_\-\.""#, "_-.", &[]),
            (r#""\d\y""#, "dy", &[r"Unrecognized escape \d passed through", r"Unrecognized escape \y passed through"]),
            (r#""\89""#, "89", &[r"Unrecognized escape \8 passed through"]),
            (r#""\18""#, "\x018", &[r#"Non-octal character '8' terminates \0 early.  Resolved as "\0018""#]),
            (r#""\1789""#, "\x0f89", &[r#"Non-octal character '8' terminates \0 early.  Resolved as "\0178""#]),
            (r#""\1238\1a""#, "S8\x01a", &[]),
            (r#""\x1g""#, "\x01g", &[r#"Non-hex character 'g' terminates \x early.  Resolved as "\x01g""#]),
            (r#""\x \x""#, "\0 \0", &[r#"Non-hex character ' ' terminates \x early.  Resolved as "\x00 ""#]),
            (r#""\x{1g}""#, "\x01", &[r#"Non-hex character 'g' terminates \x early.  Resolved as "\x{01}""#]),
            (r#""\o{18}""#, "\x01", &[r#"Non-octal character '8' terminates \o early.  Resolved as "\o{001}""#]),
            (r#""\x{4_1 }""#, "A", &[]),
            (r#""\Ua\Eb\E""#, "Ab", &[r"Useless use of \E"]),
            (r#""\u\La\Eb\ua\E""#, "AbA", &[r"Useless use of \E"]),
            (r"s/a/\y/; $_", "yb8", &[r"Unrecognized escape \y passed through"]),
            (r"tr/b\-\d//d; $_", "a8", &[r"Unrecognized escape \d passed through"]),
            (r#""\N{U+41}\N{U+4_2}\x{ 43 }""#, "ABC", &[]),
            (r#""\x{4 1}""#, "\x04", &[r#"Non-hex character ' ' terminates \x early.  Resolved as "\x{04}""#]),
            (r#""\c'\cA""#, "g\x01", &[r#""\c'" is more clearly written simply as "g""#]),
            (r#""\c;""#, "{", &[r#""\c;" is more clearly written simply as "\{""#]),
        ];
        for (code, value, warnings) in cases {
            assert_eq!(eval(code), (value.to_string(), warnings.iter().map(|w| w.to_string()).collect()), "{code}");
        }
    }

    #[test]
    fn invalid_escapes() {
        let cases = [
            (r#""\N""#, r"Missing braces on \N{}"),
            (r#""\N{}""#, r"Unknown charname ''"),
            (r#""\N{U+x}""#, r"Invalid hexadecimal number in \N{U+...}"),
            (r#""\o""#, r"Missing braces on \o{}"),
            (r#""\o{}""#, r"Empty \o{}"),
            (r#""\x{41""#, r"Missing right brace on \x{}"),
            (
                r#""\x{8000000000000000}""#,
                "Use of code point 0x8000000000000000 is not allowed; the permissible max is 0x7FFFFFFFFFFFFFFF",
            ),
        ];
        for (code, message) in cases {
            let e = compile_cached(&code.into()).err().unwrap_or_default();
            assert!(e.to_text().starts_with(&format!("{message} at (eval ")), "{code}: {e}");
            assert!(e.ends_with(b" line 1, within string\n"), "{code}: {e}");
        }
    }

    #[test]
    fn references_in_replacements() {
        let cases: &[(&str, &str, &[&str])] = &[
            (r"s/(a)(b)/\2\1/; $_", "ba8", &[r"\2 better written as $2", r"\1 better written as $1"]),
            (r"s/(a)/\1_\u\1/; $_", "a_Ab8", &[r"\1 better written as $1", r"\1 better written as $1"]),
            (r"s/(a)/\10/; $_", "\x08b8", &[]),
            (r"s/(a)/\\1/; $_", "\\1b8", &[]),
            (r"s'(a)'\1'; $_", "\\1b8", &[]),
            (r#"s/(a)/"\1"/e; $_"#, "\x01b8", &[]),
            (r"s/(a)/ref \1/e; $_", "SCALARb8", &[r"Can't use \1 to mean $1 in expression"]),
            (r"s,(a),\1\1,; s;b;c;; $_", "aac8", &[r"\1 better written as $1", r"\1 better written as $1"]),
        ];
        for (code, value, warnings) in cases {
            assert_eq!(eval(code), (value.to_string(), warnings.iter().map(|w| w.to_string()).collect()), "{code}");
        }
    }
    #[test]
    fn comparisons_next_to_bitwise_operators() {
        let warnings = |code: &str| eval(&format!("our ($x, $y); {code}")).1;
        for code in ["$x > 5 & $y", "1 & $x != 5", "($x > 5) & $x < 9", "not $x == 5 & 1", "$x <=> 1 & 1"] {
            assert_eq!(warnings(code), ["Possible precedence problem on bitwise & operator"], "{code}");
        }
        for code in ["($x > 5) & ($x < 9)", "$x & 4 == 4", "$x & ($y == 4)", "$x eq 5 & 1", "$x & 4"] {
            assert_eq!(warnings(code), [""; 0], "{code}");
        }
    }

    #[test]
    fn unknown_characters() {
        let error = |code: &str| {
            let message = compile_cached(&code.into()).err().unwrap_or_default().to_text().into_owned();
            message.split(" at (eval ").next().map(String::from)
        };
        let text = r"Unrecognized character \xE2; marked by <-- HERE after $make eq <-- HERE near column 10";
        assert_eq!(error("$make eq \u{201c}Canon\u{201d}").as_deref(), Some(text));
        assert_eq!(eval("'\u{201c}'").1, [""; 0]);
    }
}
