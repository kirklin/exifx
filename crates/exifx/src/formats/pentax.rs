// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Pentax.pm`.

use crate::data::{Kind, Node};
use crate::engine::binary::be32;
use crate::engine::convert::is_int;
use crate::engine::ExifTool;
use crate::perl::num::{self, numify_named, numify_warn, warn_undef, warn_undef_var};
use crate::perl::regex::split_words;
use crate::perl::{sprintf, Hv, PStr, Sv};
use crate::write::values::reverse_lookup;
use crate::{pcat, pdata, rx};
use std::cell::RefCell;
use std::collections::BTreeSet;

/// Settings of digital filters by their ID: name, and either a format or a lookup table for
/// the value.
fn filter_settings() -> Node {
    pdata!("Pentax.pm/filterSettings")
}

thread_local! {
    /// IDs of settings that ExifTool doesn't know. Because of a mistake, it adds them to its
    /// table when they are written, without a name and format.
    static UNNAMED: RefCell<BTreeSet<PStr>> = const { RefCell::new(BTreeSet::new()) };
}

/// Is a number in a string anything but zero?
fn is_set(s: &PStr) -> bool {
    !s.is_empty() && *s != "0"
}

/// `PrintFilter($val, 0, \%conv)`: name of a digital filter and its settings (ref PH, K-5).
///
/// @perl Image::ExifTool::Pentax::PrintFilter
fn print_filter(val: &Sv, conv: &Sv) -> Sv {
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let vals = split_words(&val.to_pstr());
    if vals.is_empty() {
        warn_undef_var("$t", "hash element");
        warn_undef_var("$t", "concatenation (.) or string");
    }
    let id = vals.first().cloned().unwrap_or_default();
    let name = conv.get(&id.to_text());
    let mut out = vec![if name.truthy() { name } else { pcat!["Unknown (", id, ")"].into() }];
    for pair in vals.get(1..).unwrap_or_default().chunks(2) {
        let [id, val] = pair else { break };
        if !is_set(id) {
            continue;
        }
        let Some(setting) = filter_settings().lookup(id) else {
            out.push(if !UNNAMED.with_borrow(|ids| ids.contains(id)) {
                pcat!["Unknown(", id, ")=", val].into()
            } else if is_set(val) {
                warn_undef_var("$c1", "sprintf");
                warn_undef("concatenation (.) or string");
                "=".into()
            } else {
                warn_undef("concatenation (.) or string");
                pcat!["=", val].into()
            });
            continue;
        };
        let format = setting.at(1);
        let val = match format {
            Some(names) if names.kind() == Kind::Hash => {
                names.lookup(val).map_or_else(|| pcat!["Unknown(", val, ")"], Node::to_pstr)
            }
            Some(format) if is_set(val) => sprintf(format.bytes(), &[val.into()]),
            _ => val.clone(),
        };
        out.push(pcat![setting.at(0).map_or("", Node::text), "=", val].into());
    }
    Sv::list(out)
}

/// Inverse of [`print_filter`]: numbers of the filter and its settings. `None` if something
/// isn't recognized.
///
/// @perl Image::ExifTool::Pentax::PrintFilter
fn parse_filter(et: &mut ExifTool, val: &Sv, conv: &Sv) -> Option<Sv> {
    const COUNT: usize = 17;
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let vals = rx!(r",\s*").split(&val.to_pstr(), 0);
    // convert filter name
    let names = conv.deep_clone();
    if let Sv::Hash(h) = &names {
        h.borrow_mut().shift_remove(&b"OTHER"[..]); // avoid recursion
    }
    let mut out = vec![reverse_lookup(et, &vals.first().cloned().into(), &names).defined()?.to_pstr()];
    // generate a lookup table for the filter setting name
    let settings = filter_settings();
    let mut names: Hv = settings.iter().filter_map(|(id, s)| Some((id.into(), s.at(0)?.to_sv()))).collect();
    UNNAMED.with_borrow(|ids| names.extend(ids.iter().map(|id| (id.clone(), Sv::Undef))));
    let names = Sv::hash(names);
    // convert filter settings
    for v in vals.iter().skip(1) {
        let m = rx!("^(.*)=(.*)$").captures(v)?;
        // look up settings name
        let id = reverse_lookup(et, &m.pstr(1).into(), &names).defined()?.to_pstr();
        let setting = settings.lookup(&id);
        if setting.is_none() {
            UNNAMED.with_borrow_mut(|ids| ids.insert(id.clone()));
        }
        let val = match setting.and_then(|s| s.at(1)) {
            // look up settings value
            Some(names) if names.kind() == Kind::Hash => {
                reverse_lookup(et, &m.pstr(2).into(), &names.to_sv()).defined()?.to_pstr()
            }
            _ => Some(m.pstr(2)).filter(|v| is_int(v))?,
        };
        out.extend([id, val]);
    }
    out.resize(out.len().max(COUNT), "0".into()); // pad with zeros if necessary
    Some(out.join(&b' ').into())
}

/// `DecodeAFPoints($val, $num, $bits, $mask, $bitVal)`: list of AF points in a bit mask, which
/// is given as a list of bytes (ref 29). `bits` is the number of bits per AF point; without
/// `value`, any bit may be set.
///
/// @perl Image::ExifTool::Pentax::DecodeAFPoints
fn decode_af_points(val: &Sv, num: &Sv, bits: i64, mask: i64, value: i64) -> Sv {
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let mut points = Vec::new();
    let mut point = 1; // (starts at AF point number 1)
    let mut bytes = split_words(&val.to_pstr()).into_iter().map(Sv::from).map(|word| {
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
    pdata!("@Pentax.pm/k3iiiAF").at(i).map(Node::text)
}

/// Sort strings and join them with commas.
fn sorted(mut names: Vec<Vec<u8>>) -> Sv {
    if names.is_empty() {
        return "(none)".into();
    }
    names.sort();
    names.join(&b',').into()
}

/// `AFPointNamesK3III($val, $self, $match)`: names of the AF points that have a value, or a
/// certain value (ref PH).
///
/// @perl Image::ExifTool::Pentax::AFPointNamesK3III
fn af_point_names_k3iii(val: &Sv, value: i64) -> Sv {
    if val.is_undef() {
        warn_undef_var("$_[0]", "split");
    }
    let vals = split_words(&val.to_pstr());
    let points = vals.iter().enumerate().filter(|(_, v)| match value {
        0 => is_set(v),
        _ => Sv::from(*v).to_int() == value,
    });
    sorted(points.map(|(i, _)| k3iii_point(i).map_or_else(|| format!("Unknown({i})"), String::from).into()).collect())
}

/// Print K-3III AF point values (ref PH). This is experimental and not well understood.
///
/// @perl Image::ExifTool::Pentax::AFPointValuesK3III
fn af_point_values_k3iii(val: &Sv) -> Sv {
    // (I really don't understand why Pentax seemed to use 28 instead of 41 for
    // the first index of the 2nd value, because as it stands there is
    // overlap between the ranges of the 1st and 2nd values, and there is
    // no way to tell which is which for cases were multiple points have values)
    const SECOND: usize = 28;
    if val.is_undef() {
        warn_undef("split");
    }
    let mut vals = split_words(&val.to_pstr());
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
            *second = PStr::EMPTY;
        }
        out.push(s);
    }
    sorted(out)
}

/// Print K-3III AF point positions from tag 0x040c (ref KG).
///
/// @perl Image::ExifTool::Pentax::AFAreasK3III
fn af_areas_k3iii(val: &Sv) -> Sv {
    // mask and value of the bits, and description
    const FLAGS: [(i64, i64, &str); 3] = [(0x10, 0x10, "central"), (0x08, 0, "peripheral"), (0x04, 0x04, "in-focus")];
    if !val.truthy() {
        return "(none)".into();
    }
    let vals = split_words(&val.to_pstr());
    let area = |a: &[PStr; 7]| {
        let bits = Sv::from(&a[6]);
        numify_warn(&bits, "bitwise and (&)");
        let bits = num::to_uv(&bits) as i64;
        let flags: Vec<&str> = FLAGS.iter().filter(|f| bits & f.0 == f.1).map(|f| f.2).collect();
        let flags = if flags.is_empty() { String::new() } else { format!("({})", flags.join(",")) };
        pcat![a[2], ",", a[3], flags].into()
    };
    Sv::list(vals.as_chunks::<7>().0.iter().map(area).collect())
}

/// Convert Pentax hex-based EV (modulo 8) to real number:
/// 0 => 0, 3 => 0.33333, 4 => 0.5, 5 => 0.66666, 8 => 1.
///
/// @perl Image::ExifTool::Pentax::PentaxEv
fn pentax_ev(val: &Sv) -> Sv {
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
            val = Sv::Num(val.to_num() + sign as f64 * add);
        }
    }
    if val.is_undef() {
        warn_undef_var("$val", "division (/)");
    }
    num::div(&val, &8.into()).unwrap_or_default()
}

/// Convert number to Pentax hex-based EV (modulo 8).
///
/// @perl Image::ExifTool::Pentax::PentaxEvInv
fn pentax_ev_inv(num: &Sv) -> Sv {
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
    num::int(&Sv::Num(val + 0.5 * sign))
}

/// Encrypt or decrypt Pentax ShutterCount (symmetrical encryption) - PH
///
/// @perl Image::ExifTool::Pentax::CryptShutterCount
fn crypt_shutter_count(et: &ExifTool, val: &Sv) -> Sv {
    // Pentax Date and Time values are used in the encryption
    let (date, time) = (et.str("PentaxDate"), et.str("PentaxTime"));
    if date.len() != 4 || time.len() < 3 {
        return Sv::Undef;
    }
    // get Date and Time as integers (after padding Time with a null byte)
    let key = be32(&date, 0) ^ (0xffff_ffff - be32(&[&time[..], b"\0"].concat(), 0));
    Sv::uint(num::to_uv(&numify_named(val, "$val", "bitwise xor (^)")) ^ key as u64)
}

/// An argument as an integer (0 if it is missing).
fn int(a: &[Sv], i: usize) -> i64 {
    a.get(i).map_or(0, Sv::to_int)
}

crate::subs! { "Image::ExifTool::Pentax" =>
    Val PrintFilter = |et, a| {
        let conv = a.get(2).cloned().unwrap_or_default();
        if int(a, 1) != 0 { parse_filter(et, &a[0], &conv).unwrap_or_default() } else { print_filter(&a[0], &conv) }
    };
    Val DecodeAFPoints = |_, a| decode_af_points(&a[0], &a[1], int(a, 2), int(a, 3), int(a, 4));
    Val AFPointNamesK3III = |_, a| af_point_names_k3iii(&a[0], int(a, 2));
    Val AFPointValuesK3III = |_, a| af_point_values_k3iii(&a[0]);
    Val AFAreasK3III = |_, a| af_areas_k3iii(&a[0]);
    Val PentaxEv = |_, a| pentax_ev(&a[0]);
    Val PentaxEvInv = |_, a| pentax_ev_inv(&a[0]);
    Val CryptShutterCount = |et, a| crypt_shutter_count(et, &a[0]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::table;

    fn text(v: Sv) -> String {
        match v.as_list() {
            Some(l) => format!("[{}]", l.iter().map(Sv::to_text).collect::<Vec<_>>().join("|")),
            None => v.to_text(),
        }
    }

    fn filters() -> Sv {
        table("Pentax::FilterInfo").info(5).unwrap().get("PrintConv")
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
            assert_eq!(text(print_filter(&val.into(), &filters())), want);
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
            assert_eq!(text(decode_af_points(&val.into(), &Sv::from(num), 2, mask, value)), want);
        }
    }

    #[test]
    fn k3iii() {
        let vals = |n: usize, set: &[(usize, i64)]| {
            let mut v = vec!["0".to_string(); n];
            set.iter().for_each(|&(i, x)| v[i] = x.to_string());
            Sv::from(v.join(" "))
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
            assert_eq!(pentax_ev(&Sv::Num(val)).to_text(), want);
        }
        // (integers are divided exactly)
        assert_eq!(pentax_ev(&"9223372036854775808".into()).to_text(), "1152921504606846976");
        let nums = [-1.3, -0.33333, -0.5, 0.0, 0.3, 0.33333, 0.5, 0.7, 0.66666, 1.0, 2.62];
        assert_eq!(nums.map(|n| pentax_ev_inv(&Sv::Num(n)).to_int()), [-11, -3, -4, 0, 3, 3, 4, 5, 5, 8, 21]);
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
