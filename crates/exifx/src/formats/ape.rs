// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `APE.pm`: Monkey's Audio files, and APE tags in other audio files.

use super::vorbis::comment_name;
use crate::engine::binary::{get16u, get32u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, is_special, require, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};
use crate::{groups, rx};

crate::subs! { "Image::ExifTool::APE" =>
    Process ProcessAPE = |et, dir, _| process_ape(et, dir);
}

/// Make tag info hash for specified tag.
///
/// @perl Image::ExifTool::APE::MakeTag
fn make_tag(tag: &PStr, table: Table) {
    let info = TagInfo::new(comment_name(tag));
    if tag.starts_with(b"Cover Art") && !rx!(r"Desc$").is_match(tag) {
        info.set_groups(groups!(2 => "Preview"));
    }
    add_tag_to_table(table, tag, info, false);
}

/// Extract information from an APE file. Just looks for APE trailer if FileType is already
/// set. Returns 1 on success, 0 if this wasn't a valid APE file.
///
/// @perl Image::ExifTool::APE::ProcessAPE
pub fn process_ape(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // must first check for leading/trailing ID3 information
    if !et.flag("DoneID3") {
        require("Image::ExifTool::ID3");
        if super::id3::process_id3(et, dir) != 0 {
            return 1;
        }
    }
    let Some(raf) = dir.raf.clone() else { return 0 };
    et.set("DoneAPE", 1);

    // check APE signature and process audio information
    // unless this is some other type of file
    let mut header = None;
    if !et.flag("FileType") {
        let Some(buff) = raf.read_exact(32) else { return 0 };
        let is_ape = buff.starts_with(b"APETAGEX");
        if !is_ape && !buff.starts_with(b"MAC ") {
            return 0;
        }
        et.set_file_type();
        set_byte_order("II");
        if is_ape {
            header = Some(buff); // we already read the APE header
        } else {
            process_mac_header(et, &raf, buff);
        }
    }
    // look for APE trailer unless we already found an APE header
    let has_header = header.is_some();
    let buff = match header {
        Some(b) => b,
        None => {
            // look for the APE trailer footer...
            let mut pos = -32;
            // (...but before the ID3v1 trailer if it exists)
            let id3 = et.int("DoneID3");
            if id3 > 1 {
                pos -= id3;
            }
            if !raf.seek(pos, 2) {
                return 1;
            }
            match raf.read_exact(32) {
                Some(b) if b.starts_with(b"APETAGEX") => {
                    set_byte_order("II");
                    b
                }
                _ => return 1,
            }
        }
    };
    // read the APE data (we have just read the APE header or footer)
    let le32 = |i: usize| i64::from(u32::from_le_bytes([buff[i], buff[i + 1], buff[i + 2], buff[i + 3]]));
    let version = num::div(&Sv::Int(le32(8)), &Sv::Int(1000)).unwrap_or_default().to_text();
    let size = le32(12) - 32; // get size of data only
    let count = le32(16);
    let data = if size & 0x8000_0000 == 0 && (has_header || raf.seek(-size - 32, 1)) {
        raf.read_exact(size)
    } else {
        None
    };
    let Some(data) = data else {
        et.warn("Bad APE trailer");
        return 1;
    };
    let data_pos = raf.tell() - size;
    let indent = et.indent.clone();
    if et.options.verbose.truthy() {
        et.indent.push_str("| ");
        et.verbose_dir(format!("APEv{version}"), Some(count), Some(size));
        et.verbose_dump(&data, DumpOpts { data_pos, ..DumpOpts::default() });
    }
    if process_tags(et, &data, data_pos, count) != count {
        et.warn("Bad APE trailer");
    }
    et.indent = indent;
    1
}

/// Process the header of a Monkey's Audio file, given its first 32 bytes.
fn process_mac_header(et: &mut ExifTool, raf: &crate::engine::raf::Raf, buff: PStr) {
    let vers = get16u(&buff, 4);
    let (data, table) = if vers <= 3970 {
        (buff.slice(4..), table("APE::OldHeader"))
    } else {
        let dlen = get32u(&buff, 8);
        let hlen = get32u(&buff, 12);
        if dlen & 0x8000_0000 != 0 || hlen & 0x8000_0000 != 0 || !raf.seek(dlen, 0) {
            return;
        }
        let Some(d) = raf.read_exact(hlen) else { return };
        (d, table("APE::NewHeader"))
    };
    et.process_directory(&mut DirInfo { data_pt: Some(data), ..DirInfo::default() }, table);
}

/// Process the APE tags. Returns the number of tags, which is less than `count` if there
/// was a problem.
fn process_tags(et: &mut ExifTool, data: &PStr, data_pos: i64, count: i64) -> i64 {
    let table = table("APE::Main");
    let size = data.len() as i64;
    let mut pos = 0;
    for i in 0..count {
        // read next APE tag
        if pos + 8 > size {
            return i;
        }
        let len = get32u(data, pos);
        let flags = get32u(data, pos + 4);
        let rest = data.substr(pos + 8, size);
        let Some(n) = rest.iter().position(|b| *b == 0) else { return i };
        let mut tag = rest.slice(..n);
        // avoid conflicts with our special table entries
        if is_special(&tag) {
            tag = [&tag[..], b"."].concat().into();
        }
        pos += 8 + n as i64 + 1;
        if pos + len > size {
            return i;
        }
        let mut val = Sv::Str(data.substr(pos, len));
        if !table.contains(&tag) {
            make_tag(&tag, table);
        }
        // handle binary-value tags
        if flags & 0x06 == 0x02 {
            let mut bin = data.substr(pos, len);
            // extract cover art description separately (hackitty hack)
            if tag.starts_with(b"Cover Art") {
                let n = bin.iter().take_while(|b| (0x20..0x7f).contains(*b)).count();
                if bin.get(n) == Some(&0) {
                    let desc = Sv::Str(bin.slice(..n));
                    bin = bin.slice(n + 1..);
                    if desc.truthy() {
                        let t = PStr::from([&tag[..], b" Desc"].concat());
                        if !table.contains(&t) {
                            make_tag(&t, table);
                        }
                        et.handle_tag(table, &t, desc);
                    }
                }
            }
            val = Sv::bin(bin);
        }
        let p = Parms { index: Some(i), data_pos: Some(data_pos), ..Parms::at(data, pos, len) };
        et.handle_tag_with(table, &tag, val, p);
        pos += len;
    }
    count
}
