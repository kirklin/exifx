// SPDX-License-Identifier: GPL-3.0-or-later
//! Names that the modules of ExifTool export (`use Image::ExifTool qw(:Public)`).

use crate::perl::{Hv, PStr, Sv};

/// What the modules of ExifTool export if they are asked to: module, name of the tag in `%EXPORT_TAGS`, and
/// names in `@EXPORT_OK`.
const EXIFTOOL_EXPORTS: &[(&str, &str, &str)] = &[
    (
        "Image::ExifTool",
        "DataAccess",
        "ReadValue GetByteOrder SetByteOrder ToggleByteOrder Get8u Get8s Get16u Get16s Get32u Get32s Get64u Get64s \
         GetFloat GetDouble GetFixed32s Write WriteValue Tell Set8u Set8s Set16u Set32u Set64u Set64s",
    ),
    (
        "Image::ExifTool",
        "Public",
        "ImageInfo AvailableOptions GetTagName GetShortcuts GetAllTags GetWritableTags GetAllGroups GetDeleteGroups \
         GetFileType CanWrite CanCreate AddUserDefinedTags OrderedKeys",
    ),
    ("Image::ExifTool", "Utils", "GetTagTable TagTableKeys GetTagInfoList AddTagToTable HexDump"),
    ("Image::ExifTool", "Vars", "%allTables @tableOrder @fileTypes"),
    ("Image::ExifTool::AES", "", "Crypt"),
    ("Image::ExifTool::BZZ", "", "Decode"),
    ("Image::ExifTool::HTML", "", "EscapeHTML UnescapeHTML"),
    ("Image::ExifTool::Import", "", "ReadCSV ReadJSON"),
    ("Image::ExifTool::NikonCustom", "", "%buttonsZ8 %buttonsZ9"),
    ("Image::ExifTool::TagLookup", "", "FindTagInfo TagExists"),
    ("Image::ExifTool::XMP", "", "EscapeXML UnescapeXML"),
];

fn exports(module: &str) -> impl Iterator<Item = (&'static str, Vec<Sv>)> + '_ {
    let of_module = EXIFTOOL_EXPORTS.iter().filter(move |e| e.0 == module);
    of_module.map(|(_, tag, names)| (*tag, names.split_whitespace().map(Sv::from).collect()))
}

/// The first value of an array of one of ExifTool's modules that isn't part of the tag tables.
pub fn initial_array(name: &str) -> Option<Vec<Sv>> {
    if let Some(module) = name.strip_suffix("::ISA") {
        return exports(module).next().map(|_| vec![Sv::str("Exporter")]);
    }
    let list: Vec<Sv> = exports(name.strip_suffix("::EXPORT_OK")?).flat_map(|(_, names)| names).collect();
    Some(list).filter(|l| !l.is_empty())
}

/// The first value of a hash of one of ExifTool's modules that isn't part of the tag tables.
pub fn initial_hash(name: &str) -> Option<Hv> {
    let tags = exports(name.strip_suffix("::EXPORT_TAGS")?).filter(|(tag, _)| !tag.is_empty());
    Some(tags.map(|(tag, names)| (PStr::from(tag), Sv::list(names))).collect()).filter(|h: &Hv| !h.is_empty())
}
