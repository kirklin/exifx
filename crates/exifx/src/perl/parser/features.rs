// SPDX-License-Identifier: GPL-3.0-or-later
//! Newer parts of the language: `given` and `when`, signatures and attributes of subroutines.

use super::expr::scalar;
use super::lex::{is_word_start, name_end};
use super::{ParseError, Parser, Result};
use crate::perl::ast::*;
use crate::perl::features::Feature;
use crate::perl::symtab::Sigil;
use crate::perl::{objects, PStr, Sv};

/// What the words after the name of a subroutine say: `sub name : lvalue`.
#[derive(Default)]
pub(super) struct Attributes {
    pub lvalue: bool,
    pub proto: Option<PStr>,
    /// Those that only a class can understand
    pub others: Vec<PStr>,
}

/// Bits of `$^H` for the kinds of numbers that a module can replace (`overload::constant`).
const NEW_INTEGER: u32 = 0x1000;
const NEW_FLOAT: u32 = 0x2000;
const NEW_BINARY: u32 = 0x4000;

impl Parser<'_> {
    /// Does a module replace hexadecimal, octal and binary numbers here?
    pub(super) fn replaces_numbers(&self) -> bool {
        self.warnings.pragmas().hints & NEW_BINARY != 0
    }

    /// A number in the code. Modules such as `bigint` turn it into an object.
    pub(super) fn number_term(&mut self) -> Result<Expr> {
        let start = self.pos;
        let value = self.number()?;
        let hints = self.warnings.pragmas().hints;
        if hints & (NEW_INTEGER | NEW_FLOAT | NEW_BINARY) == 0 {
            return Ok(Expr::Const(value));
        }
        let mut text = self.src.slice(start..self.pos);
        let is_decimal = !matches!(text[..], [b'0', b'x' | b'X' | b'b' | b'B' | b'o' | b'O' | b'0'..=b'9' | b'_', ..]);
        if is_decimal {
            text = text.iter().copied().filter(|c| *c != b'_').collect::<Vec<u8>>().into();
        }
        let is_float = matches!(value, Sv::Num(_)) || text.iter().any(|c| matches!(c, b'.' | b'e' | b'E'));
        let (kind, bit) = match (is_decimal, is_float) {
            (false, _) => ("binary", NEW_BINARY),
            (true, true) => ("float", NEW_FLOAT),
            (true, false) => ("integer", NEW_INTEGER),
        };
        if hints & bit == 0 {
            return Ok(Expr::Const(value));
        }
        let handler = self.warnings.pragmas().hash.iter().find(|(name, _)| name == kind).map(|(_, v)| v.clone());
        let Some(Sv::Code(code)) = handler else {
            return Err(self.error_at_line_end(&format!("Constant({text}): $^H{{{kind}}} is not defined")));
        };
        let name = text.to_text().into_owned();
        let value = self.run_with(&code, vec![Sv::Str(text), value, Sv::Undef])?.pop().unwrap_or_default();
        if value.is_undef() {
            let reason = format!("Constant({name}): Call to &{{$^H{{{kind}}}}} did not return a defined value");
            return Err(self.error_at_line_end(&reason));
        }
        Ok(Expr::Const(value))
    }

    /// `given`, `when` and `default`. The position is at the word.
    pub(super) fn switch_statement(&mut self, word: &[u8]) -> Result<Option<StmtOp>> {
        if !self.features.has(Feature::Switch) || !matches!(word, b"given" | b"when" | b"default") {
            return Ok(None);
        }
        self.modifier(word);
        if word == b"default" {
            let body = self.block()?;
            return Ok(Some(StmtOp::When(Box::new(When { cond: None, body }))));
        }
        self.warning(format!("{} is experimental", String::from_utf8_lossy(word)));
        self.expect(b'(')?;
        self.open_block();
        let e = self.full_expr()?;
        self.expect(b')')?;
        self.introduce();
        let op = if word == b"given" {
            let topic = scalar(collection_reference(scalar(e)));
            StmtOp::Given(Box::new((topic, self.block()?)))
        } else {
            let cond = Some(self.when_condition(e));
            StmtOp::When(Box::new(When { cond, body: self.block()? }))
        };
        self.close_block();
        Ok(Some(op))
    }

    /// The condition of `when`: a value is compared with the topic.
    pub(super) fn when_condition(&mut self, e: Expr) -> Expr {
        let e = scalar(e);
        if looks_like_condition(&e) { self.in_scalar(e) } else { smart_match(Expr::Topic, e) }
    }

    /// `($x, $y = 5, @rest)`: the parameters of a subroutine. The position is at the parenthesis.
    pub(super) fn signature(&mut self) -> Result<Signature> {
        self.warning("The signatures feature is experimental");
        self.expect(b'(')?;
        let mut s = Signature { params: Vec::new(), rest: None, required: 0 };
        loop {
            self.skip();
            let Some(sigil) = Sigil::of(Some(self.peek())) else {
                if self.peek() == b')' {
                    break;
                }
                return Err(self.error("A signature parameter must start with '$', '@' or '%'"));
            };
            if s.rest.is_some() {
                return Err(self.error("Slurpy parameter not last"));
            }
            self.mark();
            self.pos += 1;
            let end = if is_word_start(self.peek()) { name_end(&self.src, self.pos, false) } else { self.pos };
            let name = self.src.slice(self.pos..end);
            self.pos = end;
            let slot = (!name.is_empty()).then(|| self.declare(sigil, &name));
            self.skip();
            let has_default = self.peek() == b'=' && !matches!(self.peek_at(1), b'=' | b'~');
            if sigil != Sigil::Scalar {
                if has_default {
                    return Err(self.error("A slurpy parameter may not have a default value"));
                }
                s.rest = Some((sigil, slot));
            } else if has_default {
                self.mark();
                self.pos += 1;
                self.skip();
                let value = if matches!(self.peek(), b',' | b')') { None } else { Some(scalar(self.assign_expr()?)) };
                s.params.push(Param { slot, default: Some(value) });
            } else {
                if s.required < s.params.len() {
                    return Err(self.error("Mandatory parameter follows optional parameter"));
                }
                s.required += 1;
                s.params.push(Param { slot, default: None });
            }
            // (the next default value can use this parameter)
            self.introduce();
            self.skip();
            match self.peek() {
                b',' => {
                    self.mark();
                    self.pos += 1;
                }
                b')' => {}
                _ => return Err(self.syntax_error()),
            }
        }
        self.expect(b')')?;
        Ok(s)
    }

    /// The words after a colon: `: lvalue method`. The position is after the name or the prototype.
    pub(super) fn attributes(&mut self) -> Result<Vec<PStr>> {
        let mut words = Vec::new();
        self.skip();
        if self.peek() != b':' || self.peek_at(1) == b':' {
            return Ok(words);
        }
        while self.peek() == b':' {
            self.mark();
            self.pos += 1;
            self.skip();
            while is_word_start(self.peek()) {
                let start = self.pos;
                self.pos = name_end(&self.src, self.pos, false);
                if self.peek() == b'(' {
                    self.quoted(super::lex::Escapes::Keep, "Attribute parameter")
                        .map_err(|_| self.fatal("Unterminated attribute parameter in attribute list"))?;
                }
                words.push(self.src.slice(start..self.pos));
                self.skip();
            }
        }
        Ok(words)
    }

    /// The attributes of a subroutine.
    pub(super) fn sub_attributes(&mut self) -> Result<Attributes> {
        let mut a = Attributes::default();
        for word in self.attributes()? {
            match &word[..] {
                b"lvalue" => a.lvalue = true,
                b"method" | b"const" => {}
                _ => match word.strip_prefix(b"prototype(").and_then(|w| w.strip_suffix(b")")) {
                    Some(text) => a.proto = Some(text.into()),
                    None => a.others.push(word),
                },
            }
        }
        Ok(a)
    }

    /// The attributes of a variable. Without threads, `shared` has no effect.
    pub(super) fn check_variable_attributes(&mut self, sigil: Sigil, words: Vec<PStr>) -> Result<()> {
        let kind = match sigil {
            Sigil::Scalar => "SCALAR",
            Sigil::Array => "ARRAY",
            Sigil::Hash => "HASH",
        };
        let words = words.into_iter().filter(|w| w != "shared").collect();
        self.check_attributes(kind, &super::new_variable(sigil), words)
    }

    /// A class can define its own attributes. It is an error if it doesn't know one of them.
    pub(super) fn check_attributes(&mut self, kind: &str, thing: &Sv, words: Vec<PStr>) -> Result<()> {
        if words.is_empty() {
            return Ok(());
        }
        let handler = objects::find_method(self.package.as_bytes(), format!("MODIFY_{kind}_ATTRIBUTES").as_bytes());
        let bad = match handler {
            Some(code) => {
                let class = Sv::str(&*self.package);
                let args = [class, thing.clone()].into_iter().chain(words.iter().cloned().map(Sv::Str)).collect();
                self.run_with(&code, args)?.iter().map(Sv::to_pstr).collect()
            }
            None => words,
        };
        if bad.is_empty() {
            return Ok(());
        }
        let list: Vec<_> = bad.iter().map(PStr::to_text).collect();
        let plural = if bad.len() > 1 { "s" } else { "" };
        let msg = format!("Invalid {kind} attribute{plural}: {} at {} line {}.\n", list.join(" : "), self.file, self.line());
        // (`my $x : name` calls the function when the statement runs)
        Err(if kind == "CODE" { self.failed_import(msg.as_bytes()) } else { ParseError::fatal(msg.into_bytes()) })
    }
}

/// A smart match takes a reference to an array or hash, and a pattern instead of the result of a match.
fn collection_reference(e: Expr) -> Expr {
    match e {
        Expr::Array(_) | Expr::Hash(_) => Expr::Ref(Box::new(e)),
        Expr::Slice(_) | Expr::KeySlice(_) => Expr::AnonArray(vec![e]),
        Expr::IndexPairs(_) | Expr::KeyPairs(_) => Expr::AnonHash(vec![e]),
        e => e,
    }
}

/// `left ~~ right`
pub(super) fn smart_match(left: Expr, right: Expr) -> Expr {
    let operand = |e: Expr| match scalar(e) {
        Expr::Match(m) if m.target.is_none() && !m.global => Expr::Pattern(Box::new(m.pattern)),
        e => collection_reference(e),
    };
    Expr::SmartMatch(Box::new((operand(left), operand(right))))
}

/// Is this a condition, and not a value with which something is compared? (`S_looks_like_bool` in the source of Perl)
fn looks_like_condition(e: &Expr) -> bool {
    use BinOp::*;
    match e {
        Expr::Logic(Logic::And, l) => l.iter().all(looks_like_condition),
        Expr::Logic(_, l) => l.first().is_some_and(looks_like_condition),
        Expr::List(l) => l.len() == 1 && looks_like_condition(&l[0]),
        Expr::Unary(UnOp::Not, _) | Expr::Call(_) | Expr::Method(_) | Expr::Chain(_) | Expr::SmartMatch(_) => true,
        Expr::FileTest(..) | Expr::Match(_) | Expr::Range(..) => true,
        Expr::Binary(op, _) => {
            matches!(op, Xor | NumEq | NumNe | NumLt | NumGt | NumLe | NumGe | StrEq | StrNe | StrLt | StrGt | StrLe | StrGe)
        }
        Expr::Func(Func::Defined | Func::Exists | Func::Eof, _) => true,
        _ => false,
    }
}
