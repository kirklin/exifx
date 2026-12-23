// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Ogg Opus audio meta information.

use super::vorbis;
use super::def::{key, tag, TableDef};
use super::def::Attr::*;
use crate::value::*;

pub static HEADER: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(0, "OpusVersion", &[]),
        tag(1, "AudioChannels", &[]),
        tag(4, "SampleRate", &[Format("int32u")]),
        tag(8, "OutputGain", &[Format("int16u"), ValueConv(|v, _| pow(10, v / 5120))]),
    ],
    ..TableDef::binary("Opus::Header")
};

/// Opus metadata types.
pub static MAIN: TableDef = TableDef {
    tags: &[
        key("OpusHead", "Header", &[SubTable(&HEADER)]),
        key("OpusTags", "Comments", &[SubTable(&vorbis::COMMENTS)]),
    ],
    ..TableDef::new("Opus::Main")
};
