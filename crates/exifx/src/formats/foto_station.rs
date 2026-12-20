// SPDX-License-Identifier: GPL-3.0-or-later
//! FotoWare FotoStation trailers (`FotoStation.pm`).

crate::subs! { "Image::ExifTool::FotoStation" =>
    // (this is also the WRITE_PROC so that the tags can be written, but the trailer is only
    // rewritten when trailers are processed)
    Both ProcessFotoStation = (|et, dir, _| process_foto_station(et, dir), |_, _, _| None);
}

use crate::engine::binary::{set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

/// Mark at the end of each record.
const SIGNATURE: u32 = 0xa1b2_c3d4;

/// A record of the trailer. It is followed by a footer with ID, size and signature.
struct Record {
    id: u16,
    data: PStr,
    footer: PStr,
    /// Position in the file.
    pos: i64,
}

/// Read/write FotoStation information in a file. Returns 1 on success, 0 if this file
/// didn't contain FotoStation information, -1 if there was a write error. Updates `data_pos`
/// to the start of the information and `dir_len` to the length of the trailer.
///
/// @perl Image::ExifTool::FotoStation::ProcessFotoStation
fn process_foto_station(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let tbl = table("FotoStation::Main");
    let deleting = et.w.del_group.get(&b"FotoStation"[..]).is_some_and(|n| *n != 0);
    let mut verbose = et.verbose() != 0;
    let mut result = 0;
    let mut len = 0;
    let mut new: Vec<u8> = Vec::new();
    dir.dir_len = Some(0); // initialize returned trailer length
    raf.seek(-dir.offset.unwrap_or(0), 2); // seek to specified offset from end of file

    // loop through FotoStation records, from the last one to the first
    while let Some(rec) = read_record(&raf) {
        let size = rec.data.len() as i64;
        // set variables returned in dir
        len += size + 10;
        dir.data_pos = Some(rec.pos);
        dir.dir_len = Some(len);
        if result == 0 {
            set_order(Order::Big); // necessary for the binary data
            result = 1; // we found a valid FotoStation trailer
        }
        if dir.out_file.is_none() {
            // print verbose trailer information
            if verbose || et.is_dump() {
                et.dump_trailer(&DirInfo {
                    data_pos: dir.data_pos,
                    dir_len: Some(size + 10),
                    dir_name: Some(format!("FotoStation_{}", rec.id).into()),
                    ..DirInfo::from_raf(&raf)
                });
            }
            // extract information for this tag
            let parms = Parms { data_pos: Some(rec.pos), ..Parms::at(&rec.data, 0, size) };
            et.handle_tag_with(tbl, i64::from(rec.id), rec.data, parms);
        } else if deleting {
            if verbose {
                et.options.text_out.write("  Deleting FotoStation trailer\n");
            }
            verbose = false; // no more verbose messages after this
            et.w.changed += 1;
        } else {
            // maintain original record order
            let rec = write_record(et, tbl, rec);
            new.splice(0..0, [rec.data, rec.footer].concat());
        }
    }
    // write the modified FotoStation trailer
    if let Some(out) = dir.out_file.as_ref().filter(|_| !new.is_empty()) {
        if !out.write(new) {
            result = -1;
        }
    }
    result
}

/// Read the record that ends at the current position, and go to the start of it.
fn read_record(raf: &crate::engine::raf::Raf) -> Option<Record> {
    // look for trailer signature
    if !raf.seek(-10, 1) {
        return None;
    }
    let footer = raf.read_exact(10)?;
    let int = |i: usize| u32::from_be_bytes([footer[i], footer[i + 1], footer[i + 2], footer[i + 3]]);
    let size = i64::from(int(2));
    if int(6) != SIGNATURE || size < 10 || !raf.seek(-size, 1) {
        return None;
    }
    let size = size - 10; // size of data only
    let data = raf.read_exact(size)?;
    raf.seek(-size, 1);
    Some(Record { id: u16::from_be_bytes([footer[0], footer[1]]), data, footer, pos: raf.tell() })
}

/// Change a record if there are new values for it.
fn write_record(et: &mut ExifTool, tbl: Table, rec: Record) -> Record {
    let Some(tag) = et.get_tag_info(tbl, i64::from(rec.id)) else { return rec };
    let mut new = None;
    if let Some(sub) = tag.sub_dir() {
        let mut dir = DirInfo {
            data_pos: Some(rec.pos),
            dir_name: Some(tag.name()),
            parent: Some("FotoStation".into()),
            ..DirInfo::from_data(&rec.data)
        };
        if let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) {
            new = et.write_directory(&mut dir, sub_table);
        }
    } else if let Some(nv) = et.get_new_value_hash(&tag, None) {
        if et.is_overwriting(&nv, None) > 0 {
            let val = et.get_new_value(&nv).as_ref().map(Sv::data).unwrap_or_default();
            if et.verbose() > 1 {
                let out = &et.options.text_out;
                let show = |sign: char, n: usize| {
                    if n > 0 {
                        out.write(format!("    {sign} FotoStation:{} ({n} bytes)\n", tag.name()));
                    }
                };
                show('-', rec.data.len());
                show('+', val.len());
            }
            et.w.changed += 1;
            new = Some(val);
        }
    }
    let Some(data) = new else { return rec };
    // note: length may be 0 here, but we write the empty record anyway
    let size = data.len() as u32 + 10;
    let footer = [&rec.footer[..2], &size.to_be_bytes(), &SIGNATURE.to_be_bytes()].concat().into();
    Record { data, footer, ..rec }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::out::OutFile;
    use crate::engine::raf::Raf;

    fn record(id: u16, data: &[u8]) -> Vec<u8> {
        let size = data.len() as u32 + 10;
        [data, &id.to_be_bytes(), &size.to_be_bytes(), &SIGNATURE.to_be_bytes()].concat()
    }

    #[test]
    fn records() {
        let soft_edit: Vec<u8> = [640i32, 480, 3, 72000, 27000].iter().flat_map(|n| n.to_be_bytes()).collect();
        let trailer = [record(2, &soft_edit), record(9, b"unknown")].concat();
        let file = [&b"image"[..], &trailer, b"123"].concat();
        let raf = Raf::from_data(file);
        let mut et = ExifTool::new();
        let mut dir = DirInfo { offset: Some(3), ..DirInfo::from_raf(&raf) };
        assert_eq!(process_foto_station(&mut et, &mut dir), 1);
        assert_eq!((dir.data_pos, dir.dir_len), (Some(5), Some(trailer.len() as i64)));
        // nothing changes without new values
        let out = OutFile::mem();
        dir.out_file = Some(out.clone());
        assert_eq!(process_foto_station(&mut et, &mut dir), 1);
        assert_eq!(out.data(), trailer[..]);
        assert_eq!(et.w.changed, 0);
        // delete it
        et.w.del_group.insert("FotoStation".into(), 1);
        out.take();
        assert_eq!(process_foto_station(&mut et, &mut dir), 1);
        assert!(out.data().is_empty());
        assert_eq!(et.w.changed, 2);
    }
}
