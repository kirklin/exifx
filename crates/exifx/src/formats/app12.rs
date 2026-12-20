// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `APP12.pm`: the "Picture Info" segment of old cameras, and the "Ducky"
//! segment written by Photoshop.

use crate::engine::binary::{get16u, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::{TagId, TagInfo};
use crate::engine::ExifTool;
use crate::groups;
use crate::perl::PStr;
use crate::rx;

/// Process APP12 Ducky segment. It has 5 bytes "Ducky", then multiple data blocks (all
/// integers are big endian): 2 bytes block type (0=end, 1=Quality, 2=Comment,
/// 3=Copyright), 2 bytes block length, and the data.
///
/// @perl Image::ExifTool::APP12::ProcessDucky
fn process_ducky(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    set_order(Order::Big);
    et.verbose_dir("APP12 Ducky", None, None);
    // process all data blocks in Ducky segment
    while pos + 4 <= end {
        let tag = get16u(&data, pos);
        let len = get16u(&data, pos + 2);
        pos += 4;
        if pos + len > end {
            et.warn("Invalid Ducky block length");
            break;
        }
        let parms = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, len) };
        et.handle_tag_with(table, tag, data.substr(pos, len), parms);
        pos += len;
    }
    1
}

/// Process APP12 Picture Info segment. Returns 0 if this wasn't a recognized APP12.
///
/// @perl Image::ExifTool::APP12::ProcessAPP12
fn process_app12(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data().substr(dir.start(), dir.len());
    let verbose = et.options.verbose.truthy();
    let mut success = 0;
    let mut in_camera = false;

    // this regular expression is a bit complex, but basically we are looking for
    // section headers (eg. "[Camera Info]") and tag/value pairs (eg. "tag=value",
    // where "value" may contain white space), separated by spaces or CR/LF.
    // (APP12 uses CR/LF, but Olympus TextualInfo is similar and uses spaces)
    let tokens = rx!(r"(\[.*?\]|[\w#-]+=[\x20-\x7e]+?(?=\s*([\n\r\0]|[\w#-]+=|\[|$)))");
    for c in tokens.captures_iter(&data) {
        let token = c.pstr(1);
        // was this a section name?
        if let Some(c) = rx!(r"^\[(.*)\]").captures(&token) {
            if verbose {
                et.verbose_dir(c.pstr(1), None, None);
            }
            let section = rx!(r"\[(\S+) ?Info\]"; "i").captures(&token).map(|c| c.pstr(1)).unwrap_or_default();
            in_camera = rx!("camera"; "i").is_match(&section);
            success = 1;
            continue;
        }
        if verbose && success == 0 {
            et.verbose_dir(dir.name(), None, None);
        }
        success = 1;
        let Some(c) = rx!(r"(\S+)=(.+)").captures(&token) else { continue };
        let (tag, val) = (TagId::new(c.pstr(1)), c.pstr(2));
        let mut info = et.get_tag_info(table, &tag);
        if verbose {
            et.verbose_info(Some(&tag), info.as_ref(), &Parms::value(&val));
        }
        let info = info.take().unwrap_or_else(|| {
            // add new tag to table
            let mut name = tag.to_pstr().into_vec();
            if let Some(c) = name.first_mut() {
                c.make_ascii_uppercase();
            }
            let new = TagInfo::new(name);
            // put in Camera group if information in "Camera" section
            if in_camera {
                new.set_groups(groups!(2 => "Camera"));
            }
            et.vprint(0, format!("{}[adding APP12:{}]\n", et.indent, new.name()));
            add_tag_to_table(table, &tag, new, false)
        });
        et.found_tag(&info, val);
    }
    success
}

/// Write APP12 Ducky segment.
///
/// @perl Image::ExifTool::APP12::WriteDucky
fn write_ducky(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    let _ = (et, dir, table);
    None // TODO(port): needs the functions for new values
}

crate::subs! { "Image::ExifTool::APP12" =>
    Process ProcessDucky = process_ducky;
    Process ProcessAPP12 = process_app12;
    Write WriteDucky = write_ducky;
}
