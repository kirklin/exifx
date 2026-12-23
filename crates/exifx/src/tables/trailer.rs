// SPDX-License-Identifier: GPL-3.0-or-later
//! Read JPEG trailer written by various makes of phone.

use super::def::{key, Data, TableDef};
use super::def::Attr::*;
use crate::value::*;

/// Google and/or Android information in JPEG trailer.
pub static GOOGLE: TableDef = TableDef {
    groups: ["Trailer", "Google", "Image"],
    tags: &[
        key("Confidence", "ConfidenceMapImage", &[Group2("Preview")]),
        key("Depth", "DepthMapImage", &[Group2("Preview")]),
        key("GainMap", "GainMapImage", &[Group2("Preview")]),
        key("MotionPhoto", "MotionPhotoVideo", &[Group2("Video")]),
        key("android/confidencemap", "ConfidenceMapImage", &[Group2("Preview")]),
        key("android/depthmap", "DepthMapImage", &[Group2("Preview")]),
    ],
    ..TableDef::new("Trailer::Google")
};

pub static ONE_PLUS: TableDef = TableDef {
    groups: ["Trailer", "OnePlus", "Image"],
    tags: &[
        key("JSONInfo", "", &[]),
        key("private.emptyspace", "OnePlusTrailerLen", &[
            Unknown,
            ValueConv(|v, _| if v.len() == 4 { unpack1("N", v) } else { v.clone() }),
        ]),
        key("watermark.device", "Device", &[
            Format("string"),
            ValueConv(|v, _| cat!["0x", unpack("H10Z*", v).join(" ")]),
        ]),
    ],
    ..TableDef::new("Trailer::OnePlus")
};

pub static VIVO: TableDef = TableDef {
    groups: ["Trailer", "Vivo", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("HDRImage", "", &[Group2("Preview"), Binary]),
        key("HiddenData", "", &[Group0("EXIF")]),
        key("JSONInfo", "", &[]),
    ],
    ..TableDef::new("Trailer::Vivo")
};
