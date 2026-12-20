// SPDX-License-Identifier: GPL-3.0-or-later
//! Errors and warnings.

use super::{Ctl, Interp, Want, R};
use crate::perl::ast::*;
use crate::perl::symtab;
use crate::perl::{num, objects, PStr, Sv};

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
            if let Ok(code) = self.code_of(&handler) {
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

    /// Call the function for errors (`$SIG{__DIE__}`), if there is one. Returns the error to use.
    pub(in crate::perl) fn died(&mut self, e: Box<Ctl>) -> Box<Ctl> {
        let (Ctl::Die(v), Some(handler)) = (&*e, signal_handler("__DIE__")) else { return e };
        let Ok(code) = self.code_of(&handler) else { return e };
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
            Sv::Str(s) if !num::looks_like_number(s) => self.not_a_number(s, op),
            _ => Ok(()),
        }
    }

    fn not_a_number(&mut self, s: &PStr, op: &str) -> R<()> {
        if !self.warnings_enabled() {
            return Ok(());
        }
        // Perl remembers the numeric value of a string, and doesn't warn again
        if self.not_numbers.iter().any(|o| o.as_ptr() == s.as_ptr() && o.len() == s.len()) {
            return Ok(());
        }
        self.not_numbers.push(s.clone());
        let msg = [b"Argument \"", &num::displayed(s)[..], b"\" isn't numeric in ", op.as_bytes()].concat();
        self.warn(msg)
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
            Expr::Func(Func::Scalar | Func::Lc | Func::Uc | Func::Lcfirst | Func::Ucfirst, l) if l.len() == 1 => {
                self.name_of(&l[0], sole)
            }
            Expr::Index(b) => {
                let name = match &b.0 {
                    Array::Lex(s) => self.slot_name(*s)?.slice(1..),
                    Array::Pkg(g) => short_name(&g.name),
                    Array::Args => "_".into(),
                    _ => return None,
                };
                let i = self.simple_value(&b.1).map(|v| v.to_int());
                let array = self.array(&b.0, false).ok()??;
                let exists = i.is_some_and(|i| super::vars::at(&array.borrow(), i).is_some());
                match i {
                    Some(i) if exists || sole && matches!(b.1, Expr::Const(_)) => Some(format!("${name}[{i}]").into()),
                    _ => sole.then(|| format!("within @{name}").into()),
                }
            }
            Expr::Key(b) => {
                let name = match &b.0 {
                    Hash::Lex(s) => self.slot_name(*s)?.slice(1..),
                    Hash::Pkg(g) => short_name(&g.name),
                    _ => return None,
                };
                let k = self.simple_value(&b.1).map(|k| objects::text(&k));
                let hash = self.hash(&b.0, false).ok()??;
                let exists = k.as_ref().is_some_and(|k| self.hash_exists(&hash, k));
                match k {
                    Some(k) if exists || sole && matches!(b.1, Expr::Const(_)) => {
                        Some([b"$", &name[..], b"{", &shown_key(&k), b"}"].concat().into())
                    }
                    _ => sole.then(|| format!("within %{name}").into()),
                }
            }
            _ => None,
        }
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

/// A hash key in the name of an element (at most 32 characters), in quotes.
fn shown_key(k: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    for &c in k.iter().take(32) {
        match c {
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', c]),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\r' => out.extend_from_slice(b"\\r"),
            0x20..=0x7e => out.push(c),
            c => out.extend_from_slice(format!("\\{c:o}").as_bytes()),
        }
    }
    out.extend_from_slice(if k.len() > 32 { b"\"..." } else { b"\"" });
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
