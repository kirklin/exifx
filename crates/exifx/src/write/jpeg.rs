// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing JPEG files, and EXV files, which have the same structure without an image.
//!
//! A JPEG file is a sequence of segments, each with a marker that tells what it contains. The
//! metadata is in the segments before the image data. A first pass finds out which kinds of
//! metadata exist, so that missing segments can be created at the right position in the second
//! pass, which copies or rewrites ([`edit`]) all other segments. The EXIF segment may contain
//! offsets of data that follows the image, so it is kept in memory until the positions of this
//! data are known ([`image`]).

mod edit;
mod image;

use crate::engine::dirinfo::DirInfo;
use crate::engine::jpeg::{
    has_header, is_sof, jpeg_marker_name, COM, EOI, EXIF_HEADER, EXTENDED_XMP_HEADER, MAX_SEGMENT_LEN, PHOTOSHOP_HEADER,
    SOS, XMP_HEADER,
};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use edit::{IccChunks, Segment, XmpParts};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;

/// Largest size of an XMP segment, without its length word.
const MAX_XMP_LEN: usize = 65533;

/// Header of an ICC profile, followed by the number of the chunk and the number of chunks.
const ICC_HEADER: &[u8] = b"ICC_PROFILE\0";

/// How to continue after a segment.
enum Flow {
    /// With the next segment.
    Next,
    /// All done, or the rest of the file can't be read.
    Done,
    /// `WriteJPEG` returns this at once.
    Return(i64),
}

/// A JPEG file being rewritten.
struct Writer {
    raf: Raf,
    /// Destination for the new data.
    out: OutFile,
    /// The new file while `out` is a buffer in memory.
    file: Option<OutFile>,
    /// Was there a write error?
    err: bool,
    is_exv: bool,
    /// An EXV file is created from scratch.
    creating_exv: bool,
    /// The EXIF of HEIC files from some Xiaomi models has other JPEG segments after it.
    xiaomi: bool,
    /// Directory names of the segments that haven't been read yet.
    dirs: VecDeque<PStr>,
    /// Number of these segments for each directory.
    counts: FxHashMap<PStr, i64>,
    /// 0 for directories that exist, and 1 (or more) if they have been written.
    done: FxHashMap<PStr, i64>,
    /// Number of parent directories.
    depth: usize,
    /// EXIF or Photoshop data collected from several segments, and the position of the first.
    combined: Option<Vec<u8>>,
    first_pos: i64,
    xmp: XmpParts,
    icc: IccChunks,
    /// Was the end of the image found?
    complete: bool,
}

impl ExifTool {
    /// `$self->WriteJPEG($dirInfo)`: rewrite a JPEG or EXV file, or create an EXV file. Returns
    /// 1 if successful, 0 if this isn't a valid JPEG file, and -1 if there was a write error.
    ///
    /// @perl Image::ExifTool::WriteJPEG
    pub fn write_jpeg(&mut self, dir: &mut DirInfo) -> i64 {
        let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
        let mut w = Writer {
            raf,
            out,
            file: None,
            err: false,
            is_exv: false,
            creating_exv: false,
            xiaomi: dir.flag("XiaomiMess"),
            dirs: VecDeque::new(),
            counts: FxHashMap::default(),
            done: FxHashMap::default(),
            depth: self.path.len(),
            combined: None,
            first_pos: 0,
            xmp: XmpParts::default(),
            icc: IccChunks::default(),
            complete: false,
        };
        // check to be sure this is a valid JPG or EXV file
        let Some(header) = w.read_header(&self.file_type) else { return 0 };
        self.w.preview_info = None; // reset preview information
        self.w.del_preview = false; // reset flag to delete preview
        w.write(&[&header]);

        // pre-scan image to determine if any create-able segment already exists
        let pos = w.raf.tell();
        let last = w.scan_segments(self);
        if last != Some(SOS) && !w.xiaomi {
            if !w.is_exv {
                self.error("Corrupted JPEG image");
                return 1;
            }
            if last.is_some_and(|m| m != 0 && m != EOI) {
                self.error("Corrupted EXV file");
                return 1;
            }
        }
        if !w.raf.seek(pos, 0) {
            self.error("Seek error");
            return 1;
        }
        // re-write the image
        loop {
            match w.rewrite_segment(self) {
                Flow::Next => {}
                Flow::Done => break,
                Flow::Return(result) => return result,
            }
        }
        // make sure the ICC_Profile was complete
        if w.icc.count.is_some() {
            self.error_minor("Incomplete ICC_Profile record", true);
        }
        self.path.truncate(w.depth);
        // if there is still buffered data, there was an error copying the JPEG
        if w.file.is_some() {
            return 0;
        }
        if !w.complete {
            return 0;
        }
        // add any new trailers we are creating
        if let Some(trailers) = self.add_new_trailers(None, &[]) {
            w.write(&[&trailers]);
        }
        // the result is -1 if we only had a write error
        if w.err {
            return -1;
        }
        if w.creating_exv && self.w.changed == 0 {
            self.error("Nothing written");
            return -1;
        }
        1
    }
}

impl Writer {
    /// `Write($outfile, ...) or $err = 1`
    fn write(&mut self, parts: &[&[u8]]) {
        if !parts.iter().all(|p| self.out.write(p)) {
            self.err = true;
        }
    }

    /// Write one segment.
    fn write_segment(&mut self, marker: u8, parts: &[&[u8]]) {
        let len: usize = parts.iter().map(|p| p.len()).sum();
        self.write(&[&segment_header(marker, len)]);
        self.write(parts);
    }

    /// Check the start of the file, and return what the new file starts with. `None` if this
    /// isn't a JPEG or EXV file.
    fn read_header(&mut self, file_type: &PStr) -> Option<PStr> {
        let mut s = self.raf.read(2);
        if s == b"\xff\xd8"[..] {
            return Some(s);
        }
        if self.xiaomi && s == b"\0\0"[..] {
            s = self.raf.read(2);
            if s == b"\0\x0a"[..] {
                return Some(b"\0\0\0\x0a".into()); // (starts with header length)
            }
        }
        if s.is_empty() {
            if file_type != "EXV" {
                return None;
            }
            self.creating_exv = true;
        } else if s != b"\xff\x01"[..] || self.raf.read(5) != "Exiv2" {
            return None;
        }
        self.is_exv = true;
        Some(b"\xff\x01Exiv2".into())
    }

    /// Find out which segments exist. Returns the last marker that was found.
    fn scan_segments(&mut self, et: &ExifTool) -> Option<u8> {
        let mut last = None;
        // read up to next marker (JPEG markers begin with 0xff)
        while self.raf.read_line_sep(b"\xff").is_some() {
            // JPEG markers can be padded with unlimited 0xff's
            let marker = loop {
                let Some(&m) = self.raf.read(1).first() else { return last };
                last = Some(m);
                if m != 0xff {
                    break m;
                }
            };
            let mut dir = None;
            if marker == SOS || marker == EOI {
                // stop pre-scan at SOS (end of meta information) or EOI (end of image)
                dir = Some(jpeg_marker_name(marker));
            } else if is_sof(marker) {
                if !self.raf.seek(7, 1) {
                    break;
                }
            } else if has_length(marker) {
                // read record length word
                let Some(len) = self.read_length() else { break };
                let mut rest = len;
                if marker & 0xf0 == 0xe0 {
                    // this is an APP segment
                    let n = len.min(64);
                    let Some(data) = self.raf.read_exact(n) else { break };
                    rest -= n;
                    dir = directory_name(marker, &data, self.dirs.back()).map(PStr::from);
                    // (0 = the directory exists, unless we are deleting it anyway)
                    if let Some(d) = dir.as_ref().filter(|d| !et.w.deletes(d)) {
                        self.done.insert(d.clone(), 0);
                    }
                }
                if !self.raf.seek(rest, 1) {
                    break;
                }
            }
            let dir = dir.unwrap_or_else(|| jpeg_marker_name(marker));
            *self.counts.entry(dir.clone()).or_default() += 1;
            self.dirs.push_back(dir);
            if (marker == SOS || marker == EOI) && !self.xiaomi {
                break;
            }
        }
        last
    }

    /// Read the length word of a segment. The result doesn't include the word itself.
    fn read_length(&self) -> Option<i64> {
        let len = self.raf.read_exact(2)?;
        let len = u16::from_be_bytes([len[0], len[1]]) as i64;
        (len >= 2).then_some(len - 2)
    }

    /// Copy or change one segment, and create all those that must come before it.
    fn rewrite_segment(&mut self, et: &mut ExifTool) -> Flow {
        // read up to next marker (JPEG markers begin with 0xff)
        let junk = self.raf.read_line_sep(b"\xff").unwrap_or_default();
        // remove the 0xff but write the rest of the junk up to this point
        // (this will handle the data after the first 7 bytes of SOF segments)
        self.out.write(junk.strip_suffix(b"\xff").unwrap_or(&junk));
        // JPEG markers can be padded with unlimited 0xff's
        let marker = loop {
            match self.raf.read(1).first() {
                Some(0xff) => {}
                Some(&m) => break m,
                None if self.creating_exv => {
                    // create EXV from scratch
                    self.dirs.push_back("EOI".into());
                    self.counts.insert("EOI".into(), 1);
                    break EOI;
                }
                None if self.xiaomi => {
                    self.complete = true;
                    return Flow::Done; // (ends with APP segment)
                }
                None => {
                    et.error("Format error");
                    return Flow::Return(1);
                }
            }
        };
        // read the segment data
        let mut pos = 0;
        let data = if is_sof(marker) {
            self.raf.read_exact(7)
        } else if has_length(marker) && marker != EOI {
            self.read_length().and_then(|len| {
                pos = self.raf.tell();
                self.raf.read_exact(len)
            })
        } else {
            Some(PStr::EMPTY)
        };
        let Some(data) = data else { return Flow::Done };
        let name = jpeg_marker_name(marker);
        let dir_name = self.dirs.pop_front().unwrap_or_default();
        self.create_segments(et, &name);
        self.set_path(et, name.clone());
        // decrement counter for this directory since we are about to process it
        *self.counts.entry(dir_name.clone()).or_default() -= 1;

        // rewrite existing segments
        if is_sof(marker) {
            et.vprint(0, format!("JPEG {name}:\n"));
            self.write(&[&[0xff, marker], &data]);
            return Flow::Next;
        }
        if marker == SOS {
            self.write_image(et, &data);
            return Flow::Done;
        }
        if marker == EOI && (self.is_exv || self.xiaomi) {
            // write EXV EOI (any trailer will be lost)
            self.write(&[b"\xff\xd9"]);
            self.complete = true;
            if !self.xiaomi {
                return Flow::Done;
            }
        } else if !has_length(marker) {
            // handle stand-alone markers 0x00, 0x01 and 0xd0-0xd7 (NULL, TEM, RST0-RST7)
            if marker != 0 {
                et.vprint(0, format!("JPEG {name}:\n"));
            }
            self.write(&[&[0xff, marker]]);
            return Flow::Next;
        }
        et.vprint(0, format!("JPEG {name} ({} bytes)\n", data.len()));
        // group delete of APP segments
        if et.w.deletes(&dir_name) {
            et.vprint(0, format!("  Deleting {dir_name} segment\n"));
            if dir_name == "ICC_Profile" {
                et.warn("ICC_Profile deleted. Image colors may be affected");
            }
            et.w.changed += 1;
            return Flow::Next;
        }
        self.finish_segment(et, Segment::new(marker, name, data, pos))
    }

    /// Change or delete a segment if necessary, and write it.
    fn finish_segment(&mut self, et: &mut ExifTool, mut seg: Segment) -> Flow {
        // rewrite this segment only if we are changing a tag which is contained in its
        // directory (or deleting '*', in which case we need to identify the segment type)
        if et.w.edits_any_dir(&seg.name) || et.w.deletes("*") {
            if let Some(flow) = self.edit_segment(et, &mut seg) {
                return flow;
            }
        }
        // delete necessary segments (including unknown segments if deleting all)
        let is_app = seg.marker & 0xf0 == 0xe0;
        if seg.delete || (et.w.deletes("*") && seg.kind.is_none() && is_app) {
            et.vprint(0, format!("  Deleting {} {} segment\n", seg.name, seg.kind.unwrap_or("unknown")));
            et.w.changed += 1;
            return Flow::Next;
        }
        // write out this segment if there is still data for it
        if let Some(data) = seg.data {
            // write the data for this record (the data could have been
            // modified, so recalculate the length word)
            if data.len() > MAX_SEGMENT_LEN {
                let kind = seg.kind.unwrap_or("Unknown");
                et.error(format!("{kind} {} segment too large! ({} bytes)", seg.name, data.len()));
                self.err = true;
            } else {
                self.write_segment(seg.marker, &[&data]);
            }
        }
        Flow::Next
    }

    /// Set the last entry of the path of directories.
    fn set_path(&self, et: &mut ExifTool, name: impl Into<PStr>) {
        et.path.truncate(self.depth);
        et.path.push(name.into());
    }

    // ---- new segments -----------------------------------------------------------------

    /// Will there be another segment with this directory?
    fn remains(&self, dir: &str) -> bool {
        self.counts.get(dir.as_bytes()).is_some_and(|n| *n != 0)
    }

    /// Has this directory been found (even if it is empty now) or written?
    fn exists(&self, dir: &str) -> bool {
        self.done.contains_key(dir.as_bytes())
    }

    /// Number of times that a directory was written.
    fn written(&self, dir: &str) -> i64 {
        self.done.get(dir.as_bytes()).copied().unwrap_or(0)
    }

    fn set_written(&mut self, dir: &str) {
        self.done.insert(dir.into(), 1);
    }

    /// Must this directory be created now? It is marked as written if so.
    fn must_create(&mut self, et: &ExifTool, dir: &str) -> bool {
        let create = et.w.add_dirs.contains_key(dir.as_bytes()) && !self.exists(dir);
        if create {
            self.set_written(dir);
        }
        create
    }

    /// Create all segments that must come before a segment (nothing comes before SOI).
    fn create_segments(&mut self, et: &mut ExifTool, before: &PStr) {
        if before == "SOI" {
            return;
        }
        if self.must_create(et, "JFIF") {
            self.create_jfif(et);
        }
        // don't create anything before APP0 or APP1 EXIF (containing IFD0)
        if before == "APP0" || self.remains("IFD0") || self.remains("ExtendedEXIF") {
            return;
        }
        // EXIF information must come immediately after APP0
        if self.must_create(et, "IFD0") {
            self.create_exif(et);
        }
        // APP13 Photoshop segment next
        if self.remains("Photoshop") {
            return;
        }
        if self.must_create(et, "Photoshop") {
            self.create_photoshop(et);
        }
        // then APP1 XMP segment
        if self.remains("XMP") {
            return;
        }
        if self.must_create(et, "XMP") {
            self.create_xmp(et);
        }
        // then APP2 ICC_Profile segment
        if self.remains("ICC_Profile") {
            return;
        }
        if self.must_create(et, "ICC_Profile") && !deletes_only(et, "ICC_Profile") {
            self.create_icc_profile(et);
        }
        // then APP12 Ducky segment
        if self.remains("Ducky") {
            return;
        }
        if self.must_create(et, "Ducky") {
            self.create_ducky(et);
        }
        // then APP14 Adobe segment
        if self.remains("Adobe") {
            return;
        }
        if self.must_create(et, "Adobe") {
            self.create_adobe(et);
        }
        // finally, COM segment
        if self.remains("COM") {
            return;
        }
        if self.must_create(et, "COM") && !deletes_only(et, "File") {
            self.create_comment(et);
        }
    }

    /// Create the data of a new directory. `None` if there is nothing to write.
    fn create(&self, et: &mut ExifTool, app: &str, tags: &str) -> Option<PStr> {
        et.vprint(0, format!("Creating {app}:\n"));
        // (the segment may contain several kinds of metadata)
        let app = app.split(' ').next().unwrap_or(app);
        let mut dir = DirInfo { parent: Some(app.into()), ..DirInfo::default() };
        self.set_path(et, app);
        et.write_directory(&mut dir, table(tags)).filter(|d| !d.is_empty())
    }

    fn create_jfif(&mut self, et: &mut ExifTool) {
        if self.exists("Adobe") {
            // JFIF overrides Adobe APP14 colour components, so don't allow this
            // (ref https://docs.oracle.com/javase/8/docs/api/javax/imageio/metadata/doc-files/jpeg_metadata.html)
            et.warn("Not creating JFIF in JPEG with Adobe APP14");
            return;
        }
        et.vprint(0, "Creating APP0:\n");
        et.vprint(0, "  Creating JFIF with default values\n");
        let jfif = b"\x01\x02\x01\0\x48\0\x48\0\0";
        crate::engine::binary::set_order(crate::engine::binary::Order::Big);
        let mut dir = DirInfo {
            data_pt: Some(jfif.into()),
            dir_start: Some(0),
            dir_len: Some(jfif.len() as i64),
            parent: Some("JFIF".into()),
            ..DirInfo::default()
        };
        // must temporarily remove JFIF from the deleted groups so we can
        // delete JFIF and add it back again in a single step
        let deleted = et.w.del_group.get_mut(&b"JFIF"[..]).map(std::mem::take);
        self.set_path(et, "JFIF");
        let data = et.write_directory(&mut dir, table("JFIF::Main"));
        if let (Some(old), Some(n)) = (deleted, et.w.del_group.get_mut(&b"JFIF"[..])) {
            *n = old;
        }
        if let Some(data) = data.filter(|d| !d.is_empty()) {
            self.write_segment(0xe0, &[b"JFIF\0", &data]);
        }
    }

    fn create_exif(&mut self, et: &mut ExifTool) {
        et.vprint(0, "Creating APP1:\n");
        // write new EXIF data
        et.tiff_type = "APP1".into();
        let mut dir =
            DirInfo { dir_name: Some("IFD0".into()), parent: Some("APP1".into()), ..DirInfo::default() };
        self.set_path(et, "APP1");
        let write = find_code("Image::ExifTool::WriteTIFF");
        let data = et.write_directory_with(&mut dir, table("Exif::Main"), Some(&write));
        if let Some(data) = data.filter(|d| !d.is_empty()) {
            self.write_exif(et, &data, "Creating");
            et.w.changed += 1;
        }
    }

    fn create_photoshop(&mut self, et: &mut ExifTool) {
        // write new APP13 Photoshop record to memory
        if let Some(data) = self.create(et, "APP13", "Photoshop::Main") {
            self.write_split(0xed, PHOTOSHOP_HEADER, &data, Split::Plain);
            et.w.changed += 1;
        }
    }

    fn create_xmp(&mut self, et: &mut ExifTool) {
        et.vprint(0, "Creating APP1:\n");
        // write new XMP data
        let mut dir = DirInfo { parent: Some("APP1".into()), ..DirInfo::default() };
        // (XMP is split if required)
        dir.set("MaxDataLen", (MAX_XMP_LEN - XMP_HEADER.len()) as i64);
        self.set_path(et, "APP1");
        let data = et.write_directory(&mut dir, table("XMP::Main"));
        if let Some(data) = data.filter(|d| !d.is_empty()) {
            self.write_xmp(et, &data, &dir);
        }
    }

    fn create_icc_profile(&mut self, et: &mut ExifTool) {
        // write new ICC_Profile data
        if let Some(data) = self.create(et, "APP2", "ICC_Profile::Main") {
            self.write_split(0xe2, ICC_HEADER, &data, Split::Icc);
            et.w.changed += 1;
        }
    }

    fn create_ducky(&mut self, et: &mut ExifTool) {
        // write new Ducky segment data
        if let Some(data) = self.create(et, "APP12 Ducky", "APP12::Ducky") {
            let size = data.len() + 5;
            if size <= MAX_SEGMENT_LEN {
                self.write_segment(0xec, &[b"Ducky", &data]);
            } else {
                et.warn(format!("APP12 Ducky segment too large! ({size} bytes)"));
            }
        }
    }

    fn create_adobe(&mut self, et: &mut ExifTool) {
        let Some(data) = et.get_new_extra("Adobe").0.map(|v| v.data()).filter(PStr::truthy) else { return };
        et.vprint(0, "Creating APP14:\n  Creating Adobe segment\n");
        if data.len() <= MAX_SEGMENT_LEN {
            self.write_segment(0xee, &[&data]);
            et.w.changed += 1;
        } else {
            et.warn(format!("APP14 Adobe segment too large! ({} bytes)", data.len()));
        }
    }

    fn create_comment(&mut self, et: &mut ExifTool) {
        let Some(comment) = et.get_new_values("Comment").into_iter().next().and_then(Sv::defined) else { return };
        et.vprint(0, "Creating COM:\n");
        et.verbose_value("+ Comment", &comment, "");
        self.write_split(COM, b"", &comment.data(), Split::Plain);
        et.w.changed += 1;
    }

    // ---- writing large segments -------------------------------------------------------

    /// `WriteMultiSegment(...) or $err = 1`
    fn write_split(&mut self, marker: u8, header: &[u8], data: &[u8], split: Split) {
        if write_multi_segment(&self.out, marker, header, data, split) == 0 {
            self.err = true;
        }
    }

    /// Write EXIF data as one or more segments.
    fn write_exif(&mut self, et: &mut ExifTool, data: &[u8], verb: &str) {
        if data.len() + EXIF_HEADER.len() > MAX_SEGMENT_LEN {
            if et.options.no_multi_exif.truthy() {
                et.error("EXIF is too large for JPEG segment");
            } else {
                et.warn_minor(format!("{verb} multi-segment EXIF"), 1);
            }
        }
        // switch to buffered output if required
        if self.file.is_none() {
            let state = &et.w;
            let fixups = [
                state.preview_info.as_ref().map(|i| &i.fixup),
                state.leica_trailer.as_ref().map(|l| &l.fixup),
                state.hidden_data.as_ref().map(|h| &h.fixup),
            ];
            for fixup in fixups.into_iter().flatten() {
                if self.file.is_none() {
                    self.file = Some(std::mem::replace(&mut self.out, OutFile::mem()));
                }
                // must account for segment, EXIF and TIFF headers
                fixup.add_start(18);
            }
        }
        // write as multi-segment
        match write_multi_segment(&self.out, 0xe1, EXIF_HEADER, data, Split::Exif) {
            0 => self.err = true,
            // (punt on this because updating the pointers would be a real pain)
            2.. if self.file.is_some() => {
                et.error("Can't write multi-segment EXIF with external pointers");
            }
            _ => {}
        }
    }

    /// Write XMP data, and the extended XMP that didn't fit into the segment (which the XMP
    /// writer added to `dir`).
    ///
    /// @perl Image::ExifTool::WriteMultiXMP
    fn write_xmp(&mut self, et: &mut ExifTool, data: &[u8], dir: &DirInfo) {
        // write main XMP segment
        let size = data.len() + XMP_HEADER.len();
        if size > MAX_XMP_LEN {
            et.error_minor(format!("XMP block too large for JPEG segment! ({size} bytes)"), true);
            return;
        }
        self.write_segment(0xe1, &[XMP_HEADER, data]);
        // write extended XMP segment(s) if necessary
        let Some(guid) = dir.get("ExtendedGUID").defined() else { return };
        let guid = guid.to_pstr();
        let extended = dir.get("ExtendedXMP").data();
        let total = (extended.len() as u32).to_be_bytes();
        // (maximum size without 75-byte header = signature(35) + guid(32) + size(4) + offset(4))
        const MAX_LEN: usize = MAX_XMP_LEN - 75;
        for (i, part) in extended.chunks(MAX_LEN).enumerate() {
            et.vprint(0, format!("Writing extended XMP segment ({} bytes)\n", part.len()));
            let offset = ((i * MAX_LEN) as u32).to_be_bytes();
            self.write_segment(0xe1, &[EXTENDED_XMP_HEADER, &guid, &total, &offset, part]);
        }
    }
}

/// Marker and length word of a segment.
fn segment_header(marker: u8, len: usize) -> [u8; 4] {
    let [high, low] = ((len + 2) as u16).to_be_bytes();
    [0xff, marker, high, low]
}

/// Does a segment with this marker have a length word? (Everything except the stand-alone
/// markers NULL, TEM and RST0-RST7. SOF segments are read separately.)
fn has_length(marker: u8) -> bool {
    !matches!(marker, 0x00 | 0x01 | 0xd0..=0xd7)
}

/// `$$delGroup{$group} and $$delGroup{$group} != 2`: is a group deleted without adding anything
/// afterwards?
fn deletes_only(et: &ExifTool, group: &str) -> bool {
    et.w.del_group.get(group.as_bytes()).is_some_and(|n| *n != 0 && *n != 2)
}

/// Length of the junk (up to 4 bytes) in front of the header of EXIF data, which may have the
/// wrong case.
fn exif_junk(data: &[u8]) -> Option<usize> {
    (0..=4).rev().find(|&n| {
        data.get(n..n + 6).is_some_and(|d| d[..4].eq_ignore_ascii_case(b"Exif") && d[4] == 0)
    })
}

/// Does this look like the header of a TIFF file?
fn is_tiff_header(data: &[u8]) -> bool {
    data.starts_with(b"MM\0\x2a") || data.starts_with(b"II\x2a\0")
}

/// CIFF data in an APP0 segment.
fn is_ciff(data: &[u8]) -> bool {
    (data.starts_with(b"II") || data.starts_with(b"MM")) && data.get(6..14).is_some_and(|d| d == b"HEAPJPGM")
}

/// Name of the directory in an APP segment. (It is only necessary to recognize segments that
/// we can create, or delete as a group.)
fn directory_name(marker: u8, data: &[u8], previous: Option<&PStr>) -> Option<&'static str> {
    let is = |header: &[u8]| data.starts_with(header);
    match marker {
        0xe0 if is_ciff(data) => Some("CIFF"),
        0xe0 if is(b"JFXX\0\x10") => Some("JFXX"),
        0xe0 if is(b"JFIF\0") => Some("JFIF"),
        0xe1 if has_header(data, XMP_HEADER) || has_header(data, EXTENDED_XMP_HEADER) => Some("XMP"),
        0xe1 => {
            let junk = exif_junk(data).filter(|n| data.len() > n + 6)?;
            // support multi-segment EXIF
            let continued = previous.is_some_and(|p| p == "IFD0" || p == "ExtendedEXIF");
            Some(if continued && junk == 0 && !is_tiff_header(&data[6..]) { "ExtendedEXIF" } else { "IFD0" })
        }
        0xe2 if is(ICC_HEADER) => Some("ICC_Profile"),
        0xe2 if is(b"FPXR\0") => Some("FlashPix"),
        0xe2 if is(b"MPF\0") => Some("MPF"),
        0xe3 if [&b"Meta\0\0"[..], b"META\0\0", b"Exif\0\0"].into_iter().any(is) => Some("Meta"),
        0xe5 if is(b"RMETA\0") => Some("RMETA"),
        0xea if is(b"AROT\0\0") => Some("AROT"),
        0xeb if is(b"JP") => Some("JUMBF"),
        0xec if is(b"Ducky") => Some("Ducky"),
        0xed if has_header(data, PHOTOSHOP_HEADER) => Some("Photoshop"),
        0xee if is(b"Adobe") => Some("Adobe"),
        _ => None,
    }
}

/// What to consider when data is split into several segments.
#[derive(Clone, Copy, PartialEq)]
pub enum Split {
    Plain,
    /// A new segment must not start with the header of a TIFF file.
    Exif,
    /// Each segment contains the number of the chunk and the number of chunks.
    Icc,
}

/// `WriteMultiSegment($outfile, $marker, $header, $dataPt, $type)`: write data as one or more
/// segments, each with the same header. A single empty segment is written if there is no
/// data. Returns the number of segments, or 0 if there was an error.
///
/// @perl Image::ExifTool::WriteMultiSegment
pub fn write_multi_segment(out: &OutFile, marker: u8, header: &[u8], data: &[u8], split: Split) -> usize {
    let mut max_len = MAX_SEGMENT_LEN - header.len();
    if split == Split::Icc {
        max_len -= 2; // leave room for segment counters
    }
    let total = data.len().div_ceil(max_len); // number of segments to write
    let mut count = 0;
    let mut pos = 0;
    // write data, splitting into multiple segments if necessary
    // (each segment gets its own header)
    loop {
        count += 1;
        let mut size = data.len() - pos;
        if size > max_len {
            size = max_len;
            // avoid starting an Extended EXIF segment with a valid TIFF header
            // (because we would interpret that as a separate EXIF segment)
            if split == Split::Exif && is_tiff_header(&data[pos + max_len..]) {
                size -= 1;
            }
        }
        let numbers = [count as u8, total as u8];
        let numbers = if split == Split::Icc { &numbers[..] } else { &[] };
        // write the new segment with appropriate header
        let start = segment_header(marker, header.len() + numbers.len() + size);
        if ![&start[..], header, numbers, &data[pos..pos + size]].iter().all(|p| out.write(p)) {
            return 0;
        }
        pos += size;
        if pos >= data.len() {
            return count;
        }
    }
}

crate::subs! { "Image::ExifTool" =>
    // (the writer of HEIC files calls this instead of the one for TIFF data)
    Write WriteJPEG = |et, dir, _| Some(et.write_jpeg(dir).to_string().into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use md5::{Digest, Md5};

    /// Results of WriteMultiSegment in Perl: number and sizes of the segments, and the MD5 of all.
    #[test]
    fn large_segments() {
        let tests: &[(usize, &str, Split, Option<usize>, &[usize], &str)] = &[
            (0, "", Split::Plain, None, &[2], "ec645189e5a110ce4a0794a940975e4b"),
            (5, "abc", Split::Plain, None, &[10], "f339e99cf2b040aa123bb44c6b32c968"),
            (65533, "", Split::Plain, None, &[65535], "9e30c64bd5baab614fb8e577117dadc2"),
            (65534, "", Split::Plain, None, &[65535, 3], "f31d9e067345cd3a19f7cf8ea25eec22"),
            (65533, "Exif12", Split::Exif, None, &[65535, 14], "36493dd26ea054112c6759e12acb7f29"),
            (65527, "Exif12", Split::Exif, None, &[65535], "54b949ee5b294bd6b374d74351d0731d"),
            // (the second segment must not start with a TIFF header)
            (200000, "Exif12", Split::Exif, Some(65527), &[65534, 65535, 65535, 3428], "f23eb06dc6fc21ecc52696f2ce7bc008"),
            (65531, "Exif12", Split::Exif, Some(65527), &[65534, 13], "a96c0d557b1ff80d5ec9f2bfb7e8bf6d"),
            (65530, "Exif12", Split::Exif, Some(65526), &[65535, 11], "e876b390f8a7d95ca77650b091b9005c"),
            (200000, "ICC_PROFILE1", Split::Icc, None, &[65535, 65535, 65535, 3459], "db55d38a125dcc759eb906166362fd24"),
            (0, "ICC_PROFILE1", Split::Icc, None, &[16], "696f515795f1513bff35213f72aa1133"),
        ];
        for (len, header, split, tiff, sizes, md5) in tests {
            let mut data: Vec<u8> = (0..*len).map(|i| (i * 7 % 251) as u8).collect();
            if let Some(i) = tiff {
                data[*i..i + 4].copy_from_slice(b"MM\0\x2a");
            }
            let out = OutFile::mem();
            assert_eq!(write_multi_segment(&out, 0xe1, header.as_bytes(), &data, *split), sizes.len());
            let out = out.take();
            let mut pos = 0;
            for size in *sizes {
                assert_eq!(u16::from_be_bytes([out[pos + 2], out[pos + 3]]) as usize, *size, "{len} {header}");
                pos += size + 2;
            }
            let hash: String = Md5::digest(&out).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hash, *md5, "{len} {header}");
        }
    }

    #[test]
    fn exif_headers() {
        assert_eq!(exif_junk(b"Exif\0\0MM"), Some(0));
        assert_eq!(exif_junk(b"xyzEXIF\0\x01"), Some(3));
        assert_eq!(exif_junk(b"12345Exif\0\0"), None);
        assert_eq!(exif_junk(b"Exif\0"), None);
        let exif = b"Exif\0\0more data";
        assert_eq!(directory_name(0xe1, exif, None), Some("IFD0"));
        assert_eq!(directory_name(0xe1, exif, Some(&"IFD0".into())), Some("ExtendedEXIF"));
        assert_eq!(directory_name(0xe1, b"Exif\0\0II\x2a\0", Some(&"IFD0".into())), Some("IFD0"));
        assert_eq!(directory_name(0xe1, b"Exif\0\0", None), None);
    }
}
