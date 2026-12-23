// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Flexible Image Transport System metadata.

use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// FITS tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("AUTHOR", "Author", &[Group2("Author")]),
        key("BACKGRND", "Background", &[]),
        key("COMMENT", "Comment", &[PrintConv(|v, _| re!("^ +").replace(v, ""))]),
        key("DATE", "CreateDate", &[Group2("Time")]),
        key("DATE-END", "ObservationDateEnd", &[Group2("Time")]),
        key("DATE-OBS", "ObservationDate", &[Group2("Time")]),
        key("HISTORY", "History", &[PrintConv(|v, _| re!("^ +").replace(v, ""))]),
        key("INSTRUME", "Instrument", &[]),
        key("OBJECT", "Object", &[]),
        key("OBSERVER", "Observer", &[]),
        key("REFERENC", "Reference", &[]),
        key("TELESCOP", "Telescope", &[]),
        key("TIME-END", "ObservationTimeEnd", &[Group2("Time")]),
        key("TIME-OBS", "ObservationTime", &[Group2("Time")]),
    ],
    ..TableDef::new("FITS::Main")
};
