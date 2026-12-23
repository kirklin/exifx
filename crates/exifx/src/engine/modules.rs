// SPDX-License-Identifier: GPL-3.0-or-later
//! The modules of ExifTool.
//!
//! ExifTool loads the code for a format when it needs it. Here everything is a part of the program, but some effects can be
//! seen in the output: the composite tags of a module are only calculated once it is loaded, a few tables only exist then,
//! and some modules change the tables of others. So this keeps track of the modules that ExifTool would have loaded.

use super::globals;
use super::table::{add_composite_tags, Table};
use crate::tables::index;
use crate::tables::def::{TableDef, WriteFn};
use crate::value::LookUp;
use crate::write::quicktime::write_quicktime;
use crate::write::quicktime::keys::{write_keys, write_nextbase};

/// The modules that another one loads.
const NEEDS: &[(&str, &[&str])] = &[
    ("AAC", &["FLAC"]), ("AIFF", &["ID3"]), ("ASF", &["Exif", "RIFF"]), ("Apple", &["Exif", "PLIST"]),
    ("BigTIFF", &["Exif"]), ("CBOR", &["JSON"]), ("Canon", &["Exif"]), ("CanonCustom", &["Canon", "Exif"]),
    ("CanonRaw", &["Exif", "Canon"]), ("CanonVRD", &["Canon"]), ("CaptureOne", &["XMP", "ZIP"]), ("Casio", &["Exif"]),
    ("DJI", &["Exif", "XMP", "GPS", "Protobuf"]), ("DNG", &["Exif", "MakerNotes", "CanonRaw"]),
    ("DarwinCore", &["XMP"]), ("Exif", &["MakerNotes"]), ("FLIR", &["Exif", "GPS"]), ("Flash", &["FLAC"]),
    ("FlashPix", &["Exif", "ASF", "Microsoft"]), ("Font", &["XMP"]), ("FujiFilm", &["Exif"]), ("GE", &["Exif"]),
    ("GM", &["GPS"]), ("GPS", &["Exif"]), ("Garmin", &["GPS"]), ("Geotag", &["GPS"]), ("GoPro", &["QuickTime"]),
    ("Google", &["XMP"]), ("H264", &["Exif", "GPS"]), ("HTML", &["PostScript", "XMP"]), ("Hasselblad", &["Exif"]),
    ("HtmlDump", &["HTML"]), ("JSON", &["Import"]), ("JVC", &["Exif"]), ("JXL", &["Jpeg2000"]), ("Kodak", &["Exif"]),
    ("LIF", &["XMP"]), ("LNK", &["Microsoft", "ASF"]), ("Leaf", &["Exif"]), ("Lytro", &["Import"]),
    ("MIE", &["Exif", "GPS"]), ("MPC", &["FLAC"]), ("MPF", &["Exif"]), ("MWG", &["Exif", "XMP"]), ("MXF", &["GPS"]),
    ("MakerNotes", &["Exif"]), ("Microsoft", &["XMP"]), ("Minolta", &["Exif"]), ("MinoltaRaw", &["Minolta"]),
    ("Motorola", &["Exif"]), ("Nikon", &["NikonCustom", "Exif", "GPS", "XMP"]), ("NikonCapture", &["Exif"]),
    ("Nintendo", &["Exif"]), ("OOXML", &["XMP", "ZIP"]), ("Olympus", &["Exif", "APP12"]), ("OpenEXR", &["GPS"]),
    ("Other", &["Exif"]), ("PLIST", &["XMP", "GPS"]), ("PLUS", &["XMP"]), ("PSP", &["Exif"]), ("Panasonic", &["Exif"]),
    ("PanasonicRaw", &["Exif"]), ("Pentax", &["Exif", "GPS", "HP"]), ("PhaseOne", &["Exif"]),
    ("PhotoMechanic", &["Exif", "IPTC", "XMP"]), ("QuickTime", &["Exif", "GPS"]), ("QuickTimeStream", &["QuickTime"]),
    ("Real", &["Canon"]), ("Ricoh", &["Exif", "GPS"]), ("Samsung", &["Exif", "JSON"]), ("Sanyo", &["Exif"]),
    ("Scalado", &["PLIST"]), ("Sigma", &["Exif"]), ("SigmaRaw", &["Sigma"]), ("Sony", &["Exif", "Minolta"]),
    ("SonyIDC", &["Exif"]), ("TNEF", &["ASF", "Microsoft"]), ("TagInfoXML", &["XMP"]), ("Unknown", &["Exif"]),
    ("Validate", &["Exif"]), ("Vivo", &["JSON"]), ("WavPack", &["RIFF", "APE"]), ("WriteCanonRaw", &["Fixup"]),
    ("WriteExif", &["Fixup"]), ("WriteIPTC", &["Photoshop"]), ("Writer", &["TagLookup", "Fixup"]), ("XISF", &["XMP"]),
    ("XMP", &["Exif", "GPS"]), ("XMP2", &["XMP"]), ("XMPStruct", &["XMP"]), ("iWork", &["XMP", "ZIP"]),
];

/// The modules with composite tags.
const WITH_COMPOSITE_TAGS: &[&str] = &[
    "AIFF", "APE", "Apple", "Canon", "Exif", "FLAC", "FLIR", "FlashPix", "GPS", "ID3", "IPTC", "ISO", "Kodak", "MPEG",
    "MPF", "Nikon", "Olympus", "Panasonic", "PanasonicRaw", "Parrot", "PostScript", "QuickTime", "RIFF", "Ricoh",
    "Samsung", "Sony", "SonyIDC", "Vorbis", "XMP",
];

/// Tables that belong to ExifTool.pm, which is always loaded.
pub const TABLES_OF_EXIFTOOL: &[&str] = &[
    "JFIF::Extension", "JFIF::Main", "JPEG::SOF", "JPEG::yCbCrSubSampling",
];

/// Tables that aren't in the module of their name.
pub const TABLES_OF_XMP2: &[&str] = &[
    "XMP::ACDSeeRegions", "XMP::DICOM", "XMP::ExpressionMedia", "XMP::GettyImages", "XMP::HDRGainMap", "XMP::LImage",
    "XMP::MediaPro", "XMP::PixelLive", "XMP::SEAL", "XMP::SVG", "XMP::aas", "XMP::acdsee", "XMP::apdi", "XMP::apple_fi",
    "XMP::cc", "XMP::cell", "XMP::crd", "XMP::creatorAtom", "XMP::dex", "XMP::digiKam", "XMP::extensis", "XMP::fpv",
    "XMP::hdr", "XMP::hdrgm", "XMP::ics", "XMP::iptcExt", "XMP::otherSVG", "XMP::panorama", "XMP::pmi", "XMP::prism",
    "XMP::prl", "XMP::prm", "XMP::pur", "XMP::seal", "XMP::swf", "XMP::xmpDM", "XMP::xmpPLUS",
];
pub const TABLES_OF_QUICKTIME_STREAM: &[&str] = &[
    "QuickTime::Accel360Fly", "QuickTime::Fusion360Fly", "QuickTime::GPS360Fly", "QuickTime::Gyro360Fly",
    "QuickTime::INSV_MakerNotes", "QuickTime::Mag360Fly", "QuickTime::PreviewInfo", "QuickTime::RVMI_gReV",
    "QuickTime::RVMI_sReV", "QuickTime::Rot360Fly", "QuickTime::RoveGPS", "QuickTime::Stream", "QuickTime::Tags360Fly",
    "QuickTime::camm0", "QuickTime::camm1", "QuickTime::camm2", "QuickTime::camm3", "QuickTime::camm4",
    "QuickTime::camm5", "QuickTime::camm6", "QuickTime::camm7", "QuickTime::sdpd", "QuickTime::setu", "QuickTime::tx3g",
];

/// Load a module. This has no effect if it is loaded already.
pub fn require(module: &str) {
    if !globals::with(|g| g.loaded.insert(module.into())) {
        return;
    }
    for other in NEEDS.look_up(module).unwrap_or_default() {
        require(other);
    }
    if WITH_COMPOSITE_TAGS.has(module) {
        add_composite_tags(module);
    }
    if module == "Validate" {
        crate::formats::validate::add_result_tag();
    }
}

/// Is there a module with this name?
pub fn exists(module: &[u8]) -> bool {
    let is_in = |t: &&TableDef| t.name.split_once("::").is_some_and(|(name, _)| name.as_bytes() == module);
    NEEDS.has(module) || index::ALL.iter().any(is_in)
}

/// Has this module been loaded?
pub fn is_loaded(module: &str) -> bool {
    globals::with(|g| g.loaded.contains(module))
}

/// Load the module that writes the tags of a table. False if ExifTool can't write them.
pub fn load_writer(table: Table) -> bool {
    let is = |f: WriteFn| table.write().is_some_and(|write| std::ptr::fn_addr_eq(write, f));
    if is(crate::write::iptc::write_iptc) {
        require("WriteIPTC");
    }
    if [write_quicktime as WriteFn, write_keys, write_nextbase].into_iter().any(is) {
        require("WriteQuickTime");
    }
    // (ExifTool calls the function to see if there is one, but this one does nothing without a directory)
    !is(crate::formats::kodak::write_kodak_ifd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_sorted() {
        assert!(NEEDS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(WITH_COMPOSITE_TAGS.is_sorted());
    }

    #[test]
    fn modules_load_others() {
        // (each thread has its own modules)
        let run = || {
            assert!(!is_loaded("Canon"));
            require("CanonVRD");
            assert!(is_loaded("Canon") && is_loaded("Exif") && is_loaded("MakerNotes") && !is_loaded("Nikon"));
        };
        std::thread::spawn(run).join().unwrap();
    }
}
