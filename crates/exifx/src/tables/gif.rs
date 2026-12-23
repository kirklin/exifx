// SPDX-License-Identifier: GPL-3.0-or-later
//! Read and write GIF meta information.

use super::{icc_profile, jpeg2000, xmp};
use super::def::{key, tag, Data, TableDef, TextNames};
use super::def::Attr::*;
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::value::*;

/// Application extensions that we can write, and the order they are written.
pub static APP_EXTENSIONS: &[&str] = &["XMP Data/XMP", "ICCRGBG1/012"];

/// Road map of directory locations in GIF images.
pub static GIF_MAP: TextNames = &[("ICC_Profile", "GIF"), ("XMP", "GIF")];

/// GIF Netscape 2.0 animation extension.
pub static ANIMATION: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[tag(1, "AnimationIterations", &[Format("int16u"), PrintConv(|v, _| v.truthy_or("Infinite"))])],
    ..TableDef::binary("GIF::Animation")
};

/// GIF89a application extensions:
pub static EXTENSIONS: TableDef = TableDef {
    groups: ["", "", "Image"],
    write: Some(write_extensions),
    tags: &[
        key("C2PA_GIF/", "JUMBF", &[SubTable(&jpeg2000::MAIN), Deletable]),
        key("ICCRGBG1/012", "ICC_Profile", &[Set("Writable", Data::Int(2)), SubTable(&icc_profile::MAIN)]),
        key("MIDICTRL/Jon", "MIDIControl", &[SubTable(&MIDI_CONTROL)]),
        key("MIDISONG/Dm7", "MIDISong", &[Group2("Audio"), Binary]),
        key("NETSCAPE/2.0", "Animation", &[SubTable(&ANIMATION)]),
        key("XMP Data/XMP", "XMP", &[
            Set("Writable", Data::Int(2)),
            SubTable(&xmp::MAIN),
            IncludeLengthBytes(2),
            Terminator(r#"<\?xpacket end=['"][wr]['"]\?>"#),
        ]),
    ],
    ..TableDef::new("GIF::Extensions")
};

/// GIF MIDICTRL extension.
pub static MIDI_CONTROL: TableDef = TableDef {
    groups: ["", "", "Audio"],
    tags: &[
        tag(0, "MIDIControlVersion", &[]),
        tag(1, "SequenceNumber", &[]),
        tag(2, "MelodicPolyphony", &[]),
        tag(3, "PercussivePolyphony", &[]),
        tag(4, "ChannelUsage", &[Format("int16u"), PrintConv(|v, _| sprintf!("0x%.4x", v))]),
        tag(6, "DelayTime", &[Format("int16u"), ValueConv(|v, _| v / 100), PrintConv(|v, _| cat![v, " s"])]),
    ],
    ..TableDef::binary("GIF::MIDIControl")
};

pub static MAIN: TableDef = TableDef {
    groups: ["", "", "Image"],
    more: &[("VARS", Data::Map(&[("ID_FMT", Data::Str("none"))]))],
    tags: &[
        key("Comment", "", &[Set("Writable", Data::Int(2))]),
        key("Duration", "", &[PrintConv(|v, _| sprintf!("%.2f s", v))]),
        key("Extensions", "", &[SubTable(&EXTENSIONS)]),
        key("FrameCount", "", &[]),
        key("GIFVersion", "", &[]),
        key("ScreenDescriptor", "", &[SubTable(&SCREEN)]),
        key("Text", "", &[]),
        key("TransparentColor", "", &[]),
    ],
    ..TableDef::new("GIF::Main")
};

/// GIF locical screen descriptor.
pub static SCREEN: TableDef = TableDef {
    groups: ["", "", "Image"],
    tags: &[
        tag(0, "ImageWidth", &[Format("int16u")]),
        tag(2, "ImageHeight", &[Format("int16u")]),
        tag(5, "BackgroundColor", &[]),
        tag(6, "PixelAspectRatio", &[RawConv(|v, _| when(v.truthy(), v)), ValueConv(|v, _| (v + 15) / 64)]),
        key("4.1", "HasColorMap", &[Mask(0x80), PrintMap(&[(0, "No"), (1, "Yes")])]),
        key("4.2", "ColorResolutionDepth", &[Mask(0x70), ValueConv(|v, _| v + 1)]),
        key("4.3", "BitsPerPixel", &[Mask(0x7), ValueConv(|v, _| v + 1)]),
    ],
    ..TableDef::binary("GIF::Screen")
};

/// The extensions are written together with the rest of the file.
fn write_extensions(_: &mut ExifTool, _: &mut DirInfo, _: Table) -> Option<Str> {
    Some("1".into())
}
