// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversion of values to the format in which they are stored, and languages.

use super::UND_LANG;
use crate::{rx, tables};
use crate::engine::{table, ExifTool};
use crate::engine::convert::{is_float, to_float};
use crate::engine::tag::TagRef;
use crate::formats::gps::to_degrees;
use crate::regex::split_words;
use crate::value::{num, LookUp, Str, Value};
use crate::warnings::warn;
use crate::write::values::{check_value, write_value};

// ---- coordinates ----------------------------------------------------------------------

/// Convert formatted GPS coordinates to numbers.
pub fn print_inv_gps_coordinates(val: &Str) -> Option<Str> {
    let v: Vec<Str> = rx!(r", *").split(val, 0);
    if v.len() == 2 || v.len() == 3 {
        let mut out = vec![to_degrees(&v[0], true, None).to_str(), to_degrees(&v[1], true, None).to_str()];
        if let Some(alt) = v.get(2) {
            let below = rx!(r"below"; "i").is_match(alt);
            // (without a number, the warning is the reason why the value isn't accepted)
            let alt = num::numify_warn(&to_float(&Value::Str(alt.clone())), "multiplication (*)");
            out.push(num::mul(&alt, &Value::Int(if below { -1 } else { 1 })).to_str());
        }
        return Some(out.join(&b' ').into());
    }
    // (already 2 floats, or in ISO6709 format?)
    (rx!(r"^([-+]?\d+(\.\d*)?)\s+([-+]?\d+(\.\d*)?)$").is_match(val) || is_iso6709(val)).then(|| val.clone())
}

/// Is this a string of coordinates in ISO6709 format?
fn is_iso6709(val: &Str) -> bool {
    rx!(r"^([-+]\d+(\.\d*)?){2,3}(CRS.*)?\/?$").is_match(val)
}

/// Convert GPS coordinates back to ISO6709 format.
pub fn conv_inv_iso6709(val: &Str) -> Option<Str> {
    let mut a: Vec<Value> = split_words(val).into_iter().map(Value::from).collect();
    if a.len() != 2 && a.len() != 3 {
        return is_iso6709(val).then(|| val.clone()); // already in ISO6709 format?
    }
    // latitude must have 2 digits before the decimal, and longitude 3,
    // and all values must start with a "+" or "-", and Google Photos
    // requires at least 3 digits after the decimal point
    // (and as of Apr 2021, Google Photos doesn't accept coordinats
    //  with more than 5 digits after the decimal place:
    //  https://exiftool.org/forum/index.php?topic=11055.msg67171#msg67171
    //  still a problem Apr 2024: https://exiftool.org/forum/index.php?msg=85761)
    let mut widths = [2, 3, 0].into_iter();
    let mut out = Vec::new();
    for (i, v) in a.iter_mut().enumerate() {
        if !is_float(v) {
            return None;
        }
        let size = v.to_num().abs();
        match i {
            0 if size > 90.0 => warn("Latitude out of range\n"),
            1 if size > 180.0 => warn("Longitude out of range\n"),
            _ => {}
        }
        let v = v.to_str();
        // (a number without integer part stays as it is, and the format is used for the next one)
        let Some(c) = rx!(r"^([-+]?)(\d+)\.?(\d*)").captures(&v) else {
            out.extend_from_slice(&v);
            continue;
        };
        let sign = if c[1].is_empty() { "+" } else { &c.str(1).to_text().into_owned() };
        let (int, frac) = (c.str(2), c.str(3));
        let width = widths.next().unwrap_or(0);
        out.extend_from_slice(format!("{sign}{:0width$}.{frac:0<3}", Value::from(int).to_int()).as_bytes());
        out.extend_from_slice(&v[c[0].len()..]);
    }
    out.push(b'/');
    Some(out.into())
}

// ---- languages ------------------------------------------------------------------------

/// Get the definition of a tag for a language ("fra-FR"). `None` if there is no language
/// code, or if the tag isn't writable.
pub fn get_lang_info(tag: &TagRef, lang: Option<&Str>) -> Option<TagRef> {
    let lang = lang.filter(|l| l.truthy())?;
    // only allow alternate language tags in lang-alt lists
    let writable = tag.writable().or_else(|| tag.table()?.writable());
    if !writable.is_some_and(|w| w.truthy()) {
        return None;
    }
    // RFC 3066 specifies '-' as a separator
    let lang: Vec<u8> = lang.iter().map(|&b| if b == b'_' { b'-' } else { b }).collect();
    table::get_lang_info(tag, &lang)
}

/// Pack the language and country codes of a tag: "fra-FR" becomes 0x1a41 and 0x4652. The
/// language is zero for the default one.
///
/// If the code isn't valid, there is a warning and `None` is returned.
pub fn pack_lang_code(et: &mut ExifTool, tag: &TagRef) -> Option<(i64, i64)> {
    let (mut lang, mut country) = (0, 0);
    if let Some(code) = tag.lang_code().filter(Str::truthy) {
        let Some(c) = rx!(r"^([A-Z]{3})?[-_]?([A-Z]{2})?$"; "i").captures(&code) else {
            et.warn(format!("Invalid language code for {}", tag.name()));
            return None;
        };
        // pack language and country codes
        if !c[1].is_empty() && c[1] != *b"und" {
            for b in c[1].to_ascii_lowercase() {
                lang = lang << 5 | i64::from(b - 0x60);
            }
        }
        if let [a, b] = c[2] {
            if c[2] != *b"ZZ" {
                country = i64::from(u16::from_be_bytes([a.to_ascii_uppercase(), b.to_ascii_uppercase()]));
            }
        }
    }
    if lang == 0 && et.options.quick_time_und_lang.truthy() {
        lang = UND_LANG;
    }
    Some((lang, country))
}

// ---- values ---------------------------------------------------------------------------

/// QuickTime data type for a format of ExifTool. (This is zero for binary data.)
pub fn data_type(format: &Str) -> Option<i64> {
    tables::quicktime::QT_FORMAT.look_up(format).filter(|&t| t != 0)
}

/// Validate raw values for writing.
pub fn check_qt_value(tag: &TagRef, val: &mut Value) -> Option<Str> {
    let format = [tag.format(), tag.writable(), tag.table().and_then(|t| t.format())];
    let format = format.into_iter().flatten().find(Str::truthy)?;
    check_value(val, &format.to_text(), tag.count())
}

/// Format a QuickTime value for writing. Returns the data (`None` if there was an error), and
/// its type.
pub fn format_qt_value(et: &mut ExifTool, val: &Value, tag: &TagRef, format: Option<&Str>) -> (Option<Str>, i64) {
    let format = format.cloned().or_else(|| tag.format()).filter(Str::truthy);
    let writable = tag.writable().filter(Str::truthy);
    let is_number = |f: &Str| *f != "string";
    let (data, kind);
    if let Some(f) = format.as_ref().map_or(writable.as_ref(), Some).filter(|f| is_number(f)) {
        data = write_value(val, &f.to_text(), tag.count());
        kind = writable.as_ref().and_then(data_type).or_else(|| data_type(format.as_ref()?)).unwrap_or(0);
    } else {
        let text = val.data();
        (data, kind) = if text.starts_with(b"\xff\xd8\xff") {
            (Some(text), 0x0d) // JPG
        } else if rx!(r"^(\x89P|\x8aM|\x8bJ)NG\r\n\x1a\n").is_match(&text) {
            (Some(text), 0x0e) // PNG
        } else if rx!(r"^BM.{15}\0"; "s").is_match(&text) {
            (Some(text), 0x1b) // BMP
        } else {
            (Some(et.encode(&text, "UTF8", None)), 0x01) // UTF8
        };
    }
    if data.is_none() {
        et.warn(format!("Error converting value for {}", tag.name()));
    }
    (data, kind)
}

/// Data of a variable-length integer with 0, 4 or 8 bytes.
pub fn set_var_int(val: i64, size: i64) -> Vec<u8> {
    match size {
        4 => (val as u32).to_be_bytes().to_vec(),
        8 => val.to_be_bytes().to_vec(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::table;
    use crate::warnings::collect_warnings;

    #[test]
    fn coordinates_in_iso6709_format() {
        let conv = |s: &str| conv_inv_iso6709(&s.into()).map(|v| v.to_text().into_owned());
        let iso = |s: &str| conv(s).unwrap_or_default();
        assert_eq!(iso("48.8577 2.295 35"), "+48.8577+002.295+35.000/");
        assert_eq!(iso("-1.5 -0.25"), "-01.500-000.250/");
        assert_eq!(iso("12.123456 123.4 -5.5"), "+12.123456+123.400-5.500/");
        assert_eq!(iso("+48.8577+002.295+35/"), "+48.8577+002.295+35/");
        assert_eq!(iso("+27.5916+086.5640CRSWGS_84/"), "+27.5916+086.5640CRSWGS_84/");
        assert_eq!(iso("1. 2."), "+01.000+002.000/");
        assert_eq!(iso("1e1 2"), "+01.000e1+002.000/");
        // (the format for the latitude is used for the next number)
        assert_eq!(iso(".5 1.5 2.5"), ".5+01.500+002.500/");
        for bad in ["abc", "1 abc", "1 2 3 4"] {
            assert_eq!(conv(bad), None);
        }
        let (value, warnings) = collect_warnings(|| iso("91 200"));
        assert_eq!(value, "+91.000+200.000/");
        assert_eq!(warnings, ["Latitude out of range\n", "Longitude out of range\n"]);
    }

    #[test]
    fn coordinates_from_text() {
        let conv = |s: &str| print_inv_gps_coordinates(&s.into()).map(|v| v.to_text().into_owned());
        let numbers = |s: &str| conv(s).unwrap_or_default();
        let place = "48 deg 51' 27.72\" N, 2 deg 17' 42.00\" E, 35 m Above Sea Level";
        assert_eq!(numbers(place), "48.8577 2.295 35");
        assert_eq!(numbers("1 deg 30' 0.00\" S, 0 deg 15' 0.00\" W"), "-1.5 -0.25");
        assert_eq!(numbers("1.5, 2.5, 10 m below"), "1.5 2.5 -10");
        assert_eq!(numbers("-1.5 +2"), "-1.5 +2");
        assert_eq!(numbers("+48.8577+002.295+35/"), "+48.8577+002.295+35/");
        for bad in ["abc", "1, 2, 3, 4", "1.5 2.5 3"] {
            assert_eq!(conv(bad), None);
        }
    }

    #[test]
    fn values_for_data_atoms() {
        let mut et = ExifTool::new();
        let mut format = |tag: &str, val: &str, format: Option<&str>| {
            let tag = table("QuickTime::ItemList").info(tag).unwrap();
            let (data, kind) = format_qt_value(&mut et, &val.into(), &tag, format.map(Str::from).as_ref());
            (data.map(|d| d.to_vec()), kind)
        };
        // the format of the value is the one that exists already, but not the type
        assert_eq!(format("tmpo", "120", None), (Some(b"\0\x78".to_vec()), 0x15));
        assert_eq!(format("tmpo", "120", Some("int8u")), (Some(b"\x78".to_vec()), 0x15));
        assert_eq!(format("tmpo", "", None), (None, 0x15));
        assert_eq!(format("covr", "\u{e9}", None), (Some("\u{e9}".into()), 0x01));
        assert_eq!(format("covr", "BM0123456789ABCDE\0", None).1, 0x1b);
        let jpg = table("QuickTime::ItemList").info("covr").unwrap();
        assert_eq!(format_qt_value(&mut et, &Str::from(&b"\xff\xd8\xff\xe0"[..]).into(), &jpg, None).1, 0x0d);
        assert_eq!(set_var_int(1, 4), b"\0\0\0\x01");
        assert_eq!(set_var_int(0x1234_5678, 8), b"\0\0\0\0\x12\x34\x56\x78");
        assert_eq!(set_var_int(5, 0), b"");
    }

    #[test]
    fn language_of_a_tag() {
        let mut et = ExifTool::new();
        let title = table("QuickTime::ItemList").info(&b"\xa9nam"[..]).unwrap();
        let mut pack = |lang: &str| pack_lang_code(&mut et, &get_lang_info(&title, Some(&lang.into())).unwrap());
        assert_eq!(pack("fra"), Some((0x1a41, 0)));
        assert_eq!(pack("fra-FR"), Some((0x1a41, 0x4652)));
        assert_eq!(pack("fra_fr"), Some((0x1a41, 0x4652)));
        assert_eq!(pack("und-US"), Some((0, 0x5553)));
        assert_eq!(pack("eng-ZZ"), Some((0x15c7, 0)));
        assert_eq!(pack("en"), Some((0, 0x454e)));
        assert_eq!(pack("en-Latn"), None);
        assert_eq!(pack_lang_code(&mut et, &title), Some((0, 0)));
        et.options.quick_time_und_lang = 1.into();
        assert_eq!(pack_lang_code(&mut et, &title), Some((UND_LANG, 0)));
        assert!(get_lang_info(&title, None).is_none());
    }
}
