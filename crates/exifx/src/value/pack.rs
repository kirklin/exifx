// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl's `pack` and `unpack`.
//!
//! All formats are supported except pointers (`p` and `P`) and long doubles (`D`). Numbers
//! in the native format are those of a 64-bit little-endian system.
//!
//! The result of `pack` is a string of characters if the template starts with `U`, for `W` with a number above
//! 255, and if one of the strings is one.

use super::{num, Str, Value};
use crate::unicode::properties;
use crate::unicode::utf8::{self, MAX_CHAR};
use crate::value::{check_float, check_number, warn_undefined};
use crate::warnings::{collect_warnings, warn};
use std::borrow::Cow;

type Result<T> = std::result::Result<T, Str>;

/// `pack($template, @args)`. The result is empty if there is an error.
pub fn pack(template: impl AsRef<[u8]>, args: &[Value]) -> Str {
    try_pack(template, args).unwrap_or_default()
}

/// Same as [`pack`], and returns the message of an error, which is fatal in Perl.
pub fn try_pack(template: impl AsRef<[u8]>, args: &[Value]) -> Result<Str> {
    try_pack_refs(template, &args.iter().collect::<Vec<_>>())
}

/// The same for references to values, which may have a name in warnings.
pub fn try_pack_refs(template: impl AsRef<[u8]>, args: &[&Value]) -> Result<Str> {
    let mut p = Packer::new(args);
    p.run(&mut Template::new(template.as_ref(), "pack"))?;
    if let Some(i) = utf8::find_malformed(&p.out).filter(|_| p.wide) {
        utf8::warn_malformed(&p.out[i..], "pack");
        return Err("Malformed UTF-8 character (fatal)".into());
    }
    Ok(Str::from(p.out).with_utf8(p.wide))
}

/// Which arguments of `pack` are used as numbers, by their index.
pub fn numbers(template: &[u8], args: &[Value]) -> Vec<usize> {
    let args: Vec<&Value> = args.iter().collect();
    let mut p = Packer::new(&args);
    // (this is about nothing else)
    let _ = collect_warnings(|| p.run(&mut Template::new(template, "pack")));
    p.numbers
}

/// `unpack($template, $data)` in list context. The result is empty if there is an error,
/// such as a position outside the data.
pub fn unpack(template: impl AsRef<[u8]>, data: &[u8]) -> Vec<Value> {
    Unpacker::run(template.as_ref(), data, false, false).unwrap_or_default()
}

/// Same as [`unpack`] for data that may consist of characters, and returns the message of an error, which is
/// fatal in Perl.
pub fn try_unpack(template: impl AsRef<[u8]>, data: &Str) -> Result<Vec<Value>> {
    Unpacker::run(template.as_ref(), data, data.is_utf8(), false)
}

/// `unpack($template, $data)` in scalar context: the first value, or undef.
pub fn unpack1(template: impl AsRef<[u8]>, data: &[u8]) -> Value {
    first_value(Unpacker::run(template.as_ref(), data, false, true)).unwrap_or_default()
}

/// Same as [`unpack1`], and returns the message of an error. The template isn't checked
/// after the first value.
pub fn try_unpack1(template: impl AsRef<[u8]>, data: &Str) -> Result<Value> {
    first_value(Unpacker::run(template.as_ref(), data, data.is_utf8(), true))
}

fn first_value(values: Result<Vec<Value>>) -> Result<Value> {
    values.map(|v| v.into_iter().next().unwrap_or_default())
}

// ---- templates -----------------------------------------------------------------

const MAX_LEVEL: usize = 100;

const TWO_64: f64 = 18_446_744_073_709_551_616.0;

/// How the repeat count of an item is given.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Count {
    None,
    Number,
    Star,
}

/// `<` or `>`
#[derive(Clone, Copy, PartialEq, Eq)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn symbol(self) -> char {
        match self {
            Endian::Little => '<',
            Endian::Big => '>',
        }
    }
}

/// One item of a template.
#[derive(Clone)]
struct Symbol<'t> {
    code: u8,
    /// It has the modifier `!`.
    native: bool,
    endian: Option<Endian>,
    count: Count,
    len: i64,
    /// What is between the parentheses, if this is a group
    group: &'t [u8],
}

impl Symbol<'_> {
    /// Size in bytes if all items have the same size, otherwise 0.
    fn size(&self) -> usize {
        match (self.code, self.native) {
            (b'c' | b'C', false) => 1,
            (b's' | b'S' | b'n' | b'v', _) => 2,
            (b'l' | b'L', true) => 8,
            (b'i' | b'I' | b'l' | b'L' | b'N' | b'V', _) | (b'f', false) => 4,
            (b'q' | b'Q' | b'j' | b'J' | b'd' | b'F', false) => 8,
            _ => 0,
        }
    }

    /// Are the bytes of numbers in big-endian order?
    fn is_big(&self) -> bool {
        match self.code {
            b'n' | b'N' => true,
            b'v' | b'V' => false,
            _ => self.endian == Some(Endian::Big),
        }
    }
}

#[derive(Clone)]
struct Template<'t> {
    src: &'t [u8],
    pos: usize,
    /// "pack" or "unpack", for messages
    action: &'static str,
    /// Byte order set by the group
    endian: Option<Endian>,
    level: usize,
    /// The last item was followed by `/`.
    slash: bool,
    /// There was already a warning about a comma.
    comma: bool,
}

impl<'t> Template<'t> {
    fn new(src: &'t [u8], action: &'static str) -> Self {
        Template { src, pos: 0, action, endian: None, level: 0, slash: false, comma: false }
    }

    /// Template for the contents of a group.
    fn inner(&self, sym: &Symbol<'t>) -> Self {
        let endian = sym.endian.or(self.endian);
        Template { src: sym.group, pos: 0, endian, level: self.level + 1, ..self.clone() }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    /// Does a repeat count follow?
    fn at_count(&self) -> bool {
        matches!(self.peek(), Some(b'0'..=b'9' | b'*' | b'['))
    }

    /// Skip white space and comments.
    fn skip_space(&mut self) {
        while let Some(c) = self.peek() {
            if c == b'#' {
                self.pos = end_of_comment(self.src, self.pos);
            } else if c.is_ascii_whitespace() || c == 0x0b {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Get the next item.
    fn next(&mut self) -> Result<Option<Symbol<'t>>> {
        let action = self.action;
        self.slash = false;
        let code = loop {
            self.skip_space();
            let Some(c) = self.peek() else { return Ok(None) };
            self.pos += 1;
            if c != b',' {
                break c;
            }
            if !std::mem::replace(&mut self.comma, true) {
                warn(format!("Invalid type ',' in {action}\n"));
            }
        };
        let mut sym = Symbol { code, native: false, endian: None, count: Count::None, len: 1, group: b"" };
        if code == b'(' {
            if self.at_count() {
                return Err(format!("()-group starts with a count in {action}").into());
            }
            let end = group_end(self.src, self.pos, b')')?;
            sym.group = &self.src[self.pos..end];
            self.pos = end + 1;
            if self.level >= MAX_LEVEL {
                return Err(format!("Too deeply nested ()-groups in {action}").into());
            }
        }
        self.modifiers(&mut sym)?;
        self.count(&mut sym)?;
        if self.pos < self.src.len() {
            self.skip_space();
            if self.peek() == Some(b'/') {
                self.slash = true;
                self.pos += 1;
                if self.at_count() {
                    return Err(format!("'/' does not take a repeat count in {action}").into());
                }
            }
        }
        Ok(Some(sym))
    }

    /// Parse `!`, `<` and `>`.
    fn modifiers(&mut self, sym: &mut Symbol) -> Result<()> {
        const ENDIAN_TYPES: &str = "sSiIlLqQjJfFdDpP(";
        const NATIVE_TYPES: &str = "sSiIlLxXnNvV@.";
        let action = self.action;
        let code = sym.code as char;
        let inherited = self.endian.filter(|_| ENDIAN_TYPES.contains(code));
        while let Some(c @ (b'!' | b'<' | b'>')) = self.peek() {
            let c = c as char;
            let allowed = if c == '!' { NATIVE_TYPES } else { ENDIAN_TYPES };
            if !allowed.contains(code) {
                return Err(format!("'{c}' allowed only after types {allowed} in {action}").into());
            }
            let duplicate = match c {
                // (a `long` of Windows has 32 bits, too)
                '!' => std::mem::replace(&mut sym.native, !(cfg!(windows) && matches!(sym.code, b'l' | b'L'))),
                _ => {
                    let endian = if c == '<' { Endian::Little } else { Endian::Big };
                    if sym.endian.is_some_and(|e| e != endian) {
                        return Err(format!("Can't use both '<' and '>' after type '{code}' in {action}").into());
                    }
                    if inherited.is_some_and(|e| e != endian) {
                        let c = endian.symbol();
                        return Err(format!("Can't use '{c}' in a group with different byte-order in {action}").into());
                    }
                    sym.endian.replace(endian).is_some()
                }
            };
            if duplicate {
                warn(format!("Duplicate modifier '{c}' after '{code}' in {action}\n"));
            }
            self.pos += 1;
        }
        sym.endian = sym.endian.or(inherited);
        Ok(())
    }

    /// Parse a repeat count: `5`, `*`, `[5]` or `[template]`.
    fn count(&mut self, sym: &mut Symbol) -> Result<()> {
        match self.peek() {
            Some(b'0'..=b'9') => {
                sym.count = Count::Number;
                sym.len = self.number()?;
            }
            Some(b'*') => {
                sym.count = Count::Star;
                self.pos += 1;
            }
            Some(b'[') => {
                self.pos += 1;
                sym.count = Count::Number;
                let end = group_end(self.src, self.pos, b']')?;
                if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    sym.len = self.number()?;
                    if self.pos != end {
                        return Err(format!("Malformed integer in [] in {}", self.action).into());
                    }
                } else {
                    let mut inner = Template { src: &self.src[self.pos..end], pos: 0, ..self.clone() };
                    sym.len = inner.measure()?;
                    self.comma = inner.comma;
                }
                self.pos = end + 1;
            }
            _ => {}
        }
        Ok(())
    }

    fn number(&mut self) -> Result<i64> {
        let mut n = 0i64;
        while let Some(c @ b'0'..=b'9') = self.peek() {
            // (the limit is that of Perl)
            if n >= 0x7ff_ffff_ffff_ffff / 10 * 16 {
                return Err("pack/unpack repeat count overflow".into());
            }
            n = n * 10 + i64::from(c - b'0');
            self.pos += 1;
        }
        Ok(n)
    }

    /// Size of the data described by the rest of the template.
    fn measure(&mut self) -> Result<i64> {
        let action = self.action;
        let mut total = 0i64;
        while let Some(sym) = self.next()? {
            if sym.count == Count::Star {
                return Err(format!("Within []-length '*' not allowed in {action}").into());
            }
            let mut len = sym.len;
            let mut size = sym.size() as i64;
            if size == 0 {
                size = 1;
                match (sym.code, sym.native) {
                    (b'U' | b'W' | b'w' | b'a' | b'A' | b'Z' | b'x', false) => {}
                    (b'@' | b'.', _) | (b'/' | b'u', false) => {
                        let c = sym.code as char;
                        return Err(format!("Within []-length '{c}' not allowed in {action}").into());
                    }
                    (b'(', _) => {
                        let mut inner = self.inner(&sym);
                        size = inner.measure()?;
                        self.comma = inner.comma;
                    }
                    (b'X', native) => {
                        if native {
                            len = total % len.max(1);
                        }
                        size = -1;
                        if total < len {
                            return Err(format!("'X' outside of string in {action}").into());
                        }
                    }
                    (b'x', true) => {
                        let over = total % len.max(1);
                        len = if over > 0 { len - over } else { 0 };
                    }
                    (b'b' | b'B', _) => len = (len + 7) / 8,
                    (b'h' | b'H', _) => len = (len + 1) / 2,
                    (c, _) => return Err(invalid_type(c, action)),
                }
            }
            total = total.saturating_add(len.saturating_mul(size));
        }
        Ok(total)
    }
}

fn invalid_type(code: u8, action: &str) -> Str {
    [b"Invalid type '", &[code][..], format!("' in {action}").as_bytes()].concat().into()
}

/// Position after the comment that starts at `i`.
fn end_of_comment(src: &[u8], i: usize) -> usize {
    src[i..].iter().position(|&b| b == b'\n').map_or(src.len(), |n| i + n + 1)
}

/// Position of the closing bracket for a group that starts before `i`.
fn group_end(src: &[u8], mut i: usize, end: u8) -> Result<usize> {
    let mut ends = vec![end];
    while let (Some(&c), Some(&end)) = (src.get(i), ends.last()) {
        match c {
            _ if c == end => {
                ends.pop();
                if ends.is_empty() {
                    return Ok(i);
                }
            }
            b'#' => {
                i = end_of_comment(src, i);
                continue;
            }
            b'(' => ends.push(b')'),
            b'[' => ends.push(b']'),
            _ => {}
        }
        i += 1;
    }
    let end = ends.last().map_or(')', |&c| c as char);
    Err(format!("No group ending character '{end}' found in template").into())
}

// ---- unpack --------------------------------------------------------------------

struct Unpacker<'d> {
    data: Cow<'d, [u8]>,
    pos: usize,
    /// The data is in UTF-8. (Perhaps it was converted, because the template needs this.)
    wide: bool,
    /// The data was already in UTF-8.
    was_wide: bool,
    /// Items are made of characters instead of bytes (only if `wide`).
    chars: bool,
    /// Stop after the first value (scalar context).
    only_one: bool,
    out: Vec<Value>,
    /// Start of each group being processed
    starts: Vec<usize>,
}

/// Sum of values for `%`.
#[derive(Default)]
struct Checksum {
    bits: i64,
    int: u64,
    float: f64,
}

impl Checksum {
    fn add(&mut self, v: &Value) {
        match v {
            Value::Num(n) => self.float += n,
            _ if self.bits > 64 => self.float += v.to_num(),
            _ => self.int = self.int.wrapping_add(num::to_uv(v)),
        }
    }

    fn result(&self, code: u8) -> Value {
        let is_float = matches!(code, b'f' | b'F' | b'd');
        if is_float || (self.bits > 64 && b"cCsSiIlLnNUWvVqQjJ".contains(&code)) {
            let range = 2f64.powi(self.bits.clamp(0, 2000) as i32);
            let mut n = self.float;
            while n < 0.0 && n + range != n {
                n += range;
            }
            Value::Num((n / range).fract() * range)
        } else if self.bits < 64 {
            Value::uint(self.int & ((1 << self.bits) - 1))
        } else {
            Value::uint(self.int)
        }
    }
}

impl<'d> Unpacker<'d> {
    fn run(template: &[u8], data: &'d [u8], was_wide: bool, only_one: bool) -> Result<Vec<Value>> {
        let mut wide = was_wide;
        let mut first = true;
        let mut i = 0;
        // "U" at the start or "U0" anywhere requires UTF-8
        while i < template.len() {
            match template[i] {
                b'#' => {
                    i = end_of_comment(template, i);
                    continue;
                }
                b'U' if first || template.get(i + 1) == Some(&b'0') => {
                    wide = true;
                    break;
                }
                b'U' => {}
                _ => first = false,
            }
            i += 1;
        }
        let mut u = Unpacker {
            data: if wide && !was_wide { utf8::upgrade(data).into() } else { data.into() },
            pos: 0,
            wide,
            was_wide,
            chars: wide && !first,
            only_one,
            out: Vec::new(),
            starts: vec![0],
        };
        u.items(&mut Template::new(template, "unpack"))?;
        Ok(u.out)
    }

    fn rest(&self) -> usize {
        self.data.len() - self.pos
    }

    /// Process the items of a template or group.
    fn items(&mut self, t: &mut Template) -> Result<()> {
        let first_out = self.out.len();
        let mut sum: Option<Checksum> = None;
        while let Some(mut sym) = t.next()? {
            if self.only_one && self.out.len() == first_out + 1 {
                break;
            }
            let mut len = if sym.count == Count::Star { self.data.len() as i64 } else { sym.len };
            let mut count = sym.count;
            let mut explicit = true;
            if sym.code == b'%' {
                let bits = if count == Count::None { 16 } else { len };
                sum = Some(Checksum { bits, ..Checksum::default() }).filter(|s| s.bits != 0);
                continue;
            }
            loop {
                let beyond = self.pos >= self.data.len();
                self.item(t, &sym, len, count, explicit, &mut sum)?;
                if let Some(s) = sum.take() {
                    self.out.push(s.result(sym.code));
                }
                if !t.slash {
                    break;
                }
                // the last value is the count for the next item
                if self.out.len() <= first_out {
                    return Ok(());
                }
                sym = match t.next()? {
                    None => return Err("Code missing after '/' in unpack".into()),
                    Some(s) if s.count == Count::Number => return Err("Count after length/code in unpack".into()),
                    Some(s) => s,
                };
                if beyond {
                    return Err("length/code after end of string in unpack".into());
                }
                len = self.out.pop().map_or(0, |v| num::to_iv(&num::numify_warn(&v, "unpack")));
                if len < 0 {
                    return Err("Negative '/' count in unpack".into());
                }
                // (Perl keeps the kind of count of the first item)
                count = if count == Count::Star { count } else { Count::Number };
                explicit = false;
            }
        }
        Ok(())
    }

    fn item(
        &mut self,
        t: &mut Template,
        sym: &Symbol,
        len: i64,
        count: Count,
        explicit: bool,
        sum: &mut Option<Checksum>,
    ) -> Result<()> {
        let star = count == Count::Star;
        let mut n = usize::try_from(len).unwrap_or(0);
        let size = if matches!(sym.code, b'U' | b'W' | b'w') { 1 } else { sym.size() };
        n = n.min(self.rest().checked_div(size).unwrap_or(n));
        if self.only_one && sum.is_none() && (size > 0 || sym.code == b'(') {
            n = n.min(1);
        }
        let chars = self.chars && !sym.native;
        match sym.code {
            b'(' => {
                let mut inner = t.inner(sym);
                self.starts.push(0);
                let mode = self.chars;
                for _ in 0..n {
                    inner.pos = 0;
                    self.chars = mode;
                    self.set_start(self.pos);
                    self.items(&mut inner)?;
                    // A "/" after the group is forgotten, but one that ended the group
                    // early, because there was no value, also counts for what follows.
                    t.slash = inner.slash;
                    if self.pos == self.data.len() && sym.count == Count::Star {
                        break; // no way to continue
                    }
                }
                self.chars = mode;
                self.starts.pop();
                t.comma = inner.comma;
            }
            b'.' => {
                let from = if star { 0 } else { self.group_start(n, self.pos) };
                let (a, b) = (from.min(self.pos), from.max(self.pos));
                let dist = if chars { char_count(&self.data[a..b]) } else { b - a };
                self.out.push(Value::Int(if from <= self.pos { dist as i64 } else { -(dist as i64) }));
            }
            b'@' => {
                self.pos = self.start();
                self.skip(n, chars, '@')?;
            }
            b'x' => {
                if sym.native {
                    let unit = n.max(1);
                    let at = if self.chars { char_count(&self.data[..self.pos]) } else { self.pos };
                    n = (unit - at % unit) % unit;
                }
                self.skip(n, self.chars, 'x')?;
            }
            b'X' => self.back_up(n, sym.native)?,
            b'a' | b'A' | b'Z' => self.string(sym.code, n, star, sum)?,
            b'b' | b'B' | b'h' | b'H' => self.digits(sym.code, n, star, sum),
            // (these can also have no length because there is no more data)
            b'C' if n == 0 => {
                if explicit {
                    self.chars = self.wide; // "C0": back to characters
                }
            }
            b'U' if n == 0 => {
                if explicit && !star {
                    if !self.wide {
                        return Err("U0 mode on a byte string".into());
                    }
                    self.chars = false; // "U0": the bytes of the UTF-8 encoding
                }
            }
            b'U' => self.code_points(n, sum),
            b'W' => {
                for _ in 0..n.min(self.rest()) {
                    let Some(c) = self.character() else { break };
                    emit(&mut self.out, sum, Value::uint(c));
                }
            }
            b'w' => self.compressed(n)?,
            b'u' => self.uudecode(sum),
            b'/' => return Err("'/' must follow a numeric type in unpack".into()),
            _ if sym.size() > 0 => self.numbers(sym, n, sum),
            c => return Err(invalid_type(c, "unpack")),
        }
        Ok(())
    }

    fn start(&self) -> usize {
        self.starts.last().copied().unwrap_or(0)
    }

    fn set_start(&mut self, pos: usize) {
        if let Some(s) = self.starts.last_mut() {
            *s = pos;
        }
    }

    /// Start of the `n`th innermost group (`.2`); 0 for the current position.
    fn group_start(&self, n: usize, pos: usize) -> usize {
        match n {
            0 => pos,
            _ if n <= self.starts.len() => self.starts[self.starts.len() - n],
            _ => 0,
        }
    }

    /// Move forward.
    fn skip(&mut self, n: usize, chars: bool, code: char) -> Result<()> {
        let outside = || Err(format!("'{code}' outside of string in unpack").into());
        if chars {
            for _ in 0..n {
                if self.pos >= self.data.len() {
                    return outside();
                }
                self.pos += utf8::char_len(self.data[self.pos]);
            }
            self.pos = self.pos.min(self.data.len());
        } else if n > self.rest() {
            return outside();
        } else {
            self.pos += n;
        }
        Ok(())
    }

    /// Move back by a number of bytes or characters, or to a multiple of it.
    fn back_up(&mut self, n: usize, align: bool) -> Result<()> {
        match back_up(&self.data[..self.pos], n, align, self.chars) {
            Some(pos) => self.pos = pos,
            None => return Err("'X' outside of string in unpack".into()),
        }
        Ok(())
    }

    /// The next byte, which may be encoded as UTF-8. Characters that don't fit set `wrapped`.
    fn byte_or(&mut self, wrapped: &mut bool) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        if !self.chars || b < 0x80 {
            self.pos += 1;
            return Some(b);
        }
        let (c, len) = utf8::decode_char(&self.data[self.pos..]);
        self.pos += len;
        let c = c.unwrap_or(0);
        *wrapped |= c > 0xff;
        Some(c as u8)
    }

    /// The next byte for the format `code`.
    fn byte(&mut self, code: u8) -> Option<u8> {
        let mut wrapped = false;
        let b = self.byte_or(&mut wrapped);
        if wrapped {
            warn(format!("Character in '{}' format wrapped in unpack\n", char::from(code)));
        }
        b
    }

    /// The next bytes: `None` (without moving) if there aren't enough.
    fn bytes<const N: usize>(&mut self, code: u8) -> Option<[u8; N]> {
        let start = self.pos;
        let mut b = [0; N];
        let mut wrapped = false;
        for x in &mut b {
            match self.byte_or(&mut wrapped) {
                Some(v) => *x = v,
                None => {
                    self.pos = start;
                    return None;
                }
            }
        }
        if wrapped {
            warn_wrapped(code, "unpack");
        }
        Some(b)
    }

    /// The next byte or, if processing characters, the next character.
    fn character(&mut self) -> Option<u64> {
        if !self.chars {
            return self.byte(b'W').map(u64::from);
        }
        let rest = self.data.get(self.pos..).filter(|d| !d.is_empty())?;
        let (c, len) = decode(rest);
        self.pos += len;
        Some(c)
    }

    /// `a`, `A` and `Z`
    fn string(&mut self, code: u8, n: usize, star: bool, sum: &mut Option<Checksum>) -> Result<()> {
        if let Some(sum) = sum {
            for _ in 0..n.min(self.rest()) {
                let Some(c) = self.character() else { break };
                sum.add(&Value::uint(c));
            }
            return Ok(());
        }
        let mut len = n.min(self.rest());
        if self.chars {
            let s = &self.data[self.pos..];
            len = 0;
            for _ in 0..n {
                let Some(&b) = s.get(len) else { break };
                len += utf8::char_len(b);
            }
            len = len.min(s.len());
        }
        let s = &self.data[self.pos..self.pos + len];
        let val = match code {
            b'Z' => {
                // strip everything after the first null
                let end = s.iter().position(|&b| b == 0);
                if let (true, Some(i)) = (star, end) {
                    len = i + 1; // (exact for "Z*")
                }
                &s[..end.unwrap_or(s.len())]
            }
            b'A' if self.chars && self.was_wide => {
                // (all white space of Unicode)
                let spaces = properties::lookup(b"space", false).unwrap_or_default();
                let mut end = s.len();
                while end > 0 {
                    let start = utf8::char_start(s, end - 1);
                    let c = utf8::decode_char(&s[start..end]).0.unwrap_or(u64::MAX);
                    if c != 0 && !u32::try_from(c).is_ok_and(|c| properties::contains(&spaces, c)) {
                        break;
                    }
                    end = start;
                }
                &s[..end]
            }
            b'A' => {
                // strip nulls and spaces at the end
                let end = s.iter().rposition(|&b| !matches!(b, 0 | b' ' | b'\t'..=b'\r'));
                &s[..end.map_or(0, |i| i + 1)]
            }
            _ => s,
        };
        let val = if self.chars && self.was_wide {
            Value::Str(Str::utf8(val))
        } else if self.chars {
            Value::from(utf8::downgrade(val).ok_or("Wide character in unpack")?)
        } else {
            Value::from(val)
        };
        self.out.push(val);
        self.pos += len;
        Ok(())
    }

    /// `b`, `B`, `h` and `H`
    fn digits(&mut self, code: u8, n: usize, star: bool, sum: &mut Option<Checksum>) {
        let bits = if matches!(code, b'b' | b'B') { 1 } else { 4 };
        let per_byte = 8 / bits;
        let max = self.rest() * per_byte;
        let n = if star { max } else { n.min(max) };
        let low_first = matches!(code, b'b' | b'h');
        let mut out = Vec::with_capacity(n);
        let mut byte = 0;
        for i in 0..n {
            let k = i % per_byte;
            if k == 0 {
                match self.byte(code) {
                    Some(b) => byte = b,
                    None => break,
                }
            }
            let shift = bits * if low_first { k } else { per_byte - 1 - k };
            let d = byte >> shift & ((1 << bits) - 1);
            out.push(b"0123456789abcdef"[usize::from(d)]);
        }
        match sum {
            // (the number of bits that are set)
            Some(sum) if bits == 1 => sum.add(&Value::from(out.iter().filter(|&&b| b == b'1').count())),
            Some(_) => {}
            None => self.out.push(out.into()),
        }
    }

    /// `U`
    fn code_points(&mut self, n: usize, sum: &mut Option<Checksum>) {
        for _ in 0..n.min(self.rest()) {
            if self.pos >= self.data.len() {
                break;
            }
            if self.chars {
                // each byte of the encoding is itself encoded as a character
                let start = self.pos;
                let mut wrapped = false;
                let Some(first) = self.byte_or(&mut wrapped) else { break };
                let mut b = vec![first];
                b.extend((1..utf8::char_len(first)).map_while(|_| self.byte_or(&mut wrapped)));
                if wrapped {
                    warn_wrapped(b'U', "unpack");
                }
                if b.len() < utf8::char_len(first) {
                    self.pos = start;
                    break;
                }
                emit(&mut self.out, sum, Value::uint(decode(&b).0));
            } else {
                let (c, len) = decode(&self.data[self.pos..]);
                self.pos += len;
                emit(&mut self.out, sum, Value::uint(c));
            }
        }
    }

    /// Integers and floating point numbers of a fixed size.
    fn numbers(&mut self, sym: &Symbol, n: usize, sum: &mut Option<Checksum>) {
        if sum.is_none() {
            self.out.reserve(n);
        }
        macro_rules! read {
            ($t:ty) => {{
                let Some(b) = self.bytes(sym.code) else { break };
                if sym.is_big() { <$t>::from_be_bytes(b) } else { <$t>::from_le_bytes(b) }
            }};
        }
        for _ in 0..n {
            let v = match (sym.code, sym.native) {
                (b'c' | b'C', _) if self.chars => {
                    // (these can be any characters)
                    let Some(c) = self.character() else { break };
                    if c >= 0x80 && sym.code == b'c' { Value::Int(c as i64 - 0x100) } else { Value::uint(c) }
                }
                (b'c', _) => Value::from(read!(i8)),
                (b'C', _) => Value::from(read!(u8)),
                (b's', _) | (b'n' | b'v', true) => Value::from(read!(i16)),
                (b'S' | b'n' | b'v', _) => Value::from(read!(u16)),
                (b'l', true) | (b'q' | b'j', _) => Value::from(read!(i64)),
                (b'L', true) | (b'Q' | b'J', _) => Value::from(read!(u64)),
                (b'i' | b'l', _) | (b'N' | b'V', true) => Value::from(read!(i32)),
                (b'f', _) => Value::from(read!(f32)),
                (b'd' | b'F', _) => Value::from(read!(f64)),
                _ => Value::from(read!(u32)),
            };
            emit(&mut self.out, sum, v);
        }
    }

    /// `w`: integers with 7 bits in each byte, the high bit being set in all but the last.
    fn compressed(&mut self, n: usize) -> Result<()> {
        for _ in 0..n {
            if self.pos >= self.data.len() {
                break;
            }
            let mut digits = Vec::new(); // (in base 128)
            loop {
                let Some(b) = self.byte(b'w') else {
                    return Err("Unterminated compressed integer in unpack".into());
                };
                digits.push(b & 0x7f);
                if b < 0x80 {
                    break;
                }
            }
            self.out.push(if digits.len() <= 8 {
                Value::uint(digits.iter().fold(0, |v, &d| v << 7 | u64::from(d)))
            } else {
                Value::from(convert_base(&digits, 128, 10).iter().map(|d| d + b'0').collect::<Vec<u8>>())
            });
        }
        Ok(())
    }

    /// `u`: uuencoded text
    fn uudecode(&mut self, sum: &Option<Checksum>) {
        let has_room = self.rest() * 3 / 4 > 0;
        let mut out = Vec::new();
        while self.data.get(self.pos) != Some(&b' ') {
            let Some(len) = self.uu_digit() else { break };
            let mut len = len as usize;
            while len > 0 {
                let group = (0..4).fold(0, |v, _| v << 6 | self.uu_digit().unwrap_or(0));
                let n = len.min(3);
                out.extend_from_slice(&group.to_be_bytes()[1..1 + n]);
                len -= n;
            }
            if self.data.get(self.pos) == Some(&b'\n') {
                self.pos += 1;
            } else if self.data.get(self.pos + 1) == Some(&b'\n') {
                self.pos += 2; // possible checksum byte
            }
        }
        if sum.is_some() {
            return;
        }
        if !has_room {
            // Perl doesn't initialize the string if it expects no data
            if out.is_empty() {
                return self.out.push(Value::Undef);
            }
            num::warn_undef("unpack");
        }
        self.out.push(out.into());
    }

    /// The next digit of uuencoded text.
    fn uu_digit(&mut self) -> Option<u32> {
        let c = *self.data.get(self.pos).filter(|c| (b' '..b'a').contains(*c))?;
        self.pos += 1;
        Some(u32::from(c - b' ') & 0x3f)
    }
}

/// Decode the character at the start of (non-empty) data, with a warning and the result 0 if
/// it is malformed. Also returns its length.
fn decode(d: &[u8]) -> (u64, usize) {
    let (c, len) = utf8::decode_char(d);
    if c.is_none() {
        utf8::warn_malformed(d, "unpack");
    }
    (c.unwrap_or(0), len)
}

/// The lowest bytes of the characters of a string, and the indices of those that have more.
fn low_bytes(s: &Str) -> (Cow<'static, [u8]>, Vec<usize>) {
    let wide = s.chars().enumerate().filter(|(_, c)| *c > 0xff).map(|(i, _)| i).collect();
    (s.chars().map(|c| c as u8).collect(), wide)
}

/// The characters of a string for the formats that convert digits to bits. Those that are no letters count by
/// their lowest bits.
fn digit_bytes(s: &Str) -> Cow<'_, [u8]> {
    if !s.is_utf8() {
        return Cow::Borrowed(s);
    }
    s.chars().map(|c| if c > 0xff { c as u8 & 15 } else { c as u8 }).collect()
}

/// Characters above 0xff were used as bytes.
fn warn_wrapped(code: u8, action: &str) {
    warn(format!("Character(s) in '{}' format wrapped in {action}\n", char::from(code)));
}

/// Return a value, or add it to the checksum.
fn emit(out: &mut Vec<Value>, sum: &mut Option<Checksum>, v: Value) {
    match sum {
        Some(s) => s.add(&v),
        None => out.push(v),
    }
}

/// Number of characters in UTF-8 text.
fn char_count(d: &[u8]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < d.len() {
        i += utf8::char_len(d[i]);
        n += 1;
    }
    n
}

/// Position when going back from the end of `d` by `n` bytes or characters, or to a
/// multiple of `n`. `None` if this is before the start.
fn back_up(d: &[u8], n: usize, align: bool, chars: bool) -> Option<usize> {
    if !chars {
        return d.len().checked_sub(if align { d.len() % n.max(1) } else { n });
    }
    let n = if align { char_count(d) % n.max(1) } else { n };
    let mut pos = d.len();
    for _ in 0..n {
        pos = d[..pos].iter().rposition(|&b| !utf8::is_continuation(b))?;
    }
    Some(pos)
}

/// Convert a number given by its digits (the most significant first) to another base,
/// without leading zeros.
fn convert_base(digits: &[u8], from: u32, to: u32) -> Vec<u8> {
    let mut digits = digits.to_vec();
    let mut out = Vec::new();
    while digits.iter().any(|&d| d != 0) {
        let mut rest = 0;
        for d in &mut digits {
            let v = rest * from + u32::from(*d);
            *d = (v / to) as u8;
            rest = v % to;
        }
        out.push(rest as u8);
    }
    out.reverse();
    out
}

// ---- pack ----------------------------------------------------------------------

struct Packer<'a> {
    out: Vec<u8>,
    /// The output is UTF-8 (`SvUTF8`).
    wide: bool,
    /// Bytes are written as characters (only if `wide`).
    chars: bool,
    /// Arguments that weren't used yet
    args: &'a [&'a Value],
    /// The number of all arguments, and the index of those that were used as a number
    count: usize,
    numbers: Vec<usize>,
    /// Start of each group being processed
    starts: Vec<usize>,
}

impl<'a> Packer<'a> {
    fn new(args: &'a [&'a Value]) -> Packer<'a> {
        let count = args.len();
        Packer { out: Vec::new(), wide: false, chars: false, args, count, numbers: Vec::new(), starts: vec![0] }
    }

    fn run(&mut self, t: &mut Template) -> Result<()> {
        let mut next = t.next()?;
        if t.level == 0 && next.as_ref().is_some_and(|s| s.code == b'U') {
            self.wide = true;
        }
        self.set_start(self.out.len());
        while let Some(sym) = next {
            let mut len = match sym.count {
                Count::Star if b"@Xxu".contains(&sym.code) => 0,
                Count::Star => self.args.len(),
                _ => usize::try_from(sym.len).unwrap_or(usize::MAX),
            };
            let slash = t.slash;
            next = t.next()?;
            let mut count_arg = None;
            if slash {
                let Some(item) = &mut next else { return Err("Code missing after '/' in pack".into()) };
                let n = self.slash_count(item);
                item.count = Count::Number;
                item.len = n as i64;
                count_arg = Some(Value::from(n));
            }
            // the output of a single item can't be larger than this
            if len > i32::MAX as usize && matches!(sym.code, b'x' | b'@' | b'a' | b'A' | b'Z') {
                return Err("Out of memory!".into());
            }
            if sym.code == b'C' && len == 0 {
                self.chars = self.wide; // "C0"
            } else if sym.code == b'U' && len == 0 {
                self.upgrade(); // "U0"
                self.chars = false;
            } else {
                if sym.size() > 0 {
                    len = len.min(usize::try_from(1_u64 << 40).unwrap_or(usize::MAX >> 4));
                }
                self.item(t, &sym, len, count_arg)?;
            }
        }
        Ok(())
    }

    /// Value of the length item in `n/a*`.
    fn slash_count(&self, item: &Symbol) -> usize {
        let len = usize::try_from(item.len).unwrap_or(0);
        if matches!(item.code, b'a' | b'A' | b'Z') {
            if item.count == Count::Number {
                return len;
            }
            if self.args.first().is_some_and(|v| v.is_undef()) {
                num::warn_undef("pack");
            }
            self.args.first().map_or(0, |v| v.to_str().char_count()) + usize::from(item.code == b'Z')
        } else if item.count == Count::Number {
            len.min(self.args.len())
        } else {
            self.args.len()
        }
    }

    /// The next argument. An empty string (or 0) if there is none.
    fn arg(&mut self, count: &Option<Value>) -> Option<Cow<'_, Value>> {
        if let Some(count) = count {
            return Some(Cow::Owned(count.clone()));
        }
        let (first, rest) = self.args.split_first()?;
        self.args = rest;
        Some(Cow::Borrowed(first))
    }

    /// The next argument as a number.
    fn number(&mut self, count: &mut Option<Value>, code: u8) -> Result<Value> {
        let is_object = count.is_none() && self.args.first().is_some_and(|v| v.is_ref());
        if is_object {
            self.numbers.push(self.count - self.args.len());
        }
        let Some(v) = self.arg(count) else { return Ok(Value::Int(0)) };
        if let Some(n) = num::special(&v) {
            let n = num::fmt_num(n);
            return Err(if code == b'w' {
                format!("Cannot compress {n} in pack")
            } else {
                format!("Cannot pack {n} with '{}'", code as char)
            }
            .into());
        }
        check_number(&v, "pack");
        Ok(v.into_owned())
    }

    fn text(&mut self, count: &mut Option<Value>) -> Str {
        let Some(v) = self.arg(count) else { return Str::EMPTY };
        if v.is_undef() {
            warn_undefined(&v, "pack");
        }
        v.to_str()
    }

    fn set_start(&mut self, pos: usize) {
        if let Some(s) = self.starts.last_mut() {
            *s = pos;
        }
    }

    /// Add bytes.
    fn push(&mut self, b: &[u8]) {
        if self.chars {
            self.out.extend_from_slice(&utf8::upgrade(b));
        } else {
            self.out.extend_from_slice(b);
        }
    }

    /// Convert the output to UTF-8.
    fn upgrade(&mut self) {
        if !self.wide {
            for s in &mut self.starts {
                *s += self.out[..*s].iter().filter(|&&b| b >= 0x80).count();
            }
            self.out = utf8::upgrade(&self.out);
            self.wide = true;
        }
    }

    fn item(&mut self, t: &mut Template, sym: &Symbol, len: usize, mut count: Option<Value>) -> Result<()> {
        let star = sym.count == Count::Star;
        let chars = self.chars && !sym.native;
        match sym.code {
            b'(' => {
                let mut inner = t.inner(sym);
                self.starts.push(0);
                let mut now_chars = self.chars;
                t.slash = count.is_some();
                for _ in 0..len {
                    inner.pos = 0;
                    self.chars = now_chars;
                    let was_wide = self.wide;
                    self.run(&mut inner)?;
                    now_chars |= self.wide != was_wide;
                    // A "/" after the item that follows the group is forgotten. If the group
                    // isn't used at all, its own "/" is taken for that of the next item.
                    t.slash = inner.slash;
                    if star && self.args.is_empty() {
                        break; // no way to continue
                    }
                }
                self.chars = now_chars;
                self.starts.pop();
                t.comma = inner.comma;
            }
            b'.' => {
                let from = match len {
                    _ if star => 0,
                    0 => self.out.len(),
                    n if n <= self.starts.len() => self.starts[self.starts.len() - n],
                    _ => 0,
                };
                let to = num::to_iv(&self.number(&mut count, b'.')?);
                self.move_to(from, to, chars, '.')?;
            }
            b'@' => {
                let start = self.starts.last().copied().unwrap_or(0);
                self.move_to(start, len as i64, chars, '@')?;
            }
            b'x' => {
                let mut n = len;
                if sym.native {
                    let unit = n.max(1);
                    let at = if self.chars { char_count(&self.out) } else { self.out.len() };
                    n = (unit - at % unit) % unit;
                }
                self.out.extend(std::iter::repeat_n(0, n));
            }
            b'X' => match back_up(&self.out, len, sym.native, self.chars) {
                Some(pos) => self.truncate(pos),
                None => return Err("'X' outside of string in pack".into()),
            },
            b'a' | b'A' | b'Z' => {
                let s = self.text(&mut count);
                let null = usize::from(sym.code == b'Z');
                let total = s.char_count();
                let len = if star { total + null } else { len };
                let n = total.min(len.saturating_sub(null));
                self.push_text(sym.code, &s.slice(..s.byte_position(n)));
                let pad = if sym.code == b'A' { b' ' } else { 0 };
                self.out.extend(std::iter::repeat_n(pad, len - n));
            }
            b'b' | b'B' | b'h' | b'H' => {
                let s = self.text(&mut count);
                let digits = digit_bytes(&s);
                self.digits(sym.code, &digits, if star { digits.len() } else { len });
            }
            b'U' | b'W' => {
                for _ in 0..len {
                    let c = num::to_uv(&self.number(&mut count, sym.code)?);
                    self.character(sym.code, c)?;
                }
            }
            b'w' => {
                for _ in 0..len {
                    self.compress(&mut count)?;
                }
            }
            b'u' => {
                let s = self.text(&mut count);
                self.uuencode(&s, len);
            }
            b'%' => return Err("'%' may not be used in pack".into()),
            _ if sym.size() > 0 => {
                for _ in 0..len {
                    self.pack_number(sym, &mut count)?;
                }
            }
            c => return Err(invalid_type(c, "pack")),
        }
        Ok(())
    }

    /// Move to a position relative to another, filling up with nulls or truncating.
    fn move_to(&mut self, from: usize, offset: i64, chars: bool, code: char) -> Result<()> {
        let outside = || format!("'{code}' outside of string in pack");
        if !chars {
            let to = from as i64 + offset;
            match usize::try_from(to) {
                Err(_) => return Err(outside().into()),
                Ok(to) if to > i32::MAX as usize => return Err("Out of memory!".into()),
                Ok(to) if to > self.out.len() => self.out.resize(to, 0),
                Ok(to) => self.truncate(to),
            }
        } else if offset < 0 {
            let n = usize::try_from(offset.unsigned_abs()).unwrap_or(usize::MAX);
            let to = back_up(&self.out[..from], n, false, true).ok_or_else(outside)?;
            self.truncate(to);
        } else {
            let (mut to, mut n) = (from, offset);
            while n > 0 && to < self.out.len() {
                to += utf8::char_len(self.out[to]);
                n -= 1;
            }
            if n > i64::from(i32::MAX) {
                return Err("Out of memory!".into());
            }
            self.truncate(to);
            self.out.extend(std::iter::repeat_n(0, n as usize));
        }
        Ok(())
    }

    fn truncate(&mut self, len: usize) {
        self.out.truncate(len);
        // make sure that groups don't start after the end
        for s in &mut self.starts {
            *s = (*s).min(self.out.len());
        }
    }

    /// Add a string.
    fn push_text(&mut self, code: u8, s: &Str) {
        if !s.is_utf8() {
            return self.push(s);
        }
        if !self.wide {
            self.upgrade();
            self.chars = true;
        }
        if self.chars {
            self.out.extend_from_slice(s);
        } else {
            let (bytes, wide) = low_bytes(s);
            if !wide.is_empty() {
                warn_wrapped(code, "pack");
            }
            self.out.extend_from_slice(&bytes);
        }
    }

    /// `b`, `B`, `h` and `H`: `len` is the number of digits.
    fn digits(&mut self, code: u8, s: &[u8], len: usize) {
        let bits = if matches!(code, b'b' | b'B') { 1 } else { 4 };
        let per_byte = 8 / bits;
        let low_first = matches!(code, b'b' | b'h');
        for chunk in s[..s.len().min(len)].chunks(per_byte) {
            let byte = chunk.iter().enumerate().fold(0u8, |v, (k, &c)| {
                let d = match c {
                    _ if bits == 1 => c & 1,
                    _ if c.is_ascii_alphabetic() => (c + 9) & 15,
                    _ => c & 15,
                };
                let shift = bits * if low_first { k } else { per_byte - 1 - k };
                v | d << shift
            });
            self.push(&[byte]);
        }
        let done = s.len().min(len).div_ceil(per_byte);
        self.out.extend(std::iter::repeat_n(0, len.div_ceil(per_byte) - done));
    }

    /// `U` and `W`
    fn character(&mut self, code: u8, c: u64) -> Result<()> {
        if code == b'W' && c > 255 && !self.wide {
            self.upgrade();
            self.chars = true;
        }
        if code == b'W' && !self.chars {
            if c > 255 {
                warn("Character in 'W' format wrapped in pack\n");
            }
            self.out.push(c as u8);
            return Ok(());
        }
        if c > MAX_CHAR {
            return Err(format!(
                "Use of code point 0x{c:X} is not allowed; the permissible max is 0x{MAX_CHAR:X}"
            )
            .into());
        }
        let mut b = Vec::new();
        utf8::push_char(&mut b, c);
        if code == b'W' {
            self.out.extend_from_slice(&b);
        } else {
            self.push(&b);
        }
        Ok(())
    }

    /// `w`: an integer of any size in the notation of BER.
    fn compress(&mut self, count: &mut Option<Value>) -> Result<()> {
        let arg = self.arg(count).map_or(Value::Int(0), Cow::into_owned);
        self.number(&mut Some(arg.clone()), b'w')?;
        let n = arg.to_num();
        if n < 0.0 {
            return Err("Cannot compress negative numbers in pack".into());
        }
        let mut digits = match &arg {
            // a string with too many digits for an integer
            Value::Str(s) if n >= TWO_64 => {
                let s = s.trim_ascii();
                let s = s.strip_prefix(b"+").unwrap_or(s);
                if s.is_empty() || !s.iter().all(u8::is_ascii_digit) {
                    return Err("Can only compress unsigned integers in pack".into());
                }
                let digits: Vec<u8> = s.iter().map(|b| b - b'0').collect();
                convert_base(&digits, 10, 128)
            }
            Value::Num(_) if n >= TWO_64 => {
                let mut n = n.floor();
                let mut digits = Vec::new();
                while n > 0.0 {
                    let next = (n / 128.0).floor();
                    digits.push((n - next * 128.0) as u8);
                    n = next;
                }
                digits.reverse();
                digits
            }
            _ => {
                let mut n = num::to_uv(&arg.numify());
                let mut digits = Vec::new();
                while n > 0 {
                    digits.push(n as u8 & 0x7f);
                    n >>= 7;
                }
                digits.reverse();
                digits
            }
        };
        if digits.is_empty() {
            digits.push(0);
        }
        let last = digits.len() - 1;
        for d in &mut digits[..last] {
            *d |= 0x80;
        }
        self.push(&digits);
        Ok(())
    }

    /// `u`: lines of `len` bytes
    fn uuencode(&mut self, s: &Str, len: usize) {
        let mut len = if len <= 2 { 45 } else { len / 3 * 3 };
        if len >= 64 {
            warn("Field too wide in 'u' format in pack\n");
            len = 63;
        }
        let code = |v: u32| match v as u8 & 0x3f {
            0 => b'`',
            v => v + b' ',
        };
        let (s, wide) = if s.is_utf8() { low_bytes(s) } else { (Cow::Borrowed(&s[..]), Vec::new()) };
        for (i, line) in s.chunks(len).enumerate() {
            if wide.iter().any(|at| (i * len..(i + 1) * len).contains(at)) {
                warn_wrapped(b'u', "pack");
            }
            let mut out = vec![code(line.len() as u32)];
            for c in line.chunks(3) {
                let at = |i: usize| u32::from(c.get(i).copied().unwrap_or(0));
                let v = at(0) << 16 | at(1) << 8 | at(2);
                out.extend([code(v >> 18), code(v >> 12), code(v >> 6), code(v)]);
            }
            out.push(b'\n');
            self.push(&out);
        }
    }

    /// Integers and floating point numbers of a fixed size.
    fn pack_number(&mut self, sym: &Symbol, count: &mut Option<Value>) -> Result<()> {
        if matches!(sym.code, b'f' | b'd' | b'F') {
            let v = self.arg(count).map_or(0.0, |v| {
                check_float(&v, "pack");
                v.to_num()
            });
            let mut b = if sym.code == b'f' { to_f32(v).to_le_bytes().to_vec() } else { v.to_le_bytes().to_vec() };
            if sym.is_big() {
                b.reverse();
            }
            self.push(&b);
            return Ok(());
        }
        let v = self.number(count, sym.code)?;
        let n = match sym.code {
            b'c' | b'C' | b's' | b'i' | b'l' | b'q' | b'j' | b'n' | b'v' => num::to_iv(&v),
            _ => num::to_uv(&v) as i64,
        };
        let range = match sym.code {
            b'c' => -128..=127,
            b'C' => 0..=255,
            _ => i64::MIN..=i64::MAX,
        };
        if !range.contains(&n) {
            warn(format!("Character in '{}' format wrapped in pack\n", sym.code as char));
        }
        let mut b = n.to_le_bytes();
        let b = &mut b[..sym.size()];
        if sym.is_big() {
            b.reverse();
        }
        self.push(b);
        Ok(())
    }
}

/// Convert to single precision. Numbers that are too large become infinite, also if they
/// would be rounded to the largest number.
fn to_f32(n: f64) -> f32 {
    if n > f64::from(f32::MAX) {
        f32::INFINITY
    } else if n < f64::from(f32::MIN) {
        f32::NEG_INFINITY
    } else {
        n as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(template: &str, data: &[u8]) -> Vec<Value> {
        try_unpack(template, &data.into()).expect("valid template")
    }

    /// Compare lists by their text.
    fn check(got: &[Value], want: &str) {
        let got: Vec<String> = got.iter().map(|v| v.to_text()).collect();
        assert_eq!(got.join("|"), want);
    }

    #[test]
    fn unpack_lists() {
        check(&list("nC2a*", b"\x01\x02\x03\x04abc"), "258|3|4|abc");
        check(&list("x2 (A2 v)*", b"..a \x01\0bc\x02\0"), "a|1|bc|2");
        check(&list("n/a* C", b"\0\x03abc\x07"), "abc|7");
        check(&list("H4 b8 B8", b"\x1f\x2e\x03\x03"), "1f2e|11000000|00000011");
        check(&list("s>s<l>", b"\xff\xfe\xff\xfe\x80\0\0\0"), "-2|-257|-2147483648");
        check(&list("%32C*", b"abc"), "294");
        check(&list("C0U*", "\u{e9}\u{263a}".as_bytes()), "233|9786");
        // only complete items are returned
        check(&list("N*", b"\0\0\0\x01\0"), "1");
    }

    #[test]
    fn unpack_scalar() {
        assert_eq!(unpack1("N", b"\0\0\x01\0").to_num(), 256.0);
        assert!(unpack1("N", b"\0").is_undef());
        assert_eq!(unpack1("Z*", b"ab\0c").to_str(), b"ab"[..]);
        assert_eq!(try_unpack("x5", &"abc".into()).unwrap_err(), b"'x' outside of string in unpack"[..]);
        assert_eq!(unpack("x5", b"abc").len(), 0);
    }

    #[test]
    fn pack_values() {
        let args = |l: &[i64]| l.iter().map(|&i| Value::Int(i)).collect::<Vec<_>>();
        assert_eq!(pack("nvNV", &args(&[1, 2, 3, -1])), b"\0\x01\x02\0\0\0\0\x03\xff\xff\xff\xff"[..]);
        assert_eq!(pack("C0U*", &args(&[0xe9, 0x263a])), "\u{e9}\u{263a}".as_bytes());
        assert_eq!(pack("w*", &args(&[5, 300])), b"\x05\x82\x2c"[..]);
        assert_eq!(pack("H*", &[Value::from("1f2")]), b"\x1f\x20"[..]);
        assert_eq!(pack("a4 A4 Z*", &[Value::from("ab"), Value::from("cd"), Value::from("ef")]), b"ab\0\0cd  ef\0"[..]);
        assert_eq!(pack("n/a*", &[Value::from("abc")]), b"\0\x03abc"[..]);
        assert_eq!(pack("d>", &[Value::Num(1.5)]), b"\x3f\xf8\0\0\0\0\0\0"[..]);
        assert_eq!(try_pack("q y", &[]).unwrap_err(), b"Invalid type 'y' in pack"[..]);
    }
}
