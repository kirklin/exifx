// SPDX-License-Identifier: GPL-3.0-or-later
//! Output: files being written, data built in memory, and text output.

use super::files::{errno_text, standard_output};
use crate::perl::io::{self as perl_io, FileHandle};
use crate::perl::layers::Coding;
use crate::perl::symtab::is_windows;
use crate::perl::{objects, symtab, PStr, ScalarRef, Sv};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{self, IsTerminal, Seek, SeekFrom, Write};
use std::rc::Rc;

/// Destination for output. Clones refer to the same destination.
///
/// This stands in for the two things that Perl's `Write()` accepts: a file handle
/// and a reference to a scalar.
#[derive(Clone)]
pub struct OutFile(Rc<RefCell<Inner>>);

enum Inner {
    /// (`crlf`: write "\r\n" at the end of lines)
    File { f: Buffered<File>, pos: i64, crlf: bool },
    Mem(Vec<u8>),
    Stdout(Stdout),
    Stderr,
    /// A file that has been opened by Perl code.
    Handle(Rc<FileHandle>),
    /// A variable of Perl code.
    Scalar(ScalarRef),
    Null,
}

/// When the standard output is flushed.
#[derive(Clone, Copy, PartialEq)]
enum Flush {
    /// When the buffer is full, and at the end of the program.
    Full,
    /// After each line, if somebody is watching.
    Line,
    /// After everything that is written.
    Always,
}

/// The standard output.
struct Stdout {
    out: Buffered<Box<dyn Write>>,
    pos: i64,
    flush: Flush,
    /// Are the ends of lines written as "\r\n"? This depends on the system by default.
    crlf: Option<bool>,
    /// Bytes are characters, and are written in UTF-8 (`binmode(STDOUT, ':utf8')` in Perl code).
    utf8: bool,
    /// Why data couldn't be written.
    error: Option<io::Error>,
}

/// Output with a buffer like in Perl. It has the same size and is written at the same times, so errors appear at the
/// same places. Messages, too, if both outputs go to the same file.
struct Buffered<W: Write> {
    out: W,
    buf: Vec<u8>,
}

const BUFFER_SIZE: usize = 0x2000;

impl<W: Write> Buffered<W> {
    fn new(out: W) -> Buffered<W> {
        Buffered { out, buf: Vec::with_capacity(BUFFER_SIZE) }
    }

    /// Add data to the buffer, which is written each time when it's full.
    fn write(&mut self, mut d: &[u8]) -> io::Result<()> {
        let mut result = Ok(());
        while self.buf.len() + d.len() >= BUFFER_SIZE {
            if self.buf.is_empty() {
                let (now, rest) = d.split_at(d.len() - d.len() % BUFFER_SIZE);
                result = result.and(self.out.write_all(now).and_then(|()| self.out.flush()));
                d = rest;
            } else {
                let (now, rest) = d.split_at(BUFFER_SIZE - self.buf.len());
                self.buf.extend_from_slice(now);
                result = result.and(self.flush());
                d = rest;
            }
        }
        self.buf.extend_from_slice(d);
        result
    }

    /// Write what is in the buffer. After an error it is lost.
    fn flush(&mut self) -> io::Result<()> {
        let result = self.out.write_all(&self.buf).and_then(|()| self.out.flush());
        self.buf.clear();
        result
    }
}

impl<W: Write> Drop for Buffered<W> {
    fn drop(&mut self) {
        if !self.buf.is_empty() {
            let _ = self.flush();
        }
    }
}

/// What can be written.
pub trait Output {
    /// The bytes that are written. A string of characters is converted to Latin-1 if this is possible, and otherwise
    /// to UTF-8, like Perl does it if nothing else is specified for a file.
    fn output(&self) -> Cow<'_, [u8]>;

    /// The same for a file with the layer `:utf8`, where all strings are written as UTF-8.
    fn output_utf8(&self) -> Cow<'_, [u8]> {
        PStr::from(&*self.output()).upgraded().into_vec().into()
    }
}

impl Output for PStr {
    fn output(&self) -> Cow<'_, [u8]> {
        self.to_output().0
    }

    fn output_utf8(&self) -> Cow<'_, [u8]> {
        self.upgraded().into_vec().into()
    }
}

impl<T: Output + ?Sized> Output for &T {
    fn output(&self) -> Cow<'_, [u8]> {
        (**self).output()
    }

    fn output_utf8(&self) -> Cow<'_, [u8]> {
        (**self).output_utf8()
    }
}

macro_rules! output_of_bytes {
    ($($type:ty),*) => { $(
        impl Output for $type {
            fn output(&self) -> Cow<'_, [u8]> {
                Cow::Borrowed(self.as_ref())
            }
        }
    )* };
}
output_of_bytes!([u8], Vec<u8>, str, String, Cow<'_, [u8]>);

impl<const N: usize> Output for [u8; N] {
    fn output(&self) -> Cow<'_, [u8]> {
        Cow::Borrowed(self)
    }
}

/// Text as it is written to a file or the screen: each line ends with "\r\n" on Windows.
pub fn to_text(s: &[u8]) -> Cow<'_, [u8]> {
    if is_windows() { with_crlf(s) } else { s.into() }
}

/// Text from a file, where each line ends with "\n" on Windows, too.
pub fn from_text(s: Vec<u8>) -> Vec<u8> {
    if is_windows() { without_crlf(s) } else { s }
}

/// Replace each "\n" with "\r\n".
pub fn with_crlf(s: &[u8]) -> Cow<'_, [u8]> {
    let count = s.iter().filter(|b| **b == b'\n').count();
    if count == 0 {
        return s.into();
    }
    let mut out = Vec::with_capacity(s.len() + count);
    for line in s.split_inclusive(|b| *b == b'\n') {
        match line.strip_suffix(b"\n") {
            Some(line) => {
                out.extend_from_slice(line);
                out.extend_from_slice(b"\r\n");
            }
            None => out.extend_from_slice(line),
        }
    }
    out.into()
}

/// Replace each "\r\n" with "\n".
pub fn without_crlf(mut s: Vec<u8>) -> Vec<u8> {
    let mut is_cr = false;
    let mut n = 0;
    for i in 0..s.len() {
        let b = s[i];
        // (a line feed replaces the carriage return before it)
        n -= usize::from(is_cr && b == b'\n');
        s[n] = b;
        n += 1;
        is_cr = b == b'\r';
    }
    s.truncate(n);
    s
}

impl Stdout {
    /// Without an own buffer: a program that uses this library may print something itself with `println!`, and
    /// doesn't know that the buffer must be written before it ends.
    fn new() -> Stdout {
        let out = io::stdout();
        let out: Box<dyn Write> = if out.is_terminal() { Box::new(Screen::new(out)) } else { Box::new(out) };
        Stdout { out: Buffered::new(out), pos: 0, flush: Flush::Always, crlf: None, utf8: false, error: None }
    }

    /// With a buffer like in Perl.
    fn buffered() -> Stdout {
        let is_terminal = io::stdout().is_terminal();
        // (the standard library has a buffer of its own, which always writes complete lines)
        let mut file = if is_terminal { None } else { standard_output().ok() };
        // (there may be something in a file already, but a pipe has no position)
        let start = file.as_mut().and_then(|f| f.stream_position().ok()).unwrap_or(0);
        let screen = || Box::new(Screen::new(io::stdout())) as Box<dyn Write>;
        Stdout {
            out: Buffered::new(file.map_or_else(screen, |f| Box::new(f))),
            pos: start as i64,
            flush: if is_terminal { Flush::Line } else { Flush::Full },
            crlf: None,
            utf8: false,
            error: None,
        }
    }

    fn write(&mut self, d: &[u8]) -> bool {
        let d = &if self.crlf.unwrap_or_else(is_windows) { with_crlf(d) } else { d.into() };
        self.pos += d.len() as i64;
        let is_line = |b: &u8| *b == b'\n' && self.flush == Flush::Line;
        let (lines, rest) = d.split_at(d.iter().rposition(is_line).map_or(0, |i| i + 1));
        let mut ok = lines.is_empty() || (self.fill(lines) && self.empty());
        ok &= self.fill(rest);
        ok && (self.flush != Flush::Always || self.empty())
    }

    fn fill(&mut self, d: &[u8]) -> bool {
        let result = self.out.write(d);
        self.check(result)
    }

    /// Write what is in the buffer.
    fn empty(&mut self) -> bool {
        let result = self.out.flush();
        self.check(result)
    }

    fn check(&mut self, result: io::Result<()>) -> bool {
        let ok = result.is_ok();
        self.error = result.err().or(self.error.take());
        ok
    }
}

thread_local! {
    static STDOUT: OutFile = OutFile::make(Inner::Stdout(Stdout::new()));
}

impl OutFile {
    fn make(i: Inner) -> OutFile {
        OutFile(Rc::new(RefCell::new(i)))
    }

    /// Write to a buffer in memory (`\$outBuff`).
    pub fn mem() -> OutFile {
        OutFile::make(Inner::Mem(Vec::new()))
    }

    /// A file for binary data.
    pub fn from_file(f: File) -> OutFile {
        OutFile::make(Inner::File { f: Buffered::new(f), pos: 0, crlf: false })
    }

    /// A file for text.
    pub fn text_file(f: File) -> OutFile {
        OutFile::make(Inner::File { f: Buffered::new(f), pos: 0, crlf: is_windows() })
    }

    /// The standard output.
    pub fn stdout() -> OutFile {
        STDOUT.with(OutFile::clone)
    }

    /// Let the standard output of this thread have a buffer, which is written at the same times as in Perl. It
    /// must be flushed before the program ends.
    pub fn buffer_stdout() {
        STDOUT.with(|out| *out.0.borrow_mut() = Inner::Stdout(Stdout::buffered()));
    }

    pub fn stderr() -> OutFile {
        OutFile::make(Inner::Stderr)
    }

    /// Discard everything.
    pub fn null() -> OutFile {
        OutFile::make(Inner::Null)
    }

    /// The destination that Perl code means with a file handle or a reference to a scalar.
    pub fn from_perl(v: &Sv) -> Option<OutFile> {
        if let Some(g) = objects::handle_of(v) {
            let handle = perl_io::stream(&g)?;
            return Some(handle.out().unwrap_or_else(|| OutFile::make(Inner::Handle(handle))));
        }
        match v {
            Sv::Ref(r) => Some(OutFile::make(Inner::Scalar(r.clone()))),
            _ => None,
        }
    }

    /// The same for Perl code: a file handle, or a reference to a scalar.
    pub fn to_perl(&self) -> Sv {
        match &*self.0.borrow() {
            Inner::Scalar(r) => return Sv::Ref(r.clone()),
            Inner::Stdout(_) => return Sv::new_ref(Sv::Glob(symtab::glob(b"main::STDOUT"))),
            Inner::Stderr => return Sv::new_ref(Sv::Glob(symtab::glob(b"main::STDERR"))),
            _ => {}
        }
        let g = symtab::anonymous("main::__ANONIO__".into());
        g.set_io(Some(FileHandle::from_out(self)));
        Sv::new_ref(Sv::Glob(g))
    }

    /// Write data. Returns false if there was an error.
    pub fn write(&self, data: impl Output) -> bool {
        let d = &*data.output();
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos, crlf } => {
                let d = if *crlf { with_crlf(d) } else { d.into() };
                *pos += d.len() as i64;
                f.write(&d).is_ok()
            }
            Inner::Stdout(out) if out.utf8 => out.write(&data.output_utf8()),
            Inner::Stdout(out) => out.write(d),
            Inner::Mem(v) => {
                v.extend_from_slice(d);
                true
            }
            Inner::Stderr => write_stderr(&data),
            Inner::Handle(h) => h.write(d),
            Inner::Scalar(r) => {
                let mut v = std::mem::take(&mut *r.borrow_mut()).to_pstr().into_vec();
                v.extend_from_slice(d);
                *r.borrow_mut() = v.into();
                true
            }
            Inner::Null => true,
        }
    }

    /// Write data for which the layers of the standard output have already been used.
    pub fn write_encoded(&self, data: &[u8]) -> bool {
        if let Inner::Stdout(out) = &mut *self.0.borrow_mut() {
            return out.write(data);
        }
        self.write(data)
    }

    /// `binmode($file)`: bytes are written as they are. This also writes the buffer.
    pub fn set_binary(&self) {
        self.set_crlf(false);
        self.set_utf8(false);
        // (Perl code may have set layers for its handle)
        let handle = match &*self.0.borrow() {
            Inner::Handle(h) => Some(h.clone()),
            Inner::Stdout(_) => symtab::glob(b"main::STDOUT").io(),
            _ => None,
        };
        if let Some(h) = handle {
            h.set_crlf(false);
            h.layers.set_coding(Coding::Bytes);
        }
    }

    /// Set whether the standard output has the layer `:utf8`.
    pub fn set_utf8(&self, utf8: bool) {
        if let Inner::Stdout(out) = &mut *self.0.borrow_mut() {
            out.utf8 = utf8;
        }
    }

    pub fn is_utf8(&self) -> bool {
        matches!(&*self.0.borrow(), Inner::Stdout(out) if out.utf8)
    }

    /// Current position (`Tell($outfile)`): the length of data in memory.
    pub fn tell(&self) -> i64 {
        match &*self.0.borrow() {
            Inner::File { pos, .. } | Inner::Stdout(Stdout { pos, .. }) => *pos,
            Inner::Mem(v) => v.len() as i64,
            Inner::Handle(h) => h.tell(),
            Inner::Scalar(r) => r.borrow().to_pstr().len() as i64,
            _ => 0,
        }
    }

    /// Set the position in a file, to write over existing data.
    pub fn seek(&self, to: i64, whence: i32) -> bool {
        let to = match whence {
            0 => SeekFrom::Start(to.max(0) as u64),
            1 => SeekFrom::Current(to),
            _ => SeekFrom::End(to),
        };
        let mut out = self.0.borrow_mut();
        let (new, pos) = match &mut *out {
            Inner::File { f, pos, .. } => (f.flush().and_then(|()| f.out.seek(to)), pos),
            Inner::Stdout(out) => {
                // (this works if the output goes to a file)
                if !out.empty() {
                    return false;
                }
                (standard_output().and_then(|mut f| f.seek(to)), &mut out.pos)
            }
            _ => return false,
        };
        new.map(|new| *pos = new as i64).is_ok()
    }

    /// `binmode($file)`, or `binmode($file, ':crlf')` to write "\r\n" at the end of lines again. This also
    /// writes the buffer.
    pub fn set_crlf(&self, crlf: bool) {
        match &mut *self.0.borrow_mut() {
            Inner::Stdout(out) => {
                out.empty();
                out.crlf = Some(crlf);
            }
            Inner::File { crlf: file, .. } => *file = crlf,
            _ => {}
        }
    }

    /// Write everything to the standard output immediately (`STDOUT->autoflush(1)`).
    pub fn set_autoflush(&self) {
        if let Inner::Stdout(out) = &mut *self.0.borrow_mut() {
            out.flush = Flush::Always;
            out.empty();
        }
    }

    /// Show an incomplete line on a terminal before the user is asked for an answer.
    pub fn show_question(&self) {
        if let Inner::Stdout(out @ Stdout { flush: Flush::Line, .. }) = &mut *self.0.borrow_mut() {
            out.empty();
        }
    }

    /// Is this the standard error?
    pub fn is_stderr(&self) -> bool {
        matches!(&*self.0.borrow(), Inner::Stderr)
    }

    pub fn is_mem(&self) -> bool {
        matches!(&*self.0.borrow(), Inner::Mem(_) | Inner::Scalar(_))
    }

    /// Copy of the data written to memory.
    pub fn data(&self) -> PStr {
        match &*self.0.borrow() {
            Inner::Mem(v) => PStr::from(v),
            Inner::Scalar(r) => r.borrow().to_pstr(),
            _ => PStr::EMPTY,
        }
    }

    /// Take the data written to memory, leaving it empty.
    pub fn take(&self) -> PStr {
        match &mut *self.0.borrow_mut() {
            Inner::Mem(v) => PStr::from(std::mem::take(v)),
            Inner::Scalar(r) => r.replace(Sv::str("")).to_pstr(),
            _ => PStr::EMPTY,
        }
    }

    /// Change data in memory in place.
    pub fn with_mem<R>(&self, f: impl FnOnce(&mut Vec<u8>) -> R) -> Option<R> {
        match &mut *self.0.borrow_mut() {
            Inner::Mem(v) => Some(f(v)),
            Inner::Scalar(r) => {
                let mut v = std::mem::take(&mut *r.borrow_mut()).to_pstr().into_vec();
                let result = f(&mut v);
                *r.borrow_mut() = v.into();
                Some(result)
            }
            _ => None,
        }
    }

    /// Write everything that is buffered. Returns false if there was an error.
    pub fn flush(&self) -> bool {
        match &mut *self.0.borrow_mut() {
            Inner::File { f, .. } => f.flush().is_ok(),
            Inner::Stdout(out) => out.empty(),
            _ => true,
        }
    }

    /// Close a file, so that it can be renamed. Everything written later is discarded. Returns
    /// false if there was an error.
    pub fn close(&self) -> bool {
        let ok = self.flush();
        *self.0.borrow_mut() = Inner::Null;
        ok
    }

    /// Flush and return a handle for the underlying file.
    pub fn file(&self) -> Option<File> {
        match &mut *self.0.borrow_mut() {
            Inner::File { f, .. } => {
                f.flush().ok()?;
                f.out.try_clone().ok()
            }
            _ => None,
        }
    }

    pub fn same(&self, other: &OutFile) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Write the rest of the standard output at the end of the program. It isn't successful if anything couldn't be written,
/// for example because the disk is full. Returns the new exit status.
pub fn end_of_stdout(status: i32) -> i32 {
    let error = STDOUT.with(|out| match &mut *out.0.borrow_mut() {
        Inner::Stdout(out) => {
            out.empty();
            out.error.take()
        }
        _ => None,
    });
    let Some(e) = error else { return status };
    // (If nobody reads the output any more, a signal ends the program. On macOS it may arrive later than the error,
    // because there is more than one thread.)
    #[cfg(unix)]
    if e.kind() == io::ErrorKind::BrokenPipe {
        // SAFETY: this ends the program, or does nothing if the signal is ignored
        unsafe { libc::raise(libc::SIGPIPE) };
    }
    write_stderr(format!("Unable to flush stdout: {}\n", errno_text(&e)).as_bytes());
    if status == 0 { 1 } else { status }
}

thread_local! {
    /// The standard error has the layer `:utf8`.
    static STDERR_UTF8: Cell<bool> = const { Cell::new(false) };
}

/// Set whether the standard error has the layer `:utf8` (`binmode(STDERR, ':utf8')` in Perl code).
pub fn set_stderr_utf8(utf8: bool) {
    STDERR_UTF8.set(utf8);
}

pub fn is_stderr_utf8() -> bool {
    STDERR_UTF8.get()
}

/// Write text to the standard error. Returns false if this failed.
pub fn write_stderr(text: impl Output) -> bool {
    write_encoded_stderr(&if is_stderr_utf8() { text.output_utf8() } else { text.output() })
}

/// Write text for which the layer of the standard error has already been used.
pub fn write_encoded_stderr(text: &[u8]) -> bool {
    write_to_stderr(&to_text(text)).is_ok()
}

/// Write any data to the standard error.
pub fn write_to_stderr(data: &[u8]) -> io::Result<()> {
    if io::stderr().is_terminal() { Screen::new(io::stderr()).write_all(data) } else { io::stderr().write_all(data) }
}

/// The standard output or the standard error if it is the screen.
#[cfg(not(windows))]
struct Screen;

#[cfg(not(windows))]
impl Screen {
    #[allow(clippy::new_ret_no_self)]
    fn new<W: Write>(out: W) -> W {
        out
    }
}

/// The standard output or the standard error if it is the screen. The standard library shows only UTF-8 there. Windows
/// shows everything else in the character set of the console.
#[cfg(windows)]
struct Screen<W> {
    out: W,
    /// The beginning of a character.
    rest: Vec<u8>,
}

#[cfg(windows)]
impl<W: Write + std::os::windows::io::AsHandle> Screen<W> {
    fn new(out: W) -> Screen<W> {
        Screen { out, rest: Vec::new() }
    }
}

#[cfg(windows)]
impl<W: Write + std::os::windows::io::AsHandle> Write for Screen<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut text = std::mem::take(&mut self.rest);
        text.extend_from_slice(data);
        match std::str::from_utf8(&text) {
            Ok(_) => self.out.write_all(&text)?,
            Err(e) if e.error_len().is_none() => {
                self.rest = text.split_off(e.valid_up_to());
                self.out.write_all(&text)?;
            }
            Err(_) => {
                self.out.flush()?;
                File::from(self.out.as_handle().try_clone_to_owned()?).write_all(&text)?;
            }
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Write text to an [`OutFile`]: `outf!(out, "{}: {}\n", a, b)`. Returns false if
/// there was an error.
#[macro_export]
macro_rules! outf {
    ($out:expr, $($arg:tt)*) => { $out.write(format!($($arg)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ends() {
        for (text, dos) in [("", ""), ("a", "a"), ("\n", "\r\n"), ("a\n\nb", "a\r\n\r\nb"), ("a\r\nb\n", "a\r\r\nb\r\n")] {
            assert_eq!(&*with_crlf(text.as_bytes()), dos.as_bytes(), "{text:?}");
            assert_eq!(without_crlf(dos.into()), text.as_bytes(), "{dos:?}");
        }
        assert_eq!(without_crlf(b"\ra\rb\r".to_vec()), b"\ra\rb\r");
    }

    #[test]
    fn text_depends_on_the_system() {
        for (system, text) in [("darwin", "a\nb"), ("linux", "a\nb"), ("MSWin32", "a\r\nb")] {
            crate::perl::symtab::glob(b"main::^O").set(system);
            assert_eq!(&*to_text(b"a\nb"), text.as_bytes(), "{system}");
            assert_eq!(from_text(text.into()), b"a\nb", "{system}");
        }
    }
}
