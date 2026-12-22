// SPDX-License-Identifier: GPL-3.0-or-later
//! Read/write Photoshop IRB meta information.

use super::{exif, icc_profile, iptc, print_date, xmp, Cx};
use super::def::{id, key, tag, Data, Names, Start, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::ExifTool;
use crate::engine::tiff::{process_exif, write_tiff};
use crate::formats::photoshop::{
    convert_pascal_string, process_annotations, process_channel_options, process_document_data, process_layers,
    process_photoshop,
};
use crate::value::*;
use crate::write::photoshop::write_photoshop;

/// PrintFlags bit definitions.
pub static PRINT_FLAGS: Names = &[
    (0, "Labels"),
    (1, "Corner crop marks"),
    (2, "Color bars"),
    (3, "Registration marks"),
    (4, "Negative"),
    (5, "Emulsion down"),
    (6, "Interpolate"),
    (7, "Description"),
    (8, "Print flags"),
];

/// Map of where information is stored in PSD image.
pub static PSD_MAP: TextNames = &[
    ("EXIFInfo", "Photoshop"),
    ("ExifIFD", "IFD0"),
    ("GPS", "IFD0"),
    ("GlobParamIFD", "IFD0"),
    ("ICC_Profile", "Photoshop"),
    ("IFD0", "EXIFInfo"),
    ("IFD1", "IFD0"),
    ("IPTC", "Photoshop"),
    ("InteropIFD", "ExifIFD"),
    ("MakerNotes", "ExifIFD"),
    ("PrintIM", "IFD0"),
    ("SubIFD", "IFD0"),
    ("XMP", "Photoshop"),
];

/// Photoshop Notes annotations.
pub static ANNOTATIONS: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_annotations),
    tags: &[
        key("NoteAuthors", "", &[IsList]),
        key("NoteCount", "", &[]),
        key("NoteDates", "", &[
            Group2("Time"),
            IsList,
            ValueConv(|v, _| {
                let Some(c) = re!(r"^D:(\d{4})(\d\d)(\d\d)(\d\d)(\d\d)(\d\d)(.*)").captures(v) else {
                    return v.clone();
                };
                let mut date = cat![c[1], ":", c[2], ":", c[3], " ", c[4], ":", c[5], ":", c[6]];
                if let Some(c) = re!(r"^([-+]\d\d)'(\d\d)'").captures(&c[7]) {
                    // (ExifTool also looks for a "Z" then, but has lost the text, and gives a warning)
                    warn_undefined(missing("$7"), "pattern match (m//)");
                    date = cat![date, c[1], ":", c[2]];
                }
                if c[7].starts_with("Z") {
                    date = cat![date, "Z"];
                }
                date
            }),
            PrintConv(print_date),
        ]),
        key("NoteRectangles", "", &[IsList]),
        key("NoteTexts", "", &[IsList]),
        key("NoteTypes", "", &[IsList]),
    ],
    ..TableDef::new("Photoshop::Annotations")
};

/// Photoshop channel options.
pub static CHANNEL_OPTIONS: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_channel_options),
    more: &[("VARS", Data::Map(&[("IS_BINARY", Data::Int(1))]))],
    tags: &[
        tag(0x0000, "ChannelColorSpace", &[
            Format("int16u"),
            PrintMap(&[(0, "RGB"), (1, "HSB"), (2, "CMYK"), (7, "Lab"), (8, "Grayscale")]),
        ]),
        tag(0x0002, "ChannelColorData", &[Format("int16u[4]")]),
        tag(0x000b, "ChannelOpacity", &[PrintConv(|v, _| cat![v, "%"])]),
        tag(0x000c, "ChannelColorIndicates", &[PrintMap(&[
            (0, "Selected Areas"),
            (1, "Masked Areas"),
            (2, "Spot Color"),
        ])]),
    ],
    ..TableDef::new("Photoshop::ChannelOptions")
};

/// Photoshop clipping path information (resource 0x0bb7)
pub static CLIPPING_PATH_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int8u",
    tags: &[
        tag(0, "ClippingPathName", &[
            Format("var_pstring"),
            ValueConv(|v, cx| cx.decode_text(v, cx.option("CharsetPhotoshop").truthy_or("Latin"))),
        ]),
        tag(1, "ClippingPathFlatness", &[Format("fixed32s")]),
        tag(5, "ClippingPathFillRule", &[
            Format("int16u"),
            PrintMap(&[(0, "Same as Path"), (1, "Even-odd"), (2, "Nonzero Winding")]),
        ]),
    ],
    ..TableDef::binary("Photoshop::ClippingPathInfo")
};

/// Tags extracted from ImageSourceData found in TIFF images.
pub static DOCUMENT_DATA: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_document_data),
    tags: &[key("Layr", "Layers", &[SubTable(&LAYERS)]), key("Lr16", "Layers", &[SubTable(&LAYERS)])],
    ..TableDef::new("Photoshop::DocumentData")
};

/// Photoshop PSD file header.
pub static HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16u",
    tags: &[
        tag(6, "NumChannels", &[]),
        tag(7, "ImageHeight", &[Format("int32u")]),
        tag(9, "ImageWidth", &[Format("int32u")]),
        tag(11, "BitDepth", &[]),
        tag(12, "ColorMode", &[PrintMap(&[
            (0, "Bitmap"),
            (1, "Grayscale"),
            (2, "Indexed"),
            (3, "RGB"),
            (4, "CMYK"),
            (7, "Multichannel"),
            (8, "Duotone"),
            (9, "Lab"),
        ])]),
    ],
    ..TableDef::binary("Photoshop::Header")
};

/// Image data.
pub static IMAGE_DATA: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(0, "Compression", &[
        Format("int16u"),
        PrintMap(&[(0, "Uncompressed"), (1, "RLE"), (2, "ZIP without prediction"), (3, "ZIP with prediction")]),
    ])],
    ..TableDef::binary("Photoshop::ImageData")
};

/// Photoshop JPEG quality record.
pub static JPEG_QUALITY: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16s",
    data_members: &[id(1)],
    tags: &[
        tag(0, "PhotoshopQuality", &[IsWritable, PrintConv(|v, _| v + 4), PrintConvInv(|v, _| v - 4)]),
        tag(1, "PhotoshopFormat", &[
            RawConv(|v, cx| cx.keep("PhotoshopFormat", v)),
            PrintMap(&[(0, "Standard"), (1, "Optimized"), (257, "Progressive")]),
        ]),
        tag(2, "ProgressiveScans", &[
            Condition(|cx| cx.get("PhotoshopFormat") == 0x0101),
            PrintMap(&[(1, "3 Scans"), (2, "4 Scans"), (3, "5 Scans")]),
        ]),
    ],
    ..TableDef::binary_rw("Photoshop::JPEG_Quality")
};

/// Layer information.
pub static LAYERS: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_layers),
    tags: &[
        key("_xbnd", "LayerBlendModes", &[
            Format("undef"),
            IsList,
            RawConv(|v, _| if byte_order() == "II" { pack!("N*", unpack("V*", v)) } else { v.clone() }),
            PrintText(&[
                ("colr", "Color"),
                ("dark", "Darken"),
                ("diff", "Difference"),
                ("diss", "Dissolve"),
                ("div ", "Color Dodge"),
                ("dkCl", "Darker Color"),
                ("fdiv", "Divide"),
                ("fsub", "Subtract"),
                ("hLit", "Hard Light"),
                ("hMix", "Hard Mix"),
                ("hue ", "Hue"),
                ("idiv", "Color Burn"),
                ("lLit", "Linear Light"),
                ("lbrn", "Linear Burn"),
                ("lddg", "Linear Dodge"),
                ("lgCl", "Lighter Color"),
                ("lite", "Lighten"),
                ("lum ", "Luminosity"),
                ("mul ", "Multiply"),
                ("norm", "Normal"),
                ("over", "Overlay"),
                ("pLit", "Pin Light"),
                ("pass", "Pass Through"),
                ("sLit", "Soft Light"),
                ("sat ", "Saturation"),
                ("scrn", "Screen"),
                ("smud", "Exclusion"),
                ("vLit", "Vivid Light"),
            ]),
        ]),
        key("_xcnt", "LayerCount", &[Format("int16u")]),
        key("_xnam", "LayerNames", &[
            Format("string"),
            IsList,
            ValueConv(|v, cx| {
                let charset = cx.option("CharsetPhotoshop").truthy_or("Latin");
                cx.decode_text(v, &charset)
            }),
        ]),
        key("_xopc", "LayerOpacities", &[
            Format("int8u"),
            IsList,
            ValueConv(|v, _| 100 * v / 255),
            PrintConv(|v, _| sprintf!("%d%%", v)),
        ]),
        key("_xrct", "LayerRectangles", &[Format("int32u"), Count(4), IsList]),
        key("_xvis", "LayerVisible", &[
            Format("int8u"),
            IsList,
            ValueConv(|v, _| v & 0x02),
            PrintMap(&[(0, "Yes"), (2, "No")]),
        ]),
        key("lclr", "LayerColors", &[
            Format("int16u"),
            Count(1),
            IsList,
            PrintMap(&[
                (0, "None"),
                (1, "Red"),
                (2, "Orange"),
                (3, "Yellow"),
                (4, "Green"),
                (5, "Blue"),
                (6, "Violet"),
                (7, "Gray"),
            ]),
        ]),
        key("lsct", "LayerSections", &[
            Format("int32u"),
            Count(1),
            IsList,
            PrintMap(&[(0, "Layer"), (1, "Folder (open)"), (2, "Folder (closed)"), (3, "Divider")]),
        ]),
        key("luni", "LayerUnicodeNames", &[
            IsList,
            RawConv(|v, cx| {
                if v.len() < 4 {
                    return "".into();
                }
                let len = get32u(v, 0);
                cx.decode_text(&v.substr(4, (len * 2).to_int()), "UTF16")
            }),
        ]),
        key("lyid", "LayerIDs", &[Description("Layer IDs"), Unknown, Format("int32u"), IsList]),
        key("shmd", "LayerModifyDates", &[
            Group2("Time"),
            IsList,
            RawConv(|v, _| {
                let Some(c) = re!("(?s)layerTime(doub|buod)(.{8})").captures(v) else {
                    return "".into();
                };
                get_double(&c[2], 0)
            }),
            ValueConv(|v, _| if v.len() != 0 { unix_time(v, true) } else { "".into() }),
            PrintConv(print_layer_date),
        ]),
    ],
    ..TableDef::new("Photoshop::Layers")
};

/// Photoshop APP13 tag table (set Unknown flag for information we don't want to display normally)
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_photoshop),
    write: Some(write_photoshop),
    tags: &[
        tag(0x03e8, "Photoshop2Info", &[Unknown]),
        tag(0x03e9, "MacintoshPrintInfo", &[Unknown]),
        tag(0x03ea, "XMLData", &[Unknown, Binary]),
        tag(0x03eb, "Photoshop2ColorTable", &[Unknown]),
        tag(0x03ed, "ResolutionInfo", &[SubTable(&RESOLUTION)]),
        tag(0x03ee, "AlphaChannelsNames", &[ValueConv(|v, cx| convert_pascal_string(cx, &v.to_str()).into())]),
        tag(0x03ef, "DisplayInfo", &[Unknown]),
        tag(0x03f0, "PStringCaption", &[Unknown]),
        tag(0x03f1, "BorderInformation", &[Unknown]),
        tag(0x03f2, "BackgroundColor", &[Unknown]),
        tag(0x03f3, "PrintFlags", &[Unknown, Format("int8u"), PrintConv(print_flags)]),
        tag(0x03f4, "BW_HalftoningInfo", &[Unknown]),
        tag(0x03f5, "ColorHalftoningInfo", &[Unknown]),
        tag(0x03f6, "DuotoneHalftoningInfo", &[Unknown]),
        tag(0x03f7, "BW_TransferFunc", &[Unknown]),
        tag(0x03f8, "ColorTransferFuncs", &[Unknown]),
        tag(0x03f9, "DuotoneTransferFuncs", &[Unknown]),
        tag(0x03fa, "DuotoneImageInfo", &[Unknown]),
        tag(0x03fb, "EffectiveBW", &[Unknown, Format("int8u")]),
        tag(0x03fc, "ObsoletePhotoshopTag1", &[Unknown]),
        tag(0x03fd, "EPSOptions", &[Unknown]),
        tag(0x03fe, "QuickMaskInfo", &[Unknown]),
        tag(0x03ff, "ObsoletePhotoshopTag2", &[Unknown]),
        tag(0x0400, "TargetLayerID", &[Unknown, Format("int16u")]),
        tag(0x0401, "WorkingPath", &[Unknown]),
        tag(0x0402, "LayersGroupInfo", &[Unknown, Format("int16u")]),
        tag(0x0403, "ObsoletePhotoshopTag3", &[Unknown]),
        tag(0x0404, "IPTCData", &[SubDirectory(&SubDir { dir_name: "IPTC", ..SubDir::of(&iptc::MAIN) })]),
        tag(0x0405, "RawImageMode", &[Unknown]),
        tag(0x0406, "JPEG_Quality", &[SubTable(&JPEG_QUALITY)]),
        tag(0x0408, "GridGuidesInfo", &[Unknown]),
        tag(0x0409, "PhotoshopBGRThumbnail", &[
            Group2("Preview"),
            Protected(1),
            Writable("undef"),
            RawConv(|v, cx| {
                let img = v.substr_from(0x1c);
                cx.valid_image(&img)
            }),
            ValueConvInv(thumbnail_inv),
        ]),
        tag(0x040a, "CopyrightFlag", &[
            Group2("Author"),
            Writable("int8u"),
            ValueConv(|v, _| unpack("C*", v).join(" ")),
            ValueConvInv(|v, _| pack!("C*", v.words())),
            PrintMap(&[(0, "False"), (1, "True")]),
        ]),
        tag(0x040b, "URL", &[Group2("Author"), Writable("string")]),
        tag(0x040c, "PhotoshopThumbnail", &[
            Group2("Preview"),
            Protected(1),
            Writable("undef"),
            RawConv(|v, cx| {
                let img = v.substr_from(0x1c);
                cx.valid_image(&img)
            }),
            ValueConvInv(thumbnail_inv),
        ]),
        tag(0x040d, "GlobalAngle", &[
            Writable("int32u"),
            ValueConv(|v, _| unpack1("N", v)),
            ValueConvInv(|v, _| pack!("N", v)),
        ]),
        tag(0x040e, "ColorSamplersResource", &[Unknown]),
        tag(0x040f, "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        tag(0x0410, "Watermark", &[Unknown, Format("int8u")]),
        tag(0x0411, "ICC_Untagged", &[Unknown, Format("int8u")]),
        tag(0x0412, "EffectsVisible", &[Unknown, Format("int8u")]),
        tag(0x0413, "SpotHalftone", &[Unknown]),
        tag(0x0414, "IDsBaseValue", &[Description("IDs Base Value"), Unknown, Format("int32u")]),
        tag(0x0415, "UnicodeAlphaNames", &[Unknown]),
        tag(0x0416, "IndexedColorTableCount", &[Unknown, Format("int16u")]),
        tag(0x0417, "TransparentIndex", &[Unknown, Format("int16u")]),
        tag(0x0419, "GlobalAltitude", &[
            Writable("int32u"),
            ValueConv(|v, _| unpack1("N", v)),
            ValueConvInv(|v, _| pack!("N", v)),
        ]),
        tag(0x041a, "SliceInfo", &[SubTable(&SLICE_INFO)]),
        tag(0x041b, "WorkflowURL", &[
            ValueConv(unicode_string),
            ValueConvInv(|v, cx| cat![pack!("N", v.len()), cx.encode_order(v, "UTF16", "MM")]),
        ]),
        tag(0x041c, "JumpToXPEP", &[Unknown]),
        tag(0x041d, "AlphaIdentifiers", &[Unknown]),
        tag(0x041e, "URL_List", &[IsList, IsWritable, ValueConv(url_list)]),
        tag(0x0421, "VersionInfo", &[SubTable(&VERSION_INFO)]),
        tag(0x0422, "EXIFInfo", &[SubDirectory(&SubDir {
            process: Some(process_exif),
            write: Some(write_tiff),
            ..SubDir::of(&exif::MAIN)
        })]),
        tag(0x0423, "ExifInfo2", &[Unknown, Binary]),
        tag(0x0424, "XMP", &[SubTable(&xmp::MAIN)]),
        tag(0x0425, "IPTCDigest", &[
            Protected(1),
            Writable("string"),
            ValueConv(|v, _| unpack1("H*", v)),
            ValueConvInv(|v, _| {
                let text = v.lc();
                if text == "new" || text == "old" {
                    return text; // (the digest is calculated when the file is written)
                }
                if re!("(?i)^[0-9a-f]{32}$").is_match(v) {
                    return pack!("H*", v);
                }
                warn("Value must be 'new', 'old' or 32 hexadecimal digits\n");
                Undef
            }),
        ]),
        tag(0x0426, "PrintScaleInfo", &[SubTable(&PRINT_SCALE_INFO)]),
        tag(0x0428, "PixelInfo", &[SubTable(&PIXEL_INFO)]),
        tag(0x0429, "LayerComps", &[Unknown]),
        tag(0x042a, "AlternateDuotoneColors", &[Unknown]),
        tag(0x042b, "AlternateSpotColors", &[Unknown]),
        tag(0x042d, "LayerSelectionIDs", &[
            Description("Layer Selection IDs"),
            Unknown,
            ValueConv(|v, _| {
                let a = unpack("nN*", v);
                let mut ids: Values = a.iter().skip(1).cloned().collect();
                // (missing ones are empty)
                while num_gt(&a[0], ids.len() as i64) {
                    ids.push(Undef);
                }
                ids.join(" ")
            }),
        ]),
        tag(0x042e, "HDRToningInfo", &[Unknown]),
        tag(0x042f, "PrintInfo", &[Unknown]),
        tag(0x0430, "LayerGroupsEnabledID", &[Unknown, Format("int8u")]),
        tag(0x0431, "ColorSamplersResource2", &[Unknown]),
        tag(0x0432, "MeasurementScale", &[Unknown]),
        tag(0x0433, "TimelineInfo", &[Unknown]),
        tag(0x0434, "SheetDisclosure", &[Unknown]),
        tag(0x0435, "ChannelOptions", &[SubDirectory(&SubDir {
            start: Some(Start::At(4)),
            ..SubDir::of(&CHANNEL_OPTIONS)
        })]),
        tag(0x0436, "OnionSkins", &[Unknown]),
        tag(0x0438, "CountInfo", &[Unknown]),
        tag(0x043a, "PrintInfo2", &[Unknown]),
        tag(0x043b, "PrintStyle", &[Unknown]),
        tag(0x043c, "MacintoshNSPrintInfo", &[Unknown]),
        tag(0x043d, "WindowsDEVMODE", &[Unknown]),
        tag(0x043e, "AutoSaveFilePath", &[Unknown]),
        tag(0x043f, "AutoSaveFormat", &[Unknown]),
        tag(0x0440, "PathSelectionState", &[Unknown]),
        tag(0x0bb7, "ClippingPathInfo", &[SubTable(&CLIPPING_PATH_INFO)]),
        tag(0x0bb8, "OriginPathInfo", &[Unknown]),
        tag(0x1b58, "ImageReadyVariables", &[Unknown]),
        tag(0x1b59, "ImageReadyDataSets", &[Unknown]),
        tag(0x1f40, "LightroomWorkflow", &[Unknown]),
        tag(0x2710, "PrintFlagsInfo", &[Unknown]),
    ],
    ..TableDef::new("Photoshop::Main")
};

/// Pixel Aspect Ratio.
pub static PIXEL_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    first_entry: Some(0),
    tags: &[tag(4, "PixelAspectRatio", &[Format("double")])],
    ..TableDef::binary_rw("Photoshop::PixelInfo")
};

/// Print Scale.
pub static PRINT_SCALE_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    first_entry: Some(0),
    tags: &[
        tag(0, "PrintStyle", &[
            Format("int16u"),
            PrintMap(&[(0, "Centered"), (1, "Size to Fit"), (2, "User Defined")]),
        ]),
        tag(2, "PrintPosition", &[Format("float[2]")]),
        tag(10, "PrintScale", &[Format("float")]),
    ],
    ..TableDef::binary_rw("Photoshop::PrintScaleInfo")
};

/// Photoshop resolution information.
pub static RESOLUTION: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "XResolution", &[
            Priority(0),
            Format("int32u"),
            ValueConv(|v, _| v / 0x10000),
            ValueConvInv(|v, _| int(v * 0x10000 + 0.5)),
            PrintConv(|v, _| int(v * 100 + 0.5) / 100),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(2, "DisplayedUnitsX", &[PrintMap(&[(1, "inches"), (2, "cm")])]),
        tag(4, "YResolution", &[
            Priority(0),
            Format("int32u"),
            ValueConv(|v, _| v / 0x10000),
            ValueConvInv(|v, _| int(v * 0x10000 + 0.5)),
            PrintConv(|v, _| int(v * 100 + 0.5) / 100),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(6, "DisplayedUnitsY", &[PrintMap(&[(1, "inches"), (2, "cm")])]),
    ],
    ..TableDef::binary_rw("Photoshop::Resolution")
};

/// Photoshop Slices.
pub static SLICE_INFO: TableDef = TableDef {
    tags: &[tag(20, "SlicesGroupName", &[Format("var_ustr32")]), tag(24, "NumSlices", &[Format("int32u")])],
    ..TableDef::binary("Photoshop::SliceInfo")
};

/// Tags for unknown resource types.
pub static UNKNOWN: TableDef = TableDef {
    groups: ["", "", "Unknown"],
    tags: &[],
    ..TableDef::new("Photoshop::Unknown")
};

/// Photoshop version information.
pub static VERSION_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    first_entry: Some(0),
    tags: &[
        tag(4, "HasRealMergedData", &[Format("int8u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(5, "WriterName", &[Format("var_ustr32")]),
        tag(9, "ReaderName", &[Format("var_ustr32")]),
    ],
    ..TableDef::binary_rw("Photoshop::VersionInfo")
};

/// Each flag is a number.
fn print_flags(v: &Value, _: &mut Cx<'_>) -> Value {
    let flags = re!(r"\d+").find_all(v);
    let byte = flags.iter().rev().fold(Value::from(0), |byte, flag| (byte << 1) | i64::from(flag.truthy()));
    bits(&byte, PRINT_FLAGS, 32)
}

/// The header of a thumbnail has the size of the image.
fn thumbnail_inv(v: &Value, _: &mut Cx<'_>) -> Value {
    let info = ExifTool::new().image_info(v.to_str().to_vec(), &["ImageWidth", "ImageHeight", "FileType"]);
    let get = |name: &str| info.get(name).cloned().unwrap_or_default();
    let (width, height) = (get("ImageWidth"), get("ImageHeight"));
    if !width.truthy() || !height.truthy() || get("FileType") != "JPEG" {
        warn("Not a valid JPEG image\n");
        return Undef;
    }
    let row = int((&width * 24 + 31) / 32) * 4;
    cat![pack!("N6n2", 1, width, height, row, &row * &height, v.len(), 24, 1), v]
}

/// A text that starts with the number of its characters.
fn unicode_string(v: &Value, cx: &mut Cx<'_>) -> Value {
    if v.len() < 4 {
        return "<err>".into();
    }
    let size = unpack1("N", v).to_int() * 2;
    if (v.len() as i64) < 4 + size {
        return "<err>".into();
    }
    cx.decode_order(&v.substr(4, size), "UTF16", "MM")
}

/// Each address has two numbers before its text.
fn url_list(v: &Value, cx: &mut Cx<'_>) -> Value {
    if v.len() < 4 {
        return "<err>".into();
    }
    let end = v.len() as i64;
    let mut urls = Values::default();
    let mut pos = 4;
    for _ in 0..unpack1("N", v).to_int() {
        pos += 12;
        if end < pos {
            break;
        }
        let size = unpack1("N", v.substr_from(pos - 4)).to_int() * 2;
        if end < pos + size {
            break;
        }
        urls.push(cx.decode_order(&v.substr(pos, size), "UTF16", "MM"));
        pos += size;
    }
    urls.into()
}

/// The date of a layer in the format of the option `DateFormat`, if there is one.
pub fn print_layer_date(v: &Value, cx: &mut Cx<'_>) -> Value {
    if v.len() != 0 { cx.date_time(v) } else { "".into() }
}
