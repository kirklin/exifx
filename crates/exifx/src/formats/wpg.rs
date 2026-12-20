// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WPG.pm`: WordPerfect Graphics images.

use crate::engine::binary::{get16u, get32u, get8u, read_values, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{num, Sv};
use crate::{pcat, psprintf};

crate::subs! { "Image::ExifTool::WPG" =>
    Val PrintRecord = |_, a| print_record(&a[0], a.get(2));
    Process ProcessWPG = process_wpg;
}

/// `PrintRecord($val, $inv, $printConv)`: name of a record type, which may be followed by "x"
/// and the number of records.
///
/// @perl Image::ExifTool::WPG::PrintRecord
fn print_record(val: &Sv, print_conv: Option<&Sv>) -> Sv {
    if val.is_undef() {
        num::warn_undef_var("$val", "split");
    }
    let val = val.to_pstr();
    let mut parts = val.split(|c| *c == b'x').map(Sv::from);
    let ty = parts.next().filter(|_| !val.is_empty()).unwrap_or_default();
    if ty.is_undef() {
        num::warn_undef_var("$type", "hash element");
    }
    let name = print_conv.map(|c| c.get(&ty.to_text())).filter(Sv::truthy);
    let unknown = |ty: Sv| {
        if ty.is_undef() {
            num::warn_undef_var("$type", "sprintf");
        }
        psprintf!("Unknown (0x%.2x)", ty.defined().unwrap_or(Sv::Int(0)))
    };
    let text = name.map_or_else(|| unknown(ty), |name| name.to_pstr());
    match parts.next().filter(Sv::truthy) {
        Some(count) => pcat![text, " x ", count.to_pstr()].into(),
        None => text.into(),
    }
}

/// Read a variable-length integer (0 at the end of the file).
///
/// @perl Image::ExifTool::WPG::ReadVarInt
fn read_var_int(raf: &Raf) -> i64 {
    let word = || raf.read_exact(2).map(|b| i64::from(b[0]) | i64::from(b[1]) << 8);
    match raf.read(1).first() {
        Some(0xff) => {}
        Some(&n) => return i64::from(n),
        None => return 0,
    }
    match word() {
        Some(n) if n & 0x8000 != 0 => word().map_or(0, |low| (n & 0x7fff) << 16 | low),
        n => n.unwrap_or(0),
    }
}

/// Extract information from a WPG version 1 or 2 image.
///
/// @perl Image::ExifTool::WPG::ProcessWPG
fn process_wpg(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid WPG file
    let Some(header) = raf.read_exact(16).filter(|b| b.starts_with(b"\xffWPC")) else { return 0 };
    et.set_file_type();
    set_order(Order::Little);
    let table = table("WPG::Main");
    let offset = get32u(&header, 4);
    let (ver, rev) = (get8u(&header, 10), get8u(&header, 11));
    et.handle_tag(table, "WPGVersion", format!("{ver}.{rev}"));
    if !(1..=2).contains(&ver) {
        // currently support only version 1 and 2 formats
        et.warn("Unsupported WPG version");
        return 1;
    }
    if offset > 16 && !raf.seek(offset - 16, 1) {
        return 1;
    }
    let tag = if ver == 1 { "Records" } else { "RecordsV2" };
    // go to some trouble to collapse identical sequential entries in record list
    // (trying to keep the length of the list manageable for complex images)
    let mut last: Option<(i64, i64)> = None;
    loop {
        let ty = match process_record(et, table, &raf, ver) {
            Ok(ty) => ty.filter(|&t| t != 0),
            Err(msg) => {
                et.warn(msg);
                break;
            }
        };
        if let (Some((prev, count)), Some(ty)) = (&mut last, ty) {
            if *prev == ty {
                *count += 1;
                continue;
            }
        }
        if let Some((ty, count)) = last {
            let val = if count > 1 { format!("{ty}x{count}").into() } else { Sv::Int(ty) };
            et.handle_tag(table, tag, val);
        }
        match ty {
            Some(ty) => last = Some((ty, 1)),
            None => break,
        }
    }
    1
}

/// Read the next record. Returns its type, or `None` at the end or if it isn't valid.
fn process_record(et: &mut ExifTool, table: Table, raf: &Raf, ver: i64) -> Result<Option<i64>, &'static str> {
    let Some(head) = raf.read_exact(ver) else { return Ok(None) }; // 1 or 2 bytes, based on version
    let ty = get8u(&head, ver - 1);
    if ver == 2 {
        read_var_int(raf); // skip extensions
    }
    let len = read_var_int(raf);
    let is_start = ty == if ver == 1 { 0x0f } else { 0x01 }; // Start WPG (Type 1)
    if !is_start {
        // skip to the next record
        if !raf.seek(len, 1) {
            return Err("Truncated record");
        }
    } else {
        // read Start record to obtain image size
        let data = raf.read_exact(len).ok_or("File format error")?;
        match if ver == 1 { start_record(&data) } else { start_record_v2(&data) } {
            Ok((w, h)) => {
                et.handle_tag(table, "ImageWidthInches", w);
                et.handle_tag(table, "ImageHeightInches", h);
            }
            Err(msg) => {
                et.warn(msg);
            }
        }
    }
    Ok(Some(ty).filter(|&t| ver == 1 || t <= 0x3f))
}

/// `$size / ($resolution || 1200)`
fn inches(size: i64, resolution: i64) -> Sv {
    let resolution = if resolution == 0 { 1200 } else { resolution };
    num::div(&Sv::Int(size), &Sv::Int(resolution)).unwrap_or_default()
}

/// Width and height in inches from the Start record of version 1.
fn start_record(data: &[u8]) -> Result<(Sv, Sv), &'static str> {
    if data.len() < 6 {
        return Err("Truncated start record");
    }
    Ok((inches(get16u(data, 2), 0), inches(get16u(data, 4), 0)))
}

/// Width and height in inches from the Start record of version 2.
fn start_record_v2(data: &[u8]) -> Result<(Sv, Sv), &'static str> {
    let len = data.len() as i64;
    if len < 5 {
        ["numeric eq (==)"; 2].iter().for_each(|op| num::warn_undef_var("$precision", op));
    }
    let format = match data.get(4).unwrap_or(&0) {
        0 if len >= 21 => "int16s",
        1 if len >= 29 => "int32s",
        _ => return Err("Invalid integer precision"),
    };
    let corners: Vec<i64> = read_values(data, 13, format, Some(4), Some(len - 13)).iter().map(Sv::to_int).collect();
    let [x1, y1, x2, y2] = corners[..] else { return Err("Truncated start record") };
    Ok((inches((x2 - x1).abs(), get16u(data, 0)), inches((y2 - y1).abs(), get16u(data, 2))))
}
