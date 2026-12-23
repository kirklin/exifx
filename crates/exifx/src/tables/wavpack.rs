// SPDX-License-Identifier: GPL-3.0-or-later
//! Read metadata from WavPack audio files.

use super::def::{key, TableDef};
use super::def::Attr::*;

pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Audio"],
    format: "int32u",
    tags: &[
        key("6.1", "BytesPerSample", &[Mask(0x3), ValueConv(|v, _| v + 1)]),
        key("6.2", "AudioType", &[Mask(0x4), PrintMap(&[(0, "Stereo"), (1, "Mono")])]),
        key("6.3", "Compression", &[Mask(0x8), PrintMap(&[(0, "Lossless"), (1, "Hybrid")])]),
        key("6.4", "DataFormat", &[Mask(0x80), PrintMap(&[(0, "Integer"), (1, "Floating Point")])]),
        key("6.5", "SampleRate", &[
            Priority(0),
            Mask(0x7800000),
            PrintMap(&[
                (0, "6000"),
                (1, "8000"),
                (2, "9600"),
                (3, "11025"),
                (4, "12000"),
                (5, "16000"),
                (6, "22050"),
                (7, "24000"),
                (8, "32000"),
                (9, "44100"),
                (10, "48000"),
                (11, "64000"),
                (12, "88200"),
                (13, "96000"),
                (14, "192000"),
                (15, "Custom"),
            ]),
        ]),
    ],
    ..TableDef::binary("WavPack::Main")
};
