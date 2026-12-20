// SPDX-License-Identifier: GPL-3.0-or-later
//! New values for tags: the entries of `$$self{NEW_VALUE}`.

use super::fixup::FixupRef;
use crate::engine::tag::TagRef;
use crate::perl::{PStr, Sv};
use rustc_hash::FxHashSet;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Reference to a new value (`$nvHash`).
pub type NvRef = Rc<NewValue>;

/// New value of a tag for one write group.
#[derive(Clone)]
pub struct NewValue {
    /// `TagInfo`
    pub tag: TagRef,
    /// `WriteGroup`: group where the information is written (correct case).
    pub write_group: RefCell<PStr>,
    /// `WantGroup`: group as it was specified.
    pub want_group: RefCell<Option<PStr>>,
    /// `Value`: raw values to add. `None` if deleting the tag.
    pub value: RefCell<Option<Vec<Sv>>>,
    /// `DelValue`: raw values to delete.
    pub del_value: RefCell<Option<Vec<Sv>>>,
    /// `IsCreating`: 1 to add the tag if it doesn't exist, 2 to create tags but not new
    /// groups.
    pub is_creating: Cell<i64>,
    /// `EditOnly`: never create the tag.
    pub edit_only: Cell<bool>,
    /// `CreateOnly`: never change an existing tag.
    pub create_only: Cell<bool>,
    /// `CreateGroups`: family 0 groups where the tag may be created.
    pub create_groups: RefCell<FxHashSet<PStr>>,
    /// `NoReplace`: created with Replace=0.
    pub no_replace: Cell<bool>,
    /// `AddBefore`: number of list items added by a later call with Replace=0.
    pub add_before: Cell<i64>,
    /// `Shift` and `ShiftOffset`
    pub shift: RefCell<Sv>,
    pub shift_offset: RefCell<Sv>,
    /// `Save`: counter used by `SaveNewValues`.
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
            is_creating: Cell::new(0),
            edit_only: Cell::new(false),
            create_only: Cell::new(false),
            create_groups: RefCell::default(),
            no_replace: Cell::new(false),
            add_before: Cell::new(0),
            shift: RefCell::default(),
            shift_offset: RefCell::default(),
            save: Cell::new(0),
            order: Cell::new(order),
            maker_note_fixup: RefCell::new(None),
            next: RefCell::new(None),
        }
    }

    pub fn write_group(&self) -> PStr {
        self.write_group.borrow().clone()
    }

    /// Is there a value to write (`$$nvHash{Value}`)?
    pub fn has_value(&self) -> bool {
        self.value.borrow().is_some()
    }

    pub fn has_del_value(&self) -> bool {
        self.del_value.borrow().is_some()
    }

    pub fn is_creating(&self) -> bool {
        self.is_creating.get() != 0
    }

    pub fn next(&self) -> Option<NvRef> {
        self.next.borrow().clone()
    }
}

/// This entry and all that follow it.
pub fn chain(first: Option<NvRef>) -> impl Iterator<Item = NvRef> {
    std::iter::successors(first, |n| n.next())
}
