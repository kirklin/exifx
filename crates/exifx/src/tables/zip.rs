// SPDX-License-Identifier: GPL-3.0-or-later
//! Read ZIP archive meta information.

use super::{print_date, Cx};
use super::def::{key, tag, Data, TableDef, TextNames};
use super::def::Attr::*;
use crate::value::*;

/// IWork file types based on names of files found in the zip archive.
pub static IWORK_FILE: TextNames = &[("Index/Slide.iwa", "KEY"), ("Index/Tables/DataList.iwa", "NUMBERS")];

pub static IWORK_TYPE: TextNames = &[
    ("KEY", "KEY"),
    ("KTH", "KTH"),
    ("NMBTEMPLATE", "NMBTEMPLATE"),
    ("NUMBERS", "NUMBERS"),
    ("PAGES", "PAGES"),
];

/// File types for recognized Open Document "mimetype" values.
pub static OPEN_DOC_TYPE: TextNames = &[
    ("application/epub+zip", "EPUB"),
    ("application/vnd.adobe.indesign-idml-package", "IDML"),
    ("application/vnd.oasis.opendocument.chart", "ODC"),
    ("application/vnd.oasis.opendocument.database", "ODB"),
    ("application/vnd.oasis.opendocument.formula", "ODF"),
    ("application/vnd.oasis.opendocument.graphics", "ODG"),
    ("application/vnd.oasis.opendocument.image", "ODI"),
    ("application/vnd.oasis.opendocument.presentation", "ODP"),
    ("application/vnd.oasis.opendocument.spreadsheet", "ODS"),
    ("application/vnd.oasis.opendocument.text", "ODT"),
];

/// GNU ZIP tags.
pub static GZIP: TableDef = TableDef {
    groups: ["", "", "Other"],
    tags: &[
        tag(2, "Compression", &[PrintMap(&[(8, "Deflated")])]),
        tag(3, "Flags", &[PrintBits(&[
            (0, "Text"),
            (1, "CRC16"),
            (2, "ExtraFields"),
            (3, "FileName"),
            (4, "Comment"),
        ])]),
        tag(4, "ModifyDate", &[
            Group2("Time"),
            Format("int32u"),
            ValueConv(|v, _| unix_time(v, true)),
            PrintConv(print_date),
        ]),
        tag(8, "ExtraFlags", &[PrintMap(&[(0, "(none)"), (2, "Maximum Compression"), (4, "Fastest Algorithm")])]),
        tag(9, "OperatingSystem", &[PrintMap(&[
            (0, "FAT filesystem (MS-DOS, OS/2, NT/Win32)"),
            (1, "Amiga"),
            (2, "VMS (or OpenVMS)"),
            (3, "Unix"),
            (4, "VM/CMS"),
            (5, "Atari TOS"),
            (6, "HPFS filesystem (OS/2, NT)"),
            (7, "Macintosh"),
            (8, "Z-System"),
            (9, "CP/M"),
            (10, "TOPS-20"),
            (11, "NTFS filesystem (NT)"),
            (12, "QDOS"),
            (13, "Acorn RISCOS"),
            (255, "unknown"),
        ])]),
        tag(10, "ArchivedFileName", &[]),
        tag(11, "Comment", &[]),
    ],
    ..TableDef::binary("ZIP::GZIP")
};

/// ZIP metadata blocks.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Other"],
    format: "int16u",
    tags: &[
        tag(2, "ZipRequiredVersion", &[]),
        tag(
            3,
            "ZipBitFlag",
            &[PrintConv(|v, _| if v.truthy() { sprintf!("0x%.4x", v) } else { v.clone() })],
        ),
        tag(4, "ZipCompression", &[PrintMap(&[
            (0, "None"),
            (1, "Shrunk"),
            (2, "Reduced with compression factor 1"),
            (3, "Reduced with compression factor 2"),
            (4, "Reduced with compression factor 3"),
            (5, "Reduced with compression factor 4"),
            (6, "Imploded"),
            (7, "Tokenized"),
            (8, "Deflated"),
            (9, "Enhanced Deflate using Deflate64(tm)"),
            (10, "Imploded (old IBM TERSE)"),
            (12, "BZIP2"),
            (14, "LZMA (EFS)"),
            (18, "IBM TERSE (new)"),
            (19, "IBM LZ77 z Architecture (PFS)"),
            (96, "JPEG recompressed"),
            (97, "WavPack compressed"),
            (98, "PPMd version I, Rev 1"),
        ])]),
        tag(5, "ZipModifyDate", &[
            Group2("Time"),
            Format("int32u"),
            ValueConv(dos_time),
            PrintConv(print_date),
        ]),
        tag(7, "ZipCRC", &[Format("int32u"), PrintConv(|v, _| sprintf!("0x%.8x", v))]),
        tag(9, "ZipCompressedSize", &[Format("int32u")]),
        tag(11, "ZipUncompressedSize", &[Format("int32u")]),
        tag(13, "ZipFileNameLength", &[
            Hidden,
            RawConv(|v, cx| {
                cx.set("ZipFileNameLength", v);
                Undef
            }),
        ]),
        tag(15, "ZipFileName", &[FormatOf("string", |cx| cx.get("ZipFileNameLength"))]),
        key("_com", "ZipFileComment", &[]),
    ],
    ..TableDef::binary("ZIP::Main")
};

/// RAR v4 tags.
pub static RAR: TableDef = TableDef {
    groups: ["", "", "Other"],
    tags: &[
        tag(0, "CompressedSize", &[Format("int32u")]),
        tag(4, "UncompressedSize", &[Format("int32u")]),
        tag(8, "OperatingSystem", &[PrintMap(&[(0, "MS-DOS"), (1, "OS/2"), (2, "Win32"), (3, "Unix")])]),
        tag(13, "ModifyDate", &[
            Group2("Time"),
            Format("int32u"),
            ValueConv(dos_time),
            PrintConv(print_date),
        ]),
        tag(18, "PackingMethod", &[
            PrintHex,
            PrintMap(&[
                (0x30, "Stored"),
                (0x31, "Fastest"),
                (0x32, "Fast"),
                (0x33, "Normal"),
                (0x34, "Good Compression"),
                (0x35, "Best Compression"),
            ]),
        ]),
        tag(19, "FileNameLength", &[
            Hidden,
            Format("int16u"),
            RawConv(|v, cx| {
                cx.set("FileNameLength", v);
                Undef
            }),
        ]),
        tag(25, "ArchivedFileName", &[FormatOf("string", |cx| cx.get("FileNameLength"))]),
    ],
    ..TableDef::binary("ZIP::RAR")
};

/// RAR v5 tags.
pub static RAR5: TableDef = TableDef {
    groups: ["", "", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("ArchivedFileName", "", &[]),
        key("CompressedSize", "", &[]),
        key("FileVersion", "", &[]),
        key("ModifyDate", "", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v, true)),
            PrintConv(print_date),
        ]),
        key("OperatingSystem", "", &[PrintMap(&[(0, "Win32"), (1, "Unix")])]),
        key("UncompressedSize", "", &[]),
    ],
    ..TableDef::new("ZIP::RAR5")
};

/// The date and time of MS-DOS, with an accuracy of two seconds.
pub fn dos_time(v: &Value, _: &mut Cx<'_>) -> Value {
    sprintf!(
        "%.4d:%.2d:%.2d %.2d:%.2d:%.2d",
        (v >> 25) + 1980,
        (v >> 21) & 0x0f,
        (v >> 16) & 0x1f,
        (v >> 11) & 0x1f,
        (v >> 5) & 0x3f,
        (v & 0x1f) * 2,
    )
}
