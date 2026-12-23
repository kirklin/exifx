// SPDX-License-Identifier: GPL-3.0-or-later
//! MNG and JNG meta information tags.

use super::png;
use super::def::{key, tag, Names, TableDef};
use super::def::Attr::*;
use crate::formats::png::set_color_type;
use crate::value::*;

/// MNG BACK chunk.
pub static BACKGROUND: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "BackgroundColor", &[Format("int16u[3]")]),
        tag(6, "MandatoryBackground", &[PrintMap(&[
            (0, "Color and Image Advisory"),
            (1, "Color Mandatory, Image Advisory"),
            (2, "Color Advisory, Image Mandatory"),
            (3, "Color and Image Mandatory"),
        ])]),
        tag(7, "BackgroundImageID", &[Format("int16u")]),
        tag(9, "BackgroundTiling", &[PrintMap(&[(0, "No"), (1, "Yes")])]),
    ],
    ..TableDef::binary("MNG::Background")
};

/// MNG BASI chunk.
pub static BASIS_OBJECT: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ImageWidth", &[Format("int32u")]),
        tag(4, "ImageHeight", &[Format("int32u")]),
        tag(8, "BitDepth", &[]),
        tag(9, "ColorType", &[
            RawConv(|v, _| {
                set_color_type(v);
                v.clone()
            }),
            PrintMap(&[
                (0, "Grayscale"),
                (2, "RGB"),
                (3, "Palette"),
                (4, "Grayscale with Alpha"),
                (6, "RGB with Alpha"),
            ]),
        ]),
        tag(10, "Compression", &[PrintMap(&[(0, "Deflate/Inflate")])]),
        tag(11, "Filter", &[PrintMap(&[(0, "Adaptive")])]),
        tag(12, "Interlace", &[PrintMap(&[(0, "Noninterlaced"), (1, "Adam7 Interlace")])]),
        tag(13, "RedSample", &[Format("int32u")]),
        tag(17, "GreenSample", &[Format("int32u")]),
        tag(21, "BlueSample", &[Format("int32u")]),
        tag(25, "AlphaSample", &[Format("int32u")]),
        tag(26, "Viewable", &[]),
    ],
    ..TableDef::binary("MNG::BasisObject")
};

/// MNG CLIP chunk.
pub static CLIP_OBJECTS: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "FirstObject", &[Format("int16u")]),
        tag(2, "LastObject", &[Format("int16u")]),
        tag(4, "DeltaType", &[PrintMap(&[(0, "Absolute"), (1, "Relative")])]),
        tag(5, "ClipBoundary", &[Format("int32u[4]")]),
    ],
    ..TableDef::binary("MNG::ClipObjects")
};

/// MNG CLON chunk.
pub static CLONE_OBJECT: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "SourceID", &[Format("int16u")]),
        tag(2, "CloneID", &[Format("int16u")]),
        tag(4, "CloneType", &[PrintMap(&[(0, "Full"), (1, "Parital"), (2, "Renumber object")])]),
        tag(5, "DoNotShow", &[]),
        tag(6, "ConcreteFlag", &[]),
        tag(7, "LocalDeltaType", &[PrintMap(&[(0, "Absolute"), (1, "Relative")])]),
        tag(8, "DeltaXY", &[Format("int32u[2]")]),
    ],
    ..TableDef::binary("MNG::CloneObject")
};

/// MNG DEFI chunk.
pub static DEFINE_OBJECT: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ObjectID", &[Format("int16u")]),
        tag(2, "DoNotShow", &[]),
        tag(3, "ConcreteFlag", &[]),
        tag(4, "XYLocation", &[Format("int32u[2]")]),
        tag(12, "ClippingBoundary", &[Format("int32u[4]")]),
    ],
    ..TableDef::binary("MNG::DefineObject")
};

/// MNG DHDR chunk.
pub static DELTA_PNG_HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ObjectID", &[Format("int16u")]),
        tag(2, "ImageType", &[PrintMap(&[(0, "Unspecified"), (1, "PNG"), (2, "JNG")])]),
        tag(3, "DeltaType", &[PrintMap(&[
            (0, "Full Replacement"),
            (1, "Pixel Addition"),
            (2, "Alpha Addition"),
            (3, "Color Addition"),
            (4, "Pixel Replacement"),
            (5, "Alpha Replacement"),
            (6, "Color Replacement"),
            (7, "No Change"),
        ])]),
        tag(4, "BlockSize", &[Format("int32u[2]")]),
        tag(12, "BlockLocation", &[Format("int32u[2]")]),
    ],
    ..TableDef::binary("MNG::DeltaPNGHeader")
};

/// MNG eXPI chunk.
pub static EXPORT_IMAGE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(0, "SnapshotID", &[Format("int16u")]), tag(2, "SnapshotName", &[Format("string")])],
    ..TableDef::binary("MNG::ExportImage")
};

/// MNG fPRI chunk.
pub static FRAME_PRIORITY: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(0, "DeltaType", &[PrintMap(&[(0, "Absolute"), (1, "Relative")])]), tag(2, "Priority", &[])],
    ..TableDef::binary("MNG::FramePriority")
};

/// JNG JHDR chunk.
pub static JNG_HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ImageWidth", &[Format("int32u")]),
        tag(4, "ImageHeight", &[Format("int32u")]),
        tag(8, "ColorType", &[PrintMap(&[(8, "Gray"), (10, "Color"), (12, "Gray Alpha"), (14, "Color Alpha")])]),
        tag(9, "BitDepth", &[]),
        tag(10, "Compression", &[PrintMap(&[(8, "Huffman-coded baseline JPEG")])]),
        tag(11, "Interlace", &[PrintMap(&[(0, "Sequential"), (8, "Progressive")])]),
        tag(12, "AlphaBitDepth", &[]),
        tag(13, "AlphaCompression", &[PrintMap(&[(0, "MNG Grayscale IDAT"), (8, "JNG 8-bit Grayscale JDAA")])]),
        tag(14, "AlphaFilter", &[PrintMap(&[(0, "Adaptive MNG (N/A for JPEG)")])]),
        tag(15, "AlphaInterlace", &[PrintMap(&[(0, "Noninterlaced")])]),
    ],
    ..TableDef::binary("MNG::JNGHeader")
};

/// MNG LOOP chunk.
pub static LOOP: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "NestLevel", &[]),
        tag(1, "IterationCount", &[Format("int32u")]),
        tag(5, "TerminationCondition", &[PrintMap(&[
            (0, "Deterministic, not cacheable"),
            (1, "Decoder discretion, not cacheable"),
            (2, "User discretion, not cacheable"),
            (3, "External signal, not cacheable"),
            (4, "Deterministic, cacheable"),
            (5, "Decoder discretion, cacheable"),
            (6, "User discretion, cacheable"),
            (7, "External signal, cacheable"),
        ])]),
        tag(6, "IterationMinMax", &[Format("int32u[2]")]),
        tag(14, "SignalNumber", &[Format("int32u")]),
    ],
    ..TableDef::binary("MNG::Loop")
};

/// MNG MHDR chunk.
pub static MNG_HEADER: TableDef = TableDef {
    groups: ["", "", "Image"],
    format: "int32u",
    tags: &[
        tag(0, "ImageWidth", &[]),
        tag(1, "ImageHeight", &[]),
        tag(2, "TicksPerSecond", &[]),
        tag(3, "NominalLayerCount", &[]),
        tag(4, "NominalFrameCount", &[]),
        tag(5, "NominalPlayTime", &[]),
        tag(6, "SimplicityProfile", &[PrintConv(|v, _| sprintf!("0x%.8x", v))]),
    ],
    ..TableDef::binary("MNG::MNGHeader")
};

pub static MAG_METHOD: Names = &[
    (0, "No Magnification"),
    (1, "Pixel Replication"),
    (2, "Linear Interpolation"),
    (3, "Closest Pixel"),
    (4, "Color Linear Interpolation and Alpha Closest Pixel"),
    (5, "Color Closest Pixel and Alpha Linear Interpolation"),
];

/// MNG MAGN chunk.
pub static MAGNIFY_OBJECT: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "FirstObjectID", &[Format("int16u")]),
        tag(2, "LastObjectID", &[Format("int16u")]),
        tag(4, "XMethod", &[PrintMap(MAG_METHOD)]),
        tag(5, "XMag", &[Format("int16u")]),
        tag(7, "YMag", &[Format("int16u")]),
        tag(9, "LeftMag", &[Format("int16u")]),
        tag(11, "RightMag", &[Format("int16u")]),
        tag(13, "TopMag", &[Format("int16u")]),
        tag(15, "BottomMag", &[Format("int16u")]),
        tag(17, "YMethod", &[PrintMap(MAG_METHOD)]),
    ],
    ..TableDef::binary("MNG::MagnifyObject")
};

/// MNG chunks.
pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("BACK", "Background", &[SubTable(&BACKGROUND)]),
        key("BASI", "BasisObject", &[SubTable(&BASIS_OBJECT)]),
        key("CLIP", "ClipObjects", &[SubTable(&CLIP_OBJECTS)]),
        key("CLON", "CloneObject", &[SubTable(&CLONE_OBJECT)]),
        key("DBYK", "DropByKeyword", &[Binary]),
        key("DEFI", "DefineObject", &[SubTable(&DEFINE_OBJECT)]),
        key("DHDR", "DeltaPNGHeader", &[SubTable(&DELTA_PNG_HEADER)]),
        key("DISC", "DiscardObjects", &[ValueConv(|v, _| unpack("n*", v).join(" "))]),
        key("DROP", "DropChunks", &[ValueConv(|v, _| re!("....").find_all(v).join(" "))]),
        key("FRAM", "Frame", &[Binary]),
        key("JHDR", "JNGHeader", &[SubTable(&JNG_HEADER)]),
        key("LOOP", "Loop", &[SubTable(&LOOP)]),
        key("MAGN", "MagnifyObject", &[SubTable(&MAGNIFY_OBJECT)]),
        key("MHDR", "MNGHeader", &[SubTable(&MNG_HEADER)]),
        key("MOVE", "MoveObjects", &[SubTable(&MOVE_OBJECTS)]),
        key("ORDR", "OrderingRestrictions", &[Binary]),
        key("PAST", "PasteImage", &[SubTable(&PASTE_IMAGE)]),
        key("PPLT", "PartialPalette", &[Binary]),
        key("PROM", "PromoteParent", &[SubTable(&PROMOTE_PARENT)]),
        key("SAVE", "SaveObjects", &[Binary]),
        key("SEEK", "SeekPoint", &[ValueConv(|v, _| re!(r"(?s)\x00.*").replace(v, ""))]),
        key("SHOW", "ShowObjects", &[SubTable(&SHOW_OBJECTS)]),
        key("TERM", "TerminationAction", &[SubTable(&TERMINATION_ACTION)]),
        key("eXPi", "ExportImage", &[SubTable(&EXPORT_IMAGE)]),
        key("fPRI", "FramePriority", &[SubTable(&FRAME_PRIORITY)]),
        key("nEED", "ResourcesNeeded", &[Binary]),
        key("pHYg", "GlobalPixelSize", &[SubTable(&png::PHYSICAL_PIXEL)]),
    ],
    ..TableDef::new("MNG::Main")
};

/// MNG MOVE chunk.
pub static MOVE_OBJECTS: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "FirstObject", &[Format("int16u")]),
        tag(2, "LastObject", &[Format("int16u")]),
        tag(4, "DeltaType", &[PrintMap(&[(0, "Absolute"), (1, "Relative")])]),
        tag(5, "DeltaXY", &[Format("int32u[2]")]),
    ],
    ..TableDef::binary("MNG::MoveObjects")
};

/// MNG PAST chunk.
pub static PASTE_IMAGE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "DestinationID", &[Format("int16u")]),
        tag(2, "TargetDeltaType", &[PrintMap(&[(0, "Absolute"), (1, "Relative")])]),
        tag(3, "TargetXY", &[Format("int32u[2]")]),
        tag(11, "SourceID", &[Format("int16u")]),
        tag(13, "CompositionMode", &[PrintMap(&[(0, "Over"), (1, "Replace"), (2, "Under")])]),
        tag(14, "Orientation", &[PrintMap(&[
            (0, "Same as source"),
            (2, "Flipped left-right, then up-down"),
            (4, "Flipped left-right"),
            (6, "Flipped up-down"),
            (8, "Tiled"),
        ])]),
        tag(15, "OffsetOrigin", &[PrintMap(&[(0, "Desination Origin"), (1, "Target Origin")])]),
        tag(16, "OffsetXY", &[Format("int32u[2]")]),
        tag(24, "BoundaryOrigin", &[PrintMap(&[(0, "Desination Origin"), (1, "Target Origin")])]),
        tag(25, "PastClippingBoundary", &[Format("int32u[4]")]),
    ],
    ..TableDef::binary("MNG::PasteImage")
};

/// MNG PROM chunk.
pub static PROMOTE_PARENT: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "NewColorType", &[]),
        tag(1, "NewBitDepth", &[]),
        tag(2, "FillMethod", &[PrintMap(&[(0, "Bit Replication"), (1, "Zero Fill")])]),
    ],
    ..TableDef::binary("MNG::PromoteParent")
};

/// MNG SHOW chunk.
pub static SHOW_OBJECTS: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "FirstObject", &[Format("int16u")]),
        tag(2, "LastObject", &[Format("int16u")]),
        tag(4, "ShowMode", &[]),
    ],
    ..TableDef::binary("MNG::ShowObjects")
};

/// MNG TERM chunk.
pub static TERMINATION_ACTION: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "TerminationAction", &[PrintMap(&[
            (0, "Show Last Frame"),
            (1, "Display Nothing"),
            (2, "Show First Frame"),
            (3, "Repeat Sequence"),
        ])]),
        tag(1, "IterationEndAction", &[PrintMap(&[
            (0, "Show Last Frame"),
            (1, "Display Nothing"),
            (2, "Show First Frame"),
        ])]),
        tag(2, "Delay", &[Format("int32u")]),
        tag(6, "IterationMax", &[Format("int32u")]),
    ],
    ..TableDef::binary("MNG::TerminationAction")
};
