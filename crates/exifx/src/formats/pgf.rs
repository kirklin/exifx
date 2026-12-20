// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PGF.pm`: Progressive Graphics File images.

use crate::engine::binary::{get32u, get8u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::PGF" =>
    Process ProcessPGF = process_pgf;
}

/// Extract information from a PGF file.
///
/// @perl Image::ExifTool::PGF::ProcessPGF
fn process_pgf(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read header and check magic number
    let Some(header) = raf.read_exact(24).filter(|b| b.starts_with(b"PGF")) else { return 0 };
    let ver = get8u(&header, 3);
    et.set_file_type();
    set_order(Order::Little);

    // currently support only version 0x36
    if ver != 0x36 {
        et.error(format!("Unsupported PGF version 0x{ver:02x}"));
        return 1;
    }
    // extract information from the PGF header
    let mut len = get32u(&header, 4) - 16; // length of post-header data
    let mut hdr = DirInfo { data_pt: Some(header), data_pos: Some(0), ..DirInfo::default() };
    et.process_directory(&mut hdr, table("PGF::Main"));

    // skip colour table if necessary
    if et.int("PGFColorMode") == 2 {
        len -= if raf.seek(1024, 1) { 1024 } else { len };
    }
    // extract information from the embedded metadata image (PNG format)
    if len > 0 && len < 0x100_0000 {
        if let Some(buff) = raf.read_exact(len) {
            let depth = et.int("PGFReEntryDepth");
            if depth > 10 {
                et.warn("PGF nesting too deep");
                return 1;
            }
            et.set("PGFReEntryDepth", depth + 1);
            et.extract_embedded(Raf::from_data(buff));
            et.set("PGFReEntryDepth", depth);
        }
    }
    1
}
