// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write mif3 low-overhead SlimHEIF 'mini' information.

use super::{exif, icc_profile, xmp};
use super::def::{key, Data, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::tiff::{process_exif, write_tiff};
use crate::formats::mini::{process_mini, write_mini};

/// SlimHEIF 'mini' tags.
pub static MAIN: TableDef = TableDef {
    groups: ["QuickTime", "Mini", "Image"],
    process: Some(process_mini),
    write: Some(write_mini),
    write_group: "Mini",
    tag_prefix: Some(""),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("chroma_subsampling", "ChromaSubsampling", &[PrintMap(&[
            (0, "4:0:0"),
            (1, "4:2:0"),
            (2, "4:2:2"),
            (3, "4:4:4"),
        ])]),
        key("exif", "EXIF", &[
            SubDirectory(&SubDir { process: Some(process_exif), write: Some(write_tiff), ..SubDir::of(&exif::MAIN) }),
            Compressible,
            Index(10),
        ]),
        key("height_minus1", "ImageHeight", &[ValueConv(|v, _| v + 1)]),
        key("icc", "ICC_Profile", &[SubTable(&icc_profile::MAIN), Index(4)]),
        key("orientation_minus1", "Orientation", &[
            IsWritable,
            ValueConv(|v, _| v + 1),
            ValueConvInv(|v, _| v - 1),
            PrintMap(exif::ORIENTATION),
        ]),
        key("width_minus1", "ImageWidth", &[ValueConv(|v, _| v + 1)]),
        key("xmp", "XMP", &[SubTable(&xmp::MAIN), Compressible, Index(11)]),
    ],
    ..TableDef::new("Mini::Main")
};
