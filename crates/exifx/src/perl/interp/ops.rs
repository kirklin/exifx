// SPDX-License-Identifier: GPL-3.0-or-later
//! Operators.

use super::messages::{remember_number_of, Culprit};
use super::operands::{has_no_effects, last_change, Operand};
use super::{same, Interp, Place, R};
use crate::perl::ast::*;
use crate::perl::symtab;
use crate::perl::num::to_iv;
use crate::pcat;
use crate::perl::pstr::Joined;
use crate::perl::{io, num, objects, overload, PStr, Sv};
use std::cmp::Ordering;

/// Longest string that the operator `x` makes, and most items of a list.
pub(super) const MAX_REPEAT: usize = 1 << 30;

/// The operands of `..`
pub(super) enum Bounds {
    Ints(i64, i64),
    Strings(Vec<Sv>),
}

/// Is this a constant or a variable?
pub(super) fn is_plain(e: &Expr) -> bool {
    matches!(e, Expr::Const(_) | Expr::Lex(_) | Expr::Topic | Expr::Pkg(_))
}

/// The variable if a string consists of nothing else.
pub(super) fn single_part(e: &Expr) -> &Expr {
    match e {
        Expr::Interp(parts) if parts.len() == 1 => &parts[0],
        e => e,
    }
}

fn is_number(v: &Sv) -> bool {
    matches!(v, Sv::Int(_) | Sv::Num(_) | Sv::Uint(_))
}

/// Does Perl look for an integer in the left operand? It only does that if the right one is an integer, and
/// otherwise doesn't mind if there is something after "inf" or "nan" in the left one.
fn needs_integer(op: BinOp, right: &Sv) -> bool {
    match op {
        BinOp::Shl | BinOp::Shr | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => true,
        BinOp::Mod => num::is_integer(right) || right.to_num().abs() < 2f64.powi(64),
        _ => num::is_integer(right),
    }
}

impl Interp<'_> {
    /// Join the parts of a string.
    pub(super) fn interpolate(&mut self, parts: &[Expr]) -> R<Sv> {
        if let [part] = parts {
            let v = self.scalar(part)?;
            if v.is_undef() {
                self.uninitialized(part, "string", true)?;
            }
            let text = self.text(&v)?;
            return Ok(Sv::Str(self.new_text(text)));
        }
        self.concat(parts, true)
    }

    /// Join the values of at least two expressions. `sole` is set if the operator has no other
    /// operand, like the variable to which the result is assigned.
    pub(super) fn concat(&mut self, parts: &[Expr], sole: bool) -> R<Sv> {
        if overload::is_used() {
            let values = self.operands(parts)?;
            if values.iter().any(overload::may_have) {
                return self.concat_objects(parts, values);
            }
            return self.concat_values(parts, values, sole);
        }
        let mut out = Joined::with_capacity(32);
        let mut undefined = Vec::new();
        let mut add = |p, v: Sv| match v {
            Sv::Undef => undefined.push(p),
            v if v.is_ref() => out.push(&objects::plain_text(&v)),
            v => v.add_to(&mut out),
        };
        if last_change(parts) > 0 {
            for (p, v) in parts.iter().zip(self.operands(parts)?) {
                add(p, v);
            }
        } else {
            for p in parts {
                add(p, self.scalar(p)?);
            }
        }
        // (all parts are evaluated before they are used)
        if !undefined.is_empty() {
            let all: Vec<&Expr> = parts.iter().collect();
            for p in undefined {
                self.uninitialized_operand(p, BinOp::Concat.desc(), &all, sole)?;
            }
        }
        Ok(Sv::Str(out.finish()))
    }

    /// Same for values that are known already.
    fn concat_values(&mut self, parts: &[Expr], values: Vec<Sv>, sole: bool) -> R<Sv> {
        let mut out = Joined::with_capacity(32);
        let all: Vec<&Expr> = parts.iter().collect();
        for (p, v) in parts.iter().zip(values) {
            match v {
                Sv::Undef => self.uninitialized_operand(p, BinOp::Concat.desc(), &all, sole)?,
                v if v.is_ref() => out.push(&objects::plain_text(&v)),
                v => v.add_to(&mut out),
            }
        }
        Ok(Sv::Str(out.finish()))
    }

    /// Same if some of the values are objects with operators.
    fn concat_objects(&mut self, parts: &[Expr], values: Vec<Sv>) -> R<Sv> {
        let mut values = parts.iter().zip(values);
        let Some((mut last, mut result)) = values.next() else { return Ok(Sv::str("")) };
        for (e, v) in values {
            result = self.apply(BinOp::Concat, &result, &v, last, e, true)?;
            last = e;
        }
        Ok(result)
    }

    /// Join the items of a list. `op` describes the operation in warnings, `first` is the expression
    /// for the separator, and `e` the one for the list.
    pub(super) fn join(&mut self, sep: &Sv, items: &[Sv], op: &str, first: Option<&Expr>, e: &[Expr]) -> R<Sv> {
        if let [Sv::Str(s)] = items {
            return Ok(Sv::Str(self.new_text(s.clone())));
        }
        let sep = self.text(sep)?;
        let mut out = Joined::default();
        for (i, v) in items.iter().enumerate() {
            if i > 0 {
                out.push(&sep);
            }
            match v {
                Sv::Undef => self.uninitialized_item(first, e, i, op)?,
                v if v.is_ref() => out.push(&self.text(v)?),
                v => v.add_to(&mut out),
            }
        }
        Ok(Sv::Str(out.finish()))
    }

    pub(super) fn binary(&mut self, op: BinOp, a: &Expr, b: &Expr) -> R<Sv> {
        if is_plain(a) && !is_plain(b) {
            // (a variable has the value that it gets while the other operand is evaluated)
            let y = self.scalar(b)?;
            let x = self.scalar(a)?;
            return self.apply(op, &x, &y, a, b, true);
        }
        let is_element = matches!(a, Expr::Index(_) | Expr::Key(_) | Expr::Deref(..));
        let is_changed = matches!(a, Expr::Assign(_) | Expr::Update(..) | Expr::IncDec(..));
        let is_other = matches!(a, Expr::Group(_) | Expr::Special(_) | Expr::Cond(_) | Expr::Logic(..));
        if (is_element || is_changed || is_other) && !has_no_effects(b) {
            // (this is true for elements as well)
            let (x, y) = match self.operand(a, false)? {
                Operand::Place(place) => {
                    let y = self.scalar(b)?;
                    (self.load(&place)?, y)
                }
                Operand::Expr(e) => (self.scalar(e)?, self.scalar(b)?),
            };
            return self.apply(op, &x, &y, a, b, true);
        }
        let x = self.scalar(a)?;
        let y = self.scalar(b)?;
        self.apply(op, &x, &y, a, b, true)
    }

    /// `a < b < c`: each operand is evaluated once, unless a comparison before it is false.
    pub(super) fn chain(&mut self, first: &Expr, rest: &[(BinOp, Expr)]) -> R<Sv> {
        let (mut a, mut x) = (first, self.scalar(first)?);
        let mut result = Sv::Undef;
        for (op, b) in rest {
            let y = self.scalar(b)?;
            result = self.apply(*op, &x, &y, a, b, true)?;
            if !self.truth(&result)? {
                break;
            }
            (a, x) = (b, y);
        }
        Ok(result)
    }

    /// Apply an operator to the values of two operands. The expressions are only used in
    /// warnings. An undefined first operand is allowed if `strict` is false.
    pub(super) fn apply(&mut self, op: BinOp, x: &Sv, y: &Sv, a: &Expr, b: &Expr, strict: bool) -> R<Sv> {
        if overload::is_used() && (x.is_ref() || y.is_ref()) {
            return self.apply_to_objects(op, x, y, a, b, strict);
        }
        self.apply_to_values(op, x, y, a, b, strict)
    }

    /// Same if an operand is a reference, and there are classes with operators.
    #[inline(never)]
    fn apply_to_objects(&mut self, op: BinOp, x: &Sv, y: &Sv, a: &Expr, b: &Expr, strict: bool) -> R<Sv> {
        if op == BinOp::Xor {
            return Ok(Sv::bool(self.truth(x)? != self.truth(y)?));
        }
        if let Some(v) = self.overloaded(op.symbol(), x, y, None)? {
            return Ok(v);
        }
        let (x, y) = self.converted_operands(op, x, y)?;
        self.apply_to_values(op, &x, &y, a, b, strict)
    }

    /// The operands of an operator that the classes of objects don't define.
    fn converted_operands(&mut self, op: BinOp, x: &Sv, y: &Sv) -> R<(Sv, Sv)> {
        if op == BinOp::Repeat {
            return Ok((Sv::Str(self.text(x)?), self.number(y)?));
        }
        if op.is_numeric() {
            return Ok((self.number(x)?, self.number(y)?));
        }
        let mut text = |v: &Sv| if v.is_ref() { self.text(v).map(Sv::Str) } else { Ok(v.clone()) };
        Ok((text(x)?, text(y)?))
    }

    /// An operator under `use integer`.
    fn apply_to_integers(&mut self, op: IntOp, x: &Sv, y: &Sv, (a, b): (&Expr, &Expr), strict: bool) -> R<Sv> {
        let is_text = matches!(op, IntOp::And | IntOp::Or | IntOp::Xor) && !is_number(x) && !is_number(y);
        let op = BinOp::Int(op);
        let base = op.base();
        if is_text {
            return self.apply_to_values(base, x, y, a, b, strict);
        }
        if !is_number(y) {
            self.check_operand(y, b, op.desc(), &[a, b])?;
        }
        let y = if matches!(base, BinOp::Shl | BinOp::Shr) { num::shift_count(y) } else { num::to_iv(y) };
        if y == 0 && base == BinOp::Div {
            return Err(self.die("Illegal division by zero"));
        }
        if !is_number(x) && (strict || x.is_defined()) {
            self.check_operand(x, a, op.desc(), &[a, b])?;
        }
        let x = num::to_iv(x);
        // (numbers of bits outside of this range shift everything out)
        let shift = |bits: i64| match bits {
            0..=63 => x << bits,
            -63..0 => x >> -bits,
            64.. => 0,
            _ => x >> 63,
        };
        Ok(Sv::Int(match base {
            BinOp::Add => x.wrapping_add(y),
            BinOp::Sub => x.wrapping_sub(y),
            BinOp::Mul => x.wrapping_mul(y),
            BinOp::Div => x.wrapping_div(y),
            BinOp::Mod if y == 0 => return Err(self.die("Illegal modulus zero")),
            BinOp::Mod => x.wrapping_rem(y),
            BinOp::Shl => shift(y),
            BinOp::Shr => shift(y.saturating_neg()),
            BinOp::BitAnd | BinOp::NumAnd => x & y,
            BinOp::BitOr | BinOp::NumOr => x | y,
            BinOp::BitXor | BinOp::NumXor => x ^ y,
            op => return Ok(compare_result(op, Some(x.cmp(&y)))),
        }))
    }

    fn apply_to_values(&mut self, op: BinOp, x: &Sv, y: &Sv, a: &Expr, b: &Expr, strict: bool) -> R<Sv> {
        use BinOp::*;
        match op {
            Int(op) => return self.apply_to_integers(op, x, y, (a, b), strict),
            StrEq | StrNe | StrLt | StrGt | StrLe | StrGe | StrCmp => {
                if let (Sv::Str(x), Sv::Str(y)) = (x, y) {
                    // (the bytes are compared with `use bytes`, otherwise the characters)
                    let order = if self.line.bytes { x[..].cmp(&y[..]) } else { x.cmp(y) };
                    return Ok(compare_result(op, Some(order)));
                }
                self.check_defined(x, y, a, b, op, strict)?;
                return Ok(compare_result(op, Some(objects::plain_text(x).cmp(&objects::plain_text(y)))));
            }
            Concat => {
                self.check_defined(x, y, a, b, op, strict)?;
                let mut out = Joined::default();
                out.push(&objects::plain_text(x));
                out.push(&objects::plain_text(y));
                return Ok(Sv::Str(out.finish()));
            }
            Xor => return Ok(Sv::bool(x.truthy() != y.truthy())),
            Repeat => return self.repeat(x, y, a, b),
            TextAnd | TextOr | TextXor => {
                self.check_defined(x, y, a, b, op, strict)?;
                let (x, y) = (objects::plain_text(x), objects::plain_text(y));
                return self.text_bitop(op, &x, &y);
            }
            BitAnd | BitOr | BitXor if !is_number(x) && !is_number(y) => {
                self.check_defined(x, y, a, b, op, strict)?;
                let (x, y) = (objects::plain_text(x), objects::plain_text(y));
                return self.text_bitop(op, &x, &y);
            }
            _ => {}
        }
        let (left, right);
        let (mut x, mut y) = (x, y);
        let (left_bits, right_bits);
        if matches!(op, BitAnd | BitOr | BitXor | NumAnd | NumOr | NumXor | Shl | Shr) {
            (left_bits, right_bits) = (self.special_bits(x, a), self.special_bits(y, b));
            (x, y) = (left_bits.as_ref().unwrap_or(x), right_bits.as_ref().unwrap_or(y));
        }
        if !is_number(y) {
            self.check_operand(y, b, op.desc(), &[a, b])?;
            right = self.number_of_text(y);
            y = right.as_ref().unwrap_or(y);
        }
        if !is_number(x) && (strict || x.is_defined()) {
            if needs_integer(op, y) || !matches!(x, Sv::Str(s) if num::looks_like_float(s)) {
                self.check_operand(x, a, op.desc(), &[a, b])?;
            }
            left = self.number_of_text(x);
            x = left.as_ref().unwrap_or(x);
        }
        // (`+=` and `-=` start with an integer, but other operators don't)
        let x = if x.is_undef() && !strict { &Sv::Int(0) } else { x };
        Ok(match op {
            Add => num::add(x, y),
            Sub => num::sub(x, y),
            Mul => num::mul(x, y),
            Div => match num::div(x, y) {
                Some(v) => v,
                None => return Err(self.die("Illegal division by zero")),
            },
            Mod => match num::rem(x, y) {
                Some(v) => v,
                None => return Err(self.die("Illegal modulus zero")),
            },
            Pow => num::pow(x, y),
            Shl => num::shl(x, y),
            Shr => num::shr(x, y),
            BitAnd | BitOr | BitXor | NumAnd | NumOr | NumXor => {
                num::bitop(bit_char(op), &x.numify(), &y.numify())
            }
            _ => compare_result(op, num::cmp(x, y)),
        })
    }

    /// The value of the text "inf" or "nan" for an operator that works on bits: it is 0 the first time
    /// that the text is used as a number. After that, Perl has stored the floating point number with it.
    fn special_bits(&mut self, v: &Sv, e: &Expr) -> Option<Sv> {
        let Sv::Str(s) = v else { return None };
        num::special_text(s)?;
        let is_first = !self.used_as_number(s);
        self.remember_special(s, e);
        Some(if is_first { Sv::Int(0) } else { Sv::uint(num::to_uv_again(v)) })
    }

    /// Warn about undefined operands of an operator for strings.
    fn check_defined(&mut self, x: &Sv, y: &Sv, a: &Expr, b: &Expr, op: BinOp, strict: bool) -> R<()> {
        if x.is_undef() && strict {
            self.uninitialized_operand(a, op.desc(), &[a, b], true)?;
        }
        if y.is_undef() {
            self.uninitialized_operand(b, op.desc(), &[a, b], true)?;
        }
        Ok(())
    }

    /// `$x x $y`
    fn repeat(&mut self, x: &Sv, y: &Sv, a: &Expr, b: &Expr) -> R<Sv> {
        let n = self.repeat_count(y, b, &[a, b])?;
        if x.is_undef() {
            // (Perl makes a copy of the string first)
            let name = self.search_operands(&[a, b], &Culprit::New, true);
            self.warn_undefined(name, BinOp::Repeat.desc())?;
        }
        let s = objects::plain_text(x);
        let mut text = Vec::new();
        if s.len().checked_mul(n).is_none_or(|size| text.try_reserve_exact(size).is_err()) {
            return Err(self.die("Out of memory in perl:repeat"));
        }
        (0..n).for_each(|_| text.extend_from_slice(&s));
        Ok(Sv::Str(PStr::from(text).with_utf8(s.is_utf8())))
    }

    fn repeat_count(&mut self, v: &Sv, e: &Expr, all: &[&Expr]) -> R<usize> {
        self.check_operand(v, e, BinOp::Repeat.desc(), all)?;
        if let Sv::Num(n) = v.numify() {
            if !n.is_finite() {
                self.warn("Non-finite repeat count does nothing")?;
                return Ok(0);
            }
        }
        let n = v.to_int();
        if n < 0 {
            self.warn("Negative repeat count does nothing")?;
        }
        Ok(n.max(0) as usize)
    }

    /// `(...) x $n`
    pub(super) fn repeat_list(&mut self, list: &Expr, n: &Expr, out: &mut Vec<Sv>) -> R<()> {
        let start = out.len();
        self.list(list, out)?;
        let v = self.scalar(n)?;
        let v = self.number(&v)?;
        let n = self.repeat_count(&v, n, &[list, n])?;
        let items = out.split_off(start);
        if items.len().saturating_mul(n) > MAX_REPEAT / 16 {
            return Err(self.die("Out of memory in perl:repeat"));
        }
        for _ in 0..n {
            out.extend_from_slice(&items);
        }
        Ok(())
    }

    pub(super) fn unary(&mut self, op: UnOp, e: &Expr) -> R<Sv> {
        let mut v = self.scalar(e)?;
        if overload::may_have(&v) {
            let name = match op {
                UnOp::Not => "!",
                UnOp::Neg | UnOp::IntNeg => "neg",
                UnOp::BitNot | UnOp::NumNot | UnOp::IntBitNot | UnOp::IntNumNot => "~",
                UnOp::TextNot => "~.",
            };
            if let Some(result) = self.overloaded_unary(name, &v)? {
                return Ok(result);
            }
            v = if op == UnOp::Not { Sv::bool(self.truth(&v)?) } else { self.number(&v)? };
        }
        match op {
            UnOp::Not => return Ok(Sv::bool(!v.truthy())),
            UnOp::Neg | UnOp::IntNeg => match &v {
                // (a sign or letter at the start is treated as a string)
                Sv::Str(s) if s.first().is_some_and(|c| c.is_ascii_alphabetic() || b"_-+".contains(c)) => {
                    return Ok(self.negated_text(s));
                }
                v => self.check_number(v, e, op.desc())?,
            },
            UnOp::IntBitNot if is_number(&v) => return Ok(Sv::Int(!num::to_iv(&v))),
            UnOp::IntNumNot => {
                self.check_number(&v, e, op.desc())?;
                return Ok(Sv::Int(!num::to_iv(&v)));
            }
            UnOp::BitNot | UnOp::IntBitNot => {
                if v.is_undef() {
                    self.uninitialized(e, op.desc(), true)?;
                }
            }
            UnOp::NumNot => {
                self.check_number(&v, e, op.desc())?;
                return Ok(num::bitnot(&v.numify()));
            }
            UnOp::TextNot => {
                if v.is_undef() {
                    self.uninitialized(e, op.desc(), true)?;
                }
                let s = self.text(&v)?;
                return Ok(num::bitnot(&Sv::Str(self.narrow(&s, op.desc())?)));
            }
        }
        if let (UnOp::BitNot | UnOp::IntBitNot, Sv::Str(s)) = (op, &v) {
            if s.is_utf8() {
                let bytes = self.narrow(s, "1's complement (~)")?;
                return Ok(num::bitnot(&Sv::Str(bytes)));
            }
        }
        Ok(match op {
            UnOp::Neg => num::neg(&v),
            UnOp::IntNeg => Sv::Int(num::to_iv(&v).wrapping_neg()),
            _ => num::bitnot(&v),
        })
    }

    /// `|`, `&` and `^` with strings: they work on bytes. The result is in UTF-8 if one of the operands is.
    fn text_bitop(&mut self, op: BinOp, x: &PStr, y: &PStr) -> R<Sv> {
        let utf8 = x.is_utf8() || y.is_utf8();
        let (x, y) = if utf8 { (self.narrow(x, op.desc())?, self.narrow(y, op.desc())?) } else { (x.clone(), y.clone()) };
        let result = num::bitop(bit_char(op), &Sv::Str(x), &Sv::Str(y));
        Ok(if utf8 { Sv::Str(result.to_pstr().upgraded()) } else { result })
    }

    /// The characters of a string as bytes, for an operator that works on bits.
    pub(super) fn narrow(&mut self, s: &PStr, op: &str) -> R<PStr> {
        s.downgraded().ok_or_else(|| {
            self.die(format!("Use of strings with code points over 0xFF as arguments to {op} operator is not allowed"))
        })
    }

    /// `-$text`: the sign of a string is changed, and a word gets one.
    fn negated_text(&self, s: &PStr) -> Sv {
        /// Perl copies strings that aren't longer than this together with the number that they had
        /// before, and only changes the sign in the string: after `$_ > 0`, the value of `-$_ * 1`
        /// is -1 for the string "-1 m".
        const MAX_COPIED: usize = 5;

        let text = Sv::Str(s.clone());
        if self.used_as_number(s) {
            if let Some(n) = num::special(&text) {
                // (the string isn't used any more)
                return Sv::Num(-n);
            }
        }
        let negated = match num::neg(&text) {
            Sv::Str(negated) => Sv::Str(negated.with_utf8(s.is_utf8())),
            number => number,
        };
        if let Sv::Str(negated_text) = &negated {
            if negated_text.len() == s.len() && s.len() <= MAX_COPIED && self.used_as_number(s) {
                remember_number_of(negated_text.clone(), text.numify());
            }
        }
        negated
    }

    /// `$x += ...`
    pub(super) fn update(&mut self, op: BinOp, target: &Expr, e: &Expr) -> R<Sv> {
        // (a string that consists of one variable isn't made first)
        let e = if op == BinOp::Concat { single_part(e) } else { e };
        let place = self.place(target)?;
        let y = self.scalar(e)?;
        if overload::is_used() {
            let x = self.load(&place)?;
            if x.is_ref() || y.is_ref() {
                return self.update_object(op, &place, x, y, target, e);
            }
        }
        if op == BinOp::Concat {
            if let Place::Cell(c) = Some(&place).filter(|p| !matches!(p, Place::Cell(c) if c.is_magical())).unwrap_or(&Place::Errno) {
                // append without copying the string if nothing else refers to it
                if y.is_undef() {
                    self.uninitialized(e, op.desc(), true)?;
                }
                let old = std::mem::take(&mut *c.borrow_mut());
                let mut s = Joined::from_start(match old {
                    Sv::Str(s) => s,
                    old => objects::plain_text(&old),
                });
                if y.is_ref() { s.push(&objects::plain_text(&y)) } else { y.add_to(&mut s) }
                let v = Sv::Str(s.finish());
                *c.borrow_mut() = v.clone();
                return Ok(v);
            }
        }
        let x = self.load(&place)?;
        let v = self.apply(op, &x, &y, target, e, is_strict(op))?;
        self.store(&place, v.clone())?;
        Ok(v)
    }

    /// `$x += ...` if one of the operands is an object that may have operators.
    fn update_object(&mut self, op: BinOp, place: &Place, x: Sv, y: Sv, target: &Expr, e: &Expr) -> R<Sv> {
        let v = match self.overloaded(op.symbol(), &x, &y, Some(place))? {
            Some(v) => v,
            None => {
                let (x, y) = self.converted_operands(op, &x, &y)?;
                self.apply_to_values(op, &x, &y, target, e, is_strict(op))?
            }
        };
        self.store(place, v.clone())?;
        Ok(v)
    }

    pub(super) fn inc_dec(&mut self, op: IncDec, e: &Expr, wanted: bool) -> R<Sv> {
        let delta = if matches!(op, IncDec::PreInc | IncDec::PostInc) { 1 } else { -1 };
        if let Expr::Lex(s) = e {
            // (the usual case is a counter)
            if let Some(c) = self.plain_cell(*s) {
                let mut c = c.borrow_mut();
                if let Sv::Int(i) = &mut *c {
                    if let Some(new) = i.checked_add(delta) {
                        let old = std::mem::replace(i, new);
                        let post = matches!(op, IncDec::PostInc | IncDec::PostDec);
                        return Ok(Sv::Int(if post { old } else { new }));
                    }
                }
            }
        }
        let place = self.place(e)?;
        let old = self.load(&place)?;
        if overload::may_have(&old) {
            let is_result = wanted && matches!(op, IncDec::PostInc | IncDec::PostDec);
            // (the owners are the variable, this function, and the one that is called)
            if self.overloaded_step(&place, &old, delta, if is_result { 2 } else { 3 })? {
                return if is_result { Ok(old) } else { self.load(&place) };
            }
        }
        let old = self.number_if_object(old)?;
        // (Perl does `++$x` instead of `$x++` if the old value isn't used)
        let desc = match op {
            IncDec::PostInc if !wanted => IncDec::PreInc,
            IncDec::PostDec if !wanted => IncDec::PreDec,
            op => op,
        };
        let desc = desc.desc();
        let new = if delta > 0 { self.incremented(&old, Some(e), desc)? } else { self.decremented(&old, e, desc)? };
        self.store(&place, new.clone())?;
        if !wanted {
            return Ok(Sv::Undef);
        }
        Ok(match op {
            IncDec::PreInc | IncDec::PreDec => new,
            IncDec::PostInc => old.or(0),
            IncDec::PostDec => old,
        })
    }

    /// `++`, with the warnings of Perl for strings that are neither numbers nor names. `op`
    /// describes the operator.
    fn incremented(&mut self, old: &Sv, e: Option<&Expr>, op: &str) -> R<Sv> {
        let Sv::Str(s) = old else {
            if let Some(msg) = num::step_warning(old, 1.0) {
                self.warn(msg)?;
            }
            return Ok(num::incremented(old));
        };
        let used = self.used_as_number(s);
        let digits = s.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(s.len());
        if !used && s[digits..].iter().all(u8::is_ascii_digit) || num::looks_like_number(s) {
            return Ok(match num::incremented(old) {
                Sv::Str(new) => Sv::Str(new.with_utf8(s.is_utf8())),
                number => number,
            });
        }
        if !used && s.first() != Some(&0) {
            match number_start(s) {
                NumberStart::Nothing => {
                    let msg = pcat!["Argument \"", num::displayed(s), "\" treated as 0 in increment (++)"];
                    self.warn(msg)?;
                }
                NumberStart::Infinite => {}
                NumberStart::Other => self.not_a_number(s, e, op)?,
            }
        }
        Ok(num::add(&old.numify(), &Sv::Int(1)))
    }

    /// `--`. There are no warnings for strings, except for "nan" with something after it.
    fn decremented(&mut self, old: &Sv, e: &Expr, op: &str) -> R<Sv> {
        if let Sv::Str(s) = old {
            if num::special(old).is_some_and(f64::is_nan) && !num::looks_like_number(s) && !self.used_as_number(s) {
                self.not_a_number(s, Some(e), op)?;
            }
        } else if let Some(msg) = num::step_warning(old, -1.0) {
            self.warn(msg)?;
        }
        Ok(num::decremented(old))
    }

    // ---- ranges --------------------------------------------------------------------------------

    /// Evaluate the operands of `..`, which may be the list of a `foreach` loop.
    pub(super) fn range(&mut self, a: &Expr, b: &Expr, is_loop: bool) -> R<Bounds> {
        // (descriptions for warnings: the operation, and the step to the next string)
        let (op, next) = match is_loop {
            true => ("foreach loop entry", "foreach loop iterator"),
            false => ("range (or flop)", "range (or flop)"),
        };
        let x = self.scalar(a)?;
        let y = self.scalar(b)?;
        let (x, y) = (self.number_if_object(x)?, self.number_if_object(y)?);
        let number_like = |v: &Sv| match v {
            Sv::Str(s) => num::looks_like_number(s),
            _ => true,
        };
        let no_string = |v: &Sv| v.is_defined() && !matches!(v, Sv::Str(_));
        let numeric = match (&x, &y) {
            (Sv::Undef, Sv::Undef) => false,
            _ if no_string(&x) || no_string(&y) => true,
            (Sv::Str(s), _) if s.len() > 1 && s.first() == Some(&b'0') => false,
            _ => number_like(&x) && number_like(&y),
        };
        if numeric {
            self.check_operand(&x, a, op, &[a, b])?;
            self.check_operand(&y, b, op, &[a, b])?;
            let limits = i64::MIN as f64..=i64::MAX as f64;
            if [&x, &y].iter().any(|v| !limits.contains(&v.to_num())) {
                return Err(self.die("Range iterator outside integer range"));
            }
            return Ok(Bounds::Ints(to_iv(&x), to_iv(&y)));
        }
        if x.is_undef() {
            if is_loop {
                // (a loop makes a copy of the string first)
                let name = self.search_operands(&[a, b], &Culprit::New, true);
                self.warn_undefined(name, op)?;
            } else {
                self.uninitialized_operand(a, op, &[a, b], true)?;
            }
        }
        if y.is_undef() {
            self.uninitialized_operand(b, op, &[a, b], true)?;
        }
        // strings are incremented until the last one is reached, or they get longer
        let last = y.to_pstr();
        let first = x.to_pstr();
        let mut s = PStr::copy_from(&first).with_utf8(first.is_utf8());
        let mut items = Vec::new();
        let is_longer = match self.line.unicode_strings {
            true => |s: &PStr, last: &PStr| s.char_count() > last.char_count(),
            false => |s: &PStr, last: &PStr| s.len() > last.len(),
        };
        while !is_longer(&s, &last) && items.len() <= MAX_REPEAT / 16 {
            let done = s == last;
            items.push(Sv::Str(s.clone()));
            if done {
                break;
            }
            match self.incremented(&Sv::Str(s), None, next)? {
                Sv::Str(next) => s = next,
                _ => break,
            }
        }
        Ok(Bounds::Strings(items))
    }

    pub(super) fn range_list(&mut self, a: &Expr, b: &Expr, out: &mut Vec<Sv>) -> R<()> {
        match self.range(a, b, false)? {
            Bounds::Ints(a, b) => {
                if b.saturating_sub(a) as i128 > (MAX_REPEAT / 16) as i128 {
                    return Err(self.die("Out of memory during list extend"));
                }
                out.extend((a..=b).map(Sv::Int));
            }
            Bounds::Strings(l) => out.extend(l),
        }
        Ok(())
    }

    /// `a .. b` in scalar context: true from the time `a` is true until `b` is true. A constant
    /// is compared with the current line number.
    pub(super) fn flip_flop(&mut self, a: &Expr, b: &Expr, state: &FlipFlop) -> R<Sv> {
        let test = |p: &mut Self, e: &Expr| -> R<bool> {
            let v = p.scalar(e)?;
            Ok(match e {
                Expr::Const(n) if is_number(n) => p.line_number().num_eq(n),
                _ => p.truth(&v)?,
            })
        };
        if state.count.get() == 0 {
            if !test(self, a)? {
                return Ok(Sv::bool(false));
            }
            state.count.set(1);
            if state.waits {
                return Ok(Sv::Int(1));
            }
        } else {
            state.count.set(state.count.get() + 1);
        }
        let n = state.count.get();
        if test(self, b)? {
            state.count.set(0);
            return Ok(format!("{n}E0").into());
        }
        Ok(Sv::Int(n))
    }

    /// Value of `$&` and the like.
    pub(super) fn special(&self, s: Special) -> Sv {
        match s {
            Special::Errno => return io::errno(),
            Special::ErrnoNumber => return Sv::Int(io::errno_number()),
            Special::InEval => return Sv::Int(self.is_in_eval().into()),
            Special::LineNumber => return self.line_number(),
            Special::Phase => return Sv::str(if self.active.is_empty() { "RUN" } else { "START" }),
            _ => {}
        }
        let Some(m) = &self.matched else { return Sv::Undef };
        let Some(Some((start, end))) = m.spans.first().copied() else { return Sv::Undef };
        match s {
            Special::Match => m.text.slice(start..end).into(),
            Special::Before => m.text.slice(..start).into(),
            Special::After => m.text.slice(end..).into(),
            Special::LastGroup => {
                let last = m.spans.iter().skip(1).rev().find_map(|s| *s);
                last.map(|(a, b)| m.text.slice(a..b)).into()
            }
            Special::LastClosed => match m.last_closed {
                0 => Sv::Undef,
                n => self.group(n),
            },
            Special::Errno | Special::ErrnoNumber => Sv::Undef,
            Special::InEval | Special::Phase | Special::LineNumber => Sv::Undef,
        }
    }

    /// Value of `$.`: that of the last file handle that was read, or what has been assigned
    pub(super) fn line_number(&self) -> Sv {
        let var = symtab::glob(b"main::.");
        // (after the handle has gone, the variable has the value that it had when it was used the last time)
        if let Some(h) = io::last_read() {
            var.set(h.line());
        }
        var.get()
    }

    /// Value of `$1`...
    pub(super) fn group(&self, n: usize) -> Sv {
        match self.matched.as_ref().and_then(|m| m.spans.get(n).copied().flatten().map(|s| (m, s))) {
            Some((m, (a, b))) => Sv::Str(m.text.slice(a..b)),
            None => Sv::Undef,
        }
    }

    // ---- loops that change what they iterate over ------------------------------------------------

    /// Write a value back to where it came from if it has changed.
    pub(super) fn write_back(&mut self, place: &Option<Place>, old: &Sv, new: Sv) -> R<()> {
        match place {
            Some(p) if !same(old, &new) => self.store(p, new),
            _ => Ok(()),
        }
    }
}

/// Does `op=` warn about an undefined variable? (Some operators treat it as empty or zero.)
fn is_strict(op: BinOp) -> bool {
    !matches!(op.base(), BinOp::Add | BinOp::Sub | BinOp::Concat | BinOp::BitOr | BinOp::BitXor)
}

fn bit_char(op: BinOp) -> u8 {
    match op {
        BinOp::BitAnd | BinOp::NumAnd | BinOp::TextAnd => b'&',
        BinOp::BitOr | BinOp::NumOr | BinOp::TextOr => b'|',
        _ => b'^',
    }
}

/// Result of a comparison. `None` means that one of the numbers is "not a number".
fn compare_result(op: BinOp, c: Option<Ordering>) -> Sv {
    use BinOp::*;
    let Some(c) = c else {
        return if op == NumCmp { Sv::Undef } else { Sv::bool(op == NumNe) };
    };
    Sv::bool(match op {
        NumCmp | StrCmp => return Sv::Int(c as i64),
        NumEq | StrEq => c.is_eq(),
        NumNe | StrNe => c.is_ne(),
        NumLt | StrLt => c.is_lt(),
        NumGt | StrGt => c.is_gt(),
        NumLe | StrLe => c.is_le(),
        _ => c.is_ge(),
    })
}

/// What a string that isn't a number starts with.
enum NumberStart {
    /// White space, a sign or a decimal point without digits.
    Nothing,
    Infinite,
    /// Digits or other characters.
    Other,
}

fn number_start(s: &[u8]) -> NumberStart {
    let s = s.trim_ascii_start();
    let s = s.strip_prefix(b"-").or_else(|| s.strip_prefix(b"+")).unwrap_or(s);
    let digits = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
    let whole = digits(s);
    let mut end = whole;
    if s.get(end) == Some(&b'.') {
        let n = digits(&s[end + 1..]);
        if whole + n == 0 {
            return NumberStart::Nothing;
        }
        end += 1 + n;
    }
    let rest = &s[end..];
    if s.is_empty() {
        return NumberStart::Nothing;
    }
    if rest.len() > 2 && b"inqs#".contains(&rest[0].to_ascii_lowercase()) {
        return match num::parse_num(s).to_num() {
            n if n.is_infinite() => NumberStart::Infinite,
            n if n.is_nan() => NumberStart::Other,
            _ => NumberStart::Nothing,
        };
    }
    NumberStart::Other
}

#[cfg(test)]
mod tests {
    use crate::perl::eval::{compile, run, Vars};
    use crate::ExifTool;

    /// The results and the warnings are those of Perl.
    #[test]
    fn unusual_operands() {
        for (code, expected) in [
            // (the left operand has to be an integer only if the right one is)
            (r#""inf m" * 1.8"#, "Inf"),
            (r#""inf m" * 2"#, "Inf | Argument \"inf m\" isn't numeric in multiplication (*)"),
            (r#""inf m" == "inf m""#, "1 | Argument \"inf m\" isn't numeric in numeric eq (==)"),
            (r#""nan x" % 99999999999999999999"#, "NaN"),
            (r#""-0" ** -3"#, "Inf"),
            (r#"my $x = "3 x"; my $y = $x++; $x"#, "4 | Argument \"3 x\" isn't numeric in postincrement (++)"),
            (r#"my $x = "3 x"; $x++; $x"#, "4 | Argument \"3 x\" isn't numeric in preincrement (++)"),
            (r#"my $x = "nan x"; --$x"#, "NaN | Argument \"nan x\" isn't numeric in predecrement (--)"),
            // (the string is changed, but not its number)
            (
                r#"my $x = join " ", -1, 2; $x > 0 and $x -= 5; -$x * 10"#,
                "-10 | Argument \"-1 2\" isn't numeric in numeric gt (>)",
            ),
            (
                r#"my $x = "inf m"; $x < 0 and $x -= 5; -$x"#,
                "-Inf | Argument \"inf m\" isn't numeric in numeric lt (<)",
            ),
            (r#"my $u; join ",", $u .. """#, " | Use of uninitialized value $u in range (or flop)"),
            (r#"join ",", "1 x" .. "2 y""#, "1 x | Argument \"1 x\" isn't numeric in range (or flop)"),
            (r#"my $n = 0; $n++ foreach "0" .. "1 "; $n"#, "2"),
            (
                r#"atan2("a", "b")"#,
                "0 | Argument \"b\" isn't numeric in atan2 | Argument \"a\" isn't numeric in atan2",
            ),
            // (a variable is used as a number by a later argument)
            (
                r#"my $x = "5 m"; sprintf("%d %d", $x, $x * 2)"#,
                "5 10 | Argument \"5 m\" isn't numeric in multiplication (*)",
            ),
            // (it doesn't matter that the variable is part of a condition)
            (
                r#"my @v = ("abc", 3); my $n = $v[1] * ($v[0] ? $v[0] : 1); $n + $v[0]"#,
                "0 | Argument \"abc\" isn't numeric in multiplication (*)",
            ),
            (
                r#"my $x = "5 m"; my $n = 2 * ($x || 1); $n + $x"#,
                "15 | Argument \"5 m\" isn't numeric in multiplication (*)",
            ),
            // (infinity has no bits, unless it was used as a number before)
            (r#"my $x = "inf"; my $n = $x & 3; $n . " " . ($x & 3)"#, "0 3"),
            (r#"my $x = "inf"; $x > 0 and $x & 7"#, "7"),
            (r#"my $x = "-inf"; my $n = $x & 1; $n . " " . ($x >> 60)"#, "0 8"),
            // a function that isn't Perl code
            (
                r#"require Image::ExifTool::Canon; Image::ExifTool::Canon::CanonEv("4 x")"#,
                "0.125 | Argument \"4 x\" isn't numeric in numeric lt (<)",
            ),
            (
                r#"require Image::ExifTool::Canon; my $x = "4 x"; $x > 1 and Image::ExifTool::Canon::CanonEv($x)"#,
                "0.125 | Argument \"4 x\" isn't numeric in numeric gt (>)",
            ),
        ] {
            let code = format!(
                "my @w; local $SIG{{__WARN__}} = sub {{ my $w = shift; $w =~ s/( at .*)?\\n?$//s; push @w, $w }}; \
                 join ' | ', do {{ {code} }}, @w"
            );
            let prog = compile(code.as_bytes()).unwrap();
            assert_eq!(run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap().to_text(), expected, "{code}");
        }
    }
}
