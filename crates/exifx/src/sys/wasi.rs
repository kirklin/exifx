// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of the system for WebAssembly (`wasm32-wasip1`). WASI has files and a clock, but no users, access rights,
//! signals or other programs, and its C library doesn't know any time zones.

/// Errors have other numbers here than in all other C libraries. The program uses those of the others.
pub mod errors {
    /// Numbers in WASI of the errors 1 to 34.
    const NUMBERS: [u8; 34] = [
        63, 44, 71, 27, 29, 60, 1, 45, 8, 12, 6, 48, 2, 21, 0, 10, 20, 75, 43, 54, 31, 28, 41, 33, 59, 74, 22, 51, 70, 69, 34,
        64, 18, 68,
    ];
    /// This is added to the numbers of other errors.
    const OTHERS: i32 = 100;

    /// The usual number of an error of WASI.
    pub fn usual(number: i32) -> i32 {
        match NUMBERS.iter().position(|&n| i32::from(n) == number) {
            Some(i) if number != 0 => i as i32 + 1,
            _ => number + OTHERS,
        }
    }

    /// The number in WASI of a usual error.
    pub fn of_system(number: i32) -> i32 {
        let i = usize::try_from(number - 1).ok();
        i.and_then(|i| NUMBERS.get(i)).map_or(number - OTHERS, |&n| n.into())
    }
}

/// Closing files, instead of the function of the C library.
mod closing {
    #[link(wasm_import_module = "wasi_snapshot_preview1")]
    unsafe extern "C" {
        fn fd_close(fd: i32) -> i32;
    }

    /// The standard streams stay open. WASI can't make another handle for the same file, so each [`std::fs::File`] for
    /// one of them has the only one. If it was closed, the next file would get its number, and what is printed would be
    /// written to that file.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn close(fd: i32) -> i32 {
        // SAFETY: this only closes a file, as the function of the C library does
        if (0..=2).contains(&fd) || unsafe { fd_close(fd) } == 0 { 0 } else { -1 }
    }
}

pub mod stat {
    use super::super::stat::{Rights, Stat, DIRECTORY, KIND};
    use std::ffi::CString;
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::wasi::ffi::OsStrExt;
    use std::path::Path;

    fn c_name(name: &Path) -> io::Result<CString> {
        Ok(CString::new(name.as_os_str().as_bytes())?)
    }

    fn check(result: libc::c_int) -> io::Result<()> {
        if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    /// Call a function that fills in the structure if it returns 0.
    fn info(get: impl FnOnce(*mut libc::stat) -> libc::c_int) -> io::Result<Stat> {
        // SAFETY: all fields may be zero
        let mut s: libc::stat = unsafe { std::mem::zeroed() };
        check(get(&raw mut s))?;
        let seconds = |t: libc::timespec| t.tv_sec as f64;
        Ok(Stat {
            dev: s.st_dev as i64,
            ino: s.st_ino as i64,
            // (there are no access rights)
            mode: s.st_mode | if s.st_mode & KIND == DIRECTORY { 0o755 } else { 0o644 },
            nlink: s.st_nlink as i64,
            size: s.st_size,
            atime: seconds(s.st_atim),
            mtime: seconds(s.st_mtim),
            ctime: seconds(s.st_ctim),
            ..Stat::default()
        })
    }

    pub fn stat(name: &Path) -> io::Result<Stat> {
        let name = c_name(name)?;
        // SAFETY: the name is a valid C string
        info(|s| unsafe { libc::stat(name.as_ptr(), s) })
    }

    pub fn lstat(name: &Path) -> io::Result<Stat> {
        let name = c_name(name)?;
        // SAFETY: the name is a valid C string
        info(|s| unsafe { libc::lstat(name.as_ptr(), s) })
    }

    pub fn fstat(file: &File) -> io::Result<Stat> {
        // SAFETY: the file is open
        info(|s| unsafe { libc::fstat(file.as_raw_fd(), s) })
    }

    pub(in crate::sys) fn rights_of_user(_: &Stat) -> Rights {
        Rights::All
    }

    pub fn is_owner(_: &Stat) -> bool {
        true
    }

    pub fn chmod(_: &Path, _: u32) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn fchmod(_: &File, _: u32) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn chown(_: &Path, _: Option<u32>, _: Option<u32>) -> io::Result<()> {
        Ok(())
    }

    pub fn fchown(_: &File, _: Option<u32>, _: Option<u32>) -> io::Result<()> {
        Ok(())
    }

    /// Call a function with two times, or with a null pointer for the current time.
    fn with_times(times: Option<(i64, i64)>, set: impl FnOnce(*const libc::timespec) -> i32) -> io::Result<()> {
        let list = times.map(|(a, m)| [a, m].map(|t| libc::timespec { tv_sec: t, tv_nsec: 0 }));
        check(set(list.as_ref().map_or(std::ptr::null(), |l| l.as_ptr())))
    }

    pub fn utime(name: &Path, times: Option<(i64, i64)>) -> io::Result<()> {
        let name = c_name(name)?;
        // SAFETY: the name is a valid C string, and the pointer is null or points to two times
        with_times(times, |t| unsafe { libc::utimensat(libc::AT_FDCWD, name.as_ptr(), t, 0) })
    }

    pub fn futimes(file: &File, times: Option<(i64, i64)>) -> io::Result<()> {
        // SAFETY: the file is open, and the pointer is null or points to two times
        with_times(times, |t| unsafe { libc::futimens(file.as_raw_fd(), t) })
    }
}

/// Local time, with the rules in `/usr/share/zoneinfo` for the zone in the environment variable `TZ`. It is UTC if there is
/// no such file.
pub mod time {
    use super::super::time::{gmtime, now, timegm, Tm};
    use std::cell::RefCell;
    use std::ffi::{CStr, CString};
    use std::rc::Rc;

    /// What applies from a certain time on.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Rule {
        /// Difference to UTC in seconds
        offset: i32,
        isdst: bool,
        name: CString,
    }

    #[derive(Debug)]
    struct Zone {
        /// The first one also applies before its time.
        changes: Vec<(i64, Rule)>,
    }

    thread_local! {
        static ZONE: RefCell<Option<Rc<Zone>>> = const { RefCell::new(None) };
    }

    impl Zone {
        fn utc() -> Zone {
            Zone { changes: vec![(0, Rule { offset: 0, isdst: false, name: c"UTC".into() })] }
        }

        /// The zone in the environment.
        fn current() -> Rc<Zone> {
            ZONE.with_borrow_mut(|zone| {
                let load = || {
                    let name = std::env::var("TZ").ok()?;
                    let name = name.strip_prefix(':').unwrap_or(&name);
                    Zone::parse(&std::fs::read(format!("/usr/share/zoneinfo/{name}")).ok()?)
                };
                zone.get_or_insert_with(|| Rc::new(load().unwrap_or_else(Zone::utc))).clone()
            })
        }

        /// Read a file of the time zone database (RFC 9636). The rule for later times at its end isn't used.
        fn parse(data: &[u8]) -> Option<Zone> {
            /// Numbers of items: UT and standard flags, leap seconds, changes, rules, and characters of names
            fn counts(header: &[u8]) -> Option<[usize; 6]> {
                let numbers = header.strip_prefix(b"TZif")?.get(16..40)?;
                Some(std::array::from_fn(|i| u32::from_be_bytes(numbers[4 * i..][..4].try_into().unwrap()) as usize))
            }
            const HEADER: usize = 44;
            let [ut, standard, leap, times, rules, chars] = counts(data)?;
            // (the first part of the file has times with 32 bits)
            let second = HEADER + 5 * times + 6 * rules + chars + 8 * leap + standard + ut;
            let data = data.get(second..)?;
            let [_, _, _, times, rules, chars] = counts(data)?;
            let (starts, rest) = data.get(HEADER..)?.split_at_checked(8 * times)?;
            let (indexes, rest) = rest.split_at_checked(times)?;
            let (rules, rest) = rest.split_at_checked(6 * rules)?;
            let names = rest.get(..chars)?;
            let rule = |i: usize| {
                let r = rules.get(6 * i..)?.first_chunk::<6>()?;
                let name = CStr::from_bytes_until_nul(names.get(usize::from(r[5])..)?).ok()?;
                Some(Rule { offset: i32::from_be_bytes(*r.first_chunk()?), isdst: r[4] != 0, name: name.into() })
            };
            // (the first rule is for the time before all changes)
            let mut changes = vec![(i64::MIN, rule(0)?)];
            for (start, &i) in starts.as_chunks().0.iter().zip(indexes) {
                changes.push((i64::from_be_bytes(*start), rule(i.into())?));
            }
            Some(Zone { changes })
        }

        fn at(&self, time: i64) -> &Rule {
            let next = self.changes.partition_point(|(start, _)| *start <= time);
            &self.changes[next.saturating_sub(1)].1
        }
    }

    pub fn localtime(time: i64) -> Option<Tm> {
        let zone = Zone::current();
        let rule = zone.at(time);
        Some(Tm { isdst: rule.isdst, ..gmtime(time + i64::from(rule.offset)) })
    }

    /// Broken-down time for the C library.
    pub struct Time(libc::tm, #[expect(dead_code, reason = "owns the name of the zone")] Rule);

    impl Time {
        /// Set the values, and the time zone that is in effect at this time.
        pub fn new(t: &[i32; 9]) -> Time {
            let zone = Zone::current();
            let utc = timegm([t[0], t[1], t[2], t[3], t[4], t[5] + 1900].map(i64::from)).ok();
            let time = utc.map_or_else(
                || now() as i64,
                |utc| {
                    let utc = utc.to_int();
                    let guess = utc - i64::from(zone.at(utc).offset);
                    utc - i64::from(zone.at(guess).offset)
                },
            );
            let rule = zone.at(time).clone();
            let tm = libc::tm {
                tm_sec: t[0],
                tm_min: t[1],
                tm_hour: t[2],
                tm_mday: t[3],
                tm_mon: t[4],
                tm_year: t[5],
                tm_wday: t[6],
                tm_yday: t[7],
                tm_isdst: rule.isdst.into(),
                __tm_gmtoff: rule.offset,
                __tm_zone: rule.name.as_ptr(),
                __tm_nsec: 0,
            };
            Time(tm, rule)
        }

        /// `strftime()`: returns the length of the result.
        pub fn strftime(&self, format: &CStr, buf: &mut [u8]) -> usize {
            // SAFETY: the function writes as many bytes at most as there are, and the other pointers are valid.
            unsafe { libc::strftime(buf.as_mut_ptr().cast(), buf.len(), format.as_ptr(), &raw const self.0) }
        }
    }

    pub fn set_tz(tz: Option<&CStr>) {
        // SAFETY: there is only one thread
        unsafe {
            match tz.and_then(|tz| tz.to_str().ok()) {
                Some(tz) => std::env::set_var("TZ", tz),
                None => std::env::remove_var("TZ"),
            }
        }
        ZONE.set(None);
    }
}

/// There are no signals.
pub mod signals {
    use crate::value::Str;

    pub fn ignore_during<R>(f: impl FnOnce() -> R) -> R {
        f()
    }

    pub fn interruptible<R>(f: impl FnOnce() -> R) -> R {
        f()
    }

    pub fn wait(time: std::time::Duration) {
        std::thread::sleep(time);
    }

    pub fn set_name(_: usize, _: Option<&Str>) {}

    pub struct Critical(());

    impl Critical {
        pub fn begin() -> Critical {
            Critical(())
        }
    }
}
