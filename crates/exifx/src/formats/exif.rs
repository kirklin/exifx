// SPDX-License-Identifier: GPL-3.0-or-later
//! EXIF and TIFF tags (`Exif.pm`): the format types of TIFF and conversions of values.
//! The reading of directories is in [`ifd`].

pub mod ifd;
pub mod image;
pub mod lens;
#[cfg(test)]
mod tests;

use crate::engine::binary::{get16u, get_rational64u};
use crate::engine::charset::TextOrder;
use crate::engine::convert::{is_float, to_float};
use crate::engine::table::require;
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{die, num, warn, PStr, Sv};
use crate::{pdata, psprintf, rx};

// @perl Image::ExifTool::Exif::AUTOLOAD (not needed)

/// Size limit for loading a block of binary data into memory.
///
/// @perl Image::ExifTool::Exif::BINARY_DATA_LIMIT
pub const BINARY_DATA_LIMIT: i64 = 10 * 1024 * 1024;

/// Name and size in bytes of the TIFF formats, by number. (The structure of "unicode"
/// and "complex" values isn't known, only their size.)
const FORMATS: [(&str, i64); 19] = [
    ("", 0),
    ("int8u", 1),
    ("string", 1),
    ("int16u", 2),
    ("int32u", 4),
    ("rational64u", 8),
    ("int8s", 1),
    ("undef", 1),
    ("int16s", 2),
    ("int32s", 4),
    ("rational64s", 8),
    ("float", 4),
    ("double", 8),
    ("ifd", 4),
    ("unicode", 2),
    ("complex", 8),
    // BigTIFF
    ("int64u", 8),
    ("int64s", 8),
    ("ifd64", 8),
];

/// Number of the "utf8" format (Exif 3.0), which doesn't follow the others.
const UTF8_FORMAT: i64 = 129;

/// `$formatName[$format]`: name of a format by its number in an IFD entry.
pub fn format_name(format: i64) -> Option<&'static str> {
    match format {
        1..=18 => Some(FORMATS[format as usize].0),
        UTF8_FORMAT => Some("utf8"),
        _ => None,
    }
}

/// `$formatSize[$format]`: size in bytes of one value of a format (0 if unknown).
pub fn format_bytes(format: i64) -> i64 {
    match format {
        1..=18 => FORMATS[format as usize].1,
        UTF8_FORMAT => 1,
        _ => 0,
    }
}

/// `$formatNumber{$name}`: number of a format by name.
pub fn format_number(name: &[u8]) -> Option<i64> {
    match name {
        b"" => None,
        b"binary" => Some(7),
        b"utf8" => Some(UTF8_FORMAT),
        _ => FORMATS.iter().position(|f| f.0.as_bytes() == name).map(|i| i as i64),
    }
}

/// `$intFormat{$name}`: is this one of the integer formats?
pub fn is_int_format(name: &[u8]) -> bool {
    matches!(
        name,
        b"int8u" | b"int16u" | b"int32u" | b"int8s" | b"int16s" | b"int32s" | b"ifd" | b"int64u" | b"int64s" | b"ifd64"
    )
}

/// Argument of a subroutine, or undef if there are fewer.
pub(crate) fn arg(a: &[Sv], i: usize) -> &Sv {
    a.get(i).unwrap_or(&Sv::Undef)
}

/// A value as number for a calculation. There is a warning if it isn't one, which becomes a
/// tag. `op` is Perl's name of the first operation that uses it.
pub(crate) fn number(v: &Sv, op: &str) -> f64 {
    num::numify_warn(v, op).to_num()
}

/// Division in a conversion, which fails if the divisor is zero.
fn divide(a: &Sv, b: &Sv) -> Sv {
    let (b, a) = (num::numify_warn(b, "division (/)"), num::numify_warn(a, "division (/)"));
    num::div(&a, &b).unwrap_or_else(|| die("Illegal division by zero".into()))
}

/// Remove a null byte from the end (or before a final newline), like `s/\0$//`.
fn trim_null(s: PStr) -> PStr {
    match &s[..] {
        [.., 0] => s.slice(..s.len() - 1),
        [head @ .., 0, b'\n'] => [head, b"\n"].concat().into(),
        _ => s,
    }
}

// ---- exposure -----------------------------------------------------------------

/// Set the type of a TIFF-based raw file from the value of Compression.
///
/// @perl Image::ExifTool::Exif::IdentifyRawFile
pub fn identify_raw_file(et: &mut ExifTool, compression: &Sv) {
    if et.file_type != "TIFF" || et.flag("IdentifiedRawFile") {
        return;
    }
    let Some(name) = pdata!("Image::ExifTool::Exif::compression").lookup(compression.to_pstr()) else { return };
    if let Some(c) = rx!(r"^\w+ ([A-Z]{3}) Compressed$").captures(name.bytes()) {
        let file_type = c.pstr(1);
        et.tiff_type = file_type.clone();
        et.override_file_type(&file_type.to_text(), None, None);
        et.set("IdentifiedRawFile", 1);
    }
}

/// `CalculateLV($aperture, $shutterSpeed, $iso)`: light value. Changes the arguments to
/// the number they contain. (A light value of 0 is f/1.0 at 1 second with ISO 100.)
///
/// @perl Image::ExifTool::Exif::CalculateLV
pub fn calculate_lv(a: &mut [Sv]) -> Sv {
    if a.len() < 3 {
        return Sv::Undef;
    }
    for v in a.iter_mut() {
        let n = if v.truthy() { to_float(v) } else { Sv::Undef };
        if n.to_num() <= 0.0 {
            return Sv::Undef;
        }
        *v = n; // (without any other garbage)
    }
    let n = |i: usize| a[i].to_num();
    let (light, divisor) = (n(0) * n(0) * 100.0, n(1) * n(2));
    // (products of very small numbers are 0)
    if divisor == 0.0 {
        return die("Illegal division by zero".into());
    }
    let ratio = light / divisor;
    if ratio == 0.0 {
        return die("Can't take log of 0".into());
    }
    Sv::from(ratio.ln() / 2f64.ln())
}

/// Scale factor for the 35mm equivalent focal length, or undef if it can't be
/// calculated. The values are: focal length, focal length in 35mm format, Canon digital
/// zoom factor, focal plane diagonal, sensor size, focal plane X and Y size (all in mm),
/// focal plane resolution unit, X and Y resolution, and then pairs of image width and
/// height in order of precedence.
///
/// @perl Image::ExifTool::Exif::CalcScaleFactor35efl
pub fn calc_scale_factor_35efl(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let v: Vec<Sv> = a.iter().map(to_float).collect();
    let get = |i: usize| arg(&v, i).clone();
    let (focal, foc35) = (get(0), get(1));
    if focal.truthy() && foc35.truthy() {
        return num::div(&foc35, &focal).unwrap_or_default();
    }
    let digital_zoom = if get(2).truthy() { get(2).to_num() } else { 1.0 };
    let mut diag = get(3).to_num();
    // calculate Canon sensor size using a dedicated algorithm
    if et.str("Make") == "Canon" {
        require("Image::ExifTool::Canon");
        if let Some(d) = super::canon::calc_sensor_diag(et) {
            diag = d;
        }
    }
    if diag == 0.0 || !diag.is_finite() {
        match sensor_diagonal(arg(a, 4), &v).or_else(|| focal_plane_diagonal(arg(a, 7), &v)) {
            Some(d) => diag = d,
            None => return Sv::Undef,
        }
    }
    Sv::from(f64::from(36 * 36 + 24 * 24).sqrt() * digital_zoom / diag)
}

/// Diagonal from the sensor size, or the size of the focal plane if it is reasonable.
fn sensor_diagonal(sensor: &Sv, v: &[Sv]) -> Option<f64> {
    let n = |i: usize| arg(v, i).to_num();
    if n(4) != 0.0 {
        if let Some(c) = rx!(r" (\d+(\.?\d*)?)$").captures(&sensor.to_pstr()) {
            let height = Sv::from(c.pstr(1)).to_num();
            return Some((n(4) * n(4) + height * height).sqrt());
        }
    }
    let (x, y) = (n(5), n(6));
    if x != 0.0 && y != 0.0 {
        // validate by checking aspect ratio because FocalPlaneX/YSize is not reliable
        let aspect = x / y;
        if (aspect - 1.3333).abs() < 0.1 || (aspect - 1.5).abs() < 0.1 {
            return Some((x * x + y * y).sqrt()).filter(|d| *d != 0.0);
        }
    }
    None
}

/// Diagonal from the resolution of the focal plane and the size of the image.
fn focal_plane_diagonal(unit: &Sv, v: &[Sv]) -> Option<f64> {
    let nonzero = |i: usize| Some(arg(v, i).to_num()).filter(|n| *n != 0.0 && n.is_finite());
    // get number of mm in units (assume inches unless otherwise specified)
    // (the unit may have been converted to a string)
    let unit = if arg(v, 7).truthy() { arg(v, 7) } else { unit };
    let mm = match &unit.to_pstr()[..] {
        b"3" | b"cm" => 10.0,
        b"4" | b"mm" => 1.0,
        b"5" | b"um" => 0.001,
        _ => 25.4,
    };
    let x_res = nonzero(8)?;
    let y_res = if arg(v, 9).truthy() { nonzero(9)? } else { x_res };
    // take the first image size with a reasonable aspect ratio
    let (w, h) = v.get(10..)?.as_chunks().0.iter().map(|[w, h]| (w.to_num(), h.to_num())).find(|&(w, h)| {
        let aspect = w / h;
        w != 0.0 && h != 0.0 && aspect > 0.5 && aspect < 2.0
    })?;
    // calculate focal plane size in mm
    let w = w * (mm / x_res);
    let h = h * (mm / y_res);
    let diag = (w * w + h * h).sqrt();
    // make sure size is reasonable
    Some(diag).filter(|d| *d > 1.0 && *d < 100.0)
}

/// `PrintFraction($val)`: exposure compensation as a number or fraction with sign.
///
/// @perl Image::ExifTool::Exif::PrintFraction
pub fn print_fraction(val: &Sv) -> Sv {
    if val.is_undef() {
        return Sv::Undef;
    }
    let v = number(val, "multiplication (*)") * 1.00001; // avoid round-off errors
    if v == 0.0 {
        return "0".into();
    }
    if v.trunc() / v > 0.999 {
        return psprintf!("%+d", v.trunc()).into();
    }
    for n in [2.0, 3.0] {
        if (v * n).trunc() / (v * n) > 0.999 {
            return psprintf!(&format!("%+d/{n}"), (v * n).trunc()).into();
        }
    }
    psprintf!("%+.3g", v).into()
}

/// `ConvertFraction($val)`: number from a fraction ("inf" or "undef" if the denominator
/// is zero).
///
/// @perl Image::ExifTool::Exif::ConvertFraction
pub fn convert_fraction(val: &Sv) -> Sv {
    if val.is_undef() {
        num::warn_undef_var("$val", "pattern match (m//)");
        return Sv::Undef;
    }
    let text = val.to_pstr();
    let Some(c) = rx!(r"([-+]?\d+)/(\d+)").captures(&text) else { return val.clone() };
    let (n, d) = (Sv::from(c.pstr(1)), Sv::from(c.pstr(2)));
    if d.truthy() {
        divide(&n, &d) // (this fails for "1/00")
    } else if n.truthy() {
        "inf".into()
    } else {
        "undef".into()
    }
}

/// `PrintExposureTime($secs)`: exposure time as a fraction if it is short.
///
/// @perl Image::ExifTool::Exif::PrintExposureTime
pub fn print_exposure_time(secs: &Sv) -> Sv {
    let mut secs = secs.clone();
    if !is_float(&mut secs) {
        return secs;
    }
    let s = secs.to_num();
    if s < 0.25001 && s > 0.0 {
        return psprintf!("1/%d", (0.5 + 1.0 / s).trunc()).into();
    }
    let v = psprintf!("%.1f", s);
    v.strip_suffix(b".0").map(Sv::from).unwrap_or(v.into())
}

/// `PrintFNumber($val)`: rounded to one decimal place, or two for values below 1.
///
/// @perl Image::ExifTool::Exif::PrintFNumber
pub fn print_f_number(val: &Sv) -> Sv {
    let mut val = val.clone();
    if is_float(&mut val) && val.to_num() > 0.0 {
        let n = val.to_num();
        return psprintf!(if n < 1.0 { "%.2f" } else { "%.1f" }, n).into();
    }
    val
}

/// `PrintParameter($val, $inv)`: number with a sign.
///
/// @perl Image::ExifTool::Exif::PrintParameter
pub fn print_parameter(val: &Sv, inverse: bool) -> Sv {
    if inverse {
        return val.clone();
    }
    let n = number(val, "numeric gt (>)");
    if n <= 0.0 || n.is_nan() {
        return val.clone();
    }
    if n > f64::from(0xfff0) {
        // a negative value in disguise?
        return num::sub(val, &Sv::Int(0x10000));
    }
    [b"+", &val.to_pstr()[..]].concat().into()
}

/// `ConvertParameter($val)`: standard EXIF value for contrast, saturation etc.: 0 for
/// "Normal" or zero, 1 for "Soft", "Low" or a negative number, 2 for "Hard", "High" or a
/// positive number.
///
/// @perl Image::ExifTool::Exif::ConvertParameter
pub fn convert_parameter(val: &Sv) -> Sv {
    let mut val = val.clone();
    let float = is_float(&mut val);
    let text = val.to_pstr();
    let n = val.to_num();
    if rx!(r"\bn"; "i").is_match(&text) || (float && n == 0.0) {
        Sv::Int(0)
    } else if rx!(r"\b(s|l)"; "i").is_match(&text) || (float && n < 0.0) {
        Sv::Int(1)
    } else if rx!(r"\bh"; "i").is_match(&text) || float {
        Sv::Int(2)
    } else {
        Sv::Undef
    }
}

/// Position of the R, G, G and B levels in the values for `RedBlueBalance`:
/// WB_RGGBLevels, RGBG, RBGG, GRBG, GRGB, GBRG, RGB, GRB and RB (green is 256).
const RGGB_LOOKUP: [[usize; 4]; 9] = [
    [0, 1, 2, 3],
    [0, 1, 3, 2],
    [0, 2, 3, 1],
    [1, 0, 3, 2],
    [1, 0, 2, 3],
    [2, 3, 0, 1],
    [0, 1, 1, 2],
    [1, 0, 0, 2],
    [0, 256, 256, 1],
];

/// `RedBlueBalance($blue, @levels)`: ratio of the red (or blue) level to green. `a` has
/// the levels in the different orders of [`RGGB_LOOKUP`], followed by the red (or blue)
/// and the green level.
///
/// @perl Image::ExifTool::Exif::RedBlueBalance
pub fn red_blue_balance(blue: bool, a: &[Sv]) -> Sv {
    for (lookup, levels) in RGGB_LOOKUP.iter().zip(a) {
        if !levels.truthy() {
            continue;
        }
        let levels: Vec<Sv> = split_words(&levels.to_pstr()).into_iter().map(Sv::from).collect();
        if levels.len() < 2 {
            continue;
        }
        let level = |i: usize, op: &str| number(arg(&levels, i), op);
        let index = lookup[if blue { 3 } else { 0 }];
        if lookup[1] == 256 {
            let color = level(index, "numeric lt (<)");
            // some Nikon cameras use a scaling factor of 1 (E5700)
            return Sv::from(color / if color < 4.0 { 1.0 } else { 256.0 });
        }
        if levels.len() < 3 {
            continue;
        }
        let green2 = level(lookup[2], "addition (+)");
        let green = (level(lookup[1], "addition (+)") + green2) / 2.0;
        if green != 0.0 {
            return Sv::from(level(index, "division (/)") / green);
        }
    }
    let (color, green) = (arg(a, 9), arg(a, 10));
    if color.truthy() && green.truthy() { divide(color, green) } else { Sv::Undef }
}

// ---- text and binary values -------------------------------------------------------

/// `ConvertExifText($self, $val, $asciiFlex, $tag)`: convert text with an 8-byte
/// character code to the current character set, without trailing spaces. With
/// `ascii_flex`, the `CharsetEXIF` option applies to ASCII text. The name of the tag is
/// used in the warning for an unknown character code, and with `ascii_flex` also in the
/// others.
///
/// @perl Image::ExifTool::Exif::ConvertExifText
pub fn convert_exif_text(et: &mut ExifTool, val: &PStr, ascii_flex: bool, tag: Option<&str>) -> PStr {
    let (Some(id), Some(rest)) = (val.get(..8), val.get(8..)) else { return val.clone() };
    let mut text = PStr::from(rest);
    let mut kind = "";
    let for_tag = |s: &str| tag.filter(|_| ascii_flex).map_or(String::new(), |t| format!("{s}{t}"));

    et.delete("WrongByteOrder");
    let validate = et.options.validate.truthy();
    if validate {
        if let Some(c) = rx!(r"^(ASCII|UNICODE|JIS)?\0* \0*$").captures(id) {
            let name = if c.get(1).is_some() { c.text(1) } else { "Undefined".into() };
            et.warn(format!("{name} text header{} has spaces instead of nulls", for_tag(" for ")));
        }
    }
    // allow spaces instead of nulls in the ID codes because it is fairly common for
    // camera manufacturers to get this wrong
    // (also handle Canon ZoomBrowser EX 4.5 null followed by 7 bytes of garbage)
    if rx!(r"^(ASCII)?(\0|[\0 ]+$)").is_match(id) {
        // truncate at null terminator (shouldn't have a null based on the
        // EXIF spec, but it seems that few people actually read the spec)
        if let Some(i) = text.iter().position(|&b| b == 0) {
            text = text.slice(..i);
        }
        // allow ASCII text to contain any other specified encoding
        if ascii_flex && et.options.charset_exif.truthy() {
            let charset = et.options.charset_exif.to_text();
            text = et.decode(&text, &charset);
        }
    // by the EXIF spec, the following string should be "UNICODE\0", but
    // apparently Kodak sometimes uses "Unicode\0" in the APP3 "Meta" information.
    // However, unfortunately Ricoh uses "Unicode\0" in the RR30 EXIF UserComment
    // when the text is actually ASCII, so only recognize uppercase "UNICODE\0".
    } else if rx!(r"^(UNICODE)[\0 ]$").is_match(id) {
        kind = "UNICODE";
        // MicrosoftPhoto writes as little-endian even in big-endian EXIF,
        // so we must guess at the true byte ordering
        text = et.decode_order(&text, "UTF16", TextOrder::Unknown);
    } else if rx!(r"^(JIS)[\0 ]{5}$").is_match(id) {
        kind = "JIS";
        text = et.decode_order(&text, "JIS", TextOrder::Unknown);
    } else {
        et.warn(format!("Invalid EXIF text encoding{}", tag.map_or(String::new(), |t| format!(" for {t}"))));
        text = val.clone();
    }
    if validate && et.flag("WrongByteOrder") {
        let kind = if kind.is_empty() { String::new() } else { format!(" {kind}") };
        et.warn(format!("Wrong byte order for EXIF{}{kind} text", for_tag(" ")));
    }
    // trim trailing blanks
    match rx!(r" +$").replace(&text, |_| PStr::EMPTY) {
        Some(t) => t,
        None => text,
    }
}

/// Print conversion for SpatialFrequencyResponse: "NAME=V,V,V; NAME=V,V,V".
///
/// @perl Image::ExifTool::Exif::PrintSFR
pub fn print_sfr(val: &Sv) -> Sv {
    let d = val.to_pstr();
    if d.len() <= 4 {
        return val.clone();
    }
    let (n, m) = (get16u(&d, 0), get16u(&d, 2));
    let names: Vec<&[u8]> = d[4..].splitn(n as usize + 1, |&b| b == 0).collect();
    let pos = d.len() as i64 - 8 * n * m;
    if names.len() as i64 != n + 1 || pos < 4 {
        return val.clone();
    }
    let columns: Vec<Vec<u8>> = (0..n)
        .zip(names)
        .map(|(i, name)| {
            let rows: Vec<PStr> = (0..m).map(|j| get_rational64u(&d, pos + 8 * (i + j * n)).to_pstr()).collect();
            [name, b"=", &rows.join(&b","[..])].concat()
        })
        .collect();
    columns.join(&b"; "[..]).into()
}

/// `DecodeCFAPattern($self, $val)`: numbers of a raw CFAPattern value.
///
/// @perl Image::ExifTool::Exif::DecodeCFAPattern
pub fn decode_cfa_pattern(et: &mut ExifTool, val: &PStr) -> PStr {
    let mut val = val.clone();
    // some panasonic cameras (SV-AS3, SV-AS30) write this in ascii (very odd)
    if rx!(r"^[0-6]+$").is_match(&val) {
        et.warn_minor("Incorrectly formatted CFAPattern", 1);
        val = val.iter().map(|&b| if b.is_ascii_digit() { b - b'0' } else { b }).collect::<Vec<u8>>().into();
    }
    if val.len() < 4 {
        return val;
    }
    let (mut x, mut y) = (get16u(&val, 0), get16u(&val, 2));
    let count = val.len() as i64 - 4;
    if x * y > count {
        // try swapping byte order (I have seen this order different than in EXIF)
        // (can't technically be wrong because the order isn't well defined by the EXIF spec)
        let swap = |n: i64| (n & 0xff) << 8 | n >> 8;
        if count < swap(x) * swap(y) {
            et.warn_minor("Invalid CFAPattern", 1);
        } else {
            (x, y) = (swap(x), swap(y));
        }
    }
    let mut out = format!("{x} {y}");
    for b in &val[4..] {
        out.push_str(&format!(" {b}"));
    }
    out.into()
}

/// `PrintCFAPattern($val)`: `[Red,Green][Green,Blue]`
///
/// @perl Image::ExifTool::Exif::PrintCFAPattern
pub fn print_cfa_pattern(val: &Sv) -> Sv {
    const COLORS: [&str; 7] = ["Red", "Green", "Blue", "Cyan", "Magenta", "Yellow", "White"];
    let a: Vec<Sv> = split_words(&val.to_pstr()).into_iter().map(Sv::from).collect();
    let [rows, cols, pattern @ ..] = &a[..] else { return "<truncated data>".into() };
    if !rows.truthy() || !cols.truthy() {
        return "<zero pattern size>".into();
    }
    let cols = num::numify_warn(cols, "multiplication (*)");
    let size = number(rows, "multiplication (*)") * cols.to_num();
    if size > pattern.len() as f64 {
        return "<invalid pattern size>".into();
    }
    let mut out = String::from("[");
    for i in 0.. {
        out.push_str(match pattern.get(i) {
            Some(v) => list_item(&COLORS, num::numify_warn(v, "array element").to_int()).unwrap_or("Unknown"),
            None => {
                warn(format!("Use of uninitialized value $a[{}] in array element\n", i + 2));
                COLORS[0]
            }
        });
        let next = i as i64 + 1;
        if next as f64 >= size || size.is_nan() {
            break; // (ExifTool never ends if the size is "nan")
        }
        match num::rem(&next.into(), &cols) {
            Some(r) => out.push_str(if r.truthy() { "," } else { "][" }),
            None => return die("Illegal modulus zero".into()),
        }
    }
    (out + "]").into()
}

/// Item of a list by index. Negative numbers count from the end, as in Perl.
fn list_item<T: Copy>(list: &[T], index: i64) -> Option<T> {
    let index = if index < 0 { index + list.len() as i64 } else { index };
    list.get(usize::try_from(index).ok()?).copied()
}

/// `PrintOpcode($val, $inv, $conv)`: names of the opcodes in a DNG opcode list.
///
/// @perl Image::ExifTool::Exif::PrintOpcode
pub fn print_opcode(val: &Sv, inverse: bool, conv: &Sv) -> Sv {
    if inverse {
        return Sv::Undef; // (can't do inverse conversion)
    }
    let d = val.data();
    if d.len() <= 4 {
        return "".into();
    }
    // (always big endian)
    let word = |pos: usize| {
        d.get(pos..pos + 4).and_then(|b| b.try_into().ok()).map_or(0, |b| i64::from(u32::from_be_bytes(b)))
    };
    let mut pos = 4;
    let mut ops: Vec<PStr> = Vec::new();
    for _ in 0..word(0) {
        if pos + 16 > d.len() {
            ops.push("<err>".into());
            break;
        }
        let op = word(pos);
        let name = conv.get(&op.to_string());
        ops.push(if name.truthy() { name.to_pstr() } else { format!("[opcode {op}]").into() });
        pos += 16 + word(pos + 12) as usize;
    }
    ops.join(&b", "[..]).into()
}

// ---- dates -----------------------------------------------------------------------

/// `ExifDate($date)`: date with colons ("2003:10:22"), from any other separators.
///
/// @perl Image::ExifTool::Exif::ExifDate
pub fn exif_date(date: &PStr) -> PStr {
    let date = trim_null(date.clone());
    // separate year:month:day with colons
    // (have seen many other characters, including nulls, used erroneously)
    let new = rx!(r"(\d{4})[^\d]*(\d{2})[^\d]*(\d{2})$")
        .replace(&date, |c| [&c[1], b":", &c[2], b":", &c[3]].concat().into());
    new.unwrap_or(date)
}

/// `ExifTime($time)`: time with colons ("10:30:55"), from "10 30 55" or "103055+0500".
/// Leaves a time zone intact.
///
/// @perl Image::ExifTool::Exif::ExifTime
pub fn exif_time(time: &PStr) -> PStr {
    // use ':' (not ' ') as a separator
    let time: Vec<u8> = time.iter().map(|&b| if b == b' ' { b':' } else { b }).collect();
    let mut time = trim_null(time.into());
    // add separators if they don't exist
    let digits = rx!(r"^(\d{2})(\d{2})(\d{2})");
    if let Some(t) = digits.replace(&time, |c| [&c[1], b":", &c[2], b":", &c[3]].concat().into()) {
        time = t;
    }
    let zone = rx!(r"([+-]\d{2})(\d{2})\s*$"); // to timezone too
    if let Some(t) = zone.replace(&time, |c| [&c[1], b":", &c[2]].concat().into()) {
        time = t;
    }
    time
}

// ---- messages --------------------------------------------------------------------

/// `TagName($tagID, $tagInfo)`: "tag 0xXXXX NAME" for warnings.
///
/// @perl Image::ExifTool::Exif::TagName
pub fn tag_name(id: i64, tag: Option<&TagRef>) -> String {
    match tag {
        Some(t) => format!("tag 0x{id:04x} {}", t.name()),
        None => format!("tag 0x{id:04x}"),
    }
}

/// Class names of an IFD offset in an HTML dump.
pub struct OffsetName {
    /// Name of the offset ("o12").
    pub name: String,
    /// Name with the classes of the IFD it belongs to.
    pub class: String,
    /// Class of this offset only ("Offset_o12").
    pub id: String,
}

/// `NextOffsetName($self, $id)`: names for the next IFD offset in an HTML dump. `class`
/// is the class of the current IFD.
///
/// @perl Image::ExifTool::Exif::NextOffsetName
pub fn next_offset_name(et: &mut ExifTool, class: Option<&str>) -> OffsetName {
    let n = et.get("OffsetNum");
    let n = if n.is_defined() { n.to_int() + 1 } else { 0 };
    et.set("OffsetNum", n);
    let id = format!("Offset_o{n}");
    let class = class.map_or(String::new(), |c| format!("{c} "));
    OffsetName { name: format!("o{n}"), class: class + &id, id }
}

crate::subs! { "Image::ExifTool::Exif" =>
    Process ProcessExif = ifd::process_exif;
    Val IdentifyRawFile = |et, a| {
        identify_raw_file(et, arg(a, 1));
        Sv::Undef
    };
    Mut CalculateLV = |_, a| calculate_lv(a);
    Val CalcScaleFactor35efl = |et, a| calc_scale_factor_35efl(et, a.get(1..).unwrap_or_default());
    Val PrintFraction = |_, a| print_fraction(arg(a, 0));
    Val ConvertFraction = |_, a| convert_fraction(arg(a, 0));
    Val ConvertExifText = |et, a| {
        // (the third argument is 1 for "ascii flex" with the name of the tag in the fourth,
        // or the name itself)
        let flex = arg(a, 2).str_eq("1");
        let tag = if flex { arg(a, 3) } else { arg(a, 2) };
        let tag = tag.truthy().then(|| tag.to_text());
        convert_exif_text(et, &arg(a, 1).to_pstr(), flex, tag.as_deref()).into()
    };
    Val PrintSFR = |_, a| print_sfr(arg(a, 0));
    Val PrintParameter = |_, a| print_parameter(arg(a, 0), arg(a, 1).truthy());
    Val ConvertParameter = |_, a| convert_parameter(arg(a, 0));
    Val RedBlueBalance = |_, a| red_blue_balance(arg(a, 0).truthy(), a.get(1..).unwrap_or_default());
    Val PrintExposureTime = |_, a| print_exposure_time(arg(a, 0));
    Val PrintFNumber = |_, a| print_f_number(arg(a, 0));
    Val DecodeCFAPattern = |et, a| decode_cfa_pattern(et, &arg(a, 1).to_pstr()).into();
    Val PrintCFAPattern = |_, a| print_cfa_pattern(arg(a, 0));
    Val PrintOpcode = |_, a| print_opcode(arg(a, 0), arg(a, 1).truthy(), arg(a, 2));
    Val PrintLensInfo = |_, a| lens::print_lens_info(arg(a, 0));
    List GetLensInfo = |_, a| {
        let info = lens::get_lens_info(&arg(a, 0).to_pstr(), arg(a, 1).truthy());
        info.map_or_else(Vec::new, |i| i.map(Sv::from).into())
    };
    Val MatchLensModel = |_, a| {
        if let Sv::Array(lenses) = arg(a, 0) {
            let mut names: Vec<PStr> = lenses.borrow().iter().map(Sv::to_pstr).collect();
            lens::match_lens_model(&mut names, &arg(a, 1).to_pstr());
            *lenses.borrow_mut() = names.into_iter().map(Sv::from).collect();
        }
        Sv::Undef
    };
    Val TagName = |_, a| {
        let id = tag_name(arg(a, 0).to_int(), None);
        match arg(a, 1).as_hash() {
            Some(tag) => {
                let name = tag.get(&PStr::from("Name")).map(Sv::to_pstr).unwrap_or_default();
                PStr::from([id.as_bytes(), b" ", &name[..]].concat()).into()
            }
            None => id.into(),
        }
    };
    List NextOffsetName = |et, a| {
        let class = arg(a, 1).is_defined().then(|| arg(a, 1).to_text());
        let next = next_offset_name(et, class.as_deref());
        vec![next.name.into(), next.class.into(), next.id.into()]
    };
    Val GenerateTIFF = |_, a| {
        let (Some(entries), Sv::Ref(image)) = (arg(a, 0).as_hash(), arg(a, 1)) else { return Sv::Undef };
        let mut entries: Vec<_> = entries.iter().map(|(k, v)| (Sv::from(k).to_int(), v.clone())).collect();
        entries.sort_by_key(|(id, _)| *id);
        image::generate_tiff(&entries, &image.borrow().to_pstr()).into()
    };
    Val BINARY_DATA_LIMIT = |_, _| Sv::Int(BINARY_DATA_LIMIT);
    Val PrintLensID = |et, a| lens::print_lens_id(et, a.get(1..).unwrap_or_default());
    Val ExifDate = |_, a| exif_date(&arg(a, 0).to_pstr()).into();
    Val ExifTime = |_, a| exif_time(&arg(a, 0).to_pstr()).into();
    List RebuildTIFF = |et, _| match image::rebuild_tiff(et) {
        Some((tiff, g0, g1)) => vec![Sv::bin(tiff), g0.into(), g1.into()],
        None => vec![Sv::Undef; 3],
    };
    Val ExtractImage = |et, a| {
        let tag = arg(a, 3).truthy().then(|| arg(a, 3).to_text());
        image::extract_image(et, arg(a, 1), arg(a, 2), tag.as_deref()).map_or(Sv::Undef, Sv::bin)
    };
}
