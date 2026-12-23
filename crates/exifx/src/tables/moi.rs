// SPDX-License-Identifier: GPL-3.0-or-later
//! Read MOI meta information.

use super::print_date;
use super::def::{tag, Lookup, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// MOI tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(0, "MOIVersion", &[Format("string[2]")]),
        tag(6, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("undef[8]"),
            ValueConv(|v, _| {
                if v.len() < 8 {
                    return Undef;
                }
                let mut parts = unpack("nCCCCn", v);
                parts[5] = &parts[5] / 1000;
                sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%06.3f", parts)
            }),
            PrintConv(print_date),
        ]),
        tag(14, "Duration", &[Format("int32u"), ValueConv(|v, _| v / 1000), PrintConv(|v, _| duration(v))]),
        tag(128, "AspectRatio", &[
            Format("int8u"),
            PrintConv(|v, _| {
                let lo = v & 0x0f;
                let hi = v >> 4;
                let aspect = if lo < 2 {
                    "4:3"
                } else if lo == 4 || lo == 5 {
                    "16:9"
                } else {
                    "Unknown"
                };
                if hi == 4 {
                    cat![aspect, " NTSC"]
                } else if hi == 5 {
                    cat![aspect, " PAL"]
                } else {
                    aspect.into()
                }
            }),
        ]),
        tag(132, "AudioCodec", &[
            Group2("Audio"),
            Format("int16u"),
            PrintHex,
            PrintMap(&[(0xc1, "AC3"), (0x4001, "MPEG")]),
        ]),
        tag(134, "AudioBitrate", &[
            Group2("Audio"),
            Format("int8u"),
            ValueConv(|v, _| v * 16000 + 48000),
            PrintConv(|v, _| bitrate(v)),
        ]),
        tag(218, "VideoBitrate", &[
            Format("int16u"),
            ValueLookup(&Lookup { numbers: &[(0x5896, "8500000"), (0x813d, "5500000")], ..Lookup::EMPTY }),
            PrintHex,
            PrintConv(|v, _| bitrate(v)),
        ]),
    ],
    ..TableDef::binary("MOI::Main")
};
