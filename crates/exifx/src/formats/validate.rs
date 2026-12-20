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

/// `FinishValidate($self, $mkTag)`: check for missing tags, and generate the Validate tag if
/// requested.
///
/// @perl Image::ExifTool::Validate::FinishValidate
pub fn finish_validate(et: &mut ExifTool, make_tag: bool) {
    let _ = (et, make_tag); // TODO(port)
}
