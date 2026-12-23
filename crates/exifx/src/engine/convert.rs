// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions shared by many formats: numbers, bit masks, sizes, names and
//! [dates and times](date).

pub mod date;

use super::ExifTool;
use super::info::get_tag_name;
use crate::strf;
use crate::regex::split_words;
use crate::tables::Cx;
use crate::tables::def::Names;
use crate::unicode::wide;
use crate::value::{LookUp, Str, Value};
use crate::value::num::{self, fmt_f, numify_named, warn_undef_var};

pub use super::table::{make_description, make_tag_name};
pub use date::*;

// ---- numbers ---------------------------------------------------------------------------

/// Split a number of seconds into hours, minutes and seconds. The seconds have the given format, and `zero` is
/// their text if they are rounded up to a whole minute.
pub fn split_seconds(val: &Value, format: &str, zero: &str) -> (Value, Value, Str) {
    let units = |v: &Value, size: i64| num::int(&num::div(v, &Value::Int(size)).unwrap_or_default());
    let rest = |v: &Value, units: &Value, size: i64| num::sub(v, &num::mul(units, &Value::Int(size)));
    let mut hours = units(val, 3600);
    let left = rest(val, &hours, 3600);
    let mut minutes = units(&left, 60);
    let mut seconds = strf!(format, rest(&left, &minutes, 60));
    if numify_named(&Value::from(&seconds), "$ss", "numeric ge (>=)").to_num() >= 60.0 {
        // handle round-off problems
        seconds = zero.into();
        minutes = num::add(&minutes, &Value::Int(1));
        if minutes.to_num() >= 60.0 {
            minutes = num::sub(&minutes, &Value::Int(60));
            hours = num::add(&hours, &Value::Int(1));
        }
    }
    (hours, minutes, seconds)
}

/// Length of the number at the start of a string, or 0 if there is none:
/// `/^[+-]?(?=\d|\.\d)\d*(\.\d*)?([Ee][+-]?\d+)?/`, with any character as decimal point.
fn number_len(s: &[u8], point: u8) -> usize {
    let digits = |i: usize| s.iter().skip(i).take_while(|b| b.is_ascii_digit()).count();
    let sign = |i: usize| usize::from(matches!(s.get(i), Some(b'+' | b'-')));
    let mut end = sign(0);
    let mut n = digits(end);
    end += n;
    if s.get(end) == Some(&point) {
        let decimals = digits(end + 1);
        n += decimals;
        end += 1 + decimals;
    }
    if n == 0 {
        return 0;
    }
    if let Some(b'e' | b'E') = s.get(end) {
        let start = end + 1 + sign(end + 1);
        let n = digits(start);
        if n > 0 {
            end = start + n;
        }
    }
    end
}

/// `IsFloat`. A comma used as decimal point is changed to a period.
pub fn is_float(val: &mut Value) -> bool {
    match val {
        Value::Int(_) | Value::Uint(_) => return true,
        Value::Undef => {
            // (once for each of the two patterns)
            warn_undef_var("$_[0]", "pattern match (m//)");
            warn_undef_var("$_[0]", "pattern match (m//)");
        }
        _ => {}
    }
    let text = val.to_str();
    let line = text.strip_suffix(b"\n").unwrap_or(&text);
    if line.is_empty() {
        return false;
    }
    if number_len(line, b'.') == line.len() {
        return true;
    }
    // allow comma separators (for other locales), but translate ',' to '.'
    let is_float = number_len(line, b',') == line.len();
    if is_float {
        *val = text.iter().map(|&b| if b == b',' { b'.' } else { b }).collect::<Vec<u8>>().into();
    }
    is_float
}

/// `IsInt`: `/^[+-]?\d+$/`
pub fn is_int(val: &[u8]) -> bool {
    let v = val.strip_suffix(b"\n").unwrap_or(val);
    let d = v.strip_prefix(b"+").or(v.strip_prefix(b"-")).unwrap_or(v);
    !d.is_empty() && d.iter().all(u8::is_ascii_digit)
}

/// `IsHex`: `/^(0x)?[0-9a-f]{1,8}$/i`
pub fn is_hex(val: &[u8]) -> bool {
    let v = val.strip_suffix(b"\n").unwrap_or(val);
    let d = v.strip_prefix(b"0x").or(v.strip_prefix(b"0X")).unwrap_or(v);
    (1..=8).contains(&d.len()) && d.iter().all(u8::is_ascii_hexdigit)
}

/// `IsRational`: `m{^[-+]?\d+/\d+$}`
pub fn is_rational(val: &[u8]) -> bool {
    let val = val.strip_suffix(b"\n").unwrap_or(val);
    match val.iter().position(|&b| b == b'/') {
        Some(i) => {
            let (n, d) = (&val[..i], &val[i + 1..]);
            n.last().is_some_and(u8::is_ascii_digit) && is_int(n) && !d.is_empty() && d.iter().all(u8::is_ascii_digit)
        }
        None => false,
    }
}

/// `ToFloat`: the first number in a string, or undef.
pub fn to_float(val: &Value) -> Value {
    if let Value::Undef | Value::Int(_) | Value::Uint(_) = val {
        return val.clone();
    }
    let text = val.to_str();
    let number = (0..text.len()).map(|i| &text[i..]).find_map(|s| match number_len(s, b'.') {
        0 => None,
        // (add 0 to convert "0.0" to "0" for tests)
        n => Some(num::add(&s[..n].into(), &Value::Int(0))),
    });
    number.unwrap_or_default()
}

/// Names of the bits that are set in a list of numbers with `bits` bits (0 for 32), or their positions if there are no
/// names.
pub fn decode_bits(val: &Value, names: Option<Names>, bits: i64) -> Str {
    decode_bits_with(val, |bit| names?.look_up(bit).map(Str::from), names.is_none(), bits)
}

/// The same with a function for the names of the bits.
pub fn decode_bits_with(val: &Value, name: impl Fn(i64) -> Option<Str>, no_names: bool, bits: i64) -> Str {
    if val.is_undef() {
        warn_undef_var("$vals", "split");
    }
    let bits = if bits == 0 { 32 } else { bits };
    let mut set: Vec<Str> = Vec::new();
    let mut start = 0;
    for word in split_words(&val.to_str()) {
        let word = Value::from(word);
        num::numify_warn(&word, "bitwise and (&)");
        // (the first bit of "inf" isn't set, but all others are)
        let mask = num::to_uv(&word) & 1 | num::to_uv_again(&word) & !1;
        for n in (0..bits.min(64)).filter(|i| mask >> i & 1 != 0).map(|i| i + start) {
            set.push(match no_names {
                true => n.to_string().into(),
                false => name(n).unwrap_or_else(|| format!("[{n}]").into()),
            });
        }
        start += bits;
    }
    if set.is_empty() {
        return "(none)".into();
    }
    set.join(if no_names { &b","[..] } else { b", " }).into()
}

/// `PrintHex`: "01 02 ff"
pub fn print_hex(d: &[u8]) -> Str {
    d.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ").into()
}

// ---- sizes and durations ---------------------------------------------------------------

/// `ConvertFileSize`: "12 kB", or "12 KiB" if `binary`. Use
/// [`ExifTool::convert_file_size`] to get the units selected by the `ByteUnit` option.
pub fn convert_file_size(size: &Value, binary: bool) -> Str {
    let units = match binary {
        true => [("KiB", 1024.0), ("MiB", 1_048_576.0), ("GiB", 1_073_741_824.0)],
        false => [("kB", 1e3), ("MB", 1e6), ("GB", 1e9)],
    };
    let val = numify_named(size, "$val", "numeric lt (<)").to_num();
    if val < 2.0 * units[0].1 {
        if size.is_undef() {
            warn_undef_var("$val", "concatenation (.) or string");
        }
        return [&size.to_str()[..], b" bytes"].concat().into();
    }
    let mut next = units.iter().skip(1);
    for (name, unit) in units {
        // (a unit is used up to 2000 of it)
        let is_last = next.next().is_none_or(|(_, larger)| val < 2.0 * larger);
        if val < 10.0 * unit {
            return format!("{} {name}", fmt_f(val / unit, 1, false)).into();
        }
        if is_last {
            return format!("{} {name}", fmt_f(val / unit, 0, false)).into();
        }
    }
    Str::EMPTY
}

/// `ConvertDuration`: "0.50 s", "1:02:03" or "2 days 1:02:03". Other values than
/// numbers don't change.
pub fn convert_duration(time: &Value) -> Value {
    let mut time = time.clone();
    if !is_float(&mut time) {
        return time;
    }
    if time.to_num() == 0.0 {
        return "0 s".into();
    }
    let mut sign = "";
    if time.to_num() < 0.0 {
        (sign, time) = ("-", num::neg(&time));
    }
    if time.to_num() < 30.0 {
        return format!("{sign}{} s", fmt_f(time.to_num(), 2, false)).into();
    }
    time = num::add(&time, &0.5.into()); // to round off to nearest second
    let mut hours = date::take_units(&mut time, 3600);
    let minutes = date::take_units(&mut time, 60);
    let mut days = Str::EMPTY;
    if hours.to_num() > 24.0 {
        days = strf!("%s days ", date::take_units(&mut hours, 24));
    }
    strf!("%s%s%d:%.2d:%.2d", sign, days, hours, minutes, num::int(&time)).into()
}

/// `ConvertBitrate`: "128 kbps". Other values than numbers don't change.
pub fn convert_bitrate(val: &Value) -> Value {
    let mut val = val.clone();
    if !is_float(&mut val) {
        return val;
    }
    let mut rate = val.numify().to_num();
    let mut units = ["bps", "kbps", "Mbps", "Gbps"].into_iter().peekable();
    while let Some(unit) = units.next() {
        if rate >= 1000.0 && units.peek().is_some() {
            rate /= 1000.0;
            continue;
        }
        let text = if rate < 100.0 { num::fmt_g(rate, 3, false, false) } else { fmt_f(rate, 0, false) };
        return format!("{text} {unit}").into();
    }
    val
}

// ---- names -----------------------------------------------------------------------------

/// `ValidTagName`: is this a valid argument for the name of a tag?
///
/// - a tag name may contain `[-_A-Za-z0-9]`, but may not start with `[-0-9]`
/// - tag names may contain wildcards `[?*]`, and end with a hash `[#]`
/// - may have group name prefixes (which may have family number prefix), separated by colons
/// - a group name may be zero or more characters
pub fn valid_tag_name(name: &[u8]) -> bool {
    let is_word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let is_group = |g: &[u8]| {
        let digits = g.strip_suffix(b"*").is_some_and(|d| d.iter().all(u8::is_ascii_digit));
        digits || g.iter().all(|b| is_word(b) || *b == b'-')
    };
    let name = name.strip_suffix(b"\n").unwrap_or(name);
    let mut parts = name.rsplit(|&b| b == b':');
    let tag = parts.next().unwrap_or_default();
    let tag = tag.strip_suffix(b"#").unwrap_or(tag);
    let is_wild = |b: &u8| matches!(b, b'?' | b'*');
    let starts_well = tag.first().is_some_and(|b| !b.is_ascii_digit() && (is_word(b) || is_wild(b)));
    starts_well && tag.iter().all(|b| is_word(b) || is_wild(b) || *b == b'-') && parts.all(is_group)
}

/// The conversion of unknown tags: shortens long texts.
pub fn limit_long_value(val: &Value, cx: &mut Cx<'_>) -> Value {
    cx.limit_long_values(val)
}

impl ExifTool {
    /// `ConvertFileSize`: "12 kB", or "12 KiB" if the `ByteUnit` option is
    /// `Binary`.
    pub fn convert_file_size(&mut self, size: &Value) -> Value {
        convert_file_size(size, self.options.byte_unit.str_eq("Binary")).into()
    }

    /// `Printable`: value for a message, without control
    /// characters. The default limit is 60 characters; 0 for no limit.
    pub fn printable(&mut self, val: &Value, max_len: Option<i64>) -> Str {
        let text = match val {
            Value::Undef => return "(undef)".into(),
            Value::Ref(r) if !r.borrow().is_ref() => {
                return format!("(Binary data {} bytes)", val.data_len()).into();
            }
            _ => val.to_str(),
        };
        // (characters above 0xff aren't replaced)
        let text = wide::map(&text, |s| {
            let dots = |&b: &u8| if (b' '..=b'~').contains(&b) { b } else { b'.' };
            s.iter().filter(|&&b| b != 0).map(dots).collect::<Vec<u8>>().into()
        });
        match self.printable_len(text.char_count(), max_len) {
            Some(n) => wide::concat(&[text.slice(..text.byte_position(n)), "[snip]".into()]),
            None => text,
        }
    }

    /// Number of characters that are left in front of "[snip]" if a value is too long.
    fn printable_len(&self, len: usize, max_len: Option<i64>) -> Option<usize> {
        let verbose = self.options.verbose.to_num();
        let limit = match max_len {
            // limit to 2048 characters if verbose < 5
            _ if verbose >= 5.0 => len,
            _ if verbose >= 4.0 => 2048,
            Some(0) => len,
            Some(n) => usize::try_from(n).unwrap_or(0).max(20), // minimum length is 20
            None => 60,
        };
        (len > limit).then(|| limit - 6)
    }

    /// `LimitLongValues`: apply the `LimitLongValues` option.
    pub fn limit_long_values(&mut self, val: &Value) -> Value {
        let limit = self.options.limit_long_values.to_num();
        if val.is_undef() {
            num::warn_undef("numeric gt (>)");
            return Value::Undef;
        }
        let text = val.to_str();
        if text.len() as f64 > limit && limit >= 5.0 {
            return [&text[..limit as usize - 5], b"[...]"].concat().into();
        }
        val.clone()
    }

    /// `ConvertFileName`: change a file name from the character set of the
    /// `CharsetFileName` option to the external one.
    pub fn convert_file_name(&mut self, name: &Str) -> Str {
        let charset = self.options.charset_file_name.clone();
        if charset.truthy() { self.decode(name, &charset.to_text()) } else { name.clone() }
    }

    /// `InverseFileName`: change a file name to the character set of the
    /// `CharsetFileName` option, and backslashes to slashes.
    pub fn inverse_file_name(&mut self, name: &Str) -> Str {
        let charset = self.options.charset_file_name.clone();
        let name = match charset.truthy() {
            true => self.encode(name, &charset.to_text(), super::charset::TextOrder::Current),
            false => name.clone(),
        };
        // make sure we are using forward slashes
        name.iter().map(|&b| if b == b'\\' { b'/' } else { b }).collect::<Vec<u8>>().into()
    }

    /// `ValidateImage`: the image, repaired if necessary, or
    /// `None` if it isn't valid. This should be called from a RawConv, not a ValueConv.
    pub fn validate_image(&mut self, image: Str, tag: &str) -> Option<Str> {
        if image == "none" {
            return None;
        }
        if image.starts_with(b"Binary data") || image.starts_with(b"\xff\xd8\xff") {
            return Some(image);
        }
        // the first byte of the preview of some Minolta cameras is wrong,
        // so check for this and set it back to 0xff if necessary
        if image.get(1..4) == Some(b"\xd8\xff\xdb") {
            let mut image = image.to_vec();
            image[0] = 0xff;
            return Some(image.into());
        }
        // issue warning only if the tag was specifically requested
        let name = get_tag_name(&tag.into()).to_ascii_lowercase();
        if !self.options.ignore_minor_errors.truthy() && self.req_tag_lookup.contains(&name[..]) {
            self.warn_minor(format!("{tag} is not a valid JPEG image"), 1);
            return None;
        }
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::warnings::collect_warnings;

    /// Compared with Perl.
    #[test]
    fn floating_point_numbers() {
        for s in ["1", "-1", "+1.5", ".5", "5.", "1e5", "1.E-10", "-.5e+3", "007", "1\n"] {
            assert!(is_float(&mut s.into()), "{s}");
        }
        for s in ["", ".", "-", "+.", "e5", "1e", "1e+", "1.2.3", "1 ", " 1", "inf", "nan", "0x10", "1,2,3", "1,2.3"] {
            assert!(!is_float(&mut s.into()), "{s}");
        }
        // a comma as decimal point is changed
        for (s, expected) in [("1,5", "1.5"), (",5", ".5"), ("-5,e3", "-5.e3")] {
            let mut val = s.into();
            assert!(is_float(&mut val));
            assert_eq!(val.to_text(), expected);
        }
    }

    /// Compared with Perl. (The second warning about a value that isn't a number is caused by the change of
    /// its sign.)
    #[test]
    fn time_zones() {
        let zone = |v: &Value| {
            let (zone, warnings) = collect_warnings(|| time_zone_string(v.clone()));
            let warnings: Vec<_> = warnings.iter().map(|w| w.to_text().trim_end().to_string()).collect();
            (zone, warnings.join("; "))
        };
        for (v, expected) in [("-300", "-05:00"), ("90.6", "+01:31"), ("-1e2", "-01:40"), ("0", "+00:00")] {
            assert_eq!(zone(&v.into()), (expected.into(), String::new()), "{v}");
        }
        let number = |v: &str, op: &str| format!("Argument \"{v}\" isn't numeric in {op}");
        assert_eq!(zone(&"x".into()), ("+00:00".into(), number("x", "numeric lt (<)")));
        let twice = [number("-0.03 10", "numeric lt (<)"), number("+0.03 10", "addition (+)")].join("; ");
        assert_eq!(zone(&"-0.03 10".into()), ("-00:00".into(), twice));
        // (the result of the second time is caused by an error in Perl)
        assert_eq!(zone(&"-90 10".into()), ("--01:-29".into(), number("-90 10", "numeric lt (<)")));
        let undefined = |op: &str| format!("Use of uninitialized value $min in {op}");
        let twice = [undefined("numeric lt (<)"), undefined("addition (+)")].join("; ");
        assert_eq!(zone(&Value::Undef), ("+00:00".into(), twice));
    }
}
