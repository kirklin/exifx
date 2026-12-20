// SPDX-License-Identifier: GPL-3.0-or-later
//! Files, directories and processes for Perl code.
//!
//! Configuration files read lists of names and write logs, so the usual functions work here.
//! Files are byte streams: layers such as `:utf8` are ignored, except those for the ends of lines.

use super::symtab::{self, Glob};
use super::{PStr, ScalarRef, Sv};
use crate::engine::files::{errno as errno_of, errno_text, path, path_bytes, shell_command, strerror};
use crate::engine::out::{from_text, with_crlf, without_crlf, write_to_stderr, OutFile};
use std::cell::{Cell, RefCell};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::rc::{Rc, Weak};

/// What a file handle is connected to.
enum Stream {
    Closed,
    Reader(BufReader<File>),
    Writer(File),
    Stdin,
    Stdout,
    Stderr,
    /// `open($fh, '<', \$text)`
    MemRead { data: PStr, pos: usize },
    /// `open($fh, '>', \$text)`
    MemWrite(ScalarRef),
    PipeFrom(Child, BufReader<ChildStdout>),
    PipeTo(Child, Option<ChildStdin>),
    /// A file that ExifTool is writing.
    Out(OutFile),
    Dir { names: Vec<PStr>, pos: usize },
}

/// An open file, pipe or directory.
pub struct FileHandle {
    stream: RefCell<Stream>,
    /// Number of the last line that was read.
    line: Cell<i64>,
    eof: Cell<bool>,
    /// The lines of the file end with "\r\n", which Perl hides (the layer `:crlf`). The default depends on the system.
    crlf: Cell<Option<bool>>,
}

thread_local! {
    /// `$!`
    static ERRNO: RefCell<(i32, String)> = const { RefCell::new((0, String::new())) };
    /// The last file handle that was read, and its name for messages.
    static LAST_READ: RefCell<Option<(PStr, Weak<FileHandle>)>> = const { RefCell::new(None) };
    /// Is there a file handle in a variable?
    static SCOPED: Cell<bool> = const { Cell::new(false) };
    /// What the program does before it ends (`END`).
    static AT_EXIT: Cell<Option<fn()>> = const { Cell::new(None) };
}

/// Remember an error in `$!`.
pub fn set_error(e: &io::Error) {
    ERRNO.set((errno_of(e), errno_text(e)));
}

/// `$! = $n`
pub fn set_errno(n: i32) {
    let text = if n == 0 { String::new() } else { strerror(n) };
    ERRNO.set((n, text));
}

/// Value of `$!`: the text of the last error. (Its number is available from [`errno_number`].)
pub fn errno() -> Sv {
    ERRNO.with_borrow(|e| Sv::str(&e.1))
}

/// `$! + 0`
pub fn errno_number() -> i64 {
    ERRNO.with_borrow(|e| e.0.into())
}

/// Has a file handle been stored in a variable, so that the file is closed when the variable is gone?
pub fn has_scoped_handles() -> bool {
    SCOPED.get()
}

/// Remember that a file handle is stored in a variable.
pub fn add_scoped_handle() {
    SCOPED.set(true);
}

/// The file handle that was read last, if it still exists.
pub fn last_read() -> Option<Rc<FileHandle>> {
    LAST_READ.with_borrow(|l| l.as_ref().and_then(|l| l.1.upgrade()))
}

/// Remember that a file handle was read.
pub fn set_last_read(g: &Glob, h: &Rc<FileHandle>) {
    let name = g.name.strip_prefix(b"main::").unwrap_or(&g.name);
    let name: PStr = match name.windows(2).rposition(|w| w == b"::") {
        Some(i) => name[i + 2..].into(),
        None => name.into(),
    };
    LAST_READ.set(Some((name, Rc::downgrade(h))));
}

/// Position in the file that was read last: ", <FH> line 5". Perl adds it to messages.
pub fn last_line_read() -> Vec<u8> {
    LAST_READ.with_borrow(|l| match l.as_ref().and_then(|(name, h)| Some((name, h.upgrade()?.line()))) {
        Some((name, line)) if line > 0 => [b", <", &name[..], format!("> line {line}").as_bytes()].concat(),
        _ => Vec::new(),
    })
}

/// Turn a result into a Perl boolean, setting `$!` if there is an error.
fn succeeded<T>(r: io::Result<T>) -> Option<T> {
    r.inspect_err(set_error).ok()
}

/// The end of a process is awaited even if nobody closes its handle.
impl Drop for FileHandle {
    fn drop(&mut self) {
        // (this doesn't change `$?`)
        match std::mem::replace(self.stream.get_mut(), Stream::Closed) {
            Stream::PipeTo(mut child, input) => {
                drop(input);
                let _ = child.wait();
            }
            Stream::PipeFrom(mut child, output) => {
                drop(output);
                let _ = child.wait();
            }
            _ => {}
        }
    }
}

impl FileHandle {
    fn new(stream: Stream) -> Rc<FileHandle> {
        // (ExifTool's own files know this themselves)
        let is_plain = matches!(stream, Stream::MemRead { .. } | Stream::MemWrite(_) | Stream::Out(_));
        let crlf = Cell::new(is_plain.then_some(false));
        Rc::new(FileHandle { stream: RefCell::new(stream), line: Cell::new(0), eof: Cell::new(false), crlf })
    }

    /// A handle for a file that ExifTool is writing.
    pub fn from_out(out: &OutFile) -> Rc<FileHandle> {
        FileHandle::new(Stream::Out(out.clone()))
    }

    /// The destination of the handle if it is one of ExifTool's.
    pub fn out(&self) -> Option<OutFile> {
        match &*self.stream.borrow() {
            Stream::Stdout => Some(OutFile::stdout()),
            Stream::Stderr => Some(OutFile::stderr()),
            Stream::Out(out) => Some(out.clone()),
            _ => None,
        }
    }

    /// `opendir`
    pub fn open_dir(dir: &PStr) -> Option<Rc<FileHandle>> {
        let list = succeeded(std::fs::read_dir(path(dir)))?;
        let mut names: Vec<PStr> = vec![".".into(), "..".into()];
        names.extend(list.flatten().map(|e| path_bytes(e.file_name().as_ref())));
        Some(FileHandle::new(Stream::Dir { names, pos: 0 }))
    }

    /// `open($fh, $mode, @target)`
    pub fn open(mode: &str, target: &[Sv]) -> Option<Rc<FileHandle>> {
        let (mode, layers) = mode.split_once(':').unwrap_or((mode, ""));
        let h = FileHandle::open_stream(mode.trim(), target)?;
        h.set_layers(layers);
        Some(h)
    }

    /// `binmode($fh, $layers)`
    pub fn binmode(&self, layers: Option<&str>) {
        match layers {
            Some(layers) => self.set_layers(layers),
            None => self.set_crlf(false),
        }
    }

    fn set_layers(&self, layers: &str) {
        for name in layers.split([':', ' ']) {
            match name {
                "crlf" => self.set_crlf(true),
                "raw" | "unix" | "bytes" => self.set_crlf(false),
                _ => {}
            }
        }
    }

    fn is_crlf(&self) -> bool {
        self.crlf.get().unwrap_or_else(symtab::is_windows)
    }

    fn set_crlf(&self, crlf: bool) {
        self.crlf.set(Some(crlf));
        match &*self.stream.borrow() {
            Stream::Stdout => OutFile::stdout().set_crlf(crlf),
            Stream::Out(out) => out.set_crlf(crlf),
            _ => {}
        }
    }

    fn open_stream(mode: &str, target: &[Sv]) -> Option<Rc<FileHandle>> {
        let first = target.first().cloned().unwrap_or_default();
        if let Sv::Ref(r) = &first {
            return Some(FileHandle::new(match mode {
                "<" => Stream::MemRead { data: r.borrow().to_pstr(), pos: 0 },
                _ => {
                    if mode == ">" || r.borrow().is_undef() {
                        *r.borrow_mut() = Sv::str("");
                    }
                    Stream::MemWrite(r.clone())
                }
            }));
        }
        let name = first.to_pstr();
        let stream = match mode {
            "-|" => {
                let mut child = succeeded(command(target).stdout(Stdio::piped()).spawn())?;
                let out = child.stdout.take()?;
                Stream::PipeFrom(child, BufReader::new(out))
            }
            "|-" => {
                let mut child = succeeded(command(target).stdin(Stdio::piped()).spawn())?;
                let input = child.stdin.take();
                Stream::PipeTo(child, input)
            }
            "<" if name == "-" => Stream::Stdin,
            ">" | ">>" if name == "-" => Stream::Stdout,
            ">&" | ">>&" | ">&=" => match &name[..] {
                b"STDERR" | b"2" => Stream::Stderr,
                _ => Stream::Stdout,
            },
            "<&" | "<&=" => Stream::Stdin,
            "<" => Stream::Reader(BufReader::new(succeeded(File::open(path(&name)))?)),
            _ => {
                let mut o = OpenOptions::new();
                match mode {
                    ">" => o.write(true).create(true).truncate(true),
                    ">>" => o.append(true).create(true),
                    "+<" => o.read(true).write(true),
                    "+>" => o.read(true).write(true).create(true).truncate(true),
                    "+>>" => o.read(true).append(true).create(true),
                    _ => return None,
                };
                let f = succeeded(o.open(path(&name)))?;
                if mode.starts_with('+') { Stream::Reader(BufReader::new(f)) } else { Stream::Writer(f) }
            }
        };
        Some(FileHandle::new(stream))
    }

    /// The same file for another reader, at the current position. `None` if this isn't a file that
    /// is read.
    pub fn reopen(&self) -> Option<File> {
        match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => {
                // (the system doesn't know the position in the buffer)
                r.stream_position().ok()?;
                r.get_ref().try_clone().ok()
            }
            _ => None,
        }
    }

    pub fn is_open(&self) -> bool {
        !matches!(&*self.stream.borrow(), Stream::Closed)
    }

    /// Number of the last line that was read (`$.`).
    pub fn line(&self) -> i64 {
        self.line.get()
    }

    /// `$. = $n`
    pub fn set_line(&self, line: i64) {
        self.line.set(line);
    }

    /// `close`
    pub fn close(&self) -> bool {
        self.line.set(0);
        match std::mem::replace(&mut *self.stream.borrow_mut(), Stream::Closed) {
            Stream::Closed => false,
            Stream::PipeFrom(mut child, r) => {
                drop(r);
                finish(&mut child)
            }
            Stream::PipeTo(mut child, input) => {
                drop(input);
                finish(&mut child)
            }
            _ => true,
        }
    }

    /// `print`
    pub fn write(&self, data: &[u8]) -> bool {
        let is_own = matches!(&*self.stream.borrow(), Stream::Stdout | Stream::Out(_));
        let data = &if self.is_crlf() && !is_own { with_crlf(data) } else { data.into() };
        let r = match &mut *self.stream.borrow_mut() {
            Stream::Writer(f) => f.write_all(data),
            Stream::Reader(r) => {
                // (the file is open for both: the position is behind what has been buffered)
                let at = r.stream_position();
                at.and_then(|p| r.seek(SeekFrom::Start(p))).and_then(|_| r.get_mut().write_all(data))
            }
            Stream::Stdout => return OutFile::stdout().write(data),
            Stream::Out(out) => return out.write(data),
            Stream::Stderr => write_to_stderr(data),
            Stream::MemWrite(r) => {
                let old = std::mem::take(&mut *r.borrow_mut()).to_pstr();
                let mut v = old.into_vec();
                v.extend_from_slice(data);
                *r.borrow_mut() = v.into();
                Ok(())
            }
            Stream::PipeTo(_, Some(w)) => w.write_all(data),
            _ => return false,
        };
        succeeded(r).is_some()
    }

    /// Read a line, which ends with the separator. All of the rest if there is none.
    fn read_until(&self, sep: Option<&[u8]>) -> Option<PStr> {
        fn from(r: &mut impl BufRead, sep: Option<&[u8]>) -> io::Result<Vec<u8>> {
            let mut out = Vec::new();
            match sep {
                None => {
                    r.read_to_end(&mut out)?;
                }
                // an empty separator stands for empty lines between paragraphs
                Some([]) => {
                    while r.read_until(b'\n', &mut out)? > 0 {
                        if out == b"\n" {
                            out.clear();
                        } else if out.ends_with(b"\n\n") {
                            break;
                        }
                    }
                }
                Some(sep) => {
                    let last = sep.last().copied().unwrap_or(b'\n');
                    while r.read_until(last, &mut out)? > 0 && !out.ends_with(sep) {}
                }
            }
            Ok(out)
        }
        let r = match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => from(r, sep),
            Stream::Stdin => from(&mut io::stdin().lock(), sep),
            Stream::PipeFrom(_, r) => from(r, sep),
            Stream::MemRead { data, pos } => {
                let mut rest = data.get(*pos..).unwrap_or(&[]);
                let r = from(&mut rest, sep);
                *pos = data.len() - rest.len();
                r
            }
            _ => return None,
        };
        let line = succeeded(r)?;
        if line.is_empty() {
            self.eof.set(true);
            return None;
        }
        self.line.set(self.line.get() + 1);
        Some(self.text(line))
    }

    /// Data that was read from the file.
    fn text(&self, data: Vec<u8>) -> PStr {
        if self.is_crlf() { without_crlf(data).into() } else { data.into() }
    }

    /// Read a number of bytes.
    pub fn read(&self, n: usize) -> Option<PStr> {
        let mut out = Vec::new();
        let n64 = n as u64;
        let r = match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => r.take(n64).read_to_end(&mut out),
            Stream::Stdin => io::stdin().lock().take(n64).read_to_end(&mut out),
            Stream::PipeFrom(_, r) => r.take(n64).read_to_end(&mut out),
            Stream::MemRead { data, pos } => {
                out.extend_from_slice(&data.slice(*pos..pos.saturating_add(n)));
                *pos += out.len();
                Ok(out.len())
            }
            _ => return None,
        };
        succeeded(r)?;
        Some(self.text(out))
    }

    /// `eof`
    pub fn at_end(&self) -> bool {
        match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => r.fill_buf().map_or(true, <[u8]>::is_empty),
            Stream::Stdin => io::stdin().lock().fill_buf().map_or(true, <[u8]>::is_empty),
            Stream::PipeFrom(_, r) => r.fill_buf().map_or(true, <[u8]>::is_empty),
            Stream::MemRead { data, pos } => *pos >= data.len(),
            _ => true,
        }
    }

    pub fn seek(&self, pos: i64, whence: i64) -> bool {
        let to = match whence {
            0 => SeekFrom::Start(pos.max(0) as u64),
            1 => SeekFrom::Current(pos),
            _ => SeekFrom::End(pos),
        };
        self.eof.set(false);
        match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => succeeded(r.seek(to)).is_some(),
            Stream::Writer(f) => succeeded(f.seek(to)).is_some(),
            Stream::MemRead { data, pos: at } => {
                let base = match whence {
                    0 => 0,
                    1 => *at as i64,
                    _ => data.len() as i64,
                };
                *at = base.saturating_add(pos).clamp(0, data.len() as i64) as usize;
                true
            }
            _ => false,
        }
    }

    pub fn tell(&self) -> i64 {
        match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => succeeded(r.stream_position()).map_or(-1, |p| p as i64),
            Stream::Writer(f) => succeeded(f.stream_position()).map_or(-1, |p| p as i64),
            Stream::MemRead { pos, .. } => *pos as i64,
            Stream::MemWrite(r) => r.borrow().to_pstr().len() as i64,
            Stream::Out(out) => out.tell(),
            Stream::Closed => -1,
            _ => 0,
        }
    }

    /// `readdir`
    pub fn next_entry(&self) -> Option<PStr> {
        match &mut *self.stream.borrow_mut() {
            Stream::Dir { names, pos } => {
                *pos += 1;
                names.get(*pos - 1).cloned()
            }
            _ => None,
        }
    }

    /// `telldir`
    pub fn entry_position(&self) -> Option<i64> {
        match &*self.stream.borrow() {
            Stream::Dir { pos, .. } => i64::try_from(*pos).ok(),
            _ => None,
        }
    }

    /// `seekdir`, or `rewinddir` for the first entry
    pub fn seek_entry(&self, to: i64) -> bool {
        match &mut *self.stream.borrow_mut() {
            Stream::Dir { pos, .. } => {
                *pos = usize::try_from(to).unwrap_or(0);
                true
            }
            _ => false,
        }
    }

    /// `truncate`
    pub fn set_len(&self, len: u64) -> io::Result<()> {
        match &*self.stream.borrow() {
            Stream::Reader(r) => r.get_ref().set_len(len),
            Stream::Writer(f) => f.set_len(len),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }

    /// `flock` with the constants `LOCK_SH` (1), `LOCK_EX` (2), `LOCK_NB` (4) and `LOCK_UN` (8)
    pub fn lock(&self, how: i64) -> bool {
        let stream = self.stream.borrow();
        let file = match &*stream {
            Stream::Reader(r) => r.get_ref(),
            Stream::Writer(f) => f,
            _ => return false,
        };
        let or_wait = |r: Result<(), std::fs::TryLockError>| r.map_err(io::Error::from);
        succeeded(match how {
            1 => file.lock_shared(),
            2 => file.lock(),
            5 => or_wait(file.try_lock_shared()),
            6 => or_wait(file.try_lock()),
            _ if how & 8 != 0 => file.unlock(),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        })
        .is_some()
    }

    /// `sysopen`
    pub fn open_with_flags(name: &[u8], flags: i32, mode: u32) -> Option<Rc<FileHandle>> {
        let constants = super::system::file_constants()[0];
        let has = |name: &str| constants.iter().any(|c| c.0 == name && c.1 != 0 && flags & c.1 == c.1);
        let both = has("O_RDWR");
        let write = both || has("O_WRONLY");
        let mut o = std::fs::OpenOptions::new();
        o.read(both || !write).write(write).append(has("O_APPEND"));
        o.truncate(write && has("O_TRUNC")).create(write && has("O_CREAT"));
        o.create_new(write && has("O_CREAT") && has("O_EXCL"));
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, mode);
        #[cfg(not(unix))]
        let _ = mode;
        let f = succeeded(o.open(path(name)))?;
        Some(FileHandle::new(if both || !write { Stream::Reader(BufReader::new(f)) } else { Stream::Writer(f) }))
    }

    /// Information about an open file, for `stat` and file tests.
    pub fn metadata(&self) -> Option<std::fs::Metadata> {
        match &*self.stream.borrow() {
            Stream::Reader(r) => r.get_ref().metadata().ok(),
            Stream::Writer(f) => f.metadata().ok(),
            _ => None,
        }
    }

    /// Is this a terminal (`-t`)?
    pub fn is_terminal(&self) -> bool {
        use std::io::IsTerminal;
        match &*self.stream.borrow() {
            Stream::Stdin => io::stdin().is_terminal(),
            Stream::Stdout => io::stdout().is_terminal(),
            Stream::Stderr => io::stderr().is_terminal(),
            _ => false,
        }
    }

    /// `fileno`
    pub fn number(&self) -> Option<i64> {
        match &*self.stream.borrow() {
            Stream::Closed | Stream::MemRead { .. } | Stream::MemWrite(_) | Stream::Dir { .. } => None,
            Stream::Stdin => Some(0),
            Stream::Stdout => Some(1),
            Stream::Stderr => Some(2),
            #[cfg(unix)]
            Stream::Reader(r) => Some(std::os::fd::AsRawFd::as_raw_fd(r.get_ref()).into()),
            #[cfg(unix)]
            Stream::Writer(f) => Some(std::os::fd::AsRawFd::as_raw_fd(f).into()),
            _ => Some(3),
        }
    }
}

/// The open file of a file handle. The standard ones exist from the start.
pub fn stream(g: &Glob) -> Option<Rc<FileHandle>> {
    if let Some(h) = g.io() {
        return Some(h);
    }
    let s = match &g.name[..] {
        b"main::STDIN" => Stream::Stdin,
        b"main::STDOUT" => Stream::Stdout,
        b"main::STDERR" => Stream::Stderr,
        _ => return None,
    };
    let h = FileHandle::new(s);
    g.set_io(Some(h.clone()));
    Some(h)
}

/// `<FH>`: read a line. The variables `$/` and `$.` have their usual meaning.
pub fn read_line(g: &Glob) -> Option<PStr> {
    let h = stream(g)?;
    let sep = symtab::glob(b"main::/").get().defined();
    let line = match sep {
        // a reference to a number: read this many bytes
        Some(Sv::Ref(r)) => h.read(r.borrow().to_int().max(1) as usize).filter(|s| !s.is_empty()),
        sep => h.read_until(sep.map(|s| s.to_pstr()).as_deref()),
    };
    set_last_read(g, &h);
    // (the variable keeps this value when the handle doesn't exist any more)
    symtab::glob(b"main::.").set(h.line());
    line
}

// ---- processes -----------------------------------------------------------------------------------

/// Do this before the program ends with [`exit`].
pub fn at_exit(f: fn()) {
    AT_EXIT.set(Some(f));
}

/// `exit($status)`: end the program from within Perl code.
pub fn exit(status: i32) -> ! {
    if let Some(f) = AT_EXIT.get() {
        f();
    }
    let status = super::eval::run_end_blocks(status);
    OutFile::stdout().flush();
    std::process::exit(status)
}

/// The end of the program after an error that nothing has caught.
pub fn exit_after_death(message: &[u8]) -> ! {
    crate::engine::out::write_stderr(message);
    let status = |n: i64| (n & 255 != 0).then_some((n & 255) as i32);
    let child = || status(super::num::to_iv(&symtab::glob(b"main::?").get()) >> 8);
    exit(status(errno_number()).or_else(child).unwrap_or(255))
}

/// A command given as one string for the shell, or as a list of arguments. What has been printed
/// so far appears before the output of the command.
fn command(args: &[Sv]) -> Command {
    OutFile::stdout().flush();
    match args {
        [one] => shell_command(&one.to_pstr()),
        [first, rest @ ..] => {
            let mut c = Command::new(path(&first.to_pstr()));
            c.args(rest.iter().map(|a| path(&a.to_pstr())));
            super::objects::pass_env(&mut c);
            c
        }
        [] => Command::new(""),
    }
}

/// The program that a command starts, for messages.
pub fn program(args: &[Sv]) -> PStr {
    let first = args.first().map(Sv::to_pstr).unwrap_or_default();
    match args.len() {
        1 => first.split(u8::is_ascii_whitespace).find(|w| !w.is_empty()).unwrap_or_default().into(),
        _ => first,
    }
}

/// Wait for a process and set `$?`.
fn finish(child: &mut Child) -> bool {
    match child.wait() {
        Ok(status) => {
            set_status(&status);
            status.success()
        }
        Err(e) => {
            set_error(&e);
            false
        }
    }
}

/// Status of a process as in `$?`.
fn status_code(status: &std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.into_raw().into()
    }
    #[cfg(not(unix))]
    {
        i64::from(status.code().unwrap_or(-1)) << 8
    }
}

fn set_status(status: &std::process::ExitStatus) {
    symtab::glob(b"main::?").set(status_code(status));
}

/// `system(@args)`: the status of the process, or -1 if it can't be started.
pub fn system(args: &[Sv]) -> i64 {
    match command(args).status() {
        Ok(s) => {
            set_status(&s);
            status_code(&s)
        }
        Err(e) => {
            set_error(&e);
            symtab::glob(b"main::?").set(-1);
            -1
        }
    }
}

/// `` `command` ``: the output of a command.
pub fn backtick(text: &PStr) -> Option<PStr> {
    match shell_command(text).stdin(Stdio::inherit()).stderr(Stdio::inherit()).output() {
        Ok(out) => {
            set_status(&out.status);
            Some(from_text(out.stdout).into())
        }
        Err(e) => {
            set_error(&e);
            symtab::glob(b"main::?").set(-1);
            None
        }
    }
}

// ---- file names ------------------------------------------------------------------------------------

/// `glob($patterns)`: names of existing files that match the patterns, which are separated by
/// white space. A pattern without wildcards is returned as it is.
pub fn glob_files(patterns: &[u8]) -> Vec<PStr> {
    let mut out = Vec::new();
    for word in split_patterns(patterns) {
        for p in expand_braces(&word) {
            let p = expand_home(&p);
            if p.iter().any(|c| b"*?[".contains(c)) {
                let mut found = match_path(&p);
                found.sort();
                out.extend(found);
            } else {
                out.push(p.into());
            }
        }
    }
    out
}

/// Words of a pattern list. White space in quotes doesn't separate.
fn split_patterns(s: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut word: Option<Vec<u8>> = None;
    let mut quote = 0;
    for &c in s {
        if quote != 0 && c == quote {
            quote = 0;
        } else if quote == 0 && matches!(c, b'"' | b'\'') {
            quote = c;
            word.get_or_insert_default();
        } else if quote == 0 && c.is_ascii_whitespace() {
            out.extend(word.take());
        } else {
            word.get_or_insert_default().push(c);
        }
    }
    out.extend(word);
    out
}

/// `{a,b}` gives both alternatives.
fn expand_braces(s: &[u8]) -> Vec<Vec<u8>> {
    let Some(start) = s.iter().position(|&c| c == b'{') else { return vec![s.to_vec()] };
    let mut depth = 0;
    let mut parts = Vec::new();
    let mut from = start + 1;
    for i in start..s.len() {
        match s[i] {
            b'{' => depth += 1,
            b',' if depth == 1 => {
                parts.push(&s[from..i]);
                from = i + 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(&s[from..i]);
                    let rest = expand_braces(&s[i + 1..]);
                    let mut out = Vec::new();
                    for p in parts.iter().flat_map(|p| expand_braces(p)) {
                        out.extend(rest.iter().map(|r| [&s[..start], &p, r].concat()));
                    }
                    return out;
                }
            }
            _ => {}
        }
    }
    vec![s.to_vec()]
}

fn expand_home(s: &[u8]) -> Vec<u8> {
    match (s.strip_prefix(b"~"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) if rest.is_empty() || rest[0] == b'/' => {
            [home.as_encoded_bytes(), rest].concat()
        }
        _ => s.to_vec(),
    }
}

/// Existing files that match a pattern with wildcards in any of its parts.
fn match_path(pattern: &[u8]) -> Vec<PStr> {
    let mut found: Vec<Vec<u8>> = vec![if pattern.starts_with(b"/") { b"/".to_vec() } else { Vec::new() }];
    for part in pattern.split(|&c| c == b'/').filter(|p| !p.is_empty()) {
        let mut next = Vec::new();
        for dir in &found {
            let join = |name: &[u8]| {
                let slash: &[u8] = if dir.is_empty() || dir.ends_with(b"/") { b"" } else { b"/" };
                [dir, slash, name].concat()
            };
            if !part.iter().any(|c| b"*?[".contains(c)) {
                let p = join(part);
                if path(&p).exists() {
                    next.push(p);
                }
                continue;
            }
            let list = std::fs::read_dir(if dir.is_empty() { ".".into() } else { path(dir) });
            for e in list.into_iter().flatten().flatten() {
                let name = path_bytes(e.file_name().as_ref());
                let hidden = name.starts_with(b".") && !part.starts_with(b".");
                if !hidden && matches_name(part, &name) {
                    next.push(join(&name));
                }
            }
        }
        found = next;
    }
    found.into_iter().map(PStr::from).collect()
}

/// Does a name match a pattern with the wildcards of the shell?
fn matches_name(p: &[u8], s: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    // where to go on if there is no match after the last "*"
    let mut back: Option<(usize, usize)> = None;
    while j < s.len() {
        let step = match p.get(i) {
            Some(b'*') => {
                back = Some((i + 1, j));
                i += 1;
                continue;
            }
            Some(b'?') => Some(1),
            Some(b'[') => class(&p[i..], s[j]),
            Some(b'\\') if i + 1 < p.len() => (p[i + 1] == s[j]).then_some(2),
            Some(c) => (*c == s[j]).then_some(1),
            None => None,
        };
        match (step, back) {
            (Some(n), _) => {
                i += n;
                j += 1;
            }
            (None, Some((pi, sj))) => {
                i = pi;
                j = sj + 1;
                back = Some((pi, sj + 1));
            }
            (None, None) => return false,
        }
    }
    p[i..].iter().all(|&c| c == b'*')
}

/// Does a character belong to the class at the start of a pattern? Returns the length of the
/// class if it does.
fn class(p: &[u8], c: u8) -> Option<usize> {
    let negate = matches!(p.get(1), Some(b'!' | b'^'));
    let start = 1 + usize::from(negate);
    let mut i = start;
    let mut found = false;
    while i < p.len() && (p[i] != b']' || i == start) {
        if p.get(i + 1) == Some(&b'-') && p.get(i + 2).is_some_and(|&e| e != b']') {
            found |= (p[i]..=p[i + 2]).contains(&c);
            i += 3;
        } else {
            found |= p[i] == c;
            i += 1;
        }
    }
    if i >= p.len() {
        return (c == b'[').then_some(1);
    }
    (found != negate).then_some(i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_patterns() {
        for (p, s, want) in [
            ("*.c", "a.c", true),
            ("*.c", "a.h", false),
            ("a?c", "abc", true),
            ("a*b*c", "aXbYbZc", true),
            ("[a-c]x", "bx", true),
            ("[!a-c]x", "bx", false),
            ("*", "", true),
            ("a", "ab", false),
        ] {
            assert_eq!(matches_name(p.as_bytes(), s.as_bytes()), want, "{p} {s}");
        }
        assert_eq!(glob_files(b"a{b,c{d,e}}f x"), ["abf", "acdf", "acef", "x"]);
        assert_eq!(glob_files(b"'a b' c"), ["a b", "c"]);
    }

    #[test]
    fn memory_files() {
        let text = Sv::new_ref(Sv::str("one\ntwo\nthree"));
        let g = symtab::glob(b"main::TESTFH");
        g.set_io(FileHandle::open("<", &[text]));
        assert_eq!(read_line(&g).unwrap(), "one\n");
        assert_eq!(last_read().map(|h| h.line()), Some(1));
        assert_eq!(read_line(&g).unwrap(), "two\n");
        let h = g.io().unwrap();
        assert!(!h.at_end());
        assert_eq!(read_line(&g).unwrap(), "three");
        assert!(read_line(&g).is_none() && h.at_end());
        assert!(h.seek(4, 0));
        assert_eq!(h.read(3).unwrap(), "two");
        assert!(h.close() && !h.close());
        let out = ScalarRef::default();
        let h = FileHandle::open(">", &[Sv::Ref(out.clone())]).unwrap();
        assert!(h.write(b"a") && h.write(b"b"));
        assert_eq!(out.borrow().to_text(), "ab");
    }
}
