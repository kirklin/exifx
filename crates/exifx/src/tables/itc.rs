// SPDX-License-Identifier: GPL-3.0-or-later
//! Read iTunes Cover Flow meta information.

use super::def::{key, tag, Lookup, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// ITC header information.
pub static HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(16, "DataType", &[Format("undef[4]"), PrintText(&[("artw", "Artwork")])])],
    ..TableDef::binary("ITC::Header")
};

/// ITC item information.
pub static ITEM: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(0, "LibraryID", &[Format("undef[8]"), ValueConv(|v, _| unpack1("H*", v).uc())]),
        tag(2, "TrackID", &[Format("undef[8]"), ValueConv(|v, _| unpack1("H*", v).uc())]),
        tag(4, "DataLocation", &[
            Format("undef[4]"),
            PrintText(&[("down", "Downloaded Separately"), ("locl", "Local Music File")]),
        ]),
        tag(5, "ImageType", &[
            Format("undef[4]"),
            ValueLookup(&Lookup { texts: &[("\0\0\0\r", "JPEG"), ("PNGf", "PNG")], ..Lookup::EMPTY }),
        ]),
        tag(7, "ImageWidth", &[]),
        tag(8, "ImageHeight", &[]),
    ],
    ..TableDef::binary("ITC::Item")
};

/// Tags used in ITC files.
pub static MAIN: TableDef = TableDef {
    tags: &[
        key("data", "ImageData", &[]),
        key("itch", "", &[SubTable(&HEADER)]),
        key("item", "", &[SubTable(&ITEM)]),
    ],
    ..TableDef::new("ITC::Main")
};
