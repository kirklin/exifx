// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Parrot.pm`.

use crate::engine::binary::{be16, get8u};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::Sv;

/// Parse Parrot 'mett' timed metadata.
///
/// (this metadata design is really stupid -- you need to know the size of the base structures)
///
/// @perl Image::ExifTool::Parrot::Process_mett
fn process_mett(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let end = data.len() as i64;
    let mut pos = dir.start();
    let meta_type = et.get("MetaType").to_pstr();
    et.verbose_dir("Parrot mett", None, Some(end));

    if tags.contains(&meta_type) {
        // loop through ARCore records
        while pos < end - 2 && get8u(&data, pos) == 0x0a {
            let len = get8u(&data, pos + 1);
            if pos + len + 2 > end {
                et.warn_minor(format!("Unexpected length for {meta_type} record"), 1);
                break;
            }
            // (the original gives the position and size of the record in parameters that
            // don't exist, so all of the data is processed for each record)
            let p = Parms {
                data_pt: Some(data.clone()),
                data_pos: dir.data_pos,
                base: dir.base,
                ..Parms::default()
            };
            et.handle_tag_with(tags, &meta_type, Sv::Undef, p);
            if len == 0 {
                break; // (use entire record if length is 0)
            }
            pos += len + 2;
        }
        return 1;
    }
    while pos + 4 < end {
        let mut id = data.substr(pos, 2);
        let size = if !matches!(id[..], [b'E' | b'P', b'0'..=b'9']) {
            // no ID so this should be a 60-byte V1 recording record, otherwise give up
            if end != 60 {
                break;
            }
            id = "P1".into(); // generate a fake ID
            // ignore the first 4 of the record so the fields will align with
            // the other V1 records (unfortunately, this means that we won't
            // decode the V1 recording frame timestamp, but oh well)
            pos += 4;
            end - pos
        } else {
            // must override size for P2 and P3 records since it includes the extensions (augh!)
            match &id[..] {
                b"P2" => 56,
                b"P3" => 72,
                _ => be16(&data, pos + 2) * 4 + 4,
            }
        };
        if pos + size > end {
            break;
        }
        let p = Parms { data_pos: dir.data_pos, base: dir.base, ..Parms::at(&data, pos, size) };
        et.handle_tag_with(tags, &id, Sv::Undef, p);
        pos += size;
    }
    1
}

crate::subs! { "Image::ExifTool::Parrot" =>
    Process Process_mett = process_mett;
}
