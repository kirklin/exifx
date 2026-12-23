// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Mac OS Resource information.

use super::{font, photoshop, postscript};
use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::rsrc::process_rsrc;

/// Information decoded from Mac OS resources.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Document"],
    process: Some(process_rsrc),
    tags: &[
        key("8BIM", "PhotoshopInfo", &[SubTable(&photoshop::MAIN)]),
        key("POST_0x01f5", "PostscriptFont", &[SubTable(&postscript::MAIN)]),
        key("STR _0xbff3", "ApplicationMissingMsg", &[]),
        key("STR _0xbff4", "CreatorApplication", &[]),
        key("STR#_0x0080", "Keywords", &[]),
        key("TEXT_0x0080", "Description", &[]),
        key("sfnt", "Font", &[SubTable(&font::NAME)]),
        key("usro_0x0000", "OpenWithApplication", &[]),
        key("vers_0x0001", "ApplicationVersion", &[]),
    ],
    ..TableDef::new("RSRC::Main")
};
