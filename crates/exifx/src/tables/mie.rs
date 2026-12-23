// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write MIE meta information.

use super::{canon_vrd, exif, icc_profile, id3, iptc, print_date, xmp};
use super::def::{key, Data, Names, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::tiff::{process_exif, write_tiff};
use crate::formats::exif::print_exposure_time;
use crate::formats::gps::{to_degrees, to_dms, Coord, DmsFormat};
use crate::formats::mie::{check_mie, get_lang_info, process_mie, write_mie};
use crate::value::*;

/// MIE format codes.
pub static MIE_FORMAT: Names = &[
    (0, "undef"),
    (16, "MIE"),
    (24, "MIE"),
    (32, "string"),
    (40, "utf8"),
    (41, "utf16"),
    (42, "utf32"),
    (48, "string_list"),
    (56, "utf8_list"),
    (57, "utf16_list"),
    (58, "utf32_list"),
    (64, "int8u"),
    (65, "int16u"),
    (66, "int32u"),
    (67, "int64u"),
    (72, "int8s"),
    (73, "int16s"),
    (74, "int32s"),
    (75, "int64s"),
    (82, "rational32u"),
    (83, "rational64u"),
    (90, "rational32s"),
    (91, "rational64s"),
    (97, "fixed16u"),
    (98, "fixed32u"),
    (105, "fixed16s"),
    (106, "fixed32s"),
    (114, "float"),
    (115, "double"),
    (128, "free"),
];

/// Map of MIE directory locations.
pub static MIE_MAP: TextNames = &[
    ("CanonVRD", "MIE-Canon"),
    ("EXIF", "MIE-Meta"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("ICC_Profile", "MIE-Meta"),
    ("ID3", "MIE-Meta"),
    ("IFD0", "EXIF"),
    ("IFD1", "IFD0"),
    ("IPTC", "MIE-Meta"),
    ("InteropIFD", "ExifIFD"),
    ("MIE-Audio", "MIE-Meta"),
    ("MIE-Camera", "MIE-Meta"),
    ("MIE-Canon", "MIE-MakerNotes"),
    ("MIE-Doc", "MIE-Meta"),
    ("MIE-Extender", "MIE-Lens"),
    ("MIE-Flash", "MIE-Camera"),
    ("MIE-GPS", "MIE-Geo"),
    ("MIE-Geo", "MIE-Meta"),
    ("MIE-Image", "MIE-Meta"),
    ("MIE-Lens", "MIE-Camera"),
    ("MIE-MakerNotes", "MIE-Meta"),
    ("MIE-Meta", "MIE"),
    ("MIE-Orient", "MIE-Camera"),
    ("MIE-Preview", "MIE-Meta"),
    ("MIE-Thumbnail", "MIE-Meta"),
    ("MIE-UTM", "MIE-Geo"),
    ("MIE-Video", "MIE-Meta"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("XMP", "MIE-Meta"),
];

/// MIE audio information.
pub static AUDIO: TableDef = TableDef {
    groups: ["", "MIE-Audio", "Audio"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Audio",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("0Type", "RelatedAudioFileType", &[]),
        key("1Name", "RelatedAudioFileName", &[]),
        key("Channels", "", &[Writable("int8u")]),
        key("Compression", "AudioCompression", &[]),
        key("Duration", "", &[Writable("rational64u"), PrintConv(|v, _| duration(v))]),
        key("SampleBits", "", &[Writable("int16u")]),
        key("SampleRate", "", &[Writable("int32u")]),
        key("data", "RelatedAudioFile", &[Binary, Writable("undef")]),
    ],
    ..TableDef::new("MIE::Audio")
};

/// MIE camera information.
pub static CAMERA: TableDef = TableDef {
    groups: ["", "MIE-Camera", "Camera"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Camera",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Brightness", "", &[Writable("int8s")]),
        key("ColorBalance", "", &[Count(3), Writable("rational64u")]),
        key("ColorTemperature", "", &[Writable("int32u")]),
        key("Contrast", "", &[Writable("int8s")]),
        key("DigitalZoom", "", &[Writable("rational64u")]),
        key("ExposureComp", "ExposureCompensation", &[Writable("rational64s")]),
        key("ExposureMode", "", &[]),
        key("ExposureTime", "", &[
            Writable("rational64u"),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("FirmwareVersion", "", &[]),
        key("Flash", "", &[SubDirectory(&SubDir { dir_name: "MIE-Flash", ..SubDir::of(&FLASH) })]),
        key("FocusMode", "", &[]),
        key("ISO", "", &[Writable("int16u")]),
        key("ISOSetting", "", &[Writable("int16u")]),
        key("ImageNumber", "", &[Writable("int32u")]),
        key("ImageQuality", "", &[]),
        key("ImageStabilization", "", &[Writable("int8u")]),
        key("Lens", "", &[SubDirectory(&SubDir { dir_name: "MIE-Lens", ..SubDir::of(&LENS) })]),
        key("Make", "", &[]),
        key("MeasuredEV", "", &[Writable("rational64s")]),
        key("Model", "", &[]),
        key("Orientation", "", &[SubDirectory(&SubDir { dir_name: "MIE-Orient", ..SubDir::of(&ORIENT) })]),
        key("OwnerName", "", &[]),
        key("Saturation", "", &[Writable("int8s")]),
        key("SensorSize", "", &[Count(2), Writable("rational64u")]),
        key("SerialNumber", "", &[]),
        key("Sharpness", "", &[Writable("int8s")]),
        key("ShootingMode", "", &[]),
    ],
    ..TableDef::new("MIE::Camera")
};

/// MIE Canon-specific information.
pub static CANON: TableDef = TableDef {
    groups: ["", "MIE-Canon", ""],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Canon",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[key("VRD", "CanonVRD", &[SubTable(&canon_vrd::MAIN)])],
    ..TableDef::new("MIE::Canon")
};

/// MIE document information.
pub static DOC: TableDef = TableDef {
    groups: ["", "MIE-Doc", "Document"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Doc",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Author", "", &[Group2("Author")]),
        key("Comment", "", &[]),
        key("Contributors", "", &[Group2("Author"), IsList]),
        key("Copyright", "", &[Group2("Author")]),
        key("CreateDate", "", &[
            Group2("Time"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("EMail", "Email", &[Group2("Author")]),
        key("Keywords", "", &[IsList]),
        key("ModifyDate", "", &[
            Group2("Time"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("OriginalDate", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Phone", "PhoneNumber", &[Group2("Author")]),
        key("References", "", &[IsList]),
        key("Software", "", &[]),
        key("Title", "", &[]),
        key("URL", "", &[]),
    ],
    ..TableDef::new("MIE::Doc")
};

/// MIE lens extender information.
pub static EXTENDER: TableDef = TableDef {
    groups: ["", "MIE-Extender", "Camera"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Extender",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Magnification", "ExtenderMagnification", &[Writable("rational64s")]),
        key("Make", "ExtenderMake", &[]),
        key("Model", "ExtenderModel", &[]),
        key("SerialNumber", "ExtenderSerialNumber", &[]),
    ],
    ..TableDef::new("MIE::Extender")
};

pub static NO_YES: Names = &[(0, "No"), (1, "Yes")];

/// MIE camera flash information.
pub static FLASH: TableDef = TableDef {
    groups: ["", "MIE-Flash", "Camera"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Flash",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("ExposureComp", "FlashExposureComp", &[Writable("rational64s")]),
        key("Fired", "FlashFired", &[Writable("int8u"), PrintMap(NO_YES)]),
        key("GuideNumber", "FlashGuideNumber", &[]),
        key("Make", "FlashMake", &[]),
        key("Mode", "FlashMode", &[]),
        key("Model", "FlashModel", &[]),
        key("SerialNumber", "FlashSerialNumber", &[]),
        key("Type", "FlashType", &[]),
    ],
    ..TableDef::new("MIE::Flash")
};

/// MIE GPS information.
pub static GPS: TableDef = TableDef {
    groups: ["", "MIE-GPS", "Location"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-GPS",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Altitude", "GPSAltitude", &[Writable("rational64s"), Units(&["m", "ft"])]),
        key("Bearing", "GPSDestBearing", &[Writable("rational64s"), Units(&["deg", "deg{mag}"])]),
        key("DateTime", "GPSDateTime", &[
            Group2("Time"),
            Shift("Time"),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Datum", "GPSMapDatum", &[]),
        key("Differential", "GPSDifferential", &[
            Writable("int8u"),
            PrintMap(&[(0, "No Correction"), (1, "Differential Corrected")]),
        ]),
        key("Distance", "GPSDestDistance", &[Writable("rational64s"), Units(&["km", "mi", "nmi"])]),
        key("Heading", "GPSTrack", &[Writable("rational64s"), Units(&["deg", "deg{mag}"])]),
        key("Latitude", "GPSLatitude", &[
            Count(-1),
            Writable("rational64s"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Signed, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("Longitude", "GPSLongitude", &[
            Count(-1),
            Writable("rational64s"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Signed, None)),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("MeasureMode", "GPSMeasureMode", &[Writable("int8u"), PrintMap(&[(2, "2-D"), (3, "3-D")])]),
        key("Satellites", "GPSSatellites", &[]),
        key("Speed", "GPSSpeed", &[Writable("rational64s"), Units(&["km/h", "mi/h", "m/s", "kn"])]),
    ],
    ..TableDef::new("MIE::GPS")
};

/// MIE geographic information.
pub static GEO: TableDef = TableDef {
    groups: ["", "MIE-Geo", "Location"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Geo",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Address", "", &[]),
        key("City", "", &[]),
        key("Country", "", &[]),
        key("GPS", "", &[SubDirectory(&SubDir { dir_name: "MIE-GPS", ..SubDir::of(&GPS) })]),
        key("PostalCode", "", &[]),
        key("State", "", &[]),
        key("UTM", "", &[SubDirectory(&SubDir { dir_name: "MIE-UTM", ..SubDir::of(&UTM) })]),
    ],
    ..TableDef::new("MIE::Geo")
};

/// MIE image information.
pub static IMAGE: TableDef = TableDef {
    groups: ["", "MIE-Image", "Image"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Image",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("0Type", "FullSizeImageType", &[]),
        key("1Name", "FullSizeImageName", &[]),
        key("BitDepth", "BitDepth", &[Writable("int16u")]),
        key("ColorSpace", "", &[]),
        key("Components", "ComponentsConfiguration", &[]),
        key("Compression", "CompressionRatio", &[Writable("rational32u")]),
        key("ImageSize", "", &[
            Count(-1),
            Writable("int16u"),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        key("OriginalImageSize", "", &[
            Count(-1),
            Writable("int16u"),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        key("Resolution", "", &[
            Count(-1),
            Writable("rational64u"),
            Units(&["/in", "/cm", "/deg", "/arcmin", "/arcsec", ""]),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        key("data", "FullSizeImage", &[
            Group2("Preview"),
            Binary,
            Writable("undef"),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::new("MIE::Image")
};

/// MIE camera lens information.
pub static LENS: TableDef = TableDef {
    groups: ["", "MIE-Lens", "Camera"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Lens",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Extender", "", &[SubDirectory(&SubDir { dir_name: "MIE-Extender", ..SubDir::of(&EXTENDER) })]),
        key("FNumber", "", &[Writable("rational64u")]),
        key("FocalLength", "", &[Writable("rational64u")]),
        key("FocusDistance", "", &[Writable("rational64u"), Units(&["m", "ft"])]),
        key("Make", "LensMake", &[]),
        key("MaxAperture", "", &[Writable("rational64u")]),
        key("MaxApertureAtMaxFocal", "", &[Writable("rational64u")]),
        key("MaxFocalLength", "", &[Writable("rational64u")]),
        key("MinAperture", "", &[Writable("rational64u")]),
        key("MinFocalLength", "", &[Writable("rational64u")]),
        key("Model", "LensModel", &[]),
        key("OpticalZoom", "", &[Writable("rational64u")]),
        key("SerialNumber", "LensSerialNumber", &[]),
    ],
    ..TableDef::new("MIE::Lens")
};

/// MIE info.
pub static MAIN: TableDef = TableDef {
    groups: ["", "MIE-Main", ""],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Main",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("0Type", "SubfileType", &[]),
        key("0Vers", "MIEVersion", &[]),
        key("1Directory", "SubfileDirectory", &[]),
        key("1Name", "SubfileName", &[]),
        key("2MIME", "SubfileMIMEType", &[]),
        key("Meta", "", &[SubDirectory(&SubDir { dir_name: "MIE-Meta", ..SubDir::of(&META) })]),
        key("data", "SubfileData", &[Binary, Writable("undef")]),
        key("rsrc", "SubfileResource", &[Binary, Writable("undef")]),
        key("zmd5", "MD5Digest", &[]),
        key("zmie", "TrailerSignature", &[Writable("undef"), ValueConvInv(|_, _| "".into())]),
    ],
    ..TableDef::new("MIE::Main")
};

/// MIE maker notes information.
pub static MAKER_NOTES: TableDef = TableDef {
    groups: ["", "MIE-MakerNotes", ""],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-MakerNotes",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Canon", "", &[SubDirectory(&SubDir { dir_name: "MIE-Canon", ..SubDir::of(&CANON) })]),
        key("Casio", "", &[SubTable(&UNKNOWN)]),
        key("FujiFilm", "", &[SubTable(&UNKNOWN)]),
        key("Kodak", "", &[SubTable(&UNKNOWN)]),
        key("KonicaMinolta", "", &[SubTable(&UNKNOWN)]),
        key("Nikon", "", &[SubTable(&UNKNOWN)]),
        key("Olympus", "", &[SubTable(&UNKNOWN)]),
        key("Panasonic", "", &[SubTable(&UNKNOWN)]),
        key("Pentax", "", &[SubTable(&UNKNOWN)]),
        key("Ricoh", "", &[SubTable(&UNKNOWN)]),
        key("Sigma", "", &[SubTable(&UNKNOWN)]),
        key("Sony", "", &[SubTable(&UNKNOWN)]),
    ],
    ..TableDef::new("MIE::MakerNotes")
};

/// MIE meta information group.
pub static META: TableDef = TableDef {
    groups: ["", "MIE-Meta", "Image"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Meta",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Audio", "", &[SubDirectory(&SubDir { dir_name: "MIE-Audio", ..SubDir::of(&AUDIO) })]),
        key("Camera", "", &[SubDirectory(&SubDir { dir_name: "MIE-Camera", ..SubDir::of(&CAMERA) })]),
        key("Document", "", &[SubDirectory(&SubDir { dir_name: "MIE-Doc", ..SubDir::of(&DOC) })]),
        key("EXIF", "", &[SubDirectory(&SubDir {
            process: Some(process_exif),
            write: Some(write_tiff),
            ..SubDir::of(&exif::MAIN)
        })]),
        key("Geo", "", &[SubDirectory(&SubDir { dir_name: "MIE-Geo", ..SubDir::of(&GEO) })]),
        key("ICCProfile", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("ID3", "", &[SubTable(&id3::MAIN)]),
        key("IPTC", "", &[SubTable(&iptc::MAIN)]),
        key("Image", "", &[SubDirectory(&SubDir { dir_name: "MIE-Image", ..SubDir::of(&IMAGE) })]),
        key("MakerNotes", "", &[SubDirectory(&SubDir { dir_name: "MIE-MakerNotes", ..SubDir::of(&MAKER_NOTES) })]),
        key("Preview", "", &[SubDirectory(&SubDir { dir_name: "MIE-Preview", ..SubDir::of(&PREVIEW) })]),
        key("Thumbnail", "", &[SubDirectory(&SubDir { dir_name: "MIE-Thumbnail", ..SubDir::of(&THUMBNAIL) })]),
        key("Video", "", &[SubDirectory(&SubDir { dir_name: "MIE-Video", ..SubDir::of(&VIDEO) })]),
        key("XMP", "", &[SubTable(&xmp::MAIN)]),
    ],
    ..TableDef::new("MIE::Meta")
};

/// Camera orientation information.
pub static ORIENT: TableDef = TableDef {
    groups: ["", "MIE-Orient", "Camera"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Orient",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Azimuth", "", &[Writable("rational64s"), Units(&["deg", "deg{mag}"])]),
        key("Declination", "", &[Writable("rational64s")]),
        key("Elevation", "", &[Writable("rational64s")]),
        key("RightAscension", "", &[Writable("rational64s")]),
        key("Rotation", "", &[Writable("rational64s")]),
    ],
    ..TableDef::new("MIE::Orient")
};

/// MIE preview image.
pub static PREVIEW: TableDef = TableDef {
    groups: ["", "MIE-Preview", "Image"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Preview",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("0Type", "PreviewImageType", &[]),
        key("1Name", "PreviewImageName", &[]),
        key("ImageSize", "PreviewImageSize", &[
            Count(-1),
            Writable("int16u"),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        key("data", "PreviewImage", &[
            Group2("Preview"),
            Binary,
            Writable("undef"),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::new("MIE::Preview")
};

/// MIE thumbnail image.
pub static THUMBNAIL: TableDef = TableDef {
    groups: ["", "MIE-Thumbnail", "Image"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Thumbnail",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("0Type", "ThumbnailImageType", &[]),
        key("1Name", "ThumbnailImageName", &[]),
        key("ImageSize", "ThumbnailImageSize", &[
            Count(-1),
            Writable("int16u"),
            PrintConv(|v, _| v.tr(" ", "x", "")),
            PrintConvInv(|v, _| v.tr("x", " ", "")),
        ]),
        key("data", "ThumbnailImage", &[
            Group2("Preview"),
            Binary,
            Writable("undef"),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
    ],
    ..TableDef::new("MIE::Thumbnail")
};

/// MIE UTM information.
pub static UTM: TableDef = TableDef {
    groups: ["", "MIE-UTM", "Location"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-UTM",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Datum", "UTMMapDatum", &[]),
        key("Easting", "UTMEasting", &[]),
        key("Northing", "UTMNorthing", &[]),
        key("Zone", "UTMZone", &[Writable("int8s")]),
    ],
    ..TableDef::new("MIE::UTM")
};

pub static UNKNOWN: TableDef = TableDef {
    groups: ["", "MIE-Unknown", ""],
    process: Some(process_mie),
    tags: &[],
    ..TableDef::new("MIE::Unknown")
};

/// MIE video information.
pub static VIDEO: TableDef = TableDef {
    groups: ["", "MIE-Video", "Video"],
    process: Some(process_mie),
    write: Some(write_mie),
    check: Some(check_mie),
    lang_info: Some(get_lang_info),
    writable: "string",
    write_group: "MIE-Video",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("0Type", "RelatedVideoFileType", &[]),
        key("1Name", "RelatedVideoFileName", &[]),
        key("Codec", "", &[]),
        key("Duration", "", &[Writable("rational64u"), PrintConv(|v, _| duration(v))]),
        key("data", "RelatedVideoFile", &[Binary, Writable("undef")]),
    ],
    ..TableDef::new("MIE::Video")
};
