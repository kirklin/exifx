// SPDX-License-Identifier: GPL-3.0-or-later
//! Sanyo EXIF maker notes tags.

use super::print_im;
use super::def::{choice, id, info, tag, Base, Names, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::exif::{print_exposure_time, print_fraction};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};

/// Face detection information.
pub static FACE_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "FacesDetected", &[]), tag(4, "FacePosition", &[Format("int32u[4]")])],
    ..TableDef::binary_rw("Sanyo::FaceInfo")
};

/// Tags in Sanyo MOV videos (similar information in Kodak,Minolta,Nikon,Olympus,Pentax and Sanyo videos)
pub static MOV: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "Make", &[Format("string[24]")]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[8]")]),
        tag(38, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(42, "FNumber", &[Format("int32u"), ValueConv(|v, _| v / 10), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(50, "ExposureCompensation", &[
            Format("int32s"),
            ValueConv(|v, _| v / 10),
            PrintConv(|v, _| print_fraction(v)),
        ]),
        tag(68, "WhiteBalance", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Auto"),
                (1, "Daylight"),
                (2, "Shade"),
                (3, "Fluorescent"),
                (4, "Tungsten"),
                (5, "Manual"),
            ]),
        ]),
        tag(72, "FocalLength", &[
            Format("int32u"),
            ValueConv(|v, _| v / 10),
            PrintConv(|v, _| sprintf!("%.1f mm", v)),
        ]),
    ],
    ..TableDef::binary("Sanyo::MOV")
};

/// Tags in Sanyo MP4 videos --> very similar to Samsung MP4 information (there is still a lot more information here
/// that could be decoded!)
pub static MP4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "Make", &[Format("string[5]"), PrintConv(|v, _| v.lc().ucfirst())]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[8]")]),
        tag(50, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(58, "ExposureCompensation", &[
            Format("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
        ]),
        tag(106, "ISO", &[Format("int32u")]),
        tag(209, "Software", &[
            Format("undef[32]"),
            RawConv(|v, cx| {
                if !v.starts_with("SANYO") {
                    return Undef;
                }
                let v = v.tr("\0", "", "d");
                cx.set("SanyoSledder0xd1", 1);
                v
            }),
        ]),
        tag(210, "Software", &[
            Format("undef[32]"),
            RawConv(|v, cx| {
                if !v.starts_with("SANYO") {
                    return Undef;
                }
                let v = v.tr("\0", "", "d");
                cx.set("SanyoSledder0xd2", 1);
                v
            }),
        ]),
        tag(241, "Thumbnail", &[
            Condition(|cx| cx.get("SanyoSledder0xd1").truthy()),
            SubDirectory(&SubDir { base: Some(Base::Start(0)), ..SubDir::of(&THUMBNAIL) }),
        ]),
        tag(242, "Thumbnail", &[
            Condition(|cx| cx.get("SanyoSledder0xd2").truthy()),
            SubDirectory(&SubDir { base: Some(Base::Start(0)), ..SubDir::of(&THUMBNAIL) }),
        ]),
    ],
    ..TableDef::binary("Sanyo::MP4")
};

pub static OFF_ON: Names = &[(0, "Off"), (1, "On")];

pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x00ff, "MakerNoteOffset", &[Writable("int32u")]),
        tag(0x0100, "SanyoThumbnail", &[
            Group2("Preview"),
            Writable("undef"),
            WriteCheck(|v, cx| cx.check_image(v)),
            RawConv(|v, cx| cx.valid_image(v)),
        ]),
        tag(0x0200, "SpecialMode", &[Count(3), Writable("int32u")]),
        tag(0x0201, "SanyoQuality", &[
            Writable("int16u"),
            PrintHex,
            PrintMap(&[
                (0, "Normal/Very Low"),
                (1, "Normal/Low"),
                (2, "Normal/Medium Low"),
                (3, "Normal/Medium"),
                (4, "Normal/Medium High"),
                (5, "Normal/High"),
                (6, "Normal/Very High"),
                (7, "Normal/Super High"),
                (0x100, "Fine/Very Low"),
                (0x101, "Fine/Low"),
                (0x102, "Fine/Medium Low"),
                (0x103, "Fine/Medium"),
                (0x104, "Fine/Medium High"),
                (0x105, "Fine/High"),
                (0x106, "Fine/Very High"),
                (0x107, "Fine/Super High"),
                (0x200, "Super Fine/Very Low"),
                (0x201, "Super Fine/Low"),
                (0x202, "Super Fine/Medium Low"),
                (0x203, "Super Fine/Medium"),
                (0x204, "Super Fine/Medium High"),
                (0x205, "Super Fine/High"),
                (0x206, "Super Fine/Very High"),
                (0x207, "Super Fine/Super High"),
            ]),
        ]),
        tag(0x0202, "Macro", &[
            Writable("int16u"),
            PrintMap(&[(0, "Normal"), (1, "Macro"), (2, "View"), (3, "Manual")]),
        ]),
        tag(0x0204, "DigitalZoom", &[Writable("rational64u")]),
        tag(0x0207, "SoftwareVersion", &[]),
        tag(0x0208, "PictInfo", &[]),
        tag(0x0209, "CameraID", &[]),
        tag(0x020e, "SequentialShot", &[
            Writable("int16u"),
            PrintMap(&[(0, "None"), (1, "Standard"), (2, "Best"), (3, "Adjust Exposure")]),
        ]),
        tag(0x020f, "WideRange", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0210, "ColorAdjustmentMode", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0213, "QuickShot", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0214, "SelfTimer", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0216, "VoiceMemo", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0217, "RecordShutterRelease", &[
            Writable("int16u"),
            PrintMap(&[(0, "Record while down"), (1, "Press start, press stop")]),
        ]),
        tag(0x0218, "FlickerReduce", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x0219, "OpticalZoomOn", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x021b, "DigitalZoomOn", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x021d, "LightSourceSpecial", &[Writable("int16u"), PrintMap(OFF_ON)]),
        tag(0x021e, "Resaved", &[Writable("int16u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
        tag(0x021f, "SceneSelect", &[
            Writable("int16u"),
            PrintMap(&[(0, "Off"), (1, "Sport"), (2, "TV"), (3, "Night"), (4, "User 1"), (5, "User 2"), (6, "Lamp")]),
        ]),
        choice(id(0x0223), &[
            info("ManualFocusDistance", &[DataCondition(|cx| cx.format == "rational64u"), Writable("rational64u")]),
            info("FaceInfo", &[SubTable(&FACE_INFO)]),
        ]),
        tag(0x0224, "SequenceShotInterval", &[
            Writable("int16u"),
            PrintMap(&[(0, "5 frames/s"), (1, "10 frames/s"), (2, "15 frames/s"), (3, "20 frames/s")]),
        ]),
        tag(0x0225, "FlashMode", &[
            Writable("int16u"),
            PrintMap(&[(0, "Auto"), (1, "Force"), (2, "Disabled"), (3, "Red eye")]),
        ]),
        tag(0x0e00, "PrintIM", &[Description("Print Image Matching"), NotWritable, SubTable(&print_im::MAIN)]),
        tag(0x0f00, "DataDump", &[Binary, NotWritable]),
    ],
    ..TableDef::new("Sanyo::Main")
};

/// Thumbnail image information found in MP4 videos (similar in Olympus,Samsung,Sanyo)
pub static THUMBNAIL: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(1, "ThumbnailWidth", &[]),
        tag(2, "ThumbnailHeight", &[]),
        tag(3, "ThumbnailLength", &[]),
        tag(4, "ThumbnailOffset", &[IsOffset]),
    ],
    ..TableDef::binary("Sanyo::Thumbnail")
};
