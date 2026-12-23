// SPDX-License-Identifier: GPL-3.0-or-later
//! Read information from BitTorrent file.

use super::print_date;
use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::value::*;

pub static FILES: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("length", "File1Length", &[PrintConv(|v, _| file_size(v))]),
        key("md5sum", "File1MD5Sum", &[]),
        key("path", "File1Path", &[JoinPath]),
        key("path.utf-8", "File1PathUTF-8", &[JoinPath]),
    ],
    ..TableDef::new("Torrent::Files")
};

pub static INFO: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("file-duration", "File1Duration", &[]),
        key("file-media", "File1Media", &[]),
        key("files", "", &[SubTable(&FILES)]),
        key("length", "", &[]),
        key("md5sum", "MD5Sum", &[]),
        key("name", "", &[]),
        key("name.utf-8", "NameUTF-8", &[]),
        key("piece length", "PieceLength", &[]),
        key("pieces", "Pieces", &[]),
        key("private", "", &[]),
        key("profiles", "", &[SubTable(&PROFILES)]),
    ],
    ..TableDef::new("Torrent::Info")
};

/// Tags extracted from BitTorrent files.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("announce", "", &[]),
        key("announce-list", "AnnounceList1", &[]),
        key("comment", "", &[]),
        key("created by", "Creator", &[]),
        key("creation date", "CreateDate", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time(v, true)),
            PrintConv(print_date),
        ]),
        key("encoding", "", &[]),
        key("info", "", &[SubTable(&INFO)]),
        key("url-list", "URLList1", &[]),
    ],
    ..TableDef::new("Torrent::Main")
};

pub static PROFILES: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("acodec", "Profile1AudioCodec", &[]),
        key("height", "Profile1Height", &[]),
        key("vcodec", "Profile1VideoCodec", &[]),
        key("width", "Profile1Width", &[]),
    ],
    ..TableDef::new("Torrent::Profiles")
};
