// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Capture One EIP and COS files.

use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::xmp::process_xmp;
use crate::value::*;

/// CaptureOne COS XML tags - tags are added dynamically when encountered - this table is not listed in tag name docs.
pub static MAIN: TableDef = TableDef {
    groups: ["XML", "XML", "Image"],
    process: Some(process_xmp),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[key("ColorCorrections", "", &[Hidden, ValueConv(|v, _| binary(v))])],
    ..TableDef::new("CaptureOne::Main")
};
