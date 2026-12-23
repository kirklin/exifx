// SPDX-License-Identifier: GPL-3.0-or-later
//! Ricoh EXIF maker notes tags.

use super::{print_date, print_im};
use super::def::{choice, id, info, key, tag, Base, Lookup, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::gps::{to_dms, DmsFormat};
use crate::formats::ricoh::{process_ricoh_rdt, process_ricoh_rmeta, process_ricoh_text};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Information stored in Ricoh AVI images.
pub static AVI: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    tags: &[
        key("mnrt", "MakerNoteRicoh", &[SubDirectory(&SubDir {
            start: Some(Start::Value(8)),
            base: Some(Base::At(8)),
            byte_order: "BigEndian",
            ..SubDir::of(&MAIN)
        })]),
        key("rdc2", "RicohRDC2", &[Unknown, ValueConv(|v, _| unpack1("H*", v))]),
        key("thum", "ThumbnailImage", &[Group2("Preview"), Binary]),
        key("ucmt", "Comment", &[ValueConv(|v, _| {
            let t = re!(r"^(Unicode\x00|ASCII\x00\x00\x00)").replace(v, "");
            let t = t.tr("\0", "", "d");
            re!(r"\s+$").replace(&t, "")
        })]),
    ],
    ..TableDef::new("Ricoh::AVI")
};

/// Lens types for Ricoh GXR.
pub static RICOH_LENS_IDS: TextNames = &[
    ("RL1", "GR Lens A12 50mm F2.5 Macro"),
    ("RL2", "Ricoh Lens S10 24-70mm F2.5-4.4 VC"),
    ("RL3", "Ricoh Lens P10 28-300mm F3.5-5.6 VC"),
    ("RL5", "GR Lens A12 28mm F2.5"),
    ("RL6", "Ricoh Lens A16 24-85mm F3.5-5.5"),
    ("RL8", "Mount A12"),
];

/// Ricoh composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[
        key("LensID", "", &[
            Require(&[(0, "Ricoh:LensFirmware")]),
            RawConv(|_, cx| when(cx.val[0].truthy(), &cx.val[0])),
            ValueConv(|v, _| re!(r"\s*:.*").replace(v, "")),
            PrintText(RICOH_LENS_IDS),
        ]),
        key("RicohPitch", "", &[
            Require(&[(0, "Ricoh:Accelerometer")]),
            ValueConv(|v, _| {
                let v = v.words();
                v[1].clone()
            }),
        ]),
        key("RicohRoll", "", &[
            Require(&[(0, "Ricoh:Accelerometer")]),
            ValueConv(|v, _| {
                let v = v.words();
                if v[0] <= 180 { v[0].clone() } else { &v[0] - 360 }
            }),
        ]),
    ],
    ..TableDef::new("Ricoh::Composite")
};

/// Face detection information.
pub static FACE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(181)],
    tags: &[
        tag(181, "FacesDetected", &[DataMember("FacesDetected"), RawConv(|v, cx| cx.keep("FacesDetected", v))]),
        tag(182, "FaceDetectFrameSize", &[Format("int16u[2]")]),
        tag(188, "Face1Position", &[Condition(|cx| cx.get("FacesDetected") >= 1), Format("int16u[4]")]),
        tag(200, "Face2Position", &[Condition(|cx| cx.get("FacesDetected") >= 2), Format("int16u[4]")]),
        tag(212, "Face3Position", &[Condition(|cx| cx.get("FacesDetected") >= 3), Format("int16u[4]")]),
        tag(224, "Face4Position", &[Condition(|cx| cx.get("FacesDetected") >= 4), Format("int16u[4]")]),
        tag(236, "Face5Position", &[Condition(|cx| cx.get("FacesDetected") >= 5), Format("int16u[4]")]),
        tag(248, "Face6Position", &[Condition(|cx| cx.get("FacesDetected") >= 6), Format("int16u[4]")]),
        tag(260, "Face7Position", &[Condition(|cx| cx.get("FacesDetected") >= 7), Format("int16u[4]")]),
        tag(272, "Face8Position", &[Condition(|cx| cx.get("FacesDetected") >= 8), Format("int16u[4]")]),
    ],
    ..TableDef::binary_rw("Ricoh::FaceInfo")
};

/// Firmware version information.
pub static FIRMWARE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    tags: &[
        tag(0, "FirmwareRevision", &[Format("string[12]")]),
        tag(12, "FirmwareRevision2", &[Format("string[12]")]),
    ],
    ..TableDef::binary_rw("Ricoh::FirmwareInfo")
};

/// Ricoh image info.
pub static IMAGE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    is_offset: &[id(28)],
    tags: &[
        tag(0, "RicohImageWidth", &[Format("int16u")]),
        tag(2, "RicohImageHeight", &[Format("int16u")]),
        tag(6, "RicohDate", &[
            Group2("Time"),
            Format("int8u[7]"),
            ValueConv(|v, _| sprintf!("%.2x%.2x:%.2x:%.2x %.2x:%.2x:%.2x", v.words())),
            ValueConvInv(|v, _| {
                let mut vals = re!(r"(\d{1,2})").find_all(v);
                if vals.len() < 7 {
                    vals.push(0);
                }
                vals.map(|t| hex(t)).join(" ")
            }),
        ]),
        tag(28, "PreviewImageStart", &[
            Protected(2),
            Format("int16u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(30),
            IsOffset,
            RawConvInv(|v, cx| {
                if cx.get("FILE_TYPE") == "JPEG" {
                    return v.clone();
                }
                warn("\n");
                Undef
            }),
        ]),
        tag(30, "PreviewImageLength", &[
            Protected(2),
            Format("int16u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(28),
            RawConvInv(|v, cx| {
                if cx.get("FILE_TYPE") == "JPEG" {
                    return v.clone();
                }
                warn("\n");
                Undef
            }),
        ]),
        tag(32, "FlashMode", &[PrintMap(&[(0, "Off"), (1, "Auto"), (2, "On")])]),
        tag(33, "Macro", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(34, "Sharpness", &[PrintMap(&[(0, "Sharp"), (1, "Normal"), (2, "Soft")])]),
        tag(38, "WhiteBalance", &[PrintMap(&[
            (0, "Auto"),
            (1, "Daylight"),
            (2, "Cloudy"),
            (3, "Tungsten"),
            (4, "Fluorescent"),
            (5, "Manual"),
            (7, "Detail"),
            (9, "Multi-pattern Auto"),
        ])]),
        tag(39, "ISOSetting", &[PrintMap(&[
            (0, "Auto"),
            (1, "64"),
            (2, "100"),
            (4, "200"),
            (6, "400"),
            (7, "800"),
            (8, "1600"),
            (9, "Auto"),
            (10, "3200"),
            (11, "100 (Low)"),
        ])]),
        tag(40, "Saturation", &[PrintMap(&[
            (0, "High"),
            (1, "Normal"),
            (2, "Low"),
            (3, "B&W"),
            (6, "Toning Effect"),
            (9, "Vivid"),
            (10, "Natural"),
        ])]),
    ],
    ..TableDef::binary_rw("Ricoh::ImageInfo")
};

pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0001, "MakerNoteType", &[Writable("string")]),
        tag(0x0002, "FirmwareVersion", &[
            Writable("string"),
            PrintConv(|v, _| {
                if let Some(c) = re!(r"^Rev(\d+)$").captures(v) { sprintf!("%.2f", &c[1] / 100) } else { v.clone() }
            }),
            PrintConvInv(|v, _| {
                if let Some(c) = re!(r"^(\d+)\.(\d+)$").captures(v) {
                    sprintf!("Rev%.2d%.2d", c[1], c[2])
                } else {
                    v.clone()
                }
            }),
        ]),
        choice(id(0x0005), &[
            info("SerialNumber", &[
                DataCondition(|cx| re!(r"^[-\w ]+$").is_match(cx.data)),
                Count(16),
                Writable("undef"),
                PrintConv(|v, _| re!("^(.*)(.{8})$").replace(v, "($1)$2")),
                PrintConvInv(|v, _| v.tr("()", "", "d")),
            ]),
            info("InternalSerialNumber", &[
                Count(16),
                Writable("undef"),
                ValueConv(|v, _| unpack1("H*", v)),
                ValueConvInv(|v, _| pack!("H*", v)),
            ]),
        ]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
        tag(0x1000, "RecordingFormat", &[Writable("int16u"), PrintMap(&[(2, "JPEG"), (3, "DNG")])]),
        choice(id(0x1001), &[
            info("ImageInfo", &[DataCondition(|cx| cx.format != "int16u"), SubTable(&IMAGE_INFO)]),
            info("ExposureProgram", &[
                Writable("int16u"),
                PrintMap(&[
                    (1, "Auto"),
                    (2, "Program AE"),
                    (3, "Aperture-priority AE"),
                    (4, "Shutter speed priority AE"),
                    (5, "Shutter/aperture priority AE"),
                    (6, "Manual"),
                    (7, "Movie"),
                ]),
            ]),
        ]),
        tag(0x1002, "DriveMode", &[
            DataCondition(|cx| cx.format == "int16u"),
            Writable("int16u"),
            PrintMap(&[(0, "Single-frame"), (1, "Continuous"), (8, "AF-priority Continuous")]),
        ]),
        choice(id(0x1003), &[
            info("Sharpness", &[
                DataCondition(|cx| cx.format != "int16u"),
                Writable("int32u"),
                PrintMap(&[(0, "Sharp"), (1, "Normal"), (2, "Soft")]),
            ]),
            info("WhiteBalance", &[
                Writable("int16u"),
                PrintMap(&[
                    (0, "Auto"),
                    (1, "Multi-P Auto"),
                    (2, "Daylight"),
                    (3, "Cloudy"),
                    (4, "Incandescent 1"),
                    (5, "Incandescent 2"),
                    (6, "Daylight Fluorescent"),
                    (7, "Neutral White Fluorescent"),
                    (8, "Cool White Fluorescent"),
                    (9, "Warm White Fluorescent"),
                    (10, "Manual"),
                    (11, "Kelvin"),
                    (12, "Shade"),
                ]),
            ]),
        ]),
        tag(0x1004, "WhiteBalanceFineTune", &[
            DataCondition(|cx| cx.format == "int16u"),
            Format("int16s"),
            Writable("int16u"),
        ]),
        tag(0x1006, "FocusMode", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Manual"),
                (2, "Multi AF"),
                (3, "Spot AF"),
                (4, "Snap"),
                (5, "Infinity"),
                (7, "Face Detect"),
                (8, "Subject Tracking"),
                (9, "Pinpoint AF"),
                (10, "Movie"),
            ]),
        ]),
        tag(0x1007, "AutoBracketing", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (9, "AE"), (11, "WB"), (16, "DR"), (17, "Contrast"), (18, "WB2"), (19, "Effect")]),
        ]),
        tag(0x1009, "MacroMode", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x100a, "FlashMode", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Auto, Fired"),
                (2, "On"),
                (3, "Auto, Fired, Red-eye reduction"),
                (4, "Slow Sync"),
                (5, "Manual"),
                (6, "On, Red-eye reduction"),
                (7, "Synchro, Red-eye reduction"),
                (8, "Auto, Did not fire"),
            ]),
        ]),
        tag(0x100b, "FlashExposureComp", &[
            Writable("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x100c, "ManualFlashOutput", &[
            Writable("rational64s"),
            PrintMap(&[
                (-288, "1/64"),
                (-240, "1/32"),
                (-216, "1/22"),
                (-192, "1/16"),
                (-168, "1/11"),
                (-144, "1/8"),
                (-120, "1/5.6"),
                (-96, "1/4"),
                (-72, "1/2.8"),
                (-48, "1/2"),
                (-24, "1/1.4"),
                (0, "Full"),
            ]),
        ]),
        tag(0x100d, "FullPressSnap", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x100e, "DynamicRangeExpansion", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (3, "Weak"), (4, "Medium"), (5, "Strong")]),
        ]),
        tag(0x100f, "NoiseReduction", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Weak"), (2, "Medium"), (3, "Strong")]),
        ]),
        tag(0x1010, "ImageEffects", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Standard"),
                (1, "Vivid"),
                (3, "Black & White"),
                (5, "B&W Toning Effect"),
                (6, "Setting 1"),
                (7, "Setting 2"),
                (9, "High-contrast B&W"),
                (10, "Cross Process"),
                (11, "Positive Film"),
                (12, "Bleach Bypass"),
                (13, "Retro"),
                (15, "Miniature"),
                (17, "High Key"),
            ]),
        ]),
        tag(0x1011, "Vignetting", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Low"), (2, "Medium"), (3, "High")]),
        ]),
        tag(0x1012, "Contrast", &[
            Format("int32s"),
            Writable("int32u"),
            PrintLookup(&Lookup {
                numbers: &[(2147483647, "MAX")],
                other: Some(|v, _, _| v.clone()),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x1013, "Saturation", &[Writable("int32u")]),
        tag(0x1014, "Sharpness", &[Writable("int32u")]),
        tag(0x1015, "ToningEffect", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Sepia"),
                (2, "Red"),
                (3, "Green"),
                (4, "Blue"),
                (5, "Purple"),
                (6, "B&W"),
                (7, "Color"),
            ]),
        ]),
        tag(0x1016, "HueAdjust", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Basic"),
                (2, "Magenta"),
                (3, "Yellow"),
                (4, "Normal"),
                (5, "Warm"),
                (6, "Cool"),
            ]),
        ]),
        tag(0x1017, "WideAdapter", &[Writable("int16u"), PrintMap(&[(0, "Not Attached"), (2, "Attached")])]),
        tag(0x1018, "CropMode", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On (35mm)"), (2, "On (47mm)")])]),
        tag(0x1019, "NDFilter", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x101a, "WBBracketShotNumber", &[Writable("int16u")]),
        tag(0x1200, "AFStatus", &[Writable("int16u"), PrintMap(&[(0, "Out of Focus"), (1, "In Focus")])]),
        tag(0x1201, "AFAreaXPosition1", &[Writable("int32u")]),
        tag(0x1202, "AFAreaYPosition1", &[Writable("int32u")]),
        tag(0x1203, "AFAreaXPosition", &[Writable("int32u")]),
        tag(0x1204, "AFAreaYPosition", &[Writable("int32u")]),
        tag(0x1205, "AFAreaMode", &[Writable("int16u"), PrintMap(&[(0, "Auto"), (2, "Manual")])]),
        tag(0x1307, "ColorTempKelvin", &[Writable("int32u")]),
        tag(0x1308, "ColorTemperature", &[Writable("int32u")]),
        tag(0x1500, "FocalLength", &[
            Writable("rational64u"),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x1601, "SensorWidth", &[Writable("int32u")]),
        tag(0x1602, "SensorHeight", &[Writable("int32u")]),
        tag(0x1603, "CroppedImageWidth", &[Writable("int32u")]),
        tag(0x1604, "CroppedImageHeight", &[Writable("int32u")]),
        choice(id(0x2001), &[
            info("RicohSubdir", &[
                DataCondition(|cx| {
                    !re!(r"^Caplio RR1\b").is_match(cx.model()) && (cx.format != "int32u" || cx.count != 1)
                }),
                SubDirectory(&SubDir {
                    start: Some(Start::Value(20)),
                    byte_order: "BigEndian",
                    validate: Some(|f| f.value.starts_with("[Ricoh Camera Info]")),
                    ..SubDir::of(&SUBDIR)
                }),
            ]),
            info("RicohSubdirIFD", &[
                Condition(|cx| !re!(r"^Caplio RR1\b").is_match(cx.model())),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(20)),
                    byte_order: "BigEndian",
                    ..SubDir::of(&SUBDIR)
                }),
                SubIfd(1),
            ]),
            info("RicohRR1Subdir", &[SubDirectory(&SubDir {
                start: Some(Start::Value(20)),
                base: Some(Base::Start(-20)),
                byte_order: "BigEndian",
                validate: Some(|f| f.value.starts_with("[Ricoh Camera Info]")),
                ..SubDir::of(&SUBDIR)
            })]),
        ]),
        tag(0x4001, "ThetaSubdir", &[
            Group1("MakerNotes"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&THETA_SUBDIR) }),
            SubIfd(1),
        ]),
    ],
    ..TableDef::new("Ricoh::Main")
};

/// Real-time metadata in RDTA atom.
pub static RDTA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Location"],
    process: Some(process_ricoh_rdt),
    tags: &[
        tag(0x0000, "Accelerometer", &[Format("float[3]")]),
        tag(0x0010, "TimeStamp", &[Format("int64u"), ValueConv(|v, _| v * 1e-9)]),
    ],
    ..TableDef::new("Ricoh::RDTA")
};

/// Real-time metadata in RDTB atom.
pub static RDTB: TableDef = TableDef {
    groups: ["MakerNotes", "", "Location"],
    process: Some(process_ricoh_rdt),
    tags: &[
        tag(0x0000, "Gyroscope", &[Format("float[3]")]),
        tag(0x0010, "TimeStamp", &[Format("int64u"), ValueConv(|v, _| v * 1e-9)]),
    ],
    ..TableDef::new("Ricoh::RDTB")
};

/// Real-time metadata in RDTC atom.
pub static RDTC: TableDef = TableDef {
    groups: ["MakerNotes", "", "Location"],
    process: Some(process_ricoh_rdt),
    tags: &[
        tag(0x0000, "MagneticField", &[Format("float[3]")]),
        tag(0x0010, "TimeStamp", &[Format("int64u"), ValueConv(|v, _| v * 1e-9)]),
    ],
    ..TableDef::new("Ricoh::RDTC")
};

/// Real-time metadata in RDTG atom.
pub static RDTG: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    process: Some(process_ricoh_rdt),
    tags: &[
        tag(0x0000, "TimeStamp", &[Format("int64u"), ValueConv(|v, _| v * 1e-9)]),
        tag(0x0064, "FrameNumber", &[]),
    ],
    ..TableDef::new("Ricoh::RDTG")
};

/// Real-time metadata in RDTL atom.
pub static RDTL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Location"],
    tags: &[
        tag(0x0000, "GPSDateTime", &[
            Group2("Time"),
            Format("double"),
            ValueConv(|v, _| unix_time_digits(v * 1e-9, true, 9)),
            PrintConv(print_date),
        ]),
        tag(0x0008, "GPSLatitude", &[
            Format("double"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x0010, "GPSLongitude", &[
            Format("double"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(0x0018, "GPSAltitude", &[
            Format("double"),
            PrintConv(|v, _| cat![
                if let Some(v) = re!("^-").changed(v, "") { cat![v, " m Below"] } else { cat![v, " m Above"] },
                " Sea Level",
            ]),
        ]),
    ],
    ..TableDef::new("Ricoh::RDTL")
};

pub static RMETA: TableDef = TableDef {
    groups: ["APP5", "RMETA", "Image"],
    process: Some(process_ricoh_rmeta),
    tags: &[
        key("Azimuth", "", &[PrintMap(&[
            (1, "N"),
            (2, "NNE"),
            (3, "NE"),
            (4, "ENE"),
            (5, "E"),
            (6, "ESE"),
            (7, "SE"),
            (8, "SSE"),
            (9, "S"),
            (10, "SSW"),
            (11, "SW"),
            (12, "WSW"),
            (13, "W"),
            (14, "WNW"),
            (15, "NW"),
            (16, "NNW"),
        ])]),
        key("Condition", "", &[PrintMap(&[(1, "Good"), (2, "Fair"), (3, "Poor"), (4, "Damaged")])]),
        key("Lit", "", &[PrintMap(&[(1, "Yes"), (2, "No")])]),
        key("Location", "", &[PrintMap(&[
            (1, "Verge"),
            (2, "Gantry"),
            (3, "Central reservation"),
            (4, "Roundabout"),
        ])]),
        key("Sign type", "SignType", &[PrintMap(&[(1, "Directional"), (2, "Warning"), (3, "Information")])]),
        key("_audio", "SoundFile", &[]),
        key("_barcode", "Barcodes", &[IsList]),
    ],
    ..TableDef::new("Ricoh::RMETA")
};

/// Serial/version number information written by GXR.
pub static SERIAL_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    tags: &[
        tag(0, "BodyFirmware", &[Format("string[16]")]),
        tag(16, "BodySerialNumber", &[Format("string[16]")]),
        tag(32, "LensFirmware", &[Format("string[16]")]),
        tag(48, "LensSerialNumber", &[Format("string[16]")]),
    ],
    ..TableDef::binary_rw("Ricoh::SerialInfo")
};

/// Ricoh subdirectory tags NOTE: this subdir is currently not writable because the offsets would require special code
/// to handle the funny start location and base offset.
pub static SUBDIR: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0004, "ManufactureDate1", &[Group2("Time"), Count(20), Writable("string")]),
        tag(0x0005, "ManufactureDate2", &[Group2("Time"), Count(20), Writable("string")]),
        tag(0x001a, "FaceInfo", &[SubTable(&FACE_INFO)]),
        tag(0x0029, "FirmwareInfo", &[SubTable(&FIRMWARE_INFO)]),
        tag(0x002a, "NoiseReduction", &[
            Writable("int32u"),
            PrintMap(&[(0, "Off"), (1, "Weak"), (2, "Strong"), (3, "Max")]),
        ]),
        tag(0x002c, "SerialInfo", &[SubTable(&SERIAL_INFO)]),
    ],
    ..TableDef::new("Ricoh::Subdir")
};

/// Ricoh text-type maker notes.
pub static TEXT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_ricoh_text),
    tags: &[
        key("Bg", "BlueGain", &[]),
        key("Gg", "GreenGain", &[]),
        key("Rev", "FirmwareVersion", &[
            PrintConv(|v, _| if re!(r"^\d+$").is_match(v) { sprintf!("%.2f", v / 100) } else { v.clone() }),
            PrintConvInv(|v, _| {
                if let Some(c) = re!(r"^(\d+)\.(\d+)$").captures(v) {
                    sprintf!("%.2d%.2d", c[1], c[2])
                } else {
                    v.clone()
                }
            }),
        ]),
        key("Rg", "RedGain", &[]),
        key("Rv", "FirmwareVersion", &[
            PrintConv(|v, _| if re!(r"^\d+$").is_match(v) { sprintf!("%.2f", v / 100) } else { v.clone() }),
            PrintConvInv(|v, _| {
                if let Some(c) = re!(r"^(\d+)\.(\d+)$").captures(v) {
                    sprintf!("%.2d%.2d", c[1], c[2])
                } else {
                    v.clone()
                }
            }),
        ]),
    ],
    ..TableDef::new("Ricoh::Text")
};

/// Ricoh Theta subdirectory tags - Contains orientation information.
pub static THETA_SUBDIR: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0003, "Accelerometer", &[Count(2), Writable("rational64s")]),
        tag(0x0004, "Compass", &[Writable("rational64u")]),
        tag(0x000a, "TimeZone", &[Writable("string")]),
    ],
    ..TableDef::new("Ricoh::ThetaSubdir")
};

/// Ricoh type 2 maker notes (similar to Kodak::Type11 and GE::Main)
pub static TYPE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0x0207, "RicohModel", &[Writable("string")]),
        tag(0x0300, "RicohMake", &[Writable("undef"), ValueConv(|v, _| re!(" *$").replace(v, ""))]),
    ],
    ..TableDef::new("Ricoh::Type2")
};
