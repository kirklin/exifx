// SPDX-License-Identifier: GPL-3.0-or-later
//! The functions of `Time::Piece` that Perl has in C.

use crate::perl::interp::{result, Interp, Out, R};
use crate::perl::strptime::{self, Names, Reading};
use crate::perl::time::{self, Tm};
use crate::perl::{PStr, Sv};

library! {
    "Time::Piece::_strftime" ("fmt, epoch, islocal = 1") |it, a, _| {
        let format = it.pv(&a[0])?;
        let time = it.nv(&a[1])? as i64;
        let is_local = match a.get(2) {
            Some(v) => it.iv(v)? == 1,
            None => true,
        };
        let tm = if is_local { time::localtime(time) } else { time::gmtime(time) };
        result::value(time::strftime(until_null(&format), &tm.to_array()))
    };
    // (the functions for local times look at $ENV{TZ} themselves)
    "Time::Piece::_tzset" ("") |_, _, _| result::list(Vec::new());
    "Time::Piece::_strptime" ("string, format, got_GMT, localization") |it, a, _| {
        let (text, format) = (it.pv(&a[0])?, it.pv(&a[1])?);
        let is_local = it.iv(&a[2])? != 0;
        let Some(names) = Names::from_hash(&a[3]) else {
            return Err(it.error("_strptime requires a Hash Reference of locales"));
        };
        let Some(Reading { tm, knows_dst, rest }) = strptime::read(&text, &format, &names, is_local) else {
            return Err(it.error("Error parsing time"));
        };
        if !rest.is_empty() {
            it.warning([b"Garbage at end of string in strptime: ", rest].concat())?;
            it.warning("Perhaps a format flag did not match the actual input?")?;
        }
        time_list(tm, knows_dst)
    };
    "Time::Piece::_mini_mktime" ("sec, min, hour, mday, mon, year") |it, a, _| {
        let mut parts = [0; 6];
        for (part, v) in parts.iter_mut().zip(a.iter()) {
            *part = i64::from(it.iv(v)? as i32);
        }
        let [sec, min, hour, mday, mon, year] = parts;
        time_list(Tm { sec, min, hour, mday, mon, year, ..Tm::default() }.normalize(), true)
    };
    "Time::Piece::_crt_localtime" ("sec") |it, a, _| c_time(it, &a[0], time::localtime);
    "Time::Piece::_crt_gmtime" ("sec") |it, a, _| c_time(it, &a[0], time::gmtime);
    "Time::Piece::_get_localization" ("") |_, _, _| result::value(Names::of_user().to_hash());
}

/// A string ends at the first null in C.
fn until_null(s: &PStr) -> &[u8] {
    s.split(|&b| b == 0).next().unwrap_or_default()
}

/// The items of an object of Time::Piece. (The last ones are the time in seconds, and whether this is a local time. They
/// are set later.)
fn time_list(tm: Tm, knows_dst: bool) -> R<Out> {
    let mut items = tm.to_array();
    if !knows_dst {
        items[8] = -1;
    }
    result::list(items.into_iter().chain([0, 0]).map(Sv::Int).collect())
}

/// What the function of the C library returns. (The last item is there twice.)
fn c_time(it: &mut Interp, time: &Sv, f: fn(i64) -> Tm) -> R<Out> {
    let tm = f(it.nv(time)? as i64).to_array();
    result::list(tm.into_iter().chain(tm.last().copied()).map(Sv::Int).collect())
}
