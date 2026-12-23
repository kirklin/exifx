// SPDX-License-Identifier: GPL-3.0-or-later
//! The text form of values in `tests/formulas.z`:
//!
//! - `u`: undefined
//! - `sTEXT`: a string. The characters `\\ , = [ ] { } |` and everything outside of ASCII are written as `\\`, `\n` or `\x1f`
//! - `i12`: an integer, `n1.5`: a number (only in input values, because results are compared as text)
//! - `LSIZE:CHECKSUM:TEXT`: a string of more than 300 bytes, with its first 40 bytes
//! - `[VALUE,VALUE]`: a list, `{KEY=VALUE,KEY=VALUE}`: a map in alphabetical order, `&VALUE`: a reference
//! - `*`: a value that isn't compared

use exifx::value::Hv;
use exifx::{Str, Value};
use std::fmt::Write;

/// Levels of nested values that are compared.
const MAX_LEVEL: usize = 6;
/// Longer strings are abbreviated.
const MAX_LEN: usize = 300;

/// Text form of a result. Numbers are the strings that they would be printed as.
pub fn out(v: &Value) -> String {
    let mut s = String::new();
    write_value(&mut s, v, 0);
    s
}

fn write_value(s: &mut String, v: &Value, level: usize) {
    if v.is_undef() {
        s.push('u');
    } else if !v.is_ref() {
        // (characters are printed as bytes if there is none above 0xff)
        let text = v.to_str();
        write_str(s, &text.downgraded().unwrap_or(text));
    } else if level >= MAX_LEVEL {
        s.push('*');
    } else {
        match v {
            Value::Ref(r) => {
                s.push('&');
                write_value(s, &r.borrow(), level + 1);
            }
            Value::Array(a) => {
                s.push('[');
                for (i, x) in a.borrow().iter().enumerate() {
                    s.push_str(if i > 0 { "," } else { "" });
                    write_value(s, x, level + 1);
                }
                s.push(']');
            }
            Value::Hash(h) => {
                let h = h.borrow();
                let mut keys: Vec<&Str> = h.keys().collect();
                keys.sort();
                s.push('{');
                for (i, k) in keys.into_iter().enumerate() {
                    s.push_str(if i > 0 { "," } else { "" });
                    s.push_str(&esc(k));
                    s.push('=');
                    write_value(s, &h[k], level + 1);
                }
                s.push('}');
            }
            _ => s.push('*'),
        }
    }
}

fn write_str(s: &mut String, text: &[u8]) {
    let text = &hide_addresses(text);
    if text.len() <= MAX_LEN {
        s.push('s');
        s.push_str(&esc(text));
    } else {
        let _ = write!(s, "L{}:{}:{}", text.len(), checksum(text), esc(&text[..40]));
    }
}

/// Replace the address in the text form of a reference, "HASH(0x7fa0)".
fn hide_addresses(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(p) = rest.windows(3).position(|w| w == b"(0x") {
        let digits = rest[p + 3..].iter().take_while(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c)).count();
        let end = p + 3 + digits;
        let types: [&[u8]; 6] = [b"HASH", b"ARRAY", b"SCALAR", b"CODE", b"GLOB", b"REF"];
        if digits > 0 && rest.get(end) == Some(&b')') && types.iter().any(|t| rest[..p].ends_with(t)) {
            out.extend_from_slice(&rest[..p]);
            out.extend_from_slice(b"(0x0");
        } else {
            out.extend_from_slice(&rest[..end]);
        }
        rest = &rest[end..];
    }
    out.extend_from_slice(rest);
    out
}

/// Sum of all bytes, and sum of all partial sums.
pub fn checksum(text: &[u8]) -> String {
    let (mut a, mut b) = (1u64, 0u64);
    for &c in text {
        a += u64::from(c);
        b += a;
    }
    format!("{:x}-{:x}", a % 65521, b % 65521)
}

/// Escape control characters, bytes above 0x7e and the characters used by the text form.
pub fn esc(text: &[u8]) -> String {
    let mut s = String::with_capacity(text.len());
    for &c in text {
        match c {
            b'\\' => s.push_str("\\\\"),
            b'\n' => s.push_str("\\n"),
            b',' | b'=' | b'[' | b']' | b'{' | b'}' | b'|' => _ = write!(s, "\\x{c:02x}"),
            b' '..=b'~' => s.push(c.into()),
            _ => _ = write!(s, "\\x{c:02x}"),
        }
    }
    s
}

/// Reverse of [`esc`].
pub fn unesc(text: &str) -> Str {
    let mut out = Vec::with_capacity(text.len());
    let mut it = text.bytes();
    while let Some(c) = it.next() {
        if c != b'\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some(b'x') => {
                let digit = |c: Option<u8>| c.and_then(|c| char::from(c).to_digit(16)).unwrap_or(0) as u8;
                let high = digit(it.next());
                out.push(high << 4 | digit(it.next()));
            }
            Some(b'n') => out.push(b'\n'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out.into()
}

/// Read an input value.
pub fn dec(text: &str) -> Value {
    let mut rest = text;
    dec_next(&mut rest)
}

/// Split at the first character that ends a simple value.
fn token<'a>(rest: &mut &'a str) -> &'a str {
    let end = rest.find([',', ']', '}']).unwrap_or(rest.len());
    let (tok, r) = rest.split_at(end);
    *rest = r;
    tok
}

fn accept(rest: &mut &str, c: char) -> bool {
    match rest.strip_prefix(c) {
        Some(r) => {
            *rest = r;
            true
        }
        None => false,
    }
}

/// The number in a text: an integer if it is exactly one.
fn number(text: &str) -> Value {
    if let Ok(i) = text.parse() {
        return Value::Int(i);
    }
    if let Ok(u) = text.parse() {
        return Value::Uint(u);
    }
    let x: f64 = text.parse().unwrap_or(0.0);
    if x.fract() != 0.0 {
        Value::Num(x)
    } else if x.abs() < i64::MAX as f64 {
        Value::Int(x as i64)
    } else if x > 0.0 && x < u64::MAX as f64 {
        Value::Uint(x as u64)
    } else {
        Value::Num(x)
    }
}

fn dec_next(rest: &mut &str) -> Value {
    let Some(kind) = rest.chars().next() else { return Value::Undef };
    *rest = &rest[kind.len_utf8()..];
    match kind {
        '&' => Value::new_ref(dec_next(rest)),
        '[' => {
            let mut list = Vec::new();
            while !rest.is_empty() && !accept(rest, ']') {
                list.push(dec_next(rest));
                accept(rest, ',');
            }
            Value::list(list)
        }
        '{' => {
            let mut hash = Hv::new();
            while !rest.is_empty() && !accept(rest, '}') {
                let Some((key, r)) = rest.split_once('=') else { break };
                *rest = r;
                hash.insert(unesc(key), dec_next(rest));
                accept(rest, ',');
            }
            Value::hash(hash)
        }
        's' => Value::Str(unesc(token(rest))),
        'i' => {
            let t = token(rest);
            t.parse().map(Value::Int).or_else(|_| t.parse().map(Value::Uint)).unwrap_or(Value::Num(t.parse().unwrap_or(0.0)))
        }
        'n' => number(token(rest)),
        _ => Value::Undef,
    }
}
