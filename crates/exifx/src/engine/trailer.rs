// SPDX-License-Identifier: GPL-3.0-or-later
//! Trailers: information added after the end of a file.

use super::dirinfo::DirInfo;
use super::raf::Raf;
use super::ExifTool;

impl ExifTool {
    /// `$self->IdentifyTrailer($raf, $offset)`: identify the trailer that ends at a
    /// distance from the end of the file.
    ///
    /// @perl Image::ExifTool::IdentifyTrailer
    pub fn identify_trailer(&mut self, raf: &Raf, offset: i64) -> Option<DirInfo> {
        let _ = (raf, offset);
        None // TODO(port)
    }

    /// `$self->ProcessTrailers($dirInfo)`: read or rewrite trailers. Returns 0 if the
    /// offsets in a trailer must be changed.
    ///
    /// @perl Image::ExifTool::ProcessTrailers
    pub fn process_trailers(&mut self, dir: &mut DirInfo) -> i64 {
        let _ = dir;
        1 // TODO(port)
    }
}
