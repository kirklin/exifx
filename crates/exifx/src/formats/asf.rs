// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ASF.pm`: ASF, WMA and WMV files.

use crate::engine::binary::{get16u, get32u, get64u_sv, le16, le32, read_values, set_byte_order, Order};
use crate::engine::charset::{convert, TextOrder};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};

crate::subs! { "Image::ExifTool::ASF" =>
    Val GetGUID = |_, a| {
        if a.first().is_some_and(Sv::is_defined) {
            return a.first().map(|v| get_guid(&v.to_pstr())).into();
        }
        num::warn_undef_var("$val", "numeric eq (==)");
        Sv::Undef
    };
    Process ProcessContentDescription = |et, dir, table| process_content_description(et, dir, table).is_some().into();
    Process ProcessContentBranding = |et, dir, table| process_content_branding(et, dir, table).is_some().into();
    Process ProcessExtendedContentDescription = |et, dir, table| {
        process_attributes(et, dir, table, false).is_some().into()
    };
    Process ProcessMetadata = |et, dir, table| process_attributes(et, dir, table, true).is_some().into();
    Process ProcessPicture = |et, dir, table| process_picture(et, dir, table).is_some().into();
    Process ProcessCodecList = |et, dir, table| process_codec_list(et, dir, table).is_some().into();
    Process ProcessASF = |et, dir, _| process_asf(et, dir);
}

/// GUID of the object at the start of all ASF files.
const HEADER_GUID: &str = "75B22630-668E-11CF-A6D9-00AA0062CE6C";

/// Size of an object above which ExifTool calls it invalid.
const MAX_SIZE: i64 = 0x7fff_ffff << 32;

/// GUID as text from 16 bytes of binary data. Other data is returned unchanged.
///
/// @perl Image::ExifTool::ASF::GetGUID
pub fn get_guid(data: &PStr) -> PStr {
    let Ok(b) = <[u8; 16]>::try_from(&data[..]) else { return data.clone() };
    // (the first three numbers are stored in little-endian order)
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut s = String::with_capacity(36);
    for (n, i) in order.into_iter().enumerate() {
        if matches!(n, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s += &format!("{:02X}", b[i]);
    }
    s.into()
}

/// Part of a directory, or `None` if the directory is too short.
fn part(dir: &DirInfo, pos: i64, len: i64) -> Option<PStr> {
    (pos + len <= dir.len()).then(|| dir.data().substr(pos, len))
}

/// Process the content description: title, author, copyright, description and rating.
/// Returns `None` if it is truncated.
///
/// @perl Image::ExifTool::ASF::ProcessContentDescription
fn process_content_description(et: &mut ExifTool, dir: &DirInfo, table: Table) -> Option<()> {
    let head = part(dir, 0, 10)?;
    let mut pos = 10;
    for tag in 0..5 {
        let len = le16(&head, 2 * tag);
        if len != 0 {
            let val = et.decode_order(&part(dir, pos, len)?, "UTF16", Order::Little);
            et.handle_tag(table, tag, val);
            pos += len;
        }
    }
    Some(())
}

/// Process the content branding: banner image and URLs. Returns `None` if it is truncated.
///
/// @perl Image::ExifTool::ASF::ProcessContentBranding
fn process_content_branding(et: &mut ExifTool, dir: &DirInfo, table: Table) -> Option<()> {
    let data = part(dir, 0, 40).map(|_| dir.data())?;
    // decode banner image type
    et.handle_tag(table, 0, le32(&data, 0));
    // decode banner image, banner URL and copyright URL
    let mut pos = 4;
    for tag in 1..4 {
        let size = le32(&part(dir, pos, 4)?, 0);
        pos += 4;
        if size != 0 {
            et.handle_tag(table, tag, part(dir, pos, size)?);
            pos += size;
        }
    }
    Some(())
}

/// Read a value of an attribute.
///
/// @perl Image::ExifTool::ASF::ReadASF
fn read_asf(et: &mut ExifTool, data: &PStr, pos: i64, format: i64, size: i64) -> PStr {
    let read = |format| read_values(data, pos, format, None, Some(size));
    let values = match format {
        // unicode string
        0 => return et.decode_order(&data.substr(pos, size), "UTF16", Order::Little),
        // 4-byte boolean
        2 => read("int32u").iter().map(|v| if v.truthy() { "True" } else { "False" }.into()).collect(),
        3 => read("int32u"),
        4 => read("int64u"),
        5 => read("int16u"),
        // any other format (including 1, byte array): return raw data
        _ => return data.substr(pos, size),
    };
    values.iter().map(Sv::to_pstr).collect::<Vec<_>>().join(&b' ').into()
}

/// Process the extended content description, or the metadata library (which is similar, with
/// a language, a stream number and longer values). Returns `None` if it is truncated.
///
/// @perl Image::ExifTool::ASF::ProcessExtendedContentDescription, Image::ExifTool::ASF::ProcessMetadata
fn process_attributes(et: &mut ExifTool, dir: &DirInfo, table: Table, is_library: bool) -> Option<()> {
    let count = get16u(&part(dir, 0, 2)?, 0);
    let data = dir.data();
    et.verbose_dir_info(dir, Some(count), None);
    let mut pos = 2;
    for _ in 0..count {
        let (name, format, len);
        if is_library {
            let head = part(dir, pos, 12)?;
            let name_len = le16(&head, 4);
            format = le16(&head, 6);
            len = le32(&head, 8);
            pos += 12;
            part(dir, pos, name_len + len)?;
            name = data.substr(pos, name_len);
            pos += name_len;
        } else {
            let name_len = le16(&part(dir, pos, 6)?, 0);
            pos += 2;
            let head = part(dir, pos, name_len + 4)?;
            name = head.substr(0, name_len);
            format = le16(&head, name_len);
            len = le16(&head, name_len + 2);
            pos += name_len + 4;
            part(dir, pos, len)?;
        }
        let name = convert(&name, "UTF16", Order::Little, "Latin", TextOrder::Current);
        let id = name.strip_prefix(b"WM/").unwrap_or(&name); // remove leading "WM/"
        let val = read_asf(et, &data, pos, format, len);
        et.handle_tag_with(table, id, val, Parms::at(&data, pos, len));
        pos += len;
    }
    Some(())
}

/// Process a WM/Picture preview. Returns `None` if it isn't valid.
///
/// @perl Image::ExifTool::ASF::ProcessPicture
fn process_picture(et: &mut ExifTool, dir: &DirInfo, table: Table) -> Option<()> {
    if dir.len() <= 9 {
        return None;
    }
    let data = dir.data().substr(dir.start(), dir.len());
    // extract picture type and length
    let picture_len = le32(&data, 1);
    et.verbose_dir("Picture", None, None);
    et.handle_tag(table, 0, i64::from(*data.first()?));
    // extract mime type and description strings (null-terminated unicode strings)
    let n = data.len() as i64 - 5 - picture_len;
    if n & 1 != 0 || n < 4 {
        return None;
    }
    let text = data.substr(5, n);
    let mut ends = (0..text.len()).step_by(2).filter(|i| text[*i..].starts_with(b"\0\0"));
    if let (Some(first), Some(second)) = (ends.next(), ends.next()) {
        let mime = et.decode_order(&text.slice(..first), "UTF16", Order::Little);
        et.handle_tag(table, 1, mime);
        let desc = text.slice(first + 2..second);
        if !desc.is_empty() {
            let desc = et.decode_order(&desc, "UTF16", Order::Little);
            et.handle_tag(table, 2, desc);
        }
    }
    et.handle_tag(table, 3, data.substr(5 + n, picture_len));
    Some(())
}

/// Process the list of codecs. Returns `None` if it is truncated.
///
/// @perl Image::ExifTool::ASF::ProcessCodecList
fn process_codec_list(et: &mut ExifTool, dir: &DirInfo, table: Table) -> Option<()> {
    let count = get32u(&part(dir, 0, 20)?, 16);
    et.verbose_dir_info(dir, Some(count), None);
    let mut pos = 20;
    for _ in 0..count {
        let head = part(dir, pos, 8)?;
        let kind = match get16u(&head, 0) {
            1 => "Video",
            2 => "Audio",
            _ => "Other",
        };
        // stupid Windows programmers: these lengths are in characters (others are in bytes)
        let len = get16u(&head, 2) * 2;
        pos += 4;
        // (each string is followed by the length of the next item)
        let name = part(dir, pos, len + 2)?;
        let val = et.decode_order(&name.substr(0, len), "UTF16", Order::Little);
        et.handle_tag(table, format!("{kind}CodecName"), val);
        pos += len + 2;
        let len = get16u(&name, len) * 2;
        let desc = part(dir, pos, len + 2)?;
        let val = et.decode_order(&desc.substr(0, len), "UTF16", Order::Little);
        et.handle_tag(table, format!("{kind}CodecDescription"), val);
        pos += len + 2 + get16u(&desc, len);
    }
    Some(())
}

/// Extract information from an ASF file. Returns 0 if this isn't one.
///
/// @perl Image::ExifTool::ASF::ProcessASF
fn process_asf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(head) = raf.read_exact(24) else { return 0 };
    // verify this is a valid ASF file
    if get_guid(&head.slice(..16)) != HEADER_GUID {
        return 0;
    }
    let is_known = |ext: &PStr| [&b"ASF"[..], b"WMV", b"WMA", b"DIVX"].contains(&&ext[..]);
    let file_type = et.file_ext.clone().filter(is_known).unwrap_or("ASF".into());
    et.set_file_type_to(Some(&file_type.to_text()), None, None);
    set_byte_order("II");
    if let Err(message) = read_objects(et, &raf, head) {
        et.warn(message);
    }
    1
}

/// Read data from the file, and dump it.
fn dump_object(et: &ExifTool, raf: &Raf, size: i64) -> Result<(), &'static str> {
    et.verbose_dump(&raf.read_exact(size).ok_or("Truncated file")?, DumpOpts::default());
    Ok(())
}

/// Skip data of an object, or dump it if this is wanted.
fn skip_data(et: &ExifTool, raf: &Raf, size: i64) -> Result<(), &'static str> {
    if et.verbose() > 2 {
        return dump_object(et, raf, size);
    }
    if raf.seek(size, 1) { Ok(()) } else { Err("Seek error") }
}

/// Process the objects of a file one after the other, starting after the header of the first
/// one. Those that contain other objects are processed linearly, using another tag table
/// until their end.
fn read_objects(et: &mut ExifTool, raf: &Raf, first: PStr) -> Result<(), &'static str> {
    let verbose = et.verbose();
    let mut tags = table("ASF::Main");
    let mut parents: Vec<(Table, i64)> = Vec::new(); // (table of the parent, end of its child)
    let mut pos: i64 = 0;
    let mut head = Some(first);
    while let Some(h) = head {
        pos += 24;
        let id = get_guid(&h.slice(..16));
        let size = num::sub(&get64u_sv(&h, 16), &24.into());
        let Sv::Int(size @ 0..=MAX_SIZE) = size else { return Err("Invalid ASF object size") };
        if size > 0x7fffffff {
            skip_large_object(et, raf, size)?;
            pos = pos.saturating_add(size);
            head = raf.read_exact(24);
            continue;
        }
        // go back to parent tag table if done with previous children
        if let Some((parent, _)) = parents.pop_if(|(_, end)| pos >= *end) {
            tags = parent;
            et.indent.truncate(et.indent.len().saturating_sub(2));
        }
        let tag = et.get_tag_info(tags, &id);
        if verbose != 0 {
            et.verbose_info(Some(&id.into()), tag.as_ref(), &Parms::default());
        }
        let sub_dir = tag.as_ref().and_then(|t| t.sub_dir());
        let sub_table = sub_dir.as_ref().and_then(|s| get_tag_table(s.tag_table.as_ref()?));
        match (tag, sub_dir, sub_table) {
            (Some(tag), Some(sub_dir), Some(sub_table)) => {
                // (tables with a size contain other objects, and are processed by this function)
                if let Some(start) = sub_dir.get("Size").defined().map(|v| v.to_int()) {
                    skip_data(et, raf, start)?;
                    // continue processing linearly using the other table
                    parents.push((tags, pos + size));
                    tags = sub_table;
                    pos += start;
                    if verbose != 0 {
                        et.indent += "| ";
                        et.verbose_dir(tag.name(), None, None);
                    }
                    head = raf.read_exact(24);
                    continue;
                }
                let data = raf.read_exact(size).ok_or("Unexpected end of file")?;
                if verbose > 2 {
                    et.verbose_dump(&data, DumpOpts::default());
                }
                let mut dir = DirInfo { dir_name: Some(tag.name()), ..DirInfo::from_data(data) };
                if et.process_directory_with(&mut dir, sub_table, sub_dir.process_proc.as_ref()) == 0 {
                    et.warn(format!("Error processing {} directory", tag.name().to_text()));
                }
            }
            _ => skip_data(et, raf, size)?, // skip the block
        }
        pos += size;
        head = raf.read_exact(24);
    }
    Ok(())
}

/// Skip an object of more than 2 GB if this is allowed.
fn skip_large_object(et: &mut ExifTool, raf: &Raf, size: i64) -> Result<(), &'static str> {
    if !et.options.large_file_support.truthy() {
        return Err("Large ASF objects not supported (LargeFileSupport not set)");
    }
    if et.options.large_file_support.str_eq("2") {
        et.warn("Skipping large ASF object (LargeFileSupport is 2)");
    }
    if !raf.seek(size, 1) {
        return Err("Error seeking past large ASF object");
    }
    et.vprint(0, format!("  Skipped large ASF object ({size} bytes)\n"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid() {
        let d = PStr::from(b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c");
        assert_eq!(get_guid(&d), "75B22630-668E-11CF-A6D9-00AA0062CE6C");
        assert_eq!(get_guid(&"abc".into()), "abc");
    }
}
