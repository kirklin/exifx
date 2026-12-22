// SPDX-License-Identifier: GPL-3.0-or-later
//! `tie`: variables whose values are kept by an object.

use super::{Interp, Out, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::modules::restricted;
use crate::perl::{destroy, objects, CodeRef, HashRef, PStr, ScalarRef, Sv, Var};
use std::rc::Rc;

/// Most keys that are read from a hash.
const MAX_KEYS: usize = 1 << 26;

/// Something that can be tied.
enum Target {
    Scalar(ScalarRef),
    Array(crate::perl::ArrayRef),
    Hash(HashRef),
    Handle(Rc<crate::perl::symtab::Glob>),
}

impl Target {
    /// The method that makes the object.
    fn constructor(&self) -> &'static str {
        match self {
            Target::Scalar(_) => "TIESCALAR",
            Target::Array(_) => "TIEARRAY",
            Target::Hash(_) => "TIEHASH",
            Target::Handle(_) => "TIEHANDLE",
        }
    }

    fn object(&self) -> Option<Sv> {
        match self {
            Target::Scalar(c) => c.tied(),
            Target::Array(a) => a.tied(),
            // (Perl has other means for these)
            Target::Hash(h) => h.tied().filter(|o| !objects::class_of(o).is_some_and(|c| c == restricted::CLASS)),
            Target::Handle(g) => g.tied(),
        }
    }

    fn set_object(&self, object: Option<Sv>) {
        match self {
            Target::Scalar(c) => Var::set_tied(c, object),
            Target::Array(a) => Var::set_tied(a, object),
            Target::Hash(h) => Var::set_tied(h, object),
            Target::Handle(g) => g.set_tied(object),
        }
    }

    /// Is this the variable itself?
    fn is_same(&self, object: &Sv) -> bool {
        match (self, object) {
            (Target::Array(a), Sv::Array(b)) => Rc::ptr_eq(a, b),
            (Target::Hash(a), Sv::Hash(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Interp<'_> {
    /// The method of a class, or `AUTOLOAD` if there is none.
    pub(super) fn find_or_autoload(&mut self, class: &[u8], name: &[u8]) -> Option<CodeRef> {
        objects::find_method(class, name).or_else(|| {
            let auto = objects::find_method(class, b"AUTOLOAD")?;
            objects::set_autoload_name(&auto, class, name);
            Some(auto)
        })
    }

    /// The method of the object of a tied variable.
    pub(super) fn tied_method(&mut self, object: &Sv, name: &str) -> R<CodeRef> {
        let class = objects::class_of(object).unwrap_or_else(|| object.to_pstr());
        match self.find_or_autoload(&class, name.as_bytes()) {
            Some(code) => Ok(code),
            None => Err(self.die(format!("Can't locate object method \"{name}\" via package \"{class}\""))),
        }
    }

    /// Call a method of the object of a tied variable.
    pub(super) fn tied_call(&mut self, object: &Sv, name: &str, args: Vec<Sv>, want: Want) -> R<Out> {
        let code = self.tied_method(object, name)?;
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(object.clone());
        all.extend(args);
        self.call_code(&code, all, want)
    }

    pub(super) fn tied_scalar(&mut self, object: &Sv, name: &str, args: Vec<Sv>) -> R<Sv> {
        self.tied_call(object, name, args, Want::Scalar).map(Out::into_scalar)
    }

    // ---- the functions -----------------------------------------------------------------

    fn tie_target(&mut self, e: &Expr) -> R<Target> {
        Ok(match e {
            Expr::Array(a) => match self.array(a, true)? {
                Some(a) => Target::Array(a),
                None => return Err(self.die("Can't modify constant item in tie")),
            },
            Expr::Hash(h) => match self.hash(h, true)? {
                Some(Sv::Hash(h)) => Target::Hash(h),
                _ => return Err(self.die("Can't tie this hash")),
            },
            Expr::List(l) if l.len() == 1 => return self.tie_target(&l[0]),
            Expr::Glob(_) | Expr::GlobDeref(..) => match self.scalar(e)? {
                Sv::Glob(g) => Target::Handle(g),
                _ => return Err(self.die("Bad symbol for filehandle")),
            },
            e => match self.place(e)? {
                Place::Cell(c) => {
                    let glob = match &*c.borrow() {
                        Sv::Glob(g) => Some(g.clone()),
                        _ => None,
                    };
                    glob.map_or(Target::Scalar(c), Target::Handle)
                }
                Place::Glob(g) => Target::Handle(g),
                _ => return Err(self.die("Can't tie an element of an array or hash")),
            },
        })
    }

    /// `tie VARIABLE, CLASS, LIST`
    pub(super) fn tie(&mut self, args: &[Expr]) -> R<Sv> {
        let [variable, rest @ ..] = args else { return Ok(Sv::Undef) };
        let target = self.tie_target(variable)?;
        let list = self.values(rest)?;
        let class = list.first().cloned().unwrap_or_default();
        let name = target.constructor();
        let package = objects::class_of(&class).unwrap_or_else(|| objects::plain_text(&class));
        let Some(code) = self.find_or_autoload(&package, name.as_bytes()) else {
            let hint = if objects::package_exists(&package.to_text()) {
                String::new()
            } else if package.is_empty() {
                " (perhaps you forgot to load \"main\"?)".into()
            } else {
                format!(" (perhaps you forgot to load \"{package}\"?)")
            };
            return Err(self.die(format!("Can't locate object method \"{name}\" via package \"{package}\"{hint}")));
        };
        let object = self.call_code(&code, list, Want::Scalar)?.into_scalar();
        if objects::class_of(&object).is_some() {
            if target.is_same(&object) {
                return Err(self.die("Self-ties of arrays and hashes are not supported"));
            }
            // (the object is released with the variable)
            destroy::set_scoped();
            target.set_object(Some(object.clone()));
        }
        Ok(object)
    }

    /// `tied VARIABLE`
    pub(super) fn tied(&mut self, args: &[Expr]) -> R<Sv> {
        let Some(e) = args.first() else { return Ok(Sv::Undef) };
        if matches!(e, Expr::Index(_) | Expr::Key(_)) {
            return Ok(Sv::Undef);
        }
        Ok(self.tie_target(e)?.object().unwrap_or_default())
    }

    /// `untie VARIABLE`
    pub(super) fn untie(&mut self, args: &[Expr]) -> R<Sv> {
        let Some(e) = args.first() else { return Ok(Sv::Undef) };
        let target = self.tie_target(e)?;
        let Some(object) = target.object() else { return Ok(Sv::bool(true)) };
        // (one reference is in the variable, and one here)
        let others = match &object {
            Sv::Ref(r) => Rc::strong_count(r),
            Sv::Array(r) => Rc::strong_count(r),
            Sv::Hash(r) => Rc::strong_count(r),
            _ => 2,
        }
        .saturating_sub(2);
        let class = objects::class_of(&object).unwrap_or_default();
        if let Some(code) = objects::find_method(&class, b"UNTIE") {
            self.call_code(&code, vec![object.clone(), others.into()], Want::Scalar)?;
        } else if others > 0 {
            self.warn(format!("untie attempted while {others} inner references still exist"))?;
        }
        target.set_object(None);
        drop(object);
        Ok(Sv::bool(true))
    }

    // ---- scalars -----------------------------------------------------------------------

    /// The value of a scalar variable.
    #[inline]
    pub(super) fn cell_value(&mut self, c: &ScalarRef) -> R<Sv> {
        if c.is_magical() { self.magical_value(c) } else { Ok(c.borrow().clone()) }
    }

    /// The value of a variable that may be tied.
    #[inline(never)]
    pub(super) fn magical_value(&mut self, c: &ScalarRef) -> R<Sv> {
        let Some(object) = c.tied() else {
            return match c.alias(0) {
                Some(p) => self.load(&p),
                None => Ok(c.borrow().clone()),
            };
        };
        let v = self.tied_variable(c, &object, "FETCH", Vec::new())?;
        let old = c.replace(v.clone());
        drop(old);
        Ok(v)
    }

    /// Assign a value to a scalar variable.
    #[inline]
    pub(super) fn set_cell(&mut self, c: &ScalarRef, v: Sv) -> R<()> {
        if c.is_magical() {
            return self.set_magical_value(c, v);
        }
        // (the old value is dropped after the variable has the new one)
        let old = c.replace(v);
        drop(old);
        Ok(())
    }

    #[inline(never)]
    fn set_magical_value(&mut self, c: &ScalarRef, v: Sv) -> R<()> {
        if c.is_constant() {
            return Err(self.die("Modification of a read-only value attempted"));
        }
        if let Some(p) = c.alias(0) {
            // (a part of another variable; this is all of what has been assigned after that)
            self.store(&p, v.clone())?;
            if let Place::Substr(p, start, _) = p {
                let len = self.text(&v)?.char_count() as i64;
                Var::set_aliases(c, vec![Some(Place::Substr(p, start, Some(len)))]);
            }
            return Ok(());
        }
        let old = c.replace(v.clone());
        drop(old);
        match c.tied() {
            Some(object) => self.tied_variable(c, &object, "STORE", vec![v]).map(drop),
            None => Ok(()),
        }
    }

    /// Call a method for a tied scalar variable. As long as it runs, this is a normal variable for its code.
    fn tied_variable(&mut self, c: &ScalarRef, object: &Sv, name: &str, args: Vec<Sv>) -> R<Sv> {
        Var::set_tied(c, None);
        let result = self.tied_scalar(object, name, args);
        if c.tied().is_none() {
            Var::set_tied(c, Some(object.clone()));
        }
        result
    }

    // ---- hashes ------------------------------------------------------------------------

    /// The key for a method. If the key was a reference, the object gets this instead of its text.
    fn tied_key(&self, k: &PStr) -> Sv {
        match &self.key_reference {
            Some((text, v)) if text.as_ptr() == k.as_ptr() && text.len() == k.len() => v.clone(),
            _ => Sv::Str(k.clone()),
        }
    }

    /// Call a method for a key of a tied hash.
    pub(super) fn tied_entry(&mut self, object: &Sv, name: &str, k: &PStr, value: Option<Sv>) -> R<Sv> {
        let mut args = vec![self.tied_key(k)];
        args.extend(value);
        self.tied_scalar(object, name, args)
    }

    /// The first key of a tied hash, or the one after the given one.
    pub(super) fn next_tied_key(&mut self, object: &Sv, last: Option<Sv>) -> R<Option<Sv>> {
        let v = match last {
            None => self.tied_scalar(object, "FIRSTKEY", Vec::new())?,
            Some(k) => self.tied_scalar(object, "NEXTKEY", vec![k])?,
        };
        Ok(v.defined())
    }

    /// All keys of a tied hash.
    pub(super) fn tied_keys(&mut self, object: &Sv) -> R<Vec<Sv>> {
        let mut keys = Vec::new();
        let mut last = None;
        while let Some(k) = self.next_tied_key(object, last.take())? {
            if keys.len() > MAX_KEYS {
                return Err(self.die("Out of memory during list extend"));
            }
            keys.push(k.clone());
            last = Some(k);
        }
        Ok(keys)
    }

    /// `%h = (...)` for a tied hash
    pub(super) fn assign_tied_hash(&mut self, object: &Sv, list: Vec<Sv>) -> R<()> {
        self.tied_scalar(object, "CLEAR", Vec::new())?;
        let mut list = list.into_iter();
        while let Some(k) = list.next() {
            self.tied_scalar(object, "STORE", vec![k, list.next().unwrap_or_default()])?;
        }
        Ok(())
    }

    /// `scalar(%h)` for a tied hash
    pub(super) fn tied_hash_value(&mut self, object: &Sv) -> R<Sv> {
        let class = objects::class_of(object).unwrap_or_default();
        if objects::find_method(&class, b"SCALAR").is_some() {
            return self.tied_scalar(object, "SCALAR", Vec::new());
        }
        Ok(Sv::bool(self.next_tied_key(object, None)?.is_some()))
    }
}
