// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Multi-Picture Format information.

use super::def::{key, tag, Conv, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::mpf::{extract_mp_images, process_mp_image_list};
use crate::value::*;

/// Extract MP Images as composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Preview"],
    tags: &[key("MPImage", "", &[
        Require(&[(0, "MPImageStart"), (1, "MPImageLength"), (2, "MPImageType")]),
        RawConv(|v, cx| {
            cx.use_groups_of(v);
            extract_mp_images(cx);
            Undef
        }),
    ])],
    ..TableDef::new("MPF::Composite")
};

/// Tags found in MPImage structure.
pub static MP_IMAGE: TableDef = TableDef {
    groups: ["MPF", "MPImage", "Image"],
    tags: &[
        tag(4, "MPImageLength", &[Format("int32u")]),
        tag(8, "MPImageStart", &[Format("int32u"), IsOffsetIf(|v, _| v.clone())]),
        tag(12, "DependentImage1EntryNumber", &[Format("int16u")]),
        tag(14, "DependentImage2EntryNumber", &[Format("int16u")]),
        key("0.1", "MPImageFlags", &[
            Format("int32u"),
            Mask(0xf8000000),
            PrintBits(&[(2, "Representative image"), (3, "Dependent child image"), (4, "Dependent parent image")]),
        ]),
        key("0.2", "MPImageFormat", &[Format("int32u"), Mask(0x7000000), PrintMap(&[(0, "JPEG")])]),
        key("0.3", "MPImageType", &[
            Format("int32u"),
            Mask(0xffffff),
            PrintHex,
            PrintMap(&[
                (0, "Undefined"),
                (0x10001, "Large Thumbnail (VGA equivalent)"),
                (0x10002, "Large Thumbnail (full HD equivalent)"),
                (0x10003, "Large Thumbnail (4K equivalent)"),
                (0x10004, "Large Thumbnail (8K equivalent)"),
                (0x10005, "Large Thumbnail (16K equivalent)"),
                (0x20001, "Multi-frame Panorama"),
                (0x20002, "Multi-frame Disparity"),
                (0x20003, "Multi-angle"),
                (0x30000, "Baseline MP Primary Image"),
                (0x40000, "Original Preservation Image"),
                (0x50000, "Gain Map Image"),
            ]),
        ]),
    ],
    ..TableDef::binary("MPF::MPImage")
};

/// Tags found in APP2 MPF segment in JPEG images.
pub static MAIN: TableDef = TableDef {
    groups: ["MPF", "MPF0", "Image"],
    tags: &[
        tag(0xb000, "MPFVersion", &[]),
        tag(0xb001, "NumberOfImages", &[]),
        tag(0xb002, "MPImageList", &[SubDirectory(&SubDir {
            process: Some(process_mp_image_list),
            ..SubDir::of(&MP_IMAGE)
        })]),
        tag(0xb003, "ImageUIDList", &[Binary]),
        tag(0xb004, "TotalFrames", &[]),
        tag(0xb101, "MPIndividualNum", &[]),
        tag(0xb201, "PanOrientation", &[
            ValueConv(|v, _| unpack("C*", pack!("N", v)).join(" ")),
            PrintHex,
            PrintConvs(&[
                Conv::Func(|v, _| cat![v, " rows"]),
                Conv::Func(|v, _| cat![v, " columns"]),
                Conv::Map(&[
                    (0, "[unused]"),
                    (1, "Start at top right"),
                    (2, "Start at top left"),
                    (3, "Start at bottom left"),
                    (4, "Start at bottom right"),
                ]),
                Conv::Map(&[
                    (1, "Left to right"),
                    (2, "Right to left"),
                    (3, "Top to bottom"),
                    (4, "Bottom to top"),
                    (0x10, "Clockwise"),
                    (0x20, "Counter clockwise"),
                    (0x30, "Zigzag (row start)"),
                    (0x40, "Zigzag (column start)"),
                ]),
            ]),
        ]),
        tag(0xb202, "PanOverlapH", &[]),
        tag(0xb203, "PanOverlapV", &[]),
        tag(0xb204, "BaseViewpointNum", &[]),
        tag(0xb205, "ConvergenceAngle", &[]),
        tag(0xb206, "BaselineLength", &[]),
        tag(0xb207, "VerticalDivergence", &[]),
        tag(0xb208, "AxisDistanceX", &[]),
        tag(0xb209, "AxisDistanceY", &[]),
        tag(0xb20a, "AxisDistanceZ", &[]),
        tag(0xb20b, "YawAngle", &[]),
        tag(0xb20c, "PitchAngle", &[]),
        tag(0xb20d, "RollAngle", &[]),
    ],
    ..TableDef::new("MPF::Main")
};
