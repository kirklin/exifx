// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for files, directories and processes.

use super::{Interp, Out, Place, Want, R};
use crate::engine::files::{
    error_from, line_break_warning, nul_warning, path, path_bytes, rename, EBADF, EINVAL, EISDIR, ENOENT,
};
use crate::engine::out::without_crlf;
use crate::perl::ast::*;
use crate::perl::io::{self, FileHandle};
use crate::perl::symtab::{self, Glob};
use crate::perl::stat::{self, Access, Stat};
use crate::perl::system;
use crate::perl::num::{numify_warn, to_iv};
use crate::perl::{destroy, glob, modules, objects, programs, version, PStr, Sv};
use crate::pcat;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::rc::{Rc, Weak};

/// How much of a file `-T` and `-B` look at.
const TEXT_SIZE: usize = 512;

thread_local! {
    /// The file handle that `print` uses by default (`select`).
    static SELECTED: RefCell<Option<Rc<Glob>>> = const { RefCell::new(None) };

    /// The file of the last test or `stat`, which has the name `_` in Perl.
    static LAST_FILE: RefCell<TestedFile> = RefCell::default();
    /// Is `<>` reading the files in `@ARGV`? If not, it starts again.
    static READING_ARGUMENTS: Cell<bool> = const { Cell::new(false) };
}

/// What is known about a file.
#[derive(Clone, Default)]
struct TestedFile {
    name: PStr,
    /// The handle if the file was given by one
    handle: Weak<Glob>,
    /// (missing if the file doesn't exist)
    stat: Option<Stat>,
    /// This is about a symbolic link itself.
    of_link: bool,
}

pub(super) fn selected() -> Rc<Glob> {
    SELECTED.with_borrow(|s| s.clone()).unwrap_or_else(|| symtab::glob(b"main::STDOUT"))
}

pub(super) fn set_selected(g: Rc<Glob>) {
    SELECTED.set(Some(g));
}

/// Name of a file handle for messages, without its package.
pub(super) fn short_name(g: &Glob) -> PStr {
    match g.name.windows(2).rposition(|w| w == b"::") {
        Some(i) => g.name.slice(i + 2..),
        None => g.name.clone(),
    }
}

/// The handle that is given in place of the name of a file.
fn handle_for_name(v: &Sv) -> Option<Rc<Glob>> {
    if matches!(v, Sv::Glob(_) | Sv::Ref(_)) { objects::handle_of(v) } else { None }
}

/// Is this the handle `_`, which stands for the last file that was tested?
fn is_last_file(v: &Sv) -> bool {
    handle_for_name(v).is_some_and(|g| short_name(&g) == "_")
}

/// Do something with the file of a handle, which must be open.
fn with_file<T>(h: Option<Rc<FileHandle>>, f: impl FnOnce(&File) -> std::io::Result<T>) -> std::io::Result<T> {
    h.map_or_else(|| Err(error_from(EBADF)), |h| h.with_file(f))
}

/// Are the first `n` items of a list `undef` itself?
fn starts_with_undef(list: &[Expr], n: usize) -> bool {
    fn count(list: &[Expr], n: &mut usize) -> bool {
        list.iter().all(|e| match e {
            _ if *n == 0 => true,
            Expr::List(l) => count(l, n),
            Expr::Func(Func::Undef, args) if args.is_empty() => {
                *n -= 1;
                true
            }
            _ => false,
        })
    }
    let mut left = n;
    count(list, &mut left) && left == 0
}

fn no_program(args: &[Sv]) -> PStr {
    pcat!["Can't exec \"", programs::name(args), "\": ", io::errno().to_pstr()]
}

impl Interp<'_> {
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
    fn readline_argument(&mut self, args: &[Expr]) -> R<Sv> {
        args.first().map_or_else(|| Ok(Sv::Glob(symtab::glob(b"main::ARGV"))), |e| self.scalar(e))
    }

    /// The file handle for this argument.
    fn readline_handle(&mut self, args: &[Expr], v: &Sv) -> R<Option<Rc<Glob>>> {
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
            v => Ok(objects::handle_of(v).or_else(|| symtab::find(&self.full_name(&v.to_pstr())))),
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

    /// The file handle in the first argument, which is the one that `$.` belongs to from now on.
    fn reading_handle(&mut self, args: &[Expr]) -> R<Option<Rc<Glob>>> {
        let g = self.handle_arg(args.first())?;
        match g.as_ref().map(|g| (g, io::stream(g))) {
            Some((g, Some(h))) => io::set_last_read(g, &h),
            Some(_) => io::forget_last_read(),
            None => {}
        }
        Ok(g)
    }

    /// The open file of a handle. If there is none, `op` warns about it.
    fn open_file(&mut self, g: Option<Rc<Glob>>, op: &str) -> R<Option<Rc<FileHandle>>> {
        let h = g.as_ref().and_then(|g| io::stream(g)).filter(|h| h.is_open() && !h.is_dir());
        if h.is_none() {
            self.warn_no_file(g.as_deref(), &format!("{op}()"))?;
            if op != "readline" {
                io::set_errno(EBADF);
            }
        }
        Ok(h)
    }

    /// Warn that a handle has no open file. `call` is what needs one.
    fn warn_no_file(&mut self, g: Option<&Glob>, call: &str) -> R<()> {
        let h = g.and_then(io::stream);
        let state = if h.as_ref().is_some_and(|h| !h.is_open() && !h.is_new()) { "closed" } else { "unopened" };
        let state = if h.as_ref().is_some_and(|h| h.is_dir() && !h.is_new()) { "closed" } else { state };
        let name = g.map_or(PStr::EMPTY, |g| pcat![" ", short_name(g)]);
        self.warn(pcat![call, " on ", state, " filehandle", name])?;
        if h.is_some_and(|h| h.is_dir()) {
            self.warn(pcat!["\t(Are you trying to call ", call, " on dirhandle", name, "?)\n"])?;
        }
        Ok(())
    }

    /// Same for a function that reads the file, which must not be open for writing only.
    fn input_file(&mut self, g: Option<Rc<Glob>>, op: &str) -> R<Option<Rc<FileHandle>>> {
        let h = self.open_file(g.clone(), op)?;
        match &h {
            Some(h) if h.is_output() => {
                self.warn_wrong_way(g.as_deref(), "output")?;
                io::set_errno(EBADF);
                match op {
                    "read" | "getc" => h.set_error(EBADF),
                    "readline" => h.set_error(0),
                    _ => {}
                }
                Ok(None)
            }
            _ => Ok(h),
        }
    }

    /// Warn that a file is only open for reading or only for writing.
    fn warn_wrong_way(&mut self, g: Option<&Glob>, way: &str) -> R<()> {
        let name = g.map_or(PStr::EMPTY, |g| pcat![" ", short_name(g)]);
        self.warn(pcat!["Filehandle", name, " opened only for ", way])
    }

    /// The directory of the handle in the first argument. If there is none, `op` warns about it.
    fn open_directory(&mut self, args: &[Expr], op: &str) -> R<Option<Rc<FileHandle>>> {
        let Some(g) = self.handle_arg(args.first())? else { return Err(self.die("Bad symbol for dirhandle")) };
        let h = g.io().filter(|h| h.is_dir());
        if h.is_none() {
            self.warn(format!("{op}() attempted on invalid dirhandle {}", short_name(&g)))?;
            io::set_errno(EBADF);
        }
        Ok(h)
    }

    /// Set `$!` if there was an error.
    pub(super) fn succeeded(r: std::io::Result<()>) -> Sv {
        if let Err(e) = &r {
            io::set_error(e);
        }
        Sv::Int(r.is_ok().into())
    }

    /// Built-in functions for files and processes in scalar context.
    pub(super) fn file_func(&mut self, f: Func, args: &[Expr]) -> R<Sv> {
        if let Some(out) = self.tied_function(f, args, Want::Scalar)? {
            return Ok(out.into_scalar());
        }
        let op = f.desc();
        Ok(match f {
            Func::Open => self.open(args)?,
            Func::Close => {
                let g = if args.is_empty() { Some(selected()) } else { self.handle_arg(args.first())? };
                match g.as_ref().and_then(|g| io::stream(g)) {
                    Some(h) => {
                        g.iter().for_each(super::formats::start_again);
                        Sv::bool(h.close())
                    }
                    None => {
                        if let Some(g) = g {
                            self.warn_no_file(Some(&g), "close()")?;
                        }
                        io::set_errno(EBADF);
                        Sv::bool(false)
                    }
                }
            }
            Func::Closedir => match self.open_directory(args, op)? {
                Some(h) => {
                    h.close_dir();
                    Sv::Int(1)
                }
                None => Sv::Undef,
            },
            Func::Binmode => {
                let g = self.handle_arg(args.first())?;
                let layers = args.get(1).map(|a| self.scalar(a)).transpose()?;
                let layers = layers.map_or(":raw".into(), |l| l.to_text());
                match self.open_file(g, op)? {
                    Some(h) if self.set_layers(&h, &layers)? => Sv::Int(1),
                    _ => Sv::Undef,
                }
            }
            Func::Alarm => {
                for a in args {
                    self.scalar(a)?;
                }
                Sv::Int(1)
            }
            Func::Eof => {
                let h = match args.first() {
                    Some(_) => {
                        let g = self.reading_handle(args)?;
                        let h = g.as_ref().and_then(|g| io::stream(g));
                        if let Some(h) = h.as_ref().filter(|h| h.is_output()) {
                            self.warn_wrong_way(g.as_deref(), "output")?;
                            h.set_error(EBADF);
                        }
                        h
                    }
                    None => io::last_read(),
                };
                Sv::bool(h.map_or(Ok(true), |h| self.at_end(&h))?)
            }
            Func::EofAll => {
                let g = symtab::glob(b"main::ARGV");
                Sv::bool(!self.has_more_arguments(&g)?)
            }
            Func::Fileno => {
                let h = self.handle_arg(args.first())?;
                h.and_then(|g| io::stream(&g)).and_then(|h| h.number()).into()
            }
            Func::Seek => {
                let g = self.reading_handle(args)?;
                let pos = to_iv(&self.scalar(&args[1])?);
                let whence = to_iv(&self.scalar(&args[2])?);
                Sv::bool(self.open_file(g, op)?.map_or(Ok(false), |h| self.seek_to(&h, pos, whence))?)
            }
            Func::Sysseek => {
                let g = self.reading_handle(args)?;
                let pos = to_iv(&self.scalar(&args[1])?);
                let whence = to_iv(&self.scalar(&args[2])?);
                match self.open_file(g, op)?.filter(|h| h.seek(pos, whence)).map(|h| h.tell()) {
                    Some(0) => Sv::str("0 but true"),
                    Some(at) => Sv::Int(at),
                    None => Sv::Undef,
                }
            }
            Func::Tell => {
                let h = if args.is_empty() {
                    io::last_read()
                } else {
                    let g = self.reading_handle(args)?;
                    self.open_file(g, op)?
                };
                h.map_or(Ok(-1), |h| self.tell(&h))?.into()
            }
            Func::Read | Func::Sysread => self.read(args, op)?,
            Func::Syswrite => self.write_part(args)?,
            Func::Getc => {
                let g = match args.first() {
                    Some(_) => self.handle_arg(args.first())?,
                    None => Some(symtab::glob(b"main::STDIN")),
                };
                let c = match self.input_file(g, op)? {
                    Some(h) => self.read_characters(&h, 1)?.filter(|c| !c.is_empty()),
                    None => None,
                };
                if c.is_none() {
                    io::set_errno(EBADF);
                }
                c.into()
            }
            Func::Sysopen => self.open_with_flags(args)?,
            Func::Flock => {
                let g = self.handle_arg(args.first())?;
                let how = to_iv(&self.scalar(&args[1])?);
                Sv::Int(self.open_file(g, op)?.is_some_and(|h| h.lock(how)).into())
            }
            Func::Rewinddir | Func::Seekdir => {
                let h = self.open_directory(args, op)?;
                let pos = args.get(1).map_or(Ok(Sv::Int(0)), |e| self.scalar(e)).map(|v| to_iv(&v))?;
                h.map_or(Sv::Undef, |h| Sv::bool(h.seek_entry(pos)))
            }
            Func::Telldir => self.open_directory(args, op)?.and_then(|h| h.entry_position()).into(),
            Func::Opendir => {
                let g = self.new_handle(&args[0])?;
                let dir = self.string_arg(&args[1], op, true)?;
                if io::stream(&g).is_some_and(|h| h.is_open() && !h.is_dir()) {
                    let name = short_name(&g);
                    let msg = format!("Cannot open {name} as a dirhandle: it is already open as a filehandle");
                    return Err(self.die(msg));
                }
                let h = FileHandle::open_dir(&dir);
                let ok = h.is_some();
                if ok || g.io().is_some_and(|h| h.is_dir()) {
                    g.set_io(h);
                }
                if ok { Sv::Int(1) } else { Sv::Undef }
            }
            Func::Readdir => self.open_directory(args, op)?.and_then(|h| h.next_entry()).into(),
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
            Func::Select => match args {
                // `select(undef, undef, undef, $seconds)`
                [_, _, _, t] => {
                    self.sleep(t)?;
                    Sv::Int(0)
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
            },
            Func::Sleep => match args.first() {
                Some(e) => self.sleep(e)?,
                None => Sv::Int(0),
            },
            Func::Unlink => {
                let args = if args.is_empty() { &[Expr::Topic] } else { args };
                let values = self.values(args)?;
                let remove = |name: &Path| {
                    // (directories are never deleted)
                    if Stat::of_link(name)?.is_dir() { Err(error_from(EISDIR)) } else { std::fs::remove_file(name) }
                };
                self.change_files(args, &values, 0, op, remove, None)?
            }
            Func::Mkdir => {
                let name = self.string_arg(args.first().unwrap_or(&Expr::Topic), op, true)?;
                let mode = args.get(1).map_or(Ok(Sv::Int(0o777)), |e| self.scalar(e))?.to_int();
                Self::succeeded(make_dir(name.strip_suffix(b"/").unwrap_or(&name), mode as u32))
            }
            Func::Rmdir => {
                let name = self.string_arg(&args[0], op, true)?;
                Self::succeeded(std::fs::remove_dir(path(&name)))
            }
            Func::Rename => {
                let from = self.string_arg(&args[0], op, false)?;
                let to = self.string_arg(&args[1], op, false)?;
                Self::succeeded(rename(&path(&from), &path(&to)))
            }
            Func::Link => {
                let from = self.string_arg(&args[0], op, false)?;
                let to = self.string_arg(&args[1], op, false)?;
                Self::succeeded(std::fs::hard_link(path(&from), path(&to)))
            }
            Func::Symlink => {
                let from = self.string_arg(&args[0], op, false)?;
                let to = self.string_arg(&args[1], op, false)?;
                #[cfg(unix)]
                let r = std::os::unix::fs::symlink(path(&from), path(&to));
                #[cfg(not(unix))]
                let r = Err::<(), _>(std::io::Error::from(std::io::ErrorKind::Unsupported));
                let _ = (&from, &to);
                Self::succeeded(r)
            }
            Func::Readlink => {
                let name = self.string_arg(&args[0], op, true)?;
                match std::fs::read_link(path(&name)) {
                    Ok(p) => path_bytes(&p).into(),
                    Err(e) => {
                        io::set_error(&e);
                        Sv::Undef
                    }
                }
            }
            Func::Chdir => {
                let dir = match args.first() {
                    Some(e) => self.scalar(e)?,
                    None => ["HOME", "LOGDIR"].iter().find_map(|v| objects::env(v).defined()).unwrap_or_default(),
                };
                if let Some(g) = handle_for_name(&dir) {
                    let h = io::stream(&g).filter(|h| h.is_open());
                    if h.is_none() {
                        self.warn(format!("{op}() on unopened filehandle {}", short_name(&g)))?;
                    }
                    return Ok(Self::succeeded(with_file(h, stat::enter)));
                }
                if let Some(e) = args.first().filter(|_| dir.is_undef()) {
                    self.uninitialized(e, op, true)?;
                }
                Self::succeeded(std::env::set_current_dir(path(&self.text(&dir)?)))
            }
            Func::Chmod => {
                let values = self.values(args)?;
                let mode = self.first_numbers(args, &values, 1, op)?[0] as u32;
                let of_handle = |f: &File| stat::set_mode_of(f, mode);
                self.change_files(args, &values, 1, op, |name| stat::set_mode(name, mode), Some(&of_handle))?
            }
            Func::Chown => {
                let values = self.values(args)?;
                if values.len() < 3 {
                    return Ok(Sv::Int(0));
                }
                let numbers = self.first_numbers(args, &values, 2, op)?;
                // (-1 stands for "no change")
                let id = |i: usize| u32::try_from(numbers[i]).ok();
                let (user, group) = (id(0), id(1));
                let of_handle = |f: &File| stat::set_owner_of(f, user, group);
                self.change_files(args, &values, 2, op, |name| stat::set_owner(name, user, group), Some(&of_handle))?
            }
            Func::Utime => {
                let values = self.values(args)?;
                if values.len() < 3 {
                    return Ok(Sv::Int(0));
                }
                // the current time if both are `undef` itself, and not an undefined variable
                let times = if starts_with_undef(args, 2) {
                    None
                } else {
                    let numbers = self.first_numbers(args, &values, 2, op)?;
                    Some((numbers[0], numbers[1]))
                };
                let of_handle = |f: &File| stat::set_times_of(f, times);
                self.change_files(args, &values, 2, op, |name| stat::set_times(name, times), Some(&of_handle))?
            }
            Func::Truncate => {
                let v = self.scalar(&args[0])?;
                let len = u64::try_from(to_iv(&self.number_arg(&args[1], op)?));
                let set_len = |f: &File| f.set_len(len.map_err(|_| error_from(EINVAL))?);
                let done = match handle_for_name(&v) {
                    Some(g) => with_file(io::stream(&g), set_len),
                    None => {
                        if v.is_undef() {
                            self.uninitialized(&args[0], op, true)?;
                        }
                        let file = File::options().write(true).open(path(&self.text(&v)?));
                        file.and_then(|f| set_len(&f))
                    }
                };
                if Self::succeeded(done).truthy() { Sv::Int(1) } else { Sv::Undef }
            }
            Func::Umask => {
                let new = args.first().map(|e| self.scalar(e)).transpose()?.and_then(Sv::defined);
                Sv::Int(system::umask(new.map(|v| to_iv(&v))))
            }
            Func::Stat | Func::Lstat => {
                let mut l = Vec::new();
                self.stat(f, args, &mut l)?;
                Sv::bool(!l.is_empty())
            }
            Func::Glob => {
                let p = self.string_arg(&args[0], op, true)?;
                // each call returns the next name
                let id = to_iv(&self.number_arg(&args[1], op)?);
                let list = match self.globs.iter_mut().find(|g| g.0 == id) {
                    Some(g) => &mut g.1,
                    None => {
                        self.globs.push((id, glob::glob(&p).into()));
                        &mut self.globs.last_mut().ok_or_else(|| Box::new(super::Ctl::Die(Sv::Undef)))?.1
                    }
                };
                match list.pop_front() {
                    Some(name) => name.into(),
                    None => {
                        self.globs.retain(|g| g.0 != id);
                        Sv::Undef
                    }
                }
            }
            Func::System => {
                let v = self.values(args)?;
                let status = io::system(&v);
                if status == -1 {
                    self.warn_no_program(&v)?;
                }
                status.into()
            }
            Func::SystemFile => {
                let v = self.values(args)?;
                let status = io::system_file(&v[0], &v[1..]);
                if status == -1 {
                    self.warn_no_program(&v[..1])?;
                }
                status.into()
            }
            Func::ExecFile => {
                let v = self.values(args)?;
                io::exec_file(&v[0], &v[1..]);
                self.warn(no_program(&v[..1]))?;
                Sv::Int(0)
            }
            Func::Exec => {
                let v = self.values(args)?;
                if !matches!(&v[..], [one] if one.to_pstr().trim_ascii().is_empty()) {
                    io::exec(&v);
                    self.warn(no_program(&v))?;
                }
                Sv::Int(0)
            }
            Func::Backtick => {
                let c = self.string_arg(&args[0], op, true)?;
                self.backtick(c)?.into()
            }
            Func::Exit => {
                let n = match args.first() {
                    Some(e) => to_iv(&self.scalar(e)?),
                    None => 0,
                };
                io::exit(n as i32);
            }
            Func::Getppid => Sv::Int(parent_process()),
            Func::Kill => {
                let mut values = self.values(args)?.into_iter();
                let signal = values.next().unwrap_or_default();
                let name = signal.to_text();
                let (name, to_group) = name.strip_prefix('-').map_or((&name[..], false), |n| (n, true));
                let number = match name.parse() {
                    Ok(n) => n,
                    Err(_) => match system::signal_number(name) {
                        Some(n) => n,
                        None => return Err(self.die(format!("Unrecognized signal name \"{name}\""))),
                    },
                };
                let ids = values.map(|v| if to_group { -v.to_int() } else { v.to_int() });
                let sent = ids.filter(|&id| Self::succeeded(system::send_signal(id, number)).truthy());
                Sv::Int(sent.count() as i64)
            }
            Func::DoFile => self.do_file(args, Want::Scalar)?.into_scalar(),
            Func::Write => self.write_format(args)?,
            Func::Formline => self.formline(args)?,
            _ => self.process_func(f, args)?,
        })
    }

    /// The same functions in list context. Returns false for those that return a single value.
    pub(super) fn file_func_list(&mut self, f: Func, args: &[Expr], out: &mut Vec<Sv>) -> R<bool> {
        if f == Func::Readline {
            if let Some(lines) = self.tied_function(f, args, Want::List)? {
                out.extend(lines.into_list());
                return Ok(true);
            }
        }
        match f {
            Func::Readdir => {
                if let Some(h) = self.open_directory(args, f.desc())? {
                    while let Some(name) = h.next_entry() {
                        out.push(name.into());
                    }
                }
            }
            Func::Readline => {
                let h = self.readline_argument(args)?;
                match self.overloaded_lines(&h)? {
                    Some(lines) => out.extend(lines),
                    None => {
                        let h = self.readline_handle(args, &h)?;
                        self.read_lines(h, out)?;
                    }
                }
            }
            Func::Stat | Func::Lstat => self.stat(f, args, out)?,
            Func::Glob => {
                let p = self.string_arg(&args[0], f.desc(), true)?;
                out.extend(glob::glob(&p).into_iter().map(Sv::Str));
            }
            Func::Backtick => {
                let c = self.string_arg(&args[0], f.desc(), true)?;
                if let Some(text) = self.backtick(c)? {
                    out.extend(io::lines(text).into_iter().map(Sv::Str));
                }
            }
            Func::DoFile => out.extend(self.do_file(args, Want::List)?.into_list()),
            _ => return self.process_func_list(f, args, out),
        }
        Ok(true)
    }

    /// The first `n` arguments of a function are integers, and 0 if they are missing.
    fn first_numbers(&mut self, args: &[Expr], values: &[Sv], n: usize, op: &str) -> R<Vec<i64>> {
        let given = &values[..n.min(values.len())];
        let numbers = self.with_warnings(None, args, given, op, || {
            given.iter().map(|v| to_iv(&numify_warn(v, op))).collect::<Vec<i64>>()
        })?;
        Ok(numbers.into_iter().chain(std::iter::repeat(0)).take(n).collect())
    }

    /// Do something with each file in a list, which starts after the first values. Returns the number of files for
    /// which this worked. Handles are used if there is a function for them.
    fn change_files(
        &mut self,
        args: &[Expr],
        values: &[Sv],
        first: usize,
        op: &str,
        by_name: impl Fn(&Path) -> std::io::Result<()>,
        by_handle: Option<&dyn Fn(&File) -> std::io::Result<()>>,
    ) -> R<Sv> {
        let mut done = 0i64;
        for (i, v) in values.iter().enumerate().skip(first) {
            let result = match (by_handle, handle_for_name(v)) {
                (Some(by_handle), Some(g)) => {
                    let h = io::stream(&g).filter(|h| h.is_open());
                    if h.is_none() && op == "utime" {
                        continue; // (this doesn't set `$!`)
                    }
                    with_file(h, by_handle)
                }
                _ => {
                    if v.is_undef() {
                        self.uninitialized_item(None, args, i, op)?;
                    }
                    let name = self.text(v)?;
                    if !self.is_valid_name(&name, op)? {
                        continue;
                    }
                    by_name(&path(&name))
                }
            };
            match result {
                Ok(()) => done += 1,
                Err(e) => io::set_error(&e),
            }
        }
        Ok(Sv::Int(done))
    }

    fn sleep(&mut self, e: &Expr) -> R<Sv> {
        let t = self.scalar(e)?.to_num();
        if t > 0.0 && t < 1e9 {
            std::thread::sleep(std::time::Duration::from_secs_f64(t));
        }
        Ok(Sv::Int(t as i64))
    }

    // ---- reading and writing -----------------------------------------------------------------------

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

    fn backtick(&mut self, command: PStr) -> R<Option<PStr>> {
        let out = io::backtick(&command);
        if out.is_none() {
            self.warn_no_program(&[command.into()])?;
        }
        out.map(|text| self.text_of_command(text)).transpose()
    }

    /// Open a file with the given layers, or with those of `use open`.
    fn open_with_layers(
        &mut self,
        mode: &str,
        layers: Option<&str>,
        target: &[Sv],
        stdin: bool,
    ) -> R<Option<Rc<FileHandle>>> {
        let is_input = mode.starts_with('<') || mode == "-|";
        let layers = layers.map(str::to_string).or_else(|| self.default_layers(is_input)).unwrap_or_default();
        if !self.are_layers(&crate::perl::layers::split_layers(&layers))? {
            return Ok(None);
        }
        if let Some(Sv::Ref(r)) = target.first().filter(|_| is_input) {
            if r.borrow().to_pstr().downgraded().is_none() {
                self.warn("Strings with code points over 0xFF may not be mapped into in-memory file handles\n")?;
            }
        }
        let h = if stdin { Some(FileHandle::stdin()) } else { FileHandle::open(mode, target) };
        let Some(h) = h else { return Ok(None) };
        Ok((layers.is_empty() || self.set_layers(&h, &layers)?).then_some(h))
    }

    /// Warn about a program that can't be started. Perl does this in the new process, so nobody sees the message if
    /// warnings are being caught, or if they go to the output of the program.
    fn warn_no_program(&mut self, args: &[Sv]) -> R<()> {
        let is_output = args.len() == 1 && args[0].to_pstr().trim_ascii_end().ends_with(b" 2>&1");
        let is_caught = is_output || crate::perl::is_catching() || self.has_warning_handler();
        if is_caught { Ok(()) } else { self.warn(no_program(args)) }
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

    fn open(&mut self, args: &[Expr]) -> R<Sv> {
        let g = self.new_handle(&args[0])?;
        let mut rest = self.values(&args[1..])?;
        if rest.is_empty() {
            return Err(self.die("Not enough arguments for open"));
        }
        let mode;
        let mut text = PStr::EMPTY;
        if rest.len() == 1 {
            // the mode is part of the name
            text = self.text(&rest[0])?;
            let (m, name) = split_mode(&text);
            mode = m.to_string();
            rest = vec![Sv::from(name)];
        } else {
            mode = self.text(&rest.remove(0))?.to_text().trim().to_string();
        }
        if let ">&" | ">>&" | "<&" | ">&=" | "<&=" = &mode[..] {
            // another name for an open file
            if let Some(h) = self.handle(&rest[0])?.and_then(|g| io::stream(&g)) {
                g.set_io(Some(h));
                return Ok(Sv::Int(1));
            }
        }
        if let Some(h) = g.io() {
            if h.is_dir() {
                let msg = format!("Cannot open {} as a filehandle: it is already open as a dirhandle", short_name(&g));
                return Err(self.die(msg));
            }
            h.close_to_reopen();
        }
        let base = mode.split(':').next().unwrap_or("").trim().to_string();
        if !matches!(
            &base[..],
            "<" | ">" | ">>" | "+<" | "+>" | "+>>" | "|-" | "-|" | "<&" | ">&" | ">>&" | "<&=" | ">&="
        ) {
            return Err(self.die(format!("Unknown open() mode '{mode}'")));
        }
        if is_file_mode(&base) && args.len() == 3 && starts_with_undef(&args[2..], 1) {
            let ok = io::set_file(&g, FileHandle::temporary());
            return Ok(if ok { Sv::Int(1) } else { Sv::Undef });
        }
        let mut rest = self.plain_values(rest)?;
        let is_name = is_file_mode(&base) && !matches!(rest[0], Sv::Ref(_));
        if is_name {
            rest[0] = Sv::Str(self.text(&rest[0])?);
        }
        if is_name && !self.is_valid_name(&rest[0].to_pstr(), "open")? {
            return Ok(Sv::Undef);
        }
        let is_stdin = !text.is_empty() && base == "<" && matches!(&rest[0], Sv::Str(name) if name == "-");
        let h = self.open_with_layers(&base, mode.split_once(':').map(|m| m.1), &rest, is_stdin)?;
        let ok = io::set_file(&g, h);
        // (there is no warning if the mode is an argument of its own)
        if let Some(msg) = line_break_warning(&text, "open").filter(|_| !ok && base == "<") {
            self.warn(msg)?;
        }
        if !ok && matches!(&base[..], "|-" | "-|") {
            self.warn_no_program(&rest)?;
        }
        Ok(if ok { Sv::Int(1) } else { Sv::Undef })
    }

    /// `read($fh, $buff, $len, $offset)`
    fn read(&mut self, args: &[Expr], op: &str) -> R<Sv> {
        let g = self.handle_arg(args.first())?;
        let place = self.place(&args[1])?;
        let Ok(len) = usize::try_from(to_iv(&self.scalar(&args[2])?)) else {
            return Err(self.die("Negative length"));
        };
        let offset = match args.get(3) {
            Some(e) => to_iv(&self.scalar(e)?),
            None => 0,
        };
        let Some(h) = self.input_file(g, op)? else { return Ok(Sv::Undef) };
        if op == "sysread" && h.layers.is_text() {
            return Err(self.die("sysread() isn't allowed on :utf8 handles"));
        }
        let old = self.load(&place)?;
        let old = self.text(&old)?;
        let size = old.char_count();
        let at = if offset < 0 { size as i64 + offset } else { offset };
        let Ok(at) = usize::try_from(at) else { return Err(self.die("Offset outside string")) };
        let Some(data) = self.read_characters(&h, len)? else { return Ok(Sv::Undef) };
        let count = data.char_count();
        let start = old.slice(..old.byte_position(at.min(size)));
        let filler = vec![0u8; at.min(1 << 30).saturating_sub(size)];
        self.store(&place, pcat![start, filler, data].into())?;
        Ok(count.into())
    }

    /// `syswrite($fh, $data, $len, $offset)`: the number of bytes that were written
    fn write_part(&mut self, args: &[Expr]) -> R<Sv> {
        let g = self.handle_arg(args.first())?;
        let data = self.string_arg(&args[1], "syswrite", true)?;
        if g.as_ref().and_then(|g| io::stream(g)).is_some_and(|h| h.layers.is_text()) {
            return Err(self.die("syswrite() isn't allowed on :utf8 handles"));
        }
        let data = data.downgraded().ok_or_else(|| self.die("Wide character in syswrite"))?;
        let len = args.get(2).map(|e| self.scalar(e)).transpose()?.and_then(Sv::defined).map(|v| to_iv(&v));
        let offset = args.get(3).map_or(Ok(Sv::Int(0)), |e| self.scalar(e))?.to_int();
        if len.is_some_and(|n| n < 0) {
            return Err(self.die("Negative length"));
        }
        let start = if offset < 0 { offset + data.len() as i64 } else { offset };
        let Some(start) = usize::try_from(start).ok().filter(|s| *s <= data.len()) else {
            return Err(self.die("Offset outside string"));
        };
        let end = len.map_or(data.len(), |n| start.saturating_add(n as usize).min(data.len()));
        let ok = self.write_to(g, &data.slice(start..end), "syswrite")?;
        Ok(if ok.truthy() { (end - start).into() } else { Sv::Undef })
    }

    /// `sysopen($fh, $name, $flags, $mode)`
    fn open_with_flags(&mut self, args: &[Expr]) -> R<Sv> {
        let g = self.new_handle(&args[0])?;
        let name = self.string_arg(&args[1], "sysopen", true)?;
        let flags = to_iv(&self.scalar(&args[2])?);
        let mode = args.get(3).map_or(Ok(Sv::Int(0o666)), |e| self.scalar(e))?.to_int();
        if let Some(h) = g.io() {
            h.close_to_reopen();
        }
        let ok = io::set_file(&g, FileHandle::open_with_flags(&name, flags as i32, mode as u32));
        if let Some(h) = io::last_read().filter(|_| ok) {
            h.set_line(0);
        }
        Ok(Sv::bool(ok))
    }

    /// `<$fh>` in scalar context
    pub(in crate::perl) fn read_line(&mut self, g: Option<Rc<Glob>>) -> R<Sv> {
        if let Some(object) = g.as_ref().and_then(|g| g.tied()) {
            return self.tied_scalar(&object, "READLINE", Vec::new());
        }
        self.one_line(g.as_ref(), true)
    }

    /// The next line of a file. Where only one is wanted, a file without lines can give an empty text.
    fn one_line(&mut self, g: Option<&Rc<Glob>>, is_single: bool) -> R<Sv> {
        let Some(g) = g else { return self.input_file(None, "readline").map(|_| Sv::Undef) };
        if g.name == "main::ARGV" {
            return self.read_from_arguments(g, is_single);
        }
        let h = self.input_file(Some(g.clone()), "readline")?;
        let line = self.next_line(g)?;
        Ok(line.or_else(|| h.filter(|_| is_single)?.empty_text()).into())
    }

    /// `<>`: read a line of the files whose names are in `@ARGV`, or of the standard input if there are none.
    fn read_from_arguments(&mut self, g: &Rc<Glob>, is_single: bool) -> R<Sv> {
        if g.io().is_none_or(|h| !h.is_open()) {
            if !READING_ARGUMENTS.get() {
                if let Some(h) = g.io() {
                    h.set_line(0);
                }
                if g.array().borrow().is_empty() {
                    READING_ARGUMENTS.set(true);
                    g.set("-");
                    io::set_file(g, Some(FileHandle::stdin()));
                }
            }
            if g.io().is_none_or(|h| !h.is_open()) && !self.open_next_argument(g)? {
                return Ok(Sv::Undef);
            }
        }
        loop {
            if let Some(line) = self.next_line(g)? {
                return Ok(line.into());
            }
            if let Some(text) = g.io().filter(|_| is_single).and_then(|h| h.empty_text()) {
                return Ok(text.into());
            }
            if !self.open_next_argument(g)? {
                return Ok(Sv::Undef);
            }
        }
    }

    /// `eof()`: is there anything left in the files of `@ARGV`? This opens the next one if the current one has ended.
    fn has_more_arguments(&mut self, g: &Rc<Glob>) -> R<bool> {
        if g.io().is_none_or(|h| !h.is_open()) {
            if !READING_ARGUMENTS.get() && g.array().borrow().is_empty() {
                READING_ARGUMENTS.set(true);
                g.set("-");
                io::set_file(g, Some(FileHandle::stdin()));
            } else if !self.open_next_argument(g)? {
                return Ok(false);
            }
        }
        while g.io().map_or(Ok(true), |h| self.at_end(&h))? {
            // (the last file stays open, so that `<>` notices its end as well)
            if g.array().borrow().is_empty() || !self.open_next_argument(g)? {
                return Ok(false);
            }
        }
        Ok(true)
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
            if let Some(h) = g.io() {
                h.close_to_reopen();
            }
            let text = self.text(&name)?;
            // (a name for `<<>>` has no special meaning)
            let (mode, target) = if self.plain_names { ("<", &text[..]) } else { split_mode(&text) };
            let h = if (mode, target) == ("<", b"-") && !self.plain_names {
                Some(FileHandle::stdin())
            } else {
                self.open_with_layers(mode, None, &[Sv::from(target)], false)?
            };
            if io::set_file(g, h) {
                return Ok(true);
            }
            self.warn(pcat!["Can't open ", text, ": ", io::errno().to_pstr()])?;
        }
        READING_ARGUMENTS.set(false);
        if let Some(h) = g.io() {
            h.close_to_reopen();
        }
        Ok(false)
    }

    /// `<$fh>` in list context
    pub(in crate::perl) fn read_lines(&mut self, h: Option<Rc<Glob>>, out: &mut Vec<Sv>) -> R<()> {
        if let Some(object) = h.as_ref().and_then(|g| g.tied()) {
            out.extend(self.tied_call(&object, "READLINE", Vec::new(), Want::List)?.into_list());
            return Ok(());
        }
        loop {
            match self.one_line(h.as_ref(), false)? {
                Sv::Undef => return Ok(()),
                v => out.push(v),
            }
        }
    }

    /// Write data to a file handle. `op` is the name of the function.
    pub(super) fn write_to(&mut self, handle: Option<Rc<Glob>>, data: &PStr, op: &str) -> R<Sv> {
        let Some(h) = self.open_file(handle.clone(), op)? else { return Ok(Sv::Undef) };
        if h.is_input() {
            self.warn_wrong_way(handle.as_deref(), "input")?;
            io::set_errno(EBADF);
            return Ok(Sv::Undef);
        }
        let bytes = self.encoded(&h, data, op)?;
        let done = h.write(&bytes) && (op == "syswrite" || !h.has_failed());
        Ok(if done { Sv::Int(1) } else { Sv::Undef })
    }

    /// The reference to a file handle with which its methods are called: `STDOUT->flush`, `$fh->close`.
    pub(super) fn handle_object(&mut self, v: &Sv) -> Option<Sv> {
        let glob = match v {
            Sv::Str(name) if matches!(&name[..], b"STDIN" | b"STDOUT" | b"STDERR") => objects::handle_of(v),
            Sv::Str(name) => symtab::find(&self.full_name(name)),
            Sv::Glob(_) | Sv::Ref(_) => objects::handle_of(v),
            _ => None,
        };
        let glob = glob.filter(|g| g.io().is_some() || io::stream(g).is_some())?;
        Some(if matches!(v, Sv::Ref(_)) { v.clone() } else { glob.reference() })
    }

    // ---- information about files ---------------------------------------------------------------------

    /// Information about the file with this name. `op` is the name of the operator for warnings.
    fn stat_of_name(&mut self, name: &[u8], op: &str) -> R<Option<Stat>> {
        if !self.is_valid_name(name, op)? {
            return Ok(None);
        }
        let file = path(name);
        let r = if is_link_test(op) { Stat::of_link(&file) } else { Stat::of(&file) };
        if r.is_err() {
            self.warn_line_break(name, if op == "ftlink" { "lstat" } else { "stat" })?;
        }
        Ok(r.inspect_err(io::set_error).ok())
    }

    /// Warn if a file isn't found because its name ends with a line break. `call` is what has failed.
    fn warn_line_break(&mut self, name: &[u8], call: &str) -> R<()> {
        line_break_warning(name, call).map_or(Ok(()), |msg| self.warn(msg))
    }

    /// Information about an open file.
    fn stat_of_handle(&mut self, g: &Glob, op: &str, call: &str) -> R<Option<Stat>> {
        if op == "lstat" {
            self.warn(format!("lstat() on filehandle {}", short_name(g)))?;
        }
        let h = io::stream(g).filter(|h| h.is_open());
        let is_open = h.is_some();
        let stat = with_file(h, Stat::of_file).inspect_err(io::set_error).ok();
        // (tests of files don't warn about a handle for a file in memory)
        if !is_open || stat.is_none() && matches!(op, "stat" | "lstat") {
            self.warn_no_file(Some(g), call)?;
        }
        Ok(stat)
    }

    /// Warn about a file name with a NUL character. No file is used then.
    fn is_valid_name(&mut self, name: &[u8], op: &str) -> R<bool> {
        let Some(msg) = nul_warning(name, op) else { return Ok(true) };
        self.warn(msg)?;
        io::set_errno(ENOENT);
        Ok(false)
    }

    /// `-e $file` and the like
    pub(super) fn file_test(&mut self, test: u8, v: &Sv) -> R<Sv> {
        match test {
            b't' => {
                let stream = self.handle(v)?.and_then(|g| io::stream(&g)).filter(|h| h.is_open());
                return Ok(stream.map_or(Sv::Undef, |h| Sv::bool(h.is_terminal())));
            }
            b'T' | b'B' if is_last_file(v) => return self.test_last_file(test),
            b'T' | b'B' => {
                let handle = handle_for_name(v);
                LAST_FILE.set(TestedFile {
                    name: if handle.is_some() { PStr::default() } else { self.text(v)? },
                    handle: handle.as_ref().map_or_else(Weak::new, Rc::downgrade),
                    ..TestedFile::default()
                });
                return self.test_text(test, handle.map(|g| (g, true)));
            }
            _ => {}
        }
        self.find_file(v, test_name(test), &format!("-{}", char::from(test)))?;
        self.test_last_file(test)
    }

    /// `-e _`: another test of the last file
    pub(super) fn test_last_file(&mut self, test: u8) -> R<Sv> {
        if matches!(test, b'T' | b'B') {
            let handle = LAST_FILE.with_borrow(|l| l.handle.upgrade());
            return self.test_text(test, handle.map(|g| (g, false)));
        }
        let file = LAST_FILE.with_borrow(Clone::clone);
        if test == b'l' && !file.of_link {
            return Err(self.die("The stat preceding -l _ wasn't an lstat"));
        }
        let Some(s) = file.stat else { return Ok(Sv::Undef) };
        let age = |time: f64| Sv::Num((symtab::glob(b"main::^T").get().to_num() - time.floor()) / 86400.0);
        Ok(Sv::bool(match test {
            b's' => return Ok(Sv::Int(s.size)),
            b'M' => return Ok(age(s.mtime)),
            b'A' => return Ok(age(s.atime)),
            b'C' => return Ok(age(s.ctime)),
            b'e' => true,
            b'z' => s.size == 0,
            b'f' => s.is_file(),
            b'd' => s.is_dir(),
            b'l' => s.is_link(),
            b'p' => s.is_fifo(),
            b'S' => s.is_socket(),
            b'b' => s.is_block_device(),
            b'c' => s.is_char_device(),
            b'r' | b'R' => s.may_access(Access::Read),
            b'w' | b'W' => s.may_access(Access::Write),
            b'x' | b'X' => s.may_access(Access::Execute),
            b'u' => s.mode & 0o4000 != 0,
            b'g' => s.mode & 0o2000 != 0,
            b'k' => s.mode & 0o1000 != 0,
            // -o and -O: the file belongs to the user
            _ => s.is_owner(),
        }))
    }

    /// `-T` and `-B`: does the start of the file look like text? This is about the last file, or about a handle, which
    /// may be named in warnings.
    fn test_text(&mut self, test: u8, handle: Option<(Rc<Glob>, bool)>) -> R<Sv> {
        let (op, call) = (test_name(test), format!("-{}", char::from(test)));
        let is_wanted = |is_text: bool| Sv::bool(is_text == (test == b'T'));
        let remember = |stat: &Stat| {
            LAST_FILE.with_borrow_mut(|l| (l.stat, l.of_link) = (Some(stat.clone()), false));
        };
        LAST_FILE.with_borrow_mut(|l| (l.stat, l.of_link) = (None, false));
        let data = if let Some((g, is_named)) = handle {
            let Some(h) = io::stream(&g).filter(|h| h.is_open() && !h.is_dir()) else {
                let last = symtab::glob(b"main::_");
                self.warn_no_file(Some(if is_named { &g } else { &last }), &call)?;
                io::set_errno(EBADF);
                return Ok(Sv::Undef);
            };
            match h.stat() {
                Ok(s) => {
                    remember(&s);
                    if s.is_dir() {
                        return Ok(is_wanted(false));
                    }
                    h.start_of_buffer(TEXT_SIZE)
                }
                Err(e) => {
                    io::set_error(&e);
                    return Ok(Sv::Undef);
                }
            }
        } else {
            let name = LAST_FILE.with_borrow(|l| l.name.clone());
            if !self.is_valid_name(&name, op)? {
                return Ok(Sv::Undef);
            }
            let file = match File::open(path(&name)).and_then(|f| Ok((Stat::of_file(&f)?, f))) {
                Ok((s, file)) => {
                    remember(&s);
                    if s.is_dir() {
                        return Ok(is_wanted(false));
                    }
                    file
                }
                Err(e) => {
                    self.warn_line_break(&name, "open")?;
                    io::set_error(&e);
                    return Ok(Sv::Undef);
                }
            };
            let mut data = Vec::new();
            let _ = file.take(TEXT_SIZE as u64).read_to_end(&mut data);
            data.into()
        };
        // (an empty file is both)
        Ok(if data.is_empty() { Sv::bool(true) } else { is_wanted(is_text(&data)) })
    }

    /// Get information about a file, which is a name or a handle, for the tests. `op` is the name of the
    /// operator in warnings about the name, and `call` in those about the handle. The handle `_` stands for the
    /// last file.
    fn find_file(&mut self, v: &Sv, op: &str, call: &str) -> R<()> {
        if is_last_file(v) {
            if LAST_FILE.with_borrow(|l| l.stat.is_none()) {
                io::set_errno(EBADF);
            }
            return Ok(());
        }
        let of_link = is_link_test(op);
        let mut handle = handle_for_name(v);
        if op == "ftlink" {
            if let Some(g) = handle.take() {
                self.warn(format!("Use of -l on filehandle {}", short_name(&g)))?;
            }
        }
        let file = match handle {
            Some(g) => {
                let stat = self.stat_of_handle(&g, op, call)?;
                TestedFile { stat, handle: Rc::downgrade(&g), ..TestedFile::default() }
            }
            None => {
                let name = self.text(v)?;
                TestedFile { stat: self.stat_of_name(&name, op)?, name, of_link, handle: Weak::new() }
            }
        };
        LAST_FILE.set(file);
        Ok(())
    }

    fn stat(&mut self, f: Func, args: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        let e = args.first().unwrap_or(&Expr::Topic);
        let v = self.scalar(e)?;
        if v.is_undef() {
            self.uninitialized(e, f.desc(), true)?;
        }
        if f == Func::Lstat && is_last_file(&v) && !LAST_FILE.with_borrow(|l| l.of_link) {
            return Err(self.die("The stat preceding lstat() wasn't an lstat"));
        }
        self.find_file(&v, f.desc(), &format!("{}()", f.desc()))?;
        LAST_FILE.with_borrow(|l| out.extend(l.stat.iter().flat_map(Stat::values)));
        Ok(())
    }

    // ---- modules -------------------------------------------------------------------------------------

    /// `require $x`: load a module or another file, unless this has been done before.
    pub(in crate::perl) fn require(&mut self, v: &Sv) -> R<Sv> {
        if v.is_undef() || matches!(v, Sv::Str(name) if name.is_empty()) {
            return Err(self.die("Missing or undefined argument to require"));
        }
        let name = v.to_pstr();
        if !matches!(v, Sv::Str(_)) || version::is_literal(&name) {
            return version::check_perl(v, false).map(|_| Sv::Int(1)).map_err(|e| self.die(e));
        }
        let inc = symtab::glob(b"main::INC").hash();
        if self.hash_exists(&inc, &name)? {
            if self.hash_get(&inc, &name)?.is_undef() {
                return Err(self.die(pcat!["Attempt to reload ", name, " aborted.\nCompilation failed in require"]));
            }
            return Ok(Sv::Int(1));
        }
        if modules::is_known(&name.to_text()) {
            self.hash_set(&inc, name.clone(), Sv::Str(name))?;
            return Ok(Sv::Int(1));
        }
        if !self.is_valid_name(&name, "require")? {
            let nul = name.iter().position(|b| *b == 0).unwrap_or(name.len());
            let (start, end) = (&name[..nul], name[nul..].strip_prefix(b"\0").unwrap_or_default());
            return Err(self.die(pcat!["Can't locate ", start, "\\0", end, ":   ", io::errno().to_pstr()]));
        }
        let Some((file, src)) = find_module(&name) else {
            return Err(Box::new(super::Ctl::Die(modules::not_found(&name.to_text(), self.at_line()).into())));
        };
        io::set_errno(0);
        self.hash_set(&inc, name.clone(), Sv::Str(file.clone()))?;
        let r = self.run_source(src, &file.to_text(), true, Want::Scalar);
        match r {
            Ok(out) => {
                let v = out.into_scalar();
                if !v.truthy() {
                    self.hash_delete(&inc, &name)?;
                    return Err(self.die(format!("{name} did not return a true value")));
                }
                Ok(v)
            }
            Err(c) => {
                self.hash_set(&inc, name, Sv::Undef)?;
                Err(match *c {
                    super::Ctl::Die(v) if !v.is_ref() => {
                        self.die([&v.to_pstr()[..], b"Compilation failed in require"].concat())
                    }
                    c => Box::new(c),
                })
            }
        }
    }

    /// `do $file`: run another file. Errors are returned in `$@` or `$!`.
    fn do_file(&mut self, args: &[Expr], want: Want) -> R<Out> {
        let name = self.scalar(&args[0])?;
        let name = self.text(&name)?;
        if name.is_empty() {
            return Err(self.die("Missing or undefined argument to do"));
        }
        let err = symtab::eval_error();
        let none = || if want == Want::List { Out::List(Vec::new()) } else { Out::Scalar(Sv::Undef) };
        if modules::is_known(&name.to_text()) {
            return Ok(Out::Scalar(Sv::Int(1)));
        }
        let file = if self.is_valid_name(&name, "do")? { find_module(&name) } else { None };
        let Some((file, src)) = file else {
            err.set("");
            return Ok(Out::Scalar(Sv::Undef));
        };
        io::set_errno(0);
        let inc = symtab::glob(b"main::INC").hash();
        self.hash_set(&inc, name, Sv::Str(file.clone()))?;
        let mark = self.saved.len();
        match self.run_source(src, &file.to_text(), true, want) {
            Ok(out) => {
                err.set("");
                Ok(out)
            }
            Err(c) => match *c {
                super::Ctl::Die(v) => {
                    self.restore(mark);
                    err.set(v);
                    Ok(none())
                }
                c => Err(Box::new(c)),
            },
        }
    }
}

/// Find a module or another file for `require`, and read it. The files of the user come before those that are a part of
/// this program, unless such a module needs functions that are written in Rust.
fn find_module(name: &PStr) -> Option<(PStr, PStr)> {
    let file = name.to_text();
    let own = || modules::archive::source(&file).map(|src| (name.clone(), src));
    if modules::has_native_part(&file) { own() } else { find_file(name).or_else(own) }
}

/// Find a file in the directories of `@INC`, and read it. Otherwise `$!` tells why this isn't possible.
fn find_file(name: &PStr) -> Option<(PStr, PStr)> {
    let read = |file: PStr| {
        let p = path(&file);
        if p.is_dir() {
            io::set_errno(EISDIR);
            return None;
        }
        // (Perl ignores the carriage returns of Windows on every system)
        match std::fs::read(p) {
            Ok(src) => Some((file, PStr::from(without_crlf(src)))),
            Err(e) => {
                io::set_error(&e);
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    io::set_errno(EBADF); // (from the use of the handle)
                }
                None
            }
        }
    };
    if !modules::is_searched(name) {
        return read(name.clone());
    }
    let inc = symtab::glob(b"main::INC").array();
    let dirs: Vec<PStr> = inc.borrow().iter().map(Sv::to_pstr).collect();
    dirs.iter().find_map(|d| {
        read(if d == "." { name.clone() } else { [&d[..], b"/", name].concat().into() })
    })
}

/// The name of a test like `-e` in the warnings of Perl.
fn test_name(test: u8) -> &'static str {
    match test {
        b'e' => "ftis",
        b'f' => "ftfile",
        b'd' => "ftdir",
        b'l' => "ftlink",
        b's' => "ftsize",
        b'z' => "ftzero",
        b'M' => "ftmtime",
        b'A' => "ftatime",
        b'C' => "ftctime",
        b'r' => "fteread",
        b'w' => "ftewrite",
        b'x' => "fteexec",
        b'R' => "ftrread",
        b'W' => "ftrwrite",
        b'X' => "ftrexec",
        b'o' => "fteowned",
        b'O' => "ftrowned",
        b'S' => "ftsock",
        b'c' => "ftchr",
        b'b' => "ftblk",
        b'p' => "ftpipe",
        b'u' => "ftsuid",
        b'g' => "ftsgid",
        b'k' => "ftsvtx",
        b'T' => "fttext",
        _ => "ftbinary",
    }
}

/// Does the operator use a symbolic link itself, and not the file that it points to?
fn is_link_test(op: &str) -> bool {
    matches!(op, "ftlink" | "lstat")
}

/// Is this the mode of a file (and not of a program or another handle)?
fn is_file_mode(mode: &str) -> bool {
    !mode.contains(['|', '&'])
}

/// The mode at the start (or end) of the name of a file for `open` with two arguments.
fn split_mode(text: &[u8]) -> (&'static str, &[u8]) {
    let text = text.trim_ascii();
    if let Some(rest) = text.strip_prefix(b"|") {
        return ("|-", rest.trim_ascii());
    }
    if let Some(rest) = text.strip_suffix(b"|") {
        return ("-|", rest.trim_ascii());
    }
    for mode in ["+>>", "+<", "+>", ">>&", ">&=", ">&", "<&=", "<&", ">>", ">", "<"] {
        if let Some(rest) = text.strip_prefix(mode.as_bytes()) {
            return (mode, rest.trim_ascii());
        }
    }
    ("<", text)
}

/// Create a directory with these access rights.
fn make_dir(name: &[u8], mode: u32) -> std::io::Result<()> {
    let mut dir = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, mode);
    #[cfg(not(unix))]
    let _ = (&mut dir, mode);
    dir.create(path(name))
}

/// `getppid`
fn parent_process() -> i64 {
    #[cfg(unix)]
    return std::os::unix::process::parent_id().into();
    #[cfg(not(unix))]
    0
}

/// Does data look like text (`-T`)?
fn is_text(data: &[u8]) -> bool {
    if !data.is_ascii() && is_utf8(data) {
        return true;
    }
    if data.contains(&0) {
        return false;
    }
    let is_odd = |c: u8| !(b' '..=b'~').contains(&c) && !b"\n\r\t\x08\x0c\x1b".contains(&c);
    data.iter().filter(|c| is_odd(**c)).count() * 3 <= data.len()
}

/// Is this text in the UTF-8 of Perl, which also has surrogates and characters above U+10FFFF? The last
/// character may be cut off.
fn is_utf8(mut data: &[u8]) -> bool {
    while let Some((&first, rest)) = data.split_first() {
        // (the first byte tells the length, and the smallest second byte shows that no shorter form exists)
        let (len, min) = match first {
            0..=0x7f => (0, 0),
            0xc2..=0xdf => (1, 0x80),
            0xe0..=0xef => (2, if first == 0xe0 { 0xa0 } else { 0x80 }),
            0xf0..=0xf7 => (3, if first == 0xf0 { 0x90 } else { 0x80 }),
            0xf8..=0xfb => (4, if first == 0xf8 { 0x88 } else { 0x80 }),
            0xfc..=0xfd => (5, if first == 0xfc { 0x84 } else { 0x80 }),
            0xfe => (6, 0x82),
            0xff => (12, 0x80),
            _ => return false,
        };
        let (more, rest) = rest.split_at(len.min(rest.len()));
        if more.first().is_some_and(|b| *b < min) || more.iter().any(|b| b & 0xc0 != 0x80) {
            return false;
        }
        data = rest;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Results of `-T` in Perl.
    #[test]
    fn text_files() {
        let text: [&[u8]; 8] = [
            b"abc\x01", b"ab\x01", b"caf\xe9", b"\xc3\xa9\x01\x02\0", b"\xed\xa0\x80", b"\xf4\x90\x80\x80",
            b"abc\x1a", b"\x08\x0c",
        ];
        let binary: [&[u8]; 8] = [
            b"a\0bcdefgh", b"a\x01\x01", b"\xe9\xe8\xea", b"\x0b", b"\x7f", b"a\x85", b"\xc0\x80", b"\xe0\x80\x80",
        ];
        for data in text {
            assert!(is_text(data), "{data:?}");
        }
        for data in binary {
            assert!(!is_text(data), "{data:?}");
        }
    }

    #[test]
    fn modes() {
        assert_eq!(split_mode(b" >> a b "), (">>", &b"a b"[..]));
        assert_eq!(split_mode(b"ls |"), ("-|", &b"ls"[..]));
        assert_eq!(split_mode(b"name"), ("<", &b"name"[..]));
        assert_eq!(split_mode(b"+<x"), ("+<", &b"x"[..]));
    }
}
