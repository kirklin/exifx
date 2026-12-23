// SPDX-License-Identifier: GPL-3.0-or-later
//! Checking and encoding values.

use crate::rx;
use crate::engine::{binary, globals, ExifTool};
use crate::engine::binary_data::split_count;
use crate::engine::convert::{is_float, is_hex, is_int, is_rational};
use crate::engine::tag::TagRef;
use crate::regex::split_words;
use crate::tables::def::Conv;
use crate::value::{num, Str, Value};
use crate::value::pack::try_pack;
use crate::value::string::is_space;
use crate::warnings::warn;
use std::cmp::Ordering;

// ---- numbers -------------------------------------------------------------------------

/// A number as a fraction (numerator, denominator). `val` may also
/// be "inf", "undef", or a fraction, which doesn't change. `max` is the limit for both
/// numbers.
///
/// The result is accurate to at least 8 significant figures if possible: 3.14159265358979
/// gives 104348/33215, which equals 3.14159265392142.
pub fn rationalize(val: &Value, max: i64) -> (Value, Value) {
    if val.is_undef() {
        for op in ["string eq", "string eq", "pattern match (m//)"] {
            num::warn_undef_var("$val", op);
        }
    }
    let text = val.to_str();
    if text == "inf" {
        return (Value::Int(1), Value::Int(0));
    }
    if text == "undef" {
        return (Value::Int(0), Value::Int(0));
    }
    // accept fractional values
    if let Some((n, d)) = fraction(text.strip_prefix(b"+").unwrap_or(&text)) {
        return (n.into(), d.into());
    }
    let val = num::numify_named(val, "$val", "numeric eq (==)").to_num();
    if val == 0.0 {
        return (Value::Int(0), Value::Int(1));
    }
    if val.is_nan() {
        return (Value::Int(0), Value::Int(0)); // (the original never ends in this case)
    }
    let sign = if val < 0.0 { -1 } else { 1 };
    let (val, limit) = (val.abs(), max as f64);
    let mut best = None;
    let mut frac = val;
    // integer parts of the continued fraction
    let mut parts: Vec<f64> = Vec::new();
    loop {
        // assemble the continued fraction, starting with the last part
        let (mut n, mut d) = ((frac + 0.5).trunc(), 1.0);
        for part in parts.iter().rev() {
            (n, d) = (part * n + d, n);
        }
        if n > limit || d > limit {
            break;
        }
        best = Some((n, d)); // save last good values
        if ((n / d - val) / val).abs() < 1e-8 {
            break; // all done if error is small
        }
        let int = frac.trunc();
        parts.push(int);
        frac -= int;
        if frac == 0.0 {
            break;
        }
        frac = 1.0 / frac;
    }
    match best {
        Some((n, d)) => (Value::Int(n as i64 * sign), Value::Int(d as i64)),
        None if val < 1.0 => (Value::Int(sign), Value::Int(max)),
        None => (Value::Int(sign * max), Value::Int(1)),
    }
}

/// Split a fraction like "-1/3". A line end after it is ignored.
fn fraction(s: &[u8]) -> Option<(&[u8], &[u8])> {
    let s = s.strip_suffix(b"\n").unwrap_or(s);
    let slash = s.iter().position(|&b| b == b'/')?;
    let (n, d) = (&s[..slash], &s[slash + 1..]);
    let digits = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
    (digits(n.strip_prefix(b"-").unwrap_or(n)) && digits(d)).then_some((n, d))
}

/// Binary data for one number. `None` if the format isn't for
/// numbers, or if the number is infinite and the format only for integers.
pub fn set_number(val: &Value, format: &str) -> Option<Str> {
    try_set_number(val, format).unwrap_or_default()
}

/// Same as [`set_number`]. The error is the message for infinite numbers and NaN, where
/// ExifTool stops.
fn try_set_number(val: &Value, format: &str) -> Result<Option<Str>, Str> {
    let big = binary::byte_order() == binary::Order::Big;
    // code for `pack` with the current byte order
    let packed = |big_code, little_code, val: &Value| {
        try_pack(if big { big_code } else { little_code }, std::slice::from_ref(val))
    };
    let set = |val: &Value, format| try_set_number(val, format).map(Option::unwrap_or_default);
    let two = |first: &Str, second: &Str| Str::from([&first[..], &second[..]].concat());
    let rational = |max, numerator, denominator| -> Result<Str, Str> {
        let (n, d) = rationalize(val, max);
        Ok(two(&set(&n, numerator)?, &set(&d, denominator)?))
    };
    // negative numbers are increased by a power of two
    let unsigned = |power: Value| {
        let val = num::numify_warn(val, "numeric lt (<)");
        if val.to_num() < 0.0 { num::add(&val, &power) } else { val }
    };
    // rounded fixed-point number
    let fixed = |scale: i64, is_signed: bool| {
        let val = num::numify_warn(val, "multiplication (*)");
        let half = if is_signed && val.to_num() < 0.0 { -0.5 } else { 0.5 };
        num::int(&num::add(&num::mul(&val, &scale.into()), &half.into()))
    };
    Ok(Some(match format {
        "int8u" => packed("C", "C", val)?,
        "int8s" => packed("c", "c", val)?,
        "int16u" => packed("n", "v", val)?,
        "int16uRev" => packed("v", "n", val)?,
        "int16s" => set(&unsigned(0x1_0000.into()), "int16u")?,
        "int32u" | "ifd" => packed("N", "V", val)?,
        "int32s" => {
            let val = num::numify_warn(val, "numeric lt (<)");
            let is_negative = val.to_num() < 0.0;
            // (0xffffffff is added first)
            set(&if is_negative { num::inc(&num::add(&val, &0xffff_ffff_i64.into())) } else { val }, "int32u")?
        }
        "int64u" => {
            // (subject to round-off errors)
            const WORD: Value = Value::Int(0x1_0000_0000);
            let val = num::numify_warn(val, "division (/)");
            let high = num::int(&num::div(&val, &WORD).unwrap_or_default());
            let low = set(&num::sub(&val, &num::mul(&high, &WORD)), "int32u")?;
            let high = set(&high, "int32u")?;
            if big { two(&high, &low) } else { two(&low, &high) }
        }
        // (small negative numbers don't work due to round-off errors)
        "int64s" => set(&unsigned(Value::Num(4_294_967_296.0 * 4_294_967_296.0)), "int64u")?,
        "rational64u" => rational(0xffff_ffff, "int32u", "int32u")?,
        "rational64s" => rational(0x7fff_ffff, "int32s", "int32u")?,
        "rational32u" => rational(0xffff, "int16u", "int16u")?,
        "rational32s" => rational(0x7fff, "int16s", "int16u")?,
        "fixed16u" => set(&fixed(0x100, false), "int16u")?,
        "fixed16s" => set(&fixed(0x100, true), "int16s")?,
        "fixed32u" => set(&fixed(0x1_0000, false), "int32u")?,
        "fixed32s" => set(&fixed(0x1_0000, true), "int32s")?,
        "float" => packed("f>", "f<", val)?,
        "double" => packed("d>", "d<", val)?,
        _ => return Ok(None),
    }))
}

/// The bytes of a number for a formula.
pub fn number_bytes(val: &Value, format: &str) -> Result<Str, Str> {
    try_set_number(val, format).map(Option::unwrap_or_default)
}

// ---- values --------------------------------------------------------------------------

/// Binary data for a value in the current byte order.
/// `None` if the value isn't valid for the format.
///
/// `count` is the number of values that are separated by spaces, or the size of a string. The
/// default is 1 for numbers, and the length of a string. -1 stands for all values.
pub fn write_value(val: &Value, format: &str, count: Option<i64>) -> Option<Str> {
    write_rounded_value(&mut val.clone(), format, count)
}

/// Same as [`write_value`], but the value is changed if it had to be rounded to an integer.
pub fn write_rounded_value(val: &mut Value, format: &str, count: Option<i64>) -> Option<Str> {
    try_write_value(val, format, count).unwrap_or_default()
}

/// Same as [`write_rounded_value`], with the message if a number is infinite after rounding.
fn try_write_value(val: &mut Value, format: &str, count: Option<i64>) -> Result<Option<Str>, Str> {
    let count = count.unwrap_or(0);
    if format == "string" || format == "undef" {
        let is_string = format == "string";
        if val.is_undef() && !is_string && count <= 0 {
            return Ok(None);
        }
        let mut data = val.to_str().into_vec();
        if is_string {
            data.push(0); // null-terminate strings
        } else if val.is_undef() {
            num::warn_undef("subtraction (-)");
        }
        // adjust length of string to match specified count
        if let (1.., Ok(len)) = (count, usize::try_from(count)) {
            if len < data.len() && is_string {
                data[len - 1] = 0;
            }
            data.resize(len, 0);
        }
        return Ok(Some(data.into()));
    }
    if set_number(&Value::Int(0), format).is_none() {
        warn(format!("Sorry, Can't write {format} values on this platform\n"));
        return Ok(None);
    }
    if val.is_undef() {
        num::warn_undef_var("$val", "split");
    }
    let mut vals = split_words(&val.to_str()).into_iter().map(Value::from);
    let count = match count {
        ..=-1 => vals.len() as i64,
        0 => 1, // assume 1 if count not specified
        _ => count,
    };
    let mut packed = Vec::new();
    for _ in 0..count {
        let Some(mut v) = vals.next() else { return Ok(None) };
        let text = v.to_str();
        // validate numerical formats
        if format.starts_with("int") {
            if !is_int(&text) && !is_hex(&text) {
                if !is_float(&mut v) {
                    return Ok(None);
                }
                v = round(&v);
                *val = v.clone();
            }
        } else if !is_float(&mut v)
            && !(format.starts_with("rational") && (text == "inf" || text == "undef" || is_rational(&text)))
        {
            return Ok(None);
        }
        packed.extend_from_slice(&try_set_number(&v, format)?.unwrap_or_default());
    }
    Ok(Some(packed.into()))
}

/// Round to the nearest integer.
fn round(val: &Value) -> Value {
    let half = if val.to_num() < 0.0 { -0.5 } else { 0.5 };
    num::int(&num::add(val, &Value::Num(half)))
}

/// The smallest and largest number for a format.
fn int_range(format: &str) -> Option<(i64, u64)> {
    Some(match format {
        "int8u" => (0, 0xff),
        "int8s" => (-0x80, 0x7f),
        "int16u" | "int16uRev" => (0, 0xffff),
        "int16s" => (-0x8000, 0x7fff),
        "int32u" => (0, 0xffff_ffff),
        "int32s" => (-0x8000_0000, 0x7fff_ffff),
        "int64u" => (0, u64::MAX),
        "int64s" => (i64::MIN, i64::MAX as u64),
        _ => return None,
    })
}

/// The error message if a value isn't valid.
///
/// The value may change: strings are padded with nulls to the length `count`, hexadecimal
/// numbers are converted, and a floating point number is rounded for integer formats.
pub fn check_value(val: &mut Value, format: &str, count: Option<i64>) -> Option<Str> {
    check_values(val, format, &count.map_or(Value::Undef, Value::Int))
}

/// [`check_value`] for a count that may be anything. The count in the definition of a format is an
/// expression, which can't be evaluated when a value is checked.
fn check_values(val: &mut Value, format: &str, count: &Value) -> Option<Str> {
    if format == "string" || format == "undef" {
        if !count.truthy() {
            return None;
        }
        let max = num::numify_warn(count, "numeric gt (>)").to_num();
        if max.is_nan() || max <= 0.0 {
            return None;
        }
        let data = val.to_str();
        let len = data.len() as f64;
        if format == "string" && len >= max {
            return Some("String too long".into());
        }
        if len > max {
            return Some("Data too long".into());
        }
        if len < max {
            let mut data = data.into_vec();
            data.resize(data.len() + (max - len) as usize, 0);
            *val = data.into();
        }
        return None;
    }
    let (count, number) = match count.truthy() {
        true => (count.to_str(), num::numify_warn(count, "numeric ne (!=)")),
        false => ("1".into(), Value::Int(1)),
    };
    let is_single = number.num_eq(&Value::Int(1));
    let vals: Vec<Value> = match is_single {
        true => vec![val.clone()],
        false => split_words(&val.to_str()).into_iter().map(Value::from).collect(),
    };
    // (any number of values is allowed if the count is negative)
    if num::cmp(&number, &Value::Int(0)) != Some(Ordering::Less) {
        let order = num::cmp(&Value::Int(vals.len() as i64), &number);
        if order != Some(Ordering::Equal) {
            let what = if order == Some(Ordering::Greater) { "Too many" } else { "Not enough" };
            return Some(crate::strcat![what, " values specified (", count, " required)"]);
        }
    }
    let is_single = is_single || vals.len() == 1;
    vals.into_iter().find_map(|v| check_number(v, val, format, is_single).err()).map(Str::from)
}

/// Check one number. `all` is the complete value, which is replaced if the number has to be
/// converted.
fn check_number(mut v: Value, all: &mut Value, format: &str, is_single: bool) -> Result<(), String> {
    // (a number may be above the limit even if its text isn't: "2147483647" for 2147483647.0000008)
    let text = v.to_str();
    if format.starts_with("int") {
        // make sure the value is integer
        if !is_int(&text) {
            if is_hex(&text) {
                v = num::hex(&text);
            } else {
                // round single floating point values to the nearest integer
                if !is_float(&mut v) || !is_single {
                    return Err("Not an integer".into());
                }
                v = round(&v);
            }
            *all = v.clone();
        }
        let (min, max) = int_range(format).ok_or_else(|| format!("Bad int format: {format}"))?;
        if num::cmp(&v, &Value::Int(min)) == Some(Ordering::Less) {
            return Err(format!("Value below {format} minimum"));
        }
        // (allow 0xfeedfeed code as value for 16-bit pointers)
        if num::cmp(&v, &Value::uint(max)) == Some(Ordering::Greater) && !v.num_eq(&Value::Int(0xfeed_feed)) {
            return Err(format!("Value above {format} maximum"));
        }
    } else if format.starts_with("rational") || format == "float" || format == "double" {
        let is_ratio = format.starts_with("rational");
        // make sure the value is a valid floating point number
        if !is_float(&mut v) {
            // allow 'inf', 'undef' and fractional rational values
            if is_ratio {
                if text == "inf" || text == "undef" {
                    return Ok(());
                }
                if is_rational(&text) {
                    if format.ends_with('u') && num::parse_num(&text).to_num() < 0.0 {
                        return Err("Must be an unsigned rational".into());
                    }
                    return Ok(());
                }
            }
            return Err("Not a floating point number".into());
        }
        if is_ratio && format.ends_with('u') && v.to_num() < 0.0 {
            return Err("Must be a positive number".into());
        }
    }
    Ok(())
}

/// The key for a value in the lists of a conversion: see [`reverse_lookup_all`].
pub fn reverse_lookup(val: &Value, conv: Conv) -> Value {
    reverse_lookup_all(val, conv).0
}

/// The key for a value in the lists of a conversion. The value may be shortened if this is unambiguous, and its case
/// doesn't matter. Returns undef if it isn't found, and whether the reason is that several values match.
pub fn reverse_lookup_all(val: &Value, conv: Conv) -> (Value, bool) {
    reverse_lookup_translated(val, conv, |name| name)
}

/// The same with names in another language: `translate` is used for each of the names.
pub fn reverse_lookup_translated(val: &Value, conv: Conv, translate: impl Fn(Str) -> Str) -> (Value, bool) {
    let name = |name: Value| name.defined().map(|name| translate(name.to_str()));
    let names = conv.entries().into_iter().map(|(key, text)| (key.to_str(), name(text)));
    let (key, is_ambiguous) = find_key(val, names.collect());
    match conv.other() {
        Some((other, lookup)) if key.is_undef() && val.is_defined() => {
            globals::set_warning(None);
            (crate::warnings::catch_warnings(|| other(val, true, lookup)), is_ambiguous)
        }
        _ => (key, is_ambiguous),
    }
}

/// Find the key for a name in a list of keys and names: see [`reverse_lookup_all`].
pub fn find_key(val: &Value, mut names: Vec<(Str, Option<Str>)>) -> (Value, bool) {
    if val.is_undef() {
        return (Value::Undef, false);
    }
    let text = val.to_str();
    if let Some(v) = unknown_value(&text) {
        return (v, false);
    }
    names.sort(); // (the order matters only if several values match exactly)
    let has_undef = names.iter().any(|(_, v)| v.is_none());
    let find = &text[..text.iter().rposition(|&b| !is_space(b)).map_or(0, |i| i + 1)];
    let same = |v: &[u8]| v.eq_ignore_ascii_case(find);
    let tests: [(bool, &dyn Fn(&[u8]) -> bool); 4] = [
        (true, &|v| v == find),
        (true, &same),
        // beginning of string
        (false, &|v| v.get(..find.len()).is_some_and(same)),
        // substring
        (false, &|v| find.is_empty() || v.windows(find.len()).any(same)),
    ];
    for (exact, test) in tests {
        if has_undef {
            num::warn_undef_var("$_", "pattern match (m//)");
        }
        let mut found = (0..names.len()).filter(|&i| test(names[i].1.as_deref().unwrap_or_default()));
        let Some(first) = found.next() else { continue };
        // multiple matches are bad unless they were exact
        // (or the value ends with "$", since the original looks for this in its patterns)
        if exact || find.ends_with(b"$") || found.next().is_none() {
            if names[..=first].iter().any(|(_, v)| v.is_none()) {
                num::warn_undef("pattern match (m//)");
            }
            return (Value::from(&names[first].0), false);
        }
        return (Value::Undef, true);
    }
    (Value::Undef, false)
}

/// The raw value in "Unknown (5)" or "Unknown (0x5)".
fn unknown_value(val: &[u8]) -> Option<Value> {
    let val = rx!(r"^Unknown\s*\((.*)\)$"; "i").captures(val)?.str(1);
    Some(match rx!(r"^0x([\da-fA-F]+)$").captures(&val) {
        // (without the warning "Hexadecimal number > 0xffffffff non-portable")
        Some(hex) => crate::warnings::collect_warnings(|| num::hex(&hex[1])).0,
        None => val.into(),
    })
}

impl ExifTool {
    /// Check a value for a table of binary data.
    pub fn check_binary_data(&mut self, tag: &TagRef, val: &mut Value) -> Option<Str> {
        let set = |f: Option<Str>| f.filter(|f| !f.is_empty() && *f != "0");
        // use default 'int8u' unless specified
        let format = set(tag.format()).or_else(|| set(tag.table().and_then(|t| t.format())));
        let format = format.unwrap_or_else(|| "int8u".into());
        // any number of values is allowed if it depends on the data, because this isn't known yet
        if tag.count_fn().is_some() {
            return check_values(val, &format.to_text(), &Value::Int(-1));
        }
        match split_count(&format) {
            Some((format, count)) => check_values(val, &String::from_utf8_lossy(format), &count.into()),
            None => check_value(val, &format.to_text(), None),
        }
    }

    /// The error message if a value isn't a JPEG image (or empty).
    pub fn check_image(&mut self, val: &[u8]) -> Option<Str> {
        let ok = val.is_empty() || val.starts_with(b"\xff\xd8") || self.options.ignore_minor_errors.truthy();
        (!ok).then(|| "[Minor] Not a valid image".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::{set_order, Order};

    fn hex(d: &[u8]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Results of Rationalize in Perl, for different limits.
    #[test]
    fn fractions() {
        #[rustfmt::skip]
        let tests = [
            ("3.14159265358979", 0x7fffffff, "104348/33215"), ("3.14159265358979", 0xffff, "355/113"),
            ("0.1", 0x7fffffff, "1/10"), ("1/3", 0x7fffffff, "1/3"), ("+5/2", 0x7fffffff, "5/2"),
            ("-3/4", 0x7fffffff, "-3/4"), ("inf", 0x7fffffff, "1/0"), ("undef", 0x7fffffff, "0/0"),
            ("0", 0x7fffffff, "0/1"), ("0.0", 0x7fffffff, "0/1"), ("-2.5", 0x7fffffff, "-5/2"),
            ("1e-12", 0x7fffffff, "0/1"), ("1000000000000", 0x7fffffff, "2147483647/1"),
            ("1000000000000", 0xffffffff, "4294967295/1"), ("1000000000000", 0xffff, "65535/1"),
            ("1000000000000", 0x7fff, "32767/1"), ("123456.789", 0x7fffffff, "2345679/19"),
            ("123456.789", 0xffff, "65535/1"), ("123456.789", 0x7fff, "32767/1"),
            ("0.33333333", 0x7fffffff, "33333333/100000000"), ("0.33333333", 0xffff, "1/3"),
            ("5000000000", 0x7fffffff, "2147483647/1"), ("5000000000", 0xffffffff, "4294967295/1"),
            ("5000000000", 0xffff, "65535/1"), ("5000000000", 0x7fff, "32767/1"),
            ("1.0000001", 0x7fffffff, "10000001/10000000"), ("1.0000001", 0xffff, "1/1"),
            ("1e-3", 0x7fffffff, "1/1000"), ("4294967295", 0x7fffffff, "2147483647/1"),
            ("4294967295", 0xffffffff, "4294967295/1"), ("4294967295", 0xffff, "65535/1"),
            ("4294967295", 0x7fff, "32767/1"), ("2147483648", 0x7fffffff, "2147483647/1"),
            ("2147483648", 0xffffffff, "2147483648/1"), ("2147483648", 0xffff, "65535/1"),
            ("2147483648", 0x7fff, "32767/1"),
        ];
        for (val, max, expected) in tests {
            let (n, d) = rationalize(&val.into(), max);
            assert_eq!(format!("{}/{}", n.to_text(), d.to_text()), expected, "{val} {max}");
        }
    }

    /// Results of WriteValue in Perl for big and little endian ("-" if it isn't possible).
    #[test]
    fn binary_values() {
        #[rustfmt::skip]
        let tests = [
            ("5", "int8u", 0, "05", "05"), ("-5", "int8s", 0, "fb", "fb"), ("300", "int8u", 0, "2c", "2c"),
            ("65537", "int16u", 0, "0001", "0100"), ("-2", "int16s", 0, "fffe", "feff"),
            ("1.6", "int16u", 0, "0002", "0200"), ("-1.5", "int16s", 0, "fffe", "feff"),
            ("0x1f", "int16u", 0, "0000", "0000"), ("12ab", "int32u", 0, "0000000c", "0c000000"),
            ("1 2 3", "int16u", 3, "000100020003", "010002000300"),
            ("1 2 3", "int16u", -1, "000100020003", "010002000300"), ("1 2", "int16u", 3, "-", "-"),
            ("1 2 3", "int16u", 0, "0001", "0100"), ("258", "int16uRev", 0, "0201", "0102"),
            ("4294967295", "int32u", 0, "ffffffff", "ffffffff"), ("-1", "int32s", 0, "ffffffff", "ffffffff"),
            ("5000000000", "int32u", 0, "2a05f200", "00f2052a"),
            ("-1", "int64s", 0, "0000000000000000", "0000000000000000"),
            ("-5000000000", "int64s", 0, "fffffffed5fa1000", "0010fad5feffffff"),
            ("5000000000", "int64u", 0, "000000012a05f200", "00f2052a01000000"),
            ("18446744073709551615", "int64u", 0, "0000000000000000", "0000000000000000"),
            ("9007199254740993", "int64u", 0, "0020000000000001", "0100000000002000"),
            ("1311768467463790320", "int64u", 0, "123456789abcdef0", "f0debc9a78563412"),
            ("0.1", "rational64u", 0, "000000010000000a", "010000000a000000"),
            ("-0.1", "rational64s", 0, "ffffffff0000000a", "ffffffff0a000000"),
            ("0.1", "rational32u", 0, "0001000a", "01000a00"), ("-0.1", "rational32s", 0, "ffff000a", "ffff0a00"),
            ("1/3 inf", "rational64u", -1, "00000001000000030000000100000000", "01000000030000000100000000000000"),
            ("undef", "rational64u", 0, "0000000000000000", "0000000000000000"),
            ("-1/3", "rational64s", 0, "ffffffff00000003", "ffffffff03000000"),
            ("1.5", "fixed16u", 0, "0180", "8001"), ("-1.5", "fixed16s", 0, "fe80", "80fe"),
            ("1.23456", "fixed32u", 0, "00013c0c", "0c3c0100"), ("-1.23456", "fixed32s", 0, "fffec3f4", "f4c3feff"),
            ("-3.14159", "float", 0, "c0490fd0", "d00f49c0"), ("1e39", "float", 0, "7f800000", "0000807f"),
            ("3.4028235677973366e38", "float", 0, "7f800000", "0000807f"),
            ("1,5", "float", 0, "3fc00000", "0000c03f"),
            ("-3.14159", "double", 0, "c00921f9f01b866e", "6e861bf0f92109c0"), ("abc", "float", 0, "-", "-"),
            ("77", "ifd", 0, "0000004d", "4d000000"), ("abc", "string", 0, "61626300", "61626300"),
            ("abc", "string", 3, "616200", "616200"), ("abc", "string", 6, "616263000000", "616263000000"),
            ("abc", "string", 2, "6100", "6100"), ("abc", "undef", 0, "616263", "616263"),
            ("abc", "undef", 2, "6162", "6162"), ("abc", "undef", 5, "6162630000", "6162630000"),
            ("", "string", 0, "00", "00"), ("", "int8u", 0, "-", "-"),
            ("-3", "int64s", 0, "0000000000000000", "0000000000000000"), ("1.5", "ifd", 0, "00000001", "01000000"),
            ("99999999999999999999", "int32u", 0, "ffffffff", "ffffffff"), ("1e3", "int16u", 0, "03e8", "e803"),
        ];
        for (val, format, count, big, little) in tests {
            for (order, expected) in [(Order::Big, big), (Order::Little, little)] {
                set_order(order);
                let data = write_value(&val.into(), format, Some(count).filter(|n| *n != 0));
                assert_eq!(data.map_or("-".into(), |d| hex(&d)), expected, "{val} {format} {count}");
            }
        }
        set_order(Order::Big);
        // the caller gets the rounded value
        for (val, expected) in [("1.6", "2"), ("-1.5", "-2"), ("7", "7")] {
            let mut val = Value::from(val);
            write_rounded_value(&mut val, "int16s", None);
            assert_eq!(val.to_text(), expected);
        }
    }

    /// Results of CheckValue in Perl: error message and changed value.
    #[test]
    fn checked_values() {
        #[rustfmt::skip]
        let tests = [
            ("5", "int8u", None, "", "5"), ("256", "int8u", None, "Value above int8u maximum", "256"),
            ("-1", "int8u", None, "Value below int8u minimum", "-1"), ("0x1f", "int8u", None, "", "31"),
            ("1.6", "int16u", None, "", "2"), ("-1.6", "int16s", None, "", "-2"),
            ("x", "int16u", None, "Not an integer", "x"), ("1 2", "int16u", None, "Not an integer", "1 2"),
            ("1 2", "int16u", Some(3), "Not enough values specified (3 required)", "1 2"),
            ("1 2 3 4", "int16u", Some(3), "Too many values specified (3 required)", "1 2 3 4"),
            ("1 2 3", "int16u", Some(-1), "", "1 2 3"), ("", "int16u", Some(-1), "", ""),
            ("1.5 2", "int16u", Some(2), "Not an integer", "1.5 2"), ("0x10 5", "int16u", Some(2), "", "16"),
            ("4277009101", "int16u", None, "Value above int16u maximum", "4277009101"),
            ("4277009102", "int16u", None, "Value above int16u maximum", "4277009102"),
            ("18446744073709551615", "int64u", None, "", "18446744073709551615"),
            ("18446744073709551616", "int64u", None, "", "18446744073709551616"),
            ("-9223372036854775808", "int64s", None, "", "-9223372036854775808"),
            ("-1", "rational64u", None, "Must be a positive number", "-1"),
            ("-1/2", "rational64u", None, "Must be an unsigned rational", "-1/2"),
            ("-1/2", "rational64s", None, "", "-1/2"), ("inf", "rational64u", None, "", "inf"),
            ("undef", "rational64s", None, "", "undef"),
            ("inf", "float", None, "Not a floating point number", "inf"),
            ("1/2", "float", None, "Not a floating point number", "1/2"), ("1,5", "double", None, "", "1,5"),
            ("1.5 x", "float", Some(2), "Not a floating point number", "1.5 x"), ("abc", "string", None, "", "abc"),
            ("abc", "string", Some(3), "String too long", "abc"), ("abc", "string", Some(4), "", "abc\x00"),
            ("abc", "string", Some(6), "", "abc\x00\x00\x00"), ("abc", "undef", Some(2), "Data too long", "abc"),
            ("abc", "undef", Some(3), "", "abc"), ("abc", "undef", Some(4), "", "abc\x00"),
            ("abc", "undef", Some(0), "", "abc"), ("7", "fixed32s", None, "", "7"), ("x", "ifd", None, "", "x"),
            ("5", "int8x", None, "Bad int format: int8x", "5"), ("5 ", "int8u", None, "Not an integer", "5 "),
            ("+5", "int8u", None, "", "+5"), ("1 2", "int16u", Some(1), "Not an integer", "1 2"),
            ("", "int8u", None, "Not an integer", ""),
            ("1 2 -3", "rational64u", Some(3), "Must be a positive number", "1 2 -3"),
            ("+-1/3", "rational64s", None, "Not a floating point number", "+-1/3"),
            ("1/3\n", "rational64u", None, "", "1/3\n"),
            ("-1/3\n", "rational64u", None, "Must be an unsigned rational", "-1/3\n"),
            ("1/3\n\n", "rational64u", None, "Not a floating point number", "1/3\n\n"),
            ("inf\n", "rational64u", None, "Not a floating point number", "inf\n"),
            ("1.5\n", "int8u", None, "", "2"), ("0x1f\n", "int8u", None, "", "31"), ("1e3", "int16u", None, "", "483"),
        ];
        for (val, format, count, error, expected) in tests {
            let mut val2 = Value::from(val);
            let err = check_value(&mut val2, format, count);
            assert_eq!(err.unwrap_or_default().to_text(), error, "{val} {format} {count:?}");
            assert_eq!(val2.to_text(), expected, "{val} {format} {count:?}");
        }
    }

    #[test]
    fn reverse_lookups() {
        let names = ["Off", "Auto", "Auto (red-eye)", "On", "On (red-eye)", "Night Scene", "off"];
        let names: Vec<(i64, &'static str)> = (0..).zip(names).collect();
        let conv = Conv::Map(names.leak());
        for (val, want) in [
            ("Off", "0"),
            ("off", "6"),
            ("OFF", "0"),
            ("AUTO", "1"),
            ("auto (red-eye) \n", "2"),
            ("night", "5"),
            ("Scene", "5"),
            ("Unknown (12)", "12"),
            ("unknown(0x1F)", "31"),
            ("Unknown (0xg)", "0xg"),
            ("nothing", ""),
        ] {
            assert_eq!(reverse_lookup(&val.into(), conv).to_text(), want, "{val}");
        }
        let (val, is_ambiguous) = reverse_lookup_all(&"red-eye".into(), conv);
        assert!(val.is_undef() && is_ambiguous);
    }
}
