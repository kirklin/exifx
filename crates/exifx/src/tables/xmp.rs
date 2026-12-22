// SPDX-License-Identifier: GPL-3.0-or-later
//! Read XMP meta information.

use super::{
    darwin_core, dji, exif, google, gps, jpeg, jpeg2000, microsoft, mwg, nikon, panasonic, photo_mechanic, plus,
    print_date, xmp2, Cx,
};
use super::def::{key, Data, Lookup, Namespace, SubDir, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::exif::{convert_fraction, convert_parameter, print_exposure_time, print_f_number, print_fraction};
use crate::formats::exif::lens::print_lens_info;
use crate::formats::gps::{to_degrees, to_dms, Coord, DmsFormat};
use crate::formats::pdf::convert_pdf_date;
use crate::formats::validate::validate_xmp_date;
use crate::formats::xmp::{
    base64_data, base64_text, convert_rational_list, get_lang_info, print_lens_id, process_xmp, xmp_date,
};
use crate::formats::xmp2::process_seal;
use crate::value::*;
use crate::write::exif::convert_lens_info;
use crate::write::pdf::write_pdf_value;
use crate::write::values::rationalize;
use crate::write::xmp::{check_xmp_value, write_xmp};

/// When writing extended XMP, resources bigger than this get placed in their own rdf:Description so they can be moved
/// to the extended segments if necessary.
pub static NEW_DESC_THRESH: i64 = 10240;

pub static NUM_PAD_LINES: i64 = 24;

pub static NS_URI: TextNames = &[
    ("DICOM", "http://ns.adobe.com/DICOM/"),
    ("GAudio", "http://ns.google.com/photos/1.0/audio/"),
    ("GCamera", "http://ns.google.com/photos/1.0/camera/"),
    ("GContainer", "http://ns.google.com/photos/1.0/container/"),
    ("GCreations", "http://ns.google.com/photos/1.0/creations/"),
    ("GDepth", "http://ns.google.com/photos/1.0/depthmap/"),
    ("GFocus", "http://ns.google.com/photos/1.0/focus/"),
    ("GImage", "http://ns.google.com/photos/1.0/image/"),
    ("GPano", "http://ns.google.com/photos/1.0/panorama/"),
    ("GSpherical", "http://ns.google.com/videos/1.0/spherical/"),
    ("GettyImagesGIFT", "http://xmp.gettyimages.com/gift/1.0/"),
    ("HDRGainMap", "http://ns.apple.com/HDRGainMap/1.0/"),
    ("Iptc4xmpCore", "http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/"),
    ("Iptc4xmpExt", "http://iptc.org/std/Iptc4xmpExt/2008-02-29/"),
    ("LImage", "http://ns.leiainc.com/photos/1.0/image/"),
    ("MP", "http://ns.microsoft.com/photo/1.2/"),
    ("MP1", "http://ns.microsoft.com/photo/1.1"),
    ("MPRI", "http://ns.microsoft.com/photo/1.2/t/RegionInfo#"),
    ("MPReg", "http://ns.microsoft.com/photo/1.2/t/Region#"),
    ("MicrosoftPhoto", "http://ns.microsoft.com/photo/1.0"),
    ("Profile", "http://ns.google.com/photos/dd/1.0/profile/"),
    ("aas", "http://ns.apple.com/adjustment-settings/1.0/"),
    ("acdsee", "http://ns.acdsee.com/iptc/1.0/"),
    ("acdsee-rs", "http://ns.acdsee.com/regions/"),
    ("album", "http://ns.adobe.com/album/1.0/"),
    ("apdi", "http://ns.apple.com/pixeldatainfo/1.0/"),
    ("apple-fi", "http://ns.apple.com/faceinfo/1.0/"),
    ("ast", "http://ns.nikon.com/asteroid/1.0/"),
    ("aux", "http://ns.adobe.com/exif/1.0/aux/"),
    ("cc", "http://creativecommons.org/ns#"),
    ("cell", "http://developer.sonyericsson.com/cell/1.0/"),
    ("crd", "http://ns.adobe.com/camera-raw-defaults/1.0/"),
    ("creatorAtom", "http://ns.adobe.com/creatorAtom/1.0/"),
    ("crlcp", "http://ns.adobe.com/camera-raw-embedded-lens-profile/1.0/"),
    ("crs", "http://ns.adobe.com/camera-raw-settings/1.0/"),
    ("crss", "http://ns.adobe.com/camera-raw-saved-settings/1.0/"),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("dcterms", "http://purl.org/dc/terms/"),
    ("dex", "http://ns.optimasc.com/dex/1.0/"),
    ("digiKam", "http://www.digikam.org/ns/1.0/"),
    ("drone-dji", "http://www.dji.com/drone-dji/1.0/"),
    ("dwc", "http://rs.tdwg.org/dwc/index.htm"),
    ("et", "http://ns.exiftool.org/1.0/"),
    ("exif", "http://ns.adobe.com/exif/1.0/"),
    ("exifEX", "http://cipa.jp/exif/1.0/"),
    ("expressionmedia", "http://ns.microsoft.com/expressionmedia/1.0/"),
    ("extensis", "http://ns.extensis.com/extensis/1.0/"),
    ("fpv", "http://ns.fastpictureviewer.com/fpv/1.0/"),
    ("hdr_metadata", "http://ns.adobe.com/hdr-metadata/1.0/"),
    ("hdrgm", "http://ns.adobe.com/hdr-gain-map/1.0/"),
    ("iX", "http://ns.adobe.com/iX/1.0/"),
    ("ics", "http://ns.idimager.com/ics/1.0/"),
    ("lr", "http://ns.adobe.com/lightroom/1.0/"),
    ("mediapro", "http://ns.iview-multimedia.com/mediapro/1.0/"),
    ("mwg-coll", "http://www.metadataworkinggroup.com/schemas/collections/"),
    ("mwg-kw", "http://www.metadataworkinggroup.com/schemas/keywords/"),
    ("mwg-rs", "http://www.metadataworkinggroup.com/schemas/regions/"),
    ("nine", "http://ns.nikon.com/nine/1.0/"),
    ("panorama", "http://ns.adobe.com/photoshop/1.0/panorama-profile"),
    ("pdf", "http://ns.adobe.com/pdf/1.3/"),
    ("pdfx", "http://ns.adobe.com/pdfx/1.3/"),
    ("photoshop", "http://ns.adobe.com/photoshop/1.0/"),
    ("plus", "http://ns.useplus.org/ldf/xmp/1.0/"),
    ("pmi", "http://prismstandard.org/namespaces/pmi/2.2/"),
    ("prism", "http://prismstandard.org/namespaces/basic/2.0/"),
    ("prl", "http://prismstandard.org/namespaces/prl/2.1/"),
    ("prm", "http://prismstandard.org/namespaces/prm/3.0/"),
    ("pur", "http://prismstandard.org/namespaces/prismusagerights/2.1/"),
    ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
    ("sdc", "http://ns.nikon.com/sdc/1.0/"),
    ("seal", "http://ns.seal/2024/1.0/"),
    ("stArea", "http://ns.adobe.com/xmp/sType/Area#"),
    ("stCamera", "http://ns.adobe.com/photoshop/1.0/camera-profile"),
    ("stDim", "http://ns.adobe.com/xap/1.0/sType/Dimensions#"),
    ("stEvt", "http://ns.adobe.com/xap/1.0/sType/ResourceEvent#"),
    ("stFnt", "http://ns.adobe.com/xap/1.0/sType/Font#"),
    ("stJob", "http://ns.adobe.com/xap/1.0/sType/Job#"),
    ("stMfs", "http://ns.adobe.com/xap/1.0/sType/ManifestItem#"),
    ("stRef", "http://ns.adobe.com/xap/1.0/sType/ResourceRef#"),
    ("stVer", "http://ns.adobe.com/xap/1.0/sType/Version#"),
    ("svg", "http://www.w3.org/2000/svg"),
    ("swf", "http://ns.adobe.com/swf/1.0/"),
    ("tiff", "http://ns.adobe.com/tiff/1.0/"),
    ("x", "adobe:ns:meta/"),
    ("xmp", "http://ns.adobe.com/xap/1.0/"),
    ("xmpBJ", "http://ns.adobe.com/xap/1.0/bj/"),
    ("xmpDM", "http://ns.adobe.com/xmp/1.0/DynamicMedia/"),
    ("xmpDSA", "http://leica-camera.com/digital-shift-assistant/1.0/"),
    ("xmpG", "http://ns.adobe.com/xap/1.0/g/"),
    ("xmpGImg", "http://ns.adobe.com/xap/1.0/g/img/"),
    ("xmpMM", "http://ns.adobe.com/xap/1.0/mm/"),
    ("xmpNote", "http://ns.adobe.com/xmp/note/"),
    ("xmpPLUS", "http://ns.adobe.com/xap/1.0/PLUS/"),
    ("xmpRights", "http://ns.adobe.com/xap/1.0/rights/"),
    ("xmpTPg", "http://ns.adobe.com/xap/1.0/t/pg/"),
    ("xmpidq", "http://ns.adobe.com/xmp/Identifier/qual/1.0/"),
];

/// Special tags in structures below NOTE: this lookup is duplicated in TagLookup.pm!!
pub static SPECIAL_STRUCT: &[&str] = &["GROUPS", "NAMESPACE", "NOTES", "SORT_ORDER", "STRUCT_NAME", "TYPE"];

/// Standard path locations for XMP in major file types.
pub static STD_PATH: TextNames = &[("JPEG", "JPEG-APP1-XMP"), ("PSD", "PSD-XMP"), ("TIFF", "TIFF-IFD0-XMP")];

/// Lookup for translating to ExifTool namespaces (and family 1 group names)
pub static STD_XLAT_NS: TextNames = &[
    ("GettyImagesGIFT", "getty"),
    ("Iptc4xmpCore", "iptcCore"),
    ("Iptc4xmpExt", "iptcExt"),
    ("MicrosoftPhoto", "microsoft"),
    ("hdr_metadata", "hdr"),
    ("photomechanic", "photomech"),
    ("prismusagerights", "pur"),
];

/// Individual resources and namespaces to place last in separate rdf:Description's so they can be moved to extended
/// XMP segments if required.
pub static EXTENDED_RES: &[&str] = &["crs", "crss", "photoshop:History", "xap:Thumbnails", "xmp:Thumbnails"];

/// Namespaces to validate more completely when Validate option is used.
pub static VALIDATE_NS: &[&str] = &["exif", "exifEX", "tiff"];

/// ExifTool properties that don't generate tag names (et:tagid is historic)
pub static IGNORE_ET_PROP: &[&str] = &[
    "et:desc", "et:id", "et:index", "et:prt", "et:table", "et:tagid", "et:toolkit", "et:val",
];

/// XMP namespaces which we don't want to contribute to generated EXIF tag names (Note: namespaces with non-standard
/// prefixes aren't currently ignored)
pub static IGNORE_NAMESPACE: &[&str] = &["office", "rdf", "svg", "x", "xml", "xmlns"];

/// Build reverse namespace lookup.
pub static URI_TO_NS: TextNames = &[
    ("adobe:ns:meta/", "x"),
    ("http://cipa.jp/exif/1.0/", "exifEX"),
    ("http://creativecommons.org/ns#", "cc"),
    ("http://developer.sonyericsson.com/cell/1.0/", "cell"),
    ("http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/", "Iptc4xmpCore"),
    ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "Iptc4xmpExt"),
    ("http://leica-camera.com/digital-shift-assistant/1.0/", "xmpDSA"),
    ("http://ns.acdsee.com/iptc/1.0/", "acdsee"),
    ("http://ns.acdsee.com/regions/", "acdsee-rs"),
    ("http://ns.adobe.com/DICOM/", "DICOM"),
    ("http://ns.adobe.com/album/1.0/", "album"),
    ("http://ns.adobe.com/camera-raw-defaults/1.0/", "crd"),
    ("http://ns.adobe.com/camera-raw-embedded-lens-profile/1.0/", "crlcp"),
    ("http://ns.adobe.com/camera-raw-saved-settings/1.0/", "crss"),
    ("http://ns.adobe.com/camera-raw-settings/1.0/", "crs"),
    ("http://ns.adobe.com/creatorAtom/1.0/", "creatorAtom"),
    ("http://ns.adobe.com/exif/1.0/", "exif"),
    ("http://ns.adobe.com/exif/1.0/aux/", "aux"),
    ("http://ns.adobe.com/hdr-gain-map/1.0/", "hdrgm"),
    ("http://ns.adobe.com/hdr-metadata/1.0/", "hdr_metadata"),
    ("http://ns.adobe.com/iX/1.0/", "iX"),
    ("http://ns.adobe.com/lightroom/1.0/", "lr"),
    ("http://ns.adobe.com/pdf/1.3/", "pdf"),
    ("http://ns.adobe.com/pdfx/1.3/", "pdfx"),
    ("http://ns.adobe.com/photoshop/1.0/", "photoshop"),
    ("http://ns.adobe.com/photoshop/1.0/camera-profile", "stCamera"),
    ("http://ns.adobe.com/photoshop/1.0/panorama-profile", "panorama"),
    ("http://ns.adobe.com/swf/1.0/", "swf"),
    ("http://ns.adobe.com/tiff/1.0/", "tiff"),
    ("http://ns.adobe.com/xap/1.0/", "xmp"),
    ("http://ns.adobe.com/xap/1.0/PLUS/", "xmpPLUS"),
    ("http://ns.adobe.com/xap/1.0/bj/", "xmpBJ"),
    ("http://ns.adobe.com/xap/1.0/g/", "xmpG"),
    ("http://ns.adobe.com/xap/1.0/g/img/", "xmpGImg"),
    ("http://ns.adobe.com/xap/1.0/mm/", "xmpMM"),
    ("http://ns.adobe.com/xap/1.0/rights/", "xmpRights"),
    ("http://ns.adobe.com/xap/1.0/sType/Dimensions#", "stDim"),
    ("http://ns.adobe.com/xap/1.0/sType/Font#", "stFnt"),
    ("http://ns.adobe.com/xap/1.0/sType/Job#", "stJob"),
    ("http://ns.adobe.com/xap/1.0/sType/ManifestItem#", "stMfs"),
    ("http://ns.adobe.com/xap/1.0/sType/ResourceEvent#", "stEvt"),
    ("http://ns.adobe.com/xap/1.0/sType/ResourceRef#", "stRef"),
    ("http://ns.adobe.com/xap/1.0/sType/Version#", "stVer"),
    ("http://ns.adobe.com/xap/1.0/t/pg/", "xmpTPg"),
    ("http://ns.adobe.com/xmp/1.0/DynamicMedia/", "xmpDM"),
    ("http://ns.adobe.com/xmp/Identifier/qual/1.0/", "xmpidq"),
    ("http://ns.adobe.com/xmp/note/", "xmpNote"),
    ("http://ns.adobe.com/xmp/sType/Area#", "stArea"),
    ("http://ns.apple.com/HDRGainMap/1.0/", "HDRGainMap"),
    ("http://ns.apple.com/adjustment-settings/1.0/", "aas"),
    ("http://ns.apple.com/faceinfo/1.0/", "apple-fi"),
    ("http://ns.apple.com/pixeldatainfo/1.0/", "apdi"),
    ("http://ns.exiftool.ca/1.0/", "et"),
    ("http://ns.exiftool.org/1.0/", "et"),
    ("http://ns.extensis.com/extensis/1.0/", "extensis"),
    ("http://ns.fastpictureviewer.com/fpv/1.0/", "fpv"),
    ("http://ns.google.com/photos/1.0/audio/", "GAudio"),
    ("http://ns.google.com/photos/1.0/camera/", "GCamera"),
    ("http://ns.google.com/photos/1.0/container/", "GContainer"),
    ("http://ns.google.com/photos/1.0/creations/", "GCreations"),
    ("http://ns.google.com/photos/1.0/depthmap/", "GDepth"),
    ("http://ns.google.com/photos/1.0/focus/", "GFocus"),
    ("http://ns.google.com/photos/1.0/image/", "GImage"),
    ("http://ns.google.com/photos/1.0/panorama/", "GPano"),
    ("http://ns.google.com/photos/dd/1.0/profile/", "Profile"),
    ("http://ns.google.com/videos/1.0/spherical/", "GSpherical"),
    ("http://ns.idimager.com/ics/1.0/", "ics"),
    ("http://ns.iview-multimedia.com/mediapro/1.0/", "mediapro"),
    ("http://ns.leiainc.com/photos/1.0/image/", "LImage"),
    ("http://ns.microsoft.com/expressionmedia/1.0/", "expressionmedia"),
    ("http://ns.microsoft.com/photo/1.0", "MicrosoftPhoto"),
    ("http://ns.microsoft.com/photo/1.1", "MP1"),
    ("http://ns.microsoft.com/photo/1.2/", "MP"),
    ("http://ns.microsoft.com/photo/1.2/t/Region#", "MPReg"),
    ("http://ns.microsoft.com/photo/1.2/t/RegionInfo#", "MPRI"),
    ("http://ns.nikon.com/asteroid/1.0/", "ast"),
    ("http://ns.nikon.com/nine/1.0/", "nine"),
    ("http://ns.nikon.com/sdc/1.0/", "sdc"),
    ("http://ns.optimasc.com/dex/1.0/", "dex"),
    ("http://ns.seal/2024/1.0/", "seal"),
    ("http://ns.useplus.org/ldf/xmp/1.0/", "plus"),
    ("http://prismstandard.org/namespaces/basic/2.0/", "prism"),
    ("http://prismstandard.org/namespaces/pmi/2.2/", "pmi"),
    ("http://prismstandard.org/namespaces/prismusagerights/2.1/", "pur"),
    ("http://prismstandard.org/namespaces/prl/2.1/", "prl"),
    ("http://prismstandard.org/namespaces/prm/3.0/", "prm"),
    ("http://purl.org/dc/elements/1.1/", "dc"),
    ("http://purl.org/dc/terms/", "dcterms"),
    ("http://rs.tdwg.org/dwc/index.htm", "dwc"),
    ("http://www.digikam.org/ns/1.0/", "digiKam"),
    ("http://www.dji.com/drone-dji/1.0/", "drone-dji"),
    ("http://www.metadataworkinggroup.com/schemas/collections/", "mwg-coll"),
    ("http://www.metadataworkinggroup.com/schemas/keywords/", "mwg-kw"),
    ("http://www.metadataworkinggroup.com/schemas/regions/", "mwg-rs"),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf"),
    ("http://www.w3.org/2000/01/rdf-schema#", "rdfs"),
    ("http://www.w3.org/2000/svg", "svg"),
    ("http://xmp.gettyimages.com/gift/1.0/", "GettyImagesGIFT"),
];

/// Translate ExifTool XMP family 1 group names back to standard XMP namespace prefixes.
pub static XMP_NS: TextNames = &[
    ("getty", "GettyImagesGIFT"),
    ("iptcCore", "Iptc4xmpCore"),
    ("iptcExt", "Iptc4xmpExt"),
    ("microsoft", "MicrosoftPhoto"),
    ("photomech", "photomechanic"),
];

pub static JSON_ESC: TextNames = &[
    ("\"", "\""),
    (r"\", r"\"),
    ("b", "\x08"),
    ("f", "\x0c"),
    ("n", "\n"),
    ("r", "\r"),
    ("t", "\t"),
];

pub static AREA_MODELS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("AreaComponents", "", &[List("Seq"), FlatName("Components")]),
        key("ColorRangeMaskAreaSampleInfo", "", &[FlatName("ColorSampleInfo")]),
    ],
    ..TableDef::new("AreaModels")
};

pub static CORR_RANGE_MASK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("AreaModels", "", &[List("Seq"), Struct(&AREA_MODELS_STRUCT)]),
        key("ColorAmount", "", &[Writable("real")]),
        key("DepthFeather", "", &[Writable("real")]),
        key("DepthMax", "", &[Writable("real")]),
        key("DepthMin", "", &[Writable("real")]),
        key("Invert", "", &[Writable("boolean")]),
        key("LumFeather", "", &[Writable("real")]),
        key("LumMax", "", &[Writable("real")]),
        key("LumMin", "", &[Writable("real")]),
        key("LumRange", "", &[]),
        key("LuminanceDepthSampleInfo", "", &[]),
        key("SampleType", "", &[Writable("integer")]),
        key("Type", "", &[]),
        key("Version", "", &[]),
    ],
    ..TableDef::new("CorrRangeMask")
};

pub static CORRECTION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("CorrectionActive", "", &[NoList, Writable("boolean"), FlatName("Active")]),
        key("CorrectionAmount", "", &[NoList, Writable("real"), FlatName("Amount")]),
        key("CorrectionMasks", "", &[List("Seq"), Struct(&CORRECTION_MASK_STRUCT), FlatName("Mask")]),
        key("CorrectionName", "", &[]),
        key("CorrectionRangeMask", "CorrRangeMask", &[Struct(&CORR_RANGE_MASK_STRUCT), FlatName("RangeMask")]),
        key("CorrectionSyncID", "", &[]),
        key("LocalBlacks2012", "", &[NoList, Writable("real"), FlatName("Blacks2012")]),
        key("LocalBrightness", "", &[NoList, Writable("real"), FlatName("Brightness")]),
        key("LocalClarity", "", &[NoList, Writable("real"), FlatName("Clarity")]),
        key("LocalClarity2012", "", &[NoList, Writable("real"), FlatName("Clarity2012")]),
        key("LocalContrast", "", &[NoList, Writable("real"), FlatName("Contrast")]),
        key("LocalContrast2012", "", &[NoList, Writable("real"), FlatName("Contrast2012")]),
        key("LocalDefringe", "", &[NoList, Writable("real"), FlatName("Defringe")]),
        key("LocalDehaze", "", &[NoList, Writable("real"), FlatName("Dehaze")]),
        key("LocalExposure", "", &[NoList, Writable("real"), FlatName("Exposure")]),
        key("LocalExposure2012", "", &[NoList, Writable("real"), FlatName("Exposure2012")]),
        key("LocalHighlights2012", "", &[NoList, Writable("real"), FlatName("Highlights2012")]),
        key("LocalHue", "", &[NoList, Writable("real"), FlatName("Hue")]),
        key("LocalLuminanceNoise", "", &[NoList, Writable("real"), FlatName("LuminanceNoise")]),
        key("LocalMoire", "", &[NoList, Writable("real"), FlatName("Moire")]),
        key("LocalSaturation", "", &[NoList, Writable("real"), FlatName("Saturation")]),
        key("LocalShadows2012", "", &[NoList, Writable("real"), FlatName("Shadows2012")]),
        key("LocalSharpness", "", &[NoList, Writable("real"), FlatName("Sharpness")]),
        key("LocalTemperature", "", &[NoList, Writable("real"), FlatName("Temperature")]),
        key("LocalTexture", "", &[NoList, Writable("real"), FlatName("Texture")]),
        key("LocalTint", "", &[NoList, Writable("real"), FlatName("Tint")]),
        key("LocalToningHue", "", &[NoList, Writable("real"), FlatName("ToningHue")]),
        key("LocalToningSaturation", "", &[NoList, Writable("real"), FlatName("ToningSaturation")]),
        key("LocalWhites2012", "", &[NoList, Writable("real"), FlatName("Whites2012")]),
        key("What", "", &[NoList]),
    ],
    ..TableDef::new("Correction")
};

pub static CORRECTION_MASK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("Alpha", "", &[NoList, Writable("real")]),
        key("Angle", "", &[NoList, Writable("real")]),
        key("Bottom", "", &[NoList, Writable("real")]),
        key("CenterValue", "", &[NoList, Writable("real")]),
        key("CenterWeight", "", &[NoList, Writable("real")]),
        key("CorrectionRangeMask", "CorrRangeMask", &[Struct(&CORR_RANGE_MASK_STRUCT), FlatName("Range")]),
        key("Dabs", "", &[List("Seq")]),
        key("Feather", "", &[NoList, Writable("real")]),
        key("Flipped", "", &[NoList, Writable("boolean")]),
        key("Flow", "", &[NoList, Writable("real")]),
        key("FullX", "", &[NoList, Writable("real")]),
        key("FullY", "", &[NoList, Writable("real")]),
        key("InputDigest", "", &[NoList]),
        key("Left", "", &[NoList, Writable("real")]),
        key("MaskActive", "", &[NoList, Writable("boolean")]),
        key("MaskBlendMode", "", &[NoList, Writable("integer")]),
        key("MaskDigest", "", &[NoList]),
        key("MaskInverted", "", &[NoList, Writable("boolean")]),
        key("MaskName", "", &[NoList]),
        key("MaskSubType", "", &[NoList]),
        key("MaskSyncID", "", &[NoList]),
        key("MaskValue", "", &[NoList, Writable("real"), FlatName("Value")]),
        key("MaskVersion", "", &[NoList]),
        key("Masks", "", &[Struct(&CORRECTION_MASK_STRUCT), NoSubStruct]),
        key("Midpoint", "", &[NoList, Writable("real")]),
        key("Origin", "", &[NoList]),
        key("PerimeterValue", "", &[NoList, Writable("real")]),
        key("Radius", "", &[NoList, Writable("real")]),
        key("ReferencePoint", "", &[NoList]),
        key("Right", "", &[NoList, Writable("real")]),
        key("Roundness", "", &[NoList, Writable("real")]),
        key("SizeX", "", &[NoList, Writable("real")]),
        key("SizeY", "", &[NoList, Writable("real")]),
        key("Top", "", &[NoList, Writable("real")]),
        key("Version", "", &[NoList, Writable("integer")]),
        key("What", "", &[NoList]),
        key("WholeImageArea", "", &[NoList]),
        key("X", "", &[NoList, Writable("real")]),
        key("Y", "", &[NoList, Writable("real")]),
        key("ZeroX", "", &[NoList, Writable("real")]),
        key("ZeroY", "", &[NoList, Writable("real")]),
    ],
    ..TableDef::new("CorrectionMask")
};

pub static FONT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stFnt"),
    tags: &[
        key("childFontFiles", "", &[List("Seq")]),
        key("composite", "", &[Writable("boolean")]),
        key("fontFace", "", &[]),
        key("fontFamily", "", &[]),
        key("fontFileName", "", &[]),
        key("fontName", "", &[]),
        key("fontType", "", &[]),
        key("versionString", "", &[]),
    ],
    ..TableDef::new("Font")
};

pub static JOB_REF_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stJob"),
    tags: &[key("id", "", &[]), key("name", "", &[]), key("url", "", &[])],
    ..TableDef::new("JobRef")
};

/// XMP xmpMM ManifestItem struct.
pub static MANIFEST_ITEM_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stMfs"),
    tags: &[
        key("linkForm", "", &[]),
        key("placedResolutionUnit", "", &[NamespaceOf("xmpMM")]),
        key("placedXResolution", "", &[Writable("real"), NamespaceOf("xmpMM")]),
        key("placedYResolution", "", &[Writable("real"), NamespaceOf("xmpMM")]),
        key("reference", "", &[Struct(&RESOURCE_REF_STRUCT)]),
    ],
    ..TableDef::new("ManifestItem")
};

pub static MAP_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("LabMax", "", &[]),
        key("LabMin", "", &[]),
        key("LumEq", "", &[List("Seq")]),
        key("RGBMax", "", &[]),
        key("RGBMin", "", &[]),
    ],
    ..TableDef::new("MapInfo")
};

pub static OECF_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exif"),
    tags: &[
        key("Columns", "", &[Writable("integer")]),
        key("Names", "", &[List("Seq")]),
        key("Rows", "", &[Writable("integer")]),
        key("Values", "", &[List("Seq"), Writable("rational")]),
    ],
    ..TableDef::new("OECF")
};

pub static PAGE_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpGImg"),
    tags: &[
        key("PageNumber", "", &[Writable("integer"), NamespaceOf("xmpTPg")]),
        key("format", "", &[]),
        key("height", "", &[Writable("integer")]),
        key("image", "", &[Group2("Preview"), ValueConv(|v, _| base64_data(v)), ValueConvInv(|v, _| base64_text(v))]),
        key("width", "", &[Writable("integer")]),
    ],
    ..TableDef::new("PageInfo")
};

/// The xmpMM Pantry.
pub static PANTRY_ITEM_STRUCT: TableDef = TableDef {
    namespace: Namespace::Undefined,
    tags: &[key("InstanceID", "", &[NoList, NamespaceOf("xmpMM")])],
    ..TableDef::new("PantryItem")
};

pub static RANGE_MASK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[key("RangeMaskMapInfo", "", &[Struct(&MAP_INFO_STRUCT), FlatName("MapInfo")])],
    ..TableDef::new("RangeMask")
};

pub static RESOURCE_EVENT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stEvt"),
    tags: &[
        key("action", "", &[]),
        key("changed", "", &[]),
        key("instanceID", "", &[]),
        key("parameters", "", &[]),
        key("softwareAgent", "", &[]),
        key("when", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("ResourceEvent")
};

pub static RESOURCE_REF_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stRef"),
    tags: &[
        key("alternatePaths", "", &[List("Seq")]),
        key("documentID", "", &[]),
        key("filePath", "", &[]),
        key("fromPart", "", &[]),
        key("instanceID", "", &[]),
        key("lastModifyDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("lastURL", "", &[]),
        key("linkCategory", "", &[]),
        key("linkForm", "", &[]),
        key("manageTo", "", &[]),
        key("manageUI", "", &[]),
        key("manager", "", &[]),
        key("managerVariant", "", &[]),
        key("maskMarkers", "", &[PrintText(&[("All", "All"), ("None", "None")])]),
        key("originalDocumentID", "", &[]),
        key("partMapping", "", &[]),
        key("placedResolutionUnit", "", &[]),
        key("placedXResolution", "", &[]),
        key("placedYResolution", "", &[]),
        key("renditionClass", "", &[]),
        key("renditionParams", "", &[]),
        key("toPart", "", &[]),
        key("versionID", "", &[]),
    ],
    ..TableDef::new("ResourceRef")
};

pub static RETOUCH_AREA_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("Feather", "", &[NoList, Writable("real")]),
        key("Masks", "", &[List("Seq"), Struct(&CORRECTION_MASK_STRUCT), FlatName("Mask")]),
        key("Method", "", &[NoList]),
        key("OffsetY", "", &[NoList, Writable("real")]),
        key("Opacity", "", &[NoList, Writable("real")]),
        key("Seed", "", &[NoList, Writable("integer")]),
        key("SourceState", "", &[NoList]),
        key("SourceX", "", &[NoList, Writable("real")]),
        key("SpotType", "", &[NoList]),
    ],
    ..TableDef::new("RetouchArea")
};

pub static SWATCH_GROUP_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpG"),
    tags: &[
        key("Colorants", "", &[List("Seq"), Struct(&COLORANT_STRUCT), FlatName("SwatchColorant")]),
        key("groupName", "", &[]),
        key("groupType", "", &[Writable("integer")]),
    ],
    ..TableDef::new("SwatchGroup")
};

pub static THUMBNAIL_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpGImg"),
    tags: &[
        key("format", "", &[]),
        key("height", "", &[Writable("integer")]),
        key("image", "", &[
            Group2("Preview"),
            Avoid,
            ValueConv(|v, _| base64_data(v)),
            ValueConvInv(|v, _| base64_text(v)),
        ]),
        key("width", "", &[Writable("integer")]),
    ],
    ..TableDef::new("Thumbnail")
};

pub static VERSION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stVer"),
    tags: &[
        key("comments", "", &[]),
        key("event", "", &[Struct(&RESOURCE_EVENT_STRUCT)]),
        key("modifier", "", &[]),
        key("modifyDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("version", "", &[]),
    ],
    ..TableDef::new("Version")
};

pub static ACD_SEE_REGION_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("acdsee-rs"),
    tags: &[
        key("AppliedToDimensions", "", &[Struct(&xmp2::SACD_SEE_DIMENSIONS), FlatName("RegionAppliedToDimensions")]),
        key("RegionList", "", &[List("Bag"), Struct(&xmp2::SACD_SEE_REGION_STRUCT), FlatName("Region")]),
    ],
    ..TableDef::new("ACDSeeRegionInfo")
};

pub static ACD_SEE_REGIONS: TableDef = TableDef {
    groups: ["XMP", "XMP-acdsee-rs", "Image"],
    namespace: Namespace::Prefix("acdsee-rs"),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[key("Regions", "RegionInfoACDSee", &[Struct(&ACD_SEE_REGION_INFO_STRUCT), FlatName("ACDSee")])],
    ..TableDef::new("XMP::ACDSeeRegions")
};

/// Adobe Album namespace properties (album)
pub static ALBUM: TableDef = TableDef {
    groups: ["", "XMP-album", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("album"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Adobe Album"))],
    tags: &[key("Notes", "", &[])],
    ..TableDef::new("XMP::Album")
};

/// Composite XMP tags.
pub static COMPOSITE: TableDef = TableDef {
    tags: &[
        key("Flash", "", &[
            Group2("Camera"),
            Desire(&[
                (0, "XMP:FlashFired"),
                (1, "XMP:FlashReturn"),
                (2, "XMP:FlashMode"),
                (3, "XMP:FlashFunction"),
                (4, "XMP:FlashRedEyeMode"),
                (5, "XMP:Flash"),
            ]),
            IsWritable,
            WriteAlso(&[
                ("XMP:FlashFired", |v, _| Value::from(if (v & 0x01).truthy() { "True" } else { "False" })),
                ("XMP:FlashFunction", |v, _| Value::from(if (v & 0x20).truthy() { "True" } else { "False" })),
                ("XMP:FlashMode", |v, _| (v & 0x18) >> 3),
                ("XMP:FlashRedEyeMode", |v, _| Value::from(if (v & 0x40).truthy() { "True" } else { "False" })),
                ("XMP:FlashReturn", |v, _| (v & 0x06) >> 1),
            ]),
            ValueConv(flash),
            PrintHex,
            PrintLookup(&exif::FLASH),
        ]),
        key("GPSDestLatitudeRef", "", &[
            Group2("Location"),
            Require(&[(0, "XMP-exif:GPSDestLatitude")]),
            ValueConv(|_, cx| latitude_ref(&cx.val[0])),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        key("GPSDestLongitudeRef", "", &[
            Group2("Location"),
            Require(&[(0, "XMP-exif:GPSDestLongitude")]),
            ValueConv(|_, cx| longitude_ref(&cx.val[0])),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        key("GPSLatitudeRef", "", &[
            Group2("Location"),
            Require(&[(0, "XMP-exif:GPSLatitude")]),
            ValueConv(|_, cx| latitude_ref(&cx.val[0])),
            PrintText(&[("N", "North"), ("S", "South")]),
        ]),
        key("GPSLongitudeRef", "", &[
            Group2("Location"),
            Require(&[(0, "XMP-exif:GPSLongitude")]),
            ValueConv(|_, cx| longitude_ref(&cx.val[0])),
            PrintText(&[("E", "East"), ("W", "West")]),
        ]),
        key("LensID", "", &[
            Group2("Camera"),
            Require(&[(0, "XMP-aux:LensID"), (1, "Make")]),
            Desire(&[(2, "LensInfo"), (3, "FocalLength"), (4, "LensModel"), (5, "MaxApertureValue")]),
            Inhibit(&[(6, "Composite:LensID")]),
            ValueConv(|v, _| v.clone()),
            PrintConv(|_, cx| print_lens_id(&mut *cx.et, &cx.val)),
        ]),
    ],
    ..TableDef::new("XMP::Composite")
};

pub static DICOM: TableDef = TableDef {
    groups: ["", "XMP-DICOM", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("DICOM"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("EquipmentInstitution", "", &[]),
        key("EquipmentManufacturer", "", &[]),
        key("PatientDOB", "PatientBirthDate", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("PatientID", "", &[]),
        key("PatientName", "", &[]),
        key("PatientSex", "", &[]),
        key("SeriesDateTime", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("SeriesDescription", "", &[]),
        key("SeriesModality", "", &[]),
        key("SeriesNumber", "", &[]),
        key("StudyDateTime", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("StudyDescription", "", &[]),
        key("StudyID", "", &[]),
        key("StudyPhysician", "", &[]),
    ],
    ..TableDef::new("XMP::DICOM")
};

/// ExifTool namespace properties (et)
pub static EXIFTOOL: TableDef = TableDef {
    groups: ["", "XMP-et", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("et"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("OriginalImageHash", "", &[]),
        key("OriginalImageHashType", "", &[]),
        key("OriginalImageMD5", "", &[]),
    ],
    ..TableDef::new("XMP::ExifTool")
};

pub static EXPRESSION_MEDIA: TableDef = TableDef {
    groups: ["", "XMP-expressionmedia", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("expressionmedia"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("CatalogSets", "", &[List("Bag")]),
        key("Event", "", &[]),
        key("People", "", &[List("Bag")]),
        key("Status", "", &[]),
    ],
    ..TableDef::new("XMP::ExpressionMedia")
};

pub static GETTY_IMAGES: TableDef = TableDef {
    groups: ["", "XMP-getty", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("GettyImagesGIFT"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("AssetID", "", &[]),
        key("CallForImage", "", &[]),
        key("CameraFilename", "", &[]),
        key("CameraMakeModel", "", &[Avoid]),
        key("CameraSerialNumber", "", &[Avoid]),
        key("Composition", "", &[]),
        key("ExclusiveCoverage", "", &[]),
        key("GIFTFtpPriority", "", &[]),
        key("ImageRank", "", &[]),
        key("MediaEventIdDate", "", &[]),
        key("OriginalCreateDateTime", "", &[
            Group2("Time"),
            Avoid,
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("OriginalFilename", "OriginalFileName", &[]),
        key("ParentMEID", "", &[]),
        key("ParentMediaEventID", "", &[]),
        key("Personality", "", &[List("Bag")]),
        key("PrimaryFTP", "", &[List("Bag")]),
        key("RoutingDestinations", "", &[List("Bag")]),
        key("RoutingExclusions", "", &[List("Bag")]),
        key("SecondaryFTP", "", &[List("Bag")]),
        key("TimeShot", "", &[]),
    ],
    ..TableDef::new("XMP::GettyImages")
};

pub static HDR_GAIN_MAP: TableDef = TableDef {
    groups: ["", "XMP-HDRGainMap", "Unknown"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("HDRGainMap"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("HDRGainMapVersion", "", &[
        PrintConv(|v, _| if is_int(v) { unpack("C*", pack!("N", v)).join(".") } else { v.clone() }),
        PrintConvInv(|v, _| {
            if !re!(r"^\d+\.\d+\.\d+\.\d+$").is_match(v) {
                return v.clone();
            }
            unpack1("N", pack!("C*", v.split(".")))
        }),
    ])],
    ..TableDef::new("XMP::HDRGainMap")
};

pub static L_IMAGE: TableDef = TableDef {
    groups: ["", "XMP-LImage", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("LImage"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("MajorVersion", "", &[]),
        key("MinorVersion", "", &[]),
        key("RightAlbedo", "", &[
            Group2("Preview"),
            ValueConv(|v, _| base64_data(v)),
            ValueConvInv(|v, _| base64_text(v)),
        ]),
    ],
    ..TableDef::new("XMP::LImage")
};

/// Adobe Lightroom namespace properties (lr)
pub static LIGHTROOM: TableDef = TableDef {
    groups: ["", "XMP-lr", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("lr"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Adobe Lightroom"))],
    tags: &[
        key("hierarchicalSubject", "", &[List("Bag")]),
        key("privateRTKInfo", "", &[]),
        key("weightedFlatSubject", "", &[List("Bag")]),
    ],
    ..TableDef::new("XMP::Lightroom")
};

/// Main XMP tag table (tag ID's are used for the family 1 group names)
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Unknown"],
    process: Some(process_xmp),
    write: Some(write_xmp),
    tags: &[
        key("DICOM", "DICOM", &[SubTable(&DICOM)]),
        key("Device", "Device", &[SubTable(&google::DEVICE)]),
        key("GAudio", "GAudio", &[SubTable(&google::G_AUDIO)]),
        key("GCamera", "GCamera", &[SubTable(&google::G_CAMERA)]),
        key("GContainer", "GContainer", &[SubTable(&google::G_CONTAINER)]),
        key("GCreations", "GCreations", &[SubTable(&google::G_CREATIONS)]),
        key("GDepth", "GDepth", &[SubTable(&google::G_DEPTH)]),
        key("GFocus", "GFocus", &[SubTable(&google::G_FOCUS)]),
        key("GImage", "GImage", &[SubTable(&google::G_IMAGE)]),
        key("GPano", "GPano", &[SubTable(&google::G_PANO)]),
        key("GSpherical", "GSpherical", &[SubTable(&google::G_SPHERICAL)]),
        key("HDRGainMap", "HDRGainMap", &[SubTable(&HDR_GAIN_MAP)]),
        key("LImage", "LImage", &[SubTable(&L_IMAGE)]),
        key("MP", "MP", &[SubTable(&microsoft::MP)]),
        key("MP1", "MP1", &[SubTable(&microsoft::MP1)]),
        key("PixelLive", "", &[SubTable(&PIXEL_LIVE)]),
        key("aas", "aas", &[SubTable(&AAS)]),
        key("acdsee", "acdsee", &[SubTable(&ACDSEE)]),
        key("acdsee-rs", "acdsee-rs", &[SubTable(&ACD_SEE_REGIONS)]),
        key("album", "album", &[SubTable(&ALBUM)]),
        key("apdi", "apdi", &[SubTable(&APDI)]),
        key("apple-fi", "apple-fi", &[SubTable(&APPLE_FI)]),
        key("ast", "ast", &[SubTable(&nikon::AST)]),
        key("aux", "aux", &[SubTable(&AUX)]),
        key("cc", "cc", &[SubTable(&CC)]),
        key("cell", "cell", &[SubTable(&CELL)]),
        key("crd", "crd", &[SubTable(&CRD)]),
        key("creatorAtom", "creatorAtom", &[SubTable(&CREATOR_ATOM)]),
        key("crs", "crs", &[SubTable(&CRS)]),
        key("dc", "dc", &[SubTable(&DC)]),
        key("dcterms", "dcterms", &[SubTable(&DCTERMS)]),
        key("dex", "dex", &[SubTable(&DEX)]),
        key("digiKam", "digiKam", &[SubTable(&DIGIKAM)]),
        key("drone-dji", "drone-dji", &[SubTable(&dji::XMP)]),
        key("dwc", "dwc", &[SubTable(&darwin_core::MAIN)]),
        key("et", "et", &[SubTable(&EXIFTOOL)]),
        key("exif", "exif", &[SubTable(&EXIF)]),
        key("exifEX", "exifEX", &[SubTable(&EXIF_EX)]),
        key("expressionmedia", "expressionmedia", &[SubTable(&EXPRESSION_MEDIA)]),
        key("extensis", "extensis", &[SubTable(&EXTENSIS)]),
        key("fpv", "fpv", &[SubTable(&FPV)]),
        key("getty", "getty", &[SubTable(&GETTY_IMAGES)]),
        key("hdr", "hdr", &[SubTable(&HDR)]),
        key("hdrgm", "hdrgm", &[SubTable(&HDRGM)]),
        key("ics", "ics", &[SubTable(&ICS)]),
        key("iptcCore", "iptcCore", &[SubTable(&IPTC_CORE)]),
        key("iptcExt", "iptcExt", &[SubTable(&IPTC_EXT)]),
        key("lr", "lr", &[SubTable(&LIGHTROOM)]),
        key("mediapro", "mediapro", &[SubTable(&MEDIA_PRO)]),
        key("microsoft", "microsoft", &[SubTable(&microsoft::XMP)]),
        key("mwg-coll", "mwg-coll", &[SubTable(&mwg::COLLECTIONS)]),
        key("mwg-kw", "mwg-kw", &[SubTable(&mwg::KEYWORDS)]),
        key("mwg-rs", "mwg-rs", &[SubTable(&mwg::REGIONS)]),
        key("nine", "nine", &[SubTable(&nikon::NINE)]),
        key("panorama", "panorama", &[SubTable(&PANORAMA)]),
        key("pdf", "pdf", &[SubTable(&PDF)]),
        key("pdfx", "pdfx", &[SubTable(&PDFX)]),
        key("photomech", "photomech", &[SubTable(&photo_mechanic::XMP)]),
        key("photoshop", "photoshop", &[SubTable(&PHOTOSHOP)]),
        key("plus", "plus", &[SubTable(&plus::XMP)]),
        key("pmi", "pmi", &[SubTable(&PMI)]),
        key("prism", "prism", &[SubTable(&PRISM)]),
        key("prl", "prl", &[SubTable(&PRL)]),
        key("prm", "prm", &[SubTable(&PRM)]),
        key("pur", "pur", &[SubTable(&PUR)]),
        key("rdf", "rdf", &[SubTable(&RDF)]),
        key("sdc", "sdc", &[SubTable(&nikon::SDC)]),
        key("seal", "seal", &[SubTable(&SEAL_NS)]),
        key("swf", "swf", &[SubTable(&SWF)]),
        key("tiff", "tiff", &[SubTable(&TIFF)]),
        key("x", "x", &[SubTable(&X)]),
        key("xmp", "xmp", &[SubTable(&XMP)]),
        key("xmpBJ", "xmpBJ", &[SubTable(&XMP_BJ)]),
        key("xmpDM", "xmpDM", &[SubTable(&XMP_DM)]),
        key("xmpDSA", "xmpDSA", &[SubTable(&panasonic::DSA)]),
        key("xmpMM", "xmpMM", &[SubTable(&XMP_MM)]),
        key("xmpNote", "xmpNote", &[SubTable(&XMP_NOTE)]),
        key("xmpPLUS", "xmpPLUS", &[SubTable(&XMP_PLUS)]),
        key("xmpRights", "xmpRights", &[SubTable(&XMP_RIGHTS)]),
        key("xmpTPg", "xmpTPg", &[SubTable(&XMP_T_PG)]),
    ],
    ..TableDef::new("XMP::Main")
};

pub static MEDIA_PRO: TableDef = TableDef {
    groups: ["", "XMP-mediapro", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("mediapro"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("CatalogSets", "", &[List("Bag")]),
        key("Event", "", &[Avoid]),
        key("Location", "", &[Group2("Location"), Avoid]),
        key("People", "", &[List("Bag")]),
        key("Status", "", &[]),
        key("UserFields", "", &[List("Bag")]),
    ],
    ..TableDef::new("XMP::MediaPro")
};

pub static PIXEL_LIVE: TableDef = TableDef {
    groups: ["", "XMP-PixelLive", "Image"],
    namespace: Namespace::Prefix("PixelLive"),
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("AUTHOR", "Author", &[Group2("Author")]),
        key("COMMENTS", "Comments", &[]),
        key("COPYRIGHT", "Copyright", &[Group2("Author")]),
        key("DATE", "Date", &[Group2("Time")]),
        key("GENRE", "Genre", &[]),
        key("TITLE", "Title", &[]),
    ],
    ..TableDef::new("XMP::PixelLive")
};

pub static SEAL: TableDef = TableDef {
    groups: ["XML", "SEAL", "Document"],
    process: Some(process_seal),
    tags: &[
        key("b", "ByteRange", &[]),
        key("copyright", "Copyright", &[Group2("Author")]),
        key("d", "Domain", &[]),
        key("da", "DigestAlgorithm", &[]),
        key("id", "Identifier", &[]),
        key("info", "SEALComment", &[]),
        key("ka", "KeyAlgorithm", &[]),
        key("kv", "KeyVersion", &[]),
        key("s", "Signature", &[]),
        key("seal", "SEALVersion", &[]),
        key("sf", "SignatureFormat", &[]),
        key("sl", "SignatureLength", &[]),
        key("uid", "UniqueIdentifier", &[]),
    ],
    ..TableDef::new("XMP::SEAL")
};

pub static SVG: TableDef = TableDef {
    groups: ["SVG", "SVG", "Image"],
    namespace: Namespace::Prefix("svg"),
    lang_info: Some(get_lang_info),
    tags: &[
        key("height", "ImageHeight", &[ValueConv(|v, _| re!("px$").replace(v, ""))]),
        key("id", "ID", &[]),
        key("metadataId", "MetadataID", &[]),
        key("version", "SVGVersion", &[]),
        key("width", "ImageWidth", &[ValueConv(|v, _| re!("px$").replace(v, ""))]),
    ],
    ..TableDef::new("XMP::SVG")
};

/// Hack to allow XML containing Dublin Core metadata to be handled like XMP (eg. EPUB - see ZIP.pm)
pub static XML: TableDef = TableDef {
    groups: ["XML", "XML", "Unknown"],
    process: Some(process_xmp),
    tags: &[
        key("dc", "dc", &[SubTable(&DC)]),
        key("lastUpdate", "", &[
            Group2("Time"),
            ValueConv(|v, _| xmp_date(v, false)),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("XMP::XML")
};

pub static AAS: TableDef = TableDef {
    groups: ["", "XMP-aas", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("aas"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("AffineA", "", &[Writable("real")]),
        key("AffineB", "", &[Writable("real")]),
        key("AffineC", "", &[Writable("real")]),
        key("AffineD", "", &[Writable("real")]),
        key("AffineX", "", &[Writable("real")]),
        key("AffineY", "", &[Writable("real")]),
        key("CropH", "", &[Avoid, Writable("integer")]),
        key("CropW", "", &[Avoid, Writable("integer")]),
        key("CropX", "", &[Avoid, Writable("integer")]),
        key("CropY", "", &[Avoid, Writable("integer")]),
        key("Curve0x", "", &[Writable("real")]),
        key("Curve0y", "", &[Writable("real")]),
        key("Curve1x", "", &[Writable("real")]),
        key("Curve1y", "", &[Writable("real")]),
        key("Curve2x", "", &[Writable("real")]),
        key("Curve2y", "", &[Writable("real")]),
        key("Curve3x", "", &[Writable("real")]),
        key("Curve3y", "", &[Writable("real")]),
        key("Curve4x", "", &[Writable("real")]),
        key("Curve4y", "", &[Writable("real")]),
        key("FaceBalanceOrigI", "", &[Writable("real")]),
        key("FaceBalanceOrigQ", "", &[Writable("real")]),
        key("FaceBalanceStrength", "", &[Writable("real")]),
        key("FaceBalanceWarmth", "", &[Writable("real")]),
        key("Highlights", "", &[Avoid, Writable("real")]),
        key("Shadows", "", &[Avoid, Writable("real")]),
        key("Vibrance", "", &[Avoid, Writable("real")]),
    ],
    ..TableDef::new("XMP::aas")
};

pub static ACDSEE: TableDef = TableDef {
    groups: ["XMP", "XMP-acdsee", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("acdsee"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("EditStatus", "", &[]),
        key("FixtureIdentifier", "", &[]),
        key("ObjectCycle", "", &[]),
        key("OriginatingProgram", "", &[]),
        key("ReleaseDate", "", &[]),
        key("ReleaseTime", "", &[]),
        key("Snapshots", "", &[Binary, List("Bag")]),
        key("author", "", &[Group2("Author")]),
        key("caption", "", &[]),
        key("categories", "", &[]),
        key("collections", "", &[]),
        key("datetime", "DateTime", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("dpp", "DPP", &[Binary, Writable("lang-alt")]),
        key("keywords", "", &[List("Bag")]),
        key("notes", "", &[]),
        key("rating", "", &[Writable("real")]),
        key("rawrppused", "", &[Writable("boolean")]),
        key("rpp", "RPP", &[Binary, Writable("lang-alt")]),
        key("tagged", "", &[Writable("boolean")]),
    ],
    ..TableDef::new("XMP::acdsee")
};

pub static APDI: TableDef = TableDef {
    groups: ["", "XMP-apdi", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("apdi"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("AuxiliaryImageType", "", &[]),
        key("NativeFormat", "", &[
            PrintConv(|v, _| {
                if !is_int(v) {
                    return v.clone();
                }
                let tmp = pack!("N", v);
                if re!(r"^\w{4}$").is_match(&tmp) { tmp } else { v.clone() }
            }),
            PrintConvInv(|v, _| if re!(r"^\w{4}$").is_match(v) { unpack1("N", v) } else { v.clone() }),
        ]),
        key("StoredFormat", "", &[
            PrintConv(|v, _| {
                if !is_int(v) {
                    return v.clone();
                }
                let tmp = pack!("N", v);
                if re!(r"^\w{4}$").is_match(&tmp) { tmp } else { v.clone() }
            }),
            PrintConvInv(|v, _| if re!(r"^\w{4}$").is_match(v) { unpack1("N", v) } else { v.clone() }),
        ]),
    ],
    ..TableDef::new("XMP::apdi")
};

pub static APPLE_FI: TableDef = TableDef {
    groups: ["", "XMP-apple-fi", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("apple-fi"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("AngleInfoRoll", "", &[Writable("integer")]),
        key("AngleInfoYaw", "", &[Writable("integer")]),
        key("ConfidenceLevel", "", &[Writable("integer")]),
        key("FaceID", "", &[Writable("integer")]),
        key("Timestamp", "TimeStamp", &[Writable("integer")]),
    ],
    ..TableDef::new("XMP::apple_fi")
};

/// Auxiliary namespace properties (aux) - not fully documented.
pub static AUX: TableDef = TableDef {
    groups: ["", "XMP-aux", "Camera"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("aux"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("ApproximateFocusDistance", "", &[
            Writable("rational"),
            PrintLookup(&Lookup {
                numbers: &[(4294967295, "infinity")],
                other: Some(|v, inverse, _| {
                    match inverse {
                        true if v == "infinity" => 4_294_967_295_i64.into(),
                        false if v == "4294967295" => "infinity".into(),
                        _ => v.clone(),
                    }
                }),
                ..Lookup::EMPTY
            }),
        ]),
        key("DistortionCorrectionAlreadyApplied", "", &[Writable("boolean")]),
        key("EnhanceDenoiseAlreadyApplied", "", &[Writable("boolean")]),
        key("EnhanceDenoiseLumaAmount", "", &[]),
        key("EnhanceDenoiseVersion", "", &[]),
        key("EnhanceDetailsAlreadyApplied", "", &[Writable("boolean")]),
        key("EnhanceDetailsVersion", "", &[]),
        key("EnhanceSuperResolutionAlreadyApplied", "", &[Writable("boolean")]),
        key("EnhanceSuperResolutionScale", "", &[Writable("rational")]),
        key("EnhanceSuperResolutionVersion", "", &[]),
        key("Firmware", "", &[]),
        key("FlashCompensation", "", &[Writable("rational")]),
        key("FujiRatingAlreadyApplied", "", &[Writable("boolean")]),
        key("ImageNumber", "", &[]),
        key("IsMergedHDR", "", &[Writable("boolean")]),
        key("IsMergedPanorama", "", &[Writable("boolean")]),
        key("LateralChromaticAberrationCorrectionAlreadyApplied", "", &[Writable("boolean")]),
        key("Lens", "", &[]),
        key("LensDistortInfo", "", &[]),
        key("LensID", "", &[
            Priority(0),
            ValueConvInv(|v, _| {
                if re!(r"[^-\d ]").is_match(v) {
                    warn("Expected one or more integer values");
                }
                v.clone()
            }),
        ]),
        key("LensInfo", "", &[
            Avoid,
            ValueConv(|v, _| convert_rational_list(&v.to_str()).into()),
            ValueConvInv(|v, _| lens_info_inv(v).map_or_else(|| v.clone(), |lens| lens.join(" "))),
            PrintConv(|v, _| print_lens_info(v)),
            PrintConvInv(|v, _| convert_lens_info(v)),
        ]),
        key("LensSerialNumber", "", &[Avoid]),
        key("NeutralDensityFactor", "", &[]),
        key("OwnerName", "", &[Avoid]),
        key("SerialNumber", "", &[Avoid]),
        key("VignetteCorrectionAlreadyApplied", "", &[Writable("boolean")]),
    ],
    ..TableDef::new("XMP::aux")
};

pub static CC: TableDef = TableDef {
    groups: ["", "XMP-cc", "Author"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("cc"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("attributionName", "", &[]),
        key("attributionURL", "", &[Resource]),
        key("deprecatedOn", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("jurisdiction", "", &[Resource]),
        key("legalcode", "LegalCode", &[Resource]),
        key("license", "", &[Resource]),
        key("morePermissions", "", &[Resource]),
        key("permits", "", &[
            List("Bag"),
            Resource,
            PrintText(&[
                ("cc:DerivativeWorks", "Derivative Works"),
                ("cc:Distribution", "Distribution"),
                ("cc:Reproduction", "Reproduction"),
                ("cc:Sharing", "Sharing"),
            ]),
        ]),
        key("prohibits", "", &[
            List("Bag"),
            Resource,
            PrintText(&[
                ("cc:CommercialUse", "Commercial Use"),
                ("cc:HighIncomeNationUse", "High Income Nation Use"),
            ]),
        ]),
        key("requires", "", &[
            List("Bag"),
            Resource,
            PrintText(&[
                ("cc:Attribution", "Attribution"),
                ("cc:Copyleft", "Copyleft"),
                ("cc:LesserCopyleft", "Lesser Copyleft"),
                ("cc:Notice", "Notice"),
                ("cc:ShareAlike", "Share Alike"),
                ("cc:SourceCode", "Source Code"),
            ]),
        ]),
        key("useGuidelines", "", &[Resource]),
    ],
    ..TableDef::new("XMP::cc")
};

pub static CELL: TableDef = TableDef {
    groups: ["", "XMP-cell", "Location"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("cell"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("cellid", "CellTowerID", &[]),
        key("cgi", "CellGlobalID", &[]),
        key("lac", "LocationAreaCode", &[]),
        key("mcc", "MobileCountryCode", &[]),
        key("mnc", "MobileNetworkCode", &[]),
        key("r", "CellR", &[]),
    ],
    ..TableDef::new("XMP::cell")
};

pub static CRD: TableDef = TableDef {
    groups: ["", "XMP-crd", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("crd"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1)), ("TABLE_DESC", Data::Str("Photoshop Camera Defaults namespace"))],
    tags: CRS.tags,
    ..TableDef::new("XMP::crd")
};

pub static AE_PROJECT_LINK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("creatorAtom"),
    tags: &[
        key("compositionID", "", &[]),
        key("fullPath", "", &[]),
        key("renderOutputModuleIndex", "", &[]),
        key("renderQueueItemID", "", &[]),
        key("renderTimeStamp", "", &[Writable("integer")]),
    ],
    ..TableDef::new("AEProjectLink")
};

pub static MAC_ATOM_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("creatorAtom"),
    tags: &[key("applicationCode", "", &[]), key("invocationAppleEvent", "", &[]), key("posixProjectPath", "", &[])],
    ..TableDef::new("MacAtom")
};

pub static WINDOWS_ATOM_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("creatorAtom"),
    tags: &[key("extension", "", &[]), key("invocationFlags", "", &[]), key("uncProjectPath", "", &[])],
    ..TableDef::new("WindowsAtom")
};

pub static CREATOR_ATOM: TableDef = TableDef {
    groups: ["", "XMP-creatorAtom", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("creatorAtom"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("aeProjectLink", "", &[Struct(&AE_PROJECT_LINK_STRUCT)]),
        key("macAtom", "", &[Struct(&MAC_ATOM_STRUCT)]),
        key("windowsAtom", "", &[Struct(&WINDOWS_ATOM_STRUCT)]),
    ],
    ..TableDef::new("XMP::creatorAtom")
};

pub static AI_LOOK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("AILookData", "", &[]),
        key("Active", "", &[Writable("boolean")]),
        key("InputDigest", "", &[]),
        key("InputDigestVersion", "", &[Writable("integer")]),
    ],
    ..TableDef::new("AILook")
};

pub static DEPTH_BASED_CORR_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("CorrectionActive", "", &[Writable("boolean")]),
        key("CorrectionAmount", "", &[Writable("real")]),
        key("CorrectionMasks", "", &[List("Seq"), Struct(&CORRECTION_MASK_STRUCT), FlatName("Mask")]),
        key("CorrectionSyncID", "", &[]),
        key("LocalCorrectedDepth", "", &[Writable("real")]),
        key("LocalCurveRefineSaturation", "", &[Writable("real")]),
        key("What", "", &[]),
    ],
    ..TableDef::new("DepthBasedCorr")
};

pub static DEPTH_MAP_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("BaseHighlightGuideInputDigest", "", &[]),
        key("BaseHighlightGuideTable", "", &[]),
        key("BaseHighlightGuideVersion", "", &[]),
        key("BaseLayeredDepthInputDigest", "", &[]),
        key("BaseLayeredDepthTable", "", &[]),
        key("BaseLayeredDepthVersion", "", &[]),
        key("BaseRawDepthInputDigest", "", &[]),
        key("BaseRawDepthTable", "", &[]),
        key("BaseRawDepthVersion", "", &[]),
        key("DepthSource", "", &[]),
    ],
    ..TableDef::new("DepthMapInfo")
};

pub static LENS_BLUR_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("Active", "", &[Writable("boolean")]),
        key("BlurAmount", "", &[Writable("real"), FlatName("Amount")]),
        key("BokehAspect", "", &[Writable("real")]),
        key("BokehRotation", "", &[Writable("real")]),
        key("BokehShape", "", &[Writable("real")]),
        key("BokehShapeDetail", "", &[Writable("real")]),
        key("CatEyeAmount", "", &[Writable("real")]),
        key("CatEyeScale", "", &[Writable("real")]),
        key("FocalRange", "", &[]),
        key("FocalRangeSource", "", &[Writable("real")]),
        key("HighlightsBoost", "", &[Writable("real")]),
        key("HighlightsThreshold", "", &[Writable("real")]),
        key("SampledArea", "", &[]),
        key("SampledRange", "", &[]),
        key("SphericalAberration", "", &[Writable("real")]),
        key("SubjectRange", "", &[]),
        key("Version", "", &[]),
    ],
    ..TableDef::new("LensBlur")
};

pub static LOOK_PARMS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("CameraProfile", "", &[]),
        key("Clarity2012", "", &[]),
        key("ConvertToGrayscale", "", &[]),
        key("Highlights2012", "", &[]),
        key("LookTable", "", &[]),
        key("ProcessVersion", "", &[]),
        key("Shadows2012", "", &[]),
        key("ToneCurvePV2012", "", &[List("Seq")]),
        key("ToneCurvePV2012Blue", "", &[List("Seq")]),
        key("ToneCurvePV2012Green", "", &[List("Seq")]),
        key("ToneCurvePV2012Red", "", &[List("Seq")]),
        key("Version", "", &[]),
    ],
    ..TableDef::new("LookParms")
};

pub static LOOK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("crs"),
    tags: &[
        key("Amount", "", &[]),
        key("Cluster", "", &[]),
        key("Copyright", "", &[]),
        key("Group", "", &[Writable("lang-alt")]),
        key("Name", "", &[]),
        key("Parameters", "", &[Struct(&LOOK_PARMS_STRUCT)]),
        key("SupportsAmount", "", &[]),
        key("SupportsMonochrome", "", &[]),
        key("SupportsOutputReferred", "", &[]),
        key("UUID", "", &[]),
    ],
    ..TableDef::new("Look")
};

/// Photoshop Camera Raw namespace properties (crs)
pub static CRS: TableDef = TableDef {
    groups: ["", "XMP-crs", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("crs"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("Photoshop Camera Raw namespace"))],
    tags: &[
        key("AILook", "", &[Struct(&AI_LOOK_STRUCT)]),
        key("AILookAILookData", "AILookData", &[Flat]),
        key("AlreadyApplied", "", &[Writable("boolean")]),
        key("AutoBrightness", "", &[Writable("boolean")]),
        key("AutoContrast", "", &[Writable("boolean")]),
        key("AutoExposure", "", &[Writable("boolean")]),
        key("AutoLateralCA", "", &[Writable("integer")]),
        key("AutoShadows", "", &[Writable("boolean")]),
        key("AutoTone", "", &[Writable("boolean")]),
        key("AutoToneDigest", "", &[]),
        key("AutoToneDigestNoSat", "", &[]),
        key("AutoWhiteVersion", "", &[Writable("integer")]),
        key("Blacks2012", "", &[Writable("integer")]),
        key("BlueHue", "", &[Writable("integer")]),
        key("BlueSaturation", "", &[Writable("integer")]),
        key("Brightness", "", &[Writable("integer")]),
        key("CameraModelRestriction", "", &[]),
        key("CameraProfile", "", &[]),
        key("CameraProfileDigest", "", &[]),
        key("ChromaticAberrationB", "", &[Writable("integer")]),
        key("ChromaticAberrationR", "", &[Writable("integer")]),
        key("CircularGradientBasedCorrections", "", &[
            List("Seq"),
            Struct(&CORRECTION_STRUCT),
            FlatName("CircGradBasedCorr"),
        ]),
        key(
            "CircularGradientBasedCorrectionsCorrectionMasks",
            "CircGradBasedCorrMasks",
            &[Flat, FlatName("CircGradBasedCorrMask")],
        ),
        key("CircularGradientBasedCorrectionsCorrectionMasksDabs", "CircGradBasedCorrMaskDabs", &[Flat, NoList]),
        key("Clarity", "", &[Writable("integer")]),
        key("Clarity2012", "", &[Writable("integer")]),
        key("ClipboardAspectRatio", "", &[Writable("integer")]),
        key("ClipboardOrientation", "", &[Writable("integer")]),
        key("Cluster", "", &[]),
        key("ColorGradeBlending", "", &[Writable("integer")]),
        key("ColorGradeGlobalHue", "", &[Writable("integer")]),
        key("ColorGradeGlobalLum", "", &[Writable("integer")]),
        key("ColorGradeGlobalSat", "", &[Writable("integer")]),
        key("ColorGradeHighlightLum", "", &[Writable("integer")]),
        key("ColorGradeMidtoneHue", "", &[Writable("integer")]),
        key("ColorGradeMidtoneLum", "", &[Writable("integer")]),
        key("ColorGradeMidtoneSat", "", &[Writable("integer")]),
        key("ColorGradeShadowLum", "", &[Writable("integer")]),
        key("ColorNoiseReduction", "", &[Writable("integer")]),
        key("ColorNoiseReductionDetail", "", &[Writable("integer")]),
        key("ColorNoiseReductionSmoothness", "", &[Writable("integer")]),
        key("ColorVariance", "", &[List("Seq"), Writable("real")]),
        key("CompatibleVersion", "", &[]),
        key("ContactInfo", "", &[]),
        key("Contrast", "", &[Avoid, Writable("integer")]),
        key("Contrast2012", "", &[Writable("integer")]),
        key("ConvertToGrayscale", "", &[Writable("boolean")]),
        key("Converter", "", &[]),
        key("Copyright", "", &[Avoid]),
        key("CropAngle", "", &[Writable("real")]),
        key("CropBottom", "", &[Writable("real")]),
        key("CropConstrainToUnitSquare", "", &[Writable("integer")]),
        key("CropConstrainToWarp", "", &[Writable("integer")]),
        key("CropHeight", "", &[Writable("real")]),
        key("CropLeft", "", &[Writable("real")]),
        key("CropRight", "", &[Writable("real")]),
        key("CropTop", "", &[Writable("real")]),
        key("CropUnit", "", &[Writable("integer"), PrintMap(&[(0, "pixels"), (1, "inches"), (2, "cm")])]),
        key("CropUnits", "", &[Writable("integer"), PrintMap(&[(0, "pixels"), (1, "inches"), (2, "cm")])]),
        key("CropWidth", "", &[Writable("real")]),
        key("DNGIgnoreSidecars", "", &[Writable("boolean")]),
        key("DefaultAutoGray", "", &[Writable("boolean")]),
        key("DefaultAutoTone", "", &[Writable("boolean")]),
        key("DefaultsSpecificToISO", "", &[Writable("boolean")]),
        key("DefaultsSpecificToSerial", "", &[Writable("boolean")]),
        key("Defringe", "", &[Writable("integer")]),
        key("DefringeGreenAmount", "", &[Writable("integer")]),
        key("DefringeGreenHueHi", "", &[Writable("integer")]),
        key("DefringeGreenHueLo", "", &[Writable("integer")]),
        key("DefringePurpleAmount", "", &[Writable("integer")]),
        key("DefringePurpleHueHi", "", &[Writable("integer")]),
        key("DefringePurpleHueLo", "", &[Writable("integer")]),
        key("Dehaze", "", &[Writable("real")]),
        key("DepthBasedCorrections", "", &[
            List("Seq"),
            Struct(&DEPTH_BASED_CORR_STRUCT),
            FlatName("DepthBasedCorr"),
        ]),
        key("DepthMapInfo", "", &[Struct(&DEPTH_MAP_INFO_STRUCT)]),
        key("Description", "", &[Avoid, Writable("lang-alt")]),
        key("Exposure", "", &[Writable("real")]),
        key("Exposure2012", "", &[Writable("real")]),
        key("FillLight", "", &[Writable("integer")]),
        key("GradientBasedCorrections", "", &[
            List("Seq"),
            Struct(&CORRECTION_STRUCT),
            FlatName("GradientBasedCorr"),
        ]),
        key("GradientBasedCorrectionsCorrectionMasks", "GradientBasedCorrMasks", &[
            Flat,
            FlatName("GradientBasedCorrMask"),
        ]),
        key("GradientBasedCorrectionsCorrectionMasksDabs", "GradientBasedCorrMaskDabs", &[Flat, NoList]),
        key("GrainAmount", "", &[Writable("integer")]),
        key("GrainFrequency", "", &[Writable("integer")]),
        key("GrainSeed", "", &[Writable("integer")]),
        key("GrainSize", "", &[Writable("integer")]),
        key("GrayMixerAqua", "", &[Writable("integer")]),
        key("GrayMixerBlue", "", &[Writable("integer")]),
        key("GrayMixerGreen", "", &[Writable("integer")]),
        key("GrayMixerMagenta", "", &[Writable("integer")]),
        key("GrayMixerOrange", "", &[Writable("integer")]),
        key("GrayMixerPurple", "", &[Writable("integer")]),
        key("GrayMixerRed", "", &[Writable("integer")]),
        key("GrayMixerYellow", "", &[Writable("integer")]),
        key("GreenHue", "", &[Writable("integer")]),
        key("GreenSaturation", "", &[Writable("integer")]),
        key("Group", "", &[Avoid, Writable("lang-alt")]),
        key("HDREditMode", "", &[Writable("integer")]),
        key("HDRMaxValue", "", &[Writable("real")]),
        key("HasCrop", "", &[Writable("boolean")]),
        key("HasSettings", "", &[Writable("boolean")]),
        key("Highlight2012", "", &[Writable("integer")]),
        key("HighlightRecovery", "", &[Writable("integer")]),
        key("Highlights2012", "", &[Writable("integer")]),
        key("HueAdjustmentAqua", "", &[Writable("integer")]),
        key("HueAdjustmentBlue", "", &[Writable("integer")]),
        key("HueAdjustmentGreen", "", &[Writable("integer")]),
        key("HueAdjustmentMagenta", "", &[Writable("integer")]),
        key("HueAdjustmentOrange", "", &[Writable("integer")]),
        key("HueAdjustmentPurple", "", &[Writable("integer")]),
        key("HueAdjustmentRed", "", &[Writable("integer")]),
        key("HueAdjustmentYellow", "", &[Writable("integer")]),
        key("IncrementalTemperature", "", &[Writable("integer")]),
        key("IncrementalTint", "", &[Writable("integer")]),
        key("JPEGHandling", "", &[]),
        key("LensBlur", "", &[Struct(&LENS_BLUR_STRUCT)]),
        key("LensManualDistortionAmount", "", &[Writable("integer")]),
        key("LensProfileChromaticAberrationScale", "", &[Writable("integer")]),
        key("LensProfileDigest", "", &[]),
        key("LensProfileDistortionScale", "", &[Writable("integer")]),
        key("LensProfileEnable", "", &[Writable("integer")]),
        key("LensProfileFilename", "", &[]),
        key("LensProfileIsEmbedded", "", &[Writable("boolean")]),
        key("LensProfileMatchKeyCameraModelName", "", &[]),
        key("LensProfileMatchKeyExifMake", "", &[]),
        key("LensProfileMatchKeyExifModel", "", &[]),
        key("LensProfileMatchKeyIsRaw", "", &[Writable("boolean")]),
        key("LensProfileMatchKeyLensID", "", &[]),
        key("LensProfileMatchKeyLensInfo", "", &[]),
        key("LensProfileMatchKeyLensName", "", &[]),
        key("LensProfileMatchKeySensorFormatFactor", "", &[Writable("real")]),
        key("LensProfileName", "", &[]),
        key("LensProfileSetup", "", &[]),
        key("LensProfileVignettingScale", "", &[Writable("integer")]),
        key("Look", "", &[Struct(&LOOK_STRUCT)]),
        key("LookName", "", &[NotFlat]),
        key("LuminanceAdjustmentAqua", "", &[Writable("integer")]),
        key("LuminanceAdjustmentBlue", "", &[Writable("integer")]),
        key("LuminanceAdjustmentGreen", "", &[Writable("integer")]),
        key("LuminanceAdjustmentMagenta", "", &[Writable("integer")]),
        key("LuminanceAdjustmentOrange", "", &[Writable("integer")]),
        key("LuminanceAdjustmentPurple", "", &[Writable("integer")]),
        key("LuminanceAdjustmentRed", "", &[Writable("integer")]),
        key("LuminanceAdjustmentYellow", "", &[Writable("integer")]),
        key("LuminanceNoiseReductionContrast", "", &[Writable("integer")]),
        key("LuminanceNoiseReductionDetail", "", &[Writable("integer")]),
        key("LuminanceSmoothing", "", &[Writable("integer")]),
        key("MaskGroupBasedCorrections", "", &[
            List("Seq"),
            Struct(&CORRECTION_STRUCT),
            FlatName("MaskGroupBasedCorr"),
        ]),
        key("MoireFilter", "", &[PrintText(&[("Off", "Off"), ("On", "On")])]),
        key("Name", "", &[Avoid, Writable("lang-alt")]),
        key("NegativeCacheLargePreviewSize", "", &[Writable("integer")]),
        key("NegativeCacheMaximumSize", "", &[Writable("real")]),
        key("NegativeCachePath", "", &[]),
        key("OverrideLookVignette", "", &[Writable("boolean")]),
        key("PaintBasedCorrections", "", &[List("Seq"), Struct(&CORRECTION_STRUCT), FlatName("PaintCorrection")]),
        key("PaintBasedCorrectionsCorrectionMasks", "PaintBasedCorrectionMasks", &[
            Flat,
            FlatName("PaintCorrectionMask"),
        ]),
        key("PaintBasedCorrectionsCorrectionMasksDabs", "PaintCorrectionMaskDabs", &[Flat, NoList]),
        key("ParametricDarks", "", &[Writable("integer")]),
        key("ParametricHighlightSplit", "", &[Writable("integer")]),
        key("ParametricHighlights", "", &[Writable("integer")]),
        key("ParametricLights", "", &[Writable("integer")]),
        key("ParametricMidtoneSplit", "", &[Writable("integer")]),
        key("ParametricShadowSplit", "", &[Writable("integer")]),
        key("ParametricShadows", "", &[Writable("integer")]),
        key("PerspectiveAspect", "", &[Writable("integer")]),
        key("PerspectiveHorizontal", "", &[Writable("integer")]),
        key("PerspectiveRotate", "", &[Writable("real")]),
        key("PerspectiveScale", "", &[Writable("integer")]),
        key("PerspectiveUpright", "", &[
            Writable("integer"),
            PrintMap(&[(0, "Off"), (1, "Auto"), (2, "Full"), (3, "Level"), (4, "Vertical"), (5, "Guided")]),
        ]),
        key("PerspectiveVertical", "", &[Writable("integer")]),
        key("PerspectiveX", "", &[Writable("real")]),
        key("PerspectiveY", "", &[Writable("real")]),
        key("PointColors", "", &[List("Seq")]),
        key("PostCropVignetteAmount", "", &[Writable("integer")]),
        key("PostCropVignetteFeather", "", &[Writable("integer")]),
        key("PostCropVignetteHighlightContrast", "", &[Writable("integer")]),
        key("PostCropVignetteMidpoint", "", &[Writable("integer")]),
        key("PostCropVignetteRoundness", "", &[Writable("integer")]),
        key("PostCropVignetteStyle", "", &[
            Writable("integer"),
            PrintMap(&[(1, "Highlight Priority"), (2, "Color Priority"), (3, "Paint Overlay")]),
        ]),
        key("PresetType", "", &[]),
        key("ProcessVersion", "", &[]),
        key("RangeMaskMapInfo", "RangeMask", &[Struct(&RANGE_MASK_STRUCT), FlatName("RangeMask")]),
        key("RawFileName", "", &[]),
        key("RedEyeInfo", "", &[List("Seq")]),
        key("RedHue", "", &[Writable("integer")]),
        key("RedSaturation", "", &[Writable("integer")]),
        key("RetouchAreas", "", &[List("Seq"), Struct(&RETOUCH_AREA_STRUCT), FlatName("RetouchArea")]),
        key("RetouchAreasMasks", "RetouchAreaMasks", &[Flat, FlatName("RetouchAreaMask")]),
        key("RetouchAreasMasksDabs", "RetouchAreaMaskDabs", &[Flat, NoList]),
        key("RetouchInfo", "", &[List("Seq")]),
        key("SDRBlend", "", &[Writable("real")]),
        key("SDRBrightness", "", &[Writable("real")]),
        key("SDRContrast", "", &[Writable("real")]),
        key("SDRHighlights", "", &[Writable("real")]),
        key("SDRShadows", "", &[Writable("real")]),
        key("SDRWhites", "", &[Writable("real")]),
        key("Saturation", "", &[Avoid, Writable("integer")]),
        key("SaturationAdjustmentAqua", "", &[Writable("integer")]),
        key("SaturationAdjustmentBlue", "", &[Writable("integer")]),
        key("SaturationAdjustmentGreen", "", &[Writable("integer")]),
        key("SaturationAdjustmentMagenta", "", &[Writable("integer")]),
        key("SaturationAdjustmentOrange", "", &[Writable("integer")]),
        key("SaturationAdjustmentPurple", "", &[Writable("integer")]),
        key("SaturationAdjustmentRed", "", &[Writable("integer")]),
        key("SaturationAdjustmentYellow", "", &[Writable("integer")]),
        key("ShadowTint", "", &[Writable("integer")]),
        key("Shadows", "", &[Writable("integer")]),
        key("Shadows2012", "", &[Writable("integer")]),
        key("SharpenDetail", "", &[Writable("integer")]),
        key("SharpenEdgeMasking", "", &[Writable("integer")]),
        key("SharpenRadius", "", &[Writable("real")]),
        key("Sharpness", "", &[Avoid, Writable("integer")]),
        key("ShortName", "", &[Writable("lang-alt")]),
        key("Smoothness", "", &[Writable("integer")]),
        key("SortName", "", &[Writable("lang-alt")]),
        key("SplitToningBalance", "", &[Writable("integer")]),
        key("SplitToningHighlightHue", "", &[Writable("integer")]),
        key("SplitToningHighlightSaturation", "", &[Writable("integer")]),
        key("SplitToningShadowHue", "", &[Writable("integer")]),
        key("SplitToningShadowSaturation", "", &[Writable("integer")]),
        key("SupportsAmount", "", &[Writable("boolean")]),
        key("SupportsColor", "", &[Writable("boolean")]),
        key("SupportsHighDynamicRange", "", &[Writable("boolean")]),
        key("SupportsMonochrome", "", &[Writable("boolean")]),
        key("SupportsNormalDynamicRange", "", &[Writable("boolean")]),
        key("SupportsOutputReferred", "", &[Writable("boolean")]),
        key("SupportsSceneReferred", "", &[Writable("boolean")]),
        key("TIFFHandling", "", &[]),
        key("Temperature", "ColorTemperature", &[Writable("integer")]),
        key("Texture", "", &[Writable("integer")]),
        key("Tint", "", &[Writable("integer")]),
        key("ToggleStyleAmount", "", &[Writable("integer")]),
        key("ToggleStyleDigest", "", &[]),
        key("ToneCurve", "", &[List("Seq")]),
        key("ToneCurveBlue", "", &[List("Seq")]),
        key("ToneCurveGreen", "", &[List("Seq")]),
        key("ToneCurveName", "", &[PrintText(&[
            ("Custom", "Custom"),
            ("Linear", "Linear"),
            ("Medium Contrast", "Medium Contrast"),
            ("Strong Contrast", "Strong Contrast"),
        ])]),
        key("ToneCurveName2012", "", &[]),
        key("ToneCurvePV2012", "", &[List("Seq")]),
        key("ToneCurvePV2012Blue", "", &[List("Seq")]),
        key("ToneCurvePV2012Green", "", &[List("Seq")]),
        key("ToneCurvePV2012Red", "", &[List("Seq")]),
        key("ToneCurveRed", "", &[List("Seq")]),
        key("ToneMapStrength", "", &[Writable("real")]),
        key("UUID", "", &[Avoid]),
        key("UprightCenterMode", "", &[Writable("integer")]),
        key("UprightCenterNormX", "", &[Writable("real")]),
        key("UprightCenterNormY", "", &[Writable("real")]),
        key("UprightDependentDigest", "", &[]),
        key("UprightFocalLength35mm", "", &[Writable("real")]),
        key("UprightFocalMode", "", &[Writable("integer")]),
        key("UprightFourSegmentsCount", "", &[Writable("integer")]),
        key("UprightFourSegments_0", "", &[]),
        key("UprightFourSegments_1", "", &[]),
        key("UprightFourSegments_2", "", &[]),
        key("UprightFourSegments_3", "", &[]),
        key("UprightGuidedDependentDigest", "", &[]),
        key("UprightPreview", "", &[Writable("boolean")]),
        key("UprightTransformCount", "", &[Writable("integer")]),
        key("UprightTransform_0", "", &[]),
        key("UprightTransform_1", "", &[]),
        key("UprightTransform_2", "", &[]),
        key("UprightTransform_3", "", &[]),
        key("UprightTransform_4", "", &[]),
        key("UprightTransform_5", "", &[]),
        key("UprightVersion", "", &[Writable("integer")]),
        key("Version", "", &[]),
        key("Vibrance", "", &[Writable("integer")]),
        key("VignetteAmount", "", &[Writable("integer")]),
        key("VignetteMidpoint", "", &[Writable("integer")]),
        key("What", "", &[]),
        key("WhiteBalance", "", &[
            Avoid,
            PrintText(&[
                ("As Shot", "As Shot"),
                ("Auto", "Auto"),
                ("Cloudy", "Cloudy"),
                ("Custom", "Custom"),
                ("Daylight", "Daylight"),
                ("Flash", "Flash"),
                ("Fluorescent", "Fluorescent"),
                ("Shade", "Shade"),
                ("Tungsten", "Tungsten"),
            ]),
        ]),
        key("Whites2012", "", &[Writable("integer")]),
    ],
    ..TableDef::new("XMP::crs")
};

/// Dublin Core namespace properties (dc)
pub static DC: TableDef = TableDef {
    groups: ["", "XMP-dc", "Other"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("dc"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Dublin Core"))],
    tags: &[
        key("contributor", "", &[Group2("Author"), List("Bag")]),
        key("coverage", "", &[]),
        key("creator", "", &[Group2("Author"), List("Seq")]),
        key("date", "", &[
            Group2("Time"),
            List("Seq"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("description", "", &[Group2("Image"), Writable("lang-alt")]),
        key("format", "", &[Group2("Image")]),
        key("identifier", "", &[Group2("Image")]),
        key("language", "", &[List("Bag")]),
        key("publisher", "", &[Group2("Author"), List("Bag")]),
        key("relation", "", &[List("Bag")]),
        key("rights", "", &[Group2("Author"), Writable("lang-alt")]),
        key("source", "", &[Group2("Author"), Avoid]),
        key("subject", "", &[Group2("Image"), List("Bag")]),
        key("title", "", &[Group2("Image"), Writable("lang-alt")]),
        key("type", "", &[Group2("Image"), List("Bag")]),
    ],
    ..TableDef::new("XMP::dc")
};

/// Dcterms properties.
pub static DCTERMS: TableDef = TableDef {
    groups: ["", "XMP-dcterms", "Other"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("dcterms"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Dublin Core Terms"))],
    tags: &[
        key("created", "CreateDate", &[
            Group2("Time"),
            Avoid,
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("modified", "ModifyDate", &[
            Group2("Time"),
            Avoid,
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("provenance", "", &[]),
    ],
    ..TableDef::new("XMP::dcterms")
};

pub static DEX: TableDef = TableDef {
    groups: ["", "XMP-dex", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("dex"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("crc32", "CRC32", &[Writable("integer")]),
        key("ffid", "FFID", &[]),
        key("licensetype", "LicenseType", &[PrintText(&[
            ("adware", "Adware"),
            ("commercial", "Commercial"),
            ("demo", "Demo"),
            ("freeware", "Freeware"),
            ("open source", "Open Source"),
            ("public domain", "Public Domain"),
            ("shareware", "Shareware"),
            ("unknown", "Unknown"),
        ])]),
        key("os", "OS", &[Writable("integer")]),
        key("rating", "", &[Avoid]),
        key("revision", "", &[]),
        key("shortdescription", "ShortDescription", &[Writable("lang-alt")]),
        key("source", "", &[Avoid]),
    ],
    ..TableDef::new("XMP::dex")
};

pub static DIGIKAM: TableDef = TableDef {
    groups: ["", "XMP-digiKam", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("digiKam"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("CaptionsAuthorNames", "", &[Writable("lang-alt")]),
        key("CaptionsDateTimeStamps", "", &[Group2("Time"), Writable("lang-alt")]),
        key("ColorLabel", "", &[]),
        key("ImageHistory", "", &[Avoid]),
        key("ImageUniqueID", "", &[Avoid]),
        key("LensCorrectionSettings", "", &[]),
        key("PickLabel", "", &[]),
        key("TagsList", "", &[List("Seq")]),
        key("picasawebGPhotoId", "", &[]),
    ],
    ..TableDef::new("XMP::digiKam")
};

pub static CFA_PATTERN_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exif"),
    tags: &[
        key("Columns", "", &[Writable("integer")]),
        key("Rows", "", &[Writable("integer")]),
        key("Values", "", &[List("Seq"), Writable("integer")]),
    ],
    ..TableDef::new("CFAPattern")
};

pub static DEVICE_SETTINGS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exif"),
    tags: &[
        key("Columns", "", &[Writable("integer")]),
        key("Rows", "", &[Writable("integer")]),
        key("Settings", "", &[List("Seq")]),
    ],
    ..TableDef::new("DeviceSettings")
};

/// This conversion allows alternate language support for designated boolean tags.
pub static BOOL_CONV: Lookup = Lookup {
    texts: &[("False", "False"), ("True", "True")],
    other: Some(|v, _, _| {
        match &v.lc().to_text()[..] {
            "false" => "False".into(),
            "true" => "True".into(),
            _ => v.clone(),
        }
    }),
    ..Lookup::EMPTY
};

pub static FLASH_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exif"),
    tags: &[
        key("Fired", "", &[Writable("boolean"), PrintLookup(&BOOL_CONV)]),
        key("Function", "", &[Writable("boolean"), PrintLookup(&BOOL_CONV)]),
        key("Mode", "", &[Writable("integer"), PrintMap(&[(0, "Unknown"), (1, "On"), (2, "Off"), (3, "Auto")])]),
        key("RedEyeMode", "", &[Writable("boolean"), PrintLookup(&BOOL_CONV)]),
        key("Return", "", &[
            Writable("integer"),
            PrintMap(&[(0, "No return detection"), (2, "Return not detected"), (3, "Return detected")]),
        ]),
    ],
    ..TableDef::new("Flash")
};

/// Exif namespace properties (exif)
pub static EXIF: TableDef = TableDef {
    groups: ["", "XMP-exif", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("exif"),
    lang_info: Some(get_lang_info),
    writable: "string",
    priority: Some(0),
    tags: &[
        key("ApertureValue", "", &[
            Writable("rational"),
            ValueConv(|v, _| pow(sqrt(2), v)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("BrightnessValue", "", &[Writable("rational")]),
        key("CFAPattern", "", &[Struct(&CFA_PATTERN_STRUCT)]),
        key("ColorSpace", "", &[
            Writable("integer"),
            ValueConv(|v, _| if v == 0xffffffff { 0xffff.into() } else { v.clone() }),
            ValueConvInv(|v, _| v.clone()),
            PrintMap(&[(1, "sRGB"), (2, "Adobe RGB"), (65535, "Uncalibrated")]),
        ]),
        key("ComponentsConfiguration", "", &[
            List("Seq"),
            Writable("integer"),
            AutoSplit,
            PrintMap(&[(0, "-"), (1, "Y"), (2, "Cb"), (3, "Cr"), (4, "R"), (5, "G"), (6, "B")]),
        ]),
        key("CompressedBitsPerPixel", "", &[Writable("rational")]),
        key("Contrast", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High")]),
            PrintConvInv(|v, _| convert_parameter(v)),
        ]),
        key("CustomRendered", "", &[Writable("integer"), PrintMap(&[(0, "Normal"), (1, "Custom")])]),
        key("DateTimeDigitized", "", &[
            Description("Date/Time Digitized"),
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("DateTimeOriginal", "", &[
            Description("Date/Time Original"),
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("DeviceSettingDescription", "", &[Group2("Camera"), Struct(&DEVICE_SETTINGS_STRUCT)]),
        key("DigitalZoomRatio", "", &[Writable("rational")]),
        key("ExifVersion", "", &[]),
        key("ExposureBiasValue", "ExposureCompensation", &[
            Writable("rational"),
            PrintConv(|v, _| print_fraction(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("ExposureIndex", "", &[Writable("rational")]),
        key("ExposureMode", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(0, "Auto"), (1, "Manual"), (2, "Auto bracket")]),
        ]),
        key("ExposureProgram", "", &[
            Group2("Camera"),
            Writable("integer"),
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
            ]),
        ]),
        key("ExposureTime", "", &[
            Writable("rational"),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("FNumber", "", &[
            Writable("rational"),
            PrintConv(|v, _| print_f_number(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("FileSource", "", &[
            Writable("integer"),
            PrintMap(&[(1, "Film Scanner"), (2, "Reflection Print Scanner"), (3, "Digital Camera")]),
        ]),
        key("Flash", "", &[Group2("Camera"), Struct(&FLASH_STRUCT)]),
        key("FlashEnergy", "", &[Group2("Camera"), Writable("rational")]),
        key("FlashpixVersion", "", &[]),
        key("FocalLength", "", &[
            Group2("Camera"),
            Writable("rational"),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        key("FocalLengthIn35mmFilm", "FocalLengthIn35mmFormat", &[
            Group2("Camera"),
            Writable("integer"),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        key("FocalPlaneResolutionUnit", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(1, "None"), (2, "inches"), (3, "cm"), (4, "mm"), (5, "um")]),
        ]),
        key("FocalPlaneXResolution", "", &[Group2("Camera"), Writable("rational")]),
        key("FocalPlaneYResolution", "", &[Group2("Camera"), Writable("rational")]),
        key("GPSAltitude", "", &[
            Group2("Location"),
            Writable("rational"),
            ValueConvInv(|v, _| re!(r"(\d+(?:\.\d*)?|\.\d+)").find(v, 1)),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        key("GPSAltitudeRef", "", &[
            Group2("Location"),
            Writable("integer"),
            PrintLookup(&Lookup {
                numbers: &[(0, "Above Sea Level"), (1, "Below Sea Level")],
                other: Some(gps::altitude_ref),
                ..Lookup::EMPTY
            }),
        ]),
        key("GPSAreaInformation", "", &[Group2("Location")]),
        key("GPSDOP", "", &[Group2("Location"), Writable("rational")]),
        key("GPSDestBearing", "", &[Group2("Location"), Writable("rational")]),
        key("GPSDestBearingRef", "", &[
            Group2("Location"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        key("GPSDestDistance", "", &[Group2("Location"), Writable("rational")]),
        key("GPSDestDistanceRef", "", &[
            Group2("Location"),
            PrintText(&[("K", "Kilometers"), ("M", "Miles"), ("N", "Nautical Miles")]),
        ]),
        key("GPSDestLatitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Xmp, Some("N"))),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("GPSDestLongitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Xmp, Some("E"))),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("GPSDifferential", "", &[
            Group2("Location"),
            Writable("integer"),
            PrintMap(&[(0, "No Correction"), (1, "Differential Corrected")]),
        ]),
        key("GPSHPositioningError", "", &[
            Description("GPS Horizontal Positioning Error"),
            Group2("Location"),
            Writable("rational"),
            PrintConv(|v, _| cat![v, " m"]),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        key("GPSImgDirection", "", &[Group2("Location"), Writable("rational")]),
        key("GPSImgDirectionRef", "", &[
            Group2("Location"),
            PrintText(&[("M", "Magnetic North"), ("T", "True North")]),
        ]),
        key("GPSLatitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Xmp, Some("N"))),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("N"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lat))),
        ]),
        key("GPSLongitude", "", &[
            Group2("Location"),
            ValueConv(|v, _| to_degrees(&v.to_str(), true, None)),
            ValueConvInv(|v, cx| to_dms(cx, v, DmsFormat::Xmp, Some("E"))),
            PrintConv(|v, cx| to_dms(cx, v, DmsFormat::CoordFormat, Some("E"))),
            PrintConvInv(|v, _| to_degrees(&v.to_str(), true, Some(Coord::Lon))),
        ]),
        key("GPSMapDatum", "", &[Group2("Location")]),
        key("GPSMeasureMode", "", &[
            Group2("Location"),
            Writable("integer"),
            PrintMap(&[(2, "2-Dimensional Measurement"), (3, "3-Dimensional Measurement")]),
        ]),
        key("GPSProcessingMethod", "", &[Group2("Location")]),
        key("GPSSatellites", "", &[Group2("Location")]),
        key("GPSSpeed", "", &[Group2("Location"), Writable("rational")]),
        key("GPSSpeedRef", "", &[Group2("Location"), PrintText(&[("K", "km/h"), ("M", "mph"), ("N", "knots")])]),
        key("GPSStatus", "", &[
            Group2("Location"),
            PrintText(&[("A", "Measurement Active"), ("V", "Measurement Void")]),
        ]),
        key("GPSTimeStamp", "GPSDateTime", &[
            Description("GPS Date/Time"),
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("GPSTrack", "", &[Group2("Location"), Writable("rational")]),
        key("GPSTrackRef", "", &[Group2("Location"), PrintText(&[("M", "Magnetic North"), ("T", "True North")])]),
        key("GPSVersionID", "", &[Group2("Location")]),
        key("GainControl", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[
                (0, "None"),
                (1, "Low gain up"),
                (2, "High gain up"),
                (3, "Low gain down"),
                (4, "High gain down"),
            ]),
        ]),
        key("ISOSpeedRatings", "ISO", &[List("Seq"), Writable("integer"), AutoSplit]),
        key("ImageUniqueID", "", &[Avoid]),
        key("LightSource", "", &[Group2("Camera"), PrintMap(exif::LIGHT_SOURCE)]),
        key("MakerNote", "", &[]),
        key("MaxApertureValue", "", &[
            Group2("Camera"),
            Writable("rational"),
            ValueConv(|v, _| pow(sqrt(2), v)),
            ValueConvInv(|v, _| if v > 0 { 2 * ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        key("MeteringMode", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[
                (1, "Average"),
                (2, "Center-weighted average"),
                (3, "Spot"),
                (4, "Multi-spot"),
                (5, "Multi-segment"),
                (6, "Partial"),
                (255, "Other"),
            ]),
        ]),
        key("NativeDigest", "", &[]),
        key("OECF", "Opto-ElectricConvFactor", &[Group2("Camera"), Struct(&OECF_STRUCT), FlatName("OECF")]),
        key("PixelXDimension", "ExifImageWidth", &[Writable("integer")]),
        key("PixelYDimension", "ExifImageHeight", &[Writable("integer")]),
        key("RelatedSoundFile", "", &[]),
        key("Saturation", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(0, "Normal"), (1, "Low"), (2, "High")]),
            PrintConvInv(|v, _| convert_parameter(v)),
        ]),
        key("SceneCaptureType", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(0, "Standard"), (1, "Landscape"), (2, "Portrait"), (3, "Night")]),
        ]),
        key("SceneType", "", &[Writable("integer"), PrintMap(&[(1, "Directly photographed")])]),
        key("SensingMethod", "", &[
            Group2("Camera"),
            Writable("integer"),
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
        key("Sharpness", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(0, "Normal"), (1, "Soft"), (2, "Hard")]),
            PrintConvInv(|v, _| convert_parameter(v)),
        ]),
        key("ShutterSpeedValue", "", &[
            Writable("rational"),
            ValueConv(|v, _| if abs(v) < 100 { 1 / pow(2, v) } else { 0.into() }),
            ValueConvInv(|v, _| if v > 0 { -ln(v) / LN_2 } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| convert_fraction(v)),
        ]),
        key("SpatialFrequencyResponse", "", &[Group2("Camera"), Struct(&OECF_STRUCT)]),
        key("SpectralSensitivity", "", &[Group2("Camera")]),
        key("SubjectArea", "", &[List("Seq"), Writable("integer"), AutoSplit]),
        key("SubjectDistance", "", &[
            Group2("Camera"),
            Writable("rational"),
            PrintConv(|v, _| if re!("^(inf|undef)$").is_match(v) { v.clone() } else { cat![v, " m"] }),
            PrintConvInv(|v, _| re!(r"\s*m$").replace(v, "")),
        ]),
        key("SubjectDistanceRange", "", &[
            Group2("Camera"),
            Writable("integer"),
            PrintMap(&[(0, "Unknown"), (1, "Macro"), (2, "Close"), (3, "Distant")]),
        ]),
        key("SubjectLocation", "", &[List("Seq"), Writable("integer"), AutoSplit]),
        key("UserComment", "", &[Writable("lang-alt")]),
        key("WhiteBalance", "", &[Group2("Camera"), Writable("integer"), PrintMap(&[(0, "Auto"), (1, "Manual")])]),
    ],
    ..TableDef::new("XMP::exif")
};

pub static COMP_IMAGE_EXP_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exifEX"),
    tags: &[
        key("MaxExposureTimesOfAll", "", &[Writable("rational"), FlatName("MaxExposureAll")]),
        key("MaxExposureTimesOfUsed", "", &[Writable("rational"), FlatName("MaxExposureUsed")]),
        key("MinExposureTimesOfAll", "", &[Writable("rational"), FlatName("MinExposureAll")]),
        key("MinExposureTimesOfUsed", "", &[Writable("rational"), FlatName("MinExposureUsed")]),
        key("NumberOfImagesInSequences", "", &[Writable("integer"), FlatName("ImagesPerSequence")]),
        key("NumberOfSequences", "", &[Writable("integer"), FlatName("NumSequences")]),
        key("SumOfExposureTimesOfAll", "", &[Writable("rational"), FlatName("SumExposureAll")]),
        key("SumOfExposureTimesOfUsed", "", &[Writable("rational"), FlatName("SumExposureUsed")]),
        key("TotalExposurePeriod", "", &[Writable("rational")]),
        key("Values", "", &[List("Seq"), Writable("rational")]),
    ],
    ..TableDef::new("CompImageExp")
};

pub static DEVELOPMENT_TYPE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exifEX"),
    tags: &[
        key("DevelopmentCharacteristic", "", &[
            Writable("integer"),
            PrintMap(&[(1, "Accurate Reproduction"), (2, "Small Differences"), (4, "Extreme Differences")]),
        ]),
        key("FactoryDefault", "", &[
            Writable("integer"),
            PrintMap(&[(1, "Factory Default Settings"), (2, "Not Default Settings"), (4, "Unknown Settings")]),
        ]),
    ],
    ..TableDef::new("DevelopmentType")
};

pub static LEARNING_OPT_OUT_IN_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("exifEX"),
    tags: &[key("NumberOfSets", "", &[Writable("integer")]), key("Values", "", &[List("Seq"), Writable("integer")])],
    ..TableDef::new("LearningOptOutIn")
};

/// Exif extended properties (exifEX.
pub static EXIF_EX: TableDef = TableDef {
    groups: ["", "XMP-exifEX", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("exifEX"),
    lang_info: Some(get_lang_info),
    writable: "string",
    priority: Some(0),
    tags: &[
        key("Acceleration", "", &[Writable("rational")]),
        key("BodySerialNumber", "SerialNumber", &[Group2("Camera")]),
        key("CameraElevationAngle", "", &[Writable("rational")]),
        key("CameraFirmware", "", &[Group2("Camera")]),
        key("CameraOwnerName", "OwnerName", &[]),
        key("ChromaticAberrationCorrection", "ChromaticAberrationCorrection", &[
            Writable("integer"),
            PrintMap(&[(0, "No"), (1, "Yes")]),
        ]),
        key("CompositeImage", "", &[
            Writable("integer"),
            PrintMap(&[
                (0, "Unknown"),
                (1, "Not a Composite Image"),
                (2, "General Composite Image"),
                (3, "Composite Image Captured While Shooting"),
            ]),
        ]),
        key("CompositeImageCount", "", &[List("Seq"), Writable("integer")]),
        key("CompositeImageExposureTimes", "", &[Struct(&COMP_IMAGE_EXP_STRUCT), FlatName("CompImage")]),
        key("DevelopmentType", "", &[Struct(&DEVELOPMENT_TYPE_STRUCT)]),
        key("DevelopmentTypeDescription", "", &[]),
        key("DevelopmentTypeDevelopmentCharacteristic", "DevelopmentTypeCharacteristic", &[Flat]),
        key("DistortionCorrection", "", &[Writable("integer"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("GPSAltitudeRef", "", &[
            Group2("Location"),
            Avoid,
            Writable("integer"),
            PrintLookup(&Lookup {
                numbers: &[
                    (0, "Above Sea Level"),
                    (1, "Below Sea Level"),
                    (2, "Positive Sea Level (sea-level ref)"),
                    (3, "Negative Sea Level (sea-level ref)"),
                ],
                other: Some(gps::altitude_ref),
                ..Lookup::EMPTY
            }),
        ]),
        key("Gamma", "", &[Writable("rational")]),
        key("Humidity", "", &[Writable("rational")]),
        key("ISOSpeed", "", &[Writable("integer")]),
        key("ISOSpeedLatitudeyyy", "", &[Description("ISO Speed Latitude yyy"), Writable("integer")]),
        key("ISOSpeedLatitudezzz", "", &[Description("ISO Speed Latitude zzz"), Writable("integer")]),
        key("ImageEditingSoftware", "", &[]),
        key("ImageEditor", "", &[]),
        key("ImageTitle", "", &[]),
        key("ImageUniqueID", "", &[]),
        key("InteroperabilityIndex", "InteropIndex", &[
            Description("Interoperability Index"),
            PrintText(&[
                ("R03", "R03 - DCF option file (Adobe RGB)"),
                ("R98", "R98 - DCF basic file (sRGB)"),
                ("THM", "THM - DCF thumbnail file"),
            ]),
        ]),
        key("LearningOptOutIn", "", &[Struct(&LEARNING_OPT_OUT_IN_STRUCT)]),
        key("LensMake", "", &[Group2("Camera")]),
        key("LensModel", "", &[Group2("Camera")]),
        key("LensSerialNumber", "", &[Group2("Camera")]),
        key("LensSpecification", "LensInfo", &[
            Group2("Camera"),
            List("Seq"),
            Writable("rational"),
            RawJoin,
            ValueConv(|v, _| convert_rational_list(&v.to_str()).into()),
            ValueConvInv(|v, _| lens_info_inv(v).map_or_else(|| v.clone(), Value::from)),
            PrintConv(|v, _| print_lens_info(v)),
            PrintConvInv(|v, _| convert_lens_info(v)),
        ]),
        key("LightSource", "", &[Group2("Camera"), Avoid, PrintMap(exif::LIGHT_SOURCE)]),
        key("MetadataEditingSoftware", "", &[]),
        key("NoiseReduction", "", &[
            Writable("integer"),
            PrintMap(&[(0, "No"), (1, "Low"), (2, "Normal"), (3, "High")]),
        ]),
        key("Photographer", "", &[Group2("Author")]),
        key("PhotographicSensitivity", "", &[Writable("integer")]),
        key("Pressure", "", &[Writable("rational")]),
        key("RAWDevelopingSoftware", "", &[]),
        key("RecommendedExposureIndex", "", &[Writable("integer")]),
        key("SensitivityType", "", &[
            Writable("integer"),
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
        key("ShadingCorrection", "", &[Writable("integer"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("StandardOutputSensitivity", "", &[Writable("integer")]),
        key("Temperature", "AmbientTemperature", &[Writable("rational")]),
        key("WaterDepth", "", &[Writable("rational")]),
    ],
    ..TableDef::new("XMP::exifEX")
};

pub static EXTENSIS: TableDef = TableDef {
    groups: ["", "XMP-extensis", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("extensis"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Approved", "", &[Writable("boolean")]),
        key("ApprovedBy", "", &[]),
        key("ClientName", "", &[]),
        key("JobName", "", &[]),
        key("JobStatus", "", &[]),
        key("RoutedTo", "", &[]),
        key("RoutingNotes", "", &[]),
        key("WorkToDo", "", &[]),
    ],
    ..TableDef::new("XMP::extensis")
};

pub static FPV: TableDef = TableDef {
    groups: ["", "XMP-fpv", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("fpv"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("RichTextComment", "", &[])],
    ..TableDef::new("XMP::fpv")
};

pub static HDR: TableDef = TableDef {
    groups: ["", "XMP-hdr", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("hdr_metadata"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP HDR Metadata"))],
    tags: &[
        key("ccv_avg_luminance_nits", "CCVAvgLuminanceNits", &[Writable("real")]),
        key("ccv_max_luminance_nits", "CCVMaxLuminanceNits", &[Writable("real")]),
        key("ccv_min_luminance_nits", "CCVMinLuminanceNits", &[Writable("real")]),
        key("ccv_primaries_xy", "CCVPrimariesXY", &[]),
        key("ccv_white_xy", "CCVWhiteXY", &[]),
        key("scene_referred", "SceneReferred", &[Writable("boolean")]),
    ],
    ..TableDef::new("XMP::hdr")
};

pub static HDRGM: TableDef = TableDef {
    groups: ["", "XMP-hdrgm", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("hdrgm"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP HDR Gain Map Metadata"))],
    tags: &[
        key("BaseRenditionIsHDR", "", &[Writable("boolean")]),
        key("GainMapMax", "", &[List("Seq"), Writable("real")]),
        key("GainMapMin", "", &[List("Seq"), Writable("real")]),
        key("Gamma", "", &[Avoid, List("Seq"), Writable("real")]),
        key("HDRCapacityMax", "", &[Writable("real")]),
        key("HDRCapacityMin", "", &[Writable("real")]),
        key("OffsetHDR", "", &[List("Seq"), Writable("real")]),
        key("OffsetSDR", "", &[List("Seq"), Writable("real")]),
        key("Version", "", &[Avoid]),
    ],
    ..TableDef::new("XMP::hdrgm")
};

pub static ICS: TableDef = TableDef {
    groups: ["XMP", "XMP-ics", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("ics"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("AppVersion", "", &[Avoid]),
        key("ImageRef", "", &[]),
        key("SubVersions", "", &[List("Bag"), Struct(&xmp2::SUB_VERSION_STRUCT)]),
        key("SubVersionsFileName", "SubVersionFileName", &[Flat]),
        key("SubVersionsVersRef", "SubVersionReference", &[Flat]),
        key("TagStructure", "", &[List("Bag"), Struct(&xmp2::TAG_STRUCT)]),
        key("TagStructureLabelName", "LabelName1", &[Flat]),
        key("TagStructureParentReference", "ParentReference1", &[Flat]),
        key("TagStructureReference", "Reference1", &[Flat]),
        key("TagStructureSubLabels", "SubLabels1", &[Flat]),
        key("TagStructureSubLabelsLabelName", "LabelName2", &[Flat]),
        key("TagStructureSubLabelsParentReference", "ParentReference2", &[Flat]),
        key("TagStructureSubLabelsReference", "Reference2", &[Flat]),
        key("TagStructureSubLabelsSubLabels", "SubLabels2", &[Flat]),
        key("TagStructureSubLabelsSubLabelsLabelName", "LabelName3", &[Flat]),
        key("TagStructureSubLabelsSubLabelsParentReference", "ParentReference3", &[Flat]),
        key("TagStructureSubLabelsSubLabelsReference", "Reference3", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabels", "SubLabels3", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsLabelName", "LabelName4", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsParentReference", "ParentReference4", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsReference", "Reference4", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabels", "SubLabels4", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsLabelName", "LabelName5", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsParentReference", "ParentReference5", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsReference", "Reference5", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsSubLabels", "SubLabels5", &[Flat, NoSubStruct]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsSubLabelsLabelName", "LabelName6", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsSubLabelsParentReference", "ParentReference6", &[Flat]),
        key("TagStructureSubLabelsSubLabelsSubLabelsSubLabelsSubLabelsReference", "Reference6", &[Flat]),
        key("TimeStamp", "", &[
            Group2("Time"),
            Avoid,
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("XMP::ics")
};

pub static CONTACT_INFO_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpCore"),
    tags: &[
        key("CiAdrCity", "", &[]),
        key("CiAdrCtry", "", &[]),
        key("CiAdrExtadr", "", &[]),
        key("CiAdrPcode", "", &[]),
        key("CiAdrRegion", "", &[]),
        key("CiEmailWork", "", &[]),
        key("CiTelWork", "", &[]),
        key("CiUrlWork", "", &[]),
    ],
    ..TableDef::new("ContactInfo")
};

/// IPTC Core namespace properties (Iptc4xmpCore)
pub static IPTC_CORE: TableDef = TableDef {
    groups: ["", "XMP-iptcCore", "Author"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("Iptc4xmpCore"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP IPTC Core"))],
    tags: &[
        key("AltTextAccessibility", "", &[Group2("Other"), Writable("lang-alt")]),
        key("CountryCode", "", &[Group2("Location")]),
        key("CreatorContactInfo", "", &[Struct(&CONTACT_INFO_STRUCT)]),
        key("CreatorContactInfoCiAdrCity", "CreatorCity", &[Flat]),
        key("CreatorContactInfoCiAdrCtry", "CreatorCountry", &[Flat]),
        key("CreatorContactInfoCiAdrExtadr", "CreatorAddress", &[Flat]),
        key("CreatorContactInfoCiAdrPcode", "CreatorPostalCode", &[Flat]),
        key("CreatorContactInfoCiAdrRegion", "CreatorRegion", &[Flat]),
        key("CreatorContactInfoCiEmailWork", "CreatorWorkEmail", &[Flat]),
        key("CreatorContactInfoCiTelWork", "CreatorWorkTelephone", &[Flat]),
        key("CreatorContactInfoCiUrlWork", "CreatorWorkURL", &[Flat]),
        key("ExtDescrAccessibility", "", &[Group2("Other"), Writable("lang-alt")]),
        key("IntellectualGenre", "", &[Group2("Other")]),
        key("Location", "", &[Group2("Location")]),
        key("Scene", "", &[Group2("Other"), List("Bag")]),
        key("SubjectCode", "", &[Group2("Other"), List("Bag")]),
    ],
    ..TableDef::new("XMP::iptcCore")
};

pub static ARTWORK_OR_OBJECT_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("AOCircaDateCreated", "", &[Group2("Time"), Protected(1)]),
        key("AOContentDescription", "", &[Writable("lang-alt")]),
        key("AOContributionDescription", "", &[Writable("lang-alt")]),
        key("AOCopyrightNotice", "", &[]),
        key("AOCreator", "", &[List("Seq")]),
        key("AOCreatorId", "", &[List("Seq")]),
        key("AOCurrentCopyrightOwnerId", "", &[]),
        key("AOCurrentCopyrightOwnerName", "", &[]),
        key("AOCurrentLicensorId", "", &[]),
        key("AOCurrentLicensorName", "", &[]),
        key("AODateCreated", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("AOPhysicalDescription", "", &[Writable("lang-alt")]),
        key("AOSource", "", &[]),
        key("AOSourceInvNo", "", &[]),
        key("AOSourceInvURL", "", &[]),
        key("AOStylePeriod", "", &[List("Bag")]),
        key("AOTitle", "", &[Writable("lang-alt")]),
    ],
    ..TableDef::new("ArtworkOrObjectDetails")
};

pub static EERE_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("EncRightsExpr", "", &[]), key("RightsExprEncType", "", &[]), key("RightsExprLangId", "", &[])],
    ..TableDef::new("EEREDetails")
};

pub static LERE_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("LinkedRightsExpr", "", &[]), key("RightsExprEncType", "", &[]), key("RightsExprLangId", "", &[])],
    ..TableDef::new("LEREDetails")
};

pub static PERSON_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("PersonCharacteristic", "", &[List("Bag"), Struct(&xmp2::CV_TERM_DETAILS_STRUCT)]),
        key("PersonDescription", "", &[Writable("lang-alt")]),
        key("PersonId", "", &[List("Bag")]),
        key("PersonName", "", &[Writable("lang-alt")]),
    ],
    ..TableDef::new("PersonDetails")
};

pub static PRODUCT_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("ProductDescription", "", &[Writable("lang-alt")]),
        key("ProductGTIN", "", &[]),
        key("ProductId", "", &[]),
        key("ProductName", "", &[Writable("lang-alt")]),
    ],
    ..TableDef::new("ProductDetails")
};

pub static DEVICE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[
        key("AttLensDescription", "", &[]),
        key("Manufacturer", "", &[]),
        key("ModelName", "", &[]),
        key("OwnersDeviceId", "", &[]),
        key("SerialNumber", "", &[]),
    ],
    ..TableDef::new("Device")
};

pub static REGISTRY_ENTRY_DETAILS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    tags: &[key("RegEntryRole", "", &[]), key("RegItemId", "", &[]), key("RegOrgId", "", &[])],
    ..TableDef::new("RegistryEntryDetails")
};

pub static IPTC_EXT: TableDef = TableDef {
    groups: ["", "XMP-iptcExt", "Author"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("Iptc4xmpExt"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP IPTC Extension"))],
    tags: &[
        key("AIPromptInformation", "", &[]),
        key("AIPromptWriterName", "", &[]),
        key("AISystemUsed", "", &[]),
        key("AISystemVersionUsed", "", &[]),
        key("AboutCvTerm", "", &[List("Bag"), Struct(&xmp2::CV_TERM_DETAILS_STRUCT)]),
        key("AboutCvTermCvId", "AboutCvTermCvId", &[Flat]),
        key("AboutCvTermCvTermId", "AboutCvTermId", &[Flat]),
        key("AboutCvTermCvTermName", "AboutCvTermName", &[Flat]),
        key("AboutCvTermCvTermRefinedAbout", "AboutCvTermRefinedAbout", &[Flat]),
        key("AddlModelInfo", "AdditionalModelInformation", &[]),
        key("ArtworkOrObject", "", &[List("Bag"), Struct(&ARTWORK_OR_OBJECT_DETAILS_STRUCT)]),
        key("ArtworkOrObjectAOCircaDateCreated", "ArtworkCircaDateCreated", &[Flat]),
        key("ArtworkOrObjectAOContentDescription", "ArtworkContentDescription", &[Flat]),
        key("ArtworkOrObjectAOContributionDescription", "ArtworkContributionDescription", &[Flat]),
        key("ArtworkOrObjectAOCopyrightNotice", "ArtworkCopyrightNotice", &[Flat]),
        key("ArtworkOrObjectAOCreator", "ArtworkCreator", &[Flat]),
        key("ArtworkOrObjectAOCreatorId", "ArtworkCreatorID", &[Flat]),
        key("ArtworkOrObjectAOCurrentCopyrightOwnerId", "ArtworkCopyrightOwnerID", &[Flat]),
        key("ArtworkOrObjectAOCurrentCopyrightOwnerName", "ArtworkCopyrightOwnerName", &[Flat]),
        key("ArtworkOrObjectAOCurrentLicensorId", "ArtworkLicensorID", &[Flat]),
        key("ArtworkOrObjectAOCurrentLicensorName", "ArtworkLicensorName", &[Flat]),
        key("ArtworkOrObjectAODateCreated", "ArtworkDateCreated", &[Flat]),
        key("ArtworkOrObjectAOPhysicalDescription", "ArtworkPhysicalDescription", &[Flat]),
        key("ArtworkOrObjectAOSource", "ArtworkSource", &[Flat]),
        key("ArtworkOrObjectAOSourceInvNo", "ArtworkSourceInventoryNo", &[Flat]),
        key("ArtworkOrObjectAOSourceInvURL", "ArtworkSourceInvURL", &[Flat]),
        key("ArtworkOrObjectAOStylePeriod", "ArtworkStylePeriod", &[Flat]),
        key("ArtworkOrObjectAOTitle", "ArtworkTitle", &[Flat]),
        key("CVterm", "ControlledVocabularyTerm", &[List("Bag")]),
        key("CircaDateCreated", "", &[Group2("Time")]),
        key("ContainerFormat", "", &[Group2("Video"), Struct(&xmp2::ENTITY_STRUCT)]),
        key("Contributor", "", &[List("Bag"), Struct(&xmp2::ENTITY_WITH_ROLE_STRUCT)]),
        key("CopyrightYear", "", &[Group2("Time"), Writable("integer")]),
        key("Creator", "", &[List("Bag"), Struct(&xmp2::ENTITY_WITH_ROLE_STRUCT)]),
        key("DataOnScreen", "", &[Group2("Video"), List("Bag"), Struct(&xmp2::TEXT_REGION_STRUCT)]),
        key("DigImageGUID", "DigitalImageGUID", &[Group2("Image")]),
        key("DigitalSourceType", "DigitalSourceType", &[Group2("Image")]),
        key("DigitalSourcefileType", "DigitalSourceFileType", &[Group2("Image")]),
        key("Dopesheet", "", &[Group2("Video"), Writable("lang-alt")]),
        key("DopesheetLink", "", &[Group2("Video"), List("Bag"), Struct(&xmp2::QUALIFIED_LINK_STRUCT)]),
        key("EmbdEncRightsExpr", "", &[List("Bag"), Struct(&EERE_DETAILS_STRUCT)]),
        key("EmbdEncRightsExprEncRightsExpr", "EmbeddedEncodedRightsExpr", &[Flat]),
        key("EmbdEncRightsExprRightsExprEncType", "EmbeddedEncodedRightsExprType", &[Flat]),
        key("EmbdEncRightsExprRightsExprLangId", "EmbeddedEncodedRightsExprLangID", &[Flat]),
        key("Episode", "", &[Group2("Video"), Struct(&xmp2::EPISODE_STRUCT)]),
        key("Event", "", &[Writable("lang-alt")]),
        key("EventExt", "ShownEvent", &[Group2("Video"), List("Bag"), Struct(&xmp2::ENTITY_STRUCT)]),
        key("EventId", "EventID", &[List("Bag")]),
        key("ExternalMetadataLink", "", &[Group2("Other"), List("Bag")]),
        key("FeedIdentifier", "", &[Group2("Video")]),
        key("Genre", "", &[Group2("Image"), List("Bag"), Struct(&xmp2::CV_TERM_DETAILS_STRUCT)]),
        key("Headline", "", &[Group2("Video"), Avoid, Writable("lang-alt")]),
        key("ImageRegion", "", &[Group2("Image"), List("Bag"), Struct(&xmp2::IMAGE_REGION_STRUCT)]),
        key("IptcLastEdited", "IPTCLastEdited", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("LinkedEncRightsExpr", "", &[List("Bag"), Struct(&LERE_DETAILS_STRUCT)]),
        key("LinkedEncRightsExprLinkedRightsExpr", "LinkedEncodedRightsExpr", &[Flat]),
        key("LinkedEncRightsExprRightsExprEncType", "LinkedEncodedRightsExprType", &[Flat]),
        key("LinkedEncRightsExprRightsExprLangId", "LinkedEncodedRightsExprLangID", &[Flat]),
        key("LocationCreated", "", &[Group2("Location"), List("Bag"), Struct(&xmp2::LOCATION_DETAILS_STRUCT)]),
        key("LocationShown", "", &[Group2("Location"), List("Bag"), Struct(&xmp2::LOCATION_DETAILS_STRUCT)]),
        key("MaxAvailHeight", "", &[Group2("Image"), Writable("integer")]),
        key("MaxAvailWidth", "", &[Group2("Image"), Writable("integer")]),
        key("ModelAge", "", &[List("Bag"), Writable("integer")]),
        key("OrganisationInImageCode", "", &[List("Bag")]),
        key("OrganisationInImageName", "", &[List("Bag")]),
        key("PersonHeard", "", &[Group2("Audio"), List("Bag"), Struct(&xmp2::ENTITY_STRUCT)]),
        key("PersonInImage", "", &[List("Bag")]),
        key("PersonInImageWDetails", "", &[List("Bag"), Struct(&PERSON_DETAILS_STRUCT)]),
        key("PersonInImageWDetailsPersonCharacteristic", "PersonInImageCharacteristic", &[Flat]),
        key("PersonInImageWDetailsPersonCharacteristicCvId", "PersonInImageCvTermCvId", &[Flat]),
        key("PersonInImageWDetailsPersonCharacteristicCvTermId", "PersonInImageCvTermId", &[Flat]),
        key("PersonInImageWDetailsPersonCharacteristicCvTermName", "PersonInImageCvTermName", &[Flat]),
        key(
            "PersonInImageWDetailsPersonCharacteristicCvTermRefinedAbout",
            "PersonInImageCvTermRefinedAbout",
            &[Flat],
        ),
        key("PersonInImageWDetailsPersonDescription", "PersonInImageDescription", &[Flat]),
        key("PersonInImageWDetailsPersonId", "PersonInImageId", &[Flat]),
        key("PersonInImageWDetailsPersonName", "PersonInImageName", &[Flat]),
        key("PlanningRef", "", &[List("Bag"), Struct(&xmp2::ENTITY_WITH_ROLE_STRUCT)]),
        key("ProductInImage", "", &[List("Bag"), Struct(&PRODUCT_DETAILS_STRUCT)]),
        key("ProductInImageProductDescription", "ProductInImageDescription", &[Flat]),
        key("ProductInImageProductGTIN", "ProductInImageGTIN", &[Flat]),
        key("ProductInImageProductName", "ProductInImageName", &[Flat]),
        key("PublicationEvent", "", &[Group2("Video"), List("Bag"), Struct(&xmp2::PUBLICATION_EVENT_STRUCT)]),
        key("Rating", "", &[Group2("Other"), List("Bag"), Struct(&xmp2::RATING_STRUCT)]),
        key("RecDevice", "", &[Group2("Device"), Struct(&DEVICE_STRUCT)]),
        key("RegistryId", "RegistryID", &[List("Bag"), Struct(&REGISTRY_ENTRY_DETAILS_STRUCT)]),
        key("RegistryIdRegEntryRole", "RegistryEntryRole", &[Flat]),
        key("RegistryIdRegItemId", "RegistryItemID", &[Flat]),
        key("RegistryIdRegOrgId", "RegistryOrganisationID", &[Flat]),
        key("ReleaseReady", "", &[Group2("Other"), Writable("boolean")]),
        key("Season", "", &[Group2("Video"), Struct(&xmp2::EPISODE_STRUCT)]),
        key("Series", "", &[Group2("Video"), Struct(&xmp2::SERIES_STRUCT)]),
        key("SnapshotLink", "Snapshot", &[Group2("Image"), List("Bag"), Struct(&xmp2::LINKED_IMAGE_STRUCT)]),
        key("StorylineIdentifier", "", &[Group2("Video"), List("Bag")]),
        key("StreamReady", "", &[
            Group2("Video"),
            PrintText(&[("false", "False"), ("true", "True"), ("unknown", "Unknown")]),
        ]),
        key("StylePeriod", "", &[Group2("Video")]),
        key("SupplyChainSource", "", &[Group2("Other"), List("Bag"), Struct(&xmp2::ENTITY_STRUCT)]),
        key("TemporalCoverage", "", &[Group2("Video"), Struct(&xmp2::TEMPORAL_COVERAGE_STRUCT)]),
        key("Transcript", "", &[Group2("Video"), Writable("lang-alt")]),
        key("TranscriptLink", "", &[Group2("Video"), List("Bag"), Struct(&xmp2::QUALIFIED_LINK_STRUCT)]),
        key("VideoShotType", "", &[Group2("Video"), List("Bag"), Struct(&xmp2::ENTITY_STRUCT)]),
        key("VisualColour", "VisualColor", &[
            Group2("Video"),
            PrintText(&[("bw-monochrome", "Monochrome"), ("colour", "Color")]),
        ]),
        key("WorkflowTag", "", &[Group2("Video"), Struct(&xmp2::CV_TERM_DETAILS_STRUCT)]),
        key("audioBitRate", "AudioBitrate", &[Group2("Audio"), Writable("integer")]),
        key("audioBitRateMode", "AudioBitrateMode", &[
            Group2("Audio"),
            PrintText(&[("fixed", "Fixed"), ("variable", "Variable")]),
        ]),
        key("audioBitsPerSample", "", &[Group2("Audio"), Writable("integer")]),
        key("audioChannelCount", "", &[Group2("Audio"), Writable("integer")]),
        key("metadataAuthority", "", &[Struct(&xmp2::ENTITY_STRUCT)]),
        key("metadataLastEdited", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("metadataLastEditor", "", &[Struct(&xmp2::ENTITY_STRUCT)]),
        key("parentId", "ParentID", &[]),
        key("videoBitRate", "VideoBitrate", &[Group2("Video"), Writable("integer")]),
        key("videoBitRateMode", "VideoBitrateMode", &[
            Group2("Video"),
            PrintText(&[("fixed", "Fixed"), ("variable", "Variable")]),
        ]),
        key("videoDisplayAspectRatio", "", &[Group2("Audio"), Writable("rational")]),
        key("videoEncodingProfile", "", &[Group2("Video")]),
        key("videoStreamsCount", "", &[Group2("Video"), Writable("integer")]),
    ],
    ..TableDef::new("XMP::iptcExt")
};

/// Table to add tags in other namespaces.
pub static OTHER: TableDef = TableDef {
    groups: ["", "", "Unknown"],
    lang_info: Some(get_lang_info),
    tags: &[],
    ..TableDef::new("XMP::other")
};

pub static OTHER_SVG: TableDef = TableDef {
    groups: ["SVG", "", "Unknown"],
    namespace: Namespace::Undefined,
    lang_info: Some(get_lang_info),
    tags: &[key("c2pa:manifest", "JUMBF", &[
        Group0("JUMBF"),
        SubDirectory(&SubDir { byte_order: "BigEndian", ..SubDir::of(&jpeg2000::MAIN) }),
        RawConv(|v, _| base64_data(v)),
    ])],
    ..TableDef::new("XMP::otherSVG")
};

pub static PANORAMA: TableDef = TableDef {
    groups: ["", "XMP-panorama", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("panorama"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Transformation", "", &[]),
        key("VirtualFocalLength", "", &[Writable("real")]),
        key("VirtualImageXCenter", "", &[Writable("real")]),
        key("VirtualImageYCenter", "", &[Writable("real")]),
    ],
    ..TableDef::new("XMP::panorama")
};

/// PDF namespace properties (pdf)
pub static PDF: TableDef = TableDef {
    groups: ["", "XMP-pdf", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("pdf"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP PDF"))],
    tags: &[
        key("Author", "", &[Group2("Author")]),
        key("Copyright", "", &[Group2("Author"), Avoid]),
        key("CreationDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Creator", "", &[Group2("Author"), Avoid]),
        key("Keywords", "", &[Priority(-1)]),
        key("Marked", "", &[Avoid, Writable("boolean")]),
        key("ModDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("PDFVersion", "", &[]),
        key("Producer", "", &[Group2("Author")]),
        key("Subject", "", &[Avoid]),
        key("Title", "", &[Avoid]),
        key("Trapped", "", &[
            ValueConv(|v, _| re!("^/").replace(v, "")),
            ValueConvInv(|v, _| cat!["/", v]),
            PrintText(&[("False", "False"), ("True", "True"), ("Unknown", "Unknown")]),
        ]),
    ],
    ..TableDef::new("XMP::pdf")
};

/// PDF extension namespace properties (pdfx)
pub static PDFX: TableDef = TableDef {
    groups: ["", "XMP-pdfx", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("pdfx"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("SourceModified", "SourceModified", &[
        Group2("Time"),
        Shift("Time"),
        ValueConv(|v, _| Value::from(convert_pdf_date(&v.to_str()))),
        ValueConvInv(|v, cx| write_pdf_value(cx, &v.to_str(), "date").tr("()", "", "d")),
        PrintConv(print_date),
        PrintConvInv(|v, cx| cx.inverse_date(v)),
    ])],
    ..TableDef::new("XMP::pdfx")
};

pub static VIGNETTE_MODEL_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stCamera"),
    tags: &[
        key("ImageXCenter", "", &[Writable("real")]),
        key("ImageYCenter", "", &[Writable("real")]),
        key("VignetteModelParam1", "", &[Writable("real")]),
        key("VignetteModelPiecewiseParam", "", &[List("Seq")]),
    ],
    ..TableDef::new("VignetteModel")
};

pub static PERSPECTIVE_MODEL_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stCamera"),
    tags: &[
        key("ImageXCenter", "", &[Writable("real")]),
        key("ImageYCenter", "", &[Writable("real")]),
        key("RadialDistortParam1", "", &[Writable("real")]),
        key("RadialDistortParam2", "", &[Writable("real")]),
        key("RadialDistortParam3", "", &[Writable("real")]),
        key("ScaleFactor", "", &[Writable("real")]),
        key("Version", "", &[]),
        key("VignetteModel", "", &[Struct(&VIGNETTE_MODEL_STRUCT), NamespaceOf("crlcp")]),
    ],
    ..TableDef::new("PerspectiveModel")
};

pub static CAMERA_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stCamera"),
    tags: &[
        key("ApertureValue", "", &[Writable("real")]),
        key("Author", "", &[]),
        key("AutoScale", "", &[Writable("boolean")]),
        key("CameraPrettyName", "", &[]),
        key("CameraRawProfile", "", &[Writable("boolean")]),
        key("FocalLength", "", &[Writable("real")]),
        key("FocusDistance", "", &[Writable("real")]),
        key("Lens", "", &[]),
        key("LensPrettyName", "", &[]),
        key("Make", "", &[]),
        key("Model", "", &[]),
        key("PerspectiveModel", "", &[Struct(&PERSPECTIVE_MODEL_STRUCT), NamespaceOf("crlcp")]),
        key("ProfileName", "", &[]),
        key("SensorFormatFactor", "", &[Writable("real")]),
        key("UniqueCameraModel", "", &[]),
    ],
    ..TableDef::new("Camera")
};

pub static LAYER_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("photoshop"),
    tags: &[key("LayerName", "", &[]), key("LayerText", "", &[])],
    ..TableDef::new("Layer")
};

/// Photoshop namespace properties (photoshop)
pub static PHOTOSHOP: TableDef = TableDef {
    groups: ["", "XMP-photoshop", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("photoshop"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Photoshop"))],
    tags: &[
        key("AuthorsPosition", "", &[Group2("Author")]),
        key("CameraProfiles", "", &[List("Seq"), Struct(&CAMERA_STRUCT)]),
        key(
            "CameraProfilesPerspectiveModelVignetteModelVignetteModelParam1",
            "CameraProfilesPerspectiveModelVignetteModelParam1",
            &[Flat],
        ),
        key(
            "CameraProfilesPerspectiveModelVignetteModelVignetteModelPiecewiseParam",
            "CameraProfilesPerspectiveModelVignetteModelPiecewiseParam",
            &[Flat],
        ),
        key("CaptionWriter", "", &[Group2("Author")]),
        key("Category", "", &[]),
        key("City", "", &[Group2("Location")]),
        key("ColorMode", "", &[
            Writable("integer"),
            PrintMap(&[
                (0, "Bitmap"),
                (1, "Grayscale"),
                (2, "Indexed"),
                (3, "RGB"),
                (4, "CMYK"),
                (7, "Multichannel"),
                (8, "Duotone"),
                (9, "Lab"),
            ]),
        ]),
        key("Country", "", &[Group2("Location")]),
        key("Credit", "", &[Group2("Author")]),
        key("DateCreated", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("DocumentAncestors", "", &[List("Bag")]),
        key("EmbeddedXMPDigest", "", &[]),
        key("Headline", "", &[]),
        key("History", "", &[]),
        key("ICCProfile", "ICCProfileName", &[]),
        key("Instructions", "", &[]),
        key("LabelColor", "", &[]),
        key("LegacyIPTCDigest", "", &[]),
        key("SidecarForExtension", "", &[]),
        key("Source", "", &[Group2("Author")]),
        key("State", "", &[Group2("Location")]),
        key("SupplementalCategories", "", &[List("Bag")]),
        key("TextLayers", "", &[List("Seq"), Struct(&LAYER_STRUCT), FlatName("Text")]),
        key("TransmissionReference", "", &[]),
        key("Urgency", "", &[
            Writable("integer"),
            PrintMap(&[
                (0, "0 (reserved)"),
                (1, "1 (most urgent)"),
                (2, "2"),
                (3, "3"),
                (4, "4"),
                (5, "5 (normal urgency)"),
                (6, "6"),
                (7, "7"),
                (8, "8 (least urgent)"),
                (9, "9 (user-defined priority)"),
            ]),
        ]),
    ],
    ..TableDef::new("XMP::photoshop")
};

pub static PMI: TableDef = TableDef {
    groups: ["XMP", "XMP-pmi", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("pmi"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("color", "", &[PrintText(&[
            ("bw", "BW"),
            ("color", "Color"),
            ("duotone", "Duotone"),
            ("quadtone", "Quadtone"),
            ("sepia", "Sepia"),
            ("tritone", "Tritone"),
        ])]),
        key("contactInfo", "", &[]),
        key("displayName", "", &[]),
        key("distributorProductID", "", &[]),
        key("eventAlias", "", &[]),
        key("eventEnd", "", &[]),
        key("eventStart", "", &[]),
        key("eventSubtype", "", &[]),
        key("eventType", "", &[]),
        key("field", "", &[]),
        key("framing", "", &[]),
        key("location", "", &[]),
        key("make", "", &[]),
        key("manufacturer", "", &[]),
        key("model", "", &[]),
        key("modelYear", "", &[]),
        key("objectDescription", "", &[]),
        key("objectSubtype", "", &[]),
        key("objectType", "", &[]),
        key("orientation", "", &[PrintText(&[("horizontal", "Horizontal"), ("vertical", "Vertical")])]),
        key("positionDescriptor", "", &[]),
        key("productID", "", &[]),
        key("productIDType", "", &[]),
        key("season", "", &[PrintText(&[
            ("fall", "Fall"),
            ("spring", "Spring"),
            ("summer", "Summer"),
            ("winter", "Winter"),
        ])]),
        key("sequenceName", "", &[]),
        key("sequenceNumber", "", &[]),
        key("sequenceTotalNumber", "", &[]),
        key("setting", "", &[]),
        key("shootID", "", &[]),
        key("slideshowName", "", &[]),
        key("slideshowNumber", "", &[Writable("integer")]),
        key("slideshowTotalNumber", "", &[Writable("integer")]),
        key("viewpoint", "", &[]),
        key("visualTechnique", "", &[]),
    ],
    ..TableDef::new("XMP::pmi")
};

pub static PRISM_ALTERNATE_TITLE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[key("a-lang", "", &[]), key("a-platform", "", &[]), key("text", "", &[])],
    ..TableDef::new("prismAlternateTitle")
};

pub static PRISM_CHANNEL_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[
        key("a-lang", "", &[]),
        key("channel", "", &[]),
        key("subchannel1", "", &[]),
        key("subchannel2", "", &[]),
        key("subchannel3", "", &[]),
        key("subchannel4", "", &[]),
    ],
    ..TableDef::new("prismChannel")
};

pub static PRISM_HAS_CORRECTION_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[key("a-lang", "", &[]), key("a-platform", "", &[]), key("text", "", &[])],
    ..TableDef::new("prismHasCorrection")
};

pub static PRISM_KILL_DATE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[
        key("a-platform", "", &[]),
        key("date", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("prismKillDate")
};

pub static PRISM_OFF_SALE_DATE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[
        key("a-platform", "", &[]),
        key("date", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("prismOffSaleDate")
};

pub static PRISM_ON_SALE_DATE_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[
        key("a-platform", "", &[]),
        key("date", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
    ],
    ..TableDef::new("prismOnSaleDate")
};

pub static PRISM_ON_SALE_DAY_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[key("a-platform", "", &[]), key("day", "", &[])],
    ..TableDef::new("prismOnSaleDay")
};

pub static PRISM_URL_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("prism"),
    tags: &[key("a-platform", "", &[]), key("url", "", &[])],
    ..TableDef::new("prismUrl")
};

pub static PRISM: TableDef = TableDef {
    groups: ["XMP", "XMP-prism", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("prism"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("academicField", "", &[]),
        key("aggregateIssueNumber", "", &[Writable("integer")]),
        key("aggregationType", "", &[List("Bag")]),
        key("alternateTitle", "", &[List("Bag"), Struct(&PRISM_ALTERNATE_TITLE_STRUCT)]),
        key("blogTitle", "", &[]),
        key("blogURL", "", &[]),
        key("bookEdition", "", &[]),
        key("byteCount", "", &[Writable("integer")]),
        key("channel", "", &[List("Bag"), Struct(&PRISM_CHANNEL_STRUCT)]),
        key("complianceProfile", "", &[PrintText(&[("three", "Three")])]),
        key("contentType", "", &[]),
        key("copyrightYear", "", &[]),
        key("corporateEntity", "", &[List("Bag")]),
        key("coverDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("coverDisplayDate", "", &[]),
        key("creationDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("dateRecieved", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("device", "", &[]),
        key("distributor", "", &[]),
        key("doi", "DOI", &[Description("Digital Object Identifier")]),
        key("eIssn", "", &[]),
        key("edition", "", &[]),
        key("endingPage", "", &[]),
        key("event", "", &[List("Bag")]),
        key("genre", "", &[List("Bag")]),
        key("hasAlternative", "", &[List("Bag")]),
        key("hasCorrection", "", &[Struct(&PRISM_HAS_CORRECTION_STRUCT)]),
        key("hasTranslation", "", &[List("Bag")]),
        key("industry", "", &[List("Bag")]),
        key("isAlternativeOf", "", &[List("Bag")]),
        key("isCorrectionOf", "", &[List("Bag")]),
        key("isTranslationOf", "", &[]),
        key("isbn", "ISBN", &[List("Bag")]),
        key("issn", "ISSN", &[]),
        key("issueIdentifier", "", &[]),
        key("issueName", "", &[]),
        key("issueTeaser", "", &[]),
        key("issueType", "", &[]),
        key("keyword", "", &[List("Bag")]),
        key("killDate", "", &[Struct(&PRISM_KILL_DATE_STRUCT)]),
        key("link", "", &[List("Bag")]),
        key("location", "", &[List("Bag")]),
        key("modificationDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("nationalCatalogNumber", "", &[]),
        key("number", "", &[]),
        key("object", "", &[List("Bag")]),
        key("offSaleDate", "", &[List("Bag"), Struct(&PRISM_OFF_SALE_DATE_STRUCT)]),
        key("onSaleDate", "", &[List("Bag"), Struct(&PRISM_ON_SALE_DATE_STRUCT)]),
        key("onSaleDay", "", &[List("Bag"), Struct(&PRISM_ON_SALE_DAY_STRUCT)]),
        key("organization", "", &[List("Bag")]),
        key("originPlatform", "", &[
            List("Bag"),
            PrintText(&[
                ("broadcast", "Broadcast"),
                ("email", "E-Mail"),
                ("mobile", "Mobile"),
                ("other", "Other"),
                ("print", "Print"),
                ("recordableMedia", "Recordable Media"),
                ("web", "Web"),
            ]),
        ]),
        key("pageCount", "", &[Writable("integer")]),
        key("pageProgressionDirection", "", &[PrintText(&[("LTR", "Left to Right"), ("RTL", "Right to Left")])]),
        key("pageRange", "", &[List("Bag")]),
        key("person", "", &[]),
        key("platform", "", &[]),
        key("productCode", "", &[]),
        key("profession", "", &[]),
        key("publicationDate", "", &[List("Bag"), Struct(&xmp2::PRISM_PUBLICATION_DATE)]),
        key("publicationDisplayDate", "", &[List("Bag"), Struct(&xmp2::PRISM_PUBLICATION_DATE)]),
        key("publicationName", "", &[]),
        key("publishingFrequency", "", &[]),
        key("rating", "", &[]),
        key("samplePageRange", "", &[]),
        key("section", "", &[]),
        key("sellingAgency", "", &[]),
        key("seriesNumber", "", &[Writable("integer")]),
        key("seriesTitle", "", &[]),
        key("sport", "", &[]),
        key("startingPage", "", &[]),
        key("subsection1", "", &[]),
        key("subsection2", "", &[]),
        key("subsection3", "", &[]),
        key("subsection4", "", &[]),
        key("subtitle", "", &[]),
        key("supplementDisplayID", "", &[]),
        key("supplementStartingPage", "", &[]),
        key("supplementTitle", "", &[]),
        key("teaser", "", &[List("Bag")]),
        key("ticker", "", &[List("Bag")]),
        key("timePeriod", "", &[]),
        key("url", "URL", &[List("Bag"), Struct(&PRISM_URL_STRUCT)]),
        key("uspsNumber", "", &[]),
        key("versionIdentifier", "", &[]),
        key("volume", "", &[]),
        key("wordCount", "", &[Writable("integer")]),
    ],
    ..TableDef::new("XMP::prism")
};

pub static PRL: TableDef = TableDef {
    groups: ["XMP", "XMP-prl", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("prl"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("geography", "", &[List("Bag")]),
        key("industry", "", &[List("Bag")]),
        key("usage", "", &[List("Bag")]),
    ],
    ..TableDef::new("XMP::prl")
};

pub static PRM: TableDef = TableDef {
    groups: ["XMP", "XMP-prm", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("prm"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("cookingEquipment", "", &[]),
        key("cookingMethod", "", &[]),
        key("course", "", &[]),
        key("cuisine", "", &[]),
        key("dietaryNeeds", "", &[]),
        key("dishType", "", &[]),
        key("duration", "", &[]),
        key("ingredientExclusion", "", &[]),
        key("mainIngredient", "", &[]),
        key("meal", "", &[]),
        key("recipeEndingPage", "", &[]),
        key("recipePageRange", "", &[]),
        key("recipeSource", "", &[]),
        key("recipeStartingPage", "", &[]),
        key("recipeTitle", "", &[]),
        key("servingSize", "", &[]),
        key("skillLevel", "", &[]),
        key("specialOccasion", "", &[]),
        key("yield", "", &[]),
    ],
    ..TableDef::new("XMP::prm")
};

pub static PUR: TableDef = TableDef {
    groups: ["XMP", "XMP-pur", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("pur"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[
        key("adultContentWarning", "", &[List("Bag")]),
        key("agreement", "", &[List("Bag")]),
        key("copyright", "", &[Group2("Author"), Writable("lang-alt")]),
        key("creditLine", "", &[List("Bag")]),
        key("embargoDate", "", &[
            Group2("Time"),
            List("Bag"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("exclusivityEndDate", "", &[
            Group2("Time"),
            List("Bag"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("expirationDate", "", &[
            Group2("Time"),
            List("Bag"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("imageSizeRestriction", "", &[]),
        key("optionEndDate", "", &[
            Group2("Time"),
            List("Bag"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("permissions", "", &[List("Bag")]),
        key("restrictions", "", &[List("Bag")]),
        key("reuseProhibited", "", &[Writable("boolean")]),
        key("rightsAgent", "", &[]),
        key("rightsOwner", "", &[]),
    ],
    ..TableDef::new("XMP::pur")
};

/// Rdf attributes extracted.
pub static RDF: TableDef = TableDef {
    groups: ["", "XMP-rdf", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("rdf"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("about", "", &[Protected(1)])],
    ..TableDef::new("XMP::rdf")
};

pub static AREA_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stArea"),
    tags: &[
        key("d", "", &[Writable("real")]),
        key("h", "", &[Writable("real")]),
        key("unit", "", &[]),
        key("w", "", &[Writable("real")]),
        key("x", "", &[Writable("real")]),
        key("y", "", &[Writable("real")]),
    ],
    ..TableDef::new("Area")
};

pub static COLORANT_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpG"),
    tags: &[
        key("A", "", &[Writable("integer")]),
        key("B", "", &[Writable("integer")]),
        key("L", "", &[Writable("real")]),
        key("black", "", &[Writable("real")]),
        key("blue", "", &[Writable("integer")]),
        key("cyan", "", &[Writable("real")]),
        key("gray", "", &[Writable("integer")]),
        key("green", "", &[Writable("integer")]),
        key("magenta", "", &[Writable("real")]),
        key("mode", "", &[PrintText(&[("CMYK", "CMYK"), ("LAB", "Lab"), ("RGB", "RGB")])]),
        key("red", "", &[Writable("integer")]),
        key("swatchName", "", &[]),
        key("tint", "", &[Writable("integer")]),
        key("type", "", &[]),
        key("yellow", "", &[Writable("real")]),
    ],
    ..TableDef::new("Colorant")
};

pub static DIMENSIONS_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("stDim"),
    tags: &[key("h", "", &[Writable("real")]), key("unit", "", &[]), key("w", "", &[Writable("real")])],
    ..TableDef::new("Dimensions")
};

pub static SEAL_NS: TableDef = TableDef {
    groups: ["XMP", "XMP-seal", "Image"],
    namespace: Namespace::Prefix("seal"),
    writable: "string",
    tags: &[key("seal", "Seal", &[Binary, SubTable(&SEAL)])],
    ..TableDef::new("XMP::seal")
};

pub static SWF: TableDef = TableDef {
    groups: ["", "XMP-swf", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("swf"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("bgalpha", "BackgroundAlpha", &[Writable("integer")]),
        key("forwardlock", "ForwardLock", &[Writable("boolean")]),
        key("maxstorage", "MaxStorage", &[Writable("integer")]),
        key("type", "", &[Avoid]),
    ],
    ..TableDef::new("XMP::swf")
};

/// Tiff namespace properties (tiff)
pub static TIFF: TableDef = TableDef {
    groups: ["", "XMP-tiff", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("tiff"),
    lang_info: Some(get_lang_info),
    writable: "string",
    priority: Some(0),
    more: &[("TABLE_DESC", Data::Str("XMP TIFF"))],
    tags: &[
        key("Artist", "", &[Group2("Author")]),
        key("BitsPerSample", "", &[List("Seq"), Writable("integer"), AutoSplit]),
        key("Compression", "", &[Writable("integer"), PrintMap(exif::COMPRESSION)]),
        key("Copyright", "", &[Group2("Author"), Writable("lang-alt")]),
        key("DateTime", "", &[
            Description("Date/Time Modified"),
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("ImageDescription", "", &[Writable("lang-alt")]),
        key("ImageLength", "ImageHeight", &[Writable("integer")]),
        key("ImageWidth", "", &[Writable("integer")]),
        key("Make", "", &[
            Group2("Camera"),
            RawConv(|v, cx| if cx.make().truthy() { v.clone() } else { cx.keep("Make", v) }),
        ]),
        key("Model", "", &[
            Description("Camera Model Name"),
            Group2("Camera"),
            RawConv(|v, cx| if cx.model().truthy() { v.clone() } else { cx.keep("Model", v) }),
        ]),
        key("NativeDigest", "", &[Avoid]),
        key("Orientation", "", &[Writable("integer"), PrintMap(exif::ORIENTATION)]),
        key("PhotometricInterpretation", "", &[Writable("integer"), PrintMap(exif::PHOTOMETRIC_INTERPRETATION)]),
        key("PlanarConfiguration", "", &[Writable("integer"), PrintMap(&[(1, "Chunky"), (2, "Planar")])]),
        key("PrimaryChromaticities", "", &[List("Seq"), Writable("rational"), AutoSplit]),
        key("ReferenceBlackWhite", "", &[List("Seq"), Writable("rational"), AutoSplit]),
        key("ResolutionUnit", "", &[Writable("integer"), PrintMap(&[(1, "None"), (2, "inches"), (3, "cm")])]),
        key("SamplesPerPixel", "", &[Writable("integer")]),
        key("Software", "", &[]),
        key("TransferFunction", "", &[List("Seq"), Writable("integer"), AutoSplit]),
        key("WhitePoint", "", &[List("Seq"), Writable("rational"), AutoSplit]),
        key("XResolution", "", &[Writable("rational")]),
        key("YCbCrCoefficients", "", &[List("Seq"), Writable("rational"), AutoSplit]),
        key("YCbCrPositioning", "", &[Writable("integer"), PrintMap(&[(1, "Centered"), (2, "Co-sited")])]),
        key("YCbCrSubSampling", "", &[
            List("Seq"),
            Writable("integer"),
            RawJoin,
            PrintText(jpeg::YCBCR_SUB_SAMPLING),
        ]),
        key("YResolution", "", &[Writable("rational")]),
    ],
    ..TableDef::new("XMP::tiff")
};

/// X attributes extracted.
pub static X: TableDef = TableDef {
    groups: ["", "XMP-x", "Document"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("x"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("xmptk", "XMPToolkit", &[Protected(1)])],
    ..TableDef::new("XMP::x")
};

/// XMP namespace properties (xmp, xap)
pub static XMP: TableDef = TableDef {
    groups: ["", "XMP-xmp", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmp"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Advisory", "", &[List("Bag")]),
        key("Author", "", &[Group2("Author"), Avoid]),
        key("BaseURL", "", &[]),
        key("CreateDate", "", &[
            Group2("Time"),
            Priority(0),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("CreatorTool", "", &[]),
        key("Description", "", &[Avoid, Writable("lang-alt")]),
        key("Format", "", &[Avoid]),
        key("Identifier", "", &[Avoid, List("Bag")]),
        key("Keywords", "", &[Avoid]),
        key("Label", "", &[]),
        key("MetadataDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("ModifyDate", "", &[
            Group2("Time"),
            Priority(0),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("Nickname", "", &[]),
        key("PageInfo", "", &[List("Seq"), Struct(&PAGE_INFO_STRUCT), FlatName("PageImage")]),
        key("PageInfoImage", "PageImage", &[Flat]),
        key("Rating", "", &[Writable("real")]),
        key("RatingPercent", "", &[Avoid, Writable("real")]),
        key("Thumbnails", "", &[List("Alt"), Struct(&THUMBNAIL_STRUCT), FlatName("Thumbnail")]),
        key("Title", "", &[Avoid, Writable("lang-alt")]),
    ],
    ..TableDef::new("XMP::xmp")
};

/// XMP Basic Job Ticket namespace properties (xmpBJ, xapBJ)
pub static XMP_BJ: TableDef = TableDef {
    groups: ["", "XMP-xmpBJ", "Other"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpBJ"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Basic Job Ticket"))],
    tags: &[key("JobRef", "", &[List("Bag"), Struct(&JOB_REF_STRUCT)])],
    ..TableDef::new("XMP::xmpBJ")
};

pub static TRACK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("frameRate", "", &[]),
        key("markers", "", &[List("Seq"), Struct(&xmp2::MARKER_STRUCT)]),
        key("trackName", "", &[]),
        key("trackType", "", &[]),
    ],
    ..TableDef::new("Track")
};

pub static BEAT_SPLICE_STRETCH_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("riseInDecibel", "", &[Writable("real")]),
        key("riseInTimeDuration", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("useFileBeatsMarker", "", &[Writable("boolean")]),
    ],
    ..TableDef::new("BeatSpliceStretch")
};

pub static MEDIA_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("duration", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("managed", "", &[Writable("boolean")]),
        key("path", "", &[]),
        key("startTime", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("track", "", &[]),
        key("webStatement", "", &[]),
    ],
    ..TableDef::new("Media")
};

pub static PROJECT_LINK_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("path", "", &[]),
        key("type", "", &[PrintText(&[
            ("audio", "Audio"),
            ("custom", "Custom"),
            ("movie", "Movie"),
            ("still", "Still Image"),
        ])]),
    ],
    ..TableDef::new("ProjectLink")
};

pub static RESAMPLE_STRETCH_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[key("quality", "", &[PrintText(&[("High", "High"), ("Low", "Low"), ("Medium", "Medium")])])],
    ..TableDef::new("ResampleStretch")
};

pub static TIME_SCALE_STRETCH_STRUCT: TableDef = TableDef {
    namespace: Namespace::Prefix("xmpDM"),
    tags: &[
        key("frameOverlappingPercentage", "", &[Writable("real")]),
        key("frameSize", "", &[Writable("real")]),
        key("quality", "", &[PrintText(&[("High", "High"), ("Low", "Low"), ("Medium", "Medium")])]),
    ],
    ..TableDef::new("TimeScaleStretch")
};

pub static XMP_DM: TableDef = TableDef {
    groups: ["", "XMP-xmpDM", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpDM"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Tracks", "", &[List("Bag"), Struct(&TRACK_STRUCT)]),
        key("absPeakAudioFilePath", "", &[]),
        key("album", "", &[]),
        key("altTapeName", "", &[]),
        key("altTimecode", "", &[Struct(&xmp2::TIMECODE_STRUCT)]),
        key("artist", "", &[Group2("Author"), Avoid]),
        key("audioChannelType", "", &[PrintText(&[
            ("16 Channel", "16 Channel"),
            ("5.1", "5.1"),
            ("7.1", "7.1"),
            ("Mono", "Mono"),
            ("Other", "Other"),
            ("Stereo", "Stereo"),
        ])]),
        key("audioCompressor", "", &[]),
        key("audioModDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("audioSampleRate", "", &[Writable("integer")]),
        key("audioSampleType", "", &[PrintText(&[
            ("16Int", "16-bit integer"),
            ("24Int", "24-bit integer"),
            ("32Float", "32-bit float"),
            ("32Int", "32-bit integer"),
            ("8Int", "8-bit integer"),
            ("Compressed", "Compressed"),
            ("Other", "Other"),
            ("Packed", "Packed"),
        ])]),
        key("beatSpliceParams", "", &[Struct(&BEAT_SPLICE_STRETCH_STRUCT)]),
        key("cameraAngle", "", &[]),
        key("cameraLabel", "", &[]),
        key("cameraModel", "", &[]),
        key("cameraMove", "", &[]),
        key("client", "", &[]),
        key("comment", "DMComment", &[]),
        key("composer", "", &[Group2("Author")]),
        key("contributedMedia", "", &[List("Bag"), Struct(&MEDIA_STRUCT)]),
        key("copyright", "", &[Group2("Author"), Avoid]),
        key("director", "", &[]),
        key("directorPhotography", "", &[]),
        key("discNumber", "", &[]),
        key("duration", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("engineer", "", &[]),
        key("fileDataRate", "", &[Writable("rational")]),
        key("genre", "", &[]),
        key("good", "", &[Writable("boolean")]),
        key("instrument", "", &[]),
        key("introTime", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("key", "", &[PrintText(&[
            ("A", "A"),
            ("A#", "A#"),
            ("B", "B"),
            ("C", "C"),
            ("C#", "C#"),
            ("D", "D"),
            ("D#", "D#"),
            ("E", "E"),
            ("F", "F"),
            ("F#", "F#"),
            ("G", "G"),
            ("G#", "G#"),
        ])]),
        key("logComment", "", &[]),
        key("loop", "", &[Writable("boolean")]),
        key("lyrics", "", &[]),
        key("markers", "", &[List("Seq"), Struct(&xmp2::MARKER_STRUCT)]),
        key("metadataModDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("numberOfBeats", "", &[Writable("real")]),
        key("outCue", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("partOfCompilation", "", &[Writable("boolean")]),
        key("pick", "", &[Writable("integer")]),
        key("projectName", "", &[]),
        key("projectRef", "", &[Struct(&PROJECT_LINK_STRUCT)]),
        key("pullDown", "", &[PrintText(&[
            ("SSWWW", "SSWWW"),
            ("SWWWS", "SWWWS"),
            ("SWWWW", "SWWWW"),
            ("WSSWW", "WSSWW"),
            ("WSWWW", "WSWWW"),
            ("WWSSW", "WWSSW"),
            ("WWSWW", "WWSWW"),
            ("WWWSS", "WWWSS"),
            ("WWWSW", "WWWSW"),
            ("WWWWS", "WWWWS"),
        ])]),
        key("relativePeakAudioFilePath", "", &[]),
        key("relativeTimestamp", "", &[Struct(&xmp2::TIME_STRUCT)]),
        key("releaseDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("resampleParams", "", &[Struct(&RESAMPLE_STRETCH_STRUCT)]),
        key("scaleType", "", &[PrintText(&[
            ("Both", "Both"),
            ("Major", "Major"),
            ("Minor", "Minor"),
            ("Neither", "Neither"),
        ])]),
        key("scene", "", &[Avoid]),
        key("shotDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("shotDay", "", &[]),
        key("shotLocation", "", &[]),
        key("shotName", "", &[]),
        key("shotNumber", "", &[]),
        key("shotSize", "", &[]),
        key("speakerPlacement", "", &[]),
        key("startTimeSampleSize", "", &[Writable("integer")]),
        key("startTimeScale", "", &[]),
        key("startTimecode", "", &[Struct(&xmp2::TIMECODE_STRUCT)]),
        key("stretchMode", "", &[PrintText(&[
            ("Beat Splice", "Beat Splice"),
            ("Fixed length", "Fixed length"),
            ("Hybrid", "Hybrid"),
            ("Resample", "Resample"),
            ("Time-Scale", "Time-Scale"),
        ])]),
        key("takeNumber", "", &[Writable("integer")]),
        key("tapeName", "", &[]),
        key("tempo", "", &[Writable("real")]),
        key("timeScaleParams", "", &[Struct(&TIME_SCALE_STRETCH_STRUCT)]),
        key("timeSignature", "", &[PrintText(&[
            ("12/8", "12/8"),
            ("2/4", "2/4"),
            ("3/4", "3/4"),
            ("4/4", "4/4"),
            ("5/4", "5/4"),
            ("6/8", "6/8"),
            ("7/4", "7/4"),
            ("9/8", "9/8"),
            ("other", "other"),
        ])]),
        key("trackNumber", "", &[Writable("integer")]),
        key("videoAlphaMode", "", &[PrintText(&[
            ("none", "None"),
            ("pre-multiplied", "Pre-multiplied"),
            ("straight", "Straight"),
        ])]),
        key("videoAlphaPremultipleColor", "", &[Struct(&COLORANT_STRUCT)]),
        key("videoAlphaUnityIsTransparent", "", &[Writable("boolean")]),
        key("videoColorSpace", "", &[PrintText(&[
            ("CCIR-601", "CCIR-601"),
            ("CCIR-709", "CCIR-709"),
            ("sRGB", "sRGB"),
        ])]),
        key("videoCompressor", "", &[]),
        key("videoFieldOrder", "", &[PrintText(&[
            ("Lower", "Lower"),
            ("Progressive", "Progressive"),
            ("Upper", "Upper"),
        ])]),
        key("videoFrameRate", "", &[Writable("real")]),
        key("videoFrameSize", "", &[Struct(&DIMENSIONS_STRUCT)]),
        key("videoModDate", "", &[
            Group2("Time"),
            Writable("date"),
            Shift("Time"),
            Validate(|v, _| validate_xmp_date(&v.to_str()).into()),
            PrintConv(print_date),
            PrintConvInv(|v, cx| cx.inverse_date_with(v, None, true)),
        ]),
        key("videoPixelAspectRatio", "", &[Writable("rational")]),
        key("videoPixelDepth", "", &[PrintText(&[
            ("16Int", "16-bit integer"),
            ("24Int", "24-bit integer"),
            ("32Float", "32-bit float"),
            ("32Int", "32-bit integer"),
            ("8Int", "8-bit integer"),
            ("Other", "Other"),
        ])]),
    ],
    ..TableDef::new("XMP::xmpDM")
};

/// XMP Media Management namespace properties (xmpMM, xapMM)
pub static XMP_MM: TableDef = TableDef {
    groups: ["", "XMP-xmpMM", "Other"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpMM"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Media Management"))],
    tags: &[
        key("DerivedFrom", "", &[Struct(&RESOURCE_REF_STRUCT)]),
        key("DocumentID", "", &[]),
        key("History", "", &[List("Seq"), Struct(&RESOURCE_EVENT_STRUCT)]),
        key("Ingredients", "", &[List("Bag"), Struct(&RESOURCE_REF_STRUCT)]),
        key("InstanceID", "", &[]),
        key("LastURL", "", &[]),
        key("ManageTo", "", &[Group2("Author")]),
        key("ManageUI", "", &[]),
        key("ManagedFrom", "", &[Struct(&RESOURCE_REF_STRUCT)]),
        key("Manager", "", &[Group2("Author")]),
        key("ManagerVariant", "", &[]),
        key("Manifest", "", &[List("Bag"), Struct(&MANIFEST_ITEM_STRUCT)]),
        key("OriginalDocumentID", "", &[]),
        key("Pantry", "", &[List("Bag"), Struct(&PANTRY_ITEM_STRUCT)]),
        key("PreservedFileName", "", &[]),
        key("RenditionClass", "", &[]),
        key("RenditionOf", "", &[Struct(&RESOURCE_REF_STRUCT)]),
        key("RenditionParams", "", &[]),
        key("SaveID", "", &[Writable("integer")]),
        key("VersionID", "", &[]),
        key("Versions", "", &[List("Seq"), Struct(&VERSION_STRUCT)]),
        key("subject", "", &[Avoid, List("Seq")]),
    ],
    ..TableDef::new("XMP::xmpMM")
};

/// XMP Note namespace properties (xmpNote)
pub static XMP_NOTE: TableDef = TableDef {
    groups: ["", "XMP-xmpNote", ""],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpNote"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[key("HasExtendedXMP", "", &[Protected(2)])],
    ..TableDef::new("XMP::xmpNote")
};

pub static XMP_PLUS: TableDef = TableDef {
    groups: ["", "XMP-xmpPLUS", "Author"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpPLUS"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("AVOID", Data::Int(1))],
    tags: &[key("CreditLineReq", "", &[Writable("boolean")]), key("ReuseAllowed", "", &[Writable("boolean")])],
    ..TableDef::new("XMP::xmpPLUS")
};

/// XMP Rights Management namespace properties (xmpRights, xapRights)
pub static XMP_RIGHTS: TableDef = TableDef {
    groups: ["", "XMP-xmpRights", "Author"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpRights"),
    lang_info: Some(get_lang_info),
    writable: "string",
    tags: &[
        key("Certificate", "", &[]),
        key("Marked", "", &[Writable("boolean")]),
        key("Owner", "", &[List("Bag")]),
        key("UsageTerms", "", &[Writable("lang-alt")]),
        key("WebStatement", "", &[]),
    ],
    ..TableDef::new("XMP::xmpRights")
};

/// XMP Paged-Text namespace properties (xmpTPg)
pub static XMP_T_PG: TableDef = TableDef {
    groups: ["", "XMP-xmpTPg", "Image"],
    write: Some(write_xmp),
    check: Some(check_xmp_value),
    namespace: Namespace::Prefix("xmpTPg"),
    lang_info: Some(get_lang_info),
    writable: "string",
    more: &[("TABLE_DESC", Data::Str("XMP Paged-Text"))],
    tags: &[
        key("Colorants", "", &[List("Seq"), Struct(&COLORANT_STRUCT), FlatName("Colorant")]),
        key("Fonts", "", &[List("Bag"), Struct(&FONT_STRUCT), FlatName("")]),
        key("FontsComposite", "FontComposite", &[Flat]),
        key("FontsVersionString", "FontVersion", &[Flat]),
        key("HasVisibleOverprint", "", &[Writable("boolean")]),
        key("HasVisibleTransparency", "", &[Writable("boolean")]),
        key("MaxPageSize", "", &[Struct(&DIMENSIONS_STRUCT)]),
        key("NPages", "", &[Writable("integer")]),
        key("PlateNames", "", &[List("Seq")]),
        key("SwatchGroups", "", &[List("Seq"), Struct(&SWATCH_GROUP_STRUCT)]),
        key("SwatchGroupsColorants", "SwatchGroupsColorants", &[Flat]),
        key("SwatchGroupsGroupName", "SwatchGroupName", &[Flat]),
        key("SwatchGroupsGroupType", "SwatchGroupType", &[Flat]),
    ],
    ..TableDef::new("XMP::xmpTPg")
};

/// The value for EXIF, from the parts of the XMP tag.
fn flash(_: &Value, cx: &mut Cx<'_>) -> Value {
    let val = &cx.val;
    let parts = match val[5].as_hash() {
        Some(_) => ["Fired", "Return", "Mode", "Function", "RedEyeMode"].map(|name| val[5].get(name)),
        None => [0, 1, 2, 3, 4].map(|i| val[i].clone()),
    };
    let bit = |i: usize, bit: i64| if parts[i].truthy() && parts[i].lc() == "true" { bit } else { 0 };
    let number = |i: usize| parts[i].truthy_or(0);
    number(1) << 1 | number(2) << 3 | bit(0, 0x01) | bit(3, 0x20) | bit(4, 0x40)
}

/// The rational numbers of a lens, for its focal lengths and apertures.
fn lens_info_inv(v: &Value) -> Option<Values> {
    let numbers = v.words();
    let rational = |n: &Value| match &n.to_text()[..] {
        "inf" => Some("1/0".into()),
        "undef" => Some("0/0".into()),
        _ => float(n).map(|n| rationalize(&n, 0x7fff_ffff)).map(|(n, d)| cat![n, "/", d]),
    };
    if numbers.len() == 4 { numbers.iter().map(rational).collect::<Option<Vec<Value>>>().map(Values::from) } else { None }
}

/// The letter for north or south, which is part of the latitude unless this is a number with a sign.
fn latitude_ref(latitude: &Value) -> Value {
    match float(latitude) {
        Some(degrees) => if degrees < 0 { "S" } else { "N" }.into(),
        None => re!("^.*([NS])").find(latitude, 1),
    }
}

/// The letter for east or west, which is part of the longitude unless this is a number with a sign.
fn longitude_ref(longitude: &Value) -> Value {
    match float(longitude) {
        Some(degrees) => if degrees < 0 { "W" } else { "E" }.into(),
        None => re!("^.*([EW])").find(longitude, 1),
    }
}
