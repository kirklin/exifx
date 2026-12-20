// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding tags by name (from `TagLookup.pm` and `Writer.pl`).

use crate::perl::PStr;

/// `IsWritable($tag)`: can this tag be written? The group name is ignored. `None` if there is
/// no tag with this name.
///
/// @perl Image::ExifTool::IsWritable
pub fn is_writable(tag: &PStr) -> Option<bool> {
    let _ = tag;
    Some(true) // TODO(port)
}
