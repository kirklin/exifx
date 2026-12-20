// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Vorbis.pm`: comments in Ogg Vorbis, Theora, Opus and FLAC files.

use crate::engine::binary::{get32u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, is_special, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::PStr;
use crate::rx;

crate::subs! { "Image::ExifTool::Vorbis" =>
    Process ProcessComments = process_comments;
}

/// Process Vorbis comments. Returns 1 on success, otherwise returns 0 and adds a warning.
///
/// @perl Image::ExifTool::Vorbis::ProcessComments
pub fn process_comments(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = dir.dir_len.filter(|n| *n != 0).map_or(data.len() as i64, |n| pos + n);
    let mut num = None;
    let mut index = None;
    set_byte_order("II");
    while pos + 4 <= end {
        let len = get32u(&data, pos);
        if pos + 4 + len > end {
            break;
        }
        let start = pos + 4;
        let buff = data.substr(start, len);
        pos = start + len;
        let (tag, val) = match num {
            Some(_) => {
                let Some(i) = buff.iter().position(|b| *b == b'=') else { break };
                let mut tag = buff[..i].to_ascii_uppercase();
                // Vorbis tag ID's are all capitals, so they may conflict with our internal tags
                // --> protect against this by adding a trailing underline if necessary
                if is_special(&tag) {
                    tag.push(b'_');
                }
                (PStr::from(tag), buff.slice(i + 1..))
            }
            None => {
                let n = if pos + 4 < end { get32u(&data, pos) } else { 0 };
                num = Some(n);
                et.vprint(0, format!("  + [Vorbis comments with {n} entries]\n"));
                pos += 4;
                ("vendor".into(), buff)
            }
        };
        // add tag to table unless it exists already
        if !table.contains(&tag) {
            et.vprint(0, [b"  | [adding ", &tag[..], b"]\n"].concat());
            add_tag_to_table(table, &tag, TagInfo::new(comment_name(&tag)), false);
        }
        let val = et.decode(&val, "UTF8");
        let p = Parms { index, data_pos: dir.data_pos, ..Parms::at(&data, start, len) };
        et.handle_tag_with(table, &tag, val, p);
        // all done if this was our last tag
        match num.as_mut() {
            Some(n) if *n != 0 => *n -= 1,
            _ => return 1,
        }
        index = Some(index.map_or(0, |i| i + 1));
    }
    et.warn("Format error in Vorbis comments");
    0
}

/// Make a tag name from the name of a comment: "REPLAY GAIN_mode" gives "ReplayGainMode"
/// (also used for APE tags).
pub(crate) fn comment_name(tag: &[u8]) -> PStr {
    let mut name = tag.to_ascii_lowercase();
    if let Some(c) = name.first_mut() {
        c.make_ascii_uppercase();
    }
    // remove invalid characters in tag name and capitalize following letters
    let up = |s: &[u8]| s.to_ascii_uppercase();
    let name = rx!(r"[^\w-]+(.?)"; "s").replace_all(&name, |m| up(&m[1]).into()).unwrap_or_else(|| name.into());
    rx!(r"([a-z0-9])_([a-z])").replace_all(&name, |m| [&m[1], &up(&m[2])[..]].concat().into()).unwrap_or(name)
}
