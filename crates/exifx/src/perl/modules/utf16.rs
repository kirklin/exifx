// SPDX-License-Identifier: GPL-3.0-or-later
//! `Encode::Unicode`: UTF-16, UCS-2 and UTF-32. These are the functions that Perl has in C.

use super::encode::{bytes_of, Check, DIE_ON_ERR, LEAVE_SRC, REPLACEMENT, STOP_AT_PARTIAL};
use crate::perl::interp::{result, Interp, Out, R};
use crate::perl::utf8::{char_len, decode_char, is_noncharacter, malformed_messages, push_char, MAX_UNICODE};
use crate::perl::{PStr, Sv};

library! {
    "Encode::Unicode::decode" (Args "obj, str, check = 0") |it, a, _| decode(it, a);
    "Encode::Unicode::encode" (Args "obj, utf8, check = 0") |it, a, _| encode(it, a);
}

/// One of the encodings.
struct Form {
    name: String,
    /// Bytes for each number.
    size: usize,
    is_little: Option<bool>,
    /// There are no pairs of surrogates.
    is_ucs2: bool,
    /// The object belongs to one file. It remembers the order of the bytes.
    is_renewed: bool,
}

impl Form {
    fn of(object: &Sv) -> Form {
        let is_little = match &object.get("endian").to_pstr()[..] {
            b"v" | b"V" => Some(true),
            b"n" | b"N" => Some(false),
            _ => None,
        };
        Form {
            name: object.get("Name").to_text(),
            size: if object.get("size").to_int() == 4 { 4 } else { 2 },
            is_little,
            is_ucs2: object.get("ucs2").truthy(),
            is_renewed: object.get("renewed").truthy(),
        }
    }

    /// The number at a position, which is moved behind it.
    fn read(&self, data: &[u8], at: &mut usize) -> Option<u32> {
        let bytes = data.get(*at..*at + self.size)?;
        *at += self.size;
        let add = |n: u32, b: &u8| n << 8 | u32::from(*b);
        Some(if self.is_little == Some(true) { bytes.iter().rev().fold(0, add) } else { bytes.iter().fold(0, add) })
    }

    fn write(&self, out: &mut Vec<u8>, n: u32) {
        let bytes = n.to_be_bytes();
        let bytes = &bytes[4 - self.size..];
        if self.is_little == Some(true) { out.extend(bytes.iter().rev()) } else { out.extend(bytes) }
    }

    /// Find the order of the bytes. Without a mark at the start, the highest byte comes first.
    fn find_order(&mut self, data: &[u8], at: &mut usize) {
        let start = *at;
        let is_little = match self.read(data, at) {
            None => return,
            Some(0xfeff) => false,
            Some(0xfffe) if self.size == 2 => true,
            Some(0xfffe_0000) if self.size == 4 => true,
            Some(_) => {
                *at = start;
                false
            }
        };
        self.is_little = Some(is_little);
    }

    /// Remember the order of the bytes for the next part of a file.
    fn keep_order(&self, object: &Sv) {
        if let (true, Some(is_little), Sv::Hash(h)) = (self.is_renewed, self.is_little, object) {
            let order = match (self.size, is_little) {
                (4, false) => "N",
                (4, true) => "V",
                (_, false) => "n",
                (_, true) => "v",
            };
            h.borrow_mut().insert("endian".into(), order.into());
        }
    }
}

/// The text of Perl for characters that aren't allowed in files.
fn mistake(c: u64) -> Option<String> {
    Some(match c {
        0xd800..=0xdfff => format!("UTF-16 surrogate U+{c:04X}"),
        c if is_noncharacter(c) => {
            format!("Unicode non-character U+{c:04X} is not recommended for open interchange")
        }
        c if c <= MAX_UNICODE => return None,
        c if c <= 0x7fff_ffff => format!("Code point 0x{c:X} is not Unicode, may not be portable"),
        _ => format!("Code point 0x{c:X} is not Unicode, requires a Perl extension, and so is not portable"),
    })
}

fn decode(it: &mut Interp, a: &mut [Sv]) -> R<Out> {
    let mut form = Form::of(&a[0]);
    if a[1].is_undef() {
        return result::value(Sv::Undef);
    }
    let source = bytes_of(it, &a[1])?;
    let check = Check::new(it, a.get(2))?;
    let mut at = 0;
    if form.is_little.is_none() {
        form.find_order(&source, &mut at);
        form.keep_order(&a[0]);
    }
    let name = &form.name;
    let mut out = Vec::with_capacity(source.len());
    while let Some(first) = form.read(&source, &mut at) {
        let after = at;
        let c = match first {
            0xd800..0xe000 if form.is_ucs2 || form.size == 4 => Err(format!("{name}:no surrogates allowed {first:x}")),
            0xdc00..0xe000 => Err(format!("{name}:Malformed HI surrogate {first:x}")),
            0xd800..0xdc00 => match form.read(&source, &mut at) {
                Some(second @ 0xdc00..0xe000) => Ok(0x1_0000 + ((first - 0xd800) << 10) + (second - 0xdc00)),
                Some(_) => Err(format!("{name}:Malformed LO surrogate {first:x}")),
                None if check.has(STOP_AT_PARTIAL) => {
                    at -= form.size;
                    break;
                }
                None => Err(format!("{name}:Malformed HI surrogate {first:x}")),
            },
            _ => Ok(first),
        };
        let c = match c {
            Ok(c) if c & 0xfffe == 0xfffe || (0xfdd0..=0xfdef).contains(&c) => {
                Err(format!("{name}:Unicode character {c:x} is illegal"))
            }
            Ok(c) => mistake(c.into()).map_or(Ok(u64::from(c)), Err),
            Err(message) => {
                at = after;
                Err(message)
            }
        };
        let c = match c {
            Ok(c) => c,
            Err(message) => {
                check.report(it, message)?;
                REPLACEMENT
            }
        };
        push_char(&mut out, c);
    }
    if at < source.len() {
        check.report(it, format!("{name}:Partial character"))?;
    }
    if check.changes_source() {
        a[1] = source.slice(at..).into();
    }
    result::value(PStr::utf8(out))
}

fn encode(it: &mut Interp, a: &mut [Sv]) -> R<Out> {
    let mut form = Form::of(&a[0]);
    if a[1].is_undef() {
        return result::value(Sv::Undef);
    }
    let source = it.object_text(&a[1])?.upgraded();
    let check = Check::new(it, a.get(2))?;
    if check.changes_source() {
        a[1] = source.clone().into();
    }
    let mut out = Vec::with_capacity(source.len() * 2);
    if form.is_little.is_none() {
        form.is_little = Some(false);
        form.write(&mut out, 0xfeff);
        form.keep_order(&a[0]);
    }
    let mut at = 0;
    while at < source.len() && at + char_len(source[at]) <= source.len() {
        let (c, len) = decode_char(&source[at..]);
        let message = match c {
            Some(c) => mistake(c),
            None => malformed_messages(&source[at..]).into_iter().next(),
        };
        at += len;
        let c = c.unwrap_or(REPLACEMENT);
        let mut n = u32::try_from(c).unwrap_or(0);
        if let Some(message) = message {
            check.report(it, message)?;
            n = if form.is_ucs2 { 0 } else { REPLACEMENT as u32 };
        }
        match n {
            // (Perl knows only that something was wrong, and warns once more)
            n if form.is_ucs2 && (u64::from(n) != c || n > 0xffff) => {
                check.report(it, format!("{}:code point \"\\x{{{n:x}}}\" too high", form.name))?;
                form.write(&mut out, REPLACEMENT as u32);
            }
            0x1_0000.. if form.size == 2 => {
                form.write(&mut out, 0xd800 + ((n - 0x1_0000) >> 10));
                form.write(&mut out, 0xdc00 + (n & 0x3ff));
            }
            n => form.write(&mut out, n),
        }
    }
    if at < source.len() && check.has(DIE_ON_ERR | LEAVE_SRC) {
        let message = format!("{}:partial character is not allowed when CHECK = 0x{}", form.name, check.flags);
        return Err(it.error(message));
    }
    if check.changes_source() {
        a[1] = source.slice(at..).into();
    }
    result::value(PStr::from(out))
}
