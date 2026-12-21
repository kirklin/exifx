// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `SigmaRaw.pm`: Sigma and Foveon raw (X3F) files.

use crate::engine::binary::{le16, le32, set_byte_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, make_description, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::num::warn_undef_var;
use crate::perl::{PStr, Sv};
use crate::write::writer::copy_block;
use crate::{pcat, rx};

/// Header of an image section with a JPEG preview (version 2.0, type 2, format 18)
const JPEG_SECTION: &[u8] = b"SECi\0\0\x02\0\x02\0\0\0\x12\0\0\0";

/// Start of a JPEG image with an EXIF segment
const EXIF_JPEG: &[u8] = b"\xff\xd8\xff\xe1";

/// Extract a null-terminated unicode string from a list of UTF-16 characters.
///
/// @perl Image::ExifTool::SigmaRaw::ExtractUnicodeString
fn extract_unicode_string(et: &mut ExifTool, chars: &[u8], pos: i64) -> PStr {
    let chars = chars.get(pos as usize * 2..).unwrap_or_default();
    let text: Vec<u8> = chars.as_chunks::<2>().0.iter().take_while(|c| **c != [0, 0]).flatten().copied().collect();
    et.decode_order(&text.into(), "UTF16", Order::Little)
}

/// Process an X3F header.
///
/// @perl Image::ExifTool::SigmaRaw::ProcessX3FHeader
fn process_x3f_header(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let header_len = dir.len();

    // process the static header structure first
    et.process_binary_data(dir, tags);

    // process extended data if available
    if dir.dir_len.is_none() {
        // (version 2.0 has none, and no length is set for it)
        warn_undef_var("$hdrLen", "subtraction (-)");
    }
    if data.len() as i64 - header_len >= 160 {
        if et.verbose() > 0 {
            et.verbose_dir("X3F HeaderExt", Some(32), None);
            et.verbose_dump(&data, DumpOpts { start: header_len, ..DumpOpts::default() });
        }
        let tags = table("SigmaRaw::HeaderExt");
        let mut unused = 0;
        for (i, id) in (0..).zip(data.substr(header_len, 32).iter().copied()) {
            if id == 0 {
                unused += 1;
                continue;
            }
            let p = Parms { index: Some(i), ..Parms::at(&data, header_len + 32 + i * 4, 4) };
            et.handle_tag_with(tags, i64::from(id), Sv::Undef, p);
        }
        et.vprint(0, format!("{}({unused} entries unused)\n", et.indent));
    }
    1
}

/// Process X3F properties: pairs of names and values.
///
/// @perl Image::ExifTool::SigmaRaw::ProcessX3FProperties
fn process_x3f_properties(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let size = data.len() as i64;
    if size < 24 || !data.starts_with(b"SECp") {
        et.warn("Bad properties header");
        return 0;
    }
    let (entries, format, len) = (le32(&data, 8), le32(&data, 12), le32(&data, 20));
    if size < 24 + 8 * entries + len {
        et.warn("Truncated Property directory");
        return 0;
    }
    if et.verbose() > 0 {
        et.verbose_dir("Properties", Some(entries), None);
    }
    if format != 0 {
        et.warn(format!("Unsupported character format {format}"));
        return 0;
    }
    let char_pos = 24 + 8 * entries;
    let chars = data.substr(char_pos, len * 2);
    let count = chars.len() as i64 / 2;
    for index in 0..entries {
        let (name_pos, val_pos) = (le32(&data, 24 + index * 8), le32(&data, 28 + index * 8));
        if name_pos >= count || val_pos >= count {
            et.warn("Bad Property pointer");
            return 0;
        }
        let id = extract_unicode_string(et, &chars, name_pos);
        let val = extract_unicode_string(et, &chars, val_pos);
        if !tags.contains(&id) && et.unknown() != 0 && rx!(r"^\w+$").is_match(&id) {
            let tag = TagInfo::new(format!("SigmaRaw_{id}"));
            tag.set_description(make_description(b"SigmaRaw", Some(&id)));
            tag.set("Unknown", 1);
            tag.set("Writable", 0); // can't write unknown tags
            // add tag information to table
            add_tag_to_table(tags, &id, tag, false);
        }
        let size = 2 * (val.len() as i64 + 1);
        let p = Parms { index: Some(index), ..Parms::at(&data, char_pos + 2 * val_pos, size) };
        et.handle_tag_with(tags, &id, val, p);
    }
    1
}

/// Read the subsections of an X3F file. An error message is stored as `Error` in the
/// directory information.
fn process_x3f_directory(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    match read_subsections(et, dir, tags) {
        Ok(()) => 1,
        Err(e) => {
            dir.set("Error", e);
            0
        }
    }
}

/// @perl Image::ExifTool::SigmaRaw::ProcessX3FDirectory
fn read_subsections(et: &mut ExifTool, dir: &DirInfo, tags: Table) -> Result<(), String> {
    let raf = dir.raf.clone().ok_or("Truncated X3F image")?;
    if !raf.seek(dir.start(), 0) {
        return Err("Error seeking to directory start".into());
    }
    // parse the X3F directory structure
    let header = raf.read_exact(12).ok_or("Truncated X3F image")?;
    if !header.starts_with(b"SECd") {
        return Err("Bad section header".into());
    }
    let entries = le32(&header, 8);
    let verbose = et.verbose();
    if verbose > 0 {
        et.verbose_dir("X3F Subsection", Some(entries), None);
    }
    let entries = raf.read_exact(entries * 12).ok_or("Truncated X3F directory")?;
    for (index, entry) in entries.as_chunks::<12>().0.iter().enumerate() {
        let (offset, len, id) = (le32(entry, 0), le32(entry, 4), PStr::from(&entry[8..]));
        let tag = et.get_tag_info(tags, &id);
        if verbose > 0 {
            et.vprint(0, pcat![et.indent, format!("{index}) "), id, format!(" Subsection ({len} bytes):\n")]);
            if verbose > 2 {
                if !raf.seek(offset, 0) {
                    return Err("Error seeking".into());
                }
                let data = raf.read_exact(len).ok_or("Truncated image")?;
                et.verbose_dump(&data, DumpOpts::default());
            }
        }
        let Some(mut tag) = tag else { continue };
        let name = tag.name();
        if !raf.seek(offset, 0) {
            return Err(format!("Error seeking for {name}"));
        }
        if name != "PreviewImage" {
            let data = raf.read_exact(len).ok_or_else(|| format!("Error reading {name} data"))?;
            match tag.sub_dir().and_then(|s| get_tag_table(s.tag_table.as_ref()?)) {
                Some(t) => {
                    et.process_directory(&mut DirInfo { data_pt: Some(data), ..DirInfo::default() }, t);
                }
                None => {
                    et.found_tag(&tag, data);
                }
            }
            continue;
        }
        // check image header to see if this is a JPEG preview image
        let header = raf.read_exact(28).ok_or("Error reading PreviewImage header")?;
        let (offset, len) = (offset + 28, len - 28);
        // ignore all image data but JPEG compressed
        if !header.starts_with(JPEG_SECTION) {
            // do hash on non-preview data if requested
            if et.image_hash.is_some() && header[8] != 2 {
                et.image_data_hash(&raf, Some(len), Some("SigmaRaw IMAG"), false);
            }
            continue;
        }
        let data = raf.read_exact(len).ok_or("Error reading PreviewImage data")?;
        // check for EXIF segment, and extract this image as the JpgFromRaw
        if data.starts_with(EXIF_JPEG) {
            et.set("IsJpgFromRaw", 1);
            let info = et.get_tag_info(tags, &id);
            et.delete("IsJpgFromRaw");
            tag = info.unwrap_or(tag);
        }
        // extract metadata from JpgFromRaw
        if tag.name() == "JpgFromRaw" {
            let raf = Raf::from_data(data.clone());
            let mut d = DirInfo { parent: Some("X3F".into()), ..DirInfo::from_raf(&raf) };
            et.base += offset;
            et.process_jpeg(&mut d, None);
            et.base -= offset;
            set_byte_order("II");
        }
        et.found_tag(&tag, data);
    }
    Ok(())
}

// ---- writing -------------------------------------------------------------------------

/// Why an X3F file can't be written.
enum Failure {
    /// There was a write error.
    Write,
    Format(&'static str),
}

impl From<&'static str> for Failure {
    fn from(msg: &'static str) -> Failure {
        Failure::Format(msg)
    }
}

/// Write data and report an error.
fn put(out: &OutFile, data: impl AsRef<[u8]>) -> Result<(), Failure> {
    if out.write(data.as_ref()) { Ok(()) } else { Err(Failure::Write) }
}

/// Write an X3F file with a directory at `start`. The metadata is written to the embedded
/// JpgFromRaw image.
///
/// @perl Image::ExifTool::SigmaRaw::WriteX3F
fn write_x3f(et: &mut ExifTool, raf: &Raf, out: &OutFile, start: i64) -> Result<(), Failure> {
    if !raf.seek(start, 0) {
        return Err("Error seeking to directory start".into());
    }
    // read the X3F directory header (will be copied directly to output)
    let header = raf.read_exact(12).ok_or("Truncated X3F image")?;
    if !header.starts_with(b"SECd") {
        return Err("Bad section header".into());
    }
    let count = le32(&header, 8);
    // do sanity check on number of entries in directory
    if !(3..20).contains(&count) {
        return Err("Invalid X3F directory count".into());
    }
    // read the directory entries
    let mut dir = raf.read_exact(count * 12).ok_or("Truncated X3F directory")?.into_vec();
    // position of the first data subsection
    let mut out_pos = (0..count).map(|i| le32(&dir, i * 12)).min().unwrap_or(0);
    // copy the file header up to the start of the first data subsection
    let start = if raf.seek(0, 0) { raf.read_exact(out_pos) } else { None };
    put(out, start.ok_or("Error reading X3F header")?)?;
    let order = section_order(et, &dir);

    // loop through footer directory, rewriting each section
    let mut did_contain = false;
    for index in order {
        let entry = &mut dir[index * 12..][..12];
        let (offset, mut len) = (le32(entry, 0), le32(entry, 4));
        if !raf.seek(offset, 0) {
            return Err("Bad data offset".into());
        }
        if entry[8..] == *b"IMA2" && len > 28 {
            let (new_len, contains) = write_image_section(et, raf, out, len)?;
            len = new_len;
            did_contain |= contains;
        } else {
            // copy data for this subsection
            copy_block(raf, out, len).map_err(|_| "Corrupted X3F directory")?;
        }
        // pad data to an even 4-byte boundary
        // (stored length includes padding! ref Sigma engineer Yuki Miyahara)
        let pad = -len & 3;
        put(out, vec![0; pad as usize])?;
        len += pad;
        // update footer entry with new offset/size
        entry[..4].copy_from_slice(&(out_pos as u32).to_le_bytes());
        entry[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        out_pos += len;
    }
    // warn if we couldn't add metadata to this image (should only be SD9 or SD10)
    if !did_contain {
        et.warn("Can't yet write SD9 or SD10 X3F images");
    }
    // write out the directory and the directory pointer, and we are done
    put(out, [&header[..], &dir, &(out_pos as u32).to_le_bytes()].concat())
}

/// Order in which the subsections are written.
///
/// This is a bit tricky/unfortunate:  the current version of Sigma Photo Pro
/// (2022-10-18) is sensitive to the order of the data sections, and these may
/// differ from the order of their respective entries in the footer.  To patch
/// this, instead of looping through the footer sections in order, we process
/// them in the order of the offsets they contain, writing their referenced data
/// sequentially as we go.  This preserves both the order of the data sections
/// and the order of the footer entries.  (Note that the upcoming release of
/// Sigma Photo Pro will fix this issue at their end, but this patch will remain
/// to maintain backward compatibilty with older SPP versions.)
fn section_order(et: &mut ExifTool, dir: &[u8]) -> Vec<usize> {
    let offset = |i: &usize| le32(dir, i * 12);
    let entries: Vec<usize> = (0..dir.len() / 12).collect();
    let mut order = entries.clone();
    order.sort_by_key(offset);
    if order.windows(2).any(|w| offset(&w[0]) == offset(&w[1])) {
        // (this could perhaps happen if any of the sections is ever zero-length)
        et.error_minor("Double-referenced data in footer directory!", true);
        return entries;
    }
    order
}

/// Write a section with an image, which has a header of 28 bytes. Returns its new length and
/// whether this is the full-sized JpgFromRaw, which contains the metadata.
fn write_image_section(et: &mut ExifTool, raf: &Raf, out: &OutFile, len: i64) -> Result<(i64, bool), Failure> {
    // check subsection header to see if this is a JPEG preview image
    let header = raf.read_exact(28).ok_or("Error reading PreviewImage header")?;
    put(out, &header)?;
    let len = len - 28;
    if !header.starts_with(JPEG_SECTION) {
        // copy original image data
        copy_block(raf, out, len).map_err(|_| "Corrupted X3F image")?;
        return Ok((len + 28, false));
    }
    let data = raf.read_exact(len).ok_or("Error reading JpgFromRaw")?;
    if !data.starts_with(EXIF_JPEG) {
        put(out, &data)?; // (this preview doesn't contain EXIF)
        return Ok((len + 28, false));
    }
    // use same write directories as JPEG
    et.init_write_dirs("JPEG", None, None);
    // make sure we don't add APP0 JFIF because it would mess up our preview identification
    for name in ["APP0", "JFIF"] {
        et.w.add_dirs.shift_remove(name.as_bytes());
    }
    // rewrite the embedded JPEG in memory
    let new = OutFile::mem();
    let mut d = DirInfo {
        parent: Some("X3F".into()),
        out_file: Some(new.clone()),
        ..DirInfo::from_raf(&Raf::from_data(data.clone()))
    };
    let set_file_type = |et: &mut ExifTool, file_type: &str| {
        et.file_type = file_type.into();
        if let Some(p) = et.path.first_mut() {
            *p = file_type.into();
        }
    };
    set_file_type(et, "JPEG");
    let success = et.write_jpeg(&mut d);
    set_file_type(et, "X3F");
    set_byte_order("II");
    let new = new.take();
    if success == 0 || new.is_empty() {
        return Err("Error writing X3F JpgFromRaw".into());
    }
    if success < 0 {
        return Err(Failure::Write);
    }
    // (this shouldn't happen unless someone tries to delete the EXIF...)
    if !new.starts_with(EXIF_JPEG) {
        return Err("EXIF segment must come first in X3F JpgFromRaw".into());
    }
    // write new data if anything changed, otherwise copy old image
    let data = if et.w.changed != 0 {
        // trim off any extra null bytes (since section length includes padding -- silly Sigma)
        new.trim_nulls()
    } else {
        data
    };
    put(out, &data)?;
    Ok((data.len() as i64 + 28, true))
}

/// Read or write a Sigma raw (X3F) image. Returns 0 if this isn't a valid X3F image, or -1
/// if there was a write error.
///
/// @perl Image::ExifTool::SigmaRaw::ProcessX3F
pub fn process_x3f(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let out = dir.out_file.clone();
    let report = |et: &mut ExifTool, msg: String, minor: bool| match (&out, minor) {
        (Some(_), _) => et.error_minor(msg, minor),
        (None, _) => et.warn_minor(msg, minor.into()),
    };
    let Some(mut header) = raf.read_exact(40).filter(|h| h.starts_with(b"FOVb")) else { return 0 };
    set_byte_order("II");
    et.set_file_type();

    // check version number
    let ver = format!("{}.{}", le16(&header, 6), le16(&header, 4));
    let version = Sv::from(&ver[..]).to_num();
    if version > 5.0 {
        report(et, format!("Untested X3F version ({ver}). Please submit sample for testing"), true);
    }
    // read version 2.1/2.2/2.3 extended header
    let mut header_len = None;
    if version > 2.0 {
        let (len, extra) = if version >= 4.0 {
            (0x300, 0)
        } else {
            // SceneCaptureType string added in 2.3 (extended header is 160 bytes)
            (if version > 2.2 { 104 } else { 72 }, 160)
        };
        let Some(more) = raf.read_exact(len - 40 + extra) else {
            report(et, "Error reading X3F header".into(), false);
            return 1;
        };
        header = [&header[..], &more].concat().into();
        header_len = Some(len);
    }
    // process header information
    let tags = table("SigmaRaw::Main");
    if out.is_none() {
        let id = if version < 4.0 { "Header" } else { "Header4" };
        let p = Parms { data_pt: Some(header.clone()), size: header_len, ..Parms::default() };
        et.handle_tag_with(tags, id, &header, p);
    }
    // read the directory pointer
    if !raf.seek(-4, 2) {
        report(et, "Seek error".into(), false);
        return 1;
    }
    let Some(pointer) = raf.read_exact(4) else {
        report(et, "Error reading X3F dir pointer".into(), false);
        return 1;
    };
    let start = le32(&pointer, 0);
    let error = if let Some(out) = &out {
        match write_x3f(et, &raf, out, start) {
            Ok(()) => None,
            Err(Failure::Write) => return -1,
            Err(Failure::Format(msg)) => Some(msg.into()),
        }
    } else {
        // process the X3F subsections
        let mut d = DirInfo { dir_start: Some(start), ..DirInfo::from_raf(&raf) };
        et.process_directory(&mut d, tags);
        d.get("Error").defined().map(|e| e.to_text())
    };
    if let Some(e) = error {
        report(et, e, false);
    }
    1
}

crate::subs! { "Image::ExifTool::SigmaRaw" =>
    Process ProcessX3FHeader = process_x3f_header;
    Process ProcessX3FProperties = process_x3f_properties;
    Process ProcessX3FDirectory = process_x3f_directory;
    Process ProcessX3F = |et, dir, _| process_x3f(et, dir);
}
