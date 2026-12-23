// SPDX-License-Identifier: GPL-3.0-or-later
//! Read MPEG-1 and MPEG-2 meta information.

use super::def::{choice, info, key, tag, text_id, Data, Lookup, TableDef};
use super::def::Attr::*;
use crate::value::*;

pub static AUDIO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        key("Bit11-12", "MPEGAudioVersion", &[
            RawConv(|v, cx| cx.keep("MPEG_Vers", v)),
            PrintMap(&[(0, "2.5"), (2, "2"), (3, "1")]),
        ]),
        key("Bit13-14", "AudioLayer", &[
            RawConv(|v, cx| cx.keep("MPEG_Layer", v)),
            PrintMap(&[(1, "3"), (2, "2"), (3, "1")]),
        ]),
        choice(text_id("Bit16-19"), &[
            info("AudioBitrate", &[
                Condition(|cx| cx.get("MPEG_Vers") == 3 && cx.get("MPEG_Layer") == 3),
                ValueLookup(&Lookup {
                    numbers: &[
                        (0, "free"),
                        (1, "32000"),
                        (2, "64000"),
                        (3, "96000"),
                        (4, "128000"),
                        (5, "160000"),
                        (6, "192000"),
                        (7, "224000"),
                        (8, "256000"),
                        (9, "288000"),
                        (10, "320000"),
                        (11, "352000"),
                        (12, "384000"),
                        (13, "416000"),
                        (14, "448000"),
                    ],
                    ..Lookup::EMPTY
                }),
                PrintConv(|v, _| bitrate(v)),
            ]),
            info("AudioBitrate", &[
                Condition(|cx| cx.get("MPEG_Vers") == 3 && cx.get("MPEG_Layer") == 2),
                ValueLookup(&Lookup {
                    numbers: &[
                        (0, "free"),
                        (1, "32000"),
                        (2, "48000"),
                        (3, "56000"),
                        (4, "64000"),
                        (5, "80000"),
                        (6, "96000"),
                        (7, "112000"),
                        (8, "128000"),
                        (9, "160000"),
                        (10, "192000"),
                        (11, "224000"),
                        (12, "256000"),
                        (13, "320000"),
                        (14, "384000"),
                    ],
                    ..Lookup::EMPTY
                }),
                PrintConv(|v, _| bitrate(v)),
            ]),
            info("AudioBitrate", &[
                Condition(|cx| cx.get("MPEG_Vers") == 3 && cx.get("MPEG_Layer") == 1),
                ValueLookup(&Lookup {
                    numbers: &[
                        (0, "free"),
                        (1, "32000"),
                        (2, "40000"),
                        (3, "48000"),
                        (4, "56000"),
                        (5, "64000"),
                        (6, "80000"),
                        (7, "96000"),
                        (8, "112000"),
                        (9, "128000"),
                        (10, "160000"),
                        (11, "192000"),
                        (12, "224000"),
                        (13, "256000"),
                        (14, "320000"),
                    ],
                    ..Lookup::EMPTY
                }),
                PrintConv(|v, _| bitrate(v)),
            ]),
            info("AudioBitrate", &[
                Condition(|cx| cx.get("MPEG_Vers") != 3 && cx.get("MPEG_Layer") == 3),
                ValueLookup(&Lookup {
                    numbers: &[
                        (0, "free"),
                        (1, "32000"),
                        (2, "48000"),
                        (3, "56000"),
                        (4, "64000"),
                        (5, "80000"),
                        (6, "96000"),
                        (7, "112000"),
                        (8, "128000"),
                        (9, "144000"),
                        (10, "160000"),
                        (11, "176000"),
                        (12, "192000"),
                        (13, "224000"),
                        (14, "256000"),
                    ],
                    ..Lookup::EMPTY
                }),
                PrintConv(|v, _| bitrate(v)),
            ]),
            info("AudioBitrate", &[
                Condition(|cx| cx.get("MPEG_Vers") != 3 && cx.get("MPEG_Layer").truthy()),
                ValueLookup(&Lookup {
                    numbers: &[
                        (0, "free"),
                        (1, "8000"),
                        (2, "16000"),
                        (3, "24000"),
                        (4, "32000"),
                        (5, "40000"),
                        (6, "48000"),
                        (7, "56000"),
                        (8, "64000"),
                        (9, "80000"),
                        (10, "96000"),
                        (11, "112000"),
                        (12, "128000"),
                        (13, "144000"),
                        (14, "160000"),
                    ],
                    ..Lookup::EMPTY
                }),
                PrintConv(|v, _| bitrate(v)),
            ]),
        ]),
        choice(text_id("Bit20-21"), &[
            info("SampleRate", &[
                Condition(|cx| cx.get("MPEG_Vers") == 3),
                PrintMap(&[(0, "44100"), (1, "48000"), (2, "32000")]),
            ]),
            info("SampleRate", &[
                Condition(|cx| cx.get("MPEG_Vers") == 2),
                PrintMap(&[(0, "22050"), (1, "24000"), (2, "16000")]),
            ]),
            info("SampleRate", &[
                Condition(|cx| cx.get("MPEG_Vers") == 0),
                PrintMap(&[(0, "11025"), (1, "12000"), (2, "8000")]),
            ]),
        ]),
        key("Bit24-25", "ChannelMode", &[
            RawConv(|v, cx| cx.keep("MPEG_Mode", v)),
            PrintMap(&[(0, "Stereo"), (1, "Joint Stereo"), (2, "Dual Channel"), (3, "Single Channel")]),
        ]),
        key("Bit26", "MSStereo", &[Condition(|cx| cx.get("MPEG_Layer") == 1), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("Bit26-27", "ModeExtension", &[
            Condition(|cx| cx.get("MPEG_Layer") > 1),
            PrintMap(&[(0, "Bands 4-31"), (1, "Bands 8-31"), (2, "Bands 12-31"), (3, "Bands 16-31")]),
        ]),
        key("Bit27", "IntensityStereo", &[
            Condition(|cx| cx.get("MPEG_Layer") == 1),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        key("Bit28", "CopyrightFlag", &[PrintMap(&[(0, "False"), (1, "True")])]),
        key("Bit29", "OriginalMedia", &[PrintMap(&[(0, "False"), (1, "True")])]),
        key("Bit30-31", "Emphasis", &[PrintMap(&[(0, "None"), (1, "50/15 ms"), (2, "reserved"), (3, "CCIT J.17")])]),
    ],
    ..TableDef::new("MPEG::Audio")
};

/// Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    tags: &[
        key("AudioBitrate", "", &[
            Group2("Audio"),
            Require(&[
                (0, "MPEG:MPEGAudioVersion"),
                (1, "MPEG:SampleRate"),
                (2, "MPEG:VBRBytes"),
                (3, "MPEG:VBRFrames"),
            ]),
            ValueConv(|_, cx| {
                if !cx.val[3].truthy() {
                    return Undef;
                }
                let mfs = &cx.prt[1] / (if cx.val[0] == 3 { 144 } else { 72 });
                mfs * &cx.val[2] / &cx.val[3]
            }),
            PrintConv(|v, _| bitrate(v)),
        ]),
        key("Duration", "", &[
            Group2("Video"),
            Priority(-1),
            Require(&[(0, "FileSize")]),
            Desire(&[
                (1, "ID3Size"),
                (2, "MPEG:AudioBitrate"),
                (3, "MPEG:VideoBitrate"),
                (4, "MPEG:VBRFrames"),
                (5, "MPEG:SampleRate"),
                (6, "MPEG:MPEGAudioVersion"),
            ]),
            ValueConv(|_, cx| {
                if cx.val[4].truthy() && cx.val[5].is_defined() && cx.val[6].is_defined() {
                    let mfs = &cx.prt[5] / (if cx.val[6] == 3 { 144 } else { 72 });
                    return 8 * &cx.val[4] / mfs;
                }
                if !(cx.val[2].truthy() || cx.val[3].truthy()) {
                    return Undef;
                }
                if cx.val[2].truthy() && !re!(r"^\d+$").is_match(&cx.val[2]) {
                    return Undef;
                }
                if cx.val[3].truthy() && !re!(r"^\d+$").is_match(&cx.val[3]) {
                    return Undef;
                }
                8 * (&cx.val[0] - cx.val[1].truthy_or(0)) / (cx.val[2].truthy_or(0) + cx.val[3].truthy_or(0))
            }),
            PrintConv(|v, _| cat![duration(v), " (approx)"]),
        ]),
    ],
    ..TableDef::new("MPEG::Composite")
};

/// Lame header tags.
pub static LAME: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(9, "LameMethod", &[
            Mask(0xf),
            PrintMap(&[
                (1, "CBR"),
                (2, "ABR"),
                (3, "VBR (old/rh)"),
                (4, "VBR (new/mtrh)"),
                (5, "VBR (old/rh)"),
                (6, "VBR"),
                (8, "CBR (2-pass)"),
                (9, "ABR (2-pass)"),
            ]),
        ]),
        tag(10, "LameLowPassFilter", &[ValueConv(|v, _| v * 100), PrintConv(|v, _| cat![v / 1000, " kHz"])]),
        tag(20, "LameBitrate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| bitrate(v))]),
        tag(24, "LameStereoMode", &[
            Mask(0x1c),
            PrintMap(&[
                (0, "Mono"),
                (1, "Stereo"),
                (2, "Dual Channels"),
                (3, "Joint Stereo"),
                (4, "Forced Joint Stereo"),
                (6, "Auto"),
                (7, "Intensity Stereo"),
            ]),
        ]),
    ],
    ..TableDef::binary("MPEG::Lame")
};

pub static VIDEO: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        key("Bit00-11", "ImageWidth", &[]),
        key("Bit12-23", "ImageHeight", &[]),
        key("Bit24-27", "AspectRatio", &[
            ValueLookup(&Lookup {
                numbers: &[
                    (1, "1"),
                    (2, "0.6735"),
                    (3, "0.7031"),
                    (4, "0.7615"),
                    (5, "0.8055"),
                    (6, "0.8437"),
                    (7, "0.8935"),
                    (8, "0.9157"),
                    (9, "0.9815"),
                    (10, "1.0255"),
                    (11, "1.0695"),
                    (12, "1.095"),
                    (13, "1.1575"),
                    (14, "1.2015"),
                ],
                ..Lookup::EMPTY
            }),
            PrintLookup(&Lookup {
                numbers: &[(1, "1:1")],
                texts: &[
                    ("0.6735", "0.6735"),
                    ("0.7031", "16:9, 625 line, PAL"),
                    ("0.7615", "0.7615"),
                    ("0.8055", "0.8055"),
                    ("0.8437", "16:9, 525 line, NTSC"),
                    ("0.8935", "0.8935"),
                    ("0.9157", "4:3, 625 line, PAL, CCIR601"),
                    ("0.9815", "0.9815"),
                    ("1.0255", "1.0255"),
                    ("1.0695", "1.0695"),
                    ("1.095", "4:3, 525 line, NTSC, CCIR601"),
                    ("1.1575", "1.1575"),
                    ("1.2015", "1.2015"),
                ],
                ..Lookup::EMPTY
            }),
        ]),
        key("Bit28-31", "FrameRate", &[
            ValueLookup(&Lookup {
                numbers: &[
                    (1, "23.976"),
                    (2, "24"),
                    (3, "25"),
                    (4, "29.97"),
                    (5, "30"),
                    (6, "50"),
                    (7, "59.94"),
                    (8, "60"),
                ],
                ..Lookup::EMPTY
            }),
            PrintConv(|v, _| cat![v, " fps"]),
        ]),
        key("Bit32-49", "VideoBitrate", &[
            ValueConv(|v, _| if v == "262143" { "Variable".into() } else { v * 400 }),
            PrintConv(|v, _| bitrate(v)),
        ]),
    ],
    ..TableDef::new("MPEG::Video")
};

pub static XING: TableDef = TableDef {
    groups: ["", "", "Audio"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        tag(0x0001, "VBRFrames", &[]),
        tag(0x0002, "VBRBytes", &[]),
        tag(0x0003, "VBRScale", &[]),
        tag(0x0004, "Encoder", &[]),
        tag(0x0005, "LameVBRQuality", &[]),
        tag(0x0006, "LameQuality", &[]),
        tag(0x0007, "LameHeader", &[SubTable(&LAME)]),
    ],
    ..TableDef::new("MPEG::Xing")
};
