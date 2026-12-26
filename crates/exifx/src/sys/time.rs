// SPDX-License-Identifier: GPL-3.0-or-later
//! Dates and times: `localtime`, `gmtime`, `Time::Local` and `POSIX::strftime`.
//!
//! The C library knows the rules of the time zones, and the names of days and months in the
//! language of the user. The rest is done here, the way Perl does it.

use crate::value::{num, Str, Value};
use crate::warnings::warn;
use std::ffi::CString;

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

impl Tm {
    /// The values in the order of the list that Perl returns.
    pub fn to_array(self) -> [i64; 9] {
        let isdst = i64::from(self.isdst);
        [self.sec, self.min, self.hour, self.mday, self.mon, self.year, self.wday, self.yday, isdst]
    }

    /// From a reference to such a list. Missing values are 0.
    pub fn from_value(list: &Value) -> Tm {
        let [sec, min, hour, mday, mon, year, wday, yday, isdst] = std::array::from_fn(|i| list.at(i).to_int());
        Tm { sec, min, hour, mday, mon, year, wday, yday, isdst: isdst != 0 }
    }

    /// Bring all values into their range, and calculate the day of the week and of the year.
    pub fn normalize(self) -> Tm {
        let mut t = self.to_array().map(|v| v as i32);
        normalize(&mut t);
        let [sec, min, hour, mday, mon, year, wday, yday, _] = t.map(i64::from);
        Tm { sec, min, hour, mday, mon, year, wday, yday, isdst: self.isdst }
    }

    /// What Perl returns in scalar context: "Thu Jan  1 00:00:00 1970".
    pub fn to_text(self) -> String {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] =
            ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let name = |names: &[&'static str], i: i64| usize::try_from(i).ok().and_then(|i| names.get(i).copied());
        format!(
            "{} {} {:2} {:02}:{:02}:{:02} {}",
            name(&DAYS, self.wday).unwrap_or(""),
            name(&MONTHS, self.mon).unwrap_or(""),
            self.mday,
            self.hour,
            self.min,
            self.sec,
            self.year + 1900
        )
    }
}

const DAY: i64 = 86400;

/// Times that Perl accepts: their year fits in 32 bits.
const TIME_RANGE: std::ops::RangeInclusive<i64> = -67_768_100_567_755_200..=67_767_976_233_316_800;

/// Times for which Perl uses the C library: from 2 January of the year 0 on, or from 1970 to 2038 on Windows. (With WASI,
/// only the changes of the time zones until 2037 are known.)
const SYSTEM_TIMES: std::ops::RangeInclusive<i64> = if cfg!(windows) {
    0..=0x7fff_ffff
} else if cfg!(target_os = "wasi") {
    -62_167_104_000..=0x7fff_ffff
} else {
    -62_167_104_000..=i64::MAX
};

/// `gmtime($time)`. If the time is out of range, for which Perl returns an empty list, all
/// values are 0.
pub fn gmtime(time: i64) -> Tm {
    checked_gmtime(time).unwrap_or_default()
}

/// `localtime($time)`. If the time is out of range, for which Perl returns an empty list, all
/// values are 0.
pub fn localtime(time: i64) -> Tm {
    checked_localtime(time).unwrap_or_default()
}

/// Same as [`gmtime`] for any value (or the current time), with the warnings that Perl gives
/// and `None` if it is out of range.
pub fn gmtime_value(time: Option<&Value>) -> Option<Tm> {
    any_time(time, "gmtime", checked_gmtime)
}

/// Same as [`localtime`] for any value (or the current time), with the warnings that Perl
/// gives and `None` if it is out of range.
pub fn localtime_value(time: Option<&Value>) -> Option<Tm> {
    any_time(time, "localtime", checked_localtime)
}

fn any_time(time: Option<&Value>, op: &str, f: fn(i64) -> Option<Tm>) -> Option<Tm> {
    let time = time.map_or_else(|| now().floor(), |t| num::to_num_warn(t, op));
    let tm = Some(time.floor()).filter(|t| t.is_finite()).and_then(|t| f(t as i64));
    if tm.is_none() {
        let text = if time.is_finite() { num::fmt_f(time, 0, false) } else { num::fmt_num(time) };
        warn(format!("{op}({text}) too {}\n", if time < 0.0 { "small" } else { "large" }));
        warn(format!("{op}({text}) failed\n"));
    }
    tm
}

fn checked_gmtime(time: i64) -> Option<Tm> {
    TIME_RANGE.contains(&time).then(|| {
        let (days, secs) = (time.div_euclid(DAY), time.rem_euclid(DAY));
        let (year, mon, mday) = date_of_day(days);
        Tm {
            sec: secs % 60,
            min: secs / 60 % 60,
            hour: secs / 3600,
            mday,
            mon,
            // (Perl stores it in 32 bits)
            year: i64::from((year - 1900) as i32),
            wday: (days + 4).rem_euclid(7),
            yday: days - first_day(year),
            isdst: false,
        }
    })
}

fn checked_localtime(time: i64) -> Option<Tm> {
    if !TIME_RANGE.contains(&time) {
        return None;
    }
    if SYSTEM_TIMES.contains(&time) {
        return sys::localtime(time);
    }
    in_safe_year(time, sys::localtime)
}

/// Local time from the rules of another year.
fn in_safe_year(time: i64, localtime: fn(i64) -> Option<Tm>) -> Option<Tm> {
    let year = date_of_day(time.div_euclid(DAY)).0;
    let safe = safe_year(year);
    let mut tm = localtime(time + (first_day(safe) - first_day(year)) * DAY)?;
    tm.year = i64::from((tm.year + year - safe) as i32);
    if tm.yday == 365 && !is_leap_year(tm.year + 1900) {
        tm.yday -= 1; // (31 December)
    }
    Some(tm)
}

/// The year whose rules Perl uses for other times: it is between 2010 and 2037 and has the
/// same calendar (`S_safe_year` in Perl's `time64.c`).
fn safe_year(year: i64) -> i64 {
    // The calendar repeats every 28 years, except when a century has no leap year
    let not_leap = |y: i64| y % 100 == 0 && y % 400 != 0;
    let diff = year - if year > 2000 { 2001 } else { 2000 };
    let mut cycle = year + 16 * (diff / 100 - diff / 400);
    if not_leap(year) {
        cycle += 11;
    }
    if not_leap(year - 1) {
        cycle += 17;
    }
    2010 + (cycle + 6).rem_euclid(28)
}

fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// Days from 1 January 1970 to 1 January of a year.
fn first_day(year: i64) -> i64 {
    let y = year - 1;
    365 * (year - 1970) + (y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400)) - 477
}

/// Year, month (0-11) and day of the month, from the number of days since 1970.
fn date_of_day(days: i64) -> (i64, i64, i64) {
    // years start in March here, so that the leap day is the last one
    let days = days + 719_468; // (since 1 March of the year 0)
    let era = days.div_euclid(146_097); // (400 years)
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let yday = day - (365 * year + year / 4 - year / 100);
    let month = (5 * yday + 2) / 153;
    let mday = yday - (153 * month + 2) / 5 + 1;
    let mon = (month + 2) % 12;
    (era * 400 + year + i64::from(mon < 2), mon, mday)
}

// ---- Time::Local ---------------------------------------------------------------

/// `Time::Local::timegm($sec, $min, $hour, $mday, $mon, $year)`. The error is the message for
/// a value that is out of range.
///
/// Years from 1000 on are taken as they are. Years below 100 are in the 100 years around
/// now, and others count from 1900.
pub fn timegm<T: Into<Value>>(time: [T; 6]) -> Result<Value, Str> {
    let [sec, min, hour, mday, mon, year] = &time.map(Into::into);
    let year = full_year(num::to_iv(year)) - 1900;
    let check = |name: &str, v: &Value, range: &str, ok: bool| match ok {
        true => Ok(()),
        false => Err(Str::from(format!("{name} '{}' out of range {range}", v.to_text()))),
    };
    let month = num::to_iv(mon);
    let days = match month {
        1 => 28 + i64::from(is_leap_year(year + 1900)),
        3 | 5 | 8 | 10 => 30,
        _ => 31,
    };
    let within = |v: &Value, min: i64, max: i64| (min as f64..=max as f64).contains(&v.to_num());
    check("Month", mon, "0..11", within(mon, 0, 11))?;
    check("Day", mday, &format!("1..{days}"), within(mday, 1, days))?;
    check("Hour", hour, "0..23", within(hour, 0, 23))?;
    check("Minute", min, "0..59", within(min, 0, 59))?;
    // (a leap second is an error, but not a fraction after 59)
    check("Second", sec, "0..59", (0.0..60.0).contains(&sec.to_num()))?;
    let day = num::add(mday, &Value::Int(days_before_month(month, year)));
    let max = 365i64 << 31;
    if day.to_num().abs() >= max as f64 {
        let mut msg = String::new();
        if day.to_num() > max as f64 {
            msg = format!("Day too big - {} > {max}\n", day.to_text());
        }
        let list: Vec<String> = [sec, min, hour, mday, mon].iter().map(|v| v.to_text().to_string()).collect();
        return Err(format!("{msg}Cannot handle date ({}, {})", list.join(", "), year + 1900).into());
    }
    Ok(total_seconds(sec, min, hour, &day))
}

/// Interpret a year with less than four digits, as `Time::Local` does.
fn full_year(year: i64) -> i64 {
    match year {
        1000.. => year,
        0..=99 => {
            // the 50 years before now, and the following ones
            let this_year = localtime(now() as i64).year;
            let last = (this_year + 50) % 100;
            let next_century = this_year - this_year % 100 + if last < 50 { 100 } else { 0 };
            1900 + year + if year > last { next_century - 100 } else { next_century }
        }
        _ => year + 1900,
    }
}

/// What has to be added to the day of the month to get the number of days since 1970. The
/// year is relative to 1900.
fn days_before_month(month: i64, year: i64) -> i64 {
    let month = (month + 10) % 12; // (the year starts in March)
    let year = year + 1900 - month / 10;
    let first = 365 * year + year / 4 - year / 100 + year / 400;
    first + (month * 306 + 5) / 10 - 719_469
}

fn total_seconds(sec: &Value, min: &Value, hour: &Value, day: &Value) -> Value {
    let mul = |v: &Value, n: i64| num::mul(&Value::Int(n), v);
    let sum = num::add(sec, &mul(min, 60));
    num::add(&num::add(&sum, &mul(hour, 3600)), &mul(day, DAY))
}

/// `Time::Local::timelocal($sec, $min, $hour, $mday, $mon, $year)`: the same as [`timegm`] for
/// a local time.
pub fn timelocal<T: Into<Value>>(time: [T; 6]) -> Result<Value, Str> {
    let time = time.map(Into::into);
    // the local time at a given time, as if it was UTC
    let local = |t: &Value| {
        let tm = localtime(num::to_iv(t));
        let day = Value::Int(tm.mday + days_before_month(tm.mon, tm.year));
        total_seconds(&Value::Int(tm.sec), &Value::Int(tm.min), &Value::Int(tm.hour), &day)
    };
    let hour = Value::Int(3600);
    let reference = timegm(time.clone())?;
    let local_reference = local(&reference);
    let zone_offset = num::sub(&local_reference, &reference);
    if zone_offset.to_num() == 0.0 {
        return Ok(local_reference);
    }
    // adjust for the time zone
    let result = num::sub(&reference, &zone_offset);
    // Are we close to a change of daylight saving time?
    let dst_offset = num::sub(&reference, &local(&result));
    // Is this the second hour after a change where the time moves backward?
    if dst_offset.to_num() == 0.0 {
        let earlier = num::sub(&result, &hour);
        if num::sub(&num::sub(&reference, &hour), &local(&earlier)).to_num() < 0.0 {
            return Ok(earlier);
        }
    }
    let result = num::add(&result, &dst_offset);
    if dst_offset.to_num() > 0.0 {
        return Ok(result);
    }
    // If the time doesn't exist, because it was skipped in a forward change, the adjustment was
    // wrong.
    let tm = localtime(num::to_iv(&result));
    if [tm.sec, tm.min, tm.hour].iter().zip(&time).any(|(&v, t)| v as f64 != t.to_num()) {
        return Ok(num::sub(&result, &dst_offset));
    }
    Ok(result)
}

// ---- strftime ------------------------------------------------------------------

/// `POSIX::strftime($format, $sec, $min, $hour, $mday, $mon, $year, $wday, $yday, $isdst)`.
/// The last three may be missing.
///
/// What the formats do depends on the system, and the names of days and months on the
/// locale. Values out of range are carried over to the next larger unit.
pub fn strftime(format: &[u8], tm: &[i64]) -> Str {
    let mut t = [-1; 9];
    for (to, &v) in t.iter_mut().zip(tm) {
        *to = v as i32;
    }
    normalize(&mut t);
    // (a string ends at the first null in C)
    let format: Vec<u8> = format.iter().copied().take_while(|&b| b != 0).collect();
    #[cfg(windows)]
    let format = with_known_codes(&format, &t, || sys::Time::new(&t).offset());
    #[cfg(windows)]
    let t = [t[0].min(59), t[1], t[2], t[3], t[4], t[5], t[6], t[7], t[8]];
    let time = sys::Time::new(&t);
    let Ok(format) = CString::new(format) else { return Str::EMPTY };
    let len = format.as_bytes().len();
    if len == 0 {
        return Str::EMPTY;
    }
    // The function returns 0 if the buffer is too small, but also if the result is empty. Perl
    // gives up at some point.
    let mut size = 64;
    loop {
        let mut buf = vec![0; size];
        let n = time.strftime(&format, &mut buf);
        if n > 0 && n < size {
            buf.truncate(n);
            return buf.into();
        }
        if size > 64 && size > 100 * len {
            return Str::EMPTY;
        }
        size = if size == 64 { 64 + len } else { 2 * size };
    }
}

/// Replace the codes of a format that the library doesn't know which Perl uses on Windows: it gives an empty text if there
/// is one of them, and for leap seconds. The result is that of other systems. `offset` returns the difference to UTC in
/// minutes.
#[cfg(any(windows, test))]
fn with_known_codes(format: &[u8], t: &[i32; 9], offset: impl Fn() -> i64) -> Vec<u8> {
    let &[second, _, _, mday, _, year, wday, yday, _] = t;
    let second = if second > 59 { second.to_string() } else { "%S".into() };
    let year = i64::from(year) + 1900;
    // days since Monday, and the week of this year or one of its neighbours that has the Thursday of these days
    let since_monday = i64::from(wday + 6) % 7;
    let thursday = i64::from(yday) - since_monday + 3;
    let days = |year| 365 + i64::from(is_leap_year(year));
    let (iso_year, day) = match thursday {
        ..0 => (year - 1, thursday + days(year - 1)),
        d if d >= days(year) => (year + 1, d - days(year)),
        d => (year, d),
    };
    let mut out = Vec::new();
    let mut rest = format.iter();
    while let Some(&b) = rest.next() {
        let code = if b == b'%' { rest.next() } else { None };
        let text = match code {
            None => {
                out.push(b);
                continue;
            }
            Some(b'C') => format!("{:02}", year / 100),
            Some(b'D') => "%m/%d/%y".into(),
            Some(b'e') => format!("{mday:2}"),
            Some(b'F') => "%Y-%m-%d".into(),
            Some(b'G') => format!("{iso_year:04}"),
            Some(b'g') => format!("{:02}", iso_year % 100),
            Some(b'h') => "%b".into(),
            Some(b'n') => "\n".into(),
            Some(b'R') => "%H:%M".into(),
            Some(b'r') => format!("%I:%M:{second} %p"),
            Some(b'S') => second.clone(),
            Some(b'T') => format!("%H:%M:{second}"),
            Some(b't') => "\t".into(),
            Some(b'u') => (since_monday + 1).to_string(),
            Some(b'V') => format!("{:02}", day / 7 + 1),
            Some(b'z') => {
                let offset = offset();
                let sign = if offset < 0 { '-' } else { '+' };
                format!("{sign}{:02}{:02}", offset.abs() / 60, offset.abs() % 60)
            }
            Some(&code) => {
                out.extend([b, code]);
                continue;
            }
        };
        out.extend(text.bytes());
    }
    out
}

/// Call [`strftime`] with the arguments of the Perl function.
pub fn strftime_values(args: &[Value]) -> Result<Str, Str> {
    if !(7..=10).contains(&args.len()) {
        return Err("Usage: POSIX::strftime(fmt, sec, min, hour, mday, mon, year, wday = -1, yday = -1, \
                    isdst = -1)"
            .into());
    }
    let tm: Vec<i64> = args[1..].iter().map(|v| num::to_iv(&num::numify_warn(v, "subroutine entry"))).collect();
    Ok(strftime(&args[0].to_str(), &tm))
}

/// Bring the values of a broken-down time into their range, and calculate the day of the week
/// and the day of the year (`mini_mktime` in Perl's `util.c`).
fn normalize(t: &mut [i32; 9]) {
    const DAYS_PER_YEAR: i64 = 365;
    const DAYS_PER_4_YEARS: i64 = 4 * DAYS_PER_YEAR + 1;
    const DAYS_PER_CENTURY: i64 = 25 * DAYS_PER_4_YEARS - 1;
    const DAYS_PER_400_YEARS: i64 = 4 * DAYS_PER_CENTURY + 1;
    // days before a month, if they are counted from March (which is month 4)
    let month_to_days = |m: i64| m * 153 / 5;
    let year_adjust = 4 * 153 / 5 + 1;
    // the calculations are done with 32 bits
    let wrap = |v: i64| i64::from(v as i32);

    let [sec, min, hour, mday, mon, year, ..] = t.map(i64::from);
    let mut year = wrap(1900 + year);
    let mut month = mon + 2;
    if mon < 2 {
        month += 12;
        year -= 1;
    }
    let mut yday = DAYS_PER_YEAR * year + year / 4 - year / 100 + year / 400;
    yday = wrap(yday + month_to_days(month) + mday);
    // allow a leap second, but nothing else that is out of range
    let (mut sec, mut secs) = if (0..=60).contains(&sec) { (sec, 0) } else { (0, sec) };
    secs = wrap(secs + 60 * min + 3600 * hour);
    yday = wrap(yday + secs.div_euclid(DAY));
    secs = secs.rem_euclid(DAY);
    sec += secs % 60;

    // Find the year. The number of days is too high by 428 here. To recognize 29 February, it
    // is only reduced by 123.
    let day = yday;
    yday = wrap(yday - year_adjust);
    year = yday / DAYS_PER_400_YEARS * 400;
    yday %= DAYS_PER_400_YEARS;
    let odd_century = yday / DAYS_PER_CENTURY;
    year += odd_century * 100;
    yday %= DAYS_PER_CENTURY;
    year += yday / DAYS_PER_4_YEARS * 4;
    yday %= DAYS_PER_4_YEARS;
    let odd_year = yday / DAYS_PER_YEAR;
    year += odd_year;
    yday %= DAYS_PER_YEAR;
    let mut mday;
    if yday == 0 && (odd_century == 4 || odd_year == 4) {
        month = 1; // 29 February
        mday = 29;
    } else {
        mday = yday + year_adjust;
        month = mday * 5 / 153;
        mday -= month_to_days(month);
        if month > 13 {
            month -= 14;
            year += 1;
        } else {
            month -= 2;
        }
    }
    if mday == 0 {
        mday = 31;
        month -= 1;
    }
    let before = year - 1;
    let first = before * DAYS_PER_YEAR + before / 4 - before / 100 + before / 400 + month_to_days(14) + 1;
    let isdst = t[8];
    *t = [sec, secs / 60 % 60, secs / 3600, mday, month, year - 1900, (day + 6) % 7, day - first, 0].map(|v| v as i32);
    t[8] = isdst;
}

/// Set the time zone of this process (`$ENV{TZ} = $tz; POSIX::tzset()`).
pub fn set_tz(tz: &str) {
    if let Ok(tz) = CString::new(tz) {
        sys::set_tz(Some(&tz));
    }
}

/// Use the time zone of the system again (`delete $ENV{TZ}`).
pub fn forget_tz() {
    sys::set_tz(None);
}

/// `Time::HiRes::time()`: seconds since 1970.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

// ---- the C library -------------------------------------------------------------

#[cfg(target_os = "wasi")]
use super::wasi::time as sys;

#[cfg(unix)]
mod sys {
    use super::Tm;
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::sync::OnceLock;

    /// `localtime_r()`
    pub fn localtime(time: i64) -> Option<Tm> {
        let time = time as libc::time_t;
        // SAFETY: both pointers are valid, and all fields of the structure may be zero.
        let t = unsafe {
            let mut t: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&raw const time, &raw mut t).is_null() {
                return None;
            }
            t
        };
        Some(Tm {
            sec: t.tm_sec.into(),
            min: t.tm_min.into(),
            hour: t.tm_hour.into(),
            mday: t.tm_mday.into(),
            mon: t.tm_mon.into(),
            year: t.tm_year.into(),
            wday: t.tm_wday.into(),
            yday: t.tm_yday.into(),
            isdst: t.tm_isdst > 0,
        })
    }

    /// Broken-down time for the C library.
    pub struct Time(libc::tm);

    impl Time {
        /// Set the values, and the time zone that is in effect at this time.
        pub fn new(t: &[i32; 9]) -> Time {
            let set = |tm: &mut libc::tm| {
                [tm.tm_sec, tm.tm_min, tm.tm_hour, tm.tm_mday, tm.tm_mon] = [t[0], t[1], t[2], t[3], t[4]];
                [tm.tm_year, tm.tm_wday, tm.tm_yday, tm.tm_isdst] = [t[5], t[6], t[7], t[8]];
            };
            let now = super::now() as libc::time_t;
            // SAFETY: all fields of the structure may be zero, and the pointers are valid.
            let mut tm = unsafe {
                let mut tm: libc::tm = std::mem::zeroed();
                // (the zone at the current time is left if mktime() fails)
                libc::localtime_r(&raw const now, &raw mut tm);
                set(&mut tm);
                libc::mktime(&raw mut tm);
                tm
            };
            // mktime() has changed all values, but only the time zone is wanted
            set(&mut tm);
            Time(tm)
        }

        /// `strftime()` in the locale of the user: returns the length of the result.
        pub fn strftime(&self, format: &CStr, buf: &mut [u8]) -> usize {
            let locale = user_locale();
            let (out, size) = (buf.as_mut_ptr().cast(), buf.len());
            // SAFETY: the function writes `size` bytes at most, and the other pointers are valid.
            unsafe {
                if locale.is_null() {
                    libc::strftime(out, size, format.as_ptr(), &raw const self.0)
                } else {
                    libc::strftime_l(out, size, format.as_ptr(), &raw const self.0, locale)
                }
            }
        }
    }

    /// Locale given by the environment variables LC_ALL, LC_TIME and LANG. Null if the system
    /// doesn't know it.
    fn user_locale() -> libc::locale_t {
        struct Locale(libc::locale_t);
        // SAFETY: the locale is never changed or freed.
        unsafe impl Send for Locale {}
        unsafe impl Sync for Locale {}
        static LOCALE: OnceLock<Locale> = OnceLock::new();
        let new = || {
            let mask = libc::LC_TIME_MASK | libc::LC_CTYPE_MASK;
            // SAFETY: the name is a valid string, and there is no base locale.
            Locale(unsafe { libc::newlocale(mask, c"".as_ptr(), std::ptr::null_mut()) })
        };
        LOCALE.get_or_init(new).0
    }

    pub fn set_tz(tz: Option<&CStr>) {
        // SAFETY: options aren't set while other threads use the environment.
        unsafe {
            match tz {
                Some(tz) => std::env::set_var("TZ", OsStr::from_bytes(tz.to_bytes())),
                None => std::env::remove_var("TZ"),
            }
            libc::tzset();
        }
    }
}

#[cfg(windows)]
pub use sys::{mktime, zone_names};

#[cfg(windows)]
mod sys {
    use super::Tm;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::mem::transmute;
    use std::sync::{LazyLock, Once};

    /// `struct tm`
    #[repr(C)]
    pub struct Time([c_int; 9]);

    /// The C library that Perl uses on Windows. The one that belongs to this program is newer, and has other formats and
    /// other names of locales.
    struct Library {
        localtime: Localtime,
        mktime: Mktime,
        tzset: Tzset,
        putenv: Putenv,
        setlocale: Setlocale,
        strftime: Strftime,
        /// The names of the time zone, without and with daylight saving time
        tzname: ZoneNames,
    }

    // SAFETY: the pointer is only used while no other thread changes the time zone
    unsafe impl Send for Library {}
    // SAFETY: the same
    unsafe impl Sync for Library {}

    type Localtime = unsafe extern "C" fn(*const i64) -> *const Time;
    type Mktime = unsafe extern "C" fn(*mut Time) -> i64;
    type Tzset = unsafe extern "C" fn();
    type Putenv = unsafe extern "C" fn(*const c_char) -> c_int;
    type Setlocale = unsafe extern "C" fn(c_int, *const c_char) -> *const c_char;
    type Strftime = unsafe extern "C" fn(*mut c_char, usize, *const c_char, *const Time) -> usize;
    type ZoneNames = *const [*const c_char; 2];

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *const c_void;
    }

    static LIBRARY: LazyLock<Library> = LazyLock::new(|| {
        const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
        let name: Vec<u16> = "msvcrt.dll\0".encode_utf16().collect();
        // SAFETY: the library is a part of Windows, and its functions have these types.
        unsafe {
            let library = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            let function = |name: &CStr| {
                let f = GetProcAddress(library, name.as_ptr());
                assert!(!f.is_null(), "msvcrt.dll has no function {name:?}");
                f
            };
            let library = Library {
                localtime: transmute::<*const c_void, Localtime>(function(c"_localtime64")),
                mktime: transmute::<*const c_void, Mktime>(function(c"_mktime64")),
                tzset: transmute::<*const c_void, Tzset>(function(c"_tzset")),
                putenv: transmute::<*const c_void, Putenv>(function(c"_putenv")),
                setlocale: transmute::<*const c_void, Setlocale>(function(c"setlocale")),
                strftime: transmute::<*const c_void, Strftime>(function(c"strftime")),
                tzname: function(c"_tzname").cast(),
            };
            // (it doesn't look at the environment itself if a program is linked to another library)
            if let Some(tz) = std::env::var("TZ").ok().and_then(|tz| CString::new(tz).ok()) {
                library.set_tz(&tz);
            }
            library
        }
    });

    impl Library {
        /// Set the time zone. An empty text is that of the system.
        fn set_tz(&self, tz: &CStr) {
            let setting = [c"TZ=".to_bytes(), tz.to_bytes_with_nul()].concat();
            // SAFETY: the text ends with a null, and options aren't set while other threads use the environment.
            unsafe {
                (self.putenv)(setting.as_ptr().cast());
                (self.tzset)();
            }
        }

        /// Perl uses the locale in the environment if it is known, and otherwise "C". It ignores `LANG` if there is no
        /// `LC_ALL`.
        fn set_locale(&self) {
            const LC_ALL: c_int = 0;
            const LC_TIME: c_int = 5;
            let env = |name| std::env::var(name).ok().and_then(|v| CString::new(v).ok());
            // SAFETY: the name is a valid string.
            let set = |category, name: &CStr| unsafe { !(self.setlocale)(category, name.as_ptr()).is_null() };
            if let Some(all) = env("LC_ALL") {
                if !set(LC_ALL, &all) && let Some(lang) = env("LANG") {
                    set(LC_ALL, &lang);
                }
            } else if let Some(time) = env("LC_TIME").filter(|time| !time.is_empty()) {
                set(LC_TIME, &time);
            }
        }
    }

    /// `localtime()`
    pub fn localtime(time: i64) -> Option<Tm> {
        // SAFETY: the pointer is valid. The result is null, or belongs to this thread until the next call.
        let tm = unsafe { (LIBRARY.localtime)(&raw const time).as_ref() }?;
        let [sec, min, hour, mday, mon, year, wday, yday, isdst] = tm.0.map(i64::from);
        Some(Tm { sec, min, hour, mday, mon, year, wday, yday, isdst: isdst > 0 })
    }

    impl Time {
        pub fn new(t: &[i32; 9]) -> Time {
            Time(*t)
        }

        /// Difference between this local time and UTC in minutes.
        pub fn offset(&self) -> i64 {
            let mut tm = Time(self.0);
            // SAFETY: the pointer is valid.
            let time = unsafe { (LIBRARY.mktime)(&raw mut tm) };
            // (there are no times before 1970)
            let (time, tm) = if time < 0 { (0, localtime(0)) } else { (time, localtime(time)) };
            tm.map_or(0, |tm| {
                let day = tm.mday + super::days_before_month(tm.mon, tm.year);
                (((day * 24 + tm.hour) * 60 + tm.min) * 60 + tm.sec - time) / 60
            })
        }

        /// `strftime()` in the locale of the user: returns the length of the result.
        pub fn strftime(&self, format: &CStr, buf: &mut [u8]) -> usize {
            static LOCALE: Once = Once::new();
            LOCALE.call_once(|| LIBRARY.set_locale());
            // SAFETY: the function writes `buf.len()` bytes at most, and the other pointers are valid.
            unsafe { (LIBRARY.strftime)(buf.as_mut_ptr().cast(), buf.len(), format.as_ptr(), &raw const *self) }
        }
    }

    pub fn set_tz(tz: Option<&CStr>) {
        // (an empty value removes the variable)
        LIBRARY.set_tz(tz.unwrap_or(c""));
    }

    /// The number of seconds for a local time, or -1. (There are no times before 1970.)
    pub fn mktime(t: &[i32; 9]) -> i64 {
        let mut tm = Time(*t);
        // SAFETY: the function changes only the structure
        unsafe { (LIBRARY.mktime)(&raw mut tm) }
    }

    /// The names of the local time zone, without and with daylight saving time.
    pub fn zone_names() -> [Vec<u8>; 2] {
        // SAFETY: the library sets both pointers to texts that end with a NUL
        unsafe {
            (LIBRARY.tzset)();
            (*LIBRARY.tzname).map(|name| CStr::from_ptr(name).to_bytes().to_vec())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The codes for Windows give the same as the C library of other systems.
    #[test]
    #[cfg(unix)]
    fn codes_of_dates() {
        let codes = "%C|%D|%e|%F|%G|%g|%h|%n|%R|%r|%T|%t|%u|%V|%%V|%%%V|%Y|%";
        for i in 0..5000 {
            let t = gmtime(-62_000_000_000 + i * 31_234_567).to_array().map(|v| v as i32);
            let t = [t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7], 0];
            if cfg!(target_os = "linux") && t[5] < 1000 - 1900 {
                continue; // (there the C library doesn't fill these years with zeros)
            }
            let time = sys::Time::new(&t);
            let format = |format: &[u8]| {
                let mut buf = vec![0; 1000];
                let n = time.strftime(&CString::new(format).unwrap(), &mut buf);
                buf.truncate(n);
                Str::from(buf)
            };
            let known = with_known_codes(codes.as_bytes(), &t, || 0);
            assert_eq!(format(&known), format(codes.as_bytes()), "{t:?}");
        }
        assert_eq!(with_known_codes(b"%z %:z", &[0; 9], || -570), b"-0930 %:z");
        assert_eq!(with_known_codes(b"%T %S %r", &[60, 0, 0, 1, 0, 0, 0, 0, 0], || 0), b"%H:%M:60 60 %I:%M:60 %p");
    }

    #[test]
    fn gmtime_values() {
        assert_eq!(gmtime(951_825_600).to_array(), [0, 0, 12, 29, 1, 100, 2, 59, 0]);
        assert_eq!(gmtime(-1).to_text(), "Wed Dec 31 23:59:59 1969");
        assert_eq!(gmtime(-62_135_596_801).to_text(), "Sun Dec 31 23:59:59 0");
        assert_eq!(gmtime(i64::MAX), Tm::default());
    }

    #[test]
    fn local_times_in_other_years() {
        // (Windows only knows times from 1970 on)
        let zone = |t: i64| checked_gmtime(t - 5 * 3600).filter(|_| t >= 0);
        for (time, text) in [
            (-157_766_400, "Thu Dec 31 19:00:00 1964"),
            (-157_748_400, "Fri Jan  1 00:00:00 1965"),
            (-2_208_988_800, "Sun Dec 31 19:00:00 1899"),
            (-2_177_452_800, "Mon Dec 31 19:00:00 1900"),
            (4_102_444_800, "Thu Dec 31 19:00:00 2099"),
            (4_107_542_400, "Sun Feb 28 19:00:00 2100"),
        ] {
            let tm = in_safe_year(time, zone).unwrap();
            assert_eq!(tm.to_text(), text);
            assert_eq!(tm.yday, checked_gmtime(time - 5 * 3600).unwrap().yday, "{text}");
        }
    }

    #[test]
    fn timegm_values() {
        assert_eq!(timegm([0, 0, 12, 29, 1, 2000]).unwrap().to_int(), 951_825_600);
        assert_eq!(timegm([0, 0, 0, 1, 0, 20]).unwrap().to_int(), 1_577_836_800); // 2020
        assert_eq!(timegm([0, 0, 0, 1, 0, 70]).unwrap().to_int(), 3_155_760_000); // 2070
        assert_eq!(timegm(["59.5", "59", "23", "31", "11", "1969"]).unwrap().to_num(), -0.5);
        for (time, msg) in [
            (["0", "0", "0", "00", "0", "2000"], "Day '00' out of range 1..31"),
            (["0", "0", "0", "29", "1", "2023"], "Day '29' out of range 1..28"),
            (["0", "0", "0", "1", "-1", "2000"], "Month '-1' out of range 0..11"),
            (["60", "0", "0", "1", "1", "2000"], "Second '60' out of range 0..59"),
        ] {
            assert_eq!(timegm(time).unwrap_err(), *msg);
        }
    }

    #[test]
    fn strftime_normalizes() {
        let f = b"%Y-%m-%d %H:%M:%S %j";
        assert_eq!(strftime(f, &[70, 70, 30, 40, 13, 100]), "2001-03-13 07:11:10 072");
        assert_eq!(strftime(f, &[-1, -1, -1, 0, -1, 100]), "1999-11-29 22:58:59 333");
        assert_eq!(strftime(f, &[60, 59, 23, 31, 11, 99]), "1999-12-31 23:59:60 365");
        assert_eq!(strftime(b"", &[0; 6]), "");
    }
}
