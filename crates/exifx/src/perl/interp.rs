// SPDX-License-Identifier: GPL-3.0-or-later
//! Evaluation of Perl code.
//!
//! [`Interp`] walks the syntax tree. An expression is evaluated by one of three functions,
//! depending on the context: [`Interp::scalar`], [`Interp::list`] and [`Interp::void`].

mod arrays;
mod assign;
mod builtins;
mod calls;
mod files;
mod formats;
mod handles;
mod jumps;
mod layers;
mod lists;
mod messages;
mod native;
mod operands;
mod ops;
mod overloaded;
mod patterns;
pub(super) use patterns::new_single_match;
mod processes;
mod scope;
mod switch;
mod tied;
mod tied_handles;
mod vars;

use super::ast::*;
use super::regex::Regex;
use super::stack::Limit;
use super::symtab::{self, Glob, Package, Sigil};
use super::warnings::{Line, Warnings};
use super::{destroy, ArrayRef, CodeRef, PStr, ScalarRef, Sv, Var};
use crate::engine::ExifTool;
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use jumps::Active;
use ops::Bounds;
pub(super) use builtins::random;
pub(super) use messages::{
    error_text, remember_numeric, replace_warning_handler, shown_text, signal_handler, was_used_as_number,
};
pub(super) use layers::{convert, die_for_file, find_encoding};
pub(super) use native::result;
pub use native::NativeFn;
pub(super) use vars::Place;

/// Context in which code is evaluated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    Void,
    Scalar,
    List,
}

/// The reason why the evaluation of an expression was interrupted.
pub(super) enum Ctl {
    Die(Sv),
    Return(Out),
    Jump(Jump, Option<PStr>),
    /// Call another subroutine instead of the current one, with its arguments.
    Goto(CodeRef),
}

pub(super) type R<T> = Result<T, Box<Ctl>>;

/// The value of a block.
pub(super) enum Out {
    Void,
    Scalar(Sv),
    List(Vec<Sv>),
}

impl Out {
    pub(super) fn new(want: Want) -> Out {
        match want {
            Want::Void => Out::Void,
            Want::Scalar => Out::Scalar(Sv::Undef),
            Want::List => Out::List(Vec::new()),
        }
    }

    pub(super) fn into_scalar(self) -> Sv {
        match self {
            Out::Void => Sv::Undef,
            Out::Scalar(v) => v,
            Out::List(mut l) => l.pop().unwrap_or_default(),
        }
    }

    pub(super) fn into_list(self) -> Vec<Sv> {
        match self {
            Out::Void => Vec::new(),
            Out::Scalar(v) => vec![v],
            Out::List(l) => l,
        }
    }

    /// Set the value to a single one.
    fn set(&mut self, value: Sv) {
        match self {
            Out::Void => {}
            Out::Scalar(v) => *v = value,
            Out::List(l) => *l = vec![value],
        }
    }
}

/// The last successful match.
pub(super) struct Matched {
    pub text: PStr,
    /// Range of the match and of each group.
    pub spans: Vec<Option<(usize, usize)>>,
    /// The group that was closed last
    pub last_closed: usize,
    /// `None` for a match of native code
    pub regex: Option<Arc<Regex>>,
}

/// The groups `$1`... of the native code that evaluates an expression. In Perl, the expression
/// sees them until one of its own matches succeeds: `$val=~/(\d+)/; $1 || 0` returns the group of
/// the caller if there is no number.
#[derive(Clone, Default)]
pub struct OuterMatch(Option<Rc<Matched>>);

impl OuterMatch {
    /// The groups of a successful match.
    pub fn new(groups: &[&[u8]]) -> OuterMatch {
        let text = PStr::from(groups.concat());
        let mut start = 0;
        let mut spans = vec![Some((0, text.len()))];
        spans.extend(groups.iter().map(|g| {
            let span = (start, start + g.len());
            start = span.1;
            Some(span)
        }));
        OuterMatch(Some(Rc::new(Matched { text, spans, last_closed: 0, regex: None })))
    }
}

/// State of the subroutine that is running.
pub(super) struct Frame {
    /// Lexical variables: a reference to each of them, or undef if it hasn't been used yet.
    pub pad: Vec<Sv>,
    /// `@_`
    pub args: Option<ArrayRef>,
    pub want: Want,
    pub body: Option<Rc<Body>>,
    pub file: Rc<str>,
    /// Variables that existed before the code was run. The first `my` doesn't create new ones.
    pub early: Vec<Slot>,
}

/// Something to be restored at the end of a block (`local`).
pub(super) enum Saved {
    Scalar(Rc<Glob>, Option<ScalarRef>),
    Array(Rc<Glob>, Option<ArrayRef>),
    Hash(Rc<Glob>, Option<Sv>),
    Glob(Rc<Glob>, Box<Glob>),
    /// The old value, or `None` if the element didn't exist.
    Item(ArrayRef, usize, Option<Sv>),
    /// The variable for which an item of `@_` stands.
    Alias(ArrayRef, usize, Place),
    /// The old value, or `None` if the key didn't exist.
    Entry(Sv, PStr, Option<Sv>),
    Slot(Slot, Sv),
    /// `$!`
    Errno(i32),
    /// The file that was read last.
    LastRead(Weak<Glob>),
}

/// An element of an array or hash, and the variable that a reference to it points to. Elements
/// aren't variables of their own, so these two must be kept the same.
pub(super) struct Link {
    pub cell: ScalarRef,
    pub place: Place,
    /// The value when they were last compared.
    pub value: Sv,
}

/// A caller of the current subroutine, for `caller`.
pub(super) struct Caller {
    pub package: Rc<str>,
    pub file: Rc<str>,
    pub line: u32,
    /// The pragmas in effect there
    pub warnings: Warnings,
    pub called: Called,
    pub want: Want,
    /// The arguments, and those that have been removed from the start of the list.
    pub args: Option<ArrayRef>,
    pub shifted: Vec<Sv>,
}

/// What has been called.
pub(super) enum Called {
    /// A subroutine, by its name. It has its own `@_`, except for a call like `&name`.
    Sub { name: Rc<str>, has_args: bool, code: Option<Rc<super::eval::PerlSub>> },
    /// `eval { ... }`
    Block,
    /// `eval` with a string
    Text(PStr),
    /// A file, for `require` and `do`
    File(PStr),
}

impl Called {
    fn name(&self) -> PStr {
        match self {
            Called::Sub { name, .. } => PStr::from(&**name),
            _ => "(eval)".into(),
        }
    }
}

/// Number of iterations of a loop after which is checked whether it can end. (Since this is a prime number, a counter that
/// starts at 0 again and again has another value then.)
const CHECK_LOOP: u32 = 65_521;

pub(super) struct Interp<'e> {
    pub et: &'e mut ExifTool,
    pub frame: Frame,
    /// Line of the current statement, and the warnings that are enabled there.
    pub line: Line,
    pub matched: Option<Rc<Matched>>,
    pub saved: Vec<Saved>,
    /// `pos`: position of the last match with the modifier `g` for each variable.
    positions: Vec<patterns::Position>,
    pub callers: Vec<Caller>,
    /// What is being run, for jumps.
    active: Vec<Active>,
    /// The next call is one without arguments, as in `&name`: the subroutine gets those of the caller.
    same_args: bool,
    /// State of `each`: address of the array or hash, and index of the last item.
    pub iterators: Vec<(usize, usize)>,
    /// State of `glob` in scalar context: number of the expression, and the names that are left.
    pub globs: Vec<(i64, VecDeque<PStr>)>,
    /// Variables provided by the native code that evaluates an expression, for strings that are
    /// evaluated by it.
    pub given: Vec<(Sigil, &'static str, Sv)>,
    /// Strings for which there was a warning because they aren't numbers.
    pub not_numbers: Vec<PStr>,
    /// The last reference that was used as the key of a hash, and its text. A tied hash gets the reference.
    key_reference: Option<(PStr, Sv)>,
    /// The last key of each tied hash for `each`, with the address of the hash.
    tied_iterators: Vec<(usize, Sv)>,
    /// References to elements of arrays and hashes.
    pub links: Vec<Link>,
    /// The last undefined element whose subscript isn't a constant or variable: the address of
    /// the expression, and the subscript. It is needed for warnings.
    pub undefined: Option<(usize, Sv)>,
    /// Elements of arrays that have never been assigned, because an element after them was, or because
    /// the length was changed. To Perl they don't exist.
    pub holes: Vec<(Weak<Var<Vec<Sv>>>, usize)>,
    /// Don't give warnings, because an expression is evaluated once more to find the reason for one.
    pub silent: bool,
    pub limit: Limit,
    /// Memory that calls have used, for the next ones.
    spare: calls::Spare,
    /// What the subroutine that is running returns
    returned: calls::Returned,
    /// The function for errors (`$SIG{__DIE__}`) has been called for the error that is being handled.
    is_reported: bool,
    /// `<<>>` is being evaluated.
    plain_names: bool,
}

impl<'e> Interp<'e> {
    /// An interpreter for the given code. Without code it can be used to call subroutines.
    pub(super) fn new(et: &'e mut ExifTool, body: Option<&Rc<Body>>, want: Want) -> Interp<'e> {
        thread_local!(static NATIVE: Rc<str> = "exifx".into());
        let matched = et.outer_match.0.clone();
        let package = body.map(|b| Package::new(&b.package)).unwrap_or_default();
        Interp {
            et,
            frame: Frame {
                pad: Vec::new(),
                args: None,
                want,
                body: body.cloned(),
                file: body.map_or_else(|| NATIVE.with(Rc::clone), |b| b.file.clone()),
                early: Vec::new(),
            },
            line: Line { number: 1, warnings: Warnings::default(), package, strict_refs: false, unicode_strings: false, bytes: false },
            matched,
            saved: Vec::new(),
            positions: Vec::new(),
            callers: Vec::new(),
            active: Vec::new(),
            same_args: false,
            iterators: Vec::new(),
            globs: Vec::new(),
            given: Vec::new(),
            not_numbers: Vec::new(),
            key_reference: None,
            tied_iterators: Vec::new(),
            links: Vec::new(),
            undefined: None,
            holes: Vec::new(),
            silent: false,
            limit: Limit::new(),
            spare: calls::Spare::default(),
            returned: calls::Returned::default(),
            is_reported: false,
            plain_names: false,
        }
    }

    /// Run the code of the current frame.
    pub(super) fn run_body(&mut self, body: &Body) -> R<Out> {
        if !self.limit.ok() {
            return Err(self.die("Deep recursion limit exceeded"));
        }
        let early = std::mem::take(&mut *body.early.borrow_mut());
        for (slot, v) in early {
            self.frame.early.push(slot);
            self.set_pad(slot, v);
        }
        for (slot, v) in &body.statics {
            // (an anonymous subroutine has its own ones)
            if self.pad(*slot).is_undef() {
                self.set_pad(*slot, v.clone());
            }
        }
        let mut out = Out::new(self.frame.want);
        let mark = self.saved.len();
        let r = if body.lvalue && matches!(self.returned, calls::Returned::Wanted) {
            self.returned = calls::Returned::Value;
            self.returned_place(&body.block, &mut out)
        } else {
            self.statements(&body.block, &mut out)
        };
        let r = self.unwind(r, mark);
        match r {
            Ok(()) => Ok(out),
            Err(mut c) => {
                let Ctl::Return(value) = &mut *c else { return Err(c) };
                let value = std::mem::replace(value, Out::Void);
                self.spare.control = Some(c);
                Ok(value)
            }
        }
    }

    /// Run a subroutine whose result is changed by the caller: the last statement gives the variable.
    fn returned_place(&mut self, b: &Block, out: &mut Out) -> R<()> {
        let Some((Stmt { line, op: StmtOp::Expr(e) }, others)) = b.stmts.split_last() else {
            return self.statements(b, out);
        };
        for s in others {
            self.line = s.line;
            self.statement(&s.op, &mut Out::Void)?;
            self.end_statement()?;
        }
        self.line = *line;
        let place = self.place(e)?;
        self.returned = calls::Returned::Place(place);
        self.end_statement()
    }

    // ---- statements ------------------------------------------------------------------

    /// Run a block with its own scope.
    pub(super) fn block(&mut self, b: &Block, out: &mut Out) -> R<()> {
        let mark = self.saved.len();
        let matched = self.matched.clone();
        let r = self.statements(b, out);
        let r = self.unwind(r, mark);
        self.matched = matched;
        if destroy::is_scoped() {
            self.release(b);
            if destroy::is_pending() {
                self.destroy_objects()?;
            }
        }
        r
    }

    fn statements(&mut self, b: &Block, out: &mut Out) -> R<()> {
        match &b.labels {
            None => self.statements_from(b, 0, out),
            Some(labels) => self.labeled_statements(b, labels, out),
        }
    }

    /// Run statements, beginning with the one at the given index.
    fn statements_from(&mut self, b: &Block, start: usize, out: &mut Out) -> R<()> {
        let Some((last, others)) = b.stmts.get(start..).and_then(<[Stmt]>::split_last) else { return Ok(()) };
        for s in others {
            self.line = s.line;
            self.statement(&s.op, &mut Out::Void)?;
            self.end_statement()?;
        }
        self.line = last.line;
        self.statement(&last.op, out)?;
        self.end_statement()
    }

    fn statement(&mut self, op: &StmtOp, out: &mut Out) -> R<()> {
        match op {
            StmtOp::Expr(e) => self.eval_to(e, out),
            StmtOp::If(i) => {
                for (line, cond, block) in &i.arms {
                    self.line.number = *line;
                    match self.failed(cond)? {
                        None => return self.block(block, out),
                        Some(v) if i.other.is_none() => out.set(v),
                        Some(_) => {}
                    }
                }
                match &i.other {
                    Some(b) => self.block(b, out),
                    None => Ok(()),
                }
            }
            StmtOp::Loop(l) => self.loop_(l, out),
            StmtOp::Foreach(f) => self.foreach(f, out),
            StmtOp::Block(b) => {
                if !self.loop_body(&b.body, &b.label, out)? {
                    return Ok(());
                }
                match &b.cont {
                    Some(c) => self.block(c, &mut Out::Void),
                    None => Ok(()),
                }
            }
            StmtOp::Given(b) => self.given(&b.0, &b.1, out),
            StmtOp::When(w) => self.when(w, out),
            StmtOp::Signature(s) => self.bind_parameters(s),
            StmtOp::Nop => Ok(()),
        }
    }

    /// Test a condition. If it isn't met, the result is its value, which is also the value of the
    /// statement.
    fn failed(&mut self, test: &Test) -> R<Option<Sv>> {
        let v = self.scalar(&test.expr)?;
        Ok((self.truth(&v)? == test.negate).then_some(v))
    }

    /// Run the body of a loop. Returns false if the loop ends.
    fn loop_body(&mut self, body: &Block, label: &Option<PStr>, out: &mut Out) -> R<bool> {
        loop {
            let Err(c) = self.within(Active::Loop(label.clone()), |p| p.block(body, out)) else { return Ok(true) };
            match &*c {
                Ctl::Jump(Jump::Goto | Jump::Break | Jump::Continue, _) => return Err(c),
                Ctl::Jump(j, l) if l.is_none() || l == label => {
                    let j = *j;
                    self.spare.control = Some(c);
                    match j {
                        Jump::Next => return Ok(true),
                        Jump::Last => return Ok(false),
                        _ => {}
                    }
                }
                _ => return Err(c),
            }
        }
    }

    /// Returns true for the code of tag tables: strings that are evaluated, and subroutines of ExifTool.
    fn is_table_code(&self) -> bool {
        self.frame.file.starts_with("(eval ") || self.frame.file.starts_with("Image/ExifTool/")
    }

    /// The values of the variables that a loop in the code of a tag table compares, if its end depends on nothing else. The
    /// loop for ARDroneTelemetry never changes them if the records have a length of 0. (ExifTool doesn't end then.)
    fn compared(&mut self, l: &Loop) -> Option<Vec<PStr>> {
        fn variables(e: &Expr, slots: &mut Vec<Slot>) -> bool {
            match e {
                Expr::Const(_) => true,
                Expr::Lex(s) => {
                    slots.push(*s);
                    true
                }
                Expr::Binary(_, b) => variables(&b.0, slots) && variables(&b.1, slots),
                _ => false,
            }
        }
        let test = l.cond.as_ref().filter(|t| matches!(t.expr, Expr::Binary(..)) && self.is_table_code())?;
        let mut slots = Vec::new();
        if !variables(&test.expr, &mut slots) {
            return None;
        }
        slots.into_iter().map(|s| self.scalar(&Expr::Lex(s)).ok().map(|v| v.to_pstr())).collect()
    }

    fn loop_(&mut self, l: &Loop, out: &mut Out) -> R<()> {
        if let Some(e) = &l.init {
            self.void(e)?;
        }
        let line = self.line;
        let matched = self.matched.clone();
        let mut first = l.post;
        let (mut iterations, mut before) = (0, None);
        loop {
            iterations += 1;
            if iterations == CHECK_LOOP {
                iterations = 0;
                let now = self.compared(l);
                if now.is_some() && now == before {
                    return Err(self.die("Endless loop"));
                }
                before = now;
            }
            if !first {
                self.line = line;
                if let Some(c) = &l.cond {
                    if let Some(v) = self.failed(c)? {
                        out.set(v);
                        break;
                    }
                }
            }
            first = false;
            if l.post {
                // (`do` isn't a loop: `next` and `last` belong to one around it)
                self.block(&l.body, &mut Out::Void)?;
            } else if !self.loop_body(&l.body, &l.label, &mut Out::Void)? {
                break;
            }
            if let Some(c) = &l.cont {
                if !self.loop_body(c, &l.label, &mut Out::Void)? {
                    break;
                }
            }
            if let Some(s) = &l.step {
                self.void(s)?;
            }
        }
        if !l.post {
            self.matched = matched;
        }
        Ok(())
    }

    fn foreach(&mut self, f: &Foreach, out: &mut Out) -> R<()> {
        let mark = self.saved.len();
        match &f.var {
            LoopVar::Lex(slot) => {
                let old = self.pad(*slot).clone();
                self.saved.push(Saved::Slot(*slot, old));
            }
            LoopVar::Pkg(g) => {
                let old = g.swap_scalar(None);
                g.swap_scalar(old.clone());
                self.saved.push(Saved::Scalar(g.clone(), old));
            }
        }
        let matched = self.matched.clone();
        let r = self.within(Active::Topic(false), |p| p.foreach_items(f));
        self.restore(mark);
        self.matched = matched;
        if r? {
            out.set(Sv::bool(false));
        }
        Ok(())
    }

    /// Run the body for each item. Returns false if something ended the loop before.
    fn foreach_items(&mut self, f: &Foreach) -> R<bool> {
        // a range isn't expanded
        if let Expr::Range(b, _) = single(&f.list) {
            match self.range(&b.0, &b.1, true)? {
                Bounds::Ints(a, b) => {
                    for i in a..=b {
                        if !self.foreach_body(f, Sv::Int(i), None)? {
                            return Ok(false);
                        }
                    }
                }
                Bounds::Strings(items) => {
                    for v in items {
                        if !self.foreach_body(f, v, None)? {
                            return Ok(false);
                        }
                    }
                }
            }
            return Ok(true);
        }
        if let Expr::Array(a) = single(&f.list) {
            // (items that are added while the loop runs are visited as well)
            let Some(a) = self.array(a, true)? else { return Ok(true) };
            let mut i = 0;
            while i < self.array_len(&a)? {
                let place = self.item_of(&a, i);
                let v = self.load(&place)?;
                if !self.foreach_body(f, v, Some(place))? {
                    return Ok(false);
                }
                i += 1;
            }
            return Ok(true);
        }
        let mut items = Vec::new();
        self.aliases(&f.list, &mut items)?;
        for (mut v, place) in items {
            if let Some(p) = place.as_ref().filter(|p| p.is_tied() && !matches!(p, Place::Cell(_))) {
                v = self.load(p)?;
            }
            if !self.foreach_body(f, v, place)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn foreach_body(&mut self, f: &Foreach, v: Sv, place: Option<Place>) -> R<bool> {
        let (cell, place) = match place {
            Some(Place::Cell(c)) => (c, None),
            Some(p) => match p.constant_cell(&v) {
                Some(c) => (c, None),
                None => (Rc::new(Var::new(v.clone())), Some(p)),
            },
            None => (Rc::new(Var::new(v.clone())), None),
        };
        match &f.var {
            LoopVar::Lex(slot) => self.set_pad(*slot, Sv::Ref(cell.clone())),
            LoopVar::Pkg(g) => {
                g.swap_scalar(Some(cell.clone()));
            }
        }
        let mut go_on = match self.loop_body(&f.body, &f.label, &mut Out::Void) {
            // (`when` ends a pass of the loop)
            Err(c) if matches!(*c, Ctl::Jump(Jump::Break, None)) => true,
            r => r?,
        };
        if let Some(p) = &place {
            // the variable is an alias for the item
            let now = cell.borrow().clone();
            if !same(&v, &now) {
                self.store(p, now)?;
            }
        }
        if let (true, Some(c)) = (go_on, &f.cont) {
            go_on = self.loop_body(c, &f.label, &mut Out::Void)?;
        }
        Ok(go_on)
    }

    // ---- expressions -----------------------------------------------------------------

    /// Evaluate an expression in the context of the result.
    pub(super) fn eval_to(&mut self, e: &Expr, out: &mut Out) -> R<()> {
        match out {
            Out::Void => self.void(e),
            Out::Scalar(v) => {
                *v = self.scalar(e)?;
                Ok(())
            }
            Out::List(l) => {
                l.clear();
                self.list(e, l)
            }
        }
    }

    /// Evaluate an expression for its effects only.
    pub(super) fn void(&mut self, e: &Expr) -> R<()> {
        match e {
            Expr::Const(_) | Expr::Lex(_) => Ok(()),
            Expr::List(l) => {
                for x in l {
                    self.void(x)?;
                }
                Ok(())
            }
            Expr::Logic(op, l) => {
                let Some((last, others)) = l.split_last() else { return Ok(()) };
                for x in others {
                    let v = self.scalar(x)?;
                    if !self.goes_on(*op, &v)? {
                        return Ok(());
                    }
                }
                self.void(last)
            }
            Expr::Cond(b) => {
                if self.is_true(&b.0)? { self.void(&b.1) } else { self.void(&b.2) }
            }
            Expr::Assign(b) => {
                let v = self.new_value(&b.0, &b.1)?;
                self.assign(&b.0, v)
            }
            Expr::Func(f @ (Func::Push | Func::Unshift), args) => self.add_items(*f, args).map(drop),
            Expr::Call(c) => self.call(c, Want::Void).map(drop),
            Expr::Method(m) => self.method(m, Want::Void).map(drop),
            Expr::Do(b) => self.block(b, &mut Out::Void),
            Expr::Eval(b) => self.eval_block(b, Want::Void).map(drop),
            Expr::EvalStr(s) => self.eval_string(s, Want::Void).map(drop),
            Expr::Map(m) => self.map(m, &mut Vec::new()),
            Expr::IncDec(op, e) => self.inc_dec(*op, e, false).map(drop),
            _ => self.scalar(e).map(drop),
        }
    }

    /// Evaluate an expression in scalar context.
    pub(super) fn scalar(&mut self, e: &Expr) -> R<Sv> {
        match e {
            Expr::Const(v) => Ok(v.clone()),
            Expr::Lex(s) => Ok(match self.pad(*s) {
                Sv::Ref(c) if c.is_magical() => {
                    let c = c.clone();
                    return self.magical_value(&c);
                }
                Sv::Ref(c) => c.borrow().clone(),
                _ => Sv::Undef,
            }),
            Expr::Topic => symtab::topic().value().or_else(|c| self.magical_value(&c)),
            Expr::Pkg(g) => g.value().or_else(|c| self.magical_value(&c)),
            Expr::Interp(parts) | Expr::Concat(parts) => self.interpolate(parts),
            Expr::Binary(op, b) => self.binary(*op, &b.0, &b.1),
            Expr::Chain(b) => self.chain(&b.0, &b.1),
            Expr::Logic(op, l) => {
                let Some((last, others)) = l.split_last() else { return Ok(Sv::Undef) };
                for x in others {
                    let v = self.scalar(x)?;
                    if !self.goes_on(*op, &v)? {
                        return Ok(v);
                    }
                }
                self.scalar(last)
            }
            Expr::Unary(op, e) => self.unary(*op, e),
            Expr::Cond(b) => {
                if self.is_true(&b.0)? { self.scalar(&b.1) } else { self.scalar(&b.2) }
            }
            Expr::Index(b) => self.index(&b.0, &b.1),
            Expr::Key(b) => self.key(&b.0, &b.1),
            Expr::Group(n) => Ok(self.group(*n)),
            Expr::Func(f, args) => self.func(*f, args),
            Expr::Assign(b) => {
                let v = self.new_value(&b.0, &b.1)?;
                self.assign(&b.0, v.clone())?;
                // (the variable may have changed the value)
                if self.is_special(&b.0) { self.scalar(&b.0) } else { Ok(v) }
            }
            Expr::Match(m) => self.match_scalar(m),
            Expr::Subst(s) => self.substitute(s),
            Expr::Trans(t) => self.transliterate(t),
            Expr::Call(c) => self.call(c, Want::Scalar).map(Out::into_scalar),
            Expr::Method(m) => self.method(m, Want::Scalar).map(Out::into_scalar),
            _ => self.other_scalar(e),
        }
    }

    /// The less frequent cases of [`Interp::scalar`]. (They have their own function because the
    /// stack space for all cases is reserved whenever a function is called.)
    #[inline(never)]
    fn other_scalar(&mut self, e: &Expr) -> R<Sv> {
        match e {
            Expr::List(l) => {
                let Some((last, others)) = l.split_last() else { return Ok(Sv::Undef) };
                for x in others {
                    self.void(x)?;
                }
                self.scalar(last)
            }
            Expr::Join(e) => {
                let mut l = Vec::new();
                self.list(e, &mut l)?;
                let sep = symtab::glob(b"main::\"");
                self.join(&sep.get(), &l, "join or string", Some(&Expr::Pkg(sep)), std::slice::from_ref(e))
            }
            Expr::My(s) => {
                self.new_variable(*s, Sigil::Scalar);
                Ok(Sv::Undef)
            }
            Expr::Once(done, b) => {
                self.initialize(*done, &b.1)?;
                self.scalar(&b.0)
            }
            Expr::SmartMatch(b) => self.smart_match(&b.0, &b.1),
            Expr::Isa(b) => self.isa(&b.0, &b.1),
            Expr::CurrentSub => Ok(self.current_sub()),
            Expr::Special(s) => Ok(self.special(*s)),
            Expr::Deref(e, strict) => {
                let c = self.deref_scalar(e, *strict, false)?;
                self.cell_value(&c)
            }
            Expr::Array(Array::My(s)) => {
                self.new_variable(*s, Sigil::Array);
                Ok(Sv::Int(0))
            }
            Expr::Array(a) => match self.array(a, false)? {
                Some(a) => self.array_len(&a).map(Sv::from),
                None => Ok(Sv::Int(0)),
            },
            Expr::Hash(Hash::My(s)) => {
                self.new_variable(*s, Sigil::Hash);
                Ok(Sv::Int(0))
            }
            Expr::Hash(h) => match self.hash(h, false)? {
                Some(Sv::Hash(h)) if h.is_magical() => match h.tied() {
                    Some(object) => self.tied_hash_value(&object),
                    None => Ok(h.borrow().len().into()),
                },
                Some(h) => Ok(self.hash_len(&h)?.into()),
                None => Ok(Sv::Int(0)),
            },
            Expr::LastIndex(a) => {
                let n = match self.array(a, true)? {
                    Some(a) => self.array_len(&a)?,
                    None => 0,
                };
                Ok(Sv::Int(n as i64 - 1))
            }
            Expr::Slice(_)
            | Expr::KeySlice(_)
            | Expr::IndexPairs(_)
            | Expr::KeyPairs(_)
            | Expr::ListSlice(_)
            | Expr::RepeatList(_) => {
                let mut l = Vec::new();
                self.list(e, &mut l)?;
                Ok(l.pop().unwrap_or_default())
            }
            Expr::Glob(g) => Ok(Sv::Glob(g.clone())),
            Expr::GlobDeref(e, strict) => {
                let v = self.scalar(e)?;
                match self.referenced("*{}", v)? {
                    v @ Sv::Glob(_) => Ok(v),
                    Sv::Ref(c) if matches!(&*c.borrow(), Sv::Glob(_)) => Ok(c.borrow().clone()),
                    Sv::Undef => Err(self.die("Can't use an undefined value as a symbol reference")),
                    v if v.is_ref() => Err(self.die("Not a GLOB reference")),
                    v if *strict => Err(self.strict_refs(&v, "a symbol")),
                    v => Ok(Sv::Glob(symtab::glob(&self.full_name(&v.to_pstr())))),
                }
            }
            Expr::GlobPart(b) => self.glob_part(&b.0, &b.1),
            Expr::Ref(e) => self.make_ref(e),
            Expr::CodeRef(g) => Ok(Sv::Code(g.code())),
            Expr::CodeDeref(e) => {
                let v = self.scalar(e)?;
                Ok(Sv::Code(self.code_of(&v, false)?))
            }
            Expr::AnonArray(l) => {
                let mut v = Vec::new();
                self.items(l, &mut v)?;
                Ok(Sv::list(v))
            }
            Expr::AnonHash(l) => {
                let mut v = Vec::new();
                self.items(l, &mut v)?;
                if v.len() % 2 == 1 {
                    self.warn("Odd number of elements in anonymous hash")?;
                }
                let keys = self.text_keys(v)?;
                Ok(Sv::hash(pairs(keys)))
            }
            Expr::AnonSub(b) => Ok(Sv::Code(CodeRef::Perl(self.closure(b)))),
            Expr::Range(b, state) => self.flip_flop(&b.0, &b.1, state),
            Expr::AssignList(b) => Ok(self.assign_list(&b.0, &b.1)?.into()),
            Expr::Update(op, b) => self.update(*op, &b.0, &b.1),
            Expr::UpdateLogic(op, b) => {
                let p = self.place(&b.0)?;
                let v = self.load(&p)?;
                if !self.goes_on(*op, &v)? {
                    return Ok(v);
                }
                let v = self.scalar(&b.1)?;
                self.store(&p, v.clone())?;
                Ok(v)
            }
            Expr::IncDec(op, e) => self.inc_dec(*op, e, true),
            Expr::Pattern(p) => {
                let r = self.regex(p)?;
                Ok(Sv::Regex(r))
            }
            Expr::Sort(_) => {
                self.warn("Useless use of sort in scalar context")?;
                Ok(Sv::Undef)
            }
            Expr::Map(m) => {
                let mut l = Vec::new();
                self.map(m, &mut l)?;
                Ok(l.len().into())
            }
            Expr::Print(p) => self.print(p),
            Expr::FileTest(c, e) if matches!(**e, Expr::FileTest(..)) => {
                // several tests of the same file
                let r = self.scalar(e)?;
                if self.truth(&r)? { self.test_last_file(*c) } else { Ok(r) }
            }
            Expr::FileTest(c, e) => {
                let v = self.scalar(e)?;
                if matches!(**e, Expr::FileTest(..)) {
                    // (`-f -r $file`: another test of the same file)
                    let same = Sv::Glob(symtab::glob(b"main::_"));
                    return if self.truth(&v)? { self.file_test(*c, &same) } else { Ok(v) };
                }
                if let Some(result) = self.overloaded_test(*c, &v)? {
                    return Ok(result);
                }
                if v.is_undef() {
                    self.uninitialized(e, &format!("-{}", char::from(*c)), true)?;
                }
                self.file_test(*c, &v)
            }
            Expr::ReadLine(e) => {
                self.plain_names = matches!(&**e, Expr::Const(_));
                let h = self.scalar(e)?;
                if let Some(v) = self.overloaded_unary("<>", &h)? {
                    return Ok(v);
                }
                let h = self.line_handle(e, &h)?;
                self.read_line(h)
            }
            Expr::Do(b) => {
                let mut out = Out::Scalar(Sv::Undef);
                self.block(b, &mut out)?;
                Ok(out.into_scalar())
            }
            Expr::Eval(b) => self.eval_block(b, Want::Scalar).map(Out::into_scalar),
            Expr::EvalStr(s) => self.eval_string(s, Want::Scalar).map(Out::into_scalar),
            Expr::Local(e) => {
                self.localize(e)?;
                self.scalar(e)
            }
            Expr::Return(e) => Err(self.return_(e.as_deref())),
            Expr::Jump(j @ (Jump::Break | Jump::Continue), _) => Err(self.leave_when(*j)),
            Expr::GotoSub(c) => Err(self.goto_callee(c)?),
            Expr::Jump(j, label) => Err(self.jump(*j, label.as_deref())),
            Expr::WantArray => Ok(match self.frame.want {
                Want::List => Sv::Int(1),
                Want::Scalar => Sv::bool(false),
                Want::Void => Sv::Undef,
            }),
            // all others are handled by `scalar`
            _ => Ok(Sv::Undef),
        }
    }

    /// Is the value of an expression true?
    #[inline]
    pub(super) fn is_true(&mut self, e: &Expr) -> R<bool> {
        let v = self.scalar(e)?;
        self.truth(&v)
    }

    /// Is the next operand evaluated after one with the given value?
    #[inline]
    pub(super) fn goes_on(&mut self, op: Logic, v: &Sv) -> R<bool> {
        Ok(match op {
            Logic::And => self.truth(v)?,
            Logic::Or => !self.truth(v)?,
            Logic::Defined => v.is_undef(),
        })
    }

    /// The first assignment to a variable that is declared with `state`.
    pub(super) fn initialize(&mut self, done: Slot, assignment: &Expr) -> R<()> {
        let done = self.cell(done);
        if done.borrow().is_undef() {
            self.void(assignment)?;
            done.replace(Sv::Int(1));
        }
        Ok(())
    }

    fn return_(&mut self, e: Option<&Expr>) -> Box<Ctl> {
        let mut out = Out::new(self.frame.want);
        if let Some(e) = e {
            if let Err(c) = self.eval_to(e, &mut out) {
                return c;
            }
        }
        self.control(Ctl::Return(out))
    }

    /// Interrupt the evaluation of an expression. (Since this is done often, the memory is used again.)
    fn control(&mut self, c: Ctl) -> Box<Ctl> {
        match self.spare.control.take() {
            Some(mut b) => {
                *b = c;
                b
            }
            None => Box::new(c),
        }
    }
}

/// The only item of a list, without parentheses.
fn single(e: &Expr) -> &Expr {
    match e {
        Expr::List(l) if l.len() == 1 => single(&l[0]),
        e => e,
    }
}

/// Is this the same value (and not just an equal one)? Used to find out if an alias has changed.
pub(super) fn same(a: &Sv, b: &Sv) -> bool {
    match (a, b) {
        (Sv::Str(a), Sv::Str(b)) => a.as_ptr() == b.as_ptr() && a.len() == b.len() && a.is_utf8() == b.is_utf8(),
        (Sv::Int(a), Sv::Int(b)) => a == b,
        (Sv::Uint(a), Sv::Uint(b)) => a == b,
        (Sv::Num(a), Sv::Num(b)) => a.to_bits() == b.to_bits(),
        (Sv::Undef, Sv::Undef) => true,
        _ => {
            std::mem::discriminant(a) == std::mem::discriminant(b) && a.is_ref() && a.addr() == b.addr()
        }
    }
}

/// Keys and values of a new hash.
pub(super) fn pairs(list: Vec<Sv>) -> super::Hv {
    let mut h = super::Hv::with_capacity(list.len() / 2);
    let mut it = list.into_iter();
    while let Some(k) = it.next() {
        h.insert(super::objects::plain_text(&k), it.next().unwrap_or_default());
    }
    h
}
