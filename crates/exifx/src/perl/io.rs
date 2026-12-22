// SPDX-License-Identifier: GPL-3.0-or-later
//! File handles of Perl code, and what belongs to them: the last handle that was read, `$!`, and programs that are
//! started.
//!
//! A handle ([`FileHandle`]) has streams ([`super::stream`]), which it can share with others. A stream reads and writes
//! a variable, or a file through a buffer ([`super::buffer`]). The file is a descriptor of the system
//! ([`super::descriptor`]), so that programs that are started get the same standard input and output as in Perl.
//! `open` with all its forms is in [`super::open`]. What is read and written is converted by layers ([`super::layers`]).

use super::descriptor::Descriptor;
use super::layers::{self, Spec};
use super::open::{Arguments, DefaultLayers};
use super::programs::{command, command_of, shell_command, status_code, Process};
use super::stat::Stat;
use super::stream::{self, Access, LineEnd, Stream};
use super::symtab::{self, Glob};
use super::{PStr, Sv};
use crate::engine::files::{errno as errno_of, errno_text, error_from, path, path_bytes, strerror, EBADF, EINVAL};
use crate::engine::out::{end_of_stdout, from_text, OutFile};
use crate::pcat;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{self, Seek, SeekFrom};
use std::process::{Command, Stdio};
use std::rc::{Rc, Weak};

/// A file handle (`*FH{IO}`), which may have an open file, pipe or directory.
pub struct FileHandle {
    stream: RefCell<Option<Rc<Stream>>>,
    /// The stream for writing, if this is possible. It is the same one, except for sockets, which can't share a
    /// buffer, and for terminals.
    output: RefCell<Option<Rc<Stream>>>,
    dir: RefCell<Option<Directory>>,
    kind: Cell<Kind>,
    /// Number of the last line that was read.
    line: Cell<i64>,
    /// Has anything been read since the file was opened?
    has_read: Cell<bool>,
    /// The buffer is written after each `print` (`$|`).
    autoflush: Cell<bool>,
}

/// What a handle is used for. This decides about messages, and about what happens at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// There hasn't been a file yet, so that warnings call the handle "unopened" and not "closed".
    New,
    Closed,
    Input,
    Output,
    Append,
    Both,
    /// There is a program at the other end.
    Pipe,
    /// The standard input or output of the program, which isn't closed together with this handle.
    Standard,
    Socket,
}

/// A file that has been opened for a handle.
pub struct Opened {
    pub stream: Rc<Stream>,
    pub kind: Kind,
    pub is_writing: bool,
    /// The file belongs to somebody else, who gave its number, and isn't closed.
    pub is_borrowed: bool,
    /// The number of the program at the other end of a pipe.
    pub process: Option<i64>,
}

impl Opened {
    pub fn new(stream: Rc<Stream>, kind: Kind, is_writing: bool) -> Opened {
        Opened { stream, kind, is_writing, is_borrowed: false, process: None }
    }
}

/// A directory that is being read.
struct Directory {
    names: Vec<PStr>,
    pos: usize,
    /// (directories can't be opened on Windows)
    file: Option<File>,
}

thread_local! {
    /// `$!`
    static ERRNO: RefCell<(i32, String)> = const { RefCell::new((0, String::new())) };
    /// The symbol of the last file handle that was read, if it still exists.
    static LAST_READ: RefCell<Weak<Glob>> = const { RefCell::new(Weak::new()) };
    /// What the program does before it ends (`END`).
    static AT_EXIT: Cell<Option<fn()>> = const { Cell::new(None) };
}

/// The error of a function that asks a file about its terminal. This is what `$!` is after a file has been opened.
pub const ENOTTY: i32 = 25;

/// Remember an error in `$!`.
pub fn set_error(e: &io::Error) {
    // (nobody can ask for it if this is the end of the thread)
    let _ = ERRNO.try_with(|last| last.replace((errno_of(e), errno_text(e))));
}

/// `$! = $n`
pub fn set_errno(n: i32) {
    let text = if n == 0 { String::new() } else { strerror(n) };
    let _ = ERRNO.try_with(|last| last.replace((n, text)));
}

/// Do something that doesn't change `$!`.
pub fn keep_errno<T>(f: impl FnOnce() -> T) -> T {
    let old = ERRNO.with_borrow(Clone::clone);
    let result = f();
    ERRNO.set(old);
    result
}

/// Value of `$!`: the text of the last error. (Its number is available from [`errno_number`].)
pub fn errno() -> Sv {
    ERRNO.with_borrow(|e| Sv::str(&e.1))
}

/// `$! + 0`
pub fn errno_number() -> i64 {
    ERRNO.with_borrow(|e| e.0.into())
}

/// The symbol of the file handle that was read last, if it still exists.
pub fn last_read_handle() -> Option<Rc<Glob>> {
    LAST_READ.with_borrow(Weak::upgrade)
}

/// The file handle that was read last. `$.` belongs to it.
pub fn last_read() -> Option<Rc<FileHandle>> {
    last_read_handle()?.io()
}

/// What `local $.` saves.
pub fn last_read_state() -> Weak<Glob> {
    LAST_READ.with_borrow(Clone::clone)
}

/// The end of the block with `local $.`
pub fn set_last_read_state(last: Weak<Glob>) {
    LAST_READ.set(last);
}

/// Remember that a file handle was read.
pub fn set_last_read(g: &Rc<Glob>) {
    LAST_READ.set(Rc::downgrade(g));
}

/// Position in the file that was read last: ", <FH> line 5". Perl adds it to messages.
pub fn last_line_read() -> PStr {
    let Some(g) = last_read_handle() else { return PStr::EMPTY };
    match g.io().map_or(0, |h| h.line()) {
        0 => PStr::EMPTY,
        line => {
            let is_line = matches!(symtab::glob(b"main::/").get(), Sv::Str(s) if s == "\n");
            let name = if g.name == "main::ARGV" { PStr::EMPTY } else { short_name(&g.name) };
            let kind = if is_line { "line" } else { "chunk" };
            // (names of lexical variables are in UTF-8, and so are messages with them)
            pcat![", <", name, format!("> {kind} {line}")]
        }
    }
}

/// The name of a file handle without its package.
pub fn short_name(name: &PStr) -> PStr {
    match name.windows(2).rposition(|w| w == b"::") {
        Some(i) => name.slice(i + 2..),
        None => name.clone(),
    }
}

/// Turn a result into a Perl boolean, setting `$!` if there is an error.
fn succeeded<T>(r: io::Result<T>) -> Option<T> {
    r.inspect_err(set_error).ok()
}

/// The file is closed with the last use of its handle, which also waits for the end of a program. Only the standard input
/// and outputs stay open.
impl Drop for FileHandle {
    fn drop(&mut self) {
        if self.stream.get_mut().as_ref().is_none_or(|s| s.standard_number().is_some()) {
            return;
        }
        if self.streams().any(|s| s.layers.borrow().is_incomplete()) {
            // (an encoding needs the interpreter for the rest)
            let rest = FileHandle::unopened();
            rest.connect_again(self.stream.take(), self.output.take());
            rest.kind.set(self.kind.get());
            super::destroy::add_file(rest);
            return;
        }
        self.close_file(false);
    }
}

impl FileHandle {
    /// A handle for which no file has been opened yet.
    pub fn unopened() -> Rc<FileHandle> {
        Rc::new(FileHandle {
            stream: RefCell::default(),
            output: RefCell::default(),
            dir: RefCell::default(),
            kind: Cell::new(Kind::New),
            line: Cell::new(0),
            has_read: Cell::new(false),
            autoflush: Cell::new(false),
        })
    }

    /// `STDIN` (0), `STDOUT` (1) or `STDERR` (2)
    pub fn standard(number: usize) -> Rc<FileHandle> {
        let h = FileHandle::unopened();
        let is_writing = number != 0;
        h.connect(stream::standard(number), None, if is_writing { Kind::Output } else { Kind::Input });
        if is_writing {
            h.output.replace(h.stream());
        }
        h
    }

    /// A handle for a file that ExifTool is writing.
    pub fn from_out(out: &OutFile) -> Rc<FileHandle> {
        let h = FileHandle::unopened();
        let stream = Stream::for_out(out.clone());
        h.connect(stream.clone(), Some(stream), Kind::Output);
        h
    }

    /// Use one end of a pipe, with these layers.
    pub fn use_pipe(&self, file: File, is_input: bool, layers: &[Spec]) {
        self.close_file(false);
        let access = Access { read: is_input, write: !is_input, append: false, is_new: !is_input };
        let stream = Stream::open(Descriptor::new(file), access);
        stream.add_layers(layers, true);
        // (Perl doesn't warn if somebody writes to the end that is read)
        self.connect(stream.clone(), Some(stream), if is_input { Kind::Input } else { Kind::Output });
    }

    /// Open a file for a new handle.
    pub fn open(mode: &str, names: &[Sv]) -> Option<Rc<FileHandle>> {
        let h = FileHandle::unopened();
        let find = symtab::find_name;
        let arguments = Arguments {
            mode: mode.into(),
            names: names.into(),
            is_temporary: matches!(names, [Sv::Undef]),
            handle: PStr::EMPTY,
            find: &find,
            layers: DefaultLayers::default(),
        };
        super::open::open(&h, &arguments).result?;
        Some(h)
    }

    /// A new file for writing and reading, which has no name.
    pub fn temporary() -> Option<Rc<FileHandle>> {
        FileHandle::open("+>", &[Sv::Undef])
    }

    fn connect(&self, stream: Rc<Stream>, output: Option<Rc<Stream>>, kind: Kind) {
        self.stream.replace(Some(stream));
        self.output.replace(output);
        self.kind.set(kind);
    }

    pub fn stream(&self) -> Option<Rc<Stream>> {
        self.stream.borrow().clone()
    }

    /// The stream to which this handle writes.
    pub fn output(&self) -> Option<Rc<Stream>> {
        self.output.borrow().clone()
    }

    pub fn kind(&self) -> Kind {
        self.kind.get()
    }

    /// The destination of the handle if it is one of ExifTool's files.
    pub fn out(&self) -> Option<OutFile> {
        self.stream()?.out()
    }

    // ---- open and close ------------------------------------------------------------------------------

    /// Use the file that `open` opens. The old one is closed before. The standard input and outputs of the program (which have the
    /// numbers from 0 to 2) stay as they are if this fails. Otherwise, they get the new file, so that it is used by programs that
    /// are started later, too, and by all other handles for them.
    ///
    /// Returns what `open` returns in Perl.
    pub fn reopen<E>(&self, open: impl FnOnce() -> Result<Option<Opened>, E>) -> Result<Option<i64>, E> {
        let (stream, output) = (self.stream.take(), self.output.take());
        let kind = self.kind.get();
        let old = match stream {
            Some(stream) if stream.is_standard() && kind != Kind::Standard => Some((stream, output)),
            Some(_) => {
                self.connect_again(stream, output);
                self.close_file(false);
                None
            }
            None => None,
        };
        // (after an error that ends the program, Perl doesn't know that there was a file)
        self.kind.set(Kind::New);
        let new = open()?;
        self.kind.set(Kind::Closed);
        let mut result = None;
        if let Some(new) = new {
            let process = new.process.unwrap_or(1);
            match self.use_opened(new, old.as_ref()) {
                Ok(()) => result = Some(process),
                Err(e) => set_error(&e),
            }
        }
        if let (None, Some((stream, output))) = (result, old) {
            self.connect(stream, output, kind);
        }
        self.has_read.set(self.has_read.get() && result.is_none());
        Ok(result)
    }

    fn connect_again(&self, stream: Option<Rc<Stream>>, output: Option<Rc<Stream>>) {
        self.stream.replace(stream);
        self.output.replace(output);
    }

    fn use_opened(&self, new: Opened, old: Option<&(Rc<Stream>, Option<Rc<Stream>>)>) -> io::Result<()> {
        let Opened { mut stream, mut kind, is_writing, is_borrowed, .. } = new;
        let mut is_device = false;
        if !matches!(kind, Kind::Pipe | Kind::Standard) && stream.number() >= 0 {
            let stat = stream.with_file(Stat::of_file).inspect_err(|_| _ = stream.close())?;
            if stat.is_socket() {
                kind = Kind::Socket;
            }
            is_device = stat.is_char_device();
        }
        if let Some((standard, output)) = old {
            if let Some(output) = output {
                output.flush();
                if !Rc::ptr_eq(output, standard) {
                    output.close();
                }
            }
            if stream.number() != standard.number() {
                standard.use_file_of(&stream).inspect_err(|_| _ = stream.close())?;
                if is_borrowed { stream.release() } else { _ = stream.close() }
            }
            standard.clear_error();
            stream = standard.clone();
        }
        let output = match kind {
            _ if !is_writing => None,
            Kind::Socket => Some(stream.for_writing()?),
            Kind::Output if is_device => Some(stream.for_writing()?),
            _ => Some(stream.clone()),
        };
        self.connect(stream, output, kind);
        Ok(())
    }

    /// `close`
    pub fn close(&self) -> bool {
        let is_closed = self.close_file(true);
        if self.has_file() {
            return false;
        }
        self.line.set(0);
        self.kind.set(Kind::Closed);
        is_closed
    }

    /// Close the file of a handle that doesn't exist any more.
    pub fn close_rest(&self) {
        self.close_file(false);
        // (a part of a character is lost)
        self.streams().for_each(|s| s.layers.borrow().forget());
    }

    /// Close the file. `$?` is only changed if this `is_explicit`.
    fn close_file(&self, is_explicit: bool) -> bool {
        if self.streams().any(|s| s.is_left_incomplete()) {
            return false;
        }
        let output = self.output.take();
        let Some(stream) = self.stream.take() else {
            if is_explicit {
                set_errno(EBADF);
            }
            return false;
        };
        match self.kind.get() {
            Kind::Standard => true,
            Kind::Pipe => {
                // (Perl doesn't wait for the program if another handle still uses the pipe)
                let child = stream.take_child().filter(|_| stream.is_only_user());
                let is_closed = stream.close();
                let status = child.map(Process::wait);
                if is_explicit {
                    let status = match status {
                        _ if !is_closed => -1,
                        None => 0,
                        Some(Ok(status)) => status,
                        Some(Err(e)) => {
                            set_error(&e);
                            -1
                        }
                    };
                    symtab::glob(b"main::?").set(status);
                    if status > 0 {
                        set_errno(0);
                    }
                    return status == 0;
                }
                is_closed
            }
            _ => {
                let main = output.as_ref().unwrap_or(&stream);
                let error = main.error();
                if error != 0 {
                    set_errno(error);
                }
                let is_closed = main.close() && error == 0;
                if !Rc::ptr_eq(main, &stream) {
                    keep_errno(|| stream.close());
                }
                is_closed
            }
        }
    }

    /// The end of the files in `@ARGV`: close the last one. The number of the line stays the same.
    pub fn close_last(&self) {
        self.close_file(false);
        self.kind.set(Kind::Closed);
    }

    // ---- the state -----------------------------------------------------------------------------------

    pub fn is_open(&self) -> bool {
        self.has_file() || self.is_dir()
    }

    /// Is there an open file or pipe, or the value of a variable, and not a directory?
    pub fn has_file(&self) -> bool {
        self.stream.borrow().is_some()
    }

    /// Is this the value of a variable that is used as a file?
    pub fn is_in_memory(&self) -> bool {
        self.stream().is_some_and(|s| s.is_in_memory())
    }

    /// Has the file been opened for writing?
    pub fn is_writable(&self) -> bool {
        self.output.borrow().is_some()
    }

    /// Is this a directory from `opendir`?
    pub fn is_dir(&self) -> bool {
        self.dir.borrow().is_some()
    }

    /// Number of the last line that was read (`$.`).
    pub fn line(&self) -> i64 {
        self.line.get()
    }

    /// `$. = $n`
    pub fn set_line(&self, line: i64) {
        self.line.set(line);
    }

    /// `$|` for this handle
    pub fn autoflush(&self) -> bool {
        self.autoflush.get()
    }

    /// Set `$|`. This writes the buffer if it wasn't set before.
    pub fn set_autoflush(&self, on: bool) {
        if on && !self.autoflush.get() {
            if let Some(output) = self.output() {
                output.flush();
            }
        }
        self.autoflush.set(on);
    }

    /// Forget an error, which makes `print` and `close` fail, and that the end of the file has been reached.
    pub fn clear_error(&self) {
        self.streams().for_each(|s| s.clear_error());
    }

    pub fn has_failed(&self) -> bool {
        self.stream().is_none_or(|s| s.error() != 0) || self.output().is_some_and(|s| s.error() != 0)
    }

    /// `fileno`, which is -1 for a file in memory
    pub fn number(&self) -> Option<i64> {
        #[cfg(unix)]
        if let Some(dir) = &*self.dir.borrow() {
            return dir.file.as_ref().map(|d| std::os::fd::AsRawFd::as_raw_fd(d).into());
        }
        Some(self.stream()?.number().into())
    }

    /// Is this a terminal (`-t`)?
    pub fn is_terminal(&self) -> bool {
        self.stream().is_some_and(|s| s.is_terminal())
    }

    /// Do something with the file of the system behind this handle. A file in memory has none.
    pub fn with_file<T>(&self, f: impl FnOnce(&File) -> io::Result<T>) -> io::Result<T> {
        if let Some(Directory { file: Some(dir), .. }) = &*self.dir.borrow() {
            return f(dir);
        }
        self.stream().ok_or_else(|| error_from(EBADF))?.with_file(f)
    }

    /// `stat $fh`
    pub fn stat(&self) -> io::Result<Stat> {
        self.with_file(Stat::of_file)
    }

    /// Both streams of the handle, or the only one.
    fn streams(&self) -> impl Iterator<Item = Rc<Stream>> {
        let (stream, output) = (self.stream(), self.output());
        let other = output.filter(|output| stream.as_ref().is_none_or(|s| !Rc::ptr_eq(s, output)));
        stream.into_iter().chain(other)
    }

    /// `binmode($fh, $layers)`: false if a layer isn't possible. An error is a warning.
    pub fn binmode(&self, layers: Option<&PStr>) -> Result<bool, PStr> {
        let specs = layers.map_or_else(|| Ok(vec![Spec::new("raw")]), |text| layers::parse(text))?;
        Ok(self.add_layers(&specs))
    }

    /// Add layers to those of the file. Returns false if this isn't possible.
    pub fn add_layers(&self, layers: &[Spec]) -> bool {
        self.streams().all(|s| s.add_layers(layers, false))
    }

    /// Should "\r\n" at the ends of lines look like "\n"? Otherwise, no other layers stay either.
    pub fn set_crlf(&self, crlf: bool) {
        self.add_layers(&[Spec::new(if crlf { "crlf" } else { "raw" })]);
    }

    /// Is one of the layers an encoding, which calls Perl code?
    pub fn has_encoding(&self) -> bool {
        self.streams().any(|s| s.converters().is_some())
    }

    /// Do the strings that are read consist of characters?
    pub fn is_text(&self) -> bool {
        self.stream().is_some_and(|s| s.is_text())
    }

    /// Do the strings that are written consist of characters?
    pub fn is_text_output(&self) -> bool {
        self.output().is_some_and(|s| s.is_text())
    }

    // ---- writing -------------------------------------------------------------------------------------

    /// `print` with the bytes of a string, which is in UTF-8 if the output is text.
    pub fn write(&self, data: &[u8]) -> bool {
        self.output().is_some_and(|output| output.write(data) && (!self.autoflush.get() || output.flush()))
    }

    /// Write what is in the buffer.
    pub fn flush(&self) -> bool {
        match self.output().or_else(|| self.stream()) {
            Some(stream) => stream.flush(),
            None => {
                set_errno(EBADF);
                false
            }
        }
    }

    /// `syswrite`: write to the file without the buffer. Returns the number of bytes.
    pub fn write_directly(&self, data: &[u8]) -> io::Result<usize> {
        self.stream().ok_or_else(|| error_from(EBADF))?.write_directly(data)
    }

    // ---- reading -------------------------------------------------------------------------------------

    /// Read a line as `$/` says. An error is one for `die`.
    pub fn read_line(&self, is_scalar: bool) -> Result<Option<PStr>, PStr> {
        Ok(self.read_line_to(&line_end(self.is_text())?, is_scalar))
    }

    /// Read a line. The whole file is a line of its own even if it is empty, but only in scalar context, and only once.
    pub fn read_line_to(&self, end: &LineEnd, is_scalar: bool) -> Option<PStr> {
        let stream = self.stream()?;
        let line = stream.read_line(end);
        if line.is_empty() && !(is_scalar && matches!(end, LineEnd::File) && !self.has_read.get()) {
            stream.clear_error();
            return None;
        }
        self.line.set(self.line.get() + 1);
        self.has_read.set(true);
        Some(PStr::from(line).with_utf8(stream.is_text()))
    }

    /// `read`: a number of characters, or less at the end of the file, and how many these are. This is missing after an error.
    pub fn read(&self, n: usize) -> Option<(PStr, usize)> {
        let stream = self.stream()?;
        let (data, count) = stream.read_characters(n);
        let has_failed = data.is_empty() && stream.error() != 0;
        (!has_failed).then(|| (PStr::from(data).with_utf8(stream.is_text()), count))
    }

    /// `getc`
    pub fn read_character(&self) -> Option<PStr> {
        let stream = self.stream()?;
        let data = stream.read_record(1);
        if data.is_empty() && stream.error() != 0 { None } else { Some(PStr::from(data).with_utf8(stream.is_text())) }
    }

    /// The same for bytes: each character of a text consists of one or more.
    pub fn read_bytes(&self, n: usize) -> Option<PStr> {
        let stream = self.stream()?;
        let data = stream.read(n);
        if data.is_empty() && stream.error() != 0 { None } else { Some(data.into()) }
    }

    /// `sysread`: read from the file without the buffer.
    pub fn read_directly(&self, n: usize) -> io::Result<PStr> {
        self.stream().ok_or_else(|| error_from(EBADF))?.read_directly(n).map(PStr::from)
    }

    /// `eof`
    pub fn at_end(&self) -> bool {
        self.stream().is_none_or(|s| s.at_end())
    }

    /// `ungetc`: put the bytes of a character back, which will be the next one
    pub fn unread(&self, bytes: &[u8]) -> bool {
        self.stream().is_some_and(|s| s.unread(bytes))
    }

    /// The first bytes in the buffer from which the file is read, for `-T`. There are none at the end of the file.
    pub fn start_of_buffer(&self, n: usize) -> PStr {
        self.stream().filter(|s| !s.at_end()).map_or(PStr::EMPTY, |s| s.start_of_buffer(n))
    }

    // ---- positions and attributes --------------------------------------------------------------------

    pub fn seek(&self, pos: i64, whence: i64) -> bool {
        self.stream().is_some_and(|s| s.seek(pos, whence))
    }

    pub fn tell(&self) -> i64 {
        self.stream().map_or(-1, |s| s.tell())
    }

    /// `sysseek`: the new position in the file. The buffer doesn't get to know it.
    pub fn seek_directly(&self, pos: i64, whence: i64) -> io::Result<i64> {
        let to = match whence {
            0 => u64::try_from(pos).ok().map(SeekFrom::Start),
            1 => Some(SeekFrom::Current(pos)),
            2 => Some(SeekFrom::End(pos)),
            _ => None,
        };
        let to = to.ok_or_else(|| error_from(EINVAL))?;
        let stream = self.stream().filter(|s| s.number() >= 0).ok_or_else(|| error_from(EINVAL))?;
        stream.with_file(|mut f| f.seek(to)).map(|n| n as i64)
    }

    /// `truncate`
    pub fn set_len(&self, len: i64) -> io::Result<()> {
        let stream = self.stream().filter(|s| s.number() >= 0).ok_or_else(|| error_from(EBADF))?;
        let len = u64::try_from(len).map_err(|_| error_from(EINVAL))?;
        stream.flush();
        stream.with_file(|f| f.set_len(len))
    }

    /// `flock` with the constants `LOCK_SH` (1), `LOCK_EX` (2), `LOCK_NB` (4) and `LOCK_UN` (8)
    pub fn lock(&self, how: i64) -> bool {
        let or_wait = |r: Result<(), std::fs::TryLockError>| r.map_err(io::Error::from);
        self.flush();
        let result = self.with_file(|file| match how {
            1 => file.lock_shared(),
            2 => file.lock(),
            5 => or_wait(file.try_lock_shared()),
            6 => or_wait(file.try_lock()),
            _ if how & 8 != 0 => file.unlock(),
            _ => Err(error_from(EINVAL)),
        });
        succeeded(result).is_some()
    }

    // ---- directories ---------------------------------------------------------------------------------

    /// `opendir`
    pub fn open_dir(&self, dir: &PStr) -> bool {
        self.dir.take();
        let Some(list) = succeeded(std::fs::read_dir(path(dir))) else { return false };
        let mut names: Vec<PStr> = vec![".".into(), "..".into()];
        names.extend(list.flatten().map(|e| path_bytes(e.file_name().as_ref())));
        self.dir.replace(Some(Directory { names, pos: 0, file: File::open(path(dir)).ok() }));
        true
    }

    /// `closedir`
    pub fn close_dir(&self) {
        self.dir.take();
    }

    /// `readdir`
    pub fn next_entry(&self) -> Option<PStr> {
        let mut dir = self.dir.borrow_mut();
        let dir = dir.as_mut()?;
        dir.pos += 1;
        dir.names.get(dir.pos - 1).cloned()
    }

    /// `telldir`
    pub fn entry_position(&self) -> Option<i64> {
        self.dir.borrow().as_ref().and_then(|dir| i64::try_from(dir.pos).ok())
    }

    /// `seekdir`, or `rewinddir` for the first entry
    pub fn seek_entry(&self, to: i64) -> bool {
        let mut dir = self.dir.borrow_mut();
        if let Some(dir) = dir.as_mut() {
            dir.pos = usize::try_from(to).unwrap_or(0);
        }
        dir.is_some()
    }
}

/// Where a line of a text or of bytes ends (`$/`). An error is one for `die`.
fn line_end(is_text: bool) -> Result<LineEnd, PStr> {
    Ok(match symtab::glob(b"main::/").get() {
        Sv::Undef => LineEnd::File,
        Sv::Ref(r) => LineEnd::Record(r.borrow().to_int().max(1) as usize),
        v => {
            let end = v.to_pstr();
            let end = if is_text { Some(end.upgraded()) } else { end.downgraded() };
            let end = end.ok_or("Wide character in $/")?;
            if end.is_empty() { LineEnd::Paragraph } else { LineEnd::Text(end) }
        }
    })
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

fn set_status(status: &std::process::ExitStatus) {
    symtab::glob(b"main::?").set(status_code(status));
}

/// `system(@args)`: the status of the process, or -1 if it can't be started.
pub fn system(args: &[Sv]) -> i64 {
    run_command(command(args, false))
}

/// `system {$program} @args`: the first argument is the name that the program gets.
pub fn system_file(program: &Sv, args: &[Sv]) -> i64 {
    run_command(command_of(program, args))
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
    replace_process(command_of(program, args));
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
            // (the end of the output has been read)
            set_errno(0);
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
    use crate::perl::ScalarRef;

    #[test]
    fn memory_files() {
        let text = Sv::new_ref(Sv::str("one\ntwo\nthree"));
        let h = FileHandle::open("<", &[text]).unwrap();
        let line = || h.read_line(true).unwrap().unwrap();
        assert_eq!(line(), "one\n");
        assert_eq!(h.line(), 1);
        assert_eq!(line(), "two\n");
        assert!(!h.at_end());
        assert_eq!(line(), "three");
        assert!(h.read_line(true).unwrap().is_none() && h.at_end());
        assert!(h.seek(4, 0));
        assert_eq!(h.read(3).unwrap(), ("two".into(), 3));
        assert!(h.close() && !h.close());
        let out = ScalarRef::default();
        let h = FileHandle::open(">", &[Sv::Ref(out.clone())]).unwrap();
        assert!(h.write(b"a") && h.write(b"b"));
        assert_eq!(out.borrow().to_text(), "ab");
    }
}
