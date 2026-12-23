// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenEXR images.

use crate::{rx, taginfo};
use crate::engine::ExifTool;
use crate::engine::binary::{get32u, get8u, read_value, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagRef;
use crate::value::{tr, LookUp, Str, Value};

/// Formats of the attributes by their type. `None` if a type needs more work.
static FORMATS: [(&str, Option<(&str, i64)>); 22] = [
    ("box2f", Some(("float", 4))),
    ("box2i", Some(("int32s", 4))),
    ("chlist", None),
    ("chromaticities", Some(("float", 8))),
    ("compression", Some(("int8u", 1))),
    ("double", Some(("double", 1))),
    ("envmap", Some(("int8u", 1))),
    ("float", Some(("float", 1))),
    ("int", Some(("int32s", 1))),
    ("keycode", Some(("int32s", 7))),
    ("lineOrder", Some(("int8u", 1))),
    ("m33f", Some(("float", 9))),
    ("m44f", Some(("float", 16))),
    ("rational", Some(("rational64s", 1))),
    ("string", Some(("string", -1))), // (the size of the attribute)
    ("stringvector", None),
    ("tiledesc", None),
    ("timecode", Some(("int32u", 2))),
    ("v2f", Some(("float", 2))),
    ("v2i", Some(("int32s", 2))),
    ("v3f", Some(("float", 3))),
    ("v3i", Some(("int32s", 3))),
];

/// Name, type and size of an attribute of the header.
struct Attribute {
    tag: Str,
    ty: Str,
    size: i64,
}

/// Extract information from an EXR image.
pub fn process_exr(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let has_verbose = et.options.verbose.truthy();
    let binary = et.options.binary.truthy() || has_verbose;

    // verify this is a valid EXR file
    let Some(head) = raf.read_exact(8).filter(|b| b.starts_with(b"\x76\x2f\x31\x01")) else { return 0 };
    et.set_file_type();
    set_order(Order::Little);
    let table = table("OpenEXR::Main");

    // extract information from header
    let flags = get32u(&head, 4);
    et.handle_tag(table, "_ver", flags & 0xff);
    et.handle_tag(table, "_flags", flags & 0xffff_ff00);
    let max_len = if flags & 0x400 != 0 { 255 } else { 31 };
    let multi = flags & 0x1000 != 0;
    let mut dim = None;

    // extract attributes
    loop {
        let mut buff = raf.read((max_len as i64 + 1) * 2 + 5);
        if buff.is_empty() {
            break;
        }
        let nulls = buff.iter().take_while(|&&b| b == 0).count();
        if nulls > 0 {
            // process the next frame header as a sub-document
            // (second null is end of all headers)
            if !multi || !et.options.extract_embedded.truthy() || nulls > 1 {
                break;
            }
            buff = buff.slice(1..);
            et.next_doc();
        }
        let Some((attr, used)) = parse_attribute(&buff, max_len) else {
            et.warn("EXR format error");
            break;
        };
        if !raf.seek(used as i64 - buff.len() as i64, 1) {
            et.warn("Seek error");
            break;
        }
        let Attribute { tag, ty, size } = &attr;
        let size = *size;
        let info = match et.get_tag_info(table, tag) {
            Some(t) => t,
            None => add_attribute(et, table, tag),
        };
        let format = FORMATS.look_up(ty);
        let is_dir = info.is_sub_dir();
        let mut data = Str::EMPTY;
        let mut val;
        let success;
        if format.is_some() || binary || is_dir {
            data = raf.read(size);
            success = data.len() as i64 == size;
            if is_dir {
                let pos = Some(raf.tell() - data.len() as i64);
                // (no size is given, so the last 4 bytes of the EXIF block are lost)
                let parms = Parms { data_pt: Some(data.clone()), data_pos: pos, ..Parms::default() };
                et.handle_tag_with(table, tag, Value::Undef, parms);
                if success {
                    continue;
                }
            }
            val = format.map_or_else(|| Value::bin(&data), |f| attribute_value(&data, f, &attr));
        } else {
            // avoid loading binary data
            val = Value::bin(format!("Binary data {size} bytes"));
            success = raf.seek(size, 1);
        }
        if !success {
            et.warn("Truncated or corrupted EXR file");
            break;
        }
        if val.is_undef() {
            val = "<bad>".into();
        }
        // take image dimensions from dataWindow (with displayWindow as backup)
        if (*tag == "dataWindow" || (dim.is_none() && *tag == "displayWindow")) && !et.doc_num.truthy() {
            dim = window_size(&val).or(dim);
        }
        if has_verbose {
            let parms = Parms {
                table: Some(table),
                format: Some(ty.clone()),
                addr: Some(raf.tell() - size),
                data_pt: Some(if val.is_scalar_ref() { val.data() } else { data }),
                size: Some(size),
                ..Parms::value(val.clone())
            };
            et.verbose_info(Some(&tag.into()), Some(&info), &parms);
        }
        et.found_tag(&info, val);
    }
    et.doc_num = Value::Undef;
    if let Some((w, h)) = dim {
        et.found_tag("ImageWidth", w);
        et.found_tag("ImageHeight", h);
    }
    1
}

/// Parse name, type and size of an attribute. Also returns the number of bytes used.
fn parse_attribute(buff: &Str, max_len: usize) -> Option<(Attribute, usize)> {
    let text = |from: usize| {
        let n = buff.get(from..)?.iter().position(|&b| b == 0)?;
        (1..=max_len).contains(&n).then(|| buff.slice(from..from + n))
    };
    let tag = text(0)?;
    let ty = text(tag.len() + 1)?;
    let at = tag.len() + ty.len() + 2;
    buff.get(at..at + 4)?;
    let size = get32u(buff, at);
    Some((Attribute { tag, ty, size }, at + 4))
}

/// Add an unknown attribute to the table.
fn add_attribute(et: &ExifTool, table: Table, tag: &Str) -> TagRef {
    let mut name = tag.ucfirst();
    // capitalize first letter of each word
    if let Some(s) =
        rx!(r"([^a-zA-Z])([a-z])").replace_all(&name, |m| [&m[1], &m[2].to_ascii_uppercase()].concat().into())
    {
        name = s;
    }
    let mut name = tr::keep(&name, b"-_a-zA-Z0-9");
    if name.len() <= 1 {
        name = if name.is_empty() { "Invalid".into() } else { [b"Tag", &name[..]].concat().into() };
    }
    let info = add_tag_to_table(table, tag, taginfo! { "Name" => name }, false);
    et.vprint(0, [et.indent.as_bytes(), b"[adding ", tag, b"]\n"].concat());
    info
}

/// Convert the value of an attribute with a known type (undef if it is too short).
fn attribute_value(data: &Str, format: Option<(&str, i64)>, attr: &Attribute) -> Value {
    // handle formats which map nicely into ExifTool format codes
    if let Some((format, count)) = format {
        let count = if count < 0 { attr.size } else { count };
        return read_value(data, 0, format, Some(count), Some(attr.size));
    }
    // handle other format types
    match &attr.ty[..] {
        b"tiledesc" => tile_description(data),
        b"chlist" => channel_list(data),
        b"stringvector" => string_vector(data),
        _ => Value::bin(data), // (shouldn't happen)
    }
}

/// Size and mode of the tiles.
fn tile_description(data: &[u8]) -> Value {
    if data.len() < 9 {
        return Value::Undef;
    }
    let mode = get8u(data, 8);
    let levels = match mode & 0x0f {
        0 => "One Level".to_string(),
        1 => "MIMAP Levels".to_string(),
        2 => "RIPMAP Levels".to_string(),
        n => format!("Unknown Levels ({n})"),
    };
    let rounding = match mode >> 4 {
        0 => "Round Down".to_string(),
        1 => "Round Up".to_string(),
        n => format!("Unknown Rounding ({n})"),
    };
    format!("{}x{}; {levels}; {rounding}", get32u(data, 0), get32u(data, 4)).into()
}

/// List of channels with their pixel type and sampling.
fn channel_list(data: &Str) -> Value {
    let mut list = Vec::new();
    for m in rx!(r"\G([^\0]{1,31})\0(.{16})"; "s").captures_iter(data) {
        let d = &m[2];
        let ty = match get32u(d, 0) {
            0 => "int8u".to_string(),
            1 => "half".to_string(),
            2 => "float".to_string(),
            n => format!("unknown({n})"),
        };
        let linear = if get8u(d, 4) != 0 { " linear" } else { "" };
        let text = format!(" {ty}{linear} {} {}", get32u(d, 8), get32u(d, 12));
        list.push(Value::str([&m[1], text.as_bytes()].concat()));
    }
    Value::list(list)
}

/// List of strings, each with its length.
fn string_vector(data: &Str) -> Value {
    let mut list = Vec::new();
    let mut pos = 0;
    while pos + 4 <= data.len() as i64 {
        let len = get32u(data, pos);
        if pos + 4 + len > data.len() as i64 {
            break;
        }
        list.push(Value::Str(data.substr(pos + 4, len)));
        pos += 4 + len;
    }
    Value::list(list)
}

/// Width and height of a window given by its first and last pixels.
fn window_size(val: &Value) -> Option<(i64, i64)> {
    if val.is_ref() {
        return None;
    }
    let text = val.to_str();
    let m = rx!(r"^(-?\d+) (-?\d+) (-?\d+) (-?\d+)$").captures(&text)?;
    Some((m.int(3) - m.int(1) + 1, m.int(4) - m.int(2) + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes() {
        set_order(Order::Little);
        let d = Str::from(b"name\0int\0\x04\0\0\0\x01\x02\x03\x04");
        let (a, used) = parse_attribute(&d, 31).unwrap();
        assert_eq!((&a.tag[..], &a.ty[..], a.size, used), (&b"name"[..], &b"int"[..], 4, 13));
        assert!(parse_attribute(&d, 3).is_none());
        assert!(parse_attribute(&Str::from(b"name\0\0\x04\0\0\0"), 31).is_none());
        assert!(parse_attribute(&Str::from(b"name\0int\0\x04\0\0"), 31).is_none());
    }

    #[test]
    fn tiles() {
        set_order(Order::Little);
        assert_eq!(tile_description(b"\x40\0\0\0\x20\0\0\0\x11").to_text(), "64x32; MIMAP Levels; Round Up");
        assert_eq!(tile_description(b"\x40\0\0\0\x20\0\0\0\x2f").to_text(), "64x32; Unknown Levels (15); Unknown Rounding (2)");
        assert!(tile_description(b"\x40\0\0\0\x20\0\0\0").is_undef());
    }
}
