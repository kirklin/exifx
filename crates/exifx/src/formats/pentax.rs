// SPDX-License-Identifier: GPL-3.0-or-later
//! Pentax and Asahi maker notes.

use crate::{rx, strcat, tables};
use crate::engine::ExifTool;
use crate::engine::binary::be32;
use crate::engine::convert::is_int;
use crate::regex::split_words;
use crate::tables::def::{Lookup, Names};
use crate::value::{sprintf, LookUp, Str, Value};
use crate::value::num::{self, numify_named, numify_warn, warn_undef, warn_undef_var};
use crate::write::values::find_key;
use std::cell::RefCell;
use std::collections::BTreeSet;

/// How the value of a filter setting is shown.
#[derive(Clone, Copy)]
enum Setting {
    /// With a format for `sprintf`.
    Number(&'static str),
    Name(Names),
}

/// Settings of digital filters by their ID.
static FILTER_SETTINGS: [(i64, (&str, Setting)); 48] = [
    (1, ("Brightness", Setting::Number("%+d"))),
    (2, ("Saturation", Setting::Number("%+d"))),
    (3, ("Hue", Setting::Number("%+d"))),
    (4, ("Contrast", Setting::Number("%+d"))),
    (5, ("Sharpness", Setting::Number("%+d"))),
    (6, ("SoftFocus", Setting::Number("%d"))),
    (7, ("ShadowBlur", Setting::Name(&[(0, "Off"), (1, "On")]))),
    (8, ("HighContrast", Setting::Number("%d"))),
    (9, ("Color", Setting::Name(&[(1, "Red"), (2, "Magenta"), (3, "Blue"), (4, "Cyan"), (5, "Green"), (6, "Yellow")]))),
    (10, ("Density", Setting::Name(&[(1, "Light"), (2, "Standard"), (3, "Dark")]))),
    (11, ("ExtractedColor", Setting::Name(&[
        (0, "Off"), (1, "Red"), (2, "Magenta"), (3, "Blue"), (4, "Cyan"), (5, "Green"), (6, "Yellow")
    ]))),
    (12, ("ColorRange", Setting::Number("%+d"))),
    (13, ("FilterEffect", Setting::Name(&[(0, "Off"), (1, "Red"), (2, "Green"), (3, "Blue"), (4, "Infrared")]))),
    (14, ("ToningBA", Setting::Number("%+d"))),
    (15, ("InvertColor", Setting::Name(&[(0, "Off"), (1, "On")]))),
    (16, ("Slim", Setting::Number("%+d"))),
    (17, ("EffectDensity", Setting::Name(&[(1, "Sparse"), (2, "Normal"), (3, "Dense")]))),
    (18, ("Size", Setting::Name(&[(1, "Small"), (2, "Medium"), (3, "Large")]))),
    (19, ("Angle", Setting::Name(&[(0, "0deg"), (2, "30deg"), (3, "45deg"), (4, "60deg")]))),
    (20, ("Fisheye", Setting::Name(&[(1, "Weak"), (2, "Medium"), (3, "Strong")]))),
    (21, ("DistortionType", Setting::Number("%d"))),
    (22, ("DistortionLevel", Setting::Name(&[(0, "Off"), (1, "Weak"), (2, "Medium"), (3, "Strong")]))),
    (23, ("ShadingType", Setting::Number("%d"))),
    (24, ("ShadingLevel", Setting::Number("%+d"))),
    (25, ("Shading", Setting::Number("%d"))),
    (26, ("Blur", Setting::Number("%d"))),
    (27, ("ToneBreak", Setting::Name(&[(0, "Off"), (1, "Red"), (2, "Green"), (3, "Blue"), (4, "Yellow")]))),
    (28, ("Toning", Setting::Number("%+d"))),
    (29, ("FrameComposite", Setting::Name(&[(0, "None"), (1, "Thin"), (2, "Medium"), (3, "Thick")]))),
    (30, ("PastelStrength", Setting::Name(&[(1, "Weak"), (2, "Medium"), (3, "Strong")]))),
    (31, ("Intensity", Setting::Number("%d"))),
    (32, ("Saturation2", Setting::Name(&[(0, "Off"), (1, "Low"), (2, "Medium"), (3, "High")]))),
    (33, ("HDR", Setting::Name(&[(1, "Weak"), (2, "Medium"), (3, "Strong")]))),
    (35, ("FocusPlane", Setting::Number("%+d"))),
    (36, ("FocusWidth", Setting::Name(&[(1, "Narrow"), (2, "Middle"), (3, "Wide")]))),
    (37, ("PlaneAngle", Setting::Name(&[
        (0, "Horizontal"), (1, "Vertical"), (2, "Positive slope"), (3, "Negative slope")
    ]))),
    (38, ("Blur2", Setting::Number("%d"))),
    (39, ("Shape", Setting::Name(&[(1, "Cross"), (2, "Star"), (3, "Snowflake"), (4, "Heart"), (5, "Note")]))),
    (40, ("Posterization", Setting::Number("%d"))),
    (41, ("Contrast2", Setting::Name(&[(1, "Low"), (2, "Medium"), (3, "High")]))),
    (42, ("ScratchEffect", Setting::Name(&[(0, "Off"), (1, "On")]))),
    (45, ("ToneExpansion", Setting::Name(&[(1, "Low"), (2, "Medium"), (3, "High")]))),
    (47, ("UnicolorBold", Setting::Name(&[
        (1, "Red"), (2, "Magenta"), (3, "Blue"), (4, "Cyan"), (5, "Green"), (6, "Yellow")
    ]))),
    (48, ("BoldMonochrome", Setting::Number("%d"))),
    (49, ("OriginalColor", Setting::Name(&[
        (1, "Red"), (2, "Magenta"), (3, "Blue"), (4, "Cyan"), (5, "Green"), (6, "Yellow")
    ]))),
    (50, ("NewColor", Setting::Name(&[
        (1, "Red"), (2, "Magenta"), (3, "Blue"), (4, "Cyan"), (5, "Green"), (6, "Yellow")
    ]))),
    (51, ("ColorScale", Setting::Number("%d"))),
    (52, ("Toning2", Setting::Number("%+d"))),
];

thread_local! {
    /// IDs of settings that ExifTool doesn't know. Because of a mistake, it adds them to its
    /// table when they are written, without a name and format.
    static UNNAMED: RefCell<BTreeSet<Str>> = const { RefCell::new(BTreeSet::new()) };
}

/// Is a number in a string anything but zero?
fn is_set(s: &Str) -> bool {
    !s.is_empty() && *s != "0"
}

/// Name of a digital filter and its settings (ref PH, K-5).
pub fn print_filter(val: &Value, filters: &Lookup) -> Value {
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let vals = split_words(&val.to_str());
    if vals.is_empty() {
        warn_undef_var("$t", "hash element");
        warn_undef_var("$t", "concatenation (.) or string");
    }
    let id = vals.first().cloned().unwrap_or_default();
    let mut out = vec![filters.look_up(&id).unwrap_or_else(|| strcat!["Unknown (", id, ")"].into())];
    for pair in vals.get(1..).unwrap_or_default().chunks(2) {
        let [id, val] = pair else { break };
        if !is_set(id) {
            continue;
        }
        let Some((name, setting)) = FILTER_SETTINGS.look_up(id) else {
            out.push(if !UNNAMED.with_borrow(|ids| ids.contains(id)) {
                strcat!["Unknown(", id, ")=", val].into()
            } else if is_set(val) {
                warn_undef_var("$c1", "sprintf");
                warn_undef("concatenation (.) or string");
                "=".into()
            } else {
                warn_undef("concatenation (.) or string");
                strcat!["=", val].into()
            });
            continue;
        };
        let val = match setting {
            Setting::Name(names) => names.look_up(val).map_or_else(|| strcat!["Unknown(", val, ")"], Str::from),
            Setting::Number(format) if is_set(val) => sprintf(format.as_bytes(), &[val.into()]),
            Setting::Number(_) => val.clone(),
        };
        out.push(strcat![name, "=", val].into());
    }
    Value::list(out)
}

/// Inverse of [`print_filter`]: numbers of the filter and its settings. Returns undef if something isn't recognized.
pub fn parse_filter(val: &Value, filters: &'static Lookup) -> Value {
    parse_settings(val, filters).into()
}

fn parse_settings(val: &Value, filters: &'static Lookup) -> Option<Str> {
    const COUNT: usize = 17;
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let vals = rx!(r",\s*").split(&val.to_str(), 0);
    // convert filter name
    let id = |name: Str, names| Some(find_key(&name.into(), names).0.defined()?.to_str());
    let names = |names: Names| names.iter().map(|(id, name)| (id.to_string().into(), Some((*name).into())));
    let mut out = vec![id(vals.first().cloned()?, names(filters.numbers).collect())?];
    // convert filter settings
    for v in vals.iter().skip(1) {
        let m = rx!("^(.*)=(.*)$").captures(v)?;
        // look up settings name
        let mut settings: Vec<_> =
            FILTER_SETTINGS.iter().map(|(id, (name, _))| (id.to_string().into(), Some((*name).into()))).collect();
        UNNAMED.with_borrow(|ids| settings.extend(ids.iter().map(|id| (id.clone(), None))));
        let setting = id(m.str(1), settings)?;
        let val = match FILTER_SETTINGS.look_up(&setting) {
            // look up settings value
            Some((_, Setting::Name(values))) => id(m.str(2), names(values).collect())?,
            Some(_) => Some(m.str(2)).filter(|v| is_int(v))?,
            None => {
                UNNAMED.with_borrow_mut(|ids| ids.insert(setting.clone()));
                Some(m.str(2)).filter(|v| is_int(v))?
            }
        };
        out.extend([setting, val]);
    }
    out.resize(out.len().max(COUNT), "0".into()); // pad with zeros if necessary
    Some(out.join(&b' ').into())
}

/// `DecodeAFPoints`: list of AF points in a bit mask, which
/// is given as a list of bytes (ref 29). `bits` is the number of bits per AF point; without
/// `value`, any bit may be set.
pub fn decode_af_points(val: &Value, num: &Value, bits: i64, mask: i64, value: i64) -> Value {
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let mut points = Vec::new();
    let mut point = 1; // (starts at AF point number 1)
    let mut bytes = split_words(&val.to_str()).into_iter().map(Value::from).map(|word| {
        numify_warn(&word, "right bitshift (>>)");
        (num::to_uv(&word), num::to_uv_again(&word))
    });
    let Some((mut byte, mut again)) = bytes.next() else { return "(none)".into() };
    let mut shift = 8 - bits;
    loop {
        let field = byte.checked_shr(shift as u32).unwrap_or(0) as i64 & mask;
        if if value != 0 { field == value } else { field != 0 } {
            points.push(point.to_string());
        }
        byte = again;
        point += 1;
        // (an undefined number causes a warning each time, and text only the first time)
        if num.is_undef() || point == 2 {
            numify_named(num, "$num", "numeric gt (>)");
        }
        if num::cmp(&point.into(), num).is_some_and(|o| o.is_gt()) {
            break;
        }
        shift -= bits;
        if shift < 0 {
            let Some(next) = bytes.next() else { break };
            (byte, again) = next;
            shift += 8;
        }
    }
    points.join(",").into()
}

/// Name of an AF point of the K-3III.
fn k3iii_point(i: usize) -> Option<&'static str> {
    tables::pentax::K3III_AF.get(i).copied()
}

/// Sort strings and join them with commas.
fn sorted(mut names: Vec<Vec<u8>>) -> Value {
    if names.is_empty() {
        return "(none)".into();
    }
    names.sort();
    names.join(&b',').into()
}

/// `AFPointNamesK3III`: names of the AF points that have a value, or a
/// certain value (ref PH).
pub fn af_point_names_k3iii(val: &Value, value: i64) -> Value {
    if val.is_undef() {
        warn_undef_var("$_[0]", "split");
    }
    let vals = split_words(&val.to_str());
    let points = vals.iter().enumerate().filter(|(_, v)| match value {
        0 => is_set(v),
        _ => Value::from(*v).to_int() == value,
    });
    sorted(points.map(|(i, _)| k3iii_point(i).map_or_else(|| format!("Unknown({i})"), String::from).into()).collect())
}

/// Print K-3III AF point values (ref PH). This is experimental and not well understood.
pub fn af_point_values_k3iii(val: &Value) -> Value {
    // (I really don't understand why Pentax seemed to use 28 instead of 41 for
    // the first index of the 2nd value, because as it stands there is
    // overlap between the ranges of the 1st and 2nd values, and there is
    // no way to tell which is which for cases were multiple points have values)
    const SECOND: usize = 28;
    if val.is_undef() {
        warn_undef("split");
    }
    let mut vals = split_words(&val.to_str());
    let mut out = Vec::new();
    for i in 0..vals.len() {
        if !is_set(&vals[i]) {
            continue;
        }
        let mut s = match k3iii_point(i) {
            Some(name) => format!("{name}=").into_bytes(),
            None => {
                let name = i.checked_sub(SECOND).and_then(k3iii_point);
                if name.is_none() {
                    warn_undef_var("within @k3iiiAF", "concatenation (.) or string");
                }
                format!("{}=/", name.unwrap_or("")).into_bytes()
            }
        };
        s.extend_from_slice(&vals[i]);
        if let Some(second) = vals.get_mut(i + SECOND).filter(|v| is_set(v)) {
            s.push(b'/');
            s.extend_from_slice(second);
            *second = Str::EMPTY;
        }
        out.push(s);
    }
    sorted(out)
}

/// Print K-3III AF point positions from tag 0x040c (ref KG).
pub fn af_areas_k3iii(val: &Value) -> Value {
    // mask and value of the bits, and description
    const FLAGS: [(i64, i64, &str); 3] = [(0x10, 0x10, "central"), (0x08, 0, "peripheral"), (0x04, 0x04, "in-focus")];
    if !val.truthy() {
        return "(none)".into();
    }
    let vals = split_words(&val.to_str());
    let area = |a: &[Str; 7]| {
        let bits = Value::from(&a[6]);
        numify_warn(&bits, "bitwise and (&)");
        let bits = num::to_uv(&bits) as i64;
        let flags: Vec<&str> = FLAGS.iter().filter(|f| bits & f.0 == f.1).map(|f| f.2).collect();
        let flags = if flags.is_empty() { String::new() } else { format!("({})", flags.join(",")) };
        strcat![a[2], ",", a[3], flags].into()
    };
    Value::list(vals.as_chunks::<7>().0.iter().map(area).collect())
}

/// Convert Pentax hex-based EV (modulo 8) to real number:
/// 0 => 0, 3 => 0.33333, 4 => 0.5, 5 => 0.66666, 8 => 1.
pub fn pentax_ev(val: &Value) -> Value {
    numify_named(val, "$val", "bitwise and (&)");
    let mut val = val.clone();
    if num::to_uv(&val) & 1 != 0 {
        let sign = if val.to_num() < 0.0 { -1 } else { 1 };
        let add = match num::to_uv(&num::mul(&val, &sign.into())) & 7 {
            3 => 8.0 / 3.0 - 3.0,
            5 => 16.0 / 3.0 - 5.0,
            _ => 0.0,
        };
        if add != 0.0 {
            val = Value::Num(val.to_num() + sign as f64 * add);
        }
    }
    if val.is_undef() {
        warn_undef_var("$val", "division (/)");
    }
    num::div(&val, &8.into()).unwrap_or_default()
}

/// Convert number to Pentax hex-based EV (modulo 8).
pub fn pentax_ev_inv(num: &Value) -> Value {
    numify_named(num, "$num", "multiplication (*)");
    if num.is_undef() {
        for op in ["numeric lt (<)", "multiplication (*)", "multiplication (*)"] {
            warn_undef_var("$num", op);
        }
    }
    let num = num.to_num();
    let mut val = num * 8.0;
    // extra fudging makes sure 0.3 and 0.33333 both round up to 3, etc
    let sign = if num < 0.0 { -1.0 } else { 1.0 };
    let frac = num * sign - (num * sign).trunc();
    if frac > 0.29 && frac < 0.4 {
        val += sign / 3.0;
    } else if frac > 0.6 && frac < 0.71 {
        val -= sign / 3.0;
    }
    num::int(&Value::Num(val + 0.5 * sign))
}

/// Encrypt or decrypt Pentax ShutterCount (symmetrical encryption) - PH
pub fn crypt_shutter_count(et: &ExifTool, val: &Value) -> Value {
    // Pentax Date and Time values are used in the encryption
    let (date, time) = (et.str("PentaxDate"), et.str("PentaxTime"));
    if date.len() != 4 || time.len() < 3 {
        return Value::Undef;
    }
    // get Date and Time as integers (after padding Time with a null byte)
    let key = be32(&date, 0) ^ (0xffff_ffff - be32(&[&time[..], b"\0"].concat(), 0));
    Value::uint(num::to_uv(&numify_named(val, "$val", "bitwise xor (^)")) ^ key as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    

    fn text(v: Value) -> String {
        match v.as_list() {
            Some(l) => format!("[{}]", l.iter().map(Value::to_text).collect::<Vec<_>>().join("|")),
            None => v.to_text(),
        }
    }

    #[test]
    fn filter_names() {
        for (val, want) in [
            ("1 1 5 2 -1 0 0", "[Base Parameter Adjust|Brightness=+5|Saturation=-1]"),
            ("3 7 1 9 3 15 2", "[High Contrast|ShadowBlur=On|Color=Blue|InvertColor=Unknown(2)]"),
            ("200 1 0 99 5", "[Unknown (200)|Brightness=0|Unknown(99)=5]"),
            ("4 8 0 0", "[Color Filter|HighContrast=0]"),
            ("0 0 0", "[Off]"),
            ("", "[Unknown ()]"),
            ("6 1", "[Monochrome]"),
        ] {
            assert_eq!(text(print_filter(&val.into(), &tables::pentax::DIGITAL_FILTER)), want);
        }
    }

    #[test]
    fn af_points() {
        for (val, num, mask, value, want) in [
            ("170 85 255", 11, 2, 0, "1,2,3,4,9,10,11"),
            ("170 85 255", 11, 3, 0, "1,2,3,4,5,6,7,8,9,10,11"),
            ("170 85 255", 11, 3, 3, "9,10,11"),
            ("", 5, 3, 0, "(none)"),
            ("64", 0, 3, 0, "1"),
            ("27 228", 27, 1, 0, "2,4,5,7"),
        ] {
            assert_eq!(text(decode_af_points(&val.into(), &Value::from(num), 2, mask, value)), want);
        }
    }

    #[test]
    fn k3iii() {
        let vals = |n: usize, set: &[(usize, i64)]| {
            let mut v = vec!["0".to_string(); n];
            set.iter().for_each(|&(i, x)| v[i] = x.to_string());
            Value::from(v.join(" "))
        };
        let v = vals(101, &[(0, 1), (5, 2), (33, 3), (60, 4), (100, 5)]);
        assert_eq!(text(af_point_names_k3iii(&v, 0)), "B1,C1,C3,J9,M9");
        assert_eq!(text(af_point_names_k3iii(&v, 3)), "B1");
        assert_eq!(text(af_point_values_k3iii(&v)), "C1=1,C3=2/3,J9=4,M9=5");
        assert_eq!(text(af_point_names_k3iii(&"0 0".into(), 0)), "(none)");
        let v = vals(130, &[(2, 1), (110, 2), (129, 3)]);
        assert_eq!(text(af_point_names_k3iii(&v, 0)), "G1,Unknown(110),Unknown(129)");
        assert_eq!(text(af_point_values_k3iii(&v)), "=/3,G1=1,L2=/2");
        for (val, want) in [
            (
                "1 2 30 40 5 6 20 1 2 300 400 5 6 8 1 2 3 4 5 6 0 9",
                "[30,40(central,peripheral,in-focus)|300,400|3,4(peripheral)]",
            ),
            ("0", "(none)"),
            ("1 2", "[]"),
        ] {
            assert_eq!(text(af_areas_k3iii(&val.into())), want);
        }
    }

    #[test]
    fn exposure_values() {
        for (val, want) in [
            (-13.0, "-1.66666666666667"),
            (-3.0, "-0.333333333333333"),
            (-1.0, "-0.125"),
            (3.0, "0.333333333333333"),
            (4.0, "0.5"),
            (5.0, "0.666666666666667"),
            (2.5, "0.3125"),
            (-3.2, "-0.358333333333333"),
        ] {
            assert_eq!(pentax_ev(&Value::Num(val)).to_text(), want);
        }
        // (integers are divided exactly)
        assert_eq!(pentax_ev(&"9223372036854775808".into()).to_text(), "1152921504606846976");
        let nums = [-1.3, -0.33333, -0.5, 0.0, 0.3, 0.33333, 0.5, 0.7, 0.66666, 1.0, 2.62];
        assert_eq!(nums.map(|n| pentax_ev_inv(&Value::Num(n)).to_int()), [-11, -3, -4, 0, 3, 3, 4, 5, 5, 8, 21]);
    }

    #[test]
    fn shutter_count() {
        let mut et = ExifTool::new();
        assert!(crypt_shutter_count(&et, &12345.into()).is_undef());
        et.set("PentaxDate", &b"\x07\xd8\x05\x0c"[..]);
        et.set("PentaxTime", &b"\x0b\x16\x21"[..]);
        assert_eq!(crypt_shutter_count(&et, &12345.into()).to_int(), 4080135114);
    }
}
