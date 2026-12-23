// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Creo Leaf EXIF meta information.

use super::icc_profile;
use super::def::{key, TableDef};
use super::def::Attr::*;
use crate::formats::leaf::process_leaf;
use crate::value::*;
use crate::write::exif::write_exif;

pub static CAMERA_PROFILE: TableDef = TableDef {
    groups: ["Leaf", "", "Camera"],
    process: Some(process_leaf),
    tags: &[
        key("CamProf_back_type", "CameraBackType", &[]),
        key("CamProf_capture_profile", "CaptureProfile", &[SubTable(&CAPTURE_PROFILE)]),
        key("CamProf_image_profile", "ImageProfile", &[SubTable(&IMAGE_PROFILE)]),
        key("CamProf_name", "CameraName", &[]),
        key("CamProf_type", "CameraType", &[]),
        key("CamProf_version", "CameraProfileVersion", &[]),
    ],
    ..TableDef::new("Leaf::CameraProfile")
};

pub static CAMERA_SETUP: TableDef = TableDef {
    groups: ["Leaf", "", "Camera"],
    process: Some(process_leaf),
    tags: &[
        key("CameraObj_ISO_speed", "ISOSpeed", &[]),
        key("CameraObj_back_type", "CameraObjBackType", &[]),
        key("CameraObj_camera_type", "CameraType", &[]),
        key("CameraObj_lens_ID", "LensID", &[]),
        key("CameraObj_lens_type", "LensType", &[]),
        key("CameraObj_name", "CameraObjName", &[]),
        key("CameraObj_strobe", "Strobe", &[]),
        key("CameraObj_type", "CameraObjType", &[]),
        key("CameraObj_version", "CameraObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::CameraSetup")
};

pub static CAPTURE_PROFILE: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("CaptProf_CCD_rect", "CCDRect", &[]),
        key("CaptProf_CCD_valid_rect", "CCDValidRect", &[]),
        key("CaptProf_CCD_video_rect", "CCDVideoRect", &[]),
        key("CaptProf_back_type", "CaptProfBackType", &[]),
        key("CaptProf_center_dark_rect", "CenterDarkRect", &[]),
        key("CaptProf_color_averages", "ColorAverages", &[]),
        key("CaptProf_color_matrix", "ColorMatrix", &[]),
        key("CaptProf_dark_correction_type", "DarkCorrectionType", &[]),
        key("CaptProf_image_bounds", "ImageBounds", &[]),
        key("CaptProf_image_fields", "ImageFields", &[]),
        key("CaptProf_image_offset", "ImageOffset", &[]),
        key("CaptProf_left_dark_rect", "LeftDarkRect", &[]),
        key("CaptProf_luminance_consts", "LuminanceConsts", &[]),
        key("CaptProf_mosaic_pattern", "MosaicPattern", &[]),
        key("CaptProf_name", "CaptProfName", &[]),
        key("CaptProf_number_of_planes", "NumberOfPlanes", &[]),
        key("CaptProf_raw_data_rotation", "RawDataRotation", &[]),
        key("CaptProf_reconstruction_type", "ReconstructionType", &[]),
        key("CaptProf_right_dark_rect", "RightDarkRect", &[]),
        key("CaptProf_serial_number", "CaptureSerial", &[
            Description("Capture Serial Number"),
            PrintConv(|v, _| re!("(?s) .*").replace(v, "")),
        ]),
        key("CaptProf_type", "CaptProfType", &[]),
        key("CaptProf_version", "CaptProfVersion", &[]),
        key("CaptProf_xy_offset_info", "XYOffsetInfo", &[]),
    ],
    ..TableDef::new("Leaf::CaptureProfile")
};

pub static CAPTURE_SETUP: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("CaptureObj_Multi_quality", "MultiQuality", &[]),
        key("CaptureObj_back_type", "CaptureObjBackType", &[]),
        key("CaptureObj_name", "CaptureObjName", &[]),
        key("CaptureObj_neutals", "Neutals", &[SubTable(&NEUTRALS)]),
        key("CaptureObj_selection", "Selection", &[SubTable(&SELECTION)]),
        key("CaptureObj_sharpness", "Sharpness", &[SubTable(&SHARPNESS)]),
        key("CaptureObj_single_quality", "SingleQuality", &[]),
        key("CaptureObj_tone_curve", "ToneCurve", &[SubTable(&TONE_CURVE)]),
        key("CaptureObj_type", "CaptureObjType", &[]),
        key("CaptureObj_version", "CaptureObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::CaptureSetup")
};

pub static COLOR_SETUP: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("ColorObj_back_type", "ColorObjBackType", &[]),
        key("ColorObj_color_mode", "ColorMode", &[]),
        key("ColorObj_color_type", "ColorType", &[]),
        key("ColorObj_has_ICC", "HasICC", &[]),
        key("ColorObj_input_profile", "InputProfile", &[]),
        key("ColorObj_name", "ColorObjName", &[]),
        key("ColorObj_output_profile", "OutputProfile", &[]),
        key("ColorObj_type", "ColorObjType", &[]),
        key("ColorObj_version", "ColorObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::ColorSetup")
};

pub static IMAGE_PROFILE: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("ImgProf_back_type", "ImgProfBackType", &[]),
        key("ImgProf_image_status", "ImageStatus", &[]),
        key("ImgProf_name", "ImgProfName", &[]),
        key("ImgProf_rotation_angle", "RotationAngle", &[]),
        key("ImgProf_shoot_setup", "ShootSetup", &[SubTable(&SHOOT_SETUP)]),
        key("ImgProf_type", "ImgProfType", &[]),
        key("ImgProf_version", "ImgProfVersion", &[]),
    ],
    ..TableDef::new("Leaf::ImageProfile")
};

pub static LOOK_HEADER: TableDef = TableDef {
    groups: ["Leaf", "", "Other"],
    process: Some(process_leaf),
    tags: &[
        key("LookHead_back_type", "LookHeadBackType", &[]),
        key("LookHead_name", "LookHeadName", &[]),
        key("LookHead_type", "LookHeadType", &[]),
        key("LookHead_version", "LookHeadVersion", &[]),
    ],
    ..TableDef::new("Leaf::LookHeader")
};

pub static MAIN: TableDef = TableDef {
    groups: ["Leaf", "", "Camera"],
    process: Some(process_leaf),
    tags: &[
        key("JPEG_preview_data", "PreviewImage", &[
            Group2("Preview"),
            Writable("undef"),
            DataTag("PreviewImage"),
            WriteCheck(|v, cx| if v == "none" { Undef } else { cx.check_image(v) }),
            RawConv(|v, cx| cx.valid_image(v)),
            ValueConvInv(|v, _| {
                let mut v = v.clone();
                if v == "" {
                    v = "none".into();
                }
                v
            }),
        ]),
        key("JPEG_preview_info", "PreviewInfo", &[]),
        key("PDA_histogram_data", "PDAHistogram", &[Binary]),
        key("back_serial_number", "BackSerial", &[
            Description("Back Serial Number"),
            PrintConv(|v, _| re!("(?s) .*").replace(v, "")),
        ]),
        key("camera_profile", "CameraProfile", &[SubTable(&CAMERA_PROFILE)]),
        key("icc_camera_profile", "ICC_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("icc_camera_to_tone_matrix", "ToneMatrix", &[Description("ICC To Tone Matrix"), Binary, Format("int8u")]),
        key("icc_camera_to_tone_space_flow", "ToneSpaceFlow", &[
            Description("ICC To Tone Space Flow"),
            Format("int16u"),
        ]),
        key("icc_rgb_ws_profile", "RGB_Profile", &[SubTable(&icc_profile::MAIN)]),
        key("image_offset", "ImageOffset", &[Format("int16u")]),
        key("pattern_ratation_angle", "PatternAngle", &[Description("Pattern Rotation Angle"), Format("int16u")]),
    ],
    ..TableDef::new("Leaf::Main")
};

pub static NEUTRALS: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("NeutObj_back_type", "NeutObjBackType", &[]),
        key("NeutObj_color_casts", "ColorCasts", &[]),
        key("NeutObj_highlight_end_points", "HighlightEndPoints", &[]),
        key("NeutObj_name", "NeutObjName", &[]),
        key("NeutObj_neutrals", "Neutrals", &[]),
        key("NeutObj_shadow_end_points", "ShadowEndPoints", &[]),
        key("NeutObj_type", "NeutObjType", &[]),
        key("NeutObj_version", "NeutObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::Neutrals")
};

pub static SAVE_SETUP: TableDef = TableDef {
    groups: ["Leaf", "", "Other"],
    process: Some(process_leaf),
    tags: &[
        key("SaveObj_back_type", "SaveObjBackType", &[]),
        key("SaveObj_leaf_auto_active", "LeafAutoActive", &[]),
        key("SaveObj_leaf_auto_base_name", "LeafAutoBaseName", &[]),
        key("SaveObj_leaf_hot_folder", "LeafHotFolder", &[]),
        key("SaveObj_leaf_open_proc_HDR", "LeafOpenProcHDR", &[]),
        key("SaveObj_leaf_output_file_type", "LeafOutputFileType", &[]),
        key("SaveObj_leaf_save_selection", "LeafSaveSelection", &[]),
        key("SaveObj_name", "SaveObjName", &[]),
        key("SaveObj_std_auto_active", "StdAutoActive", &[]),
        key("SaveObj_std_base_name", "StdBaseName", &[]),
        key("SaveObj_std_hot_folder", "StdHotFolder", &[]),
        key("SaveObj_std_open_in_photoshop", "StdOpenInPhotoshop", &[]),
        key("SaveObj_std_output_bit_depth", "StdOutputBitDepth", &[]),
        key("SaveObj_std_output_color_mode", "StdOutputColorMode", &[]),
        key("SaveObj_std_output_file_type", "StdOutputFileType", &[]),
        key("SaveObj_std_oxygen", "StdOxygen", &[]),
        key("SaveObj_std_save_selection", "StdSaveSelection", &[]),
        key("SaveObj_std_scaled_output", "StdScaledOutput", &[]),
        key("SaveObj_std_sharpen_output", "StdSharpenOutput", &[]),
        key("SaveObj_type", "SaveObjType", &[]),
        key("SaveObj_version", "SaveObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::SaveSetup")
};

pub static SELECTION: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("SelObj_back_type", "SelObjBackType", &[]),
        key("SelObj_locks", "Locks", &[]),
        key("SelObj_name", "SelObjName", &[]),
        key("SelObj_orientation", "Orientation", &[]),
        key("SelObj_rect", "Rect", &[]),
        key("SelObj_resolution", "Resolution", &[]),
        key("SelObj_scale", "Scale", &[]),
        key("SelObj_type", "SelObjType", &[]),
        key("SelObj_version", "SelObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::Selection")
};

pub static SHARPNESS: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("SharpObj_back_type", "SharpObjBackType", &[]),
        key("SharpObj_data_len", "DataLen", &[]),
        key("SharpObj_name", "SharpObjName", &[]),
        key("SharpObj_sharp_info", "SharpInfo", &[]),
        key("SharpObj_sharp_method", "SharpMethod", &[]),
        key("SharpObj_type", "SharpObjType", &[]),
        key("SharpObj_version", "SharpObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::Sharpness")
};

pub static SHOOT_SETUP: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("ShootObj_back_type", "ShootObjBackType", &[]),
        key("ShootObj_camera_setup", "CameraSetup", &[SubTable(&CAMERA_SETUP)]),
        key("ShootObj_capture_setup", "CaptureSetup", &[SubTable(&CAPTURE_SETUP)]),
        key("ShootObj_color_setup", "ColorSetup", &[SubTable(&COLOR_SETUP)]),
        key("ShootObj_look_header", "LookHeader", &[SubTable(&LOOK_HEADER)]),
        key("ShootObj_name", "ShootObjName", &[]),
        key("ShootObj_save_setup", "SaveSetup", &[SubTable(&SAVE_SETUP)]),
        key("ShootObj_type", "ShootObjType", &[]),
        key("ShootObj_version", "ShootObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::ShootSetup")
};

/// Table for Leaf SubIFD entries.
pub static SUB_IFD: TableDef = TableDef {
    groups: ["MakerNotes", "LeafSubIFD", "Image"],
    write: Some(write_exif),
    tags: &[],
    ..TableDef::new("Leaf::SubIFD")
};

pub static TONE_CURVE: TableDef = TableDef {
    groups: ["Leaf", "", "Image"],
    process: Some(process_leaf),
    tags: &[
        key("ToneObj_back_type", "ToneObjBackType", &[]),
        key("ToneObj_gamma", "Gamma", &[]),
        key("ToneObj_name", "ToneObjName", &[]),
        key("ToneObj_npts", "Npts", &[]),
        key("ToneObj_tones", "Tones", &[]),
        key("ToneObj_type", "ToneObjType", &[]),
        key("ToneObj_version", "ToneObjVersion", &[]),
    ],
    ..TableDef::new("Leaf::ToneCurve")
};

/// Tag table for any unknown Leaf directories.
pub static UNKNOWN: TableDef = TableDef {
    groups: ["Leaf", "", "Unknown"],
    process: Some(process_leaf),
    tags: &[],
    ..TableDef::new("Leaf::Unknown")
};
