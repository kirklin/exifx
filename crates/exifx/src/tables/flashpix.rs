// SPDX-License-Identifier: GPL-3.0-or-later
//! Read FlashPix meta information.

use super::{exif, icc_profile, microsoft, print_date, xmp};
use super::def::{key, tag, Data, Lookup, Names, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::exif::print_exposure_time;
use crate::formats::flashpix::process_fpxr;
use crate::formats::flashpix::contents::process_contents;
use crate::formats::flashpix::properties::{hyperlinks, process_properties};
use crate::formats::flashpix::word::{convert_dttm, process_comment_by, process_last_saved_by, process_word_document};
use crate::value::*;

/// Test for file extensions which may be variants of the FPX format (have seen one password-protected DOCX file that
/// is FPX-like, so assume that all the rest could be as well)
pub static FPX_FILE_TYPE: &[&str] = &[
    "DOC", "DOCM", "DOCX", "DOT", "DOTM", "DOTX", "FLA", "POT", "POTM", "POTX", "PPS", "PPSM",
    "PPSX", "PPT", "PPTM", "PPTX", "THMX", "VSD", "XLA", "XLAM", "XLS", "XLSB", "XLSM", "XLSX",
    "XLT", "XLTM", "XLTX",
];

/// OLE flag codes (high nibble of property type)
pub static OLE_FLAGS: Names = &[(4096, "VT_VECTOR"), (8192, "VT_ARRAY"), (16384, "VT_BYREF"), (32768, "VT_RESERVED")];

/// List of OLE format codes (unsupported codes commented out)
pub static OLE_FORMAT: &[(i64, Option<&str>)] = &[
    (0, None),
    (1, None),
    (2, Some("int16s")),
    (3, Some("int32s")),
    (4, Some("float")),
    (5, Some("double")),
    (6, None),
    (7, Some("VT_DATE")),
    (8, Some("VT_BSTR")),
    (10, Some("int32s")),
    (11, Some("int16s")),
    (12, Some("VT_VARIANT")),
    (16, Some("int8s")),
    (17, Some("int8u")),
    (18, Some("int16u")),
    (19, Some("int32u")),
    (20, Some("int64s")),
    (21, Some("int64u")),
    (30, Some("VT_LPSTR")),
    (31, Some("VT_LPWSTR")),
    (64, Some("VT_FILETIME")),
    (65, Some("VT_BLOB")),
    (71, Some("VT_CF")),
    (72, Some("VT_CLSID")),
];

/// Byte sizes for supported VT_* format and flag types.
pub static OLE_FORMAT_SIZE: &[(&str, i64)] = &[
    ("VT_BLOB", 4),
    ("VT_BSTR", 4),
    ("VT_CF", 4),
    ("VT_CLSID", 16),
    ("VT_DATE", 8),
    ("VT_FILETIME", 8),
    ("VT_LPSTR", 4),
    ("VT_LPWSTR", 4),
    ("VT_VARIANT", 4),
    ("VT_VECTOR", 4),
];

/// Audio Info properties.
pub static AUDIO_INFO: TableDef = TableDef {
    groups: ["", "", "Audio"],
    process: Some(process_properties),
    tags: &[],
    ..TableDef::new("FlashPix::AudioInfo")
};

/// CompObj tags.
pub static COMP_OBJ: TableDef = TableDef {
    groups: ["", "", "Other"],
    format: "int32u",
    tags: &[
        tag(0, "CompObjUserTypeLen", &[]),
        tag(1, "CompObjUserType", &[
            FormatOf("string", |cx| cx.val[0].clone()),
            RawConv(|v, cx| cx.keep("CompObjUserType", v)),
        ]),
    ],
    ..TableDef::binary("FlashPix::CompObj")
};

/// Composite FlashPix tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[key("PreviewImage", "", &[
        Group2("Preview"),
        Binary,
        Require(&[(0, "ScreenNail")]),
        RawConv(|v, cx| {
            let image = cx.val[0].clone();
            let Some(start) = image.position(b"\xff\xd8\xff", 0) else { return Undef };
            cx.use_groups_of(v);
            image.substr_from(start)
        }),
    ])],
    ..TableDef::new("FlashPix::Composite")
};

/// MacroMedia flash contents.
pub static CONTENTS: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_properties),
    tags: &[key("OriginalFileName", "OriginalFileName", &[Hidden])],
    ..TableDef::new("FlashPix::Contents")
};

/// Microsoft Office Document Properties.
pub static DOP: TableDef = TableDef {
    groups: ["", "MS-DOC", "Document"],
    tags: &[
        tag(20, "CreateDate", &[
            Group2("Time"),
            Priority(0),
            Format("int32u"),
            RawConv(|v, _| convert_dttm(v).into()),
            PrintConv(print_date),
        ]),
        tag(24, "ModifyDate", &[
            Group2("Time"),
            Priority(0),
            Format("int32u"),
            RawConv(|v, _| convert_dttm(v).into()),
            PrintConv(print_date),
        ]),
        tag(28, "LastPrinted", &[
            Group2("Time"),
            Format("int32u"),
            RawConv(|v, _| convert_dttm(v).into()),
            PrintConv(print_date),
        ]),
        tag(32, "RevisionNumber", &[Format("int16u")]),
        tag(34, "TotalEditTime", &[Format("int32u"), PrintConv(|v, _| time_span(v, Some(60.0)))]),
        tag(38, "Words", &[Format("int32u")]),
        tag(42, "Characters", &[Format("int32u")]),
        tag(46, "Pages", &[Format("int16u")]),
        tag(48, "Paragraphs", &[Format("int32u")]),
        tag(56, "Lines", &[Format("int32u")]),
    ],
    ..TableDef::binary("FlashPix::DOP")
};

/// Data Object properties.
pub static DATA_OBJECT: TableDef = TableDef {
    groups: ["", "", "Other"],
    process: Some(process_properties),
    tags: &[
        tag(0x10000, "DataObjectID", &[]),
        tag(0x10002, "LockedPropertyList", &[]),
        tag(0x10003, "DataObjectTitle", &[]),
        tag(0x10004, "LastModifier", &[]),
        tag(0x10005, "RevisionNumber", &[]),
        tag(0x10006, "DataCreateDate", &[Group2("Time")]),
        tag(0x10007, "DataModifyDate", &[Group2("Time")]),
        tag(0x10008, "CreatingApplication", &[]),
        tag(0x10100, "DataObjectStatus", &[PrintConv(|v, _| cat![
            if (v & 0x0000ffff).truthy() { "Exists" } else { "Does Not Exist" },
            ", ",
            if (v & 0xffff0000).truthy() { "Not " } else { "" },
            "Purgeable",
        ])]),
        tag(0x10101, "CreatingTransform", &[PrintConv(|v, _| v.truthy_or("Source Image"))]),
        tag(0x10102, "UsingTransforms", &[]),
        tag(0x10000000, "CachedImageHeight", &[]),
        tag(0x10000001, "CachedImageWidth", &[]),
    ],
    ..TableDef::new("FlashPix::DataObject")
};

/// Tags decoded from Word document table.
pub static DOC_TABLE: TableDef = TableDef {
    groups: ["", "MS-DOC", "Document"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("CommentBy", "", &[Group2("Author")]),
        key("CommentByBlock", "", &[
            Set("Hidden", Data::Int(2)),
            SubDirectory(&SubDir { process: Some(process_comment_by), ..SubDir::of(&DOC_TABLE) }),
        ]),
        key("DOP", "", &[SubTable(&DOP)]),
        key("LastSavedBy", "", &[Group2("Author")]),
        key("LastSavedByBlock", "", &[
            Set("Hidden", Data::Int(2)),
            SubDirectory(&SubDir { process: Some(process_last_saved_by), ..SubDir::of(&DOC_TABLE) }),
        ]),
        key("ModifyDate", "", &[
            Group2("Time"),
            Priority(0),
            Format("int64u"),
            RawConv(|v, _| {
                let v = v * 1e-7 - 11644473600;
                when(v > 0, v)
            }),
            ValueConv(|v, _| unix_time(v, false)),
            PrintConv(print_date),
        ]),
        key("TableOffsets", "", &[Set("Hidden", Data::Int(2))]),
    ],
    ..TableDef::new("FlashPix::DocTable")
};

/// Document Summary Information properties.
pub static DOCUMENT_INFO: TableDef = TableDef {
    groups: ["", "", "Document"],
    process: Some(process_properties),
    tags: &[
        tag(0x0002, "Category", &[]),
        tag(0x0003, "PresentationTarget", &[]),
        tag(0x0004, "Bytes", &[]),
        tag(0x0005, "Lines", &[]),
        tag(0x0006, "Paragraphs", &[]),
        tag(0x0007, "Slides", &[]),
        tag(0x0008, "Notes", &[]),
        tag(0x0009, "HiddenSlides", &[]),
        tag(0x000a, "MMClips", &[]),
        tag(0x000b, "ScaleCrop", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x000c, "HeadingPairs", &[]),
        tag(0x000d, "TitleOfParts", &[RawConv(|v, cx| {
            if let Some(c) = re!("^(3ds Max)").captures(if v.is_array() { v.items()[0].clone() } else { v.clone() }) {
                cx.set("Software", &c[1]);
            }
            v.clone()
        })]),
        tag(0x000e, "Manager", &[]),
        tag(0x000f, "Company", &[]),
        tag(0x0010, "LinksUpToDate", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0011, "CharCountWithSpaces", &[]),
        tag(0x0013, "SharedDoc", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0016, "HyperlinksChanged", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0017, "AppVersion", &[ValueConv(|v, _| sprintf!("%d.%.4d", v >> 16, v & 0xffff))]),
        tag(0x001a, "ContentType", &[]),
        tag(0x001b, "ContentStatus", &[]),
        tag(0x001c, "Language", &[]),
        tag(0x001d, "DocVersion", &[]),
        key("_PID_HLINKS", "Hyperlinks", &[RawConv(|v, cx| hyperlinks(cx, &v.to_str()))]),
        key("_PID_LINKBASE", "HyperlinkBase", &[ValueConv(|v, cx| cx.decode_order(v, "UTF16", "II"))]),
    ],
    ..TableDef::new("FlashPix::DocumentInfo")
};

/// Extension List properties.
pub static EXTENSIONS: TableDef = TableDef {
    groups: ["", "", "Other"],
    process: Some(process_properties),
    more: &[("VARS", Data::IntMap(&[
        (61455, Data::IntMap(&[(12289, Data::Int(1)), (12290, Data::Int(1))])),
        (65535, Data::IntMap(&[
            (1, Data::Int(1)),
            (2, Data::Int(1)),
            (3, Data::Int(1)),
            (4, Data::Int(1)),
            (5, Data::Int(1)),
            (6, Data::Int(1)),
            (7, Data::Int(1)),
            (4096, Data::Int(1)),
            (8192, Data::Int(1)),
            (8193, Data::Int(1)),
            (12288, Data::Int(1)),
            (16384, Data::Int(1)),
        ])),
    ]))],
    tags: &[
        tag(0x0001, "ExtensionName", &[]),
        tag(0x0002, "ExtensionClassID", &[]),
        tag(0x0003, "ExtensionPersistence", &[PrintMap(&[
            (0, "Always Valid"),
            (1, "Invalidated By Modification"),
            (2, "Potentially Invalidated By Modification"),
        ])]),
        tag(0x0004, "ExtensionCreateDate", &[Group2("Time")]),
        tag(0x0005, "ExtensionModifyDate", &[Group2("Time")]),
        tag(0x0006, "CreatingApplication", &[]),
        tag(0x0007, "ExtensionDescription", &[]),
        tag(0x1000, "Storage-StreamPathname", &[]),
        tag(0x2000, "FlashPixStreamPathname", &[]),
        tag(0x2001, "FlashPixStreamFieldOffset", &[]),
        tag(0x3000, "PropertySetPathname", &[]),
        tag(0x3001, "PropertySetIDCodes", &[]),
        tag(0x3002, "PropertyVectorElements", &[]),
        tag(0x4000, "SubimageResolutions", &[]),
        tag(0x10000000, "UsedExtensionNumbers", &[]),
    ],
    ..TableDef::new("FlashPix::Extensions")
};

/// Global Info properties.
pub static GLOBAL_INFO: TableDef = TableDef {
    process: Some(process_properties),
    tags: &[
        tag(0x10002, "LockedPropertyList", &[]),
        tag(0x10003, "TransformedImageTitle", &[]),
        tag(0x10004, "LastModifier", &[]),
        tag(0x10100, "VisibleOutputs", &[]),
        tag(0x10101, "MaximumImageIndex", &[]),
        tag(0x10102, "MaximumTransformIndex", &[]),
        tag(0x10103, "MaximumOperationIndex", &[]),
    ],
    ..TableDef::new("FlashPix::GlobalInfo")
};

/// Image Contents properties.
pub static IMAGE: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_properties),
    more: &[("VARS", Data::IntMap(&[(4278255615, Data::IntMap(&[
        (33554432, Data::Int(1)),
        (33554433, Data::Int(1)),
        (33554434, Data::Int(1)),
        (33554435, Data::Int(1)),
        (33554436, Data::Int(1)),
        (33554437, Data::Int(1)),
        (33554438, Data::Int(1)),
        (33554439, Data::Int(1)),
        (50331649, Data::Int(1)),
    ]))]))],
    tags: &[
        tag(0x1000000, "NumberOfResolutions", &[]),
        tag(0x1000002, "ImageWidth", &[]),
        tag(0x1000003, "ImageHeight", &[]),
        tag(0x1000004, "DefaultDisplayHeight", &[]),
        tag(0x1000005, "DefaultDisplayWidth", &[]),
        tag(0x1000006, "DisplayUnits", &[PrintMap(&[(0, "inches"), (1, "meters"), (2, "cm"), (3, "mm")])]),
        tag(0x2000000, "SubimageWidth", &[]),
        tag(0x2000001, "SubimageHeight", &[]),
        tag(0x2000002, "SubimageColor", &[
            ValueConv(|v, _| sprintf!("%.2x %.4x", unpack("x4vx4v", v))),
            PrintText(&[
                ("01 0000", "Opacity Only"),
                ("01 0001", "Monochrome"),
                ("01 8000", "Opacity Only (uncalibrated)"),
                ("01 8001", "Monochrome (uncalibrated)"),
                ("03 0002", "YCbCr"),
                ("03 0003", "RGB"),
                ("03 8002", "YCbCr (uncalibrated)"),
                ("03 8003", "RGB (uncalibrated)"),
                ("04 0002", "YCbCr with Opacity"),
                ("04 0003", "RGB with Opacity"),
                ("04 8002", "YCbCr with Opacity (uncalibrated)"),
                ("04 8003", "RGB with Opacity (uncalibrated)"),
            ]),
        ]),
        tag(0x2000003, "SubimageNumericalFormat", &[PrintMap(&[
            (17, "8-bit, Unsigned"),
            (18, "16-bit, Unsigned"),
            (19, "32-bit, Unsigned"),
        ])]),
        tag(0x2000004, "DecimationMethod", &[PrintMap(&[(0, "None (Full-sized Image)"), (8, "8-point Prefilter")])]),
        tag(0x2000005, "DecimationPrefilterWidth", &[]),
        tag(0x2000007, "SubimageICC_Profile", &[]),
        tag(0x3000001, "JPEGTables", &[Binary]),
        tag(0x3000002, "MaxJPEGTableIndex", &[]),
    ],
    ..TableDef::new("FlashPix::Image")
};

/// Image Information properties.
pub static IMAGE_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_properties),
    tags: &[
        tag(0x21000000, "FileSource", &[PrintMap(&[
            (1, "Film Scanner"),
            (2, "Reflection Print Scanner"),
            (3, "Digital Camera"),
            (4, "Video Capture"),
            (5, "Computer Graphics"),
        ])]),
        tag(0x21000001, "SceneType", &[PrintMap(&[
            (1, "Original Scene"),
            (2, "Second Generation Scene"),
            (3, "Digital Scene Generation"),
        ])]),
        tag(0x21000002, "CreationPathVector", &[]),
        tag(0x21000003, "SoftwareRelease", &[]),
        tag(0x21000004, "UserDefinedID", &[]),
        tag(0x21000005, "SharpnessApproximation", &[]),
        tag(0x22000000, "Copyright", &[Group2("Author")]),
        tag(0x22000001, "OriginalImageBroker", &[Group2("Author")]),
        tag(0x22000002, "DigitalImageBroker", &[Group2("Author")]),
        tag(0x22000003, "Authorship", &[Group2("Author")]),
        tag(0x22000004, "IntellectualPropertyNotes", &[Group2("Author")]),
        tag(0x23000000, "TestTarget", &[PrintMap(&[
            (1, "Color Chart"),
            (2, "Gray Card"),
            (3, "Grayscale"),
            (4, "Resolution Chart"),
            (5, "Inch Scale"),
            (6, "Centimeter Scale"),
            (7, "Millimeter Scale"),
            (8, "Micrometer Scale"),
        ])]),
        tag(0x23000002, "GroupCaption", &[]),
        tag(0x23000003, "CaptionText", &[]),
        tag(0x23000004, "People", &[]),
        tag(0x23000007, "Things", &[]),
        tag(0x2300000a, "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            PrintConv(print_date),
        ]),
        tag(0x2300000b, "Events", &[]),
        tag(0x2300000c, "Places", &[]),
        tag(0x2300000f, "ContentDescriptionNotes", &[]),
        tag(0x24000000, "Make", &[Group2("Camera")]),
        tag(0x24000001, "Model", &[Description("Camera Model Name"), Group2("Camera")]),
        tag(0x24000002, "SerialNumber", &[Group2("Camera")]),
        tag(0x25000000, "CreateDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x25000001, "ExposureTime", &[PrintConv(|v, _| print_exposure_time(v))]),
        tag(0x25000002, "FNumber", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x25000003, "ExposureProgram", &[Group2("Camera"), PrintMap(exif::EXPOSURE_PROGRAM)]),
        tag(0x25000004, "BrightnessValue", &[]),
        tag(0x25000005, "ExposureCompensation", &[]),
        tag(0x25000006, "SubjectDistance", &[Group2("Camera"), PrintConv(|v, _| sprintf!("%.3f m", v))]),
        tag(0x25000007, "MeteringMode", &[Group2("Camera"), PrintMap(exif::METERING_MODE)]),
        tag(0x25000008, "LightSource", &[Group2("Camera"), PrintMap(exif::LIGHT_SOURCE)]),
        tag(0x25000009, "FocalLength", &[Group2("Camera"), PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        tag(0x2500000a, "MaxApertureValue", &[
            Group2("Camera"),
            ValueConv(|v, _| pow(2, v / 2)),
            PrintConv(|v, _| sprintf!("%.1f", v)),
        ]),
        tag(0x2500000b, "Flash", &[Group2("Camera"), PrintMap(&[(1, "No Flash"), (2, "Flash Fired")])]),
        tag(0x2500000c, "FlashEnergy", &[Group2("Camera")]),
        tag(0x2500000d, "FlashReturn", &[
            Group2("Camera"),
            PrintMap(&[(1, "Subject Outside Flash Range"), (2, "Subject Inside Flash Range")]),
        ]),
        tag(0x2500000e, "Backlight", &[PrintMap(&[(1, "Front Lit"), (2, "Back Lit 1"), (3, "Back Lit 2")])]),
        tag(0x2500000f, "SubjectLocation", &[Group2("Camera")]),
        tag(0x25000010, "ExposureIndex", &[]),
        tag(0x25000011, "SpecialEffectsOpticalFilter", &[PrintMap(&[
            (1, "None"),
            (2, "Colored"),
            (3, "Diffusion"),
            (4, "Multi-image"),
            (5, "Polarizing"),
            (6, "Split-field"),
            (7, "Star"),
        ])]),
        tag(0x25000012, "PerPictureNotes", &[]),
        tag(0x26000000, "SensingMethod", &[Group2("Camera"), PrintMap(exif::SENSING_METHOD)]),
        tag(0x26000001, "FocalPlaneXResolution", &[Group2("Camera")]),
        tag(0x26000002, "FocalPlaneYResolution", &[Group2("Camera")]),
        tag(0x26000003, "FocalPlaneResolutionUnit", &[Group2("Camera"), PrintMap(exif::FOCAL_PLANE_RESOLUTION_UNIT)]),
        tag(0x26000004, "SpatialFrequencyResponse", &[]),
        tag(0x26000005, "CFAPattern", &[]),
        tag(0x26000007, "ISO", &[]),
        tag(0x26000008, "Opto-ElectricConvFactor", &[]),
        tag(0x27000000, "FilmBrand", &[]),
        tag(0x27000001, "FilmCategory", &[PrintMap(&[
            (1, "Negative B&W"),
            (2, "Negative Color"),
            (3, "Reversal B&W"),
            (4, "Reversal Color"),
            (5, "Chromagenic"),
            (6, "Internegative B&W"),
            (7, "Internegative Color"),
        ])]),
        tag(0x27000002, "FilmSize", &[]),
        tag(0x27000003, "FilmRollNumber", &[]),
        tag(0x27000004, "FilmFrameNumber", &[]),
        tag(0x28000000, "ScannerMake", &[]),
        tag(0x28000001, "ScannerModel", &[]),
        tag(0x28000002, "ScannerSerialNumber", &[]),
        tag(0x28000003, "ScanSoftware", &[]),
        tag(0x28000004, "ScanSoftwareRevisionDate", &[Group2("Time")]),
        tag(0x28000005, "ServiceOrganizationName", &[]),
        tag(0x28000006, "ScanOperatorID", &[]),
        tag(0x28000008, "ScanDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x28000009, "ModifyDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x2800000a, "ScannerPixelSize", &[]),
        tag(0x29000000, "OriginalScannedImageSize", &[]),
        tag(0x29000001, "OriginalDocumentSize", &[]),
        tag(0x29000002, "OriginalMedium", &[PrintMap(&[
            (1, "Continuous Tone Image"),
            (2, "Halftone Image"),
            (3, "Line Art"),
        ])]),
        tag(0x29000003, "TypeOfOriginal", &[PrintMap(&[
            (1, "B&W Print"),
            (2, "Color Print"),
            (3, "B&W Document"),
            (4, "Color Document"),
        ])]),
    ],
    ..TableDef::new("FlashPix::ImageInfo")
};

pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_fpxr),
    tags: &[
        key("\x01CompObj", "CompObj", &[SubDirectory(&SubDir {
            more: &[("DirStart", Data::Int(28))],
            ..SubDir::of(&COMP_OBJ)
        })]),
        key("\x05Audio Info", "AudioInfo", &[SubTable(&AUDIO_INFO)]),
        key("\x05Data Object", "DataObject", &[SubTable(&DATA_OBJECT)]),
        key("\x05DocumentSummaryInformation", "DocumentInfo", &[SubTable(&DOCUMENT_INFO), Multi]),
        key("\x05Extension List", "Extensions", &[SubTable(&EXTENSIONS)]),
        key("\x05Global Info", "GlobalInfo", &[SubTable(&GLOBAL_INFO)]),
        key("\x05Image Contents", "Image", &[SubTable(&IMAGE)]),
        key("\x05Image Info", "ImageInfo", &[SubTable(&IMAGE_INFO)]),
        key("\x05Operation", "Operation", &[SubTable(&OPERATION)]),
        key("\x05Screen Nail", "ScreenNail", &[
            Group2("Other"),
            ValueConv(|v, _| {
                let mut v = v.clone();
                if v.len() > 0x1c {
                    v = v.substr_from(0x1c);
                }
                binary(v)
            }),
        ]),
        key("\x05SummaryInformation", "SummaryInfo", &[SubTable(&SUMMARY_INFO)]),
        key("\x05Transform", "Transform", &[SubTable(&TRANSFORM)]),
        key("0Table", "Table0", &[Set("Hidden", Data::Int(2)), Binary]),
        key("1Table", "Table1", &[Set("Hidden", Data::Int(2)), Binary]),
        key("Audio Stream", "AudioStream", &[
            Group2("Audio"),
            ValueConv(|v, _| {
                let mut v = v.clone();
                if v.len() > 0x1c {
                    v = v.substr_from(0x1c);
                }
                binary(v)
            }),
        ]),
        key("BasicFileInfo", "BasicFileInfo", &[
            Binary,
            RawConv(|v, cx| {
                let v = v.tr("\0", "", "d");
                if let Some(c) = re!(r"\.(rfa|rft|rte|rvt)").captures(&v) {
                    cx.override_file_type(
                        &c[1].uc().to_text(),
                        Some(&cat!["application/", c[1]].to_text()),
                        Some(&c[1].to_text()),
                    );
                }
                v
            }),
        ]),
        key("Contents", "Contents", &[SubDirectory(&SubDir {
            process: Some(process_contents),
            ..SubDir::of(&xmp::MAIN)
        })]),
        key("Current User", "CurrentUser", &[ValueConv(|v, _| {
            if v.len() < 12 {
                return Undef;
            }
            let [size, pos] = unpack("x4VV", v).array();
            let len = &size - &pos - 4;
            if len < 0 || num_lt(Value::from(v.len()), size + 8) {
                return Undef;
            }
            v.substr((8 + pos).to_int(), len.to_int())
        })]),
        key("ICC Profile 0001", "ICC_Profile", &[SubDirectory(&SubDir {
            more: &[("DirStart", Data::Int(28))],
            ..SubDir::of(&icc_profile::MAIN)
        })]),
        key("IeImg", "EmbeddedImage", &[Group2("Preview"), Binary]),
        key("IeImg_class", "EmbeddedImageClass", &[]),
        key("IeImg_rect", "EmbeddedImageRectangle", &[]),
        key("Preview", "PreviewImage", &[
            Group2("Preview"),
            Binary,
            RawConv(|v, _| {
                if v.len() <= 47 {
                    return Undef;
                }
                let v = v.substr_from(47);
                when(v.starts_with(b"\xff\xd8\xff"), v)
            }),
        ]),
        key("Property", "PreviewInfo", &[SubDirectory(&SubDir {
            byte_order: "BigEndian",
            ..SubDir::of(&PREVIEW_INFO)
        })]),
        key("Subimage 0000 Header", "SubimageHdr", &[SubDirectory(&SubDir {
            more: &[("DirStart", Data::Int(28))],
            ..SubDir::of(&SUBIMAGE_HDR)
        })]),
        key("WordDocument", "WordDocument", &[SubTable(&WORD_DOCUMENT)]),
        key("_eeJPG", "EmbeddedImage", &[Group2("Preview"), Binary]),
        key("_eeLink", "LinkedFileName", &[]),
        key("_eePNG", "EmbeddedPNG", &[Group2("Preview"), Binary]),
    ],
    ..TableDef::new("FlashPix::Main")
};

/// Operation properties.
pub static OPERATION: TableDef = TableDef {
    process: Some(process_properties),
    tags: &[tag(0x10000, "OperationID", &[])],
    ..TableDef::new("FlashPix::Operation")
};

/// FujiFilm "Property" information.
pub static PREVIEW_INFO: TableDef = TableDef {
    groups: ["", "", "Image"],
    first_entry: Some(0),
    tags: &[tag(13, "PreviewImageWidth", &[Format("int16u")]), tag(23, "PreviewImageHeight", &[Format("int16u")])],
    ..TableDef::binary("FlashPix::PreviewInfo")
};

/// Subimage Header tags.
pub static SUBIMAGE_HDR: TableDef = TableDef {
    format: "int32u",
    tags: &[
        tag(1, "SubimageWidth", &[]),
        tag(2, "SubimageHeight", &[]),
        tag(3, "SubimageTileCount", &[]),
        tag(4, "SubimageTileWidth", &[]),
        tag(5, "SubimageTileHeight", &[]),
        tag(6, "NumChannels", &[]),
    ],
    ..TableDef::binary("FlashPix::SubimageHdr")
};

/// Summary Information properties.
pub static SUMMARY_INFO: TableDef = TableDef {
    groups: ["", "", "Document"],
    process: Some(process_properties),
    tags: &[
        tag(0x0000, "Dictionary", &[Group2("Other"), Binary]),
        tag(0x0001, "CodePage", &[Group2("Other"), PrintMap(microsoft::CODE_PAGE)]),
        tag(0x0002, "Title", &[]),
        tag(0x0003, "Subject", &[]),
        tag(0x0004, "Author", &[Group2("Author")]),
        tag(0x0005, "Keywords", &[]),
        tag(0x0006, "Comments", &[]),
        tag(0x0007, "Template", &[]),
        tag(0x0008, "LastModifiedBy", &[Group2("Author")]),
        tag(0x0009, "RevisionNumber", &[]),
        tag(0x000a, "TotalEditTime", &[PrintConv(|v, _| time_span(v, None))]),
        tag(0x000b, "LastPrinted", &[Group2("Time")]),
        tag(0x000c, "CreateDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x000d, "ModifyDate", &[Group2("Time"), PrintConv(print_date)]),
        tag(0x000e, "Pages", &[]),
        tag(0x000f, "Words", &[]),
        tag(0x0010, "Characters", &[]),
        tag(0x0011, "ThumbnailClip", &[Binary]),
        tag(0x0012, "Software", &[RawConv(|v, cx| cx.keep("Software", v))]),
        tag(0x0013, "Security", &[PrintLookup(&Lookup {
            numbers: &[(0, "None")],
            bits: Some(&[
                (0, "Password protected"),
                (1, "Read-only recommended"),
                (2, "Read-only enforced"),
                (3, "Locked for annotations"),
            ]),
            ..Lookup::EMPTY
        })]),
        tag(0x0022, "CreatedBy", &[Group2("Author")]),
        tag(0x0023, "DocumentID", &[]),
        tag(0x80000000, "LocaleIndicator", &[Group2("Other")]),
    ],
    ..TableDef::new("FlashPix::SummaryInfo")
};

/// Transform properties.
pub static TRANSFORM: TableDef = TableDef {
    groups: ["", "", "Other"],
    process: Some(process_properties),
    tags: &[
        tag(0x10000, "TransformNodeID", &[]),
        tag(0x10001, "OperationClassID", &[]),
        tag(0x10002, "LockedPropertyList", &[]),
        tag(0x10003, "TransformTitle", &[]),
        tag(0x10004, "LastModifier", &[]),
        tag(0x10005, "RevisionNumber", &[]),
        tag(0x10006, "TransformCreateDate", &[Group2("Time")]),
        tag(0x10007, "TransformModifyDate", &[Group2("Time")]),
        tag(0x10008, "CreatingApplication", &[]),
        tag(0x10100, "InputDataObjectList", &[]),
        tag(0x10101, "OutputDataObjectList", &[]),
        tag(0x10102, "OperationNumber", &[]),
        tag(0x10000000, "ResultAspectRatio", &[]),
        tag(0x10000001, "RectangleOfInterest", &[]),
        tag(0x10000002, "Filtering", &[]),
        tag(0x10000003, "SpatialOrientation", &[]),
        tag(0x10000004, "ColorTwistMatrix", &[]),
        tag(0x10000005, "ContrastAdjustment", &[]),
    ],
    ..TableDef::new("FlashPix::Transform")
};

/// Decode Word document FIB header.
pub static WORD_DOCUMENT: TableDef = TableDef {
    groups: ["", "", "Other"],
    process: Some(process_word_document),
    format: "int16u",
    tags: &[
        tag(0x0000, "Identification", &[
            PrintHex,
            PrintMap(&[
                (0x626a, "Word 98 Mac"),
                (0x6a62, "MS Word 97"),
                (0xa5dc, "Word 6.0/7.0"),
                (0xa5ec, "Word 8.0"),
            ]),
        ]),
        tag(0x0003, "LanguageCode", &[
            PrintHex,
            PrintMap(&[
                (0x400, "None"),
                (0x401, "Arabic"),
                (0x402, "Bulgarian"),
                (0x403, "Catalan"),
                (0x404, "Traditional Chinese"),
                (0x405, "Czech"),
                (0x406, "Danish"),
                (0x407, "German"),
                (0x408, "Greek"),
                (0x409, "English (US)"),
                (0x40a, "Spanish (Castilian)"),
                (0x40b, "Finnish"),
                (0x40c, "French"),
                (0x40d, "Hebrew"),
                (0x40e, "Hungarian"),
                (0x40f, "Icelandic"),
                (0x410, "Italian"),
                (0x411, "Japanese"),
                (0x412, "Korean"),
                (0x413, "Dutch"),
                (0x414, "Norwegian (Bokmal)"),
                (0x415, "Polish"),
                (0x416, "Portuguese (Brazilian)"),
                (0x417, "Rhaeto-Romanic"),
                (0x418, "Romanian"),
                (0x419, "Russian"),
                (0x41a, "Croato-Serbian (Latin)"),
                (0x41b, "Slovak"),
                (0x41c, "Albanian"),
                (0x41d, "Swedish"),
                (0x41e, "Thai"),
                (0x41f, "Turkish"),
                (0x420, "Urdu"),
                (0x421, "Bahasa"),
                (0x422, "Ukrainian"),
                (0x423, "Byelorussian"),
                (0x424, "Slovenian"),
                (0x425, "Estonian"),
                (0x426, "Latvian"),
                (0x427, "Lithuanian"),
                (0x429, "Farsi"),
                (0x42d, "Basque"),
                (0x42f, "Macedonian"),
                (0x436, "Afrikaans"),
                (0x43e, "Malaysian"),
                (0x804, "Simplified Chinese"),
                (0x807, "German (Swiss)"),
                (0x809, "English (British)"),
                (0x80a, "Spanish (Mexican)"),
                (0x80c, "French (Belgian)"),
                (0x810, "Italian (Swiss)"),
                (0x813, "Dutch (Belgian)"),
                (0x814, "Norwegian (Nynorsk)"),
                (0x816, "Portuguese"),
                (0x81a, "Serbo-Croatian (Cyrillic)"),
                (0xc09, "English (Australian)"),
                (0xc0c, "French (Canadian)"),
                (0x100c, "French (Swiss)"),
            ]),
        ]),
        tag(0x0005, "DocFlags", &[
            Mask(0xff0f),
            RawConv(|v, cx| cx.keep("DocFlags", v)),
            PrintBits(&[
                (0, "Template"),
                (1, "AutoText only"),
                (2, "Complex"),
                (3, "Has picture"),
                (8, "Encrypted"),
                (9, "1Table"),
                (10, "Read only"),
                (11, "Passworded"),
                (12, "ExtChar"),
                (13, "Load override"),
                (14, "Far east"),
                (15, "Obfuscated"),
            ]),
        ]),
        key("9.1", "System", &[Mask(0x1), PrintMap(&[(0, "Windows"), (1, "Macintosh")])]),
        key("9.2", "Word97", &[Mask(0x10), PrintMap(&[(0, "No"), (1, "Yes")])]),
    ],
    ..TableDef::new("FlashPix::WordDocument")
};
