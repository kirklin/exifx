// SPDX-License-Identifier: GPL-3.0-or-later
//! Read DjVu archive meta information.

use super::{print_date, xmp};
use super::def::{key, tag, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::djvu::{process_ant, process_bzz, process_meta};
use crate::formats::xmp::xmp_date;
use crate::value::*;

/// Tags found in the DjVu annotation chunk (ANTz or ANTa)
pub static ANT: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_ant),
    tags: &[key("metadata", "", &[SubTable(&META)]), key("xmp", "XMP", &[SubTable(&xmp::MAIN)])],
    ..TableDef::new("DjVu::Ant")
};

/// Information in the DjVu FORM chunk.
pub static FORM: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(0, "SubfileType", &[
        Priority(0),
        Format("undef[4]"),
        PrintText(&[
            ("BM44", "Grayscale IW44"),
            ("DJVI", "Shared component"),
            ("DJVM", "Multi-page document"),
            ("DJVU", "Single-page image"),
            ("PM44", "Color IW44"),
            ("THUM", "Thumbnail image"),
        ]),
    ])],
    ..TableDef::binary("DjVu::Form")
};

/// Information in the DjVu INFO chunk.
pub static INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int8u",
    priority: Some(0),
    tags: &[
        tag(0, "ImageWidth", &[Format("int16u")]),
        tag(2, "ImageHeight", &[Format("int16u")]),
        tag(4, "DjVuVersion", &[
            Description("DjVu Version"),
            Format("int8u[2]"),
            ValueConv(|v, _| {
                if let Some(c) = re!(r"(\d+) (\d+)").captures(v) { cat![c[2], ".", c[1]] } else { cat!["0.", v] }
            }),
        ]),
        tag(6, "SpatialResolution", &[Format("int16u"), ValueConv(|v, _| ((v & 0xff) << 8) + (v >> 8))]),
        tag(8, "Gamma", &[ValueConv(|v, _| v / 10)]),
        tag(9, "Orientation", &[
            Mask(0x7),
            PrintMap(&[(1, "Horizontal (normal)"), (2, "Rotate 180"), (5, "Rotate 90 CW"), (6, "Rotate 270 CW")]),
        ]),
    ],
    ..TableDef::binary("DjVu::Info")
};

/// DjVu chunks that we parse.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("ANTa", "", &[SubTable(&ANT)]),
        key("ANTz", "CompressedAnnotation", &[SubDirectory(&SubDir {
            process: Some(process_bzz),
            ..SubDir::of(&ANT)
        })]),
        key("FORM", "", &[SubTable(&FORM), TypeOnly]),
        key("INCL", "IncludedFileID", &[]),
        key("INFO", "", &[SubTable(&INFO)]),
    ],
    ..TableDef::new("DjVu::Main")
};

/// Tags found in the DjVu annotation metadata.
pub static META: TableDef = TableDef {
    groups: ["", "DjVu-Meta", "Image"],
    process: Some(process_meta),
    tags: &[
        key("Author", "", &[Group2("Author")]),
        key("CreationDate", "CreateDate", &[
            Group2("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            PrintConv(print_date),
        ]),
        key("Creator", "", &[]),
        key("Keywords", "", &[]),
        key("ModDate", "ModifyDate", &[
            Group2("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            PrintConv(print_date),
        ]),
        key("Producer", "", &[]),
        key("Subject", "", &[]),
        key("Title", "", &[]),
        key("Trapped", "", &[ValueConv(|v, _| re!("^/").replace(v, ""))]),
        key("address", "", &[Group2("Location")]),
        key("annote", "Annotation", &[]),
        key("author", "", &[Group2("Author")]),
        key("booktitle", "BookTitle", &[]),
        key("chapter", "", &[]),
        key("crossref", "CrossRef", &[]),
        key("edition", "", &[]),
        key("eprint", "EPrint", &[]),
        key("howpublished", "HowPublished", &[]),
        key("institution", "", &[]),
        key("journal", "", &[]),
        key("key", "", &[]),
        key("month", "", &[Group2("Time")]),
        key("note", "", &[]),
        key("number", "", &[]),
        key("organization", "", &[]),
        key("pages", "", &[]),
        key("publisher", "", &[]),
        key("school", "", &[]),
        key("series", "", &[]),
        key("title", "", &[]),
        key("type", "", &[]),
        key("url", "URL", &[]),
        key("volume", "", &[]),
        key("year", "", &[Group2("Time")]),
    ],
    ..TableDef::new("DjVu::Meta")
};
