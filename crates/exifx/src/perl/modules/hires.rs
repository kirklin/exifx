// SPDX-License-Identifier: GPL-3.0-or-later
//! `Time::HiRes`: times with fractions of a second. The functions for timers that send signals are missing, and those
//! for the times of files.

use crate::perl::interp::{result, Interp, Want, R};
use crate::perl::{time, Sv};
use std::time::{Duration, Instant};

library! {
    // An error, or nothing and the value
    "Time::HiRes::constant" ("sv") |it, a, _| {
        let name = it.pv(&a[0])?.to_text().into_owned();
        if let Some(value) = constant(&name) {
            return result::list(vec![Sv::Undef, Sv::Int(value)]);
        }
        let error = if ["CLOCK", "ITIMER_", "TIMER_"].iter().any(|start| name.starts_with(start)) {
            format!("Your vendor has not defined Time::HiRes macro {name}, used")
        } else {
            format!("{name} is not a valid Time::HiRes macro")
        };
        result::list(vec![error.into()])
    };
    "Time::HiRes::sleep" ("...") |it, a, _| {
        let seconds = a.first().map_or(Ok(0.0), |v| it.nv(v))?;
        sleep(it, "sleep", seconds, 1.0)
    };
    "Time::HiRes::usleep" ("useconds") |it, a, _| {
        let number = it.nv(&a[0])?;
        sleep(it, "usleep", number, 1e6)
    };
    "Time::HiRes::nanosleep" ("nsec") |it, a, _| {
        let number = it.nv(&a[0])?;
        sleep(it, "nanosleep", number, 1e9)
    };
    "Time::HiRes::gettimeofday" ("") |_, _, want| {
        let t = time::now();
        if want == Want::List {
            result::list(vec![Sv::Int(t as i64), Sv::Int((t.fract() * 1e6) as i64)])
        } else {
            result::value(Sv::Num(t))
        }
    };
    "Time::HiRes::clock" ("") |_, _, _| result::value(Sv::Num(clock(constant("CLOCK_PROCESS_CPUTIME_ID"), false)));
    "Time::HiRes::clock_gettime" ("clock_id = CLOCK_REALTIME") |it, a, _| {
        let id = a.first().map_or(Ok(0), |v| it.iv(v))?;
        result::value(Sv::Num(clock(Some(id), false)))
    };
    "Time::HiRes::clock_getres" ("clock_id = CLOCK_REALTIME") |it, a, _| {
        let id = a.first().map_or(Ok(0), |v| it.iv(v))?;
        result::value(Sv::Num(clock(Some(id), true)))
    };
}

/// Wait, and return the time that it took in the same unit.
fn sleep(it: &mut Interp, name: &str, number: f64, unit: f64) -> R<crate::perl::interp::Out> {
    if number < 0.0 {
        let number = Sv::Num(number).to_text();
        return Err(it.error(format!("Time::HiRes::{name}({number}): negative time not invented yet")));
    }
    let start = Instant::now();
    if let Ok(time) = Duration::try_from_secs_f64(number / unit) {
        std::thread::sleep(time);
    }
    let passed = start.elapsed().as_secs_f64() * unit;
    result::value(Sv::Num(match name {
        "nanosleep" => number, // (the time that is left is 0)
        "usleep" => passed.trunc(),
        _ => passed,
    }))
}

/// The value of a constant that exists on this system. Those with `d_` tell if a function exists.
fn constant(name: &str) -> Option<i64> {
    Some(match name {
        "d_usleep" | "d_nanosleep" | "d_gettimeofday" => 1,
        "d_clock_gettime" | "d_clock_getres" | "d_clock" => cfg!(unix).into(),
        "d_ualarm" | "d_getitimer" | "d_setitimer" | "d_clock_nanosleep" | "d_hires_stat" | "d_futimens"
        | "d_utimensat" | "d_hires_utime" => 0,
        "CLOCKS_PER_SEC" => 1_000_000,
        "ITIMER_REAL" => 0,
        "ITIMER_VIRTUAL" => 1,
        "ITIMER_PROF" => 2,
        #[cfg(unix)]
        "CLOCK_REALTIME" => libc::CLOCK_REALTIME as i64,
        #[cfg(unix)]
        "CLOCK_MONOTONIC" => libc::CLOCK_MONOTONIC as i64,
        #[cfg(unix)]
        "CLOCK_PROCESS_CPUTIME_ID" => libc::CLOCK_PROCESS_CPUTIME_ID as i64,
        #[cfg(unix)]
        "CLOCK_THREAD_CPUTIME_ID" => libc::CLOCK_THREAD_CPUTIME_ID as i64,
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        "CLOCK_MONOTONIC_RAW" => libc::CLOCK_MONOTONIC_RAW as i64,
        #[cfg(target_os = "macos")]
        "CLOCK_UPTIME_RAW" => libc::CLOCK_UPTIME_RAW as i64,
        #[cfg(target_os = "linux")]
        "CLOCK_REALTIME_COARSE" => libc::CLOCK_REALTIME_COARSE as i64,
        #[cfg(target_os = "linux")]
        "CLOCK_MONOTONIC_COARSE" => libc::CLOCK_MONOTONIC_COARSE as i64,
        #[cfg(target_os = "linux")]
        "CLOCK_BOOTTIME" => libc::CLOCK_BOOTTIME as i64,
        _ => return None,
    })
}

/// The time of a clock of the system in seconds, or the shortest time that it can measure. -1 if there is no such clock.
#[cfg(unix)]
fn clock(id: Option<i64>, resolution: bool) -> f64 {
    let Some(id) = id.and_then(|id| libc::clockid_t::try_from(id).ok()) else { return -1.0 };
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the pointer is valid, and the functions return an error for numbers that they don't know.
    let status = unsafe {
        if resolution { libc::clock_getres(id, &raw mut t) } else { libc::clock_gettime(id, &raw mut t) }
    };
    if status == 0 { t.tv_sec as f64 + t.tv_nsec as f64 / 1e9 } else { -1.0 }
}

#[cfg(not(unix))]
fn clock(_: Option<i64>, _: bool) -> f64 {
    -1.0
}
