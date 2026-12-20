// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "small")
//! Port of `Validate.pm`.

crate::subs! { "Image::ExifTool::Validate" =>
}

use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

/// Add the Validate tag to the Extra table.
pub fn on_load() {
    // TODO(port)
}

/// `ValidateRaw($self, $tag, $val)`
///
/// @perl Image::ExifTool::Validate::ValidateRaw
pub fn validate_raw(et: &mut ExifTool, tag: &PStr, val: &Sv) {
    let _ = (et, tag, val); // TODO(port)
}
