// SPDX-License-Identifier: GPL-3.0-or-later
//! Read DNG-specific information.

use super::{canon_raw, fujifilm, kodak, leaf, maker_notes, minolta_raw, panasonic_raw, sony};
use super::def::{choice, key, tag, text_id, SubDir, TableDef};
use super::def::Attr::*;
use crate::formats::dng::{
    process_adobe_crw, process_adobe_data, process_adobe_ifd, process_adobe_mrw, process_adobe_raf, process_adobe_sr2,
    process_original_raw, write_adobe_stuff,
};

pub static ADOBE_DATA: TableDef = TableDef {
    groups: ["MakerNotes", "AdobeDNG", "Image"],
    process: Some(process_adobe_data),
    write: Some(write_adobe_stuff),
    tags: &[
        key("CRW ", "AdobeCRW", &[SubDirectory(&SubDir {
            process: Some(process_adobe_crw),
            write: Some(write_adobe_stuff),
            ..SubDir::of(&canon_raw::MAIN)
        })]),
        key("Koda", "AdobeKoda", &[SubDirectory(&SubDir {
            process: Some(process_adobe_ifd),
            ..SubDir::of(&kodak::IFD)
        })]),
        key("Leaf", "AdobeLeaf", &[SubDirectory(&SubDir {
            process: Some(process_adobe_ifd),
            ..SubDir::of(&leaf::SUB_IFD)
        })]),
        key("MRW ", "AdobeMRW", &[SubDirectory(&SubDir {
            process: Some(process_adobe_mrw),
            write: Some(write_adobe_stuff),
            ..SubDir::of(&minolta_raw::MAIN)
        })]),
        choice(text_id("MakN"), maker_notes::MAIN),
        key("Pano", "AdobePano", &[SubDirectory(&SubDir {
            process: Some(process_adobe_ifd),
            ..SubDir::of(&panasonic_raw::MAIN)
        })]),
        key("RAF ", "AdobeRAF", &[SubDirectory(&SubDir {
            process: Some(process_adobe_raf),
            ..SubDir::of(&fujifilm::RAF)
        })]),
        key("SR2 ", "AdobeSR2", &[SubDirectory(&SubDir {
            process: Some(process_adobe_sr2),
            ..SubDir::of(&sony::SR2_PRIVATE)
        })]),
    ],
    ..TableDef::new("DNG::AdobeData")
};

/// (DNG 1.7)
pub static IMAGE_SEQ: TableDef = TableDef {
    tags: &[
        tag(0, "SeqID", &[Format("var_string")]),
        tag(1, "SeqType", &[Format("var_string")]),
        tag(2, "SeqFrameInfo", &[Format("var_string")]),
        tag(3, "SeqIndex", &[Format("int32u")]),
        tag(7, "SeqCount", &[Format("int32u")]),
        tag(11, "SeqFinal", &[Format("int8u"), PrintMap(&[(0, "No"), (1, "Yes")])]),
    ],
    ..TableDef::binary("DNG::ImageSeq")
};

/// Data in OriginalRawFileData.
pub static ORIGINAL_RAW: TableDef = TableDef {
    groups: ["", "", "Image"],
    process: Some(process_original_raw),
    tags: &[
        tag(0x0000, "OriginalRawImage", &[Binary]),
        tag(0x0001, "OriginalRawResource", &[Binary]),
        tag(0x0002, "OriginalRawFileType", &[]),
        tag(0x0003, "OriginalRawCreator", &[]),
        tag(0x0004, "OriginalTHMImage", &[Binary]),
        tag(0x0005, "OriginalTHMResource", &[Binary]),
        tag(0x0006, "OriginalTHMFileType", &[]),
        tag(0x0007, "OriginalTHMCreator", &[]),
    ],
    ..TableDef::new("DNG::OriginalRaw")
};

/// (DNG 1.7)
pub static PROFILE_DYNAMIC_RANGE: TableDef = TableDef {
    tags: &[
        tag(0, "PDRVersion", &[Format("int16u")]),
        tag(2, "DynamicRange", &[Format("int16u"), PrintMap(&[(0, "Standard"), (1, "High")])]),
        tag(4, "HintMaxOutputValue", &[Format("float")]),
    ],
    ..TableDef::binary("DNG::ProfileDynamicRange")
};
