// SPDX-License-Identifier: GPL-3.0-or-later
//! Read OpenEXR meta information.

use super::{exif, print_date, xmp};
use super::def::{key, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::tiff::process_exif;
use crate::formats::exif::print_exposure_time;
use crate::formats::gps::{to_dms, DmsFormat};
use crate::value::*;

/// OpenEXR tags.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("_flags", "Flags", &[PrintBits(&[
            (9, "Tiled"),
            (10, "Long names"),
            (11, "Deep data"),
            (12, "Multipart"),
        ])]),
        key("_ver", "EXRVersion", &[]),
        key("adoptedNeutral", "", &[]),
        key("altitude", "GPSAltitude", &[
            Group2("Location"),
            PrintConv(|v, _| {
                let v = int(v * 10) / 10;
                cat![
                    if let Some(v) = re!("^-").changed(&v, "") { cat![v, " m Below"] } else { cat![v, " m Above"] },
                    " Sea Level",
                ]
            }),
        ]),
        key("aperture", "", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        key("capDate", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            PrintConv(print_date),
        ]),
        key("channels", "", &[]),
        key("chromaticities", "", &[]),
        key("chunkCount", "", &[]),
        key("comments", "", &[]),
        key("compression", "", &[PrintMap(&[
            (0, "None"),
            (1, "RLE"),
            (2, "ZIPS"),
            (3, "ZIP"),
            (4, "PIZ"),
            (5, "PXR24"),
            (6, "B44"),
            (7, "B44A"),
            (8, "DWAA"),
            (9, "DWAB"),
        ])]),
        key("dataWindow", "", &[]),
        key("displayWindow", "", &[]),
        key("envmap", "EnvironmentMap", &[PrintMap(&[(0, "Latitude/Longitude"), (1, "Cube")])]),
        key("exif", "EXIF", &[SubDirectory(&SubDir {
            start: Some(Start::At(4)),
            process: Some(process_exif),
            ..SubDir::of(&exif::MAIN)
        })]),
        key("expTime", "ExposureTime", &[PrintConv(|v, _| print_exposure_time(v))]),
        key("focus", "FocusDistance", &[PrintConv(|v, _| cat![v, " m"])]),
        key("framesPerSecond", "", &[]),
        key("isoSpeed", "ISO", &[]),
        key("keyCode", "", &[]),
        key("latitude", "GPSLatitude", &[
            Group2("Location"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("lineOrder", "", &[PrintMap(&[(0, "Increasing Y"), (1, "Decreasing Y"), (2, "Random Y")])]),
        key("longitude", "GPSLongitude", &[
            Group2("Location"),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("lookModTransform", "", &[]),
        key("multiView", "", &[]),
        key("name", "", &[]),
        key("owner", "", &[Group2("Author")]),
        key("pixelAspectRatio", "", &[]),
        key("preview", "", &[Group2("Preview")]),
        key("renderingTransform", "", &[]),
        key("screenWindowCenter", "", &[]),
        key("screenWindowWidth", "", &[]),
        key("tiles", "", &[]),
        key("timeCode", "", &[]),
        key("type", "", &[]),
        key("utcOffset", "TimeZone", &[Group2("Time"), PrintConv(|v, _| time_zone(v / 60))]),
        key("version", "", &[]),
        key("whiteLuminance", "", &[]),
        key("worldToCamera", "", &[]),
        key("worldToNDC", "", &[]),
        key("wrapmodes", "WrapModes", &[]),
        key("xDensity", "XResolution", &[]),
        key("xmp", "XMP", &[SubTable(&xmp::MAIN)]),
    ],
    ..TableDef::new("OpenEXR::Main")
};
