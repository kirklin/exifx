// SPDX-License-Identifier: GPL-3.0-or-later
//! Kandao metadata (`Kandao.pm`): KVAR files, and the 'kvar', 'kfix' and 'kstb' boxes in videos.
//! They have a list of named values, and some of these contain records.

use crate::engine::binary::{format_size, get32u, read_value, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, make_tag_name, table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::{PStr, ScalarRef, Sv};
use crate::{pdata, rx};

crate::subs! { "Image::ExifTool::Kandao" =>
    Process ProcessKandao = process_kandao;
    Process ProcessKVAR = |et, dir, _| process_kvar(et, dir);
}

/// Length of the header of each value: name (32 bytes), format (8 bytes) and count.
const HEADER_LEN: i64 = 0x2c;

/// Extract information from a Kandao 'kfix' and 'kvar' atoms.
///
/// @perl Image::ExifTool::Kandao::ProcessKandao
pub fn process_kandao(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let raf = dir.raf.clone().unwrap_or_else(|| Raf::from_data(dir.data()));
    let dir_name = dir.name();
    let data_pos = dir.pos() + dir.base();
    // extract as a block from MP4 if specified
    if let Sv::Tag(tag) = dir.get("BlockInfo") {
        let name = tag.name().to_ascii_lowercase();
        let level = et.option("BlockExtract");
        if level.truthy()
            || et.req_tag_lookup.contains(&name[..])
            || (et.flag("TAGS_FROM_FILE") && !et.excl_tag_lookup.contains(&name[..]))
        {
            et.found_tag(&tag, Sv::bin(dir.data()));
            if level.to_num() > 1.0 {
                return 1;
            }
        }
    }
    set_order(Order::Little);
    let input = Input { raf, buff: ScalarRef::default() };
    let Ok(head) = input.read(4) else { return 0 };
    let count = get32u(&head, 0);
    et.verbose_dir(&dir_name, Some(count), None);
    for index in 0..count {
        if let Err(msg) = kandao_value(et, &input, index, &dir_name, data_pos, table) {
            et.warn(msg.unwrap_or_else(|| [b"Truncated ", &dir_name[..], b" record"].concat()));
            break;
        }
    }
    1
}

/// The input file, and the data that was read last. The values of some tags are references to this
/// buffer, and there is only one of them. So all of them have the same value in the end, but this is
/// what ExifTool does.
struct Input {
    raf: Raf,
    buff: ScalarRef,
}

impl Input {
    /// Read exactly this number of bytes into the buffer.
    fn read(&self, len: i64) -> Result<PStr, Option<Vec<u8>>> {
        let data = self.raf.read(len);
        *self.buff.borrow_mut() = data.clone().into();
        if data.len() as i64 == len { Ok(data) } else { Err(None) }
    }
}

/// Read one value. The error is a message, or `None` if there isn't enough data.
fn kandao_value(
    et: &mut ExifTool,
    input: &Input,
    index: i64,
    dir_name: &PStr,
    data_pos: i64,
    table: Table,
) -> Result<(), Option<Vec<u8>>> {
    let head = input.read(HEADER_LEN)?;
    let id = head.slice(..0x20).trim_nulls();
    let code = head.slice(0x20..0x28).trim_nulls();
    let Some(format) = pdata!("Kandao.pm/format").lookup(&code).map(|f| f.text()) else {
        return Err(Some([b"Unknown Kandao format '", &code[..], b"'"].concat()));
    };
    let count = get32u(&head, 0x28);
    let size = count * format_size(format);
    let pos = data_pos + input.raf.tell();
    let data = input.read(size)?;
    let mut parms = Parms {
        data_pt: Some(data.clone()),
        data_pos: Some(pos),
        index: Some(index),
        format: Some(format.into()),
        ..Parms::default()
    };
    let tag = et.find_tag_info(table, &id.clone().into(), Some(&(&data).into()), None, None).found();
    let tag = tag.unwrap_or_else(|| {
        et.vprint(0, [et.indent.as_bytes(), b"[adding ", &dir_name[..], b" '", &id[..], b"']\n"].concat());
        add_tag_to_table(table, &id, TagInfo::new(unknown_name(&id)), false)
    });
    if tag.int("RecordSize") != 0 {
        if et.verbose() != 0 {
            et.verbose_info(Some(&id.clone().into()), Some(&tag), &parms);
        }
        kandao_records(et, &id, &tag, &data, pos);
        return Ok(());
    }
    let new_format = tag.format();
    let val = if code == "U8" && count > 1 && new_format.is_none() {
        Sv::Ref(input.buff.clone())
    } else if let Some(new_format) = new_format {
        // override format if necessary
        parms.format = Some([format.as_bytes(), b" read as ", &new_format[..]].concat().into());
        read_value(&data, 0, &new_format, Some(size / format_size(&new_format).max(1)), Some(size))
    } else {
        read_value(&data, 0, format, Some(count), Some(size))
    };
    if let Some(key) = et.handle_tag_with(table, &id, val, parms).filter(|_| dir_name != "KVAR") {
        et.set_group(&key, dir_name);
    }
    Ok(())
}

/// Name for an unknown tag: "Some_Name" for "SOME_NAME".
fn unknown_name(id: &PStr) -> PStr {
    let mut name = id.to_ascii_lowercase();
    let mut upper = true;
    for b in &mut name {
        if upper {
            b.make_ascii_uppercase();
        }
        upper = *b == b'_';
    }
    make_tag_name(&name)
}

/// Process records with timed metadata.
fn kandao_records(et: &mut ExifTool, id: &PStr, tag: &TagRef, data: &PStr, data_pos: i64) {
    /// Maximum number of records to extract
    const LIMIT: i64 = 10000;
    let Some(sub_dir) = tag.sub_dir() else { return };
    let Some(table) = sub_dir.tag_table.as_ref().and_then(get_tag_table) else { return };
    let rec_len = tag.int("RecordSize");
    let extract_all = et.options.extract_embedded.truthy();
    let mut start = sub_dir.get("Start").to_int();
    let mut end = data.len() as i64;
    if extract_all && (end - start) / rec_len > LIMIT {
        let msg = format!("Extracting only the first {LIMIT} {} records", tag.name().to_text());
        if et.warn_minor(msg, 2) {
            end = start + rec_len * LIMIT;
        }
    }
    let mut dir = DirInfo {
        data_pt: Some(data.clone()),
        data_pos: Some(data_pos),
        dir_len: Some(rec_len),
        dir_name: Some(id.clone()),
        ..DirInfo::default()
    };
    while start + rec_len <= end {
        et.next_doc();
        dir.dir_start = Some(start);
        et.process_directory(&mut dir, table);
        if !extract_all {
            et.warn_minor("Use the ExtractEmbedded option to extract all timed metadata", 7);
            break;
        }
        start += rec_len;
    }
    et.doc_num = Sv::Undef;
}

/// Process Kandao KVAR file. Returns 0 if this wasn't a valid KVAR file.
///
/// @perl Image::ExifTool::Kandao::ProcessKVAR
pub fn process_kvar(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid KVAR file
    let Some(head) = raf.read_exact(44) else { return 0 };
    if !rx!(r"^.{2}\0\0[A-Z].{31}(CHAR|BOOL|[US](8|16|32|64)|FLOAT|DOUBLE)\0"; "s").is_match(&head) {
        return 0;
    }
    et.set_file_type_to(Some("KVAR"), Some("application/x-kandaostudio"), None);
    if !raf.seek(0, 0) {
        et.warn("Seek error");
        return 1;
    }
    dir.dir_name = Some("KVAR".into());
    et.process_directory(dir, table("Kandao::Main"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_unknown_tags() {
        // (the expected values are from ExifTool)
        for (id, name) in [("SOME_NAME", "Some_Name"), ("A1_2B_c", "A1_2b_C"), ("x", "TagX"), ("__a", "__A"), ("1X", "Tag1x")] {
            assert_eq!(unknown_name(&id.into()), name);
        }
    }
}
