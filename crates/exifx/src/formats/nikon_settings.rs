// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `NikonSettings.pm`: user settings of Nikon cameras.

use crate::engine::binary::{get16u, get32u, get8u};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::Table;
use crate::engine::ExifTool;

crate::subs! { "Image::ExifTool::NikonSettings" =>
    Process ProcessNikonSettings = process_nikon_settings;
}

/// Size of the header and of an entry in the NikonSettings directory.
const HEADER_LEN: i64 = 0x18;
const ENTRY_LEN: i64 = 8;

/// Process the NikonSettings directory. Its header has 24 bytes:
///
/// - 0x00 `undef[4]`: "0100"
/// - 0x04 `int32u`: 1 (D-models), 2 (Z-models)
/// - 0x08 `undef[4]`: "0100"
/// - 0x0c `int32u`: 1 (Z7), 2 (D850), 3 (D780, Z50), 4 (D6, Z5), 5 (Z7m2)
/// - 0x10 `undef[4]`: firmware version (e.g. "0110" for firmware 1.10)
/// - 0x14 `int32u`: number of entries in the directory
///
/// @perl Image::ExifTool::NikonSettings::ProcessNikonSettings
fn process_nikon_settings(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let (data, start, len) = (dir.data(), dir.start(), dir.len());
    if len < HEADER_LEN {
        return 0; // sanity check
    }
    let mut count = get32u(&data, start + 0x14);
    et.verbose_dir("NikonSettings", Some(count), None);
    let room = (len - HEADER_LEN) / ENTRY_LEN;
    if room < count {
        et.warn_minor(format!("Missing {} NikonSettings entries", count - room), 1);
        count = room;
    } else if room > count {
        et.warn_minor("Unused space in NikonSettings directory", 1);
    }
    for index in 0..count {
        let entry = start + HEADER_LEN + index * ENTRY_LEN;
        let id = get16u(&data, entry);
        // this is odd, but either the format is 16-bit and always big-endian,
        // or it is 8-bit and we have an unknown byte in the entry...
        let format = get8u(&data, entry + 3);
        // abort if the tag has a format that we haven't yet seen
        // (assuming this is a size/format code.  So far we have only seen a code of 4)
        if format != 4 {
            // (the name of the variable is part of the message in ExifTool as well)
            et.warn(format!("Unknown format $fmt for NikonSettings tag 0x{id:04x}"));
            break;
        }
        let p = Parms {
            data_pos: dir.data_pos,
            base: dir.base,
            format: Some("int32u".into()),
            index: Some(index),
            ..Parms::at(&data, entry + 4, 4)
        };
        et.handle_tag_with(table, id, get32u(&data, entry + 4), p);
    }
    1
}
