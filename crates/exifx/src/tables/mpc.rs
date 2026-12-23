// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Musepack audio meta information.

use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::flac::process_bit_stream;
use crate::value::*;

/// MPC metadata blocks.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_bit_stream),
    tags: &[
        key("Bit032-063", "TotalFrames", &[]),
        key("Bit080-081", "SampleRate", &[PrintMap(&[(0, "44100"), (1, "48000"), (2, "37800"), (3, "32000")])]),
        key("Bit084-087", "Quality", &[PrintMap(&[
            (1, "Unstable/Experimental"),
            (5, "0"),
            (6, "1"),
            (7, "2 (Telephone)"),
            (8, "3 (Thumb)"),
            (9, "4 (Radio)"),
            (10, "5 (Standard)"),
            (11, "6 (Xtreme)"),
            (12, "7 (Insane)"),
            (13, "8 (BrainDead)"),
            (14, "9"),
            (15, "10"),
        ])]),
        key("Bit088-093", "MaxBand", &[]),
        key("Bit096-111", "ReplayGainTrackPeak", &[]),
        key("Bit112-127", "ReplayGainTrackGain", &[]),
        key("Bit128-143", "ReplayGainAlbumPeak", &[]),
        key("Bit144-159", "ReplayGainAlbumGain", &[]),
        key("Bit179", "FastSeek", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("Bit191", "Gapless", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("Bit216-223", "EncoderVersion", &[PrintConv(|v, _| re!(r"(\d)(\d)(\d)$").replace(v, "$1.$2.$3"))]),
    ],
    ..TableDef::new("MPC::Main")
};
