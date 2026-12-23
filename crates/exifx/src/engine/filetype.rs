// SPDX-License-Identifier: GPL-3.0-or-later
//! File types: identification by extension and contents.

use super::globals;
use crate::regex::Regex;
use crate::tables::file_types::*;
use crate::value::{LookUp, Str};
use std::sync::OnceLock;

/// Number of bytes at the start of a file that are tested for magic numbers.
pub const TEST_LEN: i64 = 1024;

/// What is known about an extension in upper case.
fn extension(ext: &[u8]) -> Option<&'static Extension> {
    EXTENSIONS.binary_search_by(|e| e.0.as_bytes().cmp(ext)).ok().map(|i| &EXTENSIONS[i].1)
}

/// The same, but the entry isn't another name of an extension.
fn resolve(ext: &[u8]) -> Option<&'static Extension> {
    let mut entry = extension(ext)?;
    while let Extension::SameAs(other) = entry {
        entry = extension(other.as_bytes())?;
    }
    Some(entry)
}

/// The types that a file with this extension may have.
fn types_of(entry: &'static Extension) -> &'static [&'static str] {
    match entry {
        Extension::SameAs(_) => &[],
        Extension::Type(file_type, _) => std::slice::from_ref(file_type),
        Extension::Types(types, _) => types,
    }
}

/// MIME type for a file type.
pub fn mime_type(file_type: impl AsRef<[u8]>) -> Option<&'static str> {
    MIME_TYPES.look_up(file_type.as_ref())
}

/// The type that an extension belongs to. `None` if it isn't known, is another name of an extension, or may belong to
/// several types.
pub fn root_type(ext: &[u8]) -> Option<&'static str> {
    match extension(ext)? {
        Extension::Type(file_type, _) => Some(file_type),
        _ => None,
    }
}

/// Is this a known type or extension (in upper case)?
pub fn is_known(ext: &[u8]) -> bool {
    extension(ext).is_some()
}

/// The other extension that has the same meaning as this one.
pub fn same_as(ext: &[u8]) -> Option<&'static str> {
    match extension(ext)? {
        Extension::SameAs(other) => Some(other),
        _ => None,
    }
}

/// Is this file type or extension based on TIFF?
pub fn is_tiff_based(ext: &[u8]) -> bool {
    resolve(ext).is_some_and(|e| types_of(e).first() == Some(&"TIFF"))
}

/// The function that reads files of a type.
pub fn reader(file_type: impl AsRef<[u8]>) -> Option<FileFn> {
    READERS.look_up(file_type.as_ref())
}

/// The function that writes files of a type, unless it is based on JPEG or TIFF.
pub fn writer(file_type: impl AsRef<[u8]>) -> Option<FileFn> {
    WRITERS.look_up(file_type.as_ref())
}

/// Is this type only recognized?
pub fn is_unsupported(file_type: impl AsRef<[u8]>) -> bool {
    UNSUPPORTED.has(file_type.as_ref())
}

/// All file types that are tested, in this order. Types with weak signatures are at the end of the list.
pub fn tested_types() -> &'static [&'static str] {
    TESTED
}

/// Does the type have a magic number that isn't reliable?
pub fn has_weak_magic(file_type: impl AsRef<[u8]>) -> bool {
    WEAK_MAGIC.has(file_type.as_ref())
}

/// Is the file type determined by the function for this type, even if the file isn't processed because `FastScan` is
/// greater than 2?
pub fn is_typed_by_reader(file_type: impl AsRef<[u8]>) -> bool {
    TYPED_BY_READER.has(file_type.as_ref())
}

/// Is this file extension (in upper case) all that is known about a file type? This is the case for unsupported types
/// without magic number.
pub fn is_extension_only(ext: impl AsRef<[u8]>) -> bool {
    is_unsupported(&ext) && !MAGIC_NUMBERS.has(ext.as_ref())
}

/// Extension of a file name in upper case.
pub fn get_file_extension(name: &[u8]) -> Option<Str> {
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
    ext: Str,
    entry: Option<&'static Extension>,
    /// The name without sub-type.
    name: Str,
    /// Text in brackets at the end: "foo" in "PNG (foo)".
    sub_type: Option<Str>,
}

impl Known {
    /// `file` is a file name, an extension or a file type.
    fn new(file: &[u8]) -> Known {
        let mut name = Str::from(file);
        let mut sub_type = None;
        let ext = get_file_extension(file).unwrap_or_else(|| {
            let ext = split_sub_type(file).and_then(|(n, s)| {
                name = n.into();
                sub_type = Some(s.into());
                get_file_extension(n)
            });
            ext.unwrap_or_else(|| name.to_ascii_uppercase().into())
        });
        // look up the file type
        let entry = resolve(&ext);
        Known { ext, entry, name, sub_type }
    }

    /// The types, if they are supported or `any` is set.
    fn types(&self, any: bool) -> &'static [&'static str] {
        match self.entry {
            Some(Extension::Type(file_type, _)) if !any && is_unsupported(file_type) => &[],
            Some(entry) => types_of(entry),
            None => &[],
        }
    }
}

/// Split "PNG (foo)" into name and sub-type.
fn split_sub_type(file: &[u8]) -> Option<(&[u8], &[u8])> {
    let inner = file.strip_suffix(b")")?;
    let i = file.windows(2).position(|w| w == b" (")?;
    Some((&file[..i], inner.get(i + 2..)?))
}

/// Types that a file with this name may have. With `any`, also types that aren't supported. `file` may also be only the
/// extension.
pub fn get_file_types(file: &[u8], any: bool) -> &'static [&'static str] {
    Known::new(file).types(any)
}

/// The type of a file with this name. This is the extension if it may have several types ("DOCX").
pub fn get_file_type(file: &[u8]) -> Option<Str> {
    let known = Known::new(file);
    let first = known.types(false).first()?;
    match known.entry {
        Some(Extension::Types(..)) => Some(known.ext),
        _ => Some((*first).into()),
    }
}

/// Description of the type of a file. This is the name itself if the type isn't known.
pub fn get_file_description(file: &[u8]) -> Str {
    let known = Known::new(file);
    let desc = match known.entry {
        Some(Extension::Type(_, description) | Extension::Types(_, description)) => {
            globals::with(|g| g.file_descriptions.get(&known.ext).copied()).unwrap_or(description).into()
        }
        _ => DESCRIPTIONS.look_up(&known.name).map_or(known.name, Str::from),
    };
    match known.sub_type.filter(|s| !s.is_empty() && *s != "0") {
        Some(s) => [&desc[..], b", ", &s].concat().into(),
        None => desc,
    }
}

/// Use another description for an extension that several types have in common.
pub fn set_file_description(ext: &str, desc: &'static str) {
    globals::with(|g| g.file_descriptions.insert(ext.into(), desc));
}

/// Extensions of all supported file types, sorted. With `any`, also of types which are only recognized.
pub fn supported_extensions(any: bool) -> Vec<&'static str> {
    let is_supported = |ext: &&str| !is_unsupported(ext) && !same_as(ext.as_bytes()).is_some_and(is_unsupported);
    EXTENSIONS.iter().map(|e| e.0).filter(|ext| any || is_supported(ext)).collect()
}

/// The extension, or the whole name if it has none.
fn extension_or_name(file: &[u8]) -> Str {
    get_file_extension(file).unwrap_or_else(|| file.to_ascii_uppercase().into())
}

/// `Some(true)` if this type of file can be written, `Some(false)` if it can't be written because of its extension, and
/// `None` if the type can't be written or isn't recognized.
pub fn can_write(file: &[u8]) -> Option<bool> {
    let file_type = get_file_types(file, false).first()?;
    let ext = extension_or_name(file);
    if let Some(is_disabled) = is_write_disabled(file_type.as_bytes(), &ext) {
        // can't write TIFF files with certain extensions (various RAW formats)
        return Some(!is_disabled);
    }
    if let Some(extensions) = WRITABLE_EXTENSIONS.look_up(file_type) {
        return extensions.iter().any(|e| ext == *e).then_some(true);
    }
    WRITABLE.contains(file_type).then_some(true)
}

/// Is an extension in the list of those that prevent files of a type from being written? `None` if there is no list for
/// the type.
pub fn is_write_disabled(file_type: &[u8], ext: &[u8]) -> Option<bool> {
    Some(NOT_WRITABLE_EXTENSIONS.look_up(file_type)?.iter().any(|e| e.as_bytes() == ext))
}

/// Can a new file of this type be created? `None` if the type isn't recognized.
pub fn can_create(file: &[u8]) -> Option<bool> {
    let file_type = get_file_type(file)?;
    Some(CREATABLE.has(extension_or_name(file)) || CREATABLE.has(file_type))
}

/// Does the start of a file match the magic number of a file type? `None` if there is no magic number for it.
pub fn matches_magic(file_type: impl AsRef<[u8]>, start: &[u8]) -> Option<bool> {
    static MAGIC: [OnceLock<Option<Regex>>; MAGIC_NUMBERS.len()] = [const { OnceLock::new() }; MAGIC_NUMBERS.len()];
    let i = MAGIC_NUMBERS.binary_search_by(|m| m.0.as_bytes().cmp(file_type.as_ref())).ok()?;
    let re = MAGIC[i].get_or_init(|| Regex::new(&[b"^", MAGIC_NUMBERS[i].1].concat(), "s").ok());
    Some(re.as_ref().is_some_and(|re| re.is_match(start)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_by_name() {
        // name, type, types, can_write, can_create, description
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
            assert_eq!(get_file_types(n, false).join(" "), *types, "{name}");
            assert_eq!(can_write(n), *write, "{name}");
            assert_eq!(can_create(n), *create, "{name}");
            assert_eq!(get_file_description(n), *desc, "{name}");
        }
        assert_eq!(get_file_types(b"a.tar", true), ["TAR"]);
        assert_eq!(get_file_description(b"Win32 EXE"), "Windows 32-bit Executable");
        assert_eq!(get_file_description(b"PNG (foo)"), "Portable Network Graphics, foo");
        assert_eq!(supported_extensions(false).len(), 334);
        assert_eq!(supported_extensions(true).len(), 352);
        assert_eq!(supported_extensions(false)[..5], ["360", "3FR", "3G2", "3GP", "3GP2"]);
        assert!(is_tiff_based(b"NEF") && is_tiff_based(b"TIF") && !is_tiff_based(b"JPG"));
    }

    #[test]
    fn functions() {
        assert_eq!(reader("PNG").unwrap().module, "PNG");
        assert_eq!(reader("CRW").unwrap().module, "CanonRaw");
        assert!(reader("TAR").is_none() && is_unsupported("TAR"));
        assert!(writer("PNG").is_some() && writer("JPEG").is_none());
        assert!(is_extension_only("DIR"));
        assert!(!is_extension_only("TAR"));
        assert!(!is_extension_only("PNG"));
        assert!(has_weak_magic("MP3") && !has_weak_magic("ZIP"));
        assert!(is_typed_by_reader("XMP") && !is_typed_by_reader("PNG"));
        assert_eq!(tested_types().len(), 113);
        // all types are known
        let types = EXTENSIONS.iter().flat_map(|e| types_of(&e.1)).chain(TESTED);
        for file_type in types {
            assert!(reader(file_type).is_some() || is_unsupported(file_type), "{file_type}");
        }
    }

    #[test]
    fn lists_are_sorted() {
        assert!(EXTENSIONS.is_sorted_by_key(|e| e.0) && MAGIC_NUMBERS.is_sorted_by_key(|m| m.0));
        assert!(READERS.is_sorted_by_key(|r| r.0) && WRITERS.is_sorted_by_key(|w| w.0));
        assert!(MIME_TYPES.is_sorted() && DESCRIPTIONS.is_sorted() && NORMAL_EXTENSIONS.is_sorted());
        assert!(UNSUPPORTED.is_sorted() && CREATABLE.is_sorted() && TYPED_BY_READER.is_sorted());
    }

    #[test]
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
        for (ty, re) in MAGIC_NUMBERS {
            assert!(Regex::new(re, "s").is_ok(), "{ty}");
        }
    }
}
