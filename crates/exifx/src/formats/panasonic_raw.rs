// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PanasonicRaw.pm`.
//!
//! `PatchRawDataOffset` is in `write/exif/offsets.rs`.

use crate::engine::binary::{byte_order, get16u, get8u, put16, set_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{PStr, Sv};

// ---- lens distortion --------------------------------------------------------------------

/// Bytes of the distortion information that are covered by each checksum (start, number and
/// increment), and the position of the checksum.
const CHECKSUMS: [([i64; 3], i64); 4] =
    [([4, 12, 1], 2), ([16, 12, 1], 28), ([2, 14, 2], 0), ([3, 14, 2], 30)];

/// Checksum algorithm for lens distortion correction information.
///
/// @perl Image::ExifTool::PanasonicRaw::Checksum
fn checksum(data: &[u8], start: i64, num: i64, inc: i64) -> i64 {
    (0..num).fold(0, |sum, i| (73 * sum + get8u(data, start + i * inc)) % 0xffef)
}

/// Read lens distortion information.
///
/// @perl Image::ExifTool::PanasonicRaw::ProcessDistortionInfo
fn process_distortion_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let size = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    if size == 32 {
        // verify the checksums (ref 3)
        let diff = |&([from, num, inc], pos): &([i64; 3], i64)| {
            checksum(&data, start + from, num, inc) ^ get16u(&data, start + pos)
        };
        // (errors that cancel each other out aren't found because the results are combined)
        if CHECKSUMS.iter().map(diff).fold(0, |a, b| a ^ b) != 0 {
            et.warn_minor("Invalid DistortionInfo checksum", 1);
        }
    } else {
        et.warn_minor("Invalid DistortionInfo", 1);
    }
    et.process_binary_data(dir, tags)
}

/// Write lens distortion information.
///
/// @perl Image::ExifTool::PanasonicRaw::WriteDistortionInfo
fn write_distortion_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    let data = et.write_binary_data(dir, tags);
    match data {
        Some(data) if data.len() == 32 => {
            // fix checksums (ref 3)
            let mut data = data.into_vec();
            for ([from, num, inc], pos) in CHECKSUMS {
                put16(checksum(&data, from, num, inc), &mut data, pos);
            }
            Some(data.into())
        }
        data => {
            et.warn_minor("Error wriing DistortionInfo", 1);
            data
        }
    }
}

// ---- JpgFromRaw --------------------------------------------------------------------------------

/// Data of the embedded JPEG image. The start of the directory is non-zero in RW2 and RWL
/// images that were converted to DNG.
fn jpeg_data(dir: &DirInfo) -> PStr {
    let data = dir.data();
    match dir.start() {
        0 => data,
        // (this is a bitwise "or" in the original too, so the length may be too large)
        start => data.substr(start, dir.dir_len.unwrap_or(0) | (data.len() as i64 - start)),
    }
}

/// Set the file type while the embedded JPEG image is processed.
fn set_types(et: &mut ExifTool, file_type: &str, tiff_type: impl Into<Sv>) {
    et.set("FILE_TYPE", file_type);
    et.set("TIFF_TYPE", tiff_type);
}

/// Write meta information to the JpgFromRaw of a Panasonic RAW, RW2 or RWL image. Returns the
/// updated image data.
///
/// @perl Image::ExifTool::PanasonicRaw::WriteJpgFromRaw
fn write_jpg_from_raw(et: &mut ExifTool, dir: &mut DirInfo, _tags: Table) -> Option<PStr> {
    let data = jpeg_data(dir);
    let order = byte_order();
    let tiff_type = et.get("TIFF_TYPE"); // RAW, RW2 or RWL
    let out = OutFile::mem();
    let mut d = DirInfo { out_file: Some(out.clone()), ..DirInfo::from_raf(&Raf::from_data(data.clone())) };
    et.base = dir.data_pos.unwrap_or(0);
    set_types(et, "JPEG", "JPEG");
    // use a specialized map so we don't write XMP or IPTC (or other junk) into the JPEG
    let edit_dirs = et.w.edit_dirs.clone();
    let add_dirs = et.w.add_dirs.clone();
    if let Some(map) = pdata!("PanasonicRaw.pm/jpgFromRawMap").to_sv().as_hash() {
        et.init_write_dirs_map(&map, None, None);
    }
    // don't add XMP segment (IPTC won't get added because it is in Photoshop record)
    et.w.add_dirs.shift_remove(&b"XMP"[..]);
    let result = et.write_jpeg(&mut d);
    // restore variables we changed
    et.base = 0;
    set_types(et, "TIFF", tiff_type);
    et.w.edit_dirs = edit_dirs;
    et.w.add_dirs = add_dirs;
    set_order(order);
    Some(if result > 0 { out.take() } else { data })
}

/// Extract meta information from the JpgFromRaw of a Panasonic RAW, RW2 or RWL image.
///
/// @perl Image::ExifTool::PanasonicRaw::ProcessJpgFromRaw
fn process_jpg_from_raw(et: &mut ExifTool, dir: &mut DirInfo, _tags: Table) -> i64 {
    if dir.tag_info.is_none() {
        et.warn("No tag info for Panasonic JpgFromRaw");
        return 0;
    }
    let order = byte_order();
    let tiff_type = et.get("TIFF_TYPE"); // RAW, RW2 or RWL
    let verbose = et.verbose() > 0;
    et.base = dir.data_pos.unwrap_or(0) + dir.start();
    set_types(et, "JPEG", "JPEG");
    et.doc_num = Sv::Int(1);
    // extract information from embedded JPEG
    let mut d = DirInfo { parent: Some("RAF".into()), ..DirInfo::from_raf(&Raf::from_data(jpeg_data(dir))) };
    if verbose {
        et.indent = "  ".into();
        et.options.text_out.write(format!("--- DOC1:JpgFromRaw {}\n", "-".repeat(56)));
    }
    // fudge HtmlDump base offsets to show as a stand-alone JPEG
    et.set("BASE_FUDGE", et.base);
    let result = et.process_jpeg(&mut d, None);
    et.set("BASE_FUDGE", 0);
    // restore necessary variables for continued RW2/RWL processing
    et.base = 0;
    set_types(et, "TIFF", tiff_type);
    et.doc_num = Sv::Undef;
    set_order(order);
    if verbose {
        // (the original doesn't restore the indentation because the variable is undefined)
        et.indent = String::new();
        et.options.text_out.write(format!("{}\n", "-".repeat(76)));
    }
    result
}

crate::subs! { "Image::ExifTool::PanasonicRaw" =>
    Process ProcessDistortionInfo = process_distortion_info;
    Write WriteDistortionInfo = write_distortion_info;
    Process ProcessJpgFromRaw = process_jpg_from_raw;
    Write WriteJpgFromRaw = write_jpg_from_raw;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums() {
        let data: Vec<u8> = (0..32).map(|i| (i * 37 + 11) as u8).collect();
        let sums = CHECKSUMS.map(|([from, num, inc], _)| checksum(&data, from, num, inc));
        assert_eq!(sums, [63314, 31562, 1882, 58971]);
    }
}
