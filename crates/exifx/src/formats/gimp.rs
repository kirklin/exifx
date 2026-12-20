// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `GIMP.pm`: GIMP documents (XCF).

use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::ExifTool;
use crate::perl::{tr, PStr, Sv};
use crate::{rx, taginfo};

crate::subs! { "Image::ExifTool::GIMP" =>
    Process ProcessParasites = process_parasites;
    Process ProcessXCF = process_xcf;
}

/// Read the "parasites": named blocks of data attached to the image.
///
/// @perl Image::ExifTool::GIMP::ProcessParasites
fn process_parasites(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let unknown = et.options.unknown.truthy() || et.options.verbose.truthy();
    let data = dir.data();
    let mut pos = dir.start();
    let end = data.len() as i64;
    et.verbose_dir("Parasites", None, Some(end));
    while pos + 4 <= end {
        let size = get32u(&data, pos); // length of tag string
        pos += 4;
        if pos + size + 8 > end {
            break;
        }
        let tag = data.substr(pos, size);
        pos += size;
        // trim at null terminator
        let tag = tag.slice(..tag.iter().position(|&b| b == 0).unwrap_or(tag.len()));
        // (ignore the flags at the current position)
        let size = get32u(&data, pos + 4); // length of data
        pos += 8;
        if pos + size > end {
            break;
        }
        if unknown && !table.contains(&tag) {
            match parasite_name(&tag) {
                Some(name) => {
                    add_tag_to_table(table, &tag, taginfo! { "Name" => name, "Unknown" => 1 }, false);
                }
                // (the data isn't skipped in this case)
                None => continue,
            }
        }
        et.handle_tag_with(table, &tag, Sv::Undef, Parms::at(&data, pos, size));
        pos += size;
    }
    1
}

/// Name for an unknown parasite: "gimp-image-grid" becomes "ImageGrid".
fn parasite_name(tag: &[u8]) -> Option<PStr> {
    let name = tr::keep(tag, b"-_A-Za-z0-9");
    let name = PStr::from(name.strip_prefix(b"gimp-").unwrap_or(&name));
    if name.is_empty() {
        return None;
    }
    let mut name = name.ucfirst();
    if let Some(s) = rx!(r"([a-z])-([a-z])").replace_all(&name, |m| [&m[1], &m[2].to_ascii_uppercase()].concat().into()) {
        name = s;
    }
    if name.len() == 1 {
        name = [b"GIMP-", &name[..]].concat().into();
    }
    Some(name)
}

/// Read information in a GIMP XCF document.
///
/// @perl Image::ExifTool::GIMP::ProcessXCF
fn process_xcf(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(header) = raf.read_exact(26).filter(|b| b.starts_with(b"gimp xcf ")) else { return 0 };

    let table = table("GIMP::Main");
    et.set_file_type();
    set_order(Order::Big);

    // process the XCF header
    et.handle_tag(table, "header", header);

    // skip over precision for XCF version 4 or later
    if rx!(r"^v0*(\d+)").captures(&et.str("XCFVersion")).is_some_and(|m| m.int(1) >= 4) {
        raf.seek(4, 1);
    }

    // loop through image properties
    while let Some(head) = raf.read_exact(8) {
        let tag = get32u(&head, 0);
        if tag == 0 {
            break;
        }
        let size = get32u(&head, 4);
        et.vprint(0, format!("XCF property {tag} ({size} bytes):\n"));
        if !table.contains(tag) {
            raf.seek(size, 1);
            continue;
        }
        let Some(buff) = raf.read_exact(size) else { break };
        let parms = Parms { data_pos: Some(raf.tell() - size), ..Parms::first(&buff, Some(size)) };
        et.handle_tag_with(table, tag, Sv::Undef, parms);
    }
    1
}
