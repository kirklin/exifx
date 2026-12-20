// SPDX-License-Identifier: GPL-3.0-or-later
//! Metadata in the items of HEIC and AVIF files.

use super::media::{ChunkOffset, Edit};
use super::values::set_var_int;
use super::{BoxPos, Boxes};
use crate::engine::binary::{be32, get16u, get32u, get64u, get8u, put16, put32, put64};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::formats::quicktime::convert::get_var_int;
use crate::formats::quicktime::items::{warn_unsorted, Item};
use crate::perl::zlib::{self, Wrap};
use crate::perl::PStr;
use crate::psprintf;
use std::collections::HashSet;

/// Header of the EXIF data in an item: its length, "Exif" and a version number.
const EXIF_HEADER: &[u8] = b"\0\0\0\x06Exif\0\0";

/// Handle offsets in iloc (ItemLocation) atom when writing (ref ISO 14496-12:2015 pg.79).
/// Their positions are added to `offsets`. `out_len` is the length of the data written so far.
/// Returns `None` if the box can't be parsed.
///
/// (See also `parse_item_location` for reading. Variable names with underlines correspond to
/// names in ISO 14496-12.)
///
/// @perl Image::ExifTool::QuickTime::Handle_iloc
pub fn handle_iloc(et: &mut ExifTool, data: &[u8], out_len: i64, offsets: &mut Vec<ChunkOffset>) -> Option<()> {
    let len = data.len() as i64;
    let need = |pos: i64| (pos <= len).then_some(());
    need(8)?;
    let ver = get8u(data, 0);
    let siz = get16u(data, 4);
    let (noff, nlen, nbas, nind) = (siz >> 12, siz >> 8 & 0x0f, siz >> 4 & 0x0f, siz & 0x0f);
    if [noff, nlen, nbas, nind].iter().any(|n| !matches!(n, 0 | 4 | 8)) {
        return None;
    }
    let (num, mut pos) = if ver < 2 {
        (get16u(data, 6), 8)
    } else {
        need(10)?;
        (get32u(data, 6), 10)
    };
    let has_index = ver == 1 || ver == 2;
    for i in 0..num {
        let id = if ver < 2 {
            need(pos + 2)?;
            pos += 2;
            get16u(data, pos - 2)
        } else {
            need(pos + 4)?;
            pos += 4;
            get32u(data, pos - 4)
        };
        let mut is_const = false;
        if has_index {
            need(pos + 2)?;
            // offsets are absolute only if ConstructionMethod is 0, otherwise
            // the relative offsets are constant as far as we are concerned
            is_const = get16u(data, pos) & 0x0f != 0;
            pos += 2;
        }
        need(pos + 2)?;
        let dref_idx = get16u(data, pos);
        if dref_idx != 0 {
            let dref = et.qt.writing.data_refs.as_ref().and_then(|refs| refs.get(dref_idx as usize - 1));
            let Some(dref) = dref else {
                et.error(format!("No data reference for iloc entry {i}"));
                return None;
            };
            // these offsets are constant unless the data is in this file
            is_const |= !dref.is_this_file();
        }
        pos += 2;
        // get base offset and save its location if in this file
        let base_offset = get_var_int(data, &mut pos, nbas, 0).unwrap_or(0);
        // (these positions include the header of the box)
        let mut base = None;
        if base_offset != 0 && !is_const {
            base = Some(ChunkOffset::single("iloc", out_len + 8 + pos - nbas, nbas, Some(id)));
        }
        need(pos + 2)?;
        let ext_num = get16u(data, pos);
        pos += 2;
        // run through the item list to get offset locations and the minimum offset in this file
        let mut items = Vec::new();
        let mut min_offset: Option<i64> = None;
        for _ in 0..ext_num {
            if has_index {
                pos += nind;
            }
            let extent_offset = get_var_int(data, &mut pos, noff, 0)?;
            if !is_const {
                if noff != 0 {
                    items.push(ChunkOffset::single("iloc", out_len + 8 + pos - noff, noff, Some(id)));
                }
                min_offset = Some(min_offset.map_or(extent_offset, |min| min.min(extent_offset)));
            }
            need(pos + nlen)?;
            pos += nlen;
        }
        // decide whether to fix up the base offset or individual item offsets
        // (adjust the one that is larger)
        let (list, add) = match min_offset {
            Some(min) if min > base_offset => (items, base_offset),
            _ => (base.into_iter().collect(), min_offset.unwrap_or(0)),
        };
        offsets.extend(list.into_iter().map(|co| ChunkOffset { base: add, ..co }));
    }
    Some(())
}

/// Get lookup for ID's used in group list (ref github543). `None` if the box isn't valid.
///
/// @perl Image::ExifTool::QuickTime::GroupIDs
fn group_ids(data: &[u8], group_box: Option<&BoxPos>) -> Option<HashSet<i64>> {
    let mut ids = HashSet::new();
    let Some(group_box) = group_box else { return Some(ids) };
    let end = group_box.pos + group_box.len;
    // get position of grpl contents (skipping extended size if necessary)
    let mut pos = group_box.pos + if get32u(data, group_box.pos) == 1 { 16 } else { 8 };
    while pos < end {
        if pos + 8 > end {
            return None;
        }
        let mut len = get32u(data, pos);
        let kind = &data[pos as usize + 4..pos as usize + 8];
        let mut hdr = 8;
        if len == 1 {
            // extended size?
            if pos + 16 > end {
                return None;
            }
            len = get64u(data, pos + 8);
            hdr = 16;
        }
        if len < hdr || len > end - pos {
            return None;
        }
        if kind != b"free" && kind != b"skip" {
            if kind == b"uuid" {
                hdr += 16;
            }
            if hdr + 12 > len {
                return None;
            }
            ids.insert(get32u(data, pos + hdr + 4));
        }
        pos += len;
    }
    Some(ids)
}

/// Write ItemInformation in HEIC files. `boxes` has the positions of the boxes in `out`, which
/// is changed. Returns the changes to be made to the media data.
///
/// @perl Image::ExifTool::QuickTime::WriteItemInfo
pub fn write_item_info(
    et: &mut ExifTool,
    boxes: &mut Boxes,
    out: &mut Vec<u8>,
    offsets: &mut Vec<ChunkOffset>,
) -> Option<Vec<Edit>> {
    let raf = et.raf.clone()?;
    let ids: Vec<i64> = et.qt.items.as_ref()?.keys().copied().collect();
    et.qt.items.iter().for_each(warn_unsorted);
    let mut edits = Vec::new();
    let mut did = HashSet::new();
    let mut tone_map = None; // ID of primary 'tmap' item (tone-mapped image)

    // extract information from EXIF/XMP metadata items
    let mut primary = et.get("PrimaryItem").defined().map(|v| v.to_int());
    let cur_pos = raf.tell();
    for &id in &ids {
        // assume primary is lowest-number item if pitm missing
        let primary = *primary.get_or_insert(id);
        let Some(item) = et.qt.items.as_ref().and_then(|items| items.get(&id)).cloned() else { continue };
        // only edit primary EXIF/XMP metadata
        if !item.refers_to.contains(&primary) {
            continue;
        }
        let Some(kind) = [&item.content_type, &item.kind].into_iter().find(|s| s.truthy()) else { continue };
        if kind == "tmap" {
            tone_map = Some(id);
        }
        // get ExifTool name for this item (only care about EXIF and XMP)
        let name = match &kind[..] {
            b"Exif" => "EXIF",
            b"application/rdf+xml" => "XMP",
            _ => continue,
        };
        if !et.w.edits_dir(name) {
            continue;
        }
        did.insert(name); // set flag to prevent creating this metadata
        let changed = et.w.changed;
        let edit = edit_item(et, &raf, &item, name, kind, boxes.get("iloc"));
        let Some((data, mut parts)) = edit else {
            et.w.changed = changed;
            continue;
        };
        let len = data.len() as i64;
        if parts.is_empty() {
            parts.push(Edit::default()); // (nothing could be read)
        }
        parts[0].data = Some(data); // replace the old chunk with the new data
        parts[0].item = Some(id); // mark this chunk with the item ID
        edits.extend(parts);
        // update item extent_length
        let mut n = len;
        let start = boxes.get("iloc").map_or(0, |b| b.pos) + 8;
        for e in &item.extents {
            if e.len_size == 8 {
                put64(n, out, start + e.len_pos);
            } else if e.len_size == 4 && n <= 0xffff_ffff {
                put32(n, out, start + e.len_pos);
            } else {
                et.error("Can't yet promote iloc length to 64 bits");
                return None;
            }
            n = 0;
        }
        if item.extents.len() != 1 {
            et.error(format!("Can't yet handle {name} in multiple parts. Please submit sample for testing"));
        }
        et.w.changed = changed; // (will set this later if successful in editing mdat)
    }
    raf.seek(cur_pos, 0); // seek back to original position

    // add necessary metadata types if they didn't already exist
    let mut new = NewItems { primary, tone_map, ..NewItems::default() };
    for name in ["EXIF", "XMP"] {
        if did.contains(name) || !et.w.adds_dir(name) {
            continue;
        }
        match new.create(et, name, boxes, out, offsets, ids.last().copied().unwrap_or(0)) {
            Some(edit) => edits.extend(edit),
            None => break,
        }
    }
    if new.count != 0 {
        new.insert(et, boxes, out, offsets)?;
    }
    // (ExifTool doesn't sort the entries of these boxes: just sorting 'iinf' wasn't sufficient
    // to repair files where an out-of-order ID was added)
    et.qt.items = None;
    (!edits.is_empty()).then_some(edits)
}

/// Rewrite the metadata of an item. Returns the new data and the parts of the file that it
/// replaces, or `None` if nothing changed.
fn edit_item(
    et: &mut ExifTool,
    raf: &Raf,
    item: &Item,
    name: &str,
    kind: &PStr,
    iloc: Option<&BoxPos>,
) -> Option<(PStr, Vec<Edit>)> {
    let mut problem = None;
    if iloc.is_none() {
        problem = Some(PStr::from("Missing iloc box"));
    }
    if item.extents.is_empty() {
        problem = Some(psprintf!("No Extents for %s item", kind));
    }
    let is_encoded = item.encoding.truthy();
    if is_encoded && item.encoding != "deflate" {
        problem = Some(psprintf!("Can't currently decode %s encoded %s metadata", &item.encoding, kind));
    }
    if item.protection != 0 {
        problem = Some(psprintf!("Can't currently decode protected %s metadata", kind));
    }
    if let Some(method) = item.construction.filter(|&m| m != 0) {
        problem = Some(psprintf!("Can't currently extract %s with construction method %s", kind, method));
    }
    if item.data_ref != 0 {
        problem = Some(psprintf!("%s metadata is not in this file", kind));
    }
    if let Some(msg) = problem {
        et.warn(msg);
        return None;
    }
    let base = item.base_offset.unwrap_or(0);
    let mut parts = Vec::new();
    let mut val = Vec::new();
    let mut buff: Option<PStr> = None;
    for e in &item.extents {
        if let Some(b) = &buff {
            val.extend_from_slice(b);
        }
        let pos = e.pos(base);
        if e.length == 0 {
            buff = Some(PStr::EMPTY);
        } else {
            if !raf.seek(pos, 0) {
                break;
            }
            let data = raf.read(e.length);
            let done = data.is_empty();
            buff = Some(data);
            if done {
                break;
            }
        }
        // (replace or delete this if changed)
        parts.push(Edit { start: pos, end: pos.wrapping_add(e.length), ..Edit::default() });
    }
    let mut buff = buff?;
    if !val.is_empty() {
        buff = [&val[..], &buff].concat().into();
    }
    let compress = &et.options.compress;
    if compress.is_defined() && compress.truthy() != is_encoded {
        // (it isn't possible yet to change the encoding in the infe entry)
        et.warn_minor(format!("Can't currently change compression when rewriting {name} in HEIC"), 1);
    }
    if is_encoded {
        et.vprint(0, format!("  (Inflating stored {name} metadata)\n"));
        let Some(data) = zlib::inflate(&buff, Wrap::Zlib) else {
            et.warn(format!("Error inflating {name} metadata"));
            return None;
        };
        buff = data.into();
    }
    let mut data = rewrite_metadata(et, name, buff)?;
    if is_encoded {
        et.vprint(0, format!("  (Re-deflating new {name} metadata)\n"));
        data = zlib::deflate(&data).into();
    }
    Some((data, parts))
}

/// Write new EXIF or XMP data for an existing item. `None` if nothing changed.
fn rewrite_metadata(et: &mut ExifTool, name: &str, mut buff: PStr) -> Option<PStr> {
    let mut hdr = PStr::EMPTY;
    let mut start = 0;
    let mut proc = None;
    let mut jpeg = None;
    let mut sub_table = table("XMP::Main");
    if name == "EXIF" {
        proc = Some(find_code("Image::ExifTool::WriteTIFF"));
        sub_table = table("Exif::Main");
        let len = if buff.len() >= 4 { 4 + be32(&buff, 0) } else { i64::MAX };
        if buff.is_empty() {
            hdr = EXIF_HEADER.into(); // create EXIF from scratch
        } else if buff.starts_with(b"MM\0\x2a") || buff.starts_with(b"II\x2a\0") {
            et.warn("Missing Exif header");
        } else if buff.len() as i64 >= len {
            hdr = buff.substr(0, len);
            start = len;
            if hdr.len() == 14 && hdr[4..].starts_with(b"\xff\xe1") {
                if et.w.deletes("EXIF") || et.w.deletes("IFD0") {
                    // recreate EXIF in the usual format (no Xiaomi mess)
                    hdr = EXIF_HEADER.into();
                    start = 0;
                    buff = PStr::EMPTY;
                } else {
                    // (use EXIF table so the group names will be correct for deleting as a group)
                    proc = Some(find_code("Image::ExifTool::WriteJPEG"));
                    jpeg = Some(OutFile::mem());
                    et.w.edit_dirs.insert("APP1".into(), Some("JPEG".into())); // must parse into JPEG APP1
                    hdr = PStr::EMPTY;
                }
            }
        } else {
            et.warn("Invalid Exif header");
            return None;
        }
    }
    let len = buff.len() as i64;
    let mut dir = DirInfo {
        data_pt: Some(buff.clone()),
        data_len: Some(len),
        dir_start: Some(start),
        dir_len: Some(len - start),
        ..DirInfo::default()
    };
    if let Some(out) = &jpeg {
        dir.set("XiaomiMess", 1);
        dir.out_file = Some(out.clone());
        dir.raf = Some(Raf::from_data(buff));
    }
    let changed = et.w.changed;
    et.set("DemoteErrors", 1);
    let mut new = et.write_directory_with(&mut dir, sub_table, proc.as_ref());
    if et.int("DemoteErrors") > 1 {
        // just copy existing subdirectory if a non-quicktime error occurred
        new = None;
        et.w.changed = changed; // nothing changed
    }
    et.delete("DemoteErrors");
    if let (Some(out), Some(result)) = (jpeg, &new) {
        if result == "1" {
            new = Some(out.take()); // return OutFile buffer (from WriteJPEG)
        } else if result == "0" || result == "-1" {
            new = None; // (shouldn't happen)
        }
    }
    // nothing changed if deleting an empty directory
    let was_empty = dir.dir_len.unwrap_or(0) == 0;
    let new = new.filter(|new| et.w.changed != changed && !(was_empty && new.is_empty()))?;
    Some(if hdr.is_empty() || new.is_empty() { new } else { [&hdr[..], &new].concat().into() })
}

/// New entries for the boxes with information about the items.
#[derive(Default)]
struct Added {
    /// New 'pitm' box, which follows the 'hdlr' box
    pitm: Option<Vec<u8>>,
    iinf: Vec<u8>,
    iref: Vec<u8>,
    iloc: Vec<u8>,
}

/// Items to create.
#[derive(Default)]
struct NewItems {
    primary: Option<i64>,
    tone_map: Option<i64>,
    /// Highest item ID used so far
    last_id: Option<i64>,
    /// IDs which are used by groups
    group_ids: HashSet<i64>,
    count: i64,
    add: Added,
}

impl NewItems {
    /// Create an item with metadata. Returns the new media data (an empty list if there is
    /// nothing to write), or `None` if no other items can be created either.
    fn create(
        &mut self,
        et: &mut ExifTool,
        name: &str,
        boxes: &mut Boxes,
        out: &[u8],
        offsets: &mut Vec<ChunkOffset>,
        last_item: i64,
    ) -> Option<Vec<Edit>> {
        let (Some(iinf), Some(iloc)) = (boxes.get("iinf").copied(), boxes.get("iloc").copied()) else {
            let missing: Vec<&str> = ["iinf", "iloc"].into_iter().filter(|b| boxes.get(b).is_none()).collect();
            let what = missing.join(" and ") + if missing.len() > 1 { " boxes" } else { " box" };
            et.warn(format!("Can't create {name}. Missing expected {what}"));
            return None;
        };
        let has_primary = et.get("PrimaryItem").is_defined();
        let Some(primary) = self.primary else {
            et.warn(format!("Can't create {name}. No items to reference"));
            return None;
        };
        if !has_primary {
            // add new primary item reference box after hdrl box
            self.add.pitm = Some(if primary < 0x10000 {
                [b"\0\0\0\x0epitm\0\0\0\0", &(primary as u16).to_be_bytes()[..]].concat()
            } else {
                [b"\0\0\0\x10pitm\x01\0\0\0", &(primary as u32).to_be_bytes()[..]].concat()
            });
            et.warn_minor(format!("Added missing PrimaryItemReference (for item {primary})"), 1);
        }
        let changed = et.w.changed;
        let (sub_table, proc, hdr) = if name == "EXIF" {
            (table("Exif::Main"), Some(find_code("Image::ExifTool::WriteTIFF")), EXIF_HEADER)
        } else {
            (table("XMP::Main"), None, &b""[..])
        };
        let mut dir = DirInfo::from_data(PStr::EMPTY);
        let new = et.write_directory_with(&mut dir, sub_table, proc.as_ref());
        let Some(new) = new.filter(|_| et.w.changed != changed) else { return Some(Vec::new()) };
        let iref_version = match boxes.get("iref") {
            // (for a new iref box, this is the version of the box at this position)
            Some(b) => get8u(out, b.pos + 8),
            None => {
                // create iref box after end of iinf box (and save version in boxPos list)
                let version = i64::from(primary >= 0x10000);
                boxes.insert("iref", BoxPos { pos: iinf.pos + iinf.len, len: 0, version: Some(version) });
                version
            }
        };
        let last_id = match self.last_id.filter(|&id| id != 0) {
            Some(id) => id,
            None => {
                // account for item ID's in grpl box
                match group_ids(out, boxes.get("grpl")) {
                    Some(ids) => self.group_ids = ids,
                    None => {
                        et.error("Invalid entity group box");
                        return None;
                    }
                }
                last_item // highest item number in iinf box
            }
        };
        let mut id = last_id + 1; // keep iinf entries in order
        while self.group_ids.contains(&id) {
            id += 1; // skip ID's used by groups
        }
        self.last_id = Some(id);
        let iloc_version = get8u(out, iloc.pos + 8);
        if id > 0xffff_ffff || (id > 0xffff && (iref_version == 0 || iloc_version < 2)) {
            et.error(format!("Can't create {name}. Item ID too large for iref or iloc"));
            return None;
        }
        let data = self.add_info(et, name, id, [hdr, &new].concat());
        self.add_reference(id, primary, iref_version != 0);
        let offset = self.add_location(et, name, id, data.len() as i64, out, &iloc)?;
        // add new ChunkOffset entry to update this new offset
        offsets.push(offset);
        self.count += 1;
        et.w.changed = changed; // set this later if successful in editing mdat
        // add directory as a new mdat chunk
        Some(vec![Edit { start: 0, end: 0, data: Some(data.into()), item: Some(id) }])
    }

    /// Add new infe entry to iinf box. Returns the data, which is compressed if necessary.
    fn add_info(&mut self, et: &mut ExifTool, name: &str, id: i64, mut data: Vec<u8>) -> Vec<u8> {
        let mut text = b"Exif\0".to_vec();
        if name == "XMP" {
            text = b"mime\0application/rdf+xml\0".to_vec();
            // write compressed XMP if Compress option is set
            if et.options.compress.truthy() && !data.is_empty() {
                et.vprint(0, format!("  (Deflating new {name} metadata)\n"));
                data = zlib::deflate(&data);
                text.extend_from_slice(b"deflate\0");
            }
        }
        let n = text.len() as u32 + 16;
        let infe = &mut self.add.iinf;
        if id < 0x10000 {
            infe.extend_from_slice(&n.to_be_bytes());
            infe.extend_from_slice(b"infe\x02\0\0\x01");
            infe.extend_from_slice(&(id as u16).to_be_bytes());
        } else {
            infe.extend_from_slice(&(n + 2).to_be_bytes());
            infe.extend_from_slice(b"infe\x03\0\0\x01");
            infe.extend_from_slice(&(id as u32).to_be_bytes());
        }
        infe.extend_from_slice(b"\0\0");
        infe.extend_from_slice(&text);
        data
    }

    /// Add new cdsc to iref (also refer to primary 'tmap' if it exists).
    fn add_reference(&mut self, id: i64, primary: i64, long: bool) {
        let number = |n: i64| if long { (n as u32).to_be_bytes().to_vec() } else { (n as u16).to_be_bytes().to_vec() };
        let to: Vec<u8> = [Some(primary), self.tone_map].into_iter().flatten().flat_map(number).collect();
        let count = if self.tone_map.is_some() { 2u16 } else { 1 };
        let body = [b"cdsc", &number(id)[..], &count.to_be_bytes(), &to].concat();
        self.add.iref.extend_from_slice(&(body.len() as u32 + 4).to_be_bytes());
        self.add.iref.extend_from_slice(&body);
    }

    /// Add new entry to iloc table (see ISO14496-12:2015 pg.79). Returns the position of the
    /// offset in it.
    fn add_location(
        &mut self,
        et: &mut ExifTool,
        name: &str,
        id: i64,
        len: i64,
        out: &[u8],
        iloc: &BoxPos,
    ) -> Option<ChunkOffset> {
        let siz = get16u(out, iloc.pos + 12); // get size information
        let (noff, nlen, nbas, nind) = (siz >> 12, siz >> 8 & 0x0f, siz >> 4 & 0x0f, siz & 0x0f);
        let start = self.add.iloc.len() as i64;
        // (offset is set to 0 as flag that this is a new idat chunk being added)
        let (mut entry, has_index) = match get8u(out, iloc.pos + 8) {
            0 => ([&(id as u16).to_be_bytes()[..], b"\0\0"].concat(), false),
            1 => ([&(id as u16).to_be_bytes()[..], b"\0\0\0\0"].concat(), true),
            2 => ([&(id as u32).to_be_bytes()[..], b"\0\0\0\0"].concat(), true),
            version => {
                et.warn(format!("Can't create {name}. Unsupported iloc version {version}"));
                return None;
            }
        };
        let pbas = start + entry.len() as i64;
        entry.extend(set_var_int(0, nbas));
        entry.extend_from_slice(b"\0\x01");
        if has_index {
            entry.extend(set_var_int(0, nind));
        }
        let poff = pbas + nbas + 2 + if has_index { nind } else { 0 };
        entry.extend(set_var_int(0, noff));
        entry.extend(set_var_int(len, nlen));
        self.add.iloc.extend_from_slice(&entry);
        let end = iloc.pos + iloc.len;
        match (noff, nbas) {
            (4 | 8, _) => Some(ChunkOffset::single("iloc", end + poff, noff, Some(id))),
            // offset_size is zero, so store the offset in base_offset instead
            (0, 4 | 8) => Some(ChunkOffset::single("iloc", end + pbas, nbas, Some(id))),
            (0, _) => {
                et.warn(format!("Can't create {name}. Invalid iloc offset+base size"));
                None
            }
            _ => {
                et.warn(format!("Can't create {name}. Invalid iloc offset size"));
                None
            }
        }
    }

    /// Insert new entries into iinf, iref and iloc boxes, and add new pitm box after hdlr if
    /// necessary.
    fn insert(
        &mut self,
        et: &mut ExifTool,
        boxes: &mut Boxes,
        out: &mut Vec<u8>,
        offsets: &mut [ChunkOffset],
    ) -> Option<()> {
        let mut added = 0;
        // (a new iref box has the same position as the box that follows it)
        let mut order: Vec<(i64, i64, PStr)> = boxes.0.iter().map(|(tag, b)| (b.pos, b.len, tag.clone())).collect();
        order.sort();
        for (_, _, tag) in order {
            let Some(place) = boxes.0.get_mut(&tag) else { continue };
            place.pos += added;
            let pos = place.pos;
            let mut new = match &tag[..] {
                b"hdlr" => self.add.pitm.take().unwrap_or_default(),
                b"iinf" => std::mem::take(&mut self.add.iinf),
                b"iref" => std::mem::take(&mut self.add.iref),
                b"iloc" => std::mem::take(&mut self.add.iloc),
                _ => continue,
            };
            if new.is_empty() {
                continue;
            }
            if place.len == 0 {
                if tag != "iref" {
                    et.error("Internal error adding iref box");
                    break;
                }
                // create new iref box
                let version = place.version.unwrap_or(0) as u8;
                let len = (12 + new.len() as u32).to_be_bytes();
                new = [&len, &b"iref"[..], &[version, 0, 0, 0], &new].concat();
            } else if tag != "hdlr" {
                let n = get32u(out, pos) + new.len() as i64;
                put32(n, out, pos); // increase box size
            }
            if tag == "iinf" || tag == "iloc" {
                let version = get8u(out, pos + 8);
                let (is_short, at) = if tag == "iinf" { (version == 0, 12) } else { (version < 2, 14) };
                if is_short {
                    let n = get16u(out, pos + at) + self.count;
                    if n > 0xffff {
                        et.error("Can't currently handle rollover to long item count");
                        return None;
                    }
                    put16(n, out, pos + at); // incr count
                } else {
                    let n = get32u(out, pos + at) + self.count;
                    put32(n, out, pos + at); // incr count
                }
            }
            if tag == "iloc" {
                // must also update pointer locations in this box
                for co in offsets.iter_mut() {
                    co.pos += added;
                }
            }
            // add new entries to this box (or add pitm after hdlr)
            let end = ((pos + place.len).max(0) as usize).min(out.len());
            out.splice(end..end, new.iter().copied());
            place.len += new.len() as i64;
            added += new.len() as i64; // positions are shifted by length of new entries
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::media::OffsetKind;
    use super::*;

    /// A box with the numbers of an item list. The first digit of each number is its size.
    fn iloc(numbers: &[(u8, u64)]) -> Vec<u8> {
        let bytes = |&(size, n): &(u8, u64)| n.to_be_bytes()[8 - size as usize..].to_vec();
        numbers.iter().flat_map(bytes).collect()
    }

    /// Positions, sizes, base offsets and items of the offsets that must be fixed.
    fn offsets(version: u8, sizes: u16, numbers: &[(u8, u64)]) -> (bool, Vec<(i64, i64, i64, i64)>) {
        let data = [&[version, 0, 0, 0][..], &sizes.to_be_bytes(), &iloc(numbers)].concat();
        let mut list = Vec::new();
        let ok = handle_iloc(&mut ExifTool::new(), &data, 100, &mut list).is_some();
        assert!(list.iter().all(|co| (co.kind == OffsetKind::Co64) == (co.size == 8) && co.atom == Some("iloc")));
        (ok, list.iter().map(|co| (co.pos, co.size, co.base, co.item.unwrap_or(-1))).collect())
    }

    #[test]
    fn offsets_of_items() {
        // item 1 with one part, and item 2 with two parts
        let one = [(2, 1), (2, 0), (2, 1), (4, 1000), (4, 20)];
        let two = [(2, 2), (2, 0), (2, 2), (4, 2000), (4, 5), (4, 1500), (4, 6)];
        let list = [&[(2, 2)][..], &one, &two].concat();
        assert_eq!(offsets(0, 0x4400, &list), (true, vec![(122, 4, 0, 1), (136, 4, 0, 2), (144, 4, 0, 2)]));
        assert_eq!(offsets(0, 0x4400, &list[..6]), (false, vec![(122, 4, 0, 1)]));
        assert_eq!(offsets(0, 0x5400, &list), (false, vec![]));
        // the larger one of base offset and offset is changed
        let base = [(2, 1), (2, 1), (2, 0), (4, 1000), (2, 1), (4, 10), (4, 20)];
        assert_eq!(offsets(0, 0x4440, &base), (true, vec![(120, 4, 10, 1)]));
        let base = [(2, 1), (2, 1), (2, 0), (8, 5), (2, 1), (4, 1000), (4, 20)];
        assert_eq!(offsets(0, 0x4480, &base), (true, vec![(130, 4, 5, 1)]));
        // the data of item 1 is in the 'idat' box
        let item = |id, method, offset| [(2, id), (2, method), (2, 0), (2, 1), (4, 7), (4, offset), (4, 20)];
        let list = [&[(2, 2)][..], &item(1, 1, 1000), &item(2, 0, 3000)].concat();
        assert_eq!(offsets(1, 0x4404, &list), (true, vec![(148, 4, 0, 2)]));
        let long = [(4, 1), (4, 70000), (2, 0), (2, 0), (2, 1), (8, 0x1_0000_03e8), (4, 20)];
        assert_eq!(offsets(2, 0x8400, &long), (true, vec![(128, 8, 0, 70000)]));
    }

    #[test]
    fn ids_of_groups() {
        let atom = |kind: &str, data: &[u8]| {
            [&(data.len() as u32 + 8).to_be_bytes()[..], kind.as_bytes(), data].concat()
        };
        let group = |kind: &str, id: u8| atom(kind, &[0, 0, 0, 0, 0, 0, 0, id, 0, 0, 0, 0]);
        let ids = |boxes: &[Vec<u8>], cut: i64| {
            let data = [&b"xx"[..], &atom("grpl", &boxes.concat())].concat();
            let place = BoxPos { pos: 2, len: data.len() as i64 - 2 - cut, version: None };
            let mut ids: Vec<i64> = group_ids(&data, Some(&place))?.into_iter().collect();
            ids.sort_unstable();
            Some(ids)
        };
        let boxes = [group("altr", 77), atom("free", b"abc"), group("ster", 78)];
        assert_eq!(ids(&boxes, 0), Some(vec![77, 78]));
        assert_eq!(ids(&boxes, 1), None);
        let uuid = atom("uuid", &[&[b'u'; 16][..], &group("altr", 79)[8..]].concat());
        assert_eq!(ids(&[uuid], 0), Some(vec![79]));
        assert_eq!(ids(&[atom("altr", &[0; 8])], 0), None);
        assert_eq!(group_ids(b"", None), Some(HashSet::new()));
    }
}
