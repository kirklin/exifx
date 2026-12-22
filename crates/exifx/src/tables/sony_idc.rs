// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Sony IDC information.

use super::print_date;
use super::def::{key, tag, Base, Data, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::sony_idc::extract_previews;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Extract IDC preview images as composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[key("IDCPreviewImage", "", &[
        Group2("Preview"),
        Require(&[(0, "IDCPreviewStart"), (1, "IDCPreviewLength")]),
        RawConv(|v, cx| {
            cx.use_groups_of(v);
            extract_previews(cx).map(binary).into()
        }),
    ])],
    ..TableDef::new("SonyIDC::Composite")
};

/// Sony IDC tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    more: &[("SET_GROUP1", Data::Int(1))],
    tags: &[
        tag(0x0201, "IDCPreviewStart", &[
            Permanent,
            Protected(2),
            Writable("int32u"),
            DataTag("IDCPreview"),
            IsOffset,
            OffsetPair(514),
        ]),
        tag(0x0202, "IDCPreviewLength", &[
            Permanent,
            Protected(2),
            Writable("int32u"),
            DataTag("IDCPreview"),
            OffsetPair(513),
        ]),
        tag(0x8000, "IDCCreativeStyle", &[
            Permanent,
            Writable("int32u"),
            PrintMap(&[
                (1, "Camera Setting"),
                (2, "Standard"),
                (3, "Real"),
                (4, "Vivid"),
                (5, "Adobe RGB"),
                (6, "A100 Standard"),
                (7, "Neutral"),
                (8, "Portrait"),
                (9, "Landscape"),
                (10, "Clear"),
                (11, "Deep"),
                (12, "Light"),
                (13, "Sunset"),
                (14, "Night View"),
                (15, "Autumn Leaves"),
                (16, "B&W"),
                (17, "Sepia"),
            ]),
        ]),
        tag(0x8001, "CreativeStyleWasChanged", &[Permanent, Writable("int32u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x8002, "PresetWhiteBalance", &[
            Permanent,
            Writable("int32u"),
            PrintMap(&[
                (1, "Camera Setting"),
                (2, "Color Temperature"),
                (3, "Specify Gray Point"),
                (4, "Daylight"),
                (5, "Cloudy"),
                (6, "Shade"),
                (7, "Cool White Fluorescent"),
                (8, "Day Light Fluorescent"),
                (9, "Day White Fluorescent"),
                (10, "Warm White Fluorescent"),
                (11, "Tungsten"),
                (12, "Flash"),
                (13, "Auto"),
            ]),
        ]),
        tag(0x8013, "ColorTemperatureAdj", &[Permanent, Writable("int16u")]),
        tag(0x8014, "PresetWhiteBalanceAdj", &[Permanent, Writable("int32s")]),
        tag(0x8015, "ColorCorrection", &[Permanent, Writable("int32s")]),
        tag(0x8016, "SaturationAdj", &[Permanent, Writable("int32s")]),
        tag(0x8017, "ContrastAdj", &[Permanent, Writable("int32s")]),
        tag(0x8018, "BrightnessAdj", &[
            Permanent,
            Writable("int32s"),
            PrintConv(|v, _| sprintf!("%.2f", v / 300)),
            PrintConvInv(|v, _| v * 300),
        ]),
        tag(0x8019, "HueAdj", &[Permanent, Writable("int32s")]),
        tag(0x801a, "SharpnessAdj", &[Permanent, Writable("int32s")]),
        tag(0x801b, "SharpnessOvershoot", &[Permanent, Writable("int32s")]),
        tag(0x801c, "SharpnessUndershoot", &[Permanent, Writable("int32s")]),
        tag(0x801d, "SharpnessThreshold", &[Permanent, Writable("int32s")]),
        tag(0x801e, "NoiseReductionMode", &[Permanent, Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x8021, "GrayPoint", &[Permanent, Count(4), Writable("int16u")]),
        tag(0x8022, "D-RangeOptimizerMode", &[
            Permanent,
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Manual")]),
        ]),
        tag(0x8023, "D-RangeOptimizerValue", &[Permanent, Writable("int32s")]),
        tag(0x8024, "D-RangeOptimizerHighlight", &[Permanent, Writable("int32s")]),
        tag(0x8026, "HighlightColorDistortReduct", &[
            Permanent,
            Writable("int16u"),
            PrintMap(&[(0, "Standard"), (1, "Advanced")]),
        ]),
        tag(0x8027, "NoiseReductionValue", &[
            Permanent,
            Writable("int32s"),
            ValueConv(|v, _| (v + 100) / 2),
            ValueConvInv(|v, _| v * 2 - 100),
        ]),
        tag(0x8028, "EdgeNoiseReduction", &[
            Permanent,
            Writable("int32s"),
            ValueConv(|v, _| (v + 100) / 2),
            ValueConvInv(|v, _| v * 2 - 100),
        ]),
        tag(0x8029, "ColorNoiseReduction", &[
            Permanent,
            Writable("int32s"),
            ValueConv(|v, _| (v + 100) / 2),
            ValueConvInv(|v, _| v * 2 - 100),
        ]),
        tag(0x802d, "D-RangeOptimizerShadow", &[Permanent, Writable("int32s")]),
        tag(0x8030, "PeripheralIllumCentralRadius", &[Permanent, Writable("int32s")]),
        tag(0x8031, "PeripheralIllumCentralValue", &[Permanent, Writable("int32s")]),
        tag(0x8032, "PeripheralIllumPeriphValue", &[Permanent, Writable("int32s")]),
        tag(0x8040, "DistortionCompensation", &[
            Permanent,
            Writable("int32s"),
            PrintMap(&[(-1, "n/a"), (1, "On"), (2, "Off")]),
        ]),
        tag(0x9000, "ToneCurveBrightnessX", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9001, "ToneCurveRedX", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9002, "ToneCurveGreenX", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9003, "ToneCurveBlueX", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9004, "ToneCurveBrightnessY", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9005, "ToneCurveRedY", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9006, "ToneCurveGreenY", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x9007, "ToneCurveBlueY", &[Permanent, Count(-1), Writable("int16u")]),
        tag(0x900d, "ChromaticAberrationCorrection", &[
            Permanent,
            Writable("int32s"),
            PrintMap(&[(1, "On"), (2, "Off")]),
        ]),
        tag(0x900e, "InclinationCorrection", &[Permanent, Writable("int32u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x900f, "InclinationAngle", &[
            Permanent,
            Writable("int32s"),
            PrintConv(|v, _| sprintf!("%.1f deg", v / 1000)),
            PrintConvInv(|v, _| to_float(v) * 1000),
        ]),
        tag(0x9010, "Cropping", &[Permanent, Writable("int32u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x9011, "CropArea", &[Permanent, Count(4), Writable("int32u")]),
        tag(0x9012, "PreviewImageSize", &[Permanent, Count(2), Writable("int32u")]),
        tag(0x9013, "PxShiftPeriphEdgeNR", &[Permanent, Writable("int32s"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x9014, "PxShiftPeriphEdgeNRValue", &[
            Permanent,
            Writable("int32s"),
            PrintConv(|v, _| sprintf!("%.1f", v / 10)),
            PrintConvInv(|v, _| v * 10),
        ]),
        tag(0x9017, "WhitesAdj", &[Permanent, Writable("int32s")]),
        tag(0x9018, "BlacksAdj", &[Permanent, Writable("int32s")]),
        tag(0x9019, "HighlightsAdj", &[Permanent, Writable("int32s")]),
        tag(0x901a, "ShadowsAdj", &[Permanent, Writable("int32s")]),
        tag(0xd000, "CurrentVersion", &[Permanent, Writable("int32u")]),
        tag(0xd001, "VersionIFD", &[
            Group1("Version0"),
            Permanent,
            SubDirectory(&SubDir {
                dir_name: "Version0",
                start: Some(Start::Offset(0)),
                base: Some(Base::Start(0)),
                max_subdirs: Some(20),
                more: &[("RelativeBase", Data::Int(1))],
                ..SubDir::of(&MAIN)
            }),
            SubIfd(1),
        ]),
        tag(0xd100, "VersionCreateDate", &[
            Group2("Time"),
            Permanent,
            Writable("string"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0xd101, "VersionModifyDate", &[
            Group2("Time"),
            Permanent,
            Writable("string"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
    ],
    ..TableDef::new("SonyIDC::Main")
};
