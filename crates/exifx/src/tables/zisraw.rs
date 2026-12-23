// SPDX-License-Identifier: GPL-3.0-or-later
//! Read ZISRAW (CZI) meta information.

use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::value::*;

pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(32, "ZISRAWVersion", &[Format("int32u[2]"), PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(48, "PrimaryFileGUID", &[Format("undef[16]"), ValueConv(|v, _| unpack1("H*", v))]),
        tag(64, "FileGUID", &[Format("undef[16]"), ValueConv(|v, _| unpack1("H*", v))]),
    ],
    ..TableDef::binary("ZISRAW::Main")
};
