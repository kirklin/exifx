// SPDX-License-Identifier: GPL-3.0-or-later
//! Random access reading of files, pipes and data in memory: the replacement for
//! `File::RandomAccess`.
//!
//! A [`Raf`] is a shared handle, so directories can keep one while their parent
//! continues to use it. Reads return [`PStr`] slices of an internal window
//! instead of copying.
//!
//! Lines are always read up to a given separator: there is no `$/`.

// @perl File::RandomAccess::BinMode (not needed)
// @perl File::RandomAccess::Debug (not needed)

use crate::perl::{PStr, Sv};
use std::cell::RefCell;
use std::fs::{File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::rc::Rc;

/// Size of the window kept in memory for regular files.
const WINDOW: usize = 0x10000;
/// Granularity of reads from pipes.
const CHUNK: usize = 8192;

/// Handle for reading a file. Clones share the same position.
#[derive(Clone)]
pub struct Raf(Rc<RefCell<Inner>>);

enum Source {
    Mem(PStr),
    File(File),
    /// A stream that can't seek: everything read so far is kept.
    Pipe { from: Box<dyn Read>, eof: bool, meta: Option<Box<Metadata>> },
    Closed,
}

struct Inner {
    src: Source,
    pos: i64,
    /// Cached data and its position. For a pipe this is all data read so far
    /// (less what was discarded in `no_buffer` mode).
    win: PStr,
    win_pos: i64,
    pipe_buf: Vec<u8>,
    no_buffer: bool,
    error: Option<String>,
    extra: Vec<(&'static str, Sv)>,
}

impl Raf {
    fn make(src: Source) -> Raf {
        Raf(Rc::new(RefCell::new(Inner {
            src,
            pos: 0,
            win: PStr::EMPTY,
            win_pos: 0,
            pipe_buf: Vec::new(),
            no_buffer: false,
            error: None,
            extra: Vec::new(),
        })))
    }

    /// Read from data in memory.
    ///
    /// @perl File::RandomAccess::new
    pub fn from_data(data: impl Into<PStr>) -> Raf {
        Raf::make(Source::Mem(data.into()))
    }

    /// Read from an open file. Anything that can't seek is buffered.
    ///
    /// @perl File::RandomAccess::SeekTest
    pub fn from_file(mut f: File) -> Raf {
        let seekable = f.metadata().map(|m| m.is_file()).unwrap_or(false) && f.stream_position().is_ok();
        if seekable {
            let pos = f.stream_position().unwrap_or(0) as i64;
            let r = Raf::make(Source::File(f));
            r.0.borrow_mut().pos = pos;
            r
        } else {
            let meta = f.metadata().ok();
            Raf::from_stream(Box::new(f), meta)
        }
    }

    /// Read from a stream, keeping its data in memory to allow seeking.
    pub fn from_reader(r: Box<dyn Read>) -> Raf {
        Raf::from_stream(r, None)
    }

    fn from_stream(from: Box<dyn Read>, meta: Option<Metadata>) -> Raf {
        Raf::make(Source::Pipe { from, eof: false, meta: meta.map(Box::new) })
    }

    /// Read from the standard input. (This is buffered even if it is redirected from a file.)
    pub fn stdin() -> Raf {
        let meta = crate::engine::files::standard_input().and_then(|f| f.metadata()).ok();
        Raf::from_stream(Box::new(io::stdin()), meta)
    }

    /// Read from the standard input more than once. A file is read again from its start, even if
    /// a part of it was read before.
    pub fn stdin_again() -> Raf {
        let file = crate::engine::files::standard_input().map(Raf::from_file);
        file.ok().filter(|raf| !raf.is_pipe()).unwrap_or_else(Raf::stdin)
    }

    /// Read up to `n` bytes. The result is shorter at the end of the file, and
    /// empty if nothing could be read or `n` is negative.
    ///
    /// @perl File::RandomAccess::Read
    pub fn read(&self, n: i64) -> PStr {
        if n <= 0 {
            return PStr::EMPTY;
        }
        let mut s = self.0.borrow_mut();
        let d = s.fetch(n as usize);
        s.pos += d.len() as i64;
        d
    }

    /// Read exactly `n` bytes, or `None` if there aren't enough
    /// (`$raf->Read($buff, $n) == $n or ...`). As in Perl, the position has moved
    /// past whatever was read.
    pub fn read_exact(&self, n: i64) -> Option<PStr> {
        let d = self.read(n);
        (d.len() as i64 == n).then_some(d)
    }

    /// `$raf->Seek($pos, 0) and $raf->Read($buff, $n) == $n`: read at a position in the file.
    pub fn read_at(&self, pos: i64, n: i64) -> Option<PStr> {
        if self.seek(pos, 0) { self.read_exact(n) } else { None }
    }

    /// Read into a buffer, replacing its contents (`$raf->Read($buff, $n)`), unless `n` is
    /// negative. Returns the number of bytes read.
    pub fn read_buf(&self, buf: &mut PStr, n: i64) -> i64 {
        if n < 0 {
            return 0;
        }
        *buf = self.read(n);
        buf.len() as i64
    }

    /// Set the position: `whence` is 0 from the start, 1 from the current position,
    /// 2 from the end. False if the position would be negative. It may be after the end:
    /// nothing can be read there.
    ///
    /// @perl File::RandomAccess::Seek
    pub fn seek(&self, num: i64, whence: i32) -> bool {
        let mut s = self.0.borrow_mut();
        let start = match whence {
            0 => 0,
            1 => s.pos,
            _ => match s.size() {
                Some(size) => size,
                None => return false,
            },
        };
        let new = match start.checked_add(num) {
            Some(new) => new,
            // (the position in a buffer is just a number, but the system can't seek there)
            None if matches!(s.src, Source::File(_)) => return false,
            None => start.saturating_add(num),
        };
        if new < 0 || (s.no_buffer && matches!(s.src, Source::Pipe { .. }) && new < s.pos) {
            return false;
        }
        s.pos = new;
        true
    }

    /// Current position.
    ///
    /// @perl File::RandomAccess::Tell
    pub fn tell(&self) -> i64 {
        self.0.borrow().pos
    }

    /// Read a line including its terminator (`$/` is "\n"). `None` at the end.
    pub fn read_line(&self) -> Option<PStr> {
        self.read_line_sep(b"\n")
    }

    /// Read a line ending with the given separator, or the rest of the file if the
    /// separator is empty (`undef $/`). In this case, nothing can be read from memory or a pipe,
    /// or from the standard input, which is read in the same way.
    ///
    /// @perl File::RandomAccess::ReadLine
    pub fn read_line_sep(&self, sep: &[u8]) -> Option<PStr> {
        let mut s = self.0.borrow_mut();
        if sep.is_empty() && !matches!(s.src, Source::File(_)) {
            return None;
        }
        let mut size = 512;
        loop {
            let d = s.fetch(size);
            if d.is_empty() {
                return None;
            }
            let end = if sep.is_empty() { None } else { find(&d, sep).map(|i| i + sep.len()) };
            match end {
                Some(n) => {
                    s.pos += n as i64;
                    return Some(d.slice(..n));
                }
                None if d.len() < size => {
                    s.pos += d.len() as i64;
                    return Some(d);
                }
                None => size *= 8,
            }
        }
    }

    /// The whole file from the start, without changing the position.
    ///
    /// @perl File::RandomAccess::Slurp
    pub fn slurp(&self) -> PStr {
        let mut s = self.0.borrow_mut();
        let pos = std::mem::replace(&mut s.pos, 0);
        let n = s.size().unwrap_or(0);
        let d = s.fetch(n as usize);
        s.pos = pos;
        d
    }

    /// Total length, if it can be determined.
    pub fn len(&self) -> Option<i64> {
        self.0.borrow_mut().size()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }

    /// Reading from data in memory (there is no `FILE_PT`)?
    pub fn is_mem(&self) -> bool {
        matches!(self.0.borrow().src, Source::Mem(_) | Source::Closed)
    }

    /// Reading from something that can't seek?
    pub fn is_pipe(&self) -> bool {
        matches!(self.0.borrow().src, Source::Pipe { .. })
    }

    /// The data, when reading from memory.
    pub fn mem_data(&self) -> Option<PStr> {
        match &self.0.borrow().src {
            Source::Mem(d) => Some(d.clone()),
            _ => None,
        }
    }

    /// File system information about an open file, or the device or pipe that is read.
    pub fn metadata(&self) -> Option<Metadata> {
        match &self.0.borrow().src {
            Source::File(f) => f.metadata().ok(),
            Source::Pipe { meta, .. } => meta.as_deref().cloned(),
            _ => None,
        }
    }

    /// Reading from a pipe (`-p $fh`)? This isn't the case for other devices.
    pub fn is_fifo(&self) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            self.metadata().is_some_and(|m| m.file_type().is_fifo())
        }
        #[cfg(not(unix))]
        {
            self.is_pipe()
        }
    }

    /// `$$raf{NoBuffer} = 1`: don't keep data from a pipe, which prevents seeking
    /// backwards.
    pub fn set_no_buffer(&self, on: bool) {
        self.0.borrow_mut().no_buffer = on;
    }

    /// `$$raf{ERROR}`: message of the last read error.
    pub fn error(&self) -> Option<String> {
        self.0.borrow().error.clone()
    }

    /// Close the file. Nothing can be read from it any more.
    ///
    /// @perl File::RandomAccess::Close
    pub fn close(&self) {
        let mut s = self.0.borrow_mut();
        s.src = Source::Closed;
        s.win = PStr::EMPTY;
        s.pipe_buf = Vec::new();
        s.win_pos = 0;
        s.pos = 0;
    }

    /// Other members that modules store in the object (`$$raf{PSEnd}`).
    pub fn get(&self, key: &str) -> Sv {
        self.0.borrow().extra.iter().find(|(k, _)| *k == key).map_or(Sv::Undef, |(_, v)| v.clone())
    }

    pub fn set(&self, key: &'static str, v: impl Into<Sv>) {
        let v = v.into();
        let mut s = self.0.borrow_mut();
        match s.extra.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = v,
            None => s.extra.push((key, v)),
        }
    }

    /// `$raf1 == $raf2`
    pub fn same(&self, other: &Raf) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Inner {
    fn size(&mut self) -> Option<i64> {
        match &mut self.src {
            Source::Mem(d) => Some(d.len() as i64),
            Source::File(f) => f.metadata().ok().map(|m| m.len() as i64),
            Source::Pipe { .. } if self.no_buffer => None,
            Source::Pipe { .. } => {
                self.fill_pipe(i64::MAX);
                Some(self.win_pos + self.pipe_buf.len() as i64)
            }
            Source::Closed => Some(0),
        }
    }

    /// Data at the current position (without moving it), as much as there is.
    fn fetch(&mut self, n: usize) -> PStr {
        let pos = self.pos;
        match &mut self.src {
            Source::Closed => PStr::EMPTY,
            Source::Mem(d) => {
                let p = usize::try_from(pos).unwrap_or(usize::MAX);
                d.slice(p..p.saturating_add(n))
            }
            Source::File(f) => {
                let off = pos - self.win_pos;
                if off >= 0 && off as usize + n <= self.win.len() {
                    return self.win.slice(off as usize..off as usize + n);
                }
                let want = n.max(WINDOW);
                match read_at(f, pos, want) {
                    Ok(d) => {
                        let d = PStr::from(d);
                        if n <= WINDOW {
                            self.win = d.clone();
                            self.win_pos = pos;
                        }
                        d.slice(..n)
                    }
                    Err(e) => {
                        self.error = Some(crate::engine::files::errno_text(&e));
                        PStr::EMPTY
                    }
                }
            }
            Source::Pipe { .. } => {
                if self.no_buffer {
                    self.discard();
                }
                self.fill_pipe(pos.saturating_add(n as i64));
                let off = pos - self.win_pos;
                if off < 0 {
                    return PStr::EMPTY;
                }
                PStr::from(crate::perl::pstr::substr(&self.pipe_buf, off, n as i64))
            }
        }
    }

    /// Read from the pipe until the buffer extends to `end`.
    fn fill_pipe(&mut self, end: i64) {
        let Source::Pipe { from, eof, .. } = &mut self.src else { return };
        while !*eof && self.win_pos + (self.pipe_buf.len() as i64) < end {
            let old = self.pipe_buf.len();
            self.pipe_buf.resize(old + CHUNK, 0);
            let n = match from.read(&mut self.pipe_buf[old..]) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                    self.pipe_buf.truncate(old);
                    continue;
                }
                Err(e) => {
                    self.error = Some(crate::engine::files::errno_text(&e));
                    0
                }
            };
            self.pipe_buf.truncate(old + n);
            *eof = n == 0;
        }
    }

    /// Forget data before the current position, skipping forward if necessary.
    ///
    /// @perl File::RandomAccess::Purge
    fn discard(&mut self) {
        loop {
            let off = self.pos - self.win_pos;
            if off < CHUNK as i64 {
                return;
            }
            let have = self.pipe_buf.len() as i64;
            if off <= have {
                let cut = off - off % CHUNK as i64;
                self.pipe_buf.drain(..cut as usize);
                self.win_pos += cut;
                return;
            }
            self.win_pos += have;
            self.pipe_buf.clear();
            self.fill_pipe(self.win_pos + 1);
            if self.pipe_buf.is_empty() {
                return;
            }
        }
    }
}

fn find(d: &[u8], sep: &[u8]) -> Option<usize> {
    if let [c] = sep {
        return d.iter().position(|b| b == c);
    }
    d.windows(sep.len()).position(|w| w == sep)
}

fn read_at(f: &mut File, pos: i64, n: usize) -> io::Result<Vec<u8>> {
    // (don't allocate more than the file can supply, but the size of a file in /proc is zero)
    let left = f.metadata()?.len().saturating_sub(pos as u64);
    let mut v = Vec::with_capacity(n.min(usize::try_from(left).unwrap_or(usize::MAX)));
    f.seek(SeekFrom::Start(pos as u64))?;
    f.take(n as u64).read_to_end(&mut v)?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(r: &Raf, is_buffered: bool) {
        assert_eq!(r.read(5), "hello");
        assert_eq!(r.tell(), 5);
        assert!(r.seek(-3, 1));
        assert_eq!(r.read(3), "llo");
        assert!(r.seek(-6, 2));
        assert_eq!(r.read(100), "line2\n");
        assert_eq!(r.read(1), "");
        assert!(!r.seek(-100, 1));
        assert!(r.seek(6, 0));
        assert_eq!(r.read_line().unwrap(), "world\n");
        assert_eq!(r.read_line().unwrap(), "line2\n");
        assert!(r.read_line().is_none());
        assert_eq!(r.slurp(), "hello world\nline2\n");
        assert!(r.seek(1000, 0));
        assert!(r.read_exact(4).is_none());
        assert_eq!(r.len(), Some(18));
        assert!(r.seek(i64::MAX - 1000, 1));
        assert_eq!(r.seek(1, 1), is_buffered);
    }

    #[test]
    fn memory_file_and_pipe() {
        let text = b"hello world\nline2\n";
        check(&Raf::from_data(&text[..]), true);
        check(&Raf::from_reader(Box::new(&text[..])), true);
        let p = std::env::temp_dir().join(format!("exifx_raf_{}", std::process::id()));
        std::fs::write(&p, text).unwrap();
        check(&Raf::from_file(File::open(&p).unwrap()), false);
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn unbuffered_pipe_skips_forward() {
        let data: Vec<u8> = (0..100_000u32).flat_map(u32::to_le_bytes).collect();
        let r = Raf::from_reader(Box::new(io::Cursor::new(data)));
        r.set_no_buffer(true);
        assert!(r.seek(4 * 70_000, 0));
        assert_eq!(r.read(4).as_bytes(), 70_000u32.to_le_bytes());
        assert!(!r.seek(0, 0));
    }
}
