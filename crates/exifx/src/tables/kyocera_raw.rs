// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Kyocera RAW meta information.

use super::print_date;
use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::formats::exif::print_exposure_time;
use crate::formats::kyocera_raw::reverse_string;
use crate::value::*;

/// Contax N Digital tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(1, "FirmwareVersion", &[Format("string[10]"), ValueConv(|v, _| reverse_string(&v.to_str()).into())]),
        tag(12, "Model", &[Format("string[12]"), ValueConv(|v, _| reverse_string(&v.to_str()).into())]),
        tag(25, "Make", &[Format("string[7]"), ValueConv(|v, _| reverse_string(&v.to_str()).into())]),
        tag(33, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("string[20]"),
            ValueConv(|v, _| reverse_string(&v.to_str()).into()),
            PrintConv(print_date),
        ]),
        tag(52, "ISO", &[
            Group2("Image"),
            Format("int32u"),
            PrintMap(&[
                (7, "25"),
                (8, "32"),
                (9, "40"),
                (10, "50"),
                (11, "64"),
                (12, "80"),
                (13, "100"),
                (14, "125"),
                (15, "160"),
                (16, "200"),
                (17, "250"),
                (18, "320"),
                (19, "400"),
            ]),
        ]),
        tag(56, "ExposureTime", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| pow(2, v / 8) / 16000),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(60, "WB_RGGBLevels", &[Group2("Image"), Format("int32u[4]")]),
        tag(88, "FNumber", &[
            Group2("Image"),
            Format("int32u"),
            ValueConv(|v, _| pow(2, v / 16)),
            PrintConv(|v, _| sprintf!("%.2g", v)),
        ]),
        tag(104, "MaxAperture", &[
            Format("int32u"),
            ValueConv(|v, _| pow(2, v / 16)),
            PrintConv(|v, _| sprintf!("%.2g", v)),
        ]),
        tag(112, "FocalLength", &[Format("int32u"), PrintConv(|v, _| cat![v, " mm"])]),
        tag(124, "Lens", &[Format("string[32]")]),
    ],
    ..TableDef::binary("KyoceraRaw::Main")
};
