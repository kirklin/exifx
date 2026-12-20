// SPDX-License-Identifier: GPL-3.0-or-later
//! File types: identification by extension and contents.

use super::globals;
use crate::data::{Kind, Node};
use crate::pdata;
use crate::perl::{PStr, Regex};
use std::collections::HashMap;
use std::sync::OnceLock;

/// `$testLen`: number of bytes at the start of a file that are tested for magic numbers.
pub const TEST_LEN: i64 = 1024;

/// Where the code for a file type is (`%moduleName`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Module {
    /// In the core: `ProcessJPEG`, `ProcessTIFF`...
    Core,
    /// In the module of this name (without "Image::ExifTool::").
    Named(&'static str),
    /// The type is recognized but not supported.
    Unsupported,
}

/// `$moduleName{$type}`: the module for a file type, or `None` if it has the same name
/// as the type.
pub fn module(file_type: impl AsRef<[u8]>) -> Option<Module> {
    let n = pdata!("ExifTool.pm/moduleName").lookup(file_type)?;
    Some(match (n.kind(), n.text()) {
        (Kind::Int, _) => Module::Unsupported,
        (_, "") => Module::Core,
        (_, m) => Module::Named(m),
    })
}

/// `@fileTypes`: all file types that are tested, in this order. Types with weak
/// signatures are at the end of the list.
pub fn tested_types() -> impl ExactSizeIterator<Item = PStr> {
    pdata!("@Image::ExifTool::fileTypes").items().map(Node::to_pstr)
}

/// `$weakMagic{$type}`: does the type have a magic number that isn't reliable?
pub fn has_weak_magic(file_type: impl AsRef<[u8]>) -> bool {
    pdata!("ExifTool.pm/weakMagic").contains(file_type)
}

/// `$processType{$type}`: is the file type determined by the function for this type, even
/// if the file isn't processed because `FastScan` is greater than 2?
pub fn is_typed_by_process(file_type: impl AsRef<[u8]>) -> bool {
    pdata!("ExifTool.pm/processType").contains(file_type)
}

/// Is this file extension (in upper case) all that is known about a file type? This is
/// the case for unsupported types without magic number.
pub fn is_extension_only(ext: impl AsRef<[u8]>) -> bool {
    let ext = ext.as_ref();
    matches!(module(ext), Some(Module::Core | Module::Unsupported))
        && !pdata!("Image::ExifTool::magicNumber").contains(ext)
}

/// `GetFileExtension($name)`: upper case extension of a file name.
///
/// @perl Image::ExifTool::GetFileExtension
pub fn get_file_extension(name: &[u8]) -> Option<PStr> {
    let i = name.iter().rposition(|&b| b == b'.')?;
    let ext = name[i + 1..].to_ascii_uppercase();
    match &ext[..] {
        b"" => None,
        // convert TIF extension to TIFF because we use the
        // extension for the file type tag of TIFF images
        b"TIF" => Some("TIFF".into()),
        _ => Some(ext.into()),
    }
}

/// What is known about a file from its name.
struct Known {
    /// Standard extension, or the whole name in upper case if it has none.
    ext: PStr,
    /// Entry of `%fileTypeLookup`: the type (or list of types) and a description.
    entry: Option<Node>,
    /// The name without sub-type.
    name: PStr,
    /// Text in brackets at the end: "foo" in "PNG (foo)".
    sub_type: Option<PStr>,
}

impl Known {
    /// `file` is a file name, an extension or a file type.
    fn new(file: &[u8]) -> Known {
        let mut name = PStr::from(file);
        let mut sub_type = None;
        let ext = get_file_extension(file).unwrap_or_else(|| {
            let ext = split_sub_type(file).and_then(|(n, s)| {
                name = n.into();
                sub_type = Some(s.into());
                get_file_extension(n)
            });
            ext.unwrap_or_else(|| name.to_ascii_uppercase().into())
        });
        let lookup = pdata!("Image::ExifTool::fileTypeLookup");
        // look up the file type
        let mut entry = lookup.lookup(&ext);
        while let Some(alias) = entry.filter(|e| e.kind() != Kind::List) {
            entry = lookup.lookup(alias.bytes());
        }
        Known { ext, entry, name, sub_type }
    }

    /// The type or list of types, if they are supported (unless `any` is set).
    fn types(&self, any: bool) -> Option<Node> {
        let t = self.entry?.at(0)?;
        // return only supported file types
        (any || module(t.bytes()) != Some(Module::Unsupported)).then_some(t)
    }
}

/// `$file =~ / \((.*)\)$/`: split "PNG (foo)" into name and sub-type.
fn split_sub_type(file: &[u8]) -> Option<(&[u8], &[u8])> {
    let inner = file.strip_suffix(b")")?;
    let i = file.windows(2).position(|w| w == b" (")?;
    Some((&file[..i], inner.get(i + 2..)?))
}

/// `GetFileType($file)` in list context: types that a file with this name may have.
/// With `any`, also types that aren't supported (`GetFileType($file, 0)`). `file` may
/// also be only the extension.
///
/// @perl Image::ExifTool::GetFileType
pub fn get_file_types(file: &[u8], any: bool) -> Vec<PStr> {
    match Known::new(file).types(any) {
        Some(t) if t.kind() == Kind::List => t.items().map(Node::to_pstr).collect(),
        Some(t) => vec![t.to_pstr()],
        None => Vec::new(),
    }
}

/// `GetFileType($file)` in scalar context: the type of a file with this name. This is the
/// extension if it may have several types ("DOCX").
pub fn get_file_type(file: &[u8]) -> Option<PStr> {
    let known = Known::new(file);
    let t = known.types(false)?;
    Some(if t.kind() == Kind::List { known.ext } else { t.to_pstr() })
}

/// `GetFileType($file, 1)`: description of the type of a file. This is the name itself if
/// the type isn't known.
pub fn get_file_description(file: &[u8]) -> PStr {
    let known = Known::new(file);
    let desc = match known.entry {
        Some(e) => {
            let new = globals::with(|g| g.file_descriptions.get(&known.ext).copied());
            new.map_or_else(|| e.at(1).map(Node::to_pstr).unwrap_or_default(), PStr::from)
        }
        None => pdata!("ExifTool.pm/fileDescription").lookup(&known.name).map_or(known.name, Node::to_pstr),
    };
    match known.sub_type.filter(|s| !s.is_empty() && *s != "0") {
        Some(s) => [&desc[..], b", ", &s].concat().into(),
        None => desc,
    }
}

/// `$static_vars{OverrideFileDescription}{$ext} = $desc`: use another description for an
/// extension that several types have in common.
pub fn set_file_description(ext: &str, desc: &'static str) {
    globals::with(|g| g.file_descriptions.insert(ext.into(), desc));
}

/// `GetFileType()`: extensions of all supported file types, sorted. With `any`, also of
/// types which are only recognized (`GetFileType(undef, 0)`).
pub fn supported_extensions(any: bool) -> Vec<PStr> {
    let mut v: Vec<PStr> = pdata!("Image::ExifTool::fileTypeLookup")
        .iter()
        .filter(|(ext, entry)| {
            any || module(ext).or_else(|| module(entry.bytes())) != Some(Module::Unsupported)
        })
        .map(|(ext, _)| PStr::from_static(ext))
        .collect();
    v.sort_unstable();
    v
}

/// The extension, or the whole name if it has none.
fn extension_or_name(file: &[u8]) -> PStr {
    get_file_extension(file).unwrap_or_else(|| file.to_ascii_uppercase().into())
}

/// `CanWrite($file)`: `Some(true)` if this type of file can be written, `Some(false)` if
/// only files of this type with other extensions can be written, and `None` if the type
/// can't be written or isn't recognized.
///
/// @perl Image::ExifTool::CanWrite
pub fn can_write(file: &[u8]) -> Option<bool> {
    let ty = get_file_types(file, false).into_iter().next()?;
    let ext = extension_or_name(file);
    let has_ext = |n: Node| n.items().any(|e| ext == e.bytes());
    if let Some(l) = pdata!("Image::ExifTool::noWriteFile").lookup(&ty) {
        // can't write TIFF files with certain extensions (various RAW formats)
        return Some(!has_ext(l));
    }
    if let Some(l) = pdata!("ExifTool.pm/onlyWriteFile").lookup(&ty) {
        return has_ext(l).then_some(true);
    }
    pdata!("@ExifTool.pm/writeTypes").items().any(|t| ty == t.bytes()).then_some(true)
}

/// `CanCreate($file)`: can a new file of this type be created? `None` if the type isn't
/// recognized.
///
/// @perl Image::ExifTool::CanCreate
pub fn can_create(file: &[u8]) -> Option<bool> {
    let types = pdata!("ExifTool.pm/createTypes");
    let ty = get_file_type(file)?;
    Some(types.contains(extension_or_name(file)) || types.contains(ty))
}

/// Does the start of a file match the magic number of a file type? `None` if there
/// is no magic number for it.
pub fn matches_magic(file_type: impl AsRef<[u8]>, start: &[u8]) -> Option<bool> {
    static MAGIC: OnceLock<HashMap<&'static [u8], (Node, OnceLock<Option<Regex>>)>> = OnceLock::new();
    let magic = MAGIC.get_or_init(|| {
        pdata!("Image::ExifTool::magicNumber").iter().map(|(k, n)| (k, (n, OnceLock::new()))).collect()
    });
    let (src, re) = magic.get(file_type.as_ref())?;
    let re = re.get_or_init(|| Regex::new(&[b"^", src.bytes()].concat(), "s").ok());
    Some(re.as_ref().is_some_and(|re| re.is_match(start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(v: &[PStr]) -> String {
        v.iter().map(|s| s.to_text()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn types_by_name() {
        // name, type, types, CanWrite, CanCreate, description
        let tests: &[(&str, &str, &str, Option<bool>, Option<bool>, &str)] = &[
            ("jpg", "JPEG", "JPEG", Some(true), Some(false), "Joint Photographic Experts Group"),
            ("a/b.c/x.tif", "TIFF", "TIFF", Some(true), Some(false), "Tagged Image File Format"),
            ("a.jpg.", "", "", None, None, "a.jpg."),
            ("foo", "", "", None, None, "foo"),
            ("x.xmp.svg", "XMP", "XMP", Some(false), Some(true), "Scalable Vector Graphics"),
            ("a.docm", "DOCM", "ZIP FPX", None, Some(false), "Office Open XML Document Macro-enabled"),
            ("AI", "AI", "PDF PS", Some(true), Some(false), "Adobe Illustrator"),
            ("x.insv", "MOV", "MOV", Some(false), Some(false), "Insta360 Video"),
            ("3gp2", "MOV", "MOV", Some(true), Some(false), "3rd Gen. Partnership Project 2 audio/video"),
            ("a.webp", "RIFF", "RIFF", Some(true), Some(false), "Google Web Picture"),
            ("a.avi", "RIFF", "RIFF", None, Some(false), "Audio Video Interleaved"),
            ("a.tar", "", "", None, None, "TAR archive"),
        ];
        for (name, ty, types, write, create, desc) in tests {
            let n = name.as_bytes();
            assert_eq!(get_file_type(n).unwrap_or_default(), *ty, "{name}");
            assert_eq!(join(&get_file_types(n, false)), *types, "{name}");
            assert_eq!(can_write(n), *write, "{name}");
            assert_eq!(can_create(n), *create, "{name}");
            assert_eq!(get_file_description(n), *desc, "{name}");
        }
        assert_eq!(join(&get_file_types(b"a.tar", true)), "TAR");
        assert_eq!(get_file_description(b"Win32 EXE"), "Windows 32-bit Executable");
        assert_eq!(get_file_description(b"PNG (foo)"), "Portable Network Graphics, foo");
        assert_eq!(supported_extensions(false).len(), 334);
        assert_eq!(supported_extensions(true).len(), 352);
        assert_eq!(join(&supported_extensions(false)[..5]), "360 3FR 3G2 3GP 3GP2");
    }

    #[test]
    fn modules() {
        assert_eq!(module("PNG"), None);
        assert_eq!(module("JPEG"), Some(Module::Core));
        assert_eq!(module("CRW"), Some(Module::Named("CanonRaw")));
        assert_eq!(module("TAR"), Some(Module::Unsupported));
        assert!(is_extension_only("DIR"));
        assert!(!is_extension_only("TAR"));
        assert!(!is_extension_only("PNG"));
        assert!(has_weak_magic("MP3") && !has_weak_magic("ZIP"));
        assert!(is_typed_by_process("XMP") && !is_typed_by_process("PNG"));
        assert_eq!(tested_types().len(), 113);
        assert_eq!(TEST_LEN, pdata!("$Image::ExifTool::testLen").to_int());
    }

    #[test]
    #[ignore = "regular expressions aren't implemented yet"]
    fn magic_numbers() {
        for (ty, start, want) in [
            ("JPEG", &b"\xff\xd8\xff\xe0"[..], Some(true)),
            ("JPEG", b"\xff\xd8\xfe\xe0", Some(false)),
            ("ALIAS", b"book\0\0\0\0mark\0\0\0\0xx", Some(true)),
            ("BPG", b"BPG\xfb\0", Some(true)),
            ("HTML", b"\xef\xbb\xbf \n<html>", Some(true)),
            ("FITS", b"SIMPLE  =                    T", Some(true)),
            ("PCAP", b"xx\xd4\xc3\xb2\xa1\x02\0\x04\0", Some(true)), // (alternatives aren't all anchored)
            ("ISO", b"", None),
        ] {
            assert_eq!(matches_magic(ty, start), want, "{ty}");
        }
        // all expressions are valid
        for (ty, re) in pdata!("Image::ExifTool::magicNumber").iter() {
            assert!(Regex::new(re.bytes(), "s").is_ok(), "{}", String::from_utf8_lossy(ty));
        }
    }
}
