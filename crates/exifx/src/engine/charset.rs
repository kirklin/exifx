// SPDX-License-Identifier: GPL-3.0-or-later
//! Converting text between character sets.

use super::{globals, ExifTool};
use super::binary::{byte_order, init_order, Order};
use crate::tables::charsets::{self, Charset, Width};
use crate::unicode::utf8;
use crate::value::{LookUp, Str};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;

/// Byte order of text with a fixed number of bytes for each character.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TextOrder {
    /// The current byte order.
    #[default]
    Current,
    Fixed(Order),
    /// 'Unknown': probably the current byte order, but check this.
    Unknown,
}

impl From<Order> for TextOrder {
    fn from(o: Order) -> TextOrder {
        TextOrder::Fixed(o)
    }
}

impl From<Option<Order>> for TextOrder {
    fn from(o: Option<Order>) -> TextOrder {
        o.map_or(TextOrder::Current, TextOrder::Fixed)
    }
}

impl TextOrder {
    fn get(self) -> Order {
        match self {
            TextOrder::Fixed(o) => o,
            _ => byte_order(),
        }
    }
}

/// The standard name of a character set.
pub fn charset_name(name: impl AsRef<[u8]>) -> Option<&'static str> {
    charsets::NAMES.look_up(&name.as_ref().to_ascii_lowercase()[..])
}

/// Conversion table of a character set. Characters that have the same code in Unicode
/// aren't in it.
#[derive(Default)]
struct Table {
    to_unicode: FxHashMap<u32, char>,
    from_unicode: FxHashMap<u32, u32>,
    /// Codes that stand for several characters.
    sequences: FxHashMap<u32, &'static str>,
    /// The first bytes of characters with two bytes.
    lead_bytes: FxHashSet<u32>,
}

impl Table {
    fn new(charset: &Charset) -> Table {
        let mut table = Table::default();
        for (first, chars) in charset.chars {
            for (code, c) in (u32::from(*first)..).zip(chars.chars()) {
                table.to_unicode.insert(code, c);
                table.from_unicode.insert(c.into(), code);
            }
        }
        table.sequences = charset.sequences.iter().map(|(code, chars)| (u32::from(*code), *chars)).collect();
        let codes = table.to_unicode.keys().chain(table.sequences.keys());
        table.lead_bytes = codes.map(|code| code >> 8).filter(|byte| *byte != 0).collect();
        table
    }

    /// The Unicode character for a code.
    fn char(&self, code: u32) -> Option<u32> {
        self.to_unicode.get(&code).map(|c| u32::from(*c))
    }

    /// Add the characters for a code. False if there are none.
    fn push(&self, code: u32, uni: &mut Vec<u32>) -> bool {
        if let Some(c) = self.char(code) {
            uni.push(c);
        } else if let Some(chars) = self.sequences.get(&code) {
            uni.extend(chars.chars().map(u32::from));
        } else {
            return false;
        }
        true
    }

    /// The table for a character set, unless it is Unicode.
    fn of(charset: &'static Charset) -> Option<Rc<Table>> {
        thread_local!(static TABLES: RefCell<FxHashMap<&'static str, Rc<Table>>> = RefCell::default());
        if charset.chars.is_empty() {
            return None;
        }
        TABLES.with_borrow_mut(|tables| {
            Some(tables.entry(charset.name).or_insert_with(|| Rc::new(Table::new(charset))).clone())
        })
    }
}

/// Integers of two bytes.
fn unpack16(val: &[u8], order: Order) -> Vec<u32> {
    let int = |b: &[u8; 2]| if order == Order::Big { u16::from_be_bytes(*b) } else { u16::from_le_bytes(*b) };
    val.as_chunks().0.iter().map(|b| int(b).into()).collect()
}

/// Integers of four bytes.
fn unpack32(val: &[u8], order: Order) -> Vec<u32> {
    let int = |b: &[u8; 4]| if order == Order::Big { u32::from_be_bytes(*b) } else { u32::from_le_bytes(*b) };
    val.as_chunks().0.iter().map(int).collect()
}

/// Unicode code points of a string. All character sets are accepted. A byte order mark overrides
/// the byte order and is removed. There are no warnings without the ExifTool object. Sets
/// the "WrongByteOrder" member if the order is unknown and the current order is wrong.
pub fn decompose(
    et: Option<&mut ExifTool>,
    val: &[u8],
    charset: &str,
    order: impl Into<TextOrder>,
) -> Vec<u32> {
    let Some(set) = charsets::find(charset) else { return val.iter().map(|b| u32::from(*b)).collect() };
    if set.is_utf8() {
        // convert ASCII and UTF8 (treat ASCII as UTF8)
        let (uni, bad) = decode_utf8(val);
        // (this replaces an earlier warning, and makes the conversion of a new value fail)
        globals::set_warning(if bad { malformed_warning(val) } else { None });
        // issue warning if we had errors
        if let Some(et) = et.filter(|et| bad && !et.flag("WarnBadUTF8")) {
            et.warn("Malformed UTF-8 character(s)");
            et.set("WarnBadUTF8", 1);
        }
        return uni;
    }
    let table = Table::of(set);
    match set.width {
        Width::One => {
            let to_unicode = |&b: &u8| table.as_ref().and_then(|t| t.char(b.into())).unwrap_or(b.into());
            val.iter().map(to_unicode).collect()
        }
        Width::Four => {
            // honour BOM if it exists
            let (order, val) = match val {
                [0, 0, 0xfe, 0xff, rest @ ..] => (Order::Big, rest),
                [0xff, 0xfe, 0, 0, rest @ ..] => (Order::Little, rest),
                _ => (order.into().get(), val),
            };
            unpack32(val, order)
        }
        Width::Two => {
            let (uni, wrong_order) = decompose16(val, order.into(), table.as_deref());
            if let Some(et) = et.filter(|_| wrong_order) {
                et.set("WrongByteOrder", 1);
            }
            if charset == "UTF16" { join_surrogates(uni) } else { uni }
        }
        Width::Variable => decompose_variable(val, &table.unwrap_or_default()),
    }
}

/// [`decompose`] for character sets with two bytes for each character. The second result is
/// true if the byte order was unknown, and isn't the current one.
fn decompose16(val: &[u8], order: TextOrder, conv: Option<&Table>) -> (Vec<u32>, bool) {
    let (order, val, unknown) = match val {
        [0xfe, 0xff, rest @ ..] => (Order::Big, rest, false),
        [0xff, 0xfe, rest @ ..] => (Order::Little, rest, false),
        _ => (order.get(), val, order == TextOrder::Unknown),
    };
    let uni = unpack16(val, order);
    let Some(conv) = conv else {
        // no translation necessary
        if unknown && is_swapped(&uni) {
            // we guessed wrong, so decode using the other byte order
            return (unpack16(val, order.reversed()), true);
        }
        return (uni, false);
    };
    // translate any characters found in the lookup, and count the others
    let translate = |mut uni: Vec<u32>| {
        let mut errors = 0;
        for c in &mut uni {
            match conv.char(*c) {
                Some(u) => *c = u,
                None => errors += 1,
            }
        }
        (uni, errors)
    };
    let (uni, errors) = translate(uni);
    // try the other byte order if we had any errors
    if unknown && errors > 0 {
        let (other, other_errors) = translate(unpack16(val, order.reversed()));
        // use this byte order if there are fewer errors
        if other_errors < errors {
            return (other, true);
        }
    }
    (uni, false)
}

/// Does it look like the bytes of these characters are in the wrong order?
fn is_swapped(uni: &[u32]) -> bool {
    let (mut hi, mut lo) = ([false; 256], [false; 256]);
    let (mut zero_hi, mut zero_lo) = (0, 0);
    for &c in uni {
        let (h, l) = ((c >> 8) as u8, c as u8);
        hi[usize::from(h)] = true;
        lo[usize::from(l)] = true;
        zero_hi += i64::from(h == 0);
        zero_lo += i64::from(l == 0);
    }
    // count the number of unique values in the hi and lo bytes
    let count = |seen: [bool; 256]| seen.iter().filter(|&&b| b).count();
    let (hi, lo) = (count(hi), count(lo));
    // the byte with the greater number of unique values should be
    // the low-order byte, otherwise the byte which is zero more
    // often is likely the high-order byte
    hi > lo || (hi == lo && zero_lo > zero_hi)
}

/// Handle surrogate pairs of UTF-16.
fn join_surrogates(uni: Vec<u32>) -> Vec<u32> {
    if !uni.iter().any(|c| c & 0xfc00 == 0xd800) {
        return uni;
    }
    let mut out = Vec::with_capacity(uni.len());
    let mut it = uni.into_iter().peekable();
    while let Some(c) = it.next() {
        let low = if c & 0xfc00 == 0xd800 { it.next_if(|n| n & 0xfc00 == 0xdc00) } else { None };
        out.push(low.map_or(c, |low| 0x10000 + ((c & 0x3ff) << 10) + (low & 0x3ff)));
    }
    out
}

/// [`decompose`] for characters of one or two bytes.
fn decompose_variable(val: &[u8], table: &Table) -> Vec<u32> {
    let mut uni = Vec::with_capacity(val.len());
    let mut bytes = val.iter().copied().map(u32::from).peekable();
    while let Some(ch) = bytes.next() {
        if table.lead_bytes.contains(&ch) {
            // handle 2-byte character codes
            match bytes.peek().filter(|second| table.push(ch << 8 | **second, &mut uni)) {
                Some(_) => _ = bytes.next(),
                None => uni.push('?'.into()), // encoding error
            }
        } else if !table.push(ch, &mut uni) {
            uni.push(ch); // pass straight through if no translation
        }
    }
    uni
}

/// The string in a character set for Unicode code points. It is truncated at a null character, except in
/// sets with more than one byte per character, and empty if the set isn't supported. The
/// default is the `Charset` option.
pub fn recompose(
    mut et: Option<&mut ExifTool>,
    chars: &[u32],
    charset: Option<&str>,
    order: impl Into<TextOrder>,
) -> Str {
    let default = et.as_ref().filter(|_| charset.is_none()).map(|et| et.options.charset.to_text());
    let charset = charset.or(default.as_deref()).unwrap_or("UTF8");
    let set = charsets::find(charset);
    if set.is_some_and(Charset::is_utf8) {
        // UTF8 (also treat ASCII as UTF8)
        let mut out = Vec::with_capacity(chars.len());
        // truncate at null terminator
        for &c in chars.iter().take_while(|&&c| c != 0) {
            push_utf8(&mut out, c);
        }
        return out.into();
    }
    if set.is_some_and(|set| set.decode_only) {
        if let Some(et) = et {
            et.warn(format!("Invalid destination charset {charset}"));
        }
        return Str::EMPTY;
    }
    let conv = set.and_then(Table::of);
    let conv = conv.as_deref();
    let from_unicode = |c: u32| conv.and_then(|t| t.from_unicode.get(&c).copied());
    if set.is_some_and(|set| set.width == Width::One) {
        let mut out = Vec::with_capacity(chars.len());
        // (truncate at null)
        for &c in chars.iter().take_while(|&&c| c != 0) {
            let byte = if c < 0x80 { Some(c) } else { from_unicode(c) };
            // our tables omit 1-byte characters with the same values as Unicode,
            // so pass them straight through after making sure there isn't a
            // different character with this byte value
            let same = c < 0x100 && !conv.is_some_and(|t| t.to_unicode.contains_key(&c));
            out.push(byte.or(same.then_some(c)).map_or(b'?', |b| b as u8));
        }
        // (warn also about characters after the null)
        let is_bad = |&c: &u32| {
            c >= 0x80
                && from_unicode(c).is_none()
                && (c >= 0x100 || conv.is_some_and(|t| t.to_unicode.contains_key(&c)))
        };
        if let Some(et) = et.as_mut().filter(|et| !et.flag("EncodingError") && chars.iter().any(is_bad)) {
            et.warn(format!("Some character(s) could not be encoded in {charset}"));
            et.set("EncodingError", 1);
        }
        return out.into();
    }
    // 2-byte and 4-byte fixed-width
    let big = order.into().get() == Order::Big;
    let mut out = Vec::with_capacity(chars.len() * 2);
    // convert if required
    for c in chars.iter().map(|&c| from_unicode(c).unwrap_or(c)) {
        if set.is_some_and(|set| set.width == Width::Four) {
            out.extend(if big { c.to_be_bytes() } else { c.to_le_bytes() });
            continue;
        }
        let mut push = |c: u32| {
            let c = c as u16;
            out.extend(if big { c.to_be_bytes() } else { c.to_le_bytes() });
        };
        // generate surrogate pairs of UTF-16
        if charset == "UTF16" && (0x10000..0x10ffff).contains(&c) {
            let t = c - 0x10000;
            push(0xd800 + (t >> 10));
            push(0xdc00 + (t & 0x3ff));
        } else {
            push(c);
        }
    }
    out.into()
}

/// Number of bytes for a character that starts with this byte in extended UTF-8, which has up to 13 bytes.
fn utf8_len(lead: u8) -> usize {
    match lead {
        0..=0x7f => 1,
        0xff => 13,
        _ => lead.leading_ones() as usize,
    }
}

/// The last warning about malformed UTF-8 when a string is decoded.
fn malformed_warning(val: &[u8]) -> Option<Str> {
    let (mut rest, mut last) = (val, None);
    while let Some(i) = utf8::find_malformed(rest) {
        last = utf8::malformed_messages(&rest[i..]).pop().or(last);
        rest = &rest[i + utf8::decode_char(&rest[i..]).1.max(1)..];
    }
    last.map(|m| format!("{m} in unpack at Image/ExifTool/Charset.pm line 174.\n").into())
}

/// The characters of UTF-8 text. The code is zero for anything that isn't valid; then the second result is true.
pub fn decode_utf8(val: &[u8]) -> (Vec<u32>, bool) {
    let mut out = Vec::with_capacity(val.len());
    let mut bad = false;
    let mut rest = val;
    while let Some((&lead, tail)) = rest.split_first() {
        let len = utf8_len(lead);
        if lead < 0x80 {
            out.push(lead.into());
            rest = tail;
            continue;
        }
        if lead < 0xc0 {
            // continuation byte without start
            out.push(0);
            bad = true;
            rest = tail;
            continue;
        }
        // (stop at the first byte that can't belong to this character)
        let n = tail.iter().take(len - 1).take_while(|&&b| b & 0xc0 == 0x80).count();
        let start = if len >= 7 { 0 } else { u64::from(lead) & (0x7f >> len) };
        let c = tail[..n].iter().fold(start, |c, b| (c << 6) | u64::from(b & 0x3f));
        // the shortest form is required
        if n + 1 == len && encoded_len(c) == len {
            // (such large numbers are never valid, but all sets with 2 bytes use the low bits)
            out.push(u32::try_from(c).unwrap_or(c as u32 | 1 << 31));
        } else {
            out.push(0);
            bad = true;
        }
        rest = &tail[n..];
    }
    (out, bad)
}

/// Number of bytes of a character in extended UTF-8.
fn encoded_len(c: u64) -> usize {
    match c {
        0..=0x7f => 1,
        0x80..=0x7ff => 2,
        0x800..=0xffff => 3,
        0x1_0000..=0x1f_ffff => 4,
        0x20_0000..=0x3ff_ffff => 5,
        0x400_0000..=0x7fff_ffff => 6,
        0x8000_0000..=0xf_ffff_ffff => 7,
        _ => 13,
    }
}

/// Append the UTF-8 encoding of any number.
pub fn push_utf8(out: &mut Vec<u8>, c: impl Into<u64>) {
    let c: u64 = c.into();
    let len = encoded_len(c);
    out.push(match len {
        1 => c as u8,
        2..=6 => !(0xffu8 >> len) | (c >> (6 * (len - 1))) as u8,
        7 => 0xfe,
        _ => 0xff,
    });
    // (there are more bytes than needed for numbers of 64 bits)
    out.extend((0..len - 1).rev().map(|i| 0x80 | c.checked_shr(6 * i as u32).unwrap_or(0) as u8 & 0x3f));
}

/// UTF-8 string from Unicode numbers of up to 21 bits.
pub fn pack_utf8(chars: &[u32]) -> Str {
    init_order();
    let mut out = Vec::with_capacity(chars.len());
    for &c in chars {
        // (more bits are discarded, but there are still 4 bytes)
        if c < 0x1_0000 {
            push_utf8(&mut out, c);
        } else {
            let cont = |shift: u32| 0x80 | (c >> shift) as u8 & 0x3f;
            out.extend([0xf0 | (c >> 18) as u8 & 0x07, cont(12), cont(6), cont(0)]);
        }
    }
    out.into()
}

/// Unicode numbers of UTF-8 text, with "?" for anything that isn't
/// valid.
pub fn unpack_utf8(val: &[u8]) -> Vec<u32> {
    init_order();
    let mut out = Vec::with_capacity(val.len());
    let mut rest = val;
    while let Some((&lead, tail)) = rest.split_first() {
        rest = tail;
        if lead < 0x80 {
            out.push(lead.into());
            continue;
        }
        let n = utf8_len(lead) - 1;
        // minimum lead byte for 2-byte sequence is 0xc2 (overlong sequences
        // not allowed), 0xf8-0xfd are restricted by RFC 3629 (no 5 or 6 byte
        // sequences), and 0xfe and 0xff are not valid in UTF-8 strings
        let cont = tail.get(..n).filter(|t| (0xc2..0xf8).contains(&lead) && t.iter().all(|b| b & 0xc0 == 0x80));
        out.push(match cont {
            Some(t) => {
                rest = &tail[n..];
                t.iter().fold(u32::from(lead) & (0x3f >> n), |c, b| (c << 6) | u32::from(b & 0x3f))
            }
            None => {
                crate::engine::globals::set_warning(Some("Bad UTF-8".into()));
                '?'.into() // invalid UTF-8
            }
        });
    }
    out
}

/// Check the UTF-8 character that starts with a byte above 0x7f at the start of `s`.
enum Utf8Char {
    /// Number of bytes.
    Valid(usize),
    /// The text ends before the end of the character.
    Truncated,
    Invalid,
}

fn check_utf8_char(s: &[u8]) -> Utf8Char {
    let lead = s.first().copied().unwrap_or_default();
    // minimum lead byte for 2-byte sequence is 0xc2 (overlong sequences
    // not allowed), 0xf8-0xfd are restricted by RFC 3629 (no 5 or 6 byte
    // sequences), and 0xfe and 0xff are not valid in UTF-8 strings
    if !(0xc2..0xf8).contains(&lead) {
        return Utf8Char::Invalid;
    }
    let len = utf8_len(lead);
    let Some(tail) = s.get(1..len) else { return Utf8Char::Truncated };
    if tail.iter().any(|b| b & 0xc0 != 0x80) {
        return Utf8Char::Invalid;
    }
    // the following is ref https://www.cl.cam.ac.uk/%7Emgk25/ucs/utf8_check.c
    let bad = match (lead, tail) {
        (0xe0, [b, _]) => b & 0xe0 == 0x80,
        (0xed, [b, _]) => b & 0xe0 == 0xa0,
        (0xef, [0xbf, b]) => b & 0xfe == 0xbe,
        (0xf0, [b, ..]) => b & 0xf0 == 0x80,
        (0xf4, [b, ..]) => *b > 0x8f,
        (0xf5.., _) => true,
        _ => false,
    };
    if bad { Utf8Char::Invalid } else { Utf8Char::Valid(len) }
}

/// 0 if the string is plain ASCII, -1 if it isn't valid UTF-8, 1 if
/// it is, or 2 if it has characters that need more than 16 bits. With `trunc`, the
/// last character may be incomplete.
pub fn is_utf8(val: &[u8], trunc: bool) -> i64 {
    let mut result = 0;
    let mut rest = val;
    while let Some(i) = rest.iter().position(|&b| b > 0x7f) {
        rest = &rest[i..];
        if result == 0 {
            result = 1;
        }
        let check = check_utf8_char(rest);
        // character code is greater than 0xffff if more than 2 extra bytes
        // were required in the UTF-8 character
        if rest[0] >= 0xf0 {
            result = 2;
        }
        match check {
            Utf8Char::Valid(n) => rest = &rest[n..],
            Utf8Char::Truncated if trunc => return result,
            _ => return -1,
        }
    }
    result
}

/// Replace invalid characters of UTF-8 text by "?" or another
/// string. Returns true if there were any.
pub fn fix_utf8(val: &mut Str, bad: Option<&[u8]>) -> bool {
    if val.is_ascii() {
        return false;
    }
    let mut out = Vec::new();
    let mut fixed = false;
    let mut last = 0; // end of the text copied so far
    let mut pos = 0;
    while let Some(i) = val[pos..].iter().position(|&b| b > 0x7f) {
        pos += i;
        if let Utf8Char::Valid(n) = check_utf8_char(&val[pos..]) {
            pos += n;
            continue;
        }
        // replace bad character
        out.extend_from_slice(&val[last..pos]);
        out.extend_from_slice(bad.unwrap_or(b"?"));
        pos += 1;
        last = pos;
        fixed = true;
    }
    if fixed {
        out.extend_from_slice(&val[last..]);
        *val = out.into();
    }
    fixed
}

/// Convert between two character sets, for use where there is no ExifTool object.
pub fn convert(
    val: &Str,
    from: &str,
    from_order: impl Into<TextOrder>,
    to: &str,
    to_order: impl Into<TextOrder>,
) -> Str {
    if from == to || !needs_conversion(val, charsets::find(from), charsets::find(to)) {
        return val.clone();
    }
    recompose(None, &decompose(None, val, from, from_order), Some(to), to_order)
}

/// Can and must the text be converted?
fn needs_conversion(val: &[u8], from: Option<&Charset>, to: Option<&Charset>) -> bool {
    let (Some(from), Some(to)) = (from, to) else { return false };
    // treat as straight ASCII if no character will need remapping
    let changes_ascii = |set: &Charset| set.remaps_ascii || matches!(set.width, Width::Two | Width::Four);
    !to.decode_only && !val.is_empty() && (changes_ascii(from) || changes_ascii(to) || !val.is_ascii())
}

impl ExifTool {
    /// Convert text to the character set of the
    /// `Charset` option (UTF-8 by default).
    pub fn decode(&mut self, val: &Str, from: &str) -> Str {
        self.decode_order(val, from, TextOrder::Current)
    }

    /// The same for UTF-16 and other sets with a byte order.
    pub fn decode_order(&mut self, val: &Str, from: &str, order: impl Into<TextOrder>) -> Str {
        self.decode_to(val, Some(from), order, None, TextOrder::Current)
    }

    /// Convert between two character sets. The default for both is the `Charset` option.
    pub fn decode_to(
        &mut self,
        val: &Str,
        from: Option<&str>,
        from_order: impl Into<TextOrder>,
        to: Option<&str>,
        to_order: impl Into<TextOrder>,
    ) -> Str {
        let current = self.options.charset.to_str();
        let current = current.to_text();
        let from = from.filter(|c| !c.is_empty()).unwrap_or(&current);
        let to = to.filter(|c| !c.is_empty()).unwrap_or(&current);
        if from == to || val.is_empty() {
            return val.clone();
        }
        let (from_set, to_set) = (charsets::find(from), charsets::find(to));
        if needs_conversion(val, from_set, to_set) {
            let uni = decompose(Some(self), val, from, from_order);
            return recompose(Some(self), &uni, Some(to), to_order);
        }
        if from_set.is_none() || to_set.is_none_or(|set| set.decode_only) {
            let set = if from_set.is_some() { to } else { from };
            let warned = format!("DecodeWarn{set}");
            if !self.flag(&warned) {
                self.warn(format!("Unsupported character set ({set})"));
                self.set(&warned, 1);
            }
        }
        val.clone()
    }

    /// Convert text from the character set of the
    /// `Charset` option.
    pub fn encode(&mut self, val: &Str, to: &str, order: impl Into<TextOrder>) -> Str {
        self.decode_to(val, None, TextOrder::Current, Some(to), order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Str {
        let digit = |b: u8| (b as char).to_digit(16).unwrap() as u8;
        s.as_bytes().chunks(2).map(|c| digit(c[0]) << 4 | digit(c[1])).collect::<Vec<_>>().into()
    }

    /// The warning stays where `SetNewValue` finds it after a conversion.
    #[test]
    fn warning_about_malformed_text() {
        let check = |val: &[u8], want: Option<&str>| {
            globals::set_warning(Some("old".into()));
            decompose(None, val, "UTF8", Order::Big);
            assert_eq!(globals::clean_warning(None), want.map(Str::from), "{val:?}");
        };
        check(b"abc", None);
        check("\u{4e2d}".as_bytes(), None);
        check(b"a\x80b", Some(concat!(
            "Malformed UTF-8 character: \\x80 (unexpected continuation byte 0x80, with no preceding start byte)",
            " in unpack"
        )));
        check(b"\xff\xfe", Some("Malformed UTF-8 character: \\xfe (too short; 1 byte available, need 7) in unpack"));
    }

    #[test]
    fn conversions() {
        use TextOrder::{Current, Unknown};
        let (mm, ii) = (TextOrder::Fixed(Order::Big), TextOrder::Fixed(Order::Little));
        // text, character set and byte order, result; in UTF8 if there is no second set
        let tests: &[(&str, &str, TextOrder, &str, TextOrder, &str)] = &[
            ("636166e9", "Latin", Current, "UTF8", Current, "636166c3a9"),
            ("80819f", "Latin", Current, "UTF8", Current, "e282acc281c5b8"),
            ("61ff62", "UTF8", Current, "Latin", Current, "61"),
            ("c3a9e282ace4b8ad", "UTF8", Current, "Latin", Current, "e9803f"),
            ("feff00410042", "UTF16", Current, "UTF8", Current, "4142"),
            ("fffe41004200", "UTF16", mm, "UTF8", Current, "4142"),
            ("41004200", "UTF16", mm, "UTF8", Current, "e48480e48880"),
            ("41004200", "UTF16", Unknown, "UTF8", Current, "4142"),
            ("00410042", "UTF16", Unknown, "UTF8", Current, "4142"),
            ("d83dde00", "UTF16", mm, "UTF8", Current, "f09f9880"),
            ("d83d0061", "UTF16", mm, "UTF8", Current, "eda0bd61"),
            ("f09f9880", "UTF8", Current, "UTF16", ii, "3dd800de"),
            ("f48fbfbf", "UTF8", Current, "UTF16", ii, "ffff"),
            ("f09f9880", "UTF8", Current, "UCS2", ii, "00f6"),
            ("61000000ac200000", "UCS4", ii, "UTF8", Current, "61e282ac"),
            ("0000feff00000061", "UCS4", ii, "UTF8", Current, "61"),
            ("616263", "UTF8", Current, "UCS4", mm, "000000610000006200000063"),
            ("616263", "UTF16", ii, "UTF8", Current, "e689a1"),
            ("82a0834161", "ShiftJIS", Current, "UTF8", Current, "e38182e382a261"),
            ("82", "ShiftJIS", Current, "UTF8", Current, "3f"),
            ("820178", "ShiftJIS", Current, "UTF8", Current, "3f0178"),
            ("5c7e", "ShiftJIS", Current, "UTF8", Current, "c2a5e280be"),
            ("5cb1", "ShiftJIS", Current, "UTF8", Current, "c2a5efbdb1"),
            ("24222522", "JIS", mm, "UTF8", Current, "e38182e382a2"),
            ("22242225", "JIS", Unknown, "UTF8", Current, "e296b3e296b2"),
            ("24222522", "JIS", Unknown, "UTF8", Current, "e38182e382a2"),
            ("808ecaff", "MacRoman", Current, "UTF8", Current, "c384c3a9c2a0cb87"),
            ("c3a9e289a0", "UTF8", Current, "MacRoman", Current, "8ead"),
            ("8182", "MacHebrew", Current, "UTF8", Current, "d7b2d6b7c387"),
            ("e9", "Latin", Current, "ShiftJIS", Current, "e9"),
            ("e9", "Foo", Current, "UTF8", Current, "e9"),
            ("181f809fada0", "PDFDoc", Current, "UTF8", Current, "cb98cb9ce280a2c29fc2ade282ac"),
            ("cb98e280a2", "UTF8", Current, "PDFDoc", Current, "1880"),
            ("6162ceb1", "UTF8", Current, "Symbol", mm, "0061006203b1"),
            ("814081418192a0fdfeff5c", "MacJapanese", Current, "UTF8", Current,
                "e38080e38081c2a3c2a0c2a9e284a2e280a6efa1bfc2a5"),
            ("a1a1a6e5808161", "MacChineseCN", Current, "UTF8", Current, "e38080efb980c3bcefa1bfefa28061"),
            ("929394", "MacThai", Current, "UTF8", Current, "e0b8b1efa1b4e0b987efa1b4e0b8b4efa1b4"),
            ("a1a4b0a1", "MacKorean", Current, "UTF8", Current, "c2b7eab080"),
            ("a141a440", "MacChineseTW", Current, "UTF8", Current, "efbc8ce4b880"),
            ("91a9", "MacRSymbol", Current, "UTF8", Current, "efa3a83f"),
        ];
        crate::engine::binary::set_order(Order::Big);
        for (val, from, o1, to, o2, want) in tests {
            assert_eq!(convert(&hex(val), from, *o1, to, *o2), hex(want), "{val} {from} {to}");
        }
    }

    #[test]
    fn warnings() {
        let warnings = |val: &str, from: &str, to: &str| {
            let mut et = ExifTool::new();
            et.decode_to(&hex(val), Some(from), TextOrder::Current, Some(to), TextOrder::Current);
            et.raw_value("Warning").to_text()
        };
        assert_eq!(warnings("61ff62", "UTF8", "Latin"), "Malformed UTF-8 character(s)");
        assert_eq!(warnings("e4b8ad", "UTF8", "Latin"), "Some character(s) could not be encoded in Latin");
        assert_eq!(warnings("e9", "Latin", "ShiftJIS"), "Unsupported character set (ShiftJIS)");
        assert_eq!(warnings("e9", "Foo", "UTF8"), "Unsupported character set (Foo)");
        assert_eq!(warnings("e9", "Latin", "UTF8"), "");
    }

    #[test]
    fn utf8() {
        // text, IsUTF8, IsUTF8 with truncation allowed, FixUTF8
        for (val, want, want_trunc, fixed) in [
            ("616263", 0, 0, ""),
            ("c3a9", 1, 1, ""),
            ("c3", -1, 1, "3f"),
            ("e282ac", 1, 1, ""),
            ("e282", -1, 1, "3f3f"),
            ("f09f9880", 2, 2, ""),
            ("61f09f", -1, 2, "613f3f"),
            ("e08080", -1, -1, "3f3f3f"),
            ("eda080", -1, -1, "3f3f3f"),
            ("efbfbe", -1, -1, "3f3f3f"),
            ("efbfbd", 1, 1, ""),
            ("f4908080", -1, -1, "3f3f3f3f"),
            ("f5808080", -1, -1, "3f3f3f3f"),
            ("c3a9ff", -1, -1, "c3a93f"),
            ("f09f9880c3a9", 2, 2, ""),
            ("c3a978e2", -1, 1, "c3a9783f"),
            ("c080", -1, -1, "3f3f"),
            ("e28278", -1, -1, "3f3f78"),
        ] {
            let mut v = hex(val);
            assert_eq!(is_utf8(&v, false), want, "{val}");
            assert_eq!(is_utf8(&v, true), want_trunc, "{val}");
            assert_eq!(fix_utf8(&mut v, None), !fixed.is_empty(), "{val}");
            assert_eq!(v, hex(if fixed.is_empty() { val } else { fixed }), "{val}");
        }
    }

    #[test]
    fn perl_utf8() {
        for (val, chars) in [
            ("61ff62", &[0x61, 0, 0x62][..]),
            ("e27882", &[0, 0x78, 0]),
            ("c080", &[0]),
            ("e09fbf", &[0]),
            ("eda080", &[0xd800]),
            ("f5808080", &[0x14_0000]),
            ("f888808080", &[0x20_0000]),
            ("fc8480808080", &[0x400_0000]),
            ("fe83bfbfbfbfbf", &[0xffff_ffff]),
            ("ff808080808080808080808080", &[0]),
            ("f09f9861", &[0, 0x61]),
            ("ffff", &[0, 0]),
            ("e2c3a9", &[0, 0xe9]),
            ("fdbfbfbfbfbf", &[0x7fff_ffff]),
        ] {
            let (v, bad) = decode_utf8(&hex(val));
            assert_eq!(v, chars, "{val}");
            assert_eq!(bad, chars.contains(&0), "{val}");
            if !bad {
                let mut out = Vec::new();
                push_utf8(&mut out, v[0]);
                assert_eq!(Str::from(out), hex(val));
            }
        }
        assert_eq!(pack_utf8(&[0x41, 0xe9, 0x20ac, 0x1f600, 0x20_0000]), hex("41c3a9e282acf09f9880f0808080"));
        assert_eq!(unpack_utf8(&hex("61c3a9e282acf09f9880")), [0x61, 0xe9, 0x20ac, 0x1f600]);
        assert_eq!(unpack_utf8(&hex("ff61c362e282")), [0x3f, 0x61, 0x3f, 0x62, 0x3f, 0x3f]);
        assert_eq!(unpack_utf8(&hex("e08080")), [0]);
        assert_eq!(recompose(None, &[0x41, 0, 0x42], None, None), "A");
        assert_eq!(recompose(None, &[0x41, 0, 0x42], Some("UCS2"), Order::Little), hex("410000004200"));
    }

    /// A code stands for one character or several of them, and no two codes for the same one.
    #[test]
    fn character_sets() {
        for set in charsets::CHARSETS {
            let table = Table::new(set);
            let count = |chars: charsets::Chars| chars.iter().map(|(_, text)| text.chars().count()).sum::<usize>();
            assert_eq!(table.to_unicode.len(), count(set.chars), "{}", set.name);
            assert_eq!(table.from_unicode.len(), table.to_unicode.len(), "{}", set.name);
            assert!(set.sequences.iter().all(|(code, _)| !table.to_unicode.contains_key(&u32::from(*code))));
            // (the first byte of a character isn't a character of its own)
            assert!(table.lead_bytes.iter().all(|b| table.char(*b).is_none() && !table.sequences.contains_key(b)));
        }
        assert_eq!(charset_name("CP1252"), Some("Latin"));
    }
}
