// SPDX-License-Identifier: GPL-3.0-or-later
//! Read CBOR format metadata.

use super::def::{key, Data, Names, TableDef};
use super::def::Attr::*;
use crate::formats::cbor::process_cbor;

/// Optional CBOR type code.
pub static CBOR_TYPE6: Names = &[
    (0, "date/time string"),
    (1, "epoch-based date/time"),
    (2, "positive bignum"),
    (3, "negative bignum"),
    (4, "decimal fraction"),
    (5, "bigfloat"),
    (16, "COSE Encrypt0"),
    (17, "COSE Mac0"),
    (18, "COSE Sign1"),
    (19, "COSE Countersignature"),
    (21, "expected base64url encoding"),
    (22, "expected base64 encoding"),
    (23, "expected base16 encoding"),
    (24, "encoded CBOR data"),
    (25, "string number"),
    (26, "serialized Perl"),
    (27, "serialized code"),
    (28, "shared value"),
    (29, "shared value number"),
    (30, "rational"),
    (31, "missing array value"),
    (32, "URI"),
    (33, "base64url"),
    (34, "base64"),
    (35, "regular expression"),
    (36, "MIME message"),
    (55799, "CBOR magic number"),
];

pub static CBOR_TYPE7: Names = &[(20, "False"), (21, "True"), (22, "null"), (23, "undef")];

pub static MAIN: TableDef = TableDef {
    groups: ["JUMBF", "CBOR", "Other"],
    process: Some(process_cbor),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("authorIdentifier", "AuthorIdentifier", &[Group2("Author")]),
        key("authorName", "AuthorName", &[Group2("Author")]),
        key("dc:format", "Format", &[]),
        key("dc:title", "Title", &[]),
        key("documentID", "", &[]),
        key("instanceID", "", &[]),
        key("relationship", "", &[]),
        key("thumbnailHash", "", &[IsList]),
        key("thumbnailUrl", "ThumbnailURL", &[]),
    ],
    ..TableDef::new("CBOR::Main")
};
