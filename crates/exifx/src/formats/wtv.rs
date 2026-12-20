// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WTV.pm`: Windows recorded TV shows.

use crate::engine::binary::{get32s, get32u, get64u_sv, read_value, set_byte_order};
use crate::engine::charset::TextOrder;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{unpack1, PStr, Sv};
use crate::rx;

crate::subs! { "Image::ExifTool::WTV" =>
    Process ProcessMetadata = process_metadata;
    Process ProcessWTV = |et, dir, _| process_wtv(et, dir);
}

/// Before each metadata entry
const METADATA_GUID: [u8; 16] = *b"\x5a\xfe\xd7\x6d\xc8\x1d\x8f\x4a\x99\x22\xfa\xb1\x1c\x38\x14\x53";
/// Start of the file
const HEADER_GUID: [u8; 16] = *b"\xb7\xd8\x00\x20\x37\x49\xda\x11\xa6\x4e\x00\x07\xe9\x5e\xad\x8d";
/// Before each directory entry
const DIRECTORY_GUID: [u8; 16] = *b"\x92\xb7\x74\x91\x59\x70\x70\x44\x88\xdf\x06\x3b\x82\xcc\x21\x3d";

/// Read specified sectors from the file. Their numbers are at an offset in a sector table.
/// Returns `None` on error.
///
/// @perl Image::ExifTool::WTV::ReadSectors
fn read_sectors(raf: &Raf, sectors: &[u8], offset: usize, sector_size: i64) -> Option<PStr> {
    let mut data = Vec::new();
    for sector in sectors.get(offset..)?.as_chunks::<4>().0 {
        match get32u(sector, 0) {
            0xffff => return None, // (just in case)
            0 => break,            // a null marks the end of the sector table
            sector => {
                raf.seek(sector * sector_size, 0).then_some(())?;
                data.extend_from_slice(&raf.read_exact(sector_size)?);
            }
        }
    }
    (!data.is_empty()).then(|| data.into())
}

/// Tag ID from UTF-16 text.
fn tag_id(et: &mut ExifTool, name: &PStr) -> PStr {
    et.decode_to(name, Some("UTF16"), TextOrder::Current, Some("UTF8"), TextOrder::Current)
}

/// Process WTV metadata.
///
/// @perl Image::ExifTool::WTV::ProcessMetadata
fn process_metadata(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = 0;
    et.verbose_dir("WTV Metadata", None, Some(data.len() as i64));
    while pos + 0x18 < data.len() && data[pos..].starts_with(&METADATA_GUID) {
        let format = get32u(&data, pos + 0x10);
        let len = get32u(&data, pos + 0x14) as usize;
        pos += 0x18;
        let start = pos;
        let name_len = data[start..].as_chunks::<2>().0.iter().position(|ch| ch == b"\0\0");
        if name_len.is_none() {
            et.warn("Corrupt metadata directory");
        }
        let name_end = start + name_len.unwrap_or((data.len() - start) / 2) * 2;
        pos = if name_len.is_some() { name_end + 2 } else { name_end };
        let Some(dat) = data.get(pos..pos + len).map(PStr::from) else { break };
        let tag = tag_id(et, &data.slice(start..name_end));
        // add tag if not already there
        if !table.is_true(&(&tag).into()) {
            let name = rx!(r"^(WTV_Metadata_)?WM/(WMRV)?").replace(&tag, |_| PStr::EMPTY);
            let name = name.unwrap_or_else(|| tag.clone());
            let info = if name.truthy() { TagInfo::new(name.clone()) } else { TagInfo::default() };
            add_tag_to_table(table, &tag, info, false);
            et.vprint(0, [et.indent.as_bytes(), b"[adding WTV:", &name[..], b"]\n"].concat());
        }
        let val: Sv = match format {
            0 | 3 => read_value(&dat, 0, "int32s", Some(1), None), // int32u or boolean32
            1 => et.decode(&dat, "UTF16").into(),                  // string
            6 => unpack1("H*", &dat),                              // GUID
            // int64u (date/time values use this)
            4 if dat.len() >= 8 => get64u_sv(&dat, 0),
            4 => read_value(&dat, 0, "int32u", Some(1), None),
            _ => dat.clone().into(),
        };
        let is_known = matches!(format, 0 | 1 | 3 | 4 | 6);
        let format = if is_known { format!("format {format}") } else { format!("format Unknown({format})") };
        let parms = Parms { format: Some(format.into()), size: Some(dat.len() as i64), ..Parms::default() };
        et.handle_tag_with(table, &tag, val, parms);
        et.verbose_dump(&dat, DumpOpts::default());
        pos += len;
    }
    1
}

/// Extract information from a WTV video.
///
/// @perl Image::ExifTool::WTV::ProcessWTV
fn process_wtv(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid WTV file
    let Some(head) = raf.read_exact(0x60).filter(|head| head.starts_with(&HEADER_GUID)) else { return 0 };
    et.set_file_type();
    set_byte_order("II");
    // 0x28 - int32u: sector size? (=0x1000) (PH NC)
    // 0x38 - int32u: sector number for main WTV directory (PH assume this is a sector table, NC)
    // 0x58 - int32u: total number of sectors in file
    // in case I'm wrong about this, constrain sector size to
    // either 0x1000 (standard) or 0x100 (ExifTool test file) - PH
    let sector_size = if get32u(&head, 0x28) == 0x100 { 0x100 } else { 0x1000 };
    // read the WTV directory
    let Some(buff) = read_sectors(&raf, &head, 0x38, sector_size) else { return 0 };
    let table = table("WTV::Main");
    // parse the WTV directory
    et.verbose_dir("WTV", None, None);
    let mut pos = 0;
    while pos + 0x28 < buff.len() {
        if !buff[pos..].starts_with(&DIRECTORY_GUID) {
            if pos == 0 {
                et.warn("WTV directory wasn't at expected location");
            }
            break;
        }
        let len = get32u(&buff, pos + 0x10) as usize;
        let Some(entry) = buff.get(pos..pos + len).map(PStr::from) else { break };
        pos += len;
        let ptr = 0x28 + get32u(&entry, 0x20) as usize * 2;
        if ptr + 8 > len {
            et.warn("WTV directory error");
            break;
        }
        let name = entry.slice(0x28..ptr);
        let tag = tag_id(et, &name);
        let flag = get32u(&entry, ptr + 4);
        if et.options.verbose.truthy() {
            let sector = get32s(&entry, ptr);
            let sector = if sector < 0 { sector.to_string() } else { format!("0x{sector:x}") };
            et.vprint(1, [b"- Tag '", &tag[..], format!("' (sector={sector}, flag={flag})").as_bytes()].concat());
        }
        if !table.is_true(&(&tag).into()) || !matches!(flag, 0 | 1) {
            continue;
        }
        let Some(mut data) = read_sectors(&raf, &entry[ptr..ptr + 4], 0, sector_size) else { break };
        // read sectors from table if necessary (flag=1 indicates a sector table)
        if flag == 1 {
            let Some(sectors) = read_sectors(&raf, &data, 0, sector_size) else {
                et.warn([b"Error fetching data for ", &tag[..]].concat());
                continue;
            };
            data = sectors;
        }
        et.handle_tag(table, &tag, data);
    }
    1
}
