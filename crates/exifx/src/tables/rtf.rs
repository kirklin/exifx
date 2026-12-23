// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Rich Text Format meta information.

use super::print_date;
use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Supported RTF character entities.
pub static RTF_ENTITY: &[(&str, i64)] = &[
    ("bullet", 8226),
    ("emdash", 8212),
    ("endash", 8211),
    ("ldblquote", 8220),
    ("lquote", 8216),
    ("par", 10),
    ("rdblquote", 8221),
    ("rquote", 8217),
    ("tab", 9),
];

/// RTF tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("author", "", &[Group2("Author")]),
        key("buptim", "BackupTime", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("category", "", &[]),
        key("comment", "", &[]),
        key("company", "", &[]),
        key("copyright", "", &[Group2("Author")]),
        key("creatim", "CreateDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("doccomm", "Comments", &[]),
        key("edmins", "TotalEditTime", &[PrintConv(|v, _| time_span(v, Some(60.0)))]),
        key("hlinkbase", "HyperlinkBase", &[]),
        key("id", "InternalIDNumber", &[]),
        key("keywords", "", &[]),
        key("manager", "", &[]),
        key("nofchars", "Characters", &[]),
        key("nofcharsws", "CharactersWithSpaces", &[]),
        key("nofpages", "Pages", &[]),
        key("nofwords", "Words", &[]),
        key("operator", "LastModifiedBy", &[]),
        key("printim", "LastPrinted", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("revtim", "ModifyDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("subject", "", &[]),
        key("title", "", &[]),
        key("vern", "InternalVersionNumber", &[]),
        key("version", "RevisionNumber", &[]),
    ],
    ..TableDef::new("RTF::Main")
};

/// Lookup for user-defined properties (none are pre-defined and this table doesn't appear in the docs)
pub static USER_PROPS: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[],
    ..TableDef::new("RTF::UserProps")
};
