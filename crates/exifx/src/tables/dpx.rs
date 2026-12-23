// SPDX-License-Identifier: GPL-3.0-or-later
//! Read DPX meta information.

use super::{print_date, Cx};
use super::def::{tag, TableDef};
use super::def::Attr::*;
use crate::value::*;
use crate::write::values::rationalize;

/// DPX tags.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(0, "ByteOrder", &[Format("undef[4]"), PrintText(&[("SDPX", "Big-endian"), ("XPDS", "Little-endian")])]),
        tag(8, "HeaderVersion", &[Format("string[8]")]),
        tag(16, "DPXFileSize", &[Format("int32u")]),
        tag(20, "DittoKey", &[Format("int32u"), PrintMap(&[(0, "Same"), (1, "New")])]),
        tag(36, "ImageFileName", &[Format("string[100]")]),
        tag(136, "CreateDate", &[
            Group2("Time"),
            Format("string[24]"),
            ValueConv(|v, _| re!(r"(\d{4}:\d{2}:\d{2}):").replace(v, "$1 ")),
            PrintConv(print_date),
        ]),
        tag(160, "Creator", &[Group2("Author"), Format("string[100]")]),
        tag(260, "Project", &[Format("string[200]")]),
        tag(460, "Copyright", &[Group2("Author"), Format("string[200]")]),
        tag(660, "EncryptionKey", &[Format("int32u"), PrintConv(|v, _| sprintf!("%.8x", v))]),
        tag(768, "Orientation", &[
            Format("int16u"),
            PrintMap(&[
                (0, "Horizontal (normal)"),
                (1, "Mirror vertical"),
                (2, "Mirror horizontal"),
                (3, "Rotate 180"),
                (4, "Mirror horizontal and rotate 270 CW"),
                (5, "Rotate 90 CW"),
                (6, "Rotate 270 CW"),
                (7, "Mirror horizontal and rotate 90 CW"),
            ]),
        ]),
        tag(770, "ImageElements", &[Format("int16u")]),
        tag(772, "ImageWidth", &[Format("int32u")]),
        tag(776, "ImageHeight", &[Format("int32u")]),
        tag(780, "DataSign", &[Format("int32u"), PrintMap(&[(0, "Unsigned"), (1, "Signed")])]),
        tag(800, "ComponentsConfiguration", &[
            Format("int8u"),
            PrintMap(&[
                (0, "User-defined single component"),
                (1, "Red (R)"),
                (2, "Green (G)"),
                (3, "Blue (B)"),
                (4, "Alpha (matte)"),
                (6, "Luminance (Y)"),
                (7, "Chrominance (Cb, Cr, subsampled by two)"),
                (8, "Depth (Z)"),
                (9, "Composite video"),
                (50, "R, G, B"),
                (51, "R, G, B, Alpha"),
                (52, "Alpha, B, G, R"),
                (100, "Cb, Y, Cr, Y (4:2:2)"),
                (101, "Cb, Y, A, Cr, Y, A (4:2:2:4)"),
                (102, "Cb, Y, Cr (4:4:4)"),
                (103, "Cb, Y, Cr, A (4:4:4:4)"),
                (150, "User-defined 2 component element"),
                (151, "User-defined 3 component element"),
                (152, "User-defined 4 component element"),
                (153, "User-defined 5 component element"),
                (154, "User-defined 6 component element"),
                (155, "User-defined 7 component element"),
                (156, "User-defined 8 component element"),
            ]),
        ]),
        tag(801, "TransferCharacteristic", &[
            Format("int8u"),
            PrintMap(&[
                (0, "User-defined"),
                (1, "Printing density"),
                (2, "Linear"),
                (3, "Logarithmic"),
                (4, "Unspecified video"),
                (5, "SMPTE 274M"),
                (6, "ITU-R 709-4"),
                (7, "ITU-R 601-5 system B or G (625)"),
                (8, "ITU-R 601-5 system M (525)"),
                (9, "Composite video (NTSC)"),
                (10, "Composite video (PAL)"),
                (11, "Z (depth) - linear"),
                (12, "Z (depth) - homogeneous"),
                (13, "SMPTE ADX"),
                (14, "ITU-R 2020 NCL"),
                (15, "ITU-R 2020 CL"),
                (16, "IEC 61966-2-4 xvYCC"),
                (17, "ITU-R 2100 NCL/PQ"),
                (18, "ITU-R 2100 ICtCp/PQ"),
                (19, "ITU-R 2100 NCL/HLG"),
                (20, "ITU-R 2100 ICtCp/HLG"),
                (21, "RP 431-2:2011 Gama 2.6"),
                (22, "IEC 61966-2-1 sRGB"),
            ]),
        ]),
        tag(802, "ColorimetricSpecification", &[
            Format("int8u"),
            PrintMap(&[
                (0, "User-defined"),
                (1, "Printing density"),
                (4, "Unspecified video"),
                (5, "SMPTE 274M"),
                (6, "ITU-R 709-4"),
                (7, "ITU-R 601-5 system B or G (625)"),
                (8, "ITU-R 601-5 system M (525)"),
                (9, "Composite video (NTSC)"),
                (10, "Composite video (PAL)"),
                (13, "SMPTE ADX"),
                (14, "ITU-R 2020"),
                (15, "P3D65"),
                (16, "P3DCI"),
                (17, "P3D60"),
                (18, "ACES"),
            ]),
        ]),
        tag(803, "BitDepth", &[Format("int8u")]),
        tag(820, "ImageDescription", &[Format("string[32]")]),
        tag(892, "Image2Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(964, "Image3Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(1036, "Image4Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(1108, "Image5Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(1180, "Image6Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(1252, "Image7Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(1324, "Image8Description", &[Format("string[32]"), RawConv(|v, _| when(re!(r"[^\xff]").is_match(v), v))]),
        tag(1432, "SourceFileName", &[Format("string[100]")]),
        tag(1532, "SourceCreateDate", &[Format("string[24]")]),
        tag(1556, "InputDeviceName", &[Format("string[32]")]),
        tag(1588, "InputDeviceSerialNumber", &[Format("string[32]")]),
        tag(1628, "AspectRatio", &[
            Format("int32u[2]"),
            RawConv(|v, _| unless(v.contains("4294967295"), v)),
            PrintConv(aspect_ratio),
        ]),
        tag(1724, "OriginalFrameRate", &[Format("float")]),
        tag(1728, "ShutterAngle", &[
            Format("float"),
            RawConv(|v, _| when(re!(r"\d").is_match(v) && !re!("(?i)nan").is_match(v), v)),
        ]),
        tag(1732, "FrameID", &[Format("string[32]")]),
        tag(1764, "SlateInformation", &[Format("string[100]")]),
        tag(1920, "TimeCode", &[Format("int32u")]),
        tag(1940, "FrameRate", &[
            Format("float"),
            RawConv(|v, _| when(re!(r"\d").is_match(v) && !re!("(?i)nan").is_match(v), v)),
        ]),
        tag(1972, "Reserved5", &[Unknown, Format("string[76]")]),
        tag(2048, "UserID", &[Format("string[32]")]),
    ],
    ..TableDef::binary("DPX::Main")
};

/// "16:9" for the size of a pixel.
fn aspect_ratio(v: &Value, _: &mut Cx<'_>) -> Value {
    if v == "0 0" {
        return "undef".into();
    }
    if re!(" 0$").is_match(v) {
        return "inf".into();
    }
    let a = v.words();
    let (n, d) = rationalize(&(&a[0] / &a[1]), 0x7fff_ffff);
    cat![n, ":", d]
}
