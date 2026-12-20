// SPDX-License-Identifier: GPL-3.0-or-later
//! Sub-directories in the entries of an IFD: maker notes, other IFDs and everything else.

use super::entry::OldEntry;
use super::ifd::{Format, Ifd, IfdWriter, Res, SubDirData, DIR_PLACEHOLDER, FAIL};
use super::int32;
use super::value::{non_empty, Action, NewEntry};
use crate::engine::binary::{byte_order, read_value, set_byte_order, set_order};
use crate::engine::convert::is_int;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{get_tag_table, Table};
use crate::engine::tag::{Expr, SubDir, TagRef};
use crate::formats::maker_notes::locate_ifd;
use crate::perl::eval::Vars;
use crate::perl::{CodeRef, PStr, Sv};
use crate::write::fixup::Fixup;
use crate::write::image_data::ImageData;
use crate::{outf, rx};

/// Result of rewriting a sub-IFD.
enum SubIfd {
    Written(SubDirData),
    Deleted,
    /// The sub-IFD can't be read, so the tag that refers to it isn't written.
    Unreadable,
}

impl IfdWriter<'_> {
    /// Description of a sub-directory in the value of an existing entry.
    fn value_dir(&self, old: &OldEntry, tag: &TagRef) -> DirInfo {
        DirInfo {
            base: Some(self.base),
            data_pt: Some(old.data.clone()),
            data_pos: Some(old.data_pos),
            data_len: Some(old.data_len),
            dir_start: Some(old.ptr),
            dir_len: Some(old.size),
            parent: Some((&self.dir_name).into()),
            tag_info: Some(tag.clone()),
            raf: self.raf.clone(),
            ..DirInfo::default()
        }
    }

    /// Value of the `Start` or `Base` expression of a sub-directory.
    fn eval_dir<const N: usize>(&mut self, expr: &Expr, vars: [(&'static str, Sv); N]) -> Sv {
        let mut scope = Vars::new();
        for (name, val) in vars {
            scope.set(name, val);
        }
        self.et.eval_expr(expr, &mut scope).unwrap_or_default()
    }

    // ---- maker notes -------------------------------------------------------------------

    /// Write maker notes. Returns false if they are deleted.
    pub fn write_maker_notes(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry, tag: &TagRef) -> Res<bool> {
        // don't write new makernotes if we are deleting this group
        let delete = self.et.w.del_group.get(&b"MakerNotes"[..]).copied().unwrap_or(0);
        if delete != 0 && (delete != 2 || new.action != Action::Add) {
            let raw = self.et.is_raw_type();
            if raw != 0 && !(raw == 2 && self.dir_name == "ExifIFD") {
                let msg = format!("Can't delete MakerNotes from {}", self.et.str("FileType"));
                self.et.warn_minor(msg, 1);
            } else {
                if new.action != Action::Add {
                    self.et.w.changed += 1;
                    if self.et.verbose() != 0 {
                        outf!(self.et.options.text_out, "  Deleting MakerNotes\n");
                    }
                }
                return Ok(false);
            }
        }
        if new.action != Action::Keep && ifd.is_set(new.id) {
            // we are writing a whole new maker note block
            // --> add fixup information if necessary
            let fixup = self.new_value_here(tag).and_then(|nv| nv.maker_note_fixup.borrow().clone());
            if let Some(fixup) = fixup {
                // must clone fixup because we will be shifting it
                let fixup = fixup.deep_clone();
                fixup.add_start(ifd.values.len() as i64);
                ifd.val_fixups.push(fixup);
            }
            return Ok(true);
        }
        // update maker notes if possible
        let order = byte_order();
        let keep = self.edit_maker_notes(ifd, old, new, tag);
        set_order(order);
        Ok(keep)
    }

    /// Change existing maker notes. Returns false if nothing is left of them.
    fn edit_maker_notes(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry, tag: &TagRef) -> bool {
        let mut dir = DirInfo { dir_name: Some("MakerNotes".into()), ..self.value_dir(old, tag) };
        dir.set("Name", tag.name());
        if let Some(sub) = tag.sub_dir() {
            if sub.fix_base.is_some_and(|n| n != 0) {
                dir.fix_base = Some(1);
            }
            for name in ["FixOffsets", "EntryBased", "AutoFix"] {
                dir.set(name, sub.get(name));
            }
            if sub.base.is_some() {
                dir.set("NoFixBase", 1);
            }
            if let Some(order) = non_empty(sub.byte_order.clone()) {
                set_byte_order(&order);
            }
        }
        let Some((loc, data)) = self.rewrite_maker_notes(old, &mut dir) else { return true };
        if data.is_empty() {
            return false;
        }
        // restore existing header and substitute the new
        // maker notes for the old value
        let mut value = old.value.substr(0, loc).into_vec();
        value.extend_from_slice(&data);
        let fixup = dir.fixup.clone().unwrap_or_default();
        let relative = dir.get("Relative");
        let start = ifd.values.len() as i64;
        if relative.truthy() {
            // apply a one-time fixup to $loc since offsets are relative
            fixup.add_start(loc);
            // shift all offsets to be relative to new base
            let shift = old.data_pos + old.ptr + self.base - dir.base();
            fixup.add_shift(shift);
            fixup.apply(&mut value);
            if let Some(preview) = &mut self.et.w.preview_info {
                // remove all but PreviewImage fixup (since others shouldn't change)
                fixup.retain_marker("PreviewImage");
                // zero pointer so we can see how it gets shifted later
                fixup.set_marker_pointers(&mut value, "PreviewImage", 0, 0);
                // set the pointer to the start of the EXIF information
                // add preview image fixup to list of value fixups
                fixup.add_start(start);
                ifd.val_fixups.push(fixup);
                preview.base_shift = shift;
                preview.relative = true;
            }
        } else if relative.is_undef() {
            // (don't shift anything if relative flag set to zero (Pentax patch))
            let shift = self.maker_note_shift(&dir);
            fixup.add_start(start + loc);
            // permanently fix makernote offset errors
            fixup.add_shift(shift + dir.get("FixedBy").to_int());
            ifd.val_fixups.push(fixup);
            if let Some(preview) = self.et.w.preview_info.as_mut().filter(|p| !p.no_base_shift) {
                preview.base_shift = shift;
            }
        }
        new.value = value.into(); // write new value
        true
    }

    /// Rewrite maker notes using their own tables. Returns the position of the directory in the
    /// existing value and the new directory, or `None` if nothing has changed.
    fn rewrite_maker_notes(&mut self, old: &OldEntry, dir: &mut DirInfo) -> Option<(i64, PStr)> {
        // get the proper tag table for these maker notes
        let tag = old.tag.as_ref();
        let sub = tag.and_then(|t| t.sub_dir());
        if sub.is_none() {
            self.et.warn("Internal problem getting maker notes tag table");
        }
        let not_ifd = sub.is_some() && tag.is_some_and(|t| t.flag("NotIFD"));
        let table = sub.as_ref().and_then(|s| non_empty(s.tag_table.clone())).and_then(|name| get_tag_table(&name));
        let mut proc = sub.as_ref().and_then(|s| s.write_proc.clone());
        proc = proc.or_else(|| table.and_then(|t| t.write_proc()));
        let table = table.unwrap_or(self.table);
        let is_preview = |p: &CodeRef| p.is("Image::ExifTool::MakerNotes::WriteUnknownOrPreview");
        let mut loc = None;
        if proc.as_ref().is_some_and(is_preview) && old.value.starts_with(b"\xff\xd8\xff") {
            loc = Some(0);
        } else if !not_ifd {
            // look for IFD-style maker notes
            loc = locate_ifd(self.et, dir);
        }
        if let Some(loc) = loc {
            // we need fixup data for this subdirectory
            let fixup = Fixup::new();
            dir.fixup = Some(fixup.clone());
            // rewrite maker notes
            let changed = self.et.w.changed;
            let data = self.et.write_directory_with(dir, table, proc.as_ref());
            // return original data if nothing changed and no fixups
            return data.filter(|_| changed != self.et.w.changed || !fixup.is_empty()).map(|d| (loc, d));
        }
        if table.process_proc().is_some_and(|p| p.is("Image::ExifTool::ProcessBinaryData")) {
            let mut loc = 0;
            if let Some(start) = sub.as_ref().and_then(|s| s.start.clone()) {
                let start = self.eval_dir(&start, [("valuePtr", old.ptr.into())]).to_int();
                loc = start - old.ptr;
                dir.dir_start = Some(start);
                dir.dir_len = Some(dir.len() - loc);
            }
            // rewrite maker notes
            return self.et.write_directory(dir, table).map(|d| (loc, d));
        }
        if not_ifd {
            proc?;
            return self.et.write_directory(dir, table).map(|d| (0, d));
        }
        let msg = "Maker notes could not be parsed";
        if self.et.file_type == "JPEG" {
            self.et.warn_minor(msg, 1);
        } else {
            self.et.error_minor(msg, true);
        }
        None
    }

    /// How much to shift the offsets in maker notes because their base has changed.
    fn maker_note_shift(&mut self, dir: &DirInfo) -> i64 {
        // shift offset base if shifted in the original image or if FixBase
        // was used, but be careful of automatic FixBase with negative shifts
        // since they may lead to negative (invalid) offsets (casio_edit_problem.jpg)
        let shift = self.base - dir.base();
        if dir.flag("AutoFix") {
            return 0;
        }
        // allow negative base shift if offsets are bigger (PentaxOptioWP.jpg)
        let min_offset = dir.get("MinOffset");
        let is_negative = shift < 0 && (!min_offset.truthy() || min_offset.to_int() + shift < 0);
        if dir.fix_base.unwrap_or(0) == 0 || !is_negative {
            return shift;
        }
        let fix_base = self.et.options.fix_base.clone();
        if fix_base.is_undef() {
            let what = if self.et.options.ignore_minor_errors.truthy() { "ignored" } else { "fix or ignore?" };
            self.et.error_minor(format!("MakerNotes offsets may be incorrect ({what})"), true);
        } else if fix_base.str_eq("") {
            self.et.warn("Fixed incorrect MakerNotes offsets");
            return 0;
        }
        shift
    }

    // ---- sub-IFDs -------------------------------------------------------------------------

    /// Rewrite existing sub-IFDs. Returns false if there are none left.
    pub fn write_sub_ifds(&mut self, ifd: &mut Ifd, old: &OldEntry, new: &mut NewEntry, tag: &TagRef) -> Res<bool> {
        let Some(sub) = tag.sub_dir() else { return Ok(true) };
        let table = match non_empty(sub.tag_table.clone()) {
            Some(name) => get_tag_table(&name).ok_or(FAIL)?,
            None => self.table,
        };
        // must handle sub-IFD's specially since the values
        // are actually offsets to subdirectories
        if old.read_count == 0.0 {
            // can't have zero count
            let msg = format!("{} entry {} has zero count", self.name, ifd.index);
            return if self.et.error_minor(msg, true) { Err(FAIL) } else { Ok(false) };
        }
        // determine directory name for this IFD
        let name = non_empty(tag.groups().map(|g| g.name(1))).unwrap_or_else(|| tag.name());
        let mut name = name.to_text().into_owned();
        // all makernotes directory names must be 'MakerNotes'
        if table.group(0) == "MakerNotes" {
            name = "MakerNotes".into();
        }
        let count = old.read_count.ceil() as i64;
        let mut written = 0;
        for i in 0..count {
            // add IFD number if more than one
            if i > 0 {
                name = format!("{}{i}", name.trim_end_matches(|c: char| c.is_ascii_digit()));
            }
            let pos = i * old.read_format.size();
            let start = read_value(&old.data, old.ptr + pos, &old.read_format.name, Some(1), Some(old.size - pos));
            let mut data = match self.write_sub_ifd(&start, &name, &sub, table, tag)? {
                SubIfd::Written(data) => data,
                SubIfd::Deleted => continue,
                SubIfd::Unreadable => return Ok(false),
            };
            // handle data blocks that we will transfer later
            self.blocks.extend(data.blocks.iter().cloned());
            // (the position is where the pointer is now if all directories exist)
            if count > 1 {
                data.offset = ifd.values.len() as i64 + i * 4;
                data.in_values = true;
            } else {
                data.offset = ifd.entries.len() as i64 + 8;
            }
            data.tag_id = Some(new.id);
            // add to list of subdirectories we will append later
            ifd.sub_dirs.push(data);
            written += 1; // count number of subdirs written
        }
        if written == 0 {
            return Ok(false);
        }
        // must change location of subdir offset if we deleted
        // a directory and only one remains
        if let Some(last) = ifd.sub_dirs.last_mut().filter(|_| written == 1 && count > 1) {
            last.in_values = false;
            last.offset = ifd.entries.len() as i64 + 8;
        }
        // temporarily set values to placeholders
        // (will set to actual offset later when we know what it is)
        new.value = int32(DIR_PLACEHOLDER).repeat(written).into();
        // set new format to int32u for IFD
        new.format = Format::new(non_empty(tag.str("FixFormat")).unwrap_or_else(|| "int32u".into()));
        Ok(true)
    }

    /// Rewrite one of the sub-IFDs.
    fn write_sub_ifd(&mut self, pointer: &Sv, name: &str, sub: &SubDir, table: Table, tag: &TagRef) -> Res<SubIfd> {
        let mut start = pointer.to_int() - self.data_pos;
        let mut header_len = 0;
        if let Some(expr) = &sub.start {
            // (the pointer is undefined if the value is too short for the format)
            let new_start = self.eval_dir(expr, [("val", pointer.clone())]);
            if !is_int(&new_start.to_pstr()) {
                self.et.error(format!("Bad subdirectory start for {}", tag.name()));
                return Ok(SubIfd::Deleted);
            }
            let new_start = new_start.to_int() - self.data_pos;
            header_len = new_start - start;
            start = new_start;
        }
        let mut base = self.base;
        if let Some(expr) = sub.base.as_ref().filter(|e| e.src.truthy()) {
            base += self.eval_dir(expr, [("start", (start + self.data_pos).into()), ("base", self.base.into())]).to_int();
        }
        // (offsets are changed immediately if they are relative (Sony IDC hack))
        let relative = sub.get("RelativeBase").truthy();
        let mut dir = DirInfo {
            base: Some(base),
            data_pt: Some(self.data.clone()),
            data_pos: Some(self.data_pos - base + self.base),
            data_len: Some(self.data_len),
            dir_start: Some(start),
            dir_name: Some(name.into()),
            tag_info: Some(tag.clone()),
            parent: Some((&self.dir_name).into()),
            fixup: (!relative).then(Fixup::new),
            raf: self.raf.clone(),
            ..DirInfo::default()
        };
        dir.set("Name", tag.name());
        // set ImageData only for 1st level SubIFD's
        if matches!(self.image_flag, ImageData::Main) && !relative {
            dir.image_data = ImageData::SubIfd;
        }
        // pass on header pointer only for certain sub IFD's
        if tag.int("SubIFD") == 2 {
            dir.header = self.dir().header.clone();
        }
        // is the subdirectory outside our current data?
        if start < 0 || start + 2 > self.data_len {
            if self.raf.is_some() {
                // reset SubDirectory buffer (we will load it later)
                dir.data_pt = Some(PStr::EMPTY);
                dir.data_len = Some(0);
            } else {
                let msg = format!("Can't read {name} data");
                if table.var("MINOR_ERRORS").truthy() {
                    self.et.warn(format!("{msg}. Ignored."));
                } else if self.et.error_minor(msg, self.in_maker_notes) {
                    return Err(FAIL);
                }
                return Ok(SubIfd::Unreadable); // don't write this directory
            }
        }
        let Some(mut data) = self.et.write_directory_with(&mut dir, table, sub.write_proc.as_ref()) else {
            // WriteDirectory should have issued an error, but check just in case
            if !self.et.value.contains_key(&b"Error"[..]) {
                self.et.error(format!("Error writing {name}"));
            }
            return Err(FAIL);
        };
        if let Some(sorted) = dir.get("SortedData").defined() {
            self.data = sorted.data();
        }
        // add back original header if necessary (eg. Ricoh GR)
        if header_len > 0 && start <= self.data_len {
            data = [self.data.substr(start - header_len, header_len), data].concat().into();
            if let Some(fixup) = &dir.fixup {
                fixup.add_start(header_len);
            }
        }
        let mut blocks = dir.image_data.blocks().unwrap_or_default().to_vec();
        if data.is_empty() {
            if !self.in_maker_notes {
                return Ok(SubIfd::Deleted);
            }
            // don't delete MakerNote Sub-IFD's, write empty IFD instead
            data = PStr::from_static(&[0; 6]);
            // reset SubIFD ImageData and Fixup just to be safe
            blocks.clear();
            dir.fixup = None;
        }
        Ok(SubIfd::Written(SubDirData { data, fixup: dir.fixup, offset: 0, in_values: false, blocks, tag_id: None }))
    }

    // ---- other sub-directories ----------------------------------------------------------------

    /// Rewrite an existing sub-directory in the value of a tag. Returns false if it is deleted.
    pub fn write_sub_dir(&mut self, ifd: &mut Ifd, old: &mut OldEntry, new: &mut NewEntry, tag: &TagRef) -> bool {
        // ('$valuePtr' type only)
        let Some(sub) = tag.sub_dir() else { return true };
        if sub.start.as_ref().is_some_and(|e| !rx!(r"\$valuePtr").is_match(&e.src)) {
            return true;
        }
        let Some(table) = non_empty(sub.tag_table.clone()).and_then(|name| get_tag_table(&name)) else { return true };
        // set subdirectory Start and Base
        let mut start = old.ptr;
        if let Some(expr) = &sub.start {
            start = self.eval_dir(expr, [("valuePtr", old.ptr.into())]).to_int();
            // must adjust directory size if start changed
            old.size -= start - old.ptr;
        }
        let mut base = self.base;
        if let Some(expr) = sub.base.as_ref().filter(|e| e.src.truthy()) {
            base += self.eval_dir(expr, [("start", (start + old.data_pos).into()), ("base", self.base.into())]).to_int();
        }
        let fixup = Fixup::new();
        let mut dir = DirInfo {
            base: Some(base),
            data_pos: Some(old.data_pos - base + self.base),
            dir_start: Some(start),
            dir_name: sub.dir_name.clone(),
            fixup: Some(fixup.clone()),
            ..self.value_dir(old, tag)
        };
        if old.size == 0 {
            // replace with dummy data if empty to prevent WriteDirectory
            // routines from accessing data they shouldn't
            dir.data_pt = Some(PStr::EMPTY);
            dir.data_len = Some(0);
            dir.dir_start = Some(0);
            dir.data_pos = Some(dir.pos() + start);
        }
        let order = byte_order();
        if let Some(order) = non_empty(sub.byte_order.clone()) {
            set_byte_order(&order);
        }
        let data = self.et.write_directory_with(&mut dir, table, sub.write_proc.as_ref());
        set_order(order);
        let changed = data.is_some();
        let header_len = start - old.ptr;
        let mut value = match data {
            Some(data) if header_len != 0 => {
                fixup.add_start(header_len);
                [old.data.substr(old.ptr, header_len), data].concat()
            }
            Some(data) => data.into_vec(),
            // (IPTC may have been padded to calculate its digest)
            None => dir.get("PaddedData").defined().map_or_else(|| old.value.clone(), |v| v.data()).into_vec(),
        };
        // don't delete a previously empty makernote directory
        if value.is_empty() && (old.size != 0 || !self.in_maker_notes) {
            return false;
        }
        if !fixup.is_empty() && dir.base() == self.base {
            fixup.add_start(ifd.values.len() as i64);
            ifd.val_fixups.push(fixup);
        } else if changed {
            // apply fixup in case we added a header (header_len above)
            fixup.apply(&mut value);
        }
        new.value = value.into();
        true
    }
}
