// SPDX-License-Identifier: GPL-3.0-or-later
//! Members of the ExifTool object that are used when writing.

use super::fixup::{Fixup, FixupRef};
use super::new_value::NvRef;
use crate::engine::binary::Order;
use crate::engine::tag::TagRef;
use crate::engine::value::ValueType;
use crate::engine::FxIndexMap;
use crate::perl::PStr;
use rustc_hash::{FxHashMap, FxHashSet};

/// Preview image that is added when it is known where it fits: into the EXIF segment, or
/// after the main image (`$$self{PREVIEW_INFO}`).
#[derive(Clone)]
pub struct PreviewInfo {
    /// `Data`: the image, or [`LOAD_PREVIEW`].
    pub data: PStr,
    /// `Fixup`: the pointers to the image, with the marker "PreviewImage".
    pub fixup: FixupRef,
    /// `BaseShift`: added to the position of the image.
    pub base_shift: i64,
    /// `Relative`: the pointers are relative to the maker notes.
    pub relative: bool,
    /// `ChangeBase`: only the pointer to the preview is relative (Leica S2).
    pub change_base: bool,
    /// `NoBaseShift`: ignore the `BaseShift` of the maker notes.
    pub no_base_shift: bool,
    /// `WasContained`: the original preview wasn't in a trailer.
    pub was_contained: bool,
    /// `IsTrailer`: the image must be stored in a trailer.
    pub is_trailer: bool,
    /// `IsShort`: the pointers have only 16 bits.
    pub is_short: bool,
    /// `Absolute`: the pointers are positions in the file.
    pub absolute: bool,
    /// `Junk`: data that precedes the image.
    pub junk: Option<PStr>,
}

/// Stands for a preview image that must be copied from the original file.
pub const LOAD_PREVIEW: &[u8] = b"LOAD_PREVIEW";

impl PreviewInfo {
    pub fn new(data: impl Into<PStr>) -> PreviewInfo {
        PreviewInfo {
            data: data.into(),
            fixup: Fixup::new(),
            base_shift: 0,
            relative: false,
            change_base: false,
            no_base_shift: false,
            was_contained: false,
            is_trailer: false,
            is_short: false,
            absolute: false,
            junk: None,
        }
    }
}

/// Leica maker notes in a trailer of a JPEG file (`$$self{LeicaTrailer}`). This is used for
/// reading as well.
#[derive(Clone)]
pub struct LeicaTrailer {
    /// `TagInfo`: definition of the maker notes.
    pub tag_info: Option<TagRef>,
    /// `Offset`, `Size`: position in the file and size according to the directory entry.
    pub offset: i64,
    pub size: i64,
    /// `TrailPos`, `TrailLen`: position and size of the trailer.
    pub trail_pos: Option<i64>,
    pub trail_len: Option<i64>,
    /// `Fixup`: the pointers to the maker notes, with the marker "LeicaTrailer".
    pub fixup: FixupRef,
}

/// Sony HiddenData at the end of a file (`$$self{HiddenData}`).
#[derive(Clone)]
pub struct HiddenData {
    pub offset: i64,
    pub size: i64,
    pub base: i64,
    /// The pointers to the data, with the marker "HiddenData".
    pub fixup: FixupRef,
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
    /// `Recreated`: paths of deleted directories that were written again.
    pub recreated: FxHashSet<PStr>,
    /// `CHANGED`: number of tags changed.
    pub changed: i64,
    /// `CHECK_WARN`: warning of a `CHECK_PROC` about a value that it accepted
    pub check_warn: Option<PStr>,
    /// `PREVIEW_INFO`
    pub preview_info: Option<PreviewInfo>,
    /// `DEL_PREVIEW`: don't copy the preview image that follows the main image.
    pub del_preview: bool,
    /// `LeicaTrailer`
    pub leica_trailer: Option<LeicaTrailer>,
    /// `HiddenData`
    pub hidden_data: Option<HiddenData>,
    /// `MAKER_NOTE_FIXUP`, `MAKER_NOTE_BYTE_ORDER`
    pub maker_note_fixup: Option<FixupRef>,
    pub maker_note_byte_order: Option<Order>,
    /// `INDENT2`: indentation of messages from SetNewValue.
    pub indent2: String,
    /// `ConvType`: form of the values given to the last call of SetNewValue.
    pub conv_type: Option<ValueType>,
    /// The last argument of a `CHECK_PROC` (`$convType`): form in which the value was given.
    /// This is set only while a new value is converted.
    pub check_type: Option<ValueType>,
}

impl WriteState {
    /// The part of `Init` for these members.
    pub fn init(&mut self) {
        self.written.clear();
        self.recreated.clear();
        self.force_write.clear();
        self.changed = 0;
        self.leica_trailer = None;
        self.hidden_data = None;
    }

    /// `$$self{DEL_GROUP}{$group}`: is this group deleted?
    pub fn deletes(&self, group: impl AsRef<[u8]>) -> bool {
        self.del_group.get(group.as_ref()).is_some_and(|n| *n != 0)
    }

    /// `$$self{EDIT_DIRS}{$dirName}`: does this directory change? This is only true if it is inside
    /// of another one in the map of this type of file.
    pub fn edits_dir(&self, name: impl AsRef<[u8]>) -> bool {
        self.edit_dirs.get(name.as_ref()).is_some_and(|parent| parent.as_ref().is_some_and(PStr::truthy))
    }

    /// `exists $$self{EDIT_DIRS}{$dirName}`: does this directory change, wherever it is?
    pub fn edits_any_dir(&self, name: impl AsRef<[u8]>) -> bool {
        self.edit_dirs.contains_key(name.as_ref())
    }

    /// `$$self{ADD_DIRS}{$dirName}`: is this directory created if it doesn't exist?
    pub fn adds_dir(&self, name: impl AsRef<[u8]>) -> bool {
        self.add_dirs.get(name.as_ref()).is_some_and(|parent| parent.as_ref().is_some_and(PStr::truthy))
    }
}
