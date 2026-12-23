// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ISO.pm`: ISO 9660 disk images.

use crate::tables;
use crate::engine::ExifTool;
use crate::engine::binary::{set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::value::LookUp;

/// Size of a volume descriptor.
const SECTOR: i64 = 2048;

/// Extract information from an ISO 9660 disk image. This reads the volume descriptors.
pub fn process_iso(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid ISO file
    if !raf.seek(32768, 0) {
        return 0;
    }
    let mut main = None;
    while let Some(data) = raf.read_exact(SECTOR) {
        let kind = match data.split_first() {
            Some((&kind @ (0..=3 | 255), rest)) if rest.starts_with(b"CD001") => i64::from(kind),
            _ => break,
        };
        let main = *main.get_or_insert_with(|| {
            et.set_file_type(); // set the FileType tag
            set_order(Order::Little); // read little-endian values only
            table("ISO::Main")
        });
        let name = tables::iso::VOLUME_DESCRIPTOR_TYPE.look_up(kind).unwrap_or("");
        et.vprint(0, format!("Volume descriptor type {kind} ({name})\n"));
        if kind == 255 {
            break; // stop at terminator
        }
        let Some(sub) = main.info(kind).and_then(|info| info.sub_dir()?.table()) else { continue };
        let mut dir = DirInfo { data_pos: Some(raf.tell() - SECTOR), ..DirInfo::from_data(data) };
        et.process_directory(&mut dir, sub);
    }
    main.is_some().into()
}
