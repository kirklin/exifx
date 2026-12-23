// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Theora video meta information.

use super::vorbis;
use super::def::{tag, Lookup, SubDir, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Tags extracted from Theora Idenfication header.
pub static IDENTIFICATION: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(0, "TheoraVersion", &[Format("int8u[3]"), PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(7, "ImageWidth", &[Format("int32u"), ValueConv(|v, _| v >> 8)]),
        tag(10, "ImageHeight", &[Format("int32u"), ValueConv(|v, _| v >> 8)]),
        tag(13, "XOffset", &[]),
        tag(14, "YOffset", &[]),
        tag(15, "FrameRate", &[Format("rational64u"), PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        tag(23, "PixelAspectRatio", &[
            Format("int16u[3]"),
            ValueConv(|v, _| {
                let a = v.words();
                ((&a[0] << 8) + (&a[1] >> 8)) / (((&a[1] & 0xff) << 8) + &a[2])
            }),
            PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
        ]),
        tag(29, "ColorSpace", &[PrintMap(&[(0, "Undefined"), (1, "Rec. 470M"), (2, "Rec. 470BG")])]),
        tag(30, "NominalVideoBitrate", &[
            Format("int32u"),
            ValueConv(|v, _| v >> 8),
            PrintLookup(&Lookup {
                numbers: &[(0, "Unspecified")],
                other: Some(|v, _, _| bitrate(v)),
                ..Lookup::EMPTY
            }),
        ]),
        tag(33, "Quality", &[ValueConv(|v, _| v >> 2)]),
        tag(34, "PixelFormat", &[
            ValueConv(|v, _| v >> 3 & 0x3),
            PrintMap(&[(0, "4:2:0"), (2, "4:2:2"), (3, "4:4:4")]),
        ]),
    ],
    ..TableDef::binary("Theora::Identification")
};

/// Theora header types.
pub static MAIN: TableDef = TableDef {
    tags: &[
        tag(0x0080, "Identification", &[SubDirectory(&SubDir {
            byte_order: "BigEndian",
            ..SubDir::of(&IDENTIFICATION)
        })]),
        tag(0x0081, "Comments", &[SubTable(&vorbis::COMMENTS)]),
    ],
    ..TableDef::new("Theora::Main")
};
