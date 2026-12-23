// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Extensible Image Serialization Format metadata.

use super::print_date;
use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::xmp::{base64_data, xmp_date};

/// XISF tags.
pub static MAIN: TableDef = TableDef {
    groups: ["XML", "XML", "Image"],
    tags: &[
        key("Abstract", "", &[]),
        key("AccessRights", "", &[]),
        key("Authors", "", &[Group2("Author")]),
        key("BibliographicReferences", "", &[]),
        key("BriefDescription", "", &[]),
        key("CompressionCodecs", "", &[]),
        key("CompressionLevel", "", &[]),
        key("Contributors", "", &[Group2("Author")]),
        key("Copyright", "", &[Group2("Author")]),
        key("CreationTime", "CreateDate", &[
            Group2("Time"),
            Shift("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            PrintConv(print_date),
        ]),
        key("CreatorApplication", "", &[]),
        key("CreatorModule", "", &[]),
        key("CreatorOS", "", &[]),
        key("Description", "", &[]),
        key("ImageBounds", "", &[]),
        key("ImageColorSpace", "ColorSpace", &[]),
        key("ImageData", "", &[Binary]),
        key("ImageGeometry", "", &[]),
        key("ImageICCProfile", "ICC_Profile", &[Binary, ValueConv(|v, _| base64_data(v))]),
        key("ImageICCProfileLocation", "ICCProfileLocation", &[]),
        key("ImageId", "ImageID", &[]),
        key("ImageImageType", "ImageType", &[]),
        key("ImageLocation", "", &[]),
        key("ImageOffset", "ImagePixelOffset", &[]),
        key("ImageOrientation", "Orientation", &[]),
        key("ImagePixelStorage", "", &[]),
        key("ImageResolutionHorizontal", "XResolution", &[]),
        key("ImageResolutionUnit", "ResolutionUnit", &[]),
        key("ImageResolutionVertical", "YResolution", &[]),
        key("ImageSampleFormat", "", &[]),
        key("ImageUuid", "UUID", &[]),
        key("Keywords", "", &[]),
        key("Languages", "", &[]),
        key("License", "", &[]),
        key("OriginalCreationTime", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Shift("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            PrintConv(print_date),
        ]),
        key("RelatedResources", "", &[]),
        key("Title", "", &[]),
    ],
    ..TableDef::new("XISF::Main")
};
