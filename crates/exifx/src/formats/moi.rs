// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MOI.pm`: MOI files, which some camcorders save with their MOD and TOD videos.

use crate::engine::binary::set_byte_order;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::Sv;

crate::subs! { "Image::ExifTool::MOI" =>
    Process ProcessMOI = |et, dir, _| process_moi(et, dir);
}

/// Validate and extract metadata from MOI file. Returns 1 on success, 0 if this wasn't a
/// valid MOI file.
///
/// @perl Image::ExifTool::MOI::ProcessMOI
pub fn process_moi(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read enough to allow skipping over run-in if it exists
    let Some(buff) = raf.read_exact(256).filter(|b| b.starts_with(b"V6")) else { return 0 };
    let size = et.raw_value("FileSize");
    if size.is_defined() {
        let n = buff[2..6].iter().fold(0, |n, b| n << 8 | i64::from(*b));
        if !size.num_eq(&Sv::Int(n)) {
            return 0;
        }
    }
    et.set_file_type();
    set_byte_order("MM");
    et.process_binary_data(&mut DirInfo { data_pt: Some(buff), ..DirInfo::default() }, table("MOI::Main"))
}
