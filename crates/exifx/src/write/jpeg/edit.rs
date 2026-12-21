// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing existing segments of JPEG files.

use super::{
    deletes_only, exif_junk, is_ciff, Flow, Split, Writer, COM, EXIF_HEADER, EXTENDED_XMP_HEADER, ICC_HEADER, MAX_XMP_LEN,
    PHOTOSHOP_HEADER, XMP_HEADER,
};
use crate::engine::binary::{be32, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::jpeg::has_header;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::pcat;
use crate::perl::pstr::substr_from;
use crate::perl::{num, PStr, Sv};
use crate::rx;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// The segment being processed.
pub(super) struct Segment {
    pub marker: u8,
    /// Name of the marker.
    pub name: PStr,
    /// Contents without the length word, or `None` if there is nothing left to write.
    pub data: Option<PStr>,
    /// Position of the contents in the file.
    pub pos: i64,
    /// What the segment contains, for messages.
    pub kind: Option<&'static str>,
    pub delete: bool,
}

/// XMP data collected from several segments (`%extendedXMP`).
#[derive(Default)]
pub(super) struct XmpParts {
    main: Vec<PStr>,
    /// Extended XMP by GUID.
    extended: BTreeMap<PStr, ExtendedXmp>,
    error: Option<&'static str>,
}

#[derive(Default)]
struct ExtendedXmp {
    /// Size of all parts according to the headers.
    size: i64,
    /// Parts by their offset.
    parts: FxHashMap<i64, PStr>,
}

impl ExtendedXmp {
    /// The parts from the start as far as there are no gaps.
    fn in_order(&self) -> impl Iterator<Item = (i64, &PStr)> {
        let mut next = 0;
        std::iter::from_fn(move || {
            let part = self.parts.get(&next)?;
            let offset = next;
            next += part.len() as i64;
            Some((offset, part))
        })
        // (a part without data would be repeated forever)
        .take(self.parts.len())
    }
}

/// Chunks of an ICC profile.
#[derive(Default)]
pub(super) struct IccChunks {
    chunks: BTreeMap<u8, Vec<u8>>,
    /// Number of chunks found, or `None` if no profile is being read.
    pub count: Option<i64>,
    /// Number of chunks there should be.
    total: Option<i64>,
}

impl Segment {
    pub fn new(marker: u8, name: PStr, data: PStr, pos: i64) -> Segment {
        Segment { marker, name, data: Some(data), pos, kind: None, delete: false }
    }

    fn data(&self) -> PStr {
        self.data.clone().unwrap_or_default()
    }

    /// Location of the directory in this segment, which starts after a header.
    fn directory(&self, start: usize) -> DirInfo {
        let data = self.data();
        let (start, len) = (start as i64, data.len() as i64);
        DirInfo {
            data_pt: Some(data),
            data_pos: Some(self.pos),
            data_len: Some(len),
            dir_start: Some(start),
            dir_len: Some(len - start),
            parent: Some(self.name.clone()),
            ..DirInfo::default()
        }
    }

    /// Delete the segment if its group is deleted.
    fn delete_with(&mut self, et: &ExifTool, group: &str) -> bool {
        self.delete |= et.w.deletes(group);
        self.delete
    }
}

/// `$$editDirs{$dir}`: is there a new value for a directory in this segment?
fn edits(et: &ExifTool, dir: &str) -> bool {
    et.w.edits_dir(dir)
}

impl Writer {
    /// Find out what a segment contains, and change it. Returns how to continue, or `None` if
    /// the segment must be written or deleted now.
    pub(super) fn edit_segment(&mut self, et: &mut ExifTool, seg: &mut Segment) -> Option<Flow> {
        let data = seg.data();
        let is = |header: &[u8]| data.starts_with(header);
        match seg.marker {
            // APP0 (JFIF, CIFF)
            0xe0 if is(b"JFIF\0") => self.edit_jfif(et, seg),
            0xe0 if is(b"JFXX\0\x10") => simple(et, seg, "JFXX", "JFIF"),
            0xe0 if is_ciff(&data) => self.edit_ciff(et, seg),
            // APP1 (EXIF, XMP)
            0xe1 => {
                if let Some(junk) = exif_junk(&data) {
                    return self.edit_exif(et, seg, junk);
                }
                if has_header(&data, XMP_HEADER) || has_header(&data, EXTENDED_XMP_HEADER) {
                    return self.edit_xmp(et, seg);
                }
                if is(b"http") || data.windows(6).any(|w| w == b"<exif:") {
                    et.warn_minor("Ignored APP1 XMP segment with non-standard header", 1);
                }
            }
            // APP2 (ICC Profile, FPXR, MPF)
            0xe2 if is(ICC_HEADER) && data.len() >= 14 => return self.edit_icc_profile(et, seg),
            0xe2 if is(b"FPXR\0") => simple(et, seg, "FPXR", "FlashPix"),
            0xe2 if is(b"MPF\0") => simple(et, seg, "MPF", "MPF"),
            // APP3 (Kodak Meta)
            0xe3 if is(b"Meta\0\0") || is(b"META\0\0") || is(b"Exif\0\0") => return self.edit_meta(et, seg),
            // APP5 (Ricoh RMETA)
            0xe5 if is(b"RMETA\0") => simple(et, seg, "Ricoh RMETA", "RMETA"),
            // APP8/9 (SEAL)
            0xe8 | 0xe9 if is(b"SEAL\0") => simple(et, seg, "SEAL", "SEAL"),
            // APP10 (AROT)
            0xea if is(b"AROT\0\0") => simple(et, seg, "AROT", "AROT"),
            // APP11 (JUMBF)
            0xeb if is(b"JP") => simple(et, seg, "JUMBF", "JUMBF"),
            // APP12 (Ducky)
            0xec if is(b"Ducky") => self.edit_ducky(et, seg),
            // APP13 (Photoshop)
            0xed if has_header(&data, PHOTOSHOP_HEADER) => return self.edit_photoshop(et, seg),
            // APP14 (Adobe)
            0xee if is(b"Adobe") => {
                seg.kind = Some("Adobe");
                // delete it and replace it later if editing
                if et.w.deletes("Adobe") || edits(et, "Adobe") {
                    seg.delete = true;
                    self.done.remove(&b"Adobe"[..]); // so we can add it back again
                }
            }
            COM => self.edit_comment(et, seg),
            _ => {}
        }
        None
    }

    fn edit_jfif(&mut self, et: &mut ExifTool, seg: &mut Segment) {
        seg.kind = Some("JFIF");
        if seg.delete_with(et, "JFIF") || !edits(et, "JFIF") {
            return;
        }
        set_order(Order::Big);
        // (directory starts after identifier)
        let new = et.write_directory(&mut seg.directory(5), table("JFIF::Main"));
        if let Some(new) = new.filter(|d| !d.is_empty()) {
            seg.data = Some([b"JFIF\0", &new[..]].concat().into());
        }
    }

    fn edit_ciff(&mut self, et: &mut ExifTool, seg: &mut Segment) {
        seg.kind = Some("CIFF");
        if seg.delete_with(et, "CIFF") || !edits(et, "CIFF") {
            return;
        }
        let out = OutFile::mem();
        let mut dir = DirInfo::from_raf(&Raf::from_data(seg.data()));
        dir.out_file = Some(out.clone());
        if et.call_process_sub("Image::ExifTool::CanonRaw::WriteCRW", &mut dir) > 0 {
            let new = out.take();
            seg.delete = new.is_empty(); // delete this segment
            seg.data = Some(new).filter(|d| !d.is_empty());
        }
    }

    /// Is the next segment part of this directory? (The EXIF of an image of a Xiaomi phone is the only
    /// segment.)
    fn next_is(&self, name: &str) -> bool {
        if self.dirs.is_empty() {
            num::warn_undef_var("$dirOrder[0]", "string eq");
        }
        self.dirs.front().is_some_and(|d| d == name)
    }

    fn edit_exif(&mut self, et: &mut ExifTool, seg: &mut Segment, junk: usize) -> Option<Flow> {
        let header_len = EXIF_HEADER.len() + junk;
        if junk > 0 {
            et.error_minor("Unknown garbage at start of EXIF segment", true);
        } else if !seg.data().starts_with(b"Exif\0") {
            et.error_minor("Incorrect EXIF segment identifier", true);
        }
        seg.kind = Some("EXIF");
        if !edits(et, "IFD0") {
            return None;
        }
        // add this data to the combined data if it exists
        let combined = self.combined.is_some();
        if let Some(all) = &mut self.combined {
            all.extend_from_slice(substr_from(&seg.data(), header_len as i64));
            seg.pos = self.first_pos;
        }
        // peek ahead to see if the next segment is extended EXIF
        if self.next_is("ExtendedEXIF") {
            // initialize combined data if necessary
            if !combined {
                self.combined = seg.data.take().map(PStr::into_vec);
                self.first_pos = seg.pos;
                et.warn_minor("File contains multi-segment EXIF", 1);
            }
            return Some(Flow::Next); // get the next segment to combine
        }
        if self.written("IFD0") != 0 {
            et.warn("Multiple APP1 EXIF records");
        }
        self.set_written("IFD0");
        // check del groups now so we can change byte order in one step
        if et.w.deletes("IFD0") || et.w.deletes("EXIF") {
            self.done.remove(&b"IFD0"[..]); // so we will create a new one
            seg.delete = true;
            return None;
        }
        if let Some(all) = &self.combined {
            seg.data = Some(all.into());
        }
        // rewrite EXIF as if this were a TIFF file in memory
        let start = header_len as i64;
        let mut dir = DirInfo {
            data_pt: seg.data.clone(),
            data_pos: Some(-start), // (remember: relative to Base!)
            dir_start: Some(start),
            base: Some(seg.pos + start),
            parent: Some(seg.name.clone()),
            dir_name: Some("IFD0".into()),
            ..DirInfo::default()
        };
        let write = find_code("Image::ExifTool::WriteTIFF");
        match et.write_directory_with(&mut dir, table("Exif::Main"), Some(&write)) {
            Some(new) => {
                self.combined = None;
                seg.data = Some(new);
            }
            None if !et.options.ignore_minor_errors.truthy() => return Some(Flow::Done),
            None => {}
        }
        let data = seg.data();
        // delete segment if IFD contains no entries
        if data.is_empty() {
            seg.delete = true;
            return None;
        }
        self.write_exif(et, &data, "Writing");
        self.combined = None;
        Some(Flow::Next)
    }

    fn edit_meta(&mut self, et: &mut ExifTool, seg: &mut Segment) -> Option<Flow> {
        seg.kind = Some("Kodak Meta");
        if seg.delete_with(et, "Meta") {
            return None;
        }
        if self.written("Meta") != 0 {
            et.warn("Multiple APP3 Meta segments");
        }
        self.set_written("Meta");
        if !edits(et, "Meta") {
            return None;
        }
        // rewrite Meta IFD as if this were a TIFF file in memory
        let data = seg.data();
        let mut dir = DirInfo {
            data_pt: Some(data.clone()),
            data_pos: Some(-6), // (remember: relative to Base!)
            dir_start: Some(6),
            base: Some(seg.pos + 6),
            parent: Some(seg.name.clone()),
            dir_name: Some("Meta".into()),
            ..DirInfo::default()
        };
        let write = find_code("Image::ExifTool::WriteTIFF");
        match et.write_directory_with(&mut dir, table("Kodak::Meta"), Some(&write)) {
            // update segment with new data
            Some(new) => seg.data = Some([&data[..6], &new[..]].concat().into()),
            None if !et.options.ignore_minor_errors.truthy() => return Some(Flow::Done),
            None => {}
        }
        // delete segment if IFD contains no entries
        seg.delete = seg.data().len() <= 6;
        None
    }

    fn edit_ducky(&mut self, et: &mut ExifTool, seg: &mut Segment) {
        seg.kind = Some("Ducky");
        if seg.delete_with(et, "Ducky") {
            return;
        }
        if self.written("Ducky") != 0 {
            et.warn("Multiple APP12 Ducky segments");
        }
        self.set_written("Ducky");
        if !edits(et, "Ducky") {
            return;
        }
        // (directory starts after identifier)
        if let Some(new) = et.write_directory(&mut seg.directory(5), table("APP12::Ducky")) {
            // add header to new segment unless empty
            seg.data = Some(if new.is_empty() { new } else { [b"Ducky", &new[..]].concat().into() });
        }
        seg.delete = seg.data().is_empty();
    }

    fn edit_photoshop(&mut self, et: &mut ExifTool, seg: &mut Segment) -> Option<Flow> {
        seg.kind = Some("Photoshop");
        // add this data to the combined data if it exists
        let combined = self.combined.is_some();
        if let Some(all) = &mut self.combined {
            all.extend_from_slice(substr_from(&seg.data(), PHOTOSHOP_HEADER.len() as i64));
        }
        // peek ahead to see if the next segment is photoshop data too
        if self.next_is("Photoshop") {
            // initialize combined data if necessary
            if !combined {
                self.combined = seg.data.take().map(PStr::into_vec);
            }
            return Some(Flow::Next); // get the next segment to combine
        }
        if let Some(all) = &self.combined {
            seg.data = Some(all.into());
        }
        if self.written("Photoshop") != 0 {
            et.warn("Multiple Photoshop records");
            // only rewrite the first Photoshop segment when deleting this group
            // (to remove multiples when deleting and adding back in one step)
            if seg.delete_with(et, "Photoshop") {
                return None;
            }
        }
        self.set_written("Photoshop");
        // process APP13 Photoshop record
        // (directory starts after identifier)
        if let Some(new) = et.write_directory(&mut seg.directory(14), table("Photoshop::Main")) {
            self.combined = None;
            seg.data = Some(new);
        }
        let data = seg.data();
        if data.is_empty() {
            seg.delete = true;
            return None;
        }
        self.write_split(seg.marker, PHOTOSHOP_HEADER, &data, Split::Plain);
        self.combined = None;
        Some(Flow::Next)
    }

    fn edit_comment(&mut self, et: &mut ExifTool, seg: &mut Segment) {
        let mut new = None;
        if self.written("COM") == 0 {
            self.set_written("COM");
            if !deletes_only(et, "File") {
                let nv = table("Extra").info("Comment").and_then(|t| et.get_new_value_hash(&t, None));
                // allow for stupid software that adds NULL terminator
                let val = Sv::Str(trim_nulls(&seg.data()));
                let overwrite = nv.as_ref().is_some_and(|nv| et.is_overwriting(nv, Some(&val)) != 0);
                if !overwrite && !et.w.deletes("File") {
                    et.w.edit_dirs.shift_remove(&b"COM"[..]); // we aren't editing COM after all
                    return;
                }
                new = nv.and_then(|nv| et.get_new_value(&nv));
            }
        }
        et.verbose_value("- Comment", &Sv::Str(seg.data()), "");
        match new {
            Some(comment) => {
                // write out the comments
                et.verbose_value("+ Comment", &comment, "");
                self.write_split(COM, b"", &comment.data(), Split::Plain);
            }
            None => et.vprint(0, "  Deleting COM segment\n"),
        }
        et.w.changed += 1;
        seg.data = None; // don't write existing comment
    }

    // ---- ICC profiles -----------------------------------------------------------------

    fn edit_icc_profile(&mut self, et: &mut ExifTool, seg: &mut Segment) -> Option<Flow> {
        seg.kind = Some("ICC_Profile");
        if seg.delete_with(et, "ICC_Profile") {
            return None;
        }
        // must concatenate blocks of profile
        let data = seg.data();
        let (number, total) = (data[12], data[13] as i64);
        match self.icc.total {
            // abort parsing ICC_Profile if the total chunk count is inconsistent
            Some(n) if n != total && self.icc.count.is_some() => {
                // an error because the accumulated profile data will be lost
                et.error_minor("Inconsistent ICC_Profile chunk count", true);
                self.icc.count = None; // abort ICC_Profile parsing
                et.w.changed += 1; // we are deleting the bad chunks before this one
                return None;
            }
            Some(_) => {}
            None => {
                self.icc.count = Some(0);
                self.icc.total = Some(total);
                if total == 0 {
                    et.warn("ICC_Profile chunk count is zero");
                }
            }
        }
        let Some(count) = self.icc.count else {
            et.warn("Invalid or extraneous ICC_Profile chunk(s)");
            return None; // (preserve this extra profile)
        };
        // save this chunk
        if self.icc.chunks.contains_key(&number) {
            et.warn(format!("Duplicate ICC_Profile chunk number {number}"));
        }
        self.icc.chunks.entry(number).or_default().extend_from_slice(&data[14..]);
        // continue accumulating chunks unless we have all of them
        self.icc.count = Some(count + 1);
        if count + 1 < self.icc.total.unwrap_or(0) {
            return Some(Flow::Next);
        }
        self.icc.count = None; // prevent reprocessing
        self.set_written("ICC_Profile");
        // combine the ICC_Profile chunks
        let profile: Vec<u8> = std::mem::take(&mut self.icc.chunks).into_values().flatten().collect();
        seg.data = Some(profile.into());
        seg.pos += 14;
        if let Some(new) = et.write_directory(&mut seg.directory(0), table("ICC_Profile::Main")) {
            seg.data = Some(new);
        }
        let data = seg.data();
        if data.is_empty() {
            seg.delete = true;
            return None;
        }
        self.write_split(seg.marker, ICC_HEADER, &data, Split::Icc);
        Some(Flow::Next)
    }

    // ---- XMP --------------------------------------------------------------------------

    fn edit_xmp(&mut self, et: &mut ExifTool, seg: &mut Segment) -> Option<Flow> {
        seg.kind = Some("XMP");
        if seg.delete_with(et, "XMP") {
            return None;
        }
        *self.done.entry("XMP".into()).or_default() += 1;
        if !edits(et, "XMP") {
            return None;
        }
        let remaining = self.counts.get(&b"XMP"[..]).copied().unwrap_or(0);
        if self.written("XMP") + remaining > 1 {
            // must assemble all XMP segments before writing
            self.save_xmp(&seg.data());
            // continue processing only if we have read all the segments
            if remaining != 0 {
                return Some(Flow::Next);
            }
            seg.data = Some(self.combine_xmp(et));
        }
        let mut dir = DirInfo {
            data_pt: seg.data.clone(),
            dir_start: Some(XMP_HEADER.len() as i64),
            parent: Some(seg.name.clone()),
            ..DirInfo::default()
        };
        // limit XMP size and create extended XMP if necessary
        dir.set("MaxDataLen", (MAX_XMP_LEN - XMP_HEADER.len()) as i64);
        match et.write_directory(&mut dir, table("XMP::Main")) {
            Some(new) => {
                self.xmp = XmpParts::default();
                if !new.is_empty() {
                    // write multi-segment XMP (XMP plus extended XMP if necessary)
                    self.write_xmp(et, &new, &dir);
                    return Some(Flow::Next);
                }
                seg.data = Some(new); // delete the XMP
            }
            None => {
                et.vprint(0, "    [XMP rewritten with no changes]\n");
                if self.written("XMP") > 1 {
                    self.copy_xmp(seg.marker);
                    return Some(Flow::Next);
                }
                // continue on to re-write original single-segment XMP
            }
        }
        seg.delete = seg.data().is_empty();
        None
    }

    /// Save the XMP data of one of several segments.
    fn save_xmp(&mut self, data: &PStr) {
        if !has_header(data, EXTENDED_XMP_HEADER) {
            // save all main XMP segments (should normally be only one)
            self.xmp.main.push(data.slice(XMP_HEADER.len()..));
            return;
        }
        // save extended XMP data
        if data.len() < 75 {
            self.xmp.error = Some("Truncated data");
            return;
        }
        let number = |i: usize| be32(data, i);
        let (size, offset) = (number(67), number(71));
        let guid = data.slice(35..67);
        if !guid.iter().all(u8::is_ascii_alphanumeric) {
            // (technically, should be uppercase)
            self.xmp.error = Some("Invalid GUID");
            return;
        }
        // remember extended data for each GUID
        let error = &mut self.xmp.error;
        let part = self.xmp.extended.entry(guid).or_insert_with(|| ExtendedXmp { size, ..ExtendedXmp::default() });
        if part.size != size {
            *error = Some("Inconsistent size");
        }
        part.size = size;
        part.parts.insert(offset, data.slice(75..));
    }

    /// Reconstruct an XMP super-segment.
    fn combine_xmp(&mut self, et: &mut ExifTool) -> PStr {
        let mut all = XMP_HEADER.to_vec();
        let mut good_guid = PStr::EMPTY;
        for data in &self.xmp.main {
            // get the HasExtendedXMP GUID if it exists
            if let Some(m) = rx!(r#":HasExtendedXMP\s*(=\s*['"]|>)(\w{32})"#).captures(data) {
                // warn of subsequent XMP blocks specifying a different
                // HasExtendedXMP (have never seen this)
                let guid = m.pstr(2); // GUID for the standard extended XMP
                if good_guid.truthy() && good_guid != guid {
                    et.warn("Multiple XMP segments specifying different extended XMP GUID");
                }
                good_guid = guid;
            }
            all.extend_from_slice(data);
        }
        // GUID of the extended XMP that we want to read
        let mut read_guid = et.options.extended_xmp.to_pstr();
        if read_guid == "1" {
            read_guid = good_guid.clone();
        }
        for (guid, xmp) in &self.xmp.extended {
            let non = if *guid == good_guid { "" } else { "non-" };
            if *guid != read_guid && read_guid != "2" {
                et.warn(pcat!["Ignored ", non, "standard extended XMP (GUID ", guid, ")"]);
                continue;
            }
            if *guid != good_guid {
                et.warn(pcat!["Reading non-standard extended XMP (GUID ", guid, ")"]);
            }
            let parts: Vec<_> = xmp.in_order().take_while(|(offset, _)| *offset < xmp.size).collect();
            let end = parts.last().map_or(0, |(offset, part)| offset + part.len() as i64);
            if end == xmp.size {
                // add all XMP to super-segment
                parts.iter().for_each(|(_, part)| all.extend_from_slice(part));
            } else {
                et.error_minor(pcat!["Incomplete extended XMP (GUID ", guid, ")"], true);
            }
        }
        if let Some(error) = self.xmp.error {
            et.error_minor(format!("{error} in extended XMP"), true);
        }
        all.into()
    }

    /// Write the original XMP again, in several segments.
    fn copy_xmp(&mut self, marker: u8) {
        let xmp = std::mem::take(&mut self.xmp);
        for data in xmp.main.iter().filter(|d| !d.is_empty()) {
            self.write_segment(marker, &[XMP_HEADER, data]);
        }
        for (guid, ext) in xmp.extended.iter().filter(|(_, ext)| ext.size != 0) {
            let size = (ext.size as u32).to_be_bytes();
            for (offset, part) in ext.in_order() {
                let offset = (offset as u32).to_be_bytes();
                self.write_segment(marker, &[EXTENDED_XMP_HEADER, guid, &size, &offset, part]);
            }
        }
    }
}

/// A segment that can't be changed, only deleted as a group.
fn simple(et: &ExifTool, seg: &mut Segment, kind: &'static str, group: &str) {
    seg.kind = Some(kind);
    seg.delete_with(et, group);
}

/// `s/\0+$//`: remove nulls from the end, or before a newline at the end.
fn trim_nulls(data: &PStr) -> PStr {
    let end = |d: &[u8]| d.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let n = end(data);
    if n < data.len() {
        return data.slice(..n);
    }
    match data.strip_suffix(b"\n") {
        Some(line) if line.last() == Some(&0) => [&line[..end(line)], b"\n"].concat().into(),
        _ => data.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compared with Perl.
    #[test]
    fn nulls_after_comments() {
        for (data, expected) in [
            (&b"abc\0\0"[..], &b"abc"[..]),
            (b"abc\0\n", b"abc\n"),
            (b"a\0b\0\0\n", b"a\0b\n"),
            (b"\0\0", b""),
            (b"\n", b"\n"),
            (b"\0\n\0", b"\0\n"),
            (b"abc\n\0", b"abc\n"),
        ] {
            assert_eq!(trim_nulls(&data.into()), *expected);
        }
    }
}
