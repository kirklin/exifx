// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ICO.pm`: Windows icons (ICO) and cursors (CUR).

use crate::engine::binary::{get16u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::ICO" =>
    Process ProcessICO = process_ico;
}

/// Read an ICO or CUR file. Each image is a sub-document.
///
/// @perl Image::ExifTool::ICO::ProcessICO
fn process_ico(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid ICO/CUR file
    let Some(header) = raf.read_exact(6) else { return 0 };
    let &[0, 0, kind @ (1 | 2), 0, count, 0] = header.as_bytes() else { return 0 };
    // (this is what the original does. A null character may have been meant.)
    if count == b'0' {
        return 0;
    }
    // (note: have seen cursor files in the wild with an 0x01 here,
    // but SetFileType will use the .cur extension to identify these)
    et.set_file_type_to(Some(if kind == 1 { "ICO" } else { "CUR" }), None, None);
    set_order(Order::Little);
    let main = table("ICO::Main");
    let count = get16u(&header, 4);
    et.handle_tag(main, 4, count);
    for _ in 0..count {
        let Some(entry) = raf.read_exact(16) else {
            et.warn("Truncated file");
            break;
        };
        et.next_doc();
        et.handle_tag(main, 6, entry);
    }
    et.delete("DOC_NUM");
    1
}
