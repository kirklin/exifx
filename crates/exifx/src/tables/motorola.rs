// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Motorola meta information.

use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::write::exif::{check_exif, write_exif};

/// Motorola makernotes tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x5500, "BuildNumber", &[Writable("string")]),
        tag(0x5501, "SerialNumber", &[Writable("string")]),
        tag(0x6420, "CustomRendered", &[DataCondition(|cx| cx.format == "string"), Writable("string")]),
        tag(0x64d0, "DriveMode", &[Writable("string")]),
        tag(0x665e, "Sensor", &[Writable("string")]),
        tag(0x6705, "ManufactureDate", &[Writable("string")]),
    ],
    ..TableDef::new("Motorola::Main")
};
