// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Kodak.pm`.

use super::exif::ifd::process_exif;
use crate::engine::binary::{byte_order, get32u, read_value, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::num::{self, numify_named, numify_warn, warn_undef_var};
use crate::perl::regex::{split_words, split_words_limit};
use crate::perl::{die, not_a_reference, PStr, Sv};
use crate::rx;
use crate::write::exif::write_exif;

/// Process Kodak accelerometer data.
///
/// @perl Image::ExifTool::Kodak::ProcessPose
fn process_pose(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let len = data.len() as i64;
    if len < 0x14 {
        return 0;
    }
    let count = get32u(&data, 0x10);
    if len < 0x14 + count * 24 {
        return 0;
    }
    et.verbose_dir("Kodak pose", None, Some(len));
    pose_values(et, tags, "AngularVelocity", &data, 0x14, count);

    let pos = 0x14 + count * 24;
    if len < pos + 0x10 {
        return 1;
    }
    let count = get32u(&data, pos + 0x0c);
    if len < pos + 0x10 + count * 24 {
        return 1;
    }
    pose_values(et, tags, "Accelerometer", &data, pos + 0x10, count);
    if !et.options.extract_embedded.truthy() {
        et.warn_minor("Use the ExtractEmbedded option to extract all accelerometer data", 3);
    }
    1
}

/// Extract vectors of 3 rational numbers. Only the first one is extracted by default, the
/// others are in embedded documents.
fn pose_values(et: &mut ExifTool, tags: Table, id: &str, data: &PStr, start: i64, count: i64) {
    let all = et.options.extract_embedded.truthy();
    for i in 0..if all { count } else { count.min(1) } {
        et.doc_num = i.into();
        et.handle_tag(tags, id, read_value(data, start + i * 24, "rational64s", Some(3), None));
    }
    et.doc_num = 0.into();
}

/// Calculate RGB levels from associated tags: 0) KodakIFD:WhiteBalance, 1-4) WB_RGBMul0-3,
/// 5-8) WB_RGBCoeffs0-3, 9) (optional) KodakIFD:ColorTemperature, 10) (optional)
/// Kodak:WB_RGBLevels
///
/// @perl Image::ExifTool::Kodak::CalculateRGBLevels
fn calculate_rgb_levels(a: &[Sv]) -> Sv {
    let arg = |i: usize| a.get(i).unwrap_or(&Sv::Undef);
    if arg(10).truthy() {
        return Sv::Undef; // use existing software levels if they exist
    }
    let balance = arg(0);
    numify_named(balance, "$wbi", "numeric lt (<)");
    let is_undef = balance.is_undef();
    if is_undef {
        warn_undef_var("$wbi", "numeric gt (>)");
        warn_undef_var("$wbi", "addition (+)");
    }
    let balance = balance.to_num();
    if !(0.0..=3.0).contains(&balance) {
        return Sv::Undef;
    }
    let balance = balance as usize;
    let mul = arg(balance + 1);
    if mul.is_undef() {
        let i = balance + 1;
        let name = if i < a.len() { format!("$_[{i}]") } else { "within @_".into() };
        warn_undef_var(&name, "split");
    }
    if is_undef {
        warn_undef_var("$wbi", "addition (+)");
    }
    let mul = split_words_limit(&mul.to_pstr(), 13, false); // (only use the first 12 coeffs)
    let coefs = arg(balance + 5);
    if !matches!(coefs, Sv::Ref(_)) {
        return die(not_a_reference(coefs, "a SCALAR"));
    }
    let coefs = split_words(&coefs.data()); // (binary data)
    let temp = Some(arg(9)).filter(|t| t.truthy()).cloned().unwrap_or(6500.into());
    let temp100 = num::div(&numify_warn(&temp, "division (/)"), &100.into()).unwrap_or_default();
    if mul.len() < 3 || coefs.len() < 12 {
        return Sv::Undef;
    }
    let mut levels = Vec::new();
    for (coefs, mul) in coefs.as_chunks::<4>().0.iter().zip(&mul[..3]) {
        let mut sum = Sv::Int(0);
        for (c, i) in coefs.iter().zip(0..) {
            let factor = num::pow(&temp100, &Sv::Int(i));
            sum = num::add(&sum, &num::mul(&numify_warn(&c.into(), "multiplication (*)"), &factor));
        }
        let mul = numify_warn(&mul.into(), "multiplication (*)");
        let Some(level) = num::div(&2048.into(), &num::mul(&sum, &mul)) else {
            return die("Illegal division by zero".into());
        };
        levels.push(level.to_pstr());
    }
    levels.join(&b' ').into()
}

/// Name of a tag for a key of the textual information.
fn text_tag_name(key: &PStr) -> PStr {
    let mut name = key.clone();
    let joined = rx!(r"([A-Z])\s+([A-Za-z])")
        .replace_all(&name, |m| [&m.pstr(1)[..], b"_", &m.pstr(2).to_ascii_uppercase()].concat().into());
    name = joined.unwrap_or(name);
    let joined = rx!(r"([a-z])\s+([A-Za-z0-9])")
        .replace_all(&name, |m| [&m.pstr(1)[..], &m.pstr(2).to_ascii_uppercase()].concat().into());
    name = joined.unwrap_or(name);
    // delete remaining invalid characters
    let valid = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-';
    let name: Vec<u8> = name.iter().copied().filter(valid).collect();
    if name.is_empty() || name == b"0" { "NoName".into() } else { name.into() }
}

/// Process Kodak textual TextualInfo.
///
/// @perl Image::ExifTool::Kodak::ProcessKodakText
fn process_kodak_text(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    let data = data.substr(start, len);
    // truncate at null if it exists
    let text = data.split(|c| *c == 0).next().unwrap_or_default();
    let mut success = 0;
    let mut other = Vec::new();
    et.verbose_dir("Kodak Text", None, None);
    for line in text.split(|c| *c == b'\n' || *c == b'\r') {
        let Some(m) = rx!(r"(.*?):\s*(.*)").captures(line) else {
            // strip off leading/trailing white space and ignore blank lines
            if let Some(m) = rx!(r"^\s*(\S.*?)\s*$").captures(line) {
                other.push(Sv::from(m.pstr(1)));
            }
            continue;
        };
        let (id, val) = (m.pstr(1), m.pstr(2));
        let tag = if tags.contains(&id) {
            et.get_tag_info(tags, &id)
        } else {
            Some(add_tag_to_table(tags, &id, TagInfo::new(text_tag_name(&id)), false))
        };
        et.handle_tag_with(tags, &id, val, Parms { tag_info: tag, ..Parms::default() });
        success = 1;
    }
    if success == 0 {
        et.warn_minor("Can't parse Kodak TextualInfo data", 1);
    } else if !other.is_empty() {
        if let Some(tag) = et.get_tag_info(tags, "_other_info") {
            et.found_tag(&tag, Sv::list(other));
        }
    }
    success
}

/// Skip the byte order mark at the start of a Kodak IFD and set the byte order. Returns
/// false if it isn't valid.
fn skip_byte_order_mark(dir: &mut DirInfo) -> bool {
    let start = dir.start();
    if !set_byte_order(dir.data().substr(start, 2)) {
        return false;
    }
    dir.dir_len = Some(dir.len() - 2);
    dir.dir_start = Some(start + 2);
    true
}

/// True if the directory of a Kodak IFD is outside of the data.
fn is_missing(dir: &DirInfo) -> bool {
    dir.start() <= 0 || dir.start() + 2 > dir.data_len.unwrap_or(0)
}

/// Process a Kodak IFD (with leading byte order mark).
///
/// @perl Image::ExifTool::Kodak::ProcessKodakIFD
fn process_kodak_ifd(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    if is_missing(dir) {
        return 1;
    }
    let pos = dir.start() + dir.base() + dir.pos();
    if !skip_byte_order_mark(dir) {
        et.warn(format!("Invalid Kodak {} directory", dir.get("Name").to_text()));
        return 1;
    }
    if et.is_dump() {
        et.hdump(pos, 2, "Byte Order Mark", None, 0, None);
    }
    process_exif(et, dir, tags)
}

/// Write a Kodak IFD (with leading byte order mark). Returns the new data, which may be
/// empty, or `None` if there is an error.
///
/// @perl Image::ExifTool::Kodak::WriteKodakIFD
fn write_kodak_ifd(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    if is_missing(dir) || !skip_byte_order_mark(dir) {
        return Some(PStr::EMPTY);
    }
    let data = write_exif(et, dir, tags)?;
    if data.is_empty() {
        return Some(data);
    }
    let mut data = data.into_vec();
    // apply one-time fixup for length of byte order mark
    if let Some(fixup) = dir.fixup.take() {
        fixup.add_shift(2);
        fixup.apply(&mut data);
    }
    data.splice(0..0, byte_order().name().bytes());
    Some(data.into())
}

crate::subs! { "Image::ExifTool::Kodak" =>
    Process ProcessPose = process_pose;
    Val CalculateRGBLevels = |_, a| calculate_rgb_levels(a);
    Process ProcessKodakText = process_kodak_text;
    Process ProcessKodakIFD = process_kodak_ifd;
    Write WriteKodakIFD = write_kodak_ifd;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_levels() {
        let coefs = "1.2 0.0031 -0.0000041 0.0000000021 0.9 0.0021 0.0000042 0.0000000011 1.8 -0.0012 0.0000031 0.0000000031";
        let mut args = vec![Sv::Undef; 11];
        args[0] = 1.into();
        args[2] = "1.25 1 0.77 5".into();
        args[6] = Sv::bin(coefs);
        assert_eq!(calculate_rgb_levels(&args).to_text(), "1183.17025881588 1942.06595824485 1532.15359939446");
        args[9] = 5123.into();
        assert_eq!(calculate_rgb_levels(&args).to_text(), "1215.12842295902 2010.29914464081 1522.39458773484");
        args[2] = "1 1".into();
        assert!(calculate_rgb_levels(&args).is_undef());
        args[0] = 4.into();
        assert!(calculate_rgb_levels(&args).is_undef());
    }
}
