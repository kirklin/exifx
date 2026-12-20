// SPDX-License-Identifier: GPL-3.0-or-later
//! The rest of an IFD entry: offsets of image data, data members, and the entry itself.

use super::entry::OldEntry;
use super::ifd::{Format, Ifd, IfdWriter, Res, FAIL};
use super::int32;
use super::value::{non_empty, Action, NewEntry};
use crate::engine::binary::{byte_order, get32u, read_value, read_values, set16, set32, set_byte_order, set_order};
use crate::engine::composite::get_composite_tag_info;
use crate::engine::raf::Raf;
use crate::engine::table::table;
use crate::engine::tag::{Conv, TagRef};
use crate::formats::canon::read_odd;
use crate::formats::exif::{format_bytes, format_number};
use crate::outf;
use crate::perl::eval::Vars;
use crate::perl::{warn, PStr, Sv};
use crate::write::fixup::Fixup;
use crate::write::state::{PreviewInfo, LOAD_PREVIEW};
use crate::write::values::write_value;
use std::collections::BTreeMap;

/// Offsets of image data in an IFD, or the sizes that belong to them.
#[derive(Clone)]
pub struct OffsetEntry {
    /// Definition of the tag. (There is none for sizes that aren't in the file.)
    pub tag: Option<TagRef>,
    /// Position in the new data: of the value, or of the pointer to the values if there are
    /// several.
    pub pos: i64,
    pub count: i64,
    /// The values in the original file.
    pub old: Vec<Sv>,
    /// Number of the format in the new file.
    pub format: i64,
    /// Position of another pointer to the same data.
    pub other_pos: Option<i64>,
    /// Offsets of tiles, which are parts of the same data (only for some Sony ARW images).
    pub tiles: Option<Box<OffsetEntry>>,
    /// The data must stay where it is (only for some Panasonic RW2 images).
    pub fixed: bool,
}

/// Offsets and sizes of image data in an IFD by tag ID.
pub type Offsets = BTreeMap<i64, OffsetEntry>;

impl OffsetEntry {
    pub fn new(tag: Option<TagRef>, pos: i64, count: i64, old: Vec<Sv>, format: i64) -> OffsetEntry {
        OffsetEntry { tag, pos, count, old, format, other_pos: None, tiles: None, fixed: false }
    }
}

/// Value of an offset if there is no data.
const NO_OFFSET: &[u8] = &[0; 4];

impl IfdWriter<'_> {
    /// Keep track of offsets and sizes.
    pub fn save_offsets(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry, tag: &TagRef) -> Res {
        let data_tag = tag.data_tag().unwrap_or_default();
        if data_tag == "CanonVRD" {
            self.set_vrd_offset(ifd, new, &data_tag);
            return Ok(());
        }
        if data_tag == "OriginalDecisionData" {
            self.write_decision_data(ifd, new, tag, &data_tag);
            return Ok(());
        }
        let is_offset = tag.flag("IsOffset");
        // save original values (for updating TIFF_END later)
        let mut vals = Vec::new();
        if new.action != Action::Add {
            let order = byte_order();
            // Minolta A200 stores these in the wrong byte order!
            if let Some(order) = non_empty(tag.str("ByteOrder")) {
                set_byte_order(&order);
            }
            vals = old.read_values();
            set_order(order);
            if !is_offset {
                self.validate_info.set(new.id, Some(tag), Sv::Str(Sv::join(" ", &vals)));
            }
        }
        // only support int32 pointers (for now)
        if new.format.size() != 4 && is_offset {
            if new.action == Action::Add {
                warn("Internal error (Offset not int32)");
                return Err(FAIL);
            }
            if new.count != old.read_count {
                warn("Wrong count!");
                return Err(FAIL);
            }
            // change to int32
            new.format = Format::new("int32u");
            let val = Sv::Str(Sv::join(" ", &vals));
            let Some(value) = write_value(&val, "int32u", Some(new.count as i64)) else {
                warn(format!("Internal error writing offsets for {}\n", tag.name()));
                return Err(FAIL);
            };
            new.value = value;
        }
        // save location of valuePtr in new directory
        // (notice we add 10 instead of 8 for valuePtr because
        // we will put a 2-byte count at start of directory later)
        let pos = ifd.new_start + ifd.entries.len() as i64 + 10;
        if new.count == 0.0 {
            new.count = 1.0; // make sure count is set for offsetInfo
        }
        // save value pointer and value count for each tag
        if self.offsets.len() <= ifd.number {
            self.offsets.resize_with(ifd.number + 1, Offsets::new);
        }
        let entry = OffsetEntry::new(Some(tag.clone()), pos, new.count as i64, vals, new.format.id);
        self.offsets[ifd.number].insert(new.id, entry);
        Ok(())
    }

    /// Decide if we will write CanonVRD information.
    fn set_vrd_offset(&mut self, ifd: &mut Ifd, new: &mut NewEntry, data_tag: &PStr) {
        let has_vrd = if self.et.has_new_extra("CanonVRD") {
            // adding or deleting as a block
            self.et.get_new_values("CanonVRD").first().is_some_and(Sv::truthy)
        } else if self.et.w.deletes("CanonVRD") || self.et.w.deletes("Trailer") {
            false // deleting as a group
        } else {
            new.value != NO_OFFSET
        };
        if has_vrd {
            // add a fixup, and set this offset later
            ifd.add_pointer(Some(data_tag));
        } else {
            // there is (or will soon be) no VRD information, so set pointer to zero
            new.value = vec![0; new.value.len()].into();
        }
    }

    /// Handle Canon OriginalDecisionData (no associated length tag).
    /// (I'm going out of my way here to preserve data which is
    /// invalidated anyway by our edits.)
    fn write_decision_data(&mut self, ifd: &mut Ifd, new: &mut NewEntry, tag: &TagRef, data_tag: &PStr) {
        let is_jpeg = self.et.file_type == "JPEG";
        let mut data = None;
        let composite = get_composite_tag_info("OriginalDecisionData");
        if composite.is_some_and(|t| self.et.has_new_value(&t)) {
            data = self.et.get_new_values(data_tag).first().filter(|v| v.truthy()).map(Sv::to_pstr);
            if self.et.verbose() > 1 {
                let out = &self.et.options.text_out;
                if new.value != NO_OFFSET {
                    outf!(out, "    - {}:{data_tag}\n", self.dir_name);
                }
                if data.is_some() {
                    outf!(out, "    + {}:{data_tag}\n", self.dir_name);
                }
            }
            self.et.w.changed += 1;
        } else if new.value != NO_OFFSET {
            if new.value.len() == 4 {
                // absolute offset in JPEG images only
                let base = if is_jpeg { 0 } else { self.base };
                data = non_empty(read_odd(self.et, &(get32u(&new.value, 0) + base).into()));
            } else {
                self.et.error_minor(format!("Invalid {}", tag.name()), true);
            }
        }
        new.value = match data {
            Some(data) => {
                // (ODD offset is absolute in JPEG, so add base offset!)
                let base = if is_jpeg { self.base } else { 0 };
                let offset = int32(ifd.values.len() as i64 + base);
                ifd.add_pointer(Some(data_tag));
                ifd.values.extend_from_slice(&data); // add original decision data
                offset
            }
            None => PStr::from_static(NO_OFFSET),
        };
    }

    /// Save any necessary data members (Make, Model, etc).
    pub fn save_data_member(&mut self, new: &NewEntry, tag: &TagRef, name: &PStr) {
        let size = new.value.len() as i64;
        let mut format = new.format.name.clone();
        let mut count = new.count as i64;
        // change to specified format if necessary
        if let Some(f) = non_empty(tag.format()).filter(|f| *f != format) {
            // adjust number of items for new format size
            if let Some(n) = format_number(&f).map(format_bytes).filter(|n| *n != 0) {
                count = size / n;
            }
            format = f;
        }
        // (the count isn't known if an existing value is kept that was going to be edited)
        let val = read_value(&new.value, 0, &format, Some(count).filter(|n| *n != 0), Some(size));
        // let the RawConv store the (possibly converted) data member
        match tag.raw_conv() {
            Some(Conv::Code(code)) => {
                let _ = self.et.call_conv(&code, val);
            }
            Some(Conv::Expr(expr)) => {
                let mut vars = Vars::et();
                vars.set("self", Sv::Et);
                vars.set("val", val);
                vars.set("tag", tag.name());
                vars.set("tagInfo", tag.clone());
                let _ = self.et.run_expr(&expr, &mut vars);
            }
            _ => self.et.set(name.to_text().as_ref(), val),
        }
    }

    // ---- writing the entry ---------------------------------------------------------------------

    /// Write out the directory entry.
    pub fn add_entry(&mut self, ifd: &mut Ifd, old: &OldEntry, mut new: NewEntry) {
        let mut size = new.value.len() as i64;
        let format_size = new.format.size();
        // set proper count
        if !old.tag.as_ref().is_some_and(|t| t.flag("FixedSize")) {
            new.count = ((size + format_size - 1) / format_size.max(1)) as f64;
        }
        let count = new.count as i64;
        if matches!(new.id, 0x100..=0x103 | 0x115) && self.table == table("Exif::Main") {
            let vals = read_values(&new.value, 0, &new.format.name, Some(count), Some(size));
            self.validate_info.set(new.id, None, Sv::Str(Sv::join(" ", &vals)));
        }
        let mut offset = new.value.clone(); // save value in offset if 4 bytes or less
        if size > 4 {
            // zero-pad to an even number of bytes (required by EXIF standard)
            // and make sure we are a multiple of the format size
            let padding = (count * format_size - size).max(0);
            size += padding;
            let padding = padding + (size & 1);
            if padding > 0 {
                let mut value = std::mem::take(&mut new.value).into_vec();
                value.resize(value.len() + padding as usize, 0);
                new.value = value.into();
            }
            offset = self.add_value(ifd, old, &mut new);
        }
        // write the directory entry
        ifd.entries.extend_from_slice(&set16(new.id));
        ifd.entries.extend_from_slice(&set16(new.format.id));
        ifd.entries.extend_from_slice(&set32(new.count as i64));
        ifd.entries.extend_from_slice(&offset);
        // must pad value with zeros if less than 4 bytes
        ifd.entries.resize(ifd.entries.len() + 4_usize.saturating_sub(offset.len()), 0);
        self.count_mandatory(ifd, &new);
    }

    /// Add a value with more than 4 bytes after the entries. Returns the offset.
    fn add_value(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry) -> PStr {
        let entry_based = self.dir().flag("EntryBased") || new.tag_flag("EntryBased");
        let start = ifd.values.len() as i64;
        let offset = int32(if entry_based { start - ifd.entries.len() as i64 } else { start });
        let data_tag = new.tag.as_ref().and_then(|t| t.data_tag());
        let is_data = |name: &str| data_tag.as_ref().is_some_and(|t| *t == name);
        if is_data("PreviewImage") && (self.et.file_type == "JPEG" || self.et.flag("GENERATE_PREVIEW_INFO")) {
            // hold onto the PreviewImage until we can determine if it fits
            let no_base_shift = new.tag.as_ref().and_then(|t| t.str("IsOffset")).is_some_and(|v| v == "2");
            let info = self.et.w.preview_info.get_or_insert_with(|| PreviewInfo::new(new.value.clone()));
            info.change_base |= new.tag_flag("ChangeBase");
            info.no_base_shift |= no_base_shift;
            // use original preview size if we will attempt to load it later
            if new.value == LOAD_PREVIEW {
                new.count = old.count as f64;
            }
            new.value = PStr::EMPTY;
        } else if is_data("LeicaTrailer") && self.et.w.leica_trailer.is_some() {
            new.value = PStr::EMPTY;
        }
        if let Some(header) = self.dir().header.clone().filter(|_| new.tag_flag("PutFirst")) {
            // place this value immediately after the TIFF header (eg. IIQ maker notes)
            let mut header = header.borrow_mut();
            let offset = int32(header.len() as i64);
            header.extend_from_slice(&new.value);
            return offset;
        }
        ifd.values.extend_from_slice(&new.value); // add value data to buffer
        // must save a fixup pointer for every pointer in the directory
        if entry_based {
            let pos = ifd.entries.len() as i64 + 8;
            ifd.entry_based_fixup.get_or_insert_with(Fixup::new).add_pointer(pos, data_tag, false);
        } else {
            ifd.add_pointer(data_tag.as_ref());
        }
        offset
    }

    /// Update flag to keep track of mandatory tags.
    fn count_mandatory(&mut self, ifd: &mut Ifd, new: &NewEntry) {
        let Some(all) = ifd.mandatory.all else { return };
        if let Some(val) = ifd.mandatory.values.get(&new.id) {
            // values must correspond to mandatory values
            let format = new.tag.as_ref().and_then(|t| non_empty(t.format()));
            let format = format.unwrap_or_else(|| new.format.name.clone());
            let val = write_value(val, &format.to_text(), Some(new.count as i64));
            if val.is_some_and(|v| v == new.value) {
                ifd.mandatory.all = Some(all + 1); // count mandatory tags
                return;
            }
        }
        self.delete_all = None;
        ifd.mandatory.all = None;
    }
}

/// `PatchRawDataOffset($offsetInfo, $raf, $ifd)`: find the raw data of a Panasonic RAW, RW2 or
/// RWL file, where the usual tags for offsets and sizes are often wrong or missing.
///
/// @perl Image::ExifTool::PanasonicRaw::PatchRawDataOffset
pub fn patch_raw_data_offset(offsets: &mut Offsets, raf: Option<&Raf>, ifd: usize) -> Result<(), &'static str> {
    /// Value of StripOffsets if RawDataOffset must be used.
    const UNKNOWN: i64 = 0xffff_ffff;
    let first = |e: &OffsetEntry| e.old.first().map_or(0, Sv::to_int);
    let strips = offsets.get(&0x111).map(|e| (e.count, first(e), e.pos));
    let size = offsets.get(&0x117).map(first);
    let mut is_known = ifd == 0;
    match (strips, size) {
        (Some((count, ..)), Some(_)) => is_known &= count == 1,
        (None, None) => {
            // the DC-GH6 and DC-GH5M2 write RawDataOffset with no Strip tags, so we need
            // to create fake StripByteCounts information for copying the data
            if let Some(raw) = offsets.get_mut(&0x118) {
                // set flag so the offset will be fixed
                // (GH6 hack, see https://exiftool.org/forum/index.php?topic=13861.0)
                // (of course, fixing up the offset is now unnecessary, but continue to do this even
                // though the fixup adjustment will be 0 because this allows us to delete the following
                // line to remove the fix-offset restriction if Panasonic ever sees the light, but note
                // that in this case we should investigate the purpose of the seemily-duplicate raw
                // data offset contained within PanasonicRaw_0x0044)
                raw.fixed = true;
                offsets.insert(0x117, OffsetEntry::new(None, 0, 1, vec![Sv::Int(0)], 4));
            }
        }
        _ => is_known = false,
    }
    if let Some(raw) = offsets.get(&0x118) {
        is_known &= raw.count == 1 && strips.is_none_or(|(_, start, _)| start == UNKNOWN || size == Some(0));
    }
    if !is_known {
        return Err("Unsupported Panasonic/Leica RAW variant");
    }
    if let Some(mut raw) = offsets.remove(&0x118) {
        // update StripOffsets along with this tag if it contains a reasonable value
        // (save pointer to StripOffsets value for updating later)
        raw.other_pos = strips.filter(|(_, start, _)| *start != UNKNOWN).map(|(.., pos)| pos);
        // handle via RawDataOffset instead of StripOffsets
        offsets.insert(0x111, raw);
    }
    // determine the length of the raw data
    let start = offsets.get(&0x111).map_or(0, first);
    let len = raf.and_then(|raf| {
        let pos = raf.tell();
        let len = raf.seek(0, 2).then(|| raf.tell() - start); // seek to end of file
        raf.seek(pos, 0);
        len
    });
    // quick check to be sure the raw data length isn't unreasonable
    // (the 22-byte length is for '<Dummy raw image data>' in our tests)
    let len = len.filter(|n| (*n >= 1000 || *n == 22) && n & 0x8000_0000 == 0);
    let len = len.ok_or("Error reading Panasonic raw data")?;
    // update StripByteCounts info with raw data length
    // (note that the original value is maintained in the file)
    if let Some(sizes) = offsets.get_mut(&0x117) {
        sizes.old = vec![len.into()];
    }
    Ok(())
}
