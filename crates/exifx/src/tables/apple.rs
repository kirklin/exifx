// SPDX-License-Identifier: GPL-3.0-or-later
//! Apple EXIF maker notes tags.

use super::def::{key, tag, TableDef};
use super::def::Attr::*;
use crate::formats::apple::convert_plist;
use crate::formats::plist::process_binary_plist_dir;
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Apple composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Camera"],
    tags: &[key("RunTimeSincePowerUp", "", &[
        Require(&[(0, "Apple:RunTimeValue"), (1, "Apple:RunTimeScale")]),
        ValueConv(|_, cx| if cx.val[1].truthy() { &cx.val[0] / &cx.val[1] } else { Undef }),
        PrintConv(|v, _| duration(v)),
    ])],
    ..TableDef::new("Apple::Composite")
};

/// Apple iPhone metadata.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0001, "MakerNoteVersion", &[Writable("int32s")]),
        tag(0x0002, "AEMatrix", &[Unknown, ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x0003, "RunTime", &[SubTable(&RUN_TIME)]),
        tag(0x0004, "AEStable", &[Writable("int32s"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0005, "AETarget", &[Writable("int32s")]),
        tag(0x0006, "AEAverage", &[Writable("int32s")]),
        tag(0x0007, "AFStable", &[Writable("int32s"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x0008, "AccelerationVector", &[Group2("Camera"), Count(3), Writable("rational64s")]),
        tag(0x000a, "HDRImageType", &[Writable("int32s"), PrintMap(&[(3, "HDR Image"), (4, "Original Image")])]),
        tag(0x000b, "BurstUUID", &[Writable("string")]),
        tag(0x000c, "FocusDistanceRange", &[
            Count(2),
            Writable("rational64s"),
            PrintConv(|v, _| {
                let a = v.words();
                sprintf!("%.2f - %.2f m", if num_le(&a[0], &a[1]) { a } else { a.reversed() })
            }),
            PrintConvInv(|v, _| {
                let v = re!(" - ").replace(v, " ");
                re!(" ?m$").replace(&v, "")
            }),
        ]),
        tag(0x000f, "OISMode", &[Writable("int32s")]),
        tag(0x0011, "ContentIdentifier", &[Writable("string")]),
        tag(0x0014, "ImageCaptureType", &[
            Writable("int32s"),
            PrintMap(&[(1, "ProRAW"), (2, "Portrait"), (10, "Photo"), (11, "Manual Focus"), (12, "Scene")]),
        ]),
        tag(0x0015, "ImageUniqueID", &[Writable("string")]),
        tag(0x0017, "LivePhotoVideoIndex", &[]),
        tag(0x0019, "ImageProcessingFlags", &[Unknown, Writable("int32s"), PrintBits(&[])]),
        tag(0x001a, "QualityHint", &[Unknown, Writable("string")]),
        tag(0x001d, "LuminanceNoiseAmplitude", &[Writable("rational64s")]),
        tag(0x001f, "PhotosAppFeatureFlags", &[Writable("int32s")]),
        tag(0x0020, "ImageCaptureRequestID", &[Unknown, Writable("string")]),
        tag(0x0021, "HDRHeadroom", &[Writable("rational64s")]),
        tag(0x0023, "AFPerformance", &[
            Count(2),
            Writable("int32s"),
            PrintConv(|v, _| {
                let a = v.words();
                sprintf!("%d %d %d", a[0], &a[1] >> 28, &a[1] & 0xfffffff)
            }),
            PrintConvInv(|v, _| {
                let a = v.words();
                sprintf!("%d %d", a[0], (&a[1] << 28) + &a[2])
            }),
        ]),
        tag(0x0025, "SceneFlags", &[Unknown, Writable("int32s"), PrintBits(&[])]),
        tag(0x0026, "SignalToNoiseRatioType", &[Unknown, Writable("int32s")]),
        tag(0x0027, "SignalToNoiseRatio", &[Writable("rational64s")]),
        tag(0x002b, "PhotoIdentifier", &[Writable("string")]),
        tag(0x002d, "ColorTemperature", &[Writable("int32s")]),
        tag(0x002e, "CameraType", &[
            Writable("int32s"),
            PrintMap(&[(0, "Back Wide Angle"), (1, "Back Normal"), (6, "Front")]),
        ]),
        tag(0x002f, "FocusPosition", &[Writable("int32s")]),
        tag(0x0030, "HDRGain", &[Writable("rational64s")]),
        tag(0x0038, "AFMeasuredDepth", &[Writable("int32s")]),
        tag(0x003d, "AFConfidence", &[Writable("int32s")]),
        tag(0x003e, "ColorCorrectionMatrix", &[Unknown, ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x003f, "GreenGhostMitigationStatus", &[Unknown, Writable("int32s")]),
        tag(0x0040, "SemanticStyle", &[ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x0041, "SemanticStyleRenderingVer", &[ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x0042, "SemanticStylePreset", &[ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x004e, "Apple_0x004e", &[Unknown, ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x004f, "Apple_0x004f", &[Unknown, ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x0054, "Apple_0x0054", &[Unknown, ValueConv(|v, cx| convert_plist(cx, v))]),
        tag(0x005a, "Apple_0x005a", &[Unknown, ValueConv(|v, cx| convert_plist(cx, v))]),
    ],
    ..TableDef::new("Apple::Main")
};

/// PLIST-format CMTime structure (CMTime.
pub static RUN_TIME: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_binary_plist_dir),
    tags: &[
        key("epoch", "RunTimeEpoch", &[]),
        key("flags", "RunTimeFlags", &[PrintBits(&[
            (0, "Valid"),
            (1, "Has been rounded"),
            (2, "Positive infinity"),
            (3, "Negative infinity"),
            (4, "Indefinite"),
        ])]),
        key("timescale", "RunTimeScale", &[]),
        key("value", "RunTimeValue", &[]),
    ],
    ..TableDef::new("Apple::RunTime")
};
