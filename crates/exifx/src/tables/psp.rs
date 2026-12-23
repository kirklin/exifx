// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Paint Shop Pro meta information.

use super::{exif, print_date};
use super::def::{choice, id, info, key, tag, Data, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::psp::process_ext_data;
use crate::value::*;

/// The PSP creator data block.
pub static CREATOR: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_ext_data),
    priority: Some(0),
    tags: &[
        tag(0x0000, "Title", &[]),
        tag(0x0001, "CreateDate", &[
            Group2("Time"),
            Format("int32u"),
            ValueConv(|v, _| unix_time(v, true)),
            PrintConv(print_date),
        ]),
        tag(0x0002, "ModifyDate", &[
            Group2("Time"),
            Format("int32u"),
            ValueConv(|v, _| unix_time(v, true)),
            PrintConv(print_date),
        ]),
        tag(0x0003, "Artist", &[Group2("Author")]),
        tag(0x0004, "Copyright", &[Group2("Author")]),
        tag(0x0005, "Description", &[]),
        tag(0x0006, "CreatorAppID", &[Format("int32u"), PrintMap(&[(0, "Unknown"), (1, "Paint Shop Pro")])]),
        tag(0x0007, "CreatorAppVersion", &[
            Format("int8u"),
            Count(4),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", ".", "")),
        ]),
    ],
    ..TableDef::new("PSP::Creator")
};

/// The PSP extended data block.
pub static EXT: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_ext_data),
    tags: &[tag(0x0003, "EXIFInfo", &[SubTable(&exif::MAIN)])],
    ..TableDef::new("PSP::Ext")
};

/// The PSP image block.
pub static IMAGE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ImageWidth", &[Format("int32u")]),
        tag(4, "ImageHeight", &[Format("int32u")]),
        tag(8, "ImageResolution", &[Format("double")]),
        tag(16, "ResolutionUnit", &[Format("int8u"), PrintMap(&[(0, "None"), (1, "inches"), (2, "cm")])]),
        tag(17, "Compression", &[Format("int16u"), PrintMap(&[(0, "None"), (1, "RLE"), (2, "LZ77"), (3, "JPEG")])]),
        tag(19, "BitsPerSample", &[Format("int16u")]),
        tag(21, "Planes", &[Format("int16u")]),
        tag(23, "NumColors", &[Format("int32u")]),
    ],
    ..TableDef::binary("PSP::Image")
};

/// PSP info.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        choice(id(0x0000), &[
            info("ImageInfo", &[
                Condition(|cx| cx.get("PSPFileVersion") > 3),
                SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&IMAGE) }),
            ]),
            info("ImageInfo", &[SubTable(&IMAGE)]),
        ]),
        tag(0x0001, "CreatorInfo", &[SubTable(&CREATOR)]),
        tag(0x000a, "ExtendedInfo", &[SubTable(&EXT)]),
        key("FileVersion", "", &[PrintConv(|v, _| v.tr(" ", ".", ""))]),
    ],
    ..TableDef::new("PSP::Main")
};
