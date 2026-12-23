// SPDX-License-Identifier: GPL-3.0-or-later
//! Read and write PNG meta information.

use super::{exif, flashpix, icc_profile, jpeg2000, photoshop, print_date, xmp};
use super::def::{choice, info, key, tag, text_id, Data, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::flashpix::process_fpx;
use crate::formats::png::{
    color_type, convert_png_date, get_lang_info, inverse_png_date, process_compressed, process_exif,
    process_international_text, process_profile, process_text, set_color_type,
};
use crate::formats::xmp::{format_xmp_date, xmp_date};
use crate::value::*;
use crate::write::dummy_write;

/// Translate lower-case to actual case used for eXIf/zXIf chunks.
pub static STD_CASE: TextNames = &[("exif", "eXIf"), ("zxif", "zxIf")];

/// Data and text chunk types.
pub static IS_DAT_CHUNK: &[&str] = &["IDAT", "JDAA", "JDAT"];

pub static IS_TXT_CHUNK: &[&str] = &["eXIf", "iTXt", "tEXt", "zTXt"];

/// Convert date from PNG to EXIF format Inputs: 0) Date/time in PNG format, 1) ExifTool EXIF formatted date/time
/// string.
pub static MONTH_NUM: &[(&str, i64)] = &[
    ("Apr", 4),
    ("Aug", 8),
    ("Dec", 12),
    ("Feb", 2),
    ("Jan", 1),
    ("Jul", 7),
    ("Jun", 6),
    ("Mar", 3),
    ("May", 5),
    ("Nov", 11),
    ("Oct", 10),
    ("Sep", 9),
];

/// Chunks that we shouldn't move other chunks across.
pub static NO_LEAP_FROG: &[&str] = &[
    "BASI", "CLON", "DHDR", "IEND", "IHDR", "JHDR", "MAGN", "MEND", "PAST", "SAVE", "SEEK", "SHOW",
];

/// Map for directories in PNG images.
pub static PNG_MAP: TextNames = &[
    ("EXIF", "IFD0"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("ICC_Profile", "PNG"),
    ("IFD0", "PNG"),
    ("IFD1", "IFD0"),
    ("IPTC", "Photoshop"),
    ("InteropIFD", "ExifIFD"),
    ("JUMBF", "PNG"),
    ("MakerNotes", "ExifIFD"),
    ("PNG-pHYs", "PNG"),
    ("Photoshop", "PNG"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("XMP", "PNG"),
];

pub static TZ_CONV: TextNames = &[
    ("A", "-01:00"),
    ("B", "-02:00"),
    ("C", "-03:00"),
    ("CDT", "-05:00"),
    ("CST", "-06:00"),
    ("D", "-04:00"),
    ("E", "-05:00"),
    ("EDT", "-04:00"),
    ("EST", "-05:00"),
    ("F", "-06:00"),
    ("G", "-07:00"),
    ("GMT", "+00:00"),
    ("H", "-08:00"),
    ("I", "-09:00"),
    ("K", "-10:00"),
    ("L", "-11:00"),
    ("M", "-12:00"),
    ("MDT", "-06:00"),
    ("MST", "-07:00"),
    ("N", "+01:00"),
    ("O", "+02:00"),
    ("P", "+03:00"),
    ("PDT", "-07:00"),
    ("PST", "-08:00"),
    ("Q", "+04:00"),
    ("R", "+05:00"),
    ("S", "+06:00"),
    ("T", "+07:00"),
    ("U", "+08:00"),
    ("UT", "+00:00"),
    ("UTC", "+00:00"),
    ("V", "+09:00"),
    ("W", "+10:00"),
    ("X", "+11:00"),
    ("Y", "+12:00"),
    ("Z", "+00:00"),
];

/// Animation control.
pub static ANIMATION_CONTROL: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32u",
    tags: &[
        tag(0, "AnimationFrames", &[RawConv(|v, cx| {
            cx.override_file_type("APNG", None, Some("PNG"));
            v.clone()
        })]),
        tag(1, "AnimationPlays", &[PrintConv(|v, _| v.truthy_or("inf"))]),
    ],
    ..TableDef::binary("PNG::AnimationControl")
};

/// PNG cICP chunk.
pub static CI_CODE_POINTS: TableDef = TableDef {
    groups: ["", "PNG-cICP", "Image"],
    tags: &[
        tag(0, "ColorPrimaries", &[PrintMap(&[
            (1, "BT.709"),
            (2, "Unspecified"),
            (4, "BT.470 System M (historical)"),
            (5, "BT.470 System B, G (historical)"),
            (6, "BT.601"),
            (7, "SMPTE 240"),
            (8, "Generic film (color filters using illuminant C)"),
            (9, "BT.2020, BT.2100"),
            (10, "SMPTE 428 (CIE 1921 XYZ)"),
            (11, "SMPTE RP 431-2"),
            (12, "SMPTE EG 432-1"),
            (22, "EBU Tech. 3213-E"),
        ])]),
        tag(1, "TransferCharacteristics", &[PrintMap(&[
            (0, "For future use (0)"),
            (1, "BT.709"),
            (2, "Unspecified"),
            (3, "For future use (3)"),
            (4, "BT.470 System M (historical)"),
            (5, "BT.470 System B, G (historical)"),
            (6, "BT.601"),
            (7, "SMPTE 240 M"),
            (8, "Linear"),
            (9, "Logarithmic (100 : 1 range)"),
            (10, "Logarithmic (100 * Sqrt(10) : 1 range)"),
            (11, "IEC 61966-2-4"),
            (12, "BT.1361"),
            (13, "sRGB or sYCC"),
            (14, "BT.2020 10-bit systems"),
            (15, "BT.2020 12-bit systems"),
            (16, "SMPTE ST 2084, ITU BT.2100 PQ"),
            (17, "SMPTE ST 428"),
            (18, "BT.2100 HLG, ARIB STD-B67"),
        ])]),
        tag(2, "MatrixCoefficients", &[PrintMap(&[
            (0, "Identity matrix"),
            (1, "BT.709"),
            (2, "Unspecified"),
            (3, "For future use (3)"),
            (4, "US FCC 73.628"),
            (5, "BT.470 System B, G (historical)"),
            (6, "BT.601"),
            (7, "SMPTE 240 M"),
            (8, "YCgCo"),
            (9, "BT.2020 non-constant luminance, BT.2100 YCbCr"),
            (10, "BT.2020 constant luminance"),
            (11, "SMPTE ST 2085 YDzDx"),
            (12, "Chromaticity-derived non-constant luminance"),
            (13, "Chromaticity-derived constant luminance"),
            (14, "BT.2100 ICtCp"),
        ])]),
        tag(3, "VideoFullRangeFlag", &[]),
    ],
    ..TableDef::binary("PNG::CICodePoints")
};

/// PNG IHDR chunk.
pub static IMAGE_HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ImageWidth", &[Format("int32u")]),
        tag(4, "ImageHeight", &[Format("int32u")]),
        tag(8, "BitDepth", &[]),
        tag(9, "ColorType", &[
            RawConv(|v, _| {
                set_color_type(v);
                v.clone()
            }),
            PrintMap(&[
                (0, "Grayscale"),
                (2, "RGB"),
                (3, "Palette"),
                (4, "Grayscale with Alpha"),
                (6, "RGB with Alpha"),
            ]),
        ]),
        tag(10, "Compression", &[PrintMap(&[(0, "Deflate/Inflate")])]),
        tag(11, "Filter", &[PrintMap(&[(0, "Adaptive")])]),
        tag(12, "Interlace", &[PrintMap(&[(0, "Noninterlaced"), (1, "Adam7 Interlace")])]),
    ],
    ..TableDef::binary("PNG::ImageHeader")
};

/// PNG chunks.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    write: Some(dummy_write),
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("IHDR", "ImageHeader", &[SubTable(&IMAGE_HEADER)]),
        key(
            "PLTE",
            "Palette",
            &[ValueConv(|v, _| if v.len() <= 3 { unpack("C*", v).join(" ") } else { binary(v) })],
        ),
        key("acTL", "AnimationControl", &[SubTable(&ANIMATION_CONTROL)]),
        key("bKGD", "BackgroundColor", &[ValueConv(|v, _| {
            unpack(if v.len() < 2 { "C" } else { "n*" }, v).join(" ")
        })]),
        key("cHRM", "PrimaryChromaticities", &[SubTable(&PRIMARY_CHROMATICITIES)]),
        key("cICP", "CICodePoints", &[SubTable(&CI_CODE_POINTS)]),
        key("caBX", "JUMBF", &[SubTable(&jpeg2000::MAIN), Deletable]),
        key("cpIp", "OLEInfo", &[
            Condition(|cx| {
                if cx.value_of("FileType") == "PNG" {
                    cx.et.value.insert("FileType".into(), "PNG Plus".into());
                }
                true
            }),
            SubDirectory(&SubDir { process: Some(process_fpx), ..SubDir::of(&flashpix::MAIN) }),
        ]),
        key("dSIG", "DigitalSignature", &[Binary]),
        key("eXIf", "eXIf", &[SubDirectory(&SubDir {
            dir_name: "EXIF",
            process: Some(process_exif),
            ..SubDir::of(&exif::MAIN)
        })]),
        key("fRAc", "FractalParameters", &[Binary]),
        key("gAMA", "Gamma", &[
            Protected(1),
            IsWritable,
            ValueConv(|v, _| {
                let a = unpack1("N", v);
                if a.truthy() { int(1e9 / a + 0.5) / 1e4 } else { v.clone() }
            }),
            ValueConvInv(|v, _| pack!("N", int(1e5 / v + 0.5))),
        ]),
        key("gIFg", "GIFGraphicControlExtension", &[Binary]),
        key("gIFt", "GIFPlainTextExtension", &[Binary]),
        key("gIFx", "GIFApplicationExtension", &[Binary]),
        key("gdAT", "GainMapImage", &[Group2("Preview"), Binary]),
        key("hIST", "PaletteHistogram", &[Binary]),
        key("iCCP", "ICC_Profile", &[SubDirectory(&SubDir {
            process: Some(process_compressed),
            ..SubDir::of(&icc_profile::MAIN)
        })]),
        key("iCCP-name", "ProfileName", &[IsWritable, FakeTag]),
        key("iDOT", "AppleDataOffsets", &[Binary]),
        key("iTXt", "InternationalText", &[SubDirectory(&SubDir {
            process: Some(process_international_text),
            ..SubDir::of(&TEXTUAL_DATA)
        })]),
        key("meTa", "", &[SubDirectory(&SubDir {
            more: &[("IgnoreProp", Data::Map(&[("meta", Data::Int(1))]))],
            ..SubDir::of(&xmp::XML)
        })]),
        key("oFFs", "ImageOffset", &[ValueConv(|v, _| {
            let mut a = unpack("NNC", v);
            a[2] = Value::from(if a[2].truthy() { "microns" } else { "pixels" });
            cat![a[0], ", ", a[1], " (", a[2], ")"]
        })]),
        key("pCAL", "PixelCalibration", &[Binary]),
        key("pHYs", "PhysicalPixel", &[SubDirectory(&SubDir {
            dir_name: "PNG-pHYs",
            ..SubDir::of(&PHYSICAL_PIXEL)
        })]),
        key("sBIT", "SignificantBits", &[ValueConv(|v, _| unpack("C*", v).join(" "))]),
        key("sCAL", "SubjectScale", &[SubTable(&SUBJECT_SCALE)]),
        key("sPLT", "SuggestedPalette", &[Binary]),
        key("sRGB", "SRGBRendering", &[
            Protected(1),
            IsWritable,
            ValueConv(|v, _| unpack1("C", v)),
            ValueConvInv(|v, _| pack!("C", v)),
            PrintMap(&[
                (0, "Perceptual"),
                (1, "Relative Colorimetric"),
                (2, "Saturation"),
                (3, "Absolute Colorimetric"),
            ]),
        ]),
        key("sTER", "StereoImage", &[SubTable(&STEREO_IMAGE)]),
        key("seAl", "SEAL", &[SubTable(&xmp::SEAL)]),
        key("tEXt", "TextualData", &[SubTable(&TEXTUAL_DATA)]),
        key("tIME", "ModifyDate", &[
            Group2("Time"),
            IsWritable,
            Shift("Time"),
            ValueConv(|v, _| sprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", unpack("nC5", v))),
            ValueConvInv(|v, _| {
                let parts = re!(r"^(\d+):(\d+):(\d+)\s+(\d+):(\d+):(\d+)").groups(v);
                if parts.is_empty() {
                    warn("Invalid date");
                    return Undef;
                }
                pack!("nC5", parts)
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("tRNS", "Transparency", &[ValueConv(|v, _| {
            if v.len() > 6 {
                return binary(v);
            }
            unpack(if num_eq(color_type(), 3) { "C*" } else { "n*" }, v).join(" ")
        })]),
        key("tXMP", "XMP", &[SubTable(&xmp::MAIN), NonStandard("XMP")]),
        key("vpAg", "VirtualPage", &[SubTable(&VIRTUAL_PAGE)]),
        key("zTXt", "CompressedText", &[SubDirectory(&SubDir {
            process: Some(process_compressed),
            ..SubDir::of(&TEXTUAL_DATA)
        })]),
        key("zxIf", "zxIf", &[
            SubDirectory(&SubDir { dir_name: "EXIF", process: Some(process_exif), ..SubDir::of(&exif::MAIN) }),
            NonStandard("EXIF"),
        ]),
    ],
    ..TableDef::new("PNG::Main")
};

/// PNG pHYs chunk.
pub static PHYSICAL_PIXEL: TableDef = TableDef {
    groups: ["", "PNG-pHYs", "Image"],
    writable: "1",
    write_group: "PNG-pHYs",
    tags: &[
        tag(0, "PixelsPerUnitX", &[Format("int32u")]),
        tag(4, "PixelsPerUnitY", &[Format("int32u")]),
        tag(8, "PixelUnits", &[PrintMap(&[(0, "Unknown"), (1, "meters")])]),
    ],
    ..TableDef::binary_rw("PNG::PhysicalPixel")
};

/// PNG cHRM chunk.
pub static PRIMARY_CHROMATICITIES: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32u",
    tags: &[
        tag(0, "WhitePointX", &[ValueConv(|v, _| v / 100000)]),
        tag(1, "WhitePointY", &[ValueConv(|v, _| v / 100000)]),
        tag(2, "RedX", &[ValueConv(|v, _| v / 100000)]),
        tag(3, "RedY", &[ValueConv(|v, _| v / 100000)]),
        tag(4, "GreenX", &[ValueConv(|v, _| v / 100000)]),
        tag(5, "GreenY", &[ValueConv(|v, _| v / 100000)]),
        tag(6, "BlueX", &[ValueConv(|v, _| v / 100000)]),
        tag(7, "BlueY", &[ValueConv(|v, _| v / 100000)]),
    ],
    ..TableDef::binary("PNG::PrimaryChromaticities")
};

/// PNG sTER chunk.
pub static STEREO_IMAGE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(0, "StereoMode", &[PrintMap(&[(0, "Cross-fuse Layout"), (1, "Diverging-fuse Layout")])])],
    ..TableDef::binary("PNG::StereoImage")
};

/// PNG sCAL chunk.
pub static SUBJECT_SCALE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "SubjectUnits", &[PrintMap(&[(1, "meters"), (2, "radians")])]),
        tag(1, "SubjectPixelWidth", &[Format("var_string")]),
        tag(2, "SubjectPixelHeight", &[Format("var_string")]),
    ],
    ..TableDef::binary("PNG::SubjectScale")
};

/// Tags for PNG tEXt zTXt and iTXt chunks (NOTE: ValueConv is set dynamically, so don't set it here!)
pub static TEXTUAL_DATA: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_text),
    write: Some(dummy_write),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Artist", "", &[Group2("Author")]),
        key("Author", "", &[Group2("Author")]),
        key("Collection", "", &[]),
        key("Comment", "", &[]),
        key("Copyright", "", &[Group2("Author")]),
        key("Creation Time", "CreationTime", &[
            Group2("Time"),
            Shift("Time"),
            RawConv(|v, cx| convert_png_date(cx, &v.to_str()).into()),
            ValueConvInv(|v, cx| inverse_png_date(cx, &v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Description", "", &[]),
        key("Disclaimer", "", &[]),
        key("Document", "", &[]),
        key("Label", "", &[]),
        key("Make", "", &[Group2("Camera")]),
        key("Model", "", &[Group2("Camera")]),
        key("Raw profile type 8bim", "Photoshop_Profile", &[SubDirectory(&SubDir {
            process: Some(process_profile),
            ..SubDir::of(&photoshop::MAIN)
        })]),
        choice(text_id("Raw profile type APP1"), &[
            info("APP1_Profile", &[
                SubDirectory(&SubDir { process: Some(process_profile), ..SubDir::of(&exif::MAIN) }),
                NonStandard("EXIF"),
            ]),
            info("APP1_Profile", &[
                SubDirectory(&SubDir { process: Some(process_profile), ..SubDir::of(&xmp::MAIN) }),
                NonStandard("XMP"),
            ]),
        ]),
        key("Raw profile type exif", "EXIF_Profile", &[
            SubDirectory(&SubDir { process: Some(process_profile), ..SubDir::of(&exif::MAIN) }),
            NonStandard("EXIF"),
        ]),
        key("Raw profile type icc", "ICC_Profile", &[SubDirectory(&SubDir {
            process: Some(process_profile),
            ..SubDir::of(&icc_profile::MAIN)
        })]),
        key("Raw profile type icm", "ICC_Profile", &[SubDirectory(&SubDir {
            process: Some(process_profile),
            ..SubDir::of(&icc_profile::MAIN)
        })]),
        key("Raw profile type iptc", "IPTC_Profile", &[SubDirectory(&SubDir {
            process: Some(process_profile),
            ..SubDir::of(&photoshop::MAIN)
        })]),
        key("Raw profile type xmp", "XMP_Profile", &[
            SubDirectory(&SubDir { process: Some(process_profile), ..SubDir::of(&xmp::MAIN) }),
            NonStandard("XMP"),
        ]),
        key("Software", "", &[]),
        key("Source", "", &[]),
        key("TimeStamp", "", &[Group2("Time"), Shift("Time")]),
        key("Title", "", &[]),
        key("URL", "", &[]),
        key("Warning", "PNGWarning", &[]),
        key("XML:com.adobe.xmp", "XMP", &[SubTable(&xmp::MAIN)]),
        key("aesthetic_score", "AestheticScore", &[]),
        key("create-date", "CreateDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            ValueConvInv(|v, _| format_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("modify-date", "ModDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            ValueConvInv(|v, _| format_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("parameters", "", &[]),
    ],
    ..TableDef::new("PNG::TextualData")
};

/// PNG vpAg chunk.
pub static VIRTUAL_PAGE: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32u",
    tags: &[
        tag(0, "VirtualImageWidth", &[]),
        tag(1, "VirtualImageHeight", &[]),
        tag(2, "VirtualPageUnits", &[Format("int8u")]),
    ],
    ..TableDef::binary("PNG::VirtualPage")
};
