// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Qualcomm.pm`.

use crate::value::ToSize;
use crate::{rx, strf, tables};
use crate::engine::ExifTool;
use crate::engine::binary::{get16u, get8u, read_value, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, is_special, Table};
use crate::engine::tag::TagInfo;
use crate::value::{Str, Value};

/// Generate tag name and description from a Qualcomm tag ID.
fn make_name_and_desc(id: &Str) -> Option<(Str, Str)> {
    let upper = |c: &[u8]| Str::from(c.to_ascii_uppercase());
    // capitalize various leading acronyms or just first letter...
    let mut name = rx!(r"^(asf|awb|aec|afr|af_|la_|r2_tl|tl)")
        .replace(id, |m| upper(&m[1]))
        .unwrap_or_else(|| id.ucfirst());
    // capitalize first letter of each word
    name = rx!(r"_([a-z])").replace_all(&name, |m| [b"_", &upper(&m[1])[..]].concat().into()).unwrap_or(name);
    // use 2-digit subscripts (and remove brackets)
    name = rx!(r"\[(\d+)\]$").replace(&name, |m| strf!("_%.2d", m.str(1))).unwrap_or(name);
    // delete invalid characters
    let valid = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-';
    name = name.iter().copied().filter(valid).collect::<Vec<u8>>().into();
    // convert underlines to spaces in description
    let desc: Vec<u8> = name.iter().map(|c| if *c == b'_' { b' ' } else { *c }).collect();
    // remove unnecessary underlines from tag name...
    let join = |m: &crate::regex::Captures<'_>| Str::from([&m[1], &m[2]].concat());
    name = rx!(r"_([A-Z][a-z])").replace_all(&name, |m| m.str(1)).unwrap_or(name);
    name = rx!(r"([a-z0-9])_([A-Z])").replace_all(&name, join).unwrap_or(name);
    name = rx!(r"([A-Za-z])_(\d)").replace_all(&name, join).unwrap_or(name);
    (!name.is_empty()).then(|| (name, desc.into()))
}

/// Process Qualcomm Dual Camera APP4 metadata.
pub fn process_dual_camera(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("Qualcomm Dual Camera", None, Some(dir.len()));
    let mut pos = dir.start().max(0).to_size();
    let ends = (pos..data.len()).filter(|i| data[*i] == b'\n');
    for end in ends {
        // (after a line without "=", this contains it and the lines that follow)
        let Some(m) = rx!(r"^(.*?)\s*=\s*(.*)").captures(&data[pos..end]) else { continue };
        et.handle_tag_with(tags, m.str(1), m.str(2), Parms { make_tag_info: 1, ..Parms::default() });
        pos = end + 1;
    }
    1
}

/// Process Qualcomm APP7 metadata.
pub fn process_qualcomm(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    et.verbose_dir("Qualcomm", None, Some(dir.len()));
    set_byte_order("II");

    while pos + 3 < end {
        let len = get16u(&data, pos);
        let id_len = get8u(&data, pos + 2);
        if pos + 8 + id_len + len > end {
            break;
        }
        let id = data.substr(pos + 3, id_len);
        pos += 3 + id_len; // point to format byte
        let number = get8u(&data, pos);
        // (not sure what the counts at the next 2 int16u are for -- both are always 1 in my samples)
        pos += 5; // point to start of value data
        let (val, format) = match tables::qualcomm::QUALCOMM_FORMAT.get(number.to_size()) {
            Some(format) => (read_value(&data, pos, *format, None, Some(len)), Str::from(*format)),
            None => (Value::bin(data.substr(pos, len)), Str::from(format!("format {number}"))),
        };
        if !tags.contains(&id) && !is_special(&id) {
            if let Some((name, desc)) = make_name_and_desc(&id) {
                et.vprint(0, format!("{}[adding Qualcomm:{name}]\n", et.indent));
                let tag = TagInfo::new(name);
                tag.set_description(desc);
                add_tag_to_table(tags, &id, tag, false);
            }
        }
        let p = Parms { data_pos: dir.data_pos, format: Some(format), ..Parms::at(&data, pos, len) };
        et.handle_tag_with(tags, &id, val, p);
        pos += len; // point to start of next entry
    }
    1
}
