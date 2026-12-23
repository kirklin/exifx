// SPDX-License-Identifier: GPL-3.0-or-later
//! Hewlett-Packard maker notes tags.

use super::print_im;
use super::def::{key, tag, TableDef};
use super::def::Attr::*;
use crate::formats::exif::print_exposure_time;
use crate::formats::hp::{process_hp, process_tdhd};
use crate::value::*;

/// HP EXIF-format maker notes (or is it Vivitar?)
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), SubTable(&print_im::MAIN)])],
    ..TableDef::new("HP::Main")
};

/// Proprietary format TDHD data written by Photosmart R837.
pub static TDHD: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_tdhd),
    tags: &[
        key("CMSN", "SerialNumber", &[]),
        key("FWRV", "FirmwareVersion", &[]),
        key("LSLV", "LSLV", &[SubTable(&TDHD)]),
        key("TDHD", "TDHD", &[SubTable(&TDHD)]),
    ],
    ..TableDef::new("HP::TDHD")
};

/// Other types of HP maker notes.
pub static TYPE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_hp),
    tags: &[
        key("Lens Shading", "LensShading", &[]),
        key("PreviewImage", "PreviewImage", &[Group2("Preview"), RawConv(|v, cx| cx.valid_image(v))]),
        key("Serial Number", "SerialNumber", &[]),
    ],
    ..TableDef::new("HP::Type2")
};

pub static TYPE4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(12, "MaxAperture", &[Format("int16u"), ValueConv(|v, _| v / 10)]),
        tag(16, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(20, "CameraDateTime", &[Group2("Time"), Format("string[20]")]),
        tag(52, "ISO", &[Format("int16u")]),
        tag(92, "SerialNumber", &[
            Format("string[26]"),
            RawConv(|v, _| re!("^SERIAL NUMBER:").changed(v, "").into()),
        ]),
    ],
    ..TableDef::binary("HP::Type4")
};

pub static TYPE6: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(12, "FNumber", &[Format("int16u"), ValueConv(|v, _| v / 10)]),
        tag(16, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| v / 1e6),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(20, "CameraDateTime", &[Group2("Time"), Format("string[20]")]),
        tag(52, "ISO", &[Format("int16u")]),
        tag(88, "SerialNumber", &[
            Format("string[26]"),
            RawConv(|v, _| re!("^SERIAL NUMBER:").changed(v, "").into()),
        ]),
    ],
    ..TableDef::binary("HP::Type6")
};
