// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Apple PLIST information.

use super::print_date;
use super::def::{key, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::gps::{to_dms, DmsFormat};
use crate::formats::plist::process_plist;
use crate::value::*;

/// Recognize different types of PLIST files based on certain tags.
pub static PLIST_TYPE: TextNames = &[("adjustmentBaseVersion", "AAE")];

/// PLIST tags (generated on-the-fly for most tags)
pub static MAIN: TableDef = TableDef {
    groups: ["PLIST", "XML", "Document"],
    process: Some(process_plist),
    tags: &[
        key("FrameworkVersions/CMCaptureCore", "CMCaptureCoreVersion", &[]),
        key("FrameworkVersions/CoreMedia", "CoreMediaVersion", &[]),
        key("FrameworkVersions/CoreMotion", "CoreMotionVersion", &[]),
        key("FrameworkVersions/H16ISPServices", "H16ISPServicesVersion", &[]),
        key("LivePhotoMetadataSetupDataVersion", "", &[]),
        key("MetaDataList//DateTimeOriginal", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| {
                if let Some(v) = float(v) { unix_time((v - 25569) * 24 * 3600, false) } else { v.clone() }
            }),
            PrintConv(print_date),
        ]),
        key("MetaDataList//Duration", "Duration", &[Group2("Video"), PrintConv(|v, _| duration(v))]),
        key("MetaDataList//Geolocation/Latitude", "GPSLatitude", &[
            Group2("Location"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("MetaDataList//Geolocation/Longitude", "GPSLongitude", &[
            Group2("Location"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("MetaDataList//Geolocation/MapDatum", "GPSMapDatum", &[Group2("Location")]),
        key("SystemVersion/ProductBuildVersion", "ProductBuildVersion", &[]),
        key("SystemVersion/ProductName", "ProductName", &[]),
        key("SystemVersion/ProductVersion", "ProductVersion", &[]),
        key("XMLFileType", "", &[RawConv(|v, cx| {
            if v == "ModdXML" && cx.get("FILE_TYPE") == "XMP" {
                cx.override_file_type("MODD", None, None);
            }
            v.clone()
        })]),
        key("adjustmentData", "AdjustmentData", &[SubTable(&MAIN), CompressedPlist]),
        key("cast//name", "Cast", &[IsList]),
        key("codirectors//name", "Codirectors", &[IsList]),
        key("directors//name", "Directors", &[IsList]),
        key("producers//name", "Producers", &[IsList]),
        key("screenwriters//name", "Screenwriters", &[IsList]),
        key("slowMotion/rate", "SlowMotionRate", &[]),
        key("slowMotion/regions", "SlowMotionRegions", &[]),
        key("slowMotion/regions/timeRange/duration/epoch", "SlowMotionRegionsDurationEpoch", &[]),
        key(
            "slowMotion/regions/timeRange/duration/flags",
            "SlowMotionRegionsDurationFlags",
            &[PrintBits(&[
                (0, "Valid"),
                (1, "Has been rounded"),
                (2, "Positive infinity"),
                (3, "Negative infinity"),
                (4, "Indefinite"),
            ])],
        ),
        key("slowMotion/regions/timeRange/duration/timescale", "SlowMotionRegionsDurationTimeScale", &[]),
        key("slowMotion/regions/timeRange/duration/value", "SlowMotionRegionsDurationValue", &[]),
        key("slowMotion/regions/timeRange/start/epoch", "SlowMotionRegionsStartTimeEpoch", &[]),
        key(
            "slowMotion/regions/timeRange/start/flags",
            "SlowMotionRegionsStartTimeFlags",
            &[PrintBits(&[
                (0, "Valid"),
                (1, "Has been rounded"),
                (2, "Positive infinity"),
                (3, "Negative infinity"),
                (4, "Indefinite"),
            ])],
        ),
        key("slowMotion/regions/timeRange/start/timescale", "SlowMotionRegionsStartTimeScale", &[]),
        key("slowMotion/regions/timeRange/start/value", "SlowMotionRegionsStartTimeValue", &[]),
        key("studio//name", "Studio", &[IsList]),
    ],
    ..TableDef::new("PLIST::Main")
};
