// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write JPEG XL meta information.

use super::jpeg;
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::jxl::{process_codestream, process_jbrd, rewrite_jbrd};

pub static MAIN: TableDef = TableDef {
    groups: ["Jpeg2000", "JXL", "Image"],
    process: Some(process_codestream),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("ImageHeight", "", &[]),
        key("ImageWidth", "", &[]),
        key("Orientation", "Orientation", &[PrintMap(&[
            (1, "Horizontal (normal)"),
            (2, "Mirror horizontal"),
            (3, "Rotate 180"),
            (4, "Mirror vertical"),
            (5, "Mirror horizontal and rotate 270 CW"),
            (6, "Rotate 90 CW"),
            (7, "Mirror horizontal and rotate 90 CW"),
            (8, "Rotate 270 CW"),
        ])]),
    ],
    ..TableDef::new("JXL::Main")
};

/// Tags extracted from the 'jbrd' box.
pub static JBRD: TableDef = TableDef {
    groups: ["Jpeg2000", "JXL", "Image"],
    process: Some(process_jbrd),
    write: Some(rewrite_jbrd),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("JPEGData", "", &[SubTable(&jpeg::MAIN)]),
        key("JPEGReconstructionData", "", &[
            Protected(1),
            IsWritable,
            Set("KeepWhenDeleteAll", Data::Int(1)),
            WriteCheck(|_, _| "May only delete this tag".into()),
            ValueConvInv(|v, cx| cx.inverse_file_name(&v.to_str()).into()),
        ]),
    ],
    ..TableDef::new("JXL::jbrd")
};
