// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing files themselves: names, dates and attributes (from `Writer.pl`).

use crate::engine::files::Mode;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use std::fs::FileTimes;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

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

    /// `$self->SetFileTime($file, $atime, $mtime, $ctime, $noWarn)`: set the times of a
    /// file, in seconds since 1970. Times that aren't given don't change. The creation time
    /// can only be set on Windows. `no_warn` suppresses the last of the warnings.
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
        let Ok(f) = self.open(file, Mode::Update) else {
            let mut success = false;
            if atime.is_some() || mtime.is_some() {
                let (a, m) = self.get_file_time(file).map_or((None, None), |(a, m, _)| (Some(a), Some(m)));
                if let (Some(a), Some(m)) = (atime.or(a), mtime.or(m)) {
                    success = utime(&self.encode_file_name(file), a, m);
                }
            }
            if !success {
                self.warn("Error updating file time");
            }
            return success;
        };
        if cfg!(windows) {
            let set = f.set_times(file_times(atime, mtime, ctime));
            if let Err(e) = &set {
                self.warn(format!("Win32::API SetFileTime returned {}", e.raw_os_error().unwrap_or_default()));
            }
            return set.is_ok();
        }
        let (Some(a), Some(m)) = (atime, mtime) else {
            return true; // (nothing to do)
        };
        // (this may fail on the first try if futimes is not implemented)
        let success =
            f.set_times(file_times(atime, mtime, None)).is_ok() || utime(&self.encode_file_name(file), a, m);
        if !success && !no_warn {
            self.warn("Error setting file time");
        }
        success
    }

    /// `$self->CopyFileAttrs($src, $dst)`: copy permissions and owner of a file, except
    /// those that are written.
    ///
    /// @perl Image::ExifTool::CopyFileAttrs
    pub fn copy_file_attrs(&mut self, src: &PStr, dst: &PStr) {
        let Ok(meta) = std::fs::metadata(self.encode_file_name(src)) else { return };
        let dst = self.encode_file_name(dst);
        // copy file attributes unless we already set them
        if self.get_new_values("FilePermissions").is_empty() {
            let _ = std::fs::set_permissions(&dst, meta.permissions());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{chown, MetadataExt};
            let mut new = |tag: &str| self.get_new_values(tag).first().map(|v| v.to_int() as u32);
            let (uid, gid) = (new("FileUserID"), new("FileGroupID"));
            if uid.is_none() || gid.is_none() {
                let _ = chown(&dst, uid.or(Some(meta.uid())), gid.or(Some(meta.gid())));
            }
        }
    }

    /// `$self->Rename($from, $to)`: rename a file, replacing an existing file.
    ///
    /// @perl Image::ExifTool::Rename
    pub fn rename_file(&mut self, from: &PStr, to: &PStr) -> bool {
        let (from, to) = (self.encode_file_name(from), self.encode_file_name(to));
        for _ in 0..50 {
            if std::fs::rename(&from, &to).is_ok() {
                return true;
            }
            if !cfg!(windows) {
                break;
            }
            // keep trying for up to 0.5 seconds
            // (patch for Windows denial-of-service susceptibility)
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    /// `$self->Unlink(@files)`: returns the number of files deleted.
    ///
    /// @perl Image::ExifTool::Unlink
    pub fn unlink(&mut self, files: &[PStr]) -> i64 {
        files.iter().filter(|f| std::fs::remove_file(self.encode_file_name(f)).is_ok()).count() as i64
    }

    /// `$self->IsSameFile($file, $file2)`: are these names for the same file? They can be
    /// if only the case is different.
    ///
    /// @perl Image::ExifTool::IsSameFile
    pub fn is_same_file(&mut self, file: &PStr, file2: &PStr) -> bool {
        if !file.eq_ignore_ascii_case(file2) {
            return false; // (only looking for differences in case)
        }
        let suffix = format!("_ExifTool_tmp_{}", std::process::id());
        let tmp = |f: &PStr| PStr::from([&f[..], suffix.as_bytes()].concat());
        let (tmp1, tmp2) = (tmp(file), tmp(file2));
        if self.open(&tmp1, Mode::Write).is_err() {
            return false;
        }
        let same = self.exists(&tmp2, false);
        self.unlink(&[tmp1]);
        same
    }
}

/// Times to be set for a file, given in seconds since 1970.
fn file_times(atime: Option<f64>, mtime: Option<f64>, ctime: Option<f64>) -> FileTimes {
    let time = |t: f64| {
        // (only Windows has fractions of a second here)
        let t = if cfg!(windows) { t } else { t.trunc() };
        let d = Duration::try_from_secs_f64(t.abs()).unwrap_or_default();
        if t < 0.0 { UNIX_EPOCH.checked_sub(d) } else { UNIX_EPOCH.checked_add(d) }.unwrap_or(UNIX_EPOCH)
    };
    let mut times = FileTimes::new();
    if let Some(t) = atime {
        times = times.set_accessed(time(t));
    }
    if let Some(t) = mtime {
        times = times.set_modified(time(t));
    }
    #[cfg(windows)]
    if let Some(t) = ctime {
        times = std::os::windows::fs::FileTimesExt::set_created(times, time(t));
    }
    let _ = ctime;
    times
}

/// `utime($atime, $mtime, $file)`: set the times of a file that can't be opened.
#[cfg(unix)]
fn utime(file: &Path, atime: f64, mtime: f64) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(file.as_os_str().as_bytes()) else { return false };
    let times = [atime, mtime].map(|t| libc::timeval { tv_sec: t as libc::time_t, tv_usec: 0 });
    // SAFETY: the name is a valid C string, and there are two times
    unsafe { libc::utimes(name.as_ptr(), times.as_ptr()) == 0 }
}

#[cfg(not(unix))]
fn utime(file: &Path, atime: f64, mtime: f64) -> bool {
    let times = file_times(Some(atime), Some(mtime), None);
    std::fs::File::options().write(true).open(file).and_then(|f| f.set_times(times)).is_ok()
}

/// `GetNewFileName($file, $newName)`: new path for a file. `new` may be a name, a
/// directory with a trailing slash, or both.
///
/// @perl Image::ExifTool::GetNewFileName
pub fn get_new_file_name(file: &PStr, new: &PStr) -> PStr {
    let (dir, name) = file.split_at(file.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1));
    if new.ends_with(b"/") {
        [&new[..], name].concat().into() // change dir only
    } else if !new.contains(&b'/') {
        [dir, &new[..]].concat().into() // change name only if newname doesn't specify dir
    } else {
        new.clone() // else change dir and name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::files::path_bytes;

    #[test]
    fn new_names() {
        for (file, new, want) in [
            ("a/b.jpg", "c.jpg", "a/c.jpg"),
            ("a/b.jpg", "d/", "d/b.jpg"),
            ("a/b.jpg", "d/e.jpg", "d/e.jpg"),
            ("b.jpg", "c.jpg", "c.jpg"),
            ("b.jpg", "/x/y/", "/x/y/b.jpg"),
        ] {
            assert_eq!(get_new_file_name(&file.into(), &new.into()), want);
        }
    }

    #[test]
    fn times_and_names() {
        let mut et = ExifTool::new();
        let tmp = std::env::temp_dir().join(format!("exifx_write_files_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let name = |n: &str| path_bytes(&tmp.join(n));
        let (a, b) = (name("a"), name("b"));
        std::fs::write(tmp.join("a"), "text").unwrap();
        assert!(et.set_file_time(&a, Some(1e9), Some(1.1e9 + 0.5), None, false));
        let times = et.get_file_time(&a).unwrap();
        if cfg!(not(windows)) {
            assert_eq!((times.0, times.1), (1e9, 1.1e9));
        }
        // nothing changes unless both are given
        assert!(et.set_file_time(&a, None, Some(5.0), None, false));
        assert_eq!(et.get_file_time(&a).unwrap().1, times.1);
        // (directories can't be opened for writing)
        assert!(et.set_file_time(&path_bytes(&tmp), None, Some(1.2e9), None, false));
        assert_eq!(et.get_file_time(&path_bytes(&tmp)).unwrap().1, 1.2e9);
        assert!(!et.set_file_time(&b, Some(1e9), Some(1e9), None, false));
        assert!(et.rename_file(&a, &b) && !et.exists(&a, false) && et.exists(&b, false));
        assert!(!et.rename_file(&a, &b));
        assert!(!et.is_same_file(&a, &b) && et.is_same_file(&b, &b));
        assert_eq!(et.unlink(&[a, b]), 1);
        std::fs::remove_dir(&tmp).unwrap();
    }
}
