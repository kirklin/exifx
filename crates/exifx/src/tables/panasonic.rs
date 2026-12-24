// SPDX-License-Identifier: GPL-3.0-or-later
//! Panasonic/Leica maker notes tags.

use super::{canon, exif, panasonic_raw, print_date, print_im, Cx};
use super::def::{choice, id, info, key, tag, Base, Data, Lookup, Names, Namespace, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::modules::require;
use crate::engine::tiff::process_exif;
use crate::formats::exif::{convert_fraction, print_fraction};
use crate::formats::panasonic::{lens_type_conv_inv, process_leica_leic, white_balance_conv};
use crate::formats::xmp::process_xmp;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Conversions for ShootingMode and SceneMode.
pub static SHOOTING_MODE: Names = &[
    (1, "Normal"),
    (2, "Portrait"),
    (3, "Scenery"),
    (4, "Sports"),
    (5, "Night Portrait"),
    (6, "Program"),
    (7, "Aperture Priority"),
    (8, "Shutter Priority"),
    (9, "Macro"),
    (10, "Spot"),
    (11, "Manual"),
    (12, "Movie Preview"),
    (13, "Panning"),
    (14, "Simple"),
    (15, "Color Effects"),
    (16, "Self Portrait"),
    (17, "Economy"),
    (18, "Fireworks"),
    (19, "Party"),
    (20, "Snow"),
    (21, "Night Scenery"),
    (22, "Food"),
    (23, "Baby"),
    (24, "Soft Skin"),
    (25, "Candlelight"),
    (26, "Starry Night"),
    (27, "High Sensitivity"),
    (28, "Panorama Assist"),
    (29, "Underwater"),
    (30, "Beach"),
    (31, "Aerial Photo"),
    (32, "Sunset"),
    (33, "Pet"),
    (34, "Intelligent ISO"),
    (35, "Clipboard"),
    (36, "High Speed Continuous Shooting"),
    (37, "Intelligent Auto"),
    (39, "Multi-aspect"),
    (41, "Transform"),
    (42, "Flash Burst"),
    (43, "Pin Hole"),
    (44, "Film Grain"),
    (45, "My Color"),
    (46, "Photo Frame"),
    (48, "Movie"),
    (51, "HDR"),
    (52, "Peripheral Defocus"),
    (55, "Handheld Night Shot"),
    (57, "3D"),
    (59, "Creative Control"),
    (60, "Intelligent Auto Plus"),
    (62, "Panorama"),
    (63, "Glass Through"),
    (64, "HDR"),
    (66, "Digital Filter"),
    (67, "Clear Portrait"),
    (68, "Silky Skin"),
    (69, "Backlit Softness"),
    (70, "Clear in Backlight"),
    (71, "Relaxing Tone"),
    (72, "Sweet Child's Face"),
    (73, "Distinct Scenery"),
    (74, "Bright Blue Sky"),
    (75, "Romantic Sunset Glow"),
    (76, "Vivid Sunset Glow"),
    (77, "Glistening Water"),
    (78, "Clear Nightscape"),
    (79, "Cool Night Sky"),
    (80, "Warm Glowing Nightscape"),
    (81, "Artistic Nightscape"),
    (82, "Glittering Illuminations"),
    (83, "Clear Night Portrait"),
    (84, "Soft Image of a Flower"),
    (85, "Appetizing Food"),
    (86, "Cute Dessert"),
    (87, "Freeze Animal Motion"),
    (88, "Clear Sports Shot"),
    (89, "Monochrome"),
    (90, "Creative Control"),
    (92, "Handheld Night Shot"),
];

/// M9 frame selector bits for each lens 1 = towards lens = 28/90mm or 21mm or Adapter (or Elmarit-M 135mm f/2.8) 2 =
/// away from lens = 24/35mm (or 35/135mm on the M9) 3 = middle position = 50/75mm or 18mm.
pub static FRAME_SELECTOR_BITS: &[(i64, i64)] = &[
    (1, 1),
    (3, 1),
    (4, 1),
    (5, 3),
    (6, 2),
    (7, 1),
    (9, 1),
    (16, 1),
    (23, 3),
    (24, 1),
    (25, 2),
    (26, 1),
    (27, 1),
    (28, 1),
    (29, 2),
    (30, 2),
    (31, 3),
    (32, 3),
    (33, 3),
    (34, 3),
    (35, 3),
    (36, 3),
    (37, 1),
    (38, 1),
    (39, 1),
    (40, 1),
    (42, 1),
    (43, 2),
    (44, 3),
    (45, 3),
    (46, 1),
    (47, 1),
    (48, 2),
    (49, 3),
    (50, 2),
    (51, 1),
    (52, 3),
    (53, 2),
];

/// AF configuration.
pub static AF_CONFIGURATION: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Leica_AFConfiguration"),
    tags: &[
        tag(0, "AFMode", &[PrintMap(&[
            (0, "MF"),
            (1, "1-Point"),
            (3, "Multi-Point"),
            (4, "Touch AF"),
            (5, "Touch AF + Release"),
            (6, "Face Detection"),
            (7, "Field"),
            (9, "Tracking"),
            (10, "Zone"),
            (13, "Eye/Face/Body Detection"),
            (14, "Animal Detect"),
            (15, "Spot/Field"),
            (16, "Zone/Multi-Field"),
        ])]),
        tag(1, "FocusRange", &[PrintMap(&[(0, "Standard"), (1, "Macro")])]),
        tag(2, "AFDetection", &[PrintMap(&[
            (0, "n/a"),
            (1, "Human (Eye/Face/Body)"),
            (2, "Human (Eye/Face)"),
            (3, "Animal (Body)"),
            (4, "Animal (Eye/Body)"),
            (6, "Car"),
            (7, "Car (Parts)"),
        ])]),
        tag(3, "FocusMode", &[PrintMap(&[(0, "MF"), (1, "AF-S"), (2, "AF-C"), (4, "iAF")])]),
    ],
    ..TableDef::binary_rw("Panasonic::AFConfiguration")
};

/// Panasonic Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[key("AdvancedSceneMode", "", &[
        Require(&[(0, "Model"), (1, "SceneMode"), (2, "AdvancedSceneType")]),
        ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1], " ", cx.val[2]]),
        PrintLookup(&Lookup {
            texts: &[
                ("0 1", "Off"),
                ("18 1", "High Sensitivity"),
                ("2 2", "Outdoor Portrait"),
                ("2 3", "Indoor Portrait"),
                ("2 4", "Creative Portrait"),
                ("20 1", "Fireworks"),
                ("21 2", "Illuminations"),
                ("21 4", "Creative Night Scenery"),
                ("26 1", "High-speed Burst (shot 1)"),
                ("27 1", "High-speed Burst (shot 2)"),
                ("29 1", "Snow"),
                ("3 2", "Nature"),
                ("3 3", "Architecture"),
                ("3 4", "Creative Scenery"),
                ("30 1", "Starry Sky"),
                ("31 1", "Beach"),
                ("36 1", "High-speed Burst (shot 3)"),
                ("39 1", "Aerial Photo / Underwater / Multi-aspect"),
                ("4 2", "Outdoor Sports"),
                ("4 3", "Indoor Sports"),
                ("4 4", "Creative Sports"),
                ("45 10", "Elegant"),
                ("45 12", "Monochrome"),
                ("45 13", "Dynamic Art"),
                ("45 14", "Silhouette"),
                ("45 2", "Cinema"),
                ("45 7", "Expressive"),
                ("45 8", "Retro"),
                ("45 9", "Pure"),
                ("51 2", "HDR Art"),
                ("51 3", "HDR B&W"),
                ("59 1", "Expressive"),
                ("59 10", "Toy Effect"),
                ("59 11", "Dynamic Monochrome"),
                ("59 12", "Soft"),
                ("59 2", "Retro"),
                ("59 3", "High Key"),
                ("59 4", "Sepia"),
                ("59 5", "High Dynamic"),
                ("59 6", "Miniature"),
                ("59 9", "Low Key"),
                ("66 1", "Impressive Art"),
                ("66 2", "Cross Process"),
                ("66 3", "Color Select"),
                ("66 4", "Star"),
                ("9 2", "Flower"),
                ("9 3", "Objects"),
                ("9 4", "Creative Macro"),
                ("90 10", "Silky Monochrome"),
                ("90 3", "Old Days"),
                ("90 4", "Sunshine"),
                ("90 5", "Bleach Bypass"),
                ("90 6", "Toy Pop"),
                ("90 7", "Fantasy"),
                ("90 8", "Monochrome"),
                ("90 9", "Rough Monochrome"),
                ("92 1", "Handheld Night Shot"),
                ("DMC-TZ40 90 1", "Expressive"),
                ("DMC-TZ40 90 10", "Toy Effect"),
                ("DMC-TZ40 90 11", "Dynamic Monochrome"),
                ("DMC-TZ40 90 12", "Soft"),
                ("DMC-TZ40 90 2", "Retro"),
                ("DMC-TZ40 90 3", "High Key"),
                ("DMC-TZ40 90 4", "Sepia"),
                ("DMC-TZ40 90 5", "High Dynamic"),
                ("DMC-TZ40 90 6", "Miniature"),
                ("DMC-TZ40 90 9", "Low Key"),
            ],
            other: Some(advanced_scene),
            ..Lookup::EMPTY
        }),
    ])],
    ..TableDef::new("Panasonic::Composite")
};

/// Leica XMP Digital Shift Assistant tags.
pub static DSA: TableDef = TableDef {
    groups: ["XMP", "XMP-xmpDSA", "Image"],
    process: Some(process_xmp),
    namespace: Namespace::Prefix("xmpDSA"),
    writable: "string",
    more: &[("AVOID", Data::Int(1)), ("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("ApplyAutomatically", "", &[Writable("boolean")]),
        key("CorrectionAlreadyApplied", "", &[Writable("boolean")]),
        key("FocalLength35mm", "", &[Writable("real")]),
        key("NormalizedCropCorners", "", &[List("Seq"), Writable("real")]),
        key("PitchAngle", "", &[Writable("real")]),
        key("RollAngle", "", &[Writable("real")]),
        key("ScalingFactorHeight", "", &[Writable("real")]),
        key("TargetAspectRatio", "", &[Writable("real")]),
        key("ValidCropCorners", "", &[Writable("boolean")]),
        key("Version", "", &[]),
    ],
    ..TableDef::new("Panasonic::DSA")
};

/// Leica lens types.
pub static LEICA_LENS_TYPES: Lookup = Lookup {
    numbers: &[
        (1, "Elmarit-M 21mm f/2.8"),
        (3, "Elmarit-M 28mm f/2.8 (III)"),
        (4, "Tele-Elmarit-M 90mm f/2.8 (II)"),
        (5, "Summilux-M 50mm f/1.4 (II)"),
        (6, "Summicron-M 35mm f/2 (IV)"),
        (7, "Summicron-M 90mm f/2 (II)"),
        (9, "Elmarit-M 135mm f/2.8 (I/II)"),
        (11, "Summaron-M 28mm f/5.6"),
        (12, "Thambar-M 90mm f/2.2"),
        (16, "Tri-Elmar-M 16-18-21mm f/4 ASPH."),
        (23, "Summicron-M 50mm f/2 (III)"),
        (24, "Elmarit-M 21mm f/2.8 ASPH."),
        (25, "Elmarit-M 24mm f/2.8 ASPH."),
        (26, "Summicron-M 28mm f/2 ASPH."),
        (27, "Elmarit-M 28mm f/2.8 (IV)"),
        (28, "Elmarit-M 28mm f/2.8 ASPH."),
        (29, "Summilux-M 35mm f/1.4 ASPH."),
        (30, "Summicron-M 35mm f/2 ASPH."),
        (31, "Noctilux-M 50mm f/1"),
        (32, "Summilux-M 50mm f/1.4 ASPH."),
        (33, "Summicron-M 50mm f/2 (IV, V)"),
        (34, "Elmar-M 50mm f/2.8"),
        (35, "Summilux-M 75mm f/1.4"),
        (36, "Apo-Summicron-M 75mm f/2 ASPH."),
        (37, "Apo-Summicron-M 90mm f/2 ASPH."),
        (38, "Elmarit-M 90mm f/2.8"),
        (39, "Macro-Elmar-M 90mm f/4"),
        (40, "Macro-Adapter M"),
        (41, "Apo-Summicron-M 50mm f/2 ASPH."),
        (42, "Tri-Elmar-M 28-35-50mm f/4 ASPH."),
        (43, "Summarit-M 35mm f/2.5"),
        (44, "Summarit-M 50mm f/2.5"),
        (45, "Summarit-M 75mm f/2.5"),
        (46, "Summarit-M 90mm f/2.5"),
        (47, "Summilux-M 21mm f/1.4 ASPH."),
        (48, "Summilux-M 24mm f/1.4 ASPH."),
        (49, "Noctilux-M 50mm f/0.95 ASPH."),
        (50, "Elmar-M 24mm f/3.8 ASPH."),
        (51, "Super-Elmar-M 21mm f/3.4 Asph"),
        (52, "Apo-Telyt-M 18mm f/3.8 ASPH."),
        (53, "Apo-Telyt-M 135mm f/3.4"),
        (58, "Noctilux-M 75mm f/1.25 ASPH."),
    ],
    texts: &[
        ("0 0", "Uncoded lens"),
        ("16 1", "Tri-Elmar-M 16-18-21mm f/4 ASPH. (at 16mm)"),
        ("16 2", "Tri-Elmar-M 16-18-21mm f/4 ASPH. (at 18mm)"),
        ("16 3", "Tri-Elmar-M 16-18-21mm f/4 ASPH. (at 21mm)"),
        ("29 0", "Summilux-M 35mm f/1.4 ASPHERICAL"),
        ("31 0", "Noctilux-M 50mm f/1.2"),
        ("39 0", "Tele-Elmar-M 135mm f/4 (II)"),
        ("41 3", "Apo-Summicron-M 50mm f/2 ASPH."),
        ("42 1", "Tri-Elmar-M 28-35-50mm f/4 ASPH. (at 28mm)"),
        ("42 2", "Tri-Elmar-M 28-35-50mm f/4 ASPH. (at 35mm)"),
        ("42 3", "Tri-Elmar-M 28-35-50mm f/4 ASPH. (at 50mm)"),
        ("51 2", "Super-Elmar-M 14mm f/3.8 Asph"),
        ("53 2", "Apo-Telyt-M 135mm f/3.4"),
        ("53 3", "Apo-Summicron-M 50mm f/2 (VI)"),
        ("6 0", "Summilux-M 35mm f/1.4"),
        ("9 0", "Apo-Telyt-M 135mm f/3.4"),
    ],
    other: Some(|v, inverse, names| {
        // (the second number isn't needed for most lenses)
        let first = re!(" .*").changed(v, "").filter(|_| !inverse);
        first.and_then(|v| names.look_up(&v)).into()
    }),
    ..Lookup::EMPTY
};

pub static DATA1: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Leica_Data1"),
    tags: &[tag(22, "LensType", &[
        Priority(0),
        Format("int32u"),
        ValueConv(|v, _| cat![v >> 2 & 0xffff, " ", v & 0x3]),
        ValueConvInv(|v, _| lens_type_conv_inv(v)),
        PrintLookup(&LEICA_LENS_TYPES),
    ])],
    ..TableDef::binary_rw("Panasonic::Data1")
};

pub static DATA2: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    first_entry: Some(0),
    tag_prefix: Some("Leica_Data2"),
    tags: &[],
    ..TableDef::binary("Panasonic::Data2")
};

/// Face detection position information.
pub static FACE_DET_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "NumFacePositions", &[
            Format("int16u"),
            DataMember("NumFacePositions"),
            RawConv(|v, cx| cx.keep("NumFacePositions", v)),
        ]),
        tag(1, "Face1Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("NumFacePositions") < 1, v))]),
        tag(5, "Face2Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("NumFacePositions") < 2, v))]),
        tag(9, "Face3Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("NumFacePositions") < 3, v))]),
        tag(13, "Face4Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("NumFacePositions") < 4, v))]),
        tag(17, "Face5Position", &[Format("int16u[4]"), RawConv(|v, cx| unless(cx.get("NumFacePositions") < 5, v))]),
    ],
    ..TableDef::binary_rw("Panasonic::FaceDetInfo")
};

/// Face recognition information from DMC-TZ7.
pub static FACE_REC_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "FacesRecognized", &[
            Format("int16u"),
            DataMember("FacesRecognized"),
            RawConv(|v, cx| cx.keep("FacesRecognized", v)),
        ]),
        tag(4, "RecognizedFace1Name", &[
            Format("string[20]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 1, v)),
        ]),
        tag(24, "RecognizedFace1Position", &[
            Format("int16u[4]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 1, v)),
        ]),
        tag(32, "RecognizedFace1Age", &[
            Format("string[20]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 1, v)),
        ]),
        tag(52, "RecognizedFace2Name", &[
            Format("string[20]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 2, v)),
        ]),
        tag(72, "RecognizedFace2Position", &[
            Format("int16u[4]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 2, v)),
        ]),
        tag(80, "RecognizedFace2Age", &[
            Format("string[20]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 2, v)),
        ]),
        tag(100, "RecognizedFace3Name", &[
            Format("string[20]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 3, v)),
        ]),
        tag(120, "RecognizedFace3Position", &[
            Format("int16u[4]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 3, v)),
        ]),
        tag(128, "RecognizedFace3Age", &[
            Format("string[20]"),
            RawConv(|v, cx| unless(cx.get("FacesRecognized") < 3, v)),
        ]),
    ],
    ..TableDef::binary_rw("Panasonic::FaceRecInfo")
};

/// Leica type5 FocusInfo.
pub static FOCUS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Leica_FocusInfo"),
    tags: &[
        tag(0, "FocusDistance", &[
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| if v < 65535 { cat![v, " m"] } else { "inf".into() }),
            PrintConvInv(|v, _| {
                let v = re!(" ?m$").replace(v, "");
                if let Some(v) = float(&v) { v } else { 65535.into() }
            }),
        ]),
        tag(1, "FocalLength", &[
            Priority(0),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Panasonic::FocusInfo")
};

/// Leica type2 maker notes.
pub static LEICA2: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0300, "Quality", &[Writable("int16u"), PrintMap(&[(1, "Fine"), (2, "Basic")])]),
        tag(0x0302, "UserProfile", &[
            Writable("int32u"),
            PrintMap(&[
                (1, "User Profile 1"),
                (2, "User Profile 2"),
                (3, "User Profile 3"),
                (4, "User Profile 0 (Dynamic)"),
            ]),
        ]),
        tag(0x0303, "SerialNumber", &[
            Writable("int32u"),
            PrintConv(|v, _| sprintf!("%.7d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0304, "WhiteBalance", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[
                    (0, "Auto or Manual"),
                    (1, "Daylight"),
                    (2, "Fluorescent"),
                    (3, "Tungsten"),
                    (4, "Flash"),
                    (10, "Cloudy"),
                    (11, "Shade"),
                ],
                other: Some(|v, inverse, _| white_balance_conv(v, inverse)),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0310, "LensType", &[
            Writable("int32u"),
            ValueConv(|v, _| cat![v >> 2, " ", v & 0x3]),
            ValueConvInv(|v, _| lens_type_conv_inv(v)),
            PrintLookup(&LEICA_LENS_TYPES),
        ]),
        tag(0x0311, "ExternalSensorBrightnessValue", &[
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0312, "MeasuredLV", &[
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0313, "ApproximateFNumber", &[
            Writable("rational64u"),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0320, "CameraTemperature", &[
            Writable("int32s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x0321, "ColorTemperature", &[Writable("int32u")]),
        tag(0x0322, "WBRedLevel", &[Writable("rational64u")]),
        tag(0x0323, "WBGreenLevel", &[Writable("rational64u")]),
        tag(0x0324, "WBBlueLevel", &[Writable("rational64u")]),
        tag(0x0325, "UV-IRFilterCorrection", &[
            Description("UV/IR Filter Correction"),
            Writable("int32u"),
            PrintMap(&[(0, "Not Active"), (1, "Active")]),
        ]),
        tag(0x0330, "CCDVersion", &[Writable("int32u")]),
        tag(0x0331, "CCDBoardVersion", &[Writable("int32u")]),
        tag(0x0332, "ControllerBoardVersion", &[Writable("int32u")]),
        tag(0x0333, "M16CVersion", &[Writable("int32u")]),
        tag(0x0340, "ImageIDNumber", &[Writable("int32u")]),
    ],
    ..TableDef::new("Panasonic::Leica2")
};

/// Leica type3 maker notes.
pub static LEICA3: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x000b, "SerialInfo", &[SubTable(&SERIAL_INFO)]),
        tag(0x000d, "WB_RGBLevels", &[Count(3), Writable("int16u")]),
    ],
    ..TableDef::new("Panasonic::Leica3")
};

/// Leica type4 maker notes (M9)
pub static LEICA4: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x3000, "Subdir3000", &[SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&SUBDIR) })]),
        tag(0x3100, "Subdir3100", &[SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&SUBDIR) })]),
        tag(0x3400, "Subdir3400", &[SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&SUBDIR) })]),
        tag(0x3900, "Subdir3900", &[SubDirectory(&SubDir { byte_order: "Unknown", ..SubDir::of(&SUBDIR) })]),
    ],
    ..TableDef::new("Panasonic::Leica4")
};

/// Leica type5 maker notes (X1)
pub static LEICA5: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    priority: Some(0),
    tags: &[
        tag(0x0303, "LensType", &[DataCondition(|cx| cx.format == "string"), Writable("string")]),
        tag(0x0305, "SerialNumber", &[Writable("int32u")]),
        tag(0x0404, "AFConfiguration", &[Format("undef"), Count(4), Writable("int8u"), SubTable(&AF_CONFIGURATION)]),
        tag(0x0407, "OriginalFileName", &[Writable("string")]),
        tag(0x0408, "OriginalDirectory", &[Writable("string")]),
        tag(0x040a, "FocusInfo", &[SubTable(&FOCUS_INFO)]),
        tag(0x040d, "ExposureMode", &[
            Format("int8u"),
            Count(4),
            PrintText(&[
                ("0 0 0 0", "Program AE"),
                ("1 0 0 0", "Aperture-priority AE"),
                ("1 1 0 0", "Aperture-priority AE (1)"),
                ("2 0 0 0", "Shutter speed priority AE"),
                ("3 0 0 0", "Manual"),
            ]),
        ]),
        tag(0x0410, "ShotInfo", &[SubTable(&SHOT_INFO)]),
        tag(0x0412, "FilmMode", &[Writable("string")]),
        tag(0x0413, "WB_RGBLevels", &[Count(3), Writable("rational64u")]),
        tag(0x0418, "RawImageSize", &[Format("int16u")]),
        tag(0x041e, "AFModeSelector", &[
            Writable("int8u"),
            PrintMap(&[(0, "Tracking"), (1, "Spot"), (2, "Zone"), (3, "Field"), (4, "Field or Multi-Field")]),
        ]),
        tag(0x044d, "AFPointPosition", &[Count(2), Writable("rational64s")]),
        tag(0x0500, "InternalSerialNumber", &[
            Writable("undef"),
            PrintConv(|v, _| {
                let Some(c) = re!(r"^(.{3})(\d{2})(\d{2})(\d{2})(\d{4})").captures(v) else {
                    return v.clone();
                };
                let yr = &c[2] + (if c[2] < 70 { 2000 } else { 1900 });
                cat!["(", c[1], ") ", yr, ":", c[3], ":", c[4], " no. ", c[5]]
            }),
            PrintConvInv(|v, _| {
                let t = v.tr("A-Z0-9", "", "dc");
                re!("(.{3})(19|20)").replace(&t, "$1")
            }),
        ]),
        tag(0x05ff, "CameraIFD", &[
            DataCondition(|cx| re!(r"^(II\x2a\x00\x08\x00\x00\x00|MM\x00\x2a\x00\x00\x00\x08)").is_match(cx.data)),
            SubDirectory(&SubDir {
                base: Some(Base::Start(0)),
                process: Some(process_exif),
                ..SubDir::of(&panasonic_raw::CAMERA_IFD)
            }),
        ]),
    ],
    ..TableDef::new("Panasonic::Leica5")
};

/// Leica type6 maker notes (S2)
pub static LEICA6: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0300, "PreviewImage", &[
            Group2("Preview"),
            Writable("undef"),
            ChangeBase(|start, position| start + position - 8),
            DataTag("PreviewImage"),
            WriteCheck(|v, _| unless(re!(r"^(none|\xff\xd8\xff)").is_match(v), "Not a valid image")),
            RawConv(|v, cx| {
                if v.starts_with("Binary") {
                    return binary(v);
                }
                if v.starts_with(b"\xff\xd8\xff") {
                    return binary(v);
                }
                if v != "none" {
                    cx.set("PreviewError", 1);
                }
                Undef
            }),
            ValueConvInv(|v, _| v.truthy_or("none")),
        ]),
        tag(0x0301, "UnknownBlock", &[Unknown, Binary, Drop(1)]),
        tag(0x0303, "LensType", &[
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x0304, "FocusDistance", &[Writable("int32u")]),
        tag(0x0311, "ExternalSensorBrightnessValue", &[
            Condition(|cx| cx.model().contains("Typ 006")),
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0312, "MeasuredLV", &[
            Condition(|cx| cx.model().contains("Typ 006")),
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0320, "FirmwareVersion", &[
            Condition(|cx| cx.model().contains("Typ 006")),
            Count(4),
            Writable("int8u"),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0x0321, "LensSerialNumber", &[
            Condition(|cx| cx.model().contains("Typ 006")),
            Writable("int32u"),
            PrintConv(|v, _| sprintf!("%.10d", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
    ],
    ..TableDef::new("Panasonic::Leica6")
};

/// Leica type9 maker notes (S)
pub static LEICA9: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0304, "FocusDistance", &[Writable("int32u")]),
        tag(0x0311, "ExternalSensorBrightnessValue", &[
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0312, "MeasuredLV", &[
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x034c, "UserProfile", &[Writable("string")]),
        tag(0x0359, "ISOSelected", &[
            Writable("int32s"),
            PrintLookup(&Lookup { numbers: &[(0, "Auto")], other: Some(|v, _, _| v.clone()), ..Lookup::EMPTY }),
        ]),
        tag(0x035a, "FNumber", &[
            Writable("int32s"),
            ValueConv(|v, _| v / 1000),
            ValueConvInv(|v, _| v * 1000),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x035b, "CorrelatedColorTemp", &[Writable("int16u")]),
        tag(0x035c, "ColorTint", &[Writable("int16s")]),
        tag(0x035d, "WhitePoint", &[Count(2), Writable("rational64u")]),
        tag(0x0370, "LensProfileName", &[Writable("string")]),
    ],
    ..TableDef::new("Panasonic::Leica9")
};

pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0001, "ImageQuality", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "TIFF"),
                (2, "High"),
                (3, "Normal"),
                (6, "Very High"),
                (7, "RAW"),
                (9, "Motion Picture"),
                (11, "Full HD Movie"),
                (12, "4k Movie"),
            ]),
        ]),
        tag(0x0002, "FirmwareVersion", &[
            Writable("undef"),
            ValueConv(
                |v, _| if re!(r"[\x00-\x2f]").is_match(v) { unpack("C*", v).join(" ") } else { v.clone() },
            ),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if re!(r"(\d+ ){3}\d+").is_match(&v) {
                    v = pack!("C*", v.words());
                }
                if v.len() != 4 {
                    warn("Version must be 4 numbers\n");
                }
                v
            }),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0x0003, "WhiteBalance", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Auto"),
                (2, "Daylight"),
                (3, "Cloudy"),
                (4, "Incandescent"),
                (5, "Manual"),
                (8, "Flash"),
                (10, "Black & White"),
                (11, "Manual 2"),
                (12, "Shade"),
                (13, "Kelvin"),
                (14, "Manual 3"),
                (15, "Manual 4"),
                (19, "Auto (cool)"),
            ]),
        ]),
        tag(0x0007, "FocusMode", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Auto"),
                (2, "Manual"),
                (4, "Auto, Focus button"),
                (5, "Auto, Continuous"),
                (6, "AF-S"),
                (7, "AF-C"),
                (8, "AF-F"),
            ]),
        ]),
        choice(id(0x000f), &[
            info("AFAreaMode", &[
                Condition(|cx| re!(r"DMC-FZ10\b").is_match(cx.model())),
                Count(2),
                Writable("int8u"),
                PrintText(&[("0 1", "Spot Mode On"), ("0 16", "Spot Mode Off")]),
            ]),
            info("AFAreaMode", &[
                Count(2),
                Writable("int8u"),
                PrintLookup(&Lookup {
                    numbers: &[(16, "Normal?")],
                    texts: &[
                        ("0 1", "9-area"),
                        ("0 16", "3-area (high speed)"),
                        ("0 225", "225-area"),
                        ("0 23", "23-area"),
                        ("0 49", "49-area"),
                        ("1 0", "Spot Focusing"),
                        ("1 1", "5-area"),
                        ("128 0", "Pinpoint focus"),
                        ("16 0", "1-area"),
                        ("16 16", "1-area (high speed)"),
                        ("16 225", "225-area 2"),
                        ("16 32", "1-area +"),
                        ("17 0", "Full Area"),
                        ("240 0", "Tracking"),
                        ("32 0", "Tracking"),
                        ("32 1", "3-area (left)?"),
                        ("32 16", "Zone"),
                        ("32 18", "Zone (horizontal/vertical)"),
                        ("32 2", "3-area (center)?"),
                        ("32 3", "3-area (right)?"),
                        ("64 0", "Face Detect"),
                        ("64 1", "Face Detect (animal detect on)"),
                        ("64 2", "Face Detect (animal detect off)"),
                    ],
                    ..Lookup::EMPTY
                }),
            ]),
        ]),
        tag(0x001a, "ImageStabilization", &[
            Writable("int16u"),
            PrintMap(&[
                (2, "On, Optical"),
                (3, "Off"),
                (4, "On, Mode 2"),
                (5, "On, Optical Panning"),
                (6, "On, Body-only"),
                (7, "On, Body-only Panning"),
                (9, "Dual IS"),
                (10, "Dual IS Panning"),
                (11, "Dual2 IS"),
                (12, "Dual2 IS Panning"),
            ]),
        ]),
        tag(0x001c, "MacroMode", &[
            Writable("int16u"),
            PrintMap(&[(1, "On"), (2, "Off"), (257, "Tele-Macro"), (513, "Macro Zoom")]),
        ]),
        tag(0x001f, "ShootingMode", &[Writable("int16u"), PrintMap(SHOOTING_MODE)]),
        tag(0x0020, "Audio", &[Writable("int16u"), PrintMap(&[(1, "Yes"), (2, "No"), (3, "Stereo")])]),
        tag(0x0021, "DataDump", &[Binary, NotWritable]),
        tag(0x0023, "WhiteBalanceBias", &[
            Format("int16s"),
            Writable("int16s"),
            ValueConv(|v, _| v / 3),
            ValueConvInv(|v, _| v * 3),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x0024, "FlashBias", &[
            Format("int16s"),
            Writable("int16s"),
            ValueConv(|v, _| v / 3),
            ValueConvInv(|v, _| v * 3),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x0025, "InternalSerialNumber", &[
            Count(16),
            Writable("undef"),
            PrintConv(|v, _| {
                let Some(c) = re!(r"^([A-Z][0-9A-Z]{2})(\d{2})(\d{2})(\d{2})(\d{4})").captures(v) else {
                    return v.clone();
                };
                let yr = &c[2] + (if c[2] < 70 { 2000 } else { 1900 });
                cat!["(", c[1], ") ", yr, ":", c[3], ":", c[4], " no. ", c[5]]
            }),
            PrintConvInv(|v, _| {
                let t = v.tr("A-Z0-9", "", "dc");
                re!("(.{3})(19|20)").replace(&t, "$1")
            }),
        ]),
        tag(0x0026, "PanasonicExifVersion", &[Writable("undef")]),
        tag(0x0027, "VideoFrameRate", &[
            Writable("int16u"),
            PrintLookup(&Lookup { numbers: &[(0, "n/a")], other: Some(|v, _, _| v.clone()), ..Lookup::EMPTY }),
        ]),
        tag(0x0028, "ColorEffect", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Off"),
                (2, "Warm"),
                (3, "Cool"),
                (4, "Black & White"),
                (5, "Sepia"),
                (6, "Happy"),
                (8, "Vivid"),
            ]),
        ]),
        tag(0x0029, "TimeSincePowerOn", &[
            Writable("int32u"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(time_since_power_on),
            PrintConvInv(|v, _| {
                // (there may be only some of the numbers)
                let parts = re!(r"\d+(?:\.\d*)?").find_all(v);
                let units = [24 * 3600, 3600, 60, 1].into_iter().skip(4usize.saturating_sub(parts.len()));
                parts.iter().zip(units).fold(0.into(), |seconds, (n, unit)| seconds + n * unit)
            }),
        ]),
        tag(0x002a, "BurstMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "On"),
                (2, "Auto Exposure Bracketing (AEB)"),
                (3, "Focus Bracketing"),
                (4, "Unlimited"),
                (8, "White Balance Bracketing"),
                (17, "On (with flash)"),
                (18, "Aperture Bracketing"),
            ]),
        ]),
        tag(0x002b, "SequenceNumber", &[Writable("int32u")]),
        choice(id(0x002c), &[
            info("ContrastMode", &[
                Condition(|cx| {
                    !re!(r"^DMC-(FX10|G1|L1|L10|LC80|GF\d+|G2|TZ10|ZS7)$").is_match(cx.model())
                        && !cx.model().starts_with("DC-")
                }),
                Writable("int16u"),
                PrintHex,
                PrintMap(&[
                    (0, "Normal"),
                    (1, "Low"),
                    (2, "High"),
                    (5, "Normal 2"),
                    (6, "Medium Low"),
                    (7, "Medium High"),
                    (0xd, "High Dynamic"),
                    (0x18, "Dynamic Range (film-like)"),
                    (0x2e, "Match Filter Effects Toy"),
                    (0x37, "Match Photo Style L. Monochrome"),
                    (0x100, "Low"),
                    (0x110, "Normal"),
                    (0x120, "High"),
                ]),
            ]),
            info("ContrastMode", &[
                Condition(|cx| re!(r"^DMC-(GF\d+|G2)$").is_match(cx.model())),
                Writable("int16u"),
                PrintMap(&[
                    (0, "-2"),
                    (1, "-1"),
                    (2, "Normal"),
                    (3, "+1"),
                    (4, "+2"),
                    (5, "Normal 2"),
                    (7, "Nature (Color Film)"),
                    (9, "Expressive"),
                    (12, "Smooth (Color Film) or Pure (My Color)"),
                    (17, "Dynamic (B&W Film)"),
                    (22, "Smooth (B&W Film)"),
                    (25, "High Dynamic"),
                    (26, "Retro"),
                    (27, "Dynamic (Color Film)"),
                    (28, "Low Key"),
                    (29, "Toy Effect"),
                    (32, "Vibrant (Color Film) or Expressive (My Color)"),
                    (33, "Elegant (My Color)"),
                    (37, "Nostalgic (Color Film)"),
                    (41, "Dynamic Art (My Color)"),
                    (42, "Retro (My Color)"),
                    (45, "Cinema"),
                    (47, "Dynamic Mono"),
                    (50, "Impressive Art"),
                    (51, "Cross Process"),
                    (100, "High Dynamic 2"),
                    (101, "Retro 2"),
                    (102, "High Key 2"),
                    (103, "Low Key 2"),
                    (104, "Toy Effect 2"),
                    (107, "Expressive 2"),
                    (112, "Sepia"),
                    (117, "Miniature"),
                    (122, "Dynamic Monochrome"),
                    (127, "Old Days"),
                    (132, "Dynamic Monochrome 2"),
                    (135, "Impressive Art 2"),
                    (136, "Cross Process 2"),
                    (137, "Toy Pop"),
                    (138, "Fantasy"),
                    (256, "Normal 3"),
                    (272, "Standard"),
                    (288, "High"),
                ]),
            ]),
            info("ContrastMode", &[
                Condition(|cx| re!("^DMC-(TZ10|ZS7)$").is_match(cx.model())),
                Writable("int16u"),
                PrintMap(&[(0, "Normal"), (1, "-2"), (2, "+2"), (5, "-1"), (6, "+1")]),
            ]),
            info("ContrastMode", &[Writable("int16u")]),
        ]),
        tag(0x002d, "NoiseReduction", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Standard"),
                (1, "Low (-1)"),
                (2, "High (+1)"),
                (3, "Lowest (-2)"),
                (4, "Highest (+2)"),
                (5, "+5"),
                (6, "+6"),
                (65531, "-5"),
                (65532, "-4"),
                (65533, "-3"),
                (65534, "-2"),
                (65535, "-1"),
            ]),
        ]),
        tag(0x002e, "SelfTimer", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off (0)"),
                (1, "Off"),
                (2, "10 s"),
                (3, "2 s"),
                (4, "10 s / 3 pictures"),
                (258, "2 s after shutter pressed"),
                (266, "10 s after shutter pressed"),
                (778, "3 photos after 10 s"),
            ]),
        ]),
        tag(0x0030, "Rotation", &[
            Writable("int16u"),
            PrintMap(&[(1, "Horizontal (normal)"), (3, "Rotate 180"), (6, "Rotate 90 CW"), (8, "Rotate 270 CW")]),
        ]),
        tag(0x0031, "AFAssistLamp", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Fired"),
                (2, "Enabled but Not Used"),
                (3, "Disabled but Required"),
                (4, "Disabled and Not Required"),
            ]),
        ]),
        tag(0x0032, "ColorMode", &[Writable("int16u"), PrintMap(&[(0, "Normal"), (1, "Natural"), (2, "Vivid")])]),
        tag(0x0033, "BabyAge", &[
            Writable("string"),
            PrintConv(|v, _| if v == "9999:99:99 00:00:00" { "(not set)".into() } else { v.clone() }),
            PrintConvInv(|v, _| if re!(r"^\d").is_match(v) { v.clone() } else { "9999:99:99 00:00:00".into() }),
        ]),
        tag(0x0034, "OpticalZoomMode", &[Writable("int16u"), PrintMap(&[(1, "Standard"), (2, "Extended")])]),
        tag(0x0035, "ConversionLens", &[
            Writable("int16u"),
            PrintMap(&[(1, "Off"), (2, "Wide"), (3, "Telephoto"), (4, "Macro")]),
        ]),
        tag(0x0036, "TravelDay", &[
            Writable("int16u"),
            PrintConv(|v, _| if v == 65535 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if let Some(c) = re!(r"(\d+)").captures(v) { c[1].clone() } else { v.clone() }),
        ]),
        tag(0x0038, "BatteryLevel", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Full"),
                (2, "Medium"),
                (3, "Low"),
                (4, "Near Empty"),
                (7, "Near Full"),
                (8, "Medium Low"),
                (256, "n/a"),
            ]),
        ]),
        tag(0x0039, "Contrast", &[Format("int16s"), Writable("int16u"), PrintLookup(&canon::SATURATION)]),
        tag(0x003a, "WorldTimeLocation", &[Writable("int16u"), PrintMap(&[(1, "Home"), (2, "Destination")])]),
        tag(0x003b, "TextStamp", &[Writable("int16u"), PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(0x003c, "ProgramISO", &[
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(-1, "n/a"), (65534, "Intelligent ISO"), (65535, "n/a")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x003d, "AdvancedSceneType", &[Writable("int16u")]),
        tag(0x003e, "TextStamp", &[Writable("int16u"), PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(0x003f, "FacesDetected", &[Writable("int16u")]),
        tag(0x0040, "Saturation", &[Format("int16s"), Writable("int16u"), PrintLookup(&canon::SATURATION)]),
        tag(0x0041, "Sharpness", &[Format("int16s"), Writable("int16u"), PrintLookup(&canon::SATURATION)]),
        tag(0x0042, "FilmMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "n/a"),
                (1, "Standard (color)"),
                (2, "Dynamic (color)"),
                (3, "Nature (color)"),
                (4, "Smooth (color)"),
                (5, "Standard (B&W)"),
                (6, "Dynamic (B&W)"),
                (7, "Smooth (B&W)"),
                (10, "Nostalgic"),
                (11, "Vibrant"),
            ]),
        ]),
        tag(0x0043, "JPEGQuality", &[
            Writable("int16u"),
            PrintMap(&[(0, "n/a (Movie)"), (2, "High"), (3, "Standard"), (6, "Very High"), (255, "n/a (RAW only)")]),
        ]),
        tag(0x0044, "ColorTempKelvin", &[Format("int16u")]),
        tag(0x0045, "BracketSettings", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "No Bracket"),
                (1, "3 Images, Sequence 0/-/+"),
                (2, "3 Images, Sequence -/0/+"),
                (3, "5 Images, Sequence 0/-/+"),
                (4, "5 Images, Sequence -/0/+"),
                (5, "7 Images, Sequence 0/-/+"),
                (6, "7 Images, Sequence -/0/+"),
            ]),
        ]),
        tag(0x0046, "WBShiftAB", &[Format("int16s"), Writable("int16u")]),
        tag(0x0047, "WBShiftGM", &[Format("int16s"), Writable("int16u")]),
        tag(0x0048, "FlashCurtain", &[Writable("int16u"), PrintMap(&[(0, "n/a"), (1, "1st"), (2, "2nd")])]),
        tag(0x0049, "LongExposureNoiseReduction", &[Writable("int16u"), PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(0x004b, "PanasonicImageWidth", &[Writable("int32u")]),
        tag(0x004c, "PanasonicImageHeight", &[Writable("int32u")]),
        tag(0x004d, "AFPointPosition", &[
            Count(2),
            Writable("rational64u"),
            PrintConv(|v, _| {
                if v == "16777216 16777216" {
                    return "none".into();
                }
                if v.starts_with("4194303.9") {
                    return "n/a".into();
                }
                let a = v.words();
                sprintf!("%.2g %.2g", a)
            }),
            PrintConvInv(|v, _| {
                if v == "none" {
                    return "16777216 16777216".into();
                }
                if v == "n/a" {
                    return "4294967295/1024 4294967295/1024".into();
                }
                v.clone()
            }),
        ]),
        tag(0x004e, "FaceDetInfo", &[SubTable(&FACE_DET_INFO), PrintConv(|v, _| Value::from(v.len()))]),
        tag(0x0051, "LensType", &[
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x0052, "LensSerialNumber", &[
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x0053, "AccessoryType", &[
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x0054, "AccessorySerialNumber", &[
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x0059, "Transform", &[
            Format("int16s"),
            Count(2),
            Writable("undef"),
            PrintText(&[
                ("-1 1", "Slim Low"),
                ("-3 2", "Slim High"),
                ("0 0", "Off"),
                ("1 1", "Stretch Low"),
                ("3 2", "Stretch High"),
            ]),
        ]),
        tag(0x005d, "IntelligentExposure", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Standard"), (3, "High")]),
        ]),
        tag(0x0060, "LensFirmwareVersion", &[
            Format("int8u"),
            Count(4),
            Writable("undef"),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0x0061, "FaceRecInfo", &[SubTable(&FACE_REC_INFO)]),
        tag(0x0062, "FlashWarning", &[
            Writable("int16u"),
            PrintMap(&[(0, "No"), (1, "Yes (flash required but disabled)")]),
        ]),
        tag(0x0063, "RecognizedFaceFlags", &[Unknown, Format("int8u"), Count(4), Writable("undef")]),
        tag(0x0065, "Title", &[Format("string"), Writable("undef")]),
        tag(0x0066, "BabyName", &[Format("string"), Writable("undef")]),
        tag(0x0067, "Location", &[Group2("Location"), Format("string"), Writable("undef")]),
        tag(0x0069, "Country", &[Group2("Location"), Format("string"), Writable("undef")]),
        tag(0x006b, "State", &[Group2("Location"), Format("string"), Writable("undef")]),
        tag(0x006d, "City", &[Group2("Location"), Format("string"), Writable("undef")]),
        tag(0x006f, "Landmark", &[Group2("Location"), Format("string"), Writable("undef")]),
        tag(0x0070, "IntelligentResolution", &[
            Writable("int8u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Standard"), (3, "High"), (4, "Extended")]),
        ]),
        tag(0x0076, "MergedImages", &[Writable("int16u")]),
        tag(0x0077, "BurstSpeed", &[Writable("int16u")]),
        tag(0x0079, "IntelligentD-Range", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Standard"), (3, "High")]),
        ]),
        tag(0x007c, "ClearRetouch", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0080, "City2", &[Group2("Location"), Format("string"), Writable("undef")]),
        tag(0x0086, "ManometerPressure", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 65535, v)),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f kPa", v)),
            PrintConvInv(|v, _| re!("(?i) ?kPa").replace(v, "")),
        ]),
        tag(0x0089, "PhotoStyle", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Standard or Custom"),
                (2, "Vivid"),
                (3, "Natural"),
                (4, "Monochrome"),
                (5, "Scenery"),
                (6, "Portrait"),
                (8, "Cinelike D"),
                (9, "Cinelike V"),
                (11, "L. Monochrome"),
                (12, "Like709"),
                (15, "L. Monochrome D"),
                (16, "Flat"),
                (17, "V-Log"),
                (18, "Cinelike D2"),
                (19, "Cinelike V2"),
                (20, "L. Monochrome S"),
                (21, "L. Classic Neo"),
                (22, "Leica Monochrome"),
            ]),
        ]),
        tag(0x008a, "ShadingCompensation", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x008b, "WBShiftIntelligentAuto", &[Format("int16s"), Writable("int16u")]),
        tag(0x008c, "AccelerometerZ", &[Format("int16s"), Writable("int16u")]),
        tag(0x008d, "AccelerometerX", &[Format("int16s"), Writable("int16u")]),
        tag(0x008e, "AccelerometerY", &[Format("int16s"), Writable("int16u")]),
        tag(0x008f, "CameraOrientation", &[
            Writable("int8u"),
            PrintMap(&[
                (0, "Normal"),
                (1, "Rotate CW"),
                (2, "Rotate 180"),
                (3, "Rotate CCW"),
                (4, "Tilt Upwards"),
                (5, "Tilt Downwards"),
            ]),
        ]),
        tag(0x0090, "RollAngle", &[
            Format("int16s"),
            Writable("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
        ]),
        tag(0x0091, "PitchAngle", &[
            Format("int16s"),
            Writable("int16u"),
            ValueConv(|v, _| -v / 10),
            ValueConvInv(|v, _| -v * 10),
        ]),
        tag(0x0092, "WBShiftCreativeControl", &[Format("int8s"), Writable("int8u")]),
        tag(0x0093, "SweepPanoramaDirection", &[
            Writable("int8u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Left to Right"),
                (2, "Right to Left"),
                (3, "Top to Bottom"),
                (4, "Bottom to Top"),
            ]),
        ]),
        tag(0x0094, "SweepPanoramaFieldOfView", &[Writable("int16u")]),
        tag(0x0096, "TimerRecording", &[
            Writable("int8u"),
            PrintMap(&[(0, "Off"), (1, "Time Lapse"), (2, "Stop-motion Animation"), (3, "Focus Bracketing")]),
        ]),
        tag(0x009d, "InternalNDFilter", &[Writable("rational64u")]),
        tag(0x009e, "HDR", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (100, "1 EV"),
                (200, "2 EV"),
                (300, "3 EV"),
                (32868, "1 EV (Auto)"),
                (32968, "2 EV (Auto)"),
                (33068, "3 EV (Auto)"),
            ]),
        ]),
        tag(0x009f, "ShutterType", &[
            Writable("int16u"),
            PrintMap(&[(0, "Mechanical"), (1, "Electronic"), (2, "Hybrid")]),
        ]),
        tag(0x00a1, "FilterEffect", &[
            Format("int32u"),
            Writable("rational64u"),
            PrintText(&[
                ("0 0", "Off"),
                ("0 1", "Expressive"),
                ("0 1024", "Dynamic Monochrome"),
                ("0 1048576", "Sunshine"),
                ("0 134217728", "Silky Monochrome"),
                ("0 16", "High Dynamic"),
                ("0 16384", "One Point Color"),
                ("0 2", "Retro"),
                ("0 2048", "Soft Focus"),
                ("0 2097152", "Bleach Bypass"),
                ("0 256", "Low Key"),
                ("0 32", "Miniature Effect"),
                ("0 32768", "Star Filter"),
                ("0 33554432", "Monochrome"),
                ("0 4", "High Key"),
                ("0 4096", "Impressive Art"),
                ("0 4194304", "Toy Pop"),
                ("0 512", "Toy Effect"),
                ("0 524288", "Old Days"),
                ("0 67108864", "Rough Monochrome"),
                ("0 8", "Sepia"),
                ("0 8192", "Cross Process"),
                ("0 8388608", "Fantasy"),
            ]),
        ]),
        tag(0x00a3, "ClearRetouchValue", &[Writable("rational64u")]),
        tag(0x00a7, "OutputLUT", &[Binary]),
        tag(0x00ab, "TouchAE", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x00ac, "MonochromeFilterEffect", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Yellow"), (2, "Orange"), (3, "Red"), (4, "Green")]),
        ]),
        tag(0x00ad, "HighlightShadow", &[Format("int16s"), Count(2), Writable("int16u")]),
        tag(0x00af, "TimeStamp", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(0x00b3, "VideoBurstResolution", &[Writable("int16u"), PrintMap(&[(1, "Off or 4K"), (4, "6K")])]),
        tag(0x00b4, "MultiExposure", &[Writable("int16u"), PrintMap(&[(0, "n/a"), (1, "Off"), (2, "On")])]),
        tag(0x00b9, "RedEyeRemoval", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x00bb, "VideoBurstMode", &[
            Writable("int32u"),
            PrintHex,
            PrintMap(&[
                (1, "Off"),
                (4, "Post Focus"),
                (0x18, "4K Burst"),
                (0x28, "4K Burst (Start/Stop)"),
                (0x48, "4K Pre-burst"),
                (0x108, "Loop Recording"),
                (0x408, "Focus Stacking"),
                (0x810, "6K Burst"),
                (0x820, "6K Burst (Start/Stop)"),
                (0x1001, "High Resolution Mode"),
            ]),
        ]),
        tag(0x00bc, "DiffractionCorrection", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "Auto")])]),
        tag(0x00bd, "FocusBracket", &[Format("int16s"), Writable("int16u")]),
        tag(0x00be, "LongExposureNRUsed", &[Writable("int16u"), PrintMap(&[(1, "No"), (2, "Yes")])]),
        tag(0x00bf, "PostFocusMerging", &[
            Format("int32u"),
            Count(2),
            PrintText(&[("0 0", "Post Focus Auto Merging or None")]),
        ]),
        tag(0x00c1, "VideoPreburst", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "4K or 6K")])]),
        tag(0x00c4, "LensTypeMake", &[
            DataCondition(|cx| cx.format == "int16u" && cx.data != b"\xff\xff"),
            Writable("int16u"),
        ]),
        tag(0x00c5, "LensTypeModel", &[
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
        tag(0x00ca, "SensorType", &[Writable("int16u"), PrintMap(&[(0, "Multi-aspect"), (1, "Standard")])]),
        tag(0x00d1, "ISO", &[Writable("int32u"), RawConv(|v, _| unless(v > 0xfffffff0, v))]),
        tag(0x00d2, "MonochromeGrainEffect", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Standard"), (3, "High")]),
        ]),
        tag(0x00d4, "HybridLogGamma", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x00d6, "NoiseReductionStrength", &[Writable("rational64s")]),
        tag(0x00de, "AFAreaSize", &[
            Count(2),
            Writable("rational64u"),
            PrintConv(|v, _| if v.starts_with("4194303.9") { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if v == "n/a" { "4294967295/1024 4294967295/1024".into() } else { v.clone() }),
        ]),
        tag(0x00e4, "LensTypeModel", &[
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
        tag(0x00e8, "MinimumISO", &[Writable("int32u")]),
        tag(0x00e9, "AFSubjectDetection", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "n/a"),
                (1, "Human Eye/Face/Body"),
                (2, "Animal"),
                (3, "Human Eye/Face"),
                (4, "Animal Body"),
                (5, "Animal Eye/Body"),
                (6, "Car"),
                (7, "Motorcycle"),
                (8, "Car (main part priority)"),
                (9, "Motorcycle (helmet priority)"),
                (10, "Train"),
                (11, "Train (main part priority)"),
                (12, "Airplane"),
                (13, "Airplane (nose priority)"),
            ]),
        ]),
        tag(0x00ee, "DynamicRangeBoost", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x00f1, "LUT1Name", &[Writable("string")]),
        tag(0x00f3, "LUT1Opacity", &[Writable("int8u")]),
        tag(0x00f4, "LUT2Name", &[Writable("string")]),
        tag(0x00f5, "LUT2Opacity", &[Writable("int8u")]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
        tag(0x2003, "TimeInfo", &[SubTable(&TIME_INFO)]),
        tag(0x8000, "MakerNoteVersion", &[Format("undef")]),
        tag(0x8001, "SceneMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Normal"),
                (2, "Portrait"),
                (3, "Scenery"),
                (4, "Sports"),
                (5, "Night Portrait"),
                (6, "Program"),
                (7, "Aperture Priority"),
                (8, "Shutter Priority"),
                (9, "Macro"),
                (10, "Spot"),
                (11, "Manual"),
                (12, "Movie Preview"),
                (13, "Panning"),
                (14, "Simple"),
                (15, "Color Effects"),
                (16, "Self Portrait"),
                (17, "Economy"),
                (18, "Fireworks"),
                (19, "Party"),
                (20, "Snow"),
                (21, "Night Scenery"),
                (22, "Food"),
                (23, "Baby"),
                (24, "Soft Skin"),
                (25, "Candlelight"),
                (26, "Starry Night"),
                (27, "High Sensitivity"),
                (28, "Panorama Assist"),
                (29, "Underwater"),
                (30, "Beach"),
                (31, "Aerial Photo"),
                (32, "Sunset"),
                (33, "Pet"),
                (34, "Intelligent ISO"),
                (35, "Clipboard"),
                (36, "High Speed Continuous Shooting"),
                (37, "Intelligent Auto"),
                (39, "Multi-aspect"),
                (41, "Transform"),
                (42, "Flash Burst"),
                (43, "Pin Hole"),
                (44, "Film Grain"),
                (45, "My Color"),
                (46, "Photo Frame"),
                (48, "Movie"),
                (51, "HDR"),
                (52, "Peripheral Defocus"),
                (55, "Handheld Night Shot"),
                (57, "3D"),
                (59, "Creative Control"),
                (60, "Intelligent Auto Plus"),
                (62, "Panorama"),
                (63, "Glass Through"),
                (64, "HDR"),
                (66, "Digital Filter"),
                (67, "Clear Portrait"),
                (68, "Silky Skin"),
                (69, "Backlit Softness"),
                (70, "Clear in Backlight"),
                (71, "Relaxing Tone"),
                (72, "Sweet Child's Face"),
                (73, "Distinct Scenery"),
                (74, "Bright Blue Sky"),
                (75, "Romantic Sunset Glow"),
                (76, "Vivid Sunset Glow"),
                (77, "Glistening Water"),
                (78, "Clear Nightscape"),
                (79, "Cool Night Sky"),
                (80, "Warm Glowing Nightscape"),
                (81, "Artistic Nightscape"),
                (82, "Glittering Illuminations"),
                (83, "Clear Night Portrait"),
                (84, "Soft Image of a Flower"),
                (85, "Appetizing Food"),
                (86, "Cute Dessert"),
                (87, "Freeze Animal Motion"),
                (88, "Clear Sports Shot"),
                (89, "Monochrome"),
                (90, "Creative Control"),
                (92, "Handheld Night Shot"),
            ]),
        ]),
        tag(0x8002, "HighlightWarning", &[Writable("int16u"), PrintMap(&[(0, "Disabled"), (1, "No"), (2, "Yes")])]),
        tag(0x8003, "DarkFocusEnvironment", &[Writable("int16u"), PrintMap(&[(1, "No"), (2, "Yes")])]),
        tag(0x8004, "WBRedLevel", &[Writable("int16u")]),
        tag(0x8005, "WBGreenLevel", &[Writable("int16u")]),
        tag(0x8006, "WBBlueLevel", &[Writable("int16u")]),
        tag(0x8008, "TextStamp", &[Writable("int16u"), PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(0x8009, "TextStamp", &[Writable("int16u"), PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(0x8010, "BabyAge", &[
            Writable("string"),
            PrintConv(|v, _| if v == "9999:99:99 00:00:00" { "(not set)".into() } else { v.clone() }),
            PrintConvInv(|v, _| if re!(r"^\d").is_match(v) { v.clone() } else { "9999:99:99 00:00:00".into() }),
        ]),
        tag(0x8012, "Transform", &[
            Format("int16s"),
            Count(2),
            Writable("undef"),
            PrintText(&[
                ("-1 1", "Slim Low"),
                ("-3 2", "Slim High"),
                ("0 0", "Off"),
                ("1 1", "Stretch Low"),
                ("3 2", "Stretch High"),
            ]),
        ]),
    ],
    ..TableDef::new("Panasonic::Main")
};

/// PANA atom found in user data of MP4 videos.
pub static PANA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    tags: &[
        tag(0, "Make", &[
            DataCondition(|cx| re!("^(LEICA|Panasonic)").is_match(cx.data)),
            Group2("Camera"),
            Format("string[22]"),
            RawConv(|v, cx| {
                cx.set("LeicaLEIC", 1);
                cx.keep("Make", v)
            }),
        ]),
        tag(4, "Model", &[
            DataCondition(|cx| re!(r"^[^\x00]{6}").is_match(cx.data) && !cx.get("LeicaLEIC").truthy()),
            Description("Camera Model Name"),
            Group2("Camera"),
            Format("string[16]"),
            RawConv(|v, cx| cx.keep("Model", v)),
        ]),
        tag(12, "Model", &[
            DataCondition(|cx| {
                re!(r"^[^\x00]{6}").is_match(cx.data) && !cx.get("LeicaLEIC").truthy() && !cx.model().truthy()
            }),
            Description("Camera Model Name"),
            Group2("Camera"),
            Format("string[16]"),
            RawConv(|v, cx| cx.keep("Model", v)),
        ]),
        tag(16, "JPEG-likeData", &[
            DataCondition(|cx| re!(r"(?s)^\xff\xd8\xff\xe1..Exif\x00\x00").is_match(cx.data)),
            FormatOf("undef", |cx| Value::from(cx.size - 0x10)),
            SubDirectory(&SubDir {
                start: Some(Start::At(12)),
                process: Some(process_exif),
                ..SubDir::of(&exif::MAIN)
            }),
        ]),
        tag(22, "Model", &[
            Condition(|cx| cx.get("LeicaLEIC").truthy()),
            Description("Camera Model Name"),
            Group2("Camera"),
            Format("string[30]"),
            RawConv(|v, cx| cx.keep("Model", v)),
        ]),
        tag(52, "Version1", &[Condition(|cx| cx.get("LeicaLEIC").truthy()), Format("string[14]")]),
        tag(62, "Version2", &[Condition(|cx| cx.get("LeicaLEIC").truthy()), Format("string[14]")]),
        tag(64, "ThumbnailTest", &[
            Hidden,
            Format("undef[1536]"),
            RawConv(|v, cx| {
                if v.substr(0x1c, 3) == b"\xff\xd8\xff" {
                    cx.set("ThumbType", 1);
                } else if v.substr(0x506, 3) == b"\xff\xd8\xff" {
                    cx.set("ThumbType", 2);
                } else if v.substr(0x51e, 3) == b"\xff\xd8\xff" {
                    cx.set("ThumbType", 3);
                } else {
                    cx.set("ThumbType", 0);
                }
                Undef
            }),
        ]),
        tag(80, "MakerNoteLeica5", &[
            Condition(|cx| cx.get("LeicaLEIC").truthy()),
            SubDirectory(&SubDir { process: Some(process_leica_leic), ..SubDir::of(&LEICA5) }),
        ]),
        tag(88, "ThumbnailWidth", &[Condition(|cx| cx.get("ThumbType") == 1), Format("int16u")]),
        tag(90, "ThumbnailHeight", &[Condition(|cx| cx.get("ThumbType") == 1), Format("int16u")]),
        tag(92, "ThumbnailImage", &[
            Condition(|cx| cx.get("ThumbType") == 1),
            Group2("Preview"),
            Format("undef[16384]"),
            ValueConv(|v, _| {
                let v = re!(r"\x00*$").replace(v, "");
                binary(v)
            }),
        ]),
        tag(1334, "ThumbnailWidth", &[Condition(|cx| cx.get("ThumbType") == 2), Format("int32uRev")]),
        tag(1338, "ThumbnailHeight", &[Condition(|cx| cx.get("ThumbType") == 2), Format("int32uRev")]),
        tag(1342, "ThumbnailLength", &[Condition(|cx| cx.get("ThumbType") == 2), Format("int32uRev")]),
        tag(1350, "ThumbnailImage", &[
            Condition(|cx| cx.get("ThumbType") == 2),
            Group2("Preview"),
            Binary,
            FormatOf("undef", |cx| cx.val[0x53e].clone()),
        ]),
        tag(1358, "ThumbnailWidth", &[Condition(|cx| cx.get("ThumbType") == 3), Format("int32uRev")]),
        tag(1362, "ThumbnailHeight", &[Condition(|cx| cx.get("ThumbType") == 3), Format("int32uRev")]),
        tag(1366, "ThumbnailLength", &[Condition(|cx| cx.get("ThumbType") == 3), Format("int32uRev")]),
        tag(1374, "ThumbnailImage", &[
            Condition(|cx| cx.get("ThumbType") == 3),
            Group2("Preview"),
            Binary,
            FormatOf("undef", |cx| cx.val[0x556].clone()),
        ]),
        tag(16488, "ExifData", &[
            DataCondition(|cx| re!(r"(?s)^\xff\xd8\xff\xe1..Exif\x00\x00").is_match(cx.data)),
            SubDirectory(&SubDir {
                start: Some(Start::At(12)),
                process: Some(process_exif),
                ..SubDir::of(&exif::MAIN)
            }),
        ]),
        tag(16512, "ExifData", &[
            DataCondition(|cx| re!(r"(?s)^\xff\xd8\xff\xe1..Exif\x00\x00").is_match(cx.data)),
            SubDirectory(&SubDir {
                start: Some(Start::At(12)),
                process: Some(process_exif),
                ..SubDir::of(&exif::MAIN)
            }),
        ]),
        tag(2097280, "ExifData", &[
            DataCondition(|cx| re!(r"(?s)^\xff\xd8\xff\xe1..Exif\x00\x00").is_match(cx.data)),
            SubDirectory(&SubDir {
                start: Some(Start::At(12)),
                process: Some(process_exif),
                ..SubDir::of(&exif::MAIN)
            }),
        ]),
    ],
    ..TableDef::binary("Panasonic::PANA")
};

/// Leica serial number info.
pub static SERIAL_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    first_entry: Some(0),
    tag_prefix: Some("Leica_SerialInfo"),
    tags: &[tag(4, "SerialNumber", &[Format("string[8]")])],
    ..TableDef::binary("Panasonic::SerialInfo")
};

/// Leica type5 ShotInfo (X2)
pub static SHOT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tag_prefix: Some("Leica_ShotInfo"),
    tags: &[tag(0, "FileIndex", &[Format("int16u")])],
    ..TableDef::binary_rw("Panasonic::ShotInfo")
};

/// Leica M9 SubDirectory tags.
pub static SUBDIR: TableDef = TableDef {
    groups: ["MakerNotes", "Leica", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tag_prefix: Some("Leica_Subdir"),
    tags: &[
        tag(0x300a, "Contrast", &[
            Writable("int32u"),
            PrintMap(&[(0, "Low"), (1, "Medium Low"), (2, "Normal"), (3, "Medium High"), (4, "High")]),
        ]),
        tag(0x300b, "Sharpening", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Normal"), (3, "Medium High"), (4, "High")]),
        ]),
        tag(0x300d, "Saturation", &[
            Writable("int32u"),
            PrintMap(&[
                (0, "Low"),
                (1, "Medium Low"),
                (2, "Normal"),
                (3, "Medium High"),
                (4, "High"),
                (5, "Black & White"),
                (6, "Vintage B&W"),
            ]),
        ]),
        tag(0x3033, "WhiteBalance", &[
            Writable("int32u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Tungsten"),
                (2, "Fluorescent"),
                (3, "Daylight Fluorescent"),
                (4, "Daylight"),
                (5, "Flash"),
                (6, "Cloudy"),
                (7, "Shade"),
                (8, "Manual"),
                (9, "Kelvin"),
            ]),
        ]),
        tag(0x3034, "JPEGQuality", &[Writable("int32u"), PrintMap(&[(94, "Basic"), (97, "Fine")])]),
        tag(0x3036, "WB_RGBLevels", &[Count(3), Writable("rational64u")]),
        tag(0x3038, "UserProfile", &[Writable("string")]),
        tag(0x303a, "JPEGSize", &[
            Writable("int32u"),
            PrintMap(&[(0, "5216x3472"), (1, "3840x2592"), (2, "2592x1728"), (3, "1728x1152"), (4, "1280x864")]),
        ]),
        tag(0x3103, "SerialNumber", &[Writable("string")]),
        tag(0x3109, "FirmwareVersion", &[Writable("string")]),
        tag(0x312a, "BaseISO", &[Writable("int32u")]),
        tag(0x312b, "SensorWidth", &[Writable("int32u")]),
        tag(0x312c, "SensorHeight", &[Writable("int32u")]),
        tag(0x312d, "SensorBitDepth", &[Writable("int32u")]),
        tag(0x3402, "CameraTemperature", &[
            Writable("int32s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x3405, "LensType", &[
            Writable("int32u"),
            ValueConv(|v, _| cat![v >> 2, " ", v & 0x3]),
            ValueConvInv(|v, _| lens_type_conv_inv(v)),
            PrintLookup(&LEICA_LENS_TYPES),
        ]),
        tag(0x3406, "ApproximateFNumber", &[
            Writable("rational64u"),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x3407, "MeasuredLV", &[
            Writable("int32s"),
            ValueConv(|v, _| v / 1e5),
            ValueConvInv(|v, _| v * 1e5),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x3408, "ExternalSensorBrightnessValue", &[
            Writable("int32s"),
            ValueConv(|v, _| v / 1e5),
            ValueConvInv(|v, _| v * 1e5),
            PrintConv(|v, _| sprintf!("%.2f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x3901, "Data1", &[SubTable(&DATA1)]),
        tag(0x3902, "Data2", &[SubTable(&DATA2)]),
    ],
    ..TableDef::new("Panasonic::Subdir")
};

/// Time stamp information.
pub static TIME_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "Panasonic", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PanasonicDateTime", &[
            Group2("Time"),
            Format("undef[8]"),
            Shift("Time"),
            RawConv(|v, _| unless(v.starts_with("\0"), v)),
            ValueConv(|v, _| sprintf!("%s:%s:%s %s:%s:%s.%s", unpack("H4H2H2H2H2H2H2", v))),
            ValueConvInv(|v, _| {
                let digits = re!("[-+].*").replace(v, "").tr("0-9", "", "dc"); // (without the time zone)
                let bytes = pack!("H*", digits);
                cat![bytes, repeat("\0", (8 - bytes.len() as i64).max(0))]
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        tag(16, "TimeLapseShotNumber", &[Format("int32u")]),
    ],
    ..TableDef::binary_rw("Panasonic::TimeInfo")
};

/// Type 2 tags.
pub static TYPE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    first_entry: Some(0),
    tags: &[tag(0, "MakerNoteType", &[Format("string[4]")]), tag(3, "Gain", &[])],
    ..TableDef::binary("Panasonic::Type2")
};

/// The number of the mode and the one of the scene, after the name of the model.
fn advanced_scene(v: &Value, _: bool, names: &Lookup) -> Value {
    let v = re!(r".* (\d+ \d+)").replace(v, "$1");
    if let Some(name) = names.look_up(&v) {
        return name;
    }
    let a = v.words();
    let Some(mode) = SHOOTING_MODE.look_up(&a[0]) else { return cat!["Unknown (", v, ")"] };
    // (this is 1 for the modes P, A, S and SCN, and 5 for iA)
    if num_eq(&a[1], 1) {
        mode.into()
    } else if num_eq(&a[1], 5) {
        cat![mode, " (intelligent auto)"]
    } else if num_eq(&a[1], 7) {
        cat![mode, " (intelligent auto plus)"]
    } else {
        cat![mode, " (", a[1], ")"]
    }
}

/// "2 days 01:23:45.67"
fn time_since_power_on(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut seconds = v.clone();
    let mut days = "".into();
    if num_ge(v, 24 * 3600) {
        let n = int(v / (24 * 3600));
        days = cat![n, " days "];
        seconds = v - n * 24 * 3600;
    }
    let mut hours = int(&seconds / 3600);
    seconds -= &hours * 3600;
    let mut minutes = int(&seconds / 60);
    seconds = sprintf!("%05.2f", seconds - &minutes * 60);
    if num_ge(&seconds, 60) {
        seconds = "00.00".into();
        minutes += 1;
        if num_ge(&minutes, 60) {
            minutes -= 60;
            hours += 1;
        }
    }
    sprintf!("%s%.2d:%.2d:%s", days, hours, minutes, seconds)
}

/// The model of the lens, unless it is unknown.
pub fn lens_type_model(v: &Value, _: &mut Cx<'_>) -> Value {
    if !v.truthy() {
        return Undef;
    }
    require("Olympus"); // (this has the composite tag with the name of the lens)
    v.clone()
}
