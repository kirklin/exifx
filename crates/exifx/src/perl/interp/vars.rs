// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to variables, elements and references.

use super::handles::update_autoflush;
use super::ops::is_plain;
use super::{Interp, Link, R};
use crate::engine::tag::TagId;
use crate::engine::{EtHandle, ExifTool};
use crate::perl::ast::*;
use crate::perl::eval::Redefinition;
use crate::perl::symtab::{self, Glob, Sigil};
use crate::perl::num::to_iv;
use crate::perl::{
    io, members, objects, overload, parser, system, time, ArrayRef, CodeRef, Hv, PStr, ScalarRef, Sv, Var,
};
use std::rc::Rc;

/// Most missing elements of an array that are remembered.
pub(super) const MAX_HOLES: usize = 100;

/// Where a value is stored.
#[derive(Clone)]
pub(in crate::perl) enum Place {
    Cell(ScalarRef),
    Index(ArrayRef, usize),
    /// Element of a hash, a table, or something else that looks like a hash in Perl.
    Key(Sv, PStr),
    /// `$#x`
    LastIndex(ArrayRef),
    /// `substr($x, $start, $len)`
    Substr(Box<Place>, i64, Option<i64>),
    /// `vec($x, $index, $bits)`
    Vec(Box<Place>, usize, usize),
    /// `pos($x)`
    Pos(Box<Place>),
    Glob(Rc<Glob>),
    /// `$!`
    Errno,
    /// `$|`, `$^W` or `$?`, which can't have any value, or `$.`, which belongs to a file
    Magic(Rc<Glob>),
    /// `$1`: the text that the last match has found
    Group(usize),
    /// `$&` and the like
    Match(Special),
    /// A value that isn't a variable.
    Temp(Sv),
    /// A constant. (It has a position for `m//g` like a variable.)
    Const(Sv),
}

/// Is this one of the special variables that change what is assigned to them?
pub(super) fn is_magic(g: &Glob) -> bool {
    matches!(&g.name[..], b"main::|" | b"main::^W" | b"main::?" | b"main::-" | b"main::=" | b"main::%" | b"main::/")
}

/// What is wrong with a reference in `$/`? It must be one to a positive number.
fn wrong_line_end(v: &Sv, number: Option<i64>) -> Option<String> {
    match (objects::base_type(v), number) {
        ("SCALAR" | "LVALUE", Some(0)) => Some(" reference to zero".into()),
        ("SCALAR" | "LVALUE", Some(n)) => (n < 0).then(|| " reference to a negative integer".into()),
        (kind, _) => Some(format!("{} {kind} reference", if kind == "ARRAY" { "n" } else { "" })),
    }
}

impl Place {
    /// Does this belong to a variable that is tied?
    pub(super) fn is_tied(&self) -> bool {
        match self {
            Place::Cell(c) => c.is_magical() && c.tied().is_some(),
            Place::Index(a, _) => a.is_magical() && a.tied().is_some(),
            Place::Key(Sv::Hash(h), _) => h.is_magical() && h.tied().is_some(),
            _ => false,
        }
    }

    /// A variable that stands for a part of another one: assignments to it change this part.
    pub(super) fn lvalue_cell(&self) -> Option<ScalarRef> {
        if !matches!(self, Place::Substr(..) | Place::Vec(..) | Place::Pos(_) | Place::LastIndex(_)) {
            return None;
        }
        let c = ScalarRef::default();
        Var::set_aliases(&c, vec![Some(self.clone())]);
        Some(c)
    }

    /// The variable for something that can't be changed, if it is this.
    pub(super) fn constant_cell(&self, v: &Sv) -> Option<ScalarRef> {
        match self {
            Place::Const(_) => Some(Var::constant(v.clone())),
            Place::Group(_) | Place::Match(_) => {
                let c = Var::constant(v.clone());
                Var::set_aliases(&c, vec![Some(self.clone())]);
                Some(c)
            }
            _ => None,
        }
    }

    /// Is this the same variable or element?
    pub(super) fn is_same(&self, other: &Place) -> bool {
        match (self, other) {
            (Place::Cell(a), Place::Cell(b)) => Rc::ptr_eq(a, b),
            (Place::Index(a, i), Place::Index(b, j)) => Rc::ptr_eq(a, b) && i == j,
            (Place::Key(a, k), Place::Key(b, l)) => a.addr() == b.addr() && k == l,
            _ => false,
        }
    }
}

/// Full name of a variable that is given by a string in code of this package.
pub(super) fn full_name(package: &str, name: &PStr) -> PStr {
    let name = name.strip_prefix(b"*").unwrap_or(name);
    parser::qualified(name).unwrap_or_else(|| [package.as_bytes(), b"::", name].concat().into())
}

impl Interp<'_> {
    // ---- lexical variables -----------------------------------------------------------

    /// Contents of a slot of the pad.
    pub(super) fn pad(&self, s: Slot) -> &Sv {
        const NONE: &Sv = &Sv::Undef;
        self.frame.pad.get(s as usize).unwrap_or(NONE)
    }

    pub(super) fn set_pad(&mut self, s: Slot, v: Sv) {
        let s = s as usize;
        if s >= self.frame.pad.len() {
            self.frame.pad.resize(s + 1, Sv::Undef);
        }
        self.frame.pad[s] = v;
    }

    /// The variable in a slot if its value can be used directly.
    #[inline]
    pub(super) fn plain_cell(&self, s: Slot) -> Option<&ScalarRef> {
        match self.pad(s) {
            Sv::Ref(c) if !c.is_magical() => Some(c),
            _ => None,
        }
    }

    /// The lexical scalar variable in a slot.
    pub(super) fn cell(&mut self, s: Slot) -> ScalarRef {
        if let Sv::Ref(c) = self.pad(s) {
            return c.clone();
        }
        let c = ScalarRef::default();
        self.set_pad(s, Sv::Ref(c.clone()));
        c
    }

    fn lexical_array(&mut self, s: Slot) -> ArrayRef {
        if let Sv::Array(a) = self.pad(s) {
            return a.clone();
        }
        let a = ArrayRef::default();
        self.set_pad(s, Sv::Array(a.clone()));
        a
    }

    fn lexical_hash(&mut self, s: Slot) -> Sv {
        if self.pad(s).is_undef() {
            self.set_pad(s, Sv::hash(Hv::new()));
        }
        self.pad(s).clone()
    }

    /// `my`: start with a new variable, unless this is the first use of one that is known to
    /// subroutines already.
    pub(super) fn new_variable(&mut self, s: Slot, sigil: Sigil) {
        if let Some(i) = self.frame.early.iter().position(|e| *e == s) {
            self.frame.early.swap_remove(i);
            return;
        }
        // (the old variable can be used again if nothing refers to it)
        match self.pad(s) {
            Sv::Ref(c) if Rc::strong_count(c) == 1 => *c.borrow_mut() = Sv::Undef,
            Sv::Array(a) if Rc::strong_count(a) == 1 => {
                a.borrow_mut().clear();
                if !self.holes.is_empty() {
                    let a = a.clone();
                    self.forget_holes(&a);
                }
            }
            Sv::Hash(h) if Rc::strong_count(h) == 1 => h.borrow_mut().clear(),
            _ => self.set_pad(s, parser::new_variable(sigil)),
        }
    }

    // ---- arrays and hashes -------------------------------------------------------------

    /// The array that an expression denotes. If it doesn't exist it is created if `create` is
    /// set, and `None` is returned otherwise.
    pub(super) fn array(&mut self, a: &Array, create: bool) -> R<Option<ArrayRef>> {
        Ok(Some(match a {
            Array::Lex(s) => self.lexical_array(*s),
            Array::My(s) => {
                self.new_variable(*s, Sigil::Array);
                self.lexical_array(*s)
            }
            Array::Pkg(g) => g.array(),
            Array::Args => self.frame.args.get_or_insert_default().clone(),
            Array::Deref(e, strict) => {
                let v = self.container(e, create, Sigil::Array)?;
                return self.as_array(v, *strict, create);
            }
            Array::Starts | Array::Ends => {
                let spans = self.matched.as_ref().map_or(&[][..], |m| &m.spans);
                let end = matches!(a, Array::Ends);
                let text = self.matched.as_ref().map(|m| &m.text).filter(|t| t.is_utf8());
                let position = |i: usize| text.map_or(i, |t| t.char_position(i));
                let item = |s: &Option<(usize, usize)>| Sv::from(s.map(|s| position(if end { s.1 } else { s.0 })));
                let mut l: Vec<Sv> = spans.iter().map(item).collect();
                if !end {
                    while l.last().is_some_and(Sv::is_undef) {
                        l.pop();
                    }
                }
                Rc::new(Var::new(l))
            }
        }))
    }

    /// The array for a value that is used as a reference to one.
    pub(super) fn as_array(&mut self, v: Sv, strict: bool, create: bool) -> R<Option<ArrayRef>> {
        Ok(Some(match self.referenced("@{}", v)? {
            Sv::Array(a) => a,
            Sv::Glob(g) => g.array(),
            Sv::Undef if !create && !strict => return Ok(None),
            Sv::Undef => return Err(self.die("Can't use an undefined value as an ARRAY reference")),
            v if v.is_ref() => return Err(self.die("Not an ARRAY reference")),
            v if strict => return Err(self.strict_refs(&v, "an ARRAY")),
            v => symtab::glob(&self.full_name(&v.to_pstr())).array(),
        }))
    }

    /// The hash (or table, or object) that an expression denotes.
    pub(super) fn hash(&mut self, h: &Hash, create: bool) -> R<Option<Sv>> {
        Ok(Some(match h {
            Hash::Lex(s) => self.lexical_hash(*s),
            Hash::My(s) => {
                self.new_variable(*s, Sigil::Hash);
                self.lexical_hash(*s)
            }
            Hash::Pkg(g) => g.hash(),
            Hash::Deref(e, strict) => {
                let v = self.container(e, create, Sigil::Hash)?;
                return self.as_hash(v, *strict, create);
            }
            Hash::Groups => {
                let mut h = Hv::new();
                if let Some(m) = &self.matched {
                    for (name, groups) in m.regex.iter().flat_map(|r| r.names()) {
                        // (only groups that took part in the match)
                        let span = groups.iter().find_map(|&i| m.spans.get(usize::from(i)).copied().flatten());
                        if let Some((a, b)) = span {
                            h.insert(name.clone(), Sv::Str(m.text.slice(a..b)));
                        }
                    }
                }
                Sv::hash(h)
            }
            Hash::AllGroups => {
                let mut h = Hv::new();
                if let Some(m) = &self.matched {
                    let span = |g: &u16| m.spans.get(usize::from(*g)).copied().flatten();
                    let text = |g: &u16| span(g).map(|(a, b)| m.text.slice(a..b));
                    for (name, groups) in m.regex.iter().flat_map(|r| r.names()) {
                        h.insert(name.clone(), Sv::list(groups.iter().map(|g| text(g).into()).collect()));
                    }
                }
                Sv::hash(h)
            }
            Hash::Errors => {
                let now = io::errno_number();
                let value = |n: i32| Sv::Int(if i64::from(n) == now { now } else { 0 });
                Sv::hash(system::error_numbers().into_iter().flatten().map(|&(name, n)| (name.into(), value(n))).collect())
            }
        }))
    }

    /// The hash for a value that is used as a reference to one.
    pub(super) fn as_hash(&mut self, v: Sv, strict: bool, create: bool) -> R<Option<Sv>> {
        Ok(Some(match self.referenced("%{}", v)? {
            v @ (Sv::Hash(_) | Sv::Tag(_) | Sv::Table(_)) => v,
            v @ (Sv::Et | Sv::EtObj(_) | Sv::EtPart(_) | Sv::EtObjPart(_) | Sv::Raf(_)) => v,
            Sv::Glob(g) => g.hash(),
            Sv::Undef if !create && !strict => return Ok(None),
            Sv::Undef => return Err(self.die("Can't use an undefined value as a HASH reference")),
            v if v.is_ref() => return Err(self.die("Not a HASH reference")),
            v if strict => return Err(self.strict_refs(&v, "a HASH")),
            v => symtab::glob(&self.full_name(&v.to_pstr())).hash(),
        }))
    }

    /// The value of an expression that is used as a reference. An undefined variable gets a
    /// reference to a new array or hash if `create` is set (but not if an expression is only
    /// evaluated to find the reason for a warning).
    fn container(&mut self, e: &Expr, create: bool, sigil: Sigil) -> R<Sv> {
        if !create || self.silent {
            return self.scalar(e);
        }
        let place = match e {
            Expr::Lex(s) => {
                if let Sv::Ref(c) = self.pad(*s) {
                    let v = c.borrow();
                    if v.is_defined() && !c.is_magical() {
                        return Ok(v.clone());
                    }
                }
                Place::Cell(self.cell(*s))
            }
            Expr::Key(_) | Expr::Index(_) | Expr::Pkg(_) | Expr::Topic | Expr::My(_) | Expr::Deref(..) => {
                self.place(e)?
            }
            _ => return self.scalar(e),
        };
        let v = self.load(&place)?;
        if v.is_defined() {
            return Ok(v);
        }
        let new = parser::new_variable(sigil);
        self.store(&place, new.clone())?;
        // (the object of a tied variable may give something else)
        if place.is_tied() { self.load(&place) } else { Ok(new) }
    }

    /// The scalar variable to which the value of an expression refers.
    pub(super) fn deref_scalar(&mut self, e: &Expr, strict: bool, create: bool) -> R<ScalarRef> {
        let v = self.container(e, create, Sigil::Scalar)?;
        Ok(match self.referenced("${}", v)? {
            Sv::Ref(c) => c,
            Sv::Glob(g) => g.scalar(),
            Sv::Undef => return Err(self.die("Can't use an undefined value as a SCALAR reference")),
            v if v.is_ref() => return Err(self.die("Not a SCALAR reference")),
            v if strict => return Err(self.strict_refs(&v, "a SCALAR")),
            v => symtab::glob(&self.full_name(&v.to_pstr())).scalar(),
        })
    }

    /// The code reference for a value that is called.
    pub(super) fn code_of(&mut self, v: &Sv, strict: bool) -> R<CodeRef> {
        let code = if v.is_code() { v.clone() } else { self.referenced("&{}", v.clone())? };
        Ok(match &code {
            Sv::Code(c) => c.clone(),
            Sv::Glob(g) => g.code(),
            Sv::Undef => return Err(self.die("Can't use an undefined value as a subroutine reference")),
            v if v.is_ref() => return Err(self.die("Not a CODE reference")),
            v => {
                let name = v.to_pstr();
                if strict {
                    return Err(self.strict_refs(v, "a subroutine"));
                }
                symtab::glob(&self.full_name(&name)).code()
            }
        })
    }

    pub(super) fn strict_refs(&mut self, v: &Sv, what: &str) -> Box<super::Ctl> {
        self.die(crate::perl::not_a_reference(v, what))
    }

    /// Full name of a variable that is given by a string.
    pub(super) fn full_name(&self, name: &PStr) -> PStr {
        full_name(&self.package(), name)
    }

    /// The package of the current statement.
    pub(super) fn package(&self) -> Rc<str> {
        self.line.package.name()
    }

    // ---- elements ----------------------------------------------------------------------

    /// `$x[i]`
    pub(super) fn index(&mut self, a: &Array, i: &Expr) -> R<Sv> {
        let Some(a) = self.array(a, true)? else { return Ok(Sv::Undef) };
        let n = self.index_value(i)?;
        let v = self.array_get(&a, n)?;
        if v.is_undef() && !is_plain(i) {
            self.undefined = Some((std::ptr::from_ref(i) as usize, Sv::Int(n)));
        }
        Ok(v)
    }

    /// The value of an array index.
    pub(super) fn index_value(&mut self, e: &Expr) -> R<i64> {
        match self.scalar(e)? {
            Sv::Int(i) => Ok(i),
            v => {
                let simple = v.is_defined() && matches!(e, Expr::Lex(_) | Expr::Pkg(_) | Expr::Topic);
                self.check_number(&v, e, if simple { "array or hash lookup" } else { "array element" })?;
                self.index_of(&v)
            }
        }
    }

    /// `$x{k}`
    pub(super) fn key(&mut self, h: &Hash, k: &Expr) -> R<Sv> {
        let is_errors = matches!(h, Hash::Errors);
        let Some(h) = self.hash(h, true)? else { return Ok(Sv::Undef) };
        if is_errors {
            let name = self.key_value(k)?;
            return if self.hash_exists(&h, &name)? { self.hash_get(&h, &name) } else { Ok(Sv::str("")) };
        }
        if let Expr::Const(Sv::Str(k)) = k {
            return self.hash_get(&h, k);
        }
        let name = self.key_value(k)?;
        let v = self.hash_get(&h, &name)?;
        if v.is_undef() && !is_plain(k) {
            self.undefined = Some((std::ptr::from_ref(k) as usize, Sv::Str(name)));
        }
        Ok(v)
    }

    /// The value of a hash key.
    pub(super) fn key_value(&mut self, e: &Expr) -> R<PStr> {
        match self.scalar(e)? {
            Sv::Str(s) => Ok(s),
            v => {
                if v.is_undef() {
                    self.uninitialized(e, "hash element", true)?;
                }
                self.key_text(v)
            }
        }
    }

    /// The text of a value that is used as the key of a hash.
    pub(super) fn key_text(&mut self, v: Sv) -> R<PStr> {
        if let Sv::Str(s) = v {
            return Ok(s);
        }
        let text = self.text(&v)?;
        if v.is_ref() {
            self.key_reference = Some((text.clone(), v));
        }
        Ok(text)
    }

    /// Keys and values for a new hash, whose keys don't need any operators of objects.
    pub(super) fn text_keys(&mut self, mut list: Vec<Sv>) -> R<Vec<Sv>> {
        for k in list.iter_mut().step_by(2).filter(|k| overload::may_have(k)) {
            *k = Sv::Str(self.text(k)?);
        }
        Ok(list)
    }

    /// The object to which a hash is tied.
    #[inline]
    fn tied_hash(h: &Sv) -> Option<Sv> {
        match h {
            Sv::Hash(h) if h.is_magical() => h.tied(),
            _ => None,
        }
    }

    /// Do something with another ExifTool object (or the current one, if this is a reference to it).
    fn with_object<T>(&mut self, o: &EtHandle, f: impl FnOnce(&mut ExifTool) -> T) -> T {
        match o.0.try_borrow_mut() {
            Ok(mut et) => f(&mut et),
            Err(_) => f(self.et),
        }
    }

    /// `$$h{key}` for everything that looks like a hash.
    pub(super) fn hash_get(&mut self, h: &Sv, k: &PStr) -> R<Sv> {
        if let Some(object) = Self::tied_hash(h) {
            return self.tied_entry(&object, "FETCH", k, None);
        }
        Ok(match h {
            Sv::Hash(h) => h.borrow().get(&*objects::hash_key(h, k)).cloned().unwrap_or_default(),
            Sv::Et => members::get(self.et, k),
            Sv::EtPart(p) => members::part_get(self.et, p, k),
            Sv::EtObj(o) => part_of(o, self.with_object(o, |et| members::get(et, k))),
            Sv::EtObjPart(p) => part_of(&p.0, self.with_object(&p.0, |et| members::part_get(et, &p.1, k))),
            Sv::Raf(r) => r.member(k),
            Sv::Tag(t) => t.get(&k.to_text()),
            Sv::Table(t) => table_get(*t, k),
            _ => Sv::Undef,
        })
    }

    pub(super) fn hash_set(&mut self, h: &Sv, k: PStr, v: Sv) -> R<()> {
        if let Some(object) = Self::tied_hash(h) {
            return self.tied_entry(&object, "STORE", &k, Some(v)).map(drop);
        }
        match h {
            Sv::Hash(h) => {
                let k = objects::hash_key(h, &k).into_owned();
                if k == "TZ" && objects::is_env(h) {
                    time::set_tz(&v.to_text());
                }
                // (the old value is dropped after the element has the new one)
                let old = objects::insert(&mut h.borrow_mut(), k, v);
                drop(old);
            }
            Sv::Et => members::set(self.et, k, v),
            Sv::EtPart(p) => members::part_set(self.et, p, k, v),
            Sv::EtObj(o) => self.with_object(o, |et| members::set(et, k, v)),
            Sv::EtObjPart(p) => self.with_object(&p.0, |et| members::part_set(et, &p.1, k, v)),
            Sv::Raf(r) => r.set_member(&k, v),
            Sv::Tag(t) => t.set(&k.to_text(), v),
            Sv::Table(t) => table_set(*t, k, v),
            _ => {}
        }
        Ok(())
    }

    pub(super) fn hash_delete(&mut self, h: &Sv, k: &PStr) -> R<Sv> {
        if let Some(object) = Self::tied_hash(h) {
            return self.tied_entry(&object, "DELETE", k, None);
        }
        Ok(match h {
            Sv::Hash(h) => {
                let k = objects::hash_key(h, k);
                if *k == "TZ" && objects::is_env(h) {
                    time::forget_tz();
                }
                h.borrow_mut().shift_remove(&*k).unwrap_or_default()
            }
            Sv::Et => members::delete(self.et, k),
            Sv::EtPart(p) => members::part_delete(self.et, p, k),
            Sv::EtObj(o) => self.with_object(o, |et| members::delete(et, k)),
            Sv::EtObjPart(p) => self.with_object(&p.0, |et| members::part_delete(et, &p.1, k)),
            Sv::Raf(r) => {
                let old = r.member(k);
                r.set_member(k, Sv::Undef);
                old
            }
            Sv::Tag(t) => {
                let old = t.get(&k.to_text());
                t.set(&k.to_text(), Sv::Undef);
                old
            }
            Sv::Table(t) => {
                let old = table_get(*t, k);
                if crate::engine::table::is_special(k) {
                    t.set(&k.to_text(), Sv::Undef);
                } else {
                    t.remove(TagId::new(k.clone()));
                }
                old
            }
            _ => Sv::Undef,
        })
    }

    pub(super) fn hash_exists(&mut self, h: &Sv, k: &PStr) -> R<bool> {
        if let Some(object) = Self::tied_hash(h) {
            let v = self.tied_entry(&object, "EXISTS", k, None)?;
            return self.truth(&v);
        }
        Ok(match h {
            Sv::Hash(h) => h.borrow().contains_key(&*objects::hash_key(h, k)),
            Sv::Et => members::exists(self.et, k),
            Sv::EtPart(p) => members::part_exists(self.et, p, k),
            Sv::EtObj(o) => self.with_object(o, |et| members::exists(et, k)),
            Sv::EtObjPart(p) => self.with_object(&p.0, |et| members::part_exists(et, &p.1, k)),
            _ => self.hash_get(h, k)?.is_defined(),
        })
    }

    /// `keys %$h`
    pub(super) fn hash_keys(&mut self, h: &Sv) -> R<Vec<PStr>> {
        if let Some(object) = Self::tied_hash(h) {
            let keys = self.tied_keys(&object)?;
            return keys.into_iter().map(|k| self.text(&k)).collect();
        }
        Ok(match h {
            Sv::Hash(h) => h.borrow().keys().cloned().collect(),
            Sv::Et => members::keys(self.et),
            Sv::EtPart(p) => members::part_keys(self.et, p),
            Sv::EtObj(o) => self.with_object(o, |et| members::keys(et)),
            Sv::EtObjPart(p) => self.with_object(&p.0, |et| members::part_keys(et, &p.1)),
            Sv::Raf(r) => r.member_names(),
            Sv::Tag(t) => t.keys(),
            Sv::Table(t) => {
                let special = t.keys().iter().map(TagId::to_pstr).collect::<Vec<_>>();
                let mut keys = t.attributes();
                keys.extend(special);
                keys
            }
            _ => Vec::new(),
        })
    }

    pub(super) fn hash_len(&mut self, h: &Sv) -> R<usize> {
        match h {
            Sv::Hash(h) if h.tied().is_none() => Ok(h.borrow().len()),
            h => self.hash_keys(h).map(|k| k.len()),
        }
    }

    // ---- places ------------------------------------------------------------------------

    /// The place of an item of an array, which is made longer when the item is stored.
    pub(super) fn item_place(&mut self, a: &ArrayRef, index: i64) -> R<Place> {
        let i = if index < 0 { index + self.array_len(a)? as i64 } else { index };
        if i < 0 {
            let msg = format!("Modification of non-creatable array value attempted, subscript {index}");
            return Err(self.die(msg));
        }
        Ok(self.item_of(a, i as usize))
    }

    /// The place denoted by an expression to which something can be assigned.
    pub(super) fn place(&mut self, e: &Expr) -> R<Place> {
        Ok(match e {
            Expr::Lex(s) => Place::Cell(self.cell(*s)),
            Expr::My(s) => {
                self.new_variable(*s, Sigil::Scalar);
                Place::Cell(self.cell(*s))
            }
            Expr::Once(done, b) => {
                self.initialize(*done, &b.1)?;
                self.place(&b.0)?
            }
            Expr::Call(c) if self.may_be_lvalue(c) => self.call_place(c)?,
            // (this only makes a hash larger)
            Expr::Func(Func::Keys, _) => {
                let v = self.scalar(e)?;
                Place::Cell(Rc::new(Var::new(v)))
            }
            Expr::Topic => Place::Cell(symtab::topic().scalar()),
            Expr::Pkg(g) if is_magic(g) => Place::Magic(g.clone()),
            Expr::Pkg(g) => Place::Cell(g.scalar()),
            Expr::Special(Special::Errno) => Place::Errno,
            Expr::Special(Special::LineNumber) => Place::Magic(symtab::glob(b"main::.")),
            Expr::Deref(e, strict) => Place::Cell(self.deref_scalar(e, *strict, true)?),
            Expr::Index(b) => {
                let Some(a) = self.array(&b.0, true)? else { return Ok(Place::Temp(Sv::Undef)) };
                let i = self.index_value(&b.1)?;
                self.item_place(&a, i)?
            }
            Expr::Key(b) => {
                let Some(h) = self.hash(&b.0, true)? else { return Ok(Place::Temp(Sv::Undef)) };
                let k = self.key_value(&b.1)?;
                Place::Key(h, k)
            }
            Expr::LastIndex(a) => match self.array(a, true)? {
                Some(a) => Place::LastIndex(a),
                None => Place::Temp(Sv::Undef),
            },
            Expr::Local(e) => {
                self.localize(e)?;
                self.place(e)?
            }
            Expr::Cond(b) => {
                if self.is_true(&b.0)? { self.place(&b.1)? } else { self.place(&b.2)? }
            }
            Expr::List(l) if l.len() == 1 => self.place(&l[0])?,
            // these can be changed after the assignment
            Expr::Assign(b) => {
                let v = self.scalar(&b.1)?;
                let p = self.place(&b.0)?;
                self.store(&p, v)?;
                p
            }
            Expr::Update(_, b) | Expr::UpdateLogic(_, b) => {
                self.scalar(e)?;
                self.place(&b.0)?
            }
            Expr::IncDec(IncDec::PreInc | IncDec::PreDec, x) => {
                self.void(e)?;
                self.place(x)?
            }
            Expr::Glob(g) => Place::Glob(g.clone()),
            Expr::GlobDeref(..) => match self.scalar(e)? {
                Sv::Glob(g) => Place::Glob(g),
                v => Place::Temp(v),
            },
            Expr::Func(Func::Substr, args) => {
                let p = self.place(&args[0])?;
                let start = to_iv(&self.scalar(&args[1])?);
                let len = match args.get(2) {
                    Some(e) => self.scalar(e)?.defined().map(|v| to_iv(&v)),
                    None => None,
                };
                Place::Substr(Box::new(p), start, len)
            }
            Expr::Func(Func::Vec, args) => {
                let p = self.place(&args[0])?;
                let index = self.scalar(&args[1])?.to_int();
                let bits = self.scalar(&args[2])?.to_int();
                Place::Vec(Box::new(p), index.max(0) as usize, bits.max(1) as usize)
            }
            Expr::Func(Func::Pos, args) => Place::Pos(Box::new(self.place(&args[0])?)),
            // (an argument is the variable of the caller)
            Expr::Func(Func::Shift, args) => match self.array_of_shift(args)? {
                Some(a) => self.shift_place(&a)?,
                None => Place::Temp(Sv::Undef),
            },
            Expr::Const(v) => Place::Const(v.clone()),
            Expr::Logic(op, l) => return self.deciding_operand(*op, l),
            // (a slice in scalar context is its last element)
            Expr::Slice(_) | Expr::KeySlice(_) => {
                let mut items = Vec::new();
                self.aliases(e, &mut items)?;
                items.pop().map_or(Place::Temp(Sv::Undef), |(v, place)| place.unwrap_or(Place::Temp(v)))
            }
            _ => Place::Temp(self.scalar(e)?),
        })
    }

    /// Can something be assigned to the result of a subroutine?
    fn may_be_lvalue(&self, c: &Call) -> bool {
        match &c.code {
            Callee::Named(g) => matches!(g.code(), CodeRef::Perl(s) if s.is_lvalue()),
            Callee::Expr(e, _) => match e {
                Expr::Lex(s) => matches!(self.pad(*s), Sv::Ref(v)
                    if matches!(&*v.borrow(), Sv::Code(CodeRef::Perl(s)) if s.is_lvalue())),
                _ => false,
            },
        }
    }

    /// `\$x = \$y`: make a variable another name for what a reference refers to.
    pub(super) fn assign_alias(&mut self, target: &Expr, v: &Sv) -> R<()> {
        let v = match v {
            Sv::Hash(_) | Sv::Array(_) | Sv::Ref(_) | Sv::Code(_) => v.clone(),
            v if v.is_ref() => v.clone(),
            _ => return Err(self.die("Assigned value is not a reference")),
        };
        let what = match target {
            Expr::Array(_) => "an ARRAY",
            Expr::Hash(_) => "a HASH",
            Expr::Call(_) | Expr::CodeRef(_) => "a CODE",
            _ => "a SCALAR",
        };
        match (target, &v) {
            (Expr::Local(x), _) => {
                self.localize(x)?;
                return self.assign_alias(x, &v);
            }
            (Expr::List(l), _) if l.len() == 1 => return self.assign_alias(&l[0], &v),
            (Expr::Lex(s) | Expr::My(s), Sv::Ref(_)) => self.set_pad(*s, v),
            (Expr::Array(Array::Lex(s) | Array::My(s)), Sv::Array(_)) => self.set_pad(*s, v),
            (Expr::Hash(Hash::Lex(s) | Hash::My(s)), Sv::Hash(_)) => self.set_pad(*s, v),
            (Expr::Pkg(g), Sv::Ref(c)) => drop(g.swap_scalar(Some(c.clone()))),
            (Expr::Topic, Sv::Ref(c)) => drop(symtab::topic().swap_scalar(Some(c.clone()))),
            (Expr::Array(Array::Pkg(g)), Sv::Array(a)) => drop(g.swap_array(Some(a.clone()))),
            (Expr::Hash(Hash::Pkg(g)), Sv::Hash(_)) => drop(g.swap_hash(Some(v))),
            (Expr::CodeRef(g), Sv::Code(c)) => g.set_code(Some(c.clone())),
            (Expr::Index(_) | Expr::Key(_), Sv::Ref(c)) => {
                let place = self.place(target)?;
                let value = self.cell_value(c)?;
                self.store(&place, value.clone())?;
                self.links.push(Link { cell: c.clone(), place, value });
            }
            _ => return Err(self.die(format!("Assigned value is not {what} reference"))),
        }
        Ok(())
    }

    /// The operand that is the result of `a || b || c` etc.
    fn deciding_operand(&mut self, op: Logic, operands: &[Expr]) -> R<Place> {
        let mut place = Place::Temp(Sv::Undef);
        for (i, e) in operands.iter().enumerate() {
            place = self.place(e)?;
            if i + 1 == operands.len() {
                break;
            }
            let v = self.load(&place)?;
            if !self.goes_on(op, &v)? {
                break;
            }
        }
        Ok(place)
    }

    /// The value at a place.
    pub(super) fn load(&mut self, p: &Place) -> R<Sv> {
        Ok(match p {
            Place::Cell(c) => self.cell_value(c)?,
            Place::Index(a, i) => self.array_get(a, *i as i64)?,
            Place::Key(h, k) => self.hash_get(h, k)?,
            Place::LastIndex(a) => Sv::Int(self.array_len(a)? as i64 - 1),
            Place::Substr(p, start, len) => {
                let v = self.load(p)?;
                let s = self.text(&v)?;
                match s.clip(*start, *len) {
                    Some((a, b)) => Sv::Str(s.slice(a..b)),
                    None => {
                        self.warn("substr outside of string")?;
                        Sv::Undef
                    }
                }
            }
            Place::Vec(p, i, bits) => {
                let v = self.load(p)?;
                let s = self.text(&v)?;
                Sv::uint(super::builtins::vec_get(&self.vec_bytes(&s)?, *i, *bits))
            }
            Place::Pos(p) => self.position(p)?.into(),
            Place::Glob(g) => Sv::Glob(g.clone()),
            Place::Errno => io::errno(),
            Place::Magic(g) if g.name == "main::." => self.line_number(),
            Place::Magic(g) => g.get(),
            Place::Group(n) => self.group(*n),
            Place::Match(s) => self.special(*s),
            Place::Temp(v) | Place::Const(v) => v.clone(),
        })
    }

    /// Assign a value to a place.
    pub(super) fn store(&mut self, p: &Place, v: Sv) -> R<()> {
        self.forget_position(p);
        match p {
            Place::Cell(c) => self.set_cell(c, v)?,
            Place::Index(a, i) => self.array_set(a, *i, v)?,
            Place::Key(h, k) => self.hash_set(h, k.clone(), v)?,
            Place::LastIndex(a) => {
                let n = self.index_of(&v)?.saturating_add(1).max(0) as usize;
                self.array_resize(a, n)?;
            }
            Place::Substr(p, start, len) => {
                let old = self.load(p)?;
                let s = self.text(&old)?;
                drop(old);
                let Some(range) = s.clip(*start, *len) else {
                    return Err(self.die("substr outside of string"));
                };
                let part = self.text(&v)?;
                self.store(p, super::builtins::replace_part(s, range, &part).into())?;
            }
            Place::Vec(p, i, bits) => {
                let old = self.load(p)?;
                let s = self.text(&old)?;
                let mut s = self.vec_bytes(&s)?.into_vec();
                super::builtins::vec_set(&mut s, *i, *bits, crate::perl::num::to_uv(&v));
                self.store(p, s.into())?;
            }
            Place::Pos(p) => self.set_position(p, &v)?,
            Place::Glob(g) => self.assign_glob(g, &v)?,
            Place::Errno => io::set_errno(to_iv(&v) as i32),
            Place::Magic(g) if g.name == "main::?" => g.set(match to_iv(&v) {
                -1 => -1,
                n => n & 0xffff,
            }),
            Place::Magic(g) if g.name == "main::." => {
                if let Some(h) = io::last_read() {
                    h.set_line(to_iv(&v));
                }
                g.set(v);
            }
            Place::Magic(g) if g.name == "main::/" => {
                if v.is_ref() {
                    let number = if let Sv::Ref(c) = &v { Some(to_iv(&self.load(&Place::Cell(c.clone()))?)) } else { None };
                    if let Some(what) = wrong_line_end(&v, number) {
                        return Err(self.die(format!("Setting $/ to a{what} is forbidden")));
                    }
                }
                g.set(v);
            }
            Place::Magic(g) if g.name == "main::-" => g.set(to_iv(&v).max(0)),
            Place::Magic(g) if matches!(&g.name[..], b"main::=" | b"main::%") => g.set(to_iv(&v)),
            Place::Magic(g) => {
                g.set(i64::from(to_iv(&v) != 0));
                update_autoflush(g);
            }
            Place::Temp(_) | Place::Const(..) | Place::Group(_) | Place::Match(_) => {
                return Err(self.die("Modification of a read-only value attempted"));
            }
        }
        Ok(())
    }

    /// `*x{THING}`: a reference to one of the things with this name, or the name itself
    pub(super) fn glob_part(&mut self, glob: &Expr, part: &Expr) -> R<Sv> {
        let Sv::Glob(g) = self.scalar(glob)? else { return Ok(Sv::Undef) };
        let part = self.key_value(part)?;
        let (package, name) = match g.name.windows(2).rposition(|w| w == b"::") {
            Some(i) => (&g.name[..i], &g.name[i + 2..]),
            None => (&b"main"[..], &g.name[..]),
        };
        Ok(match &part[..] {
            b"SCALAR" => Sv::Ref(g.scalar()),
            // (these exist always)
            b"ARRAY" if matches!(&g.name[..], b"main::-" | b"main::+") => Sv::Array(g.array()),
            b"ARRAY" => g.used_array().map_or(Sv::Undef, Sv::Array),
            b"HASH" if g.name.ends_with(b"::") => g.hash(),
            b"HASH" => g.used_hash().unwrap_or_default(),
            b"CODE" if g.is_sub_declared() => Sv::Code(g.code()),
            b"GLOB" => g.reference(),
            b"IO" | b"FILEHANDLE" if g.io().is_some() => {
                let v = Sv::new_ref(Sv::Glob(g)); // (`\*x` doesn't belong to this class)
                objects::bless(&v, "IO::File".into());
                v
            }
            b"NAME" => PStr::from(name).with_utf8(g.name.is_utf8()).into(),
            b"PACKAGE" => package.into(),
            _ => Sv::Undef,
        })
    }

    /// `*x = ...`
    pub(in crate::perl) fn assign_glob(&mut self, g: &Rc<Glob>, v: &Sv) -> R<()> {
        // a variable that another package gives to this one counts as declared
        let own = self.package();
        let is_import = g.name.strip_suffix(symtab::last_name(&g.name)).is_some_and(|p| p != format!("{own}::").as_bytes());
        if is_import {
            match v {
                Sv::Ref(c) if !matches!(&*c.borrow(), Sv::Glob(_)) => g.declare(Sigil::Scalar),
                Sv::Array(_) => g.declare(Sigil::Array),
                Sv::Hash(_) | Sv::Table(_) => g.declare(Sigil::Hash),
                Sv::Code(_) => g.import_sub(),
                _ => {
                    [Sigil::Scalar, Sigil::Array, Sigil::Hash].into_iter().for_each(|s| g.declare(s));
                    g.import_sub();
                }
            }
        }
        match v {
            Sv::Ref(c) => match &*c.borrow() {
                Sv::Glob(o) => g.alias(o),
                _ => drop(g.swap_scalar(Some(c.clone()))),
            },
            Sv::Array(a) => {
                // (`*LAST_MATCH_START = *-{ARRAY}`)
                let special = ["-", "+"].into_iter().find(|name| {
                    symtab::find(format!("main::{name}").as_bytes()).is_some_and(|o| Rc::ptr_eq(&o.array(), a))
                });
                if let Some(name) = special {
                    g.set_other_name(name.into());
                }
                drop(g.swap_array(Some(a.clone())));
            }
            Sv::Hash(_) | Sv::Table(_) => drop(g.swap_hash(Some(v.clone()))),
            Sv::Code(c) => {
                if g.is_sub_defined() && g.code() != *c {
                    let change = Redefinition::new(&g.code(), c, &g.name, &g.name.to_text());
                    if let Some(text) = change.mismatch {
                        self.warn(text)?;
                    }
                    if change.is_other_constant || self.line.warnings.allow_text(b" redefined") {
                        self.warn(change.redefined)?;
                    }
                }
                g.set_code(Some(c.clone()));
            }
            Sv::Glob(o) => g.alias(o),
            v => g.alias(&symtab::glob(&self.full_name(&v.to_pstr()))),
        }
        Ok(())
    }

    // ---- references --------------------------------------------------------------------

    /// `\...`
    pub(super) fn make_ref(&mut self, e: &Expr) -> R<Sv> {
        Ok(match e {
            Expr::Array(a) => match self.array(a, true)? {
                Some(a) => Sv::Array(a),
                None => Sv::Undef,
            },
            Expr::Hash(h) => self.hash(h, true)?.unwrap_or_default(),
            Expr::List(l) => {
                // (one item that is an array: a reference to each element)
                let mut items = Vec::new();
                for x in l {
                    self.list(x, &mut items)?;
                }
                items.pop().map_or(Sv::Undef, Sv::new_ref)
            }
            Expr::Local(x) if parser::is_container(x) => {
                self.localize(x)?;
                self.make_ref(x)?
            }
            // (these return a list, and this is the last item)
            Expr::Call(_) | Expr::Method(_) => {
                let mut items = Vec::new();
                self.list(e, &mut items)?;
                Sv::new_ref(items.pop().unwrap_or_default())
            }

            // (the last one)
            Expr::Slice(_) | Expr::KeySlice(_) => {
                let mut items = Vec::new();
                self.references(e, &mut items)?;
                items.pop().unwrap_or_default()
            }
            Expr::Glob(g) => g.reference(),
            _ => {
                let p = self.place(e)?;
                self.reference_to(p, self.links.len())?
            }
        })
    }

    /// A reference to each item of a list.
    pub(super) fn references(&mut self, e: &Expr, out: &mut Vec<Sv>) -> R<()> {
        let mut items = Vec::new();
        self.aliases(e, &mut items)?;
        let known = self.links.len();
        for (v, place) in items {
            out.push(match place {
                Some(p) => self.reference_to(p, known)?,
                None => Sv::new_ref(v),
            });
        }
        Ok(())
    }

    /// A reference to a variable or an element. Only the first ones of the links may have the same element.
    fn reference_to(&mut self, place: Place, known: usize) -> R<Sv> {
        Ok(match place {
            Place::Cell(c) => Sv::Ref(c),
            Place::Glob(g) => g.reference(),
            Place::Const(v) => Sv::Ref(Var::constant(v)),
            p @ (Place::Index(..) | Place::Key(..)) => self.link(p, known)?,
            p => match p.lvalue_cell() {
                Some(c) => Sv::Ref(c),
                None => Sv::new_ref(self.load(&p)?),
            },
        })
    }

    /// A reference to an element.
    fn link(&mut self, place: Place, known: usize) -> R<Sv> {
        let value = self.load(&place)?;
        let same_place = |l: &&Link| match (&l.place, &place) {
            (Place::Index(a, i), Place::Index(b, j)) => i == j && Rc::ptr_eq(a, b),
            (Place::Key(a, k), Place::Key(b, l)) => k == l && super::same(a, b),
            _ => false,
        };
        if let Some(l) = self.links.iter().take(known).find(same_place) {
            return Ok(Sv::Ref(l.cell.clone()));
        }
        let cell = Rc::new(Var::new(value.clone()));
        self.links.push(Link { cell: cell.clone(), place, value });
        Ok(Sv::Ref(cell))
    }

    /// Give elements the values that were assigned through references to them, and the other way
    /// round.
    pub(super) fn update_links(&mut self) -> R<()> {
        if self.links.is_empty() {
            return Ok(());
        }
        let mut links = std::mem::take(&mut self.links);
        for l in &mut links {
            let now = l.cell.borrow().clone();
            if !super::same(&now, &l.value) {
                self.store(&l.place, now.clone())?;
                l.value = now;
                continue;
            }
            let item = self.load(&l.place)?;
            if !super::same(&item, &l.value) {
                *l.cell.borrow_mut() = item.clone();
                l.value = item;
            }
        }
        links.retain(|l| Rc::strong_count(&l.cell) > 1);
        self.links.splice(0..0, links);
        Ok(())
    }
}

/// Let a part of another ExifTool object (`$$et{VALUE}`) refer to this object.
fn part_of(o: &EtHandle, v: Sv) -> Sv {
    match v {
        Sv::EtPart(p) => Sv::EtObjPart(Rc::new((o.clone(), p))),
        v => v,
    }
}

/// `$$table{$key}`: an attribute, or the definition(s) of a tag.
fn table_get(t: crate::engine::table::Table, k: &PStr) -> Sv {
    if crate::engine::table::is_special(k) {
        return t.get(&k.to_text());
    }
    use crate::engine::table::Entry;
    let id = TagId::new(k.clone());
    match t.entry(id.clone()) {
        Some(Entry::One(t)) => Sv::Tag(t),
        Some(Entry::List(l)) => t.shared_list(id, &l),
        None => Sv::Undef,
    }
}

fn table_set(t: crate::engine::table::Table, k: PStr, v: Sv) {
    if crate::engine::table::is_special(&k) {
        t.set(&k.to_text(), v);
        return;
    }
    let info = crate::engine::tag::TagInfo::ref_from_sv;
    let id = TagId::new(k);
    match &v {
        Sv::Undef => t.remove(id),
        Sv::Array(a) => t.insert_list(id, a.borrow().iter().map(info).collect()),
        v => t.insert(id, info(v)),
    }
}
