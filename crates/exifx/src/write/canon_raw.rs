// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteCanonRaw.pl`: writing of CRW and CR2 files, and maker notes that are made
//! from the information in CRW files when it is copied to another file.

use super::fixup::{Fixup, FixupRef};
use super::values::{check_value, write_value};
use super::writer::TagsById;
use crate::engine::binary::{byte_order, put32, read_value, set16, set32, set_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{SubDir, TagId, TagRef};
use crate::engine::value::ValueType;
use crate::engine::ExifTool;
use crate::formats::canon_raw::{
    exif_format, is_valid, read_header, root_directory, type_format, value_count, Directory, Entry, State, ENTRY_LEN,
};
use crate::formats::canon_vrd;
use crate::pdata;
use crate::perl::eval::Vars;
use crate::perl::{warn, PStr, Sv};
use rustc_hash::FxHashSet;
use std::collections::{BTreeMap, VecDeque};

// ---- maker notes ------------------------------------------------------------------

/// Maker notes that are being built.
pub(crate) struct MakerNoteInfo {
    /// Directory entries by tag ID, with a flag for those that contain a pointer
    entries: BTreeMap<i64, (Vec<u8>, bool)>,
    /// The values
    values: Vec<u8>,
}

impl MakerNoteInfo {
    /// The maker notes, and the pointers that change when they are moved.
    fn build(&self) -> (PStr, FixupRef) {
        let fixup = Fixup::new();
        // build the MakerNotes directory
        let mut data = set16(self.entries.len() as i64).to_vec();
        // write the entries in proper tag order (even though Canon doesn't do this...)
        for (entry, has_pointer) in self.entries.values() {
            data.extend_from_slice(entry);
            if *has_pointer {
                fixup.add(data.len() as i64 - 4); // add fixup for this pointer
            }
        }
        // save position of maker notes for pointer fixups
        fixup.add_shift(data.len() as i64);
        // add value data
        data.extend_from_slice(&self.values);
        (data.into(), fixup)
    }
}

/// Initialize buffers for building MakerNotes from RAW data.
///
/// @perl Image::ExifTool::CanonRaw::InitMakerNotes
pub(crate) fn init_maker_notes(et: &mut ExifTool) {
    // (start with zero nextIFD pointer)
    let info = MakerNoteInfo { entries: BTreeMap::new(), values: vec![0; 4] };
    et.state::<State>().maker_notes = Some(info);
}

/// Add an entry to the maker notes for a value of the raw file, if it has the same format in
/// maker notes.
///
/// @perl Image::ExifTool::CanonRaw::BuildMakerNotes
pub(crate) fn build_maker_notes(
    et: &mut ExifTool,
    raw_tag: i64,
    info: Option<&TagRef>,
    value: &PStr,
    format: Option<&PStr>,
    count: Option<i64>,
) {
    let Some(id) = pdata!("WriteCanonRaw.pl/mapRawTag").lookup_int(raw_tag).map(|n| n.to_int()) else { return };
    let Some(format) = format else {
        warn(format!("No format for tag 0x{raw_tag:x}!\n"));
        return;
    };
    // special case: ignore user comment because it gets saved in EXIF
    // (and has the same raw tagID as CanonFileDescription)
    if info.is_some_and(|t| t.name() == "UserComment") {
        return;
    }
    let (format, format_size) = exif_format(format);
    let mut value = value.clone();
    let size = value.len() as i64;
    let count = match count {
        Some(n) if n != 0 && size != n * format_size => {
            if size < n * format_size {
                warn(format!("Value too short for raw tag 0x{raw_tag:x}\n"));
                return;
            }
            // shorten value appropriately
            value = value.substr(0, n * format_size);
            n
        }
        _ => size / format_size,
    };
    let Some(notes) = &mut et.state::<State>().maker_notes else { return };
    let mut entry = [&set16(id)[..], &set16(format), &set32(count)].concat();
    let has_pointer = value.len() > 4;
    if has_pointer {
        entry.extend(set32(notes.values.len() as i64));
        notes.values.extend_from_slice(&value);
        // pad to an even number of bytes
        if !value.len().is_multiple_of(2) {
            notes.values.push(0);
        }
    } else {
        entry.extend_from_slice(&value);
        entry.resize(12, 0);
    }
    // (a pointer flag stays set if there is another value for the same tag)
    let had_pointer = notes.entries.get(&id).is_some_and(|(_, p)| *p);
    notes.entries.insert(id, (entry, has_pointer || had_pointer));
}

/// Finish building and save MakerNotes.
///
/// @perl Image::ExifTool::CanonRaw::SaveMakerNotes
pub(crate) fn save_maker_notes(et: &mut ExifTool) {
    let Some(notes) = et.state::<State>().maker_notes.take() else { return };
    if notes.entries.is_empty() {
        return;
    }
    let (data, fixup) = notes.build();
    et.w.maker_note_byte_order = Some(byte_order());
    // get MakerNotes tag info, and save the MakerNotes
    let exif = table("Exif::Main");
    let val = Sv::Str(data);
    if let Some(info) = et.find_tag_info(exif, &TagId::Int(0x927c), Some(&val), None, None).found() {
        if let Some(key) = et.found_tag(&info, val) {
            et.tag_extra.entry(key).or_default().fixup = Some(fixup);
        }
    }
    // also generate Orientation tag since Rotation isn't transferred from RAW info
    let rotation = et.get_value("Rotation", Some(ValueType::ValueConv)).defined();
    let orientation = rotation.and_then(|r| pdata!("WriteCanonRaw.pl/mapRotation").lookup(r.to_pstr()));
    if let Some(orientation) = orientation {
        if let Some(info) = et.get_tag_info(exif, 0x112) {
            et.found_tag(&info, orientation.to_int());
        }
    }
}

// ---- values -----------------------------------------------------------------------

/// Check a new value for CanonRaw information. Returns an error message if it isn't valid.
///
/// @perl Image::ExifTool::CanonRaw::CheckCanonRaw
fn check_canon_raw(et: &mut ExifTool, info: &TagRef, val: &mut Sv) -> Option<PStr> {
    let name = info.name();
    if name == "JpgFromRaw" || name == "ThumbnailImage" {
        let is_jpeg = val.data().starts_with(b"\xff\xd8");
        return (!is_jpeg && !et.options.ignore_minor_errors.truthy()).then(|| "[Minor] Not a valid image".into());
    }
    let format = info.format().filter(PStr::truthy);
    let format = format.or_else(|| type_format((info.id().as_int()? >> 8) & 0x38))?;
    check_value(val, &format.to_text(), info.count())
}

// ---- CR2 --------------------------------------------------------------------------

/// Write a CR2 file. The data of the directory must be the first 16 bytes of the file.
/// Returns 1 on success.
///
/// @perl Image::ExifTool::CanonRaw::WriteCR2
pub fn write_cr2(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let (Some(data), Some(out), Some(_)) = (dir.data_pt.clone(), dir.out_file.clone(), &dir.raf) else { return 0 };

    // check CR2 signature
    let signature = data.get(8..).unwrap_or_default();
    if !signature.starts_with(b"CR\x02\0") {
        let (msg, minor) = if signature.starts_with(b"CR") {
            ("Unsupported Canon RAW file. May cause problems if rewritten", true)
        } else if signature.starts_with(b"\xba\xb0\xac\xbb") {
            ("Can not currently write Canon 1D RAW images", false)
        } else {
            ("Unrecognized Canon RAW file", false)
        };
        if et.error_minor(msg, minor) {
            return 0;
        }
    }

    // CR2 has a 16-byte header
    dir.set("NewDataPos", 16);
    let Some(new) = et.write_directory(dir, t) else { return 0 };
    let last_ifd = dir.get("LastIFD");
    if !last_ifd.truthy() {
        et.error("CR2 image IFD may not be deleted");
        return 0;
    }
    if new.is_empty() {
        return 1;
    }
    // build 16 byte header for Canon RAW file
    let mut header = data.substr(0, 16).to_vec();
    // set IFD0 pointer (may not be 16 if edited by PhotoMechanic)
    put32(16, &mut header, 4);
    // last 4 bytes of header is pointer to last IFD
    put32(last_ifd.to_int(), &mut header, 12);
    if !out.write(&header) || !out.write(&new) {
        return 0;
    }
    // copy over image data now if necessary
    if let Some(blocks) = dir.image_data.blocks() {
        if !et.copy_image_data(blocks, &out) {
            return 0;
        }
        dir.image_data = Default::default();
    }
    1
}

// ---- CRW --------------------------------------------------------------------------

/// Write CanonRaw (CRW) information. Returns a true value on success.
///
/// This is different from all of the other write functions because Canon RAW files are
/// designed well! So it isn't necessary to buffer the data in memory before writing it out.
/// It is written to the output file of `dir` instead, and `OutPos` is updated.
///
/// @perl Image::ExifTool::CanonRaw::WriteCanonRaw
fn write_canon_raw(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<PStr> {
    let ok = rewrite_directory(et, dir, t).is_some();
    Some(if ok { "1" } else { "0" }.into())
}

/// Rewrite a block. `None` if there is an error.
fn rewrite_directory(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<()> {
    let raf = dir.raf.clone()?;
    let out = dir.out_file.clone()?;
    let start = dir.get("OutPos").to_int();
    if start == 0 {
        return None;
    }
    let ciff = Directory::read(et, dir, &raf, true)?;
    // get hash of new information keyed by tagID
    let new_tags = et.get_new_tag_info_hash(&[t]);
    // generate list of tags to add or delete (currently, we only allow JpgFromRaw and
    // ThumbnailImage, to be added or deleted from the root CanonRaw directory)
    let mut to_add = VecDeque::new();
    if dir.get("Nesting").to_int() == 0 {
        let mut ids: Vec<i64> = new_tags
            .iter()
            .filter(|(_, info)| info.get("Permanent").defined().is_some_and(|p| !p.truthy()))
            .filter_map(|(id, _)| id.as_int())
            .collect();
        // The order is random in ExifTool. A tag that comes first here is deleted without looking at its old value, so
        // those that are only deleted if they have a certain value come last: then the old one was already copied.
        ids.sort_unstable_by_key(|id| {
            let nv = new_tags.get(&TagId::Int(*id)).and_then(|info| et.get_new_value_hash(info, None));
            let is_conditional = nv.is_some_and(|nv| nv.has_del_value() && et.get_new_value(&nv).is_none());
            if is_conditional { (true, -id) } else { (false, *id) }
        });
        to_add.extend(ids);
    }
    let mut w = Writer {
        raf,
        out,
        block: dir.start(),
        block_len: dir.dir_len.unwrap_or(0),
        name: dir.dir_name.clone(),
        nesting: dir.get("Nesting").to_int(),
        t,
        new_tags,
        to_add,
        added: FxHashSet::default(),
        new_dir: Vec::new(),
        start,
        pos: start,
    };
    w.entries(et, &ciff)?;
    // add the directory counts and offset to the directory start, and write directory data
    let entries = w.new_dir.len() as i64 / ENTRY_LEN;
    let new_dir = [&set16(entries)[..], &w.new_dir, &set32(w.pos - w.start)].concat();
    if !w.out.write(&new_dir) {
        return None;
    }
    // update current output file position in dirInfo
    dir.set("OutPos", w.pos + new_dir.len() as i64);
    // save outfile directory start (needed for rewriting VRD trailer)
    dir.set("OutDirStart", w.pos - w.start);
    Some(())
}

/// A block while it is being rewritten.
struct Writer {
    raf: Raf,
    out: OutFile,
    /// Start and length of the block in the original file
    block: i64,
    block_len: i64,
    name: Option<PStr>,
    nesting: i64,
    t: Table,
    new_tags: TagsById,
    /// Tags that can be added if they don't exist
    to_add: VecDeque<i64>,
    /// Tags that were added or deleted, so the old ones must be removed
    added: FxHashSet<i64>,
    /// Entries of the new directory
    new_dir: Vec<u8>,
    /// Start of the new block, and current position in the new file
    start: i64,
    pos: i64,
}

impl Writer {
    fn entries(&mut self, et: &mut ExifTool, ciff: &Directory) -> Option<()> {
        for index in 0.. {
            let entry = (index < ciff.entries).then(|| ciff.entry(index));
            // add any required new tags
            // NOTE: can't currently add tags where value is stored in directory
            let first = self.to_add.front().copied();
            if let Some(id) = first.filter(|id| entry.is_none_or(|e| e.tag >= *id)) {
                self.to_add.pop_front();
                self.add(et, id)?;
            }
            let Some(entry) = entry else { break }; // all done if no more directory entries
            if entry.tag & 0x8000 != 0 {
                return None; // top bit should not be set
            }
            self.entry(et, ciff, entry)?;
        }
        Some(())
    }

    /// Write the new value of a tag that may not exist yet.
    fn add(&mut self, et: &mut ExifTool, id: i64) -> Option<()> {
        let info = self.new_tags.get(&TagId::Int(id))?.clone();
        let val = et.get_new_value_hash(&info, None).and_then(|nv| et.get_new_value(&nv));
        if let Some(val) = val {
            let mut val = val.data().to_vec();
            // pad value to an even length (Canon ImageBrowser and ZoomBrowser version 6.1.1
            // have problems with odd-sized embedded JPEG images even if the value is padded
            // to maintain alignment, so do this before calculating the size for the
            // directory entry)
            if !val.len().is_multiple_of(2) {
                val.push(0);
            }
            // add new directory entry
            self.add_entry(id, val.len() as i64, self.pos - self.start);
            // write new value data
            self.write(&val)?;
            et.vprint(1, format!("    + CanonRaw:{}\n", info.name()));
            et.w.changed += 1;
        }
        // set flag to delete this tag if found later
        self.added.insert(id);
        Some(())
    }

    fn add_entry(&mut self, tag: i64, size: i64, ptr: i64) {
        self.new_dir.extend(set16(tag));
        self.new_dir.extend(set32(size));
        self.new_dir.extend(set32(ptr));
    }

    /// Write a value and update the current position.
    fn write(&mut self, data: &[u8]) -> Option<()> {
        self.out.write(data).then(|| self.pos += data.len() as i64)
    }

    /// Rewrite an entry of the original directory.
    fn entry(&mut self, et: &mut ExifTool, ciff: &Directory, e: Entry) -> Option<()> {
        let info = et.get_tag_info(self.t, e.id());
        let subdir = info.as_ref().and_then(|t| t.sub_dir());
        let mut format = type_format(e.kind());
        let mut count = None;
        if let Some(info) = &info {
            format = info.format().filter(PStr::truthy).or(format);
            count = info.count();
        }
        let (mut size, mut ptr) = (e.size, e.ptr);
        let mut value = None;
        if e.is_in_dir() {
            size = 8;
            value = Some(ciff.value(&e));
            // set count to 1 by default for normal values in directory
            if count.is_none() && subdir.is_none() && format.as_ref().is_some_and(|f| *f != "string") {
                count = Some(1);
            }
        } else if e.is_block() {
            // this type of tag specifies a raw subdirectory
            (size, ptr) = self.block(et, &e, info.as_ref())?;
        } else {
            // verify that the value data is within this block, and read it from the file
            if e.ptr + e.size > self.block_len || !self.raf.seek(e.ptr + self.block, 0) {
                return None;
            }
            value = Some(self.raf.read_exact(e.size)?);
        }
        // set count from tagInfo count if necessary
        count = value_count(format.as_ref(), count, size);
        if let Some(info) = &info {
            // edit subdirectory if necessary
            if let Some(sub) = subdir.filter(|s| s.tag_table.is_some()) {
                self.directory(et, info, &sub, &mut value, size)?;
            } else if self.new_tags.contains_key(&TagId::Int(e.id())) {
                if self.added.contains(&e.id()) {
                    et.vprint(1, format!("    - CanonRaw:{}\n", info.name()));
                    et.w.changed += 1;
                    return Some(()); // we already added this tag
                }
                edit_value(et, info, &mut value, format.as_ref(), count, size);
            }
        }
        if e.is_in_dir() {
            // create new directory entry
            self.new_dir.extend(set16(e.tag));
            self.new_dir.extend_from_slice(&value_in_dir(ciff, &e, value.unwrap_or_default()));
            return Some(());
        }
        if let Some(value) = value {
            let can_resize = info.is_some_and(|t| t.writable().is_some_and(|w| w == "resize"));
            let value = fit_value(value, &mut size, can_resize);
            ptr = self.pos - self.start;
            self.write(&value)?; // write out value data
        }
        self.add_entry(e.tag, size, ptr);
        Some(())
    }

    /// Rewrite an entry that contains another block. Returns its new size and position.
    fn block(&mut self, et: &mut ExifTool, e: &Entry, info: Option<&TagRef>) -> Option<(i64, i64)> {
        let name = info.and_then(|t| t.name_opt()).filter(PStr::truthy);
        let dir = DirInfo {
            dir_name: Some(name.unwrap_or_else(|| format!("CanonRaw_0x{:04x}", e.id()).into())),
            data_len: Some(0),
            dir_start: Some(e.ptr + self.block),
            dir_len: Some(e.size),
            raf: Some(self.raf.clone()),
            parent: self.name.clone(),
            out_file: Some(self.out.clone()),
            ..DirInfo::default()
        };
        let mut dir = dir.with("Nesting", self.nesting + 1).with("OutPos", self.pos);
        et.write_directory(&mut dir, self.t).filter(PStr::truthy)?;
        // set size and pointer for this new directory
        let start = self.pos;
        self.pos = dir.get("OutPos").to_int();
        Some((self.pos - start, start - self.start))
    }

    /// Edit a value that is a directory in another format.
    fn directory(
        &self,
        et: &mut ExifTool,
        info: &TagRef,
        sub: &SubDir,
        value: &mut Option<PStr>,
        size: i64,
    ) -> Option<()> {
        let sub_table = get_tag_table(sub.tag_table.as_ref()?)?;
        let dir = DirInfo { raf: Some(self.raf.clone()), parent: self.name.clone(), ..DirInfo::default() };
        let mut dir = dir.with("Nesting", self.nesting + 1);
        let data = value.clone().unwrap_or_default();
        if let Some(new) = edit_directory(et, info, sub, sub_table, &data, size, &mut dir) {
            *value = Some(new);
        }
        Some(())
    }
}

/// Edit a value that is a directory in another format. `dir` says where it is from, the rest
/// is added to it. Returns the new value, or `None` if the old one must be used.
pub(crate) fn edit_directory(
    et: &mut ExifTool,
    info: &TagRef,
    sub: &SubDir,
    sub_table: Table,
    value: &PStr,
    size: i64,
    dir: &mut DirInfo,
) -> Option<PStr> {
    let name = info.name();
    let start = sub.start.as_ref().map_or(0, |e| et.run_int(e, &mut Vars::et()));
    if !is_valid(et, sub, value, start, size) {
        et.warn(format!("Invalid {name} data"));
        return None;
    }
    dir.set("Name", name);
    dir.data_pt = Some(value.clone());
    dir.data_len = Some(size);
    dir.dir_start = Some(start);
    dir.dir_len = Some(size - start);
    let new = et.write_directory(dir, sub_table).filter(|d| !d.is_empty())?;
    // add header before data directory
    Some(if start != 0 { [&value.substr(0, start)[..], &new].concat().into() } else { new })
}

/// Change the value of a tag if there is a new value for it.
fn edit_value(
    et: &mut ExifTool,
    info: &TagRef,
    value: &mut Option<PStr>,
    format: Option<&PStr>,
    count: Option<i64>,
    size: i64,
) {
    let data = value.clone().unwrap_or_default();
    let old = match format {
        Some(f) => read_value(&data, 0, f, count, Some(size)),
        None => Sv::Str(data),
    };
    let Some(nv) = et.get_new_value_hash(info, None) else { return };
    if et.is_overwriting(&nv, Some(&old)) == 0 {
        return;
    }
    let Some(new) = et.get_new_value(&nv) else { return };
    // convert to specified format if necessary
    let bytes = match format {
        Some(f) => write_value(&new, &f.to_text(), count),
        None => Some(new.data()),
    };
    if let Some(bytes) = bytes {
        *value = Some(bytes);
        et.w.changed += 1;
        et.verbose_value(format!("- CanonRaw:{}", info.name()), &old, "");
        et.verbose_value(format!("+ CanonRaw:{}", info.name()), &new, "");
    }
}

/// The 8 bytes of a value that is stored in the directory.
fn value_in_dir(ciff: &Directory, e: &Entry, value: PStr) -> PStr {
    let len = value.len() as i64;
    if len < 8 {
        // pad with original garbage in case it contained something useful
        // (ExifTool takes it from this position, which is only right for 4 bytes)
        let garbage = ciff.data.substr(e.pos + 2 + 8 - len, 8 - len);
        return [&value[..], &garbage].concat().into();
    }
    if len > 8 {
        // this shouldn't happen
        warn("Value too long! -- truncated\n");
    }
    value.substr(0, 8)
}

/// Make a value fit into the size of the original one, unless it may be resized.
fn fit_value(mut value: PStr, size: &mut i64, can_resize: bool) -> PStr {
    let diff = value.len() as i64 - *size;
    if diff != 0 {
        if can_resize {
            *size += diff; // allow size to change
        } else if diff > 0 {
            // (ExifTool makes it even longer)
            value = [&value[..], &vec![0; diff as usize]].concat().into();
        } else {
            value = value.substr(0, *size);
        }
    }
    // pad value if necessary to align on even-byte boundary (as per CIFF spec)
    if *size % 2 != 0 {
        value = [&value[..], b"\0"].concat().into();
    }
    value
}

/// Write a Canon RAW (CRW) file. Returns 1 on success, 0 if this wasn't a valid CRW file, or
/// -1 if a write error occurred.
///
/// @perl Image::ExifTool::CanonRaw::WriteCRW
pub fn write_crw(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
    let Some((kind, header_len)) = read_header(&raf) else { return 0 };

    if et.w.deletes("MakerNotes") {
        if kind == "CCDR" {
            et.error("Can't delete MakerNotes from CRW");
            return 0;
        }
        et.w.changed += 1;
        return 1;
    }
    // make XMP the preferred group for CRW files
    if et.file_type == "CRW" {
        if let Sv::Hash(map) = pdata!("WriteCanonRaw.pl/crwMap").to_sv() {
            et.init_write_dirs_map(&map.borrow(), Some("XMP"), None);
        }
    }
    // write header
    if !raf.seek(0, 0) {
        return 0;
    }
    let Some(header) = raf.read_exact(header_len) else { return 0 };
    let mut failed = !out.write(header);
    if !raf.seek(0, 2) {
        return 0; // seek to end of file
    }
    let file_size = raf.tell();
    if file_size == 0 {
        return 0;
    }
    // build directory information for main raw directory, and process it
    let mut main = root_directory(&raf, header_len, file_size).with("OutPos", header_len);
    main.out_file = Some(out.clone());
    let mut ok = et.write_directory(&mut main, table("CanonRaw::Main")).is_some_and(|r| r.truthy());

    let mut trailer = None;
    if ok {
        // check to see if trailer(s) exist(s), and rewrite them
        if let Some(mut info) = et.identify_trailer(&raf, 0) {
            info.out_file = Some(OutFile::mem());
            ok = et.process_trailers(&mut info) != 0;
            // nothing to write if trailers were deleted
            trailer = info.out_file.map(|o| o.take()).filter(|d| ok && d.len() >= 4);
        }
    }
    if !ok {
        et.error("Error rewriting CRW file");
        return 0;
    }
    // add CanonVRD trailer if writing as a block
    trailer = et.add_new_trailers(trailer, &["CanonVRD"]);
    if trailer.is_none() && et.w.adds_dir("CanonVRD") {
        // create CanonVRD from scratch if necessary
        let order = byte_order();
        trailer = canon_vrd::create_canon_vrd(et);
        set_order(order);
    }
    // write trailer
    if let Some(data) = trailer {
        let len = data.len() as i64;
        let pad: &[u8] = if len % 2 != 0 { b" " } else { b"" }; // add pad byte if necessary
        // must append DirStart pointer to end of trailer
        let new_start = set32(main.get("OutDirStart").to_int());
        failed |= !(out.write(pad) && out.write(data.substr(0, len - 4)) && out.write(new_start));
    }
    if failed { -1 } else { 1 }
}

crate::subs! { "Image::ExifTool::CanonRaw" =>
    Write WriteCanonRaw = write_canon_raw;
    Check CheckCanonRaw = check_canon_raw;
    Process WriteCR2 = write_cr2;
    Process WriteCRW = write_crw;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::Order;

    /// Expected values are from ExifTool.
    #[test]
    fn maker_notes() {
        let order = set_order(Order::Little);
        let mut et = ExifTool::new();
        init_maker_notes(&mut et);
        let mut add = |tag, value: &[u8], format: Option<&str>, count| {
            build_maker_notes(&mut et, tag, None, &value.into(), format.map(PStr::from).as_ref(), count);
        };
        add(0x080b, b"1.2.3\0", Some("string"), None);
        add(0x180b, b"\x05\0\0\0\x07\0\0\0", Some("int32u"), Some(1));
        add(0x102d, b"\x01\0\x02\0\x03\0\x04\0\x05", Some("int16u"), None);
        add(0x0815, b"abc", Some("string"), Some(0));
        add(0x1834, b"ab", Some("int32u"), Some(1)); // too short
        add(0x1029, b"ab", None, Some(1)); // no format
        add(0x1814, b"ab", Some("float"), Some(1)); // not in maker notes
        let (data, fixup) = et.state::<State>().maker_notes.take().unwrap().build();
        let entries = b"\x04\0\
            \x01\0\x03\0\x04\0\0\0\x0a\0\0\0\
            \x06\0\x02\0\x03\0\0\0abc\0\
            \x07\0\x02\0\x06\0\0\0\x04\0\0\0\
            \x0c\0\x04\0\x01\0\0\0\x05\0\0\0";
        let values = b"\0\0\0\x001.2.3\0\x01\0\x02\0\x03\0\x04\0\x05\0";
        assert_eq!(data.to_vec(), [&entries[..], values].concat());
        // the two pointers get the length of the directory added
        let mut moved = data.to_vec();
        fixup.apply(&mut moved);
        assert_eq!((moved[10], moved[34]), (0x0a + 50, 0x04 + 50));
        set_order(order);
    }

    #[test]
    fn values_with_another_size() {
        let fit = |value: &[u8], mut size, can_resize| (fit_value(value.into(), &mut size, can_resize), size);
        assert_eq!(fit(b"abcd", 4, false), ("abcd".into(), 4));
        assert_eq!(fit(b"abc", 3, false), ("abc\0".into(), 3));
        assert_eq!(fit(b"abc", 8, true), ("abc\0".into(), 3));
        assert_eq!(fit(b"abc", 8, false), ("abc".into(), 8));
        assert_eq!(fit(b"abcdef", 4, false), ("abcdef\0\0".into(), 4));
    }
}
