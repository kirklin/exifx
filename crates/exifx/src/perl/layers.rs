// SPDX-License-Identifier: GPL-3.0-or-later
//! The layers of files (`:crlf:encoding(UTF-8)`), which convert what is read and written.
//!
//! A [`Stream`] does itself what the layers for bytes do. The encodings, and the layers that have been put on top of them,
//! are here. They work like those of Perl: each one has a buffer, which it fills from the layer below, or writes to that one
//! when it is full. So everything happens at the same moment as in Perl, such as warnings about characters that can't be
//! converted.

use super::interp;
use super::buffer::Buffer;
use super::io::{keep_errno, set_errno, ENOTTY};
use super::stream::{move_part, LineEnd, Source, Stream};
use super::symtab::is_windows;
use super::utf8::char_len;
use super::{PStr, Sv};
use crate::engine::files::{EBADF, EINVAL, ENOENT};
use crate::engine::out::with_crlf;
use crate::pcat;
use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;

/// The layers that exist without a module.
const KNOWN: [&str; 12] =
    ["unix", "perlio", "stdio", "crlf", "utf8", "bytes", "raw", "pop", "mmap", "scalar", "encoding", "via"];

/// The size of the buffer of an encoding, and of all other layers.
const SIZES: [usize; 2] = [1024, 8192];

/// The name of a layer, and its argument in parentheses, as they are given to `open` and `binmode`.
#[derive(Clone)]
pub struct Spec {
    pub name: &'static str,
    pub argument: Option<PStr>,
}

impl Spec {
    /// A layer without an argument.
    pub fn new(name: &'static str) -> Spec {
        Spec { name, argument: None }
    }
}

/// The layers in a text like ":raw :encoding(UTF-8)". Otherwise the error is a warning, and `$!` is set.
pub fn parse(text: &[u8]) -> Result<Vec<Spec>, PStr> {
    let mut specs = Vec::new();
    let mut rest = text;
    loop {
        let start = rest.iter().position(|c| *c != b':' && !is_space(*c)).unwrap_or(rest.len());
        rest = &rest[start..];
        let Some(&first) = rest.first() else { return Ok(specs) };
        if !is_word_start(first) {
            let quote = if first == b'\'' { "\"" } else { "'" };
            set_errno(EINVAL);
            let start = pcat!["Invalid separator character ", quote, [first], quote];
            return Err(pcat![start, " in PerlIO layer specification ", rest]);
        }
        let end = rest.iter().position(|c| !is_word(*c)).unwrap_or(rest.len());
        let name = &rest[..end];
        let mut argument = None;
        let all = rest;
        rest = &rest[end..];
        if let Some(inside) = rest.strip_prefix(b"(") {
            let Some(end) = closing_parenthesis(inside) else {
                return Err(pcat!["Argument list not closed for PerlIO layer \"", all, "\""]);
            };
            argument = Some(inside[..end].into());
            rest = &inside[end + 1..];
        }
        let Some(name) = KNOWN.into_iter().find(|known| name == known.as_bytes()) else {
            set_errno(ENOENT);
            return Err(pcat!["Unknown PerlIO layer \"", name, "\""]);
        };
        specs.push(Spec { name, argument });
    }
}

fn closing_parenthesis(text: &[u8]) -> Option<usize> {
    let mut open = 1;
    let mut i = 0;
    while let Some(c) = text.get(i) {
        match c {
            b'(' => open += 1,
            b')' => open -= 1,
            b'\\' => i += 1,
            _ => {}
        }
        if open == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The name of the layer that opens a file.
pub fn name_of_opener(specs: &[Spec]) -> &'static str {
    specs.last().map_or(if is_windows() { "crlf" } else { "perlio" }, |s| s.name)
}

/// Does a layer with this name exist?
pub fn is_known(name: &[u8]) -> bool {
    KNOWN.iter().any(|known| name == known.as_bytes())
}

fn is_space(c: u8) -> bool {
    c.is_ascii_whitespace() || c == 0x0b
}

fn is_word_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// An encoding of the module Encode.
pub struct Encoding {
    pub object: Sv,
    pub name: PStr,
    /// What to do with mistakes, for the functions of Encode
    pub check: Sv,
    /// Only whole lines can be converted.
    pub needs_lines: bool,
}

/// One layer of a stream.
pub struct Layer {
    name: &'static str,
    /// The strings are UTF-8, so Perl code gets and gives characters (`:utf8`).
    is_text: Cell<bool>,
    /// "\r\n" in the file is "\n" for the program.
    crlf: Cell<bool>,
    encoding: Option<Rc<Encoding>>,
    /// The buffer, unless this is a layer for bytes.
    text: RefCell<Text>,
}

#[derive(Default)]
struct Text {
    /// What has been read from the layer below, or what is to be written there.
    data: Vec<u8>,
    /// How much of it the reader has used.
    used: usize,
    is_writing: bool,
    /// Something has been read (`PERLIO_F_RDBUF`), so [`Stream::flush_layer`] gives back the rest and what hasn't been
    /// decoded.
    is_reading: bool,
    /// The position of the buffer in the layer below.
    start: i64,
    /// Bytes at the end that can't be decoded before the next ones are known.
    undecoded: Vec<u8>,
    /// See [`Source::look_at_return`].
    is_return_lost: bool,
}

impl Text {
    fn rest(&self) -> &[u8] {
        if self.is_writing { &[] } else { &self.data[self.used..] }
    }
}

impl Layer {
    fn new(name: &'static str) -> Layer {
        Layer { name, is_text: Cell::new(false), crlf: Cell::new(false), encoding: None, text: RefCell::default() }
    }

    fn size(&self) -> usize {
        SIZES[usize::from(self.encoding.is_none())]
    }

    /// Is there something to be written that hasn't been converted? After a flush, this can only be a part of a character.
    fn is_incomplete(&self) -> bool {
        self.text.try_borrow().is_ok_and(|t| t.is_writing && !t.data.is_empty())
    }
}

/// All layers of a stream, the lowest one first.
pub struct Layers {
    list: Vec<Rc<Layer>>,
    /// How many of them work with bytes. The others start with an encoding.
    bytes: usize,
    /// Which of these have something in their buffers that has been read. (This is only for [`Stream::describe_layers`].)
    filled: Cell<(usize, usize)>,
}

/// Some of the layers above those for bytes: the last one is used, and it uses the others. If there are none, this is the
/// file itself.
type Stack<'a> = &'a [Rc<Layer>];

impl Layers {
    pub fn new(names: &[&'static str]) -> Layers {
        let list = names.iter().map(|name| Rc::new(Layer::new(name))).collect();
        Layers { list, bytes: names.len(), filled: Cell::default() }
    }

    /// Those of a file: a buffer for what the system does. On Windows, it also converts the ends of lines.
    pub fn of_file() -> Layers {
        if !is_windows() {
            return Layers::new(&["unix", "perlio"]);
        }
        let layers = Layers::new(&["unix", "crlf"]);
        layers.list[1].crlf.set(true);
        layers
    }

    /// The same layers for another stream. Nothing has been read or written there.
    pub fn duplicate(&self) -> Layers {
        let copy = |l: &Rc<Layer>| {
            let new = Layer { is_text: l.is_text.clone(), crlf: l.crlf.clone(), encoding: l.encoding.clone(), ..Layer::new(l.name) };
            Rc::new(new)
        };
        Layers { list: self.list.iter().map(copy).collect(), bytes: self.bytes, filled: Cell::default() }
    }

    /// Perl says yes as well if there is no layer at all.
    pub fn is_text(&self) -> bool {
        self.list.last().is_none_or(|l| l.is_text.get())
    }

    /// Is there something that hasn't been converted yet?
    pub fn is_incomplete(&self) -> bool {
        self.list[self.bytes..].iter().any(|l| l.is_incomplete())
    }

    /// Forget what is in the buffers.
    pub fn forget(&self) {
        self.list.iter().for_each(|l| _ = l.text.take());
    }

    /// Something has been read from the layers for bytes, or this is the end of the file.
    fn have_read(&self, has_more: bool) {
        self.filled.set((0, if has_more { self.bytes } else { 0 }));
    }
}

/// What `PerlIO::get_layers` tells about a layer.
pub struct Description {
    pub name: &'static str,
    pub argument: Option<PStr>,
    /// Its strings are characters.
    pub is_text: bool,
    /// The flags with the numbers that they have in Perl.
    pub flags: i64,
}

impl Stream {
    /// The layers above those for bytes, or `None` if there are only bytes.
    pub(super) fn converters(&self) -> Option<Vec<Rc<Layer>>> {
        let layers = self.layers.borrow();
        (layers.bytes < layers.list.len()).then(|| layers.list[layers.bytes..].to_vec())
    }

    /// Read and write bytes as they are, without other layers.
    pub fn set_binary(&self) {
        self.add_layers(&[Spec::new("raw")], false);
    }

    /// All layers, the lowest one first.
    pub fn describe_layers(&self) -> Vec<Description> {
        const CAN_WRITE: i64 = 0x200;
        const CAN_READ: i64 = 0x400;
        const TRUNCATE: i64 = 0x1000;
        const APPEND: i64 = 0x2000;
        const CRLF: i64 = 0x4000;
        const UTF8: i64 = 0x8000;
        const UNBUFFERED: i64 = 0x1_0000;
        const WRITING: i64 = 0x2_0000;
        const READING: i64 = 0x4_0000;
        const OPEN: i64 = 0x20_0000;
        const HAS_BUFFER: i64 = 0x40_0000;
        let has = |is_set: bool, flag: i64| if is_set { flag } else { 0 };
        let (layers, state) = (self.layers.borrow(), self.state.borrow());
        let a = state.access();
        let access = has(a.write, CAN_WRITE) | has(a.read, CAN_READ) | has(a.is_new, TRUNCATE) | has(a.append, APPEND);
        let (first, end) = layers.filled.get();
        layers.list.iter().enumerate().map(|(i, l)| {
            let (is_reading, is_writing) = if i < layers.bytes {
                let is_writing = i + 1 == layers.bytes && state.buffer().is_some_and(Buffer::is_writing);
                (first <= i && i < end, is_writing)
            } else {
                let text = l.text.borrow();
                (text.is_reading, text.is_writing)
            };
            let own = match l.name {
                "unix" => OPEN,
                "stdio" => 0,
                "scalar" => OPEN | HAS_BUFFER,
                _ => HAS_BUFFER | has(is_reading, READING) | has(is_writing, WRITING),
            };
            let own = own | has(l.name == "perlio" && self.standard_number() == Some(2), UNBUFFERED);
            Description {
                name: l.name,
                argument: l.encoding.as_ref().map(|e| e.name.clone()),
                is_text: l.is_text.get(),
                flags: access | own | has(l.crlf.get(), CRLF) | has(l.is_text.get(), UTF8),
            }
        }).collect()
    }

    /// The layers have been copied from another stream: they start where this one is.
    pub(super) fn at_start(self: Rc<Stream>) -> Rc<Stream> {
        let stack = self.converters().unwrap_or_default();
        for (i, layer) in stack.iter().enumerate().filter(|(_, l)| l.encoding.is_none()) {
            let start = keep_errno(|| self.tell_in(&stack[..i]));
            layer.text.borrow_mut().start = start;
        }
        self
    }

    // ---- changing layers -----------------------------------------------------------------------------

    /// Add layers. `is_new` is for a file that is being opened with them. Returns false if this isn't possible.
    pub fn add_layers(&self, specs: &[Spec], is_new: bool) -> bool {
        // (these open the file themselves, without the layers before them)
        let is_lowest = |s: &Spec| matches!(s.name, "unix" | "stdio");
        let start = if is_new { specs.iter().rposition(is_lowest) } else { None };
        if let Some(i) = start {
            self.layers.replace(Layers::new(&[specs[i].name]));
        }
        let is_done = specs[start.map_or(0, |i| i + 1)..].iter().all(|spec| self.add_layer(spec));
        // the layers that this stream deals with itself (some use the file directly, whatever is below them)
        let mut layers = self.layers.borrow_mut();
        let can_write = self.state.borrow().access().write;
        let list = &layers.list;
        let first = list.iter().rposition(|l| l.name == "unix" || l.name == "mmap" && !can_write).unwrap_or(0);
        let is_other = |i: &usize| list[*i].encoding.is_some() || *i > first && list[i - 1].crlf.get();
        let end = (first..list.len()).find(is_other).unwrap_or(list.len());
        let crlf = list[first..end].iter().any(|l| l.crlf.get());
        let is_empty = list.is_empty();
        layers.bytes = end;
        drop(layers);
        if !specs.is_empty() {
            self.set_bytes_crlf(crlf);
        }
        if is_empty {
            self.release();
            set_errno(EBADF);
        }
        is_done
    }

    fn add_layer(&self, spec: &Spec) -> bool {
        let Some(top) = self.layers.borrow().list.last().cloned() else { return false };
        let mut new = Layer::new(spec.name);
        match spec.name {
            "utf8" | "bytes" => {
                top.is_text.set(spec.name == "utf8");
                return true;
            }
            "raw" => {
                self.flush();
                self.layers.borrow_mut().list.retain(|l| {
                    l.is_text.set(false);
                    l.crlf.set(false);
                    l.encoding.is_none() && (is_windows() || l.name != "crlf")
                });
                return true;
            }
            "pop" => {
                self.flush();
                self.layers.borrow_mut().list.pop();
                return true;
            }
            "stdio" => {
                set_errno(EINVAL);
                return false;
            }
            // (nobody uses these with a name)
            "scalar" | "via" => return true,
            "unix" | "mmap" => _ = self.flush(),
            "encoding" => {
                let Some(encoding) = interp::find_encoding(spec.argument.as_ref().unwrap_or(&PStr::EMPTY)) else { return false };
                new.encoding = Some(Rc::new(encoding));
                new.is_text.set(true);
            }
            "crlf" => {
                let list = &self.layers.borrow().list;
                let is_same = top.name == "crlf";
                let below = if is_same { list.iter().rev().nth(1) } else { Some(&top) };
                let is_text = below.is_some_and(|l| l.is_text.get());
                if is_same {
                    top.crlf.set(true);
                    top.is_text.set(is_text || top.is_text.get());
                    return true;
                }
                new.is_text.set(is_text);
                new.crlf.set(true);
            }
            _ => {}
        }
        if spec.name != "unix" && self.number() >= 0 && !self.is_terminal() {
            set_errno(ENOTTY);
        }
        new.text.get_mut().start = keep_errno(|| self.tell());
        self.layers.borrow_mut().list.push(Rc::new(new));
        true
    }

    // ---- reading -------------------------------------------------------------------------------------

    /// See [`Source::take`].
    fn take_from(&self, stack: Stack, out: &mut Vec<u8>, max: usize, stop: Option<u8>) -> io::Result<bool> {
        let Some((top, below)) = stack.split_last() else {
            let result = self.state.borrow_mut().take(out, max, stop);
            self.layers.borrow().have_read(matches!(result, Ok(true)));
            return result;
        };
        if top.text.borrow().rest().is_empty() && !self.fill(top, below)? {
            return Ok(false);
        }
        if top.crlf.get() && top.text.borrow().rest() == b"\r" {
            // (this depends on what follows)
            let mut next = Vec::new();
            self.take_block(below, &mut next, top.size())?;
            top.text.borrow_mut().data.extend(next);
        }
        let mut text = top.text.borrow_mut();
        let n = move_part(text.rest(), out, max, stop, top.crlf.get());
        text.used += n;
        text.is_reading = true;
        Ok(true)
    }

    /// Take what a layer has in its buffer, or the next block. A layer for the ends of lines gives only one of them.
    fn take_block(&self, stack: Stack, out: &mut Vec<u8>, max: usize) -> io::Result<()> {
        let is_crlf = stack.last().map_or_else(|| self.state.borrow().is_crlf(), |top| top.crlf.get());
        let start = out.len();
        self.take_from(stack, out, max, None)?;
        while is_crlf && !out.ends_with(b"\n") && out.len() - start < max && self.has_rest(stack) {
            self.take_from(stack, out, max - (out.len() - start), None)?;
        }
        Ok(())
    }

    /// See [`Source::look_at_return`].
    fn look_at_return(&self, stack: Stack) {
        let Some((top, below)) = stack.split_last() else { return self.state.borrow_mut().look_at_return() };
        if !top.crlf.get() || top.text.borrow().rest() != b"\r" {
            return;
        }
        let mut next = Vec::new();
        // (reading again gives the same error)
        let _ = self.take_block(below, &mut next, top.size());
        let text = &mut *top.text.borrow_mut();
        text.is_reading = !next.is_empty();
        text.is_return_lost = next.is_empty();
        text.data.extend(next);
    }

    fn has_rest(&self, stack: Stack) -> bool {
        stack.last().map_or_else(|| self.state.borrow().has_rest(), |top| !top.text.borrow().rest().is_empty())
    }

    /// Fill the buffer of a layer after everything in it has been used. Returns false at the end.
    fn fill(&self, top: &Layer, below: Stack) -> io::Result<bool> {
        self.flush_layer(top, below);
        let Some(encoding) = &top.encoding else {
            let mut data = Vec::new();
            self.take_block(below, &mut data, top.size())?;
            let has_data = !data.is_empty();
            let mut text = top.text.borrow_mut();
            (text.data, text.is_reading) = (data, has_data);
            return Ok(has_data);
        };
        let mut data = std::mem::take(&mut top.text.borrow_mut().undecoded);
        loop {
            let old = data.len();
            if encoding.needs_lines {
                while self.take_from(below, &mut data, usize::MAX, Some(b'\n'))? && !data.ends_with(b"\n") {}
            } else {
                self.take_block(below, &mut data, top.size().saturating_sub(old).max(1))?;
            }
            let is_end = data.len() == old;
            let new = if is_end && !(encoding.needs_lines && old > 0) { None } else { interp::convert(encoding, "decode", &mut data) };
            let has_text = new.as_ref().is_some_and(|new| !new.is_empty());
            if has_text || is_end || new.is_none() {
                let mut text = top.text.borrow_mut();
                (text.data, text.is_reading) = (new.unwrap_or_default(), has_text);
                text.undecoded = data;
                return Ok(has_text);
            }
        }
    }

    /// Put bytes back, so that they are the next ones.
    fn unread_to(&self, stack: Stack, data: &[u8]) -> bool {
        let Some((top, below)) = stack.split_last() else {
            let mut state = self.state.borrow_mut();
            return data.iter().rev().all(|byte| state.unread(*byte));
        };
        if top.text.borrow().is_writing {
            self.flush_layer(top, below);
        }
        let text = &mut *top.text.borrow_mut();
        let at = text.used.saturating_sub(data.len());
        text.start -= (data.len() - (text.used - at)) as i64;
        text.data.splice(at..text.used, data.iter().copied());
        text.used = at;
        true
    }

    // ---- writing -------------------------------------------------------------------------------------

    fn write_to(&self, stack: Stack, data: &[u8]) -> bool {
        let Some((top, below)) = stack.split_last() else { return self.state.borrow_mut().write(data) };
        if !top.text.borrow().is_writing {
            self.flush_layer(top, below);
        }
        let data = if top.crlf.get() { with_crlf(data) } else { data.into() };
        let needs_lines = top.encoding.as_ref().is_some_and(|e| e.needs_lines);
        if !needs_lines && self.is_terminal() {
            // (somebody wants to see complete lines at once)
            let (lines, rest) = data.split_at(data.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1));
            let is_written = lines.is_empty() || self.add_to_layer(top, below, lines) && self.flush_layer(top, below);
            return self.add_to_layer(top, below, rest) && is_written;
        }
        if !needs_lines {
            return self.add_to_layer(top, below, &data);
        }
        data.split_inclusive(|b| *b == b'\n').all(|line| {
            self.add_to_layer(top, below, line) && (!line.ends_with(b"\n") || self.flush_layer(top, below))
        })
    }

    /// Add data to the buffer of a layer, which is written each time when it is full.
    fn add_to_layer(&self, top: &Layer, below: Stack, mut data: &[u8]) -> bool {
        let mut is_written = true;
        while !data.is_empty() {
            let mut text = top.text.borrow_mut();
            let room = top.size().saturating_sub(text.data.len()).max(1);
            let (now, rest) = data.split_at(room.min(data.len()));
            text.data.extend_from_slice(now);
            text.is_writing = true;
            let is_full = text.data.len() >= top.size();
            drop(text);
            data = rest;
            is_written &= !is_full || self.flush_layer(top, below);
        }
        is_written
    }

    /// Write the buffer of a layer to the one below, or give back what has been read from there and not used.
    fn flush_layer(&self, top: &Layer, below: Stack) -> bool {
        let mut text = top.text.take();
        let mut new = Text { start: text.start, ..Text::default() };
        let mut is_done = true;
        match &top.encoding {
            None if text.is_writing => {
                is_done = self.write_to(below, &text.data);
                new.start += text.data.len() as i64;
                is_done &= self.flush_stack(below);
            }
            None => {
                new.start += text.used as i64;
                if text.used < text.data.len() {
                    if !self.seek_in(below, new.start, 0) {
                        // (nothing is lost if this isn't possible)
                        top.text.replace(text);
                        return true;
                    }
                    new.start = self.tell_in(below);
                }
                is_done = self.flush_stack(below);
            }
            Some(encoding) if text.is_writing => {
                if let Some(bytes) = interp::convert(encoding, "encode", &mut text.data) {
                    is_done = self.write_to(below, &bytes);
                    is_done &= self.flush_stack(below);
                    // (this may be the start of a character)
                    new.is_writing = !text.data.is_empty();
                    new.data = text.data;
                }
            }
            Some(_) if !text.is_reading => new.undecoded = text.undecoded,
            Some(encoding) => {
                if !text.undecoded.is_empty() {
                    is_done = self.unread_to(below, &text.undecoded);
                }
                let mut rest = text.data.split_off(text.used);
                if !rest.is_empty() {
                    let bytes = interp::convert(encoding, "encode", &mut rest);
                    is_done &= bytes.is_some_and(|bytes| self.unread_to(below, &bytes));
                }
            }
        }
        top.text.replace(new);
        is_done
    }

    fn flush_stack(&self, stack: Stack) -> bool {
        match stack.split_last() {
            Some((top, below)) => self.flush_layer(top, below),
            None => {
                self.layers.borrow().have_read(false);
                self.state.borrow_mut().flush()
            }
        }
    }

    // ---- positions -----------------------------------------------------------------------------------

    fn seek_in(&self, stack: Stack, pos: i64, whence: i64) -> bool {
        let Some((top, below)) = stack.split_last() else {
            self.layers.borrow().have_read(false);
            return self.state.borrow_mut().seek(pos, whence);
        };
        let is_done = self.flush_layer(top, below) && self.seek_in(below, pos, whence);
        let start = self.tell_in(below);
        top.text.borrow_mut().start = start;
        is_done
    }

    fn tell_in(&self, stack: Stack) -> i64 {
        let Some((top, below)) = stack.split_last() else { return self.state.borrow_mut().tell() };
        if top.encoding.is_some() {
            // (only this shows how many bytes the characters have)
            self.flush_layer(top, below);
            if top.is_incomplete() {
                interp::die_for_file("Cannot tell at partial character");
                return -1;
            }
            return self.tell_in(below);
        }
        let text = top.text.borrow();
        text.start + if text.is_writing { text.data.len() } else { text.used } as i64
    }

    // ---- the whole stream ----------------------------------------------------------------------------

    /// Do the strings of this stream consist of characters? Then they are in UTF-8.
    pub fn is_text(&self) -> bool {
        self.layers.borrow().is_text()
    }

    pub fn flush(&self) -> bool {
        self.flush_stack(&self.converters().unwrap_or_default())
    }

    pub fn seek(&self, pos: i64, whence: i64) -> bool {
        self.seek_in(&self.converters().unwrap_or_default(), pos, whence)
    }

    pub fn tell(&self) -> i64 {
        self.tell_in(&self.converters().unwrap_or_default())
    }

    /// Returns false if there was an error, now or before.
    pub fn write(&self, data: &[u8]) -> bool {
        let is_written = match self.converters() {
            Some(stack) => self.state.borrow().access().write && self.write_to(&stack, data),
            None => self.state.borrow_mut().write(data),
        };
        is_written && self.error() == 0
    }

    /// Read so many bytes, or less if this is the end of the file.
    pub fn read(&self, n: usize) -> Vec<u8> {
        match self.converters() {
            Some(stack) => Top { stream: self, stack: &stack }.read(n),
            None => {
                let data = self.state.borrow_mut().read(n);
                self.layers.borrow().have_read(data.len() == n);
                data
            }
        }
    }

    /// Read a record that consists of so many characters. These are bytes if this isn't a text.
    pub fn read_record(&self, n: usize) -> Vec<u8> {
        let mut out = self.read(n);
        let (mut count, mut at) = (0, 0);
        while self.is_text() && !out.is_empty() {
            while at < out.len() && at + char_len(out[at]) <= out.len() {
                at += char_len(out[at]);
                count += 1;
            }
            if count >= n {
                break;
            }
            // (at least one byte for each character that is missing, and the rest of the last one)
            let rest = if at < out.len() { at + char_len(out[at]) - out.len() - 1 } else { 0 };
            let part = self.read(rest + n - count);
            if part.is_empty() {
                break;
            }
            out.extend(part);
        }
        out
    }

    /// The function `read`: read so many characters, and count them. Perl makes a mistake here if a character isn't complete at
    /// the end of the file, because it doesn't know then how many bytes are missing.
    pub fn read_characters(&self, n: usize) -> (Vec<u8>, usize) {
        let mut out = self.read(n);
        if !self.is_text() {
            let count = out.len();
            return (out, count);
        }
        let (mut wanted, mut at, mut count) = (n, 0, 0);
        // the length of the current character, and how much of it has been read, if this isn't its start
        let mut current = None;
        loop {
            let new = out.len() - at;
            let mut missing = None;
            while at < out.len() {
                let (len, before) = current.unwrap_or((char_len(out[at]), 0));
                if at + len > out.len() + before {
                    missing = Some(len - (out.len() - at));
                    current = Some((len, before + new));
                    break;
                }
                (at, count, current) = (at + len, count + 1, None);
            }
            wanted = match missing {
                Some(missing) => missing,
                None if count < n && new == wanted => n - count,
                None => return (out, count),
            };
            at = out.len();
            out.extend(self.read(wanted));
        }
    }

    /// Read a line. It is empty at the end of the file.
    pub fn read_line(&self, end: &LineEnd) -> Vec<u8> {
        match (end, self.converters()) {
            (LineEnd::Record(n), _) => self.read_record(*n),
            (_, Some(stack)) => {
                let line = Top { stream: self, stack: &stack }.read_line(end);
                if let Some(mut text) = stack.last().map(|top| top.text.borrow_mut()).filter(|text| !text.is_writing) {
                    // (Perl always sets this after a line, even at the end of the file)
                    text.is_reading = true;
                }
                line
            }
            (_, None) => {
                let line = self.state.borrow_mut().read_line(end);
                let layers = self.layers.borrow();
                let is_complete = matches!(end, LineEnd::Text(end) if line.ends_with(end));
                layers.filled.set((if is_complete { 0 } else { layers.bytes.saturating_sub(1) }, layers.bytes));
                line
            }
        }
    }

    /// `eof`. This doesn't change `$!`.
    pub fn at_end(&self) -> bool {
        keep_errno(|| {
            let stack = self.converters().unwrap_or_default();
            self.forget_lost(&stack);
            let is_end = match stack.split_last() {
                Some((top, below)) => {
                    top.text.borrow().rest().is_empty() && !self.fill(top, below).unwrap_or(false)
                }
                None => self.state.borrow_mut().at_end(),
            };
            if !is_end {
                self.look_at_return(&stack);
            }
            is_end
        })
    }

    /// Put bytes back, which will be the next ones.
    pub fn unread(&self, data: &[u8]) -> bool {
        let stack = self.converters().unwrap_or_default();
        self.forget_lost(&stack);
        self.unread_to(&stack, data)
    }

    /// Remove "\r" from the buffer if it is lost.
    fn forget_lost(&self, stack: Stack) {
        let forget = |source: &mut dyn Source| {
            if source.is_return_lost() {
                source.forget_rest();
            }
        };
        match stack {
            [] => forget(&mut *self.state.borrow_mut()),
            _ => forget(&mut Top { stream: self, stack }),
        }
    }
}

/// Reads what the highest layer gives.
struct Top<'a> {
    stream: &'a Stream,
    stack: Stack<'a>,
}

impl Source for Top<'_> {
    fn is_readable(&mut self) -> bool {
        self.stream.state.borrow_mut().is_readable()
    }

    fn take(&mut self, out: &mut Vec<u8>, max: usize, stop: Option<u8>) -> io::Result<bool> {
        self.stream.take_from(self.stack, out, max, stop)
    }

    fn unread(&mut self, byte: u8) -> bool {
        self.stream.unread_to(self.stack, &[byte])
    }

    fn fail(&mut self, e: &io::Error) {
        self.stream.state.borrow_mut().fail(e);
    }

    fn look_at_return(&mut self) {
        self.stream.look_at_return(self.stack);
    }

    fn is_return_lost(&mut self) -> bool {
        self.stack.last().is_some_and(|top| std::mem::take(&mut top.text.borrow_mut().is_return_lost))
    }

    fn forget_rest(&mut self) {
        if let Some(top) = self.stack.last() {
            let text = &mut *top.text.borrow_mut();
            text.data.truncate(text.used);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specifications() {
        let names = |text: &str| {
            let show = |s: &Spec| [s.name.as_bytes(), s.argument.as_deref().unwrap_or(b"-")].join(&b'=');
            parse(text.as_bytes()).map(|specs| specs.iter().map(show).collect::<Vec<_>>().join(&b' '))
        };
        assert_eq!(names(" :raw :encoding(a\\)(b)):utf8 ").unwrap(), b"raw=- encoding=a\\)(b) utf8=-");
        assert_eq!(names("").unwrap(), b"");
        assert_eq!(names(":nosuch").unwrap_err(), "Unknown PerlIO layer \"nosuch\"");
        let message = "Invalid separator character '1' in PerlIO layer specification 1:raw";
        assert_eq!(names(":crlf:1:raw").unwrap_err(), message);
        assert_eq!(names(":via(x").unwrap_err(), "Argument list not closed for PerlIO layer \"via(x\"");
    }
}
