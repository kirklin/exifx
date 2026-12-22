// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Konica-Minolta RAW (MRW) meta information.

use super::{exif, minolta};
use super::def::{choice, id, info, key, tag, Lookup, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::tiff::{process_exif, write_tiff};
use crate::formats::minolta_raw::{convert_wb_mode, process_mrw_dir, write_mrw_dir};
use crate::value::*;

/// Minolta MRW tags.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    process: Some(process_mrw_dir),
    write: Some(write_mrw_dir),
    tags: &[
        key("\0PRD", "MinoltaPRD", &[SubTable(&PRD)]),
        key("\0RIF", "MinoltaRIF", &[SubTable(&RIF)]),
        key("\0TTW", "MinoltaTTW", &[SubDirectory(&SubDir {
            process: Some(process_exif),
            write: Some(write_tiff),
            ..SubDir::of(&exif::MAIN)
        })]),
        key("\0WBG", "MinoltaWBG", &[SubTable(&WBG)]),
    ],
    ..TableDef::new("MinoltaRaw::Main")
};

/// Minolta MRW PRD information.
pub static PRD: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    data_members: &[id(0)],
    tags: &[
        tag(0, "FirmwareID", &[
            Format("string[8]"),
            RawConv(|v, cx| {
                if cx.get("FILE_TYPE") == "MRW" {
                    cx.set("MinoltaPRD", 1);
                }
                v.clone()
            }),
        ]),
        tag(8, "SensorHeight", &[Format("int16u")]),
        tag(10, "SensorWidth", &[Format("int16u")]),
        tag(12, "ImageHeight", &[Format("int16u")]),
        tag(14, "ImageWidth", &[Format("int16u")]),
        tag(16, "RawDepth", &[Format("int8u")]),
        tag(17, "BitDepth", &[Format("int8u")]),
        tag(18, "StorageMethod", &[Format("int8u"), PrintMap(&[(82, "Padded"), (89, "Linear")])]),
        tag(23, "BayerPattern", &[Format("int8u"), PrintMap(&[(1, "RGGB"), (4, "GBRG")])]),
    ],
    ..TableDef::binary_rw("MinoltaRaw::PRD")
};

/// Minolta MRW RIF information.
pub static RIF: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(1, "Saturation", &[Format("int8s")]),
        tag(2, "Contrast", &[Format("int8s")]),
        tag(3, "Sharpness", &[Format("int8s")]),
        tag(4, "WBMode", &[PrintConv(|v, _| convert_wb_mode(v).into())]),
        tag(5, "ProgramMode", &[PrintMap(&[
            (0, "None"),
            (1, "Portrait"),
            (2, "Text"),
            (3, "Night Portrait"),
            (4, "Sunset"),
            (5, "Sports"),
        ])]),
        tag(6, "ISOSetting", &[
            RawConv(|v, _| unless(v == 255, v)),
            PrintLookup(&Lookup {
                numbers: &[
                    (0, "Auto"),
                    (48, "100"),
                    (56, "200"),
                    (64, "400"),
                    (72, "800"),
                    (80, "1600"),
                    (174, "80 (Zone Matching Low)"),
                    (184, "200 (Zone Matching High)"),
                ],
                other: Some(iso_setting),
                ..Lookup::EMPTY
            }),
        ]),
        choice(id(7), &[
            info("ColorMode", &[
                Condition(|cx| !cx.make().starts_with("SONY")),
                Priority(0),
                IsWritable,
                PrintMap(minolta::MINOLTA_COLOR_MODE),
            ]),
            info("ColorMode", &[
                Condition(|cx| cx.model() == "DSLR-A100"),
                Priority(0),
                IsWritable,
                PrintHex,
                PrintMap(minolta::SONY_COLOR_MODE),
            ]),
        ]),
        tag(8, "WB_RBLevelsTungsten", &[
            Condition(|cx| cx.model() == "DSLR-A100" || cx.get("MinoltaPRD").truthy()),
            Format("int16u[2]"),
        ]),
        tag(12, "WB_RBLevelsDaylight", &[
            Condition(|cx| cx.model() == "DSLR-A100" || cx.get("MinoltaPRD").truthy()),
            Format("int16u[2]"),
        ]),
        tag(16, "WB_RBLevelsCloudy", &[
            Condition(|cx| cx.model() == "DSLR-A100" || cx.get("MinoltaPRD").truthy()),
            Format("int16u[2]"),
        ]),
        tag(20, "WB_RBLevelsCoolWhiteF", &[
            Condition(|cx| cx.model() == "DSLR-A100" || cx.get("MinoltaPRD").truthy()),
            Format("int16u[2]"),
        ]),
        tag(24, "WB_RBLevelsFlash", &[
            Condition(|cx| cx.model() == "DSLR-A100" || cx.get("MinoltaPRD").truthy()),
            Format("int16u[2]"),
        ]),
        tag(28, "WB_RBLevelsCustom", &[
            Condition(|cx| cx.model() == "DSLR-A100" || cx.get("MinoltaPRD").truthy()),
            Format("int16u[2]"),
        ]),
        tag(32, "WB_RBLevelsShade", &[Condition(|cx| cx.model() == "DSLR-A100"), Format("int16u[2]")]),
        tag(36, "WB_RBLevelsDaylightF", &[Condition(|cx| cx.model() == "DSLR-A100"), Format("int16u[2]")]),
        tag(40, "WB_RBLevelsDayWhiteF", &[Condition(|cx| cx.model() == "DSLR-A100"), Format("int16u[2]")]),
        tag(44, "WB_RBLevelsWhiteF", &[Condition(|cx| cx.model() == "DSLR-A100"), Format("int16u[2]")]),
        tag(56, "ColorFilter", &[Condition(|cx| !cx.make().starts_with("SONY")), Format("int8s")]),
        tag(57, "BWFilter", &[]),
        tag(58, "ZoneMatching", &[
            Condition(|cx| !cx.make().starts_with("SONY")),
            Priority(0),
            PrintMap(&[(0, "ISO Setting Used"), (1, "High Key"), (2, "Low Key")]),
        ]),
        tag(59, "Hue", &[Format("int8s")]),
        tag(60, "ColorTemperature", &[
            Condition(|cx| !cx.make().starts_with("SONY")),
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
        ]),
        tag(74, "ZoneMatching", &[
            Condition(|cx| cx.make().starts_with("SONY")),
            Priority(0),
            PrintMap(&[(0, "ISO Setting Used"), (1, "High Key"), (2, "Low Key")]),
        ]),
        tag(76, "ColorTemperature", &[
            Condition(|cx| cx.model() == "DSLR-A100"),
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| v.truthy_or("Auto")),
            PrintConvInv(|v, _| if re!("(?i)Auto").is_match(v) { 0.into() } else { v.clone() }),
        ]),
        tag(77, "ColorFilter", &[Condition(|cx| cx.model() == "DSLR-A100")]),
        tag(78, "ColorTemperature", &[
            Condition(|cx| re!("^DSLR-A(200|700)$").is_match(cx.model())),
            ValueConv(|v, _| v * 100),
            ValueConvInv(|v, _| v / 100),
            PrintConv(|v, _| v.truthy_or("Auto")),
            PrintConvInv(|v, _| if re!("(?i)Auto").is_match(v) { 0.into() } else { v.clone() }),
        ]),
        tag(79, "ColorFilter", &[Condition(|cx| re!("^DSLR-A(200|700)$").is_match(cx.model()))]),
        tag(80, "RawDataLength", &[Condition(|cx| cx.model() == "DSLR-A100"), Format("int32u"), NotWritable]),
    ],
    ..TableDef::binary_rw("MinoltaRaw::RIF")
};

/// Minolta MRW WBG information.
pub static WBG: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "WBScale", &[Format("int8u[4]")]),
        choice(id(4), &[
            info("WB_GBRGLevels", &[Condition(|cx| re!(r"DiMAGE A200\b").is_match(cx.model())), Format("int16u[4]")]),
            info("WB_RGGBLevels", &[Format("int16u[4]")]),
        ]),
    ],
    ..TableDef::binary_rw("MinoltaRaw::WBG")
};

/// The ISO is on a logarithmic scale.
fn iso_setting(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if !inverse {
        return int(pow(2, (v - 48) / 8) * 100 + 0.5);
    }
    let iso = float(v).filter(|n| num_ne(n, 0));
    iso.map(|n| ln(n / 100) * 8 / LN_2 + 48).into()
}
