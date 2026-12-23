// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write FotoWare FotoStation trailer.

use super::iptc;
use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::formats::foto_station::{process_foto_station, write_nothing};
use crate::value::*;

pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_foto_station),
    write: Some(write_nothing),
    tags: &[
        tag(0x0001, "IPTC", &[SubTable(&iptc::MAIN)]),
        tag(0x0002, "SoftEdit", &[SubTable(&SOFT_EDIT)]),
        tag(0x0003, "ThumbnailImage", &[Group2("Preview"), IsWritable, RawConv(|v, cx| cx.valid_image(v))]),
        tag(0x0004, "PreviewImage", &[Group2("Preview"), IsWritable, RawConv(|v, cx| cx.valid_image(v))]),
    ],
    ..TableDef::new("FotoStation::Main")
};

/// Soft crop record.
pub static SOFT_EDIT: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "OriginalImageWidth", &[]),
        tag(1, "OriginalImageHeight", &[]),
        tag(2, "ColorPlanes", &[]),
        tag(3, "XYResolution", &[ValueConv(|v, _| v / 1000), ValueConvInv(|v, _| v * 1000)]),
        tag(4, "Rotation", &[
            ValueConv(|v, _| if v.truthy() { 360 - v / 100 } else { 0.into() }),
            ValueConvInv(|v, _| if v.truthy() { (360 - v) * 100 } else { 0.into() }),
        ]),
        tag(6, "CropLeft", &[
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(7, "CropTop", &[
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(8, "CropRight", &[
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(9, "CropBottom", &[
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| v.tr(" %", "", "d")),
        ]),
        tag(11, "CropRotation", &[ValueConv(|v, _| -v / 100), ValueConvInv(|v, _| -v * 100)]),
    ],
    ..TableDef::binary_rw("FotoStation::SoftEdit")
};
