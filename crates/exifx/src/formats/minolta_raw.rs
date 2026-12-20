// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MinoltaRaw.pm`.

use crate::engine::binary::{get32u, set32, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table};
use crate::engine::tag::TagRef;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::num::{self, numify_named, warn_undef_var};
use crate::perl::{PStr, Sv};

/// Print conversion for WBMode: a preset with an adjustment.
///
/// @perl Image::ExifTool::MinoltaRaw::ConvertWBMode
fn convert_wb_mode(val: &Sv) -> String {
    numify_named(val, "$val", "bitwise and (&)");
    if val.is_undef() {
        warn_undef_var("$val", "right bitshift (>>)");
    }
    let lo = num::to_uv(val) & 0x0f;
    let name = match lo {
        0 => "Auto",
        1 => "Daylight",
        2 => "Cloudy",
        3 => "Tungsten",
        4 => "Flash/Fluorescent",
        5 => "Fluorescent",
        6 => "Shade",
        7 => "User 1",
        8 => "User 2",
        9 => "User 3",
        10 => "Temperature",
        _ => &format!("Unknown ({lo})"),
    };
    match num::to_uv_again(val) >> 4 {
        hi @ 6..=12 => format!("{name} ({})", hi as i64 - 8),
        _ => name.into(),
    }
}

/// Write an MRW directory (eg. in ARW images). `None` if it isn't valid.
///
/// @perl Image::ExifTool::MinoltaRaw::WriteMRW
pub fn write_mrw(et: &mut ExifTool, dir: &mut DirInfo) -> Option<PStr> {
    let out = OutFile::mem();
    dir.out_file = Some(out.clone());
    (process_mrw(et, dir) > 0).then(|| out.take())
}

/// Read or write a Minolta MRW file, or MRW data from another type of file. Returns 0 if it
/// isn't valid, and -1 if there was a write error.
///
/// @perl Image::ExifTool::MinoltaRaw::ProcessMRW
pub fn process_mrw(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let raf = match (&dir.data_pt, &dir.raf) {
        (Some(data), _) => {
            let raf = Raf::from_data(data.clone());
            // MRW information in DNG images may not start at beginning of data block
            raf.seek(dir.start(), 0);
            raf
        }
        (None, Some(raf)) => raf.clone(),
        _ => return 0,
    };
    let Some(header) = raf.read_exact(8) else { return 0 };
    // "\0MRM" for big-endian (MRW images), and
    // "\0MRI" for little-endian (MRWInfo in ARW images)
    match &header[..4] {
        b"\0MRM" => set_byte_order("MM"),
        b"\0MRI" => set_byte_order("II"),
        _ => return 0,
    };
    et.set_file_type();
    let out = dir.out_file.clone();
    let mut info = out.as_ref().map(|_| Vec::new());
    if info.is_some() {
        et.init_write_dirs("TIFF", None, None); // use same write dirs as TIFF
    }
    let end = get32u(&header, 4) + raf.tell();
    et.vprint(0, format!("  [MRW Data Offset: 0x{end:x}]\n"));
    let valid = read_segments(et, &raf, end, info.as_mut()).is_some_and(|pos| pos == end);
    let (Some(out), Some(info)) = (out, info) else {
        if !valid {
            et.warn("MRW format error");
        }
        if !et.flag("A100DataOffset") {
            et.image_data_hash(&raf, None, Some("raw"), false);
        }
        return 1;
    };
    // write the file header then the buffered meta information
    let mut ok = out.write([&header[..4], &set32(info.len() as i64)].concat()) && out.write(&info);
    // copy over image data
    loop {
        let data = raf.read(65536);
        if data.is_empty() {
            break;
        }
        ok &= out.write(&data);
    }
    // Sony IDC utility corrupts MRWInfo when writing ARW images,
    // so make this a minor error for these images
    if !valid {
        et.error_minor("MRW format error", et.tiff_type == "ARW");
    }
    if ok { 1 } else { -1 }
}

/// Loop through the segments of an MRW file (ref 1) up to `end`, adding the new segments to
/// `out` when writing. Returns the final position, or `None` if there was a read error.
fn read_segments(et: &mut ExifTool, raf: &Raf, end: i64, mut out: Option<&mut Vec<u8>>) -> Option<i64> {
    let main = table("MinoltaRaw::Main");
    let mut pos = raf.tell();
    while pos < end {
        let mut header = raf.read_exact(8)?;
        pos += 8;
        let id = header.slice(..4);
        let len = get32u(&header, 4);
        if et.verbose() > 0 {
            let name = et.printable(&Sv::from(&id), None);
            et.vprint(0, format!("MRW {name} segment ({len} bytes):\n"));
            if et.verbose() > 2 {
                let data = raf.read_exact(len)?;
                raf.seek(pos, 0);
                et.verbose_dump(&data, DumpOpts::default());
                // (because of a mistake, this replaces the header of segments that don't change)
                header = data;
            }
        }
        let tag = et.get_tag_info(main, &id).filter(|t| t.sub_dir().is_some());
        if tag.is_none() && out.is_none() {
            // skip this segment
            if !raf.seek(pos + len, 0) {
                return None;
            }
            pos += len;
            continue;
        }
        // save shift for values stored with wrong base offset
        if tag.is_some() {
            et.set("MRW_WrongBase", -raf.tell());
        }
        let data = raf.read_exact(len)?;
        let new = tag.and_then(|t| process_segment(et, &t, &data, pos, out.is_some()));
        if let Some(out) = &mut out {
            match new {
                Some(new) if new.is_empty() => {} // (it was deleted)
                Some(new) => {
                    // pad to an even 4 bytes (can't hurt, and it seems to be the standard)
                    let len = new.len().next_multiple_of(4);
                    out.extend_from_slice(&id);
                    out.extend_from_slice(&set32(len as i64));
                    out.extend_from_slice(&new);
                    out.resize(out.len() + len - new.len(), 0);
                }
                None => {
                    // copy over original information
                    out.extend_from_slice(&header);
                    out.extend_from_slice(&data);
                }
            }
        }
        pos += len;
    }
    Some(pos)
}

/// Read or write the directory in a segment. Returns the new data when writing, or `None` if
/// it doesn't change.
fn process_segment(et: &mut ExifTool, tag: &TagRef, data: &PStr, pos: i64, writing: bool) -> Option<PStr> {
    let sub = tag.sub_dir()?;
    let sub_table = get_tag_table(sub.tag_table.as_ref()?)?;
    let mut d = DirInfo {
        data_pos: Some(pos),
        dir_name: Some(tag.name()),
        parent: Some("MRW".into()),
        ..DirInfo::from_data(data.clone())
    }
    .with("NoTiffEnd", 1); // no end-of-TIFF check
    if writing {
        return et.write_directory_with(&mut d, sub_table, sub.write_proc.as_ref());
    }
    et.process_directory_with(&mut d, sub_table, sub.process_proc.as_ref());
    None
}

crate::subs! { "Image::ExifTool::MinoltaRaw" =>
    Process ProcessMRW = |et, dir, _| process_mrw(et, dir);
    Write WriteMRW = |et, dir, _| write_mrw(et, dir);
    Val ConvertWBMode = |_, a| convert_wb_mode(&a[0]).into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_balance_modes() {
        assert_eq!(convert_wb_mode(&0.into()), "Auto");
        assert_eq!(convert_wb_mode(&0x81.into()), "Daylight (0)");
        assert_eq!(convert_wb_mode(&0x6b.into()), "Unknown (11) (-2)");
        assert_eq!(convert_wb_mode(&0xda.into()), "Temperature");
        assert_eq!(convert_wb_mode(&"inf".into()), "Auto");
        assert_eq!(convert_wb_mode(&"-1".into()), "Unknown (15)");
    }
}
