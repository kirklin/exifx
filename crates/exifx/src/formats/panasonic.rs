// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "makernotes")
//! Port of `Panasonic.pm`.

use crate::engine::ExifTool;
use crate::perl::PStr;

pub fn process_leica_trailer(et: &mut ExifTool, new_pos: Option<i64>) -> Option<PStr> {
    let _ = (et, new_pos); // TODO(port)
    None
}

crate::subs! { "Image::ExifTool::Panasonic" =>
}
