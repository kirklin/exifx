// SPDX-License-Identifier: GPL-3.0-or-later
//! Read APP4 SCALADO metadata.

use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::scalado::process_scalado;
use crate::value::*;

/// JPEG APP4 SCALADO tags.
pub static MAIN: TableDef = TableDef {
    groups: ["APP4", "Scalado", "Image"],
    process: Some(process_scalado),
    format: "int32s",
    tag_prefix: Some("Scalado"),
    tags: &[
        key("HGHT", "PreviewImageHeight", &[ValueConv(|v, _| if v.truthy() { abs(v) } else { Undef })]),
        key("QUAL", "PreviewQuality", &[ValueConv(|v, _| if v.truthy() { abs(v) } else { Undef })]),
        key("SPMO", "DataLength", &[Unknown]),
        key("WDTH", "PreviewImageWidth", &[ValueConv(|v, _| if v.truthy() { abs(v) } else { Undef })]),
    ],
    ..TableDef::new("Scalado::Main")
};
