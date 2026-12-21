// SPDX-License-Identifier: GPL-3.0-or-later
//! Symbol tables as hashes: `%Foo::` is tied to an object with these methods. Its keys are the names in the package
//! `Foo`, and its values the entries for them (`*Foo::name`).

use super::text;
use crate::perl::eval::PerlSub;
use crate::perl::interp::{result, Interp, R};
use crate::perl::symtab::SymbolTable;
use crate::perl::{CodeRef, PStr, Sv};

library! {
    "exifx::SymbolTable::FETCH" ("this, name") |_, a, _| {
        result::value(table(a).find(&text(a, 1)).map_or(Sv::Undef, Sv::Glob))
    };
    "exifx::SymbolTable::STORE" ("this, name, value") |it, a, _| {
        store(it, &table(a), &text(a, 1), &a[2])?;
        result::list(Vec::new())
    };
    "exifx::SymbolTable::EXISTS" ("this, name") |_, a, _| {
        result::boolean(table(a).find(&text(a, 1)).is_some())
    };
    "exifx::SymbolTable::DELETE" ("this, name") |_, a, _| {
        result::value(table(a).remove(&text(a, 1)).map_or(Sv::Undef, Sv::Glob))
    };
    "exifx::SymbolTable::CLEAR" ("this") |_, a, _| {
        let table = table(a);
        for name in table.names() {
            table.remove(&name);
        }
        result::list(Vec::new())
    };
    "exifx::SymbolTable::FIRSTKEY" ("this") |_, a, _| {
        result::value(table(a).names().into_iter().next().map_or(Sv::Undef, Sv::Str))
    };
    "exifx::SymbolTable::NEXTKEY" ("this, last") |_, a, _| {
        // (the names are sorted)
        let last = text(a, 1);
        result::value(table(a).names().into_iter().find(|n| *n > last).map_or(Sv::Undef, Sv::Str))
    };
    "exifx::SymbolTable::SCALAR" ("this") |_, a, _| result::value(table(a).names().len() as i64);
}

/// The symbol table for an object, which is a reference to the name of the package.
fn table(a: &[Sv]) -> SymbolTable {
    let name = match a.first() {
        Some(Sv::Ref(name)) => name.borrow().to_pstr(),
        _ => PStr::EMPTY,
    };
    SymbolTable::new(name)
}

/// `$Foo::{name} = $value`
fn store(it: &mut Interp, table: &SymbolTable, name: &PStr, value: &Sv) -> R<()> {
    if let Sv::Glob(other) = value {
        table.replace(name, other);
        return Ok(());
    }
    let glob = table.create(name);
    match value {
        // (instead of an entry, this can be the value of a constant)
        Sv::Ref(v) => {
            let constant = PerlSub::constant(glob.name.clone(), vec![v.borrow().clone()]);
            glob.set_code(Some(CodeRef::Perl(constant)));
        }
        Sv::Array(list) => {
            let constant = PerlSub::constant(glob.name.clone(), list.borrow().clone());
            glob.set_code(Some(CodeRef::Perl(constant)));
        }
        // (or a prototype)
        Sv::Str(_) | Sv::Int(_) | Sv::Undef => {}
        v => it.assign_glob(&glob, v)?,
    }
    Ok(())
}
