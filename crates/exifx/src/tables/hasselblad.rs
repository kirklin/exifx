// SPDX-License-Identifier: GPL-3.0-or-later
//! Hasselblad EXIF maker notes tags.

use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

pub static AF_DIAG: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FocusMode2", &[
            Format("undef[50]"),
            NotWritable,
            RawConv(|v, _| {
                if v.starts_with("AF_DEBUG_INFO: no valid AF debug info, maybe MF") {
                    return 0.into();
                }
                if v.starts_with("AF_DEBUG_INFO: focus point") {
                    return 1.into();
                }
                Undef
            }),
            PrintMap(&[(0, "MF"), (1, "AF")]),
        ]),
        tag(805, "FocusPointMode", &[
            Condition(|cx| re!(r"X2D II\b").is_match(cx.model())),
            PrintMap(&[(0, "Spot"), (2, "Wide"), (3, "Expanded Spot"), (5, "Custom")]),
        ]),
    ],
    ..TableDef::binary_rw("Hasselblad::AFDiag")
};

/// Focus information.
pub static FOCUS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FocusMode", &[PrintMap(&[(2, "MF"), (66, "AF-S"), (130, "AF-C")])]),
        tag(5, "FocusDetectionFlag", &[Unknown]),
    ],
    ..TableDef::binary_rw("Hasselblad::FocusInfo")
};

/// Older Hasselblad maker notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    tags: &[
        tag(0x0005, "WhiteBalance", &[
            Writable("int32u"),
            ValueConv(|v, _| v & 0xff),
            PrintMap(&[
                (1, "Auto"),
                (2, "Daylight"),
                (3, "Tungsten"),
                (4, "Fluorescent"),
                (5, "Flash"),
                (6, "Manual"),
                (10, "Cloudy"),
                (11, "Shade"),
            ]),
        ]),
        tag(0x0011, "SensorCode", &[Writable("int32u")]),
        tag(0x0012, "HasselbladModelID", &[
            Writable("int32u"),
            PrintMap(&[
                (15, "Ixpress CF132"),
                (18, "H2D"),
                (19, "CFV"),
                (22, "H3D-39 II"),
                (25, "CFV-39"),
                (28, "H3D"),
                (50, "H5D"),
                (53, "CFV-50c"),
                (60, "H6D"),
                (61, "H6D-100cMS"),
                (64, "X1D"),
                (66, "X1D II 50C"),
                (68, "CFV II 50C"),
                (69, "X2D 100C"),
                (70, "CFV 100C"),
                (71, "X2D II 100C"),
            ]),
        ]),
        tag(0x0015, "HasselbladModel", &[Writable("string")]),
        tag(0x0016, "CoatingCode", &[Writable("int32u")]),
        tag(0x0017, "FocusInfo", &[SubTable(&FOCUS_INFO)]),
        tag(0x0028, "PhocusSoftwareVersion", &[Writable("string")]),
        tag(0x0047, "AFBox", &[
            Count(7),
            Writable("int16u"),
            PrintConv(|v, _| {
                re!(r"^(\d+) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)$").replace(
                    v,
                    "Count=$1 Center=$2,$3 Size=$4,$5 Unknown=$6,$7",
                )
            }),
            PrintConvInv(|v, _| re!(r"\d+").find_all(v).join(" ")),
        ]),
        tag(0x004a, "ShutterMode", &[Writable("int16u"), PrintMap(&[(0, "Mechanical"), (1, "Electronic")])]),
        tag(0x004b, "AFDiag", &[SubTable(&AF_DIAG)]),
        tag(0x005b, "DriveMode", &[
            Writable("int32s"),
            PrintMap(&[
                (0, "Single Shot"),
                (1, "Continuous"),
                (2, "Self-timer"),
                (3, "Interval"),
                (4, "Exposure Bracketing"),
                (5, "Focus Bracketing"),
            ]),
        ]),
        tag(0x0060, "UnknownID", &[Writable("string")]),
        tag(0x0061, "SerialNumber", &[Writable("string")]),
        tag(0x0079, "SubjectInfo", &[SubTable(&SUBJECT_INFO)]),
    ],
    ..TableDef::new("Hasselblad::Main")
};

pub static SUBJECT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "SubjectsDetected", &[
        Condition(|cx| re!(r"X2D II\b").is_match(cx.model())),
        PrintMap(&[(0, "Single Subject"), (1, "Multiple Subjects")]),
    ])],
    ..TableDef::binary_rw("Hasselblad::SubjectInfo")
};
