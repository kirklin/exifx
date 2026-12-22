// SPDX-License-Identifier: GPL-3.0-or-later
//! Metadata Working Group support.

use super::{exif, print_date, xmp, Cx};
use super::def::{key, Data, Namespace, TableDef};
use super::def::Attr::*;
use crate::formats::mwg::{reconcile_iptc_digest, recover_truncated_iptc};
use crate::formats::xmp::get_lang_info;
use crate::value::*;
use crate::write::dummy_write;
use crate::write::xmp::{check_xmp_value, write_xmp};

/// MWG XMP structures.
pub static EXTENSIONS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Undefined,
    tags: &[],
    ..TableDef::new("MWG Extensions")
};

pub static KEYWORD_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("mwg-kw"),
    tags: &[
        key("Applied", "", &[Writable("boolean")]),
        key("Children", "", &[List("Bag"), Struct(&KEYWORD_STRUCT)]),
        key("Keyword", "", &[]),
    ],
    ..TableDef::new("MWG KeywordStruct")
};

pub static REGION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("mwg-rs"),
    tags: &[
        key("Area", "", &[Struct(&xmp::AREA_STRUCT)]),
        key("BarCodeValue", "", &[]),
        key("Description", "", &[]),
        key("Extensions", "", &[Struct(&EXTENSIONS_STRUCT)]),
        key("FocusUsage", "", &[PrintText(&[
            ("EvaluatedNotUsed", "Evaluated, Not Used"),
            ("EvaluatedUsed", "Evaluated, Used"),
            ("NotEvaluatedNotUsed", "Not Evaluated, Not Used"),
        ])]),
        key("Name", "", &[]),
        key("Rotation", "", &[Writable("real")]),
        key("Type", "", &[PrintText(&[
            ("BarCode", "BarCode"),
            ("Face", "Face"),
            ("Focus", "Focus"),
            ("Pet", "Pet"),
        ])]),
        key("seeAlso", "", &[NamespaceOf("rdfs"), Resource]),
    ],
    ..TableDef::new("MWG RegionStruct")
};

pub static MWG_COLLECTION_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("mwg-coll"),
    tags: &[key("CollectionName", "", &[]), key("CollectionURI", "", &[])],
    ..TableDef::new("MWG CollectionInfo")
};

/// MWG 2.0 XMP collections namespace tags.
pub static COLLECTIONS: TableDef = TableDef {
    groups: ["XMP", "XMP-mwg-coll", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("mwg-coll"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("Collections", "", &[List("Bag"), Struct(&MWG_COLLECTION_INFO_STRUCT), FlatName("")])],
    ..TableDef::new("MWG::Collections")
};

/// MWG Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["Composite", "MWG", "Image"],
    write: Some(dummy_write),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("City", "", &[
            Group2("Location"),
            Desire(&[
                (0, "IPTC:City"),
                (1, "XMP-photoshop:City"),
                (2, "XMP-iptcExt:LocationShownCity"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("IPTC:City", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-iptcExt:LocationShownCity", |v, _| v.clone()),
                ("XMP-photoshop:City", |v, _| v.clone()),
            ]),
            RawConv(city_raw),
        ]),
        key("Copyright", "", &[
            Group2("Author"),
            Desire(&[
                (0, "EXIF:Copyright"),
                (1, "IPTC:CopyrightNotice"),
                (2, "XMP-dc:Rights"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("EXIF:Copyright", |v, cx| {
                    let enc = cx.option("CharsetEXIF");
                    if enc.truthy() {
                        let v_ = v.clone();
                        cx.encode_text(&v_, &enc);
                        return v_;
                    }
                    v.clone()
                }),
                ("IPTC:CopyrightNotice", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-dc:Rights", |v, _| v.clone()),
            ]),
            RawConv(|_, cx| {
                if cx.val[0].is_defined() && !re!("^ *$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if cx.val[3].is_undef()
                    || cx.val[2].is_defined() && (cx.val[4].is_undef() || text_eq(&cx.val[3], &cx.val[4]))
                {
                    return cx.val[2].clone();
                }
                recover_truncated_iptc(&cx.val[1], &cx.val[2], 128)
            }),
        ]),
        key("Country", "", &[
            Group2("Location"),
            Desire(&[
                (0, "IPTC:Country-PrimaryLocationName"),
                (1, "XMP-photoshop:Country"),
                (2, "XMP-iptcExt:LocationShownCountryName"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("IPTC:Country-PrimaryLocationName", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-iptcExt:LocationShownCountryName", |v, _| v.clone()),
                ("XMP-photoshop:Country", |v, _| v.clone()),
            ]),
            RawConv(|_, cx| {
                let xmp_val = cx.val[2].truthy_or(&cx.val[1]);
                if cx.val[3].is_undef()
                    || xmp_val.is_defined() && (cx.val[4].is_undef() || text_eq(&cx.val[3], &cx.val[4]))
                {
                    return xmp_val.clone();
                }
                recover_truncated_iptc(&cx.val[0], &xmp_val, 64)
            }),
        ]),
        key("CreateDate", "", &[
            Group2("Time"),
            Desire(&[
                (0, "Composite:SubSecCreateDate"),
                (1, "EXIF:CreateDate"),
                (2, "IPTC:DigitalCreationDate"),
                (3, "IPTC:DigitalCreationTime"),
                (4, "XMP-xmp:CreateDate"),
                (5, "CurrentIPTCDigest"),
                (6, "IPTCDigest"),
            ]),
            IsWritable,
            NoShift,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("Composite:SubSecCreateDate", |v, cx| {
                    cx.keep_type = false;
                    v.clone()
                }),
                ("IPTC:DigitalCreationDate", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("IPTC:DigitalCreationTime", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-xmp:CreateDate", |v, _| v.clone()),
            ]),
            RawConv(|v, cx| {
                when(
                    cx.val[0].is_defined()
                        || cx.val[1].is_defined()
                        || cx.val[2].truthy()
                        || cx.val[4].is_defined()
                            && (cx.val[5].is_undef() || cx.val[6].is_undef() || text_eq(&cx.val[5], &cx.val[6])),
                    v,
                )
            }),
            ValueConv(|_, cx| {
                if cx.val[0].is_defined() && !re!("^[: ]*$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if cx.val[1].is_defined() && !re!("^[: ]*$").is_match(&cx.val[1]) {
                    return cx.val[1].clone();
                }
                if cx.val[5].is_undef()
                    || cx.val[4].is_defined() && (cx.val[6].is_undef() || text_eq(&cx.val[5], &cx.val[6]))
                {
                    return cx.val[4].clone();
                }
                if cx.val[2].truthy() {
                    return if cx.val[3].truthy() { cat![cx.val[2], " ", cx.val[3]] } else { cx.val[2].clone() };
                }
                Undef
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Creator", "", &[
            Group2("Author"),
            Desire(&[
                (0, "EXIF:Artist"),
                (1, "IPTC:By-line"),
                (2, "XMP-dc:Creator"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsList,
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("EXIF:Artist", |v, _| v.clone()),
                ("IPTC:By-line", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-dc:Creator", |v, _| v.clone()),
            ]),
            RawConv(|_, cx| {
                if cx.val[0].is_defined() && !re!("^ *$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if cx.val[3].is_undef()
                    || cx.val[2].is_defined() && (cx.val[4].is_undef() || text_eq(&cx.val[3], &cx.val[4]))
                {
                    return cx.val[2].clone();
                }
                recover_truncated_iptc(&cx.val[1], &cx.val[2], 32)
            }),
        ]),
        key("DateTimeOriginal", "", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Desire(&[
                (0, "Composite:SubSecDateTimeOriginal"),
                (1, "EXIF:DateTimeOriginal"),
                (2, "IPTC:DateCreated"),
                (3, "IPTC:TimeCreated"),
                (4, "XMP-photoshop:DateCreated"),
                (5, "CurrentIPTCDigest"),
                (6, "IPTCDigest"),
            ]),
            IsWritable,
            NoShift,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("Composite:SubSecDateTimeOriginal", |v, cx| {
                    cx.keep_type = false;
                    v.clone()
                }),
                ("IPTC:DateCreated", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("IPTC:TimeCreated", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-photoshop:DateCreated", |v, _| v.clone()),
            ]),
            RawConv(|v, cx| {
                when(
                    cx.val[0].is_defined()
                        || cx.val[1].is_defined()
                        || cx.val[2].truthy()
                        || cx.val[4].is_defined()
                            && (cx.val[5].is_undef() || cx.val[6].is_undef() || text_eq(&cx.val[5], &cx.val[6])),
                    v,
                )
            }),
            ValueConv(|_, cx| {
                if cx.val[0].is_defined() && !re!("^[: ]*$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if cx.val[1].is_defined() && !re!("^[: ]*$").is_match(&cx.val[1]) {
                    return cx.val[1].clone();
                }
                if cx.val[5].is_undef()
                    || cx.val[4].is_defined() && (cx.val[6].is_undef() || text_eq(&cx.val[5], &cx.val[6]))
                {
                    return cx.val[4].clone();
                }
                if cx.val[2].truthy() {
                    return if cx.val[3].truthy() { cat![cx.val[2], " ", cx.val[3]] } else { cx.val[2].clone() };
                }
                Undef
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Description", "", &[
            Desire(&[
                (0, "EXIF:ImageDescription"),
                (1, "IPTC:Caption-Abstract"),
                (2, "XMP-dc:Description"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("EXIF:ImageDescription", |v, _| v.clone()),
                ("IPTC:Caption-Abstract", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-dc:Description", |v, _| v.clone()),
            ]),
            RawConv(|_, cx| {
                if cx.val[0].is_defined() && !re!("^ *$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if cx.val[3].is_undef()
                    || cx.val[2].is_defined() && (cx.val[4].is_undef() || text_eq(&cx.val[3], &cx.val[4]))
                {
                    return cx.val[2].clone();
                }
                recover_truncated_iptc(&cx.val[1], &cx.val[2], 2000)
            }),
        ]),
        key("Keywords", "", &[
            Desire(&[(0, "IPTC:Keywords"), (1, "XMP-dc:Subject"), (2, "CurrentIPTCDigest"), (3, "IPTCDigest")]),
            IsList,
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("IPTC:Keywords", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-dc:Subject", |v, _| v.clone()),
            ]),
            RawConv(|_, cx| {
                if cx.val[2].is_undef()
                    || cx.val[1].is_defined() && (cx.val[3].is_undef() || text_eq(&cx.val[2], &cx.val[3]))
                {
                    return cx.val[1].clone();
                }
                recover_truncated_iptc(&cx.val[0], &cx.val[1], 64)
            }),
        ]),
        key("Location", "", &[
            Group2("Location"),
            Desire(&[
                (0, "IPTC:Sub-location"),
                (1, "XMP-iptcCore:Location"),
                (2, "XMP-iptcExt:LocationShownSublocation"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("IPTC:Sub-location", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-iptcCore:Location", |v, _| v.clone()),
                ("XMP-iptcExt:LocationShownSublocation", |v, _| v.clone()),
            ]),
            RawConv(city_raw),
        ]),
        key("ModifyDate", "", &[
            Group2("Time"),
            Desire(&[
                (0, "Composite:SubSecModifyDate"),
                (1, "EXIF:ModifyDate"),
                (2, "XMP-xmp:ModifyDate"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            NoShift,
            WriteCheck(|_, _| "".into()),
            DelCheck(|_, _| "".into()),
            WriteAlso(&[
                ("Composite:SubSecModifyDate", |v, cx| {
                    cx.keep_type = false;
                    v.clone()
                }),
                ("XMP-xmp:ModifyDate", |v, _| v.clone()),
            ]),
            RawConv(|_, cx| {
                if cx.val[0].is_defined() && !re!("^[: ]*$").is_match(&cx.val[0]) {
                    return cx.val[0].clone();
                }
                if cx.val[1].is_defined() && !re!("^[: ]*$").is_match(&cx.val[1]) {
                    return cx.val[1].clone();
                }
                if cx.val[3].is_undef() || cx.val[4].is_undef() || text_eq(&cx.val[3], &cx.val[4]) {
                    return cx.val[2].clone();
                }
                Undef
            }),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Orientation", "", &[
            Require(&[(0, "EXIF:Orientation")]),
            IsWritable,
            WriteCheck(|_, _| "".into()),
            DelCheck(|_, _| "".into()),
            WriteAlso(&[("EXIF:Orientation", |v, _| v.clone())]),
            ValueConv(|v, _| v.clone()),
            PrintMap(exif::ORIENTATION),
        ]),
        key("Rating", "", &[
            Require(&[(0, "XMP-xmp:Rating")]),
            IsWritable,
            WriteCheck(|_, _| "".into()),
            DelCheck(|_, _| "".into()),
            WriteAlso(&[("XMP-xmp:Rating", |v, _| v.clone())]),
            ValueConv(|v, _| v.clone()),
        ]),
        key("State", "", &[
            Group2("Location"),
            Desire(&[
                (0, "IPTC:Province-State"),
                (1, "XMP-photoshop:State"),
                (2, "XMP-iptcExt:LocationShownProvinceState"),
                (3, "CurrentIPTCDigest"),
                (4, "IPTCDigest"),
            ]),
            IsWritable,
            WriteCheck(|_, cx| reconcile_iptc_digest(cx)),
            DelCheck(|_, cx| reconcile_iptc_digest(cx)),
            WriteAlso(&[
                ("IPTC:Province-State", |v, cx| {
                    cx.edit_group = true;
                    v.clone()
                }),
                ("XMP-iptcExt:LocationShownProvinceState", |v, _| v.clone()),
                ("XMP-photoshop:State", |v, _| v.clone()),
            ]),
            RawConv(city_raw),
        ]),
    ],
    ..TableDef::new("MWG::Composite")
};

pub static MWG_KEYWORD_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("mwg-kw"),
    tags: &[key("Hierarchy", "", &[List("Bag"), Struct(&KEYWORD_STRUCT)])],
    ..TableDef::new("MWG KeywordInfo")
};

/// MWG 2.0 XMP hierarchical keyword namespace tags.
pub static KEYWORDS: TableDef = TableDef {
    groups: ["XMP", "XMP-mwg-kw", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("mwg-kw"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Keywords", "KeywordInfo", &[Struct(&MWG_KEYWORD_INFO_STRUCT)]),
        key("KeywordsHierarchy", "HierarchicalKeywords", &[Flat]),
        key("KeywordsHierarchyApplied", "HierarchicalKeywords1Applied", &[Flat]),
        key("KeywordsHierarchyChildren", "HierarchicalKeywords1Children", &[Flat]),
        key("KeywordsHierarchyChildrenApplied", "HierarchicalKeywords2Applied", &[Flat]),
        key("KeywordsHierarchyChildrenChildren", "HierarchicalKeywords2Children", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenApplied", "HierarchicalKeywords3Applied", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenChildren", "HierarchicalKeywords3Children", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenChildrenApplied", "HierarchicalKeywords4Applied", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenChildrenChildren", "HierarchicalKeywords4Children", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenChildrenChildrenApplied", "HierarchicalKeywords5Applied", &[Flat]),
        key(
            "KeywordsHierarchyChildrenChildrenChildrenChildrenChildren",
            "HierarchicalKeywords5Children",
            &[Flat, NoSubStruct],
        ),
        key(
            "KeywordsHierarchyChildrenChildrenChildrenChildrenChildrenApplied",
            "HierarchicalKeywords6Applied",
            &[Flat],
        ),
        key("KeywordsHierarchyChildrenChildrenChildrenChildrenChildrenKeyword", "HierarchicalKeywords6", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenChildrenChildrenKeyword", "HierarchicalKeywords5", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenChildrenKeyword", "HierarchicalKeywords4", &[Flat]),
        key("KeywordsHierarchyChildrenChildrenKeyword", "HierarchicalKeywords3", &[Flat]),
        key("KeywordsHierarchyChildrenKeyword", "HierarchicalKeywords2", &[Flat]),
        key("KeywordsHierarchyKeyword", "HierarchicalKeywords1", &[Flat]),
    ],
    ..TableDef::new("MWG::Keywords")
};

pub static MWG_REGION_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("mwg-rs"),
    tags: &[
        key("AppliedToDimensions", "", &[Struct(&xmp::DIMENSIONS_STRUCT)]),
        key("RegionList", "", &[List("Bag"), Struct(&REGION_STRUCT), FlatName("Region")]),
    ],
    ..TableDef::new("MWG RegionInfo")
};

/// MWG 2.0 XMP region namespace tags.
pub static REGIONS: TableDef = TableDef {
    groups: ["XMP", "XMP-mwg-rs", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("mwg-rs"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Regions", "RegionInfo", &[Struct(&MWG_REGION_INFO_STRUCT), FlatName("Region")]),
        key("RegionsRegionList", "RegionList", &[Flat]),
    ],
    ..TableDef::new("MWG::Regions")
};

fn city_raw(_: &Value, cx: &mut Cx<'_>) -> Value {
    let xmp_val = cx.val[2].truthy_or(&cx.val[1]);
    if cx.val[3].is_undef() || xmp_val.is_defined() && (cx.val[4].is_undef() || text_eq(&cx.val[3], &cx.val[4])) {
        return xmp_val.clone();
    }
    recover_truncated_iptc(&cx.val[0], &xmp_val, 32)
}
