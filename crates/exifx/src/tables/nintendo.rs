// SPDX-License-Identifier: GPL-3.0-or-later
//! Nintendo EXIF maker notes tags.

use super::print_date;
use super::def::{tag, SubDir, TableDef};
use super::def::Attr::*;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Nintendo MPO info.
pub static CAMERA_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "ModelID", &[Format("undef[4]")]),
        tag(8, "TimeStamp", &[
            Group2("Time"),
            Format("int32u"),
            Shift("Time"),
            ValueConv(|v, _| unix_time(v + 10957 * 24 * 3600, false)),
            ValueConvInv(|v, _| get_unix_time(v, false) - 10957 * 24 * 3600),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(24, "InternalSerialNumber", &[
            Group2("Camera"),
            Format("undef[4]"),
            ValueConv(|v, _| cat!["0x", unpack1("H*", v)]),
            ValueConvInv(|v, _| {
                let v = re!("^0x").replace(v, "");
                pack!("H*", v)
            }),
        ]),
        tag(40, "Parallax", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(48, "Category", &[
            Format("int16u"),
            PrintHex,
            PrintMap(&[(0, "(none)"), (0x1000, "Mii"), (0x2000, "Man"), (0x4000, "Woman")]),
        ]),
    ],
    ..TableDef::binary_rw("Nintendo::CameraInfo")
};

pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[tag(0x1101, "CameraInfo", &[SubDirectory(&SubDir {
        byte_order: "Little-endian",
        ..SubDir::of(&CAMERA_INFO)
    })])],
    ..TableDef::new("Nintendo::Main")
};
