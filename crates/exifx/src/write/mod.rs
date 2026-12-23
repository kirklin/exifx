// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing: setting new values, and rewriting files with them.
//!
//! [`writer`] has the core. Some formats are written by the same functions that read them, which are in
//! [`crate::formats`].

pub mod binary;
pub mod canon_raw;
pub mod copy_tags;
pub mod directory;
pub mod exif;
pub mod files;
pub mod fixup;
pub mod image_data;
pub mod info;
pub mod inverse;
pub mod iptc;
pub mod jpeg;
pub mod new_value;
pub mod pdf;
pub mod photoshop;
pub mod png;
pub mod postscript;
pub mod quicktime;
pub mod riff;
pub mod set_value;
pub mod shift;
pub mod state;
pub mod tiff;
pub mod trailers;
pub mod values;
pub mod writer;
pub mod xmp;

use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::value::Str;

/// For tables whose tags can be written, but not by a function of their own.
pub fn dummy_write(_: &mut ExifTool, _: &mut DirInfo, _: Table) -> Option<Str> {
    Some("1".into())
}
