// SPDX-License-Identifier: GPL-3.0-or-later
//! PhotoMechanic trailers (`PhotoMechanic.pm`).

crate::subs! { "Image::ExifTool::PhotoMechanic" =>
    Process ProcessPhotoMechanic = |et, dir, _| process_photo_mechanic(et, dir);
}

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::rx;

/// Read/write PhotoMechanic information in a file. Returns 1 on success, 0 if this file
/// didn't contain PhotoMechanic information, -1 if there was a write error. Updates
/// `data_pos` to the start of the information and `dir_len` to the length of the trailer.
///
/// @perl Image::ExifTool::PhotoMechanic::ProcessPhotoMechanic
fn process_photo_mechanic(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read and validate trailer footer (last 12 bytes)
    if !raf.seek(-12 - dir.offset.unwrap_or(0), 2) {
        return 0;
    }
    let Some(footer) = raf.read_exact(12) else { return 0 };
    if !rx!(r"cbipcbbl$").is_match(&footer) {
        return 0;
    }
    let size = i64::from(u32::from_be_bytes([footer[0], footer[1], footer[2], footer[3]]));
    if size & 0x8000_0000 != 0 || !raf.seek(-size - 12, 1) {
        et.warn("Bad PhotoMechanic trailer");
        return 0;
    }
    let Some(buff) = raf.read_exact(size) else {
        et.warn("Error reading PhotoMechanic trailer");
        return 0;
    };
    // we read the trailer successfully
    // set variables returned in dir
    dir.data_pos = Some(raf.tell() - size);
    dir.dir_len = Some(size + 12);

    let mut sub = DirInfo {
        data_pos: dir.data_pos,
        parent: Some("PhotoMechanic".into()),
        ..DirInfo::from_data(&buff)
    };
    let tbl = table("PhotoMechanic::Main");
    let verbose = et.verbose() != 0;
    let Some(out) = &dir.out_file else {
        // extract trailer information
        if verbose || et.is_dump() {
            et.dump_trailer(dir);
        }
        et.process_directory(&mut sub, tbl);
        return 1;
    };
    if et.w.del_group.get(&b"PhotoMechanic"[..]).is_some_and(|n| *n != 0) {
        // delete the trailer
        if verbose {
            et.options.text_out.write("  Deleting PhotoMechanic trailer\n");
        }
        et.w.changed += 1;
        return 1;
    }
    // rewrite the trailer
    let data = match et.write_directory(&mut sub, tbl) {
        // write out the modified trailer
        Some(new) => {
            let mut new = new.to_vec();
            if new.len() < 0x800 && !et.compact("NoPadding") {
                // pad out to 2kB like PhotoMechanic does
                new.resize(0x800, 0);
            }
            // generate new footer
            let len = (new.len() as u32).to_be_bytes();
            [&new[..], &len, b"cbipcbbl"].concat()
        }
        None => [buff, footer].concat(), // just copy existing trailer
    };
    if out.write(data) { 1 } else { -1 }
}
