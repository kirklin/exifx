

use super::{files, stdio};
use crate::value::ToSize;
use crate::sys::stat::Stat;
use crate::value::{num, Str, Value};
use std::cell::RefCell;
use std::fs::File;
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
    Mem(Str),
    File(File),
    /// A stream that can't seek: everything read so far is kept.
    Pipe { from: Box<dyn Read>, eof: bool, stat: Option<Box<Stat>> },
    Closed,
}

struct Inner {
    src: Source,
    pos: i64,
    /// Cached data and its position. For a pipe this is all data read so far
    /// (less what was discarded in `no_buffer` mode).
    win: Str,
    win_pos: i64,
    pipe_buf: Vec<u8>,
    no_buffer: bool,
    is_stdin: bool,
    error: Option<String>,
    extra: Vec<(&'static str, Value)>,
}

impl Raf {
    fn make(src: Source) -> Raf {
        Raf(Rc::new(RefCell::new(Inner {
            src,
            pos: 0,
            win: Str::EMPTY,
            win_pos: 0,
            pipe_buf: Vec::new(),
            no_buffer: false,
            is_stdin: false,
            error: None,
            extra: Vec::new(),
        })))
    }

    /// Read from data in memory.
    pub fn from_data(data: impl Into<Str>) -> Raf {
        Raf::make(Source::Mem(data.into()))
    }

    /// Read from an open file. Anything that can't seek is buffered.
    pub fn from_file(mut f: File) -> Raf {
        let stat = Stat::of_file(&f).ok();
        let seekable = stat.as_ref().is_some_and(Stat::is_file) && f.stream_position().is_ok();
        if seekable {
            let pos = f.stream_position().unwrap_or(0) as i64;
            let r = Raf::make(Source::File(f));
            r.0.borrow_mut().pos = pos;
            r
        } else {
            Raf::from_stream(Box::new(f), stat)
        }
    }

    /// Read from a stream, keeping its data in memory to allow seeking.
    pub fn from_reader(r: Box<dyn Read>) -> Raf {
        Raf::from_stream(r, None)
    }

    fn from_stream(from: Box<dyn Read>, stat: Option<Stat>) -> Raf {
        Raf::make(Source::Pipe { from, eof: false, stat: stat.map(Box::new) })
    }

    /// Read from the standard input. (This is buffered even if it is redirected from a file.)
    pub fn stdin() -> Raf {
        let stat = files::standard_input().and_then(|f| Stat::of_file(&f)).ok();
        let raf = Raf::from_stream(Box::new(stdio::Input), stat);
        raf.0.borrow_mut().is_stdin = true;
        raf
    }

    /// Read the bytes as they are. (On Windows, the standard input is a text until this is called.)
    pub fn set_binary(&self) {
        if self.0.borrow().is_stdin {
            stdio::set_binary_input();
        }
    }

    /// Read from the standard input more than once. A file is read again from its start, even if
    /// a part of it was read before.
    pub fn stdin_again() -> Raf {
        let file = files::standard_input().map(Raf::from_file);
        file.ok().filter(|raf| !raf.is_pipe()).unwrap_or_else(Raf::stdin)
    }

    /// Read up to `n` bytes. The result is shorter at the end of the file, and
    /// empty if nothing could be read or `n` is negative.
    pub fn read(&self, n: i64) -> Str {
        if n <= 0 {
            return Str::EMPTY;
        }
        let mut s = self.0.borrow_mut();
        let d = s.fetch(n.to_size());
        s.pos += d.len() as i64;
        d
    }

    /// Read exactly `n` bytes, or `None` if there aren't enough
    /// (false if there are fewer). The position has moved
    /// past whatever was read.
    pub fn read_exact(&self, n: i64) -> Option<Str> {
        let d = self.read(n);
        (d.len() as i64 == n).then_some(d)
    }

    /// Read exactly this many bytes at a position in the file.
    pub fn read_at(&self, pos: i64, n: i64) -> Option<Str> {
        if self.seek(pos, 0) { self.read_exact(n) } else { None }
    }

    /// Read into a buffer, replacing its contents (`Read`), unless `n` is
    /// negative. Returns the number of bytes read.
    pub fn read_buf(&self, buf: &mut Str, n: i64) -> i64 {
        if n < 0 {
            return 0;
        }
        *buf = self.read(n);
        buf.char_count() as i64
    }

    /// Set the position: `whence` is 0 from the start, 1 from the current position,
    /// 2 from the end. False if the position would be negative. It may be after the end:
    /// nothing can be read there.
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
        // (how large a file can be depends on the file system)
        if let Source::File(f) = &mut s.src {
            if new >= 1 << 40 && f.seek(SeekFrom::Start(new as u64)).is_err() {
                return false;
            }
        }
        s.pos = new;
        true
    }

    /// Go to a position that is the value of a tag. Perl gives a warning if it isn't a number.
    pub fn seek_to(&self, pos: &Value) -> bool {
        let is_file = matches!(self.0.borrow().src, Source::File(_));
        self.seek(num::numify_warn(pos, if is_file { "seek" } else { "subtraction (-)" }).to_int(), 0)
    }

    /// Read exactly as many bytes as the value of a tag says. A part of a byte can't be read.
    pub fn read_size(&self, size: &Value) -> Option<Str> {
        let size = num::numify_warn(size, "numeric eq (==)");
        self.read_exact(size.to_int()).filter(|_| size.to_num().fract() == 0.0)
    }

    /// The warnings of ExifTool for reading a block whose size isn't defined. (This is
    /// successful, and nothing is read.) `size` is the name of the variable.
    pub fn warn_read_undef(&self, size: &str) {
        let messages: &[(&str, &str)] = if self.is_mem() || self.is_pipe() {
            &[
                ("$len", "bitwise and (&)"),
                ("$len", "addition (+)"),
                ("$len", "numeric le (<=)"),
                ("$rtnVal", "substr"),
                ("$rtnVal", "addition (+)"),
                (size, "numeric eq (==)"),
                ("", "numeric eq (==)"),
            ]
        } else {
            &[("$len", "bitwise and (&)"), ("$len", "read"), (size, "numeric eq (==)")]
        };
        messages.iter().for_each(|(name, op)| num::warn_undef_var(name, op));
    }

    /// The messages of Perl for `Seek` where the number isn't defined.
    pub fn warn_seek_undef(&self) {
        num::warn_undef_var("$num", if self.is_mem() || self.is_pipe() { "addition (+)" } else { "seek" });
    }

    /// Current position.
    pub fn tell(&self) -> i64 {
        self.0.borrow().pos
    }

    /// Read a line including its terminator (`$/` is "\n"). `None` at the end.
    pub fn read_line(&self) -> Option<Str> {
        self.read_line_sep(b"\n")
    }

    /// Read a line ending with the given separator, or the rest of the file if the
    /// separator is empty. In this case, nothing can be read from memory or a pipe,
    /// or from the standard input, which is read in the same way.
    pub fn read_line_sep(&self, sep: &[u8]) -> Option<Str> {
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
    pub fn slurp(&self) -> Str {
        let mut s = self.0.borrow_mut();
        let pos = std::mem::replace(&mut s.pos, 0);
        let n = s.size().unwrap_or(0);
        let d = s.fetch(n.to_size());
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
    pub fn mem_data(&self) -> Option<Str> {
        match &self.0.borrow().src {
            Source::Mem(d) => Some(d.clone()),
            _ => None,
        }
    }

    /// File system information about an open file, or the device or pipe that is read.
    pub fn stat(&self) -> Option<Stat> {
        match &self.0.borrow().src {
            Source::File(f) => Stat::of_file(f).ok(),
            Source::Pipe { stat, .. } => stat.as_deref().cloned(),
            _ => None,
        }
    }

    /// Don't keep data from a pipe, which prevents seeking
    /// backwards.
    pub fn set_no_buffer(&self, on: bool) {
        self.0.borrow_mut().no_buffer = on;
    }

    /// Message of the last read error.
    pub fn error(&self) -> Option<String> {
        self.0.borrow().error.clone()
    }

    /// Close the file. Nothing can be read from it any more.
    pub fn close(&self) {
        let mut s = self.0.borrow_mut();
        s.src = Source::Closed;
        s.win = Str::EMPTY;
        s.pipe_buf = Vec::new();
        s.win_pos = 0;
        s.pos = 0;
    }

    /// Other members that modules store in the object.
    pub fn get(&self, key: &str) -> Value {
        self.0.borrow().extra.iter().find(|(k, _)| *k == key).map_or(Value::Undef, |(_, v)| v.clone())
    }

    pub fn set(&self, key: &'static str, v: impl Into<Value>) {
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

    /// Address that identifies the object.
    pub fn addr(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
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
    fn fetch(&mut self, n: usize) -> Str {
        let pos = self.pos;
        match &mut self.src {
            Source::Closed => Str::EMPTY,
            Source::Mem(d) => {
                let p = usize::try_from(pos).unwrap_or(usize::MAX);
                d.slice(p..p.saturating_add(n))
            }
            Source::File(f) => {
                let off = pos - self.win_pos;
                if off >= 0 && off.to_size().saturating_add(n) <= self.win.len() {
                    return self.win.slice(off.to_size()..off.to_size() + n);
                }
                let want = n.max(WINDOW);
                match read_at(f, pos, want) {
                    Ok(d) => {
                        let d = Str::from(d);
                        if n <= WINDOW {
                            self.win = d.clone();
                            self.win_pos = pos;
                        }
                        d.slice(..n)
                    }
                    Err(e) => {
                        self.error = Some(files::errno_text(&e));
                        Str::EMPTY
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
                    return Str::EMPTY;
                }
                Str::from(crate::value::string::substr(&self.pipe_buf, off, n as i64))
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
    fn discard(&mut self) {
        loop {
            let off = self.pos - self.win_pos;
            if off < CHUNK as i64 {
                return;
            }
            let have = self.pipe_buf.len() as i64;
            if off <= have {
                let cut = off - off % CHUNK as i64;
                self.pipe_buf.drain(..cut.to_size());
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
        // (how large a file can be depends on the file system)
        let is_possible = r.seek(i64::MAX - 1000, 1);
        assert!(is_possible || !is_buffered);
        assert_eq!(r.seek(if is_possible { 1 } else { i64::MAX }, 1), is_buffered);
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
