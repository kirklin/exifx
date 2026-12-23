// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Progressive Graphics File meta information.

use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// PGF header information.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    priority: Some(2),
    tags: &[
        tag(3, "PGFVersion", &[PrintConv(|v, _| sprintf!("0x%.2x", v))]),
        tag(8, "ImageWidth", &[Format("int32u")]),
        tag(12, "ImageHeight", &[Format("int32u")]),
        tag(16, "PyramidLevels", &[]),
        tag(17, "Quality", &[]),
        tag(18, "BitsPerPixel", &[]),
        tag(19, "ColorComponents", &[]),
        tag(20, "ColorMode", &[
            RawConv(|v, cx| cx.keep("PGFColorMode", v)),
            PrintMap(&[
                (0, "Bitmap"),
                (1, "Grayscale"),
                (2, "Indexed"),
                (3, "RGB"),
                (4, "CMYK"),
                (7, "Multichannel"),
                (8, "Duotone"),
                (9, "Lab"),
            ]),
        ]),
        tag(21, "BackgroundColor", &[Format("int8u[3]")]),
    ],
    ..TableDef::binary("PGF::Main")
};
