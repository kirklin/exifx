// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write JPEG 2000 meta information.

use super::{cbor, exif, icc_profile, iptc, json, jxl, photoshop, xmp};
use super::def::{choice, id, info, key, tag, text_id, Data, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::tiff::{process_exif, write_tiff};
use crate::formats::jpeg2000::{process_boxes, process_brotli, process_jumb, process_jumd, write_boxes, write_brotli};
use crate::value::*;

/// JPEG2000 codestream markers.
pub static J2C_MARKER: Names = &[
    (79, "SOC"),
    (81, "SIZ"),
    (82, "COD"),
    (83, "COC"),
    (85, "TLM"),
    (87, "PLM"),
    (88, "PLT"),
    (92, "QCD"),
    (93, "QCC"),
    (94, "RGN"),
    (95, "POD"),
    (96, "PPM"),
    (97, "PPT"),
    (99, "CRG"),
    (100, "CME"),
    (112, "DCO"),
    (113, "VMS"),
    (114, "DFS"),
    (115, "ADS"),
    (116, "MCT"),
    (117, "MCC"),
    (118, "NLT"),
    (119, "MIC"),
    (120, "CBD"),
    (144, "SOT"),
    (145, "SOP"),
    (146, "EPH"),
    (147, "SOD"),
];

/// Map of where information is written in JPEG2000 image.
pub static JP2_MAP: TextNames = &[
    ("EXIF", "IFD0"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("ICC_Profile", "colr"),
    ("IFD0", "UUID-EXIF"),
    ("IFD1", "IFD0"),
    ("IPTC", "UUID-IPTC"),
    ("InteropIFD", "ExifIFD"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("UUID-EXIF", "JP2"),
    ("UUID-IPTC", "JP2"),
    ("UUID-XMP", "JP2"),
    ("XMP", "UUID-XMP"),
    ("colr", "jp2h"),
    ("jp2h", "JP2"),
];

/// Map of where information is written in a JXL image.
pub static JXL_MAP: TextNames = &[
    ("EXIF", "IFD0"),
    ("Exif", "JP2"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("IFD0", "Exif"),
    ("IFD1", "IFD0"),
    ("InteropIFD", "ExifIFD"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("XMP", "xml "),
];

/// UUID's for writable UUID directories (by tag name)
pub static UUID: &[(&str, &[u8])] = &[
    ("UUID-EXIF", b"JpgTiffExif->JP2"),
    ("UUID-EXIF2", b""),
    ("UUID-EXIF_bad", b"0"),
    ("UUID-IPTC", b"3\xc7\xa4\xd2\xb8\x1dG#\xa0\xba\xf1\xa3\xe0\x97\xad8"),
    ("UUID-XMP", b"\xbez\xcf\xcb\x97\xa9B\xe8\x9cq\x99\x94\x91\xe3\xaf\xac"),
];

pub static RESOLUTION_UNIT: Names = &[
    (-3, "km"),
    (-2, "100 m"),
    (-1, "10 m"),
    (0, "m"),
    (1, "10 cm"),
    (2, "cm"),
    (3, "mm"),
    (4, "0.1 mm"),
    (5, "0.01 mm"),
    (6, "um"),
];

pub static CAPTURE_RESOLUTION: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int8s",
    tags: &[
        tag(0, "CaptureYResolution", &[Format("rational32u")]),
        tag(4, "CaptureXResolution", &[Format("rational32u")]),
        tag(8, "CaptureYResolutionUnit", &[PrintMap(RESOLUTION_UNIT)]),
        tag(9, "CaptureXResolutionUnit", &[PrintMap(RESOLUTION_UNIT)]),
    ],
    ..TableDef::binary("Jpeg2000::CaptureResolution")
};

pub static COLOR_SPEC: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int8s",
    writable: "1",
    write_group: "colr",
    data_members: &[id(0)],
    is_sub_dir: &[id(3)],
    tags: &[
        tag(0, "ColorSpecMethod", &[
            Protected(1),
            RawConv(|v, cx| cx.keep("ColorSpecMethod", v)),
            PrintMap(&[(1, "Enumerated"), (2, "Restricted ICC"), (3, "Any ICC"), (4, "Vendor Color")]),
        ]),
        tag(1, "ColorSpecPrecedence", &[Protected(1)]),
        tag(2, "ColorSpecApproximation", &[
            Protected(1),
            PrintMap(&[
                (0, "Not Specified"),
                (1, "Accurate"),
                (2, "Exceptional Quality"),
                (3, "Reasonable Quality"),
                (4, "Poor Quality"),
            ]),
        ]),
        choice(id(3), &[
            info("ICC_Profile", &[
                Condition(|cx| cx.get("ColorSpecMethod") == 2 || cx.get("ColorSpecMethod") == 3),
                FormatOf("undef", |cx| Value::from(cx.size - 3)),
                SubTable(&icc_profile::MAIN),
            ]),
            info("ColorSpace", &[
                Condition(|cx| cx.get("ColorSpecMethod") == 1),
                Protected(1),
                Format("int32u"),
                PrintMap(&[
                    (0, "Bi-level"),
                    (1, "YCbCr(1)"),
                    (3, "YCbCr(2)"),
                    (4, "YCbCr(3)"),
                    (9, "PhotoYCC"),
                    (11, "CMY"),
                    (12, "CMYK"),
                    (13, "YCCK"),
                    (14, "CIELab"),
                    (15, "Bi-level(2)"),
                    (16, "sRGB"),
                    (17, "Grayscale"),
                    (18, "sYCC"),
                    (19, "CIEJab"),
                    (20, "e-sRGB"),
                    (21, "ROMM-RGB"),
                    (22, "YPbPr(1125/60)"),
                    (23, "YPbPr(1250/50)"),
                    (24, "e-sYCC"),
                ]),
            ]),
            info("ColorSpecData", &[Binary, Protected(1), FormatOf("undef", |cx| Value::from(cx.size - 3))]),
        ]),
    ],
    ..TableDef::binary_rw("Jpeg2000::ColorSpec")
};

pub static DISPLAY_RESOLUTION: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int8s",
    tags: &[
        tag(0, "DisplayYResolution", &[Format("rational32u")]),
        tag(4, "DisplayXResolution", &[Format("rational32u")]),
        tag(8, "DisplayYResolutionUnit", &[PrintMap(RESOLUTION_UNIT)]),
        tag(9, "DisplayXResolutionUnit", &[PrintMap(RESOLUTION_UNIT)]),
    ],
    ..TableDef::binary("Jpeg2000::DisplayResolution")
};

/// (also see <http://developer.apple.com/mac/library/documentation/QuickTime/QTFF/QTFFChap1/qtff1.html>)
pub static FILE_TYPE: TableDef = TableDef {
    groups: ["", "", "Video"],
    format: "int32u",
    tags: &[
        tag(0, "MajorBrand", &[
            Format("undef[4]"),
            PrintText(&[
                ("jp2 ", "JPEG 2000 Image (.JP2)"),
                ("jph ", "High-throughput JPEG 2000 (.JPH)"),
                ("jpm ", "JPEG 2000 Compound Image (.JPM)"),
                ("jpx ", "JPEG 2000 with extensions (.JPX)"),
                ("jxl ", "JPEG XL Image (.JXL)"),
            ]),
        ]),
        tag(1, "MinorVersion", &[Format("undef[4]"), ValueConv(|v, _| sprintf!("%x.%x.%x", unpack("nCC", v)))]),
        tag(2, "CompatibleBrands", &[
            FormatOf("undef", |cx| Value::from(cx.size - 8)),
            IsList,
            ValueConv(|v, _| {
                let brands = re!("(?s).{4}").find_all(v);
                brands.iter().filter(|b| !b.contains("\0")).cloned().collect::<Values>().into()
            }),
        ]),
    ],
    ..TableDef::binary("Jpeg2000::FileType")
};

pub static IMAGE_HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ImageHeight", &[Format("int32u")]),
        tag(4, "ImageWidth", &[Format("int32u")]),
        tag(8, "NumberOfComponents", &[Format("int16u")]),
        tag(10, "BitsPerComponent", &[PrintConv(|v, _| {
            if v == 0xff {
                return "Variable".into();
            }
            let sign = if (v & 0x80).truthy() { "Signed" } else { "Unsigned" };
            cat![(v & 0x7f) + 1, " Bits, ", sign]
        })]),
        tag(11, "Compression", &[PrintMap(&[
            (0, "Uncompressed"),
            (1, "Modified Huffman"),
            (2, "Modified READ"),
            (3, "Modified Modified READ"),
            (4, "JBIG"),
            (5, "JPEG"),
            (6, "JPEG-LS"),
            (7, "JPEG 2000"),
            (8, "JBIG2"),
        ])]),
    ],
    ..TableDef::binary("Jpeg2000::ImageHeader")
};

/// JUMBF description box.
pub static JUMD: TableDef = TableDef {
    groups: ["JUMBF", "JUMBF", "Image"],
    process: Some(process_jumd),
    tags: &[
        key("id", "JUMDID", &[Description("JUMD ID")]),
        key("label", "JUMDLabel", &[]),
        key("sig", "JUMDSignature", &[PrintConv(|v, _| unpack1("H*", v))]),
        key("toggles", "JUMDToggles", &[
            Unknown,
            PrintBits(&[(0, "Requestable"), (1, "Label"), (2, "ID"), (3, "Signature")]),
        ]),
        key("type", "JUMDType", &[
            ValueConv(|v, _| unpack1("H*", v)),
            PrintConv(|v, _| {
                let mut items = re!(r"^(\w{8})(\w{4})(\w{4})(\w{16})$").groups(v);
                if items.is_empty() {
                    return v.clone();
                }
                let ascii = pack!("H*", items[0]);
                if re!("^[a-zA-Z0-9]{4}$").is_match(&ascii) {
                    items[0] = cat!["(", ascii, ")"];
                }
                items.join("-")
            }),
        ]),
    ],
    ..TableDef::new("Jpeg2000::JUMD")
};

/// JPEG 2000 "box" (ie. atom) names Note: only tags with a defined "Format" are extracted.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_boxes),
    write: Some(write_boxes),
    more: &[("PREFERRED", Data::Int(1))],
    tags: &[
        key("Exif", "EXIF", &[SubDirectory(&SubDir {
            dir_name: "EXIF",
            start: Some(Start::AfterName),
            process: Some(process_exif),
            write: Some(write_tiff),
            ..SubDir::of(&exif::MAIN)
        })]),
        key("asoc", "Association", &[SubDirectory(&SubDir { ..SubDir::new() })]),
        key("bfdb", "BinaryDataType", &[
            Format("undef"),
            JumbfSuffix("Type"),
            ValueConv(|v, _| {
                let t = v.substr_from(1);
                let t = re!(r"\x00+$").replace(&t, "");
                re!(r"\x00").replace(&t, ", ")
            }),
        ]),
        key("bfil", "BinaryFilter", &[]),
        key("bidb", "BinaryData", &[Group2("Preview"), Binary, Format("undef"), JumbfSuffix("Data")]),
        key("bpcc", "BitsPerComponent", &[]),
        choice(text_id("brob"), &[
            info("BrotliXMP", &[
                DataCondition(|cx| re!("(?i)^xml ").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_brotli),
                    write: Some(write_brotli),
                    ..SubDir::of(&xmp::MAIN)
                }),
            ]),
            info("BrotliEXIF", &[
                DataCondition(|cx| re!("(?i)^exif").is_match(cx.data)),
                SubDirectory(&SubDir {
                    process: Some(process_brotli),
                    write: Some(write_brotli),
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("BrotliJUMB", &[
                DataCondition(|cx| re!("(?i)^jumb").is_match(cx.data)),
                SubDirectory(&SubDir { process: Some(process_brotli), ..SubDir::of(&MAIN) }),
            ]),
        ]),
        key("c2sh", "C2PASaltHash", &[Format("undef"), JumbfSuffix("Salt"), ValueConv(|v, _| unpack1("H*", v))]),
        key("cbor", "CBORData", &[Binary, Protected(1), SubTable(&cbor::MAIN)]),
        key("cdef", "ComponentDefinition", &[]),
        key("cgrp", "ColorGroup", &[]),
        key("chck", "DigitalSignature", &[]),
        key("cmap", "ComponentMapping", &[]),
        key("colr", "ColorSpecification", &[SubTable(&COLOR_SPEC)]),
        key("comp", "Composition", &[]),
        key("copt", "CompositionOptions", &[]),
        key("cref", "Cross-Reference", &[]),
        key("creg", "CodestreamRegistration", &[]),
        key("drep", "DesiredReproductions", &[]),
        key("dtbl", "DataReference", &[]),
        key("flst", "FragmentList", &[]),
        key("free", "Free", &[]),
        key("ftbl", "FragmentTable", &[]),
        key("ftyp", "FileType", &[SubTable(&FILE_TYPE)]),
        key("gtso", "GraphicsTechnologyStandardOutput", &[]),
        key("hrgm", "GainMapImage", &[Group2("Preview"), Binary, Format("undef")]),
        key("ihdr", "ImageHeader", &[SubTable(&IMAGE_HEADER)]),
        key("inst", "InstructionSet", &[]),
        key("jP\x1a\x1a", "JP2Signature", &[]),
        key("jP  ", "JP2Signature", &[]),
        key("jbrd", "JPEGReconstructionData", &[SubTable(&jxl::JBRD)]),
        choice(text_id("jp2c"), &[
            info("ContiguousCodestream", &[Condition(|cx| !cx.get("jumd_level").truthy())]),
            info("PreviewImage", &[Group2("Preview"), Binary, Format("undef")]),
        ]),
        key("jp2h", "JP2Header", &[SubDirectory(&SubDir { ..SubDir::new() })]),
        key("jp2i", "IntellectualProperty", &[SubTable(&xmp::MAIN)]),
        key("jpch", "CodestreamHeader", &[SubDirectory(&SubDir { ..SubDir::new() })]),
        key("jplh", "CompositingLayerHeader", &[SubDirectory(&SubDir { ..SubDir::new() })]),
        key("json", "JSONData", &[Binary, Protected(1), SubTable(&json::MAIN), BlockExtract]),
        key("jumb", "JUMBFBox", &[SubDirectory(&SubDir { process: Some(process_jumb), ..SubDir::of(&MAIN) })]),
        key("jumd", "JUMBFDescr", &[SubTable(&JUMD)]),
        key("jxlc", "JXLCodestream", &[SubTable(&jxl::MAIN)]),
        key("jxlp", "PartialJXLCodestream", &[SubTable(&jxl::MAIN)]),
        key("lbl ", "Label", &[Format("string")]),
        key("mdat", "MediaData", &[]),
        key("mp7b", "MPEG7Binary", &[]),
        key("nlst", "NumberList", &[]),
        key("opct", "Opacity", &[]),
        key("pclr", "Palette", &[]),
        key("prfl", "Profile", &[]),
        key("res ", "Resolution", &[SubDirectory(&SubDir { ..SubDir::new() })]),
        key("resc", "CaptureResolution", &[SubTable(&CAPTURE_RESOLUTION)]),
        key("resd", "DisplayResolution", &[SubTable(&DISPLAY_RESOLUTION)]),
        key("roid", "ROIDescription", &[]),
        key("rreq", "ReaderRequirements", &[]),
        key("uinf", "UUIDInfo", &[SubDirectory(&SubDir { ..SubDir::new() })]),
        key("ulst", "UUIDList", &[]),
        key("url ", "URL", &[Format("string")]),
        choice(text_id("uuid"), &[
            info("UUID-EXIF", &[
                DataCondition(|cx| {
                    cx.data.starts_with("JpgTiffExif->JP2") && !cx.data.starts_with("JpgTiffExif->JP2Exif\0\0")
                }),
                SubDirectory(&SubDir {
                    dir_name: "EXIF",
                    start: Some(Start::Value(16)),
                    process: Some(process_exif),
                    write: Some(write_tiff),
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("UUID-EXIF2", &[
                StartsWith(b"\x05\x37\xcd\xab\x9d\x0c\x44\x31\xa7\x2a\xfa\x56\x1f\x2a\x11\x3e"),
                SubDirectory(&SubDir {
                    dir_name: "EXIF",
                    start: Some(Start::Value(16)),
                    process: Some(process_exif),
                    write: Some(write_tiff),
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("UUID-EXIF_bad", &[
                StartsWith(b"JpgTiffExif->JP2"),
                SubDirectory(&SubDir {
                    dir_name: "EXIF",
                    start: Some(Start::Value(22)),
                    process: Some(process_exif),
                    write: Some(write_tiff),
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("UUID-IPTC", &[
                StartsWith(b"\x33\xc7\xa4\xd2\xb8\x1d\x47\x23\xa0\xba\xf1\xa3\xe0\x97\xad\x38"),
                SubDirectory(&SubDir { start: Some(Start::Value(16)), ..SubDir::of(&iptc::MAIN) }),
            ]),
            info("UUID-IPTC2", &[
                StartsWith(b"\x09\xa1\x4e\x97\xc0\xb4\x42\xe0\xbe\xbf\x36\xdf\x6f\x0c\xe3\x6f"),
                SubDirectory(&SubDir { start: Some(Start::Value(16)), ..SubDir::of(&iptc::MAIN) }),
            ]),
            info("UUID-XMP", &[
                StartsWith(b"\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac"),
                SubDirectory(&SubDir { start: Some(Start::Value(16)), ..SubDir::of(&xmp::MAIN) }),
            ]),
            info("UUID-GeoJP2", &[
                StartsWith(b"\xb1\x4b\xf8\xbd\x08\x3d\x4b\x43\xa5\xae\x8c\xd7\xd5\xa6\xce\x03"),
                SubDirectory(&SubDir {
                    start: Some(Start::Value(16)),
                    process: Some(process_exif),
                    ..SubDir::of(&exif::MAIN)
                }),
            ]),
            info("UUID-Photoshop", &[
                StartsWith(b"\x2c\x4c\x01\x00\x85\x04\x40\xb9\xa0\x3e\x56\x21\x48\xd6\xdf\xeb"),
                SubDirectory(&SubDir { start: Some(Start::Value(16)), ..SubDir::of(&photoshop::MAIN) }),
            ]),
            info("UUID-C2PAClaimSignature", &[
                StartsWith(b"\x63\x32\x63\x73\x00\x11\x00\x10\x80\x00\x00\xaa\x00\x38\x9b\x71"),
                SubDirectory(&SubDir { start: Some(Start::Value(16)), ..SubDir::of(&cbor::MAIN) }),
            ]),
            info("UUID-Signature", &[
                StartsWith(b"\x63\x61\x73\x67\x00\x11\x00\x10\x80\x00\x00\xaa\x00\x38\x9b\x71"),
                Format("undef"),
                ValueConv(|v, _| v.substr_from(16)),
            ]),
            info("UUID-Unknown", &[]),
        ]),
        choice(text_id("xml "), &[
            info("XML", &[
                Condition(|cx| !cx.get("IsJXL").truthy()),
                Binary,
                Protected(1),
                IsList,
                Writable("undef"),
                SubTable(&xmp::XML),
                BlockExtract,
            ]),
            info("XMP", &[SubTable(&xmp::MAIN)]),
        ]),
    ],
    ..TableDef::new("Jpeg2000::Main")
};
