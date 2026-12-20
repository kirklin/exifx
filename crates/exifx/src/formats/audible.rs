// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Audible.pm`: Audible audio books, and their information in M4B files.

use super::html::unescape_html;
use crate::engine::binary::{get16u, get32u, get8u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, make_tag_name, require, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;

crate::subs! { "Image::ExifTool::Audible" =>
    Process ProcessAudible_meta = process_audible_meta;
    Process ProcessAudible_cvrx = process_audible_cvrx;
    Process ProcessAA = |et, dir, _| process_aa(et, dir);
}

/// Process Audible 'meta' tags from M4B files. Returns 1 on success.
///
/// @perl Image::ExifTool::Audible::ProcessAudible_meta
fn process_audible_meta(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let dir_len = data.len() as i64;
    if dir_len < 4 {
        return 0;
    }
    let num = get32u(&data, 0);
    et.verbose_dir("Audible_meta", Some(num), None);
    let mut pos = 4;
    for index in 0..num {
        if pos + 3 > dir_len {
            break;
        }
        let unk = get8u(&data, pos); // ? (0x80 or 0x00)
        if unk != 0x80 && unk != 0x00 {
            break;
        }
        let len = get16u(&data, pos + 1); // tag length
        pos += 3;
        if pos + len + 6 > dir_len || len == 0 {
            break;
        }
        let tag = data.substr(pos, len); // tag ID
        let ver = get16u(&data, pos + len); // version?
        if ver != 0x0001 {
            break;
        }
        let size = get32u(&data, pos + len + 2); // data size
        pos += len + 6;
        if pos + size > dir_len {
            break;
        }
        let val = et.decode(&data.substr(pos, size), "UTF8");
        if !table.contains(&tag) {
            let lower = tag.iter().any(u8::is_ascii_lowercase);
            let name = if lower { make_tag_name(&tag) } else { make_tag_name(&tag.to_ascii_lowercase()) };
            add_tag_to_table(table, &tag, TagInfo::new(name), false);
        }
        let p = Parms { index: Some(index), data_pos: dir.data_pos, ..Parms::at(&data, pos, size) };
        et.handle_tag_with(table, &tag, val, p);
        pos += size;
    }
    1
}

/// Process Audible 'cvrx' cover art atom from M4B files. Returns 1 on success.
///
/// @perl Image::ExifTool::Audible::ProcessAudible_cvrx
fn process_audible_cvrx(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let dir_len = data.len() as i64;
    if 0x0a > dir_len {
        return 0;
    }
    let len = get16u(&data, 0x08);
    if 0x0a + len + 6 > dir_len {
        return 0;
    }
    let size = get32u(&data, 0x0a + len + 2);
    if 0x0a + len + 6 + size > dir_len {
        return 0;
    }
    et.verbose_dir("Audible_cvrx", None, Some(dir_len));
    let at = |start, size| Parms { data_pos: dir.data_pos, ..Parms::at(&data, start, size) };
    et.handle_tag_with(table, "CoverArtType", Sv::Undef, at(0x0a, len));
    et.handle_tag_with(table, "CoverArt", Sv::Undef, at(0x0a + len + 6, size));
    1
}

/// Read information from an Audible .AA file. Returns 1 on success, 0 if this wasn't a valid
/// AA file.
///
/// @perl Image::ExifTool::Audible::ProcessAA
pub fn process_aa(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check magic number
    let Some(head) = raf.read_exact(16) else { return 0 };
    if head[4..8] != *b"\x57\x90\x75\x36" {
        return 0;
    }
    // check file size
    let size = et.raw_value("FileSize");
    if size.is_defined() {
        // first 4 bytes of the file should be the filesize
        let n = head[..4].iter().fold(0, |n, b| n << 8 | i64::from(*b));
        if !size.num_eq(&Sv::Int(n)) {
            return 0;
        }
    }
    et.set_file_type();
    set_byte_order("MM");
    let bytes = 12 * get32u(&head, 8); // table of contents size in bytes
    if bytes > 0xc00 {
        et.warn("Invalid TOC");
        return 1;
    }
    // read the table of contents
    let Some(toc) = raf.read_exact(bytes) else {
        et.warn("Truncated TOC");
        return 1;
    };
    let table = table("Audible::Main");
    // parse table of contents
    for entry in (0..bytes).step_by(12) {
        let kind = get32u(&toc, entry);
        if !matches!(kind, 2 | 6 | 11) {
            continue;
        }
        let offset = get32u(&toc, entry + 4);
        let length = get32u(&toc, entry + 8);
        if length == 0 {
            continue;
        }
        if !raf.seek(offset, 0) {
            et.warn(format!("Chunk {kind} seek error"));
            break;
        }
        if kind == 6 {
            // offset table (only read the chapter count)
            if length >= 4 {
                if let Some(b) = raf.read_exact(4) {
                    et.handle_tag(table, "_chapter_count", get32u(&b, 0));
                }
            }
            continue;
        }
        // read the chunk
        if length > 100_000_000 {
            et.warn(format!("Chunk {kind} too big"));
            continue;
        }
        let Some(buff) = raf.read_exact(length) else {
            et.warn(format!("Chunk {kind} read error"));
            break;
        };
        if kind == 11 {
            // cover art
            if length < 8 {
                continue;
            }
            let len = get32u(&buff, 0);
            let off = get32u(&buff, 4);
            if off < offset + 8 || off - offset + len > length {
                continue;
            }
            et.handle_tag(table, "_cover_art", buff.substr(off - offset, len));
            continue;
        }
        process_dictionary(et, &buff, offset, table);
    }
    1
}

/// Parse the metadata dictionary of an AA file.
fn process_dictionary(et: &mut ExifTool, buff: &PStr, offset: i64, table: Table) {
    let length = buff.len() as i64;
    if length < 4 {
        et.warn("Bad dictionary");
        return;
    }
    let num = get32u(buff, 0);
    if num > 0x200 {
        et.warn("Bad dictionary count");
        return;
    }
    let mut pos = 4; // dictionary starts immediately after count
    require("Image::ExifTool::HTML"); // (for unescape_html)
    et.verbose_dir("Audible Metadata", Some(num), None);
    for i in 0..num {
        let tag_pos = pos + 9; // position of tag string
        if tag_pos > length {
            et.warn("Truncated dictionary");
            break;
        }
        // (1 unknown byte ignored at start of each dictionary entry)
        let tag_len = get32u(buff, pos + 1); // tag string length
        let val_len = get32u(buff, pos + 5); // value string length
        let val_pos = tag_pos + tag_len; // position of value string
        let next = val_pos + val_len; // position of next entry
        if next > length {
            et.warn("Bad dictionary entry");
            break;
        }
        let tag = buff.substr(tag_pos, tag_len);
        let val = buff.substr(val_pos, val_len);
        if !table.contains(&tag) {
            // change from underscore-separated to mixed case
            let name = make_tag_name(&tag);
            let name = rx!(r"_(.)").replace_all(&name, |m| m[1].to_ascii_uppercase().into()).unwrap_or(name);
            add_tag_to_table(table, &tag, TagInfo::new(name), false);
        }
        // unescape HTML character references and convert from UTF-8
        let val = et.decode(&unescape_html(&val), "UTF8");
        let p = Parms { index: Some(i), data_pos: Some(offset), ..Parms::at(buff, val_pos, val_len) };
        et.handle_tag_with(table, &tag, val, p);
        pos = next; // step to next dictionary entry
    }
}
