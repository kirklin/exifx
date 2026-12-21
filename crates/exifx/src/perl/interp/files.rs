// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for files, directories and processes.

use super::{Interp, Out, Place, Want, R};
use crate::engine::files::{line_break_warning, nul_warning, path, path_bytes, rename};
use crate::engine::out::without_crlf;
use crate::perl::ast::*;
use crate::perl::io::{self, FileHandle};
use crate::perl::symtab::{self, Glob};
use crate::perl::system::{self, Access, UserKey};
use crate::perl::num::to_iv;
use crate::perl::{glob, modules, objects, PStr, Sv};
use crate::pcat;
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;

/// Number of the error "No such file or directory" (ENOENT).
const NO_SUCH_FILE: i32 = 2;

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
    /// (missing if the file doesn't exist)
    metadata: Option<std::fs::Metadata>,
    /// This is about a symbolic link itself.
    of_link: bool,
}

fn selected() -> Rc<Glob> {
    SELECTED.with_borrow(|s| s.clone()).unwrap_or_else(|| symtab::glob(b"main::STDOUT"))
}

/// Name of a file handle for messages, without its package.
fn handle_name(g: &Glob) -> PStr {
    match g.name.windows(2).rposition(|w| w == b"::") {
        Some(i) => g.name.slice(i + 2..),
        None => g.name.clone(),
    }
}

fn no_program(args: &[Sv]) -> PStr {
    pcat!["Can't exec \"", io::program(args), "\": ", io::errno().to_pstr()]
}

impl Interp<'_> {
    /// The file handle that an expression denotes.
    fn handle_arg(&mut self, e: Option<&Expr>) -> R<Option<Rc<Glob>>> {
        let Some(e) = e else { return Ok(None) };
        let v = self.scalar(e)?;
        Ok(self.handle(&v))
    }

    /// The file handle for a value: a glob, a reference to one, or a name.
    fn handle(&mut self, v: &Sv) -> Option<Rc<Glob>> {
        objects::handle_of(v).or_else(|| match v {
            Sv::Str(s) if !s.is_empty() => Some(symtab::glob(&self.full_name(s))),
            _ => None,
        })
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
            let was_open = g.as_ref().and_then(|g| g.io()).is_some_and(|h| !h.is_dir());
            let state = if was_open { "closed" } else { "unopened" };
            let name = g.map_or(String::new(), |g| format!(" {}", handle_name(&g)));
            self.warn(format!("{op}() on {state} filehandle{name}"))?;
        }
        Ok(h)
    }

    /// The directory of the handle in the first argument. If there is none, `op` warns about it.
    fn open_directory(&mut self, args: &[Expr], op: &str) -> R<Option<Rc<FileHandle>>> {
        let Some(g) = self.handle_arg(args.first())? else { return Ok(None) };
        let h = g.io().filter(|h| h.is_dir());
        if h.is_none() {
            self.warn(format!("{op}() attempted on invalid dirhandle {}", handle_name(&g)))?;
        }
        Ok(h)
    }

    /// The names of files that are given as arguments.
    fn file_names(&mut self, args: &[Expr]) -> R<Vec<PStr>> {
        Ok(self.values(args)?.iter().map(objects::text).collect())
    }

    /// Set `$!` if there was an error.
    fn succeeded(r: std::io::Result<()>) -> Sv {
        if let Err(e) = &r {
            io::set_error(e);
        }
        Sv::Int(r.is_ok().into())
    }

    /// Built-in functions for files and processes in scalar context.
    pub(super) fn file_func(&mut self, f: Func, args: &[Expr]) -> R<Sv> {
        let op = f.desc();
        Ok(match f {
            Func::Open => self.open(args)?,
            Func::Close => {
                let g = if args.is_empty() { Some(selected()) } else { self.handle_arg(args.first())? };
                let h = g.as_ref().and_then(|g| g.io());
                if let Some(g) = g.filter(|_| h.is_none()) {
                    if matches!(args.first(), Some(Expr::Glob(_))) {
                        // (Perl has already prepared handles whose name is in the code)
                        g.set_io(Some(FileHandle::closed()));
                    } else {
                        self.warn(format!("close() on unopened filehandle {}", handle_name(&g)))?;
                    }
                }
                Sv::bool(h.is_some_and(|h| h.close()))
            }
            Func::Closedir => match self.open_directory(args, op)? {
                Some(h) => Sv::bool(h.close()),
                None => Sv::Undef,
            },
            Func::Binmode => {
                let g = self.handle_arg(args.first())?;
                let layers = args.get(1).map(|a| self.scalar(a)).transpose()?;
                match self.open_file(g, op)? {
                    Some(h) => {
                        h.binmode(layers.map(|l| l.to_text()).as_deref());
                        Sv::Int(1)
                    }
                    None => Sv::Undef,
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
                    Some(_) => self.reading_handle(args)?.and_then(|g| io::stream(&g)),
                    None => io::last_read(),
                };
                Sv::bool(h.is_none_or(|h| h.at_end()))
            }
            Func::Fileno => {
                let h = self.handle_arg(args.first())?;
                h.and_then(|g| io::stream(&g)).and_then(|h| h.number()).into()
            }
            Func::Seek => {
                let g = self.reading_handle(args)?;
                let pos = to_iv(&self.scalar(&args[1])?);
                let whence = to_iv(&self.scalar(&args[2])?);
                Sv::bool(self.open_file(g, op)?.is_some_and(|h| h.seek(pos, whence)))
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
                h.map_or(-1, |h| h.tell()).into()
            }
            Func::Read | Func::Sysread => self.read(args, op)?,
            Func::Syswrite => self.write_part(args)?,
            Func::Getc => {
                let g = match args.first() {
                    Some(_) => self.handle_arg(args.first())?,
                    None => Some(symtab::glob(b"main::STDIN")),
                };
                self.open_file(g, op)?.and_then(|h| h.read(1)).filter(|c| !c.is_empty()).into()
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
                    let name = handle_name(&g);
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
                let h = match args.first() {
                    Some(e) => self.scalar(e)?,
                    None => Sv::Glob(symtab::glob(b"main::STDIN")),
                };
                self.read_line(&h)?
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
                        SELECTED.set(Some(g));
                    }
                    Sv::Str(old.name.clone())
                }
            },
            Func::Sleep => match args.first() {
                Some(e) => self.sleep(e)?,
                None => Sv::Int(0),
            },
            Func::Unlink => {
                let names = self.names_or_topic(args)?;
                Self::count(self.valid_names(names, op)?, |n| std::fs::remove_file(path(n)))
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
                    Some(e) => self.string_arg(e, op, true)?,
                    None => std::env::var_os("HOME").map(|h| h.as_encoded_bytes().into()).unwrap_or_default(),
                };
                Self::succeeded(std::env::set_current_dir(path(&dir)))
            }
            Func::Chmod => {
                let mut values = self.values(args)?.into_iter();
                let mode = to_iv(&values.next().unwrap_or_default()) as u32;
                let names = values.map(|v| objects::text(&v)).collect();
                Self::count(self.valid_names(names, op)?, |n| set_mode(n, mode))
            }
            Func::Chown => {
                let mut values = self.values(args)?.into_iter();
                let mut id = || values.next().map_or(-1, |v| to_iv(&v));
                let (user, group) = (id(), id());
                Self::count(values.map(|v| objects::text(&v)).collect(), |n| {
                    system::change_owner(&path(n), user, group)
                })
            }
            Func::Utime => {
                let mut values = self.values(args)?.into_iter();
                let mut time = || values.next().and_then(Sv::defined).map(|v| v.to_num());
                let (atime, mtime) = (time(), time());
                let names = values.map(|v| objects::text(&v)).collect();
                Self::count(self.valid_names(names, op)?, |n| set_times(n, atime, mtime))
            }
            Func::Truncate => {
                let v = self.scalar(&args[0])?;
                let len = to_iv(&self.scalar(&args[1])?).max(0) as u64;
                if let Some(h) = objects::handle_of(&v).and_then(|g| g.io()) {
                    return Ok(Self::succeeded(h.set_len(len)));
                }
                let file = std::fs::OpenOptions::new().write(true).open(path(&objects::text(&v)));
                let done = Self::succeeded(file.and_then(|f| f.set_len(len)));
                if done.truthy() { done } else { Sv::Undef }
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
            Func::Exec => {
                let v = self.values(args)?;
                let status = io::system(&v);
                if status == -1 {
                    self.warn(no_program(&v))?;
                    return Ok(Sv::bool(false));
                }
                io::exit((status >> 8) as i32);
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
            // (there are no processes that run at the same time)
            Func::Wait | Func::Waitpid => {
                self.values(args)?;
                Sv::Int(-1)
            }
            Func::Fork => {
                io::set_error(&std::io::ErrorKind::Unsupported.into());
                Sv::Undef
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
            Func::Getlogin => system::login_name(),
            Func::Getpwuid | Func::Getpwnam | Func::Getgrgid | Func::Getgrnam => {
                let mut l = Vec::new();
                self.file_func_list(f, args, &mut l)?;
                // the name for a number, and the number for a name
                let i = if matches!(f, Func::Getpwuid | Func::Getgrgid) { 0 } else { 2 };
                l.into_iter().nth(i).unwrap_or_default()
            }
            Func::Times => Sv::Num(system::times().0),
            Func::DoFile => self.do_file(args, Want::Scalar)?.into_scalar(),
            // all others have been handled already
            _ => return Err(self.die(format!("The {} function is unimplemented", f.name()))),
        })
    }

    /// The same functions in list context. Returns false for those that return a single value.
    pub(super) fn file_func_list(&mut self, f: Func, args: &[Expr], out: &mut Vec<Sv>) -> R<bool> {
        match f {
            Func::Readdir => {
                if let Some(h) = self.open_directory(args, f.desc())? {
                    while let Some(name) = h.next_entry() {
                        out.push(name.into());
                    }
                }
            }
            Func::Readline => {
                let h = match args.first() {
                    Some(e) => self.scalar(e)?,
                    None => Sv::Glob(symtab::glob(b"main::STDIN")),
                };
                self.read_lines(&h, out)?;
            }
            Func::Stat | Func::Lstat => self.stat(f, args, out)?,
            Func::Glob => {
                let p = self.string_arg(&args[0], f.desc(), true)?;
                out.extend(glob::glob(&p).into_iter().map(Sv::Str));
            }
            Func::Backtick => {
                let c = self.string_arg(&args[0], f.desc(), true)?;
                if let Some(text) = self.backtick(c)? {
                    out.extend(text.split_inclusive(|&c| c == b'\n').map(Sv::from));
                }
            }
            Func::Getpwuid | Func::Getgrgid => {
                let id = UserKey::Id(to_iv(&self.number_arg(&args[0], f.desc())?));
                out.extend(if f == Func::Getpwuid { system::user(&id) } else { system::group(&id) });
            }
            Func::Getpwnam | Func::Getgrnam => {
                let name = UserKey::Name(self.string_arg(&args[0], f.desc(), true)?.to_vec());
                out.extend(if f == Func::Getpwnam { system::user(&name) } else { system::group(&name) });
            }
            Func::Times => {
                let (user, sys) = system::times();
                out.extend([user, sys, 0.0, 0.0].map(Sv::Num));
            }
            Func::DoFile => out.extend(self.do_file(args, Want::List)?.into_list()),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn names_or_topic(&mut self, args: &[Expr]) -> R<Vec<PStr>> {
        if args.is_empty() { self.file_names(&[Expr::Topic]) } else { self.file_names(args) }
    }

    /// Do something with each file, and count for how many it succeeded.
    fn count(names: Vec<PStr>, f: impl Fn(&PStr) -> std::io::Result<()>) -> Sv {
        let mut n = 0i64;
        for name in &names {
            match f(name) {
                Ok(()) => n += 1,
                Err(e) => io::set_error(&e),
            }
        }
        Sv::Int(n)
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
    fn new_handle(&mut self, e: &Expr) -> R<Rc<Glob>> {
        let place = self.place(e)?;
        let v = self.load(&place)?;
        if let Some(g) = self.handle(&v) {
            return Ok(g);
        }
        let g = symtab::anonymous(self.name_of_new_handle(e));
        io::add_scoped_handle();
        if !matches!(place, Place::Temp(_) | Place::Const(..)) {
            self.store(&place, Sv::new_ref(Sv::Glob(g.clone())))?;
        }
        Ok(g)
    }

    fn backtick(&mut self, command: PStr) -> R<Option<PStr>> {
        let out = io::backtick(&command);
        if out.is_none() {
            self.warn_no_program(&[command.into()])?;
        }
        Ok(out)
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
            Some(pcat!["$", name[package..], subscript])
        };
        let name = match e {
            Expr::Lex(s) | Expr::My(s) => self.slot_name(*s),
            Expr::Pkg(g) => Some(pcat!["$", handle_name(g)]),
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
            text = objects::text(&rest[0]);
            let (m, name) = split_mode(&text);
            mode = m.to_string();
            rest = vec![Sv::from(name)];
        } else {
            mode = objects::text(&rest.remove(0)).to_text().trim().to_string();
        }
        if let ">&" | ">>&" | "<&" | ">&=" | "<&=" = &mode[..] {
            // another name for an open file
            if let Some(h) = self.handle(&rest[0]).and_then(|g| io::stream(&g)) {
                g.set_io(Some(h));
                return Ok(Sv::Int(1));
            }
        }
        if let Some(h) = g.io() {
            if h.is_dir() {
                let msg = format!("Cannot open {} as a filehandle: it is already open as a dirhandle", handle_name(&g));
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
        let is_name = is_file_mode(&base) && !matches!(rest[0], Sv::Ref(_));
        if is_name && !self.is_valid_name(&objects::text(&rest[0]), "open")? {
            return Ok(Sv::Undef);
        }
        let is_stdin = !text.is_empty() && base == "<" && matches!(&rest[0], Sv::Str(name) if name == "-");
        let h = if is_stdin { Some(FileHandle::stdin()) } else { FileHandle::open(&mode, &rest) };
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
        let Some(h) = self.open_file(g, op)? else { return Ok(Sv::Undef) };
        let mut buff = objects::text(&self.load(&place)?).into_vec();
        let at = if offset < 0 { buff.len() as i64 + offset } else { offset };
        let Ok(at) = usize::try_from(at) else { return Err(self.die("Offset outside string")) };
        let Some(data) = h.read(len) else { return Ok(Sv::Undef) };
        buff.resize(at.min(1 << 30), 0);
        buff.extend_from_slice(&data);
        self.store(&place, buff.into())?;
        Ok(data.len().into())
    }

    /// `syswrite($fh, $data, $len, $offset)`: the number of bytes that were written
    fn write_part(&mut self, args: &[Expr]) -> R<Sv> {
        let h = self.scalar(&args[0])?;
        let data = self.string_arg(&args[1], "syswrite", true)?;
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
        let ok = self.write_to(Some(&h), &data[start..end], "syswrite")?;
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
    pub(super) fn read_line(&mut self, h: &Sv) -> R<Sv> {
        let Some(g) = self.handle(h) else {
            self.warn("readline() on unopened filehandle")?;
            return Ok(Sv::Undef);
        };
        if g.name == "main::ARGV" {
            return self.read_from_arguments(&g);
        }
        self.open_file(Some(g.clone()), "readline")?;
        Ok(io::read_line(&g).into())
    }

    /// `<>`: read a line of the files whose names are in `@ARGV`, or of the standard input if there are none.
    fn read_from_arguments(&mut self, g: &Rc<Glob>) -> R<Sv> {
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
            if let Some(line) = io::read_line(g) {
                return Ok(line.into());
            }
            if !self.open_next_argument(g)? {
                return Ok(Sv::Undef);
            }
        }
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
            let text = objects::text(&name);
            let (mode, target) = split_mode(&text);
            let h = if (mode, target) == ("<", b"-") {
                Some(FileHandle::stdin())
            } else {
                FileHandle::open(mode, &[Sv::from(target)])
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
    pub(super) fn read_lines(&mut self, h: &Sv, out: &mut Vec<Sv>) -> R<()> {
        loop {
            match self.read_line(h)? {
                Sv::Undef => return Ok(()),
                v => out.push(v),
            }
        }
    }

    /// Write data to a file handle, or to the selected one. `op` is the name of the function.
    pub(super) fn write_to(&mut self, handle: Option<&Sv>, data: &[u8], op: &str) -> R<Sv> {
        let g = match handle {
            Some(v) => self.handle(v),
            None => Some(selected()),
        };
        Ok(self.open_file(g, op)?.map_or(Sv::Undef, |h| Sv::bool(h.write(data))))
    }

    /// Methods of file handles: `$fh->close()`. Returns `None` if the value isn't a file handle.
    pub(super) fn handle_method(&mut self, object: &Sv, name: &PStr, args: &[Sv]) -> R<Option<Out>> {
        if !matches!(object, Sv::Glob(_) | Sv::Ref(_)) && !matches!(object, Sv::Str(s) if s.starts_with(b"STD")) {
            return Ok(None);
        }
        let Some(g) = objects::handle_of(object) else { return Ok(None) };
        let h = io::stream(&g);
        let number = |i: usize| args.get(i).map_or(0, Sv::to_int);
        let v = match &name[..] {
            b"print" | b"say" | b"syswrite" | b"write" => {
                let mut data = Sv::join("", args).into_vec();
                if name == "say" {
                    data.push(b'\n');
                }
                self.write_to(Some(object), &data, "print")?
            }
            b"printf" => {
                let Some((format, rest)) = args.split_first() else { return Ok(Some(Out::Void)) };
                let text = self.sprintf(&format.to_pstr(), rest, None, &[])?;
                self.write_to(Some(object), &text.to_pstr(), "printf")?
            }
            b"close" => Sv::bool(h.is_some_and(|h| h.close())),
            b"getline" => self.read_line(object)?,
            b"getlines" => {
                let mut l = Vec::new();
                self.read_lines(object, &mut l)?;
                return Ok(Some(Out::List(l)));
            }
            b"eof" => Sv::bool(h.is_none_or(|h| h.at_end())),
            b"opened" => Sv::bool(h.is_some_and(|h| h.is_open())),
            b"fileno" => h.and_then(|h| h.number()).into(),
            b"seek" => Sv::bool(h.is_some_and(|h| h.seek(number(0), number(1)))),
            b"tell" => h.map_or(-1, |h| h.tell()).into(),
            b"binmode" => {
                let layers = args.first().map(|l| l.to_text());
                h.filter(|h| h.is_open()).map_or(Sv::Undef, |h| {
                    h.binmode(layers.as_deref());
                    Sv::Int(1)
                })
            }
            b"autoflush" | b"flush" | b"blocking" => Sv::Int(1),
            _ => return Ok(None),
        };
        Ok(Some(Out::Scalar(v)))
    }

    // ---- information about files ---------------------------------------------------------------------

    /// Information about the file with this name. `op` is the name of the operator for warnings.
    fn metadata(&mut self, name: &[u8], op: &str) -> R<Option<std::fs::Metadata>> {
        if !self.is_valid_name(name, op)? {
            return Ok(None);
        }
        let r = if is_link_test(op) { std::fs::symlink_metadata(path(name)) } else { std::fs::metadata(path(name)) };
        if let Err(e) = &r {
            let call = match op {
                "ftlink" => "lstat",
                "fttext" | "ftbinary" => "open",
                _ => "stat",
            };
            if let Some(msg) = line_break_warning(name, call) {
                self.warn(msg)?;
            }
            io::set_error(e);
        }
        Ok(r.ok())
    }

    /// Information about an open file.
    fn metadata_of_handle(&mut self, g: &Glob, op: &str, call: &str) -> R<Option<std::fs::Metadata>> {
        if op == "ftlink" {
            self.warn(format!("Use of -l on filehandle {}", handle_name(g)))?;
            return Ok(None);
        }
        if op == "lstat" {
            self.warn(format!("lstat() on filehandle {}", handle_name(g)))?;
        }
        let stream = io::stream(g);
        if let Some(h) = stream.as_ref().filter(|h| h.is_open()) {
            return Ok(h.metadata());
        }
        let state = if stream.is_some() { "closed" } else { "unopened" };
        self.warn(format!("{call} on {state} filehandle {}", handle_name(g)))?;
        Ok(None)
    }

    /// Warn about a file name with a NUL character. No file is used then.
    fn is_valid_name(&mut self, name: &[u8], op: &str) -> R<bool> {
        let Some(msg) = nul_warning(name, op) else { return Ok(true) };
        self.warn(msg)?;
        io::set_errno(NO_SUCH_FILE);
        Ok(false)
    }

    /// Remove the names with a NUL character from a list of files, with a warning for each.
    fn valid_names(&mut self, names: Vec<PStr>, op: &str) -> R<Vec<PStr>> {
        let mut valid = Vec::with_capacity(names.len());
        for name in names {
            if self.is_valid_name(&name, op)? {
                valid.push(name);
            }
        }
        Ok(valid)
    }

    /// `-e $file` and the like
    pub(super) fn file_test(&mut self, test: u8, v: &Sv) -> R<Sv> {
        if test == b't' {
            let stream = self.handle(v).and_then(|g| io::stream(&g)).filter(|h| h.is_open());
            return Ok(stream.map_or(Sv::Undef, |h| Sv::bool(h.is_terminal())));
        }
        self.find_file(v, test_name(test), &format!("-{}", char::from(test)))?;
        let handle = if matches!(v, Sv::Glob(_) | Sv::Ref(_)) { objects::handle_of(v) } else { None };
        match handle.and_then(|g| io::stream(&g)) {
            Some(h) if matches!(test, b'T' | b'B') && h.is_open() => {
                // (this uses what would be read next)
                let pos = h.tell();
                let data = h.read(TEXT_SIZE).unwrap_or_default();
                h.seek(pos, 0);
                Ok(Sv::bool(data.is_empty() || is_text(&data) == (test == b'T')))
            }
            _ => self.test_last_file(test),
        }
    }

    /// `-e _`: another test of the last file
    pub(super) fn test_last_file(&mut self, test: u8) -> R<Sv> {
        let file = LAST_FILE.with_borrow(Clone::clone);
        if test == b'l' && !file.of_link {
            return Err(self.die("The stat preceding -l _ wasn't an lstat"));
        }
        let name = path(&file.name);
        let Some(m) = file.metadata else { return Ok(Sv::Undef) };
        let age = |t: std::io::Result<std::time::SystemTime>| {
            let then = t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            let start = symtab::glob(b"main::^T").get().to_num();
            Sv::Num((start - then.map_or(0.0, |d| d.as_secs() as f64)) / 86400.0)
        };
        Ok(match test {
            b'e' => Sv::bool(true),
            b'f' => Sv::bool(m.is_file()),
            b'd' => Sv::bool(m.is_dir()),
            b'l' => Sv::bool(m.file_type().is_symlink()),
            b's' => if m.len() > 0 { m.len().into() } else { Sv::bool(false) },
            b'z' => Sv::bool(m.len() == 0),
            b'r' | b'R' => Sv::bool(system::may_access(&m, Access::Read)),
            b'w' | b'W' => Sv::bool(system::may_access(&m, Access::Write)),
            b'x' | b'X' => Sv::bool(system::may_access(&m, Access::Execute)),
            b'M' => age(m.modified()),
            b'A' => age(m.accessed()),
            b'C' => {
                let (_, _, ctime) = crate::engine::files::file_times(&m);
                Sv::Num((symtab::glob(b"main::^T").get().to_num() - ctime) / 86400.0)
            }
            b'T' | b'B' if m.is_dir() => Sv::bool(test == b'B'),
            b'T' | b'B' => {
                let mut data = Vec::new();
                let file = std::fs::File::open(&name).and_then(|f| f.take(TEXT_SIZE as u64).read_to_end(&mut data));
                if let Err(e) = file {
                    io::set_error(&e);
                    return Ok(Sv::Undef);
                }
                Sv::bool(data.is_empty() || is_text(&data) == (test == b'T'))
            }
            #[cfg(unix)]
            _ => {
                use std::os::unix::fs::{FileTypeExt, MetadataExt};
                let t = m.file_type();
                Sv::bool(match test {
                    b'p' => t.is_fifo(),
                    b'S' => t.is_socket(),
                    b'b' => t.is_block_device(),
                    b'c' => t.is_char_device(),
                    b'u' => m.mode() & 0o4000 != 0,
                    b'g' => m.mode() & 0o2000 != 0,
                    b'k' => m.mode() & 0o1000 != 0,
                    // -o and -O: the file belongs to the user
                    _ => system::is_owner(&m),
                })
            }
            #[cfg(not(unix))]
            _ => Sv::bool(matches!(test, b'o' | b'O') && system::is_owner(&m)),
        })
    }

    /// Get information about a file, which is a name or a handle, for the tests. `op` is the name of the
    /// operator in warnings about the name, and `call` in those about the handle. The handle `_` stands for the
    /// last file.
    fn find_file(&mut self, v: &Sv, op: &str, call: &str) -> R<()> {
        let handle = if matches!(v, Sv::Glob(_) | Sv::Ref(_)) { objects::handle_of(v) } else { None };
        if handle.as_ref().is_some_and(|g| handle_name(g) == "_") {
            return Ok(());
        }
        let name = objects::text(v);
        let metadata = match handle {
            Some(g) => self.metadata_of_handle(&g, op, call)?,
            None => self.metadata(&name, op)?,
        };
        LAST_FILE.set(TestedFile { name, metadata, of_link: is_link_test(op) });
        Ok(())
    }

    fn stat(&mut self, f: Func, args: &[Expr], out: &mut Vec<Sv>) -> R<()> {
        let v = self.scalar(args.first().unwrap_or(&Expr::Topic))?;
        let is_last = matches!(&v, Sv::Glob(g) if handle_name(g) == "_");
        if f == Func::Lstat && is_last && !LAST_FILE.with_borrow(|l| l.of_link) {
            return Err(self.die("The stat preceding lstat() wasn't an lstat"));
        }
        self.find_file(&v, f.desc(), &format!("{}()", f.desc()))?;
        let Some(m) = LAST_FILE.with_borrow(|l| l.metadata.clone()) else { return Ok(()) };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let list = [
                m.dev() as i64,
                m.ino() as i64,
                m.mode().into(),
                m.nlink() as i64,
                m.uid().into(),
                m.gid().into(),
                m.rdev() as i64,
                m.size() as i64,
                m.atime(),
                m.mtime(),
                m.ctime(),
                m.blksize() as i64,
                m.blocks() as i64,
            ];
            out.extend(list.map(Sv::Int));
        }
        #[cfg(not(unix))]
        {
            let (atime, mtime, ctime) = crate::engine::files::file_times(&m);
            let mode = if m.is_dir() { 0o40777 } else { 0o100666 };
            let list = [0, 0, mode, 1, 0, 0, 0, m.len() as i64, atime as i64, mtime as i64, ctime as i64];
            out.extend(list.map(Sv::Int));
            out.extend([Sv::str(""), Sv::str("")]);
        }
        Ok(())
    }

    // ---- modules -------------------------------------------------------------------------------------

    /// `require $x`: load a module or another file, unless this has been done before.
    pub(in crate::perl) fn require(&mut self, v: &Sv) -> R<Sv> {
        if !matches!(v, Sv::Str(_)) {
            // a version of Perl
            let want = v.to_num();
            if want > 5.034001 {
                let (major, minor) = (want.trunc(), ((want.fract() * 1e3).round()));
                return Err(self.die(format!(
                    "Perl v{major}.{minor}.0 required--this is only v5.34.1, stopped"
                )));
            }
            return Ok(Sv::Int(1));
        }
        let name = v.to_pstr();
        let inc = symtab::glob(b"main::INC").hash();
        if self.hash_exists(&inc, &name) {
            return Ok(Sv::Int(1));
        }
        if modules::is_known(&name.to_text()) {
            self.hash_set(&inc, name.clone(), Sv::Str(name));
            return Ok(Sv::Int(1));
        }
        if !self.is_valid_name(&name, "require")? {
            let nul = name.iter().position(|b| *b == 0).unwrap_or(name.len());
            let (start, end) = (&name[..nul], name[nul..].strip_prefix(b"\0").unwrap_or_default());
            return Err(self.die(pcat!["Can't locate ", start, "\\0", end, ":   ", io::errno().to_pstr()]));
        }
        let Some((file, src)) = find_file(&name) else {
            return Err(Box::new(super::Ctl::Die(modules::not_found(&name.to_text(), self.at_line()).into())));
        };
        self.hash_set(&inc, name.clone(), Sv::Str(file.clone()));
        let r = self.run_source(src, &file.to_text(), true, Want::Scalar);
        match r {
            Ok(out) => {
                let v = out.into_scalar();
                if !v.truthy() {
                    self.hash_delete(&inc, &name);
                    return Err(self.die(format!("{name} did not return a true value")));
                }
                Ok(v)
            }
            Err(c) => {
                self.hash_set(&inc, name, Sv::Undef);
                Err(match *c {
                    super::Ctl::Die(v) if !v.is_ref() => {
                        self.die([&objects::text(&v)[..], b"Compilation failed in require"].concat())
                    }
                    c => Box::new(c),
                })
            }
        }
    }

    /// `do $file`: run another file. Errors are returned in `$@` or `$!`.
    fn do_file(&mut self, args: &[Expr], want: Want) -> R<Out> {
        let name = self.string_arg(&args[0], "do \"file\"", true)?;
        let none = || if want == Want::List { Out::List(Vec::new()) } else { Out::Scalar(Sv::Undef) };
        if modules::is_known(&name.to_text()) {
            return Ok(Out::Scalar(Sv::Int(1)));
        }
        let file = if self.is_valid_name(&name, "do")? { find_file(&name) } else { None };
        let Some((file, src)) = file else {
            io::set_errno(NO_SUCH_FILE);
            return Ok(Out::Scalar(Sv::Undef));
        };
        let err = symtab::eval_error();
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

/// Find a file in the directories of `@INC`, and read it.
fn find_file(name: &PStr) -> Option<(PStr, PStr)> {
    let read = |file: PStr| {
        let p = path(&file);
        if p.is_dir() {
            return None;
        }
        // (Perl ignores the carriage returns of Windows on every system)
        std::fs::read(p).ok().map(|src| (file, PStr::from(without_crlf(src))))
    };
    let absolute = name.starts_with(b"/") || name.starts_with(b"./") || name.starts_with(b"../");
    if absolute || cfg!(windows) && name.get(1) == Some(&b':') {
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

fn set_mode(name: &PStr, mode: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    let p = std::os::unix::fs::PermissionsExt::from_mode(mode);
    #[cfg(not(unix))]
    let p = {
        let mut p = std::fs::metadata(path(name))?.permissions();
        p.set_readonly(mode & 0o200 == 0);
        p
    };
    std::fs::set_permissions(path(name), p)
}

/// Set the times of last access and modification. `None` stands for the current time.
fn set_times(name: &PStr, atime: Option<f64>, mtime: Option<f64>) -> std::io::Result<()> {
    let time = |t: Option<f64>| match t {
        Some(t) if t >= 0.0 => std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(t.min(1e15)),
        Some(t) => std::time::UNIX_EPOCH - std::time::Duration::from_secs_f64((-t).min(1e15)),
        None => std::time::SystemTime::now(),
    };
    let times = std::fs::FileTimes::new().set_accessed(time(atime)).set_modified(time(mtime));
    std::fs::File::open(path(name))?.set_times(times)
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
