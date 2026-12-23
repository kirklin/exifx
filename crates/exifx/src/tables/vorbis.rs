// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Ogg Vorbis audio meta information.

use super::flac;
use super::def::{key, tag, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::vorbis::process_comments;
use crate::formats::xmp::base64_data;
use crate::value::*;

pub static COMMENTS: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_comments),
    tags: &[
        key("ACTOR", "Actor", &[]),
        key("ALBUM", "Album", &[]),
        key("ARTIST", "Artist", &[Group2("Author"), IsList]),
        key("COMMENT", "Comment", &[]),
        key("COMPOSER", "Composer", &[]),
        key("CONTACT", "Contact", &[Group2("Author"), IsList]),
        key("COPYRIGHT", "Copyright", &[Group2("Author")]),
        key("COVERART", "CoverArt", &[Group2("Preview"), ValueConv(|v, _| base64_data(v))]),
        key("COVERARTMIME", "CoverArtMIMEType", &[]),
        key("DATE", "Date", &[Group2("Time")]),
        key("DESCRIPTION", "Description", &[]),
        key("DIRECTOR", "Director", &[]),
        key("ENCODED_BY", "EncodedBy", &[]),
        key("ENCODED_USING", "EncodedUsing", &[]),
        key("ENCODER", "Encoder", &[]),
        key("ENCODER_OPTIONS", "EncoderOptions", &[]),
        key("GENRE", "Genre", &[]),
        key("ISRC", "ISRCNumber", &[]),
        key("LICENSE", "License", &[Group2("Author")]),
        key("LOCATION", "Location", &[Group2("Location")]),
        key("METADATA_BLOCK_PICTURE", "Picture", &[
            Binary,
            SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&flac::PICTURE) }),
            RawConv(|v, _| base64_data(v)),
        ]),
        key("ORGANIZATION", "Organization", &[Group2("Author")]),
        key("PERFORMER", "Performer", &[Group2("Author"), IsList]),
        key("PRODUCER", "Producer", &[]),
        key("REPLAYGAIN_ALBUM_GAIN", "ReplayGainAlbumGain", &[]),
        key("REPLAYGAIN_ALBUM_PEAK", "ReplayGainAlbumPeak", &[]),
        key("REPLAYGAIN_TRACK_GAIN", "ReplayGainTrackGain", &[]),
        key("REPLAYGAIN_TRACK_PEAK", "ReplayGainTrackPeak", &[]),
        key("TITLE", "Title", &[]),
        key("TRACKNUMBER", "TrackNumber", &[]),
        key("VERSION", "Version", &[]),
        key("vendor", "", &[]),
    ],
    ..TableDef::new("Vorbis::Comments")
};

/// Vorbis composite tags.
pub static COMPOSITE: TableDef = TableDef {
    tags: &[key("Duration", "", &[
        Require(&[(0, "Vorbis:NominalBitrate"), (1, "FileSize")]),
        RawConv(|_, cx| if cx.val[0].truthy() { &cx.val[1] * 8 / &cx.val[0] } else { Undef }),
        PrintConv(|v, _| cat![duration(v), " (approx)"]),
    ])],
    ..TableDef::new("Vorbis::Composite")
};

pub static IDENTIFICATION: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(0, "VorbisVersion", &[Format("int32u")]),
        tag(4, "AudioChannels", &[]),
        tag(5, "SampleRate", &[Format("int32u")]),
        tag(9, "MaximumBitrate", &[
            Format("int32u"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| bitrate(v)),
        ]),
        tag(13, "NominalBitrate", &[
            Format("int32u"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| bitrate(v)),
        ]),
        tag(17, "MinimumBitrate", &[
            Format("int32u"),
            RawConv(|v, _| when(v.truthy(), v)),
            PrintConv(|v, _| bitrate(v)),
        ]),
    ],
    ..TableDef::binary("Vorbis::Identification")
};

/// Vorbis header types.
pub static MAIN: TableDef = TableDef {
    tags: &[
        tag(0x0001, "Identification", &[SubTable(&IDENTIFICATION)]),
        tag(0x0003, "Comments", &[SubTable(&COMMENTS)]),
    ],
    ..TableDef::new("Vorbis::Main")
};
