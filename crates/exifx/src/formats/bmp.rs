// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `BMP.pm`: Windows and OS/2 bitmaps.

use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::BMP" =>
    Process ProcessBMP = process_bmp;
}

/// Read a BMP file.
///
/// @perl Image::ExifTool::BMP::ProcessBMP
fn process_bmp(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid BMP file
    let Some(start) = raf.read_exact(18).filter(|b| b.starts_with(b"BM")) else { return 0 };
    set_order(Order::Little);
    let len = get32u(&start, 14);
    // len = v1:12, v4:108, v5:124
    if !matches!(len, 12 | 16 | 40..=999_999) || !raf.seek(-4, 1) {
        return 0;
    }
    let Some(header) = raf.read_exact(len) else { return 0 };
    et.set_file_type(); // set the FileType tag

    // process the BMP header (12, 16 and 64 bytes: old OS/2 format BMP)
    let header_table = if matches!(len, 12 | 16 | 64) { table("BMP::OS2") } else { table("BMP::Main") };
    et.process_directory(&mut DirInfo::from_data(header), header_table);

    // extract any embedded images
    let extra = table("BMP::Extra");
    let tag = match et.int("BMPCompression") {
        4 => Some("EmbeddedJPG"),
        5 => Some("EmbeddedPNG"),
        _ => None,
    };
    let length = et.int("BMPImageLength");
    if let Some(tag) = tag.filter(|_| length != 0) {
        if let Some(val) = et.extract_binary(raf.tell(), length, Some(tag)).filter(|v| v.truthy()) {
            et.handle_tag(extra, tag, val);
        }
    }
    // process profile data if it exists (v5 header only)
    let offset = et.int("BMPProfileOffset");
    if len == 124 && offset != 0 {
        let pos = offset + 14; // (note the 14-byte shift!)
        let size = et.int("BMPProfileSize");
        let profile = if raf.seek(pos, 0) { raf.read_exact(size) } else { None };
        let Some(profile) = profile else {
            et.warn_minor("Error loading profile data", 1);
            return 1;
        };
        let (tag, val) = if et.str("BMPColorSpace") == "LINK" {
            let name = profile.trim_nulls(); // remove null terminator(s)
            ("LinkedProfileName", et.decode(&name, "Latin")) // convert from Latin
        } else {
            ("ICC_Profile", profile)
        };
        et.handle_tag_with(extra, tag, val, Parms { size: Some(size), data_pos: Some(pos), ..Parms::default() });
    }
    1
}
