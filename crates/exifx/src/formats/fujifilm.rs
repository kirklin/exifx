// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `FujiFilm.pm`.

use crate::engine::binary::{be16, be32, byte_order, get16u, get32u, get64u, put32, read_value, set_byte_order, set_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{pstr, PStr, Sv};
use crate::{pcat, pdata, rx};

// ---- maker notes -----------------------------------------------------------------

/// Decode FujiFilm face recognition information.
///
/// @perl Image::ExifTool::FujiFilm::ProcessFaceRec
fn process_face_rec(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let data_pos = dir.pos() + dir.base();
    let start = dir.start();
    let end = start + dir.len();
    et.verbose_dir("FaceRecInfo", None, None);
    let mut pos = start;
    for i in 1.. {
        if pos + 8 > end {
            break;
        }
        let offset = get32u(&data, pos) + start;
        let len = get32u(&data, pos + 4);
        if offset > end || offset + len > end || len < 62 {
            break;
        }
        // values observed for each offset (always zero if not listed):
        // 0=5; 3=1; 4=4; 6=1; 10-13=numbers(constant for a given registered face)
        // 15=16; 16=3; 18=1; 22=nameLen; 26=1; 27=16; 28=7; 30-33=nameLen(int32u)
        // 34-37=nameOffset(int32u); 38=32; 39=16; 40=4; 42=1; 46=0,2,4,8(category)
        // 50=33; 51=16; 52=7; 54-57=dateLen(int32u); 58-61=dateOffset(int32u)
        let text = |pos: i64| {
            let n = get32u(&data, pos);
            let p = get32u(&data, pos + 4) + start;
            (p + n <= end).then(|| (data.substr(p, n), Parms { data_pos: Some(data_pos), ..Parms::at(&data, p, n) }))
        };
        let Some((name, p)) = text(offset + 30) else { break };
        et.handle_tag_with(tags, &format!("Face{i}Name")[..], name, p);
        let Some((date, p)) = text(offset + 54) else { break };
        // (the month is repeated instead of the day)
        let date = rx!(r"(\d{4})(\d{2})(\d{2})")
            .replace(&date, |m| format!("{}:{}:{}", m.text(1), m.text(2), m.text(2)).into())
            .unwrap_or(date);
        et.handle_tag_with(tags, &format!("Face{i}Birthday")[..], date, p);
        let p = Parms { data_pos: Some(data_pos), ..Parms::at(&data, offset + 46, 1) };
        et.handle_tag_with(tags, &format!("Face{i}Category")[..], Sv::Undef, p);
        pos += 8;
    }
    1
}

// ---- RAF files ---------------------------------------------------------------------

/// Get information from a FujiFilm RAF directory.
///
/// @perl Image::ExifTool::FujiFilm::ProcessFujiDir
fn process_fuji_dir(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    if !raf.seek(dir.start(), 0) {
        return 0;
    }
    let count = raf.read(4);
    let entries = be32(&count, 0);
    if count.is_empty() || entries >= 256 {
        return 0;
    }
    et.verbose_dir("Fuji", Some(entries), None);
    set_byte_order("MM");
    let mut pos = dir.start() + 4;
    for index in 0..entries {
        let entry = raf.read(4);
        if entry.is_empty() {
            return 0;
        }
        pos += 4;
        let (id, len) = (be16(&entry, 0), be16(&entry, 2));
        let data = raf.read(len);
        if data.is_empty() {
            return 0;
        }
        let tag = et.get_tag_info(tags, id);
        let val = match tag.as_ref().and_then(|t| Some((t.format()?, t.count()))) {
            Some((format, count)) => {
                let val = read_value(&data, 0, &format, count, Some(len));
                if val.is_undef() {
                    continue; // (as in the original, the position isn't updated)
                }
                val
            }
            // interpret unknown 4-byte values as int32u (there is no value at the end of the file)
            None if len == 4 && data.len() < 4 => Sv::Undef,
            None if len == 4 => get32u(&data, 0).into(),
            // treat other unknown values as binary data
            None => Sv::bin(data.clone()),
        };
        let p = Parms { index: Some(index), data_pos: Some(pos), tag_info: tag, ..Parms::first(&data, Some(len)) };
        et.handle_tag_with(tags, id, val, p);
        pos += len;
    }
    1
}

/// Get information from a FujiFilm M-RAW header.
///
/// @perl Image::ExifTool::FujiFilm::ProcessMRAW
fn process_mraw(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    if et.doc_num.truthy() {
        return 1;
    }
    let data = dir.data();
    let data_len = data.len() as i64;
    if data_len < 44 {
        et.warn("Short M-RAW header");
        return 0;
    }
    if !data.starts_with(b"FUJIFILMM-RAW  ") {
        et.warn("Bad M-RAW header");
        return 0;
    }
    et.verbose_dir(pcat!["M-RAW ", data.substr(16, 4)], None, Some(data_len));
    set_byte_order("MM");
    let size = get16u(&data, 40); // (these are just a guess - PH)
    let entries = get16u(&data, 42);
    let mut pos = 44;
    for n in 0.. {
        let end = pos + 16 + size;
        if end > data_len {
            break;
        }
        let (raf_start, raf_len) = (get64u(&data, pos), get64u(&data, pos + 8));
        pos += 16; // skip offset/size fields
        if pos > 60 {
            et.next_doc();
        }
        et.vprint(0, format!("{}(Raw image {n} parameters: {size} bytes, {entries} entries)\n", et.indent));
        for _ in 0..entries {
            if pos + 4 > end {
                break;
            }
            let (id, size) = (get16u(&data, pos), get16u(&data, pos + 2));
            pos += 4;
            if pos + size > end {
                break;
            }
            let p = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, size) };
            et.handle_tag_with(tags, id, Sv::Undef, p);
            pos += size;
        }
        if raf_start != 0 && et.options.extract_embedded.truthy() {
            let msg = format!("{}(RAW image {n} data: Start=0x{raf_start:x}, Length=0x{raf_len:x})\n", et.indent);
            et.vprint(0, msg);
            let Some(raf) = et.raf.clone() else { break };
            let (tell, order, width) = (raf.tell(), byte_order(), et.get("FujiWidth"));
            let depth = et.int("FujiDepth");
            // (the first image of a damaged file may contain itself)
            if depth > 5 || !raf.seek(raf_start, 0) {
                continue;
            }
            et.set("FujiDepth", depth + 1);
            process_raf(et, &mut DirInfo { base: Some(raf_start), ..DirInfo::from_raf(&raf) });
            et.set("FujiDepth", depth);
            et.set("FujiWidth", width);
            set_order(order);
            raf.seek(tell, 0);
        }
    }
    et.doc_num = Sv::Undef;
    1
}

/// Start and length in two big-endian int32u.
fn location(data: &[u8], pos: i64) -> (i64, i64) {
    (be32(data, pos), be32(data, pos + 4))
}

/// Get information from a FujiFilm RAW file (RAF).
///
/// @perl Image::ExifTool::FujiFilm::ProcessRAF
pub fn process_raf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let base = dir.base();
    let Some(header) = raf.read_exact(0x70).filter(|d| d.starts_with(b"FUJIFILM")) else { return 0 };
    // get position and size of M-RAW header and jpeg preview
    let (_, mraw_len) = location(&header, 72);
    let (jpeg_pos, jpeg_len) = location(&header, 84);
    if jpeg_pos & 0x8000 != 0 {
        return 0;
    }
    let mut jpeg = None;
    if jpeg_pos != 0 {
        if !raf.seek(jpeg_pos + base, 0) {
            return 0;
        }
        jpeg = raf.read_exact(jpeg_len);
        if jpeg.is_none() {
            return 0;
        }
    }
    set_byte_order("MM");
    if !et.doc_num.truthy() {
        et.set_file_type();
    }
    let mut d = DirInfo {
        data_pt: Some(header),
        dir_name: Some("RAFHeader".into()),
        base: Some(base),
        ..DirInfo::default()
    };
    et.process_directory(&mut d, table("FujiFilm::RAFHeader"));

    // extract information from embedded JPEG
    if let Some(jpeg) = jpeg {
        let mut d = DirInfo { parent: Some("RAF".into()), ..DirInfo::from_raf(&Raf::from_data(jpeg.clone())) };
        et.base += jpeg_pos + base;
        let ok = et.process_jpeg(&mut d, None);
        et.base -= jpeg_pos + base;
        if ok != 0 {
            et.found_tag("PreviewImage", Sv::bin(jpeg));
        }
    }
    if !process_raf_directories(et, &raf, base, jpeg_pos, mraw_len) {
        et.warn("Possibly corrupt RAF information");
    }
    1
}

/// Extract information from Fuji RAF and TIFF directories. Returns false if there is a
/// problem.
fn process_raf_directories(et: &mut ExifTool, raf: &Raf, base: i64, jpeg_pos: i64, mraw_len: i64) -> bool {
    let mut ok = true;
    let numbered = |name: &str, n: i64| PStr::from(if n > 1 { format!("{name}{n}") } else { name.into() });
    let (mut raf_num, mut ifd_num) = (1, 1);
    for offset in [0x48, 0x5c, 0x64, 0x78, 0x80] {
        if jpeg_pos != 0 && offset >= jpeg_pos {
            break;
        }
        let entry = if raf.seek(offset + base, 0) { raf.read(8) } else { PStr::EMPTY };
        if entry.is_empty() {
            return false;
        }
        let (start, len) = location(&entry, 0);
        if start == 0 || entry.len() < 4 {
            continue;
        }
        let start = start + base;
        match offset {
            0x64 | 0x80 => {
                // parse FujiIFD directory
                et.set_group1 = Some(numbered("FujiIFD", ifd_num));
                let mut d = DirInfo { base: Some(start), ..DirInfo::from_raf(raf) };
                // this is TIFF-format data only for some models, so no warning if it fails
                if et.process_tiff(&mut d, Some(table("FujiFilm::IFD"))) == 0 {
                    // do hash of image data if necessary
                    if et.image_hash.is_some() && raf.seek(start, 0) {
                        et.image_data_hash(raf, Some(len), Some("raw"), false);
                    }
                }
                et.set_group1 = None;
                ifd_num += 1;
            }
            0x48 => {
                if let Some(v) = et.value.get_mut(&b"FileType"[..]) {
                    *v = [&v.to_pstr()[..], b" (M-RAW)"].concat().into();
                }
                match raf.seek(start, 0).then(|| raf.read_exact(mraw_len)).flatten() {
                    Some(data) => {
                        let mut d = DirInfo {
                            data_pt: Some(data),
                            data_pos: Some(start),
                            dir_name: Some("M-RAW".into()),
                            ..DirInfo::default()
                        };
                        et.process_directory(&mut d, table("FujiFilm::MRAW"));
                    }
                    None => {
                        et.warn("Error reading M-RAW header");
                    }
                }
            }
            _ => {
                // parse RAF directory
                et.set_group1 = Some(numbered("RAF", raf_num));
                let mut d = DirInfo { dir_start: Some(start), ..DirInfo::from_raf(raf) };
                if et.process_directory(&mut d, table("FujiFilm::RAF")) != 0 {
                    raf_num += 1;
                } else {
                    ok = false;
                }
                et.set_group1 = None;
            }
        }
    }
    ok
}

// ---- writing -------------------------------------------------------------------------

/// Header of a RAF file (including the M-RAW header) and the embedded JPEG image.
struct RafHeader {
    header: Vec<u8>,
    jpeg_pos: i64,
    jpeg: PStr,
}

/// Read what must be changed in a RAF file.
fn read_raf_header(raf: &Raf, header: PStr) -> Result<RafHeader, String> {
    let version = header.substr(0x3c, 4);
    // get position and size of M-RAW header
    let (mraw_pos, mraw_len) = location(&header, 72);
    // get the position and size of embedded JPEG
    let (jpeg_pos, jpeg_len) = location(&header, 84);
    // check to be sure the JPEG starts in the expected location
    if mraw_pos > 0x94 || jpeg_pos > 0x94 + mraw_len || jpeg_pos < 0x68 || jpeg_pos & 0x03 != 0 {
        return Err(format!("Unsupported or corrupted RAF image (version {version})"));
    }
    let read = |pos, len| if raf.seek(pos, 0) { raf.read_exact(len) } else { None };
    // read the embedded JPEG
    let jpeg = read(jpeg_pos, jpeg_len).ok_or("Error reading RAF meta information")?;
    let mut header = header.into_vec();
    if mraw_pos != 0 {
        if mraw_len != 0x11c {
            return Err("Unsupported M-RAW header (please submit sample for testing)".into());
        }
        // read M-RAW header and add to file header
        header.extend_from_slice(&read(mraw_pos, mraw_len).ok_or("Error reading M-RAW header")?);
        // verify that the 1st raw image offset is zero, and that the 1st raw image
        // length is the same as the 2nd raw image offset
        let word = |pos| pstr::substr(&header, pos, 8);
        if word(0xc0) != [0; 8] || word(0xc8) != word(0x110) {
            return Err("Unexpected layout of M-RAW header".into());
        }
    }
    Ok(RafHeader { header, jpeg_pos, jpeg })
}

/// Update the pointers in the header (0xcc and higher in the M-RAW header) if the data after
/// the JPEG image moves.
fn move_raf_pointers(header: &mut [u8], jpeg_pos: i64, diff: i64) -> Result<(), &'static str> {
    for offset in [0x5c, 0x64, 0x78, 0x80, 0xcc, 0x114, 0x164] {
        if offset >= jpeg_pos {
            break; // some versions have a short header
        }
        let old = get32u(&*header, offset);
        if old == 0 {
            continue; // don't update if pointer is zero
        }
        let new = old + diff;
        if u32::try_from(new).is_err() {
            if offset < 0xcc {
                return Err("Invalid offset in RAF header");
            }
            // assume values at 0xcc and greater are 8-byte integers (NC)
            // and adjust high word if necessary
            let high = get32u(&*header, offset - 4) + if new < 0 { -1 } else { 1 };
            if high < 0 {
                return Err("RAF header offset error");
            }
            put32(high, header, offset - 4);
        }
        put32(new & 0xffff_ffff, header, offset);
    }
    Ok(())
}

/// Write information to a FujiFilm RAW file (RAF). Returns 0 if this isn't a valid RAF file,
/// or -1 if there was a write error.
///
/// @perl Image::ExifTool::FujiFilm::WriteRAF
pub fn write_raf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
    let Some(header) = raf.read_exact(0x94).filter(|h| h.starts_with(b"FUJIFILM")) else { return 0 };
    let version = header.substr(0x3c, 4);
    if !version.iter().all(u8::is_ascii_digit) && !pdata!("FujiFilm.pm/testedRAF").contains(&version) {
        return 0;
    }
    match rewrite_raf(et, &raf, &out, header) {
        Ok(ok) => if ok { 1 } else { -1 },
        Err(e) => {
            et.error(e);
            1
        }
    }
}

/// Returns false if there was a write error.
fn rewrite_raf(et: &mut ExifTool, raf: &Raf, out: &OutFile, header: PStr) -> Result<bool, String> {
    let RafHeader { mut header, jpeg_pos, jpeg } = read_raf_header(raf, header)?;
    let jpeg_end = jpeg_pos + jpeg.len() as i64;
    // use same write directories as JPEG
    et.init_write_dirs("JPEG", None, None);
    // rewrite the embedded JPEG in memory
    let new_jpeg = OutFile::mem();
    let mut d = DirInfo {
        parent: Some("RAF".into()),
        out_file: Some(new_jpeg.clone()),
        ..DirInfo::from_raf(&Raf::from_data(jpeg))
    };
    set_file_type(et, "JPEG");
    let success = et.write_jpeg(&mut d);
    set_file_type(et, "RAF");
    let new_jpeg = new_jpeg.take();
    if success == 0 || new_jpeg.is_empty() {
        return Err("Invalid RAF format".into());
    }
    if success < 0 {
        return Ok(false);
    }

    // rewrite the RAF image
    set_byte_order("MM");
    // pad JPEG to an even 4 bytes (ALWAYS use padding as Fuji does)
    let pad = 4 - new_jpeg.len() % 4;
    // update JPEG size in header (size without padding)
    put32(new_jpeg.len() as i64, &mut header, 0x58);
    // get pointer to start of the next RAF block
    let next = get32u(&header, 0x5c);
    // determine the length of padding at the end of the original JPEG
    let old_pad = next - jpeg_end;
    if old_pad != 0 {
        let padding = (0..=1_000_000).contains(&old_pad) && raf.seek(jpeg_end, 0);
        let padding = padding.then(|| raf.read_exact(old_pad)).flatten().ok_or("Bad RAF pointer at 0x5c")?;
        // make sure padding is only zero bytes (can be >100k for HS10)
        // (have seen non-null padding in X-Pro1)
        if padding.iter().any(|&b| b != 0) && et.error_minor("Non-null bytes found in padding", true) {
            return Ok(true);
        }
    }
    // calculate offset difference due to change in JPEG size
    let diff = (new_jpeg.len() + pad) as i64 - (next - jpeg_pos);
    move_raf_pointers(&mut header, jpeg_pos, diff)?;
    // write the new header, and the updated JPEG plus padding
    let mut ok = out.write(pstr::substr(&header, 0, jpeg_pos)) && out.write(&new_jpeg) && out.write(vec![0; pad]);
    // copy over the rest of the RAF image
    if !raf.seek(next, 0) {
        return Err("Error reading RAF image".into());
    }
    loop {
        let data = raf.read(65536);
        if data.is_empty() || !ok {
            return Ok(ok);
        }
        ok = out.write(&data);
    }
}

/// `$$et{FILE_TYPE} = $$et{PATH}[0] = $type`
fn set_file_type(et: &mut ExifTool, file_type: &str) {
    et.file_type = file_type.into();
    match et.path.first_mut() {
        Some(p) => *p = file_type.into(),
        None => et.path.push(file_type.into()),
    }
}

crate::subs! { "Image::ExifTool::FujiFilm" =>
    Process ProcessFaceRec = process_face_rec;
    Process ProcessFujiDir = process_fuji_dir;
    Process ProcessMRAW = process_mraw;
    Process ProcessRAF = |et, dir, _| process_raf(et, dir);
    Process WriteRAF = |et, dir, _| write_raf(et, dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_pointers() {
        set_byte_order("MM");
        let mut header = vec![0; 0x120];
        for (pos, val) in [(0x5c, 0x1000), (0x78, 0x3000), (0xc8, 1), (0xcc, 0x100), (0x110, 5), (0x114, 0xffff_ff00)] {
            put32(val, &mut header, pos);
        }
        let values = |h: &[u8]| [0x5c, 0x64, 0x78, 0xc8, 0xcc, 0x110, 0x114].map(|p| get32u(h, p));
        let mut short = header.clone();
        assert_eq!(move_raf_pointers(&mut short, 0x78, -0x800), Ok(()));
        assert_eq!(values(&short), [0x800, 0, 0x3000, 1, 0x100, 5, 0xffff_ff00]);
        let mut down = header.clone();
        assert_eq!(move_raf_pointers(&mut down, 0x120, -0x800), Ok(()));
        assert_eq!(values(&down), [0x800, 0, 0x2800, 0, 0xffff_f900, 5, 0xffff_f700]);
        assert_eq!(move_raf_pointers(&mut header, 0x120, 0x200), Ok(()));
        assert_eq!(values(&header), [0x1200, 0, 0x3200, 1, 0x300, 6, 0x100]);
        assert_eq!(move_raf_pointers(&mut header, 0x120, -0x2000), Err("Invalid offset in RAF header"));
    }
}
