// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PCX.pm`: PC Paintbrush images.

use crate::engine::binary::{set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::PCX" =>
    Process ProcessPCX = process_pcx;
}

/// Read a PCX file.
///
/// @perl Image::ExifTool::PCX::ProcessPCX
fn process_pcx(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(header) = dir.raf.as_ref().and_then(|raf| raf.read_exact(0x50)) else { return 0 };
    // manufacturer, version, encoding and bits per pixel
    let is_pcx = matches!(header.as_bytes(), [0x0a, 0..=5, 1, 1 | 2 | 4 | 8, ..]);
    // (the color mode is after 64 bytes)
    if !is_pcx || header.get(0x44).is_none_or(|&mode| mode > 2) {
        return 0;
    }
    set_order(Order::Little);
    et.set_file_type();
    let mut dir = DirInfo { dir_name: Some("PCX".into()), ..DirInfo::from_data(header) };
    et.process_binary_data(&mut dir, table("PCX::Main"))
}
