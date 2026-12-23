// SPDX-License-Identifier: GPL-3.0-or-later
//! Read BMP meta information.

use super::icc_profile;
use super::def::{key, tag, Data, Lookup, TableDef};
use super::def::Attr::*;
use crate::value::*;

pub static EXTRA: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("EmbeddedJPG", "", &[Group2("Preview"), Binary]),
        key("EmbeddedPNG", "", &[Group2("Preview"), Binary]),
        key("ICC_Profile", "", &[SubTable(&icc_profile::MAIN)]),
        key("LinkedProfileName", "", &[]),
    ],
    ..TableDef::new("BMP::Extra")
};

/// BMP chunks.
pub static MAIN: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(0, "BMPVersion", &[
            Format("int32u"),
            RawConv(|v, cx| cx.keep("BMPVersion", v)),
            PrintMap(&[(40, "Windows V3"), (68, "AVI BMP structure?"), (108, "Windows V4"), (124, "Windows V5")]),
        ]),
        tag(4, "ImageWidth", &[Format("int32u")]),
        tag(8, "ImageHeight", &[Format("int32s"), ValueConv(|v, _| abs(v))]),
        tag(12, "Planes", &[Format("int16u")]),
        tag(14, "BitDepth", &[Format("int16u")]),
        tag(16, "Compression", &[
            Format("int32u"),
            RawConv(|v, cx| cx.keep("BMPCompression", v)),
            ValueConv(|v, _| if v > 256 { unpack1("A4", pack!("V", v)) } else { v.clone() }),
            PrintLookup(&Lookup {
                numbers: &[
                    (0, "None"),
                    (1, "8-Bit RLE"),
                    (2, "4-Bit RLE"),
                    (3, "Bitfields"),
                    (4, "JPEG"),
                    (5, "PNG"),
                ],
                other: Some(compression_name),
                ..Lookup::EMPTY
            }),
        ]),
        tag(20, "ImageLength", &[Format("int32u"), RawConv(|v, cx| cx.keep("BMPImageLength", v))]),
        tag(24, "PixelsPerMeterX", &[Format("int32u")]),
        tag(28, "PixelsPerMeterY", &[Format("int32u")]),
        tag(32, "NumColors", &[Format("int32u"), PrintConv(|v, _| v.truthy_or("Use BitDepth"))]),
        tag(36, "NumImportantColors", &[
            Format("int32u"),
            Hook(|cx| {
                if cx.get("BMPVersion") == 68 {
                    cx.var_size += cx.size;
                }
            }),
            PrintConv(|v, _| v.truthy_or("All")),
        ]),
        tag(40, "RedMask", &[Format("int32u"), PrintConv(|v, _| sprintf!("0x%.8x", v))]),
        tag(44, "GreenMask", &[Format("int32u"), PrintConv(|v, _| sprintf!("0x%.8x", v))]),
        tag(48, "BlueMask", &[Format("int32u"), PrintConv(|v, _| sprintf!("0x%.8x", v))]),
        tag(52, "AlphaMask", &[Format("int32u"), PrintConv(|v, _| sprintf!("0x%.8x", v))]),
        tag(56, "ColorSpace", &[
            Format("undef[4]"),
            RawConv(|v, cx| cx.keep("BMPColorSpace", if v.contains("\0") {
                get32u(v, 0)
            } else {
                pack!("N", unpack("V", v))
            })),
            PrintLookup(&Lookup {
                numbers: &[(0, "Calibrated RGB"), (1, "Device RGB"), (2, "Device CMYK")],
                texts: &[
                    ("LINK", "Linked Color Profile"),
                    ("MBED", "Embedded Color Profile"),
                    ("Win ", "Windows Color Space"),
                    ("sRGB", "sRGB"),
                ],
                ..Lookup::EMPTY
            }),
        ]),
        tag(60, "RedEndpoint", &[
            Condition(|cx| cx.get("BMPColorSpace") == "0"),
            Format("int32u[3]"),
            ValueConv(|v, _| v.words().map(|t| t / 0x40000000).join(" ")),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.6f", t)).join(" ")),
        ]),
        tag(72, "GreenEndpoint", &[
            Condition(|cx| cx.get("BMPColorSpace") == "0"),
            Format("int32u[3]"),
            ValueConv(|v, _| v.words().map(|t| t / 0x40000000).join(" ")),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.6f", t)).join(" ")),
        ]),
        tag(84, "BlueEndpoint", &[
            Condition(|cx| cx.get("BMPColorSpace") == "0"),
            Format("int32u[3]"),
            ValueConv(|v, _| v.words().map(|t| t / 0x40000000).join(" ")),
            PrintConv(|v, _| v.words().map(|t| sprintf!("%.6f", t)).join(" ")),
        ]),
        tag(96, "GammaRed", &[Condition(|cx| cx.get("BMPColorSpace") == "0"), Format("fixed32u")]),
        tag(100, "GammaGreen", &[Condition(|cx| cx.get("BMPColorSpace") == "0"), Format("fixed32u")]),
        tag(104, "GammaBlue", &[Condition(|cx| cx.get("BMPColorSpace") == "0"), Format("fixed32u")]),
        tag(108, "RenderingIntent", &[
            Format("int32u"),
            PrintMap(&[
                (1, "Graphic (LCS_GM_BUSINESS)"),
                (2, "Proof (LCS_GM_GRAPHICS)"),
                (4, "Picture (LCS_GM_IMAGES)"),
                (8, "Absolute Colorimetric (LCS_GM_ABS_COLORIMETRIC)"),
            ]),
        ]),
        tag(112, "ProfileDataOffset", &[
            Condition(|cx| cx.get("BMPColorSpace") == "LINK" || cx.get("BMPColorSpace") == "MBED"),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("BMPProfileOffset", v)),
        ]),
        tag(116, "ProfileSize", &[
            Condition(|cx| cx.get("BMPColorSpace") == "LINK" || cx.get("BMPColorSpace") == "MBED"),
            Format("int32u"),
            RawConv(|v, cx| cx.keep("BMPProfileSize", v)),
        ]),
    ],
    ..TableDef::binary("BMP::Main")
};

/// OS/2 12-byte bitmap header.
pub static OS2: TableDef = TableDef {
    groups: ["File", "File", "Image"],
    tags: &[
        tag(0, "BMPVersion", &[Format("int32u"), PrintMap(&[(12, "OS/2 V1"), (64, "OS/2 V2")])]),
        tag(4, "ImageWidth", &[Format("int16u")]),
        tag(6, "ImageHeight", &[Format("int16u")]),
        tag(8, "Planes", &[Format("int16u")]),
        tag(10, "BitDepth", &[Format("int16u")]),
    ],
    ..TableDef::binary("BMP::OS2")
};

/// The name is a text in some files. Characters that can't be printed are shown as numbers.
fn compression_name(v: &Value, _: bool, _: &Lookup) -> Value {
    re!(r"[\x00-\x1f\x7f-\xff]").replace_all(v, |c: &Groups| sprintf!(r"\x%.2x", c[0].ord()))
}
