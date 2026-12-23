// SPDX-License-Identifier: GPL-3.0-or-later
//! Samsung EXIF maker notes tags.

use super::{nikon, print_date, Cx};
use super::def::{choice, id, info, key, tag, text_id, Base, Conv, Data, Names, Start, SubDir, TableDef};
use super::def::Attr::*;
use crate::engine::ExifTool;
use crate::formats::exif::print_exposure_time;
use crate::formats::json::process_json;
use crate::formats::samsung::{
    crypt, process_info, process_samsung_dir, process_samsung_ifd, process_samsung_meta, write_stmn,
};
use crate::formats::samsung::Salt::{Add, Sub};
use crate::value::*;
use crate::write::exif::{check_exif, write_exif};
use crate::write::tiff::make_tiff_header;

/// Information extracted from "ssuniqueid\0" APP5.
pub static APP5: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[key("ssuniqueid", "UniqueID", &[ValueConv(|v, _| unpack1("H*", v))])],
    ..TableDef::new("Samsung::APP5")
};

pub static CLIP_INFO: TableDef = TableDef {
    groups: ["JSON", "", "Image"],
    process: Some(process_json),
    tags: &[
        key("mCenterX", "ClipCenterX", &[]),
        key("mCenterY", "ClipCenterY", &[]),
        key("mHFlip", "ClipHFlip", &[]),
        key("mHFlipEffect", "ClipHFlipEffect", &[]),
        key("mHeight", "ClipHeight", &[]),
        key("mHozPerspective", "ClipHozPerspective", &[]),
        key("mRotate", "ClipRotate", &[]),
        key("mRotateEffect", "ClipRotateEffect", &[]),
        key("mRotation", "ClipRotation", &[]),
        key("mRotationEffect", "ClipRotationEffect", &[]),
        key("mVFlip", "ClipVFlip", &[]),
        key("mVFlipEffect", "ClipVFlipEffect", &[]),
        key("mVerPerspective", "ClipVerPerspective", &[]),
        key("mWidth", "ClipWidth", &[]),
    ],
    ..TableDef::new("Samsung::ClipInfo")
};

/// Samsung composite tags.
pub static COMPOSITE: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        key("DepthMapTiff", "", &[
            Require(&[(0, "DepthMapData"), (1, "DepthMapWidth"), (2, "DepthMapHeight")]),
            ValueConv(|_, cx| {
                let image = cx.val[0].target();
                if num_ne(image.len() as i64, &cx.val[1] * &cx.val[2]) {
                    return Undef;
                }
                let header = make_tiff_header(cx.val[1].to_int(), cx.val[2].to_int(), 1, 8, None, None);
                binary(cat![header, image])
            }),
        ]),
        key("SingleShotDepthMapTiff", "", &[
            Require(&[(0, "SingleShotDepthMap"), (1, "SegWidth"), (2, "SegHeight")]),
            ValueConv(|_, cx| {
                let image = cx.val[0].target();
                if num_ne(image.len() as i64, &cx.val[1] * &cx.val[2]) {
                    return Undef;
                }
                let header = make_tiff_header(cx.val[1].to_int(), cx.val[2].to_int(), 1, 8, None, None);
                binary(cat![header, image])
            }),
        ]),
        key("WB_RGGBLevels", "", &[
            Require(&[(0, "WB_RGGBLevelsUncorrected"), (1, "WB_RGGBLevelsBlack")]),
            ValueConv(|_, cx| {
                let (levels, black) = (cx.val[0].words(), cx.val[1].words());
                (0..levels.len()).map(|i| &levels[i] - &black[i]).collect::<Values>().join(" ")
            }),
        ]),
    ],
    ..TableDef::new("Samsung::Composite")
};

/// DualShot Extra Info.
pub static DUAL_SHOT_EXTRA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(8, "DualShotDummy", &[Hidden, Format("undef[64]"), Hook(find_depth_map), RawConv(|_, _| Undef)]),
        tag(16, "DepthMapWidth", &[Condition(|cx| cx.get("DepthMapTagPos").truthy())]),
        tag(17, "DepthMapHeight", &[Condition(|cx| cx.get("DepthMapTagPos").truthy())]),
    ],
    ..TableDef::binary("Samsung::DualShotExtra")
};

pub static EFFECT_INFO: TableDef = TableDef {
    groups: ["JSON", "", "Image"],
    process: Some(process_json),
    tags: &[key("alphaValue", "", &[]), key("filterIndication", "", &[]), key("filterType", "", &[])],
    ..TableDef::new("Samsung::EffectInfo")
};

pub static IFD: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_samsung_ifd),
    tags: &[],
    ..TableDef::new("Samsung::IFD")
};

/// INFO tags in Samsung MP4 videos.
pub static INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    process: Some(process_info),
    tags: &[key("EFCT", "Effect", &[]), key("QLTY", "Quality", &[])],
    ..TableDef::new("Samsung::INFO")
};

/// Samsung MP4 TAGS information --> very similar to Sanyo MP4 information.
pub static MP4: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "Make", &[Format("string[24]"), PrintConv(|v, _| v.lc().ucfirst())]),
        tag(24, "Model", &[Description("Camera Model Name"), Format("string[16]")]),
        tag(46, "ExposureTime", &[
            Format("int32u"),
            ValueConv(|v, _| if v.truthy() { 10 / v } else { 0.into() }),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        tag(50, "FNumber", &[Format("rational64u"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(58, "ExposureCompensation", &[
            Format("rational64s"),
            PrintConv(|v, _| if v.truthy() { sprintf!("%+.1f", v) } else { 0.into() }),
        ]),
        tag(106, "ISO", &[Format("int32u")]),
        tag(125, "Software", &[
            Format("string[32]"),
            RawConv(|v, cx| {
                if !v.starts_with("SAMSUNG") {
                    return Undef;
                }
                cx.set("SamsungMP4", 1);
                v.clone()
            }),
        ]),
        tag(244, "Thumbnail", &[
            Condition(|cx| cx.get("SamsungMP4").truthy()),
            SubDirectory(&SubDir { base: Some(Base::Start(0)), ..SubDir::of(&THUMBNAIL) }),
        ]),
    ],
    ..TableDef::binary("Samsung::MP4")
};

/// Samsung "STMN" maker notes.
pub static MAIN: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    write: Some(write_stmn),
    check: Some(ExifTool::check_binary_data),
    format: "int32u",
    writable: "1",
    first_entry: Some(0),
    is_offset: &[id(2)],
    is_sub_dir: &[id(11)],
    tags: &[
        tag(0, "MakerNoteVersion", &[Format("undef[8]")]),
        tag(2, "PreviewImageStart", &[
            Protected(2),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            Set("IsOffset", Data::Int(3)),
            OffsetPair(3),
        ]),
        tag(3, "PreviewImageLength", &[
            Protected(2),
            WriteGroup("MakerNotes"),
            DataTag("PreviewImage"),
            OffsetPair(2),
        ]),
        tag(11, "SamsungIFD", &[
            DataCondition(|cx| re!(r"^[^\x00]\x00\x00\x00").is_match(cx.data)),
            FormatOf("undef", |cx| Value::from(cx.size - 44)),
            SubTable(&IFD),
        ]),
    ],
    ..TableDef::binary("Samsung::Main")
};

/// Orientation information.
pub static ORIENTATION_INFO: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "rational64s",
    writable: "1",
    first_entry: Some(0),
    tags: &[tag(0, "YawAngle", &[Unknown]), tag(1, "PitchAngle", &[]), tag(2, "RollAngle", &[])],
    ..TableDef::binary_rw("Samsung::OrientationInfo")
};

pub static P_EG_INFO: TableDef = TableDef {
    groups: ["JSON", "", "Image"],
    process: Some(process_json),
    tags: &[key("connectorType", "", &[]), key("genImageVersion", "", &[])],
    ..TableDef::new("Samsung::PEgInfo")
};

/// Picture Wizard information.
pub static PICTURE_WIZARD: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    format: "int16u",
    writable: "1",
    first_entry: Some(0),
    tags: &[
        tag(0, "PictureWizardMode", &[PrintMap(&[
            (0, "Standard"),
            (1, "Vivid"),
            (2, "Portrait"),
            (3, "Landscape"),
            (4, "Forest"),
            (5, "Retro"),
            (6, "Cool"),
            (7, "Calm"),
            (8, "Classic"),
            (9, "Custom1"),
            (10, "Custom2"),
            (11, "Custom3"),
            (255, "n/a"),
        ])]),
        tag(1, "PictureWizardColor", &[]),
        tag(2, "PictureWizardSaturation", &[ValueConv(|v, _| v - 4), ValueConvInv(|v, _| v + 4)]),
        tag(3, "PictureWizardSharpness", &[ValueConv(|v, _| v - 4), ValueConvInv(|v, _| v + 4)]),
        tag(4, "PictureWizardContrast", &[ValueConv(|v, _| v - 4), ValueConvInv(|v, _| v + 4)]),
    ],
    ..TableDef::binary_rw("Samsung::PictureWizard")
};

pub static PORTRAIT_EFFECT: TableDef = TableDef {
    groups: ["JSON", "", "Image"],
    process: Some(process_json),
    tags: &[
        key("effectId", "PortraitEffectID", &[]),
        key("effectIdOriginal", "PortraitEffectIDOriginal", &[]),
        key("effectLevel", "PortraitEffectLevel", &[]),
        key("effectLevelOriginal", "EffectLevelOriginal", &[]),
        key("exifRotation", "PortraitExifRotation", &[]),
        key("lightLevel", "PortraitLightLevel", &[]),
        key("lightLevelOriginal", "LightLevelOriginal", &[]),
        key("refocusX", "PortraitRefocusX", &[]),
        key("refocusXOriginal", "", &[]),
        key("refocusY", "PortraitRefocusY", &[]),
        key("refocusYOriginal", "", &[]),
        key("touchX", "PortraitTouchX", &[]),
        key("touchXOriginal", "", &[]),
        key("touchY", "PortraitTouchY", &[]),
        key("touchYOriginal", "", &[]),
        key("waterMarkRemoved", "WaterMarkRemoved", &[]),
        key("waterMarkRemovedOriginal", "WaterMarkRemovedOriginal", &[]),
    ],
    ..TableDef::new("Samsung::PortraitEffect")
};

pub static RE_EDIT_DATA: TableDef = TableDef {
    groups: ["JSON", "", "Image"],
    process: Some(process_json),
    tags: &[
        key("adjustmentValue", "", &[]),
        key("clipInfoValue", "", &[SubTable(&CLIP_INFO)]),
        key("effectValue", "", &[SubTable(&EFFECT_INFO)]),
        key("endMotionVideo", "", &[]),
        key("isAIFilterReEditOnly", "", &[]),
        key("isApplyShapeCorrection", "", &[]),
        key("isBlending", "", &[]),
        key("isDecoReEditOnly", "", &[]),
        key("isMotionVideoMute", "", &[]),
        key("isNewReEditOnly", "", &[]),
        key("isNotReEdit", "", &[]),
        key("isScaleAI", "", &[]),
        key("isTrimMotionVideo", "", &[]),
        key("ndeVersion", "NDEVersion", &[]),
        key("originalPath", "", &[]),
        key("portraitEffectValue", "", &[SubTable(&PORTRAIT_EFFECT)]),
        key("reSize", "", &[]),
        key("representativeFrameLoc", "", &[]),
        key("rotation", "", &[]),
        key("sepVersion", "SEPVersion", &[]),
        key("startMotionVideo", "", &[]),
        key("toneValue", "", &[SubTable(&TONE_INFO)]),
    ],
    ..TableDef::new("Samsung::ReEditData")
};

/// SingleShot Meta Info (SM-N975X front camera)
pub static SINGLE_SHOT_META: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    process: Some(process_samsung_meta),
    tags: &[
        key("beautyColorLevel", "", &[]),
        key("beautyRetouchLevel", "", &[]),
        key("blurStrength", "", &[]),
        key("bokehShape", "", &[]),
        key("colorpopStrength", "", &[]),
        key("depthHWHeight", "", &[]),
        key("depthHWWidth", "", &[]),
        key("depthSWHeight", "", &[]),
        key("depthSWWidth", "", &[]),
        key("deviceOrientation", "", &[]),
        key("effectStrength", "", &[]),
        key("effectType", "", &[]),
        key("flipStatus", "", &[]),
        key("inputHeight", "", &[]),
        key("inputWidth", "", &[]),
        key("isArtBokeh", "", &[]),
        key("lensFacing", "", &[]),
        key("monoStrength", "", &[]),
        key("objectOrientation", "", &[]),
        key("outputHeight", "", &[]),
        key("outputWidth", "", &[]),
        key("perfMode", "", &[]),
        key("segHeight", "", &[]),
        key("segWidth", "", &[]),
        key("sidelightStrength", "", &[]),
        key("spinStrength", "", &[]),
        key("vintageStrength", "", &[]),
        key("zoomStrength", "", &[]),
    ],
    ..TableDef::new("Samsung::SingleShotMeta")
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
    ..TableDef::binary("Samsung::Thumbnail")
};

/// Thumbnail image information found in some MP4 videos.
pub static THUMBNAIL2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    format: "int32u",
    first_entry: Some(0),
    tags: &[
        tag(1, "ThumbnailWidth", &[]),
        tag(2, "ThumbnailHeight", &[]),
        tag(3, "ThumbnailLength", &[]),
        tag(4, "ThumbnailOffset", &[IsOffset]),
    ],
    ..TableDef::binary("Samsung::Thumbnail2")
};

pub static TONE_INFO: TableDef = TableDef {
    groups: ["JSON", "", "Image"],
    process: Some(process_json),
    tags: &[
        key("brightness", "", &[]),
        key("contrast", "", &[]),
        key("definition", "", &[]),
        key("exposure", "", &[]),
        key("highlight", "", &[]),
        key("hue", "", &[]),
        key("isBrightnessIPE", "", &[]),
        key("isContrastIPE", "", &[]),
        key("isExposureIPE", "", &[]),
        key("isSaturationIPE", "", &[]),
        key("lightbalance", "", &[]),
        key("saturation", "", &[]),
        key("shadow", "", &[]),
        key("sharpness", "", &[]),
        key("tint", "", &[]),
        key("wbMode", "WBMode", &[]),
        key("wbTemperature", "WBTemperature", &[]),
    ],
    ..TableDef::new("Samsung::ToneInfo")
};

pub static TRAILER: TableDef = TableDef {
    groups: ["MakerNotes", "", "Other"],
    process: Some(process_samsung_dir),
    priority: Some(0),
    tag_prefix: Some("SamsungTrailer"),
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        choice(text_id("0x0001"), &[
            info("EmbeddedImage", &[
                Condition(|cx| cx.get("SamsungTagName") != "DualShot_2"),
                Group2("Preview"),
                Binary,
            ]),
            info("EmbeddedImage2", &[Group2("Preview"), Binary]),
        ]),
        key("0x0001-name", "EmbeddedImageName", &[]),
        key("0x0100", "EmbeddedAudioFile", &[Group2("Audio"), Binary]),
        key("0x0100-name", "EmbeddedAudioFileName", &[]),
        key("0x0201", "SurroundShotVideo", &[Group2("Video"), Binary]),
        key("0x0201-name", "SurroundShotVideoName", &[]),
        key("0x0a01", "TimeStamp", &[
            Group2("Time"),
            ValueConv(|v, _| unix_time_digits(v / 1e3, true, 3)),
            PrintConv(print_date),
        ]),
        key("0x0a20", "DualCameraImage", &[Group2("Preview"), Binary]),
        key("0x0a20-name", "DualCameraImageName", &[]),
        choice(text_id("0x0a30"), &[
            info("EmbeddedVideoOffsetSize", &[
                DataCondition(|cx| cx.data.len() == 12),
                ValueConv(|v, _| unpack("x4N2", v).join(" ")),
            ]),
            info("EmbeddedVideoFile", &[Group2("Video"), Binary]),
        ]),
        key("0x0a30-name", "EmbeddedVideoType", &[]),
        key("0x0a31", "SamsungMotionPhotoVersion", &[]),
        key("0x0a33", "MotionPhotoAutoPlayVideo", &[Group2("Video"), Binary]),
        key("0x0aa1", "MCCData", &[
            Group2("Location"),
            PrintMap(&[
                (202, "Greece (202)"),
                (204, "Netherlands (204)"),
                (206, "Belgium (206)"),
                (208, "France (208)"),
                (212, "Monaco (212)"),
                (213, "Andorra (213)"),
                (214, "Spain (214)"),
                (216, "Hungary (216)"),
                (218, "Bosnia & Herzegov. (218)"),
                (219, "Croatia (219)"),
                (220, "Serbia (220)"),
                (221, "Kosovo (221)"),
                (222, "Italy (222)"),
                (226, "Romania (226)"),
                (228, "Switzerland (228)"),
                (230, "Czech Rep. (230)"),
                (231, "Slovakia (231)"),
                (232, "Austria (232)"),
                (234, "United Kingdom (234)"),
                (235, "United Kingdom (235)"),
                (238, "Denmark (238)"),
                (240, "Sweden (240)"),
                (242, "Norway (242)"),
                (244, "Finland (244)"),
                (246, "Lithuania (246)"),
                (247, "Latvia (247)"),
                (248, "Estonia (248)"),
                (250, "Russian Federation (250)"),
                (255, "Ukraine (255)"),
                (257, "Belarus (257)"),
                (259, "Moldova (259)"),
                (260, "Poland (260)"),
                (262, "Germany (262)"),
                (266, "Gibraltar (266)"),
                (268, "Portugal (268)"),
                (270, "Luxembourg (270)"),
                (272, "Ireland (272)"),
                (274, "Iceland (274)"),
                (276, "Albania (276)"),
                (278, "Malta (278)"),
                (280, "Cyprus (280)"),
                (282, "Georgia (282)"),
                (283, "Armenia (283)"),
                (284, "Bulgaria (284)"),
                (286, "Turkey (286)"),
                (288, "Faroe Islands (288)"),
                (289, "Abkhazia (289)"),
                (290, "Greenland (290)"),
                (292, "San Marino (292)"),
                (293, "Slovenia (293)"),
                (294, "Macedonia (294)"),
                (295, "Liechtenstein (295)"),
                (297, "Montenegro (297)"),
                (302, "Canada (302)"),
                (308, "St. Pierre & Miquelon (308)"),
                (310, "United States / Guam (310)"),
                (311, "United States / Guam (311)"),
                (312, "United States (312)"),
                (316, "United States (316)"),
                (330, "Puerto Rico (330)"),
                (334, "Mexico (334)"),
                (338, "Jamaica (338)"),
                (340, "French Guiana / Guadeloupe / Martinique (340)"),
                (342, "Barbados (342)"),
                (344, "Antigua and Barbuda (344)"),
                (346, "Cayman Islands (346)"),
                (348, "British Virgin Islands (348)"),
                (350, "Bermuda (350)"),
                (352, "Grenada (352)"),
                (354, "Montserrat (354)"),
                (356, "Saint Kitts and Nevis (356)"),
                (358, "Saint Lucia (358)"),
                (360, "St. Vincent & Gren. (360)"),
                (362, "Bonaire, Sint Eustatius and Saba / Curacao / Netherlands Antilles (362)"),
                (363, "Aruba (363)"),
                (364, "Bahamas (364)"),
                (365, "Anguilla (365)"),
                (366, "Dominica (366)"),
                (368, "Cuba (368)"),
                (370, "Dominican Republic (370)"),
                (372, "Haiti (372)"),
                (374, "Trinidad and Tobago (374)"),
                (376, "Turks and Caicos Islands / US Virgin Islands (376)"),
                (400, "Azerbaijan (400)"),
                (401, "Kazakhstan (401)"),
                (402, "Bhutan (402)"),
                (404, "India (404)"),
                (405, "India (405)"),
                (410, "Pakistan (410)"),
                (412, "Afghanistan (412)"),
                (413, "Sri Lanka (413)"),
                (414, "Myanmar (Burma) (414)"),
                (415, "Lebanon (415)"),
                (416, "Jordan (416)"),
                (417, "Syrian Arab Republic (417)"),
                (418, "Iraq (418)"),
                (419, "Kuwait (419)"),
                (420, "Saudi Arabia (420)"),
                (421, "Yemen (421)"),
                (422, "Oman (422)"),
                (424, "United Arab Emirates (424)"),
                (425, "Israel / Palestinian Territory (425)"),
                (426, "Bahrain (426)"),
                (427, "Qatar (427)"),
                (428, "Mongolia (428)"),
                (429, "Nepal (429)"),
                (430, "United Arab Emirates (430)"),
                (431, "United Arab Emirates (431)"),
                (432, "Iran (432)"),
                (434, "Uzbekistan (434)"),
                (436, "Tajikistan (436)"),
                (437, "Kyrgyzstan (437)"),
                (438, "Turkmenistan (438)"),
                (440, "Japan (440)"),
                (441, "Japan (441)"),
                (450, "South Korea (450)"),
                (452, "Viet Nam (452)"),
                (454, "Hongkong, China (454)"),
                (455, "Macao, China (455)"),
                (456, "Cambodia (456)"),
                (457, "Laos P.D.R. (457)"),
                (460, "China (460)"),
                (466, "Taiwan (466)"),
                (467, "North Korea (467)"),
                (470, "Bangladesh (470)"),
                (472, "Maldives (472)"),
                (502, "Malaysia (502)"),
                (505, "Australia (505)"),
                (510, "Indonesia (510)"),
                (514, "Timor-Leste (514)"),
                (515, "Philippines (515)"),
                (520, "Thailand (520)"),
                (525, "Singapore (525)"),
                (528, "Brunei Darussalam (528)"),
                (530, "New Zealand (530)"),
                (537, "Papua New Guinea (537)"),
                (539, "Tonga (539)"),
                (540, "Solomon Islands (540)"),
                (541, "Vanuatu (541)"),
                (542, "Fiji (542)"),
                (544, "American Samoa (544)"),
                (545, "Kiribati (545)"),
                (546, "New Caledonia (546)"),
                (547, "French Polynesia (547)"),
                (548, "Cook Islands (548)"),
                (549, "Samoa (549)"),
                (550, "Micronesia (550)"),
                (552, "Palau (552)"),
                (553, "Tuvalu (553)"),
                (555, "Niue (555)"),
                (602, "Egypt (602)"),
                (603, "Algeria (603)"),
                (604, "Morocco (604)"),
                (605, "Tunisia (605)"),
                (606, "Libya (606)"),
                (607, "Gambia (607)"),
                (608, "Senegal (608)"),
                (609, "Mauritania (609)"),
                (610, "Mali (610)"),
                (611, "Guinea (611)"),
                (612, "Ivory Coast (612)"),
                (613, "Burkina Faso (613)"),
                (614, "Niger (614)"),
                (615, "Togo (615)"),
                (616, "Benin (616)"),
                (617, "Mauritius (617)"),
                (618, "Liberia (618)"),
                (619, "Sierra Leone (619)"),
                (620, "Ghana (620)"),
                (621, "Nigeria (621)"),
                (622, "Chad (622)"),
                (623, "Central African Rep. (623)"),
                (624, "Cameroon (624)"),
                (625, "Cape Verde (625)"),
                (626, "Sao Tome & Principe (626)"),
                (627, "Equatorial Guinea (627)"),
                (628, "Gabon (628)"),
                (629, "Congo, Republic (629)"),
                (630, "Congo, Dem. Rep. (630)"),
                (631, "Angola (631)"),
                (632, "Guinea-Bissau (632)"),
                (633, "Seychelles (633)"),
                (634, "Sudan (634)"),
                (635, "Rwanda (635)"),
                (636, "Ethiopia (636)"),
                (637, "Somalia (637)"),
                (638, "Djibouti (638)"),
                (639, "Kenya (639)"),
                (640, "Tanzania (640)"),
                (641, "Uganda (641)"),
                (642, "Burundi (642)"),
                (643, "Mozambique (643)"),
                (645, "Zambia (645)"),
                (646, "Madagascar (646)"),
                (647, "Reunion (647)"),
                (648, "Zimbabwe (648)"),
                (649, "Namibia (649)"),
                (650, "Malawi (650)"),
                (651, "Lesotho (651)"),
                (652, "Botswana (652)"),
                (653, "Swaziland (653)"),
                (654, "Comoros (654)"),
                (655, "South Africa (655)"),
                (657, "Eritrea (657)"),
                (659, "South Sudan (659)"),
                (702, "Belize (702)"),
                (704, "Guatemala (704)"),
                (706, "El Salvador (706)"),
                (708, "Honduras (708)"),
                (710, "Nicaragua (710)"),
                (712, "Costa Rica (712)"),
                (714, "Panama (714)"),
                (716, "Peru (716)"),
                (722, "Argentina Republic (722)"),
                (724, "Brazil (724)"),
                (730, "Chile (730)"),
                (732, "Colombia (732)"),
                (734, "Venezuela (734)"),
                (736, "Bolivia (736)"),
                (738, "Guyana (738)"),
                (740, "Ecuador (740)"),
                (744, "Paraguay (744)"),
                (746, "Suriname (746)"),
                (748, "Uruguay (748)"),
                (750, "Falkland Islands (Malvinas) (750)"),
                (901, "International Networks / Satellite Networks (901)"),
            ]),
        ]),
        choice(text_id("0x0ab1"), &[
            info("DepthMapData", &[Condition(|cx| cx.get("DepthMapName") == "DualShot_DepthMap_1"), Binary]),
            info("DepthMapData2", &[Binary]),
        ]),
        key("0x0ab1-name", "DepthMapName", &[RawConv(|v, cx| cx.keep("DepthMapName", v))]),
        key("0x0ab3", "DualShotExtra", &[SubTable(&DUAL_SHOT_EXTRA)]),
        key("0x0b40", "SingleShotMeta", &[SubTable(&SINGLE_SHOT_META)]),
        key("0x0b41", "SingleShotDepthMap", &[Binary]),
        choice(text_id("0x0ba1"), &[
            info("ReEditData", &[
                Condition(|cx| cx.get("SamsungTagName") == "PhotoEditor_Re_Edit_Data"),
                SubTable(&RE_EDIT_DATA),
            ]),
            info("OriginalPathHashKey", &[Condition(|cx| cx.get("SamsungTagName") == "Original_Path_Hash_Key")]),
        ]),
        key("0x0bf0", "RemasterInfo", &[]),
        key("0x0c51", "SamsungCaptureInfo", &[]),
        key("0x0d91", "PEg_Info", &[Description("PEg Info"), SubTable(&P_EG_INFO)]),
        key("0x0e41", "VideoEditedTimeZone", &[Group2("Time")]),
    ],
    ..TableDef::new("Samsung::Trailer")
};

/// Samsung LensType lookup.
pub static SAMSUNG_LENS_TYPES: Names = &[
    (0, "Built-in or Manual Lens"),
    (1, "Samsung NX 30mm F2 Pancake"),
    (2, "Samsung NX 18-55mm F3.5-5.6 OIS"),
    (3, "Samsung NX 50-200mm F4-5.6 ED OIS"),
    (4, "Samsung NX 20-50mm F3.5-5.6 ED"),
    (5, "Samsung NX 20mm F2.8 Pancake"),
    (6, "Samsung NX 18-200mm F3.5-6.3 ED OIS"),
    (7, "Samsung NX 60mm F2.8 Macro ED OIS SSA"),
    (8, "Samsung NX 16mm F2.4 Pancake"),
    (9, "Samsung NX 85mm F1.4 ED SSA"),
    (10, "Samsung NX 45mm F1.8"),
    (11, "Samsung NX 45mm F1.8 2D/3D"),
    (12, "Samsung NX 12-24mm F4-5.6 ED"),
    (13, "Samsung NX 16-50mm F2-2.8 S ED OIS"),
    (14, "Samsung NX 10mm F3.5 Fisheye"),
    (15, "Samsung NX 16-50mm F3.5-5.6 Power Zoom ED OIS"),
    (20, "Samsung NX 50-150mm F2.8 S ED OIS"),
    (21, "Samsung NX 300mm F2.8 ED OIS"),
];

/// Samsung maker notes.
pub static TYPE2: TableDef = TableDef {
    groups: ["MakerNotes", "", "Image"],
    write: Some(write_exif),
    check: Some(check_exif),
    writable: "1",
    tags: &[
        tag(0x0001, "MakerNoteVersion", &[Count(4), Writable("undef")]),
        tag(0x0002, "DeviceType", &[
            Group2("Camera"),
            Writable("int32u"),
            PrintHex,
            PrintMap(&[
                (0x1000, "Compact Digital Camera"),
                (0x2000, "High-end NX Camera"),
                (0x3000, "HXM Video Camera"),
                (0x12000, "Cell Phone"),
                (0x300000, "SMX Video Camera"),
            ]),
        ]),
        tag(0x0003, "SamsungModelID", &[
            Group2("Camera"),
            Writable("int32u"),
            PrintHex,
            PrintMap(&[
                (0x100101c, "NX10"),
                (0x1001226, "HMX-S15BP"),
                (0x1001233, "HMX-Q10"),
                (0x1001234, "HMX-H304"),
                (0x100130c, "NX100"),
                (0x1001327, "NX11"),
                (0x170104b, "ES65, ES67 / VLUU ES65, ES67 / SL50"),
                (0x170104e, "ES70, ES71 / VLUU ES70, ES71 / SL600"),
                (0x1701052, "ES73 / VLUU ES73 / SL605"),
                (0x1701055, "ES25, ES27 / VLUU ES25, ES27 / SL45"),
                (0x1701300, "ES28 / VLUU ES28"),
                (0x1701303, "ES74,ES75,ES78 / VLUU ES75,ES78"),
                (0x2001046, "PL150 / VLUU PL150 / TL210 / PL151"),
                (0x2001048, "PL100 / TL205 / VLUU PL100 / PL101"),
                (0x2001311, "PL120,PL121 / VLUU PL120,PL121"),
                (0x2001315, "PL170,PL171 / VLUUPL170,PL171"),
                (0x200131e, "PL210, PL211 / VLUU PL210, PL211"),
                (0x2701317, "PL20,PL21 / VLUU PL20,PL21"),
                (0x2a0001b, "WP10 / VLUU WP10 / AQ100"),
                (0x3000000, "Various Models (0x3000000)"),
                (0x3a00018, "Various Models (0x3a00018)"),
                (0x400101f, "ST1000 / ST1100 / VLUU ST1000 / CL65"),
                (0x4001022, "ST550 / VLUU ST550 / TL225"),
                (0x4001025, "Various Models (0x4001025)"),
                (0x400103e, "VLUU ST5500, ST5500, CL80"),
                (0x4001041, "VLUU ST5000, ST5000, TL240"),
                (0x4001043, "ST70 / VLUU ST70 / ST71"),
                (0x400130a, "Various Models (0x400130a)"),
                (0x400130e, "ST90,ST91 / VLUU ST90,ST91"),
                (0x4001313, "VLUU ST95, ST95"),
                (0x4a00015, "VLUU ST60"),
                (0x4a0135b, "ST30, ST65 / VLUU ST65 / ST67"),
                (0x5000000, "Various Models (0x5000000)"),
                (0x5001038, "Various Models (0x5001038)"),
                (0x500103a, "WB650 / VLUU WB650 / WB660"),
                (0x500103c, "WB600 / VLUU WB600 / WB610"),
                (0x500133e, "WB150 / WB150F / WB152 / WB152F / WB151"),
                (0x5a0000f, "WB5000 / HZ25W"),
                (0x5a0001e, "WB5500 / VLUU WB5500 / HZ50W"),
                (0x6001036, "EX1"),
                (0x700131c, "VLUU SH100, SH100"),
                (0x27127002, "SMX-C20N"),
            ]),
        ]),
        tag(0x0011, "OrientationInfo", &[SubTable(&ORIENTATION_INFO)]),
        choice(id(0x0020), &[
            info("SmartAlbumColor", &[
                DataCondition(|cx| re!(r"^\x00{4}").is_match(cx.data)),
                Count(2),
                Writable("int16u"),
                PrintText(&[("0 0", "n/a")]),
            ]),
            info("SmartAlbumColor", &[
                Count(2),
                Writable("int16u"),
                PrintConvs(&[Conv::Map(&[
                    (0, "Red"),
                    (1, "Yellow"),
                    (2, "Green"),
                    (3, "Blue"),
                    (4, "Magenta"),
                    (5, "Black"),
                    (6, "White"),
                    (7, "Various"),
                ])]),
            ]),
        ]),
        tag(0x0021, "PictureWizard", &[Writable("int16u"), SubTable(&PICTURE_WIZARD)]),
        tag(0x0030, "LocalLocationName", &[
            Group2("Location"),
            Format("undef"),
            Writable("string"),
            ValueConv(|v, _| {
                let v = re!(r"\x00\x00.*").replace(v, "");
                re!(r"\x00 *").replace_all(&v, "\n")
            }),
            ValueConvInv(|v, _| {
                let v = re!(r"(\x0d\x0a|\x0d|\x0a)").replace_all(v, "\0 ");
                cat![v, "\0\0"]
            }),
        ]),
        tag(0x0031, "LocationName", &[Group2("Location"), Writable("string")]),
        choice(id(0x0035), &[
            info("PreviewIFD", &[
                Condition(|cx| cx.get("TIFF_TYPE") == "SRW" && cx.model() != "EK-GN120"),
                Group1("PreviewIFD"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(0)),
                    byte_order: "Unknown",
                    ..SubDir::of(&nikon::PREVIEW_IFD)
                }),
                SubIfd(1),
            ]),
            info("PreviewIFD", &[
                Condition(|cx| cx.get("TIFF_TYPE") == "SRW"),
                Group1("PreviewIFD"),
                SubDirectory(&SubDir {
                    start: Some(Start::Offset(-36)),
                    byte_order: "Unknown",
                    ..SubDir::of(&nikon::PREVIEW_IFD)
                }),
                SubIfd(1),
            ]),
        ]),
        tag(0x0040, "RawDataByteOrder", &[PrintMap(&[
            (0, "Little-endian (Intel, II)"),
            (1, "Big-endian (Motorola, MM)"),
        ])]),
        tag(0x0041, "WhiteBalanceSetup", &[Writable("int32u"), PrintMap(&[(0, "Auto"), (1, "Manual")])]),
        tag(0x0043, "CameraTemperature", &[
            Group2("Camera"),
            Writable("rational64s"),
            PrintConv(|v, _| if re!(r"\d").is_match(v) { cat![v, " C"] } else { v.clone() }),
            PrintConvInv(|v, _| re!(" ?C").replace(v, "")),
        ]),
        tag(0x0050, "RawDataCFAPattern", &[PrintMap(&[(0, "Unchanged"), (1, "Swap"), (65535, "Roll")])]),
        tag(0x0100, "FaceDetect", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0120, "FaceRecognition", &[Writable("int32u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0x0123, "FaceName", &[Writable("string")]),
        tag(0xa001, "FirmwareName", &[Group2("Camera"), Writable("string")]),
        tag(0xa002, "SerialNumber", &[
            DataCondition(|cx| re!(r"^\w{5}").is_match(cx.data)),
            Group2("Camera"),
            Writable("string"),
        ]),
        tag(0xa003, "LensType", &[
            Group2("Camera"),
            Count(-1),
            Writable("int16u"),
            PrintConvs(&[Conv::Map(SAMSUNG_LENS_TYPES)]),
        ]),
        tag(0xa004, "LensFirmware", &[Group2("Camera"), Writable("string")]),
        tag(0xa005, "InternalLensSerialNumber", &[Group2("Camera"), Writable("string")]),
        tag(0xa010, "SensorAreas", &[Group2("Camera"), Count(8), Writable("int32u")]),
        tag(0xa011, "ColorSpace", &[Writable("int16u"), PrintMap(&[(0, "sRGB"), (1, "Adobe RGB")])]),
        tag(0xa012, "SmartRange", &[Writable("int16u"), PrintMap(&[(0, "Off"), (1, "On")])]),
        tag(0xa013, "ExposureCompensation", &[Writable("rational64s")]),
        tag(0xa014, "ISO", &[Writable("int32u")]),
        tag(0xa018, "ExposureTime", &[
            Writable("rational64u"),
            ValueConv(|v, _| re!(" .*").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, _| print_exposure_time(v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0xa019, "FNumber", &[
            Priority(0),
            Writable("rational64u"),
            ValueConv(|v, _| re!(" .*").replace(v, "")),
            ValueConvInv(|v, _| v.clone()),
            PrintConv(|v, _| sprintf!("%.1f", v)),
            PrintConvInv(|v, _| v.clone()),
        ]),
        tag(0xa01a, "FocalLengthIn35mmFormat", &[
            Group2("Camera"),
            Priority(0),
            Format("int32u"),
            ValueConv(|v, _| v / 10),
            ValueConvInv(|v, _| v * 10),
            PrintConv(|v, _| cat![v, " mm"]),
            PrintConvInv(|v, _| re!(r"\s*mm$").replace(v, "")),
        ]),
        tag(0xa020, "EncryptionKey", &[
            Protected(1),
            Count(11),
            Writable("int32u"),
            DataMember("EncryptionKey"),
            RawConv(|v, cx| {
                cx.set("EncryptionKey", v.words());
                v.clone()
            }),
        ]),
        tag(0xa021, "WB_RGGBLevelsUncorrected", &[
            Count(4),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(0)])),
        ]),
        tag(0xa022, "WB_RGGBLevelsAuto", &[
            Count(4),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(4)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(4)])),
        ]),
        tag(0xa023, "WB_RGGBLevelsIlluminator1", &[
            Count(4),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(8)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(8)])),
        ]),
        tag(0xa024, "WB_RGGBLevelsIlluminator2", &[
            Count(4),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(1)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(1)])),
        ]),
        tag(0xa025, "HighlightLinearityLimit", &[Writable("int32u")]),
        tag(0xa028, "WB_RGGBLevelsBlack", &[
            Count(4),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(0)])),
        ]),
        tag(0xa030, "ColorMatrix", &[
            Count(9),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0)])),
        ]),
        tag(0xa031, "ColorMatrixSRGB", &[
            Count(9),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0)])),
        ]),
        tag(0xa032, "ColorMatrixAdobeRGB", &[
            Count(9),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0)])),
        ]),
        tag(0xa033, "CbCrMatrixDefault", &[
            Count(4),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0)])),
        ]),
        tag(0xa034, "CbCrMatrix", &[
            Count(4),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(4)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(4)])),
        ]),
        tag(0xa035, "CbCrGainDefault", &[
            Count(2),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(0)])),
        ]),
        tag(0xa036, "CbCrGain", &[
            Count(2),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(2)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(2)])),
        ]),
        tag(0xa040, "ToneCurveSRGBDefault", &[
            Count(23),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa041, "ToneCurveAdobeRGBDefault", &[
            Count(23),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa042, "ToneCurveSRGB", &[
            Count(23),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa043, "ToneCurveAdobeRGB", &[
            Count(23),
            Writable("int32u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa048, "RawData", &[
            Unknown,
            Count(12),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0)])),
        ]),
        tag(0xa050, "Distortion", &[
            Unknown,
            Count(8),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0)])),
        ]),
        tag(0xa051, "ChromaticAberration", &[
            Unknown,
            Count(22),
            Writable("int16u"),
            RawConv(|v, cx| crypt(cx, v, &[Sub(0), Sub(7), Sub(3)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Add(0), Add(7), Add(3)])),
        ]),
        tag(0xa052, "Vignetting", &[
            Unknown,
            Count(15),
            Writable("int16u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa053, "VignettingCorrection", &[
            Unknown,
            Count(15),
            Writable("int16u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa054, "VignettingSetting", &[
            Unknown,
            Count(15),
            Writable("int16u"),
            RawConv(|v, cx| crypt(cx, v, &[Add(0), Sub(0)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(0), Add(0)])),
        ]),
        tag(0xa055, "Samsung_Type2_0xa055", &[
            Unknown,
            Hidden,
            Count(8),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(8)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(8)])),
        ]),
        tag(0xa056, "Samsung_Type2_0xa056", &[
            Unknown,
            Hidden,
            Count(8),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(5)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(5)])),
        ]),
        tag(0xa057, "Samsung_Type2_0xa057", &[
            Unknown,
            Hidden,
            Count(8),
            Writable("int32s"),
            RawConv(|v, cx| crypt(cx, v, &[Add(2)])),
            RawConvInv(|v, cx| crypt(cx, v, &[Sub(2)])),
        ]),
    ],
    ..TableDef::new("Samsung::Type2")
};

/// Samsung MP4 @sec information.
pub static SEC: TableDef = TableDef {
    groups: ["MakerNotes", "", "Camera"],
    tags: &[
        tag(0, "Make", &[Format("string[32]"), PrintConv(|v, _| v.lc().ucfirst())]),
        tag(32, "Model", &[Description("Camera Model Name"), Format("string[32]")]),
        tag(512, "ThumbnailWidth", &[Format("int32u")]),
        tag(516, "ThumbnailHeight", &[Format("int32u")]),
        tag(520, "ThumbnailLength", &[Format("int32u")]),
        tag(524, "ThumbnailImage", &[
            Group2("Preview"),
            FormatOf("undef", |cx| cx.val[0x208].clone()),
            SetBase,
            RawConv(|v, cx| {
                let image = cx.valid_image(v);
                if image.truthy() {
                    cx.base += 0x20c;
                    cx.read_embedded(&image);
                }
                image
            }),
        ]),
    ],
    ..TableDef::binary("Samsung::sec")
};

/// Samsung MP4 smta information.
pub static SMTA: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    tags: &[key("mdln", "SamsungModel", &[]), key("svss", "SamsungSvss", &[SubTable(&SVSS)])],
    ..TableDef::new("Samsung::smta")
};

/// Samsung MP4 svss information.
pub static SVSS: TableDef = TableDef {
    groups: ["MakerNotes", "", "Video"],
    tags: &[],
    ..TableDef::new("Samsung::svss")
};

/// The position of the depth map depends on a header, which starts after some other data.
fn find_depth_map(cx: &mut Cx<'_>) {
    if cx.size < 96 {
        return;
    }
    let data = cx.data.substr(cx.pos, 64).to_str();
    // (the first byte is 1, 3 or 7)
    let Some(start) = data.windows(4).position(|w| matches!(w, [1..=9, 0, 0xff, 0xff])) else { return };
    if start % 4 == 0 {
        cx.set("DepthMapTagPos", start + 4);
        cx.var_size += start as i64 - 28;
    }
}
