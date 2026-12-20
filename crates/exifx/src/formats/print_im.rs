// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PrintIM.pm`: Print Image Matching information by Epson.

use crate::engine::binary::{get16u, get32u, toggle_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::Table;
use crate::engine::ExifTool;

/// Process PrintIM IFD.
///
/// @perl Image::ExifTool::PrintIM::ProcessPrintIM
fn process_print_im(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let offset = dir.start();
    let size = dir.dir_len.unwrap_or(0);

    if size == 0 {
        et.warn_minor("Empty PrintIM data", 1);
        return 0;
    }
    if size <= 15 {
        et.warn("Bad PrintIM data");
        return 0;
    }
    if data.substr(offset, 7) != "PrintIM" {
        et.warn("Invalid PrintIM header");
        return 0;
    }
    // check size of PrintIM block
    let mut num = get16u(&data, offset + 14);
    if size < 16 + num * 6 {
        // size is too big, maybe byte ordering is wrong
        toggle_byte_order();
        num = get16u(&data, offset + 14);
        if size < 16 + num * 6 {
            et.warn("Bad PrintIM size");
            return 0;
        }
    }
    et.verbose_dir("PrintIM", Some(num), None);
    let version = data.substr(offset + 8, 4);
    et.handle_tag_with(table, "PrintIMVersion", version, Parms::at(&data, offset + 8, 4));
    for n in 0..num {
        let pos = offset + 16 + n * 6;
        let parms = Parms { index: Some(n), ..Parms::at(&data, pos + 2, 4) };
        et.handle_tag_with(table, get16u(&data, pos), get32u(&data, pos + 2), parms);
    }
    1
}

crate::subs! { "Image::ExifTool::PrintIM" =>
    Process ProcessPrintIM = process_print_im;
}
