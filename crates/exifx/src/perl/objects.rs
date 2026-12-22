// SPDX-License-Identifier: GPL-3.0-or-later
//! Objects of Perl classes, and values that depend on them.
//!
//! Scalars, arrays and hashes know the class into which they have been blessed. The classes of
//! other things, for which this hardly ever happens, are kept in a table here.

use super::symtab::{self, Glob};
use super::var::Var;
use super::{destroy, library, modules, overload, CodeRef, HashRef, Hv, PStr, Sv};
use crate::engine::files::path;
use crate::engine::registry;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::rc::Rc;

thread_local! {
    /// Classes of functions, patterns and other things that aren't variables.
    static OTHERS: RefCell<Vec<(Sv, PStr)>> = const { RefCell::new(Vec::new()) };
    static ENV: Cell<usize> = const { Cell::new(0) };
}

/// `bless $ref, $class`. False if the value isn't a reference.
pub fn bless(v: &Sv, class: PStr) -> bool {
    match v {
        Sv::Ref(r) => Var::set_class(r, class),
        Sv::Array(r) => Var::set_class(r, class),
        Sv::Hash(r) => Var::set_class(r, class),
        Sv::Code(CodeRef::Perl(s)) => s.set_class(class),
        v if v.is_ref() => OTHERS.with_borrow_mut(|o| {
            o.retain(|(old, _)| old.addr() != v.addr());
            o.push((v.clone(), class));
        }),
        _ => return false,
    }
    destroy::note_object(v);
    true
}

/// The class of an object, or `None` for anything else.
pub fn class_of(v: &Sv) -> Option<PStr> {
    match v {
        Sv::Undef | Sv::Int(_) | Sv::Uint(_) | Sv::Num(_) | Sv::Str(_) | Sv::Glob(_) => None,
        Sv::Ref(r) => r.class(),
        Sv::Array(r) => r.class(),
        Sv::Hash(r) => r.class(),
        Sv::Code(CodeRef::Perl(s)) => s.class(),
        v => {
            let own = OTHERS.with_borrow(|o| o.iter().find(|(o, _)| o.addr() == v.addr()).map(|(_, c)| c.clone()));
            own.or_else(|| match v {
                Sv::Et | Sv::EtObj(_) => Some("Image::ExifTool".into()),
                Sv::Regex(_) => Some("Regexp".into()),
                Sv::Raf(_) => Some("File::RandomAccess".into()),
                _ => None,
            })
        }
    }
}

/// `ref $v`
pub fn ref_type(v: &Sv) -> PStr {
    class_of(v).unwrap_or_else(|| v.ref_type().into())
}

/// The value as a string. Classes can define what this is for their objects.
pub fn text(v: &Sv) -> PStr {
    match v {
        Sv::Str(s) => s.clone(),
        v if overload::may_have(v) => super::eval::text_of_object(v),
        v => plain_text(v),
    }
}

/// The value as a string, which for objects includes their class.
pub fn plain_text(v: &Sv) -> PStr {
    match v {
        Sv::Str(s) => s.clone(),
        v if v.is_ref() => match class_of(v) {
            Some(class) if !matches!(v, Sv::Regex(_) | Sv::Et | Sv::EtObj(_) | Sv::Raf(_)) => {
                format!("{class}={}", v.to_text()).into()
            }
            _ => v.to_pstr(),
        },
        v => v.to_pstr(),
    }
}

/// The class of the object that is `Sv::Et` while a method of another object of ExifTool runs.
pub fn swap_current_class(class: Option<PStr>) -> Option<PStr> {
    OTHERS.with_borrow_mut(|o| {
        let old = o.iter().position(|(v, _)| matches!(v, Sv::Et)).map(|i| o.swap_remove(i).1);
        if let Some(class) = class {
            o.push((Sv::Et, class));
        }
        old
    })
}

/// Set `$AUTOLOAD` to the name of the subroutine for which `AUTOLOAD` is called. The variable belongs to the
/// package of this function, which may be a class from which the other one inherits.
pub fn set_autoload_name(auto: &CodeRef, package: &[u8], name: &[u8]) {
    let own = auto.name();
    let home = own.rfind("::").map_or("main", |i| &own[..i]);
    symtab::glob(format!("{home}::AUTOLOAD").as_bytes()).set([package, b"::", name].concat());
}

/// Assign to an item of a hash. This also decides how its key is stored from then on (see [`PStr::is_utf8`]).
pub fn insert(hash: &mut Hv, key: PStr, value: Sv) -> Option<Sv> {
    use indexmap::map::MutableKeys;
    let utf8 = key.is_utf8();
    let (i, old) = hash.insert_full(key, value);
    if old.is_some() {
        if let Some((key, _)) = hash.get_index_mut2(i).filter(|(key, _)| key.is_utf8() != utf8) {
            *key = if utf8 { key.upgraded() } else { key.downgraded().unwrap_or_default() };
        }
    }
    old
}

/// Is this `%ENV`? Changing a variable there may have an effect.
pub fn is_env(h: &HashRef) -> bool {
    let addr = Rc::as_ptr(h) as *const u8 as usize;
    if ENV.get() == 0 {
        ENV.set(symtab::glob(b"main::ENV").hash().addr());
    }
    ENV.get() == addr
}

/// The key for an element of a hash. The names in `%ENV` have no lower case on Windows.
pub fn hash_key<'k>(h: &HashRef, k: &'k PStr) -> Cow<'k, PStr> {
    if cfg!(windows) && k.iter().any(u8::is_ascii_lowercase) && is_env(h) {
        Cow::Owned(k.to_ascii_uppercase().into())
    } else {
        Cow::Borrowed(k)
    }
}

/// `$ENV{$name}`
pub fn env(name: &str) -> Sv {
    symtab::glob(b"main::ENV").hash().get(name)
}

/// Give a new process the variables of `%ENV`.
pub fn pass_env(command: &mut std::process::Command) {
    let Sv::Hash(h) = symtab::glob(b"main::ENV").hash() else { return };
    let vars = h.borrow();
    if cfg!(windows) {
        // (Perl changes the variables of its own process there: names keep their case, and some aren't in `%ENV`)
        let is_gone = |k: &OsString| {
            let k = k.to_ascii_uppercase();
            !k.as_encoded_bytes().starts_with(b"=") && !vars.contains_key(k.as_encoded_bytes())
        };
        std::env::vars_os().map(|v| v.0).filter(is_gone).for_each(|k| {
            command.env_remove(k);
        });
    } else {
        command.env_clear();
    }
    command.envs(vars.iter().map(|(k, v)| (path(k), path(&text(v)))));
}

/// A class and those from which it inherits, in the order in which methods are looked for.
pub fn linear_isa(class: &[u8]) -> Vec<PStr> {
    fn add(class: &[u8], all: &mut Vec<PStr>, depth: usize) {
        if depth > 100 || all.iter().any(|c| c == class) {
            return;
        }
        all.push(class.into());
        let name = [class, b"::ISA"].concat();
        // (the parents of ExifTool's modules are known when they are needed)
        let isa = if class.starts_with(b"Image::ExifTool") { Some(symtab::glob(&name)) } else { symtab::find(&name) };
        let Some(isa) = isa else { return };
        let parents: Vec<PStr> = isa.array().borrow().iter().map(Sv::to_pstr).collect();
        parents.iter().for_each(|p| add(p, all, depth + 1));
    }
    let mut all = Vec::with_capacity(4);
    add(class, &mut all, 0);
    all
}

/// Does a class inherit from itself? The result is the class that Perl names in its message. If the parents of
/// the class have just been changed, Perl looks at the classes that inherit from it first.
pub fn recursive_class(class: &[u8], is_new: bool) -> Option<PStr> {
    fn parents(class: &[u8]) -> Vec<PStr> {
        let isa = symtab::find(&[class, b"::ISA"].concat()).map(|g| g.array());
        isa.map(|a| a.borrow().iter().map(Sv::to_pstr).collect()).unwrap_or_default()
    }
    fn follow(class: &PStr, depth: usize, steps: &mut usize) -> Option<PStr> {
        *steps += 1;
        if depth > 100 || *steps > 10000 {
            return Some(class.clone());
        }
        parents(class).iter().find_map(|p| follow(p, depth + 1, steps))
    }
    let class = PStr::from(class);
    let found = follow(&class, 0, &mut 0)?;
    if !is_new {
        return Some(found);
    }
    let is_child = |c: &PStr| *c != class && parents(c).contains(&class);
    let child = symtab::classes().into_iter().find(is_child);
    child.and_then(|c| follow(&c, 0, &mut 0)).or(Some(found))
}

/// The subroutine for a method: `$object->name`. Looks in the class and in those from which it
/// inherits.
pub fn find_method(class: &[u8], name: &[u8]) -> Option<CodeRef> {
    // (most methods belong to the class itself)
    find_own_method(class, name).or_else(|| find_inherited_method(class, name))
}

/// Same, but only in the classes from which it inherits (`$object->SUPER::name`).
pub fn find_inherited_method(class: &[u8], name: &[u8]) -> Option<CodeRef> {
    let inherited = linear_isa(class).iter().skip(1).find_map(|c| find_own_method(c, name));
    // (all classes inherit from this one)
    inherited.or_else(|| linear_isa(b"UNIVERSAL").iter().find_map(|c| find_own_method(c, name)))
}

/// The subroutine for a method that is defined in a class itself.
fn find_own_method(class: &[u8], name: &[u8]) -> Option<CodeRef> {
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
    if modules::run_pending(&String::from_utf8_lossy(class)) {
        return find_own_method(class, name);
    }
    None
}

/// Does a class inherit from another one (`$class->isa($base)`)?
pub fn is_a(class: &[u8], base: &[u8]) -> bool {
    class == base || linear_isa(class).iter().any(|c| c == base)
}

/// The type of what a reference refers to, even if that is an object.
pub fn base_type(v: &Sv) -> &'static str {
    match v {
        Sv::Et | Sv::EtObj(_) | Sv::Raf(_) => "HASH",
        Sv::Regex(_) => "REGEXP",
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

/// `UNIVERSAL::DOES($v, $name)`
pub fn does(v: &Sv, name: &[u8]) -> Sv {
    match class_of(v) {
        Some(class) if class == name => Sv::Int(1),
        None if v.is_ref() => super::die("Can't call method \"DOES\" on unblessed reference".into()),
        None if v.to_pstr() == name && !name.is_empty() => Sv::Int(1),
        _ => isa(v, name),
    }
}

/// `UNIVERSAL::can($v, $name)`: the method of an object or a class.
pub fn can(v: &Sv, name: &[u8]) -> Sv {
    let is_handle = matches!(v, Sv::Glob(_) | Sv::Ref(_)) && handle_of(v).is_some_and(|g| g.io().is_some());
    let class = match class_of(v) {
        None if is_handle => "IO::File".into(),
        None if v.is_ref() => return Sv::Undef,
        None => v.to_pstr(),
        Some(class) => class,
    };
    if class.is_empty() || !v.is_ref() && !is_handle && !package_exists(&class.to_text()) {
        return Sv::Undef;
    }
    find_method(&class, name).map_or(Sv::Undef, Sv::Code)
}

/// Has anything been defined in a package?
pub fn package_exists(class: &str) -> bool {
    class == "Image::ExifTool" || symtab::has_package(class.as_bytes())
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
