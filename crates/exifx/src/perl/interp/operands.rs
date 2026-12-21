// SPDX-License-Identifier: GPL-3.0-or-later
//! The order in which operands and the items of lists are evaluated.
//!
//! In Perl, they are the variables themselves instead of their values. So a variable has the value
//! that it gets while the operands after it are evaluated: `($x, $x++)` is `(2, 1)` if `$x` was 1.

use super::ops::is_plain;
use super::{Interp, Place, R};
use crate::perl::ast::*;
use crate::perl::{ArrayRef, Sv};

/// A function that adds the value or the values of an expression to a list.
type Evaluate = for<'a> fn(&mut Interp<'a>, &Expr, &mut Vec<Sv>) -> R<()>;

/// Values which are taken when all operands have been evaluated, and their position in the list.
enum Later {
    One(usize, Place),
    /// The items of an array which had this length.
    All(usize, ArrayRef, usize),
}

/// An operand whose value may be needed later.
pub(super) enum Operand<'a> {
    /// A variable or an element.
    Place(Place),
    /// Something else, which hasn't been evaluated. (For `$x ? 1 : 2`, this is one of the constants.)
    Expr(&'a Expr),
}

impl Interp<'_> {
    /// Evaluate the items of a list, and add their values.
    pub(super) fn items(&mut self, items: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        self.evaluate(items, out, |it, e, out| it.list(e, out), false)
    }

    /// Evaluate operands in scalar context.
    pub(super) fn operands(&mut self, items: &[Expr]) -> R<Vec<Sv>> {
        let mut out = Vec::with_capacity(items.len());
        let scalar: Evaluate = |it, e, out| {
            out.push(it.scalar(e)?);
            Ok(())
        };
        self.evaluate(items, &mut out, scalar, false)?;
        Ok(out)
    }

    /// Evaluate several expressions with the given function. `is_call` is set for the arguments of a
    /// subroutine, which can refer to elements that don't exist yet.
    pub(super) fn evaluate(&mut self, items: &[Expr], out: &mut Vec<Sv>, f: Evaluate, is_call: bool) -> R<()> {
        // (a variable that is used as a number remembers that, and doesn't cause a warning again)
        let changes = |e: &Expr| !has_no_effects(e) || is_calculation(e);
        let last = if items.len() < 2 { 0 } else { items.iter().rposition(changes).unwrap_or(0) };
        let mut later = Vec::new();
        for (i, e) in items.iter().enumerate() {
            if i >= last {
                f(self, e, out)?;
            } else if let Expr::Array(a @ (Array::Lex(_) | Array::Pkg(_) | Array::Deref(..))) = e {
                let Some(a) = self.array(a, is_call)? else { continue };
                let start = out.len();
                self.array_items(&a, out)?;
                if a.tied().is_none() {
                    later.push(Later::All(start, a, out.len() - start));
                }
            } else {
                match self.operand(e, is_call)? {
                    Operand::Place(place) => {
                        later.push(Later::One(out.len(), place));
                        out.push(Sv::Undef);
                    }
                    Operand::Expr(e) => f(self, e, out)?,
                }
            }
        }
        for l in later {
            match l {
                Later::One(at, place) => out[at] = self.load(&place)?,
                // (items that have been removed are still in the list)
                Later::All(at, a, len) if a.borrow().len() == len => out[at..at + len].clone_from_slice(&a.borrow()),
                Later::All(..) => {}
            }
        }
        Ok(())
    }

    /// Find the variable or the element that is the result of an expression, or the part of the expression that is
    /// its result.
    pub(super) fn operand<'e>(&mut self, e: &'e Expr, is_call: bool) -> R<Operand<'e>> {
        let missing = Ok(Operand::Place(Place::Temp(Sv::Undef)));
        match e {
            Expr::Lex(_) | Expr::Topic | Expr::Pkg(_) | Expr::Deref(..) => self.place(e).map(Operand::Place),
            Expr::Group(n) => Ok(Operand::Place(Place::Group(*n))),
            Expr::Special(s @ (Special::Match | Special::Before | Special::After | Special::LastGroup)) => {
                Ok(Operand::Place(Place::Match(*s)))
            }
            Expr::List(l) if l.len() == 1 => self.operand(&l[0], is_call),
            Expr::Cond(b) => {
                let branch = if self.is_true(&b.0)? { &b.1 } else { &b.2 };
                self.operand(branch, is_call)
            }
            Expr::Logic(op, l) => {
                let Some((last, others)) = l.split_last() else { return missing };
                for x in others {
                    let place = match self.operand(x, is_call)? {
                        Operand::Place(p) => p,
                        Operand::Expr(x) => Place::Temp(self.scalar(x)?),
                    };
                    let v = self.load(&place)?;
                    if !self.goes_on(*op, &v)? {
                        return Ok(Operand::Place(place));
                    }
                }
                self.operand(last, is_call)
            }
            Expr::Index(b) => {
                let Some(a) = self.array(&b.0, true)? else { return missing };
                let i = self.index_value(&b.1)?;
                if a.is_magical() && a.tied().is_some() {
                    return Ok(Operand::Place(Place::Temp(self.array_get(&a, i)?)));
                }
                let len = self.array_len(&a)? as i64;
                let i = if i < 0 { i + len } else { i };
                if (0..len).contains(&i) { Ok(Operand::Place(self.item_of(&a, i as usize))) } else { missing }
            }
            Expr::Key(b) => {
                let Some(h) = self.hash(&b.0, true)? else { return missing };
                let k = self.key_value(&b.1)?;
                let place = Place::Key(h.clone(), k.clone());
                if !is_call && place.is_tied() {
                    return Ok(Operand::Place(Place::Temp(self.load(&place)?)));
                }
                if is_call || self.hash_exists(&h, &k)? { Ok(Operand::Place(place)) } else { missing }
            }
            Expr::Assign(b) if matches!(b.0, Expr::My(_)) => {
                self.void(e)?;
                let Expr::My(slot) = b.0 else { return missing };
                self.place(&Expr::Lex(slot)).map(Operand::Place)
            }
            Expr::Assign(b) | Expr::Update(_, b) if is_plain(&b.0) => {
                self.void(e)?;
                self.place(&b.0).map(Operand::Place)
            }
            Expr::IncDec(IncDec::PreInc | IncDec::PreDec, x) if is_plain(x) => {
                self.void(e)?;
                self.place(x).map(Operand::Place)
            }
            _ => Ok(Operand::Expr(e)),
        }
    }
}

/// The number of operands before the last one that can change others.
pub(super) fn last_change(items: &[Expr]) -> usize {
    if items.len() < 2 { 0 } else { items.iter().rposition(|e| !has_no_effects(e)).unwrap_or(0) }
}

/// Does this expression use variables as numbers?
fn is_calculation(e: &Expr) -> bool {
    match e {
        Expr::Binary(op, b) => op.is_numeric() || is_calculation(&b.0) || is_calculation(&b.1),
        Expr::Unary(op, x) => matches!(op, UnOp::Neg | UnOp::IntNeg) || is_calculation(x),
        Expr::Func(f, l) => matches!(f, Func::Int | Func::Abs) || l.iter().any(is_calculation),
        Expr::Interp(l) | Expr::Concat(l) | Expr::Logic(_, l) => l.iter().any(is_calculation),
        Expr::Cond(b) => is_calculation(&b.0) || is_calculation(&b.1) || is_calculation(&b.2),
        Expr::Chain(..) => true,
        _ => false,
    }
}

/// Can this expression be evaluated again without changing anything?
pub(super) fn has_no_effects(e: &Expr) -> bool {
    let array = |a: &Array| match a {
        Array::Lex(_) | Array::Pkg(_) | Array::Args => true,
        Array::Deref(e, _) => has_no_effects(e),
        _ => false,
    };
    let hash = |h: &Hash| match h {
        Hash::Lex(_) | Hash::Pkg(_) => true,
        Hash::Deref(e, _) => has_no_effects(e),
        _ => false,
    };
    match e {
        Expr::Const(_) | Expr::Lex(_) | Expr::Topic | Expr::Pkg(_) | Expr::Group(_) | Expr::Special(_) => true,
        Expr::Array(a) | Expr::LastIndex(a) => array(a),
        Expr::Hash(h) => hash(h),
        Expr::Deref(x, _) => has_no_effects(x),
        Expr::Index(b) => array(&b.0) && has_no_effects(&b.1),
        Expr::Key(b) => hash(&b.0) && has_no_effects(&b.1),
        Expr::List(l) | Expr::Interp(l) | Expr::Concat(l) | Expr::Logic(_, l) => l.iter().all(has_no_effects),
        Expr::Func(f, l) => {
            matches!(f, Func::Defined | Func::Exists | Func::Length | Func::Lc | Func::Uc | Func::Int | Func::Ref)
                && l.iter().all(has_no_effects)
        }
        Expr::Binary(_, b) => has_no_effects(&b.0) && has_no_effects(&b.1),
        Expr::Chain(b) => has_no_effects(&b.0) && b.1.iter().all(|(_, e)| has_no_effects(e)),
        Expr::Unary(_, x) => has_no_effects(x),
        Expr::Cond(b) => has_no_effects(&b.0) && has_no_effects(&b.1) && has_no_effects(&b.2),
        _ => false,
    }
}
