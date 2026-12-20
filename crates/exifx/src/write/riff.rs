// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteRIFF.pl`: write WebP images.

use crate::engine::binary::{le16, le32, put32, set32, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{tr, PStr, Sv};
use rustc_hash::{FxHashMap, FxHashSet};

crate::subs! { "Image::ExifTool::RIFF" =>
    Process WriteRIFF = write_riff;
}

/// Chunks with metadata that can be created, edited or deleted: chunk, name of the directory
/// in it, and its tag table. EXIF must come before XMP.
const CHUNKS: [(&str, &str, &str); 4] = [
    ("EXIF", "IFD0", "Exif::Main"),
    ("XMP ", "XMP", "XMP::Main"),
    ("ICCP", "ICC_Profile", "ICC_Profile::Main"),
    ("C2PA", "JUMBF", "Jpeg2000::Main"),
];

/// Write RIFF file (currently WebP-type only). Returns 1 on success, 0 if this wasn't a
/// valid RIFF file, or -1 if there was a write error.
///
/// @perl Image::ExifTool::RIFF::WriteRIFF
pub fn write_riff(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
    let mut w = Writer::new(raf, out);

    // do this in 2 passes so we can set the size of the containing RIFF chunk
    // without having to buffer the output (also to set the WebP_Flags)
    for last in [false, true] {
        w.last_pass = last;
        if let Err(result) = w.run_pass(et) {
            return result;
        }
        if !last && !w.raf.seek(0, 0) {
            et.error("Seek error");
            break;
        }
    }
    if w.failed { -1 } else { 1 }
}

/// What to do after a chunk. `Err` has the return value if writing is given up.
enum Next {
    Chunk,
    /// End this pass.
    End,
}
type Step = Result<Next, i64>;

/// State while writing a file.
struct Writer {
    raf: Raf,
    out: OutFile,
    /// The first pass determines the size of the file and the chunks that it has. The
    /// second one writes it.
    last_pass: bool,
    /// There was a write error.
    failed: bool,
    out_size: i64,
    /// Chunks of the new file.
    has: FxHashSet<PStr>,
    /// New metadata chunks: `None` if there is no change, empty if the chunk is deleted.
    new_data: FxHashMap<&'static str, Option<PStr>>,
    image_size: Option<(i64, i64)>,
    /// Position in the original file.
    pos: i64,
    /// Metadata chunks found in this pass.
    done: FxHashSet<PStr>,
    /// Remove the VP8X chunk because it isn't needed any more.
    delete_vp8x: bool,
}

impl Writer {
    fn new(raf: Raf, out: OutFile) -> Writer {
        Writer {
            raf,
            out,
            last_pass: false,
            failed: false,
            out_size: 0,
            has: FxHashSet::default(),
            new_data: FxHashMap::default(),
            image_size: None,
            pos: 0,
            done: FxHashSet::default(),
            delete_vp8x: false,
        }
    }

    /// In the second pass, write to the output file.
    fn write(&mut self, data: &[&[u8]]) {
        if !self.out.write(data.concat()) {
            self.failed = true;
        }
    }

    fn has(&self, chunk: &str) -> bool {
        self.has.contains(chunk.as_bytes())
    }

    /// Flags of the VP8X chunk for the metadata that is written here.
    fn metadata_flags(&self) -> i64 {
        [("XMP ", 0x04), ("EXIF", 0x08), ("ICCP", 0x20)].iter().filter(|(t, _)| self.has(t)).map(|(_, f)| f).sum()
    }

    /// Write the new ICC profile, which must follow the VP8X chunk.
    fn write_icc_profile(&mut self) {
        if let Some(data) = self.new_data.get("ICCP").cloned().flatten().filter(PStr::truthy) {
            self.write(&[&data]);
        }
    }

    fn run_pass(&mut self, et: &mut ExifTool) -> Result<(), i64> {
        self.done.clear();
        // verify this is a valid RIFF file
        let Some(buff) = self.raf.read_exact(12) else { return Err(0) };
        if !buff.starts_with(b"RIFF") && !buff.starts_with(b"RF64") {
            return Err(0);
        }
        if !buff.starts_with(b"RIFF") || &buff[8..] != b"WEBP" {
            let ty = tr::keep(&buff[8..], b"-_a-zA-Z");
            et.error([b"Can't currently write ", &buff[..4], b" ", &ty[..], b" files"].concat());
            return Err(1);
        }
        set_byte_order("II");

        // determine which directories we must write for this file type
        let verbose = et.options.verbose.clone();
        if self.last_pass {
            et.options.verbose = Sv::Int(0); // (avoid duplicate Verbose options here)
        }
        if let Some(map) = pdata!("WriteRIFF.pl/webpMap").to_sv().as_hash() {
            et.init_write_dirs_map(&map, None, None);
        }
        if et.w.adds_dir("EXIF") {
            // set flag to add IFD0 if adding EXIF (don't ask)
            et.w.add_dirs.insert("IFD0".into(), Some("EXIF".into()));
        }
        if self.last_pass {
            et.options.verbose = verbose;
            self.write_header(et, buff);
        } else {
            self.out_size += buff.len() as i64;
        }
        self.pos = 12;
        // Read chunks in RIFF image
        while let Next::Chunk = self.next_chunk(et)? {}
        Ok(())
    }

    /// Write the RIFF header, and the VP8X chunk if it must be created.
    fn write_header(&mut self, et: &mut ExifTool, buff: PStr) {
        let needs_vp8x = ["ANIM", "XMP ", "EXIF", "ALPH", "ICCP"].iter().any(|t| self.has(t));
        let mut new_size = None;
        if self.has("VP8X") && !needs_vp8x && et.w.changed != 0 {
            self.delete_vp8x = true; // delete the VP8X chunk
            self.out_size -= 18; // account for missing VP8X
        } else if needs_vp8x && !self.has("VP8X") {
            if self.image_size.is_some() {
                et.w.changed += 1;
                new_size = self.image_size; // add VP8X chunk
                self.out_size += 18; // account for VP8X size
            } else {
                et.warn("Error getting image size for required VP8X chunk");
            }
        }
        // finally we can set the overall RIFF chunk size:
        let mut head = buff.into_vec();
        put32(self.out_size - 8, &mut head, 4);
        self.write(&[&head]);
        // create VP8X chunk if necessary
        if let Some((width, height)) = new_size {
            et.vprint(0, "  Adding required VP8X chunk (Extended WEBP)\n");
            let mut flags = self.metadata_flags();
            if self.has("ANIM") {
                flags |= 0x02;
            }
            if self.has("ALPH") {
                flags |= 0x10;
            }
            let size = (width - 1) | (((height - 1) & 0xff) << 24);
            let height = ((height - 1) >> 8) as u16;
            self.write(&[b"VP8X", &set32(10), &set32(flags), &set32(size), &height.to_le_bytes()]);
            self.write_icc_profile();
        }
    }

    /// Read a chunk, and write it.
    fn next_chunk(&mut self, et: &mut ExifTool) -> Step {
        let head = self.raf.read(8);
        if head.len() < 8 {
            if !head.is_empty() {
                et.error("RIFF format error");
                return Err(1);
            }
            // all done if we hit end of file unless we need to add EXIF or XMP
            if !["EXIF", "XMP ", "ICCP"].iter().any(|d| et.w.adds_dir(d)) {
                return Ok(Next::End);
            }
            // continue to add required EXIF or XMP chunks
            return self.edit_chunk(et, &PStr::EMPTY, 0);
        }
        self.pos += 8;
        let (tag, len) = (head.slice(..4), le32(&head, 4));
        if len == 0 {
            if tag == b"\0\0\0\0" {
                // avoid reading through corrupted files filled with nulls because it takes forever
                et.error("Encountered empty null chunk. Processing aborted");
                return Err(1);
            }
            // (just in case a tag may have no data)
            if self.last_pass {
                self.write(&[&head]);
            } else {
                self.out_size += head.len() as i64;
            }
            return Ok(Next::Chunk);
        }
        // RIFF chunks are padded to an even number of bytes
        let padded_len = len + (len & 1);
        // handle incorrect "XMP\0" chunk ID written by Google software
        if let Some(group) = pdata!("WriteRIFF.pl/deletableGroup").lookup(&tag) {
            if et.w.deletes(group.bytes()) {
                // just ignore this chunk if deleting the associated group
                if !self.raf.seek(padded_len, 1) {
                    et.error("Seek error");
                    return Ok(Next::End);
                }
                if self.last_pass {
                    et.vprint(0, format!("  Deleting {}\n", group.text()));
                }
                et.w.changed += 1;
                return Ok(Next::Chunk);
            }
            if self.last_pass && tag == b"XMP\0" {
                et.warn_minor("Incorrect XMP tag ID", 1);
            }
        }
        // edit/add/delete necessary metadata chunks (EXIF must come before XMP)
        let edit = et.w.edit_dirs.get(&tag).is_some_and(|p| p.as_ref().is_some_and(PStr::truthy));
        if edit || tag == b"XMP " && et.w.adds_dir("EXIF") {
            return self.edit_chunk(et, &tag, len);
        }
        self.pos += padded_len; // set read position at end of chunk data
        if tag == b"VP8X" {
            return self.vp8x_chunk(et, &head, padded_len);
        }
        self.copy_chunk(et, &tag, &head, padded_len)
    }

    /// Write a metadata chunk, or the new ones at the end of the file if there is no `tag`.
    fn edit_chunk(&mut self, et: &mut ExifTool, tag: &PStr, mut len: i64) -> Step {
        let mut handled = false;
        let mut padded_len = len + (len & 1);
        let mut buff = PStr::EMPTY;
        if padded_len > 0 {
            if !self.done.insert(tag.clone()) && !self.last_pass {
                et.warn(format!("Duplicate '{tag}' chunk"));
            }
            buff = match self.raf.read_exact(padded_len) {
                Some(b) => b,
                None => {
                    et.error(format!("Truncated '{tag}' chunk"));
                    return Ok(Next::End);
                }
            };
            self.pos += padded_len; // update current position
        }
        // add/edit/delete EXIF/XMP/ICCP (note: EXIF must come before XMP, and ICCP is written elsewhere)
        for (chunk, dir_name, table_name) in CHUNKS {
            let is_this = tag == chunk;
            let can_add = tag.is_empty() || *tag == b"XMP " && chunk == "EXIF";
            if !is_this && !(can_add && et.w.adds_dir(chunk)) {
                continue;
            }
            let mut start = None;
            if !self.last_pass {
                // write the EXIF and save the result for the next pass
                if *tag == b"EXIF" {
                    // (only need to set directory start for EXIF)
                    start = Some(0);
                    if buff.starts_with(b"Exif\0\0") {
                        if et.w.deletes("EXIF") {
                            // remove incorrect header if rewriting anyway
                            buff = buff.slice(6..);
                            len -= 6;
                            padded_len -= 6;
                            start = None;
                        } else {
                            et.warn_minor("Improper EXIF header", 1);
                            start = Some(6);
                        }
                    }
                }
                // write the new directory to memory
                let mut dir = DirInfo {
                    data_pos: Some(0), // (relative to Base)
                    dir_start: start,
                    base: Some(self.pos - padded_len),
                    parent: Some(chunk.into()),
                    dir_name: Some(dir_name.into()),
                    // must pass the definition to enable deletion of C2PA information
                    tag_info: table("RIFF::Main").entry(chunk).and_then(|e| e.single().cloned()),
                    ..DirInfo::from_data(if is_this { buff.clone() } else { PStr::EMPTY }) // or create from scratch
                };
                // (override writeProc for EXIF because it has the TIFF header)
                let proc = (chunk == "EXIF").then(|| find_code("Image::ExifTool::WriteTIFF"));
                let data = et.write_directory_with(&mut dir, table(table_name), proc.as_ref());
                self.new_data.insert(chunk, data);
            }
            et.w.add_dirs.shift_remove(chunk.as_bytes()); // (don't try to add again)
            let Some(data) = self.new_data.get(chunk).cloned().flatten() else { continue };
            if is_this {
                handled = true; // set flag indicating we edited this tag
                // increment CHANGED count if we are deleting the directory
                if data.is_empty() {
                    et.w.changed += 1;
                }
            }
            if data.is_empty() {
                continue;
            }
            if self.last_pass {
                // write metadata chunk now (but not ICCP because it was added earlier)
                if chunk != "ICCP" {
                    self.write(&[&data]);
                }
                continue;
            }
            // preserve (incorrect EXIF) header if it existed
            let header = buff.slice(..start.unwrap_or(0) as usize);
            let size = (header.len() + data.len()) as i64;
            // add chunk header and padding
            let pad: &[u8] = if size & 1 != 0 { b"\0" } else { b"" };
            let data = PStr::from([chunk.as_bytes(), &set32(size), &header, &data, pad].concat());
            self.out_size += data.len() as i64;
            self.new_data.insert(chunk, Some(data));
            self.has.insert(chunk.into());
        }
        // just copy XMP, EXIF or ICC if nothing changed
        if !handled && !buff.is_empty() {
            // write the chunk without changes
            if self.last_pass {
                self.write(&[tag, &set32(len), &buff]);
            } else {
                self.out_size += 8 + buff.len() as i64;
                self.has.insert(tag.clone());
            }
        }
        Ok(Next::Chunk)
    }

    /// Update necessary flags in VP8X chunk.
    fn vp8x_chunk(&mut self, et: &mut ExifTool, head: &PStr, len: i64) -> Step {
        let data = if len < 10 { None } else { self.raf.read_exact(len) };
        let Some(data) = data else {
            et.error("Truncated VP8X chunk");
            return Err(1);
        };
        if self.last_pass {
            if self.delete_vp8x {
                et.vprint(0, "  Deleting unnecessary VP8X chunk (Standard WEBP)\n");
                return Ok(Next::Chunk);
            }
            // ...but first set the VP8X flags (reset flags for everything we can write)
            let flags = le32(&data, 0) & !0x2c | self.metadata_flags();
            self.write(&[head, &set32(flags), &data[4..]]);
        } else {
            // get the image size
            self.image_size = Some(((le32(&data, 4) & 0xffffff) + 1, (le32(&data, 6) >> 8) + 1));
            self.out_size += 8 + len;
            self.has.insert("VP8X".into());
        }
        // write ICCP after VP8X
        self.write_icc_profile();
        Ok(Next::Chunk)
    }

    /// Just copy all other chunks.
    fn copy_chunk(&mut self, et: &mut ExifTool, tag: &PStr, head: &PStr, mut len: i64) -> Step {
        if self.last_pass {
            self.write(&[head]);
            // copy the chunk data in 64k blocks
            while len > 0 {
                let Some(data) = self.raf.read_exact(len.min(65536)) else {
                    et.error("Truncated RIFF chunk");
                    break;
                };
                len -= data.len() as i64;
                self.write(&[&data]);
                if self.failed {
                    break;
                }
            }
            return Ok(Next::Chunk);
        }
        self.out_size += head.len() as i64 + len;
        self.has.insert(tag.clone());
        if self.image_size.is_none() {
            // get WebP image size from VP8 or VP8L header
            let (name, size) = match &tag[..] {
                b"VP8 " if len >= 16 => ("VP8", 16),
                b"VP8L" if len >= 6 => ("VP8L", 6),
                _ => ("", 0),
            };
            if size > 0 {
                let Some(data) = self.raf.read_exact(size) else {
                    et.error(format!("Truncated {name} chunk"));
                    return Err(1);
                };
                self.read_image_size(&data);
                len -= size;
            }
        }
        if !self.raf.seek(len, 1) {
            et.error("Seek error");
            return Ok(Next::End);
        }
        Ok(Next::Chunk)
    }

    /// Get the image size from the start of a VP8 (16 bytes) or VP8L chunk (6 bytes).
    fn read_image_size(&mut self, data: &[u8]) {
        if data.len() == 16 {
            if data[3..6] == *b"\x9d\x01\x2a" {
                self.image_size = Some((le16(data, 6) & 0x3fff, le16(data, 8) & 0x3fff));
            }
        } else if data[0] == 0x2f {
            let word = le32(data, 2);
            self.image_size = Some(((le16(data, 1) & 0x3fff) + 1, ((word >> 6) & 0x3fff) + 1));
            if word & 0x100000 != 0 {
                self.has.insert("ALPH".into()); // set alpha flag if necessary
            }
        }
    }
}
