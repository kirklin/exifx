// SPDX-License-Identifier: GPL-3.0-or-later
//! Read WTV meta information.

use super::{print_date, Cx};
use super::def::{key, Data, Names, TableDef};
use super::def::Attr::*;
use crate::formats::wtv::process_metadata;
use crate::value::*;

/// WTV chunks.
pub static MAIN: TableDef = TableDef {
    groups: ["WTV", "WTV", "Video"],
    tags: &[key("table.0.entries.legacy_attrib", "Metdata", &[SubTable(&METADATA)])],
    ..TableDef::new("WTV::Main")
};

pub static BOOL: Names = &[(0, "No"), (1, "Yes")];

/// Note: Many of these tags are similar to those found in Image::ExifTool::Microsoft::Xtra and
/// Image::ExifTool::ASF::ExtendedDescr.
pub static METADATA: TableDef = TableDef {
    groups: ["WTV", "WTV", "Video"],
    process: Some(process_metadata),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Duration", "Duration", &[ValueConv(|v, _| v / 1e7), PrintConv(|v, _| duration(v))]),
        key("Title", "", &[]),
        key("WM/Genre", "Genre", &[]),
        key("WM/Language", "Language", &[]),
        key("WM/MediaClassPrimaryID", "MediaClassPrimaryID", &[]),
        key("WM/MediaClassSecondaryID", "MediaClassSecondaryID", &[]),
        key("WM/MediaCredits", "MediaCredits", &[]),
        key("WM/MediaIsDelay", "MediaIsDelay", &[PrintMap(BOOL)]),
        key("WM/MediaIsFinale", "MediaIsFinale", &[PrintMap(BOOL)]),
        key("WM/MediaIsLive", "MediaIsLive", &[PrintMap(BOOL)]),
        key("WM/MediaIsMovie", "MediaIsMovie", &[PrintMap(BOOL)]),
        key("WM/MediaIsPremiere", "MediaIsPremiere", &[PrintMap(BOOL)]),
        key("WM/MediaIsRepeat", "MediaIsRepeat", &[PrintMap(BOOL)]),
        key("WM/MediaIsSAP", "MediaIsSAP", &[PrintMap(BOOL)]),
        key("WM/MediaIsSport", "MediaIsSport", &[PrintMap(BOOL)]),
        key("WM/MediaIsStereo", "MediaIsStereo", &[Group2("Audio"), PrintMap(BOOL)]),
        key("WM/MediaIsSubtitled", "MediaIsSubtitled", &[PrintMap(BOOL)]),
        key("WM/MediaIsTape", "MediaIsTape", &[PrintMap(BOOL)]),
        key("WM/MediaNetworkAffiliation", "MediaNetworkAffiliation", &[]),
        key(
            "WM/MediaOriginalBroadcastDateTime",
            "MediaOriginalBroadcastDateTime",
            &[Group2("Time"), ValueConv(|v, _| v.tr("-T", ": ", "")), PrintConv(print_date)],
        ),
        key("WM/MediaOriginalChannel", "MediaOriginalChannel", &[]),
        key("WM/MediaOriginalChannelSubNumber", "MediaOriginalChannelSubNumber", &[]),
        key("WM/MediaOriginalRunTime", "MediaOriginalRunTime", &[
            ValueConv(|v, _| v / 1e7),
            PrintConv(|v, _| duration(v)),
        ]),
        key("WM/MediaStationCallSign", "MediaStationCallSign", &[]),
        key("WM/MediaStationName", "MediaStationName", &[]),
        key("WM/MediaThumbAspectRatioX", "MediaThumbAspectRatioX", &[]),
        key("WM/MediaThumbAspectRatioY", "MediaThumbAspectRatioY", &[]),
        key("WM/MediaThumbHeight", "MediaThumbHeight", &[]),
        key("WM/MediaThumbRatingAttributes", "MediaThumbRatingAttributes", &[]),
        key("WM/MediaThumbRatingLevel", "MediaThumbRatingLevel", &[]),
        key("WM/MediaThumbRatingSystem", "MediaThumbRatingSystem", &[]),
        key("WM/MediaThumbRet", "MediaThumbRet", &[]),
        key("WM/MediaThumbStride", "MediaThumbStride", &[]),
        key("WM/MediaThumbTimeStamp", "MediaThumbTimeStamp", &[Unknown]),
        key("WM/MediaThumbWidth", "MediaThumbWidth", &[]),
        key("WM/OriginalReleaseTime", "OriginalReleaseTime", &[
            Group2("Time"),
            ValueConv(|v, _| v.tr("-T", ": ", "")),
            PrintConv(print_date),
        ]),
        key("WM/ParentalRating", "ParentalRating", &[]),
        key("WM/ParentalRatingReason", "ParentalRatingReason", &[]),
        key("WM/Provider", "Provider", &[]),
        key("WM/ProviderCopyright", "ProviderCopyright", &[]),
        key("WM/ProviderRating", "ProviderRating", &[]),
        key("WM/SubTitle", "Subtitle", &[]),
        key("WM/SubTitleDescription", "SubtitleDescription", &[]),
        key("WM/VideoClosedCaptioning", "VideoClosedCaptioning", &[PrintMap(BOOL)]),
        key("WM/WMRVATSCContent", "ATSCContent", &[PrintMap(BOOL)]),
        key("WM/WMRVActualSoftPostPadding", "ActualSoftPostPadding", &[]),
        key("WM/WMRVActualSoftPrePadding", "ActualSoftPrePadding", &[]),
        key("WM/WMRVBitrate", "Bitrate", &[Unknown]),
        key("WM/WMRVBrandingImageID", "BrandingImageID", &[]),
        key("WM/WMRVBrandingName", "BrandingName", &[]),
        key("WM/WMRVContentProtected", "ContentProtected", &[PrintMap(BOOL)]),
        key("WM/WMRVContentProtectedPercent", "ContentProtectedPercent", &[]),
        key("WM/WMRVDTVContent", "DTVContent", &[PrintMap(BOOL)]),
        key("WM/WMRVEncodeTime", "EncodeTime", &[
            Group2("Time"),
            ValueConv(encode_time_value),
            PrintConv(print_date),
        ]),
        key("WM/WMRVEndTime", "EndTime", &[
            Group2("Time"),
            ValueConv(encode_time_value),
            PrintConv(print_date),
        ]),
        key("WM/WMRVExpirationDate", "ExpirationDate", &[
            Group2("Time"),
            Unknown,
            ValueConv(encode_time_value),
            PrintConv(print_date),
        ]),
        key("WM/WMRVExpirationSpan", "ExpirationSpan", &[Unknown]),
        key("WM/WMRVHDContent", "HDContent", &[PrintMap(BOOL)]),
        key("WM/WMRVHardPostPadding", "HardPostPadding", &[]),
        key("WM/WMRVHardPrePadding", "HardPrePadding", &[]),
        key("WM/WMRVInBandRatingAttributes", "InBandRatingAttributes", &[]),
        key("WM/WMRVInBandRatingLevel", "InBandRatingLevel", &[]),
        key("WM/WMRVInBandRatingSystem", "InBandRatingSystem", &[]),
        key("WM/WMRVKeepUntil", "KeepUntil", &[]),
        key("WM/WMRVOriginalSoftPostPadding", "OriginalSoftPostPadding", &[]),
        key("WM/WMRVOriginalSoftPrePadding", "OriginalSoftPrePadding", &[]),
        key("WM/WMRVProgramID", "ProgramID", &[]),
        key("WM/WMRVQuality", "Quality", &[]),
        key("WM/WMRVRequestID", "RequestID", &[]),
        key("WM/WMRVScheduleItemID", "ScheduleItemID", &[]),
        key("WM/WMRVSeriesUID", "SeriesUID", &[]),
        key("WM/WMRVServiceID", "ServiceID", &[]),
        key("WM/WMRVWatched", "Watched", &[PrintMap(BOOL)]),
    ],
    ..TableDef::new("WTV::Metadata")
};

fn encode_time_value(v: &Value, _: &mut Cx<'_>) -> Value {
    let t = v / 1e7 - 719162 * 24 * 3600;
    cat![unix_time(t, false), "Z"]
}
