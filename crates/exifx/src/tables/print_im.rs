// SPDX-License-Identifier: GPL-3.0-or-later
//! Read PrintIM meta information.

use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::print_im::process_print_im;
use crate::value::*;

/// PrintIM table (proprietary specification by Epson)
pub static MAIN: TableDef = TableDef {
    groups: ["PrintIM", "PrintIM", "Printing"],
    process: Some(process_print_im),
    tag_prefix: Some("PrintIM"),
    print_conv: Some(|v, _| sprintf!("0x%.8x", v)),
    tags: &[key("PrintIMVersion", "", &[Description("PrintIM Version"), NoPrintConv])],
    ..TableDef::new("PrintIM::Main")
};
