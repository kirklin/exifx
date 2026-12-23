// SPDX-License-Identifier: GPL-3.0-or-later
//! Read meta information from H.264 video.

use super::{exif, print_date, Cx};
use super::def::{key, tag, Data, Lookup, Names, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::exif::{exif_date, print_exposure_time, print_fraction};
use crate::formats::gps::{convert_time_stamp, print_time_stamp, to_degrees, to_dms, DmsFormat};
use crate::formats::h264::process_sei_dir;
use crate::value::*;

/// Lookup for camera manufacturer name.
pub static CONV_MAKE: Names = &[(259, "Panasonic"), (264, "Sony"), (4113, "Canon"), (4356, "JVC")];

/// ConsumerCamera1 information.
pub static CAMERA1: TableDef = TableDef {
    groups: ["", "", "Camera"],
    first_entry: Some(0),
    tag_prefix: Some("Camera1"),
    print_conv: Some(|v, _| sprintf!("0x%.2x", v)),
    tags: &[
        tag(0, "ApertureSetting", &[
            PrintHex,
            PrintLookup(&Lookup {
                numbers: &[(0xfe, "Closed"), (0xff, "Auto")],
                other: Some(|v, _, _| sprintf!("%.1f", pow(2, (v & 0x3f) / 8))),
                ..Lookup::EMPTY
            }),
        ]),
        tag(1, "Gain", &[
            Mask(0xf),
            ValueConv(|v, _| (v - 1) * 3),
            PrintConv(|v, _| if v == 42 { "Out of range".into() } else { cat![v, " dB"] }),
        ]),
        tag(3, "Focus", &[
            ValueConv(|v, _| unless(v == 0xff, v)),
            PrintConv(|v, _| {
                let foc = (v & 0x7e) / (if (v & 0x01).truthy() { 40 } else { 400 });
                cat![if (v & 0x80).truthy() { "Manual" } else { "Auto" }, " (", foc, ")"]
            }),
        ]),
        key("1.1", "ExposureProgram", &[
            Mask(0xf0),
            ValueConv(|v, _| unless(v == 15, v)),
            PrintMap(&[
                (0, "Program AE"),
                (1, "Gain"),
                (2, "Shutter speed priority AE"),
                (3, "Aperture-priority AE"),
                (4, "Manual"),
            ]),
        ]),
        key("2.1", "WhiteBalance", &[
            Mask(0xe0),
            ValueConv(|v, _| unless(v == 7, v)),
            PrintMap(&[(0, "Auto"), (1, "Hold"), (2, "1-Push"), (3, "Daylight")]),
        ]),
    ],
    ..TableDef::binary("H264::Camera1")
};

/// ConsumerCamera2 information.
pub static CAMERA2: TableDef = TableDef {
    groups: ["", "", "Camera"],
    first_entry: Some(0),
    tag_prefix: Some("Camera2"),
    print_conv: Some(|v, _| sprintf!("0x%.2x", v)),
    tags: &[tag(1, "ImageStabilization", &[
        PrintHex,
        PrintLookup(&Lookup {
            numbers: &[(0, "Off"), (0x3f, "On (0x3f)"), (0xbf, "Off (0xbf)"), (0xff, "n/a")],
            other: Some(|v, _, _| sprintf!("%s (0x%.2x)", if (v & 0x10).truthy() { "On" } else { "Off" }, v)),
            ..Lookup::EMPTY
        }),
    ])],
    ..TableDef::binary("H264::Camera2")
};

/// Camera info 0xee.
pub static FRAME_INFO: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int8u",
    first_entry: Some(0),
    tags: &[tag(0, "CaptureFrameRate", &[]), tag(1, "VideoFrameRate", &[])],
    ..TableDef::binary("H264::FrameInfo")
};

/// H.264 Supplemental Enhancement Information User Data.
pub static MDPM: TableDef = TableDef {
    groups: ["", "", "Camera"],
    process: Some(process_sei_dir),
    tag_prefix: Some("MDPM"),
    tags: &[
        tag(0x0013, "TimeCode", &[ValueConv(|v, _| sprintf!("%.2x:%.2x:%.2x:%.2x", unpack("C*", v).reversed()))]),
        tag(0x0018, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Combine(1),
            ValueConv(date_time_original),
            PrintConv(print_date),
        ]),
        tag(0x0070, "Camera1", &[SubTable(&CAMERA1)]),
        tag(0x0071, "Camera2", &[SubTable(&CAMERA2)]),
        tag(0x007f, "Shutter", &[SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&SHUTTER) })]),
        tag(0x00a0, "ExposureTime", &[
            Group2("Image"),
            Format("rational32u"),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(0x00a1, "FNumber", &[Group2("Image"), Format("rational32u")]),
        tag(0x00a2, "ExposureProgram", &[
            Format("int32u"),
            PrintMap(&[
                (0, "Not Defined"),
                (1, "Manual"),
                (2, "Program AE"),
                (3, "Aperture-priority AE"),
                (4, "Shutter speed priority AE"),
                (5, "Creative (Slow speed)"),
                (6, "Action (High speed)"),
                (7, "Portrait"),
                (8, "Landscape"),
            ]),
        ]),
        tag(0x00a3, "BrightnessValue", &[Group2("Image"), Format("rational32s")]),
        tag(0x00a4, "ExposureCompensation", &[
            Group2("Image"),
            Format("rational32s"),
            PrintConv(|v, _| print_fraction(v)),
        ]),
        tag(0x00a5, "MaxApertureValue", &[
            Format("rational32u"),
            ValueConv(|v, _| pow(2, v / 2)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
        ]),
        tag(0x00a6, "Flash", &[Format("int32u"), PrintHex, PrintLookup(&exif::FLASH)]),
        tag(0x00a7, "CustomRendered", &[
            Group2("Image"),
            Format("int32u"),
            PrintMap(&[(0, "Normal"), (1, "Custom")]),
        ]),
        tag(0x00a8, "WhiteBalance", &[Priority(0), Format("int32u"), PrintMap(&[(0, "Auto"), (1, "Manual")])]),
        tag(0x00a9, "FocalLengthIn35mmFormat", &[Format("rational32u"), PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x00aa, "SceneCaptureType", &[
            Format("int32u"),
            PrintMap(&[(0, "Standard"), (1, "Landscape"), (2, "Portrait"), (3, "Night")]),
        ]),
        tag(0x00b0, "GPSVersionID", &[
            Group1("GPS"),
            Group2("Location"),
            Format("int8u"),
            Count(4),
            PrintConv(|v, _| v.tr(" ", ".", "")),
        ]),
        tag(0x00b1, "GPSLatitudeRef", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        tag(0x00b2, "GPSLatitude", &[
            Group1("GPS"),
            Group2("Location"),
            Format("rational32u"),
            Combine(2),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x00b5, "GPSLongitudeRef", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        tag(0x00b6, "GPSLongitude", &[
            Group1("GPS"),
            Group2("Location"),
            Format("rational32u"),
            Combine(2),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x00b9, "GPSAltitudeRef", &[
            Group1("GPS"),
            Group2("Location"),
            Format("int32u"),
            ValueConv(|v, _| Value::from(if v.truthy() { 1 } else { 0 })),
            PrintMap(&[(0, "Above Sea Level"), (1, "Below Sea Level")]),
        ]),
        tag(0x00ba, "GPSAltitude", &[Group1("GPS"), Group2("Location"), Format("rational32u")]),
        tag(0x00bb, "GPSTimeStamp", &[
            Group1("GPS"),
            Group2("Time"),
            Format("rational32u"),
            Combine(2),
            ValueConv(|v, _| convert_time_stamp(v).into()),
            PrintConv(|v, _| print_time_stamp(&v.to_str()).into()),
        ]),
        tag(0x00be, "GPSStatus", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintText(&[("A", "Measurement Active"), ("V", "Measurement Void")]),
        ]),
        tag(0x00bf, "GPSMeasureMode", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintMap(&[(2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")]),
        ]),
        tag(0x00c0, "GPSDOP", &[
            Description("GPS Dilution Of Precision"),
            Group1("GPS"),
            Group2("Location"),
            Format("rational32u"),
        ]),
        tag(0x00c1, "GPSSpeedRef", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintText(&[("K", "km/h"), ("M", "mph"), ("N", "knots")]),
        ]),
        tag(0x00c2, "GPSSpeed", &[Group1("GPS"), Group2("Location"), Format("rational32u")]),
        tag(0x00c3, "GPSTrackRef", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(0x00c4, "GPSTrack", &[Group1("GPS"), Group2("Location"), Format("rational32u")]),
        tag(0x00c5, "GPSImgDirectionRef", &[
            Group1("GPS"),
            Group2("Location"),
            Format("string"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(0x00c6, "GPSImgDirection", &[Group1("GPS"), Group2("Location"), Format("rational32u")]),
        tag(0x00c7, "GPSMapDatum", &[Group1("GPS"), Group2("Location"), Format("string"), Combine(1)]),
        tag(0x00ca, "GPSDateStamp", &[
            Group1("GPS"),
            Group2("Time"),
            Format("string"),
            Combine(2),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
        ]),
        tag(0x00e0, "MakeModel", &[SubTable(&MAKE_MODEL)]),
        tag(0x00e1, "RecInfo", &[Condition(|cx| cx.make() == "Canon"), SubTable(&REC_INFO)]),
        tag(0x00e4, "Model", &[
            Condition(|cx| cx.make() == "Sony"),
            Description("Camera Model Name"),
            Format("string"),
            Combine(2),
            RawConv(|v, _| unless(v == "", v)),
        ]),
        tag(0x00ee, "FrameInfo", &[Condition(|cx| cx.make() == "Canon"), SubTable(&FRAME_INFO)]),
    ],
    ..TableDef::new("H264::MDPM")
};

/// Information extracted from H.264 video streams.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Video"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[key("ImageHeight", "", &[]), key("ImageWidth", "", &[]), key("MDPM", "", &[SubTable(&MDPM)])],
    ..TableDef::new("H264::Main")
};

/// Camera info 0xe0.
pub static MAKE_MODEL: TableDef = TableDef {
    groups: ["", "", "Camera"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[tag(0, "Make", &[
        RawConv(|v, cx| {
            cx.set("Make", CONV_MAKE.look_up(v).unwrap_or("Unknown"));
            v.clone()
        }),
        PrintHex,
        PrintMap(CONV_MAKE),
    ])],
    ..TableDef::binary("H264::MakeModel")
};

/// Camera info 0xe1.
pub static REC_INFO: TableDef = TableDef {
    groups: ["", "", "Camera"],
    format: "int8u",
    first_entry: Some(0),
    tags: &[tag(0, "RecordingMode", &[PrintMap(&[(2, "XP+"), (4, "SP"), (5, "LP"), (6, "FXP"), (7, "MXP")])])],
    ..TableDef::binary("H264::RecInfo")
};

/// Camera info 0x7f.
pub static SHUTTER: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tag_prefix: Some("Shutter"),
    print_conv: Some(|v, _| sprintf!("0x%.2x", v)),
    tags: &[key("1.1", "ExposureTime", &[
        Mask(0x7fff),
        RawConv(|v, _| unless(v == 0x7fff, v)),
        ValueConv(|v, _| v / 28125),
        PrintConv(|v, _| print_exposure_time(v)),
    ])],
    ..TableDef::binary("H264::Shutter")
};

/// The digits of the date and time are decimal ones, and the first byte has the time zone.
fn date_time_original(v: &Value, _: &mut Cx<'_>) -> Value {
    let zone = unpack1("C", v);
    let has = |bit: i64| (&zone & bit).truthy();
    sprintf!(
        "%.2x%.2x:%.2x:%.2x %.2x:%.2x:%.2x%s%.2d:%s%s",
        unpack("x1C*", v),
        if has(0x20) { "-" } else { "+" },
        (&zone >> 1) & 0x0f,
        if has(0x01) { "30" } else { "00" },
        if has(0x40) { " DST" } else { "" },
    )
}
