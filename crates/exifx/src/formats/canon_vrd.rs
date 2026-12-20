// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `CanonVRD.pm`: recipe data of Canon Digital Photo Professional, which is in VRD
//! and DR4 files, and in trailers of images.
//!
//! The data starts with a header of 0x1c bytes and ends with a footer of 0x40 bytes. The
//! blocks between them have a type and a length. The one for version 4 (type 0xffff00f7)
//! contains the same data as a DR4 file.

use crate::engine::binary::{be32, format_size, get32u, read_value, set32, set_byte_order, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{num, unpack1, PStr, Sv};
use crate::write::info;
use crate::write::values::write_value;
use crate::{pdata, rx, taginfo};

/// Identifier at the start of the header and of the footer
const MAGIC: &[u8] = b"CANON OPTIONAL DATA\0";
const HEADER_LEN: i64 = 0x1c;
const FOOTER_LEN: i64 = 0x40;
/// Length of the header and the footer, which isn't in the length that they contain
const WRAP_LEN: i64 = HEADER_LEN + FOOTER_LEN;

/// `$blankHeader`: header without data
fn blank_header() -> Vec<u8> {
    [MAGIC, b"\0\x01\0\0\0\0\0\0"].concat()
}

/// `$blankFooter`: footer without data
fn blank_footer() -> Vec<u8> {
    [MAGIC, &[0; 42], b"\xff\xd9"].concat()
}

/// Is there a block for version 4 at the start of the data?
fn is_version4(data: &[u8]) -> bool {
    data.get(28..32) == Some(b"\xff\xff\0\xf7")
}

/// Update the length in the header and the footer. The argument is the length of all data.
fn set_length(data: &PStr, len: i64) -> PStr {
    let n = set32(len - WRAP_LEN);
    data.splice(0x18, 4, n).splice(len - 0x2c, 4, n)
}

// @perl Image::ExifTool::CanonVRD::SortDR4 (not needed)

/// Print conversion for the points of a tone curve: "(0,0) (255,255)".
///
/// @perl Image::ExifTool::CanonVRD::ToneCurvePrint
fn tone_curve_print(val: &Sv) -> Sv {
    if val.is_undef() {
        num::warn_undef_var("$val", "split");
    }
    let vals = split_words(&val.to_pstr());
    let Some((n, points)) = vals.split_first().filter(|_| vals.len() == 21) else { return val.clone() };
    let n = num::numify_warn(&n.into(), "numeric ge (>=)").to_num();
    if !(2.0..=10.0).contains(&n) {
        return val.clone();
    }
    // (the original never ends if this isn't an integer, but the values in files are)
    let points: Vec<_> = points.chunks(2).take(n.ceil() as usize).map(|p| format!("({})", join(p))).collect();
    points.join(" ").into()
}

fn join(vals: &[PStr]) -> String {
    vals.iter().map(|v| v.to_text()).collect::<Vec<_>>().join(",")
}

/// Inverse print conversion for a tone curve.
///
/// @perl Image::ExifTool::CanonVRD::ToneCurvePrintInv
fn tone_curve_print_inv(val: &Sv) -> Sv {
    if val.is_undef() {
        num::warn_undef_var("$val", "pattern match (m//)");
    }
    let text = val.to_pstr();
    let points: Vec<_> = rx!(r"\((\d+),(\d+)\)").captures_iter(&text).map(|m| (m.pstr(1), m.pstr(2))).collect();
    if !(2..=10).contains(&points.len()) {
        return Sv::Undef;
    }
    let mut vals = vec![points.len().to_string()];
    vals.extend(points.iter().flat_map(|(x, y)| [x.to_string(), y.to_string()]));
    vals.resize(21, "0".into());
    vals.join(" ").into()
}

// ---- edit data --------------------------------------------------------------------

/// Read or rewrite VRD edit data. When reading, returns 1 on success.
///
/// @perl Image::ExifTool::CanonVRD::ProcessEditData
fn process_edit_data(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    edit_data(et, dir, t, false).1.into()
}

/// Returns the modified edit data, or `None` if nothing changed.
fn write_edit_data(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<PStr> {
    let old_changed = et.w.changed;
    let data = edit_data(et, dir, t, true).0;
    (et.w.changed != old_changed).then_some(data)
}

/// The common part of reading and writing: returns the data of the directory, and false if it
/// is damaged.
fn edit_data(et: &mut ExifTool, dir: &DirInfo, t: Table, writing: bool) -> (PStr, bool) {
    let mut data = dir.data();
    let mut pos = dir.start();
    let mut data_pos = dir.pos();
    let mut dir_len = dir.len();
    if writing {
        // make a copy for editing in place
        data = data.substr(pos, dir_len);
        data_pos += pos;
        pos = 0;
    } else {
        et.verbose_dir("VRD Edit Data", Some(0), Some(dir_len));
    }
    let mut dir_end = pos + dir_len;
    // loop through all records in the edit data
    let mut is_first = true;
    let mut ok = true;
    loop {
        let mut rec_len = 0; // (will exit loop on test below if there is no length)
        if pos + 4 <= dir_end {
            rec_len = get32u(&data, pos);
            // (DR4 has a null terminator)
            if rec_len == 0 && pos + 4 == dir_end {
                break;
            }
        } else if pos == dir_end {
            break; // all done if we arrived at end
        }
        pos += 4; // move to start of record
        if pos + rec_len > dir_end {
            et.warn("Possibly corrupt CanonVRD Edit record");
            ok = false;
            break;
        }
        if et.verbose() > 1 && !writing {
            let addr = pos + data_pos;
            let text = format!("{}CanonVRD Edit record ({rec_len} bytes at offset 0x{addr:x})\n", et.indent);
            et.vprint(1, text);
            if !is_first {
                let opts = DumpOpts { len: Some(rec_len), start: pos, addr: Some(addr), ..DumpOpts::default() };
                et.verbose_dump(&data, opts);
            }
        }
        // our edit information is the 0th record, so don't process the others
        if is_first {
            let mut record = Record { data: data.clone(), data_pos, pos, len: rec_len };
            record.sections(et, t, dir.out_file.as_ref(), writing);
            if writing && record.len != rec_len {
                // update record length if necessary
                let diff = record.len - rec_len;
                dir_end += diff;
                dir_len += diff;
                rec_len = record.len;
                record.data = record.data.splice(pos - 4, 4, set32(rec_len));
            }
            data = record.data;
        }
        is_first = false;
        pos += rec_len;
    }
    (data.substr(0, dir_len), ok)
}

/// The record with the edit information.
struct Record {
    data: PStr,
    data_pos: i64,
    pos: i64,
    len: i64,
}

impl Record {
    /// Loop through the sections of the edit data. They are the tags 0, 1, 2... of the table.
    fn sections(&mut self, et: &mut ExifTool, t: Table, out: Option<&OutFile>, writing: bool) {
        let mut start = 0;
        for index in 0i64.. {
            let Some(info) = t.info(index) else { break };
            let max_len = self.len - start;
            let size = info.get("Size");
            let mut len = max_len;
            if size.truthy() {
                len = size.to_int();
            } else if size.is_defined() {
                // get size from int32u at start of section
                if start + 4 > self.len {
                    break;
                }
                len = get32u(&self.data, start + self.pos);
                start += 4; // skip the length word
            }
            len = len.min(max_len);
            if len != 0 {
                len = self.section(et, &info, start, len, out, writing);
            }
            // next section starts at the end of this one
            start += len;
        }
    }

    /// Process one section. Returns its length, which may change when writing.
    fn section(
        &mut self,
        et: &mut ExifTool,
        info: &TagRef,
        start: i64,
        len: i64,
        out: Option<&OutFile>,
        writing: bool,
    ) -> i64 {
        let Some(sub_table) = info.sub_dir().and_then(|s| get_tag_table(s.tag_table.as_ref()?)) else { return len };
        let name = info.name();
        let pos = self.pos + start;
        let mut sub = DirInfo {
            data_pt: Some(self.data.clone()),
            data_pos: Some(self.data_pos),
            dir_start: Some(pos),
            dir_len: Some(len),
            dir_name: Some(name.clone()),
            out_file: out.cloned(),
            ..DirInfo::default()
        };
        if !writing {
            et.vprint(0, format!("{}{name} (SubDirectory) -->\n", et.indent));
            let addr = Some(self.data_pos + pos);
            et.verbose_dump(&self.data, DumpOpts { start: pos, addr, len: Some(len), ..DumpOpts::default() });
            // extract tags from this section of the VRD edit information
            et.process_directory(&mut sub, sub_table);
            return len;
        }
        // rewrite this section of the VRD edit information
        et.vprint(0, format!("  Rewriting Canon {name}\n"));
        let Some(new) = et.write_directory(&mut sub, sub_table).filter(PStr::truthy) else { return len };
        self.data = self.data.splice(pos, len, &new);
        let new_len = new.len() as i64;
        self.len += new_len - len;
        new_len
    }
}

/// Process VRD IHL data ("IHL Created Optional Item Data").
///
/// @perl Image::ExifTool::CanonVRD::ProcessIHL
fn process_ihl(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let dir_end = pos + dir.len();
    et.verbose_dir("VRD IHL", Some(0), Some(dir.len()));

    set_order(Order::Little); // (make up your mind, Canon!)
    while pos + 48 <= dir_end {
        if !data.substr(pos, 48).starts_with(b"IHL Created Optional Item Data\0\0") {
            et.warn("Possibly corrupted VRD IHL data");
            break;
        }
        let tag = get32u(&data, pos + 36);
        let size = get32u(&data, pos + 40); // size of data in IHL record
        let next = get32u(&data, pos + 44); // size of complete IHL record
        if size > next || pos + 48 + next > dir_end {
            et.warn(format!("Bad size for VRD IHL tag 0x{tag:04x}"));
            break;
        }
        pos += 48;
        let parms = Parms { data_pos: dir.data_pos, ..Parms::at(&data, pos, size) };
        et.handle_tag_with(t, tag, Sv::Str(data.substr(pos, size)), parms);
        pos += next;
    }
    1
}

/// Process VRD IHL EXIF data.
///
/// @perl Image::ExifTool::CanonVRD::ProcessIHLExif
fn process_ihl_exif(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    et.doc_num = Sv::Int(1);
    // the IHL-edited maker notes may look messed up, but the offsets should be OK
    let old_fix = et.set_option("FixBase", 0);
    let proc = crate::engine::registry::find_code("Image::ExifTool::ProcessTIFF");
    let result = et.call_process(&proc, dir, t);
    et.set_option("FixBase", old_fix);
    et.doc_num = Sv::Undef;
    result
}

// ---- version 4 --------------------------------------------------------------------

/// Wrap DR4 data with the VRD header and footer, and an edit record.
///
/// @perl Image::ExifTool::CanonVRD::WrapDR4
pub fn wrap_dr4(val: &[u8]) -> PStr {
    let n = val.len() as i64;
    let old_order = set_order(Order::Big);
    let edit = [b"\xff\xff\0\xf7", &set32(n + 8)[..], &set32(n), val, b"\0\0\0\0"].concat();
    let data = PStr::from([blank_header(), edit, blank_footer()].concat());
    // update the new VRD length in the header/footer
    let data = set_length(&data, data.len() as i64);
    set_order(old_order);
    data
}

/// What [`dr4`] returns: a status, or data when a directory in memory was edited.
enum Dr4 {
    Status(i64),
    Data(PStr),
    /// `undef`: not valid
    Undef,
}

/// Read DPP version 4 edit data from memory, or read or write a DR4 file. Returns 1 if the
/// data is valid, 0 or [`info::UNDEFINED`] if not, or -1 on write error.
///
/// @perl Image::ExifTool::CanonVRD::ProcessDR4
pub fn process_dr4(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    match dr4(et, dir, t) {
        Dr4::Status(n) => n,
        Dr4::Data(_) => 1,
        Dr4::Undef => info::UNDEFINED,
    }
}

/// Edit DPP version 4 data in memory. Returns the modified data.
fn write_dr4(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<PStr> {
    match dr4(et, dir, t) {
        Dr4::Status(n) => Some(n.to_string().into()),
        Dr4::Data(d) => Some(d),
        Dr4::Undef => None,
    }
}

fn dr4(et: &mut ExifTool, dir: &DirInfo, mut t: Table) -> Dr4 {
    let out = dir.out_file.as_ref();
    let is_writing = out.is_some() || dir.is_writing;
    let data_pos = dir.pos();

    // write CanonDR4 as a block if specified
    if is_writing {
        let (new, nv) = et.get_new_extra("CanonDR4");
        if let Some(new) = new.filter(Sv::truthy).map(|v| v.data()) {
            et.vprint(0, "  Writing CanonDR4 as a block\n");
            et.set("DidCanonVRD", 1); // set flag so we don't add this twice
            et.w.changed += 1;
            return match out {
                Some(out) => Dr4::Status(if out.write(&new) { 1 } else { -1 }),
                None => Dr4::Data(new),
            };
        }
        if dir.data_pt.is_none() && (nv.is_some() || et.w.deletes("CanonVRD")) {
            et.error("Can't delete all CanonDR4 information from a DR4 file");
            return Dr4::Status(1);
        }
    }
    let (mut data, pos, dir_len) = match &dir.data_pt {
        Some(d) => {
            let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(d.len() as i64 - dir.start());
            (d.clone(), dir.start(), len)
        }
        None => {
            // load DR4 file into memory
            let Some(raf) = &dir.raf else { return Dr4::Status(0) };
            if !raf.read_exact(8).is_some_and(|d| rx!(r"^IIII[\x04|\x05]\0\x04\0").is_match(&d)) {
                return Dr4::Status(0);
            }
            et.set_file_type();
            if !raf.seek(0, 2) {
                return Dr4::Status(1);
            }
            let len = raf.tell();
            raf.seek(0, 0);
            let Some(d) = raf.read_exact(len) else {
                et.warn("Error reading DR4 file");
                return Dr4::Status(1);
            };
            t = table("CanonVRD::DR4");
            (d, 0, len)
        }
    };
    let dir_end = pos + dir_len;
    // extract CanonDR4 block if copying tags, or if requested
    if wants_block(et, "canondr4") {
        et.found_tag("CanonDR4", Sv::str(data.substr(pos, dir_len)));
    }

    // version 4 header is 32 bytes (int32u[8])
    let mut num_entries = 0;
    let mut valid = false;
    if dir_len >= 32 {
        valid = set_byte_order(data.substr(pos, 2));
        // process the DR4 header
        let mut header = DirInfo {
            data_pt: Some(data.clone()),
            dir_start: Some(pos),
            dir_len: Some(32),
            dir_name: Some("DR4Header".into()),
            ..DirInfo::default()
        };
        let header_table = table("CanonVRD::DR4Header");
        if out.is_some() {
            if let Some(new) = et.write_directory(&mut header, header_table).filter(|d| d.len() == 32) {
                data = data.splice(pos, 32, new);
            }
        } else {
            et.verbose_dir("DR4Header", None, Some(32));
            et.process_directory(&mut header, header_table);
        }
        // number of entries in the DR4 directory
        num_entries = get32u(&data, pos + 28);
        valid &= dir_len >= 36 + 28 * num_entries;
    }
    if !valid {
        et.warn("Invalid DR4 directory");
        return if out.is_some() { Dr4::Undef } else { Dr4::Status(0) };
    }
    let mut new_tags = None;
    if out.is_some() {
        new_tags = Some(et.get_new_tag_info_hash(&[t]));
    } else {
        et.verbose_dir("DR4", Some(num_entries), Some(dir_len));
    }
    for index in 0..num_entries {
        let entry = pos + 36 + 28 * index;
        if entry + 28 > dir_end {
            break;
        }
        let Some(e) = Dr4Entry::read(&data, pos, entry, dir_end) else { continue };
        match &new_tags {
            Some(new) => e.write(et, t, &mut data, new),
            None => e.extract(et, t, &data, data_pos, index),
        }
    }
    if !is_writing {
        return Dr4::Status(1);
    }
    let new = data.substr(pos, dir_len);
    match (&dir.raf, out) {
        (Some(_), Some(out)) => Dr4::Status(if out.write(new) { 1 } else { -1 }),
        _ => Dr4::Data(new),
    }
}

/// Should all data be extracted as a block? This is the case if the tag was requested, or
/// when copying tags unless it is excluded.
fn wants_block(et: &ExifTool, lc_tag: &str) -> bool {
    (et.flag("TAGS_FROM_FILE") && !et.excl_tag_lookup.contains(lc_tag.as_bytes())) || et.is_requested(lc_tag)
}

/// An entry of the DR4 directory.
struct Dr4Entry {
    /// Position of the entry
    entry: i64,
    tag: i64,
    /// Format code
    fmt: i64,
    flags: [i64; 3],
    /// Position and length of the value
    off: i64,
    len: i64,
    format: String,
    /// The value, for formats that can't be read by `HandleTag`
    val: Sv,
}

impl Dr4Entry {
    /// Read an entry. Returns `None` if the value isn't in the directory.
    fn read(data: &PStr, start: i64, entry: i64, dir_end: i64) -> Option<Dr4Entry> {
        let word = |i: i64| get32u(data, entry + 4 * i);
        let (tag, fmt, off, len) = (word(0), word(1), word(5) + start, word(6));
        if off + len >= dir_end {
            return None;
        }
        let format = pdata!("CanonVRD.pm/vrdFormat").lookup_int(fmt).map(|n| n.text());
        let mut val = Sv::Undef;
        if format.is_none() {
            val = unpack1("H*", &data.substr(off, len));
        } else if format == Some("double") && len == 8 {
            // avoid teeny weeny values
            val = read_value(data, off, "double", None, Some(len));
            if val.to_num().abs() < 1e-100 {
                val = Sv::Int(0);
            }
        }
        let format = format.unwrap_or("undef").to_string();
        Some(Dr4Entry { entry, tag, fmt, flags: [word(2), word(3), word(4)], off, len, format, val })
    }

    /// ID of the tag for one of the flags
    fn flag_id(&self, i: usize) -> TagId {
        TagId::from(format!("0x{:x}.{i}", self.tag))
    }

    fn extract(self, et: &mut ExifTool, t: Table, data: &PStr, data_pos: i64, index: i64) {
        let flag_ids = [0, 1, 2].map(|i| self.flag_id(i));
        // - the first flag is an on/off flag
        // - the second may be an "is default" flag
        // - the third changed to 0 when some unsharp mask settings were changed
        let [f0, f1, f2] = self.flags;
        let parms = Parms {
            data_pos: Some(data_pos),
            index: Some(index),
            format: Some(self.format.into()),
            extra: Some(format!(", fmt={} flags={f0},{f1},{f2}", self.fmt).into()),
            ..Parms::at(data, self.off, self.len)
        };
        et.handle_tag_with(t, self.tag, self.val, parms);
        for (id, flag) in flag_ids.into_iter().zip(self.flags) {
            if t.contains(&id) {
                et.handle_tag(t, id, flag);
            }
        }
    }

    fn write(mut self, et: &mut ExifTool, t: Table, data: &mut PStr, new_tags: &crate::write::writer::TagsById) {
        // write (binary data) subdirectory if it exists
        let info = et.get_tag_info(t, self.tag);
        if let Some((info, sub)) = info.and_then(|t| t.sub_dir().map(|s| (t, s))) {
            let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else { return };
            let mut dir = DirInfo {
                data_pt: Some(data.clone()),
                dir_start: Some(self.off),
                dir_len: Some(self.len),
                dir_name: Some(info.name()),
                ..DirInfo::default()
            };
            let changed = et.w.changed;
            match et.write_directory(&mut dir, sub_table) {
                Some(new) if new.len() as i64 == self.len => *data = data.splice(self.off, self.len, new),
                _ => et.w.changed = changed, // didn't change anything after all
            }
            return;
        }
        // loop through main tag and flags (don't yet consider flag 2)
        for (i, id) in [TagId::Int(self.tag), self.flag_id(0), self.flag_id(1)].iter().enumerate() {
            let Some(info) = new_tags.get(id) else { continue };
            if i > 0 {
                self.off = self.entry + 4 + 4 * i as i64;
                self.format = "int32u".into();
                self.len = 4;
                self.val = Sv::Undef;
            }
            if self.val.is_undef() {
                self.val = read_value(data, self.off, &self.format, None, Some(self.len));
            }
            let Some(nv) = et.get_new_value_hash(info, None) else { continue };
            let new = et.get_new_value(&nv);
            if et.is_overwriting(&nv, Some(&self.val)) == 0 {
                continue;
            }
            let Some(new) = new else { continue };
            let count = self.len / format_size(&self.format).max(1);
            if let Some(bytes) = write_value(&new, &self.format, Some(count)) {
                *data = data.splice(self.off, bytes.len() as i64, &bytes);
                et.verbose_value(format!("- CanonVRD:{}", info.name()), &self.val, "");
                et.verbose_value(format!("+ CanonVRD:{}", info.name()), &new, "");
                et.w.changed += 1;
            }
        }
    }
}

// ---- files and trailers -------------------------------------------------------------

/// Read or write a Canon VRD file. Returns 1 if this was one, 0 if not, or -1 on write error.
///
/// @perl Image::ExifTool::CanonVRD::ProcessVRD
pub fn process_vrd(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let buff = raf.read(HEADER_LEN);
    // initialize write directories if necessary
    if let Some(out) = dir.out_file.clone() {
        if let Sv::Hash(map) = pdata!("CanonVRD.pm/vrdMap").to_sv() {
            et.init_write_dirs_map(&map.borrow(), Some("XMP"), None);
        }
        if buff.is_empty() {
            return create_vrd(et, &out);
        }
    }
    if buff.len() as i64 != HEADER_LEN || !buff.starts_with(MAGIC) {
        return 0;
    }
    et.set_file_type();
    dir.dir_name = Some("CanonVRD".into()); // set directory name for verbose output
    match process_canon_vrd(et, dir, t) {
        n @ ..0 => return n,
        0 => {
            et.warn("Format error in VRD file");
        }
        _ => {}
    }
    1
}

/// Create new VRD file from scratch.
fn create_vrd(et: &mut ExifTool, out: &OutFile) -> i64 {
    if let Some(new) = et.get_new_extra("CanonVRD").0.filter(Sv::truthy) {
        et.vprint(0, "  Writing CanonVRD as a block\n");
        if !out.write(new.data()) {
            return -1;
        }
        et.set("DidCanonVRD", 1);
        et.w.changed += 1;
        return 1;
    }
    // allow VRD to be created from individual tags
    if et.w.adds_dir("CanonVRD") {
        if let Some(new) = create_canon_vrd(et) {
            if !out.write(new) {
                return -1;
            }
            et.w.changed += 1;
            return 1;
        }
    }
    et.error("No CanonVRD information to write");
    1
}

/// Create VRD data from the new values. `None` if there was an error.
pub fn create_canon_vrd(et: &mut ExifTool) -> Option<PStr> {
    let out = OutFile::mem();
    let mut dir = DirInfo { out_file: Some(out.clone()), ..DirInfo::default() };
    (process_canon_vrd(et, &mut dir, table("CanonVRD::Main")) > 0).then(|| out.take())
}

/// Write VRD data record as a block. Returns the data, which may be empty.
///
/// @perl Image::ExifTool::CanonVRD::WriteCanonVRD
fn write_canon_vrd(et: &mut ExifTool, _: &mut DirInfo, _: Table) -> Option<PStr> {
    let (val, nv) = et.get_new_extra("CanonVRD");
    let val = val.unwrap_or_else(|| "".into());
    if et.is_overwriting(&nv?, Some(&val)) == 0 {
        return None;
    }
    et.w.changed += 1;
    Some(val.data())
}

/// Write DR4-type CanonVRD edit record. Returns the VRD data block, which is empty if it is
/// deleted, or `None` on error.
///
/// @perl Image::ExifTool::CanonVRD::WriteCanonDR4
pub fn write_canon_dr4(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<PStr> {
    let (val, nv) = et.get_new_extra("CanonDR4");
    if let Some(val) = val {
        if et.is_overwriting(&nv?, Some(&val)) == 0 {
            return None;
        }
        et.vprint(0, "  Writing CanonDR4 as a block\n");
        et.w.changed += 1;
        return Some(wrap_dr4(&val.data()));
    }
    let out = OutFile::mem();
    dir.out_file = Some(out.clone());
    (process_canon_vrd(et, dir, t) > 0).then(|| out.take())
}

/// Read or write CanonVRD information from a VRD file, a trailer (at a distance of `offset`
/// from the end of the file), or data in memory. New information is created if there is an
/// output file but no input.
///
/// Returns 1 on success, 0 if this isn't valid VRD data, or -1 on write error. The start and
/// the length of the existing data are stored in `data_pos` and `dir_len`.
///
/// @perl Image::ExifTool::CanonVRD::ProcessCanonVRD
pub fn process_canon_vrd(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let from_file = dir.raf.is_some();
    let mut created = false;
    let raf = match (&dir.raf, &dir.data_pt) {
        (Some(raf), _) => raf.clone(),
        (None, Some(data)) => Raf::from_data(data.clone()),
        (None, None) if dir.out_file.is_none() => return 1,
        (None, None) => {
            // create blank VRD data from scratch
            et.vprint(0, "  Creating CanonVRD trailer\n");
            created = true;
            Raf::from_data([blank_header(), blank_footer()].concat())
        }
    };
    // the footer and the header each begin with "CANON OPTIONAL DATA\0" and contain an int32u
    // giving the size of the contained data
    if !raf.seek(-FOOTER_LEN - dir.offset.unwrap_or(0), 2) {
        return 0;
    }
    // read and validate the footer
    let Some(footer) = raf.read_exact(FOOTER_LEN).filter(|d| d.starts_with(MAGIC)) else { return 0 };
    let dir_len = be32(&footer, 20) + WRAP_LEN; // size including header+footer
    // read and validate the header
    let mut header = None;
    if dir_len < 0x8000_0000 && raf.seek(-dir_len, 1) {
        header = raf.read_exact(HEADER_LEN).filter(|d| d.starts_with(MAGIC) && raf.seek(-HEADER_LEN, 1));
    }
    let Some(header) = header else {
        et.warn("Bad CanonVRD trailer");
        return 0;
    };
    // set variables returned in dirInfo hash
    dir.data_pos = Some(raf.tell());
    dir.dir_len = Some(dir_len);
    // (the data starts at the header unless DirStart is 0)
    let data = if from_file || dir.start() != 0 {
        let Some(d) = raf.read_exact(dir_len) else {
            et.warn("Error reading CanonVRD data");
            return 0;
        };
        d
    } else {
        raf.mem_data().unwrap_or_default()
    };
    if let Some(out) = dir.out_file.clone() {
        if !created {
            et.vprint(0, "  Rewriting CanonVRD trailer\n");
        }
        return match rewrite_vrd(et, dir, data, dir_len) {
            Some(new) if !new.is_empty() && !out.write(&new) => -1,
            _ => 1,
        };
    }
    if (et.verbose() > 0 || et.is_dump()) && from_file {
        et.dump_trailer(dir);
    }
    let blocks = process_blocks(et, dir, data.clone(), dir_len, false);
    // extract CanonVRD block if copying tags, or if requested (and not DR4 info)
    if !blocks.is_dr4 && wants_block(et, "canonvrd") {
        // (ExifTool only returns the header if the data was in memory)
        et.found_tag("CanonVRD", Sv::str(if from_file { data } else { header }));
    }
    1
}

/// Edit VRD data. Returns the data to be written, or `None` if there is an error.
fn rewrite_vrd(et: &mut ExifTool, dir: &DirInfo, data: PStr, dir_len: i64) -> Option<PStr> {
    // exit quickly if writing and no CanonVRD tags are being edited
    if !et.w.edits_any_dir("CanonVRD") {
        et.vprint(0, format!("{}  [nothing changed in CanonVRD]\n", et.indent));
        return Some(data);
    }
    // delete CanonVRD information if specified
    let is_vrd = et.file_type == "VRD";
    let delete = et.w.deletes("CanonVRD")
        || (et.w.deletes("Trailer") && !is_vrd)
        // also delete if writing as a block (will get added back again later)
        || (et.has_new_extra("CanonVRD") && !is_version4(&data))
        || (et.has_new_extra("CanonDR4") && is_version4(&data));
    let vrd_block = |et: &mut ExifTool| et.get_new_extra("CanonVRD").0.filter(Sv::truthy).map(|v| v.data());
    if delete {
        if !is_vrd {
            et.vprint(0, "  Deleting CanonVRD trailer\n");
            et.w.changed += 1;
            return Some(PStr::EMPTY);
        }
        let new = vrd_block(et);
        if new.is_some() {
            et.vprint(0, "  Writing CanonVRD as a block\n");
            et.set("DidCanonVRD", 1);
            et.w.changed += 1;
        } else {
            et.error("Can't delete all CanonVRD information from a VRD file");
            // (ExifTool has already copied the data if the output is in memory)
            return dir.out_file.as_ref().is_some_and(|out| out.is_mem() && out.tell() == 0).then_some(data);
        }
        return new;
    }
    // write now and return if CanonVRD was set as a block
    let mut block = vrd_block(et).map(|v| (v, "VRD"));
    if block.is_none() {
        // must wrap DR4 data with the VRD header/footer and edit record
        block = et.get_new_extra("CanonDR4").0.filter(Sv::truthy).map(|v| (wrap_dr4(&v.data()), "DR4"));
    }
    if let Some((new, kind)) = block {
        et.vprint(0, format!("  Writing Canon{kind} as a block\n"));
        et.set("DidCanonVRD", 1);
        et.w.changed += 1;
        return Some(new);
    }

    let blocks = process_blocks(et, dir, data, dir_len, true);
    let mut data = blocks.data;
    // create XMP block if necessary (CRW/VRD files only)
    if et.w.adds_dir("CanonVRD") && !blocks.did_xmp {
        let mut sub = DirInfo { parent: Some("CanonVRD".into()), ..DirInfo::default() };
        if let Some(new) = et.write_directory(&mut sub, table("XMP::Main")).filter(PStr::truthy) {
            let block = [&set32(0xffff_00f6)[..], &set32(new.len() as i64), &new].concat();
            data = data.splice(-FOOTER_LEN, 0, block);
            // update the new VRD length in the header/footer
            data = set_length(&data, data.len() as i64);
        }
    }
    // write CanonVRD trailer unless it is empty
    if data.is_empty() {
        et.vprint(0, "  Deleting CanonVRD trailer\n");
    }
    Some(data)
}

/// Result of [`process_blocks`].
struct Blocks {
    data: PStr,
    is_dr4: bool,
    did_xmp: bool,
}

/// Loop through the VRD blocks, and extract or edit what is in them.
fn process_blocks(et: &mut ExifTool, dir: &DirInfo, data: PStr, mut dir_len: i64, writing: bool) -> Blocks {
    let mut r = Blocks { data, is_dr4: false, did_xmp: false };
    let t = table("CanonVRD::Main");
    let data_pos = dir.pos();
    set_order(Order::Big); // VRD header/footer is big-endian
    let mut pos = HEADER_LEN; // start at end of header
    let mut block_type = 0;
    loop {
        let end = dir_len - FOOTER_LEN; // end of last VRD block (and start of footer)
        let mut len = end; // (invalid)
        if pos + 8 <= end {
            block_type = get32u(&r.data, pos);
            len = get32u(&r.data, pos + 4);
        } else if pos == end {
            break;
        }
        r.is_dr4 |= block_type == 0xffff_00f7;
        pos += 8; // move to start of block
        if pos + len > end {
            et.warn("Possibly corrupt CanonVRD block");
            break;
        }
        if et.verbose() > 1 && !writing {
            let addr = pos + data_pos;
            et.vprint(1, format!("  CanonVRD block 0x{block_type:08x} ({len} bytes at offset 0x{addr:x})\n"));
            let opts = DumpOpts { len: Some(len), start: pos, addr: Some(addr), ..DumpOpts::default() };
            et.verbose_dump(&r.data, opts);
        }
        let Some(info) = block_info(et, t, block_type) else {
            pos += len; // step to next block
            continue;
        };
        let Some(sub) = info.sub_dir() else {
            et.handle_tag(t, block_type, Sv::str(r.data.substr(pos, len)));
            pos += len;
            continue;
        };
        let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else { break };
        let mut sub_dir = DirInfo {
            data_pt: Some(r.data.clone()),
            data_len: Some(r.data.len() as i64),
            data_pos: Some(data_pos),
            dir_start: Some(pos),
            dir_len: Some(len),
            dir_name: Some(info.name()),
            parent: Some("CanonVRD".into()),
            out_file: dir.out_file.clone(),
            ..DirInfo::default()
        };
        if !writing {
            et.process_directory(&mut sub_dir, sub_table);
            pos += len;
            continue;
        }
        // set flag indicating we did this directory
        r.did_xmp |= info.name() == "XMP";
        let new = if et.has_new_value(&info) {
            // write as a block
            et.vprint(0, format!("Writing {} as a block\n", info.name()));
            let new = et.get_new_value_hash(&info, None).and_then(|nv| et.get_new_value(&nv));
            et.w.changed += 1;
            Some(new.map_or(PStr::EMPTY, |v| v.data()))
        } else {
            et.write_directory(&mut sub_dir, sub_table)
        };
        // update data with new directory
        if let Some(new) = new {
            r.data = if !new.is_empty() || !(et.file_type == "CRW" || et.file_type == "VRD") {
                // replace with new block (updating the block length word)
                r.data.splice(pos - 4, len + 4, [&set32(new.len() as i64)[..], &new].concat())
            } else {
                // remove block totally (CRW/VRD files only)
                r.data.splice(pos - 8, len + 8, "")
            };
            // make necessary adjustments if block changes length
            let diff = r.data.len() as i64 - dir_len;
            if diff != 0 {
                pos += diff;
                dir_len += diff;
                // update the new VRD length in the header/footer
                r.data = set_length(&r.data, dir_len);
            }
        }
        pos += len; // step to next block
    }
    r
}

/// Definition for a type of block. Unknown types are only used with the Unknown option.
fn block_info(et: &ExifTool, t: Table, block_type: i64) -> Option<TagRef> {
    if let Some(info) = t.info(block_type) {
        return Some(info);
    }
    if et.unknown() == 0 {
        return None;
    }
    let info: TagInfo = taginfo! {
        "Name" => format!("CanonVRD_0x{block_type:08x}"),
        "Description" => format!("CanonVRD 0x{block_type:08x}"),
        "Binary" => 1,
    };
    Some(add_tag_to_table(t, block_type, info, false))
}

crate::subs! { "Image::ExifTool::CanonVRD" =>
    Process ProcessCanonVRD = process_canon_vrd;
    Write WriteCanonVRD = write_canon_vrd;
    Write WriteCanonDR4 = write_canon_dr4;
    Both ProcessEditData = (process_edit_data, write_edit_data);
    Process ProcessIHL = process_ihl;
    Process ProcessIHLExif = process_ihl_exif;
    Both ProcessDR4 = (process_dr4, write_dr4);
    Process ProcessVRD = process_vrd;
    Val ToneCurvePrint = |_, a| tone_curve_print(&a[0]);
    Val ToneCurvePrintInv = |_, a| tone_curve_print_inv(&a[0]);
    Val WrapDR4 = |_, a| Sv::str(wrap_dr4(&a[0].data()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dr4_in_vrd() {
        let data = wrap_dr4(b"IIII\x04\0\x04\0abc");
        assert_eq!(data.len(), 0x5c + 8 + 4 + 11 + 4);
        assert!(data.starts_with(b"CANON OPTIONAL DATA\0\0\x01\0\0\0\0\0\x1b\xff\xff\0\xf7\0\0\0\x13\0\0\0\x0bIIII"));
        assert!(is_version4(&data));
        assert_eq!(data.slice(51..75), b"\0\0\0\0CANON OPTIONAL DATA\0");
        assert_eq!(be32(&data, data.len() - 0x2c), 27);
        assert!(data.ends_with(b"\0\0\xff\xd9"));
    }

    #[test]
    fn tone_curves() {
        let zeros = " 0".repeat(14);
        let val = format!("3 0 0 100 120 255 255{zeros}");
        assert!(tone_curve_print(&val.as_str().into()).str_eq("(0,0) (100,120) (255,255)"));
        assert!(tone_curve_print(&"1 2 3".into()).str_eq("1 2 3"));
        let too_many = format!("11{}", " 1".repeat(20));
        assert!(tone_curve_print(&too_many.as_str().into()).str_eq(&too_many));
    }
}
