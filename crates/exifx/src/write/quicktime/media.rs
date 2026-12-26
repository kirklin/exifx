// SPDX-License-Identifier: GPL-3.0-or-later
//! Media data of the file being written: changing parts of it, and updating the offsets that
//! refer to it.

use super::Fail;
use crate::value::ToSize;
use crate::engine::ExifTool;
use crate::engine::binary::{get32u, get64u, put32, put64};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::value::Str;
use crate::write::writer::{copy_block, CopyError};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Type of the atom with an offset that must be updated when the media data moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OffsetKind {
    /// 'stco': 32-bit offsets
    Stco,
    /// 'co64': 64-bit offsets
    Co64,
    /// 'uuid' atom of a CR3 file, which may be referenced by 'CTBO'
    Uuid,
    /// 'CTBO': offsets and sizes of some atoms of a CR3 file
    Ctbo,
}

/// Position of an offset table in the data being written (an entry of
/// `ChunkOffset`).
#[derive(Clone, Debug)]
pub struct ChunkOffset {
    pub kind: OffsetKind,
    /// Name of the atom if this is a single offset in an 'iloc' or 'gps ' atom, instead of a
    /// table
    pub atom: Option<&'static str>,
    pub pos: i64,
    pub size: i64,
    /// Base offset: added to the offset to get the position in the file
    pub base: i64,
    /// ID of the item of a HEIC file that uses this offset
    pub item: Option<i64>,
}

impl ChunkOffset {
    /// The offset tables in an atom
    pub fn table(kind: OffsetKind, pos: i64, size: i64) -> ChunkOffset {
        ChunkOffset { kind, atom: None, pos, size, base: 0, item: None }
    }

    /// An offset with 4 or 8 bytes in another atom
    pub fn single(atom: &'static str, pos: i64, size: i64, item: Option<i64>) -> ChunkOffset {
        let kind = if size == 4 { OffsetKind::Stco } else { OffsetKind::Co64 };
        ChunkOffset { kind, atom: Some(atom), pos, size, base: 0, item }
    }
}

/// Offsets in an atom, which are passed to the function that writes the containing atom.
pub type ChunkOffsets = Rc<RefCell<Vec<ChunkOffset>>>;

/// Part of the media data: a chunk of the original file, or new data.
#[derive(Debug)]
pub struct Chunk {
    /// Position in the original file
    start: i64,
    /// End in the original file (zero if it runs to the end of the file)
    end: i64,
    /// Header of the 'mdat' atom if this is its first part
    header: Vec<u8>,
    /// Position in the new file
    new_pos: i64,
    /// New data that replaces this part of the file
    data: Option<Str>,
    /// ID of the item of a HEIC file if the data is new
    item: Option<i64>,
}

impl Chunk {
    pub fn new(start: i64, end: i64, header: &[u8]) -> Chunk {
        Chunk { start, end, header: header.to_vec(), new_pos: 0, data: None, item: None }
    }
}

/// Change of the media data.
#[derive(Clone, Debug, Default)]
pub struct Edit {
    /// Part of the original file to replace (both are zero to add a new chunk)
    pub start: i64,
    pub end: i64,
    /// New data (`None` to delete the old data)
    pub data: Option<Str>,
    /// ID of the item of a HEIC file that it belongs to
    pub item: Option<i64>,
}

impl Edit {
    /// Is this edit inside of a chunk?
    fn is_in(&self, chunk: &Chunk) -> bool {
        // (newly created chunk)
        self.start == 0
            // (edit is inside chunk)
            || ((self.start < chunk.end || chunk.end == 0) && self.end > chunk.start)
            // (edit inserted at start or end of chunk)
            || (self.start == self.end && (self.start == chunk.start || self.start == chunk.end))
    }
}

/// Edit mdat blocks as required. The offsets of new chunks are initialized in `out`.
pub fn edit_chunks(
    et: &mut ExifTool,
    chunks: &mut Vec<Chunk>,
    edits: Vec<Edit>,
    out: &mut [u8],
    offsets: &[ChunkOffset],
) -> Result<(), Fail> {
    for mut edit in edits {
        let mut new: Vec<Chunk> = Vec::new();
        let mut first = 0; // chunk with the header of the current mdat
        let mut changed = false;
        for mut chunk in std::mem::take(chunks) {
            if !chunk.header.is_empty() {
                first = new.len();
            }
            // (don't replace a newly added chunk)
            if chunk.item.is_some() || changed || !edit.is_in(&chunk) {
                new.push(chunk);
                continue;
            }
            if edit.start == 0 {
                (edit.start, edit.end) = (chunk.start, chunk.start); // insert at start of this mdat
            } else if edit.start < chunk.start || (edit.end > chunk.end && chunk.end != 0) {
                et.error("ItemInfo runs across mdat boundary");
                return Err(Fail);
            }
            // calculate difference in mdat size
            let diff = edit.data.as_ref().map_or(0, |d| d.len() as i64) - (edit.end - edit.start);
            // edit size of mdat in header if necessary
            if diff != 0 {
                change_size(et, new.get_mut(first).map_or(&mut chunk.header, |c| &mut c.header), diff)?;
            }
            changed = true;
            let added = edit.data.take().map(|data| Chunk {
                data: Some(data),
                item: edit.item,
                ..Chunk::new(edit.start, edit.end, b"")
            });
            // remove the edited section of this chunk (if any) and replace with new data (if any)
            if edit.start > chunk.start {
                // add remaining data after edit (or empty stub in case it is referenced by an offset)
                let rest = Chunk::new(edit.end, chunk.end, b"");
                chunk.end = edit.start; // now ends at start of edit
                new.push(chunk);
                new.extend(added);
                new.push(rest);
                continue;
            }
            if let Some(mut added) = added {
                // insert the new chunk before this chunk, moving the header to the new chunk
                added.header = std::mem::take(&mut chunk.header);
                new.push(added);
                // initialize ChunkOffset pointer if necessary
                if let Some(id) = edit.item.filter(|&id| id != 0) {
                    let mut n = 0;
                    for co in offsets.iter().filter(|co| co.item == Some(id)) {
                        n += 1;
                        if co.kind == OffsetKind::Stco {
                            put32(chunk.start, out, co.pos);
                        } else {
                            put64(chunk.start, out, co.pos);
                        }
                    }
                    if n != 1 {
                        et.error("Internal error updating chunk offsets");
                    }
                }
            }
            chunk.start = edit.end; // remove old data
            new.push(chunk);
        }
        *chunks = new;
        if changed {
            et.w.changed += 1;
        } else {
            et.error("Internal error modifying mdat");
        }
    }
    Ok(())
}

/// Change the size in the header of an atom.
fn change_size(et: &mut ExifTool, header: &mut [u8], diff: i64) -> Result<(), Fail> {
    match header.len() {
        8 => {
            let size = get32u(header, 0);
            // (0 size = extends to end of file)
            if size != 0 {
                let size = size + diff;
                if size > 0xffff_ffff {
                    et.error("Can't yet grow mdat across 4GB boundary");
                    return Err(Fail);
                }
                put32(size, header, 0);
            }
        }
        16 => {
            let size = get64u(header, 8);
            if size != 0 {
                put64(size + diff, header, 8);
            }
        }
        _ => {
            et.error("Internal error. Invalid mdat header");
            return Err(Fail);
        }
    }
    Ok(())
}

/// Determine our new mdat positions. The first one follows the data with length `pos`.
pub fn set_positions(chunks: &mut [Chunk], mut pos: i64) {
    for chunk in chunks {
        pos += chunk.header.len() as i64;
        chunk.new_pos = pos;
        pos += chunk.data.as_ref().map_or(chunk.end - chunk.start, |d| d.len() as i64);
    }
}

/// Fix up offsets for new mdat position(s) (and uuid positions in CR3 images).
pub fn fix_offsets(
    et: &mut ExifTool,
    out: &mut [u8],
    offsets: &[ChunkOffset],
    chunks: &[Chunk],
) -> Result<(), Fail> {
    for co in offsets {
        let is_long = match co.kind {
            OffsetKind::Stco => false,
            OffsetKind::Co64 => true,
            OffsetKind::Uuid => continue,
            OffsetKind::Ctbo => {
                if let Err(msg) = update_ctbo(et, out, co, offsets, chunks) {
                    et.error(msg);
                    return Ok(());
                }
                continue;
            }
        };
        let (mut pos, mut len) = (co.pos, co.size);
        let size = if is_long { 8 } else { 4 };
        let (tag, n) = match co.atom {
            Some(atom) => (atom, 1), // this is an offset in an iloc or 'gps ' atom
            None if len < 8 => continue,
            None => {
                let n = get32u(out, pos + 4); // get number of entries in table
                pos += 8;
                len -= 8;
                (if is_long { "co64" } else { "stco" }, n)
            }
        };
        if n * size > len {
            et.error(format!("Invalid {tag} table"));
            return Err(Fail);
        }
        for pos in (0..n).map(|i| pos + i * size) {
            let val = if is_long { get64u(out, pos) } else { get32u(out, pos) };
            let Some(chunk) = find_chunk(chunks, val.wrapping_add(co.base), co.item) else {
                et.error(format!("Chunk offset in {tag} atom is outside media data"));
                return Err(Fail);
            };
            let val = val.wrapping_add(chunk.new_pos - chunk.start);
            if val < 0 {
                et.error(format!("Error fixing up {tag} offset"));
                return Err(Fail);
            }
            if is_long {
                put64(val, out, pos);
            } else if val <= 0xffff_ffff {
                put32(val, out, pos);
            } else {
                et.error(format!("Can't yet promote {tag} offset to 64 bits"));
                return Err(Fail);
            }
        }
    }
    Ok(())
}

/// Find the chunk that contains a position of the original file.
fn find_chunk(chunks: &[Chunk], pos: i64, item: Option<i64>) -> Option<&Chunk> {
    chunks.iter().enumerate().find_map(|(i, chunk)| {
        let ok = if chunk.item.is_some() {
            // (this chunk is associated with an item we edited)
            // set offset only for the corresponding new chunk
            chunk.item == item
                // could have pointed to empty chunk before inserted chunk
                || (pos == chunk.start && chunk.start != chunk.end)
        } else {
            // (some files have an offset right at the end of the data)
            pos >= chunk.start
                && (pos <= chunk.end || chunk.end == 0)
                // step to next chunk if contiguous and at the end of this one
                && !(pos == chunk.end && chunks.get(i + 1).is_some_and(|next| pos == next.start))
        };
        ok.then_some(chunk)
    })
}

/// Update 'CTBO' item offsets/sizes in Canon CR3 images.
fn update_ctbo(
    et: &mut ExifTool,
    out: &mut [u8],
    ctbo: &ChunkOffset,
    offsets: &[ChunkOffset],
    chunks: &[Chunk],
) -> Result<(), &'static str> {
    if ctbo.size <= 12 {
        return Err("Invalid CTBO atom");
    }
    let mdat = chunks.first().ok_or("Missing CR3 image data")?;
    let n = get32u(out, ctbo.pos + 8);
    if ctbo.size < n * 20 + 12 {
        return Err("Truncated CTBO atom");
    }
    // determine uuid types, and build an offset lookup based on CTBO ID number
    let mut places: HashMap<i64, (i64, Option<i64>)> = HashMap::new();
    // (ignore undersized and deleted uuid boxes)
    for uuid in offsets.iter().filter(|co| co.kind == OffsetKind::Uuid && co.size >= 24) {
        let mut pos = uuid.pos;
        if pos + 24 > out.len() as i64 {
            continue; // (will happen for WriteLast uuid tags)
        }
        // check for extended (8-byte) size
        if get32u(out, pos) == 1 {
            if uuid.size < 32 {
                continue;
            }
            pos += 8;
        }
        // get CTBO entry ID based on 16-byte UUID identifier
        let id = out.get(pos.to_size() + 8..pos.to_size() + 24);
        let id = match id {
            Some(b"\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac") => 1, // XMP
            Some(b"\xea\xf4\x2b\x5e\x1c\x98\x4b\x88\xb9\xfb\xb7\xdc\x40\x6e\x4d\x16") => 2, // PreviewImage
            // (ID 3 is used for the 'mdat' atom, which isn't a uuid; ID 4 hasn't been seen yet)
            // something to do with burst-roll image
            Some(b"\x57\x66\xb8\x29\xbb\x6a\x47\xc5\xbc\xfb\x8b\x9f\x22\x60\xd0\x6d") => 5,
            _ => continue,
        };
        places.insert(id, (uuid.pos, Some(uuid.size)));
    }
    // calculate new offset for the first mdat (its size didn't change)
    places.insert(3, (mdat.new_pos - mdat.header.len() as i64, None));
    for pos in (0..n).map(|i| ctbo.pos + 12 + i * 20) {
        let id = get32u(out, pos);
        // (note: can't yet add/delete PreviewImage, but leave this possibility open)
        let can_add = id == 1 || id == 2;
        // ignore if size is zero unless we can add this entry
        if get64u(out, pos + 12) == 0 && !can_add {
            continue;
        }
        let (offset, size) = match places.get(&id) {
            Some(&place) => place,
            None if can_add => (0, Some(0)), // XMP or PreviewImage was deleted
            None => {
                et.error(format!("Can't handle CR3 CTBO ID number {id}"));
                break;
            }
        };
        // update the new offset and size of this entry
        put64(offset, out, pos + 4);
        if let Some(size) = size {
            put64(size, out, pos + 12);
        }
    }
    Ok(())
}

/// Write the media data. Returns false if there was a write error.
pub fn write_chunks(et: &mut ExifTool, raf: &Raf, out: &OutFile, chunks: &[Chunk]) -> bool {
    let mut ok = true;
    for chunk in chunks {
        ok &= out.write(&chunk.header);
        if let Some(data) = &chunk.data {
            ok &= out.write(data);
        } else if !raf.seek(chunk.start, 0) {
            et.error("Seek error");
            break;
        } else if chunk.end != 0 {
            match copy_block(raf, out, chunk.end - chunk.start) {
                Ok(()) => {}
                Err(CopyError::Write) => return false,
                Err(CopyError::Read) => {
                    et.error("Truncated mdat atom");
                    break;
                }
            }
        } else {
            // mdat continues to end of file
            loop {
                let data = raf.read(65536);
                if data.is_empty() {
                    break;
                }
                if !out.write(&data) {
                    ok = false;
                    break;
                }
            }
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Original positions of the chunks, the length of their headers and new data, and their new
    /// positions.
    fn places(chunks: &[Chunk]) -> Vec<(i64, i64, usize, usize, i64)> {
        let new_len = |c: &Chunk| c.data.as_ref().map_or(0, |d| d.len());
        chunks.iter().map(|c| (c.start, c.end, c.header.len(), new_len(c), c.new_pos)).collect()
    }

    fn header(size: u32) -> Vec<u8> {
        [&size.to_be_bytes()[..], b"mdat"].concat()
    }

    fn edit(start: i64, end: i64, data: Option<&str>, item: i64) -> Edit {
        Edit { start, end, data: data.map(Str::from), item: Some(item) }
    }

    #[test]
    fn replaced_part_of_the_media_data() {
        let mut et = ExifTool::new();
        // two 'mdat' atoms with 100 bytes at 1000 and 2000
        let mut chunks = vec![Chunk::new(1000, 1100, &header(108)), Chunk::new(2000, 2100, &header(108))];
        let edits = vec![edit(2010, 2020, Some("0123456789abcde"), 7), edit(1000, 1040, None, 8)];
        edit_chunks(&mut et, &mut chunks, edits, &mut [], &[]).unwrap();
        set_positions(&mut chunks, 500);
        assert_eq!(
            places(&chunks),
            [(1040, 1100, 8, 0, 508), (2000, 2010, 8, 0, 576), (2010, 2020, 0, 15, 586), (2020, 2100, 0, 0, 601)]
        );
        assert_eq!([&chunks[0].header, &chunks[1].header], [&header(68), &header(113)]);
        assert_eq!(et.w.changed, 2);

        // an offset table with 3 entries, and the offset of the item with the new data
        let mut out: Vec<u8> = [0, 3, 1050, 2000, 2020, 2010].iter().flat_map(|n: &u32| n.to_be_bytes()).collect();
        let table = ChunkOffset::table(OffsetKind::Stco, 0, 20);
        let offsets = [table.clone(), ChunkOffset::single("iloc", 20, 4, Some(7))];
        fix_offsets(&mut et, &mut out, &offsets, &chunks).unwrap();
        let numbers: Vec<i64> = (2..6).map(|i| get32u(&out, i * 4)).collect();
        assert_eq!(numbers, [518, 576, 601, 586]);

        // offsets outside of the media data, and a table that is too short
        let mut out = [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 5];
        let short = ChunkOffset { size: 11, ..table.clone() };
        for (co, msg) in [
            (ChunkOffset { size: 12, ..table }, "Chunk offset in stco atom is outside media data"),
            (short, "Invalid stco table"),
        ] {
            let mut et = ExifTool::new();
            assert!(fix_offsets(&mut et, &mut out, &[co], &chunks).is_err());
            assert_eq!(et.get_value("Error", None).to_text(), msg);
        }
    }

    #[test]
    fn new_data_before_the_media_data() {
        let mut et = ExifTool::new();
        // the last 'mdat' atom runs to the end of the file
        let mut chunks = vec![Chunk::new(1000, 0, &header(0))];
        let mut out = vec![0; 12];
        let offsets = [ChunkOffset::single("iloc", 8, 4, Some(3))];
        edit_chunks(&mut et, &mut chunks, vec![edit(0, 0, Some("new"), 3)], &mut out, &offsets).unwrap();
        set_positions(&mut chunks, 100);
        assert_eq!(places(&chunks), [(1000, 1000, 8, 3, 108), (1000, 0, 0, 0, 111)]);
        assert_eq!(chunks[0].header, header(0)); // (this size isn't changed)
        fix_offsets(&mut et, &mut out, &offsets, &chunks).unwrap();
        assert_eq!(get32u(&out, 8), 108);
        // an edit can't be larger than the part that it belongs to
        let mut chunks = vec![Chunk::new(1000, 1100, &header(108))];
        let edits = vec![edit(1090, 1101, Some("x"), 3)];
        assert!(edit_chunks(&mut et, &mut chunks, edits, &mut [], &[]).is_err());
        assert_eq!(et.get_value("Error", None).to_text(), "ItemInfo runs across mdat boundary");
    }

    #[test]
    fn offsets_of_raw_files() {
        let mut et = ExifTool::new();
        // a 'CTBO' atom with entries for XMP (1), the preview (2) and the media data (3), which
        // follows the 'uuid' atom with XMP
        let entry = |id: u32, pos: u64, size: u64| {
            [&id.to_be_bytes()[..], &pos.to_be_bytes(), &size.to_be_bytes()].concat()
        };
        let uuid = b"\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac";
        let xmp = [&[0, 0, 0, 27][..], b"uuid", uuid, b"xmp"].concat();
        let entries = [entry(1, 5, 6), entry(2, 7, 8), entry(3, 9, 1000), entry(5, 0, 0)];
        let mut out = [&xmp[..], &[0; 11], &[4], &entries.concat()].concat();
        let ctbo = ChunkOffset::table(OffsetKind::Ctbo, 27, 92);
        let offsets = [ChunkOffset::table(OffsetKind::Uuid, 0, 27), ctbo];
        let mut chunks = vec![Chunk::new(5000, 6000, &header(1008))];
        set_positions(&mut chunks, 200);
        fix_offsets(&mut et, &mut out, &offsets, &chunks).unwrap();
        let fixed = [entry(1, 0, 27), entry(2, 0, 0), entry(3, 200, 1000), entry(5, 0, 0)];
        assert_eq!(out[39..], fixed.concat());
    }
}
