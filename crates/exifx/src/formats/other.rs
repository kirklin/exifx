// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Other.pm`: Portable FloatMap images (PFM).

use crate::engine::dirinfo::DirInfo;
use crate::engine::filetype::set_file_description;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::rx;

crate::subs! { "Image::ExifTool::Other" =>
    Process ProcessPFM2 = |et, dir, _| process_pfm2(et, dir);
}

/// Extract information from a Portable FloatMap image.
///
/// @perl Image::ExifTool::Other::ProcessPFM2
fn process_pfm2(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let head = raf.read(256);
    let Some(m) = rx!(r"^(P[Ff])\x0a(\d+) (\d+)\x0a([-+0-9.]+)\x0a").captures(&head) else { return 0 };
    et.set_file_type_to(Some("PFM"), Some("image/x-pfm"), None);
    let table = table("Other::PFM");
    for (i, tag) in ["ColorSpace", "ImageWidth", "ImageHeight", "ByteOrder"].into_iter().enumerate() {
        et.handle_tag(table, tag, m.pstr(i + 1));
    }
    // hack to set proper file description (extension is the same for Printer Font Metrics files)
    set_file_description("PFM", "Portable FloatMap");
    1
}
