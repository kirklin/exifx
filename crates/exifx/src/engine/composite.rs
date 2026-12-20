// SPDX-License-Identifier: GPL-3.0-or-later
//! Composite tags: values calculated from other tags.

use super::tag::TagRef;
use super::ExifTool;

/// `GetCompositeTagInfo($name)`: definition of a Composite tag.
///
/// @perl Image::ExifTool::GetCompositeTagInfo
pub fn get_composite_tag_info(name: &str) -> Option<TagRef> {
    let _ = name;
    None // TODO(port)
}

impl ExifTool {
    /// `$self->BuildCompositeTags($altOnly)`: calculate Composite tags. With
    /// `alt_only`, only those which require tags from alternate files.
    ///
    /// @perl Image::ExifTool::BuildCompositeTags
    pub fn build_composite_tags(&mut self, alt_only: bool) {
        let _ = alt_only; // TODO(port)
    }
}
