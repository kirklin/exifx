// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `RSRC.pm`: Mac OS resource files, fonts (DFONT) and "._" sidecar files.

use crate::engine::binary::{get16u, get32u, get8u, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{require, table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;

crate::subs! { "Image::ExifTool::RSRC" =>
    Process ProcessRSRC = process_rsrc;
}

/// A resource found in the resource map.
struct Resource {
    ty: PStr,
    id: i64,
    /// Position of its data, starting with the length
    offset: i64,
    name_offset: i64,
}

/// Read information from a Mac resource file.
///
/// @perl Image::ExifTool::RSRC::ProcessRSRC
fn process_rsrc(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    // allow access with data reference
    let raf = dir.raf.clone().unwrap_or_else(|| Raf::from_data(dir.data()));
    let Some((map, data_off, map_off)) = read_map(&raf) else { return 0 };
    set_order(Order::Big);
    let map_len = map.len() as i64;
    let type_off = get16u(&map, 24);
    let name_off = get16u(&map, 26);
    let num_types = (get16u(&map, 28) + 1) & 0xffff;

    // validate offsets in the resource map
    if type_off < 28 || name_off < 30 {
        return 0;
    }
    if !et.flag("IN_RESOURCE") {
        et.set_file_type_to(Some("RSRC"), None, None);
    }
    et.verbose_dir("RSRC", Some(num_types), None);
    dir.raf = Some(raf);

    // parse resource type list
    for i in 0..num_types {
        let off = type_off + 2 + 8 * i; // offset of entry in type list
        if off + 8 > map_len {
            break;
        }
        let ty = map.substr(off, 4); // resource type
        let num = get16u(&map, off + 4); // number of resources - 1
        let ref_off = get16u(&map, off + 6) + type_off; // offset to first resource reference
        // loop through all resources
        for j in 0..=num {
            let roff = ref_off + 12 * j;
            if roff + 12 > map_len {
                break;
            }
            let resource = Resource {
                ty: ty.clone(),
                id: get16u(&map, roff),
                // (only the 24-bit resource data offset)
                offset: (get32u(&map, roff + 4) & 0x00ff_ffff) + data_off,
                name_offset: get16u(&map, roff + 2) + name_off + map_off,
            };
            process_resource(et, dir, &resource);
        }
    }
    1
}

/// Validate the format as thoroughly as practical, and read the resource map. Also returns
/// the offsets of the data and of the map.
fn read_map(raf: &Raf) -> Option<(PStr, i64, i64)> {
    let header = raf.read_exact(30)?;
    let int = |pos: usize| header.get(pos..pos + 4).map_or(0, |b| i64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])));
    let (data_off, map_off, data_len, map_len) = (int(0), int(4), int(8), int(12));
    if !raf.seek(0, 2) {
        return None;
    }
    let len = raf.tell();
    if data_off < 0x10
        || data_off + data_len > len
        || map_off < 0x10
        || map_off + map_len > len
        || map_len < 30
        || (data_off < map_off && data_off + data_len > map_off)
        || (map_off < data_off && map_off + map_len > data_off)
        || !raf.seek(map_off, 0)
    {
        return None;
    }
    Some((raf.read_exact(map_len)?, data_off, map_off))
}

/// Read a resource and extract its information.
fn process_resource(et: &mut ExifTool, dir: &mut DirInfo, res: &Resource) {
    let Some(raf) = dir.raf.clone() else { return };
    let table = table("RSRC::Main");
    let mut tag = res.ty.clone();
    if !table.contains(&tag) {
        tag = [&res.ty[..], format!("_0x{:04x}", res.id).as_bytes()].concat().into();
    }
    let known = table.contains(&tag);
    let has_verbose = et.options.verbose.truthy();
    // read the resource data if necessary
    if !known && !has_verbose {
        return;
    }
    let len = raf.read_at(res.offset, 4).map(|b| get32u(&b, 0));
    // (arbitrary size limit of 100MB)
    let Some(val) = len.filter(|&n| n < 100_000_000).and_then(|n| raf.read_exact(n)) else {
        et.warn([b"Error reading ", &res.ty[..], b" resource"].concat());
        return;
    };
    let len = val.len() as i64;
    if has_verbose {
        let name = resource_name(&raf, res.name_offset);
        let text = format!(" resource ID 0x{:04x} (offset 0x{:04x}, {len} bytes, name='", res.id, res.offset);
        et.vprint(0, [&res.ty[..], text.as_bytes(), &name, b"'):\n"].concat());
        et.verbose_dump(&val, DumpOpts::default());
    }
    if !known {
        return;
    }
    let val: Sv = match &res.ty[..] {
        b"vers" => match long_version(&val) {
            Some(v) => et.decode(&v, "MacRoman").into(),
            None => return,
        },
        b"sfnt" => {
            // parse the OTF font block
            if !raf.seek(res.offset + 4, 0) {
                return;
            }
            dir.base = Some(res.offset + 4);
            require("Image::ExifTool::Font");
            if et.call_process(&find_code("Image::ExifTool::Font::ProcessOTF"), dir, table) == 0 {
                et.warn("Unrecognized sfnt resource format");
            }
            override_font_type(et);
            return;
        }
        b"8BIM" => {
            let photoshop = crate::engine::table::table("Photoshop::Main");
            let parms = Parms {
                data_pos: Some(res.offset + 4),
                parent: Some("RSRC".into()),
                ..Parms::at(&val, 0, len)
            };
            et.handle_tag_with(photoshop, res.id, &val, parms);
            return;
        }
        b"STR " if len > 1 => {
            // extract Pascal string
            let n = get8u(&val, 0);
            if len < n + 1 {
                return;
            }
            val.substr(1, n).into()
        }
        b"usro" if len > 4 => {
            let n = get32u(&val, 0);
            if len < n + 4 {
                return;
            }
            let val = val.substr(4, n);
            rx!(r"\0.*").replace_all(&val, |_| PStr::EMPTY).unwrap_or(val).into() // truncate at null
        }
        b"STR#" if len > 2 => match string_list(&val) {
            Some(list) => list,
            None => return,
        },
        b"POST" => {
            override_font_type(et);
            val.slice(2..).into()
        }
        b"TEXT" => val.into(),
        _ => return,
    };
    et.handle_tag(table, &tag, val);
}

/// Assume this is a DFONT file unless processing the rsrc fork.
fn override_font_type(et: &mut ExifTool) {
    if !et.doc_num.truthy() {
        et.override_file_type("DFONT", None, None);
    }
}

/// Name of a resource (a Pascal string), or the empty string.
fn resource_name(raf: &Raf, offset: i64) -> PStr {
    let len = raf.read_at(offset, 1).map_or(0, |b| get8u(&b, 0));
    if len == 0 { PStr::EMPTY } else { raf.read_exact(len).unwrap_or_default() }
}

/// The long version string of a 'vers' resource, which is after the short version.
fn long_version(val: &PStr) -> Option<PStr> {
    let len = val.len() as i64;
    if len <= 8 {
        return None;
    }
    let p = 7 + get8u(val, 6);
    if p >= len {
        return None;
    }
    let n = get8u(val, p);
    (p + 1 + n <= len).then(|| val.substr(p + 1, n))
}

/// Extract a list of strings (ref http://simtech.sourceforge.net/tech/strings.html).
fn string_list(val: &PStr) -> Option<Sv> {
    let len = val.len() as i64;
    let num = get16u(val, 0);
    if num & 0xf000 != 0 {
        return None; // (ignore special-format STR# resources)
    }
    let mut list = Vec::new();
    let mut pos = 2;
    for _ in 0..num {
        if pos >= len {
            break;
        }
        let n = get8u(val, pos);
        pos += 1;
        if pos + n > len {
            break;
        }
        list.push(Sv::Str(val.substr(pos, n)));
        pos += n;
    }
    Some(Sv::list(list))
}
