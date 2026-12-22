// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Canon RAW (CRW) meta information.

use super::{canon, canon_custom, print_date};
use super::def::{choice, id, info, tag, Names, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::canon::validate;
use crate::formats::canon_raw::process_canon_raw;
use crate::formats::exif::{convert_fraction, print_exposure_time};
use crate::value::*;
use crate::write::canon_raw::{check_canon_raw, write_canon_raw};

pub static CRW_TAG_FORMAT: Names = &[(0, "int8u"), (8, "string"), (16, "int16u"), (24, "int32u")];

/// Map for adding directories to CRW.
pub static CRW_MAP: TextNames = &[("CanonVRD", "Trailer"), ("XMP", "CanonVRD")];

/// Mappings to from RAW tagID to MakerNotes tagID (Note: upper two bits of RawTagID are zero)
pub static MAP_RAW_TAG: &[(i64, i64)] = &[
    (2059, 7),
    (2064, 9),
    (2069, 6),
    (4136, 3),
    (4137, 2),
    (4138, 4),
    (4141, 1),
    (4147, 15),
    (4152, 18),
    (4153, 19),
    (4243, 147),
    (4264, 168),
    (4265, 169),
    (4266, 170),
    (4270, 174),
    (4276, 180),
    (4277, 181),
    (4288, 192),
    (4289, 193),
    (6155, 12),
    (6167, 8),
    (6196, 16),
    (6203, 21),
];

/// Translation from Rotation to Orientation values.
pub static MAP_ROTATION: &[(i64, i64)] = &[(0, 1), (90, 6), (180, 3), (270, 8)];

pub static DECODER_TABLE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(0, "DecoderTableNumber", &[]),
        tag(2, "CompressedDataOffset", &[]),
        tag(3, "CompressedDataLength", &[]),
    ],
    ..TableDef::binary_rw("CanonRaw::DecoderTable")
};

pub static EXPOSURE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "float",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ExposureCompensation", &[]),
        tag(1, "ShutterSpeedValue", &[
            ValueConv(|v, _| if abs(v) < 100 { 1 / pow(2, v) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { -ln(v) / LN_2 } else { (-100).into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(2, "ApertureValue", &[
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::binary_rw("CanonRaw::ExposureInfo")
};

pub static FLASH_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "float",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "FlashGuideNumber", &[]), tag(1, "FlashThreshold", &[])],
    ..TableDef::binary_rw("CanonRaw::FlashInfo")
};

pub static IMAGE_FORMAT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FileFormat", &[
            PrintHex,
            PrintMap(&[
                (0x10000, "JPEG (lossy)"),
                (0x10002, "JPEG (non-quantization)"),
                (0x10003, "JPEG (lossy/non-quantization toggled)"),
                (0x20001, "CRW"),
            ]),
        ]),
        tag(1, "TargetCompressionRatio", &[Format("float")]),
    ],
    ..TableDef::binary_rw("CanonRaw::ImageFormat")
};

pub static IMAGE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(0, "ImageWidth", &[]),
        tag(1, "ImageHeight", &[]),
        tag(2, "PixelAspectRatio", &[Format("float")]),
        tag(3, "Rotation", &[Format("int32s"), IsWritable]),
        tag(4, "ComponentBitDepth", &[]),
        tag(5, "ColorBitDepth", &[]),
        tag(6, "ColorBW", &[]),
    ],
    ..TableDef::binary_rw("CanonRaw::ImageInfo")
};

/// Canon raw file tag table Note: Tag ID's have upper 2 bits set to zero, since these 2 bits just specify the
/// location of the information.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_canon_raw),
    write: Some(write_canon_raw),
    check: Some(check_canon_raw),
    writable: "1",
    tags: &[
        tag(0x0000, "NullRecord", &[Writable("undef")]),
        tag(0x0001, "FreeBytes", &[Binary, Format("undef")]),
        tag(0x0032, "CanonColorInfo1", &[NotWritable]),
        choice(id(0x0805), &[
            info("CanonFileDescription", &[
                Condition(|cx| cx.get("DIR_NAME") == "ImageDescription"),
                Writable("string[32]"),
            ]),
            info("UserComment", &[Writable("string[256]")]),
        ]),
        tag(0x080a, "CanonRawMakeModel", &[NotWritable, SubTable(&MAKE_MODEL)]),
        tag(0x080b, "CanonFirmwareVersion", &[Writable("string[32]")]),
        tag(0x080c, "ComponentVersion", &[Writable("string")]),
        tag(0x080d, "ROMOperationMode", &[Writable("string[8]")]),
        tag(0x0810, "OwnerName", &[Writable("string[32]")]),
        tag(0x0815, "CanonImageType", &[Writable("string[32]")]),
        tag(0x0816, "OriginalFileName", &[Writable("string[32]")]),
        tag(0x0817, "ThumbnailFileName", &[Writable("string[32]")]),
        tag(0x100a, "TargetImageType", &[
            Writable("int16u"),
            PrintMap(&[(0, "Real-world Subject"), (1, "Written Document")]),
        ]),
        tag(0x1010, "ShutterReleaseMethod", &[
            Writable("int16u"),
            PrintMap(&[(0, "Single Shot"), (2, "Continuous Shooting")]),
        ]),
        tag(0x1011, "ShutterReleaseTiming", &[
            Writable("int16u"),
            PrintMap(&[(0, "Priority on shutter"), (1, "Priority on focus")]),
        ]),
        tag(0x1016, "ReleaseSetting", &[Writable("int16u")]),
        tag(0x101c, "BaseISO", &[Writable("int16u")]),
        tag(0x1028, "CanonFlashInfo", &[Unknown, Count(4), Writable("int16u")]),
        tag(0x1029, "CanonFocalLength", &[NotWritable, SubTable(&canon::FOCAL_LENGTH)]),
        tag(0x102a, "CanonShotInfo", &[NotWritable, SubTable(&canon::SHOT_INFO)]),
        tag(0x102c, "CanonColorInfo2", &[NotWritable]),
        tag(0x102d, "CanonCameraSettings", &[NotWritable, SubTable(&canon::CAMERA_SETTINGS)]),
        tag(0x1030, "WhiteSample", &[
            NotWritable,
            SubDirectory(&SubDir {
                validate: Some(|f| validate(f.data, f.start, &[f.size])),
                ..SubDir::of(&WHITE_SAMPLE)
            }),
        ]),
        tag(0x1031, "SensorInfo", &[NotWritable, SubTable(&canon::SENSOR_INFO)]),
        choice(id(0x1033), &[
            info("CustomFunctions10D", &[
                Condition(|cx| cx.model().contains("EOS 10D")),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_10D)
                }),
            ]),
            info("CustomFunctionsD30", &[
                Condition(|cx| re!(r"EOS D30\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_D30)
                }),
            ]),
            info("CustomFunctionsD60", &[
                Condition(|cx| re!(r"EOS D60\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    validate: Some(|f| validate(f.data, f.start, &[f.size - 2, f.size])),
                    ..SubDir::of(&canon_custom::FUNCTIONS_D30)
                }),
            ]),
            info("CustomFunctionsUnknown", &[SubDirectory(&SubDir {
                validate: Some(|f| validate(f.data, f.start, &[f.size])),
                ..SubDir::of(&canon_custom::FUNCS_UNKNOWN)
            })]),
        ]),
        tag(0x1038, "CanonAFInfo", &[NotWritable, SubTable(&canon::AF_INFO)]),
        tag(0x1093, "CanonFileInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&canon::FILE_INFO)
        })]),
        tag(0x10a9, "ColorBalance", &[NotWritable, SubTable(&canon::COLOR_BALANCE)]),
        tag(0x10ae, "ColorTemperature", &[Writable("int16u")]),
        tag(0x10b4, "ColorSpace", &[
            Writable("int16u"),
            PrintMap(&[(1, "sRGB"), (2, "Adobe RGB"), (65535, "Uncalibrated")]),
        ]),
        tag(0x10b5, "RawJpgInfo", &[SubDirectory(&SubDir {
            validate: Some(|f| validate(f.data, f.start, &[f.size])),
            ..SubDir::of(&RAW_JPG_INFO)
        })]),
        tag(0x1803, "ImageFormat", &[NotWritable, SubTable(&IMAGE_FORMAT)]),
        tag(0x1804, "RecordID", &[Writable("int32u")]),
        tag(0x1806, "SelfTimerTime", &[
            Writable("int32u"),
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| cat![v, " s"]),
            PrintConvInv(|v, _| re!(r"\s*s.*").replace(v, "")),
        ]),
        tag(0x1807, "TargetDistanceSetting", &[
            Format("float"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        choice(id(0x180b), &[
            info("SerialNumber", &[
                Condition(|cx| re!(r"EOS D30\b").is_match(cx.model())),
                Writable("int32u"),
                PrintConv(|v, _| sprintf!("%x-%.5d", v >> 16, v & 0xffff)),
                PrintConvInv(|v, _| {
                    if let Some(c) = re!(r"(.*)-(\d+)").captures(v) { (hex(&c[1]) << 16) + &c[2] } else { Undef }
                }),
            ]),
            info("SerialNumber", &[
                Condition(|cx| cx.model().contains("EOS")),
                Writable("int32u"),
                PrintConv(|v, _| sprintf!("%.10d", v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
            info("UnknownNumber", &[Unknown]),
        ]),
        tag(0x180e, "TimeStamp", &[NotWritable, SubTable(&TIME_STAMP)]),
        tag(0x1810, "ImageInfo", &[NotWritable, SubTable(&IMAGE_INFO)]),
        tag(0x1813, "FlashInfo", &[NotWritable, SubTable(&FLASH_INFO)]),
        tag(0x1814, "MeasuredEV", &[Format("float"), ValueConv(|v, _| v + 5), ValueConvInv(|v, _| v - 5)]),
        tag(0x1817, "FileNumber", &[
            Group2("Image"),
            Writable("int32u"),
            PrintConv(|v, _| re!(r"(\d+)(\d{4})").replace(v, "$1-$2")),
            PrintConvInv(|v, _| re!("-").replace(v, "")),
        ]),
        tag(0x1818, "ExposureInfo", &[Group1("CIFF"), NotWritable, SubTable(&EXPOSURE_INFO)]),
        tag(0x1834, "CanonModelID", &[Writable("int32u"), PrintHex, PrintMap(canon::CANON_MODEL_IDS)]),
        tag(0x1835, "DecoderTable", &[NotWritable, SubTable(&DECODER_TABLE)]),
        tag(0x183b, "SerialNumberFormat", &[
            Writable("int32u"),
            PrintHex,
            PrintMap(&[(0x90000000, "Format 1"), (0xa0000000, "Format 2")]),
        ]),
        tag(0x2005, "RawData", &[Binary, NotWritable]),
        tag(0x2007, "JpgFromRaw", &[
            Group2("Preview"),
            NotPermanent,
            Writable("resize"),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
        tag(0x2008, "ThumbnailImage", &[
            Group2("Preview"),
            NotPermanent,
            Writable("resize"),
            WriteCheck(|v, cx| cx.check_image(v)),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
        tag(0x2804, "ImageDescription", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
        tag(0x2807, "CameraObject", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
        tag(0x3002, "ShootingRecord", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
        tag(0x3003, "MeasuredInfo", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
        tag(0x3004, "CameraSpecification", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
        tag(0x300a, "ImageProps", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
        tag(0x300b, "ExifInformation", &[NotWritable, SubDirectory(&SubDir { ..SubDir::new() })]),
    ],
    ..TableDef::new("CanonRaw::Main")
};

/// Canon binary data blocks.
pub static MAKE_MODEL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "string",
    writable: "1",
    data_members: &[id(0), id(6)],
    tags: &[
        tag(0, "Make", &[Format("string[6]"), DataMember("Make"), RawConv(|v, cx| cx.keep("Make", v))]),
        tag(6, "Model", &[
            Description("Camera Model Name"),
            Format("string"),
            DataMember("Model"),
            RawConv(|v, cx| cx.keep("Model", v)),
        ]),
    ],
    ..TableDef::binary_rw("CanonRaw::MakeModel")
};

pub static RAW_JPG_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(1, "RawJpgQuality", &[PrintMap(&[(1, "Economy"), (2, "Normal"), (3, "Fine"), (5, "Superfine")])]),
        tag(2, "RawJpgSize", &[PrintMap(&[(0, "Large"), (1, "Medium"), (2, "Small")])]),
        tag(3, "RawJpgWidth", &[]),
        tag(4, "RawJpgHeight", &[]),
    ],
    ..TableDef::binary_rw("CanonRaw::RawJpgInfo")
};

pub static TIME_STAMP: TableDef = TableDef {
    groups: ["MakerNotes", "", "Time"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Shift("Time"),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(1, "TimeZoneCode", &[Format("int32s"), ValueConv(|v, _| v / 3600), ValueConvInv(|v, _| v * 3600)]),
        tag(2, "TimeZoneInfo", &[]),
    ],
    ..TableDef::binary_rw("CanonRaw::TimeStamp")
};

pub static WHITE_SAMPLE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    first_entry: Some(1),
    tags: &[
        tag(1, "WhiteSampleWidth", &[]),
        tag(2, "WhiteSampleHeight", &[]),
        tag(3, "WhiteSampleLeftBorder", &[]),
        tag(4, "WhiteSampleTopBorder", &[]),
        tag(5, "WhiteSampleBits", &[]),
        tag(55, "BlackLevels", &[Format("int16u[4]")]),
    ],
    ..TableDef::binary_rw("CanonRaw::WhiteSample")
};
