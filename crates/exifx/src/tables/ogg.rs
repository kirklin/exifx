// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Ogg meta information.

use super::{flac, id3, opus, theora, vorbis};
use super::def::{key, TableDef};
use super::def::Attr::*;

/// Information types recognized in Ogg files.
pub static MAIN: TableDef = TableDef {
    tags: &[
        key("FLAC", "", &[SubTable(&flac::MAIN)]),
        key("ID3", "", &[SubTable(&id3::MAIN)]),
        key("Opus", "", &[SubTable(&opus::MAIN)]),
        key("theora", "", &[SubTable(&theora::MAIN)]),
        key("vorbis", "", &[SubTable(&vorbis::MAIN)]),
    ],
    ..TableDef::new("Ogg::Main")
};
