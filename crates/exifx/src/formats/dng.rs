// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DNG.pm`: information from the original raw file in DNG images. Adobe programs
//! store it in DNGPrivateData, in a format of their own for each type of raw file.
//!
//! The functions for these types return what must be written: `None` to keep the old data,
//! and empty data to delete it.

use super::canon_raw::{type_format, value_count};
use super::exif::{format_bytes, format_name};
use super::maker_notes::locate_ifd;
use super::minolta_raw::process_mrw;
use crate::engine::binary::{get16u, get32u, read_value, set16, set32, set_byte_order, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{get_tag_table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::ExifTool;
use crate::perl::zlib::{inflate, Wrap};
use crate::perl::{CodeRef, PStr, Sv};
use crate::write::canon_raw::{build_maker_notes, edit_directory, init_maker_notes, save_maker_notes};
use crate::write::exif::rebuild_maker_notes;
use crate::write::fixup::Fixup;
use crate::write::values::write_value;
use crate::write::writer::TagsById;

/// Start of DNGPrivateData
const ADOBE: &[u8] = b"Adobe\0";

// ---- original raw file ----------------------------------------------------------------

/// Process DNG OriginalRawFileData information. Returns 1.
///
/// @perl Image::ExifTool::DNG::ProcessOriginalRaw
fn process_original_raw(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let mut r = OriginalRaw { data: dir.data(), start: dir.start(), end: dir.start() + dir.len() };
    set_order(Order::Big); // pointers are always big-endian in this structure
    let mut error = None;
    for index in 0..8 {
        if r.start + 4 > r.end {
            break;
        }
        let val = get32u(&r.data, r.start);
        if val == 0 {
            r.start += 4; // ignore zero values
            continue;
        }
        let Some(info) = et.get_tag_info(t, index) else {
            error = Some(format!("Missing DNG tag {index}"));
            break;
        };
        if index & 0x02 != 0 {
            // extract a simple file type (tags 2, 3, 6 and 7)
            et.found_tag(&info, Sv::Str(r.data.substr(r.start, 4)));
            r.start += 4;
            continue;
        }
        // extract a compressed data block (tags 0, 1, 4 and 5)
        // - only extract this information if requested (because it takes time)
        let tag = info.name().to_ascii_lowercase();
        let wanted = (et.options.binary.truthy() && !et.excl_tag_lookup.contains(&tag[..]))
            || et.req_tag_lookup.contains(&tag[..]);
        let Some((val, problem)) = r.block(val, wanted) else {
            error = Some(String::new());
            break;
        };
        error = problem.map(String::from).or(error);
        et.found_tag(&info, val);
    }
    if let Some(e) = error {
        et.warn(if e.is_empty() { "Bad OriginalRawFileData".into() } else { e });
    }
    1
}

/// Position in the data of an original raw file.
struct OriginalRaw {
    data: PStr,
    start: i64,
    end: i64,
}

impl OriginalRaw {
    /// Decompress the next block of data, which has the given size, or skip over it if it
    /// isn't wanted. There may be an error message as well. `None` if the block is
    /// incomplete.
    fn block(&mut self, size: i64, wanted: bool) -> Option<(Sv, Option<&'static str>)> {
        let parts = (size + 65535) / 65536;
        let header_len = 4 * (parts + 2);
        if self.start + header_len > self.end {
            return None;
        }
        let offset = |i: i64| get32u(&self.data, self.start + i * 4);
        if !wanted {
            let len = offset(parts + 1);
            if self.start + len > self.end {
                return None;
            }
            self.start += len; // skip over this block
            return Some((format!("Binary data {len} bytes").into(), None));
        }
        let mut val = Vec::new();
        let mut problem = None;
        let mut next = self.start + offset(1);
        for i in 0..parts {
            // inflate this compressed block
            let start = next;
            next = self.start + offset(i + 2);
            if start >= next || next > self.end {
                problem = Some("Bad compressed RAW image");
                break;
            }
            let Some(data) = inflate(&self.data.substr(start, next - start), Wrap::Zlib) else {
                problem = Some("Error inflating compressed RAW image");
                break;
            };
            val.extend_from_slice(&data);
        }
        self.start = next;
        Some((Sv::Str(val.into()), problem))
    }
}

// ---- DNGPrivateData -------------------------------------------------------------------

/// Process Adobe DNGPrivateData directory. Returns 1 on success.
///
/// @perl Image::ExifTool::DNG::ProcessAdobeData
fn process_adobe_data(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    if !dir.data().starts_with(ADOBE) {
        return 0;
    }
    et.verbose_dir_info(dir, None, None);
    // don't parse makernotes if FastScan > 1
    if et.options.fast_scan.to_num() > 1.0 {
        return 1;
    }
    adobe_data(et, dir, t, false);
    1
}

/// Rewrite Adobe DNGPrivateData.
fn write_adobe_data(et: &mut ExifTool, dir: &DirInfo, t: Table) -> Option<PStr> {
    if !dir.data().starts_with(ADOBE) {
        return None;
    }
    let new = adobe_data(et, dir, t, true);
    (!new.is_empty()).then(|| new.into())
}

/// Read or write the records in DNGPrivateData. Returns the new data when writing.
fn adobe_data(et: &mut ExifTool, dir: &DirInfo, t: Table, writing: bool) -> Vec<u8> {
    let data = dir.data();
    let data_pos = dir.pos();
    let mut pos = dir.start();
    let end = dir.len() + pos;
    let mut out = Vec::new();
    et.hdump(data_pos, 6, "Adobe DNGPrivateData header", None, 0, None);
    set_order(Order::Big); // always big endian
    pos += 6;
    while pos + 8 <= end {
        let tag = data.substr(pos, 4);
        let size = get32u(&data, pos + 4);
        pos += 8;
        if pos + size > end {
            break;
        }
        let id = TagId::new(tag.clone());
        let entry = t.entry(&id);
        let info = entry.as_ref().and_then(|e| e.single()).cloned();
        if et.is_dump() {
            let mut name = b"Adobe".to_vec();
            name.extend(tag.iter().filter(|b| **b != b' '));
            let tip = format!("Data Size: {size} bytes");
            let header = [&name[..], b" header"].concat();
            et.hdump_bytes(data_pos + pos - 8, 8, &header, Some(tip.as_bytes()), 0, None);
            // dump non-EXIF format data
            if tag != "MakN" && tag != "SR2 " {
                et.hdump_bytes(data_pos + pos, size, &[&name[..], b" data"].concat(), None, 0, None);
            }
        }
        if et.verbose() > 0 && !writing {
            if entry.is_none() {
                et.vprint(0, [et.indent.as_bytes(), b"Unsupported DNGAdobeData record: (", &tag, b")\n"].concat());
            }
            let parms = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, size) };
            et.verbose_info(Some(&id), info.as_ref(), &parms);
        }
        if entry.is_some() {
            if let Some(value) = record(et, dir, t, &id, info.as_ref(), pos, size, writing).filter(|v| !v.is_empty()) {
                // add "Adobe" header if necessary
                if out.is_empty() {
                    out.extend_from_slice(ADOBE);
                }
                out.extend_from_slice(&tag);
                out.extend(set32(value.len() as i64));
                out.extend_from_slice(&value);
                out.resize(out.len().next_multiple_of(2), 0); // pad if necessary
            }
        }
        pos += size + size % 2; // (darn padding)
    }
    if pos != end {
        et.warn(format!("{pos} {end} Adobe private data is corrupt"));
    }
    out
}

/// Read or write the data of a record. Returns its new data when writing.
#[allow(clippy::too_many_arguments)]
fn record(
    et: &mut ExifTool,
    dir: &DirInfo,
    t: Table,
    id: &TagId,
    info: Option<&TagRef>,
    pos: i64,
    size: i64,
    writing: bool,
) -> Option<PStr> {
    let data = dir.data();
    let sub = info.and_then(|i| i.sub_dir());
    if info.is_some() && sub.is_none() {
        if writing {
            return Some(data.substr(pos, size)); // copy value across to outfile
        }
        et.handle_tag(t, id, Sv::Str(data.substr(pos, size)));
        return None;
    }
    let (sub_table, name, proc) = match (info, &sub) {
        (Some(info), Some(sub)) => (get_tag_table(sub.tag_table.as_ref()?)?, info.name(), sub.process_proc.clone()),
        // override process proc for maker notes (the definition depends on the data)
        _ => (t, "AdobeMakN".into(), Some(find_code("Image::ExifTool::DNG::ProcessAdobeMakN"))),
    };
    let mut sub_dir = DirInfo {
        base: dir.base,
        data_pt: Some(data.clone()),
        data_pos: dir.data_pos,
        data_len: dir.data_len,
        dir_start: Some(pos),
        dir_len: Some(size),
        dir_name: Some(name),
        ..DirInfo::default()
    };
    if !writing {
        et.process_directory_with(&mut sub_dir, sub_table, proc.as_ref());
        return None;
    }
    // WriteAdobeStuff() calls this to do the actual writing
    sub_dir.set("Proc", proc.map_or(Sv::Undef, Sv::Code));
    let write = find_code("Image::ExifTool::DNG::WriteAdobeStuff");
    let new = et.write_directory_with(&mut sub_dir, sub_table, Some(&write));
    // use old directory if an error occurred
    Some(new.unwrap_or_else(|| data.substr(pos, size)))
}

/// Write Adobe information. Returns the new data, which is empty if the directory is
/// deleted, or `None` on error or if nothing changed.
///
/// @perl Image::ExifTool::DNG::WriteAdobeStuff
fn write_adobe_stuff(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<PStr> {
    let proc = match dir.get("Proc") {
        Sv::Code(c) => c,
        _ => return write_adobe_data(et, dir, t),
    };
    let is = |c: &CodeRef, name: &str| c.is(&format!("Image::ExifTool::DNG::{name}"));
    if is(&proc, "ProcessAdobeMakN") {
        write_adobe_mak_n(et, dir, t)
    } else if is(&proc, "ProcessAdobeCRW") {
        write_adobe_crw(et, dir, t)
    } else if is(&proc, "ProcessAdobeMRW") {
        let out = OutFile::mem();
        let ok = adobe_mrw(et, dir, Some(&out)) != 0;
        Some(out.take()).filter(|d| ok && !d.is_empty())
    } else {
        None // (can't write the others yet)
    }
}

// ---- CRW ------------------------------------------------------------------------------

/// Process Adobe CRW directory. Returns 1 on success.
///
/// This would be as simple as MRW if Adobe hadn't pulled the bonehead move of reformatting
/// the CRW information.
///
/// @perl Image::ExifTool::DNG::ProcessAdobeCRW
fn process_adobe_crw(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    adobe_crw(et, dir, t, &mut CrwMode::Read).into()
}

fn write_adobe_crw(et: &mut ExifTool, dir: &DirInfo, t: Table) -> Option<PStr> {
    let old_changed = et.w.changed;
    let new_tags = et.get_new_tag_info_hash(&[t]);
    let mut mode = CrwMode::Write(Vec::new(), new_tags);
    let ok = adobe_crw(et, dir, t, &mut mode);
    match mode {
        CrwMode::Write(out, _) if ok && et.w.changed != old_changed && !out.is_empty() => Some(out.into()),
        _ => {
            et.w.changed = old_changed; // nothing changed
            None // rewrite old directory
        }
    }
}

/// Whether [`adobe_crw`] extracts the information or edits it.
enum CrwMode {
    Read,
    /// The new data (empty if there is an error), and the tags to change
    Write(Vec<u8>, TagsById),
}

/// Read or write Adobe CRW information. The data has a header of 4 bytes: the byte order and
/// the number of entries. Returns false if it isn't valid.
fn adobe_crw(et: &mut ExifTool, dir: &DirInfo, t: Table, mode: &mut CrwMode) -> bool {
    let data = dir.data();
    let start = dir.start();
    let end = start + dir.len();
    set_order(Order::Big); // always big endian
    if dir.len() < 4 {
        return false;
    }
    let Some(order) = Order::parse(data.substr(start, 2)) else { return false };

    // initialize maker note data if building maker notes
    let build_notes = et.options.maker_notes.truthy();
    if build_notes {
        init_maker_notes(et);
    }
    let entries = get16u(&data, start + 2);
    match mode {
        CrwMode::Read => et.verbose_dir_info(dir, Some(entries), None),
        CrwMode::Write(out, _) => out.extend_from_slice(&data.substr(start, 4)),
    }
    // loop through entries in Adobe CRW information
    let mut pos = start + 4;
    let mut index = 0;
    while index < entries {
        if pos + 6 > end {
            break;
        }
        let tag = get16u(&data, pos);
        let size = get32u(&data, pos + 2);
        pos += 6;
        if pos + size > end {
            break;
        }
        let e = CrwEntry::new(et, t, tag, data.substr(pos, size));
        set_order(order);
        match mode {
            CrwMode::Read => {
                let parms = Parms {
                    index: Some(index),
                    data_pos: dir.data_pos,
                    tag_info: e.info.clone(),
                    ..Parms::at(&data, pos, size)
                };
                et.handle_tag_with(t, e.id, e.read(), parms);
                if build_notes {
                    // build maker notes information if requested
                    build_maker_notes(et, e.id, e.info.as_ref(), &e.value, Some(&e.format), e.count);
                }
            }
            CrwMode::Write(out, new_tags) => {
                let value = e.edit(et, dir, new_tags);
                // write out new value (always big-endian)
                set_order(Order::Big);
                // (verified that there is no padding here)
                out.extend(set16(tag));
                out.extend(set32(value.len() as i64));
                out.extend_from_slice(&value);
            }
        }
        // (we lost the directory structure, but the second tag 0x0805
        // should be in the ImageDescription directory)
        if e.id == 0x0805 {
            et.dir_name = Some("ImageDescription".into());
        }
        set_order(Order::Big);
        pos += size;
        index += 1;
    }
    if index != entries {
        if let CrwMode::Write(out, _) = mode {
            out.clear();
        }
        et.warn("Truncated CRW notes");
    } else if pos < end {
        et.warn(format!("{} extra bytes at end of CRW notes", end - pos));
    }
    // finish building maker notes if necessary
    if build_notes {
        set_order(order);
        save_maker_notes(et);
    }
    true
}

/// An entry of Adobe CRW information
struct CrwEntry {
    id: i64,
    info: Option<TagRef>,
    value: PStr,
    format: PStr,
    count: Option<i64>,
}

impl CrwEntry {
    fn new(et: &mut ExifTool, t: Table, tag: i64, value: PStr) -> CrwEntry {
        let id = tag & 0x3fff;
        let mut format = type_format((tag >> 8) & 0x38);
        let mut count = None;
        let info = et.find_tag_info(t, &TagId::Int(id), Some(&Sv::Str(value.clone())), None, None).found();
        if let Some(info) = &info {
            format = info.format().filter(PStr::truthy).or(format);
            count = info.count();
        }
        // set count to 1 by default for values that were in the directory entry
        if count.is_none() && tag & 0x4000 != 0 && format.as_ref().is_some_and(|f| *f != "string") {
            count = Some(1);
        }
        // set count from tagInfo count if necessary
        count = value_count(format.as_ref(), count, value.len() as i64);
        CrwEntry { id, info, value, format: format.unwrap_or_else(|| "undef".into()), count }
    }

    fn read(&self) -> Sv {
        read_value(&self.value, 0, &self.format, self.count, Some(self.value.len() as i64))
    }

    /// The value after applying the changes
    fn edit(&self, et: &mut ExifTool, dir: &DirInfo, new_tags: &TagsById) -> PStr {
        self.new_value(et, dir, new_tags).unwrap_or_else(|| self.value.clone())
    }

    /// The new value, or `None` if it doesn't change.
    fn new_value(&self, et: &mut ExifTool, dir: &DirInfo, new_tags: &TagsById) -> Option<PStr> {
        let info = self.info.as_ref()?;
        if let Some((sub, sub_table)) = info.sub_dir().and_then(|s| Some((s.clone(), s.tag_table.clone()?))) {
            let sub_table = get_tag_table(&sub_table)?;
            let mut sub_dir = DirInfo { parent: dir.dir_name.clone(), ..DirInfo::default() };
            return edit_directory(et, info, &sub, sub_table, &self.value, self.value.len() as i64, &mut sub_dir);
        }
        if !new_tags.contains_key(&TagId::Int(self.id)) {
            return None;
        }
        let nv = et.get_new_value_hash(info, None)?;
        if et.is_overwriting(&nv, Some(&self.read())) == 0 {
            return None;
        }
        // convert to specified format if necessary
        let new = et.get_new_value(&nv)?;
        let bytes = write_value(&new, &self.format.to_text(), self.count)?;
        // (the old value is printed as it is in the file)
        et.verbose_value(format!("- CanonRaw:{}", info.name()), &Sv::Str(self.value.clone()), "");
        et.verbose_value(format!("+ CanonRaw:{}", info.name()), &new, "");
        et.w.changed += 1;
        Some(bytes)
    }
}

// ---- other raw files ------------------------------------------------------------------

/// Process Adobe MRW directory. Returns 1 on success.
///
/// @perl Image::ExifTool::DNG::ProcessAdobeMRW
fn process_adobe_mrw(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    adobe_mrw(et, dir, None)
}

/// Read or write Adobe MRW data. It has a header of 4 bytes: the byte order and the number
/// of entries.
fn adobe_mrw(et: &mut ExifTool, dir: &DirInfo, out: Option<&OutFile>) -> i64 {
    let data = dir.data();
    let (start, len) = (dir.start(), dir.len());
    // construct fake MRW file
    // (ignore leading byte order and directory count words)
    let size = pack_be(len - 4);
    let file = [b"\0MRM", &size[..], &data.substr(start + 4, len - 4)].concat();
    let mut mrw = DirInfo { out_file: out.cloned(), ..DirInfo::from_raf(&Raf::from_data(file)) };
    let result = process_mrw(et, &mut mrw);
    if let Some(out) = out {
        let new = out.take();
        if !new.is_empty() {
            // remove MRW header and add Adobe header
            out.write([&data.substr(start, 4)[..], new.get(8..).unwrap_or_default()].concat());
        }
    }
    result
}

/// `pack('N', $n)`
fn pack_be(n: i64) -> [u8; 4] {
    (n as u32).to_be_bytes()
}

/// Process Adobe RAF directory. Returns 1 on success.
///
/// @perl Image::ExifTool::DNG::ProcessAdobeRAF
fn process_adobe_raf(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = dir.len() + pos;
    // set byte order according to first 2 bytes of Adobe RAF data
    if pos + 2 > end || !set_byte_order(data.substr(pos, 2)) {
        et.warn("Invalid DNG RAF data");
        return 0;
    }
    pos += 2;
    et.verbose_dir_info(dir, None, None);
    // make fake RAF object for processing (same acronym, different meaning)
    let raf = Raf::from_data(data.clone());
    let mut corrupt = false;
    // loop through all records in Adobe RAF data:
    // 0 - RAF table (not processed)
    // 1 - first RAF directory
    // 2 - second RAF directory (if available)
    for index in 0.. {
        if pos + 4 > end {
            break;
        }
        let len = get32u(&data, pos);
        pos += 4 + len; // step to next entry in Adobe RAF record
        if len == 0 {
            break; // ends with an empty entry
        }
        if index == 0 {
            continue; // ignore first entry (RAF table)
        }
        let mut raf_dir = DirInfo { dir_start: Some(pos - len), ..DirInfo::from_raf(&raf) };
        et.set_group1 = Some(if index == 1 { "RAF".into() } else { format!("RAF{index}").into() });
        corrupt |= et.process_directory(&mut raf_dir, t) == 0;
        et.set_group1 = None;
    }
    if corrupt {
        et.warn("Possibly corrupt RAF information");
    }
    1
}

/// Process Adobe SR2 directory. Returns 1 on success.
///
/// @perl Image::ExifTool::DNG::ProcessAdobeSR2
fn process_adobe_sr2(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    // - data has 6 byte header (2 for byte order and 4 for original offset)
    let Some(original_pos) = original_position(&data, start, dir.len()) else { return 0 };
    et.verbose_dir_info(dir, None, None);
    let data_pos = dir.pos();
    let dir_start = start + 6; // pointer to maker note directory
    // initialize subdirectory information
    let fix = data_pos + dir_start - original_pos;
    let mut sub = DirInfo {
        dir_name: Some("AdobeSR2".into()),
        base: Some(dir.base() + fix),
        data_pt: Some(data),
        data_pos: Some(data_pos - fix),
        data_len: dir.data_len,
        dir_start: Some(dir_start),
        dir_len: Some(dir.len() - 6),
        parent: dir.dir_name.clone(),
        ..DirInfo::default()
    };
    et.hdump(data_pos + start, 6, "Adobe SR2 data", None, 0, None);
    // parse the SR2 directory
    et.process_directory(&mut sub, t);
    1
}

/// Read the header of Adobe data that is in its original format: the byte order, which is
/// set, and the original position of the data. `None` if it isn't valid.
fn original_position(data: &PStr, start: i64, len: i64) -> Option<i64> {
    if len < 6 {
        return None;
    }
    set_order(Order::Big);
    let pos = get32u(data, start + 2);
    set_byte_order(data.substr(start, 2)).then_some(pos)
}

/// Process Adobe-mutilated IFD directory. Returns 1 on success.
///
/// This is similar to a TIFF IFD, except that data follows directly after Count entry in
/// IFD, and that the byte order of IFD entries is always big-endian, but the byte order of
/// data changes. The data has a header with this byte order.
///
/// @perl Image::ExifTool::DNG::ProcessAdobeIFD
fn process_adobe_ifd(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    if dir.len() < 4 {
        return 0;
    }
    // validate byte order of data
    let Some(data_order) = Order::parse(data.substr(pos, 2)) else { return 0 };
    set_order(Order::Big); // IFD structure is always big-endian
    let entries = get16u(&data, pos + 2);
    et.verbose_dir_info(dir, Some(entries), None);
    pos += 4;

    let end = pos + dir.len();
    for index in 0..entries {
        set_order(Order::Big); // directory entries always big-endian (doh!)
        let id = get16u(&data, pos);
        let format = get16u(&data, pos + 2);
        let count = get32u(&data, pos + 4);
        let truncated = pos + 8 > end;
        if !truncated && !(1..=13).contains(&format) {
            // warn unless the IFD was just padded with zeros
            if format != 0 {
                et.warn(format!("Unknown format ({format}) for {} tag 0x{id:x}", dir.name()));
            }
            return 0; // must be corrupted
        }
        let size = format_bytes(format) * count;
        if truncated || pos + 8 + size > end {
            et.warn(format!("Truncated {} directory", dir.name()));
            return 0;
        }
        set_order(data_order); // data stored in native order
        let val = read_value(&data, pos + 8, format_name(format).unwrap_or("undef"), Some(count), Some(size));
        let parms = Parms { index: Some(index), data_pos: dir.data_pos, ..Parms::at(&data, pos + 8, size) };
        et.handle_tag_with(t, id, val, parms);
        pos += 8 + size;
    }
    1
}

// ---- maker notes ----------------------------------------------------------------------

/// The maker notes in DNGPrivateData.
struct MakerNotes {
    info: TagRef,
    sub_table: Table,
    /// Directory in the maker notes
    dir: DirInfo,
    /// Length of the header that Adobe adds
    header_len: i64,
    /// Start and length of the maker notes in the data
    start: i64,
    len: i64,
    /// Start of the IFD in the maker notes
    ifd: i64,
    /// Difference between the current and the original position
    fix: i64,
    original_pos: i64,
}

impl MakerNotes {
    /// Find the maker notes. `None` if this isn't possible.
    fn new(et: &mut ExifTool, dir: &DirInfo, t: Table, writing: bool) -> Option<MakerNotes> {
        let data = dir.data();
        let start = dir.start();
        let len = dir.len();
        let original_pos = original_position(&data, start, len)?;
        if !writing {
            et.verbose_dir_info(dir, None, None);
        }
        let data_pos = dir.pos();
        // 2018-09-27: hack for extra 12 bytes in MakN header of JPEG converted to DNG
        // by Adobe Camera Raw (4 bytes "00 00 00 01" followed by 8 unknown bytes)
        // - this is because CameraRaw copies the maker notes from the wrong location
        //   in a JPG image (off by 12 bytes presumably due to the JPEG headers)
        // - this hack won't work in most cases because the extra bytes are not consistent
        //   since they are just the data that existed in the JPG before the maker notes
        // - also, the last 12 bytes of the maker notes will be missing
        // - 2022-04-26: this bug still exists in Camera Raw 14.3
        let has_extra = len >= 18 && data.substr(start + 6, 4) == b"\0\0\0\x01";
        let header_len = if has_extra { 18 } else { 6 };
        let dir_start = start + header_len; // pointer to maker note directory
        let dir_len = len - header_len;

        let header = Sv::Str(data.substr(dir_start, dir_len.min(48)));
        let info = et.find_tag_info(t, &TagId::from("MakN"), Some(&header), None, None).found()?;
        let sub = info.sub_dir()?;
        let sub_table = get_tag_table(sub.tag_table.as_ref()?)?;
        // initialize subdirectory information
        let notes = DirInfo {
            dir_name: Some("MakerNotes".into()),
            base: dir.base,
            data_pt: Some(data),
            data_pos: dir.data_pos,
            data_len: dir.data_len,
            dir_start: Some(dir_start),
            dir_len: Some(dir_len),
            tag_info: Some(info.clone()),
            fix_base: sub.fix_base,
            parent: dir.dir_name.clone(),
            ..DirInfo::default()
        };
        // (the name is needed for maker notes verbose dump)
        let mut notes = notes.with("Name", info.name()).with("EntryBased", sub.get("EntryBased"));
        // look for start of maker notes IFD
        let Some(ifd) = locate_ifd(et, &mut notes) else {
            et.warn("Maker notes could not be parsed");
            return None;
        };
        et.hdump(data_pos + start, header_len, "Adobe MakN data", None, 0, None);
        if ifd != 0 {
            et.hdump(data_pos + dir_start, ifd, &format!("{} header", info.name()), None, 0, None);
        }
        let mut fix = 0;
        // (Hasselblad has a base of 0)
        if !sub.base.as_ref().is_some_and(|b| b.src.truthy()) {
            // adjust base offset for current maker note position
            fix = data_pos + dir_start - original_pos;
            notes.base = Some(notes.base() + fix);
            notes.data_pos = Some(notes.pos() - fix);
        }
        Some(MakerNotes { info, sub_table, dir: notes, header_len, start: dir_start, len: dir_len, ifd, fix, original_pos })
    }

    /// Extract the maker notes as a block.
    fn extract_block(&mut self, et: &mut ExifTool, dir: &DirInfo) {
        let mut val = None;
        if self.info.maker_notes().unwrap_or(0) != 0 {
            self.dir.base = Some(dir.base() + self.fix);
            self.dir.data_pos = Some(dir.pos() - self.fix);
            self.dir.dir_start = Some(self.start);
            self.dir.dir_len = Some(self.len);
            // rebuild the maker notes to identify all offsets that require fixing up
            val = rebuild_maker_notes(et, &mut self.dir, self.sub_table);
            if val.is_none() && self.len > 4 {
                et.warn("Error rebuilding maker notes (may be corrupt)");
            }
        } else if !self.info.is_writable() {
            return; // extract this directory as a block if specified
        }
        let val = val.unwrap_or_else(|| dir.data().slice(20..));
        let key = et.found_tag(&self.info, Sv::Str(val));
        if let Some(fixup) = et.w.maker_note_fixup.take() {
            if let Some(key) = key {
                et.tag_extra.entry(key).or_default().fixup = Some(fixup);
            }
        }
    }
}

/// Process Adobe MakerNotes directory. Returns 1 on success.
///
/// The data has a header of 6 bytes: 2 for the byte order and 4 for the original offset (or
/// 18 bytes for DNG converted from JPG by Adobe Camera Raw!).
///
/// @perl Image::ExifTool::DNG::ProcessAdobeMakN
fn process_adobe_mak_n(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let Some(mut notes) = MakerNotes::new(et, dir, t, false) else { return 0 };
    // parse the maker notes directory
    let proc = notes.info.sub_dir().and_then(|s| s.process_proc.clone());
    et.process_directory_with(&mut notes.dir, notes.sub_table, proc.as_ref());
    // extract maker notes as a block if specified
    if et.options.maker_notes.truthy() || et.is_requested(&notes.info.name().to_text()) {
        // (including the corrections that were made while they were parsed)
        dir.data_pt = Some(et.patches.apply(&dir.data()));
        notes.dir.data_pt = dir.data_pt.clone();
        notes.extract_block(et, dir);
    }
    1
}

/// Rewrite the maker notes.
fn write_adobe_mak_n(et: &mut ExifTool, dir: &DirInfo, t: Table) -> Option<PStr> {
    let mut notes = MakerNotes::new(et, dir, t, true)?;
    let fixup = Fixup::new();
    notes.dir.fixup = Some(fixup.clone());
    let old_changed = et.w.changed;
    let new = et.write_directory(&mut notes.dir, notes.sub_table);
    // nothing to do if error writing directory or nothing changed
    let Some(new) = new.filter(|_| et.w.changed != old_changed) else {
        et.w.changed = old_changed;
        return None;
    };
    // deleting maker notes if directory is empty
    if new.is_empty() {
        return Some(new);
    }
    // apply a one-time fixup to offsets
    if notes.dir.flag("Relative") {
        // shift all offsets to be relative to new base
        fixup.add_shift(dir.pos() + notes.start + dir.base() - notes.dir.base());
    } else {
        // shift offsets to position of original maker notes
        fixup.add_shift(notes.original_pos);
    }
    // if we wrote the directory as a block the header is already included
    let ifd = if notes.dir.flag("BlockWrite") { 0 } else { notes.ifd };
    fixup.add_shift(ifd); // adjust for makernotes header
    let mut new = new.to_vec();
    fixup.apply(&mut new); // fix up pointer offsets
    // get copy of original Adobe header (6 or 18) and makernotes header, and add them to new
    // directory
    let header = dir.data().substr(dir.start(), notes.header_len + ifd);
    Some([&header[..], &new].concat().into())
}

crate::subs! { "Image::ExifTool::DNG" =>
    Process ProcessOriginalRaw = process_original_raw;
    Process ProcessAdobeData = process_adobe_data;
    Process ProcessAdobeCRW = process_adobe_crw;
    Process ProcessAdobeMRW = process_adobe_mrw;
    Process ProcessAdobeRAF = process_adobe_raf;
    Process ProcessAdobeSR2 = process_adobe_sr2;
    Process ProcessAdobeIFD = process_adobe_ifd;
    Process ProcessAdobeMakN = process_adobe_mak_n;
    Write WriteAdobeStuff = write_adobe_stuff;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::table;
    use crate::engine::value::ValueType;
    use crate::perl::zlib::deflate;

    /// Run a function, and return its result with the verbose output and the values.
    fn run(f: fn(&mut ExifTool, &mut DirInfo, Table) -> i64, t: &str, data: &[u8], binary: bool) -> (i64, String) {
        let out = OutFile::mem();
        let mut et = ExifTool::new();
        et.init();
        et.set_option("Verbose", 1);
        et.set_option("Binary", i64::from(binary));
        et.options.text_out = out.clone();
        let mut dir = DirInfo { data_pos: Some(100), dir_name: Some("Test".into()), ..DirInfo::from_data(data) };
        let result = f(&mut et, &mut dir, table(t));
        let mut text = out.take().to_text().into_owned();
        for tag in ["OriginalRawImage", "OriginalRawFileType", "SensorWidth"] {
            if let Some(v) = et.get_value(tag, Some(ValueType::ValueConv)).defined() {
                text += &format!("{tag} = {}\n", v.data().to_text());
            }
        }
        (result, text)
    }

    /// The expected values in these tests are from ExifTool.
    #[test]
    fn original_raw_files() {
        let image = b"first part first part first part ";
        let compressed = deflate(image);
        let sizes = [33, 12, 12 + compressed.len() as u32].map(u32::to_be_bytes).concat();
        let data = [&sizes[..], &compressed, b"\0\0\0\0CRW ttxt"].concat();
        let extract = |data: &[u8], binary| run(process_original_raw, "DNG::OriginalRaw", data, binary);
        let text = "OriginalRawImage = first part first part first part \nOriginalRawFileType = CRW \n";
        assert_eq!(extract(&data, true), (1, text.into()));
        let text = "OriginalRawImage = Binary data 34 bytes\nOriginalRawFileType = CRW \n";
        assert_eq!(extract(&data, false), (1, text.into()));
        let mut damaged = data.clone();
        damaged[14..16].copy_from_slice(b"xx");
        let text = "  Warning = Error inflating compressed RAW image\nOriginalRawImage = \nOriginalRawFileType = CRW \n";
        assert_eq!(extract(&damaged, true), (1, text.into()));
        let text = "  Warning = Bad compressed RAW image\nOriginalRawImage = \n";
        assert_eq!(extract(&data[..20], true), (1, text.into()));
    }

    #[test]
    fn mutilated_ifds() {
        let ifd = b"II\0\x02\0\x02\0\x03\0\0\0\x02\x05\0\x06\0\0\x03\0\x04\0\0\0\x01\x07\0\0\0";
        let extract = |data: &[u8]| run(process_adobe_ifd, "PanasonicRaw::Main", data, false);
        let text = "+ [Test directory with 2 entries, 28 bytes]\n  0)  SensorWidth = 5 6\n  1)  SensorHeight = 7\n";
        assert_eq!(extract(ifd), (1, format!("{text}SensorWidth = 5 6\n")));
        let text = "+ [Test directory with 1 entries, 12 bytes]\n  Warning = Unknown format (99) for Test tag 0x2\n";
        assert_eq!(extract(b"MM\0\x01\0\x02\0\x63\0\0\0\x02"), (0, text.into()));
        // (the end is 4 bytes too far)
        let text = "+ [Test directory with 2 entries, 24 bytes]\n  0)  SensorWidth = 5 6\n  \
            Warning = Error extracting value for SensorHeight\nSensorWidth = 5 6\n";
        assert_eq!(extract(&ifd[..24]), (1, text.into()));
    }
}
