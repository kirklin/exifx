// SPDX-License-Identifier: GPL-3.0-or-later
//! Dates, times and time zones.

use crate::engine::value::ValueType;
use crate::engine::{globals, ExifTool};
use crate::perl::num::{self, numify_named, numify_warn, warn_undef, warn_undef_var};
use crate::perl::strptime::strptime;
use crate::perl::symtab::is_windows;
use crate::perl::time::{self, Tm};
use crate::perl::{die, modules, warn, HashRef, PStr, Regex, Sv};
use crate::write::shift::{days_in_month, shift_time};
use crate::{psprintf, rx};
use std::cell::Cell;

use super::is_float;

/// `ConvertTimeSpan($val, $mult)`: "5 seconds", "2.5 minutes", "1.0 hours" or "2.0 days".
/// `mult` is the number of seconds of a tick. Other values than numbers don't change.
///
/// @perl Image::ExifTool::ConvertTimeSpan
pub fn convert_time_span(val: &Sv, mult: Option<f64>) -> Sv {
    let mult = mult.filter(|&m| m != 0.0);
    let mut val = val.clone();
    if !is_float(&mut val) || val.to_num() == 0.0 {
        return val;
    }
    let seconds = match mult {
        Some(m) => num::mul(&val, &m.into()),
        None => val,
    };
    let n = seconds.to_num();
    if n < 60.0 {
        psprintf!("%s seconds", seconds).into()
    } else if n < 3600.0 {
        let digits = if mult.is_some_and(|m| m >= 60.0) { "%d" } else { "%.1f" };
        let plural = if n == 60.0 && mult.is_some() { "" } else { "s" };
        psprintf!(&format!("{digits} minute{plural}"), n / 60.0).into()
    } else if n < 24.0 * 3600.0 {
        psprintf!("%.1f hours", n / 3600.0).into()
    } else {
        psprintf!("%.1f days", n / (24.0 * 3600.0)).into()
    }
}

// ---- time zones ------------------------------------------------------------------------

/// `TimeLocal($sec, $min, $hour, $mday, $mon, $year)`: Unix time of a local time. The month
/// counts from 0, and the year is the full year. The error is the message for a value that is
/// out of range.
///
/// @perl Image::ExifTool::TimeLocal
pub fn time_local<T: Into<Sv>>(fields: [T; 6]) -> Result<Sv, PStr> {
    let time = time::timelocal(fields)?;
    if !is_windows() {
        return Ok(time);
    }
    // adjust the return value to be consistent with localtime()
    let tm = time::localtime(time.to_int());
    let again = time::timelocal([tm.sec, tm.min, tm.hour, tm.mday, tm.mon, tm.year + 1900])?;
    Ok(num::add(&time, &num::sub(&time, &again)))
}

/// Difference between local time and UTC in minutes at a Unix time. It is 0 if the time is out of range.
pub fn get_time_zone(time: &Sv) -> i64 {
    zone_at(time::localtime_sv(Some(time)), time)
}

/// [`zone_difference`] for the local time and UTC at a Unix time, with the warnings of Perl if they are
/// undefined because the time is out of range.
fn zone_at(tm: Option<Tm>, time: &Sv) -> i64 {
    let gm = time::gmtime_sv(Some(time));
    let undefined = [tm.is_none(), gm.is_none()].into_iter().filter(|u| *u);
    for _ in undefined.clone() {
        warn_undef("multiplication (*)");
        warn_undef("addition (+)");
    }
    undefined.for_each(|_| warn_undef("numeric ne (!=)"));
    zone_difference(&tm.unwrap_or_default(), &gm.unwrap_or_default())
}

/// `GetTimeZone($tm, $gm)`: time zone in minutes, from the local time and the UTC at some
/// time.
///
/// @perl Image::ExifTool::GetTimeZone
pub fn zone_difference(tm: &Tm, gm: &Tm) -> i64 {
    // compute the number of minutes between localtime and gmtime
    let minutes = tm.hour * 60 + tm.min - (gm.hour * 60 + gm.min);
    let days = match tm.mday - gm.mday {
        d @ -1..=1 => d,
        // account for case where one date wraps to the first of the next month
        _ if tm.mday == 1 => 1,
        _ => -1,
    };
    // adjust for the +/- one day difference
    minutes + days * 24 * 60
}

/// [`zone_difference`] called from an expression. If one date wraps to the first of the next month,
/// the day of the second list changes to the one before or after that of the first.
pub(super) fn get_time_zone_sub(local: &Sv, utc: &Sv) -> Sv {
    let (tm, gm) = (Tm::from_sv(local), Tm::from_sv(utc));
    if let (Sv::Array(list), 2..) = (utc, tm.mday.abs_diff(gm.mday)) {
        if let Some(day) = list.borrow_mut().get_mut(3) {
            *day = Sv::Int(tm.mday - if tm.mday == 1 { 1 } else { -1 });
        }
    }
    zone_difference(&tm, &gm).into()
}

/// `TimeZoneString($minutes)`: "+HH:MM"
///
/// @perl Image::ExifTool::TimeZoneString
pub fn time_zone_string(minutes: impl Into<Sv>) -> String {
    let val = minutes.into();
    let number = numify_named(&val, "$min", "numeric lt (<)");
    if val.is_undef() {
        warn_undef_var("$min", "addition (+)");
    }
    let (sign, mut minutes) = if number.to_num() < 0.0 {
        // This changes the sign of the text if it isn't a number. But Perl reuses the variable for the
        // result: from the second time on, it still has the negative number, which is used then.
        thread_local!(static NEGATED: Cell<bool> = const { Cell::new(false) });
        let negated = num::neg(&val);
        if matches!(negated, Sv::Str(_)) && NEGATED.replace(true) {
            ("-", number)
        } else {
            ("-", numify_warn(&negated, "addition (+)"))
        }
    } else {
        ("+", number)
    };
    minutes = num::int(&num::add(&minutes, &0.5.into())); // round off to nearest minute
    let hours = take_units(&mut minutes, 60);
    psprintf!("%s%.2d:%.2d", sign, hours, minutes).to_text().into_owned()
}

/// Number of complete units in a value, which are removed from it.
pub(super) fn take_units(val: &mut Sv, unit: i64) -> Sv {
    let n = num::int(&num::div(val, &unit.into()).unwrap_or_default());
    *val = num::sub(val, &num::mul(&n, &unit.into()));
    n
}

/// `TimeZoneString(\@tm, $time)`: the time zone for which `tm` is the local time at a Unix
/// time.
pub fn time_zone_of(tm: &Tm, time: &Sv) -> String {
    time_zone_string(zone_at(Some(*tm), time))
}

/// `TimeZoneString([localtime $time], $time)`: time zone in effect at a Unix time.
pub fn local_time_zone(time: i64) -> String {
    time_zone_of(&time::localtime(time), &time.into())
}

// ---- Unix time -------------------------------------------------------------------------

/// `ConvertUnixTime($time, $toLocal, $dec)`: EXIF date and time for a Unix time, with the
/// time zone for local times. `dec` is the number of decimals for the seconds, negative to
/// remove trailing zeros, or `None` for the `SystemTimeRes` option.
///
/// @perl Image::ExifTool::ConvertUnixTime
pub fn convert_unix_time(time: &Sv, to_local: bool, dec: Option<i64>) -> PStr {
    let time = numify_named(time, "$time", "numeric eq (==)");
    if time.to_num() == 0.0 {
        return "0000:00:00 00:00:00".into();
    }
    let dec = dec.unwrap_or_else(|| globals::with(|g| g.system_time_res));
    let mut seconds = num::int(&time);
    let mut fraction = num::sub(&time, &seconds).to_num();
    if fraction < 0.0 {
        fraction += 1.0;
        seconds = num::sub(&seconds, &1.into());
    }
    let digits = psprintf!("%.*f", dec.unsigned_abs(), fraction);
    // remove number before decimal and increment integer time if necessary
    let mut decimals = match digits.split_first() {
        Some((b'0', rest)) => rest,
        Some((b'1', rest)) => {
            seconds = num::add(&seconds, &1.into());
            rest
        }
        _ => &digits[..],
    };
    if dec < 0 {
        // trim trailing zeros
        while let Some(rest) = decimals.strip_suffix(b"0") {
            decimals = rest;
        }
        decimals = decimals.strip_suffix(b".").unwrap_or(decimals);
    }
    let keep_utc = globals::with(|g| g.keep_utc_time.truthy());
    let tm = match to_local && !keep_utc {
        true => time::localtime_sv(Some(&seconds)),
        false => time::gmtime_sv(Some(&seconds)),
    };
    let zone = match (to_local, keep_utc) {
        (false, _) => String::new(),
        (true, true) => "Z".into(),
        (true, false) => time_zone_string(zone_at(tm, &seconds)),
    };
    if tm.is_none() {
        warn_undef_var("$tm[5]", "addition (+)");
        warn_undef_var("$tm[4]", "addition (+)");
        (0..4).for_each(|_| warn_undef("sprintf")); // (for the other numbers)
    }
    let mut date = exif_date(&tm.unwrap_or_default()).into_bytes();
    date.extend_from_slice(decimals);
    date.extend_from_slice(zone.as_bytes());
    date.into()
}

/// "YYYY:mm:dd HH:MM:SS"
pub fn exif_date(t: &Tm) -> String {
    let (year, mon) = (t.year + 1900, t.mon + 1);
    format!("{year:4}:{mon:02}:{:02} {:02}:{:02}:{:02}", t.mday, t.hour, t.min, t.sec)
}

/// `GetUnixTime($str, $isLocal)`: Unix time of an EXIF date and time, or `None` if it isn't
/// one. `is_local` says what a time without time zone means: 1 for local time, 2 for UTC. A
/// time zone is ignored if it is 0. The error is the message for a value that is out of range.
///
/// @perl Image::ExifTool::GetUnixTime
pub fn try_get_unix_time(date: &[u8], is_local: i64) -> Result<Option<Sv>, PStr> {
    if date == b"0000:00:00 00:00:00" {
        return Ok(Some(Sv::Int(0)));
    }
    let Some(m) = rx!(r"^(\d+)[-:](\d+)[-:](\d+)\s+(\d+):(\d+):(\d+)(.*)").captures(date) else {
        return Ok(None);
    };
    modules::load("Time::Local");
    let field = |i| Sv::Str(m.pstr(i));
    let zone = &m[7];
    let mut local = is_local != 0;
    let mut offset = Sv::Int(0);
    // use specified timezone offset (if given) instead of local system time
    // if we are converting a local time value
    if local {
        let zone = rx!(r"(?:Z|([-+])(\d+):(\d+))"; "i").captures(zone);
        if let Some(z) = &zone {
            if z.get(1).is_some() {
                let minutes = num::add(&num::mul(&z.pstr(2).into(), &60.into()), &z.pstr(3).into());
                offset = num::mul(&minutes, &(if &z[1] == b"-" { -60 } else { 60 }).into());
            }
        }
        local = zone.is_none() && is_local != 2; // convert using GMT corrected for specified timezone
    }
    let month = num::sub(&field(2), &1.into());
    let fields = [field(6), field(5), field(4), field(3), month, field(1)];
    let mut time = match local {
        true => time_local(fields)?,
        false => num::sub(&time::timegm(fields)?, &offset),
    };
    // handle fractional seconds
    if let Some(f) = rx!(r"^\.\d+").captures(zone) {
        time = num::add(&time, &f.pstr(0).into());
    }
    Ok(Some(time))
}

/// Same as [`try_get_unix_time`], but the result is also `None` for a value out of range, where
/// ExifTool stops with an error.
pub fn get_unix_time(date: &[u8], is_local: i64) -> Option<Sv> {
    try_get_unix_time(date, is_local).unwrap_or_default()
}

/// [`try_get_unix_time`] called from an expression.
pub(super) fn get_unix_time_sub(args: &[Sv]) -> Sv {
    let date = args.first().cloned().unwrap_or_default();
    if date.is_undef() {
        warn_undef_var("$timeStr", "string eq");
        warn_undef_var("$timeStr", "pattern match (m//)");
        return Sv::Undef;
    }
    let is_local = match args.get(1) {
        Some(v) if v.str_eq("2") => 2,
        Some(v) if v.truthy() => 1,
        _ => 0,
    };
    try_get_unix_time(&date.to_pstr(), is_local).map_or_else(die, Option::unwrap_or_default)
}

// ---- new values ------------------------------------------------------------------------

/// The parts of a new date.
#[derive(Default)]
struct Parsed {
    /// The date without the following parts.
    text: PStr,
    fraction: PStr,
    zone: PStr,
}

impl ExifTool {
    /// `$self->InverseDateTime($val, $tzFlag, $dateOnly)`: convert a date in about any format, or
    /// in that of the `DateFormat` option, to "YYYY:mm:dd HH:MM:SS[.ss][+-HH:MM|Z]". Returns
    /// undef after a warning if it isn't valid.
    ///
    /// `zone` adds the local time zone to a date without one if it is true, removes time zone and
    /// fractional seconds if it is false, and leaves them alone if it is `None`. With
    /// `date_only`, the date may be incomplete ("YYYY", "YYYY:mm", "YYYY:mm:dd" or without
    /// seconds).
    ///
    /// @perl Image::ExifTool::InverseDateTime
    pub fn inverse_date_time(&mut self, val: &Sv, zone: Option<bool>, date_only: bool) -> Result<Sv, PStr> {
        crate::engine::binary::init_order();
        let format = self.options.date_format.clone();
        let is_undef = val.is_undef();
        if is_undef && !format.truthy() {
            for op in ["substitution (s///)", "substitution (s///)", "lc", "pattern match (m//)"] {
                warn_undef_var("$val", op);
            }
        }
        let val = val.to_pstr();
        let mut date = Parsed { text: val.clone(), ..Parsed::default() };
        if format.truthy() {
            if val.eq_ignore_ascii_case(b"now") {
                return Ok(self.time_now(zone != Some(false)).into());
            }
            // only convert date if a format was specified and the date is recognizable
            let error = match date.parse(&format.to_pstr(), is_undef) {
                Ok(false) if self.options.strict_date.truthy() => "Invalid date/time (no year) using Time::Piece",
                Ok(_) => "",
                Err(e) => e,
            };
            if !error.is_empty() {
                warn(format!("{error}\n"));
                return Ok(Sv::Undef);
            }
        } else if let Some(m) = rx!(r"([-+])(\d{1,2}):?(\d{2})\s*(DST)?$"; "i").captures(&val) {
            // strip off timezone first if it exists
            date.zone = format!("{}{:02}:{}", m.text(1), m.int(2), m.text(3)).into();
            date.text = [m.before(), m.after()].concat().into();
        } else if let Some(m) = rx!(r"Z$"; "i").captures(&val) {
            date.zone = "Z".into();
            date.text = [m.before(), m.after()].concat().into();
        } else if val.eq_ignore_ascii_case(b"now") {
            // allow special value of 'now'
            return Ok(self.time_now(zone != Some(false)).into());
        }
        match standard_date(date, format.truthy(), zone, date_only) {
            Ok(Some(date)) => Ok(date.into()),
            Ok(None) => {
                warn("Invalid date/time (use YYYY:mm:dd HH:MM:SS[.ss][+/-HH:MM|Z])\n");
                Ok(Sv::Undef)
            }
            Err(Invalid::Warning(message)) => {
                warn(message + "\n");
                Ok(Sv::Undef)
            }
            Err(Invalid::Error(e)) => Err(e),
        }
    }
}

impl Parsed {
    /// Convert a date in the format of the `DateFormat` option to the usual one. False if it
    /// doesn't have this format; fractional seconds and time zone are recognized anyway.
    /// The error is for dates that aren't tried.
    fn parse(&mut self, format: &PStr, is_undef: bool) -> Result<bool, &'static str> {
        let mut format = format.clone();
        // handle fractional seconds (%f) and time zone (%z)
        if let Some(f) = rx!(r"(.*[^%])%f").replace(&format, |m| m.pstr(1)) {
            format = f;
            // take last .### as fractional seconds
            if let Some(m) = rx!(r"(.*)(\.\d+)").captures(&self.text.clone()) {
                self.fraction = m.pstr(2);
                self.text = [m.before(), &m[1], m.after()].concat().into();
            }
        }
        if let Some(m) = rx!(r"(.*[^%])%(:?)z").captures(&format.clone()) {
            format = [m.before(), &m[1], m.after()].concat().into();
            let zone = match m[2].is_empty() {
                true => rx!(r"(.*)([-+]\d{2})(\d{2})"),
                false => rx!(r"(.*)([-+]\d{2}):(\d{2})"),
            };
            if let Some(m) = zone.captures(&self.text.clone()) {
                self.zone = [&m[2], b":", &m[3]].concat().into();
                self.text = [m.before(), &m[1], m.after()].concat().into();
            }
        }
        // handle %s format ourself (not supported in Fedora, see forum15032)
        if *format == b"%s"[..] {
            let time = if is_undef { Sv::Undef } else { self.text.clone().into() };
            self.text = convert_unix_time(&time, true, None);
            return Ok(true);
        }
        // protect against a negative epoch time, it can cause a hard crash in Windows
        if is_windows() && rx!(r"%s").is_match(&format) && rx!(r"-\d").is_match(&self.text) {
            return Err("Can't convert negative epoch time");
        }
        if is_undef {
            warn_undef("subroutine entry");
        }
        Ok(match strptime(&self.text, &format) {
            Ok(t) => {
                let (year, mon) = (t.year + 1900, t.mon + 1);
                let date = format!("{year}:{mon:02}:{:02} {:02}:{:02}:{:02}", t.mday, t.hour, t.min, t.sec);
                self.text = [date.as_bytes(), &self.fraction, &self.zone].concat().into();
                true
            }
            Err(_) => false,
        })
    }
}

/// Why a date isn't valid.
enum Invalid {
    /// Text of a warning.
    Warning(String),
    /// An error of Time::Local.
    Error(PStr),
}

/// Put the numbers of a date in the standard format. `None` if there are too few of them.
fn standard_date(
    date: Parsed,
    formatted: bool,
    zone: Option<bool>,
    date_only: bool,
) -> Result<Option<PStr>, Invalid> {
    let val = date.text;
    // get YYYY
    let Some(m) = rx!(r"\d{4}").captures(&val) else { return Ok(None) };
    let year = &m[0];
    // get mm, dd, HH, and maybe MM, SS, padded to 2 digits if necessary
    let mut a: Vec<PStr> = rx!(r"\d{1,2}")
        .captures_iter(m.after())
        .map(|m| if m[0].len() < 2 { [b"0", &m[0]].concat().into() } else { m.pstr(0) })
        .collect();
    if a.len() < 3 {
        let date = std::iter::once(PStr::from(year)).chain(a).collect::<Vec<_>>().join(&b":"[..]);
        return Ok(date_only.then(|| date.into()));
    }
    let seconds = a.get(4).filter(|s| Sv::from(*s).to_num() < 60.0).cloned();
    while a.len() < 5 {
        a.push("00".into()); // add MM, SS if not given
    }
    // get sub-seconds if they exist (must be after SS, and have leading ".")
    let mut fraction = date.fraction;
    if !formatted {
        fraction = match rx!(r"(\.\d+)\s*$").captures(&val) {
            Some(m) if a.len() > 5 => m.pstr(1),
            _ => PStr::EMPTY,
        };
    }
    // add/remove timezone if necessary
    let mut time_zone = date.zone;
    let number = |i: usize| Sv::from(&a[i]);
    match zone {
        Some(true) if !Sv::from(&time_zone).truthy() => {
            // determine timezone offset for this time
            let month = num::sub(&number(0), &1.into());
            let args = [number(4), number(3), number(2), number(1), month, year.into()];
            let utc = time::timegm(args.clone()).map_err(Invalid::Error)?;
            let difference = num::sub(&utc, &time_local(args).map_err(Invalid::Error)?);
            time_zone = time_zone_string(difference.to_num() / 60.0).into();
        }
        Some(false) => (time_zone, fraction) = (PStr::EMPTY, PStr::EMPTY),
        _ => {}
    }
    let seconds = match seconds {
        Some(s) => [b":", &s[..]].concat(),
        None if date_only => Vec::new(),
        None => b":00".to_vec(),
    };
    // construct properly formatted date/time string
    let checks = [("Month", 1, 12), ("Day", 1, 31), ("Hour", 0, 24), ("Minutes", 0, 59)];
    for (i, (name, min, max)) in checks.into_iter().enumerate() {
        if !(min..=max).contains(&number(i).to_int()) {
            return Err(Invalid::Warning(format!("{name} '{}' out of range {min}..{max}", a[i].to_text())));
        }
    }
    let date = [year, b":", &a[0], b":", &a[1], b" ", &a[2], b":", &a[3], &seconds, &fraction, &time_zone];
    Ok(Some(date.concat().into()))
}

// ---- the DateFormat and GlobalTimeShift options ------------------------------------------

impl ExifTool {
    /// `$self->ConvertDateTime($date)`: apply the `GlobalTimeShift` and `DateFormat` options.
    /// With the `StrictDate` option, the result is undefined if the value isn't a date. The
    /// error is the message for a value that is out of range.
    ///
    /// @perl Image::ExifTool::ConvertDateTime
    pub fn convert_date_time(&mut self, date: &Sv) -> Result<Sv, PStr> {
        let mut date = date.clone();
        let shift = self.options.global_time_shift.clone();
        if shift.truthy() {
            date = self.shift_global(date, &shift.to_pstr())?;
        }
        let format = self.options.date_format.clone();
        // only convert date if a format was specified and the date is recognizable
        if !format.truthy() {
            return Ok(date);
        }
        if date.is_undef() {
            warn_undef_var("$date", "substitution (s///)");
            warn_undef_var("$date", "pattern match (m//)");
            return Ok(date);
        }
        self.format_date(&date, &format.to_pstr())
    }

    /// Apply the `GlobalTimeShift` option. The same offset is used for all dates of a file: it
    /// is what the shift changes in the first one, or in the tag given in the option.
    fn shift_global(&mut self, date: Sv, shift: &PStr) -> Result<Sv, PStr> {
        crate::engine::registry::load_file_of("Image::ExifTool::ShiftTime");
        let (mut shift, mut dir) = (shift.clone(), 0);
        let mut reference = None;
        if let Some(m) = rx!(r"^((\d?[A-Z][-\w]*\w:)*)([A-Z][-\w]*\w)([-+])"; "i").captures(&shift.clone()) {
            reference = Some((m.pstr(1), m.pstr(3)));
            dir = if &m[4] == b"-" { -1 } else { 1 };
            shift = shift.slice(m.end()..);
        }
        let known = match &self.global_time_offset {
            Some(Sv::Hash(h)) => Some(h.clone()),
            _ => None,
        };
        let offset = match known {
            Some(h) => h,
            None => {
                let offset = HashRef::default();
                self.global_time_offset = Some(Sv::Hash(offset.clone()));
                if let Some(key) = self.time_shift_reference(reference)? {
                    // determine initial shift from this tag
                    let val = self.get_value(key, Some(ValueType::ValueConv));
                    if val.is_defined() {
                        // (if this fails, the next call tries again)
                        let _ = shift_time(&mut val.to_pstr(), &shift, dir, Some(&offset));
                    }
                }
                offset
            }
        };
        // a value that isn't a date doesn't change
        if date.is_undef() {
            warn_undef_var("$val", "concatenation (.) or string");
        }
        let mut new = date.to_pstr();
        Ok(match shift_time(&mut new, &shift, dir, Some(&offset)) {
            Ok(()) => new.into(),
            Err(_) => date,
        })
    }

    /// Key of the tag that determines the global time shift: the one given in the option (with
    /// its groups), or the first requested date/time tag.
    fn time_shift_reference(&mut self, tag: Option<(PStr, PStr)>) -> Result<Option<PStr>, PStr> {
        // (see forum16692 for a discussion about why this code was added)
        if let Some((group, name)) = tag {
            let mut keys = self.keys_named(&name)?;
            if !group.is_empty() && !keys.is_empty() {
                keys = self.group_matches(&group, &keys);
            }
            if !keys.is_empty() {
                return Ok(keys.into_iter().next());
            }
        }
        let requested = match &self.options.request_tags {
            Sv::Array(tags) if self.flag("TAGS_FROM_FILE") => tags.borrow().clone(),
            _ => return Ok(None),
        };
        for name in requested.iter().map(Sv::to_pstr).filter(|t| rx!("date"; "i").is_match(t)) {
            // select the first tag that calls this routine in its PrintConv
            let is_date = |key: &PStr| {
                let conv = self.tag_info.get(key).map(|t| t.get("PrintConv").to_pstr());
                conv.is_some_and(|c| rx!("ConvertDateTime").is_match(&c))
            };
            if let Some(key) = self.keys_named(&name)?.into_iter().find(is_date) {
                return Ok(Some(key));
            }
        }
        Ok(None)
    }

    /// Sorted keys of the tags with a name, which may contain a regular expression.
    fn keys_named(&self, name: &[u8]) -> Result<Vec<PStr>, PStr> {
        let re = Regex::cached(&[b"^", name, br"( \(|$)"].concat(), "i")?;
        let mut keys: Vec<PStr> = self.value.keys().filter(|k| re.is_match(k)).cloned().collect();
        keys.sort_unstable();
        Ok(keys)
    }

    fn format_date(&mut self, date: &Sv, format: &PStr) -> Result<Sv, PStr> {
        let text = date.to_pstr();
        // separate time zone if it exists
        let zone = rx!(r"([-+]\d{2}:\d{2}|Z)$").captures(&text);
        let text = zone.as_ref().map_or(&text[..], |m| m.before());
        let Some(mut t) = split_date(text) else {
            return Ok(match &zone {
                _ if self.options.strict_date.truthy() => Sv::Undef,
                Some(_) => text.into(),
                None => date.clone(), // (this may be a reference to binary data)
            });
        };
        modules::load("POSIX");
        let mut format = format.clone();
        // parse our %f fractional seconds first (and round up seconds if necessary)
        // - if there are multiple %f codes, they all get the same number of digits as the first
        if let Some(m) = rx!(r"%(-?)\.?(\d*)f").captures(&format.clone()) {
            let digits = m.get(2).filter(|d| !d.is_empty()).map(|_| m.int(2));
            let mut fraction = &fractional_seconds(text, digits, &mut t)[..];
            if !m[1].is_empty() {
                fraction = fraction.strip_prefix(b".").unwrap_or(fraction);
            }
            format = replace_code(rx!(r"(^|[^%])((%%)*)%-?\.?\d*f"), &format, fraction);
        }
        // parse %z and %s ourself (to handle time zones properly)
        if rx!(r"%:?[sz]").is_match(&format) {
            // use system time zone unless otherwise specified
            let zone = match zone {
                Some(m) => m.pstr(1),
                None => {
                    modules::load("Time::Local");
                    let tm = Tm { min: t[1].to_int(), hour: t[2].to_int(), mday: t[3].to_int(), ..Tm::default() };
                    time_zone_of(&tm, &time_local(t.clone())?).into()
                }
            };
            // remove colon, setting to UTC if time zone is not numeric
            let zone = if rx!(r"^[-+]\d{2}:\d{2}$").is_match(&zone) { zone } else { "+00:00".into() };
            format = replace_code(rx!(r"(^|[^%])((%%)*)%:z"), &format, &zone); // convert '%:z' format codes
            let zone: Vec<u8> = zone.iter().copied().filter(|&b| b != b':').collect();
            format = replace_code(rx!(r"(^|[^%])((%%)*)%z"), &format, &zone); // convert '%z' format codes
            if rx!("%s").is_match(&format) {
                modules::load("Time::Local");
                // calculate seconds since the Epoch, UTC
                let zone = Sv::from(zone).to_int();
                let time = num::sub(&time::timegm(t.clone())?, &(60 * (zone - zone / 100 * 40)).into());
                format = replace_code(rx!(r"(^|[^%])((%%)*)%s"), &format, &time.to_pstr());
            }
        }
        let mut args = vec![Sv::Str(format.clone())];
        args.extend(t);
        args[6] = num::sub(&args[6], &1900.into()); // strftime year starts from 1900
        let date = time::strftime_sv(&args)?; // generate the formatted date/time
        if !format.is_ascii() {
            return Ok(self.sanitize(&date.into()));
        }
        // (Perl marks names of months that aren't English as Unicode text in a UTF-8 locale. ExifTool isn't
        // prepared for this, and prints them in Latin-1.)
        Ok(match std::str::from_utf8(&date) {
            Ok(text) if !text.is_ascii() => self.decode(&date, "UTF8").into(),
            _ => date.into(),
        })
    }
}

/// Arguments of `timegm` for a date in any format, or `None` if there is no year from 1000 to
/// 2999. This is very flexible, since a few cameras use incorrect date/time formatting:
/// - slashes instead of colons in date (RolleiD330, ImpressCam)
/// - date/time values separated by colon instead of space (Polariod, Sanyo, Sharp, Vivitar)
/// - single-digit seconds with leading space (HP scanners)
fn split_date(date: &[u8]) -> Option<[Sv; 6]> {
    let mut numbers = date.split(|b| !b.is_ascii_digit()).filter(|n| !n.is_empty()).map(Sv::from);
    let year = numbers.next().filter(|y| (1000.0..3000.0).contains(&y.to_num()))?;
    // add month, day, h, m, s if necessary
    let [month, day, hour, min, sec] = [1, 1, 0, 0, 0].map(|default| numbers.next().unwrap_or(Sv::Int(default)));
    Some([sec, min, hour, day, num::sub(&month, &1.into()), year]) // base month is 1
}

/// `%f`: fractional seconds of a date, rounded to a number of digits. This may increase the
/// time.
fn fractional_seconds(date: &[u8], digits: Option<i64>, time: &mut [Sv; 6]) -> PStr {
    let fraction = rx!(r"\.\d+").captures(date).map(|m| m.pstr(0));
    let Some(digits) = digits.map(|n| usize::try_from(n).unwrap_or(0).min(1000)) else {
        return fraction.unwrap_or_default();
    };
    let mut fraction = match fraction {
        Some(f) => f.to_vec(),
        None if digits == 0 => return PStr::EMPTY,
        None => b".".to_vec(),
    };
    if digits + 1 >= fraction.len() {
        fraction.resize(digits + 1, b'0');
        return fraction.into();
    }
    let rounded = num::fmt_f(Sv::from(fraction).to_num(), digits, false);
    if rounded.starts_with('1') {
        next_second(time);
    }
    rounded[1..].into()
}

/// Round up to the next second.
fn next_second(time: &mut [Sv; 6]) {
    let days = days_in_month(time[4].to_int() + 1, time[5].to_int());
    // seconds, minutes, hours, day, month
    let ranges = [0..60, 0..60, 0..24, 1..days + 1, 0..12];
    for (value, range) in time.iter_mut().zip(ranges) {
        let next = value.to_int() + 1;
        if next < range.end {
            *value = next.into();
            return;
        }
        *value = range.start.into();
    }
    time[5] = (time[5].to_int() + 1).into();
}

/// Replace a format code. The expression has two groups for the text before it.
fn replace_code(code: &Regex, format: &PStr, text: &[u8]) -> PStr {
    code.replace_all(format, |m| [&m[1], &m[2], text].concat().into()).unwrap_or_else(|| format.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::collect_warnings;

    /// All warnings of Perl for a time that is out of range.
    #[test]
    fn times_out_of_range() {
        let time: Sv = 4_796_444_694_690_811_904_i64.into();
        let warnings = |f: fn(&Sv) -> PStr| {
            let (date, warnings) = collect_warnings(|| f(&time));
            (date.to_text().to_string(), warnings.iter().map(|w| w.to_text().to_string()).collect::<Vec<_>>())
        };
        let undefined = |list: &[&str]| -> Vec<String> {
            list.iter().map(|text| format!("Use of uninitialized value {text}\n")).collect()
        };
        let range = |function: &str| ["too large", "failed"].map(|e| format!("{function}(4796444694690811904) {e}\n"));
        let zone = undefined(&[
            "in multiplication (*)",
            "in addition (+)",
            "in multiplication (*)",
            "in addition (+)",
            "in numeric ne (!=)",
            "in numeric ne (!=)",
        ]);
        let date = undefined(&[
            "$tm[5] in addition (+)",
            "$tm[4] in addition (+)",
            "in sprintf",
            "in sprintf",
            "in sprintf",
            "in sprintf",
        ]);
        let (text, given) = warnings(|t| convert_unix_time(t, false, Some(3)));
        assert_eq!((&text[..], given), ("1900:01:00 00:00:00.000", [&range("gmtime")[..], &date].concat()));
        let (text, given) = warnings(|t| convert_unix_time(t, true, Some(3)));
        let expected = [&range("localtime")[..], &range("gmtime"), &zone, &date].concat();
        assert_eq!((&text[..], given), ("1900:01:00 00:00:00.000+00:00", expected));
        let (text, given) = warnings(|t| get_time_zone(t).to_string().into());
        assert_eq!((&text[..], given), ("0", [&range("localtime")[..], &range("gmtime"), &zone].concat()));
    }
}
