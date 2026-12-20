// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `CanonRaw.pm`: raw images of older Canon cameras (CRW), which are in the CIFF
//! format. The same format is used for metadata in an APP0 segment of JPEG images.
//!
//! A CIFF file is a block of data with a directory at its end. The last 4 bytes of the block
//! are the position of the directory. Some of its entries are blocks with other directories.
//! All positions are relative to the start of the block that contains the directory.

use crate::engine::binary::{get16u, get32u, read_value, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{Conv, SubDir, TagId, TagRef};
use crate::engine::ExifTool;
use crate::perl::eval::Vars;
use crate::perl::{warn, PStr, Sv};
use crate::write::canon_raw::{build_maker_notes, init_maker_notes, save_maker_notes, MakerNoteInfo};
use crate::{pdata, taginfo};
use rustc_hash::FxHashSet;

/// Size of a directory entry
pub(crate) const ENTRY_LEN: i64 = 10;
/// ID of the image data
const RAW_DATA: i64 = 0x2005;

/// What must be remembered while a file is read or written.
#[derive(Default)]
pub(crate) struct State {
    /// `ProcessedCanonRaw`: positions of the directories that were processed
    pub processed: FxHashSet<i64>,
    /// `MAKER_NOTE_INFO`: maker notes that are made from the information in the file
    pub maker_notes: Option<MakerNoteInfo>,
}

/// `$crwTagFormat{$tagType}`: format of the values of a type.
pub(crate) fn type_format(tag_type: i64) -> Option<PStr> {
    pdata!("Image::ExifTool::CanonRaw::crwTagFormat").lookup_int(tag_type).map(|n| n.text().into())
}

/// `$formatNumber{$format}` and the size of a value from `@formatSize`.
pub(crate) fn exif_format(format: &PStr) -> (i64, i64) {
    let number = pdata!("Image::ExifTool::Exif::formatNumber").lookup(format).map_or(0, |n| n.to_int());
    let size = pdata!("@Image::ExifTool::Exif::formatSize").at(number as usize).map_or(1, |n| n.to_int());
    (number, size.max(1))
}

/// The directory of a block.
pub(crate) struct Directory {
    /// Position in the file
    pub offset: i64,
    pub entries: i64,
    pub data: PStr,
}

/// An entry of a directory.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    /// Tag ID with the bits for its type and for the location of the value
    pub tag: i64,
    pub size: i64,
    /// Position of the value, relative to the start of the block
    pub ptr: i64,
    /// Position of this entry in the data of the directory
    pub pos: i64,
}

impl Directory {
    /// Read the directory at the end of a block. `None` if this isn't possible, or if the
    /// directory was processed before. This is an error when writing.
    pub fn read(et: &mut ExifTool, dir: &DirInfo, raf: &Raf, writing: bool) -> Option<Directory> {
        // 4 bytes at end of block give directory position within block
        if !raf.seek(dir.start() + dir.dir_len.unwrap_or(0) - 4, 0) {
            return None;
        }
        let offset = get32u(&raf.read_exact(4)?, 0) + dir.start();
        // avoid infinite recursion
        if !et.state::<State>().processed.insert(offset) {
            if writing {
                et.error(format!("Double-referenced {} directory", dir.name()));
            } else {
                et.warn(format!("Not processing double-referenced {} directory", dir.name()));
            }
            return None;
        }
        if !raf.seek(offset, 0) {
            return None;
        }
        let entries = get16u(&raf.read_exact(2)?, 0); // number of entries in directory
        Some(Directory { offset, entries, data: raf.read_exact(ENTRY_LEN * entries)? })
    }

    pub fn entry(&self, index: i64) -> Entry {
        let pos = ENTRY_LEN * index;
        let long = |i| get32u(&self.data, pos + i);
        Entry { tag: get16u(&self.data, pos), size: long(2), ptr: long(6), pos }
    }

    /// The value of an entry that is stored in the directory, in the place of the size and
    /// the position.
    pub fn value(&self, e: &Entry) -> PStr {
        self.data.substr(e.pos + 2, 8)
    }
}

impl Entry {
    /// Tag ID in the table
    pub fn id(&self) -> i64 {
        self.tag & 0x3fff
    }

    /// Type of the value
    pub fn kind(&self) -> i64 {
        (self.tag >> 8) & 0x38
    }

    /// Is the value in the directory?
    pub fn is_in_dir(&self) -> bool {
        self.tag & 0x4000 != 0
    }

    /// Is this a block with another directory?
    pub fn is_block(&self) -> bool {
        matches!(self.kind(), 0x28 | 0x30) && !self.is_in_dir()
    }
}

/// Number of values, if it isn't in the definition of the tag.
pub(crate) fn value_count(format: Option<&PStr>, count: Option<i64>, size: i64) -> Option<i64> {
    match format {
        Some(f) if count.unwrap_or(0) == 0 => Some(size / exif_format(f).1),
        _ => count,
    }
}

/// `not defined $$subdir{Validate} or eval $$subdir{Validate}`: is the data valid?
pub(crate) fn is_valid(et: &mut ExifTool, sub: &SubDir, data: &PStr, start: i64, size: i64) -> bool {
    let Some(e) = &sub.validate else { return true };
    let mut vars = Vars::new();
    vars.set_ref("dirData", Sv::Str(data.clone()));
    vars.set("subdirStart", start);
    vars.set("size", size);
    et.eval_expr(e, &mut vars).is_ok_and(|v| v.truthy())
}

/// Process a directory of a raw file. Returns 1 on success.
///
/// @perl Image::ExifTool::CanonRaw::ProcessCanonRaw
fn process_canon_raw(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(ciff) = Directory::read(et, dir, &raf, false) else { return 0 };
    et.verbose_dir("CIFF", Some(ciff.entries), None);
    let r = Reader { raf, ciff, block: dir.start(), name: dir.dir_name.clone(), nesting: dir.get("Nesting").to_int(), t };
    for index in 0..r.ciff.entries {
        let e = r.ciff.entry(index);
        if e.tag & 0x8000 != 0 {
            et.warn("Bad CRW directory entry");
            return 1;
        }
        let info = et.get_tag_info(t, e.id());
        if e.is_block() {
            r.block(et, index, &e, info);
        } else {
            r.value(et, index, &e, info);
        }
    }
    1
}

/// A directory while it is being processed.
struct Reader {
    raf: Raf,
    ciff: Directory,
    /// Start of the block
    block: i64,
    name: Option<PStr>,
    nesting: i64,
    t: Table,
}

impl Reader {
    /// An entry that is a raw subdirectory
    fn block(&self, et: &mut ExifTool, index: i64, e: &Entry, info: Option<TagRef>) {
        let ptr = e.ptr + self.block;
        let name = info.and_then(|t| t.name_opt()).filter(PStr::truthy);
        let name = name.unwrap_or_else(|| format!("CanonRaw_0x{:04x}", e.tag).into());
        let mut dir = self.sub_dir(&name);
        dir.data_len = Some(0);
        dir.dir_start = Some(ptr);
        dir.dir_len = Some(e.size);
        if et.verbose() > 0 {
            let fake = taginfo! { "Name" => name };
            fake.set_sub_dir(Some(SubDir::default()));
            let parms = Parms { index: Some(index), size: Some(e.size), start: ptr, ..Parms::default() };
            et.verbose_info(Some(&TagId::Int(e.id())), Some(&fake.into_ref()), &parms);
        }
        et.process_directory(&mut dir, self.t);
    }

    fn sub_dir(&self, name: &PStr) -> DirInfo {
        let dir = DirInfo {
            dir_name: Some(name.clone()),
            parent: self.name.clone(),
            raf: Some(self.raf.clone()),
            ..DirInfo::default()
        };
        dir.with("Nesting", self.nesting + 1)
    }

    /// An entry that contains a value
    fn value(&self, et: &mut ExifTool, index: i64, e: &Entry, info: Option<TagRef>) {
        let subdir = info.as_ref().and_then(|t| t.sub_dir());
        let mut format = type_format(e.kind());
        let mut count = None;
        if let Some(info) = &info {
            format = info.format().filter(PStr::truthy).or(format);
            count = info.count();
        }
        // get value data
        let mut drop_conv = false;
        let (value, pos);
        if e.is_in_dir() {
            // this type of tag stores the value in the 'size' and 'ptr' fields
            pos = self.ciff.offset + e.pos + 4; // (remember, +2 for the entry count)
            value = self.ciff.value(e);
            // set count to 1 by default for normal values in directory
            if count.is_none() && subdir.is_none() && format.as_ref().is_some_and(|f| *f != "string") {
                count = Some(1);
            }
        } else {
            pos = e.ptr + self.block;
            // do hash of image data if requested
            if et.image_hash.is_some() && e.id() == RAW_DATA && self.raf.seek(pos, 0) {
                et.image_data_hash(&self.raf, Some(e.size), Some("raw"), false);
            }
            match self.load(et, e, info.as_ref(), subdir.is_some()) {
                Some(Loaded::All(v)) => value = v,
                Some(Loaded::Binary(v)) => {
                    // force this to be a binary (scalar reference)
                    if let Some(info) = &info {
                        info.set_raw_conv(Some(Conv::expr("\\$val")));
                        drop_conv = true;
                    }
                    value = v;
                    format = None;
                }
                None => {
                    et.warn(format!("Error reading {} bytes from 0x{pos:x}", e.size));
                    return;
                }
            }
        }
        let size = value.len() as i64;
        // set count from tagInfo count if necessary
        count = value_count(format.as_ref(), count, size);
        let convert = |v: &PStr| match &format {
            Some(f) => read_value(v, 0, f, count, Some(size)),
            None => Sv::Str(v.clone()),
        };
        if et.verbose() > 0 {
            let parms = Parms {
                table: Some(self.t),
                index: Some(index),
                value: Some(convert(&value)),
                data_pos: Some(pos),
                format: format.clone(),
                count,
                ..Parms::at(&value, 0, size)
            };
            et.verbose_info(Some(&TagId::Int(e.id())), info.as_ref(), &parms);
        }
        if et.options.maker_notes.truthy() {
            // build maker notes information if requested
            build_maker_notes(et, e.id(), info.as_ref(), &value, format.as_ref(), count);
        }
        let Some(info) = info else { return };
        match subdir {
            Some(sub) => self.directory(et, &info, &sub, value, pos),
            None => {
                // convert to specified format if necessary, and save the information
                et.found_tag(&info, convert(&value));
                if drop_conv {
                    info.set_raw_conv(None);
                }
            }
        }
    }

    /// Read a value that isn't in the directory. `None` if it can't be read.
    fn load(&self, et: &ExifTool, e: &Entry, info: Option<&TagRef>, is_dir: bool) -> Option<Loaded> {
        let read = || self.raf.seek(e.ptr + self.block, 0).then(|| self.raf.read_exact(e.size)).flatten();
        let is_requested = |t: &TagRef| {
            let name = t.name();
            et.get_requested_tags().iter().any(|r| r.eq_ignore_ascii_case(&name))
        };
        // read value if size is small or specifically requested or if this is a SubDirectory
        if e.size <= 512
            || (et.verbose() > 2 && e.size <= 65536)
            || info.is_some_and(|t| is_dir || is_requested(t))
        {
            return read().map(Loaded::All);
        }
        if info.is_some() && (et.options.binary.truthy() || et.verbose() > 0) {
            // read the value anyway
            return read().map(Loaded::Binary);
        }
        Some(Loaded::Binary(format!("Binary data {} bytes", e.size).into()))
    }

    /// Process a value that is a directory in another format.
    fn directory(&self, et: &mut ExifTool, info: &TagRef, sub: &SubDir, value: PStr, pos: i64) {
        let name = info.name();
        let Some(sub_table) = &sub.tag_table else {
            warn(format!("Must specify TagTable for SubDirectory {name}\n"));
            return;
        };
        let Some(sub_table) = get_tag_table(sub_table) else {
            warn(format!("Unknown tag table {sub_table}\n"));
            return;
        };
        let size = value.len() as i64;
        let start = sub.start.as_ref().map_or(0, |e| et.eval_int(e, &mut Vars::new()));
        if !is_valid(et, sub, &value, start, size) {
            et.warn(format!("Invalid {name} data"));
            return;
        }
        let mut dir = self.sub_dir(&name).with("Name", name.clone());
        dir.data_pt = Some(value);
        dir.data_len = Some(size);
        dir.data_pos = Some(pos);
        dir.dir_start = Some(start);
        dir.dir_len = Some(size - start);
        et.process_directory_with(&mut dir, sub_table, sub.process_proc.as_ref());
    }
}

/// A value that isn't in the directory
enum Loaded {
    All(PStr),
    /// Large data (or a text that describes it) that must not be converted
    Binary(PStr),
}

/// Signature of a CIFF file, after the byte order and the length of the header. Returns the
/// type of the file ("CCDR" or "JPGM") and the length of the header.
pub(crate) fn read_header(raf: &Raf) -> Option<(PStr, i64)> {
    if !set_byte_order(raf.read_exact(2)?) {
        return None;
    }
    let len = raf.read_exact(4)?;
    let sig = raf.read_exact(8)?; // get file signature
    let kind = sig.strip_prefix(b"HEAP").filter(|k| matches!(*k, b"CCDR" | b"JPGM"))?; // validate signature
    Some((kind.into(), get32u(&len, 0)))
}

/// Get information from a raw file. Returns 1 if this was a valid Canon RAW file.
///
/// @perl Image::ExifTool::CanonRaw::ProcessCRW
pub fn process_crw(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some((_, header_len)) = read_header(&raf) else { return 0 };
    if !raf.seek(0, 2) {
        return 0; // seek to end of file
    }
    let file_size = raf.tell();
    if file_size == 0 {
        return 0;
    }
    // initialize maker note data if building maker notes
    let build_notes = et.options.maker_notes.truthy();
    if build_notes {
        init_maker_notes(et);
    }
    // set the FileType tag unless already done (eg. APP0 CIFF record in JPEG image)
    et.set_file_type();

    // build directory information for main raw directory, and process it
    let mut main = root_directory(&raf, header_len, file_size);
    let old_indent = et.indent.clone();
    et.indent.push_str("| ");
    if process_canon_raw(et, &mut main, table("CanonRaw::Main")) == 0 {
        et.warn("CRW file format error");
    }
    et.indent = old_indent;

    // finish building maker notes if necessary
    if build_notes {
        save_maker_notes(et);
    }
    // process trailers if they exist in CRW file (not in CIFF information!)
    if et.file_type == "CRW" {
        if let Some(mut trailer) = et.identify_trailer(&raf, 0) {
            et.process_trailers(&mut trailer);
        }
    }
    1
}

/// Description of the block that fills the file after the header.
pub(crate) fn root_directory(raf: &Raf, header_len: i64, file_size: i64) -> DirInfo {
    let dir = DirInfo {
        data_len: Some(0),
        dir_start: Some(header_len),
        dir_len: Some(file_size - header_len),
        raf: Some(raf.clone()),
        parent: Some("CRW".into()),
        ..DirInfo::default()
    };
    dir.with("Nesting", 0)
}

crate::subs! { "Image::ExifTool::CanonRaw" =>
    Process ProcessCanonRaw = process_canon_raw;
    Process ProcessCRW = process_crw;
}
