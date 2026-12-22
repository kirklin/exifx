// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Nikon Capture information.

use super::iptc;
use super::def::{tag, Names, TableDef};
use super::def::Attr::*;
use crate::formats::nikon_capture::{process_nikon_capture, write_nikon_capture};
use crate::value::*;
use crate::write::exif::check_exif;

/// Common print conversions.
pub static OFF_ON: Names = &[(0, "Off"), (1, "On")];

pub static BRIGHTNESS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "BrightnessAdj", &[Format("double"), ValueConv(|v, _| v * 50), ValueConvInv(|v, _| v / 50)]),
        tag(8, "EnhanceDarkTones", &[PrintMap(OFF_ON)]),
    ],
    ..TableDef::binary_rw("NikonCapture::Brightness")
};

pub static COLOR_BOOST: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ColorBoostType", &[PrintMap(&[(0, "Nature"), (1, "People")])]),
        tag(1, "ColorBoostLevel", &[Format("int32u")]),
    ],
    ..TableDef::binary_rw("NikonCapture::ColorBoost")
};

pub static CROP_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(30, "CropLeft", &[Format("double"), ValueConv(|v, _| v / 2), ValueConvInv(|v, _| v * 2)]),
        tag(38, "CropTop", &[Format("double"), ValueConv(|v, _| v / 2), ValueConvInv(|v, _| v * 2)]),
        tag(46, "CropRight", &[Format("double"), ValueConv(|v, _| v / 2), ValueConvInv(|v, _| v * 2)]),
        tag(54, "CropBottom", &[Format("double"), ValueConv(|v, _| v / 2), ValueConvInv(|v, _| v * 2)]),
        tag(142, "CropOutputWidthInches", &[Format("double")]),
        tag(150, "CropOutputHeightInches", &[Format("double")]),
        tag(158, "CropScaledResolution", &[Format("double")]),
        tag(174, "CropSourceResolution", &[Format("double"), ValueConv(|v, _| v / 2), ValueConvInv(|v, _| v * 2)]),
        tag(182, "CropOutputResolution", &[Format("double")]),
        tag(190, "CropOutputScale", &[Format("double")]),
        tag(198, "CropOutputWidth", &[Format("double")]),
        tag(206, "CropOutputHeight", &[Format("double")]),
        tag(214, "CropOutputPixels", &[Format("double")]),
    ],
    ..TableDef::binary_rw("NikonCapture::CropData")
};

pub static D_LIGHTING_HQ: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "D-LightingHQShadow", &[]),
        tag(1, "D-LightingHQHighlight", &[]),
        tag(2, "D-LightingHQColorBoost", &[]),
    ],
    ..TableDef::binary_rw("NikonCapture::DLightingHQ")
};

pub static D_LIGHTING_HS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "D-LightingHSAdjustment", &[]), tag(1, "D-LightingHSColorBoost", &[])],
    ..TableDef::binary_rw("NikonCapture::DLightingHS")
};

pub static EXPOSURE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "ExposureAdj", &[Format("int16s"), ValueConv(|v, _| v / 100), ValueConvInv(|v, _| v * 100)]),
        tag(18, "ExposureAdj2", &[
            Format("double"),
            PrintConv(|v, _| sprintf!("%.4f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(36, "ActiveD-Lighting", &[PrintMap(OFF_ON)]),
        tag(37, "ActiveD-LightingMode", &[PrintMap(&[
            (0, "Unchanged"),
            (1, "Off"),
            (2, "Low"),
            (3, "Normal"),
            (4, "High"),
            (6, "Extra High"),
            (7, "Extra High 1"),
            (8, "Extra High 2"),
        ])]),
    ],
    ..TableDef::binary_rw("NikonCapture::Exposure")
};

pub static HIGHLIGHT_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "ShadowProtection", &[]), tag(1, "SaturationAdj", &[]), tag(6, "HighlightProtection", &[])],
    ..TableDef::binary_rw("NikonCapture::HighlightData")
};

pub static NO_YES: Names = &[(0, "No"), (1, "Yes")];

/// Nikon Capture data.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_nikon_capture),
    write: Some(write_nikon_capture),
    check: Some(check_exif),
    tags: &[
        tag(0x8ae85e, "LCHEditor", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x83a1a25, "HistogramXML", &[Binary, Writable("undef"), AdjustSize(4)]),
        tag(0xc89224b, "ColorAberrationControl", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x116fea21, "HighlightData", &[SubTable(&HIGHLIGHT_DATA)]),
        tag(0x2175eb78, "D-LightingHQ", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x2fc08431, "StraightenAngle", &[Writable("double")]),
        tag(0x374233e0, "CropData", &[SubTable(&CROP_DATA)]),
        tag(0x39c456ac, "PictureCtrl", &[SubTable(&PICTURE_CTRL)]),
        tag(0x3cfc73c6, "RedEyeData", &[SubTable(&RED_EYE_DATA)]),
        tag(0x3d136244, "EditVersionName", &[Writable("string")]),
        tag(0x416391c6, "QuickFix", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x56a54260, "Exposure", &[SubTable(&EXPOSURE)]),
        tag(0x5f0e7d23, "ColorBooster", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x6a6e36b6, "D-LightingHQSelected", &[Writable("int8u"), PrintMap(NO_YES)]),
        tag(0x753dcbc0, "NoiseReduction", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43200, "UnsharpMask", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43201, "Curves", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43202, "ColorBalanceAdj", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43203, "AdvancedRaw", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43204, "WhiteBalanceAdj", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43205, "VignetteControl", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0x76a43206, "FlipHorizontal", &[Writable("int8u"), PrintMap(NO_YES)]),
        tag(0x76a43207, "Rotation", &[Writable("int16u")]),
        tag(0x84589434, "BrightnessData", &[SubTable(&BRIGHTNESS)]),
        tag(0x890ff591, "D-LightingHQData", &[SubTable(&D_LIGHTING_HQ)]),
        tag(0x926f13e0, "NoiseReductionData", &[SubTable(&NOISE_REDUCTION)]),
        tag(0x9ef5f6e0, "IPTCData", &[SubTable(&iptc::MAIN)]),
        tag(0xab5eca5e, "PhotoEffects", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0xac6bd5c0, "VignetteControlIntensity", &[Writable("int16s")]),
        tag(0xb0384e1e, "PhotoEffectsData", &[SubTable(&PHOTO_EFFECTS)]),
        tag(0xb999a36f, "ColorBoostData", &[SubTable(&COLOR_BOOST)]),
        tag(0xbf3c6c20, "WBAdjData", &[SubTable(&WB_ADJ_DATA)]),
        tag(0xce5554aa, "D-LightingHS", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0xe2173c47, "PictureControl", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0xe37b4337, "D-LightingHSData", &[SubTable(&D_LIGHTING_HS)]),
        tag(0xe42b5161, "UnsharpData", &[SubTable(&UNSHARP_DATA)]),
        tag(0xe9651831, "PhotoEffectHistoryXML", &[Binary, Writable("undef")]),
        tag(0xfe28a44f, "AutoRedEye", &[Writable("int8u"), PrintMap(OFF_ON)]),
        tag(0xfe443a45, "ImageDustOff", &[Writable("int8u"), PrintMap(OFF_ON)]),
    ],
    ..TableDef::new("NikonCapture::Main")
};

pub static NOISE_REDUCTION: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(4, "EdgeNoiseReduction", &[PrintMap(OFF_ON)]),
        tag(5, "ColorMoireReductionMode", &[PrintMap(&[(0, "Off"), (1, "Low"), (2, "Medium"), (3, "High")])]),
        tag(9, "NoiseReductionIntensity", &[Format("int32u")]),
        tag(13, "NoiseReductionSharpness", &[Format("int32u")]),
        tag(17, "NoiseReductionMethod", &[
            Format("int16u"),
            PrintMap(&[(0, "Faster"), (1, "Better Quality"), (2, "Better Quality 2013")]),
        ]),
        tag(21, "ColorMoireReduction", &[PrintMap(OFF_ON)]),
        tag(23, "NoiseReduction", &[PrintMap(OFF_ON)]),
        tag(24, "ColorNoiseReductionIntensity", &[Format("int32u")]),
        tag(28, "ColorNoiseReductionSharpness", &[Format("int32u")]),
    ],
    ..TableDef::binary_rw("NikonCapture::NoiseReduction")
};

pub static PHOTO_EFFECTS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PhotoEffectsType", &[PrintMap(&[(0, "None"), (1, "B&W"), (2, "Sepia"), (3, "Tinted")])]),
        tag(4, "PhotoEffectsRed", &[Format("int16s")]),
        tag(6, "PhotoEffectsGreen", &[Format("int16s")]),
        tag(8, "PhotoEffectsBlue", &[Format("int16s")]),
    ],
    ..TableDef::binary_rw("NikonCapture::PhotoEffects")
};

pub static PICTURE_CTRL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PictureControlActive", &[PrintMap(OFF_ON)]),
        tag(19, "PictureControlMode", &[Format("string[16]")]),
        tag(42, "QuickAdjust", &[ValueConv(|v, _| v - 128), ValueConvInv(|v, _| v + 128)]),
        tag(43, "SharpeningAdj", &[
            ValueConv(|v, _| if v.truthy() { v - 128 } else { "Auto".into() }),
            ValueConvInv(|v, _| if re!(r"\d").is_match(v) { v + 128 } else { 0.into() }),
        ]),
        tag(44, "ContrastAdj", &[
            ValueConv(|v, _| if v.truthy() { v - 128 } else { "Auto".into() }),
            ValueConvInv(|v, _| if re!(r"\d").is_match(v) { v + 128 } else { 0.into() }),
        ]),
        tag(45, "BrightnessAdj", &[
            ValueConv(|v, _| if v.truthy() { v - 128 } else { "Auto".into() }),
            ValueConvInv(|v, _| if re!(r"\d").is_match(v) { v + 128 } else { 0.into() }),
        ]),
        tag(46, "SaturationAdj", &[
            ValueConv(|v, _| if v.truthy() { v - 128 } else { "Auto".into() }),
            ValueConvInv(|v, _| if re!(r"\d").is_match(v) { v + 128 } else { 0.into() }),
        ]),
        tag(47, "HueAdj", &[ValueConv(|v, _| v - 128), ValueConvInv(|v, _| v + 128)]),
    ],
    ..TableDef::binary_rw("NikonCapture::PictureCtrl")
};

pub static RED_EYE_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "RedEyeCorrection", &[PrintMap(&[(0, "Off"), (1, "Automatic"), (2, "Click on Eyes")])])],
    ..TableDef::binary_rw("NikonCapture::RedEyeData")
};

pub static UNSHARP_COLOR: Names = &[
    (0, "RGB"),
    (1, "Red"),
    (2, "Green"),
    (3, "Blue"),
    (4, "Yellow"),
    (5, "Magenta"),
    (6, "Cyan"),
];

pub static UNSHARP_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "UnsharpCount", &[]),
        tag(19, "Unsharp1Color", &[Format("int16u"), PrintMap(UNSHARP_COLOR)]),
        tag(23, "Unsharp1Intensity", &[Format("int16u")]),
        tag(25, "Unsharp1HaloWidth", &[Format("int16u")]),
        tag(27, "Unsharp1Threshold", &[]),
        tag(46, "Unsharp2Color", &[Format("int16u"), PrintMap(UNSHARP_COLOR)]),
        tag(50, "Unsharp2Intensity", &[Format("int16u")]),
        tag(52, "Unsharp2HaloWidth", &[Format("int16u")]),
        tag(54, "Unsharp2Threshold", &[]),
        tag(73, "Unsharp3Color", &[Format("int16u"), PrintMap(UNSHARP_COLOR)]),
        tag(77, "Unsharp3Intensity", &[Format("int16u")]),
        tag(79, "Unsharp3HaloWidth", &[Format("int16u")]),
        tag(81, "Unsharp3Threshold", &[]),
        tag(100, "Unsharp4Color", &[Format("int16u"), PrintMap(UNSHARP_COLOR)]),
        tag(104, "Unsharp4Intensity", &[Format("int16u")]),
        tag(106, "Unsharp4HaloWidth", &[Format("int16u")]),
        tag(108, "Unsharp4Threshold", &[]),
    ],
    ..TableDef::binary_rw("NikonCapture::UnsharpData")
};

pub static WB_ADJ_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "WBAdjRedBalance", &[Format("double")]),
        tag(8, "WBAdjBlueBalance", &[Format("double")]),
        tag(16, "WBAdjMode", &[PrintMap(&[
            (1, "Use Gray Point"),
            (2, "Recorded Value"),
            (3, "Use Temperature"),
            (4, "Calculate Automatically"),
            (5, "Auto2"),
            (6, "Underwater"),
            (7, "Auto1"),
        ])]),
        tag(20, "WBAdjLighting", &[
            Format("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "None"),
                (0x100, "Incandescent"),
                (0x200, "Daylight (direct sunlight)"),
                (0x201, "Daylight (shade)"),
                (0x202, "Daylight (cloudy)"),
                (0x300, "Standard Fluorescent (warm white)"),
                (0x301, "Standard Fluorescent (3700K)"),
                (0x302, "Standard Fluorescent (cool white)"),
                (0x303, "Standard Fluorescent (5000K)"),
                (0x304, "Standard Fluorescent (daylight)"),
                (0x305, "Standard Fluorescent (high temperature mercury vapor)"),
                (0x400, "High Color Rendering Fluorescent (warm white)"),
                (0x401, "High Color Rendering Fluorescent (3700K)"),
                (0x402, "High Color Rendering Fluorescent (cool white)"),
                (0x403, "High Color Rendering Fluorescent (5000K)"),
                (0x404, "High Color Rendering Fluorescent (daylight)"),
                (0x500, "Flash"),
                (0x501, "Flash (FL-G1 filter)"),
                (0x502, "Flash (FL-G2 filter)"),
                (0x503, "Flash (TN-A1 filter)"),
                (0x504, "Flash (TN-A2 filter)"),
                (0x600, "Sodium Vapor Lamps"),
            ]),
        ]),
        tag(24, "WBAdjTemperature", &[Format("int16u")]),
        tag(37, "WBAdjTint", &[Format("int32s")]),
    ],
    ..TableDef::binary_rw("NikonCapture::WBAdjData")
};
