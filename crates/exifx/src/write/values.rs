// SPDX-License-Identifier: GPL-3.0-or-later
//! Checking and encoding values (`CheckValue`, `WriteValue`...).

use crate::engine::binary::{self, set16, set16_rev, set32, set8};
use crate::engine::binary_data::split_count;
use crate::engine::convert::{is_float, is_hex, is_int, is_rational};
use crate::engine::globals;
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{num, warn, PStr, Sv};
use crate::rx;
use std::cmp::Ordering;

// ---- numbers -------------------------------------------------------------------------

/// `Rationalize($val, $max)`: a number as a fraction (numerator, denominator). `val` may also
/// be "inf", "undef", or a fraction, which doesn't change. `max` is the limit for both
/// numbers.
///
/// The result is accurate to at least 8 significant figures if possible: 3.14159265358979
/// gives 104348/33215, which equals 3.14159265392142.
///
/// @perl Image::ExifTool::Rationalize, Image::ExifTool::AssembleRational
pub fn rationalize(val: &Sv, max: i64) -> (Sv, Sv) {
    let text = val.to_pstr();
    if text == "inf" {
        return (Sv::Int(1), Sv::Int(0));
    }
    if text == "undef" {
        return (Sv::Int(0), Sv::Int(0));
    }
    // accept fractional values
    if let Some((n, d)) = fraction(text.strip_prefix(b"+").unwrap_or(&text)) {
        return (n.into(), d.into());
    }
    let val = val.to_num();
    if val == 0.0 {
        return (Sv::Int(0), Sv::Int(1));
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
        Some((n, d)) => (Sv::Int(n as i64 * sign), Sv::Int(d as i64)),
        None if val < 1.0 => (Sv::Int(sign), Sv::Int(max)),
        None => (Sv::Int(sign * max), Sv::Int(1)),
    }
}

/// Split a fraction like "-1/3".
fn fraction(s: &[u8]) -> Option<(&[u8], &[u8])> {
    let slash = s.iter().position(|&b| b == b'/')?;
    let (n, d) = (&s[..slash], &s[slash + 1..]);
    let digits = |s: &[u8]| !s.is_empty() && s.iter().all(u8::is_ascii_digit);
    (digits(n.strip_prefix(b"-").unwrap_or(n)) && digits(d)).then_some((n, d))
}

/// `Set64u($val)`: numbers with more than 53 bits may be rounded.
///
/// @perl Image::ExifTool::Set64u
pub fn set64u(val: &Sv) -> [u8; 8] {
    const WORD: Sv = Sv::Int(0x1_0000_0000);
    let high = num::int(&num::div(val, &WORD).unwrap_or_default());
    let low = num::sub(val, &num::mul(&high, &WORD));
    let (high, low) = (set32(wrapped(&high)), set32(wrapped(&low)));
    let big = binary::byte_order() == binary::Order::Big;
    let (first, second) = if big { (high, low) } else { (low, high) };
    let mut out = [0; 8];
    out[..4].copy_from_slice(&first);
    out[4..].copy_from_slice(&second);
    out
}

/// `Set64s($val)`: small negative numbers don't work due to round-off errors.
///
/// @perl Image::ExifTool::Set64s
pub fn set64s(val: &Sv) -> [u8; 8] {
    const RANGE: f64 = 4_294_967_296.0 * 4_294_967_296.0;
    if val.to_num() < 0.0 { set64u(&Sv::Num(val.to_num() + RANGE)) } else { set64u(val) }
}

/// Integer for one of the functions that only use the lowest bits.
fn wrapped(val: &Sv) -> i64 {
    num::to_uv(val) as i64
}

/// `$writeValueProc{$format}`: binary data for one number. `None` if the format isn't for
/// numbers.
///
/// @perl Image::ExifTool::Set16s, Image::ExifTool::Set32s, Image::ExifTool::SetRational64u
/// @perl Image::ExifTool::SetRational64s, Image::ExifTool::SetRational32u
/// @perl Image::ExifTool::SetRational32s, Image::ExifTool::SetFixed16u
/// @perl Image::ExifTool::SetFixed16s, Image::ExifTool::SetFixed32u
/// @perl Image::ExifTool::SetFixed32s, Image::ExifTool::SetFloat, Image::ExifTool::SetDouble
pub fn set_number(val: &Sv, format: &str) -> Option<PStr> {
    let ratio = |max| {
        let (n, d) = rationalize(val, max);
        (wrapped(&n), wrapped(&d))
    };
    let long = |max| {
        let (n, d) = ratio(max);
        PStr::from([set32(n), set32(d)].concat())
    };
    let short = |max| {
        let (n, d) = ratio(max);
        PStr::from([set16(n), set16(d)].concat())
    };
    let fixed = |scale: f64, signed: bool| {
        let n = val.to_num();
        wrapped(&num::int(&Sv::Num(n * scale + if signed && n < 0.0 { -0.5 } else { 0.5 })))
    };
    Some(match format {
        "int8u" | "int8s" => set8(wrapped(val))[..].into(),
        "int16u" | "int16s" => set16(wrapped(val))[..].into(),
        "int16uRev" => set16_rev(wrapped(val))[..].into(),
        "int32u" | "int32s" | "ifd" => set32(wrapped(val))[..].into(),
        "int64u" => set64u(val)[..].into(),
        "int64s" => set64s(val)[..].into(),
        "rational64u" => long(0xffff_ffff),
        "rational64s" => long(0x7fff_ffff),
        "rational32u" => short(0xffff),
        "rational32s" => short(0x7fff),
        "fixed16u" => set16(fixed(256.0, false))[..].into(),
        "fixed16s" => set16(fixed(256.0, true))[..].into(),
        "fixed32u" => set32(fixed(65536.0, false))[..].into(),
        "fixed32s" => set32(fixed(65536.0, true))[..].into(),
        "float" => {
            let n = val.to_num();
            // (numbers that are only slightly too large become infinite too)
            let max = f64::from(f32::MAX);
            binary::set_float(if n.abs() > max { n * f64::INFINITY } else { n })[..].into()
        }
        "double" => binary::set_double(val.to_num())[..].into(),
        _ => return None,
    })
}

// ---- values --------------------------------------------------------------------------

/// `WriteValue($val, $format, $count)`: binary data for a value in the current byte order.
/// `None` if the value isn't valid for the format.
///
/// `count` is the number of values that are separated by spaces, or the size of a string. The
/// default is 1 for numbers, and the length of a string. -1 stands for all values.
pub fn write_value(val: &Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    write_rounded_value(&mut val.clone(), format, count)
}

/// Same as [`write_value`], but the value is changed if it had to be rounded to an integer.
///
/// @perl Image::ExifTool::WriteValue
pub fn write_rounded_value(val: &mut Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    let count = count.unwrap_or(0);
    if format == "string" || format == "undef" {
        let mut data = val.to_pstr().into_vec();
        let is_string = format == "string";
        if is_string {
            data.push(0); // null-terminate strings
        }
        // adjust length of string to match specified count
        if let (1.., Ok(len)) = (count, usize::try_from(count)) {
            if len < data.len() && is_string {
                data[len - 1] = 0;
            }
            data.resize(len, 0);
        }
        return Some(data.into());
    }
    if set_number(&Sv::Int(0), format).is_none() {
        warn(format!("Sorry, Can't write {format} values on this platform\n"));
        return None;
    }
    let mut vals = split_words(&val.to_pstr()).into_iter().map(Sv::from);
    let count = match count {
        ..=-1 => vals.len() as i64,
        0 => 1, // assume 1 if count not specified
        _ => count,
    };
    let mut packed = Vec::new();
    for _ in 0..count {
        let mut v = vals.next()?;
        let text = v.to_pstr();
        // validate numerical formats
        if format.starts_with("int") {
            if !is_int(&text) && !is_hex(&text) {
                if !is_float(&mut v) {
                    return None;
                }
                v = round(&v);
                *val = v.clone();
            }
        } else if !is_float(&mut v)
            && !(format.starts_with("rational") && (text == "inf" || text == "undef" || is_rational(&text)))
        {
            return None;
        }
        packed.extend_from_slice(&set_number(&v, format)?);
    }
    Some(packed.into())
}

/// Round to the nearest integer.
fn round(val: &Sv) -> Sv {
    let half = if val.to_num() < 0.0 { -0.5 } else { 0.5 };
    num::int(&num::add(val, &Sv::Num(half)))
}

/// `$intRange{$format}`: smallest and largest number for a format.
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

/// `CheckValue(\$val, $format, $count)`: error message if a value isn't valid.
///
/// The value may change: strings are padded with nulls to the length `count`, hexadecimal
/// numbers are converted, and a floating point number is rounded for integer formats.
///
/// @perl Image::ExifTool::CheckValue
pub fn check_value(val: &mut Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    let mut count = count.unwrap_or(0);
    if format == "string" || format == "undef" {
        if count <= 0 {
            return None;
        }
        let data = val.to_pstr();
        let len = data.len() as i64;
        if format == "string" && len >= count {
            return Some("String too long".into());
        }
        if len > count {
            return Some("Data too long".into());
        }
        if len < count {
            let mut data = data.into_vec();
            data.resize(count as usize, 0);
            *val = data.into();
        }
        return None;
    }
    let vals = if count == 0 || count == 1 {
        count = 1;
        vec![val.to_pstr()]
    } else {
        split_words(&val.to_pstr())
    };
    if count < 0 {
        count = vals.len() as i64;
    }
    if vals.len() as i64 != count {
        let what = if vals.len() as i64 > count { "Too many" } else { "Not enough" };
        return Some(format!("{what} values specified ({count} required)").into());
    }
    vals.into_iter().find_map(|v| check_number(v, val, format, count == 1).err()).map(PStr::from)
}

/// Check one number. `all` is the complete value, which is replaced if the number has to be
/// converted.
fn check_number(text: PStr, all: &mut Sv, format: &str, is_single: bool) -> Result<(), String> {
    let mut v = Sv::Str(text.clone());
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
        if num::cmp(&v, &Sv::Int(min)) == Some(Ordering::Less) {
            return Err(format!("Value below {format} minimum"));
        }
        // (allow 0xfeedfeed code as value for 16-bit pointers)
        if num::cmp(&v, &Sv::uint(max)) == Some(Ordering::Greater) && !v.num_eq(&Sv::Int(0xfeed_feed)) {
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
                if let Some((n, _)) = fraction(text.strip_prefix(b"+").unwrap_or(&text)) {
                    if format.ends_with('u') && num::parse_num(n).to_num() < 0.0 {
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

/// `ReverseLookup($val, \%conv)` in scalar context: see [`reverse_lookup_all`].
pub fn reverse_lookup(et: &mut ExifTool, val: &Sv, conv: &Sv) -> Sv {
    reverse_lookup_all(et, val, conv).0
}

/// `ReverseLookup($val, \%conv)`: the key for a value in the lookup table of a conversion.
/// The value may be shortened if this is unambiguous, and its case doesn't matter. Returns
/// undef if it isn't found, and whether the reason is that several values match.
///
/// @perl Image::ExifTool::ReverseLookup
pub fn reverse_lookup_all(et: &mut ExifTool, val: &Sv, conv: &Sv) -> (Sv, bool) {
    if val.is_undef() {
        return (Sv::Undef, false);
    }
    let text = val.to_pstr();
    if let Some(v) = unknown_value(&text) {
        return (v, false);
    }
    // values and their keys (the sort order matters only if several values match exactly)
    let mut entries: Vec<(PStr, PStr)> = Vec::new();
    let mut other = None;
    if let Some(h) = conv.as_hash() {
        for (k, v) in h.iter() {
            match &k[..] {
                b"OTHER" => other = Some(v.clone()),
                b"BITMASK" | b"Notes" => {} // (these are not values)
                _ => entries.push((k.clone(), v.to_pstr())),
            }
        }
    }
    entries.sort();
    let find = text.trim_ascii_end();
    let same = |v: &[u8]| v.eq_ignore_ascii_case(find);
    let tests: [(bool, &dyn Fn(&[u8]) -> bool); 4] = [
        (true, &|v| v == find),
        (true, &same),
        // beginning of string
        (false, &|v| v.get(..find.len()).is_some_and(same)),
        // substring
        (false, &|v| find.is_empty() || v.windows(find.len()).any(same)),
    ];
    let mut multi = false;
    for (exact, test) in tests {
        let mut found = entries.iter().filter(|(_, v)| test(v)).map(|(k, _)| k);
        let Some(first) = found.next() else { continue };
        // multiple matches are bad unless they were exact
        if exact || found.next().is_none() {
            return (first.into(), false);
        }
        multi = true;
        break;
    }
    // call OTHER conversion routine if available
    let val = match other {
        Some(Sv::Code(code)) => {
            globals::set_warning(None);
            let args = &mut [val.clone(), Sv::Int(1), conv.clone()];
            crate::perl::catch_warnings(|| et.call_code(&code, args)).unwrap_or_default()
        }
        _ => Sv::Undef,
    };
    (val, multi)
}

/// The raw value in "Unknown (5)" or "Unknown (0x5)".
fn unknown_value(val: &[u8]) -> Option<Sv> {
    let rest = val.get(7..).filter(|_| val[..7].eq_ignore_ascii_case(b"Unknown"))?;
    let inner = rest.trim_ascii_start().strip_prefix(b"(")?.strip_suffix(b")")?;
    Some(match inner.strip_prefix(b"0x") {
        Some(h) if !h.is_empty() && h.iter().all(u8::is_ascii_hexdigit) => {
            crate::perl::catch_warnings(|| crate::perl::num::hex(h))
        }
        _ => inner.into(),
    })
}

impl ExifTool {
    /// `CheckBinaryData($self, $tagInfo, $valPtr)`: check a value for a table of binary data.
    ///
    /// @perl Image::ExifTool::CheckBinaryData
    pub fn check_binary_data(&mut self, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
        let set = |f: Option<PStr>| f.filter(|f| !f.is_empty() && *f != "0");
        // use default 'int8u' unless specified
        let format = set(tag.format()).or_else(|| set(tag.table().and_then(|t| t.format())));
        let format = format.unwrap_or_else(|| "int8u".into());
        let Some((format, count)) = split_count(&format) else {
            return check_value(val, &format.to_text(), None);
        };
        let format = String::from_utf8_lossy(format);
        // can't evaluate a count that depends on $size now because we don't know the size yet
        // (-1 = any count allowed)
        let any = rx!(r"\$size").is_match(count);
        check_value(val, &format, Some(if any { -1 } else { num::to_iv(&num::parse_num(count)) }))
    }

    /// `$self->CheckImage(\$val)`: error message if a value isn't a JPEG image (or empty).
    ///
    /// @perl Image::ExifTool::CheckImage
    pub fn check_image(&mut self, val: &[u8]) -> Option<PStr> {
        let ok = val.is_empty() || val.starts_with(b"\xff\xd8") || self.options.ignore_minor_errors.truthy();
        (!ok).then(|| "[Minor] Not a valid image".into())
    }
}

/// Argument of a function that encodes one number.
fn number(args: &[Sv], format: &str) -> Sv {
    set_number(args.first().unwrap_or(&Sv::Undef), format).into()
}

crate::subs! { "Image::ExifTool" =>
    Check CheckBinaryData = |et, tag, val| et.check_binary_data(tag, val);
    Val CheckImage = |et, a| et.check_image(&a.get(1).map(Sv::data).unwrap_or_default()).into();
    Val Set8u = |_, a| number(a, "int8u");
    Val Set8s = |_, a| number(a, "int8s");
    Val Set16u = |_, a| number(a, "int16u");
    Val Set16s = |_, a| number(a, "int16s");
    Val Set32u = |_, a| number(a, "int32u");
    Val Set32s = |_, a| number(a, "int32s");
    Val Set64u = |_, a| number(a, "int64u");
    Val Set64s = |_, a| number(a, "int64s");
    Val SetRational64u = |_, a| number(a, "rational64u");
    Val SetRational64s = |_, a| number(a, "rational64s");
    Val SetFixed32u = |_, a| number(a, "fixed32u");
    Val SetFixed32s = |_, a| number(a, "fixed32s");
    Val SetFloat = |_, a| number(a, "float");
    Val SetDouble = |_, a| number(a, "double");
    List Rationalize = |_, a| {
        let max = a.get(1).filter(|m| m.truthy()).map_or(0x7fff_ffff, Sv::to_int);
        let (n, d) = rationalize(a.first().unwrap_or(&Sv::Undef), max);
        vec![n, d]
    };
    Val WriteValue = |_, a| {
        let format = a.get(1).map(Sv::to_text).unwrap_or_default();
        write_value(a.first().unwrap_or(&Sv::Undef), &format, a.get(2).map(Sv::to_int)).into()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_lookups() {
        let names = ["Off", "Auto", "Auto (red-eye)", "On", "On (red-eye)", "Night Scene", "off"];
        let conv = names.iter().enumerate().map(|(i, n)| (i.to_string().into(), (*n).into())).collect();
        let conv = Sv::hash(conv);
        let mut et = ExifTool::new();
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
            assert_eq!(reverse_lookup(&mut et, &val.into(), &conv).to_text(), want, "{val}");
        }
        let (val, multi) = reverse_lookup_all(&mut et, &"red-eye".into(), &conv);
        assert!(val.is_undef() && multi);
    }
}
