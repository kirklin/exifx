// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `LigoGPS.pm`.

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::LigoGPS" =>
    Process ProcessLigoGPS = |et, dir, table| process_ligo_gps(et, dir, table, false);
}

/// Process LIGOGPSINFO data of dashcams (also called for M2TS files). Set `no_fuzz` if the
/// coordinates aren't fuzzed.
///
/// @perl Image::ExifTool::LigoGPS::ProcessLigoGPS
pub fn process_ligo_gps(et: &mut ExifTool, dir: &mut DirInfo, table: Table, no_fuzz: bool) -> i64 {
    let _ = (et, dir, table, no_fuzz);
    0 // TODO(port)
}
