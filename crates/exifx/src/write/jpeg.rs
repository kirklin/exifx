// SPDX-License-Identifier: GPL-3.0-or-later
// (being ported by "writer")
//! Writing JPEG files (`WriteJPEG` in `Writer.pl`).

use crate::engine::dirinfo::DirInfo;
use crate::engine::ExifTool;

impl ExifTool {
    /// `$self->WriteJPEG($dirInfo)`: rewrite a JPEG file, or create an EXV file. Returns 1 if it
    /// was written, 0 if this isn't a valid JPEG file, and -1 if there was a write error.
    ///
    /// @perl Image::ExifTool::WriteJPEG
    pub fn write_jpeg(&mut self, dir: &mut DirInfo) -> i64 {
        let _ = dir;
        0 // TODO(port)
    }
}
