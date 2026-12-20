// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteXMP.pl`.

use crate::engine::ExifTool;
use crate::formats::xmp::Attrs;
use crate::perl::PStr;

crate::subs! { "Image::ExifTool::XMP" =>
}

/// `CaptureXMP($et, $propList, $val, $attrs)`: called by the XML parser for each property while
/// XMP is read in order to change it.
///
/// @perl Image::ExifTool::XMP::CaptureXMP
pub fn capture_xmp(et: &mut ExifTool, props: &mut Vec<PStr>, val: &PStr, attrs: Attrs) {
    let _ = (et, props, val, attrs); // TODO(port)
}
