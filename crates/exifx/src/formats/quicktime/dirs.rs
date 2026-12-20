// SPDX-License-Identifier: GPL-3.0-or-later
//! Directories inside atoms that have a format of their own.

use super::convert::{get_lang_info_qt, printable_tag_id, unpack_lang};
use super::process_mov;
use crate::engine::binary::{be32, get16u, get32u};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, make_tag_name, table, Entry, Table};
use crate::engine::tag::{Groups, TagId, TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::{tr, PStr, Sv};
use crate::{psprintf, rx, taginfo};
use std::rc::Rc;

/// Process MPEG-4 MTDT atom (ref 11).
///
/// @perl Image::ExifTool::QuickTime::ProcessMetaData
pub fn process_meta_data(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let len = data.len() as i64;
    let verbose = et.verbose() != 0;
    if len < 2 {
        return 0;
    }
    let count = get16u(&data, 0);
    if verbose {
        et.verbose_dir("MetaData", Some(count), None);
    }
    let mut pos = 2;
    for _ in 0..count {
        if pos + 10 > len {
            break;
        }
        let size = get16u(&data, pos);
        if size < 10 || size + pos > len {
            break;
        }
        let tag = get32u(&data, pos + 2);
        let lang = get16u(&data, pos + 6);
        let enc = get16u(&data, pos + 8);
        let mut val = data.substr(pos + 10, size - 10);
        if let Some(mut info) = et.get_tag_info(table, tag) {
            // convert language code to ASCII (ignore read-only bit)
            // and handle alternate languages
            if let Some(t) = unpack_lang(lang, false).and_then(|l| get_lang_info_qt(et, &info, &l)) {
                info = t;
            }
            if verbose {
                let parms = Parms { value: Some(Sv::Str(val.clone())), ..Parms::at(&data, pos + 10, size - 10) };
                et.verbose_info(Some(&TagId::Int(tag)), Some(&info), &parms);
            }
            // convert from UTF-16 BE if necessary
            if enc == 1 {
                val = et.decode(&val, "UTF16");
            }
            if enc == 0 && info.unknown() != 0 {
                et.found_tag(&info, Sv::bin(val)); // binary data
            } else {
                et.found_tag(&info, val);
            }
        }
        pos += size;
    }
    1
}

/// Process sample description table (ref "Sample Description Atoms" in Apple's QuickTime File
/// Format Specification).
///
/// @perl Image::ExifTool::QuickTime::ProcessSampleDesc
pub fn process_sample_desc(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64 - pos);
    if pos + 8 > len {
        return 0;
    }
    let num = get32u(&data, 4); // get number of sample entries in table
    pos += 8;
    let mut truncated = false;
    // loop through sample entries
    for _ in 0..num {
        let size = get32u(&data, pos);
        if pos + 8 > len || pos + size > len {
            truncated = true;
            break;
        }
        dir.dir_start = Some(pos);
        dir.dir_len = Some(size);
        process_hybrid(et, dir, table);
        pos += size;
    }
    let handler = et.get("HandlerType");
    if truncated && handler.truthy() {
        let is_set = |g: &PStr| !g.is_empty() && *g != "0";
        let group = et.set_group1.clone().filter(is_set).or_else(|| dir.parent.clone().filter(is_set));
        let group = group.unwrap_or_else(|| "unknown".into());
        et.warn(psprintf!("Truncated %s sample table for %s", handler, group));
    }
    1
}

/// Process hybrid binary data + QuickTime container (ref PH).
///
/// @perl Image::ExifTool::QuickTime::ProcessHybrid
pub fn process_hybrid(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // brute-force search for child atoms after first 8 bytes of binary data
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64 - start);
    let end = start + len;
    let mut pos = start + 8; // skip length/version
    let mut next = pos;
    let mut child = None;
    while pos <= end - 8 {
        let tag = data.substr(next + 4, 4);
        // look only for well-behaved tag ID's
        if !tag.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b' ') {
            pos += 1;
            next = pos;
            continue;
        }
        let size = get32u(&data, next);
        if size + next == end || size + next == end - 4 {
            // the atom ends exactly at the end of the parent -- this must be it
            child = Some(pos);
            dir.dir_len = Some(pos); // the binary data ends at the first child atom
            break;
        }
        if size < 8 || size + next > end - 8 {
            pos += 1; // fail.  try next position
            next = pos;
        } else {
            next += size; // could be another atom following this
        }
    }
    // process binary data
    dir.set("MixedTags", 1); // ignore non-integer tag ID's
    et.process_binary_data(dir, table);
    // process child atoms if found
    if let Some(pos) = child {
        dir.dir_start = Some(pos);
        dir.dir_len = Some(end - pos);
        process_mov(et, dir, table);
    }
    1
}

/// Announce a directory of entries with 8 bytes. (Their number isn't an integer if the data is
/// truncated.)
fn verbose_dir_of_8(et: &ExifTool, name: &str, len: usize) {
    if len.is_multiple_of(8) {
        et.verbose_dir(name, Some(len as i64 / 8), None);
    } else {
        let indent = &et.indent[..et.indent.len().saturating_sub(2)];
        et.vprint(0, psprintf!("%s+ [%s directory with %s entries]\n", indent, name, len as f64 / 8.0));
    }
}

/// Process iTunes 'righ' atom (ref PH).
///
/// @perl Image::ExifTool::QuickTime::ProcessRights
pub fn process_rights(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let unknown = et.options.unknown.truthy() || et.verbose() != 0;
    verbose_dir_of_8(et, "righ", data.len());
    for i in 0..data.len() / 8 {
        let pos = i as i64 * 8;
        let tag = data.substr(pos, 4);
        if tag == "\0\0\0\0" {
            break;
        }
        let mut val = data.substr(pos + 4, 4);
        let info = match et.get_tag_info(table, &tag) {
            Some(t) => t,
            None if !unknown => continue,
            None => {
                let name = printable_tag_id(&tag, 0);
                let new = taginfo! {
                    "Name" => format!("Unknown_{name}"),
                    "Description" => format!("Unknown {name}"),
                    "Unknown" => 1,
                };
                add_tag_to_table(table, &tag, new, false)
            }
        };
        if !info.has("Format") {
            val = format!("0x{:08x}", be32(&val, 0)).into();
        }
        let parms = Parms { data_pos: dir.base, ..Parms::at(&data, pos + 4, 4) };
        et.handle_tag_with(table, &tag, val, parms);
    }
    1
}

/// Process Nextbase 'infi' atom (ref PH).
///
/// @perl Image::ExifTool::QuickTime::ProcessNextbase
pub fn process_nextbase(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("Nextbase", None, Some(data.len() as i64));
    for c in rx!(r"(.*?): +(.*)\x0d").captures_iter(&data) {
        let (id, val) = (c.pstr(1), c.pstr(2));
        if !table.contains(&id) {
            add_tag_to_table(table, &id, TagInfo::new(make_tag_name(&id)), false);
        }
        let parms = Parms { size: Some(val.len() as i64), ..Parms::default() };
        et.handle_tag_with(table, &id, val, parms);
    }
    1
}

/// Process iTunes Encoding Params (ref PH).
///
/// @perl Image::ExifTool::QuickTime::ProcessEncodingParams
pub fn process_encoding_params(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    verbose_dir_of_8(et, "Encoding Params", data.len());
    for i in 0..data.len() / 8 {
        et.handle_tag(table, data.slice(i * 8..i * 8 + 4), be32(&data, i * 8 + 4));
    }
    1
}

/// Read Meta Keys and add tags to ItemList table ('mdta' handler) (ref PH).
///
/// @perl Image::ExifTool::QuickTime::ProcessKeys
pub fn process_keys(et: &mut ExifTool, dir: &mut DirInfo, keys: Table) -> i64 {
    let data = dir.data();
    let len = data.len() as i64;
    et.verbose_dir("Keys", None, None);
    // increment key count for this directory
    let count = et.qt.keys_count.unwrap_or(0) + 1;
    et.qt.keys_count = Some(count);
    let item_list = table("QuickTime::ItemList");
    let mut pos = 8;
    let mut index = 1;
    while pos < len - 4 {
        let size = be32(&data, pos);
        if size < 8 || pos + size > len {
            break;
        }
        keys.remove(index);
        let namespace = data.substr(pos + 4, 4);
        let full = data.substr(pos + 8, size - 8).before_null(); // truncate at null
        let mut tag = full.clone();
        if namespace == "mdta" {
            // remove apple quicktime domain
            tag = rx!(r"^com\.(apple\.quicktime\.)?").replace(&tag, |_| PStr::EMPTY).unwrap_or(tag);
        }
        if tag.is_empty() || tag == "0" {
            tag = [b"Tag_", &namespace[..]].concat().into();
        }
        let info = find_key(et, keys, &full, &mut tag);
        let mut msg = "";
        let new = if let Some(info) = info {
            Some(key_from_tag(&info, keys))
        } else if rx!(r"^[-\w. ]+$").is_match(&tag) || rx!(r"\w{4}").is_match(&tag) {
            // create info for tags with reasonable id's
            let new = TagInfo::new(key_name(&tag));
            new.set_groups(Rc::new(Groups::new(None, Some("Keys".into()), None)));
            msg = " (Unknown)";
            et.vprint(0, psprintf!("%s[adding Keys:%s]\n", &et.indent, &tag));
            Some(new)
        } else {
            None
        };
        // substitute this tag in the ItemList table with the given index
        let id = TagId::from(PStr::from(format!("{count}.{index}")));
        if let Some(Entry::One(old)) = item_list.entry(&id) {
            // delete other languages too if they exist
            if let Some(others) = old.get("OtherLang").as_list() {
                others.iter().for_each(|other| item_list.remove(TagId::from(other)));
            }
            item_list.remove(&id);
        }
        if let Some(new) = new {
            new.set("KeysID", &tag); // save original ID for use in family 7 group name
            add_tag_to_table(item_list, &id, new, false);
            let id = id.to_pstr();
            et.vprint(0, psprintf!("%sAdded ItemList Tag %s = (%s) %s%s\n", &et.indent, id, namespace, full, msg));
        }
        pos += size;
        index += 1;
    }
    1
}

/// Look up the definition for a key in the Keys, ItemList and UserData tables. Also tries the
/// full name with the domain, and changes `tag` to the ID that was found.
fn find_key(et: &mut ExifTool, keys: Table, full: &PStr, tag: &mut PStr) -> Option<TagRef> {
    let item_list = table("QuickTime::ItemList");
    let user_data = table("QuickTime::UserData");
    let mut find = |tables: &[Table], tag: &PStr| tables.iter().find_map(|&t| et.get_tag_info(t, tag));
    let short = tag.clone();
    loop {
        // also try ItemList and UserData tables
        if let Some(t) = find(&[keys, item_list, user_data], tag) {
            return Some(t);
        }
        // (I have some samples where the tag is a reversed ItemList or UserData tag ID)
        if rx!(r"^\w{3}\xa9$").is_match(tag) {
            *tag = tag.iter().take(4).rev().copied().collect::<Vec<u8>>().into();
            return find(&[item_list, user_data], tag);
        }
        if tag == full {
            *tag = short;
            return None;
        }
        *tag = full.clone();
    }
}

/// Copy tag information into new Keys tag.
fn key_from_tag(info: &TagRef, keys: Table) -> TagInfo {
    let new = TagInfo::new(info.name());
    for name in ["Format", "ValueConv", "ValueConvInv", "PrintConv", "PrintConvInv", "Writable", "SubDirectory"] {
        new.set(name, info.get(name));
    }
    if new.writable().is_none() {
        new.set_writable("1");
    }
    let groups = info.groups().map_or_else(|| Groups::new(None, None, None), |g| g.copy());
    groups.fill_from(&keys.groups());
    // set Keys group.  This is necessary for logic when reading the associated ItemList entry,
    // but note that the group name will be overridden by TAG_EXTRA G1 for tags in a track
    groups.set(1, "Keys");
    new.set_groups(Rc::new(groups));
    new
}

/// Make a tag name from the ID of a key.
fn key_name(tag: &PStr) -> PStr {
    let mut name = tag.to_vec();
    if let Some(c) = name.first_mut() {
        c.make_ascii_uppercase();
    }
    let mut name = tr::keep(&name, b"-0-9a-zA-Z_. ");
    let upper = |s: &[u8]| s.to_ascii_uppercase();
    for (re, joined) in [
        (rx!(r"[. ]+(.?)"), false),
        (rx!(r"_([a-z])"), true),
    ] {
        let new = re.replace_all(&name, |c| [if joined { &b"_"[..] } else { b"" }, &upper(&c[1])].concat().into());
        name = new.unwrap_or(name);
    }
    name = rx!(r"([a-z])_([A-Z])").replace_all(&name, |c| [&c[1], &c[2]].concat().into()).unwrap_or(name);
    if name.len() < 2 { [b"Tag_", &name[..]].concat().into() } else { name }
}

/// Process keys in MetaSampleDesc directory.
///
/// @perl Image::ExifTool::QuickTime::ProcessMetaKeys
pub fn process_meta_keys(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // save this information to decode timed metadata samples when ExtractEmbedded is used
    if et.options.extract_embedded.truthy() {
        super::stream::save_meta_keys(et, dir, table);
    }
    1
}
