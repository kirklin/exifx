// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `GPS.pm`: conversions of coordinates and times.

use super::exif::{arg, number};
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{num, sprintf, PStr, Sv};
use crate::{psprintf, rx};

/// `ConvertTimeStamp($val)`: "HH:MM:SS.ss" from three numbers.
///
/// @perl Image::ExifTool::GPS::ConvertTimeStamp
pub fn convert_time_stamp(val: &Sv) -> PStr {
    let parts = split_words(&val.to_pstr());
    let part = |i: usize, op: &str| parts.get(i).map_or(0.0, |v| number(&v.into(), op));
    let hours = part(0, "multiplication (*)");
    let mut left = (hours * 60.0 + part(1, "addition (+)")) * 60.0 + part(2, "addition (+)");
    let mut h = (left / 3600.0).trunc();
    left -= h * 3600.0;
    let mut m = (left / 60.0).trunc();
    left -= m * 60.0;
    let mut s = psprintf!("%012.9f", left);
    if number(&Sv::from(&s), "numeric ge (>=)") >= 60.0 {
        s = "00".into();
        m += 1.0;
        if m >= 60.0 {
            m -= 60.0;
            h += 1.0;
        }
    } else if let Some(t) = rx!(r"\.?0+$").replace(&s, |_| PStr::EMPTY) {
        s = t; // trim trailing zeros + decimal
    }
    psprintf!("%.2d:%.2d:%s", h, m, s)
}

/// `PrintTimeStamp($val)`: time rounded to the nearest microsecond.
///
/// @perl Image::ExifTool::GPS::PrintTimeStamp
pub fn print_time_stamp(val: &PStr) -> PStr {
    let Some(c) = rx!(r":(\d{2}\.\d+)$").captures(val) else { return val.clone() };
    let s = (Sv::from(c.pstr(1)).to_num() * 1_000_000.0 + 0.5).trunc() / 1_000_000.0;
    let zero: &[u8] = if s < 10.0 { b"0" } else { b"" };
    [c.before(), c.after(), b":", zero, &Sv::from(s).to_pstr()].concat().into()
}

/// How [`to_dms`] formats coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DmsFormat {
    /// Degrees, minutes and seconds as plain numbers.
    Plain,
    /// The format of the `CoordFormat` option.
    CoordFormat,
    /// The format of XMP: "DEG,MIN.MMMMMMMM".
    Xmp,
    /// Like `Plain`, with a sign.
    Signed,
}

impl DmsFormat {
    /// From the `$doPrintConv` argument.
    fn from_sv(v: &Sv) -> DmsFormat {
        match &v.to_pstr()[..] {
            b"" | b"0" => DmsFormat::Plain,
            b"1" => DmsFormat::CoordFormat,
            b"3" => DmsFormat::Signed,
            _ => DmsFormat::Xmp,
        }
    }
}

/// `ToDMS($self, $val, $doPrintConv, $ref)`: coordinate in degrees, minutes and seconds.
/// With `reference` ("N" or "E"), the sign of the value is replaced by a letter for the
/// direction. Returns undef for an empty value, unless `CoordFormat` is used.
///
/// @perl Image::ExifTool::GPS::ToDMS
pub fn to_dms(et: &ExifTool, val: &Sv, format: DmsFormat, reference: Option<&str>) -> Sv {
    if val.to_pstr().is_empty() {
        // avoid hiding existing tag when extracting, and avoid writing empty value
        return if format == DmsFormat::CoordFormat { val.clone() } else { Sv::Undef };
    }
    // (the first operation gives a warning if this isn't a number)
    let op = if reference.is_some() || format == DmsFormat::Signed { "numeric lt (<)" } else { "abs" };
    let negative = number(val, op) < 0.0;
    let val = match reference {
        None => num::abs(val),
        Some(_) if negative => num::neg(val),
        Some(_) => val.clone(),
    };
    // the letter for the direction, and the sign for formats that show it
    let mut dir = String::new();
    let mut signs = None;
    if let Some(r) = reference {
        let letter = match r {
            "N" if negative => "S",
            "E" if negative => "W",
            r => r,
        };
        dir = if format == DmsFormat::Xmp { letter.into() } else { format!(" {letter}") };
        signs = Some(if negative { ("-", "-") } else { ("+", "") });
    }
    let fmt = match format {
        DmsFormat::CoordFormat => Some(coord_format(et, &dir, signs)),
        DmsFormat::Xmp => Some(format!("%d,%.8f{dir}").into()), // use XMP format with 8 decimal minutes
        // (the sign isn't used together with a direction)
        DmsFormat::Signed if reference.is_some() => Some(format!("%d,%.8f{dir}").into()),
        _ => None,
    };
    let specs = fmt.as_ref().map(format_specifiers);
    let coords = split_degrees(&val, !negative, specs.as_deref());
    let Some(fmt) = fmt else {
        let coords: Vec<PStr> = coords
            .iter()
            .map(|c| if negative && reference.is_none() && format == DmsFormat::Signed {
                num::mul(c, &Sv::Int(-1)).to_pstr()
            } else {
                c.to_pstr()
            })
            .collect();
        return [&coords.join(&b' ')[..], dir.as_bytes()].concat().into();
    };
    let text = sprintf(&fmt, &coords);
    if format == DmsFormat::Xmp {
        return trim_zeros(&text, dir.as_bytes()).into();
    }
    text.into()
}

/// The `CoordFormat` option with the direction or sign.
fn coord_format(et: &ExifTool, dir: &str, signs: Option<(&str, &str)>) -> PStr {
    let fmt = &et.options.coord_format;
    if !fmt.truthy() {
        return format!("%d deg %d' %.2f\"{dir}").into();
    }
    let fmt = fmt.to_pstr();
    let plus = |s: &str| rx!(r"%\+").replace_all(&fmt, |_| [s.as_bytes(), b"%"].concat().into());
    match signs {
        // use signed value instead of reference direction if specified
        Some((sign, minus)) => plus(sign)
            .or_else(|| rx!(r"%-").replace_all(&fmt, |_| [minus.as_bytes(), b"%"].concat().into()))
            .unwrap_or_else(|| [&fmt[..], dir.as_bytes()].concat().into()),
        None => plus("").unwrap_or(fmt.clone()), // don't know sign, so don't print it
    }
}

/// The first three conversions in a format string for `sprintf`.
fn format_specifiers(fmt: &PStr) -> Vec<PStr> {
    rx!(r"(%(%|[^%]*?[diouxXDOUeEfFgGcs]))")
        .captures_iter(fmt)
        .map(|c| c.pstr(1))
        .filter(|s| *s != "%%")
        .take(3)
        .collect()
}

/// Split an angle into degrees, minutes and seconds, depending on the number of formats. All
/// three are returned if there is no format. `checked` if there was a warning already in case
/// the value isn't a number.
fn split_degrees(val: &Sv, checked: bool, formats: Option<&[PStr]>) -> Vec<Sv> {
    let count = formats.map_or(3, <[PStr]>::len);
    if count <= 1 {
        let as_text = formats.and_then(|f| f.first()).is_some_and(|f| f.ends_with(b"s"));
        return vec![if checked && !as_text { val.numify() } else { val.clone() }];
    }
    let val = if checked { val.numify() } else { num::numify_warn(val, "subtraction (-)") };
    let mut c = vec![num::int(&val)];
    // (a product of integers is never a negative zero in Perl)
    let rest = num::sub(&val, &c[0]);
    let minutes = num::mul(&rest, &Sv::Int(60));
    if count > 2 {
        let minutes = num::int(&minutes);
        let part = Sv::Num(minutes.to_num() / 60.0);
        c.push(minutes);
        c.push(num::mul(&num::sub(&rest, &part), &Sv::Int(3600)));
    } else {
        c.push(minutes);
    }
    // handle round-off errors to ensure minutes and seconds are
    // less than 60 (eg. convert "72 59 60.00" to "73 0 0.00")
    let last = c.len() - 1;
    c[last] = match formats.and_then(|f| f.last()) {
        Some(f) => sprintf(f, &c[last..]).into(),
        None => c[last].to_pstr().into(),
    };
    if c[last].to_num() >= 60.0 {
        c[last] = num::sub(&c[last], &Sv::Int(60));
        c[last - 1] = num::add(&c[last - 1], &Sv::Int(1));
        if count > 2 && c[last - 1].to_num() >= 60.0 {
            c[1] = num::sub(&c[1], &Sv::Int(60));
            c[0] = num::add(&c[0], &Sv::Int(1));
        }
    }
    c
}

/// Remove trailing zeros of the number before the direction. One digit is kept.
fn trim_zeros(text: &PStr, dir: &[u8]) -> PStr {
    let Some(number) = text.strip_suffix(dir) else { return text.clone() };
    let zeros = number.iter().rev().take_while(|b| **b == b'0').count();
    let mut end = number.len() - zeros;
    if !number[..end].last().is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    if zeros == 0 || end >= number.len() {
        return text.clone();
    }
    [&number[..end], dir].concat().into()
}

/// Part of a value with both coordinates for [`to_degrees`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Coord {
    Lat,
    Lon,
}

/// `ToDegrees($val, $doSign, $coord)`: decimal degrees from a string with up to three
/// numbers and any other text. With `signed`, the result is negative if the coordinate ends
/// in "S" or "W"; without it, the sign is removed. `coord` tells which part of a string with
/// two coordinates to use. Returns an empty string if there is no number.
///
/// @perl Image::ExifTool::GPS::ToDegrees
pub fn to_degrees(val: &PStr, signed: bool, coord: Option<Coord>) -> Sv {
    // ignore invalid values
    if rx!(r"\b(inf|undef)\b").is_match(val) {
        return "".into();
    }
    let mut val = val.clone();
    // use only lat or lon part of combined GPSCoordinates inputs
    if let Some(coord) = coord {
        // (two formatted coordinate values with cardinal directions, separated by a comma)
        let both = rx!(r"^(.*(?:N(?:orth)?|S(?:outh)?)),\s*(.*(?:E(?:ast)?|W(?:est)?))$"; "i").captures(&val);
        if let Some(c) = both {
            val = c.pstr(if coord == Coord::Lat { 1 } else { 2 });
        }
    }
    // extract decimal or floating point values out of any other garbage
    let numbers: Vec<Sv> = rx!(r"((?:[+-]?)(?=\d|\.\d)\d*(?:\.\d*)?(?:[Ee][+-]\d+)?)")
        .captures_iter(&val)
        .map(|c| c.pstr(1).into())
        .collect();
    let Some(d) = numbers.first() else { return "".into() };
    let sixty = Sv::Int(60);
    let part = |i: usize| numbers.get(i).filter(|v| v.truthy()).cloned().unwrap_or(Sv::Int(0));
    let by_60 = |v: &Sv| num::div(v, &sixty).unwrap_or_default();
    let deg = num::add(d, &by_60(&num::add(&part(1), &by_60(&part(2)))));
    // make negative if S or W coordinate
    let negate = if signed {
        rx!(r"[^A-Z](S(outh)?|W(est)?)\s*$"; "i").is_match(&val)
    } else {
        deg.to_num() < 0.0
    };
    if negate { num::neg(&deg) } else { deg }
}

crate::subs! { "Image::ExifTool::GPS" =>
    Val ConvertTimeStamp = |_, a| convert_time_stamp(arg(a, 0)).into();
    Val PrintTimeStamp = |_, a| print_time_stamp(&arg(a, 0).to_pstr()).into();
    Val ToDMS = |et, a| {
        let reference = arg(a, 3);
        let reference = reference.truthy().then(|| reference.to_text());
        to_dms(et, arg(a, 1), DmsFormat::from_sv(arg(a, 2)), reference.as_deref())
    };
    Val ToDegrees = |_, a| {
        let coord = match &arg(a, 2).to_pstr()[..] {
            b"lat" => Some(Coord::Lat),
            b"lon" => Some(Coord::Lon),
            _ => None,
        };
        to_degrees(&arg(a, 0).to_pstr(), arg(a, 1).truthy(), coord)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::collect_warnings;

    // (the expected values are from ExifTool)

    #[test]
    fn time_stamps() {
        for (val, expected) in [
            ("14 27 7.24", "14:27:07.24"),
            ("12 0 0", "12:00:00"),
            ("23 59 59.9999999999", "24:00:00"),
            ("1.5 0 0", "01:30:00"),
            ("5 61 0", "06:01:00"),
            ("0 0 3600", "01:00:00"),
            ("10", "10:00:00"),
            ("", "00:00:00"),
            ("-1 2 3", "00:-57:-57"),
        ] {
            assert_eq!(convert_time_stamp(&val.into()), expected, "{val}");
        }
        let (time, warnings) = crate::perl::collect_warnings(|| convert_time_stamp(&"1 x y".into()));
        assert_eq!(time, "01:00:00");
        assert_eq!(warnings.len(), 2);
        assert_eq!(warnings[1], "Argument \"y\" isn't numeric in addition (+)\n");
        for (val, expected) in [
            ("14:27:07.24", "14:27:07.24"),
            ("14:27:07.123456789", "14:27:07.123457"),
            ("14:27:09.99999999", "14:27:10"),
            ("14:27:07", "14:27:07"),
            ("abc", "abc"),
        ] {
            assert_eq!(print_time_stamp(&val.into()), expected, "{val}");
        }
    }

    fn dms(format: Option<&str>, val: &str, kind: DmsFormat, reference: Option<&str>) -> String {
        let mut et = ExifTool::new();
        et.options.coord_format = format.map(str::to_string).into();
        let v = to_dms(&et, &val.into(), kind, reference);
        if v.is_undef() { "undef".into() } else { v.to_text() }
    }

    #[test]
    fn degrees_minutes_seconds() {
        use DmsFormat::*;
        for (val, kind, reference, expected) in [
            ("40.446", CoordFormat, Some("N"), "40 deg 26' 45.60\" N"),
            ("-40.446", CoordFormat, Some("N"), "40 deg 26' 45.60\" S"),
            ("-79.98", CoordFormat, Some("E"), "79 deg 58' 48.00\" W"),
            ("-40.446", CoordFormat, None, "40 deg 26' 45.60\""),
            ("72.99999999", CoordFormat, Some("N"), "73 deg 0' 0.00\" N"), // (not 60")
            ("40.446", Plain, None, "40 26 45.5999999999926"),
            ("0", Plain, Some("N"), "0 0 0 N"),
            ("0.5", Plain, None, "0 30 0"),
            ("-40.446", Signed, None, "-40 -26 -45.5999999999926"),
            ("40.446", Xmp, Some("N"), "40,26.76N"),
            ("-79.5", Xmp, Some("E"), "79,30.0W"),
            ("12", Xmp, Some("N"), "12,0.0N"),
            ("59.99999999999", Xmp, Some("N"), "60,0.0N"),
            ("", CoordFormat, Some("N"), ""),
            ("", Xmp, Some("N"), "undef"),
        ] {
            assert_eq!(dms(None, val, kind, reference), expected, "{val} {kind:?} {reference:?}");
        }
    }

    #[test]
    fn degrees_of_other_values() {
        use DmsFormat::*;
        let less = "numeric lt (<)";
        for (format, val, kind, reference, expected, op) in [
            (None, "5.5x", CoordFormat, Some("N"), "5 deg 30' 0.00\" N", less),
            (Some("%.4f"), "5.5x", CoordFormat, Some("N"), "5.5000 N", less),
            (Some("%s"), "5.5x", CoordFormat, Some("E"), "5.5x E", less),
            (Some("%d %.3f"), "5.5x", CoordFormat, Some("E"), "5 30.000 E", less),
            (None, "5.5x", Plain, None, "5 30 0", "abs"),
            (None, "5.5x", Xmp, Some("E"), "5,30.0E", less),
            (None, "5.5x", Signed, None, "5 30 0", less),
            (None, "abc", CoordFormat, None, "0 deg 0' 0.00\"", "abs"),
            (None, "-abc", CoordFormat, Some("N"), "0 deg 0' 0.00\" N", less),
            (None, "inf", CoordFormat, Some("N"), "Inf deg NaN' NaN\" N", ""),
            (None, "-inf", Xmp, Some("E"), "Inf,NaNW", ""),
            (None, "-inf", Signed, None, "-Inf NaN NaN", ""),
            (None, "nan", Plain, None, "NaN NaN NaN", ""),
            (Some("%s"), "nan", CoordFormat, Some("E"), "nan E", ""),
            (Some("%s"), "1e2", CoordFormat, Some("E"), "1e2 E", ""),
            (None, "1e2", Plain, None, "100 0 0", ""),
            (Some("%s"), "-0", CoordFormat, Some("E"), "-0 E", ""),
        ] {
            let (result, warnings) = collect_warnings(|| dms(format, val, kind, reference));
            let warning = (!op.is_empty()).then(|| format!("Argument \"{val}\" isn't numeric in {op}"));
            let warnings: Vec<String> = warnings.iter().map(|w| w.to_string().trim_end().into()).collect();
            assert_eq!((&result[..], warnings), (expected, Vec::from_iter(warning)), "{val} {kind:?} {format:?}");
        }
    }

    #[test]
    fn coordinate_formats() {
        for (format, north, south, unsigned) in [
            ("%.6f", "40.446000 N", "40.446000 S", "40.446000"),
            ("%+.6f", "+40.446000", "-40.446000", "40.446000"),
            ("%-.6f", "40.446000", "-40.446000", "40.446000"),
            ("%d %d %.4f", "40 26 45.6000 N", "40 26 45.6000 S", "40 26 45.6000"),
            ("%d deg %.4f min", "40 deg 26.7600 min N", "40 deg 26.7600 min S", "40 deg 26.7600 min"),
            ("%.6f%%", "40.446000% N", "40.446000% S", "40.446000%"),
            ("%+d %.3f", "+40 26.760", "-40 26.760", "40 26.760"),
            ("none", "none N", "none S", "none"),
        ] {
            let text = |val: &str, reference| dms(Some(format), val, DmsFormat::CoordFormat, reference);
            assert_eq!(text("40.446", Some("N")), north);
            assert_eq!(text("-40.446", Some("N")), south);
            assert_eq!(text("-40.446", None), unsigned);
        }
    }

    #[test]
    fn decimal_degrees() {
        let both = "40 deg 26' 46.30\" N, 79 deg 58' 56\" W";
        for (val, signed, coord, expected) in [
            ("40 26 46.3 N", true, None, "40.4461944444444"),
            ("40 26 46.3 S", true, None, "-40.4461944444444"),
            ("40.446S", true, None, "-40.446"),
            ("-40.446", true, None, "-40.446"),
            ("-40.446", false, None, "40.446"),
            (both, true, Some(Coord::Lat), "40.4461944444444"),
            (both, true, Some(Coord::Lon), "-79.9822222222222"),
            ("40,26.7717N", true, None, "40.446195"),
            ("12 South", true, None, "-12"),
            ("5 US", true, None, "5"),
            ("0 S", true, None, "0"),
            ("40 30", false, None, "40.5"),
            ("1e2", false, None, "1.03333333333333"),
            ("undef undef undef", false, None, ""),
            ("abc", true, None, ""),
        ] {
            assert_eq!(to_degrees(&val.into(), signed, coord).to_text(), expected, "{val}");
        }
    }
}
