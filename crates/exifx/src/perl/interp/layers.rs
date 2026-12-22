// SPDX-License-Identifier: GPL-3.0-or-later
//! File handles that read and write characters: the layers `:utf8` and `:encoding(...)`, and `use open`.

use super::{Interp, Want, R};
use crate::engine::files::{EINVAL, ENOENT};
use crate::pcat;
use crate::perl::ast::Print;
use crate::perl::io::{self, FileHandle};
use crate::perl::layers::{split_layers, Coding, Encoding};
use crate::perl::pstr::{index, Joined};
use crate::perl::symtab::{self, Glob};
use crate::perl::utf8::{self, char_len, is_noncharacter, MAX_UNICODE};
use crate::perl::warnings::{OPEN_INPUT, OPEN_OUTPUT};
use crate::perl::{ArrayRef, PStr, Sv};
use std::rc::Rc;

/// The layers that exist.
const LAYERS: &[&str] =
    &["unix", "perlio", "stdio", "crlf", "utf8", "bytes", "raw", "pop", "encoding", "scalar", "mmap"];

/// Is this the name of a layer?
pub(in crate::perl) fn is_layer(name: &str) -> bool {
    LAYERS.contains(&name)
}

impl Interp<'_> {
    /// `binmode($fh, $layers)`, or the layers in the mode of `open`. False if one of them doesn't exist.
    pub(super) fn set_layers(&mut self, h: &FileHandle, layers: &str) -> R<bool> {
        let layers = split_layers(layers);
        if !self.are_layers(&layers)? {
            return Ok(false);
        }
        // (what has been read and not been used is decoded again)
        self.give_back(h)?;
        for (name, arg) in layers {
            match (name, h.layers.coding()) {
                ("utf8", Coding::Bytes) => h.layers.set_coding(Coding::Utf8),
                ("bytes", _) => h.layers.set_coding(Coding::Bytes),
                ("pop", Coding::Bytes) => h.set_crlf(false),
                ("pop", _) => h.layers.set_coding(Coding::Bytes),
                ("raw" | "unix", _) => {
                    h.layers.set_coding(Coding::Bytes);
                    h.set_crlf(false);
                }
                ("crlf", Coding::Encoding(e)) => e.crlf.set(true),
                ("crlf", _) => h.set_crlf(true),
                ("encoding", _) => match self.encoding_layer(arg.unwrap_or(""))? {
                    Some(e) => h.layers.set_coding(Coding::Encoding(Rc::new(e))),
                    None => return Ok(false),
                },
                _ => {}
            }
        }
        h.show_layers();
        Ok(true)
    }

    /// Warn about the first name that isn't one of a layer.
    pub(super) fn are_layers(&mut self, layers: &[(&str, Option<&str>)]) -> R<bool> {
        match layers.iter().find(|(name, _)| !is_layer(name)) {
            Some((name, _)) if name.len() > 1 && name.contains('(') => {
                self.warn(format!("Argument list not closed for PerlIO layer \"{name}\"")).map(|()| false)
            }
            Some((name, _)) => {
                self.warn(format!("Unknown PerlIO layer \"{name}\""))?;
                // (Perl looks for a module with this name)
                io::set_errno(ENOENT);
                Ok(false)
            }
            None => Ok(true),
        }
    }

    /// The layers that `use open` has set for files that are read or written.
    pub(super) fn default_layers(&self, is_input: bool) -> Option<String> {
        let v = self.line.warnings.hint_value(if is_input { OPEN_INPUT } else { OPEN_OUTPUT })?;
        Some(v.to_text()).filter(|l| !l.is_empty())
    }

    fn encoding_layer(&mut self, name: &str) -> R<Option<Encoding>> {
        self.require(&"Encode.pm".into())?;
        self.require(&"PerlIO/encoding.pm".into())?;
        let find = symtab::glob(b"Encode::find_encoding").code();
        let object = self.call_code(&find, vec![name.into()], Want::Scalar)?.into_scalar();
        if !object.is_ref() {
            self.warn(format!("Cannot find encoding \"{name}\""))?;
            io::set_errno(EINVAL);
            return Ok(None);
        }
        let object = self.tied_scalar(&object, "renew", Vec::new())?;
        let name = self.tied_scalar(&object, "name", Vec::new())?.to_pstr();
        let needs_lines = self.tied_scalar(&object, "needs_lines", Vec::new())?.truthy();
        let check = symtab::glob(b"PerlIO::encoding::fallback").get();
        Ok(Some(Encoding { object, name, check, needs_lines, crlf: false.into() }))
    }

    // ---- reading -----------------------------------------------------------------------------------

    /// The next line of a file, or what `$/` says.
    pub(super) fn next_line(&mut self, g: &Rc<Glob>) -> R<Option<PStr>> {
        let Some(h) = io::stream(g).filter(|h| h.layers.are_used()) else {
            if matches!(symtab::glob(b"main::/").get(), Sv::Str(s) if s.is_utf8() && s.downgraded().is_none()) {
                return Err(self.die("Wide character in $/"));
            }
            return Ok(io::read_line(g));
        };
        io::set_last_read(g, &h);
        let line = match symtab::glob(b"main::/").get().defined() {
            Some(Sv::Ref(r)) => {
                let n = r.borrow().to_int().max(1) as usize;
                self.read_characters(&h, n)?.filter(|s| !s.is_empty())
            }
            None => {
                while self.fill(&h)? {}
                h.layers.take_text(|t| Some(t.len())).filter(|t| !t.is_empty()).map(PStr::from)
            }
            Some(separator) => {
                let separator = separator.to_pstr();
                let separator = if h.layers.is_text() { separator.upgraded() } else { separator };
                self.read_until(&h, &separator)?
            }
        };
        let Some(line) = line else { return Ok(None) };
        h.was_read.set(true);
        h.set_line(h.line() + 1);
        let line = line.with_utf8(h.layers.is_text());
        if let (Coding::Utf8, Some(bad)) = (h.layers.coding(), utf8::first_mistake(&line)) {
            self.warn(format!("utf8 \"\\x{bad:02X}\" does not map to Unicode"))?;
        }
        Ok(Some(line))
    }

    fn read_until(&mut self, h: &FileHandle, separator: &[u8]) -> R<Option<PStr>> {
        // an empty separator stands for empty lines between paragraphs
        let end = if separator.is_empty() { b"\n\n" } else { separator };
        let mut from = 0;
        loop {
            if separator.is_empty() && from == 0 {
                h.layers.take_text(|t| Some(t.iter().take_while(|c| **c == b'\n').count()));
            }
            let mut len = 0;
            let line = h.layers.take_text(|t| {
                len = t.len();
                index(t, end, from).map(|i| i + end.len())
            });
            if line.is_some() {
                return Ok(line.map(PStr::from));
            }
            from = len.saturating_sub(end.len() - 1);
            if !self.fill(h)? {
                return Ok(h.layers.take_text(|t| Some(t.len())).filter(|t| !t.is_empty()).map(PStr::from));
            }
        }
    }

    /// Read a number of characters. `None` if the file can't be read.
    pub(super) fn read_characters(&mut self, h: &FileHandle, n: usize) -> R<Option<PStr>> {
        if !h.layers.are_used() {
            return Ok(h.read(n));
        }
        let is_text = h.layers.is_text();
        let mut out = Vec::new();
        let mut missing = n;
        loop {
            // (the last character may be incomplete)
            let part = h.layers.take_text(|t| {
                let mut at = 0;
                while missing > 0 && at < t.len() {
                    let len = if is_text { char_len(t[at]).max(1) } else { 1 };
                    if at + len > t.len() {
                        break;
                    }
                    at += len;
                    missing -= 1;
                }
                Some(at)
            });
            out.extend(part.unwrap_or_default());
            if missing == 0 {
                break;
            }
            if !self.fill(h)? {
                out.extend(h.layers.take_text(|t| Some(t.len())).unwrap_or_default());
                break;
            }
        }
        Ok(Some(PStr::from(out).with_utf8(is_text)))
    }

    /// `eof`
    pub(super) fn at_end(&mut self, h: &FileHandle) -> R<bool> {
        if !h.layers.are_used() {
            return Ok(h.at_end());
        }
        Ok(!h.layers.has_text() && !self.fill(h)?)
    }

    /// Decode more of the file. Returns false at its end.
    fn fill(&mut self, h: &FileHandle) -> R<bool> {
        loop {
            let coding = h.layers.coding();
            let needs_lines = matches!(&coding, Coding::Encoding(e) if e.needs_lines);
            let new = h.read_some(needs_lines);
            let mut data = h.layers.take_rest();
            data.extend_from_slice(&new);
            if data.is_empty() {
                return Ok(false);
            }
            let text = match &coding {
                Coding::Bytes | Coding::Utf8 => PStr::from(data),
                Coding::Encoding(e) => {
                    let text = self.convert_layer(e, "decode", &mut data)?;
                    h.layers.set_rest(data);
                    if e.crlf.get() { crate::engine::out::without_crlf(text.into_vec()).into() } else { text }
                }
            };
            h.layers.add_text(&text);
            if !text.is_empty() {
                return Ok(true);
            }
            if new.is_empty() {
                return Ok(false);
            }
        }
    }

    /// Convert data with an encoding. What can't be converted yet is left in it. The result is in UTF-8 after decoding.
    fn convert_layer(&mut self, e: &Encoding, method: &str, data: &mut Vec<u8>) -> R<PStr> {
        let is_decoding = method == "decode";
        let source = PStr::from(std::mem::take(data)).with_utf8(!is_decoding);
        let code = self.tied_method(&e.object, method)?;
        // (the function changes its argument)
        let args = ArrayRef::default();
        args.borrow_mut().extend([e.object.clone(), source.into(), e.check.clone()]);
        let new = self.call_with(&code, args.clone(), Want::Scalar)?.into_scalar();
        let rest = args.borrow().get(1).map_or(PStr::EMPTY, |v| if v.is_undef() { PStr::EMPTY } else { v.to_pstr() });
        *data = rest.into_vec();
        let new = if new.is_undef() { PStr::EMPTY } else { new.to_pstr() };
        Ok(if is_decoding { new.upgraded() } else { new })
    }

    /// Encode the text that hasn't been used, so that it is the next part of the file again.
    fn give_back(&mut self, h: &FileHandle) -> R<()> {
        if !h.layers.are_used() {
            return Ok(());
        }
        let (mut text, rest) = h.layers.take_unread();
        let mut bytes = match h.layers.coding() {
            Coding::Encoding(e) if !text.is_empty() => {
                if e.crlf.get() {
                    text = crate::engine::out::with_crlf(&text).into_owned();
                }
                self.convert_layer(&e, "encode", &mut text)?.into_vec()
            }
            _ => text,
        };
        bytes.extend(rest);
        h.layers.set_rest(bytes);
        Ok(())
    }

    /// `tell`
    pub(super) fn tell(&mut self, h: &FileHandle) -> R<i64> {
        self.give_back(h)?;
        Ok(h.tell() - h.layers.rest_len() as i64)
    }

    /// `seek`
    pub(super) fn seek_to(&mut self, h: &FileHandle, pos: i64, whence: i64) -> R<bool> {
        self.give_back(h)?;
        let rest = h.layers.take_rest().len() as i64;
        Ok(h.seek(if whence == 1 { pos.saturating_sub(rest) } else { pos }, whence))
    }

    // ---- writing -----------------------------------------------------------------------------------

    /// The bytes that a file gets for a string. `op` is the name of the function.
    pub(super) fn encoded(&mut self, h: &FileHandle, data: &PStr, op: &str) -> R<PStr> {
        match h.layers.coding() {
            // (an encoding with a mark at the start doesn't write it alone)
            _ if data.is_empty() => Ok(PStr::EMPTY),
            Coding::Bytes if !data.is_utf8() => Ok(data.clone()),
            Coding::Bytes => {
                let (bytes, is_wide) = data.to_output();
                if is_wide {
                    self.warn(format!("Wide character in {op}"))?;
                }
                Ok(bytes.as_ref().into())
            }
            Coding::Utf8 => {
                self.check_characters(data, op)?;
                Ok(data.upgraded())
            }
            Coding::Encoding(e) => {
                let mut text = data.upgraded().into_vec();
                if e.crlf.get() {
                    text = crate::engine::out::with_crlf(&text).into_owned();
                }
                self.convert_layer(&e, "encode", &mut text)
            }
        }
    }

    /// `print` with strings of characters. Each item is encoded alone, because those with characters that don't fit
    /// into a byte are written as UTF-8 to a file of bytes, and the others as bytes.
    #[inline(never)]
    pub(super) fn print_characters(
        &mut self,
        p: &Print,
        to: Option<Rc<Glob>>,
        values: &[Sv],
        ends: &[Sv; 2],
        op: &str,
    ) -> R<Sv> {
        let is_text = to.as_ref().and_then(|g| io::stream(g)).is_none_or(|h| h.layers.is_text());
        let mut data = Joined::default();
        let mut add = |it: &mut Self, v: &Sv| -> R<()> {
            let s = if v.is_undef() { PStr::EMPTY } else { it.text(v)? };
            let (bytes, is_wide) = s.to_output();
            if is_text {
                data.push(&s);
            } else {
                if is_wide {
                    it.warn(format!("Wide character in {op}"))?;
                }
                data.push_bytes(&bytes);
            }
            Ok(())
        };
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                add(self, &ends[0])?;
            }
            if v.is_undef() {
                self.uninitialized_item(None, &p.args, i, op)?;
            }
            add(self, v)?;
        }
        if p.newline {
            add(self, &Sv::str("\n"))?;
        }
        add(self, &ends[1])?;
        self.write_to(to, &data.finish(), op)
    }

    /// Warn about characters that aren't meant for other programs.
    fn check_characters(&mut self, data: &PStr, op: &str) -> R<()> {
        if !data.is_utf8() || data.is_ascii() {
            return Ok(());
        }
        for c in data.chars() {
            if is_noncharacter(c) {
                self.warn(format!("Unicode non-character U+{c:04X} is not recommended for open interchange in {op}"))?;
            } else if (0xd800..0xe000).contains(&c) {
                self.warn(format!("Unicode surrogate U+{c:04X} is illegal in UTF-8"))?;
            } else if c > MAX_UNICODE {
                self.warn(format!("Code point 0x{c:X} is not Unicode, may not be portable in {op}"))?;
            }
        }
        Ok(())
    }

    /// Text that was read from a command, for the layers of `use open`.
    pub(super) fn text_of_command(&mut self, data: PStr) -> R<PStr> {
        let Some(layers) = self.default_layers(true) else { return Ok(data) };
        let Some(h) = FileHandle::open("<", &[Sv::new_ref(data.into())]) else { return Ok(PStr::EMPTY) };
        self.set_layers(&h, &layers)?;
        while self.fill(&h)? {}
        let text = h.layers.take_text(|t| Some(t.len())).unwrap_or_default();
        Ok(PStr::from(text).with_utf8(h.layers.is_text()))
    }
}

/// The names of the layers of a file (`PerlIO::get_layers`).
pub(in crate::perl) fn names_of_layers(h: &FileHandle) -> Vec<Sv> {
    let mut out: Vec<Sv> = vec!["unix".into()];
    if symtab::is_windows() {
        // (all files have this layer, even if it does nothing)
        out.push("crlf".into());
    } else {
        out.push("perlio".into());
        if h.is_crlf() {
            out.push("crlf".into());
        }
    }
    match h.layers.coding() {
        Coding::Bytes => {}
        Coding::Utf8 => out.push("utf8".into()),
        Coding::Encoding(e) => {
            out.push(pcat!["encoding(", e.name, ")"].into());
            out.push("utf8".into());
            if e.crlf.get() {
                out.extend(["crlf".into(), "utf8".into()]);
            }
        }
    }
    out
}
