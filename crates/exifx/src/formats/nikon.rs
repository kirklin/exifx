// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Nikon.pm`: maker notes of Nikon cameras, and information in Nikon videos.
//!
//! References: <http://park2.wakwak.com/~tsuruzoh/Computer/Digicams/exif-e.html>,
//! <http://www.cybercom.net/~dcoffin/dcraw/>,
//! <http://www.rottmerhusen.com/objektives/lensid/thirdparty.html>,
//! <http://homepage3.nifty.com/kamisaka/makernote/makernote_nikon.htm>

mod af;
mod encrypted;

use super::exif::ifd::process_exif;
use super::exif::{arg, format_bytes, format_name};
use crate::engine::binary::{get16u, get32u, read_value, read_value_rat, set_byte_order};
use crate::engine::config::is_user_lens;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::regex::Captures;
use crate::perl::{self, num, sprintf, PStr, Regex, Sv};
use crate::rx;

crate::subs! { "Image::ExifTool::Nikon" =>
    Both ProcessNikon = (process_nikon, write_nikon);
    Both ProcessNikonEncrypted = (encrypted::process_nikon_encrypted, encrypted::write_nikon_encrypted);
    Process ProcessNikonApp = process_nikon_app;
    Process ProcessNikonAVI = process_nikon_avi;
    Process ProcessNikonMOV = process_nikon_mov;
    Process ProcessNikonCaptureEditVersions = super::nikon_capture::process_edit_versions;
    Process ProcessNikonCaptureOffsets = process_nikon_capture_offsets;
    Process ProcessNKA = process_nka;
    Val PrintAFPoints = |_, a| af::print_af_points(arg(a, 0), arg(a, 1)).into();
    Val PrintAFPointsInv = |_, a| af::print_af_points_inv(arg(a, 0), arg(a, 1)).into();
    Val GetAFPointGrid = |_, a| {
        let columns = arg(a, 1).to_int();
        if arg(a, 2).truthy() {
            af::af_point_number(arg(a, 0), columns).unwrap_or_default()
        } else {
            af::af_point_name(arg(a, 0), columns).into()
        }
    };
    Val PrintAFPointsGrid = |_, a| af::print_af_points_grid(arg(a, 0), arg(a, 1).to_int()).into();
    Val PrintAFPointsGridInv = |_, a| {
        af::print_af_points_grid_inv(arg(a, 0), arg(a, 1).to_int(), arg(a, 2).to_int()).into()
    };
    Val PrintAFPointsLeftRight = |_, a| {
        af::print_relative_af_point(arg(a, 0), "$col", arg(a, 1), ["L of Center", "R of Center"])
    };
    Val PrintAFPointsUpDown = |_, a| {
        af::print_relative_af_point(arg(a, 0), "$row", arg(a, 1), ["U from Center", "D from Center"])
    };
    Val PrintPC = |_, a| print_pc(arg(a, 0), arg(a, 1), arg(a, 2), arg(a, 3));
    Val PrintPCInv = |_, a| print_pc_inv(arg(a, 0), arg(a, 1));
    Val LensIDConv = |_, a| lens_id_conv(&arg(a, 0).to_pstr(), arg(a, 1).truthy(), arg(a, 2)).into();
    Val FormatString = |et, a| format_string(et, arg(a, 0));
    Val Decrypt = |_, a| encrypted::decrypted(a);
    Val SerialKey = |et, a| serial_key(et, arg(a, 1).clone());
}

// ---- value conversions ------------------------------------------------------------

/// `PrintPC($val, $norm, $fmt, $div)`: print a PictureControl value, from which 0x80 was
/// subtracted.
///
/// The other arguments are the name of the value 0 ("Normal" by default), the format of
/// numbers ("%+d" by default), and the divisor for version 2.
///
/// @perl Image::ExifTool::Nikon::PrintPC
fn print_pc(val: &Sv, normal: &Sv, format: &Sv, div: &Sv) -> Sv {
    let or = |v: &Sv, default: &str| if v.truthy() { v.clone() } else { default.into() };
    num::check_number(val, "$val", "numeric eq (==)");
    let n = val.to_num();
    if n == 0.0 {
        or(normal, "Normal")
    } else if n == 127.0 {
        "n/a".into()
    } else if n == -128.0 {
        "Auto".into()
    } else if n == -127.0 {
        "User".into() // custom curve created in Camera Control Pro (show as "User" by D3)
    } else {
        let div = if div.truthy() { div } else { &Sv::Int(1) };
        num::check_number(div, "$div", "division (/)");
        match num::div(val, div) {
            Some(n) => sprintf(&or(format, "%+d").to_pstr(), &[n]).into(),
            None => perl::die("Illegal division by zero".into()),
        }
    }
}

/// `PrintPCInv($val, $div)`: the inverse of [`print_pc`]. Raw values are: 0=Auto, 1=User,
/// 0xff=n/a, ... 0x7f=-1, 0x80=0, 0x81=1, ...
///
/// @perl Image::ExifTool::Nikon::PrintPCInv
fn print_pc_inv(val: &Sv, div: &Sv) -> Sv {
    if val.is_undef() {
        (0..4).for_each(|_| num::warn_undef_var("$val", "pattern match (m//)"));
        return Sv::Int(0);
    }
    let text = val.to_pstr();
    if rx!(r"^[-+]?\d+(\.\d+)?$").is_match(&text) {
        let div = if div.truthy() { div } else { &Sv::Int(1) };
        num::check_number(div, "$div", "multiplication (*)");
        return num::mul(val, div);
    }
    let lower = text.to_ascii_lowercase();
    let contains = |s: &[u8]| lower.windows(s.len()).any(|w| w == s);
    Sv::Int(if contains(b"n/a") {
        0x7f
    } else if contains(b"auto") {
        -128
    } else if contains(b"user") {
        -127
    } else {
        0
    })
}

/// `LensIDConv($val, $inv, $conv)`: convert unknown LensID values ("8 hex bytes").
///
/// @perl Image::ExifTool::Nikon::LensIDConv
fn lens_id_conv(val: &PStr, inverse: bool, names: &Sv) -> Option<PStr> {
    let names = names.as_hash()?;
    if inverse {
        return None;
    }
    // multiple lenses with the same LensID are distinguished by decimal values
    let numbered = |i: i32| {
        let id = [&val[..], format!(".{i}").as_bytes()].concat();
        names.get(&id[..]).filter(|v| v.truthy()).map(Sv::to_pstr)
    };
    let lenses: Vec<PStr> = (1..).map_while(numbered).collect();
    if !lenses.is_empty() {
        let (user, others): (Vec<PStr>, Vec<PStr>) = lenses.into_iter().partition(is_user_lens);
        return Some(if user.is_empty() { others } else { user }.join(&b" or "[..]).into());
    }
    // Sigma has been changing the LensIDNumber on some new lenses
    // and with some Sigma lenses the LensFStops changes! (argh!)
    // Also, older cameras my not set bits 4-7 of LensType
    let any = |pattern: &PStr, re: &Regex, with: &str| {
        re.replace(pattern, |c| with.replace('1', &c.text(1)).into()).unwrap_or_else(|| pattern.clone())
    };
    let (id_number, f_stops) = (rx!(r"^\w+"), rx!(r" \w+"));
    let type_bits = rx!(r"\w(\w)$"); // (bits 4-7 of LensType)
    let pattern = any(&any(val, rx!(r"^\w+ \w+"), ".. .."), type_bits, ".1");
    let mut ids: Vec<&PStr> = names.keys().filter(|k| fits(k, &pattern)).collect();
    ids.sort_unstable();
    let find = |pattern: PStr| ids.iter().find(|id| fits(id, &pattern)).and_then(|id| names.get(*id)).map(Sv::to_pstr);
    // first try different LensFStops (2nd value)
    if let Some(name) = find(any(val, f_stops, " ..")) {
        return Some(name);
    }
    // then try different LensIDNumber (1st value)
    let name = find(any(val, id_number, ".."))
        // older cameras may not set bits 4-7 of LensType
        .or_else(|| find(any(val, type_bits, ".1")))?;
    Some([b"Unknown (", &val[..], b") ", &name, b" ?"].concat().into())
}

/// Does an ID fit a pattern in which "." stands for any character?
fn fits(id: &[u8], pattern: &[u8]) -> bool {
    id.len() == pattern.len() && id.iter().zip(pattern).all(|(b, p)| *p == b'.' || b == p)
}

/// `FormatString($val, $self)`: clean up the formatting of a string: remove trailing spaces
/// and change the case to something more sensible.
///
/// @perl Image::ExifTool::Nikon::FormatString
fn format_string(et: &ExifTool, val: &Sv) -> Sv {
    if val.is_undef() {
        num::warn_undef("numeric gt (>)");
        num::warn_undef_var("$str", "substitution (s///)");
        num::warn_undef_var("$str", "pattern match (m//)");
        return Sv::Undef;
    }
    let val = val.to_pstr();
    // limit string length (can be very long for some unknown tags)
    let limit = et.options.limit_long_values.to_int();
    if val.len() as i64 > limit && limit >= 5 {
        return [&val.substr(0, limit - 5)[..], b"[...]"].concat().into();
    }
    // remove trailing white space
    let mut s = replace_first(val, rx!(r"\s+$"), "");
    // Don't change case of non-words (no vowels)
    if !rx!(r"[AEIOUY]").is_match(&s) {
        return s.into();
    }
    // change all letters but the first to lower case,
    // but only in words containing a vowel
    let lower = |c: &Captures| [&c[1], &c[2].to_ascii_lowercase()].concat().into();
    if let Some(new) = rx!(r"\b([AEIOUY])([A-Z]+)").replace_all(&s, lower) {
        s = replace_first(new, rx!(r"\bAf\b"), "AF"); // patch for "AF"
        // patch for a number of models that write improper string
        // terminator for ImageStabilization (VR-OFF, VR-ON)
        s = replace_first(s, rx!(r"  +.$"; "s"), "");
    }
    if let Some(new) = rx!(r"\b([A-Z])([A-Z]*[AEIOUY][A-Z]*)").replace_all(&s, lower) {
        s = replace_first(new, rx!(r"\bRaw\b"), "RAW"); // patch for "RAW"
    }
    s.into()
}

/// Replace the first match of an expression, if there is one.
fn replace_first(s: PStr, re: &Regex, with: &str) -> PStr {
    re.replace(&s, |_| with.into()).unwrap_or(s)
}

// ---- videos and trailers ----------------------------------------------------------

/// Process Nikon AVI tags (D5000 videos).
///
/// @perl Image::ExifTool::Nikon::ProcessNikonAVI
fn process_nikon_avi(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    et.verbose_dir_info(dir, None, dir.dir_len);
    set_byte_order("II");
    while pos + 4 <= end {
        let (id, size) = (get16u(&data, pos), get16u(&data, pos + 2));
        pos += 4;
        if pos + size > end {
            break;
        }
        et.handle_tag_with(table, id, Sv::Undef, Parms::at(&data, pos, size));
        pos += size;
    }
    1
}

/// Tags that are necessary for the decryption, in the IFD of the maker notes and in videos.
const SERIAL_NUMBER: i64 = 0x1d;
const SHUTTER_COUNT: i64 = 0xa7;
const MOV_SERIAL_NUMBER: i64 = 0x110_a431;
const MOV_SHUTTER_COUNT: i64 = 0x200_00a7;

/// An entry in the NCTG data of a video.
struct MovEntry {
    id: i64,
    format: &'static str,
    count: i64,
    pos: i64,
    size: i64,
}

/// Read Nikon NCTG tags in MOV videos.
///
/// @perl Image::ExifTool::Nikon::ProcessNikonMOV
fn process_nikon_mov(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir(dir.name(), Some(0), dir.dir_len);
    // do two passes so we can pre-scan for necessary decryption keys
    let (mut serial, mut count) = (Sv::Int(0), Sv::Undef);
    each_mov_entry(et, dir, false, |et, e| {
        let val = || read_value(&data, e.pos, e.format, Some(e.count), Some(e.size));
        match e.id {
            MOV_SERIAL_NUMBER => serial = val(),
            MOV_SHUTTER_COUNT => count = val(),
            _ => return,
        }
        et.set("NikonSerialKey", serial_key(et, serial.clone()));
        et.set("NikonCountKey", count.clone());
    });
    let (data_pos, base) = (dir.data_pos, dir.base);
    each_mov_entry(et, dir, true, |et, e| {
        let (val, rational) = read_value_rat(&data, e.pos, e.format, Some(e.count), Some(e.size));
        let p = Parms { data_pos, base, format: Some(e.format.into()), ..Parms::at(&data, e.pos, e.size) };
        let Some(key) = et.handle_tag_with(table, e.id, val, p) else { return };
        let bin_val = et.options.save_bin.truthy().then(|| data.substr(e.pos, e.size));
        let extra = et.tag_extra.entry(key).or_default();
        if rational.as_ref().is_some_and(|r| !r.is_empty()) {
            extra.rational = rational;
        }
        if bin_val.is_some() {
            extra.bin_val = bin_val;
        }
    });
    1
}

/// Go through the NCTG tags of a video, up to the first invalid one.
fn each_mov_entry(et: &mut ExifTool, dir: &DirInfo, warn: bool, mut f: impl FnMut(&mut ExifTool, &MovEntry)) {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    while pos + 8 < end {
        let id = get32u(&data, pos);
        let format = get16u(&data, pos + 4); // (same format code as EXIF)
        let count = get16u(&data, pos + 6);
        pos += 8;
        let problem = match format_name(format) {
            None => format!("Unknown format ({format})"),
            Some(name) => {
                let size = count * format_bytes(format);
                if pos + size <= end {
                    f(et, &MovEntry { id, format: name, count, pos, size });
                    pos += size; // is this padded to an even offset????
                    continue;
                }
                "Truncated data".into()
            }
        };
        if warn {
            et.warn(format!("{problem} for {} tag 0x{id:x}", dir.name()));
        }
        break;
    }
}

/// Extract information from the "NIKON APP" trailer. `dir` returns the position and length of
/// the trailer.
///
/// @perl Image::ExifTool::Nikon::ProcessNikonApp
fn process_nikon_app(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = et.raf.clone() else { return 0 };
    if !raf.seek(-20 - dir.offset.unwrap_or(0), 2) {
        return 0;
    }
    // check magic number
    let Some(footer) = raf.read_exact(20).filter(|b| b.ends_with(b"\0\0\0\0\0\0/NIKON APP")) else { return 0 };
    let file_end = raf.tell();
    let len = be32(&footer, 0);
    if len > file_end {
        et.warn("Bad NikonApp trailer size");
        return 0;
    }
    let start = file_end - len;
    dir.dir_len = Some(len);
    dir.data_pos = Some(start);
    if let Some(out) = &dir.out_file {
        if et.w.deletes("NikonApp") {
            et.vprint(0, format!("  Deleting NikonApp trailer ({len} bytes)\n"));
            et.w.changed += 1;
            return 1;
        }
        // just copy the trailer when writing
        return raf.read_at(start, len).map_or(0, |data| i64::from(out.write(data)));
    }
    if et.verbose() != 0 || et.is_dump() {
        et.dump_trailer(dir);
    }
    let header = if len >= 0x40 { raf.read_at(start, 0x40) } else { None };
    if !header.is_some_and(|h| h.windows(10).any(|w| w == b"NIKON APP\0")) {
        et.warn("Error reading NikonApp trailer");
        return 0;
    }
    et.set_group0 = Some("NikonApp".into());
    process_app_records(et, &raf);
    et.set_group0 = None;
    1
}

/// Process the records of a NikonApp trailer.
fn process_app_records(et: &mut ExifTool, raf: &Raf) {
    while let Some(head) = raf.read_exact(8) {
        let (id, len) = (be32(&head, 0), be32(&head, 4));
        if len & 0x8000_0000 != 0 {
            et.warn("Invalid NikonApp record length");
            return;
        }
        if id == 0 && len == 0 {
            return;
        }
        let Some(data) = raf.read_exact(len) else {
            et.warn("Truncated NikonApp record");
            return;
        };
        if id != 1 {
            // (haven't seen any other types of records)
            et.warn(format!("Unknown NikonApp record {id}"));
            return;
        }
        crate::engine::table::require("Image::ExifTool::XMP");
        let mut sub = DirInfo { data_pt: Some(data), ..DirInfo::default() };
        et.call_process_sub("Image::ExifTool::XMP::ProcessXMP", &mut sub);
    }
}

/// Big-endian number in a trailer.
fn be32(data: &[u8], pos: usize) -> i64 {
    data.get(pos..pos + 4).and_then(|b| b.try_into().ok()).map_or(0, |b| i64::from(u32::from_be_bytes(b)))
}

/// Read a Nikon NKA file.
///
/// @perl Image::ExifTool::Nikon::ProcessNKA
fn process_nka(et: &mut ExifTool, _: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = et.raf.clone() else { return 0 };
    let Some(header) = raf.read_exact(0x35) else { return 0 };
    let len = header.get(49..53).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes);
    let Some(data) = raf.read_exact(i64::from(len)) else { return 0 };
    et.set_file_type_to(Some("NKA"), Some("application/x-nikon-nxstudio"), None);
    let mut dir = DirInfo { data_pt: Some(data), data_pos: Some(0x35), ..DirInfo::default() };
    et.process_directory(&mut dir, table("XMP::XML"))
}

// ---- maker notes ------------------------------------------------------------------

/// `SerialKey($et, $serial)`: key for the decryption from the serial number (undef if there
/// is none).
///
/// @perl Image::ExifTool::Nikon::SerialKey
fn serial_key(et: &ExifTool, serial: Sv) -> Sv {
    // use serial number as key if integral
    if serial.is_undef() || rx!(r"^\d+$").is_match(&serial.to_pstr()) {
        serial
    } else if rx!(r"\bD50$").is_match(&et.str("Model")) {
        Sv::Int(0x22) // D50 (ref 8)
    } else {
        Sv::Int(0x60) // D200 (ref 10), D40X (ref PH), etc
    }
}

/// An IFD with everything that is necessary to read its values.
struct Ifd {
    data: PStr,
    data_pos: i64,
    data_len: i64,
    /// Start of the IFD in the data.
    start: i64,
    entries: i64,
}

/// Find the IFD of the maker notes, and read it from the file if necessary.
fn load_ifd(dir: &DirInfo) -> Option<Ifd> {
    let (data, start) = (dir.data(), dir.start());
    let data_len = dir.data_len.unwrap_or(0);
    if start >= 0 && start <= data_len - 2 {
        let entries = get16u(&data, start);
        if entries != 0 && start + 2 + 12 * entries <= data_len {
            return Some(Ifd { data, data_pos: dir.pos(), data_len, start, entries });
        }
    }
    let raf = dir.raf.as_ref()?;
    let data_pos = dir.pos() + start; // read data from the start of the directory
    let head = raf.read_at(data_pos + dir.base(), 2)?;
    let entries = get16u(&head, 0);
    let rest = raf.read_exact(12 * entries)?;
    let data = [&head[..], &rest].concat();
    Some(Ifd { data_len: data.len() as i64, data: data.into(), data_pos, start: 0, entries })
}

/// `PrescanExif($et, $dirInfo, \%tags)`: pre-scan an IFD to extract specific tags. The value
/// of a tag is given only if it is there.
///
/// @perl Image::ExifTool::Nikon::PrescanExif
fn prescan_exif<const N: usize>(dir: &DirInfo, ids: [i64; N]) -> [Option<Sv>; N] {
    let mut found = [const { None }; N];
    let Some(ifd) = load_ifd(dir) else { return found };
    for entry in (0..ifd.entries).map(|i| ifd.start + 2 + 12 * i) {
        let id = get16u(&ifd.data, entry);
        // only extract required tags
        let Some(slot) = ids.iter().position(|i| *i == id).and_then(|i| found.get_mut(i)) else { continue };
        let format = get16u(&ifd.data, entry + 2);
        let Some(name) = format_name(format).filter(|_| format <= 13) else { continue };
        let count = get32u(&ifd.data, entry + 4);
        let size = count * format_bytes(format);
        let value = |data: &[u8], pos: i64| Some(read_value(data, pos, name, Some(count), Some(size)));
        if size <= 4 {
            *slot = value(&ifd.data, entry + 8);
            continue;
        }
        if size > 0x100_0000 {
            continue; // set a reasonable limit on data size (16MB)
        }
        // convert offset to a position in the data
        // (don't yet handle EntryBased or FixOffsets)
        let pos = get32u(&ifd.data, entry + 8) - ifd.data_pos;
        if pos >= 0 && pos + size <= ifd.data_len {
            *slot = value(&ifd.data, pos);
        } else if let Some(buff) = dir.raf.as_ref().and_then(|r| r.read_at(dir.base() + pos + ifd.data_pos, size)) {
            *slot = value(&buff, 0);
        }
    }
    found
}

/// Get the keys for the decryption from the serial number and the shutter count.
fn set_keys(et: &mut ExifTool, dir: &DirInfo) {
    let [serial, count] = prescan_exif(dir, [SERIAL_NUMBER, SHUTTER_COUNT]);
    et.set("NikonSerialKey", serial_key(et, serial.unwrap_or(Sv::Int(0))));
    et.set("NikonCountKey", count.unwrap_or_default());
}

/// Read the Nikon maker notes.
///
/// @perl Image::ExifTool::Nikon::ProcessNikon
fn process_nikon(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    set_keys(et, dir);
    let result = process_exif(et, dir, table);
    et.delete("NikonSerialKey");
    et.delete("NikonCountKey");
    result
}

/// Write the Nikon maker notes.
fn write_nikon(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    set_keys(et, dir);
    // get new decryption keys if they are being changed
    let main = crate::engine::table::table("Nikon::Main");
    let mut new_value = |id: i64| {
        let tag = main.entry(id)?.single().cloned()?;
        let nv = et.get_new_value_hash(&tag, None)?;
        et.get_new_value(&nv)
    };
    let (serial, count) = (new_value(SERIAL_NUMBER), new_value(SHUTTER_COUNT));
    et.set("NewNikonSerialKey", serial_key(et, serial.unwrap_or_default()));
    et.set("NewNikonCountKey", count.unwrap_or_default());
    let result = et.call_write(&find_code("Image::ExifTool::Exif::WriteExif"), dir, table);
    for key in ["NewNikonSerialKey", "NewNikonCountKey", "NikonSerialKey", "NikonCountKey"] {
        et.delete(key);
    }
    result
}

/// Process the Nikon Capture Offsets IFD. This isn't a normal IFD, but is close...
///
/// @perl Image::ExifTool::Nikon::ProcessNikonCaptureOffsets
fn process_nikon_capture_offsets(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let (data, start, len) = (dir.data(), dir.start(), dir.len());
    if len <= 2 {
        return 0;
    }
    let count = get16u(&data, start);
    if count == 0 || count * 12 + 2 > len {
        return 0;
    }
    if et.verbose() != 0 {
        et.verbose_dir("NikonCaptureOffsets", Some(count), None);
    }
    let mut success = 0;
    for index in 0..count {
        let pos = start + 12 * index + 2;
        let (id, value) = (get32u(&data, pos), get32u(&data, pos + 4));
        let p = Parms { index: Some(index), ..Parms::at(&data, pos, 12) };
        if et.handle_tag_with(table, id, value, p).is_some() {
            success = 1;
        }
    }
    success
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdata;

    // (all expected values are from Perl)

    #[test]
    fn picture_control_values() {
        let print = |v: i64, normal: Sv, format: Sv, div: Sv| print_pc(&v.into(), &normal, &format, &div).to_text();
        let u = || Sv::Undef;
        assert_eq!(
            [0, 127, -128, -127, 3, -3].map(|v| print(v, u(), u(), u())),
            ["Normal", "n/a", "Auto", "User", "+3", "-3"]
        );
        assert_eq!(print(0, "None".into(), u(), u()), "None");
        assert_eq!(print(3, u(), "%d".into(), u()), "3");
        assert_eq!(print(6, "None".into(), "%.2f".into(), 4.into()), "1.50");
        assert_eq!(print(-7, u(), "%.2f".into(), 4.into()), "-1.75");
        let raw = |v: &str, div: Sv| print_pc_inv(&v.into(), &div).to_text();
        assert_eq!(
            ["Normal", "n/a", "Auto", "User", "+3", "-3", "1.", "AUTO (3)", "+3 "].map(|v| raw(v, u())),
            ["0", "127", "-128", "-127", "3", "-3", "0", "-128", "0"]
        );
        assert_eq!(["1.5", "+0.25"].map(|v| raw(v, 4.into())), ["6", "1"]);
    }

    #[test]
    fn strings_are_cleaned_up() {
        let et = ExifTool::new();
        for (val, want) in [
            ("AF AF", "AF Af"),
            ("NORMAL  ", "Normal"),
            ("VR-ON", "VR-On"),
            ("VR-OFF   x", "VR-Off"),
            ("VR-OFF  \0", "VR-Off"),
            ("RAW + JPEG", "RAW + Jpeg"),
            ("AF-C", "AF-C"),
            ("NEF RAW RAW", "Nef RAW Raw"),
            ("LS-9000", "LS-9000"),
            ("AUTO WHITE BALANCE", "Auto White Balance"),
            ("AE LOCK AF LOCK", "Ae Lock AF Lock"),
            ("NIKON D70\n", "Nikon D70"),
        ] {
            assert_eq!(format_string(&et, &val.into()).to_text(), want, "{val}");
        }
        assert_eq!(format_string(&et, &"x".repeat(100).into()).to_text(), format!("{}[...]", "x".repeat(55)));
    }

    #[test]
    fn lenses_with_changed_ids() {
        let names = pdata!("Image::ExifTool::Nikon::nikonLensIDs").to_sv();
        let lens = |id: &str| lens_id_conv(&id.into(), false, &names).map(|n| n.to_text().into_owned());
        let name = "AF Micro-Nikkor 55mm f/2.8";
        assert_eq!(lens("06 99 53 53 24 24 06 00").as_deref(), Some(name));
        for id in ["FF 54 53 53 24 24 06 00", "06 54 53 53 24 24 06 10"] {
            assert_eq!(lens(id), Some(format!("Unknown ({id}) {name} ?")));
        }
        for id in ["FF 99 53 53 24 24 06 00", "06 54 53 53 24 24 06 1", "12 34 56 78 9A BC DE F0"] {
            assert_eq!(lens(id), None);
        }
        // several lenses with the same ID
        assert_eq!(
            lens("2F 40 30 44 2C 34 29 02").as_deref(),
            Some("Tokina AF 235 II (AF 20-35mm f/3.5-4.5) or Tokina AF 193 (AF 19-35mm f/3.5-4.5)")
        );
        assert_eq!(lens_id_conv(&name.into(), true, &names), None);
    }

    #[test]
    fn serial_number_keys() {
        let mut et = ExifTool::new();
        assert_eq!(serial_key(&et, "3001234".into()).to_text(), "3001234");
        assert_eq!(serial_key(&et, "NO= 30059fcc".into()).to_text(), "96");
        assert_eq!(serial_key(&et, "".into()).to_text(), "96");
        assert!(serial_key(&et, Sv::Undef).is_undef());
        et.set("Model", "NIKON D50");
        assert_eq!(serial_key(&et, "D50".into()).to_text(), "34");
    }
}
