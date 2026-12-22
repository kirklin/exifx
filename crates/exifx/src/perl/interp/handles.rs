// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in functions for file handles: opening, reading and writing files.

use super::files::starts_with_undef;
use super::vars::full_name;
use super::{Interp, Place, Want, R};
use crate::engine::files::EBADF;
use crate::pcat;
use crate::perl::ast::*;
use crate::perl::io::{self, FileHandle, Kind};
use crate::perl::num::to_iv;
use crate::perl::open::{self, Arguments, DefaultLayers, Outcome};
use crate::perl::pstr::Joined;
use crate::perl::symtab::{self, Glob};
use crate::perl::utf8::first_mistake;
use crate::perl::{destroy, objects, PStr, Sv};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

thread_local! {
    /// The handle for `print` without one, if it isn't `STDOUT`.
    static SELECTED: RefCell<Option<Rc<Glob>>> = const { RefCell::new(None) };
    /// Is `<>` reading the files in `@ARGV`? If not, it starts again.
    static READING_ARGUMENTS: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn selected() -> Rc<Glob> {
    SELECTED.with_borrow(|s| s.clone()).unwrap_or_else(|| symtab::glob(b"main::STDOUT"))
}

pub(super) fn set_selected(g: Rc<Glob>) {
    SELECTED.set(Some(g));
}

/// Use the value of `$|` for the selected file handle if this is that variable.
pub(super) fn update_autoflush(variable: &Glob) {
    if variable.name == "main::|" {
        selected().io_or_new().set_autoflush(variable.get().truthy());
    }
}

/// Name of a file handle for messages, without its package. After `*x = *y`, this is the second one.
pub(super) fn short_name(g: &Glob) -> PStr {
    io::short_name(&g.effective_name())
}

impl Interp<'_> {
    // ---- which handle? -------------------------------------------------------------------------------

    /// The file handle that a function uses.
    pub(super) fn handle_arg(&mut self, e: Option<&Expr>) -> R<Option<Rc<Glob>>> {
        let Some(e) = e else { return Ok(None) };
        let v = self.scalar(e)?;
        if v.is_undef() {
            if self.line.strict_refs {
                return Err(self.strict_refs(&v, "a symbol"));
            }
            self.uninitialized(e, "ref-to-glob cast", true)?;
        }
        self.handle(&v)
    }

    /// The file handle of `<$fh>`, where `v` is the value of the expression.
    pub(super) fn line_handle(&mut self, e: &Expr, v: &Sv) -> R<Option<Rc<Glob>>> {
        if v.is_undef() {
            self.uninitialized(e, "<HANDLE>", true)?;
        }
        self.handle(v)
    }

    /// The argument of `readline`. The files in `@ARGV` are read if there is none.
    pub(super) fn readline_argument(&mut self, args: &[Expr]) -> R<Sv> {
        args.first().map_or_else(|| Ok(Sv::Glob(symtab::glob(b"main::ARGV"))), |e| self.scalar(e))
    }

    /// The file handle for this argument.
    pub(super) fn readline_handle(&mut self, args: &[Expr], v: &Sv) -> R<Option<Rc<Glob>>> {
        args.first().map_or_else(|| Ok(objects::handle_of(v)), |e| self.line_handle(e, v))
    }

    /// The file handle of `print {$fh}`.
    pub(super) fn output_handle(&mut self, e: &Expr) -> R<Option<Rc<Glob>>> {
        let v = self.scalar(e)?;
        self.new_or_old_handle(&v)
    }

    /// The file handle for a value: a glob, a reference to one, or the name of an existing one.
    pub(super) fn handle(&mut self, v: &Sv) -> R<Option<Rc<Glob>>> {
        match v {
            v if v.is_undef() => Ok(None),
            v if v.is_ref() || matches!(v, Sv::Glob(_)) => {
                let g = objects::handle_of(v);
                if g.is_some() { Ok(g) } else { Err(self.strict_refs(v, "a GLOB")) }
            }
            v => Ok(symtab::find(&self.full_name(&v.to_pstr()))),
        }
    }

    /// Same as [`Self::handle`], but a name gives a new handle if none exists. `use strict` forbids names.
    fn new_or_old_handle(&mut self, v: &Sv) -> R<Option<Rc<Glob>>> {
        if v.is_ref() || matches!(v, Sv::Glob(_)) {
            return self.handle(v);
        }
        if v.is_undef() || self.line.strict_refs {
            return Err(self.strict_refs(v, "a symbol"));
        }
        let name = v.to_pstr();
        let old = self.handle(v)?;
        Ok(old.or_else(|| (!name.is_empty()).then(|| symtab::glob(&self.full_name(&name)))))
    }

    /// The file handle for `open`: an undefined variable gets a new one.
    pub(super) fn new_handle(&mut self, e: &Expr) -> R<Rc<Glob>> {
        let place = self.place(e)?;
        let v = self.load(&place)?;
        if v.is_defined() {
            if let Some(g) = self.new_or_old_handle(&v)? {
                return Ok(g);
            }
        }
        let g = symtab::anonymous(self.name_of_new_handle(e));
        destroy::set_scoped();
        if !matches!(place, Place::Temp(_) | Place::Const(..)) {
            self.store(&place, g.reference())?;
        }
        Ok(g)
    }

    /// Perl names a new file handle after the variable that it is stored in, for messages.
    fn name_of_new_handle(&self, e: &Expr) -> PStr {
        let element = |name: Option<PStr>, subscript: &str| {
            let name = name?;
            let package = name.windows(2).rposition(|w| w == b"::").map_or(0, |i| i + 2);
            Some(pcat!["$", name.slice(package..), subscript])
        };
        let name = match e {
            Expr::Lex(s) | Expr::My(s) => self.slot_name(*s),
            Expr::Pkg(g) => Some(pcat!["$", short_name(g)]),
            Expr::Index(a) => element(self.array_name(&a.0), "[...]"),
            Expr::Key(h) => element(self.hash_name(&h.0), "{...}"),
            _ => None,
        };
        pcat![self.package().as_bytes(), "::", name.unwrap_or_else(|| "__ANONIO__".into())]
    }

    /// The file handle in the first argument, or the last one that was used if there is none. `$.` belongs to it from now
    /// on.
    fn reading_handle(&mut self, args: &[Expr]) -> R<Option<Rc<Glob>>> {
        if args.is_empty() {
            return Ok(io::last_read_handle());
        }
        let g = self.handle_arg(args.first())?;
        if let Some(g) = &g {
            io::set_last_read(g);
        }
        Ok(g)
    }

    // ---- is it open? ---------------------------------------------------------------------------------

    /// The open file of a handle. If there is none, `op` warns about it.
    fn open_file(&mut self, g: Option<&Rc<Glob>>, op: &str) -> R<Option<Rc<FileHandle>>> {
        let h = g.and_then(|g| g.io()).filter(|h| h.has_file());
        if h.is_none() {
            self.warn_no_file(g.map(|g| &**g), &format!("{op}()"))?;
            io::set_errno(EBADF);
        }
        Ok(h)
    }

    /// Warn that a handle has no open file. `call` is what needs one.
    pub(super) fn warn_no_file(&mut self, g: Option<&Glob>, call: &str) -> R<()> {
        let h = g.and_then(Glob::io);
        let state = if h.as_ref().is_some_and(|h| h.kind() == Kind::Closed) { "closed" } else { "unopened" };
        let name = g.map_or(PStr::EMPTY, |g| pcat![" ", short_name(g)]);
        self.warn(pcat![call, " on ", state, " filehandle", name])?;
        if h.is_some_and(|h| h.is_dir()) {
            self.warn(pcat!["\t(Are you trying to call ", call, " on dirhandle", name, "?)\n"])?;
        }
        Ok(())
    }

    /// Warn that a file is only open for `input` or only for `output`.
    fn warn_wrong_way(&mut self, g: Option<&Rc<Glob>>, way: &str) -> R<()> {
        let name = g.map_or(PStr::EMPTY, |g| pcat![" ", short_name(g)]);
        self.warn(pcat!["Filehandle", name, " opened only for ", way])
    }

    /// Is there nothing left to read? This warns if the file is only open for writing.
    fn is_at_end(&mut self, g: Option<&Rc<Glob>>) -> R<bool> {
        let Some(h) = g.and_then(|g| g.io()) else { return Ok(true) };
        if h.kind() == Kind::Output {
            self.warn_wrong_way(g, "output")?;
        }
        self.with_layers(&h, || h.at_end())
    }

    /// The error for functions that use bytes without the buffer, and so without layers.
    fn check_direct_use(&self, h: &FileHandle, op: &str) -> R<()> {
        let is_possible = self.line.bytes || !h.is_text();
        if is_possible { Ok(()) } else { Err(self.die(format!("{op}() isn't allowed on :utf8 handles"))) }
    }

    /// The directory of the handle in the first argument. If there is none, `op` warns about it.
    pub(super) fn open_directory(&mut self, args: &[Expr], op: &str) -> R<Option<Rc<FileHandle>>> {
        let Some(g) = self.handle_arg(args.first())? else { return Err(self.die("Bad symbol for dirhandle")) };
        let h = g.io().filter(|h| h.is_dir());
        if h.is_none() {
            self.warn(format!("{op}() attempted on invalid dirhandle {}", short_name(&g)))?;
            io::set_errno(EBADF);
        }
        Ok(h)
    }

    // ---- functions -----------------------------------------------------------------------------------

    /// Built-in functions for file handles in scalar context. Tied handles have been dealt with.
    pub(super) fn handle_func(&mut self, f: Func, args: &[Expr]) -> R<Sv> {
        let op = f.desc();
        Ok(match f {
            Func::Open => self.open(args)?,
            Func::Sysopen => self.open_with_flags(args)?,
            Func::Close => {
                let g = if args.is_empty() { Some(selected()) } else { self.handle_arg(args.first())? };
                match (&g, g.as_ref().and_then(|g| g.io())) {
                    (Some(g), Some(h)) => {
                        super::formats::start_again(g);
                        Sv::bool(self.with_layers(&h, || h.close())?)
                    }
                    _ => {
                        if g.is_some() {
                            self.warn_no_file(g.as_deref(), "close()")?;
                        }
                        io::set_errno(EBADF);
                        Sv::bool(false)
                    }
                }
            }
            Func::Binmode => {
                let g = self.handle_arg(args.first())?;
                let layers = args.get(1).map(|a| self.string_arg(a, op, false)).transpose()?;
                let Some(h) = self.open_file(g.as_ref(), op)? else { return Ok(Sv::Undef) };
                match self.with_encodings(|| h.binmode(layers.as_ref()))? {
                    Ok(true) => Sv::Int(1),
                    Ok(false) => Sv::Undef,
                    Err(message) => {
                        self.warn(message)?;
                        Sv::Undef
                    }
                }
            }
            Func::Fileno => {
                let g = self.handle_arg(args.first())?;
                g.and_then(|g| g.io()).and_then(|h| h.number()).into()
            }
            Func::Eof => {
                let g = self.reading_handle(args)?;
                Sv::bool(self.is_at_end(g.as_ref())?)
            }
            Func::EofAll => {
                let g = symtab::glob(b"main::ARGV");
                Sv::bool(!self.has_more_arguments(&g)?)
            }
            Func::Tell => {
                let g = self.reading_handle(args)?;
                if g.is_none() && args.is_empty() {
                    if io::errno_number() == 0 {
                        io::set_errno(EBADF);
                    }
                    return Ok(Sv::Int(-1));
                }
                match self.open_file(g.as_ref(), op)? {
                    Some(h) => Sv::Int(self.with_layers(&h, || h.tell())?),
                    None => Sv::Int(-1),
                }
            }
            Func::Seek | Func::Sysseek => {
                let g = self.reading_handle(args)?;
                let pos = to_iv(&self.number_arg(&args[1], op)?);
                let whence = to_iv(&self.number_arg(&args[2], op)?);
                let h = self.open_file(g.as_ref(), op)?;
                if f == Func::Seek {
                    let Some(h) = h else { return Ok(Sv::bool(false)) };
                    let done = self.with_layers(&h, || h.seek(pos, whence))?;
                    if !done && (0..=2).contains(&whence) && h.is_in_memory() {
                        self.warn("Offset outside string")?;
                    }
                    return Ok(Sv::bool(done));
                }
                match h.map(|h| h.seek_directly(pos, whence)) {
                    Some(Ok(0)) => Sv::str("0 but true"),
                    Some(Ok(at)) => Sv::Int(at),
                    Some(Err(e)) => {
                        io::set_error(&e);
                        Sv::Undef
                    }
                    None => Sv::Undef,
                }
            }
            Func::Read | Func::Sysread => self.read(args, f)?,
            Func::Syswrite => self.write_directly(args)?,
            Func::Getc => {
                let g = match args.first() {
                    Some(_) => self.handle_arg(args.first())?,
                    None => Some(symtab::glob(b"main::STDIN")),
                };
                let h = g.as_ref().and_then(|g| g.io());
                if self.is_at_end(g.as_ref())? {
                    if h.is_none_or(|h| !h.has_file()) {
                        self.warn_no_file(g.as_deref(), "getc()")?;
                    }
                    io::set_errno(EBADF);
                    return Ok(Sv::Undef);
                }
                let Some(h) = h else { return Ok(Sv::Undef) };
                self.with_layers(&h, || h.read_character())?.into()
            }
            Func::Flock => {
                let g = self.handle_arg(args.first())?;
                let how = to_iv(&self.number_arg(&args[1], op)?);
                match self.open_file(g.as_ref(), op)? {
                    Some(h) => Sv::Int(self.with_layers(&h, || h.lock(how))?.into()),
                    None => Sv::Int(0),
                }
            }
            Func::Readline => {
                let h = self.readline_argument(args)?;
                match self.overloaded_unary("<>", &h)? {
                    Some(v) => v,
                    None => {
                        let h = self.readline_handle(args, &h)?;
                        self.read_line(h)?
                    }
                }
            }
            Func::Opendir => {
                let g = self.new_handle(&args[0])?;
                let dir = self.string_arg(&args[1], op, true)?;
                let h = g.io_or_new();
                if h.has_file() {
                    let name = short_name(&g);
                    let msg = format!("Cannot open {name} as a dirhandle: it is already open as a filehandle");
                    return Err(self.die(msg));
                }
                if h.open_dir(&dir) { Sv::Int(1) } else { Sv::Undef }
            }
            Func::Closedir => match self.open_directory(args, op)? {
                Some(h) => {
                    h.close_dir();
                    Sv::Int(1)
                }
                None => Sv::Undef,
            },
            Func::Readdir => self.open_directory(args, op)?.and_then(|h| h.next_entry()).into(),
            Func::Telldir => self.open_directory(args, op)?.and_then(|h| h.entry_position()).into(),
            Func::Rewinddir | Func::Seekdir => {
                let h = self.open_directory(args, op)?;
                let pos = args.get(1).map_or(Ok(Sv::Int(0)), |e| self.scalar(e)).map(|v| to_iv(&v))?;
                h.map_or(Sv::Undef, |h| Sv::bool(h.seek_entry(pos)))
            }
            _ => {
                let old = selected();
                if let Some(g) = self.handle_arg(args.first())? {
                    super::formats::select(&g);
                }
                // (a handle in a variable can't be found by its name)
                let has_name = symtab::find(&old.name).is_some_and(|g| Rc::ptr_eq(&g, &old));
                if has_name { Sv::Str(old.name.clone()) } else { Sv::Glob(old) }
            }
        })
    }

    // ---- open ----------------------------------------------------------------------------------------

    fn open(&mut self, args: &[Expr]) -> R<Sv> {
        let g = self.new_handle(&args[0])?;
        let values = self.values(&args[1..])?;
        if g.io().is_some_and(|h| h.is_dir()) {
            let name = short_name(&g);
            return Err(self.die(format!("Cannot open {name} as a filehandle: it is already open as a dirhandle")));
        }
        let mut names = self.plain_values(values)?;
        // (`open(FH)` takes the mode and the name from `$FH`)
        let mode = if names.is_empty() { g.scalar().borrow().clone() } else { names.remove(0) };
        let is_temporary = names.len() == 1 && names[0].is_undef() && starts_with_undef(&args[args.len() - 1..], 1);
        if !is_temporary && !mode.to_pstr().contains(&b'&') {
            for i in (0..=names.len()).filter(|i| if *i == 0 { mode.is_undef() } else { names[*i - 1].is_undef() }) {
                self.uninitialized_item(None, &args[1..], i, "open")?;
            }
        }
        let mode = self.text(&mode)?;
        Ok(self.open_as(&g, mode, names, is_temporary)?.into())
    }

    /// Open a file for a handle. This returns the number of the new process for a pipe, and otherwise 1.
    fn open_as(&mut self, g: &Rc<Glob>, mode: PStr, names: Vec<Sv>, is_temporary: bool) -> R<Option<i64>> {
        let h = g.io_or_new();
        let package = self.package();
        let find = |name: &PStr| symtab::find(&full_name(&package, name));
        let layers = DefaultLayers { input: self.default_layers(true), output: self.default_layers(false) };
        let arguments = Arguments { mode, names, is_temporary, handle: short_name(g), find: &find, layers };
        let outcome = self.with_encodings(|| open::open(&h, &arguments))?;
        self.show_outcome(outcome)
    }

    /// Show the warnings of `open`.
    fn show_outcome(&mut self, outcome: Outcome) -> R<Option<i64>> {
        for message in outcome.warnings {
            self.warn(message)?;
        }
        if let Some(args) = outcome.no_program {
            self.warn_no_program(&args)?;
        }
        if let Some(message) = outcome.error {
            return Err(self.die(message));
        }
        Ok(outcome.result)
    }

    /// `sysopen($fh, $name, $flags, $mode)`
    fn open_with_flags(&mut self, args: &[Expr]) -> R<Sv> {
        let g = self.new_handle(&args[0])?;
        let name = self.string_arg(&args[1], "sysopen", true)?;
        let flags = to_iv(&self.number_arg(&args[2], "sysopen")?);
        let mode = args.get(3).map_or(Ok(Sv::Int(0o666)), |e| self.scalar(e))?.to_int();
        let (h, flags) = (g.io_or_new(), (flags as i32, mode as u32));
        // (it makes no difference whether the file is read or written)
        let layers = self.default_layers(false);
        let outcome = self.with_encodings(|| open::open_with_flags(&h, &name, flags, &short_name(&g), &layers))?;
        let result = self.show_outcome(outcome)?;
        if let Some(h) = io::last_read().filter(|_| result.is_some()) {
            h.set_line(0);
        }
        Ok(result.into())
    }

    // ---- reading -------------------------------------------------------------------------------------

    /// `read($fh, $buff, $len, $offset)`, and `sysread`, which doesn't use the buffer of the file
    fn read(&mut self, args: &[Expr], f: Func) -> R<Sv> {
        let op = f.desc();
        let g = self.handle_arg(args.first())?;
        let place = self.place(&args[1])?;
        let len = to_iv(&self.number_arg(&args[2], op)?);
        let offset = args.get(3).map_or(Ok(0), |e| self.number_arg(e, op).map(|v| to_iv(&v)))?;
        let mut old = self.load(&place)?;
        if old.is_undef() {
            old = Sv::str("");
            self.store(&place, old.clone())?;
        }
        let Ok(len) = usize::try_from(len) else { return Err(self.die("Negative length")) };
        io::set_errno(0);
        let Some(h) = self.open_file(g.as_ref(), op)? else { return Ok(Sv::Undef) };
        if f == Func::Sysread {
            self.check_direct_use(&h, op)?;
        }
        let old = self.text(&old)?;
        self.check_end(&old, op)?;
        let count = old.char_count();
        let at = if offset < 0 { count as i64 + offset } else { offset };
        let Ok(at) = usize::try_from(at) else { return Err(self.die("Offset outside string")) };
        let with_length = |data: PStr| {
            let n = data.len();
            (data, n)
        };
        let data = if f == Func::Sysread {
            h.read_directly(len).inspect_err(io::set_error).ok().map(with_length)
        } else if self.line.bytes {
            self.with_layers(&h, || h.read_bytes(len))?.map(with_length)
        } else {
            self.with_layers(&h, || h.read(len))?
        };
        let Some((data, n)) = data else {
            if h.kind() == Kind::Output {
                self.warn_wrong_way(g.as_ref(), "output")?;
            }
            return Ok(Sv::Undef);
        };
        let new = if at == 0 && !old.is_utf8() {
            data
        } else {
            // (a character that isn't complete doesn't count, but the data comes after it)
            let end = if at < count { old.byte_position(at) } else { old.len() };
            let mut new = Joined::from_start(old.slice(..end));
            new.push_bytes(&vec![0; at.saturating_sub(count).min(1 << 30)]);
            new.push(&data);
            new.finish()
        };
        self.store(&place, new.into())?;
        Ok(n.into())
    }

    /// `<$fh>` in scalar context
    pub(in crate::perl) fn read_line(&mut self, g: Option<Rc<Glob>>) -> R<Sv> {
        if let Some(object) = g.as_ref().and_then(|g| g.tied()) {
            return self.tied_scalar(&object, "READLINE", Vec::new());
        }
        self.read_line_of(g.as_ref(), true)
    }

    /// Read the next line. A file with nothing in it may only have one in scalar context.
    fn read_line_of(&mut self, g: Option<&Rc<Glob>>, is_scalar: bool) -> R<Sv> {
        if let Some(g) = g.filter(|g| g.name == "main::ARGV") {
            return self.read_from_arguments(g, is_scalar);
        }
        if let Some(g) = g {
            io::set_last_read(g);
        }
        let Some(h) = g.and_then(|g| g.io()).filter(|h| h.has_file()) else {
            self.warn_no_file(g.map(|g| &**g), "readline()")?;
            return Ok(Sv::Undef);
        };
        if h.kind() == Kind::Output {
            self.warn_wrong_way(g, "output")?;
        }
        Ok(self.next_line(&h, is_scalar)?.into())
    }

    fn next_line(&mut self, h: &FileHandle, is_scalar: bool) -> R<Option<PStr>> {
        let line = self.with_layers(h, || h.read_line(is_scalar))?.map_err(|message| self.die(message))?;
        if let Some(bad) = line.as_ref().filter(|line| line.is_utf8()).and_then(|line| first_mistake(line)) {
            self.warn(format!("utf8 \"\\x{bad:02X}\" does not map to Unicode"))?;
        }
        Ok(line)
    }

    /// `<$fh>` in list context
    pub(in crate::perl) fn read_lines(&mut self, g: Option<Rc<Glob>>, out: &mut Vec<Sv>) -> R<()> {
        if let Some(object) = g.as_ref().and_then(|g| g.tied()) {
            out.extend(self.tied_call(&object, "READLINE", Vec::new(), Want::List)?.into_list());
            return Ok(());
        }
        loop {
            match self.read_line_of(g.as_ref(), false)? {
                Sv::Undef => return Ok(()),
                v => out.push(v),
            }
        }
    }

    /// `<>`: read a line of the files whose names are in `@ARGV`, or of the standard input if there are none.
    fn read_from_arguments(&mut self, g: &Rc<Glob>, is_scalar: bool) -> R<Sv> {
        let h = g.io_or_new();
        io::set_last_read(g);
        let mut is_open = h.has_file() || self.open_first_argument(g, &h)?;
        while is_open {
            if let Some(line) = self.next_line(&h, is_scalar)? {
                return Ok(line.into());
            }
            is_open = self.open_next_argument(g)?;
        }
        h.close_last();
        Ok(Sv::Undef)
    }

    /// `eof()`: is there anything left in the files of `@ARGV`? This opens the next one if the current one has ended.
    fn has_more_arguments(&mut self, g: &Rc<Glob>) -> R<bool> {
        let h = g.io_or_new();
        io::set_last_read(g);
        if !h.has_file() && !self.open_first_argument(g, &h)? {
            return Ok(false);
        }
        while self.with_layers(&h, || h.at_end())? {
            // (the last file stays open, so that `<>` notices its end as well)
            if !self.open_next_argument(g)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Open the next file, or the standard input if there are no names from the start.
    fn open_first_argument(&mut self, g: &Rc<Glob>, h: &FileHandle) -> R<bool> {
        if !READING_ARGUMENTS.get() {
            h.set_line(0);
            if g.array().borrow().is_empty() {
                READING_ARGUMENTS.set(true);
                let result = self.open_as(g, "-".into(), Vec::new(), false)?;
                g.set("-");
                return Ok(result.is_some());
            }
        }
        self.open_next_argument(g)
    }

    /// Open the next file in `@ARGV` that exists. Returns false if there is none.
    fn open_next_argument(&mut self, g: &Rc<Glob>) -> R<bool> {
        READING_ARGUMENTS.set(true);
        let names = g.array();
        loop {
            let name = match names.borrow_mut() {
                mut names if !names.is_empty() => names.remove(0),
                _ => break,
            };
            g.set(name.clone());
            let text = self.text(&name)?;
            // (a name for `<<>>` has no special meaning)
            let result = if self.plain_names {
                self.open_as(g, "<".into(), vec![Sv::Str(text.clone())], false)?
            } else {
                self.open_as(g, text.clone(), Vec::new(), false)?
            };
            if result.is_some() {
                return Ok(true);
            }
            self.warn(pcat!["Can't open ", text, ": ", io::errno().to_pstr()])?;
        }
        READING_ARGUMENTS.set(false);
        Ok(false)
    }

    // ---- writing -------------------------------------------------------------------------------------

    /// Write data to a file handle. `op` is the name of the function.
    pub(super) fn write_to(&mut self, g: Option<Rc<Glob>>, data: &PStr, op: &str) -> R<Sv> {
        let h = g.as_ref().and_then(|g| g.io());
        if let Some(h) = h.as_ref().filter(|h| h.is_writable()) {
            let is_written = if h.is_text_output() {
                self.check_characters(data, op)?;
                self.with_layers(h, || h.write(&data.upgraded()))?
            } else {
                let (bytes, is_wide) = data.to_output();
                if is_wide {
                    self.warn(format!("Wide character in {op}"))?;
                }
                self.with_layers(h, || h.write(&bytes))?
            };
            return Ok(if is_written { Sv::Int(1) } else { Sv::Undef });
        }
        if h.is_some_and(|h| h.has_file()) {
            self.warn_wrong_way(g.as_ref(), "input")?;
        } else {
            self.warn_no_file(g.as_deref(), &format!("{op}()"))?;
        }
        io::set_errno(EBADF);
        Ok(Sv::Undef)
    }

    /// `syswrite($fh, $data, $len, $offset)`: write to the file without its buffer. Returns the number of bytes.
    fn write_directly(&mut self, args: &[Expr]) -> R<Sv> {
        let op = Func::Syswrite.desc();
        let g = self.handle_arg(args.first())?;
        let data = self.string_arg(&args[1], op, true)?;
        let len = args.get(2).map(|e| self.number_arg(e, op)).transpose()?.map(|v| to_iv(&v));
        let offset = args.get(3).map_or(Ok(0), |e| self.number_arg(e, op).map(|v| to_iv(&v)))?;
        io::set_errno(0);
        let Some(h) = self.open_file(g.as_ref(), op)? else { return Ok(Sv::Undef) };
        if h.kind() == Kind::Input {
            self.warn_wrong_way(g.as_ref(), "input")?;
            io::set_errno(EBADF);
            return Ok(Sv::Undef);
        }
        self.check_direct_use(&h, op)?;
        let Some(data) = data.downgraded() else { return Err(self.die("Wide character in syswrite")) };
        let len = match len.map(usize::try_from) {
            Some(Err(_)) => return Err(self.die("Negative length")),
            Some(Ok(len)) => len,
            None => data.len(),
        };
        let start = if offset < 0 { offset + data.len() as i64 } else { offset };
        let Some(start) = usize::try_from(start).ok().filter(|s| *s <= data.len()) else {
            return Err(self.die("Offset outside string"));
        };
        let part = data.slice(start..start.saturating_add(len));
        Ok(h.write_directly(&part).inspect_err(io::set_error).ok().into())
    }
}
