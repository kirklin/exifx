// SPDX-License-Identifier: GPL-3.0-or-later
//! File types: identification by extension and contents.
//!
//! The types are defined in static tables; a configuration file may add more ([`UserTypes`]).

use super::globals;
use crate::data::{Kind, Node};
use crate::pdata;
use crate::perl::{symtab, Hv, PStr, Regex, Sv};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::HashMap;
use std::rc::Rc;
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

/// Limit for following aliases: types in a configuration file could refer to each other.
const MAX_ALIASES: usize = 100;

/// Entry of `%fileTypeLookup`.
#[derive(Clone)]
enum Entry {
    /// The same as this extension.
    Alias(PStr),
    /// Several types if the type of the file has to be determined from its contents.
    Types { types: Vec<PStr>, is_list: bool, description: PStr },
}

impl Entry {
    fn from_node(n: Node) -> Entry {
        if n.kind() != Kind::List {
            return Entry::Alias(n.to_pstr());
        }
        let types = n.at(0);
        let is_list = types.is_some_and(|t| t.kind() == Kind::List);
        let types = match types {
            Some(t) if is_list => t.items().map(Node::to_pstr).collect(),
            t => t.map(Node::to_pstr).into_iter().collect(),
        };
        Entry::Types { types, is_list, description: n.at(1).map(Node::to_pstr).unwrap_or_default() }
    }

    fn from_sv(v: &Sv) -> Entry {
        let Some(list) = v.as_list() else { return Entry::Alias(v.to_pstr()) };
        let types = list.first().cloned().unwrap_or_default();
        let description = list.get(1).map(Sv::to_pstr).unwrap_or_default();
        match types.as_list() {
            Some(l) => Entry::Types { types: l.iter().map(Sv::to_pstr).collect(), is_list: true, description },
            None => Entry::Types { types: vec![types.to_pstr()], is_list: false, description },
        }
    }

    fn built_in(ext: &[u8]) -> Option<Entry> {
        pdata!("Image::ExifTool::fileTypeLookup").lookup(ext).map(Entry::from_node)
    }

    /// `$fileTypeLookup{$ext}`
    fn lookup(ext: &[u8]) -> Option<Entry> {
        user_types().map_or_else(|| Entry::built_in(ext), |u| u.lookup(ext))
    }

    /// The entry with types for an extension.
    fn resolve(ext: &[u8]) -> Option<Entry> {
        let mut entry = Entry::lookup(ext)?;
        for _ in 0..MAX_ALIASES {
            let Entry::Alias(ext) = &entry else { return Some(entry) };
            entry = Entry::lookup(ext)?;
        }
        None
    }
}

/// File types added by a configuration file (`%Image::ExifTool::UserDefined::FileTypes`).
#[derive(Default)]
pub struct UserTypes {
    lookup: FxHashMap<PStr, Entry>,
    /// Types that aren't based on another one, so they are recognized but not supported.
    unsupported: FxHashSet<PStr>,
    /// Magic numbers of these types (`None` if the regular expression is invalid).
    magic: Vec<(PStr, Option<Regex>)>,
    /// Extensions of files that can't be written, by their type.
    no_write: FxHashMap<PStr, Vec<PStr>>,
    mime: FxHashMap<PStr, PStr>,
    /// `@fileTypes` if Perl code has used it
    tested: Option<Vec<PStr>>,
}

impl UserTypes {
    fn lookup(&self, ext: &[u8]) -> Option<Entry> {
        self.lookup.get(ext).cloned().or_else(|| Entry::built_in(ext))
    }

    /// Take over what Perl code has added to the hashes of ExifTool.pm, or changed there.
    fn take_changes(&mut self) {
        let lookup = changed_entries("Image::ExifTool::fileTypeLookup");
        self.lookup.extend(lookup.into_iter().map(|(ext, v)| (ext, Entry::from_sv(&v))));
        let mime = changed_entries("Image::ExifTool::mimeType");
        self.mime.extend(mime.into_iter().map(|(ty, v)| (ty, v.to_pstr())));
        let magic = changed_entries("Image::ExifTool::magicNumber");
        self.magic.extend(magic.into_iter().map(|(ty, v)| (ty, magic_regex(&v.to_pstr()))));
        for (ty, list) in changed_entries("Image::ExifTool::noWriteFile") {
            let Some(list) = list.as_list() else { continue };
            self.no_write.entry(ty).or_default().extend(list.iter().map(Sv::to_pstr));
        }
        let tested = symtab::find(b"Image::ExifTool::fileTypes").and_then(|g| g.used_array());
        self.tested = tested.map(|types| types.borrow().iter().map(Sv::to_pstr).collect());
    }

    /// Add one of the types.
    fn define(&mut self, file_type: PStr, def: &Sv) {
        let Some(info) = def.as_hash() else {
            self.lookup.insert(file_type, Entry::from_sv(def));
            return;
        };
        let text = |key: &str| info.get(key.as_bytes()).filter(|v| v.truthy()).map(Sv::to_pstr);
        let description = text("Description");
        if let Some(mut base) = text("BaseType") {
            let entry = match description {
                Some(description) => Entry::Types { types: vec![base.clone()], is_list: false, description },
                None => Entry::Alias(base.clone()),
            };
            self.lookup.insert(file_type.clone(), entry);
            if info.get(&b"Writable"[..]).is_some_and(|w| w.is_defined() && !w.truthy()) {
                // first make sure we are using an actual base type and not a derived type
                for _ in 0..MAX_ALIASES {
                    let Some(Entry::Alias(next)) = self.lookup(&base) else { break };
                    base = next;
                }
                // mark this type as not writable
                self.no_write.entry(base).or_default().push(file_type.clone());
            }
        } else {
            let description = description.unwrap_or_else(|| file_type.clone());
            let entry = Entry::Types { types: vec![file_type.clone()], is_list: false, description };
            self.lookup.insert(file_type.clone(), entry);
            self.unsupported.insert(file_type.clone());
            if let Some(magic) = text("Magic") {
                self.magic.push((file_type.clone(), magic_regex(&magic)));
            }
        }
        if let Some(mime) = info.get(&b"MIMEType"[..]).filter(|m| m.is_defined()) {
            self.mime.insert(file_type, mime.to_pstr());
        }
    }
}

fn user_types() -> Option<Rc<UserTypes>> {
    globals::with(|g| g.user_types.clone())
}

/// The regular expression for a magic number at the start of a file.
fn magic_regex(magic: &[u8]) -> Option<Regex> {
    Regex::new(&[b"^", magic].concat(), "s").ok()
}

/// The entries of one of ExifTool's hashes that Perl code has added or changed.
fn changed_entries(name: &str) -> Vec<(PStr, Sv)> {
    fn is_same(old: Node, new: &Sv) -> bool {
        match new.as_list() {
            Some(l) => {
                old.kind() == Kind::List
                    && old.items().count() == l.len()
                    && old.items().zip(l.iter()).all(|(o, n)| is_same(o, n))
            }
            None => old.kind() != Kind::List && old.to_pstr() == new.to_pstr(),
        }
    }
    let Some(used) = symtab::find(name.as_bytes()).and_then(|g| g.used_hash()) else { return Vec::new() };
    let Some(hash) = used.as_hash() else { return Vec::new() };
    let old = Node::root(name);
    let is_new = |(k, v): &(&PStr, &Sv)| !old.and_then(|o| o.lookup(k)).is_some_and(|o| is_same(o, v));
    hash.iter().filter(is_new).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Add the file types defined in a configuration file. Each one has a hash with `BaseType`,
/// `Description`, `Magic`, `MIMEType` and `Writable`. (The file may also have changed the hashes
/// of ExifTool.)
pub fn define_types(defs: &Hv) {
    let mut user = UserTypes::default();
    user.take_changes();
    let mut names: Vec<&PStr> = defs.keys().collect();
    names.sort();
    for name in names {
        user.define(name.to_ascii_uppercase().into(), &defs[name]);
    }
    globals::with(|g| g.user_types = Some(Rc::new(user)));
}

/// `$mimeType{$type}`: MIME type for a file type.
pub fn mime_type(file_type: impl AsRef<[u8]>) -> Option<PStr> {
    let file_type = file_type.as_ref();
    let user = user_types().and_then(|u| u.mime.get(file_type).cloned());
    user.or_else(|| pdata!("Image::ExifTool::mimeType").lookup(file_type).map(Node::to_pstr))
}

/// `$fileTypeLookup{$ext}[0]`: the type that an extension belongs to. `None` if it isn't known,
/// is another name of an extension, or may belong to several types.
pub fn root_type(ext: &[u8]) -> Option<PStr> {
    match Entry::lookup(ext)? {
        Entry::Types { types, is_list: false, .. } => types.into_iter().next(),
        _ => None,
    }
}

/// Is this a known type or extension (in upper case)?
pub fn is_known(ext: &[u8]) -> bool {
    Entry::lookup(ext).is_some()
}

/// `$moduleName{$type}`: the module for a file type, or `None` if it has the same name
/// as the type.
pub fn module(file_type: impl AsRef<[u8]>) -> Option<Module> {
    let file_type = file_type.as_ref();
    if user_types().is_some_and(|u| u.unsupported.contains(file_type)) {
        return Some(Module::Unsupported);
    }
    let n = pdata!("ExifTool.pm/moduleName").lookup(file_type)?;
    Some(match (n.kind(), n.text()) {
        (Kind::Int, _) => Module::Unsupported,
        (_, "") => Module::Core,
        (_, m) => Module::Named(m),
    })
}

/// `@fileTypes`: all file types that are tested, in this order. Types with weak
/// signatures are at the end of the list.
pub fn tested_types() -> impl Iterator<Item = PStr> {
    let built_in = || pdata!("@Image::ExifTool::fileTypes").items().map(Node::to_pstr);
    let user = user_types();
    let changed = user.as_ref().and_then(|u| u.tested.clone());
    let mut types: Vec<PStr> = changed.unwrap_or_else(|| built_in().collect());
    if let Some(u) = user {
        for (t, _) in u.magic.iter().filter(|(t, _)| u.unsupported.contains(t)) {
            if !types.contains(t) {
                types.push(t.clone());
            }
        }
    }
    types.into_iter()
}

/// Is this a type for which a module of the user is needed, since ExifTool doesn't have one?
pub fn needs_own_module(file_type: &[u8]) -> bool {
    module(file_type).is_none() && user_types().is_some_and(|u| u.lookup.contains_key(file_type) || u.tested.is_some())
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
        && !user_types().is_some_and(|u| u.magic.iter().any(|(t, _)| *t == *ext))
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
    /// The type (or list of types) and a description.
    entry: Option<Entry>,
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
        // look up the file type
        let entry = Entry::resolve(&ext);
        Known { ext, entry, name, sub_type }
    }

    /// The types if they are supported (unless `any` is set), and whether it is a list.
    fn types(&self, any: bool) -> Option<(&[PStr], bool)> {
        let Some(Entry::Types { types, is_list, .. }) = &self.entry else { return None };
        // return only supported file types
        let supported = *is_list || types.first().is_some_and(|t| module(t) != Some(Module::Unsupported));
        (any || supported).then_some((types, *is_list))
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
    Known::new(file).types(any).map(|(types, _)| types.to_vec()).unwrap_or_default()
}

/// `GetFileType($file)` in scalar context: the type of a file with this name. This is the
/// extension if it may have several types ("DOCX").
pub fn get_file_type(file: &[u8]) -> Option<PStr> {
    let known = Known::new(file);
    let (types, is_list) = known.types(false)?;
    if is_list { Some(known.ext) } else { types.first().cloned() }
}

/// `GetFileType($file, 1)`: description of the type of a file. This is the name itself if
/// the type isn't known.
pub fn get_file_description(file: &[u8]) -> PStr {
    let known = Known::new(file);
    let desc = match known.entry {
        Some(Entry::Types { description, .. }) => {
            let new = globals::with(|g| g.file_descriptions.get(&known.ext).copied());
            new.map_or(description, PStr::from)
        }
        _ => pdata!("ExifTool.pm/fileDescription").lookup(&known.name).map_or(known.name, Node::to_pstr),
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
    let is_supported = |ext: &PStr| {
        let module = module(ext).or_else(|| match Entry::lookup(ext)? {
            Entry::Alias(file_type) => module(file_type),
            Entry::Types { .. } => None,
        });
        module != Some(Module::Unsupported)
    };
    let user: Vec<PStr> = user_types().map(|u| u.lookup.keys().cloned().collect()).unwrap_or_default();
    let built_in = pdata!("Image::ExifTool::fileTypeLookup").iter().map(|(ext, _)| PStr::from_static(ext));
    let mut v: Vec<PStr> = built_in.chain(user).filter(|ext| any || is_supported(ext)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The extension, or the whole name if it has none.
fn extension_or_name(file: &[u8]) -> PStr {
    get_file_extension(file).unwrap_or_else(|| file.to_ascii_uppercase().into())
}

/// `CanWrite($file)`: `Some(true)` if this type of file can be written, `Some(false)` if it can't be
/// written because of its extension, and `None` if the type can't be written or isn't recognized.
pub fn can_write(file: &[u8]) -> Option<bool> {
    match can_write_value(file) {
        Sv::Str(_) => Some(false),
        v => v.truthy().then_some(true),
    }
}

/// `CanWrite($file)` as in Perl: 1 if the file can be written, 0 or "" if it can't because of its
/// extension, and undef for other types.
///
/// @perl Image::ExifTool::CanWrite
pub(crate) fn can_write_value(file: &[u8]) -> Sv {
    let Some(ty) = get_file_types(file, false).into_iter().next() else { return Sv::Undef };
    let ext = extension_or_name(file);
    if let Some(is_disabled) = is_write_disabled(&ty, &ext) {
        // can't write TIFF files with certain extensions (various RAW formats)
        return if is_disabled { "".into() } else { 1.into() };
    }
    if let Some(l) = pdata!("ExifTool.pm/onlyWriteFile").lookup(&ty) {
        return i64::from(l.items().any(|e| ext == e.bytes())).into();
    }
    if pdata!("@ExifTool.pm/writeTypes").items().any(|t| ty == t.bytes()) { 1.into() } else { Sv::Undef }
}

/// Is an extension in the list of those that prevent files of a type from being written
/// (`%noWriteFile`)? `None` if there is no list for the type.
pub fn is_write_disabled(file_type: &[u8], ext: &[u8]) -> Option<bool> {
    let user = user_types().and_then(|u| u.no_write.get(file_type).map(|l| l.iter().any(|e| *e == *ext)));
    let built_in = pdata!("Image::ExifTool::noWriteFile").lookup(file_type).map(|l| l.items().any(|e| e.bytes() == ext));
    match (user, built_in) {
        (None, None) => None,
        (user, built_in) => Some(user == Some(true) || built_in == Some(true)),
    }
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
    let file_type = file_type.as_ref();
    if let Some(user) = user_types() {
        if let Some((_, re)) = user.magic.iter().find(|(t, _)| *t == *file_type) {
            return Some(re.as_ref().is_some_and(|re| re.is_match(start)));
        }
    }
    let (src, re) = magic.get(file_type)?;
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
        for (name, value) in [("a.jpg", Some("1")), ("a.svg", Some("")), ("a.avi", Some("0")), ("a.txt", None)] {
            assert_eq!(can_write_value(name.as_bytes()).defined().map(|v| v.to_text()).as_deref(), value, "{name}");
        }
        assert_eq!(join(&get_file_types(b"a.tar", true)), "TAR");
        assert_eq!(get_file_description(b"Win32 EXE"), "Windows 32-bit Executable");
        assert_eq!(get_file_description(b"PNG (foo)"), "Portable Network Graphics, foo");
        assert_eq!(supported_extensions(false).len(), 334);
        assert_eq!(supported_extensions(true).len(), 352);
        assert_eq!(join(&supported_extensions(false)[..5]), "360 3FR 3G2 3GP 3GP2");
    }

    #[test]
    fn user_types() {
        let info = |list: &[(&str, Sv)]| Sv::hash(list.iter().map(|(k, v)| (PStr::from(*k), v.clone())).collect());
        let mut defs = Hv::new();
        let xxx = [("BaseType", "JPG".into()), ("Writable", Sv::Int(0)), ("MIMEType", "image/xxx".into())];
        defs.insert("xxx".into(), info(&xxx));
        defs.insert("YYY".into(), info(&[("Magic", "\\x02y".into()), ("Description", "Y file".into())]));
        defs.insert("zzz".into(), "yyy".into());
        define_types(&defs);
        // (results of the functions in ExifTool with these types in a configuration file)
        assert_eq!(get_file_type(b"a.xxx").unwrap(), "JPEG");
        assert_eq!((can_write(b"a.xxx"), can_write(b"a.jpg")), (Some(false), Some(true)));
        assert_eq!(get_file_type(b"a.yyy"), None);
        assert_eq!(join(&get_file_types(b"a.yyy", true)), "YYY");
        assert_eq!(get_file_description(b"a.yyy"), "Y file");
        assert_eq!(get_file_description(b"a.xxx"), "Joint Photographic Experts Group");
        assert_eq!(module("YYY"), Some(Module::Unsupported));
        assert_eq!(matches_magic("YYY", b"\x02yz"), Some(true));
        assert_eq!(tested_types().last().unwrap(), "YYY");
        assert_eq!((mime_type("XXX"), mime_type("YYY")), (Some("image/xxx".into()), None));
        assert_eq!((supported_extensions(false).len(), supported_extensions(true).len()), (336, 355));
        globals::with(|g| g.user_types = None);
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
        assert_eq!(tested_types().count(), 113);
        assert_eq!(TEST_LEN, pdata!("$Image::ExifTool::testLen").to_int());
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
        for (ty, re) in pdata!("Image::ExifTool::magicNumber").iter() {
            assert!(Regex::new(re.bytes(), "s").is_ok(), "{}", String::from_utf8_lossy(ty));
        }
    }
}
