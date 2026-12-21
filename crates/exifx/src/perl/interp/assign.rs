// SPDX-License-Identifier: GPL-3.0-or-later
//! Assignment.

use crate::perl::num::to_iv;
use super::vars::is_magic;
use super::{pairs, Interp, R};
use crate::perl::ast::*;
use crate::perl::symtab::Sigil;
use crate::perl::{ArrayRef, Sv};

impl Interp<'_> {
    /// `$x = $v`
    /// The value for an assignment.
    pub(super) fn new_value(&mut self, target: &Expr, e: &Expr) -> R<Sv> {
        match (target, e) {
            (Expr::Lex(_) | Expr::My(_), e) => self.scalar(e),
            // (the variable is an operand of the concatenation)
            (_, Expr::Interp(parts) | Expr::Concat(parts)) if parts.len() > 1 => self.concat(parts, false),
            (_, e) => self.scalar(e),
        }
    }

    /// Can this variable have another value than the one that was assigned to it?
    pub(super) fn is_special(&self, target: &Expr) -> bool {
        match target {
            Expr::Lex(s) => matches!(self.pad(*s), Sv::Ref(c) if c.is_magical() && c.tied().is_some()),
            Expr::Pkg(g) => is_magic(g) || g.scalar_is_tied(),
            _ => false,
        }
    }

    pub(super) fn assign(&mut self, target: &Expr, v: Sv) -> R<()> {
        match target {
            Expr::Lex(s) if self.positions.is_empty() => {
                if let Sv::Ref(c) = self.pad(*s) {
                    if !c.is_magical() {
                        // (the old value is dropped after the variable has the new one)
                        let old = c.replace(v);
                        drop(old);
                        return Ok(());
                    }
                }
                let c = self.cell(*s);
                self.set_cell(&c, v)
            }
            Expr::My(s) => {
                self.new_variable(*s, Sigil::Scalar);
                let c = self.cell(*s);
                *c.borrow_mut() = v;
                Ok(())
            }
            Expr::Call(c) => {
                let p = self.call_place(c)?;
                self.store(&p, v)
            }
            Expr::Ref(x) => self.assign_alias(x, &v),
            Expr::CodeRef(_) => self.assign_alias(target, &v),
            _ => {
                let p = self.place(target)?;
                self.store(&p, v)
            }
        }
    }

    /// `($x, @y) = ...`: returns the number of values on the right side.
    pub(super) fn assign_list(&mut self, target: &Expr, e: &Expr) -> R<usize> {
        if let (Expr::List(l), Expr::Array(Array::Args), Some(args)) = (target, e, &self.frame.args) {
            if l.iter().all(|x| matches!(x, Expr::My(_))) {
                let args = args.clone();
                return self.assign_arguments_to(l, &args);
            }
        }
        let values = match undivided(e) {
            // (Perl only splits as much as is needed)
            Some(args) => self.split(args, scalar_targets(target))?,
            None => {
                let mut values = Vec::new();
                self.list(e, &mut values)?;
                values
            }
        };
        let n = values.len();
        let mut values = values.into_iter();
        self.assign_items(target, &mut values)?;
        Ok(n)
    }

    /// `my ($x, $y) = @_`, which is how most subroutines start
    fn assign_arguments_to(&mut self, variables: &[Expr], args: &ArrayRef) -> R<usize> {
        for (i, x) in variables.iter().enumerate() {
            if let Expr::My(slot) = x {
                let v = self.array_get(args, i as i64)?;
                self.new_variable(*slot, Sigil::Scalar);
                self.cell(*slot).replace(v);
            }
        }
        self.array_len(args)
    }

    /// Assign values to all variables of a list.
    fn assign_items(&mut self, target: &Expr, values: &mut std::vec::IntoIter<Sv>) -> R<()> {
        match target {
            Expr::List(l) => {
                for x in l {
                    self.assign_items(x, values)?;
                }
            }
            // the value is skipped
            Expr::Const(Sv::Undef) => drop(values.next()),
            Expr::Func(Func::Undef, args) if args.is_empty() => drop(values.next()),
            Expr::Array(a) => {
                if let Some(array) = self.array(a, true)? {
                    self.array_assign(&array, values.collect())?;
                }
            }
            Expr::Hash(h) => {
                let list: Vec<Sv> = values.collect();
                if list.len() % 2 == 1 {
                    let msg = if list.len() == 1 && list[0].is_ref() {
                        "Reference found where even-sized list expected"
                    } else {
                        "Odd number of elements in hash assignment"
                    };
                    self.warn(msg)?;
                }
                if let Some(h) = self.hash(h, true)? {
                    self.replace_hash(&h, list)?;
                }
            }
            Expr::Slice(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                if let Some(a) = self.array(&b.0, true)? {
                    for i in index {
                        let i = self.index_of(&i)?;
                        let p = self.item_place(&a, i)?;
                        self.store(&p, values.next().unwrap_or_default())?;
                    }
                }
            }
            Expr::KeySlice(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                if let Some(h) = self.hash(&b.0, true)? {
                    for k in keys {
                        let k = self.key_text(k)?;
                        self.hash_set(&h, k, values.next().unwrap_or_default())?;
                    }
                }
            }
            Expr::Local(x) => {
                self.localize(x)?;
                self.assign_items(x, values)?;
            }
            Expr::Cond(b) => {
                let x = if self.is_true(&b.0)? { &b.1 } else { &b.2 };
                self.assign_items(x, values)?;
            }
            x => self.assign(x, values.next().unwrap_or_default())?,
        }
        Ok(())
    }

    /// `%$h = (...)`
    fn replace_hash(&mut self, h: &Sv, list: Vec<Sv>) -> R<()> {
        if let Sv::Hash(h) = h {
            if let Some(object) = h.tied() {
                return self.assign_tied_hash(&object, list);
            }
            let new = pairs(self.text_keys(list)?);
            let old = h.replace(new);
            drop(old);
            return Ok(());
        }
        let new = pairs(self.text_keys(list)?);
        for k in self.hash_keys(h)? {
            if !new.contains_key(&k) {
                self.hash_delete(h, &k)?;
            }
        }
        for (k, v) in new {
            self.hash_set(h, k, v)?;
        }
        Ok(())
    }
}

/// The arguments of `split` if this is all that an expression consists of, and no limit is given.
fn undivided(e: &Expr) -> Option<&[Expr]> {
    match e {
        Expr::List(l) if l.len() == 1 => undivided(&l[0]),
        Expr::Func(Func::Split, args) => match &args[..] {
            [_, _] => Some(args),
            [_, _, Expr::Const(n)] if to_iv(n) == 0 => Some(args),
            _ => None,
        },
        _ => None,
    }
}

/// Number of scalars to which a list assignment gives a value, if it has no arrays or hashes.
fn scalar_targets(target: &Expr) -> Option<usize> {
    match target {
        Expr::List(l) => l.iter().map(scalar_targets).sum(),
        Expr::Local(x) => scalar_targets(x),
        Expr::Array(_) | Expr::Hash(_) | Expr::Slice(_) | Expr::KeySlice(_) | Expr::Call(_) | Expr::Cond(_) => None,
        _ => Some(1),
    }
}
