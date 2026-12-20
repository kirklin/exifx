// SPDX-License-Identifier: GPL-3.0-or-later
//! Dates and times: `localtime`, `gmtime`, `Time::Local` and `POSIX::strftime`.

use super::PStr;

/// Broken-down time, as returned by `localtime`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tm {
    pub sec: i64,
    pub min: i64,
    pub hour: i64,
    pub mday: i64,
    /// Month (0-11)
    pub mon: i64,
    /// Year, less 1900
    pub year: i64,
    /// Day of the week (0 is Sunday)
    pub wday: i64,
    /// Day of the year (0-365)
    pub yday: i64,
    pub isdst: bool,
}

/// `gmtime($time)`
pub fn gmtime(time: i64) -> Tm {
    let _ = time;
    Tm::default() // TODO(port)
}

/// `localtime($time)`
pub fn localtime(time: i64) -> Tm {
    let _ = time;
    Tm::default() // TODO(port)
}

/// `Time::Local::timegm($sec, $min, $hour, $mday, $mon, $year)`: `None` if a value is out
/// of range. The year may be given in full or less 1900, as for the Perl function.
pub fn timegm(sec: i64, min: i64, hour: i64, mday: i64, mon: i64, year: i64) -> Option<i64> {
    let _ = (sec, min, hour, mday, mon, year);
    None // TODO(port)
}

/// `Time::Local::timelocal(...)`
pub fn timelocal(sec: i64, min: i64, hour: i64, mday: i64, mon: i64, year: i64) -> Option<i64> {
    let _ = (sec, min, hour, mday, mon, year);
    None // TODO(port)
}

/// `POSIX::strftime($format, ...)`
pub fn strftime(format: &[u8], tm: &Tm) -> PStr {
    let _ = tm;
    format.into() // TODO(port)
}

/// `$ENV{TZ} = $tz; tzset()`
pub fn set_tz(tz: &str) {
    let _ = tz; // TODO(port)
}

/// `Time::HiRes::time()`: seconds since 1970.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}
