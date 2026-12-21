// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing files themselves: names, dates and attributes (from `Writer.pl`).

use super::new_value::NvRef;
use crate::engine::files::{self, split_file_name, standard_output, Mode, Target};
use crate::engine::table::{require, table};
use crate::engine::ExifTool;
use crate::formats::mac_os;
use crate::perl::symtab::{is_mac, is_windows};
use crate::perl::{time, PStr, Sv};
use crate::{pcat, pdata, rx};
use std::fs::{File, FileTimes};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

impl ExifTool {
    /// `$self->GetNewValue($tag, \$nvHash)` for a tag that describes the file itself, like
    /// FileName or MDItemUserTags: its new value, and what else is known about it.
    pub(crate) fn new_file_value(&mut self, tag: &str) -> (Option<Sv>, Option<NvRef>) {
        if self.w.new_value.is_empty() {
            return (None, None);
        }
        let info = table("Extra").info(tag).filter(|t| t.is_writable()).or_else(|| {
            let attr = pdata!("MacOS.pm/delXAttr").lookup(tag);
            match attr {
                Some(id) => table("MacOS::XAttr").info(id.to_pstr()),
                None => table("MacOS::MDItem").info(tag),
            }
        });
        let nv = info.and_then(|t| self.get_new_value_hash(&t, None));
        (nv.as_ref().and_then(|nv| self.get_new_value(nv)), nv)
    }

    /// `$self->SetFileModifyDate($file, $originalTime, $tag, $isUnixTime)`: set the date of
    /// a file from the new value of FileModifyDate (or `tag`). `original` is the date that is
    /// shifted, in seconds since 1970 if `is_unix_time` is set and otherwise as the age in
    /// days; by default it is the date of the file. Returns 1 if the date was changed, 0 if
    /// there was nothing to do, -1 if there was an error.
    ///
    /// @perl Image::ExifTool::SetFileModifyDate
    pub fn set_file_modify_date<'a>(
        &mut self,
        file: impl Into<Target<'a>>,
        original: Option<Sv>,
        tag: Option<&str>,
        is_unix_time: bool,
    ) -> i64 {
        let file = file.into();
        let tag = tag.unwrap_or("FileModifyDate");
        let is_create_date = tag == "FileCreateDate";
        let (Some(mut val), Some(nv)) = self.new_file_value(tag) else { return 0 };
        let overwriting = self.is_overwriting(&nv, None);
        // can currently only set creation date on Windows systems
        // (and Mac now too, but that is handled with the MacOS tags)
        if overwriting == 0 || is_create_date && !is_windows() {
            return 0;
        }
        if overwriting < 0 {
            // are we shifting time?
            let original = match original.filter(Sv::is_defined) {
                Some(t) if is_unix_time => t,
                Some(age) => (time::now() - age.to_num() * 86400.0 + 0.5).trunc().into(),
                // use original time of this file if not specified
                None => match self.get_file_time(file.clone()) {
                    Some((_, _, ctime)) if is_create_date => ctime.into(),
                    Some((_, mtime, _)) => mtime.into(),
                    None => return 0,
                },
            };
            if self.is_overwriting(&nv, Some(&original)) == 0 {
                return 0;
            }
            // get shifted value
            val = nv.value.borrow().as_ref().and_then(|v| v.first().cloned()).unwrap_or_default();
        }
        let new = Some(val.to_num());
        let (time, ctime) = if is_create_date { (None, new) } else { (new, None) };
        if !self.set_file_time(file, time, time, ctime, true) {
            self.warn(format!("Error setting {tag}"));
            return -1;
        }
        self.w.changed += 1;
        self.w.written.insert(tag.into(), val.to_int()); // remember that we wrote this tag
        self.verbose_value(format!("+ {tag}"), &val, "");
        1
    }

    /// `$self->SetFileName($file, $newName, $option, $usedFlag)`: rename a file. The new
    /// name is made from the new values of FileName and Directory if it isn't given. An
    /// existing file isn't replaced, and directories are created as necessary.
    ///
    /// `option` is "HardLink" or "SymLink" to create a link instead of renaming, or "Test"
    /// to only print the new name; then `used` is false if a file with the new name will no
    /// longer exist. Returns 1 if the name was changed, 0 if not, -1 if there was an error.
    ///
    /// @perl Image::ExifTool::SetFileName
    pub fn set_file_name(&mut self, file: &PStr, new: Option<&PStr>, option: Option<&str>, used: Option<bool>) -> i64 {
        let option = option.unwrap_or("");
        let is_link = option.ends_with("Link");
        let Some(mut new) = new.cloned().or_else(|| self.new_name(file, option)) else {
            return 0; // nothing to do
        };
        if is_windows() {
            if !self.check_windows_name(&new) {
                return -1;
            }
        } else if new.contains(&0) {
            // make sure name doesn't contain nulls
            new = new.iter().copied().filter(|&b| b != 0).collect::<Vec<u8>>().into();
        }
        // protect against empty file name
        if new.is_empty() {
            self.warn("New file name is empty");
            return -1;
        }
        // don't replace existing file
        if self.exists(&new, true) && used != Some(false) {
            if *file == new && !is_link {
                self.warn("File name is unchanged");
                return 0;
            }
            // allow for case-insensitive filesystem
            if is_link || !self.is_same_file(file, &new) {
                self.warn([b"File '", &new[..], b"' already exists"].concat());
                return -1;
            }
        }
        if option == "Test" {
            self.options.text_out.write(pcat!["'", file, "' --> '", new, "'\n"]);
            return 1;
        }
        // create directory for new file if necessary
        match self.create_directory(&new) {
            Ok(false) => {}
            Ok(true) => self.vprint(0, [b"Created directory for '", &new[..], b"'\n"].concat()),
            Err(e) => {
                if !e.starts_with(b"Error creating") {
                    self.warn(e);
                }
                self.warn([b"Error creating directory for '", &new[..], b"'"].concat());
                return -1;
            }
        }
        let tag = match option {
            "HardLink" | "Link" => {
                if !hard_link(file, &new) {
                    self.warn([b"Error creating hard link '", &new[..], b"'"].concat());
                    return -1;
                }
                "+ HardLink"
            }
            "SymLink" if is_windows() => {
                self.warn("SymLink not supported in Windows");
                return -1;
            }
            "SymLink" => {
                new = new.strip_prefix(b"./").map_or(new.clone(), PStr::from); // remove leading "./"
                if let Err(e) = sym_link(file, &new) {
                    self.warn(e);
                    return -1;
                }
                "+ SymLink"
            }
            _ => {
                if !self.rename_file(file, &new) && !self.move_file(file, &new) {
                    return -1;
                }
                self.set("NewName", &new); // remember new file name
                "+ FileName"
            }
        };
        self.w.changed += 1;
        self.verbose_value(tag, &new.into(), "");
        1
    }

    /// New name of a file from the new values of its tags.
    fn new_name(&mut self, file: &PStr, option: &str) -> Option<PStr> {
        let tag = match option {
            "" => {
                let mut value = |tag: &str| {
                    let (val, nv) = self.new_file_value(tag);
                    let is_new = val.is_some() && self.is_overwriting(&nv?, Some(&file.into())) != 0;
                    val.filter(|_| is_new).map(|v| v.to_pstr())
                };
                let (name, dir) = (value("FileName"), value("Directory"));
                let new = name.map(|n| get_new_file_name(file, &n));
                return match dir {
                    Some(d) => Some(get_new_file_name(new.as_ref().unwrap_or(file), &d)),
                    None => new,
                };
            }
            "HardLink" | "Link" => "HardLink",
            "SymLink" => "SymLink",
            "Test" => "TestName",
            _ => return None,
        };
        self.new_file_value(tag).0.map(|v| v.to_pstr())
    }

    /// Validate a new file name in Windows. Returns false if it isn't allowed.
    fn check_windows_name(&mut self, name: &PStr) -> bool {
        let found = |re: &crate::perl::Regex| re.is_match(name);
        let bad = if found(rx!(r#"[\0-\x1f<>"|*]"#)) {
            Some("contains reserved characters")
        } else if name.contains(&b':') && !found(rx!(r"^[A-Z]:[^:]*$"; "i")) {
            Some("contains ':'")
        } else if name.contains(&b'?') && !found(rx!(r"^[\\/]{2}\?[\\/][^?]*$")) {
            Some("contains '?'")
        } else if found(rx!(r"(^|[\\/])(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.[^.]*)?$"; "i")) {
            Some("reserved device name")
        } else {
            None
        };
        if let Some(bad) = bad {
            self.warn(format!("New file name not allowed in Windows ({bad})"));
            return false;
        }
        let mut allow = |problem: String| {
            !self.warn_minor(format!("New file name not recommended for Windows ({problem})"), 2)
        };
        if let Some(c) = rx!(r"([. ])$").captures(name) {
            if !allow(format!("ends with '{}'", c.text(1))) {
                return false;
            }
        }
        name.len() <= 259 || name.contains(&b'?') || allow("exceeds 260 chars".into())
    }

    /// Move a file that can't be renamed: copy it, and remove the original.
    fn move_file(&mut self, file: &PStr, new: &PStr) -> bool {
        let message = |s: &str, name: &PStr| [s.as_bytes(), b" '", name, b"'"].concat();
        let Ok(mut input) = self.open(file, Mode::Read) else {
            self.error(message("Error opening", file));
            return false;
        };
        let Ok(mut output) = self.open(new, Mode::Write) else {
            self.error(message("Error creating", new));
            return false;
        };
        let result = match std::io::copy(&mut input, &mut output) {
            // (there is nothing to read in a directory)
            Err(e) if e.kind() == std::io::ErrorKind::IsADirectory => Ok(0),
            result => result,
        };
        drop((input, output));
        if result.is_err() {
            self.unlink(std::slice::from_ref(new)); // erase bad output file
            self.error(message("Error writing", new));
            return false;
        }
        // preserve modification time
        if let Some((atime, mtime, ctime)) = self.get_file_time(file) {
            self.set_file_time(new, Some(atime), Some(mtime), Some(ctime), false);
        }
        // remove the original file
        if self.unlink(std::slice::from_ref(file)) == 0 {
            self.warn("Error removing old file");
        }
        true
    }

    /// `$self->SetSystemTags($file)`: set permissions, owner and macOS attributes of a file.
    /// Returns 1 if something was set, 0 if there was nothing to do, -1 if there was an error.
    ///
    /// @perl Image::ExifTool::SetSystemTags
    pub fn set_system_tags<'a>(&mut self, file: impl Into<Target<'a>>) -> i64 {
        let file = file.into();
        let mut result = 0;
        if let Some(perm) = self.new_file_value("FilePermissions").0 {
            let mode = perm.to_int() as u32 & 0o7777;
            let is_set = match &file {
                Target::Name(name) => set_permissions(&self.encode_file_name(name), mode),
                Target::Open(file) => set_permissions_of(file, mode),
            };
            if is_set {
                self.verbose_value("+ FilePermissions", &perm, "");
                result = 1;
            } else {
                self.warn("Error setting FilePermissions");
                result = -1;
            }
        }
        let uid = self.new_file_value("FileUserID").0;
        let gid = self.new_file_value("FileGroupID").0;
        if uid.is_some() || gid.is_some() {
            let id = |v: &Option<Sv>| v.as_ref().map(|v| v.to_int()).filter(|&n| n >= 0);
            let is_set = match &file {
                Target::Name(name) => set_owner(&self.encode_file_name(name), id(&uid), id(&gid)),
                Target::Open(file) => set_owner_of(file, id(&uid), id(&gid)),
            };
            if is_set {
                for (tag, val) in [("+ FileUserID", uid), ("+ FileGroupID", gid)] {
                    if let Some(val) = val.filter(|v| v.to_num() >= 0.0) {
                        self.verbose_value(tag, &val, "");
                    }
                }
                result = 1;
            } else {
                self.warn("Error setting FileGroup/UserID");
                if result == 0 {
                    result = -1;
                }
            }
        }
        let is_new = |et: &mut ExifTool, tag: &str| et.new_file_value(tag).1.is_some();
        let tags = mac_os::writable_tags();
        // (looking up the tags loads their module)
        require("Image::ExifTool::MacOS");
        if let Some(first) = tags.iter().position(|t| is_new(self, t)) {
            if is_mac() {
                match &file {
                    Target::Name(name) => {
                        let res = mac_os::set_mac_os_tags(self, name, &tags);
                        if res == 1 || result == 0 {
                            result = res;
                        }
                    }
                    Target::Open(_) => _ = self.warn("Setting MDItem tags requires a file name"),
                }
            } else if tags[first..].iter().any(|t| *t != "FileCreateDate" && is_new(self, t)) {
                self.warn("Can only set MDItem tags on MacOS");
            }
        }
        // delete Windows Zone.Identifier if specified
        if let (val, Some(_)) = self.new_file_value("ZoneIdentifier") {
            let res = self.delete_zone_identifier(file, val.is_some());
            if res == 1 || result == 0 {
                result = res;
            }
        }
        result
    }

    /// The part of `SetSystemTags` that deletes the stream with the origin of a file.
    fn delete_zone_identifier(&mut self, file: Target, has_value: bool) -> i64 {
        if !is_windows() {
            self.warn("ZoneIdentifer is a Windows-only tag");
            return -1;
        }
        let Target::Name(file) = file else {
            self.warn("Writing ZoneIdentifer requires a file name");
            return -1;
        };
        if has_value {
            self.warn("ZoneIndentifier may only be deleted");
            return -1;
        }
        let stream = self.encode_file_name(&[&file[..], b":Zone.Identifier"].concat().into());
        let Ok(meta) = std::fs::metadata(&stream) else {
            return 0; // file doesn't exist, nothing to do
        };
        if meta.permissions().readonly() {
            self.warn("Zone.Identifier stream is read-only");
            return -1;
        }
        if std::fs::remove_file(&stream).is_err() {
            self.warn("Error deleting Zone.Identifier stream");
            return -1;
        }
        self.vprint(0, "  Deleting Zone.Identifier stream\n");
        1
    }

    /// `$self->SetFileTime($file, $atime, $mtime, $ctime, $noWarn)`: set the times of a
    /// file, in seconds since 1970. Times that aren't given don't change. The creation time
    /// can only be set on Windows. `no_warn` suppresses the last of the warnings.
    ///
    /// @perl Image::ExifTool::SetFileTime
    pub fn set_file_time<'a>(
        &mut self,
        file: impl Into<Target<'a>>,
        atime: Option<f64>,
        mtime: Option<f64>,
        ctime: Option<f64>,
        no_warn: bool,
    ) -> bool {
        let opened;
        let (f, name) = match file.into() {
            Target::Open(f) => (f, None),
            Target::Name(name) => match self.open(&name, Mode::Update) {
                Ok(f) => {
                    opened = f;
                    (&opened, Some(name))
                }
                Err(_) => return self.set_time_by_name(&name, atime, mtime),
            },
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
        let success = futimes(f, a, m)
            || name.is_some_and(|name| utime(&self.encode_file_name(&name), a, m));
        if !success && !no_warn {
            self.warn("Error setting file time");
        }
        success
    }

    /// The part of `SetFileTime` for a file that can't be opened, such as a directory.
    fn set_time_by_name(&mut self, file: &PStr, atime: Option<f64>, mtime: Option<f64>) -> bool {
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
        success
    }

    /// Set the times of the file that the standard output is redirected to. This fails with a
    /// warning if it isn't a file.
    ///
    /// @perl Image::ExifTool::SetFileTime
    pub fn set_stdout_time(&mut self, atime: Option<f64>, mtime: Option<f64>, ctime: Option<f64>) -> bool {
        match standard_output() {
            Ok(f) => self.set_file_time(&f, atime, mtime, ctime, false),
            Err(_) => self.warn("Error setting file time"),
        }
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
            #[cfg(unix)]
            let mode = std::os::unix::fs::MetadataExt::mode(&meta);
            // (only this one of the attributes of Windows is a part of the mode)
            #[cfg(not(unix))]
            let mode = if meta.permissions().readonly() { 0o444 } else { 0o666 };
            set_permissions(&dst, mode);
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
            if files::rename(&from, &to).is_ok() {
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
        files.iter().filter(|f| files::remove(&self.encode_file_name(f)).is_ok()).count() as i64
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

/// `chmod($mode, $file)`
#[cfg(unix)]
fn set_permissions(file: &Path, mode: u32) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).is_ok()
}

/// `chmod($mode, $fh)`
#[cfg(unix)]
fn set_permissions_of(file: &File, mode: u32) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(std::fs::Permissions::from_mode(mode)).is_ok()
}

#[cfg(not(unix))]
fn set_permissions_of(_: &File, _: u32) -> bool {
    false // (Perl has no fchmod there)
}

#[cfg(not(unix))]
fn set_permissions(file: &Path, mode: u32) -> bool {
    let Ok(meta) = std::fs::metadata(file) else { return false };
    let mut perm = meta.permissions();
    perm.set_readonly(mode & 0o200 == 0);
    std::fs::set_permissions(file, perm).is_ok()
}

/// `chown($uid, $gid, $file)`
#[cfg(unix)]
fn set_owner(file: &Path, uid: Option<i64>, gid: Option<i64>) -> bool {
    std::os::unix::fs::chown(file, uid.map(|n| n as u32), gid.map(|n| n as u32)).is_ok()
}

/// `chown($uid, $gid, $fh)`
#[cfg(unix)]
fn set_owner_of(file: &File, uid: Option<i64>, gid: Option<i64>) -> bool {
    std::os::unix::fs::fchown(file, uid.map(|n| n as u32), gid.map(|n| n as u32)).is_ok()
}

#[cfg(not(unix))]
fn set_owner_of(_: &File, _: Option<i64>, _: Option<i64>) -> bool {
    false // (Perl has no fchown there)
}

#[cfg(not(unix))]
fn set_owner(_: &Path, _: Option<i64>, _: Option<i64>) -> bool {
    true // (does nothing)
}

/// `link($file, $new)`: this follows symbolic links or not, depending on the system.
#[cfg(unix)]
fn hard_link(file: &PStr, new: &PStr) -> bool {
    let name = |s: &PStr| std::ffi::CString::new(s.to_vec());
    let (Ok(file), Ok(new)) = (name(file), name(new)) else { return false };
    // SAFETY: both names are valid C strings
    unsafe { libc::link(file.as_ptr(), new.as_ptr()) == 0 }
}

#[cfg(not(unix))]
fn hard_link(file: &PStr, new: &PStr) -> bool {
    use crate::engine::files::path;
    std::fs::hard_link(path(file), path(new)).is_ok()
}

/// `symlink($file, $new)`. The error is a warning.
#[cfg(unix)]
fn sym_link(file: &PStr, new: &PStr) -> Result<(), PStr> {
    use crate::engine::files::{path, real_path};
    // path to linked file must be relative to the directory of the link, but this one is
    // relative to the current directory, so convert it to an absolute path
    // if using a relative directory and the link isn't in the current directory
    let mut target = path(file);
    if !file.starts_with(b"/") && new.contains(&b'/') {
        let full = real_path(file).ok_or("Error in Cwd::abs_path when creating symlink")?;
        target = path(&full);
    }
    std::os::unix::fs::symlink(target, path(new))
        .map_err(|_| [b"Error creating symbolic link '", &new[..], b"'"].concat().into())
}

#[cfg(not(unix))]
fn sym_link(_: &PStr, _: &PStr) -> Result<(), PStr> {
    Err("SymLink not supported in Windows".into())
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

#[cfg(unix)]
fn time_values(atime: f64, mtime: f64) -> [libc::timeval; 2] {
    [atime, mtime].map(|t| libc::timeval { tv_sec: t as libc::time_t, tv_usec: 0 })
}

/// `utime($atime, $mtime, $handle)`: set the times of an open file. (`File::set_times` doesn't fail on macOS if it is
/// a pipe.)
#[cfg(unix)]
fn futimes(file: &std::fs::File, atime: f64, mtime: f64) -> bool {
    use std::os::fd::AsRawFd;
    let times = time_values(atime, mtime);
    // SAFETY: the file is open, and there are two times
    unsafe { libc::futimes(file.as_raw_fd(), times.as_ptr()) == 0 }
}

#[cfg(not(unix))]
fn futimes(file: &std::fs::File, atime: f64, mtime: f64) -> bool {
    file.set_times(file_times(Some(atime), Some(mtime), None)).is_ok()
}

/// `utime($atime, $mtime, $file)`: set the times of a file that can't be opened.
#[cfg(unix)]
fn utime(file: &Path, atime: f64, mtime: f64) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(file.as_os_str().as_bytes()) else { return false };
    let times = time_values(atime, mtime);
    // SAFETY: the name is a valid C string, and there are two times
    unsafe { libc::utimes(name.as_ptr(), times.as_ptr()) == 0 }
}

#[cfg(windows)]
fn utime(file: &Path, atime: f64, mtime: f64) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    /// Open directories, too
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let times = file_times(Some(atime), Some(mtime), None);
    let f = std::fs::File::options().write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(file);
    f.and_then(|f| f.set_times(times)).is_ok()
}

/// `GetNewFileName($file, $newName)`: new path for a file. `new` may be a name, a
/// directory with a trailing slash, or both.
///
/// @perl Image::ExifTool::GetNewFileName
pub fn get_new_file_name(file: &PStr, new: &PStr) -> PStr {
    // (as in Perl, only one line of the name is used if it contains newlines)
    let parts = rx!(r"(.*/)(.*)").captures(file);
    let (dir, name) = parts.map_or((PStr::EMPTY, file.clone()), |m| (m.pstr(1), m.pstr(2)));
    if rx!(r"/$").is_match(new) {
        [&new[..], &name].concat().into() // change dir only
    } else if !new.contains(&b'/') {
        [&dir[..], new].concat().into() // change name only if newname doesn't specify dir
    } else {
        new.clone() // else change dir and name
    }
}

/// An argument of a function that is called by its Perl name (undef if it is missing).
fn arg(a: &[Sv], i: usize) -> Sv {
    a.get(i).cloned().unwrap_or_default()
}

fn opt_text(a: &[Sv], i: usize) -> Option<String> {
    arg(a, i).defined().map(|v| v.to_text())
}

// (for programs in configuration files)
crate::subs! { "Image::ExifTool" =>
    List SplitFileName = |_, a| {
        let (dir, name) = split_file_name(&arg(a, 0).to_pstr());
        vec![dir.into(), name.into()]
    };
    List GetFileTime = |et, a| match et.get_file_time(&arg(a, 1).to_pstr()) {
        Some((atime, mtime, ctime)) => vec![atime.into(), mtime.into(), ctime.into()],
        None => Vec::new(),
    };
    Val GetNewFileName = |_, a| get_new_file_name(&arg(a, 0).to_pstr(), &arg(a, 1).to_pstr()).into();
    Val SetFileModifyDate = |et, a| {
        let tag = opt_text(a, 3);
        et.set_file_modify_date(&arg(a, 1).to_pstr(), arg(a, 2).defined(), tag.as_deref(), arg(a, 4).truthy()).into()
    };
    Val SetFileName = |et, a| {
        let (new, option) = (arg(a, 2).defined().map(|n| n.to_pstr()), opt_text(a, 3));
        let used = arg(a, 4).defined().map(|u| u.truthy());
        et.set_file_name(&arg(a, 1).to_pstr(), new.as_ref(), option.as_deref(), used).into()
    };
    Val SetSystemTags = |et, a| et.set_system_tags(&arg(a, 1).to_pstr()).into();
    Val SetFileTime = |et, a| {
        let time = |i| arg(a, i).defined().map(|t| t.to_num());
        Sv::bool(et.set_file_time(&arg(a, 1).to_pstr(), time(2), time(3), time(4), arg(a, 5).truthy()))
    };
    Val CopyFileAttrs = |et, a| {
        et.copy_file_attrs(&arg(a, 1).to_pstr(), &arg(a, 2).to_pstr());
        Sv::Undef
    };
    Val CreateDirectory = |et, a| match et.create_directory(&arg(a, 1).to_pstr()) {
        Ok(true) => Sv::str(""),
        Ok(false) => Sv::Undef,
        Err(e) => e.into(),
    };
    Val Rename = |et, a| Sv::bool(et.rename_file(&arg(a, 1).to_pstr(), &arg(a, 2).to_pstr()));
    Val Unlink = |et, a| {
        let files: Vec<PStr> = a.iter().skip(1).map(Sv::to_pstr).collect();
        et.unlink(&files).into()
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::files::temporary;

    #[test]
    fn new_names() {
        for (file, new, want) in [
            ("a/b.jpg", "c.jpg", "a/c.jpg"),
            ("a/b.jpg", "d/", "d/b.jpg"),
            ("a/b.jpg", "d/e.jpg", "d/e.jpg"),
            ("b.jpg", "c.jpg", "c.jpg"),
            ("b.jpg", "/x/y/", "/x/y/b.jpg"),
            ("a/b\nc.jpg", "d/", "d/b"),
            ("a\nb/c.jpg", "d", "b/d"),
        ] {
            assert_eq!(get_new_file_name(&file.into(), &new.into()), want);
        }
    }

    #[test]
    fn times_and_names() {
        let mut et = ExifTool::new();
        let tmp = temporary("times");
        std::fs::create_dir_all(&tmp).unwrap();
        let name = |n: &str| PStr::from(format!("{tmp}/{n}"));
        let (a, b) = (name("a"), name("b"));
        std::fs::write(format!("{tmp}/a"), "text").unwrap();
        assert!(et.set_file_time(&a, Some(1e9), Some(1.1e9 + 0.5), None, false));
        let times = et.get_file_time(&a).unwrap();
        if cfg!(not(windows)) {
            assert_eq!((times.0, times.1), (1e9, 1.1e9));
        }
        // nothing changes unless both are given (on Windows, the other one stays the same)
        assert!(et.set_file_time(&a, None, Some(5.0), None, false));
        assert_eq!(et.get_file_time(&a).unwrap().1, if cfg!(windows) { 5.0 } else { times.1 });
        // (directories can't be opened for writing)
        assert!(et.set_file_time(&*tmp, None, Some(1.2e9), None, false));
        assert_eq!(et.get_file_time(&*tmp).unwrap().1, 1.2e9);
        assert!(!et.set_file_time(&b, Some(1e9), Some(1e9), None, false));
        assert!(et.rename_file(&a, &b) && !et.exists(&a, false) && et.exists(&b, false));
        assert!(!et.rename_file(&a, &b));
        assert!(!et.is_same_file(&a, &b) && et.is_same_file(&b, &b));
        assert_eq!(et.unlink(&[a, b]), 1);
        std::fs::remove_dir(&tmp).unwrap();
    }

    #[test]
    fn names_and_links() {
        use crate::engine::out::OutFile;
        let mut et = ExifTool::new();
        et.init();
        et.options.text_out = OutFile::mem();
        let tmp = temporary("names");
        std::fs::create_dir_all(&tmp).unwrap();
        let name = |n: &str| PStr::from(format!("{tmp}/{n}"));
        let warning = |et: &mut ExifTool| {
            let w = et.raw_value("Warning").to_text().replace(&tmp, "");
            et.delete_tag(&"Warning".into());
            et.was_warned.clear();
            w
        };
        let (a, b, c) = (name("a"), name("b"), name("d/e/c"));
        std::fs::write(format!("{tmp}/a"), "text").unwrap();
        std::fs::write(format!("{tmp}/b"), "").unwrap();
        // existing files aren't replaced
        assert_eq!(et.set_file_name(&a, Some(&b), None, None), -1);
        assert_eq!(warning(&mut et), "File '/b' already exists");
        assert_eq!(et.set_file_name(&a, Some(&a), None, None), 0);
        assert_eq!(warning(&mut et), "File name is unchanged");
        assert_eq!(et.set_file_name(&a, Some(&PStr::EMPTY), None, None), -1);
        assert_eq!(warning(&mut et), "New file name is empty");
        // "Test" only prints the name (even of an existing file if that will be renamed)
        assert_eq!(et.set_file_name(&"a".into(), Some(&"b".into()), Some("Test"), None), 1);
        assert_eq!(et.set_file_name(&a, Some(&b), Some("Test"), None), -1);
        assert_eq!(warning(&mut et), "File '/b' already exists");
        assert_eq!(et.set_file_name(&a, Some(&b), Some("Test"), Some(false)), 1);
        let text = et.options.text_out.take().to_text().replace(&tmp, "");
        assert_eq!(text, "'a' --> 'b'\n'/a' --> '/b'\n");
        // rename a file and link to it
        assert_eq!(et.set_file_name(&a, Some(&c), None, None), 1);
        assert_eq!(et.get("NewName").to_pstr(), c);
        assert!(!et.exists(&a, false) && et.exists(&c, false));
        assert_eq!(et.set_file_name(&c, Some(&a), Some("HardLink"), None), 1);
        std::fs::write(format!("{tmp}/a"), "new").unwrap();
        assert_eq!(std::fs::read(format!("{tmp}/d/e/c")).unwrap(), b"new");
        assert_eq!(et.set_file_name(&c, Some(&a), Some("Link"), None), -1);
        assert_eq!(warning(&mut et), "File '/a' already exists");
        if cfg!(unix) {
            assert_eq!(et.set_file_name(&c, Some(&name("l")), Some("SymLink"), None), 1);
            assert_eq!(std::fs::read_link(format!("{tmp}/l")).unwrap().to_str(), Some(&*format!("{tmp}/d/e/c")));
        }
        assert_eq!(et.w.changed, if cfg!(unix) { 3 } else { 2 });
        std::fs::remove_dir_all(&tmp).unwrap();
    }
    #[test]
    fn windows_names() {
        let mut et = ExifTool::new();
        for (name, ok) in [("a?", false), ("con", false), ("x/COM1.txt", false), ("C:/a", true), ("ab:c", false)] {
            assert_eq!(et.check_windows_name(&name.into()), ok, "{name}");
        }
    }
}
