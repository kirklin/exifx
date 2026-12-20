// SPDX-License-Identifier: GPL-3.0-or-later
//! Description of a directory being processed (`$dirInfo`), and the named
//! parameters of `HandleTag` and `VerboseInfo`.

use super::out::OutFile;
use super::raf::Raf;
use super::table::Table;
use super::tag::TagRef;
use crate::formats::xmp::ParseOpts;
use crate::perl::{CodeRef, Hv, PStr, Sv};
use crate::write::fixup::FixupRef;
use crate::write::image_data::ImageData;
use crate::write::quicktime::media::ChunkOffsets;
use std::cell::RefCell;
use std::rc::Rc;

/// `$dirInfo`: where a directory is and how to process it.
///
/// Fields are `None` when the Perl hash entry doesn't exist. The methods give the
/// usual defaults (`$$dirInfo{DirStart} || 0`). Rarely used entries are in
/// `extra`, by their Perl name.
#[derive(Clone, Default)]
pub struct DirInfo {
    /// `DataPt`: data containing the directory.
    pub data_pt: Option<PStr>,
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
    pub dir_name: Option<PStr>,
    /// `Parent`: name of the parent directory.
    pub parent: Option<PStr>,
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
    pub dir_id: Option<Sv>,
    /// `FixBase`
    pub fix_base: Option<i64>,
    /// `IsWriting`
    pub is_writing: bool,
    /// `XMPParseOpts`: functions that replace parts of the XMP parser.
    pub xmp_opts: Option<ParseOpts>,
    /// `HeaderPtr`: header of the new file. Values that must come first are added to it.
    pub header: Option<Rc<RefCell<Vec<u8>>>>,
    /// `ImageData`: whether image data may be copied later, or the blocks to copy.
    pub image_data: ImageData,
    /// `ChunkOffset`: collects the offsets that change when the media data of a QuickTime file is
    /// moved.
    pub chunk_offsets: Option<ChunkOffsets>,
    /// Everything else, by Perl name.
    pub extra: Vec<(&'static str, Sv)>,
}

impl DirInfo {
    /// Directory filling the given data.
    pub fn from_data(data: impl Into<PStr>) -> DirInfo {
        let d = data.into();
        let n = d.len() as i64;
        DirInfo { data_pt: Some(d), data_len: Some(n), dir_start: Some(0), dir_len: Some(n), ..DirInfo::default() }
    }

    /// Directory read from a file (`{ RAF => $raf }`).
    pub fn from_raf(raf: &Raf) -> DirInfo {
        DirInfo { raf: Some(raf.clone()), ..DirInfo::default() }
    }

    /// `$$dirInfo{DataPt}` (empty if there is none)
    pub fn data(&self) -> PStr {
        self.data_pt.clone().unwrap_or_default()
    }

    /// `$$dirInfo{DirStart} || 0`
    pub fn start(&self) -> i64 {
        self.dir_start.unwrap_or(0)
    }

    /// `$$dirInfo{DirLen}`, or the rest of the data if it isn't defined.
    pub fn len(&self) -> i64 {
        self.dir_len.unwrap_or_else(|| self.data_pt.as_ref().map_or(0, |d| d.len() as i64) - self.start())
    }

    pub fn is_empty(&self) -> bool {
        self.len() <= 0
    }

    /// `$$dirInfo{DataPos} || 0`
    pub fn pos(&self) -> i64 {
        self.data_pos.unwrap_or(0)
    }

    /// `$$dirInfo{Base} || 0`
    pub fn base(&self) -> i64 {
        self.base.unwrap_or(0)
    }

    pub fn name(&self) -> PStr {
        self.dir_name.clone().unwrap_or_default()
    }

    pub fn parent(&self) -> PStr {
        self.parent.clone().unwrap_or_default()
    }

    /// An entry of `extra` (undef if it doesn't exist).
    pub fn get(&self, key: &str) -> Sv {
        self.extra.iter().find(|(k, _)| *k == key).map_or(Sv::Undef, |(_, v)| v.clone())
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key).truthy()
    }

    pub fn set(&mut self, key: &'static str, v: impl Into<Sv>) {
        let v = v.into();
        match self.extra.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = v,
            None => self.extra.push((key, v)),
        }
    }

    /// Same as [`DirInfo::set`], for building one in an expression.
    pub fn with(mut self, key: &'static str, v: impl Into<Sv>) -> DirInfo {
        self.set(key, v);
        self
    }

    /// `$$dirInfo{BlockInfo}`: definition of the tag for the whole directory as a block of data.
    pub fn block_info(&self) -> Option<TagRef> {
        match self.get("BlockInfo") {
            Sv::Tag(t) => Some(t),
            _ => None,
        }
    }

    /// Perl hash with the entries that have a Perl equivalent, for subroutines
    /// defined in configuration files.
    pub fn to_sv(&self) -> Sv {
        let mut h = Hv::new();
        let mut put = |k: &str, v: Sv| {
            if v.is_defined() {
                h.insert(k.into(), v);
            }
        };
        put("DataPt", self.data_pt.clone().map_or(Sv::Undef, Sv::bin));
        put("DataPos", self.data_pos.into());
        put("DataLen", self.data_len.into());
        put("DirStart", self.dir_start.into());
        put("DirLen", self.dir_len.into());
        put("Base", self.base.into());
        put("DirName", self.dir_name.clone().into());
        put("Parent", self.parent.clone().into());
        put("TagInfo", self.tag_info.clone().into());
        put("Offset", self.offset.into());
        put("Multi", self.multi.into());
        put("DirID", self.dir_id.clone().unwrap_or_default());
        for (k, v) in &self.extra {
            put(k, v.clone());
        }
        Sv::hash(h)
    }

    /// The reverse of [`DirInfo::to_sv`], for expressions and subroutines in configuration
    /// files that call one of our functions with a hash (`{ DataPt => \$val }`).
    pub fn from_sv(v: &Sv) -> DirInfo {
        let mut dir = DirInfo::default();
        let Some(h) = v.as_hash() else { return dir };
        for (k, v) in h.iter().filter(|(_, v)| v.is_defined()) {
            match k.as_bytes() {
                b"DataPt" => dir.data_pt = Some(v.data()),
                b"DataPos" => dir.data_pos = Some(v.to_int()),
                b"DataLen" => dir.data_len = Some(v.to_int()),
                b"DirStart" => dir.dir_start = Some(v.to_int()),
                b"DirLen" => dir.dir_len = Some(v.to_int()),
                b"Base" => dir.base = Some(v.to_int()),
                b"DirName" => dir.dir_name = Some(v.to_pstr()),
                b"Parent" => dir.parent = Some(v.to_pstr()),
                b"TagInfo" => {
                    if let Sv::Tag(t) = v {
                        dir.tag_info = Some(t.clone());
                    }
                }
                b"Offset" => dir.offset = Some(v.to_int()),
                b"Multi" => dir.multi = Some(v.to_int()),
                b"DirID" => dir.dir_id = Some(v.clone()),
                _ => dir.set(entry_name(&k.to_text()), v.clone()),
            }
        }
        dir
    }
}

/// Name of an entry for [`DirInfo::extra`]. New names are kept until the program ends, but
/// there are only as many as configuration files use.
fn entry_name(name: &str) -> &'static str {
    thread_local! {
        static NAMES: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    NAMES.with_borrow_mut(|names| match names.iter().find(|n| **n == name) {
        Some(n) => n,
        None => {
            names.push(name.to_string().leak());
            names[names.len() - 1]
        }
    })
}

/// Named parameters of `HandleTag` and `VerboseInfo`.
#[derive(Clone, Default)]
pub struct Parms {
    /// Index of the tag in its directory.
    pub index: Option<i64>,
    /// Index of a value made of several entries ("2-4"), used instead of `index`.
    pub index_range: Option<PStr>,
    /// Data containing the value.
    pub data_pt: Option<PStr>,
    /// Position of the data in the file.
    pub data_pos: Option<i64>,
    pub base: Option<i64>,
    /// Start of the value in the data (0 by default). If there is one, a directory isn't
    /// processed twice at the same position.
    pub start: Option<i64>,
    /// Size of the value in bytes (the rest of the data by default).
    pub size: Option<i64>,
    pub parent: Option<PStr>,
    pub tag_info: Option<TagRef>,
    pub process_proc: Option<CodeRef>,
    pub raf: Option<Raf>,
    pub format: Option<PStr>,
    pub count: Option<i64>,
    /// 1 = add unknown tags with a name made from the ID, 2 = only if the Unknown
    /// option is set.
    pub make_tag_info: i64,
    // the rest are for VerboseInfo only
    pub table: Option<Table>,
    pub value: Option<Sv>,
    /// The value is text in UTF-8 with characters above 0xff.
    pub is_wide: bool,
    pub extra: Option<PStr>,
    pub name: Option<PStr>,
    pub prefix: Option<PStr>,
    pub max_len: Option<i64>,
    pub addr: Option<i64>,
    pub out: Option<OutFile>,
}

impl Parms {
    /// Value at a position in some data.
    pub fn at(data: &PStr, start: i64, size: i64) -> Parms {
        Parms { data_pt: Some(data.clone()), start: Some(start), size: Some(size), ..Parms::default() }
    }

    /// Value at the start of some data, for calls without the parameter `Start`. (If the
    /// value is a directory, it may contain another one at the same position.)
    pub fn first(data: &PStr, size: Option<i64>) -> Parms {
        Parms { data_pt: Some(data.clone()), size, ..Parms::default() }
    }

    /// `Value => $val`
    pub fn value(v: impl Into<Sv>) -> Parms {
        Parms { value: Some(v.into()), ..Parms::default() }
    }
}

/// Shared mutable directory description, for the few places where Perl code keeps
/// a reference to `%dirInfo`.
pub type DirRef = Rc<RefCell<DirInfo>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_perl_hash() {
        let dir = DirInfo { dir_name: Some("abc".into()), base: Some(12), ..DirInfo::from_data("data") };
        let dir = DirInfo::from_sv(&dir.with("SampleTime", 1.5).to_sv());
        assert_eq!(dir.data(), "data");
        assert_eq!((dir.base, dir.dir_len, dir.data_pos), (Some(12), Some(4), None));
        assert_eq!(dir.name(), "abc");
        assert_eq!(dir.get("SampleTime").to_num(), 1.5);
        assert!(DirInfo::from_sv(&Sv::Undef).data_pt.is_none());
    }
}
