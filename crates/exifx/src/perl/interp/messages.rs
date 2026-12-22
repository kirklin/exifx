// SPDX-License-Identifier: GPL-3.0-or-later
//! Errors and warnings.

use super::lists::Item;
use super::operands::has_no_effects;
use super::{Ctl, Interp, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::parser::{self, FreeVar, Note};
use crate::perl::symtab::{self, Sigil};
use crate::pcat;
use crate::perl::num::to_iv;
use crate::perl::pstr::Part;
use crate::perl::{io, num, objects, warnings, ArrayRef, PStr, Sv};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::VecDeque;
use std::rc::Rc;

/// Perl doesn't look for an undefined element in hashes with more elements, and in arrays whose last index
/// is higher (`FUV_MAX_SEARCH_SIZE`).
const MAX_SEARCH: usize = 1000;

/// Most strings that are remembered by [`remember_numeric`].
const MAX_STRINGS: usize = 10_000;

thread_local! {
    static NOT_NUMBERS: RefCell<Strings> = RefCell::default();
}

/// A number of strings that are recognized by their address.
#[derive(Default)]
struct Strings {
    /// The strings, so that the addresses aren't used for others.
    list: VecDeque<PStr>,
    /// The addresses, with the number if it isn't the one at the start of the string.
    addresses: FxHashMap<(*const u8, usize), Option<Sv>>,
}

fn address(s: &PStr) -> (*const u8, usize) {
    (s.as_ptr(), s.len())
}

/// Remember that a string has been used as a number although it isn't one. Perl keeps the numeric value
/// together with the string and all its later copies, and doesn't warn again.
pub(in crate::perl) fn remember_numeric(s: PStr) {
    remember(s, None);
}

/// Has this string been used as a number before (see [`remember_numeric`])?
pub(in crate::perl) fn was_used_as_number(s: &PStr) -> bool {
    // (the result of a comparison is an empty string with the value 0)
    Sv::is_false_string(s) || NOT_NUMBERS.with_borrow(|l| l.addresses.contains_key(&address(s)))
}

/// Same for a string whose number is a different one than the text says.
pub(super) fn remember_number_of(s: PStr, number: Sv) {
    remember(s, Some(number));
}

fn remember(s: PStr, number: Option<Sv>) {
    if s.is_empty() {
        // (empty strings have no address of their own)
        return;
    }
    NOT_NUMBERS.with_borrow_mut(|l| {
        if l.list.len() >= MAX_STRINGS {
            if let Some(old) = l.list.pop_front() {
                l.addresses.remove(&address(&old));
            }
        }
        if let Entry::Vacant(e) = l.addresses.entry(address(&s)) {
            e.insert(number);
            l.list.push_back(s);
        }
    });
}

/// What gave an undefined value.
pub(super) enum Culprit {
    /// A variable, or an element that exists.
    Place(Place),
    /// `$1`
    Group(usize),
    /// A value of its own, such as the result of a subroutine.
    New,
    /// An element that doesn't exist, or the function `undef`. Perl has one value for all of these, and
    /// can't tell where it came from if there is a choice.
    Nothing,
}

/// Add the position in the file that was read last to a message, if it has a position in the source.
fn with_line_read(text: &PStr) -> PStr {
    let read = io::last_line_read();
    match text.strip_suffix(b".\n").filter(|t| !read.is_empty() && t.last().is_some_and(u8::is_ascii_digit)) {
        Some(message) => pcat![text.slice(..message.len()), read, ".\n"],
        None => text.clone(),
    }
}

impl Interp<'_> {
    /// Position of the current statement, for messages: " at (eval 1) line 1.\n".
    pub(in crate::perl) fn at_line(&self) -> Vec<u8> {
        let mut text = format!(" at {} line {}", self.frame.file, self.line.number).into_bytes();
        text.extend(crate::perl::io::last_line_read());
        text.extend_from_slice(b".\n");
        text
    }

    /// An error with the current position.
    pub(super) fn die(&self, msg: impl Part) -> Box<Ctl> {
        Box::new(Ctl::Die(Sv::Str(pcat![msg, self.at_line()])))
    }

    /// Issue a warning with the current position, unless warnings of this kind are disabled.
    pub(super) fn warn(&mut self, msg: impl Part) -> R<()> {
        let msg = pcat![msg];
        if self.silent || !self.line.warnings.allow_text(&msg) {
            return Ok(());
        }
        if self.line.warnings.is_fatal(&msg) {
            return Err(self.die(msg));
        }
        let line = if msg.ends_with(b"\n") { PStr::EMPTY } else { self.at_line().into() };
        self.issue_warning(pcat![msg, line])
    }

    /// Are warnings about undefined values enabled?
    pub(in crate::perl) fn warnings_enabled(&self) -> bool {
        !self.silent && self.line.warnings.allow(warnings::UNINITIALIZED)
    }

    /// Has Perl code installed a function for warnings?
    pub(super) fn has_warning_handler(&self) -> bool {
        signal_handler("__WARN__").is_some()
    }

    /// Print a warning, or pass it to the function that Perl code installed for this
    /// (`$SIG{__WARN__}`).
    pub(in crate::perl) fn issue_warning(&mut self, text: PStr) -> R<()> {
        self.issue_warning_value(Sv::Str(text))
    }

    /// Same for a value that may be an object.
    pub(super) fn issue_warning_value(&mut self, value: Sv) -> R<()> {
        if let Some(handler) = signal_handler("__WARN__") {
            if let Ok(code) = self.code_of(&handler, false) {
                // (warnings issued by the handler itself are printed)
                let sig = symtab::glob(b"main::SIG").hash();
                self.hash_set(&sig, "__WARN__".into(), Sv::Undef)?;
                let r = self.call_code(&code, vec![value], Want::Void);
                self.hash_set(&sig, "__WARN__".into(), handler)?;
                return r.map(drop);
            }
        } else if self.hash_exists(&symtab::glob(b"main::SIG").hash(), &"__WARN__".into())? {
            // (`local $SIG{__WARN__} = undef` stops ExifTool from catching the warning)
            let text = self.text(&value)?;
            self.warn_of_characters(&text);
            crate::perl::print_warning(&text);
            return Ok(());
        }
        let text = self.text(&value)?;
        if !crate::perl::is_catching() {
            self.warn_of_characters(&text);
        }
        crate::perl::warn(text);
        Ok(())
    }

    /// Perl says so before it prints a message with characters that don't fit into bytes.
    fn warn_of_characters(&self, text: &PStr) {
        let is_wide = text.is_utf8() && text.to_output().1 && !crate::engine::out::is_stderr_utf8();
        if is_wide && self.line.warnings.allow_text(b"Wide character in warn") {
            crate::perl::print_warning(&pcat!["Wide character in warn", self.at_line()]);
        }
    }

    /// Issue the warnings that Perl gives when it compiles code, and stop if the code has errors.
    /// `free` are the variables that it expects, and `missing` those that don't exist.
    pub(in crate::perl) fn read_notes(&mut self, notes: &[Note], free: &[FreeVar], missing: &[usize]) -> R<()> {
        let file = self.frame.file.clone();
        let mut failed = Vec::new();
        let mut last_error = None;
        for (i, n) in notes.iter().enumerate() {
            let before = failed.len();
            match n {
                Note::Warning { text, global } => {
                    // (Perl doesn't look at the use of values after an error)
                    let is_obsolete = !failed.is_empty() && text.starts_with(b"Useless use of ");
                    if !is_obsolete && (!global || symtab::warnings_enabled()) {
                        self.issue_warning(with_line_read(text))?;
                    }
                }
                Note::Unintended { name, line } => {
                    let sigil = Sigil::of(name.first().copied());
                    let is_it = |f: &FreeVar| Some(f.sigil) == sigil && f.name[..] == name[1..];
                    let is_missing = missing.iter().filter_map(|i| free.get(*i)).any(is_it);
                    let g = symtab::glob(&self.full_name(&name.slice(1..)));
                    let is_new = sigil.is_some_and(|s| !g.exists(s));
                    if symtab::warnings_enabled() && is_missing && is_new {
                        let msg = parser::unintended_message(name);
                        self.issue_warning(format!("{msg} at {file} line {line}.\n").into())?;
                    }
                }
                // (Perl doesn't check what is changed after an error)
                Note::Error(e) if !failed.is_empty() && e.starts_with(b"Can't modify ") => {}
                Note::Error(e) => failed.extend_from_slice(e),
                Note::Unknown { var, line, quiet } => {
                    if let Some(f) = free.get(*var).filter(|_| missing.contains(var)) {
                        if let Some(g) = symtab::find(&self.full_name(&f.name)).filter(|_| !quiet) {
                            for text in parser::not_imported(&g, f.sigil, &f.name, &file, *line) {
                                self.issue_warning(text)?;
                            }
                        }
                        failed.extend_from_slice(parser::undeclared_message(f.sigil, &f.name, &file, *line).as_bytes());
                    }
                }
                Note::GiveUp { since } => {
                    if last_error.is_some_and(|i| i >= *since) {
                        failed.extend_from_slice(parser::given_up_message(&file).as_bytes());
                        break;
                    }
                }
            }
            if failed.len() > before {
                last_error = Some(i);
            }
        }
        if failed.is_empty() { Ok(()) } else { Err(Box::new(Ctl::Die(Sv::from(failed)))) }
    }

    /// The end of a block or subroutine: local variables get their old values back.
    #[inline]
    pub(super) fn unwind(&mut self, mut r: R<()>, mark: usize) -> R<()> {
        if self.saved.len() > mark {
            // (the function for errors may be one of them)
            if let Err(e) = r {
                r = Err(self.report(e));
            }
            self.restore(mark);
        }
        r
    }

    #[inline(never)]
    fn report(&mut self, e: Box<Ctl>) -> Box<Ctl> {
        if self.is_reported || !matches!(*e, Ctl::Die(_)) {
            return e;
        }
        let e = self.died(e);
        self.is_reported = true;
        e
    }

    /// Call the function for errors (`$SIG{__DIE__}`), if there is one. Returns the error to use.
    pub(in crate::perl) fn died(&mut self, e: Box<Ctl>) -> Box<Ctl> {
        if std::mem::take(&mut self.is_reported) {
            return e;
        }
        let (Ctl::Die(v), Some(handler)) = (&*e, signal_handler("__DIE__")) else { return e };
        let Ok(code) = self.code_of(&handler, false) else { return e };
        let sig = symtab::glob(b"main::SIG").hash();
        drop(self.hash_set(&sig, "__DIE__".into(), Sv::Undef));
        let r = self.call_code(&code, vec![v.clone()], Want::Void);
        drop(self.hash_set(&sig, "__DIE__".into(), handler));
        match r {
            Err(new) if matches!(*new, Ctl::Die(_)) => new,
            _ => e,
        }
    }

    // ---- operands that are undefined or not numeric ------------------------------------------

    /// Warn if the value of an operand isn't a number. `e` is the operand, and `op` describes the
    /// operator.
    pub(super) fn check_number(&mut self, v: &Sv, e: &Expr, op: &str) -> R<()> {
        self.check_operand(v, e, op, &[e])
    }

    /// Same for an operator with several operands, which are all given in `all`.
    pub(super) fn check_operand(&mut self, v: &Sv, e: &Expr, op: &str, all: &[&Expr]) -> R<()> {
        match v {
            Sv::Int(_) | Sv::Num(_) | Sv::Uint(_) => Ok(()),
            Sv::Undef => self.uninitialized_operand(e, op, all, true),
            Sv::Str(s) if !num::looks_like_number(s) => {
                // ($1 is a new value each time)
                if !matches!(e, Expr::Group(_)) && self.used_as_number(s) {
                    return Ok(());
                }
                self.not_a_number(s, Some(e), op)
            }
            Sv::Str(s) => {
                if num::special_text(s).is_some() {
                    self.remember_special(s, e);
                }
                Ok(())
            }
            Sv::Glob(_) => self.not_a_number(&v.to_pstr(), None, op),
            _ => Ok(()),
        }
    }

    /// Remember that the text "inf" or "nan" has been used as a number, which changes its value for
    /// operators that work on bits.
    pub(super) fn remember_special(&mut self, s: &PStr, e: &Expr) {
        if super::calls::is_variable(e) && !self.used_as_number(s) {
            let place = self.place(e).ok();
            self.remember_number(s, place);
        }
    }

    /// Has this string been used as a number before (see [`remember_numeric`])?
    pub(super) fn used_as_number(&self, s: &PStr) -> bool {
        let is_it = |o: &PStr| o.as_ptr() == s.as_ptr() && o.len() == s.len();
        self.not_numbers.iter().any(is_it) || was_used_as_number(s)
    }

    /// The number of a string that isn't the one at the start of its text (see [`remember_number_of`]).
    pub(super) fn number_of_text(&self, v: &Sv) -> Option<Sv> {
        let Sv::Str(s) = v else { return None };
        NOT_NUMBERS.with_borrow(|l| l.addresses.get(&address(s)).cloned().flatten())
    }

    /// A string that Perl makes anew, although it is the same as an existing one. It causes a
    /// warning again if it is used as a number.
    pub(super) fn new_text(&self, s: PStr) -> PStr {
        if s.is_empty() {
            PStr::EMPTY.with_utf8(s.is_utf8())
        } else if self.used_as_number(&s) {
            PStr::copy_from(&s)
        } else {
            s
        }
    }

    /// Warn about a string that is used as a number. `e` is where the string comes from.
    pub(super) fn not_a_number(&mut self, s: &PStr, e: Option<&Expr>, op: &str) -> R<()> {
        if !self.line.warnings.allow(warnings::NUMERIC) {
            return Ok(());
        }
        let place = e.and_then(|e| self.source_of(s, e));
        self.remember_number(s, place);
        let msg = [b"Argument \"", &num::displayed(s)[..], b"\" isn't numeric in ", op.as_bytes()].concat();
        self.warn(msg)
    }

    /// The variable that an operand comes from, which may be one of several in a condition.
    fn source_of(&mut self, s: &PStr, e: &Expr) -> Option<Place> {
        match e {
            Expr::Cond(b) => self.source_of(s, &b.1).or_else(|| self.source_of(s, &b.2)),
            Expr::Logic(_, l) => l.iter().rev().find_map(|e| self.source_of(s, e)),
            e if super::calls::is_variable(e) => {
                let place = self.place(e).ok().filter(|p| !p.is_tied())?;
                let is_it = |v: Sv| matches!(v, Sv::Str(now) if now.as_ptr() == s.as_ptr() && now.len() == s.len());
                self.load(&place).is_ok_and(is_it).then_some(place)
            }
            _ => None,
        }
    }

    /// Make sure that there is only one warning for the value of a variable. Other variables that
    /// have the same string already aren't affected, so this one gets its own.
    pub(super) fn remember_number(&mut self, s: &PStr, place: Option<Place>) {
        let place = place.filter(|p| !p.is_tied());
        if let Some(p @ (Place::Cell(_) | Place::Index(..) | Place::Key(Sv::Hash(_) | Sv::Et, _))) = place {
            let current = matches!(self.load(&p), Ok(Sv::Str(now)) if now.as_ptr() == s.as_ptr() && now.len() == s.len());
            // (empty strings have no address of their own)
            let own = if s.is_empty() { Sv::bool(false).to_pstr() } else { PStr::copy_from(s) };
            if current && self.store(&p, Sv::Str(own.clone())).is_ok() && !s.is_empty() {
                remember_numeric(own);
                return;
            }
        }
        if !s.is_empty() {
            self.not_numbers.push(s.clone());
        }
    }

    /// Warn that an undefined value is used. `e` is the operand that gave it, and `sole` says that no
    /// other operand could have.
    pub(super) fn uninitialized(&mut self, e: &Expr, op: &str, sole: bool) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        let culprit = self.culprit(e);
        let name = self.find_undefined(e, &culprit, sole);
        self.warn_undefined(name, op)
    }

    /// Same for an operator with several operands, which are given in `all`. If they aren't all of its
    /// operands `sole` is not set.
    pub(super) fn uninitialized_operand(&mut self, e: &Expr, op: &str, all: &[&Expr], sole: bool) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        let culprit = self.culprit(e);
        let name = self.search_operands(all, &culprit, sole);
        self.warn_undefined(name, op)
    }

    pub(super) fn warn_undefined(&mut self, name: Option<PStr>, op: &str) -> R<()> {
        let name = name.unwrap_or_default();
        let space = if name.is_empty() { "" } else { " " };
        self.warn(pcat!["Use of uninitialized value", space, name, " in ", op])
    }

    /// What gave the undefined value of an expression that has just been evaluated.
    fn culprit(&mut self, e: &Expr) -> Culprit {
        match e {
            Expr::Lex(_) | Expr::My(_) | Expr::Topic | Expr::Pkg(_) => {
                self.scalar_place(e).map_or(Culprit::New, Culprit::Place)
            }
            Expr::Group(n) => Culprit::Group(*n),
            Expr::Index(b) if !matches!(b.0, Array::Deref(..)) => {
                let i = self.simple_value(&b.1).or_else(|| self.undefined_element(&b.1));
                match (self.array(&b.0, false), i) {
                    (Ok(Some(a)), Some(i)) => self.element(a, to_iv(&i)),
                    _ => Culprit::New,
                }
            }
            Expr::Key(b) if !matches!(b.0, Hash::Deref(..)) => {
                let k = self.simple_value(&b.1).or_else(|| self.undefined_element(&b.1));
                match (self.hash(&b.0, false), k) {
                    (Ok(Some(h)), Some(k)) => self.entry(h, objects::text(&k)),
                    _ => Culprit::New,
                }
            }
            // (these elements have no names, but it matters whether they exist)
            Expr::Index(b) => match self.again(e) {
                Some(_) => match (self.array(&b.0, false), self.again(&b.1)) {
                    (Ok(Some(a)), Some(i)) => self.element(a, to_iv(&i)),
                    _ => Culprit::Nothing,
                },
                None => Culprit::New,
            },
            Expr::Key(b) => match self.again(e) {
                Some(_) => match (self.hash(&b.0, false), self.again(&b.1)) {
                    (Ok(Some(h)), Some(k)) => self.entry(h, objects::text(&k)),
                    _ => Culprit::Nothing,
                },
                None => Culprit::New,
            },
            Expr::List(l) => l.last().map_or(Culprit::Nothing, |e| self.culprit(e)),
            Expr::ListSlice(b) => {
                let Some(i) = self.again(&b.1) else { return Culprit::New };
                let list = std::slice::from_ref(&b.0);
                match usize::try_from(i.to_int()).ok().and_then(|i| self.item(list, i)) {
                    Some(item) => self.item_culprit(&item),
                    None => Culprit::Nothing,
                }
            }
            Expr::Cond(b) => match self.again(&b.0) {
                Some(v) => self.culprit(if v.truthy() { &b.1 } else { &b.2 }),
                None => {
                    // (perhaps only one of the two is undefined)
                    let mut undefined = |e| self.again(e).is_none_or(|v| v.is_undef());
                    match (undefined(&b.1), undefined(&b.2)) {
                        (true, false) => self.culprit(&b.1),
                        (false, true) => self.culprit(&b.2),
                        _ => Culprit::New,
                    }
                }
            },
            Expr::Logic(Logic::And, l) => {
                // the first operand that is false
                for e in l {
                    match self.again(e) {
                        Some(v) if v.truthy() => {}
                        Some(_) => return self.culprit(e),
                        None => return Culprit::New,
                    }
                }
                Culprit::New
            }
            Expr::Logic(_, l) => l.last().map_or(Culprit::New, |e| self.culprit(e)),
            Expr::Assign(b) => self.culprit(&b.0),
            Expr::Do(b) => single_statement(b).map_or(Culprit::New, |e| self.culprit(e)),
            Expr::Func(Func::Shift | Func::Pop | Func::Delete, _) => Culprit::New,
            Expr::Func(..) | Expr::Const(_) => Culprit::Nothing,
            _ => Culprit::New,
        }
    }

    /// Element of an array as the origin of an undefined value.
    fn element(&self, a: ArrayRef, i: i64) -> Culprit {
        match self.existing_index(&a, i) {
            Some(i) => Culprit::Place(Place::Index(a, i)),
            None => Culprit::Nothing,
        }
    }

    fn entry(&mut self, h: Sv, k: PStr) -> Culprit {
        match self.hash_exists(&h, &k) {
            Ok(true) => Culprit::Place(Place::Key(h, k)),
            _ => Culprit::Nothing,
        }
    }

    /// Item of a list as the origin of an undefined value.
    pub(super) fn item_culprit(&mut self, item: &Item<'_>) -> Culprit {
        match item {
            Item::Expr(e) => self.culprit(e),
            Item::Index(a, i) => match self.array(a, false) {
                Ok(Some(a)) => self.element(a, *i),
                _ => Culprit::Nothing,
            },
            Item::Key(h, k) => match self.hash(h, false) {
                Ok(Some(h)) => self.entry(h, k.clone()),
                _ => Culprit::Nothing,
            },
        }
    }

    fn scalar_place(&mut self, e: &Expr) -> Option<Place> {
        match e {
            Expr::Lex(s) | Expr::My(s) => Some(Place::Cell(self.cell(*s))),
            Expr::Topic | Expr::Pkg(_) => self.place(e).ok(),
            _ => None,
        }
    }

    /// Search the operands of an operator for the variable that gave an undefined value, in the same
    /// way as `find_uninit_var` in the source of Perl. If only one of them isn't constant it must be
    /// that one.
    pub(super) fn search_operands(&mut self, all: &[&Expr], culprit: &Culprit, sole: bool) -> Option<PStr> {
        let mut variable = all.iter().filter(|e| !matches!(e, Expr::Const(v) if v.is_defined()));
        if let (Some(e), None) = (variable.next(), variable.next()) {
            return self.find_undefined(e, culprit, sole);
        }
        all.iter().find_map(|e| self.find_undefined(e, culprit, false))
    }

    /// Name of the variable in an expression that gave an undefined value. If `sole` isn't set it could
    /// also be a variable somewhere else. An element that doesn't exist is always taken for the culprit
    /// if its subscript is a variable, even if it had nothing to do with the value.
    fn find_undefined(&mut self, e: &Expr, culprit: &Culprit, sole: bool) -> Option<PStr> {
        if !sole && matches!(culprit, Culprit::Nothing) {
            return None;
        }
        match e {
            Expr::Lex(_) | Expr::My(_) | Expr::Topic | Expr::Pkg(_) => {
                let known = |p: &Place| matches!(culprit, Culprit::Place(c) if c.is_same(p));
                if !sole && !self.scalar_place(e).as_ref().is_some_and(known) {
                    return None;
                }
                match e {
                    Expr::Lex(s) | Expr::My(s) => self.slot_name(*s),
                    Expr::Pkg(g) => Some(format!("${}", short_name(&g.name)).into()),
                    _ => Some("$_".into()),
                }
            }
            Expr::Group(n) => {
                (sole || matches!(culprit, Culprit::Group(c) if c == n)).then(|| format!("${n}").into())
            }
            Expr::Special(Special::Match) => sole.then(|| "$&".into()),
            Expr::Array(a) => self.find_in_array(a, None, culprit, sole),
            Expr::Slice(b) => self.find_in_array(&b.0, None, culprit, sole && !is_list(&b.1)),
            Expr::Hash(h) => self.find_in_hash(h, None, culprit, sole),
            Expr::KeySlice(b) => self.find_in_hash(&b.0, None, culprit, sole && !is_list(&b.1)),
            Expr::Index(b) => self.find_in_array(&b.0, Some(&b.1), culprit, sole),
            Expr::Key(b) => self.find_in_hash(&b.0, Some(&b.1), culprit, sole),
            // (Perl doesn't look into the arguments of subroutines)
            Expr::Call(_) | Expr::Method(_) | Expr::Map(_) | Expr::Sort(_) => None,
            Expr::Func(f, l) => {
                let sole = sole && matches!(f, Func::Length | Func::Scalar | Func::Shift | Func::Pop | Func::Delete);
                self.search_operands(&l.iter().collect::<Vec<_>>(), culprit, sole)
            }
            e => self.search_operands(&operands(e), culprit, sole),
        }
    }

    /// Name of the element of an array that gave an undefined value, or that doesn't exist.
    fn find_in_array(&mut self, a: &Array, i: Option<&Expr>, culprit: &Culprit, sole: bool) -> Option<PStr> {
        let name = self.array_name(a)?;
        let array = self.array(a, false).ok()??;
        let found = match culprit {
            Culprit::Place(Place::Index(c, i)) if Rc::ptr_eq(c, &array) => Some(*i as i64),
            _ => None,
        };
        let shown = |i: i64| Some(pcat!["$", name, format!("[{i}]")]);
        if let Some(n) = i.and_then(constant) {
            let n = to_iv(&n);
            let is_it = found.is_some_and(|i| self.existing_index(&array, n) == usize::try_from(i).ok());
            return if sole || is_it { shown(n) } else { None };
        }
        if let Some(i) = found.filter(|_| array.borrow().len() <= MAX_SEARCH + 1) {
            return shown(i);
        }
        if let Some(e) = i.filter(|e| super::ops::is_plain(e)) {
            let n = self.scalar(e).ok()?.to_int();
            if self.existing_index(&array, n).is_none() {
                return shown(n);
            }
        }
        sole.then(|| pcat!["within @", name])
    }

    /// Same for a hash.
    fn find_in_hash(&mut self, h: &Hash, k: Option<&Expr>, culprit: &Culprit, sole: bool) -> Option<PStr> {
        let name = self.hash_name(h)?;
        let hash = self.hash(h, false).ok()??;
        let found = match culprit {
            Culprit::Place(Place::Key(c, k)) if c.addr() == hash.addr() => Some(k.clone()),
            _ => None,
        };
        let shown = |k: &PStr| Some(pcat!["$", name, "{", shown_text(k), "}"]);
        if let Some(k) = k.and_then(constant) {
            let k = objects::text(&k);
            return if sole || found.is_some_and(|f| f == k) { shown(&k) } else { None };
        }
        if let Some(k) = found.filter(|_| self.hash_len(&hash).is_ok_and(|n| n <= MAX_SEARCH)) {
            return shown(&k);
        }
        if let Some(e) = k.filter(|e| super::ops::is_plain(e)) {
            let k = objects::text(&self.scalar(e).ok()?);
            if !self.hash_exists(&hash, &k).unwrap_or(false) {
                return shown(&k);
            }
        }
        sole.then(|| pcat!["within %", name])
    }

    /// The value of an expression that has been evaluated before, if this can be done again without
    /// any effects.
    fn again(&mut self, e: &Expr) -> Option<Sv> {
        if !has_no_effects(e) {
            return None;
        }
        let silent = std::mem::replace(&mut self.silent, true);
        let r = self.scalar(e);
        self.silent = silent;
        r.ok()
    }

    /// Name of an array, without sigil.
    pub(super) fn array_name(&self, a: &Array) -> Option<PStr> {
        match a {
            Array::Lex(s) => Some(self.slot_name(*s)?.slice(1..)),
            Array::Pkg(g) => Some(short_name(&g.name)),
            Array::Args => Some("_".into()),
            _ => None,
        }
    }

    pub(super) fn hash_name(&self, h: &Hash) -> Option<PStr> {
        match h {
            Hash::Lex(s) => Some(self.slot_name(*s)?.slice(1..)),
            Hash::Pkg(g) => Some(short_name(&g.name)),
            _ => None,
        }
    }

    /// Values of a list of subscripts without effects.
    pub(super) fn simple_list(&mut self, e: &Expr) -> Option<Vec<Sv>> {
        match e {
            Expr::List(l) => l.iter().map(|e| self.simple_value(e)).collect(),
            e => Some(vec![self.simple_value(e)?]),
        }
    }

    /// Value of the given subscript if it belongs to the last undefined element.
    fn undefined_element(&self, e: &Expr) -> Option<Sv> {
        let (address, v) = self.undefined.as_ref()?;
        (*address == std::ptr::from_ref(e) as usize).then(|| v.clone())
    }

    /// Value of a subscript that has no effects, so that it can be evaluated again.
    fn simple_value(&mut self, e: &Expr) -> Option<Sv> {
        match e {
            Expr::Const(v) => Some(v.clone()),
            Expr::Lex(_) | Expr::Pkg(_) | Expr::Topic => self.scalar(e).ok(),
            Expr::Unary(UnOp::Neg | UnOp::IntNeg, x) if matches!(**x, Expr::Const(_)) => self.scalar(e).ok(),
            _ => None,
        }
    }
}

/// The operands of an expression in which Perl looks for undefined values.
fn operands(e: &Expr) -> Vec<&Expr> {
    match e {
        Expr::List(l) | Expr::Interp(l) | Expr::Concat(l) | Expr::Logic(_, l) => l.iter().collect(),
        Expr::Binary(_, b) | Expr::Update(_, b) => vec![&b.0, &b.1],
        Expr::Chain(b) => std::iter::once(&b.0).chain(b.1.iter().map(|(_, e)| e)).collect(),
        Expr::Assign(b) | Expr::ListSlice(b) => vec![&b.1, &b.0],
        Expr::Unary(_, x) | Expr::IncDec(_, x) | Expr::Join(x) => vec![x],
        Expr::Cond(b) => vec![&b.0, &b.1, &b.2],
        Expr::Match(m) => match_operands(m.target.as_ref(), &m.pattern),
        Expr::Do(b) => single_statement(b).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The expression in a block that consists of nothing else.
fn single_statement(b: &Block) -> Option<&Expr> {
    match &b.stmts[..] {
        [Stmt { op: StmtOp::Expr(e), .. }] => Some(e),
        _ => None,
    }
}

/// Is this a list with several items?
fn is_list(e: &Expr) -> bool {
    matches!(e, Expr::List(l) if l.len() > 1)
}

/// The operands of a match.
pub(super) fn match_operands<'e>(target: Option<&'e Expr>, p: &'e Pattern) -> Vec<&'e Expr> {
    let mut all = vec![target.unwrap_or(&Expr::Topic)];
    if !p.constant {
        all.push(&p.src);
    }
    all
}

/// The value of a constant subscript.
fn constant(e: &Expr) -> Option<Sv> {
    match e {
        Expr::Const(v) => Some(v.clone()),
        Expr::Unary(UnOp::Neg | UnOp::IntNeg, x) => match &**x {
            Expr::Const(v) => Some(num::neg(v)),
            _ => None,
        },
        _ => None,
    }
}

/// Name of a package variable as it is shown in messages, without sigil.
pub(super) fn short_name(name: &PStr) -> PStr {
    let name = name.strip_prefix(b"main::").unwrap_or(name);
    // (lexical variables of a module are stored under the name of its file)
    match name.iter().position(|&c| c == b'/') {
        Some(i) if i + 1 < name.len() => name[i + 1..].into(),
        _ => name.into(),
    }
}

/// Install another function for warnings (`local $SIG{__WARN__} = ...`), or none. Returns the old value.
pub(in crate::perl) fn replace_warning_handler(handler: Option<Sv>) -> Option<Sv> {
    let Some(Sv::Hash(sig)) = symtab::find(b"main::SIG").and_then(|g| g.used_hash()) else { return None };
    let mut sig = sig.borrow_mut();
    match handler {
        Some(h) => sig.insert("__WARN__".into(), h),
        None => sig.shift_remove(&PStr::from("__WARN__")),
    }
}

/// The function that Perl code installed for warnings or errors.
pub(in crate::perl) fn signal_handler(name: &str) -> Option<Sv> {
    let sig = symtab::find(b"main::SIG")?.used_hash()?;
    let v = sig.get(name);
    (v.is_code() || v.as_pstr().is_some_and(|s| !s.is_empty() && *s != "DEFAULT" && *s != "IGNORE")).then_some(v)
}

/// The start of a string (at most 32 characters) in quotes, as it is shown in messages.
/// (`pv_pretty` in the source of Perl)
pub(in crate::perl) fn shown_text(s: &PStr) -> Vec<u8> {
    let mut out = vec![b'"'];
    // (more isn't needed)
    let chars: Vec<u64> = s.chars().take(33).collect();
    for (i, &c) in chars.iter().enumerate() {
        let shown = match u8::try_from(c) {
            Ok(c @ (b'"' | b'\\')) => vec![b'\\', c],
            Ok(b'\n') => b"\\n".to_vec(),
            Ok(b'\t') => b"\\t".to_vec(),
            Ok(b'\r') => b"\\r".to_vec(),
            Ok(0x0b) => b"\\v".to_vec(),
            Ok(0x0c) => b"\\f".to_vec(),
            Ok(c @ 0x20..=0x7e) => vec![c],
            // (a digit that follows must not become a part of the number)
            Ok(c) if chars.get(i + 1).is_some_and(|c| (0x30..=0x39).contains(c)) => format!("\\{c:03o}").into_bytes(),
            Ok(c) => format!("\\{c:o}").into_bytes(),
            Err(_) => format!("\\x{{{c:x}}}").into_bytes(),
        };
        if out.len() - 1 + shown.len() > 32 {
            out.extend_from_slice(b"\"...");
            return out;
        }
        out.extend(shown);
    }
    out.push(b'"');
    out
}

/// The text of an error, for functions that return strings.
pub(in crate::perl) fn error_text(c: Ctl) -> PStr {
    match c {
        Ctl::Die(v) => objects::text(&v),
        Ctl::Return(_) => "Can't return outside a subroutine".into(),
        Ctl::Goto(_) => "Can't goto subroutine outside a subroutine".into(),
        Ctl::Jump(j, Some(label)) => format!("Label not found for \"{} {label}\"", j.name()).into(),
        Ctl::Jump(j, None) => format!("Can't \"{}\" outside a loop block", j.name()).into(),
    }
}

#[cfg(test)]
mod tests {
    use crate::perl::eval::{compile, run, Vars};
    use crate::perl::collect_warnings;
    use crate::ExifTool;

    /// The variables that are named in warnings about undefined values, and the operation. The results
    /// are those of Perl 5.34.
    #[test]
    fn names_of_undefined_variables() {
        const START: &str = r#"
            no warnings 'redefine';
            sub foo { return $_[0] }
            my ($a, $b, $c) = ("k");
            my %h = (1 => "L", u => undef);
            my @h = (7, undef);
            my ($i, $u, $o, $t) = (5, "u", 1, "abc");
            my $s = { x => undef };
            my @a = (1);
            $a[3] = 2;
            my ($x, @e);
        "#;
        let cases: &[(&str, &str, &[&str])] = &[
            ("$h{$a} . $b", "concatenation (.) or string", &["", r#"$h{"k"}"#]),
            (r#"$h{$a} . "x""#, "concatenation (.) or string", &[r#"$h{"k"}"#]),
            ("$h{$a} . $i", "concatenation (.) or string", &[""]),
            ("$b . $h{$a}", "concatenation (.) or string", &["$b", ""]),
            ("$h{k} . $b", "concatenation (.) or string", &["", "$b"]),
            ("$h{$u} . $b", "concatenation (.) or string", &[r#"$h{"u"}"#, "$b"]),
            ("$h[$i] . $b", "concatenation (.) or string", &["", "$h[5]"]),
            (r#"$h{$a.""} . $b"#, "concatenation (.) or string", &["", "$b"]),
            (r#"$h{$a.""} . 1"#, "concatenation (.) or string", &["within %h"]),
            ("$$s{$a} . $b", "concatenation (.) or string", &["", "$b"]),
            ("($h{$a} || $i) . $b", "concatenation (.) or string", &[r#"$h{"k"}"#]),
            ("($o ? $i : $h{$a}) . $b", "concatenation (.) or string", &[r#"$h{"k"}"#]),
            ("($b ? 1 : $h{$a}) . $i", "concatenation (.) or string", &[""]),
            ("(foo(1) ? $b : 1) . $i", "concatenation (.) or string", &["$b"]),
            (r#"lc($h{$a} || "") . $b"#, "concatenation (.) or string", &[r#"$h{"k"}"#]),
            ("foo($h{$a}) . $b", "concatenation (.) or string", &["", "$b"]),
            ("foo($b) . $h{$a}", "concatenation (.) or string", &[r#"$h{"k"}"#, ""]),
            ("($x = $b) . $i", "concatenation (.) or string", &["$x"]),
            ("$h{$a} + $b", "addition (+)", &[r#"$h{"k"}"#, ""]),
            ("$b + $h{$a}", "addition (+)", &["", "$b"]),
            ("($h{$a} || 1) == $b", "numeric eq (==)", &[r#"$h{"k"}"#]),
            ("$b x $i", "repeat (x)", &[""]),
            ("$h{$a} x $i", "repeat (x)", &[r#"$h{"k"}"#]),
            ("$x .= $h{$a}", "concatenation (.) or string", &[r#"$h{"k"}"#]),
            (r#"$t .= "$b""#, "concatenation (.) or string", &["$b"]),
            ("$x += $h{$a}", "addition (+)", &[""]),
            (r#""$i $h{$a} $b""#, "concatenation (.) or string", &["", r#"$h{"k"}"#]),
            (r#"sprintf("%d %d", $h{$a}, $i)"#, "sprintf", &[r#"$h{"k"}"#]),
            (r#"sprintf("%d %d", $h{zz}, $i)"#, "sprintf", &[""]),
            (r#"sprintf("%s %s", $i, $a[1])"#, "sprintf", &["$a[1]"]),
            (r#"sprintf("%s %s", @h[0, 1])"#, "sprintf", &["$h[1]"]),
            (r#"sprintf("%s %s %s", @a[0, 9], $i)"#, "sprintf", &["$a[9]"]),
            (r#"sprintf("%s %s %s", @h{1, "z"}, $i)"#, "sprintf", &[r#"$h{"z"}"#]),
            (r#"join(" ", $h{$a}, $b)"#, "join or string", &["", r#"$h{"k"}"#]),
            (r#"join(" ", $h{$a}, $i)"#, "join or string", &[""]),
            (r#"join(" ", @h, $b)"#, "join or string", &["$h[1]", "$b"]),
            (r#"join(" ", @a)"#, "join or string", &["within @a", "within @a"]),
            (r#"join(" ", @a, $i)"#, "join or string", &["", ""]),
            (r#"join(" ", @h[0, 1, 5])"#, "join or string", &["$h[1]", ""]),
            ("join($b, $i, 2)", "join or string", &["$b"]),
            (r#""@a""#, "join or string", &["", ""]),
            (r#""$a[1] $a[3]""#, "concatenation (.) or string", &[""]),
            ("$a[1] . 1", "concatenation (.) or string", &["$a[1]"]),
            ("$a[$o] . $b", "concatenation (.) or string", &["", "$a[1]"]),
            ("$a[$o+0] . 1", "concatenation (.) or string", &["within @a"]),
            (r#"$#a = 5; "$a[5] $a[3]""#, "concatenation (.) or string", &[""]),
            (r#"$a[1] = undef; "$a[1] $a[3]""#, "concatenation (.) or string", &["$a[1]"]),
            (r#"my @b = @a; "$b[1] $b[3]""#, "concatenation (.) or string", &["$b[1]"]),
            // (Perl doesn't search in long arrays)
            (r#"$a[1000] = 1; $a[$o] = undef; "$a[$o] $i""#, "concatenation (.) or string", &["$a[1]"]),
            (r#"$a[1001] = 1; $a[$o] = undef; "$a[$o] $i""#, "concatenation (.) or string", &[""]),
            (r#"$a[1001] = 1; $a[$o] = undef; $a[$o] . "x""#, "concatenation (.) or string", &["within @a"]),
            ("length($b) + 1", "addition (+)", &["$b"]),
            ("length($b) + $i", "addition (+)", &[""]),
            ("shift(@e) . 1", "concatenation (.) or string", &["within @e"]),
            ("(1, $b)[1] . 1", "concatenation (.) or string", &["$b"]),
            ("($i, $h{$a})[$o] . $i", "concatenation (.) or string", &[""]),
            ("$h{$a} =~ /x/", "pattern match (m//)", &[r#"$h{"k"}"#]),
            ("$h{$a} =~ /$t/", "pattern match (m//)", &[""]),
            ("$b =~ /$t/", "pattern match (m//)", &["$b"]),
            ("$h{$a} =~ s/x/y/", "substitution (s///)", &[r#"$h{"k"}"#]),
            // (the value is converted twice if it matches)
            ("$h{$a} =~ s/^/y/", "substitution (s///)", &[r#"$h{"k"}"#, r#"$h{"k"}"#]),
            ("$h{$a} =~ s/^/y/r", "substitution (s///)", &[r#"$h{"k"}"#, ""]),
            ("$b =~ tr/x/y/", "transliteration (tr///)", &["$b"]),
            ("$h{$u} =~ tr/x/y/", "transliteration (tr///)", &[""]),
            ("$t =~ s/a/$b/", "substitution (s///)", &["$b"]),
            ("$t =~ s/a/$h{$a}/", "substitution iterator", &[r#"$h{"k"}"#]),
            ("$t =~ s/(b)|(x)/$2/", "substitution (s///)", &["$2"]),
            ("$t =~ s/(b)/$h{$1} || $b/e", "substitution iterator", &["$b"]),
            ("$t =~ /$i $h{$a} $b/", "regexp compilation", &["", r#"$h{"k"}"#]),
            ("substr($t, $h{$a}, 1)", "substr", &[""]),
            ("atan2($i, $h{$a})", "atan2", &[""]),
            ("@h{$b, $c}", "hash slice", &["$b", "$c"]),
        ];
        for (code, op, names) in cases {
            let (_, warnings) = collect_warnings(|| {
                let prog = compile(format!("{START}{code}").as_bytes()).unwrap();
                run(&mut ExifTool::new(), &prog, &mut Vars::new()).unwrap()
            });
            let warnings: Vec<String> = warnings.iter().map(|w| w.to_text().into_owned()).collect();
            let found: Vec<&str> = warnings
                .iter()
                .map(|w| {
                    let end = format!(" in {op} at (eval ");
                    let w = w.strip_prefix("Use of uninitialized value").unwrap_or_else(|| panic!("{code}: {w}"));
                    w.split_once(&end).unwrap_or_else(|| panic!("{code}: {w}")).0.trim_start()
                })
                .collect();
            assert_eq!(found, *names, "{code}");
        }
    }
}
