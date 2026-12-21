// SPDX-License-Identifier: GPL-3.0-or-later
//! `use overload`: operators for the objects of a class.
//!
//! Perl keeps the functions as methods with names like `(+`, so that they are inherited like others. The
//! existence of the method `((` shows that a class has any, and the value of `$()` in the package is that of
//! the option `fallback`. All of this is the same here. The interpreter calls the functions (see
//! `interp/overloaded.rs`).

use super::eval::PerlSub;
use super::symtab::{self, Glob};
use super::{objects, CodeRef, PStr, Sv};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Does any class have operators?
static USED: AtomicBool = AtomicBool::new(false);

/// All operators that can be overloaded.
const OPERATORS: &str = "+ - * / % ** << >> x . += -= *= /= %= **= <<= >>= x= .= < <= > >= == != <=> cmp lt le gt ge eq ne \
     & &= | |= ^ ^= &. &.= |. |.= ^. ^.= neg ! ~ ~. ++ -- atan2 cos sin exp abs log sqrt int bool \"\" 0+ qr <> -X ${} @{} \
     %{} &{} *{} ~~ nomethod fallback =";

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

// ---- the functions of the module -------------------------------------------------------------------

fn nil() -> CodeRef {
    thread_local!(static SUB: Rc<PerlSub> = PerlSub::constant(NIL.into(), Vec::new()));
    CodeRef::Perl(SUB.with(Rc::clone))
}

fn entry(package: &[u8], name: &[u8]) -> Rc<Glob> {
    symtab::glob(&[package, b"::(", name].concat())
}

/// What Perl says about the arguments of `use overload`.
#[derive(PartialEq, Debug)]
pub enum Remark {
    /// This isn't an operator.
    Unknown(PStr),
    /// The package has another function for this operator.
    Redefined(PStr),
}

impl Remark {
    /// The text of the warning, and the place that it names if it isn't that of the caller.
    pub fn text(&self) -> (String, Option<&'static str>) {
        match self {
            Remark::Unknown(name) => (format!("overload arg '{name}' is invalid"), None),
            Remark::Redefined(name) => (format!("Subroutine {name} redefined"), Some(" at overload.pm line 51.\n")),
        }
    }
}

/// `use overload LIST` in a package.
pub fn import(package: &[u8], list: &[Sv]) -> Vec<Remark> {
    entry(package, b"(").set_code(Some(nil()));
    let mut remarks = Vec::new();
    for pair in list.chunks(2) {
        let name = objects::text(&pair[0]);
        let value = pair.get(1).cloned().unwrap_or_default();
        if name == "fallback" {
            let g = entry(package, b")");
            g.set_code(Some(nil()));
            g.set(value);
            continue;
        }
        if !is_operator(&name) {
            remarks.push(Remark::Unknown(name.clone()));
        }
        let g = entry(package, &name);
        let code = match value {
            Sv::Code(c) => c,
            v => {
                g.set(v);
                nil()
            }
        };
        if g.own_code().is_some_and(|old| old != code) {
            remarks.push(Remark::Redefined(g.name.clone()));
        }
        g.set_code(Some(code));
    }
    remarks
}

/// `no overload LIST`
pub fn unimport(package: &[u8], list: &[Sv]) -> Vec<Remark> {
    entry(package, b"(").set_code(Some(nil()));
    let names: Vec<PStr> = list.iter().map(objects::text).collect();
    for name in &names {
        let g = entry(package, if name == "fallback" { b")" } else { name });
        g.set_code(None);
        g.set(Sv::Undef);
    }
    names.into_iter().filter(|n| !is_operator(n)).map(Remark::Unknown).collect()
}

fn is_operator(name: &[u8]) -> bool {
    OPERATORS.split_ascii_whitespace().any(|op| op.as_bytes() == name)
}

/// The class for an argument that is an object or the name of a class.
fn class_name(v: &Sv) -> Option<PStr> {
    if v.is_ref() { objects::class_of(v) } else { Some(v.to_pstr()) }
}

/// `overload::Method($object, $operator)`
pub fn method_of(v: &Sv, op: &Sv) -> Sv {
    let Some(class) = class_name(v) else { return Sv::Undef };
    method(&class, &op.to_text()).ok().flatten().map_or(Sv::Undef, Sv::Code)
}

/// `overload::Overloaded($object)`
pub fn is_overloaded(v: &Sv) -> Sv {
    let class = class_name(v).unwrap_or_default();
    match find(&class, b"()").or_else(|| find(&class, b"((")) {
        Some(g) => Sv::new_ref(Sv::Glob(g)),
        None => Sv::Undef,
    }
}

/// `overload::StrVal($object)`: the text for the object without the operators
pub fn plain_text(v: &Sv) -> Sv {
    objects::plain_text(v).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_inherited() {
        let code = CodeRef::Missing(Rc::new("X::add".into()));
        assert_eq!(import(b"OvBase", &["+".into(), Sv::Code(code.clone()), "??".into(), Sv::Int(1)]), [Remark::Unknown("??".into())]);
        symtab::glob(b"OvOwn::ISA").array().borrow_mut().push("OvBase".into());
        assert_eq!(method(b"OvOwn", "+"), Ok(Some(code)));
        assert_eq!(method(b"OvOwn", "-"), Ok(None));
        assert_eq!(fallback(b"OvOwn"), Fallback::Undefined);
        import(b"OvOwn", &["fallback".into(), Sv::Int(0), "-".into(), "minus".into()]);
        assert_eq!(fallback(b"OvOwn"), Fallback::Never);
        assert!(method(b"OvOwn", "-").is_err());
        let object = Sv::list(Vec::new());
        assert_eq!(class_of(&object), None);
        objects::bless(&object, "OvOwn".into());
        assert_eq!(class_of(&object), Some("OvOwn".into()));
    }
}
