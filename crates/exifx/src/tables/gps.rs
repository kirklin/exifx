// SPDX-License-Identifier: GPL-3.0-or-later
//! EXIF GPS meta information tags.

use super::{print_date, Cx};
use super::def::{key, tag, Data, Lookup, TableDef};
use super::def::Attr::*;
use crate::formats::exif::{encode_exif_text, exif_date};
use crate::formats::gps::{convert_time_stamp, print_time_stamp, to_degrees, to_dms, Coord, DmsFormat};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Composite GPS tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Location"],
    tags: &[
        key("GPSAltitude", "", &[
            Desire(&[
                (0, "GPS:GPSAltitude"),
                (1, "GPS:GPSAltitudeRef"),
                (2, "XMP:GPSAltitude"),
                (3, "XMP:GPSAltitudeRef"),
            ]),
            Set("SubDoc", Data::Items(&[Data::Int(1), Data::Int(3)])),
            RawConv(|v, cx| when(cx.val[1].is_defined() || cx.val[3].is_defined(), v)),
            ValueConv(|_, cx| {
                // (the tags of XMP are used if there are none of EXIF)
                for i in [0, 2] {
                    if let Some(meters) = cx.val[i].clone().defined().and_then(|m| float(&m))
                        && cx.val[i + 1].is_defined()
                    {
                        return if cx.val[i + 1].truthy() { -abs(meters) } else { meters };
                    }
                }
                Undef
            }),
            PrintConv(altitude),
        ]),
        key("GPSDateTime", "", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Require(&[(0, "GPS:GPSDateStamp"), (1, "GPS:GPSTimeStamp")]),
            SubDoc,
            ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1], "Z"]),
            PrintConv(print_date),
        ]),
        key("GPSDestLatitude", "", &[
            Require(&[(0, "GPS:GPSDestLatitude"), (1, "GPS:GPSDestLatitudeRef")]),
            ValueConv(|_, cx| if re!("(?i)^S").is_match(&cx.val[1]) { -&cx.val[0] } else { cx.val[0].clone() }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
        ]),
        key("GPSDestLongitude", "", &[
            Require(&[(0, "GPS:GPSDestLongitude"), (1, "GPS:GPSDestLongitudeRef")]),
            SubDoc,
            ValueConv(|_, cx| if re!("(?i)^W").is_match(&cx.val[1]) { -&cx.val[0] } else { cx.val[0].clone() }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
        ]),
        key("GPSLatitude", "", &[
            Avoid,
            Priority(1),
            Require(&[(0, "GPS:GPSLatitude"), (1, "GPS:GPSLatitudeRef")]),
            IsWritable,
            SubDoc,
            WriteAlso(&[
                ("GPS:GPSLatitude", |v, _| v.clone()),
                ("GPS:GPSLatitudeRef", |v, _| Value::from(if v.is_defined() && v < 0 { "S" } else { "N" })),
            ]),
            ValueConv(|_, cx| if re!("(?i)^S").is_match(&cx.val[1]) { -&cx.val[0] } else { cx.val[0].clone() }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("GPSLongitude", "", &[
            Avoid,
            Priority(1),
            Require(&[(0, "GPS:GPSLongitude"), (1, "GPS:GPSLongitudeRef")]),
            IsWritable,
            SubDoc,
            WriteAlso(&[
                ("GPS:GPSLongitude", |v, _| v.clone()),
                ("GPS:GPSLongitudeRef", |v, _| Value::from(if v.is_defined() && v < 0 { "W" } else { "E" })),
            ]),
            ValueConv(|_, cx| if re!("(?i)^W").is_match(&cx.val[1]) { -&cx.val[0] } else { cx.val[0].clone() }),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
    ],
    ..TableDef::new("GPS::Composite")
};

pub static PRINT_CONV_LAT_REF: Lookup = Lookup {
    texts: &[("N", "North"), ("S", "South")],
    other: Some(latitude_ref),
    ..Lookup::EMPTY
};

pub static PRINT_CONV_LON_REF: Lookup = Lookup {
    texts: &[("E", "East"), ("W", "West")],
    other: Some(longitude_ref),
    ..Lookup::EMPTY
};

pub static MAIN: TableDef = TableDef {
    groups: ["EXIF", "GPS", "Location"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    write_group: "GPS",
    tags: &[
        tag(0x0000, "GPSVersionID", &[
            Count(4),
            Writable("int8u"),
            Mandatory,
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0x0001, "GPSLatitudeRef", &[Count(2), Writable("string"), PrintLookup(&PRINT_CONV_LAT_REF)]),
        tag(0x0002, "GPSLatitude", &[
            Count(3),
            Writable("rational64u"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Plain, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), false, Some(Coord::Lat))),
        ]),
        tag(0x0003, "GPSLongitudeRef", &[Count(2), Writable("string"), PrintLookup(&PRINT_CONV_LON_REF)]),
        tag(0x0004, "GPSLongitude", &[
            Count(3),
            Writable("rational64u"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Plain, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), false, Some(Coord::Lon))),
        ]),
        tag(0x0005, "GPSAltitudeRef", &[
            Writable("int8u"),
            PrintLookup(&Lookup {
                numbers: &[
                    (0, "Above Sea Level"),
                    (1, "Below Sea Level"),
                    (2, "Positive Sea Level (sea-level ref)"),
                    (3, "Negative Sea Level (sea-level ref)"),
                ],
                other: Some(altitude_ref),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x0006, "GPSAltitude", &[
            Writable("rational64u"),
            ValueConvInv(|v, _| re!(r"(\d+(?:\.\d*)?|\.\d+)").find(v, 1)),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        tag(0x0007, "GPSTimeStamp", &[
            Group2("Time"),
            Count(3),
            Writable("rational64u"),
            Shift("Time"),
            ValueConv(|v, _| convert_time_stamp(v).into()),
            ValueConvInv(|v, _| v.tr(":", " ", "")),
            PrintConv(|v, _| print_time_stamp(&v.to_str()).into()),
            PrintConvInv(time_stamp_inv),
        ]),
        tag(0x0008, "GPSSatellites", &[Writable("string")]),
        tag(0x0009, "GPSStatus", &[
            Count(2),
            Writable("string"),
            PrintText(&[("A", "Measurement Active"), ("V", "Measurement Void")]),
        ]),
        tag(0x000a, "GPSMeasureMode", &[
            Count(2),
            Writable("string"),
            PrintMap(&[(2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")]),
        ]),
        tag(0x000b, "GPSDOP", &[Description("GPS Dilution Of Precision"), Writable("rational64u")]),
        tag(0x000c, "GPSSpeedRef", &[
            Count(2),
            Writable("string"),
            PrintText(&[("K", "km/h"), ("M", "mph"), ("N", "knots")]),
        ]),
        tag(0x000d, "GPSSpeed", &[Writable("rational64u")]),
        tag(0x000e, "GPSTrackRef", &[
            Count(2),
            Writable("string"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(0x000f, "GPSTrack", &[Writable("rational64u")]),
        tag(0x0010, "GPSImgDirectionRef", &[
            Count(2),
            Writable("string"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(0x0011, "GPSImgDirection", &[Writable("rational64u")]),
        tag(0x0012, "GPSMapDatum", &[Writable("string")]),
        tag(0x0013, "GPSDestLatitudeRef", &[Count(2), Writable("string"), PrintLookup(&PRINT_CONV_LAT_REF)]),
        tag(0x0014, "GPSDestLatitude", &[
            Count(3),
            Writable("rational64u"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Plain, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), false, Some(Coord::Lat))),
        ]),
        tag(0x0015, "GPSDestLongitudeRef", &[Count(2), Writable("string"), PrintLookup(&PRINT_CONV_LON_REF)]),
        tag(0x0016, "GPSDestLongitude", &[
            Count(3),
            Writable("rational64u"),
            ValueConv(|v, _| to_degrees(&v.to_str(), false, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Plain, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, None)),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), false, Some(Coord::Lon))),
        ]),
        tag(0x0017, "GPSDestBearingRef", &[
            Count(2),
            Writable("string"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        tag(0x0018, "GPSDestBearing", &[Writable("rational64u")]),
        tag(0x0019, "GPSDestDistanceRef", &[
            Count(2),
            Writable("string"),
            PrintText(&[("K", "Kilometers"), ("M", "Miles"), ("N", "Nautical Miles")]),
        ]),
        tag(0x001a, "GPSDestDistance", &[Writable("rational64u")]),
        tag(0x001b, "GPSProcessingMethod", &[
            Writable("undef"),
            RawConv(|v, cx| cx.exif_text(v, true)),
            RawConvInv(|v, cx| encode_exif_text(cx, &v.to_str()).into()),
        ]),
        tag(0x001c, "GPSAreaInformation", &[
            Writable("undef"),
            RawConv(|v, cx| cx.exif_text(v, true)),
            RawConvInv(|v, cx| encode_exif_text(cx, &v.to_str()).into()),
        ]),
        tag(0x001d, "GPSDateStamp", &[
            Group2("Time"),
            Format("undef"),
            Count(11),
            Writable("string"),
            Shift("Time"),
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| v.clone()),
            PrintConvInv(date_stamp_inv),
        ]),
        tag(0x001e, "GPSDifferential", &[
            Writable("int16u"),
            PrintMap(&[(0, "No Correction"), (1, "Differential Corrected")]),
        ]),
        tag(0x001f, "GPSHPositioningError", &[
            Description("GPS Horizontal Positioning Error"),
            Writable("rational64u"),
            PrintConv(|v, _| cat![v, " m"]),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
    ],
    ..TableDef::new("GPS::Main")
};

/// The altitude with the text of the tag that says what it is relative to.
fn altitude(v: &Value, cx: &mut Cx<'_>) -> Value {
    for i in [0, 2] {
        let reference = cx.prt.item(i + 1);
        if let Some(meters) = cx.val.item(i).clone().defined().and_then(|m| float(&m))
            && reference.is_defined()
            && reference.contains("Sea")
        {
            return cat![int(meters * 10) / 10, " m ", reference];
        }
    }
    let meters = int(v * 10) / 10;
    match re!("^-").changed(&meters, "") {
        Some(depth) => cat![depth, " m Below Sea Level"],
        None => cat![meters, " m Above Sea Level"],
    }
}

/// "S" for a southern latitude, which may be given as "51 deg 30' S", "south" or -51.5
fn latitude_ref(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if !inverse {
        return Undef;
    }
    if let Some(c) = re!(r"(?i)(^|[^A-Z])([NS])(orth|outh)?\b").captures(v) {
        return c[2].uc();
    }
    let sign = re!(r"([-+]?)\d+").captures(v);
    sign.map(|c| if c[1] == "-" { "S" } else { "N" }).into()
}

/// "W" for a western longitude
fn longitude_ref(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if !inverse {
        return Undef;
    }
    if let Some(c) = re!(r"(?i)(^|[^A-Z])([EW])(ast|est)?\b").captures(v) {
        return c[2].uc();
    }
    let sign = re!(r"([-+]?)\d+").captures(v);
    sign.map(|c| if c[1] == "-" { "W" } else { "E" }).into()
}

/// Below sea level (1) if the altitude is given instead, and has a negative sign.
pub fn altitude_ref(v: &Value, inverse: bool, _: &Lookup) -> Value {
    let sign = re!("^([-+0-9])").captures(v).filter(|_| inverse);
    sign.map(|c| i64::from(c[1] == "-")).into()
}

/// The time in UTC for a text such as "2010:09:08 12:34:56+01:00" or "12:34:56"
fn time_stamp_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let mut time = if v.lc() == "now" { cx.time_now(true).into() } else { v.clone() };
    let zone = re!(r"(?i)([-+])(\d{1,2}):?(\d{2})\s*(DST)?$").captures(&time);
    if let Some(c) = &zone {
        time = time.substr(0, (time.len() - c[0].len()) as i64);
    }
    // (a point is allowed as well: "10.30.00")
    let with_date = re!(concat!(
        r"^[^\d]*\d{4}[^\d]*\d{1,2}[^\d]*\d{1,2}[^\d]*(\d{1,2})[^\d]*(\d{2})[^\d]*",
        r"(\d{2}(?:\.\d+)?)[^\d]*$"
    ));
    let mut parts = with_date.groups(&time);
    if parts.is_empty() {
        parts = re!(r"^[^\d]*(\d{1,2})[^\d]*(\d{2})[^\d]*(\d{2}(?:\.\d+)?)[^\d]*$").groups(&time);
    }
    if parts.is_empty() {
        warn("Invalid time (use HH:MM:SS[.ss][+/-HH:MM|Z])");
        return Undef;
    }
    if let Some(c) = zone {
        let sign = if c[1] == "-" { 1 } else { -1 };
        let minutes = (&parts[1] + &c[3] * sign).to_int();
        parts[1] = minutes.rem_euclid(60).into();
        parts[0] = (&parts[0] + &c[2] * sign + minutes.div_euclid(60) + 24) % 24;
    }
    parts.join(":")
}

/// The date in UTC for a date and time
fn date_stamp_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let mut date = if v.lc() == "now" { cx.time_now(true).into() } else { v.clone() };
    if re!("[-+]").is_match(&date) {
        let time = get_unix_time(&date, true);
        if time.truthy() {
            date = unix_time(time, false);
        }
    }
    let parts = re!(r"(\d{4}).*?(\d{2}).*?(\d{2})").groups(&date);
    unless(parts.is_empty(), parts.join(":"))
}
