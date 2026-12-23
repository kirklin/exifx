// SPDX-License-Identifier: GPL-3.0-or-later
//! Read AAC audio files.

use super::def::{key, Lookup, Names, TableDef};
use super::def::Attr::*;
use crate::formats::flac::process_bit_stream;

pub static CONV_SAMPLE_RATE: Names = &[
    (0, "96000"),
    (1, "88200"),
    (2, "64000"),
    (3, "48000"),
    (4, "44100"),
    (5, "32000"),
    (6, "24000"),
    (7, "22050"),
    (8, "16000"),
    (9, "12000"),
    (10, "11025"),
    (11, "8000"),
    (12, "7350"),
];

pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_bit_stream),
    tags: &[
        key("Bit016-017", "ProfileType", &[PrintMap(&[
            (0, "Main"),
            (1, "Low Complexity"),
            (2, "Scalable Sampling Rate"),
        ])]),
        key("Bit018-021", "SampleRate", &[ValueLookup(&Lookup { numbers: CONV_SAMPLE_RATE, ..Lookup::EMPTY })]),
        key("Bit023-025", "Channels", &[PrintMap(&[
            (0, "?"),
            (1, "1"),
            (2, "2"),
            (3, "3"),
            (4, "4"),
            (5, "5"),
            (6, "5+1"),
            (7, "7+1"),
        ])]),
        key("Encoder", "Encoder", &[]),
    ],
    ..TableDef::new("AAC::Main")
};
