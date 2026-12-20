// SPDX-License-Identifier: GPL-3.0-or-later
//! Shortcut tags (`Shortcuts.pm`): names that stand for a list of tags.

use crate::perl::PStr;

/// `GetShortcuts()`: names of all shortcuts, sorted.
///
/// @perl Image::ExifTool::GetShortcuts
pub fn names() -> Vec<PStr> {
    Vec::new() // TODO(port)
}

/// `ExpandShortcuts($tags, $removeSuffix)`: replace shortcuts by their tags. Also
/// removes trailing "#" characters if requested.
///
/// @perl Image::ExifTool::ExpandShortcuts
pub fn expand(tags: &mut Vec<PStr>, remove_suffix: bool) {
    let _ = (tags, remove_suffix); // TODO(port)
}

/// Define shortcuts from a configuration file
/// (`%Image::ExifTool::UserDefined::Shortcuts`).
pub fn load_user_defined() {
    // TODO(port)
}
