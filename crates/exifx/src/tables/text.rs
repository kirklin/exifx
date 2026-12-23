// SPDX-License-Identifier: GPL-3.0-or-later
//! Deduce characteristics of TXT and CSV files.

use super::def::{key, Data, TableDef};
use super::def::Attr::*;

/// Text tags.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Document"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("ByteOrderMark", "", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("ColumnCount", "", &[]),
        key("Delimiter", "", &[PrintText(&[("", "(none)"), ("\t", "Tab"), (",", "Comma"), (";", "Semicolon")])]),
        key("LineCount", "", &[]),
        key("MIMEEncoding", "", &[Group2("Other")]),
        key("Newlines", "", &[PrintText(&[
            ("", "(none)"),
            ("\n", "Unix LF"),
            ("\r", "Macintosh CR"),
            ("\r\n", "Windows CRLF"),
        ])]),
        key("Quoting", "", &[PrintText(&[("", "(none)"), ("\"", "Double quotes"), ("'", "Single quotes")])]),
        key("RowCount", "", &[]),
        key("WordCount", "", &[]),
    ],
    ..TableDef::new("Text::Main")
};
