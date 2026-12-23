// SPDX-License-Identifier: GPL-3.0-or-later
//! Read DSF meta information.

use super::def::{tag, TableDef};
use super::def::Attr::*;

/// DSF header format.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Audio"],
    format: "int32u",
    tags: &[
        tag(3, "FormatVersion", &[]),
        tag(4, "FormatID", &[PrintMap(&[(0, "DSD Raw")])]),
        tag(5, "ChannelType", &[PrintMap(&[
            (1, "Mono"),
            (2, "Stereo (Left, Right)"),
            (3, "3 Channels (Left, Right, Center)"),
            (4, "Quad (Left, Right, Back L, Back R)"),
            (5, "4 Channels (Left, Right, Center, Bass)"),
            (6, "5 Channels (Left, Right, Center, Back L, Back R)"),
            (7, "5.1 Channels (Left, Right, Center, Bass, Back L, Back R)"),
        ])]),
        tag(6, "ChannelCount", &[]),
        tag(7, "SampleRate", &[]),
        tag(8, "BitsPerSample", &[]),
        tag(9, "SampleCount", &[Format("int64u")]),
        tag(11, "BlockSize", &[]),
    ],
    ..TableDef::binary("DSF::Main")
};
