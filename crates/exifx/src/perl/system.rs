// SPDX-License-Identifier: GPL-3.0-or-later
//! Information from the operating system for Perl code: users, groups, processes and constants.

use super::Sv;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
pub use sys::{is_in_group, user_id};

/// `getpwuid($uid)` and `getpwnam($name)`: name, password, uid, gid, quota or time of a change, comment or class,
/// full name, home directory, shell, and on some systems when it expires. Empty if there is no such user.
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
    /// The one after the last one
    Next,
}

/// Name of the user who runs the program.
pub fn login_name() -> Sv {
    match std::env::var_os("LOGNAME").or_else(|| std::env::var_os("USER")).or_else(|| std::env::var_os("USERNAME")) {
        Some(n) => n.as_encoded_bytes().into(),
        None => Sv::Undef,
    }
}

/// User and system time in seconds of this process, and of the processes that it has started.
pub fn times() -> [f64; 4] {
    sys::times()
}

/// `setpwent` or `setgrent`: the next user or group is the first one again.
pub fn rewind(users: bool) {
    sys::rewind(users);
}

/// `fork`: start a copy of this process. Returns its number, or 0 in the copy.
pub fn fork() -> std::io::Result<i64> {
    let id = sys::fork()?;
    if id == 0 {
        IS_COPY.store(true, Ordering::Relaxed);
        super::symtab::glob(b"main::$").set(i64::from(std::process::id()));
    }
    Ok(id)
}

static IS_COPY: AtomicBool = AtomicBool::new(false);

/// Has this process been started by [`fork`]? It has only one thread, and must end when this one has finished.
pub fn is_copy() -> bool {
    IS_COPY.load(Ordering::Relaxed)
}

/// `waitpid`: wait for the end of a process (-1 for any). Returns its number and status.
pub fn wait(process: i64, flags: i32) -> std::io::Result<(i64, i32)> {
    sys::wait(process, flags)
}

/// `getpgrp`: the group of a process (0 for this one).
pub fn process_group(process: i64) -> std::io::Result<i64> {
    sys::process_group(process)
}

/// `setpgrp`
pub fn set_process_group(process: i64, group: i64) -> std::io::Result<()> {
    sys::set_process_group(process, group)
}

/// `getpriority`
pub fn priority(which: i64, who: i64) -> std::io::Result<i64> {
    sys::priority(which, who)
}

/// `setpriority`
pub fn set_priority(which: i64, who: i64, priority: i64) -> std::io::Result<()> {
    sys::set_priority(which, who, priority)
}

/// `$<`, `$>`, `$(` and `$)`: the real and effective user, and the same for the group with all groups of
/// the user.
pub fn identity() -> [Sv; 4] {
    sys::identity()
}

/// `umask`: set the access rights that new files don't get, or only return them.
pub fn umask(new: Option<i64>) -> i64 {
    sys::umask(new)
}

/// `kill`: send a signal to a process, or to a group of processes if its number is negative.
pub fn send_signal(process: i64, signal: i32) -> std::io::Result<()> {
    sys::send_signal(process, signal)
}

/// Number of a signal: `TERM` or `SIGTERM`.
pub fn signal_number(name: &str) -> Option<i32> {
    let name = name.strip_prefix("SIG").unwrap_or(name);
    sys::SIGNALS.iter().find(|s| s.0 == name).map(|s| s.1)
}

/// The numbers of errors (`$!`) by the names that the module Errno has for them: those that POSIX has, too, and those
/// that only this system has.
pub fn error_numbers() -> [&'static [(&'static str, i32)]; 2] {
    [sys::ERRORS, sys::OWN_ERRORS]
}

/// Constants of the module Fcntl: those that are always exported, and those that must be requested.
pub fn file_constants() -> [&'static [(&'static str, i32)]; 2] {
    [sys::OPEN_FLAGS, sys::FILE_MODES]
}

#[cfg(unix)]
mod sys {
    use super::{Sv, UserKey};
    use std::ffi::{c_char, CStr, CString};
    use std::io;

    /// Constants of the C library with their names, and more of them for macOS.
    macro_rules! constants {
        ($($name:ident)* $(; macos $($own:ident = $n:literal)*)?) => {
            &[
                $((stringify!($name), libc::$name as i32),)*
                $($(#[cfg(target_os = "macos")] (stringify!($own), $n),)*)?
            ]
        };
    }

    pub static ERRORS: &[(&str, i32)] = constants! {
        E2BIG EACCES EADDRINUSE EADDRNOTAVAIL EAFNOSUPPORT EAGAIN EALREADY EBADF EBADMSG EBUSY ECANCELED ECHILD
        ECONNABORTED ECONNREFUSED ECONNRESET EDEADLK EDESTADDRREQ EDOM EDQUOT EEXIST EFAULT EFBIG EHOSTDOWN
        EHOSTUNREACH EIDRM EILSEQ EINPROGRESS EINTR EINVAL EIO EISCONN EISDIR ELOOP EMFILE EMLINK EMSGSIZE
        EMULTIHOP ENAMETOOLONG ENETDOWN ENETRESET ENETUNREACH ENFILE ENOBUFS ENODATA ENODEV ENOENT ENOEXEC
        ENOLCK ENOLINK ENOMEM ENOMSG ENOPROTOOPT ENOSPC ENOSR ENOSTR ENOSYS ENOTBLK ENOTCONN ENOTDIR ENOTEMPTY
        ENOTRECOVERABLE ENOTSOCK ENOTSUP ENOTTY ENXIO EOPNOTSUPP EOVERFLOW EOWNERDEAD EPERM EPFNOSUPPORT EPIPE
        EPROTO EPROTONOSUPPORT EPROTOTYPE ERANGE EREMOTE EROFS ESHUTDOWN ESOCKTNOSUPPORT ESPIPE ESRCH ESTALE
        ETIME ETIMEDOUT ETOOMANYREFS ETXTBSY EUSERS EWOULDBLOCK EXDEV
    };

    #[cfg(not(target_os = "linux"))]
    pub static OWN_ERRORS: &[(&str, i32)] = constants! {
        ; macos EAUTH = 80 EBADARCH = 86 EBADEXEC = 85 EBADMACHO = 88 EBADRPC = 72 EDEVERR = 83 EFTYPE = 79 ELAST = 107
        ENEEDAUTH = 81 ENOATTR = 93 ENOPOLICY = 103 ENOTCAPABLE = 107 EPROCLIM = 67 EPROCUNAVAIL = 76 EPROGMISMATCH = 75
        EPROGUNAVAIL = 74 EPWROFF = 82 EQFULL = 106 ERPCMISMATCH = 73 ESHLIBVERS = 87
    };

    #[cfg(target_os = "linux")]
    pub static OWN_ERRORS: &[(&str, i32)] = constants! {
        EADV EBADE EBADFD EBADR EBADRQC EBADSLT EBFONT ECHRNG ECOMM EDEADLOCK EDOTDOT EHWPOISON EISNAM EKEYEXPIRED
        EKEYREJECTED EKEYREVOKED EL2HLT EL2NSYNC EL3HLT EL3RST ELIBACC ELIBBAD ELIBEXEC ELIBMAX ELIBSCN ELNRNG
        EMEDIUMTYPE ENAVAIL ENOANO ENOCSI ENOKEY ENOMEDIUM ENONET ENOPKG ENOTNAM ENOTUNIQ EREMCHG EREMOTEIO ERESTART
        ERFKILL ESRMNT ESTRPIPE EUCLEAN EUNATCH EXFULL
    };

    pub static OPEN_FLAGS: &[(&str, i32)] = constants! {
        O_RDONLY O_WRONLY O_RDWR O_ACCMODE O_APPEND O_CREAT O_EXCL O_TRUNC O_NONBLOCK O_NOCTTY O_NOFOLLOW O_SYNC
        O_DIRECTORY FD_CLOEXEC F_DUPFD F_GETFD F_SETFD F_GETFL F_SETFL F_GETLK F_SETLK F_SETLKW F_RDLCK F_WRLCK
        F_UNLCK F_GETOWN F_SETOWN O_ASYNC O_NDELAY O_DSYNC
        ; macos O_EXLOCK = 32 O_SHLOCK = 16 O_BINARY = 0 O_TEXT = 0
    };

    pub static FILE_MODES: &[(&str, i32)] = constants! {
        S_IFREG S_IFDIR S_IFLNK S_IFSOCK S_IFBLK S_IFCHR S_IFIFO S_ISUID S_ISGID S_ISVTX S_IRWXU S_IRUSR S_IWUSR
        S_IXUSR S_IRWXG S_IRGRP S_IWGRP S_IXGRP S_IRWXO S_IROTH S_IWOTH S_IXOTH
        ; macos S_IREAD = 256 S_IWRITE = 128 S_IEXEC = 64 S_ISTXT = 512 S_IFWHT = 57344 O_EVTONLY = 32768
        O_SYMLINK = 2_097_152 F_GETLEASE = 107 F_SETLEASE = 106 FAPPEND = 8 FASYNC = 64 FNDELAY = 4 FNONBLOCK = 4
    };

    pub static SIGNALS: &[(&str, i32)] = &[
        ("ZERO", 0),
        ("HUP", libc::SIGHUP),
        ("INT", libc::SIGINT),
        ("QUIT", libc::SIGQUIT),
        ("KILL", libc::SIGKILL),
        ("USR1", libc::SIGUSR1),
        ("USR2", libc::SIGUSR2),
        ("PIPE", libc::SIGPIPE),
        ("ALRM", libc::SIGALRM),
        ("TERM", libc::SIGTERM),
        ("CHLD", libc::SIGCHLD),
        ("CONT", libc::SIGCONT),
        ("STOP", libc::SIGSTOP),
        ("TSTP", libc::SIGTSTP),
        ("WINCH", libc::SIGWINCH),
    ];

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
                UserKey::Next => libc::getpwent(),
            };
            let p = p.as_ref()?;
            // (the fields that aren't the same everywhere)
            #[cfg(target_os = "macos")]
            let (change, class, expire) = (Sv::Int(p.pw_change), text(p.pw_class), Some(Sv::Int(p.pw_expire)));
            #[cfg(not(target_os = "macos"))]
            let (change, class, expire) = (Sv::str(""), Sv::str(""), None);
            let mut list = vec![
                text(p.pw_name),
                text(p.pw_passwd),
                Sv::Int(p.pw_uid.into()),
                Sv::Int(p.pw_gid.into()),
                change,
                class,
                text(p.pw_gecos),
                text(p.pw_dir),
                text(p.pw_shell),
            ];
            list.extend(expire);
            Some(list)
        }
    }

    pub fn group(key: &UserKey) -> Option<Vec<Sv>> {
        // SAFETY: see `user`. The list of members ends with a null pointer. (It isn't always aligned
        // on macOS.)
        unsafe {
            let p = match key {
                UserKey::Id(n) => libc::getgrgid(*n as libc::gid_t),
                UserKey::Name(n) => libc::getgrnam(CString::new(n.clone()).ok()?.as_ptr()),
                UserKey::Next => libc::getgrent(),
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

    pub fn times() -> [f64; 4] {
        let usage = |who: libc::c_int| {
            // SAFETY: the structure is plain data and is filled in by the call
            let u = unsafe {
                let mut u: libc::rusage = std::mem::zeroed();
                libc::getrusage(who, &mut u);
                u
            };
            let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
            [seconds(u.ru_utime), seconds(u.ru_stime)]
        };
        let ([user, system], [others, others_system]) = (usage(libc::RUSAGE_SELF), usage(libc::RUSAGE_CHILDREN));
        [user, system, others, others_system]
    }

    pub fn rewind(users: bool) {
        // SAFETY: these calls have no arguments, and aren't used by other threads
        unsafe { if users { libc::setpwent() } else { libc::setgrent() } }
    }

    /// The result of a call that returns -1 for an error.
    fn checked(n: i64) -> io::Result<i64> {
        if n == -1 { Err(io::Error::last_os_error()) } else { Ok(n) }
    }

    fn id(n: i64) -> io::Result<libc::pid_t> {
        libc::pid_t::try_from(n).map_err(|_| io::Error::from_raw_os_error(libc::ESRCH))
    }

    pub fn fork() -> io::Result<i64> {
        // SAFETY: the copy has only this thread. The others wait for this one, so they don't hold any locks.
        checked(unsafe { libc::fork() }.into())
    }

    pub fn wait(process: i64, flags: i32) -> io::Result<(i64, i32)> {
        let mut status = 0;
        // SAFETY: the status is written to the variable
        let done = checked(unsafe { libc::waitpid(id(process)?, &mut status, flags) }.into())?;
        Ok((done, status))
    }

    pub fn process_group(process: i64) -> io::Result<i64> {
        // SAFETY: this call has no pointers
        checked(unsafe { libc::getpgid(id(process)?) }.into())
    }

    pub fn set_process_group(process: i64, group: i64) -> io::Result<()> {
        // SAFETY: this call has no pointers
        checked(unsafe { libc::setpgid(id(process)?, id(group)?) }.into()).map(drop)
    }

    pub fn priority(which: i64, who: i64) -> io::Result<i64> {
        // SAFETY: this call has no pointers. (Every number may be a result, so errors aren't noticed.)
        Ok(unsafe { libc::getpriority(which as _, who as libc::id_t) }.into())
    }

    pub fn set_priority(which: i64, who: i64, priority: i64) -> io::Result<()> {
        // SAFETY: this call has no pointers
        checked(unsafe { libc::setpriority(which as _, who as libc::id_t, priority as libc::c_int) }.into()).map(drop)
    }

    #[cfg(not(target_os = "macos"))]
    use libc::getgroups;

    #[cfg(target_os = "macos")]
    unsafe extern "C" {
        /// All groups of the user. (The function with the usual name returns 16 at most.)
        #[link_name = "getgroups$DARWIN_EXTSN"]
        fn getgroups(size: libc::c_int, list: *mut libc::gid_t) -> libc::c_int;
    }

    pub fn identity() -> [Sv; 4] {
        // SAFETY: these calls have no arguments and can't fail
        let (user, effective, group, effective_group) =
            unsafe { (libc::getuid(), libc::geteuid(), libc::getgid(), libc::getegid()) };
        let groups = groups();
        let with_all = |first: libc::gid_t| {
            let all = std::iter::once(first).chain(groups.iter().copied());
            let list: Vec<Sv> = all.map(|g| Sv::Int(g.into())).collect();
            Sv::Str(Sv::join(" ", &list))
        };
        [Sv::Int(user.into()), Sv::Int(effective.into()), with_all(group), with_all(effective_group)]
    }

    pub fn umask(new: Option<i64>) -> i64 {
        // SAFETY: this call can't fail. (The value can only be read by setting it.)
        unsafe {
            let old = libc::umask(new.unwrap_or(0o77) as libc::mode_t);
            if new.is_none() {
                libc::umask(old);
            }
            old.into()
        }
    }

    pub fn send_signal(process: i64, signal: i32) -> io::Result<()> {
        let id = libc::pid_t::try_from(process).map_err(|_| io::Error::from_raw_os_error(libc::ESRCH))?;
        // SAFETY: this call has no pointers
        if unsafe { libc::kill(id, signal) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }
}

#[cfg(not(unix))]
mod sys {
    use super::{Sv, UserKey};
    use std::io;

    pub static OWN_ERRORS: &[(&str, i32)] = &[];

    pub static ERRORS: &[(&str, i32)] = &[
        ("EPERM", 1), ("ENOENT", 2), ("ESRCH", 3), ("EINTR", 4), ("EIO", 5), ("ENXIO", 6), ("E2BIG", 7),
        ("ENOEXEC", 8), ("EBADF", 9), ("ECHILD", 10), ("EAGAIN", 11), ("ENOMEM", 12), ("EACCES", 13),
        ("EFAULT", 14), ("EBUSY", 16), ("EEXIST", 17), ("EXDEV", 18), ("ENODEV", 19), ("ENOTDIR", 20),
        ("EISDIR", 21), ("EINVAL", 22), ("ENFILE", 23), ("EMFILE", 24), ("ENOTTY", 25), ("EFBIG", 27),
        ("ENOSPC", 28), ("ESPIPE", 29), ("EROFS", 30), ("EMLINK", 31), ("EPIPE", 32), ("EDOM", 33),
        ("ERANGE", 34), ("EDEADLK", 36), ("ENAMETOOLONG", 38), ("ENOLCK", 39), ("ENOSYS", 40),
        ("ENOTEMPTY", 41), ("EILSEQ", 42),
    ];

    pub static OPEN_FLAGS: &[(&str, i32)] = &[
        ("O_RDONLY", 0), ("O_WRONLY", 1), ("O_RDWR", 2), ("O_APPEND", 8), ("O_CREAT", 256), ("O_TRUNC", 512),
        ("O_EXCL", 1024), ("O_BINARY", 32768),
    ];

    pub static FILE_MODES: &[(&str, i32)] = &[
        ("S_IFREG", 32768), ("S_IFDIR", 16384), ("S_IFCHR", 8192), ("S_IREAD", 256), ("S_IWRITE", 128),
        ("S_IEXEC", 64),
    ];

    pub static SIGNALS: &[(&str, i32)] = &[("ZERO", 0), ("INT", 2), ("KILL", 9), ("TERM", 15)];

    pub fn user(_: &UserKey) -> Option<Vec<Sv>> {
        None
    }

    pub fn group(_: &UserKey) -> Option<Vec<Sv>> {
        None
    }

    pub fn times() -> [f64; 4] {
        [0.0; 4]
    }

    pub fn rewind(_: bool) {}

    fn unsupported<T>() -> io::Result<T> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn fork() -> io::Result<i64> {
        unsupported()
    }

    pub fn wait(_: i64, _: i32) -> io::Result<(i64, i32)> {
        unsupported()
    }

    pub fn process_group(_: i64) -> io::Result<i64> {
        unsupported()
    }

    pub fn set_process_group(_: i64, _: i64) -> io::Result<()> {
        unsupported()
    }

    pub fn priority(_: i64, _: i64) -> io::Result<i64> {
        unsupported()
    }

    pub fn set_priority(_: i64, _: i64, _: i64) -> io::Result<()> {
        unsupported()
    }

    pub fn identity() -> [Sv; 4] {
        [Sv::Int(0), Sv::Int(0), Sv::str("0 0"), Sv::str("0 0")]
    }

    pub fn umask(_: Option<i64>) -> i64 {
        0
    }

    pub fn send_signal(_: i64, _: i32) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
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
