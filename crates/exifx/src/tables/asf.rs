// SPDX-License-Identifier: GPL-3.0-or-later
//! Read ASF/WMA/WMV meta information.

use super::{print_date, riff, xmp, Cx};
use super::def::{choice, id, info, key, tag, Data, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::asf::{
    guid, process_asf, process_codec_list, process_content_branding, process_content_description,
    process_extended_content_description, process_metadata, process_picture,
};
use crate::value::*;

pub static STREAM_TYPE: TextNames = &[
    ("35907DE0-E415-11CF-A917-00805F5C442B", "Degradable JPEG"),
    ("3AFB65E2-47EF-40F2-AC2C-70A90D71D343", "Binary"),
    ("59DACFC0-59E6-11D0-A3AC-00A0C90348F6", "Command"),
    ("91BD222C-F21C-497A-8B6D-5AA86BFC0185", "File Transfer"),
    ("B61BE100-5B4E-11CF-A8FD-00805F5C442B", "JFIF"),
    ("BC19EFC0-5B4D-11CF-A8FD-00805F5C442B", "Video"),
    ("F8699E40-5B4D-11CF-A8FD-00805F5C442B", "Audio"),
];

pub static CODEC_LIST: TableDef = TableDef {
    process: Some(process_codec_list),
    tags: &[
        key("AudioCodecDescription", "", &[]),
        key("AudioCodecName", "", &[]),
        key("OtherCodecDescription", "", &[]),
        key("OtherCodecName", "", &[]),
        key("VideoCodecDescription", "", &[]),
        key("VideoCodecName", "", &[]),
    ],
    ..TableDef::new("ASF::CodecList")
};

pub static CONTENT_BRANDING: TableDef = TableDef {
    groups: ["", "", "Author"],
    process: Some(process_content_branding),
    tags: &[
        tag(0x0000, "BannerImageType", &[PrintMap(&[(0, "None"), (1, "Bitmap"), (2, "JPEG"), (3, "GIF")])]),
        tag(0x0001, "BannerImage", &[Group2("Preview"), Binary]),
        tag(0x0002, "BannerImageURL", &[]),
        tag(0x0003, "CopyrightURL", &[]),
    ],
    ..TableDef::new("ASF::ContentBranding")
};

pub static CONTENT_DESCR: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_content_description),
    tags: &[
        tag(0x0000, "Title", &[]),
        tag(0x0001, "Author", &[Group2("Author")]),
        tag(0x0002, "Copyright", &[Group2("Author")]),
        tag(0x0003, "Description", &[]),
        tag(0x0004, "Rating", &[]),
    ],
    ..TableDef::new("ASF::ContentDescr")
};

/// Note: Many of these tags are similar to those in Image::ExifTool::Microsoft::Xtra and
/// Image::ExifTool::WTV::Metadata (tags in this table may have a leading "WM/" removed)
pub static EXTENDED_DESCR: TableDef = TableDef {
    groups: ["", "", "Video"],
    process: Some(process_extended_content_description),
    tags: &[
        key("ASFLeakyBucketPairs", "", &[Binary]),
        key("ASFPacketCount", "", &[]),
        key("ASFSecurityObjectsSize", "", &[]),
        key("AlbumArtist", "", &[]),
        key("AlbumCoverURL", "", &[]),
        key("AlbumTitle", "", &[]),
        key("AspectRatioX", "", &[]),
        key("AspectRatioY", "", &[]),
        key("AudioFileURL", "", &[]),
        key("AudioSourceURL", "", &[]),
        key("Author", "", &[Group2("Author")]),
        key("AuthorURL", "", &[Group2("Author")]),
        key("AverageLevel", "", &[]),
        key("BannerImageData", "", &[]),
        key("BannerImageType", "", &[]),
        key("BannerImageURL", "", &[]),
        key("BeatsPerMinute", "", &[]),
        key("Bitrate", "", &[PrintConv(|v, _| bitrate(v))]),
        key("Broadcast", "", &[]),
        key("BufferAverage", "", &[]),
        key("Can_Skip_Backward", "", &[]),
        key("Can_Skip_Forward", "", &[]),
        key("Category", "", &[]),
        key("Codec", "", &[]),
        key("Composer", "", &[]),
        key("Conductor", "", &[]),
        key("ContainerFormat", "", &[]),
        key("ContentDistributor", "", &[]),
        key("ContentGroupDescription", "", &[]),
        key("Copyright", "", &[Group2("Author")]),
        key("CopyrightURL", "", &[Group2("Author")]),
        key("CurrentBitrate", "", &[PrintConv(|v, _| bitrate(v))]),
        key("DRM", "", &[]),
        key("DRM_ContentID", "", &[]),
        key("DRM_DRMHeader", "", &[]),
        key("DRM_DRMHeader_ContentDistributor", "", &[]),
        key("DRM_DRMHeader_ContentID", "", &[]),
        key("DRM_DRMHeader_IndividualizedVersion", "", &[]),
        key("DRM_DRMHeader_KeyID", "", &[]),
        key("DRM_DRMHeader_LicenseAcqURL", "", &[]),
        key("DRM_DRMHeader_SubscriptionContentID", "", &[]),
        key("DRM_IndividualizedVersion", "", &[]),
        key("DRM_KeyID", "", &[]),
        key("DRM_LASignatureCert", "", &[]),
        key("DRM_LASignatureLicSrvCert", "", &[]),
        key("DRM_LASignaturePrivKey", "", &[]),
        key("DRM_LASignatureRootCert", "", &[]),
        key("DRM_LicenseAcqURL", "", &[]),
        key("DRM_V1LicenseAcqURL", "", &[]),
        key("DVDID", "", &[]),
        key("Description", "", &[]),
        key("Director", "", &[]),
        key("Duration", "", &[PrintConv(|v, _| duration(v))]),
        key("EncodedBy", "", &[]),
        key("EncodingSettings", "", &[]),
        key("EncodingTime", "", &[Group2("Time"), PrintConv(print_date)]),
        key("FileSize", "", &[]),
        key("Genre", "", &[]),
        key("GenreID", "", &[]),
        key("HasArbitraryDataStream", "", &[]),
        key("HasAttachedImages", "", &[]),
        key("HasAudio", "", &[]),
        key("HasFileTransferStream", "", &[]),
        key("HasImage", "", &[]),
        key("HasScript", "", &[]),
        key("HasVideo", "", &[]),
        key("ISRC", "", &[]),
        key("InitialKey", "", &[]),
        key("IsVBR", "", &[]),
        key("Is_Protected", "", &[]),
        key("Is_Trusted", "", &[]),
        key("Language", "", &[]),
        key("Lyrics", "", &[]),
        key("Lyrics_Synchronised", "", &[]),
        key("MCDI", "", &[]),
        key("MediaClassPrimaryID", "", &[ValueConv(|v, _| guid(v))]),
        key("MediaClassSecondaryID", "", &[ValueConv(|v, _| guid(v))]),
        key("MediaCredits", "", &[]),
        key("MediaIsDelay", "", &[]),
        key("MediaIsFinale", "", &[]),
        key("MediaIsLive", "", &[]),
        key("MediaIsPremiere", "", &[]),
        key("MediaIsRepeat", "", &[]),
        key("MediaIsSAP", "", &[]),
        key("MediaIsStereo", "", &[]),
        key("MediaIsSubtitled", "", &[]),
        key("MediaIsTape", "", &[]),
        key("MediaNetworkAffiliation", "", &[]),
        key("MediaOriginalBroadcastDateTime", "", &[
            Group2("Time"),
            ValueConv(|v, _| v.tr("-T", ": ", "")),
            PrintConv(print_date),
        ]),
        key("MediaOriginalChannel", "", &[]),
        key("MediaStationCallSign", "", &[]),
        key("MediaStationName", "", &[]),
        key("ModifiedBy", "", &[]),
        key("Mood", "", &[]),
        key("NSC_Address", "", &[]),
        key("NSC_Description", "", &[]),
        key("NSC_Email", "", &[]),
        key("NSC_Name", "", &[]),
        key("NSC_Phone", "", &[]),
        key("NumberOfFrames", "", &[]),
        key("OptimalBitrate", "", &[PrintConv(|v, _| bitrate(v))]),
        key("OriginalAlbumTitle", "", &[]),
        key("OriginalArtist", "", &[]),
        key("OriginalFilename", "OriginalFileName", &[]),
        key("OriginalLyricist", "", &[]),
        key("OriginalReleaseTime", "", &[
            Group2("Time"),
            ValueConv(|v, _| v.tr("-T", ": ", "")),
            PrintConv(print_date),
        ]),
        key("OriginalReleaseYear", "", &[Group2("Time")]),
        key("ParentalRating", "", &[]),
        key("ParentalRatingReason", "", &[]),
        key("PartOfSet", "", &[]),
        key("PeakBitrate", "", &[PrintConv(|v, _| bitrate(v))]),
        key("PeakValue", "", &[]),
        key("Period", "", &[]),
        key("Picture", "", &[SubTable(&PICTURE)]),
        key("PlaylistDelay", "", &[]),
        key("Producer", "", &[]),
        key("PromotionURL", "", &[]),
        key("ProtectionType", "", &[]),
        key("Provider", "", &[]),
        key("ProviderCopyright", "", &[]),
        key("ProviderRating", "", &[]),
        key("ProviderStyle", "", &[]),
        key("Publisher", "", &[]),
        key("RadioStationName", "", &[]),
        key("RadioStationOwner", "", &[]),
        key("Rating", "", &[]),
        key("Seekable", "", &[]),
        key("SharedUserRating", "", &[]),
        key("Signature_Name", "", &[]),
        key("StreamTypeInfo", "", &[]),
        key("Stridable", "", &[]),
        key("SubTitle", "Subtitle", &[]),
        key("SubTitleDescription", "SubtitleDescription", &[]),
        key("SubscriptionContentID", "", &[]),
        key("Text", "", &[]),
        key("Title", "", &[]),
        key("ToolName", "", &[]),
        key("ToolVersion", "", &[]),
        key("Track", "", &[]),
        key("TrackNumber", "", &[]),
        key("UniqueFileIdentifier", "", &[]),
        key("UserWebURL", "", &[]),
        key("VBRPeak", "", &[]),
        key("VideoClosedCaptioning", "", &[]),
        key("VideoFrameRate", "", &[]),
        key("VideoHeight", "", &[]),
        key("VideoWidth", "", &[]),
        key("WMADRCAverageReference", "", &[]),
        key("WMADRCAverageTarget", "", &[]),
        key("WMADRCPeakReference", "", &[]),
        key("WMADRCPeakTarget", "", &[]),
        key("WMCollectionGroupID", "", &[]),
        key("WMCollectionID", "", &[]),
        key("WMContentID", "", &[]),
        key("Writer", "", &[Group2("Author")]),
        key("Year", "", &[Group2("Time")]),
    ],
    ..TableDef::new("ASF::ExtendedDescr")
};

pub static FILE_PROPERTIES: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(0, "FileID", &[Format("binary[16]"), ValueConv(|v, _| guid(v))]),
        tag(16, "FileLength", &[Format("int64u")]),
        tag(24, "CreationDate", &[
            Group2("Time"),
            Format("int64u"),
            ValueConv(|v, _| {
                let t = v / 1e7 - ((1970 - 1601) * 365 + 89) * 24 * 3600;
                cat![unix_time(t, false), "Z"]
            }),
            PrintConv(print_date),
        ]),
        tag(32, "DataPackets", &[Format("int64u")]),
        tag(40, "Duration", &[
            Priority(0),
            Format("int64u"),
            ValueConv(|v, _| v / 1e7),
            PrintConv(|v, _| duration(v)),
        ]),
        tag(48, "SendDuration", &[Format("int64u"), ValueConv(|v, _| v / 1e7), PrintConv(|v, _| duration(v))]),
        tag(56, "Preroll", &[Format("int64u")]),
        tag(64, "Flags", &[Format("int32u")]),
        tag(68, "MinPacketSize", &[Format("int32u")]),
        tag(72, "MaxPacketSize", &[Format("int32u")]),
        tag(76, "MaxBitrate", &[Format("int32u"), PrintConv(|v, _| bitrate(v))]),
    ],
    ..TableDef::binary("ASF::FileProperties")
};

/// ASF header objects.
pub static HEADER: TableDef = TableDef {
    process: Some(process_asf),
    tags: &[
        key("1806D474-CADF-4509-A4BA-9AABCB96AAE8", "Padding", &[]),
        key("1EFB1A30-0B62-11D0-A39B-00A0C90348F6", "ScriptCommand", &[]),
        key("2211B3FA-BD23-11D2-B4B7-00A0C955FC6E", "ContentBranding", &[SubTable(&CONTENT_BRANDING)]),
        key("2211B3FB-BD23-11D2-B4B7-00A0C955FC6E", "ContentEncryption", &[]),
        key("2211B3FC-BD23-11D2-B4B7-00A0C955FC6E", "DigitalSignature", &[]),
        key("298AE614-2622-4C17-B935-DAE07EE9289C", "ExtendedContentEncryption", &[]),
        key("5FBF03B5-A92E-11CF-8EE3-00C00C205365", "HeaderExtension", &[SubDirectory(&SubDir {
            more: &[("Size", Data::Int(22))],
            ..SubDir::of(&HEADER_EXTENSION)
        })]),
        key("75B22633-668E-11CF-A6D9-00AA0062CE6C", "ContentDescription", &[SubTable(&CONTENT_DESCR)]),
        key("75B22635-668E-11CF-A6D9-00AA0062CE6C", "ErrorCorrection", &[]),
        key("7BF875CE-468D-11D1-8D82-006097C9A2B2", "StreamBitrateProps", &[]),
        key("86D15240-311D-11D0-A3A4-00A0C90348F6", "CodecList", &[SubTable(&CODEC_LIST)]),
        key("8CABDCA1-A947-11CF-8EE4-00C00C205365", "FileProperties", &[SubTable(&FILE_PROPERTIES)]),
        key("B7DC0791-A9B7-11CF-8EE6-00C00C205365", "StreamProperties", &[SubTable(&STREAM_PROPERTIES)]),
        key("D2D0A440-E307-11D2-97F0-00A0C95EA850", "ExtendedContentDescr", &[SubTable(&EXTENDED_DESCR)]),
        key("D6E229DC-35DA-11D1-9034-00A0C90349BE", "BitrateMutualExclusion", &[]),
        key("F487CD01-A951-11CF-8EE6-00C00C205365", "Marker", &[]),
    ],
    ..TableDef::new("ASF::Header")
};

pub static HEADER_EXTENSION: TableDef = TableDef {
    process: Some(process_asf),
    tags: &[
        key("14E6A5CB-C672-4332-8399-A96952065B5A", "ExtendedStreamProps", &[]),
        key("43058533-6981-49E6-9B74-AD12CB86D58C", "AdvancedContentEncryption", &[]),
        key("44231C94-9498-49D1-A141-1D134E457054", "MetadataLibrary", &[SubDirectory(&SubDir {
            process: Some(process_metadata),
            ..SubDir::of(&EXTENDED_DESCR)
        })]),
        key("6B203BAD-3F11-48E4-ACA8-D7613DE2CFA7", "TimecodeIndexParms", &[]),
        key("75B22630-668E-11CF-A6D9-00AA0062CE6C", "Compatibility", &[]),
        key("7C4346A9-EFE0-4BFC-B229-393EDE415C85", "LanguageList", &[]),
        key("A08649CF-4775-4670-8A16-6E35357566CD", "AdvancedMutualExcl", &[]),
        key("A69609E6-517B-11D2-B6AF-00C04FD908E9", "BandwidthSharing", &[]),
        key("ABD3D211-A9BA-11cf-8EE6-00C00C205365", "Reserved1", &[]),
        key("C5F8CBEA-5BAF-4877-8467-AA8C44FA4CCA", "Metadata", &[SubDirectory(&SubDir {
            process: Some(process_metadata),
            ..SubDir::of(&EXTENDED_DESCR)
        })]),
        key("D1465A40-5A79-4338-B71B-E36B8FD6C249", "GroupMutualExclusion", &[]),
        key("D4FED15B-88D3-454F-81F0-ED5C45999E24", "StreamPrioritization", &[]),
        key("D6E229DF-35DA-11D1-9034-00A0C90349BE", "IndexParameters", &[]),
    ],
    ..TableDef::new("ASF::HeaderExtension")
};

/// ASF top level objects.
pub static MAIN: TableDef = TableDef {
    process: Some(process_asf),
    tags: &[
        key("33000890-E5B1-11CF-89F4-00A0C90349CB", "SimpleIndex", &[]),
        key("3CB73FD0-0C4A-4803-953D-EDF7B6228F0C", "TimecodeIndex", &[]),
        key("75B22630-668E-11CF-A6D9-00AA0062CE6C", "Header", &[SubDirectory(&SubDir {
            more: &[("Size", Data::Int(6))],
            ..SubDir::of(&HEADER)
        })]),
        key("75B22636-668E-11CF-A6D9-00AA0062CE6C", "Data", &[]),
        key("BE7ACFCB-97A9-42E8-9C71-999491E3AFAC", "XMP", &[SubTable(&xmp::MAIN)]),
        key("D6E229D3-35DA-11D1-9034-00A0C90349BE", "Index", &[]),
        key("FEB103F8-12AD-4C64-840F-2A1D2F7AD48C", "MediaIndex", &[]),
    ],
    ..TableDef::new("ASF::Main")
};

pub static PICTURE: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_picture),
    tags: &[
        tag(0x0000, "PictureType", &[PrintMap(&[
            (0, "Other"),
            (1, "32x32 PNG Icon"),
            (2, "Other Icon"),
            (3, "Front Cover"),
            (4, "Back Cover"),
            (5, "Leaflet"),
            (6, "Media"),
            (7, "Lead Artist"),
            (8, "Artist"),
            (9, "Conductor"),
            (10, "Band"),
            (11, "Composer"),
            (12, "Lyricist"),
            (13, "Recording Studio or Location"),
            (14, "Recording Session"),
            (15, "Performance"),
            (16, "Capture from Movie or Video"),
            (17, "Bright(ly) Colored Fish"),
            (18, "Illustration"),
            (19, "Band Logo"),
            (20, "Publisher Logo"),
        ])]),
        tag(0x0001, "PictureMIMEType", &[]),
        tag(0x0002, "PictureDescription", &[]),
        tag(0x0003, "Picture", &[Group2("Preview"), Binary]),
    ],
    ..TableDef::new("ASF::Picture")
};

/// GUID definitions.
pub static ERROR_CORRECTION: TextNames = &[
    ("20FB5700-5B55-11CF-A8FD-00805F5C442B", "No Error Correction"),
    ("BFC3CD50-618F-11CF-8BB2-00AA00B4E220", "Audio Spread"),
];

pub static STREAM_PROPERTIES: TableDef = TableDef {
    groups: ["", "", "Video"],
    tags: &[
        tag(0, "StreamType", &[
            Format("binary[16]"),
            RawConv(stream_type),
            ValueConv(|v, _| guid(v)),
            PrintText(STREAM_TYPE),
        ]),
        tag(16, "ErrorCorrectionType", &[
            Format("binary[16]"),
            ValueConv(|v, _| guid(v)),
            PrintText(ERROR_CORRECTION),
        ]),
        tag(32, "TimeOffset", &[Format("int64u"), ValueConv(|v, _| v / 1e7), PrintConv(|v, _| cat![v, " s"])]),
        tag(48, "StreamNumber", &[
            Format("int16u"),
            PrintConv(|v, _| cat![v & 0x7f, if (v & 0x8000).truthy() { " (encrypted)" } else { "" }]),
        ]),
        choice(id(54), &[
            info("AudioCodecID", &[
                Condition(|cx| cx.get("ASF_STREAM_TYPE") == "Audio"),
                Format("int16u"),
                PrintHex,
                PrintMap(riff::AUDIO_ENCODING),
            ]),
            info("ImageWidth", &[
                Condition(|cx| re!("^(Video|JFIF|Degradable JPEG)$").is_match(cx.get("ASF_STREAM_TYPE"))),
                Format("int32u"),
            ]),
        ]),
        tag(56, "AudioChannels", &[Condition(|cx| cx.get("ASF_STREAM_TYPE") == "Audio"), Format("int16u")]),
        choice(id(58), &[
            info("AudioSampleRate", &[Condition(|cx| cx.get("ASF_STREAM_TYPE") == "Audio"), Format("int32u")]),
            info("ImageHeight", &[
                Condition(|cx| re!("^(Video|JFIF|Degradable JPEG)$").is_match(cx.get("ASF_STREAM_TYPE"))),
                Format("int32u"),
            ]),
        ]),
    ],
    ..TableDef::binary("ASF::StreamProperties")
};

/// Other tags depend on the type.
fn stream_type(v: &Value, cx: &mut Cx<'_>) -> Value {
    cx.set("ASF_STREAM_TYPE", STREAM_TYPE.look_up(guid(v)).unwrap_or_default());
    v.clone()
}
