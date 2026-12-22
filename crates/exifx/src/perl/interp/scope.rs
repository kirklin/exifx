// SPDX-License-Identifier: GPL-3.0-or-later
//! What happens at the end of a statement or block: `local` restores values, files are closed, and
//! objects without references are destroyed.

use super::handles::update_autoflush;
use super::vars::is_magic;
use super::{Ctl, Interp, Place, Saved, Want, R};
use crate::pcat;
use crate::perl::ast::*;
use crate::perl::symtab::{self, Glob};
use crate::perl::{destroy, io, objects, ArrayRef, Hv, PStr, ScalarRef, Sv};
use std::rc::Rc;

impl Interp<'_> {
    // ---- objects and files -------------------------------------------------------------

    /// This is done after each statement.
    #[inline]
    pub(super) fn end_statement(&mut self) -> R<()> {
        self.update_links()?;
        if destroy::is_pending() { self.destroy_objects() } else { Ok(()) }
    }

    /// Clear the variables of a block that has ended, the last one first.
    #[inline(never)]
    pub(super) fn release(&mut self, b: &Block) {
        for s in b.slots.clone().rev() {
            let is_used = match self.pad(s) {
                Sv::Ref(c) => {
                    c.is_magical()
                        || !matches!(&*c.borrow(), Sv::Undef | Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) | Sv::Str(_))
                }
                Sv::Array(a) => a.is_magical() || !a.borrow().is_empty(),
                Sv::Hash(h) => h.is_magical() || !h.borrow().is_empty(),
                _ => false,
            };
            // (a variable that was declared with `state` keeps its value, and one from outside of the subroutine
            // that is used here first doesn't belong to the block)
            let is_kept = |body: &Rc<Body>| {
                body.statics.iter().any(|(slot, _)| *slot == s) || body.captures.iter().any(|(_, slot)| *slot == s)
            };
            if is_used && !self.frame.body.as_ref().is_some_and(is_kept) {
                self.set_pad(s, Sv::Undef);
            }
        }
    }

    /// Call the method `DESTROY` of objects that have no references any more, and close files whose handles are gone.
    #[inline(never)]
    pub(in crate::perl) fn destroy_objects(&mut self) -> R<()> {
        while let Some(object) = destroy::next() {
            if let Sv::Glob(file) = &object {
                file.io().map_or(Ok(()), |h| self.with_encodings(|| h.close_rest()))?;
                continue;
            }
            self.destroy(&object)?;
            destroy::finish(object);
        }
        Ok(())
    }

    /// Call the method `DESTROY` of an object. An error in it is only a warning.
    pub(in crate::perl) fn destroy(&mut self, object: &Sv) -> R<()> {
        let Some(code) = objects::class_of(object).and_then(|c| destroy::destructor(&c)) else { return Ok(()) };
        let mark = self.saved.len();
        let callers = self.callers.len();
        let line = self.line;
        let result = self.within(super::Active::Eval, |p| p.call_code(&code, vec![object.clone()], Want::Void));
        if let Err(c) = result {
            let c = self.died(c);
            self.restore(mark);
            self.callers.truncate(callers);
            self.line = line;
            match *c {
                Ctl::Die(v) => {
                    let text = self.text(&v)?;
                    let message = pcat!["\t(in cleanup) ", text];
                    if message.ends_with(b"\n") { self.issue_warning(message)? } else { self.warn(message)? }
                }
                c => return Err(Box::new(c)),
            }
        }
        Ok(())
    }

    // ---- local -------------------------------------------------------------------------

    /// `local ...`: save the current value, which is restored at the end of the block.
    pub(super) fn localize(&mut self, e: &Expr) -> R<()> {
        match e {
            Expr::List(l) => {
                for x in l {
                    self.localize(x)?;
                }
            }
            Expr::Pkg(g) => self.localize_scalar(g.clone()),
            Expr::Topic => self.localize_scalar(symtab::topic()),
            Expr::Special(Special::Errno) => {
                self.saved.push(Saved::Errno(io::errno_number() as i32));
                io::set_errno(0);
            }
            Expr::Special(Special::LineNumber) => {
                // (only the file that was read last is remembered, and not its number)
                self.saved.push(Saved::LastRead(io::last_read_state()));
                if io::last_read().is_none() {
                    self.localize_scalar(symtab::glob(b"main::."));
                }
            }
            Expr::Array(Array::Pkg(g)) => self.localize_array(g),
            Expr::Hash(Hash::Pkg(g)) => self.localize_hash(g),
            Expr::Glob(g) => self.localize_glob(g),
            Expr::GlobDeref(..) => {
                if let Sv::Glob(g) = self.scalar(e)? {
                    self.localize_glob(&g);
                }
            }
            Expr::Deref(x, strict) => {
                let g = self.symbolic(x, *strict, "a SCALAR")?;
                self.localize_scalar(g);
            }
            Expr::Array(Array::Deref(x, strict)) => {
                let g = self.symbolic(x, *strict, "an ARRAY")?;
                self.localize_array(&g);
            }
            Expr::Hash(Hash::Deref(x, strict)) => {
                let g = self.symbolic(x, *strict, "a HASH")?;
                self.localize_hash(&g);
            }
            Expr::Key(_) => {
                let place = self.place(e)?;
                self.localize_element(place)?;
            }
            Expr::Index(b) => {
                if let Some(a) = self.array(&b.0, true)? {
                    let i = self.index_value(&b.1)?;
                    self.localize_item(a, i)?;
                }
            }
            Expr::KeySlice(b) => {
                let mut keys = Vec::new();
                self.list(&b.1, &mut keys)?;
                if let Some(h) = self.hash(&b.0, true)? {
                    for k in keys {
                        let k = self.key_text(k)?;
                        self.localize_element(Place::Key(h.clone(), k))?;
                    }
                }
            }
            Expr::Slice(b) => {
                let mut index = Vec::new();
                self.list(&b.1, &mut index)?;
                if let Some(a) = self.array(&b.0, true)? {
                    for i in index {
                        let i = self.index_of(&i)?;
                        self.localize_item(a.clone(), i)?;
                    }
                }
            }
            Expr::Cond(b) => {
                let x = if self.is_true(&b.0)? { &b.1 } else { &b.2 };
                self.localize(x)?;
            }
            Expr::Assign(b) => self.localize(&b.0)?,
            _ => {}
        }
        Ok(())
    }

    /// The variables that a string names (`local $$name`). A reference isn't allowed here.
    fn symbolic(&mut self, e: &Expr, strict: bool, what: &str) -> R<Rc<Glob>> {
        match self.scalar(e)? {
            Sv::Glob(g) => Ok(g),
            v if v.is_ref() || v.is_undef() => Err(self.die("Can't localize through a reference")),
            v if strict => Err(self.strict_refs(&v, what)),
            v => {
                let name = self.text(&v)?;
                Ok(symtab::glob(&self.full_name(&name)))
            }
        }
    }

    pub(super) fn localize_scalar(&mut self, g: Rc<Glob>) {
        let old = g.swap_scalar(Some(ScalarRef::default()));
        if is_magic(&g) && g.name != "main::/" {
            g.set(0);
            update_autoflush(&g);
        }
        self.saved.push(Saved::Scalar(g, old));
    }

    fn localize_array(&mut self, g: &Rc<Glob>) {
        let old = g.swap_array(Some(ArrayRef::default()));
        self.saved.push(Saved::Array(g.clone(), old));
    }

    fn localize_hash(&mut self, g: &Rc<Glob>) {
        let old = g.swap_hash(Some(Sv::hash(Hv::new())));
        self.saved.push(Saved::Hash(g.clone(), old));
    }

    fn localize_glob(&mut self, g: &Rc<Glob>) {
        let old = g.take();
        self.saved.push(Saved::Glob(g.clone(), Box::new(old)));
    }

    pub(super) fn localize_element(&mut self, place: Place) -> R<()> {
        if let Place::Key(h, k) = place {
            let old = if self.hash_exists(&h, &k)? { Some(self.hash_get(&h, &k)?) } else { None };
            self.saved.push(Saved::Entry(h.clone(), k.clone(), old));
            // (the object of a tied hash only gets the new value)
            if !matches!(&h, Sv::Hash(h) if h.is_magical() && h.tied().is_some()) {
                self.hash_set(&h, k, Sv::Undef)?;
            }
        }
        Ok(())
    }

    pub(super) fn localize_item(&mut self, a: ArrayRef, i: i64) -> R<()> {
        let at = if i < 0 { i + self.array_len(&a)? as i64 } else { i };
        let Ok(i) = usize::try_from(at) else {
            return Err(self.die(format!("Modification of non-creatable array value attempted, subscript {i}")));
        };
        if let Some(alias) = a.alias(i) {
            // (an item of `@_` is another variable for a while)
            a.change_aliases(|l| l[i] = None);
            self.saved.push(Saved::Alias(a.clone(), i, alias));
            return self.store(&Place::Index(a, i), Sv::Undef);
        }
        let old = if self.array_exists(&a, i as i64)? { Some(self.array_get(&a, i as i64)?) } else { None };
        self.store(&Place::Index(a.clone(), i), Sv::Undef)?;
        self.saved.push(Saved::Item(a, i, old));
        Ok(())
    }

    /// Restore the values that were saved since the given mark.
    pub(super) fn restore(&mut self, mark: usize) {
        while self.saved.len() > mark {
            match self.saved.pop() {
                Some(Saved::Scalar(g, v)) => {
                    drop(g.swap_scalar(v));
                    update_autoflush(&g);
                }
                Some(Saved::Array(g, v)) => drop(g.swap_array(v)),
                Some(Saved::Hash(g, v)) => drop(g.swap_hash(v)),
                Some(Saved::Glob(g, old)) => g.take_from(&old),
                // (an error of a tied variable can't be reported here)
                Some(Saved::Item(a, i, v)) => drop(match v {
                    Some(v) => self.array_set(&a, i, v),
                    None => self.array_delete(&a, i as i64).map(drop),
                }),
                Some(Saved::Entry(h, k, v)) => drop(match v {
                    Some(v) => self.hash_set(&h, k, v),
                    None => self.hash_delete(&h, &k).map(drop),
                }),
                Some(Saved::Alias(a, i, alias)) => a.change_aliases(|l| {
                    if let Some(item) = l.get_mut(i) {
                        *item = Some(alias);
                    }
                }),
                Some(Saved::Slot(s, v)) => self.set_pad(s, v),
                Some(Saved::Errno(n)) => io::set_errno(n),
                Some(Saved::LastRead(last)) => io::set_last_read_state(last),
                None => break,
            }
        }
    }

    /// Name of the variable in a slot. (In Perl such names are always strings in UTF-8.)
    pub(super) fn slot_name(&self, s: Slot) -> Option<PStr> {
        self.frame.body.as_ref()?.names.get(s as usize).map(|n| n.clone().with_utf8(true))
    }
}
