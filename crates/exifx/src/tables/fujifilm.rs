// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write FujiFilm maker notes and RAF images.

use super::def::{choice, id, info, key, tag, Conv, Data, Lookup, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::exif::{print_exposure_time, print_f_number};
use crate::formats::exif::ifd::process_exif;
use crate::formats::fujifilm::{process_face_rec, process_fuji_dir, process_mraw};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// The following firmware version numbers have been tested for writing: (as of ExifTool 11.70, this lookup is no
/// longer used if the version number is numerical)
pub static TESTED_RAF: TextNames = &[
    (
        "0100",
        "E550, E900, F770, S5600, S6000fd, S6500fd, HS10/HS11, HS30, S200EXR, X100, XF1, X-Pro1, X-S1, XQ2 Ver1.00, X-T100, GFX 50R, XF10",
    ),
    ("0101", "X-E1, X20 Ver1.01, X-T3"),
    ("0102", "S100FS, X10 Ver1.02"),
    ("0103", "IS Pro and X-T5 Ver1.03"),
    ("0104", "S5Pro Ver1.04"),
    ("0106", "S5Pro Ver1.06"),
    ("0111", "S5Pro Ver1.11"),
    ("0114", "S9600 Ver1.00"),
    ("0120", "X-T4 Ver1.20"),
    ("0132", "X-T2 Ver1.32"),
    ("0144", "X100T Ver1.44"),
    ("0159", "S2Pro Ver1.00"),
    ("0200", "X10 Ver2.00"),
    ("0201", "X-H1 Ver2.01"),
    ("0212", "S3Pro Ver2.12"),
    ("0216", "S3Pro Ver2.16"),
    ("0218", "S3Pro Ver2.18"),
    ("0240", "X-E1 Ver2.40"),
    ("0261", "X-E1 Ver2.61"),
    ("0264", "F700 Ver2.00"),
    ("0266", "S9500 Ver1.01"),
    ("0269", "S9500 Ver1.02"),
    ("0271", "S3Pro Ver2.71"),
    ("0300", "X-E2"),
    ("0540", "X-T1 Ver5.40"),
    ("0712", "S5000 Ver3.00"),
    ("0716", "S5000 Ver3.00"),
    ("0Dgi", "X-A10 Ver1.01 and X-A3 Ver1.02"),
];

/// AF-C settings, tag 0x102e.
pub static AFC_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    tags: &[
        tag(0, "AF-CSetting", &[
            Set("PrintHex", Data::Int(3)),
            PrintLookup(&Lookup {
                numbers: &[
                    (0x10, "Set 4 (suddenly appearing subject)"),
                    (0x102, "Set 1 (multi-purpose)"),
                    (0x122, "Set 3 (accelerating subject)"),
                    (0x123, "Set 5 (erratic motion)"),
                    (0x203, "Set 2 (ignore obstacles)"),
                ],
                other: Some(custom_setting),
                ..Lookup::EMPTY
            }),
        ]),
        key("0.1", "AF-CTrackingSensitivity", &[Mask(0xf)]),
        key("0.2", "AF-CSpeedTrackingSensitivity", &[Mask(0xf0)]),
        key("0.3", "AF-CZoneAreaSwitching", &[Mask(0xf00), PrintMap(&[(0, "Front"), (1, "Auto"), (2, "Center")])]),
    ],
    ..TableDef::binary_rw("FujiFilm::AFCSettings")
};

/// DriveMode settings, tag 0x1103 (X-T3, 9607)
pub static DRIVE_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    tags: &[
        key("0.1", "DriveMode", &[
            Mask(0xff),
            PrintMap(&[(0, "Single"), (1, "Continuous Low"), (2, "Continuous High")]),
        ]),
        key("0.2", "DriveSpeed", &[
            Mask(0xff000000),
            PrintLookup(&Lookup {
                numbers: &[(0, "n/a")],
                other: Some(|v, inverse, _| if inverse { re!(" ?fps$").replace(v, "") } else { cat![v, " fps"] }),
                ..Lookup::EMPTY
            }),
        ]),
    ],
    ..TableDef::binary_rw("FujiFilm::DriveSettings")
};

/// Information found in FFMV atom of MOV videos.
pub static FFMV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[tag(0, "MovieStreamName", &[Format("string[34]")])],
    ..TableDef::binary("FujiFilm::FFMV")
};

pub static FACE_CATEGORIES: Names = &[(1, "Partner"), (2, "Family"), (3, "Friend")];

/// Face recognition information from FinePix F550EXR.
pub static FACE_REC_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_face_rec),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Face1Birthday", "", &[]),
        key("Face1Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face1Name", "", &[]),
        key("Face2Birthday", "", &[]),
        key("Face2Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face2Name", "", &[]),
        key("Face3Birthday", "", &[]),
        key("Face3Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face3Name", "", &[]),
        key("Face4Birthday", "", &[]),
        key("Face4Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face4Name", "", &[]),
        key("Face5Birthday", "", &[]),
        key("Face5Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face5Name", "", &[]),
        key("Face6Birthday", "", &[]),
        key("Face6Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face6Name", "", &[]),
        key("Face7Birthday", "", &[]),
        key("Face7Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face7Name", "", &[]),
        key("Face8Birthday", "", &[]),
        key("Face8Category", "", &[Format("int8u"), PrintBits(FACE_CATEGORIES)]),
        key("Face8Name", "", &[]),
    ],
    ..TableDef::new("FujiFilm::FaceRecInfo")
};

/// Focus settings, tag 0x102d (X-T3, 9607)
pub static FOCUS_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    tags: &[
        key("0.1", "FocusMode2", &[Mask(0xf), PrintMap(&[(0, "AF-M"), (1, "AF-S"), (2, "AF-C")])]),
        key("0.2", "PreAF", &[Mask(0xf0), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("0.3", "AFAreaMode", &[Mask(0xf00), PrintMap(&[(0, "Single Point"), (1, "Zone"), (2, "Wide/Tracking")])]),
        key("0.4", "AFAreaPointSize", &[
            Mask(0xf000),
            PrintLookup(&Lookup { numbers: &[(0, "n/a")], other: Some(|v, _, _| v.clone()), ..Lookup::EMPTY }),
        ]),
        key("0.5", "AFAreaZoneSize", &[
            Mask(0xff0000),
            PrintLookup(&Lookup { numbers: &[(0, "n/a")], other: Some(zone_size), ..Lookup::EMPTY }),
        ]),
    ],
    ..TableDef::binary_rw("FujiFilm::FocusSettings")
};

/// TIFF IFD-format information stored in FujiFilm RAF images.
pub static IFD: TableDef = TableDef {
    groups: ["RAF", "FujiIFD", "Image"],
    process: Some(process_exif),
    tags: &[
        tag(0xf000, "FujiIFD", &[
            Group1("FujiIFD"),
            SubDirectory(&SubDir { dir_name: "FujiSubIFD", start: Some(Start::Offset(0)), ..SubDir::of(&IFD) }),
            SubIfd(1),
        ]),
        tag(0xf001, "RawImageFullWidth", &[]),
        tag(0xf002, "RawImageFullHeight", &[]),
        tag(0xf003, "BitsPerSample", &[]),
        tag(0xf007, "StripOffsets", &[IsImageData, IsOffset, OffsetPair(61448)]),
        tag(0xf008, "StripByteCounts", &[OffsetPair(61447)]),
        tag(0xf00a, "BlackLevel", &[]),
        tag(0xf00b, "GeometricDistortionParams", &[]),
        tag(0xf00c, "WB_GRBLevelsStandard", &[]),
        tag(0xf00d, "WB_GRBLevelsAuto", &[]),
        tag(0xf00e, "WB_GRBLevels", &[]),
        tag(0xf00f, "ChromaticAberrationParams", &[]),
        tag(0xf010, "VignettingParams", &[]),
    ],
    ..TableDef::new("FujiFilm::IFD")
};

/// Tags in FujiFilm QuickTime videos (similar information in Kodak,Minolta,Nikon,Olympus,Pentax and Sanyo videos)
pub static MOV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[16]")]),
        tag(46, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 1 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(50, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(58, "ExposureCompensation", &[
            Format("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
        ]),
    ],
    ..TableDef::binary("FujiFilm::MOV")
};

/// Tags in RAF M-RAW header.
pub static MRAW: TableDef = TableDef {
    groups: ["RAF", "M-RAW", "Image"],
    process: Some(process_mraw),
    format: "int32u",
    tag_prefix: Some("MRAW"),
    tags: &[
        tag(0x2001, "RawImageNumber", &[Format("int32u")]),
        tag(0x2003, "ExposureCompensation", &[
            Unknown,
            Hidden,
            Format("rational32s"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
        ]),
        tag(0x2004, "ExposureCompensation2", &[
            Unknown,
            Hidden,
            Format("rational32s"),
            PrintConv(|v, _| sprintf!("%+.2f", v)),
        ]),
        tag(0x2005, "ExposureTime", &[Format("rational64u"), PrintConv(|v, _| print_exposure_time(v))]),
        tag(0x2006, "FNumber", &[Format("rational64u"), PrintConv(|v, _| print_f_number(v))]),
        tag(0x2007, "ISO", &[]),
    ],
    ..TableDef::new("FujiFilm::MRAW")
};

/// FujiFilm MakerNotes tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "Version", &[Writable("undef")]),
        tag(0x0010, "InternalSerialNumber", &[
            Writable("string"),
            PrintConv(|v, _| {
                let mut v = v.clone();
                if let Some(c) = re!(r"(?s)^(.*?\s*)([0-9a-fA-F]*)(\d{2})(\d{2})(\d{2})(.{12})\s*\x00*$").captures(&v)
                    && c[4] >= 1 && c[4] <= 12 && c[5] >= 1 && c[5] <= 31
                {
                    let yr = &c[3] + (if c[3] < 70 { 2000 } else { 1900 });
                    let sn = pack!("H*", c[2]);
                    return cat![c[1], sn, " ", yr, ":", c[4], ":", c[5], " ", c[6]];
                } else {
                    v = re!(r"\b(592D(3[0-9])+)").replace(&v, |c: &Groups| cat![pack!("H*", c[1]), " "]);
                }
                v
            }),
            PrintConvInv(|v, _| {
                re!(r"(\S+) (19|20)(\d{2}):(\d{2}):(\d{2}) ").replace(v, |c: &Groups| cat![
                    unpack1("H*", &c[1]),
                    c[3],
                    c[4],
                    c[5],
                ])
            }),
        ]),
        tag(0x1000, "Quality", &[Writable("string")]),
        tag(0x1001, "Sharpness", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "-4 (softest)"),
                (1, "-3 (very soft)"),
                (2, "-2 (soft)"),
                (3, "0 (normal)"),
                (4, "+2 (hard)"),
                (5, "+3 (very hard)"),
                (6, "+4 (hardest)"),
                (0x82, "-1 (medium soft)"),
                (0x84, "+1 (medium hard)"),
                (0x8000, "Film Simulation"),
                (0xffff, "n/a"),
            ]),
        ]),
        tag(0x1002, "WhiteBalance", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Auto"),
                (1, "Auto (white priority)"),
                (2, "Auto (ambiance priority)"),
                (0x100, "Daylight"),
                (0x200, "Cloudy"),
                (0x300, "Daylight Fluorescent"),
                (0x301, "Day White Fluorescent"),
                (0x302, "White Fluorescent"),
                (0x303, "Warm White Fluorescent"),
                (0x304, "Living Room Warm White Fluorescent"),
                (0x400, "Incandescent"),
                (0x500, "Flash"),
                (0x600, "Underwater"),
                (0xf00, "Custom"),
                (0xf01, "Custom2"),
                (0xf02, "Custom3"),
                (0xf03, "Custom4"),
                (0xf04, "Custom5"),
                (0xff0, "Kelvin"),
            ]),
        ]),
        tag(0x1003, "Saturation", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "0 (normal)"),
                (0x80, "+1 (medium high)"),
                (0xc0, "+3 (very high)"),
                (0xe0, "+4 (highest)"),
                (0x100, "+2 (high)"),
                (0x180, "-1 (medium low)"),
                (0x200, "Low"),
                (0x300, "None (B&W)"),
                (0x301, "B&W Red Filter"),
                (0x302, "B&W Yellow Filter"),
                (0x303, "B&W Green Filter"),
                (0x310, "B&W Sepia"),
                (0x400, "-2 (low)"),
                (0x4c0, "-3 (very low)"),
                (0x4e0, "-4 (lowest)"),
                (0x500, "Acros"),
                (0x501, "Acros Red Filter"),
                (0x502, "Acros Yellow Filter"),
                (0x503, "Acros Green Filter"),
                (0x8000, "Film Simulation"),
            ]),
        ]),
        tag(0x1004, "Contrast", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Normal"),
                (0x80, "Medium High"),
                (0x100, "High"),
                (0x180, "Medium Low"),
                (0x200, "Low"),
                (0x8000, "Film Simulation"),
            ]),
        ]),
        tag(0x1005, "ColorTemperature", &[Writable("int16u")]),
        tag(0x1006, "Contrast", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[(0, "Normal"), (0x100, "High"), (0x300, "Low")]),
        ]),
        tag(0x100a, "WhiteBalanceFineTune", &[
            Count(2),
            Writable("int32s"),
            PrintConv(|v, _| sprintf!("Red %+d, Blue %+d", v.words())),
            PrintConvInv(|v, _| re!(r"-?\d+").find_all(v).join(" ")),
        ]),
        tag(0x100b, "NoiseReduction", &[
            Writable("int16u"),
            RawConv(|v, _| unless(v == 0x100, v)),
            PrintHex,
            PrintMap(&[(0x40, "Low"), (0x80, "Normal"), (0x100, "n/a")]),
        ]),
        tag(0x100e, "NoiseReduction", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "0 (normal)"),
                (0x100, "+2 (strong)"),
                (0x180, "+1 (medium strong)"),
                (0x1c0, "+3 (very strong)"),
                (0x1e0, "+4 (strongest)"),
                (0x200, "-2 (weak)"),
                (0x280, "-1 (medium weak)"),
                (0x2c0, "-3 (very weak)"),
                (0x2e0, "-4 (weakest)"),
            ]),
        ]),
        tag(0x100f, "Clarity", &[
            Writable("int32s"),
            PrintMap(&[
                (-5000, "-5"),
                (-4000, "-4"),
                (-3000, "-3"),
                (-2000, "-2"),
                (-1000, "-1"),
                (0, "0"),
                (1000, "1"),
                (2000, "2"),
                (3000, "3"),
                (4000, "4"),
                (5000, "5"),
            ]),
        ]),
        tag(0x1010, "FujiFlashMode", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Auto"),
                (1, "On"),
                (2, "Off"),
                (3, "Red-eye reduction"),
                (4, "External"),
                (0x10, "Commander"),
                (0x8000, "Not Attached"),
                (0x8120, "TTL"),
                (0x8320, "TTL Auto - Did not fire"),
                (0x9840, "Manual"),
                (0x9860, "Flash Commander"),
                (0x9880, "Multi-flash"),
                (0xa920, "1st Curtain (front)"),
                (0xaa20, "TTL Slow - 1st Curtain (front)"),
                (0xab20, "TTL Auto - 1st Curtain (front)"),
                (0xad20, "TTL - Red-eye Flash - 1st Curtain (front)"),
                (0xae20, "TTL Slow - Red-eye Flash - 1st Curtain (front)"),
                (0xaf20, "TTL Auto - Red-eye Flash - 1st Curtain (front)"),
                (0xc920, "2nd Curtain (rear)"),
                (0xca20, "TTL Slow - 2nd Curtain (rear)"),
                (0xcb20, "TTL Auto - 2nd Curtain (rear)"),
                (0xcd20, "TTL - Red-eye Flash - 2nd Curtain (rear)"),
                (0xce20, "TTL Slow - Red-eye Flash - 2nd Curtain (rear)"),
                (0xcf20, "TTL Auto - Red-eye Flash - 2nd Curtain (rear)"),
                (0xe920, "High Speed Sync (HSS)"),
            ]),
        ]),
        tag(0x1011, "FlashExposureComp", &[Writable("rational64s")]),
        tag(0x1020, "Macro", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x1021, "FocusMode", &[Writable("int16u"), PrintMap(&[(0, "Auto"), (1, "Manual"), (65535, "Movie")])]),
        tag(0x1022, "AFMode", &[
            Writable("int16u"),
            PrintMap(&[(0, "No"), (1, "Single Point"), (256, "Zone"), (512, "Wide/Tracking")]),
        ]),
        tag(0x1023, "FocusPixel", &[Count(2), Writable("int16u")]),
        tag(0x102b, "PrioritySettings", &[SubTable(&PRIORITY_SETTINGS)]),
        tag(0x102d, "FocusSettings", &[SubTable(&FOCUS_SETTINGS)]),
        tag(0x102e, "AFCSettings", &[SubTable(&AFC_SETTINGS)]),
        tag(0x1030, "SlowSync", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x1031, "PictureMode", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Auto"),
                (1, "Portrait"),
                (2, "Landscape"),
                (3, "Macro"),
                (4, "Sports"),
                (5, "Night Scene"),
                (6, "Program AE"),
                (7, "Natural Light"),
                (8, "Anti-blur"),
                (9, "Beach & Snow"),
                (0xa, "Sunset"),
                (0xb, "Museum"),
                (0xc, "Party"),
                (0xd, "Flower"),
                (0xe, "Text"),
                (0xf, "Natural Light & Flash"),
                (0x10, "Beach"),
                (0x11, "Snow"),
                (0x12, "Fireworks"),
                (0x13, "Underwater"),
                (0x14, "Portrait with Skin Correction"),
                (0x16, "Panorama"),
                (0x17, "Night (tripod)"),
                (0x18, "Pro Low-light"),
                (0x19, "Pro Focus"),
                (0x1a, "Portrait 2"),
                (0x1b, "Dog Face Detection"),
                (0x1c, "Cat Face Detection"),
                (0x30, "HDR"),
                (0x40, "Advanced Filter"),
                (0x100, "Aperture-priority AE"),
                (0x200, "Shutter speed priority AE"),
                (0x300, "Manual"),
            ]),
        ]),
        tag(0x1032, "ExposureCount", &[Writable("int16u")]),
        tag(0x1033, "EXRAuto", &[Writable("int16u"), PrintMap(&[(0, "Auto"), (1, "Manual")])]),
        tag(0x1034, "EXRMode", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0x100, "HR (High Resolution)"),
                (0x200, "SN (Signal to Noise priority)"),
                (0x300, "DR (Dynamic Range priority)"),
            ]),
        ]),
        tag(0x1037, "MultipleExposure", &[
            Writable("int16u"),
            PrintMap(&[(1, "Additive"), (2, "Average"), (3, "Light"), (4, "Dark")]),
        ]),
        tag(0x1040, "ShadowTone", &[
            Writable("int32s"),
            PrintLookup(&Lookup {
                numbers: &[
                    (-64, "+4 (hardest)"),
                    (-48, "+3 (very hard)"),
                    (-32, "+2 (hard)"),
                    (-16, "+1 (medium hard)"),
                    (0, "0 (normal)"),
                    (16, "-1 (medium soft)"),
                    (32, "-2 (soft)"),
                ],
                other: Some(|v, inverse, _| if inverse { int(-v * 16) } else { -v / 16 }),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x1041, "HighlightTone", &[
            Writable("int32s"),
            PrintLookup(&Lookup {
                numbers: &[
                    (-64, "+4 (hardest)"),
                    (-48, "+3 (very hard)"),
                    (-32, "+2 (hard)"),
                    (-16, "+1 (medium hard)"),
                    (0, "0 (normal)"),
                    (16, "-1 (medium soft)"),
                    (32, "-2 (soft)"),
                ],
                other: Some(|v, inverse, _| if inverse { int(-v * 16) } else { -v / 16 }),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x1044, "DigitalZoom", &[Writable("int32u"), ValueConv(|v, _| v / 8), ValueConvInv(|v, _| v * 8)]),
        tag(0x1045, "LensModulationOptimizer", &[Writable("int32u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x1047, "GrainEffectRoughness", &[
            Writable("int32s"),
            PrintMap(&[(0, "Off"), (16, "Weak/Small"), (32, "Weak"), (48, "Strong/Small"), (64, "Strong")]),
        ]),
        tag(0x1048, "ColorChromeEffect", &[
            Writable("int32s"),
            PrintMap(&[(0, "Off"), (32, "Weak"), (64, "Strong")]),
        ]),
        tag(0x1049, "BWAdjustment", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v + 0),
        ]),
        tag(0x104a, "SmoothSkinEffect", &[
            Writable("int32s"),
            PrintMap(&[(0, "Off"), (32, "Weak"), (64, "Strong")]),
        ]),
        tag(0x104b, "BWMagentaGreen", &[
            Format("int8s"),
            PrintConv(|v, _| if v > 0 { cat!["+", v] } else { v.clone() }),
            PrintConvInv(|v, _| v + 0),
        ]),
        tag(0x104c, "GrainEffectSize", &[Writable("int16u"), PrintMap(&[(0, "Off"), (16, "Small"), (32, "Large")])]),
        tag(0x104d, "CropMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "n/a"),
                (1, "Full-frame on GFX"),
                (2, "Sports Finder Mode"),
                (4, "Electronic Shutter 1.25x Crop"),
                (8, "Digital Tele-Conv"),
            ]),
        ]),
        tag(0x104e, "ColorChromeFXBlue", &[
            Writable("int32s"),
            PrintMap(&[(0, "Off"), (32, "Weak"), (64, "Strong")]),
        ]),
        tag(0x1050, "ShutterType", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Mechanical"),
                (1, "Electronic"),
                (2, "Electronic (long shutter speed)"),
                (3, "Electronic Front Curtain"),
            ]),
        ]),
        tag(0x1051, "CropFlag", &[Writable("int8u")]),
        tag(0x1052, "CropTopLeft", &[Writable("int32u")]),
        tag(0x1053, "CropSize", &[Writable("int32u")]),
        choice(id(0x1100), &[
            info("AutoBracketing", &[
                Condition(|cx| cx.model() == "X-T3"),
                Writable("int16u"),
                PrintMap(&[(0, "Off"), (1, "On"), (2, "Pre-shot")]),
            ]),
            info("AutoBracketing", &[
                Writable("int16u"),
                PrintMap(&[(0, "Off"), (1, "On"), (2, "No flash & flash"), (6, "Pixel Shift")]),
            ]),
        ]),
        tag(0x1101, "SequenceNumber", &[Writable("int16u")]),
        tag(0x1102, "WhiteBalanceBracketing", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[(0x1ff, "+/- 1"), (0x2ff, "+/- 2"), (0x3ff, "+/- 3")]),
        ]),
        tag(0x1103, "DriveSettings", &[SubTable(&DRIVE_SETTINGS)]),
        tag(0x1105, "PixelShiftShots", &[Writable("int16u")]),
        tag(0x1106, "PixelShiftOffset", &[Count(2), Writable("rational64s")]),
        tag(0x1150, "CompositeImageMode", &[
            Writable("int32u"),
            PrintMap(&[
                (0, "n/a"),
                (1, "Pro Low-light"),
                (2, "Pro Focus"),
                (32, "Panorama"),
                (128, "HDR"),
                (1024, "Multi-exposure"),
            ]),
        ]),
        tag(0x1151, "CompositeImageCount1", &[Writable("int16u")]),
        tag(0x1152, "CompositeImageCount2", &[Writable("int16u")]),
        tag(0x1153, "PanoramaAngle", &[Writable("int16u")]),
        tag(0x1154, "PanoramaDirection", &[
            Writable("int16u"),
            PrintMap(&[(1, "Right"), (2, "Left"), (3, "Up"), (4, "Down")]),
        ]),
        tag(0x1201, "AdvancedFilter", &[
            Writable("int32u"),
            PrintHex,
            PrintMap(&[
                (0x10000, "Pop Color"),
                (0x20000, "Hi Key"),
                (0x30000, "Toy Camera"),
                (0x40000, "Miniature"),
                (0x50000, "Dynamic Tone"),
                (0x60001, "Partial Color Red"),
                (0x60002, "Partial Color Yellow"),
                (0x60003, "Partial Color Green"),
                (0x60004, "Partial Color Blue"),
                (0x60005, "Partial Color Orange"),
                (0x60006, "Partial Color Purple"),
                (0x70000, "Soft Focus"),
                (0x90000, "Low Key"),
                (0x100000, "Light Leak"),
                (0x110000, "Halation"),
                (0x130000, "Expired Film Green"),
                (0x130001, "Expired Film Red"),
                (0x130002, "Expired Film Neutral"),
                (0x140000, "Canvas"),
                (0x150000, "Retro"),
                (0x160000, "Vignette"),
                (0x170000, "Blur"),
                (0x180000, "Fisheye"),
                (0x190000, "Color Shift"),
                (0x1a0000, "Mirror"),
                (0x1b0000, "Double Exposure"),
            ]),
        ]),
        tag(0x1210, "ColorMode", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[(0, "Standard"), (0x10, "Chrome"), (0x30, "B & W")]),
        ]),
        tag(0x1300, "BlurWarning", &[Writable("int16u"), PrintMap(&[(0, "None"), (1, "Blur Warning")])]),
        tag(0x1301, "FocusWarning", &[Writable("int16u"), PrintMap(&[(0, "Good"), (1, "Out of focus")])]),
        tag(0x1302, "ExposureWarning", &[Writable("int16u"), PrintMap(&[(0, "Good"), (1, "Bad exposure")])]),
        tag(0x1304, "GEImageSize", &[Condition(|cx| cx.make().starts_with("GENERAL IMAGING")), Writable("string")]),
        tag(0x1400, "DynamicRange", &[Writable("int16u"), PrintMap(&[(1, "Standard"), (3, "Wide")])]),
        tag(0x1401, "FilmMode", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "F0/Standard (Provia)"),
                (0x100, "F1/Studio Portrait"),
                (0x110, "F1a/Studio Portrait Enhanced Saturation"),
                (0x120, "F1b/Studio Portrait Smooth Skin Tone (Astia)"),
                (0x130, "F1c/Studio Portrait Increased Sharpness"),
                (0x200, "F2/Fujichrome (Velvia)"),
                (0x300, "F3/Studio Portrait Ex"),
                (0x400, "F4/Velvia"),
                (0x500, "Pro Neg. Std"),
                (0x501, "Pro Neg. Hi"),
                (0x600, "Classic Chrome"),
                (0x700, "Eterna"),
                (0x800, "Classic Negative"),
                (0x900, "Bleach Bypass"),
                (0xa00, "Nostalgic Neg"),
                (0xb00, "Reala ACE"),
                (0xc00, "Forte Chrome"),
            ]),
        ]),
        tag(0x1402, "DynamicRangeSetting", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Auto"),
                (1, "Manual"),
                (0x100, "Standard (100%)"),
                (0x200, "Wide1 (230%)"),
                (0x201, "Wide2 (400%)"),
                (0x8000, "Film Simulation"),
            ]),
        ]),
        tag(0x1403, "DevelopmentDynamicRange", &[Writable("int16u")]),
        tag(0x1404, "MinFocalLength", &[Writable("rational64s")]),
        tag(0x1405, "MaxFocalLength", &[Writable("rational64s")]),
        tag(0x1406, "MaxApertureAtMinFocal", &[Writable("rational64s")]),
        tag(0x1407, "MaxApertureAtMaxFocal", &[Writable("rational64s")]),
        tag(0x140b, "AutoDynamicRange", &[
            Writable("int16u"),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"\s*%$").replace(v, "")),
        ]),
        tag(0x1422, "ImageStabilization", &[
            Count(3),
            Writable("int16u"),
            PrintConvs(&[
                Conv::Map(&[
                    (0, "None"),
                    (1, "Optical"),
                    (2, "Sensor-shift"),
                    (3, "OIS Lens"),
                    (258, "IBIS/OIS + DIS"),
                    (512, "Digital"),
                ]),
                Conv::Map(&[(0, "Off"), (1, "On (mode 1, continuous)"), (2, "On (mode 2, shooting only)")]),
            ]),
        ]),
        tag(0x1425, "SceneRecognition", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Unrecognized"),
                (0x100, "Portrait Image"),
                (0x103, "Night Portrait"),
                (0x105, "Backlit Portrait"),
                (0x200, "Landscape Image"),
                (0x300, "Night Scene"),
                (0x400, "Macro"),
            ]),
        ]),
        tag(0x1431, "Rating", &[Group2("Image"), Priority(0), Writable("int32u")]),
        tag(0x1436, "ImageGeneration", &[
            Writable("int16u"),
            PrintMap(&[(0, "Original Image"), (1, "Re-developed from RAW")]),
        ]),
        tag(0x1438, "ImageCount", &[
            Writable("int16u"),
            ValueConv(|v, _| v & 0x7fff),
            ValueConvInv(|v, _| v | 0x8000),
        ]),
        tag(0x1443, "DRangePriority", &[Writable("int16u"), PrintMap(&[(0, "Auto"), (1, "Fixed")])]),
        tag(0x1444, "DRangePriorityAuto", &[
            Writable("int16u"),
            PrintMap(&[(1, "Weak"), (2, "Strong"), (3, "Plus")]),
        ]),
        tag(0x1445, "DRangePriorityFixed", &[Writable("int16u"), PrintMap(&[(1, "Weak"), (2, "Strong")])]),
        tag(0x1446, "FlickerReduction", &[
            Writable("int32u"),
            PrintConv(|v, _| {
                let on = if v >> 8 & 0x0f == 1 { "On" } else { "Off" };
                sprintf!("%s (0x%.4x)", on, v)
            }),
            PrintConvInv(|v, cx| {
                match re!("(?i)(0x[0-9a-f]+)").captures(v) {
                    Some(c) => hex(&c[1]),
                    None => hex(cx.given_name()), // (this isn't a number)
                }
            }),
        ]),
        tag(0x1447, "FujiModel", &[Writable("string")]),
        tag(0x1448, "FujiModel2", &[Writable("string")]),
        tag(0x144a, "WBRed", &[Writable("int16u")]),
        tag(0x144b, "WBGreen", &[Writable("int16u")]),
        tag(0x144c, "WBBlue", &[Writable("int16u")]),
        tag(0x144d, "RollAngle", &[Writable("rational64s")]),
        tag(0x1457, "AreaOptimalDRange", &[Writable("int16u"), PrintMap(&[(0, "Off"), (32, "On")])]),
        tag(0x1458, "AreaOptimalDRangeNight", &[Writable("int16u"), PrintMap(&[(0, "Off"), (64, "On")])]),
        tag(0x1459, "IQPriorityNoiseReduction", &[Writable("int8u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x3803, "VideoRecordingMode", &[
            Group2("Video"),
            Writable("int32u"),
            PrintHex,
            PrintMap(&[(0, "Normal"), (0x10, "F-log"), (0x20, "HLG"), (0x30, "F-log2")]),
        ]),
        tag(0x3804, "PeripheralLighting", &[Group2("Video"), Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x3806, "VideoCompression", &[
            Group2("Video"),
            Writable("int16u"),
            PrintMap(&[(1, "Log GOP"), (2, "All Intra")]),
        ]),
        tag(0x3820, "FrameRate", &[Group2("Video"), Writable("int16u")]),
        tag(0x3821, "FrameWidth", &[Group2("Video"), Writable("int16u")]),
        tag(0x3822, "FrameHeight", &[Group2("Video"), Writable("int16u")]),
        tag(0x3824, "FullHDHighSpeedRec", &[Group2("Video"), Writable("int32u"), PrintMap(&[(1, "Off"), (2, "On")])]),
        tag(0x4005, "FaceElementSelected", &[Count(4), Writable("int16u")]),
        tag(0x4100, "FacesDetected", &[Writable("int16u")]),
        tag(0x4103, "FacePositions", &[Count(-1), Writable("int16u")]),
        tag(0x4200, "NumFaceElements", &[Writable("int16u")]),
        tag(0x4201, "FaceElementTypes", &[
            Count(-1),
            Writable("int8u"),
            PrintConvs(&[
                Conv::Map(&[
                    (1, "Face"),
                    (2, "Left Eye"),
                    (3, "Right Eye"),
                    (7, "Body"),
                    (8, "Head"),
                    (9, "Both Eyes"),
                    (11, "Bike"),
                    (12, "Body of Car"),
                    (13, "Front of Car"),
                    (14, "Animal Body"),
                    (15, "Animal Head"),
                    (16, "Animal Face"),
                    (17, "Animal Left Eye"),
                    (18, "Animal Right Eye"),
                    (19, "Bird Body"),
                    (20, "Bird Head"),
                    (21, "Bird Left Eye"),
                    (22, "Bird Right Eye"),
                    (23, "Aircraft Body"),
                    (25, "Aircraft Cockpit"),
                    (26, "Train Front"),
                    (27, "Train Cockpit"),
                    (28, "Animal Head (28)"),
                    (29, "Animal Body (29)"),
                ]),
                Conv::Repeat,
            ]),
        ]),
        tag(0x4203, "FaceElementPositions", &[Count(-1), Writable("int16u")]),
        tag(0x4282, "FaceRecInfo", &[SubTable(&FACE_REC_INFO)]),
        tag(0x8000, "FileSource", &[Writable("string")]),
        tag(0x8002, "OrderNumber", &[Writable("int32u")]),
        tag(0x8003, "FrameNumber", &[Writable("int16u")]),
        tag(0xb211, "Parallax", &[Writable("rational64s")]),
    ],
    ..TableDef::new("FujiFilm::Main")
};

/// Focus Priority settings, tag 0x102b (X-T3, 9607)
pub static PRIORITY_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    tags: &[
        key("0.1", "AF-SPriority", &[Mask(0xf), PrintMap(&[(1, "Release"), (2, "Focus")])]),
        key("0.2", "AF-CPriority", &[Mask(0xf0), PrintMap(&[(1, "Release"), (2, "Focus")])]),
    ],
    ..TableDef::binary_rw("FujiFilm::PrioritySettings")
};

/// Tags in RAF images.
pub static RAF: TableDef = TableDef {
    groups: ["RAF", "RAF", "Image"],
    process: Some(process_fuji_dir),
    priority: Some(0),
    tags: &[
        tag(0x0100, "RawImageFullSize", &[
            Group1("RAF2"),
            Format("int16u"),
            Count(2),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        tag(0x0110, "RawImageCropTopLeft", &[Format("int16u"), Count(2)]),
        tag(0x0111, "RawImageCroppedSize", &[
            Format("int16u"),
            Count(2),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        tag(0x0115, "RawImageAspectRatio", &[
            Format("int16u"),
            Count(2),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", ":", "")),
        ]),
        tag(0x0117, "RawZoomActive", &[Format("int32u"), Count(1), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0118, "RawZoomTopLeft", &[
            Format("int16u"),
            Count(2),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        tag(0x0119, "RawZoomSize", &[
            Format("int16u"),
            Count(2),
            ValueConv(|v, _| v.words().reversed().join(" ")),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        choice(id(0x0121), &[
            info("RawImageSize", &[
                Condition(|cx| cx.model() == "FinePixS2Pro"),
                Format("int16u"),
                Count(2),
                ValueConv(|v, _| {
                    let mut v = v.words();
                    v[0] = &v[0] * 2;
                    v[1] = &v[1] / 2;
                    v.join(" ")
                }),
                PrintConv(|v, _| v.tr(" ", "x", "")),
            ]),
            info("RawImageSize", &[
                Format("int16u"),
                Count(2),
                ValueConv(|v, cx| {
                    let mut v = v.words().reversed();
                    if cx.get("FujiLayout").truthy() {
                        v[0] = &v[0] / 2;
                        v[1] = &v[1] * 2;
                    }
                    v.join(" ")
                }),
                PrintConv(|v, _| v.tr(" ", "x", "")),
            ]),
        ]),
        tag(0x0130, "FujiLayout", &[
            Format("int8u"),
            RawConv(|v, cx| {
                let v_ = v.words()[0].clone();
                cx.set("FujiLayout", if (v_ & 0x80).truthy() { 1 } else { 0 });
                v.clone()
            }),
        ]),
        tag(0x0131, "XTransLayout", &[
            Description("X-Trans Layout"),
            Format("int8u"),
            Count(36),
            PrintConv(|v, _| re!("......").find_all(v.tr("012 ", "RGB", "d")).join(" ")),
        ]),
        tag(0x2000, "WB_GRGBLevelsAuto", &[Format("int16u"), Count(4)]),
        tag(0x2100, "WB_GRGBLevelsDaylight", &[Format("int16u"), Count(4)]),
        tag(0x2200, "WB_GRGBLevelsCloudy", &[Format("int16u"), Count(4)]),
        tag(0x2300, "WB_GRGBLevelsDaylightFluor", &[Format("int16u"), Count(4)]),
        tag(0x2301, "WB_GRGBLevelsDayWhiteFluor", &[Format("int16u"), Count(4)]),
        tag(0x2302, "WB_GRGBLevelsWhiteFluorescent", &[Format("int16u"), Count(4)]),
        tag(0x2310, "WB_GRGBLevelsWarmWhiteFluor", &[Format("int16u"), Count(4)]),
        tag(0x2311, "WB_GRGBLevelsLivingRoomWarmWhiteFluor", &[Format("int16u"), Count(4)]),
        tag(0x2400, "WB_GRGBLevelsTungsten", &[Format("int16u"), Count(4)]),
        tag(0x2410, "WB_GRGBLevelsFlash", &[Format("int16u"), Count(4)]),
        tag(0x2ff0, "WB_GRGBLevels", &[Format("int16u"), Count(4)]),
        tag(0x9200, "RelativeExposure", &[
            Format("rational32s"),
            ValueConv(|v, _| ln(v) / LN_2),
            ValueConvInv(|v, _| exp(v * LN_2)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x9650, "RawExposureBias", &[
            Format("rational32s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0xc000, "RAFData", &[SubDirectory(&SubDir { byte_order: "Little-endian", ..SubDir::of(&RAF_DATA) })]),
    ],
    ..TableDef::new("FujiFilm::RAF")
};

pub static RAF_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    data_members: &[id(0), id(4), id(8)],
    tags: &[
        tag(0, "RawImageWidth", &[
            Format("int32u"),
            DataMember("FujiWidth"),
            RawConv(|v, cx| if v < 10000 { cx.keep("FujiWidth", v) } else { Undef }),
            ValueConv(|v, cx| if cx.get("FujiLayout").truthy() { v / 2 } else { v.clone() }),
        ]),
        choice(id(4), &[
            info("RawImageWidth", &[
                Condition(|cx| !cx.get("FujiWidth").truthy()),
                Format("int32u"),
                DataMember("FujiWidth"),
                RawConv(|v, cx| if v < 10000 { cx.keep("FujiWidth", v) } else { Undef }),
                ValueConv(|v, cx| if cx.get("FujiLayout").truthy() { v / 2 } else { v.clone() }),
            ]),
            info("RawImageHeight", &[
                Format("int32u"),
                DataMember("FujiHeight"),
                RawConv(|v, cx| cx.keep("FujiHeight", v)),
                ValueConv(|v, cx| if cx.get("FujiLayout").truthy() { v * 2 } else { v.clone() }),
            ]),
        ]),
        choice(id(8), &[
            info("RawImageWidth", &[
                Condition(|cx| !cx.get("FujiWidth").truthy()),
                Format("int32u"),
                DataMember("FujiWidth"),
                RawConv(|v, cx| if v < 10000 { cx.keep("FujiWidth", v) } else { Undef }),
                ValueConv(|v, cx| if cx.get("FujiLayout").truthy() { v / 2 } else { v.clone() }),
            ]),
            info("RawImageHeight", &[
                Condition(|cx| !cx.get("FujiHeight").truthy()),
                Format("int32u"),
                DataMember("FujiHeight"),
                RawConv(|v, cx| cx.keep("FujiHeight", v)),
                ValueConv(|v, cx| if cx.get("FujiLayout").truthy() { v * 2 } else { v.clone() }),
            ]),
        ]),
        tag(12, "RawImageHeight", &[
            Condition(|cx| !cx.get("FujiHeight").truthy()),
            Format("int32u"),
            ValueConv(|v, cx| if cx.get("FujiLayout").truthy() { v * 2 } else { v.clone() }),
        ]),
    ],
    ..TableDef::binary("FujiFilm::RAFData")
};

/// Tags extracted from RAF header.
pub static RAF_HEADER: TableDef = TableDef {
    groups: ["RAF", "RAF", "Image"],
    tags: &[
        tag(60, "FirmwareVersion", &[Format("undef[4]")]),
        tag(108, "RAFCompression", &[
            StartsWith(b"\0\0\0"),
            Format("int32u"),
            PrintMap(&[(0, "Uncompressed"), (2, "Lossless"), (3, "Lossy")]),
        ]),
    ],
    ..TableDef::binary("FujiFilm::RAFHeader")
};

/// The user can also choose the settings.
fn custom_setting(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if inverse {
        return re!(r"(0x\w+)").captures(v).map_or(Undef, |c| hex(&c[1]));
    }
    sprintf!("Set 6 (custom 0x%.3x)", v)
}

/// The size of the zone is in one byte: "3 x 5"
fn zone_size(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if !inverse {
        return cat![v & 0x0f, " x ", v >> 5];
    }
    let size = re!(r"(\d+)").find_all(v);
    if !size[0].truthy() || !size[1].truthy() {
        return 0.into();
    }
    ((&size[1] << 5) & 0xf0) | (&size[0] & 0x0f)
}
