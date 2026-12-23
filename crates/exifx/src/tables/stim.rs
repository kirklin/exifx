// SPDX-License-Identifier: GPL-3.0-or-later
//! Definitions for Stereo Still Image tags.

use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Crop offset X tags.
pub static CROP_X: TableDef = TableDef {
    groups: ["Stim", "Stim", "Image"],
    tags: &[
        tag(0, "CropXCommonOffset", &[
            Format("int16u"),
            PrintMap(&[(0, "Common Offset Setting"), (1, "Individual Offset Setting")]),
        ]),
        tag(2, "CropXViewpointNumber", &[]),
        tag(3, "CropXOffset", &[Format("int32s")]),
        tag(7, "CropXViewpointNumber2", &[]),
        tag(8, "CropXOffset2", &[Format("int32s")]),
    ],
    ..TableDef::binary("Stim::CropX")
};

/// Crop offset Y tags.
pub static CROP_Y: TableDef = TableDef {
    groups: ["Stim", "Stim", "Image"],
    tags: &[
        tag(0, "CropYCommonOffset", &[
            Format("int16u"),
            PrintMap(&[(0, "Common Offset Setting"), (1, "Individual Offset Setting")]),
        ]),
        tag(2, "CropYViewpointNumber", &[]),
        tag(3, "CropYOffset", &[Format("int32s")]),
        tag(7, "CropYViewpointNumber2", &[]),
        tag(8, "CropYOffset2", &[Format("int32s")]),
    ],
    ..TableDef::binary("Stim::CropY")
};

/// Tags found in APP3 Stim segment in JPEG images.
pub static MAIN: TableDef = TableDef {
    groups: ["Stim", "Stim", "Image"],
    tags: &[
        tag(0x0000, "StimVersion", &[]),
        tag(0x0001, "ApplicationData", &[Binary]),
        tag(0x0002, "ImageArrangement", &[PrintMap(&[(0, "Parallel View Alignment"), (1, "Cross View Alignment")])]),
        tag(0x0003, "ImageRotation", &[PrintMap(&[(1, "None")])]),
        tag(0x0004, "ScalingFactor", &[]),
        tag(0x0005, "CropXSize", &[]),
        tag(0x0006, "CropYSize", &[]),
        tag(0x0007, "CropX", &[SubTable(&CROP_X)]),
        tag(0x0008, "CropY", &[SubTable(&CROP_Y)]),
        tag(0x0009, "ViewType", &[PrintMap(&[(0, "No Pop-up Effect"), (1, "Pop-up Effect")])]),
        tag(0x000a, "RepresentativeImage", &[PrintMap(&[(0, "Left Viewpoint"), (1, "Right Viewpoint")])]),
        tag(0x000b, "ConvergenceBaseImage", &[PrintMap(&[
            (0, "Left Viewpoint"),
            (1, "Right Viewpoint"),
            (255, "Equivalent for Both Viewpoints"),
        ])]),
        tag(0x000c, "AssumedDisplaySize", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x000d, "AssumedDistanceView", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x000e, "RepresentativeDisparityNear", &[]),
        tag(0x000f, "RepresentativeDisparityFar", &[]),
        tag(0x0010, "InitialDisplayEffect", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0011, "ConvergenceDistance", &[PrintConv(|v, _| {
            if v.truthy() { cat![v, " mm"] } else { "inf".into() }
        })]),
        tag(0x0012, "CameraArrangementInterval", &[PrintConv(|v, _| cat![v, " mm"])]),
        tag(0x0013, "ShootingCount", &[]),
    ],
    ..TableDef::new("Stim::Main")
};
