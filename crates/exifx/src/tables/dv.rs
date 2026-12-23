// SPDX-License-Identifier: GPL-3.0-or-later
//! Read DV meta information.

use super::print_date;
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Tags to extract, in the order we want to extract them.
pub static DV_TAGS: &[&str] = &[
    "DateTimeOriginal",
    "ImageWidth",
    "ImageHeight",
    "Duration",
    "TotalBitrate",
    "VideoFormat",
    "VideoScanType",
    "FrameRate",
    "AspectRatio",
    "Colorimetry",
    "AudioChannels",
    "AudioSampleRate",
    "AudioBitsPerSample",
];

pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Video"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("AspectRatio", "", &[]),
        key("AudioBitsPerSample", "", &[Group2("Audio")]),
        key("AudioChannels", "", &[Group2("Audio")]),
        key("AudioSampleRate", "", &[Group2("Audio")]),
        key("Colorimetry", "", &[]),
        key("DateTimeOriginal", "", &[
            Description("Date/Time Original"),
            Group2("Time"),
            PrintConv(print_date),
        ]),
        key("Duration", "", &[PrintConv(|v, _| duration(v))]),
        key("FrameRate", "", &[PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        key("ImageHeight", "", &[]),
        key("ImageWidth", "", &[]),
        key("TotalBitrate", "", &[PrintConv(|v, _| bitrate(v))]),
        key("VideoFormat", "", &[]),
        key("VideoScanType", "", &[]),
    ],
    ..TableDef::new("DV::Main")
};
