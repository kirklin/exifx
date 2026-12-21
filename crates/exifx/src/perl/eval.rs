// SPDX-License-Identifier: GPL-3.0-or-later
//! Interpreter for the Perl expressions in tag tables, on the command line (`-if`,
//! `-p`, `-api Filter`...) and in configuration files.
//!
//! This is the interface for native code. The parser is in [`super::parser`], and the
//! evaluation in [`super::interp`].

use super::ast::{Body, Expr, Stmt, StmtOp};
use super::interp::{error_text, Ctl, Interp, Out, Place, Want, R};
pub use super::interp::OuterMatch;
use super::parser::{self, FreeVar, Note, Source, Strict};
use super::symtab::{self, Sigil};
use super::warnings::Warnings;
use super::var::Var;
use super::{destroy, library, CodeRef, HashRef, Hv, PStr, ScalarRef, Sv};
use crate::engine::registry::{self, SubFn};
use crate::engine::ExifTool;
use crate::pdata;
use rustc_hash::FxHashMap;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

/// Compiled code.
pub struct Program {
    pub src: PStr,
    body: Rc<Body>,
    /// Variables that aren't declared by the code itself.
    free: Vec<FreeVar>,
    /// The code evaluates strings, which may use any variable.
    evals: bool,
    /// Warnings and errors that Perl gives each time the code is evaluated.
    notes: Vec<Note>,
    /// The variables of the last run, to avoid allocating them each time.
    pad: Cell<Vec<Sv>>,
}

/// A subroutine defined by Perl source.
pub struct PerlSub {
    name: Rc<str>,
    state: RefCell<State>,
    /// The class into which a reference to it was blessed.
    class: RefCell<Option<PStr>>,
    is_destroyed: Cell<bool>,
    /// A name and a prototype that have been given to it later.
    new_name: OnceCell<Rc<str>>,
    new_prototype: RefCell<Option<Option<PStr>>>,
}

enum State {
    /// Source from the static data that hasn't been needed yet: "File.pm:sub { ... }"
    Source(&'static [u8]),
    /// The source has an error.
    Failed(PStr),
    /// The code, and the variables of the surrounding code that it uses.
    Body(Rc<Body>, Rc<Vec<Sv>>),
    /// Declared but not defined, with its prototype.
    Forward(Option<PStr>),
    /// `use constant`
    Constant(Vec<Sv>),
}

/// What is run when a subroutine is called.
pub(super) enum SubCode {
    Body(Rc<Body>, Rc<Vec<Sv>>),
    Constant(Vec<Sv>),
    Missing,
}

impl PerlSub {
    fn with_state(name: Rc<str>, state: State) -> Rc<PerlSub> {
        Rc::new(PerlSub {
            name,
            state: RefCell::new(state),
            class: RefCell::default(),
            is_destroyed: Cell::new(false),
            new_name: OnceCell::new(),
            new_prototype: RefCell::default(),
        })
    }

    /// The class of an object that is a subroutine.
    pub(super) fn class(&self) -> Option<PStr> {
        self.class.borrow().clone()
    }

    /// `bless`
    pub(super) fn set_class(&self, class: PStr) {
        *self.class.borrow_mut() = Some(class);
        self.is_destroyed.set(false);
    }

    /// The method `DESTROY` has been called.
    pub(super) fn finish(&self) {
        self.is_destroyed.set(true);
    }

    /// Anonymous subroutine from the static data: "File.pm:sub { ... }". Names are
    /// looked up in the package of the file, and among its lexical variables.
    pub fn from_source(src: &'static [u8]) -> Rc<PerlSub> {
        thread_local! {
            // (the same reference is needed each time, and the code is compiled only once)
            static SUBS: RefCell<FxHashMap<usize, Rc<PerlSub>>> = RefCell::default();
        }
        SUBS.with_borrow_mut(|subs| {
            let new = || PerlSub::with_state("".into(), State::Source(src));
            subs.entry(src.as_ptr() as usize).or_insert_with(new).clone()
        })
    }

    /// A subroutine with its code and the variables that it has captured.
    pub(super) fn new(name: PStr, body: Rc<Body>, captured: Vec<Sv>) -> Rc<PerlSub> {
        PerlSub::with_state(name.to_text().into(), State::Body(body, Rc::new(captured)))
    }

    /// A subroutine that is only declared: `sub foo($$);`
    pub(super) fn forward(name: &PStr, proto: Option<PStr>) -> Rc<PerlSub> {
        PerlSub::with_state(name.to_text().into(), State::Forward(proto))
    }

    /// Has the subroutine only been declared?
    pub(super) fn is_forward(&self) -> bool {
        matches!(&*self.state.borrow(), State::Forward(_))
    }

    /// A constant.
    pub(super) fn constant(name: PStr, values: Vec<Sv>) -> Rc<PerlSub> {
        PerlSub::with_state(name.to_text().into(), State::Constant(values))
    }

    /// Full name, or "" if it has none.
    pub fn name(&self) -> &str {
        self.new_name.get().unwrap_or(&self.name)
    }

    /// Give it another name, which is possible once.
    pub(super) fn rename(&self, name: &str) {
        let _ = self.new_name.set(name.into());
    }

    /// Give it another prototype, or none.
    pub(super) fn set_prototype(&self, prototype: Option<PStr>) {
        *self.new_prototype.borrow_mut() = Some(prototype);
    }

    /// Has it the attribute `lvalue`?
    pub(super) fn is_lvalue(&self) -> bool {
        matches!(&*self.state.borrow(), State::Body(b, _) if b.lvalue)
    }

    /// Same, for keeping it.
    pub(super) fn shared_name(&self) -> Rc<str> {
        self.new_name.get().unwrap_or(&self.name).clone()
    }

    /// The code to be run, which is compiled now if necessary.
    pub(super) fn code(&self) -> Result<SubCode, PStr> {
        let src = match &*self.state.borrow() {
            State::Source(src) => *src,
            State::Failed(e) => return Err(e.clone()),
            State::Body(b, c) => return Ok(SubCode::Body(b.clone(), c.clone())),
            State::Constant(l) => return Ok(SubCode::Constant(l.clone())),
            State::Forward(_) => return Ok(SubCode::Missing),
        };
        let compiled = compile_module_sub(src);
        let mut state = self.state.borrow_mut();
        match compiled {
            Ok(body) => {
                *state = State::Body(body.clone(), Rc::default());
                Ok(SubCode::Body(body, Rc::default()))
            }
            Err(e) => {
                *state = State::Failed(e.clone());
                Err(e)
            }
        }
    }

    /// Does the code use the items of `@_` in a way that shows whether they are the variables of the caller?
    pub(super) fn uses_aliases(&self) -> bool {
        matches!(self.code(), Ok(SubCode::Body(b, _)) if b.aliases)
    }

    /// Is this one of the functions of ExifTool that are written in Perl?
    pub(super) fn is_in_library(&self) -> bool {
        matches!(&*self.state.borrow(), State::Body(b, _) if library::is_own(&b.file))
    }

    /// The prototype, which has an effect on how calls are parsed.
    pub(super) fn prototype(&self) -> Option<PStr> {
        if let Some(new) = &*self.new_prototype.borrow() {
            return new.clone();
        }
        match &*self.state.borrow() {
            // (Perl hasn't seen this one before it loads the file)
            State::Body(..) if self.is_in_library() && !registry::is_declared(&self.name) => None,
            State::Body(b, _) => b.proto.clone(),
            State::Forward(p) => p.clone(),
            State::Constant(_) => Some(PStr::EMPTY),
            _ => None,
        }
    }

    /// The value of a constant (`sub PI() { 3.14 }`).
    pub(super) fn constant_value(&self) -> Option<Vec<Sv>> {
        match &*self.state.borrow() {
            State::Constant(l) => Some(l.clone()),
            State::Body(b, _) if b.proto.as_ref().is_some_and(|p| p.is_empty()) => match &b.block.stmts[..] {
                [Stmt { op: StmtOp::Expr(Expr::Const(v)), .. }] => Some(vec![v.clone()]),
                _ => None,
            },
            _ => None,
        }
    }

    /// The package in which the subroutine was defined.
    pub(super) fn package(&self) -> Rc<str> {
        match self.code() {
            Ok(SubCode::Body(b, _)) => b.package.clone(),
            _ => "main".into(),
        }
    }
}

/// A closure can be an object that has to be destroyed.
impl Drop for PerlSub {
    fn drop(&mut self) {
        let class = self.class.take().filter(|c| !self.is_destroyed.get() && destroy::has_destructor(c));
        if class.is_some() {
            let state = self.state.replace(State::Forward(None));
            let sub = PerlSub::with_state(self.name.clone(), state);
            *sub.class.borrow_mut() = class;
            destroy::add(Sv::Code(CodeRef::Perl(sub)));
        }
    }
}

/// What Perl says if a subroutine replaces another one.
pub(super) struct Redefinition {
    /// The message about different prototypes.
    pub mismatch: Option<String>,
    /// The message about the new definition.
    pub redefined: String,
    /// The value of a constant changes. Otherwise Perl gives the second message only if warnings are enabled.
    pub is_other_constant: bool,
}

impl Redefinition {
    /// The new subroutine has the given full name. `name` is the one for the second message.
    pub fn new(old: &CodeRef, new: &CodeRef, full: &PStr, name: &str) -> Redefinition {
        let (old_proto, proto) = (old.prototype(), new.prototype());
        let mismatch = (old_proto != proto).then(|| {
            let old = old_proto.map_or(": none".into(), |p| format!(" ({p})"));
            let new = proto.map_or("none".into(), |p| format!("({p})"));
            format!("Prototype mismatch: sub {full}{old} vs {new}")
        });
        let value = |c: &CodeRef| match c {
            CodeRef::Perl(s) => s.constant_value(),
            _ => None,
        };
        let text = |l: Vec<Sv>| Sv::join("\0", &l);
        let (old, new) = (value(old).map(text), value(new).map(text));
        let kind = if old.is_some() { "Constant subroutine" } else { "Subroutine" };
        let is_other_constant = old.is_some() && old != new;
        Redefinition { mismatch, redefined: format!("{kind} {name} redefined"), is_other_constant }
    }
}

/// Compile a subroutine of an ExifTool module: "File.pm:sub { ... }".
fn compile_module_sub(src: &'static [u8]) -> Result<Rc<Body>, PStr> {
    let split = src.iter().position(|&c| c == b':').unwrap_or(0);
    let module = String::from_utf8_lossy(&src[..split]);
    let package = pdata!("module/package").lookup(&*module).map_or("Image::ExifTool", |n| n.text());
    let source = Source {
        src: PStr::from_static(&src[(split + 1).min(src.len())..]),
        file: format!("Image/ExifTool/{module}").into(),
        package: package.into(),
        strict: Strict::ALL,
        warnings: Warnings::default(),
        run_early: None,
    };
    let body = source.parse_module_sub(&module).into_body()?;
    match &body.block.stmts[..] {
        [Stmt { op: StmtOp::Expr(Expr::AnonSub(b)), .. }] => Ok(b.clone()),
        _ => Err("This isn't a subroutine\n".into()),
    }
}

/// Variables that are visible to an expression, by their name without sigil.
#[derive(Default)]
pub struct Vars {
    scalars: Vec<(&'static str, Sv)>,
    lists: Vec<(&'static str, Vec<Sv>)>,
    hashes: Vec<(&'static str, HashRef)>,
    /// The ExifTool object is `$et`, not `$self`.
    is_et: bool,
}

impl Vars {
    /// Only `$self`, which is the ExifTool object.
    pub fn new() -> Vars {
        Vars::default()
    }

    /// Only `$et`: the functions that read or write a type of file call the ExifTool object so. (An
    /// expression with `$self` is an error there.)
    pub fn et() -> Vars {
        Vars { is_et: true, ..Vars::default() }
    }

    /// The name of the variable with the ExifTool object.
    fn object(&self) -> &'static str {
        if self.is_et { "et" } else { "self" }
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

    /// The hash `%name`.
    pub fn hash(&self, name: &str) -> Option<&HashRef> {
        self.hashes.iter().find(|(k, _)| *k == name).map(|(_, h)| h)
    }

    /// Set `%name`.
    pub fn set_hash(&mut self, name: &'static str, h: Hv) {
        let h = Rc::new(Var::new(h));
        match self.hashes.iter_mut().find(|(k, _)| *k == name) {
            Some((_, old)) => *old = h,
            None => self.hashes.push((name, h)),
        }
    }

    /// Take the value of a variable: a scalar as it is, and a list or hash as a reference.
    fn take(&mut self, sigil: Sigil, name: &PStr) -> Option<(Sv, Origin)> {
        match sigil {
            Sigil::Scalar => {
                let i = self.scalars.iter().position(|(k, _)| name == *k)?;
                Some((std::mem::take(&mut self.scalars[i].1), Origin::Scalar(i)))
            }
            Sigil::Array => {
                let i = self.lists.iter().position(|(k, _)| name == *k)?;
                Some((Sv::list(std::mem::take(&mut self.lists[i].1)), Origin::List(i)))
            }
            Sigil::Hash => {
                let (_, h) = self.hashes.iter().find(|(k, _)| name == *k)?;
                Some((Sv::Hash(h.clone()), Origin::None))
            }
        }
    }

    /// Get the values of the variables back from the pad.
    fn put_back(&mut self, prog: &Program, pad: &[Sv], origins: &[Origin]) {
        for (f, o) in prog.free.iter().zip(origins) {
            let v = pad.get(f.slot as usize);
            match (o, v) {
                (Origin::Scalar(i), Some(v)) => self.scalars[*i].1 = take_value(v),
                (Origin::List(i), Some(Sv::Array(a))) => {
                    let list = if Rc::strong_count(a) == 1 { a.take() } else { a.borrow().clone() };
                    self.lists[*i].1 = list;
                }
                _ => {}
            }
        }
    }

    /// All variables except `$_`, for strings that are evaluated by the code.
    fn all(&mut self, prog: &Program, pad: &[Sv]) -> Vec<(Sigil, &'static str, Sv)> {
        let slot = |sigil, name: &str| {
            let f = prog.free.iter().find(|f| f.sigil == sigil && f.name == *name)?;
            pad.get(f.slot as usize).cloned()
        };
        let mut list = Vec::new();
        for (k, v) in self.scalars.iter_mut().filter(|(k, _)| *k != "_") {
            let v = slot(Sigil::Scalar, k).unwrap_or_else(|| Sv::new_ref(std::mem::take(v)));
            list.push((Sigil::Scalar, *k, v));
        }
        if !self.scalars.iter().any(|(k, _)| *k == self.object()) {
            list.push((Sigil::Scalar, self.object(), Sv::new_ref(Sv::Et)));
        }
        for (k, v) in &mut self.lists {
            let v = slot(Sigil::Array, k).unwrap_or_else(|| Sv::list(std::mem::take(v)));
            list.push((Sigil::Array, *k, v));
        }
        list.extend(self.hashes.iter().map(|(k, h)| (Sigil::Hash, *k, Sv::Hash(h.clone()))));
        list
    }
}

/// Number of the next string to be evaluated, for messages: "(eval 12)"
pub fn next_eval() -> u32 {
    thread_local!(static COUNT: Cell<u32> = const { Cell::new(0) });
    COUNT.set(COUNT.get() + 1);
    COUNT.get()
}

/// Compile the source of an expression. If it has an error, but Perl also gives warnings or
/// misses variables, then the error is returned when the code is run.
pub fn compile(src: &[u8]) -> Result<Rc<Program>, PStr> {
    compile_for(src, false)
}

/// Compile the source of an expression. `scalar` is set if its value is used in scalar context.
fn compile_for(src: &[u8], scalar: bool) -> Result<Rc<Program>, PStr> {
    // (code that has to run at once is rare in expressions)
    let mut run = |s: &Rc<PerlSub>, line| {
        let mut et = ExifTool::new();
        Interp::new(&mut et, None, Want::List).run_early(s, line)
    };
    let source = Source {
        src: src.into(),
        file: format!("(eval {})", next_eval()).into(),
        package: "Image::ExifTool".into(),
        strict: Strict::ALL,
        warnings: Warnings::default(),
        run_early: Some(&mut run),
    };
    let parsed = source.parse_expression(scalar);
    match parser::errors(&parsed.notes) {
        Some(e) if parsed.notes.iter().all(|n| matches!(n, Note::Error(_))) => return Err(e),
        _ => {}
    }
    Ok(Rc::new(Program {
        src: src.into(),
        body: parsed.body,
        free: parsed.free,
        evals: parsed.evals,
        notes: parsed.notes,
        pad: Cell::default(),
    }))
}

/// Same as [`compile`], keeping compiled code for later calls.
pub fn compile_cached(src: &PStr) -> Result<Rc<Program>, PStr> {
    cached(src, false)
}

/// Same as [`compile_cached`] for `$value = eval $src`: Perl warns if only the last item of a
/// list is used, for example in `$iso => 50`.
pub fn compile_scalar(src: &PStr) -> Result<Rc<Program>, PStr> {
    cached(src, true)
}

fn cached(src: &PStr, scalar: bool) -> Result<Rc<Program>, PStr> {
    type Cache = FxHashMap<PStr, Result<Rc<Program>, PStr>>;
    thread_local!(static CACHE: [RefCell<Cache>; 2] = Default::default());
    CACHE.with(|c| {
        let cache = &c[usize::from(scalar)];
        if let Some(p) = cache.borrow().get(src) {
            return p.clone();
        }
        let p = compile_for(src, scalar);
        let mut cache = cache.borrow_mut();
        // (users may generate expressions)
        if cache.len() > 20_000 {
            cache.clear();
        }
        cache.insert(src.clone(), p.clone());
        p
    })
}

/// Where the value of a variable came from.
enum Origin {
    Scalar(usize),
    List(usize),
    None,
}

/// Variables of ExifTool.pm that can be used in expressions without the name of their package
/// (`use vars`).
const DECLARED: &[(Sigil, &str)] = &[
    (Sigil::Scalar, "VERSION RELEASE AUTOLOAD exifAPP1hdr xmpAPP1hdr xmpExtAPP1hdr psAPP13hdr psAPP13old evalWarning \
        defaultLang swapBytes swapWords currentByteOrder testLen exeDir advFmtSelf configFile"),
    (Sigil::Array, "ISA EXPORT_OK fileTypes tableOrder loadAllTables langs configFiles"),
    (Sigil::Hash, "EXPORT_TAGS allTables UserDefined noWriteFile magicNumber langName charsetName mimeType unpackStd \
        jpegMarker specialTags fileTypeLookup static_vars"),
];

/// The names of variables that the callers of expressions may provide.
const CALLER_NAMES: &[&str] = &[
    "val", "prt", "raw", "self", "et", "tag", "tagInfo", "type", "conv", "convType", "valueConv", "valPt", "format",
    "count", "priority", "grps", "valuePtr", "size", "varSize", "dataPt", "pos", "start", "base", "dirStart", "dirInfo",
    "wantGroup", "opts", "advFmtSelf", "info",
];

/// May the caller of an expression provide a variable with this name?
pub(super) fn is_caller_variable(name: &[u8]) -> bool {
    CALLER_NAMES.iter().any(|n| n.as_bytes() == name)
}

/// A variable that expressions can use although nobody has set it: those of ExifTool.pm.
pub(super) fn known_variable(sigil: Sigil, name: &[u8]) -> Option<Sv> {
    let text = std::str::from_utf8(name).ok()?;
    let lexical = symtab::glob(format!("ExifTool.pm/{text}").as_bytes());
    let g = if lexical.is_declared(sigil) {
        lexical
    } else {
        let g = symtab::glob(format!("Image::ExifTool::{text}").as_bytes());
        let known = DECLARED.iter().any(|(s, l)| *s == sigil && l.split_whitespace().any(|n| n == text));
        if !known && !g.is_declared(sigil) {
            return None;
        }
        g
    };
    Some(match sigil {
        Sigil::Scalar => Sv::Ref(g.scalar()),
        Sigil::Array => Sv::Array(g.array()),
        Sigil::Hash => g.hash(),
    })
}

/// Take a value out of a variable that isn't needed any more.
fn take_value(v: &Sv) -> Sv {
    match v {
        Sv::Ref(c) if Rc::strong_count(c) == 1 => std::mem::take(&mut *c.borrow_mut()),
        Sv::Ref(c) => c.borrow().clone(),
        _ => Sv::Undef,
    }
}

fn evaluate(et: &mut ExifTool, prog: &Program, vars: &mut Vars, want: Want) -> Result<Out, PStr> {
    symtab::eval_error().set("");
    let mut pad = prog.pad.take();
    pad.resize(prog.body.slots, Sv::Undef);
    // give the variables their values
    let mut origins = Vec::with_capacity(prog.free.len());
    let mut missing = Vec::new();
    for (i, f) in prog.free.iter().enumerate() {
        let slot = f.slot as usize;
        let (v, origin) = match vars.take(f.sigil, &f.name) {
            Some((Sv::Undef, origin @ Origin::Scalar(_))) => (parser::new_variable(Sigil::Scalar), origin),
            Some((v, origin @ Origin::Scalar(_))) => {
                // use the variable of the last run again
                match pad.get(slot) {
                    Some(Sv::Ref(c)) if Rc::strong_count(c) == 1 => {
                        *c.borrow_mut() = v;
                        origins.push(origin);
                        continue;
                    }
                    _ => (Sv::new_ref(v), origin),
                }
            }
            Some(found) => found,
            None if f.sigil == Sigil::Scalar && f.name == *vars.object() => (Sv::new_ref(Sv::Et), Origin::None),
            None => match known_variable(f.sigil, &f.name) {
                Some(v) => (v, Origin::None),
                None => {
                    missing.push(i);
                    (Sv::Undef, Origin::None)
                }
            },
        };
        if let Some(p) = pad.get_mut(slot) {
            *p = v;
        }
        origins.push(origin);
    }
    // `$_`
    let topic = vars.scalars.iter().position(|(k, _)| *k == "_").map(|i| {
        let cell = Rc::new(Var::new(std::mem::take(&mut vars.scalars[i].1)));
        (i, symtab::topic().swap_scalar(Some(cell)))
    });
    let mut p = Interp::new(et, Some(&prog.body), want);
    p.frame.pad = pad;
    if prog.evals {
        p.given = vars.all(prog, &p.frame.pad);
    }
    let r = p.read_notes(&prog.notes, &prog.free, &missing).and_then(|()| p.run_body(&prog.body));
    let r = r.map_err(|c| {
        let c = p.died(c);
        error_text(*c)
    });
    let given = std::mem::take(&mut p.given);
    let mut pad = std::mem::take(&mut p.frame.pad);
    drop(p);
    // the caller may want to know the new values
    if let Some((i, old)) = topic {
        if let Some(c) = symtab::topic().swap_scalar(old) {
            vars.scalars[i].1 = take_value(&Sv::Ref(c));
        }
    }
    vars.put_back(prog, &pad, &origins);
    for (sigil, name, v) in given {
        match (sigil, v) {
            (Sigil::Scalar, v @ Sv::Ref(_)) => {
                if !prog.free.iter().any(|f| f.sigil == sigil && f.name == *name) {
                    vars.set(name, take_value(&v));
                }
            }
            (Sigil::Array, Sv::Array(a)) => {
                if !prog.free.iter().any(|f| f.sigil == sigil && f.name == *name) {
                    vars.set_list(name, a.take());
                }
            }
            _ => {}
        }
    }
    // keep the variables for the next time, but not their values
    for v in &mut pad {
        match v {
            Sv::Ref(c) if Rc::strong_count(c) == 1 => drop(c.take()),
            Sv::Array(a) if Rc::strong_count(a) == 1 => a.borrow_mut().clear(),
            v => *v = Sv::Undef,
        }
    }
    prog.pad.set(pad);
    destroy_objects(et);
    r
}

/// Destroy the objects that were stored in the variables of code which has ended.
fn destroy_objects(et: &mut ExifTool) {
    if destroy::is_pending() {
        // (errors are warnings here)
        let _ = Interp::new(et, None, Want::Void).destroy_objects();
    }
}

/// Run code in scalar context. An error (`die`) is returned as `Err`.
pub fn run(et: &mut ExifTool, prog: &Program, vars: &mut Vars) -> Result<Sv, PStr> {
    evaluate(et, prog, vars, Want::Scalar).map(Out::into_scalar)
}

/// Run code in list context.
pub fn run_list(et: &mut ExifTool, prog: &Program, vars: &mut Vars) -> Result<Vec<Sv>, PStr> {
    evaluate(et, prog, vars, Want::List).map(Out::into_list)
}

fn call(et: &mut ExifTool, sub: &Rc<PerlSub>, args: &mut [Sv], want: Want) -> Result<Out, PStr> {
    call_any(et, &CodeRef::Perl(sub.clone()), args, want)
}

fn call_any(et: &mut ExifTool, code: &CodeRef, args: &mut [Sv], want: Want) -> Result<Out, PStr> {
    let array = Rc::new(Var::new(args.to_vec()));
    let mut cells = Vec::new();
    let may_change = match code {
        CodeRef::Perl(sub) => sub.uses_aliases(),
        CodeRef::Native(d) => matches!(d.f, SubFn::Args(_)),
        CodeRef::Missing(_) => false,
    };
    if may_change {
        cells = args.iter().map(|v| Rc::new(Var::new(v.clone()))).collect::<Vec<ScalarRef>>();
        Var::set_aliases(&array, cells.iter().map(|c| Some(Place::Cell(c.clone()))).collect());
    }
    let mut p = Interp::new(et, None, want);
    let out = p.call_with(code, array, want).map_err(|c| {
        let c = p.died(c);
        error_text(*c)
    })?;
    for (old, new) in args.iter_mut().zip(cells) {
        let new = new.borrow();
        if !super::interp::same(old, &new) {
            *old = new.clone();
        }
    }
    drop(p);
    destroy_objects(et);
    Ok(out)
}

/// Call a subroutine in scalar context. Changes to the elements of `@_` are visible to
/// the caller.
pub fn call_sub(et: &mut ExifTool, sub: &Rc<PerlSub>, args: &mut [Sv]) -> Result<Sv, PStr> {
    call(et, sub, args, Want::Scalar).map(Out::into_scalar)
}

/// Call a subroutine in list context.
pub fn call_sub_list(et: &mut ExifTool, sub: &Rc<PerlSub>, args: &mut [Sv]) -> Result<Vec<Sv>, PStr> {
    call(et, sub, args, Want::List).map(Out::into_list)
}

/// The string for an object whose class has operators, for native code.
pub fn text_of_object(v: &Sv) -> PStr {
    let mut et = ExifTool::without_tables();
    let mut p = Interp::new(&mut et, None, Want::Scalar);
    p.object_text(v).unwrap_or_else(|c| {
        let c = p.died(c);
        super::die(error_text(*c));
        PStr::EMPTY
    })
}

/// Call a native function that needs an interpreter, in scalar context.
pub fn call_function(et: &mut ExifTool, code: &CodeRef, args: &mut [Sv]) -> Result<Sv, PStr> {
    call_any(et, code, args, Want::Scalar).map(Out::into_scalar)
}

/// Same in list context.
pub fn call_function_list(et: &mut ExifTool, code: &CodeRef, args: &mut [Sv]) -> Result<Vec<Sv>, PStr> {
    call_any(et, code, args, Want::List).map(Out::into_list)
}

/// Pass a warning to the function that Perl code installed for all warnings (`$SIG{__WARN__}`). False if
/// there is none.
pub fn call_warning_handler(msg: &PStr) -> bool {
    thread_local! {
        static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if ACTIVE.get() || super::interp::signal_handler("__WARN__").is_none() {
        return false;
    }
    ACTIVE.set(true);
    // (the function doesn't know the current ExifTool object, so any other one will do)
    let result = in_file(&mut ExifTool::new(), "Image/ExifTool.pm", |p| {
        p.issue_warning(msg.into()).map(|()| Sv::Undef)
    });
    if let Err(e) = result {
        super::print_warning(&e);
    }
    ACTIVE.set(false);
    true
}

/// Find a configuration file, and run it. Its package variables and subroutines remain defined. The
/// code is in the package `Image::ExifTool` until it says something else.
pub fn load_file(et: &mut ExifTool, name: &PStr) -> Result<Sv, PStr> {
    in_file(et, "Image/ExifTool.pm", |p| {
        p.enter_config(&name.to_text());
        p.require(&Sv::Str(name.clone()))
    })
}

/// Run the text of a configuration file.
pub fn run_file(et: &mut ExifTool, name: &str, src: &[u8]) -> Result<Sv, PStr> {
    in_file(et, name, |p| p.run_source(src.into(), name, true, Want::Scalar).map(Out::into_scalar))
}

/// Run the text of a configuration that isn't in a file. This is a string that ExifTool evaluates, so its `use strict` applies.
pub fn run_text(et: &mut ExifTool, src: &[u8]) -> Result<Sv, PStr> {
    let name = format!("(eval {})", next_eval());
    in_file(et, &name, |p| p.run_source(src.into(), &name, false, Want::Scalar).map(Out::into_scalar))
}

fn in_file(et: &mut ExifTool, name: &str, run: impl FnOnce(&mut Interp) -> R<Sv>) -> Result<Sv, PStr> {
    let body = Rc::new(Body::empty(name.into(), "Image::ExifTool".into()));
    let mut p = Interp::new(et, Some(&body), Want::Scalar);
    p.enter_block();
    let r = match run(&mut p) {
        Err(c) if matches!(*c, Ctl::Jump(..)) => Ok(Sv::Int(1)),
        r => r.map_err(|c| error_text(*p.died(c))),
    };
    drop(p);
    destroy_objects(et);
    r
}

thread_local! {
    /// `END` blocks in the order they were defined.
    static END_BLOCKS: RefCell<Vec<Rc<PerlSub>>> = const { RefCell::new(Vec::new()) };
}

thread_local! {
    /// `CHECK` and `INIT` blocks, until the program starts.
    static START_BLOCKS: RefCell<Option<[Vec<Rc<PerlSub>>; 2]>> =
        const { RefCell::new(Some([Vec::new(), Vec::new()])) };
}

/// `CHECK { ... }` or `INIT { ... }`: run this code when the program starts. Returns false if it has started already.
pub fn add_start_block(sub: Rc<PerlSub>, is_init: bool) -> bool {
    START_BLOCKS.with_borrow_mut(|b| b.as_mut().map(|b| b[usize::from(is_init)].push(sub)).is_some())
}

/// Run the blocks for the start of the program: in Perl, `exiftool` has been compiled after the configuration file
/// was loaded.
pub fn run_start_blocks(et: &mut ExifTool) {
    let Some([mut checks, inits]) = START_BLOCKS.with_borrow_mut(Option::take) else { return };
    checks.reverse();
    for (blocks, name) in [(checks, "CHECK"), (inits, "INIT")] {
        for block in blocks {
            if let Err(message) = call(et, &block, &mut [], Want::Void) {
                let end = format!("{name} failed--call queue aborted.\n");
                super::io::exit_after_death(&[&message[..], end.as_bytes()].concat());
            }
        }
    }
}

/// `END { ... }`: run this code when the program ends.
pub fn add_end_block(sub: Rc<PerlSub>) {
    END_BLOCKS.with_borrow_mut(|b| b.push(sub));
}

/// Run the `END` blocks, the last one first. The exit status is in `$?`, where they can change it.
/// Returns the new one.
pub fn run_end_blocks(status: i32) -> i32 {
    let exit_status = symtab::glob(b"main::?");
    exit_status.set(i64::from(status));
    // (a block may end the program itself, which runs the others)
    while let Some(block) = END_BLOCKS.with_borrow_mut(Vec::pop) {
        if let Err(message) = call(&mut ExifTool::without_tables(), &block, &mut [], Want::Void) {
            super::warn([&message[..], b"END failed--call queue aborted.\n"].concat());
            // (the number of the last error of a system call, which is this one for most commands)
            exit_status.set(22);
        }
    }
    let objects: Vec<Sv> = destroy::take_objects();
    if !objects.is_empty() {
        let mut et = ExifTool::without_tables();
        for object in objects.into_iter().filter(|o| destroy::remaining_class(o).is_some()) {
            destroy::finish_always(&object);
            let _ = Interp::new(&mut et, None, Want::Void).destroy(&object);
        }
        destroy_objects(&mut et);
    }
    exit_status.get().to_int() as i32
}

/// A package hash assigned by Perl code, by its full name.
pub fn package_hash(name: &str) -> Option<Sv> {
    let h = symtab::find(name.as_bytes())?.used_hash()?;
    let empty = h.as_hash().is_some_and(|h| h.is_empty());
    (!empty).then_some(h)
}

/// A named subroutine defined by Perl code, by its full name.
pub fn find_perl_sub(name: &str) -> Option<Rc<PerlSub>> {
    match symtab::find(name.as_bytes())?.own_code()? {
        CodeRef::Perl(s) if !s.is_forward() => Some(s.clone()),
        _ => None,
    }
}
