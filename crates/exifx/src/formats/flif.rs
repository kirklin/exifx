// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `FLIF.pm`: reading and writing FLIF (Free Lossless Image Format) images.

use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{SubDir, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::eval::Vars;
use crate::perl::num::warn_undef_var;
use crate::perl::zlib::{raw_deflate, raw_inflate};
use crate::perl::{PStr, Sv};
use crate::write::writer::copy_block;

crate::subs! { "Image::ExifTool::FLIF" =>
    Process ProcessFLIF = process_flif;
    Process WriteFLIF = write_flif;
}

/// Read a variable-length integer. `None` at the end of the file or if it is too long.
///
/// @perl Image::ExifTool::FLIF::GetVarInt
fn get_var_int(raf: &Raf) -> Option<u64> {
    let mut val = 0u64;
    for _ in 0..=9 {
        let byte = *raf.read(1).first()?;
        val |= u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some(val);
        }
        val <<= 7;
    }
    None
}

/// Make a variable-length integer.
///
/// @perl Image::ExifTool::FLIF::SetVarInt
fn set_var_int(mut val: u64) -> Vec<u8> {
    let mut buff = vec![(val & 0x7f) as u8];
    while val >> 7 != 0 {
        val >>= 7;
        buff.push((val & 0x7f) as u8 | 0x80);
    }
    buff.reverse();
    buff
}

/// Read the header: type, depth, width, height and number of frames (animations only).
/// Values that can't be read are undef. `None` if this isn't a FLIF file.
///
/// @perl Image::ExifTool::FLIF::ReadFLIFHeader
fn read_flif_header(raf: &Raf) -> Option<Vec<Sv>> {
    // verify this is a valid FLIF file
    let start = raf.read_exact(6)?;
    let (kind, depth) = match start.strip_prefix(b"FLIF")? {
        [k @ b'0'..=0x6f, d @ b'0'..=b'2'] => (*k, *d),
        _ => return None,
    };
    // decode header information ("FLIF" chunk)
    let int = |add: u64| get_var_int(raf).map_or(Sv::Undef, |v| Sv::uint(v.wrapping_add(add)));
    let mut vals = vec![Sv::str(&[kind]), Sv::str(&[depth]), int(1), int(1)];
    if kind > b'H' {
        vals.push(int(2)); // frames
    }
    vals.last().is_some_and(Sv::is_defined).then_some(vals)
}

/// Extract information from a FLIF file.
///
/// @perl Image::ExifTool::FLIF::ProcessFLIF
fn process_flif(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid FLIF file and read the header
    let Some(vals) = read_flif_header(&raf) else { return 0 };
    et.set_file_type();
    let table = table("FLIF::Main");

    // save the header information
    et.vprint(0, "FLIF header:\n");
    for (tag, val) in (0..).zip(vals.into_iter().take_while(Sv::is_defined)) {
        et.handle_tag(table, tag, val);
    }

    // loop through the FLIF chunks
    loop {
        let Some(tag) = raf.read_exact(4) else {
            et.warn("Unexpected EOF");
            break;
        };
        // all done if we arrived at the image chunk
        if tag[0] < 32 {
            et.handle_tag(table, 5, i64::from(tag[0]));
            break;
        }
        let size = get_var_int(&raf);
        let text = size.map_or(String::new(), |n| n.to_string());
        if size.is_none() && et.options.verbose.truthy() {
            warn_undef_var("$size", "concatenation (.) or string");
        }
        et.vprint(0, [b"FLIF ", &tag[..], format!(" ({text} bytes):\n").as_bytes()].concat());
        let is_known = table.contains(&tag);
        let has_size = size.is_some();
        if !has_size {
            warn_no_size(is_known, raf.is_mem() || raf.is_pipe());
        }
        let size = size.map_or(0, |n| n as i64);
        if !is_known {
            if !raf.seek(size, 1) {
                et.warn("Seek error");
                break;
            }
            continue;
        }
        let Some(buff) = raf.read_exact(size) else {
            et.warn(format!("Truncated FLIF {tag} chunk"));
            break;
        };
        if et.verbose() > 2 {
            if !has_size {
                warn_undef_var("$size", "subtraction (-)");
            }
            et.verbose_dump(&buff, DumpOpts { addr: Some(raf.tell() - size), ..DumpOpts::default() });
        }
        // inflate the compressed data
        let Some(data) = raw_inflate(&buff).map(PStr::from) else {
            et.warn(format!("Error inflating FLIF {tag} chunk"));
            continue;
        };
        let parms = Parms { extra: Some(" inflated".into()), ..Parms::at(&data, 0, data.len() as i64) };
        et.handle_tag_with(table, &tag, &data, parms);
    }
    1
}

/// The messages of Perl if a chunk without a valid size is read or skipped.
fn warn_no_size(is_read: bool, is_buffered: bool) {
    let messages: &[(&str, &str)] = match (is_read, is_buffered) {
        (true, false) => &[("$len", "bitwise and (&)"), ("$len", "read"), ("$size", "numeric eq (==)")],
        (true, true) => &[
            ("$len", "bitwise and (&)"),
            ("$len", "addition (+)"),
            ("$len", "numeric le (<=)"),
            ("$rtnVal", "substr"),
            ("$rtnVal", "addition (+)"),
            ("$size", "numeric eq (==)"),
            ("", "numeric eq (==)"),
        ],
        (false, false) => &[("$num", "seek")],
        (false, true) => &[("$num", "addition (+)")],
    };
    messages.iter().for_each(|(name, op)| warn_undef_var(name, op));
}

/// Rewrite a FLIF image with the new metadata. Returns -1 if there was a write error.
///
/// @perl Image::ExifTool::FLIF::WriteFLIF
fn write_flif(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
    // verify FLIF header and copy it to the output file
    if read_flif_header(&raf).is_none() {
        return 0;
    }
    let len = raf.tell();
    let Some(header) = raf.read_at(0, len) else { return 0 };
    if !out.write(&header) {
        return -1;
    }
    if let Some(map) = pdata!("FLIF.pm/flifMap").to_sv().as_hash() {
        et.init_write_dirs_map(&map, None, None);
    }
    match write_chunks(et, &raf, &out) {
        Ok(()) => 1,
        Err(WriteError) => -1,
    }
}

/// The output file can't be written.
struct WriteError;

fn put(out: &OutFile, data: &[u8]) -> Result<(), WriteError> {
    out.write(data).then_some(()).ok_or(WriteError)
}

/// Copy the chunks, changing those that contain metadata to be edited and adding new ones.
fn write_chunks(et: &mut ExifTool, raf: &Raf, out: &OutFile) -> Result<(), WriteError> {
    let table = table("FLIF::Main");
    let mut done: Vec<PStr> = Vec::new();

    // loop through the FLIF chunks until we hit the start of image (no more metadata)
    let soi = loop {
        let Some(tag) = raf.read_exact(4) else {
            et.error("Unexpected EOF");
            return Ok(());
        };
        if tag[0] < b' ' {
            break tag;
        }
        let size = get_var_int(raf); // read the data size
        let has_size = size.is_some();
        let size = size.unwrap_or(0);
        match edited_directory(et, table, &tag) {
            Some((info, sub)) => {
                if !has_size {
                    warn_no_size(true, raf.is_mem() || raf.is_pipe());
                }
                let Some(buff) = raf.read_exact(size as i64) else {
                    et.error(format!("Truncated FLIF {tag} chunk"));
                    return Ok(());
                };
                if !rewrite_chunk(et, out, &tag, &info, &sub, buff)? {
                    return Ok(());
                }
                done.push(tag); // prevent adding this back again later
            }
            None => {
                if !has_size {
                    ["bitwise and (&)", "right bitshift (>>)"].into_iter().for_each(|op| warn_undef_var("$val", op));
                    warn_undef_var("$size", "numeric gt (>)");
                }
                put(out, &[&tag[..], &set_var_int(size)].concat())?;
                copy_block(raf, out, size as i64).map_err(|_| WriteError)?;
            }
        }
    };
    // create metadata from scratch
    for tag in ["eXif", "eXmp", "iCCP"] {
        let add = table.info(tag).is_some_and(|t| et.w.add_dirs.contains_key(&t.name()));
        if !add || done.iter().any(|t| *t == tag) {
            continue;
        }
        if let Some((info, sub)) = edited_directory(et, table, &tag.into()) {
            if !rewrite_chunk(et, out, &tag.into(), &info, &sub, PStr::EMPTY)? {
                return Ok(());
            }
        }
    }
    // finish copying file (no more metadata to add)
    put(out, &soi)?;
    loop {
        let buff = raf.read(65536);
        if buff.is_empty() {
            return Ok(());
        }
        put(out, &buff)?;
    }
}

/// Definition of a chunk if it contains a directory that must be edited.
fn edited_directory(et: &mut ExifTool, table: Table, tag: &PStr) -> Option<(TagRef, SubDir)> {
    let info = et.get_tag_info(table, tag)?;
    let sub = info.sub_dir()?;
    et.w.edits_dir(info.name()).then(|| (info, (*sub).clone()))
}

/// Write a chunk with new contents, or leave it out if it is empty. False if there was an
/// error that ends writing.
fn rewrite_chunk(
    et: &mut ExifTool,
    out: &OutFile,
    tag: &PStr,
    info: &TagRef,
    sub: &SubDir,
    mut buff: PStr,
) -> Result<bool, WriteError> {
    // (no need to inflate if creating from scratch)
    let inflated = if buff.is_empty() { Some(Vec::new()) } else { raw_inflate(&buff) };
    let Some(data) = inflated.map(PStr::from) else {
        et.error(format!("Error inflating FLIF {tag} chunk"));
        return Ok(false);
    };
    let start = sub.start.as_ref().filter(|_| !data.is_empty()).map(|e| et.eval_int(e, &mut Vars::new()));
    let mut dir = DirInfo {
        dir_name: Some(info.name()),
        data_pt: Some(data),
        dir_start: start,
        ..DirInfo::default()
    }
    .with("ReadOnly", 1); // (used only by WriteXMP)
    let sub_table = sub.tag_table.as_ref().and_then(get_tag_table).unwrap_or_else(|| table("FLIF::Main"));
    if let Some(new) = et.write_directory_with(&mut dir, sub_table, sub.write_proc.as_ref()) {
        if new.is_empty() {
            return Ok(true); // (delete directory if length is zero)
        }
        // (add back header if necessary)
        buff = raw_deflate(&[&sub.get("Header").to_pstr()[..], &new].concat()).into();
    }
    put(out, &[&tag[..], &set_var_int(buff.len() as u64), &buff].concat())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_length_integers() {
        for (n, hex) in [
            (0, &[0u8][..]),
            (127, &[0x7f]),
            (128, &[0x81, 0]),
            (16383, &[0xff, 0x7f]),
            (1_000_000, &[0xbd, 0x84, 0x40]),
        ] {
            assert_eq!(set_var_int(n), hex);
            assert_eq!(get_var_int(&Raf::from_data(hex)), Some(n));
        }
        assert_eq!(get_var_int(&Raf::from_data(b"\x81")), None);
        assert_eq!(get_var_int(&Raf::from_data([0x81; 20].to_vec())), None);
    }

    #[test]
    fn header() {
        let vals = |d: &[u8]| {
            let v = read_flif_header(&Raf::from_data(d))?;
            Some(v.iter().map(Sv::to_text).collect::<Vec<_>>().join(" "))
        };
        assert_eq!(vals(b"FLIF31\x00\x01").as_deref(), Some("3 1 1 2"));
        assert_eq!(vals(b"FLIFQ1\x00\x01\x05").as_deref(), Some("Q 1 1 2 7"));
        assert_eq!(vals(b"FLIFQ1\x00\x01"), None);
        assert_eq!(vals(b"FLIF39\x00\x01"), None);
    }
}
