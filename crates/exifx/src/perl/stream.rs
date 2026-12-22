// SPDX-License-Identifier: GPL-3.0-or-later
//! Streams of bytes, which the file handles of Perl code read and write. The functions for this are in [`super::layers`],
//! because they may also convert the bytes to characters.

use super::buffer::{Buffer, Flush};
use super::descriptor::{Descriptor, LAST_STANDARD};
use super::io::{set_errno, set_error};
use super::layers::Layers;
use super::programs::Process;
use super::{interp, symtab, PStr, ScalarRef, Sv};
use crate::engine::files::{errno, error_from, EBADF, EINVAL};
use crate::engine::out::{with_crlf, OutFile};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, SeekFrom};
use std::rc::{Rc, Weak};

/// A file, or something that is used like one. More than one handle may use it.
pub struct Stream {
    pub(super) state: RefCell<State>,
    /// The number of the standard input or an output.
    number: Option<usize>,
    pub(super) layers: RefCell<Layers>,
}

/// A stream of bytes.
pub(super) struct State {
    source: Bytes,
    access: Access,
    /// The number of an error that makes `print` and `close` fail, or 0.
    error: i32,
    /// The lines of the file end with "\r\n", which Perl hides (the layer `:crlf`). The default depends on the system.
    crlf: Option<bool>,
    /// See [`Source::look_at_return`].
    is_return_lost: bool,
}

enum Bytes {
    Closed,
    File(Buffer),
    /// The value of a variable (`open($fh, '<', \$text)`). `put_back` has the bytes that are read again before the others,
    /// with the next one at its end.
    Memory { text: ScalarRef, pos: usize, is_append: bool, put_back: Vec<u8> },
    /// A file that ExifTool is writing.
    Out(OutFile),
}

/// Something that is read in parts.
pub(super) trait Source {
    /// Is this open for reading? Otherwise this is an error.
    fn is_readable(&mut self) -> bool;

    /// Move what comes next to `out`, but not more than `max` bytes, and nothing after the first `stop`. This is only a part of
    /// what is wanted if the next block must be read for the rest. Returns false at the end.
    fn take(&mut self, out: &mut Vec<u8>, max: usize, stop: Option<u8>) -> io::Result<bool>;

    /// Put a byte back, which will be the next one.
    fn unread(&mut self, byte: u8) -> bool;

    /// Remember an error.
    fn fail(&mut self, e: &io::Error);

    /// Perl looks for the end of a line as soon as "\r" is the next byte. If this is the last one of the file, it forgets then
    /// that there is something in the buffer. So the byte is lost, unless a line is read next.
    fn look_at_return(&mut self);

    /// Has this happened? This is only true once.
    fn is_return_lost(&mut self) -> bool;

    /// Remove what is left in the buffer.
    fn forget_rest(&mut self);

    /// Read so many bytes, or less at the end of the file.
    fn read(&mut self, n: usize) -> Vec<u8> {
        if self.is_return_lost() {
            self.forget_rest();
        }
        let out = self.read_up_to(n);
        if n > 0 && out.len() == n {
            self.look_at_return();
        }
        out
    }

    fn read_up_to(&mut self, n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        if self.is_readable() {
            loop {
                let left = n - out.len();
                match if left > 0 { self.take(&mut out, left, None) } else { Ok(false) } {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(e) => {
                        self.fail(&e);
                        break;
                    }
                }
            }
        }
        out
    }

    /// Read a line, which is empty at the end of the file.
    fn read_line(&mut self, end: &LineEnd) -> Vec<u8> {
        let is_lost = !matches!(end, LineEnd::Record(_)) && self.is_return_lost();
        let text: &[u8] = match end {
            LineEnd::Record(n) => return self.read(*n),
            LineEnd::File => return self.read_up_to(usize::MAX),
            LineEnd::Paragraph if is_lost => return Vec::new(),
            LineEnd::Paragraph => {
                self.skip_line_breaks();
                b"\n\n"
            }
            LineEnd::Text(text) => text,
        };
        let mut out = Vec::new();
        if self.is_readable() {
            loop {
                match self.take(&mut out, usize::MAX, text.last().copied()) {
                    Ok(true) if out.ends_with(text) => break,
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(e) => {
                        self.fail(&e);
                        break;
                    }
                }
            }
        }
        if matches!(end, LineEnd::Paragraph) && out.ends_with(text) {
            self.skip_line_breaks();
            self.look_at_return();
        }
        out
    }

    /// Go to the next line that isn't empty.
    fn skip_line_breaks(&mut self) {
        while let [byte] = self.read(1)[..] {
            if byte != b'\n' {
                self.unread(byte);
                break;
            }
        }
    }
}

/// What can be done with a stream.
#[derive(Clone, Copy, Default)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    /// Everything is added to the end.
    pub append: bool,
    /// The file was empty at the start.
    pub is_new: bool,
}

/// Where a line ends (`$/`).
pub enum LineEnd {
    /// At the end of the file (`undef`).
    File,
    /// After an empty line, and all others that follow (`''`).
    Paragraph,
    Text(PStr),
    /// After so many bytes (a reference to a number).
    Record(usize),
}

thread_local! {
    /// The standard input and outputs. If one of them has been closed, it is used again for the next file that is opened.
    static STANDARD: [Rc<Stream>; 3] = std::array::from_fn(open_standard);
    static OTHERS: RefCell<Vec<Weak<Stream>>> = const { RefCell::new(Vec::new()) };
}

fn open_standard(number: usize) -> Rc<Stream> {
    let access = Access { read: number == 0, write: number != 0, append: false, is_new: number != 0 };
    let source = match Descriptor::with_number(number as i32) {
        Ok(file) => {
            let mut buffer = Buffer::new(file, false);
            if number != 0 {
                // (A program that uses this library may print something itself with `println!`, and doesn't know that
                // the buffer must be written before it ends. See `buffer_stdout`.)
                buffer.set_flush(Flush::Always);
            }
            Bytes::File(buffer)
        }
        Err(_) => Bytes::Closed,
    };
    let state = RefCell::new(State::new(source, access));
    Rc::new(Stream { state, number: Some(number), layers: Layers::of_file().into() })
}

/// The standard input (0), output (1) or error (2) of the program.
pub fn standard(number: usize) -> Rc<Stream> {
    // (objects can still write something when their thread ends)
    STANDARD.try_with(|s| s[number].clone()).unwrap_or_else(|_| open_standard(number))
}

/// Let the standard output have a buffer, which is written at the same times as in Perl. This must be done before the
/// program ends.
pub fn buffer_stdout() {
    if let Bytes::File(buffer) = &mut standard(1).state.borrow_mut().source {
        buffer.set_flush(if buffer.file().is_terminal() { Flush::Line } else { Flush::Full });
    }
}

fn all_streams() -> Vec<Rc<Stream>> {
    let mut all = STANDARD.with(|s| s.to_vec());
    all.extend(OTHERS.with_borrow(|others| others.iter().filter_map(Weak::upgrade).collect::<Vec<_>>()));
    all
}

/// Write all buffers, so that a program that is started can add something. It also gets to know what has been read already.
pub fn flush_all() {
    all_streams().iter().for_each(|s| _ = s.flush());
}

/// Show all lines that aren't complete yet on the terminal.
pub fn flush_lines() {
    for s in all_streams() {
        // (a stream that is being read is in use)
        let is_shown = |s: &State| s.access.write && matches!(&s.source, Bytes::File(b) if b.when_flushed() == Flush::Line);
        if s.state.try_borrow_mut().is_ok_and(|s| is_shown(&s)) {
            s.flush();
        }
    }
}

/// At the end of the program: write all buffers, and wait for the programs at the other ends of pipes. Returns the
/// number of the error if the standard output isn't complete.
pub fn finish() -> i32 {
    let stdout = standard(1);
    if !stdout.is_closed() {
        stdout.flush();
    }
    let error = stdout.error();
    flush_all();
    for s in all_streams() {
        if let Some(child) = s.take_child() {
            s.close();
            let _ = child.wait();
        }
    }
    error
}

impl State {
    fn new(source: Bytes, access: Access) -> State {
        // (ExifTool's own files know this themselves)
        let crlf = matches!(source, Bytes::Memory { .. } | Bytes::Out(_)).then_some(false);
        State { source, access, error: 0, crlf, is_return_lost: false }
    }

    /// Remember an error. Returns false if there is one.
    fn check<T>(&mut self, result: io::Result<T>) -> bool {
        if let Err(e) = &result {
            set_error(e);
            self.error = errno(e);
        }
        result.is_ok()
    }

    pub fn is_crlf(&self) -> bool {
        self.crlf.unwrap_or_else(symtab::is_windows)
    }

    pub fn access(&self) -> Access {
        self.access
    }

    /// The buffer of the file, unless it is a variable.
    pub fn buffer(&self) -> Option<&Buffer> {
        match &self.source {
            Bytes::File(buffer) => Some(buffer),
            _ => None,
        }
    }

    pub fn flush(&mut self) -> bool {
        let result = match &mut self.source {
            Bytes::File(buffer) => buffer.flush(),
            Bytes::Memory { put_back, .. } => {
                put_back.clear();
                Ok(())
            }
            Bytes::Out(out) => return out.flush(),
            Bytes::Closed => {
                set_errno(EBADF);
                return false;
            }
        };
        self.check(result)
    }

    // ---- reading -------------------------------------------------------------------------------------

    /// Is there anything left in the buffer?
    pub fn has_rest(&self) -> bool {
        match &self.source {
            Bytes::File(buffer) => !buffer.rest().is_empty(),
            Bytes::Memory { text, pos, put_back, .. } => !put_back.is_empty() || *pos < text.borrow().to_pstr().len(),
            _ => false,
        }
    }

    /// Is there nothing left to read?
    pub fn at_end(&mut self) -> bool {
        if !self.is_readable() {
            return true;
        }
        let result = match &mut self.source {
            Bytes::File(buffer) => if buffer.rest().is_empty() { buffer.fill() } else { Ok(true) },
            Bytes::Memory { text, pos, put_back, .. } => {
                bytes_of(text).map(|text| *pos < text.len() || !put_back.is_empty())
            }
            _ => Ok(false),
        };
        let has_more = matches!(result, Ok(true));
        self.check(result);
        !has_more
    }

    // ---- writing -------------------------------------------------------------------------------------

    pub fn write(&mut self, data: &[u8]) -> bool {
        if !self.access.write {
            return false;
        }
        let data = if self.is_crlf() { with_crlf(data) } else { data.into() };
        let result = match &mut self.source {
            Bytes::File(buffer) => buffer.write(&data),
            Bytes::Memory { text, pos, is_append, .. } => bytes_of(text).map(|old| {
                // (nobody else should have the text, because it would have to be copied)
                *text.borrow_mut() = Sv::Undef;
                let mut new = old.into_vec();
                let at = if *is_append { new.len() } else { *pos };
                let end = at + data.len();
                if new.len() < end {
                    new.resize(end, 0);
                }
                new[at..end].copy_from_slice(&data);
                *pos = end;
                *text.borrow_mut() = new.into();
            }),
            Bytes::Out(out) => return out.write(&*data),
            Bytes::Closed => return false,
        };
        self.check(result)
    }

    // ---- positions -----------------------------------------------------------------------------------

    pub fn seek(&mut self, pos: i64, whence: i64) -> bool {
        let invalid = || Err(error_from(EINVAL));
        let result = match &mut self.source {
            Bytes::File(buffer) => {
                let to = match whence {
                    0 => u64::try_from(pos).ok().map(SeekFrom::Start),
                    1 => Some(SeekFrom::Current(pos)),
                    2 => Some(SeekFrom::End(pos)),
                    _ => None,
                };
                match to {
                    Some(to) => buffer.seek(to),
                    None => buffer.flush().and_then(|()| invalid()),
                }
            }
            Bytes::Memory { text, pos: at, put_back, .. } => {
                // (Perl has a layer for the bytes that were put back, which is removed by this)
                put_back.clear();
                let base = match whence {
                    0 => Some(0),
                    1 => Some(*at),
                    2 => Some(text.borrow().to_pstr().len()),
                    _ => None,
                };
                match base.and_then(|base| usize::try_from((base as i64).checked_add(pos)?).ok()) {
                    Some(new) => {
                        *at = new;
                        Ok(())
                    }
                    None => invalid(),
                }
            }
            Bytes::Out(out) => return out.seek(pos, whence as i32),
            Bytes::Closed => Err(error_from(EBADF)),
        };
        // (this isn't an error of the file)
        result.inspect_err(set_error).is_ok()
    }

    pub fn tell(&mut self) -> i64 {
        let result = match &mut self.source {
            Bytes::File(buffer) => buffer.tell(),
            Bytes::Memory { pos, put_back, .. } => return (*pos - put_back.len()) as i64,
            Bytes::Out(out) => return out.tell(),
            Bytes::Closed => {
                set_errno(EBADF);
                return -1;
            }
        };
        let pos = *result.as_ref().unwrap_or(&-1);
        self.check(result);
        pos
    }
}

impl Source for State {
    fn is_readable(&mut self) -> bool {
        self.access.read || self.check(Err::<(), _>(error_from(EBADF)))
    }

    fn take(&mut self, out: &mut Vec<u8>, max: usize, stop: Option<u8>) -> io::Result<bool> {
        let is_crlf = self.is_crlf();
        match &mut self.source {
            Bytes::File(buffer) => {
                if buffer.rest().is_empty() && !buffer.fill()? {
                    return Ok(false);
                }
                if is_crlf && buffer.rest() == b"\r" {
                    buffer.fill_after_rest()?;
                }
                let n = move_part(buffer.rest(), out, max, stop, is_crlf);
                buffer.advance(n);
            }
            Bytes::Memory { put_back, .. } if !put_back.is_empty() => out.extend(put_back.pop()),
            Bytes::Memory { text, pos, .. } => {
                let text = bytes_of(text)?;
                let rest = text.get(*pos..).unwrap_or_default();
                if rest.is_empty() {
                    return Ok(false);
                }
                *pos += move_part(rest, out, max, stop, is_crlf);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn unread(&mut self, byte: u8) -> bool {
        let is_line_end = byte == b'\n' && self.is_crlf();
        let result = match &mut self.source {
            Bytes::File(buffer) => {
                buffer.unread(byte).and_then(|()| if is_line_end { buffer.unread(b'\r') } else { Ok(()) })
            }
            Bytes::Memory { put_back, .. } => {
                put_back.push(byte);
                Ok(())
            }
            _ => Err(error_from(EBADF)),
        };
        self.check(result)
    }

    fn fail(&mut self, e: &io::Error) {
        set_error(e);
        self.error = errno(e);
    }

    fn look_at_return(&mut self) {
        if self.is_crlf()
            && let Bytes::File(buffer) = &mut self.source
            && buffer.rest() == b"\r"
        {
            self.is_return_lost = !matches!(buffer.fill_after_rest(), Ok(true));
        }
    }

    fn is_return_lost(&mut self) -> bool {
        std::mem::take(&mut self.is_return_lost)
    }

    fn forget_rest(&mut self) {
        if let Bytes::File(buffer) = &mut self.source {
            buffer.forget_rest();
        }
    }
}

/// Move the start of `rest` to `out`, see [`Source::take`]. Returns the number of bytes that were used.
pub(super) fn move_part(rest: &[u8], out: &mut Vec<u8>, max: usize, stop: Option<u8>, is_crlf: bool) -> usize {
    let part = &rest[..rest.len().min(max)];
    let is_cr = |b: u8| is_crlf && b == b'\r';
    let n = match part.iter().position(|&b| Some(b) == stop || is_cr(b)) {
        Some(0) if is_cr(part[0]) && rest.get(1) == Some(&b'\n') => {
            out.push(b'\n');
            return 2;
        }
        // (the carriage return must be the first one)
        Some(i) if i > 0 && is_cr(part[i]) => i,
        Some(i) => i + 1,
        None => part.len(),
    };
    out.extend_from_slice(&part[..n]);
    n
}

/// The value of a variable that is used as a file. It must not have characters that don't fit into bytes.
fn bytes_of(text: &ScalarRef) -> io::Result<PStr> {
    text.borrow().to_pstr().downgraded().ok_or_else(|| error_from(EINVAL))
}

impl Stream {
    /// A new stream takes the place of a standard one that has been closed.
    fn add(state: State, layers: Layers) -> Rc<Stream> {
        if let Some(free) = STANDARD.with(|s| s.iter().find(|s| s.is_closed()).cloned()) {
            free.state.replace(state);
            free.layers.replace(layers);
            return free;
        }
        let new = Rc::new(Stream { state: state.into(), number: None, layers: layers.into() });
        OTHERS.with_borrow_mut(|others| match others.iter_mut().find(|s| s.strong_count() == 0) {
            Some(free) => *free = Rc::downgrade(&new),
            None => others.push(Rc::downgrade(&new)),
        });
        new
    }

    pub fn open(file: Rc<Descriptor>, access: Access) -> Rc<Stream> {
        Stream::add(State::new(Bytes::File(Buffer::new(file, access.append)), access), Layers::of_file())
    }

    /// Use the value of a variable as a file.
    pub fn in_memory(text: ScalarRef, access: Access) -> Rc<Stream> {
        Stream::add(State::new(memory(text, access.append), access), Layers::new(&["scalar"]))
    }

    /// A stream for a file that ExifTool is writing.
    pub fn for_out(out: OutFile) -> Rc<Stream> {
        let access = Access { write: true, ..Access::default() };
        let state = RefCell::new(State::new(Bytes::Out(out), access));
        Rc::new(Stream { state, number: None, layers: Layers::new(&["unix", "perlio"]).into() })
    }

    /// Another stream for the same file (`>&`), or the same number of this file (`>&=`). A variable is copied in the first
    /// case.
    pub fn duplicate(&self, is_new: bool) -> io::Result<Rc<Stream>> {
        let s = self.state.borrow();
        let source = match &s.source {
            Bytes::File(buffer) => {
                let file = buffer.file();
                Bytes::File(buffer.duplicate(if is_new { file.duplicate()? } else { file.clone() }))
            }
            Bytes::Memory { text, is_append, .. } => {
                memory(if is_new { ScalarRef::new(super::var::Var::new(text.borrow().clone())) } else { text.clone() }, *is_append)
            }
            Bytes::Out(out) => Bytes::Out(out.clone()),
            Bytes::Closed => return Err(error_from(EBADF)),
        };
        let access = Access { append: false, ..s.access };
        let new = State { crlf: s.crlf, ..State::new(source, access) };
        drop(s);
        let layers = self.layers.borrow().duplicate();
        Ok(Stream::add(new, layers).at_start())
    }

    /// A stream for writing to the same file with a buffer of its own. Sockets have two of them, and terminals as well.
    pub fn for_writing(&self) -> io::Result<Rc<Stream>> {
        let file = self.file().ok_or_else(|| error_from(EBADF))?;
        let access = Access { write: true, is_new: true, ..Access::default() };
        let crlf = self.state.borrow().crlf;
        let layers = self.layers.borrow().duplicate();
        Ok(Stream::add(State { crlf, ..State::new(Bytes::File(Buffer::new(file, false)), access) }, layers).at_start())
    }

    /// Let the standard input or an output, which is still open, use the file of another stream from now on.
    pub fn use_file_of(&self, other: &Stream) -> io::Result<()> {
        self.flush();
        let file = other.file().ok_or_else(|| error_from(EBADF))?;
        let mut s = self.state.borrow_mut();
        if let Bytes::File(buffer) = &mut s.source {
            buffer.file().replace(&file)?;
            buffer.restart();
        }
        s.error = 0;
        Ok(())
    }

    /// The number of this stream if it is the standard input or an output, or has taken the place of one.
    pub fn standard_number(&self) -> Option<usize> {
        self.number
    }

    fn file(&self) -> Option<Rc<Descriptor>> {
        match &self.state.borrow().source {
            Bytes::File(buffer) => Some(buffer.file().clone()),
            _ => None,
        }
    }

    pub fn is_closed(&self) -> bool {
        matches!(&self.state.borrow().source, Bytes::Closed)
    }

    pub fn is_in_memory(&self) -> bool {
        matches!(&self.state.borrow().source, Bytes::Memory { .. })
    }

    /// The file that ExifTool is writing.
    pub fn out(&self) -> Option<OutFile> {
        match &self.state.borrow().source {
            Bytes::Out(out) => Some(out.clone()),
            _ => None,
        }
    }

    /// `fileno`, which is -1 if this isn't a file of the system
    pub fn number(&self) -> i32 {
        self.file().map_or(-1, |f| f.number())
    }

    /// Does the system tell that this stream is a file of its own (0 to 2) that programs can use?
    pub fn is_standard(&self) -> bool {
        (0..=LAST_STANDARD).contains(&self.number())
    }

    pub fn is_terminal(&self) -> bool {
        self.file().is_some_and(|f| f.is_terminal())
    }

    /// Do something with the file of the system.
    pub fn with_file<T>(&self, f: impl FnOnce(&File) -> io::Result<T>) -> io::Result<T> {
        self.file().ok_or_else(|| error_from(EBADF))?.with_file(f)
    }

    // ---- errors --------------------------------------------------------------------------------------

    /// The number of the error that makes `print` and `close` fail, or 0
    pub fn error(&self) -> i32 {
        if self.is_closed() { EBADF } else { self.state.borrow().error }
    }

    pub fn set_error(&self, n: i32) {
        self.state.borrow_mut().error = n;
    }

    /// Forget an error, and that the end of the file has been reached.
    pub fn clear_error(&self) {
        let mut s = self.state.borrow_mut();
        s.error = 0;
        if let Bytes::File(buffer) = &mut s.source {
            buffer.forget_end();
        }
    }

    // ---- reading -------------------------------------------------------------------------------------

    /// The start of the buffer from which the file is read, for `-T`.
    pub fn start_of_buffer(&self, n: usize) -> PStr {
        match &self.state.borrow().source {
            Bytes::File(buffer) => PStr::from(buffer.contents()).slice(..n),
            _ => PStr::EMPTY,
        }
    }

    /// Read from the file without the buffer.
    pub fn read_directly(&self, n: usize) -> io::Result<Vec<u8>> {
        self.file().ok_or_else(|| error_from(EBADF))?.read_directly(n)
    }

    // ---- writing -------------------------------------------------------------------------------------

    /// Write to the file without the buffer. Returns the number of bytes.
    pub fn write_directly(&self, data: &[u8]) -> io::Result<usize> {
        self.file().ok_or_else(|| error_from(EBADF))?.write(data)
    }

    /// Should "\r\n" at the ends of lines look like "\n"? This is for the layers that work with bytes.
    pub(super) fn set_bytes_crlf(&self, crlf: bool) {
        let mut s = self.state.borrow_mut();
        match &s.source {
            Bytes::Out(out) => out.set_crlf(crlf),
            _ => s.crlf = Some(crlf),
        }
    }

    // ---- the end -------------------------------------------------------------------------------------

    /// The program at the other end of a pipe.
    pub fn take_child(&self) -> Option<Process> {
        self.file()?.take_child()
    }

    /// Will the file be closed together with this stream?
    pub fn is_only_user(&self) -> bool {
        matches!(&self.state.borrow().source, Bytes::File(buffer) if Rc::strong_count(buffer.file()) == 1)
    }

    /// An encoding can't write the rest if this isn't a complete character. Perl closes the file, but dies before it has done
    /// the same with the handle. So this happens again whenever the handle is closed. Returns true if this is the case.
    pub fn is_left_incomplete(&self) -> bool {
        if !self.layers.borrow().is_incomplete() {
            return false;
        }
        self.flush();
        let is_incomplete = self.layers.borrow().is_incomplete();
        if is_incomplete {
            self.release();
            interp::die_for_file("Close with partial character");
        }
        is_incomplete
    }

    /// Close the file, if this is the last stream for it. Returns false if this or writing the rest fails.
    pub fn close(&self) -> bool {
        let is_flushed = self.converters().is_none() || self.flush();
        match self.take_source() {
            Bytes::File(buffer) => buffer.close().inspect_err(set_error).is_ok() && is_flushed,
            Bytes::Closed => {
                set_errno(EBADF);
                false
            }
            _ => is_flushed,
        }
    }

    /// Stop using a file without closing it.
    pub fn release(&self) {
        drop(self.take_source());
    }

    fn take_source(&self) -> Bytes {
        let mut s = self.state.borrow_mut();
        s.access = Access::default();
        std::mem::replace(&mut s.source, Bytes::Closed)
    }
}

/// Reads from a stream like from other files of Rust.
pub struct Reader(pub Rc<Stream>);

impl io::Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let data = self.0.read(buf.len());
        let error = self.0.error();
        if data.is_empty() && error != 0 {
            return Err(error_from(error));
        }
        buf[..data.len()].copy_from_slice(&data);
        Ok(data.len())
    }
}

/// Use the value of a variable as a file.
fn memory(text: ScalarRef, is_append: bool) -> Bytes {
    let pos = if is_append { text.borrow().to_pstr().len() } else { 0 };
    Bytes::Memory { text, pos, is_append, put_back: Vec::new() }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// They belong to the whole program. (Handles and streams are dropped in the opposite order of their first use.)
    #[test]
    fn standard_files_stay_open_when_a_thread_ends() {
        let start_with_streams = || _ = standard(0).number();
        let start_with_handles = || _ = crate::perl::symtab::glob(b"main::STDOUT").io();
        for first in [start_with_streams, start_with_handles] {
            let use_them = move || {
                first();
                OutFile::stdout().flush();
                OutFile::stderr().flush();
            };
            std::thread::spawn(use_them).join().unwrap();
        }
        for number in 0..3 {
            // SAFETY: this only asks for a flag
            assert!(unsafe { libc::fcntl(number, libc::F_GETFD) } >= 0, "{number}");
        }
    }
}
