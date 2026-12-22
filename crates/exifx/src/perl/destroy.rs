// SPDX-License-Identifier: GPL-3.0-or-later
//! Objects without references, for which the method `DESTROY` has to be called.
//!
//! A variable notices when the last reference to it is gone, but it can't run Perl code at this
//! moment. So the object waits here until the interpreter reaches the end of the statement.

use super::io::FileHandle;
use super::symtab;
use super::var::{Content, Var};
use super::{objects, CodeRef, PStr, Sv};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

/// Is anything stored in variables that has to be released at the end of their block? These are objects with a
/// destructor, and file handles. (Other values can stay until the variable is used again.)
static SCOPED: AtomicBool = AtomicBool::new(false);

/// Does any class have a destructor?
static DESTRUCTORS: AtomicBool = AtomicBool::new(false);

/// Has there been a file that had to be closed later?
static FILES: AtomicBool = AtomicBool::new(false);

/// An object that may still exist when the program ends.
enum Object {
    Scalar(Weak<Var<Sv>>),
    Array(Weak<Var<Vec<Sv>>>),
    Hash(Weak<Var<super::Hv>>),
    Code(Weak<super::eval::PerlSub>),
}

impl Object {
    fn get(&self) -> Option<Sv> {
        Some(match self {
            Object::Scalar(w) => Sv::Ref(w.upgrade()?),
            Object::Array(w) => Sv::Array(w.upgrade()?),
            Object::Hash(w) => Sv::Hash(w.upgrade()?),
            Object::Code(w) => Sv::Code(CodeRef::Perl(w.upgrade()?)),
        })
    }
}

thread_local! {
    /// Objects without references, and how many subroutines were running when the last reference went away.
    static WAITING: RefCell<Vec<(usize, Sv)>> = const { RefCell::new(Vec::new()) };
    /// The number of subroutines that are running.
    static LEVEL: Cell<usize> = const { Cell::new(0) };
    /// All objects in the order in which they were made.
    static OBJECTS: RefCell<Vec<Object>> = const { RefCell::new(Vec::new()) };
}

/// Do variables have to be cleared at the end of their block?
#[inline]
pub fn is_scoped() -> bool {
    SCOPED.load(Ordering::Relaxed)
}

/// From now on, variables have to be cleared at the end of their block.
pub fn set_scoped() {
    SCOPED.store(true, Ordering::Relaxed);
}

/// A subroutine gets this name. If it is a destructor, objects have to be destroyed from now on.
pub fn note_name(name: &[u8]) {
    let is_own = name.starts_with(b"Image::ExifTool");
    if name.ends_with(b"::DESTROY") || name.ends_with(b"::AUTOLOAD") && !is_own {
        DESTRUCTORS.store(true, Ordering::Relaxed);
        set_scoped();
    }
}

/// The method that is called for an object of this class before it is gone.
pub fn destructor(class: &[u8]) -> Option<CodeRef> {
    objects::find_method(class, b"DESTROY").or_else(|| {
        let auto = objects::find_method(class, b"AUTOLOAD").filter(|c| matches!(c, CodeRef::Perl(_)))?;
        objects::set_autoload_name(&auto, class, b"DESTROY");
        Some(auto)
    })
}

/// Does an object of this class have to be destroyed?
pub fn has_destructor(class: &[u8]) -> bool {
    // (when a thread ends, its symbol table may be gone before its variables)
    DESTRUCTORS.load(Ordering::Relaxed) && symtab::is_available() && destructor(class).is_some()
}

/// A subroutine starts. Returns the level for [`leave`].
#[inline]
pub fn enter() -> usize {
    LEVEL.replace(LEVEL.get() + 1)
}

/// The subroutine has ended.
#[inline]
pub fn leave(level: usize) {
    LEVEL.set(level);
}

/// The last reference to this object has gone.
pub fn add(object: Sv) {
    WAITING.with_borrow_mut(|w| w.push((LEVEL.get(), object)));
}

/// Nobody uses this file any more, but writing the rest needs Perl code.
pub fn add_file(file: Rc<FileHandle>) {
    // (at the end of a thread there is no interpreter)
    let _ = WAITING.try_with(|w| {
        let symbol = symtab::anonymous(PStr::EMPTY);
        symbol.set_io(Some(file));
        w.borrow_mut().push((LEVEL.get(), Sv::Glob(symbol)));
        FILES.store(true, Ordering::Relaxed);
    });
}

/// Is any object waiting to be destroyed? (Those of the callers live until their statement has ended.)
#[inline]
pub fn is_pending() -> bool {
    let is_possible = DESTRUCTORS.load(Ordering::Relaxed) || FILES.load(Ordering::Relaxed);
    is_possible && WAITING.with_borrow(|w| w.iter().any(|(level, _)| *level >= LEVEL.get()))
}

/// The next object to be destroyed, or the symbol of a file that has to be closed.
pub fn next() -> Option<Sv> {
    WAITING.with_borrow_mut(|w| {
        let i = w.iter().position(|(level, _)| *level >= LEVEL.get())?;
        Some(w.remove(i).1)
    })
}

/// The method `DESTROY` has been called. The object is freed, unless there is a new reference to it: then it
/// lives on, and will be destroyed again.
pub fn finish(object: Sv) {
    match &object {
        Sv::Ref(r) if Rc::strong_count(r) == 1 => r.finish(),
        Sv::Array(r) if Rc::strong_count(r) == 1 => r.finish(),
        Sv::Hash(r) if Rc::strong_count(r) == 1 => r.finish(),
        Sv::Code(CodeRef::Perl(s)) if Rc::strong_count(s) == 1 => s.finish(),
        _ => {}
    }
}

/// Remember an object, which is destroyed at the end of the program if it still exists then.
pub fn note_object(object: &Sv) {
    if !DESTRUCTORS.load(Ordering::Relaxed) {
        return;
    }
    let entry = match object {
        Sv::Ref(r) => Object::Scalar(Rc::downgrade(r)),
        Sv::Array(r) => Object::Array(Rc::downgrade(r)),
        Sv::Hash(r) => Object::Hash(Rc::downgrade(r)),
        Sv::Code(CodeRef::Perl(s)) => Object::Code(Rc::downgrade(s)),
        _ => return,
    };
    OBJECTS.with_borrow_mut(|all| {
        if all.len() >= 1000 && all.len().is_power_of_two() {
            all.retain(|o| o.get().is_some());
        }
        all.push(entry);
    });
}

/// The objects that still exist at the end of the program.
pub fn take_objects() -> Vec<Sv> {
    OBJECTS.take().iter().filter_map(Object::get).collect()
}

/// The class of an object that has to be destroyed at the end of the program.
pub fn remaining_class(object: &Sv) -> Option<PStr> {
    objects::class_of(object).filter(|c| has_destructor(c))
}

/// Mark an object as destroyed although there may be other references to it.
pub fn finish_always(object: &Sv) {
    fn done<T: Content>(var: &Rc<Var<T>>) {
        var.finish();
    }
    match object {
        Sv::Ref(r) => done(r),
        Sv::Array(r) => done(r),
        Sv::Hash(r) => done(r),
        Sv::Code(CodeRef::Perl(s)) => s.finish(),
        _ => {}
    }
}
