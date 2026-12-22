// SPDX-License-Identifier: GPL-3.0-or-later
//! Hashes that accept only some keys (`lock_keys(%hash)` of `Hash::Util`, and the objects of the module `fields`).
//! Such a hash is tied to an object that has its content.

use super::{arg, text};
use crate::pcat;
use crate::perl::interp::{result, Interp, R};
use crate::perl::{objects, HashRef, PStr, Sv, Var};
use std::rc::Rc;

/// The class of the object. (The function `tied` doesn't show it.)
pub const CLASS: &str = "exifx::RestrictedHash";

const READ_ONLY: &str = "Modification of a read-only value attempted";

library! {
    "exifx::RestrictedHash::FETCH" ("this, key") |it, a, _| {
        let (this, key) = (Restricted::of(&a[0]), text(a, 1));
        this.check(it, "access", &key)?;
        result::value(this.values.borrow().get(&key).cloned().unwrap_or_default())
    };
    "exifx::RestrictedHash::STORE" ("this, key, value") |it, a, _| {
        let (this, key) = (Restricted::of(&a[0]), text(a, 1));
        this.check(it, "access", &key)?;
        if this.constants.borrow().contains_key(&key) {
            return Err(it.error(READ_ONLY));
        }
        this.values.borrow_mut().insert(key, arg(a, 2));
        result::list(Vec::new())
    };
    "exifx::RestrictedHash::EXISTS" ("this, key") |_, a, _| {
        result::boolean(Restricted::of(&a[0]).values.borrow().contains_key(&text(a, 1)))
    };
    "exifx::RestrictedHash::DELETE" ("this, key") |it, a, _| {
        let (this, key) = (Restricted::of(&a[0]), text(a, 1));
        this.check(it, "delete", &key)?;
        result::value(this.delete(it, &key)?)
    };
    "exifx::RestrictedHash::CLEAR" ("this") |it, a, _| {
        let this = Restricted::of(&a[0]);
        for key in keys(&this.values) {
            this.delete(it, &key)?;
        }
        result::list(Vec::new())
    };
    "exifx::RestrictedHash::FIRSTKEY" ("this") |_, a, _| {
        result::value(Restricted::of(&a[0]).key_at(0))
    };
    "exifx::RestrictedHash::NEXTKEY" ("this, last") |_, a, _| {
        let this = Restricted::of(&a[0]);
        let last = this.values.borrow().get_index_of(&text(a, 1));
        result::value(last.map_or(Sv::Undef, |i| this.key_at(i + 1)))
    };
    "exifx::RestrictedHash::SCALAR" ("this") |_, a, _| {
        result::value(Restricted::of(&a[0]).values.borrow().len() as i64)
    };

    // the functions that are written in C in Perl, or that change flags of values there
    "Hash::Util::_restrict" ("hash, flag") |it, a, _| {
        let hash = hash(it, &a[0])?;
        match (Restricted::find(&hash), a[1].truthy()) {
            (None, true) => Restricted::add(&hash),
            (Some(this), false) => {
                Var::set_tied(&hash, None);
                *hash.borrow_mut() = this.values.take();
            }
            _ => {}
        }
        result::list(Vec::new())
    };
    "Hash::Util::_is_restricted" ("hash") |it, a, _| {
        let hash = hash(it, &a[0])?;
        result::boolean(Restricted::find(&hash).is_some())
    };
    // (values of other hashes can always be changed here)
    "Hash::Util::_restrict_value" ("hash, key, flag") |it, a, _| {
        let hash = hash(it, &a[0])?;
        let Some(this) = Restricted::find(&hash) else { return result::list(Vec::new()) };
        let key = text(a, 1);
        this.check(it, "access", &key)?;
        this.values.borrow_mut().entry(key.clone()).or_default();
        if a[2].truthy() {
            this.constants.borrow_mut().insert(key, Sv::Int(1));
        } else {
            this.constants.borrow_mut().shift_remove(&key);
        }
        result::list(Vec::new())
    };
    "Hash::Util::_clear_placeholders" ("hash") |it, a, _| {
        let hash = hash(it, &a[0])?;
        if let Some(this) = Restricted::find(&hash) {
            let values = this.values.borrow().keys().map(|k| (k.clone(), Sv::Int(1))).collect();
            *this.allowed.borrow_mut() = values;
        }
        result::list(Vec::new())
    };
    "Hash::Util::hidden_ref_keys" ("hash") |it, a, _| {
        let hash = hash(it, &a[0])?;
        result::list(Restricted::find(&hash).map_or(Vec::new(), |this| this.hidden()))
    };
    "Hash::Util::legal_ref_keys" ("hash") |it, a, _| {
        let hash = hash(it, &a[0])?;
        let Some(this) = Restricted::find(&hash) else {
            return result::list(keys(&hash).into_iter().map(Sv::Str).collect());
        };
        let values = keys(&this.values).into_iter().map(Sv::Str);
        result::list(values.chain(this.hidden()).collect())
    };
}

/// The content of a restricted hash: its values, the keys that are allowed, and those whose value can't be changed.
struct Restricted {
    values: HashRef,
    allowed: HashRef,
    constants: HashRef,
}

pub fn is_restricted(hash: &HashRef) -> bool {
    Restricted::find(hash).is_some()
}

/// The values of a hash, also if it is restricted.
pub fn content(hash: &HashRef) -> HashRef {
    Restricted::find(hash).map_or_else(|| hash.clone(), |this| this.values)
}

impl Restricted {
    /// The object to which a hash is tied.
    fn of(object: &Sv) -> Restricted {
        let list = object.as_list();
        let hash = |i: usize| match list.as_ref().and_then(|l| l.get(i)) {
            Some(Sv::Hash(h)) => h.clone(),
            _ => Rc::default(),
        };
        Restricted { values: hash(0), allowed: hash(1), constants: hash(2) }
    }

    fn find(hash: &HashRef) -> Option<Restricted> {
        hash.tied().filter(|o| objects::class_of(o).is_some_and(|c| c == CLASS)).map(|o| Restricted::of(&o))
    }

    fn add(hash: &HashRef) {
        let values = hash.take();
        let allowed = values.keys().map(|k| (k.clone(), Sv::Int(1))).collect();
        let object = Sv::list(vec![Sv::hash(values), Sv::hash(allowed), Sv::hash(Default::default())]);
        objects::bless(&object, CLASS.into());
        Var::set_tied(hash, Some(object));
    }

    fn check(&self, it: &Interp, how: &str, key: &PStr) -> R<()> {
        if self.allowed.borrow().contains_key(key) {
            return Ok(());
        }
        let place = if how == "delete" { "from" } else { "in" };
        Err(it.error(pcat!["Attempt to ", how, " disallowed key '", key, "' ", place, " a restricted hash"]))
    }

    /// Remove a value. Its key is still allowed.
    fn delete(&self, it: &Interp, key: &PStr) -> R<Sv> {
        if self.constants.borrow().contains_key(key) {
            return Err(it.error(pcat!["Attempt to delete readonly key '", key, "' from a restricted hash"]));
        }
        Ok(self.values.borrow_mut().shift_remove(key).unwrap_or_default())
    }

    /// The keys that are allowed, but don't exist.
    fn hidden(&self) -> Vec<Sv> {
        let values = self.values.borrow();
        self.allowed.borrow().keys().filter(|k| !values.contains_key(*k)).cloned().map(Sv::Str).collect()
    }

    fn key_at(&self, i: usize) -> Sv {
        self.values.borrow().get_index(i).map_or(Sv::Undef, |(k, _)| Sv::Str(k.clone()))
    }
}

fn keys(hash: &HashRef) -> Vec<PStr> {
    hash.borrow().keys().cloned().collect()
}

fn hash(it: &Interp, v: &Sv) -> R<HashRef> {
    match v {
        Sv::Hash(h) => Ok(h.clone()),
        _ => Err(it.error("First argument is not a HASH reference")),
    }
}
