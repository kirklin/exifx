// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `BigTIFF.pm`: TIFF files with 64-bit offsets.

use super::exif::{format_bytes, format_name, next_offset_name};
use crate::engine::binary::{byte_order, get16u, get64u, read_value_rat, set_byte_order, Order};
use crate::engine::convert::is_int;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::dirs::TagLookup;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{num, PStr, Sv};
use rustc_hash::FxHashMap;

/// Currently supported maximum data offset and size.
const MAX_OFFSET: u64 = 0x7fff_ffff;

/// Read an unsigned 64-bit number.
fn get_big(data: &[u8], pos: i64) -> u64 {
    get64u(data, pos) as u64
}

/// Directories with offsets that aren't integers, by offset.
#[derive(Default)]
struct State {
    offsets: FxHashMap<PStr, PStr>,
}

/// An IFD while it is being read.
struct BigIfd {
    table: Table,
    raf: Raf,
    name: PStr,
    /// The entries, and their position in the file.
    data: PStr,
    pos: i64,
    verbose: bool,
    html: bool,
    /// Names of the offset to this IFD and to the next in the HTML dump.
    off_name: Option<String>,
    next_off_name: Option<String>,
}

/// An entry of an IFD.
struct Entry {
    index: i64,
    id: i64,
    format: &'static str,
    count: i64,
    size: i64,
    /// Position of the value, relative to `base`.
    ptr: i64,
    base: i64,
    tag: Option<TagRef>,
    data: PStr,
    val: Sv,
    rational: Option<PStr>,
}

/// Read the IFDs of a BigTIFF file.
///
/// @perl Image::ExifTool::BigTIFF::ProcessBigIFD
pub fn process_big_ifd(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let html = et.is_dump();
    // (offsets of SubIFDs aren't always integers, and may be negative)
    let (mut start, is_valid) = match dir.get("Offset") {
        Sv::Num(n) => (n as u64, n.is_nan() || (0.0..f64::INFINITY).contains(&n)),
        Sv::Int(..0) => (0, false),
        _ => (dir.start() as u64, true),
    };
    let mut ifd = BigIfd {
        table,
        raf: raf.clone(),
        name: dir.name(),
        data: PStr::EMPTY,
        pos: 0,
        verbose: et.verbose() > 0 && !html,
        html,
        off_name: dir.get("OffsetName").defined().map(|v| v.to_text()),
        next_off_name: None,
    };
    let large_files = et.options.large_file_support.truthy();
    // loop through IFD chain
    loop {
        if start > MAX_OFFSET && !large_files {
            et.warn("Huge offsets not supported (LargeFileSupport not set)");
            break;
        }
        if !is_valid || !raf.seek(start as i64, 0) {
            et.warn(format!("Bad {} offset", ifd.name));
            return 0;
        }
        let Some(count) = raf.read_exact(8) else {
            et.warn(format!("Truncated {} count", ifd.name));
            return 0;
        };
        let count = get_big(&count, 0);
        if ifd.verbose {
            et.verbose_dir_num(&ifd.name, count, &Sv::Undef);
        }
        let size = count.saturating_mul(20);
        if size > MAX_OFFSET {
            et.warn("Huge directory counts not yet supported");
            break;
        }
        ifd.pos = raf.tell();
        let Some(data) = raf.read_exact(size as i64) else {
            et.warn(format!("Truncated {} directory", ifd.name));
            return 0;
        };
        ifd.data = data;
        // try to read next IFD pointer
        let next = raf.read_exact(8).map(|d| get_big(&d, 0));
        if html {
            ifd.dump_start(et, count as i64, next);
        }
        // loop through all entries in this BigTIFF IFD
        for index in 0..count as i64 {
            if !ifd.read_entry(et, index, large_files) {
                return 0;
            }
        }
        let Some(name) = next_name(&ifd.name) else { break };
        ifd.name = name;
        let Some(next) = next else {
            et.warn(format!("Bad {} pointer", ifd.name));
            return 0;
        };
        if next == 0 {
            break;
        }
        start = next;
        ifd.off_name = ifd.next_off_name.clone();
        // protect against infinite loop
        if let Some(other) = et.processed.get(&(start as i64)).filter(|n| Sv::from(*n).truthy()) {
            et.warn(format!("{} pointer references previous {other} directory", ifd.name));
            break;
        }
        et.processed.insert(start as i64, ifd.name.clone());
    }
    1
}

/// "IFD1" after "IFD0". `None` for other directories, which aren't in a chain.
fn next_name(name: &PStr) -> Option<PStr> {
    let digits = name.iter().rev().take_while(|b| b.is_ascii_digit()).count();
    let (stem, number) = name.split_at(name.len() - digits);
    let number = Sv::from(number).to_int() + 1;
    matches!(stem, b"IFD" | b"SubIFD").then(|| [stem, number.to_string().as_bytes()].concat().into())
}

impl BigIfd {
    fn dump_start(&mut self, et: &mut ExifTool, count: i64, next: Option<u64>) {
        let name = &self.name;
        let tip = format!("Entry count: {count}");
        et.hdump(self.pos - 8, 8, &format!("{name} entries"), Some(&tip), 0, self.off_name.as_deref());
        let Some(next) = next else { return };
        let mut class = self.off_name.clone();
        if next != 0 {
            let n = next_offset_name(et, class.as_deref());
            self.next_off_name = Some(n.name);
            class = Some(n.class);
        }
        let tip = format!("Offset: 0x{next:08x}");
        et.hdump(self.pos + 20 * count, 8, "Next IFD", Some(&tip), 0, class.as_deref());
    }

    /// Process an entry. Returns false if the IFD is corrupted.
    fn read_entry(&mut self, et: &mut ExifTool, index: i64, large_files: bool) -> bool {
        let pos = 20 * index;
        let id = get16u(&self.data, pos);
        let format = get16u(&self.data, pos + 2);
        let Some(format_str) = format_name(format).filter(|_| format_bytes(format) != 0) else {
            let tip = format!("Bad format value: {format}");
            et.hdump(self.pos + pos, 20, "[invalid IFD entry]", Some(&tip), 1, self.off_name.as_deref());
            // warn unless the IFD was just padded with zeros
            et.warn(format!("Unknown format ({format}) for {} tag 0x{id:x}", self.name));
            return false; // assume corrupted IFD
        };
        let count = get_big(&self.data, pos + 4);
        let size = count.saturating_mul(format_bytes(format) as u64);
        let id_key = TagId::Int(id);
        let mut lookup = et.find_tag_info(self.table, &id_key, None, None, None);
        if matches!(lookup, TagLookup::None) && !self.verbose && !self.html {
            return true;
        }
        let mut ptr = pos + 12;
        let (data, base) = if size > 8 {
            let offset = get_big(&self.data, ptr);
            let data = match self.load_value(index, offset, size, large_files) {
                Ok(d) => d,
                Err(problem) => {
                    et.warn(problem);
                    return true;
                }
            };
            ptr = offset as i64;
            (data, 0)
        } else {
            (self.data.substr(ptr, size as i64), self.pos)
        };
        if matches!(lookup, TagLookup::NeedValue) {
            // the value is required for a Condition
            lookup = et.find_tag_info(self.table, &id_key, Some(&Sv::Str(data.clone())), None, None);
        }
        let (count, size) = (count as i64, size as i64);
        let (val, rational) = read_value_rat(&data, 0, format_str, Some(count), Some(size));
        let entry =
            Entry { index, id, format: format_str, count, size, ptr, base, tag: lookup.found(), data, val, rational };
        let sub_off_name = if self.html { self.dump_entry(et, &entry) } else { None };
        match entry.tag.clone().filter(|t| t.flag("SubIFD")) {
            Some(tag) => self.sub_ifds(et, &entry, &tag, sub_off_name),
            None => {
                let parms = Parms { tag_info: entry.tag.clone(), raf: Some(self.raf.clone()), ..entry.parms() };
                if let Some(key) = et.handle_tag_with(self.table, id_key, entry.val, parms) {
                    et.set_group(&key, &self.name);
                }
            }
        }
        true
    }

    /// Read a value that doesn't fit into the entry.
    fn load_value(&self, index: i64, offset: u64, size: u64, large_files: bool) -> Result<PStr, String> {
        let entry = format!("{} entry {index}", self.name);
        if size > MAX_OFFSET {
            return Err(format!("Can't handle {entry} (huge size)"));
        }
        if offset > MAX_OFFSET && !large_files {
            return Err(format!("Can't handle {entry} (LargeFileSupport not set)"));
        }
        let data = if self.raf.seek(offset as i64, 0) { self.raf.read_exact(size as i64) } else { None };
        data.ok_or_else(|| format!("Error reading {entry}"))
    }

    /// Process all SubIFDs as BigTIFF.
    fn sub_ifds(&self, et: &mut ExifTool, entry: &Entry, tag: &TagRef, off_name: Option<String>) {
        if self.verbose {
            let parms = Parms {
                table: Some(self.table),
                value: entry.val.clone().defined(),
                count: Some(entry.count),
                ..entry.parms()
            };
            et.verbose_info(Some(&TagId::Int(entry.id)), Some(tag), &parms);
        }
        let process = find_code("Image::ExifTool::BigTIFF::ProcessBigIFD");
        for (i, offset) in split_words(&entry.val.to_pstr()).into_iter().map(Sv::from).enumerate() {
            let mut name = tag.name();
            if i > 0 {
                name = format!("{name}{i}").into();
            }
            let mut dir = DirInfo {
                raf: Some(self.raf.clone()),
                parent: Some(self.name.clone()),
                ..DirInfo::default()
            };
            let offset = num::numify_warn(&offset, "addition (+)");
            if is_int(&offset.to_pstr()) {
                dir.data_pos = Some(0);
                dir.dir_start = Some(offset.to_int());
            } else if !self.is_new_fraction(et, &offset, &name) {
                continue;
            }
            dir.set("Offset", offset);
            dir.dir_name = Some(name);
            dir.set("OffsetName", off_name.clone());
            et.process_directory_with(&mut dir, self.table, Some(&process));
        }
    }

    /// Remember an offset that isn't an integer. Returns false after a warning if there was a
    /// directory with the same offset.
    fn is_new_fraction(&self, et: &mut ExifTool, offset: &Sv, name: &PStr) -> bool {
        let offsets = &mut et.state::<State>().offsets;
        if let Some(other) = offsets.get(&offset.to_pstr()).cloned() {
            et.warn(format!("{name} pointer references previous {other} directory"));
            return false;
        }
        offsets.insert(offset.to_pstr(), name.clone());
        true
    }

    /// Add an entry to the HTML dump. Returns the name for the offset of a SubIFD.
    fn dump_entry(&self, et: &mut ExifTool, e: &Entry) -> Option<String> {
        let name = match &e.tag {
            _ if e.id == 0x927c && self.name == "ExifIFD" => "MakerNotes".into(),
            Some(t) => t.name().to_string(),
            None => format!("Tag 0x{:04x}", e.id),
        };
        let mut val = e.val.to_pstr().into_vec();
        // show numerator/denominator separately for rational numbers
        if let Some(r) = &e.rational {
            val.extend_from_slice(&[b" (", &r[..], b")"].concat());
        }
        // build our tool tip
        let mut tip =
            format!("Tag ID: 0x{:04x}\nFormat: {}[{}]\nSize: {} bytes\n", e.id, e.format, e.count, e.size);
        let mut column = name.clone();
        if e.size > 8 {
            tip += &format!("Value offset: 0x{:08x}\n", e.ptr);
            column = format!("<span class=H>{name}</span>");
        }
        if val.len() > 32 {
            val.truncate(28);
            val.extend_from_slice(b"[...]");
        }
        if ["string", "undef", "binary"].contains(&e.format) {
            // translate non-printable characters
            for b in val.iter_mut().filter(|b| !(0x20..0x7f).contains(*b)) {
                *b = b'.';
            }
        } else if let Some(t) = e.tag.as_ref().filter(|_| is_int(&val)) {
            let n = Sv::from(&val[..]).to_int();
            if t.flag("IsOffset") {
                val = format!("0x{n:04x}").into_bytes();
            } else if t.flag("PrintHex") {
                val = format!("0x{n:x}").into_bytes();
            }
        }
        let tip = [tip.as_bytes(), b"Value: ", &val].concat();
        let sub = e.tag.as_ref().filter(|t| t.flag("SubIFD"));
        let next = sub.map(|_| next_offset_name(et, self.off_name.as_deref()));
        let class = next.as_ref().map(|n| n.class.clone()).or_else(|| self.off_name.clone());
        let comment = format!("{}-{:02} {column}", self.name, e.index);
        et.hdump_bytes(20 * e.index + self.pos, 20, comment.as_bytes(), Some(&tip), 1, class.as_deref());
        if e.size > 8 {
            // add value data block
            let maker = e.tag.as_ref().is_some_and(|t| t.is_sub_dir() && t.flag("MakerNotes"));
            let id = next.as_ref().map(|n| n.id.as_str());
            et.hdump(e.ptr, e.size, &format!("{name} value"), Some("SAME"), if maker { 4 } else { 0 }, id);
        }
        next.map(|n| n.name)
    }
}

impl Entry {
    fn parms(&self) -> Parms {
        Parms {
            index: Some(self.index),
            data_pt: Some(self.data.clone()),
            data_pos: Some(self.base + self.ptr),
            start: Some(0),
            size: Some(self.size),
            format: Some(self.format.into()),
            ..Parms::default()
        }
    }
}

/// Read a BigTIFF file. Returns 0 if it isn't one.
///
/// @perl Image::ExifTool::BigTIFF::ProcessBTF
pub fn process_btf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(header) = raf.read_exact(16) else { return 0 };
    if !header.starts_with(b"MM\0\x2b\0\x08\0\0") && !header.starts_with(b"II\x2b\0\x08\0\0\0") {
        return 0;
    }
    if dir.out_file.is_some() {
        et.error("ExifTool does not support writing of BigTIFF images");
        return 1;
    }
    et.set_file_type_to(Some("BTF"), None, None); // set the FileType tag
    set_byte_order(&header[..2]);
    let offset = get_big(&header, 8);
    if et.is_dump() {
        let endian = if byte_order() == Order::Little { "Little" } else { "Big" };
        et.hdump(0, 8, "BigTIFF header", Some(&format!("Byte order: {endian} endian")), 0, None);
        et.hdump(8, 8, "IFD0 pointer", Some(&format!("Offset: 0x{offset:08x}")), 0, None);
    }
    let mut ifd = DirInfo {
        raf: Some(raf),
        data_pos: Some(0),
        dir_start: Some(offset as i64),
        dir_name: Some("IFD0".into()),
        parent: Some("BigTIFF".into()),
        ..DirInfo::default()
    };
    let process = find_code("Image::ExifTool::BigTIFF::ProcessBigIFD");
    et.process_directory_with(&mut ifd, table("Exif::Main"), Some(&process));
    1
}

crate::subs! { "Image::ExifTool::BigTIFF" =>
    Process ProcessBTF = |et, dir, _| process_btf(et, dir);
    Process ProcessBigIFD = process_big_ifd;
}
