// SPDX-License-Identifier: GPL-3.0-or-later
//! Interpreter for the Perl expressions in tag tables, on the command line (`-if`,
//! `-p`, `-api Filter`...) and in configuration files.

use super::{HashRef, Hv, PStr, Sv};
use crate::engine::ExifTool;
use std::rc::Rc;

/// Compiled code.
pub struct Program {
    pub src: PStr,
}

/// A subroutine defined by Perl source.
pub struct PerlSub {
    name: String,
}

impl PerlSub {
    /// Anonymous subroutine from the static data: "File.pm:sub { ... }". Names are
    /// looked up in the package of the file, and among its lexical variables.
    pub fn from_source(src: &'static [u8]) -> Rc<PerlSub> {
        let _ = src;
        Rc::new(PerlSub { name: String::new() }) // TODO(port)
    }

    /// Full name, or "" if it has none.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Variables that are visible to an expression, by their name without sigil.
#[derive(Default)]
pub struct Vars {
    scalars: Vec<(&'static str, Sv)>,
    lists: Vec<(&'static str, Vec<Sv>)>,
    hashes: Vec<(&'static str, HashRef)>,
}

impl Vars {
    pub fn new() -> Vars {
        Vars::default()
    }

    /// Only `$val`.
    pub fn val(v: impl Into<Sv>) -> Vars {
        let mut vars = Vars::new();
        vars.set("val", v);
        vars
    }

    /// Set `$name`.
    pub fn set(&mut self, name: &'static str, v: impl Into<Sv>) {
        let v = v.into();
        match self.scalars.iter_mut().find(|(k, _)| *k == name) {
            Some((_, old)) => *old = v,
            None => self.scalars.push((name, v)),
        }
    }

    /// Set `$name` to a reference to a value (`$valPt`, `$dataPt`).
    pub fn set_ref(&mut self, name: &'static str, v: Sv) {
        self.set(name, Sv::new_ref(v));
    }

    /// The value of `$name`, which the expression may have changed.
    pub fn get(&self, name: &str) -> Sv {
        self.scalars.iter().find(|(k, _)| *k == name).map_or(Sv::Undef, |(_, v)| v.clone())
    }

    /// Set `@name`.
    pub fn set_list(&mut self, name: &'static str, v: Vec<Sv>) {
        match self.lists.iter_mut().find(|(k, _)| *k == name) {
            Some((_, old)) => *old = v,
            None => self.lists.push((name, v)),
        }
    }

    /// Set `$name[$i]`.
    pub fn set_item(&mut self, name: &'static str, i: usize, v: Sv) {
        if !self.lists.iter().any(|(k, _)| *k == name) {
            self.lists.push((name, Vec::new()));
        }
        if let Some((_, l)) = self.lists.iter_mut().find(|(k, _)| *k == name) {
            if l.len() <= i {
                l.resize(i + 1, Sv::Undef);
            }
            l[i] = v;
        }
    }

    /// The items of `@name`.
    pub fn list(&self, name: &str) -> &[Sv] {
        self.lists.iter().find(|(k, _)| *k == name).map_or(&[], |(_, l)| l)
    }

    /// Set `%name`.
    pub fn set_hash(&mut self, name: &'static str, h: Hv) {
        let h = Rc::new(std::cell::RefCell::new(h));
        match self.hashes.iter_mut().find(|(k, _)| *k == name) {
            Some((_, old)) => *old = h,
            None => self.hashes.push((name, h)),
        }
    }
}

/// Compile the source of an expression.
pub fn compile(src: &[u8]) -> Result<Rc<Program>, PStr> {
    Ok(Rc::new(Program { src: src.into() })) // TODO(port)
}

/// Same as [`compile`], keeping compiled code for later calls.
pub fn compile_cached(src: &PStr) -> Result<Rc<Program>, PStr> {
    compile(src) // TODO(port)
}

/// Run code in scalar context. An error (`die`) is returned as `Err`.
pub fn run(et: &mut ExifTool, prog: &Program, vars: &mut Vars) -> Result<Sv, PStr> {
    let _ = (et, prog, vars);
    Ok(Sv::Undef) // TODO(port)
}

/// Run code in list context.
pub fn run_list(et: &mut ExifTool, prog: &Program, vars: &mut Vars) -> Result<Vec<Sv>, PStr> {
    run(et, prog, vars).map(|v| vec![v]) // TODO(port)
}

/// Call a subroutine in scalar context. Changes to the elements of `@_` are visible to
/// the caller.
pub fn call_sub(et: &mut ExifTool, sub: &Rc<PerlSub>, args: &mut [Sv]) -> Result<Sv, PStr> {
    let _ = (et, sub, args);
    Ok(Sv::Undef) // TODO(port)
}

/// Call a subroutine in list context.
pub fn call_sub_list(et: &mut ExifTool, sub: &Rc<PerlSub>, args: &mut [Sv]) -> Result<Vec<Sv>, PStr> {
    call_sub(et, sub, args).map(|v| vec![v]) // TODO(port)
}

/// Run a configuration file. Its package variables and subroutines remain defined.
pub fn run_file(et: &mut ExifTool, name: &str, src: &[u8]) -> Result<Sv, PStr> {
    let _ = (et, name, src);
    Ok(Sv::Undef) // TODO(port)
}

/// A package hash assigned by Perl code, by its full name.
pub fn package_hash(name: &str) -> Option<Sv> {
    let _ = name;
    None // TODO(port)
}

/// A named subroutine defined by Perl code, by its full name.
pub fn find_perl_sub(name: &str) -> Option<Rc<PerlSub>> {
    let _ = name;
    None // TODO(port)
}
