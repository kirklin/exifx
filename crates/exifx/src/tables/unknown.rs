// SPDX-License-Identifier: GPL-3.0-or-later
//! Unknown EXIF maker notes tags.

use super::print_im;
use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::write::exif::{check_exif, write_exif};

/// Unknown maker notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "MakerUnknown", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), SubTable(&print_im::MAIN)])],
    ..TableDef::new("Unknown::Main")
};
