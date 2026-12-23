// SPDX-License-Identifier: GPL-3.0-or-later
//! Read metadata from PC Paintbrush files.

use super::def::{id, tag, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// PCX info.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    data_members: &[id(4), id(5)],
    tags: &[
        tag(0, "Manufacturer", &[PrintMap(&[(10, "ZSoft")])]),
        tag(1, "Software", &[PrintMap(&[
            (0, "PC Paintbrush 2.5"),
            (2, "PC Paintbrush 2.8 (with palette)"),
            (3, "PC Paintbrush 2.8 (without palette)"),
            (4, "PC Paintbrush for Windows"),
            (5, "PC Paintbrush 3.0+"),
        ])]),
        tag(2, "Encoding", &[PrintMap(&[(1, "RLE")])]),
        tag(3, "BitsPerPixel", &[]),
        tag(4, "LeftMargin", &[Format("int16u"), RawConv(|v, cx| cx.keep("LeftMargin", v))]),
        tag(6, "TopMargin", &[Format("int16u"), RawConv(|v, cx| cx.keep("TopMargin", v))]),
        tag(8, "ImageWidth", &[Format("int16u"), ValueConv(|v, cx| v - cx.get("LeftMargin") + 1)]),
        tag(10, "ImageHeight", &[Format("int16u"), ValueConv(|v, cx| v - cx.get("TopMargin") + 1)]),
        tag(12, "XResolution", &[]),
        tag(14, "YResolution", &[]),
        tag(65, "ColorPlanes", &[]),
        tag(66, "BytesPerLine", &[Format("int16u")]),
        tag(68, "ColorMode", &[PrintMap(&[(0, "n/a"), (1, "Color Palette"), (2, "Grayscale")])]),
        tag(70, "ScreenWidth", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
        tag(72, "ScreenHeight", &[Format("int16u"), RawConv(|v, _| when(v.truthy(), v))]),
    ],
    ..TableDef::binary("PCX::Main")
};
