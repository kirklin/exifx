// SPDX-License-Identifier: GPL-3.0-or-later
//! JVC EXIF maker notes tags.

use super::def::{key, tag, TableDef};
use super::def::Attr::*;
use crate::formats::jvc::process_jvc_text;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// JVC EXIF-based maker notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0002, "CPUVersions", &[ValueConv(|v, _| {
            let t = re!(r"(\s*\x00)+$").replace(v, "");
            re!(r"(\s*\x00)+").replace_all(&t, ", ")
        })]),
        tag(0x0003, "Quality", &[PrintMap(&[(0, "Low"), (1, "Normal"), (2, "Fine")])]),
    ],
    ..TableDef::new("JVC::Main")
};

/// JVC text-based maker notes.
pub static TEXT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_jvc_text),
    tags: &[
        key("QTY", "Quality", &[PrintText(&[("FINE", "Fine"), ("STD", "Normal"), ("STND", "Normal")])]),
        key("VER", "MakerNoteVersion", &[]),
    ],
    ..TableDef::new("JVC::Text")
};
