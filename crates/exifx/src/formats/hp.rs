// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `HP.pm`.

use crate::engine::binary::{get32u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::pstr::index;
use crate::perl::{PStr, Regex, Sv};

/// Process HP APP6 TDHD metadata.
///
/// @perl Image::ExifTool::HP::ProcessTDHD
fn process_tdhd(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    let unknown = et.unknown() != 0 || et.verbose() > 0;
    et.verbose_dir("TDHD", None, Some(dir.len()));
    set_byte_order("II");
    while pos + 12 < end {
        let id = data.substr(pos, 4);
        let block_type = get32u(&data, pos + 4);
        let size = get32u(&data, pos + 8);
        pos += 12;
        if pos + size > end {
            break;
        }
        if block_type == 0x10001 {
            // this is a subdirectory containing more tags
            let mut d = DirInfo {
                data_pt: Some(data.clone()),
                data_pos: dir.data_pos,
                dir_start: Some(pos),
                dir_len: Some(size),
                ..DirInfo::default()
            };
            et.process_directory(&mut d, tags);
        } else {
            if unknown && !tags.contains(&id) {
                // remove invalid characters
                let valid = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-';
                let name: PStr = id.iter().copied().filter(valid).collect::<Vec<u8>>().into();
                let tag = TagInfo::new(format!("HP_TDHD_{name}"));
                tag.set("Unknown", 1);
                // guess format based on data size
                match size {
                    1 => tag.set_format("int8u"),
                    2 => tag.set_format("int16u"),
                    4 => tag.set_format("int32s"),
                    81.. => tag.set_binary(1),
                    _ => {}
                }
                add_tag_to_table(tags, &id, tag, false);
            }
            let p = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, size) };
            et.handle_tag_with(tags, &id, Sv::Undef, p);
        }
        pos += size;
    }
    1
}

/// Process HP maker notes: look for known text-type tags.
///
/// @perl Image::ExifTool::HP::ProcessHP
fn process_hp(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(dir.data_len.unwrap_or(0) - start);
    let mut data = dir.data().substr(start, len);
    // brute-force scan for PreviewImage
    if let Some(first) = index(&data, b"\xff\xd8\xff\xdb", 0).filter(|_| tags.contains("PreviewImage")) {
        let start = first + 4;
        if let Some(n) = data[start..].windows(2).rposition(|w| w == b"\xff\xd9") {
            et.handle_tag(tags, "PreviewImage", data.slice(first..start + n + 2));
            // truncate preview to speed subsequent tag scans
            data = data.slice(..first);
        }
    }
    // scan for other tag ID's
    let mut ids: Vec<PStr> = tags.keys().iter().map(|k| k.to_pstr()).filter(|k| k != "PreviewImage").collect();
    ids.sort();
    for id in ids {
        let expr = [&id[..], br":\s*([\x20-\x7e]+)"].concat();
        let Ok(expr) = Regex::cached(&expr, "i") else { continue };
        if let Some(m) = expr.captures(&data) {
            et.handle_tag(tags, &id, m.pstr(1));
        }
    }
    1
}

crate::subs! { "Image::ExifTool::HP" =>
    Process ProcessTDHD = process_tdhd;
    Process ProcessHP = process_hp;
}
