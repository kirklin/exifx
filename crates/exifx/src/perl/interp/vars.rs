// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to variables, elements and references.

use super::ops::{is_plain, MAX_REPEAT};
use super::{Interp, Link, Saved, R};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::{EtHandle, ExifTool};
use crate::perl::ast::*;
use crate::perl::eval::Redefinition;
use crate::perl::symtab::{self, Glob, Sigil};
use crate::perl::num::to_iv;
use crate::perl::{io, members, objects, parser, pstr, system, time, ArrayRef, CodeRef, Hv, PStr, ScalarRef, Sv};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// Most missing elements of an array that are remembered.
const MAX_HOLES: usize = 100;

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
    /// A value that isn't a variable.
    Temp(Sv),
    /// A constant. (It has a position for `m//g` like a variable.)
    Const(Sv),
}

/// Is this one of the special variables that change what is assigned to them?
fn is_magic(g: &Glob) -> bool {
    matches!(&g.name[..], b"main::|" | b"main::^W" | b"main::?")
}

impl Place {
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
                let item = |s: &Option<(usize, usize)>| Sv::from(s.map(|s| if end { s.1 } else { s.0 }));
                let mut l: Vec<Sv> = spans.iter().map(item).collect();
                if !end {
                    while l.last().is_some_and(Sv::is_undef) {
                        l.pop();
                    }
                }
                Rc::new(RefCell::new(l))
            }
        }))
    }

    /// The array for a value that is used as a reference to one.
    pub(super) fn as_array(&mut self, v: Sv, strict: bool, create: bool) -> R<Option<ArrayRef>> {
        Ok(Some(match v {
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
                Sv::hash(system::error_numbers().iter().map(|&(name, n)| (name.into(), value(n))).collect())
            }
        }))
    }

    /// The hash for a value that is used as a reference to one.
    pub(super) fn as_hash(&mut self, v: Sv, strict: bool, create: bool) -> R<Option<Sv>> {
        Ok(Some(match v {
            Sv::Hash(_) | Sv::Tag(_) | Sv::Table(_) => v,
            Sv::Et | Sv::EtObj(_) | Sv::EtPart(_) | Sv::EtObjPart(_) | Sv::Raf(_) => v,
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
                    if v.is_defined() {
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
        Ok(new)
    }

    /// The scalar variable to which the value of an expression refers.
    pub(super) fn deref_scalar(&mut self, e: &Expr, strict: bool, create: bool) -> R<ScalarRef> {
        let v = self.container(e, create, Sigil::Scalar)?;
        Ok(match v {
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
        Ok(match v {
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
        let name = name.strip_prefix(b"*").unwrap_or(name);
        let name = name.strip_prefix(b"::").unwrap_or(name);
        if name.windows(2).any(|w| w == b"::") {
            return name.strip_prefix(b"main::").filter(|r| r.windows(2).any(|w| w == b"::")).unwrap_or(name).into();
        }
        [self.package().as_bytes(), b"::", name].concat().into()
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
        let v = at(&a.borrow(), n).cloned().unwrap_or_default();
        if v.is_undef() && !is_plain(i) {
            self.undefined = Some((std::ptr::from_ref(i) as usize, Sv::Int(n)));
        }
        Ok(v)
    }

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
    pub(super) fn move_holes(&mut self, a: &ArrayRef, by: i64) {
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

    /// The value of an array index.
    pub(super) fn index_value(&mut self, e: &Expr) -> R<i64> {
        match self.scalar(e)? {
            Sv::Int(i) => Ok(i),
            v => {
                let simple = v.is_defined() && matches!(e, Expr::Lex(_) | Expr::Pkg(_) | Expr::Topic);
                self.check_number(&v, e, if simple { "array or hash lookup" } else { "array element" })?;
                Ok(to_iv(&v))
            }
        }
    }

    /// `$x{k}`
    pub(super) fn key(&mut self, h: &Hash, k: &Expr) -> R<Sv> {
        let is_errors = matches!(h, Hash::Errors);
        let Some(h) = self.hash(h, true)? else { return Ok(Sv::Undef) };
        if is_errors {
            let name = self.key_value(k)?;
            return Ok(if self.hash_exists(&h, &name) { self.hash_get(&h, &name) } else { Sv::str("") });
        }
        if let Expr::Const(Sv::Str(k)) = k {
            return Ok(self.hash_get(&h, k));
        }
        let name = self.key_value(k)?;
        let v = self.hash_get(&h, &name);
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
                Ok(objects::text(&v))
            }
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
    pub(super) fn hash_get(&mut self, h: &Sv, k: &PStr) -> Sv {
        match h {
            Sv::Hash(h) => h.borrow().get(k).cloned().unwrap_or_default(),
            Sv::Et => members::get(self.et, k),
            Sv::EtPart(p) => members::part_get(self.et, p, k),
            Sv::EtObj(o) => part_of(o, self.with_object(o, |et| members::get(et, k))),
            Sv::EtObjPart(p) => part_of(&p.0, self.with_object(&p.0, |et| members::part_get(et, &p.1, k))),
            Sv::Raf(r) => r.member(k),
            Sv::Tag(t) => t.get(&k.to_text()),
            Sv::Table(t) => table_get(*t, k),
            _ => Sv::Undef,
        }
    }

    pub(super) fn hash_set(&mut self, h: &Sv, k: PStr, v: Sv) {
        match h {
            Sv::Hash(h) => {
                if k == "TZ" && objects::is_env(h) {
                    time::set_tz(&v.to_text());
                }
                h.borrow_mut().insert(k, v);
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
    }

    pub(super) fn hash_delete(&mut self, h: &Sv, k: &PStr) -> Sv {
        match h {
            Sv::Hash(h) => {
                if k == "TZ" && objects::is_env(h) {
                    time::forget_tz();
                }
                h.borrow_mut().shift_remove(k).unwrap_or_default()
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
        }
    }

    pub(super) fn hash_exists(&mut self, h: &Sv, k: &PStr) -> bool {
        match h {
            Sv::Hash(h) => h.borrow().contains_key(k),
            Sv::Et => members::exists(self.et, k),
            Sv::EtPart(p) => members::part_exists(self.et, p, k),
            Sv::EtObj(o) => self.with_object(o, |et| members::exists(et, k)),
            Sv::EtObjPart(p) => self.with_object(&p.0, |et| members::part_exists(et, &p.1, k)),
            _ => self.hash_get(h, k).is_defined(),
        }
    }

    /// `keys %$h`
    pub(super) fn hash_keys(&mut self, h: &Sv) -> Vec<PStr> {
        match h {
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
        }
    }

    pub(super) fn hash_len(&mut self, h: &Sv) -> usize {
        match h {
            Sv::Hash(h) => h.borrow().len(),
            h => self.hash_keys(h).len(),
        }
    }

    // ---- places ------------------------------------------------------------------------

    /// The place of an item of an array, which is made longer when the item is stored.
    pub(super) fn item_place(&mut self, a: &ArrayRef, index: i64) -> R<Place> {
        let len = a.borrow().len() as i64;
        if index < 0 && index + len < 0 {
            let msg = format!("Modification of non-creatable array value attempted, subscript {index}");
            return Err(self.die(msg));
        }
        Ok(Place::Index(a.clone(), if index < 0 { index + len } else { index } as usize))
    }

    /// The place denoted by an expression to which something can be assigned.
    pub(super) fn place(&mut self, e: &Expr) -> R<Place> {
        Ok(match e {
            Expr::Lex(s) => Place::Cell(self.cell(*s)),
            Expr::My(s) => {
                self.new_variable(*s, Sigil::Scalar);
                Place::Cell(self.cell(*s))
            }
            Expr::State(s, ..) => {
                self.scalar(e)?;
                Place::Cell(self.cell(*s))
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
                if self.scalar(&b.0)?.truthy() { self.place(&b.1)? } else { self.place(&b.2)? }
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

    /// The operand that is the result of `a || b || c` etc.
    fn deciding_operand(&mut self, op: Logic, operands: &[Expr]) -> R<Place> {
        let mut place = Place::Temp(Sv::Undef);
        for (i, e) in operands.iter().enumerate() {
            place = self.place(e)?;
            if i + 1 == operands.len() {
                break;
            }
            let v = self.load(&place)?;
            let decides = match op {
                Logic::And => !v.truthy(),
                Logic::Or => v.truthy(),
                Logic::Defined => v.is_defined(),
            };
            if decides {
                break;
            }
        }
        Ok(place)
    }

    /// The value at a place.
    pub(super) fn load(&mut self, p: &Place) -> R<Sv> {
        Ok(match p {
            Place::Cell(c) => c.borrow().clone(),
            Place::Index(a, i) => a.borrow().get(*i).cloned().unwrap_or_default(),
            Place::Key(h, k) => self.hash_get(h, k),
            Place::LastIndex(a) => Sv::Int(a.borrow().len() as i64 - 1),
            Place::Substr(p, start, len) => {
                let s = objects::text(&self.load(p)?);
                match pstr::clip(s.len(), *start, *len) {
                    Some((a, b)) => Sv::Str(s.slice(a..b)),
                    None => {
                        self.warn("substr outside of string")?;
                        Sv::Undef
                    }
                }
            }
            Place::Vec(p, i, bits) => {
                let s = objects::text(&self.load(p)?);
                Sv::uint(super::builtins::vec_get(&s, *i, *bits))
            }
            Place::Pos(p) => self.position(p)?.into(),
            Place::Glob(g) => Sv::Glob(g.clone()),
            Place::Errno => io::errno(),
            Place::Magic(g) if g.name == "main::." => self.line_number(),
            Place::Magic(g) => g.get(),
            Place::Temp(v) | Place::Const(v) => v.clone(),
        })
    }

    /// Assign a value to a place.
    pub(super) fn store(&mut self, p: &Place, v: Sv) -> R<()> {
        self.forget_position(p);
        match p {
            Place::Cell(c) => *c.borrow_mut() = v,
            Place::Index(array, i) => {
                let mut a = array.borrow_mut();
                match a.get_mut(*i) {
                    Some(x) => {
                        *x = v;
                        if !self.holes.is_empty() {
                            self.holes.retain(|h| h.1 != *i || !is_array(&h.0, array));
                        }
                    }
                    None => {
                        if *i > MAX_REPEAT / 16 {
                            return Err(self.die("Out of memory!"));
                        }
                        let n = a.len();
                        a.resize(*i, Sv::Undef);
                        a.push(v);
                        self.holes.extend((n..*i).take(MAX_HOLES).map(|i| (Rc::downgrade(array), i)));
                    }
                }
            }
            Place::Key(h, k) => self.hash_set(h, k.clone(), v),
            Place::LastIndex(a) => {
                let (old, n) = (a.borrow().len(), to_iv(&v).saturating_add(1).max(0) as usize);
                if n > MAX_REPEAT / 16 {
                    return Err(self.die("Out of memory!"));
                }
                a.borrow_mut().resize(n, Sv::Undef);
                self.holes.extend((old..n).take(MAX_HOLES).map(|i| (Rc::downgrade(a), i)));
            }
            Place::Substr(p, start, len) => {
                let mut s = objects::text(&self.load(p)?).into_vec();
                let Some((a, b)) = pstr::clip(s.len(), *start, *len) else {
                    return Err(self.die("substr outside of string"));
                };
                s.splice(a..b, objects::text(&v).iter().copied());
                self.store(p, s.into())?;
            }
            Place::Vec(p, i, bits) => {
                let mut s = objects::text(&self.load(p)?).into_vec();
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
            Place::Magic(g) => g.set(i64::from(to_iv(&v) != 0)),
            Place::Temp(_) | Place::Const(..) => return Err(self.die("Modification of a read-only value attempted")),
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
            b"ARRAY" => g.used_array().map_or(Sv::Undef, Sv::Array),
            b"HASH" => g.used_hash().unwrap_or_default(),
            b"CODE" if g.is_sub_declared() => Sv::Code(g.code()),
            b"GLOB" => Sv::new_ref(Sv::Glob(g)),
            b"IO" | b"FILEHANDLE" if io::stream(&g).is_some() => {
                let v = Sv::new_ref(Sv::Glob(g));
                objects::bless(&v, "IO::File".into());
                v
            }
            b"NAME" => name.into(),
            b"PACKAGE" => package.into(),
            _ => Sv::Undef,
        })
    }

    /// `*x = ...`
    fn assign_glob(&mut self, g: &Rc<Glob>, v: &Sv) -> R<()> {
        match v {
            Sv::Ref(c) => match &*c.borrow() {
                Sv::Glob(o) => g.alias(o),
                _ => drop(g.swap_scalar(Some(c.clone()))),
            },
            Sv::Array(a) => drop(g.swap_array(Some(a.clone()))),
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
            Expr::Func(Func::Substr | Func::Pos, _) => Sv::new_ref(self.scalar(e)?),
            Expr::Glob(g) => Sv::new_ref(Sv::Glob(g.clone())),
            _ => match self.place(e)? {
                Place::Cell(c) => Sv::Ref(c),
                Place::Glob(g) => Sv::new_ref(Sv::Glob(g)),
                p @ (Place::Index(..) | Place::Key(..)) => self.link(p)?,
                p => Sv::new_ref(self.load(&p)?),
            },
        })
    }

    /// A reference to an element.
    fn link(&mut self, place: Place) -> R<Sv> {
        let value = self.load(&place)?;
        let same_place = |l: &&Link| match (&l.place, &place) {
            (Place::Index(a, i), Place::Index(b, j)) => i == j && Rc::ptr_eq(a, b),
            (Place::Key(a, k), Place::Key(b, l)) => k == l && super::same(a, b),
            _ => false,
        };
        if let Some(l) = self.links.iter().find(same_place) {
            return Ok(Sv::Ref(l.cell.clone()));
        }
        let cell = Rc::new(RefCell::new(value.clone()));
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
            Expr::Array(Array::Pkg(g)) => {
                let old = g.swap_array(Some(ArrayRef::default()));
                self.saved.push(Saved::Array(g.clone(), old));
            }
            Expr::Hash(Hash::Pkg(g)) => {
                let old = g.swap_hash(Some(Sv::hash(Hv::new())));
                self.saved.push(Saved::Hash(g.clone(), old));
            }
            Expr::Glob(g) => {
                let old = g.take();
                self.saved.push(Saved::Glob(g.clone(), Box::new(old)));
            }
            Expr::Key(_) | Expr::Index(_) => match self.place(e)? {
                Place::Key(h, k) => {
                    let old = self.hash_exists(&h, &k).then(|| self.hash_get(&h, &k));
                    self.hash_set(&h, k.clone(), Sv::Undef);
                    self.saved.push(Saved::Entry(h, k, old));
                }
                Place::Index(a, i) => {
                    let old = a.borrow().get(i).cloned().unwrap_or_default();
                    self.store(&Place::Index(a.clone(), i), Sv::Undef)?;
                    self.saved.push(Saved::Item(a, i, old));
                }
                _ => {}
            },
            Expr::Assign(b) => {
                self.localize(&b.0)?;
            }
            Expr::Lex(s) => {
                let name = self.slot_name(*s).unwrap_or_default();
                return Err(self.die(format!("Can't localize lexical variable {name}")));
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn localize_scalar(&mut self, g: Rc<Glob>) {
        let old = g.swap_scalar(Some(ScalarRef::default()));
        self.saved.push(Saved::Scalar(g, old));
    }

    /// Name of the variable in a slot.
    pub(super) fn slot_name(&self, s: Slot) -> Option<PStr> {
        self.frame.body.as_ref()?.names.get(s as usize).cloned()
    }
}

fn is_array(w: &Weak<RefCell<Vec<Sv>>>, a: &ArrayRef) -> bool {
    std::ptr::eq(w.as_ptr(), Rc::as_ptr(a))
}

/// `$a[$i]`: a negative index counts from the end.
pub(super) fn at(a: &[Sv], i: i64) -> Option<&Sv> {
    if i >= 0 { a.get(i as usize) } else { a.len().checked_sub(i.unsigned_abs() as usize).and_then(|i| a.get(i)) }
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
    match t.entry(TagId::new(k.clone())) {
        Some(Entry::One(t)) => Sv::Tag(t),
        Some(Entry::List(l)) => Sv::list(l.iter().cloned().map(Sv::Tag).collect()),
        None => Sv::Undef,
    }
}

fn table_set(t: crate::engine::table::Table, k: PStr, v: Sv) {
    if crate::engine::table::is_special(&k) {
        t.set(&k.to_text(), v);
        return;
    }
    let info = |v: &Sv| -> TagRef {
        match v {
            Sv::Tag(t) => t.clone(),
            v => crate::engine::tag::TagInfo::from_sv(v).into_ref(),
        }
    };
    let id = TagId::new(k);
    match &v {
        Sv::Undef => t.remove(id),
        Sv::Array(a) => t.insert_list(id, a.borrow().iter().map(info).collect()),
        v => t.insert(id, info(v)),
    }
}
