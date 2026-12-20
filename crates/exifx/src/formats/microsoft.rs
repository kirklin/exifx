// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Microsoft.pm`.

use crate::engine::binary::{get16u, get32u, get64u, set16, set32, set_byte_order, Order};
use crate::engine::convert::{convert_unix_time, get_unix_time, is_int};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, require, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::formats::flashpix::read_variant;
use crate::perl::{num, pack, unpack, unpack1, PStr, Sv};
use crate::rx;
use crate::write::new_value::NvRef;
use crate::write::values::set_number;
use rustc_hash::FxHashSet;

/// Seconds from Jan 1, 1601 to 1970
const EPOCH: i64 = 11_644_473_600;

/// A value without a length is repeated up to this number (ExifTool has no limit).
const MAX_REPEATS: usize = 1_000_000;

/// Check a new value for an Xtra tag. Returns an error message if it isn't valid.
///
/// @perl Image::ExifTool::Microsoft::CheckXtra
fn check_xtra(et: &mut ExifTool, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
    let format = tag.get("Writable").to_pstr();
    if format.is_empty() || format == "0" {
        return Some("Unknown format".into());
    }
    if format.starts_with(b"int") {
        if !is_int(&val.to_pstr()) {
            return Some("Not an integer".into());
        }
    } else if format != "Unicode" && write_xtra_value(et, tag, std::slice::from_ref(val)).is_none() {
        return Some("Invalid format".into());
    }
    None
}

// ---- reading -------------------------------------------------------------------------

/// Decode value(s) in a Microsoft Xtra tag. Returns the values and their format.
///
/// @perl Image::ExifTool::Microsoft::ReadXtraValue
fn read_xtra_value(et: &mut ExifTool, data: &PStr) -> Option<(Vec<Sv>, PStr)> {
    let len = data.len() as i64;
    if len < 10 {
        return None;
    }
    let mut vals = Vec::new();
    let mut format = PStr::EMPTY;
    // (version flags according to the reference, but looks more like a count - PH)
    let count = get32u(data, 0);
    // point to start of first value (after 4-byte count, 4-byte length and 2-byte type)
    let mut pos = 10;
    while pos <= len {
        // (stored value includes size of $valLen and $valType, so subtract 6)
        let val_len = get32u(data, pos - 6) - 6;
        if pos + val_len > len {
            break;
        }
        let val_type = get16u(data, pos - 2);
        let val = data.substr(pos, val_len);
        // Note: all dumb Microsoft values are little-endian inside a big-endian-format file
        set_byte_order("II");
        let (val, name) = decode_xtra_value(et, val, val_type, val_len);
        set_byte_order("MM"); // back to native QuickTime byte ordering
        vals.push(val);
        format = name;
        // (the next value is the same one if it has no length)
        if vals.len() as i64 >= count || val_len == -6 && vals.len() >= MAX_REPEATS {
            break;
        }
        pos += val_len + 6; // step to next value
    }
    Some((vals, format))
}

/// Decode one value. Returns the value and the name of its format.
fn decode_xtra_value(et: &mut ExifTool, val: PStr, val_type: i64, len: i64) -> (Sv, PStr) {
    let (val, format) = match (val_type, len) {
        (8, _) => (et.decode(&val, "UTF16").into(), "Unicode"),
        (19, 8) => (Sv::uint(get64u(&val, 0) as u64), "int64u"),
        (21, 8) => {
            // convert time from 100 ns intervals since Jan 1, 1601
            let time = match get64u(&val, 0) as u64 {
                0 => Sv::from(0),
                time => Sv::Num(time as f64 * 1e-7 - EPOCH as f64),
            };
            // (the Nikon S100 uses UTC timezone, same as ASF - PH)
            (convert_unix_time(&time, true, None).into(), "date")
        }
        (72, 16) => {
            let hex = unpack1("H*", &pack("NnnNN", &unpack("VvvNN", &val))).to_text().to_uppercase();
            let guid = [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-");
            (guid.into(), "GUID")
        }
        // (empirical)
        (65, 5..) => {
            // read entry as a VT_VARIANT (use FlashPix module for this)
            require("Image::ExifTool::FlashPix");
            (read_variant(et, &val), "variant")
        }
        _ => return (val.into(), format!("Unknown({val_type})").into()),
    };
    (val, format.into())
}

/// Extract information from an Xtra MP4 atom.
///
/// Reference: http://code.google.com/p/mp4v2/ [since removed from trunk]
///
/// @perl Image::ExifTool::Microsoft::ProcessXtra
fn process_xtra(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let len = dir.data_len.unwrap_or(0);
    et.verbose_dir("Xtra", Some(0), Some(len));
    let mut pos = 0;
    while pos + 4 <= len {
        let size = get32u(&data, pos); // (includes $size word)
        if size < 8 || pos + size > len {
            break;
        }
        let id_len = get32u(&data, pos + 4);
        if id_len + 18 > size {
            break;
        }
        if id_len > 0 {
            let id = data.substr(pos + 8, id_len);
            let val_pos = pos + 8 + id_len;
            let val_len = size - 8 - id_len;
            let Some((mut vals, format)) = read_xtra_value(et, &data.substr(val_pos, val_len)) else { break };
            let count = vals.len();
            let val = if count == 1 { vals.remove(0) } else { Sv::list(vals) };
            let tag = et.get_tag_info(tags, &id).or_else(|| {
                // generate tag information for unrecognized tags
                let name = id.strip_prefix(b"WM/").map_or_else(|| id.clone(), PStr::from);
                rx!(r"^[-\w]+$").is_match(&name).then(|| {
                    let tag = add_tag_to_table(tags, &id, TagInfo::new(name.ucfirst()), false);
                    et.vprint(0, format!("{}[adding Microsoft:{id}]\n", et.indent));
                    tag
                })
            });
            let p = Parms {
                tag_info: tag,
                data_pos: Some(dir.base()),
                format: Some(format),
                extra: Some(format!(" count={count}").into()),
                ..Parms::at(&data, val_pos, val_len)
            };
            et.handle_tag_with(tags, &id, val, p);
        }
        pos += size; // step to next entry
    }
    1
}

// ---- writing ---------------------------------------------------------------------------

/// Encode one value. Returns the type and the data, or `None` if the value isn't valid.
fn encode_xtra_value(et: &mut ExifTool, tag: &TagRef, val: &Sv) -> Option<(i64, Vec<u8>)> {
    let text = val.to_pstr();
    let time = |utc: i64| {
        let time = get_unix_time(&text, utc).filter(Sv::truthy)?;
        // 100ns intervals since Jan 1, 1601
        set_number(&num::mul(&num::add(&time, &EPOCH.into()), &10_000_000.into()), "int64u")
    };
    match &tag.get("Writable").to_pstr()[..] {
        b"Unicode" => {
            // (must be null terminated)
            let text = et.encode(&text, "UTF16", Order::Little);
            Some((8, [&text[..], b"\0\0"].concat()))
        }
        b"int64u" if !is_int(&text) => None,
        b"int64u" => Some((19, set_number(&text.into(), "int64u")?.into_vec())),
        b"date" => Some((21, time(1)?.into_vec())), // (convert to UTC, NC)
        // 'date' value inside a VT_VARIANT (leave as local time, NC)
        b"vt_filetime" => Some((65, [&set32(64)[..], &time(0)?].concat())),
        b"GUID" => {
            let hex: Vec<u8> = text.iter().copied().filter(|c| *c != b'-').collect();
            if hex.len() != 32 {
                return None;
            }
            let guid = pack("VvvNN", &unpack("NnnNN", &pack("H*", &[hex.into()]))).into_vec();
            Some((72, guid))
        }
        _ => {
            et.warn(format!("Error converting value for Microsoft:{}", tag.name()));
            None
        }
    }
}

/// Encode the values of a Microsoft Xtra tag. Returns `None` if none of them is valid.
///
/// @perl Image::ExifTool::Microsoft::WriteXtraValue
fn write_xtra_value(et: &mut ExifTool, tag: &TagRef, vals: &[Sv]) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut count = 0;
    for val in vals {
        set_byte_order("II");
        let encoded = encode_xtra_value(et, tag, val);
        set_byte_order("MM");
        if let Some((val_type, val)) = encoded {
            count += 1;
            data.extend_from_slice(&set32(val.len() as i64 + 6));
            data.extend_from_slice(&set16(val_type));
            data.extend_from_slice(&val);
        }
    }
    (count != 0).then(|| [&set32(count)[..], &data].concat())
}

/// Add new values to a list. Returns false if there are none.
///
/// @perl Image::ExifTool::Microsoft::AddNewValues
fn add_new_values(et: &mut ExifTool, vals: &mut Vec<Sv>, nv: &NvRef) -> bool {
    let new = et.get_new_value_list(nv);
    for val in &new {
        et.vprint(1, [b"  + Microsoft:", &nv.tag.name()[..], b" = ", &val.to_pstr(), b"\n"].concat());
    }
    let found = !new.is_empty();
    vals.extend(new);
    found
}

/// Data of an entry with new values.
fn xtra_entry(et: &mut ExifTool, id: &PStr, tag: &TagRef, vals: &[Sv]) -> Vec<u8> {
    let Some(data) = write_xtra_value(et, tag, vals) else { return vec![] };
    let size = 8 + id.len() + data.len();
    [&set32(size as i64)[..], &set32(id.len() as i64), id, &data].concat()
}

/// The new values of an entry, or `None` if it doesn't change.
fn edit_xtra_values(et: &mut ExifTool, tag: &TagRef, nv: &NvRef, old: &PStr, mut done: bool) -> Option<Vec<Sv>> {
    let mut new = Vec::new();
    for val in read_xtra_value(et, old).map_or(vec![], |v| v.0) {
        if et.is_overwriting(nv, Some(&val)) == 0 {
            new.push(val);
            continue;
        }
        et.vprint(1, [b"  - Microsoft:", &tag.name()[..], b" = ", &val.to_pstr(), b"\n"].concat());
        if !done {
            done = true;
            add_new_values(et, &mut new, nv);
        }
    }
    // add to the end of the list if this was a List-type tag and we didn't delete anything
    if !done && tag.is_list() {
        done = add_new_values(et, &mut new, nv);
    }
    done.then_some(new)
}

/// Write tags to a Microsoft Xtra MP4 atom. Returns the new data (which may be empty), or
/// `None` if nothing changes or if there is an error.
///
/// @perl Image::ExifTool::Microsoft::WriteXtra
fn write_xtra(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    let deleting = et.w.del_group.get(&b"Microsoft"[..]).is_some_and(|n| *n != 0);
    let mut new_tags = et.get_new_tag_info_hash(&[tags]);
    if !deleting && new_tags.is_empty() {
        return None; // don't rewrite if nothing to do
    }
    let mut data = dir.data();
    let mut changed = false;
    if deleting {
        changed = !data.is_empty();
        data = PStr::EMPTY;
    }
    let len = data.len() as i64;
    let mut out = Vec::new();
    let mut done: FxHashSet<TagId> = FxHashSet::default();
    let mut pos = 0;
    while pos + 4 <= len {
        let size = get32u(&data, pos); // (includes $size word)
        let id_len = get32u(&data, pos + 4);
        if size < 8 || pos + size > len || id_len + 18 > size {
            et.warn("Microsoft Xtra format error");
            return None;
        }
        let id = data.substr(pos + 8, id_len);
        let key = TagId::new(id.clone());
        let mut vals = None;
        if let Some(tag) = new_tags.get(&key).cloned() {
            match et.get_new_value_hash(&tag, None) {
                Some(nv) if nv.create_only.get() => {
                    new_tags.shift_remove(&key); // don't edit this tag
                }
                Some(nv) => {
                    let old = data.substr(pos + 8 + id_len, size - 8 - id_len);
                    vals = edit_xtra_values(et, &tag, &nv, &old, done.contains(&key)).map(|v| (tag, v));
                }
                None => {}
            }
        }
        if let Some((tag, vals)) = vals {
            // write changed values
            done.insert(key);
            changed = true;
            out.extend(xtra_entry(et, &id, &tag, &vals));
        } else {
            // nothing changed; just copy over
            out.extend_from_slice(&data.substr(pos, size));
        }
        pos += size; // step to next entry
    }
    // add any new tags
    let mut new_tags: Vec<_> = new_tags.into_iter().map(|(id, tag)| (id.to_pstr(), id, tag)).collect();
    new_tags.sort_by(|a, b| a.0.cmp(&b.0));
    for (id, key, tag) in new_tags {
        let nv = et.get_new_value_hash(&tag, None).filter(|nv| nv.is_creating() && !nv.edit_only.get());
        let Some(nv) = nv.filter(|_| !done.contains(&key)) else { continue };
        let mut vals = Vec::new();
        if !add_new_values(et, &mut vals, &nv) {
            continue;
        }
        let entry = xtra_entry(et, &id, &tag, &vals);
        changed |= !entry.is_empty();
        out.extend(entry);
    }
    if changed {
        et.w.changed += 1;
    }
    changed.then(|| out.into())
}

crate::subs! { "Image::ExifTool::Microsoft" =>
    Check CheckXtra = check_xtra;
    Process ProcessXtra = process_xtra;
    Write WriteXtra = write_xtra;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        let mut et = ExifTool::new();
        for (format, vals, data, read) in [
            (
                "GUID",
                &["12345678-9abc-DEF0-1122-334455667788"][..],
                "0000000100000016004878563412bc9af0de1122334455667788",
                "12345678-9ABC-DEF0-1122-334455667788",
            ),
            ("GUID", &["12345678"], "", ""),
            (
                "int64u",
                &["5", "12345678901234567890", "x"],
                "000000020000000e001305000000000000000000000e0013d20a1feb8ca954ab",
                "5|12345678901234567890",
            ),
            (
                "date", // (with all digits of the fraction)
                &["2020:01:02 03:04:05.1234567Z"],
                "000000010000000e001510d7d64a19c1d501",
                "2020:01:02 03:04:05.1234567Z",
            ),
        ] {
            let tag = TagInfo::new("X");
            tag.set("Writable", format);
            let vals: Vec<Sv> = vals.iter().map(|v| Sv::from(*v)).collect();
            let out = write_xtra_value(&mut et, &tag.into_ref(), &vals).unwrap_or_default();
            assert_eq!(unpack1("H*", &out).to_text(), data, "{format}");
            if let Some((vals, f)) = read_xtra_value(&mut et, &out.into()) {
                let vals: Vec<String> = vals.iter().map(Sv::to_text).collect();
                if format != "date" {
                    assert_eq!((vals.join("|").as_str(), &f.to_text()[..]), (read, format));
                }
            }
        }
    }

    #[test]
    fn unusual_values() {
        let mut et = ExifTool::new();
        for (data, expected, format) in [
            // values with a type of their own, also a list
            ("0000000100000012 0041 40000000 0000000019c1d501", "[2020:01:02 03:02:00]", "variant"),
            ("0000000100000016 0041 1f000000 04000000 6100620063000000", "[abc]", "variant"),
            ("0000000100000012 0041 05000000 0000000000000440", "[2.5]", "variant"),
            ("000000010000001a 0041 03100000 03000000 010000000200000003000000", "[1 2 3]", "variant"),
            // a length of 0 repeats the value, and one that is too long gives none
            ("0000000300000000 0008 61626364", "[, , ]", "Unicode"),
            ("0000000361626364 0008 61626364", "[]", ""),
            ("0000000200000007 0008 61 00000006 0001", "[, ]", "Unknown(1)"),
        ] {
            let data = pack("H*", &[data.replace(' ', "").into()]);
            let (vals, f) = read_xtra_value(&mut et, &data).unwrap();
            let vals: Vec<String> = vals.iter().map(Sv::to_text).collect();
            assert_eq!((format!("[{}]", vals.join(", ")).as_str(), &f.to_text()[..]), (expected, format));
        }
    }
}
