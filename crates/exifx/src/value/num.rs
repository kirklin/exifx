// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl numbers: parsing, formatting and arithmetic.
//!
//! Perl keeps integers exact (64-bit IV/UV) as long as both operands and the
//! result are integers, and falls back to doubles otherwise. The distinction is
//! visible in output (doubles print with 15 significant digits), so every
//! operator here follows the rules of the corresponding `pp_*` function.

use super::{Str, Value};
use crate::unicode::utf8;
use rustc_hash::FxHashSet;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::VecDeque;

/// Integers of magnitude below 2^53 are exact in a double, so Perl treats such
/// doubles as integers in arithmetic.
const NV_INT_LIMIT: f64 = 9_007_199_254_740_992.0;

/// Conversion of 64-bit numbers from files to sizes and indices.
pub trait ToSize {
    /// The number as a size. If there are only 32 bits for it (in the browser), numbers that are too large
    /// stay larger than any data, so they aren't taken for another position.
    fn to_size(self) -> usize;
}

impl ToSize for i64 {
    fn to_size(self) -> usize {
        self.clamp(isize::MIN as i64, isize::MAX as i64) as usize
    }
}

impl ToSize for u64 {
    fn to_size(self) -> usize {
        usize::try_from(self).unwrap_or(isize::MAX as usize)
    }
}

const TWO_63: f64 = 9_223_372_036_854_775_808.0;
const TWO_64: f64 = 18_446_744_073_709_551_616.0;

// ---- formatting ------------------------------------------------------------

pub fn fmt_int(i: i64) -> String {
    i.to_string()
}

/// Stringify a double the way Perl does (`%.15g`).
pub fn fmt_num(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    if n.is_finite() && n == n.trunc() && n.abs() < 1e15 {
        return (n as i64).to_string();
    }
    fmt_g(n, 15, false, false)
}

/// No double has more digits than this, so any others are zeros.
const MAX_DIGITS: usize = 1100;

/// C `%.*g` (`alt` is the `#` flag, which keeps trailing zeros).
pub fn fmt_g(n: f64, prec: usize, alt: bool, upper: bool) -> String {
    if let Some(s) = fmt_special(n) {
        return s;
    }
    let prec = prec.max(1);
    let e = fmt_e_parts(n, prec - 1);
    let exp = e.1;
    let mut out = String::with_capacity(prec + 8);
    if n.is_sign_negative() {
        out.push('-');
    }
    let digits = e.0;
    if exp < -4 || exp >= prec as i32 {
        out.push_str(&digits[..1]);
        let mut frac = &digits[1..];
        if !alt {
            frac = frac.trim_end_matches('0');
        }
        if !frac.is_empty() || alt {
            out.push('.');
            out.push_str(frac);
        }
        push_exp(&mut out, exp, upper);
    } else if exp >= 0 {
        let int = exp as usize + 1;
        out.push_str(&digits[..int]);
        let mut frac = &digits[int..];
        if !alt {
            frac = frac.trim_end_matches('0');
        }
        if !frac.is_empty() || alt {
            out.push('.');
            out.push_str(frac);
        }
    } else {
        let mut frac = "0".repeat((-exp - 1) as usize);
        frac.push_str(&digits);
        let frac = if alt { frac.as_str() } else { frac.trim_end_matches('0') };
        out.push_str("0.");
        out.push_str(frac);
    }
    out
}

/// C `%.*e`.
pub fn fmt_e(n: f64, prec: usize, alt: bool, upper: bool) -> String {
    if let Some(s) = fmt_special(n) {
        return s;
    }
    let (digits, exp) = fmt_e_parts(n, prec);
    let mut out = String::with_capacity(prec + 8);
    if n.is_sign_negative() {
        out.push('-');
    }
    out.push_str(&digits[..1]);
    if prec > 0 || alt {
        out.push('.');
        out.push_str(&digits[1..]);
    }
    push_exp(&mut out, exp, upper);
    out
}

/// C `%.*f`.
pub fn fmt_f(n: f64, prec: usize, alt: bool) -> String {
    if let Some(s) = fmt_special(n) {
        return s;
    }
    let digits = prec.min(MAX_DIGITS);
    let mut s = format!("{n:.digits$}");
    if alt && prec == 0 {
        s.push('.');
    }
    s.extend(std::iter::repeat_n('0', prec - digits));
    s
}

fn fmt_special(n: f64) -> Option<String> {
    if n.is_nan() {
        Some("NaN".into())
    } else if n.is_infinite() {
        Some(if n > 0.0 { "Inf" } else { "-Inf" }.into())
    } else {
        None
    }
}

/// `prec + 1` significant digits and the decimal exponent.
fn fmt_e_parts(n: f64, prec: usize) -> (String, i32) {
    let digits = prec.min(MAX_DIGITS);
    let s = format!("{:.*e}", digits, n.abs());
    let (mant, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let mut mant = mant.replace('.', "");
    mant.extend(std::iter::repeat_n('0', prec - digits));
    (mant, exp.parse().unwrap_or(0))
}

fn push_exp(out: &mut String, exp: i32, upper: bool) {
    out.push(if upper { 'E' } else { 'e' });
    out.push(if exp < 0 { '-' } else { '+' });
    let e = exp.unsigned_abs();
    if e < 10 {
        out.push('0');
    }
    out.push_str(&e.to_string());
}

// ---- parsing ---------------------------------------------------------------

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn skip(s: &[u8], from: usize, what: fn(&u8) -> bool) -> usize {
    from + s.get(from..).map_or(0, |rest| rest.iter().take_while(|b| what(b)).count())
}

fn skip_space(s: &[u8], from: usize) -> usize {
    skip(s, from, |&b| is_space(b))
}

fn skip_digits(s: &[u8], from: usize) -> usize {
    skip(s, from, u8::is_ascii_digit)
}

fn is_sign(b: Option<&u8>) -> bool {
    matches!(b, Some(b'+' | b'-'))
}

/// A string that is a number for Perl.
enum Numeric {
    Integer(Whole),
    /// There is a decimal point. Integer operations only use the part before it.
    Fraction(Whole),
    /// There is an exponent, or the number is too large for an integer.
    Float,
    /// Infinity or NaN, and whether there is something else after it.
    Special(f64, bool),
}

/// What kind of number is in a string? `None` if there is anything else in it (except white
/// space), which is what Perl warns about. This does the same as Perl's `grok_number()`.
fn grok_number(s: &[u8]) -> Option<Numeric> {
    let start = skip_space(s, 0);
    let neg = s.get(start) == Some(&b'-');
    let first = start + usize::from(is_sign(s.get(start)));
    let point = skip_digits(s, first);
    let mut end = point;
    if s.get(point) == Some(&b'.') {
        end = skip_digits(s, point + 1);
        if point == first && end == point + 1 {
            return None;
        }
    }
    let mut float = false;
    if end > first && matches!(s.get(end), Some(b'e' | b'E')) {
        let exponent = end + 1 + usize::from(is_sign(s.get(end + 1)));
        end = skip_digits(s, exponent);
        if end == exponent {
            return None;
        }
        float = true;
    }
    let rest = skip_space(s, end);
    if rest == s.len() {
        if end == first {
            // (only a minus sign and white space is a number for Perl)
            return (neg && rest > first).then_some(Numeric::Integer(Whole { neg: false, mag: 0 }));
        }
        // (there may be no digits before the decimal point)
        let mag = s[first..point].iter().try_fold(0u64, |n, b| n.checked_mul(10)?.checked_add(u64::from(b - b'0')));
        return Some(match mag {
            Some(mag) if !float && point == end => Numeric::Integer(Whole { neg, mag }),
            Some(mag) if !float => Numeric::Fraction(Whole { neg, mag }),
            _ => Numeric::Float,
        });
    }
    if s == b"0 but true" {
        return Some(Numeric::Integer(Whole { neg: false, mag: 0 }));
    }
    // (text starting with "inf" or "nan" has at least 3 characters)
    if rest + 2 >= s.len() || !matches!(s[rest].to_ascii_lowercase(), b'i' | b'n' | b'q' | b's' | b'#') {
        return None;
    }
    let special = grok_infnan(&s[first..])?;
    let value = if neg && special.value == f64::INFINITY { -special.value } else { special.value };
    Some(Numeric::Special(value, special.trailing))
}

/// Infinity or NaN at the start of a string.
struct Special {
    value: f64,
    /// There is something after it.
    trailing: bool,
    /// Perl's conversion to a double doesn't know everything that `grok_infnan()` accepts.
    known: bool,
}

/// Find infinity or NaN at the start of a string, in all spellings that exist in some C
/// library. This does the same as Perl's `grok_infnan()`.
fn grok_infnan(s: &[u8]) -> Option<Special> {
    let at = |i: usize| s.get(i).map_or(0, u8::to_ascii_lowercase);
    let has = |i: usize, word: &[u8]| s.get(i..i + word.len()).is_some_and(|w| w.eq_ignore_ascii_case(word));
    let infinity = if at(0) == b'-' { f64::NEG_INFINITY } else { f64::INFINITY };
    let mut i = usize::from(is_sign(s.first()));
    // Visual C writes "1.#INF", "1.#QNAN" and "1.#IND" (indeterminate, which is a NaN)
    let visual_c = at(i) == b'1';
    if visual_c {
        i += if at(i + 1) == b'.' { 2 } else { 1 };
        if at(i) != b'#' {
            return None;
        }
        i += 1;
    }
    if has(i, b"inf") {
        i += 3;
        if has(i, b"inity") {
            i += 5;
        } else if at(i) == b'i' {
            return Some(Special { value: infinity, trailing: true, known: true });
        } else if visual_c {
            i = skip(s, i, |&b| b == b'0');
        }
        return Some(Special { value: infinity, trailing: at(skip_space(s, i)) != 0, known: true });
    }
    if visual_c && has(i, b"ind") {
        let trailing = at(skip(s, i + 3, |&b| b == b'0')) != 0;
        return Some(Special { value: f64::NAN, trailing, known: true });
    }
    // signalling and quiet NaN: "snan", "qnan", "nans", "nanq"
    i += usize::from(matches!(at(i), b'q' | b's'));
    if !has(i, b"nan") {
        return None;
    }
    i += 3;
    if i < s.len() && matches!(at(i), b'q' | b's') {
        i += 1;
    }
    let trailing = match at(i) {
        _ if i >= s.len() => return Some(Special { value: f64::NAN, trailing: false, known: false }),
        b'(' => nan_payload(&s[i + 1..])?,
        _ => at(skip_space(s, i)) != 0,
    };
    Some(Special { value: f64::NAN, trailing, known: true })
}

/// Check what follows in "nan(123)": is there something strange in it? `None` if the number
/// isn't an integer.
fn nan_payload(s: &[u8]) -> Option<bool> {
    let Some(end) = s.iter().skip(1).position(|&b| b == b')').map(|n| n + 1) else { return Some(true) };
    let is_number =
        |base: u32, digits: &[u8]| !digits.is_empty() && digits.iter().all(|&b| char::from(b).is_digit(base));
    match &s[..end] {
        [b'0', b'x' | b'X', digits @ ..] if is_number(16, digits) => Some(false),
        [b'0', b'b' | b'B', digits @ ..] if is_number(2, digits) => Some(false),
        digits => match grok_number(digits) {
            Some(Numeric::Fraction(_) | Numeric::Float) if !is_number(10, digits) => None,
            _ => Some(!is_number(10, digits)),
        },
    }
}

/// Value of a string as a double: the number at its start, or 0. This is Perl's `Atof()`.
pub fn atof(s: &[u8]) -> f64 {
    // fast path for short plain integers
    if !s.is_empty() && s.len() <= 15 && s.iter().all(u8::is_ascii_digit) {
        return s.iter().fold(0i64, |n, b| n * 10 + i64::from(b - b'0')) as f64;
    }
    let s = &s[skip_space(s, 0)..];
    let neg = s.first() == Some(&b'-');
    let rest = &s[usize::from(is_sign(s.first()))..];
    if let Some(special) = grok_infnan(if neg { s } else { rest }) {
        if special.known {
            // (the constant for NaN that is compiled into Perl has the sign bit)
            return if special.value.is_nan() { -special.value } else { special.value };
        }
    }
    if matches!(rest, [b'0', b'x' | b'X' | b'b' | b'B', ..]) {
        return 0.0;
    }
    strtod(rest).map_or(0.0, |n| if neg { -n } else { n })
}

/// The function of the C library: `None` if there is no number. Perl calls it after removing the
/// sign, so that "- 5" is -5 and "--5" is 5.
fn strtod(s: &[u8]) -> Option<f64> {
    let start = skip_space(s, 0);
    let neg = s.get(start) == Some(&b'-');
    let s = &s[start + usize::from(is_sign(s.get(start)))..];
    let has = |word: &[u8]| s.get(..word.len()).is_some_and(|w| w.eq_ignore_ascii_case(word));
    let n = if has(b"inf") {
        f64::INFINITY
    } else if has(b"nan") {
        f64::NAN
    } else if has(b"0x") {
        s[2..].iter().map_while(|&b| char::from(b).to_digit(16)).fold(0.0, |n, d| n * 16.0 + f64::from(d))
    } else {
        let digits = skip_digits(s, 0);
        let mut end = if s.get(digits) == Some(&b'.') { skip_digits(s, digits + 1) } else { digits };
        if matches!(s.get(end), Some(b'e' | b'E')) {
            let exponent = end + 1 + usize::from(is_sign(s.get(end + 1)));
            let exponent_end = skip_digits(s, exponent);
            if exponent_end > exponent {
                end = exponent_end;
            }
        }
        std::str::from_utf8(&s[..end]).ok()?.parse().ok()?
    };
    Some(if neg { -n } else { n })
}

/// Numeric value of a string: the number at its start, or 0. This is an integer if nothing
/// follows it and it has an integer value ("1e3"), unless there is a decimal point.
pub fn parse_num(s: &[u8]) -> Value {
    // fast path for short plain integers
    if !s.is_empty() && s.len() <= 18 && s.iter().all(u8::is_ascii_digit) {
        return Value::Int(s.iter().fold(0i64, |n, b| n * 10 + i64::from(b - b'0')));
    }
    match grok_number(s) {
        Some(Numeric::Integer(n)) => n.to_number(),
        Some(Numeric::Fraction(_)) => Value::Num(atof(s)),
        Some(Numeric::Special(n, _)) => Value::Num(n),
        Some(Numeric::Float) => match atof(s) {
            n if n.trunc() != n || !(-TWO_63..TWO_64).contains(&n) => Value::Num(n),
            n if n < 0.0 => Value::Int(n as i64),
            n => Value::uint(n as u64),
        },
        None => Value::Num(atof(s)),
    }
}

/// Would Perl accept the whole string as a number (`looks_like_number`)?
/// Leading and trailing white space is allowed.
pub fn looks_like_number(s: &[u8]) -> bool {
    grok_number(s).is_some_and(|n| !matches!(n, Numeric::Special(_, true)))
}

/// Same as [`Value::numify`], with the warnings that Perl gives for undefined values and for
/// strings that aren't numbers. `op` is Perl's name of the operation ("addition (+)",
/// "multiplication (*)").
pub fn numify_warn(v: &Value, op: &str) -> Value {
    numify_named(v, "", op)
}

/// Same as [`numify_warn`] for a variable: its name ("$val") is part of the warning if it is
/// undefined.
pub fn numify_named(v: &Value, name: &str, op: &str) -> Value {
    check_number(v, name, op);
    v.numify()
}

/// Give the warnings of [`numify_named`] without converting the value. This is useful before
/// calculations with a string that starts with a number, because Perl uses floating point numbers for
/// these even if the number is an integer.
pub fn check_number(v: &Value, name: &str, op: &str) {
    match v {
        Value::Undef => warn_undef_var(name, op),
        Value::Str(s) if !looks_like_number(s) => warn_not_numeric(s, op),
        _ => {}
    }
}

/// Give the warnings of an operator for the values of two variables. (Perl looks at the right one first. If
/// that isn't an integer, it doesn't mind if there is something after "inf" or "nan" in the other one.)
pub fn check_operands((left, left_name): (&Value, &str), (right, right_name): (&Value, &str), op: &str) {
    check_number(right, right_name, op);
    if is_integer(right) || !matches!(left, Value::Str(s) if looks_like_float(s)) {
        check_number(left, left_name, op);
    }
}

/// Same as [`looks_like_number`] for functions that need a floating point number. For these it doesn't
/// matter if there is something after "inf" or "nan".
pub fn looks_like_float(s: &[u8]) -> bool {
    grok_number(s).is_some()
}

/// Same as [`Value::to_num`], with the warnings that Perl gives if a function needs a floating
/// point number.
pub fn to_num_warn(v: &Value, op: &str) -> f64 {
    match v {
        Value::Undef => warn_undef(op),
        Value::Str(s) if !looks_like_float(s) => warn_not_numeric(s, op),
        _ => {}
    }
    v.to_num()
}

/// Use the value of a variable as a number, with a warning if it isn't one. Later uses in expressions don't
/// cause a warning, because Perl only warns the first time.
pub fn use_as_number(v: &Value, name: &str, op: &str) -> f64 {
    numify_named(v, name, op);
    if let Value::Str(s) = v {
        if !looks_like_number(s) {
            remember(s.clone());
        }
    }
    v.to_num()
}

/// Infinity or NaN if the value is one of these, for the functions that treat them in a
/// special way (`sprintf`, `pack`). Strings must start with it.
pub fn special(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Num(n) => *n,
        Value::Str(s) if grok_infnan(s).is_some() => atof(s),
        _ => return None,
    };
    (!n.is_finite()).then_some(n)
}

/// The warning for the use of an undefined value.
pub fn warn_undef(op: &str) {
    warn_undef_var("", op);
}

/// The warning for the use of an undefined variable. `name` is its name in the original ("$w").
pub fn warn_undef_var(name: &str, op: &str) {
    let space = if name.is_empty() { "" } else { " " };
    crate::warnings::warn(format!("Use of uninitialized value{space}{name} in {op}\n"));
}

/// The warning for a text that isn't a number. There is only one for each text.
pub fn warn_not_a_number(s: &Str, op: &str) {
    warn_not_numeric(s, op);
    remember(s.clone());
}

fn warn_not_numeric(s: &Str, op: &str) {
    if !was_used_as_number(s) {
        let mut msg = b"Argument \"".to_vec();
        msg.extend_from_slice(&displayed(s));
        msg.extend_from_slice(format!("\" isn't numeric in {op}\n").as_bytes());
        crate::warnings::warn(msg);
    }
}

/// Most texts that are remembered.
const MAX_TEXTS: usize = 10_000;

/// Texts that have been used as a number although they aren't one.
#[derive(Default)]
struct UsedTexts {
    /// The texts, so that their addresses aren't used for others.
    list: VecDeque<Str>,
    /// Their addresses. Copies of a text have the same one.
    addresses: FxHashSet<(*const u8, usize)>,
    /// Empty texts have no address of their own: has one been used since [`forget_empty_text`]?
    has_empty: bool,
}

thread_local! {
    static USED_TEXTS: RefCell<UsedTexts> = RefCell::default();
}

/// Remember that a text has been used as a number, so that there isn't another warning about it.
fn remember(s: Str) {
    USED_TEXTS.with_borrow_mut(|t| {
        if s.is_empty() {
            t.has_empty = true;
            return;
        }
        if t.list.len() >= MAX_TEXTS {
            if let Some(old) = t.list.pop_front() {
                t.addresses.remove(&(old.as_ptr(), old.len()));
            }
        }
        if t.addresses.insert((s.as_ptr(), s.len())) {
            t.list.push_back(s);
        }
    });
}

fn was_used_as_number(s: &Str) -> bool {
    // (the result of a comparison is an empty text with the value 0)
    Value::is_false_string(s)
        || USED_TEXTS.with_borrow(|t| match s.is_empty() {
            true => t.has_empty,
            false => t.addresses.contains(&(s.as_ptr(), s.len())),
        })
}

/// The next empty text is another one: warn about it again if it is used as a number.
pub fn forget_empty_text() {
    USED_TEXTS.with_borrow_mut(|t| t.has_empty = false);
}

/// Do something with copies of values: texts that are used as a number meanwhile are forgotten afterwards.
pub fn with_copies<R>(f: impl FnOnce() -> R) -> R {
    let (count, has_empty) = USED_TEXTS.with_borrow(|t| (t.list.len(), t.has_empty));
    let result = f();
    USED_TEXTS.with_borrow_mut(|t| {
        t.has_empty = has_empty;
        while t.list.len() > count {
            let Some(text) = t.list.pop_back() else { break };
            t.addresses.remove(&(text.as_ptr(), text.len()));
        }
    });
    result
}

/// A string as it is shown in a warning: control characters are replaced, and it is
/// shortened if it is long.
pub fn displayed(s: &Str) -> Vec<u8> {
    const LIMIT: usize = 64 - 8;
    let mut out = Vec::new();
    if s.is_utf8() {
        return displayed_chars(s).into_bytes();
    }
    for &b in s.iter() {
        if out.len() >= LIMIT {
            out.extend_from_slice(b"...");
            break;
        }
        if b >= 0x80 {
            out.extend_from_slice(b"M-");
        }
        match b & 0x7f {
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            0x0c => out.extend_from_slice(b"\\f"),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0 => out.extend_from_slice(b"\\0"),
            c @ b' '..=b'~' => out.push(c),
            c => out.extend_from_slice(&[b'^', c ^ 64]),
        }
    }
    out
}

/// The same for a string in UTF-8: characters that aren't ASCII are shown by their numbers.
fn displayed_chars(s: &Str) -> String {
    const LIMIT: usize = 32;
    let mut out = String::new();
    for c in s.chars() {
        if out.len() >= LIMIT {
            out.push_str("...");
            break;
        }
        match u8::try_from(c) {
            Ok(b @ b' '..=b'~') => out.push(char::from(b)),
            _ => out.push_str(&format!("\\x{{{c:x}}}")),
        }
    }
    out
}

// ---- integer views of values -----------------------------------------------

/// An exact integer: sign and magnitude.
#[derive(Clone, Copy)]
struct Whole {
    neg: bool,
    mag: u64,
}

impl Whole {
    fn from_i64(i: i64) -> Whole {
        Whole { neg: i < 0, mag: i.unsigned_abs() }
    }

    /// Back to a value, or `None` if a negative number is out of range.
    fn to_value(self) -> Option<Value> {
        if !self.neg || self.mag == 0 {
            Some(Value::uint(self.mag))
        } else if self.mag <= 1 << 63 {
            Some(Value::Int((self.mag as i64).wrapping_neg()))
        } else {
            None
        }
    }

    /// Back to a value, which is a double if a negative number is out of range.
    fn to_number(self) -> Value {
        self.to_value().unwrap_or(Value::Num(self.to_f64()))
    }

    fn to_f64(self) -> f64 {
        let n = self.mag as f64;
        if self.neg { -n } else { n }
    }
}

/// Integer value of an operand if Perl would use integer arithmetic for it. (It uses floating
/// point numbers if an operand is undefined.)
fn whole(v: &Value) -> Option<Whole> {
    match v {
        Value::Int(i) => Some(Whole::from_i64(*i)),
        Value::Uint(u) => Some(Whole { neg: false, mag: *u }),
        Value::Num(n) => whole_f64(*n),
        Value::Undef => None,
        Value::Str(s) => match parse_num(s) {
            Value::Int(i) => Some(Whole::from_i64(i)),
            Value::Uint(u) => Some(Whole { neg: false, mag: u }),
            _ => None,
        },
        other => Some(Whole::from_i64(other.addr() as i64)),
    }
}

/// Is this an integer for which Perl uses integer arithmetic?
pub fn is_integer(v: &Value) -> bool {
    whole(v).is_some()
}

fn whole_f64(n: f64) -> Option<Whole> {
    (n.abs() < NV_INT_LIMIT && n == n.trunc()).then(|| Whole::from_i64(n as i64))
}

/// Convert a double to an integer the way Perl's `I_V` does.
pub fn f64_to_iv(n: f64) -> i64 {
    if n.is_nan() {
        0
    } else if n < TWO_63 {
        n as i64 // (saturates at the negative limit)
    } else if n < TWO_64 {
        n as u64 as i64
    } else {
        -1
    }
}

/// Convert a double to an unsigned integer the way Perl's `U_V` does.
pub fn f64_to_uv(n: f64) -> u64 {
    if n.is_nan() {
        0
    } else if n < 0.0 {
        n as i64 as u64
    } else {
        n as u64
    }
}

/// Integer value of a string.
fn str_to_iv(s: &[u8]) -> i64 {
    match grok_number(s) {
        // (the integer part is exact, even if the number isn't as a double)
        Some(Numeric::Integer(n) | Numeric::Fraction(n)) => match n.neg {
            true if n.mag > 1 << 63 => i64::MIN,
            true => (n.mag as i64).wrapping_neg(),
            false => n.mag as i64,
        },
        // (the result isn't defined in Perl)
        Some(Numeric::Special(..)) => 0,
        Some(Numeric::Float) | None => f64_to_iv(atof(s)),
    }
}

/// Unsigned operand of a bit operator (negative numbers wrap).
pub fn to_uv(v: &Value) -> u64 {
    match v {
        Value::Int(i) => *i as u64,
        Value::Uint(u) => *u,
        Value::Num(n) => f64_to_uv(*n),
        // (a large number has the same bits in both types)
        Value::Str(s) => str_to_iv(s) as u64,
        _ => v.addr() as u64,
    }
}

/// The texts "inf" and "nan" as operands of a bit operator. They are 0 when they are used for the first time, but not
/// later.
pub fn special_bits(s: &Str) -> Value {
    if was_used_as_number(s) {
        return Value::uint(to_uv_again(&s.into()));
    }
    remember(s.clone());
    Value::Int(0)
}

/// Same as [`to_uv`] for a value that has been used as a number before. The text "inf" is 0 the first
/// time, but then Perl has stored the floating point number together with it.
pub fn to_uv_again(v: &Value) -> u64 {
    match v {
        Value::Str(s) => special_text(s).map_or_else(|| to_uv(v), f64_to_uv),
        _ => to_uv(v),
    }
}

/// Infinity or NaN if a string is one of these, and nothing follows.
pub fn special_text(s: &[u8]) -> Option<f64> {
    if s.last().is_none_or(u8::is_ascii_digit) {
        return None; // (nearly all numbers)
    }
    match grok_number(s) {
        Some(Numeric::Special(n, false)) => Some(n),
        _ => None,
    }
}

/// Signed integer value as used by `%d` and `int` contexts.
pub fn to_iv(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Uint(u) => *u as i64,
        Value::Num(n) => f64_to_iv(*n),
        Value::Str(s) => str_to_iv(s),
        _ => v.addr() as i64,
    }
}

// ---- arithmetic ------------------------------------------------------------

/// `$a + $b`
pub fn add(a: &Value, b: &Value) -> Value {
    if let Some(r) = as_i64(a, b).and_then(|(x, y)| x.checked_add(y)) {
        return Value::Int(r);
    }
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if let Some(r) = add_whole(x, y) {
            return r.to_number();
        }
    }
    Value::Num(a.to_num() + b.to_num())
}

/// `$a - $b`
pub fn sub(a: &Value, b: &Value) -> Value {
    if let Some(r) = as_i64(a, b).and_then(|(x, y)| x.checked_sub(y)) {
        return Value::Int(r);
    }
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if let Some(r) = add_whole(x, Whole { neg: !y.neg, mag: y.mag }) {
            return r.to_number();
        }
    }
    Value::Num(a.to_num() - b.to_num())
}

/// Two operands of the same kind as integers. If both are doubles, larger numbers are allowed
/// than in [`whole`].
fn as_i64(a: &Value, b: &Value) -> Option<(i64, i64)> {
    const LIMIT: f64 = TWO_63 / 2.0;
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some((*x, *y)),
        (Value::Num(x), Value::Num(y)) => {
            let fits = |n: f64| n == n.trunc() && (-LIMIT..LIMIT).contains(&n);
            (fits(*x) && fits(*y)).then_some((*x as i64, *y as i64))
        }
        _ => None,
    }
}

fn add_whole(x: Whole, y: Whole) -> Option<Whole> {
    Some(if x.neg == y.neg {
        Whole { neg: x.neg, mag: x.mag.checked_add(y.mag)? }
    } else if x.mag >= y.mag {
        Whole { neg: x.neg, mag: x.mag - y.mag }
    } else {
        Whole { neg: y.neg, mag: y.mag - x.mag }
    })
}

/// `$a * $b`
pub fn mul(a: &Value, b: &Value) -> Value {
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if let Some(r) = x.mag.checked_mul(y.mag).and_then(|mag| Whole { neg: x.neg != y.neg, mag }.to_value()) {
            return r;
        }
    }
    Value::Num(a.to_num() * b.to_num())
}

/// `a / b`, or `None` for division by zero (which is fatal in Perl).
pub fn div(a: &Value, b: &Value) -> Option<Value> {
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if y.mag == 0 {
            return None;
        }
        // integers that a double can't hold are divided exactly when possible
        if x.mag >= y.mag && x.mag > 1 << 53 && x.mag % y.mag == 0 {
            return Some(Whole { neg: x.neg != y.neg, mag: x.mag / y.mag }.to_number());
        }
        // (the text "-0" is the integer 0, but a double keeps its sign, also that of "-0e1")
        if x.mag == 0 && matches!(a, Value::Str(s) if matches!(grok_number(s), Some(Numeric::Integer(_)))) {
            return Some(Value::Num(0.0 / b.to_num()));
        }
    }
    let d = b.to_num();
    if d == 0.0 { None } else { Some(Value::Num(a.to_num() / d)) }
}

/// `a % b`: the result has the sign of the right operand. `None` for modulus zero.
pub fn rem(a: &Value, b: &Value) -> Option<Value> {
    /// An operand: is it negative, and its magnitude (rounded down) if that fits in 64 bits.
    fn split(v: &Value) -> (bool, Option<u64>, f64) {
        match whole(v) {
            Some(n) => (n.neg, Some(n.mag), n.mag as f64),
            None => {
                let n = v.to_num();
                (n < 0.0, (n.abs() < TWO_64).then_some(n.abs() as u64), n.abs())
            }
        }
    }
    let (right_neg, right, mut dright) = split(b);
    let (left_neg, left, mut dleft) = split(a);
    let other_sign = left_neg != right_neg;
    if let (Some(left), Some(right)) = (left, right) {
        let r = left.checked_rem(right)?;
        let r = if other_sign && r != 0 { right - r } else { r };
        return Some(match right_neg {
            true if r <= 1 << 63 => Value::Int((r as i64).wrapping_neg()),
            true => Value::Num(-(r as f64)),
            false => Value::uint(r),
        });
    }
    if right.is_some() {
        dleft = (dleft + 0.5).floor();
        if whole(b).is_none() {
            dright = (dright + 0.5).floor();
        }
    }
    if dright == 0.0 {
        return None;
    }
    let r = dleft % dright;
    let r = if other_sign && r != 0.0 { dright - r } else { r };
    Some(Value::Num(if right_neg { -r } else { r }))
}

/// `a ** b`: an integer if both operands are integers and the result is certain to fit.
/// (Powers of 2 aren't: Perl prints `2 ** 50` as 1.12589990684262e+15.)
pub fn pow(a: &Value, b: &Value) -> Value {
    let whole = whole(a).zip(whole(b));
    if let Some((x, y)) = whole.filter(|(_, y)| !y.neg) {
        if x.mag & x.mag.wrapping_sub(1) == 0 {
            return Value::Num(power_of_two(x.to_f64(), y.mag));
        }
        // (the overflow for absurdly large exponents is also in Perl)
        let bits = u64::from(64 - x.mag.leading_zeros());
        if y.mag.wrapping_mul(bits) <= 64 {
            let (mut mag, mut base, mut exponent) = (1u64, x.mag, y.mag);
            while exponent > 0 {
                if exponent & 1 == 1 {
                    mag = mag.wrapping_mul(base);
                }
                base = base.wrapping_mul(base);
                exponent >>= 1;
            }
            return Whole { neg: x.neg && y.mag & 1 == 1, mag }.to_number();
        }
    }
    // (the text "-0" is the integer 0, but a double keeps its sign)
    let base = if whole.is_some_and(|(x, _)| x.mag == 0) && matches!(a, Value::Str(_)) { 0.0 } else { a.to_num() };
    Value::Num(base.powf(b.to_num()))
}

/// Power of a power of 2 (or of 0), which is exact in a double.
fn power_of_two(mut base: f64, mut exponent: u64) -> f64 {
    let mut result = 1.0;
    while exponent > 0 {
        if exponent & 1 == 1 {
            result *= base;
        }
        base *= base;
        exponent >>= 1;
    }
    result
}

/// `-$a`
pub fn neg(a: &Value) -> Value {
    match a {
        // the sign of a string is changed, and a word gets one
        Value::Str(s) => match s.first() {
            Some(b'+') => prefixed(b'-', &s[1..]),
            Some(b'-') if !looks_like_number(s) => prefixed(b'+', &s[1..]),
            Some(c) if c.is_ascii_alphabetic() || *c == b'_' => prefixed(b'-', s),
            _ => neg_num(&a.numify()),
        },
        Value::Undef => Value::Num(-0.0),
        _ => neg_num(&a.numify()),
    }
}

fn prefixed(c: u8, rest: &[u8]) -> Value {
    let mut v = Vec::with_capacity(rest.len() + 1);
    v.push(c);
    v.extend_from_slice(rest);
    Value::from(v)
}

fn neg_num(a: &Value) -> Value {
    match a {
        Value::Int(i) => i.checked_neg().map_or(Value::Uint(1 << 63), Value::Int),
        Value::Uint(u) if *u == 1 << 63 => Value::Int(i64::MIN),
        other => Value::Num(-other.to_num()),
    }
}

/// `int($a)`: truncate toward zero.
pub fn int(a: &Value) -> Value {
    match a.numify() {
        Value::Num(n) if (0.0..TWO_64).contains(&n) => Value::uint(n as u64),
        Value::Num(n) if n < 0.0 && n > -TWO_63 => Value::Int(n as i64),
        Value::Num(n) => Value::Num(n.trunc()),
        other => other,
    }
}

/// `abs($a)`
pub fn abs(a: &Value) -> Value {
    match whole(a) {
        Some(n) => Value::uint(n.mag),
        None => Value::Num(a.to_num().abs()),
    }
}

/// Numeric comparison; `None` when either side is NaN.
pub fn cmp(a: &Value, b: &Value) -> Option<Ordering> {
    let (x, y) = (a.numify(), b.numify());
    match (&x, &y) {
        (Value::Int(i), Value::Int(j)) => Some(i.cmp(j)),
        (Value::Uint(i), Value::Uint(j)) => Some(i.cmp(j)),
        (Value::Int(_), Value::Uint(_)) => Some(Ordering::Less),
        (Value::Uint(_), Value::Int(_)) => Some(Ordering::Greater),
        _ => x.to_num().partial_cmp(&y.to_num()),
    }
}

// ---- bit operators ---------------------------------------------------------

/// Bitwise and/or/xor: numeric if one of the operands is a number, otherwise the bytes of the
/// strings are combined.
pub fn bitop(op: u8, a: &Value, b: &Value) -> Value {
    let is_number = |v: &Value| matches!(v, Value::Int(_) | Value::Uint(_) | Value::Num(_));
    if !is_number(a) && !is_number(b) {
        let (x, y) = (a.to_str(), b.to_str());
        let len = if op == b'&' { x.len().min(y.len()) } else { x.len().max(y.len()) };
        let bytes = |i: usize| (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        let combined = (0..len).map(bytes).map(|(x, y)| match op {
            b'&' => x & y,
            b'|' => x | y,
            _ => x ^ y,
        });
        return Value::from(combined.collect::<Vec<u8>>());
    }
    let (x, y) = (to_uv(a), to_uv(b));
    Value::uint(match op {
        b'&' => x & y,
        b'|' => x | y,
        _ => x ^ y,
    })
}

/// `~$a`
pub fn bitnot(a: &Value) -> Value {
    match a {
        Value::Undef => Value::Str(Str::EMPTY),
        Value::Str(s) => Value::from(s.iter().map(|b| !b).collect::<Vec<u8>>()),
        _ => Value::uint(!to_uv(a)),
    }
}

/// `$a << $b`
pub fn shl(a: &Value, b: &Value) -> Value {
    shift(to_uv(a), shift_count(b))
}

/// `$a >> $b`
pub fn shr(a: &Value, b: &Value) -> Value {
    shift(to_uv(a), shift_count(b).saturating_neg())
}

/// Number of bits for a shift. Unlike elsewhere, a large number isn't converted to a negative
/// one.
pub fn shift_count(v: &Value) -> i64 {
    match v.numify() {
        Value::Num(n) if matches!(v, Value::Str(_)) && n.is_infinite() && special(v).is_some() => 0,
        n if n.to_num() >= TWO_63 => i64::MAX,
        _ => to_iv(v),
    }
}

fn shift(v: u64, n: i64) -> Value {
    Value::uint(match n {
        0..=63 => v << n,
        -63..=-1 => v >> -n,
        _ => 0,
    })
}

/// `++$a`. Letters and digits are incremented like the numbers of an odometer ("a9" is followed
/// by "b0", and "09" by "10").
pub fn inc(a: &Value) -> Value {
    if let Some(msg) = step_warning(a, 1.0) {
        crate::warnings::warn(msg + "\n");
    }
    incremented(a)
}

/// Same without a warning about lost precision.
pub fn incremented(a: &Value) -> Value {
    match a {
        Value::Undef => Value::Int(1),
        Value::Str(s) if s.is_empty() => Value::Int(1),
        Value::Str(s) if skip_digits(s, skip(s, 0, u8::is_ascii_alphabetic)) == s.len() => magic_inc(s).into(),
        _ => match (whole(a), a) {
            (Some(_), _) => add(a, &Value::Int(1)),
            (None, Value::Num(n)) => Value::Num(n + 1.0),
            _ => Value::Num(a.to_num() + 1.0),
        },
    }
}

/// `--$a`. Unlike in a subtraction, a floating point number stays one.
pub fn dec(a: &Value) -> Value {
    if let Some(msg) = step_warning(a, -1.0) {
        crate::warnings::warn(msg + "\n");
    }
    decremented(a)
}

/// Same without a warning about lost precision.
pub fn decremented(a: &Value) -> Value {
    match (a, a.numify()) {
        (Value::Num(n), _) => Value::Num(n - 1.0),
        (_, Value::Num(n)) => Value::Num(n - 1.0),
        (_, Value::Int(i64::MIN)) => Value::Num(-TWO_63 - 1.0),
        (_, n) => sub(&n, &Value::Int(1)),
    }
}

/// The warning of `++` or `--` if a double isn't exact for numbers of this size.
pub fn step_warning(v: &Value, by: f64) -> Option<String> {
    let n = match v {
        Value::Num(n) => *n,
        Value::Int(i64::MIN) if by < 0.0 => -TWO_63,
        _ => return None,
    };
    let is_inexact = n.is_finite() && (n.abs() > NV_INT_LIMIT || n == by * NV_INT_LIMIT);
    let name = if by > 0.0 { "incrementing" } else { "decrementing" };
    is_inexact.then(|| format!("Lost precision when {name} {n:.6} by 1"))
}

fn magic_inc(s: &[u8]) -> Vec<u8> {
    let mut v = s.to_vec();
    for i in (0..v.len()).rev() {
        match v[i] {
            b'z' => v[i] = b'a',
            b'Z' => v[i] = b'A',
            b'9' => v[i] = b'0',
            _ => {
                v[i] += 1;
                return v;
            }
        }
    }
    let first = match v[0] {
        b'0' => b'1',
        c => c,
    };
    v.insert(0, first);
    v
}

// ---- hex and oct -----------------------------------------------------------

/// `hex($s)`
pub fn hex(s: &[u8]) -> Value {
    let digits = match s {
        [b'0', b'x' | b'X', rest @ ..] | [b'x' | b'X', rest @ ..] => rest,
        _ => s,
    };
    HEXADECIMAL.parse(digits)
}

/// `oct($s)`: an octal number, or a hexadecimal or binary one if it starts with "0x" or
/// "0b".
pub fn oct(s: &[u8]) -> Value {
    let s = &s[s.iter().take_while(|&&b| is_space(b)).count()..];
    let digits = s.strip_prefix(b"0").unwrap_or(s);
    match digits {
        [b'x' | b'X', rest @ ..] => HEXADECIMAL.parse(rest),
        [b'b' | b'B', rest @ ..] => BINARY.parse(rest),
        [b'o' | b'O', rest @ ..] => OCTAL.parse(rest),
        _ => OCTAL.parse(digits),
    }
}

/// A notation for integers with a power of two as the base.
struct Notation {
    name: &'static str,
    base: u32,
    /// The largest number that fits in 32 bits.
    portable: &'static str,
}

const HEXADECIMAL: Notation = Notation { name: "hexadecimal", base: 16, portable: "0xffffffff" };
const OCTAL: Notation = Notation { name: "octal", base: 8, portable: "037777777777" };
const BINARY: Notation = Notation { name: "binary", base: 2, portable: "0b11111111111111111111111111111111" };

impl Notation {
    /// The number at the start of a string. Each digit may have an underscore before it.
    fn parse(&self, s: &[u8]) -> Value {
        let digit = |i: usize| s.get(i).and_then(|&b| char::from(b).to_digit(self.base));
        let mut val = 0u64;
        let mut big = None; // (doubles are used once the value has more than 64 bits)
        let mut i = 0;
        while let Some(&b) = s.get(i) {
            let Some(d) = digit(i) else {
                if b == b'_' && digit(i + 1).is_some() {
                    i += 1;
                    continue;
                }
                if b != 0 && (self.base != 8 || b.is_ascii_digit()) {
                    let mut msg = format!("Illegal {} digit '", self.name).into_bytes();
                    // (Perl prints the value of a negative "char" as an unsigned code point)
                    utf8::push_char(&mut msg, u64::from(i32::from(b as i8) as u32));
                    msg.extend_from_slice(b"' ignored\n");
                    crate::warnings::warn(Str::from(msg).with_utf8(b >= 0x80));
                }
                break;
            };
            big = match big {
                None if val.leading_zeros() < self.base.trailing_zeros() => {
                    crate::warnings::warn(format!("Integer overflow in {} number\n", self.name));
                    Some(val as f64 * f64::from(self.base) + f64::from(d))
                }
                Some(n) => Some(n * f64::from(self.base) + f64::from(d)),
                None => None,
            };
            val = val.wrapping_mul(u64::from(self.base)).wrapping_add(u64::from(d));
            i += 1;
        }
        if big.is_some() || val > u64::from(u32::MAX) {
            let name = format!("{}{}", self.name[..1].to_uppercase(), &self.name[1..]);
            crate::warnings::warn(format!("{name} number > {} non-portable\n", self.portable));
        }
        big.map_or_else(|| Value::uint(val), Value::Num)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: Value) -> String {
        v.to_text()
    }

    #[test]
    fn formats_like_perl() {
        for (n, want) in [
            (1e15, "1e+15"),
            (0.1 + 0.2, "0.3"),
            (1.0 / 3.0, "0.333333333333333"),
            (1e100, "1e+100"),
            (-4.25, "-4.25"),
            (1e-5, "1e-05"),
            (0.0001, "0.0001"),
            (0.00001234, "1.234e-05"),
            (123456789.123456789, "123456789.123457"),
            (1234567890123456.789, "1.23456789012346e+15"),
            (-0.0, "0"),
            (f64::INFINITY, "Inf"),
            (f64::NAN, "NaN"),
            (1.5e21, "1.5e+21"),
            (100000000000000.0, "100000000000000"),
        ] {
            assert_eq!(fmt_num(n), want);
        }
    }

    #[test]
    fn parses_like_perl() {
        for (t, want) in [
            ("0x1f", "0"),
            (" 12abc", "12"),
            (".5", "0.5"),
            ("5.", "5"),
            ("1e", "1"),
            ("1e5x", "100000"),
            ("-", "0"),
            ("info", "Inf"),
            ("-inf", "-Inf"),
            ("nancy", "NaN"),
            ("9223372036854775808", "9223372036854775808"),
            ("18446744073709551616", "1.84467440737096e+19"),
            ("-9223372036854775809", "-9.22337203685478e+18"),
            ("1_000", "1"),
            ("+7", "7"),
            ("1e+", "1"),
            ("\n12", "12"),
            ("1e309", "Inf"),
            ("4.9e-324", "4.94065645841247e-324"),
            ("1e-400", "0"),
            ("12345678901234567890", "12345678901234567890"),
            ("-12345678901234567890", "-1.23456789012346e+19"),
            ("--5", "5"),
            ("- 5", "-5"),
            ("+-5", "-5"),
            ("- -5", "5"),
            ("--", "0"),
            ("--inf", "Inf"),
            ("-  .5e1x", "-5"),
        ] {
            assert_eq!(s(parse_num(t.as_bytes())), want, "{t}");
        }
        assert_eq!(s(inc(&Value::from("--5"))), "6");
        assert!(!looks_like_number(b"--5") && !looks_like_number(b"- 5"));
    }

    /// Results of the operators in Perl 5.34.
    #[test]
    fn operators() {
        let i = Value::Int;
        let n = Value::Num;
        let t = |s: &str| Value::from(s);
        assert_eq!(s(add(&i(i64::MAX), &i(1))), "9223372036854775808");
        assert_eq!(s(add(&Value::Uint(u64::MAX), &i(1))), "1.84467440737096e+19");
        assert_eq!(s(add(&t("9223372036854775807"), &i(1))), "9223372036854775808");
        assert_eq!(s(add(&t("0.5"), &t("0.5"))), "1");
        assert_eq!(s(sub(&i(i64::MIN), &i(1))), "-9.22337203685478e+18");
        assert_eq!(s(sub(&n(1e15), &i(1))), "999999999999999");
        assert_eq!(s(sub(&n(1e16), &i(1))), "1e+16");
        assert_eq!(s(mul(&n(1e15), &i(10))), "10000000000000000");
        assert_eq!(s(mul(&n(1.5e9), &i(4))), "6000000000");
        assert_eq!(s(mul(&i(0xffffffff), &i(0xffffffff))), "18446744065119617025");
        assert_eq!(s(mul(&i(1 << 32), &i(1 << 32))), "1.84467440737096e+19");
        assert_eq!(s(mul(&t("--5"), &i(1))), "5");
        assert_eq!(s(div(&n(1e15), &i(1)).unwrap()), "1e+15");
        assert_eq!(s(div(&i(-7), &i(2)).unwrap()), "-3.5");
        assert_eq!(s(div(&i(10), &i(3)).unwrap()), "3.33333333333333");
        assert_eq!(s(rem(&i(-1), &i(256)).unwrap()), "255");
        assert_eq!(s(rem(&n(5.7), &i(3)).unwrap()), "2");
        assert_eq!(s(rem(&n(-5.7), &i(3)).unwrap()), "1");
        assert_eq!(s(rem(&i(5), &n(-3.2)).unwrap()), "-1");
        for (a, b, want) in [
            (2.0, 10.0, "1024"),
            (2.0, 62.0, "4.61168601842739e+18"),
            (2.0, 64.0, "1.84467440737096e+19"),
            (-2.0, 63.0, "-9.22337203685478e+18"),
            (3.0, 20.0, "3486784401"),
            (3.0, 40.0, "1.21576654590569e+19"),
            (10.0, 16.0, "10000000000000000"),
            (7.0, 22.0, "3.90982104858299e+18"),
            (2.0, -1.0, "0.5"),
            (0.0, 0.0, "1"),
            (1.5, 2.0, "2.25"),
            (2.0, 0.5, "1.4142135623731"),
        ] {
            assert_eq!(s(pow(&n(a), &n(b))), want, "{a}**{b}");
        }
        assert_eq!(s(shl(&i(1), &i(63))), "9223372036854775808");
        assert_eq!(s(shl(&i(1), &i(-1))), "0");
        assert_eq!(s(shr(&i(8), &i(-1))), "16");
        assert_eq!(s(shr(&i(-8), &i(1))), "9223372036854775804");
        assert_eq!(s(shl(&n(3.9), &i(1))), "6");
        assert_eq!(s(bitnot(&i(5))), "18446744073709551610");
        assert_eq!(s(abs(&i(i64::MIN))), "9223372036854775808");
        assert_eq!(s(neg(&i(i64::MIN))), "9223372036854775808");
        assert_eq!(s(neg(&t("--5"))), "+-5");
        assert_eq!(s(int(&n(1e19))), "10000000000000000000");
        assert_eq!(s(int(&n(-1e19))), "-1e+19");
        assert_eq!(s(int(&n(-3.5))), "-3");
        assert_eq!(s(int(&t("12.7abc"))), "12");
        assert_eq!(s(int(&t("--5"))), "5");
        assert_eq!(cmp(&t("abc"), &i(0)), Some(Ordering::Equal));
        assert_eq!(cmp(&t("nan"), &i(0)), None);
        assert_eq!(cmp(&t("10"), &t("9")), Some(Ordering::Greater));
        assert_eq!(cmp(&Value::Uint(u64::MAX), &i(-1)), Some(Ordering::Greater));
        assert_eq!(cmp(&i(9007199254740993), &n(9007199254740992.0)), Some(Ordering::Equal));
    }

    #[test]
    fn keeps_integers() {
        let i = Value::Int;
        let n = Value::Num;
        assert_eq!(s(add(&n(1e15), &i(0))), "1000000000000000");
        assert_eq!(s(mul(&Value::from("1000000000000000.0"), &i(1))), "1e+15");
        assert_eq!(s(add(&Value::from("1e15"), &i(0))), "1000000000000000");
        assert_eq!(s(mul(&i(i64::MAX), &i(2))), "18446744073709551614");
        assert_eq!(s(mul(&i(i64::MAX), &i(3))), "2.76701161105643e+19");
        assert_eq!(s(pow(&i(10), &i(15))), "1000000000000000");
        assert_eq!(s(pow(&i(15), &i(15))), "437893890380859375");
        assert_eq!(s(pow(&i(3), &i(33))), "5.55906056655552e+15");
        assert_eq!(s(pow(&i(2), &i(52))), "4.5035996273705e+15");
        assert_eq!(s(pow(&i(-3), &i(3))), "-27");
        assert_eq!(s(div(&n(1e16), &i(10)).unwrap()), "1e+15");
        assert_eq!(s(div(&i(10_000_000_000_000_000), &i(10)).unwrap()), "1000000000000000");
        assert_eq!(s(rem(&i(-7), &i(3)).unwrap()), "2");
        assert_eq!(s(rem(&i(7), &i(-3)).unwrap()), "-2");
        assert_eq!(s(rem(&n(1e20), &i(7)).unwrap()), "2");
        assert_eq!(s(rem(&n(-7.5), &i(2)).unwrap()), "1");
        assert!(rem(&i(1), &i(0)).is_none());
        assert_eq!(s(int(&n(9.5e15))), "9500000000000000");
        assert_eq!(s(int(&n(-0.5))), "0");
        assert_eq!(s(int(&n(1e20))), "1e+20");
    }

    /// The sign of zero is visible in messages, and in numbers that are printed by `sprintf`.
    #[test]
    fn negative_zero() {
        let print = |v: Value| crate::value::sprintf::sprintf(b"%g", &[v]).to_string();
        let (i, n, text) = (Value::Int, Value::Num, |t: &str| Value::from(t));
        for (a, b, quotient, product) in [
            (text("-0"), i(100), "0", "0"),
            (text(" -0"), i(100), "0", "0"),
            (text("-00"), i(100), "0", "0"),
            (text("-0"), n(1.5), "-0", "-0"),
            (text("-0.0"), i(100), "-0", "-0"),
            (text("-0 x"), i(100), "-0", "-0"),
            (text("0"), i(-100), "-0", "0"),
            (n(-0.0), i(100), "-0", "0"),
            (i(0), i(-100), "-0", "0"),
            (Value::Undef, i(-5), "-0", "-0"),
        ] {
            assert_eq!(print(div(&a, &b).unwrap()), quotient, "{a:?} / {b:?}");
            assert_eq!(print(mul(&a, &b)), product, "{a:?} * {b:?}");
        }
        assert_eq!(print(neg(&Value::Undef)), "-0");
        assert_eq!(print(neg(&i(0))), "0");
    }

    /// Large numbers show whether an operator calculates with integers.
    #[test]
    fn undefined_operands() {
        let large = Value::Int(1 << 56);
        assert_eq!(s(add(&large, &Value::Undef)), "7.20575940379279e+16");
        assert_eq!(s(add(&Value::Undef, &large)), "7.20575940379279e+16");
        assert_eq!(s(sub(&large, &Value::Undef)), "7.20575940379279e+16");
        assert_eq!(s(add(&large, &Value::Int(0))), "72057594037927936");
        assert_eq!(s(inc(&Value::Undef)), "1");
        assert_eq!(s(rem(&Value::Undef, &Value::Int(5)).unwrap()), "0");
        assert!(rem(&Value::Int(5), &Value::Undef).is_none());
    }

    #[test]
    fn bit_operators_and_increment() {
        let st = |t: &str| Value::from(t);
        assert_eq!(s(bitop(b'|', &st("a"), &st("b"))), "c");
        assert_eq!(s(bitop(b'&', &Value::Num(1e20), &Value::Int(255))), "255");
        assert_eq!(s(bitop(b'&', &Value::Int(-3), &Value::Int(255))), "253");
        assert_eq!(s(shr(&Value::Int(-1), &Value::Int(60))), "15");
        assert_eq!(s(shl(&Value::Int(1), &Value::Int(64))), "0");
        let next = [("az", "ba"), ("Zz", "AAa"), ("a9", "b0"), ("zz", "aaa"), ("3.5", "4.5"), ("", "1"), ("-3", "-2")];
        for (a, b) in next {
            assert_eq!(s(inc(&st(a))), b);
        }
        assert_eq!(s(neg(&st("foo"))), "-foo");
        assert_eq!(s(neg(&st("-foo"))), "+foo");
        assert_eq!(s(neg(&st("10"))), "-10");
    }

    #[test]
    fn hex_and_oct() {
        let show = |f: fn(&[u8]) -> Value, t: &str| crate::warnings::catch_warnings(|| f(t.as_bytes()).to_text());
        for (t, want) in [
            ("", "0"),
            ("0X1F", "31"),
            ("x1f", "31"),
            ("00x1f", "0"),
            (" 1f", "0"),
            ("1f ", "31"),
            ("_1_f", "31"),
            ("1__f", "1"),
            ("0x_1", "1"),
            ("1\0", "1"),
            ("ffffffffffffffff", "18446744073709551615"),
            ("10000000000000000", "1.84467440737096e+19"),
            ("123456789abcdef01234", "8.5968058283707e+22"),
        ] {
            assert_eq!(show(hex, t), want, "{t}");
        }
        for (t, want) in [
            ("017", "15"),
            (" 0o17", "15"),
            ("18", "1"),
            ("x1f", "31"),
            ("0b101", "5"),
            ("0B12", "1"),
            ("-1", "0"),
            ("1777777777777777777777", "18446744073709551615"),
            ("2000000000000000000000", "1.84467440737096e+19"),
        ] {
            assert_eq!(show(oct, t), want, "{t}");
        }
    }
}
