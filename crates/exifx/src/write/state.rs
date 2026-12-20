// SPDX-License-Identifier: GPL-3.0-or-later
//! Members of the ExifTool object that are used when writing.

use super::fixup::FixupRef;
use super::new_value::NvRef;
use crate::engine::binary::Order;
use crate::engine::FxIndexMap;
use crate::perl::{PStr, Sv};
use rustc_hash::{FxHashMap, FxHashSet};

/// Preview image to be added after the main image (`$$self{PREVIEW_INFO}`).
#[derive(Clone)]
pub struct PreviewInfo {
    pub data: PStr,
    pub fixup: FixupRef,
    pub change_base: bool,
    pub no_base_shift: bool,
    /// The preview wasn't in a trailer.
    pub was_contained: bool,
    pub is_trailer: bool,
    pub extra: Vec<(&'static str, Sv)>,
}

/// Everything used only when writing.
#[derive(Clone, Default)]
pub struct WriteState {
    /// `NEW_VALUE`: new values by [address](crate::engine::addr) of the tag definition.
    pub new_value: FxIndexMap<usize, NvRef>,
    /// `NV_COUNT`: number of entries created.
    pub nv_count: i64,
    /// `SAVE_COUNT`, `SAVE_NEW_VALUE`, `SAVE_DEL_GROUP`: state saved by SaveNewValues.
    pub save_count: i64,
    pub save_new_value: Option<FxIndexMap<usize, NvRef>>,
    pub save_del_group: FxIndexMap<PStr, i64>,
    /// `DEL_GROUP`: groups to delete. Names with a leading "-" are excluded.
    pub del_group: FxIndexMap<PStr, i64>,
    /// `WRITE_PRIORITY`: priority of each (lower case) group for new tags.
    pub write_priority: FxHashMap<PStr, i64>,
    /// `WRITE_GROUPS`: these groups in the order of their priority.
    pub write_groups: Vec<PStr>,
    /// `EDIT_DIRS`, `ADD_DIRS`: parent of each directory to change or create.
    pub edit_dirs: FxIndexMap<PStr, Option<PStr>>,
    pub add_dirs: FxIndexMap<PStr, Option<PStr>>,
    /// `FORCE_WRITE`
    pub force_write: FxHashSet<PStr>,
    /// `WRITTEN`
    pub written: FxHashMap<PStr, i64>,
    /// `CHANGED`: number of tags changed.
    pub changed: i64,
    /// `PREVIEW_INFO`
    pub preview_info: Option<PreviewInfo>,
    /// `DEL_PREVIEW`
    pub del_preview: bool,
    /// `MAKER_NOTE_FIXUP`, `MAKER_NOTE_BYTE_ORDER`
    pub maker_note_fixup: Option<FixupRef>,
    pub maker_note_byte_order: Option<Order>,
    /// `INDENT2`: indentation of messages from SetNewValue.
    pub indent2: String,
}

impl WriteState {
    /// The part of `Init` for these members.
    pub fn init(&mut self) {
        self.written.clear();
        self.force_write.clear();
        self.changed = 0;
    }
}
