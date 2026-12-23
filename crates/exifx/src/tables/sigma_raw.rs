// SPDX-License-Identifier: GPL-3.0-or-later
//! Read Sigma/Foveon RAW (X3F) meta information.

use super::{print_date, sigma};
use super::def::{choice, info, key, tag, text_id, Lookup, TableDef};
use super::def::Attr::*;
use crate::formats::exif::{print_exposure_time, print_fraction};
use crate::formats::sigma_raw::{process_x3f_directory, process_x3f_header, process_x3f_properties};
use crate::value::*;

/// Common X3F header structure.
pub static HEADER: TableDef = TableDef {
    process: Some(process_x3f_header),
    format: "int32u",
    tags: &[
        tag(0x0001, "FileVersion", &[ValueConv(|v, _| cat![v >> 16, ".", v & 0xffff])]),
        tag(0x0002, "ImageUniqueID", &[Format("undef[16]"), ValueConv(|v, _| unpack1("H*", v))]),
        tag(0x0006, "MarkBits", &[PrintBits(&[])]),
        tag(0x0007, "ImageWidth", &[]),
        tag(0x0008, "ImageHeight", &[]),
        tag(0x0009, "Rotation", &[]),
        tag(0x000a, "WhiteBalance", &[Format("string[32]")]),
        tag(0x0012, "SceneCaptureType", &[Format("string[32]")]),
    ],
    ..TableDef::new("SigmaRaw::Header")
};

/// X3F version 4 header structure.
pub static HEADER4: TableDef = TableDef {
    format: "int32u",
    tags: &[
        tag(1, "FileVersion", &[ValueConv(|v, _| cat![v >> 16, ".", v & 0xffff])]),
        tag(10, "ImageWidth", &[]),
        tag(11, "ImageHeight", &[]),
        tag(12, "Rotation", &[]),
    ],
    ..TableDef::binary("SigmaRaw::Header4")
};

/// Extended header tags.
pub static HEADER_EXT: TableDef = TableDef {
    groups: ["", "", "Camera"],
    format: "float",
    tags: &[
        tag(0x0000, "Unused", &[]),
        tag(0x0001, "ExposureAdjust", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0002, "Contrast", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0003, "Shadow", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0004, "Highlight", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0005, "Saturation", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0006, "Sharpness", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0007, "RedAdjust", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0008, "GreenAdjust", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x0009, "BlueAdjust", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        tag(0x000a, "X3FillLight", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
    ],
    ..TableDef::new("SigmaRaw::HeaderExt")
};

/// Main X3F sections (plus header stuff)
pub static MAIN: TableDef = TableDef {
    process: Some(process_x3f_directory),
    tags: &[
        key("Header", "", &[SubTable(&HEADER)]),
        key("Header4", "", &[SubTable(&HEADER4)]),
        key("HeaderExt", "", &[SubTable(&HEADER_EXT)]),
        choice(text_id("IMA2"), &[
            info("PreviewImage", &[Condition(|cx| !cx.get("IsJpgFromRaw").truthy()), Group2("Preview"), Binary]),
            info("JpgFromRaw", &[Group2("Preview"), Binary]),
        ]),
        key("IMAG", "PreviewImage", &[Group2("Preview"), Binary]),
        key("PROP", "Properties", &[SubTable(&PROPERTIES)]),
    ],
    ..TableDef::new("SigmaRaw::Main")
};

/// PROP tags.
pub static PROPERTIES: TableDef = TableDef {
    groups: ["", "", "Camera"],
    process: Some(process_x3f_properties),
    priority: Some(0),
    tags: &[
        key("AEMODE", "MeteringMode", &[PrintLookup(&Lookup {
            numbers: &[(8, "8-segment")],
            texts: &[("A", "Average"), ("C", "Center-weighted average")],
            ..Lookup::EMPTY
        })]),
        key("AFAREA", "AFArea", &[]),
        key("AFINFOCUS", "AFInFocus", &[]),
        key("AFMODE", "FocusMode", &[]),
        key("APERTURE", "FNumber", &[Group2("Image"), PrintConv(|v, _| sprintf!("%.1f", v))]),
        key("AP_DESC", "ApertureDisplayed", &[]),
        key("BRACKET", "BracketShot", &[]),
        key("BURST", "BurstShot", &[]),
        key("CAMMANUF", "Make", &[]),
        key("CAMMODEL", "Model", &[]),
        key("CAMNAME", "CameraName", &[]),
        key("CAMSERIAL", "SerialNumber", &[]),
        key("CM_DESC", "SceneCaptureType", &[]),
        key("COLORSPACE", "ColorSpace", &[]),
        key("DRIVE", "DriveMode", &[PrintText(&[
            ("10S", "10 s Timer"),
            ("2S", "2 s Timer"),
            ("AB", "Auto Bracket"),
            ("MULTI", "Multi Shot"),
            ("OFF", "Off"),
            ("SINGLE", "Single Shot"),
            ("UP", "Mirror Up"),
        ])]),
        key("EVAL_STATE", "EvalState", &[]),
        key("EXPCOMP", "ExposureCompensation", &[Group2("Image"), PrintConv(|v, _| print_fraction(v))]),
        key("EXPNET", "NetExposureCompensation", &[Group2("Image"), PrintConv(|v, _| print_fraction(v))]),
        key("EXPTIME", "IntegrationTime", &[
            Group2("Image"),
            ValueConv(|v, _| v * 1e-6),
            PrintConv(|v, _| print_exposure_time(v)),
        ]),
        key("FIRMVERS", "FirmwareVersion", &[]),
        key("FLASH", "FlashMode", &[PrintConv(|v, _| v.lc().ucfirst())]),
        key("FLASHEXPCOMP", "FlashExpComp", &[]),
        key("FLASHPOWER", "FlashPower", &[]),
        key("FLASHTTLMODE", "FlashTTLMode", &[]),
        key("FLASHTYPE", "FlashType", &[]),
        key("FLENGTH", "FocalLength", &[PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        key("FLEQ35MM", "FocalLengthIn35mmFormat", &[PrintConv(|v, _| sprintf!("%.1f mm", v))]),
        key("FOCUS", "Focus", &[PrintText(&[
            ("AF", "Auto-focus Locked"),
            ("M", "Manual"),
            ("NO LOCK", "Auto-focus Didn't Lock"),
        ])]),
        key("IMAGEBOARDID", "ImageBoardID", &[]),
        key("IMAGERBOARDID", "ImagerBoardID", &[]),
        key("IMAGERTEMP", "SensorTemperature", &[PrintConv(|v, _| cat![v, " C"])]),
        key("ISO", "ISO", &[]),
        key("LENSARANGE", "LensApertureRange", &[]),
        key("LENSFRANGE", "LensFocalRange", &[]),
        key("LENSMODEL", "LensType", &[
            ValueConv(|v, _| if re!("(?i)^[0-9a-f]+$").is_match(v) { hex(v) } else { v.clone() }),
            ValueConvInv(|v, _| {
                let v = re!(r"\.\d+$").replace(v, "");
                if is_int(&v) { sprintf!("%x", v) } else { v }
            }),
            PrintHex,
            PrintLookup(&sigma::SIGMA_LENS_TYPES),
        ]),
        key("PMODE", "ExposureProgram", &[PrintText(&[
            ("A", "Aperture Priority"),
            ("M", "Manual"),
            ("P", "Program"),
            ("S", "Shutter Priority"),
        ])]),
        key("RESOLUTION", "Quality", &[PrintText(&[("HI", "High"), ("LOW", "Low"), ("MED", "Medium")])]),
        key("SENSORID", "SensorID", &[]),
        key("SHUTTER", "ExposureTime", &[Group2("Image"), PrintConv(|v, _| print_exposure_time(v))]),
        key("SH_DESC", "ShutterSpeedDisplayed", &[]),
        key("TIME", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| unix_time(v, false)),
            PrintConv(print_date),
        ]),
        key("VERSION_BF", "VersionBF", &[]),
        key("WB_DESC", "WhiteBalance", &[]),
    ],
    ..TableDef::new("SigmaRaw::Properties")
};
