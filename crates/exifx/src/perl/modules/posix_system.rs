// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of the operating system for the module `POSIX`. They return -1 after an error, like those of C.

use crate::perl::system as process;

pub use sys::*;

/// `times`: the time since some moment in the past, and the time that this process has used, in 1/100 seconds: by the
/// user, by the system, and the same for the processes that it has started.
pub fn times() -> [i64; 5] {
    let ticks = |seconds: f64| (seconds * 100.0) as i64;
    let [user, system, others, others_system] = process::times();
    [ticks(elapsed()), ticks(user), ticks(system), ticks(others), ticks(others_system)]
}

/// `clock`: the processor time in microseconds.
pub fn clock() -> i64 {
    let [user, system, ..] = process::times();
    ((user + system) * 1e6) as i64
}

#[cfg(unix)]
mod sys {
    use crate::perl::PStr;
    use std::ffi::{c_char, c_int, CStr, CString};

    /// The members of `struct tm`. The library gets the time zone from the environment.
    fn tm(t: &[i64; 9]) -> libc::tm {
        let n = |i: usize| t[i] as c_int;
        // SAFETY: all members are numbers or pointers, for which 0 is a valid value
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        (tm.tm_sec, tm.tm_min, tm.tm_hour, tm.tm_mday, tm.tm_mon) = (n(0), n(1), n(2), n(3), n(4));
        (tm.tm_year, tm.tm_wday, tm.tm_yday, tm.tm_isdst) = (n(5), n(6), n(7), n(8));
        tm
    }

    pub fn mktime(t: &[i64; 9]) -> i64 {
        // SAFETY: the function changes only the structure
        unsafe { libc::mktime(&mut tm(t)) }
    }

    /// The text for a time, which is normalized first.
    pub fn asctime(t: &[i64; 9]) -> Option<PStr> {
        let mut tm = tm(t);
        // SAFETY: the function changes only the structure
        let time = unsafe { libc::timegm(&mut tm) };
        if time == -1 && tm.tm_year != 69 {
            return None;
        }
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] =
            ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let day = DAYS.get(tm.tm_wday as usize).copied().unwrap_or("???");
        let month = MONTHS.get(tm.tm_mon as usize).copied().unwrap_or("???");
        let year = i64::from(tm.tm_year) + 1900;
        let (hour, min, sec) = (tm.tm_hour, tm.tm_min, tm.tm_sec);
        Some(format!("{day} {month} {:>2} {hour:02}:{min:02}:{sec:02} {year}\n", tm.tm_mday).into())
    }

    unsafe extern "C" {
        static tzname: [*const c_char; 2];
        fn tzset();
    }

    /// The names of the local time zone, without and with daylight saving time.
    pub fn zone_names() -> [PStr; 2] {
        // SAFETY: the library sets both pointers to texts that end with a NUL
        unsafe {
            tzset();
            [0, 1].map(|i| CStr::from_ptr(tzname[i]).to_bytes().into())
        }
    }

    /// Seconds since some moment in the past.
    pub fn elapsed() -> f64 {
        // SAFETY: the function fills the structure
        unsafe {
            let mut t: libc::timespec = std::mem::zeroed();
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t);
            t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
        }
    }

    pub fn exit_now(status: i32) -> ! {
        // SAFETY: this ends the process
        unsafe { libc::_exit(status) }
    }

    /// A name for the C library, where it ends at the first NUL.
    fn name(s: &[u8]) -> CString {
        CString::new(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]).unwrap_or_default()
    }

    /// System calls that only have numbers and names as arguments.
    macro_rules! calls {
        ($( $f:ident($($a:ident: $t:ty),*) = $call:expr; )*) => {
            $( pub fn $f($($a: $t),*) -> i64 {
                // SAFETY: these functions only read their arguments, and names end with a NUL
                unsafe { $call as i64 }
            } )*
        };
    }

    calls! {
        access(file: &[u8], mode: i64) = libc::access(name(file).as_ptr(), mode as c_int);
        mkfifo(file: &[u8], mode: i64) = libc::mkfifo(name(file).as_ptr(), mode as libc::mode_t);
        close(fd: i64) = libc::close(fd as c_int);
        dup(fd: i64) = libc::dup(fd as c_int);
        dup2(from: i64, to: i64) = libc::dup2(from as c_int, to as c_int);
        open(file: &[u8], flags: i64, mode: i64) =
            libc::open(name(file).as_ptr(), flags as c_int, mode as libc::c_uint);
        lseek(fd: i64, offset: i64, whence: i64) = libc::lseek(fd as c_int, offset, whence as c_int);
        write(fd: i64, data: &[u8]) = libc::write(fd as c_int, data.as_ptr().cast(), data.len());
        pause() = libc::pause();
        set_group(id: i64) = libc::setgid(id as libc::gid_t);
        set_user(id: i64) = libc::setuid(id as libc::uid_t);
        set_process_group(process: i64, group: i64) = libc::setpgid(process as c_int, group as c_int);
        new_session() = libc::setsid();
        terminal_group(fd: i64) = libc::tcgetpgrp(fd as c_int);
        change_owner_of_link(file: &[u8], user: i64, group: i64) =
            libc::lchown(name(file).as_ptr(), user as libc::uid_t, group as libc::gid_t);
        sysconf(which: i64) = libc::sysconf(which as c_int);
        pathconf(file: &[u8], which: i64) = libc::pathconf(name(file).as_ptr(), which as c_int);
        fpathconf(fd: i64, which: i64) = libc::fpathconf(fd as c_int, which as c_int);
    }

    pub fn read(fd: i64, count: usize) -> Option<Vec<u8>> {
        let mut data = vec![0; count];
        // SAFETY: there is space for this number of bytes
        let n = unsafe { libc::read(fd as c_int, data.as_mut_ptr().cast(), count) };
        data.truncate(usize::try_from(n).ok()?);
        Some(data)
    }

    pub fn pipe() -> Option<[i64; 2]> {
        let mut ends = [0; 2];
        // SAFETY: the function writes two numbers
        let status = unsafe { libc::pipe(ends.as_mut_ptr()) };
        (status == 0).then(|| ends.map(i64::from))
    }

    /// Change the priority. Returns the new one.
    pub fn nice(n: i64) -> Option<i64> {
        // SAFETY: these functions only have numbers as arguments
        let new = unsafe {
            libc::nice(n as c_int);
            libc::getpriority(libc::PRIO_PROCESS, 0)
        };
        Some(new.into())
    }

    pub fn terminal_name(fd: i64) -> Option<PStr> {
        // SAFETY: the result is a text that ends with a NUL, or null
        unsafe {
            let name = libc::ttyname(fd as c_int);
            (!name.is_null()).then(|| CStr::from_ptr(name).to_bytes().into())
        }
    }

    /// `uname`: system, name of the computer, release, version and machine.
    pub fn uname() -> [PStr; 5] {
        // SAFETY: the function fills the structure with texts that end with a NUL
        unsafe {
            let mut u: libc::utsname = std::mem::zeroed();
            if libc::uname(&mut u) < 0 {
                return Default::default();
            }
            let text = |s: *const c_char| PStr::from(CStr::from_ptr(s).to_bytes());
            [
                text(u.sysname.as_ptr()),
                text(u.nodename.as_ptr()),
                text(u.release.as_ptr()),
                text(u.version.as_ptr()),
                text(u.machine.as_ptr()),
            ]
        }
    }
}

/// Most of these functions don't exist in Perl for Windows either.
#[cfg(not(unix))]
mod sys {
    use crate::engine::files::path;
    use crate::perl::{io, time, PStr};

    /// The number of seconds for a time that doesn't have to be normalized, without a time zone.
    fn seconds(t: &[i64; 9]) -> Option<i64> {
        let [sec, min, hour, day, month, year, ..] = *t;
        let year = 1900 + year + month.div_euclid(12);
        let start = time::timegm([0, 0, 0, 1, month.rem_euclid(12), year]).ok()?.to_int();
        Some(start + (day - 1) * 86400 + hour * 3600 + min * 60 + sec)
    }

    pub fn mktime(t: &[i64; 9]) -> i64 {
        let Some(utc) = seconds(t) else { return -1 };
        // the offset of local time at about this moment
        let offset = |t: i64| {
            let [sec, min, hour, day, month, year, ..] = time::localtime(t).to_array();
            time::timegm([sec, min, hour, day, month, year + 1900]).map_or(0, |v| v.to_int()) - t
        };
        utc - offset(utc - offset(utc))
    }

    pub fn asctime(t: &[i64; 9]) -> Option<PStr> {
        Some((time::gmtime(seconds(t)?).to_text() + "\n").into())
    }

    pub fn zone_names() -> [PStr; 2] {
        Default::default()
    }

    pub fn elapsed() -> f64 {
        time::now()
    }

    pub fn exit_now(status: i32) -> ! {
        std::process::exit(status)
    }

    fn unsupported() -> i64 {
        // (ENOSYS)
        io::set_errno(40);
        -1
    }

    macro_rules! missing {
        ($( $f:ident($($a:ty),*); )*) => {
            $( pub fn $f($(_: $a),*) -> i64 { unsupported() } )*
        };
    }

    missing! {
        mkfifo(&[u8], i64); close(i64); dup(i64); dup2(i64, i64); open(&[u8], i64, i64); lseek(i64, i64, i64);
        write(i64, &[u8]); pause(); set_group(i64); set_user(i64); set_process_group(i64, i64); new_session();
        terminal_group(i64); change_owner_of_link(&[u8], i64, i64); sysconf(i64); pathconf(&[u8], i64);
        fpathconf(i64, i64);
    }

    pub fn access(file: &[u8], mode: i64) -> i64 {
        match std::fs::metadata(path(&file.into())) {
            Ok(m) if mode & 2 == 0 || !m.permissions().readonly() => return 0,
            // (EACCES)
            Ok(_) => io::set_errno(13),
            Err(e) => io::set_error(&e),
        }
        -1
    }

    pub fn read(_: i64, _: usize) -> Option<Vec<u8>> {
        unsupported();
        None
    }

    pub fn pipe() -> Option<[i64; 2]> {
        unsupported();
        None
    }

    pub fn nice(_: i64) -> Option<i64> {
        unsupported();
        None
    }

    pub fn terminal_name(_: i64) -> Option<PStr> {
        None
    }

    pub fn uname() -> [PStr; 5] {
        let name = std::env::var_os("COMPUTERNAME").unwrap_or_default();
        let machine = if cfg!(target_arch = "x86_64") { "x86-64" } else { std::env::consts::ARCH };
        ["Windows NT".into(), name.as_encoded_bytes().into(), "".into(), "".into(), machine.into()]
    }
}
