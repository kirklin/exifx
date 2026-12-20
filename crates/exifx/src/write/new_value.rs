// SPDX-License-Identifier: GPL-3.0-or-later
//! New values for tags: the entries of `$$self{NEW_VALUE}`.
//!
//! There is a list of entries for each tag definition, with one entry for each group where the
//! tag is written. They are created by SetNewValue and used by the functions that write a file.
//! [`ExifTool::save_new_values`] and [`ExifTool::restore_new_values`] return to an earlier state,
//! for new values that apply to several files.

use super::fixup::FixupRef;
use crate::engine::info::is_same_id;
use crate::engine::lookup::find_tags;
use crate::engine::table::{table, Table};
use crate::engine::tag::{Conv, TagId, TagRef};
use crate::engine::{addr, convert, globals, ExifTool, FxIndexMap};
use crate::{pcat, pdata};
use crate::perl::eval::Vars;
use crate::perl::pstr::index;
use crate::perl::{PStr, Sv};
use rustc_hash::FxHashSet;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Reference to a new value (`$nvHash`).
pub type NvRef = Rc<NewValue>;

/// New values by [address](crate::engine::addr) of the tag definition.
pub type NewValues = FxIndexMap<usize, NvRef>;

/// Tag definitions by their ID.
pub type TagsById = FxIndexMap<TagId, TagRef>;

/// Family 0 groups where a tag and the tags related to it are created.
pub type CreateGroups = Rc<RefCell<FxHashSet<PStr>>>;

/// New value of a tag for one write group.
#[derive(Clone)]
pub struct NewValue {
    /// `TagInfo`
    pub tag: TagRef,
    /// `WriteGroup`: group where the information is written (correct case).
    pub write_group: RefCell<PStr>,
    /// `WantGroup`: group as it was specified. (The key doesn't exist until `SetNewValue` has set it.)
    pub want_group: RefCell<Option<Option<PStr>>>,
    /// `Value`: raw values to add. `None` if deleting the tag.
    pub value: RefCell<Option<Vec<Sv>>>,
    /// `DelValue`: raw values to delete. The list is empty if values are only added to the
    /// existing ones, or if they are shifted.
    pub del_value: RefCell<Option<Vec<Sv>>>,
    /// `IsCreating`: 1 to add the tag if it doesn't exist, 2 to create tags but not new
    /// groups. `None` if only existing tags are changed or deleted.
    pub is_creating: Cell<Option<i64>>,
    /// `EditOnly`: never create the tag.
    pub edit_only: Cell<bool>,
    /// `CreateOnly`: never change an existing tag.
    pub create_only: Cell<bool>,
    /// `CreateGroups`: family 0 groups where the tag may be created. This is shared by all
    /// entries that were created together.
    pub create_groups: RefCell<CreateGroups>,
    /// `NoReplace`: created with Replace=0.
    pub no_replace: Cell<bool>,
    /// `AddBefore`: number of list items added by a later call with Replace=0.
    pub add_before: Cell<Option<usize>>,
    /// `Shift` and `ShiftOffset`
    pub shift: RefCell<Sv>,
    pub shift_offset: RefCell<Sv>,
    /// `Save`: number of the call of `SaveNewValues` that saved this entry (0 if none did).
    pub save: Cell<i64>,
    /// `Order`: when this was created relative to others.
    pub order: Cell<i64>,
    /// `MAKER_NOTE_FIXUP`
    pub maker_note_fixup: RefCell<Option<FixupRef>>,
    /// `Next`: next new value for the same tag.
    pub next: RefCell<Option<NvRef>>,
}

impl NewValue {
    pub fn new(tag: &TagRef, write_group: PStr, order: i64) -> NewValue {
        NewValue {
            tag: tag.clone(),
            write_group: RefCell::new(write_group),
            want_group: RefCell::new(None),
            value: RefCell::new(None),
            del_value: RefCell::new(None),
            is_creating: Cell::new(None),
            edit_only: Cell::new(false),
            create_only: Cell::new(false),
            create_groups: RefCell::default(),
            no_replace: Cell::new(false),
            add_before: Cell::new(None),
            shift: RefCell::default(),
            shift_offset: RefCell::default(),
            save: Cell::new(0),
            order: Cell::new(order),
            maker_note_fixup: RefCell::new(None),
            next: RefCell::new(None),
        }
    }

    /// `GetWriteGroup($nvHash)`: the group in which the tag is written.
    ///
    /// @perl Image::ExifTool::GetWriteGroup
    pub fn write_group(&self) -> PStr {
        self.write_group.borrow().clone()
    }

    /// The group that was specified for `SetNewValue` (`$$nvHash{WantGroup}`).
    pub fn want_group(&self) -> Option<PStr> {
        self.want_group.borrow().clone().flatten()
    }

    /// Is there a value to write (`$$nvHash{Value}`)?
    pub fn has_value(&self) -> bool {
        self.value.borrow().is_some()
    }

    pub fn has_del_value(&self) -> bool {
        self.del_value.borrow().is_some()
    }

    /// Is the tag added if it doesn't exist (`$$nvHash{IsCreating}`)?
    pub fn is_creating(&self) -> bool {
        self.is_creating.get().is_some_and(|n| n != 0)
    }

    pub fn next(&self) -> Option<NvRef> {
        self.next.borrow().clone()
    }

    /// Is this the entry for a write group?
    fn is_for(&self, group: &PStr) -> bool {
        let own = self.write_group.borrow();
        // QuickTime and All are special cases because all group1 tags may be updated at once
        *own == *group
            || matches!(&own[..], b"QuickTime" | b"All")
            // replace existing entry if WriteGroup is 'All' (avoids confusion of forum10349)
            || *group == "All"
            // (also handles case where "EXIF" is specified as a write group)
            || (*own == "EXIF" && index(group, b"IFD", 0).is_some())
    }

    /// Must this entry be kept, because it was saved after `ProtectSaved` new values?
    fn is_protected(&self, protect_saved: Option<i64>) -> bool {
        self.save.get() != 0 && protect_saved.is_some_and(|n| self.save.get() > n)
    }
}

/// This entry and all that follow it.
pub fn chain(first: Option<NvRef>) -> impl Iterator<Item = NvRef> {
    std::iter::successors(first, |n| n.next())
}

/// `LastInList`: append entries to a list.
///
/// @perl Image::ExifTool::LastInList
fn append(values: &mut NewValues, key: usize, new: NvRef) {
    match chain(values.get(&key).cloned()).last() {
        Some(last) => *last.next.borrow_mut() = Some(new),
        None => {
            values.insert(key, new);
        }
    }
}

impl ExifTool {
    // ---- entries -----------------------------------------------------------------------

    /// `$self->GetNewValueHash($tagInfo, $writeGroup)`: the new value of a tag for a write
    /// group, or the first one if no group is given.
    ///
    /// @perl Image::ExifTool::GetNewValueHash
    pub fn get_new_value_hash(&self, tag: &TagRef, write_group: Option<&PStr>) -> Option<NvRef> {
        let first = self.w.new_value.get(&addr(tag)).cloned();
        match write_group.filter(|g| g.truthy()) {
            Some(group) => chain(first).find(|nv| nv.is_for(group)),
            None => first,
        }
    }

    /// `$self->GetNewValueHash($tagInfo, $writeGroup, 'create', $protectSaved, $deleting)`: the
    /// entry for a write group in order to change it. It is created if it doesn't exist, and
    /// copied if it was saved by [`ExifTool::save_new_values`]. `None` if it may not be changed
    /// because it was saved after `protect_saved`. `deleting` is true if a value is deleted.
    pub(super) fn create_new_value(
        &mut self,
        tag: &TagRef,
        write_group: &PStr,
        protect_saved: Option<i64>,
        deleting: bool,
    ) -> Option<NvRef> {
        if let Some(nv) = self.get_new_value_hash(tag, Some(write_group)) {
            if nv.save.get() == 0 {
                return Some(nv);
            }
            let protect = nv.is_protected(protect_saved);
            // this is a bit tricky: we want to add to a protected entry only if we are adding a
            // conditional delete (deleting, or DelValue with no Shift) or accumulating List
            // items (NoReplace)
            // (NOTE: this should be looked into --> lists may be accumulated instead of being
            // replaced as expected when copying to the same list from different dynamic
            // -tagsFromFile source files)
            let is_conditional = nv.has_del_value() && nv.shift.borrow().is_undef();
            if protect && !(nv.no_replace.get() || deleting || is_conditional) {
                return None; // honour ProtectSaved value by not writing this tag
            }
            self.save_new_value(&Rc::new(NewValue::clone(&nv)));
            nv.save.set(0); // don't save it again
            if protect {
                if let Some(v) = &*nv.value.borrow() {
                    nv.add_before.set(Some(v.len()));
                }
            }
            return Some(nv);
        }
        let nv = Rc::new(NewValue::new(tag, write_group.clone(), self.w.nv_count));
        self.w.nv_count += 1;
        append(&mut self.w.new_value, addr(tag), nv.clone());
        Some(nv)
    }

    /// `$self->GetNewValueHash($tagInfo, $writeGroup, 'delete', $protectSaved)`: remove the
    /// entry for a write group, unless it was saved after `protect_saved`.
    pub(super) fn delete_new_value(&mut self, tag: &TagRef, write_group: &PStr, protect_saved: Option<i64>) {
        if let Some(nv) = self.get_new_value_hash(tag, Some(write_group)) {
            if !nv.is_protected(protect_saved) {
                self.remove_new_value(&nv);
            }
        }
    }

    /// Add an entry to the beginning of the list of saved values for its tag.
    fn save_new_value(&mut self, nv: &NvRef) {
        let saved = self.w.save_new_value.get_or_insert_default();
        let next = saved.insert(addr(&nv.tag), nv.clone());
        *nv.next.borrow_mut() = next;
    }

    /// `$self->RemoveNewValueHash($nvHash, $tagInfo)`: remove an entry from the list of its tag
    /// (and save it if necessary).
    ///
    /// @perl Image::ExifTool::RemoveNewValueHash
    pub(super) fn remove_new_value(&mut self, nv: &NvRef) {
        let key = addr(&nv.tag);
        let first = self.w.new_value.get(&key).cloned();
        if first.as_ref().is_some_and(|f| Rc::ptr_eq(f, nv)) {
            match nv.next() {
                Some(next) => self.w.new_value.insert(key, next),
                None => self.w.new_value.shift_remove(&key),
            };
        } else if let Some(prev) = chain(first).find(|p| p.next().is_some_and(|n| Rc::ptr_eq(&n, nv))) {
            *prev.next.borrow_mut() = nv.next();
        }
        // save the existing entry if necessary
        if nv.save.get() != 0 {
            self.save_new_value(nv);
        }
    }

    /// `$self->RemoveNewValuesForGroup($group)`: remove the new values of all tags in a group.
    ///
    /// @perl Image::ExifTool::RemoveNewValuesForGroup
    pub(super) fn remove_new_values_for_group(&mut self, group: &PStr) {
        // make list of all groups we must remove
        let mut groups = vec![group.clone()];
        if let Some(more) = pdata!("Writer.pl/removeGroups").lookup(group) {
            groups.extend(more.items().map(|n| n.to_pstr()));
        }
        // loop through all new values, and remove any in this group
        let all: Vec<NvRef> = self.w.new_value.values().flat_map(|first| chain(Some(first.clone()))).collect();
        for nv in all {
            let grp0 = self.get_group(&nv.tag, 0);
            let mut wgrp = nv.write_group();
            if wgrp == grp0 {
                wgrp = self.get_group(&nv.tag, 1); // use group1 if write group is not specific
            }
            let is_same = |g: &PStr| g.eq_ignore_ascii_case(&grp0) || g.eq_ignore_ascii_case(&wgrp);
            let removed = groups.iter().any(is_same) && !nv.tag.flag("KeepWhenDeleteAll");
            if grp0 == "*" || wgrp == "*" || removed {
                self.vprint(1, format!("Removed new value for {wgrp}:{}\n", nv.tag.name()));
                self.remove_new_value(&nv);
            }
        }
    }

    // ---- all new values ----------------------------------------------------------------

    /// `$$self{NEW_VALUE}{$tagInfo}`: is there a new value for a tag (or is it deleted)?
    pub fn has_new_value(&self, tag: &TagRef) -> bool {
        self.w.new_value.contains_key(&addr(tag))
    }

    /// Same as [`ExifTool::has_new_value`] for a tag of the Extra table.
    pub fn has_new_extra(&self, name: &str) -> bool {
        table("Extra").info(name).is_some_and(|t| self.has_new_value(&t))
    }

    /// `$self->GetNewTagInfoList($table)`: definitions of all tags that have a new value,
    /// in the order they were set. Only those of one table if it is given.
    ///
    /// @perl Image::ExifTool::GetNewTagInfoList
    pub fn get_new_tag_info_list(&self, table: Option<Table>) -> Vec<TagRef> {
        let tags = self.w.new_value.values().map(|nv| &nv.tag);
        tags.filter(|t| table.is_none() || t.table() == table).cloned().collect()
    }

    /// `$self->GetNewTagInfoHash(@tables)`: the same by tag ID, for one or more tables. There is
    /// only one definition for each ID, even if it has a list of conditional definitions.
    ///
    /// @perl Image::ExifTool::GetNewTagInfoHash
    pub fn get_new_tag_info_hash(&self, tables: &[Table]) -> TagsById {
        let tags = tables.iter().flat_map(|t| self.get_new_tag_info_list(Some(*t)));
        tags.map(|t| (t.id(), t)).collect()
    }

    /// `$self->CountNewValues()`: number of new values, and how many of them don't require
    /// rewriting the file.
    ///
    /// @perl Image::ExifTool::CountNewValues
    pub fn count_new_values(&self) -> (i64, i64) {
        // don't count tags that don't write anything
        let tags = || self.w.new_value.values().map(|nv| &nv.tag).filter(|t| !t.flag("WriteNothing"));
        let pseudo = tags().filter(|t| t.flag("WritePseudo")).count();
        ((tags().count() + self.w.del_group.len()) as i64, pseudo as i64)
    }

    /// `$self->SaveNewValues()`: save the new values, to return to them later with
    /// [`ExifTool::restore_new_values`]. Returns how often they have been saved.
    ///
    /// @perl Image::ExifTool::SaveNewValues
    pub fn save_new_values(&mut self) -> i64 {
        crate::engine::binary::init_order();
        self.w.save_count += 1;
        for nv in self.w.new_value.values().flat_map(|first| chain(Some(first.clone()))) {
            // set Save count if not done already
            if nv.save.get() == 0 {
                nv.save.set(self.w.save_count);
            }
        }
        // initialize hash for saving overwritten new values
        self.w.save_new_value = Some(NewValues::default());
        // make a copy of the delete group hash
        self.w.save_del_group = self.w.del_group.clone();
        self.w.save_count
    }

    /// `$self->RestoreNewValues()`: return to the new values that were saved last.
    ///
    /// Restores saved new values, but currently doesn't restore them in the original order, so
    /// there may be some minor side-effects when restoring tags with overlapping groups. eg)
    /// XMP:Identifier, XMP-dc:Identifier. Also, this doesn't do the right thing for list-type
    /// tags which accumulate values across a save point.
    ///
    /// @perl Image::ExifTool::RestoreNewValues
    pub fn restore_new_values(&mut self) {
        crate::engine::binary::init_order();
        // 1) remove any new values which don't have the Save flag set
        self.w.new_value.retain(|_, first| {
            let saved: Vec<NvRef> = chain(Some(first.clone())).filter(|nv| nv.save.get() != 0).collect();
            let nexts = saved.iter().skip(1).cloned().map(Some).chain([None]);
            for (nv, next) in saved.iter().zip(nexts) {
                *nv.next.borrow_mut() = next;
            }
            match saved.first() {
                Some(nv) => {
                    *first = nv.clone();
                    true
                }
                None => false,
            }
        });
        // 2) restore saved new values
        if let Some(saved) = self.w.save_new_value.replace(NewValues::default()) {
            for (key, nv) in saved {
                append(&mut self.w.new_value, key, nv); // add saved values to end of list
            }
        }
        // 3) restore delete groups
        self.w.del_group = self.w.save_del_group.clone();
    }

    // ---- values ------------------------------------------------------------------------

    /// `$self->GetNewValue($tag)`: raw new values of a tag, given by its name and optional
    /// groups of family 0 or 1. The case is significant. The list is empty if the tag is
    /// deleted, or if there is no new value.
    ///
    /// @perl Image::ExifTool::GetNewValue
    pub fn get_new_values(&mut self, tag: impl AsRef<[u8]>) -> Vec<Sv> {
        self.find_new_value(tag.as_ref()).map_or_else(Vec::new, |nv| self.get_new_value_list(&nv))
    }

    /// The new value of a tag given by its name. Preferentially returns the one from the Extra
    /// table if a writable Extra tag exists.
    pub fn find_new_value(&self, tag: &[u8]) -> Option<NvRef> {
        if self.w.new_value.is_empty() {
            return None;
        }
        if let Some(extra) = table("Extra").info(tag).filter(|t| t.flag("Writable")) {
            return self.get_new_value_hash(&extra, None);
        }
        // separate group from tag name
        let (groups, name) = match tag.iter().rposition(|&b| b == b':') {
            Some(i) => (&tag[..i], &tag[i + 1..]),
            None => (&b""[..], tag),
        };
        let groups: Vec<&[u8]> = groups.split(|&b| b == b':').filter(|_| !groups.is_empty()).collect();
        // decide which tag we want
        let mut found = None;
        for tag in find_tags(name) {
            let Some(mut nv) = self.get_new_value_hash(&tag, None) else { continue };
            // select tag in specified group(s) if necessary
            let in_groups = groups.iter().all(|group| {
                if self.is_in_group(&nv, group) {
                    return true;
                }
                // step to next entry in list
                match nv.next() {
                    Some(next) => {
                        nv = next;
                        true
                    }
                    None => false,
                }
            });
            if in_groups {
                // give priority to the one we are creating
                let is_creating = nv.is_creating.get().is_some();
                found = Some(nv);
                if is_creating {
                    break;
                }
            }
        }
        found
    }

    /// Is a new value for a group of family 0, 1 or 7?
    fn is_in_group(&self, nv: &NvRef, group: &[u8]) -> bool {
        let write_group = nv.write_group.borrow();
        // check family 1 group only if WriteGroup is not specific, otherwise family 0
        let family = i64::from(self.get_group(&nv.tag, 0) == *write_group);
        let is_id = |g: &[u8]| g.get(..3).is_some_and(|p| p.eq_ignore_ascii_case(b"ID-"));
        write_group[..] == *group
            || self.get_group(&nv.tag, family)[..] == *group
            || (is_id(group) && is_same_id(&nv.tag.id().to_pstr(), &group[3..]))
    }

    /// `$self->GetNewValue($nvHash)` in scalar context: the raw value to write, or `None`
    /// to delete the tag. Call it after [`ExifTool::is_overwriting`].
    pub fn get_new_value(&mut self, nv: &NvRef) -> Option<Sv> {
        self.raw_values(nv).into_iter().next()?.defined()
    }

    /// `$self->GetNewValue($nvHash)` in list context: all raw values to write.
    pub fn get_new_value_list(&mut self, nv: &NvRef) -> Vec<Sv> {
        let mut vals = self.raw_values(nv);
        // remove duplicates if requested
        if vals.len() > 1 && self.option("NoDups").truthy() {
            let mut seen = FxHashSet::default();
            vals.retain(|v| seen.insert(v.to_pstr()));
        }
        vals
    }

    /// The values to write, after the inverse raw conversion if there is one. They are checked
    /// again if they were shifted.
    fn raw_values(&mut self, nv: &NvRef) -> Vec<Sv> {
        let Some(mut vals) = nv.value.borrow().clone() else { return Vec::new() };
        let conv = nv.tag.raw_conv_inv();
        let check = nv.tag.table().and_then(|t| t.check_proc()).filter(|_| nv.shift.borrow().truthy());
        if conv.is_none() && check.is_none() {
            return vals;
        }
        for val in &mut vals {
            // must check value now if it was shifted
            if let Some(check) = &check {
                let err = self.call_check(check, &nv.tag, val).filter(PStr::truthy);
                if err.is_some() || val.is_undef() {
                    let err = err.unwrap_or_else(|| "Error generating raw value".into());
                    self.warn(pcat![err, " for ", nv.tag.name()]);
                    return Vec::new();
                }
            }
            // do inverse raw conversion
            let Some(conv) = &conv else { continue };
            match self.raw_conv_inverse(&nv.tag, conv, val) {
                Ok(v) => *val = v,
                Err(err) => {
                    // an empty warning ("\n") ignores tag with no error
                    if err != "\n" {
                        let err = globals::clean_warning(Some(&err)).unwrap_or_default();
                        self.warn(pcat![err, " in ", nv.tag.name(), " (RawConvInv)"]);
                    }
                    return Vec::new();
                }
            }
        }
        vals
    }

    /// Apply a `RawConvInv`. Any warning is an error.
    fn raw_conv_inverse(&mut self, tag: &TagRef, conv: &Conv, val: &Sv) -> Result<Sv, PStr> {
        let result = match conv {
            Conv::Code(c) => self.call_conv(c, val.clone()),
            Conv::Expr(e) => {
                let mut vars = Vars::new();
                vars.set("val", val.clone());
                vars.set("tagInfo", tag);
                self.eval_expr(e, &mut vars)
            }
            // (Perl evaluates the text of the reference)
            _ => return Ok(val.clone()),
        };
        let val = result?;
        match globals::get_warning().filter(PStr::truthy) {
            Some(warning) => Err(warning),
            None => Ok(val),
        }
    }

    /// `$self->GetNewValue('Name', \$nvHash)` for a tag of the Extra table, such as
    /// "CanonVRD": the raw value to write, and the entry it comes from.
    pub fn get_new_extra(&mut self, name: &str) -> (Option<Sv>, Option<NvRef>) {
        let tag = table("Extra").info(name);
        let nv = tag.and_then(|t| self.get_new_value_hash(&t, None));
        (nv.as_ref().and_then(|nv| self.get_new_value(nv)), nv)
    }

    // ---- comparison with existing values -------------------------------------------------

    /// `$self->IsOverwriting($nvHash, $val)`: 1 if the existing value of a tag should be
    /// replaced (or deleted), 0 if not, and -1 if that depends on the value, which wasn't
    /// given (if there is no old value, then the tag should be written if it is created).
    /// A new value that is a shift is applied to the old value.
    ///
    /// @perl Image::ExifTool::IsOverwriting
    pub fn is_overwriting(&mut self, nv: &NvRef, val: Option<&Sv>) -> i64 {
        // overwrite regardless if no DelValues specified
        let Some(delete) = nv.del_value.borrow().clone() else { return 1 };
        // never overwrite if DelValue list exists but is empty
        let shift = nv.shift.borrow().clone().defined();
        if delete.is_empty() && shift.is_none() {
            return 0;
        }
        // return "don't know" if we don't have a value to test
        let Some(mut val) = val.cloned().and_then(Sv::defined) else { return -1 };
        // apply raw conversion if necessary
        if let Some(conv) = nv.tag.raw_conv() {
            val = match self.raw_conv_old_value(&nv.tag, &conv, val) {
                Some(v) => v,
                None => return -1,
            };
        }
        // do not overwrite if only creating
        if nv.create_only.get() {
            return 0;
        }
        match shift {
            // apply time/number shift if necessary
            Some(shift) => i64::from(self.shift_new_value(nv, &shift.to_pstr(), val)),
            // return 1 if value matches a DelValue
            None => {
                let val = val.to_pstr();
                i64::from(delete.iter().any(|d| d.to_pstr() == val))
            }
        }
    }

    /// Apply the `RawConv` of a tag to an existing value. Problems aren't reported here.
    fn raw_conv_old_value(&mut self, tag: &TagRef, conv: &Conv, val: Sv) -> Option<Sv> {
        let result = match conv {
            Conv::Code(c) => self.call_conv(c, val),
            Conv::Expr(e) => {
                let mut vars = Vars::new();
                vars.set("val", val);
                vars.set("tag", tag.name());
                vars.set("tagInfo", tag);
                vars.set("priority", Sv::Undef);
                vars.set_list("grps", Vec::new());
                self.eval_expr(e, &mut vars)
            }
            _ => Ok(val),
        };
        result.unwrap_or_default().defined()
    }

    /// Set the new value to the old one plus a shift. False if it stays the same, or if the
    /// value can't be shifted.
    fn shift_new_value(&mut self, nv: &NvRef, shift: &PStr, mut val: Sv) -> bool {
        let name = nv.tag.name();
        let mut kind = "Time";
        if !nv.tag.str("Shift").is_some_and(|s| s == "Time") {
            kind = "Number"; // allow any number to be shifted
            if !convert::is_float(&mut val) {
                // do the ValueConv to try to get a number
                val = match self.value_conv_old_value(&nv.tag, val) {
                    Ok(v) => v,
                    Err(warning) => {
                        self.warn(pcat!["ValueConv ", name, ": ", warning]);
                        return false;
                    }
                };
                if val.is_undef() || !convert::is_float(&mut val) {
                    self.warn(format!("Can't shift {name} (not a number)"));
                    return false;
                }
            }
        }
        if let Err(err) = self.apply_shift(kind, shift, &val, nv) {
            if err.truthy() {
                self.warn(pcat![err, " when shifting ", name]);
                return false;
            }
        }
        // ensure that the shifted value is valid and reformat if necessary
        if self.get_new_value(nv).is_none() {
            return false;
        }
        // don't bother overwriting if value is the same
        let new = nv.value.borrow().as_ref().and_then(|v| v.first().cloned());
        new.unwrap_or_default().to_pstr() != val.to_pstr()
    }

    /// Apply the `ValueConv` of a tag to an existing value. Any warning is an error.
    fn value_conv_old_value(&mut self, tag: &TagRef, val: Sv) -> Result<Sv, PStr> {
        let clean = |warning: Option<PStr>| globals::clean_warning(warning.as_deref()).unwrap_or_default();
        let result = match tag.value_conv() {
            Some(Conv::Code(c)) => self.call_conv(&c, val),
            Some(Conv::Expr(e)) => {
                let mut vars = Vars::new();
                vars.set("val", val);
                self.eval_expr(&e, &mut vars)
            }
            _ => return Ok(val),
        };
        let val = result.map_err(|e| clean(Some(e)))?;
        match globals::get_warning().filter(PStr::truthy) {
            Some(warning) => Err(clean(Some(warning))),
            None => Ok(val),
        }
    }
}
