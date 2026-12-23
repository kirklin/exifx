// SPDX-License-Identifier: GPL-3.0-or-later
//! Read PostScript meta information.

use super::{icc_profile, photoshop, print_date, xmp};
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::postscript::{image_size, process_ps};
use crate::write::dummy_write;

/// Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("ImageHeight", "", &[
            Desire(&[(0, "Main:PostScript:ImageData"), (1, "PostScript:BoundingBox")]),
            ValueConv(|_, cx| image_size(&cx.val, true)),
        ]),
        key("ImageWidth", "", &[
            Desire(&[(0, "Main:PostScript:ImageData"), (1, "PostScript:BoundingBox")]),
            ValueConv(|_, cx| image_size(&cx.val, false)),
        ]),
    ],
    ..TableDef::new("PostScript::Composite")
};

/// PostScript tag table.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_ps),
    write: Some(dummy_write),
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("AI12_BuildNumber", "AIBuildNumber", &[]),
        key("AI3_ColorUsage", "AIColorUsage", &[]),
        key("AI5_FileFormat", "AIFileFormat", &[]),
        key("AI5_NumLayers", "AINumLayers", &[]),
        key("AI5_RulerUnits", "AIRulerUnits", &[PrintMap(&[
            (0, "Inches"),
            (1, "Millimeters"),
            (2, "Points"),
            (3, "Picas"),
            (4, "Centimeters"),
            (6, "Pixels"),
        ])]),
        key("AI5_TargetResolution", "AITargetResolution", &[]),
        key("AI8_CreatorVersion", "AICreatorVersion", &[]),
        key("AI9_ColorModel", "AIColorModel", &[PrintMap(&[(1, "RGB"), (2, "CMYK")])]),
        key("Author", "", &[Group2("Author"), Priority(0), Writable("string")]),
        key("BeginDocument", "EmbeddedFile", &[SubTable(&MAIN)]),
        key("BeginICCProfile", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("BeginPhotoshop", "PhotoshopData", &[SubTable(&photoshop::MAIN)]),
        key("BoundingBox", "", &[Priority(0)]),
        key("Copyright", "", &[Priority(0), Writable("string")]),
        key("CreationDate", "CreateDate", &[
            Group2("Time"),
            Priority(0),
            Writable("string"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Creator", "", &[Priority(0), Writable("string")]),
        key("EmbeddedFileName", "", &[]),
        key("For", "", &[Priority(0), Writable("string")]),
        key("ImageData", "", &[Priority(0)]),
        key("Keywords", "", &[Priority(0), Writable("string")]),
        key("ModDate", "ModifyDate", &[
            Group2("Time"),
            Priority(0),
            Writable("string"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Pages", "", &[Priority(0)]),
        key("Routing", "", &[Priority(0), Writable("string")]),
        key("Subject", "", &[Priority(0), Writable("string")]),
        key("TIFFPreview", "", &[Group2("Preview"), Binary]),
        key("Title", "", &[Priority(0), Writable("string")]),
        key("Version", "", &[Priority(0), Writable("string")]),
        key("begin_xml_packet", "XMP", &[SubTable(&xmp::MAIN)]),
    ],
    ..TableDef::new("PostScript::Main")
};
