// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of all tags and groups (from `Writer.pl`).

use crate::perl::PStr;

/// `LoadAllTables()`
///
/// @perl Image::ExifTool::LoadAllTables
pub fn load_all_tables() {
    // TODO(port)
}

/// `GetAllTags($group)`: names of all tags, sorted.
///
/// @perl Image::ExifTool::GetAllTags
pub fn get_all_tags(group: Option<&[u8]>) -> Vec<PStr> {
    let _ = group;
    Vec::new() // TODO(port)
}

/// `GetWritableTags($group)`: names of all writable tags, sorted.
///
/// @perl Image::ExifTool::GetWritableTags
pub fn get_writable_tags(group: Option<&[u8]>) -> Vec<PStr> {
    let _ = group;
    Vec::new() // TODO(port)
}

/// `GetAllGroups($family)`: names of all groups in a family, sorted.
///
/// @perl Image::ExifTool::GetAllGroups
pub fn get_all_groups(family: i64) -> Vec<PStr> {
    let _ = family;
    Vec::new() // TODO(port)
}

/// `GetDeleteGroups()`: names of all groups that can be deleted, sorted.
///
/// @perl Image::ExifTool::GetDeleteGroups
pub fn get_delete_groups() -> Vec<PStr> {
    Vec::new() // TODO(port)
}
