// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `JPEG.pm`: uncommon JPEG segments. (The segments are recognized in
//! [`engine::jpeg`](crate::engine::jpeg).)

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::pstr::{substr, substr_from, trim_space};
use crate::perl::PStr;
use crate::rx;

/// Handle a tag that is added to the table if necessary.
fn handle_new_tag(et: &mut ExifTool, table: Table, tag: PStr, val: &[u8]) {
    if !table.contains(&tag) {
        add_tag_to_table(table, &tag, TagInfo::default(), false);
    }
    et.handle_tag(table, &tag, val);
}

/// Extract information from the JPEG APP0 Ocad segment.
///
/// @perl Image::ExifTool::JPEG::ProcessOcad
fn process_ocad(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("APP0 Ocad", None, Some(data.len() as i64));
    for c in rx!(r"\$(\w+):([^\0\$]+)").captures_iter(&data) {
        // remove leading/trailing spaces
        handle_new_tag(et, table, c.pstr(1), trim_space(c.get(2).unwrap_or_default()));
    }
    1
}

/// Extract information from the JPEG APP11 JPEG-HDR segment.
///
/// @perl Image::ExifTool::JPEG::ProcessJPEG_HDR
fn process_jpeg_hdr(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let Some(pos) = data.windows(2).position(|w| w == b"~\0").map(|i| i as i64 + 2) else {
        et.warn("Unrecognized JPEG-HDR format");
        return 0;
    };
    let meta = substr(&data, 7, pos - 9);
    et.verbose_dir("APP11 JPEG-HDR", None, Some(data.len() as i64));
    for c in rx!(r"(\w+)=([^,\s]*)").captures_iter(meta) {
        handle_new_tag(et, table, c.pstr(1), c.get(2).unwrap_or_default());
    }
    et.handle_tag(table, "RatioImage", substr_from(&data, pos));
    1
}

crate::subs! { "Image::ExifTool::JPEG" =>
    Process ProcessOcad = process_ocad;
    Process ProcessJPEG_HDR = process_jpeg_hdr;
}
