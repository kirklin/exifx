// SPDX-License-Identifier: GPL-3.0-or-later
//! What files with layers ([`crate::perl::layers`]) need from the interpreter: encodings, which are objects of the module
//! Encode, and the layers of `use open`.

use super::{Caller, Ctl, Interp, Want, R};
use crate::engine::files::EINVAL;
use crate::engine::ExifTool;
use crate::pcat;
use crate::perl::io::{self, FileHandle};
use crate::perl::layers::{self, Encoding, Spec};
use crate::perl::modules::encode::{LEAVE_SRC, STOP_AT_PARTIAL};
use crate::perl::pstr::Joined;
use crate::perl::symtab::{self, Glob};
use crate::perl::utf8::{is_noncharacter, MAX_UNICODE};
use crate::perl::warnings::{Line, OPEN_INPUT, OPEN_OUTPUT};
use crate::perl::ast::Print;
use crate::perl::{ArrayRef, PStr, Sv};
use std::cell::RefCell;
use std::rc::Rc;

/// The code that is using a file. The functions of encodings give messages with its position.
struct User {
    file: Rc<str>,
    line: Line,
    callers: Vec<Caller>,
    /// An error in one of these functions, which also ends what the code is doing, and whether the function for errors has
    /// been called.
    error: Option<(Box<Ctl>, bool)>,
}

thread_local! {
    static USER: RefCell<Option<User>> = const { RefCell::new(None) };
}

/// Find an encoding. If there is none with this name, the result is missing, and `$!` is set.
pub fn find_encoding(name: &PStr) -> Option<Encoding> {
    run(|it| it.find_encoding(name)).flatten()
}

/// `decode` or `encode` data with an encoding. What can't be converted yet is left in it. The result is in UTF-8 after
/// decoding. It is missing after an error.
pub fn convert(encoding: &Encoding, method: &str, data: &mut Vec<u8>) -> Option<Vec<u8>> {
    run(|it| it.convert(encoding, method, data))
}

/// Die in the statement that is using a file.
pub fn die_for_file(message: &str) {
    let _: Option<()> = run(|it| Err(it.die(message)));
}

/// Run Perl code for the file that is being used.
fn run<T>(f: impl FnOnce(&mut Interp) -> R<T>) -> Option<T> {
    let mut et = ExifTool::without_tables();
    let mut it = Interp::new(&mut et, None, Want::Scalar);
    let mut user = USER.take();
    if let Some(user) = &mut user {
        it.frame.file = user.file.clone();
        it.line = user.line;
        it.callers = std::mem::take(&mut user.callers);
    }
    let count = it.callers.len();
    let is_failed = user.as_ref().is_some_and(|user| user.error.is_some());
    let result = if is_failed { None } else { Some(f(&mut it)) };
    let result = match (result, &mut user) {
        (Some(Err(e)), Some(user)) => {
            user.error = Some((e, it.is_reported));
            None
        }
        (Some(Err(e)), None) => {
            crate::perl::die(super::error_text(*it.died(e)));
            None
        }
        (result, _) => result.and_then(Result::ok),
    };
    if let Some(user) = &mut user {
        it.callers.truncate(count);
        user.callers = it.callers;
    }
    USER.set(user);
    result
}

impl Interp<'_> {
    /// Do something with a file whose layers may need Perl code.
    pub(in crate::perl) fn with_layers<T>(&mut self, h: &FileHandle, f: impl FnOnce() -> T) -> R<T> {
        if h.has_encoding() { self.with_encodings(f) } else { Ok(f()) }
    }

    /// The same for any files.
    pub(in crate::perl) fn with_encodings<T>(&mut self, f: impl FnOnce() -> T) -> R<T> {
        let callers = std::mem::take(&mut self.callers);
        let user = User { file: self.frame.file.clone(), line: self.line, callers, error: None };
        let outer = USER.replace(Some(user));
        let result = f();
        let Some(user) = USER.replace(outer) else { return Ok(result) };
        self.callers = user.callers;
        match user.error {
            Some((e, is_reported)) => {
                self.is_reported = is_reported;
                Err(e)
            }
            None => Ok(result),
        }
    }

    /// The layers that `use open` has set for files that are read or written.
    pub(super) fn default_layers(&self, is_input: bool) -> Vec<Spec> {
        let text = self.line.warnings.hint_value(if is_input { OPEN_INPUT } else { OPEN_OUTPUT });
        text.and_then(|text| layers::parse(&text.to_pstr()).ok()).unwrap_or_default()
    }

    fn find_encoding(&mut self, name: &PStr) -> R<Option<Encoding>> {
        self.require(&"PerlIO/encoding.pm".into())?;
        let find = symtab::glob(b"Encode::find_encoding").code();
        let object = self.call_code(&find, vec![name.clone().into()], Want::Scalar)?.into_scalar();
        if !object.is_ref() {
            self.warn(pcat!["Cannot find encoding \"", name, "\""])?;
            io::set_errno(EINVAL);
            return Ok(None);
        }
        let object = self.tied_scalar(&object, "renew", Vec::new())?;
        let name = self.tied_scalar(&object, "name", Vec::new())?.to_pstr();
        let needs_lines = self.tied_scalar(&object, "needs_lines", Vec::new())?.truthy();
        let check = symtab::glob(b"PerlIO::encoding::fallback").get();
        if check.is_ref() {
            return Err(self.die("PerlIO::encoding::fallback must be an integer"));
        }
        // (a layer continues with what hasn't been converted)
        let check = self.iv(&check)? & !LEAVE_SRC | STOP_AT_PARTIAL;
        Ok(Some(Encoding { object, name, check: check.into(), needs_lines }))
    }

    fn convert(&mut self, encoding: &Encoding, method: &str, data: &mut Vec<u8>) -> R<Vec<u8>> {
        let is_decoding = method == "decode";
        let source = PStr::from(std::mem::take(data)).with_utf8(!is_decoding);
        let code = self.tied_method(&encoding.object, method)?;
        // (the function changes its argument)
        let args = ArrayRef::default();
        args.borrow_mut().extend([encoding.object.clone(), source.into(), encoding.check.clone()]);
        let new = self.call_with(&code, args.clone(), Want::Scalar)?.into_scalar();
        let text = |v: &Sv| if v.is_undef() { PStr::EMPTY } else { v.to_pstr() };
        *data = args.borrow().get(1).map_or(PStr::EMPTY, text).into_vec();
        let new = text(&new);
        Ok(if is_decoding { new.upgraded() } else { new }.into_vec())
    }

    /// `print` with strings of characters. Each item is converted alone, because those with characters that don't fit
    /// into a byte are written as UTF-8 to a file of bytes, and the others as bytes.
    #[inline(never)]
    pub(super) fn print_characters(
        &mut self,
        p: &Print,
        to: Option<Rc<Glob>>,
        values: &[Sv],
        ends: &[Sv; 2],
        op: &str,
    ) -> R<Sv> {
        let is_text = to.as_ref().and_then(|g| g.io()).is_none_or(|h| !h.is_writable() || h.is_text_output());
        let mut data = Joined::default();
        let mut add = |it: &mut Self, v: &Sv| -> R<()> {
            let s = if v.is_undef() { PStr::EMPTY } else { it.text(v)? };
            if is_text {
                data.push(&s);
                return Ok(());
            }
            let (bytes, is_wide) = s.to_output();
            if is_wide {
                it.warn(format!("Wide character in {op}"))?;
            }
            data.push_bytes(&bytes);
            Ok(())
        };
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                add(self, &ends[0])?;
            }
            if v.is_undef() {
                self.uninitialized_item(None, &p.args, i, op)?;
            }
            add(self, v)?;
        }
        if p.newline {
            add(self, &Sv::str("\n"))?;
        }
        add(self, &ends[1])?;
        self.write_to(to, &data.finish(), op)
    }

    /// Warn about characters that aren't meant for other programs.
    pub(super) fn check_characters(&mut self, data: &PStr, op: &str) -> R<()> {
        if !data.is_utf8() || data.is_ascii() {
            return Ok(());
        }
        for c in data.chars() {
            if is_noncharacter(c) {
                self.warn(format!("Unicode non-character U+{c:04X} is not recommended for open interchange in {op}"))?;
            } else if (0xd800..0xe000).contains(&c) {
                self.warn(format!("Unicode surrogate U+{c:04X} is illegal in UTF-8"))?;
            } else if c > MAX_UNICODE {
                self.warn(format!("Code point 0x{c:X} is not Unicode, may not be portable in {op}"))?;
            }
        }
        Ok(())
    }
}
