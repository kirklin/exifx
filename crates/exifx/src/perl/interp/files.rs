// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for files, directories and processes.

use super::handles::short_name;
use super::{Interp, Out, Want, R};
use crate::engine::files::{
    error_from, line_break_warning, nul_warning, path, path_bytes, rename, EBADF, EINVAL, EISDIR, ENOENT,
};
use crate::engine::out::without_crlf;
use crate::perl::ast::*;
use crate::perl::descriptor::Descriptor;
use crate::perl::io::{self, FileHandle, ENOTTY};
use crate::perl::symtab::{self, Glob};
use crate::perl::stat::{self, Access, Stat};
use crate::perl::stream::LineEnd;
use crate::perl::system;
use crate::perl::num::{numify_warn, to_iv};
use crate::perl::{glob, modules, objects, programs, version, PStr, Sv};
use crate::pcat;
use std::cell::RefCell;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::rc::{Rc, Weak};

/// How much of a file `-T` and `-B` look at.
const TEXT_SIZE: usize = 512;

thread_local! {
    /// The file of the last test or `stat`, which has the name `_` in Perl.
    static LAST_FILE: RefCell<TestedFile> = RefCell::default();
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

/// The handle that is given in place of the name of a file.
pub(super) fn handle_for_name(v: &Sv) -> Option<Rc<Glob>> {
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
pub(super) fn starts_with_undef(list: &[Expr], n: usize) -> bool {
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
            Func::Open
            | Func::Sysopen
            | Func::Close
            | Func::Binmode
            | Func::Fileno
            | Func::Eof
            | Func::EofAll
            | Func::Tell
            | Func::Seek
            | Func::Sysseek
            | Func::Read
            | Func::Sysread
            | Func::Syswrite
            | Func::Getc
            | Func::Flock
            | Func::Readline
            | Func::Opendir
            | Func::Closedir
            | Func::Readdir
            | Func::Telldir
            | Func::Rewinddir
            | Func::Seekdir => self.handle_func(f, args)?,
            Func::Alarm => {
                for a in args {
                    self.scalar(a)?;
                }
                Sv::Int(1)
            }
            Func::Select => match args {
                // `select(undef, undef, undef, $seconds)`
                [_, _, _, t] => {
                    self.sleep(t)?;
                    Sv::Int(0)
                }
                _ => self.handle_func(f, args)?,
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
                    let h = g.io().filter(|h| h.is_open());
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
                let len = to_iv(&self.number_arg(&args[1], op)?);
                io::set_errno(0);
                let done = match handle_for_name(&v) {
                    Some(g) => match g.io() {
                        Some(h) => self.with_layers(&h, || h.set_len(len))?.map(|()| true),
                        None => Ok(false),
                    },
                    None => {
                        if v.is_undef() {
                            self.uninitialized(&args[0], op, true)?;
                        }
                        let file = File::options().write(true).open(path(&self.text(&v)?));
                        let set_len = |f: File| f.set_len(u64::try_from(len).map_err(|_| error_from(EINVAL))?);
                        file.and_then(set_len).map(|()| true)
                    }
                };
                if done.inspect_err(io::set_error).is_ok_and(|done| done) {
                    return Ok(Sv::Int(1));
                }
                if io::errno_number() == 0 {
                    io::set_errno(EBADF);
                }
                Sv::Undef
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
                let status = self.with_encodings(|| io::system(&v))?;
                if status == -1 {
                    self.warn_no_program(&v)?;
                }
                status.into()
            }
            Func::SystemFile => {
                let v = self.values(args)?;
                let status = self.with_encodings(|| io::system_file(&v[0], &v[1..]))?;
                if status == -1 {
                    self.warn_no_program(&v[..1])?;
                }
                status.into()
            }
            Func::ExecFile => {
                let v = self.values(args)?;
                self.with_encodings(|| io::exec_file(&v[0], &v[1..]))?;
                self.warn(no_program(&v[..1]))?;
                Sv::Int(0)
            }
            Func::Exec => {
                let v = self.values(args)?;
                if !matches!(&v[..], [one] if one.to_pstr().trim_ascii().is_empty()) {
                    self.with_encodings(|| io::exec(&v))?;
                    self.warn(no_program(&v))?;
                }
                Sv::Int(0)
            }
            Func::Backtick => {
                let c = self.string_arg(&args[0], op, true)?;
                self.backtick(c, false)?.pop().unwrap_or_default()
            }
            Func::Exit => {
                let n = match args.first() {
                    Some(e) => to_iv(&self.scalar(e)?),
                    None => 0,
                };
                self.with_encodings(|| io::exit(n as i32))?;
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
                out.extend(self.backtick(c, true)?);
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
                    let h = g.io().filter(|h| h.is_open());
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

    // ---- programs ------------------------------------------------------------------------------------

    /// `` `command` ``: the output of a command as one text, or in lines.
    fn backtick(&mut self, command: PStr, is_list: bool) -> R<Vec<Sv>> {
        let Some(text) = self.with_encodings(|| io::backtick(&command))? else {
            self.warn_no_program(&[command.into()])?;
            return Ok(if is_list { Vec::new() } else { vec![Sv::Undef] });
        };
        let layers = self.default_layers(true);
        if layers.is_empty() && !is_list {
            return Ok(vec![text.into()]);
        }
        let Some(h) = FileHandle::open("<", &[Sv::new_ref(text.into())]) else { return Ok(Vec::new()) };
        let lines = self.with_encodings(|| {
            // (Perl uses the layers twice)
            if !h.add_layers(&layers) || !h.add_layers(&layers) {
                return Ok(Vec::new());
            }
            if !is_list {
                return Ok(vec![h.read_line_to(&LineEnd::File, true).into()]);
            }
            std::iter::from_fn(|| h.read_line(false).map(|line| line.map(Sv::Str)).transpose()).collect()
        })?;
        lines.map_err(|message: PStr| self.die(message))
    }

    /// Warn about a program that can't be started. Perl does this in the new process, so nobody sees the message if
    /// warnings are being caught, or if they go to the output of the program.
    pub(super) fn warn_no_program(&mut self, args: &[Sv]) -> R<()> {
        let is_output = args.len() == 1 && args[0].to_pstr().trim_ascii_end().ends_with(b" 2>&1");
        let is_caught = is_output || crate::perl::is_catching() || self.has_warning_handler();
        if is_caught { Ok(()) } else { self.warn(no_program(args)) }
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
        let h = g.io().filter(|h| h.is_open());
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
                let name = if handle_for_name(v).is_some() { PStr::EMPTY } else { self.text(v)? };
                let stream = self.handle(v)?.and_then(|g| g.io()).and_then(|h| h.stream());
                // (a number works, too)
                let is_number = !name.is_empty() && name.iter().all(u8::is_ascii_digit);
                let number = || is_number.then(|| i32::try_from(to_iv(v)).ok()).flatten();
                let is_terminal = match stream {
                    Some(s) => (s.number() >= 0).then(|| s.is_terminal()),
                    None => number().and_then(|n| Descriptor::with_number(n).ok()).map(|d| d.is_terminal()),
                };
                if is_terminal != Some(true) {
                    io::set_errno(if is_terminal.is_some() { ENOTTY } else { EBADF });
                }
                return Ok(is_terminal.map_or(Sv::Undef, Sv::bool));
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
            let Some(h) = g.io().filter(|h| h.is_open() && !h.is_dir()) else {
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
}
