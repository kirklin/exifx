// SPDX-License-Identifier: GPL-3.0-or-later
//! What can be done with an array, including those that aren't ordinary ones: `@_` refers to the arguments of a
//! call, and an array may be tied to an object.

use super::vars::MAX_HOLES;
use super::{same, Interp, Place, R};
use crate::perl::interp::ops::MAX_REPEAT;
use crate::perl::num::to_iv;
use crate::perl::{objects, ArrayRef, Sv, Var};
use std::rc::{Rc, Weak};

/// Is this a reference to the same array?
pub(super) fn is_array(w: &Weak<Var<Vec<Sv>>>, a: &ArrayRef) -> bool {
    std::ptr::eq(w.as_ptr(), Rc::as_ptr(a))
}

/// `$a[$i]`: a negative index counts from the end.
pub(super) fn at(a: &[Sv], i: i64) -> Option<&Sv> {
    if i >= 0 { a.get(i as usize) } else { a.len().checked_sub(i.unsigned_abs() as usize).and_then(|i| a.get(i)) }
}

impl Interp<'_> {
    // ---- elements that have never been set ---------------------------------------------

    /// Index of an element of an array if it exists. A negative one counts from the end.
    pub(super) fn existing_index(&self, a: &ArrayRef, i: i64) -> Option<usize> {
        let n = a.borrow().len();
        let i = if i >= 0 { usize::try_from(i).ok()? } else { n.checked_sub(usize::try_from(i.unsigned_abs()).ok()?)? };
        (i < n && !self.holes.iter().any(|h| h.1 == i && is_array(&h.0, a))).then_some(i)
    }

    /// All elements of an array exist, because it has new contents.
    pub(super) fn forget_holes(&mut self, a: &ArrayRef) {
        self.holes.retain(|h| !is_array(&h.0, a));
    }

    /// The elements of an array have moved by a number of places, or some have been removed at its end.
    fn move_holes(&mut self, a: &ArrayRef, by: i64) {
        if self.holes.is_empty() {
            return;
        }
        let len = a.borrow().len();
        self.holes.retain_mut(|(array, i)| {
            if !is_array(array, a) {
                return true;
            }
            let to = i64::try_from(*i).ok().and_then(|i| usize::try_from(i + by).ok()).filter(|n| *n < len);
            *i = to.unwrap_or_default();
            to.is_some()
        });
    }

    // ---- reading -----------------------------------------------------------------------

    /// The number of items.
    #[inline]
    pub(super) fn array_len(&mut self, a: &ArrayRef) -> R<usize> {
        if a.is_magical() { self.magical_len(a) } else { Ok(a.borrow().len()) }
    }

    #[inline(never)]
    fn magical_len(&mut self, a: &ArrayRef) -> R<usize> {
        let Some(object) = a.tied() else { return Ok(a.borrow().len()) };
        let n = self.tied_scalar(&object, "FETCHSIZE", Vec::new())?;
        Ok(self.number(&n)?.to_int().max(0) as usize)
    }

    /// `$a[$i]`, or undef if there is no such item. A negative index counts from the end.
    #[inline]
    pub(super) fn array_get(&mut self, a: &ArrayRef, i: i64) -> R<Sv> {
        if a.is_magical() {
            return self.magical_item(a, i);
        }
        Ok(at(&a.borrow(), i).cloned().unwrap_or_default())
    }

    #[inline(never)]
    fn magical_item(&mut self, a: &ArrayRef, i: i64) -> R<Sv> {
        if let Some(object) = a.tied() {
            let i = if i < 0 { i + self.magical_len(a)? as i64 } else { i };
            return if i < 0 { Ok(Sv::Undef) } else { self.tied_scalar(&object, "FETCH", vec![Sv::Int(i)]) };
        }
        let len = a.borrow().len();
        let Some(i) = (if i < 0 { len.checked_sub(i.unsigned_abs() as usize) } else { Some(i as usize) }) else {
            return Ok(Sv::Undef);
        };
        match a.alias(i) {
            Some(place) => self.load(&place),
            None => Ok(a.borrow().get(i).cloned().unwrap_or_default()),
        }
    }

    /// Add all items to a list.
    #[inline]
    pub(super) fn array_items(&mut self, a: &ArrayRef, out: &mut Vec<Sv>) -> R<()> {
        if a.is_magical() {
            for i in 0..self.magical_len(a)? {
                if i > MAX_REPEAT / 16 {
                    return Err(self.die("Out of memory during list extend"));
                }
                out.push(self.magical_item(a, i as i64)?);
            }
            return Ok(());
        }
        out.extend_from_slice(&a.borrow());
        Ok(())
    }

    /// `exists $a[$i]`
    pub(super) fn array_exists(&mut self, a: &ArrayRef, i: i64) -> R<bool> {
        let Some(object) = a.tied() else { return Ok(self.existing_index(a, i).is_some()) };
        let i = if i < 0 { i + self.magical_len(a)? as i64 } else { i };
        if i < 0 {
            return Ok(false);
        }
        let v = self.tied_scalar(&object, "EXISTS", vec![Sv::Int(i)])?;
        self.truth(&v)
    }

    // ---- changes -----------------------------------------------------------------------

    /// `$a[$i] = $v`
    pub(super) fn array_set(&mut self, a: &ArrayRef, i: usize, v: Sv) -> R<()> {
        if a.is_magical() {
            if let Some(object) = a.tied() {
                return self.tied_scalar(&object, "STORE", vec![i.into(), v]).map(drop);
            }
            if let Some(place) = a.alias(i) {
                self.store(&place, v.clone())?;
            }
        }
        let mut items = a.borrow_mut();
        match items.get_mut(i) {
            Some(x) => {
                // (the old value is dropped after the element has the new one)
                let old = std::mem::replace(x, v);
                drop(items);
                drop(old);
                if !self.holes.is_empty() {
                    self.holes.retain(|h| h.1 != i || !is_array(&h.0, a));
                }
            }
            None => {
                if i > MAX_REPEAT / 16 {
                    return Err(self.die("Out of memory!"));
                }
                let n = items.len();
                items.resize(i, Sv::Undef);
                items.push(v);
                self.holes.extend((n..i).take(MAX_HOLES).map(|i| (Rc::downgrade(a), i)));
            }
        }
        Ok(())
    }

    /// `@a = (...)`
    pub(super) fn array_assign(&mut self, a: &ArrayRef, values: Vec<Sv>) -> R<()> {
        if let Some(object) = a.tied() {
            self.tied_scalar(&object, "CLEAR", Vec::new())?;
            if !values.is_empty() {
                self.tied_scalar(&object, "EXTEND", vec![values.len().into()])?;
            }
            for (i, v) in values.into_iter().enumerate() {
                self.tied_scalar(&object, "STORE", vec![i.into(), v])?;
            }
            return Ok(());
        }
        a.forget_aliases();
        let old = std::mem::replace(&mut *a.borrow_mut(), values);
        drop(old);
        if !self.holes.is_empty() {
            self.forget_holes(a);
        }
        self.check_parents(a)
    }

    /// It is an error if a class inherits from itself.
    #[inline]
    fn check_parents(&self, a: &ArrayRef) -> R<()> {
        let class = if a.is_magical() { a.child().and_then(|c| objects::recursive_class(&c, true)) } else { None };
        class.map_or(Ok(()), |c| Err(self.die(format!("Recursive inheritance detected in package '{c}'"))))
    }

    /// `$#a = $n - 1`
    pub(super) fn array_resize(&mut self, a: &ArrayRef, n: usize) -> R<()> {
        if let Some(object) = a.tied() {
            return self.tied_scalar(&object, "STORESIZE", vec![n.into()]).map(drop);
        }
        if n > MAX_REPEAT / 16 {
            return Err(self.die("Out of memory!"));
        }
        let old = a.borrow().len();
        a.change_aliases(|l| l.truncate(n));
        let cut = if n < old { a.borrow_mut().split_off(n) } else { Vec::new() };
        drop(cut);
        a.borrow_mut().resize(n, Sv::Undef);
        self.move_holes(a, 0);
        self.holes.extend((old..n).take(MAX_HOLES).map(|i| (Rc::downgrade(a), i)));
        Ok(())
    }

    /// `push`
    pub(super) fn array_push(&mut self, a: &ArrayRef, items: Vec<Sv>) -> R<()> {
        if let Some(object) = a.tied() {
            return self.tied_scalar(&object, "PUSH", items).map(drop);
        }
        a.change_aliases(|l| l.resize_with(l.len() + items.len(), || None));
        a.borrow_mut().extend(items);
        self.check_parents(a)
    }

    /// `unshift`
    pub(super) fn array_unshift(&mut self, a: &ArrayRef, items: Vec<Sv>) -> R<()> {
        if let Some(object) = a.tied() {
            return self.tied_scalar(&object, "UNSHIFT", items).map(drop);
        }
        let n = items.len();
        a.change_aliases(|l| drop(l.splice(0..0, std::iter::repeat_with(|| None).take(n))));
        a.borrow_mut().splice(0..0, items);
        self.move_holes(a, n as i64);
        self.check_parents(a)
    }

    /// `pop`
    pub(super) fn array_pop(&mut self, a: &ArrayRef) -> R<Sv> {
        if a.is_magical() {
            if let Some(object) = a.tied() {
                return self.tied_scalar(&object, "POP", Vec::new());
            }
            let last = a.borrow().len().checked_sub(1).and_then(|i| a.alias(i));
            a.change_aliases(|l| drop(l.pop()));
            let v = a.borrow_mut().pop().unwrap_or_default();
            return last.map_or(Ok(v), |p| self.load(&p));
        }
        let v = a.borrow_mut().pop().unwrap_or_default();
        self.move_holes(a, 0);
        Ok(v)
    }

    /// `shift`
    pub(super) fn array_shift(&mut self, a: &ArrayRef) -> R<Sv> {
        if a.is_magical() {
            return match self.shift_place(a)? {
                Place::Temp(v) => Ok(v),
                place => self.load(&place),
            };
        }
        if a.borrow().is_empty() {
            return Ok(Sv::Undef);
        }
        let v = a.borrow_mut().remove(0);
        self.move_holes(a, -1);
        Ok(v)
    }

    /// Remove the first item, and return the variable that it stands for, or its value.
    pub(super) fn shift_place(&mut self, a: &ArrayRef) -> R<Place> {
        if let Some(object) = a.tied() {
            return self.tied_scalar(&object, "SHIFT", Vec::new()).map(Place::Temp);
        }
        if a.borrow().is_empty() {
            return Ok(Place::Temp(Sv::Undef));
        }
        let first = a.alias(0);
        a.change_aliases(|l| drop(if l.is_empty() { None } else { l.remove(0) }));
        let v = a.borrow_mut().remove(0);
        self.move_holes(a, -1);
        Ok(first.unwrap_or(Place::Temp(v)))
    }

    /// `splice`: replaces `count` items from `from`, and returns the old ones.
    pub(super) fn array_splice(&mut self, a: &ArrayRef, from: usize, count: usize, new: Vec<Sv>) -> R<Vec<Sv>> {
        let added = new.len();
        a.change_aliases(|l| {
            l.resize_with(l.len().max(from + count), || None);
            l.splice(from..from + count, std::iter::repeat_with(|| None).take(added));
        });
        if !self.holes.is_empty() {
            self.forget_holes(a);
        }
        let removed = a.borrow_mut().splice(from..from + count, new).collect();
        Ok(removed)
    }

    /// `delete $a[$i]`: the array gets shorter if it is the last item.
    pub(super) fn array_delete(&mut self, a: &ArrayRef, i: i64) -> R<Sv> {
        if let Some(object) = a.tied() {
            let i = if i < 0 { i + self.magical_len(a)? as i64 } else { i };
            return if i < 0 { Ok(Sv::Undef) } else { self.tied_scalar(&object, "DELETE", vec![Sv::Int(i)]) };
        }
        let len = a.borrow().len() as i64;
        let i = if i < 0 { i + len } else { i };
        if i < 0 || i >= len {
            return Ok(Sv::Undef);
        }
        let i = i as usize;
        a.change_aliases(|l| {
            if let Some(alias) = l.get_mut(i) {
                *alias = None;
            }
        });
        if i + 1 < len as usize {
            let old = a.borrow_mut().get_mut(i).map(std::mem::take).unwrap_or_default();
            self.holes.push((Rc::downgrade(a), i));
            return Ok(old);
        }
        let old = a.borrow_mut().pop().unwrap_or_default();
        self.move_holes(a, 0);
        // (elements before it that don't exist are removed as well)
        loop {
            let last = a.borrow().len() as i64 - 1;
            if last < 0 || self.existing_index(a, last).is_some() {
                break;
            }
            a.borrow_mut().pop();
            self.move_holes(a, 0);
        }
        Ok(old)
    }

    /// `undef @a`
    pub(super) fn array_clear(&mut self, a: &ArrayRef) -> R<()> {
        if let Some(object) = a.tied() {
            return self.tied_scalar(&object, "CLEAR", Vec::new()).map(drop);
        }
        self.array_assign(a, Vec::new())
    }

    /// The place of item `i` of an array: for `@_`, this is the argument itself.
    pub(super) fn item_of(&self, a: &ArrayRef, i: usize) -> Place {
        let alias = if a.is_magical() { a.alias(i) } else { None };
        alias.unwrap_or_else(|| Place::Index(a.clone(), i))
    }

    // ---- arguments ---------------------------------------------------------------------

    /// After a function of ExifTool has been called: assign the values of `@_` that it has changed.
    pub(super) fn assign_arguments(&mut self, old: &[Sv], a: &ArrayRef, places: &[Option<Place>]) -> R<()> {
        for (i, place) in places.iter().enumerate() {
            let Some(place) = place else { continue };
            let new = a.borrow().get(i).cloned();
            if let (Some(new), Some(old)) = (new, old.get(i)) {
                // (`utf8::upgrade` may change how a constant is stored)
                let is_equal = || matches!(place, Place::Const(_)) && matches!((old, &new), (Sv::Str(a), Sv::Str(b)) if a == b);
                if !same(old, &new) && !is_equal() {
                    self.store(place, new)?;
                }
            }
        }
        Ok(())
    }

    /// The value of `$NEGATIVE_INDICES` and the like isn't supported: an index is always converted.
    pub(super) fn index_of(&mut self, v: &Sv) -> R<i64> {
        Ok(to_iv(&self.number(v)?))
    }
}
