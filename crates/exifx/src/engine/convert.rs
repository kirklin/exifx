// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions shared by many formats: dates, times, sizes and names.

use super::ExifTool;
use crate::perl::time::{gmtime, localtime};
use crate::perl::{HashRef, PStr, Sv};

pub use super::table::{make_description, make_tag_name};

/// `IsFloat($val)`. A comma used as decimal point is changed to a period.
///
/// @perl Image::ExifTool::IsFloat
pub fn is_float(val: &mut Sv) -> bool {
    if matches!(val, Sv::Int(_) | Sv::Uint(_)) {
        return true;
    }
    let text = val.to_pstr();
    if is_decimal(&text, b'.') {
        return true;
    }
    // allow comma separators (for other locales), but translate ',' to '.'
    let is_float = is_decimal(&text, b',');
    if is_float {
        *val = text.iter().map(|&b| if b == b',' { b'.' } else { b }).collect::<Vec<u8>>().into();
    }
    is_float
}

/// `/^[+-]?(?=\d|\.\d)\d*(\.\d*)?([Ee]([+-]?\d+))?$/` with a different decimal point.
fn is_decimal(s: &[u8], point: u8) -> bool {
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let unsigned = |s| <[u8]>::strip_prefix(s, b"+").or(s.strip_prefix(b"-")).unwrap_or(s);
    let mut s = unsigned(s.strip_suffix(b"\n").unwrap_or(s));
    let n = digits(s);
    s = &s[n..];
    if let Some(rest) = s.strip_prefix(&[point]) {
        let decimals = digits(rest);
        if n == 0 && decimals == 0 {
            return false;
        }
        s = &rest[decimals..];
    } else if n == 0 {
        return false;
    }
    match s.strip_prefix(b"e").or(s.strip_prefix(b"E")).map(unsigned) {
        Some(exponent) => !exponent.is_empty() && digits(exponent) == exponent.len(),
        None => s.is_empty(),
    }
}

/// `IsInt($val)`: `/^[+-]?\d+$/`
///
/// @perl Image::ExifTool::IsInt
pub fn is_int(val: &[u8]) -> bool {
    let v = val.strip_suffix(b"\n").unwrap_or(val);
    let d = v.strip_prefix(b"+").or(v.strip_prefix(b"-")).unwrap_or(v);
    !d.is_empty() && d.iter().all(u8::is_ascii_digit)
}

/// `IsHex($val)`: `/^(0x)?[0-9a-f]{1,8}$/i`
///
/// @perl Image::ExifTool::IsHex
pub fn is_hex(val: &[u8]) -> bool {
    let v = val.strip_suffix(b"\n").unwrap_or(val);
    let d = v.strip_prefix(b"0x").or(v.strip_prefix(b"0X")).unwrap_or(v);
    (1..=8).contains(&d.len()) && d.iter().all(u8::is_ascii_hexdigit)
}

/// `IsRational($val)`: `m{^[-+]?\d+/\d+$}`
///
/// @perl Image::ExifTool::IsRational
pub fn is_rational(val: &[u8]) -> bool {
    match val.iter().position(|&b| b == b'/') {
        Some(i) => {
            let d = val[i + 1..].strip_suffix(b"\n").unwrap_or(&val[i + 1..]);
            is_int(&val[..i]) && !d.is_empty() && d.iter().all(u8::is_ascii_digit)
        }
        None => false,
    }
}

/// `ToFloat($val)`: the first number in a string, or undef.
///
/// @perl Image::ExifTool::ToFloat
pub fn to_float(val: &Sv) -> Sv {
    val.clone() // TODO(port)
}

/// `DecodeBits($val, $lookup, $bits)`: names of the bits that are set.
///
/// @perl Image::ExifTool::DecodeBits
pub fn decode_bits(val: &Sv, lookup: Option<&HashRef>, bits: i64) -> PStr {
    let _ = (lookup, bits);
    val.to_pstr() // TODO(port)
}

/// `ValidTagName($name)`
///
/// @perl Image::ExifTool::ValidTagName
pub fn valid_tag_name(name: &[u8]) -> bool {
    let _ = name;
    true // TODO(port)
}

/// `ConvertTimeSpan($val, $mult)`: "1 days 2:03:04"
///
/// @perl Image::ExifTool::ConvertTimeSpan
pub fn convert_time_span(val: &Sv, mult: Option<f64>) -> Sv {
    let _ = mult;
    val.clone() // TODO(port)
}

/// `GetTimeZone(\@localtime, \@gmtime)`: difference between local time and UTC in minutes at a
/// Unix time.
///
/// @perl Image::ExifTool::GetTimeZone
pub fn get_time_zone(time: i64) -> i64 {
    let (local, utc) = (localtime(time), gmtime(time));
    let minutes = local.hour * 60 + local.min - (utc.hour * 60 + utc.min);
    // adjust for the one day difference
    // (accounting for the case where one date wraps to the first of the next month)
    let days = match local.mday - utc.mday {
        diff @ -1..=1 => diff,
        _ if local.mday == 1 => 1,
        _ => -1,
    };
    minutes + days * 24 * 60
}

/// `TimeZoneString($minutes)`: "+HH:MM"
///
/// @perl Image::ExifTool::TimeZoneString
pub fn time_zone_string(minutes: i64) -> String {
    let _ = minutes;
    String::new() // TODO(port)
}

/// `TimeZoneString(\@localtime, $time)`: time zone in effect at a Unix time.
pub fn local_time_zone(time: i64) -> String {
    let _ = time;
    String::new() // TODO(port)
}

/// `ConvertUnixTime($time, $toLocal, $dec)`: EXIF date and time for a Unix time. `dec`
/// is the number of decimals for the seconds, negative to remove trailing zeros, or
/// `None` for the `SystemTimeRes` option.
///
/// @perl Image::ExifTool::ConvertUnixTime
pub fn convert_unix_time(time: &Sv, to_local: bool, dec: Option<i64>) -> PStr {
    let _ = (time, to_local, dec);
    PStr::EMPTY // TODO(port)
}

/// `GetUnixTime($str, $isLocal)`: Unix time of an EXIF date and time. `is_local` is 1
/// if it has no time zone and is a local time, 2 if it is UTC.
///
/// @perl Image::ExifTool::GetUnixTime
pub fn get_unix_time(s: &[u8], is_local: i64) -> Option<Sv> {
    let _ = (s, is_local);
    None // TODO(port)
}

/// `ConvertDuration($seconds)`: "0.5 s" or "1:02:03"
///
/// @perl Image::ExifTool::ConvertDuration
pub fn convert_duration(time: &Sv) -> Sv {
    time.clone() // TODO(port)
}

/// `ConvertBitrate($bitrate)`: "128 kbps"
///
/// @perl Image::ExifTool::ConvertBitrate
pub fn convert_bitrate(val: &Sv) -> Sv {
    val.clone() // TODO(port)
}

/// `PrintHex($data)`: "01 02 ff"
pub fn print_hex(d: &[u8]) -> PStr {
    d.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ").into()
}

impl ExifTool {
    /// `$self->Printable($val, $maxLen)`: value for a message, without control
    /// characters. The default limit is 60 characters; 0 for no limit.
    ///
    /// @perl Image::ExifTool::Printable
    pub fn printable(&mut self, val: &Sv, max_len: Option<i64>) -> PStr {
        let _ = max_len;
        val.data() // TODO(port)
    }

    /// `$self->ConvertDateTime($date)`: apply the `DateFormat` and `GlobalTimeShift`
    /// options.
    ///
    /// @perl Image::ExifTool::ConvertDateTime
    pub fn convert_date_time(&mut self, date: &Sv) -> Sv {
        date.clone() // TODO(port)
    }

    /// `ConvertFileSize($size, $self)`: "12 kB"
    ///
    /// @perl Image::ExifTool::ConvertFileSize
    pub fn convert_file_size(&mut self, val: &Sv) -> Sv {
        val.clone() // TODO(port)
    }

    /// `$self->ConvertFileName($name)`
    ///
    /// @perl Image::ExifTool::ConvertFileName
    pub fn convert_file_name(&mut self, name: &PStr) -> PStr {
        name.clone() // TODO(port)
    }

    /// `$self->InverseFileName($name)`
    ///
    /// @perl Image::ExifTool::InverseFileName
    pub fn inverse_file_name(&mut self, name: &PStr) -> PStr {
        name.clone() // TODO(port)
    }

    /// `LimitLongValues($str, $self)`: apply the `LimitLongValues` option.
    ///
    /// @perl Image::ExifTool::LimitLongValues
    pub fn limit_long_values(&mut self, val: &Sv) -> Sv {
        val.clone() // TODO(port)
    }

    /// `$self->ValidateImage($imagePt, $tag)`: the image, repaired if necessary, or
    /// `None` if it isn't valid.
    ///
    /// @perl Image::ExifTool::ValidateImage
    pub fn validate_image(&mut self, image: PStr, tag: &str) -> Option<PStr> {
        let _ = tag;
        Some(image) // TODO(port)
    }
}

crate::subs! { "Image::ExifTool" =>
    Process ProcessBinaryData = |et, dir, table| et.process_binary_data(dir, table);
    Val LimitLongValues = |et, a| et.limit_long_values(&a[0]);
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
