// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Real audio/video meta information.

use super::print_date;
use super::def::{key, tag, Names, TableDef};
use super::def::Attr::*;
use crate::formats::canon::process_serial_data;
use crate::formats::real::{process_real_meta, process_real_properties};
use crate::value::*;

/// Real Metadata property flag bit descriptions.
pub static METADATA_FLAG: Names = &[(0, "Read Only"), (1, "Private"), (2, "Type Descriptor")];

/// Real Metadata property types.
pub static METADATA_FORMAT: &[(i64, Option<&str>)] = &[
    (1, Some("string")),
    (2, Some("string")),
    (3, Some("flag")),
    (4, Some("int32u")),
    (5, Some("undef")),
    (6, Some("string")),
    (7, Some("string")),
    (8, Some("string")),
    (9, None),
    (10, None),
];

/// Real property types.
pub static PROPERTY_TYPE: Names = &[(0, "int32u"), (2, "string")];

/// Pseudo-tags used in RealAudio (RA) files.
pub static AUDIO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        key(".ra3", "RA3", &[SubTable(&AUDIO_V3)]),
        key(".ra4", "RA4", &[SubTable(&AUDIO_V4)]),
        key(".ra5", "RA5", &[SubTable(&AUDIO_V5)]),
    ],
    ..TableDef::new("Real::Audio")
};

pub static AUDIO_V3: TableDef = TableDef {
    groups: ["", "Real-RA3", "Audio"],
    process: Some(process_serial_data),
    format: "int8u",
    tags: &[
        tag(0x0000, "Channels", &[Format("int16u")]),
        tag(0x0001, "Unknown", &[Unknown, Format("int16u[3]")]),
        tag(0x0002, "BytesPerMinute", &[Format("int16u")]),
        tag(0x0003, "AudioBytes", &[Format("int32u")]),
        tag(0x0004, "TitleLen", &[Unknown]),
        tag(0x0005, "Title", &[FormatOf("string", |cx| cx.val[4].clone())]),
        tag(0x0006, "ArtistLen", &[Unknown]),
        tag(0x0007, "Artist", &[Group2("Author"), FormatOf("string", |cx| cx.val[6].clone())]),
        tag(0x0008, "CopyrightLen", &[Unknown]),
        tag(0x0009, "Copyright", &[Group2("Author"), FormatOf("string", |cx| cx.val[8].clone())]),
        tag(0x000a, "CommentLen", &[Unknown]),
        tag(0x000b, "Comment", &[FormatOf("string", |cx| cx.val[10].clone())]),
    ],
    ..TableDef::new("Real::AudioV3")
};

pub static AUDIO_V4: TableDef = TableDef {
    groups: ["", "Real-RA4", "Audio"],
    process: Some(process_serial_data),
    format: "int16u",
    tags: &[
        tag(0x0000, "FourCC1", &[Unknown, Format("undef[4]")]),
        tag(0x0001, "AudioFileSize", &[Unknown, Format("int32u")]),
        tag(0x0002, "Version2", &[Unknown]),
        tag(0x0003, "HeaderSize", &[Unknown, Format("int32u")]),
        tag(0x0004, "CodecFlavorID", &[Unknown]),
        tag(0x0005, "CodedFrameSize", &[Unknown, Format("int32u")]),
        tag(0x0006, "AudioBytes", &[Format("int32u")]),
        tag(0x0007, "BytesPerMinute", &[Format("int32u")]),
        tag(0x0008, "Unknown", &[Unknown, Format("int32u")]),
        tag(0x0009, "SubPacketH", &[Unknown]),
        tag(0x000a, "AudioFrameSize", &[]),
        tag(0x000b, "SubPacketSize", &[Unknown]),
        tag(0x000c, "Unknown", &[Unknown]),
        tag(0x000d, "SampleRate", &[]),
        tag(0x000e, "Unknown", &[Unknown]),
        tag(0x000f, "BitsPerSample", &[]),
        tag(0x0010, "Channels", &[]),
        tag(0x0011, "FourCC2Len", &[Unknown, Format("int8u")]),
        tag(0x0012, "FourCC2", &[Unknown, Format("undef[4]")]),
        tag(0x0013, "FourCC3Len", &[Unknown, Format("int8u")]),
        tag(0x0014, "FourCC3", &[Unknown, Format("undef[4]")]),
        tag(0x0015, "Unknown", &[Unknown, Format("int8u")]),
        tag(0x0016, "Unknown", &[Unknown]),
        tag(0x0017, "TitleLen", &[Unknown, Format("int8u")]),
        tag(0x0018, "Title", &[FormatOf("string", |cx| cx.val[23].clone())]),
        tag(0x0019, "ArtistLen", &[Unknown, Format("int8u")]),
        tag(0x001a, "Artist", &[Group2("Author"), FormatOf("string", |cx| cx.val[25].clone())]),
        tag(0x001b, "CopyrightLen", &[Unknown, Format("int8u")]),
        tag(0x001c, "Copyright", &[Group2("Author"), FormatOf("string", |cx| cx.val[27].clone())]),
        tag(0x001d, "CommentLen", &[Unknown, Format("int8u")]),
        tag(0x001e, "Comment", &[FormatOf("string", |cx| cx.val[29].clone())]),
    ],
    ..TableDef::new("Real::AudioV4")
};

pub static AUDIO_V5: TableDef = TableDef {
    groups: ["", "Real-RA5", "Audio"],
    process: Some(process_serial_data),
    format: "int16u",
    tags: &[
        tag(0x0000, "FourCC1", &[Unknown, Format("undef[4]")]),
        tag(0x0001, "AudioFileSize", &[Unknown, Format("int32u")]),
        tag(0x0002, "Version2", &[Unknown]),
        tag(0x0003, "HeaderSize", &[Unknown, Format("int32u")]),
        tag(0x0004, "CodecFlavorID", &[Unknown]),
        tag(0x0005, "CodedFrameSize", &[Unknown, Format("int32u")]),
        tag(0x0006, "AudioBytes", &[Format("int32u")]),
        tag(0x0007, "BytesPerMinute", &[Format("int32u")]),
        tag(0x0008, "Unknown", &[Unknown, Format("int32u")]),
        tag(0x0009, "SubPacketH", &[Unknown]),
        tag(0x000a, "FrameSize", &[Unknown]),
        tag(0x000b, "SubPacketSize", &[Unknown]),
        tag(0x000c, "SampleRate", &[]),
        tag(0x000d, "SampleRate2", &[Unknown]),
        tag(0x000e, "BitsPerSample", &[Format("int32u")]),
        tag(0x000f, "Channels", &[]),
        tag(0x0010, "Genr", &[Unknown, Format("int32u")]),
        tag(0x0011, "FourCC3", &[Unknown, Format("undef[4]")]),
    ],
    ..TableDef::new("Real::AudioV5")
};

pub static CONTENT_DESCR: TableDef = TableDef {
    groups: ["", "Real-CONT", "Video"],
    process: Some(process_serial_data),
    format: "int16u",
    tags: &[
        tag(0x0000, "TitleLen", &[Unknown]),
        tag(0x0001, "Title", &[FormatOf("string", |cx| cx.val[0].clone())]),
        tag(0x0002, "AuthorLen", &[Unknown]),
        tag(0x0003, "Author", &[Group2("Author"), FormatOf("string", |cx| cx.val[2].clone())]),
        tag(0x0004, "CopyrightLen", &[Unknown]),
        tag(0x0005, "Copyright", &[Group2("Author"), FormatOf("string", |cx| cx.val[4].clone())]),
        tag(0x0006, "CommentLen", &[Unknown]),
        tag(0x0007, "Comment", &[FormatOf("string", |cx| cx.val[6].clone())]),
    ],
    ..TableDef::new("Real::ContentDescr")
};

/// Observed FileInfo properties.
pub static FILE_INFO: TableDef = TableDef {
    groups: ["", "Real-MDPR", "Video"],
    process: Some(process_real_properties),
    tags: &[
        key("Audiences", "", &[]),
        key("Audio Format", "AudioFormat", &[]),
        key("Content Rating", "ContentRating", &[PrintMap(&[
            (0, "No Rating"),
            (1, "All Ages"),
            (2, "Older Children"),
            (3, "Younger Teens"),
            (4, "Older Teens"),
            (5, "Adult Supervision Recommended"),
            (6, "Adults Only"),
        ])]),
        key("Creation Date", "CreateDate", &[
            Group2("Time"),
            ValueConv(|v, _| {
                if let Some(c) = re!(r"(\d+)/(\d+)/(\d+)\s+(\d+):(\d+):(\d+)").captures(v) {
                    sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", c[3], c[2], c[1], c[4], c[5], c[6])
                } else {
                    v.clone()
                }
            }),
            PrintConv(print_date),
        ]),
        key("Description", "", &[]),
        key("File ID", "FileID", &[]),
        key("Generated By", "Software", &[]),
        key("Indexable", "", &[PrintMap(&[(0, "False"), (1, "True")])]),
        key("Keywords", "", &[]),
        key("Modification Date", "ModifyDate", &[
            Group2("Time"),
            ValueConv(|v, _| {
                if let Some(c) = re!(r"(\d+)/(\d+)/(\d+)\s+(\d+):(\d+):(\d+)").captures(v) {
                    sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", c[3], c[2], c[1], c[4], c[5], c[6])
                } else {
                    v.clone()
                }
            }),
            PrintConv(print_date),
        ]),
        key("Target Audiences", "TargetAudiences", &[]),
        key("Video Quality", "VideoQuality", &[]),
        key("audioMode", "AudioMode", &[]),
        key("videoMode", "VideoMode", &[]),
    ],
    ..TableDef::new("Real::FileInfo")
};

/// Tags used in RealMedia (RM, RV and RMVB) files.
pub static MEDIA: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        key("CONT", "", &[SubTable(&CONTENT_DESCR)]),
        key("MDPR", "", &[SubTable(&MEDIA_PROPS)]),
        key("PROP", "", &[SubTable(&PROPERTIES)]),
        key("RJMD", "", &[SubTable(&METADATA)]),
    ],
    ..TableDef::new("Real::Media")
};

pub static MEDIA_PROPS: TableDef = TableDef {
    groups: ["", "Real-MDPR", "Video"],
    process: Some(process_serial_data),
    format: "int32u",
    priority: Some(0),
    tags: &[
        tag(0x0000, "StreamNumber", &[Format("int16u")]),
        tag(0x0001, "StreamMaxBitrate", &[PrintConv(|v, _| bitrate(v))]),
        tag(0x0002, "StreamAvgBitrate", &[PrintConv(|v, _| bitrate(v))]),
        tag(0x0003, "StreamMaxPacketSize", &[]),
        tag(0x0004, "StreamAvgPacketSize", &[]),
        tag(0x0005, "StreamStartTime", &[]),
        tag(0x0006, "StreamPreroll", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| duration(v))]),
        tag(0x0007, "StreamDuration", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| duration(v))]),
        tag(0x0008, "StreamNameLen", &[Unknown, Format("int8u")]),
        tag(0x0009, "StreamName", &[FormatOf("string", |cx| cx.val[8].clone())]),
        tag(0x000a, "StreamMimeLen", &[Unknown, Format("int8u")]),
        tag(0x000b, "StreamMimeType", &[
            FormatOf("string", |cx| cx.val[10].clone()),
            RawConv(|v, cx| cx.keep("RealStreamMime", v)),
        ]),
        tag(0x000c, "FileInfoLen", &[Unknown]),
        tag(0x000d, "FileInfoLen2", &[Condition(|cx| cx.get("RealStreamMime") == "logical-fileinfo"), Unknown]),
        tag(0x000e, "FileInfoVersion", &[Format("int16u")]),
        tag(0x000f, "PhysicalStreams", &[Unknown, Format("int16u")]),
        tag(0x0010, "PhysicalStreamNumbers", &[Unknown, FormatOf("int16u", |cx| cx.val[15].clone())]),
        tag(0x0011, "DataOffsets", &[Unknown, FormatOf("int32u", |cx| cx.val[15].clone())]),
        tag(0x0012, "NumRules", &[Unknown, Format("int16u")]),
        tag(0x0013, "PhysicalStreamNumberMap", &[Unknown, FormatOf("int16u", |cx| cx.val[18].clone())]),
        tag(0x0014, "NumProperties", &[Unknown, Format("int16u")]),
        tag(0x0015, "FileInfoProperties", &[
            FormatOf("undef", |cx| &cx.val[13] - &cx.val[15] * 6 - &cx.val[18] * 2 - 12),
            SubTable(&FILE_INFO),
        ]),
    ],
    ..TableDef::new("Real::MediaProps")
};

/// Real RJMD meta information.
pub static METADATA: TableDef = TableDef {
    groups: ["", "Real-RJMD", "Video"],
    process: Some(process_real_meta),
    tags: &[
        key("Album/Name", "AlbumName", &[]),
        key("Track/Category", "TrackCategory", &[]),
        key("Track/Comments", "TrackComments", &[]),
        key("Track/Lyrics", "TrackLyrics", &[]),
    ],
    ..TableDef::new("Real::Metadata")
};

/// Pseudo-tags used in RealMedia Metafiles and RealMedia Plug-in Metafiles (RAM and RPM)
pub static METAFILE: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[key("txt", "Text", &[]), key("url", "URL", &[])],
    ..TableDef::new("Real::Metafile")
};

pub static PROPERTIES: TableDef = TableDef {
    groups: ["", "Real-PROP", "Video"],
    process: Some(process_serial_data),
    format: "int32u",
    tags: &[
        tag(0x0000, "MaxBitrate", &[PrintConv(|v, _| bitrate(v))]),
        tag(0x0001, "AvgBitrate", &[PrintConv(|v, _| bitrate(v))]),
        tag(0x0002, "MaxPacketSize", &[]),
        tag(0x0003, "AvgPacketSize", &[]),
        tag(0x0004, "NumPackets", &[]),
        tag(0x0005, "Duration", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| duration(v))]),
        tag(0x0006, "Preroll", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| duration(v))]),
        tag(0x0007, "IndexOffset", &[Unknown]),
        tag(0x0008, "DataOffset", &[Unknown]),
        tag(0x0009, "NumStreams", &[Format("int16u")]),
        tag(0x000a, "Flags", &[
            Format("int16u"),
            PrintBits(&[(0, "Allow Recording"), (1, "Perfect Play"), (2, "Live"), (3, "Allow Download")]),
        ]),
    ],
    ..TableDef::new("Real::Properties")
};
