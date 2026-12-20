// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MacOS.pm`.

crate::subs! { "Image::ExifTool::MacOS" =>
}

use crate::engine::ExifTool;
use crate::perl::PStr;

/// `GetFileCreateDate($et, $file)`
///
/// @perl Image::ExifTool::MacOS::GetFileCreateDate
pub fn get_file_create_date(et: &mut ExifTool, file: &PStr) {
    let _ = (et, file); // TODO(port)
}

/// `ExtractMDItemTags($et, $file)`
///
/// @perl Image::ExifTool::MacOS::ExtractMDItemTags
pub fn extract_md_item_tags(et: &mut ExifTool, file: &PStr) {
    let _ = (et, file); // TODO(port)
}

/// `ExtractXAttrTags($et, $file)`
///
/// @perl Image::ExifTool::MacOS::ExtractXAttrTags
pub fn extract_x_attr_tags(et: &mut ExifTool, file: &PStr) {
    let _ = (et, file); // TODO(port)
}
