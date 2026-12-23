// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Apple iWork '09 XML+ZIP files.

use super::def::{key, Data, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::xmp::process_xmp;

/// Test for recognized iWork document extensions and outer XML elements.
pub static IWORK_TYPE: TextNames = &[
    ("KEY", "KEY"),
    ("KTH", "KTH"),
    ("NMBTEMPLATE", "NMBTEMPLATE"),
    ("NUMBERS", "NUMBERS"),
    ("PAGES", "PAGES"),
    ("key:presentation", "KEY"),
    ("ls:document", "NUMBERS"),
    ("sl:document", "PAGES"),
];

pub static MIME_TYPE: TextNames = &[
    ("KEY", "application/x-iWork-keynote-sffkey"),
    ("KTH", "application/x-iWork-keynote-sffkth"),
    ("NMBTEMPLATE", "application/x-iwork-numbers-sfftemplate"),
    ("NUMBERS", "application/x-iwork-numbers-sffnumbers"),
    ("PAGES", "application/x-iwork-pages-sffpages"),
    ("PAGES.TEMPLATE", "application/x-iwork-pages-sfftemplate"),
];

/// IWork tags.
pub static MAIN: TableDef = TableDef {
    groups: ["XML", "XML", "Document"],
    process: Some(process_xmp),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("authors", "Author", &[Group2("Author")]),
        key("comment", "", &[]),
        key("copyright", "", &[Group2("Author")]),
        key("keywords", "", &[]),
        key("projects", "", &[IsList]),
        key("title", "", &[]),
    ],
    ..TableDef::new("iWork::Main")
};
