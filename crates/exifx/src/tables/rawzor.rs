// SPDX-License-Identifier: GPL-3.0-or-later
//! Read meta information from Rawzor compressed images.

use super::print_file_size;
use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Rawzor-specific tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Other"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("CompressionFactor", "", &[PrintConv(|v, _| sprintf!("%.2f", v))]),
        key("OriginalFileSize", "", &[PrintConv(print_file_size)]),
        key("OriginalFileType", "", &[]),
        key("RawzorCreatorVersion", "", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| sprintf!("%.2f", v))]),
        key("RawzorRequiredVersion", "", &[ValueConv(|v, _| v / 100), PrintConv(|v, _| sprintf!("%.2f", v))]),
    ],
    ..TableDef::new("Rawzor::Main")
};
