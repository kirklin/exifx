// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the image data of JPEG files and everything that follows it: preview images,
//! maker notes stored after the image, and trailers.

use super::{SOS, Writer};
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::table::table;
use crate::formats::{panasonic, sony};
use crate::value::{Str, Value};
use crate::warnings::warn;
use crate::write::state::{LOAD_PREVIEW, PreviewInfo};
use crate::write::writer::copy_block;

/// Size of the blocks for reading.
const BLOCK: i64 = 65536;

/// The headers of the segment and of the EXIF data, which come before the start of offsets.
const HEADERS: i64 = 10;

/// What follows the main image.
struct Rest {
    /// The first part of this data.
    data: Str,
    /// Position of the data that hasn't been copied yet.
    pos: i64,
    /// Known trailers, already rewritten.
    trailer: Option<DirInfo>,
    /// Don't copy the data between the image and the trailers.
    skip: bool,
}

impl Writer {
    /// Write the SOS segment, the image, and everything after it.
    pub(super) fn write_image(&mut self, et: &mut ExifTool, header: &Str) {
        et.path.pop();
        et.vprint(0, "JPEG SOS\n");
        self.write_segment(SOS, &[header]);
        let raf = self.raf.clone();
        let delete = et.w.deletes("Trailer");
        let trailer = if delete { None } else { et.identify_trailer(&raf, 0) };
        let new_trailer = table("Extra").info("Trailer").and_then(|t| et.get_new_value_hash(&t, None));
        let skip = et.w.del_preview;
        if !(self.file.is_some() || skip || trailer.is_some() || delete || new_trailer.is_some())
            && et.w.hidden_data.is_none()
        {
            // blindly copy the rest of the file
            loop {
                let data = raf.read(BLOCK);
                if data.is_empty() {
                    break;
                }
                if !self.out.write(&data) {
                    self.err = true;
                    break;
                }
            }
            self.complete = true; // success unless we have a file write error
            return;
        }
        let Some(data) = self.copy_to_eoi(et) else { return };
        // remember position of last data copied
        let mut rest = Rest { pos: raf.tell() - data.len() as i64, data, trailer, skip };
        et.set("TrailerStart", rest.pos);
        // write new trailer if specified
        if let Some(nv) = new_trailer {
            // access new value directly to avoid copying a potentially very large data block
            let val = nv.value.borrow().as_ref().and_then(|l| l.first().cloned());
            // (note: "0" will also delete the trailer)
            if let Some(val) = val.filter(Value::truthy) {
                et.vprint(0, "  Writing new trailer");
                self.write(&[&val.data()]);
                et.w.changed += 1;
            } else if raf.seek(0, 2) && raf.tell() != rest.pos {
                et.vprint(0, format!("  Deleting trailer ({} bytes)", raf.tell() - rest.pos));
                et.w.changed += 1; // changed if there was previously a trailer
            }
            return;
        }
        // rewrite existing trailers into buffer
        rest.trailer = rest.trailer.and_then(|mut trailer| {
            raf.seek(-(rest.data.len() as i64), 1); // seek back to just after EOI
            trailer.out_file = Some(OutFile::mem()); // rewrite the trailer
            trailer.set("ScanForTrailer", 1); // scan if necessary
            (et.process_trailers(&mut trailer) != 0).then_some(trailer)
        });
        if self.file.is_some() {
            self.write_buffered(et, &mut rest);
        }
        self.copy_rest(et, rest);
    }

    /// Write the rest of the image (as quickly as possible) up to the EOI. Returns the data
    /// after it that has been read already, or `None` if there is no EOI.
    fn copy_to_eoi(&mut self, et: &mut ExifTool) -> Option<Str> {
        let mut ended_with_ff = false;
        loop {
            let data = self.raf.read(BLOCK);
            if data.is_empty() {
                return None;
            }
            let end = if ended_with_ff && data[0] == 0xd9 {
                Some(1)
            } else {
                crate::value::string::index(&data, b"\xff\xd9", 0).map(|i| i + 2)
            };
            if let Some(end) = end {
                self.complete = true; // the JPEG is OK
                // write up to the EOI
                self.write(&[&data[..end]]);
                return Some(data.slice(end..));
            }
            if data.len() as i64 != BLOCK {
                et.error("JPEG EOI marker not found");
                return None;
            }
            self.write(&[&data]);
            ended_with_ff = data.last() == Some(&0xff);
        }
    }

    /// Set the offsets of data after the image in the maker notes, which are still in memory,
    /// and write this data.
    fn write_buffered(&mut self, et: &mut ExifTool, rest: &mut Rest) {
        // copy HiddenData if necessary
        if et.w.hidden_data.is_some() {
            self.write_hidden_data(et, rest);
        }
        if et.w.leica_trailer.is_some() {
            self.write_leica_trailer(et, rest);
        }
        // handle preview image last
        let preview = et.w.preview_info.take().map(|mut p| {
            self.set_preview_offsets(et, rest, &mut p);
            p
        });
        // clean up and write the buffered data
        if let Some(file) = self.file.take() {
            let buffer = std::mem::replace(&mut self.out, file);
            self.write(&[&buffer.take()]);
        }
        // write preview image
        if let Some(p) = preview.filter(|p| p.data != *LOAD_PREVIEW) {
            // write any junk that existed before the preview image
            if let Some(junk) = &p.junk {
                self.write(&[junk]);
            }
            // write the saved preview image
            self.write(&[&p.data]);
            // (don't increment CHANGED because we could be rewriting existing preview)
            rest.skip = true; // remove old preview
        }
    }

    /// Copy Sony HiddenData.
    fn write_hidden_data(&mut self, et: &mut ExifTool, rest: &mut Rest) {
        let Some(hidden) = et.w.hidden_data.clone() else { return };
        let mut pos = hidden.offset + hidden.base;
        let mut pad = Str::EMPTY;
        // read HiddenData, updating the position with the actual one if necessary
        let data = sony::read_hidden_data(et, &mut pos, hidden.size);
        if let Some(data) = &data {
            // preserve padding to avoid invalidating MPF pointers (yuk!)
            let len = pos - rest.pos;
            // (the file position must not change if the length is negative)
            match (len >= 0).then(|| self.raf.read_at(rest.pos, len)).flatten() {
                Some(p) => pad = p,
                None => {
                    et.error_minor("Error reading HiddenData padding", true);
                }
            }
            rest.pos += (pad.len() + data.len()) as i64; // update end position
        }
        // set MakerNote pointer and size (subtract 10 for segment and EXIF headers)
        let value = self.out.tell() + pad.len() as i64 - HEADERS;
        self.out.with_mem(|d| hidden.fixup.set_marker_pointers(d, "HiddenData", value, 0));
        // keep padding for now
        self.out.write(&pad);
        self.out.write(data.unwrap_or_default());
    }

    /// Rewrite Leica maker notes that are stored after the image.
    fn write_leica_trailer(&mut self, et: &mut ExifTool, rest: &mut Rest) {
        // (Perl warns if one of the positions isn't known)
        let position = |pos: Option<i64>| {
            pos.unwrap_or_else(|| {
                warn("Use of uninitialized value in subtraction (-)\n");
                0
            })
        };
        let end = match &rest.trailer {
            Some(t) => position(t.data_pos),
            None => {
                if !self.raf.seek(0, 2) {
                    self.err = true;
                }
                self.raf.tell()
            }
        };
        let Some(leica) = &mut et.w.leica_trailer else { return };
        leica.trail_pos = Some(rest.pos);
        leica.trail_len = Some(end - rest.pos);
        let fixup = leica.fixup.clone();
        // get _absolute_ position of new Leica trailer
        let start = self.file.as_ref().map_or(0, OutFile::tell) + self.out.tell();
        let data = panasonic::process_leica_trailer(et, Some(start));
        // allow some junk before Leica trailer (just in case)
        let junk = position(et.flag("LeicaTrailerPos").then(|| et.int("LeicaTrailerPos"))) - rest.pos;
        // set MakerNote pointer and size (subtract 10 for segment and EXIF headers)
        let value = self.out.tell() - HEADERS + junk;
        self.out.with_mem(|d| fixup.set_marker_pointers(d, "LeicaTrailer", value, 0));
        // use this fixup to set the size too (sneaky)
        let size = match &data {
            Some(d) => Some(d.len() as i64 - junk),
            None => et.w.leica_trailer.as_ref().map(|l| l.size),
        };
        if let Some(size) = size {
            // (the size is stored in front of the pointer)
            self.out.with_mem(|d| fixup.set_marker_pointers(d, "LeicaTrailer", size, -4));
        }
        if let Some(data) = data {
            self.write(&[&data]); // write new Leica trailer
            rest.skip = true; // delete existing Leica trailer
        }
    }

    /// Locate preview image and fix up preview offsets.
    fn set_preview_offsets(&mut self, et: &mut ExifTool, rest: &mut Rest, preview: &mut PreviewInfo) {
        let is_sony = et.str("Make").to_ascii_uppercase().starts_with(b"SONY");
        let scan_len = if is_sony { 65536 } else { 1024 };
        if rest.data.len() < scan_len {
            // make sure we have enough trailer to scan
            let more = self.raf.read((scan_len - rest.data.len()) as i64);
            rest.data = [&rest.data[..], &more].concat().into();
        }
        // get new preview image position, relative to EXIF base
        let mut pos = self.out.tell() - HEADERS; // (subtract 10 for segment and EXIF headers)
        // adjust position if image isn't at the start (eg. Olympus E-1/E-300)
        let junk = preview_junk(&rest.data, is_sony);
        pos += junk as i64;
        // fix up the preview offsets to point to the start of the new image
        pos += preview.base_shift;
        // adjust to absolute file offset if necessary (Samsung STMN)
        if preview.absolute {
            pos += self.file.as_ref().map_or(0, OutFile::tell) + HEADERS;
        }
        let fixup = &preview.fixup;
        let old = |marker| self.out.with_mem(|d| fixup.marker_pointers(d, marker, 0).first().copied()).flatten();
        if preview.relative {
            // adjust for our base by looking at how far the pointer got shifted
            pos -= old("PreviewImage").unwrap_or(0);
        } else if preview.change_base {
            // Leica S2 uses relative offsets for the preview only (leica sucks)
            pos -= old("LeicaTrailer").unwrap_or(0);
        }
        self.out.with_mem(|d| fixup.set_marker_pointers(d, "PreviewImage", pos, 0));
        if preview.data != *LOAD_PREVIEW && junk > 0 {
            // write any junk that existed before the preview image
            preview.junk = Some(rest.data.slice(..junk));
        }
    }

    /// Copy over preview image (or other data) if necessary, and write the trailers.
    fn copy_rest(&mut self, et: &mut ExifTool, rest: Rest) {
        if !rest.skip {
            let end = match &rest.trailer {
                // copy everything up to start of first processed trailer
                Some(t) => t.data_pos.unwrap_or(rest.pos),
                // copy everything up to end of file
                None => {
                    if !self.raf.seek(0, 2) {
                        self.err = true;
                    }
                    self.raf.tell()
                }
            };
            let extra = end - rest.pos;
            if extra > 0 && et.w.deletes("Trailer") {
                et.vprint(0, format!("  Deleting unknown trailer ({extra} bytes)\n"));
                et.w.changed += 1;
            } else if extra > 0 {
                // copy over unknown trailer
                et.vprint(0, format!("  Preserving unknown trailer ({extra} bytes)\n"));
                if !self.raf.seek(rest.pos, 0) || copy_block(&self.raf, &self.out, extra).is_err() {
                    self.err = true;
                }
            }
        }
        // write trailer if necessary
        if let Some(trailer) = &rest.trailer {
            if !et.write_trailer_buffer(trailer, &self.out) {
                self.err = true;
            }
        }
    }
}

/// Number of bytes in front of a preview image that belong to it, or that must be kept.
fn preview_junk(data: &[u8], is_sony: bool) -> usize {
    // (this may also be the second marker of the image: /(\xff\xd8\xff.|.\xd8\xff\xdb)(..)/)
    let start = data.windows(6).position(|w| w[1..3] == *b"\xd8\xff" && (w[0] == 0xff || w[3] == 0xdb));
    let Some(mut junk) = start else { return 0 };
    // Sony previewimage trailer has a 32 byte header
    if is_sony && junk > 32 {
        // with some newer Sony models, the makernotes preview pointer
        // points to JPEG at end of EXIF inside MPImage preview (what a pain!)
        if data[junk..].starts_with(b"\xff\xd8\xff\xe1") {
            // the first segment is EXIF: get its length
            let len = u16::from_be_bytes([data[junk + 4], data[junk + 5]]) as usize;
            // Sony PreviewImage starts with last 2 bytes of EXIF segment
            // (and first byte is usually "\0", not "\xff", so don't check this)
            let end = junk + len + 3;
            if data.len() > end + 3 && data[end..].starts_with(b"\xd8\xff\xdb") {
                junk += len + 2;
                // (note: this will not copy the trailer after PreviewImage,
                //  which is a 14kB block full of zeros for the A77)
            }
        }
        junk -= 32;
    }
    junk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_before_previews() {
        let image = b"\xff\xd8\xff\xdb\0\x84";
        let junk = |n: usize, image: &[u8]| [&vec![1; n][..], image].concat();
        assert_eq!(preview_junk(b"no image here", false), 0);
        assert_eq!(preview_junk(&junk(40, image), false), 40);
        assert_eq!(preview_junk(&junk(40, image), true), 8);
        assert_eq!(preview_junk(&junk(20, image), true), 20);
        // (Olympus replaces the first byte)
        assert_eq!(preview_junk(&junk(7, b"\0\xd8\xff\xdb\0\x84"), false), 7);
        // image after an EXIF segment with a length of 8 bytes
        let exif = junk(33, b"\xff\xd8\xff\xe1\0\x08abcd\0\xd8\xff\xdb\0\x84");
        assert_eq!(preview_junk(&exif, true), 33 + 10 - 32);
        assert_eq!(preview_junk(&exif, false), 33);
    }
}
