// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Scalado.pm`: metadata in the JPEG APP4 "SCALADO" segment.

use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::ExifTool;
use crate::perl::{tr, Sv};
use crate::taginfo;

crate::subs! { "Image::ExifTool::Scalado" =>
    Process ProcessScalado = process_scalado;
}

/// Extract information from the JPEG APP4 SCALADO segment.
///
/// @perl Image::ExifTool::Scalado::ProcessScalado
fn process_scalado(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut end = data.len() as i64;
    let unknown = et.options.unknown.truthy();

    et.verbose_dir("APP4 SCALADO", None, Some(end));
    set_order(Order::Big);

    let mut pos = 0;
    while pos + 12 <= end {
        let tag = data.substr(pos, 4);
        let ver = get32u(&data, pos + 4); // (looks like a version for some tags)
        if unknown && !table.contains(&tag) {
            let name = tr::keep(&tag, b"-A-Za-z0-9_");
            if name.is_empty() {
                break; // stop if tag is garbage
            }
            let info = taginfo! {
                "Name" => format!("Scalado_{name}"),
                "Description" => format!("Scalado {name}"),
                "Unknown" => 1,
            };
            add_tag_to_table(table, &tag, info, false);
        }
        let parms = Parms { extra: Some(format!(", ver {ver}").into()), ..Parms::at(&data, pos + 8, 4) };
        et.handle_tag_with(table, &tag, Sv::Undef, parms);
        if tag == "SPMO" {
            let val = get32u(&data, pos + 8);
            if ver < 5 {
                // (no samples are available for version 3 or 4, so this isn't sure for these)
                end -= val; // SPMO gives trailer data length
            } else {
                end = val + 12; // SPMO gives length of Scalado directory (excepting this entry)
            }
        }
        pos += 12;
        // (there can only be warnings in verbose mode after the end of the data)
        let more = pos - data.len() as i64;
        if more >= 0 && (!et.options.verbose.truthy() || more > 10_000_000) {
            break;
        }
    }
    1
}
