// SPDX-License-Identifier: GPL-3.0-or-later
//! Errors and warnings.

use super::{Ctl, Interp, Place, Want, R};
use crate::perl::ast::*;
use crate::perl::parser::{self, FreeVar, Note};
use crate::perl::symtab::{self, Sigil};
use crate::perl::{num, objects, PStr, Sv};
use std::cell::RefCell;
use std::collections::VecDeque;

thread_local! {
    /// Strings in variables that have been used as numbers although they aren't.
    static NOT_NUMBERS: RefCell<VecDeque<PStr>> = const { RefCell::new(VecDeque::new()) };
}

impl Interp<'_> {
    /// Position of the current statement, for messages: " at (eval 1) line 1.\n".
    pub(super) fn at_line(&self) -> Vec<u8> {
        let mut text = format!(" at {} line {}", self.frame.file, self.line).into_bytes();
        text.extend(crate::perl::io::last_line_read());
        text.extend_from_slice(b".\n");
        text
    }

    /// An error with the current position.
    pub(super) fn die(&self, msg: impl AsRef<[u8]>) -> Box<Ctl> {
        Box::new(Ctl::Die(Sv::from([msg.as_ref(), &self.at_line()].concat())))
    }

    /// Issue a warning with the current position, unless warnings are disabled.
    pub(super) fn warn(&mut self, msg: impl AsRef<[u8]>) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        let text = [msg.as_ref(), &self.at_line()].concat();
        self.issue_warning(text.into())
    }

    pub(in crate::perl) fn warnings_enabled(&self) -> bool {
        symtab::warnings_enabled() && self.frame.body.as_ref().is_none_or(|b| b.warn)
    }

    /// Print a warning, or pass it to the function that Perl code installed for this
    /// (`$SIG{__WARN__}`).
    pub(in crate::perl) fn issue_warning(&mut self, text: PStr) -> R<()> {
        if let Some(handler) = signal_handler("__WARN__") {
            if let Ok(code) = self.code_of(&handler, false) {
                // (warnings issued by the handler itself are printed)
                let sig = symtab::glob(b"main::SIG").hash();
                self.hash_set(&sig, "__WARN__".into(), Sv::Undef);
                let r = self.call_code(&code, vec![Sv::Str(text)], Want::Void);
                self.hash_set(&sig, "__WARN__".into(), handler);
                return r.map(drop);
            }
        } else if self.hash_exists(&symtab::glob(b"main::SIG").hash(), &"__WARN__".into()) {
            // (`local $SIG{__WARN__} = undef` stops ExifTool from catching the warning)
            crate::perl::print_warning(&text);
            return Ok(());
        }
        crate::perl::warn(text);
        Ok(())
    }

    /// Issue the warnings that Perl gives when it compiles code, and stop if the code has errors.
    /// `free` are the variables that it expects, and `missing` those that don't exist.
    pub(in crate::perl) fn read_notes(&mut self, notes: &[Note], free: &[FreeVar], missing: &[usize]) -> R<()> {
        let file = self.frame.file.clone();
        let mut failed = Vec::new();
        for n in notes {
            match n {
                Note::Warning(w) => {
                    if symtab::warnings_enabled() {
                        self.issue_warning(w.clone())?;
                    }
                }
                Note::Unintended { name, line } => {
                    let is_it = |i: &usize| free.get(*i).is_some_and(|f| f.sigil == Sigil::Array && f.name == *name);
                    if symtab::warnings_enabled() && missing.iter().any(is_it) {
                        let msg = parser::unintended_message(name);
                        self.issue_warning(format!("{msg} at {file} line {line}.\n").into())?;
                    }
                }
                Note::Error(e) => failed.extend_from_slice(e),
                Note::Unknown { var, line } => {
                    if let Some(f) = free.get(*var).filter(|_| missing.contains(var)) {
                        failed.extend_from_slice(parser::undeclared_message(f.sigil, &f.name, &file, *line).as_bytes());
                    }
                }
            }
        }
        if failed.is_empty() { Ok(()) } else { Err(Box::new(Ctl::Die(Sv::from(failed)))) }
    }

    /// Call the function for errors (`$SIG{__DIE__}`), if there is one. Returns the error to use.
    pub(in crate::perl) fn died(&mut self, e: Box<Ctl>) -> Box<Ctl> {
        let (Ctl::Die(v), Some(handler)) = (&*e, signal_handler("__DIE__")) else { return e };
        let Ok(code) = self.code_of(&handler, false) else { return e };
        let sig = symtab::glob(b"main::SIG").hash();
        self.hash_set(&sig, "__DIE__".into(), Sv::Undef);
        let r = self.call_code(&code, vec![v.clone()], Want::Void);
        self.hash_set(&sig, "__DIE__".into(), handler);
        match r {
            Err(new) if matches!(*new, Ctl::Die(_)) => new,
            _ => e,
        }
    }

    // ---- operands that are undefined or not numeric ------------------------------------------

    /// Warn if the value of an operand isn't a number. `e` is the operand, and `op` describes the
    /// operator.
    pub(super) fn check_number(&mut self, v: &Sv, e: &Expr, op: &str) -> R<()> {
        self.check_operand(v, e, op, true)
    }

    /// Same, where `sole` says that no other operand could be undefined.
    pub(super) fn check_operand(&mut self, v: &Sv, e: &Expr, op: &str, sole: bool) -> R<()> {
        match v {
            Sv::Int(_) | Sv::Num(_) | Sv::Uint(_) => Ok(()),
            Sv::Undef => self.uninitialized(e, op, sole),
            Sv::Str(s) if !num::looks_like_number(s) => {
                // ($1 is a new value each time)
                if !matches!(e, Expr::Group(_)) && self.used_as_number(s) {
                    return Ok(());
                }
                self.not_a_number(s, Some(e), op)
            }
            _ => Ok(()),
        }
    }

    /// Has this string been used as a number before? Perl keeps the numeric value together with
    /// the string and all its later copies, and doesn't warn again.
    pub(super) fn used_as_number(&self, s: &PStr) -> bool {
        let is_it = |o: &PStr| o.as_ptr() == s.as_ptr() && o.len() == s.len();
        // (the result of a comparison is an empty string with the value 0)
        Sv::is_false_string(s) || self.not_numbers.iter().any(is_it) || NOT_NUMBERS.with_borrow(|l| l.iter().any(is_it))
    }

    /// A string that Perl makes anew, although it is the same as an existing one. It causes a
    /// warning again if it is used as a number.
    pub(super) fn new_text(&self, s: PStr) -> PStr {
        if s.is_empty() {
            PStr::EMPTY
        } else if self.used_as_number(&s) {
            PStr::copy_from(&s)
        } else {
            s
        }
    }

    /// Warn about a string that is used as a number. `e` is where the string comes from.
    pub(super) fn not_a_number(&mut self, s: &PStr, e: Option<&Expr>, op: &str) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        let place = e.filter(|e| super::calls::is_variable(e)).and_then(|e| self.place(e).ok());
        self.remember_number(s, place);
        let msg = [b"Argument \"", &num::displayed(s)[..], b"\" isn't numeric in ", op.as_bytes()].concat();
        self.warn(msg)
    }

    /// Make sure that there is only one warning for the value of a variable. Other variables that
    /// have the same string already aren't affected, so this one gets its own.
    pub(super) fn remember_number(&mut self, s: &PStr, place: Option<Place>) {
        if let Some(p @ (Place::Cell(_) | Place::Index(..) | Place::Key(Sv::Hash(_) | Sv::Et, _))) = place {
            let current = matches!(self.load(&p), Ok(Sv::Str(now)) if now.as_ptr() == s.as_ptr() && now.len() == s.len());
            // (empty strings have no address of their own)
            let own = if s.is_empty() { Sv::bool(false).to_pstr() } else { PStr::copy_from(s) };
            if current && self.store(&p, Sv::Str(own.clone())).is_ok() && !s.is_empty() {
                NOT_NUMBERS.with_borrow_mut(|l| {
                    if l.len() >= 200 {
                        l.pop_front();
                    }
                    l.push_back(own);
                });
                return;
            }
        }
        if !s.is_empty() {
            self.not_numbers.push(s.clone());
        }
    }

    /// Warn that an undefined value is used.
    pub(super) fn uninitialized(&mut self, e: &Expr, op: &str, sole: bool) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        let name = self.name_of(e, sole).unwrap_or_default();
        let space: &[u8] = if name.is_empty() { b"" } else { b" " };
        self.warn([b"Use of uninitialized value", space, &name, b" in ", op.as_bytes()].concat())
    }

    /// Name of the variable that gave an undefined value, if this is obvious. An element that
    /// doesn't exist is only named if there is no other candidate (`sole`).
    fn name_of(&mut self, e: &Expr, sole: bool) -> Option<PStr> {
        match e {
            Expr::Lex(s) | Expr::My(s) => self.slot_name(*s),
            Expr::Topic => Some("$_".into()),
            Expr::Pkg(g) => Some(format!("${}", short_name(&g.name)).into()),
            Expr::Group(n) => Some(format!("${n}").into()),
            Expr::Special(Special::Match) => Some("$&".into()),
            Expr::List(l) if l.len() == 1 => self.name_of(&l[0], sole),
            Expr::Func(Func::Scalar | Func::Length, l) if l.len() == 1 => self.name_of(&l[0], sole),
            Expr::Index(b) => {
                let name = self.array_name(&b.0)?;
                let array = self.array(&b.0, false).ok()??;
                let simple = self.simple_value(&b.1);
                let i = simple.clone().or_else(|| self.undefined_element(&b.1))?.to_int();
                let exists = super::vars::at(&array.borrow(), i).is_some() && !self.is_hole(&b.0, i);
                if exists || sole && simple.is_some() {
                    return Some(format!("${name}[{i}]").into());
                }
                sole.then(|| format!("within @{name}").into())
            }
            Expr::Key(b) => {
                let name = self.hash_name(&b.0)?;
                let hash = self.hash(&b.0, false).ok()??;
                let simple = self.simple_value(&b.1);
                let k = objects::text(&simple.clone().or_else(|| self.undefined_element(&b.1))?);
                if self.hash_exists(&hash, &k) || sole && simple.is_some() {
                    return Some([b"$", &name[..], b"{", &shown_text(&k), b"}"].concat().into());
                }
                sole.then(|| format!("within %{name}").into())
            }
            // the operand that gave the value
            Expr::Cond(b) => {
                let undefined = |p: &mut Self, e: &Expr| match e {
                    Expr::Const(v) => v.is_undef(),
                    e if super::ops::is_plain(e) => p.scalar(e).is_ok_and(|v| v.is_undef()),
                    _ => true,
                };
                match (undefined(self, &b.1), undefined(self, &b.2)) {
                    (true, false) => self.name_of(&b.1, false),
                    (false, true) => self.name_of(&b.2, false),
                    _ => None,
                }
            }
            Expr::Logic(op, l) => {
                if *op == Logic::And {
                    for e in l {
                        if super::ops::is_plain(e) && self.scalar(e).is_ok_and(|v| v.is_undef()) {
                            return self.name_of(e, false);
                        }
                    }
                }
                self.name_of(l.last()?, false)
            }
            _ => None,
        }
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
            Expr::Unary(UnOp::Neg, x) if matches!(**x, Expr::Const(_)) => self.scalar(e).ok(),
            _ => None,
        }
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

/// The function that Perl code installed for warnings or errors.
fn signal_handler(name: &str) -> Option<Sv> {
    let sig = symtab::find(b"main::SIG")?.used_hash()?;
    let v = sig.get(name);
    (v.is_code() || v.as_pstr().is_some_and(|s| !s.is_empty() && *s != "DEFAULT" && *s != "IGNORE")).then_some(v)
}

/// The start of a string (at most 32 characters) in quotes, as it is shown in messages.
/// (`pv_pretty` in the source of Perl)
pub(in crate::perl) fn shown_text(s: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    for (i, &c) in s.iter().enumerate() {
        let shown = match c {
            b'"' | b'\\' => vec![b'\\', c],
            b'\n' => b"\\n".to_vec(),
            b'\t' => b"\\t".to_vec(),
            b'\r' => b"\\r".to_vec(),
            0x0b => b"\\v".to_vec(),
            0x0c => b"\\f".to_vec(),
            0x20..=0x7e => vec![c],
            // (a digit that follows must not become a part of the number)
            c if s.get(i + 1).is_some_and(u8::is_ascii_digit) => format!("\\{c:03o}").into_bytes(),
            c => format!("\\{c:o}").into_bytes(),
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
        Ctl::Jump(j, Some(label)) => format!("Label not found for \"{} {label}\"", jump_name(j)).into(),
        Ctl::Jump(j, None) => format!("Can't \"{}\" outside a loop block", jump_name(j)).into(),
    }
}

pub(super) fn jump_name(j: Jump) -> &'static str {
    match j {
        Jump::Next => "next",
        Jump::Last => "last",
        Jump::Redo => "redo",
    }
}
