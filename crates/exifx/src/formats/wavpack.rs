// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WavPack.pm`: WavPack audio files.

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::WavPack" =>
    Process ProcessWV = |et, dir, _| process_wv(et, dir);
}

/// Extract metadata from a WavPack file. Returns 1 on success, 0 if this wasn't a valid
/// WavPack file.
///
/// @perl Image::ExifTool::WavPack::ProcessWV
pub fn process_wv(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid WavPack file
    let Some(buff) = raf.read_exact(32) else { return 0 };
    if !buff.starts_with(b"wvpk") || !matches!(buff[8..10], [0x02 | 0x10, 0x04]) {
        return 0;
    }
    et.set_file_type();
    et.process_binary_data(&mut DirInfo::from_data(buff), table("WavPack::Main"));
    // historically, the RIFF module has handled RIFF-type WavPack files
    raf.seek(0, 0);
    et.path.push("RIFF".into()); // update metadata path
    super::riff::process_riff(et, dir);
    // also look for ID3 and APE trailers (process_ape also checks for ID3)
    if let Some(p) = et.path.last_mut() {
        *p = "APE".into();
    }
    super::ape::process_ape(et, dir);
    et.path.pop();
    1
}
