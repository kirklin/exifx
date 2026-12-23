// SPDX-License-Identifier: GPL-3.0-or-later
//! Output: files being written, data built in memory, and text output.

use super::files::strerror;
use super::stdio::{self, with_stderr, with_stdout};
use crate::sys::system::is_windows;
use crate::value::Str;
use std::borrow::Cow;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::rc::Rc;

/// Destination for output. Clones refer to the same destination.
///
/// This is a file, one of the standard outputs, or a buffer in memory.
#[derive(Clone)]
pub struct OutFile(Rc<RefCell<Inner>>);

enum Inner {
    /// (`crlf`: write "\r\n" at the end of lines)
    File { f: Buffered<File>, pos: i64, crlf: bool },
    Mem(Vec<u8>),
    Stdout,
    Stderr,
    Null,
}

/// Output with a buffer like that of ExifTool. It has the same size and is written at the same times, so errors appear at
/// the same places.
pub(super) struct Buffered<W: Write> {
    pub out: W,
    buf: Vec<u8>,
}

pub(super) const BUFFER_SIZE: usize = 0x2000;

impl<W: Write> Buffered<W> {
    pub fn new(out: W) -> Buffered<W> {
        Buffered { out, buf: Vec::with_capacity(BUFFER_SIZE) }
    }

    /// Add data to the buffer, which is written each time when it's full.
    pub fn write(&mut self, mut d: &[u8]) -> io::Result<()> {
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
    pub fn flush(&mut self) -> io::Result<()> {
        let result = self.out.write_all(&self.buf).and_then(|()| self.out.flush());
        self.buf.clear();
        result
    }

    /// Number of bytes that haven't been written yet.
    pub fn waiting(&self) -> usize {
        self.buf.len()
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
    /// to UTF-8.
    fn output(&self) -> Cow<'_, [u8]>;
}

impl Output for Str {
    fn output(&self) -> Cow<'_, [u8]> {
        self.to_output().0
    }
}

impl<T: Output + ?Sized> Output for &T {
    fn output(&self) -> Cow<'_, [u8]> {
        (**self).output()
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
        OutFile::make(Inner::Stdout)
    }

    /// Let the standard output of this thread have a buffer, which is written at the same times as in ExifTool. It
    /// must be flushed before the program ends.
    pub fn buffer_stdout() {
        with_stdout(stdio::Standard::buffer);
    }

    /// The standard error.
    pub fn stderr() -> OutFile {
        OutFile::make(Inner::Stderr)
    }

    /// Discard everything.
    pub fn null() -> OutFile {
        OutFile::make(Inner::Null)
    }

    /// Write data. Returns false if there was an error.
    pub fn write(&self, data: impl Output) -> bool {
        let d = data.output();
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos, crlf } => {
                let d = if *crlf { with_crlf(&d) } else { d };
                *pos += d.len() as i64;
                f.write(&d).is_ok()
            }
            Inner::Mem(v) => {
                v.extend_from_slice(&d);
                true
            }
            Inner::Stdout => with_stdout(|out| out.write(&d)),
            Inner::Stderr => with_stderr(|out| out.write(&d)),
            Inner::Null => true,
        }
    }

    /// Current position: the length of data in memory.
    pub fn tell(&self) -> i64 {
        match &*self.0.borrow() {
            Inner::File { pos, .. } => *pos,
            Inner::Mem(v) => v.len() as i64,
            Inner::Stdout => with_stdout(stdio::Standard::tell),
            Inner::Stderr => with_stderr(stdio::Standard::tell),
            Inner::Null => 0,
        }
    }

    /// Set the position in a file, to write over existing data.
    pub fn seek(&self, to: i64, whence: i32) -> bool {
        let to = match whence {
            0 => SeekFrom::Start(to.max(0) as u64),
            1 => SeekFrom::Current(to),
            _ => SeekFrom::End(to),
        };
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos, .. } => {
                f.flush().and_then(|()| f.out.seek(to)).map(|new| *pos = new as i64).is_ok()
            }
            Inner::Stdout => with_stdout(|out| out.seek(to)),
            Inner::Stderr => with_stderr(|out| out.seek(to)),
            Inner::Mem(_) | Inner::Null => false,
        }
    }

    /// `binmode($file)`: write bytes as they are. This also writes the buffer.
    pub fn set_binary(&self) {
        self.set_crlf(false);
    }

    /// The same, or write "\r\n" at the end of lines again.
    pub fn set_crlf(&self, crlf: bool) {
        match &mut *self.0.borrow_mut() {
            Inner::File { crlf: file, .. } => *file = crlf,
            Inner::Stdout => with_stdout(|out| out.set_crlf(crlf)),
            Inner::Stderr => with_stderr(|out| out.set_crlf(crlf)),
            Inner::Mem(_) | Inner::Null => {}
        }
    }

    /// Write everything to the standard output immediately.
    pub fn set_autoflush(&self) {
        if matches!(&*self.0.borrow(), Inner::Stdout) {
            with_stdout(stdio::Standard::set_unbuffered);
        }
    }

    /// Is this the standard error?
    pub fn is_stderr(&self) -> bool {
        matches!(&*self.0.borrow(), Inner::Stderr)
    }

    /// Is this a buffer in memory, whose data can be changed?
    pub fn is_mem(&self) -> bool {
        matches!(&*self.0.borrow(), Inner::Mem(_))
    }

    /// Copy of the data written to memory.
    pub fn data(&self) -> Str {
        match &*self.0.borrow() {
            Inner::Mem(v) => Str::from(v),
            _ => Str::EMPTY,
        }
    }

    /// Take the data written to memory, leaving it empty.
    pub fn take(&self) -> Str {
        match &mut *self.0.borrow_mut() {
            Inner::Mem(v) => Str::from(std::mem::take(v)),
            _ => Str::EMPTY,
        }
    }

    /// Change data in memory in place.
    pub fn with_mem<R>(&self, f: impl FnOnce(&mut Vec<u8>) -> R) -> Option<R> {
        match &mut *self.0.borrow_mut() {
            Inner::Mem(v) => Some(f(v)),
            _ => None,
        }
    }

    /// Write everything that is buffered. Returns false if there was an error.
    pub fn flush(&self) -> bool {
        match &mut *self.0.borrow_mut() {
            Inner::File { f, .. } => f.flush().is_ok(),
            Inner::Stdout => with_stdout(stdio::Standard::flush),
            Inner::Stderr => with_stderr(stdio::Standard::flush),
            Inner::Mem(_) | Inner::Null => true,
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
            || matches!(
                (&*self.0.borrow(), &*other.0.borrow()),
                (Inner::Stdout, Inner::Stdout) | (Inner::Stderr, Inner::Stderr)
            )
    }
}

/// Write the buffers of the standard outputs, so that a program that is started can add something.
pub fn flush_all() {
    with_stdout(stdio::Standard::flush);
}

/// Show all lines that aren't complete yet on the terminal.
pub(super) fn flush_lines() {
    if std::io::IsTerminal::is_terminal(&io::stdout()) {
        flush_all();
    }
}

/// Write the rest of the standard output at the end of the program. It isn't successful if anything couldn't be
/// written, for example because the disk is full. Returns the new exit status.
pub fn end_of_stdout(status: i32) -> i32 {
    let error = with_stdout(stdio::Standard::finish);
    if error == 0 {
        return status;
    }
    stdio::end_after_broken_pipe(error);
    write_stderr(format!("Unable to flush stdout: {}\n", strerror(error)).as_bytes());
    if status == 0 { 1 } else { status }
}

/// Write text to the standard error. Returns false if this failed.
pub fn write_stderr(text: impl Output) -> bool {
    with_stderr(|out| out.write(&text.output()))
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
}
