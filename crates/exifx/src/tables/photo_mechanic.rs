// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Camera Bits Photo Mechanic information.

use super::def::{key, tag, Names, Namespace, TableDef};
use super::def::Attr::*;
use crate::formats::exif::exif_time;
use crate::formats::iptc::{iptc_time, process_iptc};
use crate::value::*;
use crate::write::iptc::{check_iptc, write_iptc};
use crate::write::xmp::write_xmp;

/// Main tag table IPTC-format records in PhotoMechanic trailer.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_iptc),
    write: Some(write_iptc),
    tags: &[tag(0x0002, "SoftEdit", &[SubTable(&SOFT_EDIT)])],
    ..TableDef::new("PhotoMechanic::Main")
};

/// Color class names.
pub static COLOR_CLASSES: Names = &[
    (0, "0 (None)"),
    (1, "1 (Winner)"),
    (2, "2 (Winner alt)"),
    (3, "3 (Superior)"),
    (4, "4 (Superior alt)"),
    (5, "5 (Typical)"),
    (6, "6 (Typical alt)"),
    (7, "7 (Extras)"),
    (8, "8 (Trash)"),
];

/// Record 2 -- PhotoMechanic soft edit information.
pub static SOFT_EDIT: TableDef = TableDef {
    groups: ["", "", "Image"],
    write: Some(write_iptc),
    check: Some(check_iptc),
    format: "int32s",
    writable: "1",
    tags: &[
        tag(0x00d1, "RawCropLeft", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00d2, "RawCropTop", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00d3, "RawCropRight", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00d4, "RawCropBottom", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00d5, "ConstrainedCropWidth", &[]),
        tag(0x00d6, "ConstrainedCropHeight", &[]),
        tag(0x00d7, "FrameNum", &[]),
        tag(0x00d8, "Rotation", &[PrintMap(&[(0, "0"), (1, "90"), (2, "180"), (3, "270")])]),
        tag(0x00d9, "CropLeft", &[]),
        tag(0x00da, "CropTop", &[]),
        tag(0x00db, "CropRight", &[]),
        tag(0x00dc, "CropBottom", &[]),
        tag(0x00dd, "Tagged", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x00de, "ColorClass", &[PrintMap(COLOR_CLASSES)]),
        tag(0x00df, "Rating", &[]),
        tag(0x00ec, "PreviewCropLeft", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00ed, "PreviewCropTop", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00ee, "PreviewCropRight", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(0x00ef, "PreviewCropBottom", &[
            ValueConv(|v, _| v / 655.36),
            ValueConvInv(|v, _| int(v * 655.36 + 0.5)),
            PrintConv(|v, _| sprintf!("%.3f%%", v)),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
    ],
    ..TableDef::new("PhotoMechanic::SoftEdit")
};

/// PhotoMechanic XMP properties.
pub static XMP: TableDef = TableDef {
    groups: ["XMP", "XMP-photomech", "Image"],
    write: Some(write_xmp),
    namespace: Namespace::New("photomechanic", "http://ns.camerabits.com/photomechanic/1.0/"),
    writable: "string",
    tags: &[
        key("ColorClass", "", &[Writable("integer"), PrintMap(COLOR_CLASSES)]),
        key("CountryCode", "", &[Group2("Location"), Avoid]),
        key("CreatorIdentity", "", &[List("Seq")]),
        key("EditStatus", "", &[]),
        key("PMVersion", "", &[]),
        key("Prefs", "", &[
            PrintConv(|v, _| {
                re!(r"\s*(\d+):\s*(\d+):\s*(\d+):\s*(\S*)").replace(
                    v,
                    "Tagged:$1, ColorClass:$2, Rating:$3, FrameNum:$4",
                )
            }),
            PrintConvInv(|v, _| {
                re!(r"(?is)Tagged:\s*(\d+).*ColorClass:\s*(\d+).*Rating:\s*(\d+).*FrameNum:\s*(\S*)").replace(
                    v,
                    "$1:$2:$3:$4",
                )
            }),
        ]),
        key("Tagged", "", &[Writable("boolean"), PrintText(&[("False", "No"), ("True", "Yes")])]),
        key("TimeCreated", "", &[
            Group2("Time"),
            Avoid,
            Shift("Time"),
            ValueConv(|v, _| exif_time(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_time(&v.to_str())),
        ]),
    ],
    ..TableDef::new("PhotoMechanic::XMP")
};
