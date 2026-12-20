// SPDX-License-Identifier: GPL-3.0-or-later
//! Information from the operating system for Perl code: users, groups and access rights.

use super::Sv;
use std::path::Path;

/// `getpwuid($uid)` and `getpwnam($name)`: name, password, uid, gid, quota, comment, full name,
/// home directory and shell. Empty if there is no such user.
pub fn user(key: &UserKey) -> Vec<Sv> {
    sys::user(key).unwrap_or_default()
}

/// `getgrgid($gid)` and `getgrnam($name)`: name, password, gid and members.
pub fn group(key: &UserKey) -> Vec<Sv> {
    sys::group(key).unwrap_or_default()
}

/// How a user or group is found.
#[cfg_attr(not(unix), allow(dead_code))] // (nothing is found on other systems)
pub enum UserKey {
    Id(i64),
    Name(Vec<u8>),
}

/// Name of the user who runs the program.
pub fn login_name() -> Sv {
    match std::env::var_os("LOGNAME").or_else(|| std::env::var_os("USER")).or_else(|| std::env::var_os("USERNAME")) {
        Some(n) => n.as_encoded_bytes().into(),
        None => Sv::Undef,
    }
}

/// Kinds of access to a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Read,
    Write,
    Execute,
}

/// May the user access a file?
pub fn may_access(p: &Path, how: Access) -> bool {
    sys::may_access(p, how)
}

/// User and system time of this process in seconds.
pub fn times() -> (f64, f64) {
    sys::times()
}

#[cfg(unix)]
mod sys {
    use super::{Access, Sv, UserKey};
    use std::ffi::{c_char, CStr, CString};
    use std::path::Path;

    /// A string that belongs to the C library.
    ///
    /// # Safety
    /// The pointer must be null or point to a valid C string.
    unsafe fn text(p: *const c_char) -> Sv {
        if p.is_null() {
            return Sv::str("");
        }
        // SAFETY: see above
        Sv::from(unsafe { CStr::from_ptr(p) }.to_bytes())
    }

    pub fn user(key: &UserKey) -> Option<Vec<Sv>> {
        // SAFETY: the result is null or points to a structure that is valid until the next call.
        // Everything is copied before that, and these functions aren't used by other threads.
        unsafe {
            let p = match key {
                UserKey::Id(n) => libc::getpwuid(*n as libc::uid_t),
                UserKey::Name(n) => libc::getpwnam(CString::new(n.clone()).ok()?.as_ptr()),
            };
            let p = p.as_ref()?;
            Some(vec![
                text(p.pw_name),
                text(p.pw_passwd),
                Sv::Int(p.pw_uid.into()),
                Sv::Int(p.pw_gid.into()),
                Sv::str(""),
                Sv::str(""),
                text(p.pw_gecos),
                text(p.pw_dir),
                text(p.pw_shell),
            ])
        }
    }

    pub fn group(key: &UserKey) -> Option<Vec<Sv>> {
        // SAFETY: see `user`. The list of members ends with a null pointer. (It isn't always aligned
        // on macOS.)
        unsafe {
            let p = match key {
                UserKey::Id(n) => libc::getgrgid(*n as libc::gid_t),
                UserKey::Name(n) => libc::getgrnam(CString::new(n.clone()).ok()?.as_ptr()),
            };
            let p = p.as_ref()?;
            let mut members = Vec::new();
            let mut next = p.gr_mem;
            while !next.is_null() {
                let name = next.read_unaligned();
                if name.is_null() {
                    break;
                }
                members.push(text(name));
                next = next.add(1);
            }
            let members = Sv::join(" ", &members);
            Some(vec![text(p.gr_name), text(p.gr_passwd), Sv::Int(p.gr_gid.into()), members.into()])
        }
    }

    pub fn may_access(p: &Path, how: Access) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let Ok(name) = CString::new(p.as_os_str().as_bytes()) else { return false };
        let mode = match how {
            Access::Read => libc::R_OK,
            Access::Write => libc::W_OK,
            Access::Execute => libc::X_OK,
        };
        // SAFETY: the name is a valid C string
        unsafe { libc::access(name.as_ptr(), mode) == 0 }
    }

    pub fn times() -> (f64, f64) {
        // SAFETY: the structure is plain data and is filled in by the call
        let usage = unsafe {
            let mut u: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut u);
            u
        };
        let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
        (seconds(usage.ru_utime), seconds(usage.ru_stime))
    }
}

#[cfg(not(unix))]
mod sys {
    use super::{Access, Sv, UserKey};
    use std::path::Path;

    pub fn user(_: &UserKey) -> Option<Vec<Sv>> {
        None
    }

    pub fn group(_: &UserKey) -> Option<Vec<Sv>> {
        None
    }

    pub fn may_access(p: &Path, how: Access) -> bool {
        match std::fs::metadata(p) {
            Ok(m) => how != Access::Write || !m.permissions().readonly(),
            Err(_) => false,
        }
    }

    pub fn times() -> (f64, f64) {
        (0.0, 0.0)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn users() {
        let root = user(&UserKey::Id(0));
        assert_eq!(root[0].to_text(), "root");
        assert_eq!(user(&UserKey::Name(b"root".to_vec()))[2].to_int(), 0);
        assert!(user(&UserKey::Name(b"no such user".to_vec())).is_empty());
        assert_eq!(group(&UserKey::Id(0))[2].to_int(), 0);
    }

    #[test]
    fn groups_with_members() {
        for id in 0..500 {
            let g = group(&UserKey::Id(id));
            if g.is_empty() {
                continue;
            }
            assert_eq!((g.len(), g[2].to_int()), (4, id));
            // (groups are found by name as well, unless there are several with the same name)
            let same = group(&UserKey::Name(g[0].to_pstr().to_vec()));
            assert!(same[2].to_int() != id || same[3].to_pstr() == g[3].to_pstr());
        }
    }
}
