// SPDX-License-Identifier: GPL-3.0-or-later
//! `use overload`: operators for the objects of a class.
//!
//! Perl keeps the functions as methods with names like `(+`, so that they are inherited like others. The
//! existence of the method `((` shows that a class has any, and the value of `$()` in the package is that of
//! the option `fallback`. The original code of overload.pm creates all of this. The interpreter calls the
//! functions (see `interp/overloaded.rs`).

use super::symtab::{self, Glob};
use super::{objects, CodeRef, PStr, Sv};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Does any class have operators?
static USED: AtomicBool = AtomicBool::new(false);

/// The name of the function that stands for "there is something with this name".
const NIL: &str = "overload::nil";

/// The option `fallback`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Fallback {
    /// It is false: never use another operator instead.
    Never,
    /// It isn't defined: use another one if possible.
    Undefined,
    /// It is true: if nothing else is possible, treat the object like any other value.
    Always,
}

/// Is there any class with operators? If not, there is nothing to look for.
#[inline]
pub fn is_used() -> bool {
    USED.load(Ordering::Relaxed)
}

/// May this value have operators?
#[inline]
pub fn may_have(v: &Sv) -> bool {
    v.is_ref() && is_used()
}

/// Something in the symbol table gets this name.
pub fn note_name(name: &[u8]) {
    if name.windows(3).any(|w| w == b"::(") {
        USED.store(true, Ordering::Relaxed);
    }
}

/// The entry of a method in a class or those from which it inherits.
fn find(class: &[u8], method: &[u8]) -> Option<Rc<Glob>> {
    objects::linear_isa(class).iter().find_map(|c| {
        let g = symtab::find(&[&c[..], b"::", method].concat())?;
        g.own_code().is_some().then_some(g)
    })
}

/// The class of an object if this has operators.
pub fn class_of(v: &Sv) -> Option<PStr> {
    if !may_have(v) {
        return None;
    }
    objects::class_of(v).filter(|c| find(c, b"((").or_else(|| find(c, b"()")).is_some())
}

/// The option `fallback` of a class.
pub fn fallback(class: &[u8]) -> Fallback {
    match find(class, b"()").map(|g| g.get()) {
        Some(v) if v.truthy() => Fallback::Always,
        Some(v) if v.is_defined() => Fallback::Never,
        _ => Fallback::Undefined,
    }
}

/// The function for an operator. The error is a method that doesn't exist.
pub fn method(class: &[u8], op: &str) -> Result<Option<CodeRef>, PStr> {
    let Some(g) = find(class, &[b"(", op.as_bytes()].concat()) else { return Ok(None) };
    let code = g.code();
    if code.name() != NIL {
        return Ok(Some(code));
    }
    // the name of a method has been given instead of a function
    let name = g.get();
    if name.is_undef() {
        return Ok(None);
    }
    let name = name.to_pstr();
    match objects::find_method(class, &name) {
        Some(code) => Ok(Some(code)),
        None => {
            Err(crate::pcat!["Can't resolve method \"", name, "\" overloading \"", op, "\" in package \"", class, "\""])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::eval::PerlSub;
    use super::*;

    #[test]
    fn functions_are_inherited() {
        let set = |name: &str, code: CodeRef| symtab::glob(name.as_bytes()).set_code(Some(code));
        let nil = CodeRef::Perl(PerlSub::constant(NIL.into(), Vec::new()));
        let code = CodeRef::Missing(Rc::new("X::add".into()));
        set("OvBase::((", nil.clone());
        set("OvBase::(+", code.clone());
        symtab::glob(b"OvOwn::ISA").array().borrow_mut().push("OvBase".into());
        assert_eq!(method(b"OvOwn", "+"), Ok(Some(code)));
        assert_eq!(method(b"OvOwn", "-"), Ok(None));
        assert_eq!(fallback(b"OvOwn"), Fallback::Undefined);
        set("OvOwn::()", nil.clone());
        symtab::glob(b"OvOwn::()").set(Sv::Int(0));
        set("OvOwn::(-", nil);
        symtab::glob(b"OvOwn::(-").set("minus");
        assert_eq!(fallback(b"OvOwn"), Fallback::Never);
        assert!(method(b"OvOwn", "-").is_err());
        let object = Sv::list(Vec::new());
        assert_eq!(class_of(&object), None);
        objects::bless(&object, "OvOwn".into());
        assert_eq!(class_of(&object), Some("OvOwn".into()));
    }
}
