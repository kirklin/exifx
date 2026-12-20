// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the entries of an existing IFD for writing.

use super::get_off_list;
use super::ifd::{Format, Ifd, IfdWriter, NewTag, Res, FAIL};
use crate::engine::binary::{get16u, get32u, read_values};
use crate::engine::dirs::TagLookup;
use crate::engine::tag::{TagId, TagRef};
use crate::formats::exif::{is_int_format, BINARY_DATA_LIMIT};
use crate::perl::eval::Vars;
use crate::perl::{PStr, Sv};
use crate::rx;
use crate::write::fixup::Fixup;
use crate::write::image_data::{BlockRef, ImageBlock};
use crate::write::state::{LeicaTrailer, LOAD_PREVIEW};

/// An entry of the existing directory.
#[derive(Clone, Default)]
pub(super) struct OldEntry {
    /// `$oldInfo`
    pub tag: Option<TagRef>,
    pub format: Format,
    pub count: i64,
    /// Size of the value in bytes.
    pub size: i64,
    /// `$oldValue`: the value, which may be shorter if it can't be read.
    pub value: PStr,
    /// `$oldImageData`: the value is copied later because it is large.
    pub block: Option<BlockRef>,
    /// `$readFormat`, `$readCount`: how to read the value (a fraction if it has a different
    /// size).
    pub read_format: Format,
    pub read_count: f64,

    /// Data that contains the value, and its position in the file.
    pub data: PStr,
    pub data_pos: i64,
    pub data_len: i64,
    /// Start of the value in this data.
    pub ptr: i64,
}

impl OldEntry {
    /// The values.
    pub fn read_values(&self) -> Vec<Sv> {
        let count = self.read_count as i64;
        // (the last value is incomplete if the size doesn't fit)
        let is_fraction = self.read_count.fract() != 0.0;
        let mut vals = Vec::new();
        if count != 0 || !is_fraction {
            vals = read_values(&self.value, 0, &self.read_format.name, Some(count), Some(self.size));
        }
        if is_fraction {
            vals.push(Sv::Undef);
        }
        vals
    }

    /// The value as a string, or a single value.
    pub fn read_value(&self) -> Sv {
        let mut vals = self.read_values();
        if vals.len() > 1 { Sv::Str(Sv::join(" ", &vals)) } else { vals.pop().unwrap_or_default() }
    }

    /// Name of the tag for messages.
    fn name(&self, id: i64) -> String {
        match &self.tag {
            Some(t) => t.name().to_text().into_owned(),
            None => format!("tag 0x{id:04x}"),
        }
    }
}

impl IfdWriter<'_> {
    /// Read the next entry of the existing directory. Returns false if there is nothing to
    /// write for this entry: it is invalid, or was copied as it is.
    pub fn read_entry(&mut self, ifd: &mut Ifd, old: &mut OldEntry) -> Res<bool> {
        let entry = self.dir_start + 2 + 12 * ifd.index;
        let id = get16u(&self.data, entry);
        ifd.old_id = Some(id);
        old.format = Format::from_id(get16u(&self.data, entry + 2));
        old.count = get32u(&self.data, entry + 4);
        old.read_format = old.format.clone();
        old.read_count = old.count as f64;
        old.block = None;
        let is_apple = || self.in_maker_notes && self.et.str("Make") == "Apple";
        if !matches!(old.format.id, 1..=13 | 129) && !(old.format.id == 16 && is_apple()) {
            return self.keep_invalid(ifd, old, id, entry);
        }
        old.data = self.data.clone();
        old.data_pos = self.data_pos;
        old.data_len = self.data_len;
        old.ptr = entry + 8;
        let lookup = self.find_old_tag(id);
        let need_value = matches!(lookup, TagLookup::NeedValue);
        old.tag = lookup.found();
        self.fix_count(ifd, old);
        old.size = old.count * old.format.size();
        let mut loaded = false;
        if old.size > 4 {
            let Some(suspect) = self.find_value(ifd, old, id, entry)? else {
                return Ok(self.drop_entry(ifd));
            };
            // get value by seeking in file if we are allowed
            if old.ptr < 0 || old.ptr + old.size > self.data_len {
                if !self.load_value(ifd, old, id, need_value)? {
                    return Ok(self.drop_entry(ifd));
                }
                loaded = true;
            }
            if suspect {
                let msg = format!("Suspicious {} offset for {}", self.name, old.name(id));
                if self.in_maker_notes {
                    self.et.warn_minor(msg, 1);
                } else if self.et.error_minor(msg, true) {
                    return Err(FAIL);
                }
            }
        }
        // read value if we haven't already
        if !loaded {
            old.value = old.data.substr(old.ptr, old.size);
        }
        if need_value && old.tag.is_none() {
            self.resolve_old_tag(ifd, old, id);
        }
        // make sure we are handling the 'ifd' format properly
        let is_sub_ifd = old.tag.as_ref().is_some_and(|t| t.flag("SubIFD"));
        if matches!(old.format.id, 13 | 18) && !is_sub_ifd {
            let msg = format!("{} tag 0x{id:04x} IFD format not handled", self.name);
            self.et.error_minor(msg, self.in_maker_notes);
        }
        if !self.set_read_format(old) {
            return Ok(self.drop_entry(ifd));
        }
        if id <= ifd.last_id && !self.in_maker_notes && self.et.is_raw_type() == 0 {
            self.warn_order(ifd, old, id);
        }
        ifd.last_id = id;
        ifd.index += 1; // increment index for next time
        Ok(true)
    }

    /// Continue with the next entry instead of writing this one. (The ID of the last tag
    /// written is used to get the next entry.)
    fn drop_entry(&self, ifd: &mut Ifd) -> bool {
        ifd.index += 1;
        ifd.old_id = ifd.new_id;
        false
    }

    /// An entry with an invalid format: some cameras write them, and we keep them there.
    fn keep_invalid(&mut self, ifd: &mut Ifd, old: &OldEntry, id: i64, entry: i64) -> Res<bool> {
        let format = get16u(&self.data, entry + 2);
        let msg = format!("Bad format ({format}) for {} entry {}", self.name, ifd.index);
        let make = self.et.str("Make");
        // patch to preserve invalid directory entries in SubIFD3 of
        // various Kodak Z-series cameras (Z812, Z1085IS, Z1275)
        // and some Sony cameras such as the DSC-P10
        let kodak = || rx!("KODAK"; "i").is_match(&make) && self.dir().get("Name").str_eq("SubIFD3");
        let sony = || ifd.num_entries == 12 && make == "SONY" && ifd.index >= 8;
        if self.dir_name == "MakerNotes" && (kodak() || sony()) {
            ifd.entries.extend_from_slice(&self.data.substr(entry, 12));
            self.et.warn_minor(msg, 1);
        } else if format == 0 && ifd.index != 0 && old.count == 0 {
            // don't write out null directory entry
            ifd.ignored += 1;
            // must keep same directory size to avoid messing up our fixed offsets
            if self.dir().fix_base.unwrap_or(0) != 0 {
                ifd.entries.extend_from_slice(&[0; 12]);
            }
        } else {
            return Err(self.exif_err(msg));
        }
        ifd.index += 1;
        ifd.new_id = Some(id); // we wrote this
        Ok(false)
    }

    // ---- finding the tag -------------------------------------------------------------

    /// Definition of an existing tag.
    fn find_old_tag(&mut self, id: i64) -> TagLookup {
        // try direct method first for speed
        let entry = self.table.entry(id);
        if let Some(tag) = entry.as_ref().and_then(|e| e.single()).filter(|t| t.condition().is_none()) {
            return TagLookup::Found(tag.clone());
        }
        self.look_up(id, None, None)
    }

    /// `GetTagInfo` including unknown tags. (This is necessary so we don't miss a tag we want
    /// to drop.)
    fn look_up(&mut self, id: i64, val: Option<&PStr>, old: Option<&OldEntry>) -> TagLookup {
        let unknown = std::mem::replace(&mut self.et.options.unknown, Sv::Int(1));
        let val = val.map(|v| Sv::Str(v.clone()));
        let format = old.map(|o| &o.format.name);
        let tag = self.et.find_tag_info(self.table, &TagId::Int(id), val.as_ref(), format, old.map(|o| o.count));
        self.et.options.unknown = unknown;
        tag
    }

    /// Find the definition of a tag with a condition that needs the value.
    fn resolve_old_tag(&mut self, ifd: &mut Ifd, old: &mut OldEntry, id: i64) {
        old.tag = self.look_up(id, Some(&old.value), Some(old)).found();
        // now that we have the value, we can resolve the Condition to finally
        // determine whether we want to delete this tag or not
        let Some(tag) = old.tag.as_ref().filter(|_| ifd.may_delete.contains(&id)) else { return };
        if ifd.new_tags.front() == Some(&id) {
            return;
        }
        let dir_name = PStr::from(&self.dir_name);
        let mut delete = self.et.get_new_value_hash(tag, Some(&dir_name)).is_some();
        if let (false, Some(wrong)) = (delete, &ifd.wrong_dir) {
            // delete from wrong directory if necessary
            delete = self.et.get_new_value_hash(tag, Some(wrong)).is_some();
            if delete {
                self.cross_deleted.insert(id);
            }
        }
        if delete {
            // we want to delete this tag after all, so insert it into our list
            ifd.set.insert(id, NewTag::Tag(tag.clone()));
            ifd.new_tags.push_front(id);
        }
    }

    // ---- finding the value ---------------------------------------------------------------

    /// Patch incorrect count in Kodak SubIFD3 tags.
    fn fix_count(&mut self, ifd: &mut Ifd, old: &mut OldEntry) {
        if old.count >= 2 || !old.tag.as_ref().is_some_and(|t| t.flag("FixCount")) {
            return;
        }
        let offsets = ifd.offset_list.get_or_insert_with(|| {
            get_off_list(&self.data, self.dir_start, self.data_pos, ifd.num_entries, self.table)
        });
        let offset = get32u(&self.data, old.ptr);
        let Some(i) = offsets.iter().position(|o| *o == offset) else { return };
        // the value ends where the next one starts
        if let (Some(next), size @ 1..) = (offsets.get(i + 1), old.format.size()) {
            let count = (next - offset) / size;
            if count != old.count {
                ifd.fixed_counts += 1;
            }
            old.count = count;
        }
    }

    /// Get the position of a value with more than 4 bytes in our data. Returns true if the
    /// offset looks suspicious, and `None` if it is wrong and the tag must be dropped.
    fn find_value(&mut self, ifd: &mut Ifd, old: &mut OldEntry, id: i64, entry: i64) -> Res<Option<bool>> {
        old.ptr = get32u(&self.data, old.ptr);
        // fix offset if necessary
        let code = self.dir().get("FixOffsets");
        if code.truthy() {
            if !ifd.val_end.truthy() {
                ifd.val_end = (self.data_pos + self.dir_start + 2 + 12 * ifd.num_entries + 4).into();
            }
            let mut vars = Vars::new();
            vars.set("valuePtr", old.ptr);
            vars.set("valEnd", ifd.val_end.clone());
            vars.set("size", old.size);
            vars.set("tagID", id);
            vars.set("wFlag", 1);
            let _ = self.et.eval_src(&code.to_pstr(), &mut vars);
            ifd.val_end = vars.get("valEnd");
            match vars.get("valuePtr").defined() {
                Some(ptr) => old.ptr = ptr.to_int(),
                None => {
                    if !self.et.flag("DropTags") {
                        let msg = format!("Bad {} offset for {}", self.name, old.name(id));
                        if self.et.error_minor(msg, self.in_maker_notes) {
                            return Err(FAIL);
                        }
                    }
                    return Ok(None); // drop this tag
                }
            }
        }
        // offset shouldn't point into TIFF or IFD header
        let mut suspect = old.ptr < 8;
        // convert offset to pointer in our data
        let entry_based = || self.table.entry(id).is_some_and(|e| e.single().is_some_and(|t| t.flag("EntryBased")));
        if self.dir().flag("EntryBased") || entry_based() {
            old.ptr += entry;
        } else {
            old.ptr -= self.data_pos;
        }
        // value shouldn't overlap our directory
        suspect |= old.ptr < ifd.dir_end && old.ptr + old.size > self.dir_start;
        Ok(Some(suspect))
    }

    /// Read a value from the file that isn't in our data. Returns false to drop the tag.
    fn load_value(&mut self, ifd: &Ifd, old: &mut OldEntry, id: i64, need_value: bool) -> Res<bool> {
        let mut tag = old.tag.clone();
        if need_value {
            let val = Some(&Sv::Str(PStr::EMPTY));
            let format = Some(&old.format.name);
            tag = self.et.find_tag_info(self.table, &TagId::Int(id), val, format, Some(old.count)).found();
        }
        let tag_name = tag.as_ref().map(|t| t.name().to_text().into_owned()).filter(|n| !n.is_empty());
        let tag_name = tag_name.unwrap_or_else(|| format!("tag 0x{id:04x}"));
        // preview image (or Leica maker note) that must be looked for later
        let mut is_missing = false;
        // position of the file if it is only used for a preview image
        let mut saved_pos = None;
        // allow PreviewImage to run outside EXIF segment in JPEG images
        if self.raf.is_none() {
            if tag_name == "PreviewImage" {
                self.raf = self.et.raf.clone();
                saved_pos = self.raf.as_ref().map(|r| r.tell());
                if self.raf.is_none() {
                    is_missing = true;
                } else if let Some(base) = old.tag.as_ref().and_then(|t| t.str("ChangeBase")) {
                    // adjust base offset for this tag only
                    let mut vars = Vars::new();
                    vars.set("dirStart", self.dir_start);
                    vars.set("dataPos", self.data_pos);
                    old.ptr += self.et.eval_src(&base, &mut vars).unwrap_or_default().to_int();
                }
            } else if let Some(tag) = tag.as_ref().filter(|t| t.flag("LeicaTrailer")) {
                // save information about Leica makernote trailer
                self.et.w.leica_trailer = Some(LeicaTrailer {
                    tag_info: Some(tag.clone()),
                    offset: self.base + old.ptr + self.data_pos,
                    size: old.size,
                    trail_pos: None,
                    trail_len: None,
                    fixup: Fixup::new(),
                });
                is_missing = true;
                // remove SubDirectory to prevent processing (for now)
                let copy = (**tag).clone();
                copy.set_sub_dir(None);
                copy.delete("MakerNotes");
                old.tag = Some(copy.into_ref());
            }
        }
        let pos = self.base + old.ptr + self.data_pos;
        let is_block = match &old.tag {
            Some(t) => !t.is_sub_dir() || t.flag("ReadFromRAF"),
            None => !need_value,
        };
        if old.size > BINARY_DATA_LIMIT && self.can_defer && is_block {
            // copy huge data blocks later instead of loading into memory
            old.value = PStr::EMPTY; // dummy empty value
            // copy this value later unless writing a new value
            if !ifd.is_set(id) {
                // save block information to copy later (set directory offset later)
                old.block = Some(ImageBlock::new(pos, old.size, old.size & 1));
            }
        } else if let Some(raf) = self.raf.clone() {
            let mut success = raf.seek(pos, 0);
            if success {
                old.value = raf.read(old.size);
                success = old.value.len() as i64 == old.size;
            }
            if let Some(p) = saved_pos {
                raf.seek(p, 0);
                self.raf = None;
                // (sony A700 has 32-byte header on PreviewImage)
                if !success || !rx!(r"^(\xff\xd8\xff|(.|.{33})\xd8\xff\xdb)"; "s").is_match(&old.value) {
                    is_missing = true;
                    success = true; // continue writing directory anyway
                }
            }
            if !success && !self.report_read_error(ifd, old, id)? {
                return Ok(false); // drop this tag
            }
        } else if !is_missing {
            let msg = format!("Bad {} offset for {tag_name}", self.name);
            if self.et.error_minor(msg, self.in_maker_notes) {
                return Err(FAIL);
            }
            return Ok(false); // drop this tag
        }
        if is_missing {
            // set value for invalid preview
            if self.et.file_type == "JPEG" {
                // define dummy value for preview (or Leica MakerNote) to write later
                // (value must be larger than 4 bytes to generate PREVIEW_INFO,
                // and an even number of bytes so it won't be padded)
                old.value = PStr::from_static(LOAD_PREVIEW);
            } else {
                old.value = PStr::from_static(b"none");
                old.size = 4;
            }
            old.ptr = 0;
        } else {
            self.update_tiff_end(pos + old.size);
        }
        // update pointers for value just read from file
        old.data = old.value.clone();
        old.data_pos = old.ptr + self.data_pos;
        old.data_len = old.size;
        old.ptr = 0;
        Ok(true)
    }

    /// The value of a tag can't be read. Returns true to keep the part that is there.
    fn report_read_error(&mut self, ifd: &Ifd, old: &OldEntry, id: i64) -> Res<bool> {
        let mut msg = format!("Error reading value for {} entry {}, ID 0x{id:04x}", self.name, ifd.index);
        let mut truncate_ok = false;
        if let Some(tag) = old.tag.as_ref().filter(|t| t.unknown() == 0) {
            msg = format!("{msg} {}", tag.name());
            truncate_ok = tag.flag("TruncateOK");
        }
        if self.et.error_minor(msg, self.in_maker_notes || truncate_ok) {
            return Err(FAIL);
        }
        Ok(truncate_ok)
    }

    // ---- format -----------------------------------------------------------------------

    /// Override the format we use to read the value if the tag specifies one. Returns false to
    /// drop the tag.
    fn set_read_format(&mut self, old: &mut OldEntry) -> bool {
        let Some(tag) = old.tag.clone() else { return true };
        // check for tags which must be integers
        if (tag.flag("IsOffset") || tag.flag("SubIFD")) && !is_int_format(&old.format.name) {
            let msg = format!("Invalid format ({}) for {} {}", old.format.name, self.name, tag.name());
            self.et.error_minor(msg, self.in_maker_notes);
            return false;
        }
        let limit = tag.int("Drop");
        if limit != 0 && self.et.flag("DropTags") && (limit == 1 || limit < old.size) {
            return false;
        }
        let Some(format) = tag.format().filter(|f| !f.is_empty()) else { return true };
        old.read_format = Format::new(format);
        if old.read_format.id == 0 {
            // we aren't reading in a standard EXIF format, so rewrite in old format
            old.read_format = old.format.clone();
        }
        let size = tag.int("FixedSize");
        if size != 0 {
            old.size = size;
            old.value = old.data.substr(old.ptr, size);
        }
        // adjust number of items to read if format size changed
        old.read_count = old.read_format.count(old.size);
        true
    }

    /// Warn about entries that aren't sorted by tag ID.
    fn warn_order(&mut self, ifd: &mut Ifd, old: &OldEntry, id: i64) {
        let what = match &old.tag {
            Some(t) => format!("{} tag", t.name()),
            None => format!("tag 0x{id:x}"),
        };
        if id == ifd.last_id {
            self.et.warn(format!("Duplicate {what} in {}", self.name));
            // put this tag back into the list of new tags if necessary
            if ifd.is_set(id) {
                ifd.new_tags.push_front(id);
            }
        } else {
            let (first, rest) = what.split_at(1);
            self.et.warn(format!("{}{rest} out of sequence in {}", first.to_ascii_uppercase(), self.name));
        }
    }
}
