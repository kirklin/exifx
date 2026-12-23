// SPDX-License-Identifier: GPL-3.0-or-later
//! Read the Vivo UUID box in MP4 videos.

use super::def::{key, Data, TableDef};
use crate::formats::json::process_json;

pub static MAIN: TableDef = TableDef {
    groups: ["JSON", "JSON", "Camera"],
    process: Some(process_json),
    more: &[("VARS", Data::Map(&[("NO_LOOKUP", Data::Int(1))]))],
    tags: &[
        key("com.android.camera.camerafacing", "CameraFacing", &[]),
        key("com.android.camera.faceInfo", "FaceInfo", &[]),
        key("com.android.camera.imageTime", "ImageTime", &[]),
        key("com.android.camera.livephoto", "LivePhoto", &[]),
        key("com.android.camera.moduleid", "ModuleID", &[]),
        key("com.android.camera.takenmodel", "TakenModel", &[]),
        key("version", "VivoVersion", &[]),
    ],
    ..TableDef::new("Vivo::Main")
};
