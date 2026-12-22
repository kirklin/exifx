// SPDX-License-Identifier: GPL-3.0-or-later
//! Files, directories and processes for Perl code.
//!
//! Configuration files read lists of names and write logs, so the usual functions work here.
//! Everything here works with the bytes of a file. `interp/layers.rs` converts them for the layers `:utf8` and
//! `:encoding(...)`.

use super::layers::Layers;
use super::symtab::{self, Glob};
use super::{PStr, ScalarRef, Sv};
use super::programs::{command, shell_command};
use super::stat::Stat;
use crate::engine::files::{
    as_file, errno as errno_of, errno_text, error_from, path, path_bytes, strerror, EBADF, EINVAL,
};
use crate::engine::out::{end_of_stdout, from_text, set_stderr_utf8, with_crlf, without_crlf, write_to_stderr, OutFile};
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
    Dir { names: Vec<PStr>, pos: usize, dir: Option<File> },
}

/// An open file, pipe or directory.
pub struct FileHandle {
    stream: RefCell<Stream>,
    /// Number of the last line that was read.
    line: Cell<i64>,
    eof: Cell<bool>,
    /// This hasn't been a file yet, so that warnings call it "unopened" and not "closed".
    is_new: Cell<bool>,
    /// The number of an error that makes `print` and `close` fail, or 0.
    error: Cell<i32>,
    /// The file can only be read (the mode `<`).
    is_input: Cell<bool>,
    /// Where reading has started. Perl fills its buffer from there.
    start: Cell<i64>,
    /// A line has been read since the file was opened.
    pub was_read: Cell<bool>,
    /// The lines of the file end with "\r\n", which Perl hides (the layer `:crlf`). The default depends on the system.
    crlf: Cell<Option<bool>>,
    pub layers: Layers,
}

thread_local! {
    /// `$!`
    static ERRNO: RefCell<(i32, String)> = const { RefCell::new((0, String::new())) };
    /// The last file handle that was read, and its name for messages.
    static LAST_READ: RefCell<LastRead> = const { RefCell::new(None) };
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

/// The file handle that was read last, if it still exists.
pub fn last_read() -> Option<Rc<FileHandle>> {
    LAST_READ.with_borrow(|l| l.as_ref().and_then(|l| l.1.upgrade()))
}

/// The symbol with the file handle that was read last.
pub fn last_read_handle() -> Option<Rc<Glob>> {
    LAST_READ.with_borrow(|l| l.as_ref().and_then(|l| symtab::find(&l.0)))
}

/// The file handle that was read last, with its name for messages.
pub type LastRead = Option<(PStr, Weak<FileHandle>)>;

/// What `local $.` saves.
pub fn last_read_state() -> LastRead {
    LAST_READ.with_borrow(Clone::clone)
}

/// The end of the block with `local $.`
pub fn set_last(last: LastRead) {
    LAST_READ.set(last);
}

/// Remember that the handle that was read last has no file.
pub fn forget_last_read() {
    LAST_READ.set(None);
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
        Some((name, line)) if line > 0 => {
            let is_line = matches!(symtab::glob(b"main::/").get(), Sv::Str(s) if s == "\n");
            let name = if name == "ARGV" { b"" } else { &name[..] };
            let kind = if is_line { "line" } else { "chunk" };
            [b", <", name, format!("> {kind} {line}").as_bytes()].concat()
        }
        _ => Vec::new(),
    })
}

/// Give a handle the file that was opened for it. If the file before wasn't closed, the number of the line goes on
/// (`$.`). Returns false if the new file couldn't be opened.
pub fn set_file(g: &Glob, new: Option<Rc<FileHandle>>) -> bool {
    let ok = new.is_some();
    let new = new.unwrap_or_else(FileHandle::closed);
    if let Some(old) = g.io() {
        new.set_line(old.line());
        LAST_READ.with_borrow_mut(|l| {
            if let Some((_, h)) = l.as_mut().filter(|(_, h)| h.ptr_eq(&Rc::downgrade(&old))) {
                *h = Rc::downgrade(&new);
            }
        });
    }
    g.set_io(Some(new));
    ok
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
        Rc::new(FileHandle {
            stream: RefCell::new(stream),
            line: Cell::new(0),
            eof: Cell::new(false),
            is_new: Cell::new(false),
            error: Cell::new(0),
            is_input: Cell::new(false),
            start: Cell::new(0),
            was_read: Cell::new(false),
            crlf,
            layers: Layers::default(),
        })
    }

    /// A handle for a file that ExifTool is writing.
    pub fn from_out(out: &OutFile) -> Rc<FileHandle> {
        FileHandle::new(Stream::Out(out.clone()))
    }

    /// A handle without a file, because this couldn't be opened.
    pub fn closed() -> Rc<FileHandle> {
        FileHandle::new(Stream::Closed)
    }

    /// A handle for which no file has been opened yet.
    pub fn unopened() -> Rc<FileHandle> {
        let h = FileHandle::closed();
        h.is_new.set(true);
        h
    }

    /// The standard input as the file of another handle.
    pub fn stdin() -> Rc<FileHandle> {
        FileHandle::new(Stream::Stdin)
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
        // (directories can't be opened on Windows)
        let h = FileHandle::new(Stream::Dir { names, pos: 0, dir: File::open(path(dir)).ok() });
        h.is_new.set(true);
        Some(h)
    }

    /// `open($fh, $mode, @target)`, where the mode has no layers
    pub fn open(mode: &str, target: &[Sv]) -> Option<Rc<FileHandle>> {
        let h = FileHandle::open_stream(mode, target)?;
        h.is_input.set(mode == "<");
        Some(h)
    }

    pub fn is_crlf(&self) -> bool {
        self.crlf.get().unwrap_or_else(symtab::is_windows)
    }

    /// Tell the standard output that its layers have changed, because exifx writes to it as well.
    pub fn show_layers(&self) {
        let is_utf8 = self.layers.is_text();
        match &*self.stream.borrow() {
            Stream::Stdout => OutFile::stdout().set_utf8(is_utf8),
            Stream::Stderr => set_stderr_utf8(is_utf8),
            _ => {}
        }
    }

    /// Bytes from the file, as many as there are without waiting, or a whole line. Nothing at the end of the file.
    pub fn read_some(&self, line: bool) -> Vec<u8> {
        fn from(r: &mut impl BufRead, line: bool) -> io::Result<Vec<u8>> {
            let mut out = Vec::new();
            if line {
                r.read_until(b'\n', &mut out)?;
            } else {
                out.extend_from_slice(r.fill_buf()?);
                r.consume(out.len());
            }
            Ok(out)
        }
        let mut data = succeeded(match &mut *self.stream.borrow_mut() {
            Stream::Reader(r) => from(r, line),
            Stream::Stdin => from(&mut io::stdin().lock(), line),
            Stream::PipeFrom(_, r) => from(r, line),
            Stream::MemRead { data, pos } => {
                let rest = data.get(*pos..).unwrap_or(&[]).to_vec();
                *pos += rest.len();
                Ok(rest)
            }
            _ => Ok(Vec::new()),
        })
        .unwrap_or_default();
        // (the end of a line stays together)
        if self.is_crlf() && data.ends_with(b"\r") {
            data.extend(self.read(1).unwrap_or_default().iter());
        }
        self.text(data).into_vec()
    }

    pub fn set_crlf(&self, crlf: bool) {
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
                "<" => match r.borrow().to_pstr().downgraded() {
                    Some(data) => Stream::MemRead { data, pos: 0 },
                    None => {
                        set_errno(EINVAL);
                        return None;
                    }
                },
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
                let mut child = succeeded(command(target, true).stdout(Stdio::piped()).spawn())?;
                let out = child.stdout.take()?;
                Stream::PipeFrom(child, BufReader::new(out))
            }
            "|-" => {
                let mut child = succeeded(command(target, true).stdin(Stdio::piped()).spawn())?;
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

    /// Remember an error until the file is closed. 0 forgets it.
    pub fn set_error(&self, n: i32) {
        self.error.set(n);
    }

    pub fn has_failed(&self) -> bool {
        self.error.get() != 0
    }

    /// Has no file been opened for this handle yet?
    pub fn is_new(&self) -> bool {
        self.is_new.get()
    }

    /// Can the file only be read?
    pub fn is_input(&self) -> bool {
        self.is_input.get() || matches!(&*self.stream.borrow(), Stream::Stdin | Stream::PipeFrom(..))
    }

    /// Can the file only be written?
    pub fn is_output(&self) -> bool {
        let stream = self.stream.borrow();
        matches!(&*stream, Stream::Writer(_) | Stream::MemWrite(_) | Stream::Stdout | Stream::Stderr | Stream::Out(_))
    }

    /// Is this a directory from `opendir`?
    pub fn is_dir(&self) -> bool {
        matches!(&*self.stream.borrow(), Stream::Dir { .. })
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
        self.is_new.set(false);
        if !self.is_open() || self.is_dir() {
            set_errno(EBADF);
            return false;
        }
        let error = self.error.take();
        let done = self.close_stream();
        if error != 0 {
            set_errno(error);
        }
        done && error == 0
    }

    fn close_stream(&self) -> bool {
        match std::mem::replace(&mut *self.stream.borrow_mut(), Stream::Closed) {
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

    /// `closedir`
    pub fn close_dir(&self) {
        *self.stream.borrow_mut() = Stream::Closed;
    }

    /// Close the file before the handle gets another one. The number of the line stays the same.
    pub fn close_to_reopen(&self) {
        let line = self.line();
        self.close();
        self.set_line(line);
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
            Stream::Stdout => return OutFile::stdout().write_encoded(data),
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

    /// Read a line as `$/` says.
    fn next_line(&self) -> Option<PStr> {
        let line = match symtab::glob(b"main::/").get().defined() {
            // a reference to a number: read this many bytes
            Some(Sv::Ref(r)) => {
                let part = self.read(r.borrow().to_int().max(1) as usize).filter(|s| !s.is_empty());
                self.set_line(self.line() + i64::from(part.is_some()));
                part
            }
            sep => {
                let bytes = |s: PStr| s.downgraded().unwrap_or(s);
                self.read_until(sep.map(|s| bytes(s.to_pstr())).as_deref())
            }
        };
        if line.is_some() {
            self.was_read.set(true);
        }
        line
    }

    /// What `<$fh>` gives once at the end of a file without lines if `$/` is undefined: an empty text.
    pub fn empty_text(&self) -> Option<PStr> {
        if symtab::glob(b"main::/").get().is_defined() || self.was_read.replace(true) {
            return None;
        }
        self.set_line(self.line() + 1);
        Some(PStr::EMPTY.with_utf8(self.layers.is_text()))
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

    /// `ungetc`: this byte is the next one that is read. (Only the last byte can be given back.)
    pub fn unread(&self, c: u8) -> bool {
        self.seek(-1, 1) && (self.read(1).is_some_and(|d| d[..] == [c]) && self.seek(-1, 1))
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
            Stream::Reader(r) => succeeded(r.seek(to)).inspect(|&p| self.start.set(p as i64)).is_some(),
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
            Stream::Dir { names, pos, .. } => {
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
        let is_input = !both && !write;
        let h = FileHandle::new(if both || is_input { Stream::Reader(BufReader::new(f)) } else { Stream::Writer(f) });
        h.is_input.set(is_input);
        Some(h)
    }

    /// A new file without a name (`open $fh, '+>', undef`). It disappears when it is closed.
    pub fn temporary() -> Option<Rc<FileHandle>> {
        let mut o = std::fs::OpenOptions::new();
        o.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        // (FILE_FLAG_DELETE_ON_CLOSE)
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x0400_0000);
        let create = |n: u32| {
            let name = std::env::temp_dir().join(format!("PerlIO_{:x}_{n}", std::process::id()));
            let file = o.open(&name)?;
            #[cfg(unix)]
            std::fs::remove_file(name)?;
            Ok(file)
        };
        let is_free = |r: &io::Result<File>| !matches!(r, Err(e) if e.kind() == io::ErrorKind::AlreadyExists);
        let file = (0..1000).map(create).find(is_free).unwrap_or_else(|| Err(error_from(EBADF)));
        Some(FileHandle::new(Stream::Reader(BufReader::new(succeeded(file)?))))
    }

    /// A handle for an open file.
    pub fn from_file(f: File, is_input: bool) -> Rc<FileHandle> {
        let h = FileHandle::new(if is_input { Stream::Reader(BufReader::new(f)) } else { Stream::Writer(f) });
        h.is_input.set(is_input);
        h
    }

    /// Do something with the file of the system behind this handle. A file in memory has none.
    pub fn with_file<T>(&self, f: impl FnOnce(&File) -> io::Result<T>) -> io::Result<T> {
        match &*self.stream.borrow() {
            Stream::Reader(r) => f(r.get_ref()),
            Stream::Writer(w) => f(w),
            Stream::Dir { dir: Some(dir), .. } => f(dir),
            Stream::Stdin => f(&as_file(&io::stdin())?),
            Stream::Stdout => f(&as_file(&io::stdout())?),
            Stream::Stderr => f(&as_file(&io::stderr())?),
            Stream::PipeFrom(_, r) => f(&as_file(r.get_ref())?),
            Stream::PipeTo(_, Some(w)) => f(&as_file(w)?),
            _ => Err(error_from(EBADF)),
        }
    }

    /// `stat $fh`
    pub fn stat(&self) -> io::Result<Stat> {
        self.with_file(Stat::of_file)
    }

    /// The first bytes in the buffer from which Perl reads the file, for `-T`. There are none at the end of the
    /// file.
    pub fn start_of_buffer(&self, n: usize) -> PStr {
        const BUFFER_SIZE: i64 = 8192;
        if self.at_end() {
            return PStr::default();
        }
        let (pos, start) = (self.tell(), self.start.get());
        self.seek(pos - (pos - start).max(0) % BUFFER_SIZE, 0);
        let data = self.read(n).unwrap_or_default();
        self.seek(pos, 0);
        self.start.set(start);
        data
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
            Stream::MemRead { .. } | Stream::MemWrite(_) => Some(-1),
            Stream::Closed => None,
            #[cfg(unix)]
            Stream::Dir { dir, .. } => dir.as_ref().map(|d| std::os::fd::AsRawFd::as_raw_fd(d).into()),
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
    let line = h.next_line();
    set_last_read(g, &h);
    line
}

/// The lines of a text as `<FH>` reads them.
pub fn lines(text: PStr) -> Vec<PStr> {
    let h = FileHandle::new(Stream::MemRead { data: text, pos: 0 });
    std::iter::from_fn(|| h.next_line()).collect()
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
    std::process::exit(end_of_stdout(super::eval::run_end_blocks(status)))
}

/// The end of the program after an error that nothing has caught.
pub fn exit_after_death(message: &[u8]) -> ! {
    crate::engine::out::write_stderr(message);
    let status = |n: i64| (n & 255 != 0).then_some((n & 255) as i32);
    let child = || status(super::num::to_iv(&symtab::glob(b"main::?").get()) >> 8);
    exit(status(errno_number()).or_else(child).unwrap_or(255))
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
        i64::from(status.code().unwrap_or(-1) & 255) << 8
    }
}

fn set_status(status: &std::process::ExitStatus) {
    symtab::glob(b"main::?").set(status_code(status));
}

/// `system(@args)`: the status of the process, or -1 if it can't be started.
pub fn system(args: &[Sv]) -> i64 {
    run_command(command(args, false))
}

/// `system {$program} @args`: the first argument is the name that the program gets.
pub fn system_file(program: &Sv, args: &[Sv]) -> i64 {
    run_command(super::programs::command_of(program, args))
}

fn run_command(mut command: Command) -> i64 {
    match command.status() {
        Ok(s) => {
            let n = match s.code() {
                // (Windows has greater numbers. Those of crashes are negative)
                Some(n) if cfg!(windows) => i64::from(if n < 0 { 255 << 8 } else { n.wrapping_shl(8) }),
                _ => status_code(&s),
            };
            symtab::glob(b"main::?").set(n);
            n
        }
        Err(e) => {
            set_error(&e);
            symtab::glob(b"main::?").set(-1);
            -1
        }
    }
}

/// `exec(@args)`: another program takes the place of this one. This only returns if it can't be started.
pub fn exec(args: &[Sv]) {
    replace_process(command(args, false));
}

/// `exec {$program} @args`
pub fn exec_file(program: &Sv, args: &[Sv]) {
    replace_process(super::programs::command_of(program, args));
}

fn replace_process(mut command: Command) {
    #[cfg(unix)]
    set_error(&std::os::unix::process::CommandExt::exec(&mut command));
    #[cfg(not(unix))]
    match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(-1)),
        Err(e) => set_error(&e),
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

#[cfg(test)]
mod tests {
    use super::*;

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
