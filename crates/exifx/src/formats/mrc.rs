// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MRC.pm`: MRC (Medical Research Council) images of electron microscopes.

use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::Sv;
use crate::rx;

crate::subs! { "Image::ExifTool::MRC" =>
    Process ProcessMRC = process_mrc;
}

/// Validate axes, "MAP" file type and machine stamp.
fn is_mrc(header: &[u8]) -> bool {
    let axis = |i: usize| matches!(header.get(i..i + 4), Some([1..=3, 0, 0, 0]));
    axis(64)
        && axis(68)
        && axis(72)
        && matches!(header.get(208..212), Some([b'M', b'A', b'P', 0 | b' ']))
        && matches!(header.get(212..216), Some([0x44, 0x44 | 0x41, 0, 0] | [0x11, 0x11, 0, 0]))
}

/// Extract metadata from an MRC image.
///
/// @perl Image::ExifTool::MRC::ProcessMRC
fn process_mrc(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid MRC file
    let Some(header) = raf.read_exact(1024).filter(|b| is_mrc(b)) else { return 0 };

    et.set_file_type();
    set_order(Order::Little);
    et.process_directory(&mut DirInfo::from_data(header), table("MRC::Main"));

    // (no samples with extended headers are available for testing)
    if et.flag("ExtendedHeaderSize") && rx!(r"^FEI[12]").is_match(&et.str("ExtendedHeaderType")) {
        process_extended_header(et, &raf);
        et.doc_num = Sv::Undef;
    }
    1
}

/// Read the metadata for each frame.
fn process_extended_header(et: &mut ExifTool, raf: &Raf) {
    // read metadata size
    let Some(size) = raf.read_exact(4).filter(|_| raf.seek(-4, 1)).map(|b| get32u(&b, 0)) else {
        et.warn("Error reading extended header");
        return;
    };
    let depth = et.int("ImageDepth");
    if size.saturating_mul(depth) > et.int("ExtendedHeaderSize") {
        et.warn("Corrupted extended header");
        return;
    }
    let table = table("MRC::FEI12");
    let mut i = 0;
    loop {
        let pos = raf.tell();
        let Some(buff) = raf.read_exact(size) else {
            et.warn(format!("Error reading extended header {i}"));
            break;
        };
        et.process_directory(&mut DirInfo { data_pos: Some(pos), ..DirInfo::from_data(buff) }, table);
        i += 1;
        if i >= depth {
            break;
        }
        if !et.options.extract_embedded.truthy() {
            et.warn_minor("Use the ExtractEmbedded option to read metadata for all frames", 3);
            break;
        }
        et.next_doc();
    }
}
