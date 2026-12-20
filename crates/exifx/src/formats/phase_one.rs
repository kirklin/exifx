// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PhaseOne.pm`.

use crate::engine::binary::{format_size, get32u, put32, read_value, set32, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{get_tag_table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::num::div;
use crate::perl::{PStr, Sv};
use crate::write::fixup::Fixup;
use crate::write::values::write_value;
use std::fmt::Write;

/// Location of a directory in the data.
struct Ifd {
    /// Name of the type of directory
    name: PStr,
    /// Start of the header
    start: i64,
    /// Length of the data after the start
    len: i64,
    /// Start of the entries, relative to `start`
    entries: i64,
    count: i64,
    /// Size of an entry
    entry_size: i64,
}

/// Why a directory can't be read.
enum BadIfd {
    /// It isn't a PhaseOne directory.
    Unknown,
    Warning(String),
}

/// Check the header, and set the byte order.
fn read_header(dir: &DirInfo, tags: Table) -> Result<Ifd, BadIfd> {
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(dir.data_len.unwrap_or(0) - start);
    if len < 12 {
        return Err(BadIfd::Unknown);
    }
    let entry_size = tags.var("ENTRY_SIZE").to_int();
    if entry_size == 0 {
        return Err(BadIfd::Warning(format!("No ENTRY_SIZE for {}", tags.name())));
    }
    let name = Some(tags.tag_prefix()).filter(|p| !p.is_empty()).unwrap_or_else(|| "PhaseOne".into());
    let data = dir.data();
    let header = data.substr(start, 12);
    if entry_size == 16 {
        // (one character of the signature may be different)
        if !matches!(header[..8], [b'I', b'I', b'I', b'I', _, b'w', b'a', b'R']) && !header.starts_with(b"MMMMRaw") {
            return Err(BadIfd::Unknown);
        }
    } else if !header.starts_with(b"IIII\x01\0\0\0") && !header.starts_with(b"MMMM\0\0\0\x01") {
        return Err(BadIfd::Warning(format!("Unrecognized {name} directory version")));
    }
    set_byte_order(&header[..2]);
    // get offset to start of PhaseOne directory
    let ifd = get32u(&header, 8);
    if ifd + 8 > len {
        return Err(BadIfd::Unknown);
    }
    // get number of entries in PhaseOne directory
    let count = get32u(&data, start + ifd);
    if !(2..=300).contains(&count) || ifd + 8 + entry_size * count > len {
        return Err(BadIfd::Unknown);
    }
    Ok(Ifd { name, start, len, entries: ifd + 8, count, entry_size })
}

/// An entry of a directory.
struct Entry {
    index: i64,
    id: i64,
    /// Position of the entry in the data
    pos: i64,
    /// Default format, or `None` if the size of the format isn't known
    format: Option<PStr>,
    format_size: i64,
    size: i64,
    /// Position of the value in the data
    value_pos: i64,
}

impl Ifd {
    /// Read an entry. The position of the value is a pointer relative to the start of the
    /// directory if it has more than 4 bytes.
    fn entry(&self, data: &PStr, index: i64) -> Entry {
        let pos = self.start + self.entries + self.entry_size * index;
        let size = get32u(data, pos + self.entry_size - 8);
        let value_pos = pos + self.entry_size - 4;
        // (format code only for the 16-byte IFD entry)
        let format_size = if self.entry_size == 16 { get32u(data, pos + 4) } else { 1 };
        let format = match self.entry_size {
            16 => pdata!("@PhaseOne.pm/formatName").at(format_size as usize).map(|f| f.text().into()),
            _ => Some("undef".into()),
        };
        Entry {
            index,
            id: get32u(data, pos),
            pos,
            format: format.filter(|f: &PStr| !f.is_empty()),
            format_size,
            size,
            value_pos: if size > 4 { get32u(data, value_pos) } else { value_pos },
        }
    }

    /// Check the size and make the position of the value absolute.
    fn check_value(&self, e: &mut Entry) -> Result<(), String> {
        if e.size > 4 {
            if e.size > 0x7fff_ffff {
                return Err(format!("Invalid size for {} IFD entry {}", self.name, e.index));
            }
            if e.value_pos + e.size > self.len {
                return Err(format!("Invalid offset 0x{:04x} for {} IFD entry {}", e.value_pos, self.name, e.index));
            }
            e.value_pos += self.start;
        }
        Ok(())
    }
}

// ---- reading -----------------------------------------------------------------------

/// Do HTML dump of an IFD entry.
///
/// @perl Image::ExifTool::PhaseOne::HtmlDump
fn html_dump(et: &mut ExifTool, ifd: &Ifd, e: &Entry, tag: Option<&TagRef>, format: &PStr, val: &Sv, data_pos: i64) {
    let base = ifd.start;
    let tag_format = tag.and_then(|t| t.format());
    let format = tag_format.as_ref().unwrap_or(format);
    let format_len = format_size(format).max(1);
    let count = match e.size / format_len {
        // (this may be a fraction if the format is that of the tag)
        _ if tag_format.is_some() => div(&e.size.into(), &format_len.into()).unwrap_or_default(),
        0 => e.size.into(),
        n => n.into(),
    };
    let tag_name = tag.map_or_else(|| format!("Tag 0x{:04x}", e.id), |t| t.name().to_text().into());
    // build our tool tip
    let mut tip = format!("Tag ID: 0x{:04x}\nFormat: {format}[{}]\nSize: {} bytes\n", e.id, count.to_text(), e.size);
    let mut col_name = tag_name.clone();
    if e.size > 4 {
        let _ = writeln!(tip, "Value offset: 0x{:04x}", e.value_pos - base);
        let _ = writeln!(tip, "Actual offset: 0x{:04x}", e.value_pos + data_pos);
        let _ = writeln!(tip, "Offset base: 0x{:04x}", data_pos + base);
        col_name = format!("<span class=F>{tag_name}</span>");
    }
    if !val.is_ref() {
        let text = val.to_pstr();
        let text = if text.len() > 32 { [&text[..28], b"[...]"].concat().into() } else { text };
        let printable = text.iter().map(|c| if (0x20..0x7f).contains(c) { char::from(*c) } else { '.' });
        tip.push_str("Value: ");
        tip.extend(printable);
    }
    let comment = format!("{}-{:02} {col_name}", ifd.name, e.index);
    et.hdump(e.pos + data_pos, ifd.entry_size, &comment, Some(&tip), 1, None);
    if e.size > 4 {
        // add value data block
        let flags = if tag.is_some_and(|t| t.is_sub_dir()) { 0x04 } else { 0 };
        et.hdump(e.value_pos + data_pos, e.size, &format!("{tag_name} value"), Some("SAME"), flags, None);
    }
}

/// Read Phase One maker notes: both the main PhaseOne IFD type (with 16 bytes per entry),
/// and the SensorCalibration IFD type (12 bytes per entry).
///
/// @perl Image::ExifTool::PhaseOne::ProcessPhaseOne
fn process_phase_one(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let data_pos = dir.pos() + dir.base();
    let ifd = match read_header(dir, tags) {
        Ok(ifd) => ifd,
        Err(e) => {
            if let BadIfd::Warning(msg) = e {
                et.warn(msg);
            }
            return 0;
        }
    };
    let name = ifd.name.clone();
    et.verbose_dir(&name[..], Some(ifd.count), None);
    if et.is_dump() {
        let pos = ifd.start + data_pos;
        et.hdump(pos, 8, &format!("{name} header"), None, 0, None);
        et.hdump(pos + 8, 4, &format!("{name} IFD offset"), None, 0, None);
        let entries = pos + ifd.entries - 8;
        et.hdump(entries, 4, &format!("{name} entries"), Some(&format!("Entry count: {}", ifd.count)), 0, None);
        et.hdump(entries + 4, 4, "[unused]", None, 0, None);
    }
    for index in 0..ifd.count {
        let mut e = ifd.entry(&data, index);
        let default = match e.format.take() {
            None => {
                et.warn_minor(format!("Unrecognized {name} format size {}", e.format_size), 1);
                "undef".into()
            }
            Some(_) if ifd.entry_size != 16 && e.size % 4 == 0 => "int32s".into(),
            Some(f) => f,
        };
        if let Err(msg) = ifd.check_value(&mut e) {
            et.warn(msg);
            return 0;
        }
        let tag = et.get_tag_info(tags, e.id);
        if tag.is_none() && et.verbose() == 0 && !et.is_dump() {
            continue;
        }
        let mut format = tag.as_ref().and_then(|t| t.format()).unwrap_or(default);
        let count = e.size / format_size(&format).max(1);
        let val = if count > 100_000 && !et.options.binary.truthy() {
            Sv::bin(format!("Binary data {} bytes", e.size))
        } else {
            read_entry_value(&data, &e, &mut format, count)
        };
        if let (Some(hash), Some(tag)) = (&mut et.image_hash, tag.as_ref().filter(|t| t.flag("IsImageData"))) {
            hash.add(&data.substr(e.value_pos, e.size));
            et.vprint(0, format!("{}(ImageDataHash: {} bytes of PhaseOne:{})\n", et.indent, e.size, tag.name()));
        }
        if et.is_dump() {
            html_dump(et, &ifd, &e, tag.as_ref(), &format, &val, data_pos);
        }
        let p = Parms {
            index: Some(index),
            data_pos: Some(data_pos),
            format: Some(format),
            count: Some(count),
            ..Parms::at(&data, e.value_pos, e.size)
        };
        et.handle_tag_with(tags, e.id, val, p);
    }
    1
}

/// Read a value. The format of integers is changed to "float" if they look like such numbers.
fn read_entry_value(data: &PStr, e: &Entry, format: &mut PStr, count: i64) -> Sv {
    let read = |format: &PStr| read_value(data, e.value_pos, format, Some(count), Some(e.size));
    let val = read(format);
    // try to distinguish between the various format types
    if *format == "int32s" {
        let text = val.to_pstr();
        if let Some(first) = text.split(|c| *c == b' ').find(|w| !w.is_empty()) {
            // get floating point exponent (has bias of 127)
            let exp = (Sv::from(first).to_int() & 0x7f80_0000) >> 23;
            if exp > 120 && exp < 140 {
                *format = "float".into();
                return read(format);
            }
        }
    }
    val
}

// ---- writing ------------------------------------------------------------------------

/// Write PhaseOne maker notes (both types of PhaseOne IFD). Returns `None` if there is
/// nothing to do, or if there is an error.
///
/// @perl Image::ExifTool::PhaseOne::WritePhaseOne
fn write_phase_one(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> Option<PStr> {
    // nothing to do if we aren't changing any PhaseOne tags
    let mut new_tags = et.get_new_tag_info_hash(&[tags]);
    let drop_tags = et.flag("DropTags");
    if new_tags.is_empty() && !drop_tags && !et.w.edit_dirs.contains_key(&b"PhaseOne"[..]) {
        return None;
    }
    let data = dir.data();
    let ifd = match read_header(dir, tags) {
        Ok(ifd) => ifd,
        Err(e) => {
            if let BadIfd::Warning(msg) = e {
                et.warn(msg);
            }
            return None;
        }
    };
    let mut header = data.substr(ifd.start, 12).into_vec();
    // initialize output directory buffer with (fixed) number of entries plus 4-byte padding
    let mut entries = data.substr(ifd.start + ifd.entries - 8, 8).into_vec();
    let mut values = Vec::new();
    let mut count = ifd.count;
    let fixup = Fixup::new();
    for index in 0..ifd.count {
        let mut e = ifd.entry(&data, index);
        if e.format.is_none() {
            et.warn_minor(format!("Possibly invalid {} IFD entry {index}", ifd.name), 1);
            new_tags.shift_remove(&TagId::from(e.id)); // make sure we don't try to change this one
        }
        if let Err(msg) = ifd.check_value(&mut e) {
            et.error_minor(msg, true);
            return None;
        }
        let old = data.substr(e.value_pos, e.size);
        let mut val = old.clone();
        let new_tag = new_tags.get(&TagId::from(e.id)).cloned();
        let tag = new_tag.clone().or_else(|| match tags.entry(e.id)?.single() {
            Some(tag) => Some(tag.clone()),
            None => et.get_tag_info(tags, e.id),
        });
        if let Some(tag) = new_tag {
            if let Some(new) = new_entry_value(et, dir, &tag, &e, &old) {
                val = new;
            }
        } else if let Some(sub) = tag.as_ref().and_then(|t| t.sub_dir()) {
            let mut d = DirInfo {
                dir_name: tag.as_ref().map(|t| t.name()),
                data_pt: Some(old),
                data_len: Some(e.size),
                ..DirInfo::default()
            };
            let new = sub.tag_table.as_ref().and_then(get_tag_table).and_then(|t| et.write_directory(&mut d, t));
            if let Some(new) = new.filter(|v| !v.is_empty()) {
                val = new;
            }
        } else if drop_tags && (tag.as_ref().is_some_and(|t| t.flag("Drop")) || e.size > 8192) {
            // drop this tag, and decrease the number of entries in the directory
            count -= 1;
            put32(count, &mut entries, 0);
            continue;
        }
        // add the tagID, possibly format size, and size to this directory entry
        let size = val.len() as i64;
        entries.extend_from_slice(&data.substr(e.pos, ifd.entry_size - 8));
        entries.extend_from_slice(&set32(size));
        // pad value to an even 4-byte boundary just in case
        let mut val = val.into_vec();
        val.resize(val.len().next_multiple_of(4).max(4), 0);
        if size <= 4 {
            // store value in place of the IFD value pointer (already padded to 4 bytes)
            entries.extend_from_slice(&val);
        } else if tag.is_some_and(|t| t.flag("PutFirst")) {
            // store value immediately after header
            entries.extend_from_slice(&set32(header.len() as i64));
            header.extend_from_slice(&val);
        } else {
            // store value at end of value buffer
            fixup.add(entries.len() as i64);
            entries.extend_from_slice(&set32(values.len() as i64));
            values.extend_from_slice(&val);
        }
    }
    // apply necessary fixup to offsets in PhaseOne directory
    fixup.add_shift(header.len() as i64);
    fixup.apply(&mut entries);
    // set pointer to PhaseOneIFD in header
    put32((header.len() + values.len()) as i64, &mut header, 8);
    Some([header, values, entries].concat().into())
}

/// The new value of a tag, if it is to be changed.
fn new_entry_value(et: &mut ExifTool, dir: &DirInfo, tag: &TagRef, e: &Entry, old: &PStr) -> Option<PStr> {
    let format = tag.format().or_else(|| e.format.clone())?;
    let count = e.size / format_size(&format).max(1);
    let val = read_value(old, 0, &format, Some(count), Some(e.size));
    let nv = et.get_new_value_hash(tag, None)?;
    if et.is_overwriting(&nv, Some(&val)) == 0 {
        return None;
    }
    let new = et.get_new_value(&nv).unwrap_or_default();
    // allow count to change for string and undef types only
    let count = (format != "string" && format != "undef").then_some(count);
    let data = write_value(&new, &format.to_text(), count)?;
    let name = format!("{}:{}", dir.name(), tag.name());
    et.verbose_value(&format!("- {name}"), &val, "");
    et.verbose_value(&format!("+ {name}"), &new, "");
    et.w.changed += 1;
    Some(data)
}

crate::subs! { "Image::ExifTool::PhaseOne" =>
    Process ProcessPhaseOne = process_phase_one;
    Write WritePhaseOne = write_phase_one;
}
