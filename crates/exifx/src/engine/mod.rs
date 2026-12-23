// SPDX-License-Identifier: GPL-3.0-or-later
//! The core of ExifTool: the object that holds what is found in a file, and
//! everything needed to look up, convert and return tags.
//!
//! | Module | Contents |
//! |---|---|
//! | [`tag`], [`table`] | tag definitions and tables |
//! | [`modules`] | which parts of ExifTool would be loaded |
//! | [`options`] | API options |
//! | [`binary`], [`charset`] | numbers and text in binary data |
//! | [`raf`], [`out`], [`files`] | reading and writing files |
//! | [`dirs`], [`binary_data`], [`found`] | processing directories and storing tags |
//! | [`extract`] | reading a file from start to end |
//! | [`info`], [`value`], [`composite`] | returning tags and their values |
//! | [`convert`] | conversions shared by many formats |
//! | [`filetype`] | file type identification |
//! | [`jpeg`], [`tiff`] | JPEG files, and TIFF files and data |
//! | [`insert`], [`expression`] | tag values in strings (`-p`), and changes of these values |
//! | [`lists`] | lists of all tags and groups |
//! | [`image_hash`] | hash of the image data |
//! | [`generate`] | generated values: current time, unique IDs |
//! | [`verbose`] | verbose output and hex dumps |

pub mod binary;
pub mod binary_data;
pub mod charset;
pub mod composite;
pub mod convert;
pub mod dirinfo;
pub mod dirs;
pub mod expression;
pub mod extract;
pub mod files;
pub mod filetype;
pub mod found;
pub mod generate;
pub(crate) mod geolocate;
pub mod globals;
pub mod image_hash;
pub mod info;
pub mod insert;
pub mod jpeg;
pub mod lists;
pub mod lookup;
pub mod modules;
pub mod options;
pub mod out;
pub mod patches;
pub mod raf;
pub mod shortcuts;
pub mod stack;
pub mod stdio;
pub mod table;
pub mod tag;
pub mod tiff;
pub mod trailer;
pub mod value;
pub mod verbose;

use crate::formats::html_dump::HtmlDump;
use crate::lang::Language;
use crate::value::{HashRef, Str, Value};
use crate::write::fixup::FixupRef;
use crate::write::state::WriteState;
use indexmap::{IndexMap, IndexSet};
use options::Options;
use raf::Raf;
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};
use tag::TagRef;
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::rc::Rc;

/// Hash that remembers insertion order, for lookups that are listed.
pub type FxIndexMap<K, V> = IndexMap<K, V, FxBuildHasher>;
pub type FxIndexSet<K> = IndexSet<K, FxBuildHasher>;

/// Escaping applied to returned values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Escape {
    Xml,
    Html,
}

/// Information about one instance of a tag.
#[derive(Clone, Default, Debug)]
pub struct TagExtra {
    /// Group names for families that differ from the definition of the tag.
    pub g0: Option<Str>,
    pub g1: Option<Str>,
    /// Document number ("1-2").
    pub g3: Option<Str>,
    /// Metadata path.
    pub g5: Option<Str>,
    /// EXIF format.
    pub g6: Option<Str>,
    /// Alternate file ("File1").
    pub g8: Option<Str>,
    /// Original binary value.
    pub bin_val: Option<Str>,
    /// Original fractions of rational numbers.
    pub rational: Option<Str>,
    /// Items of a list when the NoList option of `ListItem` etc. is in effect.
    pub no_list: Option<Vec<Value>>,
    pub no_list_del: bool,
    /// Names and list indices of the XMP properties that contain the value.
    pub struct_props: Option<Vec<Vec<Str>>>,
    /// Pointers in maker notes that were extracted as a block.
    pub fixup: Option<FixupRef>,
    /// Everything else by its name.
    pub other: Vec<(&'static str, Value)>,
}

impl TagExtra {
    /// Group name for a family.
    pub fn group(&self, family: i64) -> Option<&Str> {
        match family {
            0 => self.g0.as_ref(),
            1 => self.g1.as_ref(),
            3 => self.g3.as_ref(),
            5 => self.g5.as_ref(),
            6 => self.g6.as_ref(),
            8 => self.g8.as_ref(),
            _ => None,
        }
    }

    pub fn set_group(&mut self, family: i64, name: Str) {
        let g = match family {
            0 => &mut self.g0,
            1 => &mut self.g1,
            3 => &mut self.g3,
            5 => &mut self.g5,
            6 => &mut self.g6,
            8 => &mut self.g8,
            _ => return,
        };
        *g = Some(name);
    }

    /// One of the values without a field here.
    pub fn get(&self, key: &str) -> Value {
        debug_assert!(!matches!(key, "BinVal" | "Rational" | "Struct" | "Fixup" | "NoList"), "{key} has a field");
        self.other.iter().find(|(k, _)| *k == key).map_or(Value::Undef, |(_, v)| v.clone())
    }

    pub fn set(&mut self, key: &'static str, v: impl Into<Value>) {
        let v = v.into();
        match self.other.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = v,
            None => self.other.push((key, v)),
        }
    }
}

/// The ExifTool object.
///
/// What the core remembers about a file has a field here. Everything else, such as the model of the camera and other values
/// that the formulas of tag tables need, is read with [`ExifTool::get`] and changed with [`ExifTool::set`].
pub struct ExifTool {
    pub options: Options,

    // ---- what was found in the file: all are keyed by tag key ("Make (1)") ----
    /// `VALUE`: raw values.
    pub value: FxHashMap<Str, Value>,
    /// `TAG_INFO`: definitions.
    pub tag_info: FxHashMap<Str, TagRef>,
    /// `FILE_ORDER`: order in the file. Fractions are used to insert tags.
    pub file_order: FxHashMap<Str, f64>,
    /// `TAG_EXTRA`
    pub tag_extra: FxHashMap<Str, TagExtra>,
    /// `PRIORITY`: only for tags with a priority other than 0.
    pub priority: FxHashMap<Str, i64>,
    /// `BOTH`: cached ValueConv and PrintConv values.
    pub both: FxHashMap<Str, (Value, Value)>,

    // ---- state while reading a file --------------------------------------------
    /// `FILENAME`
    pub filename: Option<Str>,
    /// `RAF`: the file being read.
    pub raf: Option<Raf>,
    /// `FILE_TYPE`: type determined from the extension or contents of the file.
    pub file_type: Str,
    /// `FILE_EXT`: upper case file extension.
    pub file_ext: Option<Str>,
    /// `TIFF_TYPE`: type of TIFF data (APP1, TIFF, NEF...)
    pub tiff_type: Str,
    /// `BASE`: added to file positions of embedded data.
    pub base: i64,
    /// `DIR_NAME`: directory being processed.
    pub dir_name: Option<Str>,
    /// `PATH`: names of all directories being processed.
    pub path: Vec<Str>,
    /// Number of files that contain the current one.
    pub(crate) embedded_level: usize,
    /// `INDENT`: for verbose messages.
    pub indent: String,
    /// `DOC_NUM`: number of the embedded document being processed ("1-2").
    pub doc_num: Value,
    /// `DOC_COUNT`
    pub doc_count: i64,
    /// `HAS_DOC`
    pub has_doc: FxHashSet<Str>,
    /// `SET_GROUP0`, `SET_GROUP1`: override groups of all tags.
    pub set_group0: Option<Str>,
    pub set_group1: Option<Str>,
    /// `NUM_FOUND`: number of tags found, including duplicates.
    pub num_found: i64,
    /// `LIST_TAGS`: tag keys of active lists by [address](addr) of their definition.
    pub list_tags: FxHashMap<usize, Str>,
    /// `NO_LIST`: if this is set (even to false), further items of a list are collected in
    /// [`TagExtra::no_list`] instead of the value. If it is true, no new list is started.
    pub no_list: Option<bool>,
    /// `DUPL_TAG`: last index used for duplicates.
    pub dupl_tag: FxHashMap<Str, i64>,
    /// `COMP_KEYS`: references to a tag key from the values of Composite tags.
    pub comp_keys: FxHashMap<Str, Vec<(HashRef, Str)>>,
    /// `PROCESSED`: directory names by file position.
    pub processed: FxHashMap<i64, Str>,
    /// `DIR_COUNT`
    pub dir_count: FxHashMap<Str, i64>,
    /// `FOUND_DIR`
    pub found_dir: FxHashSet<Str>,
    /// `PRIORITY_DIR`
    pub priority_dir: Str,
    /// `LOW_PRIORITY_DIR`
    pub low_priority_dir: FxHashSet<Str>,
    /// `WAS_WARNED`: how often each warning was issued.
    pub was_warned: FxIndexMap<Str, i64>,
    /// `NO_UNKNOWN`: don't generate definitions for unknown tags.
    pub no_unknown: bool,
    /// `EXIF_DATA`, `EXIF_POS`, `FIRST_EXIF_POS`
    pub exif_data: Option<Str>,
    /// Changes of the data that ExifTool makes in place
    pub patches: patches::Patches,
    pub exif_pos: Option<i64>,
    pub first_exif_pos: Option<i64>,
    /// `HTML_DUMP`
    pub html_dump: Option<Box<HtmlDump>>,
    /// `ImageDataHash`: created if this tag was requested.
    pub image_hash: Option<image_hash::ImageHash>,

    // ---- what was requested -----------------------------------------------------
    /// `REQUESTED_TAGS`: tags given as arguments.
    pub requested_tags: Vec<Str>,
    /// `REQ_TAG_LOOKUP`: lower case names of requested tags and groups ("exif:").
    pub req_tag_lookup: FxHashSet<Str>,
    /// Settings when reading the current file was started.
    pub(crate) call: extract::CallState,
    /// `EXCL_TAG_LOOKUP`: lower case names of excluded tags.
    pub excl_tag_lookup: FxHashSet<Str>,
    /// `EXCL_XMP_LOOKUP`
    pub excl_xmp_lookup: Option<FxHashSet<Str>>,
    /// `FOUND_TAGS`: keys of the tags to return.
    pub found_tags: Option<Vec<Str>>,

    // ---- other ------------------------------------------------------------------
    /// `CUR_LANG`: translations for the current language.
    pub cur_lang: Option<Language>,
    /// `ESCAPE_PROC`
    pub escape_proc: Option<Escape>,
    /// `GLOBAL_TIME_OFFSET`
    pub global_time_offset: Option<Value>,
    /// `ALT_EXIFTOOL`: objects for alternate files by group ("File1").
    pub alt_exiftool: FxIndexMap<Str, EtHandle>,
    /// `Cleanup`: functions to call after reading a file.
    pub cleanup: Vec<fn(&mut ExifTool)>,
    /// `FILE_SEQUENCE`, `FILES_WRITTEN`
    pub file_sequence: i64,
    pub files_written: i64,
    /// Everything used only when writing.
    pub w: WriteState,
    /// Everything used only for QuickTime files.
    pub qt: crate::formats::quicktime::State,
    /// All other members.
    pub members: FxHashMap<Str, Value>,
    /// State of format modules: see [`ExifTool::state`].
    state: FxHashMap<TypeId, Box<dyn Any>>,
    kept_state: FxHashMap<TypeId, Box<dyn Any>>,
}

/// Address identifying a tag definition.
pub fn addr(t: &TagRef) -> usize {
    Rc::as_ptr(t) as *const u8 as usize
}

impl ExifTool {
    pub fn new() -> ExifTool {
        let mut et = ExifTool {
            options: Options::default(),
            value: FxHashMap::default(),
            tag_info: FxHashMap::default(),
            file_order: FxHashMap::default(),
            tag_extra: FxHashMap::default(),
            priority: FxHashMap::default(),
            both: FxHashMap::default(),
            filename: None,
            raf: None,
            file_type: Str::EMPTY,
            file_ext: None,
            tiff_type: Str::EMPTY,
            base: 0,
            dir_name: None,
            path: Vec::new(),
            embedded_level: 0,
            indent: String::new(),
            doc_num: Value::Undef,
            doc_count: 0,
            has_doc: FxHashSet::default(),
            set_group0: None,
            set_group1: None,
            num_found: 0,
            list_tags: FxHashMap::default(),
            no_list: None,
            dupl_tag: FxHashMap::default(),
            comp_keys: FxHashMap::default(),
            processed: FxHashMap::default(),
            dir_count: FxHashMap::default(),
            found_dir: FxHashSet::default(),
            priority_dir: Str::EMPTY,
            low_priority_dir: FxHashSet::default(),
            was_warned: FxIndexMap::default(),
            no_unknown: false,
            exif_data: None,
            patches: patches::Patches::default(),
            exif_pos: None,
            first_exif_pos: None,
            html_dump: None,
            image_hash: None,
            requested_tags: Vec::new(),
            req_tag_lookup: FxHashSet::default(),
            call: extract::CallState::default(),
            excl_tag_lookup: FxHashSet::default(),
            excl_xmp_lookup: None,
            found_tags: None,
            cur_lang: None,
            escape_proc: None,
            global_time_offset: None,
            alt_exiftool: FxIndexMap::default(),
            cleanup: Vec::new(),
            file_sequence: 0,
            files_written: 0,
            w: WriteState::default(),
            qt: Default::default(),
            members: FxHashMap::default(),
            state: FxHashMap::default(),
            kept_state: FxHashMap::default(),
        };
        et.clear_options(); // create default options
        // initialize our new groups for writing
        et.set_new_groups(&[]);
        // make sure our main Exif tag table has been loaded
        table::table("Exif::Main");
        et
    }

    /// Reset members before reading or writing a new file.
    pub fn init(&mut self) {
        // delete all DataMember variables (lower-case names)
        self.members.retain(|k, _| !k.iter().any(u8::is_ascii_lowercase));
        self.state.clear();
        self.cleanup.clear();
        // reset static variables
        let utc = self.options.keep_utc_time.clone();
        let res = self.options.system_time_res.to_int();
        globals::with(|g| {
            g.keep_utc_time = utc;
            g.system_time_res = res;
            g.file_descriptions.clear();
        });
        self.found_tags = None;
        self.exif_data = None;
        self.patches = patches::Patches::default();
        self.exif_pos = None;
        self.first_exif_pos = None;
        self.html_dump = None;
        self.image_hash = None;
        self.set_group0 = None;
        self.set_group1 = None;
        self.doc_num = Value::Undef;
        self.doc_count = 0;
        self.base = 0;
        self.file_order.clear();
        self.value.clear();
        self.both.clear();
        self.tag_info.clear();
        self.tag_extra.clear();
        self.priority.clear();
        self.list_tags.clear();
        self.processed.clear();
        self.dir_count.clear();
        self.dupl_tag.clear();
        self.was_warned.clear();
        self.w.init();
        self.qt = Default::default();
        self.found_dir.clear();
        self.comp_keys.clear();
        self.path.clear();
        self.num_found = 0;
        self.indent = "  ".into();
        self.priority_dir = Str::EMPTY;
        self.low_priority_dir.clear();
        self.low_priority_dir.insert("PreviewIFD".into());
        self.tiff_type = Str::EMPTY;
        self.members.remove(&b"FMT_EXPR"[..]);
        self.has_doc.clear();
        for k in ["Make", "Model", "CameraType", "FileType"] {
            self.set(k, "");
        }
        if self.options.html_dump.truthy() {
            modules::require("HtmlDump");
            self.html_dump = Some(Box::default());
        }
    }

    // ---- members ----------------------------------------------------------------

    /// Something that is remembered about the file (undefined if it isn't known). This includes the fields with simple
    /// values, by the names that ExifTool has for them.
    pub fn get(&self, name: impl AsRef<[u8]>) -> Value {
        let name = name.as_ref();
        if name.first().is_some_and(u8::is_ascii_uppercase) {
            let opt = |v: &Option<Str>| Value::from(v.clone());
            match name {
                b"FILENAME" => return opt(&self.filename),
                // (not defined until it is known)
                b"FILE_TYPE" => return Some(self.file_type.clone()).filter(|t| !t.is_empty()).into(),
                b"FILE_EXT" => return opt(&self.file_ext),
                b"TIFF_TYPE" => return self.tiff_type.clone().into(),
                b"BASE" => return self.base.into(),
                b"DIR_NAME" => return opt(&self.dir_name),
                b"INDENT" => return Value::str(&self.indent),
                b"DOC_NUM" => return self.doc_num.clone(),
                b"DOC_COUNT" => return self.doc_count.into(),
                b"SET_GROUP0" => return opt(&self.set_group0),
                b"SET_GROUP1" => return opt(&self.set_group1),
                b"NUM_FOUND" => return self.num_found.into(),
                b"PRIORITY_DIR" => return self.priority_dir.clone().into(),
                b"EXIF_DATA" => return opt(&self.exif_data),
                b"EXIF_POS" => return self.exif_pos.into(),
                b"FIRST_EXIF_POS" => return self.first_exif_pos.into(),
                b"FILE_SEQUENCE" => return self.file_sequence.into(),
                b"FILES_WRITTEN" => return self.files_written.into(),
                b"PATH" => return Value::list(self.path.iter().map(Value::from).collect()),
                b"HTML_DUMP" => return if self.html_dump.is_some() { Value::Int(1) } else { Value::Undef },
                b"CHANGED" => return self.w.changed.into(),
                _ => {}
            }
        }
        self.members.get(name).cloned().unwrap_or_default()
    }

    /// Remember something about the file. Use the field directly if there is one.
    pub fn set(&mut self, name: impl AsRef<[u8]>, val: impl Into<Value>) {
        let name = name.as_ref();
        let v: Value = val.into();
        if name.first().is_some_and(u8::is_ascii_uppercase) {
            let opt = |v: Value| v.defined().map(|v| v.to_str());
            match name {
                b"FILENAME" => return self.filename = opt(v),
                b"FILE_TYPE" => return self.file_type = v.to_str(),
                b"FILE_EXT" => return self.file_ext = opt(v),
                b"TIFF_TYPE" => return self.tiff_type = v.to_str(),
                b"BASE" => return self.base = v.to_int(),
                b"DIR_NAME" => return self.dir_name = opt(v),
                b"INDENT" => return self.indent = v.to_text(),
                b"DOC_NUM" => return self.doc_num = v,
                b"DOC_COUNT" => return self.doc_count = v.to_int(),
                b"SET_GROUP0" => return self.set_group0 = opt(v),
                b"SET_GROUP1" => return self.set_group1 = opt(v),
                b"NUM_FOUND" => return self.num_found = v.to_int(),
                b"PRIORITY_DIR" => return self.priority_dir = v.to_str(),
                b"EXIF_DATA" => return self.exif_data = opt(v),
                b"EXIF_POS" => return self.exif_pos = v.defined().map(|v| v.to_int()),
                b"FIRST_EXIF_POS" => return self.first_exif_pos = v.defined().map(|v| v.to_int()),
                b"FILE_SEQUENCE" => return self.file_sequence = v.to_int(),
                b"FILES_WRITTEN" => return self.files_written = v.to_int(),
                b"PATH" => {
                    self.path = v.as_list().map(|l| l.iter().map(Value::to_str).collect()).unwrap_or_default();
                    return;
                }
                b"CHANGED" => return self.w.changed = v.to_int(),
                _ => {}
            }
        }
        self.members.insert(name.into(), v);
    }

    /// Is this something else than 0 or an empty text?
    pub fn flag(&self, name: impl AsRef<[u8]>) -> bool {
        self.get(name).truthy()
    }

    /// A member as an integer (0 if it doesn't exist).
    pub fn int(&self, name: impl AsRef<[u8]>) -> i64 {
        self.get(name).to_int()
    }

    /// A member as a string (empty if it doesn't exist).
    pub fn str(&self, name: impl AsRef<[u8]>) -> Str {
        self.get(name).to_str()
    }

    /// Is an item in the list with this name?
    pub fn has_item(&self, list: impl AsRef<[u8]>, item: impl AsRef<[u8]>) -> bool {
        matches!(self.get(list), Value::Array(items) if items.borrow().iter().any(|v| v.to_str()[..] == *item.as_ref()))
    }

    /// Forget something, and return what it was.
    pub fn delete(&mut self, name: impl AsRef<[u8]>) -> Value {
        let name = name.as_ref();
        let old = self.get(name);
        if self.members.remove(name).is_none() && old.is_defined() {
            // (it has a field)
            self.set(name, Value::Undef);
        }
        old
    }

    /// What a format module has to remember while reading a file, if tag tables and other
    /// modules don't use it: one value of each type, created when it is first used. Take it
    /// out with [`std::mem::take`] while the object is needed for something else.
    pub fn state<T: Default + 'static>(&mut self) -> &mut T {
        let v = self.state.entry(TypeId::of::<T>()).or_insert_with(|| Box::<T>::default());
        v.downcast_mut().expect("the key is the type of the value")
    }

    /// Like [`state`](Self::state), but it stays for the next files. This is for the members with
    /// upper case names, which ExifTool doesn't delete before it reads another file.
    pub fn kept_state<T: Default + 'static>(&mut self) -> &mut T {
        let v = self.kept_state.entry(TypeId::of::<T>()).or_insert_with(|| Box::<T>::default());
        v.downcast_mut().expect("the key is the type of the value")
    }

    // ---- frequently used settings -------------------------------------------------

    /// The verbose level.
    pub fn verbose(&self) -> i64 {
        self.options.verbose.to_int()
    }

    /// 1 to extract unknown tags, 2 to include those from binary data.
    pub fn unknown(&self) -> i64 {
        self.options.unknown.to_int()
    }

    /// Start the next embedded document.
    pub fn next_doc(&mut self) {
        self.doc_count += 1;
        self.doc_num = Value::Int(self.doc_count);
    }

    /// The file being read. Panics if there is none, so use it only while a file is
    /// processed.
    pub fn raf(&self) -> Raf {
        self.raf.clone().expect("no file is being read")
    }
}

impl Default for ExifTool {
    fn default() -> ExifTool {
        ExifTool::new()
    }
}

/// Shared handle for an ExifTool object other than the current one.
#[derive(Clone)]
pub struct EtHandle(pub Rc<RefCell<ExifTool>>);

impl EtHandle {
    pub fn new(et: ExifTool) -> EtHandle {
        EtHandle(Rc::new(RefCell::new(et)))
    }

    pub fn addr(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiff_type_is_always_defined() {
        // (Init sets it to an empty string. Conversions of files that aren't TIFF files match it
        // with regular expressions, and there is no warning about an uninitialized value.)
        let mut et = ExifTool::new();
        assert!(et.get("TIFF_TYPE").is_defined());
        et.tiff_type = "NEF".into();
        et.init();
        assert!(et.get("TIFF_TYPE").is_defined());
    }
}
