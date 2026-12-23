// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag tables.

use super::def::{id, tag, TableDef};
use super::def::Attr::*;
use crate::value::*;
use crate::write::tiff::make_tiff_header;

pub static EXTENSION: TableDef = TableDef {
    groups: ["JFIF", "JFXX", "Image"],
    tags: &[
        tag(0x0010, "ThumbnailImage", &[Group2("Preview"), RawConv(|v, cx| cx.valid_image(v))]),
        tag(0x0011, "ThumbnailTIFF", &[
            Group2("Preview"),
            RawConv(|v, _| when(v.len() > 770 && !v.starts_with("\0\0"), v)),
            ValueConv(|v, cx| {
                if !cx.option("Binary").truthy() {
                    return binary(cat!["Binary data ", v.len(), " bytes"]);
                }
                let [width, height] = [get8u(v, 0).to_int(), get8u(v, 1).to_int()];
                let colors = v.substr(2, 768).to_str();
                binary(cat![make_tiff_header(width, height, 1, 8, None, Some(&colors)), v.substr_from(770)])
            }),
        ]),
        tag(0x0013, "ThumbnailTIFF", &[
            Group2("Preview"),
            RawConv(|v, _| when(v.len() > 2 && !v.starts_with("\0\0"), v)),
            ValueConv(|v, cx| {
                if !cx.option("Binary").truthy() {
                    return binary(cat!["Binary data ", v.len(), " bytes"]);
                }
                let [width, height] = [get8u(v, 0).to_int(), get8u(v, 1).to_int()];
                binary(cat![make_tiff_header(width, height, 3, 8, None, None), v.substr_from(2)])
            }),
        ]),
    ],
    ..TableDef::new("JFIF::Extension")
};

pub static MAIN: TableDef = TableDef {
    groups: ["JFIF", "JFIF", "Image"],
    data_members: &[id(2), id(3), id(5)],
    tags: &[
        tag(0, "JFIFVersion", &[Format("int8u[2]"), Mandatory, PrintConv(|v, _| sprintf!("%d.%.2d", v.words()))]),
        tag(2, "ResolutionUnit", &[
            Priority(-1),
            IsWritable,
            Mandatory,
            RawConv(|v, cx| cx.keep("JFIFResolutionUnit", v)),
            PrintMap(&[(0, "None"), (1, "inches"), (2, "cm")]),
        ]),
        tag(3, "XResolution", &[
            Priority(-1),
            Format("int16u"),
            IsWritable,
            Mandatory,
            RawConv(|v, cx| cx.keep("JFIFXResolution", v)),
        ]),
        tag(5, "YResolution", &[
            Priority(-1),
            Format("int16u"),
            IsWritable,
            Mandatory,
            RawConv(|v, cx| cx.keep("JFIFYResolution", v)),
        ]),
        tag(7, "ThumbnailWidth", &[RawConv(|v, cx| {
            if v.truthy() { cx.keep("JFIFThumbnailWidth", v) } else { Undef }
        })]),
        tag(8, "ThumbnailHeight", &[RawConv(|v, cx| {
            if v.truthy() { cx.keep("JFIFThumbnailHeight", v) } else { Undef }
        })]),
        tag(9, "ThumbnailTIFF", &[
            Group2("Preview"),
            FormatOf("undef", |cx| 3 * cx.val[7].truthy_or(0) * cx.val[8].truthy_or(0)),
            RawConv(|v, _| when(v.len() != 0, v)),
            ValueConv(|v, cx| {
                if !cx.option("Binary").truthy() {
                    return binary(cat!["Binary data ", v.len(), " bytes"]);
                }
                let size = ["JFIFThumbnailWidth", "JFIFThumbnailHeight"].map(|name| cx.get(name).to_int());
                binary(cat![make_tiff_header(size[0], size[1], 3, 8, None, None), v])
            }),
        ]),
    ],
    ..TableDef::binary_rw("JFIF::Main")
};
