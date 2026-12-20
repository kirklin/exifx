// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `QuickTimeStream.pl`.

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::PStr;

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

/// Remember what is needed to find the samples of a track from an atom of its sample table.
///
/// @perl Image::ExifTool::QuickTime::ParseTag
pub fn parse_tag(et: &mut ExifTool, tag: &PStr, data: &PStr) {
    let _ = (et, tag, data); // TODO(port)
}

/// Remember the keys of timed metadata from the sample description of a track.
///
/// @perl Image::ExifTool::QuickTime::SaveMetaKeys
pub fn save_meta_keys(et: &mut ExifTool, dir: &mut DirInfo, table: Table) {
    let _ = (et, dir, table); // TODO(port)
}

/// Process the samples of a track, at the end of its sample table.
///
/// @perl Image::ExifTool::QuickTime::ProcessSamples
pub fn process_samples(et: &mut ExifTool) {
    let _ = et; // TODO(port)
}

/// Process the RIFF trailer written by Auto-Vox dashcams.
///
/// @perl Image::ExifTool::QuickTime::ProcessRIFFTrailer
pub fn process_riff_trailer(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let _ = (et, dir, table);
    0 // TODO(port)
}

/// Process the trailer written by Kenwood dashcams.
///
/// @perl Image::ExifTool::QuickTime::ProcessKenwoodTrailer
pub fn process_kenwood_trailer(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let _ = (et, dir, table);
    0 // TODO(port)
}

/// Process the trailer of Insta360 files.
///
/// @perl Image::ExifTool::QuickTime::ProcessInsta360
pub fn process_insta360(et: &mut ExifTool, dir: Option<&mut DirInfo>) -> i64 {
    let _ = (et, dir);
    0 // TODO(port)
}

/// Search the media data for metadata that isn't in any track.
///
/// @perl Image::ExifTool::QuickTime::ScanMediaData
pub fn scan_media_data(et: &mut ExifTool) {
    let _ = et; // TODO(port)
}
