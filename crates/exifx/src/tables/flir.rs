// SPDX-License-Identifier: GPL-3.0-or-later
//! Read FLIR meta information.

use super::{print_date, Cx};
use super::def::{choice, id, info, key, tag, text_id, Data, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::flir::{get_image_type, process_flir_dir, process_flir_text, process_meas_info};
use crate::formats::gps::{to_dms, DmsFormat};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// FLIR AFF tag table.
pub static AFF: TableDef = TableDef {
    groups: ["FLIR", "FLIR", "Image"],
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        tag(0x0001, "AFF1", &[SubTable(&AFF1)]),
        tag(0x0005, "AFF5", &[SubTable(&AFF5)]),
        key("_header", "AFFHeader", &[SubTable(&HEADER)]),
    ],
    ..TableDef::new("FLIR::AFF")
};

/// AFF record type 1.
pub static AFF1: TableDef = TableDef {
    groups: ["FLIR", "FLIR", "Camera"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(0, "RawDataByteOrder", &[Hidden, RawConv(raw_data_byte_order_raw)]),
        tag(1, "SensorWidth", &[Format("int16u")]),
        tag(2, "SensorHeight", &[Format("int16u")]),
    ],
    ..TableDef::binary("FLIR::AFF1")
};

/// AFF record type 5.
pub static AFF5: TableDef = TableDef {
    groups: ["FLIR", "FLIR", "Camera"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(18, "RawDataByteOrder", &[Hidden, RawConv(raw_data_byte_order_raw)]),
        tag(19, "SensorWidth", &[Format("int16u")]),
        tag(20, "SensorHeight", &[Format("int16u")]),
    ],
    ..TableDef::binary("FLIR::AFF5")
};

/// FLIR camera record.
pub static CAMERA_INFO: TableDef = TableDef {
    groups: ["APP1", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "CameraInfoByteOrder", &[Hidden, Format("int16u"), RawConv(raw_data_byte_order_raw)]),
        tag(32, "Emissivity", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(36, "ObjectDistance", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f m", v))]),
        tag(40, "ReflectedApparentTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(44, "AtmosphericTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(48, "IRWindowTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(52, "IRWindowTransmission", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(60, "RelativeHumidity", &[
            Format("float"),
            ValueConv(|v, _| if v > 2 { v / 100 } else { v.clone() }),
            PrintConv(|v, _| sprintf!("%.1f %%", v * 100)),
        ]),
        tag(88, "PlanckR1", &[Format("float"), PrintConv(|v, _| sprintf!("%.8g", v))]),
        tag(92, "PlanckB", &[Format("float"), PrintConv(|v, _| sprintf!("%.8g", v))]),
        tag(96, "PlanckF", &[Format("float"), PrintConv(|v, _| sprintf!("%.8g", v))]),
        tag(112, "AtmosphericTransAlpha1", &[Format("float"), PrintConv(|v, _| sprintf!("%.6f", v))]),
        tag(116, "AtmosphericTransAlpha2", &[Format("float"), PrintConv(|v, _| sprintf!("%.6f", v))]),
        tag(120, "AtmosphericTransBeta1", &[Format("float"), PrintConv(|v, _| sprintf!("%.6f", v))]),
        tag(124, "AtmosphericTransBeta2", &[Format("float"), PrintConv(|v, _| sprintf!("%.6f", v))]),
        tag(128, "AtmosphericTransX", &[Format("float"), PrintConv(|v, _| sprintf!("%.6f", v))]),
        tag(144, "CameraTemperatureRangeMax", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(148, "CameraTemperatureRangeMin", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(152, "CameraTemperatureMaxClip", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(156, "CameraTemperatureMinClip", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(160, "CameraTemperatureMaxWarn", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(164, "CameraTemperatureMinWarn", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(168, "CameraTemperatureMaxSaturated", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(172, "CameraTemperatureMinSaturated", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(212, "CameraModel", &[Format("string[32]")]),
        tag(244, "CameraPartNumber", &[Format("string[16]")]),
        tag(260, "CameraSerialNumber", &[Format("string[16]")]),
        tag(276, "CameraSoftware", &[Format("string[16]")]),
        tag(368, "LensModel", &[Format("string[32]")]),
        tag(400, "LensPartNumber", &[Format("string[16]")]),
        tag(416, "LensSerialNumber", &[Format("string[16]")]),
        tag(436, "FieldOfView", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f deg", v))]),
        tag(492, "FilterModel", &[Format("string[16]")]),
        tag(508, "FilterPartNumber", &[Format("string[32]")]),
        tag(540, "FilterSerialNumber", &[Format("string[32]")]),
        tag(776, "PlanckO", &[Format("int32s")]),
        tag(780, "PlanckR2", &[Format("float"), PrintConv(|v, _| sprintf!("%.8g", v))]),
        tag(784, "RawValueRangeMin", &[Group2("Image"), Format("int16u")]),
        tag(786, "RawValueRangeMax", &[Group2("Image"), Format("int16u")]),
        tag(824, "RawValueMedian", &[Group2("Image"), Format("int16u")]),
        tag(828, "RawValueRange", &[Group2("Image"), Format("int16u")]),
        tag(900, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("undef[10]"),
            RawConv(|v, _| {
                let tm = get32u(v, 0);
                let ss = get32u(v, 4) & 0xffff;
                let tz = get16s(v, 8);
                cat![unix_time(tm - &tz * 60, false), sprintf!(".%.3d", ss), time_zone(-&tz)]
            }),
            PrintConv(print_date),
        ]),
        tag(912, "FocusStepCount", &[Format("int16u")]),
        tag(1116, "FocusDistance", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f m", v))]),
        tag(1124, "FrameRate", &[Format("int16u")]),
    ],
    ..TableDef::binary("FLIR::CameraInfo")
};

/// CoarseMap record.
pub static COARSE_DATA: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(0, "CoarseMapByteOrder", &[Hidden, RawConv(raw_data_byte_order_raw)]),
        tag(1, "CoarseMapImageWidth", &[RawConv(|v, cx| cx.keep("CoarseMapImageWidth", v))]),
        tag(2, "CoarseMapImageHeight", &[RawConv(|v, cx| cx.keep("CoarseMapImageHeight", v))]),
        tag(16, "CoarseMapImageType", &[
            FormatOf("undef", |cx| Value::from(cx.size - 0x20)),
            RawConv(|v, cx| get_image_type(cx, v, "CoarseMapImage")),
        ]),
        key("16.1", "CoarseMapImage", &[RawConv(|_, cx| {
            let copy = binary(cx.get("CoarseMapImage"));
            binary(copy)
        })]),
    ],
    ..TableDef::binary("FLIR::CoarseData")
};

/// FLIR composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "FLIR", "Camera"],
    tags: &[key("PeakSpectralSensitivity", "", &[
        Require(&[(0, "FLIR:PlanckB")]),
        ValueConv(|v, _| 14387.6515 / v),
        PrintConv(|v, _| sprintf!("%.1f um", v)),
    ])],
    ..TableDef::new("FLIR::Composite")
};

/// FLIR embedded image.
pub static EMBEDDED_IMAGE: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(0, "EmbeddedImageByteOrder", &[Hidden, Format("int16u"), RawConv(raw_data_byte_order_raw)]),
        tag(1, "EmbeddedImageWidth", &[]),
        tag(2, "EmbeddedImageHeight", &[]),
        tag(16, "EmbeddedImageType", &[
            Format("undef[4]"),
            RawConv(|v, _| Value::from(if v.starts_with(b"\x89PNG") {
                "PNG"
            } else if v.starts_with(b"\xff\xd8\xff") {
                "JPG"
            } else {
                "DAT"
            })),
        ]),
        key("16.1", "EmbeddedImage", &[
            Group2("Preview"),
            Binary,
            FormatOf("undef", |cx| Value::from(cx.size - 0x20)),
        ]),
    ],
    ..TableDef::binary("FLIR::EmbeddedImage")
};

/// FLIR FFF tag table.
pub static FFF: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    process: Some(process_flir_dir),
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        tag(0x0001, "RawData", &[SubTable(&RAW_DATA)]),
        tag(0x0005, "GainDeadData", &[SubTable(&GAIN_DEAD_DATA)]),
        tag(0x0006, "CoarseData", &[SubTable(&COARSE_DATA)]),
        tag(0x000e, "EmbeddedImage", &[SubTable(&EMBEDDED_IMAGE)]),
        tag(0x0020, "CameraInfo", &[SubTable(&CAMERA_INFO)]),
        tag(0x0021, "MeasurementInfo", &[SubTable(&MEAS_INFO)]),
        tag(0x0022, "PaletteInfo", &[SubTable(&PALETTE_INFO)]),
        tag(0x0023, "TextInfo", &[SubTable(&TEXT_INFO)]),
        tag(0x0024, "EmbeddedAudioFile", &[RawConv(|v, cx| {
            if let Some(v) = re!("(?s)^.{0,16}?RIFF").changed(v, "RIFF") {
                return binary(v);
            }
            cx.warn("Unknown EmbeddedAudioFile format");
            Undef
        })]),
        tag(0x0028, "PaintData", &[SubTable(&PAINT_DATA)]),
        tag(0x002a, "PiP", &[SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&PI_P) })]),
        tag(0x002b, "GPSInfo", &[SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&GPS_INFO) })]),
        tag(0x002c, "MeterLink", &[SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&METER_LINK) })]),
        tag(0x002e, "ParameterInfo", &[SubTable(&PARAM_INFO)]),
        key("_header", "FFFHeader", &[SubTable(&HEADER)]),
    ],
    ..TableDef::new("FLIR::FFF")
};

/// FLIR public image format.
pub static FPF: TableDef = TableDef {
    groups: ["FLIR", "", "Image"],
    tags: &[
        tag(32, "FPFVersion", &[Format("int32u")]),
        tag(36, "ImageDataOffset", &[Format("int32u")]),
        tag(40, "ImageType", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Temperature"),
                (1, "Temperature Difference"),
                (2, "Object Signal"),
                (3, "Object Signal Difference"),
            ]),
        ]),
        tag(42, "ImagePixelFormat", &[
            Format("int16u"),
            PrintMap(&[
                (0, "2-byte short integer"),
                (1, "4-byte long integer"),
                (2, "4-byte float"),
                (3, "8-byte double"),
            ]),
        ]),
        tag(44, "ImageWidth", &[Format("int16u")]),
        tag(46, "ImageHeight", &[Format("int16u")]),
        tag(48, "ExternalTriggerCount", &[Format("int32u")]),
        tag(52, "SequenceFrameNumber", &[Format("int32u")]),
        tag(120, "CameraModel", &[Group2("Camera"), Format("string[32]")]),
        tag(152, "CameraPartNumber", &[Group2("Camera"), Format("string[32]")]),
        tag(184, "CameraSerialNumber", &[Group2("Camera"), Format("string[32]")]),
        tag(216, "CameraTemperatureRangeMin", &[
            Group2("Camera"),
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(220, "CameraTemperatureRangeMax", &[
            Group2("Camera"),
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(224, "LensModel", &[Group2("Camera"), Format("string[32]")]),
        tag(256, "LensPartNumber", &[Group2("Camera"), Format("string[32]")]),
        tag(288, "LensSerialNumber", &[Group2("Camera"), Format("string[32]")]),
        tag(320, "FilterModel", &[Group2("Camera"), Format("string[32]")]),
        tag(336, "FilterPartNumber", &[Group2("Camera"), Format("string[32]")]),
        tag(384, "FilterSerialNumber", &[Group2("Camera"), Format("string[32]")]),
        tag(480, "Emissivity", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(484, "ObjectDistance", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f m", v))]),
        tag(488, "ReflectedApparentTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(492, "AtmosphericTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(496, "RelativeHumidity", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f %%", v * 100))]),
        tag(500, "ComputedAtmosphericTrans", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(504, "EstimatedAtmosphericTrans", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(508, "ReferenceTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(512, "IRWindowTemperature", &[
            Group2("Camera"),
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(516, "IRWindowTransmission", &[Group2("Camera"), Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(584, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Format("int32u[7]"),
            ValueConv(|v, _| sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d.%.3d", v.words())),
            PrintConv(print_date),
        ]),
        tag(676, "CameraScaleMin", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(680, "CameraScaleMax", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(684, "CalculatedScaleMin", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(688, "CalculatedScaleMax", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(692, "ActualScaleMin", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(696, "ActualScaleMax", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f", v))]),
    ],
    ..TableDef::binary("FLIR::FPF")
};

/// FLIR GPS record.
pub static GPS_INFO: TableDef = TableDef {
    groups: ["APP1", "", "Location"],
    first_entry: Some(0),
    tags: &[
        tag(0, "GPSValid", &[
            Format("int32u"),
            RawConv(|v, cx| cx.keep("GPSValid", v)),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        tag(4, "GPSVersionID", &[
            Format("undef[4]"),
            RawConv(|v, _| unless(v == "\0\0\0\0", v)),
            PrintConv(|v, _| v.chars().join(".")),
        ]),
        tag(8, "GPSLatitudeRef", &[
            Format("string[2]"),
            RawConv(|v, _| when(v.len() != 0, v)),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        tag(10, "GPSLongitudeRef", &[
            Format("string[2]"),
            RawConv(|v, _| when(v.len() != 0, v)),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        tag(16, "GPSLatitude", &[
            Condition(|cx| cx.get("GPSValid").truthy()),
            Format("double"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        tag(24, "GPSLongitude", &[
            Condition(|cx| cx.get("GPSValid").truthy()),
            Format("double"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        tag(32, "GPSAltitude", &[
            Condition(|cx| cx.get("GPSValid").truthy()),
            Format("float"),
            PrintConv(|v, _| sprintf!("%.2f m", v)),
        ]),
        tag(64, "GPSDOP", &[
            Description("GPS Dilution Of Precision"),
            Format("float"),
            RawConv(|v, _| when(v > 0, v)),
            PrintConv(|v, _| sprintf!("%.2f", v)),
        ]),
        tag(68, "GPSSpeedRef", &[
            Format("string[2]"),
            RawConv(|v, _| when(v.len() != 0, v)),
            PrintText(&[("K", "km/h"), ("M", "mph"), ("N", "knots")]),
        ]),
        tag(70, "GPSTrackRef", &[
            Format("string[2]"),
            RawConv(|v, _| when(v.len() != 0, v)),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(72, "GPSImgDirectionRef", &[
            Format("string[2]"),
            RawConv(|v, _| when(v.len() != 0, v)),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(76, "GPSSpeed", &[
            Format("float"),
            RawConv(|v, _| unless(v < 0, v)),
            PrintConv(|v, _| sprintf!("%.2f", v)),
        ]),
        tag(80, "GPSTrack", &[
            Format("float"),
            RawConv(|v, _| unless(v < 0, v)),
            PrintConv(|v, _| sprintf!("%.2f", v)),
        ]),
        tag(84, "GPSImgDirection", &[
            Format("float"),
            RawConv(|v, _| unless(v < 0, v)),
            PrintConv(|v, _| sprintf!("%.2f", v)),
        ]),
        tag(88, "GPSMapDatum", &[Format("string[16]"), RawConv(|v, _| when(v.len() != 0, v))]),
    ],
    ..TableDef::binary("FLIR::GPSInfo")
};

/// Uuid 7f2e21008b464918afb1de709a74f6f5 box of MP4 videos.
pub static GPS_UUID: TableDef = TableDef {
    groups: ["MakerNotes", "FLIR", "Location"],
    format: "float",
    first_entry: Some(0),
    tags: &[
        tag(1, "GPSLatitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N")))]),
        tag(2, "GPSLongitude", &[PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E")))]),
        tag(3, "GPSAltitude", &[PrintConv(|v, _| {
            let v = int(v * 100 + 0.5) / 100;
            cat![v, " m"]
        })]),
    ],
    ..TableDef::binary("FLIR::GPS_UUID")
};

/// GainDeadMap record.
pub static GAIN_DEAD_DATA: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(0, "GainDeadMapByteOrder", &[Hidden, RawConv(raw_data_byte_order_raw)]),
        tag(1, "GainDeadMapImageWidth", &[RawConv(|v, cx| cx.keep("GainDeadMapImageWidth", v))]),
        tag(2, "GainDeadMapImageHeight", &[RawConv(|v, cx| cx.keep("GainDeadMapImageHeight", v))]),
        tag(16, "GainDeadMapImageType", &[
            FormatOf("undef", |cx| Value::from(cx.size - 0x20)),
            RawConv(|v, cx| get_image_type(cx, v, "GainDeadMapImage")),
        ]),
        key("16.1", "GainDeadMapImage", &[RawConv(|_, cx| {
            let copy = binary(cx.get("GainDeadMapImage"));
            binary(copy)
        })]),
    ],
    ..TableDef::binary("FLIR::GainDeadData")
};

/// FFF file header.
pub static HEADER: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    first_entry: Some(0),
    tags: &[tag(4, "CreatorSoftware", &[Format("string[16]")])],
    ..TableDef::binary("FLIR::Header")
};

/// FLIR makernotes tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    priority: Some(0),
    tags: &[
        tag(0x0001, "ImageTemperatureMax", &[Format("rational64s"), Writable("rational64u")]),
        tag(0x0002, "ImageTemperatureMin", &[Format("rational64s"), Writable("rational64u")]),
        tag(0x0003, "Emissivity", &[
            Writable("rational64u"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0004, "UnknownTemperature", &[Unknown, Format("rational64s"), Writable("rational64u")]),
        tag(0x0005, "CameraTemperatureRangeMax", &[Unknown, Format("rational64s"), Writable("rational64u")]),
        tag(0x0006, "CameraTemperatureRangeMin", &[Unknown, Format("rational64s"), Writable("rational64u")]),
    ],
    ..TableDef::new("FLIR::Main")
};

/// FLIR measurement tools record.
pub static MEAS_INFO: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    process: Some(process_meas_info),
    format: "int16u",
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Meas1Label", "", &[]),
        key("Meas1Params", "", &[]),
        key("Meas1Type", "", &[PrintMap(&[
            (1, "Spot"),
            (2, "Area"),
            (3, "Ellipse"),
            (4, "Line"),
            (5, "Endpoint"),
            (6, "Alarm"),
            (7, "Unused"),
            (8, "Difference"),
        ])]),
    ],
    ..TableDef::new("FLIR::MeasInfo")
};

pub static METER_LINK: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    first_entry: Some(0),
    tags: &[
        tag(26, "Reading1Units", &[
            DataMember("Reading1Units"),
            RawConv(|v, cx| cx.keep("Reading1Units", v)),
            PrintHex,
            PrintMap(&[(0xd, "C"), (0x1b, "%"), (0x1d, "Relative"), (0x24, "g/kg")]),
        ]),
        tag(28, "Reading1Description", &[
            DataMember("Reading1Description"),
            RawConv(|v, cx| cx.keep("Reading1Description", v)),
            PrintMap(&[
                (0, "Humidity"),
                (3, "Moisture"),
                (7, "Dew Point"),
                (8, "Air Temperature"),
                (9, "IR Temperature"),
                (11, "Difference Temperature"),
            ]),
        ]),
        tag(32, "Reading1Device", &[Format("string[16]")]),
        tag(96, "Reading1Value", &[
            Format("double"),
            ValueConv(|v, cx| reading(v, &cx.get("Reading1Units"), &cx.get("Reading1Description"))),
        ]),
        tag(126, "Reading2Units", &[
            DataMember("Reading2Units"),
            RawConv(|v, cx| cx.keep("Reading2Units", v)),
            PrintHex,
            PrintMap(&[(0xd, "C"), (0x1b, "%"), (0x1d, "rel"), (0x24, "g/kg")]),
        ]),
        tag(128, "Reading2Description", &[
            DataMember("Reading2Description"),
            RawConv(|v, cx| cx.keep("Reading2Description", v)),
            PrintMap(&[
                (0, "Humidity"),
                (3, "Moisture"),
                (7, "Dew Point"),
                (8, "Air Temperature"),
                (9, "IR Temperature"),
                (11, "Difference Temperature"),
            ]),
        ]),
        tag(132, "Reading2Device", &[Format("string[16]")]),
        tag(196, "Reading2Value", &[
            Format("double"),
            ValueConv(|v, cx| reading(v, &cx.get("Reading2Units"), &cx.get("Reading2Description"))),
        ]),
        tag(226, "Reading3Units", &[
            DataMember("Reading3Units"),
            RawConv(|v, cx| cx.keep("Reading3Units", v)),
            PrintHex,
            PrintMap(&[(0xd, "C"), (0x1b, "%"), (0x1d, "rel"), (0x24, "g/kg")]),
        ]),
        tag(228, "Reading3Description", &[
            DataMember("Reading3Description"),
            RawConv(|v, cx| cx.keep("Reading3Description", v)),
            PrintMap(&[
                (0, "Humidity"),
                (3, "Moisture"),
                (7, "Dew Point"),
                (8, "Air Temperature"),
                (9, "IR Temperature"),
                (11, "Difference Temperature"),
            ]),
        ]),
        tag(232, "Reading3Device", &[Format("string[16]")]),
        tag(296, "Reading3Value", &[
            Format("double"),
            ValueConv(|v, cx| reading(v, &cx.get("Reading3Units"), &cx.get("Reading3Description"))),
        ]),
        tag(326, "Reading4Units", &[
            DataMember("Reading4Units"),
            RawConv(|v, cx| cx.keep("Reading4Units", v)),
            PrintHex,
            PrintMap(&[(0xd, "C"), (0x1b, "%"), (0x1d, "rel"), (0x24, "g/kg")]),
        ]),
        tag(328, "Reading4Description", &[
            DataMember("Reading4Description"),
            RawConv(|v, cx| cx.keep("Reading4Description", v)),
            PrintMap(&[
                (0, "Humidity"),
                (3, "Moisture"),
                (7, "Dew Point"),
                (8, "Air Temperature"),
                (9, "IR Temperature"),
                (11, "Difference Temperature"),
            ]),
        ]),
        tag(332, "Reading4Device", &[Format("string[16]")]),
        tag(396, "Reading4Value", &[
            Format("double"),
            ValueConv(|v, cx| reading(v, &cx.get("Reading4Units"), &cx.get("Reading4Description"))),
        ]),
    ],
    ..TableDef::binary("FLIR::MeterLink")
};

/// Uuid 2b452fdc74354094baee22a6b23a7cf8 box of MP4 videos.
pub static MORE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "FLIR", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(5, "LensModel", &[Format("string[6]")]),
        tag(11, "UnknownTemperature1", &[
            Unknown,
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(15, "UnknownTemperature2", &[
            Unknown,
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
    ],
    ..TableDef::binary("FLIR::MoreInfo")
};

/// "Paint colors" record.
pub static PAINT_DATA: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(1, "PaintByteOrder", &[Hidden, RawConv(raw_data_byte_order_raw)]),
        tag(5, "PaintImageWidth", &[RawConv(|v, cx| cx.keep("PaintImageWidth", v))]),
        tag(6, "PaintImageHeight", &[RawConv(|v, cx| cx.keep("PaintImageHeight", v))]),
        tag(20, "PaintImageType", &[
            FormatOf("undef", |cx| Value::from(cx.size - 0x28)),
            RawConv(|v, cx| get_image_type(cx, v, "PaintImage")),
        ]),
        key("20.1", "PaintImage", &[RawConv(|_, cx| {
            let copy = binary(cx.get("PaintImage"));
            binary(copy)
        })]),
    ],
    ..TableDef::binary("FLIR::PaintData")
};

/// FLIR palette record.
pub static PALETTE_INFO: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    first_entry: Some(0),
    tags: &[
        tag(0, "PaletteColors", &[RawConv(|v, cx| cx.keep("PaletteColors", v))]),
        tag(6, "AboveColor", &[Format("int8u[3]")]),
        tag(9, "BelowColor", &[Format("int8u[3]")]),
        tag(12, "OverflowColor", &[Format("int8u[3]")]),
        tag(15, "UnderflowColor", &[Format("int8u[3]")]),
        tag(18, "Isotherm1Color", &[Format("int8u[3]")]),
        tag(21, "Isotherm2Color", &[Format("int8u[3]")]),
        tag(26, "PaletteMethod", &[]),
        tag(27, "PaletteStretch", &[]),
        tag(48, "PaletteFileName", &[
            Format("string[32]"),
            RawConv(|v, _| {
                let v = re!(r"\x00.*").replace(v, "");
                when(re!(r"^[\x20-\x7e]{3,31}$").is_match(&v), v)
            }),
        ]),
        tag(80, "PaletteName", &[
            Format("string[32]"),
            RawConv(|v, _| {
                let v = re!(r"\x00.*").replace(v, "");
                when(re!(r"^[\x20-\x7e]{3,31}$").is_match(&v), v)
            }),
        ]),
        tag(112, "Palette", &[Binary, FormatOf("undef", |cx| 3 * cx.get("PaletteColors"))]),
    ],
    ..TableDef::binary("FLIR::PaletteInfo")
};

/// FLIR parameter information record.
pub static PARAM_INFO: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    process: Some(process_flir_text),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Generated", "DateTimeGenerated", &[
            Description("Date/Time Generated"),
            Group2("Time"),
            ValueConv(|v, _| v.tr("-", ":", "")),
            PrintConv(print_date),
        ]),
        key("Param0", "", &[]),
        key("Param1", "", &[]),
        key("Param2", "", &[]),
        key("Param3", "", &[]),
    ],
    ..TableDef::new("FLIR::ParamInfo")
};

/// Uuid 41e5dcf9e80a41ceadfe7f0c58082c19 box of MP4 videos.
pub static PARAMS: TableDef = TableDef {
    groups: ["MakerNotes", "FLIR", "Camera"],
    format: "float",
    first_entry: Some(0),
    tags: &[
        tag(1, "ReflectedApparentTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(2, "AtmosphericTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(3, "Emissivity", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(4, "ObjectDistance", &[PrintConv(|v, _| sprintf!("%.2f m", v))]),
        tag(5, "RelativeHumidity", &[PrintConv(|v, _| sprintf!("%.1f %%", v * 100))]),
        tag(6, "EstimatedAtmosphericTrans", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(7, "IRWindowTemperature", &[
            Format("float"),
            ValueConv(|v, _| v - 273.15),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
        ]),
        tag(8, "IRWindowTransmission", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
    ],
    ..TableDef::binary("FLIR::Params")
};

/// Uuid 43c3993b0f94424b82056b66513f485d box of MP4 videos.
pub static PARTS: TableDef = TableDef {
    groups: ["MakerNotes", "FLIR", "Camera"],
    format: "undef",
    tags: &[choice(id(4), &[
        info("BAHPVer", &[
            StartsWith(b"bahpver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            RawConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("BALPVer", &[
            StartsWith(b"balpver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("Battery", &[
            StartsWith(b"battery\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("BAVPVer", &[
            StartsWith(b"bavpver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("CamCore", &[
            StartsWith(b"camcore\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("DetectorBoard", &[
            StartsWith(b"det_board\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(10).split("\0").join(" ")),
        ]),
        info("Detector", &[
            StartsWith(b"detector\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(9).split("\0").join(" ")),
        ]),
        info("GIDCVer", &[
            StartsWith(b"gidcver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("GIDPVer", &[
            StartsWith(b"gidpver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("GIPC_CPLD", &[
            StartsWith(b"gipccpld\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(9).split("\0").join(" ")),
        ]),
        info("GIPCVer", &[
            StartsWith(b"gipcver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("GIXIVer", &[
            StartsWith(b"gixiver\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(8).split("\0").join(" ")),
        ]),
        info("MainBoard", &[
            StartsWith(b"mainboard\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(10).split("\0").join(" ")),
        ]),
        info("Optics", &[
            StartsWith(b"optics\0"),
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.substr_from(7).split("\0").join(" ")),
        ]),
        info("PartNumber", &[
            FormatOf("undef", |cx| Value::from(cx.size)),
            ValueConv(|v, _| v.split("\0").join(" ")),
        ]),
    ])],
    ..TableDef::binary("FLIR::Parts")
};

/// FLIR Picture in Picture record.
pub static PI_P: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    format: "int16s",
    first_entry: Some(0),
    tags: &[
        tag(0, "Real2IR", &[Format("float")]),
        tag(2, "OffsetX", &[PrintConv(|v, _| sprintf!("%+d", v))]),
        tag(3, "OffsetY", &[PrintConv(|v, _| sprintf!("%+d", v))]),
        tag(4, "PiPX1", &[Description("PiP X1")]),
        tag(5, "PiPX2", &[Description("PiP X2")]),
        tag(6, "PiPY1", &[Description("PiP Y1")]),
        tag(7, "PiPY2", &[Description("PiP Y2")]),
    ],
    ..TableDef::binary("FLIR::PiP")
};

/// FLIR raw data record.
pub static RAW_DATA: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[
        tag(0, "RawDataByteOrder", &[Hidden, RawConv(raw_data_byte_order_raw)]),
        tag(1, "RawThermalImageWidth", &[RawConv(|v, cx| cx.keep("RawThermalImageWidth", v))]),
        tag(2, "RawThermalImageHeight", &[RawConv(|v, cx| cx.keep("RawThermalImageHeight", v))]),
        tag(16, "RawThermalImageType", &[
            FormatOf("undef", |cx| Value::from(cx.size - 0x20)),
            RawConv(|v, cx| get_image_type(cx, v, "RawThermalImage")),
        ]),
        key("16.1", "RawThermalImage", &[
            Group2("Preview"),
            RawConv(|_, cx| {
                let copy = cx.get("RawThermalImage");
                binary(copy)
            }),
        ]),
    ],
    ..TableDef::binary("FLIR::RawData")
};

/// Uuid 57f5b93e51e448afa0d9c3ef1b37f712 box of MP4 videos.
pub static SERIAL_NUMS: TableDef = TableDef {
    groups: ["MakerNotes", "FLIR", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(12, "UnknownSerial1", &[Unknown, Format("string[33]")]),
        tag(45, "UnknownSerial2", &[Unknown, Format("string[33]")]),
        tag(78, "UnknownSerial3", &[Unknown, Format("string[33]")]),
        tag(111, "UnknownSerial4", &[Unknown, Format("string[11]")]),
        tag(123, "UnknownNumber", &[Unknown, Format("string[3]")]),
        tag(126, "CameraSerialNumber", &[Format("string[9]")]),
    ],
    ..TableDef::binary("FLIR::SerialNums")
};

/// FLIR text information record.
pub static TEXT_INFO: TableDef = TableDef {
    groups: ["APP1", "", "Image"],
    process: Some(process_flir_text),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Label0", "", &[]),
        key("Label1", "", &[]),
        key("Label2", "", &[]),
        key("Label3", "", &[]),
        key("Value0", "", &[]),
        key("Value1", "", &[]),
        key("Value2", "", &[]),
        key("Value3", "", &[]),
    ],
    ..TableDef::new("FLIR::TextInfo")
};

/// Uuid 574520502cbb44adae5415e9b839d903 box of MP4 videos.
pub static UNKNOWN_UUID: TableDef = TableDef {
    groups: ["MakerNotes", "FLIR", "Camera"],
    format: "float",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary("FLIR::UnknownUUID")
};

/// Top-level user data written by FLIR cameras in MP4 videos.
pub static USER_DATA: TableDef = TableDef {
    groups: ["", "FLIR", "Camera"],
    tags: &[choice(text_id("uuid"), &[
        info("FLIR_Parts", &[
            StartsWith(b"\x43\xc3\x99\x3b\x0f\x94\x42\x4b\x82\x05\x6b\x66\x51\x3f\x48\x5d"),
            SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&PARTS) }),
        ]),
        info("FLIR_Serial", &[
            StartsWith(b"\x57\xf5\xb9\x3e\x51\xe4\x48\xaf\xa0\xd9\xc3\xef\x1b\x37\xf7\x12"),
            SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&SERIAL_NUMS) }),
        ]),
        info("FLIR_Params", &[
            StartsWith(b"\x41\xe5\xdc\xf9\xe8\x0a\x41\xce\xad\xfe\x7f\x0c\x58\x08\x2c\x19"),
            SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&PARAMS) }),
        ]),
        info("FLIR_UnknownUUID", &[
            StartsWith(b"\x57\x45\x20\x50\x2c\xbb\x44\xad\xae\x54\x15\xe9\xb8\x39\xd9\x03"),
            SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&UNKNOWN_UUID) }),
        ]),
        info("FLIR_GPS", &[
            StartsWith(b"\x7f\x2e\x21\x00\x8b\x46\x49\x18\xaf\xb1\xde\x70\x9a\x74\xf6\xf5"),
            SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&GPS_UUID) }),
        ]),
        info("FLIR_MoreInfo", &[
            StartsWith(b"\x2b\x45\x2f\xdc\x74\x35\x40\x94\xba\xee\x22\xa6\xb2\x3a\x7c\xf8"),
            SubDirectory(&SubDir { start: Some(Start::At(16)), ..SubDir::of(&MORE_INFO) }),
        ]),
        info("SoftwareComponents", &[
            StartsWith(b"\x78\x3f\xc7\x83\x0c\x95\x4b\x00\x8c\xc7\xac\xf1\xec\xb4\xd3\x9a"),
            Unknown,
            ValueConv(|v, _| unpack("x20N4xZ*", v).join(" ")),
        ]),
        info("FLIR_Unknown", &[
            StartsWith(b"\x52\xae\xda\x45\x17\x1e\x48\xb1\x92\x47\x93\xa4\x21\x4e\x43\xf5"),
            Unknown,
            ValueConv(|v, _| unpack1("x20C*", v)),
        ]),
        info("Units", &[
            StartsWith(b"\xf8\xab\x72\x1e\x84\x73\x44\xa0\xb8\xc8\x1b\x04\x82\x6e\x07\x24"),
            IsList,
            RawConv(|v, _| v.substr_from(20).split("\0").into()),
        ]),
        info("ThumbnailImage", &[
            DataCondition(|cx| {
                re!(r"(?s)^\x91\xaf\x9b\x93\x45\x9b\x44\x56\x98\xd1\x5e\x76\xea\x01\x04\xac....\xff\xd8\xff").is_match(cx.data)
            }),
            Group2("Preview"),
            Binary,
            RawConv(|v, _| v.substr_from(20)),
        ]),
    ])],
    ..TableDef::new("FLIR::UserData")
};

fn raw_data_byte_order_raw(v: &Value, _: &mut Cx<'_>) -> Value {
    if v >= 0x0100 {
        toggle_byte_order();
    }
    Undef
}

/// The value of a measurement: Kelvin is converted to Celsius, unless this is a difference of temperatures, and kg/kg
/// to g/kg.
fn reading(v: &Value, units: &Value, description: &Value) -> Value {
    if num_eq(units, 0x0d) && num_ne(description, 11) {
        return v - 273.15;
    }
    if num_eq(units, 0x24) { v * 1000 } else { v.clone() }
}
