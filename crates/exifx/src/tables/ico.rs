// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Windows ICO and CUR files.

use super::def::{choice, id, info, tag, TableDef};
use super::def::Attr::*;

pub static ICON_DIR: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(0, "ImageWidth", &[ValueConv(|v, _| if v.truthy() { v.clone() } else { v + 256 })]),
        tag(1, "ImageHeight", &[ValueConv(|v, _| if v.truthy() { v.clone() } else { v + 256 })]),
        tag(2, "NumColors", &[]),
        choice(id(4), &[
            info("ColorPlanes", &[Condition(|cx| cx.get("FileType") == "ICO"), Format("int16u")]),
            info("HotspotX", &[Format("int16u")]),
        ]),
        choice(id(6), &[
            info("BitsPerPixel", &[Condition(|cx| cx.get("FileType") == "ICO"), Format("int16u")]),
            info("HotspotY", &[Format("int16u")]),
        ]),
        tag(8, "ImageLength", &[Format("int32u")]),
    ],
    ..TableDef::binary("ICO::IconDir")
};

pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(2, "ImageType", &[Format("int16u"), PrintMap(&[(1, "Icon"), (2, "Cursor")])]),
        tag(4, "ImageCount", &[Format("int16u"), RawConv(|v, cx| cx.keep("ImageCount", v))]),
        tag(6, "IconDir", &[SubTable(&ICON_DIR)]),
    ],
    ..TableDef::binary("ICO::Main")
};
