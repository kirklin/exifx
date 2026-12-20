// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `QuickTimeStream.pl`.

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::QuickTime" =>
    Process ProcessFreeGPS = process_free_gps;
}

/// Process "freeGPS " data blocks (also called for M2TS files).
///
/// @perl Image::ExifTool::QuickTime::ProcessFreeGPS
pub fn process_free_gps(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let _ = (et, dir, table);
    0 // TODO(port)
}

/// Convert a latitude or longitude from DDDMM.MMMM format to decimal degrees.
/// (This works fine for negative coordinates.)
///
/// @perl Image::ExifTool::QuickTime::ConvertLatLon
pub fn convert_lat_lon(val: f64) -> f64 {
    let deg = (val / 100.0).trunc();
    deg + (val - deg * 100.0) / 60.0
}
