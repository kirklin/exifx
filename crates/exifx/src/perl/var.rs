// SPDX-License-Identifier: GPL-3.0-or-later
//! Variables that references can point to: scalars, arrays and hashes.
//!
//! A variable may have what Perl calls "magic": the class into which it was blessed, and the object
//! that handles all uses of it (`tie`). Nearly all variables have none, which a look at one pointer
//! shows.

use super::destroy;
use super::interp::Place;
use super::{Hv, PStr, Sv};
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Deref;
use std::rc::{Rc, Weak};

/// What a variable can contain.
pub trait Content: Default + Sized + 'static {
    /// The reference to a variable.
    fn reference(var: Rc<Var<Self>>) -> Sv;
}

impl Content for Sv {
    fn reference(var: Rc<Var<Sv>>) -> Sv {
        Sv::Ref(var)
    }
}

impl Content for Vec<Sv> {
    fn reference(var: Rc<Var<Vec<Sv>>>) -> Sv {
        Sv::Array(var)
    }
}

impl Content for Hv {
    fn reference(var: Rc<Var<Hv>>) -> Sv {
        Sv::Hash(var)
    }
}

/// A variable. Its contents are used like those of a [`RefCell`].
#[derive(Default)]
pub struct Var<T: Content> {
    value: RefCell<T>,
    magic: OnceCell<Box<Magic<T>>>,
}

/// What only a few variables have.
struct Magic<T: Content> {
    /// The class into which the variable was blessed.
    class: RefCell<Option<PStr>>,
    /// The object that handles all uses of the variable.
    tied: RefCell<Option<Sv>>,
    /// The variables for which the items of `@_` stand. (A scalar has one if it stands for `$1`.)
    aliases: RefCell<Vec<Option<Place>>>,
    /// The class whose parents are in this array (`@Class::ISA`).
    child: OnceCell<PStr>,
    /// Is this a constant, which can't be changed?
    is_constant: Cell<bool>,
    /// The memory of the variable, which nothing else can use as long as this exists. So its address, which
    /// identifies the variable, stays unique even while an object is being destroyed.
    _memory: Weak<Var<T>>,
    /// The address of the variable.
    addr: Cell<usize>,
    /// `DESTROY` has been called.
    is_destroyed: Cell<bool>,
}

impl<T: Content> Deref for Var<T> {
    type Target = RefCell<T>;

    #[inline]
    fn deref(&self) -> &RefCell<T> {
        &self.value
    }
}

impl<T: Content + std::fmt::Debug> std::fmt::Debug for Var<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl<T: Content> From<T> for Var<T> {
    fn from(value: T) -> Var<T> {
        Var::new(value)
    }
}

impl<T: Content> Var<T> {
    pub fn new(value: T) -> Var<T> {
        Var { value: RefCell::new(value), magic: OnceCell::new() }
    }

    /// May this be an object, or a variable that is tied?
    #[inline]
    pub fn is_magical(&self) -> bool {
        self.magic.get().is_some()
    }

    /// The address, which identifies the variable.
    pub fn addr(&self) -> usize {
        self.magic.get().map_or(std::ptr::from_ref(self) as usize, |m| m.addr.get())
    }

    /// The magic of a variable, which is added if it has none.
    fn magic(var: &Rc<Var<T>>) -> &Magic<T> {
        var.magic.get_or_init(|| {
            Box::new(Magic {
                class: RefCell::default(),
                tied: RefCell::default(),
                aliases: RefCell::default(),
                child: OnceCell::new(),
                is_constant: Cell::new(false),
                _memory: Rc::downgrade(var),
                addr: Cell::new(Rc::as_ptr(var) as usize),
                is_destroyed: Cell::new(false),
            })
        })
    }

    /// `ref $x` for an object.
    pub fn class(&self) -> Option<PStr> {
        self.magic.get()?.class.borrow().clone()
    }

    /// `bless`
    pub fn set_class(var: &Rc<Var<T>>, class: PStr) {
        let magic = Var::magic(var);
        *magic.class.borrow_mut() = Some(class);
        magic.is_destroyed.set(false);
    }

    /// This array has the parents of a class.
    pub fn set_child(var: &Rc<Var<T>>, class: PStr) {
        let _ = Var::magic(var).child.set(class);
    }

    /// The class whose parents are in this array.
    pub fn child(&self) -> Option<PStr> {
        self.magic.get()?.child.get().cloned()
    }

    /// The object to which the variable is tied.
    pub fn tied(&self) -> Option<Sv> {
        self.magic.get()?.tied.borrow().clone()
    }

    /// `tie`, or `untie` if there is no object.
    pub fn set_tied(var: &Rc<Var<T>>, object: Option<Sv>) {
        if object.is_some() || var.is_magical() {
            drop(Var::magic(var).tied.replace(object));
        }
    }

    /// A variable that can't be changed.
    pub fn constant(value: T) -> Rc<Var<T>> {
        let var = Rc::new(Var::new(value));
        Var::set_constant(&var, true);
        var
    }

    /// Protect a variable against changes, or allow them again.
    pub fn set_constant(var: &Rc<Var<T>>, on: bool) {
        if on || var.is_magical() {
            Var::magic(var).is_constant.set(on);
        }
    }

    pub fn is_constant(&self) -> bool {
        self.magic.get().is_some_and(|m| m.is_constant.get())
    }

    /// The variable for which an item of `@_` stands.
    pub(in crate::perl) fn alias(&self, i: usize) -> Option<Place> {
        self.magic.get()?.aliases.borrow().get(i).cloned().flatten()
    }

    /// The items of this array stand for these variables.
    pub(in crate::perl) fn set_aliases(var: &Rc<Var<T>>, places: Vec<Option<Place>>) {
        *Var::magic(var).aliases.borrow_mut() = places;
    }

    /// Is this an `@_` to which nothing refers?
    pub(in crate::perl) fn has_only_aliases(var: &Rc<Var<T>>) -> bool {
        let is_plain = |m: &Magic<T>| {
            m.class.borrow().is_none() && m.tied.borrow().is_none() && m.child.get().is_none() && !m.is_constant.get()
        };
        // (one weak reference is that of the magic itself)
        Rc::strong_count(var) == 1 && Rc::weak_count(var) == 1 && var.magic.get().is_some_and(|m| is_plain(m))
    }

    /// Items have been added to `@_`, or removed from it.
    pub(in crate::perl) fn change_aliases(&self, f: impl FnOnce(&mut Vec<Option<Place>>)) {
        if let Some(m) = self.magic.get() {
            let mut aliases = m.aliases.borrow_mut();
            if !aliases.is_empty() {
                f(&mut aliases);
            }
        }
    }

    /// The array gets new contents.
    pub(in crate::perl) fn forget_aliases(&self) {
        self.change_aliases(Vec::clear);
    }

    /// The object has been destroyed: from now on, it is a plain variable that can be freed.
    pub fn finish(&self) {
        if let Some(m) = self.magic.get() {
            m.is_destroyed.set(true);
        }
    }

    /// The last reference to a variable with magic is gone. If this is an object that has to be destroyed, its
    /// contents are kept for the method `DESTROY`.
    #[inline(never)]
    fn release(&mut self) {
        let Some(magic) = self.magic.take() else { return };
        let has_destructor =
            !magic.is_destroyed.get() && magic.class.borrow().as_ref().is_some_and(|c| destroy::has_destructor(c));
        if has_destructor {
            let var = Var { value: RefCell::new(self.value.take()), magic: OnceCell::from(magic) };
            destroy::add(T::reference(Rc::new(var)));
        }
    }
}

impl Var<Vec<Sv>> {
    /// Put items into an empty `@_`. Each comes with the variable for which it stands, if there is one.
    pub(in crate::perl) fn fill(var: &Rc<Var<Vec<Sv>>>, items: &mut Vec<(Sv, Option<Place>)>) {
        let mut aliases = Var::magic(var).aliases.borrow_mut();
        let mut values = var.borrow_mut();
        for (v, place) in items.drain(..) {
            values.push(v);
            aliases.push(place);
        }
    }
}

impl<T: Content> Drop for Var<T> {
    #[inline]
    fn drop(&mut self) {
        if self.is_magical() {
            self.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_belong_to_variables() {
        let a: Rc<Var<Vec<Sv>>> = Rc::new(Var::new(vec![Sv::Int(1)]));
        let addr = a.addr();
        assert!(!a.is_magical() && a.class().is_none());
        Var::set_class(&a, "Foo".into());
        assert_eq!(a.class(), Some("Foo".into()));
        assert_eq!(a.addr(), addr);
        assert_eq!(a.borrow().len(), 1);
        Var::set_tied(&a, Some(Sv::Int(2)));
        assert!(a.tied().is_some());
        Var::set_tied(&a, None);
        assert!(a.tied().is_none());
    }
}
