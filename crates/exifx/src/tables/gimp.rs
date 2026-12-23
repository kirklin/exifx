// SPDX-License-Identifier: GPL-3.0-or-later
//! Read meta information from GIMP XCF images.

use super::{exif, icc_profile, iptc, xmp};
use super::def::{key, tag, Data, Lookup, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::tiff::process_exif;
use crate::formats::gimp::process_parasites;
use crate::value::*;

/// Information extracted from the XCF file header.
pub static HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(9, "XCFVersion", &[
            Format("string[5]"),
            DataMember("XCFVersion"),
            RawConv(|v, cx| cx.keep("XCFVersion", v)),
            PrintLookup(&Lookup {
                texts: &[("file", "0"), ("v001", "1"), ("v002", "2")],
                other: Some(|v, _, _| re!("^v0*").replace(v, "")),
                ..Lookup::EMPTY
            }),
        ]),
        tag(14, "ImageWidth", &[Format("int32u")]),
        tag(18, "ImageHeight", &[Format("int32u")]),
        tag(22, "ColorMode", &[
            Format("int32u"),
            PrintMap(&[(0, "RGB Color"), (1, "Grayscale"), (2, "Indexed Color")]),
        ]),
    ],
    ..TableDef::binary("GIMP::Header")
};

/// GIMP XCF properties.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        tag(0x0011, "Compression", &[
            Format("int8u"),
            PrintMap(&[(0, "None"), (1, "RLE Encoding"), (2, "Zlib"), (3, "Fractal")]),
        ]),
        tag(0x0013, "Resolution", &[SubTable(&RESOLUTION)]),
        tag(0x0014, "Tattoo", &[Format("int32u")]),
        tag(0x0015, "Parasites", &[SubTable(&PARASITE)]),
        tag(0x0016, "Units", &[Format("int32u"), PrintMap(&[(1, "Inches"), (2, "mm"), (3, "Points"), (4, "Picas")])]),
        key("header", "", &[SubTable(&HEADER)]),
    ],
    ..TableDef::new("GIMP::Main")
};

/// XCF "Parasite" data (property type 21)
pub static PARASITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_parasites),
    tags: &[
        key("exif-data", "ExifData", &[SubDirectory(&SubDir {
            start: Some(Start::At(6)),
            process: Some(process_exif),
            ..SubDir::of(&exif::MAIN)
        })]),
        key("gimp-comment", "Comment", &[Format("string")]),
        key("gimp-image-metadata", "XML", &[SubTable(&xmp::XML)]),
        key("gimp-metadata", "XMP", &[SubDirectory(&SubDir {
            start: Some(Start::At(10)),
            ..SubDir::of(&xmp::MAIN)
        })]),
        key("icc-profile", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("icc-profile-name", "ICCProfileName", &[Format("string")]),
        key("iptc-data", "IPTCData", &[SubTable(&iptc::MAIN)]),
        key("jpeg-exif-data", "JPEGExifData", &[SubDirectory(&SubDir {
            start: Some(Start::At(6)),
            process: Some(process_exif),
            ..SubDir::of(&exif::MAIN)
        })]),
    ],
    ..TableDef::new("GIMP::Parasite")
};

/// XCF resolution data (property type 19)
pub static RESOLUTION: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "float",
    tags: &[tag(0, "XResolution", &[]), tag(1, "YResolution", &[])],
    ..TableDef::binary("GIMP::Resolution")
};
