// SPDX-License-Identifier: GPL-3.0-or-later
//! Read IPTC meta information.

use super::print_date;
use super::def::{key, tag, Names, TableDef, TextNames};
use super::def::Attr::*;
use crate::formats::exif::{exif_date, exif_time};
use crate::formats::iptc::{
    convert_picture_number, inv_convert_picture_number, inverse_date_or_time, iptc_date, iptc_time, print_coded_charset,
    print_day, print_time, process_iptc,
};
use crate::value::*;
use crate::write::iptc::{check_iptc, print_inv_coded_charset, write_iptc};

/// Standard IPTC locations (MWG specifies locations only for JPEG, TIFF and PSD -- the rest are ExifTool-defined)
pub static IS_STANDARD_IPTC: &[(&str, i64)] = &[
    ("EPS", 0),
    ("EPS-Photoshop-IPTC", 1),
    ("EXV", 0),
    ("EXV-APP13-Photoshop-IPTC", 1),
    ("JPEG", 0),
    ("JPEG-APP13-Photoshop-IPTC", 1),
    ("MIE", 0),
    ("MIE-IPTC", 1),
    ("PS", 0),
    ("PS-Photoshop-IPTC", 1),
    ("PSD", 0),
    ("PSD-IPTC", 1),
    ("TIFF", 0),
    ("TIFF-IFD0-IPTC", 1),
];

pub static IPTC_CHARSET: TextNames = &[("\x1b%G", "UTF8")];

pub static IPTC_CHARSET_INV: TextNames = &[("UTF-8", "\x1b%G"), ("UTF8", "\x1b%G")];

/// Mandatory IPTC tags for each record.
pub static MANDATORY: &[(i64, &[(i64, i64)])] = &[(1, &[(0, 4)]), (2, &[(0, 4)]), (3, &[(0, 4)])];

/// Manufacturer strings for IPTCPictureNumber.
pub static MANUFACTURER: Names = &[
    (1, "Associated Press, USA"),
    (2, "Eastman Kodak Co, USA"),
    (3, "Hasselblad Electronic Imaging, Sweden"),
    (4, "Tecnavia SA, Switzerland"),
    (5, "Nikon Corporation, Japan"),
    (6, "Coatsworth Communications Inc, Canada"),
    (7, "Agence France Presse, France"),
    (8, "T/One Inc, USA"),
    (9, "Associated Newspapers, UK"),
    (10, "Reuters London"),
    (11, "Sandia Imaging Systems Inc, USA"),
    (12, "Visualize, Spain"),
];

pub static FILE_FORMAT: Names = &[
    (0, "No ObjectData"),
    (1, "IPTC-NAA Digital Newsphoto Parameter Record"),
    (2, "IPTC7901 Recommended Message Format"),
    (3, "Tagged Image File Format (Adobe/Aldus Image data)"),
    (4, "Illustrator (Adobe Graphics data)"),
    (5, "AppleSingle (Apple Computer Inc)"),
    (6, "NAA 89-3 (ANPA 1312)"),
    (7, "MacBinary II"),
    (8, "IPTC Unstructured Character Oriented File Format (UCOFF)"),
    (9, "United Press International ANPA 1312 variant"),
    (10, "United Press International Down-Load Message"),
    (11, "JPEG File Interchange (JFIF)"),
    (12, "Photo-CD Image-Pac (Eastman Kodak)"),
    (13, "Bit Mapped Graphics File [.BMP] (Microsoft)"),
    (14, "Digital Audio File [.WAV] (Microsoft & Creative Labs)"),
    (15, "Audio plus Moving Video [.AVI] (Microsoft)"),
    (16, "PC DOS/Windows Executable Files [.COM][.EXE]"),
    (17, "Compressed Binary File [.ZIP] (PKWare Inc)"),
    (18, "Audio Interchange File Format AIFF (Apple Computer Inc)"),
    (19, "RIFF Wave (Microsoft Corporation)"),
    (20, "Freehand (Macromedia/Aldus)"),
    (21, "Hypertext Markup Language [.HTML] (The Internet Society)"),
    (22, "MPEG 2 Audio Layer 2 (Musicom), ISO/IEC"),
    (23, "MPEG 2 Audio Layer 3, ISO/IEC"),
    (24, "Portable Document File [.PDF] Adobe"),
    (25, "News Industry Text Format (NITF)"),
    (26, "Tape Archive [.TAR]"),
    (27, "Tidningarnas Telegrambyra NITF version (TTNITF DTD)"),
    (28, "Ritzaus Bureau NITF version (RBNITF DTD)"),
    (29, "Corel Draw [.CDR]"),
];

/// Record 2 -- ApplicationRecord.
pub static APPLICATION_RECORD: TableDef = TableDef {
    groups: ["", "", "Other"],
    write: Some(write_iptc),
    check: Some(check_iptc),
    writable: "1",
    tags: &[
        tag(0x0000, "ApplicationRecordVersion", &[Format("int16u"), Mandatory]),
        tag(0x0003, "ObjectTypeReference", &[Format("string[3,67]")]),
        tag(0x0004, "ObjectAttributeReference", &[Format("string[4,68]"), IsList]),
        tag(0x0005, "ObjectName", &[Format("string[0,64]")]),
        tag(0x0007, "EditStatus", &[Format("string[0,64]")]),
        tag(0x0008, "EditorialUpdate", &[Format("digits[2]"), PrintText(&[("01", "Additional language")])]),
        tag(0x000a, "Urgency", &[
            Format("digits[1]"),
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
        tag(0x000c, "SubjectReference", &[Format("string[13,236]"), IsList]),
        tag(0x000f, "Category", &[Format("string[0,3]")]),
        tag(0x0014, "SupplementalCategories", &[Format("string[0,32]"), IsList]),
        tag(0x0016, "FixtureIdentifier", &[Format("string[0,32]")]),
        tag(0x0019, "Keywords", &[Format("string[0,64]"), IsList]),
        tag(0x001a, "ContentLocationCode", &[Group2("Location"), Format("string[3]"), IsList]),
        tag(0x001b, "ContentLocationName", &[Group2("Location"), Format("string[0,64]"), IsList]),
        tag(0x001e, "ReleaseDate", &[
            Group2("Time"),
            Format("digits[8]"),
            Shift("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_date(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0023, "ReleaseTime", &[
            Group2("Time"),
            Format("string[11]"),
            Shift("Time"),
            ValueConv(|v, _| exif_time(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_time(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0025, "ExpirationDate", &[
            Group2("Time"),
            Format("digits[8]"),
            Shift("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_date(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0026, "ExpirationTime", &[
            Group2("Time"),
            Format("string[11]"),
            Shift("Time"),
            ValueConv(|v, _| exif_time(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_time(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0028, "SpecialInstructions", &[Format("string[0,256]")]),
        tag(0x002a, "ActionAdvised", &[
            Format("digits[2]"),
            PrintText(&[
                ("", ""),
                ("01", "Object Kill"),
                ("02", "Object Replace"),
                ("03", "Object Append"),
                ("04", "Object Reference"),
            ]),
        ]),
        tag(0x002d, "ReferenceService", &[Format("string[0,10]"), IsList]),
        tag(0x002f, "ReferenceDate", &[
            Group2("Time"),
            Format("digits[8]"),
            IsList,
            Shift("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_date(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0032, "ReferenceNumber", &[Format("digits[8]"), IsList]),
        tag(0x0037, "DateCreated", &[
            Group2("Time"),
            Format("digits[8]"),
            Shift("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_date(&v.to_str())),
            PrintConv(print_day),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x003c, "TimeCreated", &[
            Group2("Time"),
            Format("string[11]"),
            Shift("Time"),
            ValueConv(|v, _| exif_time(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_time(&v.to_str())),
            PrintConv(print_time),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x003e, "DigitalCreationDate", &[
            Group2("Time"),
            Format("digits[8]"),
            Shift("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_date(&v.to_str())),
            PrintConv(print_day),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x003f, "DigitalCreationTime", &[
            Group2("Time"),
            Format("string[11]"),
            Shift("Time"),
            ValueConv(|v, _| exif_time(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_time(&v.to_str())),
            PrintConv(print_time),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0041, "OriginatingProgram", &[Format("string[0,32]")]),
        tag(0x0046, "ProgramVersion", &[Format("string[0,10]")]),
        tag(0x004b, "ObjectCycle", &[
            Format("string[1]"),
            PrintText(&[("a", "Morning"), ("b", "Both Morning and Evening"), ("p", "Evening")]),
        ]),
        tag(0x0050, "By-line", &[Group2("Author"), Format("string[0,32]"), IsList]),
        tag(0x0055, "By-lineTitle", &[Group2("Author"), Format("string[0,32]"), IsList]),
        tag(0x005a, "City", &[Group2("Location"), Format("string[0,32]")]),
        tag(0x005c, "Sub-location", &[Group2("Location"), Format("string[0,32]")]),
        tag(0x005f, "Province-State", &[Group2("Location"), Format("string[0,32]")]),
        tag(0x0064, "Country-PrimaryLocationCode", &[Group2("Location"), Format("string[3]")]),
        tag(0x0065, "Country-PrimaryLocationName", &[Group2("Location"), Format("string[0,64]")]),
        tag(0x0067, "OriginalTransmissionReference", &[Format("string[0,32]")]),
        tag(0x0069, "Headline", &[Format("string[0,256]")]),
        tag(0x006e, "Credit", &[Group2("Author"), Format("string[0,32]")]),
        tag(0x0073, "Source", &[Group2("Author"), Format("string[0,32]")]),
        tag(0x0074, "CopyrightNotice", &[Group2("Author"), Format("string[0,128]")]),
        tag(0x0076, "Contact", &[Group2("Author"), Format("string[0,128]"), IsList]),
        tag(0x0078, "Caption-Abstract", &[Format("string[0,2000]")]),
        tag(0x0079, "LocalCaption", &[Format("string[0,256]")]),
        tag(0x007a, "Writer-Editor", &[Group2("Author"), Format("string[0,32]"), IsList]),
        tag(0x007d, "RasterizedCaption", &[Binary, Format("undef[7360]")]),
        tag(0x0082, "ImageType", &[Group2("Image"), Format("string[2]")]),
        tag(0x0083, "ImageOrientation", &[
            Group2("Image"),
            Format("string[1]"),
            PrintText(&[("L", "Landscape"), ("P", "Portrait"), ("S", "Square")]),
        ]),
        tag(0x0087, "LanguageIdentifier", &[Format("string[2,3]")]),
        tag(0x0096, "AudioType", &[
            Format("string[2]"),
            PrintText(&[
                ("0T", "Text Only"),
                ("1A", "Mono Actuality"),
                ("1C", "Mono Question and Answer Session"),
                ("1M", "Mono Music"),
                ("1Q", "Mono Response to a Question"),
                ("1R", "Mono Raw Sound"),
                ("1S", "Mono Scener"),
                ("1V", "Mono Voicer"),
                ("1W", "Mono Wrap"),
                ("2A", "Stereo Actuality"),
                ("2C", "Stereo Question and Answer Session"),
                ("2M", "Stereo Music"),
                ("2Q", "Stereo Response to a Question"),
                ("2R", "Stereo Raw Sound"),
                ("2S", "Stereo Scener"),
                ("2V", "Stereo Voicer"),
                ("2W", "Stereo Wrap"),
            ]),
        ]),
        tag(0x0097, "AudioSamplingRate", &[Format("digits[6]")]),
        tag(0x0098, "AudioSamplingResolution", &[Format("digits[2]")]),
        tag(0x0099, "AudioDuration", &[Format("digits[6]")]),
        tag(0x009a, "AudioOutcue", &[Format("string[0,64]")]),
        tag(0x00b8, "JobID", &[Format("string[0,64]")]),
        tag(0x00b9, "MasterDocumentID", &[Format("string[0,256]")]),
        tag(0x00ba, "ShortDocumentID", &[Format("string[0,64]")]),
        tag(0x00bb, "UniqueDocumentID", &[Format("string[0,128]")]),
        tag(0x00bc, "OwnerID", &[Format("string[0,128]")]),
        tag(0x00c8, "ObjectPreviewFileFormat", &[Group2("Image"), Format("int16u"), PrintMap(FILE_FORMAT)]),
        tag(0x00c9, "ObjectPreviewFileVersion", &[Group2("Image"), Format("int16u")]),
        tag(0x00ca, "ObjectPreviewData", &[Group2("Preview"), Binary, Format("undef[0,256000]")]),
        tag(0x00dd, "Prefs", &[
            Group2("Image"),
            Format("string[0,64]"),
            PrintConv(|v, _| {
                re!(r"\s*(\d+):\s*(\d+):\s*(\d+):\s*(\S*)").replace(
                    v,
                    "Tagged:$1, ColorClass:$2, Rating:$3, FrameNum:$4",
                )
            }),
            PrintConvInv(|v, _| {
                re!(r"(?is)Tagged:\s*(\d+).*ColorClass:\s*(\d+).*Rating:\s*(\d+).*FrameNum:\s*(\S*)").replace(
                    v,
                    "$1:$2:$3:$4",
                )
            }),
        ]),
        tag(0x00e1, "ClassifyState", &[Format("string[0,64]")]),
        tag(0x00e4, "SimilarityIndex", &[Format("string[0,32]")]),
        tag(0x00e6, "DocumentNotes", &[Format("string[0,1024]")]),
        tag(0x00e7, "DocumentHistory", &[
            Format("string[0,256]"),
            ValueConv(|v, _| re!(r"\x00+").replace_all(v, "\n")),
            ValueConvInv(|v, _| v.clone()),
        ]),
        tag(0x00e8, "ExifCameraInfo", &[Format("string[0,4096]")]),
        tag(0x00ff, "CatalogSets", &[Format("string[0,256]"), IsList]),
    ],
    ..TableDef::new("IPTC::ApplicationRecord")
};

/// IPTC Composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("DateTimeCreated", "", &[
            Description("Date/Time Created"),
            Group2("Time"),
            Require(&[(0, "IPTC:DateCreated"), (1, "IPTC:TimeCreated")]),
            ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1]]),
            PrintConv(print_date),
        ]),
        key("DigitalCreationDateTime", "", &[
            Description("Digital Creation Date/Time"),
            Group2("Time"),
            Require(&[(0, "IPTC:DigitalCreationDate"), (1, "IPTC:DigitalCreationTime")]),
            ValueConv(|_, cx| cat![cx.val[0], " ", cx.val[1]]),
            PrintConv(print_date),
        ]),
    ],
    ..TableDef::new("IPTC::Composite")
};

/// Record 1 -- EnvelopeRecord.
pub static ENVELOPE_RECORD: TableDef = TableDef {
    groups: ["", "", "Other"],
    write: Some(write_iptc),
    check: Some(check_iptc),
    writable: "1",
    tags: &[
        tag(0x0000, "EnvelopeRecordVersion", &[Format("int16u"), Mandatory]),
        tag(0x0005, "Destination", &[Group2("Location"), Format("string[0,1024]"), IsList]),
        tag(0x0014, "FileFormat", &[Group2("Image"), Format("int16u"), PrintMap(FILE_FORMAT)]),
        tag(0x0016, "FileVersion", &[Group2("Image"), Format("int16u")]),
        tag(0x001e, "ServiceIdentifier", &[Format("string[0,10]")]),
        tag(0x0028, "EnvelopeNumber", &[Format("digits[8]")]),
        tag(0x0032, "ProductID", &[Format("string[0,32]"), IsList]),
        tag(0x003c, "EnvelopePriority", &[
            Format("digits[1]"),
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
        tag(0x0046, "DateSent", &[
            Group2("Time"),
            Format("digits[8]"),
            Shift("Time"),
            ValueConv(|v, _| exif_date(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_date(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x0050, "TimeSent", &[
            Group2("Time"),
            Format("string[11]"),
            Shift("Time"),
            ValueConv(|v, _| exif_time(&v.to_str()).into()),
            ValueConvInv(|v, _| iptc_time(&v.to_str())),
            PrintConvInv(|v, cx| inverse_date_or_time(cx, v)),
        ]),
        tag(0x005a, "CodedCharacterSet", &[
            Protected(1),
            Format("string[0,32]"),
            ValueConvInv(|v, _| if re!("(?i)^UTF-?8$").is_match(v) { "\x1b%G".into() } else { v.clone() }),
            PrintConv(|v, _| print_coded_charset(&v.to_str()).into()),
            PrintConvInv(|v, _| print_inv_coded_charset(&v.to_str()).into()),
        ]),
        tag(0x0064, "UniqueObjectName", &[Format("string[14,80]")]),
        tag(0x0078, "ARMIdentifier", &[Format("int16u")]),
        tag(0x007a, "ARMVersion", &[Format("int16u")]),
    ],
    ..TableDef::new("IPTC::EnvelopeRecord")
};

/// Record 240 -- FotoStation proprietary data.
pub static FOTO_STATION: TableDef = TableDef {
    groups: ["", "", "Other"],
    write: Some(write_iptc),
    check: Some(check_iptc),
    writable: "1",
    tags: &[],
    ..TableDef::new("IPTC::FotoStation")
};

/// Main IPTC tag table Note: ALL entries in main IPTC table (except PROCESS_PROC) must be SubDirectory entries, each
/// specifying a TagTable.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_iptc),
    write: Some(write_iptc),
    tags: &[
        tag(0x0001, "IPTCEnvelope", &[SubTable(&ENVELOPE_RECORD)]),
        tag(0x0002, "IPTCApplication", &[SubTable(&APPLICATION_RECORD)]),
        tag(0x0003, "IPTCNewsPhoto", &[SubTable(&NEWS_PHOTO)]),
        tag(0x0007, "IPTCPreObjectData", &[SubTable(&PRE_OBJECT_DATA)]),
        tag(0x0008, "IPTCObjectData", &[SubTable(&OBJECT_DATA)]),
        tag(0x0009, "IPTCPostObjectData", &[Group1("IPTC#"), SubTable(&POST_OBJECT_DATA)]),
        tag(0x00f0, "IPTCFotoStation", &[SubTable(&FOTO_STATION)]),
    ],
    ..TableDef::new("IPTC::Main")
};

/// Record 3 -- News photo.
pub static NEWS_PHOTO: TableDef = TableDef {
    groups: ["", "", "Image"],
    write: Some(write_iptc),
    check: Some(check_iptc),
    writable: "1",
    tags: &[
        tag(0x0000, "NewsPhotoVersion", &[Format("int16u"), Mandatory]),
        tag(0x000a, "IPTCPictureNumber", &[
            Format("string[16]"),
            PrintConv(|v, _| convert_picture_number(&v.to_str()).into()),
            PrintConvInv(|v, _| inv_convert_picture_number(&v.to_str())),
        ]),
        tag(0x0014, "IPTCImageWidth", &[Format("int16u")]),
        tag(0x001e, "IPTCImageHeight", &[Format("int16u")]),
        tag(0x0028, "IPTCPixelWidth", &[Format("int16u")]),
        tag(0x0032, "IPTCPixelHeight", &[Format("int16u")]),
        tag(0x0037, "SupplementalType", &[
            Format("int8u"),
            PrintMap(&[(0, "Main Image"), (1, "Reduced Resolution Image"), (2, "Logo"), (3, "Rasterized Caption")]),
        ]),
        tag(0x003c, "ColorRepresentation", &[
            Format("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "No Image, Single Frame"),
                (0x100, "Monochrome, Single Frame"),
                (0x300, "3 Components, Single Frame"),
                (0x301, "3 Components, Frame Sequential in Multiple Objects"),
                (0x302, "3 Components, Frame Sequential in One Object"),
                (0x303, "3 Components, Line Sequential"),
                (0x304, "3 Components, Pixel Sequential"),
                (0x305, "3 Components, Special Interleaving"),
                (0x400, "4 Components, Single Frame"),
                (0x401, "4 Components, Frame Sequential in Multiple Objects"),
                (0x402, "4 Components, Frame Sequential in One Object"),
                (0x403, "4 Components, Line Sequential"),
                (0x404, "4 Components, Pixel Sequential"),
                (0x405, "4 Components, Special Interleaving"),
            ]),
        ]),
        tag(0x0040, "InterchangeColorSpace", &[
            Format("int8u"),
            PrintMap(&[
                (1, "X,Y,Z CIE"),
                (2, "RGB SMPTE"),
                (3, "Y,U,V (K) (D65)"),
                (4, "RGB Device Dependent"),
                (5, "CMY (K) Device Dependent"),
                (6, "Lab (K) CIE"),
                (7, "YCbCr"),
                (8, "sRGB"),
            ]),
        ]),
        tag(0x0041, "ColorSequence", &[Format("int8u")]),
        tag(0x0042, "ICC_Profile", &[Binary, NotWritable]),
        tag(0x0046, "ColorCalibrationMatrix", &[Binary, NotWritable]),
        tag(0x0050, "LookupTable", &[Binary, NotWritable]),
        tag(0x0054, "NumIndexEntries", &[Format("int16u")]),
        tag(0x0055, "ColorPalette", &[Binary, NotWritable]),
        tag(0x0056, "IPTCBitsPerSample", &[Format("int8u")]),
        tag(0x005a, "SampleStructure", &[
            Format("int8u"),
            PrintMap(&[
                (0, "OrthogonalConstangSampling"),
                (1, "Orthogonal4-2-2Sampling"),
                (2, "CompressionDependent"),
            ]),
        ]),
        tag(0x0064, "ScanningDirection", &[
            Format("int8u"),
            PrintMap(&[
                (0, "L-R, Top-Bottom"),
                (1, "R-L, Top-Bottom"),
                (2, "L-R, Bottom-Top"),
                (3, "R-L, Bottom-Top"),
                (4, "Top-Bottom, L-R"),
                (5, "Bottom-Top, L-R"),
                (6, "Top-Bottom, R-L"),
                (7, "Bottom-Top, R-L"),
            ]),
        ]),
        tag(0x0066, "IPTCImageRotation", &[
            Format("int8u"),
            PrintMap(&[(0, "0"), (1, "90"), (2, "180"), (3, "270")]),
        ]),
        tag(0x006e, "DataCompressionMethod", &[Format("int32u")]),
        tag(0x0078, "QuantizationMethod", &[
            Format("int8u"),
            PrintMap(&[
                (0, "Linear Reflectance/Transmittance"),
                (1, "Linear Density"),
                (2, "IPTC Ref B"),
                (3, "Linear Dot Percent"),
                (4, "AP Domestic Analogue"),
                (5, "Compression Method Specific"),
                (6, "Color Space Specific"),
                (7, "Gamma Compensated"),
            ]),
        ]),
        tag(0x007d, "EndPoints", &[Binary, NotWritable]),
        tag(0x0082, "ExcursionTolerance", &[Format("int8u"), PrintMap(&[(0, "Not Allowed"), (1, "Allowed")])]),
        tag(0x0087, "BitsPerComponent", &[Format("int8u")]),
        tag(0x008c, "MaximumDensityRange", &[Format("int16u")]),
        tag(0x0091, "GammaCompensatedValue", &[Format("int16u")]),
    ],
    ..TableDef::new("IPTC::NewsPhoto")
};

/// Record 8 -- ObjectData.
pub static OBJECT_DATA: TableDef = TableDef {
    write: Some(write_iptc),
    tags: &[tag(0x000a, "SubFile", &[Binary, IsList])],
    ..TableDef::new("IPTC::ObjectData")
};

/// Record 9 -- PostObjectData.
pub static POST_OBJECT_DATA: TableDef = TableDef {
    write: Some(write_iptc),
    tags: &[tag(0x000a, "ConfirmedObjectSize", &[Format("int32u")])],
    ..TableDef::new("IPTC::PostObjectData")
};

/// Record 7 -- Pre-object Data.
pub static PRE_OBJECT_DATA: TableDef = TableDef {
    write: Some(write_iptc),
    tags: &[
        tag(0x000a, "SizeMode", &[Format("int8u"), PrintMap(&[(0, "Size Not Known"), (1, "Size Known")])]),
        tag(0x0014, "MaxSubfileSize", &[Format("int32u")]),
        tag(0x005a, "ObjectSizeAnnounced", &[Format("int32u")]),
        tag(0x005f, "MaximumObjectSize", &[Format("int32u")]),
    ],
    ..TableDef::new("IPTC::PreObjectData")
};
