// SPDX-License-Identifier: GPL-3.0-or-later
//! Character sets (`Charset.pm`): converting text between encodings.

use super::binary::{byte_order, init_order, Order};
use super::{globals, ExifTool};
use crate::data::{Kind, Node};
use crate::pdata;
use crate::perl::symtab;
use crate::perl::{utf8, PStr, Sv};
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

// Flags of the character sets in `%csType`.

/// The character set requires a table.
const TABLE: i64 = 0x001;
/// Conversion to this set isn't supported.
const DECODE_ONLY: i64 = 0x002;
/// Characters below 0x80 may be different.
const REMAPS_ASCII: i64 = 0x080;
const ONE_BYTE: i64 = 0x100;
const TWO_BYTES: i64 = 0x200;
const FOUR_BYTES: i64 = 0x400;
/// One or two bytes for a character, or a byte may stand for several characters.
const VARIABLE: i64 = 0x800;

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

/// `$charsetName{lc $name}`: standard name of a character set.
pub fn charset_name(name: &[u8]) -> Option<PStr> {
    pdata!("Image::ExifTool::charsetName").lookup(name.to_ascii_lowercase()).map(|n| n.to_pstr())
}

/// `$csType{$charset}`
fn charset_type(charset: &str) -> Option<i64> {
    match charset {
        "UTF8" => Some(ONE_BYTE), // (the most common one)
        _ => pdata!("Image::ExifTool::Charset::csType").lookup(charset).map(Node::to_int),
    }
}

/// What a code of a character set stands for.
enum Entry {
    Char(u32),
    Chars(Vec<u32>),
    /// First byte of a two-byte character: entries by the second byte.
    Lead(FxHashMap<u32, Entry>),
}

impl Entry {
    fn new(n: Node) -> Entry {
        match n.kind() {
            Kind::List => Entry::Chars(n.items().map(|c| c.to_int() as u32).collect()),
            Kind::Hash => Entry::Lead(entries(n)),
            _ => Entry::Char(n.to_int() as u32),
        }
    }
}

fn entries(table: Node) -> FxHashMap<u32, Entry> {
    let code = |k: &[u8]| std::str::from_utf8(k).ok()?.parse().ok();
    table.iter().filter_map(|(k, n)| Some((code(k)?, Entry::new(n)))).collect()
}

/// Conversion table of a character set. Characters that have the same code in Unicode
/// aren't in it.
struct Table {
    to_unicode: FxHashMap<u32, Entry>,
    from_unicode: FxHashMap<u32, u32>,
}

impl Table {
    fn char(&self, c: u32) -> Option<u32> {
        match self.to_unicode.get(&c) {
            Some(Entry::Char(u)) => Some(*u),
            _ => None,
        }
    }
}

/// `LoadCharset($charset)`: the table for a character set.
///
/// @perl Image::ExifTool::Charset::LoadCharset
fn load_charset(charset: &str) -> Option<Rc<Table>> {
    thread_local!(static TABLES: RefCell<FxHashMap<String, Rc<Table>>> = RefCell::default());
    if let Some(t) = TABLES.with(|t| t.borrow().get(charset).cloned()) {
        return Some(t);
    }
    let to_unicode = entries(Node::root(&format!("Image::ExifTool::Charset::{charset}"))?);
    super::table::require("Image::ExifTool::Charset");
    super::table::require(&format!("Image::ExifTool::Charset::{charset}"));
    let inverse = |(k, e): (&u32, &Entry)| if let Entry::Char(u) = e { Some((*u, *k)) } else { None };
    let from_unicode = to_unicode.iter().filter_map(inverse).collect();
    let table = Rc::new(Table { to_unicode, from_unicode });
    TABLES.with(|t| t.borrow_mut().insert(charset.into(), table.clone()));
    Some(table)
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

/// `Image::ExifTool::Charset::Decompose($et, $val, $charset, $byteOrder)`: Unicode
/// code points of a string. All character sets are accepted. A byte order mark overrides
/// the byte order and is removed. There are no warnings without the ExifTool object. Sets
/// the "WrongByteOrder" member if the order is unknown and the current order is wrong.
///
/// @perl Image::ExifTool::Charset::Decompose
pub fn decompose(
    et: Option<&mut ExifTool>,
    val: &[u8],
    charset: &str,
    order: impl Into<TextOrder>,
) -> Vec<u32> {
    let cs_type = charset_type(charset).unwrap_or(0);
    let mut conv = None;
    if cs_type & TABLE != 0 {
        conv = load_charset(charset);
        if conv.is_none() {
            // (shouldn't happen)
            if let Some(et) = et {
                et.warn(format!("Invalid character set {charset}"));
            }
            return Vec::new();
        }
    } else if cs_type == ONE_BYTE {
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
    let conv = conv.as_deref();
    if cs_type & ONE_BYTE != 0 {
        let to_unicode = |&b: &u8| conv.and_then(|t| t.char(b.into())).unwrap_or(b.into());
        val.iter().map(to_unicode).collect()
    } else if cs_type & FOUR_BYTES != 0 {
        // honour BOM if it exists
        let (order, val) = match val {
            [0, 0, 0xfe, 0xff, rest @ ..] => (Order::Big, rest),
            [0xff, 0xfe, 0, 0, rest @ ..] => (Order::Little, rest),
            _ => (order.into().get(), val),
        };
        unpack32(val, order)
    } else if cs_type & TWO_BYTES != 0 {
        let (uni, wrong_order) = decompose16(val, order.into(), conv);
        if let Some(et) = et.filter(|_| wrong_order) {
            et.set("WrongByteOrder", 1);
        }
        if charset == "UTF16" { join_surrogates(uni) } else { uni }
    } else {
        decompose_variable(val, conv)
    }
}

/// `Decompose` for character sets with two bytes for each character. The second result is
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

/// `Decompose` for variable-width characters.
fn decompose_variable(val: &[u8], conv: Option<&Table>) -> Vec<u32> {
    let mut uni = Vec::with_capacity(val.len());
    let mut bytes = val.iter().copied().map(u32::from).peekable();
    while let Some(ch) = bytes.next() {
        match conv.and_then(|t| t.to_unicode.get(&ch)) {
            // pass straight through if no translation
            None => uni.push(ch),
            // byte translates into single Unicode character
            Some(Entry::Char(c)) => uni.push(*c),
            // byte maps into multiple Unicode characters
            Some(Entry::Chars(v)) => uni.extend(v),
            // handle 2-byte character codes
            Some(Entry::Lead(second)) => match bytes.peek().and_then(|ch| second.get(ch)) {
                Some(Entry::Char(c)) => {
                    uni.push(*c);
                    bytes.next();
                }
                Some(Entry::Chars(v)) => {
                    uni.extend(v); // multiple Unicode characters
                    bytes.next();
                }
                _ => uni.push('?'.into()), // encoding error
            },
        }
    }
    uni
}

/// `Image::ExifTool::Charset::Recompose($et, $chars, $charset, $byteOrder)`: string in a
/// character set from Unicode code points. It is truncated at a null character, except in
/// sets with more than one byte per character, and empty if the set isn't supported. The
/// default is the `Charset` option.
///
/// @perl Image::ExifTool::Charset::Recompose
pub fn recompose(
    mut et: Option<&mut ExifTool>,
    chars: &[u32],
    charset: Option<&str>,
    order: impl Into<TextOrder>,
) -> PStr {
    let default = et.as_ref().filter(|_| charset.is_none()).map(|et| et.options.charset.to_text());
    let charset = charset.or(default.as_deref()).unwrap_or("UTF8");
    let cs_type = charset_type(charset).unwrap_or(0);
    if cs_type == ONE_BYTE {
        // UTF8 (also treat ASCII as UTF8)
        let mut out = Vec::with_capacity(chars.len());
        // truncate at null terminator
        for &c in chars.iter().take_while(|&&c| c != 0) {
            push_utf8(&mut out, c);
        }
        return out.into();
    }
    // get references to forward and inverse lookup tables
    let mut conv = None;
    if cs_type & (TABLE | VARIABLE) != 0 {
        conv = load_charset(charset).filter(|_| cs_type & (DECODE_ONLY | VARIABLE) == 0);
        if conv.is_none() {
            if let Some(et) = et {
                et.warn(format!("Invalid destination charset {charset}"));
            }
            return PStr::EMPTY;
        }
    }
    let conv = conv.as_deref();
    let from_unicode = |c: u32| conv.and_then(|t| t.from_unicode.get(&c).copied());
    if cs_type & ONE_BYTE != 0 {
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
        if cs_type & FOUR_BYTES != 0 {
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

/// `IsUTF16(\@chars)`: 0 if these numbers aren't valid UTF-16, 1 if they are, and 2 if there are pairs of
/// surrogates.
///
/// @perl Image::ExifTool::Charset::IsUTF16
fn is_utf16(chars: impl IntoIterator<Item = i64>) -> i64 {
    // (none so far, or: is this the first one of a pair?)
    let mut surrogate = None;
    for c in chars {
        let first = match (c & 0xfc00, surrogate) {
            // check for invalid values in UTF-16
            (0xfc00, _) if matches!(c, 0xfffe | 0xffff | 0xfdd0..=0xfdef) => return 0,
            (0xfc00, _) => continue,
            (0xdc00, Some(true)) => false,
            (_, Some(true)) | (0xdc00, _) => return 0,
            (0xd800, _) => true,
            _ => continue,
        };
        surrogate = Some(first);
    }
    match surrogate {
        None => 1,
        Some(false) => 2,
        Some(true) => 0,
    }
}

/// Byte order in the arguments of a Perl function.
fn text_order(v: Option<&Sv>) -> TextOrder {
    match v.filter(|v| v.truthy()).map(Sv::to_pstr) {
        None => TextOrder::Current,
        Some(s) if s == "Unknown" => TextOrder::Unknown,
        Some(s) if s == "MM" => TextOrder::Fixed(Order::Big),
        Some(_) => TextOrder::Fixed(Order::Little),
    }
}

/// The numbers in an array of Perl.
fn numbers(v: Option<&Sv>) -> Vec<i64> {
    match v {
        Some(Sv::Array(a)) => a.borrow().iter().map(Sv::to_int).collect(),
        _ => Vec::new(),
    }
}

crate::subs! { "Image::ExifTool::Charset" =>
    Val LoadCharset = |_, a| {
        let name = a.first().map(Sv::to_text).unwrap_or_default();
        load_charset(&name).map_or(Sv::Undef, |_| {
            symtab::glob(format!("Image::ExifTool::Charset::{name}").as_bytes()).hash()
        })
    };
    Val IsUTF16 = |_, a| is_utf16(numbers(a.first())).into();
    Val Decompose = |et, a| {
        let et = a.first().is_some_and(Sv::truthy).then_some(et);
        let text = a.get(1).map(Sv::to_pstr).unwrap_or_default();
        let charset = a.get(2).map(Sv::to_text).unwrap_or_default();
        Sv::list(decompose(et, &text, &charset, text_order(a.get(3))).into_iter().map(|c| i64::from(c).into()).collect())
    };
    Val Recompose = |et, a| {
        let et = a.first().is_some_and(Sv::truthy).then_some(et);
        let chars: Vec<u32> = numbers(a.get(1)).into_iter().map(|c| c as u32).collect();
        let charset = a.get(2).filter(|c| c.truthy()).map(Sv::to_text);
        recompose(et, &chars, charset.as_deref(), text_order(a.get(3))).into()
    };
}

/// Number of bytes for a character that starts with this byte in the UTF-8 of Perl, which
/// is extended to 13 bytes.
fn utf8_len(lead: u8) -> usize {
    match lead {
        0..=0x7f => 1,
        0xff => 13,
        _ => lead.leading_ones() as usize,
    }
}

/// The last warning of Perl about malformed UTF-8 when it decodes a string.
fn malformed_warning(val: &[u8]) -> Option<PStr> {
    let (mut rest, mut last) = (val, None);
    while let Some(i) = utf8::find_malformed(rest) {
        last = utf8::malformed_messages(&rest[i..]).pop().or(last);
        rest = &rest[i + utf8::decode_char(&rest[i..]).1.max(1)..];
    }
    last.map(|m| format!("{m} in unpack at Image/ExifTool/Charset.pm line 174.\n").into())
}

/// `unpack('C0U*', $val)`: characters of UTF-8 text the way Perl decodes them. The code is
/// zero for anything that isn't valid; then the second result is true.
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

/// Number of bytes of a character in the extended UTF-8 of Perl.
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

/// `pack('C0U', $c)`: append the UTF-8 encoding of any number.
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

/// `PackUTF8(@chars)`: UTF-8 string from Unicode numbers of up to 21 bits.
///
/// @perl Image::ExifTool::PackUTF8
pub fn pack_utf8(chars: &[u32]) -> PStr {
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

/// `UnpackUTF8($val)`: Unicode numbers of UTF-8 text, with "?" for anything that isn't
/// valid.
///
/// @perl Image::ExifTool::UnpackUTF8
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

/// `IsUTF8($val)`: 0 if the string is plain ASCII, -1 if it isn't valid UTF-8, 1 if
/// it is, or 2 if it has characters that need more than 16 bits. With `trunc`, the
/// last character may be incomplete.
///
/// @perl Image::ExifTool::IsUTF8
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

/// `FixUTF8($val, $bad)`: replace invalid characters of UTF-8 text by "?" or another
/// string. Returns true if there were any.
///
/// @perl Image::ExifTool::XMP::FixUTF8
pub fn fix_utf8(val: &mut PStr, bad: Option<&[u8]>) -> bool {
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

/// `Decode(undef, $val, $from, $fromOrder, $to, $toOrder)`: convert between two
/// character sets, for use where there is no ExifTool object.
pub fn convert(
    val: &PStr,
    from: &str,
    from_order: impl Into<TextOrder>,
    to: &str,
    to_order: impl Into<TextOrder>,
) -> PStr {
    if from == to || !needs_conversion(val, charset_type(from), charset_type(to)) {
        return val.clone();
    }
    recompose(None, &decompose(None, val, from, from_order), Some(to), to_order)
}

/// `require Image::ExifTool::Charset`
fn mark_loaded() {
    thread_local!(static IS_LOADED: Cell<bool> = const { Cell::new(false) });
    if !IS_LOADED.replace(true) {
        super::table::require("Image::ExifTool::Charset");
    }
}

/// Can and must the text be converted?
fn needs_conversion(val: &[u8], from: Option<i64>, to: Option<i64>) -> bool {
    match (from, to) {
        // treat as straight ASCII if no character will need remapping
        (Some(cs1), Some(cs2)) if cs2 & DECODE_ONLY == 0 => {
            mark_loaded();
            !val.is_empty() && ((cs1 | cs2) & (REMAPS_ASCII | TWO_BYTES | FOUR_BYTES) != 0 || !val.is_ascii())
        }
        _ => false,
    }
}

impl ExifTool {
    /// `$self->Decode($val, $from)`: convert text to the character set of the
    /// `Charset` option (UTF-8 by default).
    pub fn decode(&mut self, val: &PStr, from: &str) -> PStr {
        self.decode_order(val, from, TextOrder::Current)
    }

    /// `$self->Decode($val, $from, $byteOrder)`: for UTF-16 and other sets with a byte
    /// order.
    pub fn decode_order(&mut self, val: &PStr, from: &str, order: impl Into<TextOrder>) -> PStr {
        self.decode_to(val, Some(from), order, None, TextOrder::Current)
    }

    /// `$self->Decode($val, $from, $fromOrder, $to, $toOrder)`: convert between two
    /// character sets. The default for both is the `Charset` option.
    ///
    /// @perl Image::ExifTool::Decode
    pub fn decode_to(
        &mut self,
        val: &PStr,
        from: Option<&str>,
        from_order: impl Into<TextOrder>,
        to: Option<&str>,
        to_order: impl Into<TextOrder>,
    ) -> PStr {
        let current = self.options.charset.to_pstr();
        let current = current.to_text();
        let from = from.filter(|c| !c.is_empty()).unwrap_or(&current);
        let to = to.filter(|c| !c.is_empty()).unwrap_or(&current);
        if from == to || val.is_empty() {
            return val.clone();
        }
        let (cs1, cs2) = (charset_type(from), charset_type(to));
        if needs_conversion(val, cs1, cs2) {
            let uni = decompose(Some(self), val, from, from_order);
            return recompose(Some(self), &uni, Some(to), to_order);
        }
        if cs1.is_none() || cs2.is_none_or(|c| c & DECODE_ONLY != 0) {
            let set = if cs1.is_some() { to } else { from };
            let warned = format!("DecodeWarn{set}");
            if !self.flag(&warned) {
                self.warn(format!("Unsupported character set ({set})"));
                self.set(&warned, 1);
            }
        }
        val.clone()
    }

    /// `$self->Encode($val, $to, $toOrder)`: convert text from the character set of the
    /// `Charset` option.
    ///
    /// @perl Image::ExifTool::Encode
    pub fn encode(&mut self, val: &PStr, to: &str, order: impl Into<TextOrder>) -> PStr {
        self.decode_to(val, None, TextOrder::Current, Some(to), order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> PStr {
        let digit = |b: u8| (b as char).to_digit(16).unwrap() as u8;
        s.as_bytes().chunks(2).map(|c| digit(c[0]) << 4 | digit(c[1])).collect::<Vec<_>>().into()
    }

    /// The warning stays where `SetNewValue` finds it after a conversion.
    #[test]
    fn warning_about_malformed_text() {
        let check = |val: &[u8], want: Option<&str>| {
            globals::set_warning(Some("old".into()));
            decompose(None, val, "UTF8", Order::Big);
            assert_eq!(globals::clean_warning(None), want.map(PStr::from), "{val:?}");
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
                assert_eq!(PStr::from(out), hex(val));
            }
        }
        assert_eq!(pack_utf8(&[0x41, 0xe9, 0x20ac, 0x1f600, 0x20_0000]), hex("41c3a9e282acf09f9880f0808080"));
        assert_eq!(unpack_utf8(&hex("61c3a9e282acf09f9880")), [0x61, 0xe9, 0x20ac, 0x1f600]);
        assert_eq!(unpack_utf8(&hex("ff61c362e282")), [0x3f, 0x61, 0x3f, 0x62, 0x3f, 0x3f]);
        assert_eq!(unpack_utf8(&hex("e08080")), [0]);
        assert_eq!(recompose(None, &[0x41, 0, 0x42], None, None), "A");
        assert_eq!(recompose(None, &[0x41, 0, 0x42], Some("UCS2"), Order::Little), hex("410000004200"));
    }

    /// (expected values are from ExifTool)
    #[test]
    fn numbers_that_are_utf16() {
        let check = |chars: &[i64]| is_utf16(chars.iter().copied());
        for chars in [&[][..], &[0x41, 0xe9], &[0xfdf0]] {
            assert_eq!(check(chars), 1, "{chars:x?}");
        }
        for chars in [&[0xd83d, 0xde00][..], &[0xd83d, 0xde00, 0x41, 0xd83d, 0xde00]] {
            assert_eq!(check(chars), 2, "{chars:x?}");
        }
        let wrong: [&[i64]; 9] = [
            &[0xd83d],
            &[0xde00],
            &[0xd83d, 0x41],
            &[0xd83d, 0xde00, 0xde00],
            &[0xd83d, 0xd83d, 0xde00],
            &[0xfffe],
            &[0xffff],
            &[0xfdd0],
            &[0xd83d, 0xde00, 0x41, 0xde00],
        ];
        for chars in wrong {
            assert_eq!(check(chars), 0, "{chars:x?}");
        }
    }

    #[test]
    fn preloaded_table_is_the_same() {
        let table = load_charset("Latin").unwrap();
        let latin = pdata!("Charset.pm/unicode2byte").lookup("Latin").unwrap();
        assert_eq!(latin.len(), table.from_unicode.len());
        for (k, v) in latin.iter() {
            let c: u32 = std::str::from_utf8(k).unwrap().parse().unwrap();
            assert_eq!(table.from_unicode.get(&c), Some(&(v.to_int() as u32)));
        }
    }
}
