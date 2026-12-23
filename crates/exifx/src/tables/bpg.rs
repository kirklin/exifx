// SPDX-License-Identifier: GPL-3.0-or-later
//! Read BPG meta information.

use super::{exif, icc_profile, xmp};
use super::def::{key, tag, Data, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::tiff::process_exif;

pub static EXTENSIONS: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        tag(0x0001, "EXIF", &[SubDirectory(&SubDir { process: Some(process_exif), ..SubDir::of(&exif::MAIN) })]),
        tag(0x0002, "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        tag(0x0003, "XMP", &[SubTable(&xmp::MAIN)]),
        tag(0x0004, "ThumbnailBPG", &[Binary]),
        tag(0x0005, "AnimationControl", &[Unknown, Binary]),
    ],
    ..TableDef::new("BPG::Extensions")
};

/// BPG information.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(4, "PixelFormat", &[
            Format("int16u"),
            Mask(0xe000),
            PrintMap(&[
                (0, "Grayscale"),
                (1, "4:2:0 (chroma at 0.5, 0.5)"),
                (2, "4:2:2 (chroma at 0.5, 0)"),
                (3, "4:4:4"),
                (4, "4:2:0 (chroma at 0, 0.5)"),
                (5, "4:2:2 (chroma at 0, 0)"),
            ]),
        ]),
        tag(6, "ImageWidth", &[Format("var_ue7")]),
        tag(7, "ImageHeight", &[Format("var_ue7")]),
        tag(8, "ImageLength", &[Format("var_ue7")]),
        key("4.1", "Alpha", &[
            Format("int16u"),
            Mask(0x1004),
            BitShift(0),
            PrintHex,
            PrintMap(&[
                (0, "No Alpha Plane"),
                (4, "Alpha Exists (W color component)"),
                (0x1000, "Alpha Exists (color not premultiplied)"),
                (0x1004, "Alpha Exists (color premultiplied)"),
            ]),
        ]),
        key("4.2", "BitDepth", &[Format("int16u"), Mask(0xf00), ValueConv(|v, _| v + 8)]),
        key("4.3", "ColorSpace", &[
            Format("int16u"),
            Mask(0xf0),
            PrintMap(&[
                (0, "YCbCr (BT 601)"),
                (1, "RGB"),
                (2, "YCgCo"),
                (3, "YCbCr (BT 709)"),
                (4, "YCbCr (BT 2020)"),
                (5, "BT 2020 Constant Luminance"),
            ]),
        ]),
        key("4.4", "Flags", &[
            Format("int16u"),
            Mask(0xb),
            PrintBits(&[(0, "Animation"), (1, "Limited Range"), (3, "Extension Present")]),
        ]),
    ],
    ..TableDef::binary("BPG::Main")
};
