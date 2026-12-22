// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of Perl's modules that are written in Rust, and work with the interpreter.
//!
//! In Perl they are written in C ("XS"). They have some things in common: a message about the wrong number of
//! arguments, and warnings that don't say which variable is undefined.

use super::{Ctl, Interp, Out, Want, R};
use crate::pcat;
use crate::perl::pstr::Part;
use crate::perl::io::FileHandle;
use crate::perl::{num, open, overload, symtab, CodeRef, PStr, Sv};
use std::rc::Rc;

/// A function that is called with its arguments, which it may change if it is declared as `Args`.
type Run = fn(&mut Interp, &mut Vec<Sv>, Want) -> R<Out>;

/// A function that needs the interpreter, for example because it calls other code.
#[derive(Clone, Copy)]
pub struct NativeFn {
    /// The arguments as Perl shows them in its messages: "str, base = 0" or "block, ...".
    usage: &'static str,
    min: usize,
    max: usize,
    run: Run,
}

impl NativeFn {
    pub(in crate::perl) const fn new(usage: &'static str, run: Run) -> NativeFn {
        let (min, max) = arity(usage.as_bytes());
        NativeFn { usage, min, max, run }
    }
}

/// The smallest and largest number of arguments. Those with a default value (`base = 0`) can be left out.
const fn arity(usage: &[u8]) -> (usize, usize) {
    if usage.is_empty() {
        return (0, 0);
    }
    let (mut count, mut optional, mut i) = (1, 0, 0);
    while i < usage.len() {
        match usage[i] {
            b',' => count += 1,
            b'=' => optional += 1,
            b'.' => return (count - 1, usize::MAX),
            _ => {}
        }
        i += 1;
    }
    (count - optional, count)
}

/// Results of native functions.
pub(in crate::perl) mod result {
    use super::{Out, PStr, Sv, Want, R};
    use crate::perl::io;

    pub fn value(v: impl Into<Sv>) -> R<Out> {
        Ok(Out::Scalar(v.into()))
    }

    /// A floating point number, even if it has no fraction.
    pub fn number(n: f64) -> R<Out> {
        Ok(Out::Scalar(Sv::Num(n)))
    }

    pub fn boolean(b: bool) -> R<Out> {
        Ok(Out::Scalar(Sv::bool(b)))
    }

    pub fn list(l: Vec<Sv>) -> R<Out> {
        Ok(Out::List(l))
    }

    /// A list, or the number of its items in scalar context.
    pub fn counted(l: Vec<Sv>, want: Want) -> R<Out> {
        Ok(if want == Want::List { Out::List(l) } else { Out::Scalar(l.len().into()) })
    }

    /// The result of a system call: undefined after an error, and "0 but true" for 0.
    pub fn status(n: i64) -> R<Out> {
        Ok(Out::Scalar(match n {
            -1 => {
                io::set_error(&std::io::Error::last_os_error());
                Sv::Undef
            }
            0 => PStr::from_static(b"0 but true").into(),
            n => Sv::Int(n),
        }))
    }
}

impl Interp<'_> {
    /// Call a native function that needs the interpreter.
    pub(super) fn run_native_fn(&mut self, name: &str, f: &NativeFn, args: &mut Vec<Sv>, want: Want) -> R<Out> {
        if args.len() < f.min || args.len() > f.max {
            return Err(self.usage(name, f.usage));
        }
        (f.run)(self, args, want)
    }

    /// The error for a wrong number of arguments.
    pub(in crate::perl) fn usage(&self, name: &str, usage: &str) -> Box<Ctl> {
        self.die(format!("Usage: {name}({usage})"))
    }

    /// Warn about an argument that isn't defined or isn't a number, as Perl does within a function in C.
    fn check_argument(&mut self, v: &Sv, as_number: bool) -> R<()> {
        match v {
            Sv::Undef if self.warnings_enabled() => self.warn("Use of uninitialized value in subroutine entry"),
            Sv::Str(s) if as_number && !num::looks_like_number(s) && !self.used_as_number(s) => {
                self.warn(pcat!["Argument \"", num::displayed(s), "\" isn't numeric in subroutine entry"])
            }
            _ => Ok(()),
        }
    }

    /// An argument as a floating point number.
    pub(in crate::perl) fn nv(&mut self, v: &Sv) -> R<f64> {
        if let Sv::Num(n) = v {
            return Ok(*n);
        }
        self.check_argument(v, true)?;
        Ok(if overload::may_have(v) { self.number(v)?.to_num() } else { v.to_num() })
    }

    /// An argument as an integer.
    pub(in crate::perl) fn iv(&mut self, v: &Sv) -> R<i64> {
        if let Sv::Int(n) = v {
            return Ok(*n);
        }
        self.check_argument(v, true)?;
        Ok(if overload::may_have(v) { num::to_iv(&self.number(v)?) } else { num::to_iv(v) })
    }

    /// An argument as a number that keeps its kind.
    pub(in crate::perl) fn numeric(&mut self, v: &Sv) -> R<Sv> {
        self.check_argument(v, true)?;
        if overload::may_have(v) { self.number(v) } else { Ok(v.numify()) }
    }

    /// An argument as a string.
    pub(in crate::perl) fn pv(&mut self, v: &Sv) -> R<PStr> {
        if let Sv::Str(s) = v {
            return Ok(s.clone());
        }
        self.check_argument(v, false)?;
        self.text(v)
    }

    /// An argument as binary data. There may be no characters above 0xff.
    pub(in crate::perl) fn pv_bytes(&mut self, v: &Sv) -> R<PStr> {
        self.pv(v)?.downgraded().ok_or_else(|| self.error("Wide character in subroutine entry"))
    }

    /// The file handle of an argument, which can also be a name in the package that calls the function.
    pub(in crate::perl) fn file_or_none(&self, v: &Sv) -> Option<Rc<FileHandle>> {
        open::handle(v, &|name| symtab::find(&self.full_name(name))).ok()
    }

    /// Same as [`Interp::file_or_none`], but it is an error if there is none (`sv_2io`).
    pub(in crate::perl) fn file_argument(&mut self, v: &Sv) -> R<Rc<FileHandle>> {
        let file = open::handle(v, &|name| symtab::find(&self.full_name(name)));
        file.map_err(|message| self.error(message))
    }

    /// Same as [`Interp::file_argument`], but there is no result if the file isn't open.
    pub(in crate::perl) fn open_file_argument(&mut self, v: &Sv) -> R<Option<Rc<FileHandle>>> {
        Ok(Some(self.file_argument(v)?).filter(|h| h.is_open()))
    }

    /// Are warnings of this category enabled where the function is called?
    pub(in crate::perl) fn warns_about(&self, category: &str) -> bool {
        !self.silent && self.line.warnings.allow_name(category)
    }

    /// A warning with the position of the call. (See [`Interp::warns_about`] for those that can be disabled.)
    pub(in crate::perl) fn warning(&mut self, message: impl Part) -> R<()> {
        self.issue_warning(pcat![message, self.at_line()])
    }

    /// The code of a reference to a subroutine, or an error.
    pub(in crate::perl) fn code_argument(&mut self, v: Option<&Sv>) -> R<CodeRef> {
        match v {
            Some(Sv::Code(c)) => Ok(c.clone()),
            Some(v) if v.is_ref() => self.code_of(v, true).map_err(|_| self.die("Not a subroutine reference")),
            _ => Err(self.die("Not a subroutine reference")),
        }
    }

    /// Call code without arguments in scalar context.
    pub(in crate::perl) fn test(&mut self, code: &CodeRef) -> R<Sv> {
        Ok(self.call_code(code, Vec::new(), Want::Scalar)?.into_scalar())
    }

    /// Call a subroutine, method or closure from native code.
    pub(in crate::perl) fn call_sub(&mut self, code: &CodeRef, args: Vec<Sv>, want: Want) -> R<Out> {
        self.call_code(code, args, want)
    }

    /// The name of the package whose code calls this function.
    pub(in crate::perl) fn calling_package(&self) -> Rc<str> {
        self.package()
    }

    /// The position of the call of the subroutine that is running.
    pub(in crate::perl) fn caller_position(&self) -> Vec<u8> {
        match self.callers.last() {
            Some(c) => [b" at ", c.file.as_bytes(), b" line ", c.line.to_string().as_bytes()].concat(),
            None => self.at_line().strip_suffix(b".\n").unwrap_or_default().to_vec(),
        }
    }

    /// An error with the position of the call, unless it ends with a new line.
    pub(in crate::perl) fn error(&self, message: impl Part) -> Box<Ctl> {
        let message = pcat![message];
        if message.ends_with(b"\n") { Box::new(Ctl::Die(Sv::Str(message))) } else { self.die(message) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_arguments() {
        assert_eq!(arity(b""), (0, 0));
        assert_eq!(arity(b"x"), (1, 1));
        assert_eq!(arity(b"str, base = 0"), (1, 2));
        assert_eq!(arity(b"block, ..."), (1, usize::MAX));
        assert_eq!(arity(b"..."), (0, usize::MAX));
    }
}
