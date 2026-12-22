// SPDX-License-Identifier: GPL-3.0-or-later
//! Random access reading of files, pipes and data in memory: the replacement for
//! `File::RandomAccess`.
//!
//! A [`Raf`] is a shared handle, so directories can keep one while their parent
//! continues to use it. Reads return [`PStr`] slices of an internal window
//! instead of copying.
//!
//! Lines are always read up to a given separator: there is no `$/`.

// @perl File::RandomAccess::Debug (not needed)

use super::files;
use crate::perl::io::{self as perl_io, FileHandle};
use crate::perl::members::static_name;
use crate::perl::stat::Stat;
use crate::perl::stream::{self, LineEnd, Stream};
use crate::perl::symtab::Glob;
use crate::perl::{num, objects, symtab, PStr, Sv};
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
    Mem(PStr),
    File(File),
    /// A stream that can't seek: everything read so far is kept.
    Pipe { from: Box<dyn Read>, eof: bool, stat: Option<Box<Stat>>, stream: Option<Rc<Stream>> },
    /// A file that has been opened by Perl code. It has a position and a buffer of its own.
    Handle(Rc<Glob>),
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
        let stat = Stat::of_file(&f).ok();
        let seekable = stat.as_ref().is_some_and(Stat::is_file) && f.stream_position().is_ok();
        if seekable {
            let pos = f.stream_position().unwrap_or(0) as i64;
            let r = Raf::make(Source::File(f));
            r.0.borrow_mut().pos = pos;
            r
        } else {
            Raf::from_stream(Box::new(f), stat, None)
        }
    }

    /// Read from a stream, keeping its data in memory to allow seeking.
    pub fn from_reader(r: Box<dyn Read>) -> Raf {
        Raf::from_stream(r, None, None)
    }

    /// `stream` is where the data comes from if Perl code can change how it is read.
    fn from_stream(from: Box<dyn Read>, stat: Option<Stat>, stream: Option<Rc<Stream>>) -> Raf {
        Raf::make(Source::Pipe { from, eof: false, stat: stat.map(Box::new), stream })
    }

    /// Read from a file that has been opened by Perl code, starting at its current position. This changes when the
    /// result is used, as in Perl.
    fn from_handle(g: Rc<Glob>, h: Rc<FileHandle>) -> Raf {
        if h.seek(1, 1) && h.seek(-1, 1) {
            Raf::make(Source::Handle(g))
        } else {
            let (stat, stream) = (h.stat().ok(), h.stream());
            Raf::from_stream(Box::new(HandleReader(h)), stat, stream)
        }
    }

    /// Read from the standard input. (This is buffered even if it is redirected from a file.)
    pub fn stdin() -> Raf {
        let stream = stream::standard(0);
        let stat = stream.with_file(Stat::of_file).ok();
        Raf::from_stream(Box::new(stream::Reader(stream.clone())), stat, Some(stream))
    }

    /// Read from the standard input more than once. A file is read again from its start, even if
    /// a part of it was read before.
    pub fn stdin_again() -> Raf {
        let file = files::standard_input().map(Raf::from_file);
        file.ok().filter(|raf| !raf.is_pipe()).unwrap_or_else(Raf::stdin)
    }

    /// Read the bytes as they are, even if Perl code has chosen something else for this file.
    ///
    /// @perl File::RandomAccess::BinMode
    pub fn set_binary(&self) {
        match &self.0.borrow().src {
            Source::Handle(g) => g.io().iter().for_each(|h| h.set_crlf(false)),
            Source::Pipe { stream: Some(stream), .. } => stream.set_binary(),
            _ => {}
        }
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
        if let Some(h) = s.handle() {
            return s.read_handle(&h, n as usize);
        }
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
        buf.char_count() as i64
    }

    /// Set the position: `whence` is 0 from the start, 1 from the current position,
    /// 2 from the end. False if the position would be negative. It may be after the end:
    /// nothing can be read there.
    ///
    /// @perl File::RandomAccess::Seek
    pub fn seek(&self, num: i64, whence: i32) -> bool {
        let mut s = self.0.borrow_mut();
        if let Some(h) = s.handle() {
            return h.seek(num, whence.into());
        }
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
    pub fn seek_to(&self, pos: &Sv) -> bool {
        let is_file = matches!(self.0.borrow().src, Source::File(_));
        self.seek(num::numify_warn(pos, if is_file { "seek" } else { "subtraction (-)" }).to_int(), 0)
    }

    /// Read exactly as many bytes as the value of a tag says. A part of a byte can't be read.
    pub fn read_size(&self, size: &Sv) -> Option<PStr> {
        let size = num::numify_warn(size, "numeric eq (==)");
        self.read_exact(size.to_int()).filter(|_| size.to_num().fract() == 0.0)
    }

    /// The messages of Perl for `$raf->Read($buff, $size) == $size` where the size isn't defined. (This is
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

    /// The messages of Perl for `$raf->Seek($num, 1)` where the number isn't defined.
    pub fn warn_seek_undef(&self) {
        num::warn_undef_var("$num", if self.is_mem() || self.is_pipe() { "addition (+)" } else { "seek" });
    }

    /// Current position.
    ///
    /// @perl File::RandomAccess::Tell
    pub fn tell(&self) -> i64 {
        let s = self.0.borrow();
        s.handle().map_or(s.pos, |h| h.tell())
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
        if let Some(h) = s.handle() {
            let end = if sep.is_empty() { LineEnd::File } else { LineEnd::Text(sep.into()) };
            return h.read_line_to(&end, true).filter(|line| !line.is_empty());
        }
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
        if let Some(h) = s.handle() {
            let n = s.size().unwrap_or(0);
            let pos = h.tell();
            h.seek(0, 0);
            let data = s.read_handle(&h, n as usize);
            h.seek(pos, 0);
            return data;
        }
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
    pub fn stat(&self) -> Option<Stat> {
        match &self.0.borrow().src {
            Source::File(f) => Stat::of_file(f).ok(),
            Source::Pipe { stat, .. } => stat.as_deref().cloned(),
            Source::Handle(g) => g.io()?.stat().ok(),
            _ => None,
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
        if let Some(h) = s.handle() {
            h.close();
        }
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

    /// Address that identifies the object.
    pub fn addr(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }

    // ---- members as Perl code sees them ------------------------------------------------------------

    /// `$$raf{$name}`
    pub fn member(&self, name: &[u8]) -> Sv {
        let is_buffered = self.is_mem() || self.is_pipe();
        match name {
            b"TESTED" => Sv::Int(if is_buffered { -1 } else { 1 }),
            b"BASE" => Sv::Int(0),
            b"POS" if is_buffered => self.tell().into(),
            b"LEN" if self.is_mem() => self.len().into(),
            b"POS" | b"LEN" => Sv::Int(0),
            b"BUFF_PT" => Sv::bin(self.mem_data().unwrap_or_default()),
            b"NoBuffer" => if self.0.borrow().no_buffer { Sv::Int(1) } else { Sv::Undef },
            b"ERROR" => self.error().into(),
            name => std::str::from_utf8(name).map_or(Sv::Undef, |n| self.get(n)),
        }
    }

    /// `$$raf{$name} = $val`
    pub fn set_member(&self, name: &[u8], v: Sv) {
        match name {
            b"NoBuffer" => self.set_no_buffer(v.truthy()),
            b"ERROR" => self.0.borrow_mut().error = v.defined().map(|e| e.to_text()),
            b"POS" => drop(self.seek(v.to_int(), 0)),
            b"TESTED" | b"BASE" | b"LEN" | b"BUFF_PT" => {}
            name => self.set(static_name(&String::from_utf8_lossy(name)), v),
        }
    }

    /// `keys %$raf`
    pub fn member_names(&self) -> Vec<PStr> {
        let mut names: Vec<PStr> = ["BUFF_PT", "BASE", "POS", "LEN", "TESTED"].map(PStr::from).into();
        let others = ["NoBuffer", "ERROR"].iter().filter(|n| self.member(n.as_bytes()).is_defined());
        names.extend(others.map(|n| (*n).into()));
        names.extend(self.0.borrow().extra.iter().map(|(n, _)| PStr::from(*n)));
        names
    }
}

/// Reads from a file handle of Perl code that can't seek (a pipe, for example).
struct HandleReader(Rc<FileHandle>);

impl Read for HandleReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let data = self.0.read_bytes(buf.len()).ok_or_else(|| files::error_from(perl_io::errno_number() as i32))?;
        buf[..data.len()].copy_from_slice(&data);
        Ok(data.len())
    }
}

/// The object in the arguments of a method.
fn object(a: &[Sv]) -> Option<&Raf> {
    match a.first() {
        Some(Sv::Raf(r)) => Some(r),
        _ => None,
    }
}

impl Raf {
    /// A file that isn't open: `File::RandomAccess->new($fh)` after `open` has failed.
    fn closed() -> Raf {
        let raf = Raf::from_data(PStr::EMPTY);
        raf.close();
        raf
    }
}

/// `File::RandomAccess->new($file)`: the argument is a file handle, or a reference to data.
pub fn from_perl(v: &Sv) -> Option<Raf> {
    if let Sv::Raf(r) = v {
        return Some(r.clone());
    }
    if let Some(g) = objects::handle_of(v) {
        let h = g.io()?;
        return Some(Raf::from_handle(g, h));
    }
    match v {
        Sv::Ref(r) => Some(Raf::from_data(r.borrow().to_pstr())),
        _ => None,
    }
}

/// `$raf->ReadLine($buff)`: the number of bytes that were read.
fn read_line(a: &mut [Sv]) -> Sv {
    let [Sv::Raf(raf), line, ..] = a else { return Sv::Int(0) };
    if let Some(h) = raf.0.borrow().handle() {
        let new = match h.read_line(true) {
            Ok(new) => new,
            Err(message) => return crate::perl::die(message),
        };
        let len = new.as_ref().map_or(0, PStr::char_count);
        *line = new.into();
        return len.into();
    }
    let new = match symtab::glob(b"main::/").get() {
        // (only Perl itself knows these special cases, which is used for normal files)
        sep @ (Sv::Undef | Sv::Ref(_)) if !raf.is_mem() && !raf.is_pipe() => {
            let max = sep.is_ref().then(|| Sv::Str(sep.data()).to_int());
            let mut data = PStr::EMPTY;
            (raf.read_buf(&mut data, max.unwrap_or(i64::MAX)) > 0).then_some(data)
        }
        sep => raf.read_line_sep(&sep.to_pstr()),
    };
    let len = new.as_ref().map_or(0, |l| l.len());
    match new {
        // (nothing is changed at the end of a pipe)
        None if raf.is_pipe() => {}
        None if raf.is_mem() => *line = Sv::str(""),
        new => *line = new.into(),
    }
    len.into()
}

crate::subs! { "File::RandomAccess" =>
    Val new = |_, a| Sv::Raf(from_perl(&a.get(1).cloned().unwrap_or_default()).unwrap_or_else(Raf::closed));
    Val Debug = |_, _| Sv::Undef;
    Val SeekTest = |_, a| object(a).map(|r| i64::from(!r.is_mem() && !r.is_pipe())).into();
    Val Tell = |_, a| object(a).map(Raf::tell).into();
    Val Seek = |_, a| {
        let number = |i: usize| a.get(i).map_or(0, Sv::to_int);
        match object(a) {
            Some(r) if r.seek(number(1), number(2) as i32) => Sv::Int(1),
            Some(r) if !r.is_mem() && !r.is_pipe() => Sv::bool(false),
            _ => Sv::Undef,
        }
    };
    Mut Read = |_, a| {
        let [Sv::Raf(raf), buff, len, ..] = a else { return Sv::Int(0) };
        let mut data = buff.to_pstr();
        let n = raf.read_buf(&mut data, len.to_int());
        if len.to_int() >= 0 {
            *buff = data.into();
        }
        n.into()
    };
    Mut ReadLine = |_, a| read_line(a);
    Val Slurp = |_, _| Sv::Undef;
    Val Purge = |_, _| Sv::Int(1);
    Val BinMode = |_, a| {
        object(a).iter().for_each(|r| r.set_binary());
        Sv::Int(1)
    };
    Val Close = |_, a| {
        if let Some(r) = object(a) {
            r.close();
        }
        Sv::Undef
    };
}

impl Inner {
    /// The file handle of Perl code.
    fn handle(&self) -> Option<Rc<FileHandle>> {
        match &self.src {
            Source::Handle(g) => g.io(),
            _ => None,
        }
    }

    fn read_handle(&mut self, h: &FileHandle, n: usize) -> PStr {
        h.read(n).map(|(data, _)| data).unwrap_or_else(|| {
            self.error = Some(perl_io::errno().to_text());
            PStr::EMPTY
        })
    }

    fn size(&mut self) -> Option<i64> {
        match &mut self.src {
            Source::Handle(g) => {
                let h = g.io()?;
                let pos = h.tell();
                let size = h.seek(0, 2).then(|| h.tell());
                h.seek(pos, 0);
                size
            }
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
            Source::Closed | Source::Handle(_) => PStr::EMPTY,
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
                        self.error = Some(files::errno_text(&e));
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
