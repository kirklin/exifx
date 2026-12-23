// SPDX-License-Identifier: GPL-3.0-or-later
//! Read metadata from Audible audio books.

use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::formats::audible::{process_audible_cvrx, process_audible_meta};

pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        key("_chapter_count", "ChapterCount", &[]),
        key("_cover_art", "CoverArt", &[Group2("Preview"), Binary]),
        key("author", "Author", &[Group2("Author")]),
        key("copyright", "Copyright", &[Group2("Author")]),
        key("pub_date_start", "PublishDateStart", &[Group2("Time")]),
        key("pubdate", "PublishDate", &[Group2("Time")]),
    ],
    ..TableDef::new("Audible::Main")
};

/// 'cvrx' information observed in Audible .m4b audio books.
pub static CVRX: TableDef = TableDef {
    groups: ["QuickTime", "", "Audio"],
    process: Some(process_audible_cvrx),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[key("CoverArt", "CoverArt", &[Group2("Preview"), Binary]), key("CoverArtType", "CoverArtType", &[])],
    ..TableDef::new("Audible::cvrx")
};

/// 'meta' information observed in Audible .m4b audio books.
pub static META: TableDef = TableDef {
    groups: ["QuickTime", "", "Audio"],
    process: Some(process_audible_meta),
    tags: &[
        key("ALBUMARTIST", "AlbumArtist", &[Group2("Author")]),
        key("Album", "Album", &[]),
        key("Artist", "Artist", &[Group2("Author")]),
        key("Comment", "Comment", &[]),
        key("Genre", "Genre", &[]),
        key("SUBTITLE", "Subtitle", &[]),
        key("TOOL", "CreatorTool", &[]),
        key("Title", "Title", &[]),
        key("Year", "Year", &[Group2("Time")]),
        key("itunesmediatype", "iTunesMediaType", &[Description("iTunes Media Type")]),
        key("track", "ChapterName", &[]),
    ],
    ..TableDef::new("Audible::meta")
};

/// 'tags' atoms observed in Audible .m4b audio books.
pub static TAGS: TableDef = TableDef {
    groups: ["QuickTime", "", "Audio"],
    tags: &[
        key("cvrx", "Audible_cvrx", &[SubTable(&CVRX)]),
        key("meta", "Audible_meta", &[SubTable(&META)]),
        key("tseg", "Audible_tseg", &[SubTable(&TSEG)]),
    ],
    ..TableDef::new("Audible::tags")
};

/// 'tseg' information observed in Audible .m4b audio books.
pub static TSEG: TableDef = TableDef {
    groups: ["QuickTime", "", "Audio"],
    tags: &[
        key("meta", "Audible_meta2", &[SubTable(&META)]),
        key("tshd", "ChapterNumber", &[Format("int32u"), ValueConv(|v, _| v + 1)]),
    ],
    ..TableDef::new("Audible::tseg")
};
