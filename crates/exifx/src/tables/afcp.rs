// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write AFCP trailer.

use super::{iptc, Cx};
use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::afcp::process_afcp;
use crate::value::*;

pub static MAIN: TableDef = TableDef {
    process: Some(process_afcp),
    tags: &[
        key("IPTC", "", &[SubTable(&iptc::MAIN)]),
        key("Nail", "ThumbnailImage", &[Group2("Preview"), RawConv(thumbnail_image)]),
        key("PrVw", "PreviewImage", &[Group2("Preview"), RawConv(thumbnail_image)]),
        key("TEXT", "Text", &[]),
    ],
    ..TableDef::new("AFCP::Main")
};

/// The image starts somewhere after the header.
fn thumbnail_image(v: &Value, cx: &mut Cx<'_>) -> Value {
    let start = v.position(b"\xff\xd8\xff", 10).unwrap_or(18);
    cx.valid_image(&v.substr_from(start))
}
