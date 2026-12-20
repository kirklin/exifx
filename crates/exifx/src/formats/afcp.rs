// SPDX-License-Identifier: GPL-3.0-or-later
//! AFCP trailers of JPEG and TIFF images (`AFCP.pm`).
//!
//! AFCP is a specification which allows meta information (including IPTC) to be appended to
//! the end of a file. It uses absolute offsets to specify data locations, so they are wrong
//! if the length of the file changes. The offsets are fixed here when that happened.

crate::subs! { "Image::ExifTool::AFCP" =>
    Process ProcessAFCP = |et, dir, _| process_afcp(et, dir);
}

use crate::engine::binary::{get16u, get32u, set16, set32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::pstr::substr_from;
use crate::perl::{PStr, Regex};
use crate::rx;
use crate::write::fixup::{Fixup, FixupRef};

/// Header of an AFCP trailer that was found.
struct Header {
    /// It starts with "AXS!" or "AXS*" for the two byte orders.
    name: &'static [u8],
    /// The first 12 bytes.
    data: PStr,
    /// Pointers in the trailer are relative to this position. It is 0 if they are correct.
    fix: i64,
}

/// Read/write AFCP information in a file. Set the "ScanForTrailer" entry of `dir` to scan
/// from the current position for AFCP.
///
/// Returns 1 on success, 0 if this file didn't contain AFCP information, -1 on write error
/// or if the offsets were incorrect on reading. Updates `data_pos` to point to the actual
/// AFCP start, `dir_len`, and `fixup` when writing.
///
/// @perl Image::ExifTool::AFCP::ProcessAFCP
fn process_afcp(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let start_pos = raf.tell();
    // look for AXS trailer
    if !raf.seek(-12 - dir.offset.unwrap_or(0), 2) {
        return 0;
    }
    let Some(footer) = raf.read_exact(12) else { return 0 };
    let (name, order): (&[u8], _) = match &footer[..4] {
        b"AXS!" => (b"AXS!", Order::Big),
        b"AXS*" => (b"AXS*", Order::Little),
        _ => return 0,
    };
    set_order(order);
    let end = raf.tell();
    let start = get32u(&footer, 4);
    let Some(header) = find_header(&raf, name, start, start_pos, dir.flag("ScanForTrailer")) else { return -1 };

    // set variables returned in dir
    dir.data_pos = Some(start + header.fix); // actual start position
    dir.dir_len = Some(end - (start + header.fix));

    let verbose = et.verbose();
    if dir.out_file.is_none() {
        if verbose != 0 || et.is_dump() {
            et.dump_trailer(dir);
        }
    } else if et.w.del_group.get(&b"AFCP"[..]).is_some_and(|n| *n != 0) {
        // allow all AFCP information to be deleted
        if verbose != 0 {
            et.options.text_out.write("  Deleting AFCP\n");
        }
        et.w.changed += 1;
        return 1;
    } else if dir.fixup.is_none() {
        dir.fixup = Some(Fixup::new());
    }
    // read AFCP directory data
    let Some(entries) = raf.read_exact(12 * get16u(&header.data, 6)) else {
        et.error_minor("Error reading AFCP directory", true);
        return 1;
    };
    if verbose > 2 && dir.out_file.is_none() {
        let data = [&header.data[..], &entries].concat();
        et.options.text_out.write("  AFCP Directory:\n");
        et.verbose_dump(&data, DumpOpts { addr: dir.data_pos, width: 12, ..DumpOpts::default() });
    }
    if header.fix != 0 {
        et.warn_minor(format!("Adjusted AFCP offsets by {}", header.fix), 1);
    }
    match (dir.out_file.clone(), dir.fixup.clone()) {
        (Some(out), Some(fixup)) => write_entries(et, &raf, &header, &entries, &out, &fixup),
        _ => {
            read_entries(et, &raf, &header, &entries);
            1
        }
    }
}

/// Find the header that starts at `start` according to the footer. If it isn't there, look
/// for it from `scan_from` if allowed.
fn find_header(raf: &Raf, name: &'static [u8], start: i64, scan_from: i64, scan: bool) -> Option<Header> {
    // (in ExifTool the header is a regular expression, so there is no "*" at the end of
    // little-endian headers, and scanning for them finds the byte before)
    let re: &Regex = if name == b"AXS!" { rx!(r"AXS!") } else { rx!(r"AXS*") };
    let read = || raf.read_exact(12).filter(|b| re.captures(b).is_some_and(|c| c.start() == 0));
    if raf.seek(start, 0) {
        if let Some(data) = read() {
            return Some(Header { name, data, fix: 0 });
        }
    }
    // look for start of AXS trailer if 'ScanForTrailer'
    if !scan || !raf.seek(scan_from, 0) {
        return None;
    }
    let mut actual = scan_from;
    // first look for header right at current position
    let mut buff = raf.read(12);
    if buff.len() == 12 && re.captures(&buff).is_some_and(|c| c.start() == 0) {
        return Some(Header { name, data: buff, fix: actual - start });
    }
    // scan for AXS header (could be after preview image)
    loop {
        let next = raf.read(65536);
        if next.is_empty() {
            return None;
        }
        buff = [&buff[..], &next].concat().into();
        if let Some(c) = re.captures(&buff) {
            actual += c.end() as i64 - 4;
            break; // ok, now go back and re-read header
        }
        let keep: PStr = substr_from(&next, -3).into(); // only need last 3 bytes for next test
        actual += (buff.len() - keep.len()) as i64;
        buff = keep;
    }
    raf.seek(actual, 0); // seek to start of AFCP
    read().map(|data| Header { name, data, fix: actual - start })
}

/// Extract the information from the AFCP directory.
fn read_entries(et: &mut ExifTool, raf: &Raf, header: &Header, entries: &PStr) {
    let tbl = table("AFCP::Main");
    for (index, entry) in entries.as_chunks::<12>().0.iter().enumerate() {
        let (tag, size, offset) = (PStr::from(&entry[..4]), get32u(entry, 4), get32u(entry, 8));
        let Some(data) = read_entry(et, raf, size, offset + header.fix) else { break };
        let parms = Parms {
            index: Some(index as i64),
            data_pos: Some(offset + header.fix),
            ..Parms::at(&data, 0, size)
        };
        et.handle_tag_with(tbl, tag, data, parms);
    }
}

/// Read the data of an entry. There is a warning if this isn't possible.
fn read_entry(et: &mut ExifTool, raf: &Raf, size: i64, pos: i64) -> Option<PStr> {
    let data = if size < 0x8000_0000 && raf.seek(pos, 0) { raf.read_exact(size) } else { None };
    if data.is_none() {
        et.warn("Bad AFCP directory");
    }
    data
}

/// Rewrite the trailer with the new values of its tags. Returns -1 if there was an error.
fn write_entries(
    et: &mut ExifTool,
    raf: &Raf,
    header: &Header,
    entries: &PStr,
    out: &OutFile,
    fixup: &FixupRef,
) -> i64 {
    let tbl = table("AFCP::Main");
    let mut result = 1;
    let (mut dir_buff, mut val_buff) = (Vec::new(), Vec::new());
    for entry in entries.as_chunks::<12>().0 {
        let (tag, size, offset) = (PStr::from(&entry[..4]), get32u(entry, 4), get32u(entry, 8));
        let Some(mut data) = read_entry(et, raf, size, offset + header.fix) else {
            result = -1;
            break;
        };
        // rewrite this information
        let sub_dir = et.get_tag_info(tbl, &tag).and_then(|t| t.sub_dir());
        if let Some(sub_table) = sub_dir.and_then(|s| s.tag_table.as_ref().and_then(get_tag_table)) {
            let mut sub = DirInfo {
                data_pos: Some(offset + header.fix),
                parent: Some("AFCP".into()),
                ..DirInfo::from_data(&data)
            };
            if let Some(new) = et.write_directory(&mut sub, sub_table) {
                data = new;
            }
        }
        fixup.add(dir_buff.len() as i64 + 8);
        dir_buff.extend_from_slice(&tag);
        dir_buff.extend(set32(data.len() as i64));
        dir_buff.extend(set32(val_buff.len() as i64));
        val_buff.extend_from_slice(&data);
    }
    if dir_buff.is_empty() {
        return result;
    }
    let out_pos = out.tell(); // get current outfile position
    // apply fixup to directory pointers
    let val_pos = out_pos + 12; // start of value data
    fixup.add_shift(val_pos + dir_buff.len() as i64);
    fixup.apply(&mut dir_buff);
    // write the AFCP header, directory, value data and EOF record (with zero checksums)
    let data = [
        header.name,
        &header.data[4..6], // version number
        &set16(dir_buff.len() as i64 / 12),
        &set32(0),
        &dir_buff,
        &val_buff,
        header.name,
        &set32(out_pos),
        &set32(0),
    ];
    if !out.write(data.concat()) {
        result = -1;
    }
    // complete fixup so the calling routine can apply further shifts
    fixup.add((dir_buff.len() + val_buff.len()) as i64 + 4);
    fixup.add_start(val_pos);
    fixup.add_shift(-val_pos);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trailer with a text and a thumbnail that starts at `pos`.
    fn trailer(pos: i64) -> Vec<u8> {
        set_order(Order::Big);
        let start = pos + 12 + 24;
        let mut d = b"AXS!\x01\0\0\x02\0\0\0\0".to_vec();
        for (tag, len, pos) in [(b"TEXT", 5, start), (b"Nail", 26, start + 5)] {
            d.extend_from_slice(tag);
            d.extend(set32(len));
            d.extend(set32(pos));
        }
        d.extend_from_slice(b"hello0123456789abcdefgh\xff\xd8\xff\xdb1234AXS!");
        d.extend(set32(pos));
        d.extend(set32(0));
        d
    }

    fn read(file: Vec<u8>, dir: DirInfo) -> (i64, DirInfo, ExifTool) {
        let mut et = ExifTool::new();
        let raf = Raf::from_data(file);
        raf.seek(2, 0);
        let mut dir = DirInfo { raf: Some(raf), ..dir };
        let result = process_afcp(&mut et, &mut dir);
        (result, dir, et)
    }

    #[test]
    #[ignore = "regular expressions aren't implemented yet"]
    fn read_trailer() {
        let mut file = b"0123456789".to_vec();
        file.extend(trailer(10));
        let (result, dir, et) = read(file, DirInfo::default());
        assert_eq!(result, 1);
        assert_eq!((dir.data_pos, dir.dir_len), (Some(10), Some(79)));
        assert_eq!(et.raw_value("Text").to_pstr(), "hello");
        assert!(et.raw_value("Warning").is_undef());
    }

    #[test]
    #[ignore = "regular expressions aren't implemented yet"]
    fn wrong_offsets() {
        let mut file = b"0123456789".to_vec();
        file.extend(trailer(8));
        assert_eq!(read(file.clone(), DirInfo::default()).0, -1);
        let (result, dir, et) = read(file, DirInfo::default().with("ScanForTrailer", 1));
        assert_eq!(result, 1);
        assert_eq!((dir.data_pos, dir.dir_len), (Some(10), Some(79)));
        assert_eq!(et.raw_value("Text").to_pstr(), "hello");
        assert_eq!(et.raw_value("Warning").to_pstr(), "[minor] Adjusted AFCP offsets by 2");
    }

    #[test]
    #[ignore = "regular expressions aren't implemented yet"]
    fn rewrite_trailer() {
        let mut file = b"0123456789".to_vec();
        file.extend(trailer(10));
        let out = OutFile::mem();
        out.write("0123");
        let (result, dir, _) = read(file, DirInfo { out_file: Some(out.clone()), ..DirInfo::default() });
        assert_eq!(result, 1);
        let mut new = out.data().to_vec();
        assert_eq!(new[4..], trailer(4)[..]);
        // move it to another position
        let fixup = dir.fixup.unwrap();
        fixup.add_shift(6);
        fixup.apply(&mut new);
        assert_eq!(new[4..], trailer(10)[..]);
    }
}
