// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PLIST.pm`.

use super::xmp::Attrs;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::PStr;

crate::subs! { "Image::ExifTool::PLIST" =>
}

/// `FoundTag($et, $tagTablePtr, $props, $val)`: called by the XML parser for each value.
/// Returns 1 if this was a valid tag.
///
/// @perl Image::ExifTool::PLIST::FoundTag
pub fn found_tag(et: &mut ExifTool, table: Table, props: &[PStr], val: &PStr, attrs: Option<&Attrs>) -> i64 {
    let _ = (et, table, props, val, attrs);
    0 // TODO(port)
}
