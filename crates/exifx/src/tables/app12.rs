// SPDX-License-Identifier: GPL-3.0-or-later
//! Read APP12 meta information.

use super::print_date;
use super::def::{key, tag, TableDef};
use super::def::Attr::*;
use crate::formats::app12::{process_app12, process_ducky, write_ducky};
use crate::formats::exif::print_exposure_time;
use crate::value::*;

/// APP12 segment written in Photoshop "Save For Web" images (from tests with Photoshop 7 files.
pub static DUCKY: TableDef = TableDef {
    groups: ["Ducky", "Ducky", "Image"],
    process: Some(process_ducky),
    write: Some(write_ducky),
    writable: "string",
    tags: &[
        tag(0x0001, "Quality", &[
            Avoid,
            Priority(0),
            Writable("int32u"),
            ValueConv(|v, _| unpack1("N", v)),
            ValueConvInv(|v, _| pack!("N", v)),
            PrintConv(|v, _| cat![v, "%"]),
            PrintConvInv(|v, _| re!(r"(\d+)").find(v, 1)),
        ]),
        tag(0x0002, "Comment", &[
            Avoid,
            Priority(0),
            ValueConv(|v, cx| cx.decode_order(&v.substr_from(4), "UTF16", "MM")),
            ValueConvInv(|v, cx| cat![pack!("N", v.len()), cx.encode_order(v, "UTF16", "MM")]),
        ]),
        tag(0x0003, "Copyright", &[
            Group2("Author"),
            Avoid,
            Priority(0),
            ValueConv(|v, cx| cx.decode_order(&v.substr_from(4), "UTF16", "MM")),
            ValueConvInv(|v, cx| cat![pack!("N", v.len()), cx.encode_order(v, "UTF16", "MM")]),
        ]),
    ],
    ..TableDef::new("APP12::Ducky")
};

/// APP12 tags.
pub static PICTURE_INFO: TableDef = TableDef {
    groups: ["APP12", "PictureInfo", "Image"],
    process: Some(process_app12),
    priority: Some(0),
    tags: &[
        key("Aperture", "", &[PrintConv(|v, _| sprintf!("%.1f", v))]),
        key("ColorMode", "", &[]),
        key("ContTake", "", &[]),
        key("ExpBias", "ExposureCompensation", &[]),
        key("FNumber", "", &[
            ValueConv(|v, _| re!("^[A-Za-z ]*").replace(v, "")),
            PrintConv(|v, _| sprintf!("%.1f", v)),
        ]),
        key("FWare", "FirmwareVersion", &[]),
        key("Flash", "", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        key("FocusMode", "", &[]),
        key("FocusPos", "", &[]),
        key("ID", "", &[Group2("Camera")]),
        key("ImageSize", "", &[PrintConv(|v, _| v.tr("-", "x", ""))]),
        key("LightS", "", &[]),
        key("Macro", "", &[PrintMap(&[(0, "Off"), (1, "On")])]),
        key("Protect", "", &[]),
        key("Quality", "", &[]),
        key("Resolution", "", &[]),
        key("Serial#", "SerialNumber", &[Group2("Camera")]),
        key("Shutter", "ExposureTime", &[ValueConv(|v, _| v * 1e-6), PrintConv(|v, _| print_exposure_time(v))]),
        key("StrobeTime", "", &[]),
        key("TimeDate", "DateTimeOriginal", &[
            Description("Date/Time Original"),
            Group2("Time"),
            ValueConv(|v, _| if re!(r"^\d+$").is_match(v) { unix_time(v, false) } else { v.clone() }),
            PrintConv(print_date),
        ]),
        key("Type", "CameraType", &[
            Group2("Camera"),
            DataMember("CameraType"),
            RawConv(|v, cx| cx.keep("CameraType", v)),
        ]),
        key("Version", "", &[Group2("Camera")]),
        key("Ytarget", "YTarget", &[]),
        key("Zoom", "", &[]),
        key("ZoomPos", "", &[]),
        key("shtr", "ExposureTime", &[ValueConv(|v, _| v * 1e-6), PrintConv(|v, _| print_exposure_time(v))]),
        key("ylevel", "YLevel", &[]),
    ],
    ..TableDef::new("APP12::PictureInfo")
};
