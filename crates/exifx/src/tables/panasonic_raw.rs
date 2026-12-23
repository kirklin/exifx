// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Panasonic/Leica RAW/RW2/RWL meta information.

use super::{exif, gps, iptc, jpeg, xmp};
use super::def::{key, tag, Base, Data, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use super::panasonic::lens_type_model;
use crate::engine::ExifTool;
use crate::engine::tiff::process_exif;
use crate::formats::exif::{convert_fraction, print_exposure_time};
use crate::formats::panasonic_raw::{
    process_distortion_info, process_jpg_from_raw, write_distortion_info, write_jpg_from_raw,
};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

pub static JPG_FROM_RAW_MAP: TextNames = &[
    ("Comment", "COM"),
    ("EXIF", "IFD0"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("IFD0", "APP1"),
    ("IFD1", "IFD0"),
    ("InteropIFD", "ExifIFD"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
];

pub static PANASONIC_WHITE_BALANCE: Names = &[
    (0, "Auto"),
    (1, "Daylight"),
    (2, "Cloudy"),
    (3, "Tungsten"),
    (4, "n/a"),
    (5, "Flash"),
    (6, "n/a"),
    (7, "n/a"),
    (8, "Custom#1"),
    (9, "Custom#2"),
    (10, "Custom#3"),
    (11, "Custom#4"),
    (12, "Shade"),
    (13, "Kelvin"),
    (16, "AWBc"),
];

/// Panasonic RW2 camera IFD written by GH5 (doesn't seem to be valid for the GF7 or GM5 -- encrypted?)
pub static CAMERA_IFD: TableDef = TableDef {
    groups: ["PanasonicRaw", "CameraIFD", "Camera"],
    more: &[("VARS", Data::Map(&[("MAP_FORMAT", Data::IntMap(&[(257, Data::Int(4)), (258, Data::Int(4))]))]))],
    tags: &[
        tag(0x1001, "MultishotOn", &[Writable("int32u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x1100, "FocusStepNear", &[Writable("int16s")]),
        tag(0x1101, "FocusStepCount", &[Writable("int16s")]),
        tag(0x1102, "FlashFired", &[Writable("int32u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x1105, "ZoomPosition", &[Writable("int32u")]),
        tag(0x1106, "FocusPosition", &[Writable("int32u")]),
        tag(0x1200, "LensAttached", &[Writable("int32u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x1201, "LensTypeMake", &[DataCondition(|cx| cx.format == "int16u"), Writable("int16u")]),
        tag(0x1202, "LensTypeModel", &[
            DataCondition(|cx| cx.format == "int16u"),
            Writable("int16u"),
            RawConv(lens_type_model),
            ValueConv(|v, _| {
                let t = sprintf!("%.4x", v);
                re!("(..)(..)").replace(&t, "$2 $1")
            }),
            ValueConvInv(|v, _| {
                let v = re!("(..) (..)").replace(v, "$2$1");
                hex(&v)
            }),
        ]),
        tag(0x1203, "FocalLengthIn35mmFormat", &[
            Writable("int16u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x1301, "ApertureValue", &[
            Priority(0),
            Writable("int16s"),
            ValueConv(|v, _| pow(2, v / 512)),
            ValueConvInv(|v, _| if v > 0 { 512 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x1302, "ShutterSpeedValue", &[
            Priority(0),
            Writable("int16s"),
            ValueConv(|v, _| if abs(v / 256) < 100 { pow(2, -v / 256) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { -256 * ln(v) / LN_2 } else { (-25600).into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x1303, "SensitivityValue", &[
            Writable("int16s"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256)),
        ]),
        tag(0x1305, "HighISOMode", &[
            Writable("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintMap(&[(1, "On"), (2, "Off")]),
        ]),
        tag(0x1412, "FacesDetected", &[Writable("int8u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x3200, "WB_CFA0_LevelDaylight", &[Writable("int16u")]),
        tag(0x3201, "WB_CFA1_LevelDaylight", &[Writable("int16u")]),
        tag(0x3202, "WB_CFA2_LevelDaylight", &[Writable("int16u")]),
        tag(0x3203, "WB_CFA3_LevelDaylight", &[Writable("int16u")]),
        tag(0x3300, "WhiteBalanceSet", &[Writable("int8u"), PrintMap(PANASONIC_WHITE_BALANCE)]),
        tag(0x3420, "WB_RedLevelAuto", &[Writable("int16u")]),
        tag(0x3421, "WB_BlueLevelAuto", &[Writable("int16u")]),
        tag(0x3501, "Orientation", &[Writable("int8u"), PrintMap(exif::ORIENTATION)]),
        tag(0x3600, "WhiteBalanceDetected", &[Writable("int8u"), PrintMap(PANASONIC_WHITE_BALANCE)]),
    ],
    ..TableDef::new("PanasonicRaw::CameraIFD")
};

/// PanasonicRaw composite tags.
pub static COMPOSITE: TableDef = TableDef {
    tags: &[
        key("ImageHeight", "", &[
            Require(&[(0, "IFD0:SensorTopBorder"), (1, "IFD0:SensorBottomBorder")]),
            ValueConv(|_, cx| &cx.val[1] - &cx.val[0]),
        ]),
        key("ImageWidth", "", &[
            Require(&[(0, "IFD0:SensorLeftBorder"), (1, "IFD0:SensorRightBorder")]),
            ValueConv(|_, cx| &cx.val[1] - &cx.val[0]),
        ]),
    ],
    ..TableDef::new("PanasonicRaw::Composite")
};

/// Lens distortion information (distortion correction equation: Ru = scale*(Rd + a*Rd^3 + b*Rd^5 + c*Rd^7)
pub static DISTORTION_INFO: TableDef = TableDef {
    groups: ["PanasonicRaw", "PanasonicRaw", "Image"],
    process: Some(process_distortion_info),
    write: Some(write_distortion_info),
    check: Some(ExifTool::check_binary_data),
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0x0002, "DistortionParam02", &[ValueConv(|v, _| v / 32768), ValueConvInv(|v, _| v * 32768)]),
        tag(0x0004, "DistortionParam04", &[ValueConv(|v, _| v / 32768), ValueConvInv(|v, _| v * 32768)]),
        tag(0x0005, "DistortionScale", &[
            ValueConv(|v, _| 1 / (1 + v / 32768)),
            ValueConvInv(|v, _| (1 / v - 1) * 32768),
        ]),
        tag(0x0008, "DistortionParam08", &[ValueConv(|v, _| v / 32768), ValueConvInv(|v, _| v * 32768)]),
        tag(0x0009, "DistortionParam09", &[ValueConv(|v, _| v / 32768), ValueConvInv(|v, _| v * 32768)]),
        tag(0x000b, "DistortionParam11", &[ValueConv(|v, _| v / 32768), ValueConvInv(|v, _| v * 32768)]),
        tag(0x000c, "DistortionN", &[Unknown]),
        key("7.1", "DistortionCorrection", &[Mask(0xf), PrintMap(&[(0, "Off"), (1, "On")])]),
    ],
    ..TableDef::new("PanasonicRaw::DistortionInfo")
};

/// Tags found in Panasonic RAW/RW2/RWL images.
pub static MAIN: TableDef = TableDef {
    groups: ["EXIF", "IFD0", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    write_group: "IFD0",
    tags: &[
        tag(0x0001, "PanasonicRawVersion", &[Writable("undef")]),
        tag(0x0002, "SensorWidth", &[]),
        tag(0x0003, "SensorHeight", &[]),
        tag(0x0004, "SensorTopBorder", &[]),
        tag(0x0005, "SensorLeftBorder", &[]),
        tag(0x0006, "SensorBottomBorder", &[]),
        tag(0x0007, "SensorRightBorder", &[]),
        tag(0x0008, "SamplesPerPixel", &[Protected(1), Writable("int16u")]),
        tag(0x0009, "CFAPattern", &[
            Protected(1),
            Writable("int16u"),
            PrintMap(&[
                (0, "n/a"),
                (1, "[Red,Green][Green,Blue]"),
                (2, "[Green,Red][Blue,Green]"),
                (3, "[Green,Blue][Red,Green]"),
                (4, "[Blue,Green][Green,Red]"),
            ]),
        ]),
        tag(0x000a, "BitsPerSample", &[Protected(1), Writable("int16u")]),
        tag(0x000b, "Compression", &[
            Protected(1),
            Writable("int16u"),
            PrintMap(&[
                (34316, "Panasonic RAW 1"),
                (34826, "Panasonic RAW 2"),
                (34828, "Panasonic RAW 3"),
                (34830, "Panasonic RAW 4"),
            ]),
        ]),
        tag(0x000e, "LinearityLimitRed", &[Writable("int16u")]),
        tag(0x000f, "LinearityLimitGreen", &[Writable("int16u")]),
        tag(0x0010, "LinearityLimitBlue", &[Writable("int16u")]),
        tag(0x0011, "RedBalance", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x0012, "BlueBalance", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x0013, "WBInfo", &[SubTable(&WB_INFO)]),
        tag(0x0017, "ISO", &[Writable("int16u")]),
        tag(0x0018, "HighISOMultiplierRed", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x0019, "HighISOMultiplierGreen", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x001a, "HighISOMultiplierBlue", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x001b, "NoiseReductionParams", &[Protected(1), Format("int16u"), Count(-1), Writable("undef")]),
        tag(0x001c, "BlackLevelRed", &[Writable("int16u")]),
        tag(0x001d, "BlackLevelGreen", &[Writable("int16u")]),
        tag(0x001e, "BlackLevelBlue", &[Writable("int16u")]),
        tag(0x0024, "WBRedLevel", &[Writable("int16u")]),
        tag(0x0025, "WBGreenLevel", &[Writable("int16u")]),
        tag(0x0026, "WBBlueLevel", &[Writable("int16u")]),
        tag(0x0027, "WBInfo2", &[SubTable(&WB_INFO2)]),
        tag(0x002d, "RawFormat", &[Protected(1), Writable("int16u")]),
        tag(0x002e, "JpgFromRaw", &[
            Group2("Preview"),
            Binary,
            Protected(1),
            Writable("undef"),
            SubDirectory(&SubDir {
                process: Some(process_jpg_from_raw),
                write: Some(write_jpg_from_raw),
                ..SubDir::of(&jpeg::MAIN)
            }),
            DataTag("JpgFromRaw"),
            NestedHtmlDump(1),
            BlockExtract,
            WriteCheck(|v, cx| if v == "none" { Undef } else { cx.check_image(v) }),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
        tag(0x002f, "CropTop", &[Writable("int16u")]),
        tag(0x0030, "CropLeft", &[Writable("int16u")]),
        tag(0x0031, "CropBottom", &[Writable("int16u")]),
        tag(0x0032, "CropRight", &[Writable("int16u")]),
        tag(0x0037, "ISO", &[Writable("int32u")]),
        tag(0x010f, "Make", &[
            Group2("Camera"),
            Writable("string"),
            DataMember("Make"),
            RawConv(|v, cx| cx.keep("Make", v)),
        ]),
        tag(0x0110, "Model", &[
            Description("Camera Model Name"),
            Group2("Camera"),
            Writable("string"),
            DataMember("Model"),
            RawConv(|v, cx| cx.keep("Model", v)),
        ]),
        tag(0x0111, "StripOffsets", &[
            OffsetPair(279),
            IsOffset,
            PanasonicHack,
            ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
        ]),
        tag(0x0112, "Orientation", &[Priority(0), Writable("int16u"), PrintMap(exif::ORIENTATION)]),
        tag(0x0116, "RowsPerStrip", &[Priority(0)]),
        tag(0x0117, "StripByteCounts", &[
            OffsetPair(273),
            ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
        ]),
        tag(0x0118, "RawDataOffset", &[
            IsImageData,
            IsOffsetIf(|_, cx| Value::bool(re!("^(RW2|RWL)$").is_match(cx.get("TIFF_TYPE")))),
            NotRealPair,
            OffsetPair(279),
            PanasonicHack,
        ]),
        tag(0x0119, "DistortionInfo", &[SubTable(&DISTORTION_INFO)]),
        tag(0x011c, "Gamma", &[
            Writable("int16u"),
            ValueConv(|v, _| {
                v / (if v >= 1024 {
                    1024.into()
                } else {
                    Value::from(if v >= 256 { 256 } else { 100 })
                })
            }),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x0120, "CameraIFD", &[SubDirectory(&SubDir {
            base: Some(Base::Start(0)),
            process: Some(process_exif),
            ..SubDir::of(&CAMERA_IFD)
        })]),
        tag(0x0121, "Multishot", &[Writable("int32u"), PrintMap(&[(0, "Off"), (65536, "Pixel Shift")])]),
        tag(0x0127, "JpgFromRaw2", &[Group2("Preview"), DataTag("JpgFromRaw2"), RawConv(|v, cx| cx.valid_image(v))]),
        tag(0x013b, "Artist", &[
            Group2("Author"),
            Permanent,
            Writable("string"),
            WriteGroup("IFD0"),
            RawConv(|v, _| re!(r"\s+$").replace(v, "")),
        ]),
        tag(0x02bc, "ApplicationNotes", &[
            Binary,
            Protected(1),
            Format("undef"),
            Writable("int8u"),
            SubDirectory(&SubDir { dir_name: "XMP", ..SubDir::of(&xmp::MAIN) }),
        ]),
        tag(0x8298, "Copyright", &[
            Group2("Author"),
            Permanent,
            Format("undef"),
            Writable("string"),
            WriteGroup("IFD0"),
            RawConv(exif::copyright),
            RawConvInv(|v, _| cat![v, "\0"]),
            PrintConvInv(exif::copyright_inv),
        ]),
        tag(0x83bb, "IPTC-NAA", &[
            Binary,
            Protected(1),
            Format("undef"),
            Writable("int32u"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "IPTC", ..SubDir::of(&iptc::MAIN) }),
        ]),
        tag(0x8769, "ExifOffset", &[
            Group1("ExifIFD"),
            SubDirectory(&SubDir { dir_name: "ExifIFD", start: Some(Start::Offset(0)), ..SubDir::of(&exif::MAIN) }),
            SubIfd(1),
        ]),
        tag(0x8825, "GPSInfo", &[
            Group1("GPS"),
            SubDirectory(&SubDir { dir_name: "GPS", start: Some(Start::Offset(0)), ..SubDir::of(&gps::MAIN) }),
            SubIfd(1),
        ]),
    ],
    ..TableDef::new("PanasonicRaw::Main")
};

/// White balance information (PanasonicRawVersion<200: Digilux 2)
pub static WB_INFO: TableDef = TableDef {
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "NumWBEntries", &[]),
        tag(1, "WBType1", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(2, "WB_RBLevels1", &[Format("int16u[2]")]),
        tag(4, "WBType2", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(5, "WB_RBLevels2", &[Format("int16u[2]")]),
        tag(7, "WBType3", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(8, "WB_RBLevels3", &[Format("int16u[2]")]),
        tag(10, "WBType4", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(11, "WB_RBLevels4", &[Format("int16u[2]")]),
        tag(13, "WBType5", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(14, "WB_RBLevels5", &[Format("int16u[2]")]),
        tag(16, "WBType6", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(17, "WB_RBLevels6", &[Format("int16u[2]")]),
        tag(19, "WBType7", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(20, "WB_RBLevels7", &[Format("int16u[2]")]),
    ],
    ..TableDef::binary_rw("PanasonicRaw::WBInfo")
};

/// White balance information (PanasonicRawVersion>=200: D-Lux2, D-Lux3, DMC-FZ18/FZ30/LX1/L10)
pub static WB_INFO2: TableDef = TableDef {
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "NumWBEntries", &[]),
        tag(1, "WBType1", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(2, "WB_RGBLevels1", &[Format("int16u[3]")]),
        tag(5, "WBType2", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(6, "WB_RGBLevels2", &[Format("int16u[3]")]),
        tag(9, "WBType3", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(10, "WB_RGBLevels3", &[Format("int16u[3]")]),
        tag(13, "WBType4", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(14, "WB_RGBLevels4", &[Format("int16u[3]")]),
        tag(17, "WBType5", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(18, "WB_RGBLevels5", &[Format("int16u[3]")]),
        tag(21, "WBType6", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(22, "WB_RGBLevels6", &[Format("int16u[3]")]),
        tag(25, "WBType7", &[PrintMap(exif::LIGHT_SOURCE)]),
        tag(26, "WB_RGBLevels7", &[Format("int16u[3]")]),
    ],
    ..TableDef::binary_rw("PanasonicRaw::WBInfo2")
};
