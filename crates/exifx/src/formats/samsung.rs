// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Samsung.pm`.

use super::exif::ifd::process_exif;
use crate::engine::binary::{get16u, get32u, get8u, put32, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::num::{self, numify_warn};
use crate::perl::pstr::index;
use crate::perl::regex::split_words;
use crate::perl::{die, PStr, Sv};
use crate::rx;
use crate::write::fixup::Fixup;
use std::cell::RefCell;
use std::rc::Rc;

// ---- maker notes -----------------------------------------------------------------

/// Encrypt/decrypt NX10 information: `val` is a string of integers.
///
/// 1) An encryption salt starts with '-' to reverse the encryption algorithm.
/// 2) Additional salt values are provided when a tag stores multiple arrays (in which case
///    the first value of the tag gives the array length).
///
/// @perl Image::ExifTool::Samsung::Crypt
fn crypt(et: &ExifTool, val: &Sv, tag: &TagRef, salts: &[Sv]) -> Sv {
    let key = et.get("EncryptionKey");
    if !key.truthy() {
        return Sv::Undef;
    }
    let format = Some(tag.get("Writable")).filter(Sv::truthy).unwrap_or_else(|| tag.get("Format"));
    let (min, max): (i64, i64) = match &format.to_pstr()[..] {
        b"int16u" => (0, 65535),
        b"int32u" => (0, 4294967295),
        b"int16s" => (-32768, 32767),
        b"int32s" => (-2147483648, 2147483647),
        _ => return Sv::Undef,
    };
    let mut vals: Vec<Sv> = split_words(&val.to_pstr()).into_iter().map(Sv::from).collect();
    if vals.len() <= usize::from(salts.len() > 1) {
        return val_list(&vals);
    }
    let Some(key) = key.as_list().map(|k| k.iter().map(Sv::to_int).collect::<Vec<i64>>()) else {
        return die(format!("Can't use string (\"{}\") as an ARRAY ref while \"strict refs\" in use", key.to_text()).into());
    };
    if key.is_empty() {
        return die("Illegal modulus zero".into());
    }
    let mut salts = salts.iter();
    // (skip length entry if this is an array)
    let first = usize::from(salts.len() > 1);
    let mut new_salt = Sv::from(first as i64);
    let (mut start, mut salt, mut sign) = (0, 0, 1);
    for i in first..vals.len() {
        let index = i as i64;
        if num::cmp(&index.into(), &new_salt).is_some_and(|o| o.is_eq()) {
            start = index;
            let s = salts.next().map(Sv::to_pstr).unwrap_or_default();
            sign = if s.starts_with(b"-") { -1 } else { 1 };
            salt = Sv::from(s).to_int().abs();
            if !salts.as_slice().is_empty() {
                new_salt = num::add(&new_salt, &numify_warn(&vals[0], "addition (+)"));
            }
        }
        let k = key[(salt + index - start).rem_euclid(key.len() as i64) as usize];
        let mut n = num::add(&numify_warn(&vals[i], "addition (+)"), &(sign * k).into());
        // handle integer wrap-around
        if sign > 0 && n.to_num() > max as f64 {
            n = num::sub(&n, &(max - min + 1).into());
        } else if sign < 0 && n.to_num() < min as f64 {
            n = num::add(&n, &(max - min + 1).into());
        }
        vals[i] = n;
    }
    val_list(&vals)
}

/// Values separated by spaces.
fn val_list(vals: &[Sv]) -> Sv {
    let vals: Vec<PStr> = vals.iter().map(Sv::to_pstr).collect();
    vals.join(&b' ').into()
}

/// Process Samsung MP4 INFO data.
///
/// @perl Image::ExifTool::Samsung::ProcessINFO
fn process_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    et.verbose_dir("INFO", None, Some(dir.len()));
    while pos + 8 <= end {
        let id = data.substr(pos, 4);
        let val = get32u(&data, pos + 4);
        if !tags.contains(&id) {
            let id_text = id.iter().copied().filter(|c| c.is_ascii_alphanumeric() || b"-_".contains(c));
            let name: Vec<u8> = b"Samsung_INFO_".iter().copied().chain(id_text).collect();
            add_tag_to_table(tags, &id, TagInfo::new(name), false);
        }
        et.handle_tag(tags, &id, val);
        pos += 8;
    }
    1
}

/// Read Samsung Meta Info from trailer.
///
/// @perl Image::ExifTool::Samsung::ProcessSamsungMeta
fn process_samsung_meta(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let name = dir.name();
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    if pos + 8 > end || data.substr(pos, 4) != "DOFS" {
        et.warn_minor(format!("Unrecognized {name} data"), 1);
        return 0;
    }
    let ver = get32u(&data, pos + 4);
    if ver != 3 {
        return 1;
    }
    if pos + 18 > end || get32u(&data, pos + 12) != dir.len() {
        et.warn(format!("Unrecognized {name} version {ver} data"));
        return 0;
    }
    let count = get16u(&data, pos + 16);
    et.verbose_dir(format!("{name} version {ver}"), Some(count), None);
    pos += 18;
    // The original returns a reference to its position variable for all values that aren't
    // integers, so all of them are the same number: the last position.
    let position = Rc::new(RefCell::new(Sv::Undef));
    let mut read = 0;
    while read < count {
        if pos + 2 > end {
            break;
        }
        let n = get8u(&data, pos + 1);
        pos += 2;
        if pos + n + 2 > end {
            break;
        }
        let id = data.substr(pos, n);
        let len = get16u(&data, pos + n);
        pos += n + 2;
        if pos + len > end {
            break;
        }
        *position.borrow_mut() = pos.into();
        let val = if len == 4 { get32u(&data, pos).into() } else { Sv::Ref(position.clone()) };
        et.handle_tag(tags, &id, val);
        pos += len;
        read += 1;
    }
    *position.borrow_mut() = pos.into();
    if read < count {
        et.warn(format!("Unexpected end of {name} version {ver} {read} {count} data"));
    }
    1
}

/// Read an IFD with an entry count of 4 bytes.
///
/// @perl Image::ExifTool::Samsung::ProcessSamsungIFD
fn process_samsung_ifd(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let pos = dir.start();
    if pos + 4 >= dir.data_len.unwrap_or(0) {
        return 0;
    }
    let data = dir.data();
    // this is not an IFD for many models
    // (the string "Park Byeongchan" is often found here)
    let [n, 0, 0, 0] = data.substr(pos, 4)[..] else { return 0 };
    if n == 0 {
        return 0;
    }
    let entries = i64::from(n);
    if et.is_dump() {
        let p = pos + dir.pos() + dir.base();
        et.hdump(p - 44, 44, "MakerNotes header", Some("Samsung"), 0, None);
        let tip = format!("Format: int32u\nEntry count: {entries}");
        et.hdump(p, 4, "MakerNotes entries", Some(&tip), 0, None);
        dir.set("NoDumpEntryCount", 1);
    }
    let mut changed = data.to_vec();
    if let Some(b) = changed.get_mut(pos as usize + 2) {
        *b = n; // insert bogus 2-byte entry count
    }
    dir.data_pt = Some(changed.into());
    // offset base is at end of IFD
    let shift = pos + 4 + entries * 12 + 4;
    dir.base = Some(dir.base() + shift);
    dir.data_pos = Some(dir.pos() - shift);
    dir.dir_start = Some(pos + 2); // start at bogus entry count
    dir.set("ZeroOffsetOK", 1); // disable check for zero offset
    et.no_unknown = false; // (set for BinaryData, but not for EXIF IFD's)
    let result = process_exif(et, dir, tags);
    dir.data_pt = Some(data); // remove bogus count
    result
}

/// Write Samsung STMN maker notes.
///
/// @perl Image::ExifTool::Samsung::WriteSTMN
fn write_stmn(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    // create a Fixup for the PreviewImage
    dir.fixup = Some(Fixup::new());
    let val = et.write_binary_data(dir, tags);
    // force PreviewImage into the trailer even if it fits in EXIF segment
    if let Some(preview) = &mut et.w.preview_info {
        preview.is_trailer = true;
    }
    val
}

// ---- trailer ------------------------------------------------------------------------

/// Read/write a Samsung trailer (ie. "Sound & Shot" written by Galaxy Tab S (SM-T805)), from
/// a file or from the data. Returns 1 on success, 0 if this isn't a valid Samsung trailer,
/// or -1 if there was an error writing.
///
/// - updates `data_pos` to point to start of Samsung trailer
/// - updates `dir_len` to existing trailer length
///
/// @perl Image::ExifTool::Samsung::ProcessSamsung
pub fn process_samsung(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let raf = dir.raf.clone().unwrap_or_else(|| {
        et.verbose_dir("SamsungTrailer", None, None);
        Raf::from_data(dir.data())
    });
    let end = if raf.seek(-6 - dir.offset.unwrap_or(0), 2) { raf.read(6) } else { PStr::EMPTY };
    let is_qdio = end == "QDIOBS";
    if !is_qdio && end != "\0\0SEFT" {
        return 0;
    }
    let end_pos = raf.tell();
    if is_qdio && !raf.seek(-2, 1) {
        return 0; // (rewind to before 'BS')
    }
    set_byte_order("II");
    let result = find_directory(et, dir, &raf, end_pos).and_then(|t| {
        let audio = read_directory(et, dir, &raf, &t)?;
        match dir.out_file.clone() {
            Some(out) => write_trailer(et, dir, &raf, &t, audio, &out),
            None => Some(1),
        }
    });
    result.unwrap_or_else(|| {
        et.warn_minor("Error processing Samsung trailer", 1);
        0
    })
}

/// The directory (SEFH/SEFT block) of a trailer.
struct Directory {
    data: PStr,
    /// Position of the directory in the file
    pos: i64,
    /// End of the trailer
    end: i64,
    /// Position of the offset of the audio file in the QDIO block, from the end
    audio_offset: Option<i64>,
}

/// Offset of an audio file before the directory, and its size.
type Audio = Option<(i64, i64)>;

/// Read data at a position.
fn read_at(raf: &Raf, pos: i64, len: i64) -> Option<PStr> {
    if raf.seek(pos, 0) { raf.read_exact(len) } else { None }
}

/// Read blocks backward until we find the SEFH/SEFT block (the only other block I have seen
/// is QDIO/QDIO).
fn find_directory(et: &mut ExifTool, dir: &DirInfo, raf: &Raf, end: i64) -> Option<Directory> {
    let mut block_end = raf.tell();
    let mut audio_offset = None;
    loop {
        let footer = read_at(raf, block_end - 8, 8)?;
        let block_type = footer.substr(4, 4);
        let len = get32u(&footer, 0);
        if !rx!(r"^\w+$").is_match(&block_type) || !(4..0x10000).contains(&len) || len + 8 >= block_end {
            return None;
        }
        let data = if raf.seek(-8 - len, 1) { raf.read_exact(len)? } else { return None };
        block_end -= len + 8;
        // look for directory block (ends with "SEFT")
        if block_type != "SEFT" {
            if dir.out_file.is_none() || block_type != "QDIO" {
                continue;
            }
            // QDIO block format:
            //   0 - 'QDIO'
            //   4 - int32u: 101 (version)
            //   8 - int32u: 1
            //  12 - int32u: absolute offset of audio file start (augh!!)
            //  16 - int32u: absolute offset of audio file end (augh!!)
            //  20 - int32u: 20 (QDIO block length minus 8)
            //  24 - 'QDIO'
            if len == 20 {
                // save position of audio file offset in QDIO block
                audio_offset = Some(end - raf.tell() + len - 12);
            } else {
                et.error_minor("Unsupported Samsung trailer QDIO block", true);
            }
            continue;
        }
        // validate SEFH header
        if data.starts_with(b"SEFH") && len >= 12 {
            return Some(Directory { data, pos: raf.tell() - len, end, audio_offset });
        }
        // tolerate extra junk written by Samsung Gallery
        let pos = index(&data, b"\0\0SEFT", 0)?;
        et.warn("Trailer likely corrupted by Samsung Gallery");
        block_end += pos as i64 + 6;
    }
}

/// Read the blocks of the directory, or look for the audio file when writing. Returns `None`
/// if it isn't valid.
fn read_directory(et: &mut ExifTool, dir: &mut DirInfo, raf: &Raf, t: &Directory) -> Option<Audio> {
    let count = get32u(&t.data, 8);
    if 12 + 12 * count > t.data.len() as i64 {
        return None;
    }
    // block type (after 2 bytes that are always 0, and may be part of the block type),
    // negative offset, and block size
    let entries = (0..count).map(|i| 12 + 12 * i);
    let entries = entries.map(|p| (get16u(&t.data, p + 2), get32u(&t.data, p + 4), get32u(&t.data, p + 8)));
    let entries: Vec<(i64, i64, i64)> = entries.collect();
    // scan ahead quickly to look for the block where the data comes first
    // (have only seen this to be the first in the directory, but just in case)
    let first_block = entries.iter().map(|e| e.1).max().unwrap_or(0);
    // save trailer position and length
    let data_pos = t.pos - first_block;
    dir.data_pos = Some(data_pos);
    dir.dir_len = Some(t.end - data_pos);
    let writing = dir.out_file.is_some();
    let verbose = et.verbose() > 0;
    if (verbose || et.is_dump()) && !writing && dir.raf.is_some() {
        et.dump_trailer(dir);
        if et.is_dump() {
            return Some(None);
        }
    }
    // read through the SEFH/SEFT directory entries
    let mut audio = None;
    for (block_type, offset, size) in entries {
        if offset > t.pos || size > offset || size < 8 {
            return None;
        }
        let pos = t.pos - offset;
        if writing {
            if block_type != 0x0100 || audio.is_some_and(|a: (i64, i64)| a.0 != 0) {
                continue;
            }
            // save offset and length of first audio file for QDIO block
            let Some(header) = read_at(raf, pos, 8) else { break };
            let len = 8 + get32u(&header, 4);
            audio = Some((offset - len, size - len)); // (negative offset to start of audio data)
            continue;
        }
        let Some(data) = read_at(raf, pos, size) else { break };
        // (could validate the first 4 bytes of the block because they
        // are the same as the first 4 bytes of the directory entry)
        let len = get32u(&data, 4);
        if len + 8 > size {
            break;
        }
        let tags = table("Samsung::Trailer");
        let id = format!("0x{block_type:04x}");
        // add unknown tags if necessary
        if !tags.contains(id.as_bytes()) {
            if et.unknown() == 0 && !verbose {
                continue;
            }
            let tag = TagInfo::new(format!("SamsungTrailer_{id}"));
            tag.set_description(format!("Samsung Trailer {id}"));
            tag.set("Unknown", 1);
            tag.set_binary(1);
            add_tag_to_table(tags, &id[..], tag, false);
        }
        let name_id = format!("{id}-name");
        if !tags.contains(name_id.as_bytes()) {
            let tag = TagInfo::new(format!("SamsungTrailer_{id}Name"));
            tag.set_description(format!("Samsung Trailer {id} Name"));
            tag.set("Unknown", 1);
            add_tag_to_table(tags, &name_id[..], tag, false);
        }
        // set SamsungTagName ExifTool member for use in tag Condition
        et.set("SamsungTagName", data.substr(8, len));
        // extract tag name and value
        let parms = |start, size| Parms { data_pos: Some(pos), ..Parms::at(&data, start, size) };
        et.handle_tag_with(tags, &name_id[..], Sv::Undef, parms(8, len));
        et.handle_tag_with(tags, &id[..], Sv::Undef, parms(8 + len, size - (8 + len)));
        et.delete("SamsungTagName");
    }
    Some(audio)
}

/// Copy a trailer to a file. Returns 1 on success, -1 if there was a write error, and `None`
/// if the trailer can't be read.
fn write_trailer(
    et: &mut ExifTool,
    dir: &mut DirInfo,
    raf: &Raf,
    t: &Directory,
    audio: Audio,
    out: &OutFile,
) -> Option<i64> {
    let (data_pos, len) = (dir.pos(), dir.len());
    let mut data = read_at(raf, data_pos, len)?.into_vec();
    // adjust the absolute offset in the QDIO block if necessary
    if let (Some(pos), Some((offset, size))) = (t.audio_offset.filter(|p| *p != 0), audio.filter(|a| a.0 != 0)) {
        // initialize the audio file start/end position in the QDIO block
        let pos = len - pos;
        let new_pos = out.tell() + t.pos - offset - data_pos;
        put32(new_pos, &mut data, pos);
        put32(new_pos + size, &mut data, pos + 4);
        // add a fixup so the calling routine can apply further shifts if necessary
        let fixup = dir.fixup.get_or_insert_with(Fixup::new);
        fixup.add(pos);
        fixup.add(pos + 4);
    }
    et.vprint(0, format!("  Writing Samsung trailer ({len} bytes)\n"));
    Some(if out.write(data) { 1 } else { -1 })
}

crate::subs! { "Image::ExifTool::Samsung" =>
    Val Crypt = |et, a| match a {
        [_, val, Sv::Tag(tag), salts @ ..] => crypt(et, val, tag, salts),
        _ => Sv::Undef,
    };
    Process ProcessINFO = process_info;
    Process ProcessSamsungMeta = process_samsung_meta;
    Process ProcessSamsungIFD = process_samsung_ifd;
    Process ProcessSamsung = |et, dir, _| process_samsung(et, dir);
    Write WriteSTMN = write_stmn;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypting() {
        let mut et = ExifTool::new();
        let key = "305 72 737 456 282 307 519 724 13 505 193";
        et.set("EncryptionKey", Sv::list(key.split(' ').map(Sv::from).collect()));
        let tag = |format: &str| {
            let t = TagInfo::new("X");
            t.set("Writable", format);
            t.into_ref()
        };
        for (format, val, salts, want) in [
            ("int32u", "1000 2000 3000 4000", &["-0"][..], "695 1928 2263 3544"),
            ("int32u", "695 1928 2263 3544", &["0"], "1000 2000 3000 4000"),
            ("int32u", "10 4294967290", &["-4"], "4294967024 4294966983"),
            ("int16s", "-32768 32767 5", &["8"], "-32755 -32264 198"),
            ("int32u", "3 1 2 3 1000 2000 3000 4000", &["0", "-0"], "3 306 74 740 695 1928 2263 3544"),
            ("int32s", "2 1 2 1000 2000 1 2", &["-0", "-7", "-3"], "2 -304 -70 276 1987 -455 -280"),
            ("string", "1 2", &["0"], ""),
        ] {
            let salts: Vec<Sv> = salts.iter().map(|s| Sv::from(*s)).collect();
            assert_eq!(crypt(&et, &val.into(), &tag(format), &salts).to_text(), want, "{format} {val}");
        }
    }
}
