// SPDX-License-Identifier: GPL-3.0-or-later
//! `given`, `when` and the operators `~~` and `isa`.

use super::jumps::Active;
use super::{Ctl, Interp, Out, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::symtab;
use crate::perl::{num, objects, overload, Sv};
use std::rc::Rc;

impl Interp<'_> {
    /// `given (...) { ... }`: the topic is another name for the value.
    #[inline(never)]
    pub(super) fn given(&mut self, topic: &Expr, body: &Block, out: &mut Out) -> R<()> {
        let mark = self.saved.len();
        let place = self.place(topic)?;
        let v = self.load(&place)?;
        let cell = match place {
            Place::Cell(c) => c,
            _ => Rc::new(crate::perl::Var::new(v)),
        };
        let g = symtab::topic();
        let old = g.swap_scalar(Some(cell));
        self.saved.push(super::Saved::Scalar(g.clone(), old));
        let r = self.within(Active::Topic(true), |p| p.given_block(body, out));
        self.restore(mark);
        match r {
            Err(c) if matches!(*c, Ctl::Jump(Jump::Break, None)) => Ok(()),
            r => r,
        }
    }

    /// The block of `given`. Its value is that of the statement `when` that ends it.
    fn given_block(&mut self, b: &Block, out: &mut Out) -> R<()> {
        if b.labels.is_some() || matches!(out, Out::Void) {
            return self.block(b, out);
        }
        let mark = self.saved.len();
        let matched = self.matched.clone();
        let mut run = || {
            for (i, s) in b.stmts.iter().enumerate() {
                self.line = s.line;
                let has_value = i + 1 == b.stmts.len() || matches!(s.op, StmtOp::When(_));
                if has_value {
                    self.statement(&s.op, out)?;
                } else {
                    self.statement(&s.op, &mut Out::Void)?;
                }
                self.end_statement()?;
            }
            Ok(())
        };
        let r = run();
        let r = self.unwind(r, mark);
        self.matched = matched;
        r
    }

    /// `when (...) { ... }` and `default { ... }`
    #[inline(never)]
    pub(super) fn when(&mut self, w: &When, out: &mut Out) -> R<()> {
        if let Some(cond) = &w.cond {
            if !self.is_true(cond)? {
                return Ok(());
            }
        }
        let before = if let Out::List(l) = out { l.len() } else { 0 };
        match self.within(Active::When, |p| p.block(&w.body, out)) {
            Ok(()) => {}
            Err(c) if matches!(*c, Ctl::Jump(Jump::Continue, None)) => {
                match out {
                    Out::List(l) => l.truncate(before),
                    out => out.set(Sv::Undef),
                }
                return Ok(());
            }
            Err(c) => return Err(c),
        }
        if !self.active.iter().rev().any(|a| matches!(a, Active::Topic(_))) {
            let word = if w.cond.is_some() { "when" } else { "default" };
            return Err(self.die(format!("Can't \"{word}\" outside a topicalizer")));
        }
        Err(self.control(Ctl::Jump(Jump::Break, None)))
    }

    /// `break` and `continue`
    pub(super) fn leave_when(&mut self, jump: Jump) -> Box<Ctl> {
        let found = self.active.iter().rev().find_map(|a| match a {
            Active::When if jump == Jump::Continue => Some(true),
            Active::Topic(is_given) if jump == Jump::Break => Some(*is_given),
            _ => None,
        });
        match found {
            Some(true) => self.control(Ctl::Jump(jump, None)),
            Some(false) => self.die("Can't \"break\" in a loop topicalizer"),
            None if jump == Jump::Break => self.die("Can't \"break\" outside a given block"),
            None => self.die("Can't \"continue\" outside a when block"),
        }
    }

    /// `$x isa Class`
    pub(super) fn isa(&mut self, object: &Expr, class: &Expr) -> R<Sv> {
        let v = self.scalar(object)?;
        let class = self.scalar(class)?;
        let class = self.text(&class)?;
        let Some(own) = objects::class_of(&v).filter(|_| v.is_ref()) else { return Ok(Sv::bool(false)) };
        // (a class can have its own method for this)
        if let Some(code) = objects::find_method(&own, b"isa").filter(|c| c.name() != "UNIVERSAL::isa") {
            let r = self.call_code(&code, vec![v, class.into()], Want::Scalar)?.into_scalar();
            return Ok(Sv::bool(self.truth(&r)?));
        }
        Ok(Sv::bool(objects::is_a(&own, &class)))
    }

    /// `left ~~ right`
    pub(super) fn smart_match(&mut self, left: &Expr, right: &Expr) -> R<Sv> {
        let l = self.scalar(left)?;
        let r = self.scalar(right)?;
        self.matches(&l, &r).map(Sv::bool)
    }

    /// `S_do_smartmatch` in the source of Perl
    fn matches(&mut self, l: &Sv, r: &Sv) -> R<bool> {
        if !self.limit.ok() {
            return Err(self.die("Deep recursion limit exceeded"));
        }
        if overload::may_have(r) {
            if let Some(v) = self.smart_operator(r, l, true)? {
                return self.truth(&v);
            }
        }
        if r.is_undef() {
            return Ok(l.is_undef());
        }
        let is_object = |v: &Sv| !matches!(v, Sv::Regex(_)) && v.is_ref() && objects::class_of(v).is_some();
        if is_object(r) {
            return Err(self.die("Smart matching a non-overloaded object breaks encapsulation"));
        }
        // (objects are treated like scalars)
        let is_object_left = is_object(l);
        let kind = |v: &Sv| match v {
            _ if is_object_left => Kind::Other,
            Sv::Array(_) => Kind::Array,
            v if v.as_hash().is_some() => Kind::Hash,
            Sv::Regex(_) => Kind::Pattern,
            _ => Kind::Other,
        };
        let left = kind(l);
        match r {
            Sv::Code(code) => {
                let items = match left {
                    Kind::Hash => self.hash_keys(l)?.into_iter().map(Sv::Str).collect(),
                    Kind::Array => self.elements(l)?,
                    _ => vec![l.clone()],
                };
                let mut all = true;
                for v in items {
                    let v = self.call_code(code, vec![v], Want::Scalar)?.into_scalar();
                    all &= self.truth(&v)?;
                }
                Ok(all)
            }
            Sv::Array(_) => {
                let items = self.elements(r)?;
                match left {
                    Kind::Hash => self.any(items, |p, v| p.has_key(l, v)),
                    Kind::Array => {
                        let own = self.elements(l)?;
                        if own.len() != items.len() {
                            return Ok(false);
                        }
                        for (a, b) in own.iter().zip(&items) {
                            if a.is_undef() || b.is_undef() {
                                if a.is_defined() || b.is_defined() {
                                    return Ok(false);
                                }
                            } else if !self.matches(a, b)? {
                                return Ok(false);
                            }
                        }
                        Ok(true)
                    }
                    Kind::Pattern => self.any(items, |p, v| p.matches_pattern(l, v)),
                    Kind::Other if l.is_undef() => Ok(items.iter().any(Sv::is_undef)),
                    Kind::Other => self.any(items, |p, v| p.matches(l, v)),
                }
            }
            r if r.as_hash().is_some() => match left {
                _ if l.is_undef() => Ok(false),
                Kind::Hash => {
                    let (own, other) = (self.hash_keys(l)?, self.hash_keys(r)?);
                    if own.len() != other.len() {
                        return Ok(false);
                    }
                    for k in own {
                        if !self.hash_exists(r, &k)? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
                Kind::Array => {
                    let items = self.elements(l)?;
                    self.any(items, |p, v| p.has_key(r, v))
                }
                Kind::Pattern => {
                    let keys = self.hash_keys(r)?.into_iter().map(Sv::Str).collect();
                    self.any(keys, |p, v| p.matches_pattern(l, v))
                }
                Kind::Other => self.has_key(r, l),
            },
            Sv::Regex(_) => {
                let items = match left {
                    Kind::Hash => self.hash_keys(l)?.into_iter().map(Sv::Str).collect(),
                    Kind::Array => self.elements(l)?,
                    _ => vec![l.clone()],
                };
                self.any(items, |p, v| p.matches_pattern(r, v))
            }
            _ => {
                if is_object_left && overload::may_have(l) {
                    if let Some(v) = self.smart_operator(l, r, false)? {
                        return self.truth(&v);
                    }
                }
                if l.is_undef() {
                    return Ok(false);
                }
                let is_number = |v: &Sv| matches!(v, Sv::Int(_) | Sv::Uint(_) | Sv::Num(_));
                let is_nummy = matches!(r, Sv::Str(s) if num::looks_like_number(s)) && is_number(l);
                let op = if is_number(r) || is_nummy { BinOp::NumEq } else { BinOp::StrEq };
                let e = Expr::Topic;
                let v = self.apply(op, l, r, &e, &e, true)?;
                self.truth(&v)
            }
        }
    }

    /// The operator of a class for `~~`.
    fn smart_operator(&mut self, object: &Sv, other: &Sv, swapped: bool) -> R<Option<Sv>> {
        self.overloaded_smart_match(object, other, swapped)
    }

    fn elements(&mut self, v: &Sv) -> R<Vec<Sv>> {
        let mut items = Vec::new();
        if let Sv::Array(a) = v {
            self.array_items(a, &mut items)?;
        }
        Ok(items)
    }

    fn any(&mut self, items: Vec<Sv>, mut test: impl FnMut(&mut Self, &Sv) -> R<bool>) -> R<bool> {
        for v in items {
            if test(self, &v)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn has_key(&mut self, h: &Sv, key: &Sv) -> R<bool> {
        let key = self.text(key)?;
        self.hash_exists(h, &key)
    }

    fn matches_pattern(&mut self, pattern: &Sv, v: &Sv) -> R<bool> {
        let Sv::Regex(r) = pattern else { return Ok(false) };
        let text = self.text(v)?;
        let Some(c) = r.captures(&text) else { return Ok(false) };
        self.set_matched(&text, &c, r);
        Ok(true)
    }
}

/// The type of an operand.
enum Kind {
    Array,
    Hash,
    Pattern,
    Other,
}
