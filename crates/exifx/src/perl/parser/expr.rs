// SPDX-License-Identifier: GPL-3.0-or-later
//! Parsing of expressions.

use super::lex::{
    is_operator_word, is_quote_word, is_space, is_word, is_word_start, name_end, normal_name, Escapes, Quoted,
};
use super::strings::Within;
use super::{Note, ParseError, Parser, Result};
use super::features::smart_match;
use crate::pcat;
use crate::perl::ast::*;
use crate::perl::features::Feature;
use crate::perl::interp::shown_text;
use crate::perl::symtab::{self, Glob, Sigil};
use crate::perl::tr::Tr;
use crate::perl::{num, objects, prototypes, CodeRef, PStr, Sv};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Precedence of operators, from low to high.
mod prec {
    pub const ASSIGN: u8 = 1;
    pub const COND: u8 = 2;
    pub const RANGE: u8 = 3;
    pub const OR: u8 = 4;
    pub const AND: u8 = 5;
    pub const BIT_OR: u8 = 6;
    pub const BIT_AND: u8 = 7;
    pub const EQUAL: u8 = 8;
    pub const LESS: u8 = 9;
    pub const ISA: u8 = 10;
    // (named unary operators are between this and shift)
    pub const SHIFT: u8 = 11;
    pub const ADD: u8 = 12;
    pub const MUL: u8 = 13;
    pub const BIND: u8 = 14;
    pub const UNARY: u8 = 15;
    pub const POW: u8 = 16;
}

/// An operator between two operands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Bin(BinOp),
    Logic(Logic),
    Assign,
    Update(BinOp),
    UpdateLogic(Logic),
    /// `=~`, or `!~` if true
    Bind(bool),
    Cond,
    /// `..`, or `...` if true
    Range(bool),
    SmartMatch,
    Isa,
}

/// What follows a sigil.
enum Ident {
    Name(PStr),
    /// `${name}` in a string: brackets after it don't belong to the variable.
    Closed(PStr),
    /// Code that gives a reference.
    Code(Expr),
    /// `${name[1]}`: the complete element.
    Element(Expr),
}

/// Longest chain of operators with the same precedence. (Such chains are evaluated
/// recursively, except for those that can be longer: `and`, `or` and `.`.)
const MAX_CHAIN: usize = 2000;

impl Parser<'_> {
    /// An expression with operators of any precedence, including `and`, `or` and commas.
    pub(super) fn full_expr(&mut self) -> Result<Expr> {
        self.low_expr(0)
    }

    fn check_depth(&self) -> Result<()> {
        if self.limit.ok() { Ok(()) } else { Err(self.fatal("Code is nested too deeply")) }
    }

    /// `or` and `xor` (1), `and` (2), `not` (3)
    fn low_expr(&mut self, min: u8) -> Result<Expr> {
        self.check_depth()?;
        self.skip();
        let mut left = if self.word() == b"not" && !self.arrow_follows(self.pos + 3) {
            self.not()?
        } else {
            self.comma_expr()?
        };
        loop {
            self.skip();
            let (level, len) = match self.word() {
                b"or" => (1, 2),
                b"xor" => (1, 3),
                b"and" => (2, 3),
                _ => return Ok(left),
            };
            if level < min {
                return Ok(left);
            }
            self.mark();
            let is_and = level == 2;
            let is_xor = len == 3 && !is_and;
            self.pos += len;
            let right = self.low_expr(level + 1)?;
            left = if is_xor {
                Expr::Binary(BinOp::Xor, Box::new((self.in_scalar(left), self.in_scalar(right))))
            } else {
                self.logic(if is_and { Logic::And } else { Logic::Or }, left, right)
            };
        }
    }

    /// `not ...`
    fn not(&mut self) -> Result<Expr> {
        self.mark();
        self.pos += 3;
        self.skip();
        let e = if self.peek() == b'(' && self.next_char(self.pos + 1) == b')' {
            self.pos = self.src[self.pos..].iter().position(|&c| c == b')').map_or(self.pos, |n| self.pos + n + 1);
            Expr::Const(Sv::Undef)
        } else if self.word() == b"not" {
            self.not()?
        } else if self.at_term() {
            self.comma_expr()?
        } else {
            return Err(self.syntax_error());
        };
        Ok(Expr::Unary(UnOp::Not, Box::new(self.in_scalar(e))))
    }

    /// Expressions separated by commas. A single one is returned as it is.
    pub(super) fn comma_expr(&mut self) -> Result<Expr> {
        let first = self.assign_expr()?;
        self.skip();
        if !self.at_comma() {
            return Ok(first);
        }
        let mut list = vec![first];
        self.comma_list(&mut list)?;
        Ok(Expr::List(list))
    }

    fn at_comma(&self) -> bool {
        self.peek() == b',' || self.peek() == b'=' && self.peek_at(1) == b'>'
    }

    /// The items after a comma.
    fn comma_list(&mut self, list: &mut Vec<Expr>) -> Result<()> {
        loop {
            self.skip();
            if !self.at_comma() {
                return Ok(());
            }
            while self.at_comma() {
                self.mark();
                self.pos += if self.peek() == b',' { 1 } else { 2 };
                self.skip();
            }
            if !self.at_term() {
                return Ok(());
            }
            list.push(self.assign_expr()?);
        }
    }

    /// Arguments of a function without parentheses.
    fn arguments(&mut self) -> Result<Vec<Expr>> {
        let mut list = Vec::new();
        if self.at_term() {
            list.push(self.assign_expr()?);
            self.comma_list(&mut list)?;
        }
        Ok(list)
    }

    /// Arguments in parentheses. The position is at the opening one.
    pub(super) fn paren_arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect(b'(')?;
        self.rest_of_arguments()
    }

    /// Same for a built-in function, whose name is one token with the parenthesis in messages.
    fn function_arguments(&mut self) -> Result<Vec<Expr>> {
        self.expect(b'(')?;
        self.tokens[1] = self.tokens[0];
        self.rest_of_arguments()
    }

    fn rest_of_arguments(&mut self) -> Result<Vec<Expr>> {
        let outer = std::mem::replace(&mut self.within, Within::Code);
        self.skip();
        let list = if self.peek() == b')' {
            Vec::new()
        } else {
            match self.full_expr()? {
                Expr::List(l) => l,
                e => vec![e],
            }
        };
        self.expect(b')')?;
        self.note_line();
        self.within = outer;
        Ok(list)
    }

    /// An expression without commas.
    pub(super) fn assign_expr(&mut self) -> Result<Expr> {
        self.binary(prec::ASSIGN)
    }

    /// The operator at the current position, with its precedence and length.
    fn operator(&self) -> Option<(Op, u8, usize)> {
        use BinOp::*;
        let s = self.rest();
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let update = |op: BinOp, len: usize, level: u8| {
            if at(len) == b'=' && !(len == 1 && matches!(at(2), b'=' | b'~') && matches!(op, NumLt | NumGt)) {
                Some((Op::Update(op), prec::ASSIGN, len + 1))
            } else {
                Some((Op::Bin(op), level, len))
            }
        };
        let logic = |op: Logic, level: u8| {
            if at(2) == b'=' {
                Some((Op::UpdateLogic(op), prec::ASSIGN, 3))
            } else {
                Some((Op::Logic(op), level, 2))
            }
        };
        let bitwise = self.features.has(Feature::Bitwise);
        match (at(0), at(1)) {
            (b'=', b'=') => Some((Op::Bin(NumEq), prec::EQUAL, 2)),
            (b'=', b'~') => Some((Op::Bind(false), prec::BIND, 2)),
            (b'=', b'>') => None,
            (b'=', _) => Some((Op::Assign, prec::ASSIGN, 1)),
            (b'+', _) => update(Add, 1, prec::ADD),
            (b'-', b'>') => None,
            (b'-', _) => update(Sub, 1, prec::ADD),
            (b'*', b'*') => update(Pow, 2, prec::POW),
            (b'*', _) => update(Mul, 1, prec::MUL),
            (b'/', b'/') => logic(Logic::Defined, prec::OR),
            (b'/', _) => update(Div, 1, prec::MUL),
            (b'%', _) => update(Mod, 1, prec::MUL),
            (b'.', b'.') => Some((Op::Range(at(2) == b'.'), prec::RANGE, if at(2) == b'.' { 3 } else { 2 })),
            (b'.', _) => update(Concat, 1, prec::ADD),
            (b'<', b'<') => update(Shl, 2, prec::SHIFT),
            (b'>', b'>') => update(Shr, 2, prec::SHIFT),
            (b'<', b'=') if at(2) == b'>' => Some((Op::Bin(NumCmp), prec::EQUAL, 3)),
            (b'<', b'=') => Some((Op::Bin(NumLe), prec::LESS, 2)),
            (b'>', b'=') => Some((Op::Bin(NumGe), prec::LESS, 2)),
            (b'<', _) => Some((Op::Bin(NumLt), prec::LESS, 1)),
            (b'>', _) => Some((Op::Bin(NumGt), prec::LESS, 1)),
            (b'!', b'=') => Some((Op::Bin(NumNe), prec::EQUAL, 2)),
            (b'!', b'~') => Some((Op::Bind(true), prec::BIND, 2)),
            (b'&', b'&') => logic(Logic::And, prec::AND),
            (b'|', b'|') => logic(Logic::Or, prec::OR),
            (b'&', b'.') if bitwise => update(TextAnd, 2, prec::BIT_AND),
            (b'|', b'.') if bitwise => update(TextOr, 2, prec::BIT_OR),
            (b'^', b'.') if bitwise => update(TextXor, 2, prec::BIT_OR),
            (b'&', _) => update(if bitwise { NumAnd } else { BitAnd }, 1, prec::BIT_AND),
            (b'|', _) => update(if bitwise { NumOr } else { BitOr }, 1, prec::BIT_OR),
            (b'^', _) => update(if bitwise { NumXor } else { BitXor }, 1, prec::BIT_OR),
            (b'~', b'~') => Some((Op::SmartMatch, prec::EQUAL, 2)),
            (b'?', _) => Some((Op::Cond, prec::COND, 1)),
            (b'x', b'=') if !matches!(at(2), b'=' | b'~' | b'>') => Some((Op::Update(Repeat), prec::ASSIGN, 2)),
            (b'x', c) if !is_word(c) || c.is_ascii_digit() => {
                let word = name_end(s, 0, false);
                let ok = s[1..word].iter().all(u8::is_ascii_digit);
                ok.then_some((Op::Bin(Repeat), prec::MUL, 1))
            }
            (c, _) if is_word_start(c) => {
                let (op, level) = match self.word() {
                    b"eq" => (StrEq, prec::EQUAL),
                    b"ne" => (StrNe, prec::EQUAL),
                    b"cmp" => (StrCmp, prec::EQUAL),
                    b"lt" => (StrLt, prec::LESS),
                    b"gt" => (StrGt, prec::LESS),
                    b"le" => (StrLe, prec::LESS),
                    b"ge" => (StrGe, prec::LESS),
                    b"isa" if self.features.has(Feature::Isa) => return Some((Op::Isa, prec::ISA, 3)),
                    _ => return None,
                };
                Some((Op::Bin(op), level, self.word().len()))
            }
            _ => None,
        }
    }

    /// Warn about something like `%name` where an operator is expected: probably the end of the
    /// previous statement is missing. The position is after the operator.
    fn check_infix_sigil(&mut self) {
        let sigil = self.src[self.pos - 1];
        if !matches!(sigil, b'%' | b'&' | b'*') || !is_word_start(self.peek()) {
            return;
        }
        let end = name_end(&self.src, self.pos, true);
        let word = self.src.slice(self.pos..end);
        let is_known = is_quote_word(&word) || self.is_keyword(&word) || Func::find(&word).is_some();
        if is_known || self.next_char(end) == b'(' || self.known_sub(&word) {
            return;
        }
        let sigil = char::from(sigil);
        self.warning(format!("Operator or semicolon missing before {sigil}{word}"));
        self.warning(format!("Ambiguous use of {sigil} resolved as operator {sigil}"));
    }

    /// Length of the operator at the current position.
    pub(super) fn operator_len(&self) -> Option<usize> {
        self.operator().map(|(_, _, len)| len)
    }

    /// A comparison, or several in a chain: `a < b < c`. This isn't possible with `<=>` and `cmp`.
    fn comparison(&mut self, op: BinOp, left: Expr, right: Expr, level: u8) -> Result<Expr> {
        let mut rest = vec![(op, right)];
        loop {
            self.skip();
            let Some((Op::Bin(next), next_level, len)) = self.operator() else { break };
            if next_level != level {
                break;
            }
            if [op, next].iter().any(|o| matches!(o.base(), BinOp::NumCmp | BinOp::StrCmp)) {
                return Err(self.syntax_error());
            }
            self.mark();
            self.pos += len;
            rest.push((self.typed(next), self.binary(level + 1)?));
        }
        if rest.len() == 1 {
            let right = rest.remove(0).1;
            return Ok(self.make_binary(op, left, right));
        }
        let left = self.in_scalar(left);
        let rest = rest.into_iter().map(|(op, e)| (op, self.in_scalar(e))).collect();
        Ok(Expr::Chain(Box::new((left, rest))))
    }

    /// Warn about `$x =- 5`, which may be meant as `$x -= 5`. The position is after the "=".
    fn check_reversed(&mut self) {
        let c = self.peek();
        if b"%&*+-./<^|".contains(&c) && is_space(self.peek_at(1)) {
            self.warning(format!("Reversed {}= operator", c as char));
        }
    }

    /// Warn about `$x > 5 & $y`, where `&` is applied to the result of the comparison.
    fn check_precedence(&mut self, op: BinOp, left: &Expr, right: &Expr) {
        let sign = match op {
            BinOp::BitAnd => '&',
            BinOp::BitOr => '|',
            BinOp::BitXor => '^',
            _ => return,
        };
        if is_comparison(left) || is_comparison(right) {
            self.warning(format!("Possible precedence problem on bitwise {sign} operator"));
        }
    }

    /// An expression with operators of at least the given precedence.
    fn binary(&mut self, min: u8) -> Result<Expr> {
        self.check_depth()?;
        let mut left = self.unary()?;
        for n in 0.. {
            self.skip();
            let Some((op, level, len)) = self.operator() else {
                self.operator_at = self.pos;
                break;
            };
            if level < min {
                break;
            }
            if n > MAX_CHAIN {
                return Err(self.fatal("Expression is too long"));
            }
            self.mark();
            self.pos += len;
            if len == 1 {
                self.check_infix_sigil();
            }
            if matches!(op, Op::Assign) {
                self.check_reversed();
            }
            left = match op {
                Op::Bin(BinOp::Pow) => {
                    let right = self.binary(prec::POW)?;
                    self.make_binary(BinOp::Pow, left, right)
                }
                Op::Bin(b) => {
                    let right = self.binary(level + 1)?;
                    self.check_precedence(b, &left, &right);
                    let b = self.typed(b);
                    if matches!(level, prec::LESS | prec::EQUAL) {
                        self.comparison(b, left, right, level)?
                    } else {
                        self.make_binary(b, left, right)
                    }
                }
                Op::Logic(l) => {
                    let right = self.binary(level + 1)?;
                    self.logic(l, left, right)
                }
                Op::Range(waits) => {
                    let right = self.binary(level + 1)?;
                    Expr::Range(Box::new((scalar(left), scalar(right))), FlipFlop { waits, ..FlipFlop::default() })
                }
                Op::SmartMatch => {
                    self.warning("Smartmatch is experimental");
                    let right = self.binary(level + 1)?;
                    smart_match(left, right)
                }
                Op::Isa => {
                    self.warning("isa is experimental");
                    self.skip();
                    let end = name_end(&self.src, self.pos, true);
                    let word = self.src.slice(self.pos..end);
                    let is_class = is_word_start(self.peek()) && !is_quote_word(&word) && !self.is_keyword(&word);
                    let right = if is_class {
                        self.pos = end;
                        Expr::Const(Sv::Str(normal_name(&word)))
                    } else {
                        self.binary(level + 1)?
                    };
                    Expr::Isa(Box::new((self.in_scalar(left), scalar(right))))
                }
                Op::Cond => {
                    let yes = self.assign_expr()?;
                    self.expect(b':')?;
                    let no = self.binary(prec::COND)?;
                    self.condition(&left);
                    Expr::Cond(Box::new((self.in_scalar(left), yes, no)))
                }
                Op::Assign => {
                    self.forget_slice(&left);
                    let right = self.assign_expr()?;
                    self.make_assign(left, right)?
                }
                Op::Update(b) => {
                    let right = self.assign_expr()?;
                    let b = self.typed(b);
                    let left = scalar(left);
                    self.check_lvalue(&left, b.desc())?;
                    Expr::Update(b, Box::new((left, scalar(right))))
                }
                Op::UpdateLogic(l) => {
                    let right = self.assign_expr()?;
                    let what = match l {
                        Logic::And => "logical and assignment (&&=)",
                        Logic::Or => "logical or assignment (||=)",
                        Logic::Defined => "defined or assignment (//=)",
                    };
                    self.check_lvalue(&left, what)?;
                    Expr::UpdateLogic(l, Box::new((left, right)))
                }
                Op::Bind(negate) => {
                    let right = self.binary(level + 1)?;
                    let e = self.bind(left, right)?;
                    if negate { Expr::Unary(UnOp::Not, Box::new(e)) } else { e }
                }
            };
        }
        Ok(left)
    }

    /// The operator under the pragmas that are in effect here.
    fn typed(&self, op: BinOp) -> BinOp {
        if self.warnings.uses_integer() { op.to_integer() } else { op }
    }

    fn make_binary(&mut self, op: BinOp, left: Expr, right: Expr) -> Expr {
        if op == BinOp::Repeat && matches!(left, Expr::List(_)) {
            return Expr::RepeatList(Box::new((left, scalar(right))));
        }
        let (mut left, mut right) = (self.in_scalar(left), self.in_scalar(right));
        self.note_read(&left);
        self.note_read(&right);
        if op == BinOp::Concat {
            // (Perl does the operations of a chain at once, but not those of the strings in it)
            let mut parts = match left {
                Expr::Concat(p) => p,
                e => vec![e],
            };
            parts.push(right);
            if let [Expr::Const(a), Expr::Const(b)] = &parts[..] {
                return Expr::Const(Sv::Str(pcat![a.to_pstr(), b.to_pstr()]));
            }
            return Expr::Concat(parts);
        }
        if let (Expr::Const(a), Expr::Const(b)) = (&left, &right) {
            let is_num = |v: &Sv| matches!(v, Sv::Int(_) | Sv::Uint(_) | Sv::Num(_));
            if is_num(a) && is_num(b) {
                let v = match op {
                    BinOp::Add => Some(num::add(a, b)),
                    BinOp::Sub => Some(num::sub(a, b)),
                    BinOp::Mul => Some(num::mul(a, b)),
                    BinOp::Div => num::div(a, b),
                    BinOp::Pow => Some(num::pow(a, b)),
                    BinOp::Shl => Some(num::shl(a, b)),
                    _ => None,
                };
                if let Some(v) = v {
                    return Expr::Const(v);
                }
            }
        }
        if op.is_numeric() {
            left = errno_number(left);
            right = errno_number(right);
        }
        Expr::Binary(op, Box::new((left, right)))
    }

    fn make_assign(&mut self, left: Expr, right: Expr) -> Result<Expr> {
        if let Expr::Once(done, b) = left {
            let e = self.make_assign(b.0, right)?;
            return Ok(Expr::Once(done, Box::new((state_variable(&e), e))));
        }
        if is_list(&left) {
            self.check_lvalue(&left, "list assignment")?;
            if matches!(right, Expr::Array(Array::Args)) {
                self.unit().args_copied += 1;
            }
            return Ok(Expr::AssignList(Box::new((left, right))));
        }
        self.check_lvalue(&left, "scalar assignment")?;
        if matches!((&left, &right), (Expr::Lex(a), Expr::Lex(b)) if a == b) {
            // (`$x = $x` doesn't even change the position of the last match)
            return Ok(Expr::UpdateLogic(Logic::Or, Box::new((left, right))));
        }
        self.note_read(&right);
        Ok(Expr::Assign(Box::new((left, self.in_scalar(right)))))
    }

    /// `left and right`. A chain of the same operator has all operands in one list.
    fn logic(&mut self, op: Logic, left: Expr, right: Expr) -> Expr {
        match left {
            Expr::Logic(o, mut l) if o == op => {
                // (this is the first operand of the next operator)
                let last = l.pop().map(|e| self.in_scalar(e));
                l.extend(last);
                l.push(right);
                Expr::Logic(op, l)
            }
            e => Expr::Logic(op, vec![self.in_scalar(e), right]),
        }
    }

    /// Warn about conditions that are probably wrong.
    pub(super) fn condition(&mut self, e: &Expr) {
        if let Expr::Assign(b) = e {
            if matches!(b.1, Expr::Const(_)) {
                self.warning("Found = in conditional, should be ==");
            }
        }
    }

    /// Report an error if something can't be changed.
    fn check_lvalue(&mut self, e: &Expr, what: &str) -> Result<()> {
        let bad = match e {
            Expr::List(l) if what == "list assignment" => {
                for x in l {
                    if !matches!(x, Expr::Const(Sv::Undef) | Expr::Func(Func::Undef, _)) {
                        self.check_lvalue(x, what)?;
                    }
                }
                return Ok(());
            }
            Expr::Cond(b) => {
                self.check_lvalue(&b.1, what)?;
                return self.check_lvalue(&b.2, what);
            }
            Expr::Ref(_) | Expr::CodeRef(_) if matches!(what, "scalar assignment" | "list assignment") => {
                if !self.features.has(Feature::Refaliasing) {
                    return Err(self.fatal("Experimental aliasing via reference not enabled"));
                }
                self.warning("Aliasing via reference is experimental");
                return Ok(());
            }
            Expr::Call(c) if what != "local" => match &c.code {
                Callee::Named(g) => match g.code() {
                    CodeRef::Perl(s) if s.is_lvalue() || s.is_forward() => return Ok(()),
                    CodeRef::Missing(_) => return Ok(()),
                    code => format!("non-lvalue subroutine call of &{}", code.name()),
                },
                _ => return Ok(()),
            },
            Expr::Func(Func::Substr | Func::Pos | Func::Vec | Func::Keys | Func::Undef, _) => return Ok(()),
            Expr::Array(_) | Expr::Hash(_) if what == "list assignment" => return Ok(()),
            Expr::Const(_) | Expr::Interp(_) | Expr::Concat(_) | Expr::Binary(..) | Expr::Unary(..) | Expr::Match(_)
            | Expr::Subst(_) | Expr::Func(..) | Expr::Logic(..) | Expr::AnonArray(_) | Expr::AnonHash(_)
            | Expr::AnonSub(_) | Expr::Array(_) | Expr::Hash(_) | Expr::KeyPairs(_) | Expr::IndexPairs(_)
            | Expr::Do(_) | Expr::Eval(_) | Expr::WantArray | Expr::Sort(_) | Expr::ReadLine(_) => description(e),
            Expr::IncDec(op, _) => op.desc().to_string(),
            _ => return Ok(()),
        };
        // (nothing is read after a postfix operator before this is noticed)
        if !what.starts_with("post") {
            self.skip();
            self.mark();
            if !self.eof() {
                self.pos += 1;
            }
        }
        Err(self.error(&format!("Can't modify {bad} in {what}")))
    }

    /// Can the value of this be saved with `local`?
    fn check_local(&mut self, e: &Expr) -> Result<()> {
        let slot = match e {
            Expr::List(l) => return l.iter().try_for_each(|x| self.check_local(x)),
            Expr::Cond(b) => {
                self.check_local(&b.1)?;
                return self.check_local(&b.2);
            }
            Expr::Lex(s) | Expr::My(s) => *s,
            Expr::Array(Array::Lex(s) | Array::My(s)) | Expr::Hash(Hash::Lex(s) | Hash::My(s)) => *s,
            Expr::Array(_) | Expr::Hash(_) => return Ok(()),
            Expr::LastIndex(_) | Expr::Call(_) => {
                let what = if matches!(e, Expr::Call(_)) { "subroutine entry" } else { "array length" };
                self.warning(format!("Useless localization of {what}"));
                return Ok(());
            }
            e => return self.check_lvalue(e, "local"),
        };
        let name = self.unit().slot_names.get(slot as usize).cloned().unwrap_or_default();
        Err(self.fatal(&format!("Can't localize lexical variable {name}")))
    }

    /// `left =~ right`
    fn bind(&mut self, left: Expr, right: Expr) -> Result<Expr> {
        let target = scalar(left);
        Ok(match right {
            Expr::Match(mut m) if m.target.is_none() => {
                m.target = Some(target);
                Expr::Match(m)
            }
            Expr::Subst(mut s) if s.target.is_none() => {
                if !s.copy {
                    self.check_lvalue(&target, "substitution (s///)")?;
                }
                s.target = Some(target);
                Expr::Subst(s)
            }
            Expr::Trans(mut t) if t.target.is_none() => {
                if !t.copy && !t.count_only {
                    self.check_lvalue(&target, "transliteration (tr///)")?;
                }
                t.target = Some(target);
                Expr::Trans(t)
            }
            // the pattern is the value of an expression
            other => {
                let pattern = Pattern::from_value(scalar(other));
                let constant = RefCell::default();
                let (global, keep_pos, once) = (false, false, None);
                Expr::Match(Box::new(Match { target: Some(target), pattern, global, keep_pos, constant, once }))
            }
        })
    }

    // ---- operands --------------------------------------------------------------------

    /// Could an operand start here? This is used where one is optional.
    pub(super) fn at_term(&mut self) -> bool {
        self.skip();
        let next = self.peek_at(1);
        match self.peek() {
            0 => !self.eof(),
            b')' | b']' | b'}' | b';' | b',' | b':' | b'?' | b'=' | b'|' | b'^' | b'>' => false,
            b'*' => is_word_start(next) || matches!(next, b'{' | b'$'),
            b'%' => is_word_start(next) || matches!(next, b'{' | b'$' | b':' | b'^' | b'+' | b'-' | b'!'),
            b'&' => is_word_start(next) || matches!(next, b'{' | b'$' | b':'),
            b'.' => next.is_ascii_digit(),
            b'<' => next != b'=' && (next == b'<' || self.rest().contains(&b'>')),
            b'!' => next != b'=' && next != b'~',
            // (`shift->{x}`)
            b'-' => next != b'>',
            c if is_word_start(c) => {
                let w = self.word();
                let is_operator = is_operator_word(w) || w == b"isa" && self.features.has(Feature::Isa);
                !is_operator || self.arrow_follows(self.pos + w.len())
            }
            _ => true,
        }
    }

    fn unary(&mut self) -> Result<Expr> {
        self.skip();
        self.mark();
        let next = self.peek_at(1);
        match self.peek() {
            // (these are always operators with two operands, even at the start of an expression)
            b'!' if matches!(next, b'~' | b'=') => Err(self.syntax_error()),
            b'!' => {
                self.pos += 1;
                let e = self.binary(prec::UNARY)?;
                Ok(Expr::Unary(UnOp::Not, Box::new(self.in_scalar(e))))
            }
            b'~' => {
                let op = match next {
                    _ if !self.features.has(Feature::Bitwise) => UnOp::BitNot,
                    b'.' => UnOp::TextNot,
                    _ => UnOp::NumNot,
                };
                self.pos += if op == UnOp::TextNot { 2 } else { 1 };
                let op = if self.warnings.uses_integer() { op.to_integer() } else { op };
                let e = self.binary(prec::UNARY)?;
                Ok(Expr::Unary(op, Box::new(self.in_scalar(e))))
            }
            b'\\' => {
                self.pos += 1;
                if self.in_replacement && next.is_ascii_digit() {
                    let n = char::from(next);
                    self.warning(format!("Can't use \\{n} to mean ${n} in expression"));
                }
                let e = self.binary(prec::UNARY)?;
                self.note_shift(&e);
                Ok(reference(e))
            }
            b'+' if next == b'+' => {
                self.pos += 2;
                self.increment(IncDec::PreInc)
            }
            b'-' if next == b'-' => {
                self.pos += 2;
                self.increment(IncDec::PreDec)
            }
            b'+' => {
                self.pos += 1;
                self.binary(prec::UNARY)
            }
            b'-' => self.minus(),
            _ => {
                let e = self.primary()?;
                self.skip();
                let op = match (self.peek(), self.peek_at(1)) {
                    (b'+', b'+') => IncDec::PostInc,
                    (b'-', b'-') => IncDec::PostDec,
                    _ => return Ok(e),
                };
                self.mark();
                self.pos += 2;
                let e = scalar(e);
                let what = op.desc();
                self.check_lvalue(&e, what)?;
                Ok(Expr::IncDec(op, Box::new(e)))
            }
        }
    }

    /// The value of this is used, and nothing else. So it doesn't matter for `$_[0]` which variable it is.
    fn note_read(&mut self, e: &Expr) {
        let is_item = |e: &Expr| matches!(e, Expr::Index(b) if matches!(b.0, Array::Args));
        // `$_[0]`, `$_[0]{key}`, `$_[0][1]` and `@{$_[0]}`
        let is_read = match e {
            Expr::Key(b) => matches!(&b.0, Hash::Deref(x, _) if is_item(x)),
            Expr::Index(b) => matches!(&b.0, Array::Args) || matches!(&b.0, Array::Deref(x, _) if is_item(x)),
            _ => false,
        };
        if is_read {
            self.unit().args_copied += 1;
        }
    }

    fn call_expr(&mut self, code: Callee, args: Vec<Expr>, same_args: bool) -> Expr {
        args.iter().for_each(|e| self.note_shift(e));
        Expr::Call(Box::new(Call { code, args, same_args }))
    }

    /// The result of `shift` is used as a variable, so it matters which one it is.
    fn note_shift(&mut self, e: &Expr) {
        if matches!(e, Expr::Func(Func::Shift | Func::Pop, l) if l.is_empty()) {
            self.unit().args_used += 1;
        }
    }

    fn increment(&mut self, op: IncDec) -> Result<Expr> {
        self.skip();
        let e = scalar(self.primary()?);
        self.check_lvalue(&e, op.desc())?;
        Ok(Expr::IncDec(op, Box::new(e)))
    }

    /// An operand that starts with a minus sign: a negative number, a file test or a string.
    fn minus(&mut self) -> Result<Expr> {
        self.pos += 1;
        let is_test = |c| b"erwxoRWXOzsfdlpSugkbctTBAMC".contains(&c);
        if is_test(self.peek()) && !is_word(self.peek_at(1)) && !self.arrow_follows(self.pos + 1) {
            let c = self.peek();
            self.pos += 1;
            let arg = if self.next_char(self.pos) == b'(' {
                let mut a = self.paren_arguments()?;
                a.pop()
            } else if self.at_term() {
                Some(self.binary(prec::SHIFT)?)
            } else {
                None
            };
            let mut arg = arg.map_or(Expr::Topic, scalar);
            self.handle_name(&mut arg);
            return Ok(Expr::FileTest(c, Box::new(arg)));
        }
        self.skip();
        if is_word_start(self.peek()) {
            let end = name_end(&self.src, self.pos, true);
            let word = self.src.slice(self.pos..end);
            let is_call = self.next_char(end) == b'(' || Func::find(&word).is_some() || self.known_sub(&word);
            let is_call = is_call || self.is_version_string(&word);
            // (`-Class->method` is the negative value of what the method returns)
            let next = self.after_space(end);
            let is_class = self.src.get(next..).is_some_and(|rest| rest.starts_with(b"->"));
            if !is_call && !is_class && !self.is_keyword(&word) || self.arrow_follows(end) {
                self.pos = end;
                return Ok(Expr::Const(Sv::Str([b"-", &word[..]].concat().into())));
            }
        }
        let e = self.binary(prec::UNARY)?;
        Ok(match self.in_scalar(e) {
            e if self.warnings.uses_integer() => Expr::Unary(UnOp::IntNeg, Box::new(e)),
            Expr::Const(v @ (Sv::Int(_) | Sv::Num(_))) => Expr::Const(num::neg(&v)),
            e => Expr::Unary(UnOp::Neg, Box::new(e)),
        })
    }

    /// Words that aren't names of functions but can start an expression.
    pub(super) fn is_keyword(&self, w: &[u8]) -> bool {
        matches!(
            w,
            b"my" | b"our" | b"local" | b"state" | b"do" | b"eval" | b"sub" | b"return" | b"not" | b"qw" | b"q"
                | b"qq" | b"qr" | b"qx" | b"m" | b"s" | b"tr" | b"y" | b"map" | b"grep" | b"sort" | b"print"
                | b"wantarray" | b"__PACKAGE__" | b"__FILE__" | b"__LINE__"
        )
    }

    /// An operand with everything that follows it directly.
    fn primary(&mut self) -> Result<Expr> {
        self.check_depth()?;
        self.skip();
        self.mark();
        if self.eof() {
            return Err(self.syntax_error());
        }
        if matches!(self.peek(), b'$' | b'%' | b'&' | b'"' | b'\'' | b'`' | b'/' | b'<' | b'0'..=b'9') {
            self.note_line();
        }
        let e = match self.peek() {
            b'$' => {
                let e = self.dollar()?;
                return self.subscripts(e, false);
            }
            b'@' => return self.at_sign(),
            b'%' => return self.percent(),
            b'&' if self.peek_at(1) != b'&' => self.ampersand()?,
            b'*' => {
                let e = self.star()?;
                let is_part = matches!(e, Expr::GlobPart(_));
                return self.subscripts(e, is_part);
            }
            b'(' => return self.parentheses(),
            b'[' => {
                self.pos += 1;
                let list = self.bracketed(b']')?;
                Expr::AnonArray(list)
            }
            b'{' => {
                self.pos += 1;
                let list = self.bracketed(b'}')?;
                Expr::AnonHash(list)
            }
            b'"' => {
                let q = self.quoted(Escapes::Drop, "")?;
                self.interpolate(q)?
            }
            b'\'' => {
                let q = self.quoted(Escapes::Single, "")?;
                Expr::Const(Sv::Str(q.text))
            }
            b'`' => {
                let q = self.quoted(Escapes::Drop, "")?;
                let command = self.interpolate(q)?;
                Expr::Func(Func::Backtick, vec![command])
            }
            b'/' => {
                let q = self.quoted(Escapes::Keep, "Search pattern")?;
                self.match_operator(q)?
            }
            b'<' => self.angle()?,
            b'0'..=b'9' => self.number_term()?,
            b'.' if self.peek_at(1).is_ascii_digit() => self.number_term()?,
            b'-' | b'!' | b'\\' | b'+' | b'~' => return self.unary(),
            c if is_word_start(c) || c == b':' && self.peek_at(1) == b':' => self.word_term()?,
            _ => return Err(self.syntax_error()),
        };
        self.subscripts(e, false)
    }

    /// Items up to the closing bracket.
    fn bracketed(&mut self, close: u8) -> Result<Vec<Expr>> {
        let outer = std::mem::replace(&mut self.within, Within::Code);
        self.skip();
        let list = if self.peek() == close {
            Vec::new()
        } else {
            match self.full_expr()? {
                Expr::List(l) => l,
                e => vec![e],
            }
        };
        self.within = outer;
        self.expect(close)?;
        if close == b']' {
            self.note_line();
        }
        Ok(list)
    }

    /// `(...)`, with an optional subscript
    fn parentheses(&mut self) -> Result<Expr> {
        let list = self.paren_arguments()?;
        self.list_subscript(Expr::List(list))
    }

    /// `(...)[1]`
    fn list_subscript(&mut self, list: Expr) -> Result<Expr> {
        self.skip();
        if self.peek() != b'[' {
            return self.subscripts(list, false);
        }
        self.mark();
        self.pos += 1;
        let index = Expr::List(self.bracketed(b']')?);
        self.subscripts(Expr::ListSlice(Box::new((list, index))), true)
    }

    /// `<FH>`, `<$fh>`, `<*.c>` or a here-document
    fn angle(&mut self) -> Result<Expr> {
        if self.rest().starts_with(b"<<>>") {
            // (this doesn't start programs)
            self.pos += 4;
            return Ok(Expr::ReadLine(Box::new(Expr::Const(Sv::Glob(symtab::glob(b"main::ARGV"))))));
        }
        if self.peek_at(1) == b'<' {
            self.pos += 2;
            let (text, line, vars) = self.heredoc()?;
            return if vars {
                self.interpolate(Quoted { text, line, open: b'"' })
            } else {
                Ok(Expr::Const(Sv::Str(text)))
            };
        }
        let q = self.quoted(Escapes::Drop, "<>")?;
        let name = q.text.strip_prefix(b"$").unwrap_or(&q.text);
        if !name.iter().all(|&c| is_word(c) || c == b':') {
            let pattern = self.interpolate(q)?;
            return Ok(glob_call(vec![pattern]));
        }
        let handle = if name.is_empty() {
            Expr::Glob(symtab::glob(b"main::ARGV"))
        } else if q.text.first() == Some(&b'$') {
            self.scalar(name)
        } else {
            self.bareword_handle(name)
        };
        Ok(Expr::ReadLine(Box::new(handle)))
    }

    /// A word that names a file handle. It belongs to a file from the start, although this isn't open.
    fn bareword_handle(&self, name: &[u8]) -> Expr {
        let g = self.handle(name);
        let _ = g.io_or_new();
        Expr::Glob(g)
    }

    /// The symbol for the name of a file handle.
    pub(super) fn handle(&self, name: &[u8]) -> Rc<symtab::Glob> {
        symtab::glob(&self.qualify(name))
    }

    // ---- variables -------------------------------------------------------------------

    /// What follows a sigil. The position is after the sigil. `None` if there is no name.
    fn ident(&mut self, sigil: Sigil) -> Result<Option<Ident>> {
        if self.within == Within::Code {
            while is_space(self.peek()) {
                self.pos += 1;
            }
        }
        let c = self.peek();
        let next = self.peek_at(1);
        if c == b'{' {
            return self.braced_ident(sigil).map(Some);
        }
        if c == b'$' && (is_word(next) || matches!(next, b'$' | b'{') || next == b':' && self.peek_at(2) == b':') {
            // the reference is in another scalar variable
            self.pos += 1;
            return Ok(match self.ident(Sigil::Scalar)? {
                Some(Ident::Name(n) | Ident::Closed(n)) => Some(Ident::Code(self.scalar(&n))),
                Some(Ident::Code(e)) => Some(Ident::Code(Expr::Deref(Box::new(e), self.strict.refs))),
                Some(Ident::Element(e)) => Some(Ident::Code(e)),
                None => None,
            });
        }
        if is_word_start(c) || c == b':' && next == b':' && is_word_start(self.peek_at(2)) {
            let start = self.pos;
            self.pos = name_end(&self.src, start, true);
            if self.within != Within::Code {
                self.check_separator(start);
            }
            return Ok(Some(Ident::Name(normal_name(&self.src[start..self.pos]))));
        }
        if c == b':' && next == b':' && (sigil == Sigil::Hash || self.peek_at(2) == b'{') {
            // the symbol table: `%::` or `$::{name}`
            self.pos += 2;
            return Ok(Some(Ident::Name("main::".into())));
        }
        if c.is_ascii_digit() {
            let start = self.pos;
            while self.peek().is_ascii_digit() {
                self.pos += 1;
            }
            return Ok(Some(Ident::Name(self.src.slice(start..self.pos))));
        }
        if c == b'^' && (next.is_ascii_uppercase() || b"[]\\^_?".contains(&next)) {
            self.pos += 2;
            return Ok(Some(Ident::Name(self.src.slice(self.pos - 2..self.pos))));
        }
        if sigil == Sigil::Scalar && matches!(c, b'*' | b'#') {
            let msg = format!("${} is no longer supported as of Perl 5.30", char::from(c));
            return Err(self.fatal(&msg));
        }
        let special: &[u8] = match sigil {
            Sigil::Scalar => b"&`'+!@/\\,;.0|\"<>()[]:?-=~%$^",
            Sigil::Array => b"-+",
            Sigil::Hash => b"+-!",
        };
        if special.contains(&c) && !self.eof() {
            self.pos += 1;
            return Ok(Some(Ident::Name(PStr::copy_from(&[c]))));
        }
        Ok(None)
    }

    /// Warn about names in strings like `$name's`, where the apostrophe separates a package from the
    /// name of the variable. The name ends at the current position.
    fn check_separator(&mut self, start: usize) {
        if !self.src[start..self.pos].contains(&b'\'') {
            return;
        }
        let sigils = if self.src[..start].ends_with(b"$#") { 2 } else { 1 };
        let var = String::from_utf8_lossy(&self.src[start - sigils..self.pos]).replace('\'', "\\'");
        self.warning("Old package separator used in string");
        self.note_warning(format!("\t(Did you mean \"{var}\" instead?)\n"));
    }

    /// `{name}` or `{ code }` after a sigil
    fn braced_ident(&mut self, sigil: Sigil) -> Result<Ident> {
        let start = self.pos;
        let mut i = start + 1;
        let at = |i: usize| self.src.get(i).copied().unwrap_or(0);
        while is_space(at(i)) {
            i += 1;
        }
        let from = i;
        if at(i) == b'^' {
            i += 1;
        }
        if is_word(at(i)) || at(i) == b':' && at(i + 1) == b':' {
            i = name_end(&self.src, i, true);
        } else if at(i + 1) == b'}' && b"&`'+!@/\\,;.|\"$-".contains(&at(i)) {
            i += 1;
        }
        let name = normal_name(&self.src[from..i]);
        while is_space(at(i)) {
            i += 1;
        }
        if !name.is_empty() {
            match at(i) {
                b'}' => {
                    self.pos = i + 1;
                    return Ok(if self.within == Within::Code { Ident::Name(name) } else { Ident::Closed(name) });
                }
                b'[' | b'{' if is_word_start(name[0]) && &name[..] != b"sub" && Func::find(&name).is_none() => {
                    // the subscript is within the braces too
                    self.pos = i;
                    let outer = std::mem::replace(&mut self.within, Within::Code);
                    let e = self.element(sigil, Ident::Name(name))?;
                    let e = if sigil == Sigil::Scalar { self.subscripts(e, true)? } else { e };
                    self.within = outer;
                    self.expect(b'}')?;
                    return Ok(Ident::Element(e));
                }
                _ => {}
            }
        }
        self.mark();
        self.pos = start + 1;
        self.skip();
        let line = self.line();
        self.forget_line();
        self.has_brackets |= self.within != Within::Code;
        let outer = std::mem::replace(&mut self.within, Within::Code);
        self.open_block();
        let block = self.statements(false)?;
        self.close_block();
        self.within = outer;
        self.expect(b'}')?;
        self.note(line);
        Ok(Ident::Code(block_expr(block)))
    }

    /// The array denoted by what follows a sigil.
    fn array_ident(&mut self, id: Ident) -> Array {
        match id {
            Ident::Name(n) | Ident::Closed(n) => self.array(&n),
            Ident::Code(e) | Ident::Element(e) => Array::Deref(Box::new(e), self.strict.refs),
        }
    }

    fn hash_ident(&mut self, id: Ident) -> Hash {
        match id {
            Ident::Name(n) | Ident::Closed(n) => self.hash(&n),
            Ident::Code(e) | Ident::Element(e) => Hash::Deref(Box::new(e), self.strict.refs),
        }
    }

    /// `$x[...]`, `$x{...}`, `@x[...]` or `@x{...}`: the position is at the bracket.
    fn element(&mut self, sigil: Sigil, id: Ident) -> Result<Expr> {
        self.mark();
        let bracket = self.peek();
        self.pos += 1;
        let is_single =
            sigil == Sigil::Array && self.warnings.allow_text(b"Scalar value ") && self.is_single_subscript();
        if bracket == b'[' {
            if self.next_char(self.pos) == b']' {
                return Err(self.syntax_error());
            }
            let array = self.array_ident(id);
            let index = self.bracketed(b']')?;
            return Ok(match sigil {
                Sigil::Scalar => Expr::Index(Box::new((array, scalar(Expr::List(index))))),
                Sigil::Array => {
                    if let (true, Some(name), [i]) = (is_single, self.name_of_array(&array), &index[..]) {
                        self.note_slice(&name, i, "[", "]");
                    }
                    Expr::Slice(Box::new((array, Expr::List(index))))
                }
                Sigil::Hash => Expr::IndexPairs(Box::new((array, Expr::List(index)))),
            });
        }
        self.forget_line();
        let hash = self.hash_ident(id);
        Ok(match sigil {
            Sigil::Scalar => Expr::Key(Box::new((hash, self.key(true)?))),
            Sigil::Array => {
                let key = self.key(false)?;
                if let (true, Some(name)) = (is_single, self.name_of_hash(&hash)) {
                    self.note_slice(&name, &key, "{", "}");
                }
                Expr::KeySlice(Box::new((hash, key)))
            }
            Sigil::Hash => Expr::KeyPairs(Box::new((hash, self.key(false)?))),
        })
    }

    /// Does a subscript look like a single one? The position is after the bracket.
    /// (`S_check_scalar_slice` in the source of Perl)
    fn is_single_subscript(&self) -> bool {
        let text = &self.src[self.pos..];
        let text = &text[text.iter().take_while(|&&c| c == b' ' || c == b'\t').count()..];
        if text.first() == Some(&b'q') && !text.get(1).is_some_and(|&c| is_word(c)) {
            return false;
        }
        let end = text.iter().find(|&&c| !is_word(c) && !b" \t$#+-'\"".contains(&c));
        matches!(end, Some(b'}' | b']'))
    }

    /// Remember a slice with one element, where an element was probably meant.
    fn note_slice(&mut self, name: &str, key: &Expr, open: &str, close: &str) {
        let key = match key {
            Expr::List(l) if l.len() == 1 => &l[0],
            e => e,
        };
        match key {
            Expr::Call(_) | Expr::Method(_) | Expr::Array(_) | Expr::List(_) => return,
            Expr::Func(f, _) if returns_list(*f) => return,
            _ => {}
        }
        let what = format!("{name}{open}{}{close}", shown_key(key));
        if let Some(u) = self.units.last_mut() {
            u.slices.push((format!("Scalar value @{what} better written as ${what}"), 0));
        }
    }

    /// Warn about `%h{'a'}` and `%a[0]` where one value is expected.
    pub(super) fn check_pairs(&mut self, e: &Expr, line: u32) {
        let what = match e {
            Expr::KeyPairs(b) => self.name_of_hash(&b.0).map(|n| format!("{n}{{{}}}", shown_key(&b.1))),
            Expr::IndexPairs(b) => self.name_of_array(&b.0).map(|n| format!("{n}[{}]", shown_key(&b.1))),
            _ => return,
        };
        if let Some(what) = what {
            self.warning_at(line, format!("%{what} in scalar context better written as ${what}"));
        }
    }

    /// Perl doesn't warn about a slice to which something is assigned.
    pub(super) fn forget_slice(&mut self, e: &Expr) {
        if let (Expr::Slice(_) | Expr::KeySlice(_), Some(u)) = (e, self.units.last_mut()) {
            u.slices.pop_if(|s| s.1 == 0);
        }
    }

    /// Name of the variable in a slot, without its sigil.
    fn name_of_slot(&self, slot: Slot) -> Option<String> {
        // (this also has the variables of the enclosing code)
        let name = self.units.last()?.slot_names.get(slot as usize)?;
        (name.len() > 1).then(|| name.slice(1..).to_text().into_owned())
    }

    /// Name of a lexical or package array, for messages.
    fn name_of_array(&self, a: &Array) -> Option<String> {
        match a {
            Array::Lex(s) => self.name_of_slot(*s),
            Array::Pkg(g) => Some(g.name.to_text().into_owned()),
            _ => None,
        }
    }

    /// Name of a lexical or package hash, for messages.
    fn name_of_hash(&self, h: &Hash) -> Option<String> {
        match h {
            Hash::Lex(s) => self.name_of_slot(*s),
            Hash::Pkg(g) => Some(g.name.to_text().into_owned()),
            _ => None,
        }
    }

    /// The key of a hash element, up to the closing brace. The position is after the opening one.
    fn key(&mut self, single: bool) -> Result<Expr> {
        self.skip();
        // a simple word is a string
        let minus = usize::from(self.peek() == b'-');
        let mut i = self.pos + minus;
        while minus > 0 && is_space(self.src.get(i).copied().unwrap_or(0)) {
            i += 1;
        }
        if is_word_start(self.src.get(i).copied().unwrap_or(0)) {
            let end = name_end(&self.src, i, false);
            if self.next_char(end) == b'}' {
                let word = &self.src[i..end];
                let key = if minus > 0 { [b"-", word].concat().into() } else { PStr::from(word) };
                self.pos = end;
                self.expect(b'}')?;
                return Ok(Expr::Const(Sv::Str(key)));
            }
        }
        let list = self.bracketed(b'}')?;
        if single && list.len() > 1 {
            // several values are joined with $;
            let mut args = vec![Expr::Pkg(symtab::glob(b"main::;"))];
            args.extend(list);
            return Ok(Expr::Func(Func::Join, args));
        }
        if list.is_empty() {
            return Err(self.syntax_error());
        }
        Ok(if single { scalar(Expr::List(list)) } else { Expr::List(list) })
    }

    /// A term that starts with `$`, with the subscripts that belong to it.
    pub(super) fn dollar(&mut self) -> Result<Expr> {
        self.mark();
        self.pos += 1;
        // $#x, $#$x and $#{x}
        if self.peek() == b'#' {
            let next = self.peek_at(1);
            if is_word_start(next) || matches!(next, b'{' | b'$' | b':' | b'+' | b'-') {
                self.pos += 1;
                if let Some(id) = self.ident(Sigil::Array)? {
                    return Ok(Expr::LastIndex(self.array_ident(id)));
                }
            }
            return Err(self.syntax_error());
        }
        let Some(id) = self.ident(Sigil::Scalar)? else {
            // (a letter of Latin-1 is a name)
            if matches!(self.peek(), 0xa1..=0xac | 0xae..) {
                self.pos += 1;
                return Err(self.syntax_error());
            }
            self.pos -= 1;
            return Err(self.syntax_error());
        };
        let start = self.pos;
        if self.within == Within::Code {
            self.skip();
        }
        let can_have_subscript = !matches!(id, Ident::Closed(_) | Ident::Element(_));
        if can_have_subscript && matches!(self.peek(), b'[' | b'{') && self.is_subscript() {
            self.has_brackets |= self.within != Within::Code;
            let e = self.element(Sigil::Scalar, id)?;
            return self.subscripts(e, true);
        }
        self.pos = start;
        let closed = matches!(id, Ident::Closed(_));
        let e = match id {
            Ident::Name(n) | Ident::Closed(n) => self.scalar(&n),
            Ident::Code(e) => Expr::Deref(Box::new(e), self.strict.refs),
            Ident::Element(e) => return Ok(e),
        };
        if closed || self.within == Within::Code { Ok(e) } else { self.subscripts(e, false) }
    }

    /// `@x`, `@x[...]` or `@x{...}`
    pub(super) fn at_sign(&mut self) -> Result<Expr> {
        self.mark();
        self.pos += 1;
        let Some(id) = self.ident(Sigil::Array)? else {
            self.pos -= 1;
            return Err(self.syntax_error());
        };
        if let (Ident::Name(n), true) = (&id, self.within != Within::Code) {
            let is_hash = self.src.get(self.pos) == Some(&b'{');
            self.check_intended(if is_hash { Sigil::Hash } else { Sigil::Array }, n);
        }
        let start = self.pos;
        if self.within == Within::Code {
            // (the token includes the white space after it)
            self.skip();
            self.note_line();
        }
        if !matches!(id, Ident::Closed(_) | Ident::Element(_))
            && matches!(self.peek(), b'[' | b'{')
            && self.is_subscript()
        {
            self.has_brackets |= self.within != Within::Code;
            return self.element(Sigil::Array, id);
        }
        self.pos = start;
        Ok(match id {
            Ident::Element(e) => e,
            id => Expr::Array(self.array_ident(id)),
        })
    }

    /// `%x`, `%x{...}` or `%x[...]`
    fn percent(&mut self) -> Result<Expr> {
        self.pos += 1;
        let Some(id) = self.ident(Sigil::Hash)? else {
            self.pos -= 1;
            return Err(self.syntax_error());
        };
        if matches!(self.peek(), b'[' | b'{') && matches!(id, Ident::Name(_) | Ident::Code(_)) {
            return self.element(Sigil::Hash, id);
        }
        Ok(Expr::Hash(self.hash_ident(id)))
    }

    /// `&foo(...)`, `&foo` or `&$code(...)`
    fn ampersand(&mut self) -> Result<Expr> {
        self.pos += 1;
        self.skip();
        let refs = self.strict.refs;
        let code = match self.peek() {
            b'$' => {
                self.pos += 1;
                match self.ident(Sigil::Scalar)? {
                    Some(Ident::Name(n) | Ident::Closed(n)) => Callee::Expr(self.scalar(&n), refs),
                    Some(Ident::Code(e)) => Callee::Expr(Expr::Deref(Box::new(e), refs), refs),
                    Some(Ident::Element(e)) => Callee::Expr(e, refs),
                    None => return Err(self.syntax_error()),
                }
            }
            b'{' => match self.braced_ident(Sigil::Scalar)? {
                Ident::Name(n) | Ident::Closed(n) => Callee::Named(symtab::glob(&self.qualify(&n))),
                Ident::Code(e) | Ident::Element(e) => Callee::Expr(e, refs),
            },
            c if is_word_start(c) || c == b':' => {
                let end = name_end(&self.src, self.pos, true);
                let name = normal_name(&self.src[self.pos..end]);
                self.pos = end;
                Callee::Named(symtab::glob(&self.qualify(&name)))
            }
            // (names of special variables are possible, too, but nobody defines such a subroutine)
            c if c.is_ascii_graphic() => {
                let digits = self.rest().iter().take_while(|c| c.is_ascii_digit()).count();
                let name = self.src.slice(self.pos..self.pos + digits.max(1));
                self.pos += name.len();
                Callee::Named(symtab::glob(&[b"main::", &name[..]].concat()))
            }
            _ => return Err(self.syntax_error()),
        };
        self.skip();
        let (args, same_args) =
            if self.peek() == b'(' { (self.paren_arguments()?, false) } else { (Vec::new(), true) };
        if same_args {
            self.unit().args_used += 1;
        }
        Ok(self.call_expr(code, args, same_args))
    }

    /// `*foo` or `*{...}`
    fn star(&mut self) -> Result<Expr> {
        self.pos += 1;
        let glob = match self.ident(Sigil::Scalar)? {
            Some(Ident::Name(n) | Ident::Closed(n)) => Expr::Glob(self.handle(&n)),
            Some(Ident::Code(e) | Ident::Element(e)) => Expr::GlobDeref(Box::new(e), self.strict.refs),
            None => return Err(self.syntax_error()),
        };
        if self.next_char(self.pos) != b'{' {
            return Ok(glob);
        }
        self.skip();
        self.pos += 1;
        let part = self.key(true)?;
        Ok(Expr::GlobPart(Box::new((glob, part))))
    }

    /// Subscripts and method calls after an operand. The arrow is optional between subscripts.
    pub(super) fn subscripts(&mut self, mut e: Expr, mut after: bool) -> Result<Expr> {
        for n in 0.. {
            if n > MAX_CHAIN {
                return Err(self.fatal("Expression is too long"));
            }
            let start = self.pos;
            let code = self.within == Within::Code;
            if code {
                self.skip();
            }
            let arrow = self.peek() == b'-' && self.peek_at(1) == b'>';
            if arrow {
                if code {
                    self.mark();
                }
                self.pos += 2;
                if code {
                    self.skip();
                }
            }
            let refs = self.strict.refs;
            let in_text = self.features.has(Feature::PostderefQq)
                && match self.peek() {
                    b'@' => matches!(self.peek_at(1), b'*' | b'[' | b'{'),
                    _ => true,
                };
            match self.peek() {
                b'[' if (arrow || after) && (code || self.is_subscript()) => {
                    e = self.element(Sigil::Scalar, Ident::Code(e))?;
                    after = true;
                }
                b'{' if (arrow || after) && (code || self.is_subscript()) => {
                    e = self.element(Sigil::Scalar, Ident::Code(e))?;
                    after = true;
                }
                b'(' if (arrow || after) && code => {
                    let args = self.paren_arguments()?;
                    e = self.call_expr(Callee::Expr(e, refs), args, false);
                    after = true;
                }
                b'@' if arrow && (code || in_text) => {
                    self.pos += 1;
                    match self.peek() {
                        b'*' => {
                            self.pos += 1;
                            return Ok(Expr::Array(Array::Deref(Box::new(e), refs)));
                        }
                        b'[' | b'{' => return self.element(Sigil::Array, Ident::Code(e)),
                        _ => return Err(self.syntax_error()),
                    }
                }
                b'%' if arrow && code && matches!(self.peek_at(1), b'[' | b'{') => {
                    self.pos += 1;
                    return self.element(Sigil::Hash, Ident::Code(e));
                }
                b'&' if arrow && code && self.peek_at(1) == b'*' => {
                    self.pos += 2;
                    self.unit().args_used += 1;
                    return Ok(self.call_expr(Callee::Expr(e, refs), Vec::new(), true));
                }
                b'*' if arrow && code && matches!(self.peek_at(1), b'*' | b'{') => {
                    self.pos += 1;
                    let glob = Expr::GlobDeref(Box::new(e), refs);
                    if self.peek() == b'*' {
                        self.pos += 1;
                        return Ok(glob);
                    }
                    self.pos += 1;
                    let part = self.key(true)?;
                    return Ok(Expr::GlobPart(Box::new((glob, part))));
                }
                b'%' if arrow && code && self.peek_at(1) == b'*' => {
                    self.pos += 2;
                    return Ok(Expr::Hash(Hash::Deref(Box::new(e), refs)));
                }
                b'$' if arrow && (code || in_text) && self.peek_at(1) == b'*' => {
                    self.pos += 2;
                    e = Expr::Deref(Box::new(e), refs);
                    after = true;
                }
                b'$' if arrow && (code || in_text) && self.peek_at(1) == b'#' && self.peek_at(2) == b'*' => {
                    self.pos += 3;
                    return Ok(Expr::LastIndex(Array::Deref(Box::new(e), refs)));
                }
                b'$' if arrow && code => {
                    self.pos += 1;
                    let Some(Ident::Name(n)) = self.ident(Sigil::Scalar)? else { return Err(self.syntax_error()) };
                    let name = MethodName::Expr(self.scalar(&n));
                    e = self.method(e, name)?;
                    after = false;
                }
                c if arrow && code && is_word_start(c) => {
                    let end = name_end(&self.src, self.pos, true);
                    let name = MethodName::Named(normal_name(&self.src[self.pos..end]));
                    self.pos = end;
                    e = self.method(e, name)?;
                    after = false;
                }
                _ if arrow && code => return Err(self.syntax_error()),
                _ => {
                    self.pos = start;
                    return Ok(e);
                }
            }
        }
        Ok(e)
    }

    /// `->name(...)`: the position is after the name.
    fn method(&mut self, object: Expr, name: MethodName) -> Result<Expr> {
        let args = if self.next_char(self.pos) == b'(' { self.paren_arguments()? } else { Vec::new() };
        let package = self.package.clone();
        Ok(Expr::Method(Box::new(Method { object: scalar(object), name, args, package })))
    }

    // ---- words -----------------------------------------------------------------------

    /// Has a subroutine with this name been defined?
    pub(super) fn known_sub(&self, name: &[u8]) -> bool {
        match symtab::find(&self.qualify(name)).map(|g| g.code()) {
            Some(CodeRef::Native(d)) => d.is_declared(),
            None | Some(CodeRef::Missing(_)) => false,
            Some(CodeRef::Perl(_)) => true,
        }
    }

    /// Is the word at the position the start of a string like v65.66?
    fn is_version_string(&self, word: &[u8]) -> bool {
        let digits = word.strip_prefix(b"v").unwrap_or_default();
        digits.first().is_some_and(u8::is_ascii_digit)
            && digits.iter().all(|&c| c.is_ascii_digit() || c == b'_')
            && (self.peek_at(word.len()) == b'.' || !self.known_sub(word))
    }

    /// An operand that starts with a letter: a function, a keyword or a string.
    fn word_term(&mut self) -> Result<Expr> {
        let start = self.pos;
        let word = self.word().to_vec();
        let simple_end = start + word.len();
        let full_end = name_end(&self.src, start, true);
        if self.arrow_follows(full_end) && !self.src[start..full_end].contains(&b'\'') {
            self.pos = full_end;
            return Ok(Expr::Const(Sv::Str(normal_name(&self.src[start..full_end]))));
        }
        if self.is_version_string(&word) {
            return Ok(Expr::Const(self.version_string()?));
        }
        self.pos = simple_end;
        // quotes can be followed by any delimiter
        let line = self.line();
        if let Some(e) = self.quote_like(&word)? {
            self.note(line);
            return Ok(e);
        }
        if full_end > simple_end {
            if word == b"CORE" && self.rest().starts_with(b"::") {
                self.pos += 2;
                if self.rest().starts_with(b"GLOBAL::") {
                    self.pos += 8;
                } else {
                    self.is_core = true;
                }
                // (these names stand for the function even without `use feature`)
                let features = self.features;
                drop(self.features.change(true, &["fc", "say", "evalbytes", "current_sub"].map(Sv::str)));
                let term = self.word_term();
                self.features = features;
                return term;
            }
            self.pos = full_end;
            return self.name(normal_name(&self.src[start..full_end]));
        }
        let can_be_replaced = !std::mem::take(&mut self.is_core) && !IRREPLACEABLE.contains(&&word[..]);
        if can_be_replaced {
            if let Some(name) = symtab::replacement(&self.package, &word) {
                return self.replaced_function(&name);
            }
        }
        if let Some(e) = self.keyword(&word)? {
            return Ok(e);
        }
        let is_hidden = |f: &Func| match f {
            Func::DoFile | Func::Stringify | Func::Backtick => true,
            Func::Fc => !self.features.has(Feature::Fc),
            _ => false,
        };
        if let Some(f) = Func::find(&word).filter(|f| !is_hidden(f)) {
            // (a subroutine of this package isn't called)
            if can_be_replaced && self.known_sub(&word) {
                let name = String::from_utf8_lossy(&word);
                self.warning(format!("Ambiguous call resolved as CORE::{name}(), qualify as such or use &"));
            }
            return self.function(f);
        }
        self.name(word.into())
    }

    /// `q`, `qq`, `qw`, `m`, `s`...
    pub(super) fn quote_like(&mut self, word: &[u8]) -> Result<Option<Expr>> {
        if !is_quote_word(word) {
            return Ok(None);
        }
        let start = self.pos;
        while is_space(self.peek()) {
            self.pos += 1;
        }
        let c = self.peek();
        if self.eof() {
            let msg = match word {
                b"m" | b"qr" => "Search pattern not terminated",
                b"s" => "Substitution pattern not terminated",
                b"tr" | b"y" => "Transliteration pattern not terminated",
                // (Perl adds a semicolon to the source)
                _ => "Can't find string terminator \";\" anywhere before EOF",
            };
            return Err(self.fatal(msg));
        }
        // (a comment can't be a delimiter)
        if c == b'#' && self.pos > start || is_word(c) && self.pos == start {
            self.pos = start;
            return Ok(None);
        }
        Ok(Some(match word {
            b"q" => Expr::Const(Sv::Str(self.quoted(Escapes::Single, "")?.text)),
            b"qq" => {
                let q = self.quoted(Escapes::Drop, "")?;
                self.interpolate(q)?
            }
            b"qw" => {
                let q = self.quoted(Escapes::Single, "")?;
                let words = q.text.split(|&c| is_space(c)).filter(|w| !w.is_empty());
                let list = words.map(|w| Expr::Const(Sv::Str(self.source_text(w.into())))).collect();
                let list = Expr::List(list);
                return self.list_subscript(list).map(Some);
            }
            b"qx" => {
                let q = self.quoted(Escapes::Drop, "")?;
                let command = if q.open == b'\'' { Expr::Const(Sv::Str(q.text)) } else { self.interpolate(q)? };
                Expr::Func(Func::Backtick, vec![command])
            }
            b"qr" => {
                let q = self.quoted(Escapes::Keep, "Search pattern")?;
                let flags = self.modifiers("msixxnpadlu")?;
                Expr::Pattern(Box::new(self.pattern(q, &flags)?))
            }
            b"m" => {
                let q = self.quoted(Escapes::Keep, "Search pattern")?;
                self.match_operator(q)?
            }
            b"s" => self.substitution()?,
            _ => self.transliteration()?,
        }))
    }

    /// Letters after `tr`. (Others belong to what follows.)
    fn tr_modifiers(&mut self) -> String {
        let n = self.rest().iter().take_while(|c| b"cdsr".contains(c)).count();
        let m = self.src.slice(self.pos..self.pos + n);
        self.pos += n;
        m.to_text().to_string()
    }

    /// Letters after a pattern.
    fn modifiers(&mut self, allowed: &str) -> Result<String> {
        let mut m = String::new();
        while is_word(self.peek()) {
            let c = self.peek() as char;
            if !allowed.contains(c) {
                // it may be an operator that follows directly
                let w = self.word();
                if matches!(w, b"and" | b"or" | b"if" | b"unless" | b"x" | b"eq" | b"ne" | b"for" | b"foreach") {
                    break;
                }
                return Err(self.unknown_modifier(c));
            }
            m.push(c);
            self.pos += 1;
        }
        Ok(m)
    }

    fn unknown_modifier(&mut self, c: char) -> Box<super::ParseError> {
        let msg = format!("Unknown regexp modifier \"/{c}\"");
        let start = self.tokens[1];
        // (the message shows what comes before the pattern if it starts with a letter after a space)
        let is_word = self.src.get(start).is_some_and(|&c| is_word_start(c));
        if is_word && start > 0 && is_space(self.src[start - 1]) && self.tokens[0] < start {
            self.pos = start;
            return self.error(&msg);
        }
        self.error_at_line_end(&msg)
    }

    /// `m/.../`: the position is after the pattern.
    fn match_operator(&mut self, q: Quoted) -> Result<Expr> {
        let flags = self.modifiers("msixxnpadlugco")?;
        let once = (q.open == b'?').then(|| crate::perl::interp::new_single_match(&self.package));
        let pattern = self.pattern(q, &flags)?;
        Ok(Expr::Match(Box::new(Match {
            target: None,
            pattern,
            global: flags.contains('g'),
            keep_pos: flags.contains('c'),
            constant: RefCell::default(),
            once,
        })))
    }

    /// The second part of `s{...}{...}`, which may have its own delimiters.
    fn second_part(&mut self, open: u8, escapes: Escapes, what: &str) -> Result<Quoted> {
        if matches!(open, b'(' | b'[' | b'{' | b'<') {
            self.skip();
        } else {
            // the closing delimiter of the first part is the opening one of the second
            self.pos -= 1;
        }
        self.quoted(escapes, what)
    }

    fn substitution(&mut self) -> Result<Expr> {
        let pattern = self.quoted(Escapes::Keep, "Substitution pattern")?;
        let with = self.second_part(pattern.open, Escapes::Drop, "Substitution replacement")?;
        let flags = self.modifiers("msixxnpadlugcoer")?;
        let pattern = self.pattern(pattern, &flags)?;
        let with = match flags.matches('e').count() {
            0 if with.open == b'\'' => Expr::Const(Sv::Str(with.text)),
            0 => self.replacement(with)?,
            n => {
                // the replacement is code
                let outer = self.enter(with.text, with.line);
                let within = std::mem::replace(&mut self.within, Within::Code);
                let in_replacement = std::mem::replace(&mut self.in_replacement, true);
                self.open_block();
                let block = self.statements(true)?;
                self.close_block();
                self.in_replacement = in_replacement;
                self.within = within;
                self.leave(outer);
                let mut e = block_expr(block);
                for _ in 1..n {
                    e = self.eval_string(e);
                }
                e
            }
        };
        Ok(Expr::Subst(Box::new(Subst {
            target: None,
            pattern,
            with: scalar(with),
            global: flags.contains('g'),
            copy: flags.contains('r'),
        })))
    }

    fn transliteration(&mut self) -> Result<Expr> {
        let from = self.quoted(Escapes::Drop, "Transliteration pattern")?;
        let to = self.second_part(from.open, Escapes::Drop, "Transliteration replacement")?;
        let flags = self.tr_modifiers();
        self.check_escapes(&from)?;
        self.check_escapes(&to)?;
        let count_only = to.text.is_empty() && !flags.contains('d') || to.text == from.text;
        let tr = match Tr::new(&from.text, &to.text, &flags) {
            Ok(tr) => tr,
            Err(e) => return Err(self.fatal(&e.to_text())),
        };
        Ok(Expr::Trans(Box::new(Trans { target: None, tr, count_only, copy: flags.contains('r') })))
    }

    /// `eval $string`
    pub(super) fn eval_string(&mut self, src: Expr) -> Expr {
        self.evals = true;
        let (scope, ours) = self.visible();
        Expr::EvalStr(Box::new(EvalStr {
            src: scalar(src),
            scope,
            ours,
            package: self.package.clone(),
            strict: self.strict,
            warnings: self.warnings,
            features: self.features,
        }))
    }

    /// Keywords with their own syntax. The position is after the word.
    fn keyword(&mut self, word: &[u8]) -> Result<Option<Expr>> {
        if matches!(word, b"map" | b"grep" | b"sort" | b"print" | b"printf" | b"say") {
            self.note_line();
        }
        Ok(Some(match word {
            b"state" if !self.features.has(Feature::State) => return Ok(None),
            b"say" if !self.features.has(Feature::Say) => return Ok(None),
            b"my" | b"our" | b"state" => self.declaration(word)?,
            b"__SUB__" if self.features.has(Feature::CurrentSub) => Expr::CurrentSub,
            b"break" if self.features.has(Feature::Switch) => Expr::Jump(Jump::Break, None),
            b"continue" if self.features.has(Feature::Switch) && !self.arrow_follows(self.pos) => {
                Expr::Jump(Jump::Continue, None)
            }
            b"evalbytes" if self.features.has(Feature::Evalbytes) => {
                let arg = match self.next_char(self.pos) {
                    b'(' => self.paren_arguments()?.pop(),
                    _ if self.at_term() => Some(self.binary(prec::SHIFT)?),
                    _ => None,
                };
                self.eval_string(arg.unwrap_or(Expr::Topic))
            }
            b"local" => {
                self.skip();
                let is_list = self.peek() == b'(';
                let e = self.binary(prec::SHIFT)?;
                self.forget_slice(&e);
                self.check_local(&e)?;
                if !is_list {
                    self.check_missing_parentheses("local");
                }
                Expr::Local(Box::new(e))
            }
            b"sub" => self.anonymous_sub()?,
            b"do" => {
                self.skip();
                if self.peek() == b'{' {
                    Expr::Do(Box::new(self.block()?))
                } else {
                    let file = self.binary(prec::SHIFT)?;
                    Expr::Func(Func::DoFile, vec![scalar(file)])
                }
            }
            b"eval" => {
                self.skip();
                if self.peek() == b'{' {
                    Expr::Eval(Box::new(self.block()?))
                } else {
                    let arg = if self.peek() == b'(' {
                        self.paren_arguments()?.pop()
                    } else if self.at_term() {
                        Some(self.binary(prec::SHIFT)?)
                    } else {
                        None
                    };
                    self.eval_string(arg.unwrap_or(Expr::Topic))
                }
            }
            b"return" => {
                let value = if self.at_term() { Some(Box::new(self.comma_expr()?)) } else { None };
                Expr::Return(value)
            }
            b"next" => self.jump(Jump::Next)?,
            b"last" => self.jump(Jump::Last)?,
            b"redo" => self.jump(Jump::Redo)?,
            b"wantarray" => {
                self.empty_parentheses()?;
                Expr::WantArray
            }
            b"__PACKAGE__" => Expr::Const(Sv::str(&*self.package)),
            b"__FILE__" => Expr::Const(Sv::str(&*self.file)),
            b"__LINE__" => Expr::Const(Sv::from(self.line())),
            b"map" | b"grep" => self.map(word == b"grep")?,
            b"sort" => self.sort()?,
            b"print" | b"printf" | b"say" => self.print(word)?,
            b"not" => {
                self.pos -= 3;
                if self.next_char(self.pos + 3) == b'(' {
                    self.pos += 3;
                    let arg = Expr::List(self.paren_arguments()?);
                    return Ok(Some(Expr::Unary(UnOp::Not, Box::new(self.in_scalar(arg)))));
                }
                self.not()?
            }
            b"goto" => {
                self.skip();
                if self.peek() != b'&' {
                    return self.jump(Jump::Goto).map(Some);
                }
                match self.ampersand()? {
                    // (a name is allowed here with `use strict`)
                    Expr::Call(c) => Expr::GotoSub(Box::new(match c.code {
                        Callee::Expr(e, _) => Callee::Expr(e, false),
                        code => code,
                    })),
                    _ => return Err(self.syntax_error()),
                }
            }
            b"if" | b"unless" | b"while" | b"until" | b"for" | b"foreach" | b"else" | b"elsif" | b"and" | b"or"
            | b"xor" | b"eq" | b"ne" | b"lt" | b"gt" | b"le" | b"ge" | b"cmp" => {
                self.pos -= word.len();
                return Err(self.syntax_error());
            }
            _ => return Ok(None),
        }))
    }

    /// The label after `next` etc., which may be calculated.
    fn jump(&mut self, jump: Jump) -> Result<Expr> {
        self.skip();
        let word = self.word();
        let label = if !word.is_empty() && !is_operator_word(word) {
            let label = PStr::from(word);
            self.pos += label.len();
            Some(Expr::Const(Sv::Str(label)))
        } else if self.at_term() {
            Some(self.assign_expr()?)
        } else {
            None
        };
        Ok(Expr::Jump(jump, label.map(Box::new)))
    }

    /// Skip `()`.
    pub(super) fn empty_parentheses(&mut self) -> Result<()> {
        if self.next_char(self.pos) == b'(' && self.eat(b"(") {
            self.expect(b')')?;
        }
        Ok(())
    }

    /// `my $x`, `my ($x, @y)`, and the same with `our` and `state`
    /// Skip the class in `my Class $x`. It is only used by the module `fields`, for messages at compile time.
    pub(super) fn variable_type(&mut self) -> Result<()> {
        let end = name_end(&self.src, self.pos, true);
        if !is_word_start(self.peek()) || !matches!(self.next_char(end), b'$' | b'@' | b'%' | b'(') {
            return Ok(());
        }
        let class = normal_name(&self.src[self.pos..end]);
        self.pos = end;
        if !symtab::has_package(&class) {
            return Err(self.error(&format!("No such class {class}")));
        }
        self.skip();
        Ok(())
    }

    fn declaration(&mut self, how: &[u8]) -> Result<Expr> {
        self.skip();
        self.variable_type()?;
        if self.peek() != b'(' {
            let variable = self.declared_variable(how)?;
            self.check_missing_parentheses(&String::from_utf8_lossy(how));
            return Ok(variable);
        }
        self.mark();
        self.pos += 1;
        let mut list = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                b')' => {
                    self.mark();
                    self.pos += 1;
                    self.skip();
                    if how == b"state" && self.peek() == b'=' && !matches!(self.peek_at(1), b'=' | b'~') {
                        self.mark();
                        self.pos += 1;
                        self.assign_expr()?;
                        self.skip();
                        self.mark();
                        self.pos = (self.pos + 1).min(self.src.len());
                        // (Perl notices this twice)
                        let e = self.error("Initialization of state variables in list currently forbidden");
                        self.notes.push(Note::Error(PStr::copy_from(&e.text)));
                        return Err(e);
                    }
                    return Ok(Expr::List(list));
                }
                b',' => {
                    self.mark();
                    self.pos += 1;
                }
                _ if self.word() == b"undef" => {
                    self.pos += 5;
                    list.push(Expr::Const(Sv::Undef));
                }
                _ => list.push(self.declared_variable(how)?),
            }
        }
    }

    /// Warn about "my $a, $b;", which declares only the first variable. (Perl looks at the text after the comma for this, and
    /// knows only one line of a file.)
    fn check_missing_parentheses(&mut self, word: &str) {
        let is_space = |c: &u8| matches!(c, b' ' | b'\t' | b'\n');
        let is_name = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | 0x80..);
        let after = |text: &[u8], is_part: &dyn Fn(&u8) -> bool| text.iter().take_while(|c| is_part(c)).count();
        let rest = self.rest();
        let Some(mut text) = rest[after(rest, &is_space)..].strip_prefix(b",") else { return };
        if self.reads_lines() {
            text = text.split_inclusive(|c| *c == b'\n').next().unwrap_or_default();
        }
        let is_between = |c: &u8| *c == b',' || is_space(c);
        text = &text[after(text, &is_between)..];
        let mut has_variable = false;
        while let [b'@' | b'%' | b'$' | b'*', name @ ..] = text
            && name.first().is_some_and(is_name)
        {
            has_variable = true;
            text = &name[after(name, &is_name)..];
            text = &text[after(text, &is_between)..];
        }
        if has_variable && matches!(text.first(), Some(b';' | b'=')) {
            self.warning(format!("Parentheses missing around \"{word}\" list"));
        }
    }

    fn declared_variable(&mut self, how: &[u8]) -> Result<Expr> {
        let Some(sigil) = Sigil::of(Some(self.peek())) else { return Err(self.syntax_error()) };
        self.mark();
        self.pos += 1;
        self.skip();
        let end = name_end(&self.src, self.pos, true);
        if end == self.pos {
            return Err(self.syntax_error());
        }
        let name = normal_name(&self.src[self.pos..end]);
        self.pos = end;
        if sigil == Sigil::Array {
            self.skip();
        }
        self.note_line();
        if how == b"our" {
            let g = self.declare_our(sigil, &name);
            return Ok(match sigil {
                Sigil::Scalar => Expr::Pkg(g),
                Sigil::Array => Expr::Array(Array::Pkg(g)),
                Sigil::Hash => Expr::Hash(Hash::Pkg(g)),
            });
        }
        if name.windows(2).any(|w| w == b"::") {
            let msg = format!("\"my\" variable {}{name} can't be in a package", sigil.char());
            return Err(self.error(&msg));
        }
        let words = self.attributes()?;
        self.check_variable_attributes(sigil, words)?;
        let slot = self.declare(sigil, &name);
        if how == b"state" {
            let v = super::new_variable(sigil);
            self.unit().statics.push((slot, v));
            let variable = match sigil {
                Sigil::Scalar => Expr::Lex(slot),
                Sigil::Array => Expr::Array(Array::Lex(slot)),
                Sigil::Hash => Expr::Hash(Hash::Lex(slot)),
            };
            self.skip();
            if self.peek() != b'=' || matches!(self.peek_at(1), b'=' | b'~') {
                return Ok(variable);
            }
            // (it gets its value only once)
            let done = self.unit().new_slot(PStr::EMPTY);
            self.unit().statics.push((done, super::new_variable(Sigil::Scalar)));
            return Ok(Expr::Once(done, Box::new((variable, Expr::Const(Sv::Undef)))));
        }
        Ok(match sigil {
            Sigil::Scalar => Expr::My(slot),
            Sigil::Array => Expr::Array(Array::My(slot)),
            Sigil::Hash => Expr::Hash(Hash::My(slot)),
        })
    }

    /// `map` and `grep`: the position is after the word.
    fn map(&mut self, grep: bool) -> Result<Expr> {
        self.skip();
        let paren = self.eat(b"(");
        self.skip();
        let body = if self.peek() == b'{' && !self.is_anon_hash() {
            let b = self.argument_block()?;
            // (a comma isn't allowed here, but Perl doesn't complain in all cases)
            self.eat(b",");
            MapBody::Block(b)
        } else {
            let e = self.assign_expr()?;
            self.skip();
            if !self.at_comma() {
                return Err(self.syntax_error());
            }
            self.pos += if self.peek() == b',' { 1 } else { 2 };
            MapBody::Expr(e)
        };
        let list = Expr::List(self.arguments()?);
        if paren {
            self.expect(b')')?;
        }
        Ok(Expr::Map(Box::new(Map { grep, body, list })))
    }

    /// `sort`: the position is after the word.
    fn sort(&mut self) -> Result<Expr> {
        self.skip();
        let paren = self.eat(b"(");
        self.skip();
        let vars = [b"a", b"b"].map(|n| symtab::glob(&self.qualify(n)));
        let mut order = Order::Str;
        let word = &self.src[self.pos..name_end(&self.src, self.pos, true)];
        if self.peek() == b'{' && !self.is_anon_hash() {
            order = self.sort_block(&vars)?;
        } else if self.peek() == b'$' && is_word_start(self.peek_at(1)) {
            // `sort $code @list`
            let end = name_end(&self.src, self.pos + 1, true);
            if self.is_operand_after(end) || self.next_char(end) == b'(' {
                let name = normal_name(&self.src[self.pos + 1..end]);
                self.pos = end;
                order = Order::Sub(Callee::Expr(self.scalar(&name), false));
            }
        } else if is_word_start(self.peek())
            && Func::find(word).is_none()
            && !self.is_keyword(word)
            && self.is_sort_order(self.pos + word.len())
            // (`sort(foo(...))` is a call)
            && !(paren && self.src.get(self.pos + word.len()) == Some(&b'('))
        {
            let name = normal_name(word);
            self.pos += word.len();
            if paren && name.iter().all(u8::is_ascii_lowercase) {
                let name = name.to_text();
                self.warning(format!("Unquoted string \"{name}\" may clash with future reserved word"));
            }
            order = Order::Sub(Callee::Named(symtab::glob(&self.qualify(&name))));
        }
        self.eat(b",");
        let list = Expr::List(self.arguments()?);
        if paren {
            self.expect(b')')?;
        }
        let [a, b] = vars;
        Ok(Expr::Sort(Box::new(Sort { order, list, vars: (a, b) })))
    }

    /// Is a word after `sort` the name of a subroutine that compares? It is if a list follows.
    fn is_sort_order(&self, end: usize) -> bool {
        let next = self.after_space(end);
        match self.src.get(next).copied().unwrap_or(0) {
            b'@' | b'$' | b'%' | b'"' | b'\'' | b'(' | b'[' | b'\\' | b'0'..=b'9' => true,
            c if is_word_start(c) => !is_operator_word(&self.src[next..name_end(&self.src, next, false)]),
            _ => false,
        }
    }

    /// The block of a sort. The usual comparisons are recognized.
    fn sort_block(&mut self, vars: &[Rc<symtab::Glob>; 2]) -> Result<Order> {
        let block = self.argument_block()?;
        if let [Stmt { op: StmtOp::Expr(Expr::Binary(op, args)), .. }] = &block.stmts[..] {
            if let (Expr::Pkg(x), Expr::Pkg(y)) = (&args.0, &args.1) {
                let same = |g: &Rc<symtab::Glob>, i: usize| Rc::ptr_eq(g, &vars[i]);
                let reverse = same(x, 1) && same(y, 0);
                if same(x, 0) && same(y, 1) || reverse {
                    match (op, reverse) {
                        (BinOp::NumCmp, false) => return Ok(Order::Num),
                        (BinOp::NumCmp, true) => return Ok(Order::NumRev),
                        (BinOp::StrCmp, false) => return Ok(Order::Str),
                        (BinOp::StrCmp, true) => return Ok(Order::StrRev),
                        _ => {}
                    }
                }
            }
        }
        Ok(Order::Block(block))
    }

    /// `print`, `printf` and `say`: the position is after the word.
    fn print(&mut self, word: &[u8]) -> Result<Expr> {
        self.skip();
        let paren = self.peek() == b'(';
        if paren {
            self.mark();
            self.pos += 1;
            self.skip();
        }
        let to = self.print_handle()?;
        let mut args = if paren && self.next_char(self.pos) != b')' {
            match self.full_expr()? {
                Expr::List(l) => l,
                e => vec![e],
            }
        } else if paren {
            Vec::new()
        } else {
            self.arguments()?
        };
        if paren {
            self.expect(b')')?;
        }
        if args.is_empty() {
            args.push(Expr::Topic);
        }
        Ok(Expr::Print(Box::new(Print { to, args, format: word == b"printf", newline: word == b"say" })))
    }

    /// The file handle after `print`, if there is one.
    fn print_handle(&mut self) -> Result<Option<Expr>> {
        let c = self.peek();
        if c == b'{' {
            let b = self.argument_block()?;
            return Ok(Some(scalar(block_expr(b))));
        }
        if is_word_start(c) {
            let end = name_end(&self.src, self.pos, true);
            let name = normal_name(&self.src[self.pos..end]);
            let next = self.next_char(end);
            let is_word = is_operator_word(&name) || self.is_keyword(&name);
            let known = is_word || Func::find(&name).is_some() || self.known_sub(&name);
            let is_call = self.src.get(end) == Some(&b'(');
            let is_operator = is_call || matches!(next, b',' | b'.' | b'=' | b'+' | b'*' | b'?' | b'|' | b':')
                || next == b'-' && self.src[end..].windows(2).find(|w| w[0] == b'-').is_some_and(|w| w[1] == b'>');
            if known || is_operator || name.starts_with(b"__") {
                return Ok(None);
            }
            self.pos = end;
            return Ok(Some(Expr::Glob(self.handle(&name))));
        }
        // a variable followed by the start of another operand
        if c == b'$' && is_word_start(self.peek_at(1)) {
            let end = name_end(&self.src, self.pos + 1, true);
            if self.is_operand_after(end) || self.next_char(end) == b'(' {
                let name = normal_name(&self.src[self.pos + 1..end]);
                self.pos = end;
                return Ok(Some(self.scalar(&name)));
            }
        }
        Ok(None)
    }

    /// Does another operand follow after a variable that ends at a position? There must be a space between them.
    fn is_operand_after(&self, end: usize) -> bool {
        if !self.src.get(end).is_some_and(|&c| is_space(c)) {
            return false;
        }
        let i = self.after_space(end);
        let at = |n: usize| self.src.get(i + n).copied().unwrap_or(0);
        let next = at(1);
        match at(0) {
            b'$' | b'@' | b'"' | b'\'' | b'`' | b'0'..=b'9' => true,
            b'&' | b'*' | b'%' => is_word_start(next),
            b'.' => next.is_ascii_digit(),
            b'?' | b'-' | b'+' | b'/' => !is_space(next) && next != b'=' && next != b'/',
            b'<' => next == b'<' && !is_space(at(2)) && at(2) != b'=',
            c if is_word_start(c) => !is_operator_word(&self.src[i..name_end(&self.src, i, false)]),
            _ => false,
        }
    }

    /// `system { $program } @args`: the program may have another name for itself. `None` if there are only arguments.
    fn program_arguments(&mut self) -> Result<Option<Vec<Expr>>> {
        let start = self.pos;
        let paren = self.eat(b"(");
        self.skip();
        let is_variable = self.peek() == b'$' && is_word_start(self.peek_at(1)) && {
            self.is_operand_after(name_end(&self.src, self.pos + 1, true))
        };
        if self.peek() != b'{' && !is_variable {
            self.pos = start;
            return Ok(None);
        }
        let program = if is_variable { self.dollar()? } else { block_expr(self.argument_block()?) };
        let mut args = vec![scalar(program)];
        args.extend(self.arguments()?);
        if paren {
            self.expect(b')')?;
        }
        Ok(Some(args))
    }

    /// A built-in function: the position is after its name.
    fn function(&mut self, f: Func) -> Result<Expr> {
        if f.kind() == FuncKind::List {
            self.note_line();
        }
        self.skip();
        if matches!(f, Func::System | Func::Exec) {
            if let Some(args) = self.program_arguments()? {
                return Ok(Expr::Func(if f == Func::Exec { Func::ExecFile } else { Func::SystemFile }, args));
            }
        }
        let paren = self.peek() == b'(';
        let mut args = match f.kind() {
            _ if paren => {
                if f == Func::Defined || f == Func::Exists {
                    self.sub_argument(true)?
                } else {
                    self.function_arguments()?
                }
            }
            FuncKind::None => Vec::new(),
            FuncKind::Unary | FuncKind::Topic => {
                // (these may be followed by the operator //)
                let is_short = matches!(
                    f,
                    Func::Shift | Func::Pop | Func::Pos | Func::Readline | Func::Readlink | Func::Umask | Func::Undef
                );
                let defined_or = is_short && (self.rest().starts_with(b"//") || self.rest().starts_with(b"~~"));
                if !defined_or && self.at_term() {
                    if matches!(f, Func::Defined | Func::Exists) {
                        self.sub_argument(false)?
                    } else if f == Func::Require {
                        vec![self.required()?]
                    } else {
                        vec![self.binary(prec::SHIFT)?]
                    }
                } else {
                    Vec::new()
                }
            }
            FuncKind::List => self.arguments()?,
        };
        if f == Func::Scalar && args.len() > 1 {
            // (the last item is the value of a list)
            args = vec![self.in_scalar(Expr::List(args))];
        }
        let (min, max) = f.arity();
        if args.len() < min || args.len() > max {
            return Err(self.wrong_number(args.len() < min, f.desc(), paren));
        }
        if args.is_empty() && f.kind() == FuncKind::Topic {
            args.push(Expr::Topic);
        }
        if f == Func::Eof && paren && args.is_empty() {
            return Ok(Expr::Func(Func::EofAll, args));
        }
        match f {
            Func::Open | Func::Close | Func::Opendir | Func::Readdir | Func::Closedir | Func::Binmode | Func::Eof
            | Func::Fileno | Func::Seek | Func::Tell | Func::Read | Func::Readline | Func::Truncate
            | Func::Select | Func::Stat | Func::Lstat | Func::Sysopen | Func::Sysread | Func::Syswrite
            | Func::Sysseek | Func::Getc | Func::Flock | Func::Rewinddir | Func::Telldir | Func::Seekdir
            | Func::Write | Func::Pipe => {
                // (a string is the name of a file for some of these)
                let is_named = !matches!(f, Func::Stat | Func::Lstat | Func::Truncate) && !(f == Func::Select && args.len() > 1);
                if let Some(a) = args.first_mut() {
                    match a {
                        Expr::Const(name) if is_named && !name.to_pstr().is_empty() => {
                            *a = Expr::Glob(self.handle(&name.to_pstr()));
                        }
                        _ => self.handle_name(a),
                    }
                }
                if let (Func::Pipe, [_, write]) = (f, &mut args[..]) {
                    self.handle_name(write);
                }
            }
            Func::Split => self.split_arguments(&mut args),
            Func::Push | Func::Unshift | Func::Splice | Func::Pop | Func::Shift => {
                if let Some(a) = args.first() {
                    if !matches!(a, Expr::Array(_) | Expr::List(_)) {
                        let msg = format!("Experimental {} on scalar is now forbidden", f.name());
                        return Err(self.error(&msg));
                    }
                }
            }
            Func::Undef => {
                if let Some(Expr::Call(c)) = args.first_mut() {
                    // `undef &foo`
                    if let Callee::Named(g) = &c.code {
                        args[0] = Expr::CodeRef(g.clone());
                    }
                }
            }
            _ => {}
        }
        if matches!(f, Func::Shift | Func::Pop) && args.is_empty() && self.units.len() == self.base + 1 {
            // (within a string for `eval`, this isn't `@_` of the subroutine that runs it)
            args.push(Expr::Array(Array::Pkg(symtab::glob(b"main::ARGV"))));
        }
        Ok(if f == Func::Glob { glob_call(args) } else { Expr::Func(f, args) })
    }

    /// The argument of `defined` and `exists`: a subroutine isn't called.
    fn sub_argument(&mut self, paren: bool) -> Result<Vec<Expr>> {
        let mut args = if paren { self.paren_arguments()? } else { vec![self.binary(prec::SHIFT)?] };
        if let Some(Expr::Call(c)) = args.first() {
            if c.same_args {
                let a = match args.remove(0) {
                    Expr::Call(c) => match c.code {
                        Callee::Named(g) => Expr::CodeRef(g),
                        Callee::Expr(e, _) => Expr::CodeDeref(Box::new(e)),
                    },
                    e => e,
                };
                args.push(a);
            }
        }
        Ok(args)
    }

    /// The argument of `require`: a module or version.
    fn required(&mut self) -> Result<Expr> {
        if is_word_start(self.peek()) && !(self.peek() == b'v' && self.peek_at(1).is_ascii_digit()) {
            let end = name_end(&self.src, self.pos, true);
            if self.next_char(end) != b'(' {
                let name = normal_name(&self.src[self.pos..end]);
                self.pos = end;
                // (from now on, this is the name of a package: `import Foo::Bar` can follow)
                symtab::glob(&[&name[..], b"::"].concat());
                let path = name.to_text().replace("::", "/") + ".pm";
                return Ok(Expr::Const(Sv::Str(path.into())));
            }
        }
        self.binary(prec::SHIFT)
    }

    /// The first argument of `split` is a pattern.
    fn split_arguments(&mut self, args: &mut Vec<Expr>) {
        if args.is_empty() {
            args.push(Expr::Const(Sv::str(" ")));
        }
        let first = std::mem::replace(&mut args[0], Expr::List(Vec::new()));
        args[0] = match first {
            Expr::Match(m) if m.target.is_none() => Expr::Pattern(Box::new(m.pattern)),
            Expr::Const(v) if v.str_eq(" ") => Expr::Const(v),
            Expr::Pattern(p) => Expr::Pattern(p),
            e => Expr::Pattern(Box::new(Pattern::from_value(scalar(e)))),
        };
        if args.len() < 2 {
            args.push(Expr::Topic);
        }
    }

    /// A call of the subroutine that takes the place of a built-in function: the position is after its name.
    fn replaced_function(&mut self, name: &PStr) -> Result<Expr> {
        self.note_line();
        let code = Callee::Named(symtab::glob(name));
        if self.next_char(self.pos) == b'(' {
            let args = self.paren_arguments()?;
            let args = self.apply_prototype(&code, args, true);
            return Ok(self.call_expr(code, args, false));
        }
        self.skip();
        self.call_without_parens(code)
    }

    /// A name that isn't a keyword: a subroutine, a class or a string.
    fn name(&mut self, name: PStr) -> Result<Expr> {
        self.note_line();
        let end = self.pos;
        // `Class::->method`
        if let Some(class) = name.strip_suffix(b"::") {
            return Ok(Expr::Const(Sv::from(class)));
        }
        let next = self.next_char(end);
        let g = symtab::glob(&self.qualify(&name));
        if next == b'(' {
            let code = Callee::Named(g);
            let args = self.paren_arguments()?;
            let args = self.apply_prototype(&code, args, true);
            return Ok(self.call_expr(code, args, false));
        }
        self.skip();
        let known = self.known_sub(&name);
        if self.rest().starts_with(b"->") && !(known && !name.windows(2).any(|w| w == b"::")) {
            return Ok(Expr::Const(Sv::Str(name)));
        }
        if known && !self.is_before_class(&g) {
            return self.call_without_parens(Callee::Named(g));
        }
        if matches!(&name[..], b"STDIN" | b"STDOUT" | b"STDERR" | b"DATA" | b"ARGV") {
            return Ok(Expr::Glob(self.handle(&name)));
        }
        if name.starts_with(b"Image::ExifTool::") && self.at_term() {
            // a function of ExifTool that doesn't exist here
            return self.call_without_parens(Callee::Named(g));
        }
        if let Some(object) = self.indirect_object()? {
            let args = if self.peek() == b'(' { self.paren_arguments()? } else { self.arguments()? };
            let package = self.package.clone();
            return Ok(Expr::Method(Box::new(Method { object, name: MethodName::Named(name), args, package })));
        }
        self.pos = end;
        if self.strict.subs {
            // (this is an error unless it turns out to be a file handle)
            self.barewords.push((name.clone(), 0));
        }
        Ok(Expr::Func(Func::Stringify, vec![Expr::Const(Sv::Str(name))]))
    }

    /// Does the name of a class follow a word that is the name of a subroutine? Then this is a method: `new Class`.
    fn is_before_class(&self, sub: &Rc<Glob>) -> bool {
        if !is_word_start(self.peek()) {
            return false;
        }
        let end = name_end(&self.src, self.pos, true);
        let class = normal_name(&self.src[self.pos..end]);
        let is_other = is_operator_word(&class)
            || Func::find(&class).is_some()
            || self.is_keyword(&class)
            || is_quote_word(&class)
            || self.known_sub(&class);
        // (the argument can be the name of a file handle)
        let is_handle = || sub.code().prototype().is_some_and(|p| p.iter().find(|c| **c != b';') == Some(&b'*'));
        !is_other && !self.arrow_follows(end) && objects::package_exists(&class.to_text()) && !is_handle()
    }

    /// The object of a method call after the name of the method: `new Class(...)`, `foo $object`.
    /// Perl takes any unknown word for a method if a variable, a block or another word follows.
    fn indirect_object(&mut self) -> Result<Option<Expr>> {
        let c = self.peek();
        let object = if c == b'$' && is_word_start(self.peek_at(1)) {
            self.mark();
            let end = name_end(&self.src, self.pos + 1, true);
            let name = normal_name(&self.src[self.pos + 1..end]);
            self.pos = end;
            self.scalar(&name)
        } else if c == b'{' {
            block_expr(self.block()?)
        } else if is_word_start(c) {
            let end = name_end(&self.src, self.pos, true);
            let class = normal_name(&self.src[self.pos..end]);
            let is_known = is_operator_word(&class)
                || Func::find(&class).is_some()
                || self.is_keyword(&class)
                || is_quote_word(&class)
                || self.known_sub(&class);
            if is_known || self.arrow_follows(end) {
                return Ok(None);
            }
            self.mark();
            self.pos = end;
            Expr::Const(Sv::Str(class))
        } else {
            return Ok(None);
        };
        self.skip();
        Ok(Some(scalar(object)))
    }

    /// A word that is an argument of a function for files is the name of a file handle.
    fn handle_name(&mut self, e: &mut Expr) {
        let name = match e {
            Expr::Func(Func::Stringify, l) => match &l[..] {
                [Expr::Const(Sv::Str(name))] => name.clone(),
                _ => return,
            },
            _ => return,
        };
        if let Some(i) = self.barewords.iter().rposition(|b| b.0 == name) {
            self.barewords.remove(i);
        }
        *e = self.bareword_handle(&name);
    }

    /// The prototype of a subroutine that has been defined.
    fn prototype(&self, code: &Callee) -> Option<PStr> {
        match code {
            Callee::Named(g) => g.code().prototype(),
            _ => None,
        }
    }

    /// Call of a subroutine that has been defined before, without parentheses.
    fn call_without_parens(&mut self, code: Callee) -> Result<Expr> {
        let args = match self.prototype(&code) {
            Some(p) if p.is_empty() => Vec::new(),
            Some(p) if matches!(&p[..], b"$" | b"_" | b";$") => {
                if self.at_term() { vec![self.binary(prec::SHIFT)?] } else { Vec::new() }
            }
            Some(p) if p.first() == Some(&b'&') && self.peek() == b'{' => {
                // a block as the first argument is an anonymous subroutine
                let mut args = vec![self.sub_body(None)?];
                self.eat(b",");
                args.extend(self.arguments()?);
                args
            }
            _ => self.arguments()?,
        };
        let args = self.apply_prototype(&code, args, false);
        Ok(self.call_expr(code, args, false))
    }

    /// Give the arguments the context that is required by the prototype. A wrong number of them is
    /// an error.
    fn apply_prototype(&mut self, code: &Callee, mut args: Vec<Expr>, paren: bool) -> Vec<Expr> {
        let Some(proto) = self.prototype(code) else { return args };
        let (min, max) = prototypes::arity(&proto);
        if let (Callee::Named(g), true) = (code, args.len() < min || args.len() > max) {
            let e = self.wrong_number(args.len() < min, g.code().name(), paren);
            self.notes.push(Note::Error(e.text.into()));
            return args;
        }
        let mut p = proto.iter().copied().filter(|c| !matches!(c, b';' | b' ')).peekable();
        let name = match code {
            Callee::Named(g) => g.code().name().to_string(),
            Callee::Expr(..) => String::new(),
        };
        for (i, a) in args.iter_mut().enumerate() {
            let wanted = match p.next() {
                Some(b'$' | b'_') => {
                    if !is_single(a) {
                        let e = std::mem::replace(a, Expr::List(Vec::new()));
                        *a = Expr::Func(Func::Scalar, vec![scalar(e)]);
                    }
                    continue;
                }
                // (a word is the name of a file, and a symbol becomes a reference)
                Some(b'*') => {
                    self.take_bareword(a);
                    if matches!(a, Expr::Glob(_) | Expr::GlobDeref(..)) {
                        let e = std::mem::replace(a, Expr::Const(Sv::Undef));
                        *a = Expr::Ref(Box::new(e));
                    }
                    continue;
                }
                Some(b'+') if matches!(a, Expr::Array(_) | Expr::Hash(_)) => vec![b'@', b'%'],
                Some(b'+' | b'&') => continue,
                Some(b'\\') => match p.next() {
                    // the array or hash is passed as a reference
                    Some(b'[') => std::iter::from_fn(|| p.next().filter(|c| *c != b']')).collect(),
                    Some(c) => vec![c],
                    None => break,
                },
                _ => break,
            };
            let is_it = |c: &u8| match c {
                b'@' => matches!(a, Expr::Array(_)),
                b'%' => matches!(a, Expr::Hash(_)),
                b'&' => matches!(a, Expr::Call(c) if c.same_args) || matches!(a, Expr::CodeRef(_)),
                b'*' => matches!(a, Expr::Glob(_) | Expr::GlobDeref(..)),
                // (all other variables, and what can be assigned to)
                _ => !matches!(a, Expr::Array(_) | Expr::Hash(_) | Expr::Const(_) | Expr::Interp(_) | Expr::Concat(_)
                    | Expr::Binary(..) | Expr::AnonArray(_) | Expr::AnonHash(_) | Expr::AnonSub(_) | Expr::Ref(_)),
            };
            if !wanted.iter().any(is_it) {
                let what = match &wanted[..] {
                    [b'@'] => "array".to_string(),
                    [b'%'] => "hash".to_string(),
                    [b'&'] => "subroutine".to_string(),
                    [b'*'] => "symbol".to_string(),
                    [_] => "scalar".to_string(),
                    list => format!("one of {}", String::from_utf8_lossy(list)),
                };
                let msg = format!("Type of arg {} to {name} must be {what} (not {})", i + 1, description(a));
                let e = self.error_for_arguments(&msg, paren);
                self.notes.push(Note::Error(e.text.into()));
                continue;
            }
            let e = std::mem::replace(a, Expr::List(Vec::new()));
            *a = reference(e);
        }
        if args.len() + 1 == max && proto.last() == Some(&b'_') || args.is_empty() && &proto[..] == b"_" {
            args.push(Expr::Topic);
        }
        args
    }

    /// A word that has no meaning is a string where the name of a file is allowed.
    fn take_bareword(&mut self, e: &mut Expr) {
        let Expr::Func(Func::Stringify, l) = e else { return };
        let [Expr::Const(Sv::Str(name))] = &l[..] else { return };
        let name = name.clone();
        if let Some(i) = self.barewords.iter().rposition(|b| b.0 == name) {
            self.barewords.remove(i);
        }
        *e = Expr::Const(Sv::Str(name));
    }

    /// The error for a call with the wrong number of arguments. The position is after them.
    fn wrong_number(&mut self, too_few: bool, name: &str, paren: bool) -> Box<ParseError> {
        let kind = if too_few { "Not enough" } else { "Too many" };
        self.error_for_arguments(&format!("{kind} arguments for {name}"), paren)
    }

    fn error_for_arguments(&mut self, msg: &str, paren: bool) -> Box<ParseError> {
        self.skip();
        let end = self.pos;
        if !paren {
            self.mark();
            if !self.eof() {
                self.pos += 1;
            }
        }
        let e = self.error(msg);
        self.pos = end;
        e
    }

    /// Is the `{` at the current position the start of an anonymous hash rather than of a
    /// block? Perl guesses from what comes first.
    pub(super) fn is_anon_hash(&self) -> bool {
        let s = &self.src[..];
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let mut i = self.pos + 1;
        while is_space(at(i)) {
            i += 1;
        }
        let first = at(i);
        match first {
            b'}' => return true,
            b'\'' | b'"' | b'`' => {
                i += 1;
                while i < s.len() && at(i) != first {
                    i += if at(i) == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            c if is_word(c) => {
                i = name_end(s, i, false);
            }
            _ => return false,
        }
        while is_space(at(i)) {
            i += 1;
        }
        at(i) == b',' && !first.is_ascii_lowercase() || at(i) == b'=' && at(i + 1) == b'>'
    }
}

/// An expression for a scalar context: parentheses around a single value have no effect.
pub(super) fn scalar(e: Expr) -> Expr {
    match e {
        Expr::List(mut l) if l.len() == 1 => scalar(l.remove(0)),
        e => e,
    }
}

/// What an expression is in messages (`OP_DESC` in the source of Perl).
fn description(e: &Expr) -> String {
    match e {
        Expr::Const(Sv::Undef) => "undef operator",
        Expr::Const(_) => "constant item",
        // (a word without quotes)
        Expr::Func(Func::Stringify, args) if matches!(&args[..], [Expr::Const(_)]) => "constant item",
        Expr::Interp(_) => "string",
        Expr::Concat(_) => BinOp::Concat.desc(),
        Expr::Binary(op, _) => op.desc(),
        Expr::Unary(op, _) => op.desc(),
        Expr::Match(_) => "pattern match (m//)",
        Expr::Subst(_) => "substitution (s///)",
        Expr::Trans(_) => "transliteration (tr///)",
        Expr::Func(f, _) => f.desc(),
        Expr::Logic(Logic::And, _) => "logical and (&&)",
        Expr::Logic(Logic::Or, _) => "logical or (||)",
        Expr::Logic(Logic::Defined, _) => "defined or (//)",
        Expr::AnonArray(_) => "anonymous array ([])",
        Expr::AnonHash(_) => "anonymous hash ({})",
        Expr::AnonSub(_) => "reference to anonymous subroutine",
        Expr::Ref(_) | Expr::CodeRef(_) => "single ref constructor",
        Expr::Lex(_) | Expr::My(_) => "private variable",
        Expr::Pkg(_) | Expr::Topic | Expr::Deref(..) | Expr::Group(_) | Expr::Special(_) => "scalar dereference",
        Expr::Array(Array::Lex(_) | Array::My(_)) => "private array",
        Expr::Array(_) => "array dereference",
        Expr::Hash(Hash::Lex(_) | Hash::My(_)) => "private hash",
        Expr::Hash(_) => "hash dereference",
        Expr::Index(_) => "array element",
        Expr::Key(_) => "hash element",
        Expr::Slice(_) => "array slice",
        Expr::KeySlice(_) => "hash slice",
        Expr::KeyPairs(_) => "key/value hash slice",
        Expr::IndexPairs(_) => "index/value array slice",
        Expr::Do(_) => "do block",
        Expr::Eval(_) => "eval {block} exit",
        Expr::EvalStr(_) => "eval \"string\"",
        Expr::WantArray => "wantarray",
        Expr::Sort(_) => "sort",
        Expr::ReadLine(_) => "<HANDLE>",
        Expr::IncDec(op, _) => op.desc(),
        Expr::Call(_) | Expr::Method(_) => "subroutine entry",
        Expr::Cond(_) => "conditional expression",
        Expr::List(_) => "list",
        Expr::Map(m) if m.grep => "grep iterator",
        Expr::Map(_) => "map iterator",
        Expr::Assign(_) => "scalar assignment",
        Expr::AssignList(_) => "list assignment",
        _ => "scalar",
    }
    .to_string()
}

/// The variable of an assignment to one that is declared with `state`.
fn state_variable(assignment: &Expr) -> Expr {
    let (Expr::Assign(b) | Expr::AssignList(b)) = assignment else { return Expr::Const(Sv::Undef) };
    match &b.0 {
        Expr::Lex(s) => Expr::Lex(*s),
        Expr::Array(Array::Lex(s)) => Expr::Array(Array::Lex(*s)),
        Expr::Hash(Hash::Lex(s)) => Expr::Hash(Hash::Lex(*s)),
        _ => Expr::Const(Sv::Undef),
    }
}

/// A subscript in messages.
fn shown_key(e: &Expr) -> String {
    match e {
        Expr::Const(Sv::Str(s)) => String::from_utf8_lossy(&shown_text(s)).into_owned(),
        Expr::Const(v) => v.to_text(),
        Expr::List(l) if l.len() == 1 => shown_key(&l[0]),
        _ => "...".to_string(),
    }
}

/// Can this function return more than one value?
fn returns_list(f: Func) -> bool {
    use Func::*;
    matches!(
        f,
        Backtick | Caller | Each | Exec | Glob | Gmtime | Keys | Localtime | Lstat | Readdir | Reverse | Split | Stat
            | System | Times | Values
    )
}

/// Is this a comparison of numbers without parentheses? (Perl replaces those of constants.)
/// Built-in functions that a subroutine with this name can't replace.
const IRREPLACEABLE: &[&[u8]] = &[
    b"chomp", b"chop", b"defined", b"delete", b"each", b"eval", b"exists", b"goto", b"grep", b"last", b"local", b"map",
    b"my", b"next", b"our", b"pos", b"print", b"printf", b"prototype", b"redo", b"return", b"say", b"scalar", b"sort",
    b"split", b"state", b"study", b"sub", b"tie", b"tied", b"undef", b"untie",
];

fn is_comparison(e: &Expr) -> bool {
    use BinOp::{NumCmp, NumEq, NumGe, NumGt, NumLe, NumLt, NumNe};
    let Expr::Binary(op, b) = e else { return false };
    let is_constant = matches!(**b, (Expr::Const(_), Expr::Const(_)));
    matches!(op.base(), NumLt | NumGt | NumLe | NumGe | NumEq | NumNe | NumCmp) && !is_constant
}

/// Does an expression have the same single value in list and scalar context?
fn is_single(e: &Expr) -> bool {
    match e {
        Expr::Const(_) | Expr::Interp(_) | Expr::Concat(_) | Expr::Lex(_) | Expr::My(_) | Expr::Pkg(_)
        | Expr::Topic | Expr::Group(_) | Expr::Special(_) | Expr::Deref(..) | Expr::LastIndex(_) | Expr::Index(_)
        | Expr::Key(_) | Expr::CodeRef(_) | Expr::AnonArray(_) | Expr::AnonHash(_) | Expr::AnonSub(_)
        | Expr::Binary(..) | Expr::Chain(_) | Expr::Unary(..) => true,
        Expr::Ref(e) => !matches!(**e, Expr::List(_)),
        _ => false,
    }
}

/// The value of `$!` is the number of the error where a number is needed.
fn errno_number(e: Expr) -> Expr {
    match e {
        Expr::Special(Special::Errno) => Expr::Special(Special::ErrnoNumber),
        e => e,
    }
}

/// A call of `glob`, with a number that tells it apart from others: in scalar context each one goes through its own
/// list of names.
fn glob_call(mut args: Vec<Expr>) -> Expr {
    thread_local! {
        static LAST: Cell<i64> = const { Cell::new(0) };
    }
    LAST.set(LAST.get() + 1);
    args.push(Expr::Const(Sv::Int(LAST.get())));
    Expr::Func(Func::Glob, args)
}

/// `\...`
fn reference(e: Expr) -> Expr {
    match e {
        Expr::Call(c) if c.same_args => match c.code {
            Callee::Named(g) => Expr::CodeRef(g),
            Callee::Expr(e, _) => Expr::CodeDeref(Box::new(e)),
        },
        // the reference is distributed over the list
        Expr::List(l) if !(l.len() == 1 && matches!(l[0], Expr::Array(_))) => {
            Expr::List(l.into_iter().map(reference).collect())
        }
        e => Expr::Ref(Box::new(e)),
    }
}

/// `a && b`: operands of the same operator are collected in one list.
/// Is something assigned to this in list context?
pub(super) fn is_list(e: &Expr) -> bool {
    match e {
        Expr::List(_)
        | Expr::Array(_)
        | Expr::Hash(_)
        | Expr::Slice(_)
        | Expr::KeySlice(_)
        | Expr::IndexPairs(_)
        | Expr::KeyPairs(_) => true,
        Expr::Local(e) => is_list(e),
        Expr::Cond(b) => is_list(&b.1),
        _ => false,
    }
}

/// The value of a block that contains only an expression doesn't need its own scope.
pub(super) fn block_expr(mut b: Block) -> Expr {
    if b.stmts.len() == 1 {
        match b.stmts.pop() {
            Some(Stmt { op: StmtOp::Expr(e), .. }) if !has_scope(&e) => return e,
            Some(s) => b.stmts.push(s),
            None => {}
        }
    }
    Expr::Do(Box::new(b))
}

/// Does an expression have effects that end with the block it is in?
fn has_scope(e: &Expr) -> bool {
    matches!(e, Expr::Local(_) | Expr::Match(_) | Expr::Assign(_) | Expr::AssignList(_) | Expr::Logic(..))
}
