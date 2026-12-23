// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Redcode R3D video files.

use super::{print_date, Cx};
use super::def::{key, tag, Data, Names, TableDef};
use super::def::Attr::*;
use crate::formats::exif::print_exposure_time;
use crate::value::*;

/// RED format codes.
pub static RED_FORMAT: Names = &[
    (0, "int8u"),
    (1, "string"),
    (2, "float"),
    (3, "int8u"),
    (4, "int16u"),
    (5, "int8s"),
    (6, "int32s"),
    (7, "undef"),
    (8, "int32u"),
    (9, "undef"),
];

/// RED directory tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Camera"],
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        tag(0x1000, "StartEdgeCode", &[]),
        tag(0x1001, "StartTimecode", &[Group2("Time")]),
        tag(0x1002, "OtherDate1", &[Group2("Time"), ValueConv(other_date1_value)]),
        tag(0x1003, "OtherDate2", &[Group2("Time"), ValueConv(other_date1_value)]),
        tag(0x1004, "OtherDate3", &[Group2("Time"), ValueConv(other_date1_value)]),
        tag(0x1005, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| re!(r"(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})").replace(v, "$1:$2:$3 $4:$5:")),
            PrintConv(print_date),
        ]),
        tag(0x1006, "SerialNumber", &[]),
        tag(0x1019, "CameraType", &[]),
        tag(0x101a, "ReelNumber", &[Group2("Video")]),
        tag(0x101b, "Take", &[Group2("Video")]),
        tag(0x1023, "DateCreated", &[Group2("Time"), ValueConv(|v, _| re!(r"(\d{4})(\d{2})").replace(v, "$1:$2:"))]),
        tag(0x1024, "TimeCreated", &[Group2("Time"), ValueConv(|v, _| re!(r"(\d{2})(\d{2})").replace(v, "$1:$2:"))]),
        tag(0x1025, "FirmwareVersion", &[]),
        tag(0x1029, "ReelTimecode", &[Group2("Time")]),
        tag(0x102a, "StorageType", &[]),
        tag(0x1030, "StorageFormatDate", &[
            Group2("Time"),
            ValueConv(|v, _| re!(r"(\d{4})(\d{2})").replace(v, "$1:$2:")),
        ]),
        tag(0x1031, "StorageFormatTime", &[
            Group2("Time"),
            ValueConv(|v, _| re!(r"(\d{2})(\d{2})").replace(v, "$1:$2:")),
        ]),
        tag(0x1032, "StorageSerialNumber", &[]),
        tag(0x1033, "StorageModel", &[]),
        tag(0x1036, "AspectRatio", &[]),
        tag(0x1042, "Revision", &[]),
        tag(0x1051, "CameraPosition", &[]),
        tag(0x1052, "ClipID", &[]),
        tag(0x1056, "OriginalFileName", &[]),
        tag(0x106e, "LensMake", &[]),
        tag(0x106f, "LensNumber", &[]),
        tag(0x1070, "LensModel", &[]),
        tag(0x1071, "Model", &[Description("Camera Model Name")]),
        tag(0x107c, "CameraOperator", &[Group2("Author")]),
        tag(0x1086, "VideoFormat", &[Group2("Video")]),
        tag(0x1096, "Filter", &[]),
        tag(0x10a0, "Brain", &[]),
        tag(0x10a1, "Sensor", &[]),
        tag(0x10ad, "StartEdgeCode", &[]),
        tag(0x10ae, "StartTimecode", &[]),
        tag(0x10be, "Quality", &[]),
        tag(0x10c1, "Camera3D_LUT", &[]),
        tag(0x10c4, "AudioFileName", &[]),
        tag(0x10c7, "NDFilterType", &[]),
        tag(0x2008, "ExposureTime", &[ValueConv(|v, _| v / 1e6), PrintConv(|v, _| print_exposure_time(v))]),
        tag(0x200d, "ColorTemperature", &[]),
        tag(0x200e, "Tint", &[]),
        tag(0x2013, "Contrast", &[]),
        tag(0x204b, "RGBCurves", &[]),
        tag(0x2066, "OriginalFrameRate", &[Group2("Video"), PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        tag(0x20ac, "OutputToneMap", &[]),
        tag(0x3055, "LensMount", &[]),
        tag(0x3094, "ImagePipeline", &[]),
        tag(0x30a5, "HighlightRollOff", &[]),
        tag(0x30a8, "OutputToneMap", &[]),
        tag(0x30af, "SensorSensitivityID", &[]),
        tag(0x4037, "CropArea", &[]),
        tag(0x403b, "ISO", &[]),
        tag(0x4069, "NDStops", &[ValueConv(|v, _| {
            let v = re!(" .*").replace(v, "");
            v / 100
        })]),
        tag(0x406a, "FNumber", &[ValueConv(|v, _| v / 10)]),
        tag(0x406b, "FocalLength", &[]),
        tag(0x409b, "SensorSize", &[]),
        tag(0x6065, "FirmwareRevision", &[PrintConv(|v, _| sprintf!("%x", v))]),
        tag(0x606c, "FocusDistance", &[
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| if v > 0 { cat![v, " m"] } else { "inf".into() }),
        ]),
        tag(0x6074, "FocusDistanceNear", &[
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| if v > 0 { cat![v, " m"] } else { "inf".into() }),
        ]),
        tag(0x6075, "FocusDistanceFar", &[
            ValueConv(|v, _| v / 1000),
            PrintConv(|v, _| if v > 0 { cat![v, " m"] } else { "inf".into() }),
        ]),
        tag(0x60b0, "FrameRate", &[ValueConv(|v, _| v / 1001)]),
        tag(0x60bf, "RecordFrameRate", &[ValueConv(|v, _| v / 1001)]),
        tag(0x60d0, "FocalLength", &[ValueConv(|v, _| v / 1000), PrintConv(|v, _| cat![v, " mm"])]),
        key("RED1", "Red1Header", &[SubTable(&RED1)]),
        key("RED2", "Red2Header", &[SubTable(&RED2)]),
    ],
    ..TableDef::new("Red::Main")
};

/// RED1 file header.
pub static RED1: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(7, "RedcodeVersion", &[Format("string[1]")]),
        tag(54, "ImageWidth", &[Format("int16u")]),
        tag(58, "ImageHeight", &[Format("int16u")]),
        tag(62, "FrameRate", &[Format("rational32u"), PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        tag(67, "OriginalFileName", &[Format("string[32]")]),
    ],
    ..TableDef::binary("Red::RED1")
};

/// RED2 file header.
pub static RED2: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(7, "RedcodeVersion", &[Format("string[1]")]),
        tag(76, "ImageWidth", &[Format("int32u")]),
        tag(80, "ImageHeight", &[Format("int32u")]),
        tag(86, "FrameRate", &[
            Format("int16u[3]"),
            ValueConv(|v, _| {
                let a = v.words();
                (&a[1] * 0x10000 + &a[2]) / &a[0]
            }),
            PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
        ]),
    ],
    ..TableDef::binary("Red::RED2")
};

fn other_date1_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = re!(r"(\d{4})_(\d{2})_").replace(v, "$1:$2:");
    v.tr("_", " ", "")
}
