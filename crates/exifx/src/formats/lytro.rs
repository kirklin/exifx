// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Lytro.pm`: Light Field Pictures (LFP) of Lytro cameras.
//!
//! The metadata is in segments with JSON. There is a tag for each value, with a name made of
//! the names of the objects that contain it.

use super::import::read_json_object;
use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{TagId, TagInfo};
use crate::engine::value::ordered_keys;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::{groups, rx};

crate::subs! { "Image::ExifTool::Lytro" =>
    Process ProcessLFP = process_lfp;
}

const TAGS_OF_VENDOR: &[u8] = b"ParametersVendorContentComLytroTags";

/// Extract tags from a parsed JSON hash. `parent` is added in front of the names.
///
/// @perl Image::ExifTool::Lytro::ExtractTags
fn extract_tags(et: &mut ExifTool, meta: &Sv, parent: &[u8]) {
    let Some(meta) = meta.as_hash() else {
        et.warn("Invalid LFP metadata");
        return;
    };
    for key in ordered_keys(&meta) {
        let mut tag = parent.to_vec();
        tag.extend(key.iter().take(1).map(u8::to_ascii_uppercase));
        tag.extend(key.iter().skip(1));
        let Some(value) = meta.get(&key) else { continue };
        let vals = value.as_list().map_or_else(|| vec![value.clone()], |l| l.clone());
        for val in vals {
            if val.is_hash() {
                extract_tags(et, &val, &tag);
                continue;
            }
            let main = table("Lytro::Main");
            let id = TagId::from(&tag[..]);
            if !main.is_true(&id) {
                add_tag(et, main, &tag, value.is_array());
            }
            et.handle_tag(main, id, val);
        }
    }
}

/// Define a tag that isn't known.
fn add_tag(et: &mut ExifTool, main: Table, tag: &[u8], is_list: bool) {
    // remove characters that aren't valid, and use a capital letter after them
    let mut name = rx!(r"[^-_a-zA-Z0-9](.?)")
        .replace_all(tag, |c| c[1].to_ascii_uppercase().into())
        .map_or_else(|| tag.to_vec(), PStr::into_vec);
    if let Some(i) = name.windows(TAGS_OF_VENDOR.len()).position(|w| w == TAGS_OF_VENDOR) {
        name.drain(i..i + TAGS_OF_VENDOR.len());
    }
    let short = name.strip_prefix(b"Devices").map(PStr::from);
    let is_device = short.is_some();
    let name = short.unwrap_or_else(|| name.into());
    let info = TagInfo::new(&name);
    if !is_device {
        info.set_groups(groups!(2 => "Image"));
    }
    if is_list {
        info.set("List", 1);
    }
    let new_name = if name == tag { PStr::EMPTY } else { [b" as ", &name[..]].concat().into() };
    et.vprint(0, [b"  [adding ", tag, &new_name, b"]\n"].concat());
    add_tag_to_table(main, tag, info, false);
}

/// Read a Lytro LFP image.
///
/// @perl Image::ExifTool::Lytro::ProcessLFP
fn process_lfp(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // validate the Lytro file header
    if !raf.read_exact(16).is_some_and(|b| b.starts_with(b"\x89LFP\x0d\x0a\x1a\x0a")) {
        return 0;
    }
    et.set_file_type(); // set the FileType tag
    set_order(Order::Big);
    let main = table("Lytro::Main");
    while let Some(header) = raf.read_exact(16) {
        if !header.starts_with(b"\x89LF") {
            et.warn("LFP format error");
            break;
        }
        let size = get32u(&header, 12);
        if size & 0x8000_0000 != 0 {
            et.warn("Invalid LFP segment size");
            break;
        }
        // ignore the sha1
        let Some(id) = raf.read_exact(80) else {
            et.warn("Truncated LFP segment");
            break;
        };
        let kind = header.slice(1..4);
        let text = format!(" segment ({size} bytes, ");
        et.vprint(0, [&kind[..], text.as_bytes(), &id.before_null(), b")\n"].concat());
        if size > 20_000_000 {
            if !raf.seek(size, 1) {
                et.warn("Seek error in LFP file");
                break;
            }
        } else {
            let Some(data) = raf.read_exact(size) else {
                et.warn("Truncated LFP data");
                break;
            };
            et.verbose_dump(&data, DumpOpts { addr: Some(raf.tell() - size), ..DumpOpts::default() });
            if rx!(r#"^\{\s+""#).is_match(&data) {
                // JSON metadata
                et.handle_tag(main, "JSONMetadata", &data);
                let meta = read_json_object(&data).unwrap_or_default();
                extract_tags(et, &meta, b"");
            } else if data.starts_with(b"\xff\xd8\xff") {
                // embedded JPEG image
                et.handle_tag(main, "EmbeddedImage", data);
            }
        }
        // skip padding if necessary
        let pad = 16 - size % 16;
        if pad != 16 {
            raf.seek(pad, 1);
        }
    }
    1
}
