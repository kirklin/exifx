// SPDX-License-Identifier: GPL-3.0-or-later
//! Output: files being written, data built in memory, and text output.

use crate::perl::PStr;
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::rc::Rc;

/// Destination for output. Clones refer to the same destination.
///
/// This stands in for the two things that Perl's `Write()` accepts: a file handle
/// and a reference to a scalar.
#[derive(Clone)]
pub struct OutFile(Rc<RefCell<Inner>>);

enum Inner {
    File { f: BufWriter<File>, pos: i64 },
    Mem(Vec<u8>),
    Stdout { f: BufWriter<io::Stdout>, pos: i64 },
    Stderr,
    Null,
}

impl OutFile {
    fn make(i: Inner) -> OutFile {
        OutFile(Rc::new(RefCell::new(i)))
    }

    /// Write to a buffer in memory (`\$outBuff`).
    pub fn mem() -> OutFile {
        OutFile::make(Inner::Mem(Vec::new()))
    }

    pub fn from_file(f: File) -> OutFile {
        OutFile::make(Inner::File { f: BufWriter::with_capacity(0x10000, f), pos: 0 })
    }

    pub fn stdout() -> OutFile {
        OutFile::make(Inner::Stdout { f: BufWriter::with_capacity(0x10000, io::stdout()), pos: 0 })
    }

    pub fn stderr() -> OutFile {
        OutFile::make(Inner::Stderr)
    }

    /// Discard everything.
    pub fn null() -> OutFile {
        OutFile::make(Inner::Null)
    }

    /// Write data. Returns false if there was an error.
    pub fn write(&self, data: impl AsRef<[u8]>) -> bool {
        let d = data.as_ref();
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos } => {
                *pos += d.len() as i64;
                f.write_all(d).is_ok()
            }
            Inner::Stdout { f, pos } => {
                *pos += d.len() as i64;
                f.write_all(d).is_ok()
            }
            Inner::Mem(v) => {
                v.extend_from_slice(d);
                true
            }
            Inner::Stderr => io::stderr().write_all(d).is_ok(),
            Inner::Null => true,
        }
    }

    /// Current position (`Tell($outfile)`): the length of data in memory.
    pub fn tell(&self) -> i64 {
        match &*self.0.borrow() {
            Inner::File { pos, .. } | Inner::Stdout { pos, .. } => *pos,
            Inner::Mem(v) => v.len() as i64,
            _ => 0,
        }
    }

    /// Set the position in a file, to write over existing data.
    pub fn seek(&self, to: i64, whence: i32) -> bool {
        match &mut *self.0.borrow_mut() {
            Inner::File { f, pos } => {
                let s = match whence {
                    0 => SeekFrom::Start(to.max(0) as u64),
                    1 => SeekFrom::Current(to),
                    _ => SeekFrom::End(to),
                };
                match f.seek(s) {
                    Ok(p) => {
                        *pos = p as i64;
                        true
                    }
                    Err(_) => false,
                }
            }
            _ => false,
        }
    }

    pub fn is_mem(&self) -> bool {
        matches!(&*self.0.borrow(), Inner::Mem(_))
    }

    /// Copy of the data written to memory.
    pub fn data(&self) -> PStr {
        match &*self.0.borrow() {
            Inner::Mem(v) => PStr::from(v),
            _ => PStr::EMPTY,
        }
    }

    /// Take the data written to memory, leaving it empty.
    pub fn take(&self) -> PStr {
        match &mut *self.0.borrow_mut() {
            Inner::Mem(v) => PStr::from(std::mem::take(v)),
            _ => PStr::EMPTY,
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
            Inner::Stdout { f, .. } => f.flush().is_ok(),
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
                f.get_ref().try_clone().ok()
            }
            _ => None,
        }
    }

    pub fn same(&self, other: &OutFile) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Write text to an [`OutFile`]: `outf!(out, "{}: {}\n", a, b)`. Returns false if
/// there was an error.
#[macro_export]
macro_rules! outf {
    ($out:expr, $($arg:tt)*) => { $out.write(format!($($arg)*)) };
}
