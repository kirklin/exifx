// SPDX-License-Identifier: GPL-3.0-or-later
//! Read AIFF meta information.

use super::{id3, print_date};
use super::def::{key, tag, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::aiff::process_comment;
use crate::formats::id3::process_id3_file;
use crate::value::*;

pub static COMMENT: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_comment),
    tags: &[
        tag(0x0000, "CommentTime", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v - (66 * 365 + 17) * 24 * 3600, false)),
            PrintConv(print_date),
        ]),
        tag(0x0001, "MarkerID", &[]),
        tag(0x0002, "Comment", &[ValueConv(|v, cx| cx.decode_text(v, "MacRoman"))]),
    ],
    ..TableDef::new("AIFF::Comment")
};

pub static COMMON: TableDef = TableDef {
    groups: ["", "", "Audio"],
    format: "int16u",
    tags: &[
        tag(0, "NumChannels", &[]),
        tag(1, "NumSampleFrames", &[Format("int32u")]),
        tag(3, "SampleSize", &[]),
        tag(4, "SampleRate", &[Format("extended")]),
        tag(9, "CompressionType", &[
            Format("string[4]"),
            PrintText(&[
                ("ACE2", "ACE 2-to-1"),
                ("ACE8", "ACE 8-to-3"),
                ("ALAW", "A-law"),
                ("G722", "G722"),
                ("G726", "G726"),
                ("G728", "G728"),
                ("GSM ", "GSM"),
                ("MAC3", "MAC 3-to-1"),
                ("MAC6", "MAC 6-to-1"),
                ("NONE", "None"),
                ("ULAW", "Mu-law"),
                ("alaw", "a-law"),
                ("sowt", "Little-endian, no compression"),
                ("ulaw", "mu-law"),
            ]),
        ]),
        tag(11, "CompressorName", &[Format("pstring"), ValueConv(|v, cx| cx.decode_text(v, "MacRoman"))]),
    ],
    ..TableDef::binary("AIFF::Common")
};

pub static COMPOSITE: TableDef = TableDef {
    tags: &[key("Duration", "", &[
        Require(&[(0, "AIFF:SampleRate"), (1, "AIFF:NumSampleFrames")]),
        RawConv(
            |_, cx| if cx.val[0].truthy() && cx.val[1].truthy() { &cx.val[1] / &cx.val[0] } else { Undef },
        ),
        PrintConv(|v, _| duration(v)),
    ])],
    ..TableDef::new("AIFF::Composite")
};

pub static FORMAT_VERS: TableDef = TableDef {
    format: "int32u",
    tags: &[tag(0, "FormatVersionTime", &[
        Group2("Time"),
        ValueConv(|v, _| unix_time(v - (66 * 365 + 17) * 24 * 3600, false)),
        PrintConv(print_date),
    ])],
    ..TableDef::binary("AIFF::FormatVers")
};

/// AIFF info.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        key("(c) ", "Copyright", &[Group2("Author"), ValueConv(|v, cx| cx.decode_text(v, "MacRoman"))]),
        key("ANNO", "Annotation", &[ValueConv(|v, cx| cx.decode_text(v, "MacRoman"))]),
        key("APPL", "ApplicationData", &[]),
        key("AUTH", "Author", &[Group2("Author"), ValueConv(|v, cx| cx.decode_text(v, "MacRoman"))]),
        key("COMM", "Common", &[SubTable(&COMMON)]),
        key("COMT", "Comment", &[SubTable(&COMMENT)]),
        key("FVER", "FormatVersion", &[SubTable(&FORMAT_VERS)]),
        key("ID3 ", "ID3", &[SubDirectory(&SubDir { process: Some(process_id3_file), ..SubDir::of(&id3::MAIN) })]),
        key("NAME", "Name", &[ValueConv(|v, cx| cx.decode_text(v, "MacRoman"))]),
    ],
    ..TableDef::new("AIFF::Main")
};
