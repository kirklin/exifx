// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Sony.pm`.

use super::exif::ifd::process_exif;
use super::exif::lens::get_lens_info;
use super::minolta_raw::{process_mrw, write_mrw};
use crate::data::Node;
use crate::engine::binary::{
    byte_order, get16u, get32u, get8u, put32, set16, set32, set_byte_order, toggle_byte_order,
};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::table::{add_tag_to_table, define_table, get_tag_table, table, Table};
use crate::engine::tag::{SubDir, TagInfo};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::pack::pack;
use crate::perl::regex::split_words;
use crate::perl::{num, pstr, Hv, PStr, Regex, Sv};
use crate::write::exif::{validate_ifd, write_exif};
use crate::write::fixup::Fixup;
use crate::write::image_data::BlockRef;
use crate::{groups, pdata, rx};
use std::cmp::Ordering;

/// Start of the HiddenData block.
const HIDDEN_DATA: &[u8] = b"\x55\x26\x11\x05\0";

// ---- value conversions ----------------------------------------------------------

/// `ConvMeter1($val)`, `ConvMeter2($val)`: the values of `n` metering records, which
/// consist of an int16u and two int32u.
///
/// @perl Image::ExifTool::Sony::ConvMeter1, Image::ExifTool::Sony::ConvMeter2
fn conv_meter(val: &Sv, n: usize) -> Sv {
    let data = val.to_pstr();
    if data.len() != n * 10 {
        return invalid_length(val);
    }
    let int = |b: &[u8]| b.iter().rev().fold(0u32, |v, &b| v << 8 | u32::from(b)).to_string();
    let vals: Vec<String> =
        data.chunks(10).flat_map(|r| [int(&r[..2]), int(&r[2..6]), int(&r[6..])]).collect();
    vals.join(" ").into()
}

/// The value of a tag that hasn't the expected length is shown as binary data.
fn invalid_length(val: &Sv) -> Sv {
    if val.is_undef() {
        num::warn_undef_var("$val", "numeric eq (==)");
    }
    Sv::new_ref(val.clone())
}

/// `ConvLensSpec($val)`: unpack a lens specification to a format compatible with
/// LensInfo, with extra flag bytes at start and end.
///
/// @perl Image::ExifTool::Sony::ConvLensSpec
fn conv_lens_spec(val: &Sv) -> Sv {
    let data = val.to_pstr();
    let &[f1, s1, s2, l1, l2, sa, la, f2] = &data[..] else { return invalid_length(val) };
    // remove leading zeros from focal lengths
    let focal = |a: u8, b: u8| num::numify_warn(&format!("{a:02x}{b:02x}").into(), "addition (+)").to_text();
    // convert the first hex digit to decimal (ie. "b0" = f11), and divide f-numbers by 10
    let aperture = |a: u8| {
        let hex = format!("{a:02x}");
        let dec = match hex.char_indices().find(|(_, c)| c.is_ascii_alphabetic()) {
            Some((i, c)) => format!("{}{}{}", &hex[..i], c.to_digit(16).unwrap_or(0), &hex[i + 1..]),
            None => hex,
        };
        Sv::Num(num::numify_warn(&dec.into(), "division (/)").to_num() / 10.0).to_text()
    };
    format!("{f1:02x} {} {} {} {} {f2:02x}", focal(s1, s2), focal(l1, l2), aperture(sa), aperture(la)).into()
}

/// @perl Image::ExifTool::Sony::ConvInvLensSpec
fn conv_inv_lens_spec(val: &Sv) -> Sv {
    if val.is_undef() {
        num::warn_undef_var("$val", "split");
    }
    let words = split_words(&val.to_pstr());
    let Ok(mut words) = <[PStr; 6]>::try_from(words) else { return val.clone() };
    for aperture in &mut words[3..5] {
        // f-numbers are multiplied by 10
        let tenths = num::numify_warn(&Sv::from(&*aperture), "multiplication (*)");
        let tenths = num::mul(&tenths, &Sv::Int(10)).to_pstr();
        *aperture = match &tenths[..] {
            [d1 @ b'0'..=b'9', d2 @ b'0'..=b'9', b'0'] => format!("{:x}0", (d1 - b'0') * 10 + (d2 - b'0')).into(),
            _ => tenths,
        };
    }
    pack("CnnCCC", &words.map(|n| num::hex(&n))).into()
}

/// A group of lens features in the order they are added to the LensSpec string:
/// mask, names by bits, and whether the name is a prefix. (The high byte of the bits
/// represents byte 0 of LensSpec, the low byte is byte 7.)
struct Feature {
    mask: i64,
    names: Node,
    prefix: bool,
}

fn lens_features() -> impl Iterator<Item = Feature> {
    pdata!("@Sony.pm/lensFeatures").items().filter_map(|f| {
        Some(Feature {
            mask: f.at(0)?.to_int(),
            names: f.at(1)?,
            prefix: f.at(2).is_some_and(|p| p.to_int() != 0),
        })
    })
}

/// `PrintLensSpec($val)`: lens specification such as "DT 18-55mm F3.5-5.6 SAM".
///
/// References: <http://equational.org/importphotos/alphalensinfo.html>,
/// <http://www.dyxum.com/dforum/the-lens-information-different-from-lensid_topic37682.html>
///
/// @perl Image::ExifTool::Sony::PrintLensSpec
fn print_lens_spec(val: &Sv) -> Sv {
    let warn_undef = |op: &str| {
        if val.is_undef() {
            num::warn_undef_var("$val", op);
        }
    };
    warn_undef("split");
    // 0=flags1, 1=short focal, 2=long focal, 3=max aperture at short focal,
    // 4=max aperture at long focal, 5=flags2
    let a = split_words(&val.to_pstr());
    let found = match &a[..] {
        [f1, f2] => Some((f1, f2, Vec::new())), // LensSpecFeatures patch
        [f1, sf, lf, sa, la, f2, ..] => lens_range(sf, lf, sa, la).map(|range| (f1, f2, range)),
        _ => None,
    };
    let Some((f1, f2, mut spec)) = found else {
        warn_undef("concatenation (.) or string");
        return [b"Unknown (", &val.to_pstr()[..], b")"].concat().into();
    };
    let flags = num::hex(&[&f1[..], f2].concat()).to_int();
    for f in lens_features() {
        let bits = f.mask & flags;
        let name = f.names.lookup_int(bits);
        if bits == 0 && name.is_none() {
            continue;
        }
        // add feature name as a prefix or suffix to the LensSpec
        let name = name.map_or_else(|| format!("Unknown({bits:04x})"), |n| n.text().to_string()).into_bytes();
        spec = match (spec.is_empty(), f.prefix) {
            (true, _) => name,
            (_, true) => [name, spec].join(&b' '),
            (_, false) => [spec, name].join(&b' '),
        };
    }
    spec.into()
}

/// Focal lengths and apertures of a lens in the style of LensInfo ("18-55mm F3.5-5.6"), or `None` if
/// they aren't valid.
fn lens_range(sf: &PStr, lf: &PStr, sa: &PStr, la: &PStr) -> Option<Vec<u8>> {
    let is_zero = |n: &Sv| n.num_eq(&Sv::Int(0));
    // (each value is only used if the ones before are valid, which matters for the warnings)
    let nonzero = |s: &PStr| Some(num::numify_warn(&s.into(), "numeric ne (!=)")).filter(|n| !is_zero(n));
    let upper = |s: &PStr, lower: &Sv| {
        let n = num::numify_warn(&s.into(), "numeric eq (==)");
        let is_valid = is_zero(&n) || num::cmp(&n, lower).is_some_and(Ordering::is_ge);
        is_valid.then_some(n)
    };
    // crude validation of focal length and aperture values
    let (short, wide) = (nonzero(sf)?, nonzero(sa)?);
    let (long, tele) = (upper(lf, &short)?, upper(la, &wide)?);
    // use focal and aperture range if this is a zoom lens
    let range = |a: &PStr, x: &Sv, b: &PStr, y: &Sv| match x.num_eq(y) || is_zero(y) {
        true => a.to_vec(),
        false => [&a[..], b].join(&b'-'),
    };
    // heart of LensSpec is a LensInfo string
    Some([range(sf, &short, lf, &long), range(sa, &wide, la, &tele)].join(&b"mm F"[..]))
}

/// Inverse of [`print_lens_spec`]. With `features`, the focal length and aperture are
/// ignored.
///
/// @perl Image::ExifTool::Sony::PrintInvLensSpec
fn print_inv_lens_spec(val: &Sv, features: bool) -> Sv {
    let is_undef = val.is_undef();
    let warn_undef = |name: &str| {
        if is_undef {
            num::warn_undef_var(name, "pattern match (m//)");
        }
    };
    warn_undef("$val");
    let val = val.to_pstr();
    if let Some(m) = rx!(r"Unknown \((.*)\)"; "i").captures(&val) {
        return m.pstr(1).into();
    }
    warn_undef("$lens");
    let info = get_lens_info(&val, false);
    let lens = if features {
        String::new()
    } else if let Some([sf, lf, sa, la]) = info.filter(|i| Sv::from(&i[0]).truthy()) {
        // fixed focal length and aperture have zero for 2nd number
        let or_zero = |a: PStr, b: &PStr| if Sv::from(&a).num_eq(&Sv::from(b)) { PStr::from("0") } else { a };
        format!(" {sf} {} {sa} {}", or_zero(lf, &sf), or_zero(la, &sa))
    } else {
        return Sv::Undef;
    };
    let mut flags = 0;
    for f in lens_features() {
        for (bits, name) in f.names.iter() {
            // set corresponding flag bits for each feature name found
            warn_undef("$val");
            let re = format!(r"\b{}\b", name.text());
            if Regex::cached(re.as_bytes(), "i").is_ok_and(|r| r.is_match(&val)) {
                flags |= Sv::from(bits).to_int();
            }
        }
    }
    format!("{:02x}{lens} {:02x}", flags >> 8, flags & 0xff).into()
}

// ---- encryption -------------------------------------------------------------------

/// `Decrypt($dataPt, $start, $len, $key)`: decrypt or encrypt data in place (ref 1).
/// The length should be a multiple of 4. (A word that is cut at the end of the data is dropped,
/// and words that are missing are taken as zero.)
///
/// @perl Image::ExifTool::Sony::Decrypt
pub fn decrypt(data: &mut Vec<u8>, start: i64, len: i64, key: i64) {
    let (Ok(start), Ok(len)) = (usize::try_from(start), usize::try_from(len)) else { return };
    if start > data.len() {
        return;
    }
    let mut pad = [0u32; 0x80];
    let mut key = key as u32;
    for p in &mut pad[..4] {
        // (a linear congruential generator, computed with 16-bit words in the original)
        key = key.wrapping_mul(0x02e9_0edd).wrapping_add(1);
        *p = key;
    }
    pad[3] = pad[3] << 1 | (pad[0] ^ pad[2]) >> 31;
    for i in 4..0x7f {
        pad[i] = (pad[i - 4] ^ pad[i - 2]) << 1 | (pad[i - 3] ^ pad[i - 1]) >> 31;
    }
    let end = start + len / 4 * 4;
    if data.len() < end {
        data.truncate(data.len() - (data.len() - start) % 4);
        data.resize(end, 0);
    }
    for (j, word) in data[start..end].as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let i = 0x7f + j;
        pad[i & 0x7f] = pad[(i + 1) & 0x7f] ^ pad[(i + 65) & 0x7f];
        for (b, k) in word.iter_mut().zip(pad[i & 0x7f].to_be_bytes()) {
            *b ^= k;
        }
    }
}

/// `Decipher($dataPt, $encipher)`: decipher or encipher the data of tags 0x2010,
/// 0x900b, 0x9050 and 0x940x (ref PH).
///
/// This is a simple substitution cipher: c = b * b * b % 249, where c is the enciphered
/// byte. (Bytes with values 249-255 are not translated, and 0-1, 82-84, 165-167 and 248
/// have the same enciphered value.)
///
/// @perl Image::ExifTool::Sony::Decipher
pub fn decipher(data: &[u8], encipher: bool) -> PStr {
    let mut map: [u8; 256] = std::array::from_fn(|i| i as u8);
    for b in 2..=247u32 {
        let c = b * b * b % 249;
        if encipher {
            map[b as usize] = c as u8;
        } else {
            map[c as usize] = b as u8;
        }
    }
    data.iter().map(|&b| map[usize::from(b)]).collect::<Vec<u8>>().into()
}

// ---- reading ---------------------------------------------------------------------

/// `ReadHiddenData($et, $hdOff, $hdLen)`: read HiddenData from the trailer of a JPEG
/// file. The offset is changed if it was incorrect.
///
/// @perl Image::ExifTool::Sony::ReadHiddenData
pub fn read_hidden_data(et: &mut ExifTool, offset: &mut i64, len: i64) -> Option<PStr> {
    let raf = et.raf.clone()?;
    let read = |pos: i64| if raf.seek(pos, 0) { raf.read_exact(len) } else { None };
    if let Some(d) = read(*offset).filter(|d| d.starts_with(HIDDEN_DATA)) {
        return Some(d);
    }
    // search the first 4096 bytes of the trailer to find the HiddenData
    let start = et.int("TrailerStart");
    let found = (start != 0 && raf.seek(start, 0))
        .then(|| raf.read(4096).windows(HIDDEN_DATA.len()).position(|w| w == HIDDEN_DATA))
        .flatten()
        .and_then(|i| Some((start + i as i64, read(start + i as i64)?)));
    let Some((pos, data)) = found else {
        et.warn_minor("Error reading HiddenData", 1);
        return None;
    };
    *offset = pos; // return fixed offset
    if et.options.validate.truthy() || et.flag("IsWriting") {
        et.warn_minor("Fixed incorrect HiddenDataOffset", 1);
    }
    Some(data)
}

/// Process "SONY PIC\0" maker notes (DSC-H200/J10/W370/W510, MHS-TS20, ref PH)
///
/// @perl Image::ExifTool::Sony::ProcessSonyPIC
fn process_sony_pic(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64 - start);
    let text = data.substr(start, len);

    // H200 panorama images have an IFD at offset 12 (non-panoramas have 0's here)
    // - assume other images could too, but do a bit of validation to check
    // - MHS-TS20 images have some other data here
    if len >= 26 {
        let mut count = get16u(&data, start + 12);
        if count > 256 {
            toggle_byte_order();
            count = get16u(&data, start + 12);
        }
        let format = get16u(&data, start + 16);
        if (1..256).contains(&count) && (1..=10).contains(&format) {
            dir.dir_start = Some(start + 12);
            dir.dir_len = Some(len - 12);
            process_exif(et, dir, table("Sony::Main"));
        }
    }
    // Do a brute force search for text data:
    // For the DSC-J10/W370/W510 the first text block is at offset 0x1ec and
    // starts with "BarCode:".  For the H200 it is at 0x1f0 and starts with "BC:".
    // For the TS20 it is at 0x5b and starts with "V400 AELOG\nbarcode:".
    // The second text block starts with "AFLOG" (Auto-Focus log) and is at
    // 0x600 for all models, except for the TS20 it is at 0x45b.
    let blocks = rx!(r"(\w[\x09\x0a\x0d\x20-\x7e]+)"; "s").captures_iter(&text);
    for (i, m) in blocks.filter(|m| m[1].len() > 32).enumerate() {
        let val = m.pstr(1);
        let name = format!("TextInfo{}", i + 1);
        if !tags.contains(&name[..]) {
            let info = TagInfo::new(&name);
            info.set_binary(1);
            add_tag_to_table(tags, &name[..], info, false);
        }
        et.handle_tag(tags, &name[..], &val);
        // extract interesting tags separately (might want to speed this up)
        let mut ids: Vec<PStr> = tags.keys().iter().map(|k| k.to_pstr()).filter(|k| k.ends_with(b":")).collect();
        // ('barcode:' and 'BarCode:' are equal in the original, so their order is random there)
        ids.sort_by_key(|k| (k.to_ascii_lowercase(), std::cmp::Reverse(k.clone())));
        for id in ids {
            let re = [br"\b", &id[..], br"\s*([^\s;,:]+)"].concat();
            if let Some(v) = Regex::cached(&re, "").ok().and_then(|r| Some(r.captures(&val)?.pstr(1))) {
                et.handle_tag(tags, id, v);
            }
        }
    }
    1
}

/// Blocks of MoreInfo data (tag 0x0020, count 20480).
struct MoreInfo {
    /// Tag ID, offset and size of each block. (The size may be negative.)
    blocks: Vec<(i64, i64, i64)>,
    start: i64,
    len: i64,
}

/// Read the index of the MoreInfo data. `None` if it isn't valid.
fn more_info_index(et: &mut ExifTool, dir: &DirInfo, writing: bool) -> Option<MoreInfo> {
    let data = dir.data();
    let start = dir.start();
    let dir_len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64);
    if dir_len < 4 {
        return None;
    }
    let n = get16u(&data, start); // number of entries
    let mut len = get16u(&data, start + 2); // total data length
    if dir_len < 4 + n * 4 {
        et.warn_minor("Truncated MoreInfo data", 1);
        return None;
    }
    if n > 50 {
        et.warn_minor("Possibly corrupted MoreInfo data", 1);
        return None;
    }
    if !writing {
        et.verbose_dir("MoreInfo", Some(n), Some(len));
    }
    if len > dir_len {
        et.warn_minor("MoreInfo data length too large", 1);
        len = dir_len;
    }
    // loop through the MoreInfo index section to get the block offsets and tag ID's
    // (in case they are out of order, even though this may never happen)
    let mut index = Vec::new();
    for i in 0..n {
        let entry = start + 4 + i * 4;
        let offset = get16u(&data, entry + 2);
        index.push((get16u(&data, entry), offset));
        if offset > len && offset <= dir_len {
            et.warn_minor("MoreInfo data length too small", 1);
            len = dir_len;
        }
    }
    let mut sorted: Vec<i64> = index.iter().map(|x| x.1).collect();
    sorted.sort_unstable();
    sorted.push(0xffff); // (simplifies logic below)
    let size = |offset: i64| {
        // note that block size will be negative for blocks with starting
        // offsets greater than the length, but we will ignore these below
        // (if there are 2 blocks with the same starting offset, we can't know which
        //  block is actually non-zero size, so the reasonable thing to do is
        //  assume that both have a size of zero)
        let i = sorted.partition_point(|&o| o < offset);
        let next = sorted.get(i + 1).copied().unwrap_or(0xffff);
        (next - offset).min(len - offset)
    };
    let blocks = index.iter().map(|&(id, offset)| (id, offset, size(offset))).collect();
    Some(MoreInfo { blocks, start, len: dir_len })
}

/// @perl Image::ExifTool::Sony::ProcessMoreInfo
fn process_more_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let Some(info) = more_info_index(et, dir, false) else { return 0 };
    let data = dir.data();
    let unknown = et.unknown();
    for (i, &(id, offset, size)) in info.blocks.iter().enumerate() {
        if offset > info.len {
            continue; // ignore bad offsets
        }
        // generate binary tables for unknown tags if -U option used
        if !tags.contains(id) && unknown > 1 {
            let name = format!("MoreInfo{id:04x}");
            let full = format!("Image::ExifTool::Sony::{name}");
            let t = define_table(&full);
            t.set("PROCESS_PROC", "Image::ExifTool::ProcessBinaryData");
            t.set("FIRST_ENTRY", 0);
            t.set("GROUPS", groups!(0 => "MakerNotes", 2 => "Image").to_sv());
            let tag = TagInfo::new(name);
            tag.set_sub_dir(Some(SubDir::table(full)));
            add_tag_to_table(tags, id, tag, false);
        }
        let p = Parms { index: Some(i as i64), data_pos: dir.data_pos, ..Parms::at(&data, info.start + offset, size) };
        et.handle_tag_with(tags, id, Sv::Undef, p);
    }
    1
}

/// Read a PMP file of the Sony DSC-F1.
///
/// @perl Image::ExifTool::Sony::ProcessPMP
pub fn process_pmp(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(data) = raf.read_exact(128) else { return 0 };
    // validate header length (124 bytes)
    if data.substr(8, 4) != b"\0\0\0\x7c" || data.substr(124, 4) != b"\xff\xd8\xff\xdb" {
        return 0;
    }
    et.set_file_type();
    set_byte_order("MM");
    et.found_tag("Make", "Sony");
    et.found_tag("Model", "DSC-F1");
    // extract information from 124-byte header
    let mut d = DirInfo { data_pt: Some(data), dir_name: Some("PMP".into()), ..DirInfo::default() };
    et.process_directory(&mut d, table("Sony::PMP"));
    // process JPEG image
    raf.seek(124, 0);
    dir.base = Some(124);
    et.process_jpeg(dir, None);
    1
}

/// `SetARW($et, $valPt)`: set the ARW file type and decide between SubIFD and
/// A100DataOffset. Returns true if tag 0x14a is a SubIFD.
///
/// @perl Image::ExifTool::Sony::SetARW
pub fn set_arw(et: &mut ExifTool, val: &[u8]) -> bool {
    // assume ARW for now -- SR2's get identified when FileFormat is parsed
    et.tiff_type = "ARW".into();
    et.override_file_type("ARW", None, None);
    // this should always be a SubIFD for models other than the A100
    if et.str("Model") != "DSLR-A100" || val.len() != 4 {
        return true;
    }
    // for the A100, IFD0 tag 0x14a is either a pointer to the raw data if this is
    // an original image, or a SubIFD offset if the image was edited by Sony IDC,
    // so assume it points to the raw data if it isn't a valid IFD (this assumption
    // will be checked later when we try to parse the SR2Private directory)
    let dir = DirInfo { base: Some(0), raf: et.raf.clone(), ..DirInfo::default() }
        .with("AllowOutOfOrderTags", 1); // doh!
    validate_ifd(&dir, Some(get32u(val, 0)))
}

/// Process a directory with enciphered data (tags 0x94xx).
///
/// The directory may contain VarFormatData (an empty list) to return details about any
/// variable-length-format tags in the table (used when writing). A bug in ExifTool
/// 9.04-9.10 could have double-enciphered these blocks.
///
/// @perl Image::ExifTool::Sony::ProcessEnciphered
fn process_enciphered(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let mut d = deciphered(et, dir);
    let double = et.flag("DoubleCipher");
    if double {
        et.warn_minor("Some Sony metadata is double-enciphered. Write any tag to fix", 1);
    }
    if et.verbose() > 2 {
        let name = dir.tag_info.as_ref().map_or_else(|| "data".into(), |t| t.name());
        et.verbose_dir(format!("D{}eciphered {name}", if double { "ouble-d" } else { "" }), None, None);
        let o = DumpOpts {
            prefix: format!("{}  ", et.indent),
            data_pos: dir.start() + dir.pos() + dir.base(),
            ..DumpOpts::default()
        };
        et.verbose_dump(&d.data(), o);
    }
    et.process_binary_data(&mut d, tags)
}

/// The data of an enciphered directory.
fn enciphered(dir: &DirInfo) -> PStr {
    let data = dir.data();
    let len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64 - dir.start());
    data.substr(dir.start(), len)
}

/// Directory with the deciphered data of an enciphered one.
fn deciphered(et: &ExifTool, dir: &DirInfo) -> DirInfo {
    let mut data = decipher(&enciphered(dir), false);
    if et.flag("DoubleCipher") {
        data = decipher(&data, false);
    }
    DirInfo { data_pt: Some(data), data_pos: Some(dir.pos() + dir.start()), dir_start: Some(0), ..dir.clone() }
}

/// Process "rtmd" timed metadata embedded in Sony MP4 videos (ref PH)
///
/// @perl Image::ExifTool::Sony::Process_rtmd
fn process_rtmd(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let data_pos = dir.pos() + dir.base();
    let end = data.len() as i64;
    if end < 2 {
        return 0;
    }
    et.verbose_dir("Sony rtmd", None, Some(end));
    // Note:  The 0x1c-byte header contains some as-yet unextracted information:
    //  offset 0x0e: int8u some minutes
    //         0x0f: int8u some seconds
    //         0x11: int8u frame number? (0-24 or 0-25)
    let mut pos = get16u(&data, 0); // get header length (= 0x1c)
    while pos + 4 < end {
        let id = get16u(&data, pos);
        if id == 0 {
            break;
        }
        let mut len = get16u(&data, pos + 2);
        if id == 0x060e {
            len = 0x10; // (unknown 16 bytes starting with 0x060e2b340253)
        } else {
            pos += 4; // skip tag id/size
            if id == 0x8300 {
                continue; // descend into contents of 0x8300 (container)
            }
        }
        if pos + len > end {
            break;
        }
        let p = Parms { data_pos: Some(data_pos), ..Parms::at(&data, pos, len) };
        et.handle_tag_with(tags, id, Sv::Undef, p);
        pos += len; // step to next tag
    }
    1
}

/// Process SRF maker notes.
///
/// @perl Image::ExifTool::Sony::ProcessSRF
fn process_srf(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let start = dir.start();
    let mut tags = tags;
    let mut ifd = 0;
    // process IFD chain (which may be a loop in a damaged file, that the original never leaves)
    while ifd < 100 {
        // switch tag table for SRF2-5 and SRF6
        match ifd {
            2 => tags = table("Sony::SRF2"),
            6 => tags = table("Exif::Main"), // SRF6 uses standard EXIF tags
            _ => {}
        }
        let name = format!("SRF{ifd}");
        dir.dir_name = Some(PStr::from(&name));
        et.set_group1 = Some(name.into());
        let success = process_exif(et, dir, tags);
        et.set_group1 = None;
        if success == 0 {
            break;
        }

        // get pointer to next IFD
        let data = dir.data();
        let len = data.len() as i64;
        let dir_end = dir.start() + 2 + get16u(&data, dir.start()) * 12;
        if dir_end + 4 > len {
            break;
        }
        let mut next = get32u(&data, dir_end);
        if next == 0 {
            break;
        }
        next -= dir.pos(); // adjust for position of makernotes data
        dir.dir_start = Some(next);

        // decrypt next IFD data if necessary
        ifd += 1;
        let (key, size) = match ifd {
            1 => {
                // get the key to decrypt IFD1
                let cp = start + 0x8ddc; // why?
                if cp + 1 > len {
                    break;
                }
                let ip = cp + 4 * get8u(&data, cp);
                if ip + 4 > len {
                    break;
                }
                (Some(be32(&data, ip)), cp + next) // decrypt up to $cp
            }
            // decrypt rest of maker notes
            2 => (et.get("SRF2Key").defined().map(|k| k.to_int()), len - next),
            _ => continue, // no decryption needed
        };
        if let Some(key) = key {
            let mut d = data.into_vec();
            decrypt(&mut d, next, size, key);
            dir.data_pt = Some(d.into());
        }
        // display decrypted data in verbose mode
        if et.verbose() > 2 {
            et.verbose_dir(format!("Decrypted SRF{ifd}"), Some(0), Some(next + size));
            let o = DumpOpts {
                prefix: format!("{}  ", et.indent),
                start: next,
                data_pos: dir.pos(),
                ..DumpOpts::default()
            };
            et.verbose_dump(&dir.data(), o);
        }
    }
    0
}

/// Big-endian int32u.
fn be32(data: &[u8], pos: i64) -> i64 {
    pstr::substr(data, pos, 4).iter().fold(0, |v, &b| v << 8 | i64::from(b))
}

// ---- SR2 -------------------------------------------------------------------------

/// Kinds of SR2 directories.
enum Sr2 {
    /// A normal IFD.
    Ifd,
    /// The MRW data block that the A100 writes: its position in the file and the data.
    Mrw(i64, PStr),
}

/// Find out what an SR2 directory contains. Only original ARW images from the A100 use an
/// MRW block.
fn sr2_type(et: &mut ExifTool, dir: &mut DirInfo) -> Result<Sr2, &'static str> {
    // clear SR2 member variables to be safe
    for k in ["SR2SubIFDOffset", "SR2SubIFDLength", "SR2SubIFDKey"] {
        et.delete(k);
    }
    // make sure we have the first 4 bytes available to test directory type
    let mut data = dir.data_pt.clone();
    if let (true, Some(raf)) = (sr2_data_len(dir) < 4, &dir.raf) {
        let pos = dir.pos() + dir.start() + dir.base();
        if let Some(d) = raf.seek(pos, 0).then(|| raf.read_exact(4)).flatten() {
            raf.seek(pos, 0);
            data = Some(d);
            dir.data_pt = None; // must load data from file
        }
    }
    let offset = et.int("A100DataOffset");
    if data.is_some_and(|d| d.starts_with(b"\0MRI") || d.starts_with(b"\0MRM")) {
        if offset != 0 {
            // save information about the RAW data trailer so it will be preserved
            let mut h = Hv::new();
            h.insert("Name".into(), "A100 RAW Data".into());
            h.insert("Start".into(), Sv::Int(offset));
            et.set("KnownTrailer", Sv::hash(h));
        }
        let raf = dir.raf.as_ref().ok_or("Unrecognized SR2 structure")?;
        if offset == 0 {
            return Err("A100DataOffset tag is missing from A100 ARW image");
        }
        let pos = raf.tell();
        let data = if offset > pos { raf.read_exact(offset - pos) } else { None };
        return data.map(|d| Sr2::Mrw(pos, d)).ok_or("Error reading MRW directory");
    }
    if offset != 0 { Err("Unexpected A100DataOffset tag") } else { Ok(Sr2::Ifd) }
}

/// `$$dirInfo{DataLen} || length $$dataPt`
fn sr2_data_len(dir: &DirInfo) -> i64 {
    dir.data_len.filter(|&n| n != 0).unwrap_or_else(|| dir.data().len() as i64)
}

/// The encrypted SR2SubIFD directories.
struct SubIfds {
    /// Offsets of the directories. The data starts at the first one.
    offsets: Vec<i64>,
    data: PStr,
    key: i64,
}

impl SubIfds {
    /// Read and decrypt the directories using the tags found in the SR2 IFD, which had the
    /// given data (if it was loaded).
    fn read(et: &mut ExifTool, dir: &DirInfo, ifd: Option<&PStr>, ifd_len: i64) -> Option<SubIfds> {
        let offsets = et.get("SR2SubIFDOffset").defined()?;
        let offsets: Vec<i64> = split_words(&offsets.to_pstr()).iter().map(|o| Sv::from(o).to_int()).collect();
        let len = et.int("SR2SubIFDLength");
        let key = et.get("SR2SubIFDKey").defined()?.to_int();
        // the first offset is the start of the data
        let start = offsets.first().copied().filter(|&o| o != 0 && len != 0)?;
        // read encrypted SR2SubIFD from file, or from data (when processing Adobe DNGPrivateData)
        let raf = dir.raf.as_ref().filter(|r| r.seek(start + dir.base(), 0));
        let rel = start - dir.pos();
        let data = raf.and_then(|r| r.read_exact(len)).or_else(|| {
            let inside = rel >= 0 && rel + len < ifd_len;
            ifd.filter(|_| inside).map(|d| d.substr(rel, len)).filter(|d| !d.is_empty())
        });
        let Some(data) = data else {
            et.warn("Error reading SR2 data");
            return None;
        };
        let mut data = data.into_vec();
        decrypt(&mut data, 0, len, key);
        Some(SubIfds { offsets, data: data.into(), key })
    }

    /// Description of each directory.
    fn dirs(&self, base: i64) -> Vec<DirInfo> {
        let start = self.offsets.first().copied().unwrap_or(0);
        let dir = |(i, offset): (usize, &i64)| DirInfo {
            base: Some(base),
            data_pt: Some(self.data.clone()),
            data_len: Some(self.data.len() as i64),
            data_pos: Some(start),
            dir_start: Some(offset - start),
            dir_name: Some(if i == 0 { "SR2SubIFD".into() } else { format!("SR2SubIFD{}", i + 1).into() }),
            ..DirInfo::default()
        };
        self.offsets.iter().enumerate().map(dir).collect()
    }
}

/// Read an SR2 directory and its encrypted subdirectories.
///
/// @perl Image::ExifTool::Sony::ProcessSR2
fn process_sr2(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let (data, data_len) = (dir.data_pt.clone(), sr2_data_len(dir));
    match sr2_type(et, dir) {
        Ok(Sr2::Ifd) => {}
        Ok(Sr2::Mrw(pos, d)) => {
            et.hdump(pos, d.len() as i64, "[A100 SRF Data]", None, 0, None);
            return process_mrw(et, &mut DirInfo { data_pt: Some(d), ..DirInfo::default() });
        }
        Err(e) => {
            et.warn(e);
            return 0;
        }
    }
    let mut result = process_exif(et, dir, tags);
    if result == 0 || !et.flag("SR2SubIFDOffset") {
        return result;
    }
    let Some(sub) = SubIfds::read(et, dir, data.as_ref(), data_len) else { return result };
    // display decrypted data in verbose mode
    if et.verbose() > 2 {
        et.verbose_dir("Decrypted SR2SubIFD", Some(0), Some(sub.data.len() as i64));
        let addr = sub.offsets[0] + dir.base();
        et.verbose_dump(&sub.data, DumpOpts { addr: Some(addr), ..DumpOpts::default() });
    }
    for mut d in sub.dirs(dir.base()) {
        result = et.process_directory(&mut d, table("Sony::SR2SubIFD"));
    }
    result
}

/// Write an SR2 directory and its subdirectories. These aren't encrypted here: that must be
/// done after all pointers have been changed. `SR2SubIFDLength` and `SR2SubIFDKey` are set
/// for this.
///
/// @perl Image::ExifTool::Sony::WriteSR2
fn write_sr2(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    let (data, data_len) = (dir.data_pt.clone(), sr2_data_len(dir));
    match sr2_type(et, dir) {
        Ok(Sr2::Ifd) => {}
        Ok(Sr2::Mrw(_, d)) => {
            // save MRW data to be written last
            let mrw = write_mrw(et, &mut DirInfo { data_pt: Some(d), ..DirInfo::default() });
            et.set("MRWDirData", mrw.clone());
            return mrw.filter(|d| !d.is_empty()).map(|_| b"\0\0\0\0\0\0".into());
        }
        Err(e) => {
            et.error(e);
            return None;
        }
    }
    let out = write_exif(et, dir, tags).filter(|d| !d.is_empty())?;
    if !et.flag("SR2SubIFDOffset") {
        return Some(out);
    }
    let Some(sub) = SubIfds::read(et, dir, data.as_ref(), data_len) else { return Some(out) };
    let mut out = out.into_vec();
    let mut positions = Vec::new();
    for mut d in sub.dirs(dir.base()) {
        let fixup = Fixup::new();
        d.fixup = Some(fixup.clone());
        let new = et.write_directory(&mut d, table("Sony::SR2SubIFD")).filter(|d| !d.is_empty())?;
        // save position of this SubIFD
        positions.push(out.len() as i64);
        // add this directory to the returned data
        fixup.add_start(out.len() as i64);
        out.extend_from_slice(&new);
        if let Some(f) = &dir.fixup {
            f.add_fixup(&fixup);
        }
    }
    // the SR2SubIFD must be padded to a multiple of 4 bytes for the encryption
    let start = positions.first().map_or(out.len(), |&p| p as usize);
    let len = (out.len() - start).next_multiple_of(4);
    out.resize(start + len, b' ');
    // save the new SR2SubIFD Length and Key to be used later for encryption
    et.set("SR2SubIFDLength", len);
    et.set("SR2SubIFDKey", et.value.get(&b"SR2SubIFDKey"[..]).cloned().unwrap_or(Sv::Int(sub.key)));
    if let Err(e) = set_sr2_pointers(&mut out, dir, &positions, len as i64) {
        et.error(e);
        return None;
    }
    Some(out.into())
}

/// Update the pointers to the SubIFDs, add them to the fixup, and set SR2SubIFDLength.
fn set_sr2_pointers(out: &mut [u8], dir: &DirInfo, positions: &[i64], len: i64) -> Result<(), String> {
    const OFFSET: i64 = 0x7200;
    const LENGTH: i64 = 0x7201;
    let mut found = [false; 2];
    for i in 0..get16u(&*out, 0) {
        let entry = 2 + 12 * i;
        let id = get16u(&*out, entry);
        if id != OFFSET && id != LENGTH {
            continue;
        }
        found[(id - OFFSET) as usize] = true;
        let format = get16u(&*out, entry + 2);
        if format != 4 {
            // must be int32u
            return Err(format!("Unexpected format ({format}) for SR2SubIFD tag"));
        }
        if id == LENGTH {
            put32(len, out, entry + 8);
            continue;
        }
        let ptr = if positions.len() < 2 { entry + 8 } else { get32u(&*out, entry + 8) };
        for (i, &pos) in positions.iter().enumerate() {
            let ptr = ptr + 4 * i as i64;
            put32(pos, out, ptr);
            if let Some(f) = &dir.fixup {
                f.add_pointer(ptr, (i == 0).then(|| "SR2SubIFDOffset".into()), false);
            }
        }
    }
    if found == [true; 2] { Ok(()) } else { Err("Missing SR2SubIFD tag".into()) }
}

// ---- writing ---------------------------------------------------------------------

/// Write MoreInfo data (tag 0x0020). The size of the blocks doesn't change.
///
/// @perl Image::ExifTool::Sony::ProcessMoreInfo
fn write_more_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    let info = more_info_index(et, dir, true)?;
    let mut out = dir.data().substr(info.start, info.len);
    for (id, offset, size) in info.blocks {
        // ignore bad offsets and zero-length blocks
        if offset > info.len || size == 0 {
            continue;
        }
        let Some((tag, sub)) = tags.info(id).and_then(|t| Some((t.clone(), t.sub_dir()?))) else { continue };
        let Some(sub) = sub.tag_table.as_ref().and_then(get_tag_table) else { continue };
        let mut d = DirInfo {
            dir_name: Some(tag.name()),
            parent: dir.dir_name.clone(),
            data_pt: Some(out.clone()),
            dir_start: Some(offset),
            dir_len: Some(size),
            ..DirInfo::default()
        };
        // update this block in the returned MoreInfo data
        if let Some(new) = et.write_directory(&mut d, sub) {
            let (start, end) = (offset as usize, (offset + size) as usize);
            out = [&out[..start.min(out.len())], &new[..], &out[end.min(out.len())..]].concat().into();
        }
    }
    Some(out)
}

/// Write a directory with enciphered data (tags 0x94xx).
///
/// @perl Image::ExifTool::Sony::WriteEnciphered
fn write_enciphered(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    let changed = et.w.changed;
    let mut d = deciphered(et, dir);
    // fix double-enciphered data (due to bug in ExifTool 9.04-9.10)
    if et.flag("DoubleCipher") {
        et.w.changed += 1;
        et.warn_minor("Fixed double-enciphered Sony metadata", 1);
    }
    let new = et.write_binary_data(&mut d, tags);
    if changed == et.w.changed {
        // nothing changed, so recover original data
        return Some(enciphered(dir));
    }
    new.map(|d| decipher(&d, true)) // re-encipher
}

/// Finish writing an ARW image, given its new IFDs: patch necessary Sony quirks, and write
/// the IFDs, the image data and the MRW block. (It turns out that all of this is for the
/// A100 only.)
///
/// @perl Image::ExifTool::Sony::FinishARW
pub fn finish_arw(
    et: &mut ExifTool,
    out: &OutFile,
    data: PStr,
    image_data: Option<&[BlockRef]>,
) -> Result<(), &'static str> {
    let mut data = data.into_vec();
    // pre-scan IFD0 to get IFD entry offsets for each tag
    let len = data.len() as i64;
    let n = get16u(&data, 0);
    if len < 2 || len < 2 + 12 * n {
        return Err("Truncated IFD0");
    }
    let entries: Vec<(i64, i64)> = (0..n).map(|i| 2 + i * 12).map(|e| (get16u(&data, e), e)).collect();
    // (the last one counts if there are duplicates)
    let entry = |id: i64| entries.iter().rev().find(|e| e.0 == id).map(|e| e.1);
    let mrw = et.get("MRWDirData").defined().map(|d| d.to_pstr()).filter(|d| !d.is_empty());
    let mut trailer = None;
    // fix up SR2Private offset and A100DataOffset (A100 only)
    if let (Some(sr2), Some(mrw)) = (entry(0xc634), &mrw) {
        if et.str("Model") != "DSLR-A100" {
            return Err("Unexpected MRW block");
        }
        let offset = et.int("A100DataOffset");
        let Some(raw) = entry(0x14a).filter(|_| offset != 0) else { return Err("Missing A100DataOffset") };
        // account for total length of image data
        let total = 8 + len + image_data.unwrap_or_default().iter().map(|b| b.total()).sum::<i64>();
        // align MRW block on an even 4-byte boundary
        let start = (total + 3) & !3;
        // set offset for the MRW directory data
        put32(start, &mut data, sr2 + 8);
        // also pad MRWDirData data to an even 4 bytes (just to be safe)
        let mut block = vec![0; (start - total) as usize];
        block.extend_from_slice(mrw);
        block.resize(block.len() + mrw.len().next_multiple_of(4) - mrw.len(), 0);
        // fix up A100DataOffset
        put32(total + block.len() as i64, &mut data, raw + 8);
        trailer = Some((block, offset));
    }
    // patch double-referenced and incorrectly-sized A100 PreviewImage
    let preview = (et.int("A100PreviewStart"), et.int("A100PreviewLength"));
    if let (Some(start), Some(size), true) = (entry(0x201), entry(0x202), preview.0 != 0 && preview.1 != 0) {
        put32(preview.0, &mut data, start + 8);
        put32(preview.1, &mut data, size + 8);
    }
    // write TIFF IFD structure
    let header = [byte_order().name().as_bytes(), &set16(0x2a), &set32(8)].concat();
    if !out.write(header) || !out.write(&data) {
        return Err("Error writing");
    }
    // copy over image data
    if image_data.is_some_and(|d| !et.copy_image_data(d, out)) {
        return Err("Error copying image data");
    }
    // write MRW data if necessary
    if let Some(mrw) = mrw {
        et.delete("MRWDirData");
        match trailer {
            Some((block, offset)) => {
                out.write(block);
                // set TIFF_END to copy over the MRW image data
                et.set("TIFF_END", offset);
            }
            None => {
                out.write(mrw);
            }
        }
    }
    Ok(())
}

crate::subs! { "Image::ExifTool::Sony" =>
    Process ProcessSonyPIC = process_sony_pic;
    Both ProcessMoreInfo = (process_more_info, write_more_info);
    Process ProcessPMP = |et, dir, _| process_pmp(et, dir);
    Process ProcessEnciphered = process_enciphered;
    Write WriteEnciphered = write_enciphered;
    Process Process_rtmd = process_rtmd;
    Process ProcessSRF = process_srf;
    Process ProcessSR2 = process_sr2;
    Write WriteSR2 = write_sr2;
    Mut ReadHiddenData = |et, a| {
        let mut offset = a[1].to_int();
        let data = read_hidden_data(et, &mut offset, a[2].to_int());
        if offset != a[1].to_int() {
            a[1] = Sv::Int(offset);
        }
        data.map_or(Sv::Undef, Sv::bin)
    };
    Val SetARW = |et, a| Sv::bool(set_arw(et, &a[1].data()));
    Val ConvMeter1 = |_, a| conv_meter(&a[0], 9);
    Val ConvMeter2 = |_, a| conv_meter(&a[0], 11);
    Val ConvLensSpec = |_, a| conv_lens_spec(&a[0]);
    Val ConvInvLensSpec = |_, a| conv_inv_lens_spec(&a[0]);
    Val PrintLensSpec = |_, a| print_lens_spec(&a[0]);
    Val PrintInvLensSpec = |_, a| print_inv_lens_spec(&a[0], a.get(2).is_some_and(Sv::truthy));
    Val Decrypt = |_, a| {
        if let Some(Sv::Ref(r)) = a.first() {
            let number = |i: usize| a.get(i).map_or(0, Sv::to_int);
            let mut data = r.borrow().data().into_vec();
            if number(1) > data.len() as i64 {
                return crate::perl::die("'x' outside of string in unpack".into());
            }
            decrypt(&mut data, number(1), number(2), number(3));
            *r.borrow_mut() = data.into();
        }
        Sv::Undef
    };
    Val Decipher = |_, a| {
        if let Sv::Ref(r) = &a[0] {
            let d = decipher(&r.borrow().to_pstr(), a.get(1).is_some_and(Sv::truthy));
            *r.borrow_mut() = d.into();
        }
        Sv::Undef
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    fn hex(data: &[u8]) -> String {
        data.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn metering() {
        let data: Vec<u8> = (0..90u32).map(|i| (i * 37) as u8).collect();
        let val = conv_meter(&Sv::from(data), 9).to_text();
        assert!(val.starts_with("9472 3113512778 1294468062 38770 721871292 "));
        assert!(val.ends_with(" 46480 1227161562 3719861102"));
        assert!(conv_meter(&Sv::from("abc"), 9).is_ref());
    }

    #[test]
    fn lens_spec() {
        for (data, val, inverse, print) in [
            ("0100180055355680", "01 18 55 3.5 5.6 80", "0100180055355680", "DT 18-55mm F3.5-5.6 Fisheye"),
            ("02002800703535b0", "02 28 70 3.5 3.5 b0", "02002800703535b0", "FE 28-70mm F3.5 Unknown(00a0)"),
            ("0900001003b0c001", "09 0 1003 11 12 01", "0900001003b0c001", "Unknown (09 0 1003 11 12 01)"),
            (
                "80012003000404ff",
                "80 120 300 0.4 0.4 ff",
                "80012003000404ff",
                "120-300mm F0.4 Unknown(00e0) Unknown(000c) Unknown(0003) OSS",
            ),
            ("00005000500e0e00", "00 50 50 1.4 1.4 00", "0000500050141400", "50mm F1.4"),
            ("0000af00500e0ea0", "00 0 50 1.4 1.4 a0", "00000000501414a0", "Unknown (00 0 50 1.4 1.4 a0)"),
            ("00000a0b0b00ab00", "00 0 0 0 1 00", "0000000000001000", "Unknown (00 0 0 0 1 00)"),
        ] {
            let v = conv_lens_spec(&Sv::from(bytes(data)));
            assert_eq!(v.to_text(), val);
            assert_eq!(hex(&conv_inv_lens_spec(&v).to_pstr()), inverse, "{val}");
            assert_eq!(print_lens_spec(&v).to_text(), print);
        }
        for (val, print) in [
            ("01 80", "DT Fisheye"),
            ("00 00", ""),
            ("ff ff", "E PZ Unknown(00e0) Unknown(000c) Unknown(0003) OSS LE II"),
            ("1 2 3", "Unknown (1 2 3)"),
            ("01 18 55 3.5 5.6 02 9", "DT 18-55mm F3.5-5.6 SAM"),
        ] {
            assert_eq!(print_lens_spec(&Sv::from(val)).to_text(), print);
        }
    }

    #[test]
    fn decryption() {
        let mut data: Vec<u8> = (0..64).collect();
        decrypt(&mut data, 4, 40, 0x1234_5678);
        assert_eq!(
            hex(&data[..48]),
            "0001020310c0efbcaa3bd6769d348741b0e3dabc1fedd7fd1d9933be299f8f566ac4e03758d18761b6e2fd492c2d2e2f"
        );
        let mut data = vec![0; 700];
        decrypt(&mut data, 0, 700, 0xfedc_ba98);
        assert_eq!(hex(&data[600..612]), "bf407f0efb6262e9c9316dd8");
        // the data ends in the middle of a word, or before the last word
        for (text, start, len, result) in [
            ("abcdefgh", 0, 8, "27735a8ac823ebe1"),
            ("abcdefg", 0, 6, "27735a8a656667"),
            ("abcdefg", 0, 8, "27735a8aad458c89"),
            ("abcdefg", 0, 12, "27735a8aad458c895d1fee82"),
            ("abcdefgh", 3, 8, "61626322745f89ad458c89"),
        ] {
            let mut data = text.as_bytes().to_vec();
            decrypt(&mut data, start, len, 12345);
            assert_eq!(hex(&data), result, "{text} {start} {len}");
        }
    }

    #[test]
    fn cipher() {
        let data: Vec<u8> = (0..=255).collect();
        let plain = hex(&decipher(&data, false));
        assert!(plain.starts_with("000132b10a0e872802cccaad1bdc08ed6486f04f8c6cb8cb69c42c0397b6937c"));
        assert!(plain.ends_with("73950cf11dde4c2f2df7d172ebef48c7f8f9fafbfcfdfeff"));
        assert_eq!(decipher(&decipher(&data, true), false), data[..]);
    }
}
