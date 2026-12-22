// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of Perl that ExifTool depends on.
//!
//! Tag tables contain thousands of small Perl expressions, users write more of
//! them on the command line and in configuration files, and much of ExifTool's
//! output format is simply how Perl prints things. This module provides those
//! semantics natively: values, numbers, regular expressions, `sprintf`,
//! `pack`/`unpack`, and an interpreter for the expressions themselves.

pub mod ast;
pub mod brotli;
mod buffer;
pub mod bunzip2;
mod descriptor;
mod destroy;
mod dumper;
pub mod encodings;
pub mod eval;
mod features;
pub(crate) mod file_names;
pub(crate) mod glob;
mod interp;
pub(crate) mod io;
mod layers;
mod library;
pub mod lzma;
pub(crate) mod members;
pub(crate) mod modules;
pub mod num;
pub(crate) mod objects;
mod open;
mod overload;
pub mod pack;
mod picture;
pub mod parser;
mod prototypes;
pub mod programs;
pub mod pstr;
pub mod regex;
pub mod sprintf;
mod stack;
pub mod stat;
pub(crate) mod stream;
pub mod strptime;
pub mod sv;
pub mod symtab;
mod system;
pub use system::is_copy as is_copied_process;
pub mod time;
pub mod tr;
mod undefined;
pub mod unicode;
pub mod utf8;
pub mod var;
mod version;
pub mod warnings;
pub mod wide;
pub mod zlib;

pub(crate) use io::{at_exit, exit_after_death};
pub use interp::NativeFn;
pub use members::EtPart;
pub use pack::{pack, unpack, unpack1};
pub use pstr::PStr;
pub use regex::{Captures, Regex};
pub use sprintf::sprintf;
pub use sv::{ArrayRef, HashRef, Hv, ScalarRef, Sv};
pub use var::Var;

use crate::engine::registry::SubDef;
use std::rc::Rc;

thread_local! {
    static CATCHING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static DIED: std::cell::RefCell<Option<PStr>> = const { std::cell::RefCell::new(None) };
    static COLLECTED: std::cell::RefCell<Option<Vec<PStr>>> = const { std::cell::RefCell::new(None) };
    /// Names of recursive subroutines, and how many calls of them are active.
    static CALLS: std::cell::RefCell<Vec<(&'static str, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `die` in a function that is called from an expression by its Perl name. The function
/// returns the result of this one, and the interpreter calls [`take_die`].
pub fn die(msg: PStr) -> Sv {
    DIED.set(Some(msg));
    Sv::Undef
}

/// `quotemeta($text)`: put a backslash before each character that may have a meaning in a regular expression. In a text
/// in UTF-8 these are only some of the characters above 0x7f.
pub fn quote_text(text: &PStr) -> PStr {
    if !text.is_utf8() || text.is_ascii() {
        return quotemeta(text).with_utf8(text.is_utf8());
    }
    let mut out = Vec::with_capacity(text.len() + 8);
    let mut rest = &text[..];
    while let Some(&first) = rest.first() {
        let (part, after) = rest.split_at(utf8::char_len(first).min(rest.len()));
        let is_quoted = match utf8::decode_char(part).0 {
            Some(..0x80) => !(first.is_ascii_alphanumeric() || first == b'_'),
            Some(c) => unicode::properties::has("_perl_quotemeta", c),
            None => false,
        };
        if is_quoted {
            out.push(b'\\');
        }
        out.extend_from_slice(part);
        rest = after;
    }
    PStr::utf8(out)
}

/// The same for a string of bytes.
pub fn quotemeta(text: &[u8]) -> PStr {
    let mut out = Vec::with_capacity(text.len() + 8);
    for &c in text {
        if !(c.is_ascii_alphanumeric() || c == b'_') {
            out.push(b'\\');
        }
        out.push(c);
    }
    out.into()
}

/// The error for a value that is used as a reference with "use strict", but isn't one. `what` is
/// the type with its article, such as "a SCALAR".
pub fn not_a_reference(v: &Sv, what: &str) -> PStr {
    match v {
        Sv::Undef => format!("Can't use an undefined value as {what} reference").into(),
        v if v.is_ref() => format!("Not {what} reference").into(),
        v => {
            let s = v.to_pstr();
            let (text, dots) = if s.len() > 32 { (s.slice(..32), "...") } else { (s, "") };
            crate::pcat!["Can't use string (\"", text, "\"", dots, ") as ", what, " ref while \"strict refs\" in use"]
        }
    }
}

/// The message if the function that was just called has died.
pub fn take_die() -> Option<PStr> {
    DIED.take()
}

/// The message of an error in Perl code that ExifTool's own code has called outside of `eval`. In Perl this
/// error ends all active functions, and the program if nothing catches it. Here the stack is unwound with this
/// value, which [`catch_death`] or [`std::panic::catch_unwind`] can catch.
pub struct Death(pub PStr);

/// The end of everything because of an error in code of the user, see [`Death`].
pub fn die_uncaught(message: PStr) -> ! {
    std::panic::resume_unwind(Box::new(Death(message)))
}

/// Call a function which may call code of the user. An error in this code is returned.
pub fn catch_death<R>(f: impl FnOnce() -> R) -> Result<R, PStr> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| match payload.downcast::<Death>() {
        Ok(death) => death.0,
        Err(other) => std::panic::resume_unwind(other),
    })
}

/// `warn($msg)`: print a message on standard error, or save it if warnings are being
/// caught by [`catch_warnings`].
pub fn warn(msg: impl Into<PStr>) {
    let msg = msg.into();
    if CATCHING.get() > 0 {
        crate::engine::globals::set_warning(Some(msg));
    } else if COLLECTED.with_borrow_mut(|c| c.as_mut().map(|c| c.push(msg.clone()))).is_none()
        && !eval::call_warning_handler(&msg)
    {
        print_warning(&msg);
    }
}

/// Are warnings being caught?
pub fn is_catching() -> bool {
    CATCHING.get() > 0 || COLLECTED.with_borrow(Option::is_some)
}

/// Print a warning, even if warnings are being caught.
pub fn print_warning(msg: &PStr) {
    // (Perl adds the position in the script and a line break if there is none)
    let end = if msg.ends_with(b"\n") { "" } else { "\n" };
    crate::engine::out::write_stderr(crate::pcat![msg, end]);
}

/// A call of a recursive subroutine, which is active until this is dropped.
pub struct Call(&'static str);

/// Count the active calls of a recursive subroutine, given its Perl name. Perl warns about the
/// 100th, and like all warnings this has an effect on the conditions for `-if`.
#[must_use]
pub fn enter(name: &'static str) -> Call {
    let count = CALLS.with_borrow_mut(|calls| {
        let i = calls.iter().position(|c| c.0 == name).unwrap_or_else(|| {
            calls.push((name, 0));
            calls.len() - 1
        });
        calls.get_mut(i).map_or(0, |c| {
            c.1 += 1;
            c.1
        })
    });
    if count == 100 && symtab::warnings_enabled() {
        warn(format!("Deep recursion on subroutine \"{name}\"\n"));
    }
    Call(name)
}

impl Drop for Call {
    fn drop(&mut self) {
        CALLS.with_borrow_mut(|calls| {
            if let Some(c) = calls.iter_mut().find(|c| c.0 == self.0) {
                c.1 -= 1;
            }
        });
    }
}

/// Run something with warnings saved for [`get_warning`](crate::engine::globals::get_warning)
/// instead of printed (`local $SIG{'__WARN__'} = \&SetWarning`). A function that Perl code installed for
/// warnings doesn't get them.
pub fn catch_warnings<R>(f: impl FnOnce() -> R) -> R {
    struct Guard(Option<Sv>);
    impl Drop for Guard {
        fn drop(&mut self) {
            CATCHING.set(CATCHING.get() - 1);
            interp::replace_warning_handler(self.0.take());
        }
    }
    CATCHING.set(CATCHING.get() + 1);
    let _guard = Guard(interp::replace_warning_handler(None));
    f()
}

/// Run something, and return its warnings instead of printing or saving them. (Warnings that are
/// caught within `f` aren't part of them.)
pub fn collect_warnings<R>(f: impl FnOnce() -> R) -> (R, Vec<PStr>) {
    let handler = interp::replace_warning_handler(None);
    let old = (COLLECTED.replace(Some(Vec::new())), CATCHING.replace(0));
    let r = f();
    CATCHING.set(old.1);
    interp::replace_warning_handler(handler);
    (r, COLLECTED.replace(old.0).unwrap_or_default())
}

/// A Perl code reference.
#[derive(Clone)]
pub enum CodeRef {
    /// A subroutine implemented in Rust, registered under its Perl name.
    Native(&'static SubDef),
    /// A subroutine defined by Perl source (configuration files, anonymous
    /// subroutines in tag tables, options given on the command line).
    Perl(Rc<eval::PerlSub>),
    /// A named subroutine that hasn't been found. Calling it is an error, but
    /// tables may refer to it. (The name isn't stored here, because this would make all values larger.)
    Missing(Rc<PStr>),
}

impl CodeRef {
    /// The prototype of a subroutine that has been defined.
    fn prototype(&self) -> Option<PStr> {
        match self {
            CodeRef::Perl(s) => s.prototype(),
            CodeRef::Native(d) if d.is_declared() => {
                prototypes::find(d.name).map(PStr::from)
            }
            _ => None,
        }
    }

    pub fn addr(&self) -> usize {
        match self {
            CodeRef::Native(d) => *d as *const SubDef as usize,
            CodeRef::Perl(s) => Rc::as_ptr(s) as *const u8 as usize,
            // (it may have been defined since the reference was made)
            CodeRef::Missing(n) => match symtab::glob(n).own_code() {
                Some(code) if !matches!(code, CodeRef::Missing(_)) => code.addr(),
                _ => Rc::as_ptr(&symtab::glob(n)) as *const u8 as usize,
            },
        }
    }

    /// Full Perl name ("Image::ExifTool::Exif::ProcessExif"), if it has one.
    pub fn name(&self) -> &str {
        match self {
            CodeRef::Native(d) => d.name,
            CodeRef::Perl(s) => s.name(),
            CodeRef::Missing(n) => std::str::from_utf8(n).unwrap_or(""),
        }
    }

    /// Is this the given subroutine (`$proc eq \&Image::ExifTool::...`)?
    pub fn is(&self, name: &str) -> bool {
        self.name() == name
    }
}

impl PartialEq for CodeRef {
    fn eq(&self, other: &CodeRef) -> bool {
        self.addr() == other.addr()
    }
}

impl std::fmt::Debug for CodeRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "\\&{}", self.name())
    }
}

#[cfg(test)]
mod warning_tests {
    use super::*;
    use crate::engine::globals::{get_warning, set_warning};

    #[test]
    fn innermost_handler_gets_warnings() {
        set_warning(None);
        let (_, warnings) = collect_warnings(|| {
            warn("a");
            catch_warnings(|| {
                warn("b");
                assert_eq!(collect_warnings(|| warn("c")).1, ["c"]);
                assert_eq!(get_warning(), Some("b".into()));
            });
            warn("d");
        });
        assert_eq!(warnings, ["a", "d"]);
        assert_eq!(get_warning(), Some("b".into()));
        set_warning(None);
    }
}
