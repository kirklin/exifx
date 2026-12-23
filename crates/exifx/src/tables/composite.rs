// SPDX-License-Identifier: GPL-3.0-or-later
//! Read and write meta information.

use super::def::{Data, TableDef};
use crate::write::dummy_write;

/// Composite tags (accumulation of all Composite tag tables)
pub static COMPOSITE: TableDef = TableDef {
    groups: ["Composite", "Composite", ""],
    write: Some(dummy_write),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[],
    ..TableDef::new("Composite")
};
