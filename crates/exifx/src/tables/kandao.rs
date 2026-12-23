// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Kandao MP4 metadata.

use super::print_date;
use super::def::{choice, info, key, tag, text_id, Data, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::gps::{to_degrees, to_dms, DmsFormat};
use crate::formats::kandao::process_kandao;
use crate::value::*;

/// Kandao format codes.
pub static FORMAT: TextNames = &[
    ("BOOL", "int8u"),
    ("CHAR", "string"),
    ("DOUBLE", "double"),
    ("FLOAT", "float"),
    ("S16", "int16s"),
    ("S32", "int32s"),
    ("S64", "int64s"),
    ("S8", "int8s"),
    ("U16", "int16u"),
    ("U32", "int32u"),
    ("U64", "int64u"),
    ("U8", "int8u"),
];

/// (ISP = Image Signal Processor?)
pub static FRAME_ISP: TableDef = TableDef {
    groups: ["Kandao", "KVAR", "Other"],
    tags: &[tag(0, "TimeStamp", &[Unknown, Format("int32u")]), tag(4, "FrameISP_4", &[Unknown, Format("float[2]")])],
    ..TableDef::binary("Kandao::FrameISP")
};

pub static GPS: TableDef = TableDef {
    groups: ["Kandao", "KVAR", "Location"],
    tags: &[
        tag(0, "TimeStamp", &[Format("int32u")]),
        tag(4, "GPSLatitude", &[
            Format("double"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(12, "GPSLongitude", &[
            Format("double"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(20, "GPSAltitude", &[
            Format("double"),
            PrintConv(|v, _| {
                let t = sprintf!("%.6f", v);
                let t = re!(r"\.?0+$").replace(&t, "");
                cat![t, " m"]
            }),
        ]),
    ],
    ..TableDef::binary("Kandao::GPS")
};

pub static GPSX: TableDef = TableDef {
    groups: ["Kandao", "GPS", "Location"],
    tags: &[
        tag(0, "TimeStamp", &[Format("int32u")]),
        tag(4, "GPSDateTime", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Format("int64u"),
            ValueConv(|v, _| cat![unix_time_digits(v / 1000, false, 3), "Z"]),
            PrintConv(print_date),
        ]),
        tag(12, "GPSLatitude", &[
            Format("double"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(20, "GPSLongitude", &[
            Format("double"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(28, "GPSAltitude", &[
            Format("double"),
            PrintConv(|v, _| {
                let t = sprintf!("%.6f", v);
                let t = re!(r"\.?0+$").replace(&t, "");
                cat![t, " m"]
            }),
        ]),
    ],
    ..TableDef::binary("Kandao::GPSX")
};

/// IMU gyroscope data.
pub static IMU: TableDef = TableDef {
    groups: ["Kandao", "KVAR", "Location"],
    tags: &[
        tag(0, "TimeStamp", &[Format("int64u")]),
        tag(8, "Gyroscope", &[Format("int16s[3]")]),
        tag(14, "Accelerometer", &[Format("int16s[3]")]),
    ],
    ..TableDef::binary("Kandao::IMU")
};

/// Kandao 'kvar' and 'kfix' information.
pub static MAIN: TableDef = TableDef {
    groups: ["Kandao", "KVAR", "Camera"],
    process: Some(process_kandao),
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        key("AE_METERING", "AEMetering", &[]),
        key("AE_MODE", "AEMode", &[]),
        key("AF_FN", "AF_FN", &[]),
        key("AUDIO_GAIN", "AudioGain", &[]),
        key("AWB_CCT", "AWB_CCT", &[]),
        key("AWB_MODE", "AWBMode", &[]),
        key("BAT_TEMP", "BatteryTemperature", &[]),
        key("CAPTURE_MODE", "CaptureMode", &[]),
        key("CENTER_SHIFT", "CenterShift", &[]),
        key("COVER_MODE", "CoverMode", &[]),
        key("CPU_TEMP", "CPUTemperature", &[ValueConv(|v, _| v / 10)]),
        key("CUSTOMIZED", "Customized", &[]),
        key("DASHBOARD", "Dashboard", &[]),
        key("DISTORTION", "Distortion", &[]),
        key("DYNAMIC_RANGE", "DynamicRange", &[]),
        key("EV", "EV", &[]),
        key("EXP", "Exp", &[]),
        key("FAN_LEVEL", "FanLevel", &[]),
        key("FAN_MODE", "FanMode", &[]),
        key("FOV", "FOV", &[]),
        key("FRAME_ISP", "", &[SubTable(&FRAME_ISP), RecordSize(12)]),
        key("GAINMAP0", "GainMap0", &[]),
        key("GAINMAP1", "GainMap1", &[]),
        choice(text_id("GPS"), &[
            info("", &[
                DataCondition(|cx| re!(r"^\xff{4}").is_match(cx.data)),
                SubDirectory(&SubDir { start: Some(Start::At(4)), ..SubDir::of(&GPS) }),
                RecordSize(28),
            ]),
            info("", &[SubTable(&GPS), RecordSize(20)]),
        ]),
        key("GPSX", "", &[SubTable(&GPSX), RecordSize(36)]),
        key("GPS_CAPTIME", "GPSCaptureTime", &[
            Group2("Time"),
            ValueConv(|v, _| cat![unix_time_digits(v / 1000, false, 3), "Z"]),
            PrintConv(print_date),
        ]),
        key("HDR", "HDR", &[]),
        key("HW_VER", "HardwareVersion", &[]),
        key("IMAGE_STYLE", "ImageStyle", &[]),
        key("IMU", "", &[SubTable(&IMU), RecordSize(20)]),
        key("INFO", "Info", &[]),
        key("INPUT_INSERT", "InputInsert", &[]),
        key("INTERVAL", "Interval", &[]),
        key("ISO", "ISO", &[]),
        key("ISP", "ISP", &[]),
        key("ISP_VER", "ISPVersion", &[]),
        key("LENS", "LensData", &[]),
        key("LENS_INDEX", "LensIndex", &[Format("int16u")]),
        key("LENS_OTP_ID0", "Lens0OTP_ID", &[]),
        key("LENS_OTP_ID1", "Lens1OTP_ID", &[]),
        key("LENS_SN0", "Lens0SerialNumber", &[]),
        key("LENS_SN1", "Lens1SerialNumber", &[]),
        key("NEED_LSC", "NeedLDSC", &[]),
        key("OUTPUT_INSERT", "OutputInsert", &[]),
        key("PRODUCT", "Model", &[]),
        key("PROJECT", "Project", &[]),
        key("PROJECTION", "Projection", &[]),
        key("PR_VER", "ProductVersion", &[]),
        key("PTS", "PresentationTimeStamp", &[Binary, Format("undef")]),
        key("PTS_UNIT", "TimeStampUnit", &[PrintMap(&[(0, "ms"), (1, "Subtle"), (2, "ns")])]),
        key("SHUTTER", "Shutter", &[]),
        key("SN", "SerialNumber", &[]),
        key("STEREO", "Stereo", &[]),
        key("STITCHED", "Stitched", &[]),
        key("SW_VER", "SoftwareVersion", &[]),
        key("TOTAL_FRAME", "TotalFrames", &[]),
        key("TOTAL_TIME_MS", "TotalTime", &[ValueConv(|v, _| v / 1000)]),
        key("VIDEO_BITRATE", "VideoBitrate", &[PrintConv(|v, _| cat![v / 1e6, " Mbps"])]),
        key("VIDEO_CAPTIME", "VideoCaptureTime", &[
            Group2("Time"),
            ValueConv(|v, _| re!(r"^(\d{4})-(\d{2})-").replace(v, "$1:$2:")),
            PrintConv(print_date),
        ]),
        key("VIDEO_CODECTYPE", "VideoCodec", &[]),
        key("VIDEO_FORMAT", "VideoFormat", &[]),
        key("VIDEO_RESOLUTION", "VideoResolution", &[]),
        key("YAW", "Yaw", &[]),
    ],
    ..TableDef::new("Kandao::Main")
};
