// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Magick Image File Format meta information.

use super::{exif, icc_profile, photoshop, xmp};
use super::def::{choice, info, key, text_id, TableDef};
use super::def::Attr::*;

/// MIFF chunks.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("background-color", "BackgroundColor", &[]),
        key("blue-primary", "BluePrimary", &[]),
        key("border-color", "BorderColor", &[]),
        key("class", "Class", &[]),
        key("colors", "Colors", &[]),
        key("colorspace", "ColorSpace", &[]),
        key("columns", "ImageWidth", &[]),
        key("compression", "Compression", &[]),
        key("delay", "Delay", &[]),
        key("depth", "Depth", &[]),
        key("dispose", "Dispose", &[]),
        key("gamma", "Gamma", &[]),
        key("green-primary", "GreenPrimary", &[]),
        key("id", "ID", &[]),
        key("iterations", "Iterations", &[]),
        key("label", "Label", &[]),
        key("matt-color", "MattColor", &[]),
        key("matte", "Matte", &[]),
        key("montage", "Montage", &[]),
        key("packets", "Packets", &[]),
        key("page", "Page", &[]),
        choice(text_id("profile-APP1"), &[
            info("APP1_Profile", &[SubTable(&exif::MAIN)]),
            info("APP1_Profile", &[SubTable(&xmp::MAIN)]),
        ]),
        key("profile-exif", "EXIF_Profile", &[SubTable(&exif::MAIN)]),
        key("profile-icc", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("profile-iptc", "IPTC_Profile", &[SubTable(&photoshop::MAIN)]),
        key("profile-xmp", "XMP_Profile", &[SubTable(&xmp::MAIN)]),
        key("red-primary", "RedPrimary", &[]),
        key("rendering-intent", "RenderingIntent", &[]),
        key("resolution", "Resolution", &[]),
        key("rows", "ImageHeight", &[]),
        key("scene", "Scene", &[]),
        key("signature", "Signature", &[]),
        key("units", "Units", &[]),
        key("white-point", "WhitePoint", &[]),
    ],
    ..TableDef::new("MIFF::Main")
};
