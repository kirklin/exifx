// SPDX-License-Identifier: GPL-3.0-or-later
//! Parser for Perl code.
//!
//! What a character means in Perl depends on whether an operand or an operator is
//! expected, and on which subroutines have been declared, so there is no separate
//! tokenizer: this is a recursive descent parser that works directly on the source.
//!
//! The parts are `lex` (white space, names, quotes, numbers), `strings` (variables in
//! strings and patterns), `expr` (expressions) and `stmt` (statements and declarations).
//! This file has the state of the parser and the rules for finding variables.

mod expr;
mod lex;
mod stmt;
mod strings;

use super::ast::{Array, Block, Body, Expr, Hash, Slot, Special};
use super::eval::PerlSub;
use super::symtab::{self, Glob, Sigil};
use super::{PStr, Sv};
use crate::data::Node;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The parts of `use strict` that are in effect.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Strict {
    pub refs: bool,
    pub vars: bool,
    pub subs: bool,
}

impl Strict {
    pub const ALL: Strict = Strict { refs: true, vars: true, subs: true };
}

/// Error message, complete with position and line feed.
#[derive(Debug)]
pub struct ParseError(Vec<u8>);

type Result<T> = std::result::Result<T, Box<ParseError>>;

/// A variable that isn't declared by the code itself.
pub struct FreeVar {
    pub sigil: Sigil,
    pub name: PStr,
    pub slot: Slot,
    pub line: u32,
}

/// Runs code while the source is being parsed (`BEGIN` blocks and `use`), and returns its list.
pub type RunEarly<'a> = dyn FnMut(&Rc<PerlSub>) -> std::result::Result<Vec<Sv>, PStr> + 'a;

/// Where names are looked up that aren't declared as lexical variables.
enum Scope {
    /// In an expression: the values are provided when it is run.
    Caller(Vec<FreeVar>),
    /// In a subroutine of an ExifTool module: among the static data of this file.
    Module(String),
    /// In the current package.
    Package,
}

/// How a variable is reached.
#[derive(Clone)]
enum Var {
    Slot(Slot),
    Pkg(Rc<Glob>),
}

struct Name {
    /// (with sigil)
    name: PStr,
    var: Var,
}

/// A subroutine (or file, or string) that is being parsed.
#[derive(Default)]
struct Unit {
    /// Variables that are visible, in the order of their declaration.
    names: Vec<Name>,
    /// Variables declared in the current statement, which aren't visible yet.
    pending: Vec<Name>,
    /// Number of names at the start of each open block.
    blocks: Vec<usize>,
    slots: Slot,
    /// Name of the variable in each slot.
    slot_names: Vec<PStr>,
    captures: Vec<(Slot, Slot)>,
    early: Vec<(Slot, Sv)>,
    statics: Vec<(Slot, Sv)>,
}

impl Unit {
    fn new_slot(&mut self, name: PStr) -> Slot {
        self.slot_names.resize(self.slots as usize, PStr::EMPTY);
        self.slot_names.push(name);
        self.slots += 1;
        self.slots - 1
    }
}

/// The result of parsing.
pub struct Parsed {
    pub body: Rc<Body>,
    pub free: Vec<FreeVar>,
    /// The code uses `eval` with a string, which may refer to any variable.
    pub evals: bool,
    /// Warnings that are issued whenever the code is evaluated.
    pub warnings: Vec<PStr>,
}

pub struct Parser<'a> {
    src: PStr,
    pos: usize,
    /// A position with known line number.
    line_at: Cell<(usize, u32)>,
    file: Rc<str>,
    package: Rc<str>,
    strict: Strict,
    /// False after `no warnings`.
    warn: bool,
    warnings: Vec<PStr>,
    scope: Scope,
    units: Vec<Unit>,
    /// The unit of the source itself. Units before it belong to code that is running.
    base: usize,
    /// Bodies of here-documents: they start after the line feed at the first position, and
    /// end at the second one.
    heredocs: Vec<(usize, usize)>,
    /// Start of the previous and the current token, for messages.
    tokens: [usize; 2],
    /// The source is the contents of a string or pattern.
    in_string: bool,
    /// The current position is directly within a string or pattern, not in a subscript.
    within: strings::Within,
    evals: bool,
    run_early: Option<&'a mut RunEarly<'a>>,
    /// Messages of errors after which parsing continued.
    errors: Vec<u8>,
    limit: super::stack::Limit,
}

/// Source code, and what is known about its surroundings.
pub struct Source<'a> {
    pub src: PStr,
    pub file: Rc<str>,
    pub package: Rc<str>,
    pub strict: Strict,
    pub run_early: Option<&'a mut RunEarly<'a>>,
}

impl<'a> Source<'a> {
    fn parser(self, scope: Scope) -> Parser<'a> {
        Parser {
            src: self.src,
            pos: 0,
            line_at: Cell::new((0, 1)),
            file: self.file,
            package: self.package,
            strict: self.strict,
            warn: true,
            warnings: Vec::new(),
            scope,
            units: vec![Unit { blocks: vec![0], ..Unit::default() }],
            base: 0,
            heredocs: Vec::new(),
            tokens: [0, 0],
            in_string: false,
            within: strings::Within::Code,
            evals: false,
            run_early: self.run_early,
            errors: Vec::new(),
            limit: super::stack::Limit::new(),
        }
    }

    /// Parse an expression whose variables are provided by the caller.
    pub fn parse_expression(self) -> std::result::Result<Parsed, PStr> {
        self.parser(Scope::Caller(Vec::new())).program()
    }

    /// Parse a file.
    pub fn parse_file(self) -> std::result::Result<Parsed, PStr> {
        self.parser(Scope::Package).program()
    }

    /// Parse the code of an anonymous subroutine in an ExifTool module, which has the given name
    /// in the static data ("Canon.pm").
    pub fn parse_module_sub(self, module: &str) -> std::result::Result<Parsed, PStr> {
        self.parser(Scope::Module(module.to_string())).program()
    }

    /// Parse a string for `eval`. The lexical variables of the running code are taken from the
    /// given slots of its pad. Others are looked up in the package, or by the caller if
    /// `outer` is set.
    pub fn parse_nested(
        self,
        names: &[(PStr, Slot)],
        pad: &[Sv],
        outer: bool,
    ) -> std::result::Result<Parsed, PStr> {
        let mut p = self.parser(if outer { Scope::Caller(Vec::new()) } else { Scope::Package });
        let unit = Unit {
            names: names.iter().map(|(n, s)| Name { name: n.clone(), var: Var::Slot(*s) }).collect(),
            early: names.iter().map(|(_, s)| (*s, pad.get(*s as usize).cloned().unwrap_or_default())).collect(),
            slots: pad.len() as Slot,
            slot_names: (0..pad.len() as Slot)
                .map(|i| names.iter().find(|(_, s)| *s == i).map(|(n, _)| n.clone()).unwrap_or_default())
                .collect(),
            ..Unit::default()
        };
        p.units.insert(0, unit);
        p.base = 1;
        p.program()
    }
}

impl Parser<'_> {
    fn program(mut self) -> std::result::Result<Parsed, PStr> {
        let r = self.statements(true);
        let block = match r {
            Ok(b) if self.errors.is_empty() => b,
            Ok(_) => return Err(std::mem::take(&mut self.errors).into()),
            Err(e) => {
                self.errors.extend_from_slice(&e.0);
                return Err(std::mem::take(&mut self.errors).into());
            }
        };
        let body = self.finish_unit(block, PStr::EMPTY, None);
        let free = match &mut self.scope {
            Scope::Caller(f) => std::mem::take(f),
            _ => Vec::new(),
        };
        Ok(Parsed { body: Rc::new(body), free, evals: self.evals, warnings: std::mem::take(&mut self.warnings) })
    }

    /// Make the code of the innermost unit.
    fn finish_unit(&mut self, block: Block, name: PStr, proto: Option<PStr>) -> Body {
        let unit = self.units.pop().unwrap_or_default();
        Body {
            block,
            slots: unit.slots as usize,
            names: unit.slot_names,
            captures: unit.captures,
            early: RefCell::new(unit.early),
            statics: unit.statics,
            file: self.file.clone(),
            package: self.package.clone(),
            name,
            proto,
            strict: self.strict.refs,
            warn: self.warn,
        }
    }

    // ---- variables ---------------------------------------------------------------

    fn unit(&mut self) -> &mut Unit {
        // (there is always at least one)
        self.units.last_mut().expect("no code is being parsed")
    }

    /// Declare a lexical variable (`my`). It can be used after the current statement.
    fn declare(&mut self, sigil: Sigil, name: &[u8]) -> Slot {
        let full = with_sigil(sigil, name);
        self.check_masked(&full, "my");
        let unit = self.unit();
        let slot = unit.new_slot(full.clone());
        unit.pending.push(Name { name: full, var: Var::Slot(slot) });
        slot
    }

    /// Warn if a variable hides another one in the same scope.
    fn check_masked(&mut self, full: &PStr, how: &str) {
        let unit = self.unit();
        let start = unit.blocks.last().copied().unwrap_or(0);
        let old = unit.names.get(start..).unwrap_or(&[]).iter().rev().find(|n| n.name == *full);
        let place = if unit.pending.iter().any(|n| n.name == *full) {
            "statement"
        } else if old.is_some_and(|n| matches!(n.var, Var::Slot(_)) || how == "my") {
            "scope"
        } else {
            return;
        };
        self.warning(format!("\"{how}\" variable {full} masks earlier declaration in same {place}"));
    }

    /// Make a package variable visible by its short name (`our`).
    fn declare_our(&mut self, sigil: Sigil, name: &[u8]) -> Rc<Glob> {
        let g = symtab::glob(&self.qualify(name));
        self.unit().pending.push(Name { name: with_sigil(sigil, name), var: Var::Pkg(g.clone()) });
        g
    }

    /// Make the variables that were declared in the last statement visible.
    fn introduce(&mut self) {
        let unit = self.unit();
        if !unit.pending.is_empty() {
            let new = std::mem::take(&mut unit.pending);
            unit.names.extend(new);
        }
    }

    fn open_block(&mut self) {
        self.introduce();
        let unit = self.unit();
        unit.blocks.push(unit.names.len());
    }

    fn close_block(&mut self) {
        let unit = self.unit();
        unit.pending.clear();
        if let Some(n) = unit.blocks.pop() {
            unit.names.truncate(n);
        }
    }

    /// Slot in the current unit for a variable in the given slot of an outer one.
    fn capture(&mut self, from: usize, mut slot: Slot) -> Slot {
        let name = self.units[from].slot_names.get(slot as usize).cloned().unwrap_or_default();
        for unit in &mut self.units[from + 1..] {
            slot = match unit.captures.iter().find(|(outer, _)| *outer == slot) {
                Some((_, inner)) => *inner,
                None => {
                    let inner = unit.new_slot(name.clone());
                    unit.captures.push((slot, inner));
                    inner
                }
            };
        }
        slot
    }

    /// The variable in a slot, as it exists before the code runs. This is what named
    /// subroutines refer to.
    fn early_variable(&mut self, unit: usize, slot: Slot, sigil: Option<Sigil>) -> Sv {
        let captured = self.units[unit].captures.iter().find(|(_, inner)| *inner == slot).map(|c| c.0);
        if let (Some(outer), 1..) = (captured, unit) {
            return self.early_variable(unit - 1, outer, sigil);
        }
        let u = &mut self.units[unit];
        let sigil = sigil.or_else(|| u.names.iter().find_map(|n| match n.var {
            Var::Slot(s) if s == slot => Sigil::of(n.name.first().copied()),
            _ => None,
        }));
        if let Some((_, v)) = u.early.iter().find(|(s, v)| *s == slot && v.is_defined()) {
            return v.clone();
        }
        let v = new_variable(sigil.unwrap_or(Sigil::Scalar));
        u.early.retain(|(s, _)| *s != slot);
        u.early.push((slot, v.clone()));
        v
    }

    /// Find a variable by its name without sigil.
    fn variable(&mut self, sigil: Sigil, name: &[u8]) -> Var {
        if let Some(full) = qualified(name) {
            return Var::Pkg(symtab::glob(&full));
        }
        let full = with_sigil(sigil, name);
        for (i, unit) in self.units.iter().enumerate().rev() {
            if let Some(n) = unit.names.iter().rev().find(|n| n.name == full) {
                return match n.var.clone() {
                    Var::Slot(s) => Var::Slot(self.capture(i, s)),
                    pkg => pkg,
                };
            }
        }
        let line = self.line();
        // sort uses the variables of the package
        let sort_var = sigil == Sigil::Scalar && matches!(name, b"a" | b"b");
        match &mut self.scope {
            _ if sort_var => {}
            Scope::Caller(free) => {
                let slot = match free.iter().find(|f| f.sigil == sigil && f.name == name) {
                    Some(f) => f.slot,
                    None => {
                        let slot = self.units[self.base].new_slot(full);
                        free.push(FreeVar { sigil, name: name.into(), slot, line });
                        slot
                    }
                };
                return Var::Slot(self.capture(self.base, slot));
            }
            Scope::Module(file) => {
                let text = String::from_utf8_lossy(name);
                let lexical = format!("{file}/{text}");
                let root = if sigil == Sigil::Hash { lexical.clone() } else { format!("{}{lexical}", sigil.char()) };
                let g = symtab::glob(&self.qualify(name));
                if Node::root(&root).is_none() && g.is_declared(sigil) {
                    return Var::Pkg(g);
                }
                return Var::Pkg(symtab::glob(lexical.as_bytes()));
            }
            Scope::Package => {}
        }
        let g = symtab::glob(&self.qualify(name));
        if self.strict.vars && !sort_var && !g.is_declared(sigil) {
            self.undeclared(sigil, name, line);
        }
        Var::Pkg(g)
    }

    fn undeclared(&mut self, sigil: Sigil, name: &[u8], line: u32) {
        self.errors.extend(undeclared_message(sigil, name, &self.file, line).as_bytes());
    }

    /// Full name of a variable or subroutine in the current package.
    fn qualify(&self, name: &[u8]) -> PStr {
        match qualified(name) {
            Some(full) => full,
            None => [self.package.as_bytes(), b"::", name].concat().into(),
        }
    }

    /// `$name`
    fn scalar(&mut self, name: &[u8]) -> Expr {
        match name {
            b"_" => return Expr::Topic,
            b"&" => return Expr::Special(Special::Match),
            b"`" => return Expr::Special(Special::Before),
            b"'" => return Expr::Special(Special::After),
            b"+" => return Expr::Special(Special::LastGroup),
            b"!" => return Expr::Special(Special::Errno),
            [b'1'..=b'9', ..] => {
                let n = std::str::from_utf8(name).ok().and_then(|s| s.parse().ok());
                return Expr::Group(n.unwrap_or(usize::MAX));
            }
            _ => {}
        }
        match self.variable(Sigil::Scalar, name) {
            Var::Slot(s) => Expr::Lex(s),
            Var::Pkg(g) if g.name == "main::_" => Expr::Topic,
            Var::Pkg(g) => Expr::Pkg(g),
        }
    }

    /// The array of `@name` and `$name[0]`.
    fn array(&mut self, name: &[u8]) -> Array {
        match name {
            b"_" => return Array::Args,
            b"-" => return Array::Starts,
            b"+" => return Array::Ends,
            _ => {}
        }
        match self.variable(Sigil::Array, name) {
            Var::Slot(s) => Array::Lex(s),
            Var::Pkg(g) => Array::Pkg(g),
        }
    }

    /// The hash of `%name` and `$name{key}`.
    fn hash(&mut self, name: &[u8]) -> Hash {
        if name == b"+" {
            return Hash::Groups;
        }
        match self.variable(Sigil::Hash, name) {
            Var::Slot(s) => Hash::Lex(s),
            Var::Pkg(g) => Hash::Pkg(g),
        }
    }

    /// All lexical variables that are visible at this place, for `eval` with a string.
    fn visible(&mut self) -> Vec<(PStr, Slot)> {
        let mut found: Vec<(PStr, usize, Slot)> = Vec::new();
        for (i, unit) in self.units.iter().enumerate().rev() {
            for n in unit.names.iter().rev() {
                if let Var::Slot(s) = n.var {
                    if !found.iter().any(|(k, ..)| *k == n.name) {
                        found.push((n.name.clone(), i, s));
                    }
                }
            }
        }
        found.into_iter().map(|(n, i, s)| (n, self.capture(i, s))).collect()
    }
}

/// Message for a variable that isn't declared although `use strict` is in effect.
pub fn undeclared_message(sigil: Sigil, name: &[u8], file: &str, line: u32) -> String {
    let var = format!("{}{}", sigil.char(), String::from_utf8_lossy(name));
    format!(
        "Global symbol \"{var}\" requires explicit package name (did you forget to declare \"my {var}\"?) at \
         {file} line {line}.\n"
    )
}

/// A new, empty variable, as it is stored in a pad.
pub fn new_variable(sigil: Sigil) -> Sv {
    match sigil {
        Sigil::Scalar => Sv::new_ref(Sv::Undef),
        Sigil::Array => Sv::list(Vec::new()),
        Sigil::Hash => Sv::hash(super::Hv::new()),
    }
}

/// Does an expression denote an array or hash as a whole?
pub fn is_container(e: &Expr) -> bool {
    matches!(e, Expr::Array(_) | Expr::Hash(_))
}

fn with_sigil(sigil: Sigil, name: &[u8]) -> PStr {
    [&[sigil.char() as u8], name].concat().into()
}

/// The full name if a name contains a package, or if it always belongs to `main`.
fn qualified(name: &[u8]) -> Option<PStr> {
    let start = match name.first() {
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' || *c == b':' => name,
        // special variables
        _ => return Some([b"main::", name].concat().into()),
    };
    if matches!(start, b"_" | b"ENV" | b"INC" | b"ARGV" | b"ARGVOUT" | b"SIG" | b"STDIN" | b"STDOUT" | b"STDERR") {
        return Some([b"main::", name].concat().into());
    }
    if !name.windows(2).any(|w| w == b"::") {
        return None;
    }
    let name = match name.strip_prefix(b"::") {
        Some(rest) => [b"main::", rest].concat(),
        None => name.to_vec(),
    };
    Some(match name.strip_prefix(b"main::") {
        Some(rest) if rest.windows(2).any(|w| w == b"::") => rest.into(),
        _ => name.into(),
    })
}
