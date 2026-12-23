// SPDX-License-Identifier: GPL-3.0-or-later
//! InfiRay IJPEG thermal image metadata.

use super::def::{tag, Data, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// InfiRay IJPEG factory temperature, found in IJPEG's APP4 section.
pub static FACTORY: TableDef = TableDef {
    groups: ["APP4", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "IJPEGTempVersion", &[Format("int8u[4]")]),
        tag(4, "FactDefEmissivity", &[Format("int8s")]),
        tag(5, "FactDefTau", &[Format("int8s")]),
        tag(6, "FactDefTa", &[Format("int16s")]),
        tag(8, "FactDefTu", &[Format("int16s")]),
        tag(10, "FactDefDist", &[Format("int16s")]),
        tag(12, "FactDefA0", &[Format("int32s")]),
        tag(16, "FactDefB0", &[Format("int32s")]),
        tag(20, "FactDefA1", &[Format("int32s")]),
        tag(24, "FactDefB1", &[Format("int32s")]),
        tag(28, "FactDefP0", &[Format("int32s")]),
        tag(32, "FactDefP1", &[Format("int32s")]),
        tag(36, "FactDefP2", &[Format("int32s")]),
        tag(68, "FactRelSensorTemp", &[Format("int16s")]),
        tag(70, "FactRelShutterTemp", &[Format("int16s")]),
        tag(72, "FactRelLensTemp", &[Format("int16s")]),
        tag(100, "FactStatusGain", &[Format("int8s")]),
        tag(101, "FactStatusEnvOK", &[Format("int8s")]),
        tag(102, "FactStatusDistOK", &[Format("int8s")]),
        tag(103, "FactStatusTempMap", &[Format("int8s")]),
    ],
    ..TableDef::binary("InfiRay::Factory")
};

/// InfiRay IJPEG isothermal information, found in IJPEG's APP8 section I have genuinely no clue what is the meaning
/// of any of this information, or what is it used for.
pub static ISOTHERMAL: TableDef = TableDef {
    groups: ["APP8", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "IsothermalMax", &[Format("float")]),
        tag(4, "IsothermalMin", &[Format("float")]),
        tag(8, "ChromaBarMax", &[Format("float")]),
        tag(12, "ChromaBarMin", &[Format("float")]),
    ],
    ..TableDef::binary("InfiRay::Isothermal")
};

/// InfiRay IJPEG visual-infrared mixing mode, found in IJPEG's APP6 section.
pub static MIX_MODE: TableDef = TableDef {
    groups: ["APP6", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "MixMode", &[Format("int8u")]),
        tag(1, "FusionIntensity", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f %%", v * 100))]),
        tag(5, "OffsetAdjustment", &[Format("float")]),
        tag(9, "CorrectionAsix", &[Format("float[30]")]),
    ],
    ..TableDef::binary("InfiRay::MixMode")
};

/// InfiRay IJPEG camera operation mode, found in IJPEG's APP7 section I do not know in what units these times are, or
/// what do they represent.
pub static OP_MODE: TableDef = TableDef {
    groups: ["APP7", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "WorkingMode", &[Format("int8u")]),
        tag(1, "IntegralTime", &[Format("int32u")]),
        tag(5, "IntegratTimeHdr", &[Format("int32u")]),
        tag(9, "GainStable", &[Format("int8u")]),
        tag(10, "TempControlEnable", &[Format("int8u")]),
        tag(11, "DeviceTemp", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f C", v))]),
    ],
    ..TableDef::binary("InfiRay::OpMode")
};

/// InfiRay IJPEG picture temperature information, found in IJPEG's APP5 section.
pub static PICTURE: TableDef = TableDef {
    groups: ["APP5", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "EnvironmentTemp", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f C", v))]),
        tag(4, "Distance", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f m", v))]),
        tag(8, "Emissivity", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(12, "Humidity", &[Format("float"), PrintConv(|v, _| sprintf!("%.1f %%", v * 100))]),
        tag(16, "ReferenceTemp", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f C", v))]),
        tag(32, "TempUnit", &[Format("int8u")]),
        tag(33, "ShowCenterTemp", &[Format("int8u")]),
        tag(34, "ShowMaxTemp", &[Format("int8u")]),
        tag(35, "ShowMinTemp", &[Format("int8u")]),
        tag(36, "TempMeasureCount", &[Format("int16u")]),
    ],
    ..TableDef::binary("InfiRay::Picture")
};

/// InfiRay IJPEG sensor information, found in IJPEG's APP9 section.
pub static SENSOR: TableDef = TableDef {
    groups: ["APP9", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "IRSensorManufacturer", &[Format("string[12]")]),
        tag(64, "IRSensorName", &[Format("string[12]")]),
        tag(128, "IRSensorPartNumber", &[Format("string[32]")]),
        tag(192, "IRSensorSerialNumber", &[Format("string[32]")]),
        tag(256, "IRSensorFirmware", &[Format("string[12]")]),
        tag(320, "IRSensorAperture", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(324, "IRFocalLength", &[Format("float"), PrintConv(|v, _| sprintf!("%.2f", v))]),
        tag(384, "VisibleSensorManufacturer", &[Format("string[12]")]),
        tag(448, "VisibleSensorName", &[Format("string[12]")]),
        tag(512, "VisibleSensorPartNumber", &[Format("string[32]")]),
        tag(576, "VisibleSensorSerialNumber", &[Format("string[32]")]),
        tag(640, "VisibleSensorFirmware", &[Format("string[12]")]),
        tag(704, "VisibleSensorAperture", &[Format("float")]),
        tag(708, "VisibleFocalLength", &[Format("float")]),
    ],
    ..TableDef::binary("InfiRay::Sensor")
};

/// InfiRay IJPEG version header, found in JPEGs APP2.
pub static VERSION: TableDef = TableDef {
    groups: ["APP2", "", "Image"],
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        tag(0, "IJPEGVersion", &[Format("int8u[4]")]),
        tag(12, "IJPEGOrgType", &[Format("int8u")]),
        tag(13, "IJPEGDispType", &[Format("int8u")]),
        tag(14, "IJPEGRotate", &[Format("int8u")]),
        tag(15, "IJPEGMirrorFlip", &[Format("int8u")]),
        tag(16, "ImageColorSwitchable", &[Format("int8u")]),
        tag(17, "ThermalColorPalette", &[Format("int16u")]),
        tag(32, "IRDataSize", &[Format("int64u")]),
        tag(40, "IRDataFormat", &[Format("int16u")]),
        tag(42, "IRImageWidth", &[Format("int16u")]),
        tag(44, "IRImageHeight", &[Format("int16u")]),
        tag(46, "IRImageBpp", &[Format("int8u")]),
        tag(48, "TempDataSize", &[Format("int64u")]),
        tag(56, "TempDataFormat", &[Format("int16u")]),
        tag(58, "TempImageWidth", &[Format("int16u")]),
        tag(60, "TempImageHeight", &[Format("int16u")]),
        tag(62, "TempImageBpp", &[Format("int8u")]),
        tag(64, "VisibleDataSize", &[Format("int64u")]),
        tag(72, "VisibleDataFormat", &[Format("int16u")]),
        tag(74, "VisibleImageWidth", &[Format("int16u")]),
        tag(76, "VisibleImageHeight", &[Format("int16u")]),
        tag(78, "VisibleImageBpp", &[Format("int8u")]),
    ],
    ..TableDef::binary("InfiRay::Version")
};
