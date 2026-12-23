// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `JVC.pm`.

use crate::rx;
use crate::engine::ExifTool;
use crate::engine::convert::limit_long_value;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::{TagId, TagInfo};
use crate::tables::def::Conv;

/// Process JVC text-based maker notes.
pub fn process_jvc_text(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let start = dir.start();
    let len = dir.len_or_rest("$dataLen");
    let data = dir.data().substr(start, len);
    // validate text maker notes
    if !data.starts_with(b"VER:") {
        et.warn("Bad JVC text maker notes");
        return 0;
    }
    for m in rx!(r"([A-Z]+):(.{3,4})"; "s").captures_iter(&data) {
        let (id, val) = (m.str(1), m.str(2));
        let mut tag = et.get_tag_info(tags, &id);
        if et.verbose() > 0 {
            let p = Parms { table: Some(tags), ..Parms::value(&val) };
            et.verbose_info(Some(&TagId::new(id.clone())), tag.as_ref(), &p);
        }
        if tag.is_none() && et.unknown() != 0 {
            let info = TagInfo::new(format!("JVC_Text_{id}"));
            info.set("Unknown", 1);
            info.set_print_conv(Some(Conv::Func(limit_long_value)));
            // add tag information to table
            tag = Some(add_tag_to_table(tags, &id, info, false));
        }
        if let Some(tag) = &tag {
            et.found_tag(tag, val);
        }
    }
    1
}
