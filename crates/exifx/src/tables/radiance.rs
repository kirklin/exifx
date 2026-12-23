// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Radiance RGBE HDR meta information.

use super::def::{key, TableDef};
use super::def::Attr::*;

/// Radiance tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("_command", "Command", &[]),
        key("_comment", "Comment", &[]),
        key("_orient", "Orientation", &[PrintText(&[
            ("+X +Y", "Rotate 90 CW"),
            ("+X -Y", "Mirror horizontal and rotate 270 CW"),
            ("+Y +X", "Mirror vertical"),
            ("+Y -X", "Rotate 180"),
            ("-X +Y", "Mirror horizontal and rotate 90 CW"),
            ("-X -Y", "Rotate 270 CW"),
            ("-Y +X", "Horizontal (normal)"),
            ("-Y -X", "Mirror horizontal"),
        ])]),
        key("colorcorr", "ColorCorrection", &[]),
        key("exposure", "Exposure", &[]),
        key("format", "Format", &[]),
        key("gamma", "Gamma", &[]),
        key("pixaspect", "PixelAspectRatio", &[]),
        key("primaries", "ColorPrimaries", &[]),
        key("software", "Software", &[]),
        key("view", "View", &[]),
    ],
    ..TableDef::new("Radiance::Main")
};
