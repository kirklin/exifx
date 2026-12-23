// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Shockwave Flash meta information.

use super::{print_date, xmp};
use super::def::{key, tag, Data, Lookup, TableDef};
use super::def::Attr::*;
use crate::formats::flac::process_bit_stream;
use crate::formats::flash::process_meta;
use crate::value::*;

/// Name lookup for known AMF data types.
pub static AMF_TYPE: &[&str] = &[
    "double", "boolean", "string", "object", "movieClip", "null", "undefined", "reference",
    "mixedArray", "objectEnd", "array", "date", "longString", "unsupported", "recordSet", "XML",
    "typedObject", "AMF3data",
];

/// Test for AMF structure types (object, mixed array or typed object)
pub static IS_STRUCT: &[i64] = &[3, 8, 16];

/// Meta packets that we process.
pub static PROCESS_META_PACKET: &[&str] = &["onMetaData", "onXMPData"];

/// Tags in Flash Video packet header.
pub static AUDIO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_bit_stream),
    tags: &[
        key("Bit0-3", "AudioEncoding", &[PrintMap(&[
            (0, "PCM-BE (uncompressed)"),
            (1, "ADPCM"),
            (2, "MP3"),
            (3, "PCM-LE (uncompressed)"),
            (4, "Nellymoser 16kHz Mono"),
            (5, "Nellymoser 8kHz Mono"),
            (6, "Nellymoser"),
            (7, "G.711 A-law logarithmic PCM"),
            (8, "G.711 mu-law logarithmic PCM"),
            (10, "AAC"),
            (11, "Speex"),
            (13, "MP3 8-Khz"),
            (15, "Device-specific sound"),
        ])]),
        key("Bit4-5", "AudioSampleRate", &[ValueLookup(&Lookup {
            numbers: &[(0, "5512"), (1, "11025"), (2, "22050"), (3, "44100")],
            ..Lookup::EMPTY
        })]),
        key("Bit6", "AudioBitsPerSample", &[ValueConv(|v, _| 8 * (v + 1))]),
        key("Bit7", "AudioChannels", &[ValueConv(|v, _| v + 1), PrintMap(&[(1, "1 (mono)"), (2, "2 (stereo)")])]),
    ],
    ..TableDef::new("Flash::Audio")
};

/// Tags in Flash META CuePoint structure.
pub static CUE_POINT: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_meta),
    tags: &[
        key("name", "Name", &[]),
        key("parameters", "Parameter", &[SubTable(&PARAMETER)]),
        key("time", "Time", &[]),
        key("type", "Type", &[]),
    ],
    ..TableDef::new("Flash::CuePoint")
};

/// Packets in Flash Video files.
pub static FLV: TableDef = TableDef {
    tags: &[
        tag(0x0008, "Audio", &[SubTable(&AUDIO), Set("BitMask", Data::Int(4))]),
        tag(0x0009, "Video", &[SubTable(&VIDEO), Set("BitMask", Data::Int(1))]),
        tag(0x0012, "Meta", &[SubTable(&META)]),
    ],
    ..TableDef::new("Flash::FLV")
};

/// Information extracted from SWF header.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Video"],
    more: &[("VARS", Data::Map(&[("ALPHA_FIRST", Data::Int(1))]))],
    tags: &[
        tag(0x0045, "FlashAttributes", &[PrintBits(&[(0, "UseNetwork"), (3, "ActionScript3"), (4, "HasMetadata")])]),
        tag(0x004d, "XMP", &[SubTable(&xmp::MAIN)]),
        key("Compressed", "", &[PrintMap(&[(0, "False"), (1, "True")])]),
        key("Duration", "", &[PrintConv(|v, _| duration(v))]),
        key("FlashVersion", "", &[]),
        key("FrameCount", "", &[]),
        key("FrameRate", "", &[]),
        key("ImageHeight", "", &[]),
        key("ImageWidth", "", &[]),
    ],
    ..TableDef::new("Flash::Main")
};

/// Tags in Flash META packet (in ActionScript Message Format)
pub static META: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_meta),
    tags: &[
        key("audiocodecid", "AudioCodecID", &[Group2("Audio")]),
        key("audiodatarate", "AudioBitrate", &[
            Group2("Audio"),
            ValueConv(|v, _| v * 1000),
            PrintConv(|v, _| bitrate(v)),
        ]),
        key("audiodelay", "AudioDelay", &[Group2("Audio")]),
        key("audiosamplerate", "AudioSampleRate", &[Group2("Audio")]),
        key("audiosamplesize", "AudioSampleSize", &[Group2("Audio")]),
        key("audiosize", "AudioSize", &[Group2("Audio")]),
        key("bytelength", "ByteLength", &[]),
        key("canSeekToEnd", "CanSeekToEnd", &[]),
        key("canseekontime", "CanSeekOnTime", &[]),
        key("createdby", "CreatedBy", &[]),
        key("creationdate", "CreateDate", &[Group2("Time"), ValueConv(|v, _| re!(r"\s+$").replace(v, ""))]),
        key("cuePoints", "CuePoint", &[SubTable(&CUE_POINT)]),
        key("datasize", "DataSize", &[]),
        key("duration", "Duration", &[PrintConv(|v, _| duration(v))]),
        key("filesize", "FileSizeBytes", &[]),
        key("framerate", "FrameRate", &[PrintConv(|v, _| int(v * 1000 + 0.5) / 1000)]),
        key("hasAudio", "HasAudio", &[Group2("Audio")]),
        key("hasCuePoints", "HasCuePoints", &[]),
        key("hasKeyframes", "HasKeyFrames", &[]),
        key("hasMetadata", "HasMetadata", &[]),
        key("hasVideo", "HasVideo", &[]),
        key("height", "ImageHeight", &[]),
        key("httphostheader", "HTTPHostHeader", &[]),
        key("keyframesFilepositions", "KeyFramePositions", &[]),
        key("keyframesTimes", "KeyFramesTimes", &[]),
        key("lastkeyframetimestamp", "LastKeyFrameTime", &[]),
        key("lasttimestamp", "LastTimeStamp", &[]),
        key("liveXML", "XMP", &[SubTable(&xmp::MAIN)]),
        key("metadatacreator", "MetadataCreator", &[]),
        key("metadatadate", "MetadataDate", &[Group2("Time"), PrintConv(print_date)]),
        key("pmsg", "Message", &[]),
        key("purl", "URL", &[]),
        key("sourcedata", "SourceData", &[]),
        key("starttime", "StartTime", &[PrintConv(|v, _| duration(v))]),
        key("stereo", "Stereo", &[Group2("Audio")]),
        key("totaldatarate", "TotalDataRate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| int(v + 0.5))]),
        key("totalduration", "TotalDuration", &[PrintConv(|v, _| duration(v))]),
        key("videocodecid", "VideoCodecID", &[]),
        key("videodatarate", "VideoBitrate", &[ValueConv(|v, _| v * 1000), PrintConv(|v, _| bitrate(v))]),
        key("videosize", "VideoSize", &[]),
        key("width", "ImageWidth", &[]),
    ],
    ..TableDef::new("Flash::Meta")
};

/// Tags in Flash META CuePoint Parameter structure.
pub static PARAMETER: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_meta),
    tags: &[],
    ..TableDef::new("Flash::Parameter")
};

/// Tags in Flash Video packet header.
pub static VIDEO: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_bit_stream),
    tags: &[key("Bit4-7", "VideoEncoding", &[PrintMap(&[
        (1, "JPEG"),
        (2, "Sorensen H.263"),
        (3, "Screen Video"),
        (4, "On2 VP6"),
        (5, "On2 VP6 Alpha"),
        (6, "Screen Video 2"),
        (7, "H.264"),
    ])])],
    ..TableDef::new("Flash::Video")
};
