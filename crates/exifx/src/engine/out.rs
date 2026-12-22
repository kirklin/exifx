// SPDX-License-Identifier: GPL-3.0-or-later
//! Output: files being written, data built in memory, and text output.

use super::files::strerror;
use crate::perl::io::FileHandle;
use crate::perl::symtab::{is_windows, Glob};
use crate::perl::{objects, stream, symtab, PStr, ScalarRef, Sv};
use std::borrow::Cow;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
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
    /// A file handle of Perl code. `STDOUT` and `STDERR` are the standard output and error, unless a configuration file
    /// has opened something else there.
    Handle(Rc<Glob>),
    /// A variable of Perl code.
    Scalar(ScalarRef),
    Null,
}

/// Output with a buffer like in Perl. It has the same size and is written at the same times, so errors appear at the
/// same places.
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

thread_local! {
    static STDOUT: OutFile = OutFile::make(Inner::Handle(symtab::glob(b"main::STDOUT")));
    static STDERR: OutFile = OutFile::make(Inner::Handle(symtab::glob(b"main::STDERR")));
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
        stream::buffer_stdout();
    }

    /// The standard error.
    pub fn stderr() -> OutFile {
        STDERR.with(OutFile::clone)
    }

    /// Discard everything.
    pub fn null() -> OutFile {
        OutFile::make(Inner::Null)
    }

    /// The destination that Perl code means with a file handle or a reference to a scalar.
    pub fn from_perl(v: &Sv) -> Option<OutFile> {
        if let Some(g) = objects::handle_of(v) {
            return Some(g.io()?.out().unwrap_or_else(|| OutFile::make(Inner::Handle(g))));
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
            Inner::Handle(g) => return g.reference(),
            _ => {}
        }
        let g = symtab::anonymous("main::__ANONIO__".into());
        g.set_io(Some(FileHandle::from_out(self)));
        Sv::new_ref(Sv::Glob(g))
    }

    /// Write data. Returns false if there was an error.
    pub fn write(&self, data: impl Output) -> bool {
        if let Some(h) = self.handle() {
            return h.write(&if h.is_text_output() { data.output_utf8() } else { data.output() });
        }
        self.write_encoded(&data.output())
    }

    /// Write data that is in UTF-8 already if the file is a text for characters (see [`Self::is_utf8`]).
    pub fn write_encoded(&self, d: &[u8]) -> bool {
        // (an encoding calls Perl code, which can write to the same file)
        if let Some(h) = self.handle() {
            return h.write(d);
        }
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos, crlf } => {
                let d = if *crlf { with_crlf(d) } else { d.into() };
                *pos += d.len() as i64;
                f.write(&d).is_ok()
            }
            Inner::Mem(v) => {
                v.extend_from_slice(d);
                true
            }
            Inner::Scalar(r) => {
                let mut v = std::mem::take(&mut *r.borrow_mut()).to_pstr().into_vec();
                v.extend_from_slice(d);
                *r.borrow_mut() = v.into();
                true
            }
            Inner::Handle(_) => false,
            Inner::Null => true,
        }
    }

    /// Is this a file handle of Perl code whose text consists of characters (with a layer like `:utf8`)?
    pub fn is_utf8(&self) -> bool {
        self.handle().is_some_and(|h| h.is_text_output())
    }

    /// Current position (`Tell($outfile)`): the length of data in memory.
    pub fn tell(&self) -> i64 {
        if let Some(h) = self.handle() {
            return h.tell();
        }
        match &*self.0.borrow() {
            Inner::File { pos, .. } => *pos,
            Inner::Mem(v) => v.len() as i64,
            Inner::Scalar(r) => r.borrow().to_pstr().len() as i64,
            Inner::Handle(_) => -1,
            Inner::Null => 0,
        }
    }

    /// Set the position in a file, to write over existing data.
    pub fn seek(&self, to: i64, whence: i32) -> bool {
        if let Some(h) = self.handle() {
            return h.seek(to, whence.into());
        }
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos, .. } => {
                let to = match whence {
                    0 => SeekFrom::Start(to.max(0) as u64),
                    1 => SeekFrom::Current(to),
                    _ => SeekFrom::End(to),
                };
                f.flush().and_then(|()| f.out.seek(to)).map(|new| *pos = new as i64).is_ok()
            }
            _ => false,
        }
    }

    /// `binmode($file)`: write bytes as they are, without any layer. This also writes the buffer.
    pub fn set_binary(&self) {
        self.set_crlf(false);
    }

    /// The same, or `binmode($file, ':crlf')` to write "\r\n" at the end of lines again.
    pub fn set_crlf(&self, crlf: bool) {
        if let Some(h) = self.handle() {
            h.set_crlf(crlf);
        } else if let Inner::File { crlf: file, .. } = &mut *self.0.borrow_mut() {
            *file = crlf;
        }
    }

    /// Write everything to a file handle immediately (`STDOUT->autoflush(1)`).
    pub fn set_autoflush(&self) {
        if let Some(h) = self.handle() {
            h.set_autoflush(true);
        }
    }

    /// The file handle that is behind this.
    fn handle(&self) -> Option<Rc<FileHandle>> {
        match &*self.0.borrow() {
            Inner::Handle(g) => g.io(),
            _ => None,
        }
    }

    /// Is this the standard error?
    pub fn is_stderr(&self) -> bool {
        self.same(&OutFile::stderr())
    }

    /// Is this a buffer in memory, whose data can be changed?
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
        if let Some(h) = self.handle() {
            return h.flush();
        }
        match &mut *self.0.borrow_mut() {
            Inner::File { f, .. } => f.flush().is_ok(),
            Inner::Handle(_) => false,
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

    /// Is this the same destination?
    pub fn same(&self, other: &OutFile) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
            || matches!((&*self.0.borrow(), &*other.0.borrow()), (Inner::Handle(a), Inner::Handle(b)) if Rc::ptr_eq(a, b))
    }
}

/// Write the rest of the standard output and of all other files at the end of the program. It isn't successful if anything
/// couldn't be written to the standard output, for example because the disk is full. Returns the new exit status.
pub fn end_of_stdout(status: i32) -> i32 {
    let error = stream::finish();
    if error == 0 {
        return status;
    }
    // (If nobody reads the output any more, a signal ends the program. On macOS it may arrive later than the error,
    // because there is more than one thread.)
    #[cfg(unix)]
    if error == super::files::EPIPE {
        // SAFETY: this ends the program, or does nothing if the signal is ignored
        unsafe { libc::raise(libc::SIGPIPE) };
    }
    write_stderr(format!("Unable to flush stdout: {}\n", strerror(error)).as_bytes());
    if status == 0 { 1 } else { status }
}

/// Write text to the standard error, or to the file that Perl code has opened in its place. Returns false if this failed.
pub fn write_stderr(text: impl Output) -> bool {
    let own = STDERR.try_with(OutFile::handle).ok().flatten().and_then(|h| h.output());
    let out = own.unwrap_or_else(|| stream::standard(2));
    let is_written = out.write(&if out.is_text() { text.output_utf8() } else { text.output() });
    out.flush() && is_written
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
