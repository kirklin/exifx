// SPDX-License-Identifier: GPL-3.0-or-later
//! Assignment.

use crate::perl::num::to_iv;
use super::{pairs, Interp, R};
use crate::perl::ast::*;
use crate::perl::symtab::Sigil;
use crate::perl::Sv;

impl Interp<'_> {
    /// `$x = $v`
    pub(super) fn assign(&mut self, target: &Expr, v: Sv) -> R<()> {
        match target {
            Expr::Lex(s) if self.positions.is_empty() => {
                if let Sv::Ref(c) = self.pad(*s) {
                    // (the old value is dropped after the variable has the new one)
                    let old = std::mem::replace(&mut *c.borrow_mut(), v);
                    drop(old);
                    return Ok(());
                }
                let c = self.cell(*s);
                *c.borrow_mut() = v;
                Ok(())
            }
            Expr::My(s) => {
                self.new_variable(*s, Sigil::Scalar);
                let c = self.cell(*s);
                *c.borrow_mut() = v;
                Ok(())
            }
            _ => {
                let p = self.place(target)?;
                self.store(&p, v)
            }
        }
    }

    /// `($x, @y) = ...`: returns the number of values on the right side.
    pub(super) fn assign_list(&mut self, target: &Expr, e: &Expr) -> R<usize> {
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
                    if matches!(a, Array::Args) {
                        self.frame.args_replaced = true;
                    }
                    *array.borrow_mut() = values.collect();
                    self.forget_holes(&array);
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
                        let p = self.item_place(&a, to_iv(&i))?;
                        self.store(&p, values.next().unwrap_or_default())?;
                    }
                }
            }
            Expr::KeySlice(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                if let Some(h) = self.hash(&b.0, true)? {
                    for k in keys {
                        self.hash_set(&h, crate::perl::objects::text(&k), values.next().unwrap_or_default());
                    }
                }
            }
            Expr::Local(x) => {
                self.localize(x)?;
                self.assign_items(x, values)?;
            }
            Expr::Cond(b) => {
                let x = if self.scalar(&b.0)?.truthy() { &b.1 } else { &b.2 };
                self.assign_items(x, values)?;
            }
            x => self.assign(x, values.next().unwrap_or_default())?,
        }
        Ok(())
    }

    /// `%$h = (...)`
    fn replace_hash(&mut self, h: &Sv, list: Vec<Sv>) -> R<()> {
        if let Sv::Hash(h) = h {
            let new = pairs(list);
            let old = std::mem::replace(&mut *h.borrow_mut(), new);
            drop(old);
            return Ok(());
        }
        let new = pairs(list);
        for k in self.hash_keys(h) {
            if !new.contains_key(&k) {
                self.hash_delete(h, &k);
            }
        }
        for (k, v) in new {
            self.hash_set(h, k, v);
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
