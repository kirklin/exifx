// SPDX-License-Identifier: GPL-3.0-or-later
//! Objects of Perl classes, and values that depend on them.
//!
//! References don't know the class they belong to, because blessed references are rare: they
//! only occur in configuration files. Their classes are kept in a table here.

use super::symtab::{self, Glob};
use super::{library, CodeRef, HashRef, PStr, Sv};
use crate::engine::files::path;
use crate::engine::registry;
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// Keeps the entry of an object as long as the object exists.
enum Alive {
    Scalar(Weak<RefCell<Sv>>),
    Array(Weak<RefCell<Vec<Sv>>>),
    Hash(Weak<RefCell<super::Hv>>),
    /// Subroutines are never freed.
    Always,
}

impl Alive {
    fn exists(&self) -> bool {
        match self {
            Alive::Scalar(w) => w.strong_count() > 0,
            Alive::Array(w) => w.strong_count() > 0,
            Alive::Hash(w) => w.strong_count() > 0,
            Alive::Always => true,
        }
    }
}

thread_local! {
    /// Classes by the address of the object.
    static CLASSES: RefCell<FxHashMap<usize, (PStr, Alive)>> = RefCell::default();
    /// Is there any object? This avoids the lookup in the usual case.
    static ANY: Cell<bool> = const { Cell::new(false) };
    static ENV: Cell<usize> = const { Cell::new(0) };
}

/// `bless $ref, $class`. False if the value isn't a reference.
pub fn bless(v: &Sv, class: PStr) -> bool {
    let alive = match v {
        Sv::Ref(r) => Alive::Scalar(Rc::downgrade(r)),
        Sv::Array(r) => Alive::Array(Rc::downgrade(r)),
        Sv::Hash(r) => Alive::Hash(Rc::downgrade(r)),
        Sv::Code(_) => Alive::Always,
        v => return v.is_ref(),
    };
    ANY.set(true);
    CLASSES.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= 1000 && c.len().is_power_of_two() {
            c.retain(|_, (_, alive)| alive.exists());
        }
        c.insert(v.addr(), (class, alive));
    });
    true
}

/// The class of an object, or `None` for anything else.
pub fn class_of(v: &Sv) -> Option<PStr> {
    match v {
        Sv::Et | Sv::EtObj(_) => return Some("Image::ExifTool".into()),
        Sv::Regex(_) => return Some("Regexp".into()),
        Sv::Raf(_) => return Some("File::RandomAccess".into()),
        _ => {}
    }
    if !ANY.get() || !v.is_ref() {
        return None;
    }
    CLASSES.with(|c| c.borrow().get(&v.addr()).filter(|(_, alive)| alive.exists()).map(|(class, _)| class.clone()))
}

/// `ref $v`
pub fn ref_type(v: &Sv) -> PStr {
    class_of(v).unwrap_or_else(|| v.ref_type().into())
}

/// The value as a string, which for objects includes their class.
pub fn text(v: &Sv) -> PStr {
    match v {
        Sv::Str(s) => s.clone(),
        v if ANY.get() && v.is_ref() => match class_of(v) {
            Some(class) if !matches!(v, Sv::Regex(_) | Sv::Et | Sv::EtObj(_) | Sv::Raf(_)) => {
                format!("{class}={}", v.to_text()).into()
            }
            _ => v.to_pstr(),
        },
        v => v.to_pstr(),
    }
}

/// Is this `%ENV`? Changing a variable there may have an effect.
pub fn is_env(h: &HashRef) -> bool {
    let addr = Rc::as_ptr(h) as *const u8 as usize;
    if ENV.get() == 0 {
        ENV.set(symtab::glob(b"main::ENV").hash().addr());
    }
    ENV.get() == addr
}

/// `$ENV{$name}`
pub fn env(name: &str) -> Sv {
    symtab::glob(b"main::ENV").hash().get(name)
}

/// Give a new process the variables of `%ENV`.
pub fn pass_env(command: &mut std::process::Command) {
    if let Sv::Hash(h) = symtab::glob(b"main::ENV").hash() {
        let vars = h.borrow();
        command.env_clear().envs(vars.iter().map(|(k, v)| (path(k), path(&text(v)))));
    }
}

/// The subroutine for a method: `$object->name`. Looks in the class and in those from which it
/// inherits.
pub fn find_method(class: &[u8], name: &[u8]) -> Option<CodeRef> {
    let mut seen = Vec::new();
    find_in(class, name, &mut seen)
}

fn find_in(class: &[u8], name: &[u8], seen: &mut Vec<PStr>) -> Option<CodeRef> {
    if seen.iter().any(|s| s == class) || seen.len() > 100 {
        return None;
    }
    seen.push(class.into());
    let full = [class, b"::", name].concat();
    let own = symtab::find(&full).and_then(|g| g.own_code());
    if let Some(c) = own.filter(|c| !matches!(c, CodeRef::Missing(_))) {
        return Some(c);
    }
    if let Some(name) = std::str::from_utf8(&full).ok().filter(|n| crate::engine::table::is_sub_loaded(n)) {
        if let Some(code) = registry::find_sub(name).map(CodeRef::Native).or_else(|| library::find(name)) {
            return Some(code);
        }
    }
    let parents = symtab::find(&[class, b"::ISA"].concat())?.array();
    let parents: Vec<PStr> = parents.borrow().iter().map(Sv::to_pstr).collect();
    parents.iter().find_map(|p| find_in(p, name, seen))
}

/// Does a class inherit from another one (`$class->isa($base)`)?
pub fn is_a(class: &[u8], base: &[u8]) -> bool {
    fn check(class: &[u8], base: &[u8], depth: usize) -> bool {
        if class == base {
            return true;
        }
        let Some(g) = symtab::find(&[class, b"::ISA"].concat()).filter(|_| depth < 100) else { return false };
        let parents: Vec<PStr> = g.array().borrow().iter().map(Sv::to_pstr).collect();
        parents.iter().any(|p| check(p, base, depth + 1))
    }
    check(class, base, 0)
}

/// The type of what a reference refers to, even if that is an object.
fn base_type(v: &Sv) -> &'static str {
    match v {
        Sv::Et | Sv::EtObj(_) | Sv::Raf(_) => "HASH",
        v => v.ref_type(),
    }
}

/// `UNIVERSAL::isa($v, $name)`: is this an object of a class or a reference of this type, or the name
/// of a class that inherits from another one?
pub fn isa(v: &Sv, name: &[u8]) -> Sv {
    if !v.is_ref() && v.to_pstr().is_empty() {
        return Sv::Undef;
    }
    let is_type = v.is_ref() && base_type(v).as_bytes() == name;
    let class = if v.is_ref() { class_of(v) } else { Some(v.to_pstr()) };
    Sv::bool(is_type || class.is_some_and(|class| is_a(&class, name)))
}

/// `UNIVERSAL::can($v, $name)`: the method of an object or a class.
pub fn can(v: &Sv, name: &[u8]) -> Sv {
    let class = if v.is_ref() { class_of(v) } else { Some(v.to_pstr()).filter(|c| !c.is_empty()) };
    let Some(class) = class else { return Sv::Undef };
    let universal = || find_method(b"UNIVERSAL", name).filter(|_| package_exists(&class.to_text()));
    let found = find_method(&class, name).or_else(universal);
    found.map_or(Sv::Undef, Sv::Code)
}

/// Has anything been defined in a package?
pub fn package_exists(class: &str) -> bool {
    class == "Image::ExifTool" || !symtab::package_symbols(class).is_empty()
}

/// The entry of the symbol table for a value that denotes a file handle.
pub fn handle_of(v: &Sv) -> Option<Rc<Glob>> {
    match v {
        Sv::Glob(g) => Some(g.clone()),
        Sv::Ref(r) => match &*r.borrow() {
            Sv::Glob(g) => Some(g.clone()),
            _ => None,
        },
        Sv::Hash(h) => h.borrow().get(&b"fh"[..]).and_then(handle_of),
        Sv::Str(s) => {
            let name = s.strip_prefix(b"*").unwrap_or(s);
            if matches!(name, b"STDIN" | b"STDOUT" | b"STDERR") {
                return Some(symtab::glob(&[b"main::", name].concat()));
            }
            let full: PStr = if name.windows(2).any(|w| w == b"::") {
                name.into()
            } else {
                [b"main::", name].concat().into()
            };
            symtab::find(&full)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes() {
        let v = Sv::hash(super::super::Hv::new());
        assert_eq!(ref_type(&v), "HASH");
        assert!(bless(&v, "Foo".into()));
        assert_eq!(ref_type(&v), "Foo");
        assert!(text(&v).starts_with(b"Foo=HASH(0x"));
        assert!(!bless(&Sv::Int(1), "Foo".into()));
        assert_eq!(ref_type(&Sv::Et), "Image::ExifTool");
        symtab::glob(b"Bar::ISA").array().borrow_mut().push("Foo".into());
        assert!(is_a(b"Bar", b"Foo") && !is_a(b"Foo", b"Bar"));
    }
}
