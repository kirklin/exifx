// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Free Lossless Audio Codec information.

use super::{riff, vorbis};
use super::def::{choice, id, info, key, tag, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::flac::process_bit_stream;
use crate::value::*;

/// FLAC composite tags.
pub static COMPOSITE: TableDef = TableDef {
    tags: &[key("Duration", "", &[
        Require(&[(0, "FLAC:SampleRate"), (1, "FLAC:TotalSamples")]),
        ValueConv(
            |_, cx| if cx.val[0].truthy() && cx.val[1].truthy() { &cx.val[1] / &cx.val[0] } else { Undef },
        ),
        PrintConv(|v, _| duration(v)),
    ])],
    ..TableDef::new("FLAC::Composite")
};

/// FLAC metadata blocks.
pub static MAIN: TableDef = TableDef {
    tags: &[
        tag(0x0000, "StreamInfo", &[SubTable(&STREAM_INFO)]),
        tag(0x0001, "Padding", &[Unknown, Binary]),
        choice(id(0x0002), &[
            info("Application_riff", &[
                DataCondition(|cx| {
                    // (everything that isn't the header of a file)
                    cx.data.starts_with("riff") && !cx.data.starts_with("riffRIFF")
                }),
                SubDirectory(&SubDir {
                    start: Some(Start::At(4)),
                    byte_order: "LittleEndian",
                    ..SubDir::of(&riff::MAIN)
                }),
            ]),
            info("ApplicationUnknown", &[Unknown, Binary]),
        ]),
        tag(0x0003, "SeekTable", &[Unknown, Binary]),
        tag(0x0004, "VorbisComment", &[SubTable(&vorbis::COMMENTS)]),
        tag(0x0005, "CueSheet", &[Unknown, Binary]),
        tag(0x0006, "Picture", &[SubTable(&PICTURE)]),
    ],
    ..TableDef::new("FLAC::Main")
};

pub static PICTURE: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32u",
    tags: &[
        tag(0, "PictureType", &[PrintMap(&[
            (0, "Other"),
            (1, "32x32 PNG Icon"),
            (2, "Other Icon"),
            (3, "Front Cover"),
            (4, "Back Cover"),
            (5, "Leaflet"),
            (6, "Media"),
            (7, "Lead Artist"),
            (8, "Artist"),
            (9, "Conductor"),
            (10, "Band"),
            (11, "Composer"),
            (12, "Lyricist"),
            (13, "Recording Studio or Location"),
            (14, "Recording Session"),
            (15, "Performance"),
            (16, "Capture from Movie or Video"),
            (17, "Bright(ly) Colored Fish"),
            (18, "Illustration"),
            (19, "Band Logo"),
            (20, "Publisher Logo"),
        ])]),
        tag(1, "PictureMIMEType", &[Format("var_pstr32")]),
        tag(2, "PictureDescription", &[Format("var_pstr32"), ValueConv(|v, cx| cx.decode_text(v, "UTF8"))]),
        tag(3, "PictureWidth", &[]),
        tag(4, "PictureHeight", &[]),
        tag(5, "PictureBitsPerPixel", &[]),
        tag(6, "PictureIndexedColors", &[]),
        tag(7, "PictureLength", &[]),
        tag(8, "Picture", &[Group2("Preview"), Binary, FormatOf("undef", |cx| cx.val[7].clone())]),
    ],
    ..TableDef::binary("FLAC::Picture")
};

pub static STREAM_INFO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_bit_stream),
    tags: &[
        key("Bit000-015", "BlockSizeMin", &[]),
        key("Bit016-031", "BlockSizeMax", &[]),
        key("Bit032-055", "FrameSizeMin", &[]),
        key("Bit056-079", "FrameSizeMax", &[]),
        key("Bit080-099", "SampleRate", &[]),
        key("Bit100-102", "Channels", &[ValueConv(|v, _| v + 1)]),
        key("Bit103-107", "BitsPerSample", &[ValueConv(|v, _| v + 1)]),
        key("Bit108-143", "TotalSamples", &[]),
        key("Bit144-271", "MD5Signature", &[Format("undef"), ValueConv(|v, _| unpack1("H*", v))]),
    ],
    ..TableDef::new("FLAC::StreamInfo")
};
