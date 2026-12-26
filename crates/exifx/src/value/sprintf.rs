// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl's `sprintf`.
//!
//! Formats that aren't valid stay in the output as they are, and strings in the place of
//! numbers are converted by the usual rules of Perl. Warnings about both are given with
//! [`warn`], because ExifTool shows those of conversions to the user.

use super::{num, Str, Value};
use super::string::Joined;
use crate::unicode::utf8::MAX_CHAR;
use crate::value::{check_float, check_number, warn_undefined};
use crate::warnings::{collect_warnings, warn};

/// `sprintf($format, @args)`. The result is empty if there is an error.
pub fn sprintf(format: &[u8], args: &[Value]) -> Str {
    run(format, false, &args.iter().collect::<Vec<_>>()).unwrap_or_default()
}

/// Same as [`sprintf`], and returns the message of an error, which is fatal in Perl.
pub fn try_sprintf(format: &Str, args: &[Value]) -> Result<Str, Str> {
    run(format, format.is_utf8(), &args.iter().collect::<Vec<_>>())
}

/// The same for references to values, which may have a name in warnings.
pub fn try_sprintf_refs(format: &Str, args: &[&Value]) -> Result<Str, Str> {
    run(format, format.is_utf8(), args)
}

/// Format the arguments. The format is in UTF-8 if `utf8` is set, and then the result is, too.
fn run(format: &[u8], utf8: bool, args: &[&Value]) -> Result<Str, Str> {
    let mut f = Formatter {
        fmt: format,
        utf8,
        pos: 0,
        args,
        next: 0,
        converted: Vec::new(),
        unused_ok: false,
        out: if utf8 { Joined::from_start(Str::EMPTY.with_utf8(true)) } else { Joined::default() },
        uses: None,
    };
    f.run()?;
    Ok(f.out.finish())
}

/// Which arguments a format uses, by their index, and whether as text.
pub fn uses(format: &[u8], args: &[Value]) -> Vec<(usize, bool)> {
    let mut f = Formatter {
        fmt: format,
        utf8: false,
        pos: 0,
        args: &args.iter().collect::<Vec<_>>(),
        next: 0,
        converted: Vec::new(),
        unused_ok: true,
        out: Joined::default(),
        uses: Some(Vec::new()),
    };
    // (this is about nothing else)
    let _ = collect_warnings(|| f.run());
    f.uses.unwrap_or_default()
}

/// `sprintf` with arguments of any type: `strf!("%.2f mm", x)`.
#[macro_export]
macro_rules! strf {
    ($fmt:expr $(, $arg:expr)* $(,)?) => {
        $crate::value::sprintf::sprintf(::std::convert::AsRef::<[u8]>::as_ref($fmt), &[$($crate::value::Value::from($arg)),*])
    };
}

/// The largest number allowed in a format
const MAX_NUMBER: usize = usize::MAX >> 2;
/// Longer fields are an error. (Perl tries to allocate the memory.)
const MAX_FIELD: usize = i32::MAX as usize;

fn overflow() -> Str {
    "Integer overflow in format string for sprintf".into()
}

/// A conversion such as `%-5.2f`.
#[derive(Default)]
struct Spec {
    /// Number of the argument from 1, or 0 for the next one
    index: usize,
    /// "+" or a space, to be added to positive numbers
    plus: Option<u8>,
    left: bool,
    zero: bool,
    alt: bool,
    /// Separator for the numbers of a vector (`%vd`)
    vector: Option<Str>,
    width: usize,
    precision: Option<usize>,
    /// Size of the argument: "l", "h", "q" for "ll", "c" for "hh"...
    size: u8,
    conv: u8,
    /// There was no argument for the width or the separator
    missing: bool,
}

struct Formatter<'a> {
    fmt: &'a [u8],
    /// The format is in UTF-8
    utf8: bool,
    /// Position in the format
    pos: usize,
    args: &'a [&'a Value],
    /// Index of the next argument
    next: usize,
    /// Strings that were used as a number. There is only one warning for each.
    converted: Vec<usize>,
    /// Don't warn about arguments that aren't used: some were selected by their number, or
    /// there was an invalid conversion.
    unused_ok: bool,
    out: Joined,
    /// Which arguments have been used, and whether as text, if anybody wants to know.
    uses: Option<Vec<(usize, bool)>>,
}

impl Formatter<'_> {
    fn run(&mut self) -> Result<(), Str> {
        while self.pos < self.fmt.len() {
            let text = &self.fmt[self.pos..];
            let len = text.iter().position(|&b| b == b'%').unwrap_or(text.len());
            self.push_format(&text[..len]);
            self.pos += len;
            if len == text.len() {
                break;
            }
            let start = self.pos;
            self.pos += 1;
            let next = self.next;
            let mut spec = Spec::default();
            if self.parse(&mut spec)? && self.convert(&mut spec)? {
                if spec.missing {
                    warn("Missing argument in sprintf\n");
                }
            } else {
                // leave an invalid conversion as it is, and don't use any arguments
                self.next = next;
                self.unused_ok = true;
                self.invalid(start);
            }
        }
        if self.next < self.args.len() && !self.unused_ok {
            warn("Redundant argument in sprintf\n");
        }
        Ok(())
    }

    /// Copy a conversion that isn't valid to the output.
    fn invalid(&mut self, start: usize) {
        let end = self.pos.min(self.fmt.len());
        let text = &self.fmt[start..end];
        let mut msg = b"Invalid conversion in sprintf: ".to_vec();
        if text.len() > 1 && start + 1 < self.fmt.len() {
            msg.push(b'"');
            for &b in text {
                match b {
                    b' '..=b'~' => msg.push(b),
                    _ => msg.extend_from_slice(format!("\\{b:03o}").as_bytes()),
                }
            }
            msg.push(b'"');
        } else {
            msg.extend_from_slice(b"end of string");
        }
        msg.push(b'\n');
        warn(msg);
        // a "%" at the end may start another conversion
        self.pos = if text.len() > 1 && text.ends_with(b"%") { end - 1 } else { end };
        self.push_format(&self.fmt[start..self.pos]);
    }

    // ---- parsing --------------------------------------------------------------

    fn peek(&self) -> u8 {
        self.fmt.get(self.pos).copied().unwrap_or(0)
    }

    /// Skip the next character if it is `c`.
    fn eat(&mut self, c: u8) -> bool {
        let found = self.pos < self.fmt.len() && self.peek() == c;
        self.pos += usize::from(found);
        found
    }

    /// A number without leading zeros, or 0 if there is none.
    fn number(&mut self) -> Result<usize, Str> {
        let mut n = 0;
        while self.peek().is_ascii_digit() && (n > 0 || self.peek() != b'0') {
            if n > (MAX_NUMBER - 9) / 10 {
                return Err(overflow());
            }
            n = n * 10 + usize::from(self.peek() - b'0');
            self.pos += 1;
        }
        Ok(n)
    }

    /// Number of the argument after a "*": 0 for the next one, or `None` if it isn't valid.
    fn star_index(&mut self) -> Result<Option<usize>, Str> {
        let n = self.number()?;
        if n > 0 {
            let c = self.peek();
            self.pos += 1;
            if c != b'$' {
                return Ok(None);
            }
            self.unused_ok = true;
        }
        Ok(Some(n))
    }

    /// Position of an argument given by its number, or of the next one.
    fn arg_index(&mut self, index: usize) -> usize {
        if index > 0 {
            return index - 1;
        }
        self.next += 1;
        self.next - 1
    }

    /// Get an argument: `None` if there is none.
    fn arg(&mut self, index: usize) -> Option<&Value> {
        let i = self.arg_index(index);
        if let Some(uses) = &mut self.uses {
            uses.push((i, true));
        }
        self.args.get(i).copied()
    }

    /// Get an argument that is used as a number.
    fn arg_as_number(&mut self, index: usize, warn: fn(&Value)) -> Option<Value> {
        let i = self.arg_index(index);
        if let Some(uses) = &mut self.uses {
            uses.push((i, false));
        }
        let v = *self.args.get(i)?;
        // Perl remembers that a string was used as a number, and doesn't warn again
        if !matches!(v, Value::Str(_)) || !self.converted.contains(&i) {
            warn(v);
            self.converted.push(i);
        }
        Some(v.clone())
    }

    /// Width or precision given by an argument, and whether it is negative.
    fn int_arg(&mut self, index: usize, spec: &mut Spec) -> Result<(usize, bool), Str> {
        let Some(v) = self.arg_as_number(index, |v| check_number(v, "sprintf")) else {
            spec.missing = true;
            return Ok((0, false));
        };
        if let Value::Uint(_) = v.numify() {
            return Err(overflow());
        }
        let n = num::to_iv(&v);
        match usize::try_from(n.unsigned_abs()) {
            Ok(m) if m <= MAX_NUMBER => Ok((m, n < 0)),
            _ => Err(overflow()),
        }
    }

    /// Parse what follows a "%". False if it isn't valid.
    fn parse(&mut self, spec: &mut Spec) -> Result<bool, Str> {
        let n = self.number()?;
        if n > 0 && !self.eat(b'$') {
            spec.width = n; // (no flags are possible before a width)
        } else {
            if n > 0 {
                spec.index = n;
                self.unused_ok = true;
            }
            loop {
                match self.peek() {
                    b' ' => spec.plus = spec.plus.or(Some(b' ')),
                    b'+' => spec.plus = Some(b'+'),
                    b'-' => spec.left = true,
                    b'0' => spec.zero = true,
                    b'#' => spec.alt = true,
                    _ => break,
                }
                self.pos += 1;
            }
            if !self.parse_width(spec)? {
                return Ok(false);
            }
        }
        if self.eat(b'.') {
            if self.eat(b'*') {
                let Some(i) = self.star_index()? else { return Ok(false) };
                let (n, neg) = self.int_arg(i, spec)?;
                spec.precision = (!neg).then_some(n); // (a negative precision is ignored)
            } else {
                while self.eat(b'0') {}
                spec.precision = Some(self.number()?);
            }
        }
        spec.size = match self.peek() {
            b'L' | b'q' => b'q',
            c @ (b'l' | b'h' | b'V' | b'z' | b't' | b'j') => c,
            _ => 0,
        };
        self.pos += usize::from(spec.size != 0);
        if spec.size == b'l' && self.eat(b'l') {
            spec.size = b'q';
        } else if spec.size == b'h' && self.eat(b'h') {
            spec.size = b'c';
        }
        spec.conv = self.peek();
        self.pos += 1;
        Ok(true)
    }

    /// Parse `width`, `*`, `*2$` or one of these after `v`, `*v` or `*2$v`.
    fn parse_width(&mut self, spec: &mut Spec) -> Result<bool, Str> {
        loop {
            if self.eat(b'*') {
                let Some(i) = self.star_index()? else { return Ok(false) };
                if !self.eat(b'v') {
                    let (n, neg) = self.int_arg(i, spec)?;
                    spec.width = n;
                    spec.left |= neg;
                    return Ok(true);
                }
                if spec.vector.is_some() {
                    return Ok(false);
                }
                let sep = self.arg(i).map(string);
                spec.missing |= sep.is_none();
                spec.vector = Some(sep.unwrap_or_default());
            } else if self.eat(b'v') {
                if spec.vector.is_some() {
                    return Ok(false);
                }
                spec.vector = Some(".".into());
            } else {
                if spec.vector.is_some() && self.eat(b'0') {
                    spec.zero = true;
                }
                spec.width = self.number()?;
                return Ok(true);
            }
        }
    }

    // ---- conversion ------------------------------------------------------------

    /// Convert an argument and add it to the output. False if the conversion isn't valid.
    fn convert(&mut self, spec: &mut Spec) -> Result<bool, Str> {
        // some conversions are synonyms
        (spec.conv, spec.size) = match spec.conv {
            c @ (b'D' | b'U' | b'O') => (c.to_ascii_lowercase(), b'q'),
            b'i' => (b'd', spec.size),
            b'F' => (b'f', spec.size),
            c => (c, spec.size),
        };
        let is_int = matches!(spec.conv, b'd' | b'u' | b'o' | b'x' | b'X' | b'b' | b'B');
        if spec.vector.is_some() && !is_int {
            return Ok(false);
        }
        if spec.width.max(spec.precision.unwrap_or(0)) > MAX_FIELD {
            let message = if is_float(spec.conv) { "Numeric format result too large" } else { "Out of memory!" };
            return Err(message.into());
        }
        match spec.conv {
            b'%' => self.put_text(spec, &"%".into()),
            b's' => {
                let text = self.text(spec);
                self.put_text(spec, &text);
            }
            b'c' => {
                let v = self.number_arg(spec);
                if let Some(s) = num::special(&v).and_then(|n| infinite(n, None)) {
                    return Err(format!("Cannot printf {s} with 'c'").into());
                }
                let c = num::to_uv(&v);
                if c > MAX_CHAR {
                    return Err(format!(
                        "Use of code point 0x{c:X} is not allowed; the permissible max is 0x{MAX_CHAR:X}"
                    )
                    .into());
                }
                match u8::try_from(c) {
                    Ok(b) => self.put_text(spec, &vec![b].into()),
                    Err(_) => {
                        // (the width counts the bytes of the character)
                        let s = Str::from_chars([c]);
                        spec.width = spec.width.saturating_sub(s.len() - 1);
                        self.put_text(spec, &s);
                    }
                }
            }
            b'd' | b'u' | b'o' | b'x' | b'X' | b'b' | b'B' => match spec.vector.take() {
                Some(sep) => self.vector(spec, &sep),
                None => self.integer(spec),
            },
            b'a' | b'A' | b'e' | b'E' | b'f' | b'g' | b'G' => {
                if matches!(spec.size, b'c' | b'h' | b'j' | b't' | b'z') {
                    return Ok(false);
                }
                let n = self.number_arg(spec).to_num();
                match infinite(n, spec.plus) {
                    Some(s) => self.put_special(spec, s),
                    None => self.out.push_bytes(float(n, spec).as_bytes()),
                }
            }
            b'p' => {
                let v = self.value(spec);
                self.unsigned(spec, v.addr() as u64, None);
            }
            b'n' => {
                // (this would set the argument to the length of the output)
                let i = self.arg_index(spec.index);
                if spec.missing || i >= self.args.len() {
                    return Err("Missing argument for %n in sprintf".into());
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The argument as a text.
    fn text(&mut self, spec: &mut Spec) -> Str {
        let text = self.arg(spec.index).map(string);
        spec.missing |= text.is_none();
        text.unwrap_or_default()
    }

    fn value(&mut self, spec: &mut Spec) -> Value {
        let v = self.arg(spec.index).cloned();
        spec.missing |= v.is_none();
        v.unwrap_or(Value::Str(Str::EMPTY))
    }

    /// The argument as a number (0 if it is missing).
    fn number_arg(&mut self, spec: &mut Spec) -> Value {
        let v = self.arg_as_number(spec.index, match is_float(spec.conv) {
            true => |v| check_float(v, "sprintf"),
            false => |v| {
                // (there is no warning for something like "info")
                if num::special(v).is_none() {
                    check_number(v, "sprintf");
                }
            },
        });
        spec.missing |= v.is_none();
        v.unwrap_or(Value::Int(0))
    }

    fn integer(&mut self, spec: &mut Spec) {
        let v = self.number_arg(spec);
        if let Some(s) = num::special(&v).and_then(|n| infinite(n, spec.plus)) {
            return self.put_special(spec, s);
        }
        if spec.conv == b'd' {
            let n = num::to_iv(&v);
            let n = match spec.size {
                b'c' => i64::from(n as i8),
                b'h' => i64::from(n as i16),
                b'l' if cfg!(windows) => i64::from(n as i32),
                _ => n,
            };
            self.unsigned(spec, n.unsigned_abs(), if n < 0 { Some(b'-') } else { spec.plus });
        } else {
            let n = num::to_uv(&v);
            let n = match spec.size {
                b'c' => u64::from(n as u8),
                b'h' => u64::from(n as u16),
                b'l' if cfg!(windows) => u64::from(n as u32),
                _ => n,
            };
            self.unsigned(spec, n, None);
        }
    }

    /// `%vd`: the number of each character, joined by a separator.
    fn vector(&mut self, spec: &mut Spec, sep: &Str) {
        let v = self.text(spec);
        let mut sign = spec.plus.filter(|_| spec.conv == b'd');
        for (i, c) in v.chars().enumerate() {
            if i > 0 {
                self.out.push(sep);
            }
            self.unsigned(spec, c, sign.take());
        }
    }

    /// Format the digits of an integer.
    fn unsigned(&mut self, spec: &Spec, n: u64, sign: Option<u8>) {
        let mut digits = match spec.conv {
            b'x' | b'p' => format!("{n:x}"),
            b'X' => format!("{n:X}"),
            b'o' => format!("{n:o}"),
            b'b' | b'B' => format!("{n:b}"),
            _ => n.to_string(),
        };
        let mut prefix: Vec<u8> = sign.into_iter().collect();
        if spec.alt && n != 0 {
            match spec.conv {
                b'o' => digits.insert(0, '0'),
                b'x' | b'X' | b'b' | b'B' => prefix.extend([b'0', spec.conv]),
                _ => {}
            }
        }
        let zeros = match spec.precision {
            Some(0) if n == 0 && !(spec.alt && spec.conv == b'o') => {
                digits.clear();
                0
            }
            Some(p) => p.saturating_sub(digits.len()),
            None => 0,
        };
        self.put(spec, &prefix, zeros, &digits.into());
    }

    // ---- output ----------------------------------------------------------------

    /// Add a part of the format to the output.
    fn push_format(&mut self, s: &[u8]) {
        if self.utf8 {
            // (this may be a part of a character after an invalid conversion)
            self.out.push_utf8(s);
        } else {
            self.out.push_bytes(s);
        }
    }

    /// Add a string with the width and precision of the conversion.
    fn put_text(&mut self, spec: &mut Spec, s: &Str) {
        let end = spec.precision.map_or(s.len(), |n| s.byte_position(n));
        spec.precision = None; // (only for integers this turns off padding with zeros)
        self.put(spec, b"", 0, &s.slice(..end));
    }

    /// Add infinity or NaN, which may be padded with zeros like a number.
    fn put_special(&mut self, spec: &mut Spec, s: &str) {
        spec.precision = None;
        self.put(spec, b"", 0, &s.into());
    }

    /// Add an item, padded to the width of the conversion.
    fn put(&mut self, spec: &Spec, prefix: &[u8], mut zeros: usize, s: &Str) {
        let pad = spec.width.saturating_sub(prefix.len() + zeros + s.char_count());
        let is_int = matches!(spec.conv, b'd' | b'u' | b'o' | b'x' | b'X' | b'b' | b'B' | b'p');
        let mut spaces = pad;
        if spec.zero && !spec.left && !(is_int && spec.precision.is_some()) {
            zeros += pad;
            spaces = 0;
        }
        let out = self.out.ascii();
        out.reserve(prefix.len() + zeros + s.len() + spaces);
        if !spec.left {
            out.extend(std::iter::repeat_n(b' ', spaces));
        }
        out.extend_from_slice(prefix);
        out.extend(std::iter::repeat_n(b'0', zeros));
        self.out.push(s);
        if spec.left {
            self.out.ascii().extend(std::iter::repeat_n(b' ', spaces));
        }
    }
}

/// Is this a conversion for floating point numbers?
fn is_float(conv: u8) -> bool {
    matches!(conv, b'a' | b'A' | b'e' | b'E' | b'f' | b'g' | b'G')
}

/// An argument as a string.
fn string(v: &Value) -> Str {
    if v.is_undef() {
        warn_undefined(v, "sprintf");
    }
    v.to_str()
}

/// "Inf" or "NaN" if the number is one of these.
fn infinite(n: f64, plus: Option<u8>) -> Option<&'static str> {
    match (n, plus) {
        _ if n.is_nan() => Some("NaN"),
        (f64::NEG_INFINITY, _) => Some("-Inf"),
        (f64::INFINITY, Some(_)) => Some("+Inf"),
        (f64::INFINITY, None) => Some("Inf"),
        _ => None,
    }
}

/// Format a finite number, including sign and padding.
fn float(n: f64, spec: &Spec) -> String {
    let prec = spec.precision.unwrap_or(6);
    let abs = n.abs();
    let digits = match spec.conv {
        b'e' | b'E' => num::fmt_e(abs, prec, spec.alt, spec.conv == b'E'),
        b'f' => num::fmt_f(abs, prec, spec.alt),
        b'g' | b'G' => num::fmt_g(abs, prec, spec.alt, spec.conv == b'G'),
        _ => hex_float(abs, spec.precision, spec.alt, spec.conv == b'A'),
    };
    let sign = match spec.plus {
        _ if n.is_sign_negative() => "-",
        Some(b'+') => "+",
        Some(_) => " ",
        None => "",
    };
    let pad = spec.width.saturating_sub(sign.len() + digits.len());
    if spec.left {
        format!("{sign}{digits}{}", " ".repeat(pad))
    } else if spec.zero {
        // (zeros are inserted after "0x")
        let (prefix, digits) = digits.split_at(if matches!(spec.conv, b'a' | b'A') { 2 } else { 0 });
        format!("{sign}{prefix}{}{digits}", "0".repeat(pad))
    } else {
        format!("{}{sign}{digits}", " ".repeat(pad))
    }
}

/// `%a`: hexadecimal floating point. Unlike in C, the first digit of small (subnormal)
/// numbers is also 1.
fn hex_float(n: f64, precision: Option<usize>, alt: bool, upper: bool) -> String {
    const FRACTION: u32 = 52;
    let bits = n.to_bits();
    let mut mant = bits & ((1 << FRACTION) - 1);
    let mut exp = (bits >> FRACTION) as i32 - 1023;
    if n == 0.0 {
        exp = 0;
    } else if exp == -1023 {
        let shift = mant.leading_zeros() - (63 - FRACTION);
        mant <<= shift;
        exp = -1022 - shift as i32;
    } else {
        mant |= 1 << FRACTION;
    }
    // digits after the point
    let mut len = (FRACTION / 4) as usize;
    match precision {
        Some(p) if p < len => {
            // (Perl looks only at the next digit to find out if this is half way)
            let drop = 4 * (len - p) as u32;
            let next = mant >> (drop - 4) & 15;
            mant >>= drop;
            if next > 8 || (next == 8 && mant & 1 == 1) {
                mant += 1;
            }
            len = p;
        }
        Some(_) => {}
        None => {
            while len > 0 && mant & 15 == 0 {
                mant >>= 4;
                len -= 1;
            }
        }
    }
    let first = mant >> (4 * len);
    let mut s = format!("0x{first:x}");
    if len > 0 || precision.is_some_and(|p| p > 0) || alt {
        s.push('.');
    }
    if len > 0 {
        s.push_str(&format!("{:0len$x}", mant & ((1 << (4 * len)) - 1)));
    }
    s.extend(std::iter::repeat_n('0', precision.unwrap_or(0).saturating_sub(len)));
    s.push_str(&format!("p{exp:+}"));
    if upper { s.to_ascii_uppercase() } else { s }
}
