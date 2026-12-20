// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `NikonCapture.pm`: information that Nikon Capture adds to the maker notes.
//!
//! References: <http://www.cybercom.net/~dcoffin/dcraw/>, Iliah Borg (LibRaw)

use crate::engine::binary::{get32u, read_value, set32, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{get_tag_table, Table};
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::write::values::write_value;
use crate::write::writer::TagsById;

crate::subs! { "Image::ExifTool::NikonCapture" =>
    Process ProcessNikonCapture = process_nikon_capture;
    Process ProcessNikonCaptureEditVersions = process_edit_versions;
    Write WriteNikonCapture = write_nikon_capture;
}

/// ID of the main block.
const MAIN_ID: i64 = 0x7a86_a940;
/// Length of a block header before the size (which includes itself), and with it.
const SIZE_POS: i64 = 18;
const HEADER_LEN: i64 = 22;

/// Format of the value of a tag.
fn value_format(tag: &TagRef) -> Option<PStr> {
    tag.format().or_else(|| Some(tag.get("Writable")).filter(Sv::truthy).map(|w| w.to_pstr()))
}

// ---- reading ------------------------------------------------------------------------

/// Process the history of the Nikon Capture data. Each version is a sub-document.
///
/// @perl Image::ExifTool::NikonCapture::ProcessNikonCaptureEditVersions
/// @perl Image::ExifTool::Nikon::ProcessNikonCaptureEditVersions
pub fn process_edit_versions(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let end = dir.start() + dir.len();
    set_byte_order("II");
    if dir.len() <= 4 {
        return 0;
    }
    let count = get32u(&data, dir.start());
    let mut pos = dir.start() + 4;
    if et.verbose() != 0 {
        et.verbose_dir("NikonCaptureEditVersions", Some(count), None);
    }
    for _ in 0..count {
        if pos + 4 > end {
            break;
        }
        let len = get32u(&data, pos);
        if pos + len + 4 > end {
            break;
        }
        et.next_doc();
        let mut sub = DirInfo {
            dir_name: Some("NikonCapture".into()),
            parent: Some("NikonCaptureEditVersions".into()),
            data_pt: Some(data.clone()),
            dir_start: Some(pos + 4),
            dir_len: Some(len),
            ..DirInfo::default()
        };
        et.process_directory(&mut sub, table);
        pos += len + 4;
    }
    et.doc_num = Sv::Undef;
    1
}

/// Process Nikon Capture data.
///
/// @perl Image::ExifTool::NikonCapture::ProcessNikonCapture
fn process_nikon_capture(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let end = dir.start() + dir.len();
    let verbose = et.verbose() != 0;
    set_byte_order("II");
    if verbose {
        et.verbose_dir("NikonCapture", Some(0), dir.dir_len);
    }
    let mut success = 0;
    let mut pos = dir.start() + HEADER_LEN;
    while pos + HEADER_LEN < end {
        let id = get32u(&data, pos);
        let mut size = get32u(&data, pos + SIZE_POS) - 4;
        pos += HEADER_LEN;
        if size < 0 || pos + size > end {
            break;
        }
        let tag = et.get_tag_info(table, id);
        if tag.is_some() || verbose {
            let val = capture_value(&data, pos, &mut size, tag.as_ref());
            let p = Parms { data_pos: dir.data_pos, base: dir.base, ..Parms::at(&data, pos, size) };
            if et.handle_tag_with(table, id, val, p).is_some() {
                success = 1;
            }
        }
        pos += size;
    }
    success
}

/// Read a value (undef if its format isn't known). This may correct its size.
fn capture_value(data: &PStr, pos: i64, size: &mut i64, tag: Option<&TagRef>) -> Sv {
    // (note that Writable will be 0 for Unknown tags)
    let format = tag.and_then(value_format).or_else(|| match *size {
        // generate a reasonable default format type for short values
        1 | 2 | 4 => Some(format!("int{}u", *size * 8).into()),
        _ => None,
    });
    let Some(format) = format else { return Sv::Undef };
    let mut count = 1;
    if format == "string" || format == "undef" {
        // patch Nikon bug in size of some values (HistogramXML)
        *size += tag.map_or(0, |t| t.int("AdjustSize"));
        count = *size;
    }
    read_value(data, pos, &format, Some(count), Some(*size))
}

// ---- writing ------------------------------------------------------------------------

/// Write Nikon Capture data. Returns `None` if it doesn't change.
///
/// @perl Image::ExifTool::NikonCapture::WriteNikonCapture
fn write_nikon_capture(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    // no need to edit this information unless necessary
    if !et.w.edits_dir("MakerNotes") && !et.w.edits_dir("IPTC") {
        return None;
    }
    let (data, start, mut len) = (dir.data(), dir.start(), dir.len());
    if len < HEADER_LEN {
        et.warn_minor("Short Nikon Capture Data", 1);
        return None;
    }
    // make sure the capture data is properly contained
    set_byte_order("II");
    // sometimes size includes 18 header bytes, and other times it doesn't (eg. ViewNX 2.1.1)
    let size = get32u(&data, start + SIZE_POS);
    let pad = len - size - SIZE_POS;
    if get32u(&data, start) != MAIN_ID || (pad < 0 && pad != -SIZE_POS) {
        et.warn("Unrecognized Nikon Capture Data header");
        return None;
    }
    // determine if there is any data after this block
    let mut rest = PStr::EMPTY;
    if pad > 0 {
        rest = data.substr(start + SIZE_POS + size, pad);
        len = size + SIZE_POS;
    }
    let entries = write_entries(et, &data, start + HEADER_LEN, start + len, table)?;
    // add the header and return the new directory
    let header = data.substr(start, SIZE_POS);
    Some([&header[..], &set32(entries.len() as i64 + 4), &entries, &rest].concat().into())
}

/// Rewrite all entries in the Nikon Capture data.
fn write_entries(et: &mut ExifTool, data: &PStr, mut pos: i64, end: i64, table: Table) -> Option<Vec<u8>> {
    let new_tags = et.get_new_tag_info_hash(&[table]);
    let mut out = Vec::new();
    while pos + HEADER_LEN < end {
        let id = get32u(data, pos);
        let size = get32u(data, pos + SIZE_POS) - 4;
        if size < 0 || pos + HEADER_LEN + size > end {
            break;
        }
        let tag = et.get_tag_info(table, id);
        match tag.and_then(|tag| new_entry_value(et, data, pos + HEADER_LEN, size, &tag, &new_tags)) {
            Some(new) if new.is_empty() => {} // don't write zero length information
            Some(new) => {
                // write the new value
                out.extend_from_slice(&data.substr(pos, SIZE_POS));
                out.extend_from_slice(&set32(new.len() as i64 + 4));
                out.extend_from_slice(&new);
            }
            // rewrite the existing information
            None => out.extend_from_slice(&data.substr(pos, HEADER_LEN + size)),
        }
        pos += HEADER_LEN + size;
    }
    if pos == end - 4 {
        // it seems that sometimes (NX2) the main block size is wrong by 4 bytes
        // (did they forget to include the size word?)
        out.extend_from_slice(&data.substr(pos, 4));
    } else if pos != end {
        et.warn_minor("Nikon Capture Data improperly terminated", 1);
        return None;
    }
    Some(out)
}

/// New data of an entry, or `None` if it doesn't change.
fn new_entry_value(
    et: &mut ExifTool,
    data: &PStr,
    pos: i64,
    size: i64,
    tag: &TagRef,
    new_tags: &TagsById,
) -> Option<PStr> {
    if let Some(sub) = tag.sub_dir() {
        let mut dir = DirInfo {
            data_pt: Some(data.clone()),
            dir_start: Some(pos),
            dir_len: Some(size),
            ..DirInfo::default()
        };
        let table = sub.tag_table.as_ref().and_then(get_tag_table)?;
        // ignore minor errors in IPTC since there is typically trailing garbage
        let old = et.options.ignore_minor_errors.clone();
        if tag.name().windows(4).any(|w| w == b"IPTC") {
            et.options.ignore_minor_errors = Sv::Int(1);
        }
        let new = et.write_directory(&mut dir, table);
        // restore our original options
        et.options.ignore_minor_errors = old;
        return new;
    }
    // get new value for this tag if we are writing it
    new_tags.get(&tag.id())?;
    let format = value_format(tag).unwrap_or_default();
    let old = read_value(data, pos, &format, Some(1), Some(size));
    let nv = et.get_new_value_hash(tag, None)?;
    if et.is_overwriting(&nv, Some(&old)) == 0 {
        return None;
    }
    let writable = tag.str("Writable").unwrap_or_default();
    let new = et.get_new_value(&nv).and_then(|v| write_value(&v, &writable.to_text(), None));
    match new {
        Some(new) if !new.is_empty() => {
            et.w.changed += 1;
            Some(new)
        }
        _ => {
            et.warn(format!("Can't delete {}", tag.name()));
            None
        }
    }
}
