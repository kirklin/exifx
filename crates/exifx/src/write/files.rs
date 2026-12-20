// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing files themselves: names, dates and attributes (from `Writer.pl`).

use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

impl ExifTool {
    /// `$self->SetFileModifyDate($file, $originalTime, $tag, $isUnixTime)`: set the date of
    /// a file from the new value of FileModifyDate (or `tag`). Returns 1 if it was changed,
    /// 0 if there was nothing to do, -1 if there was an error.
    ///
    /// @perl Image::ExifTool::SetFileModifyDate
    pub fn set_file_modify_date(
        &mut self,
        file: &PStr,
        original: Option<Sv>,
        tag: Option<&str>,
        is_unix_time: bool,
    ) -> i64 {
        let _ = (file, original, tag, is_unix_time);
        0 // TODO(port)
    }

    /// `$self->SetFileName($file, $newName, $option, $usedFlag)`: rename a file. The new
    /// name is made from the new values of FileName and Directory if it isn't given.
    /// `option` is "HardLink", "SymLink" or "Test". Returns 1 if the name was changed, 0 if
    /// not, -1 if there was an error.
    ///
    /// @perl Image::ExifTool::SetFileName
    pub fn set_file_name(&mut self, file: &PStr, new: Option<&PStr>, option: Option<&str>, used: Option<bool>) -> i64 {
        let _ = (file, new, option, used);
        0 // TODO(port)
    }

    /// `$self->SetSystemTags($file)`: set permissions, owner and macOS attributes.
    ///
    /// @perl Image::ExifTool::SetSystemTags
    pub fn set_system_tags(&mut self, file: &PStr) -> i64 {
        let _ = file;
        0 // TODO(port)
    }

    /// `$self->SetFileTime($file, $atime, $mtime, $ctime, $noWarn)`
    ///
    /// @perl Image::ExifTool::SetFileTime
    pub fn set_file_time(
        &mut self,
        file: &PStr,
        atime: Option<f64>,
        mtime: Option<f64>,
        ctime: Option<f64>,
        no_warn: bool,
    ) -> bool {
        let _ = (file, atime, mtime, ctime, no_warn);
        false // TODO(port)
    }

    /// `$self->GetFileTime($file)`: access, modification and creation times.
    ///
    /// @perl Image::ExifTool::GetFileTime
    pub fn get_file_time(&mut self, file: &PStr) -> Option<(f64, f64, f64)> {
        let _ = file;
        None // TODO(port)
    }

    /// `$self->CopyFileAttrs($src, $dst)`
    ///
    /// @perl Image::ExifTool::CopyFileAttrs
    pub fn copy_file_attrs(&mut self, src: &PStr, dst: &PStr) {
        let _ = (src, dst); // TODO(port)
    }

    /// `$self->Rename($from, $to)`
    ///
    /// @perl Image::ExifTool::Rename
    pub fn rename_file(&mut self, from: &PStr, to: &PStr) -> bool {
        let _ = (from, to);
        false // TODO(port)
    }

    /// `$self->Unlink(@files)`: returns the number of files deleted.
    ///
    /// @perl Image::ExifTool::Unlink
    pub fn unlink(&mut self, files: &[PStr]) -> i64 {
        let _ = files;
        0 // TODO(port)
    }
}

/// `GetNewFileName($file, $newName)`: new path for a file, given a name, directory or both.
///
/// @perl Image::ExifTool::GetNewFileName
pub fn get_new_file_name(file: &PStr, new: &PStr) -> PStr {
    let _ = new;
    file.clone() // TODO(port)
}
