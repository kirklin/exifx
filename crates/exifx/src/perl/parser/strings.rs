// SPDX-License-Identifier: GPL-3.0-or-later
//! Variables and escapes in strings and regular expressions.

use super::lex::{char_string, is_word, is_word_start, name_end, Quoted};
use super::{Note, Parser, Result};
use crate::perl::ast::{Expr, Func, Pattern};
use crate::perl::symtab;
use crate::perl::{PStr, Sv};
use std::cell::{OnceCell, RefCell};

/// The kind of text around a variable, which decides what belongs to the variable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Within {
    Code,
    String,
    Pattern,
}

/// Part of a string to which a function such as `\U` applies.
struct Section {
    func: Option<Func>,
    parts: Vec<Expr>,
    /// Characters after the last variable.
    text: Vec<u32>,
}

impl Section {
    fn new(func: Option<Func>) -> Section {
        Section { func, parts: Vec::new(), text: Vec::new() }
    }

    fn push(&mut self, e: Expr) {
        self.flush();
        self.parts.push(e);
    }

    fn flush(&mut self) {
        if !self.text.is_empty() {
            self.parts.push(Expr::Const(Sv::Str(char_string(&self.text))));
            self.text.clear();
        }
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

    /// Make a pattern from its source and all of its modifiers.
    pub(super) fn pattern(&mut self, q: Quoted, modifiers: &str) -> Result<Pattern> {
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

    fn sections(&mut self, q: Quoted, within: Within, extended: bool) -> Result<Expr> {
        let outer = self.enter(q.text, q.line);
        let old = std::mem::replace(&mut self.within, within);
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
                    top.text.extend(self.rest()[..n].iter().map(|&c| u32::from(c)));
                    self.pos += n;
                    continue;
                }
            }
            match c {
                b'[' => in_class = true,
                b']' => in_class = false,
                _ => {}
            }
            top.text.push(u32::from(c));
            self.pos += 1;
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
            while let Some(f) = last(stack).func {
                close_section(stack);
                if !matches!(f, Func::Lcfirst | Func::Ucfirst) {
                    break;
                }
            }
            return Ok(());
        }
        let text = &mut last(stack).text;
        if within == Within::Pattern {
            // the regular expression engine takes care of all others
            text.push(u32::from(b'\\'));
            if self.pos + 1 < self.src.len() {
                text.push(u32::from(c));
            }
            self.pos += 2;
            return Ok(());
        }
        self.pos += 1;
        if self.eof() {
            text.push(u32::from(b'\\'));
            return Ok(());
        }
        let n = self.escaped_char()?;
        last(stack).text.push(n);
        Ok(())
    }

    /// Code of the character given by an escape in a string. The position is after the backslash.
    fn escaped_char(&mut self) -> Result<u32> {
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
            b'o' if self.peek() == b'{' => self.braced_code(8, 1)?,
            b'x' if self.peek() == b'{' => self.braced_code(16, 1)?,
            b'x' => self.digits(16, 2),
            b'c' => {
                let k = self.peek().to_ascii_uppercase();
                self.pos += 1;
                u32::from(k ^ 64)
            }
            b'N' if self.rest().starts_with(b"{U+") => self.braced_code(16, 3)?,
            c => u32::from(c),
        })
    }

    fn digits(&mut self, radix: u32, max: usize) -> u32 {
        let mut n = 0;
        for _ in 0..max {
            let Some(d) = (self.peek() as char).to_digit(radix) else { break };
            n = n * radix + d;
            self.pos += 1;
        }
        n
    }

    /// `{263a}`: the number starts after the given number of characters.
    fn braced_code(&mut self, radix: u32, start: usize) -> Result<u32> {
        let Some(n) = self.rest().iter().position(|&c| c == b'}') else {
            let kind = if radix == 16 { "Missing right brace on \\x{}" } else { "Missing right brace on \\o{}" };
            return Err(self.fatal(kind));
        };
        let mut code = 0u32;
        for &c in self.rest().get(start..n).unwrap_or(&[]) {
            if c == b'_' || c == b' ' {
                continue;
            }
            let Some(d) = (c as char).to_digit(radix) else { break };
            code = code.wrapping_mul(radix).wrapping_add(d);
        }
        self.pos += n + 1;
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
        self.dollar().map(Some)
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
            Within::String => true,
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
pub(super) fn pattern_flags(modifiers: &str) -> &'static str {
    const ALL: [&str; 32] = [
        "", "i", "m", "mi", "s", "si", "sm", "smi", "x", "xi", "xm", "xmi", "xs", "xsi", "xsm", "xsmi", "n", "ni",
        "nm", "nmi", "ns", "nsi", "nsm", "nsmi", "nx", "nxi", "nxm", "nxmi", "nxs", "nxsi", "nxsm", "nxsmi",
    ];
    let bit = |c, n| if modifiers.contains(c) { n } else { 0 };
    ALL[bit('i', 1) | bit('m', 2) | bit('s', 4) | bit('x', 8) | bit('n', 16)]
}
