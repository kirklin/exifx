// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Monkey's Audio meta information.

use super::def::{key, tag, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// APE Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[key("Duration", "", &[
        Require(&[
            (0, "APE:SampleRate"),
            (1, "APE:TotalFrames"),
            (2, "APE:BlocksPerFrame"),
            (3, "APE:FinalFrameBlocks"),
        ]),
        RawConv(|_, cx| {
            if cx.val[0].truthy() && cx.val[1].truthy() {
                ((&cx.val[1] - 1) * &cx.val[2] + &cx.val[3]) / &cx.val[0]
            } else {
                Undef
            }
        }),
        PrintConv(|v, _| duration(v)),
    ])],
    ..TableDef::new("APE::Composite")
};

/// APE metadata blocks.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        key("Album", "", &[]),
        key("Artist", "", &[]),
        key("DURATION", "Duration", &[
            ValueConv(|v, _| {
                let mut v = v.clone();
                if v < 0 && v >= -2147483648 {
                    v += 4294967296;
                }
                v * 1e-7
            }),
            PrintConv(|v, _| duration(v)),
        ]),
        key("Genre", "", &[]),
        key("Title", "", &[]),
        key("Tool Name", "ToolName", &[]),
        key("Tool Version", "ToolVersion", &[]),
        key("Track", "", &[]),
        key("Year", "", &[]),
    ],
    ..TableDef::new("APE::Main")
};

/// APE MAC header version 3.98 or later.
pub static NEW_HEADER: TableDef = TableDef {
    groups: ["", "MAC", "Audio"],
    format: "int16u",
    tags: &[
        tag(0, "CompressionLevel", &[]),
        tag(2, "BlocksPerFrame", &[Format("int32u")]),
        tag(4, "FinalFrameBlocks", &[Format("int32u")]),
        tag(6, "TotalFrames", &[Format("int32u")]),
        tag(8, "BitsPerSample", &[]),
        tag(9, "Channels", &[]),
        tag(10, "SampleRate", &[Format("int32u")]),
    ],
    ..TableDef::binary("APE::NewHeader")
};

/// APE MAC header version 3.97 or earlier.
pub static OLD_HEADER: TableDef = TableDef {
    groups: ["", "MAC", "Audio"],
    format: "int16u",
    tags: &[
        tag(0, "APEVersion", &[ValueConv(|v, _| v / 1000)]),
        tag(1, "CompressionLevel", &[]),
        tag(3, "Channels", &[]),
        tag(4, "SampleRate", &[Format("int32u")]),
        tag(10, "TotalFrames", &[Format("int32u")]),
        tag(12, "FinalFrameBlocks", &[Format("int32u")]),
    ],
    ..TableDef::binary("APE::OldHeader")
};
