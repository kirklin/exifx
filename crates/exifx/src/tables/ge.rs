// SPDX-License-Identifier: GPL-3.0-or-later
//! General Imaging maker notes tags.

use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::write::exif::{check_exif, write_exif};

/// GE type 1 maker notes (similar to Kodak::Type11 and Ricoh::Type2)
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0202, "Macro", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0207, "GEModel", &[Format("string")]),
        tag(0x0300, "GEMake", &[Format("string")]),
    ],
    ..TableDef::new("GE::Main")
};
