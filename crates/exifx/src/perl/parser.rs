// SPDX-License-Identifier: GPL-3.0-or-later
//! Parser for Perl code.
//!
//! What a character means in Perl depends on whether an operand or an operator is
//! expected, and on which subroutines have been declared, so there is no separate
//! tokenizer: this is a recursive descent parser that works directly on the source.
//!
//! The parts are `lex` (white space, names, quotes, numbers), `strings` (variables in
//! strings and patterns), `expr` (expressions), `stmt` (statements and declarations) and
//! `void` (warnings about values that aren't used).
//! This file has the state of the parser and the rules for finding variables.

mod expr;
mod features;
mod formats;
mod grammar;
mod lex;
mod recovery;
mod stmt;
mod strings;
mod tokens;
mod void;

use super::ast::{Array, Block, Body, EvalStr, Expr, Hash, Slot, Special, StmtOp};
use super::eval::PerlSub;
use super::features::{Feature, Features};
use super::interp::Want;
use super::symtab::{self, Glob, Sigil};
use super::warnings::{self, Warnings};
use super::{modules, PStr, Sv};
use crate::data::Node;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The parts of `use strict` that are in effect.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Strict {
    pub refs: bool,
    pub vars: bool,
    pub subs: bool,
    /// The parts named in `use strict` or `no strict`, in the same order. `use VERSION` doesn't change these.
    pub is_set: (bool, bool, bool),
}

impl Strict {
    pub const ALL: Strict = Strict { refs: true, vars: true, subs: true, is_set: (true, true, true) };

    /// The bits of `$^H` for each part: is it in effect, and has code said so?
    const REFS: (u32, u32) = (0x2, 0x20);
    const SUBS: (u32, u32) = (0x200, 0x40);
    const VARS: (u32, u32) = (0x400, 0x80);

    fn from_hints(hints: u32) -> Strict {
        let has = |bit| hints & bit != 0;
        Strict {
            refs: has(Strict::REFS.0),
            vars: has(Strict::VARS.0),
            subs: has(Strict::SUBS.0),
            is_set: (has(Strict::REFS.1), has(Strict::VARS.1), has(Strict::SUBS.1)),
        }
    }

    /// Set the bits in `$^H`. (There is always one that says that this is a block.)
    fn change_hints(self, hints: u32) -> u32 {
        let bits = [
            (Strict::REFS.0, self.refs),
            (Strict::REFS.1, self.is_set.0),
            (Strict::VARS.0, self.vars),
            (Strict::VARS.1, self.is_set.1),
            (Strict::SUBS.0, self.subs),
            (Strict::SUBS.1, self.is_set.2),
        ];
        bits.iter().fold(hints | 0x100, |h, &(bit, on)| if on { h | bit } else { h & !bit })
    }

    /// `use VERSION`
    fn set_default(&mut self, on: bool) {
        let change = |part: &mut bool, is_set: bool| *part = if is_set { *part } else { on };
        change(&mut self.refs, self.is_set.0);
        change(&mut self.vars, self.is_set.1);
        change(&mut self.subs, self.is_set.2);
    }
}

/// An error that ends the parsing.
#[derive(Debug)]
struct ParseError {
    /// The message, complete with position and line feed.
    text: Vec<u8>,
    /// Perl gives up at once, and forgets the errors that it has found before.
    fatal: bool,
    /// Perl gives up at once, and this is the last error.
    is_last: bool,
}

impl ParseError {
    fn new(text: impl Into<Vec<u8>>) -> Box<ParseError> {
        Box::new(ParseError { text: text.into(), fatal: false, is_last: false })
    }

    fn fatal(text: impl Into<Vec<u8>>) -> Box<ParseError> {
        Box::new(ParseError { text: text.into(), fatal: true, is_last: false })
    }

    fn last(text: impl Into<Vec<u8>>) -> Box<ParseError> {
        Box::new(ParseError { text: text.into(), fatal: false, is_last: true })
    }
}

type Result<T> = std::result::Result<T, Box<ParseError>>;

/// What Perl has to say about code when it compiles it. All of it is repeated when the same code
/// is evaluated again.
pub enum Note {
    /// The code can't be run.
    Error(PStr),
    /// `global` warnings are issued only if `$^W` is set.
    Warning { text: PStr, global: bool },
    /// The use of a variable that isn't declared by the code itself, by its index in
    /// [`Parsed::free`]. This is an error if the caller doesn't know it either. Nothing is said
    /// about other things with the same name if it is `quiet`.
    Unknown { var: usize, line: u32, quiet: bool },
    /// An array in a string that may be meant as an e-mail address if the caller doesn't know it.
    Unintended { name: PStr, line: u32 },
    /// Perl gives up at the end of a string with subscripts if any note since the given one is an
    /// error.
    GiveUp { since: usize },
}

/// A variable that isn't declared by the code itself.
pub struct FreeVar {
    pub sigil: Sigil,
    pub name: PStr,
    pub slot: Slot,
}

/// Runs code while the source is being parsed (`BEGIN` blocks and `use`), and returns its list. The number is the
/// current line in the source.
pub type RunEarly<'a> = dyn FnMut(&Rc<PerlSub>, u32) -> std::result::Result<Vec<Sv>, PStr> + 'a;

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
    /// Slices with only one element: the text of the warning, and the line of the statement (0 until it
    /// is known).
    slices: Vec<(String, u32)>,
    /// How often `@_` is used, and how often only its values are needed.
    args_used: usize,
    args_copied: usize,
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
    /// The code (empty if it has errors).
    pub body: Rc<Body>,
    pub free: Vec<FreeVar>,
    /// The code uses `eval` with a string, which may refer to any variable.
    pub evals: bool,
    pub notes: Vec<Note>,
}

impl Parsed {
    /// The code, for callers that have no use for warnings.
    pub fn into_body(self) -> std::result::Result<Rc<Body>, PStr> {
        match errors(&self.notes) {
            Some(e) => Err(e),
            None => Ok(self.body),
        }
    }
}

/// The errors in the code, without those that depend on the caller.
pub fn errors(notes: &[Note]) -> Option<PStr> {
    let texts: Vec<&[u8]> = notes.iter().filter_map(|n| if let Note::Error(e) = n { Some(&e[..]) } else { None }).collect();
    (!texts.is_empty()).then(|| texts.concat().into())
}

/// The message if Perl doesn't look at the rest of the code after an error.
pub fn given_up_message(file: &str) -> String {
    format!("Execution of {file} aborted due to compilation errors.\n")
}

pub struct Parser<'a> {
    src: PStr,
    pos: usize,
    /// A position with known line number.
    line_at: Cell<(usize, u32)>,
    /// See [`Parser::note_line`].
    statement_line: u32,
    file: Rc<str>,
    package: Rc<str>,
    strict: Strict,
    /// Was "strict vars" in effect at the start?
    first_strict: bool,
    warnings: Warnings,
    features: Features,
    notes: Vec<Note>,
    scope: Scope,
    units: Vec<Unit>,
    /// The unit of the source itself. Units before it belong to code that is running.
    base: usize,
    /// Bodies of here-documents: they start after the line feed at the first position, and
    /// end at the second one.
    heredocs: Vec<(usize, usize)>,
    /// Start of the previous and the current token, for messages.
    tokens: [usize; 2],
    /// Number of open square and curly brackets.
    brackets: i32,
    /// Position after an operand, where only an operator is possible.
    operator_at: usize,
    /// First and last line of the last quoted text, and its delimiters.
    last_quoted: (u32, u32, u8, u8),
    /// The source is the contents of a string or pattern.
    in_string: bool,
    /// The quoted text is a pattern.
    in_pattern: bool,
    /// The source is a file, which Perl reads line by line.
    in_file: bool,
    /// How the value of the last statement is used.
    want: Want,
    /// The current position is directly within a string or pattern, not in a subscript.
    within: strings::Within,
    /// Is this the code of a replacement (`s/x/code/e`)?
    in_replacement: bool,
    /// The current string contains a subscript or a block.
    has_brackets: bool,
    /// The next word follows after `CORE::`, so it is the built-in function.
    is_core: bool,
    evals: bool,
    run_early: Option<&'a mut RunEarly<'a>>,
    /// Words without a meaning, and the lines of their statements (0 if it isn't complete).
    barewords: Vec<(PStr, u32)>,
    /// Blocks that run when all of the source has been read.
    unit_checks: Vec<Rc<PerlSub>>,
    /// Labels of the statement that has just been read.
    labels: Vec<PStr>,
    limit: super::stack::Limit,
}

/// Source code, and what is known about its surroundings.
pub struct Source<'a> {
    pub src: PStr,
    pub file: Rc<str>,
    pub package: Rc<str>,
    pub strict: Strict,
    pub warnings: Warnings,
    pub run_early: Option<&'a mut RunEarly<'a>>,
}

impl<'a> Source<'a> {
    fn parser(mut self, scope: Scope) -> Parser<'a> {
        self.warnings.set_hints(self.strict.change_hints(self.warnings.pragmas().hints));
        Parser {
            src: self.src,
            pos: 0,
            line_at: Cell::new((0, 1)),
            statement_line: u32::MAX,
            file: self.file,
            package: self.package,
            strict: self.strict,
            first_strict: self.strict.vars,
            warnings: self.warnings,
            features: Features::default(),
            notes: Vec::new(),
            scope,
            units: vec![Unit { blocks: vec![0], ..Unit::default() }],
            base: 0,
            heredocs: Vec::new(),
            tokens: lex::NO_TOKENS,
            brackets: 0,
            operator_at: usize::MAX,
            last_quoted: (0, 0, 0, 0),
            in_string: false,
            in_pattern: false,
            in_file: false,
            want: Want::List,
            within: strings::Within::Code,
            in_replacement: false,
            has_brackets: false,
            is_core: false,
            evals: false,
            run_early: self.run_early,
            barewords: Vec::new(),
            unit_checks: Vec::new(),
            labels: Vec::new(),
            limit: super::stack::Limit::new(),
        }
    }

    /// Parse an expression whose variables are provided by the caller. `scalar` is set if its
    /// value is used in scalar context.
    pub fn parse_expression(self, scalar: bool) -> Parsed {
        let mut parser = self.parser(Scope::Caller(Vec::new()));
        parser.want = if scalar { Want::Scalar } else { Want::List };
        parser.program()
    }

    /// Parse a file.
    pub fn parse_file(self, is_file: bool) -> Parsed {
        let mut parser = self.parser(Scope::Package);
        parser.in_file = is_file;
        parser.program()
    }

    /// Parse the code of an anonymous subroutine in an ExifTool module, which has the given name
    /// in the static data ("Canon.pm").
    pub fn parse_module_sub(self, module: &str) -> Parsed {
        self.parser(Scope::Module(module.to_string())).program()
    }

    /// Parse a string for `eval`. The lexical variables of the running code are taken from the
    /// given slots of its pad. Others are looked up in the package, or by the caller if
    /// `outer` is set. `want` says how the value of the last statement is used.
    pub fn parse_nested(self, eval: &EvalStr, pad: &[Sv], outer: bool, want: Want) -> Parsed {
        let mut p = self.parser(if outer { Scope::Caller(Vec::new()) } else { Scope::Package });
        let names = &eval.scope;
        let lexical = names.iter().map(|(n, s)| Name { name: n.clone(), var: Var::Slot(*s) });
        let ours = eval.ours.iter().map(|(n, g)| Name { name: n.clone(), var: Var::Pkg(g.clone()) });
        let unit = Unit {
            names: lexical.chain(ours).collect(),
            early: names.iter().map(|(_, s)| (*s, pad.get(*s as usize).cloned().unwrap_or_default())).collect(),
            slots: pad.len() as Slot,
            slot_names: (0..pad.len() as Slot)
                .map(|i| names.iter().find(|(_, s)| *s == i).map(|(n, _)| n.clone()).unwrap_or_default())
                .collect(),
            ..Unit::default()
        };
        p.units.insert(0, unit);
        p.features = eval.features;
        p.base = 1;
        p.want = want;
        p.program()
    }
}

/// The names that are known when an error has been found.
struct KnownNames<'a, 'b>(&'a Parser<'b>);

impl tokens::Names for KnownNames<'_, '_> {
    fn sub(&self, name: &[u8]) -> Option<Option<Vec<u8>>> {
        let known = self.0.known_sub(name);
        known.then(|| symtab::find(&self.0.qualify(name)).and_then(|g| g.code().prototype()).map(|p| p.to_vec()))
    }

    fn is_declared(&self, sigil: u8, name: &[u8]) -> bool {
        let sigil = Sigil::of(Some(sigil)).unwrap_or(Sigil::Scalar);
        symtab::find(&self.0.qualify(name)).is_some_and(|g| g.is_declared(sigil))
    }
}

impl Parser<'_> {
    fn program(mut self) -> Parsed {
        let mut block = Block::default();
        match self.statements(true) {
            Ok(b) => {
                match self.want {
                    Want::Scalar => self.check_scalar_block(&b),
                    Want::Void => self.check_last(&b),
                    Want::List => {}
                }
                block = b;
                self.report_barewords(0);
                if errors(&self.notes).is_none() {
                    while let Some(sub) = self.unit_checks.pop() {
                        if let Err(e) = self.run_now(&sub) {
                            self.notes.push(Note::Error(e.text.into()));
                        }
                    }
                }
            }
            Err(e) if e.is_last => self.notes.push(Note::Error(e.text.into())),
            Err(e) => {
                let fatal = match self.find_errors(&e) {
                    Some(fatal) => fatal,
                    None if e.fatal => Some(e.text),
                    None => {
                        self.notes.push(Note::Error(e.text.into()));
                        self.read_on().err().filter(|e| e.fatal).map(|e| e.text)
                    }
                };
                if let Some(text) = fatal {
                    self.notes.retain(|n| matches!(n, Note::Warning { .. }));
                    self.notes.push(Note::Error(text.into()));
                }
            }
        }
        // (variables of subroutines that haven't been completed belong to nobody)
        self.units.truncate(self.base + 1);
        let body = self.finish_unit(block, PStr::EMPTY, None);
        let free = match &mut self.scope {
            Scope::Caller(f) => std::mem::take(f),
            _ => Vec::new(),
        };
        Parsed { body: Rc::new(body), free, evals: self.evals, notes: std::mem::take(&mut self.notes) }
    }

    /// Have errors been found? (It isn't known yet whether the caller of an expression provides its variables.)
    fn has_errors(&self) -> bool {
        self.notes.iter().any(|n| match (n, &self.scope) {
            (Note::Error(_), _) => true,
            (Note::Unknown { var, .. }, Scope::Caller(free)) => {
                free.get(*var).is_some_and(|f| !super::eval::is_caller_variable(&f.name))
            }
            _ => false,
        })
    }

    /// Words without a meaning are errors under `use strict`. Perl finds them when a subroutine is complete. `first` is the
    /// number of words before it. Returns true if there are none.
    fn report_barewords(&mut self, first: usize) -> bool {
        let words = self.barewords.split_off(first.min(self.barewords.len()));
        let is_right = words.is_empty();
        for (name, line) in words {
            let msg = format!(
                "Bareword \"{name}\" not allowed while \"strict subs\" in use at {} line {line}.\n",
                self.file
            );
            self.notes.push(Note::Error(msg.into()));
        }
        is_right
    }

    /// Read the source again to find all errors that Perl finds. The result is the text of the last one if that is
    /// the only one that counts, or `None` if there are no errors for Perl's grammar.
    fn find_errors(&mut self, first: &ParseError) -> Option<Option<Vec<u8>>> {
        let is_syntax = |t: &[u8]| {
            let starts: [&[u8]; 6] = [
                b"syntax error",
                b"Missing right",
                b"Unmatched right",
                b"Can't find string",
                b"Bad name after",
                b"Format not",
            ];
            starts.iter().any(|s| t.starts_with(s))
        };
        let in_text = memchr::memmem::find(&first.text, b", within ").is_some();
        if in_text || self.features.has(Feature::Signatures) || first.fatal && !is_syntax(&first.text) {
            return None;
        }
        // (the caller knows other variables)
        let is_nested = matches!(self.scope, Scope::Caller(_));
        let outer = self.units.iter().take(self.base).flat_map(|u| u.names.iter().map(|n| n.name.to_vec()));
        let source = recovery::Code {
            text: &self.src,
            file: &self.file,
            by_line: self.in_file,
            strict: (!is_nested).then_some(self.first_strict),
            variables: outer.collect(),
            error_at: (!is_syntax(&first.text)).then_some(self.pos),
        };
        let (found, fatal) = recovery::messages(source, &KnownNames(self));
        let counts = |t: &[u8]| is_syntax(t) || !is_syntax(&first.text);
        let has_errors = found.iter().any(|m| matches!(m, tokens::Message::Error(t) if counts(t)));
        if fatal.is_none() && !has_errors {
            return None;
        }
        // warnings about the same thing, and errors that have been found already
        let is_same = |t: &[u8]| {
            let parts: [&[u8]; 5] = [
                b"found where operator expected",
                b"\t(",
                b"Semicolon seems to be missing",
                b"Operator or semicolon missing before",
                b"resolved as operator",
            ];
            parts.iter().any(|p| memchr::memmem::find(t, p).is_some())
        };
        self.notes.retain(|n| !matches!(n, Note::Warning { text, .. } if is_same(text)));
        let mut known: Vec<PStr> = Vec::new();
        known.extend(self.notes.iter().filter_map(|n| if let Note::Error(t) = n { Some(t.clone()) } else { None }));
        if !is_syntax(&first.text) {
            let text = PStr::from(&first.text[..]);
            known.push(text.clone());
            self.notes.push(Note::Error(text));
        }
        for m in found {
            match m {
                tokens::Message::Warning(text) => self.note_warning(text),
                tokens::Message::Error(text) => match known.iter().position(|k| k[..] == text[..]) {
                    Some(i) => drop(known.remove(i)),
                    None => self.notes.push(Note::Error(text.into())),
                },
            }
        }
        if let Some(fatal) = &fatal {
            if fatal.is_last {
                self.notes.push(Note::Error(fatal.text[..].into()));
                return Some(None);
            }
        }
        if is_nested && fatal.is_none() {
            // variables that the caller may know
            let errors = self.notes.len();
            _ = self.read_on();
            let extra = self.notes.split_off(errors);
            self.notes.extend(extra.into_iter().filter(|n| matches!(n, Note::Unknown { .. })));
        }
        Some(fatal.map(|f| f.text))
    }

    /// Make the code of the innermost unit.
    fn finish_unit(&mut self, mut block: Block, name: PStr, proto: Option<PStr>) -> Body {
        let unit = self.units.pop().unwrap_or_default();
        if self.units.len() > self.base {
            omit_last_return(&mut block);
        }
        if errors(&self.notes).is_none() {
            for (text, line) in &unit.slices {
                self.note_warning(format!("{text} at {} line {line}.\n", self.file));
            }
        }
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
            aliases: unit.args_used > unit.args_copied,
            lvalue: false,
            spare: RefCell::default(),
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
        let hides = |n: &&Name| n.name == *full && (how != "our" || matches!(n.var, Var::Slot(_)));
        let unit = self.unit();
        let start = unit.blocks.last().copied().unwrap_or(0);
        let place = if unit.pending.iter().any(|n| hides(&n)) {
            "statement"
        } else if unit.names.get(start..).is_some_and(|l| l.iter().any(|n| hides(&n))) {
            "scope"
        } else {
            return;
        };
        self.warning(format!("\"{how}\" variable {full} masks earlier declaration in same {place}"));
    }

    /// Warn if `our` is used again for a variable that it has made visible before.
    fn check_redeclared(&mut self, full: &PStr, g: &Rc<Glob>) {
        let same = |n: &Name| n.name == *full && matches!(&n.var, Var::Pkg(o) if Rc::ptr_eq(o, g));
        let unit = self.unit();
        let start = unit.blocks.last().copied().unwrap_or(0);
        let here = unit.pending.iter().any(same) || unit.names.get(start..).is_some_and(|l| l.iter().any(same));
        if here || unit.names.iter().any(same) {
            self.warning(format!("\"our\" variable {full} redeclared"));
            if !here {
                self.note_warning("\t(Did you mean \"local\" instead of \"our\"?)\n");
            }
        }
    }

    /// Make a package variable visible by its short name (`our`).
    fn declare_our(&mut self, sigil: Sigil, name: &[u8]) -> Rc<Glob> {
        let g = symtab::glob(&self.qualify(name));
        g.mention();
        let full = with_sigil(sigil, name);
        self.check_masked(&full, "our");
        self.check_redeclared(&full, &g);
        self.unit().pending.push(Name { name: full, var: Var::Pkg(g.clone()) });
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

    /// Warn about an array in a string that isn't known: it may be an e-mail address. This can also be the
    /// hash of a slice.
    fn check_intended(&mut self, sigil: Sigil, name: &[u8]) {
        let is_global = qualified(name).is_some();
        if name == b"_" || is_global && !name.first().is_some_and(|c| c.is_ascii_alphabetic() || b"_:".contains(c)) {
            return;
        }
        let full = with_sigil(sigil, name);
        let is_known = !is_global && self.units.iter().any(|u| u.names.iter().any(|n| n.name == full))
            || symtab::find(&self.qualify(name)).is_some_and(|g| g.exists(sigil));
        if is_known {
            return;
        }
        match self.scope {
            // (the caller may know it)
            Scope::Caller(_) if !is_global && self.warnings.allow(warnings::AMBIGUOUS) => {
                self.notes.push(Note::Unintended { name: full, line: self.line() });
            }
            Scope::Caller(_) if !is_global => {}
            _ => self.warning(unintended_message(&full)),
        }
    }

    /// Find a variable by its name without sigil.
    fn variable(&mut self, sigil: Sigil, name: &[u8]) -> Var {
        if let Some(full) = qualified(name) {
            let g = symtab::glob(&full);
            g.note_use(sigil);
            return Var::Pkg(g);
        }
        let full = with_sigil(sigil, name);
        for (i, unit) in self.units.iter().enumerate().rev() {
            // (`our @x = 1 unless @x`: these can be used at once)
            let new = unit.pending.iter().rev().filter(|n| matches!(n.var, Var::Pkg(_)));
            if let Some(n) = new.chain(unit.names.iter().rev()).find(|n| n.name == full) {
                return match n.var.clone() {
                    Var::Slot(s) => Var::Slot(self.capture(i, s)),
                    pkg => pkg,
                };
            }
        }
        let line = self.line_after_name(sigil);
        // sort uses the variables of the package
        let sort_var = sigil == Sigil::Scalar && matches!(name, b"a" | b"b");
        match &mut self.scope {
            _ if sort_var => {}
            // (names that callers don't use are looked up in the package if that is allowed)
            Scope::Caller(_) if !self.strict.vars && !super::eval::is_caller_variable(name) => {}
            Scope::Caller(free) => {
                let var = free.iter().position(|f| f.sigil == sigil && f.name == name).unwrap_or_else(|| {
                    let slot = self.units[self.base].new_slot(full);
                    free.push(FreeVar { sigil, name: name.into(), slot });
                    free.len() - 1
                });
                let slot = free[var].slot;
                let quiet = !self.warnings.allow(warnings::MISC);
                self.notes.push(Note::Unknown { var, line, quiet });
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
            if self.warnings.allow(warnings::MISC) {
                let found = not_imported(&g, sigil, name, &self.file, line);
                // (these don't depend on `$^W`)
                self.notes.extend(found.into_iter().map(|text| Note::Warning { text, global: false }));
            }
            self.undeclared(sigil, name, line);
        } else {
            g.note_use(sigil);
        }
        Var::Pkg(g)
    }

    /// The line where Perl finds out that a variable isn't declared: it has skipped the space after
    /// the name before. The position is after the name, or after the bracket of a subscript.
    fn line_after_name(&mut self, sigil: Sigil) -> u32 {
        let start = self.pos;
        let is_element = start > 0 && matches!(self.src.get(start - 1), Some(b'[' | b'{'));
        if self.within == strings::Within::Code && sigil != Sigil::Hash && !is_element {
            self.skip();
        }
        let line = self.line();
        self.pos = start;
        line
    }

    fn undeclared(&mut self, sigil: Sigil, name: &[u8], line: u32) {
        self.notes.push(Note::Error(undeclared_message(sigil, name, &self.file, line).into()));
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
            b"^N" => return Expr::Special(Special::LastClosed),
            b"^S" => return Expr::Special(Special::InEval),
            b"." => return Expr::Special(Special::LineNumber),
            b"^E" if !cfg!(windows) => return Expr::Special(Special::Errno),
            b"^PREMATCH" => return Expr::Special(Special::Before),
            b"^MATCH" => return Expr::Special(Special::Match),
            b"^POSTMATCH" => return Expr::Special(Special::After),
            b"^GLOBAL_PHASE" => return Expr::Special(Special::Phase),
            [b'1'..=b'9', ..] => {
                let n = std::str::from_utf8(name).ok().and_then(|s| s.parse().ok());
                return Expr::Group(n.unwrap_or(usize::MAX));
            }
            _ => {}
        }
        match self.variable(Sigil::Scalar, name) {
            Var::Slot(s) => Expr::Lex(s),
            Var::Pkg(g) if g.name == "main::_" => Expr::Topic,
            Var::Pkg(g) => match g.other_name() {
                Some(name) => self.scalar(&name),
                None => Expr::Pkg(g),
            },
        }
    }

    /// The array of `@name` and `$name[0]`.
    fn array(&mut self, name: &[u8]) -> Array {
        match name {
            b"_" => {
                self.unit().args_used += 1;
                return Array::Args;
            }
            b"-" => return Array::Starts,
            b"+" => return Array::Ends,
            _ => {}
        }
        match self.variable(Sigil::Array, name) {
            Var::Slot(s) => Array::Lex(s),
            Var::Pkg(g) => {
                if g.name == "DB::args" {
                    modules::keep_arguments();
                }
                match g.other_name() {
                    Some(name) => self.array(&name),
                    None => Array::Pkg(g),
                }
            }
        }
    }

    /// The hash of `%name` and `$name{key}`.
    fn hash(&mut self, name: &[u8]) -> Hash {
        match name {
            b"+" => return Hash::Groups,
            b"-" => return Hash::AllGroups,
            b"!" => return Hash::Errors,
            _ => {}
        }
        match self.variable(Sigil::Hash, name) {
            Var::Slot(s) => Hash::Lex(s),
            Var::Pkg(g) => match g.other_name() {
                Some(name) => self.hash(&name),
                None => Hash::Pkg(g),
            },
        }
    }

    /// All lexical variables that are visible at this place, for `eval` with a string.
    fn visible(&mut self) -> (Vec<(PStr, Slot)>, Vec<(PStr, Rc<Glob>)>) {
        let mut lexical: Vec<(PStr, usize, Slot)> = Vec::new();
        let mut ours: Vec<(PStr, Rc<Glob>)> = Vec::new();
        for (i, unit) in self.units.iter().enumerate().rev() {
            for n in unit.names.iter().rev() {
                // (the last declaration counts)
                if lexical.iter().any(|(k, ..)| *k == n.name) || ours.iter().any(|(k, _)| *k == n.name) {
                    continue;
                }
                match &n.var {
                    Var::Slot(s) => lexical.push((n.name.clone(), i, *s)),
                    Var::Pkg(g) => ours.push((n.name.clone(), g.clone())),
                }
            }
        }
        (lexical.into_iter().map(|(n, i, s)| (n, self.capture(i, s))).collect(), ours)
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

/// Warnings for such a variable if there is something else with the same name.
pub fn not_imported(g: &Glob, sigil: Sigil, name: &[u8], file: &str, line: u32) -> Vec<PStr> {
    // (the variables of `sort` exist everywhere)
    if !g.is_known() && !matches!(name, b"a" | b"b") {
        return Vec::new();
    }
    let name = String::from_utf8_lossy(name);
    let var = format!("Variable \"{}{name}\" is not imported at {file} line {line}.\n", sigil.char());
    let sub = g.is_sub_defined().then(|| format!("\t(Did you mean &{name} instead?)\n"));
    std::iter::once(var).chain(sub).map(PStr::from).collect()
}

/// The value of the last statement of a subroutine is its result, which is faster without `return`.
fn omit_last_return(b: &mut Block) {
    match b.stmts.last_mut().map(|s| &mut s.op) {
        Some(StmtOp::Expr(e)) => {
            if let Expr::Return(Some(value)) = e {
                *e = std::mem::replace(&mut **value, Expr::Topic);
            }
        }
        Some(StmtOp::If(i)) if i.other.is_some() => {
            i.arms.iter_mut().for_each(|a| omit_last_return(&mut a.2));
            i.other.iter_mut().for_each(omit_last_return);
        }
        _ => {}
    }
}

/// A new, empty variable, as it is stored in a pad.
pub fn new_variable(sigil: Sigil) -> Sv {
    match sigil {
        Sigil::Scalar => Sv::new_ref(Sv::Undef),
        Sigil::Array => Sv::list(Vec::new()),
        Sigil::Hash => Sv::hash(super::Hv::new()),
    }
}

pub fn unintended_message(name: &[u8]) -> String {
    format!("Possible unintended interpolation of {} in string", String::from_utf8_lossy(name))
}

/// Does an expression denote an array or hash as a whole?
pub fn is_container(e: &Expr) -> bool {
    matches!(e, Expr::Array(_) | Expr::Hash(_))
}

fn with_sigil(sigil: Sigil, name: &[u8]) -> PStr {
    [&[sigil.char() as u8], name].concat().into()
}

/// The full name if a name contains a package, or if it always belongs to `main`.
pub fn qualified(name: &[u8]) -> Option<PStr> {
    let start = match name.first() {
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' || *c == b':' && name.len() > 1 => name,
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
