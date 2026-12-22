// SPDX-License-Identifier: GPL-3.0-or-later
//! Pentax/Asahi EXIF maker notes tags.

use super::{print_im, Cx};
use super::def::{choice, id, info, key, tag, text_id, Base, Conv, Data, Lookup, Names, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::exif::{convert_fraction, exif_date, print_exposure_time};
use crate::formats::gps::{convert_time_stamp, print_time_stamp, to_degrees, to_dms, DmsFormat};
use crate::formats::hp::process_hp;
use crate::formats::pentax::{
    af_areas_k3iii, af_point_names_k3iii, af_point_values_k3iii, crypt_shutter_count, decode_af_points, parse_filter,
    pentax_ev, pentax_ev_inv, print_filter,
};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Order of selectable K-3iii AF points. The array looks like this: B1 C1 E1 G1 I1 K1 L1 A3 B3 C3 E3 G3 I3 K3 L3 M3
/// A5 B5 C5 E5 G5 I5 K5 L5 M5 A7 B7 C7 E7 G7 I7 K7 L7 M7 B9 C9 E9 G9 I9 K9 L9.
pub static K3III_AF: &[&str] = &[
    "C1", "E1", "G1", "I1", "K1", "C3", "E3", "G3", "I3", "K3", "C5", "E5", "G5", "I5", "K5", "C7",
    "E7", "G7", "I7", "K7", "C9", "E9", "G9", "I9", "K9", "A5", "M5", "B3", "L3", "B5", "L5", "B7",
    "L7", "B1", "L1", "B9", "L9", "A3", "M3", "A7", "M7", "D1", "F1", "H1", "J1", "D3", "F3", "H3",
    "J3", "D5", "F5", "H5", "J5", "D7", "F7", "H7", "J7", "D9", "F9", "H9", "J9", "C2", "E2", "G2",
    "I2", "K2", "C4", "E4", "G4", "I4", "K4", "C6", "E6", "G6", "I6", "K6", "C8", "E8", "G8", "I8",
    "K8", "B2", "L2", "B4", "L4", "B6", "L6", "B8", "L8", "A1", "M1", "A2", "M2", "A4", "M4", "A6",
    "M6", "A8", "M8", "A9", "M9",
];

/// Auto-exposure information.
pub static AE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(7)],
    tags: &[
        tag(0, "AEExposureTime", &[
            ValueConv(|v, _| 24 * exp(-(v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| -ln(v / 24) * 8 / LN_2 + 32),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(1, "AEAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(2, "AE_ISO", &[
            ValueConv(|v, _| 100 * exp((v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| ln(v / 100) * 8 / LN_2 + 32),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(3, "AEXv", &[ValueConv(|v, _| (v - 64) / 8), ValueConvInv(|v, _| v * 8 + 64)]),
        tag(4, "AEBXv", &[Format("int8s"), ValueConv(|v, _| v / 8), ValueConvInv(|v, _| v * 8)]),
        tag(5, "AEMinExposureTime", &[
            ValueConv(|v, _| 24 * exp(-(v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| -ln(v / 24) * 8 / LN_2 + 32),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(6, "AEProgramMode", &[PrintMap(&[
            (0, "M, P or TAv"),
            (1, "Av, B or X"),
            (2, "Tv"),
            (3, "Sv or Green Mode"),
            (8, "Hi-speed Program"),
            (11, "Hi-speed Program (P-Shift)"),
            (16, "DOF Program"),
            (19, "DOF Program (P-Shift)"),
            (24, "MTF Program"),
            (27, "MTF Program (P-Shift)"),
            (35, "Standard"),
            (43, "Portrait"),
            (51, "Landscape"),
            (59, "Macro"),
            (67, "Sport"),
            (75, "Night Scene Portrait"),
            (83, "No Flash"),
            (91, "Night Scene"),
            (99, "Surf & Snow"),
            (104, "Night Snap"),
            (107, "Text"),
            (115, "Sunset"),
            (123, "Kids"),
            (131, "Pet"),
            (139, "Candlelight"),
            (144, "SCN"),
            (147, "Museum"),
            (160, "Program"),
            (184, "Shallow DOF Program"),
            (216, "HDR"),
        ])]),
        tag(7, "AEFlags", &[
            NotWritable,
            Hook(|cx| {
                if cx.size > 20 {
                    cx.var_size += 1;
                }
            }),
            RawConv(|v, cx| when(cx.option("Unknown").truthy(), v)),
            PrintBits(&[(3, "AE lock"), (4, "Flash recommended?"), (7, "Aperture wide open")]),
        ]),
        tag(8, "AEApertureSteps", &[
            PrintConv(|v, _| if v == 255 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if v == "n/a" { 255.into() } else { v.clone() }),
        ]),
        tag(9, "AEMaxAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(10, "AEMaxAperture2", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(11, "AEMinAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(12, "AEMeteringMode", &[PrintLookup(&Lookup {
            numbers: &[(0, "Multi-segment")],
            bits: Some(&[(4, "Center-weighted average"), (5, "Spot")]),
            ..Lookup::EMPTY
        })]),
        tag(13, "AEWhiteBalance", &[
            Condition(|cx| cx.get("AEInfoSize") == 24),
            Mask(0xf0),
            PrintMap(&[
                (0, "Standard"),
                (1, "Daylight"),
                (2, "Shade"),
                (3, "Cloudy"),
                (4, "Daylight Fluorescent"),
                (5, "Day White Fluorescent"),
                (6, "White Fluorescent"),
                (7, "Tungsten"),
                (8, "Unknown"),
            ]),
        ]),
        tag(14, "FlashExposureCompSet", &[
            Description("Flash Exposure Comp. Setting"),
            Format("int8s"),
            ValueConv(|v, _| pentax_ev(v)),
            ValueConvInv(|v, _| pentax_ev_inv(v)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(21, "LevelIndicator", &[
            PrintConv(|v, _| if v == 90 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if v == "n/a" { 90.into() } else { v.clone() }),
        ]),
        key("13.1", "AEMeteringMode2", &[
            Condition(|cx| cx.get("AEInfoSize") == 24),
            Mask(0xf),
            PrintLookup(&Lookup {
                numbers: &[(0, "Multi-segment")],
                bits: Some(&[(0, "Center-weighted average"), (1, "Spot")]),
                ..Lookup::EMPTY
            }),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::AEInfo")
};

/// Auto-exposure information for the K-01.
pub static AE_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(2, "AEExposureTime", &[
            ValueConv(|v, _| 24 * exp(-(v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| -ln(v / 24) * 8 / LN_2 + 32),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(3, "AEAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(4, "AE_ISO", &[
            ValueConv(|v, _| 100 * exp((v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| ln(v / 100) * 8 / LN_2 + 32),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(5, "AEXv", &[ValueConv(|v, _| (v - 64) / 8), ValueConvInv(|v, _| v * 8 + 64)]),
        tag(6, "AEBXv", &[Format("int8s"), ValueConv(|v, _| v / 8), ValueConvInv(|v, _| v * 8)]),
        tag(8, "AEError", &[Format("int8s"), ValueConv(|v, _| -(v - 64) / 8), ValueConvInv(|v, _| -v * 8 + 64)]),
        tag(11, "AEApertureSteps", &[
            PrintConv(|v, _| if v == 255 { "n/a".into() } else { v.clone() }),
            PrintConvInv(|v, _| if v == "n/a" { 255.into() } else { v.clone() }),
        ]),
        tag(15, "SceneMode", &[PrintMap(&[
            (0, "Off"),
            (1, "HDR"),
            (4, "Auto PICT"),
            (5, "Portrait"),
            (6, "Landscape"),
            (7, "Macro"),
            (8, "Sport"),
            (9, "Night Scene Portrait"),
            (10, "No Flash"),
            (11, "Night Scene"),
            (12, "Surf & Snow"),
            (14, "Sunset"),
            (15, "Kids"),
            (16, "Pet"),
            (17, "Candlelight"),
            (18, "Museum"),
            (20, "Food"),
            (21, "Stage Lighting"),
            (22, "Night Snap"),
            (25, "Night Scene HDR"),
            (26, "Blue Sky"),
            (27, "Forest"),
            (29, "Backlight Silhouette"),
        ])]),
        tag(16, "AEMaxAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(17, "AEMaxAperture2", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(18, "AEMinAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(19, "AEMinExposureTime", &[
            ValueConv(|v, _| 24 * exp(-(v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| -ln(v / 24) * 8 / LN_2 + 32),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::AEInfo2")
};

/// Auto-exposure information for the K-30.
pub static AE_INFO3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(16, "AEExposureTime", &[
            ValueConv(|v, _| 24 * exp(-(v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| -ln(v / 24) * 8 / LN_2 + 32),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(17, "AEAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(18, "AE_ISO", &[
            ValueConv(|v, _| 100 * exp((v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| ln(v / 100) * 8 / LN_2 + 32),
            PrintConv(|v, _| int(v + 0.5)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(28, "AEMaxAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(29, "AEMaxAperture2", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(30, "AEMinAperture", &[
            ValueConv(|v, _| exp((v - 68) * LN_2 / 16)),
            ValueConvInv(|v, _| ln(v) * 16 / LN_2 + 68),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(31, "AEMinExposureTime", &[
            ValueConv(|v, _| 24 * exp(-(v - 32) * LN_2 / 8)),
            ValueConvInv(|v, _| -ln(v / 24) * 8 / LN_2 + 32),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::AEInfo3")
};

/// Unknown auto-exposure information (Q, Q10)
pub static AE_INFO_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Pentax::AEInfoUnknown")
};

/// Auto focus information.
pub static AF_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "AFPointsUnknown1", &[
            Condition(|cx| !cx.model().contains("K-3 Mark III")),
            Unknown,
            Format("int16u"),
            ValueConv(|v, cx| if cx.option("Unknown").truthy() { v.clone() } else { v & 0x7ff }),
            ValueConvInv(|v, _| v.clone()),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)"), (1911, "Central 9 points"), (2047, "All")],
                bits: Some(&[
                    (0, "Upper-left"),
                    (1, "Top"),
                    (2, "Upper-right"),
                    (3, "Left"),
                    (4, "Mid-left"),
                    (5, "Center"),
                    (6, "Mid-right"),
                    (7, "Right"),
                    (8, "Lower-left"),
                    (9, "Bottom"),
                    (10, "Lower-right"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(2, "AFPointsUnknown2", &[
            Condition(|cx| !cx.model().contains("K-3 Mark III")),
            Unknown,
            Format("int16u"),
            ValueConv(|v, cx| if cx.option("Unknown").truthy() { v.clone() } else { v & 0x7ff }),
            ValueConvInv(|v, _| v.clone()),
            PrintLookup(&Lookup {
                numbers: &[(0, "Auto")],
                bits: Some(&[
                    (0, "Upper-left"),
                    (1, "Top"),
                    (2, "Upper-right"),
                    (3, "Left"),
                    (4, "Mid-left"),
                    (5, "Center"),
                    (6, "Mid-right"),
                    (7, "Right"),
                    (8, "Lower-left"),
                    (9, "Bottom"),
                    (10, "Lower-right"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(4, "AFPredictor", &[Format("int16s")]),
        tag(6, "AFDefocus", &[]),
        tag(7, "AFIntegrationTime", &[
            ValueConv(|v, _| v * 2),
            ValueConvInv(|v, _| int(v / 2)),
            PrintConv(|v, _| cat![v, " ms"]),
            PrintConvInv(|v, _| v.tr("0-9", "", "dc")),
        ]),
        tag(11, "AFPointsInFocus", &[
            Condition(|cx| !re!(r"(K-(1|3|70|S1|S2)|KF|KP)\b").is_match(cx.model())),
            PrintMap(&[
                (0, "None"),
                (1, "Lower-left, Bottom"),
                (2, "Bottom"),
                (3, "Lower-right, Bottom"),
                (4, "Mid-left, Center"),
                (5, "Center (horizontal)"),
                (6, "Mid-right, Center"),
                (7, "Upper-left, Top"),
                (8, "Top"),
                (9, "Upper-right, Top"),
                (10, "Right"),
                (11, "Lower-left, Mid-left"),
                (12, "Upper-left, Mid-left"),
                (13, "Bottom, Center"),
                (14, "Top, Center"),
                (15, "Lower-right, Mid-right"),
                (16, "Upper-right, Mid-right"),
                (17, "Left"),
                (18, "Mid-left"),
                (19, "Center (vertical)"),
                (20, "Mid-right"),
            ]),
        ]),
        tag(20, "AFPointValues", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Unknown,
            Format("int16uRev[69]"),
            ValueConv(|v, _| {
                let a = v.words().map(|t| if t > 32767 { t - 65536 } else { t.clone() });
                a.join(" ")
            }),
            PrintConv(|v, _| af_point_values_k3iii(v)),
        ]),
        tag(298, "AFPointsSelected", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Format("int8u[101]"),
            PrintConv(|v, _| af_point_names_k3iii(v, 0)),
        ]),
        tag(399, "AFPointsUnknown", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Unknown,
            Format("int8u[101]"),
            PrintConv(|v, _| af_point_names_k3iii(v, 0)),
        ]),
        tag(506, "LiveView", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(509, "AFHold", &[
            Condition(|cx| cx.model() == "PENTAX K-3 II"),
            PrintMap(&[(0, "Off"), (1, "Short"), (2, "Medium"), (3, "Long")]),
        ]),
        tag(543, "FirstFrameActionInAFC", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            PrintMap(&[(0, "Auto"), (1, "Release Priority"), (2, "Focus Priority")]),
        ]),
        tag(544, "ActionInAFCCont", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            PrintMap(&[(0, "Auto"), (1, "Focus Priority"), (2, "FPS Priority")]),
        ]),
        tag(545, "AFCHold", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Mask(0x3),
            PrintMap(&[(0, "Low"), (1, "Medium"), (2, "High"), (3, "Off")]),
        ]),
        tag(2400, "SubjectRecognition", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        key("545.1", "AFCPointTracking", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Mask(0xc),
            PrintMap(&[(0, "Type 1"), (1, "Type 2"), (2, "Type 3")]),
        ]),
        key("545.2", "AFCSensitivity", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Mask(0x70),
            PrintConv(|v, _| 5 - v),
            PrintConvInv(|v, _| 5 - v),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::AFInfo")
};

pub static AF_INFO_K3III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(2), id(3)],
    tags: &[
        tag(0, "AFInfoK3III", &[Unknown, FormatOf("int16u", |cx| Value::from(cx.size) / 2)]),
        tag(1, "AFSelectionMode", &[
            PrintHex,
            PrintMap(&[
                (0, "Manual Focus"),
                (1, "Spot"),
                (2, "Select (5-points)"),
                (3, "Expanded Area (S)"),
                (4, "Expanded Area (M)"),
                (5, "Expanded Area (L)"),
                (6, "Select (S)"),
                (7, "Zone Select (21-point)"),
                (8, "Select XS"),
                (0xff, "Auto Area"),
                (0x2001, "Contrast-detect Auto Area"),
                (0x2002, "Contrast-detect Select"),
                (0x2003, "Pinpoint"),
                (0x2004, "Tracking"),
                (0x2005, "Continuous"),
                (0x2006, "Face Detection"),
                (0x2007, "Contrast-detect Select (S)"),
                (0x2008, "Contrast-detect Select (M)"),
                (0x2009, "Contrast-detect Select (L)"),
                (0x200a, "Contrast-detect Zone Select"),
                (0x200b, "Contrast-detect Spot"),
            ]),
        ]),
        tag(2, "MaxNumAFPoints", &[RawConv(|v, cx| cx.keep("MaxNumAFPoints", v))]),
        tag(3, "NumAFPoints", &[RawConv(|v, cx| cx.keep("NumAFPoints", v))]),
        tag(7, "AFFrameSize", &[
            Condition(|cx| cx.get("NumAFPoints") > 0),
            Format("int16u[2]"),
            NotWritable,
            PrintConv(|v, _| re!(" ").replace(v, "x")),
        ]),
        tag(11, "AFAreaSize", &[
            DataCondition(|cx| cx.get("NumAFPoints") > 0 && !cx.data.starts_with("\0\0\0\0")),
            Format("int16u[2]"),
            NotWritable,
            PrintConv(|v, _| re!(" ").replace(v, "x")),
        ]),
        key("0.1", "AFMode", &[PrintMap(&[(0, "Phase Detect"), (2, "Contrast Detect"), (255, "Manual Focus")])]),
        key("7.1", "AFAreas", &[
            FormatOf("int16u", |cx| 7 * &cx.val[3]),
            IsList,
            NotWritable,
            PrintConv(|v, _| af_areas_k3iii(v)),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::AFInfoK3III")
};

/// AF point information for the K-1.
pub static AF_POINT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(2)],
    tags: &[
        tag(2, "NumAFPoints", &[Format("int16u"), RawConv(|v, cx| cx.keep("NumAFPoints", v))]),
        tag(4, "AFPointsInFocus", &[
            Condition(|cx| re!(r"K(F|P|-1|-70)\b").is_match(cx.model())),
            FormatOf("int8u", |cx| int((&cx.val[2] + 3) / 4)),
            NotWritable,
            PrintConv(|v, cx| decode_af_points(v, &cx.get("NumAFPoints"), 2, 0x02, 0)),
        ]),
        key("4.1", "AFPointsSelected", &[
            Condition(|cx| re!(r"K(F|P|-1|-70)\b").is_match(cx.model())),
            FormatOf("int8u", |cx| int((&cx.val[2] + 3) / 4)),
            NotWritable,
            PrintConv(|v, cx| decode_af_points(v, &cx.get("NumAFPoints"), 2, 0x03, 0)),
        ]),
        key("4.2", "AFPointsSpecial", &[
            Condition(|cx| re!(r"K(F|P|-1|-70)\b").is_match(cx.model())),
            FormatOf("int8u", |cx| int((&cx.val[2] + 3) / 4)),
            NotWritable,
            PrintConv(|v, cx| decode_af_points(v, &cx.get("NumAFPoints"), 2, 0x03, 0x03)),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::AFPointInfo")
};

/// Pentax metadata in AVI videos.
pub static AVI: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    tags: &[
        key("hymn", "MakerNotes", &[SubDirectory(&SubDir {
            start: Some(Start::At(10)),
            base: Some(Base::Start(0)),
            byte_order: "Unknown",
            ..SubDir::of(&MAIN)
        })]),
        key("mknt", "MakerNotes", &[SubDirectory(&SubDir {
            start: Some(Start::At(10)),
            base: Some(Base::Start(0)),
            byte_order: "Unknown",
            ..SubDir::of(&MAIN)
        })]),
    ],
    ..TableDef::new("Pentax::AVI")
};

/// Automatic white balance settings.
pub static AWB_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "WhiteBalanceAutoAdjustment", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(1, "TungstenAWB", &[PrintMap(&[(0, "Subtle Correction"), (1, "Strong Correction")])]),
    ],
    ..TableDef::binary_rw("Pentax::AWBInfo")
};

/// Battery information.
pub static BATTERY_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        choice(id(2), &[
            info("BodyBatteryADNoLoad", &[
                Condition(|cx| re!(r"(K10D|GX10|K20D|GX20)\b").is_match(cx.model())),
                Description("Body Battery A/D No Load"),
                PrintConv(|v, _| sprintf!("%d (%.1fV, %d%%)", v, v * 8.18 / 186, (v - 155) * 100 / 35)),
                PrintConvInv(|v, _| re!(" .*").replace(v, "")),
            ]),
            info("BodyBatteryADNoLoad", &[
                Condition(|cx| re!(r"(\*ist|K100D|K200D|GX-1[LS]?)\b").is_match(cx.model())),
                Description("Body Battery A/D No Load"),
            ]),
            info("BodyBatteryVoltage1", &[
                Condition(|cx| {
                    re!(r"(645D|645Z|K-(1|01|3|5|7|30|50|70|500|r|x|S[12])|KF|KP)\b").is_match(cx.model())
                        && !cx.model().contains("III")
                }),
                Format("int16u"),
                ValueConv(|v, _| v / 100),
                ValueConvInv(|v, _| v * 100),
                PrintConv(|v, _| sprintf!("%.2f V", v)),
                PrintConvInv(|v, _| {
                    // (the result should be the number, but it is 1 in ExifTool if there is a unit)
                    Value::bool(re!(r"\s*V$").is_match(v))
                }),
            ]),
            info("BodyBatteryState", &[
                Condition(|cx| cx.model().contains("K-3 Mark III")),
                PrintMap(&[
                    (0, "Empty or Missing"),
                    (1, "Almost Empty"),
                    (2, "Running Low"),
                    (3, "Half Full"),
                    (4, "Close to Full"),
                    (5, "Full"),
                ]),
            ]),
        ]),
        choice(id(3), &[
            info("BodyBatteryADLoad", &[
                Condition(|cx| re!(r"(K10D|GX10|K20D|GX20)\b").is_match(cx.model())),
                Description("Body Battery A/D Load"),
                PrintConv(|v, _| sprintf!("%d (%.1fV, %d%%)", v, v * 8.18 / 186, (v - 152) * 100 / 34)),
                PrintConvInv(|v, _| re!(" .*").replace(v, "")),
            ]),
            info("BodyBatteryADLoad", &[
                Condition(|cx| re!(r"(\*ist|K100D|K200D)\b").is_match(cx.model())),
                Description("Body Battery A/D Load"),
            ]),
            info("BodyBatteryPercent", &[Condition(|cx| cx.model().contains("K-3 Mark III"))]),
        ]),
        choice(id(4), &[
            info("GripBatteryADNoLoad", &[
                Condition(|cx| re!(r"(\*ist|K10D|GX10|K20D|GX20|GX-1[LS]?)\b").is_match(cx.model())),
                Description("Grip Battery A/D No Load"),
            ]),
            info("BodyBatteryVoltage2", &[
                Condition(|cx| {
                    re!(r"(645D|645Z|K-(1|01|3|5|7|30|50|70|500|r|x|S[12])|KF|KP)\b").is_match(cx.model())
                        && !cx.model().contains("III")
                }),
                Format("int16u"),
                ValueConv(|v, _| v / 100),
                ValueConvInv(|v, _| v * 100),
                PrintConv(|v, _| sprintf!("%.2f V", v)),
                PrintConvInv(|v, _| {
                    // (the result should be the number, but it is 1 in ExifTool if there is a unit)
                    Value::bool(re!(r"\s*V$").is_match(v))
                }),
            ]),
            info("BodyBatteryVoltage", &[
                Condition(|cx| cx.model().contains("K-3 Mark III")),
                Format("int32u"),
                ValueConv(|v, _| v * 4e-8 + 0.27219),
                ValueConvInv(|v, _| (v - 0.27219) / 4e-8),
                PrintConv(|v, _| sprintf!("%.2f V", v)),
                PrintConvInv(|v, _| {
                    // (the result should be the number, but it is 1 in ExifTool if there is a unit)
                    Value::bool(re!(r"\s*V$").is_match(v))
                }),
            ]),
        ]),
        tag(5, "GripBatteryADLoad", &[
            Condition(|cx| re!(r"(\*ist|K10D|GX10|K20D|GX20)\b").is_match(cx.model())),
            Description("Grip Battery A/D Load"),
        ]),
        tag(6, "BodyBatteryVoltage3", &[
            Condition(|cx| re!(r"(K-5|K-r|645D)\b").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| sprintf!("%.2f V", v)),
            PrintConvInv(|v, _| {
                // (the result should be the number, but it is 1 in ExifTool if there is a unit)
                Value::bool(re!(r"\s*V$").is_match(v))
            }),
        ]),
        tag(8, "BodyBatteryVoltage4", &[
            Condition(|cx| re!(r"(K-5|K-r)\b").is_match(cx.model())),
            Format("int16u"),
            ValueConv(|v, _| v / 100),
            ValueConvInv(|v, _| v * 100),
            PrintConv(|v, _| sprintf!("%.2f V", v)),
            PrintConvInv(|v, _| {
                // (the result should be the number, but it is 1 in ExifTool if there is a unit)
                Value::bool(re!(r"\s*V$").is_match(v))
            }),
        ]),
        tag(16, "GripBatteryState", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            PrintMap(&[
                (0, "Empty or Missing"),
                (1, "Almost Empty"),
                (2, "Running Low"),
                (3, "Half Full"),
                (4, "Close to Full"),
                (5, "Full"),
            ]),
        ]),
        tag(17, "GripBatteryPercent", &[Condition(|cx| cx.model().contains("K-3 Mark III"))]),
        tag(18, "GripBatteryVoltage", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Format("int32u"),
            ValueConv(|v, _| v * 4e-8 + 0.27219),
            ValueConvInv(|v, _| (v - 0.27219) / 4e-8),
            PrintConv(|v, _| sprintf!("%.2f V", v)),
            PrintConvInv(|v, _| {
                // (the result should be the number, but it is 1 in ExifTool if there is a unit)
                Value::bool(re!(r"\s*V$").is_match(v))
            }),
        ]),
        choice(text_id("0.1"), &[
            info("PowerSource", &[
                Condition(|cx| !cx.model().contains("K-3 Mark III")),
                Mask(0xf),
                PrintMap(&[
                    (1, "Camera Battery"),
                    (2, "Body Battery"),
                    (3, "Grip Battery"),
                    (4, "External Power Supply"),
                ]),
            ]),
            info("PowerSource", &[
                Mask(0xf),
                PrintMap(&[(1, "Body Battery"), (2, "Grip Battery"), (4, "External Power Supply")]),
            ]),
        ]),
        key("0.2", "PowerAvailable", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Mask(0xf0),
            PrintBits(&[(0, "Body Battery"), (1, "Grip Battery"), (3, "External Power Supply")]),
        ]),
        choice(text_id("1.1"), &[
            info("BodyBatteryState", &[
                Condition(|cx| re!(r"(\*ist|K100D|K200D|K10D|GX10|K20D|GX20|GX-1[LS]?)\b").is_match(cx.model())),
                Mask(0xf0),
                PrintMap(&[(1, "Empty or Missing"), (2, "Almost Empty"), (3, "Running Low"), (4, "Full")]),
            ]),
            info("BodyBatteryState", &[
                Condition(|cx| !re!(r"(K110D|K2000|K-m|K-3 Mark III)\b").is_match(cx.model())),
                Mask(0xf0),
                PrintMap(&[
                    (1, "Empty or Missing"),
                    (2, "Almost Empty"),
                    (3, "Running Low"),
                    (4, "Close to Full"),
                    (5, "Full"),
                ]),
            ]),
        ]),
        choice(text_id("1.2"), &[info("GripBatteryState", &[
            Condition(|cx| re!(r"(K10D|GX10|K20D|GX20)\b").is_match(cx.model())),
            Mask(0xf),
            PrintMap(&[(1, "Empty or Missing"), (2, "Almost Empty"), (3, "Running Low"), (4, "Full")]),
        ])]),
    ],
    ..TableDef::binary_rw("Pentax::BatteryInfo")
};

/// AF information for K-01 and later.
pub static CAF_POINT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(1)],
    tags: &[
        tag(1, "NumCAFPoints", &[
            RawConv(|v, cx| {
                cx.set("NumCAFPoints", (v & 0x0f) * (v >> 4));
                v.clone()
            }),
            ValueConv(|v, _| (v >> 4) * (v & 0x0f)),
        ]),
        tag(2, "CAFPointsInFocus", &[
            FormatOf("int8u", |cx| int((&cx.val[1] + 3) / 4)),
            NotWritable,
            PrintConv(|v, cx| decode_af_points(v, &cx.get("NumCAFPoints"), 2, 0x02, 0)),
        ]),
        key("1.1", "CAFGridSize", &[
            ValueConv(|v, _| cat![v >> 4, " ", v & 0x0f]),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        key("2.1", "CAFPointsSelected", &[
            FormatOf("int8u", |cx| int((&cx.val[1] + 3) / 4)),
            NotWritable,
            PrintConv(|v, cx| decode_af_points(v, &cx.get("NumCAFPoints"), 2, 0x03, 0)),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::CAFPointInfo")
};

/// Pentax model ID codes.
pub static PENTAX_MODEL_ID: Names = &[
    (0xd, "Optio 330/430"),
    (0x12926, "Optio 230"),
    (0x12958, "Optio 330GS"),
    (0x12962, "Optio 450/550"),
    (0x1296c, "Optio S"),
    (0x12971, "Optio S V1.01"),
    (0x12994, "*ist D"),
    (0x129b2, "Optio 33L"),
    (0x129bc, "Optio 33LF"),
    (0x129c6, "Optio 33WR/43WR/555"),
    (0x129d5, "Optio S4"),
    (0x12a02, "Optio MX"),
    (0x12a0c, "Optio S40"),
    (0x12a16, "Optio S4i"),
    (0x12a34, "Optio 30"),
    (0x12a52, "Optio S30"),
    (0x12a66, "Optio 750Z"),
    (0x12a70, "Optio SV"),
    (0x12a75, "Optio SVi"),
    (0x12a7a, "Optio X"),
    (0x12a8e, "Optio S5i"),
    (0x12a98, "Optio S50"),
    (0x12aa2, "*ist DS"),
    (0x12ab6, "Optio MX4"),
    (0x12ac0, "Optio S5n"),
    (0x12aca, "Optio WP"),
    (0x12afc, "Optio S55"),
    (0x12b10, "Optio S5z"),
    (0x12b1a, "*ist DL"),
    (0x12b24, "Optio S60"),
    (0x12b2e, "Optio S45"),
    (0x12b38, "Optio S6"),
    (0x12b4c, "Optio WPi"),
    (0x12b56, "BenQ DC X600"),
    (0x12b60, "*ist DS2"),
    (0x12b62, "Samsung GX-1S"),
    (0x12b6a, "Optio A10"),
    (0x12b7e, "*ist DL2"),
    (0x12b80, "Samsung GX-1L"),
    (0x12b9c, "K100D"),
    (0x12b9d, "K110D"),
    (0x12ba2, "K100D Super"),
    (0x12bb0, "Optio T10/T20"),
    (0x12be2, "Optio W10"),
    (0x12bf6, "Optio M10"),
    (0x12c1e, "K10D"),
    (0x12c20, "Samsung GX10"),
    (0x12c28, "Optio S7"),
    (0x12c2d, "Optio L20"),
    (0x12c32, "Optio M20"),
    (0x12c3c, "Optio W20"),
    (0x12c46, "Optio A20"),
    (0x12c78, "Optio E30"),
    (0x12c7d, "Optio E35"),
    (0x12c82, "Optio T30"),
    (0x12c8c, "Optio M30"),
    (0x12c91, "Optio L30"),
    (0x12c96, "Optio W30"),
    (0x12ca0, "Optio A30"),
    (0x12cb4, "Optio E40"),
    (0x12cbe, "Optio M40"),
    (0x12cc3, "Optio L40"),
    (0x12cc5, "Optio L36"),
    (0x12cc8, "Optio Z10"),
    (0x12cd2, "K20D"),
    (0x12cd4, "Samsung GX20"),
    (0x12cdc, "Optio S10"),
    (0x12ce6, "Optio A40"),
    (0x12cf0, "Optio V10"),
    (0x12cfa, "K200D"),
    (0x12d04, "Optio S12"),
    (0x12d0e, "Optio E50"),
    (0x12d18, "Optio M50"),
    (0x12d22, "Optio L50"),
    (0x12d2c, "Optio V20"),
    (0x12d40, "Optio W60"),
    (0x12d4a, "Optio M60"),
    (0x12d68, "Optio E60/M90"),
    (0x12d72, "K2000"),
    (0x12d73, "K-m"),
    (0x12d86, "Optio P70"),
    (0x12d90, "Optio L70"),
    (0x12d9a, "Optio E70"),
    (0x12dae, "X70"),
    (0x12db8, "K-7"),
    (0x12dcc, "Optio W80"),
    (0x12dea, "Optio P80"),
    (0x12df4, "Optio WS80"),
    (0x12dfe, "K-x"),
    (0x12e08, "645D"),
    (0x12e12, "Optio E80"),
    (0x12e30, "Optio W90"),
    (0x12e3a, "Optio I-10"),
    (0x12e44, "Optio H90"),
    (0x12e4e, "Optio E90"),
    (0x12e58, "X90"),
    (0x12e6c, "K-r"),
    (0x12e76, "K-5"),
    (0x12e8a, "Optio RS1000/RS1500"),
    (0x12e94, "Optio RZ10"),
    (0x12e9e, "Optio LS1000"),
    (0x12ebc, "Optio WG-1 GPS"),
    (0x12ed0, "Optio S1"),
    (0x12ee4, "Q"),
    (0x12ef8, "K-01"),
    (0x12f0c, "Optio RZ18"),
    (0x12f16, "Optio VS20"),
    (0x12f2a, "Optio WG-2 GPS"),
    (0x12f48, "Optio LS465"),
    (0x12f52, "K-30"),
    (0x12f5c, "X-5"),
    (0x12f66, "Q10"),
    (0x12f70, "K-5 II"),
    (0x12f71, "K-5 II s"),
    (0x12f7a, "Q7"),
    (0x12f84, "MX-1"),
    (0x12f8e, "WG-3 GPS"),
    (0x12f98, "WG-3"),
    (0x12fa2, "WG-10"),
    (0x12fb6, "K-50"),
    (0x12fc0, "K-3"),
    (0x12fca, "K-500"),
    (0x12fde, "WG-4 GPS"),
    (0x12fe8, "WG-4"),
    (0x13006, "WG-20"),
    (0x13010, "645Z"),
    (0x1301a, "K-S1"),
    (0x13024, "K-S2"),
    (0x1302e, "Q-S1"),
    (0x13056, "WG-30"),
    (0x1307e, "WG-30W"),
    (0x13088, "WG-5 GPS"),
    (0x13092, "K-1"),
    (0x1309c, "K-3 II"),
    (0x131f0, "WG-M2"),
    (0x1320e, "GR III"),
    (0x13222, "K-70"),
    (0x1322c, "KP"),
    (0x13240, "K-1 Mark II"),
    (0x13254, "K-3 Mark III"),
    (0x13290, "WG-70"),
    (0x1329a, "GR IIIx"),
    (0x132b8, "KF"),
    (0x132d6, "K-3 Mark III Monochrome"),
    (0x132e0, "GR IV"),
    (0x13330, "GR IV Monochrome"),
];

/// Camera manufacture information.
pub static CAMERA_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PentaxModelID", &[Priority(0), PrintHex, PrintMap(PENTAX_MODEL_ID)]),
        tag(1, "ManufactureDate", &[
            Group2("Time"),
            ValueConv(|v, _| {
                if let Some(c) = re!(r"^(\d{4})(\d{2})(\d{2})$").captures(v) {
                    return cat![c[1], ":", c[2], ":", c[3]];
                }
                if let Some(c) = re!(r"^(\d)(\d{2})(\d{2})$").captures(v) {
                    return cat!["200", c[1], ":", c[2], ":", c[3]];
                }
                cat!["Unknown (", v, ")"]
            }),
            ValueConvInv(|v, _| v.tr("0-9", "", "dc")),
        ]),
        tag(2, "ProductionCode", &[
            Format("int32u[2]"),
            ValueConv(|v, _| v.tr(" ", ".", "")),
            ValueConvInv(|v, _| v.tr(".", " ", "")),
            PrintConv(
                |v, _| if v.starts_with("8.") { cat![v, " (camera has been serviced)"] } else { v.clone() },
            ),
            PrintConvInv(|v, _| re!(r"(?s)\s+.*").replace(v, "")),
        ]),
        tag(4, "InternalSerialNumber", &[]),
    ],
    ..TableDef::binary_rw("Pentax::CameraInfo")
};

pub static NO_YES: Names = &[(0, "No"), (1, "Yes")];

/// Camera settings.
pub static CAMERA_SETTINGS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    priority: Some(0),
    tags: &[
        tag(0, "PictureMode2", &[PrintMap(&[
            (0, "Scene Mode"),
            (1, "Auto PICT"),
            (2, "Program AE"),
            (3, "Green Mode"),
            (4, "Shutter Speed Priority"),
            (5, "Aperture Priority"),
            (6, "Program Tv Shift"),
            (7, "Program Av Shift"),
            (8, "Manual"),
            (9, "Bulb"),
            (10, "Aperture Priority, Off-Auto-Aperture"),
            (11, "Manual, Off-Auto-Aperture"),
            (12, "Bulb, Off-Auto-Aperture"),
            (13, "Shutter & Aperture Priority AE"),
            (15, "Sensitivity Priority AE"),
            (16, "Flash X-Sync Speed AE"),
        ])]),
        tag(2, "FlashOptions", &[
            Mask(0xf0),
            PrintMap(&[
                (0, "Normal"),
                (1, "Red-eye reduction"),
                (2, "Auto"),
                (3, "Auto, Red-eye reduction"),
                (5, "Wireless (Master)"),
                (6, "Wireless (Control)"),
                (8, "Slow-sync"),
                (9, "Slow-sync, Red-eye reduction"),
                (10, "Trailing-curtain Sync"),
            ]),
        ]),
        tag(3, "AFPointMode", &[
            Mask(0xf0),
            PrintLookup(&Lookup {
                numbers: &[(0, "Auto")],
                bits: Some(&[(0, "Select"), (1, "Fixed Center")]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(4, "AFPointSelected2", &[
            Format("int16u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Auto")],
                bits: Some(&[
                    (0, "Upper-left"),
                    (1, "Top"),
                    (2, "Upper-right"),
                    (3, "Left"),
                    (4, "Mid-left"),
                    (5, "Center"),
                    (6, "Mid-right"),
                    (7, "Right"),
                    (8, "Lower-left"),
                    (9, "Bottom"),
                    (10, "Lower-right"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(6, "ISOFloor", &[
            ValueConv(|v, _| int(100 * exp(pentax_ev(&(v - 32)) * LN_2) + 0.5)),
            ValueConvInv(|v, _| pentax_ev_inv(&(ln(v / 100) / LN_2)) + 32),
        ]),
        tag(7, "DriveMode2", &[PrintLookup(&Lookup {
            numbers: &[(0, "Single-frame")],
            bits: Some(&[
                (0, "Continuous"),
                (1, "Continuous (Lo)"),
                (2, "Self-timer (12 s)"),
                (3, "Self-timer (2 s)"),
                (4, "Remote Control (3 s delay)"),
                (5, "Remote Control"),
                (6, "Exposure Bracket"),
                (7, "Multiple Exposure"),
            ]),
            ..Lookup::EMPTY
        })]),
        tag(8, "ExposureBracketStepSize", &[PrintMap(&[
            (3, "0.3"),
            (4, "0.5"),
            (5, "0.7"),
            (8, "1.0"),
            (11, "1.3"),
            (12, "1.5"),
            (13, "1.7"),
            (16, "2.0"),
        ])]),
        tag(9, "BracketShotNumber", &[
            PrintHex,
            PrintMap(&[
                (0, "n/a"),
                (2, "1 of 2"),
                (3, "1 of 3"),
                (5, "1 of 5"),
                (0x12, "2 of 2"),
                (0x13, "2 of 3"),
                (0x15, "2 of 5"),
                (0x23, "3 of 3"),
                (0x25, "3 of 5"),
                (0x35, "4 of 5"),
                (0x45, "5 of 5"),
            ]),
        ]),
        tag(10, "WhiteBalanceSet", &[
            Mask(0xf0),
            PrintMap(&[
                (0, "Auto"),
                (1, "Daylight"),
                (2, "Shade"),
                (3, "Cloudy"),
                (4, "Daylight Fluorescent"),
                (5, "Day White Fluorescent"),
                (6, "White Fluorescent"),
                (7, "Tungsten"),
                (8, "Flash"),
                (9, "Manual"),
                (12, "Set Color Temperature 1"),
                (13, "Set Color Temperature 2"),
                (14, "Set Color Temperature 3"),
            ]),
        ]),
        tag(13, "RawAndJpgRecording", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            PrintHex,
            PrintMap(&[
                (1, "JPEG (Best)"),
                (4, "RAW (PEF, Best)"),
                (5, "RAW+JPEG (PEF, Best)"),
                (8, "RAW (DNG, Best)"),
                (9, "RAW+JPEG (DNG, Best)"),
                (0x21, "JPEG (Better)"),
                (0x24, "RAW (PEF, Better)"),
                (0x25, "RAW+JPEG (PEF, Better)"),
                (0x28, "RAW (DNG, Better)"),
                (0x29, "RAW+JPEG (DNG, Better)"),
                (0x41, "JPEG (Good)"),
                (0x44, "RAW (PEF, Good)"),
                (0x45, "RAW+JPEG (PEF, Good)"),
                (0x48, "RAW (DNG, Good)"),
                (0x49, "RAW+JPEG (DNG, Good)"),
            ]),
        ]),
        tag(16, "FlashOptions2", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0xf0),
            PrintMap(&[
                (0, "Normal"),
                (1, "Red-eye reduction"),
                (2, "Auto"),
                (3, "Auto, Red-eye reduction"),
                (5, "Wireless (Master)"),
                (6, "Wireless (Control)"),
                (8, "Slow-sync"),
                (9, "Slow-sync, Red-eye reduction"),
                (10, "Trailing-curtain Sync"),
            ]),
        ]),
        tag(18, "TvExposureTimeSetting", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            ValueConv(|v, _| exp(-pentax_ev(&(v - 68)) * LN_2)),
            ValueConvInv(|v, _| pentax_ev_inv(&(-ln(v) / LN_2)) + 68),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(19, "AvApertureSetting", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            ValueConv(|v, _| exp(pentax_ev(&(v - 68)) * LN_2 / 2)),
            ValueConvInv(|v, _| pentax_ev_inv(&(ln(v) * 2 / LN_2)) + 68),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(20, "SvISOSetting", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            ValueConv(|v, _| int(100 * exp(pentax_ev(&(v - 32)) * LN_2) + 0.5)),
            ValueConvInv(|v, _| pentax_ev_inv(&(ln(v / 100) / LN_2)) + 32),
        ]),
        tag(21, "BaseExposureCompensation", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            ValueConv(|v, _| pentax_ev(&(64 - v))),
            ValueConvInv(|v, _| 64 - pentax_ev_inv(v)),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        key("1.1", "ProgramLine", &[
            Mask(0x3),
            PrintMap(&[(0, "Normal"), (1, "Hi Speed"), (2, "Depth"), (3, "MTF")]),
        ]),
        key("1.2", "EVSteps", &[Mask(0x20), PrintMap(&[(0, "1/2 EV Steps"), (1, "1/3 EV Steps")])]),
        key("1.3", "E-DialInProgram", &[Mask(0x40), PrintMap(&[(0, "Tv or Av"), (1, "P Shift")])]),
        key("1.4", "ApertureRingUse", &[Mask(0x80), PrintMap(&[(0, "Prohibited"), (1, "Permitted")])]),
        key("10.1", "MultipleExposureSet", &[Mask(0xf), PrintMap(&[(0, "Off"), (1, "On")])]),
        key("14.1", "JpgRecordedPixels", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0x3),
            PrintMap(&[(0, "10 MP"), (1, "6 MP"), (2, "2 MP")]),
        ]),
        key("14.2", "LinkAEToAFPoint", &[
            Condition(|cx| re!(r"K-5\b").is_match(cx.model())),
            Mask(0x1),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        key("14.3", "SensitivitySteps", &[
            Condition(|cx| re!(r"K-5\b").is_match(cx.model())),
            Mask(0x2),
            PrintMap(&[(0, "1 EV Steps"), (1, "As EV Steps")]),
        ]),
        key("14.4", "ISOAuto", &[
            Condition(|cx| re!(r"K-5\b").is_match(cx.model())),
            Mask(0x4),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        key("16.1", "MeteringMode3", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0xf),
            PrintLookup(&Lookup {
                numbers: &[(0, "Multi-segment")],
                bits: Some(&[(0, "Center-weighted average"), (1, "Spot")]),
                ..Lookup::EMPTY
            }),
        ]),
        key("17.1", "SRActive", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0x80),
            PrintMap(NO_YES),
        ]),
        key("17.2", "Rotation", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0x60),
            PrintMap(&[(0, "Horizontal (normal)"), (1, "Rotate 180"), (2, "Rotate 90 CW"), (3, "Rotate 270 CW")]),
        ]),
        key("17.3", "ISOSetting", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0x4),
            PrintMap(&[(0, "Manual"), (1, "Auto")]),
        ]),
        key("17.4", "SensitivitySteps", &[
            Condition(|cx| re!(r"(K10D|GX10)\b").is_match(cx.model())),
            Mask(0x2),
            PrintMap(&[(0, "1 EV Steps"), (1, "As EV Steps")]),
        ]),
        key("2.1", "MeteringMode2", &[
            Mask(0xf),
            PrintLookup(&Lookup {
                numbers: &[(0, "Multi-segment")],
                bits: Some(&[(0, "Center-weighted average"), (1, "Spot")]),
                ..Lookup::EMPTY
            }),
        ]),
        key("3.1", "FocusMode2", &[Mask(0xf), PrintMap(&[(0, "Manual"), (1, "AF-S"), (2, "AF-C"), (3, "AF-A")])]),
    ],
    ..TableDef::binary_rw("Pentax::CameraSettings")
};

/// Unknown camera settings (K-01)
pub static CAMERA_SETTINGS_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Pentax::CameraSettingsUnknown")
};

/// Color information.
pub static COLOR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(16, "WBShiftAB", &[]), tag(17, "WBShiftGM", &[])],
    ..TableDef::binary_rw("Pentax::ColorInfo")
};

/// EV step size information.
pub static EV_STEP_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "EVSteps", &[PrintMap(&[(0, "1/2 EV Steps"), (1, "1/3 EV Steps")])]),
        tag(1, "SensitivitySteps", &[PrintMap(&[(0, "1 EV Steps"), (1, "As EV Steps")])]),
        tag(3, "LiveView", &[PrintMap(&[(0, "Off"), (1, "On")])]),
    ],
    ..TableDef::binary_rw("Pentax::EVStepInfo")
};

/// Face detection information.
pub static FACE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "FacesDetected", &[RawConv(|v, cx| cx.keep("FacesDetected", v))]),
        tag(2, "FacePosition", &[Format("int8u[2]")]),
    ],
    ..TableDef::binary_rw("Pentax::FaceInfo")
};

pub static FACE_INFO_K3III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(6), id(8)],
    tags: &[
        tag(0, "FaceImageSize", &[Format("int32u[2]")]),
        tag(2, "CAFArea", &[Format("int32u[4]")]),
        tag(6, "FacesDetectedA", &[RawConv(|v, cx| cx.keep("FacesA", v))]),
        tag(8, "FacesDetectedB", &[RawConv(|v, cx| cx.keep("FacesA", v))]),
        tag(10, "Face1AArea", &[Condition(|cx| cx.get("FacesA") >= 1), Format("int32u[4]")]),
        tag(14, "Face1AEye1", &[Condition(|cx| cx.get("FacesA") >= 1), Format("int32u[4]")]),
        tag(18, "Face1AEye2", &[Condition(|cx| cx.get("FacesA") >= 1), Format("int32u[4]")]),
        tag(30, "Face2AArea", &[Condition(|cx| cx.get("FacesA") >= 2), Format("int32u[4]")]),
        tag(34, "Face2AEye1", &[Condition(|cx| cx.get("FacesA") >= 2), Format("int32u[4]")]),
        tag(38, "Face2AEye2", &[Condition(|cx| cx.get("FacesA") >= 2), Format("int32u[4]")]),
        tag(50, "Face3AArea", &[Condition(|cx| cx.get("FacesA") >= 3), Format("int32u[4]")]),
        tag(54, "Face3AEye1", &[Condition(|cx| cx.get("FacesA") >= 3), Format("int32u[4]")]),
        tag(58, "Face3AEye2", &[Condition(|cx| cx.get("FacesA") >= 3), Format("int32u[4]")]),
        tag(70, "Face4AArea", &[Condition(|cx| cx.get("FacesA") >= 4), Format("int32u[4]")]),
        tag(74, "Face4AEye1", &[Condition(|cx| cx.get("FacesA") >= 4), Format("int32u[4]")]),
        tag(78, "Face4AEye2", &[Condition(|cx| cx.get("FacesA") >= 4), Format("int32u[4]")]),
        tag(90, "Face5AArea", &[Condition(|cx| cx.get("FacesA") >= 5), Format("int32u[4]")]),
        tag(94, "Face5AEye1", &[Condition(|cx| cx.get("FacesA") >= 5), Format("int32u[4]")]),
        tag(98, "Face5AEye2", &[Condition(|cx| cx.get("FacesA") >= 5), Format("int32u[4]")]),
        tag(110, "Face6AArea", &[Condition(|cx| cx.get("FacesA") >= 6), Format("int32u[4]")]),
        tag(114, "Face6AEye1", &[Condition(|cx| cx.get("FacesA") >= 6), Format("int32u[4]")]),
        tag(118, "Face6AEye2", &[Condition(|cx| cx.get("FacesA") >= 6), Format("int32u[4]")]),
        tag(130, "Face7AArea", &[Condition(|cx| cx.get("FacesA") >= 7), Format("int32u[4]")]),
        tag(134, "Face7AEye1", &[Condition(|cx| cx.get("FacesA") >= 7), Format("int32u[4]")]),
        tag(138, "Face7AEye2", &[Condition(|cx| cx.get("FacesA") >= 7), Format("int32u[4]")]),
        tag(150, "Face8AArea", &[Condition(|cx| cx.get("FacesA") >= 8), Format("int32u[4]")]),
        tag(154, "Face8AEye1", &[Condition(|cx| cx.get("FacesA") >= 8), Format("int32u[4]")]),
        tag(158, "Face8AEye2", &[Condition(|cx| cx.get("FacesA") >= 8), Format("int32u[4]")]),
        tag(170, "Face9AArea", &[Condition(|cx| cx.get("FacesA") >= 9), Format("int32u[4]")]),
        tag(174, "Face9AEye1", &[Condition(|cx| cx.get("FacesA") >= 9), Format("int32u[4]")]),
        tag(178, "Face9AEye2", &[Condition(|cx| cx.get("FacesA") >= 9), Format("int32u[4]")]),
        tag(190, "Face10AArea", &[Condition(|cx| cx.get("FacesA") >= 10), Format("int32u[4]")]),
        tag(194, "Face10AEye1", &[Condition(|cx| cx.get("FacesA") >= 10), Format("int32u[4]")]),
        tag(198, "Face10AEye2", &[Condition(|cx| cx.get("FacesA") >= 10), Format("int32u[4]")]),
        tag(210, "Face1BArea", &[Condition(|cx| cx.get("FacesA") >= 1), Format("int32u[4]")]),
        tag(214, "Face1BEye1", &[Condition(|cx| cx.get("FacesA") >= 1), Format("int32u[4]")]),
        tag(218, "Face1BEye2", &[Condition(|cx| cx.get("FacesA") >= 1), Format("int32u[4]")]),
        tag(230, "Face2BArea", &[Condition(|cx| cx.get("FacesA") >= 2), Format("int32u[4]")]),
        tag(234, "Face2BEye1", &[Condition(|cx| cx.get("FacesA") >= 2), Format("int32u[4]")]),
        tag(238, "Face2BEye2", &[Condition(|cx| cx.get("FacesA") >= 2), Format("int32u[4]")]),
        tag(250, "Face3BArea", &[Condition(|cx| cx.get("FacesA") >= 3), Format("int32u[4]")]),
        tag(254, "Face3BEye1", &[Condition(|cx| cx.get("FacesA") >= 3), Format("int32u[4]")]),
        tag(258, "Face3BEye2", &[Condition(|cx| cx.get("FacesA") >= 3), Format("int32u[4]")]),
        tag(270, "Face4BArea", &[Condition(|cx| cx.get("FacesA") >= 4), Format("int32u[4]")]),
        tag(274, "Face4BEye1", &[Condition(|cx| cx.get("FacesA") >= 4), Format("int32u[4]")]),
        tag(278, "Face4BEye2", &[Condition(|cx| cx.get("FacesA") >= 4), Format("int32u[4]")]),
        tag(290, "Face5BArea", &[Condition(|cx| cx.get("FacesA") >= 5), Format("int32u[4]")]),
        tag(294, "Face5BEye1", &[Condition(|cx| cx.get("FacesA") >= 5), Format("int32u[4]")]),
        tag(298, "Face5BEye2", &[Condition(|cx| cx.get("FacesA") >= 5), Format("int32u[4]")]),
        tag(310, "Face6BArea", &[Condition(|cx| cx.get("FacesA") >= 6), Format("int32u[4]")]),
        tag(314, "Face6BEye1", &[Condition(|cx| cx.get("FacesA") >= 6), Format("int32u[4]")]),
        tag(318, "Face6BEye2", &[Condition(|cx| cx.get("FacesA") >= 6), Format("int32u[4]")]),
        tag(330, "Face7BArea", &[Condition(|cx| cx.get("FacesA") >= 7), Format("int32u[4]")]),
        tag(334, "Face7BEye1", &[Condition(|cx| cx.get("FacesA") >= 7), Format("int32u[4]")]),
        tag(338, "Face7BEye2", &[Condition(|cx| cx.get("FacesA") >= 7), Format("int32u[4]")]),
        tag(350, "Face8BArea", &[Condition(|cx| cx.get("FacesA") >= 8), Format("int32u[4]")]),
        tag(354, "Face8BEye1", &[Condition(|cx| cx.get("FacesA") >= 8), Format("int32u[4]")]),
        tag(358, "Face8BEye2", &[Condition(|cx| cx.get("FacesA") >= 8), Format("int32u[4]")]),
        tag(370, "Face9BArea", &[Condition(|cx| cx.get("FacesA") >= 9), Format("int32u[4]")]),
        tag(374, "Face9BEye1", &[Condition(|cx| cx.get("FacesA") >= 9), Format("int32u[4]")]),
        tag(378, "Face9BEye2", &[Condition(|cx| cx.get("FacesA") >= 9), Format("int32u[4]")]),
        tag(390, "Face10BArea", &[Condition(|cx| cx.get("FacesA") >= 10), Format("int32u[4]")]),
        tag(394, "Face10BEye1", &[Condition(|cx| cx.get("FacesA") >= 10), Format("int32u[4]")]),
        tag(398, "Face10BEye2", &[Condition(|cx| cx.get("FacesA") >= 10), Format("int32u[4]")]),
        key("0.1", "FaceInfoK3III", &[Unknown, FormatOf("int32u", |cx| Value::from(cx.size) / 4)]),
    ],
    ..TableDef::binary_rw("Pentax::FaceInfoK3III")
};

/// Face detect positions - ref.
pub static FACE_POS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "Face1Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 1, v))]),
        tag(2, "Face2Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 2, v))]),
        tag(4, "Face3Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 3, v))]),
        tag(6, "Face4Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 4, v))]),
        tag(8, "Face5Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 5, v))]),
        tag(10, "Face6Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 6, v))]),
        tag(12, "Face7Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 7, v))]),
        tag(14, "Face8Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 8, v))]),
        tag(16, "Face9Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 9, v))]),
        tag(18, "Face10Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 10, v))]),
        tag(20, "Face11Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 11, v))]),
        tag(22, "Face12Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 12, v))]),
        tag(24, "Face13Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 13, v))]),
        tag(26, "Face14Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 14, v))]),
        tag(28, "Face15Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 15, v))]),
        tag(30, "Face16Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 16, v))]),
        tag(32, "Face17Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 17, v))]),
        tag(34, "Face18Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 18, v))]),
        tag(36, "Face19Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 19, v))]),
        tag(38, "Face20Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 20, v))]),
        tag(40, "Face21Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 21, v))]),
        tag(42, "Face22Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 22, v))]),
        tag(44, "Face23Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 23, v))]),
        tag(46, "Face24Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 24, v))]),
        tag(48, "Face25Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 25, v))]),
        tag(50, "Face26Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 26, v))]),
        tag(52, "Face27Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 27, v))]),
        tag(54, "Face28Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 28, v))]),
        tag(56, "Face29Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 29, v))]),
        tag(58, "Face30Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 30, v))]),
        tag(60, "Face31Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 31, v))]),
        tag(62, "Face32Position", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 32, v))]),
    ],
    ..TableDef::binary_rw("Pentax::FacePos")
};

/// Face detect sizes - ref.
pub static FACE_SIZE: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "Face1Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 1, v))]),
        tag(2, "Face2Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 2, v))]),
        tag(4, "Face3Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 3, v))]),
        tag(6, "Face4Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 4, v))]),
        tag(8, "Face5Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 5, v))]),
        tag(10, "Face6Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 6, v))]),
        tag(12, "Face7Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 7, v))]),
        tag(14, "Face8Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 8, v))]),
        tag(16, "Face9Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 9, v))]),
        tag(18, "Face10Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 10, v))]),
        tag(20, "Face11Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 11, v))]),
        tag(22, "Face12Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 12, v))]),
        tag(24, "Face13Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 13, v))]),
        tag(26, "Face14Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 14, v))]),
        tag(28, "Face15Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 15, v))]),
        tag(30, "Face16Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 16, v))]),
        tag(32, "Face17Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 17, v))]),
        tag(34, "Face18Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 18, v))]),
        tag(36, "Face19Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 19, v))]),
        tag(38, "Face20Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 20, v))]),
        tag(40, "Face21Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 21, v))]),
        tag(42, "Face22Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 22, v))]),
        tag(44, "Face23Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 23, v))]),
        tag(46, "Face24Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 24, v))]),
        tag(48, "Face25Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 25, v))]),
        tag(50, "Face26Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 26, v))]),
        tag(52, "Face27Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 27, v))]),
        tag(54, "Face28Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 28, v))]),
        tag(56, "Face29Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 29, v))]),
        tag(58, "Face30Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 30, v))]),
        tag(60, "Face31Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 31, v))]),
        tag(62, "Face32Size", &[Format("int16u[2]"), RawConv(|v, cx| unless(cx.get("FacesDetected") < 32, v))]),
    ],
    ..TableDef::binary_rw("Pentax::FaceSize")
};

pub static DIGITAL_FILTER: Lookup = Lookup {
    numbers: &[
        (0, "Off"),
        (1, "Base Parameter Adjust"),
        (2, "Soft Focus"),
        (3, "High Contrast"),
        (4, "Color Filter"),
        (5, "Extract Color"),
        (6, "Monochrome"),
        (7, "Slim"),
        (9, "Fisheye"),
        (10, "Toy Camera"),
        (11, "Retro"),
        (12, "Pastel"),
        (13, "Water Color"),
        (14, "HDR"),
        (16, "Miniature"),
        (17, "Starburst"),
        (18, "Posterization"),
        (19, "Sketch Filter"),
        (20, "Shading"),
        (21, "Invert Color"),
        (23, "Tone Expansion"),
        (27, "Unicolor Bold"),
        (28, "Bold Monochrome"),
        (29, "Replace Color"),
        (254, "Custom Filter"),
    ],
    other: Some(|v, inverse, names| if inverse { parse_filter(v, names) } else { print_filter(v, names) }),
    ..Lookup::EMPTY
};

/// Digital filter information - ref.
pub static FILTER_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int8u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "SourceDirectoryIndex", &[Format("int16u")]),
        tag(2, "SourceFileIndex", &[Format("int16u")]),
        tag(5, "DigitalFilter01", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(22, "DigitalFilter02", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(39, "DigitalFilter03", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(56, "DigitalFilter04", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(73, "DigitalFilter05", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(90, "DigitalFilter06", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(107, "DigitalFilter07", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(124, "DigitalFilter08", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(141, "DigitalFilter09", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(158, "DigitalFilter10", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(175, "DigitalFilter11", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(192, "DigitalFilter12", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(209, "DigitalFilter13", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(226, "DigitalFilter14", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(243, "DigitalFilter15", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(260, "DigitalFilter16", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(277, "DigitalFilter17", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(294, "DigitalFilter18", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(311, "DigitalFilter19", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
        tag(328, "DigitalFilter20", &[
            Format("undef[17]"),
            RawConv(digital_filter01_raw),
            ValueConvInv(|v, _| {
                if v == "0" {
                    return repeat("\0", 17);
                }
                let bytes = pack!("Cc*", re!(r"[-+]?\d+").find_all(v));
                if bytes.len() != 17 {
                    warn("Expecting 17 values\n");
                    return Undef;
                }
                bytes
            }),
            PrintLookup(&DIGITAL_FILTER),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::FilterInfo")
};

/// Flash information.
pub static FLASH_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "FlashStatus", &[
            PrintHex,
            PrintMap(&[
                (0, "Off"),
                (1, "Off (1)"),
                (2, "External, Did not fire"),
                (6, "External, Fired"),
                (8, "Internal, Did not fire (0x08)"),
                (9, "Internal, Did not fire"),
                (0xd, "Internal, Fired"),
            ]),
        ]),
        tag(1, "InternalFlashMode", &[
            PrintHex,
            PrintMap(&[
                (0, "n/a - Off-Auto-Aperture"),
                (0x86, "Fired, Wireless (Control)"),
                (0x95, "Fired, Wireless (Master)"),
                (0xc0, "Fired"),
                (0xc1, "Fired, Red-eye reduction"),
                (0xc2, "Fired, Auto"),
                (0xc3, "Fired, Auto, Red-eye reduction"),
                (0xc6, "Fired, Wireless (Control), Fired normally not as control"),
                (0xc8, "Fired, Slow-sync"),
                (0xc9, "Fired, Slow-sync, Red-eye reduction"),
                (0xca, "Fired, Trailing-curtain Sync"),
                (0xf0, "Did not fire, Normal"),
                (0xf1, "Did not fire, Red-eye reduction"),
                (0xf2, "Did not fire, Auto"),
                (0xf3, "Did not fire, Auto, Red-eye reduction"),
                (0xf4, "Did not fire, (Unknown 0xf4)"),
                (0xf5, "Did not fire, Wireless (Master)"),
                (0xf6, "Did not fire, Wireless (Control)"),
                (0xf8, "Did not fire, Slow-sync"),
                (0xf9, "Did not fire, Slow-sync, Red-eye reduction"),
                (0xfa, "Did not fire, Trailing-curtain Sync"),
            ]),
        ]),
        tag(2, "ExternalFlashMode", &[
            PrintHex,
            PrintMap(&[
                (0, "n/a - Off-Auto-Aperture"),
                (0x3f, "Off"),
                (0x40, "On, Auto"),
                (0xbf, "On, Flash Problem"),
                (0xc0, "On, Manual"),
                (0xc4, "On, P-TTL Auto"),
                (0xc5, "On, Contrast-control Sync"),
                (0xc6, "On, High-speed Sync"),
                (0xcc, "On, Wireless"),
                (0xcd, "On, Wireless, High-speed Sync"),
                (0xf0, "Not Connected"),
            ]),
        ]),
        tag(3, "InternalFlashStrength", &[]),
        tag(4, "TTL_DA_AUp", &[]),
        tag(5, "TTL_DA_ADown", &[]),
        tag(6, "TTL_DA_BUp", &[]),
        tag(7, "TTL_DA_BDown", &[]),
        tag(25, "ExternalFlashExposureComp", &[PrintMap(&[
            (0, "n/a"),
            (144, "n/a (Manual Mode)"),
            (164, "-3.0"),
            (167, "-2.5"),
            (168, "-2.0"),
            (171, "-1.5"),
            (172, "-1.0"),
            (175, "-0.5"),
            (176, "0.0"),
            (179, "0.5"),
            (180, "1.0"),
        ])]),
        tag(26, "ExternalFlashBounce", &[PrintMap(&[(0, "n/a"), (16, "Direct"), (48, "Bounce")])]),
        key("24.1", "ExternalFlashGuideNumber", &[
            Mask(0x1f),
            ValueConv(|v, _| {
                let mut v = v.clone();
                if !v.truthy() {
                    return 0.into();
                }
                if v == 29 {
                    v = (-3).into();
                }
                pow(2, v / 16 + 4)
            }),
            ValueConvInv(|v, _| {
                if !v.truthy() {
                    return 0.into();
                }
                let mut raw = int((ln(v) / LN_2 - 4) * 16 + 0.5);
                if raw < 0 {
                    raw = 29.into();
                }
                if raw > 31 {
                    raw = 31.into();
                }
                raw
            }),
            PrintConv(|v, _| if v.truthy() { int(v + 0.5) } else { "n/a".into() }),
            PrintConvInv(|v, _| if v.starts_with("n") { 0.into() } else { v.clone() }),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::FlashInfo")
};

pub static FLASH_INFO_UNKNOWN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Pentax::FlashInfoUnknown")
};

/// Image control settings (<https://github.com/richadams/ricoh-gr3-metadata/blob/master/Pentax_0x0247.md>)
pub static IMAGE_CONTROL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "Saturation", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(1, "Hue", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(2, "HighLowKey", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(3, "Contrast", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(4, "ContrastHighlight", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(5, "ContrastShadow", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(6, "Sharpness", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(8, "RetroToning", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(9, "Shading", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(10, "Clarity", &[RawConv(|v, _| unless(v == -32768, v))]),
        tag(13, "BWToning", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "Off"), (1, "Sepia"), (2, "Red"), (3, "Green"), (4, "Blue"), (5, "Purple")]),
        ]),
        tag(14, "BleachBypassToning", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "Off"), (1, "Cold"), (2, "Warm")]),
        ]),
        tag(15, "HDRToning", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "Off"), (1, "B&W"), (2, "Sepia")]),
        ]),
        tag(16, "HDRToneLevel", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(0, "Low"), (1, "Med"), (2, "High")]),
        ]),
        tag(17, "BWFilter", &[
            Format("int8u[4]"),
            RawConv(|v, _| {
                let items = v.chars();
                unless((&items[0] & 0x08).truthy(), v)
            }),
            PrintConv(bw_filter),
        ]),
        tag(19, "BWGrainEffect", &[
            RawConv(|v, _| unless(v == 8, v)),
            PrintMap(&[(0, "Off"), (1, "3 (strong)"), (3, "2 (medium)"), (5, "1 (weak)")]),
        ]),
        tag(21, "CrossProcessingColorTone", &[
            RawConv(|v, _| unless(v == -1, v)),
            PrintMap(&[(1, "Blue"), (2, "Magenta"), (3, "Yellow")]),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::ImageControl")
};

/// Pentax metadata in AVI videos from the RS1000.
pub static JUNK: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[tag(12, "Model", &[Description("Camera Model Name"), Format("string[32]")])],
    ..TableDef::binary("Pentax::Junk")
};

/// Tags in Pentax Optio RZ18 AVI videos (very similar to Olympus::AVI tags)
pub static JUNK2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(18, "Make", &[Format("string[24]")]),
        tag(44, "Model", &[Description("Camera Model Name"), Format("string[24]")]),
        tag(94, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(131, "DateTime1", &[Group2("Time"), Format("string[24]")]),
        tag(157, "DateTime2", &[Group2("Time"), Format("string[24]")]),
        tag(299, "ThumbnailWidth", &[Format("int16u")]),
        tag(301, "ThumbnailHeight", &[Format("int16u")]),
        tag(303, "ThumbnailLength", &[Format("int32u")]),
        tag(307, "ThumbnailImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[0x12f].clone()),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("Pentax::Junk2")
};

/// Kelvin white balance information.
pub static KELVIN_WB: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(1, "KelvinWB_Daylight", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(5, "KelvinWB_01", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(9, "KelvinWB_02", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(13, "KelvinWB_03", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(17, "KelvinWB_04", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(21, "KelvinWB_05", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(25, "KelvinWB_06", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(29, "KelvinWB_07", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(33, "KelvinWB_08", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(37, "KelvinWB_09", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(41, "KelvinWB_10", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(45, "KelvinWB_11", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(49, "KelvinWB_12", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(53, "KelvinWB_13", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(57, "KelvinWB_14", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(61, "KelvinWB_15", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
        tag(65, "KelvinWB_16", &[
            Format("int16u[4]"),
            ValueConv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", &a[2] / 8192, " ", &a[3] / 8192]
            }),
            ValueConvInv(|v, _| {
                let a = v.words();
                cat![53190 - &a[0], " ", a[1], " ", int(&a[2] * 8192 + 0.5), " ", int(&a[3] * 8192 + 0.5)]
            }),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::KelvinWB")
};

/// Lens distortion correction.
pub static LENS_CORR: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "DistortionCorrection", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(1, "ChromaticAberrationCorrection", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(2, "PeripheralIlluminationCorr", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(3, "DiffractionCorrection", &[PrintMap(&[(0, "Off"), (16, "On")])]),
    ],
    ..TableDef::binary_rw("Pentax::LensCorr")
};

/// Lens data information, including lens codes.
pub static LENS_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[text_id("12.1")],
    tags: &[
        tag(1, "LensKind", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(2, "LC1", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(3, "MinFocusDistance", &[
            Mask(0xf8),
            PrintMap(&[
                (0, "0.13-0.19 m"),
                (1, "0.20-0.24 m"),
                (2, "0.25-0.28 m"),
                (3, "0.28-0.30 m"),
                (4, "0.35-0.38 m"),
                (5, "0.40-0.45 m"),
                (6, "0.49-0.50 m"),
                (7, "0.6 m"),
                (8, "0.7 m"),
                (9, "0.8-0.9 m"),
                (10, "1.0 m"),
                (11, "1.1-1.2 m"),
                (12, "1.4-1.5 m"),
                (13, "1.5 m"),
                (14, "2.0 m"),
                (15, "2.0-2.1 m"),
                (16, "2.1 m"),
                (17, "2.2-2.9 m"),
                (18, "3.0 m"),
                (19, "4-5 m"),
                (20, "5.6 m"),
            ]),
        ]),
        tag(4, "LC3", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(5, "LC4", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(6, "LC5", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(7, "LC6", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(8, "LC7", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        choice(id(9), &[
            info("LensFocalLength", &[
                Condition(|cx| !cx.model().contains("645Z")),
                Priority(0),
                ValueConv(|v, _| 10 * (v >> 2) * pow(4, (v & 0x03) - 2)),
                ValueConvInv(|v, _| {
                    let range = int(ln(v / 10) / (2.0 * LN_2));
                    if num_lt(&range, 0) || num_gt(&range, 3) {
                        warn("Value out of range");
                        return Undef;
                    }
                    &range + (int(v / (pow(4, &range - 2) * 10) + 0.5) << 2)
                }),
                PrintConv(|v, _| sprintf!("%.1f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
            ]),
            info("LC8", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        ]),
        tag(10, "NominalMaxAperture", &[
            Mask(0xf0),
            ValueConv(|v, _| pow(2, v / 4)),
            ValueConvInv(|v, _| 4 * ln(v) / LN_2),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(11, "LC10", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(12, "LC11", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(13, "LC12", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(15, "LC14", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        tag(16, "LC15", &[Unknown, PrintConv(|v, _| sprintf!("0x%.2x", v)), PrintConvInv(|v, _| hex(v))]),
        key("0.1", "AutoAperture", &[
            Condition(|cx| !cx.get("NewLensData").truthy()),
            Mask(0x1),
            PrintMap(&[(0, "On"), (1, "Off")]),
        ]),
        key("0.2", "MinAperture", &[
            Condition(|cx| !cx.get("NewLensData").truthy()),
            Mask(0x6),
            PrintMap(&[(0, "22"), (1, "32"), (2, "45"), (3, "16")]),
        ]),
        key("0.3", "LensFStops", &[
            Condition(|cx| !cx.get("NewLensData").truthy()),
            Mask(0x70),
            ValueConv(|v, _| 5 + (v ^ 0x07) / 2),
            ValueConvInv(|v, _| ((v - 5) * 2) ^ 0x07),
        ]),
        key("10.1", "NominalMinAperture", &[
            Mask(0xf),
            ValueConv(|v, _| pow(2, (v + 10) / 4)),
            ValueConvInv(|v, _| 4 * ln(v) / LN_2 - 10),
            PrintConv(|v, _| sprintf!("%.0f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("12.1", "NewLensDataHook", &[
            Hidden,
            Hook(|cx| {
                if cx.get("NewLensData").truthy() {
                    cx.var_size += 1;
                }
            }),
            RawConv(|_, _| Undef),
        ]),
        key("14.1", "MaxAperture", &[
            Condition(|cx| cx.model() != "K-5"),
            Mask(0x7f),
            RawConv(|v, _| when(v > 1, v)),
            ValueConv(|v, _| pow(2, (v - 1) / 32)),
            ValueConvInv(|v, _| 32 * ln(v) / LN_2 + 1),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("3.1", "FocusRangeIndex", &[
            Mask(0x7),
            PrintMap(&[
                (0, "5"),
                (1, "4"),
                (2, "6 (far)"),
                (3, "7 (very far)"),
                (4, "2"),
                (5, "3"),
                (6, "1 (close)"),
                (7, "0 (very close)"),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::LensData")
};

/// Pentax lens type codes The first number gives the lens series, and the 2nd gives the model number Series numbers:
/// K=1; A=2; F=3; FAJ=4; DFA=4,7; FA=3,4,5,6; FA*=5,6; DA=3,4,7; DA*=7,8; FA645=11; DFA645=13; Q=21.
pub static PENTAX_LENS_TYPES: Lookup = Lookup {
    texts: &[
        ("0 0", "M-42 or No Lens"),
        ("1 0", "K or M Lens"),
        ("10 0", "645 A Series Lens"),
        ("11 1", "smc PENTAX-FA 645 75mm F2.8"),
        ("11 10", "smc PENTAX-FA 645 150mm F2.8 [IF]"),
        ("11 11", "smc PENTAX-FA 645 35mm F3.5 AL [IF]"),
        ("11 12", "smc PENTAX-FA 645 300mm F5.6 ED [IF]"),
        ("11 14", "smc PENTAX-FA 645 55-110mm F5.6"),
        ("11 16", "smc PENTAX-FA 645 33-55mm F4.5 AL"),
        ("11 17", "smc PENTAX-FA 645 150-300mm F5.6 ED [IF]"),
        ("11 2", "smc PENTAX-FA 645 45mm F2.8"),
        ("11 21", "HD PENTAX-D FA 645 35mm F3.5 AL [IF]"),
        ("11 3", "smc PENTAX-FA* 645 300mm F4 ED [IF]"),
        ("11 4", "smc PENTAX-FA 645 45-85mm F4.5"),
        ("11 5", "smc PENTAX-FA 645 400mm F5.6 ED [IF]"),
        ("11 7", "smc PENTAX-FA 645 Macro 120mm F4"),
        ("11 8", "smc PENTAX-FA 645 80-160mm F4.5"),
        ("11 9", "smc PENTAX-FA 645 200mm F4 [IF]"),
        ("13 18", "smc PENTAX-D FA 645 55mm F2.8 AL [IF] SDM AW"),
        ("13 19", "smc PENTAX-D FA 645 25mm F4 AL [IF] SDM AW"),
        ("13 20", "HD PENTAX-D FA 645 90mm F2.8 ED AW SR"),
        ("13 253", "HD PENTAX-DA 645 28-45mm F4.5 ED AW SR"),
        ("13 254", "smc PENTAX-DA 645 25mm F4 AL [IF] SDM AW"),
        ("2 0", "A Series Lens"),
        ("20 0", "Pentax Q Manual Lens (Q, Q10)"),
        ("21 0", "Pentax Q Manual Lens"),
        ("21 1", "01 Standard Prime 8.5mm F1.9"),
        ("21 2", "02 Standard Zoom 5-15mm F2.8-4.5"),
        ("21 233", "Adapter Q for K-mount Lens"),
        ("21 6", "06 Telephoto Zoom 15-45mm F2.8"),
        ("21 7", "07 Mount Shield 11.5mm F9"),
        ("21 8", "08 Wide Zoom 3.8-5.9mm F3.7-4"),
        ("22 3", "03 Fish-eye 3.2mm F5.6"),
        ("22 4", "04 Toy Lens Wide 6.3mm F7.1"),
        ("22 5", "05 Toy Lens Telephoto 18mm F8"),
        ("3 0", "Sigma"),
        ("3 17", "smc PENTAX-FA SOFT 85mm F2.8"),
        ("3 18", "smc PENTAX-F 1.7X AF ADAPTER"),
        ("3 19", "smc PENTAX-F 24-50mm F4"),
        ("3 20", "smc PENTAX-F 35-80mm F4-5.6"),
        ("3 21", "smc PENTAX-F 80-200mm F4.7-5.6"),
        ("3 22", "smc PENTAX-F FISH-EYE 17-28mm F3.5-4.5"),
        ("3 23", "smc PENTAX-F 100-300mm F4.5-5.6 or Sigma Lens"),
        ("3 23.1", "Sigma AF 28-300mm F3.5-5.6 DL IF"),
        ("3 23.2", "Sigma AF 28-300mm F3.5-6.3 DG IF Macro"),
        ("3 23.3", "Tokina 80-200mm F2.8 ATX-Pro"),
        ("3 24", "smc PENTAX-F 35-135mm F3.5-4.5"),
        ("3 247", "smc PENTAX-DA FISH-EYE 10-17mm F3.5-4.5 ED[IF]"),
        ("3 248", "smc PENTAX-DA 12-24mm F4 ED AL[IF]"),
        ("3 25", "smc PENTAX-F 35-105mm F4-5.6 or Sigma or Tokina Lens"),
        ("3 25.1", "Sigma 55-200mm F4-5.6 DC"),
        ("3 25.2", "Sigma AF 28-300mm F3.5-5.6 DL IF"),
        ("3 25.3", "Sigma AF 28-300mm F3.5-6.3 DL IF"),
        ("3 25.4", "Sigma AF 28-300mm F3.5-6.3 DG IF Macro"),
        ("3 25.5", "Tokina 80-200mm F2.8 ATX-Pro"),
        ("3 250", "smc PENTAX-DA 50-200mm F4-5.6 ED"),
        ("3 251", "smc PENTAX-DA 40mm F2.8 Limited"),
        ("3 252", "smc PENTAX-DA 18-55mm F3.5-5.6 AL"),
        ("3 253", "smc PENTAX-DA 14mm F2.8 ED[IF]"),
        ("3 254", "smc PENTAX-DA 16-45mm F4 ED AL"),
        ("3 255", "Sigma Lens (3 255)"),
        ("3 255.1", "Sigma 18-200mm F3.5-6.3 DC"),
        ("3 255.2", "Sigma DL-II 35-80mm F4-5.6"),
        ("3 255.3", "Sigma DL Zoom 75-300mm F4-5.6"),
        ("3 255.4", "Sigma DF EX Aspherical 28-70mm F2.8"),
        ("3 255.5", "Sigma AF Tele 400mm F5.6 Multi-coated"),
        ("3 255.6", "Sigma 24-60mm F2.8 EX DG"),
        ("3 255.7", "Sigma 70-300mm F4-5.6 Macro"),
        ("3 255.8", "Sigma 55-200mm F4-5.6 DC"),
        ("3 255.9", "Sigma 18-50mm F2.8 EX DC"),
        ("3 26", "smc PENTAX-F* 250-600mm F5.6 ED[IF]"),
        ("3 27", "smc PENTAX-F 28-80mm F3.5-4.5 or Tokina Lens"),
        ("3 27.1", "Tokina AT-X Pro AF 28-70mm F2.6-2.8"),
        ("3 28", "smc PENTAX-F 35-70mm F3.5-4.5 or Tokina Lens"),
        ("3 28.1", "Tokina 19-35mm F3.5-4.5 AF"),
        ("3 28.2", "Tokina AT-X AF 400mm F5.6"),
        ("3 29", "PENTAX-F 28-80mm F3.5-4.5 or Sigma or Tokina Lens"),
        ("3 29.1", "Sigma AF 18-125mm F3.5-5.6 DC"),
        ("3 29.2", "Tokina AT-X PRO 28-70mm F2.6-2.8"),
        ("3 30", "PENTAX-F 70-200mm F4-5.6"),
        ("3 31", "smc PENTAX-F 70-210mm F4-5.6 or Tokina or Takumar Lens"),
        ("3 31.1", "Tokina AF 730 75-300mm F4.5-5.6"),
        ("3 31.2", "Takumar-F 70-210mm F4-5.6"),
        ("3 32", "smc PENTAX-F 50mm F1.4"),
        ("3 33", "smc PENTAX-F 50mm F1.7"),
        ("3 34", "smc PENTAX-F 135mm F2.8 [IF]"),
        ("3 35", "smc PENTAX-F 28mm F2.8"),
        ("3 36", "Sigma 20mm F1.8 EX DG Aspherical RF"),
        ("3 38", "smc PENTAX-F* 300mm F4.5 ED[IF]"),
        ("3 39", "smc PENTAX-F* 600mm F4 ED[IF]"),
        ("3 40", "smc PENTAX-F Macro 100mm F2.8"),
        ("3 41", "smc PENTAX-F Macro 50mm F2.8 or Sigma Lens"),
        ("3 41.1", "Sigma 50mm F2.8 Macro"),
        ("3 42", "Sigma 300mm F2.8 EX DG APO IF"),
        ("3 44", "Sigma or Tamron Lens (3 44)"),
        ("3 44.1", "Sigma AF 10-20mm F4-5.6 EX DC"),
        ("3 44.2", "Sigma 12-24mm F4.5-5.6 EX DG"),
        ("3 44.3", "Sigma 17-70mm F2.8-4.5 DC Macro"),
        ("3 44.4", "Sigma 18-50mm F3.5-5.6 DC"),
        ("3 44.5", "Sigma 17-35mm F2.8-4 EX DG"),
        ("3 44.6", "Tamron 35-90mm F4-5.6 AF"),
        ("3 44.7", "Sigma AF 18-35mm F3.5-4.5 Aspherical"),
        ("3 46", "Sigma or Samsung Lens (3 46)"),
        ("3 46.1", "Sigma APO 70-200mm F2.8 EX"),
        ("3 46.2", "Sigma EX APO 100-300mm F4 IF"),
        ("3 46.3", "Samsung/Schneider D-XENON 50-200mm F4-5.6 ED"),
        ("3 50", "smc PENTAX-FA 28-70mm F4 AL"),
        ("3 51", "Sigma 28mm F1.8 EX DG Aspherical Macro"),
        ("3 52", "smc PENTAX-FA 28-200mm F3.8-5.6 AL[IF] or Tamron Lens"),
        ("3 52.1", "Tamron AF LD 28-200mm F3.8-5.6 [IF] Aspherical (171D)"),
        ("3 53", "smc PENTAX-FA 28-80mm F3.5-5.6 AL"),
        ("31 1", "18.3mm F2.8"),
        ("31 4", "26.1mm F2.8"),
        ("31 5", "26.1mm F2.8 GT-2 TC"),
        ("31 8", "18.3mm F2.8"),
        ("4 1", "smc PENTAX-FA SOFT 28mm F2.8"),
        ("4 10", "Irix 15mm F2.4"),
        ("4 12", "smc PENTAX-FA 50mm F1.4"),
        ("4 15", "smc PENTAX-FA 28-105mm F4-5.6 [IF]"),
        ("4 16", "Tamron AF 80-210mm F4-5.6 (178D)"),
        ("4 19", "Tamron SP AF 90mm F2.8 (172E)"),
        ("4 2", "smc PENTAX-FA 80-320mm F4.5-5.6"),
        ("4 20", "smc PENTAX-FA 28-80mm F3.5-5.6"),
        ("4 21", "Cosina AF 100-300mm F5.6-6.7"),
        ("4 214", "smc PENTAX-DA 35mm F2.4 AL"),
        ("4 22", "Tokina 28-80mm F3.5-5.6"),
        ("4 229", "smc PENTAX-DA 18-55mm F3.5-5.6 AL II"),
        ("4 23", "smc PENTAX-FA 20-35mm F4 AL"),
        ("4 230", "Tamron SP AF 17-50mm F2.8 XR Di II"),
        ("4 231", "smc PENTAX-DA 18-250mm F3.5-6.3 ED AL [IF]"),
        ("4 237", "Samsung/Schneider D-XENOGON 10-17mm F3.5-4.5"),
        ("4 239", "Samsung/Schneider D-XENON 12-24mm F4 ED AL [IF]"),
        ("4 24", "smc PENTAX-FA 77mm F1.8 Limited"),
        ("4 242", "smc PENTAX-DA* 16-50mm F2.8 ED AL [IF] SDM (SDM unused)"),
        ("4 243", "smc PENTAX-DA 70mm F2.4 Limited"),
        ("4 244", "smc PENTAX-DA 21mm F3.2 AL Limited"),
        ("4 245", "Samsung/Schneider D-XENON 50-200mm F4-5.6"),
        ("4 246", "Samsung/Schneider D-XENON 18-55mm F3.5-5.6"),
        ("4 247", "smc PENTAX-DA FISH-EYE 10-17mm F3.5-4.5 ED[IF]"),
        ("4 248", "smc PENTAX-DA 12-24mm F4 ED AL [IF]"),
        ("4 249", "Tamron XR DiII 18-200mm F3.5-6.3 (A14)"),
        ("4 25", "Tamron SP AF 14mm F2.8"),
        ("4 250", "smc PENTAX-DA 50-200mm F4-5.6 ED"),
        ("4 251", "smc PENTAX-DA 40mm F2.8 Limited"),
        ("4 252", "smc PENTAX-DA 18-55mm F3.5-5.6 AL"),
        ("4 253", "smc PENTAX-DA 14mm F2.8 ED[IF]"),
        ("4 254", "smc PENTAX-DA 16-45mm F4 ED AL"),
        ("4 26", "smc PENTAX-FA Macro 100mm F3.5 or Cosina Lens"),
        ("4 26.1", "Cosina 100mm F3.5 Macro"),
        ("4 27", "Tamron AF 28-300mm F3.5-6.3 LD Aspherical[IF] Macro (185D/285D)"),
        ("4 28", "smc PENTAX-FA 35mm F2 AL"),
        ("4 29", "Tamron AF 28-200mm F3.8-5.6 LD Super II Macro (371D)"),
        ("4 3", "smc PENTAX-FA 43mm F1.9 Limited"),
        ("4 34", "smc PENTAX-FA 24-90mm F3.5-4.5 AL[IF]"),
        ("4 35", "smc PENTAX-FA 100-300mm F4.7-5.8"),
        ("4 36", "Tamron AF 70-300mm F4-5.6 LD Macro 1:2"),
        ("4 37", "Tamron SP AF 24-135mm F3.5-5.6 AD AL (190D)"),
        ("4 38", "smc PENTAX-FA 28-105mm F3.2-4.5 AL[IF]"),
        ("4 39", "smc PENTAX-FA 31mm F1.8 AL Limited"),
        ("4 41", "Tamron AF 28-200mm Super Zoom F3.8-5.6 Aspherical XR [IF] Macro (A03)"),
        ("4 43", "smc PENTAX-FA 28-90mm F3.5-5.6"),
        ("4 44", "smc PENTAX-FA J 75-300mm F4.5-5.8 AL"),
        ("4 45", "Tamron Lens (4 45)"),
        ("4 45.1", "Tamron 28-300mm F3.5-6.3 Ultra zoom XR"),
        ("4 45.2", "Tamron AF 28-300mm F3.5-6.3 XR Di LD Aspherical [IF] Macro"),
        ("4 46", "smc PENTAX-FA J 28-80mm F3.5-5.6 AL"),
        ("4 47", "smc PENTAX-FA J 18-35mm F4-5.6 AL"),
        ("4 49", "Tamron SP AF 28-75mm F2.8 XR Di LD Aspherical [IF] Macro"),
        ("4 51", "smc PENTAX-D FA 50mm F2.8 Macro"),
        ("4 52", "smc PENTAX-D FA 100mm F2.8 Macro"),
        ("4 55", "Samsung/Schneider D-XENOGON 35mm F2"),
        ("4 56", "Samsung/Schneider D-XENON 100mm F2.8 Macro"),
        ("4 6", "smc PENTAX-FA 35-80mm F4-5.6"),
        ("4 7", "Irix 45mm F1.4"),
        ("4 75", "Tamron SP AF 70-200mm F2.8 Di LD [IF] Macro (A001)"),
        ("4 8", "Irix 150mm F2.8 Macro"),
        ("4 9", "Irix 11mm F4 Firefly"),
        ("5 1", "smc PENTAX-FA* 24mm F2 AL[IF]"),
        ("5 10", "smc PENTAX-FA* 85mm F1.4 [IF]"),
        ("5 11", "smc PENTAX-FA* 200mm F2.8 ED[IF]"),
        ("5 12", "smc PENTAX-FA 28-80mm F3.5-4.7"),
        ("5 13", "smc PENTAX-FA 70-200mm F4-5.6"),
        ("5 14", "smc PENTAX-FA* 250-600mm F5.6 ED[IF]"),
        ("5 15", "smc PENTAX-FA 28-105mm F4-5.6"),
        ("5 16", "smc PENTAX-FA 100-300mm F4.5-5.6"),
        ("5 2", "smc PENTAX-FA 28mm F2.8 AL"),
        ("5 3", "smc PENTAX-FA 50mm F1.7"),
        ("5 4", "smc PENTAX-FA 50mm F1.4"),
        ("5 5", "smc PENTAX-FA* 600mm F4 ED[IF]"),
        ("5 6", "smc PENTAX-FA* 300mm F4.5 ED[IF]"),
        ("5 7", "smc PENTAX-FA 135mm F2.8 [IF]"),
        ("5 8", "smc PENTAX-FA Macro 50mm F2.8"),
        ("5 9", "smc PENTAX-FA Macro 100mm F2.8"),
        ("5 98", "smc PENTAX-FA 100-300mm F4.5-5.6"),
        ("6 1", "smc PENTAX-FA* 85mm F1.4 [IF]"),
        ("6 10", "smc PENTAX-FA* 400mm F5.6 ED[IF]"),
        ("6 13", "smc PENTAX-FA* 400mm F5.6 ED[IF]"),
        ("6 14", "smc PENTAX-FA* Macro 200mm F4 ED[IF]"),
        ("6 2", "smc PENTAX-FA* 200mm F2.8 ED[IF]"),
        ("6 3", "smc PENTAX-FA* 300mm F2.8 ED[IF]"),
        ("6 4", "smc PENTAX-FA* 28-70mm F2.8 AL"),
        ("6 5", "smc PENTAX-FA* 80-200mm F2.8 ED[IF]"),
        ("6 6", "smc PENTAX-FA* 28-70mm F2.8 AL"),
        ("6 7", "smc PENTAX-FA* 80-200mm F2.8 ED[IF]"),
        ("6 8", "smc PENTAX-FA 28-70mm F4AL"),
        ("6 9", "smc PENTAX-FA 20mm F2.8"),
        ("7 0", "smc PENTAX-DA 21mm F3.2 AL Limited"),
        ("7 201", "smc Pentax-DA L 50-200mm F4-5.6 ED WR"),
        ("7 202", "smc PENTAX-DA L 18-55mm F3.5-5.6 AL WR"),
        ("7 203", "HD PENTAX-DA 55-300mm F4-5.8 ED WR"),
        ("7 204", "HD PENTAX-DA 15mm F4 ED AL Limited"),
        ("7 205", "HD PENTAX-DA 35mm F2.8 Macro Limited"),
        ("7 206", "HD PENTAX-DA 70mm F2.4 Limited"),
        ("7 207", "HD PENTAX-DA 21mm F3.2 ED AL Limited"),
        ("7 208", "HD PENTAX-DA 40mm F2.8 Limited"),
        ("7 212", "smc PENTAX-DA 50mm F1.8"),
        ("7 213", "smc PENTAX-DA 40mm F2.8 XS"),
        ("7 214", "smc PENTAX-DA 35mm F2.4 AL"),
        ("7 216", "smc PENTAX-DA L 55-300mm F4-5.8 ED"),
        ("7 217", "smc PENTAX-DA 50-200mm F4-5.6 ED WR"),
        ("7 218", "smc PENTAX-DA 18-55mm F3.5-5.6 AL WR"),
        ("7 220", "Tamron SP AF 10-24mm F3.5-4.5 Di II LD Aspherical [IF]"),
        ("7 221", "smc PENTAX-DA L 50-200mm F4-5.6 ED"),
        ("7 222", "smc PENTAX-DA L 18-55mm F3.5-5.6"),
        ("7 223", "Samsung/Schneider D-XENON 18-55mm F3.5-5.6 II"),
        ("7 224", "smc PENTAX-DA 15mm F4 ED AL Limited"),
        ("7 225", "Samsung/Schneider D-XENON 18-250mm F3.5-6.3"),
        ("7 226", "smc PENTAX-DA* 55mm F1.4 SDM (SDM unused)"),
        ("7 227", "smc PENTAX-DA* 60-250mm F4 [IF] SDM (SDM unused)"),
        ("7 228", "Samsung 16-45mm F4 ED"),
        ("7 229", "smc PENTAX-DA 18-55mm F3.5-5.6 AL II"),
        ("7 230", "Tamron AF 17-50mm F2.8 XR Di-II LD (Model A16)"),
        ("7 231", "smc PENTAX-DA 18-250mm F3.5-6.3 ED AL [IF]"),
        ("7 233", "smc PENTAX-DA 35mm F2.8 Macro Limited"),
        ("7 234", "smc PENTAX-DA* 300mm F4 ED [IF] SDM (SDM unused)"),
        ("7 235", "smc PENTAX-DA* 200mm F2.8 ED [IF] SDM (SDM unused)"),
        ("7 236", "smc PENTAX-DA 55-300mm F4-5.8 ED"),
        ("7 238", "Tamron AF 18-250mm F3.5-6.3 Di II LD Aspherical [IF] Macro"),
        ("7 241", "smc PENTAX-DA* 50-135mm F2.8 ED [IF] SDM (SDM unused)"),
        ("7 242", "smc PENTAX-DA* 16-50mm F2.8 ED AL [IF] SDM (SDM unused)"),
        ("7 243", "smc PENTAX-DA 70mm F2.4 Limited"),
        ("7 244", "smc PENTAX-DA 21mm F3.2 AL Limited"),
        ("7 58", "smc PENTAX-D FA Macro 100mm F2.8 WR"),
        ("7 75", "Tamron SP AF 70-200mm F2.8 Di LD [IF] Macro (A001)"),
        ("8 0", "Sigma 50-150mm F2.8 II APO EX DC HSM"),
        ("8 11", "Sigma 10-20mm F3.5 EX DC HSM"),
        ("8 12", "Sigma 70-300mm F4-5.6 DG OS"),
        ("8 13", "Sigma 120-400mm F4.5-5.6 APO DG OS HSM"),
        ("8 14", "Sigma 17-70mm F2.8-4.0 DC Macro OS HSM"),
        ("8 15", "Sigma 150-500mm F5-6.3 APO DG OS HSM"),
        ("8 16", "Sigma 70-200mm F2.8 EX DG Macro HSM II"),
        ("8 17", "Sigma 50-500mm F4.5-6.3 DG OS HSM"),
        ("8 18", "Sigma 8-16mm F4.5-5.6 DC HSM"),
        ("8 195", "HD PENTAX DA* 16-50mm F2.8 ED PLM AW"),
        ("8 196", "HD PENTAX-DA* 11-18mm F2.8 ED DC AW"),
        ("8 197", "HD PENTAX-DA 55-300mm F4.5-6.3 ED PLM WR RE"),
        ("8 198", "smc PENTAX-DA L 18-50mm F4-5.6 DC WR RE"),
        ("8 199", "HD PENTAX-DA 18-50mm F4-5.6 DC WR RE"),
        ("8 20", "Sigma 18-50mm F2.8-4.5 DC HSM"),
        ("8 200", "HD PENTAX-DA 16-85mm F3.5-5.6 ED DC WR"),
        ("8 209", "HD PENTAX-DA 20-40mm F2.8-4 ED Limited DC WR"),
        ("8 21", "Sigma 17-50mm F2.8 EX DC OS HSM"),
        ("8 210", "smc PENTAX-DA 18-270mm F3.5-6.3 ED SDM"),
        ("8 211", "HD PENTAX-DA 560mm F5.6 ED AW"),
        ("8 215", "smc PENTAX-DA 18-135mm F3.5-5.6 ED AL [IF] DC WR"),
        ("8 22", "Sigma 85mm F1.4 EX DG HSM"),
        ("8 226", "smc PENTAX-DA* 55mm F1.4 SDM"),
        ("8 227", "smc PENTAX-DA* 60-250mm F4 [IF] SDM"),
        ("8 23", "Sigma 70-200mm F2.8 APO EX DG OS HSM"),
        ("8 232", "smc PENTAX-DA 17-70mm F4 AL [IF] SDM"),
        ("8 234", "smc PENTAX-DA* 300mm F4 ED [IF] SDM"),
        ("8 235", "smc PENTAX-DA* 200mm F2.8 ED [IF] SDM"),
        ("8 24", "Sigma 17-70mm F2.8-4 DC Macro OS HSM"),
        ("8 241", "smc PENTAX-DA* 50-135mm F2.8 ED [IF] SDM"),
        ("8 242", "smc PENTAX-DA* 16-50mm F2.8 ED AL [IF] SDM"),
        ("8 25", "Sigma 17-50mm F2.8 EX DC HSM"),
        ("8 255", "Sigma Lens (8 255)"),
        ("8 255.1", "Sigma 70-200mm F2.8 EX DG Macro HSM II"),
        ("8 255.2", "Sigma 150-500mm F5-6.3 DG APO [OS] HSM"),
        ("8 255.3", "Sigma 50-150mm F2.8 II APO EX DC HSM"),
        ("8 255.4", "Sigma 4.5mm F2.8 EX DC HSM Circular Fisheye"),
        ("8 255.5", "Sigma 50-200mm F4-5.6 DC OS"),
        ("8 255.6", "Sigma 24-70mm F2.8 EX DG HSM"),
        ("8 27", "Sigma 18-200mm F3.5-6.3 II DC HSM"),
        ("8 28", "Sigma 18-250mm F3.5-6.3 DC Macro HSM"),
        ("8 29", "Sigma 35mm F1.4 DG HSM"),
        ("8 3", "Sigma 18-125mm F3.8-5.6 DC HSM"),
        ("8 30", "Sigma 17-70mm F2.8-4 DC Macro HSM | C"),
        ("8 31", "Sigma 18-35mm F1.8 DC HSM"),
        ("8 32", "Sigma 30mm F1.4 DC HSM | A"),
        ("8 33", "Sigma 18-200mm F3.5-6.3 DC Macro HSM"),
        ("8 34", "Sigma 18-300mm F3.5-6.3 DC Macro HSM"),
        ("8 4", "Sigma 50mm F1.4 EX DG HSM"),
        ("8 59", "HD PENTAX-D FA 150-450mm F4.5-5.6 ED DC AW"),
        ("8 6", "Sigma 4.5mm F2.8 EX DC Fisheye"),
        ("8 60", "HD PENTAX-D FA* 70-200mm F2.8 ED DC AW"),
        ("8 61", "HD PENTAX-D FA 28-105mm F3.5-5.6 ED DC WR"),
        ("8 62", "HD PENTAX-D FA 24-70mm F2.8 ED SDM WR"),
        ("8 63", "HD PENTAX-D FA 15-30mm F2.8 ED SDM WR"),
        ("8 64", "HD PENTAX-D FA* 50mm F1.4 SDM AW"),
        ("8 65", "HD PENTAX-D FA 70-210mm F4 ED SDM WR"),
        ("8 66", "HD PENTAX-D FA 85mm F1.4 ED SDM AW"),
        ("8 67", "HD PENTAX-D FA 21mm F2.4 ED Limited DC WR"),
        ("8 7", "Sigma 24-70mm F2.8 IF EX DG HSM"),
        ("8 8", "Sigma 18-250mm F3.5-6.3 DC OS HSM"),
        ("9 0", "645 Manual Lens"),
        ("9 24", "HD PENTAX-FA 77mm F1.8 Limited"),
        ("9 247", "HD PENTAX-DA FISH-EYE 10-17mm F3.5-4.5 ED [IF]"),
        ("9 3", "HD PENTAX-FA 43mm F1.9 Limited"),
        ("9 39", "HD PENTAX-FA 31mm F1.8 AL Limited"),
    ],
    other: Some(other_series),
    ..Lookup::EMPTY
};

/// Lens information.
pub static LENS_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(3)],
    tags: &[
        tag(0, "LensType", &[
            Priority(0),
            Format("int8u[2]"),
            ValueConvInv(|v, _| re!(r"\.\d+$").replace(v, "")),
            PrintLookup(&PENTAX_LENS_TYPES),
        ]),
        tag(3, "LensData", &[Format("undef[17]"), SubTable(&LENS_DATA)]),
    ],
    ..TableDef::binary_rw("Pentax::LensInfo")
};

/// Lens information for newer models.
pub static LENS_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(4)],
    tags: &[
        tag(0, "LensType", &[
            Priority(0),
            Format("int8u[4]"),
            ValueConv(lens_type_value),
            ValueConvInv(lens_type_value_inv),
            PrintLookup(&PENTAX_LENS_TYPES),
        ]),
        tag(4, "LensData", &[Format("undef[17]"), SubTable(&LENS_DATA)]),
    ],
    ..TableDef::binary_rw("Pentax::LensInfo2")
};

/// Lens information for 645D.
pub static LENS_INFO3: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(13)],
    tags: &[
        tag(1, "LensType", &[
            Priority(0),
            Format("int8u[4]"),
            ValueConv(lens_type_value),
            ValueConvInv(lens_type_value_inv),
            PrintLookup(&PENTAX_LENS_TYPES),
        ]),
        tag(13, "LensData", &[Format("undef[17]"), SubTable(&LENS_DATA)]),
    ],
    ..TableDef::binary_rw("Pentax::LensInfo3")
};

/// Lens information for K-5, K-r, etc.
pub static LENS_INFO4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(12)],
    tags: &[
        tag(1, "LensType", &[
            Priority(0),
            Format("int8u[4]"),
            ValueConv(lens_type_value),
            ValueConvInv(lens_type_value_inv),
            PrintLookup(&PENTAX_LENS_TYPES),
        ]),
        tag(12, "LensData", &[
            Condition(|cx| {
                cx.set("NewLensData", 1);
                true
            }),
            Format("undef[18]"),
            SubTable(&LENS_DATA),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::LensInfo4")
};

/// Lens information for K-01, K-30, K-50, K-500, K-3, K-3II, K-S1.
pub static LENS_INFO5: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    is_sub_dir: &[id(15)],
    tags: &[
        tag(1, "LensType", &[
            Priority(0),
            Format("int8u[5]"),
            ValueConv(|v, _| {
                let mut v = v.words();
                v[0] = &v[0] & 0x0f;
                v[1] = &v[3] * 256 + &v[4];
                cat![v[0], " ", v[1]]
            }),
            ValueConvInv(|v, _| {
                let mut v = v.words();
                if v.len() != 2 {
                    return Undef;
                }
                v[3] = &v[1] >> 8 & 0xff;
                v[4] = &v[1] & 0xff;
                v[2] = 0.into();
                v[1] = v[2].clone();
                v.join(" ")
            }),
            PrintLookup(&PENTAX_LENS_TYPES),
        ]),
        tag(15, "LensData", &[Format("undef[17]"), SubTable(&LENS_DATA)]),
    ],
    ..TableDef::binary_rw("Pentax::LensInfo5")
};

/// Lens information for Pentax Q (306 bytes long, I wonder if this contains vignetting information too?)
pub static LENS_INFO_Q: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(12, "LensModel", &[Format("string[30]")]),
        tag(42, "LensInfo", &[
            Format("string[20]"),
            ValueConv(|v, _| re!("mm").replace(v, "mm ")),
            ValueConvInv(|v, _| v.tr(" ", "", "d")),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::LensInfoQ")
};

/// Lens type.
pub static LENS_REC: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LensType", &[
            Priority(0),
            Format("int8u[2]"),
            ValueConvInv(|v, _| re!(r"\.\d+$").replace(v, "")),
            PrintLookup(&PENTAX_LENS_TYPES),
        ]),
        tag(3, "ExtenderStatus", &[PrintMap(&[(0, "Not attached"), (1, "Attached")])]),
    ],
    ..TableDef::binary_rw("Pentax::LensRec")
};

/// Electronic level information - ref.
pub static LEVEL_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "LevelOrientation", &[
            Mask(0xf),
            Set("PrintHex", Data::Int(0)),
            PrintMap(&[
                (0, "n/a"),
                (1, "Horizontal (normal)"),
                (2, "Rotate 180"),
                (3, "Rotate 90 CW"),
                (4, "Rotate 270 CW"),
                (9, "Horizontal; Off Level"),
                (10, "Rotate 180; Off Level"),
                (11, "Rotate 90 CW; Off Level"),
                (12, "Rotate 270 CW; Off Level"),
                (13, "Upwards"),
                (14, "Downwards"),
            ]),
        ]),
        tag(1, "RollAngle", &[ValueConv(|v, _| -v / 2), ValueConvInv(|v, _| -v * 2)]),
        tag(2, "PitchAngle", &[ValueConv(|v, _| -v / 2), ValueConvInv(|v, _| -v * 2)]),
        tag(5, "CompositionAdjustX", &[ValueConv(|v, _| -v), ValueConvInv(|v, _| -v)]),
        tag(6, "CompositionAdjustY", &[ValueConv(|v, _| -v), ValueConvInv(|v, _| -v)]),
        tag(7, "CompositionAdjustRotation", &[ValueConv(|v, _| -v / 2), ValueConvInv(|v, _| -v * 2)]),
        key("0.1", "CompositionAdjust", &[
            Mask(0xf0),
            PrintMap(&[
                (0, "Off"),
                (2, "Composition Adjust"),
                (10, "Composition Adjust + Horizon Correction"),
                (12, "Horizon Correction"),
            ]),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::LevelInfo")
};

pub static LEVEL_INFO_K3III: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int8s",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(1, "CameraOrientation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Rotate 270 CW"),
            (2, "Rotate 180"),
            (3, "Rotate 90 CW"),
            (4, "Upwards"),
            (5, "Downwards"),
        ])]),
        tag(3, "RollAngle", &[Format("int16s"), ValueConv(|v, _| -v / 2), ValueConvInv(|v, _| -v * 2)]),
        tag(5, "PitchAngle", &[Format("int16s"), ValueConv(|v, _| -v / 2), ValueConvInv(|v, _| -v * 2)]),
    ],
    ..TableDef::binary_rw("Pentax::LevelInfoK3III")
};

/// Tags in Pentax QuickTime videos (similar information in Kodak,Minolta,Nikon,Olympus,Pentax and Sanyo videos)
pub static MOV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    first_entry: Some(0),
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(38, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(42, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(50, "ExposureCompensation", &[
            Format("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
        ]),
        tag(68, "WhiteBalance", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Daylight"),
                (2, "Shade"),
                (3, "Fluorescent"),
                (4, "Tungsten"),
                (5, "Manual"),
            ]),
        ]),
        tag(72, "FocalLength", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        tag(175, "ISO", &[Format("int16u")]),
    ],
    ..TableDef::binary("Pentax::MOV")
};

/// Pentax city codes.
pub static PENTAX_CITIES: Names = &[
    (0, "Pago Pago"),
    (1, "Honolulu"),
    (2, "Anchorage"),
    (3, "Vancouver"),
    (4, "San Francisco"),
    (5, "Los Angeles"),
    (6, "Calgary"),
    (7, "Denver"),
    (8, "Mexico City"),
    (9, "Chicago"),
    (10, "Miami"),
    (11, "Toronto"),
    (12, "New York"),
    (13, "Santiago"),
    (14, "Caracus"),
    (15, "Halifax"),
    (16, "Buenos Aires"),
    (17, "Sao Paulo"),
    (18, "Rio de Janeiro"),
    (19, "Madrid"),
    (20, "London"),
    (21, "Paris"),
    (22, "Milan"),
    (23, "Rome"),
    (24, "Berlin"),
    (25, "Johannesburg"),
    (26, "Istanbul"),
    (27, "Cairo"),
    (28, "Jerusalem"),
    (29, "Moscow"),
    (30, "Jeddah"),
    (31, "Tehran"),
    (32, "Dubai"),
    (33, "Karachi"),
    (34, "Kabul"),
    (35, "Male"),
    (36, "Delhi"),
    (37, "Colombo"),
    (38, "Kathmandu"),
    (39, "Dacca"),
    (40, "Yangon"),
    (41, "Bangkok"),
    (42, "Kuala Lumpur"),
    (43, "Vientiane"),
    (44, "Singapore"),
    (45, "Phnom Penh"),
    (46, "Ho Chi Minh"),
    (47, "Jakarta"),
    (48, "Hong Kong"),
    (49, "Perth"),
    (50, "Beijing"),
    (51, "Shanghai"),
    (52, "Manila"),
    (53, "Taipei"),
    (54, "Seoul"),
    (55, "Adelaide"),
    (56, "Tokyo"),
    (57, "Guam"),
    (58, "Sydney"),
    (59, "Noumea"),
    (60, "Wellington"),
    (61, "Auckland"),
    (62, "Lima"),
    (63, "Dakar"),
    (64, "Algiers"),
    (65, "Helsinki"),
    (66, "Athens"),
    (67, "Nairobi"),
    (68, "Amsterdam"),
    (69, "Stockholm"),
    (70, "Lisbon"),
    (71, "Copenhagen"),
    (72, "Warsaw"),
    (73, "Prague"),
    (74, "Budapest"),
];

/// Pentax makernote tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0000, "PentaxVersion", &[
            Count(4),
            Writable("int8u"),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0x0001, "PentaxModelType", &[Writable("int16u")]),
        tag(0x0002, "PreviewImageSize", &[
            Group2("Image"),
            Count(2),
            Writable("int16u"),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        tag(0x0003, "PreviewImageLength", &[
            Group2("Image"),
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(4),
        ]),
        tag(0x0004, "PreviewImageStart", &[
            Group2("Image"),
            Protected(2),
            Writable("int32u"),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            Set("IsOffset", Data::Int(2)),
            OffsetPair(3),
        ]),
        tag(0x0005, "PentaxModelID", &[
            Writable("int32u"),
            DataMember("PentaxModelID"),
            RawConv(|v, cx| cx.keep("PentaxModelID", v)),
            PrintHex,
            PrintMap(PENTAX_MODEL_ID),
        ]),
        tag(0x0006, "Date", &[
            Group2("Time"),
            Count(4),
            Writable("undef"),
            Shift("Time"),
            DataMember("PentaxDate"),
            RawConv(|v, cx| cx.keep("PentaxDate", v)),
            ValueConv(|v, _| {
                if v.len() == 4 { sprintf!("%.4d:%.2d:%.2d", unpack("nC2", v)) } else { cat!["Unknown (", v, ")"] }
            }),
            ValueConvInv(|v, _| {
                let v = re!(r"(\d) .*").replace(v, "$1");
                let v = v.split(":");
                pack!("nC2", v[0], v[1], v[2])
            }),
        ]),
        tag(0x0007, "Time", &[
            Group2("Time"),
            Count(3),
            Writable("undef"),
            Shift("Time"),
            DataMember("PentaxTime"),
            RawConv(|v, cx| cx.keep("PentaxTime", v)),
            ValueConv(|v, _| {
                if v.len() >= 3 { sprintf!("%.2d:%.2d:%.2d", unpack("C3", v)) } else { cat!["Unknown (", v, ")"] }
            }),
            ValueConvInv(|v, _| {
                let v = re!(r"^[0-9:]+ (\d)").replace(v, "$1");
                pack!("C3", v.split(":"))
            }),
        ]),
        tag(0x0008, "Quality", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Good"),
                (1, "Better"),
                (2, "Best"),
                (3, "TIFF"),
                (4, "RAW"),
                (5, "Premium"),
                (7, "RAW (pixel shift enabled)"),
                (8, "Dynamic Pixel Shift"),
                (9, "Monochrome"),
                (65535, "n/a"),
            ]),
        ]),
        tag(0x0009, "PentaxImageSize", &[
            Group2("Image"),
            Writable("int16u"),
            PrintLookup(&Lookup {
                numbers: &[
                    (0, "640x480"),
                    (1, "Full"),
                    (2, "1024x768"),
                    (3, "1280x960"),
                    (4, "1600x1200"),
                    (5, "2048x1536"),
                    (8, "2560x1920 or 2304x1728"),
                    (9, "3072x2304"),
                    (10, "3264x2448"),
                    (19, "320x240"),
                    (20, "2288x1712"),
                    (21, "2592x1944"),
                    (22, "2304x1728 or 2592x1944"),
                    (23, "3056x2296"),
                    (25, "2816x2212 or 2816x2112"),
                    (27, "3648x2736"),
                    (29, "4000x3000"),
                    (30, "4288x3216"),
                    (31, "4608x3456"),
                    (129, "1920x1080"),
                    (135, "4608x2592"),
                    (257, "3216x3216"),
                ],
                texts: &[
                    ("0 0", "2304x1728"),
                    ("32 2", "960x640"),
                    ("33 2", "1152x768"),
                    ("34 2", "1536x1024"),
                    ("35 1", "2400x1600"),
                    ("36 0", "3008x2008 or 3040x2024"),
                    ("37 0", "3008x2000"),
                    ("4 0", "1600x1200"),
                    ("5 0", "2048x1536"),
                    ("8 0", "2560x1920"),
                ],
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x000b, "PictureMode", &[
            Count(-1),
            Writable("int16u"),
            ValueConv(|v, cx| {
                if is_int(v) && v < 4 && re!(r"Optio 555\b").is_match(cx.model()) { v + 0.1 } else { v.clone() }
            }),
            ValueConvInv(|v, _| int(v)),
            PrintConvs(&[Conv::Lookup(&Lookup {
                numbers: &[
                    (0, "Program"),
                    (1, "Shutter Speed Priority"),
                    (2, "Program AE"),
                    (3, "Manual"),
                    (5, "Portrait"),
                    (6, "Landscape"),
                    (8, "Sport"),
                    (9, "Night Scene"),
                    (11, "Soft"),
                    (12, "Surf & Snow"),
                    (13, "Candlelight"),
                    (14, "Autumn"),
                    (15, "Macro"),
                    (17, "Fireworks"),
                    (18, "Text"),
                    (19, "Panorama"),
                    (20, "3-D"),
                    (21, "Black & White"),
                    (22, "Sepia"),
                    (23, "Red"),
                    (24, "Pink"),
                    (25, "Purple"),
                    (26, "Blue"),
                    (27, "Green"),
                    (28, "Yellow"),
                    (30, "Self Portrait"),
                    (31, "Illustrations"),
                    (33, "Digital Filter"),
                    (35, "Night Scene Portrait"),
                    (37, "Museum"),
                    (38, "Food"),
                    (39, "Underwater"),
                    (40, "Green Mode"),
                    (49, "Light Pet"),
                    (50, "Dark Pet"),
                    (51, "Medium Pet"),
                    (53, "Underwater"),
                    (54, "Candlelight"),
                    (55, "Natural Skin Tone"),
                    (56, "Synchro Sound Record"),
                    (58, "Frame Composite"),
                    (59, "Report"),
                    (60, "Kids"),
                    (61, "Blur Reduction"),
                    (63, "Panorama 2"),
                    (65, "Half-length Portrait"),
                    (66, "Portrait 2"),
                    (74, "Digital Microscope"),
                    (75, "Blue Sky"),
                    (80, "Miniature"),
                    (81, "HDR"),
                    (83, "Fisheye"),
                    (85, "Digital Filter 4"),
                    (221, "P"),
                    (255, "PICT"),
                ],
                texts: &[("0.1", "Av"), ("1.1", "M"), ("2.1", "Tv"), ("3.1", "USER")],
                ..Lookup::EMPTY
            })]),
        ]),
        tag(0x000c, "FlashMode", &[
            Count(-1),
            Writable("int16u"),
            PrintHex,
            PrintConvs(&[
                Conv::Map(&[
                    (0, "Auto, Did not fire"),
                    (1, "Off, Did not fire"),
                    (2, "On, Did not fire"),
                    (3, "Auto, Did not fire, Red-eye reduction"),
                    (5, "On, Did not fire, Wireless (Master)"),
                    (0x100, "Auto, Fired"),
                    (0x102, "On, Fired"),
                    (0x103, "Auto, Fired, Red-eye reduction"),
                    (0x104, "On, Red-eye reduction"),
                    (0x105, "On, Wireless (Master)"),
                    (0x106, "On, Wireless (Control)"),
                    (0x108, "On, Soft"),
                    (0x109, "On, Slow-sync"),
                    (0x10a, "On, Slow-sync, Red-eye reduction"),
                    (0x10b, "On, Trailing-curtain Sync"),
                ]),
                Conv::Map(&[
                    (0, "n/a - Off-Auto-Aperture"),
                    (0x3f, "Internal"),
                    (0x100, "External, Auto"),
                    (0x23f, "External, Flash Problem"),
                    (0x300, "External, Manual"),
                    (0x304, "External, P-TTL Auto"),
                    (0x305, "External, Contrast-control Sync"),
                    (0x306, "External, High-speed Sync"),
                    (0x30c, "External, Wireless"),
                    (0x30d, "External, Wireless, High-speed Sync"),
                ]),
            ]),
        ]),
        choice(id(0x000d), &[
            info("FocusMode", &[
                Condition(|cx| !cx.make().starts_with("Asahi")),
                Writable("int16u"),
                PrintHex,
                PrintMap(&[
                    (0, "Normal"),
                    (1, "Macro"),
                    (2, "Infinity"),
                    (3, "Manual"),
                    (4, "Super Macro"),
                    (5, "Pan Focus"),
                    (6, "Auto-area"),
                    (7, "Zone Select"),
                    (8, "Select"),
                    (9, "Pinpoint"),
                    (0xa, "Tracking"),
                    (0xb, "Continuous"),
                    (0xc, "Snap"),
                    (0x10, "AF-S (Focus-priority)"),
                    (0x11, "AF-C (Focus-priority)"),
                    (0x12, "AF-A (Focus-priority)"),
                    (0x20, "Contrast-detect (Focus-priority)"),
                    (0x21, "Tracking Contrast-detect (Focus-priority)"),
                    (0x110, "AF-S (Release-priority)"),
                    (0x111, "AF-C (Release-priority)"),
                    (0x112, "AF-A (Release-priority)"),
                    (0x120, "Contrast-detect (Release-priority)"),
                    (0x8003, "Manual (Macro)"),
                    (0x8006, "Auto-area (Macro)"),
                    (0x8007, "Zone Select (Macro)"),
                    (0x8008, "Select (Macro)"),
                    (0x8009, "Pinpoint (Macro)"),
                    (0x800a, "Tracking (Macro)"),
                    (0x800b, "Continuous (Macro)"),
                ]),
            ]),
            info("FocusMode", &[
                Writable("int16u"),
                PrintMap(&[(0, "Normal"), (1, "Macro (1)"), (2, "Macro (2)"), (3, "Infinity")]),
            ]),
        ]),
        choice(id(0x000e), &[
            info("AFPointSelected", &[
                Condition(|cx| re!(r"(K-1|645Z)\b").is_match(cx.model())),
                Writable("int16u"),
                PrintConvs(&[
                    Conv::Map(&[
                        (0, "None"),
                        (1, "Top-left"),
                        (2, "Top Near-left"),
                        (3, "Top"),
                        (4, "Top Near-right"),
                        (5, "Top-right"),
                        (6, "Upper Far-left"),
                        (7, "Upper-left"),
                        (8, "Upper Near-left"),
                        (9, "Upper-middle"),
                        (10, "Upper Near-right"),
                        (11, "Upper-right"),
                        (12, "Upper Far-right"),
                        (13, "Far Far Left"),
                        (14, "Far Left"),
                        (15, "Left"),
                        (16, "Near-left"),
                        (17, "Center"),
                        (18, "Near-right"),
                        (19, "Right"),
                        (20, "Far Right"),
                        (21, "Far Far Right"),
                        (22, "Lower Far-left"),
                        (23, "Lower-left"),
                        (24, "Lower Near-left"),
                        (25, "Lower-middle"),
                        (26, "Lower Near-right"),
                        (27, "Lower-right"),
                        (28, "Lower Far-right"),
                        (29, "Bottom-left"),
                        (30, "Bottom Near-left"),
                        (31, "Bottom"),
                        (32, "Bottom Near-right"),
                        (33, "Bottom-right"),
                        (263, "Zone Select Upper-left"),
                        (264, "Zone Select Upper Near-left"),
                        (265, "Zone Select Upper Middle"),
                        (266, "Zone Select Upper Near-right"),
                        (267, "Zone Select Upper-right"),
                        (270, "Zone Select Far Left"),
                        (271, "Zone Select Left"),
                        (272, "Zone Select Near-left"),
                        (273, "Zone Select Center"),
                        (274, "Zone Select Near-right"),
                        (275, "Zone Select Right"),
                        (276, "Zone Select Far Right"),
                        (279, "Zone Select Lower-left"),
                        (280, "Zone Select Lower Near-left"),
                        (281, "Zone Select Lower-middle"),
                        (282, "Zone Select Lower Near-right"),
                        (283, "Zone Select Lower-right"),
                        (65531, "AF Select"),
                        (65532, "Face Detect AF"),
                        (65533, "Automatic Tracking AF"),
                        (65534, "Fixed Center"),
                        (65535, "Auto"),
                    ]),
                    Conv::Map(&[
                        (0, "Single Point"),
                        (1, "Expanded Area 9-point (S)"),
                        (3, "Expanded Area 25-point (M)"),
                        (5, "Expanded Area 33-point (L)"),
                    ]),
                ]),
            ]),
            info("AFPointSelected", &[
                Condition(|cx| re!(r"(K-3|KP)\b").is_match(cx.model())),
                Writable("int16u"),
                PrintConvs(&[
                    Conv::Map(&[
                        (0, "None"),
                        (1, "Top-left"),
                        (2, "Top Near-left"),
                        (3, "Top"),
                        (4, "Top Near-right"),
                        (5, "Top-right"),
                        (6, "Upper-left"),
                        (7, "Upper Near-left"),
                        (8, "Upper-middle"),
                        (9, "Upper Near-right"),
                        (10, "Upper-right"),
                        (11, "Far Left"),
                        (12, "Left"),
                        (13, "Near-left"),
                        (14, "Center"),
                        (15, "Near-right"),
                        (16, "Right"),
                        (17, "Far Right"),
                        (18, "Lower-left"),
                        (19, "Lower Near-left"),
                        (20, "Lower-middle"),
                        (21, "Lower Near-right"),
                        (22, "Lower-right"),
                        (23, "Bottom-left"),
                        (24, "Bottom Near-left"),
                        (25, "Bottom"),
                        (26, "Bottom Near-right"),
                        (27, "Bottom-right"),
                        (257, "Zone Select Top-left"),
                        (258, "Zone Select Top Near-left"),
                        (259, "Zone Select Top"),
                        (260, "Zone Select Top Near-right"),
                        (261, "Zone Select Top-right"),
                        (262, "Zone Select Upper-left"),
                        (263, "Zone Select Upper Near-left"),
                        (264, "Zone Select Upper-middle"),
                        (265, "Zone Select Upper Near-right"),
                        (266, "Zone Select Upper-right"),
                        (267, "Zone Select Far Left"),
                        (268, "Zone Select Left"),
                        (269, "Zone Select Near-left"),
                        (270, "Zone Select Center"),
                        (271, "Zone Select Near-right"),
                        (272, "Zone Select Right"),
                        (273, "Zone Select Far Right"),
                        (274, "Zone Select Lower-left"),
                        (275, "Zone Select Lower Near-left"),
                        (276, "Zone Select Lower-middle"),
                        (277, "Zone Select Lower Near-right"),
                        (278, "Zone Select Lower-right"),
                        (279, "Zone Select Bottom-left"),
                        (280, "Zone Select Bottom Near-left"),
                        (281, "Zone Select Bottom"),
                        (282, "Zone Select Bottom Near-right"),
                        (283, "Zone Select Bottom-right"),
                        (65531, "AF Select"),
                        (65532, "Face Detect AF"),
                        (65533, "Automatic Tracking AF"),
                        (65534, "Fixed Center"),
                        (65535, "Auto"),
                    ]),
                    Conv::Map(&[
                        (0, "Single Point"),
                        (1, "Expanded Area 9-point (S)"),
                        (3, "Expanded Area 25-point (M)"),
                        (5, "Expanded Area 27-point (L)"),
                    ]),
                ]),
            ]),
            info("AFPointSelected", &[
                Writable("int16u"),
                PrintConvs(&[
                    Conv::Map(&[
                        (0, "None"),
                        (1, "Upper-left"),
                        (2, "Top"),
                        (3, "Upper-right"),
                        (4, "Left"),
                        (5, "Mid-left"),
                        (6, "Center"),
                        (7, "Mid-right"),
                        (8, "Right"),
                        (9, "Lower-left"),
                        (10, "Bottom"),
                        (11, "Lower-right"),
                        (65530, "Auto 2"),
                        (65531, "AF Select"),
                        (65532, "Face Detect AF"),
                        (65533, "Automatic Tracking AF"),
                        (65534, "Fixed Center"),
                        (65535, "Auto"),
                    ]),
                    Conv::Map(&[(0, "Single Point"), (1, "Expanded Area")]),
                ]),
            ]),
        ]),
        choice(id(0x000f), &[
            info("AFPointsInFocus", &[
                Condition(|cx| re!(r"K-(3|S1|S2)\b").is_match(cx.model())),
                Writable("int32u"),
                PrintHex,
                PrintLookup(&Lookup {
                    numbers: &[(0, "(none)")],
                    bits: Some(&[
                        (0, "Top-left"),
                        (1, "Top Near-left"),
                        (2, "Top"),
                        (3, "Top Near-right"),
                        (4, "Top-right"),
                        (5, "Upper-left"),
                        (6, "Upper Near-left"),
                        (7, "Upper-middle"),
                        (8, "Upper Near-right"),
                        (9, "Upper-right"),
                        (10, "Far Left"),
                        (11, "Left"),
                        (12, "Near-left"),
                        (13, "Center"),
                        (14, "Near-right"),
                        (15, "Right"),
                        (16, "Far Right"),
                        (17, "Lower-left"),
                        (18, "Lower Near-left"),
                        (19, "Lower-middle"),
                        (20, "Lower Near-right"),
                        (21, "Lower-right"),
                        (22, "Bottom-left"),
                        (23, "Bottom Near-left"),
                        (24, "Bottom"),
                        (25, "Bottom Near-right"),
                        (26, "Bottom-right"),
                    ]),
                    ..Lookup::EMPTY
                }),
            ]),
            info("AFPointsInFocus", &[
                Writable("int16u"),
                PrintHex,
                PrintMap(&[
                    (0, "Fixed Center or Multiple"),
                    (1, "Top-left"),
                    (2, "Top-center"),
                    (3, "Top-right"),
                    (4, "Left"),
                    (5, "Center"),
                    (6, "Right"),
                    (7, "Bottom-left"),
                    (8, "Bottom-center"),
                    (9, "Bottom-right"),
                    (0xffff, "None"),
                ]),
            ]),
        ]),
        tag(0x0010, "FocusPosition", &[Writable("int16u")]),
        tag(0x0012, "ExposureTime", &[
            Priority(0),
            Writable("int32u"),
            ValueConv(|v, _| v * 1e-5),
            ValueConvInv(|v, _| v * 1e5),
            PrintConv(|v, _| if v > 42949 { "Unknown (Bulb)".into() } else { print_exposure_time(v) }),
            PrintConvInv(
                |v, _| if re!("(?i)(unknown|bulb)").is_match(v) { v.clone() } else { convert_fraction(v) },
            ),
        ]),
        tag(0x0013, "FNumber", &[
            Priority(0),
            Writable("int16u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0014, "ISO", &[
            Writable("int16u"),
            PrintMap(&[
                (3, "50"),
                (4, "64"),
                (5, "80"),
                (6, "100"),
                (7, "125"),
                (8, "160"),
                (9, "200"),
                (10, "250"),
                (11, "320"),
                (12, "400"),
                (13, "500"),
                (14, "640"),
                (15, "800"),
                (16, "1000"),
                (17, "1250"),
                (18, "1600"),
                (19, "2000"),
                (20, "2500"),
                (21, "3200"),
                (22, "4000"),
                (23, "5000"),
                (24, "6400"),
                (25, "8000"),
                (26, "10000"),
                (27, "12800"),
                (28, "16000"),
                (29, "20000"),
                (30, "25600"),
                (31, "32000"),
                (32, "40000"),
                (33, "51200"),
                (34, "64000"),
                (35, "80000"),
                (36, "102400"),
                (37, "128000"),
                (38, "160000"),
                (39, "204800"),
                (40, "256000"),
                (41, "320000"),
                (42, "409600"),
                (43, "512000"),
                (44, "640000"),
                (45, "819200"),
                (50, "50"),
                (100, "100"),
                (200, "200"),
                (258, "50"),
                (259, "70"),
                (260, "100"),
                (261, "140"),
                (262, "200"),
                (263, "280"),
                (264, "400"),
                (265, "560"),
                (266, "800"),
                (267, "1100"),
                (268, "1600"),
                (269, "2200"),
                (270, "3200"),
                (271, "4500"),
                (272, "6400"),
                (273, "9000"),
                (274, "12800"),
                (275, "18000"),
                (276, "25600"),
                (277, "36000"),
                (278, "51200"),
                (279, "72000"),
                (280, "102400"),
                (281, "144000"),
                (282, "204800"),
                (283, "288000"),
                (284, "409600"),
                (285, "576000"),
                (286, "819200"),
                (400, "400"),
                (800, "800"),
                (1600, "1600"),
                (3200, "3200"),
                (65534, "Auto 2"),
                (65535, "Auto"),
            ]),
        ]),
        tag(0x0015, "LightReading", &[Format("int16s"), Writable("int16u")]),
        choice(id(0x0016), &[
            info("ExposureCompensation", &[
                DataCondition(|cx| cx.count == 1),
                Writable("int16u"),
                ValueConv(|v, _| (v - 50) / 10),
                ValueConvInv(|v, _| int(v * 10 + 50.5)),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
            info("ExposureCompensation", &[
                Count(2),
                Writable("int16u"),
                ValueConv(|v, _| {
                    let v = re!(" .*").replace(v, "");
                    (v - 50) / 10
                }),
                ValueConvInv(|v, _| cat![int(v * 10 + 50.5), " 0"]),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
        ]),
        tag(0x0017, "MeteringMode", &[
            Writable("int16u"),
            PrintMap(&[(0, "Multi-segment"), (1, "Center-weighted average"), (2, "Spot"), (6, "Highlight")]),
        ]),
        tag(0x0018, "AutoBracketing", &[
            Count(-1),
            Writable("int16u"),
            ValueConvs(&[Conv::Func(|v, _| {
                if v < 10 {
                    return v / 3;
                }
                if v < 20 {
                    return v - 9.5;
                }
                if (v & 0x1000).truthy() {
                    return cat![v - 0x1000, "/2"];
                }
                if (v & 0x2000).truthy() {
                    return cat![v - 0x2000, "/3"];
                }
                v.clone()
            })]),
            ValueConvInvs(&[Conv::Func(exposure_step_inv)]),
            PrintConv(auto_bracketing),
            PrintConvInv(auto_bracketing_inv),
        ]),
        tag(0x0019, "WhiteBalance", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Daylight"),
                (2, "Shade"),
                (3, "Fluorescent"),
                (4, "Tungsten"),
                (5, "Manual"),
                (6, "Daylight Fluorescent"),
                (7, "Day White Fluorescent"),
                (8, "White Fluorescent"),
                (9, "Flash"),
                (10, "Cloudy"),
                (11, "Warm White Fluorescent"),
                (14, "Multi Auto"),
                (15, "Color Temperature Enhancement"),
                (17, "Kelvin"),
                (65534, "Unknown"),
                (65535, "User-Selected"),
            ]),
        ]),
        tag(0x001a, "WhiteBalanceMode", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Auto (Daylight)"),
                (2, "Auto (Shade)"),
                (3, "Auto (Flash)"),
                (4, "Auto (Tungsten)"),
                (6, "Auto (Daylight Fluorescent)"),
                (7, "Auto (Day White Fluorescent)"),
                (8, "Auto (White Fluorescent)"),
                (10, "Auto (Cloudy)"),
                (65534, "Unknown"),
                (65535, "User-Selected"),
            ]),
        ]),
        tag(0x001b, "BlueBalance", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        tag(0x001c, "RedBalance", &[
            Writable("int16u"),
            ValueConv(|v, _| v / 256),
            ValueConvInv(|v, _| int(v * 256 + 0.5)),
        ]),
        choice(id(0x001d), &[
            info("FocalLength", &[
                Condition(|cx| re!(r"^PENTAX Optio (30|33WR|43WR|450|550|555|750Z|X)\b").is_match(cx.model())),
                Priority(0),
                Writable("int32u"),
                ValueConv(|v, _| v / 10),
                ValueConvInv(|v, _| v * 10),
                PrintConv(|v, _| sprintf!("%.1f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
            ]),
            info("FocalLength", &[
                Priority(0),
                Writable("int32u"),
                ValueConv(|v, _| v / 100),
                ValueConvInv(|v, _| v * 100),
                PrintConv(|v, _| sprintf!("%.1f mm", v)),
                PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
            ]),
        ]),
        tag(0x001e, "DigitalZoom", &[Writable("int16u"), ValueConv(|v, _| v / 100), ValueConvInv(|v, _| v * 100)]),
        tag(0x001f, "Saturation", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[
                (0, "-2 (low)"),
                (1, "0 (normal)"),
                (2, "+2 (high)"),
                (3, "-1 (medium low)"),
                (4, "+1 (medium high)"),
                (5, "-3 (very low)"),
                (6, "+3 (very high)"),
                (7, "-4 (minimum)"),
                (8, "+4 (maximum)"),
                (65535, "None"),
            ])]),
        ]),
        tag(0x0020, "Contrast", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[
                (0, "-2 (low)"),
                (1, "0 (normal)"),
                (2, "+2 (high)"),
                (3, "-1 (medium low)"),
                (4, "+1 (medium high)"),
                (5, "-3 (very low)"),
                (6, "+3 (very high)"),
                (7, "-4 (minimum)"),
                (8, "+4 (maximum)"),
                (65535, "n/a"),
            ])]),
        ]),
        tag(0x0021, "Sharpness", &[
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(&[
                (0, "-2 (soft)"),
                (1, "0 (normal)"),
                (2, "+2 (hard)"),
                (3, "-1 (medium soft)"),
                (4, "+1 (medium hard)"),
                (5, "-3 (very soft)"),
                (6, "+3 (very hard)"),
                (7, "-4 (minimum)"),
                (8, "+4 (maximum)"),
            ])]),
        ]),
        tag(0x0022, "WorldTimeLocation", &[
            Group2("Time"),
            Writable("int16u"),
            PrintMap(&[(0, "Hometown"), (1, "Destination")]),
        ]),
        tag(0x0023, "HometownCity", &[Group2("Time"), Writable("int16u"), PrintMap(PENTAX_CITIES)]),
        tag(0x0024, "DestinationCity", &[Group2("Time"), Writable("int16u"), PrintMap(PENTAX_CITIES)]),
        tag(0x0025, "HometownDST", &[Group2("Time"), Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0026, "DestinationDST", &[Group2("Time"), Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0027, "DSPFirmwareVersion", &[
            Writable("undef"),
            ValueConv(|v, _| {
                if v.len() != 4 {
                    return v.clone();
                }
                // (all bits are inverted)
                sprintf!("%d %.2d %.2d %.2d", unpack("C*", v).map(|n| n ^ 0xff))
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\b\d+\b").find_all(v);
                if a.len() == 4 { pack!("C*", a.map(|n| (n & 0xff) ^ 0xff)) } else { v.clone() }
            }),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| re!(r"^(\d+)\.(\d+)\.(\d+)\.(\d+)").changed(v, "$1 $2 $3 $4").into()),
        ]),
        tag(0x0028, "CPUFirmwareVersion", &[
            Writable("undef"),
            ValueConv(|v, _| {
                if v.len() != 4 {
                    return v.clone();
                }
                // (all bits are inverted)
                sprintf!("%d %.2d %.2d %.2d", unpack("C*", v).map(|n| n ^ 0xff))
            }),
            ValueConvInv(|v, _| {
                let a = re!(r"\b\d+\b").find_all(v);
                if a.len() == 4 { pack!("C*", a.map(|n| (n & 0xff) ^ 0xff)) } else { v.clone() }
            }),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| re!(r"^(\d+)\.(\d+)\.(\d+)\.(\d+)").changed(v, "$1 $2 $3 $4").into()),
        ]),
        tag(0x0029, "FrameNumber", &[Writable("int32u")]),
        choice(id(0x002d), &[
            info("EffectiveLV", &[
                DataCondition(|cx| cx.format == "int16u"),
                Format("int16s"),
                Writable("int16u"),
                ValueConv(|v, _| v / 1024),
                ValueConvInv(|v, _| v * 1024),
                PrintConv(|v, _| sprintf!("%.1f", v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
            info("EffectiveLV", &[
                DataCondition(|cx| cx.format == "int32u"),
                Format("int32s"),
                Writable("int32u"),
                ValueConv(|v, _| v / 1024),
                ValueConvInv(|v, _| v * 1024),
                PrintConv(|v, _| sprintf!("%.1f", v)),
                PrintConvInv(|v, _| v.clone()),
            ]),
        ]),
        tag(0x0032, "ImageEditing", &[
            Format("int8u"),
            Count(4),
            Writable("undef"),
            PrintText(&[
                ("0 0", "None"),
                ("0 0 0 0", "None"),
                ("0 0 0 4", "Digital Filter"),
                ("1 0 0 0", "Resized"),
                ("16 0 0 0", "Frame Synthesis?"),
                ("2 0 0 0", "Cropped"),
                ("4 0 0 0", "Digital Filter 4"),
                ("6 0 0 0", "Digital Filter 6"),
                ("8 0 0 0", "Red-eye Correction"),
            ]),
        ]),
        tag(0x0033, "PictureMode", &[
            Count(3),
            Writable("int8u"),
            Set("Relist", Data::Items(&[Data::Items(&[Data::Int(0), Data::Int(1)]), Data::Int(2)])),
            PrintConvs(&[
                Conv::Text(&[
                    ("0 0", "Program"),
                    ("0 1", "Hi-speed Program"),
                    ("0 10", "No Flash"),
                    ("0 11", "Night Scene"),
                    ("0 12", "Surf & Snow"),
                    ("0 13", "Text"),
                    ("0 14", "Sunset"),
                    ("0 15", "Kids"),
                    ("0 16", "Pet"),
                    ("0 17", "Candlelight"),
                    ("0 18", "Museum"),
                    ("0 19", "Food"),
                    ("0 2", "DOF Program"),
                    ("0 20", "Stage Lighting"),
                    ("0 21", "Night Snap"),
                    ("0 23", "Blue Sky"),
                    ("0 24", "Sunset"),
                    ("0 26", "Night Scene HDR"),
                    ("0 27", "HDR"),
                    ("0 28", "Quick Macro"),
                    ("0 29", "Forest"),
                    ("0 3", "MTF Program"),
                    ("0 30", "Backlight Silhouette"),
                    ("0 31", "Max. Aperture Priority"),
                    ("0 32", "DOF"),
                    ("0 4", "Standard"),
                    ("0 5", "Portrait"),
                    ("0 6", "Landscape"),
                    ("0 7", "Macro"),
                    ("0 8", "Sport"),
                    ("0 9", "Night Scene Portrait"),
                    ("1 4", "Auto PICT (Standard)"),
                    ("1 5", "Auto PICT (Portrait)"),
                    ("1 6", "Auto PICT (Landscape)"),
                    ("1 7", "Auto PICT (Macro)"),
                    ("1 8", "Auto PICT (Sport)"),
                    ("10 0", "Aperture Priority, Off-Auto-Aperture"),
                    ("11 0", "Manual, Off-Auto-Aperture"),
                    ("12 0", "Bulb, Off-Auto-Aperture"),
                    ("13 0", "Shutter & Aperture Priority AE"),
                    ("14 0", "Shutter Priority AE"),
                    ("15 0", "Sensitivity Priority AE"),
                    ("16 0", "Flash X-Sync Speed AE"),
                    ("17 0", "Flash X-Sync Speed"),
                    ("18 0", "Auto Program (Normal)"),
                    ("18 1", "Auto Program (Hi-speed)"),
                    ("18 2", "Auto Program (DOF)"),
                    ("18 22", "Auto Program (Shallow DOF)"),
                    ("18 3", "Auto Program (MTF)"),
                    ("19 0", "Astrotracer"),
                    ("2 0", "Program (HyP)"),
                    ("2 1", "Hi-speed Program (HyP)"),
                    ("2 2", "DOF Program (HyP)"),
                    ("2 22", "Shallow DOF (HyP)"),
                    ("2 3", "MTF Program (HyP)"),
                    ("20 22", "Blur Control"),
                    ("24 0", "Aperture Priority (Adv.Hyp)"),
                    ("249 0", "Movie (TAv)"),
                    ("25 0", "Manual Exposure (Adv.Hyp)"),
                    ("250 0", "Movie (TAv, Auto Aperture)"),
                    ("251 0", "Movie (Manual)"),
                    ("252 0", "Movie (Manual, Auto Aperture)"),
                    ("253 0", "Movie (Av)"),
                    ("254 0", "Movie (Av, Auto Aperture)"),
                    ("255 0", "Movie (P, Auto Aperture)"),
                    ("255 4", "Video (4)"),
                    ("26 0", "Shutter and Aperture Priority (TAv)"),
                    ("3 0", "Green Mode"),
                    ("4 0", "Shutter Speed Priority"),
                    ("4 2", "Shutter Speed Priority 2"),
                    ("4 31", "Shutter Speed Priority 31"),
                    ("5 0", "Aperture Priority"),
                    ("5 2", "Aperture Priority 2"),
                    ("5 31", "Aperture Priority 31"),
                    ("6 0", "Program Tv Shift"),
                    ("7 0", "Program Av Shift"),
                    ("8 0", "Manual"),
                    ("9 0", "Bulb"),
                ]),
                Conv::Map(&[(0, "1/2 EV steps"), (1, "1/3 EV steps")]),
            ]),
        ]),
        tag(0x0034, "DriveMode", &[
            Count(4),
            Writable("int8u"),
            PrintConvs(&[
                Conv::Map(&[
                    (0, "Single-frame"),
                    (1, "Continuous"),
                    (2, "Continuous (Lo)"),
                    (3, "Burst"),
                    (4, "Continuous (Medium)"),
                    (5, "Continuous (Low)"),
                    (255, "Video"),
                ]),
                Conv::Map(&[
                    (0, "No Timer"),
                    (1, "Self-timer (12 s)"),
                    (2, "Self-timer (2 s)"),
                    (15, "Video"),
                    (16, "Mirror Lock-up"),
                    (255, "n/a"),
                ]),
                Conv::Map(&[
                    (0, "Shutter Button"),
                    (1, "Remote Control (3 s delay)"),
                    (2, "Remote Control"),
                    (4, "Remote Continuous Shooting"),
                ]),
                Conv::Map(&[
                    (0, "Single Exposure"),
                    (1, "Multiple Exposure"),
                    (2, "Composite Average"),
                    (3, "Composite Additive"),
                    (4, "Composite Bright"),
                    (8, "Interval Shooting"),
                    (10, "Interval Composite Average"),
                    (11, "Interval Composite Additive"),
                    (12, "Interval Composite Bright"),
                    (15, "Interval Movie"),
                    (16, "HDR"),
                    (32, "HDR Strong 1"),
                    (48, "HDR Strong 2"),
                    (64, "HDR Strong 3"),
                    (80, "HDR Manual"),
                    (224, "HDR Auto"),
                    (255, "Video"),
                ]),
            ]),
        ]),
        tag(0x0035, "SensorSize", &[
            Format("int16u"),
            Count(2),
            ValueConv(|v, _| v.words().map(|t| t / 500).join(" ")),
            ValueConvInv(|v, _| v.words().map(|t| t * 500).join(" ")),
            PrintConv(|v, _| sprintf!("%.3f x %.3f mm", v.words())),
            PrintConvInv(|v, _| {
                let v = re!(r"\s*mm$").replace(v, "");
                re!(r"\s*x\s*").replace(&v, " ")
            }),
        ]),
        tag(0x0037, "ColorSpace", &[Writable("int16u"), PrintMap(&[(0, "sRGB"), (1, "Adobe RGB")])]),
        tag(0x0038, "ImageAreaOffset", &[Count(2), Writable("int16u")]),
        tag(0x0039, "RawImageSize", &[Count(2), Writable("int16u"), PrintConv(|v, _| re!(" ").replace(v, "x"))]),
        tag(0x003c, "AFPointsInFocus", &[
            Format("int32u"),
            ValueConv(|v, _| v & 0x7ff),
            PrintLookup(&Lookup {
                numbers: &[(0, "(none)")],
                bits: Some(&[
                    (0, "Upper-left"),
                    (1, "Top"),
                    (2, "Upper-right"),
                    (3, "Left"),
                    (4, "Mid-left"),
                    (5, "Center"),
                    (6, "Mid-right"),
                    (7, "Right"),
                    (8, "Lower-left"),
                    (9, "Bottom"),
                    (10, "Lower-right"),
                ]),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x003d, "DataScaling", &[Writable("int16u")]),
        tag(0x003e, "PreviewImageBorders", &[Count(4), Writable("int8u")]),
        tag(0x003f, "LensRec", &[SubTable(&LENS_REC)]),
        tag(0x0040, "SensitivityAdjust", &[
            Writable("int16u"),
            ValueConv(|v, _| (v - 50) / 10),
            ValueConvInv(|v, _| v * 10 + 50),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0041, "ImageEditCount", &[Writable("int16u")]),
        tag(0x0047, "CameraTemperature", &[
            Writable("int8s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!("(?i) ?c$").replace(v, "")),
        ]),
        tag(0x0048, "AELock", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0049, "NoiseReduction", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        choice(id(0x004d), &[
            info("FlashExposureComp", &[
                DataCondition(|cx| cx.count == 1),
                Writable("int32s"),
                ValueConv(|v, _| v / 256),
                ValueConvInv(|v, _| int(v * 256 + (if v > 0 { 0.5 } else { -0.5 }))),
                PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
                PrintConvInv(|v, _| convert_fraction(v)),
            ]),
            info("FlashExposureComp", &[
                Count(2),
                Writable("int8s"),
                ValueConvs(&[Conv::Func(|v, _| v / 6)]),
                ValueConvInvs(&[Conv::Func(|v, _| v / 6)]),
                PrintConvs(&[Conv::Func(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() })]),
                PrintConvInvs(&[Conv::Func(|v, _| convert_fraction(v))]),
            ]),
        ]),
        tag(0x004f, "ImageTone", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Natural"),
                (1, "Bright"),
                (2, "Portrait"),
                (3, "Landscape"),
                (4, "Vibrant"),
                (5, "Monochrome"),
                (6, "Muted"),
                (7, "Reversal Film"),
                (8, "Bleach Bypass"),
                (9, "Radiant"),
                (10, "Cross Processing"),
                (11, "Flat"),
                (256, "Standard"),
                (257, "Vivid"),
                (258, "Monotone"),
                (259, "Soft Monotone"),
                (260, "Hard Monotone"),
                (261, "Hi-contrast B&W"),
                (262, "Positive Film"),
                (263, "Bleach Bypass 2"),
                (264, "Retro"),
                (265, "HDR Tone"),
                (266, "Cross Processing 2"),
                (267, "Negative Film"),
                (32768, "Standard"),
                (32769, "Hard"),
                (32770, "Soft"),
                (33024, "Standard"),
                (33025, "Solid"),
                (33026, "Soft"),
                (33027, "High Contrast"),
                (33028, "Grainy"),
                (33029, "HDR tone"),
            ]),
        ]),
        tag(0x0050, "ColorTemperature", &[
            Writable("int16u"),
            RawConv(|v, _| when(v.truthy(), v)),
            ValueConv(|v, _| 53190 - v),
            ValueConvInv(|v, _| 53190 - v),
        ]),
        tag(0x0053, "ColorTempDaylight", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0054, "ColorTempShade", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0055, "ColorTempCloudy", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0056, "ColorTempTungsten", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0057, "ColorTempFluorescentD", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0058, "ColorTempFluorescentN", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x0059, "ColorTempFluorescentW", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x005a, "ColorTempFlash", &[
            Count(4),
            Writable("undef"),
            ValueConv(color_temp),
            ValueConvInv(|v, _| {
                let a = v.words();
                if a.len() != 3 {
                    return Undef;
                }
                pack!("nCC", 53190 - &a[0], 0, (&a[1] & 0x0f) + ((&a[2] & 0x0f) << 4))
            }),
            PrintConv(|v, _| re!(" 0").replace_all(re!(" ([1-9])").replace_all(v, " +$1"), "  0")),
            PrintConvInv(|v, _| v.clone()),
        ]),
        choice(id(0x005c), &[
            info("ShakeReductionInfo", &[DataCondition(|cx| cx.count == 4), Format("undef"), SubTable(&SR_INFO)]),
            info("ShakeReductionInfo", &[Format("undef"), SubTable(&SR_INFO2)]),
        ]),
        tag(0x005d, "ShutterCount", &[
            Count(4),
            Writable("undef"),
            RawConv(|v, _| if v.len() == 4 { unpack1("N", v) } else { Undef }),
            RawConvInv(|v, cx| pack!("N", crypt_shutter_count(cx, v))),
            ValueConv(|v, cx| crypt_shutter_count(cx, v)),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x0060, "FaceInfo", &[Format("undef"), SubTable(&FACE_INFO)]),
        tag(0x0062, "RawDevelopmentProcess", &[
            Condition(|cx| re!("^(PENTAX|RICOH)").is_match(cx.make())),
            Writable("int16u"),
            PrintMap(&[
                (1, "1 (K10D,K200D,K2000,K-m)"),
                (3, "3 (K20D)"),
                (4, "4 (K-7)"),
                (5, "5 (K-x)"),
                (6, "6 (645D)"),
                (7, "7 (K-r)"),
                (8, "8 (K-5,K-5II,K-5IIs)"),
                (9, "9 (Q)"),
                (10, "10 (K-01,K-30,K-50,K-500)"),
                (11, "11 (Q10)"),
                (12, "12 (MX-1,Q-S1,Q7)"),
                (13, "13 (K-3,K-3II)"),
                (14, "14 (645Z)"),
                (15, "15 (K-S1,K-S2)"),
                (16, "16 (K-1)"),
                (17, "17 (K-70)"),
                (18, "18 (KP)"),
                (19, "19 (GR III)"),
                (20, "20 (K-3III)"),
                (21, "21 (K-3IIIMonochrome)"),
            ]),
        ]),
        tag(0x0067, "Hue", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "-2"),
                (1, "Normal"),
                (2, "2"),
                (3, "-1"),
                (4, "1"),
                (5, "-3"),
                (6, "3"),
                (7, "-4"),
                (8, "4"),
                (65535, "None"),
            ]),
        ]),
        tag(0x0068, "AWBInfo", &[Format("undef"), SubTable(&AWB_INFO)]),
        tag(0x0069, "DynamicRangeExpansion", &[
            Format("int8u"),
            Count(4),
            Writable("undef"),
            PrintConvs(&[Conv::Map(&[(0, "Off"), (1, "On")]), Conv::Map(&[(0, "0"), (1, "Enabled"), (2, "Auto")])]),
        ]),
        tag(0x006b, "TimeInfo", &[Format("undef"), SubTable(&TIME_INFO)]),
        tag(0x006c, "HighLowKeyAdj", &[
            Description("High/Low Key Adj"),
            Count(2),
            Writable("int16s"),
            PrintText(&[
                ("-1 0", "-1"),
                ("-2 0", "-2"),
                ("-3 0", "-3"),
                ("-4 0", "-4"),
                ("0 0", "0"),
                ("1 0", "1"),
                ("2 0", "2"),
                ("3 0", "3"),
                ("4 0", "4"),
            ]),
        ]),
        tag(0x006d, "ContrastHighlight", &[
            Count(2),
            Writable("int16s"),
            PrintText(&[
                ("-1 0", "-1"),
                ("-2 0", "-2"),
                ("-3 0", "-3"),
                ("-4 0", "-4"),
                ("0 0", "0"),
                ("1 0", "1"),
                ("2 0", "2"),
                ("3 0", "3"),
                ("4 0", "4"),
            ]),
        ]),
        tag(0x006e, "ContrastShadow", &[
            Count(2),
            Writable("int16s"),
            PrintText(&[
                ("-1 0", "-1"),
                ("-2 0", "-2"),
                ("-3 0", "-3"),
                ("-4 0", "-4"),
                ("0 0", "0"),
                ("1 0", "1"),
                ("2 0", "2"),
                ("3 0", "3"),
                ("4 0", "4"),
            ]),
        ]),
        tag(0x006f, "ContrastHighlightShadowAdj", &[
            Description("Contrast Highlight/Shadow Adj"),
            Writable("int8u"),
            PrintMap(&[(0, "Off"), (1, "On")]),
        ]),
        tag(0x0070, "FineSharpness", &[
            Count(-1),
            Writable("int8u"),
            PrintConvs(&[Conv::Map(&[(0, "Off"), (1, "On")]), Conv::Map(&[(0, "Normal"), (2, "Extra fine")])]),
        ]),
        tag(0x0071, "HighISONoiseReduction", &[
            Format("int8u"),
            PrintConvs(&[
                Conv::Map(&[(0, "Off"), (1, "Weakest"), (2, "Weak"), (3, "Strong"), (4, "Medium"), (255, "Auto")]),
                Conv::Map(&[
                    (0, "Inactive"),
                    (1, "Active"),
                    (2, "Active (Weak)"),
                    (3, "Active (Strong)"),
                    (4, "Active (Medium)"),
                ]),
                Conv::Map(&[(48, "ISO>400"), (56, "ISO>800"), (64, "ISO>1600"), (72, "ISO>3200")]),
            ]),
        ]),
        tag(0x0072, "AFAdjustment", &[Writable("int16s")]),
        tag(0x0073, "MonochromeFilterEffect", &[
            Writable("int16u"),
            PrintMap(&[
                (1, "Green"),
                (2, "Yellow"),
                (3, "Orange"),
                (4, "Red"),
                (5, "Magenta"),
                (6, "Blue"),
                (7, "Cyan"),
                (8, "Infrared"),
                (65535, "None"),
            ]),
        ]),
        tag(0x0074, "MonochromeToning", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "-4"),
                (1, "-3"),
                (2, "-2"),
                (3, "-1"),
                (4, "0"),
                (5, "1"),
                (6, "2"),
                (7, "3"),
                (8, "4"),
                (65535, "None"),
            ]),
        ]),
        tag(0x0076, "FaceDetect", &[
            Count(2),
            Writable("int8u"),
            DataMember("FacesDetected"),
            RawConv(|v, cx| {
                if let Some(c) = re!(r" (\d+)").captures(v) {
                    cx.set("FacesDetected", &c[1]);
                }
                v.clone()
            }),
            PrintConvs(&[
                Conv::Func(|v, _| if v.truthy() { cat!["On (", v, " faces max)"] } else { "Off".into() }),
                Conv::Func(|v, _| cat![v, " faces detected"]),
            ]),
            PrintConvInvs(&[
                Conv::Func(|v, _| if let Some(c) = re!(r"(\d+)").captures(v) { c[1].clone() } else { 0.into() }),
                Conv::Func(|v, _| if let Some(c) = re!(r"(\d+)").captures(v) { c[1].clone() } else { 0.into() }),
            ]),
        ]),
        tag(0x0077, "FaceDetectFrameSize", &[Count(2), Writable("int16u")]),
        tag(0x0079, "ShadowCorrection", &[
            Count(-1),
            Writable("int8u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Off"), (1, "On"), (2, "Auto 2")],
                texts: &[("0 0", "Off"), ("1 1", "Weak"), ("1 2", "Normal"), ("1 3", "Strong"), ("2 4", "Auto")],
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x007a, "ISOAutoMinSpeed", &[
            Count(2),
            Writable("int8u"),
            ValueConvs(&[
                Conv::None,
                Conv::Func(|v, _| if v.truthy() { exp(-pentax_ev(&(v - 68)) * LN_2) } else { 0.into() }),
            ]),
            ValueConvInvs(&[
                Conv::None,
                Conv::Func(|v, _| if v.truthy() { pentax_ev_inv(&(-ln(v) / LN_2)) + 68 } else { 0.into() }),
            ]),
            PrintConvs(&[
                Conv::Map(&[(1, "Shutter Speed Control"), (2, "Auto Slow"), (3, "Auto Standard"), (4, "Auto Fast")]),
                Conv::Func(|v, _| print_exposure_time(v)),
            ]),
            PrintConvInvs(&[Conv::None, Conv::Func(|v, _| convert_fraction(v))]),
        ]),
        tag(0x007b, "CrossProcess", &[
            Writable("int8u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Random"),
                (2, "Preset 1"),
                (3, "Preset 2"),
                (4, "Preset 3"),
                (33, "Favorite 1"),
                (34, "Favorite 2"),
                (35, "Favorite 3"),
            ]),
        ]),
        tag(0x007d, "LensCorr", &[Format("undef"), SubTable(&LENS_CORR)]),
        tag(0x007e, "WhiteLevel", &[Writable("int32u")]),
        tag(0x007f, "BleachBypassToning", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Off"),
                (1, "Green"),
                (2, "Yellow"),
                (3, "Orange"),
                (4, "Red"),
                (5, "Magenta"),
                (6, "Purple"),
                (7, "Blue"),
                (8, "Cyan"),
                (65535, "n/a"),
            ]),
        ]),
        tag(0x0080, "AspectRatio", &[PrintMap(&[(0, "4:3"), (1, "3:2"), (2, "16:9"), (3, "1:1")])]),
        tag(0x0082, "BlurControl", &[
            Count(4),
            Writable("int8u"),
            PrintConvs(&[
                Conv::Map(&[(0, "Off"), (1, "Low"), (2, "Medium"), (3, "High")]),
                Conv::None,
                Conv::None,
                Conv::None,
            ]),
        ]),
        tag(0x0085, "HDR", &[
            Format("int8u"),
            Count(4),
            PrintConvs(&[
                Conv::Map(&[
                    (0, "Off"),
                    (1, "HDR Auto"),
                    (2, "HDR 1"),
                    (3, "HDR 2"),
                    (4, "HDR 3"),
                    (5, "HDR Advanced"),
                ]),
                Conv::Map(&[(0, "Auto-align Off"), (1, "Auto-align On")]),
                Conv::Map(&[(0, "n/a"), (4, "1 EV"), (8, "2 EV"), (12, "3 EV")]),
            ]),
        ]),
        tag(0x0087, "ShutterType", &[Writable("int8u"), PrintMap(&[(0, "Normal"), (1, "Electronic")])]),
        tag(0x0088, "NeutralDensityFilter", &[
            Count(-1),
            Writable("int8u"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Off"), (1, "On")],
                texts: &[("0 0", "Off (Off)"), ("0 2", "Off (Auto)"), ("1 1", "On (On)"), ("1 2", "On (Auto)")],
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x008b, "ISO", &[Priority(0), Writable("int32u")]),
        tag(0x0092, "IntervalShooting", &[
            Count(2),
            Writable("int16u"),
            PrintLookup(&Lookup {
                texts: &[("0 0", "Off")],
                other: Some(|v, inverse, _| {
                    if inverse {
                        return v.tr("0-9 ", "", "dc");
                    }
                    re!(r"(\d+) (\d+)").replace(v, "Shot $1 of $2")
                }),
                ..Lookup::EMPTY
            }),
        ]),
        choice(id(0x0095), &[
            info("SkinToneCorrection", &[
                DataCondition(|cx| cx.count == 2),
                Count(2),
                Writable("int8s"),
                PrintText(&[("0 0", "Off"), ("1 1", "On (type 1)"), ("1 2", "On (type 2)")]),
            ]),
            info("SkinToneCorrection", &[
                DataCondition(|cx| cx.count == 3),
                Count(3),
                Writable("int8s"),
                PrintText(&[("0 0 0", "Off")]),
            ]),
        ]),
        tag(0x0096, "ClarityControl", &[
            Count(2),
            Writable("int8s"),
            PrintLookup(&Lookup { texts: &[("0 0", "Off")], other: Some(clarity), ..Lookup::EMPTY }),
        ]),
        tag(0x0098, "CropMode", &[
            Count(3),
            Writable("int8u"),
            PrintText(&[("0 0 0", "Full"), ("0 5 0", "Medium"), ("0 6 0", "Small")]),
        ]),
        tag(0x0099, "SnapFocusDistance", &[
            Count(3),
            Writable("int8u"),
            PrintText(&[
                ("1 0 0", "1 m"),
                ("2 0 0", "1.5 m"),
                ("255 0 0", "inf"),
                ("3 0 0", "2 m"),
                ("3 0 1", "2 m - DOF3"),
                ("3 0 2", "2 m - DOF2"),
                ("3 0 3", "2 m - DOF1"),
                ("4 0 0", "2.5 m"),
                ("5 0 0", "5 m"),
                ("6 0 0", "3.5 m"),
                ("7 0 0", "0.3 m"),
            ]),
        ]),
        tag(0x009e, "HDF", &[Writable("int8u"), PrintMap(&[(0, "Off"), (1, "On"), (2, "Red Filter")])]),
        tag(0x0200, "BlackPoint", &[Count(4), Writable("int16u")]),
        tag(0x0201, "WhitePoint", &[Count(4), Writable("int16u")]),
        tag(0x0203, "ColorMatrixA", &[
            Count(9),
            Writable("int16s"),
            ValueConv(|v, _| v.words().map(|t| t / 8192).join(" ")),
            ValueConvInv(|v, _| v.words().map(|t| int(t * 8192 + (if t < 0 { -0.5 } else { 0.5 }))).join(" ")),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.5f", t)).join(" ")),
            PrintConvInv(|v, _| cat![v]),
        ]),
        tag(0x0204, "ColorMatrixB", &[
            Count(9),
            Writable("int16s"),
            ValueConv(|v, _| v.words().map(|t| t / 8192).join(" ")),
            ValueConvInv(|v, _| v.words().map(|t| int(t * 8192 + (if t < 0 { -0.5 } else { 0.5 }))).join(" ")),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.5f", t)).join(" ")),
            PrintConvInv(|v, _| cat![v]),
        ]),
        choice(id(0x0205), &[
            info("CameraSettings", &[
                DataCondition(|cx| cx.count < 25),
                SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&CAMERA_SETTINGS) }),
            ]),
            info("CameraSettingsUnknown", &[SubDirectory(&SubDir {
                byte_order: "BigEndian",
                ..SubDir::of(&CAMERA_SETTINGS_UNKNOWN)
            })]),
        ]),
        choice(id(0x0206), &[
            info("AEInfo", &[
                DataCondition(|cx| {
                    cx.count <= 25 && cx.count != 21 && cx.keep("AEInfoSize", cx.count.clone()).truthy()
                }),
                SubTable(&AE_INFO),
            ]),
            info("AEInfo2", &[DataCondition(|cx| cx.count == 21), SubTable(&AE_INFO2)]),
            info("AEInfo3", &[DataCondition(|cx| cx.count == 48 || cx.count == 64), SubTable(&AE_INFO3)]),
            info("AEInfoUnknown", &[SubTable(&AE_INFO_UNKNOWN)]),
        ]),
        choice(id(0x0207), &[
            info("LensInfo", &[
                DataCondition(|cx| {
                    re!(r"(\*ist|GX-1[LS])").is_match(cx.model())
                        || re!("(K100D|K110D)").is_match(cx.model())
                            && re!(r"(?s)^.{20}(\xff|\x00\x00)").is_match(cx.data)
                }),
                SubTable(&LENS_INFO),
            ]),
            info("LensInfo", &[
                DataCondition(|cx| cx.count != 90 && cx.count != 91 && cx.count != 80 && cx.count != 128 && cx.count != 168),
                SubTable(&LENS_INFO2),
            ]),
            info("LensInfo", &[DataCondition(|cx| cx.count == 90), SubTable(&LENS_INFO3)]),
            info("LensInfo", &[DataCondition(|cx| cx.count == 91), SubTable(&LENS_INFO4)]),
            info("LensInfo", &[DataCondition(|cx| cx.count == 80 || cx.count == 128), SubTable(&LENS_INFO5)]),
        ]),
        choice(id(0x0208), &[
            info("FlashInfo", &[DataCondition(|cx| cx.count == 27), SubTable(&FLASH_INFO)]),
            info("FlashInfoUnknown", &[SubTable(&FLASH_INFO_UNKNOWN)]),
        ]),
        tag(0x0209, "AEMeteringSegments", &[
            Format("int8u"),
            Count(-1),
            PrintConv(|v, _| {
                let exposure = |n: &Value| {
                    if num_eq(n, 255) {
                        "n/a".into()
                    } else if num_eq(n, 0) {
                        "0".into()
                    } else {
                        sprintf!("%.1f", n / 8 - 6)
                    }
                };
                v.words().map(exposure).join(" ")
            }),
            PrintConvInv(|v, _| {
                let number = |s: &Value| {
                    if re!("(?i)^n").is_match(s) {
                        255.into()
                    } else if num_eq(s, 0) {
                        "0".into()
                    } else {
                        int((s + 6) * 8 + 0.5)
                    }
                };
                v.words().map(number).join(" ")
            }),
        ]),
        tag(0x020a, "FlashMeteringSegments", &[
            Format("int8u"),
            Count(-1),
            PrintConv(|v, _| {
                let exposure = |n: &Value| {
                    if num_eq(n, 255) {
                        "n/a".into()
                    } else if num_eq(n, 0) {
                        "0".into()
                    } else {
                        sprintf!("%.1f", n / 8 - 6)
                    }
                };
                v.words().map(exposure).join(" ")
            }),
            PrintConvInv(|v, _| {
                let number = |s: &Value| {
                    if re!("(?i)^n").is_match(s) {
                        255.into()
                    } else if num_eq(s, 0) {
                        "0".into()
                    } else {
                        int((s + 6) * 8 + 0.5)
                    }
                };
                v.words().map(number).join(" ")
            }),
        ]),
        tag(0x020b, "SlaveFlashMeteringSegments", &[
            Format("int8u"),
            Count(-1),
            PrintConv(|v, _| {
                let exposure = |n: &Value| {
                    if num_eq(n, 255) {
                        "n/a".into()
                    } else if num_eq(n, 0) {
                        "0".into()
                    } else {
                        sprintf!("%.1f", n / 8 - 6)
                    }
                };
                v.words().map(exposure).join(" ")
            }),
            PrintConvInv(|v, _| {
                let number = |s: &Value| {
                    if re!("(?i)^n").is_match(s) {
                        255.into()
                    } else if num_eq(s, 0) {
                        "0".into()
                    } else {
                        int((s + 6) * 8 + 0.5)
                    }
                };
                v.words().map(number).join(" ")
            }),
        ]),
        tag(0x020d, "WB_RGGBLevelsDaylight", &[Count(4), Writable("int16u")]),
        tag(0x020e, "WB_RGGBLevelsShade", &[Count(4), Writable("int16u")]),
        tag(0x020f, "WB_RGGBLevelsCloudy", &[Count(4), Writable("int16u")]),
        tag(0x0210, "WB_RGGBLevelsTungsten", &[Count(4), Writable("int16u")]),
        tag(0x0211, "WB_RGGBLevelsFluorescentD", &[Count(4), Writable("int16u")]),
        tag(0x0212, "WB_RGGBLevelsFluorescentN", &[Count(4), Writable("int16u")]),
        tag(0x0213, "WB_RGGBLevelsFluorescentW", &[Count(4), Writable("int16u")]),
        tag(0x0214, "WB_RGGBLevelsFlash", &[Count(4), Writable("int16u")]),
        tag(0x0215, "CameraInfo", &[Format("undef"), SubTable(&CAMERA_INFO)]),
        tag(0x0216, "BatteryInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&BATTERY_INFO) })]),
        tag(0x021b, "SaturationInfo", &[Unknown, Binary, NotWritable]),
        tag(0x021c, "ColorMatrixA2", &[Format("int16s"), Count(9), Writable("undef")]),
        tag(0x021d, "ColorMatrixB2", &[Format("int16s"), Count(9), Writable("undef")]),
        tag(0x021f, "AFInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&AF_INFO) })]),
        tag(0x0220, "HuffmanTable", &[Unknown, Binary, NotWritable]),
        tag(0x0221, "KelvinWB", &[SubTable(&KELVIN_WB)]),
        tag(0x0222, "ColorInfo", &[SubTable(&COLOR_INFO)]),
        tag(0x0224, "EVStepInfo", &[SubTable(&EV_STEP_INFO), Drop(200)]),
        tag(0x0226, "ShotInfo", &[SubTable(&SHOT_INFO)]),
        tag(0x0227, "FacePos", &[Condition(|cx| cx.get("FacesDetected").truthy()), SubTable(&FACE_POS)]),
        tag(0x0228, "FaceSize", &[Condition(|cx| cx.get("FacesDetected").truthy()), SubTable(&FACE_SIZE)]),
        tag(0x0229, "SerialNumber", &[Writable("string")]),
        choice(id(0x022a), &[
            info("FilterInfo", &[
                Condition(|cx| cx.make().starts_with("RICOH")),
                SubDirectory(&SubDir { byte_order: "LittleEndian", ..SubDir::of(&FILTER_INFO) }),
            ]),
            info("FilterInfo", &[SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&FILTER_INFO) })]),
        ]),
        choice(id(0x022b), &[
            info("LevelInfoK3III", &[
                Condition(|cx| cx.model().contains("K-3 Mark III")),
                SubTable(&LEVEL_INFO_K3III),
            ]),
            info("LevelInfo", &[SubTable(&LEVEL_INFO)]),
        ]),
        tag(0x022d, "WBLevels", &[DataCondition(|cx| cx.count == 100), SubTable(&WB_LEVELS)]),
        tag(0x022e, "Artist", &[Group2("Author"), Writable("string")]),
        tag(0x022f, "Copyright", &[Group2("Author"), Writable("string")]),
        tag(0x0230, "FirmwareVersion", &[Writable("string")]),
        tag(0x0231, "ContrastDetectAFArea", &[Count(4), Writable("int16u")]),
        tag(0x0235, "CrossProcessParams", &[Format("int8u"), Count(10), Writable("undef")]),
        tag(0x0238, "CAFPointInfo", &[SubTable(&CAF_POINT_INFO)]),
        tag(0x0239, "LensInfoQ", &[SubTable(&LENS_INFO_Q)]),
        tag(0x023f, "Model", &[Description("Camera Model Name"), Writable("string")]),
        tag(0x0243, "PixelShiftInfo", &[SubTable(&PIXEL_SHIFT_INFO)]),
        tag(0x0245, "AFPointInfo", &[SubTable(&AF_POINT_INFO)]),
        tag(0x0247, "ImageControl", &[SubTable(&IMAGE_CONTROL)]),
        tag(0x03fe, "DataDump", &[NotWritable, PrintConv(|v, _| binary(v))]),
        choice(id(0x03ff), &[
            info("TempInfo", &[
                Condition(|cx| re!(r"K-(01|3|30|5|50|500)\b").is_match(cx.model())),
                SubTable(&TEMP_INFO),
            ]),
            info("UnknownInfo", &[SubTable(&UNKNOWN_INFO)]),
        ]),
        tag(0x0402, "ToneCurve", &[PrintConv(|v, _| binary(v))]),
        tag(0x0403, "ToneCurves", &[PrintConv(|v, _| binary(v))]),
        tag(0x0405, "UnknownBlock", &[Unknown, Binary, Writable("undef"), Drop(1)]),
        tag(0x040b, "FaceInfoK3III", &[SubTable(&FACE_INFO_K3III)]),
        tag(0x040c, "AFInfoK3III", &[SubTable(&AF_INFO_K3III)]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
    ],
    ..TableDef::new("Pentax::Main")
};

/// Information in PENT atom of MOV videos from the Optio WG-2 GPS.
pub static PENT: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(26, "Model", &[Description("Camera Model Name"), Format("string[24]")]),
        tag(56, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(60, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(68, "ExposureCompensation", &[
            Format("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
        ]),
        tag(84, "FocalLength", &[Format("int32u"), PrintConv(|v, _| cat![v, " mm"])]),
        tag(113, "DateTime1", &[Group2("Time"), Format("string[24]")]),
        tag(139, "DateTime2", &[Group2("Time"), Format("string[24]")]),
        tag(167, "ISO", &[Format("int32u")]),
        tag(199, "GPSVersionID", &[
            Group1("GPS"),
            Group2("Location"),
            Format("undef[8]"),
            DataMember("GPSVersionID"),
            RawConv(|v, cx| cx.keep("GPSVersionID", if let Some(v) = re!("GPS_").changed(v, "") {
                unpack("C*", &v).join(" ")
            } else {
                Undef
            })),
            PrintConv(|v, _| v.tr(" ", ".", "")),
        ]),
        tag(207, "GPSLatitudeRef", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("string[2]"),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        tag(209, "GPSLatitude", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("rational64u[3]"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(233, "GPSLongitudeRef", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("string[2]"),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        tag(235, "GPSLongitude", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("rational64u[3]"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
        ]),
        tag(259, "GPSAltitudeRef", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("int8u"),
            PrintMap(&[(0, "Above Sea Level"), (1, "Below Sea Level")]),
        ]),
        tag(260, "GPSAltitude", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("rational64u"),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
        ]),
        tag(284, "GPSTimeStamp", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Time"),
            Format("rational64u[3]"),
            ValueConv(|v, _| convert_time_stamp(v).into()),
            PrintConv(|v, _| print_time_stamp(&v.to_str()).into()),
        ]),
        tag(308, "GPSSatellites", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("string[3]"),
        ]),
        tag(311, "GPSStatus", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("string[2]"),
            PrintText(&[("A", "Measurement Active"), ("V", "Measurement Void")]),
        ]),
        tag(313, "GPSMeasureMode", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("string[2]"),
            PrintMap(&[(2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")]),
        ]),
        tag(315, "GPSMapDatum", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Location"),
            Format("string[7]"),
        ]),
        tag(322, "GPSDateStamp", &[
            Condition(|cx| cx.get("GPSVersionID").truthy()),
            Group1("GPS"),
            Group2("Time"),
            Format("string[11]"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
        ]),
        tag(371, "AudioCodecID", &[Format("string[4]")]),
        tag(2003, "PreviewImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| Value::from(cx.size - 0x7d3)),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("Pentax::PENT")
};

/// PreviewImage information found in PXTH atom of K-01 MOV videos.
pub static PXTH: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "PreviewImageLength", &[Format("int32u")]),
        tag(4, "PreviewImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[0].clone()),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::binary("Pentax::PXTH")
};

/// Pixel shift information for the K-3II.
pub static PIXEL_SHIFT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "PixelShiftResolution", &[PrintMap(&[(0, "Off"), (1, "On")])])],
    ..TableDef::binary_rw("Pentax::PixelShiftInfo")
};

/// Pentax metadata in S1 AVI maker notes.
pub static S1: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[tag(0x0000, "MakerNoteVersion", &[Count(4), Writable("undef")])],
    ..TableDef::new("Pentax::S1")
};

/// Shake reduction information.
pub static SR_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "SRResult", &[PrintLookup(&Lookup {
            numbers: &[(0, "Not stabilized")],
            bits: Some(&[(0, "Stabilized"), (6, "Not ready")]),
            ..Lookup::EMPTY
        })]),
        tag(1, "ShakeReduction", &[PrintMap(&[
            (0, "Off"),
            (1, "On"),
            (4, "Off (4)"),
            (5, "On but Disabled"),
            (6, "On (Video)"),
            (7, "On (7)"),
            (15, "On (15)"),
            (39, "On (mode 2)"),
            (135, "On (135)"),
            (167, "On (mode 1)"),
        ])]),
        tag(2, "SRHalfPressTime", &[
            ValueConv(|v, _| v / 60),
            ValueConvInv(|v, _| {
                let v_ = v * 60;
                if v_ < 255 { int(v_ + 0.5) } else { 255.into() }
            }),
            PrintConv(|v, _| cat![sprintf!("%.2f s", v), if v > 254.5 / 60.0 { " or longer" } else { "" }]),
            PrintConvInv(|v, _| v.tr("0-9.", "", "dc")),
        ]),
        tag(3, "SRFocalLength", &[
            ValueConv(|v, _| if (v & 0x01).truthy() { v * 4 } else { v / 2 }),
            ValueConvInv(|v, _| if v <= 127 { int(v) * 2 } else { int(v / 4) | 0x01 }),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::SRInfo")
};

/// Shake reduction information for the K-3.
pub static SR_INFO2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "SRResult", &[Unknown, PrintBits(&[])]),
        tag(1, "ShakeReduction", &[PrintMap(&[
            (0, "Off"),
            (1, "On"),
            (4, "Off (AA simulation off)"),
            (5, "On but Disabled"),
            (6, "On (Video)"),
            (7, "On (AA simulation off)"),
            (8, "Off (AA simulation type 1) (8)"),
            (12, "Off (AA simulation type 1)"),
            (15, "On (AA simulation type 1)"),
            (16, "Off (AA simulation type 2) (16)"),
            (20, "Off (AA simulation type 2)"),
            (23, "On (AA simulation type 2)"),
        ])]),
    ],
    ..TableDef::binary_rw("Pentax::SRInfo2")
};

/// Shot information? - ref.
pub static SHOT_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(1, "CameraOrientation", &[
        Condition(|cx| re!(r"K-(5|7|r|x)\b").is_match(cx.model())),
        PrintHex,
        PrintMap(&[
            (0x10, "Horizontal (normal)"),
            (0x20, "Rotate 180"),
            (0x30, "Rotate 90 CW"),
            (0x40, "Rotate 270 CW"),
            (0x50, "Upwards"),
            (0x60, "Downwards"),
        ]),
    ])],
    ..TableDef::binary_rw("Pentax::ShotInfo")
};

/// Temperature information for some models.
pub static TEMP_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(10, "ShotNumber", &[Condition(|cx| cx.model().contains("K-3 Mark III")), ValueConv(|v, _| v + 1)]),
        tag(12, "SensorTemperature", &[
            Condition(|cx| !cx.model().contains("K-3 Mark III")),
            Format("int16s"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
            PrintConvInv(|v, _| re!("(?i) ?c$").replace(v, "")),
        ]),
        tag(14, "SensorTemperature2", &[
            Condition(|cx| !cx.model().contains("K-3 Mark III")),
            Format("int16s"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
            PrintConvInv(|v, _| re!("(?i) ?c$").replace(v, "")),
        ]),
        tag(20, "CameraTemperature4", &[
            Condition(|cx| re!(r"K-5\b").is_match(cx.model())),
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!("(?i) ?c$").replace(v, "")),
        ]),
        tag(22, "CameraTemperature5", &[
            Condition(|cx| re!(r"K-5\b").is_match(cx.model())),
            Format("int16s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!("(?i) ?c$").replace(v, "")),
        ]),
        tag(42, "SensorTemperature", &[
            Condition(|cx| cx.model().contains("K-3 Mark III")),
            Format("int16s"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| sprintf!("%.1f C", v)),
            PrintConvInv(|v, _| re!("(?i) ?c$").replace(v, "")),
        ]),
    ],
    ..TableDef::binary_rw("Pentax::TempInfo")
};

/// World time settings.
pub static TIME_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Time"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(2, "HometownCity", &[PrintMap(PENTAX_CITIES)]),
        tag(3, "DestinationCity", &[PrintMap(PENTAX_CITIES)]),
        key("0.1", "WorldTimeLocation", &[Mask(0x1), PrintMap(&[(0, "Hometown"), (1, "Destination")])]),
        key("0.2", "HometownDST", &[Mask(0x2), PrintMap(NO_YES)]),
        key("0.3", "DestinationDST", &[Mask(0x4), PrintMap(NO_YES)]),
    ],
    ..TableDef::binary_rw("Pentax::TimeInfo")
};

/// Pentax type 2 (Casio-like) maker notes.
pub static TYPE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "int16u",
    tags: &[
        tag(0x0001, "RecordingMode", &[PrintMap(&[(0, "Auto"), (1, "Night Scene"), (2, "Manual")])]),
        tag(0x0002, "Quality", &[PrintMap(&[(0, "Good"), (1, "Better"), (2, "Best")])]),
        tag(0x0003, "FocusMode", &[PrintMap(&[(2, "Custom"), (3, "Auto")])]),
        tag(0x0004, "FlashMode", &[PrintMap(&[(1, "Auto"), (2, "On"), (4, "Off"), (6, "Red-eye reduction")])]),
        tag(0x0007, "WhiteBalance", &[PrintMap(&[
            (0, "Auto"),
            (1, "Daylight"),
            (2, "Shade"),
            (3, "Tungsten"),
            (4, "Fluorescent"),
            (5, "Manual"),
        ])]),
        tag(0x000a, "DigitalZoom", &[Writable("int32u")]),
        tag(0x000b, "Sharpness", &[PrintMap(&[(0, "Normal"), (1, "Soft"), (2, "Hard")])]),
        tag(0x000c, "Contrast", &[PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High")])]),
        tag(0x000d, "Saturation", &[PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High")])]),
        tag(0x0014, "ISO", &[
            Priority(0),
            PrintMap(&[
                (10, "100"),
                (16, "200"),
                (50, "50"),
                (100, "100"),
                (200, "200"),
                (400, "400"),
                (800, "800"),
                (1600, "1600"),
                (3200, "3200"),
                (65534, "Auto 2"),
                (65535, "Auto"),
            ]),
        ]),
        tag(0x0017, "ColorFilter", &[PrintMap(&[(1, "Full"), (2, "Black & White"), (3, "Sepia")])]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
        tag(0x1000, "HometownCityCode", &[Count(4), Writable("undef")]),
        tag(0x1001, "DestinationCityCode", &[Count(4), Writable("undef")]),
    ],
    ..TableDef::new("Pentax::Type2")
};

/// ASCII-based maker notes of Optio E20 and E25.
pub static TYPE4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_hp),
    tags: &[key("F/W Version", "FirmwareVersion", &[])],
    ..TableDef::new("Pentax::Type4")
};

/// Currently unknown info.
pub static UNKNOWN_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[],
    ..TableDef::binary_rw("Pentax::UnknownInfo")
};

/// White balance RGGB levels.
pub static WB_LEVELS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(2, "WB_RGGBLevelsDaylight", &[Format("int16u[4]")]),
        tag(11, "WB_RGGBLevelsShade", &[Format("int16u[4]")]),
        tag(20, "WB_RGGBLevelsCloudy", &[Format("int16u[4]")]),
        tag(29, "WB_RGGBLevelsTungsten", &[Format("int16u[4]")]),
        tag(38, "WB_RGGBLevelsFluorescentD", &[Format("int16u[4]")]),
        tag(47, "WB_RGGBLevelsFluorescentN", &[Format("int16u[4]")]),
        tag(56, "WB_RGGBLevelsFluorescentW", &[Format("int16u[4]")]),
        tag(65, "WB_RGGBLevelsFlash", &[Format("int16u[4]")]),
        tag(74, "WB_RGGBLevelsFluorescentL", &[Format("int16u[4]")]),
        tag(83, "WB_RGGBLevelsUnknown", &[Unknown, Format("int16u[4]")]),
        tag(92, "WB_RGGBLevelsUserSelected", &[Format("int16u[4]")]),
    ],
    ..TableDef::binary_rw("Pentax::WBLevels")
};

fn digital_filter01_raw(v: &Value, cx: &mut Cx<'_>) -> Value {
    if !v.starts_with("\0") || cx.option("Unknown").truthy() {
        unpack("Cc*", v).join(" ")
    } else {
        Undef
    }
}

fn lens_type_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut v = v.words();
    v[0] = &v[0] & 0x0f;
    v[1] = &v[2] * 256 + &v[3];
    cat![v[0], " ", v[1]]
}

fn lens_type_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut v = v.words();
    if v.len() != 2 {
        return Undef;
    }
    v[2] = &v[1] >> 8 & 0xff;
    v[3] = &v[1] & 0xff;
    v[1] = 0.into();
    v.join(" ")
}

/// How much red, green and blue is used for a black and white image. The first number has the signs.
fn bw_filter(v: &Value, _: &mut Cx<'_>) -> Value {
    let a = v.words();
    if !a[0].truthy() {
        return "Off".into();
    }
    let percent = |i: usize| if (&a[0] & (0x08 << i)).truthy() { -&a[i] } else { a[i].clone() };
    list![sprintf!("R%+d%%", percent(1)), sprintf!("G%+d%%", percent(2)), sprintf!("B%+d%%", percent(3))].into()
}

/// Lenses that some cameras give another series number.
fn other_series(v: &Value, inverse: bool, names: &Lookup) -> Value {
    let Some(c) = re!("(?s)^(4|7|11|13) (.*)").captures(v).filter(|_| !inverse) else { return Undef };
    let in_series = |series: &str| names.look_up(cat![series, " ", c[2]]);
    let series = c[1].to_text();
    // the *istD may report series 4 for lenses of series 7
    if let Some(name) = in_series("7").filter(|_| series == "4") {
        return cat![name, " (", v, ")"];
    }
    let other = match &series[..] {
        // cameras that don't know SDM lenses, such as the K10 with older firmware, may report series 7 instead of 8
        "4" | "7" => "8",
        // there seems to be some inconsistency between FA and DFA lenses for the 645D
        "11" => "13",
        _ => "11",
    };
    in_series(other).map(|name| cat![name, " ? (", v, ")"]).into()
}

/// Exposure steps can be 1/2 or 1/3.
fn exposure_step_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"/(\d+)$").captures(v) {
        let v = re!(r"/(\d+)$").replace(v, "");
        return if num_eq(&c[1], 2) {
            v + 0x1000
        } else if num_eq(&c[1], 3) {
            v + 0x2000
        } else {
            Undef
        };
    }
    if num_gt(abs(v - int(v) - 0.5), 0.05) { int(v * 3 + 0.5) } else { int(v + 10) }
}

/// "0.3 EV, WB-BA+2"
fn auto_bracketing(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut a = v.words();
    if a[0].truthy() && !a[0].contains("/") {
        a[0] = sprintf!("%.1f", a[0]);
    }
    if a[1].truthy() {
        let kind = &a[1] >> 8;
        let name = EXTENDED_BRACKETS.look_up(&kind).map_or_else(|| cat!["Unknown(", kind, ")"], Value::from);
        a[1] = sprintf!("%s+%d", name, &a[1] & 0xff);
    } else if a.len() > 1 {
        a[1] = "No Extended Bracket".into();
    }
    a.join(" EV, ")
}

fn auto_bracketing_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut a = re!(", ?").split(v);
    if a.is_empty() {
        warn_undefined(missing_item("v", 0), "join or string");
        return "".into();
    }
    a[0] = re!("(?i) ?EV").replace(&a[0], "");
    if !a[1].truthy() {
        return a.join(" ");
    }
    let named = re!(r"([\w-]+)\+(\d+)").captures(&a[1]).and_then(|c| {
        let (kind, _) = EXTENDED_BRACKETS.iter().find(|(_, name)| c[1] == *name)?;
        Some((kind << 8) + &c[2])
    });
    if re!(r"(?i)^No\b").is_match(&a[1]) {
        a[1] = 0.into();
    } else if let Some(c) = re!(r"(?i)Unknown\((\d+)\)\+(\d+)").captures(&a[1]) {
        a[1] = (&c[1] << 8) + &c[2];
    } else if let Some(number) = named {
        a[1] = number;
    } else {
        warn("Bad extended bracket\n");
    }
    a.join(" ")
}

/// A color temperature, and the adjustments for blue-amber and green-magenta in one byte.
fn color_temp(v: &Value, _: &mut Cx<'_>) -> Value {
    if v.len() != 4 {
        return v.clone();
    }
    let a = unpack("nCC", v);
    let signed = |n: Value| if num_ge(&n, 8) { n - 16 } else { n };
    cat![53190 - &a[0], " ", signed(&a[2] & 0x0f), " ", signed(&a[2] >> 4)]
}

/// The first number says whether the second one is used.
fn clarity(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if inverse {
        return re!(r"(\d+ -?\d+)").captures(v).map_or_else(|| cat!["1 ", v], |c| c[1].clone());
    }
    match re!(r"^1 (-?\d+)$").captures(v) {
        Some(c) if c[1].truthy() => sprintf!("%+d", c[1]),
        Some(_) => 0.into(),
        None => cat!["Unknown (", v, ")"],
    }
}

const EXTENDED_BRACKETS: Names = &[
    (1, "WB-BA"),
    (2, "WB-GM"),
    (3, "Saturation"),
    (4, "Sharpness"),
    (5, "Contrast"),
    (6, "Hue"),
    (7, "HighLowKey"),
];
