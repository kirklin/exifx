// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write FLIF meta information.

use super::{exif, icc_profile, xmp};
use super::def::{key, tag, Data, Lookup, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::tiff::{process_exif, write_tiff};

pub static FLIF_MAP: TextNames = &[
    ("EXIF", "FLIF"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("ICC_Profile", "FLIF"),
    ("IFD0", "EXIF"),
    ("IFD1", "IFD0"),
    ("InteropIFD", "ExifIFD"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("XMP", "FLIF"),
];

/// FLIF tags.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("dec"))]))],
    tags: &[
        tag(0, "ImageType", &[PrintLookup(&Lookup {
            numbers: &[(1, "Grayscale (non-interlaced)"), (3, "RGB (non-interlaced)"), (4, "RGBA (non-interlaced)")],
            texts: &[
                ("A", "Grayscale (interlaced)"),
                ("C", "RGB (interlaced)"),
                ("D", "RGBA (interlaced)"),
                ("Q", "Grayscale Animation (non-interlaced)"),
                ("S", "RGB Animation (non-interlaced)"),
                ("T", "RGBA Animation (non-interlaced)"),
                ("a", "Grayscale Animation (interlaced)"),
                ("c", "RGB Animation (interlaced)"),
                ("d", "RGBA Animation (interlaced)"),
            ],
            ..Lookup::EMPTY
        })]),
        tag(1, "BitDepth", &[PrintMap(&[(0, "Custom"), (1, "8"), (2, "16")])]),
        tag(2, "ImageWidth", &[]),
        tag(3, "ImageHeight", &[]),
        tag(4, "AnimationFrames", &[]),
        tag(5, "Encoding", &[PrintMap(&[(0, "FLIF16")])]),
        key("eXif", "EXIF", &[SubDirectory(&SubDir {
            start: Some(Start::At(6)),
            process: Some(process_exif),
            write: Some(write_tiff),
            more: &[("Header", Data::Str("Exif\0\0"))],
            ..SubDir::of(&exif::MAIN)
        })]),
        key("eXmp", "XMP", &[SubTable(&xmp::MAIN)]),
        key("iCCP", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
    ],
    ..TableDef::new("FLIF::Main")
};
