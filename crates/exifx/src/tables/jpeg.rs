// SPDX-License-Identifier: GPL-3.0-or-later
//! Definitions for uncommon JPEG segments.

use super::{
    afcp, app12, canon_raw, canon_vrd, casio, dji, exif, flashpix, flir, foto_station, gopro, hp, icc_profile, infi_ray,
    jfif, jpeg2000, kodak, mie, mpf, pentax, photo_mechanic, photoshop, print_date, print_im, qualcomm, ricoh, samsung,
    scalado, stim, trailer, unknown, xmp,
};
use super::def::{choice, id, info, key, tag, text_id, Data, Lookup, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::jpeg::{process_jpeg_hdr, process_ocad};
use crate::value::*;

pub static YCBCR_SUB_SAMPLING: TextNames = &[
    ("1 1", "YCbCr4:4:4 (1 1)"),
    ("1 2", "YCbCr4:4:0 (1 2)"),
    ("1 4", "YCbCr4:4:1 (1 4)"),
    ("2 1", "YCbCr4:2:2 (2 1)"),
    ("2 2", "YCbCr4:2:0 (2 2)"),
    ("2 4", "YCbCr4:2:1 (2 4)"),
    ("4 1", "YCbCr4:1:1 (4 1)"),
    ("4 2", "YCbCr4:1:0 (4 2)"),
];

/// APP0 AVI1 segment.
pub static AVI1: TableDef = TableDef {
    groups: ["APP0", "AVI1", "Image"],
    first_entry: Some(0),
    tags: &[tag(0, "InterleavedField", &[PrintMap(&[(0, "Not Interleaved"), (1, "Odd"), (2, "Even")])])],
    ..TableDef::binary("JPEG::AVI1")
};

/// Adobe APP14 refs: <http://partners.adobe.com/public/developer/en/ps/sdk/5116.DCT_Filter.pdf>
/// <http://java.sun.com/j2se/1.5.0/docs/api/javax/imageio/metadata/doc-files/jpeg_metadata.html#color>.
pub static ADOBE: TableDef = TableDef {
    groups: ["APP14", "Adobe", "Image"],
    format: "int16u",
    tags: &[
        tag(0, "DCTEncodeVersion", &[]),
        tag(1, "APP14Flags0", &[PrintLookup(&Lookup {
            numbers: &[(0, "(none)")],
            bits: Some(&[(15, "Encoded with Blend=1 downsampling")]),
            ..Lookup::EMPTY
        })]),
        tag(2, "APP14Flags1", &[PrintLookup(&Lookup {
            numbers: &[(0, "(none)")],
            bits: Some(&[]),
            ..Lookup::EMPTY
        })]),
        tag(3, "ColorTransform", &[
            Format("int8u"),
            PrintMap(&[(0, "Unknown (RGB or CMYK)"), (1, "YCbCr"), (2, "YCCK")]),
        ]),
    ],
    ..TableDef::binary("JPEG::Adobe")
};

/// AdobeCM APP13 (no references)
pub static ADOBE_CM: TableDef = TableDef {
    groups: ["APP13", "AdobeCM", "Image"],
    format: "int16u",
    tags: &[tag(0, "AdobeCMType", &[])],
    ..TableDef::binary("JPEG::AdobeCM")
};

/// EPPIM APP6 (Toshiba PrintIM) segment.
pub static EPPIM: TableDef = TableDef {
    groups: ["APP6", "EPPIM", "Image"],
    tags: &[tag(0xc4a5, "PrintIM", &[
        Description("Print Image Matching"),
        Writable("undef"),
        SubTable(&print_im::MAIN),
    ])],
    ..TableDef::new("JPEG::EPPIM")
};

/// GraphicConverter APP15.
pub static GRAPH_CONV: TableDef = TableDef {
    groups: ["APP15", "GraphConv", "Image"],
    tags: &[key("Q", "Quality", &[])],
    ..TableDef::new("JPEG::GraphConv")
};

/// JPEG-HDR APP11 information.
pub static HDR: TableDef = TableDef {
    groups: ["APP11", "JPEG-HDR", "Image"],
    process: Some(process_jpeg_hdr),
    tag_prefix: Some(""),
    tags: &[
        key("RatioImage", "", &[Group2("Preview"), Binary]),
        key("alp", "Alpha", &[]),
        key("bet", "Beta", &[]),
        key("cor", "CorrectionMethod", &[]),
        key("ln0", "", &[Description("Ln0")]),
        key("ln1", "", &[Description("Ln1")]),
        key("s2n", "", &[Description("S2n")]),
        key("ver", "JPEG-HDRVersion", &[]),
    ],
    ..TableDef::new("JPEG::HDR")
};

/// HDR gain information.
pub static HDR_GAIN_INFO: TableDef = TableDef {
    groups: ["APP10", "AROT", "Image"],
    tags: &[
        tag(6, "HDRGainCurveSize", &[Format("int32u")]),
        tag(10, "HDRGainCurve", &[Binary, FormatOf("int32uRev", |cx| cx.val[6].clone())]),
    ],
    ..TableDef::binary("JPEG::HDRGainInfo")
};

/// JPS APP3 segment.
pub static JPS: TableDef = TableDef {
    groups: ["APP3", "JPS", "Image"],
    tags: &[
        tag(8, "HdrLength", &[
            Hidden,
            Format("int16u"),
            RawConv(|v, cx| {
                cx.set("HdrLength", v);
                Undef
            }),
        ]),
        tag(10, "JPSSeparation", &[
            Format("int32u"),
            RawConv(|v, cx| {
                cx.set("MediaType", v & 0xff);
                if cx.get("MediaType") != 1 {
                    return Undef;
                }
                v >> 24 & 0xff
            }),
        ]),
        tag(11, "JPSFlags", &[PrintBits(&[(0, "Half height"), (1, "Half width"), (2, "Left field first")])]),
        choice(id(12), &[
            info("JPSLayout", &[
                Condition(|cx| cx.get("MediaType") == 0),
                PrintMap(&[(0, "Both Eyes"), (1, "Left Eye"), (2, "Right Eye")]),
            ]),
            info("JPSLayout", &[
                Condition(|cx| cx.get("MediaType") == 1),
                PrintMap(&[(1, "Interleaved"), (2, "Side By Side"), (3, "Over Under"), (4, "Anaglyph")]),
            ]),
        ]),
        tag(13, "JPSType", &[
            Hook(
                |cx| { cx.var_size += (cx.get("HdrLength") - 4).to_int(); },
            ),
            PrintMap(&[(0, "Mono"), (1, "Stereo")]),
        ]),
        tag(16, "JPSComment", &[Format("string")]),
    ],
    ..TableDef::binary("JPEG::JPS")
};

/// (most of the tags in this table are for documentation purposes only)
pub static MAIN: TableDef = TableDef {
    tags: &[
        choice(text_id("APP0"), &[
            info("JFIF", &[StartsWith(b"JFIF\0"), SubTable(&jfif::MAIN)]),
            info("JFXX", &[StartsWith(b"JFXX\0\x10"), SubTable(&jfif::EXTENSION)]),
            info("CIFF", &[
                DataCondition(|cx| re!("(?s)^(II|MM).{4}HEAPJPGM").is_match(cx.data)),
                SubTable(&canon_raw::MAIN),
            ]),
            info("AVI1", &[StartsWith(b"AVI1"), SubTable(&AVI1)]),
            info("Ocad", &[StartsWith(b"Ocad"), SubTable(&OCAD)]),
        ]),
        choice(text_id("APP1"), &[
            info("EXIF", &[StartsWith(b"Exif\0"), SubTable(&exif::MAIN)]),
            info("ExtendedXMP", &[
                DataCondition(|cx| re!(r"^http://ns.adobe.com/xmp/extension/\x00").is_match(cx.data)),
                SubTable(&xmp::MAIN),
            ]),
            info("XMP", &[
                DataCondition(|cx| cx.data.starts_with("http") || cx.data.contains("<exif:")),
                SubTable(&xmp::MAIN),
            ]),
            info("QVCI", &[StartsWith(b"QVCI\0"), SubTable(&casio::QVCI)]),
            info("FLIR", &[StartsWith(b"FLIR\0"), SubTable(&flir::FFF)]),
            info("RawThermalImage", &[
                DataCondition(|cx| re!(r"^PARROT\x00(II\x2a\x00|MM\x00\x2a)").is_match(cx.data)),
                Group0("APP1"),
                Group1("Parrot"),
                Group2("Preview"),
                Binary,
                RawConv(|v, _| v.substr_from(7)),
            ]),
        ]),
        choice(text_id("APP10"), &[
            info("Comment", &[StartsWith(b"UNICODE\0")]),
            info("HDRGainInfo", &[
                DataCondition(|cx| re!(r"(?s)^AROT\x00\x00.{4}").is_match(cx.data)),
                SubTable(&HDR_GAIN_INFO),
            ]),
        ]),
        choice(text_id("APP11"), &[
            info("JPEG-HDR", &[StartsWith(b"HDR_RI "), SubTable(&HDR)]),
            info("JUMBF", &[StartsWith(b"JP"), SubTable(&jpeg2000::MAIN)]),
        ]),
        choice(text_id("APP12"), &[
            info("PictureInfo", &[
                DataCondition(|cx| re!(r"(\[picture info\]|Type=)").is_match(cx.data)),
                SubTable(&app12::PICTURE_INFO),
            ]),
            info("Ducky", &[StartsWith(b"Ducky"), SubTable(&app12::DUCKY)]),
        ]),
        choice(text_id("APP13"), &[
            info("Photoshop", &[
                DataCondition(|cx| re!(r"^(Photoshop 3.0\x00|Adobe_Photoshop2.5)").is_match(cx.data)),
                SubTable(&photoshop::MAIN),
            ]),
            info("Adobe_CM", &[StartsWith(b"Adobe_CM"), SubTable(&ADOBE_CM)]),
        ]),
        key("APP14", "Adobe", &[StartsWith(b"Adobe"), Set("Writable", Data::Int(2)), SubTable(&ADOBE)]),
        key("APP15", "GraphicConverter", &[
            DataCondition(|cx| re!(r"^Q\s*(\d+)").is_match(cx.data)),
            SubTable(&GRAPH_CONV),
        ]),
        choice(text_id("APP2"), &[
            info("ICC_Profile", &[StartsWith(b"ICC_PROFILE\0"), SubTable(&icc_profile::MAIN)]),
            info("FPXR", &[StartsWith(b"FPXR\0"), SubTable(&flashpix::MAIN)]),
            info("MPF", &[StartsWith(b"MPF\0"), SubTable(&mpf::MAIN)]),
            info("InfiRayVersion", &[
                DataCondition(|cx| re!(r"(?s)^....IJPEG\x00").is_match(cx.data)),
                SubTable(&infi_ray::VERSION),
            ]),
            info("UniformResourceName", &[StartsWith(b"urn:"), Group1("APP2")]),
            info("PreviewImage", &[
                DataCondition(|cx| re!(r"(?s)^(|QVGA\x00|BGTH|XMTH.{5})\xff\xd8").is_match(cx.data)),
                Group1("APP2"),
                Group2("Preview"),
            ]),
        ]),
        choice(text_id("APP3"), &[
            info("Meta", &[
                DataCondition(|cx| re!(r"^(Meta|META|Exif)\x00\x00").is_match(cx.data)),
                SubTable(&kodak::META),
            ]),
            info("Stim", &[StartsWith(b"Stim\0"), SubTable(&stim::MAIN)]),
            info("JPS", &[StartsWith(b"_JPSJPS_"), SubTable(&JPS)]),
            info("ThermalData", &[
                Condition(|cx| cx.make() == "DJI"),
                Group0("APP3"),
                Group1("DJI"),
                Group2("Image"),
                Binary,
            ]),
            info("ImagingData", &[
                Condition(|cx| cx.get("HasIJPEG").truthy()),
                Group0("APP3"),
                Group1("InfiRay"),
                Group2("Image"),
                Binary,
            ]),
            info("PreviewImage", &[StartsWith(b"\xff\xd8\xff\xdb")]),
        ]),
        choice(text_id("APP4"), &[
            info("Scalado", &[StartsWith(b"SCALADO\0"), SubTable(&scalado::MAIN)]),
            info("FPXR", &[StartsWith(b"FPXR\0"), SubTable(&flashpix::MAIN)]),
            info("QualcommDualCamera", &[
                StartsWith(b"Qualcomm Dual Camera Attributes"),
                SubTable(&qualcomm::DUAL_CAMERA),
            ]),
            info("InfiRayFactory", &[
                Condition(|_| {
                    // (this has a mistake in ExifTool, so there is never such a tag)
                    fail("Can't find string terminator '\"' anywhere before EOF").truthy()
                }),
                SubTable(&infi_ray::FACTORY),
            ]),
            info("ThermalParams", &[
                DataCondition(|cx| cx.make() == "DJI" && cx.data.starts_with(b"\xaa\x55\x12\x06")),
                SubTable(&dji::THERMAL_PARAMS),
            ]),
            info("ThermalParams2", &[
                DataCondition(|cx| {
                    cx.make() == "DJI" && re!(r"(?s)^(.{32})?.{32}\x2c\x01\x20\x00").is_match(cx.data)
                }),
                SubTable(&dji::THERMAL_PARAMS2),
            ]),
            info("ThermalParams3", &[
                DataCondition(|cx| cx.make() == "DJI" && re!(r"(?s)^.{32}\xaa\x55\x38\x00").is_match(cx.data)),
                SubTable(&dji::THERMAL_PARAMS3),
            ]),
            info("PreviewImage", &[]),
        ]),
        choice(text_id("APP5"), &[
            info("RMETA", &[StartsWith(b"RMETA\0"), SubTable(&ricoh::RMETA)]),
            info("SamsungUniqueID", &[
                DataCondition(|cx| cx.data.contains("ssuniqueid\0")),
                SubTable(&samsung::APP5),
            ]),
            info("InfiRayPicture", &[Condition(|cx| cx.get("HasIJPEG").truthy()), SubTable(&infi_ray::PICTURE)]),
            info("ThermalCalibration", &[
                Condition(|cx| cx.make() == "DJI"),
                Group0("APP5"),
                Group1("DJI"),
                Group2("Image"),
                Binary,
            ]),
            info("PreviewImage", &[]),
        ]),
        choice(text_id("APP6"), &[
            info("EPPIM", &[StartsWith(b"EPPIM\0"), SubTable(&EPPIM)]),
            info("NITF", &[StartsWith(b"NTIF\0"), SubTable(&NITF)]),
            info("HP_TDHD", &[StartsWith(b"TDHD\x01\0\0\0"), SubTable(&hp::TDHD)]),
            info("GoPro", &[StartsWith(b"GoPro\0"), SubTable(&gopro::GPMF)]),
            info("InfiRayMixMode", &[Condition(|cx| cx.get("HasIJPEG").truthy()), SubTable(&infi_ray::MIX_MODE)]),
            info("DJI_DTAT", &[
                DataCondition(|cx| re!(r"(?s)^DTAT\x00\x00.\{").is_match(cx.data)),
                Group0("APP6"),
                Group1("DJI"),
                ValueConv(|v, _| v.substr_from(7)),
            ]),
        ]),
        choice(text_id("APP7"), &[
            info("Pentax", &[StartsWith(b"PENTAX \0"), SubTable(&pentax::MAIN)]),
            info("Ricoh", &[StartsWith(b"RICOH\0"), SubTable(&pentax::MAIN)]),
            info("Huawei", &[StartsWith(b"HUAWEI\0\0"), SubTable(&unknown::MAIN)]),
            info("Qualcomm", &[StartsWith(b"\x1aQualcomm Camera Attributes"), SubTable(&qualcomm::MAIN)]),
            info("InfiRayOpMode", &[Condition(|cx| cx.get("HasIJPEG").truthy()), SubTable(&infi_ray::OP_MODE)]),
            info("DJI-DBG", &[StartsWith(b"DJI-DBG\0"), SubTable(&dji::INFO)]),
        ]),
        choice(text_id("APP8"), &[
            info("SPIFF", &[StartsWith(b"SPIFF\0"), SubTable(&SPIFF)]),
            info("InfiRayIsothermal", &[
                Condition(|cx| cx.get("HasIJPEG").truthy()),
                SubTable(&infi_ray::ISOTHERMAL),
            ]),
            info("SEAL", &[StartsWith(b"SEAL\0"), SubTable(&xmp::SEAL)]),
        ]),
        choice(text_id("APP9"), &[
            info("MediaJukebox", &[StartsWith(b"Media Jukebox\0"), SubTable(&MEDIA_JUKEBOX)]),
            info("InfiRaySensor", &[Condition(|cx| cx.get("HasIJPEG").truthy()), SubTable(&infi_ray::SENSOR)]),
            info("SEAL", &[StartsWith(b"SEAL\0"), SubTable(&xmp::SEAL)]),
        ]),
        key("COM", "Comment", &[Set("Writable", Data::Int(2))]),
        key("DQT", "DefineQuantizationTable", &[]),
        key("SOF", "StartOfFrame", &[SubTable(&SOF)]),
        choice(text_id("Trailer"), &[
            info("AFCP", &[DataCondition(|cx| re!(r"(?s)AXS(!|\*).{8}$").is_match(cx.data)), SubTable(&afcp::MAIN)]),
            info("CanonVRD", &[
                DataCondition(|cx| re!(r"(?s)CANON OPTIONAL DATA\x00.{44}$").is_match(cx.data)),
                SubTable(&canon_vrd::MAIN),
            ]),
            info("FotoStation", &[
                DataCondition(|cx| re!(r"\xa1\xb2\xc3\xd4$").is_match(cx.data)),
                SubTable(&foto_station::MAIN),
            ]),
            info("PhotoMechanic", &[
                DataCondition(|cx| re!("cbipcbbl$").is_match(cx.data)),
                SubTable(&photo_mechanic::MAIN),
            ]),
            info("MIE", &[
                DataCondition(|cx| {
                    re!(r"(?s)~\x00\x04\x00zmie~\x00\x00\x06.{4}[\x10\x18]\x04$").is_match(cx.data)
                        || re!(r"(?s)~\x00\x04\x00zmie~\x00\x00\x0a.{8}[\x10\x18]\x08$").is_match(cx.data)
                }),
                SubTable(&mie::MAIN),
            ]),
            info("MPF", &[SubTable(&mpf::MAIN)]),
            info("Samsung", &[DataCondition(|cx| re!("QDIOBS$").is_match(cx.data)), SubTable(&samsung::TRAILER)]),
            info("Vivo", &[
                DataCondition(|cx| re!(r#"^(streamdata|vivo\{")"#).is_match(cx.data)),
                SubTable(&trailer::VIVO),
            ]),
            info("OnePlus", &[SubTable(&trailer::ONE_PLUS)]),
            info("Google", &[SubTable(&trailer::GOOGLE)]),
            info("EmbeddedVideo", &[DataCondition(|cx| re!("(?s)^.{4}ftyp").is_match(cx.data))]),
            info("Insta360", &[DataCondition(|cx| re!("8db42d694ccc418790edff439fe026bf$").is_match(cx.data))]),
            info("NikonApp", &[DataCondition(|cx| re!(r"\x00{6}/NIKON APP$").is_match(cx.data))]),
            info("SonyHiddenData", &[StartsWith(b"U&\x11\x05\0")]),
            info("PreviewImage", &[StartsWith(b"\xff\xd8\xff"), Set("Writable", Data::Int(2))]),
        ]),
    ],
    ..TableDef::new("JPEG::Main")
};

/// APP9 Media Jukebox segment.
pub static MEDIA_JUKEBOX: TableDef = TableDef {
    groups: ["XML", "MediaJukebox", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Album", "", &[]),
        key("Caption", "", &[]),
        key("Date", "", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time((v - (70 * 365 + 17 + 2)) * 24 * 3600, false)),
            PrintConv(print_date),
        ]),
        key("Keywords", "", &[]),
        key("Name", "", &[]),
        key("People", "", &[]),
        key("Places", "", &[]),
        key("Tool_Name", "", &[]),
        key("Tool_Version", "", &[]),
    ],
    ..TableDef::new("JPEG::MediaJukebox")
};

/// APP6 NITF segment (National Imagery Transmission Format)
pub static NITF: TableDef = TableDef {
    groups: ["APP6", "NITF", "Image"],
    tags: &[
        tag(0, "NITFVersion", &[Format("int8u[2]"), ValueConv(|v, _| sprintf!("%d.%.2d", v.words()))]),
        tag(2, "ImageFormat", &[ValueConv(|v, _| chr((v & 0xff).to_int())), PrintText(&[("B", "IMode B")])]),
        tag(3, "BlocksPerRow", &[Format("int16u")]),
        tag(5, "BlocksPerColumn", &[Format("int16u")]),
        tag(7, "ImageColor", &[PrintMap(&[(0, "Monochrome")])]),
        tag(8, "BitDepth", &[]),
        tag(9, "ImageClass", &[PrintMap(&[(0, "General Purpose"), (4, "Tactical Imagery")])]),
        tag(10, "JPEGProcess", &[PrintMap(&[
            (1, "Baseline sequential DCT, Huffman coding, 8-bit samples"),
            (4, "Extended sequential DCT, Huffman coding, 12-bit samples"),
        ])]),
        tag(11, "Quality", &[]),
        tag(12, "StreamColor", &[PrintMap(&[(0, "Monochrome")])]),
        tag(13, "StreamBitDepth", &[]),
        tag(14, "Flags", &[Format("int32u"), PrintConv(|v, _| sprintf!("0x%x", v))]),
    ],
    ..TableDef::binary("JPEG::NITF")
};

/// APP0 Ocad segment.
pub static OCAD: TableDef = TableDef {
    groups: ["APP0", "Ocad", "Image"],
    process: Some(process_ocad),
    first_entry: Some(0),
    tag_prefix: Some("Ocad"),
    tags: &[key("Rev", "OcadRevision", &[Format("string[6]")])],
    ..TableDef::new("JPEG::Ocad")
};

pub static SOF: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("BitsPerSample", "", &[]),
        key("ColorComponents", "", &[]),
        key("EncodingProcess", "", &[
            PrintHex,
            PrintMap(&[
                (0, "Baseline DCT, Huffman coding"),
                (1, "Extended sequential DCT, Huffman coding"),
                (2, "Progressive DCT, Huffman coding"),
                (3, "Lossless, Huffman coding"),
                (5, "Sequential DCT, differential Huffman coding"),
                (6, "Progressive DCT, differential Huffman coding"),
                (7, "Lossless, Differential Huffman coding"),
                (9, "Extended sequential DCT, arithmetic coding"),
                (0xa, "Progressive DCT, arithmetic coding"),
                (0xb, "Lossless, arithmetic coding"),
                (0xd, "Sequential DCT, differential arithmetic coding"),
                (0xe, "Progressive DCT, differential arithmetic coding"),
                (0xf, "Lossless, differential arithmetic coding"),
            ]),
        ]),
        key("ImageHeight", "", &[]),
        key("ImageWidth", "", &[]),
        key("YCbCrSubSampling", "", &[PrintText(YCBCR_SUB_SAMPLING)]),
    ],
    ..TableDef::new("JPEG::SOF")
};

/// APP8 SPIFF segment. Refs: 1) <http://www.fileformat.info/format/spiff/> 2) <http://www.jpeg.org/public/spiff.pdf>.
pub static SPIFF: TableDef = TableDef {
    groups: ["APP8", "SPIFF", "Image"],
    tags: &[
        tag(0, "SPIFFVersion", &[Format("int8u[2]"), PrintConv(|v, _| v.tr(" ", ".", ""))]),
        tag(2, "ProfileID", &[PrintMap(&[
            (0, "Not Specified"),
            (1, "Continuous-tone Base"),
            (2, "Continuous-tone Progressive"),
            (3, "Bi-level Facsimile"),
            (4, "Continuous-tone Facsimile"),
        ])]),
        tag(3, "ColorComponents", &[]),
        tag(6, "ImageHeight", &[Format("int32u")]),
        tag(10, "ImageWidth", &[Format("int32u")]),
        tag(14, "ColorSpace", &[PrintMap(&[
            (0, "Bi-level"),
            (1, "YCbCr, ITU-R BT 709, video"),
            (2, "No color space specified"),
            (3, "YCbCr, ITU-R BT 601-1, RGB"),
            (4, "YCbCr, ITU-R BT 601-1, video"),
            (8, "Gray-scale"),
            (9, "PhotoYCC"),
            (10, "RGB"),
            (11, "CMY"),
            (12, "CMYK"),
            (13, "YCCK"),
            (14, "CIELab"),
        ])]),
        tag(15, "BitsPerSample", &[]),
        tag(16, "Compression", &[PrintMap(&[
            (0, "Uncompressed, interleaved, 8 bits per sample"),
            (1, "Modified Huffman"),
            (2, "Modified READ"),
            (3, "Modified Modified READ"),
            (4, "JBIG"),
            (5, "JPEG"),
        ])]),
        tag(17, "ResolutionUnit", &[PrintMap(&[(0, "None"), (1, "inches"), (2, "cm")])]),
        tag(18, "YResolution", &[Format("int32u")]),
        tag(22, "XResolution", &[Format("int32u")]),
    ],
    ..TableDef::binary("JPEG::SPIFF")
};
