// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Radiance.pm`: Radiance RGBE high dynamic range images (HDR).

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::ExifTool;
use crate::perl::{tr, PStr};
use crate::{rx, taginfo};

crate::subs! { "Image::ExifTool::Radiance" =>
    Process ProcessHDR = process_hdr;
}

/// Extract information from a Radiance HDR file.
///
/// @perl Image::ExifTool::Radiance::ProcessHDR
fn process_hdr(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let read_line = || raf.read_line_sep(b"\n");

    // verify this is a valid Radiance file
    if !read_line().is_some_and(|l| rx!(r"^#\?(RADIANCE|RGBE)\x0a"; "s").is_match(&l)) {
        return 0;
    }
    et.set_file_type();
    let table = table("Radiance::Main");

    while let Some(line) = read_line() {
        let line = PStr::from(line.strip_suffix(b"\n").unwrap_or(&line));
        if line.is_empty() || line.len() >= 4096 {
            break;
        }
        if let Some(text) = rx!(r"^#\s*").replace(&line, |_| PStr::EMPTY) {
            if !text.is_empty() {
                et.handle_tag(table, "_comment", text);
            }
            continue;
        }
        let Some(m) = rx!(r"^(.*)?\s*=\s*(.*)").captures(&line) else {
            et.handle_tag(table, "_command", &line);
            continue;
        };
        // use lower-case tag names to avoid conflicts with reserved tag table entries
        let (tag, val) = (PStr::from(m[1].to_ascii_lowercase()), m.pstr(2));
        let info = match et.get_tag_info(table, &tag) {
            Some(t) => t,
            None => {
                let name = tr::keep(&tag, b"-_a-zA-Z0-9");
                if name.len() <= 1 {
                    continue;
                }
                add_tag_to_table(table, &tag, taginfo! { "Name" => name.ucfirst() }, false)
            }
        };
        et.found_tag(&info, val);
    }
    // get image dimensions
    let line = read_line().unwrap_or_default();
    if let Some(m) = rx!(r"([-+][XY])\s*(\d+)\s*([-+][XY])\s*(\d+)").captures(&line) {
        et.handle_tag(table, "_orient", [&m[1], b" ", &m[3]].concat());
        et.found_tag("ImageHeight", m.pstr(2));
        et.found_tag("ImageWidth", m.pstr(4));
    }
    1
}
