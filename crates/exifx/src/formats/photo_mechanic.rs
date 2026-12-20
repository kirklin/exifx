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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::out::OutFile;
    use crate::engine::raf::Raf;
    use crate::formats::testing::tags;

    #[test]
    fn trailer() {
        let data = b"\x1c\x02\xd8\0\x011\x1c\x02\xd9\0\x05abc d";
        let trailer = [&data[..], &(data.len() as u32).to_be_bytes(), b"cbipcbbl"].concat();
        let raf = Raf::from_data([b"image", &trailer[..], b"zz"].concat());
        let mut et = ExifTool::new();
        let mut dir = DirInfo { offset: Some(2), ..DirInfo::from_raf(&raf) };
        assert_eq!(process_photo_mechanic(&mut et, &mut dir), 1);
        assert_eq!((dir.data_pos, dir.dir_len), (Some(5), Some(trailer.len() as i64)));
        assert_eq!(tags(&et), ["PhotoMechanic:Rotation=1", "PhotoMechanic:CropLeft=abc d"]);
        // delete it
        let out = OutFile::mem();
        dir.out_file = Some(out.clone());
        et.w.del_group.insert("PhotoMechanic".into(), 1);
        assert_eq!(process_photo_mechanic(&mut et, &mut dir), 1);
        assert_eq!((out.data().len(), et.w.changed), (0, 1));
    }

    #[test]
    fn errors() {
        for (data, warning) in [
            (&b"\0\0\0\x08cbipcbbl"[..], Some("ExifTool:Warning=Bad PhotoMechanic trailer")),
            (b"\xff\0\0\x01cbipcbbl", Some("ExifTool:Warning=Bad PhotoMechanic trailer")),
            (b"\0\0\0\x01cbipcbbm", None),
            (b"cbipcbbl", None),
        ] {
            let mut et = ExifTool::new();
            assert_eq!(process_photo_mechanic(&mut et, &mut DirInfo::from_raf(&Raf::from_data(data))), 0);
            assert_eq!(tags(&et), Vec::from_iter(warning));
        }
    }
}
