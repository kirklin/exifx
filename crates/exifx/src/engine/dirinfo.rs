// SPDX-License-Identifier: GPL-3.0-or-later
//! Description of a directory being processed, and the parameters for tags in it.

use super::out::OutFile;
use super::raf::Raf;
use super::table::Table;
use super::tag::{TagId, TagRef};
use crate::formats::xmp::ParseOpts;
use crate::tables::def::{FixOffsetFn, ProcessFn};
use crate::value::{LookUp, Str, Value};
use crate::value::num::warn_undef_var;
use crate::write::fixup::FixupRef;
use crate::write::image_data::ImageData;
use crate::write::quicktime::media::ChunkOffsets;
use std::cell::RefCell;
use std::rc::Rc;

/// Where a directory is and how to process it.
///
/// Fields are `None` when they aren't known. The methods give the usual defaults, such as 0 for the start of the directory.
/// Rarely used entries are in `extra`, by the name that ExifTool has for them.
#[derive(Clone, Default)]
pub struct DirInfo {
    /// `DataPt`: data containing the directory.
    pub data_pt: Option<Str>,
    /// `DataPos`: position of the data in the file, relative to `Base`.
    pub data_pos: Option<i64>,
    /// `DataLen`: length of the data.
    pub data_len: Option<i64>,
    /// `DirStart`: start of the directory in the data.
    pub dir_start: Option<i64>,
    /// `DirLen`: length of the directory.
    pub dir_len: Option<i64>,
    /// `Base`: added to offsets in the directory to give file positions.
    pub base: Option<i64>,
    /// `DirName`
    pub dir_name: Option<Str>,
    /// `Parent`: name of the parent directory.
    pub parent: Option<Str>,
    /// `RAF`: file being read.
    pub raf: Option<Raf>,
    /// `OutFile`: file being written.
    pub out_file: Option<OutFile>,
    /// `TagInfo`: definition of the tag that contains the directory.
    pub tag_info: Option<TagRef>,
    /// `Fixup`: pointers that change when the data is moved (writing).
    pub fixup: Option<FixupRef>,
    /// `Offset`: distance of a trailer from the end of the file.
    pub offset: Option<i64>,
    /// `Multi`: process multiple IFDs.
    pub multi: Option<i64>,
    /// `DirID`
    pub dir_id: Option<Value>,
    /// `FixBase`
    pub fix_base: Option<i64>,
    /// `FixOffsets`: corrects the offsets of maker notes.
    pub fix_offset: Option<FixOffsetFn>,
    /// `IsWriting`
    pub is_writing: bool,
    /// `XMPParseOpts`: functions that replace parts of the XMP parser.
    pub xmp_opts: Option<ParseOpts>,
    /// `HeaderPtr`: header of the new file. Values that must come first are added to it.
    pub header: Option<Rc<RefCell<Vec<u8>>>>,
    /// Lengths of directories inside of binary data, by the IDs of the tags with their offsets.
    pub sub_dir_lens: Vec<(i64, i64)>,
    /// `BlockInfo`: definition of the tag for the whole directory as a block of data.
    pub block_info: Option<TagRef>,
    /// `Proc`: reads the maker notes that were found.
    pub process: Option<ProcessFn>,
    /// `ImageData`: whether image data may be copied later, or the blocks to copy.
    pub image_data: ImageData,
    /// `ChunkOffset`: collects the offsets that change when the media data of a QuickTime file is
    /// moved.
    pub chunk_offsets: Option<ChunkOffsets>,
    /// Everything else by its name.
    pub extra: Vec<(&'static str, Value)>,
}

impl DirInfo {
    /// Directory filling the given data.
    pub fn from_data(data: impl Into<Str>) -> DirInfo {
        let d = data.into();
        let n = d.len() as i64;
        DirInfo { data_pt: Some(d), data_len: Some(n), dir_start: Some(0), dir_len: Some(n), ..DirInfo::default() }
    }

    /// Directory read from a file (`{ RAF => $raf }`).
    pub fn from_raf(raf: &Raf) -> DirInfo {
        DirInfo { raf: Some(raf.clone()), ..DirInfo::default() }
    }

    /// The length of the directory that the tag with this ID refers to, if it is known and less than `max`. Otherwise
    /// it is `max`.
    pub fn sub_dir_len(&self, id: &TagId, max: i64) -> i64 {
        let len = id.as_int().and_then(|id| self.sub_dir_lens.look_up(id));
        len.filter(|&len| len != 0 && len <= max).unwrap_or(max)
    }

    /// The data (empty if there is none)
    pub fn data(&self) -> Str {
        self.data_pt.clone().unwrap_or_default()
    }

    /// Start of the directory in the data.
    pub fn start(&self) -> i64 {
        self.dir_start.unwrap_or(0)
    }

    /// Size of the directory, or the rest of the data if it isn't defined.
    pub fn len(&self) -> i64 {
        self.dir_len.unwrap_or_else(|| self.data_pt.as_ref().map_or(0, |d| d.len() as i64) - self.start())
    }

    pub fn is_empty(&self) -> bool {
        self.len() <= 0
    }

    /// Size of the directory, or the rest of the data if it is zero. An empty directory often comes without
    /// `DataLen`, which gives a warning of Perl. `name` is the variable with this length in the original
    /// ("$dataLen"), or empty if there is none.
    pub fn len_or_rest(&self, name: &str) -> i64 {
        if let Some(n) = self.dir_len.filter(|n| *n != 0) {
            return n;
        }
        if self.data_len.is_none() {
            warn_undef_var(name, "subtraction (-)");
        }
        self.data_len.unwrap_or(0) - self.start()
    }

    /// Position of the data in the file.
    pub fn pos(&self) -> i64 {
        self.data_pos.unwrap_or(0)
    }

    /// Distance of the data from another position. Perl warns if the position
    /// of the data isn't known, for example because a trailer is damaged.
    pub fn pos_after(&self, start: f64) -> f64 {
        if self.data_pos.is_none() {
            crate::value::num::warn_undef("subtraction (-)");
        }
        self.pos() as f64 - start
    }

    /// Base for the offsets.
    pub fn base(&self) -> i64 {
        self.base.unwrap_or(0)
    }

    pub fn name(&self) -> Str {
        self.dir_name.clone().unwrap_or_default()
    }

    pub fn parent(&self) -> Str {
        self.parent.clone().unwrap_or_default()
    }

    /// An entry of `extra` (undef if it doesn't exist).
    pub fn get(&self, key: &str) -> Value {
        self.extra.iter().find(|(k, _)| *k == key).map_or(Value::Undef, |(_, v)| v.clone())
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).truthy()
    }

    pub fn set(&mut self, key: &'static str, v: impl Into<Value>) {
        let v = v.into();
        match self.extra.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = v,
            None => self.extra.push((key, v)),
        }
    }

    /// Same as [`DirInfo::set`], for building one in an expression.
    pub fn with(mut self, key: &'static str, v: impl Into<Value>) -> DirInfo {
        self.set(key, v);
        self
    }
}

/// Parameters for storing a tag and for the verbose output.
#[derive(Clone, Default)]
pub struct Parms {
    /// Index of the tag in its directory.
    pub index: Option<i64>,
    /// Index of a value made of several entries ("2-4"), used instead of `index`.
    pub index_range: Option<Str>,
    /// Data containing the value.
    pub data_pt: Option<Str>,
    /// Position of the data in the file.
    pub data_pos: Option<i64>,
    pub base: Option<i64>,
    /// Start of the value in the data (0 by default). If there is one, a directory isn't
    /// processed twice at the same position.
    pub start: Option<i64>,
    /// Size of the value in bytes (the rest of the data by default).
    pub size: Option<i64>,
    pub parent: Option<Str>,
    pub tag_info: Option<TagRef>,
    pub process: Option<ProcessFn>,
    pub raf: Option<Raf>,
    pub format: Option<Str>,
    pub count: Option<i64>,
    /// 1 = add unknown tags with a name made from the ID, 2 = only if the Unknown
    /// option is set.
    pub make_tag_info: i64,
    // the rest are for VerboseInfo only
    /// The ID of the tag is undefined. (It is an empty string in the table then.)
    pub no_id: bool,
    pub table: Option<Table>,
    pub value: Option<Value>,
    pub extra: Option<Str>,
    pub name: Option<Str>,
    pub prefix: Option<Str>,
    pub max_len: Option<i64>,
    pub addr: Option<i64>,
    pub out: Option<OutFile>,
}

impl Parms {
    /// Value at a position in some data.
    pub fn at(data: &Str, start: i64, size: i64) -> Parms {
        Parms { data_pt: Some(data.clone()), start: Some(start), size: Some(size), ..Parms::default() }
    }

    /// Value at the start of some data, for calls without the parameter `Start`. (If the
    /// value is a directory, it may contain another one at the same position.)
    pub fn first(data: &Str, size: Option<i64>) -> Parms {
        Parms { data_pt: Some(data.clone()), size, ..Parms::default() }
    }

    /// `Value => $val`
    pub fn value(v: impl Into<Value>) -> Parms {
        Parms { value: Some(v.into()), ..Parms::default() }
    }
}
