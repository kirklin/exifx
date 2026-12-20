// SPDX-License-Identifier: GPL-3.0-or-later
//! Checking and encoding values (`CheckValue`, `WriteValue`...).

use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

/// `WriteValue($val, $format, $count)`: binary data for a value. `None` if the value
/// isn't valid for the format.
///
/// @perl Image::ExifTool::WriteValue
pub fn write_value(val: &Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    let _ = (val, format, count);
    None // TODO(port)
}

/// `CheckValue(\$val, $format, $count)`: error message if a value isn't valid. The
/// value may be changed to make it valid.
///
/// @perl Image::ExifTool::CheckValue
pub fn check_value(val: &mut Sv, format: &str, count: Option<i64>) -> Option<PStr> {
    let _ = (val, format, count);
    None // TODO(port)
}

impl ExifTool {
    /// `CheckBinaryData($self, $tagInfo, $valPtr)`
    ///
    /// @perl Image::ExifTool::CheckBinaryData
    pub fn check_binary_data(&mut self, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
        let _ = (tag, val);
        None // TODO(port)
    }
}

crate::subs! { "Image::ExifTool" =>
    Check CheckBinaryData = |et, tag, val| et.check_binary_data(tag, val);
}
