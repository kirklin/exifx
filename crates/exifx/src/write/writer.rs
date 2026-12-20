// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Writer.pl`: setting new values and rewriting files.

use crate::engine::ExifTool;

impl ExifTool {
    /// `$self->SetNewGroups(@groups)`: set the priority of groups for new tags. The
    /// default is used if none are given.
    ///
    /// @perl Image::ExifTool::SetNewGroups
    pub fn set_new_groups(&mut self, groups: &[&str]) {
        let _ = groups; // TODO(port)
    }
}

crate::subs! { "Image::ExifTool" =>
}
