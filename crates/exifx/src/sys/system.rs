// SPDX-License-Identifier: GPL-3.0-or-later
//! Information from the operating system: its kind, users and groups.

#[cfg(unix)]
pub use sys::{is_in_group, user_id};
pub use sys::{group_name, group_number, home_directory, user_name, user_number};

use std::sync::OnceLock;

/// Does this program run on Windows? Many names and messages are different there.
pub fn is_windows() -> bool {
    cfg!(windows) || simulated() == Some("windows")
}

pub fn is_mac() -> bool {
    cfg!(target_os = "macos") && simulated().is_none()
}

/// The number of this process.
pub fn process_id() -> u32 {
    // (WASI has none, and the function of the standard library would panic)
    if cfg!(target_os = "wasi") { 1 } else { std::process::id() }
}

/// With the environment variable `EXIFX_LIKE_EXIFTOOL=1`, the tag with the version of exifx doesn't exist and the group
/// "ExifX" is called "ExifTool", so the output is exactly that of ExifTool. The tests need this to compare them.
pub fn is_like_exiftool() -> bool {
    static IS_LIKE: OnceLock<bool> = OnceLock::new();
    *IS_LIKE.get_or_init(|| std::env::var_os("EXIFX_LIKE_EXIFTOOL").is_some_and(|v| v == "1"))
}

/// Tests can check what the program does on another system: a debug build behaves like the one that is named by the
/// environment variable `EXIFX_SYSTEM`, as far as this is possible.
fn simulated() -> Option<&'static str> {
    #[cfg(debug_assertions)]
    {
        static SYSTEM: OnceLock<Option<String>> = OnceLock::new();
        SYSTEM.get_or_init(|| std::env::var("EXIFX_SYSTEM").ok()).as_deref()
    }
    #[cfg(not(debug_assertions))]
    None
}

#[cfg(unix)]
mod sys {
    use crate::value::Str;
    use std::ffi::{c_char, CStr, CString};

    /// A string that belongs to the C library.
    ///
    /// # Safety
    /// The pointer must be null or point to a valid C string.
    unsafe fn text(p: *const c_char) -> Option<Str> {
        // SAFETY: see above
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_bytes().into())
    }

    // (The results of the following functions of the C library are null, or point to a structure that is valid until the
    // next call. Everything is copied before that, and these functions aren't used by other threads.)

    /// The name of the user with this number.
    pub fn user_name(id: i64) -> Option<Str> {
        // SAFETY: see above
        unsafe { libc::getpwuid(id as libc::uid_t).as_ref().and_then(|p| text(p.pw_name)) }
    }

    pub fn user_number(name: &[u8]) -> Option<i64> {
        let name = CString::new(name).ok()?;
        // SAFETY: see above
        unsafe { libc::getpwnam(name.as_ptr()).as_ref().map(|p| p.pw_uid.into()) }
    }

    /// The home directory of a user.
    pub fn home_directory(name: &[u8]) -> Option<Str> {
        let name = CString::new(name).ok()?;
        // SAFETY: see above
        unsafe { libc::getpwnam(name.as_ptr()).as_ref().and_then(|p| text(p.pw_dir)) }
    }

    /// The name of the group with this number.
    pub fn group_name(id: i64) -> Option<Str> {
        // SAFETY: see above
        unsafe { libc::getgrgid(id as libc::gid_t).as_ref().and_then(|p| text(p.gr_name)) }
    }

    pub fn group_number(name: &[u8]) -> Option<i64> {
        let name = CString::new(name).ok()?;
        // SAFETY: see above
        unsafe { libc::getgrnam(name.as_ptr()).as_ref().map(|p| p.gr_gid.into()) }
    }

    /// The effective user.
    pub fn user_id() -> u32 {
        // SAFETY: this function has no arguments and can't fail
        unsafe { libc::geteuid() }
    }

    /// Is the user a member of this group?
    pub fn is_in_group(id: u32) -> bool {
        // SAFETY: this call has no arguments and can't fail
        let effective = unsafe { libc::getegid() };
        effective == id || groups().contains(&id)
    }

    /// All groups of the user.
    fn groups() -> Vec<libc::gid_t> {
        // SAFETY: `getgroups` writes at most as many groups as the list can take. (With 0 it only returns how many
        // there are.)
        unsafe {
            let mut list = vec![0; usize::try_from(getgroups(0, std::ptr::null_mut())).unwrap_or(0)];
            let n = getgroups(list.len() as libc::c_int, list.as_mut_ptr());
            list.truncate(usize::try_from(n).unwrap_or(0));
            list
        }
    }

    #[cfg(not(target_os = "macos"))]
    use libc::getgroups;

    #[cfg(target_os = "macos")]
    unsafe extern "C" {
        /// All groups of the user. (The function with the usual name returns 16 at most.)
        #[link_name = "getgroups$DARWIN_EXTSN"]
        fn getgroups(size: libc::c_int, list: *mut libc::gid_t) -> libc::c_int;
    }
}

/// Files have no numbers for their users and groups on Windows and with WASI.
#[cfg(not(unix))]
mod sys {
    use crate::value::Str;

    pub fn user_name(_: i64) -> Option<Str> {
        None
    }

    pub fn user_number(_: &[u8]) -> Option<i64> {
        None
    }

    pub fn home_directory(_: &[u8]) -> Option<Str> {
        None
    }

    pub fn group_name(_: i64) -> Option<Str> {
        None
    }

    pub fn group_number(_: &[u8]) -> Option<i64> {
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn users_and_groups() {
        assert_eq!(user_name(0).unwrap(), "root");
        assert_eq!(user_number(b"root"), Some(0));
        assert_eq!(user_number(b"no such user"), None);
        let name = group_name(0).unwrap();
        assert_eq!(group_number(&name), Some(0));
        assert_eq!(group_number(b"no such group"), None);
    }
}
