// SPDX-License-Identifier: GPL-3.0-or-later
//! Additional XMP namespace definitions.

use super::{gps, print_date, xmp};
use super::def::{key, Lookup, Namespace, TableDef};
use super::def::Attr::*;
use crate::formats::gps::{to_degrees, to_dms, Coord, DmsFormat};
use crate::formats::validate::validate_xmp_date;
use crate::value::*;

/// PRISM structure definitions.
pub static PRISM_PUBLICATION_DATE: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[
        key("a-platform", "", &[]),
        key("date", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("prismPublicationDate")
};

pub static SACD_SEE_AREA: TableDef = TableDef {
    namespace: Namespace::New("acdsee-stArea", "http://ns.acdsee.com/sType/Area#"),
    tags: &[
        key("h", "", &[Writable("real")]),
        key("w", "", &[Writable("real")]),
        key("x", "", &[Writable("real")]),
        key("y", "", &[Writable("real")]),
    ],
    ..TableDef::new("ACDSeeArea")
};

/// ACDSee region tags.
pub static SACD_SEE_DIMENSIONS: TableDef = TableDef {
    namespace: Namespace::New("acdsee-stDim", "http://ns.acdsee.com/sType/Dimensions#"),
    tags: &[key("h", "", &[Writable("real")]), key("unit", "", &[]), key("w", "", &[Writable("real")])],
    ..TableDef::new("ACDSeeDimensions")
};

pub static SACD_SEE_REGION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("acdsee-rs"),
    tags: &[
        key("ALGArea", "", &[Struct(&SACD_SEE_AREA)]),
        key("DLYArea", "", &[Struct(&SACD_SEE_AREA)]),
        key("Name", "", &[]),
        key("NameAssignType", "", &[]),
        key("Type", "", &[]),
    ],
    ..TableDef::new("ACDSeeRegion")
};

pub static BOUNDARY_POINT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("rbX", "", &[Writable("real"), FlatName("X")]), key("rbY", "", &[Writable("real"), FlatName("Y")])],
    ..TableDef::new("BoundaryPoint")
};

pub static CV_TERM_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("CvId", "", &[]),
        key("CvTermId", "", &[]),
        key("CvTermName", "", &[Writable("lang-alt")]),
        key("CvTermRefinedAbout", "", &[]),
    ],
    ..TableDef::new("CVTermDetails")
};

/// XmpDM structure definitions.
pub static CUE_POINT_PARAM_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[key("key", "", &[]), key("value", "", &[])],
    ..TableDef::new("CuePointParam")
};

pub static ENTITY_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("Identifier", "", &[List("Bag"), NamespaceOf("xmp")]), key("Name", "", &[Writable("lang-alt")])],
    ..TableDef::new("Entity")
};

pub static ENTITY_WITH_ROLE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("Identifier", "", &[List("Bag"), NamespaceOf("xmp")]),
        key("Name", "", &[Writable("lang-alt")]),
        key("Role", "", &[List("Bag")]),
    ],
    ..TableDef::new("EntityWithRole")
};

pub static EPISODE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("Identifier", "", &[]), key("Name", "", &[]), key("Number", "", &[])],
    ..TableDef::new("EpisodeOrSeason")
};

pub static IMAGE_REGION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Undefined,
    tags: &[
        key("Name", "", &[Writable("lang-alt"), NamespaceOf("Iptc4xmpExt")]),
        key("RegionBoundary", "", &[
            Struct(&REGION_BOUNDARY_STRUCT),
            FlatName("Boundary"),
            NamespaceOf("Iptc4xmpExt"),
        ]),
        key("rCtype", "", &[List("Bag"), Struct(&ENTITY_STRUCT), FlatName("Ctype"), NamespaceOf("Iptc4xmpExt")]),
        key("rId", "", &[FlatName("ID"), NamespaceOf("Iptc4xmpExt")]),
        key("rRole", "", &[List("Bag"), Struct(&ENTITY_STRUCT), FlatName("Role"), NamespaceOf("Iptc4xmpExt")]),
    ],
    ..TableDef::new("ImageRegion")
};

pub static LINKED_IMAGE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("HeightPixels", "", &[Writable("integer")]),
        key("ImageRole", "", &[]),
        key("Link", "", &[]),
        key("LinkQualifier", "", &[List("Bag")]),
        key("UsedVideoFrame", "", &[Struct(&TIMECODE_STRUCT)]),
        key("WidthPixels", "", &[Writable("integer")]),
        key("format", "", &[NamespaceOf("dc")]),
    ],
    ..TableDef::new("LinkedImage")
};

/// IPTC Extension 1.0 structures.
pub static LOCATION_DETAILS_STRUCT: TableDef = TableDef {
    groups: ["", "", "Location"],
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("City", "", &[]),
        key("CountryCode", "", &[]),
        key("CountryName", "", &[]),
        key("GPSAltitude", "", &[
            Writable("rational"),
            NamespaceOf("exif"),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        key("GPSAltitudeRef", "", &[
            Writable("integer"),
            NamespaceOf("exif"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Above Sea Level"), (1, "Below Sea Level")],
                other: Some(gps::altitude_ref),
                ..Lookup::EMPTY
            }),
        ]),
        key("GPSLatitude", "", &[
            NamespaceOf("exif"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Xmp, Some("N"))),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("GPSLongitude", "", &[
            NamespaceOf("exif"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Xmp, Some("E"))),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("Identifier", "", &[List("Bag"), NamespaceOf("xmp")]),
        key("LocationId", "", &[List("Bag")]),
        key("LocationName", "", &[Writable("lang-alt")]),
        key("ProvinceState", "", &[]),
        key("Sublocation", "", &[]),
        key("WorldRegion", "", &[]),
    ],
    ..TableDef::new("LocationDetails")
};

pub static MARKER_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("comment", "", &[]),
        key("cuePointParams", "", &[List("Seq"), Struct(&CUE_POINT_PARAM_STRUCT)]),
        key("cuePointType", "", &[]),
        key("duration", "", &[]),
        key("location", "", &[]),
        key("name", "", &[]),
        key("probability", "", &[Writable("real")]),
        key("speaker", "", &[]),
        key("startTime", "", &[]),
        key("target", "", &[]),
        key("type", "", &[]),
    ],
    ..TableDef::new("Marker")
};

/// IPTC video extensions.
pub static PUBLICATION_EVENT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("Date", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Identifier", "", &[]),
        key("Name", "", &[]),
    ],
    ..TableDef::new("PublicationEvent")
};

pub static QUALIFIED_LINK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("Link", "", &[]), key("LinkQualifier", "", &[])],
    ..TableDef::new("QualifiedLink")
};

pub static RATING_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("RatingRegion", "", &[List("Bag"), Struct(&LOCATION_DETAILS_STRUCT), FlatName("Region")]),
        key("RatingScaleMaxValue", "", &[FlatName("ScaleMaxValue")]),
        key("RatingScaleMinValue", "", &[FlatName("ScaleMinValue")]),
        key("RatingSourceLink", "", &[FlatName("SourceLink")]),
        key("RatingValue", "", &[FlatName("Value")]),
        key("RatingValueLogoLink", "", &[FlatName("ValueLogoLink")]),
    ],
    ..TableDef::new("Rating")
};

pub static REGION_BOUNDARY_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("rbH", "", &[Writable("real"), FlatName("H")]),
        key("rbRx", "", &[Writable("real"), FlatName("Rx")]),
        key("rbShape", "", &[
            FlatName("Shape"),
            PrintText(&[("circle", "Circle"), ("polygon", "Polygon"), ("rectangle", "Rectangle")]),
        ]),
        key("rbUnit", "", &[FlatName("Unit"), PrintText(&[("pixel", "Pixel"), ("relative", "Relative")])]),
        key("rbVertices", "", &[List("Seq"), Struct(&BOUNDARY_POINT_STRUCT), FlatName("Vertices")]),
        key("rbW", "", &[Writable("real"), FlatName("W")]),
        key("rbX", "", &[Writable("real"), FlatName("X")]),
        key("rbY", "", &[Writable("real"), FlatName("Y")]),
    ],
    ..TableDef::new("RegionBoundary")
};

pub static SERIES_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("Identifier", "", &[]), key("Name", "", &[])],
    ..TableDef::new("Series")
};

pub static SUB_VERSION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("ics"),
    tags: &[key("FileName", "", &[]), key("VersRef", "", &[])],
    ..TableDef::new("SubVersion")
};

pub static TAG_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("ics"),
    tags: &[
        key("LabelName", "", &[]),
        key("ParentReference", "", &[]),
        key("Reference", "", &[]),
        key("SubLabels", "", &[List("Bag"), Struct(&TAG_STRUCT)]),
    ],
    ..TableDef::new("TagStructure")
};

pub static TEMPORAL_COVERAGE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("tempCoverageFrom", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            FlatName("From"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("tempCoverageTo", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            FlatName("To"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("TemporalCoverage")
};

pub static TEXT_REGION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("Region", "", &[Struct(&xmp::AREA_STRUCT)]), key("RegionText", "", &[])],
    ..TableDef::new("TextRegion")
};

pub static TIME_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[key("scale", "", &[Writable("rational")]), key("value", "", &[Writable("integer")])],
    ..TableDef::new("Time")
};

pub static TIMECODE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("timeFormat", "", &[PrintText(&[
            ("23976Timecode", "23.976 fps"),
            ("24Timecode", "24 fps"),
            ("25Timecode", "25 fps"),
            ("2997DropTimecode", "29.97 fps (drop)"),
            ("2997NonDropTimecode", "29.97 fps (non-drop)"),
            ("30Timecode", "30 fps"),
            ("50Timecode", "50 fps"),
            ("5994DropTimecode", "59.94 fps (drop)"),
            ("5994NonDropTimecode", "59.94 fps (non-drop)"),
            ("60Timecode", "60 fps"),
        ])]),
        key("timeValue", "", &[]),
        key("value", "", &[Writable("integer")]),
    ],
    ..TableDef::new("Timecode")
};
