// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Leaf.pm`.

use crate::engine::binary::{get32u, read_value};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::registry::find_code;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::{Conv, SubDir, TagId, TagInfo};
use crate::engine::ExifTool;
use crate::perl::PStr;
use crate::rx;

/// Length of the header of a block.
const HEADER_LEN: i64 = 52;

/// Generate tag info for unknown tags. In the main table, this is only done for directories
/// by default.
fn unknown_tag(id: &PStr, val: &PStr, is_main: bool, unknown: bool) -> Option<TagInfo> {
    let name = id.ucfirst();
    let name = rx!(r"_(.)").replace_all(&name, |m| m[1].to_ascii_uppercase().into()).unwrap_or(name);
    let tag = TagInfo::new(name);
    if val.starts_with(b"PKTS\0\0\0\x01") {
        // also unpack unknown directories
        tag.set_sub_dir(Some(SubDir::table("Image::ExifTool::Leaf::Unknown")));
        return Some(tag);
    }
    if is_main && !unknown {
        return None;
    }
    tag.set("Writable", 0);
    tag.set_print_conv(Some(Conv::Code(find_code("Image::ExifTool::LimitLongValues"))));
    // make tags in main table unknown because they tend to be binary
    if is_main {
        tag.set("Unknown", 1);
    }
    Some(tag)
}

/// Process Leaf information.
///
/// @perl Image::ExifTool::Leaf::ProcessLeaf
fn process_leaf(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(dir.data_len.unwrap_or(0) - pos);
    let end = pos + len;
    let is_main = tags == table("Leaf::Main");
    let mut success = 0;
    if et.verbose() > 0 {
        et.verbose_dir("Leaf", None, None);
    }
    while pos + HEADER_LEN <= end {
        let header = data.substr(pos, HEADER_LEN);
        if !header.starts_with(b"PKTS") {
            break;
        }
        success = 1;
        let size = get32u(&header, 48);
        pos += HEADER_LEN;
        if pos + size > end {
            et.warn("Truncated Leaf data");
            break;
        }
        let id = header.substr(8, 40);
        let id = id.slice(..id.iter().position(|c| *c == 0).unwrap_or(id.len()));
        if id.is_empty() || id == "0" {
            continue;
        }
        let mut tag = et.get_tag_info(tags, &id);
        let val = match tag.as_ref().and_then(|t| t.format()) {
            Some(format) => read_value(&data, pos, &format, None, Some(size)).to_pstr(),
            None => data.substr(pos, size),
        };
        if tag.is_none() {
            let new = unknown_tag(&id, &val, is_main, et.unknown() != 0);
            tag = new.map(|t| add_tag_to_table(tags, &id, t, false));
        }
        if et.verbose() > 0 {
            let p = Parms {
                table: Some(tags),
                value: Some((&val).into()),
                data_pos: dir.data_pos,
                ..Parms::at(&data, pos, size)
            };
            et.verbose_info(Some(&TagId::new(id)), tag.as_ref(), &p);
        }
        if let Some(tag) = &tag {
            if let Some(sub) = tag.sub_dir() {
                let mut d = DirInfo {
                    data_pt: Some(data.clone()),
                    dir_len: Some(size),
                    dir_start: Some(pos),
                    data_pos: dir.data_pos,
                    dir_name: Some("Leaf PKTS".into()),
                    ..DirInfo::default()
                };
                if let Some(table) = sub.tag_table.as_ref().and_then(get_tag_table) {
                    et.process_directory(&mut d, table);
                }
            } else {
                // translate newlines to spaces and remove null terminators
                let end = val.iter().rposition(|c| *c != 0).map_or(0, |i| i + 1);
                let text = val[..end].iter().map(|c| if *c == b'\n' { b' ' } else { *c });
                et.found_tag(tag, PStr::from(text.collect::<Vec<u8>>()));
            }
        }
        pos += size;
    }
    if success == 0 {
        et.warn("Bad format Leaf data");
    }
    success
}

crate::subs! { "Image::ExifTool::Leaf" =>
    Process ProcessLeaf = process_leaf;
}
