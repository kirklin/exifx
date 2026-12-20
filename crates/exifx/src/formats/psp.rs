// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PSP.pm`: Paint Shop Pro images.

use crate::engine::binary::{get16u, get32u, set_byte_order, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::registry::find_code;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::pstr::substr;
use crate::perl::Sv;

crate::subs! { "Image::ExifTool::PSP" =>
    Process ProcessPSP = process_psp;
    Process ProcessExtData = process_ext_data;
}

/// Read the sub-blocks of a creator or extended data block.
///
/// @perl Image::ExifTool::PSP::ProcessExtData
fn process_ext_data(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = 0;
    // loop through sub-blocks
    while pos + 10 < dir.len() {
        if substr(&data, pos, 4) != b"~FL\0" {
            et.warn("Lost synchronization while reading sub blocks");
            break;
        }
        let id = get16u(&data, pos + 4);
        let len = get32u(&data, pos + 6);
        let start = pos + 10;
        pos = start + len;
        if pos > dir.len() {
            et.warn(format!("Truncated sub block ID={id} len={len}"));
            break;
        }
        if !table.contains(id) {
            continue;
        }
        let Some(tag) = et.get_tag_info(table, id) else { continue };
        if tag.name() == "EXIFInfo" {
            process_exif_block(et, dir, start, len);
            continue;
        }
        let parms = Parms { tag_info: Some(tag), data_pos: dir.data_pos, ..Parms::at(&data, start, len) };
        et.handle_tag_with(table, id, Sv::Undef, parms);
    }
    1
}

/// Read EXIF from an extended data block.
fn process_exif_block(et: &mut ExifTool, dir: &DirInfo, start: i64, len: i64) {
    let data = dir.data();
    // validate EXIF block header and set byte order
    if len <= 14 || substr(&data, start, 6) != b"Exif\0\0" || !set_byte_order(substr(&data, start + 6, 2)) {
        return;
    }
    // This is REALLY annoying...  They use a standard TIFF offset to point to
    // the first IFD, but after that the offsets are relative to the start of
    // the IFD instead of the TIFF base, which means that I must handle it as a
    // special case.  Dumb, dumb...
    let start = start + 14;
    let mut exif = DirInfo {
        dir_name: Some("EXIF".into()),
        parent: Some("PSP".into()),
        data_pos: Some(-start), // data position relative to Base
        data_len: Some(data.len() as i64),
        dir_start: Some(start),
        dir_len: None,
        base: Some(start + dir.pos()), // absolute base offset
        multi: Some(0),
        ..DirInfo::from_data(data)
    };
    et.call_process(&find_code("Image::ExifTool::Exif::ProcessExif"), &mut exif, table("Exif::Main"));
    set_order(Order::Little);
}

/// Read a PSP file.
///
/// @perl Image::ExifTool::PSP::ProcessPSP
fn process_psp(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    if raf.read(32) != "Paint Shop Pro Image File\x0a\x1a\0\0\0\0\0" {
        return 0;
    }
    let Some(version) = raf.read_exact(4) else { return 0 };
    et.set_file_type();
    set_order(Order::Little);
    let main = table("PSP::Main");
    let (major, minor) = (get16u(&version, 0), get16u(&version, 2));
    // figure out block header length for this format PSP file
    let header_len = if major > 3 { 10 } else { 14 };
    et.set("PSPFileVersion", major); // save for use in Condition
    et.handle_tag(main, "FileVersion", format!("{major} {minor}"));
    // loop through blocks in file
    let mut pos = 36;
    while let Some(header) = raf.read_exact(header_len) {
        if !header.starts_with(b"~BK\0") {
            et.warn("Lost synchronization while reading main PSP blocks");
            break;
        }
        let id = get16u(&header, 4);
        let len = get32u(&header, header_len - 4);
        pos += header_len + len;
        let data = if main.contains(id) {
            raf.read_exact(len)
        } else if raf.seek(len, 1) {
            continue;
        } else {
            None
        };
        let Some(data) = data else {
            et.warn(format!("Truncated main block ID={id} len={len}"));
            break;
        };
        let parms = Parms { data_pos: Some(pos - len), ..Parms::at(&data, 0, len) };
        et.handle_tag_with(main, id, data, parms);
    }
    1
}
