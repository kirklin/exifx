// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions of values in the QuickTime tables, language codes and tag IDs.

use crate::engine::binary::{get64u_sv, get8u};
use crate::engine::convert::split_seconds;
use crate::engine::registry::find_code;
use crate::engine::table::get_lang_info;
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::num;
use crate::perl::regex::split_words;
use crate::perl::{die, Captures, PStr, Sv};
use crate::{psprintf, rx};

// ---- rotation -------------------------------------------------------------------

/// Matrix for a rotation by an angle in degrees, as a string of 9 numbers (with x and y
/// offsets of 0).
///
/// @perl Image::ExifTool::QuickTime::GetRotationMatrix
pub fn get_rotation_matrix(angle: f64) -> PStr {
    let angle = std::f64::consts::PI * angle / 180.0;
    // round to zero
    let round = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    let (cos, sin) = (round(angle.cos()), round(angle.sin()));
    // (there is no negative zero because Perl uses an integer in this case)
    let neg = if sin == 0.0 { 0.0 } else { -sin };
    let [cos, sin, neg] = [cos, sin, neg].map(num::fmt_num);
    format!("{cos} {sin} 0 {neg} {cos} 0 0 0 1").into()
}

/// Rotation angle of a matrix in degrees (0-360), rounded to 3 decimal places. `None` if
/// the matrix isn't valid.
///
/// @perl Image::ExifTool::QuickTime::GetRotationAngle
pub fn get_rotation_angle(matrix: &[u8]) -> Option<f64> {
    // (this isn't accurate, but the result depends on it)
    #[allow(clippy::approx_constant)]
    const PI: f64 = 3.14159;
    let a = split_words(matrix);
    let at = |i: usize| a.get(i).map_or(0.0, |v| Sv::from(v).to_num());
    if at(0) == 0.0 && at(1) == 0.0 {
        return None;
    }
    // calculate the rotation angle (assume uniform rotation)
    let mut angle = at(1).atan2(at(0)) * 180.0 / PI;
    if angle < 0.0 {
        angle += 360.0;
    }
    Some((angle * 1000.0 + 0.5).trunc() / 1000.0)
}

/// Rotation angle of the first video track.
///
/// @perl Image::ExifTool::QuickTime::CalcRotation
pub fn calc_rotation(et: &ExifTool) -> Option<f64> {
    // values of all tags with this name, until there is one that is false
    let values = |name: &'static str| {
        (0..)
            .map(move |i| if i == 0 { PStr::from(name) } else { PStr::from(format!("{name} ({i})")) })
            .map_while(|key| Some((et.value.get(&key).filter(|v| v.truthy())?, key)))
    };
    // get the video track family 1 group (eg. "Track1");
    let (_, key) = values("HandlerType").find(|(v, _)| v.str_eq("vide"))?;
    let track = et.get_group(&key, 1);
    if track.is_empty() {
        return None;
    }
    // get the video track matrix
    let (matrix, _) = values("MatrixStructure").find(|(_, key)| et.get_group(key, 1) == track)?;
    get_rotation_angle(&matrix.to_pstr())
}

/// `MatrixStructure` for a matrix from [`get_rotation_matrix`]: adds the offsets that are
/// needed for the standard rotations. `None` if it can't be rotated. The size of the video
/// image is taken from `ImageSizeLookahead`.
///
/// @perl Image::ExifTool::QuickTime::GetMatrixStructure
pub fn get_matrix_structure(et: &ExifTool, val: &PStr) -> Option<PStr> {
    let mut a = split_words(val);
    // pass straight through if it already has an offset
    if [6, 7].iter().any(|&i| a.get(i).is_some_and(|v| Sv::from(v).to_num() != 0.0)) {
        return Some(val.clone());
    }
    let size = split_words(&et.str("ImageSizeLookahead"));
    let side = |i: usize| size.get(i).map(Sv::from).filter(Sv::truthy);
    let (w, h) = (side(12)?, side(13)?); // (don't rotate 0-sized track)
    let (w, h) = (fix_wrong_format(&w).to_pstr(), fix_wrong_format(&h).to_pstr());
    // apply necessary offsets for the standard rotations
    let zero = PStr::from("0");
    let offset = match get_rotation_angle(val)? {
        90.0 => Some((h, zero)),
        180.0 => Some((w, h)),
        270.0 => Some((zero, w)),
        _ => None,
    };
    if let Some((x, y)) = offset {
        a.resize(a.len().max(8), PStr::EMPTY);
        (a[6], a[7]) = (x, y);
    }
    Some(a.join(&b' ').into())
}

// ---- numbers ----------------------------------------------------------------------

/// Average sample rate in Hz from a time-to-sample table (undef if it isn't known).
///
/// @perl Image::ExifTool::QuickTime::CalcSampleRate
pub fn calc_sample_rate(et: &ExifTool, data: &[u8]) -> Sv {
    let dat: Vec<Sv> = data.as_chunks::<4>().0.iter().map(|b| Sv::from(i64::from(u32::from_be_bytes(*b)))).collect();
    let (mut num, mut dur) = (Sv::Int(0), Sv::Int(0));
    for d in dat.get(2..).unwrap_or(&[]).as_chunks::<2>().0 {
        num = num::add(&num, &d[0]); // total number of samples
        dur = num::add(&dur, &num::mul(&d[0], &d[1])); // total sample duration
    }
    let scale = et.get("MediaTS");
    if !num.truthy() || !dur.truthy() || !scale.truthy() {
        return Sv::Undef;
    }
    num::div(&num::mul(&num, &scale), &dur).unwrap_or_default()
}

/// Fix incorrect format for ImageWidth/Height as written by Pentax.
///
/// @perl Image::ExifTool::QuickTime::FixWrongFormat
pub fn fix_wrong_format(val: &Sv) -> Sv {
    if !val.truthy() {
        return Sv::Undef;
    }
    let number = num::numify_named(val, "$val", "bitwise and (&)");
    let v = num::to_uv(&number);
    if v & 0xfff0_0000 == 0 {
        return val.clone();
    }
    match num::special(&number) {
        Some(n) => die(format!("Cannot pack {} with 'N'", num::fmt_num(n)).into()),
        None => Sv::Int((v >> 16 & 0xffff) as i64),
    }
}

// ---- positions --------------------------------------------------------------------

/// Convert an ISO 6709 string to "latitude longitude altitude" in degrees and metres. The
/// altitude is optional.
///
/// (Wikipedia indicates altitude may be in feet -- how is this specified?)
///
/// @perl Image::ExifTool::QuickTime::ConvertISO6709
pub fn convert_iso6709(val: &PStr) -> PStr {
    let int = |v| Sv::Int(v);
    let group = |c: &Captures<'_>, i: usize| Sv::Str(c.pstr(i));
    // degrees, minutes and seconds with a sign, from consecutive groups
    let angle = |c: &Captures<'_>, first: usize, n: usize| {
        let mut v = group(c, first + 1).numify();
        for (i, div) in [(2, 60), (3, 3600)].into_iter().take(n - 1) {
            let part = num::div(&group(c, first + i), &int(div)).unwrap_or_default();
            v = num::add(&v, &part);
        }
        if c[first] == *b"-" { num::neg(&v) } else { v }
    };
    let join = |lat: Sv, lon: Sv, c: &Captures<'_>, alt: usize| {
        let mut s = [&lat.to_pstr()[..], b" ", &lon.to_pstr()].concat();
        if c.get(alt).is_some() {
            s.push(b' ');
            s.extend_from_slice(&num::add(&group(c, alt), &int(0)).to_pstr());
        }
        s.into()
    };
    if let Some(c) = rx!(r"^([-+]\d{1,2}(?:\.\d*)?)([-+]\d{1,3}(?:\.\d*)?)([-+]\d+(?:\.\d*)?)?").captures(val) {
        // +DD.DDD+DDD.DDD+AA.AAA
        let num = |i| num::add(&group(&c, i), &int(0));
        join(num(1), num(2), &c, 3)
    } else if let Some(c) =
        rx!(r"^([-+])(\d{2})(\d{2}(?:\.\d*)?)([-+])(\d{3})(\d{2}(?:\.\d*)?)([-+]\d+(?:\.\d*)?)?").captures(val)
    {
        // +DDMM.MMM+DDDMM.MMM+AA.AAA
        join(angle(&c, 1, 2), angle(&c, 4, 2), &c, 7)
    } else if let Some(c) = rx!(
        r"^([-+])(\d{2})(\d{2})(\d{2}(?:\.\d*)?)([-+])(\d{3})(\d{2})(\d{2}(?:\.\d*)?)([-+]\d+(?:\.\d*)?)?"
    )
    .captures(val)
    {
        // +DDMMSS.SSS+DDDMMSS.SSS+AA.AAA
        join(angle(&c, 1, 3), angle(&c, 5, 3), &c, 9)
    } else {
        val.clone()
    }
}

/// Format GPSCoordinates for printing: "latitude longitude altitude", where the altitude is
/// optional.
///
/// @perl Image::ExifTool::QuickTime::PrintGPSCoordinates
pub fn print_gps_coordinates(et: &mut ExifTool, val: &PStr) -> PStr {
    let v = split_words(val);
    let to_dms = find_code("Image::ExifTool::GPS::ToDMS");
    let mut dms = |i: usize, hemisphere: &str| {
        let angle = Sv::from(v.get(i).cloned());
        let args = &mut [Sv::Et, angle, Sv::Int(1), Sv::from(hemisphere)];
        let dms = et.call_code(&to_dms, args).unwrap_or_default();
        if dms.is_undef() {
            num::warn_undef("concatenation (.) or string");
        }
        dms.to_pstr()
    };
    let mut s = [&dms(0, "N")[..], b", ", &dms(1, "E")].concat();
    if let Some(alt) = v.get(2).map(Sv::from) {
        let below = num::to_num_warn(&alt, "numeric lt (<)") < 0.0;
        let alt = if below { num::neg(&alt) } else { alt };
        s.extend_from_slice(b", ");
        s.extend_from_slice(&alt.to_pstr());
        s.extend_from_slice(if below { b" m Below Sea Level" } else { b" m Above Sea Level" });
    }
    s.into()
}

// ---- chapters ---------------------------------------------------------------------

/// Convert a Nero chapter list (ref ffmpeg libavformat/movenc.c) to a list of
/// "time title".
///
/// @perl Image::ExifTool::QuickTime::ConvertChapterList
pub fn convert_chapter_list(val: &PStr) -> Sv {
    let size = val.len();
    if size < 9 {
        return Sv::from("<invalid>");
    }
    let mut chapters = Vec::new();
    let mut pos = 9;
    for _ in 0..get8u(val, 8) {
        if pos + 9 > size {
            break;
        }
        let dur = num::div(&get64u_sv(val, pos), &Sv::Int(10_000_000)).unwrap_or_default();
        let len = get8u(val, pos + 8) as usize;
        if pos + 9 + len > size {
            break;
        }
        let title = &val[pos + 9..pos + 9 + len];
        pos += 9 + len;
        chapters.push(Sv::from([&dur.to_pstr()[..], b" ", title].concat()));
    }
    Sv::list(chapters) // return as a list
}

/// Format an item of a Nero chapter list for printing.
///
/// @perl Image::ExifTool::QuickTime::PrintChapter
pub fn print_chapter(val: &PStr) -> PStr {
    let Some(c) = rx!(r"^(\S+) (.*)").captures(val) else { return val.clone() };
    let duration = num::numify_warn(&Sv::Str(c.pstr(1)), "division (/)");
    let (h, m, s) = split_seconds(&duration, "%06.3f", "00.000");
    psprintf!("[%d:%.2d:%s] %s", h, m, s, c.pstr(2))
}

// ---- languages --------------------------------------------------------------------

/// Unpack a packed ISO 639/T language code. `None` for the default language ("eng" or
/// "und", unless `no_def` is set), and "err" if the code isn't valid.
///
/// @perl Image::ExifTool::QuickTime::UnpackLang
pub fn unpack_lang(lang: i64, no_def: bool) -> Option<PStr> {
    if lang == 0 { None } else { unpack_code(lang as u64, no_def) }
}

/// `UnpackLang($lang, $noDef)` for any value
pub fn unpack_lang_value(lang: &Sv, no_def: bool) -> Sv {
    if !lang.truthy() {
        return lang.clone();
    }
    unpack_code(num::to_uv(&num::numify_named(lang, "$lang", "right bitshift (>>)")), no_def).into()
}

fn unpack_code(lang: u64, no_def: bool) -> Option<PStr> {
    // language code is packed in 5-bit characters
    let code = [10, 5, 0].map(|shift| (lang >> shift & 0x1f) as u8 + 0x60);
    // validate language code
    if !code.iter().all(u8::is_ascii_lowercase) {
        return Some("err".into()); // invalid language code
    }
    // treat 'eng' or 'und' as the default language
    (no_def || !matches!(&code, b"und" | b"eng")).then(|| code[..].into())
}

/// Language code string ("fra-FR") for QuickTime language and country codes. `None` for the
/// default language, unless `no_def` is set.
///
/// For example, 0x15c7 0x0000 is 'eng' with no country (ie. returns `None` unless `no_def`),
/// 0x15c7 0x5553 is 'eng-US', 0x1a41 0x4652 is 'fra-FR' and 0x55c4 is 'und'.
///
/// @perl Image::ExifTool::QuickTime::GetLangCode
pub fn get_lang_code(lang: i64, country: i64, no_def: bool) -> Option<PStr> {
    // ignore country ('ctry') and language lists ('lang') for now
    let lang = if lang <= 255 { 0 } else { lang };
    let country = if country <= 255 { 0 } else { country };
    let code = unpack_lang(lang, no_def);
    // add country code if specified (as ISO 3166-1), and treat 'ZZ' like a default country
    // (see ref 12)
    let country = [(country >> 8) as u8, country as u8];
    if country == *b"ZZ" || !country.iter().all(u8::is_ascii_uppercase) {
        return code;
    }
    let code = code.or_else(|| unpack_lang(lang, true)).unwrap_or_else(|| "und".into());
    Some([&code[..], b"-", &country].concat().into())
}

/// Definition of a tag for another language. Remembers the names of these tags, to be able
/// to generate the ones for the default language.
///
/// @perl Image::ExifTool::QuickTime::GetLangInfoQT
pub fn get_lang_info_qt(et: &mut ExifTool, tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    let info = get_lang_info(tag, lang)?;
    et.qt.lang_tags.push(info.name());
    Some(info)
}

// ---- parts of binary data -----------------------------------------------------------

/// Get a variable-length integer of 0, 4 or 8 bytes, and advance the position (even if the
/// value can't be read).
///
/// @perl Image::ExifTool::QuickTime::GetVarInt
pub fn get_var_int(data: &[u8], pos: &mut i64, size: i64, default: i64) -> Option<i64> {
    use crate::engine::binary::{get32u, get64u};
    let at = *pos;
    *pos += size;
    if *pos > data.len() as i64 {
        return None;
    }
    match size {
        0 => Some(default),
        4 => Some(get32u(data, at)),
        8 => Some(get64u(data, at)),
        _ => None,
    }
}

/// Get a null-terminated string, and advance the position.
///
/// @perl Image::ExifTool::QuickTime::GetString
pub fn get_string(data: &PStr, pos: &mut i64) -> PStr {
    let start = usize::try_from(*pos).unwrap_or(usize::MAX).min(data.len());
    let rest = data.slice(start..);
    let end = rest.iter().position(|&b| b == 0);
    *pos += end.map_or(rest.len(), |n| n + 1) as i64;
    rest.slice(..end.unwrap_or(rest.len()))
}

/// Printable version of a tag ID. Flags: 0x01 = as a 4 or 8-digit hex value if necessary,
/// 0x02 = with a backslash before an escaped character.
///
/// @perl Image::ExifTool::QuickTime::PrintableTagID
pub fn printable_tag_id(tag: &[u8], flags: i64) -> PStr {
    let escape = |prefix: &str| {
        let mut out = Vec::new();
        let mut n = 0;
        for &b in tag {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                out.push(b);
            } else {
                out.extend_from_slice(format!("{prefix}{b:02x}").as_bytes());
                n += 1;
            }
        }
        (PStr::from(out), n)
    };
    let (text, n) = escape("x");
    if n > 2 && flags & 0x01 != 0 {
        let hex: String = tag.iter().take(4).map(|b| format!("{b:02x}")).collect();
        return format!("0x{}", hex.strip_prefix("0000").unwrap_or(&hex)).into();
    }
    if n > 0 && flags & 0x02 != 0 { escape("\\x").0 } else { text }
}

/// Format of a value for the type in the flags word of a 'data' atom.
///
/// @perl Image::ExifTool::QuickTime::QuickTimeFormat
pub fn quicktime_format(flags: i64, len: i64) -> Option<&'static str> {
    match (flags, len) {
        (0x15, 1) => Some("int8s"),
        (0x15, 2) => Some("int16s"),
        (0x15, 4) => Some("int32s"),
        (0x15, 8) => Some("int64s"),
        (0x16, 1) | (0x00, 1) => Some("int8u"),
        (0x16, 2) | (0x00, 2) => Some("int16u"),
        (0x16, 4) => Some("int32u"),
        (0x16, 8) => Some("int64u"),
        (0x17, _) => Some("float"),
        (0x18, _) => Some("double"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::collect_warnings;

    // (all expected values are from ExifTool 13.70)

    #[test]
    fn rotation() {
        assert_eq!(get_rotation_matrix(0.0), "1 0 0 0 1 0 0 0 1");
        assert_eq!(get_rotation_matrix(90.0), "0 1 0 -1 0 0 0 0 1");
        assert_eq!(get_rotation_matrix(-90.0), "0 -1 0 1 0 0 0 0 1");
        assert_eq!(
            get_rotation_matrix(30.5),
            "0.861629160441526 0.507538362960704 0 -0.507538362960704 0.861629160441526 0 0 0 1"
        );
        assert_eq!(get_rotation_angle(b"1 0 0 0 1 0 0 0 1"), Some(0.0));
        assert_eq!(get_rotation_angle(b"0 -1 0 1 0 0 0 0 1"), Some(270.0));
        assert_eq!(get_rotation_angle(b"0.5 0.5"), Some(45.0));
        assert_eq!(get_rotation_angle(b"0 0 1"), None);
    }

    #[test]
    fn matrix_with_offsets() {
        let mut et = ExifTool::new();
        et.set("ImageSizeLookahead", "0 0 0 0 0 0 0 0 0 0 0 0 1920 1080");
        let matrix = |et: &ExifTool, angle| get_matrix_structure(et, &get_rotation_matrix(angle)).unwrap();
        assert_eq!(matrix(&et, 0.0), "1 0 0 0 1 0 0 0 1");
        assert_eq!(matrix(&et, 90.0), "0 1 0 -1 0 0 1080 0 1");
        assert_eq!(matrix(&et, 180.0), "-1 0 0 0 -1 0 1920 1080 1");
        assert_eq!(matrix(&et, 270.0), "0 -1 0 1 0 0 0 1920 1");
        assert_eq!(get_matrix_structure(&et, &"1 0 0 0 1 0 5 6 1".into()).unwrap(), "1 0 0 0 1 0 5 6 1");
        assert!(get_matrix_structure(&et, &"0 0 0".into()).is_none());
        et.set("ImageSizeLookahead", "0 0 0 0 0 0 0 0 0 0 0 0 0 0");
        assert!(get_matrix_structure(&et, &"1 0 0 0 1 0 0 0 1".into()).is_none());
    }

    /// Coordinates that can't be converted are left out, with a warning.
    #[test]
    fn missing_coordinates() {
        let et = &mut ExifTool::new();
        let mut print = |val: &str| {
            let (text, warnings) = collect_warnings(|| print_gps_coordinates(et, &val.into()));
            (text.to_text().into_owned(), warnings.iter().map(|w| w.to_text().into_owned()).collect::<String>())
        };
        let undefined = "Use of uninitialized value in concatenation (.) or string\n";
        let complete = "12 deg 30' 0.00\" N, 7 deg 15' 0.00\" W, 3 m Below Sea Level";
        assert_eq!(print("12.5 -7.25 -3"), (complete.into(), String::new()));
        assert_eq!(print("12.5"), ("12 deg 30' 0.00\" N, ".into(), undefined.into()));
        assert_eq!(print(""), (", ".into(), undefined.repeat(2)));
    }

    #[test]
    fn numbers() {
        assert!(fix_wrong_format(&Sv::Int(0)).is_undef());
        assert_eq!(fix_wrong_format(&Sv::Int(1920)).to_int(), 1920);
        assert_eq!(fix_wrong_format(&Sv::Int(125829120)).to_int(), 1920);
        let mut et = ExifTool::new();
        let table = |v: &[u32]| v.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<u8>>();
        let stts = table(&[0, 2, 100, 1001, 50, 1000]);
        assert!(calc_sample_rate(&et, &stts).is_undef());
        et.set("MediaTS", 30000);
        assert_eq!(calc_sample_rate(&et, &stts).to_text(), "29.9800133244504");
        assert_eq!(calc_sample_rate(&et, &table(&[0, 2, 100, 1000])).to_text(), "30");
        assert!(calc_sample_rate(&et, &table(&[0, 0])).is_undef());
        assert_eq!(quicktime_format(0x15, 4), Some("int32s"));
        assert_eq!(quicktime_format(0x16, 8), Some("int64u"));
        assert_eq!(quicktime_format(0x15, 3), None);
        assert_eq!(quicktime_format(0, 2), Some("int16u"));
        assert_eq!(quicktime_format(0, 4), None);
        assert_eq!(quicktime_format(0x17, 4), Some("float"));
        assert_eq!(quicktime_format(0x1b, 4), None);
    }

    #[test]
    fn chapters() {
        let list = |d: &[u8]| {
            let v = convert_chapter_list(&d.into());
            let l = v.as_list().map(|l| l.iter().map(Sv::to_text).collect::<Vec<_>>());
            l.unwrap_or_else(|| vec![v.to_text()])
        };
        let head = b"\x01\0\0\0\0\0\0\0\x02";
        let first = b"\0\0\0\0\0\0\0\0\x05Start";
        let second = b"\0\0\0\0\x49\x96\x02\xd2\x03End";
        assert_eq!(list(&[&head[..], first, second].concat()), ["0 Start", "123.456789 End"]);
        assert_eq!(list(&[&head[..], first, &second[..11]].concat()), ["0 Start"]);
        assert_eq!(list(b"short"), ["<invalid>"]);
    }

    #[test]
    fn languages() {
        let lang = |n, all| unpack_lang(n, all).map(|l| l.to_text().into_owned());
        assert_eq!(lang(0, false), None);
        assert_eq!(lang(0x15c7, false), None);
        assert_eq!(lang(0x1a41, false).as_deref(), Some("fra"));
        assert_eq!(lang(0x7fff, false).as_deref(), Some("err"));
        assert_eq!(lang(0x15c7, true).as_deref(), Some("eng"));
        assert_eq!(lang(0x55c4, true).as_deref(), Some("und"));
        let code = |l, c, all| get_lang_code(l, c, all).map(|l| l.to_text().into_owned());
        assert_eq!(code(0x15c7, 0, false), None);
        assert_eq!(code(0x15c7, 0x5553, false).as_deref(), Some("eng-US"));
        assert_eq!(code(0x1a41, 0x4652, false).as_deref(), Some("fra-FR"));
        assert_eq!(code(0, 0x5553, false).as_deref(), Some("und-US"));
        assert_eq!(code(0x15c7, 0x5a5a, false), None);
        assert_eq!(code(0x1a41, 5, false).as_deref(), Some("fra"));
        assert_eq!(code(0x1a41, 0x6162, false).as_deref(), Some("fra"));
        assert_eq!(code(0x15c7, 0, true).as_deref(), Some("eng"));
    }

    #[test]
    fn parts_of_data() {
        let d = [0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3];
        crate::engine::binary::set_byte_order("MM");
        let mut pos = 4;
        assert_eq!(get_var_int(&d, &mut pos, 4, 0), Some(2));
        assert_eq!((get_var_int(&d, &mut pos, 8, 0), pos), (None, 16));
        assert_eq!((get_var_int(&d, &mut pos, 0, 1), pos), (None, 16));
        pos = 0;
        assert_eq!((get_var_int(&d, &mut pos, 8, 0), pos), (Some(0x1_0000_0002), 8));
        assert_eq!((get_var_int(&d, &mut pos, 0, 1), pos), (Some(1), 8));
        assert_eq!((get_var_int(&d, &mut pos, 2, 0), pos), (None, 10));
        let d = PStr::from("ab\0cd");
        pos = 0;
        assert_eq!((get_string(&d, &mut pos), pos), ("ab".into(), 3));
        assert_eq!((get_string(&d, &mut pos), pos), ("cd".into(), 5));
        assert_eq!((get_string(&d, &mut pos), pos), ("".into(), 5));
    }

    #[test]
    fn tag_ids() {
        assert_eq!(printable_tag_id(b"\xa9nam", 0), "xa9nam");
        assert_eq!(printable_tag_id(b"\0\0\0\x01", 0), "x00x00x00x01");
        assert_eq!(printable_tag_id(b"\0\0\0\x01", 1), "0x0001");
        assert_eq!(printable_tag_id(b"\x01\x02\x03\x04", 1), "0x01020304");
        assert_eq!(printable_tag_id(b"\0\0\0", 1), "0x00");
        assert_eq!(printable_tag_id(b"ab c", 1), "abx20c");
        assert_eq!(printable_tag_id(b"ab c", 2), "ab\\x20c");
        assert_eq!(printable_tag_id(b"\0\0\0\x01", 2), "\\x00\\x00\\x00\\x01");
    }
}
