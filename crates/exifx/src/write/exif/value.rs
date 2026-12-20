// SPDX-License-Identifier: GPL-3.0-or-later
//! New values for the entries of an IFD.

use super::entry::OldEntry;
use super::ifd::{Format, Ifd, IfdWriter, NewTag, Res, SubDirData, DIR_PLACEHOLDER};
use super::int32;
use crate::engine::composite::get_composite_tag_info;
use crate::engine::dirinfo::DirInfo;
use crate::engine::dirs::TagLookup;
use crate::engine::table::get_tag_table;
use crate::engine::tag::{same_tag, TagId, TagRef};
use crate::formats::mwg;
use crate::outf;
use crate::perl::eval::Vars;
use crate::perl::regex::split_words;
use crate::perl::{warn, PStr, Sv};
use crate::write::fixup::Fixup;
use crate::write::new_value::NvRef;
use crate::write::values::write_value;
use std::cmp::Ordering;

/// Size of new image data that isn't known yet.
pub(super) const DATA_PLACEHOLDER: i64 = 0xfeed_feed;

/// What happens with an entry (`$isNew`).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    /// The existing value is written again. (Sub-directories may still change.)
    Keep,
    /// There may be a new value for an existing tag.
    Edit,
    Add,
}

/// An entry of the new directory.
pub(super) struct NewEntry {
    pub id: i64,
    pub action: Action,
    /// `$newInfo`
    pub tag: Option<TagRef>,
    pub format: Format,
    /// `$newCount`: 0 if unknown, and a fraction if the size isn't a multiple of the format.
    pub count: f64,
    pub value: PStr,
    /// `$isOverwriting`: the new value replaces the existing one, if there is any.
    pub overwriting: bool,
}

/// What to do after looking at the new value.
#[derive(PartialEq)]
enum Outcome {
    Write,
    /// Delete the existing tag, or don't add it.
    Drop,
    /// Keep the existing tag.
    Keep,
}

/// The string if it is true for Perl.
pub(super) fn non_empty(s: Option<PStr>) -> Option<PStr> {
    s.filter(PStr::truthy)
}

impl NewEntry {
    /// The entry that comes next. `order` tells how the existing ID compares to the new one.
    pub fn new(id: i64, order: Ordering, old: &OldEntry) -> NewEntry {
        NewEntry {
            id,
            action: match order {
                Ordering::Less => Action::Keep,
                Ordering::Equal => Action::Edit,
                Ordering::Greater => Action::Add,
            },
            tag: old.tag.clone(),
            format: old.format.clone(),
            count: old.count as f64,
            value: PStr::EMPTY,
            overwriting: false,
        }
    }

    /// Does the tag have this attribute?
    pub fn tag_flag(&self, name: &'static str) -> bool {
        self.tag.as_ref().is_some_and(|t| t.flag(name))
    }
}

impl IfdWriter<'_> {
    /// Get the new value of an entry. Returns false if the entry isn't written.
    pub fn prepare_entry(&mut self, ifd: &mut Ifd, old: &mut OldEntry, new: &mut NewEntry) -> Res<bool> {
        if new.action != Action::Keep && !self.get_new_value(ifd, old, new) {
            return Ok(false);
        }
        if new.action == Action::Keep {
            // just rewrite existing tag
            new.value = old.value.clone();
            new.format = old.format.clone(); // (just in case it changed)
            // set offset of this entry in the directory so we can update the pointer
            // and save block information to copy this large block later
            if let Some(block) = &old.block {
                block.entry.set(Some(ifd.new_start + ifd.entries.len() as i64 + 2));
                self.blocks.push(block.clone());
            }
        }
        let Some(tag) = new.tag.clone() else { return Ok(true) };
        // load necessary data for this tag (thumbnail image, etc)
        if new.action != Action::Keep && !self.load_data(ifd, &tag, new.id) {
            return Ok(false);
        }
        if tag.maker_notes().is_some_and(|n| n != 0) {
            return self.write_maker_notes(ifd, old, new, &tag);
        }
        // process existing subdirectory unless we are overwriting it entirely
        // (don't edit directory if Writable is set to 0)
        if tag.is_sub_dir()
            && new.action != Action::Add
            && !new.overwriting
            && tag.writable().is_none_or(|w| w.truthy())
            && !tag.flag("ReadFromRAF")
        {
            if tag.flag("SubIFD") {
                return self.write_sub_ifds(ifd, old, new, &tag);
            }
            return Ok(self.write_sub_dir(ifd, old, new, &tag));
        }
        if tag.offset_pair().is_some_and(|n| n != 0) {
            self.save_offsets(ifd, old, new, &tag)?;
        } else if let Some(name) = non_empty(tag.str("DataMember")) {
            self.save_data_member(new, &tag, &name);
        }
        Ok(true)
    }

    /// Add, edit or delete a tag. Returns false if the entry isn't written.
    fn get_new_value(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry) -> bool {
        ifd.new_tags.pop_front(); // remove from list
        // don't allow MakerNotes to be added to ExifIFD of CR3 file
        if new.id == 0x927c && new.action == Action::Add && self.et.str("FileType") == "CR3" {
            return false;
        }
        if !self.select_tag(ifd, old, new) {
            return false;
        }
        if let Some(tag) = ifd.new_tag(new.id) {
            new.tag = Some(tag.clone());
            return self.set_value(ifd, old, new, &tag);
        }
        if new.action == Action::Add {
            return self.create_sub_dir(ifd, new);
        }
        let has_format = |t: &&TagRef| non_empty(t.format()).is_some();
        let writable = new.tag.as_ref().filter(has_format).and_then(|t| non_empty(t.writable()));
        if let Some(format) = writable.filter(|w| *w != "1") {
            // use specified write format
            new.format = Format::new(format);
        } else if let Some(dir) = ifd.new_dir(new.id) {
            if !new.tag.as_ref().is_some_and(|t| same_tag(t, dir)) {
                // this can happen if we are trying to add a directory that doesn't exist
                // in this type of file (eg. try adding a SubIFD tag to an A100 image)
                new.action = Action::Keep;
            }
        }
        true
    }

    // ---- which definition --------------------------------------------------------------

    /// Find out which definition of a tag applies, and if it is written in this directory.
    /// An existing tag is kept if not. Returns false for a new tag that isn't written.
    fn select_tag(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry) -> bool {
        let is_dir = ifd.new_dir(new.id).is_some();
        let mut tag = ifd.new_tag(new.id);
        if tag.is_none() && !is_dir {
            // we can finally get the specific tagInfo reference for this tag
            // (because we can now evaluate the Condition statement since all
            //  DataMember's have been obtained for tags up to this one)
            tag = self.find_new_tag(ifd, old, new.id);
            // don't set this tag unless valid for the current condition
            tag = tag.filter(|t| self.et.has_new_value(t));
            if let Some(t) = &tag {
                ifd.set.insert(new.id, NewTag::Tag(t.clone()));
            }
        }
        let write = match &tag {
            Some(t) => self.is_written_here(ifd, t, new.id),
            None => is_dir,
        };
        if !write {
            if new.action == Action::Add {
                return false;
            }
            ifd.set.remove(&new.id);
            new.action = Action::Keep;
        }
        true
    }

    /// Definition of a new tag, evaluating the conditions for the new value if necessary.
    fn find_new_tag(&mut self, ifd: &mut Ifd, old: &OldEntry, id: i64) -> Option<TagRef> {
        let lookup = self.et.find_tag_info(self.table, &TagId::Int(id), None, None, None);
        if !matches!(lookup, TagLookup::NeedValue) {
            return lookup.found();
        }
        // need value to evaluate the condition
        // (tricky because we need the tagInfo ref to get the value,
        //  so we must loop through all new tagInfo's...)
        for tag in ifd.new_tag_info.clone().iter().filter(|t| t.id().as_int() == Some(id)) {
            let Some(val) = self.binary_value(tag) else {
                ifd.may_delete.insert(id);
                continue;
            };
            let (val, format) = (Sv::Str(val), Some(&old.format.name));
            let found = self.et.find_tag_info(self.table, &TagId::Int(id), Some(&val), format, Some(old.count));
            if let Some(found) = found.found().filter(|t| same_tag(t, tag)) {
                return Some(found);
            }
        }
        // may want to delete this, but we need to see the old value first
        ifd.may_delete.insert(id);
        None
    }

    /// New value of a tag as binary data.
    fn binary_value(&mut self, tag: &TagRef) -> Option<PStr> {
        let nv = self.et.get_new_value_hash(tag, None)?;
        let val = self.et.get_new_value(&nv)?;
        match non_empty(tag.format()).or_else(|| non_empty(tag.writable())) {
            Some(format) => write_value(&val, &format.to_text(), tag.count()),
            None => Some(val.to_pstr()),
        }
    }

    /// Should the new value of a tag be written in this directory?
    fn is_written_here(&mut self, ifd: &Ifd, tag: &TagRef, id: i64) -> bool {
        if let Some(condition) = non_empty(tag.str("WriteCondition")) {
            let mut vars = Vars::et();
            vars.set("self", Sv::Et);
            match self.et.run_src(&condition, &mut vars) {
                Ok(val) if val.truthy() => {}
                Ok(_) => return false,
                Err(e) => {
                    warn(e);
                    return false;
                }
            }
        }
        if self.new_value_here(tag).is_some() || ifd.mandatory.values.contains_key(&id) {
            return true;
        }
        // delete stuff from the wrong directory if setting somewhere else
        let Some(wrong_dir) = &ifd.wrong_dir else { return false };
        let Some(nv) = self.et.get_new_value_hash(tag, Some(wrong_dir)) else { return false };
        // don't cross delete if not overwriting
        if self.et.is_overwriting(&nv, None) == 0 {
            return false;
        }
        // don't cross delete if specifically deleting from the other directory
        // (Note: don't call GetValue() here because it shouldn't be called
        //  if IsOverwriting returns < 0 -- eg. when shifting)
        let is_wrong = |g: &PStr| g.eq_ignore_ascii_case(wrong_dir);
        if !nv.has_value() && nv.want_group().as_ref().is_some_and(is_wrong) {
            return false;
        }
        // remove this tag if found in this IFD
        self.cross_deleted.insert(id);
        true
    }

    /// `$et->GetNewValueHash($tagInfo, $dirName)`
    pub fn new_value_here(&self, tag: &TagRef) -> Option<NvRef> {
        self.et.get_new_value_hash(tag, Some(&PStr::from(&self.dir_name)))
    }

    // ---- setting the value -----------------------------------------------------------------

    /// Set the new value of a tag. Returns false if the tag is deleted or not added.
    fn set_value(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry, tag: &TagRef) -> bool {
        new.count = tag.count().unwrap_or(0) as f64;
        let mut new_value = self.new_value_here(tag);
        let mut old_val = Sv::Undef;
        let mut val = None;
        // format for the entry if it isn't the same as the format of the conversion
        let mut ifd_format = None;
        if new.action == Action::Add {
            // don't create new entry unless requested
            if let Some(nv) = &new_value {
                if !nv.is_creating() {
                    return false;
                }
                (new.overwriting, val) = self.is_overwriting(tag, nv, None);
            } else {
                if self.cross_deleted.contains(&new.id) {
                    return false; // don't create if cross deleting
                }
                val = ifd.mandatory.values.get(&new.id).cloned(); // get value for mandatory tag
                new.overwriting = true;
            }
            // convert using new format
            if let Some(format) = non_empty(tag.format()) {
                new.format = Format::new(format);
                // use Writable flag to specify IFD format code
                ifd_format = tag.writable();
            } else if let Some(format) = non_empty(tag.writable()) {
                new.format = Format::new(format);
            } else {
                warn(format!("No format for {} {}\n", self.name, tag.name()));
                return false;
            }
        } else if new_value.is_some() || self.cross_deleted.contains(&new.id) {
            if new_value.is_none() {
                new_value = self.et.get_new_value_hash(tag, ifd.wrong_dir.as_ref());
            }
            // read value
            old_val = if old.value.len() as i64 >= old.size { old.read_value() } else { Sv::Str(PStr::EMPTY) };
            ifd_format = self.set_write_format(old, new, tag);
            if let Some(nv) = &new_value {
                let known = Some(&old_val).filter(|v| v.is_defined());
                (new.overwriting, val) = self.is_overwriting(tag, nv, known);
            }
        }
        let outcome = if new.overwriting {
            self.convert_value(ifd, new, tag, new_value.as_ref(), &old_val, val)
        } else {
            Outcome::Keep
        };
        match outcome {
            Outcome::Drop => return false,
            Outcome::Keep if new.action == Action::Add => return false,
            Outcome::Keep => new.action = Action::Keep, // rewrite existing tag
            Outcome::Write => {
                // set format for EXIF IFD if different than conversion format
                if let Some(format) = non_empty(ifd_format) {
                    new.format = Format::new(format);
                }
            }
        }
        true
    }

    /// Does the new value replace the old one? A tag may have its own function for this, which
    /// also returns the new value. (Only the MWG module sets one, for EXIF:Artist.)
    fn is_overwriting(&mut self, tag: &TagRef, nv: &NvRef, old: Option<&Sv>) -> (bool, Option<Sv>) {
        if tag.flag("IsOverwriting") {
            let val = mwg::overwrite_string_list(self.et, nv, old);
            return (val.is_some(), val.and_then(Sv::defined));
        }
        (self.et.is_overwriting(nv, old) != 0, None)
    }

    /// Determine the format to write a new value of an existing tag. Returns the format for
    /// the entry if it is different.
    fn set_write_format(&self, old: &OldEntry, new: &mut NewEntry, tag: &TagRef) -> Option<PStr> {
        // by default, use 'Writable' format
        // (or use existing format if 'Writable' not specified)
        let writable = non_empty(tag.writable()).filter(|w| *w != "1").unwrap_or_else(|| old.format.name.clone());
        // (and override write format with 'Format' if specified)
        let format = non_empty(tag.format()).unwrap_or_else(|| writable.clone());
        let mut ifd_format = None;
        if format != new.format.name {
            // use different IFD format code if necessary
            if self.in_maker_notes {
                // always preserve IFD format in maker notes
                ifd_format = Some(old.format.name.clone());
            } else if writable != format {
                // use specified IFD format
                ifd_format = Some(writable);
            }
            // write in specified format
            new.format = Format::new(format);
        }
        if self.in_maker_notes && old.read_format.name != "string" && old.read_format.name != "undef" {
            // keep same size in maker notes unless string or binary
            new.count = new.format.count(old.count * old.format.size());
        }
        ifd_format
    }

    /// Convert the new value to binary data.
    fn convert_value(
        &mut self,
        ifd: &mut Ifd,
        new: &mut NewEntry,
        tag: &TagRef,
        new_value: Option<&NvRef>,
        old_val: &Sv,
        val: Option<Sv>,
    ) -> Outcome {
        let val = val.or_else(|| new_value.and_then(|nv| self.et.get_new_value(nv)));
        // value undefined if deleting this tag
        // (also delete tag if cross-deleting and this isn't a date/time shift)
        let is_shift = new_value.is_some_and(|nv| nv.shift.borrow().is_defined());
        let delete = self.cross_deleted.contains(&new.id) && !is_shift;
        let Some(val) = val.as_ref().filter(|_| !delete) else {
            if val.is_none() && tag.raw_conv_inv().is_some() && new_value.is_some_and(|nv| nv.has_value()) {
                // error in RawConvInv, so rewrite existing tag
                return Outcome::Keep;
            }
            if new.action == Action::Edit {
                self.et.w.changed += 1;
                self.et.verbose_value(format!("- {}:{}", self.dir_name, tag.name()), old_val, "");
            }
            return Outcome::Drop;
        };
        if new.count < 0.0 {
            // set count to number of values if variable
            new.count = split_words(&val.to_pstr()).len() as f64;
        }
        // convert to binary format
        // (a fraction would need more values than there are)
        let count = (new.count.fract() == 0.0).then_some(new.count as i64);
        let Some(value) = count.and_then(|n| write_value(val, &new.format.name.to_text(), Some(n))) else {
            self.et.warn(format!("Invalid value for {}:{}", self.dir_name, tag.name()));
            return Outcome::Keep;
        };
        if value.is_empty() {
            self.et.warn(format!("Can't write zero length {} in {}", tag.name(), self.table.group(1)));
            return Outcome::Keep;
        }
        // limit maximum value length in JPEG images
        // (max segment size is 65533 bytes and the min EXIF size is 96 incl an additional IFD entry)
        if self.et.file_type == "JPEG" && value.len() > 65436 && tag.name() != "PreviewImage" {
            let is_maker_notes = tag.maker_notes().is_some_and(|n| n != 0);
            let name = if is_maker_notes { "MakerNotes".into() } else { tag.name() };
            self.et.warn_minor(format!("Writing large value for {name}"), 1);
        }
        // re-code if necessary
        new.value = match &self.charset {
            _ if new.format.name == "utf8" => self.et.encode(&value, "UTF8", None),
            Some(charset) if new.format.name == "string" => self.et.encode(&value, charset, None),
            _ => value,
        };
        new.count = new.format.count(new.value.len() as i64);
        self.et.w.changed += 1;
        if ifd.mandatory.all.is_some() {
            // not all mandatory if we are writing any tag specifically
            if new_value.is_some() {
                ifd.mandatory.all = None;
                self.delete_all = None;
            } else {
                ifd.mandatory.added += 1; // count mandatory tags that we added
            }
        }
        if self.et.verbose() > 1 {
            let label = format!("{}:{}", self.dir_name, tag.name());
            if new.action == Action::Edit {
                self.et.verbose_value(format!("- {label}"), old_val, "");
            }
            let is_pair = tag.offset_pair().is_some_and(|n| n != 0);
            if is_pair && val.str_eq(DATA_PLACEHOLDER.to_string()) {
                outf!(self.et.options.text_out, "    + {label} = <tbd>\n");
            } else {
                let extra = if new_value.is_some() { "" } else { " (mandatory)" };
                self.et.verbose_value(format!("+ {label}"), val, extra);
            }
        }
        Outcome::Write
    }

    // ---- data that belongs to a tag -----------------------------------------------------------

    /// Create a new sub-directory. Returns false if there is nothing to write.
    fn create_sub_dir(&mut self, ifd: &mut Ifd, new: &mut NewEntry) -> bool {
        // may not be defined if we try to add a mandatory tag
        // to a directory that doesn't support it (eg. IFD1 in RW2 images)
        let Some(tag) = ifd.new_dir(new.id).cloned() else { return false };
        // make sure we don't try to generate a new MakerNotes directory
        // or a SubIFD
        if tag.maker_notes().is_some_and(|n| n != 0) || tag.name() == "SubIFD" {
            return false;
        }
        let is_ifd = tag.flag("SubIFD");
        let table = match tag.sub_dir().and_then(|s| non_empty(s.tag_table.clone())) {
            Some(name) => get_tag_table(&name),
            None => Some(self.table),
        };
        let Some(table) = table else { return false };
        // create empty source directory
        let fixup = Fixup::new();
        let mut source = DirInfo {
            parent: Some((&self.dir_name).into()),
            fixup: Some(fixup.clone()),
            dir_name: tag.groups().filter(|_| is_ifd).map(|g| g.name(1)),
            ..DirInfo::default()
        };
        // only add new directory if it isn't empty
        let Some(data) = self.et.write_directory(&mut source, table).filter(|d| !d.is_empty()) else { return false };
        // set the fixup start location
        if is_ifd {
            // subdirectory is referenced by an offset in value buffer
            new.value = int32(DIR_PLACEHOLDER);
            new.format = Format::new("int32u");
            ifd.sub_dirs.push(SubDirData {
                data,
                fixup: Some(fixup),
                offset: ifd.entries.len() as i64 + 8,
                in_values: false,
                blocks: Vec::new(),
                tag_id: None,
            });
        } else {
            // subdirectory goes directly into value buffer
            new.value = data;
            fixup.add_start(ifd.values.len() as i64);
            ifd.val_fixups.push(fixup);
            // use Writable to set format, otherwise 'undef'
            new.format = Format::new(tag.writable().unwrap_or_default());
            if new.format.id == 0 {
                new.format = Format::new("undef");
            }
        }
        new.tag = Some(tag);
        true
    }

    /// Get the new image that a tag refers to, for example a thumbnail. Returns false if there
    /// is none.
    fn load_data(&mut self, ifd: &mut Ifd, tag: &TagRef, id: i64) -> bool {
        let Some(name) = non_empty(tag.data_tag()) else { return true };
        if name == "LeicaTrailer" || self.offset_data.contains_key(&name) {
            return true;
        }
        // prefer tag from Composite table if it exists (otherwise
        // PreviewImage data would be taken from Extra tag)
        let val = match get_composite_tag_info(&name.to_text()) {
            Some(t) => self.et.get_new_value_hash(&t, None).and_then(|nv| self.et.get_new_value(&nv)),
            None => self.et.get_new_values(&name).into_iter().next().filter(Sv::is_defined),
        };
        let Some(data) = val else {
            if tag.flag("IsOffset") {
                self.et.warn(format!("{name} not found"));
            }
            ifd.set.remove(&id); // remove from list of tags we are setting
            return false;
        };
        let data = data.to_pstr();
        if name == "PreviewImage" && data.len() <= 4 {
            // must set DEL_PREVIEW flag now if preview fit into IFD
            self.et.w.del_preview = true;
        }
        self.offset_data.insert(name, data);
        true
    }
}
