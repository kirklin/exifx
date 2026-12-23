// SPDX-License-Identifier: GPL-3.0-or-later
//! Read meta information from other uncommon formats.

use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Other info.
pub static PFM: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key(
            "ByteOrder",
            "",
            &[PrintConv(|v, _| Value::from(if v > 0 { "Big-endian" } else { "Little-endian" }))],
        ),
        key("ColorSpace", "", &[PrintText(&[("PF", "RGB"), ("Pf", "Monochrome")])]),
        key("ImageHeight", "", &[]),
        key("ImageWidth", "", &[]),
    ],
    ..TableDef::new("Other::PFM")
};
