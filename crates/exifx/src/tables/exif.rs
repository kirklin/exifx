// SPDX-License-Identifier: GPL-3.0-or-later
//! Read EXIF/TIFF meta information.

use super::{
    dji, dng, gps, icc_profile, iptc, jpeg, jpeg2000, json, kodak, leaf, maker_notes, microsoft, nikon, pentax,
    photoshop, plist, print_date, print_im, sony, xmp, Cx,
};
use super::def::{choice, id, info, key, tag, Base, Conv, Data, Lookup, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::modules::require;
use crate::engine::table::Table;
use crate::engine::tiff::process_sub_tiff;
use crate::formats::asf::guid;
use crate::formats::exif::{
    calc_scale_factor_35efl, calculate_lv, convert_fraction, convert_parameter, decode_cfa_pattern, encode_exif_text,
    get_cfa_pattern, identify_raw_file, print_cfa_pattern, print_exposure_time, print_f_number, print_fraction,
    print_opcode, print_sfr, red_blue_balance,
};
use crate::formats::exif::image::rebuild_tiff;
use crate::formats::exif::lens::{print_lens_id, print_lens_info};
use crate::formats::gps::{to_degrees, Coord};
use crate::formats::icc_profile::validate_icc;
use crate::formats::sony::set_arw;
use crate::formats::validate::validate_exif_date;
use crate::formats::xmp::{format_xmp_date, xmp_date};
use crate::value::*;
use crate::write::exif::{
    check_exif, convert_lens_info, inverse_offset_time, process_tiff_ifd, write_exif, write_tiff_ifd,
};
use crate::write::values::reverse_lookup_all;

/// Lookups for LearningOptOutIn tag.
pub static USE: Names = &[
    (0, "All / Individual Usage Not Specified"),
    (1, "Non-Generative AI/ML Training"),
    (2, "Generative AI/ML Training"),
    (3, "Data Mining"),
    (4, "Input to Foundation Model (Trained AI/ML Model)"),
];

pub static IND: Names = &[(0, "Opt-out"), (1, "Opt-in"), (2, "Unspecified")];

/// Byte sizes for the various EXIF format types below.
pub static FORMAT_SIZE: &[Option<i64>] = &[
    None,
    Some(1),
    Some(1),
    Some(2),
    Some(4),
    Some(8),
    Some(1),
    Some(1),
    Some(2),
    Some(4),
    Some(8),
    Some(4),
    Some(8),
    Some(4),
    Some(2),
    Some(8),
    Some(8),
    Some(8),
    Some(8),
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    None,
    Some(1),
];

/// TIFF Compression values (values with format "Xxxxx XXX Compressed" are used to identify RAW file types)
pub static COMPRESSION: Names = &[
    (1, "Uncompressed"),
    (2, "CCITT 1D"),
    (3, "T4/Group 3 Fax"),
    (4, "T6/Group 4 Fax"),
    (5, "LZW"),
    (6, "JPEG (old-style)"),
    (7, "JPEG"),
    (8, "Adobe Deflate"),
    (9, "JBIG B&W or VC-5"),
    (10, "JBIG Color"),
    (99, "JPEG"),
    (262, "Kodak 262"),
    (32766, "NeXt or Sony ARW Compressed 2"),
    (32767, "Sony ARW Compressed"),
    (32769, "Packed RAW"),
    (32770, "Samsung SRW Compressed"),
    (32771, "CCIRLEW"),
    (32772, "Samsung SRW Compressed 2"),
    (32773, "PackBits"),
    (32809, "Thunderscan"),
    (32867, "Kodak KDC Compressed"),
    (32895, "IT8CTPAD"),
    (32896, "IT8LW"),
    (32897, "IT8MP"),
    (32898, "IT8BL"),
    (32908, "PixarFilm"),
    (32909, "PixarLog"),
    (32946, "Deflate"),
    (32947, "DCS"),
    (33003, "Aperio JPEG 2000 YCbCr"),
    (33005, "Aperio JPEG 2000 RGB"),
    (34661, "JBIG"),
    (34676, "SGILog"),
    (34677, "SGILog24"),
    (34712, "JPEG 2000"),
    (34713, "Nikon NEF Compressed"),
    (34715, "JBIG2 TIFF FX"),
    (34718, "Microsoft Document Imaging (MDI) Binary Level Codec"),
    (34719, "Microsoft Document Imaging (MDI) Progressive Transform Codec"),
    (34720, "Microsoft Document Imaging (MDI) Vector"),
    (34887, "ESRI Lerc"),
    (34892, "Lossy JPEG"),
    (34925, "LZMA2"),
    (34926, "Zstd (old)"),
    (34927, "WebP (old)"),
    (34933, "PNG"),
    (34934, "JPEG XR"),
    (50000, "Zstd"),
    (50001, "WebP"),
    (50002, "JPEG XL (old)"),
    (52546, "JPEG XL"),
    (65000, "Kodak DCR Compressed"),
    (65535, "Pentax PEF Compressed"),
];

/// Hash to look up EXIF format numbers by name (format types are all lower case)
pub static FORMAT_NUMBER: &[(&str, i64)] = &[
    ("binary", 7),
    ("complex", 15),
    ("double", 12),
    ("float", 11),
    ("ifd", 13),
    ("ifd64", 18),
    ("int16s", 8),
    ("int16u", 3),
    ("int32s", 9),
    ("int32u", 4),
    ("int64s", 17),
    ("int64u", 16),
    ("int8s", 6),
    ("int8u", 1),
    ("rational64s", 10),
    ("rational64u", 5),
    ("string", 2),
    ("undef", 7),
    ("unicode", 14),
    ("utf8", 129),
];

/// Lookup for integer format strings.
pub static INT_FORMAT: &[(&str, i64)] = &[
    ("ifd", 13),
    ("ifd64", 18),
    ("int16s", 8),
    ("int16u", 3),
    ("int32s", 9),
    ("int32u", 4),
    ("int64s", 17),
    ("int64u", 16),
    ("int8s", 6),
    ("int8u", 1),
];

/// Some information may be stored in different IFD's with the same meaning. Use this lookup to decide when we should
/// delete information that is stored in another IFD when we write it to the preferred IFD.
pub static CROSS_DELETE: TextNames = &[("ExifIFD", "IFD0"), ("IFD0", "ExifIFD")];

/// Mandatory tag default values.
pub static MANDATORY: &[(&str, Names)] = &[
    ("ExifIFD", &[(36864, "0232"), (37121, "1 2 3 0"), (40961, "65535")]),
    ("GPS", &[(0, "2 3 0 0")]),
    ("IFD0", &[(531, "1")]),
    ("IFD1", &[(259, "6"), (282, "72"), (283, "72"), (296, "2")]),
    ("InteropIFD", &[(2, "0100")]),
];

/// EXIF Composite tags (plus other more general Composite tags)
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("Aperture", "", &[
            Desire(&[(0, "FNumber"), (1, "ApertureValue")]),
            RawConv(|v, cx| when(cx.val[0].truthy() || cx.val[1].truthy(), v)),
            ValueConv(|_, cx| cx.val[0].truthy_or(&cx.val[1])),
            PrintConv(|v, _| print_f_number(v)),
        ]),
        key("BlueBalance", "", &[
            Group2("Camera"),
            Desire(&[
                (0, "WB_RGGBLevels"),
                (1, "WB_RGBGLevels"),
                (2, "WB_RBGGLevels"),
                (3, "WB_GRBGLevels"),
                (4, "WB_GRGBLevels"),
                (5, "WB_GBRGLevels"),
                (6, "WB_RGBLevels"),
                (7, "WB_GRBLevels"),
                (8, "WB_RBLevels"),
                (9, "WBBlueLevel"),
                (10, "WBGreenLevel"),
            ]),
            ValueConv(|_, cx| red_blue_balance(true, &cx.val.to_vec())),
            PrintConv(|v, _| int(v * 1e6 + 0.5) * 1e-6),
        ]),
        key("CFAPattern", "", &[
            Require(&[(0, "CFARepeatPatternDim"), (1, "CFAPattern2")]),
            ValueConv(|_, cx| {
                let a = cx.val[0].split(" ");
                let b = cx.val[1].split(" ");
                if !(a.len() == 2 && num_eq(Value::from(b.len()), &a[0] * &a[1])) {
                    return "?".into();
                }
                cat![a[0], " ", a[1], " ", b.join(" ")]
            }),
            PrintConv(|v, _| print_cfa_pattern(v)),
        ]),
        key("CircleOfConfusion", "", &[
            Group2("Camera"),
            Require(&[(0, "ScaleFactor35efl")]),
            ValueConv(|v, _| sqrt(24 * 24 + 36 * 36) / (v * 1440)),
            PrintConv(|v, _| sprintf!("%.3f mm", v)),
        ]),
        key("DOF", "", &[
            Description("Depth Of Field"),
            Require(&[(0, "FocalLength"), (1, "Aperture"), (2, "CircleOfConfusion")]),
            Desire(&[
                (3, "FocusDistance"),
                (4, "SubjectDistance"),
                (5, "ObjectDistance"),
                (6, "ApproximateFocusDistance"),
                (7, "FocusDistanceLower"),
                (8, "FocusDistanceUpper"),
            ]),
            ValueConv(|_, cx| {
                let val = cx.val.map(to_float);
                let (mut d, f) = (val[3].clone(), val[0].clone());
                if d.is_defined() {
                    if !d.truthy() {
                        d = 1e10.into();
                    }
                } else {
                    d = val[4].truthy_or(&val[5]).truthy_or(&val[6]);
                    if d.is_undef() {
                        if !(val[7].is_defined() && val[8].is_defined()) {
                            return Undef;
                        }
                        d = (&val[7] + &val[8]) / 2;
                    }
                }
                if !(f.truthy() && val[2].truthy()) {
                    return 0.into();
                }
                let t = &val[1] * &val[2] * (&d * 1000 - &f) / (&f * &f);
                let mut v = list![&d / (1 + &t), &d / (1 - &t)];
                if v[1] < 0 {
                    v[1] = 0.into();
                }
                v.join(" ")
            }),
            PrintConv(depth_of_field),
        ]),
        key("DateTimeOriginal", "", &[
            Condition(|cx| cx.value_of("DateTimeOriginal").is_undef()),
            Description("Date/Time Original"),
            Group2("Time"),
            Desire(&[(0, "DateTimeCreated"), (1, "DateCreated"), (2, "TimeCreated")]),
            RawConv(|v, cx| when(cx.val[1].truthy() && cx.val[2].truthy(), v)),
            ValueConv(|_, cx| {
                if cx.val[0].truthy() && cx.val[0].contains(" ") {
                    return cx.val[0].clone();
                }
                cat![cx.val[1], " ", cx.val[2]]
            }),
            PrintConv(print_date),
        ]),
        key("FOV", "", &[
            Description("Field Of View"),
            Require(&[(0, "FocalLength"), (1, "ScaleFactor35efl")]),
            Desire(&[(2, "FocusDistance")]),
            ValueConv(field_of_view),
            PrintConv(|v, _| {
                let v = v.words();
                let mut str = sprintf!("%.1f deg", v[0]);
                if v[1].truthy() {
                    str = cat![str, sprintf!(" (%.2f m)", v[1])];
                }
                str
            }),
        ]),
        key("FocalLength35efl", "", &[
            Description("Focal Length 35mm Equiv"),
            Group2("Camera"),
            Require(&[(0, "FocalLength")]),
            Desire(&[(1, "ScaleFactor35efl")]),
            ValueConv(|_, cx| {
                cx.val = cx.val.map(to_float); // (these are also used below)
                cx.val[0].truthy_or(0) * cx.val[1].truthy_or(1)
            }),
            PrintConv(|v, cx| {
                if cx.val[1].truthy() {
                    sprintf!("%.1f mm (35 mm equivalent: %.1f mm)", cx.val[0], v)
                } else {
                    sprintf!("%.1f mm", v)
                }
            }),
        ]),
        key("GPSPosition", "", &[
            Group2("Location"),
            Priority(0),
            Protected(1),
            Require(&[(0, "GPSLatitude"), (1, "GPSLongitude")]),
            IsWritable,
            WriteAlso(&[
                ("GPSLatitude", |v, _| if v.is_defined() { re!("(.*) ").find(v, 1) } else { Undef }),
                ("GPSLatitudeRef", |v, _| {
                    if v.is_defined() && let Some(c) = re!("(-?)(.*?) ").captures(v) {
                        Value::from(if c[1].truthy() { "S" } else { "N" })
                    } else {
                        Undef
                    }
                }),
                ("GPSLongitude", |v, _| if v.is_defined() { re!(" (.*)$").find(v, 1) } else { Undef }),
                ("GPSLongitudeRef", |v, _| {
                    if v.is_defined() && let Some(c) = re!(" (-?)").captures(v) {
                        Value::from(if c[1].truthy() { "W" } else { "E" })
                    } else {
                        Undef
                    }
                }),
            ]),
            ValueConv(|_, cx| {
                if cx.val[0].len() != 0 || cx.val[1].len() != 0 { cat![cx.val[0], " ", cx.val[1]] } else { Undef }
            }),
            PrintConv(|_, cx| cat![cx.prt[0], ", ", cx.prt[1]]),
            PrintConvInv(gps_position_inv),
        ]),
        key("HyperfocalDistance", "", &[
            Group2("Camera"),
            Require(&[(0, "FocalLength"), (1, "Aperture"), (2, "CircleOfConfusion")]),
            ValueConv(|_, cx| {
                let val = cx.val.map(to_float);
                if !(val[1].truthy() && val[2].truthy()) {
                    return "inf".into();
                }
                &val[0] * &val[0] / (&val[1] * &val[2] * 1000)
            }),
            PrintConv(|v, _| sprintf!("%.2f m", v)),
        ]),
        key("ImageSize", "", &[
            Require(&[(0, "ImageWidth"), (1, "ImageHeight")]),
            Desire(&[(2, "ExifImageWidth"), (3, "ExifImageHeight"), (4, "RawImageCroppedSize")]),
            ValueConv(|_, cx| {
                if cx.val[4].truthy() {
                    return cx.val[4].clone();
                }
                // the size in the EXIF data is only better for some raw formats based on TIFF
                if cx.val[2].truthy() && cx.val[3].truthy() && re!("^(CR2|Canon 1D RAW|IIQ|EIP)$").is_match(cx.get("TIFF_TYPE")) {
                    return cat![cx.val[2], " ", cx.val[3]];
                }
                match (float(&cx.val[0]), float(&cx.val[1])) {
                    (Some(width), Some(height)) => cat![width, " ", height],
                    _ => Undef,
                }
            }),
            PrintConv(|v, _| v.tr(" ", "x", "")),
        ]),
        key("JpgFromRaw", "", &[
            Group0("EXIF"),
            Group1("SubIFD"),
            Group2("Preview"),
            Require(&[(0, "JpgFromRawStart"), (1, "JpgFromRawLength")]),
            IsWritable,
            WriteGroup("All"),
            WriteCheck(|v, cx| cx.check_image(v)),
            DelCheck(|_, cx| {
                // (can't be deleted, so it becomes empty)
                cx.new_value = Some("".into());
                Undef
            }),
            WriteAlso(&[
                ("JpgFromRawLength", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
                ("JpgFromRawStart", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
            ]),
            RawConv(|v, cx| cx.image(v, "JpgFromRaw")),
        ]),
        key("LensID", "", &[
            Group2("Camera"),
            Require(&[(0, "LensType")]),
            Desire(&[
                (1, "FocalLength"),
                (2, "MaxAperture"),
                (3, "MaxApertureValue"),
                (4, "MinFocalLength"),
                (5, "MaxFocalLength"),
                (6, "LensModel"),
                (7, "LensFocalRange"),
                (8, "LensSpec"),
                (9, "LensType2"),
                (10, "LensType3"),
                (11, "LensFocalLength"),
                (12, "RFLensType"),
            ]),
            RawConv(lens_id_source),
            ValueConv(|v, _| v.clone()),
            PrintConv(lens_id),
        ]),
        key("LensID-2", "LensID", &[
            Group2("Camera"),
            Desire(&[(0, "LensModel"), (1, "Lens"), (2, "XMP-aux:LensID"), (3, "Make")]),
            Inhibit(&[(4, "Composite:LensID")]),
            RawConv(|v, cx| {
                if cx.val[2].is_defined() && cx.val[3].is_defined() {
                    return Undef;
                }
                if cx.val[0].is_defined() && re!(r"(mm|\d/F)").is_match(&cx.val[0]) {
                    return v.clone();
                }
                if cx.val[1].is_defined() && re!(r"(mm|\d/F)").is_match(&cx.val[1]) {
                    return v.clone();
                }
                Undef
            }),
            ValueConv(|_, cx| {
                if cx.val[0].is_defined() && re!(r"(mm|\d/F)").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                cx.val[1].clone()
            }),
            PrintConv(|v, _| {
                let v = re!(r"(\d)/F").replace(v, "$1mm F");
                let v = re!("mmF").replace(v, "mm F");
                let v = re!(r"(\d) mm").replace(v, "$1mm");
                re!(" - ").replace(v, "-")
            }),
        ]),
        key("LightValue", "", &[
            Require(&[(0, "Aperture"), (1, "ShutterSpeed"), (2, "ISO")]),
            ValueConv(|_, cx| calculate_lv(&mut [cx.val[0].clone(), cx.val[1].clone(), cx.prt[2].clone()])),
            PrintConv(|v, _| sprintf!("%.1f", v)),
        ]),
        key("Megapixels", "", &[
            Require(&[(0, "ImageSize")]),
            ValueConv(|v, _| {
                let d = re!(r"\d+").find_all(v);
                &d[0] * &d[1] / 1000000
            }),
            PrintConv(|v, _| {
                sprintf!(
                    "%.*f",
                    if v >= 1 {
                        1.into()
                    } else {
                        Value::from(if v >= 0.001 { 3 } else { 6 })
                    },
                    v,
                )
            }),
        ]),
        key("OtherImage", "", &[
            Group0("EXIF"),
            Group1("SubIFD"),
            Group2("Preview"),
            Require(&[(0, "OtherImageStart"), (1, "OtherImageLength")]),
            Desire(&[(2, "OtherImageStart (1)"), (3, "OtherImageLength (1)")]),
            IsWritable,
            WriteGroup("All"),
            WriteCheck(|v, cx| cx.check_image(v)),
            DelCheck(|_, cx| {
                // (can't be deleted, so it becomes empty)
                cx.new_value = Some("".into());
                Undef
            }),
            WriteAlso(&[
                ("OtherImageLength", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
                ("OtherImageStart", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
            ]),
            RawConv(|v, cx| {
                more_images(v, cx);
                cx.image(v, "OtherImage")
            }),
        ]),
        key("PreviewImage", "", &[
            Group0("EXIF"),
            Group1("SubIFD"),
            Group2("Preview"),
            Require(&[(0, "PreviewImageStart"), (1, "PreviewImageLength")]),
            Desire(&[(2, "PreviewImageValid"), (3, "PreviewImageStart (1)"), (4, "PreviewImageLength (1)")]),
            IsWritable,
            WriteGroup("All"),
            WriteCheck(|v, cx| cx.check_image(v)),
            DelCheck(|_, cx| {
                // (can't be deleted, so it becomes empty)
                cx.new_value = Some("".into());
                Undef
            }),
            WriteAlso(&[
                ("PreviewImageLength", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
                ("PreviewImageStart", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
                ("PreviewImageValid", |v, _| {
                    if v.is_defined() {
                        Value::from(if v.len() != 0 { 1 } else { 0 })
                    } else {
                        Value::bool(false)
                    }
                }),
            ]),
            RawConv(preview_image),
        ]),
        key("PreviewImageSize", "", &[
            Require(&[(0, "PreviewImageWidth"), (1, "PreviewImageHeight")]),
            ValueConv(|_, cx| cat![cx.val[0], "x", cx.val[1]]),
        ]),
        key("PreviewJXL", "", &[
            Group0("EXIF"),
            Group1("SubIFD"),
            Group2("Preview"),
            Require(&[(0, "PreviewJXLStart"), (1, "PreviewJXLLength")]),
            Desire(&[(2, "PreviewJXLStart (1)"), (3, "PreviewJXLLength (1)")]),
            RawConv(preview_jxl),
        ]),
        key("RedBalance", "", &[
            Group2("Camera"),
            Desire(&[
                (0, "WB_RGGBLevels"),
                (1, "WB_RGBGLevels"),
                (2, "WB_RBGGLevels"),
                (3, "WB_GRBGLevels"),
                (4, "WB_GRGBLevels"),
                (5, "WB_GBRGLevels"),
                (6, "WB_RGBLevels"),
                (7, "WB_GRBLevels"),
                (8, "WB_RBLevels"),
                (9, "WBRedLevel"),
                (10, "WBGreenLevel"),
            ]),
            ValueConv(|_, cx| red_blue_balance(false, &cx.val.to_vec())),
            PrintConv(|v, _| int(v * 1e6 + 0.5) * 1e-6),
        ]),
        key("ScaleFactor35efl", "", &[
            Description("Scale Factor To 35 mm Equivalent"),
            Group2("Camera"),
            Desire(&[
                (0, "FocalLength"),
                (1, "FocalLengthIn35mmFormat"),
                (2, "Composite:DigitalZoom"),
                (3, "FocalPlaneDiagonal"),
                (4, "SensorSize"),
                (5, "FocalPlaneXSize"),
                (6, "FocalPlaneYSize"),
                (7, "FocalPlaneResolutionUnit"),
                (8, "FocalPlaneXResolution"),
                (9, "FocalPlaneYResolution"),
                (10, "ExifImageWidth"),
                (11, "ExifImageHeight"),
                (12, "CanonImageWidth"),
                (13, "CanonImageHeight"),
                (14, "ImageWidth"),
                (15, "ImageHeight"),
            ]),
            ValueConv(|_, cx| calc_scale_factor_35efl(cx.et, &cx.val.to_vec())),
            PrintConv(|v, _| sprintf!("%.1f", v)),
        ]),
        key("ShutterSpeed", "", &[
            Desire(&[(0, "ExposureTime"), (1, "ShutterSpeedValue"), (2, "BulbDuration")]),
            ValueConv(|_, cx| {
                if cx.val[2].truthy() && cx.val[2] > 0 {
                    cx.val[2].clone()
                } else if cx.val[0].is_defined() {
                    cx.val[0].clone()
                } else {
                    cx.val[1].clone()
                }
            }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        key("SubSecCreateDate", "", &[
            Description("Create Date"),
            Group2("Time"),
            Require(&[(0, "EXIF:CreateDate")]),
            Desire(&[(1, "EXIF:SubSecTimeDigitized"), (2, "EXIF:OffsetTimeDigitized")]),
            IsWritable,
            NoShift,
            WriteAlso(&[
                ("EXIF:CreateDate", |v, _| {
                    if v.truthy() { re!(r"^(\d{4}:\d{2}:\d{2} \d{2}:\d{2}:\d{2})").find(v, 1) } else { Undef }
                }),
                ("EXIF:OffsetTimeDigitized", |v, _| {
                    if v.truthy() && let Some(c) = re!(r"([-+]\d{2}:\d{2}|Z)$").captures(v) {
                        if c[1] == "Z" { "+00:00".into() } else { c[1].clone() }
                    } else {
                        Undef
                    }
                }),
                ("EXIF:SubSecTimeDigitized", |v, _| if v.truthy() { re!(r"\.(\d+)").find(v, 1) } else { Undef }),
            ]),
            RawConv(sub_sec_date),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("SubSecDateTimeOriginal", "", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Require(&[(0, "EXIF:DateTimeOriginal")]),
            Desire(&[(1, "EXIF:SubSecTimeOriginal"), (2, "EXIF:OffsetTimeOriginal")]),
            IsWritable,
            NoShift,
            WriteAlso(&[
                ("EXIF:DateTimeOriginal", |v, _| {
                    if v.truthy() { re!(r"^(\d{4}:\d{2}:\d{2} \d{2}:\d{2}:\d{2})").find(v, 1) } else { Undef }
                }),
                ("EXIF:OffsetTimeOriginal", |v, _| {
                    if v.truthy() && let Some(c) = re!(r"([-+]\d{2}:\d{2}|Z)$").captures(v) {
                        if c[1] == "Z" { "+00:00".into() } else { c[1].clone() }
                    } else {
                        Undef
                    }
                }),
                ("EXIF:SubSecTimeOriginal", |v, _| if v.truthy() { re!(r"\.(\d+)").find(v, 1) } else { Undef }),
            ]),
            RawConv(sub_sec_date),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("SubSecModifyDate", "", &[
            Description("Modify Date"),
            Group2("Time"),
            Require(&[(0, "EXIF:ModifyDate")]),
            Desire(&[(1, "EXIF:SubSecTime"), (2, "EXIF:OffsetTime")]),
            IsWritable,
            NoShift,
            WriteAlso(&[
                ("EXIF:ModifyDate", |v, _| {
                    if v.truthy() { re!(r"^(\d{4}:\d{2}:\d{2} \d{2}:\d{2}:\d{2})").find(v, 1) } else { Undef }
                }),
                ("EXIF:OffsetTime", |v, _| {
                    if v.truthy() && let Some(c) = re!(r"([-+]\d{2}:\d{2}|Z)$").captures(v) {
                        if c[1] == "Z" { "+00:00".into() } else { c[1].clone() }
                    } else {
                        Undef
                    }
                }),
                ("EXIF:SubSecTime", |v, _| if v.truthy() { re!(r"\.(\d+)").find(v, 1) } else { Undef }),
            ]),
            RawConv(sub_sec_date),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("ThumbnailImage", "", &[
            Group0("EXIF"),
            Group1("IFD1"),
            Group2("Preview"),
            Require(&[(0, "ThumbnailOffset"), (1, "ThumbnailLength")]),
            IsWritable,
            WriteGroup("All"),
            WriteCheck(|v, cx| cx.check_image(v)),
            WriteAlso(&[
                ("ThumbnailLength", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
                ("ThumbnailOffset", |v, _| when(v.is_defined(), 0xfeedfeedi64)),
            ]),
            RawConv(|v, cx| cx.image(v, "ThumbnailImage")),
        ]),
        key("ThumbnailTIFF", "", &[
            Group2("Preview"),
            Require(&[
                (0, "SubfileType"),
                (1, "Compression"),
                (2, "ImageWidth"),
                (3, "ImageHeight"),
                (4, "BitsPerSample"),
                (5, "PhotometricInterpretation"),
                (6, "StripOffsets"),
                (7, "SamplesPerPixel"),
                (8, "RowsPerStrip"),
                (9, "StripByteCounts"),
            ]),
            Desire(&[(10, "PlanarConfiguration"), (11, "Orientation")]),
            RawConv(|_, cx| {
                let Some((tiff, group0, group1)) = rebuild_tiff(cx) else {
                    cx.groups = [None, None];
                    return Undef;
                };
                cx.groups = [Some(group0), Some(group1)];
                binary(tiff)
            }),
        ]),
    ],
    ..TableDef::new("Exif::Composite")
};

pub static SUBFILE_TYPE: Lookup = Lookup {
    numbers: &[
        (0, "Full-resolution image"),
        (1, "Reduced-resolution image"),
        (2, "Single page of multi-page image"),
        (3, "Single page of multi-page reduced-resolution image"),
        (4, "Transparency mask"),
        (5, "Transparency mask of reduced-resolution image"),
        (6, "Transparency mask of multi-page image"),
        (7, "Transparency mask of reduced-resolution multi-page image"),
        (8, "Depth map"),
        (9, "Depth map of reduced-resolution image"),
        (16, "Enhanced image data"),
        (65537, "Alternate reduced-resolution image"),
        (65540, "Semantic Mask"),
        (4294967295, "invalid"),
    ],
    bits: Some(&[
        (0, "Reduced resolution"),
        (1, "Single page"),
        (2, "Transparency mask"),
        (3, "TIFF/IT final page"),
        (4, "TIFF-FX mixed raster content"),
    ]),
    ..Lookup::EMPTY
};

pub static PHOTOMETRIC_INTERPRETATION: Names = &[
    (0, "WhiteIsZero"),
    (1, "BlackIsZero"),
    (2, "RGB"),
    (3, "RGB Palette"),
    (4, "Transparency Mask"),
    (5, "CMYK"),
    (6, "YCbCr"),
    (8, "CIELab"),
    (9, "ICCLab"),
    (10, "ITULab"),
    (32803, "Color Filter Array"),
    (32844, "Pixar LogL"),
    (32845, "Pixar LogLuv"),
    (32892, "Sequential Color Filter"),
    (34892, "Linear Raw"),
    (51177, "Depth Map"),
    (52527, "Semantic Mask"),
];

pub static ORIENTATION: Names = &[
    (1, "Horizontal (normal)"),
    (2, "Mirror horizontal"),
    (3, "Rotate 180"),
    (4, "Mirror vertical"),
    (5, "Mirror horizontal and rotate 270 CW"),
    (6, "Rotate 90 CW"),
    (7, "Mirror horizontal and rotate 90 CW"),
    (8, "Rotate 270 CW"),
];

/// PrintConv for SampleFormat (0x153)
pub static SAMPLE_FORMAT: Names = &[
    (1, "Unsigned"),
    (2, "Signed"),
    (3, "Float"),
    (4, "Undefined"),
    (5, "Complex int"),
    (6, "Complex float"),
];

/// EXIF LightSource PrintConv values.
pub static LIGHT_SOURCE: Names = &[
    (0, "Unknown"),
    (1, "Daylight"),
    (2, "Fluorescent"),
    (3, "Tungsten (Incandescent)"),
    (4, "Flash"),
    (9, "Fine Weather"),
    (10, "Cloudy"),
    (11, "Shade"),
    (12, "Daylight Fluorescent"),
    (13, "Day White Fluorescent"),
    (14, "Cool White Fluorescent"),
    (15, "White Fluorescent"),
    (16, "Warm White Fluorescent"),
    (17, "Standard Light A"),
    (18, "Standard Light B"),
    (19, "Standard Light C"),
    (20, "D55"),
    (21, "D65"),
    (22, "D75"),
    (23, "D50"),
    (24, "ISO Studio Tungsten"),
    (25, "Daylight"),
    (26, "Day White"),
    (27, "Cool White"),
    (28, "White"),
    (29, "Warm White"),
    (30, "Daylight LED"),
    (31, "Day White LED"),
    (32, "Cool White LED"),
    (33, "White LED"),
    (34, "Warm White LED"),
    (255, "Other"),
];

/// EXIF Flash values.
pub static FLASH: Lookup = Lookup {
    numbers: &[
        (0, "No Flash"),
        (1, "Fired"),
        (5, "Fired, Return not detected"),
        (7, "Fired, Return detected"),
        (8, "On, Did not fire"),
        (9, "On, Fired"),
        (0xd, "On, Return not detected"),
        (0xf, "On, Return detected"),
        (0x10, "Off, Did not fire"),
        (0x14, "Off, Did not fire, Return not detected"),
        (0x18, "Auto, Did not fire"),
        (0x19, "Auto, Fired"),
        (0x1d, "Auto, Fired, Return not detected"),
        (0x1f, "Auto, Fired, Return detected"),
        (0x20, "No flash function"),
        (0x30, "Off, No flash function"),
        (0x41, "Fired, Red-eye reduction"),
        (0x45, "Fired, Red-eye reduction, Return not detected"),
        (0x47, "Fired, Red-eye reduction, Return detected"),
        (0x49, "On, Red-eye reduction"),
        (0x4d, "On, Red-eye reduction, Return not detected"),
        (0x4f, "On, Red-eye reduction, Return detected"),
        (0x50, "Off, Red-eye reduction"),
        (0x58, "Auto, Did not fire, Red-eye reduction"),
        (0x59, "Auto, Fired, Red-eye reduction"),
        (0x5d, "Auto, Fired, Red-eye reduction, Return not detected"),
        (0x5f, "Auto, Fired, Red-eye reduction, Return detected"),
    ],
    other: Some(flash_value),
    ..Lookup::EMPTY
};

/// Conversions for DNG OpcodeList tags.
pub static OPCODE_INFO: Lookup = Lookup {
    numbers: &[
        (1, "WarpRectilinear"),
        (2, "WarpFisheye"),
        (3, "FixVignetteRadial"),
        (4, "FixBadPixelsConstant"),
        (5, "FixBadPixelsList"),
        (6, "TrimBounds"),
        (7, "MapTable"),
        (8, "MapPolynomial"),
        (9, "GainMap"),
        (10, "DeltaPerRow"),
        (11, "DeltaPerColumn"),
        (12, "ScalePerRow"),
        (13, "ScalePerColumn"),
        (14, "WarpRectilinear2"),
    ],
    other: Some(print_opcode),
    ..Lookup::EMPTY
};

/// Main EXIF tag table.
pub static MAIN: TableDef = TableDef {
    groups: ["EXIF", "IFD0", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    write_group: "ExifIFD",
    more: &[("SET_GROUP1", Data::Int(1))],
    tags: &[
        tag(0x0001, "InteropIndex", &[
            Description("Interoperability Index"),
            Protected(1),
            Writable("string"),
            WriteGroup("InteropIFD"),
            PrintText(&[
                ("R03", "R03 - DCF option file (Adobe RGB)"),
                ("R98", "R98 - DCF basic file (sRGB)"),
                ("THM", "THM - DCF thumbnail file"),
            ]),
        ]),
        tag(0x0002, "InteropVersion", &[
            Description("Interoperability Version"),
            Protected(1),
            Writable("undef"),
            WriteGroup("InteropIFD"),
            Mandatory,
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
        ]),
        tag(0x000b, "ProcessingSoftware", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0x00fe, "SubfileType", &[
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
            DataMember("SubfileType"),
            RawConv(|v, cx| {
                if num_eq(v, v & 0x02) {
                    if v == 0 {
                        cx.set_priority_dir();
                    }
                    cx.set("PageCount", cx.get("PageCount").truthy_or(0) + 1);
                    if v == 2 || cx.get("PageCount") > 1 {
                        cx.set("MultiPage", 1);
                    }
                }
                cx.keep("SubfileType", v)
            }),
            PrintLookup(&SUBFILE_TYPE),
        ]),
        tag(0x00ff, "OldSubfileType", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            RawConv(|v, cx| {
                if v == 1 || v == 3 {
                    if v == 1 {
                        cx.set_priority_dir();
                    }
                    cx.set("PageCount", cx.get("PageCount").truthy_or(0) + 1);
                    if v == 3 || cx.get("PageCount") > 1 {
                        cx.set("MultiPage", 1);
                    }
                }
                v.clone()
            }),
            PrintMap(&[
                (1, "Full-resolution image"),
                (2, "Reduced-resolution image"),
                (3, "Single page of multi-page image"),
            ]),
        ]),
        tag(0x0100, "ImageWidth", &[
            Group1("IFD1"),
            Priority(0),
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
        ]),
        tag(0x0101, "ImageHeight", &[Priority(0), Protected(1), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0x0102, "BitsPerSample", &[Priority(0), Protected(1), Count(-1), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x0103, "Compression", &[
            Priority(0),
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            DataMember("Compression"),
            Mandatory,
            RawConv(|v, cx| {
                identify_raw_file(cx, v);
                cx.keep("Compression", v)
            }),
            PrintMap(COMPRESSION),
        ]),
        tag(0x0106, "PhotometricInterpretation", &[
            Priority(0),
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(PHOTOMETRIC_INTERPRETATION),
        ]),
        tag(0x0107, "Thresholding", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[
                (1, "No dithering or halftoning"),
                (2, "Ordered dither or halftone"),
                (3, "Randomized dither"),
            ]),
        ]),
        tag(0x0108, "CellWidth", &[Protected(1), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x0109, "CellLength", &[Protected(1), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x010a, "FillOrder", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(1, "Normal"), (2, "Reversed")]),
        ]),
        tag(0x010d, "DocumentName", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0x010e, "ImageDescription", &[Priority(0), Writable("string"), WriteGroup("IFD0")]),
        tag(0x010f, "Make", &[
            Group2("Camera"),
            Writable("string"),
            WriteGroup("IFD0"),
            DataMember("Make"),
            RawConv(|v, cx| {
                let v = re!(r"\s+$").replace(v, "");
                cx.keep("Make", v)
            }),
        ]),
        tag(0x0110, "Model", &[
            Description("Camera Model Name"),
            Group2("Camera"),
            Writable("string"),
            WriteGroup("IFD0"),
            DataMember("Model"),
            RawConv(|v, cx| {
                let v = re!(r"\s+$").replace(v, "");
                cx.keep("Model", v)
            }),
        ]),
        choice(id(0x0111), &[
            info("StripOffsets", &[
                Condition(|cx| {
                    cx.get("TIFF_TYPE") == "MRW"
                        && cx.get("DIR_NAME") == "IFD0"
                        && cx.model().starts_with("DiMAGE A200")
                }),
                ByteOrder("LittleEndian"),
                IsImageData,
                IsOffset,
                OffsetPair(279),
                ValueConv(|v, _| {
                    let v = unpack("N*", pack!("V*", v.words())).join(" ");
                    binary(v)
                }),
            ]),
            info("OtherImageStart", &[
                Condition(|cx| cx.get("Compression").truthy() && cx.get("Compression") == "34892"),
                DataTag("OtherImage"),
                IsImageData,
                IsOffset,
                OffsetPair(279),
            ]),
            info("EmbeddedJXLStart", &[
                Condition(|cx| {
                    cx.get("Compression").truthy() && cx.get("Compression") == "52546" && cx.get("SubfileType") == "0"
                }),
                DataTag("EmbeddedJXL"),
                IsImageData,
                IsOffset,
                OffsetPair(279),
            ]),
            info("PreviewJXLStart", &[
                Condition(|cx| cx.get("Compression").truthy() && cx.get("Compression") == "52546"),
                DataTag("PreviewJXL"),
                IsImageData,
                IsOffset,
                OffsetPair(279),
            ]),
            info("StripOffsets", &[
                Condition(|cx| {
                    !(cx.get("TIFF_TYPE") == "CR2" && cx.get("DIR_NAME") == "IFD0")
                        && !(re!("^(DNG|TIFF)$").is_match(cx.get("TIFF_TYPE"))
                            && cx.get("Compression") == "7"
                            && cx.get("SubfileType") != "0")
                        && !(cx.get("TIFF_TYPE") == "APP1" && cx.get("DIR_NAME") == "IFD2")
                }),
                IsImageData,
                IsOffset,
                OffsetPair(279),
                ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
            ]),
            info("PreviewImageStart", &[
                Condition(|cx| cx.get("TIFF_TYPE") == "CR2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD0"),
                DataTag("PreviewImage"),
                IsOffset,
                OffsetPair(279),
            ]),
            info("PreviewImageStart", &[
                Condition(|cx| cx.get("DIR_NAME") != "SubIFD2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("All"),
                DataTag("PreviewImage"),
                IsOffset,
                OffsetPair(279),
            ]),
            info("JpgFromRawStart", &[
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD2"),
                DataTag("JpgFromRaw"),
                IsImageData,
                IsOffset,
                OffsetPair(279),
            ]),
        ]),
        tag(0x0112, "Orientation", &[Priority(0), Writable("int16u"), WriteGroup("IFD0"), PrintMap(ORIENTATION)]),
        tag(0x0115, "SamplesPerPixel", &[Priority(0), Protected(1), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x0116, "RowsPerStrip", &[Priority(0), Protected(1), Writable("int32u"), WriteGroup("IFD0")]),
        choice(id(0x0117), &[
            info("StripByteCounts", &[
                Condition(|cx| {
                    cx.get("TIFF_TYPE") == "MRW"
                        && cx.get("DIR_NAME") == "IFD0"
                        && cx.model().starts_with("DiMAGE A200")
                }),
                ByteOrder("LittleEndian"),
                OffsetPair(273),
                ValueConv(|v, _| {
                    let v = unpack("N*", pack!("V*", v.words())).join(" ");
                    binary(v)
                }),
            ]),
            info("OtherImageLength", &[
                Condition(|cx| cx.get("Compression").truthy() && cx.get("Compression") == "34892"),
                DataTag("OtherImage"),
                OffsetPair(273),
            ]),
            info("EmbeddedJXLLength", &[
                Condition(|cx| {
                    cx.get("Compression").truthy() && cx.get("Compression") == "52546" && cx.get("SubfileType") == "0"
                }),
                DataTag("EmbeddedJXL"),
                OffsetPair(273),
            ]),
            info("PreviewJXLLength", &[
                Condition(|cx| cx.get("Compression").truthy() && cx.get("Compression") == "52546"),
                DataTag("PreviewJXL"),
                OffsetPair(273),
            ]),
            info("StripByteCounts", &[
                Condition(|cx| {
                    !(cx.get("TIFF_TYPE") == "CR2" && cx.get("DIR_NAME") == "IFD0")
                        && !(re!("^(DNG|TIFF)$").is_match(cx.get("TIFF_TYPE"))
                            && cx.get("Compression") == "7"
                            && cx.get("SubfileType") != "0")
                        && !(cx.get("TIFF_TYPE") == "APP1" && cx.get("DIR_NAME") == "IFD2")
                }),
                OffsetPair(273),
                ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
            ]),
            info("PreviewImageLength", &[
                Condition(|cx| cx.get("TIFF_TYPE") == "CR2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD0"),
                DataTag("PreviewImage"),
                OffsetPair(273),
            ]),
            info("PreviewImageLength", &[
                Condition(|cx| cx.get("DIR_NAME") != "SubIFD2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("All"),
                DataTag("PreviewImage"),
                OffsetPair(273),
            ]),
            info("JpgFromRawLength", &[
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD2"),
                DataTag("JpgFromRaw"),
                OffsetPair(273),
            ]),
        ]),
        tag(0x0118, "MinSampleValue", &[Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x0119, "MaxSampleValue", &[Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x011a, "XResolution", &[Priority(0), Writable("rational64u"), WriteGroup("IFD0"), Mandatory]),
        tag(0x011b, "YResolution", &[Priority(0), Writable("rational64u"), WriteGroup("IFD0"), Mandatory]),
        tag(0x011c, "PlanarConfiguration", &[
            Priority(0),
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(1, "Chunky"), (2, "Planar")]),
        ]),
        tag(0x011d, "PageName", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0x011e, "XPosition", &[Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0x011f, "YPosition", &[Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0x0120, "FreeOffsets", &[
            IsOffset,
            OffsetPair(289),
            ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
        ]),
        tag(0x0121, "FreeByteCounts", &[
            OffsetPair(288),
            ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
        ]),
        tag(0x0122, "GrayResponseUnit", &[
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(1, "0.1"), (2, "0.001"), (3, "0.0001"), (4, "1e-05"), (5, "1e-06")]),
        ]),
        tag(0x0123, "GrayResponseCurve", &[Binary]),
        tag(0x0124, "T4Options", &[PrintBits(&[
            (0, "2-Dimensional encoding"),
            (1, "Uncompressed"),
            (2, "Fill bits added"),
        ])]),
        tag(0x0125, "T6Options", &[PrintBits(&[(1, "Uncompressed")])]),
        tag(0x0128, "ResolutionUnit", &[
            Priority(0),
            Writable("int16u"),
            WriteGroup("IFD0"),
            Mandatory,
            PrintMap(&[(1, "None"), (2, "inches"), (3, "cm")]),
        ]),
        tag(0x0129, "PageNumber", &[Count(2), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x012c, "ColorResponseUnit", &[]),
        tag(0x012d, "TransferFunction", &[Binary, Protected(1), Count(768), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x0131, "Software", &[
            Writable("string"),
            WriteGroup("IFD0"),
            DataMember("Software"),
            RawConv(|v, cx| {
                let v = re!(r"\s+$").replace(v, "");
                cx.keep("Software", v)
            }),
        ]),
        tag(0x0132, "ModifyDate", &[
            Group2("Time"),
            Writable("string"),
            WriteGroup("IFD0"),
            Shift("Time"),
            Validate(|v, _| validate_exif_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x013b, "Artist", &[
            Group2("Author"),
            Writable("string"),
            WriteGroup("IFD0"),
            RawConv(|v, _| re!(r"\s+$").replace(v, "")),
        ]),
        tag(0x013c, "HostComputer", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0x013d, "Predictor", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[
                (1, "None"),
                (2, "Horizontal differencing"),
                (3, "Floating point"),
                (34892, "Horizontal difference X2"),
                (34893, "Horizontal difference X4"),
                (34894, "Floating point X2"),
                (34895, "Floating point X4"),
            ]),
        ]),
        tag(0x013e, "WhitePoint", &[Group2("Camera"), Count(2), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0x013f, "PrimaryChromaticities", &[Priority(0), Count(6), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0x0140, "ColorMap", &[Binary, Format("undef")]),
        tag(0x0141, "HalftoneHints", &[Count(2), Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x0142, "TileWidth", &[Protected(1), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0x0143, "TileLength", &[Protected(1), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0x0144, "TileOffsets", &[
            IsImageData,
            IsOffset,
            OffsetPair(325),
            ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
        ]),
        tag(0x0145, "TileByteCounts", &[
            OffsetPair(324),
            ValueConv(|v, _| if v.len() > 32 { binary(v) } else { v.clone() }),
        ]),
        tag(0x0146, "BadFaxLines", &[]),
        tag(0x0147, "CleanFaxData", &[PrintMap(&[(0, "Clean"), (1, "Regenerated"), (2, "Unclean")])]),
        tag(0x0148, "ConsecutiveBadFaxLines", &[]),
        choice(id(0x014a), &[
            info("SubIFD", &[
                DataCondition(is_sub_ifd),
                Group1("SubIFD"),
                SubDirectory(&SubDir { start: Some(Start::Offset(0)), max_subdirs: Some(10), ..SubDir::new() }),
                SubIfd(1),
            ]),
            info("A100DataOffset", &[
                Protected(2),
                WriteGroup("IFD0"),
                DataMember("A100DataOffset"),
                IsOffset,
                RawConv(|v, cx| cx.keep("A100DataOffset", v)),
            ]),
        ]),
        tag(0x014c, "InkSet", &[Writable("int16u"), WriteGroup("IFD0"), PrintMap(&[(1, "CMYK"), (2, "Not CMYK")])]),
        tag(0x014d, "InkNames", &[]),
        tag(0x014e, "NumberofInks", &[]),
        tag(0x0150, "DotRange", &[]),
        tag(0x0151, "TargetPrinter", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0x0152, "ExtraSamples", &[PrintMap(&[
            (0, "Unspecified"),
            (1, "Associated Alpha"),
            (2, "Unassociated Alpha"),
        ])]),
        tag(0x0153, "SampleFormat", &[
            WriteGroup("SubIFD"),
            PrintConvs(&[
                Conv::Map(SAMPLE_FORMAT),
                Conv::Map(SAMPLE_FORMAT),
                Conv::Map(SAMPLE_FORMAT),
                Conv::Map(SAMPLE_FORMAT),
            ]),
        ]),
        tag(0x0154, "SMinSampleValue", &[]),
        tag(0x0155, "SMaxSampleValue", &[]),
        tag(0x0156, "TransferRange", &[]),
        tag(0x0157, "ClipPath", &[]),
        tag(0x0158, "XClipPathUnits", &[]),
        tag(0x0159, "YClipPathUnits", &[]),
        tag(0x015a, "Indexed", &[PrintMap(&[(0, "Not indexed"), (1, "Indexed")])]),
        tag(0x015b, "JPEGTables", &[Binary]),
        tag(0x015f, "OPIProxy", &[PrintMap(&[
            (0, "Higher resolution image does not exist"),
            (1, "Higher resolution image exists"),
        ])]),
        tag(0x0190, "GlobalParametersIFD", &[
            Group1("GlobParamIFD"),
            SubDirectory(&SubDir {
                dir_name: "GlobParamIFD",
                start: Some(Start::Offset(0)),
                max_subdirs: Some(1),
                ..SubDir::new()
            }),
            SubIfd(1),
        ]),
        tag(0x0191, "ProfileType", &[PrintMap(&[(0, "Unspecified"), (1, "Group 3 FAX")])]),
        tag(0x0192, "FaxProfile", &[PrintMap(&[
            (0, "Unknown"),
            (1, "Minimal B&W lossless, S"),
            (2, "Extended B&W lossless, F"),
            (3, "Lossless JBIG B&W, J"),
            (4, "Lossy color and grayscale, C"),
            (5, "Lossless color and grayscale, L"),
            (6, "Mixed raster content, M"),
            (7, "Profile T"),
            (255, "Multi Profiles"),
        ])]),
        tag(0x0193, "CodingMethods", &[PrintBits(&[
            (0, "Unspecified compression"),
            (1, "Modified Huffman"),
            (2, "Modified Read"),
            (3, "Modified MR"),
            (4, "JBIG"),
            (5, "Baseline JPEG"),
            (6, "JBIG color"),
        ])]),
        tag(0x0194, "VersionYear", &[]),
        tag(0x0195, "ModeNumber", &[]),
        tag(0x01b1, "Decode", &[]),
        tag(0x01b2, "DefaultImageColor", &[]),
        tag(0x01b3, "T82Options", &[]),
        tag(0x01b5, "JPEGTables", &[Binary]),
        tag(0x0200, "JPEGProc", &[PrintMap(&[(1, "Baseline"), (14, "Lossless")])]),
        choice(id(0x0201), &[
            info("ThumbnailOffset", &[
                Condition(is_thumbnail),
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD1"),
                DataTag("ThumbnailImage"),
                IsOffset,
                OffsetPair(514),
                WriteCondition(|cx| {
                    cx.get("FILE_TYPE") != "TIFF" || re!("^(CR2|ARW|SR2|PEF)$").is_match(cx.get("TIFF_TYPE"))
                }),
            ]),
            info("ThumbnailOffset", &[
                Condition(|cx| cx.get("DIR_NAME") == "IFD0" && re!("^(MRW|NRW)$").is_match(cx.get("TIFF_TYPE"))),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD0"),
                DataTag("ThumbnailImage"),
                IsOffset,
                OffsetPair(514),
                WrongBase(|_, cx| when(cx.model().starts_with("DiMAGE A200"), cx.get("MRW_WrongBase"))),
            ]),
            info("ThumbnailOffset", &[
                Condition(|cx| {
                    cx.get("TIFF_TYPE") == "SRW" && cx.get("DIR_NAME") == "SubIFD" && cx.path.iter().nth_back(1).is_some_and(|d| d == "IFD1")
                }),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD"),
                DataTag("ThumbnailImage"),
                IsOffset,
                OffsetPair(514),
            ]),
            info("PreviewImageStart", &[
                Condition(|cx| cx.get("DIR_NAME") == "MakerNotes"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("MakerNotes"),
                DataTag("PreviewImage"),
                IsOffset,
                OffsetPair(514),
            ]),
            info("PreviewImageStart", &[
                Condition(|cx| cx.get("DIR_NAME") == "IFD0" && re!("^(ARW|SR2)$").is_match(cx.get("TIFF_TYPE"))),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD0"),
                DataTag("PreviewImage"),
                IsOffset,
                OffsetPair(514),
            ]),
            info("JpgFromRawStart", &[
                Condition(|cx| cx.get("DIR_NAME") == "SubIFD"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD"),
                DataTag("JpgFromRaw"),
                IsImageData,
                IsOffset,
                OffsetPair(514),
            ]),
            info("JpgFromRawStart", &[
                Condition(|cx| cx.get("DIR_NAME") == "IFD2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD2"),
                DataTag("JpgFromRaw"),
                IsImageData,
                IsOffset,
                OffsetPair(514),
            ]),
            info("OtherImageStart", &[
                Condition(|cx| cx.get("DIR_NAME") == "SubIFD1"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD1"),
                DataTag("OtherImage"),
                IsImageData,
                IsOffset,
                OffsetPair(514),
            ]),
            info("OtherImageStart", &[
                Condition(|cx| cx.get("DIR_NAME") == "SubIFD2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD2"),
                DataTag("OtherImage"),
                IsImageData,
                IsOffset,
                OffsetPair(514),
            ]),
            info("OtherImageStart", &[IsImageData, IsOffset, OffsetPair(514)]),
        ]),
        choice(id(0x0202), &[
            info("ThumbnailLength", &[
                Condition(|cx| {
                    cx.get("DIR_NAME") == "IFD1"
                        || cx.get("DIR_NAME") == "IFD0" && re!("^(RIFF|MOV)$").is_match(cx.get("FILE_TYPE"))
                }),
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD1"),
                DataTag("ThumbnailImage"),
                OffsetPair(513),
                WriteCondition(|cx| {
                    cx.get("FILE_TYPE") != "TIFF" || re!("^(CR2|ARW|SR2|PEF)$").is_match(cx.get("TIFF_TYPE"))
                }),
            ]),
            info("ThumbnailLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "IFD0" && re!("^(MRW|NRW)$").is_match(cx.get("TIFF_TYPE"))),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD0"),
                DataTag("ThumbnailImage"),
                OffsetPair(513),
            ]),
            info("ThumbnailLength", &[
                Condition(|cx| {
                    cx.get("TIFF_TYPE") == "SRW" && cx.get("DIR_NAME") == "SubIFD" && cx.path.iter().nth_back(1).is_some_and(|d| d == "IFD1")
                }),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD"),
                DataTag("ThumbnailImage"),
                OffsetPair(513),
            ]),
            info("PreviewImageLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "MakerNotes"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("MakerNotes"),
                DataTag("PreviewImage"),
                OffsetPair(513),
            ]),
            info("PreviewImageLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "IFD0" && re!("^(ARW|SR2)$").is_match(cx.get("TIFF_TYPE"))),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD0"),
                DataTag("PreviewImage"),
                OffsetPair(513),
            ]),
            info("JpgFromRawLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "SubIFD"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD"),
                DataTag("JpgFromRaw"),
                OffsetPair(513),
            ]),
            info("JpgFromRawLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "IFD2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("IFD2"),
                DataTag("JpgFromRaw"),
                OffsetPair(513),
            ]),
            info("OtherImageLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "SubIFD1"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD1"),
                DataTag("OtherImage"),
                OffsetPair(513),
            ]),
            info("OtherImageLength", &[
                Condition(|cx| cx.get("DIR_NAME") == "SubIFD2"),
                Permanent,
                Protected(2),
                Writable("int32u"),
                WriteGroup("SubIFD2"),
                DataTag("OtherImage"),
                OffsetPair(513),
            ]),
            info("OtherImageLength", &[OffsetPair(513)]),
        ]),
        tag(0x0203, "JPEGRestartInterval", &[]),
        tag(0x0205, "JPEGLosslessPredictors", &[]),
        tag(0x0206, "JPEGPointTransforms", &[]),
        tag(0x0207, "JPEGQTables", &[IsOffset, OffsetPair(-1)]),
        tag(0x0208, "JPEGDCTables", &[IsOffset, OffsetPair(-1)]),
        tag(0x0209, "JPEGACTables", &[IsOffset, OffsetPair(-1)]),
        tag(0x0211, "YCbCrCoefficients", &[
            Priority(0),
            Protected(1),
            Count(3),
            Writable("rational64u"),
            WriteGroup("IFD0"),
        ]),
        tag(0x0212, "YCbCrSubSampling", &[
            Priority(0),
            Protected(1),
            Count(2),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintText(jpeg::YCBCR_SUB_SAMPLING),
        ]),
        tag(0x0213, "YCbCrPositioning", &[
            Priority(0),
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            Mandatory,
            PrintMap(&[(1, "Centered"), (2, "Co-sited")]),
        ]),
        tag(0x0214, "ReferenceBlackWhite", &[Priority(0), Count(6), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0x022f, "StripRowCounts", &[]),
        tag(0x02bc, "ApplicationNotes", &[
            Binary,
            Protected(1),
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "XMP", ..SubDir::of(&xmp::MAIN) }),
        ]),
        tag(0x0303, "RenderingIntent", &[
            Format("int8u"),
            PrintMap(&[
                (0, "Perceptual"),
                (1, "Relative Colorimetric"),
                (2, "Saturation"),
                (3, "Absolute colorimetric"),
            ]),
        ]),
        tag(0x03e7, "USPTOMiscellaneous", &[]),
        tag(0x1000, "RelatedImageFileFormat", &[Protected(1), Writable("string"), WriteGroup("InteropIFD")]),
        tag(0x1001, "RelatedImageWidth", &[Protected(1), Writable("int16u"), WriteGroup("InteropIFD")]),
        tag(0x1002, "RelatedImageHeight", &[Protected(1), Writable("int16u"), WriteGroup("InteropIFD")]),
        tag(0x4746, "Rating", &[Avoid, Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x4747, "XP_DIP_XML", &[Format("undef"), ValueConv(|v, cx| cx.decode_order(v, "UCS2", "II"))]),
        tag(0x4748, "StitchInfo", &[SubDirectory(&SubDir {
            byte_order: "LittleEndian",
            ..SubDir::of(&microsoft::STITCH)
        })]),
        tag(0x4749, "RatingPercent", &[Avoid, Writable("int16u"), WriteGroup("IFD0")]),
        tag(0x5001, "ResolutionXUnit", &[]),
        tag(0x5002, "ResolutionYUnit", &[]),
        tag(0x5003, "ResolutionXLengthUnit", &[]),
        tag(0x5004, "ResolutionYLengthUnit", &[]),
        tag(0x5005, "PrintFlags", &[]),
        tag(0x5006, "PrintFlagsVersion", &[]),
        tag(0x5007, "PrintFlagsCrop", &[]),
        tag(0x5008, "PrintFlagsBleedWidth", &[]),
        tag(0x5009, "PrintFlagsBleedWidthScale", &[]),
        tag(0x500a, "HalftoneLPI", &[]),
        tag(0x500b, "HalftoneLPIUnit", &[]),
        tag(0x500c, "HalftoneDegree", &[]),
        tag(0x500d, "HalftoneShape", &[]),
        tag(0x500e, "HalftoneMisc", &[]),
        tag(0x500f, "HalftoneScreen", &[]),
        tag(0x5010, "JPEGQuality", &[]),
        tag(0x5011, "GridSize", &[Binary]),
        tag(0x5012, "ThumbnailFormat", &[]),
        tag(0x5013, "ThumbnailWidth", &[]),
        tag(0x5014, "ThumbnailHeight", &[]),
        tag(0x5015, "ThumbnailColorDepth", &[]),
        tag(0x5016, "ThumbnailPlanes", &[]),
        tag(0x5017, "ThumbnailRawBytes", &[]),
        tag(0x5018, "ThumbnailLength", &[]),
        tag(0x5019, "ThumbnailCompressedSize", &[]),
        tag(0x501a, "ColorTransferFunction", &[Binary]),
        tag(0x501b, "ThumbnailData", &[Binary, Format("undef")]),
        tag(0x5020, "ThumbnailImageWidth", &[]),
        tag(0x5021, "ThumbnailImageHeight", &[]),
        tag(0x5022, "ThumbnailBitsPerSample", &[]),
        tag(0x5023, "ThumbnailCompression", &[]),
        tag(0x5024, "ThumbnailPhotometricInterp", &[]),
        tag(0x5025, "ThumbnailDescription", &[]),
        tag(0x5026, "ThumbnailEquipMake", &[]),
        tag(0x5027, "ThumbnailEquipModel", &[]),
        tag(0x5028, "ThumbnailStripOffsets", &[]),
        tag(0x5029, "ThumbnailOrientation", &[]),
        tag(0x502a, "ThumbnailSamplesPerPixel", &[]),
        tag(0x502b, "ThumbnailRowsPerStrip", &[]),
        tag(0x502c, "ThumbnailStripByteCounts", &[]),
        tag(0x502d, "ThumbnailResolutionX", &[]),
        tag(0x502e, "ThumbnailResolutionY", &[]),
        tag(0x502f, "ThumbnailPlanarConfig", &[]),
        tag(0x5030, "ThumbnailResolutionUnit", &[]),
        tag(0x5031, "ThumbnailTransferFunction", &[]),
        tag(0x5032, "ThumbnailSoftware", &[]),
        tag(0x5033, "ThumbnailDateTime", &[Group2("Time")]),
        tag(0x5034, "ThumbnailArtist", &[]),
        tag(0x5035, "ThumbnailWhitePoint", &[]),
        tag(0x5036, "ThumbnailPrimaryChromaticities", &[]),
        tag(0x5037, "ThumbnailYCbCrCoefficients", &[]),
        tag(0x5038, "ThumbnailYCbCrSubsampling", &[]),
        tag(0x5039, "ThumbnailYCbCrPositioning", &[]),
        tag(0x503a, "ThumbnailRefBlackWhite", &[]),
        tag(0x503b, "ThumbnailCopyright", &[]),
        tag(0x5090, "LuminanceTable", &[]),
        tag(0x5091, "ChrominanceTable", &[]),
        tag(0x5100, "FrameDelay", &[]),
        tag(0x5101, "LoopCount", &[]),
        tag(0x5102, "GlobalPalette", &[]),
        tag(0x5103, "IndexBackground", &[]),
        tag(0x5104, "IndexTransparent", &[]),
        tag(0x5110, "PixelUnits", &[]),
        tag(0x5111, "PixelsPerUnitX", &[]),
        tag(0x5112, "PixelsPerUnitY", &[]),
        tag(0x5113, "PaletteHistogram", &[]),
        tag(0x7000, "SonyRawFileType", &[PrintMap(&[
            (0, "Sony Uncompressed 14-bit RAW"),
            (1, "Sony Uncompressed 12-bit RAW"),
            (2, "Sony Compressed RAW"),
            (3, "Sony Lossless Compressed RAW"),
            (4, "Sony Lossless Compressed RAW 2"),
            (6, "Sony Compressed RAW 2"),
        ])]),
        tag(0x7010, "SonyToneCurve", &[]),
        tag(0x7031, "VignettingCorrection", &[
            Permanent,
            Protected(1),
            Writable("int16s"),
            WriteGroup("SubIFD"),
            PrintMap(&[(256, "Off"), (257, "Auto"), (272, "Auto (ILCE-1)"), (511, "No correction params available")]),
        ]),
        tag(0x7032, "VignettingCorrParams", &[
            Permanent,
            Protected(1),
            Count(17),
            Writable("int16s"),
            WriteGroup("SubIFD"),
        ]),
        tag(0x7034, "ChromaticAberrationCorrection", &[
            Permanent,
            Protected(1),
            Writable("int16s"),
            WriteGroup("SubIFD"),
            PrintMap(&[(0, "Off"), (1, "Auto"), (255, "No correction params available")]),
        ]),
        tag(0x7035, "ChromaticAberrationCorrParams", &[
            Permanent,
            Protected(1),
            Count(33),
            Writable("int16s"),
            WriteGroup("SubIFD"),
        ]),
        tag(0x7036, "DistortionCorrection", &[
            Permanent,
            Protected(1),
            Writable("int16s"),
            WriteGroup("SubIFD"),
            PrintMap(&[(0, "Off"), (1, "Auto"), (17, "Auto fixed by lens"), (255, "No correction params available")]),
        ]),
        tag(0x7037, "DistortionCorrParams", &[
            Permanent,
            Protected(1),
            Count(17),
            Writable("int16s"),
            WriteGroup("SubIFD"),
        ]),
        tag(0x7038, "SonyRawImageSize", &[
            Permanent,
            Protected(1),
            Count(2),
            Writable("int32u"),
            WriteGroup("SubIFD"),
        ]),
        tag(0x7310, "BlackLevel", &[Permanent, Protected(1), Count(4), Writable("int16u"), WriteGroup("SubIFD")]),
        tag(0x7313, "WB_RGGBLevels", &[Permanent, Protected(1), Count(4), Writable("int16s"), WriteGroup("SubIFD")]),
        tag(0x74c7, "SonyCropTopLeft", &[
            Permanent,
            Protected(1),
            Count(2),
            Writable("int32u"),
            WriteGroup("SubIFD"),
        ]),
        tag(0x74c8, "SonyCropSize", &[Permanent, Protected(1), Count(2), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0x800d, "ImageID", &[]),
        tag(0x80a3, "WangTag1", &[Binary]),
        tag(0x80a4, "WangAnnotation", &[Binary]),
        tag(0x80a5, "WangTag3", &[Binary]),
        tag(0x80a6, "WangTag4", &[PrintConv(|v, _| if v.len() <= 64 { v.clone() } else { binary(v) })]),
        tag(0x80b9, "ImageReferencePoints", &[]),
        tag(0x80ba, "RegionXformTackPoint", &[]),
        tag(0x80bb, "WarpQuadrilateral", &[]),
        tag(0x80bc, "AffineTransformMat", &[]),
        tag(0x80e3, "Matteing", &[]),
        tag(0x80e4, "DataType", &[]),
        tag(0x80e5, "ImageDepth", &[]),
        tag(0x80e6, "TileDepth", &[]),
        tag(0x8214, "ImageFullWidth", &[]),
        tag(0x8215, "ImageFullHeight", &[]),
        tag(0x8216, "TextureFormat", &[]),
        tag(0x8217, "WrapModes", &[]),
        tag(0x8218, "FovCot", &[]),
        tag(0x8219, "MatrixWorldToScreen", &[]),
        tag(0x821a, "MatrixWorldToCamera", &[]),
        tag(0x827d, "Model2", &[]),
        tag(0x828d, "CFARepeatPatternDim", &[Protected(1), Count(2), Writable("int16u"), WriteGroup("SubIFD")]),
        tag(0x828e, "CFAPattern2", &[
            Protected(1),
            Format("int8u"),
            Count(-1),
            Writable("int8u"),
            WriteGroup("SubIFD"),
        ]),
        tag(0x828f, "BatteryLevel", &[Group2("Camera")]),
        tag(0x8290, "KodakIFD", &[
            Group1("KodakIFD"),
            SubDirectory(&SubDir {
                dir_name: "KodakIFD",
                start: Some(Start::Offset(0)),
                max_subdirs: Some(1),
                ..SubDir::of(&kodak::IFD)
            }),
            SubIfd(1),
        ]),
        tag(0x8298, "Copyright", &[
            Group2("Author"),
            Format("undef"),
            Writable("string"),
            WriteGroup("IFD0"),
            RawConv(copyright),
            RawConvInv(|v, _| cat![v, "\0"]),
            PrintConvInv(copyright_inv),
        ]),
        tag(0x829a, "ExposureTime", &[
            Writable("rational64u"),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x829d, "FNumber", &[
            Writable("rational64u"),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x82a5, "MDFileTag", &[]),
        tag(0x82a6, "MDScalePixel", &[]),
        tag(0x82a7, "MDColorTable", &[]),
        tag(0x82a8, "MDLabName", &[]),
        tag(0x82a9, "MDSampleInfo", &[]),
        tag(0x82aa, "MDPrepDate", &[]),
        tag(0x82ab, "MDPrepTime", &[]),
        tag(0x82ac, "MDFileUnits", &[]),
        tag(0x830e, "PixelScale", &[Count(3), Writable("double"), WriteGroup("IFD0")]),
        tag(0x8335, "AdventScale", &[]),
        tag(0x8336, "AdventRevision", &[]),
        tag(0x835c, "UIC1Tag", &[]),
        tag(0x835d, "UIC2Tag", &[]),
        tag(0x835e, "UIC3Tag", &[]),
        tag(0x835f, "UIC4Tag", &[]),
        tag(0x83bb, "IPTC-NAA", &[
            Binary,
            Protected(1),
            Format("undef"),
            Writable("int32u"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "IPTC", ..SubDir::of(&iptc::MAIN) }),
        ]),
        tag(0x847e, "IntergraphPacketData", &[]),
        tag(0x847f, "IntergraphFlagRegisters", &[]),
        tag(0x8480, "IntergraphMatrix", &[Count(-1), Writable("double"), WriteGroup("IFD0")]),
        tag(0x8481, "INGRReserved", &[]),
        tag(0x8482, "ModelTiePoint", &[Group2("Location"), Count(-1), Writable("double"), WriteGroup("IFD0")]),
        tag(0x84e0, "Site", &[]),
        tag(0x84e1, "ColorSequence", &[]),
        tag(0x84e2, "IT8Header", &[]),
        tag(0x84e3, "RasterPadding", &[PrintMap(&[
            (0, "Byte"),
            (1, "Word"),
            (2, "Long Word"),
            (9, "Sector"),
            (10, "Long Sector"),
        ])]),
        tag(0x84e4, "BitsPerRunLength", &[]),
        tag(0x84e5, "BitsPerExtendedRunLength", &[]),
        tag(0x84e6, "ColorTable", &[]),
        tag(0x84e7, "ImageColorIndicator", &[PrintMap(&[
            (0, "Unspecified Image Color"),
            (1, "Specified Image Color"),
        ])]),
        tag(0x84e8, "BackgroundColorIndicator", &[PrintMap(&[
            (0, "Unspecified Background Color"),
            (1, "Specified Background Color"),
        ])]),
        tag(0x84e9, "ImageColorValue", &[]),
        tag(0x84ea, "BackgroundColorValue", &[]),
        tag(0x84eb, "PixelIntensityRange", &[]),
        tag(0x84ec, "TransparencyIndicator", &[]),
        tag(0x84ed, "ColorCharacterization", &[]),
        tag(0x84ee, "HCUsage", &[PrintMap(&[(0, "CT"), (1, "Line Art"), (2, "Trap")])]),
        tag(0x84ef, "TrapIndicator", &[]),
        tag(0x84f0, "CMYKEquivalent", &[]),
        tag(0x8546, "SEMInfo", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0x8568, "AFCP_IPTC", &[SubDirectory(&SubDir { dir_name: "AFCP_IPTC", ..SubDir::of(&iptc::MAIN) })]),
        tag(0x85b8, "PixelMagicJBIGOptions", &[]),
        tag(0x85d7, "JPLCartoIFD", &[]),
        tag(0x85d8, "ModelTransform", &[Group2("Location"), Count(16), Writable("double"), WriteGroup("IFD0")]),
        tag(0x8602, "WB_GRGBLevels", &[]),
        tag(0x8606, "LeafData", &[
            Format("undef"),
            SubDirectory(&SubDir { dir_name: "LeafIFD", ..SubDir::of(&leaf::MAIN) }),
        ]),
        tag(0x8649, "PhotoshopSettings", &[
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "Photoshop", ..SubDir::of(&photoshop::MAIN) }),
        ]),
        tag(0x8769, "ExifOffset", &[
            Group1("ExifIFD"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "ExifIFD", start: Some(Start::Offset(0)), ..SubDir::new() }),
            SubIfd(2),
        ]),
        tag(0x8773, "ICC_Profile", &[WriteGroup("IFD0"), SubTable(&icc_profile::MAIN)]),
        tag(0x877f, "TIFF_FXExtensions", &[PrintBits(&[
            (0, "Resolution/Image Width"),
            (1, "N Layer Profile M"),
            (2, "Shared Data"),
            (3, "B&W JBIG2"),
            (4, "JBIG2 Profile M"),
        ])]),
        tag(0x8780, "MultiProfiles", &[PrintBits(&[
            (0, "Profile S"),
            (1, "Profile F"),
            (2, "Profile J"),
            (3, "Profile C"),
            (4, "Profile L"),
            (5, "Profile M"),
            (6, "Profile T"),
            (7, "Resolution/Image Width"),
            (8, "N Layer Profile M"),
            (9, "Shared Data"),
            (10, "JBIG2 Profile M"),
        ])]),
        tag(0x8781, "SharedData", &[IsOffset, OffsetPair(-1)]),
        tag(0x8782, "T88Options", &[]),
        tag(0x87ac, "ImageLayer", &[]),
        tag(0x87af, "GeoTiffDirectory", &[
            Binary,
            Format("undef"),
            Writable("int16u"),
            WriteGroup("IFD0"),
            RawConv(|v, _| cat![v, byte_order()]),
            RawConvInv(|v, _| {
                if v.len() < 2 {
                    return v.clone();
                }
                let order = v.substr_from(-2);
                if !(order == "II" || order == "MM") {
                    return v.clone();
                }
                let v = v.substr(0, -2);
                if text_eq(&order, byte_order()) {
                    return v.clone();
                }
                pack!("v*", unpack("n*", &v))
            }),
        ]),
        tag(0x87b0, "GeoTiffDoubleParams", &[
            Binary,
            Format("undef"),
            Writable("double"),
            WriteGroup("IFD0"),
            RawConv(|v, _| cat![v, byte_order()]),
            RawConvInv(|v, _| {
                if v.len() < 2 {
                    return v.clone();
                }
                let order = v.substr_from(-2);
                if !(order == "II" || order == "MM") {
                    return v.clone();
                }
                let v = v.substr(0, -2);
                if text_eq(&order, byte_order()) {
                    return v.clone();
                }
                let v = re!("(?s)(.{4})(.{4})").replace_all(&v, "$2$1");
                pack!("V*", unpack("N*", &v))
            }),
        ]),
        tag(0x87b1, "GeoTiffAsciiParams", &[Binary, Format("undef"), Writable("string"), WriteGroup("IFD0")]),
        tag(0x87be, "JBIGOptions", &[]),
        tag(0x8822, "ExposureProgram", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[
                (0, "Not Defined"),
                (1, "Manual"),
                (2, "Program AE"),
                (3, "Aperture-priority AE"),
                (4, "Shutter speed priority AE"),
                (5, "Creative (Slow speed)"),
                (6, "Action (High speed)"),
                (7, "Portrait"),
                (8, "Landscape"),
                (9, "Bulb"),
            ]),
        ]),
        tag(0x8824, "SpectralSensitivity", &[Group2("Camera"), Writable("string")]),
        tag(0x8825, "GPSInfo", &[
            Group1("GPS"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir {
                dir_name: "GPS",
                start: Some(Start::Offset(0)),
                max_subdirs: Some(1),
                ..SubDir::of(&gps::MAIN)
            }),
            SubIfd(1),
        ]),
        tag(0x8827, "ISO", &[
            Count(-1),
            Writable("int16u"),
            PrintConv(|v, _| re!(r"\s+").replace_all(v, ", ")),
            PrintConvInv(|v, _| v.tr(",", "", "d")),
        ]),
        tag(0x8828, "Opto-ElectricConvFactor", &[Binary]),
        tag(0x8829, "Interlace", &[]),
        tag(0x882a, "TimeZoneOffset", &[Count(-1), Writable("int16s")]),
        tag(0x882b, "SelfTimerMode", &[Writable("int16u")]),
        tag(0x8830, "SensitivityType", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Unknown"),
                (1, "Standard Output Sensitivity"),
                (2, "Recommended Exposure Index"),
                (3, "ISO Speed"),
                (4, "Standard Output Sensitivity and Recommended Exposure Index"),
                (5, "Standard Output Sensitivity and ISO Speed"),
                (6, "Recommended Exposure Index and ISO Speed"),
                (7, "Standard Output Sensitivity, Recommended Exposure Index and ISO Speed"),
            ]),
        ]),
        tag(0x8831, "StandardOutputSensitivity", &[Writable("int32u")]),
        tag(0x8832, "RecommendedExposureIndex", &[Writable("int32u")]),
        tag(0x8833, "ISOSpeed", &[Writable("int32u")]),
        tag(0x8834, "ISOSpeedLatitudeyyy", &[Description("ISO Speed Latitude yyy"), Writable("int32u")]),
        tag(0x8835, "ISOSpeedLatitudezzz", &[Description("ISO Speed Latitude zzz"), Writable("int32u")]),
        tag(0x885c, "FaxRecvParams", &[]),
        tag(0x885d, "FaxSubAddress", &[]),
        tag(0x885e, "FaxRecvTime", &[]),
        tag(0x8871, "FedexEDR", &[]),
        tag(0x888a, "LeafSubIFD", &[
            Group1("LeafSubIFD"),
            Format("int32u"),
            SubDirectory(&SubDir { start: Some(Start::Offset(0)), ..SubDir::of(&leaf::SUB_IFD) }),
            SubIfd(1),
        ]),
        tag(0x9000, "ExifVersion", &[
            Writable("undef"),
            Mandatory,
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
            PrintConvInv(|v, _| {
                let v = v.tr(".", "", "d");
                if re!(r"^\d{4}$").is_match(&v) {
                    v.clone()
                } else {
                    when(re!(r"^\d{3}$").is_match(&v), cat!["0", v])
                }
            }),
        ]),
        tag(0x9003, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            Validate(|v, _| validate_exif_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x9004, "CreateDate", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            Validate(|v, _| validate_exif_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(false), false)),
        ]),
        tag(0x9009, "GooglePlusUploadCode", &[Format("int8u"), Count(-1), Writable("undef")]),
        tag(0x9010, "OffsetTime", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            PrintConvInv(|v, cx| inverse_offset_time(cx, &v.to_str()).into()),
        ]),
        tag(0x9011, "OffsetTimeOriginal", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            PrintConvInv(|v, cx| inverse_offset_time(cx, &v.to_str()).into()),
        ]),
        tag(0x9012, "OffsetTimeDigitized", &[
            Group2("Time"),
            Writable("string"),
            Shift("Time"),
            PrintConvInv(|v, cx| inverse_offset_time(cx, &v.to_str()).into()),
        ]),
        tag(0x9101, "ComponentsConfiguration", &[
            Protected(1),
            Format("int8u"),
            Count(4),
            Writable("undef"),
            Mandatory,
            ValueConvInv(|v, _| v.tr(",", "", "d")),
            PrintLookup(&Lookup {
                numbers: &[(0, "-"), (1, "Y"), (2, "Cb"), (3, "Cr"), (4, "R"), (5, "G"), (6, "B")],
                other: Some(components),
                ..Lookup::EMPTY
            }),
        ]),
        tag(0x9102, "CompressedBitsPerPixel", &[Protected(1), Writable("rational64u")]),
        tag(0x9201, "ShutterSpeedValue", &[
            Format("rational64s"),
            Writable("rational64s"),
            ValueConv(|v, _| if let Some(v) = float(v) && abs(&v) < 100 { pow(2, -v) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { -ln(v) / LN_2 } else { (-100).into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        tag(0x9202, "ApertureValue", &[
            Writable("rational64u"),
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x9203, "BrightnessValue", &[Writable("rational64s")]),
        tag(0x9204, "ExposureCompensation", &[
            Format("rational64s"),
            Writable("rational64s"),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x9205, "MaxApertureValue", &[
            Group2("Camera"),
            Writable("rational64u"),
            ValueConv(|v, _| pow(2, v / 2)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0x9206, "SubjectDistance", &[
            Group2("Camera"),
            Writable("rational64u"),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        tag(0x9207, "MeteringMode", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[
                (0, "Unknown"),
                (1, "Average"),
                (2, "Center-weighted average"),
                (3, "Spot"),
                (4, "Multi-spot"),
                (5, "Multi-segment"),
                (6, "Partial"),
                (255, "Other"),
            ]),
        ]),
        tag(0x9208, "LightSource", &[Group2("Camera"), Writable("int16u"), PrintMap(LIGHT_SOURCE)]),
        tag(0x9209, "Flash", &[Group2("Camera"), Writable("int16u"), PrintHex, PrintLookup(&FLASH)]),
        tag(0x920a, "FocalLength", &[
            Group2("Camera"),
            Writable("rational64u"),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0x920b, "FlashEnergy", &[Group2("Camera")]),
        tag(0x920c, "SpatialFrequencyResponse", &[]),
        tag(0x920d, "Noise", &[]),
        tag(0x920e, "FocalPlaneXResolution", &[]),
        tag(0x920f, "FocalPlaneYResolution", &[]),
        tag(0x9210, "FocalPlaneResolutionUnit", &[
            Group2("Camera"),
            PrintMap(&[(1, "None"), (2, "inches"), (3, "cm"), (4, "mm"), (5, "um")]),
        ]),
        tag(0x9211, "ImageNumber", &[Writable("int32u")]),
        tag(0x9212, "SecurityClassification", &[
            Writable("string"),
            PrintText(&[
                ("C", "Confidential"),
                ("R", "Restricted"),
                ("S", "Secret"),
                ("T", "Top Secret"),
                ("U", "Unclassified"),
            ]),
        ]),
        tag(0x9213, "ImageHistory", &[Writable("string")]),
        tag(0x9214, "SubjectArea", &[Group2("Camera"), Count(-1), Writable("int16u")]),
        tag(0x9215, "ExposureIndex", &[]),
        tag(0x9216, "TIFF-EPStandardID", &[PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(0x9217, "SensingMethod", &[
            Group2("Camera"),
            PrintMap(&[
                (1, "Monochrome area"),
                (2, "One-chip color area"),
                (3, "Two-chip color area"),
                (4, "Three-chip color area"),
                (5, "Color sequential area"),
                (6, "Monochrome linear"),
                (7, "Trilinear"),
                (8, "Color sequential linear"),
            ]),
        ]),
        tag(0x923a, "CIP3DataFile", &[]),
        tag(0x923b, "CIP3Sheet", &[]),
        tag(0x923c, "CIP3Side", &[]),
        tag(0x923f, "StoNits", &[]),
        choice(id(0x927c), maker_notes::MAIN),
        tag(0x9286, "UserComment", &[
            Format("undef"),
            Writable("undef"),
            RawConv(|v, cx| cx.exif_text(v, true)),
            RawConvInv(|v, cx| encode_exif_text(cx, &v.to_str()).into()),
        ]),
        tag(0x9287, "LearningOptOutIn", &[
            Format("int16u"),
            Count(-1),
            Writable("undef"),
            PrintConv(learning_opt_out_in),
            PrintConvInv(learning_opt_out_in_inv),
        ]),
        tag(0x9290, "SubSecTime", &[
            Group2("Time"),
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(sub_sec_time_value_inv),
        ]),
        tag(0x9291, "SubSecTimeOriginal", &[
            Group2("Time"),
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(sub_sec_time_value_inv),
        ]),
        tag(0x9292, "SubSecTimeDigitized", &[
            Group2("Time"),
            Writable("string"),
            ValueConv(|v, _| re!(" +$").replace(v, "")),
            ValueConvInv(sub_sec_time_value_inv),
        ]),
        tag(0x932f, "MSDocumentText", &[]),
        tag(0x9330, "MSPropertySetStorage", &[Binary]),
        tag(0x9331, "MSDocumentTextPosition", &[Binary]),
        tag(0x935c, "ImageSourceData", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("IFD0"),
            SubTable(&photoshop::DOCUMENT_DATA),
            ReadFromRaf,
        ]),
        tag(0x9400, "AmbientTemperature", &[
            Writable("rational64s"),
            PrintConv(|v, _| cat![v, " C"]),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x9401, "Humidity", &[Writable("rational64u")]),
        tag(0x9402, "Pressure", &[Writable("rational64u")]),
        tag(0x9403, "WaterDepth", &[Writable("rational64s")]),
        tag(0x9404, "Acceleration", &[Writable("rational64u")]),
        tag(0x9405, "CameraElevationAngle", &[Writable("rational64s")]),
        tag(0x9999, "XiaomiSettings", &[Protected(1), Writable("string"), SubTable(&json::MAIN)]),
        tag(0x9a00, "XiaomiModel", &[Protected(1), Writable("string")]),
        tag(0x9c9b, "XPTitle", &[
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_order(v, "UCS2", "II")),
            ValueConvInv(|v, cx| cat![cx.encode_order(v, "UCS2", "II"), "\0\0"]),
        ]),
        tag(0x9c9c, "XPComment", &[
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_order(v, "UCS2", "II")),
            ValueConvInv(|v, cx| cat![cx.encode_order(v, "UCS2", "II"), "\0\0"]),
        ]),
        tag(0x9c9d, "XPAuthor", &[
            Group2("Author"),
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_order(v, "UCS2", "II")),
            ValueConvInv(|v, cx| cat![cx.encode_order(v, "UCS2", "II"), "\0\0"]),
        ]),
        tag(0x9c9e, "XPKeywords", &[
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_order(v, "UCS2", "II")),
            ValueConvInv(|v, cx| cat![cx.encode_order(v, "UCS2", "II"), "\0\0"]),
        ]),
        tag(0x9c9f, "XPSubject", &[
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_order(v, "UCS2", "II")),
            ValueConvInv(|v, cx| cat![cx.encode_order(v, "UCS2", "II"), "\0\0"]),
        ]),
        tag(0xa000, "FlashpixVersion", &[
            Writable("undef"),
            Mandatory,
            RawConv(|v, _| re!(r"\x00+$").replace(v, "")),
            PrintConvInv(|v, _| {
                let v = v.tr(".", "", "d");
                when(re!(r"^\d{4}$").is_match(&v), v)
            }),
        ]),
        tag(0xa001, "ColorSpace", &[
            Writable("int16u"),
            Mandatory,
            PrintHex,
            PrintMap(&[
                (1, "sRGB"),
                (2, "Adobe RGB"),
                (0xfffd, "Wide Gamut RGB"),
                (0xfffe, "ICC Profile"),
                (0xffff, "Uncalibrated"),
            ]),
        ]),
        tag(0xa002, "ExifImageWidth", &[Writable("int16u"), Mandatory]),
        tag(0xa003, "ExifImageHeight", &[Writable("int16u"), Mandatory]),
        tag(0xa004, "RelatedSoundFile", &[Writable("string")]),
        tag(0xa005, "InteropOffset", &[
            Description("Interoperability Offset"),
            Group1("InteropIFD"),
            SubDirectory(&SubDir {
                dir_name: "InteropIFD",
                start: Some(Start::Offset(0)),
                max_subdirs: Some(1),
                ..SubDir::new()
            }),
            SubIfd(1),
        ]),
        tag(0xa010, "SamsungRawPointersOffset", &[IsOffset, OffsetPair(40977)]),
        tag(0xa011, "SamsungRawPointersLength", &[OffsetPair(40976)]),
        tag(0xa101, "SamsungRawByteOrder", &[Format("undef"), Count(1), FixedSize(4)]),
        tag(0xa102, "SamsungRawUnknown", &[Unknown]),
        tag(0xa20b, "FlashEnergy", &[Group2("Camera"), Writable("rational64u")]),
        tag(0xa20c, "SpatialFrequencyResponse", &[PrintConv(|v, _| print_sfr(v))]),
        tag(0xa20d, "Noise", &[]),
        tag(0xa20e, "FocalPlaneXResolution", &[Group2("Camera"), Writable("rational64u")]),
        tag(0xa20f, "FocalPlaneYResolution", &[Group2("Camera"), Writable("rational64u")]),
        tag(0xa210, "FocalPlaneResolutionUnit", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(1, "None"), (2, "inches"), (3, "cm"), (4, "mm"), (5, "um")]),
        ]),
        tag(0xa211, "ImageNumber", &[]),
        tag(0xa212, "SecurityClassification", &[]),
        tag(0xa213, "ImageHistory", &[]),
        tag(0xa214, "SubjectLocation", &[Group2("Camera"), Count(2), Writable("int16u")]),
        tag(0xa215, "ExposureIndex", &[Writable("rational64u")]),
        tag(0xa216, "TIFF-EPStandardID", &[PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(0xa217, "SensingMethod", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[
                (1, "Not defined"),
                (2, "One-chip color area"),
                (3, "Two-chip color area"),
                (4, "Three-chip color area"),
                (5, "Color sequential area"),
                (7, "Trilinear"),
                (8, "Color sequential linear"),
            ]),
        ]),
        tag(0xa300, "FileSource", &[
            Writable("undef"),
            ValueConvInv(|v, _| if re!(r"^\d+$").is_match(v) && v < 256 { chr(v.to_int()) } else { v.clone() }),
            PrintLookup(&Lookup {
                numbers: &[(1, "Film Scanner"), (2, "Reflection Print Scanner"), (3, "Digital Camera")],
                texts: &[("\x03\0\0\0", "Sigma Digital Camera")],
                ..Lookup::EMPTY
            }),
        ]),
        tag(0xa301, "SceneType", &[
            Writable("undef"),
            ValueConvInv(|v, _| chr((v & 0xff).to_int())),
            PrintMap(&[(1, "Directly photographed")]),
        ]),
        tag(0xa302, "CFAPattern", &[
            Writable("undef"),
            RawConv(|v, cx| decode_cfa_pattern(cx, &v.to_str()).into()),
            RawConvInv(|v, _| {
                let items = v.words();
                if items.len() <= 2 {
                    return v.clone();
                }
                pack!(if byte_order() == "II" { "v2C*" } else { "n2C*" }, items)
            }),
            PrintConv(|v, _| print_cfa_pattern(v)),
            PrintConvInv(|v, _| get_cfa_pattern(&v.to_str()).into()),
        ]),
        tag(0xa401, "CustomRendered", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Normal"),
                (1, "Custom"),
                (2, "HDR (no original saved)"),
                (3, "HDR (original saved)"),
                (4, "Original (for HDR)"),
                (6, "Panorama"),
                (7, "Portrait HDR"),
                (8, "Portrait"),
            ]),
        ]),
        tag(0xa402, "ExposureMode", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(0, "Auto"), (1, "Manual"), (2, "Auto bracket")]),
        ]),
        tag(0xa403, "WhiteBalance", &[
            Group2("Camera"),
            Priority(0),
            Writable("int16u"),
            PrintMap(&[(0, "Auto"), (1, "Manual")]),
        ]),
        tag(0xa404, "DigitalZoomRatio", &[Group2("Camera"), Writable("rational64u")]),
        tag(0xa405, "FocalLengthIn35mmFormat", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0xa406, "SceneCaptureType", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(0, "Standard"), (1, "Landscape"), (2, "Portrait"), (3, "Night"), (4, "Other")]),
        ]),
        tag(0xa407, "GainControl", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[
                (0, "None"),
                (1, "Low gain up"),
                (2, "High gain up"),
                (3, "Low gain down"),
                (4, "High gain down"),
            ]),
        ]),
        tag(0xa408, "Contrast", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High")]),
            PrintConvInv(|v, _| convert_parameter(v)),
        ]),
        tag(0xa409, "Saturation", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High")]),
            PrintConvInv(|v, _| convert_parameter(v)),
        ]),
        tag(0xa40a, "Sharpness", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(0, "Normal"), (1, "Soft"), (2, "Hard")]),
            PrintConvInv(|v, _| convert_parameter(v)),
        ]),
        tag(0xa40b, "DeviceSettingDescription", &[Group2("Camera"), Binary]),
        tag(0xa40c, "SubjectDistanceRange", &[
            Group2("Camera"),
            Writable("int16u"),
            PrintMap(&[(0, "Unknown"), (1, "Macro"), (2, "Close"), (3, "Distant")]),
        ]),
        tag(0xa40d, "DevelopmentType", &[
            Writable("int16u"),
            ValueConv(|v, _| cat![v >> 8, " ", v & 0xff]),
            ValueConvInv(|v, _| {
                let a = v.words();
                ((&a[0] & 0xff) << 8) + (&a[1] & 0xff)
            }),
            PrintConvs(&[
                Conv::Map(&[(1, "Accurate Reproduction"), (2, "Small Differences"), (4, "Extreme Differences")]),
                Conv::Map(&[(1, "Factory Default Settings"), (2, "Not Default Settings"), (4, "Unknown Settings")]),
            ]),
        ]),
        tag(0xa40e, "DevelopmentTypeDescription", &[
            Writable("string"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xa40f, "DistortionCorrection", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0xa410, "ChromaticAberrationCorrection", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0xa411, "ShadingCorrection", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0xa412, "NoiseReduction", &[
            Writable("int16u"),
            PrintMap(&[(0, "No"), (1, "Low"), (2, "Normal"), (3, "High")]),
        ]),
        tag(0xa420, "ImageUniqueID", &[Writable("string")]),
        tag(0xa430, "OwnerName", &[Writable("string")]),
        tag(0xa431, "SerialNumber", &[Writable("string")]),
        tag(0xa432, "LensInfo", &[
            Count(4),
            Writable("rational64u"),
            PrintConv(|v, _| print_lens_info(v)),
            PrintConvInv(|v, _| convert_lens_info(v)),
        ]),
        tag(0xa433, "LensMake", &[Writable("string")]),
        tag(0xa434, "LensModel", &[Writable("string")]),
        tag(0xa435, "LensSerialNumber", &[Writable("string")]),
        tag(0xa436, "ImageTitle", &[Writable("string")]),
        tag(0xa437, "Photographer", &[Writable("string")]),
        tag(0xa438, "ImageEditor", &[Writable("string")]),
        tag(0xa439, "CameraFirmware", &[Writable("string")]),
        tag(0xa43a, "RAWDevelopingSoftware", &[Writable("string")]),
        tag(0xa43b, "ImageEditingSoftware", &[Writable("string")]),
        tag(0xa43c, "MetadataEditingSoftware", &[Writable("string")]),
        tag(0xa460, "CompositeImage", &[
            Writable("int16u"),
            PrintMap(&[
                (0, "Unknown"),
                (1, "Not a Composite Image"),
                (2, "General Composite Image"),
                (3, "Composite Image Captured While Shooting"),
            ]),
        ]),
        tag(0xa461, "CompositeImageCount", &[Count(2), Writable("int16u")]),
        tag(0xa462, "CompositeImageExposureTimes", &[
            Writable("undef"),
            RawConv(exposure_times),
            RawConvInv(|v, _| {
                let a = v.words();
                let bytes = |i: usize| if i == 7 || i == 8 { set16u(&a[i]) } else { set_rational64u(&a[i]) };
                (0..a.len()).map(bytes).collect::<Values>().join("")
            }),
            PrintConv(|v, _| {
                // (there are two other numbers between the times)
                let a = v.words();
                let time = |i: usize| if i == 7 || i == 8 { a[i].clone() } else { print_exposure_time(&a[i]) };
                (0..a.len()).map(time).collect::<Values>().join(" ")
            }),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0xa480, "GDALMetadata", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0xa481, "GDALNoData", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0xa500, "Gamma", &[Writable("rational64u")]),
        tag(0xafc0, "ExpandSoftware", &[]),
        tag(0xafc1, "ExpandLens", &[]),
        tag(0xafc2, "ExpandFilm", &[]),
        tag(0xafc3, "ExpandFilterLens", &[]),
        tag(0xafc4, "ExpandScanner", &[]),
        tag(0xafc5, "ExpandFlashLamp", &[]),
        tag(0xb4c3, "HasselbladRawImage", &[Binary, Format("undef")]),
        tag(0xbc01, "PixelFormat", &[
            Format("undef"),
            ValueConv(|v, _| {
                // (these are too long, so remove what most of them have in common)
                let guid = guid(v);
                let number = re!("(?i)^6fddc324-4e03-4bfe-b185-3d77768dc9").changed(&guid, "");
                number.map_or(guid, hex)
            }),
            PrintHex,
            PrintMap(&[
                (5, "Black & White"),
                (8, "8-bit Gray"),
                (9, "16-bit BGR555"),
                (0xa, "16-bit BGR565"),
                (0xb, "16-bit Gray"),
                (0xc, "24-bit BGR"),
                (0xd, "24-bit RGB"),
                (0xe, "32-bit BGR"),
                (0xf, "32-bit BGRA"),
                (0x10, "32-bit PBGRA"),
                (0x11, "32-bit Gray Float"),
                (0x12, "48-bit RGB Fixed Point"),
                (0x13, "16-bit Gray Fixed Point"),
                (0x15, "48-bit RGB"),
                (0x16, "64-bit RGBA"),
                (0x17, "64-bit PRGBA"),
                (0x18, "96-bit RGB Fixed Point"),
                (0x19, "128-bit RGBA Float"),
                (0x1a, "128-bit PRGBA Float"),
                (0x1b, "128-bit RGB Float"),
                (0x1c, "32-bit CMYK"),
                (0x1d, "64-bit RGBA Fixed Point"),
                (0x1e, "128-bit RGBA Fixed Point"),
                (0x1f, "64-bit CMYK"),
                (0x20, "24-bit 3 Channels"),
                (0x21, "32-bit 4 Channels"),
                (0x22, "40-bit 5 Channels"),
                (0x23, "48-bit 6 Channels"),
                (0x24, "56-bit 7 Channels"),
                (0x25, "64-bit 8 Channels"),
                (0x26, "48-bit 3 Channels"),
                (0x27, "64-bit 4 Channels"),
                (0x28, "80-bit 5 Channels"),
                (0x29, "96-bit 6 Channels"),
                (0x2a, "112-bit 7 Channels"),
                (0x2b, "128-bit 8 Channels"),
                (0x2c, "40-bit CMYK Alpha"),
                (0x2d, "80-bit CMYK Alpha"),
                (0x2e, "32-bit 3 Channels Alpha"),
                (0x2f, "40-bit 4 Channels Alpha"),
                (0x30, "48-bit 5 Channels Alpha"),
                (0x31, "56-bit 6 Channels Alpha"),
                (0x32, "64-bit 7 Channels Alpha"),
                (0x33, "72-bit 8 Channels Alpha"),
                (0x34, "64-bit 3 Channels Alpha"),
                (0x35, "80-bit 4 Channels Alpha"),
                (0x36, "96-bit 5 Channels Alpha"),
                (0x37, "112-bit 6 Channels Alpha"),
                (0x38, "128-bit 7 Channels Alpha"),
                (0x39, "144-bit 8 Channels Alpha"),
                (0x3a, "64-bit RGBA Half"),
                (0x3b, "48-bit RGB Half"),
                (0x3d, "32-bit RGBE"),
                (0x3e, "16-bit Gray Half"),
                (0x3f, "32-bit Gray Fixed Point"),
            ]),
        ]),
        tag(0xbc02, "Transformation", &[PrintMap(&[
            (0, "Horizontal (normal)"),
            (1, "Mirror vertical"),
            (2, "Mirror horizontal"),
            (3, "Rotate 180"),
            (4, "Rotate 90 CW"),
            (5, "Mirror horizontal and rotate 90 CW"),
            (6, "Mirror horizontal and rotate 270 CW"),
            (7, "Rotate 270 CW"),
        ])]),
        tag(0xbc03, "Uncompressed", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0xbc04, "ImageType", &[PrintBits(&[(0, "Preview"), (1, "Page")])]),
        tag(0xbc80, "ImageWidth", &[]),
        tag(0xbc81, "ImageHeight", &[]),
        tag(0xbc82, "WidthResolution", &[]),
        tag(0xbc83, "HeightResolution", &[]),
        tag(0xbcc0, "ImageOffset", &[IsImageData, IsOffset, OffsetPair(48321)]),
        tag(0xbcc1, "ImageByteCount", &[OffsetPair(48320)]),
        tag(0xbcc2, "AlphaOffset", &[IsImageData, IsOffset, OffsetPair(48323)]),
        tag(0xbcc3, "AlphaByteCount", &[OffsetPair(48322)]),
        tag(0xbcc4, "ImageDataDiscard", &[PrintMap(&[
            (0, "Full Resolution"),
            (1, "Flexbits Discarded"),
            (2, "HighPass Frequency Data Discarded"),
            (3, "Highpass and LowPass Frequency Data Discarded"),
        ])]),
        tag(0xbcc5, "AlphaDataDiscard", &[PrintMap(&[
            (0, "Full Resolution"),
            (1, "Flexbits Discarded"),
            (2, "HighPass Frequency Data Discarded"),
            (3, "Highpass and LowPass Frequency Data Discarded"),
        ])]),
        tag(0xc427, "OceScanjobDesc", &[]),
        tag(0xc428, "OceApplicationSelector", &[]),
        tag(0xc429, "OceIDNumber", &[]),
        tag(0xc42a, "OceImageLogic", &[]),
        tag(0xc44f, "Annotations", &[Binary]),
        tag(0xc4a5, "PrintIM", &[
            Description("Print Image Matching"),
            Binary,
            Writable("undef"),
            WriteGroup("IFD0"),
            SubTable(&print_im::MAIN),
            PrintConvInv(|v, _| when(v.starts_with("PrintIM"), v)),
        ]),
        tag(0xc519, "HasselbladXML", &[
            Format("undef"),
            SubDirectory(&SubDir { dir_name: "XML", start: Some(Start::Value(4)), ..SubDir::of(&plist::MAIN) }),
            TruncateOk,
        ]),
        tag(0xc51b, "HasselbladExif", &[
            Format("undef"),
            SubDirectory(&SubDir {
                start: Some(Start::Value(0)),
                base: Some(Base::Start(0)),
                process: Some(process_sub_tiff),
                write: Some(no_directory),
                ..SubDir::of(&MAIN)
            }),
        ]),
        tag(0xc573, "OriginalFileName", &[]),
        tag(0xc580, "USPTOOriginalContentType", &[PrintMap(&[
            (0, "Text or Drawing"),
            (1, "Grayscale"),
            (2, "Color"),
        ])]),
        tag(0xc5e0, "CR2CFAPattern", &[
            ValueLookup(&Lookup {
                numbers: &[(1, "0 1 1 2"), (2, "2 1 1 0"), (3, "1 2 0 1"), (4, "1 0 2 1")],
                ..Lookup::EMPTY
            }),
            PrintText(&[
                ("0 1 1 2", "[Red,Green][Green,Blue]"),
                ("1 0 2 1", "[Green,Red][Blue,Green]"),
                ("1 2 0 1", "[Green,Blue][Red,Green]"),
                ("2 1 1 0", "[Blue,Green][Green,Red]"),
            ]),
        ]),
        tag(0xc612, "DNGVersion", &[
            Protected(1),
            Count(4),
            Writable("int8u"),
            WriteGroup("IFD0"),
            DataMember("DNGVersion"),
            RawConv(|v, cx| cx.keep("DNGVersion", v)),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0xc613, "DNGBackwardVersion", &[
            Protected(1),
            Count(4),
            Writable("int8u"),
            WriteGroup("IFD0"),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0xc614, "UniqueCameraModel", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0xc615, "LocalizedCameraModel", &[
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
            PrintConv(|v, cx| cx.printable(v, Some(0)).into()),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0xc616, "CFAPlaneColor", &[
            WriteGroup("SubIFD"),
            PrintConv(|v, _| {
                let cols = list!["Red", "Green", "Blue", "Cyan", "Magenta", "Yellow", "White"];
                let vals = v.words().map(|t| cols.at(t, "array or hash lookup").truthy_or(cat!["Unknown(", t, ")"]));
                vals.join(",")
            }),
        ]),
        tag(0xc617, "CFALayout", &[
            WriteGroup("SubIFD"),
            PrintMap(&[
                (1, "Rectangular"),
                (2, "Even columns offset down 1/2 row"),
                (3, "Even columns offset up 1/2 row"),
                (4, "Even rows offset right 1/2 column"),
                (5, "Even rows offset left 1/2 column"),
                (6, "Even rows offset up by 1/2 row, even columns offset left by 1/2 column"),
                (7, "Even rows offset up by 1/2 row, even columns offset right by 1/2 column"),
                (8, "Even rows offset down by 1/2 row, even columns offset left by 1/2 column"),
                (9, "Even rows offset down by 1/2 row, even columns offset right by 1/2 column"),
            ]),
        ]),
        tag(0xc618, "LinearizationTable", &[
            Binary,
            Protected(1),
            Count(-1),
            Writable("int16u"),
            WriteGroup("SubIFD"),
        ]),
        tag(0xc619, "BlackLevelRepeatDim", &[Protected(1), Count(2), Writable("int16u"), WriteGroup("SubIFD")]),
        tag(0xc61a, "BlackLevel", &[Protected(1), Count(-1), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc61b, "BlackLevelDeltaH", &[
            Protected(1),
            Count(-1),
            Writable("rational64s"),
            WriteGroup("SubIFD"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xc61c, "BlackLevelDeltaV", &[
            Protected(1),
            Count(-1),
            Writable("rational64s"),
            WriteGroup("SubIFD"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xc61d, "WhiteLevel", &[Protected(1), Count(-1), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xc61e, "DefaultScale", &[Protected(1), Count(2), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc61f, "DefaultCropOrigin", &[Protected(1), Count(2), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xc620, "DefaultCropSize", &[Protected(1), Count(2), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xc621, "ColorMatrix1", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc622, "ColorMatrix2", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc623, "CameraCalibration1", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc624, "CameraCalibration2", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc625, "ReductionMatrix1", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc626, "ReductionMatrix2", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc627, "AnalogBalance", &[Protected(1), Count(-1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc628, "AsShotNeutral", &[Protected(1), Count(-1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc629, "AsShotWhiteXY", &[Protected(1), Count(2), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc62a, "BaselineExposure", &[Protected(1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc62b, "BaselineNoise", &[Protected(1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc62c, "BaselineSharpness", &[Protected(1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc62d, "BayerGreenSplit", &[Protected(1), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xc62e, "LinearResponseLimit", &[Protected(1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc62f, "CameraSerialNumber", &[Group2("Camera"), Writable("string"), WriteGroup("IFD0")]),
        tag(0xc630, "DNGLensInfo", &[
            Group2("Camera"),
            Count(4),
            Writable("rational64u"),
            WriteGroup("IFD0"),
            PrintConv(|v, _| print_lens_info(v)),
            PrintConvInv(|v, _| convert_lens_info(v)),
        ]),
        tag(0xc631, "ChromaBlurRadius", &[Protected(1), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc632, "AntiAliasStrength", &[Protected(1), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc633, "ShadowScale", &[Protected(1), Writable("rational64u"), WriteGroup("IFD0")]),
        choice(id(0xc634), &[
            info("SR2Private", &[
                Condition(|cx| re!("^(ARW|SR2)$").is_match(cx.get("TIFF_TYPE"))),
                Group1("SR2"),
                Format("int32u"),
                WriteGroup("IFD0"),
                SubDirectory(&SubDir {
                    dir_name: "SR2Private",
                    start: Some(Start::Offset(0)),
                    ..SubDir::of(&sony::SR2_PRIVATE)
                }),
                FixFormat("int8u"),
                SubIfd(1),
            ]),
            info("DNGAdobeData", &[
                StartsWith(b"Adobe\0"),
                Binary,
                Protected(1),
                Format("undef"),
                Writable("undef"),
                WriteGroup("IFD0"),
                SubTable(&dng::ADOBE_DATA),
                NestedHtmlDump(1),
            ]),
            info("MakerNotePentax", &[
                DataCondition(|cx| {
                    re!(r"^(PENTAX |SAMSUNG)\x00").is_match(cx.data)
                        && re!(r"\b(K(-[57mrx]|(10|20|100|110|200)D|2000)|GX(10|20))\b").is_match(cx.model())
                }),
                Binary,
                MakerNotes,
                Format("undef"),
                WriteGroup("IFD0"),
                SubDirectory(&SubDir {
                    start: Some(Start::Value(10)),
                    base: Some(Base::Start(-10)),
                    byte_order: "Unknown",
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNotePentax5", &[
                DataCondition(|cx| re!(r"^(PENTAX |SAMSUNG)\x00").is_match(cx.data)),
                Binary,
                MakerNotes,
                Format("undef"),
                WriteGroup("IFD0"),
                SubDirectory(&SubDir {
                    start: Some(Start::Value(10)),
                    base: Some(Base::Start(-10)),
                    byte_order: "Unknown",
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNoteRicohPentax", &[
                DataCondition(|cx| re!(r"^RICOH\x00(II|MM)").is_match(cx.data)),
                Binary,
                MakerNotes,
                Format("undef"),
                WriteGroup("IFD0"),
                SubDirectory(&SubDir {
                    start: Some(Start::Value(8)),
                    base: Some(Base::Start(-8)),
                    byte_order: "Unknown",
                    ..SubDir::of(&pentax::MAIN)
                }),
            ]),
            info("MakerNoteDJIInfo", &[
                StartsWith(b"[ae_dbg_info:"),
                Binary,
                MakerNotes,
                Format("undef"),
                WriteGroup("IFD0"),
                SubTable(&dji::INFO),
                NotIfd,
            ]),
            info("DNGPrivateData", &[Binary, Protected(1), Format("undef"), Writable("int8u"), WriteGroup("IFD0")]),
        ]),
        tag(0xc635, "MakerNoteSafety", &[
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Unsafe"), (1, "Safe")]),
        ]),
        tag(0xc640, "RawImageSegmentation", &[]),
        tag(0xc65a, "CalibrationIlluminant1", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(LIGHT_SOURCE),
        ]),
        tag(0xc65b, "CalibrationIlluminant2", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(LIGHT_SOURCE),
        ]),
        tag(0xc65c, "BestQualityScale", &[Protected(1), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc65d, "RawDataUniqueID", &[
            Protected(1),
            Format("undef"),
            Count(16),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, _| unpack1("H*", v).uc()),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        tag(0xc660, "AliasLayerMetadata", &[]),
        tag(0xc68b, "OriginalRawFileName", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc68c, "OriginalRawFileData", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("IFD0"),
            SubTable(&dng::ORIGINAL_RAW),
        ]),
        tag(0xc68d, "ActiveArea", &[Protected(1), Count(4), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xc68e, "MaskedAreas", &[Protected(1), Count(-1), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xc68f, "AsShotICCProfile", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "AsShotICCProfile", ..SubDir::of(&icc_profile::MAIN) }),
            WriteCheck(|v, _| validate_icc(&v.to_str()).into()),
        ]),
        tag(0xc690, "AsShotPreProfileMatrix", &[
            Protected(1),
            Count(-1),
            Writable("rational64s"),
            WriteGroup("IFD0"),
        ]),
        tag(0xc691, "CurrentICCProfile", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { dir_name: "CurrentICCProfile", ..SubDir::of(&icc_profile::MAIN) }),
            WriteCheck(|v, _| validate_icc(&v.to_str()).into()),
        ]),
        tag(0xc692, "CurrentPreProfileMatrix", &[
            Protected(1),
            Count(-1),
            Writable("rational64s"),
            WriteGroup("IFD0"),
        ]),
        tag(0xc6bf, "ColorimetricReference", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[
                (0, "Scene-referred"),
                (1, "Output-referred (ICC Profile Dynamic Range)"),
                (2, "Output-referred (High Dyanmic Range)"),
            ]),
        ]),
        tag(0xc6c5, "SRawType", &[Description("SRaw Type"), WriteGroup("IFD0")]),
        tag(0xc6d2, "PanasonicTitle", &[
            Format("string"),
            Writable("undef"),
            WriteGroup("IFD0"),
            RawConv(|v, _| when(v.len() != 0, v)),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc6d3, "PanasonicTitle2", &[
            Format("string"),
            Writable("undef"),
            WriteGroup("IFD0"),
            RawConv(|v, _| when(v.len() != 0, v)),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc6f3, "CameraCalibrationSig", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc6f4, "ProfileCalibrationSig", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc6f5, "ProfileIFD", &[
            Group1("ProfileIFD"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir {
                dir_name: "ProfileIFD",
                start: Some(Start::Offset(0)),
                base: Some(Base::Start(0)),
                process: Some(process_tiff_ifd),
                write: Some(write_tiff_ifd),
                max_subdirs: Some(10),
                more: &[("Magic", Data::Int(17234))],
                ..SubDir::new()
            }),
            SubIfd(1),
        ]),
        tag(0xc6f6, "AsShotProfileName", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc6f7, "NoiseReductionApplied", &[Protected(1), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc6f8, "ProfileName", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc6f9, "ProfileHueSatMapDims", &[Protected(1), Count(3), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0xc6fa, "ProfileHueSatMapData1", &[
            Protected(1),
            Count(-1),
            Writable("float"),
            WriteGroup("IFD0"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xc6fb, "ProfileHueSatMapData2", &[
            Protected(1),
            Count(-1),
            Writable("float"),
            WriteGroup("IFD0"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xc6fc, "ProfileToneCurve", &[
            Protected(1),
            Count(-1),
            Writable("float"),
            WriteGroup("IFD0"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xc6fd, "ProfileEmbedPolicy", &[
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Allow Copying"), (1, "Embed if Used"), (2, "Never Embed"), (3, "No Restrictions")]),
        ]),
        tag(0xc6fe, "ProfileCopyright", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc714, "ForwardMatrix1", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc715, "ForwardMatrix2", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc716, "PreviewApplicationName", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc717, "PreviewApplicationVersion", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc718, "PreviewSettingsName", &[
            Protected(1),
            Format("string"),
            Writable("string"),
            WriteGroup("IFD0"),
            ValueConv(|v, cx| cx.decode_text(v, "UTF8")),
            ValueConvInv(|v, cx| cx.encode_text(v, "UTF8")),
        ]),
        tag(0xc719, "PreviewSettingsDigest", &[
            Protected(1),
            Format("undef"),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        tag(0xc71a, "PreviewColorSpace", &[
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Unknown"), (1, "Gray Gamma 2.2"), (2, "sRGB"), (3, "Adobe RGB"), (4, "ProPhoto RGB")]),
        ]),
        tag(0xc71b, "PreviewDateTime", &[
            Group2("Time"),
            Protected(1),
            Writable("string"),
            WriteGroup("IFD0"),
            Shift("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            ValueConvInv(|v, _| format_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, Some(true), true)),
        ]),
        tag(0xc71c, "RawImageDigest", &[
            Protected(1),
            Format("undef"),
            Count(16),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        tag(0xc71d, "OriginalRawFileDigest", &[
            Protected(1),
            Format("undef"),
            Count(16),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        tag(0xc71e, "SubTileBlockSize", &[]),
        tag(0xc71f, "RowInterleaveFactor", &[]),
        tag(0xc725, "ProfileLookTableDims", &[Protected(1), Count(3), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0xc726, "ProfileLookTableData", &[
            Protected(1),
            Count(-1),
            Writable("float"),
            WriteGroup("IFD0"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xc740, "OpcodeList1", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("SubIFD"),
            ConvertBinary,
            PrintLookup(&OPCODE_INFO),
            NoPrintConvInv,
        ]),
        tag(0xc741, "OpcodeList2", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("SubIFD"),
            ConvertBinary,
            PrintLookup(&OPCODE_INFO),
            NoPrintConvInv,
        ]),
        tag(0xc74e, "OpcodeList3", &[
            Binary,
            Protected(1),
            Writable("undef"),
            WriteGroup("SubIFD"),
            ConvertBinary,
            PrintLookup(&OPCODE_INFO),
            NoPrintConvInv,
        ]),
        tag(0xc761, "NoiseProfile", &[Protected(1), Count(-1), Writable("double"), WriteGroup("SubIFD")]),
        tag(0xc763, "TimeCodes", &[
            Count(-1),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, _| {
                let bytes = v.words().map(|n| sprintf!("%.2x", n));
                let codes = (0..bytes.len() / 8).map(|i| bytes.slice(i * 8..=i * 8 + 7).join("."));
                codes.collect::<Values>().join(" ")
            }),
            ValueConvInv(|v, _| re!("[. ]+").split(v).map(|t| hex(t)).join(" ")),
            PrintConv(time_codes),
            PrintConvInv(time_codes_inv),
        ]),
        tag(0xc764, "FrameRate", &[
            Writable("rational64s"),
            WriteGroup("IFD0"),
            PrintConv(|v, _| int(v * 1000 + 0.5) / 1000),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0xc772, "TStop", &[
            Count(-1),
            Writable("rational64u"),
            WriteGroup("IFD0"),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.2f", t)).join("-")),
            PrintConvInv(|v, _| v.tr("-", " ", "")),
        ]),
        tag(0xc789, "ReelName", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0xc791, "OriginalDefaultFinalSize", &[Protected(1), Count(2), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0xc792, "OriginalBestQualitySize", &[Protected(1), Count(2), Writable("int32u"), WriteGroup("IFD0")]),
        tag(0xc793, "OriginalDefaultCropSize", &[
            Protected(1),
            Count(2),
            Writable("rational64u"),
            WriteGroup("IFD0"),
        ]),
        tag(0xc7a1, "CameraLabel", &[Writable("string"), WriteGroup("IFD0")]),
        tag(0xc7a3, "ProfileHueSatMapEncoding", &[
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Linear"), (1, "sRGB")]),
        ]),
        tag(0xc7a4, "ProfileLookTableEncoding", &[
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Linear"), (1, "sRGB")]),
        ]),
        tag(0xc7a5, "BaselineExposureOffset", &[Protected(1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xc7a6, "DefaultBlackRender", &[
            Protected(1),
            Writable("int32u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Auto"), (1, "None")]),
        ]),
        tag(0xc7a7, "NewRawImageDigest", &[
            Protected(1),
            Format("undef"),
            Count(16),
            Writable("int8u"),
            WriteGroup("IFD0"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| pack!("H*", v)),
        ]),
        tag(0xc7a8, "RawToPreviewGain", &[Protected(1), Writable("double"), WriteGroup("IFD0")]),
        tag(0xc7aa, "CacheVersion", &[
            Protected(1),
            Format("int8u"),
            Count(4),
            Writable("int32u"),
            WriteGroup("SubIFD2"),
            PrintConv(|v, _| v.tr(" ", ".", "")),
            PrintConvInv(|v, _| v.tr(".", " ", "")),
        ]),
        tag(0xc7b5, "DefaultUserCrop", &[Protected(1), Count(4), Writable("rational64u"), WriteGroup("SubIFD")]),
        tag(0xc7d5, "NikonNEFInfo", &[
            StartsWith(b"Nikon\0"),
            SubDirectory(&SubDir {
                start: Some(Start::Value(18)),
                base: Some(Base::Start(-8)),
                byte_order: "Unknown",
                ..SubDir::of(&nikon::NEF_INFO)
            }),
        ]),
        tag(0xc7d7, "ZIFMetadata", &[Binary]),
        tag(0xc7d8, "ZIFAnnotations", &[Binary]),
        tag(0xc7e9, "DepthFormat", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Unknown"), (1, "Linear"), (2, "Inverse")]),
        ]),
        tag(0xc7ea, "DepthNear", &[Protected(1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc7eb, "DepthFar", &[Protected(1), Writable("rational64u"), WriteGroup("IFD0")]),
        tag(0xc7ec, "DepthUnits", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Unknown"), (1, "Meters")]),
        ]),
        tag(0xc7ed, "DepthMeasureType", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(&[(0, "Unknown"), (1, "Optical Axis"), (2, "Optical Ray")]),
        ]),
        tag(0xc7ee, "EnhanceParams", &[Protected(1), Writable("string"), WriteGroup("IFD0")]),
        tag(0xcd2d, "ProfileGainTableMap", &[Binary, Protected(1), Writable("undef"), WriteGroup("SubIFD")]),
        tag(0xcd2e, "SemanticName", &[WriteGroup("SubIFD")]),
        tag(0xcd30, "SemanticInstanceID", &[WriteGroup("SubIFD")]),
        tag(0xcd31, "CalibrationIlluminant3", &[
            Protected(1),
            Writable("int16u"),
            WriteGroup("IFD0"),
            PrintMap(LIGHT_SOURCE),
        ]),
        tag(0xcd32, "CameraCalibration3", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xcd33, "ColorMatrix3", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xcd34, "ForwardMatrix3", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xcd35, "IlluminantData1", &[Protected(1), Writable("undef"), WriteGroup("IFD0")]),
        tag(0xcd36, "IlluminantData2", &[Protected(1), Writable("undef"), WriteGroup("IFD0")]),
        tag(0xcd37, "IlluminantData3", &[Protected(1), Writable("undef"), WriteGroup("IFD0")]),
        tag(0xcd38, "MaskSubArea", &[Count(4), WriteGroup("SubIFD")]),
        tag(0xcd39, "ProfileHueSatMapData3", &[
            Protected(1),
            Count(-1),
            Writable("float"),
            WriteGroup("IFD0"),
            LongBinary,
            ValueConv(|v, _| if v.len() > 64 { binary(v) } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0xcd3a, "ReductionMatrix3", &[Protected(1), Count(-1), Writable("rational64s"), WriteGroup("IFD0")]),
        tag(0xcd3f, "RGBTables", &[Binary, Protected(1), Writable("undef"), WriteGroup("IFD0")]),
        tag(0xcd40, "ProfileGainTableMap2", &[Binary, Protected(1), Writable("undef"), WriteGroup("IFD0")]),
        tag(0xcd41, "JUMBF", &[
            SubDirectory(&SubDir { dir_name: "JUMBF", byte_order: "BigEndian", ..SubDir::of(&jpeg2000::MAIN) }),
            Deletable,
        ]),
        tag(0xcd43, "ColumnInterleaveFactor", &[Protected(1), Writable("int32u"), WriteGroup("SubIFD")]),
        tag(0xcd44, "ImageSequenceInfo", &[
            Writable("undef"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&dng::IMAGE_SEQ) }),
        ]),
        tag(0xcd46, "ImageStats", &[Binary, Protected(1), Writable("undef"), WriteGroup("IFD0")]),
        tag(0xcd47, "ProfileDynamicRange", &[
            Writable("undef"),
            WriteGroup("IFD0"),
            SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&dng::PROFILE_DYNAMIC_RANGE) }),
        ]),
        tag(0xcd48, "ProfileGroupName", &[Protected(1), Format("string"), Writable("string"), WriteGroup("IFD0")]),
        tag(0xcd49, "JXLDistance", &[Writable("float"), WriteGroup("IFD0")]),
        tag(0xcd4a, "JXLEffort", &[Writable("int32u"), WriteGroup("IFD0")]),
        tag(0xcd4b, "JXLDecodeSpeed", &[Writable("int32u"), WriteGroup("IFD0")]),
        tag(0xcea1, "SEAL", &[
            Writable("string"),
            WriteGroup("IFD0"),
            SubTable(&xmp::SEAL),
            WriteCheck(|_, _| "Can only delete".into()),
        ]),
        tag(0xea1c, "Padding", &[
            Binary,
            Protected(1),
            Writable("undef"),
            RawConvInv(|v, _| re!("(?s)^..").replace(v, b"\x1c\xea")),
        ]),
        tag(0xea1d, "OffsetSchema", &[Protected(1), Writable("int32s")]),
        tag(0xfde8, "OwnerName", &[
            Condition(|cx| cx.get("TIFF_TYPE") != "DCR"),
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Owner's Name: ", v]),
        ]),
        tag(0xfde9, "SerialNumber", &[
            Condition(|cx| cx.get("TIFF_TYPE") != "DCR"),
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Serial Number: ", v]),
        ]),
        tag(0xfdea, "Lens", &[
            Condition(|cx| cx.get("TIFF_TYPE") != "DCR"),
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Lens: ", v]),
        ]),
        tag(0xfe00, "KDC_IFD", &[
            Group1("KDC_IFD"),
            SubDirectory(&SubDir {
                dir_name: "KDC_IFD",
                start: Some(Start::Offset(0)),
                ..SubDir::of(&kodak::KDC_IFD)
            }),
            SubIfd(1),
        ]),
        tag(0xfe4c, "RawFile", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Raw File: ", v]),
        ]),
        tag(0xfe4d, "Converter", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Converter: ", v]),
        ]),
        tag(0xfe4e, "WhiteBalance", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["White Balance: ", v]),
        ]),
        tag(0xfe51, "Exposure", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Exposure: ", v]),
        ]),
        tag(0xfe52, "Shadows", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Shadows: ", v]),
        ]),
        tag(0xfe53, "Brightness", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Brightness: ", v]),
        ]),
        tag(0xfe54, "Contrast", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Contrast: ", v]),
        ]),
        tag(0xfe55, "Saturation", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Saturation: ", v]),
        ]),
        tag(0xfe56, "Sharpness", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Sharpness: ", v]),
        ]),
        tag(0xfe57, "Smoothness", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Smoothness: ", v]),
        ]),
        tag(0xfe58, "MoireFilter", &[
            Avoid,
            Writable("string"),
            PsRaw,
            ValueConv(|v, _| re!("^.*: ").replace(v, "")),
            ValueConvInv(|v, _| cat!["Moire Filter: ", v]),
        ]),
    ],
    ..TableDef::new("Exif::Main")
};

/// Table for unknown IFD entries.
pub static UNKNOWN: TableDef = TableDef {
    groups: ["EXIF", "UnknownIFD", "Image"],
    write: Some(write_exif),
    tags: &[],
    ..TableDef::new("Exif::Unknown")
};

/// Main EXIF tag table.
pub static EXPOSURE_PROGRAM: Names = &[
    (0, "Not Defined"),
    (1, "Manual"),
    (2, "Program AE"),
    (3, "Aperture-priority AE"),
    (4, "Shutter speed priority AE"),
    (5, "Creative (Slow speed)"),
    (6, "Action (High speed)"),
    (7, "Portrait"),
    (8, "Landscape"),
    (9, "Bulb"),
];

/// Main EXIF tag table.
pub static METERING_MODE: Names = &[
    (0, "Unknown"),
    (1, "Average"),
    (2, "Center-weighted average"),
    (3, "Spot"),
    (4, "Multi-spot"),
    (5, "Multi-segment"),
    (6, "Partial"),
    (255, "Other"),
];

/// Main EXIF tag table.
pub static SENSING_METHOD: Names = &[
    (1, "Monochrome area"),
    (2, "One-chip color area"),
    (3, "Two-chip color area"),
    (4, "Three-chip color area"),
    (5, "Color sequential area"),
    (6, "Monochrome linear"),
    (7, "Trilinear"),
    (8, "Color sequential linear"),
];

/// Main EXIF tag table.
pub static FOCAL_PLANE_RESOLUTION_UNIT: Names = &[(1, "None"), (2, "inches"), (3, "cm"), (4, "mm"), (5, "um")];

fn sub_sec_time_value_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    if let Some(c) = re!(r"^(\d+)\s*$").captures(v) { c[1].clone() } else { re!(r"\.(\d+)").find(v, 1) }
}

/// "0.12 m (1.00 - 1.12 m)"
fn depth_of_field(v: &Value, _: &mut Cx<'_>) -> Value {
    let v = v.tr(",", ".", "").words(); // (in case the decimal point is a comma)
    if !v[1].truthy() {
        return sprintf!("inf (%.2f m - inf)", v[0]);
    }
    let depth = &v[1] - &v[0];
    let is_small = num_gt(&depth, 0) && num_lt(&depth, 0.02);
    sprintf!(if is_small { "%.3f m (%.3f - %.3f m)" } else { "%.2f m (%.2f - %.2f m)" }, depth, v[0], v[1])
}

/// The angle of the field of view, and its width if the distance is known.
fn field_of_view(_: &Value, cx: &mut Cx<'_>) -> Value {
    let val = cx.val.map(to_float);
    if !(val[0].truthy() && val[1].truthy()) {
        return Undef;
    }
    let mut factor = Value::from(1);
    if val[2].truthy() {
        let distance = &val[2] * 1000 - &val[0];
        if num_gt(&distance, 0) {
            factor += &val[0] / distance;
        }
    }
    let half = atan2(36, &val[0] * 2 * &val[1] * factor);
    let angle = &half * 360 / 3.14159;
    if val[2].truthy() && num_gt(&val[2], 0) && num_lt(&val[2], 10000) {
        return cat![angle, " ", &val[2] * 2 * sin(&half) / cos(&half)];
    }
    cat![angle]
}

/// The latitude and longitude in degrees for a position in nearly any form.
fn gps_position_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let with_letters = re!(r"(.*? ?[NS]?), ?(.*? ?[EW]?)$").captures(v);
    let numbers = || re!(r"^\s*(-?\d+(?:\.\d+)?)\s*(-?\d+(?:\.\d+)?)\s*$").captures(v);
    let Some(c) = with_letters.or_else(numbers) else { return Undef };
    require("GPS");
    let latitude = to_degrees(&c[1].to_str(), true, Some(Coord::Lat));
    cat![latitude, " ", to_degrees(&c[2].to_str(), true, Some(Coord::Lon))]
}

/// The lens is only known if its number has a name, or if the tag has the name.
fn lens_id_source(v: &Value, cx: &mut Cx<'_>) -> Value {
    let has_names = match cx.names_of("LensType") {
        Conv::List(list) => list.first().is_some_and(Conv::is_lookup),
        names => names.is_lookup(),
    };
    when(has_names || re!(r"(mm|\d/F)").is_match(&cx.val[0]), v)
}

/// The lens. If several have the same number, its other properties say which one it is.
fn lens_id(_: &Value, cx: &mut Cx<'_>) -> Value {
    let mut names = Conv::None;
    let mut source = 0;
    // LensType2 is better for the E-mount lenses of Sony. It is 0x8000 or greater then, or 0 for some older lenses and
    // for some of other makers.
    let lens2 = &cx.val[9];
    if lens2.is_defined() && ((lens2 & 0x8000).truthy() || num_eq(lens2, 0)) {
        // (it is often 0 for GM lenses, but LensType3 is right)
        source = if num_eq(lens2, 0) && (&cx.val[10] & 0x8000).truthy() { 10 } else { 9 };
        names = cx.names_of("LensType2");
    }
    // Canon has another number for RF lenses
    if cx.val[12].truthy() {
        source = 12;
        names = cx.names_of("RFLensType");
    }
    if source > 0 {
        cx.val[0] = cx.val[source].clone();
        cx.prt[0] = cx.prt[source].clone();
    }
    let lens = print_lens_id(cx.et, &cx.prt[0], names, &cx.prt[8], &cx.val);
    // the focal length shows whether there is a converter (Pentax K-3)
    if cx.val[11].truthy() && cx.val[1].truthy() && lens.truthy() {
        let factor = &cx.val[1] / &cx.val[11];
        if num_gt(&factor, 1.1) {
            return cat![lens, sprintf!(" + %.1fx converter", factor)];
        }
    }
    lens
}

/// The preview that can be read, which may be the second one.
fn preview_image(v: &Value, cx: &mut Cx<'_>) -> Value {
    if cx.val[3].truthy() && cx.val[4].truthy() && text_ne(&cx.val[0], &cx.val[3]) {
        cx.found_again(&["PreviewImageStart (1)".into(), "PreviewImageLength (1)".into(), "PreviewImageValid".into()]);
    }
    if cx.val[2].is_defined() && !cx.val[2].truthy() {
        return Undef;
    }
    cx.image(v, "PreviewImage")
}

/// A preview in the format JPEG XL.
fn preview_jxl(v: &Value, cx: &mut Cx<'_>) -> Value {
    more_images(v, cx);
    cx.use_groups_of(v);
    let image = Value::from(cx.et.extract_binary(&cx.val[0], &cx.val[1], Some("PreviewJXL")));
    let start = re!(r"(?s)^(Binary data|\xff\x0a|\x00\x00\x00\x0cJXL \x0d\x0a......ftypjxl )");
    if !start.is_match(image.or_missing("$image")) {
        let message = cat![cx.tag, " is not a valid JXL image"];
        cx.warn_minor(message, 1);
        return Undef;
    }
    binary(image)
}

/// A date and time with the fraction of a second and the time zone of other tags.
fn sub_sec_date(_: &Value, cx: &mut Cx<'_>) -> Value {
    let val = &cx.val;
    let mut date = Undef;
    if val[1].is_defined() && let Some(c) = re!(r"^(\d+)").captures(&val[1]) {
        // (there may be a fraction already, although there shouldn't)
        let is_first = std::cell::Cell::new(true);
        let new = re!(r"( \d{2}:\d{2}:\d{2})(\.\d)?").replace_all(&val[0], |time: &Groups| {
            if time[2].is_defined() || !is_first.replace(false) { time[0].clone() } else { cat![time[1], ".", c[1]] }
        });
        if !is_first.get() {
            date = new;
        }
    }
    if val[2].is_defined()
        && !re!("[-+]").is_match(&val[0])
        && let Some(c) = re!(r"^([-+])(\d{1,2}):(\d{2})").captures(&val[2])
    {
        date = cat![date.truthy_or(&val[0]), sprintf!("%s%.2d:%.2d", c[1], c[2], c[3])];
    }
    date
}

/// A SubIFD of a full-size JPEG in a TIFF image of Sony shows that this is an ARW file.
fn is_sub_ifd(cx: &mut Cx<'_>) -> bool {
    let is_sony = cx.get("DIR_NAME") == "IFD0" && cx.get("FILE_TYPE") == "TIFF" && cx.make().starts_with("SONY");
    let has = |cx: &Cx<'_>, name: &str, n: i64| cx.get(name).truthy() && num_eq(cx.get(name), n);
    if !is_sony || !has(cx, "SubfileType", 1) || !has(cx, "Compression", 6) {
        return true;
    }
    let data = cx.data.to_str();
    set_arw(cx, &data)
}

/// The thumbnail is usually in IFD1. If IFD0 of an NEF file has one that is compressed, it is an NRW file.
fn is_thumbnail(cx: &mut Cx<'_>) -> bool {
    let dir = cx.get("DIR_NAME");
    if cx.get("TIFF_TYPE") == "NEF" && dir == "IFD0" && num_eq(cx.get("Compression"), 6) {
        cx.tiff_type = "NRW".into();
        cx.override_file_type("NRW", None, None);
    }
    dir == "IFD1" || dir == "IFD0" && re!("^(RIFF|MOV)$").is_match(cx.get("FILE_TYPE"))
}

/// The texts end with a null byte, and there may be spaces before it.
pub fn copyright(v: &Value, cx: &mut Cx<'_>) -> Value {
    let v = re!(r" *\x00").replace(v, "\n");
    let v = re!(r"(?s) *\x00.*").replace(v, "");
    let v = re!(r"\n\z").replace(v, "");
    // (this is the only EXIF tag with such a text that isn't a "string")
    let charset = cx.option("CharsetEXIF");
    if charset.truthy() { cx.decode_text(&v, &charset) } else { v }
}

/// The copyright of the photographer and that of the editor are on different lines.
pub fn copyright_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    // (this isn't done by the format, which is "undef")
    let charset = cx.option("CharsetEXIF");
    let v = if charset.truthy() && !v.contains("\0") { cx.encode_text(v, &charset) } else { v.clone() };
    let Some(c) = re!(r"(?s)(.*?)\s*[\n\r]+\s*(.*)").captures(&v) else { return v };
    match (c[1].len(), c[2].len()) {
        (_, 0) => c[1].clone(),
        // (the first one is a space if there is only the other one)
        (0, _) => cat![" \0", c[2]],
        _ => cat![c[1], "\0", c[2]],
    }
}

/// The names of the components: "Y, Cb, Cr, -"
fn components(v: &Value, inverse: bool, names: &Lookup) -> Value {
    let mut parts = re!(r",?\s+").split(v);
    if !inverse {
        let name = |n: &Value| names.look_up(n).unwrap_or_else(|| cat!["Err (", n, ")"]);
        return parts.map(name).join(", ");
    }
    // "YCbCr" and "RGB" can be written as well
    if parts.len() == 1 {
        parts = re!("(Y|Cb|Cr|R|G|B)").find_all(&parts[0]);
    }
    let mut numbers = Values::default();
    for part in parts.iter() {
        let part = part.lc().to_text().to_string();
        let Some((n, _)) = names.numbers.iter().find(|(_, name)| name.to_lowercase() == part) else { return Undef };
        numbers.push(*n);
    }
    while numbers.len() < 4 {
        numbers.push(0);
    }
    numbers.join(", ")
}

/// "Off" and "On" can be written.
fn flash_value(v: &Value, inverse: bool, _: &Lookup) -> Value {
    if !inverse || !re!("(?i)^(off|on)$").is_match(v) {
        return Undef;
    }
    if v.lc() == "off" { 0x00.into() } else { 0x01.into() }
}

/// Pairs of a use and whether it is allowed.
fn learning_opt_out_in(v: &Value, _: &mut Cx<'_>) -> Value {
    let a = v.words();
    let name = |i: usize| {
        let names = if i % 2 == 1 { USE } else { IND };
        names.look_up(&a[i]).map_or_else(|| cat!["Unknown(", a[i], ")"], Value::from)
    };
    (1..a.len()).map(name).collect::<Values>().join("; ")
}

fn learning_opt_out_in_inv(v: &Value, cx: &mut Cx<'_>) -> Value {
    let a = re!("; ?").split(v);
    let mut numbers = list![int(Value::from(a.len()) / 2)];
    for (i, name) in a.iter().enumerate() {
        let names = if i % 2 == 1 { IND } else { USE };
        let (n, is_ambiguous) = reverse_lookup_all(name, Conv::Map(names));
        if n.is_undef() {
            let how_many = if is_ambiguous { "multiple" } else { "no" };
            cx.set_warning(cat!["Can't convert \"", name, "\" (", how_many, " matches)"]);
            return Undef;
        }
        numbers.push(n);
    }
    numbers.join(" ")
}

/// Exposure times, with two 16-bit numbers after the first seven.
fn exposure_times(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut times = Values::default();
    let mut pos = 0;
    loop {
        let is_short = pos == 56 || pos == 58;
        let end = pos + if is_short { 2 } else { 8 };
        if end > v.len() as i64 {
            return times.join(" ");
        }
        times.push(if is_short { get16u(v, pos) } else { get_rational64u(v, pos) });
        pos = end;
    }
}

/// The directory is removed when the file is written.
fn no_directory(_: &mut ExifTool, _: &mut DirInfo, _: Table) -> Option<Str> {
    None
}

/// SMPTE time codes: "2010-09-08T12:34:56.12+01:00"
fn time_codes(v: &Value, _: &mut Cx<'_>) -> Value {
    let bytes = re!("[. ]+").split(v).map(|n| hex(n));
    let mut codes = Values::default();
    for i in 0..bytes.len() / 8 {
        let a = bytes.slice(i * 8..=i * 8 + 7);
        let time = sprintf!("%.2x:%.2x:%.2x.%.2x", &a[3] & 0x3f, &a[2] & 0x7f, &a[1] & 0x7f, &a[0] & 0x3f);
        if !(&a[3] & 0x80).truthy() {
            codes.push(time);
            continue;
        }
        // there are a date and a time zone
        let zone = time_code_zone((&a[7] & 0x3f).to_int());
        let hours = zone.or_missing("$tz");
        let date = if (&a[7] & 0x80).truthy() {
            // the date is the number of a day, and the time is UTC
            let [h, m, s, frame] = re!("[:.]").split(&time).array();
            let days = sprintf!("%x%.2x%.2x", a[6], a[5], a[4]) - 40587;
            let date = unix_time(days * 24 * 3600 + ((h + hours) * 60 + m) * 60 + s, false);
            re!(r"^(\d+):(\d+):(\d+) ").replace(cat![date, ".", frame], "$1-$2-$3T")
        } else {
            let year = sprintf!("%.2x", a[6]) + 1900;
            let year = if num_lt(&year, 1970) { year + 100 } else { year };
            sprintf!("%d-%.2x-%.2xT%s", year, a[5], a[4], time)
        };
        codes.push(if zone.is_defined() { cat![date, time_zone(&zone * 60)] } else { date });
    }
    codes.join(" ")
}

/// The bytes of time codes for texts like "2010-09-08T12:34:56.12+01:00".
fn time_codes_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let mut codes = Values::default();
    for code in v.words().iter() {
        let parts = re!("T").split(code).reversed();
        let mut time = parts[0].clone();
        let mut zone = Value::from(0x39); // (this stands for an unknown one)
        if let Some(c) = re!(r"([-+])(\d+):(\d+)$").captures(&time) {
            let (is_west, hours, minutes) = (c[1] == "-", &c[2], &c[3]);
            if num_eq(minutes, 0) {
                zone = if is_west { hex(hours) } else { hex(0x26 - hours) };
            } else if num_eq(minutes, 30) && is_west {
                zone = hours + 0x0a;
                if num_gt(&zone, 0x0f) {
                    zone += 0x0a;
                }
            } else if num_eq(minutes, 30) {
                zone = 0x3f - hours;
                if num_lt(&zone, 0x3a) {
                    zone -= 0x0a;
                }
            } else if num_eq(minutes, 45) && !is_west && num_eq(hours, 12) {
                zone = 0x32.into();
            }
            time = time.substr(0, (time.len() - c[0].len()) as i64);
        }
        let mut time = re!("[:.]").split(&time);
        while time.len() < 4 {
            time.push("00");
        }
        let mut date = Value::from(".00.00.00.00");
        if parts[1].truthy() {
            let d = re!("[-]").split(&parts[1]);
            if d.len() < 3 {
                continue;
            }
            date = sprintf!(".%.2d.%.2d.%.2d.%.2x", d[2], d[1], &d[0] % 100, zone);
            time[0] = sprintf!("%.2x", hex(&time[0]) + 0xc0);
        }
        codes.push(cat![time.slice(0..=3).reversed().join("."), date]);
    }
    codes.join(" ")
}

/// Find the other images of this kind. The names of the tags with their position and size end in a number.
fn more_images(v: &Value, cx: &mut Cx<'_>) {
    if !(cx.val[2].truthy() && cx.val[3].truthy()) {
        return;
    }
    let (mut start, mut length) = (v.get("2"), v.get("3"));
    for n in 2.. {
        cx.found_again(&[start, length]);
        start = cat![v.get("0"), " (", n, ")"];
        length = cat![v.get("1"), " (", n, ")"];
        if !cx.value_of(&start).is_defined() || !cx.value_of(&length).is_defined() {
            return;
        }
    }
}

/// The time zone in hours for its number in a time code. It is undefined if this isn't a time zone.
fn time_code_zone(n: i64) -> Value {
    // (the digits of most numbers are the decimal ones of the time zone)
    let decimal = if n & 0x0f > 9 { 100 } else { (n >> 4) * 10 + (n & 0x0f) };
    match decimal {
        0..13 => (-decimal).into(),
        13..26 => (26 - decimal).into(),
        32 => 12.75.into(),
        28..=31 => 0.into(),
        100 => {
            let hours = match n {
                0..0x10 => 10 - n,
                0x10..0x20 => 20 - n,
                0x20..0x30 => 53 - n,
                _ => 63 - n,
            };
            (hours as f64 + if n < 0x20 { -0.5 } else { 0.5 }).into()
        }
        _ => Undef,
    }
}
