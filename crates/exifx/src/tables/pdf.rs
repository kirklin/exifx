// SPDX-License-Identifier: GPL-3.0-or-later
//! Read PDF meta information.

use super::{icc_profile, jpeg2000, photoshop, postscript, print_date, xmp};
use super::def::{key, Data, Lookup, SubDir, TableDef};
use super::def::Attr::*;
use crate::value::*;
use crate::write::dummy_write;
use crate::write::pdf::check_pdf;

/// Tags extracted from AF dictionary.
pub static AF: TableDef = TableDef { tags: &[key("EF", "", &[SubTable(&EF)])], ..TableDef::new("PDF::AF") };

/// Tags in PDF AIMetaData dictionary.
pub static AI_META_DATA: TableDef = TableDef {
    tags: &[key("_stream", "AIStream", &[SubTable(&postscript::MAIN)])],
    ..TableDef::new("PDF::AIMetaData")
};

/// Tags in PDF AI Private dictionary.
pub static AI_PRIVATE: TableDef = TableDef {
    groups: ["", "", "Document"],
    more: &[("EXTRACT_UNKNOWN", Data::Int(0))],
    tags: &[
        key("AIMetaData", "", &[SubTable(&AI_META_DATA)]),
        key("AIPDFPrivateData", "", &[SubTable(&postscript::MAIN), JoinStreams]),
        key("AIPrivateData", "", &[SubTable(&postscript::MAIN), JoinStreams]),
        key("ContainerVersion", "", &[]),
        key("CreatorVersion", "", &[]),
        key("RoundTripVersion", "", &[]),
    ],
    ..TableDef::new("PDF::AIPrivate")
};

/// Tags in PDF Perms dictionary.
pub static ACRO_FORM: TableDef = TableDef {
    tags: &[key("_has_xfa", "HasXFA", &[PrintText(&[("false", "No"), ("true", "Yes")])])],
    ..TableDef::new("PDF::AcroForm")
};

/// Tags in PDF AdobePhotoshop dictionary.
pub static ADOBE_PHOTOSHOP: TableDef = TableDef {
    tags: &[key("Private", "", &[SubTable(&PRIVATE)])],
    ..TableDef::new("PDF::AdobePhotoshop")
};

/// Tags in PDF ColorSpace dictionary.
pub static COLOR_SPACE: TableDef = TableDef {
    tags: &[
        key("CS0", "", &[SubTable(&DEFAULT_RGB), ConvertToDict]),
        key("Cs1", "", &[SubTable(&DEFAULT_RGB), ConvertToDict]),
        key("DefaultCMYK", "", &[SubTable(&DEFAULT_RGB), ConvertToDict]),
        key("DefaultRGB", "", &[SubTable(&DEFAULT_RGB), ConvertToDict]),
    ],
    ..TableDef::new("PDF::ColorSpace")
};

/// Tags in PDF DefaultRGB dictionary.
pub static DEFAULT_RGB: TableDef = TableDef {
    tags: &[key("ICCBased", "", &[SubTable(&ICC_BASED)])],
    ..TableDef::new("PDF::DefaultRGB")
};

/// Tags extracted from EF dictionary.
pub static EF: TableDef = TableDef { tags: &[key("F", "F_", &[SubTable(&F)])], ..TableDef::new("PDF::EF") };

/// Tags extracted from the PDF Encrypt dictionary.
pub static ENCRYPT: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("Filter", "Encryption", &[]),
        key("P", "UserAccess", &[
            ValueConv(|v, _| v & 0x0f3c),
            PrintBits(&[
                (2, "Print"),
                (3, "Modify"),
                (4, "Copy"),
                (5, "Annotate"),
                (8, "Fill forms"),
                (9, "Extract"),
                (10, "Assemble"),
                (11, "Print high-res"),
            ]),
        ]),
    ],
    ..TableDef::new("PDF::Encrypt")
};

/// Tags extracted from F dictionary.
pub static F: TableDef = TableDef {
    tags: &[key("_stream", "JUMBF", &[
        Condition(|cx| cx.get("AFRelationship") == "/C2PA_Manifest"),
        SubDirectory(&SubDir { dir_name: "JUMBF", byte_order: "BigEndian", ..SubDir::of(&jpeg2000::MAIN) }),
    ])],
    ..TableDef::new("PDF::F")
};

/// Tags in PDF ICCBased, Cs1 and CS0 dictionaries.
pub static ICC_BASED: TableDef = TableDef {
    tags: &[key("_stream", "ICC_Profile", &[SubTable(&icc_profile::MAIN)])],
    ..TableDef::new("PDF::ICCBased")
};

/// Tags in PDF Illustrator dictionary.
pub static ILLUSTRATOR: TableDef = TableDef {
    tags: &[key("Private", "", &[SubTable(&AI_PRIVATE)])],
    ..TableDef::new("PDF::Illustrator")
};

/// Tags in PDF Im# dictionary.
pub static IM: TableDef = TableDef {
    tags: &[
        key("ColorSpace", "EmbeddedImageColorSpace", &[IsList, RawConv(|v, _| unless(v.is_ref(), v))]),
        key("Filter", "EmbeddedImageFilter", &[IsList]),
        key("Height", "EmbeddedImageHeight", &[]),
        key("Image_stream", "EmbeddedImage", &[Group2("Preview"), Binary]),
        key("Width", "EmbeddedImageWidth", &[]),
    ],
    ..TableDef::new("PDF::Im")
};

/// Tags in PDF ImageResources dictionary.
pub static IMAGE_RESOURCES: TableDef = TableDef {
    tags: &[key("_stream", "PhotoshopStream", &[SubTable(&photoshop::MAIN)])],
    ..TableDef::new("PDF::ImageResources")
};

/// Tags in PDF Info dictionary.
pub static INFO: TableDef = TableDef {
    groups: ["", "", "Document"],
    write: Some(dummy_write),
    check: Some(check_pdf),
    writable: "string",
    priority: Some(0),
    more: &[
        ("EXTRACT_UNKNOWN", Data::Int(1)),
        ("VARS", Data::Map(&[("CAPTURE", Data::Items(&[Data::Str("Info")]))])),
    ],
    tags: &[
        key("AAPL:Keywords", "AppleKeywords", &[List("array")]),
        key("Author", "", &[Group2("Author")]),
        key("CreationDate", "CreateDate", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Pdf2,
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Creator", "", &[]),
        key("Keywords", "", &[List("string")]),
        key("ModDate", "ModifyDate", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Pdf2,
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Producer", "", &[]),
        key("SourceModified", "SourceModified", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Pdf2,
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date(v)),
        ]),
        key("Subject", "", &[]),
        key("Title", "", &[]),
        key("Trapped", "", &[
            Protected(1),
            ValueConv(|v, _| re!("^/").replace(v, "")),
            ValueConvInv(|v, _| cat!["/", v]),
        ]),
    ],
    ..TableDef::new("PDF::Info")
};

/// Tags in PDF Kids dictionary.
pub static KIDS: TableDef = TableDef {
    tags: &[
        key("Kids", "", &[Condition(|cx| cx.option("ExtractEmbedded").truthy()), SubTable(&KIDS)]),
        key("Metadata", "", &[SubTable(&METADATA)]),
        key("PieceInfo", "", &[SubTable(&PIECE_INFO)]),
        key("Resources", "", &[SubTable(&RESOURCES)]),
    ],
    ..TableDef::new("PDF::Kids")
};

/// Tags in PDF MC# dictionary.
pub static MC: TableDef = TableDef {
    tags: &[key("Metadata", "", &[SubTable(&METADATA)])],
    ..TableDef::new("PDF::MC")
};

/// Tags in main PDF directories.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Document"],
    more: &[("VARS", Data::Map(&[("CAPTURE", Data::Items(&[Data::Str("Main"), Data::Str("Prev")]))]))],
    tags: &[
        key("Encrypt", "", &[SubTable(&ENCRYPT), NoProcess]),
        key("Info", "", &[SubTable(&INFO), IgnoreDuplicates]),
        key("Root", "", &[SubTable(&ROOT)]),
        key("_linearized", "Linearized", &[PrintText(&[("false", "No"), ("true", "Yes")])]),
    ],
    ..TableDef::new("PDF::Main")
};

/// Tags in PDF MarkInfo dictionary.
pub static MARK_INFO: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[key("Marked", "TaggedPDF", &[PrintText(&[("false", "No"), ("true", "Yes")])])],
    ..TableDef::new("PDF::MarkInfo")
};

/// Tags in PDF Metadata dictionary.
pub static METADATA: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[key("XML_stream", "XMP", &[SubTable(&xmp::MAIN)])],
    ..TableDef::new("PDF::Metadata")
};

/// Tags in PDF Pages dictionary.
pub static PAGES: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("Count", "PageCount", &[]),
        key("Kids", "", &[SubTable(&KIDS)]),
        key("MediaBox", "MediaBox", &[IsList]),
    ],
    ..TableDef::new("PDF::Pages")
};

/// Tags in PDF Perms dictionary.
pub static PERMS: TableDef = TableDef {
    tags: &[
        key("DocMDP", "", &[SubTable(&SIGNATURE)]),
        key("FieldMDP", "", &[SubTable(&SIGNATURE)]),
        key("UR3", "", &[SubTable(&SIGNATURE)]),
    ],
    ..TableDef::new("PDF::Perms")
};

/// Tags in PDF PieceInfo dictionary.
pub static PIECE_INFO: TableDef = TableDef {
    tags: &[
        key("AdobePhotoshop", "", &[SubTable(&ADOBE_PHOTOSHOP)]),
        key("Illustrator", "", &[
            Condition(|cx| {
                if !(cx.get("FILE_EXT").truthy() && cx.get("FILE_EXT") == "PDF") {
                    cx.override_file_type("AI", None, None);
                }
                true
            }),
            SubTable(&ILLUSTRATOR),
        ]),
    ],
    ..TableDef::new("PDF::PieceInfo")
};

/// Tags in PDF Private dictionary.
pub static PRIVATE: TableDef = TableDef {
    tags: &[key("ImageResources", "", &[SubTable(&IMAGE_RESOURCES)])],
    ..TableDef::new("PDF::Private")
};

/// Tags in PDF Properties dictionary.
pub static PROPERTIES: TableDef = TableDef {
    more: &[("EXTRACT_UNKNOWN", Data::Int(0))],
    tags: &[key("MC", "", &[SubTable(&MC)])],
    ..TableDef::new("PDF::Properties")
};

/// Tags in PDF Reference dictionary.
pub static REFERENCE: TableDef = TableDef {
    tags: &[key("TransformParams", "", &[SubTable(&TRANSFORM_PARAMS)])],
    ..TableDef::new("PDF::Reference")
};

/// Tags in PDF Resources dictionary.
pub static RESOURCES: TableDef = TableDef {
    tags: &[
        key("ColorSpace", "", &[SubTable(&COLOR_SPACE)]),
        key("Properties", "", &[Condition(|cx| cx.option("ExtractEmbedded").truthy()), SubTable(&PROPERTIES)]),
        key("XObject", "", &[Condition(|cx| cx.option("ExtractEmbedded").truthy()), SubTable(&X_OBJECT)]),
    ],
    ..TableDef::new("PDF::Resources")
};

/// Tags in the PDF Root document catalog.
pub static ROOT: TableDef = TableDef {
    groups: ["", "", "Document"],
    more: &[("VARS", Data::Map(&[("CAPTURE", Data::Items(&[Data::Str("Root")]))]))],
    tags: &[
        key("AF", "", &[SubTable(&AF)]),
        key("AcroForm", "", &[SubTable(&ACRO_FORM)]),
        key("Lang", "Language", &[]),
        key("MarkInfo", "", &[SubTable(&MARK_INFO)]),
        key("Metadata", "", &[SubTable(&METADATA)]),
        key("PageLayout", "", &[]),
        key("PageMode", "", &[]),
        key("Pages", "", &[SubTable(&PAGES)]),
        key("Perms", "", &[SubTable(&PERMS)]),
        key("Version", "PDFVersion", &[RawConv(|v, cx| {
            if num_lt(cx.get("PDFVersion"), v) {
                cx.set("PDFVersion", v);
            }
            v.clone()
        })]),
    ],
    ..TableDef::new("PDF::Root")
};

/// Tags in PDF signature directories (DocMDP, FieldMDP or UR3)
pub static SIGNATURE: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("ContactInfo", "SignerContactInfo", &[]),
        key("Location", "SigningLocation", &[]),
        key("M", "SigningDate", &[Group2("Time"), Format("date"), PrintConv(print_date)]),
        key("Name", "SigningAuthority", &[]),
        key("Prop_AuthTime", "AuthenticationTime", &[PrintConv(|v, _| cat![time_span(v, None), " ago"])]),
        key("Prop_AuthType", "AuthenticationType", &[]),
        key("Reason", "SigningReason", &[]),
        key("Reference", "", &[SubTable(&REFERENCE)]),
    ],
    ..TableDef::new("PDF::Signature")
};

/// Tags in PDF TransformParams dictionary.
pub static TRANSFORM_PARAMS: TableDef = TableDef {
    groups: ["", "", "Document"],
    tags: &[
        key("Action", "FieldPermissions", &[PrintText(&[
            ("All", "Disallow changes to all form fields"),
            ("Exclude", "Allow changes to specified form fields"),
            ("Include", "Disallow changes to specified form fields"),
        ])]),
        key("Annots", "AnnotationUsageRights", &[IsList]),
        key("Document", "DocumentUsageRights", &[IsList]),
        key("EF", "EmbeddedFileUsageRights", &[IsList]),
        key("Fields", "FormFields", &[IsList]),
        key("Form", "FormUsageRights", &[IsList]),
        key("FormEX", "FormExtraUsageRights", &[IsList]),
        key("Msg", "UsageRightsMessage", &[]),
        key("P", "ModificationPermissions", &[PrintLookup(&Lookup {
            numbers: &[
                (1, "No changes permitted"),
                (2, "Fill forms, Create page templates, Sign"),
                (3, "Fill forms, Create page templates, Sign, Create/Delete/Edit annotations"),
            ],
            texts: &[
                ("false", "Do not restrict applications to reader permissions"),
                ("true", "Restrict all applications to reader permissions"),
            ],
            ..Lookup::EMPTY
        })]),
        key("Signature", "SignatureUsageRights", &[IsList]),
    ],
    ..TableDef::new("PDF::TransformParams")
};

/// Unknown tags for use in verbose option.
pub static UNKNOWN: TableDef = TableDef { groups: ["", "", "Unknown"], tags: &[], ..TableDef::new("PDF::Unknown") };

/// Tags in PDF XObject dictionary (parsed only if ExtractEmbedded is enabled)
pub static X_OBJECT: TableDef = TableDef {
    more: &[("EXTRACT_UNKNOWN", Data::Int(0))],
    tags: &[key("Im", "", &[SubTable(&IM)])],
    ..TableDef::new("PDF::XObject")
};
