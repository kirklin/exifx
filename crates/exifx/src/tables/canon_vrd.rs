// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Canon VRD and DR4 information.

use super::{canon, exif, xmp};
use super::def::{choice, id, info, key, tag, Data, Names, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::canon_vrd::{
    process_canon_vrd, process_dr4, process_edit_data, process_ihl, process_ihl_exif, tone_curve_print,
    tone_curve_print_inv, write_canon_vrd, write_dr4, write_edit_data,
};
use crate::value::*;

/// DR4 format codes.
pub static VRD_FORMAT: Names = &[
    (1, "int32u"),
    (2, "string"),
    (8, "int32u"),
    (9, "int32s"),
    (13, "double"),
    (24, "int32s"),
    (33, "int32u"),
    (38, "double"),
    (255, "undef"),
];

/// Map for adding directories to VRD.
pub static VRD_MAP: TextNames = &[("CanonVRD", "VRD"), ("XMP", "CanonVRD")];

pub static NO_YES: Names = &[(0, "No"), (1, "Yes")];

/// Version 4 crop information.
pub static CROP_INFO: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    format: "int32s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "CropActive", &[PrintMap(NO_YES)]),
        tag(1, "CropRotatedOriginalWidth", &[]),
        tag(2, "CropRotatedOriginalHeight", &[]),
        tag(3, "CropX", &[]),
        tag(4, "CropY", &[]),
        tag(5, "CropWidth", &[]),
        tag(6, "CropHeight", &[]),
        tag(7, "CropRotation", &[]),
        tag(8, "CropAngle", &[
            Format("double"),
            PrintConv(|v, _| sprintf!("%.7g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(10, "CropOriginalWidth", &[]),
        tag(11, "CropOriginalHeight", &[]),
    ],
    ..TableDef::binary_rw("CanonVRD::CropInfo")
};

/// DLO tags.
pub static DLO_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16s",
    writable: "1",
    first_entry: Some(1),
    tags: &[
        tag(4, "DLOSettingApplied", &[]),
        tag(5, "DLOVersion", &[Format("string[10]")]),
        tag(10, "DLOData", &[Binary, FormatOf("undef", |cx| cx.get("DLODataLength")), NotWritable, LargeTag]),
    ],
    ..TableDef::binary_rw("CanonVRD::DLOInfo")
};

/// VRD version 4 tags.
pub static DR4: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    process: Some(process_dr4),
    write: Some(write_dr4),
    writable: "1",
    more: &[("PERMANENT", Data::Int(1)), ("VARS", Data::Map(&[("ID_FMT", Data::Str("hex"))]))],
    tags: &[
        tag(0x10002, "Rotation", &[]),
        tag(0x10003, "AngleAdj", &[]),
        tag(0x10021, "CustomPictureStyle", &[]),
        tag(0x10100, "Rating", &[PrintMap(&[
            (0, "Unrated"),
            (1, "1"),
            (2, "2"),
            (3, "3"),
            (4, "4"),
            (5, "5"),
            (4294967295, "Rejected"),
        ])]),
        tag(0x10101, "CheckMark", &[PrintMap(&[(0, "Clear"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")])]),
        tag(0x10200, "WorkColorSpace", &[PrintMap(&[
            (1, "sRGB"),
            (2, "Adobe RGB"),
            (3, "Wide Gamut RGB"),
            (4, "Apple RGB"),
            (5, "ColorMatch RGB"),
        ])]),
        tag(0x20001, "RawBrightnessAdj", &[]),
        tag(0x20101, "WhiteBalanceAdj", &[PrintMap(&[
            (-1, "Manual (Click)"),
            (0, "Auto"),
            (1, "Daylight"),
            (2, "Cloudy"),
            (3, "Tungsten"),
            (4, "Fluorescent"),
            (5, "Flash"),
            (8, "Shade"),
            (9, "Kelvin"),
            (255, "Shot Settings"),
        ])]),
        tag(0x20102, "WBAdjColorTemp", &[]),
        tag(0x20105, "WBAdjMagentaGreen", &[]),
        tag(0x20106, "WBAdjBlueAmber", &[]),
        tag(0x20125, "WBAdjRGGBLevels", &[
            PrintConv(|v, _| re!(r"^\d+ ").replace(v, "")),
            PrintConvInv(|v, _| cat!["14 ", v]),
        ]),
        tag(0x20200, "GammaLinear", &[PrintMap(NO_YES)]),
        tag(0x20301, "PictureStyle", &[
            PrintHex,
            PrintMap(&[
                (0x81, "Standard"),
                (0x82, "Portrait"),
                (0x83, "Landscape"),
                (0x84, "Neutral"),
                (0x85, "Faithful"),
                (0x86, "Monochrome"),
                (0x87, "Auto"),
                (0x88, "Fine Detail"),
                (0xf0, "Shot Settings"),
                (0xff, "Custom"),
            ]),
        ]),
        tag(0x20303, "ContrastAdj", &[]),
        tag(0x20304, "ColorToneAdj", &[]),
        tag(0x20305, "ColorSaturationAdj", &[]),
        tag(0x20306, "MonochromeToningEffect", &[PrintMap(&[
            (0, "None"),
            (1, "Sepia"),
            (2, "Blue"),
            (3, "Purple"),
            (4, "Green"),
        ])]),
        tag(0x20307, "MonochromeFilterEffect", &[PrintMap(&[
            (0, "None"),
            (1, "Yellow"),
            (2, "Orange"),
            (3, "Red"),
            (4, "Green"),
        ])]),
        tag(0x20308, "UnsharpMaskStrength", &[]),
        tag(0x20309, "UnsharpMaskFineness", &[]),
        tag(0x2030a, "UnsharpMaskThreshold", &[]),
        tag(0x2030b, "ShadowAdj", &[]),
        tag(0x2030c, "HighlightAdj", &[]),
        tag(0x20310, "SharpnessAdj", &[PrintMap(&[(0, "Sharpness"), (1, "Unsharp Mask")])]),
        tag(0x20311, "SharpnessStrength", &[]),
        tag(0x20400, "ToneCurve", &[SubTable(&TONE_CURVE)]),
        tag(0x20410, "ToneCurveBrightness", &[]),
        tag(0x20411, "ToneCurveContrast", &[]),
        tag(0x20500, "AutoLightingOptimizer", &[PrintMap(&[(0, "Low"), (1, "Standard"), (2, "Strong")])]),
        tag(0x20600, "LuminanceNoiseReduction", &[]),
        tag(0x20601, "ChrominanceNoiseReduction", &[]),
        tag(0x20670, "ColorMoireReduction", &[]),
        tag(0x20701, "ShootingDistance", &[
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.0f%%", v * 100)),
            PrintConvInv(|v, _| to_float(v) / 100),
        ]),
        tag(0x20702, "PeripheralIllumination", &[
            PrintConv(|v, _| sprintf!("%g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x20703, "ChromaticAberration", &[PrintConv(|v, _| sprintf!("%g", v)), PrintConvInv(|v, _| v.clone())]),
        tag(0x20704, "ColorBlurOn", &[PrintMap(NO_YES)]),
        tag(0x20705, "DistortionCorrection", &[PrintConv(|v, _| sprintf!("%g", v)), PrintConvInv(|v, _| v.clone())]),
        tag(0x20706, "DLOSetting", &[]),
        tag(0x20707, "ChromaticAberrationRed", &[
            PrintConv(|v, _| sprintf!("%g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x20708, "ChromaticAberrationBlue", &[
            PrintConv(|v, _| sprintf!("%g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x20709, "DistortionEffect", &[PrintMap(&[
            (0, "Shot Settings"),
            (1, "Emphasize Linearity"),
            (2, "Emphasize Distance"),
            (3, "Emphasize Periphery"),
            (4, "Emphasize Center"),
        ])]),
        tag(0x2070b, "DiffractionCorrectionOn", &[PrintMap(NO_YES)]),
        tag(0x20900, "ColorHue", &[]),
        tag(0x20901, "SaturationAdj", &[]),
        tag(0x20910, "RedHSL", &[]),
        tag(0x20911, "OrangeHSL", &[]),
        tag(0x20912, "YellowHSL", &[]),
        tag(0x20913, "GreenHSL", &[]),
        tag(0x20914, "AquaHSL", &[]),
        tag(0x20915, "BlueHSL", &[]),
        tag(0x20916, "PurpleHSL", &[]),
        tag(0x20917, "MagentaHSL", &[]),
        tag(0x20a00, "GammaInfo", &[SubTable(&GAMMA_INFO)]),
        tag(0x20b10, "DPRAWMicroadjustBackFront", &[]),
        tag(0x20b12, "DPRAWMicroadjustStrength", &[]),
        tag(0x20b20, "DPRAWBokehShift", &[]),
        tag(0x20b21, "DPRAWBokehShiftArea", &[]),
        tag(0x20b30, "DPRAWGhostingReductionArea", &[]),
        tag(0x30101, "CropAspectRatio", &[PrintMap(&[
            (0, "Free"),
            (1, "Custom"),
            (2, "1:1"),
            (3, "3:2"),
            (4, "2:3"),
            (5, "4:3"),
            (6, "3:4"),
            (7, "5:4"),
            (8, "4:5"),
            (9, "16:9"),
            (10, "9:16"),
        ])]),
        tag(0x30102, "CropAspectRatioCustom", &[]),
        tag(0xf0100, "CropInfo", &[SubTable(&CROP_INFO)]),
        tag(0xf0500, "CustomPictureStyleData", &[Binary]),
        tag(0xf0510, "StampInfo", &[SubTable(&STAMP_INFO)]),
        tag(0xf0511, "DustInfo", &[SubTable(&DUST_INFO)]),
        tag(0xf0512, "LensFocalLength", &[]),
        key("0x20310.0", "SharpnessAdjOn", &[PrintMap(NO_YES)]),
        key("0x20400.1", "ToneCurveOriginal", &[PrintMap(NO_YES)]),
        key("0x20500.0", "AutoLightingOptimizerOn", &[PrintMap(NO_YES)]),
        key("0x20670.0", "ColorMoireReductionOn", &[PrintMap(NO_YES)]),
        key("0x20702.0", "PeripheralIlluminationOn", &[PrintMap(NO_YES)]),
        key("0x20703.0", "ChromaticAberrationOn", &[PrintMap(NO_YES)]),
        key("0x20705.0", "DistortionCorrectionOn", &[PrintMap(NO_YES)]),
        key("0x20706.0", "DLOOn", &[PrintMap(NO_YES)]),
        key("header", "DR4Header", &[SubTable(&DR4_HEADER)]),
    ],
    ..TableDef::new("CanonVRD::DR4")
};

/// Version 4 header information.
pub static DR4_HEADER: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(3, "DR4CameraModel", &[Format("int32u"), PrintHex, PrintMap(canon::CANON_MODEL_IDS)])],
    ..TableDef::binary_rw("CanonVRD::DR4Header")
};

/// DR4 dust delete information.
pub static DUST_INFO: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[tag(2, "DustDeleteApplied", &[PrintMap(NO_YES)])],
    ..TableDef::binary("CanonVRD::DustInfo")
};

/// The VRD edit information is divided into sections.
pub static EDIT: TableDef = TableDef {
    process: Some(process_edit_data),
    write: Some(write_edit_data),
    tags: &[
        tag(0x0000, "VRD1", &[SubTable(&VER1), Set("Size", Data::Int(626))]),
        tag(0x0001, "VRDStampTool", &[SubTable(&STAMP_TOOL), Set("Size", Data::Int(0))]),
        tag(0x0002, "VRD2", &[SubTable(&VER2), Set("Size", Data::Nothing)]),
    ],
    ..TableDef::new("CanonVRD::Edit")
};

/// Canon DPP version 4 edit information.
pub static EDIT4: TableDef = TableDef {
    process: Some(process_edit_data),
    write: Some(write_edit_data),
    tags: &[tag(0x0000, "DR4", &[SubTable(&DR4), Set("Size", Data::Nothing)])],
    ..TableDef::new("CanonVRD::Edit4")
};

/// Version 4 gamma curve information.
pub static GAMMA_INFO: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    format: "double",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(2, "GammaContrast", &[]),
        tag(3, "GammaColorTone", &[]),
        tag(4, "GammaSaturation", &[]),
        tag(5, "GammaUnsharpMaskStrength", &[]),
        tag(6, "GammaUnsharpMaskFineness", &[]),
        tag(7, "GammaUnsharpMaskThreshold", &[]),
        tag(8, "GammaSharpnessStrength", &[]),
        tag(9, "GammaShadow", &[]),
        tag(10, "GammaHighlight", &[]),
        tag(12, "GammaBlackPoint", &[
            ValueConv(|v, _| {
                if v <= 0 {
                    return 0.into();
                }
                let v = ln(v / 4.6875) / LN_2 + 1;
                if abs(&v) > 1e-10 { v } else { 0.into() }
            }),
            ValueConvInv(|v, _| if v.truthy() { exp((v - 1) * LN_2) * 4.6876 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%+.3f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(13, "GammaWhitePoint", &[
            ValueConv(|v, _| {
                if v <= 0 {
                    return v.clone();
                }
                let v = ln(v / 4.6875) / LN_2 - 11.77109325169954;
                if abs(&v) > 1e-10 { v } else { 0.into() }
            }),
            ValueConvInv(
                |v, _| if v.truthy() { exp((v + 11.77109325169954) * LN_2) * 4.6875 } else { 0.into() },
            ),
            PrintConv(|v, _| sprintf!("%+.3f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(14, "GammaMidPoint", &[
            ValueConv(|v, _| {
                if v <= 0 {
                    return v.clone();
                }
                let v = ln(v / 4.6875) / LN_2 - 8;
                if abs(&v) > 1e-10 { v } else { 0.into() }
            }),
            ValueConvInv(|v, _| if v.truthy() { exp((v + 8) * LN_2) * 4.6876 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%+.3f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(15, "GammaCurveOutputRange", &[Format("double[2]")]),
    ],
    ..TableDef::binary_rw("CanonVRD::GammaInfo")
};

/// "IHL Created Optional Item Data" tags (not yet writable)
pub static IHL: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_ihl),
    tag_prefix: Some("VRD_IHL"),
    tags: &[
        choice(id(0x0001), &[
            info("IHL_EXIF", &[
                Condition(|cx| cx.option("ExtractEmbedded").truthy()),
                SubDirectory(&SubDir { process: Some(process_ihl_exif), ..SubDir::of(&exif::MAIN) }),
            ]),
            info("IHL_EXIF", &[Unknown, Binary]),
        ]),
        tag(0x0003, "ThumbnailImage", &[Group2("Preview"), Binary]),
        tag(0x0004, "PreviewImage", &[Group2("Preview"), Binary]),
        tag(0x0005, "RawCodecVersion", &[ValueConv(|v, _| re!(r"(?s)\x00.*").replace(v, ""))]),
        tag(0x0006, "CRCDevelParams", &[Unknown, Binary]),
    ],
    ..TableDef::new("CanonVRD::IHL")
};

/// Main tag table blocks in CanonVRD trailer.
pub static MAIN: TableDef = TableDef {
    process: Some(process_canon_vrd),
    write: Some(write_canon_vrd),
    tags: &[
        tag(0xffff00f4, "EditData", &[SubTable(&EDIT)]),
        tag(0xffff00f5, "IHLData", &[SubTable(&IHL)]),
        tag(0xffff00f6, "XMP", &[
            Binary,
            Protected(1),
            Writable("undef"),
            SubDirectory(&SubDir { dir_name: "XMP", ..SubDir::of(&xmp::MAIN) }),
        ]),
        tag(0xffff00f7, "Edit4Data", &[SubTable(&EDIT4)]),
    ],
    ..TableDef::new("CanonVRD::Main")
};

/// DR4 Stamp Tool tags.
pub static STAMP_INFO: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[tag(2, "StampToolCount", &[])],
    ..TableDef::binary("CanonVRD::StampInfo")
};

/// VRD Stamp Tool tags.
pub static STAMP_TOOL: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(0, "StampToolCount", &[Format("int32u")])],
    ..TableDef::binary("CanonVRD::StampTool")
};

/// Version 4 RGB tone curve information.
pub static TONE_CURVE: TableDef = TableDef {
    groups: ["", "CanonDR4", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ToneCurveColorSpace", &[PrintMap(&[(0, "RGB"), (1, "Luminance")])]),
        tag(1, "ToneCurveShape", &[PrintMap(&[(0, "Curve"), (1, "Straight")])]),
        tag(3, "ToneCurveInputRange", &[Format("int32u[2]")]),
        tag(5, "ToneCurveOutputRange", &[Format("int32u[2]")]),
        tag(7, "RGBCurvePoints", &[
            Format("int32u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(10, "ToneCurveX", &[]),
        tag(11, "ToneCurveY", &[]),
        tag(45, "RedCurvePoints", &[
            Format("int32u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(83, "GreenCurvePoints", &[
            Format("int32u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(121, "BlueCurvePoints", &[
            Format("int32u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
    ],
    ..TableDef::binary_rw("CanonVRD::ToneCurve")
};

/// VRD version 1 tags.
pub static VER1: TableDef = TableDef {
    groups: ["", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(2)],
    more: &[("PERMANENT", Data::Int(1))],
    tags: &[
        tag(2, "VRDVersion", &[
            Format("int16u"),
            NotWritable,
            DataMember("VRDVersion"),
            RawConv(|v, cx| cx.keep("VRDVersion", v)),
            PrintConv(|v, _| re!(r"^(\d)(\d*)(\d)$").replace(v, "$1.$2.$3")),
        ]),
        tag(6, "WBAdjRGGBLevels", &[Format("int16u[4]")]),
        tag(24, "WhiteBalanceAdj", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Daylight"),
                (2, "Cloudy"),
                (3, "Tungsten"),
                (4, "Fluorescent"),
                (5, "Flash"),
                (8, "Shade"),
                (9, "Kelvin"),
                (30, "Manual (Click)"),
                (31, "Shot Settings"),
            ]),
        ]),
        tag(26, "WBAdjColorTemp", &[Format("int16u")]),
        tag(36, "WBFineTuneActive", &[Format("int16u"), PrintMap(NO_YES)]),
        tag(40, "WBFineTuneSaturation", &[Format("int16u")]),
        tag(44, "WBFineTuneTone", &[Format("int16u")]),
        tag(46, "RawColorAdj", &[
            Format("int16u"),
            PrintMap(&[(0, "Shot Settings"), (1, "Faithful"), (2, "Custom")]),
        ]),
        tag(48, "RawCustomSaturation", &[Format("int32s")]),
        tag(52, "RawCustomTone", &[Format("int32s")]),
        tag(56, "RawBrightnessAdj", &[
            Format("int32s"),
            ValueConv(|v, _| v / 6000),
            ValueConvInv(|v, _| int(v * 6000 + (if v < 0 { -0.5 } else { 0.5 }))),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(60, "ToneCurveProperty", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Shot Settings"),
                (1, "Linear"),
                (2, "Custom 1"),
                (3, "Custom 2"),
                (4, "Custom 3"),
                (5, "Custom 4"),
                (6, "Custom 5"),
            ]),
        ]),
        tag(122, "DynamicRangeMin", &[Format("int16u")]),
        tag(124, "DynamicRangeMax", &[Format("int16u")]),
        tag(272, "ToneCurveActive", &[Format("int16u"), PrintMap(NO_YES)]),
        tag(275, "ToneCurveMode", &[PrintMap(&[(0, "RGB"), (1, "Luminance")])]),
        tag(276, "BrightnessAdj", &[Format("int8s")]),
        tag(277, "ContrastAdj", &[Format("int8s")]),
        tag(278, "SaturationAdj", &[Format("int16s")]),
        tag(286, "ColorToneAdj", &[Format("int32s")]),
        tag(294, "LuminanceCurvePoints", &[
            Format("int16u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(336, "LuminanceCurveLimits", &[Format("int16u[4]")]),
        tag(345, "ToneCurveInterpolation", &[PrintMap(&[(0, "Curve"), (1, "Straight")])]),
        tag(352, "RedCurvePoints", &[
            Format("int16u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(394, "RedCurveLimits", &[Format("int16u[4]")]),
        tag(410, "GreenCurvePoints", &[
            Format("int16u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(452, "GreenCurveLimits", &[Format("int16u[4]")]),
        tag(468, "BlueCurvePoints", &[
            Format("int16u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(510, "BlueCurveLimits", &[Format("int16u[4]")]),
        tag(526, "RGBCurvePoints", &[
            Format("int16u[21]"),
            PrintConv(|v, _| tone_curve_print(v)),
            PrintConvInv(|v, _| tone_curve_print_inv(v)),
        ]),
        tag(568, "RGBCurveLimits", &[Format("int16u[4]")]),
        tag(580, "CropActive", &[Format("int16u"), PrintMap(NO_YES)]),
        tag(582, "CropLeft", &[Format("int16u")]),
        tag(584, "CropTop", &[Format("int16u")]),
        tag(586, "CropWidth", &[Format("int16u")]),
        tag(588, "CropHeight", &[Format("int16u")]),
        tag(602, "SharpnessAdj", &[Format("int16u")]),
        tag(608, "CropAspectRatio", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Free"),
                (1, "3:2"),
                (2, "2:3"),
                (3, "4:3"),
                (4, "3:4"),
                (5, "A-size Landscape"),
                (6, "A-size Portrait"),
                (7, "Letter-size Landscape"),
                (8, "Letter-size Portrait"),
                (9, "4:5"),
                (10, "5:4"),
                (11, "1:1"),
                (12, "Circle"),
                (65535, "Custom"),
            ]),
        ]),
        tag(610, "ConstrainedCropWidth", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.7g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(614, "ConstrainedCropHeight", &[
            Format("float"),
            PrintConv(|v, _| sprintf!("%.7g", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(618, "CheckMark", &[Format("int16u"), PrintMap(&[(0, "Clear"), (1, "1"), (2, "2"), (3, "3")])]),
        tag(622, "Rotation", &[Format("int16u"), PrintMap(&[(0, "0"), (1, "90"), (2, "180"), (3, "270")])]),
        tag(624, "WorkColorSpace", &[
            Format("int16u"),
            PrintMap(&[
                (0, "sRGB"),
                (1, "Adobe RGB"),
                (2, "Wide Gamut RGB"),
                (3, "Apple RGB"),
                (4, "ColorMatch RGB"),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("CanonVRD::Ver1")
};

/// VRD version 2 and 3 tags.
pub static VER2: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(88), id(220), id(223), id(224)],
    is_sub_dir: &[id(224)],
    more: &[("PERMANENT", Data::Int(1))],
    tags: &[
        tag(2, "PictureStyle", &[PrintMap(&[
            (0, "Standard"),
            (1, "Portrait"),
            (2, "Landscape"),
            (3, "Neutral"),
            (4, "Faithful"),
            (5, "Monochrome"),
            (6, "Unknown?"),
            (7, "Custom"),
        ])]),
        tag(3, "IsCustomPictureStyle", &[PrintMap(NO_YES)]),
        tag(13, "StandardRawColorTone", &[]),
        tag(14, "StandardRawSaturation", &[]),
        tag(15, "StandardRawContrast", &[]),
        tag(16, "StandardRawLinear", &[PrintMap(NO_YES)]),
        tag(17, "StandardRawSharpness", &[]),
        tag(18, "StandardRawHighlightPoint", &[]),
        tag(19, "StandardRawShadowPoint", &[]),
        tag(20, "StandardOutputHighlightPoint", &[]),
        tag(21, "StandardOutputShadowPoint", &[]),
        tag(22, "PortraitRawColorTone", &[]),
        tag(23, "PortraitRawSaturation", &[]),
        tag(24, "PortraitRawContrast", &[]),
        tag(25, "PortraitRawLinear", &[PrintMap(NO_YES)]),
        tag(26, "PortraitRawSharpness", &[]),
        tag(27, "PortraitRawHighlightPoint", &[]),
        tag(28, "PortraitRawShadowPoint", &[]),
        tag(29, "PortraitOutputHighlightPoint", &[]),
        tag(30, "PortraitOutputShadowPoint", &[]),
        tag(31, "LandscapeRawColorTone", &[]),
        tag(32, "LandscapeRawSaturation", &[]),
        tag(33, "LandscapeRawContrast", &[]),
        tag(34, "LandscapeRawLinear", &[PrintMap(NO_YES)]),
        tag(35, "LandscapeRawSharpness", &[]),
        tag(36, "LandscapeRawHighlightPoint", &[]),
        tag(37, "LandscapeRawShadowPoint", &[]),
        tag(38, "LandscapeOutputHighlightPoint", &[]),
        tag(39, "LandscapeOutputShadowPoint", &[]),
        tag(40, "NeutralRawColorTone", &[]),
        tag(41, "NeutralRawSaturation", &[]),
        tag(42, "NeutralRawContrast", &[]),
        tag(43, "NeutralRawLinear", &[PrintMap(NO_YES)]),
        tag(44, "NeutralRawSharpness", &[]),
        tag(45, "NeutralRawHighlightPoint", &[]),
        tag(46, "NeutralRawShadowPoint", &[]),
        tag(47, "NeutralOutputHighlightPoint", &[]),
        tag(48, "NeutralOutputShadowPoint", &[]),
        tag(49, "FaithfulRawColorTone", &[]),
        tag(50, "FaithfulRawSaturation", &[]),
        tag(51, "FaithfulRawContrast", &[]),
        tag(52, "FaithfulRawLinear", &[PrintMap(NO_YES)]),
        tag(53, "FaithfulRawSharpness", &[]),
        tag(54, "FaithfulRawHighlightPoint", &[]),
        tag(55, "FaithfulRawShadowPoint", &[]),
        tag(56, "FaithfulOutputHighlightPoint", &[]),
        tag(57, "FaithfulOutputShadowPoint", &[]),
        tag(58, "MonochromeFilterEffect", &[PrintMap(&[
            (-2, "None"),
            (-1, "Yellow"),
            (0, "Orange"),
            (1, "Red"),
            (2, "Green"),
        ])]),
        tag(59, "MonochromeToningEffect", &[PrintMap(&[
            (-2, "None"),
            (-1, "Sepia"),
            (0, "Blue"),
            (1, "Purple"),
            (2, "Green"),
        ])]),
        tag(60, "MonochromeContrast", &[]),
        tag(61, "MonochromeLinear", &[PrintMap(NO_YES)]),
        tag(62, "MonochromeSharpness", &[]),
        tag(63, "MonochromeRawHighlightPoint", &[]),
        tag(64, "MonochromeRawShadowPoint", &[]),
        tag(65, "MonochromeOutputHighlightPoint", &[]),
        tag(66, "MonochromeOutputShadowPoint", &[]),
        tag(69, "UnknownContrast", &[Unknown]),
        tag(70, "UnknownLinear", &[Unknown, PrintMap(NO_YES)]),
        tag(71, "UnknownSharpness", &[Unknown]),
        tag(72, "UnknownRawHighlightPoint", &[Unknown]),
        tag(73, "UnknownRawShadowPoint", &[Unknown]),
        tag(74, "UnknownOutputHighlightPoint", &[Unknown]),
        tag(75, "UnknownOutputShadowPoint", &[Unknown]),
        tag(76, "CustomColorTone", &[]),
        tag(77, "CustomSaturation", &[]),
        tag(78, "CustomContrast", &[]),
        tag(79, "CustomLinear", &[PrintMap(NO_YES)]),
        tag(80, "CustomSharpness", &[]),
        tag(81, "CustomRawHighlightPoint", &[]),
        tag(82, "CustomRawShadowPoint", &[]),
        tag(83, "CustomOutputHighlightPoint", &[]),
        tag(84, "CustomOutputShadowPoint", &[]),
        tag(88, "CustomPictureStyleData", &[
            Binary,
            Format("var_int16u"),
            NotWritable,
            RawConv(|v, _| unless(v.len() == 2, v)),
        ]),
        choice(id(94), &[
            info("ChrominanceNoiseReduction", &[
                Condition(|cx| cx.get("VRDVersion") < 330),
                PrintMap(&[(0, "Off"), (58, "Low"), (100, "High")]),
            ]),
            info("ChrominanceNoiseReduction", &[
                PrintHex,
                PrintMap(&[
                    (0, "0"),
                    (0x10, "1"),
                    (0x21, "2"),
                    (0x32, "3"),
                    (0x42, "4"),
                    (0x53, "5"),
                    (0x64, "6"),
                    (0x74, "7"),
                    (0x85, "8"),
                    (0x96, "9"),
                    (0xa6, "10"),
                    (0xa7, "11"),
                    (0xa8, "12"),
                    (0xa9, "13"),
                    (0xaa, "14"),
                    (0xab, "15"),
                    (0xac, "16"),
                    (0xad, "17"),
                    (0xae, "18"),
                    (0xaf, "19"),
                    (0xb0, "20"),
                ]),
            ]),
        ]),
        choice(id(95), &[
            info("LuminanceNoiseReduction", &[
                Condition(|cx| cx.get("VRDVersion") < 330),
                PrintMap(&[(0, "Off"), (65, "Low"), (100, "High")]),
            ]),
            info("LuminanceNoiseReduction", &[
                PrintHex,
                PrintMap(&[
                    (0, "0"),
                    (0x41, "1"),
                    (0x64, "2"),
                    (0x6e, "3"),
                    (0x78, "4"),
                    (0x82, "5"),
                    (0x8c, "6"),
                    (0x96, "7"),
                    (0xa0, "8"),
                    (0xaa, "9"),
                    (0xb4, "10"),
                    (0xb5, "11"),
                    (0xb6, "12"),
                    (0xb7, "13"),
                    (0xb8, "14"),
                    (0xb9, "15"),
                    (0xba, "16"),
                    (0xbb, "17"),
                    (0xbc, "18"),
                    (0xbd, "19"),
                    (0xbe, "20"),
                ]),
            ]),
        ]),
        choice(id(96), &[
            info("ChrominanceNR_TIFF_JPEG", &[
                Condition(|cx| cx.get("VRDVersion") < 330),
                PrintMap(&[(0, "Off"), (33, "Low"), (100, "High")]),
            ]),
            info("ChrominanceNR_TIFF_JPEG", &[
                PrintHex,
                PrintMap(&[
                    (0, "0"),
                    (0x10, "1"),
                    (0x21, "2"),
                    (0x32, "3"),
                    (0x42, "4"),
                    (0x53, "5"),
                    (0x64, "6"),
                    (0x74, "7"),
                    (0x85, "8"),
                    (0x96, "9"),
                    (0xa6, "10"),
                    (0xa7, "11"),
                    (0xa8, "12"),
                    (0xa9, "13"),
                    (0xaa, "14"),
                    (0xab, "15"),
                    (0xac, "16"),
                    (0xad, "17"),
                    (0xae, "18"),
                    (0xaf, "19"),
                    (0xb0, "20"),
                ]),
            ]),
        ]),
        tag(98, "ChromaticAberrationOn", &[PrintMap(NO_YES)]),
        tag(99, "DistortionCorrectionOn", &[PrintMap(NO_YES)]),
        tag(100, "PeripheralIlluminationOn", &[PrintMap(NO_YES)]),
        tag(101, "ColorBlur", &[PrintMap(NO_YES)]),
        tag(102, "ChromaticAberration", &[
            ValueConv(|v, _| v / 0x400),
            ValueConvInv(|v, _| int(v * 0x400 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f%%", v * 100)),
            PrintConvInv(|v, _| to_float(v) / 100),
        ]),
        tag(103, "DistortionCorrection", &[
            ValueConv(|v, _| v / 0x400),
            ValueConvInv(|v, _| int(v * 0x400 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f%%", v * 100)),
            PrintConvInv(|v, _| to_float(v) / 100),
        ]),
        tag(104, "PeripheralIllumination", &[
            ValueConv(|v, _| v / 0x400),
            ValueConvInv(|v, _| int(v * 0x400 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f%%", v * 100)),
            PrintConvInv(|v, _| to_float(v) / 100),
        ]),
        tag(105, "AberrationCorrectionDistance", &[
            RawConv(|v, _| unless(v == 0x7fff, v)),
            ValueConv(|v, _| 1 - v / 0x400),
            ValueConvInv(|v, _| int((1 - v) * 0x400 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f%%", v * 100)),
            PrintConvInv(|v, _| to_float(v) / 100),
        ]),
        tag(106, "ChromaticAberrationRed", &[]),
        tag(107, "ChromaticAberrationBlue", &[]),
        tag(109, "LuminanceNR_TIFF_JPEG", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| int(v * 10 + 0.5))]),
        tag(110, "AutoLightingOptimizerOn", &[PrintMap(NO_YES)]),
        tag(111, "AutoLightingOptimizer", &[PrintMap(&[
            (100, "Low"),
            (200, "Standard"),
            (300, "Strong"),
            (32767, "n/a"),
        ])]),
        tag(117, "StandardRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(118, "PortraitRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(119, "LandscapeRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(120, "NeutralRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(121, "FaithfulRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(122, "MonochromeRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(123, "UnknownRawHighlight", &[Unknown, ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(124, "CustomRawHighlight", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(126, "StandardRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(127, "PortraitRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(128, "LandscapeRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(129, "NeutralRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(130, "FaithfulRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(131, "MonochromeRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(132, "UnknownRawShadow", &[Unknown, ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(133, "CustomRawShadow", &[ValueConv(|v, _| v / 10), ValueConvInv(|v, _| v * 10)]),
        tag(139, "AngleAdj", &[Format("int32s"), ValueConv(|v, _| v / 100), ValueConvInv(|v, _| v * 100)]),
        tag(142, "CheckMark2", &[
            Format("int16u"),
            PrintMap(&[(0, "Clear"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")]),
        ]),
        tag(144, "UnsharpMask", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(146, "StandardUnsharpMaskStrength", &[]),
        tag(148, "StandardUnsharpMaskFineness", &[]),
        tag(150, "StandardUnsharpMaskThreshold", &[]),
        tag(152, "PortraitUnsharpMaskStrength", &[]),
        tag(154, "PortraitUnsharpMaskFineness", &[]),
        tag(156, "PortraitUnsharpMaskThreshold", &[]),
        tag(158, "LandscapeUnsharpMaskStrength", &[]),
        tag(160, "LandscapeUnsharpMaskFineness", &[]),
        tag(162, "LandscapeUnsharpMaskThreshold", &[]),
        tag(164, "NeutraUnsharpMaskStrength", &[]),
        tag(166, "NeutralUnsharpMaskFineness", &[]),
        tag(168, "NeutralUnsharpMaskThreshold", &[]),
        tag(170, "FaithfulUnsharpMaskStrength", &[]),
        tag(172, "FaithfulUnsharpMaskFineness", &[]),
        tag(174, "FaithfulUnsharpMaskThreshold", &[]),
        tag(176, "MonochromeUnsharpMaskStrength", &[]),
        tag(178, "MonochromeUnsharpMaskFineness", &[]),
        tag(180, "MonochromeUnsharpMaskThreshold", &[]),
        tag(182, "CustomUnsharpMaskStrength", &[]),
        tag(184, "CustomUnsharpMaskFineness", &[]),
        tag(186, "CustomUnsharpMaskThreshold", &[]),
        tag(188, "CustomDefaultUnsharpStrength", &[]),
        tag(190, "CustomDefaultUnsharpFineness", &[]),
        tag(192, "CustomDefaultUnsharpThreshold", &[]),
        tag(214, "CropCircleActive", &[PrintMap(NO_YES)]),
        tag(215, "CropCircleX", &[]),
        tag(216, "CropCircleY", &[]),
        tag(217, "CropCircleRadius", &[]),
        tag(220, "DLOOn", &[DataMember("DLOOn"), RawConv(|v, cx| cx.keep("DLOOn", v)), PrintMap(NO_YES)]),
        tag(221, "DLOSetting", &[]),
        tag(222, "DLOShootingDistance", &[
            RawConv(|v, _| unless(v == 0x7fff, v)),
            ValueConv(|v, _| 1 - v / 0x400),
            ValueConvInv(|v, _| int((1 - v) * 0x400 + 0.5)),
            PrintConv(|v, _| sprintf!("%.0f%%", v * 100)),
            PrintConvInv(|v, _| to_float(v) / 100),
        ]),
        tag(223, "DLODataLength", &[
            Format("int32u"),
            NotWritable,
            DataMember("DLODataLength"),
            RawConv(|v, cx| cx.keep("DLODataLength", v)),
        ]),
        tag(224, "DLOInfo", &[
            Condition(|cx| cx.get("DLOOn").truthy()),
            SubTable(&DLO_INFO),
            Hook(
                |cx| { cx.var_size += (cx.get("DLODataLength") + 0x16).to_int(); },
            ),
        ]),
        tag(225, "CameraRawColorTone", &[]),
        tag(226, "CameraRawSaturation", &[]),
        tag(227, "CameraRawContrast", &[]),
        tag(228, "CameraRawLinear", &[PrintMap(NO_YES)]),
        tag(229, "CameraRawSharpness", &[]),
        tag(230, "CameraRawHighlightPoint", &[]),
        tag(231, "CameraRawShadowPoint", &[]),
        tag(232, "CameraRawOutputHighlightPoint", &[]),
        tag(233, "CameraRawOutputShadowPoint", &[]),
    ],
    ..TableDef::binary_rw("CanonVRD::Ver2")
};
