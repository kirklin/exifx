// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PhotoCD.pm`: Kodak Photo CD Image Pac files (PCD).

use crate::engine::binary::{set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::PhotoCD" =>
    Process ProcessPCD = process_pcd;
}

/// Extract information from a PhotoCD image.
///
/// @perl Image::ExifTool::PhotoCD::ProcessPCD
fn process_pcd(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(buff) = raf.read_at(2048, 2048).filter(|b| b.starts_with(b"PCD_IPI")) else { return 0 };
    set_order(Order::Big);
    et.set_file_type();
    let mut info = DirInfo {
        dir_name: Some("PhotoCD".into()),
        data_pt: Some(buff),
        data_pos: Some(4096),
        ..DirInfo::default()
    };
    et.process_binary_data(&mut info, table("PhotoCD::Main"))
}
