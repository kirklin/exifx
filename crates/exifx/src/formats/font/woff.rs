// SPDX-License-Identifier: GPL-3.0-or-later
//! WOFF and WOFF2 files: fonts for web pages. These contain the compressed tables of a
//! TrueType or OpenType font, and optional metadata in XML format.

use super::{is_processed, process_table_entry};
use crate::engine::binary::{get16u, get32u, set_order, Order};
use crate::engine::raf::Raf;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::brotli::{unbro, MAX_LEN};
use crate::perl::zlib::{Inflate, Status, Wrap};
use crate::perl::{PStr, Sv};
use crate::pdata;

/// Read WOFF2 255UInt16 integer (ref 8).
///
/// @perl Image::ExifTool::Font::Read255UInt16
fn read_255_uint16(raf: &Raf) -> Option<i64> {
    let byte = || raf.read_exact(1).map(|b| i64::from(b[0]));
    match byte()? {
        253 => raf.read_exact(2).map(|b| i64::from(b[0]) << 8 | i64::from(b[1])),
        254 => Some(byte()? + 253 * 2),
        255 => Some(byte()? + 253),
        n => Some(n),
    }
}

/// Read WOFF2 UIntBase128 integer (ref 8).
///
/// @perl Image::ExifTool::Font::ReadUIntBase128
fn read_uint_base128(raf: &Raf) -> Option<i64> {
    let mut val = 0;
    for i in 0..5 {
        let byte = i64::from(raf.read_exact(1)?[0]);
        if (i == 0 && byte == 0x80) || val & 0xfe00_0000 != 0 {
            return None;
        }
        val = val << 7 | (byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some(val);
        }
    }
    None // can't be longer than 5 bytes
}

/// Uncompress data.
///
/// @perl Image::ExifTool::Font::Uncompress
fn uncompress(et: &mut ExifTool, data: &[u8]) -> Option<PStr> {
    let (data, status) = Inflate::new(Wrap::Zlib).inflate(data);
    if status != Status::StreamEnd {
        et.warn("Error uncompressing metadata");
        return None;
    }
    Some(data.into())
}

/// Brotli uncompress data.
///
/// @perl Image::ExifTool::Font::Unbrotli
fn unbrotli(et: &mut ExifTool, data: &[u8]) -> Option<PStr> {
    let Some(data) = unbro(data, MAX_LEN) else {
        et.warn("Error decoding metadata");
        et.warn("Try updating to IO::Uncompress::Brotli 0.004 or later");
        return None;
    };
    Some(data.into())
}

/// Read at a position.
fn read_at(raf: &Raf, pos: i64, len: i64) -> Option<PStr> {
    if raf.seek(pos, 0) { raf.read_exact(len) } else { None }
}

/// Read information from WOFF/WOFF2 font files.
///
/// @perl Image::ExifTool::Font::ProcessWOFF
pub fn process_woff(et: &mut ExifTool, raf: &Raf) -> i64 {
    let Some(head) = read_at(raf, 0, 48) else { return 0 };
    let is_woff2 = match &head[..4] {
        b"wOFF" => false,
        b"wOF2" => true,
        _ => return 0,
    };
    let (name, mime, pos) = if is_woff2 { ("WOFF2", "font/woff2", 24) } else { ("WOFF", "font/woff", 20) };
    et.set_file_type_to(Some(name), Some(mime), None);
    set_order(Order::Big);
    let main = table("Font::Main");
    et.handle_tag(main, "WOFFVersion", format!("{}.{}", get16u(&head, pos), get16u(&head, pos + 2)));
    // read font table
    let entries = get16u(&head, 12);
    let ok = if is_woff2 {
        read_woff2_tables(et, raf, &head, entries)
    } else {
        read_woff_tables(et, raf, entries)
    };
    if ok.is_none() {
        return 1;
    }
    // read compressed XML-format metadata (NC)
    let (meta_pos, meta_len) = (get32u(&head, pos + 4), get32u(&head, pos + 8));
    if meta_len != 0 {
        let Some(data) = read_at(raf, meta_pos, meta_len) else {
            et.warn("Error reading metadata");
            return 1;
        };
        let data = if is_woff2 { unbrotli(et, &data) } else { uncompress(et, &data) };
        let Some(data) = data else { return 1 };
        // (we don't properly support XML structures)
        let old_struct = std::mem::replace(&mut et.options.struct_, Sv::Int(0));
        et.handle_tag(main, "XML", data);
        et.options.struct_ = old_struct;
    }
    1
}

/// Process the font table of a WOFF file. Returns `None` if there is an error.
fn read_woff_tables(et: &mut ExifTool, raf: &Raf, count: i64) -> Option<()> {
    let Some(entries) = read_at(raf, 44, count * 20) else {
        et.warn("Error reading font table");
        return None;
    };
    for (i, entry) in entries.as_chunks::<20>().0.iter().enumerate() {
        let tag = &entry[..4];
        let (pos, comp_len, len) = (get32u(entry, 4), get32u(entry, 8), get32u(entry, 12));
        if !is_processed(tag) && et.verbose() == 0 {
            continue;
        }
        let Some(mut data) = read_at(raf, pos, comp_len) else {
            et.warn("Bad font table entry");
            return None;
        };
        let mut data_pos = pos;
        if comp_len != len {
            data_pos = 0;
            match uncompress(et, &data) {
                Some(d) => data = d,
                None => continue,
            }
        }
        if process_table_entry(et, i as i64, tag, &data, data_pos, false) {
            break;
        }
    }
    Some(())
}

/// An entry in the font table of a WOFF2 file.
struct Woff2Entry {
    tag: PStr,
    len: i64,
    transformed: bool,
}

impl Woff2Entry {
    fn read(raf: &Raf) -> Option<Woff2Entry> {
        let flags = raf.read_exact(1)?[0];
        let tag = match pdata!("Font.pm/@knownTags").at(usize::from(flags & 0x3f)) {
            Some(tag) => tag.to_pstr(),
            None => raf.read_exact(4)?,
        };
        let mut len = read_uint_base128(raf)?;
        let transformed = matches!(&tag[..], b"glyf" | b"loca") != (flags & 0xc0 != 0);
        if transformed {
            // a non-null transform was used
            len = read_uint_base128(raf).unwrap_or(0);
        }
        Some(Woff2Entry { tag, len, transformed })
    }
}

/// Skip the collection table of a WOFF2 file. (As in ExifTool, this skips only the first font.)
fn skip_collection(et: &mut ExifTool, raf: &Raf) -> Option<()> {
    if !raf.seek(4, 1) {
        et.warn("Seek error");
        return None;
    }
    let count = read_255_uint16(raf);
    let Some(count) = count.filter(|_| raf.seek(4, 1)) else {
        et.warn("Error reading collection table");
        return None;
    };
    raf.seek(4, 1);
    for _ in 0..count {
        if read_255_uint16(raf).is_none() {
            et.warn("Error reading collection directory");
            return None;
        }
    }
    Some(())
}

/// Process the font table of a WOFF2 file. Returns `None` if there is an error.
fn read_woff2_tables(et: &mut ExifTool, raf: &Raf, head: &[u8], count: i64) -> Option<()> {
    if !raf.seek(48, 0) {
        et.warn("Error seeking to font table");
        return None;
    }
    // save information about the entries for later
    let entries: Option<Vec<_>> = (0..count).map(|_| Woff2Entry::read(raf)).collect();
    let Some(entries) = entries else {
        et.warn("Error reading font table");
        return None;
    };
    // skip the collection table if necessary
    if head[4..].starts_with(b"ttcf") {
        skip_collection(et, raf)?;
    }
    let Some(data) = raf.read_exact(get32u(head, 20)) else {
        et.warn("Error reading font data");
        return None;
    };
    let data = unbrotli(et, &data)?;
    // after all that exhausting and frankly unnecessary work (poor file design),
    // we finally have the uncompressed font data so we can process the table entries
    let mut pos = 0;
    for (i, entry) in entries.iter().enumerate() {
        if is_processed(&entry.tag) || et.verbose() != 0 {
            let data = data.substr(pos, entry.len);
            if process_table_entry(et, i as i64, &entry.tag, &data, 0, entry.transformed) {
                break;
            }
        }
        pos += entry.len;
    }
    Some(())
}
