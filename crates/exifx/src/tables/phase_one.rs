// SPDX-License-Identifier: GPL-3.0-or-later
//! Phase One maker notes tags.

use super::{print_date, Cx};
use super::def::{tag, Data, TableDef};
use super::def::Attr::*;
use crate::engine::binary::read_value;
use crate::formats::exif::{convert_fraction, print_exposure_time};
use crate::formats::phase_one::{process_phase_one, write_phase_one};
use crate::value::*;
use crate::write::exif::check_exif;

/// Default formats based on PhaseOne format size.
pub static FORMAT_NAME: &[Option<&str>] = &[None, Some("string"), Some("int16s"), None, Some("int32s")];

/// Phase One maker notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_phase_one),
    write: Some(write_phase_one),
    check: Some(check_exif),
    format: "int32s",
    writable: "1",
    more: &[("VARS", Data::Map(&[("ENTRY_SIZE", Data::Int(16))]))],
    tags: &[
        tag(0x0100, "CameraOrientation", &[
            ValueConv(|v, _| v & 0x03),
            PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 90 CW"), (2, "Rotate 270 CW"), (3, "Rotate 180")]),
        ]),
        tag(0x0102, "SerialNumber", &[Format("string")]),
        tag(0x0105, "ISO", &[]),
        tag(0x0106, "ColorMatrix1", &[
            Format("float"),
            Count(9),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.3f", t)).join(" ")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0107, "WB_RGBLevels", &[Format("float"), Count(3)]),
        tag(0x0108, "SensorWidth", &[]),
        tag(0x0109, "SensorHeight", &[]),
        tag(0x010a, "SensorLeftMargin", &[]),
        tag(0x010b, "SensorTopMargin", &[]),
        tag(0x010c, "ImageWidth", &[]),
        tag(0x010d, "ImageHeight", &[]),
        tag(0x010e, "RawFormat", &[PrintMap(&[
            (0, "Uncompressed"),
            (1, "RAW 1"),
            (2, "RAW 2"),
            (3, "IIQ L"),
            (5, "IIQ S"),
            (6, "IIQ Sv2"),
            (8, "IIQ L16"),
        ])]),
        tag(0x010f, "RawData", &[Binary, Format("undef"), NotWritable, Drop(1), IsImageData, PutFirst]),
        tag(0x0110, "SensorCalibration", &[SubTable(&SENSOR_CALIBRATION)]),
        tag(0x0112, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Priority(0),
            Format("int32u"),
            NotWritable,
            Shift("Time"),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(0x0113, "ImageNumber", &[]),
        tag(0x0203, "Software", &[Format("string")]),
        tag(0x0204, "System", &[Format("string")]),
        tag(0x0210, "SensorTemperature", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.2f C", v)),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x0211, "SensorTemperature2", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.2f C", v)),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x0212, "UnknownDate", &[
            Group2("Time"),
            Unknown,
            Format("int32u"),
            Shift("Time"),
            ValueConv(|v, _| unix_time(v, false)),
            ValueConvInv(|v, _| get_unix_time(v, false)),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(0x021c, "StripOffsets", &[Binary, NotWritable]),
        tag(0x021d, "BlackLevel", &[]),
        tag(0x0222, "SplitColumn", &[]),
        tag(0x0223, "BlackLevelData", &[Binary, Format("int16u"), Count(-1)]),
        tag(0x0225, "PhaseOne_0x0225", &[
            Unknown,
            Hidden,
            Format("int16s"),
            Count(-1),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x0226, "ColorMatrix2", &[
            Format("float"),
            Count(9),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.3f", t)).join(" ")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x022b, "PhaseOne_0x022b", &[Unknown, Hidden, Format("float")]),
        tag(0x0258, "PhaseOne_0x0258", &[
            Unknown,
            Hidden,
            Format("int16s"),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x025a, "PhaseOne_0x025a", &[
            Unknown,
            Hidden,
            Format("int16s"),
            PrintConv(|v, cx| cx.limit_long_values(v)),
        ]),
        tag(0x0262, "SequenceID", &[Format("string")]),
        tag(0x0263, "SequenceKind", &[
            PrintMap(&[
                (0, "Bracketing: Shutter Speed"),
                (1, "Bracketing: Aperture"),
                (2, "Bracketing: ISO"),
                (3, "Hyperfocal"),
                (4, "Time Lapse"),
                (5, "HDR"),
                (6, "Focus Stacking"),
            ]),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0264, "SequenceFrameNumber", &[]),
        tag(0x0265, "SequenceFrameCount", &[]),
        tag(0x0267, "AFAdjustment", &[Format("float")]),
        tag(0x0301, "FirmwareVersions", &[Format("string")]),
        tag(0x0400, "ShutterSpeedValue", &[
            Format("float"),
            ValueConv(|v, _| if abs(v) < 100 { pow(2, -v) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { -ln(v) / LN_2 } else { (-100).into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x0401, "ApertureValue", &[
            Format("float"),
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0402, "ExposureCompensation", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.3f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0403, "FocalLength", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x0410, "CameraModel", &[Format("string")]),
        tag(0x0412, "LensModel", &[Format("string")]),
        tag(0x0414, "MaxApertureValue", &[
            Format("float"),
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0415, "MinApertureValue", &[
            Format("float"),
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0455, "Viewfinder", &[Format("string")]),
    ],
    ..TableDef::new("PhaseOne::Main")
};

/// Phase One metadata.
pub static SENSOR_CALIBRATION: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_phase_one),
    write: Some(write_phase_one),
    check: Some(check_exif),
    write_group: "PhaseOne",
    tag_prefix: Some("SensorCalibration"),
    more: &[("VARS", Data::Map(&[("ENTRY_SIZE", Data::Int(12))]))],
    tags: &[
        tag(0x0400, "SensorDefects", &[Binary, Format("undef")]),
        tag(0x0401, "AllColorFlatField1", &[Unknown, Binary, Format("undef")]),
        tag(0x0404, "SensorCalibration_0x0404", &[Unknown, Hidden, Format("string")]),
        tag(0x0405, "SensorCalibration_0x0405", &[Unknown, Hidden, Format("string")]),
        tag(0x0406, "SensorCalibration_0x0406", &[Unknown, Hidden, Format("string")]),
        tag(0x0407, "SerialNumber", &[Format("string"), IsWritable]),
        tag(0x0408, "SensorCalibration_0x0408", &[Unknown, Hidden, Format("float")]),
        tag(0x040b, "RedBlueFlatField", &[Unknown, Binary, Format("undef")]),
        tag(0x040f, "SensorCalibration_0x040f", &[Unknown, Hidden, Format("undef")]),
        tag(0x0410, "AllColorFlatField2", &[Unknown, Binary, Format("undef")]),
        tag(0x0413, "SensorCalibration_0x0413", &[Unknown, Hidden, Format("double")]),
        tag(0x0414, "SensorCalibration_0x0414", &[Unknown, Hidden, Format("undef"), ValueConv(calibration)]),
        tag(0x0416, "AllColorFlatField3", &[Unknown, Binary, Format("undef")]),
        tag(0x0418, "SensorCalibration_0x0418", &[Unknown, Hidden, Format("undef")]),
        tag(0x0419, "LinearizationCoefficients1", &[
            Format("float"),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.5g", t)).join(" ")),
        ]),
        tag(0x041a, "LinearizationCoefficients2", &[
            Format("float"),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.5g", t)).join(" ")),
        ]),
        tag(0x041c, "SensorCalibration_0x041c", &[Unknown, Hidden, Format("float")]),
        tag(0x041e, "SensorCalibration_0x041e", &[Unknown, Hidden, Format("undef"), ValueConv(calibration)]),
    ],
    ..TableDef::new("PhaseOne::SensorCalibration")
};

/// A number and several others after the byte order.
fn calibration(v: &Value, _: &mut Cx<'_>) -> Value {
    let order = byte_order();
    if v.len() < 8 || !set_byte_order(v.substr(0, 2)) {
        return v.clone();
    }
    let numbers = cat![get16u(v, 2), " ", read_value(&v.to_str(), 4, "float", None, None)];
    set_byte_order(order);
    numbers
}
