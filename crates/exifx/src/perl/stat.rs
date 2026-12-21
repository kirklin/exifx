// SPDX-License-Identifier: GPL-3.0-or-later
//! What the functions `stat`, `chmod`, `chown` and `utime` of Perl do on each system.

use super::Sv;
use std::fs::{File, FileTimes};
use std::io;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

/// Kinds of files in the mode (`S_IFMT`).
const KIND: u32 = 0o170_000;
const FIFO: u32 = 0o10_000;
const CHAR_DEVICE: u32 = 0o20_000;
const DIRECTORY: u32 = 0o40_000;
const BLOCK_DEVICE: u32 = 0o60_000;
const REGULAR: u32 = 0o100_000;
const LINK: u32 = 0o120_000;
const SOCKET: u32 = 0o140_000;

/// Information about a file.
#[derive(Clone, Debug, Default)]
pub struct Stat {
    pub dev: i64,
    pub ino: i64,
    /// Kind of file and access rights. Perl makes them up on Windows.
    pub mode: u32,
    pub nlink: i64,
    pub uid: i64,
    pub gid: i64,
    pub rdev: i64,
    pub size: i64,
    /// Times in seconds since 1970, with fractions for an open file on Windows.
    pub atime: f64,
    pub mtime: f64,
    /// Time of the last change of the inode, or of the creation on Windows.
    pub ctime: f64,
    /// (not on Windows)
    pub block_size: Option<i64>,
    pub blocks: Option<i64>,
    /// Attributes of a file of Windows.
    pub attributes: Option<u32>,
    /// Time of the creation, if Linux knows it.
    pub created: Option<f64>,
}

/// Kinds of access to a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Read,
    Write,
    Execute,
}

impl Stat {
    /// `stat $name`
    pub fn of(name: &Path) -> io::Result<Stat> {
        sys::stat(name)
    }

    /// `lstat $name`: a link itself is described, and not the file that it points to.
    pub fn of_link(name: &Path) -> io::Result<Stat> {
        sys::lstat(name)
    }

    /// `stat $fh`
    pub fn of_file(file: &File) -> io::Result<Stat> {
        sys::fstat(file)
    }

    /// The list that `stat` returns.
    pub fn values(&self) -> [Sv; 13] {
        let optional = |n: Option<i64>| n.map_or_else(|| Sv::str(""), Sv::Int);
        [
            Sv::Int(self.dev),
            Sv::Int(self.ino),
            Sv::Int(self.mode.into()),
            Sv::Int(self.nlink),
            Sv::Int(self.uid),
            Sv::Int(self.gid),
            Sv::Int(self.rdev),
            Sv::Int(self.size),
            Sv::Int(self.atime.floor() as i64),
            Sv::Int(self.mtime.floor() as i64),
            Sv::Int(self.ctime.floor() as i64),
            optional(self.block_size),
            optional(self.blocks),
        ]
    }

    fn is_kind(&self, kind: u32) -> bool {
        self.mode & KIND == kind
    }

    pub fn is_file(&self) -> bool {
        self.is_kind(REGULAR)
    }

    pub fn is_dir(&self) -> bool {
        self.is_kind(DIRECTORY)
    }

    pub fn is_link(&self) -> bool {
        self.is_kind(LINK)
    }

    /// Is this a pipe with or without a name?
    pub fn is_fifo(&self) -> bool {
        self.is_kind(FIFO)
    }

    pub fn is_socket(&self) -> bool {
        self.is_kind(SOCKET)
    }

    pub fn is_char_device(&self) -> bool {
        self.is_kind(CHAR_DEVICE)
    }

    pub fn is_block_device(&self) -> bool {
        self.is_kind(BLOCK_DEVICE)
    }

    /// May the user access the file? Like Perl, this only looks at the mode.
    pub fn may_access(&self, how: Access) -> bool {
        let bit = match how {
            Access::Read => 0o4,
            Access::Write => 0o2,
            Access::Execute => 0o1,
        };
        let shift = match sys::rights_of_user(self) {
            // (root may do everything, but a program must be executable for somebody)
            Rights::All => return how != Access::Execute || self.mode & 0o111 != 0 || self.is_dir(),
            Rights::Owner => 6,
            Rights::Group => 3,
            Rights::Others => 0,
        };
        self.mode & (bit << shift) != 0
    }

    /// Does the file belong to the user?
    pub fn is_owner(&self) -> bool {
        sys::is_owner(self)
    }
}

/// Which part of the access rights counts for the user.
#[cfg_attr(not(unix), allow(dead_code))]
enum Rights {
    All,
    Owner,
    Group,
    Others,
}

/// `chmod $mode, $name`
pub fn set_mode(name: &Path, mode: u32) -> io::Result<()> {
    sys::chmod(name, mode)
}

/// `chmod $mode, $fh`
pub fn set_mode_of(file: &File, mode: u32) -> io::Result<()> {
    sys::fchmod(file, mode)
}

/// `chown $uid, $gid, $name`. Numbers that aren't given stay the same. (This does nothing on Windows.)
pub fn set_owner(name: &Path, uid: Option<u32>, gid: Option<u32>) -> io::Result<()> {
    sys::chown(name, uid, gid)
}

/// `chown $uid, $gid, $fh`
pub fn set_owner_of(file: &File, uid: Option<u32>, gid: Option<u32>) -> io::Result<()> {
    sys::fchown(file, uid, gid)
}

/// `utime $atime, $mtime, $name`: whole seconds since 1970, or the current time if there are none.
pub fn set_times(name: &Path, times: Option<(i64, i64)>) -> io::Result<()> {
    sys::utime(name, times)
}

/// `utime $atime, $mtime, $fh`
pub fn set_times_of(file: &File, times: Option<(i64, i64)>) -> io::Result<()> {
    sys::futimes(file, times)
}

/// `chdir $dh`: make an open directory the current one.
pub fn enter(dir: &File) -> io::Result<()> {
    #[cfg(unix)]
    {
        // SAFETY: the directory is open
        let done = unsafe { libc::fchdir(std::os::fd::AsRawFd::as_raw_fd(dir)) };
        if done == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Times for a file in seconds since 1970. (The one of the creation is only used on Windows.)
pub fn file_times(atime: Option<f64>, mtime: Option<f64>, ctime: Option<f64>) -> FileTimes {
    let time = |t: f64| {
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
mod sys {
    use super::super::system;
    use super::{Rights, Stat};
    use std::ffi::CString;
    use std::fs::{File, Metadata, Permissions};
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{chown as chown_file, fchown as chown_open, MetadataExt, PermissionsExt};
    use std::path::Path;

    fn info(m: &Metadata) -> Stat {
        let created = || m.created().ok()?.duration_since(super::UNIX_EPOCH).ok().map(|t| t.as_secs_f64());
        Stat {
            dev: m.dev() as i64,
            ino: m.ino() as i64,
            mode: m.mode(),
            nlink: m.nlink() as i64,
            uid: m.uid().into(),
            gid: m.gid().into(),
            rdev: m.rdev() as i64,
            size: m.size() as i64,
            atime: m.atime() as f64,
            mtime: m.mtime() as f64,
            ctime: m.ctime() as f64,
            block_size: Some(m.blksize() as i64),
            blocks: Some(m.blocks() as i64),
            attributes: None,
            created: if cfg!(target_os = "linux") { created() } else { None },
        }
    }

    pub fn stat(name: &Path) -> io::Result<Stat> {
        std::fs::metadata(name).map(|m| info(&m))
    }

    pub fn lstat(name: &Path) -> io::Result<Stat> {
        std::fs::symlink_metadata(name).map(|m| info(&m))
    }

    pub fn fstat(file: &File) -> io::Result<Stat> {
        file.metadata().map(|m| info(&m))
    }

    pub fn rights_of_user(s: &Stat) -> Rights {
        if system::user_id() == 0 {
            Rights::All
        } else if is_owner(s) {
            Rights::Owner
        } else if system::is_in_group(s.gid as u32) {
            Rights::Group
        } else {
            Rights::Others
        }
    }

    pub fn is_owner(s: &Stat) -> bool {
        s.uid == i64::from(system::user_id())
    }

    pub fn chmod(name: &Path, mode: u32) -> io::Result<()> {
        std::fs::set_permissions(name, Permissions::from_mode(mode))
    }

    pub fn fchmod(file: &File, mode: u32) -> io::Result<()> {
        file.set_permissions(Permissions::from_mode(mode))
    }

    pub fn chown(name: &Path, uid: Option<u32>, gid: Option<u32>) -> io::Result<()> {
        chown_file(name, uid, gid)
    }

    pub fn fchown(file: &File, uid: Option<u32>, gid: Option<u32>) -> io::Result<()> {
        chown_open(file, uid, gid)
    }

    /// Call a function with two times, or with a null pointer for the current time.
    fn with_times(times: Option<(i64, i64)>, set: impl FnOnce(*const libc::timeval) -> i32) -> io::Result<()> {
        let list = times.map(|(a, m)| [a, m].map(|t| libc::timeval { tv_sec: t as libc::time_t, tv_usec: 0 }));
        let result = set(list.as_ref().map_or(std::ptr::null(), |l| l.as_ptr()));
        if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    pub fn utime(name: &Path, times: Option<(i64, i64)>) -> io::Result<()> {
        let name = CString::new(name.as_os_str().as_bytes())?;
        // SAFETY: the name is a valid C string, and the pointer is null or points to two times
        with_times(times, |t| unsafe { libc::utimes(name.as_ptr(), t) })
    }

    // (`File::set_times` doesn't fail on macOS if this is a pipe)
    pub fn futimes(file: &File, times: Option<(i64, i64)>) -> io::Result<()> {
        // SAFETY: the file is open, and the pointer is null or points to two times
        with_times(times, |t| unsafe { libc::futimes(file.as_raw_fd(), t) })
    }
}

/// Windows has other attributes. The C library that Perl uses turns them into a mode.
#[cfg(windows)]
mod sys {
    use super::{file_times, Rights, Stat, CHAR_DEVICE, DIRECTORY, FIFO, REGULAR};
    use crate::engine::files::{error_from, path, path_bytes, ENOENT, ENOTDIR};
    use std::fs::{File, Metadata};
    use std::io::{self, ErrorKind};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use std::path::Path;

    /// `BY_HANDLE_FILE_INFORMATION`
    #[repr(C)]
    #[derive(Default)]
    struct Details {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        index: [u32; 2],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(file: RawHandle, out: *mut Details) -> i32;
        fn GetFileType(file: RawHandle) -> u32;
    }

    const FILE_ATTRIBUTE_READONLY: u32 = 1;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 16;

    /// The values that a name and an open file have in common.
    fn info(m: &Metadata, rights: u32) -> Stat {
        // FILETIME is in 100 ns intervals since 0:00 UTC Jan 1, 1601
        // (89 leap years between 1601 and 1970)
        let unix = |t: u64| t as f64 * 1e-7 - ((1970 - 1601) * 365 + 89) as f64 * 24.0 * 3600.0;
        let attributes = m.file_attributes();
        let is_dir = attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
        let write = if attributes & FILE_ATTRIBUTE_READONLY != 0 { 0 } else { 0o222 };
        Stat {
            mode: if is_dir { DIRECTORY } else { REGULAR } | 0o444 | write | rights,
            nlink: 1,
            size: if is_dir { 0 } else { m.file_size() as i64 },
            atime: unix(m.last_access_time()),
            mtime: unix(m.last_write_time()),
            ctime: unix(m.creation_time()),
            attributes: Some(attributes),
            ..Stat::default()
        }
    }

    pub fn stat(name: &Path) -> io::Result<Stat> {
        let text = path_bytes(name);
        // only a directory may have a slash at the end
        let is_slash = |c: &u8| matches!(c, b'/' | b'\\');
        let end = text.iter().rposition(|c| !is_slash(c)).map_or(text.len(), |i| i + 1);
        let is_file = |name: &[u8]| std::fs::metadata(path(name)).is_ok_and(|m| m.is_file());
        if end < text.len() && is_file(&text[..end]) {
            return Err(error_from(ENOTDIR));
        }
        // (this is the only other error)
        let m = std::fs::metadata(name).map_err(|_| error_from(ENOENT))?;
        let is_program = [&b".exe"[..], b".cmd", b".bat", b".com"].iter().any(|ext| {
            text.len() >= ext.len() && text[text.len() - ext.len()..].eq_ignore_ascii_case(ext)
        });
        let mut s = info(&m, if m.is_dir() || is_program { 0o111 } else { 0 });
        // (whole seconds only)
        for t in [&mut s.atime, &mut s.mtime, &mut s.ctime] {
            *t = t.floor();
        }
        // the number of the drive
        let current = || std::env::current_dir().ok().and_then(|d| drive(&path_bytes(&d)));
        s.dev = drive(&text).or_else(current).unwrap_or(0);
        s.rdev = s.dev;
        // (this fails for directories)
        if let Ok(f) = File::options().access_mode(0).open(name) {
            let mut details = Details::default();
            // SAFETY: the file is open, and the structure has the right size
            if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &raw mut details) } != 0 {
                s.nlink = details.links.into();
            }
        }
        Ok(s)
    }

    /// The drive at the start of a path: 0 for A, 2 for C.
    fn drive(path: &[u8]) -> Option<i64> {
        let path = path.strip_prefix(br"\\?\").unwrap_or(path);
        match path {
            [letter, b':', ..] if letter.is_ascii_alphabetic() => Some((letter.to_ascii_uppercase() - b'A').into()),
            _ => None,
        }
    }

    pub fn lstat(name: &Path) -> io::Result<Stat> {
        stat(name)
    }

    pub fn fstat(file: &File) -> io::Result<Stat> {
        const FILE_TYPE_CHAR: u32 = 2;
        const FILE_TYPE_PIPE: u32 = 3;
        // SAFETY: the handle is valid
        let mode = match unsafe { GetFileType(file.as_raw_handle()) } {
            FILE_TYPE_CHAR => CHAR_DEVICE,
            FILE_TYPE_PIPE => FIFO,
            _ => return file.metadata().map(|m| info(&m, 0)),
        };
        Ok(Stat { mode, nlink: 1, ..Stat::default() })
    }

    pub fn rights_of_user(_: &Stat) -> Rights {
        Rights::Owner
    }

    pub fn is_owner(_: &Stat) -> bool {
        true
    }

    pub fn chmod(name: &Path, mode: u32) -> io::Result<()> {
        let mut permissions = std::fs::metadata(name)?.permissions();
        permissions.set_readonly(mode & 0o200 == 0);
        std::fs::set_permissions(name, permissions)
    }

    pub fn fchmod(_: &File, _: u32) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn chown(_: &Path, _: Option<u32>, _: Option<u32>) -> io::Result<()> {
        Ok(())
    }

    pub fn fchown(_: &File, _: Option<u32>, _: Option<u32>) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn utime(name: &Path, times: Option<(i64, i64)>) -> io::Result<()> {
        /// Open directories, too
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        futimes(&File::options().write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(name)?, times)
    }

    pub fn futimes(file: &File, times: Option<(i64, i64)>) -> io::Result<()> {
        let now = || super::super::time::now() as i64;
        let (atime, mtime) = times.unwrap_or_else(|| (now(), now()));
        file.set_times(file_times(Some(atime as f64), Some(mtime as f64), None))
    }
}

/// Other systems: what the standard library knows.
#[cfg(not(any(unix, windows)))]
mod sys {
    use super::{file_times, Rights, Stat, DIRECTORY, LINK, REGULAR, UNIX_EPOCH};
    use std::fs::{File, Metadata};
    use std::io::{self, ErrorKind};
    use std::path::Path;
    use std::time::SystemTime;

    fn info(m: &Metadata) -> Stat {
        let seconds = |t: io::Result<SystemTime>| {
            t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |t| t.as_secs() as f64)
        };
        let kind = if m.is_dir() { DIRECTORY } else if m.is_symlink() { LINK } else { REGULAR };
        Stat {
            mode: kind | if m.permissions().readonly() { 0o555 } else { 0o777 },
            nlink: 1,
            size: m.len() as i64,
            atime: seconds(m.accessed()),
            mtime: seconds(m.modified()),
            ctime: seconds(m.created()),
            ..Stat::default()
        }
    }

    pub fn stat(name: &Path) -> io::Result<Stat> {
        std::fs::metadata(name).map(|m| info(&m))
    }

    pub fn lstat(name: &Path) -> io::Result<Stat> {
        std::fs::symlink_metadata(name).map(|m| info(&m))
    }

    pub fn fstat(file: &File) -> io::Result<Stat> {
        file.metadata().map(|m| info(&m))
    }

    pub fn rights_of_user(_: &Stat) -> Rights {
        Rights::Owner
    }

    pub fn is_owner(_: &Stat) -> bool {
        true
    }

    pub fn chmod(_: &Path, _: u32) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn fchmod(_: &File, _: u32) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn chown(_: &Path, _: Option<u32>, _: Option<u32>) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn fchown(_: &File, _: Option<u32>, _: Option<u32>) -> io::Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn utime(name: &Path, times: Option<(i64, i64)>) -> io::Result<()> {
        futimes(&File::options().write(true).open(name)?, times)
    }

    pub fn futimes(file: &File, times: Option<(i64, i64)>) -> io::Result<()> {
        let (atime, mtime) = times.unwrap_or_default();
        file.set_times(file_times(Some(atime as f64), Some(mtime as f64), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_directories() {
        let dir = std::path::PathBuf::from(crate::engine::files::temporary("stat"));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.exe");
        std::fs::write(&file, "text").unwrap();
        set_mode(&file, 0o640).unwrap();
        let s = Stat::of(&file).unwrap();
        assert!(s.is_file() && !s.is_dir() && !s.is_link() && s.is_owner());
        assert!(s.may_access(Access::Read) && s.may_access(Access::Write));
        assert_eq!((s.size, s.nlink, s.values().len()), (4, 1, 13));
        assert_eq!(s.mode, if cfg!(windows) { 0o100_777 } else { 0o100_640 });
        std::fs::hard_link(&file, dir.join("b.exe")).unwrap();
        assert_eq!(Stat::of(&file).unwrap().nlink, 2);
        set_mode(&file, 0o444).unwrap();
        let s = Stat::of_file(&File::open(&file).unwrap()).unwrap();
        assert_eq!((s.mode, s.may_access(Access::Execute)), (0o100_444, false));
        set_mode(&file, 0o644).unwrap();
        set_times(&file, Some((1_000_000_000, 1_100_000_000))).unwrap();
        let s = Stat::of(&file).unwrap();
        assert_eq!((s.atime, s.mtime), (1e9, 1.1e9));
        set_times_of(&File::options().write(true).open(&file).unwrap(), None).unwrap();
        assert!(Stat::of(&file).unwrap().mtime > 1.7e9);
        let s = Stat::of(&dir).unwrap();
        assert!(s.is_dir() && s.may_access(Access::Execute));
        set_times(&dir, Some((1_000_000_000, 1_100_000_000))).unwrap();
        assert_eq!(Stat::of_link(&dir).unwrap().mtime, 1.1e9);
        assert_eq!(Stat::of(&dir.join("missing")).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
