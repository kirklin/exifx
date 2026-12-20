// SPDX-License-Identifier: GPL-3.0-or-later
//! Operators.

use super::messages::Culprit;
use super::operands::{has_no_effects, last_change};
use super::{same, Interp, Place, R};
use crate::perl::ast::*;
use crate::perl::symtab;
use crate::perl::{io, num, objects, Sv};
use std::cell::Cell;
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

impl Interp<'_> {
    /// Join the parts of a string.
    pub(super) fn interpolate(&mut self, parts: &[Expr]) -> R<Sv> {
        if let [part] = parts {
            let v = self.scalar(part)?;
            if v.is_undef() {
                self.uninitialized(part, "string", true)?;
            }
            return Ok(Sv::Str(self.new_text(objects::text(&v))));
        }
        self.concat(parts, true)
    }

    /// Join the values of at least two expressions. `sole` is set if the operator has no other
    /// operand, like the variable to which the result is assigned.
    pub(super) fn concat(&mut self, parts: &[Expr], sole: bool) -> R<Sv> {
        let mut out = Vec::with_capacity(32);
        let mut undefined = Vec::new();
        let mut add = |p, v: Sv| match v {
            Sv::Undef => undefined.push(p),
            v if v.is_ref() => out.extend_from_slice(&objects::text(&v)),
            v => v.append_to(&mut out),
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
        Ok(Sv::from(out))
    }

    /// Join the items of a list. `op` describes the operation in warnings, `first` is the expression
    /// for the separator, and `e` the one for the list.
    pub(super) fn join(&mut self, sep: &Sv, items: &[Sv], op: &str, first: Option<&Expr>, e: &[Expr]) -> R<Sv> {
        if let [Sv::Str(s)] = items {
            return Ok(Sv::Str(self.new_text(s.clone())));
        }
        let sep = objects::text(sep);
        let mut out = Vec::new();
        for (i, v) in items.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(&sep);
            }
            match v {
                Sv::Undef => self.uninitialized_item(first, e, i, op)?,
                v if v.is_ref() => out.extend_from_slice(&objects::text(v)),
                v => v.append_to(&mut out),
            }
        }
        Ok(Sv::from(out))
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
        if (is_element || is_changed) && !has_no_effects(b) {
            // (this is true for elements as well)
            if let Some(place) = self.variable(a, false)? {
                let y = self.scalar(b)?;
                let x = self.load(&place)?;
                return self.apply(op, &x, &y, a, b, true);
            }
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
            if !result.truthy() {
                break;
            }
            (a, x) = (b, y);
        }
        Ok(result)
    }

    /// Apply an operator to the values of two operands. The expressions are only used in
    /// warnings. An undefined first operand is allowed if `strict` is false.
    pub(super) fn apply(&mut self, op: BinOp, x: &Sv, y: &Sv, a: &Expr, b: &Expr, strict: bool) -> R<Sv> {
        use BinOp::*;
        match op {
            StrEq | StrNe | StrLt | StrGt | StrLe | StrGe | StrCmp => {
                if let (Sv::Str(x), Sv::Str(y)) = (x, y) {
                    return Ok(compare_result(op, Some(x.cmp(y))));
                }
                self.check_defined(x, y, a, b, op, strict)?;
                return Ok(compare_result(op, Some(objects::text(x).cmp(&objects::text(y)))));
            }
            Concat => {
                self.check_defined(x, y, a, b, op, strict)?;
                return Ok(Sv::from([&objects::text(x)[..], &objects::text(y)].concat()));
            }
            Xor => return Ok(Sv::bool(x.truthy() != y.truthy())),
            Repeat => return self.repeat(x, y, a, b),
            BitAnd | BitOr | BitXor if !is_number(x) && !is_number(y) => {
                self.check_defined(x, y, a, b, op, strict)?;
                let (x, y) = (Sv::Str(objects::text(x)), Sv::Str(objects::text(y)));
                return Ok(num::bitop(bit_char(op), &x, &y));
            }
            _ => {}
        }
        if !is_number(y) {
            self.check_operand(y, b, op.desc(), &[a, b])?;
        }
        if !is_number(x) && (strict || x.is_defined()) {
            self.check_operand(x, a, op.desc(), &[a, b])?;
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
            BitAnd | BitOr | BitXor => num::bitop(bit_char(op), &x.numify(), &y.numify()),
            _ => compare_result(op, num::cmp(x, y)),
        })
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
        let s = objects::text(x);
        let mut text = Vec::new();
        if s.len().checked_mul(n).is_none_or(|size| text.try_reserve_exact(size).is_err()) {
            return Err(self.die("Out of memory in perl:repeat"));
        }
        (0..n).for_each(|_| text.extend_from_slice(&s));
        Ok(Sv::from(text))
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
        let v = self.scalar(e)?;
        match op {
            UnOp::Not => return Ok(Sv::bool(!v.truthy())),
            UnOp::Neg => match &v {
                // (a sign or letter at the start is treated as a string)
                Sv::Str(s) if s.first().is_some_and(|c| c.is_ascii_alphabetic() || b"_-+".contains(c)) => {}
                v => self.check_number(v, e, "negation (-)")?,
            },
            UnOp::BitNot => {
                if v.is_undef() {
                    self.uninitialized(e, "1's complement (~)", true)?;
                }
            }
        }
        Ok(if op == UnOp::Neg { num::neg(&v) } else { num::bitnot(&v) })
    }

    /// `$x += ...`
    pub(super) fn update(&mut self, op: BinOp, target: &Expr, e: &Expr) -> R<Sv> {
        // (a string that consists of one variable isn't made first)
        let e = if op == BinOp::Concat { single_part(e) } else { e };
        let place = self.place(target)?;
        let y = self.scalar(e)?;
        if op == BinOp::Concat {
            if let Place::Cell(c) = &place {
                // append without copying the string if nothing else refers to it
                if y.is_undef() {
                    self.uninitialized(e, op.desc(), true)?;
                }
                let old = std::mem::take(&mut *c.borrow_mut());
                let mut s = match old {
                    Sv::Str(s) => s.into_vec(),
                    old => objects::text(&old).into_vec(),
                };
                if y.is_ref() { s.extend_from_slice(&objects::text(&y)) } else { y.append_to(&mut s) }
                let v = Sv::from(s);
                *c.borrow_mut() = v.clone();
                return Ok(v);
            }
        }
        let x = self.load(&place)?;
        // these treat an undefined variable as empty or zero
        let strict = !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Concat | BinOp::BitOr | BinOp::BitXor);
        let v = self.apply(op, &x, &y, target, e, strict)?;
        self.store(&place, v.clone())?;
        Ok(v)
    }

    pub(super) fn inc_dec(&mut self, op: IncDec, e: &Expr, wanted: bool) -> R<Sv> {
        let delta = if matches!(op, IncDec::PreInc | IncDec::PostInc) { 1 } else { -1 };
        if let Expr::Lex(s) = e {
            // (the usual case is a counter)
            if let Sv::Ref(c) = self.pad(*s) {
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
        let new = if delta > 0 { self.incremented(&old, e)? } else { num::dec(&old) };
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

    /// `++`, with the warnings of Perl for strings that are neither numbers nor names.
    fn incremented(&mut self, old: &Sv, e: &Expr) -> R<Sv> {
        let Sv::Str(s) = old else { return Ok(num::inc(old)) };
        let used = self.used_as_number(s);
        let digits = s.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(s.len());
        if !used && s[digits..].iter().all(u8::is_ascii_digit) || num::looks_like_number(s) {
            return Ok(num::inc(old));
        }
        if !used && s.first() != Some(&0) {
            match number_start(s) {
                NumberStart::Nothing => {
                    let msg = [b"Argument \"", &num::displayed(s)[..], b"\" treated as 0 in increment (++)"].concat();
                    self.warn(msg)?;
                }
                NumberStart::Infinite => {}
                NumberStart::Other => self.not_a_number(s, Some(e), "preincrement (++)")?,
            }
        }
        Ok(num::add(&old.numify(), &Sv::Int(1)))
    }

    // ---- ranges --------------------------------------------------------------------------------

    /// Evaluate the operands of `..`. `op` describes the operation in warnings.
    pub(super) fn range(&mut self, a: &Expr, b: &Expr, op: &str) -> R<Bounds> {
        let x = self.scalar(a)?;
        let y = self.scalar(b)?;
        let number_like = |v: &Sv| match v {
            Sv::Str(s) => num::looks_like_number(s),
            _ => true,
        };
        let no_string = |v: &Sv| v.is_defined() && !matches!(v, Sv::Str(_));
        let leading_zero = matches!(&x, Sv::Str(s) if s.len() > 1 && s.first() == Some(&b'0'));
        let numeric = no_string(&x)
            || no_string(&y)
            || (x.is_undef() || number_like(&x) && !leading_zero) && number_like(&y);
        if numeric {
            self.check_operand(&x, a, op, &[a, b])?;
            self.check_operand(&y, b, op, &[a, b])?;
            let limits = i64::MIN as f64..=i64::MAX as f64;
            if [&x, &y].iter().any(|v| !limits.contains(&v.to_num())) {
                return Err(self.die("Range iterator outside integer range"));
            }
            return Ok(Bounds::Ints(x.to_int(), y.to_int()));
        }
        // strings are incremented until the last one is reached, or they get longer
        let last = y.to_pstr();
        let mut v = Sv::Str(x.to_pstr());
        let mut items = Vec::new();
        while let Sv::Str(s) = &v {
            if s.len() > last.len() || items.len() > MAX_REPEAT / 16 {
                break;
            }
            let done = *s == last;
            let next = num::inc(&v);
            items.push(std::mem::replace(&mut v, next));
            if done {
                break;
            }
        }
        Ok(Bounds::Strings(items))
    }

    pub(super) fn range_list(&mut self, a: &Expr, b: &Expr, out: &mut Vec<Sv>) -> R<()> {
        match self.range(a, b, "range (or flop)")? {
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
    pub(super) fn flip_flop(&mut self, a: &Expr, b: &Expr, state: &Cell<i64>) -> R<Sv> {
        let test = |p: &mut Self, e: &Expr| -> R<bool> {
            let v = p.scalar(e)?;
            Ok(match e {
                Expr::Const(n) if is_number(n) => symtab::glob(b"main::.").get().num_eq(n),
                _ => v.truthy(),
            })
        };
        if state.get() == 0 {
            if !test(self, a)? {
                return Ok(Sv::bool(false));
            }
            state.set(1);
        } else {
            state.set(state.get() + 1);
        }
        let n = state.get();
        if test(self, b)? {
            state.set(0);
            return Ok(format!("{n}E0").into());
        }
        Ok(Sv::Int(n))
    }

    /// Value of `$&` and the like.
    pub(super) fn special(&self, s: Special) -> Sv {
        match s {
            Special::Errno => return io::errno(),
            Special::ErrnoNumber => return Sv::Int(io::errno_number()),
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
            Special::Errno | Special::ErrnoNumber => Sv::Undef,
        }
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

fn bit_char(op: BinOp) -> u8 {
    match op {
        BinOp::BitAnd => b'&',
        BinOp::BitOr => b'|',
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
        let is_infinite = num::parse_num(s).to_num().is_infinite();
        return if is_infinite { NumberStart::Infinite } else { NumberStart::Nothing };
    }
    NumberStart::Other
}
