// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Canon.pm`: maker notes of Canon cameras, and the timed metadata of CR3 files.
//!
//! References: <http://www.wonderland.org/crw/>,
//! <http://homepage3.nifty.com/kamisaka/makernote/makernote_canon.htm>,
//! <https://github.com/lclevy/canon_cr3>

mod af;
mod lens;

pub use lens::{calc_sensor_diag, print_lens_id, Lens};
use lens::{lens_with_tc, print_lens_id_args};

use super::exif::arg;
use super::exif::lens::TagNumber;
use crate::engine::binary::{
    byte_order, format_size, get16u, get32u, read_value, set16, set32, set_byte_order, set_order, toggle_byte_order,
};
use crate::engine::binary_data::split_count;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::verbose::{hex_dump, DumpOpts};
use crate::engine::ExifTool;
use crate::perl::eval::Vars;
use crate::perl::regex::split_words;
use crate::perl::{num, warn, PStr, Sv};
use crate::write::values::reverse_lookup;
use crate::{psprintf, rx};
use std::cell::Cell;
use std::cmp::Ordering;
use std::thread::LocalKey;

crate::subs! { "Image::ExifTool::Canon" =>
    Process ProcessSerialData = process_serial_data;
    Process ProcessCMT3 = process_cmt3;
    Process ProcessExifInfo = process_exif_info;
    Process ProcessCTMD = process_ctmd;
    Process ProcessFilters = process_filters;
    Process ProcessVignettingCorr = process_vignetting_corr;
    Write WriteVignettingCorr = write_vignetting_corr;
    Write WriteCanon = write_canon;
    Val FindFirmVer = |et, a| find_firm_ver(et, &arg(a, 1).data(), arg(a, 2));
    Val SwapWords = |_, a| swap_words(arg(a, 0)).into();
    Val Validate = |_, a| validate(&arg(a, 0).data(), arg(a, 1).to_int(), a.get(2..).unwrap_or_default());
    Val ValidateAFInfo = |_, a| {
        let size = num::numify_named(arg(a, 2), "$size", "numeric lt (<)").to_int();
        i64::from(validate_af_info(&arg(a, 0).data(), arg(a, 1).to_int(), size)).into()
    };
    Val ReadODD = |et, a| read_odd(et, arg(a, 1)).map_or(Sv::Undef, Sv::bin);
    Val CameraISO = |et, a| camera_iso(et, arg(a, 0), arg(a, 1).truthy());
    Val PrintLensID = |_, a| print_lens_id_args(a).into();
    Val LensWithTC = |_, a| lens_with_tc(&arg(a, 0).to_pstr(), &TagNumber::new(arg(a, 1))).into();
    Val CalcSensorDiag = |et, _| calc_sensor_diag(et).map_or(Sv::Undef, Sv::Num);
    Val PrintFocalRange = |_, a| print_focal_range(arg(a, 0), arg(a, 1), arg(a, 2)).into();
    Val PrintAFPoints1D = |_, a| af::print_af_points_1d(arg(a, 0)).into();
    Val CanonEv = |_, a| canon_ev(arg(a, 0));
    Val CanonEvInv = |_, a| canon_ev_inv(arg(a, 0));
    Val AFTrackingHistory = |_, a| af::tracking_history(&arg(a, 0).data());
    Val AFTrackingHistory128 = |_, a| {
        let layout = Some(arg(a, 1)).filter(|v| v.truthy()).map(|v| num::numify_warn(v, "numeric eq (==)").to_int());
        af::tracking_history_128(&arg(a, 0).data(), layout.unwrap_or(0))
    };
}

// ---- value conversions ----------------------------------------------------------

/// `FindFirmVer($self, \$val, $lkup)`: recognize the firmware version in CameraInfo.
///
/// Returns the firmware and MPU version numbers and their offset. If there is a lookup for
/// the firmware by this offset then the CanonFirm and CanonFirmVer members are set too.
///
/// @perl Image::ExifTool::Canon::FindFirmVer
fn find_firm_ver(et: &mut ExifTool, data: &PStr, lookup: &Sv) -> Sv {
    let Some(c) = rx!(r"(\d+\.\d+\.\d+)[ \0]([0-9A-F]{2}([.(][.)a-zA-Z0-9]+)?)").captures(data) else {
        return Sv::Undef;
    };
    let offset = c.start();
    if lookup.truthy() {
        et.set("CanonFirmVer", c.pstr(1));
        let firm = lookup.get(&offset.to_string());
        if firm.truthy() {
            et.set("CanonFirm", firm);
        } else {
            et.warn("Unrecognized CameraInfo firmware version");
            et.set("CanonFirm", 0);
        }
    }
    psprintf!("%s %s at offset 0x%x", c.pstr(1), c.pstr(2), offset as i64).into()
}

/// `SwapWords($val)`: swap the 16-bit words of all 32-bit integers in a string.
///
/// @perl Image::ExifTool::Canon::SwapWords
fn swap_words(val: &Sv) -> PStr {
    if val.is_undef() {
        num::warn_undef("split");
    }
    let swap = |w: &PStr| {
        let word = Sv::from(w);
        num::check_number(&word, "$_", "right bitshift (>>)");
        let first = num::to_uv(&word);
        // (the first use of "inf" as an integer is different)
        let second = num::special(&word).map_or(first, num::f64_to_uv);
        let swapped = first >> 16 | second << 16;
        (swapped & 0xffff_ffff).to_string()
    };
    split_words(&val.to_pstr()).iter().map(swap).collect::<Vec<_>>().join(" ").into()
}

/// `Validate($dataPt, $offset, @vals)`: is the first 16-bit value of the data one of these?
/// (It is the length of the data in bytes.) Returns 1 or undef.
///
/// @perl Image::ExifTool::Canon::Validate
fn validate(data: &[u8], offset: i64, vals: &[Sv]) -> Sv {
    let Some(data) = usize::try_from(offset).ok().and_then(|p| data.get(p..)) else {
        return crate::perl::die("'x' outside of string in unpack".into());
    };
    let length = if data.len() < 2 { Sv::Undef } else { Sv::Int(get16u(data, 0)) };
    let is_length = |v: &Sv| {
        num::check_operands((v, "$val"), (&length, "$dataVal"), "numeric eq (==)");
        v.num_eq(&length)
    };
    if vals.iter().any(is_length) { Sv::Int(1) } else { Sv::Undef }
}

/// `ValidateAFInfo($dataPt, $offset, $size)`: does the CanonAFInfo data look valid?
///
/// @perl Image::ExifTool::Canon::ValidateAFInfo
fn validate_af_info(data: &[u8], offset: i64, size: i64) -> bool {
    if size < 24 {
        return false; // must be at least 24 bytes long (PowerShot Pro1)
    }
    let get = |pos: i64| get16u(data, offset + pos);
    // check NumAFPoints
    if data.len() as i64 - 1 <= offset {
        num::warn_undef_var("$af", "pattern match (m//)");
        return false;
    }
    if !matches!(get(0), 1 | 5 | 7 | 9 | 15 | 45 | 53) {
        return false;
    }
    let (w1, h1) = (get(4), get(6));
    if h1 == 0 || w1 == 0 {
        return false;
    }
    let f1 = w1 as f64 / h1 as f64;
    let is = |ratio: f64| (f1 - ratio).abs() < 0.01;
    // check for normal aspect ratio
    // (ZoomBrowser can modify this for rotated images, ref Joshua Bixby)
    if is(1.33) || is(1.67) || is(0.75) || is(0.60) {
        return true;
    }
    let (w2, h2) = (get(8), get(10));
    // compare aspect ratio with AF image size
    // (but the Powershot AFImageHeight is odd, hence the test above)
    if h2 == 0 || w2 == 0 || w1 == h1 {
        return false;
    }
    let f2 = w2 as f64 / h2 as f64;
    (1.0 - f1 / f2).abs() < 0.01 || (1.0 - f1 * f2).abs() < 0.01
}

/// `CameraISO($val, $inv)`: convert the CameraISO value, or convert it back.
///
/// @perl Image::ExifTool::Canon::CameraISO
fn camera_iso(et: &mut ExifTool, val: &Sv, inverse: bool) -> Sv {
    const NAMES: [(i64, &str); 8] = [
        (0, "n/a"),
        (14, "Auto High"), // (S3IS)
        (15, "Auto"),
        (16, "50"),
        (17, "100"),
        (18, "200"),
        (19, "400"),
        (20, "800"),
    ];
    if inverse {
        if val.is_undef() {
            num::warn_undef_var("$_[0]", "pattern match (m//)");
            return Sv::Undef;
        }
        let names = NAMES.iter().map(|&(k, v)| (k.to_string().into(), v.into())).collect();
        let found = reverse_lookup(et, val, &Sv::hash(names));
        return match found {
            Sv::Undef if crate::engine::convert::is_int(&val.to_pstr()) => Sv::Int((val.to_int() & 0x3fff) | 0x4000),
            v => v,
        };
    }
    let number = num::numify_named(val, "$val", "numeric ne (!=)");
    if number.num_eq(&Sv::Int(0x7fff)) {
        return Sv::Undef;
    }
    let warn_undef = |op: &str| {
        if val.is_undef() {
            num::warn_undef_var("$val", op);
        }
    };
    warn_undef("bitwise and (&)");
    let n = num::to_uv(&number);
    if n & 0x4000 != 0 {
        return Sv::uint(n & 0x3fff);
    }
    warn_undef("hash element");
    if let Some((_, name)) = NAMES.iter().find(|(k, _)| val.str_eq(k.to_string())) {
        return Sv::from(*name);
    }
    warn_undef("concatenation (.) or string");
    [b"Unknown (", &val.to_pstr()[..], b")"].concat().into()
}

/// `PrintFocalRange($short, $long, $scale)`: range of focal lengths, with an optional
/// scaling factor.
///
/// @perl Image::ExifTool::Canon::PrintFocalRange
fn print_focal_range(short: &Sv, long: &Sv, scale: &Sv) -> PStr {
    let scale = if scale.truthy() { scale } else { &Sv::Int(1) };
    num::check_operands((short, "$short"), (long, "$long"), "numeric eq (==)");
    num::check_number(scale, "$scale", "multiplication (*)");
    let scaled = |v: &Sv, name: &str| {
        if v.is_undef() {
            num::warn_undef_var(name, "multiplication (*)");
        }
        num::mul(v, scale)
    };
    if short.num_eq(long) {
        psprintf!("%.1f mm", scaled(short, "$short"))
    } else {
        psprintf!("%.1f - %.1f mm", scaled(short, "$short"), scaled(long, "$long"))
    }
}

/// `CanonEv($val)`: convert a hexadecimal EV of Canon (modulo 0x20) to a real number:
/// 0x00 is 0, 0x0c is 0.33333, 0x10 is 0.5, 0x14 is 0.66666, 0x20 is 1...
///
/// @perl Image::ExifTool::Canon::CanonEv
pub fn canon_ev(val: &Sv) -> Sv {
    let (sign, val) = split_sign(val, "$val", "bitwise and (&)", &NEGATED_VAL);
    let code = num::bitop(b'&', &val, &Sv::Int(0x1f));
    let whole = num::sub(&val, &code);
    // convert 1/3 and 2/3 codes
    let frac = match code.to_int() {
        0x0c => Sv::Num(32.0 / 3.0),
        0x14 => Sv::Num(64.0 / 3.0),
        // (the subtraction made it a floating point number if the other one is)
        _ if matches!(whole, Sv::Num(_)) => Sv::Num(code.to_num()),
        _ => code,
    };
    let ev = num::mul(&Sv::Int(sign), &num::add(&whole, &frac));
    num::div(&ev, &Sv::Int(0x20)).unwrap_or_default()
}

/// `CanonEvInv($num)`: convert a number to a hexadecimal EV of Canon.
///
/// @perl Image::ExifTool::Canon::CanonEvInv
pub fn canon_ev_inv(num: &Sv) -> Sv {
    let (sign, num) = split_sign(num, "$num", "int", &NEGATED_NUM);
    if num.is_undef() {
        num::warn_undef_var("$num", "subtraction (-)");
    }
    let val = num::int(&num);
    let frac = num::sub(&num, &val).to_num();
    let code = if (frac - 0.33).abs() < 0.05 {
        Sv::Int(0x0c)
    } else if (frac - 0.67).abs() < 0.05 {
        Sv::Int(0x14)
    } else {
        num::int(&Sv::Num(frac * 32.0 + 0.5))
    };
    num::mul(&Sv::Int(sign), &num::add(&num::mul(&val, &Sv::Int(0x20)), &code))
}

thread_local! {
    /// Sizes of the buffers that Perl keeps for the results of `-$val` and `-$num` in these two
    /// functions.
    static NEGATED_VAL: Cell<usize> = const { Cell::new(0) };
    static NEGATED_NUM: Cell<usize> = const { Cell::new(0) };
}

/// Make the number in a variable positive. Returns its sign and the new value. `op` is the operation that
/// uses the result, for its warnings: a string like "-1 -2 -3" becomes "+1 -2 -3", which isn't a number
/// either.
///
/// If Perl copies such a string for the result of `-$val`, it also copies the number that it had in the
/// comparison, and then only changes the sign in the string. It does that for short strings, and for all
/// that fit into the buffer which the operator has from earlier calls. Otherwise the buffer of the string
/// is shared at first, and the number is lost when the string is changed.
fn split_sign(val: &Sv, name: &str, op: &str, buffer: &'static LocalKey<Cell<usize>>) -> (i64, Sv) {
    /// Buffers with more than half of their bytes unused aren't shared, and the smallest one has 10.
    const MAX_COPIED: usize = 5;
    const MIN_BUFFER: usize = 10;

    num::check_number(val, name, "numeric lt (<)");
    if num::cmp(val, &Sv::Int(0)) != Some(Ordering::Less) {
        if val.is_undef() {
            num::warn_undef_var(name, op);
        }
        return (1, val.clone());
    }
    if let Some(n) = num::special(val) {
        // (the string isn't used any more)
        return (-1, Sv::Num(-n));
    }
    if let Sv::Str(s) = val {
        // (other strings become a number)
        if s.first() == Some(&b'-') && !num::looks_like_number(s) {
            let keeps_number = s.len() <= MAX_COPIED || s.len() < buffer.get();
            if s.len() >= buffer.get() {
                buffer.set((s.len() + 2).max(MIN_BUFFER));
            }
            if keeps_number {
                return (-1, val.clone());
            }
        }
    }
    let negated = num::neg(val);
    num::check_number(&negated, name, op);
    (-1, negated)
}

// ---- original decision data -----------------------------------------------------

/// `ReadODD($self, $offset)`: read the original decision data (variable length) from the
/// file.
///
/// @perl Image::ExifTool::Canon::ReadODD
pub fn read_odd(et: &mut ExifTool, offset: &Sv) -> Option<PStr> {
    let raf = et.raf.clone().filter(|_| offset.truthy())?;
    let pos = raf.tell();
    // the data block is a variable length and starts with 0xffffffff
    // followed a 4-byte (int32u) version number
    let start = if raf.seek_to(offset) { raf.read_exact(8) } else { None };
    let mut warning = "Invalid original decision data".to_string();
    if let Some(start) = start.filter(|d| rx!(r"^\xff{4}.\0\0"; "s").is_match(d)) {
        // must set byte order in case it is different than current byte order
        // (we could be reading this after byte order was changed)
        let old_order = byte_order();
        let mut version = get32u(&start, 4);
        if version > 20 {
            toggle_byte_order();
            version = i64::from((version as u32).swap_bytes());
        }
        let data = match version {
            // 1Ds (big endian), 5D/20D (little endian)
            1 | 2 => read_odd_records(&raf, start),
            // newer models (little endian)
            3 => read_odd_blocks(&raf, start),
            _ => {
                warning = format!("Unsupported original decision data version {version}");
                None
            }
        };
        set_order(old_order);
        if let Some(data) = data {
            if et.options.html_dump.truthy() {
                et.hdump(offset.to_int(), data.len() as i64, "[OriginalDecisionData]", None, 0, None);
            }
            raf.seek(pos, 0); // restore original file position
            return Some(data);
        }
    }
    et.warn(warning);
    raf.seek(pos, 0); // restore original file position
    None
}

/// The rest of original decision data with version 1 or 2, which is structured as follows:
///
/// - 4 bytes: all 0xff
/// - 4 bytes: version number (=1 or 2)
/// - 20 bytes: sha1
/// - 4 bytes: record count
///
/// and for each record:
///
/// - 4 bytes: record number (beginning at 0)
/// - 4 bytes: block offset
/// - 4 bytes: block length
/// - 20 bytes: block sha1
fn read_odd_records(raf: &Raf, start: PStr) -> Option<PStr> {
    let header = raf.read_exact(24)?;
    let count = get32u(&header, 20);
    // read all records if the count is reasonable
    if !(1..20).contains(&count) {
        return None;
    }
    let records = raf.read_exact(count * 32)?;
    Some([start, header, records].concat().into())
}

/// The rest of original decision data with version 3, which is structured as follows:
///
/// - 4 bytes: all 0xff
/// - 4 bytes: version number (=3)
/// - 24 bytes: sha1 A length (=20) + sha1 A
/// - 24 bytes: sha1 B length (=20) + sha1 B
/// - 4 bytes: length of remaining data (including this length word!)
/// - 8 bytes: salt length (=4) + salt ?
/// - 4 bytes: unknown (=3)
/// - 4 bytes: size of file
/// - 4 bytes: unknown (=1 for most models, 2 for 5DmkII)
/// - 4 bytes: unknown (=1)
/// - 4 bytes: unknown (always the same for a given firmware version)
/// - 4 bytes: unknown (random)
/// - 4 bytes: record count
///
/// for each record:
///
/// - 4 bytes: record number (beginning at 1)
/// - 8 bytes: salt length (=4) + salt ?
/// - 24 bytes: sha1 length (=20) + sha1
/// - 4 bytes: block count, and for each block:
///   - 4 bytes: block offset
///   - 4 bytes: block length
///
/// followed by zero padding to end of ODD data (~72 bytes)
fn read_odd_blocks(raf: &Raf, start: PStr) -> Option<PStr> {
    let mut data = start.into_vec();
    for i in 0..3 {
        let word = raf.read_exact(4)?;
        let mut len = get32u(&word, 0);
        // (the data length includes the length word itself - doh!)
        if i == 2 && len >= 4 {
            len -= 4;
        }
        // make sure records are a reasonable size (<= 64kB)
        if len > 0x10000 {
            return None;
        }
        data.extend_from_slice(&word);
        data.extend_from_slice(&raf.read_exact(len)?);
    }
    Some(data.into())
}

// ---- directories ------------------------------------------------------------------

/// Process a serial stream of binary data.
///
/// The IDs of the tags are consecutive indices beginning at 0, and the corresponding
/// values must be contiguous in memory. "Unknown" tags must be used to skip padding or
/// unknown values. (This does not yet extract rational values.)
///
/// @perl Image::ExifTool::Canon::ProcessSerialData
fn process_serial_data(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // temporarily set Unknown option so GetTagInfo() will return existing unknown tags
    // (require to maintain serial data synchronization)
    let unknown = et.set_option("Unknown", 1);
    // but disable unknown tag generation (because processing ends when we run out of tags)
    et.no_unknown = true;
    et.verbose_dir("SerialData", None, dir.dir_len);
    let mut serial = SerialData { dir, table, vals: Vec::new(), pos: 0 };
    while serial.process_next(et, unknown.truthy()).is_some() {}
    et.set_option("Unknown", unknown); // restore Unknown option
    et.no_unknown = false;
    1
}

/// State of [`process_serial_data`].
struct SerialData<'a> {
    dir: &'a DirInfo,
    table: Table,
    /// Values by index.
    vals: Vec<Sv>,
    /// Position of the next value in the directory.
    pos: i64,
}

impl SerialData<'_> {
    /// Process the next value. Returns `None` at the end.
    fn process_next(&mut self, et: &mut ExifTool, unknown: bool) -> Option<()> {
        let index = self.vals.len() as i64;
        let size = self.dir.len();
        if !self.table.contains(index) || self.pos > size {
            return None;
        }
        let tag = et.get_tag_info(self.table, index)?;
        let (format, count) = self.format(et, &tag, size)?;
        let len = format_size(&format).max(1) * count;
        if self.pos + len > size {
            return None;
        }
        let data = self.dir.data();
        let start = self.pos + self.dir.start();
        let val = read_value(&data, start, &format, Some(count), Some(size - self.pos)).defined()?;
        if et.options.verbose.truthy() {
            let parms = Parms {
                index: Some(index),
                table: Some(self.table),
                value: Some(val.clone()),
                data_pt: Some(data.clone()),
                size: Some(len),
                start: Some(start),
                addr: Some(start + self.dir.base() + self.dir.pos()),
                format: Some(format.clone()),
                count: Some(count),
                ..Parms::default()
            };
            et.verbose_info(Some(&TagId::Int(index)), Some(&tag), &parms);
        }
        self.vals.push(val.clone());
        if let Some(sub) = tag.sub_dir() {
            if let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) {
                let data = val.to_pstr();
                let mut dir = DirInfo {
                    data_pos: Some(self.dir.pos() + self.pos),
                    data_len: None,
                    ..DirInfo::from_data(data)
                };
                et.process_directory(&mut dir, sub_table);
            }
        } else if (tag.unknown() == 0 || unknown) && count != 0 {
            // (don't extract zero-length information)
            if let Some(key) = et.found_tag(&tag, val) {
                let (save_format, save_bin) = (et.options.save_format.truthy(), et.options.save_bin.truthy());
                if save_format || save_bin {
                    let extra = et.tag_extra.entry(key).or_default();
                    if save_format {
                        extra.g6 = Some(format);
                    }
                    if save_bin {
                        extra.bin_val = Some(data.substr(start, len));
                    }
                }
            }
        }
        self.pos += len;
        Some(())
    }

    /// Format and count of the next value.
    fn format(&self, et: &mut ExifTool, tag: &TagRef, size: i64) -> Option<(PStr, i64)> {
        let Some(format) = tag.format().filter(|f| Sv::from(f).truthy()) else {
            // get default format ('int8u' unless specified)
            return Some((self.table.format().unwrap_or_else(|| "int8u".into()), 1));
        };
        if let Some((name, count)) = split_count(&format) {
            // evaluate count to allow count to be based on previous values
            let mut vars = Vars::et();
            let vals = self.vals.iter().enumerate().map(|(i, v)| (i.to_string().into(), v.clone()));
            vars.set_hash("val", vals.collect());
            vars.set("size", size);
            return match et.run_src(&count.into(), &mut vars) {
                Ok(n) => Some((name.into(), n.to_int())),
                Err(e) => {
                    warn(format!("Format {}: {e}", tag.name()));
                    None
                }
            };
        }
        // allow string with no specified count to run to end of block
        let count = if format == "string" { (size - self.pos).max(0) } else { 1 };
        Some((format, count))
    }
}

/// Read CMT3 maker notes from CR3 file.
///
/// @perl Image::ExifTool::Canon::ProcessCMT3
fn process_cmt3(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // extract the static maker notes to copying to other file types if requested
    // Note: this won't copy makernotes in the timed metadata since these are stored
    // separately, but the only records they have that aren't in the static maker notes
    // (for the M50) are: ColorData9, Flavor, CanonCameraInfoUnknown,
    // VignettingCorrUnknown, Canon_0x4033 and Canon_0x402e
    let wanted = et.options.maker_notes.truthy() || et.is_requested("MakerNoteCanon");
    if wanted && dir.dir_len.unwrap_or(0) > 8 {
        let mut data = dir.data();
        // remove old (unused) trailer
        if let Some(d) = rx!(r"(II\x2a\0|MM\0\x2a)\0{4,10}$").replace(&data, |_| PStr::EMPTY) {
            dir.data_pt = Some(d.clone());
            data = d;
        }
        // remove TIFF header and append as the Canon makernote trailer
        // (so offsets will be interpreted correctly)
        let val = [data.substr(8, data.len() as i64), data.substr(0, 8)].concat();
        if let Some(tag) = uuid_table().info("CMT3") {
            et.found_tag(&tag, Sv::bin(val));
        }
    }
    et.call_process(&find_code("Image::ExifTool::ProcessTIFF"), dir, table)
}

/// `%Image::ExifTool::Canon::uuid`: the metadata of a CR3 file.
fn uuid_table() -> Table {
    table("Canon::uuid")
}

/// Process CTMD EXIF information: TIFF-format EXIF/MakerNote records.
///
/// @perl Image::ExifTool::Canon::ProcessExifInfo
fn process_exif_info(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let dir_len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64 - start);
    let end = start + dir_len;
    let mut pos = start;
    while pos + 8 < end {
        let len = get32u(&data, pos);
        let id = get32u(&data, pos + 4);
        // test size/tag for valid ExifInfo (not EXIF in CRM files)
        if len < 8 || pos + len > end || !table.contains(id) {
            break;
        }
        if pos == start {
            et.verbose_dir("ExifInfo", None, Some(dir_len));
        }
        let parms = Parms {
            base: Some(dir.base() + pos + 8), // base for TIFF pointers
            data_pos: Some(-(pos + 8)),       // (relative to Base)
            ..Parms::at(&data, pos + 8, len - 8)
        };
        et.handle_tag_with(table, id, Sv::Undef, parms);
        pos += len;
    }
    1
}

/// Process Canon Timed MetaData.
///
/// @perl Image::ExifTool::Canon::ProcessCTMD
fn process_ctmd(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let base = dir.base();
    let dir_len = data.len() as i64;
    let mut pos = 0;
    set_byte_order("II");
    while pos + 6 < dir_len {
        let size = get32u(&data, pos);
        let id = get16u(&data, pos + 4);
        // what is the meaning of the 6-byte header of these records?:
        //  type 1 - 00 00 00 01 zz zz - TimeStamp(CR3/CRM); zz=00(CR3),ff(CRM)
        //  type 3 - 00 00 00 01 zz zz - ? "ff ff ff ff"; zz=00(CR3),ff(CRM)
        //  type 4 - 00 00 00 01 ff ff - FocalInfo(CR3/CRM)
        //  type 5 - 00 00 00 01 ff ff - ExposureInfo(CR3/CRM)
        //  type 6 - 00 04 00 01 ff ff - ? "03 04 00 80 e0 15 ff ff"(CRM) [0x15e0 = ColorTemperature?]
        //  type 7 - xx yy 00 01 ff ff - ExifIFD + MakerNotes(CR3), ?(CRM); xxyy=0101(CR3),0004(CRM)
        //  type 8 - 01 yy 00 01 ff ff - MakerNotes(CR3), ?(CRM); yy=01(CR3),04(CRM)
        //  type 9 - 01 yy 00 01 ff ff - MakerNotes(CR3), ?(CRM); yy=01(CR3),00(CRM)
        //  type 10- 01 00 00 01 ff ff - ? (CRM)
        //  type 11- 01 00 00 01 ff ff - ? (CRM)
        // --> maybe yy == 01 for ExifInfo?
        if size < 12 {
            et.warn("Short CTMD record");
            break;
        }
        if pos + size > dir_len {
            et.warn("Truncated CTMD record");
            break;
        }
        et.verbose_dir(format!("CTMD type {id}"), None, Some(size - 6));
        if et.verbose() > 2 {
            // dump 6-byte header
            let opts = DumpOpts {
                start: pos + 6,
                len: Some(6),
                addr: Some(base + pos + 6),
                prefix: et.indent.clone(),
                ..DumpOpts::default()
            };
            hex_dump(&data, &opts, &et.options.text_out);
        }
        if table.contains(id) {
            let parms = Parms { base: dir.base, ..Parms::at(&data, pos + 12, size - 12) };
            et.handle_tag_with(table, id, Sv::Undef, parms);
        } else {
            let opts = DumpOpts { start: pos + 12, len: Some(size - 12), data_pos: base, ..DumpOpts::default() };
            et.verbose_dump(&data, opts);
        }
        pos += size;
    }
    if pos != dir_len {
        et.warn_minor("Error parsing Canon CTMD data", 1);
    }
    1
}

/// Process a creative filter data.
///
/// @perl Image::ExifTool::Canon::ProcessFilters
fn process_filters(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let dir_len = dir.dir_len.unwrap_or(0);
    let end = pos + dir_len;
    if dir_len < 8 {
        return 0;
    }
    let num_filters = get32u(&data, pos + 4);
    et.verbose_dir("Creative Filter", Some(num_filters), None);
    pos += 8;
    let mut err = None;
    for i in 0..num_filters {
        // read filter structure:
        // 4 bytes - filter number
        // 4 bytes - filter data length
        // 4 bytes - number of parameters:
        // |  4 bytes - parameter ID
        // |  4 bytes - parameter value count
        // |  4 bytes * count - parameter values (NC)
        if pos + 12 > end {
            err = Some(format!("Truncated data for filter {i}"));
            break;
        }
        let filter = get32u(&data, pos); // (is this an index or an ID?)
        let size = get32u(&data, pos + 4);
        let num_params = get32u(&data, pos + 8);
        let next = pos + 4 + size;
        if next > end {
            err = Some(format!("Invalid size ({size}) for filter {i}"));
            break;
        }
        et.verbose_dir(format!("Filter {filter}"), Some(num_params), Some(size));
        pos += 12;
        for j in 0..num_params {
            if pos + 12 > end {
                err = Some(format!("Truncated data for filter {i} param {j}"));
                break;
            }
            let id = get32u(&data, pos);
            let count = get32u(&data, pos + 4);
            pos += 8;
            if pos + 4 * count > end {
                err = Some(format!("Truncated value for filter {i} param {j}"));
                break;
            }
            let val = read_value(&data, pos, "int32s", Some(count), Some(4 * count));
            let parms = Parms { data_pos: Some(dir.pos()), ..Parms::at(&data, pos, 4 * count) };
            et.handle_tag_with(table, id, val, parms);
            pos += 4 * count;
        }
        pos = next; // step to next filter
    }
    if let Some(e) = err {
        et.warn_minor(e, 1);
    }
    1
}

// ---- lens correction data -----------------------------------------------------------

/// Where the variable tags of the VignettingCorr table are: for each of
/// VignettingCorrParams, DistortionCorrAxis, DistortionCorrParams and
/// DistortionCorrParams2 the offset in units of int16, and the number of values.
type CurveLayout = [Option<(i64, i64)>; 4];

/// Set up the VignettingCorr tag table to process the lens-correction curves from the
/// tag 0x4015 LensPacket.
///
/// The static VignettingCorr table decodes only the ~26-byte header. This routine sets
/// parameters of the variable tags for the per-shot distortion and peripheral-illumination
/// curves.
///
/// @perl Image::ExifTool::Canon::SetupVignettingCorr
fn setup_vignetting_corr(et: &mut ExifTool, dir: &DirInfo, table: Table) {
    let data = dir.data();
    let start = dir.start();
    let size = dir.len();
    // DATAMEMBER elements 1-4 are tag ID's of the variable tags
    let ids = table.id_list("DATAMEMBER");
    let tag = |i: usize| ids.get(i).and_then(|id| table.entry(id)).and_then(|e| e.single().cloned());
    let layout = if size < 200 { None } else { Packet { data: &data, start, size }.layout(&et.str("Model")) };
    let Some(layout) = layout else {
        // ignore all variable tags by setting $varSize past end of record
        if let Some(t) = tag(0) {
            t.set("Hook", "$varSize = 1000000");
        }
        return;
    };
    // adjust tag offsets and sizes accordingly before processing the binary data:
    for i in 0..ids.len() {
        let Some(this) = tag(i) else { continue };
        let next = tag(i + 1);
        if let Some((offset, count)) = layout.get(i).copied().flatten() {
            let id = ids.get(i + 1).and_then(TagId::as_int);
            // (an ID is missing for the last curve of the EOS R6 in one of the tables. Perl uses an
            // empty ID, and adds a tag without name to the table)
            if id.is_none() {
                num::warn_undef("subtraction (-)");
                num::warn_undef("hash element");
                num::warn_undef("hash element");
            }
            this.set("Hook", format!("$varSize = {}", (offset - id.unwrap_or(0)) * 2));
            let next = next.or_else(|| table.info("")).unwrap_or_else(|| {
                let unnamed: TagRef = TagInfo::new("").into();
                table.insert("", unnamed.clone());
                unnamed
            });
            next.set("Format", format!("int16s[{count}]"));
            next.delete("RawConv");
            continue;
        }
        this.set("Hook", "$varSize += 0");
        // the data block doesn't contain this tag, so ignore this one tag
        // by reading a simple integer and disposing of it via RawConv
        if let Some(next) = next {
            next.set("Format", "int16s");
            next.set("RawConv", "undef");
        }
    }
}

/// Lens-correction data, which comes in four structural layouts.
///
/// The leading "version" byte is constant per body but does not identify the layout (eg. the
/// R6 always writes 96, yet uses it for FLAT2 with RF lenses and the 4th layout with adapted
/// EF lenses), so the layout is recognized by structure and confirmed by the 16384 distortion
/// center. The three "flat/wrapped" layouts store, at their own int16 offsets, an axis of N
/// ascending radius knots, a distortion curve (center 16384 + N samples, sample/16384 =
/// source/corrected radius ratio) and an illumination curve (center 8191 + N samples,
/// sample/8192 = relative illumination); N is variable (12..22 seen), found from the
/// ascending axis run.
struct Packet<'a> {
    data: &'a [u8],
    start: i64,
    size: i64,
}

impl Packet<'_> {
    /// 16-bit value by its index.
    fn get(&self, index: i64) -> i64 {
        get16u(self.data, self.start + index * 2)
    }

    fn contains(&self, index: i64) -> bool {
        (index + 1) * 2 <= self.size
    }

    /// Is this index in bounds, with the distortion unity center (16384)?
    fn is_center(&self, index: i64) -> bool {
        self.contains(index) && self.get(index) == 16384
    }

    fn layout(&self, model: &[u8]) -> Option<CurveLayout> {
        // classify the layout by structure (int16 offsets from the packet start). The version
        // byte is unreliable - eg. v96 is FLAT2 on the R3 but the 4th layout on the R6 - so we
        // key on structure and confirm each layout by its distortion center actually being 16384.
        let flat = self.get(1) == self.size; // stored size (== byte size for the flat layouts)
        let wrapped = self.get(2) == 352;
        let gap = self.get(8) == 0; // 0 only when the v0 "0,0" header gap is present
        if wrapped && self.is_center(545) {
            self.flat_layout([246, 523, 545], 22) // WRAPPED (v2/v3/v4)
        } else if flat && !gap && self.is_center(366) {
            self.flat_layout([67, 183, 366], 40) // FLAT2 (v80/v96/v97)
        } else if flat && gap && self.is_center(368) {
            self.flat_layout([69, 185, 368], 16) // V0FLAT (v0)
        } else if flat
            && rx!(r"EOS R6$").is_match(model)
            && self.get(0) & 0xff == 96
            && self.is_center(416)
            && (5..=25).contains(&self.get(415))
        {
            self.r6_layout()
        } else {
            None
        }
    }

    /// One of the first three layouts: offsets of the illumination curve, the axis and the
    /// distortion curve, and the maximum number of knots.
    fn flat_layout(&self, offsets: [i64; 3], max: i64) -> Option<CurveLayout> {
        let [illumination, axis, distortion] = offsets;
        // count the ascending knot run (variable knot count)
        let mut n = 0;
        let mut prev = 0;
        while n < max && self.contains(axis + n) {
            let knot = self.get(axis + n);
            if knot <= prev {
                break;
            }
            prev = knot;
            n += 1;
        }
        // publish the profile (the classifier already confirmed the 16384 unity center)
        let ok = n >= 4 && self.contains(distortion + n);
        ok.then_some([Some((illumination, n + 1)), Some((axis, n)), Some((distortion, n + 1)), None])
    }

    /// 4th "summary + full block" layout, for the original EOS R6 only. So far this layout has
    /// only been seen on the R6 with adapted EF lenses; we have no sample proving any other
    /// R-series body uses it, so we do not fire on them.
    ///
    /// After a low-res summary header the full block is: an entry count (index 415), then TWO
    /// distortion-domain curves, then the axis. How the two curves combine into the geometric
    /// distortion is NOT established (summing their deviations from 16384 comes close on one
    /// EF 24-70 sample set but is not exact), so both curves are extracted as stored. Offsets
    /// are located adaptively from the count; the 16384 centers and the ascending axis guard
    /// against a wrong read. Vignetting in this layout is only a low-res summary on a separate
    /// axis, so it is not extracted.
    fn r6_layout(&self) -> Option<CurveLayout> {
        let skip_zeros = |mut index: i64| {
            while self.contains(index) && self.get(index) == 0 {
                index += 1;
            }
            index
        };
        let count = self.get(415); // entry count (= knots + 1)
        let curve1 = 416; // first curve (center + knots)
        let curve2 = skip_zeros(curve1 + count); // second curve (after zero padding)
        let axis = skip_zeros(curve2 + count); // axis (after zero padding)
        let knots = count - 1;
        let ok = knots >= 4
            && self.is_center(curve2)
            && (axis + knots) * 2 <= self.size
            && self.get(axis) > 0
            && self.get(axis + 1) > self.get(axis);
        ok.then_some([None, Some((axis, knots)), Some((curve1, count)), Some((curve2, count))])
    }
}

/// Decode the lens-correction curves from the tag 0x4015 LensPacket.
///
/// @perl Image::ExifTool::Canon::ProcessVignettingCorr
fn process_vignetting_corr(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    setup_vignetting_corr(et, dir, table);
    et.process_binary_data(dir, table)
}

/// Write the lens-correction curves from the tag 0x4015 LensPacket.
///
/// @perl Image::ExifTool::Canon::WriteVignettingCorr
fn write_vignetting_corr(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    setup_vignetting_corr(et, dir, table);
    et.call_write(&find_code("Image::ExifTool::WriteBinaryData"), dir, table)
}

/// Write Canon maker notes.
///
/// @perl Image::ExifTool::Canon::WriteCanon
fn write_canon(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    let data = et.call_write(&find_code("Image::ExifTool::Exif::WriteExif"), dir, table)?;
    // add footer which is written by some Canon models (format of a TIFF header)
    match &dir.fixup {
        Some(fixup) if !data.is_empty() => {
            let data = [&data[..], byte_order().name().as_bytes(), &set16(42), &set32(0)].concat();
            fixup.add(data.len() as i64 - 4);
            Some(data.into())
        }
        _ => Some(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::Order;

    /// Results for several numbers, separated by spaces.
    fn all(f: impl Fn(&Sv) -> Sv, vals: &[f64]) -> String {
        vals.iter().map(|&v| f(&Sv::Num(v)).to_text()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn exposure_values() {
        assert_eq!(
            all(canon_ev, &[0.0, 12.0, 16.0, 20.0, 32.0, 44.0, -20.0, -3.0, 95.0, 1.5, 84.0]),
            "0 0.333333333333333 0.5 0.666666666666667 1 1.33333333333333 -0.666666666666667 -0.09375 \
             2.96875 0.046875 2.66666666666667"
        );
        assert_eq!(
            all(canon_ev_inv, &[0.0, 0.33, 0.3333, 0.5, 0.67, 1.0, 1.3, -0.67, -2.5, 3.1, 10.97]),
            "0 12 12 16 20 32 44 -20 -80 99 351"
        );
    }

    #[test]
    fn values_that_are_not_numbers() {
        // result, and the warnings
        let show = |f: &dyn Fn(&Sv) -> Sv, val: &str| {
            let (result, warnings) = crate::perl::collect_warnings(|| f(&val.into()));
            let warnings = warnings.iter().map(|w| w.to_text().trim_end().to_owned()).collect::<Vec<_>>();
            [result.to_text(), warnings.join("; ")].join(" | ")
        };
        let iso = |v: &Sv| camera_iso(&mut ExifTool::new(), v, false);
        let swap = |v: &Sv| swap_words(v).into();
        let tests: [(&dyn Fn(&Sv) -> Sv, &str, &str); 18] = [
            (&canon_ev, "abc", "0 | Argument \"abc\" isn't numeric in numeric lt (<)"),
            (&canon_ev, "1 2 3", "0.03125 | Argument \"1 2 3\" isn't numeric in numeric lt (<)"),
            (
                &canon_ev,
                "-1 -2 -3",
                "-0.03125 | Argument \"-1 -2 -3\" isn't numeric in numeric lt (<); \
                 Argument \"+1 -2 -3\" isn't numeric in bitwise and (&)",
            ),
            // (Perl keeps the number of short strings, and of longer ones from the second time on)
            (&canon_ev, "-1 -2 -3", "0.03125 | Argument \"-1 -2 -3\" isn't numeric in numeric lt (<)"),
            (&canon_ev, "-1 2", "0.03125 | Argument \"-1 2\" isn't numeric in numeric lt (<)"),
            (&canon_ev, " -1 2", "-0.03125 | Argument \" -1 2\" isn't numeric in numeric lt (<)"),
            (&canon_ev, "inf", "Inf | "),
            (&canon_ev, "-inf", "-Inf | "),
            (
                &canon_ev_inv,
                "-1 -2 -3",
                "-32 | Argument \"-1 -2 -3\" isn't numeric in numeric lt (<); \
                 Argument \"+1 -2 -3\" isn't numeric in int",
            ),
            (&canon_ev_inv, "", "0 | Argument \"\" isn't numeric in numeric lt (<)"),
            (&iso, "abc", "Unknown (abc) | Argument \"abc\" isn't numeric in numeric ne (!=)"),
            (&iso, "-1 -2 -3", "16383 | Argument \"-1 -2 -3\" isn't numeric in numeric ne (!=)"),
            (&iso, "inf", "16383 | "),
            (&iso, "-inf", "Unknown (-inf) | "),
            (&swap, "abc 1", "0 65536 | Argument \"abc\" isn't numeric in right bitshift (>>)"),
            (&swap, "-1 2", "4294967295 131072 | "),
            (&swap, "33.5 +5", "2162688 327680 | "),
            (&swap, "", " | "),
        ];
        for (f, val, expected) in tests {
            assert_eq!(show(f, val), expected, "{val}");
        }
    }

    #[test]
    fn af_info_is_validated() {
        set_order(Order::Big);
        let valid = |vals: &[i64]| {
            let mut d: Vec<u8> = vals.iter().flat_map(|&v| set16(v)).collect();
            d.resize(24, 0);
            validate_af_info(&d, 0, 24)
        };
        assert!(valid(&[9, 0, 4000, 3000]));
        assert!(valid(&[9, 0, 3000, 4000]));
        assert!(!valid(&[9, 0, 3000, 3000, 3000, 3000]));
        assert!(!valid(&[8, 0, 4000, 3000]));
        assert!(valid(&[45, 0, 3504, 2336, 3504, 2336]));
        assert!(valid(&[45, 0, 3504, 2336, 2336, 3504]));
        assert!(!valid(&[45, 0, 3504, 2336, 0, 3504]));
        assert!(!valid(&[45, 0, 3504, 2336, 3504, 1000]));
        assert!(!validate_af_info(&[0, 9, 0, 0, 15, 160, 11, 184], 0, 22));
    }

    #[test]
    fn camera_iso_values() {
        let mut et = ExifTool::new();
        let mut iso = |n: i64| camera_iso(&mut et, &Sv::Int(n), false).to_text();
        assert_eq!(
            [0, 14, 15, 16, 20, 21, 0x7fff, 0x4000 + 400, -1].map(&mut iso),
            ["n/a", "Auto High", "Auto", "50", "800", "Unknown (21)", "", "400", "16383"]
        );
        let mut raw = |v: &str| camera_iso(&mut et, &v.into(), true).to_text();
        assert_eq!(
            ["n/a", "Auto", "Auto High", "auto h", "50", "100", "800", "5"].map(&mut raw),
            ["0", "15", "14", "14", "16", "17", "20", "16"]
        );
        assert_eq!(["320", "20000", "Unknown (33)", "foo"].map(&mut raw), ["16704", "20000", "33", ""]);
    }

    #[test]
    fn focal_ranges() {
        let print = |s: f64, l: f64, scale: Sv| print_focal_range(&s.into(), &l.into(), &scale);
        assert_eq!(print(18.0, 55.0, Sv::Undef), "18.0 - 55.0 mm");
        assert_eq!(print(50.0, 50.0, Sv::Undef), "50.0 mm");
        assert_eq!(print(18.0, 55.0, 1.6.into()), "28.8 - 88.0 mm");
        assert_eq!(print(50.0, 50.0, 1.6.into()), "80.0 mm");
        // (a product of whole numbers has no negative zero)
        assert_eq!(print(-0.0, -2.5, Sv::Undef), "0.0 - -2.5 mm");
        assert_eq!(print(-0.0, -2.5, 1.5.into()), "-0.0 - -3.8 mm");
    }

    #[test]
    fn firmware_versions() {
        let mut et = ExifTool::new();
        let mut find = |data: &str, lookup: Sv| find_firm_ver(&mut et, &data.into(), &lookup).to_text();
        assert_eq!(find("abc1.0.4 A3(2.b)\0xyz", Sv::Undef), "1.0.4 A3(2.b) at offset 0x3");
        assert_eq!(find("11.0.123 A3zz1.1.1 00", Sv::Undef), "11.0.123 A3 at offset 0x0");
        assert_eq!(find("1.0 A3", Sv::Undef), "");
        let lookup = |offset: &str| Sv::hash([(offset.into(), Sv::Int(5))].into_iter().collect());
        assert_eq!(find("abc1.0.4\0A3.17\0xyz", lookup("3")), "1.0.4 A3.17 at offset 0x3");
        assert_eq!((et.int("CanonFirm"), et.str("CanonFirmVer")), (5, "1.0.4".into()));
        find_firm_ver(&mut et, &"abc1.0.4\0A3.17\0xyz".into(), &lookup("4"));
        assert_eq!(et.int("CanonFirm"), 0);
        assert_eq!(et.raw_value("Warning").to_pstr(), "Unrecognized CameraInfo firmware version");
    }

    #[test]
    fn words_are_swapped() {
        assert_eq!(
            swap_words(&"1 65536 4294967295 305419896 -1 4294967296".into()),
            "65536 1 4294967295 1450709556 4294967295 65536"
        );
    }
}
