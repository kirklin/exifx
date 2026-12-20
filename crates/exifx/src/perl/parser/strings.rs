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

    /// Replace variables and escapes in the replacement of a substitution.
    pub(super) fn replacement(&mut self, q: Quoted) -> Result<Expr> {
        self.sections(q, Within::Replacement, false)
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
            c => {
                if c.is_ascii_alphanumeric() {
                    self.warning(format!("Unrecognized escape \\{} passed through", char::from(c)));
                }
                u32::from(c)
            }
        })
    }

    /// A number without braces, such as `\101` or `\x41`.
    fn digits(&mut self, radix: u32, max: usize) -> u32 {
        let (start, mut n) = (self.pos, 0);
        while self.pos < start + max {
            let Some(d) = (self.peek() as char).to_digit(radix) else { break };
            n = n * radix + d;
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

    /// `{263a}`: the number starts after the given number of characters.
    fn braced_code(&mut self, radix: u32, start: usize) -> Result<u32> {
        let Some(n) = self.rest().iter().position(|&c| c == b'}') else {
            let kind = if radix == 16 { "Missing right brace on \\x{}" } else { "Missing right brace on \\o{}" };
            return Err(self.fatal(kind));
        };
        let end = self.pos + n + 1;
        self.pos += start;
        let mut code = 0u32;
        let mut digits = String::new();
        while self.pos + 1 < end {
            let c = char::from(self.peek());
            if let Some(d) = c.to_digit(radix) {
                code = code.wrapping_mul(radix).wrapping_add(d);
                digits.push(c);
            } else if c != '_' && c != ' ' {
                match radix {
                    16 => self.ends_early("hex", 'x', &format!("{{{digits:0>2}}}")),
                    _ => self.ends_early("octal", 'o', &format!("{{{digits:0>3}}}")),
                }
                break;
            }
            self.pos += 1;
        }
        self.pos = end;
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
pub(super) fn pattern_flags(modifiers: &str) -> &'static str {
    const ALL: [&str; 32] = [
        "", "i", "m", "mi", "s", "si", "sm", "smi", "x", "xi", "xm", "xmi", "xs", "xsi", "xsm", "xsmi", "n", "ni",
        "nm", "nmi", "ns", "nsi", "nsm", "nsmi", "nx", "nxi", "nxm", "nxmi", "nxs", "nxsi", "nxsm", "nxsmi",
    ];
    let bit = |c, n| if modifiers.contains(c) { n } else { 0 };
    ALL[bit('i', 1) | bit('m', 2) | bit('s', 4) | bit('x', 8) | bit('n', 16)]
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
        ];
        for (code, value, warnings) in cases {
            assert_eq!(eval(code), (value.to_string(), warnings.iter().map(|w| w.to_string()).collect()), "{code}");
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
