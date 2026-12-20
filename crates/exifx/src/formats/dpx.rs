// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DPX.pm`: Digital Picture Exchange images.

use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::DPX" =>
    Process ProcessDPX = process_dpx;
}

/// Read a DPX file.
///
/// @perl Image::ExifTool::DPX::ProcessDPX
fn process_dpx(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(header) = dir.raf.as_ref().and_then(|raf| raf.read_exact(2080)) else { return 0 };
    let order = match header.get(..4) {
        Some(b"SDPX") => Order::Big,
        Some(b"XPDS") => Order::Little,
        _ => return 0,
    };
    set_order(order);
    et.set_file_type();
    // (generic header and industry specific header)
    let len = get32u(&header, 24) + get32u(&header, 28);
    if len != 2048 {
        et.warn(format!("Unexpected DPX header length ({len})"));
    }
    et.process_directory(&mut DirInfo::from_data(header), table("DPX::Main"));
    1
}
