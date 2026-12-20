// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `HTML.pm`.

crate::subs! { "Image::ExifTool::HTML" =>
}

use crate::perl::PStr;

/// `EscapeHTML($str)`
///
/// @perl Image::ExifTool::HTML::EscapeHTML
pub fn escape_html(s: &PStr) -> PStr {
    s.clone() // TODO(port)
}
