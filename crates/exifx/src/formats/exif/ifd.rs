// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading of IFDs, the directories of TIFF. They are used by EXIF, and by the maker notes
//! of most cameras.
//!
//! An IFD has the number of entries, an entry of 12 bytes for each tag (tag ID, format,
//! number of values, and the value or its offset), and the offset of the next IFD. Real
//! files break these rules in many ways, so most of the code here is about finding out
//! where a value really is, and about what to do if it isn't there.

use super::{format_bytes, format_name, format_number, is_int_format, next_offset_name, tag_name, BINARY_DATA_LIMIT};
use crate::engine::binary::{byte_order, get16u, get32u, read_value, read_value_rat, set_order, Order};
use crate::engine::convert::is_int;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::dirs::TagLookup;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, Table};
use crate::engine::tag::{Expr, SubDir, TagId, TagRef};
use crate::engine::{registry, ExifTool};
use crate::formats::{maker_notes, mwg};
use crate::formats::validate::{validate_exif, validate_offset_info};
use crate::perl::eval::Vars;
use crate::perl::regex::split_words;
use crate::perl::{num, warn, HashRef, PStr, Sv};
use crate::rx;
use crate::write::exif::{add_image_data_hash, get_off_list, rebuild_maker_notes, validate_ifd};
use crate::write::state::LeicaTrailer;
use std::rc::Rc;

/// Values that are kept while reading an IFD, for checking or hashing the image data.
#[derive(Default)]
pub struct OffsetInfo(Vec<(i64, Option<TagRef>, Sv)>);

impl OffsetInfo {
    /// Set the value of a tag. The definition is given for offsets and sizes.
    pub fn set(&mut self, id: i64, tag: Option<&TagRef>, val: impl Into<Sv>) {
        self.remove(id);
        self.0.push((id, tag.cloned(), val.into()));
    }

    pub fn remove(&mut self, id: i64) {
        self.0.retain(|x| x.0 != id);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Value of a tag that isn't an offset or size.
    pub fn value(&self, id: i64) -> Sv {
        self.0.iter().find(|x| x.0 == id && x.1.is_none()).map_or(Sv::Undef, |x| x.2.clone())
    }

    /// Definition and value of an offset or size.
    pub fn pair(&self, id: i64) -> Option<(TagRef, Sv)> {
        self.0.iter().find(|x| x.0 == id).and_then(|x| Some((x.1.clone()?, x.2.clone())))
    }

    /// IDs of all tags. (They are sorted as text, not as numbers.)
    pub fn ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.0.iter().map(|x| x.0).collect();
        ids.sort_by_key(i64::to_string);
        ids
    }
}

/// Reason to stop with an entry.
enum Stop {
    /// Continue with the next entry (`next`).
    Entry,
    /// Give up on the directory (`return 0`).
    Directory,
}

type Step = Result<(), Stop>;

/// An IFD while it is being read.
struct Ifd {
    table: Table,
    data: PStr,
    /// Position of the data in the file (relative to `base`).
    data_pos: i64,
    data_len: i64,
    /// Start of the IFD in the data.
    start: i64,
    len: i64,
    /// End of the entries in the data.
    end: i64,
    entries: i64,
    /// Bytes in the data after the last entry.
    bytes_from_end: i64,
    base: i64,
    /// The base before it was corrected.
    first_base: i64,
    raf: Option<Raf>,
    /// `$dirName`
    name: PStr,
    /// `$dir`: name for messages, which is more descriptive for sub-directories of maker
    /// notes.
    label: PStr,
    in_maker_notes: bool,
    /// Is this the main EXIF table?
    is_exif: bool,
    /// Verbose level, or -1 for an HTML dump, or -2 to validate.
    verbose: i64,
    validate: bool,
    html: bool,
    calc_hash: bool,
    save_format: bool,
    save_bin: bool,
    /// Character set of strings, if it was specified.
    charset: Option<String>,
    /// Name of the offset of this IFD in the HTML dump, and of the next.
    off_name: Option<String>,
    next_off_name: Option<String>,
    warn_count: i64,
    /// ID of the previous tag (only for verbose output and validation).
    last_id: i64,
    /// End of the values so far, for functions that correct offsets.
    val_end: i64,
    /// Position, size and name of the values so far (only for validation).
    val_pos: Vec<(i64, i64, String)>,
    /// Sorted offsets of the values, if they were needed.
    off_list: Option<Vec<i64>>,
    offset_info: OffsetInfo,
}

/// An entry of an IFD, and its value.
struct Entry {
    index: i64,
    /// Position of the entry in the data of the IFD.
    pos: i64,
    id: i64,
    /// Number and name of the format in which the value is read.
    format: i64,
    format_name: PStr,
    /// Format in the file, if it is different.
    orig_format: Option<String>,
    /// Name of the format in the file.
    file_format: &'static str,
    count: i64,
    size: i64,
    /// Bytes that are available.
    read_size: i64,
    tag: Option<TagRef>,
    /// The definition of the tag depends on its value.
    needs_value: bool,
    /// Data containing the value, and its position in the file (relative to the base).
    data: PStr,
    data_pos: i64,
    data_len: i64,
    /// Start of the value in the data.
    ptr: i64,
    /// The value couldn't be read.
    bad: bool,
    /// There is no data at all for the value.
    missing: bool,
    /// The value isn't an integer, but should be.
    wrong_format: bool,
    val: Sv,
    rational: Option<PStr>,
    bin_val: Option<PStr>,
    /// Name of the offset to a sub-directory in the HTML dump.
    sub_off_name: Option<String>,
}

impl Entry {
    /// `$tagInfo ? $$tagInfo{Name} : sprintf('tag 0x%.4x', $tagID)`
    fn tag_name(&self) -> String {
        match &self.tag {
            Some(t) => t.name().to_string(),
            None => format!("tag 0x{:04x}", self.id),
        }
    }

    /// Name of the current format, for messages.
    fn format_number_name(&self) -> &'static str {
        format_name(self.format).unwrap_or_default()
    }

    /// Is the format one of those that aren't split into values?
    fn is_block(&self) -> bool {
        matches!(&self.format_name[..], b"undef" | b"string" | b"binary")
    }
}

/// Process an EXIF directory. Returns 1 on success, or 0 with a warning.
///
/// @perl Image::ExifTool::Exif::ProcessExif
pub fn process_exif(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(mut ifd) = Ifd::new(et, dir, table) else { return 0 };
    let Some(mut success) = ifd.locate(et, dir) else { return 0 };
    ifd.fix_base(et, dir);
    ifd.patch_40d(et);

    // make sure that Compression and SubfileType are defined for this IFD (for Condition's)
    et.set("Compression", "");
    et.set("SubfileType", "");

    // loop through all entries in an EXIF directory (IFD)
    let mut index = 0;
    while index < ifd.entries {
        match ifd.read_entry(et, dir, index) {
            Ok(()) | Err(Stop::Entry) => index += 1,
            Err(Stop::Directory) => return 0,
        }
    }
    if !ifd.offset_info.is_empty() {
        // calculate image data hash if requested
        if ifd.calc_hash {
            add_image_data_hash(et, dir, &ifd.offset_info);
        }
        // validate image data offsets for this IFD (note: modifies the offset information)
        if ifd.validate {
            validate_offset_info(et, &mut ifd.offset_info, &ifd.name.to_text(), ifd.in_maker_notes);
        }
    }
    match dir.multi {
        // scan for subsequent IFD's if specified
        Some(1..) if ifd.bytes_from_end >= 4 => success = ifd.next_ifds(et, dir, success),
        // return necessary parameters for parsing next IFD
        Some(_) => {
            dir.set("DirEnd", ifd.end);
            dir.set("OffsetName", ifd.next_off_name);
            dir.set("BytesFromEnd", ifd.bytes_from_end);
        }
        None => {}
    }
    i64::from(success)
}

// ---- the directory -------------------------------------------------------------------

impl Ifd {
    /// Set up everything that doesn't depend on the data. `None` if the directory should be
    /// ignored.
    fn new(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<Ifd> {
        let mut name = dir.name();
        let base = dir.base();
        let group0 = table.group(0);
        let in_maker_notes = group0 == "MakerNotes";
        let is_exif = table.name() == "Image::ExifTool::Exif::Main";
        let validate = et.options.validate.truthy();

        if name == "MakerNotes" {
            check_maker_notes(et, dir);
        }
        // set flag to calculate image data hash if requested
        let calc_hash = et.image_hash.is_some()
            && (et.file_type == "TIFF" && base == 0 && !in_maker_notes || et.file_type == "RAF" && name == "FujiIFD");
        // set encoding to assume for strings
        let charset = &et.options.charset_exif;
        let charset = (group0 == "EXIF" && charset.truthy()).then(|| charset.to_text());
        if name == "IFD0" && is_exif && !check_exif_location(et, validate) {
            return None;
        }
        // mix the HTML dump and Validate into verbose so we can test for all at once
        let html = et.is_dump();
        let verbose = match et.verbose() {
            _ if html => -1,
            0 if validate => -2,
            v => v,
        };
        if name == "EXIF" {
            name = "IFD0".into();
            dir.dir_name = Some(name.clone());
        }
        if (name == "IFD0" || name == "SubIFD") && dir.multi.is_none() {
            dir.multi = Some(1);
        }
        // get a more descriptive name for MakerNote sub-directories
        let label = dir.get("Name");
        let label = if label.truthy() && in_maker_notes && !label.to_pstr().starts_with(b"MakerNote") {
            label.to_pstr()
        } else {
            name.clone()
        };
        let data_len = dir.data_len.unwrap_or(0);
        let start = dir.start();
        Some(Ifd {
            table,
            data: dir.data(),
            data_pos: dir.pos(),
            data_len,
            start,
            len: dir.dir_len.filter(|n| *n != 0).unwrap_or(data_len - start),
            end: 0,
            entries: 0,
            bytes_from_end: 0,
            base,
            first_base: base,
            raf: dir.raf.clone(),
            name,
            label,
            in_maker_notes,
            is_exif,
            verbose,
            validate,
            html,
            calc_hash,
            save_format: et.options.save_format.truthy(),
            save_bin: et.options.save_bin.truthy(),
            charset,
            off_name: None,
            next_off_name: None,
            warn_count: 0,
            last_id: -1,
            val_end: 0,
            val_pos: Vec::new(),
            off_list: None,
            offset_info: OffsetInfo::default(),
        })
    }

    /// Warning about the contents of the IFD, which is minor in maker notes.
    fn warn(&self, et: &mut ExifTool, msg: String) -> bool {
        et.warn_minor(msg, i64::from(self.in_maker_notes))
    }

    /// Find the entries, and read the IFD from the file if it isn't in the data. Returns
    /// false if only a part of it could be read, or `None` if it can't be used at all.
    fn locate(&mut self, et: &mut ExifTool, dir: &mut DirInfo) -> Option<bool> {
        let mut success = true;
        let mut complete = false;
        if self.start >= 0 && self.start <= self.data_len - 2 {
            // make sure data is large enough (patches bug in Olympus subdirectory lengths)
            self.set_entries(get16u(&self.data, self.start));
            complete = true;
            let size = self.end - self.start;
            if size > self.len {
                if (self.verbose > 0 || self.validate) && !dir.flag("SubIFD") {
                    let short = size - self.len;
                    shorten_indent(et); // keep indent the same
                    et.warn(format!("Short directory size for {} (missing {short} bytes)", self.label));
                    et.indent.push_str("| ");
                }
                complete = self.end <= self.data_len; // read from file if necessary
            }
        }
        if !complete {
            success = self.read_from_file(dir);
            if success {
                self.set_entries(get16u(&self.data, self.start));
            } else {
                self.warn(et, format!("Bad {} directory", self.label));
                let inside = self.start >= 0 && self.start + self.len <= self.data.len() as i64;
                if !self.in_maker_notes || self.len < 14 || !inside {
                    return None;
                }
                self.set_entries((self.len - 2) / 12); // read what we can
                et.patch16(dir, self.start, self.entries);
                self.data = dir.data();
            }
        }
        if self.verbose > 0 {
            et.verbose_dir_order(&self.name, Some(self.entries), None);
        }
        self.bytes_from_end = self.data_len - self.end;
        if self.bytes_from_end < 4 && self.bytes_from_end != 2 && self.bytes_from_end != 0 {
            et.warn(format!("Illegal {} directory size ({} entries)", self.label, self.entries));
            return None;
        }
        Some(success)
    }

    fn set_entries(&mut self, count: i64) {
        self.entries = count;
        self.end = self.start + 2 + 12 * count;
    }

    /// Read the IFD from the file, and update the description of the directory.
    fn read_from_file(&mut self, dir: &mut DirInfo) -> bool {
        let Some(raf) = &self.raf else { return false };
        // read the count of entries in this IFD
        let offset = self.start + self.data_pos;
        if !raf.seek(offset + self.base, 0) {
            return false;
        }
        let Some(count) = raf.read_exact(2) else { return false };
        let size = 12 * get16u(&count, 0);
        // also read next IFD pointer if available
        let entries = raf.read(size + 4);
        if (entries.len() as i64) < size {
            return false;
        }
        self.data = [&count[..], &entries].concat().into();
        self.data_pos = offset;
        self.data_len = self.data.len() as i64;
        self.start = 0;
        self.len = self.data_len;
        dir.data_pt = Some(self.data.clone());
        dir.data_pos = Some(offset);
        dir.data_len = Some(self.data_len);
        dir.dir_start = Some(0);
        dir.dir_len = Some(self.len);
        true
    }

    /// Fix base offset for maker notes if necessary, and show the structure of the IFD in
    /// the HTML dump.
    fn fix_base(&mut self, et: &mut ExifTool, dir: &mut DirInfo) {
        let maker_addr = dir.get("MakerNoteAddr").defined().map(|v| v.to_int());
        if maker_addr.is_some() {
            dir.set("MakerNoteAddr", Sv::Undef);
            if maker_notes::fix_base(et, dir) != 0 {
                self.base = dir.base();
                self.data_pos = dir.pos();
            }
        }
        if self.html {
            self.dump_header(et, dir, maker_addr);
        }
    }

    fn dump_header(&mut self, et: &mut ExifTool, dir: &DirInfo, maker_addr: Option<i64>) {
        self.off_name = dir.get("OffsetName").defined().map(|v| v.to_text());
        let off_name = self.off_name.clone();
        let mut name = self.label.to_string();
        if name == "MakerNotes" && dir.flag("Name") {
            name = dir.get("Name").to_text();
        }
        let pos = self.data_pos + self.base;
        if let Some(addr) = maker_addr {
            let header_len = self.start + pos - addr;
            if header_len > 0 {
                et.hdump(addr, header_len, "MakerNotes header", Some(&name), 0, None);
            }
        }
        if !dir.flag("NoDumpEntryCount") {
            let tip = format!("Entry count: {}", self.entries);
            et.hdump(self.start + pos, 2, &format!("{name} entries"), Some(&tip), 0, off_name.as_deref());
        }
        let mut tip = None;
        let mut class = off_name.clone();
        if self.bytes_from_end >= 4 {
            let digits = self.label.iter().rev().take_while(|b| b.is_ascii_digit()).count();
            let next = if digits > 0 { next_ifd_name(&self.label).to_string() } else { "Next IFD".into() };
            let offset = get32u(&self.data, self.end);
            tip = Some(format!("{next} offset: 0x{offset:04x}"));
            if offset != 0 {
                let n = next_offset_name(et, off_name.as_deref());
                self.next_off_name = Some(n.name);
                class = Some(n.class);
            }
        }
        et.hdump(self.end + pos, 4, "Next IFD", tip.as_deref(), 0, class.as_deref());
    }

    /// Patch for Canon EOS 40D firmware 1.0.4 bug (incorrect directory counts).
    /// (must do this before parsing directory or CameraSettings offset will be suspicious)
    fn patch_40d(&mut self, et: &mut ExifTool) {
        if !self.in_maker_notes || self.entries == 0 || et.str("Model") != "Canon EOS 40D" {
            return;
        }
        let entry = self.start + 2 + 12 * (self.entries - 1);
        let format = get16u(&self.data, entry + 2);
        if !(1..=13).contains(&format) {
            self.dump_invalid(et, entry, format);
            // adjust the number of directory entries
            self.entries -= 1;
            self.end -= 12;
        }
    }

    /// Show an entry with an unknown format in the HTML dump.
    fn dump_invalid(&self, et: &mut ExifTool, entry: i64, format: i64) {
        let pos = entry + self.data_pos + self.base;
        let tip = format!("Bad format type: {format}");
        et.hdump(pos, 12, "[invalid IFD entry]", Some(&tip), 1, self.off_name.as_deref());
    }

    /// Process the IFDs that follow in the chain.
    fn next_ifds(&mut self, et: &mut ExifTool, dir: &DirInfo, mut success: bool) -> bool {
        // use same directory information for trailing directory,
        // but change the start location (process_directory will
        // test to make sure we don't reprocess the same dir twice)
        let mut next = dir.clone();
        next.multi = Some(0); // prevent recursion
        next.set("OffsetName", self.next_off_name.clone());
        shorten_indent(et); // keep indent the same
        loop {
            let offset = get32u(&self.data, self.end);
            if offset == 0 {
                break;
            }
            next.dir_start = Some(offset - self.data_pos);
            // increment IFD number
            next.dir_name = Some(next_ifd_name(&next.name()));
            // must validate SubIFD1 because the nextIFD pointer is invalid for some RAW formats
            if next.name() != "SubIFD1" || validate_ifd(&next, None) {
                let cur = et.path.pop();
                if et.process_directory(&mut next, self.table) == 0 {
                    success = false;
                }
                et.path.extend(cur);
                if success && next.get("BytesFromEnd").to_int() >= 4 {
                    self.data = next.data();
                    self.data_pos = next.pos();
                    self.end = next.get("DirEnd").to_int();
                    continue;
                }
            } else if self.verbose != 0 || et.tiff_type == "TIFF" {
                et.warn("Ignored bad IFD linked from SubIFD");
            }
            break;
        }
        success
    }
}

/// Remove the last level from the indentation of messages.
fn shorten_indent(et: &mut ExifTool) {
    let n = et.indent.len().saturating_sub(2);
    et.indent.truncate(n);
}

/// "IFD1" after "IFD0", and "SubIFD1" after "SubIFD".
fn next_ifd_name(name: &PStr) -> PStr {
    let digits = name.iter().rev().take_while(|b| b.is_ascii_digit()).count();
    let (stem, number) = name.split_at(name.len() - digits);
    let number = num::add(&Sv::from(number), &Sv::Int(1));
    [stem, &number.to_pstr()[..]].concat().into()
}

/// Check maker notes for problems with CR3 files and with the byte order.
fn check_maker_notes(et: &mut ExifTool, dir: &DirInfo) {
    // warn for incorrect maker notes in CR3 files
    if et.str("FileType") == "CR3" && dir.parent() == "ExifIFD" {
        et.warn_minor("MakerNotes shouldn't exist ExifIFD of CR3 image", 1);
    }
    let order = et.get("ExifByteOrder");
    if dir.tag_info.as_ref().is_some_and(|t| t.flag("MakerNotes")) && order.truthy() {
        let current = byte_order().name();
        if !order.str_eq(current) {
            et.found_tag("MakerNoteByteOrder", current);
        }
    }
}

/// Check that EXIF is at its standard location. Returns false if it should be ignored
/// because it isn't (in strict MWG compatibility mode).
fn check_exif_location(et: &mut ExifTool, validate: bool) -> bool {
    let strict = mwg::is_strict();
    if !(validate || strict) || !matches!(&et.file_type[..], b"JPEG" | b"TIFF" | b"PSD") {
        return true;
    }
    let path = et.metadata_path();
    if matches!(&path[..], b"JPEG-APP1-IFD0" | b"TIFF-IFD0" | b"PSD-EXIFInfo-IFD0") {
        if !et.doc_num.truthy() {
            if et.flag("HasExif") {
                et.warn(format!("Duplicate EXIF at {path}"));
            }
            et.set("HasExif", 1);
        }
        return true;
    }
    if strict {
        et.warn(format!("Ignored non-standard EXIF at {path}"));
        return false;
    }
    et.warn_minor(format!("Non-standard EXIF at {path}"), 1);
    true
}

// ---- entries --------------------------------------------------------------------------

impl Ifd {
    /// Read an entry, and store its value or process the directory it refers to.
    fn read_entry(&mut self, et: &mut ExifTool, dir: &DirInfo, index: i64) -> Step {
        if self.warn_count > 10 && et.warn_minor(format!("Too many warnings -- {} parsing aborted", self.label), 2) {
            return Err(Stop::Directory);
        }
        let mut e = self.start_entry(et, index)?;
        if self.save_format {
            save_format(et, e.file_format);
        }
        self.fix_count(&mut e);
        if self.validate && !self.in_maker_notes {
            let lookup = match &e.tag {
                Some(t) => TagLookup::Found(t.clone()),
                None if e.needs_value => TagLookup::NeedValue,
                None => TagLookup::None,
            };
            let ifd = self.label.to_text();
            validate_exif(et, self.table, e.id, &lookup, self.last_id, &ifd, e.count, e.file_format);
        }
        e.size = e.count * format_bytes(e.format);
        e.read_size = e.size;
        if e.size > 4 {
            self.find_value(et, dir, &mut e)?;
        }
        // treat single unknown byte as int8u
        if e.format == 7 && e.count == 1 {
            e.format_name = "int8u".into();
        }
        if e.id > 0xf000 && self.is_exif && !e.bad {
            self.add_photoshop_raw_tag(&mut e);
        }
        if e.needs_value {
            e.needs_value = false;
            if !e.bad {
                // the value is required for a Condition
                let start = Sv::from(e.data.substr(e.ptr, e.read_size.min(128)));
                // (use original format name in this call -- e.format_name may have been changed to int8u)
                let format = PStr::from(e.format_number_name());
                let id = TagId::Int(e.id);
                e.tag = et.find_tag_info(self.table, &id, Some(&start), Some(&format), Some(e.count)).found();
            }
        }
        // make sure we are handling the 'ifd' format properly
        if (e.format == 13 || e.format == 18) && !e.tag.as_ref().is_some_and(|t| t.flag("SubIFD")) {
            self.warn(et, format!("{} tag 0x{:04x} IFD format not handled", self.name, e.id));
        }
        self.choose_format(et, &mut e)?;
        if !e.bad {
            self.read_entry_value(et, &mut e)?;
        }
        if self.verbose != 0 {
            self.show_entry(et, dir, &mut e)?;
        }
        let Some(tag) = e.tag.clone() else { return Ok(()) };
        if e.wrong_format || e.val.is_undef() {
            return Ok(());
        }
        if let Some(sub) = tag.sub_dir() {
            self.sub_directories(et, &mut e, &tag, &sub)?;
        }
        self.store(et, e, &tag);
        Ok(())
    }

    /// Decode an entry, and find the definition of its tag.
    fn start_entry(&mut self, et: &mut ExifTool, index: i64) -> Result<Entry, Stop> {
        let pos = self.start + 2 + 12 * index;
        let id = get16u(&self.data, pos);
        let mut format = get16u(&self.data, pos + 2);
        // (Apple uses the BigTIFF format code 16 in the maker notes of their ProRaw DNG files)
        let valid = match format {
            1..=13 | 129 => true,
            16 => self.in_maker_notes && et.str("Make") == "Apple",
            _ => false,
        };
        if !valid {
            let mapped = self.table.var("MAP_FORMAT").get(&format.to_string());
            if mapped.truthy() {
                format = mapped.to_int();
            } else {
                return Err(self.invalid_format(et, index, pos, format));
            }
        }
        let name = format_name(format).unwrap_or_default();
        let (tag, needs_value) = match et.find_tag_info(self.table, &TagId::Int(id), None, None, None) {
            TagLookup::Found(t) => (Some(t), false),
            TagLookup::NeedValue => (None, true),
            TagLookup::None => (None, false),
        };
        Ok(Entry {
            index,
            pos,
            id,
            format,
            format_name: PStr::from_static(name.as_bytes()),
            orig_format: None,
            file_format: name,
            count: get32u(&self.data, pos + 4),
            size: 0,
            read_size: 0,
            tag,
            needs_value,
            data: self.data.clone(),
            data_pos: self.data_pos,
            data_len: self.data_len,
            ptr: pos + 8,
            bad: false,
            missing: false,
            wrong_format: false,
            val: Sv::Undef,
            rational: None,
            bin_val: None,
            sub_off_name: None,
        })
    }

    /// Handle an entry with an unknown format.
    fn invalid_format(&mut self, et: &mut ExifTool, index: i64, pos: i64, format: i64) -> Stop {
        self.dump_invalid(et, pos, format);
        // warn unless the IFD was just padded with zeros
        if format != 0 || self.validate {
            self.warn(et, format!("Bad format ({format}) for {} entry {index}", self.label));
            self.warn_count += 1;
        }
        // assume corrupted IFD if this is our first entry (except Sony ILCE which have an empty first entry)
        if index != 0 || et.str("Model").starts_with(b"ILCE") {
            return Stop::Entry;
        }
        let msg = "has an invalid format. Ignoring possibly corrupted IFD";
        self.warn(et, format!("First entry for {} {msg}", self.label));
        Stop::Directory
    }

    /// Hack to patch incorrect count in Kodak SubIFD3 tags: the value ends where the next one
    /// starts.
    fn fix_count(&mut self, e: &mut Entry) {
        if e.count >= 2 || !self.table.info(e.id).is_some_and(|t| t.flag("FixCount")) {
            return;
        }
        let list = self.off_list.get_or_insert_with(|| {
            get_off_list(&self.data, self.start, self.data_pos, self.entries, self.table)
        });
        let offset = get32u(&self.data, e.ptr);
        if let Some([this, next]) = list.windows(2).find(|w| w[0] == offset).map(|w| [w[0], w[1]]) {
            let old = e.count;
            e.count = (next - this) / format_bytes(e.format);
            if old != e.count {
                e.orig_format = Some(format!("{}[{old}]", e.format_number_name()));
            }
        }
    }

    /// Find the data of a value which doesn't fit into the entry.
    fn find_value(&mut self, et: &mut ExifTool, dir: &DirInfo, e: &mut Entry) -> Step {
        if e.size > 0x7fff_ffff && !e.tag.as_ref().is_some_and(|t| t.flag("ReadFromRAF")) {
            let name = tag_name(e.id, e.tag.as_ref());
            self.warn(et, format!("Invalid size ({}) for {} {name}", e.size, self.label));
            self.warn_count += 1;
            return Err(Stop::Entry);
        }
        e.ptr = get32u(&self.data, e.ptr);
        if self.validate && !self.in_maker_notes {
            self.check_offset(et, e)?;
        }
        // fix offset if necessary
        let fix = dir.get("FixOffsets");
        if fix.truthy() {
            self.fix_offset(et, &fix.to_pstr(), e);
        }
        let warn_count = self.warn_count;
        // offset shouldn't point into TIFF header
        let mut suspect = e.ptr < 8 && !dir.flag("ZeroOffsetOK");
        // convert offset to position in the data
        if dir.flag("EntryBased") || self.table.info(e.id).is_some_and(|t| t.flag("EntryBased")) {
            e.ptr += e.pos;
        } else {
            e.ptr -= self.data_pos;
        }
        // value shouldn't overlap our directory
        suspect |= e.ptr < self.end && e.ptr + e.size > self.start;
        // load value from file if necessary
        if e.ptr < 0 || e.ptr + e.size > self.data_len {
            match self.raf.clone() {
                Some(raf) => self.load_value(et, &raf, e)?,
                None => self.find_outside(et, e),
            }
        }
        // warn about suspect offsets if they didn't already cause another warning
        if suspect
            && warn_count == self.warn_count
            && self.warn(et, format!("Suspicious {} offset for {}", self.label, e.tag_name()))
        {
            self.warn_count += 1;
            if self.verbose == 0 {
                return Err(Stop::Entry);
            }
        }
        Ok(())
    }

    /// Validate the offset of a value.
    fn check_offset(&mut self, et: &mut ExifTool, e: &Entry) -> Step {
        let name = tag_name(e.id, e.tag.as_ref());
        let label = &self.label;
        if e.ptr & 1 != 0 {
            et.warn_minor(format!("Odd offset for {label} {name}"), 1);
        }
        let end = e.ptr + e.size;
        if e.ptr < 8 || end > self.data.len() as i64 && end as f64 > known_file_size(et) {
            et.warn(format!("Invalid offset for {label} {name}"));
            self.warn_count += 1;
            return Err(Stop::Entry);
        }
        if end > self.start + self.data_pos && e.ptr < self.end + self.data_pos + 4 {
            et.warn(format!("Value for {label} {name} overlaps IFD"));
        }
        for (_, _, other) in self.val_pos.iter().filter(|v| v.0 < end && v.0 + v.1 > e.ptr) {
            et.warn(format!("Value for {label} {name} overlaps {other}"));
        }
        self.val_pos.push((e.ptr, e.size, name));
        Ok(())
    }

    /// Correct an offset with the `FixOffsets` expression of a directory.
    fn fix_offset(&mut self, et: &mut ExifTool, expr: &PStr, e: &mut Entry) {
        if self.val_end == 0 {
            self.val_end = self.data_pos + self.end + 4;
        }
        let mut vars = Vars::et();
        vars.set("valuePtr", e.ptr);
        vars.set("valEnd", self.val_end);
        vars.set("size", e.size);
        vars.set("tagID", e.id);
        vars.set("wFlag", Sv::Undef);
        // (the expression changes the variables)
        let _ = et.run_src(expr, &mut vars);
        e.ptr = vars.get("valuePtr").to_int();
        self.val_end = vars.get("valEnd").to_int();
    }

    /// Read a value from the file.
    fn load_value(&mut self, et: &mut ExifTool, raf: &Raf, e: &mut Entry) -> Step {
        // avoid loading large binary data unless necessary
        let data = if e.size > BINARY_DATA_LIMIT && !must_load(et, e) {
            // (note: changing the value without changing the size will cause
            // a warning in the verbose output, but we need to maintain the
            // proper size for the HTML dump, so we can't change this)
            let msg = PStr::from(format!("Binary data {} bytes", e.size));
            e.read_size = msg.len() as i64;
            msg
        } else {
            self.read_file_data(et, raf, e)?
        };
        e.data_pos = e.ptr + self.data_pos;
        e.data_len = data.len() as i64;
        e.data = data;
        e.ptr = 0;
        Ok(())
    }

    fn read_file_data(&mut self, et: &mut ExifTool, raf: &Raf, e: &mut Entry) -> Result<PStr, Stop> {
        let pos = self.base + e.ptr + self.data_pos;
        let from_raf = e.tag.clone().filter(|t| t.flag("ReadFromRAF"));
        let mut trunc_ok = false;
        let mut data = PStr::EMPTY;
        let problem = if !raf.seek(pos, 0) {
            format!("Invalid offset for {} entry {}", self.label, e.index)
        } else if let Some(t) = from_raf.as_ref().filter(|t| e.size > BINARY_DATA_LIMIT && !is_requested(et, t)) {
            let msg = PStr::from(format!("{} data {} bytes", t.name(), e.size));
            e.read_size = msg.len() as i64;
            return Ok(msg);
        } else {
            data = raf.read(e.size);
            if data.len() as i64 == e.size {
                if from_raf.is_some() {
                    // seek back to the start of the value
                    raf.seek(pos, 0);
                }
                return Ok(data);
            }
            let mut msg = format!("Error reading value for {} entry {}, ID 0x{:04x}", self.label, e.index, e.id);
            if let Some(t) = e.tag.as_ref().filter(|t| t.unknown() == 0) {
                msg += &format!(" {}", t.name());
                trunc_ok = t.flag("TruncateOK");
            }
            msg
        };
        et.warn_minor(problem, i64::from(self.in_maker_notes || trunc_ok));
        if !self.in_maker_notes && !self.html && !trunc_ok {
            return Err(Stop::Directory);
        }
        self.warn_count += 1;
        e.read_size = data.len() as i64;
        e.bad = !trunc_ok;
        Ok(data)
    }

    /// Handle a value that is outside the data, if there is no file to read it from.
    fn find_outside(&mut self, et: &mut ExifTool, e: &mut Entry) {
        let tag = match &e.tag {
            Some(t) => {
                let change = t.get("ChangeBase");
                if change.truthy() {
                    // adjust base offset for this tag only
                    let mut vars = Vars::et();
                    vars.set("dirStart", self.start);
                    vars.set("dataPos", self.data_pos);
                    e.ptr += et.run_src(&change.to_pstr(), &mut vars).map_or(0, |v| v.to_int());
                }
                Some(t.clone())
            }
            None if e.needs_value => {
                let (id, none) = (TagId::Int(e.id), Sv::from(""));
                et.find_tag_info(self.table, &id, Some(&none), Some(&e.format_name), Some(e.count)).found()
            }
            None => None,
        };
        let name = tag.as_ref().map_or_else(|| format!("tag 0x{:04x}", e.id), |t| t.name().to_string());
        let pos = self.base + e.ptr + self.data_pos;
        let mut data = None;
        match (et.raf.clone(), &tag) {
            // allow PreviewImage to run outside EXIF data
            (Some(raf), _) if name == "PreviewImage" => {
                let old = raf.tell();
                data = et.extract_binary(pos, e.size, Some("PreviewImage"));
                raf.seek(old, 0);
                if data.is_none() {
                    e.ptr = 0; // (the offset is lost in this case)
                }
            }
            (Some(_), Some(t)) if t.flag("LeicaTrailer") => {
                if self.verbose > 0 {
                    et.vprint(0, format!("{}{}) {name} --> (outside APP1 segment)\n", et.indent, e.index));
                }
                if et.options.fast_scan.truthy() {
                    et.warn("Ignored Leica MakerNote trailer");
                } else {
                    et.w.leica_trailer = Some(LeicaTrailer {
                        tag_info: Some(t.clone()),
                        offset: pos,
                        size: e.size,
                        trail_pos: None,
                        trail_len: None,
                        fixup: Default::default(),
                    });
                }
            }
            _ => {
                self.warn(et, format!("Bad offset for {} {name}", self.label));
                self.warn_count += 1;
            }
        }
        e.data_pos = e.ptr + self.data_pos;
        e.data_len = if data.is_some() { e.size } else { 0 };
        e.bad = data.is_none();
        e.missing = e.bad;
        e.data = data.unwrap_or_default();
        e.ptr = 0;
    }

    /// Handle special case of Photoshop RAW tags (0xfde8-0xfe58): generate tags from the value
    /// if possible.
    fn add_photoshop_raw_tag(&self, e: &mut Entry) {
        let old = self.table.info(e.id);
        match &old {
            Some(t) if t.condition().is_none() || t.flag("PSRaw") => return,
            None if self.table.contains(e.id) => return,
            _ => {}
        }
        let val = read_value(&e.data, e.ptr, &e.format_name, Some(e.count), Some(e.read_size)).to_pstr();
        let Some(c) = rx!(r"(.*): (.*)").captures(&val) else { return };
        // remove 's (so "Owner's Name" becomes "OwnerName")
        let name = rx!(r"'s").replace(&c[1], |_| PStr::EMPTY).unwrap_or_else(|| c.pstr(1));
        // remove unknown characters
        let name: Vec<u8> = name.iter().copied().filter(|b| b.is_ascii_alphanumeric() || *b == b'_').collect();
        if name.is_empty() || name == b"0" {
            return;
        }
        let tag = crate::taginfo! {
            "Name" => name,
            "Condition" => r#"$$self{TIFF_TYPE} ne "DCR""#,
            "ValueConv" => "$_=$val;s/^.*: //;$_", // remove descr
            "PSRaw" => 1, // (just as flag to avoid adding this again)
        };
        let tag = add_tag_to_table(self.table, e.id, tag, false);
        // generate conditional list if a conditional tag already existed
        if let Some(old) = old {
            self.table.insert_list(e.id, vec![old, tag.clone()]);
        }
        e.tag = Some(tag);
        e.needs_value = false;
    }

    /// Use the format of the tag definition instead of the format in the file.
    fn choose_format(&mut self, et: &mut ExifTool, e: &mut Entry) -> Step {
        let Some(tag) = e.tag.clone() else {
            return if self.verbose != 0 { Ok(()) } else { Err(Stop::Entry) };
        };
        let sub_ifd = tag.flag("SubIFD");
        let mut format = tag.format().filter(|f| !f.is_empty());
        // unless otherwise specified, all SubDirectory data except
        // EXIF SubIFD offsets should be unformatted
        if format.is_none() && tag.is_sub_dir() && !sub_ifd {
            format = Some("undef".into());
        }
        // override EXIF format if specified
        if let Some(name) = format {
            if let Some(number) = format_number(&name).filter(|n| *n != e.format) {
                e.orig_format = Some(format!("{}[{}]", e.format_number_name(), e.count));
                e.format = number;
                let fixed = tag.int("FixedSize");
                if fixed != 0 {
                    e.size = fixed;
                    e.read_size = fixed;
                }
                // adjust number of items for new format size
                e.count = e.size / format_bytes(number);
            }
            e.format_name = name;
        }
        // verify that offset-type values are integral
        if (sub_ifd || tag.flag("IsOffset")) && !is_int_format(&e.format_name) {
            let (label, name) = (&self.label, tag.name());
            et.warn(format!("Wrong format ({}) for {label} 0x{:04x} {name}", e.format_name, e.id));
            if self.validate {
                let mut wrong = et.get("WrongFormat");
                if wrong.is_undef() {
                    wrong = Sv::hash(crate::perl::Hv::new());
                    et.set("WrongFormat", wrong.clone());
                }
                if let Sv::Hash(h) = &mut wrong {
                    h.borrow_mut().insert(format!("{label}:{name}").into(), Sv::Int(1));
                }
                self.offset_info.set(e.id, Some(&tag), "");
            }
            if self.verbose == 0 {
                return Err(Stop::Entry);
            }
            e.wrong_format = true;
        }
        Ok(())
    }

    /// Convert the data to a value.
    fn read_entry_value(&mut self, et: &mut ExifTool, e: &mut Entry) -> Step {
        // limit maximum length of data to reformat
        // (avoids long delays when processing some corrupted files)
        let mut warned = false;
        if e.count > 100_000 && !e.is_block() {
            let name = e.tag_name();
            // (count of 196608 is typical for ColorMap)
            if name != "TransferFunction" || e.count != 196_608 {
                let minor = if e.count > 2_000_000 { 0 } else { 2 };
                if et.warn_minor(format!("Ignoring {} {name} with excessive count", self.name), minor) {
                    if !et.options.html_dump.truthy() {
                        return Err(Stop::Entry);
                    }
                    warned = true;
                }
            }
        }
        if e.count > 500
            && !e.is_block()
            && (warned || e.tag.as_ref().is_none_or(|t| t.flag("LongBinary")))
            && !et.options.ignore_minor_errors.truthy()
        {
            if !warned {
                et.warn_minor("Not decoding some large array(s). Ignore minor errors to decode", 2);
            }
            if et.flag("TAGS_FROM_FILE") {
                return Err(Stop::Entry); // don't generate bogus value when copying tags
            }
            e.val = format!("(large array of {} {} values)", e.count, e.format_name).into();
            return Ok(());
        }
        // convert according to specified format
        (e.val, e.rational) = read_value_rat(&e.data, e.ptr, &e.format_name, Some(e.count), Some(e.read_size));
        if self.save_bin {
            e.bin_val = Some(e.data.substr(e.ptr, e.read_size));
        }
        // re-code if necessary
        if let Sv::Str(v) = &e.val {
            if e.format_name == "utf8" {
                e.val = et.decode(v, "UTF8").into();
            } else if let Some(charset) = self.charset.as_ref().filter(|_| e.format_name == "string") {
                e.val = et.decode(v, charset).into();
            }
        }
        Ok(())
    }

    /// Convert the value of an offset to an absolute file position.
    fn absolute_offset(&self, et: &mut ExifTool, tag: &TagRef, val: &mut Sv) {
        let kind = tag.get("IsOffset");
        if !kind.truthy() {
            return;
        }
        let is_offset = match &kind {
            Sv::Int(_) => true,
            expr => {
                let mut vars = Vars::et();
                vars.set("val", val.clone());
                et.run_src(&expr.to_pstr(), &mut vars).is_ok_and(|v| v.truthy())
            }
        };
        if !is_offset {
            return;
        }
        let mut base = et.base + if kind.str_eq("2") { self.first_base } else { self.base };
        // handle offsets which use a wrong base (Minolta A200)
        let wrong = tag.get("WrongBase");
        if wrong.truthy() {
            let mut vars = Vars::et();
            vars.set("self", Sv::Et);
            base += et.run_src(&wrong.to_pstr(), &mut vars).map_or(0, |v| v.to_int());
        }
        let base = Sv::Int(base);
        let vals: Vec<PStr> =
            split_words(&val.to_pstr()).into_iter().map(|v| num::add(&v.into(), &base).to_pstr()).collect();
        *val = vals.join(&b' ').into();
    }

    /// Store the value of a tag.
    fn store(&mut self, et: &mut ExifTool, e: Entry, tag: &TagRef) {
        let mut val = e.val;
        self.absolute_offset(et, tag, &mut val);
        if self.validate || self.calc_hash {
            if tag.offset_pair().is_some_and(|n| n != 0) {
                self.offset_info.set(e.id, Some(tag), val.clone());
            } else if self.is_exif && matches!(e.id, 0x100..=0x103 | 0x115) {
                self.offset_info.set(e.id, None, val.clone());
            }
        }
        let Some(key) = et.found_tag(tag, val) else { return };
        // set the group 1 name for tags in specified tables
        if self.table.flag("SET_GROUP1") {
            et.set_group(&key, &self.name);
        }
        let fixup = et.w.maker_note_fixup.take();
        if e.rational.is_some() || e.bin_val.is_some() || self.save_format || fixup.is_some() {
            let extra = et.tag_extra.entry(key).or_default();
            // save original components of rational numbers (used when copying)
            if e.rational.is_some() {
                extra.rational = e.rational;
            }
            if e.bin_val.is_some() {
                extra.bin_val = e.bin_val;
            }
            if self.save_format {
                extra.g6 = Some(e.file_format.into());
            }
            if fixup.is_some() {
                extra.fixup = fixup;
            }
        }
    }
}

/// Remember which formats are used (`$$self{SaveFormat}{$format}`).
fn save_format(et: &mut ExifTool, format: &str) {
    let used = match et.get("SaveFormat") {
        Sv::Hash(h) => h,
        _ => {
            let h = HashRef::default();
            et.set("SaveFormat", Sv::Hash(h.clone()));
            h
        }
    };
    used.borrow_mut().insert(format.into(), Sv::Int(1));
}

/// Must a large value be loaded, or is it enough to know its size?
fn must_load(et: &ExifTool, e: &Entry) -> bool {
    let Some(tag) = &e.tag else {
        // must read value if needed for a condition
        return e.needs_value;
    };
    // make large unknown blocks binary data
    if tag.unknown() != 0 {
        tag.set_binary(1);
    }
    // must read non-binary data
    if !tag.binary() || tag.is_sub_dir() {
        return true;
    }
    let name = tag.name().to_ascii_lowercase();
    // read binary data if specified unless tagsFromFile won't use it
    if et.options.binary.truthy()
        && !et.excl_tag_lookup.contains(&name[..])
        && !(et.flag("TAGS_FROM_FILE") && tag.protected() != 0)
    {
        return true;
    }
    // must read if tag is specified by name
    et.req_tag_lookup.contains(&name[..])
}

/// `$$et{REQ_TAG_LOOKUP}{lc $$tagInfo{Name}}`: was the tag requested by name?
fn is_requested(et: &ExifTool, tag: &TagRef) -> bool {
    et.req_tag_lookup.contains(&tag.name().to_ascii_lowercase()[..])
}

// ---- verbose output ------------------------------------------------------------------------

impl Ifd {
    /// Print information about an entry, or add it to the HTML dump.
    fn show_entry(&mut self, et: &mut ExifTool, dir: &DirInfo, e: &mut Entry) -> Step {
        let mut val = e.val.clone();
        // also show as a rational
        if let Some(r) = &e.rational {
            val = [&val.to_pstr()[..], b" (", r, b")"].concat().into();
        }
        if self.html {
            return self.dump_entry(et, dir, e, val);
        }
        if e.id <= self.last_id && !self.in_maker_notes {
            let name = e.tag.as_ref().map_or(String::new(), |t| format!(" {}", t.name()));
            if e.id == self.last_id {
                et.warn(format!("Duplicate tag 0x{:04x}{name} in {}", e.id, self.name));
            } else {
                et.warn(format!("Tag ID 0x{:04x}{name} out of sequence in {}", e.id, self.name));
            }
        }
        self.last_id = e.id;
        if self.verbose > 0 {
            let format = e.format_number_name();
            let format = e.orig_format.as_ref().map_or(format.to_string(), |o| format!("{o} read as {format}"));
            let parms = Parms {
                table: Some(self.table),
                index: Some(e.index),
                value: val.defined(),
                // (no hex dump if the value could not be loaded)
                data_pt: (!e.missing).then(|| e.data.clone()),
                data_pos: Some(e.data_pos + self.base),
                size: Some(e.size),
                start: Some(e.ptr),
                format: Some(format.into()),
                count: Some(e.count),
                ..Parms::default()
            };
            et.verbose_info(Some(&TagId::Int(e.id)), e.tag.as_ref(), &parms);
        }
        Ok(())
    }

    /// Add an entry and its value to the HTML dump.
    fn dump_entry(&mut self, et: &mut ExifTool, dir: &DirInfo, e: &mut Entry, val: Sv) -> Step {
        let name = match &e.tag {
            Some(t) => t.name().to_string(),
            None if e.id == 0x927c && self.name == "ExifIFD" => "MakerNotes".into(),
            None => format!("Tag 0x{:04x}", e.id),
        };
        // build our tool tip
        let mut format = format!("{}[{}]", e.format_number_name(), e.count);
        if let Some(o) = e.orig_format.as_ref().filter(|o| **o != format) {
            format = format!("{o} read as {format}");
        }
        if e.wrong_format {
            format += " <-- WRONG";
        }
        let mut tip = format!("Tag ID: 0x{:04x}\nFormat: {format}\nSize: {} bytes\n", e.id, e.size);
        let mut column = name.clone();
        let exif_pos = et.exif_pos.unwrap_or(0);
        let fudge = et.int("BASE_FUDGE");
        // difference between a position and the offset that is stored in the file
        let file_base = self.base - exif_pos + if fudge != 0 { fudge } else { et.base };
        let show_file_offset = exif_pos != 0 && fudge == 0;
        if e.size > 4 {
            let offset = get32u(&self.data, e.pos + 8);
            let actual = e.ptr + e.data_pos + file_base;
            tip += &format!("Value offset: 0x{offset:04x}\n");
            // highlight tag name (red for bad size)
            let mut style = if e.bad || val.is_undef() { 'V' } else { 'H' };
            if actual != offset {
                tip += &format!("Actual offset: 0x{actual:04x}\nOffset base: {}\n", signed_hex(actual - offset));
                if style == 'H' {
                    style = 'F'; // purple for different offsets
                }
            }
            if show_file_offset {
                tip += &format!("File offset:   0x{:04x}\n", actual + exif_pos);
            }
            column = format!("<span class={style}>{name}</span>");
            if offset & 1 != 0 {
                column += " <span class=V>(odd)</span>";
            }
        }
        if e.wrong_format {
            column += " <span class=V>(err)</span>";
        }
        if e.id <= self.last_id && !self.in_maker_notes {
            column += " <span class=V>(seq)</span>";
        }
        self.last_id = e.id;
        let text = if val.is_undef() {
            b"<bad size/offset>".to_vec()
        } else {
            let (text, actual) = dump_text(e, &val.to_pstr(), file_base);
            if let Some(actual) = actual.filter(|_| show_file_offset) {
                tip += &format!("File offset:   0x{:04x}\n", actual + exif_pos);
            }
            text
        };
        let tip = [tip.as_bytes(), b"Value: ", &text].concat();
        let tag = e.tag.clone();
        let mut class = self.off_name.clone();
        let mut sub_class = None;
        if tag.as_ref().is_some_and(|t| t.flag("SubIFD")) {
            let n = next_offset_name(et, self.off_name.as_deref());
            e.sub_off_name = Some(n.name);
            class = Some(n.class);
            sub_class = Some(n.id);
        }
        let comment = format!("{}-{:02} {column}", self.label, e.index);
        et.hdump_bytes(e.pos + self.data_pos + self.base, 12, comment.as_bytes(), Some(&tip), 1, class.as_deref());
        if e.data_len < 0 {
            return Err(Stop::Entry); // don't process bad pointer entry
        }
        if e.size > 4 {
            let pos = e.ptr + e.data_pos + self.base;
            let sub_dir = tag.filter(|t| t.is_sub_dir());
            let maker = sub_dir.as_ref().is_some_and(|t| t.flag("MakerNotes"));
            let nested = sub_dir.as_ref().map_or(0, |t| t.int("NestedHtmlDump"));
            let flag = match nested {
                _ if maker => 0x04,
                0 => 0,
                2 => 0x10,
                _ => 0x04,
            };
            // add value data block (underlining maker notes data)
            let comment = format!("{name} value");
            et.hdump(pos, e.size, &comment, Some("SAME"), flag, sub_class.as_deref());
            if maker && sub_dir.is_some_and(|t| t.flag("NotIFD")) {
                let ifd = dir.get("OffsetName").defined().map(|v| v.to_text());
                et.hdump(pos, e.size, &comment, None, 0, ifd.as_deref());
            }
        }
        Ok(())
    }
}

/// Text of a value for the HTML dump. For offsets, also returns the actual offset, which
/// differs by `file_base`.
fn dump_text(e: &Entry, val: &PStr, file_base: i64) -> (Vec<u8>, Option<i64>) {
    let mut text = val.to_vec();
    if text.len() > 32 {
        text.truncate(28);
        text.extend_from_slice(b"[...]");
    }
    if [&b"string"[..], b"undef", b"binary"].iter().any(|f| e.format_name.starts_with(f)) {
        // translate non-printable characters
        for b in text.iter_mut().filter(|b| !(0x20..0x7f).contains(*b)) {
            *b = b'.';
        }
    } else if let (Some(tag), true) = (&e.tag, is_int(&text)) {
        let n = Sv::from(&text[..]).to_int();
        if tag.flag("IsOffset") || tag.flag("SubIFD") {
            let mut s = format!("0x{n:04x}");
            let offset = e.val.to_int();
            let actual = offset + file_base;
            if actual != offset {
                s += &format!("\nActual offset: 0x{actual:04x}\nOffset base: {}", signed_hex(actual - offset));
            }
            return (s.into_bytes(), Some(actual));
        } else if tag.flag("PrintHex") {
            return (format!("0x{n:x}").into_bytes(), None);
        }
    }
    (text, None)
}

/// "-0x0010"
fn signed_hex(n: i64) -> String {
    format!("{}0x{:04x}", if n < 0 { "-" } else { "" }, n.unsigned_abs())
}

// ---- sub-directories ------------------------------------------------------------------------

/// What must be known after processing the sub-directories of a tag.
#[derive(Default)]
struct SubState {
    /// Byte order of the last directory (`None` if it couldn't be determined).
    order: Option<Order>,
    invalid: bool,
}

impl Ifd {
    /// Process the directories that a tag refers to. Continues with the value of the tag only
    /// if it should be stored as a block.
    fn sub_directories(&mut self, et: &mut ExifTool, e: &mut Entry, tag: &TagRef, sub: &SubDir) -> Step {
        let name = tag.name();
        let is_maker = tag.flag("MakerNotes");
        // don't process empty subdirectories
        if e.size == 0 {
            if !is_maker && !self.in_maker_notes {
                et.warn_minor(format!("Empty {name} data"), 1);
            }
            return Err(Stop::Entry);
        }
        let mut others = Vec::new().into_iter();
        if let Some(max) = sub.max_subdirs.filter(|n| *n != 0) {
            let mut list = split_words(&e.val.to_pstr());
            // limit the number of subdirectories we parse
            let over = list.len() as i64 - max;
            if over > 0 {
                et.warn(format!("Ignoring {over} {name} directories"));
                list.truncate(max as usize);
            }
            others = list.into_iter();
            e.val = others.next().into();
        }
        let table = match sub.tag_table.as_ref().filter(|t| !t.is_empty()) {
            Some(t) => match get_tag_table(t) {
                Some(t) => t,
                None => {
                    warn(format!("Unknown tag table {t}"));
                    return Err(Stop::Entry);
                }
            },
            None => self.table, // use existing table
        };
        // loop through all sub-directories specified by this tag
        let mut state = SubState::default();
        for number in 0.. {
            if !self.sub_directory(et, e, tag, sub, table, number, &mut state) {
                break;
            }
            match others.next() {
                Some(v) => e.val = v.into(), // continue with next subdir
                None => break,
            }
        }
        // extract as a block if specified
        let do_maker = et.options.maker_notes.clone();
        if !do_maker.truthy() && !is_requested(et, tag) && !tag.flag("BlockExtract") {
            return Err(Stop::Entry);
        }
        if !is_maker {
            // extract this directory as a block if specified
            return if tag.is_writable() { Ok(()) } else { Err(Stop::Entry) };
        }
        // save maker note byte order (if it was significant and valid)
        if sub.byte_order.is_some() && !state.invalid {
            let order = et.get("UnknownByteOrder");
            et.w.maker_note_byte_order =
                if order.is_defined() { Order::parse(order.to_pstr()) } else { state.order };
        }
        if do_maker.str_eq("2") {
            // extract maker notes without rebuilding (no fixup information)
            et.w.maker_note_fixup = None;
        } else if !tag.flag("NotIFD") || tag.flag("IsPhaseOne") {
            // this is a pain, but we must rebuild EXIF-type maker notes to
            // include all the value data if data was outside the maker notes
            match self.rebuild_block(et, e, tag, sub, table) {
                Some(v) => e.val = v.into(),
                None if e.size > 4 => {
                    et.warn("Error rebuilding maker notes (may be corrupt)");
                }
                None => {}
            }
        }
        Ok(())
    }

    /// Variables for the expressions of a sub-directory.
    fn sub_vars(&self, e: &Entry, value_ptr: i64) -> Vars {
        let mut vars = Vars::et();
        vars.set("val", e.val.clone());
        vars.set("valuePtr", value_ptr);
        vars.set("dirStart", self.start);
        vars.set_ref("dataPt", Sv::Str(self.data.clone()));
        vars
    }

    /// Process one sub-directory. Returns false if the others should be ignored.
    #[allow(clippy::too_many_arguments)]
    fn sub_directory(
        &mut self,
        et: &mut ExifTool,
        e: &mut Entry,
        tag: &TagRef,
        sub: &SubDir,
        table: Table,
        number: i64,
        state: &mut SubState,
    ) -> bool {
        let name = tag.name();
        let sub_ifd = tag.get("SubIFD");
        let mut base = self.base;
        let mut start = e.ptr;
        if let Some(expr) = &sub.start {
            // (the value of the expression is relative to the base)
            let new = eval(et, expr, self.sub_vars(e, start + e.data_pos));
            if new.is_undef() {
                num::warn_undef_var("$_[0]", "pattern match (m//)");
            }
            if !is_int(&new.to_pstr()) {
                et.warn(format!("Bad value for {name}"));
                return false;
            }
            // convert back to relative to the data
            let new = new.to_int() - e.data_pos;
            // adjust directory size if necessary
            if !sub_ifd.truthy() && !sub.get("BadOffset").truthy() {
                e.size -= new - start;
            }
            start = new;
        }
        // this is a pain, but some maker notes are always a specific
        // byte order, regardless of the byte order of the file
        let old_order = byte_order();
        let Ok(order) = sub_byte_order(sub, e, start) else {
            state.order = None;
            warn("Can't have variable byte ordering for SubDirectories using OffsetPt");
            return false;
        };
        state.order = order;
        // set base offset if necessary
        if let Some(expr) = sub.base.as_ref().filter(|b| Sv::from(&b.src).truthy()) {
            // calculate subdirectory start relative to base for eval
            let mut vars = Vars::et();
            vars.set("start", start + e.data_pos);
            vars.set("base", self.base);
            let shift = eval(et, expr, vars);
            if shift.is_undef() {
                num::warn_undef("addition (+)");
            }
            base = shift.to_int() + self.base;
        }
        // add offset to the start of the directory if necessary
        let offset_pt = sub.get("OffsetPt");
        if offset_pt.truthy() {
            let mut vars = self.sub_vars(e, e.ptr);
            let pos = et.run_src(&offset_pt.to_pstr(), &mut vars).unwrap_or_default();
            if pos.is_undef() {
                num::warn_undef_var("$pos", "addition (+)");
            }
            let pos = pos.to_int();
            if pos + 4 > e.data_len {
                et.warn(format!("Bad {name} OffsetPt"));
                return false;
            }
            set_order(order.unwrap_or(old_order));
            start += get32u(&e.data, pos);
            set_order(old_order);
        }
        let mut data = e.data.clone();
        let mut data_len = e.data_len;
        if start < 0 || start + 2 > data_len {
            if self.raf.is_none() {
                let mut msg = format!("Bad {name} SubDirectory start");
                if self.verbose > 0 {
                    if start < 0 {
                        msg += &format!(" (directory start {start} is before EXIF start)");
                    } else {
                        let end = start + e.size;
                        msg += &format!(" (end is {end} but EXIF size is only {data_len})");
                    }
                }
                self.warn(et, msg);
                return false;
            }
            // reset SubDirectory buffer (we will load it later)
            data = PStr::EMPTY;
            data_len = 0;
            e.size = 0;
        }
        // build information for new directory
        let mut dir = DirInfo {
            base: Some(base),
            data_pt: Some(data.clone()),
            // must update data_pos if the base changes for this subdirectory
            data_pos: Some(e.data_pos + self.base - base),
            data_len: Some(data_len),
            dir_start: Some(start),
            dir_len: Some(e.size),
            raf: self.raf.clone(),
            parent: Some(self.name.clone()),
            dir_name: sub.dir_name.clone(),
            fix_base: sub.fix_base,
            tag_info: Some(tag.clone()),
            ..DirInfo::default()
        };
        dir.set("Name", &name);
        for (key, val) in [
            ("FixOffsets", sub.get("FixOffsets")),
            ("EntryBased", sub.get("EntryBased")),
            ("SubIFD", sub_ifd),
            ("OffsetName", e.sub_off_name.clone().into()),
        ] {
            if val.is_defined() {
                dir.set(key, val);
            }
        }
        // (remember: some cameras incorrectly write maker notes in IFD0)
        if tag.flag("MakerNotes") {
            // don't parse makernotes if FastScan > 1
            if et.options.fast_scan.to_num() > 1.0 {
                return false;
            }
            dir.set("MakerNoteAddr", e.ptr + e.data_pos + self.base);
            if sub.base.is_some() {
                dir.set("NoFixBase", 1);
            }
        }
        // set directory IFD name from group name of family 1 if it exists,
        // unless the tag is writable as a block in which case group 1 may
        // have been set automatically
        if let Some(groups) = tag.groups().filter(|_| !tag.is_writable()) {
            let mut group = groups.name(1);
            if number != 0 {
                // number multiple subdirectories
                let digits = group.iter().rev().take_while(|b| b.is_ascii_digit()).count();
                group = [&group[..group.len() - digits], number.to_string().as_bytes()].concat().into();
            }
            dir.dir_name = Some(group);
        }
        // set byte order for this subdir
        if let Some(o) = order {
            set_order(o);
        }
        // validate the subdirectory if necessary
        let valid = sub.validate.as_ref().is_none_or(|expr| {
            let mut vars = Vars::et();
            vars.set("val", e.val.clone());
            vars.set_ref("dirData", Sv::Str(data));
            vars.set("subdirStart", start);
            vars.set("size", e.size);
            eval(et, expr, vars).truthy()
        });
        let mut ok = 0;
        if valid {
            if dir.name().is_empty() && self.in_maker_notes {
                dir.dir_name = Some(name);
            }
            // process the subdirectory
            let changes = et.patches.count();
            ok = et.process_directory_with(&mut dir, table, sub.process_proc.as_ref());
            if et.patches.count() != changes {
                self.data = et.patches.apply(&self.data);
                e.data = et.patches.apply(&e.data);
            }
        } else {
            self.warn(et, format!("Invalid {name} data"));
            state.invalid = true;
        }
        // print debugging information if there were errors
        if ok == 0 && self.verbose > 1 && start != e.ptr {
            et.options.text_out.write(format!("{}    (SubDirectory start = 0x{start:x})\n", et.indent));
        }
        set_order(old_order); // restore original byte swapping
        true
    }

    /// Rebuild maker notes so that they contain the data of all values.
    fn rebuild_block(
        &self,
        et: &mut ExifTool,
        e: &Entry,
        tag: &TagRef,
        sub: &SubDir,
        table: Table,
    ) -> Option<PStr> {
        let mut dir = DirInfo {
            base: Some(self.base),
            data_pt: Some(e.data.clone()),
            data_pos: Some(e.data_pos),
            data_len: Some(e.data_len),
            dir_start: Some(e.ptr),
            dir_len: Some(e.size),
            raf: self.raf.clone(),
            parent: Some(self.name.clone()),
            dir_name: Some("MakerNotes".into()),
            tag_info: Some(tag.clone()),
            ..DirInfo::default()
        };
        dir.set("Name", tag.name());
        dir.set("FixOffsets", sub.get("FixOffsets"));
        if tag.flag("IsPhaseOne") {
            et.set("DropTags", 1);
            let write = registry::find_code("Image::ExifTool::PhaseOne::WritePhaseOne");
            let new = et.call_write(&write, &mut dir, table);
            et.delete("DropTags");
            return new;
        }
        if sub.fix_base.is_some_and(|n| n != 0) {
            dir.fix_base = Some(1);
        }
        // (also creates the fixup information)
        rebuild_maker_notes(et, &mut dir, table)
    }
}

/// `$$et{VALUE}{FileSize}` for a comparison. This isn't known if the option IgnoreTags leaves it
/// out, which gives a warning in Perl. (It makes the condition of the `-if` option fail.)
fn known_file_size(et: &ExifTool) -> f64 {
    let size = et.value.get(&b"FileSize"[..]).filter(|v| v.is_defined());
    if size.is_none() {
        warn("Use of uninitialized value in numeric gt (>)\n");
    }
    size.map_or(0.0, Sv::to_num)
}

/// Value of an expression of a sub-directory (undef if there is an error).
fn eval(et: &mut ExifTool, expr: &Rc<Expr>, mut vars: Vars) -> Sv {
    et.run_expr(expr, &mut vars).unwrap_or_default()
}

/// Byte order of a sub-directory, or `None` if it isn't known. It is an error if it must be
/// determined from the data, but the directory is somewhere else.
fn sub_byte_order(sub: &SubDir, e: &Entry, start: i64) -> Result<Option<Order>, ()> {
    let old = byte_order();
    let Some(name) = sub.byte_order.as_ref().filter(|n| !n.is_empty()) else { return Ok(Some(old)) };
    let starts = |s: &[u8]| name.len() >= s.len() && name[..s.len()].eq_ignore_ascii_case(s);
    if starts(b"Little") {
        Ok(Some(Order::Little))
    } else if starts(b"Big") {
        Ok(Some(Order::Big))
    } else if sub.get("OffsetPt").truthy() {
        Err(())
    } else if start + 2 <= e.data_len {
        // attempt to determine the byte ordering by checking
        // the number of directory entries.  This is an int16u
        // that should be a reasonable value.
        let count = get16u(&e.data, start);
        // (if this looks wrong, we shouldn't have this many entries)
        let swapped = count & 0xff00 != 0 && (count >> 8) > (count & 0xff);
        Ok(Some(if swapped { old.reversed() } else { old }))
    } else {
        // (the name may be a byte order)
        Ok(Order::parse(name))
    }
}
