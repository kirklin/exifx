// SPDX-License-Identifier: GPL-3.0-or-later
//! Perl numbers: parsing, formatting and arithmetic.
//!
//! Perl keeps integers exact (64-bit IV/UV) as long as both operands and the
//! result are integers, and falls back to doubles otherwise. The distinction is
//! visible in output (doubles print with 15 significant digits), so every
//! operator here follows the rules of the corresponding `pp_*` function.

use super::sv::Sv;
use std::cmp::Ordering;

/// Integers of magnitude below 2^53 are exact in a double, so Perl treats such
/// doubles as integers in arithmetic.
const NV_INT_LIMIT: f64 = 9_007_199_254_740_992.0;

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

/// Result of scanning a number at the start of a string.
struct Scan {
    /// Offset of the first digit or sign.
    start: usize,
    /// End of the number (0 if there is none).
    end: usize,
    /// Has a decimal point or an exponent.
    float: bool,
    /// Digits before any decimal point or exponent.
    int_end: usize,
    special: Option<f64>,
}

fn scan(s: &[u8]) -> Scan {
    let mut i = 0;
    while i < s.len() && is_space(s[i]) {
        i += 1;
    }
    let start = i;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let none = Scan { start, end: 0, float: false, int_end: 0, special: None };
    let digits = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    let int_end = i;
    let mut any = i > digits;
    let mut float = false;
    if i < s.len() && s[i] == b'.' {
        let dot = i;
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        if any || i > dot + 1 {
            float = true;
            any = true;
        }
    }
    if !any {
        // "Inf", "Infinity" and "NaN" in any case
        let rest = &s[digits..];
        let neg = s.get(start) == Some(&b'-');
        let is = |w: &str| rest.len() >= w.len() && rest[..w.len()].eq_ignore_ascii_case(w.as_bytes());
        let (val, len) = if is("infinity") {
            (f64::INFINITY, 8)
        } else if is("inf") {
            (f64::INFINITY, 3)
        } else if is("nan") {
            (f64::NAN, 3)
        } else {
            return none;
        };
        return Scan {
            start,
            end: digits + len,
            float: true,
            int_end: digits,
            special: Some(if neg { -val } else { val }),
        };
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let d = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > d {
            float = true;
            i = j;
        }
    }
    Scan { start, end: i, float, int_end, special: None }
}

/// Numeric value of a string: its leading number, or 0. Integers that fit stay
/// integers; anything with a decimal point or exponent is a double.
pub fn parse_num(s: &[u8]) -> Sv {
    // fast path for short plain integers
    if !s.is_empty() && s.len() <= 18 && s.iter().all(u8::is_ascii_digit) {
        return Sv::Int(s.iter().fold(0i64, |n, b| n * 10 + i64::from(b - b'0')));
    }
    let sc = scan(s);
    if let Some(v) = sc.special {
        return Sv::Num(v);
    }
    if sc.end == 0 {
        return signed_twice(&s[sc.start..]);
    }
    let text = std::str::from_utf8(&s[sc.start..sc.end]).unwrap_or("0");
    if !sc.float {
        let (neg, digits) = match text.as_bytes()[0] {
            b'-' => (true, &text[1..]),
            b'+' => (false, &text[1..]),
            _ => (false, text),
        };
        if let Ok(u) = digits.parse::<u64>() {
            if !neg {
                return Sv::uint(u);
            }
            if u <= 1 << 63 {
                return Sv::Int((u as i64).wrapping_neg());
            }
        }
    }
    Sv::Num(text.trim_start_matches('+').parse().unwrap_or(0.0))
}

/// Value of a string that isn't a number for Perl itself. Perl removes the sign before it
/// calls `strtod()`, which allows white space and another sign: "- 5" is -5, "--5" is 5.
fn signed_twice(s: &[u8]) -> Sv {
    let (Some(b'-' | b'+'), Some(rest)) = (s.first(), s.get(1..)) else { return Sv::Int(0) };
    let sc = scan(rest);
    if sc.end == 0 {
        return Sv::Int(0);
    }
    let n = parse_num(rest).to_num();
    Sv::Num(if s[0] == b'-' { -n } else { n })
}

/// Would Perl accept the whole string as a number (`looks_like_number`)?
/// Leading and trailing white space is allowed.
pub fn looks_like_number(s: &[u8]) -> bool {
    let sc = scan(s);
    sc.end > 0 && s[sc.end..].iter().all(|&b| is_space(b))
}

/// Same as [`Sv::numify`], with the warnings that Perl gives for undefined values and for
/// strings that aren't numbers. `op` is Perl's name of the operation ("sprintf",
/// "multiplication (*)").
pub fn numify_warn(v: &Sv, op: &str) -> Sv {
    match v {
        _ if !super::symtab::warnings_enabled() => {}
        Sv::Undef => warn_undef(op),
        Sv::Str(s) if !looks_like_number(s) => {
            let mut msg = b"Argument \"".to_vec();
            msg.extend_from_slice(&displayed(s));
            msg.extend_from_slice(format!("\" isn't numeric in {op}\n").as_bytes());
            super::warn(msg);
        }
        _ => {}
    }
    v.numify()
}

/// The warning for the use of an undefined value.
pub fn warn_undef(op: &str) {
    warn_undef_var("", op);
}

/// The warning for the use of an undefined variable. `name` is its name in the original ("$w").
pub fn warn_undef_var(name: &str, op: &str) {
    if super::symtab::warnings_enabled() {
        let space = if name.is_empty() { "" } else { " " };
        super::warn(format!("Use of uninitialized value{space}{name} in {op}\n"));
    }
}

/// A string as it is shown in a warning: control characters are replaced, and it is
/// shortened if it is long.
pub(crate) fn displayed(s: &[u8]) -> Vec<u8> {
    const LIMIT: usize = 64 - 8;
    let mut out = Vec::new();
    for &b in s {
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
    fn to_sv(self) -> Option<Sv> {
        if !self.neg || self.mag == 0 {
            Some(Sv::uint(self.mag))
        } else if self.mag <= 1 << 63 {
            Some(Sv::Int((self.mag as i64).wrapping_neg()))
        } else {
            None
        }
    }

    fn to_f64(self) -> f64 {
        let n = self.mag as f64;
        if self.neg { -n } else { n }
    }
}

/// Integer value of an operand if Perl would use integer arithmetic for it.
fn whole(v: &Sv) -> Option<Whole> {
    match v {
        Sv::Int(i) => Some(Whole::from_i64(*i)),
        Sv::Uint(u) => Some(Whole { neg: false, mag: *u }),
        Sv::Num(n) => whole_f64(*n),
        Sv::Undef => Some(Whole { neg: false, mag: 0 }),
        Sv::Str(s) => match parse_num(s) {
            Sv::Int(i) => Some(Whole::from_i64(i)),
            Sv::Uint(u) => Some(Whole { neg: false, mag: u }),
            // (a string like "10.0" stays a double, but "1e1" doesn't)
            Sv::Num(n) => {
                let sc = scan(s);
                let digits = &s[sc.start..sc.int_end.max(sc.start)];
                let has_int = digits.iter().any(u8::is_ascii_digit);
                let dot = s.get(sc.int_end) == Some(&b'.');
                if has_int && dot { None } else { whole_f64(n) }
            }
            _ => None,
        },
        other => Some(Whole::from_i64(other.addr() as i64)),
    }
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

/// Unsigned operand of a bit operator (negative numbers wrap).
pub fn to_uv(v: &Sv) -> u64 {
    match v.numify() {
        Sv::Int(i) => i as u64,
        Sv::Uint(u) => u,
        Sv::Num(n) => f64_to_uv(n),
        _ => 0,
    }
}

/// Signed integer value as used by `%d` and `int` contexts.
pub fn to_iv(v: &Sv) -> i64 {
    match v.numify() {
        Sv::Int(i) => i,
        Sv::Uint(u) => u as i64,
        Sv::Num(n) => f64_to_iv(n),
        _ => 0,
    }
}

// ---- arithmetic ------------------------------------------------------------

pub fn add(a: &Sv, b: &Sv) -> Sv {
    if let (Sv::Int(x), Sv::Int(y)) = (a, b) {
        if let Some(r) = x.checked_add(*y) {
            return Sv::Int(r);
        }
    }
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if let Some(r) = add_whole(x, y).and_then(Whole::to_sv) {
            return r;
        }
    }
    Sv::Num(a.to_num() + b.to_num())
}

pub fn sub(a: &Sv, b: &Sv) -> Sv {
    if let (Sv::Int(x), Sv::Int(y)) = (a, b) {
        if let Some(r) = x.checked_sub(*y) {
            return Sv::Int(r);
        }
    }
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if let Some(r) = add_whole(x, Whole { neg: !y.neg, mag: y.mag }).and_then(Whole::to_sv) {
            return r;
        }
    }
    Sv::Num(a.to_num() - b.to_num())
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

pub fn mul(a: &Sv, b: &Sv) -> Sv {
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if let Some(mag) = x.mag.checked_mul(y.mag) {
            if let Some(r) = (Whole { neg: x.neg != y.neg, mag }).to_sv() {
                return r;
            }
        }
    }
    Sv::Num(a.to_num() * b.to_num())
}

/// `a / b`, or `None` for division by zero (which is fatal in Perl).
pub fn div(a: &Sv, b: &Sv) -> Option<Sv> {
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        if y.mag == 0 {
            return None;
        }
        // integers that a double can't hold are divided exactly when possible
        if x.mag >= y.mag && x.mag > 1 << 53 && x.mag % y.mag == 0 {
            let r = Whole { neg: x.neg != y.neg, mag: x.mag / y.mag };
            return Some(r.to_sv().unwrap_or(Sv::Num(r.to_f64())));
        }
    }
    let d = b.to_num();
    if d == 0.0 { None } else { Some(Sv::Num(a.to_num() / d)) }
}

/// `a % b`: the result has the sign of the right operand. `None` for modulus zero.
pub fn rem(a: &Sv, b: &Sv) -> Option<Sv> {
    let split = |v: &Sv| -> (bool, Option<u64>, f64) {
        match v.numify() {
            Sv::Int(i) => (i < 0, Some(i.unsigned_abs()), 0.0),
            Sv::Uint(u) => (false, Some(u), 0.0),
            Sv::Num(n) => {
                let m = n.abs();
                (n < 0.0, (m < TWO_64).then_some(m as u64), m)
            }
            _ => (false, Some(0), 0.0),
        }
    };
    let (rneg, ru, rf) = split(b);
    let (lneg, lu, lf) = split(a);
    if let (Some(l), Some(r)) = (lu, ru) {
        if r == 0 {
            return None;
        }
        let mut m = l % r;
        if lneg != rneg && m != 0 {
            m = r - m;
        }
        return Some(if rneg {
            if m <= 1 << 63 { Sv::Int((m as i64).wrapping_neg()) } else { Sv::Num(-(m as f64)) }
        } else {
            Sv::uint(m)
        });
    }
    let l = lu.map_or(lf, |u| u as f64).floor();
    let r = ru.map_or(rf, |u| u as f64).floor();
    if r == 0.0 {
        return None;
    }
    let mut m = l % r;
    if lneg != rneg && m != 0.0 {
        m = r - m;
    }
    Some(Sv::Num(if rneg { -m } else { m }))
}

pub fn pow(a: &Sv, b: &Sv) -> Sv {
    if let (Some(x), Some(y)) = (whole(a), whole(b)) {
        // a power that is certain to fit is calculated with integers
        if !y.neg && x.mag & x.mag.wrapping_sub(1) != 0 {
            let bits = u64::from(64 - x.mag.leading_zeros());
            if y.mag.checked_mul(bits).is_some_and(|n| n <= 64) {
                let mag = (0..y.mag).fold(1u64, |r, _| r.wrapping_mul(x.mag));
                let r = Whole { neg: x.neg && y.mag & 1 == 1, mag };
                return r.to_sv().unwrap_or(Sv::Num(r.to_f64()));
            }
        }
    }
    let (x, y) = (a.to_num(), b.to_num());
    let r = x.powf(y);
    // small results of integer powers are integers again
    Sv::Num(r)
}

pub fn neg(a: &Sv) -> Sv {
    match a {
        Sv::Str(s) if !s.is_empty() && !looks_like_number(s) => match s[0] {
            b'-' => prefixed(b'+', &s[1..]),
            b'+' => prefixed(b'-', &s[1..]),
            c if c.is_ascii_alphabetic() || c == b'_' => prefixed(b'-', s),
            _ => neg_num(&a.numify()),
        },
        _ => neg_num(&a.numify()),
    }
}

fn prefixed(c: u8, rest: &[u8]) -> Sv {
    let mut v = Vec::with_capacity(rest.len() + 1);
    v.push(c);
    v.extend_from_slice(rest);
    Sv::from(v)
}

fn neg_num(a: &Sv) -> Sv {
    match a {
        Sv::Int(i) => i.checked_neg().map_or(Sv::Uint(1 << 63), Sv::Int),
        Sv::Uint(u) if *u == 1 << 63 => Sv::Int(i64::MIN),
        other => Sv::Num(-other.to_num()),
    }
}

/// `int($a)`: truncate toward zero.
pub fn int(a: &Sv) -> Sv {
    match a.numify() {
        Sv::Num(n) if (0.0..TWO_64).contains(&n) => Sv::uint(n as u64),
        Sv::Num(n) if (-TWO_63..0.0).contains(&n) => Sv::Int(n as i64),
        Sv::Num(n) => Sv::Num(n.trunc()),
        other => other,
    }
}

/// `abs($a)`
pub fn abs(a: &Sv) -> Sv {
    match a.numify() {
        Sv::Int(i) => Sv::uint(i.unsigned_abs()),
        Sv::Num(n) => Sv::Num(n.abs()),
        other => other,
    }
}

/// Numeric comparison; `None` when either side is NaN.
pub fn cmp(a: &Sv, b: &Sv) -> Option<Ordering> {
    let (x, y) = (a.numify(), b.numify());
    match (&x, &y) {
        (Sv::Int(i), Sv::Int(j)) => Some(i.cmp(j)),
        (Sv::Uint(i), Sv::Uint(j)) => Some(i.cmp(j)),
        (Sv::Int(_), Sv::Uint(_)) => Some(Ordering::Less),
        (Sv::Uint(_), Sv::Int(_)) => Some(Ordering::Greater),
        _ => x.to_num().partial_cmp(&y.to_num()),
    }
}

// ---- bit operators ---------------------------------------------------------

/// Bitwise and/or/xor: numeric unless both operands are strings, in which case
/// the bytes of the strings are combined.
pub fn bitop(op: u8, a: &Sv, b: &Sv) -> Sv {
    if let (Sv::Str(x), Sv::Str(y)) = (a, b) {
        let n = if op == b'&' { x.len().min(y.len()) } else { x.len().max(y.len()) };
        let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0);
        let v: Vec<u8> = (0..n)
            .map(|i| match op {
                b'&' => at(x, i) & at(y, i),
                b'|' => at(x, i) | at(y, i),
                _ => at(x, i) ^ at(y, i),
            })
            .collect();
        return Sv::from(v);
    }
    let (x, y) = (to_uv(a), to_uv(b));
    Sv::uint(match op {
        b'&' => x & y,
        b'|' => x | y,
        _ => x ^ y,
    })
}

/// `~$a`
pub fn bitnot(a: &Sv) -> Sv {
    match a {
        Sv::Str(s) => Sv::from(s.iter().map(|b| !b).collect::<Vec<u8>>()),
        _ => Sv::uint(!to_uv(a)),
    }
}

/// `$a << $b`
pub fn shl(a: &Sv, b: &Sv) -> Sv {
    shift(to_uv(a), to_iv(b))
}

/// `$a >> $b`
pub fn shr(a: &Sv, b: &Sv) -> Sv {
    shift(to_uv(a), to_iv(b).saturating_neg())
}

fn shift(v: u64, n: i64) -> Sv {
    Sv::uint(match n {
        0..=63 => v << n,
        -63..=-1 => v >> -n,
        _ => 0,
    })
}

/// `++$a`, including the "magic" increment of alphanumeric strings.
pub fn inc(a: &Sv) -> Sv {
    if let Sv::Str(s) = a {
        let alpha = s.iter().take_while(|b| b.is_ascii_alphabetic()).count();
        let digits = s[alpha..].iter().take_while(|b| b.is_ascii_digit()).count();
        if alpha > 0 && alpha + digits == s.len() {
            return Sv::from(magic_inc(s));
        }
        if s.is_empty() {
            return Sv::Int(1);
        }
    }
    add(&a.numify(), &Sv::Int(1))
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
pub fn hex(s: &[u8]) -> Sv {
    let digits = match s {
        [b'0', b'x' | b'X', rest @ ..] | [b'x' | b'X', rest @ ..] => rest,
        _ => s,
    };
    HEXADECIMAL.parse(digits)
}

/// `oct($s)`: an octal number, or a hexadecimal or binary one if it starts with "0x" or
/// "0b".
pub fn oct(s: &[u8]) -> Sv {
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
    fn parse(&self, s: &[u8]) -> Sv {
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
                    super::warn(format!("Illegal {} digit '{}' ignored\n", self.name, char::from(b)));
                }
                break;
            };
            big = match big {
                None if val.leading_zeros() < self.base.trailing_zeros() => {
                    super::warn(format!("Integer overflow in {} number\n", self.name));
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
            super::warn(format!("{name} number > {} non-portable\n", self.portable));
        }
        big.map_or_else(|| Sv::uint(val), Sv::Num)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: Sv) -> String {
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
        assert_eq!(s(inc(&Sv::from("--5"))), "6");
        assert!(!looks_like_number(b"--5") && !looks_like_number(b"- 5"));
    }

    /// Results of the operators in Perl 5.34.
    #[test]
    fn operators() {
        let i = Sv::Int;
        let n = Sv::Num;
        let t = |s: &str| Sv::from(s);
        assert_eq!(s(add(&i(i64::MAX), &i(1))), "9223372036854775808");
        assert_eq!(s(add(&Sv::Uint(u64::MAX), &i(1))), "1.84467440737096e+19");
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
        assert_eq!(cmp(&Sv::Uint(u64::MAX), &i(-1)), Some(Ordering::Greater));
        assert_eq!(cmp(&i(9007199254740993), &n(9007199254740992.0)), Some(Ordering::Equal));
    }

    #[test]
    fn keeps_integers() {
        let i = Sv::Int;
        let n = Sv::Num;
        assert_eq!(s(add(&n(1e15), &i(0))), "1000000000000000");
        assert_eq!(s(mul(&Sv::from("1000000000000000.0"), &i(1))), "1e+15");
        assert_eq!(s(add(&Sv::from("1e15"), &i(0))), "1000000000000000");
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

    #[test]
    fn bit_operators_and_increment() {
        let st = |t: &str| Sv::from(t);
        assert_eq!(s(bitop(b'|', &st("a"), &st("b"))), "c");
        assert_eq!(s(bitop(b'&', &Sv::Num(1e20), &Sv::Int(255))), "255");
        assert_eq!(s(bitop(b'&', &Sv::Int(-3), &Sv::Int(255))), "253");
        assert_eq!(s(shr(&Sv::Int(-1), &Sv::Int(60))), "15");
        assert_eq!(s(shl(&Sv::Int(1), &Sv::Int(64))), "0");
        for (a, b) in [("az", "ba"), ("Zz", "AAa"), ("a9", "b0"), ("zz", "aaa"), ("3.5", "4.5"), ("", "1"), ("-3", "-2")] {
            assert_eq!(s(inc(&st(a))), b);
        }
        assert_eq!(s(neg(&st("foo"))), "-foo");
        assert_eq!(s(neg(&st("-foo"))), "+foo");
        assert_eq!(s(neg(&st("10"))), "-10");
    }

    #[test]
    fn hex_and_oct() {
        let show = |f: fn(&[u8]) -> Sv, t: &str| super::super::catch_warnings(|| f(t.as_bytes()).to_text());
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
