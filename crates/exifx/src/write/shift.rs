// SPDX-License-Identifier: GPL-3.0-or-later
//! Shifting dates, times and numbers (`Shift.pl`).

use super::new_value::NvRef;
use crate::engine::tag::{Conv, TagRef};
use crate::engine::{globals, ExifTool};
use crate::perl::eval::Vars;
use crate::perl::regex::split_words;
use crate::perl::{catch_warnings, num, symtab, time, warn, Captures, HashRef, PStr, Sv};
use crate::{psprintf, rx};

/// Numbers of a date, time or shift: year, month, day, hours, minutes, seconds, and the hours and
/// minutes of the time zone. Parts that are missing are undefined.
type Parts = [Sv; 8];

const YEAR: usize = 0;
const MONTH: usize = 1;
const DAY: usize = 2;
const HOUR: usize = 3;
const SECOND: usize = 5;
const ZONE_HOUR: usize = 6;
const ZONE_MINUTE: usize = 7;

/// `DaysInMonth($month, $year)`: number of days in a month. January is 1, and the month may be
/// outside of the range from 1 to 12.
///
/// @perl Image::ExifTool::DaysInMonth
pub fn days_in_month(month: i64, year: i64) -> i64 {
    let month = month.saturating_sub(1);
    let year = year.saturating_add(month.div_euclid(12));
    match month.rem_euclid(12) {
        // leap years don't occur on even centuries except every 400 years
        1 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        1 => 28,
        3 | 5 | 8 | 10 => 30,
        _ => 31,
    }
}

/// `SplitTime($val, \@vals, \@time)`: split a date and time into its parts. `time` is the
/// split time that is shifted if this is a shift.
///
/// @perl Image::ExifTool::SplitTime
fn split_time(val: &[u8], time: Option<&Parts>) -> Option<Parts> {
    let mut val = PStr::from(val);
    // insert zeros if missing in shift string
    if time.is_some() {
        val = rx!(r"(^|[-+:\s]):").replace_all(&val, |m| [&m[1], b"0:"].concat().into()).unwrap_or(val);
        val = rx!(r":([:\s]|$)").replace_all(&val, |m| [b":0", &m[1]].concat().into()).unwrap_or(val);
    }
    // change dashes to colons in date (for XMP dates)
    let xmp_date = |m: &Captures<'_>| [&m[1], b":", &m[2], b":", &m[3]].concat().into();
    if let Some(new) = rx!(r"^(\d{4})-(\d{2})-(\d{2})").replace(&val, xmp_date) {
        // change 'T' separator to ' '
        val = new.iter().map(|&b| if b == b'T' { b' ' } else { b }).collect::<Vec<u8>>().into();
    }
    // add space before timezone to split it into a separate word
    val = rx!(r"[-+]").replace(&val, |m| [b" ", &m[0]].concat().into()).unwrap_or(val);
    let words = split_words(&val);
    let mut parts = Parts::default();
    for (i, word) in words.iter().enumerate() {
        // split word into separate numbers (allow decimal points but no signs)
        let vals: Vec<PStr> = rx!(r"(?=\d|\.\d)\d*(?:\.\d*)?").captures_iter(word).map(|m| m.pstr(0)).collect();
        if vals.is_empty() {
            break;
        }
        split_word(&mut parts, word, &vals, words.get(i + 1), time)?;
    }
    if let Some(time) = time {
        // zero any required shift entries which aren't yet defined
        for (first, last) in [(YEAR, DAY), (HOUR, SECOND), (ZONE_HOUR, ZONE_MINUTE)] {
            if time[first].is_defined() && parts[first].is_undef() && has_parts(&parts) {
                parts[first..=last].fill(Sv::Int(0));
            }
        }
    }
    has_parts(&parts).then_some(parts)
}

fn has_parts(parts: &Parts) -> bool {
    parts.iter().any(Sv::is_defined)
}

/// Add the numbers of one word. It is an error if they don't fit.
fn split_word(parts: &mut Parts, word: &[u8], vals: &[PStr], next: Option<&PStr>, time: Option<&Parts>) -> Option<()> {
    let value = |i: usize| vals.get(i).map_or(Sv::Int(0), Sv::from);
    let starts_with_digits = |w: &[u8], n: usize| w.len() >= n && w.iter().take(n).all(u8::is_ascii_digit);
    if let Some(b'+' | b'-') = word.first() {
        // this is the timezone
        if parts[ZONE_HOUR].is_defined() || vals.len() > 2 {
            return None;
        }
        // apply sign to both hours and minutes
        let sign = Sv::Int(if word[0] == b'-' { -1 } else { 1 });
        parts[ZONE_HOUR] = num::mul(&sign, &value(0));
        parts[ZONE_MINUTE] = num::mul(&sign, &value(1));
        return Some(());
    }
    let is_date = next.is_some_and(|w| starts_with_digits(w, 1)) // there is a time word to follow
        || match time {
            None => starts_with_digits(&vals[0], 3), // first value is year (3 or more digits)
            Some(t) => t[HOUR].is_undef() && parts[YEAR].is_undef(), // we don't have a time
        };
    let count = vals.len();
    if is_date {
        // this is a date (must come first)
        if has_parts(parts) || count > 3 || (time.is_none() && count != 3) {
            return None;
        }
        // take day first if only one specified
        for (i, part) in parts[YEAR..=DAY].iter_mut().enumerate() {
            *part = (i + count).checked_sub(3).map_or(Sv::Int(0), value);
        }
    } else {
        // this is a time (can't come after timezone)
        let is_first = parts[HOUR].is_undef() && parts[ZONE_HOUR].is_undef();
        if !is_first || count > 3 || (time.is_none() && count < 2) {
            return None;
        }
        // take hour first if only one specified
        for (i, part) in parts[HOUR..=SECOND].iter_mut().enumerate() {
            *part = value(i);
        }
    }
    Some(())
}

/// `ShiftComponents(\@time, \@shift, $dir, \@toTime, $dec, \$rndDiff)`: shift each part of a
/// time. `decimals` is the number of decimals of the seconds. Returns the new time and the
/// difference due to rounding.
///
/// @perl Image::ExifTool::ShiftComponents
fn shift_components(time: &Parts, shift: &Parts, dir: f64, decimals: i32) -> (Parts, f64) {
    // min/max for Y, M, D, h, m, s
    const MIN: [f64; 6] = [0.0, 1.0, 1.0, 0.0, 0.0, 0.0];
    const MAX: [f64; 6] = [10000.0, 12.0, 28.0, 24.0, 60.0, 60.0];
    // (a time has a date, a time of day and a time zone)
    let count = time.iter().rposition(Sv::is_defined).map_or(0, |i| i + 1);
    let mut to = [0.0; 8];
    // apply the shift
    let mut carry = 0.0;
    for (i, to) in to.iter_mut().enumerate().take(count) {
        let v = time[i].to_num() + dir * shift[i].to_num() + carry;
        // handle fractional values by propagating remainders downwards
        let is_whole = v == v.trunc() || i >= SECOND;
        *to = if is_whole { v } else { int(v) };
        carry = if is_whole { 0.0 } else { (v - v.trunc()) * MAX[i + 1] };
    }
    // round off seconds to the required number of decimal points
    let mut rounded = 0.0;
    let seconds = to[SECOND];
    if seconds != seconds.trunc() {
        let mult = 10f64.powf(decimals.into());
        to[SECOND] = int(seconds * mult + 0.5f64.copysign(seconds)) / mult;
        rounded = seconds - to[SECOND];
    }
    // handle overflows, starting with least significant number first (seconds)
    let mut carry = 0.0;
    for i in (YEAR..=SECOND).rev() {
        if time[i].is_undef() {
            carry = 0.0;
            continue;
        }
        // apply shift and adjust for previous overflow
        let mut v = to[i] + carry;
        let (min, max) = (MIN[i], MAX[i]);
        carry = 0.0;
        if i == DAY {
            (v, carry) = wrap_day(v, to[MONTH], to[YEAR]);
        } else if v < min || v >= max + min {
            carry = ((v - min) / max).floor();
            v -= carry * max;
        }
        to[i] = v; // save the new value
    }
    // handle overflows in timezone
    if time[ZONE_HOUR].is_defined() {
        let minutes = to[ZONE_HOUR] * 60.0 + to[ZONE_MINUTE];
        (to[ZONE_HOUR], to[ZONE_MINUTE]) = split_zone(minutes);
    }
    let mut parts = Parts::default();
    for (part, v) in parts.iter_mut().zip(to).take(count) {
        *part = v.into();
    }
    (parts, rounded)
}

/// Bring the day into the range of its month. Returns the new day and the change of the month.
fn wrap_day(mut day: f64, month: f64, year: f64) -> (f64, f64) {
    let days = |carry: f64| days_in_month((month + carry) as i64, year as i64) as f64;
    // the calendar is the same after 400 years (this isn't necessary, but faster)
    let cycles = (day / 146_097.0).floor();
    day -= cycles * 146_097.0;
    let mut carry = cycles * 4800.0;
    if day < 1.0 {
        while day < 1.0 {
            // add number of days in previous month
            carry -= 1.0;
            day += days(carry);
        }
    } else if day >= 29.0 {
        loop {
            // test against number of days in current month
            let n = days(carry);
            if day <= n {
                break;
            }
            day -= n;
            carry += 1.0;
            if day <= 28.0 {
                break;
            }
        }
    }
    (day, carry)
}

/// Hours and minutes of a time zone. Both are negative if it is.
fn split_zone(minutes: f64) -> (f64, f64) {
    let minutes = if minutes == 0.0 { minutes } else { minutes + 0.5f64.copysign(minutes) }; // avoid round-off errors
    let hours = int(minutes / 60.0);
    (hours, int(minutes - hours * 60.0))
}

/// `int($n)`: there is no negative zero.
fn int(n: f64) -> f64 {
    n.trunc() + 0.0
}

/// Arguments of `timegm` for a split time, without the fraction of the seconds, which is
/// returned separately. A date or time that was missing in the original is replaced by the start
/// of the year 2000.
fn time_fields(time: &Parts, original: &Parts) -> ([Sv; 6], f64) {
    let (has_date, has_time) = (original[YEAR].is_defined(), original[HOUR].is_defined());
    let date = |i: usize, default: i64| if has_date { time[i].clone() } else { default.into() };
    let part = |i: usize| if has_time { time[i].clone() } else { 0.into() };
    let month = num::sub(&date(MONTH, 1), &1.into()); // month should start from 0
    let n = part(SECOND).to_num();
    let fields = [num::int(&part(SECOND)), part(4), part(HOUR), date(DAY, 1), month, date(YEAR, 2000)];
    (fields, n - n.trunc())
}

/// Save the difference between two times for next time.
fn save_offset(offset: &HashRef, mode: Option<&'static str>, time: &Parts, to: &Parts, rounded: f64) {
    let mut offset = offset.borrow_mut();
    let ((from, from_fraction), (fields, fraction)) = (time_fields(time, time), time_fields(to, time));
    // not a problem if this fails since we'll just try again next time, so don't return error message
    if let (Some(mode), Ok(t2), Ok(t1)) = (mode, time::timegm(fields), time::timegm(from)) {
        let diff = fraction - from_fraction + rounded;
        offset.insert(mode.into(), num::add(&diff.into(), &num::sub(&t2, &t1)));
    }
    if time[ZONE_HOUR].is_defined() {
        let change = |i: usize| to[i].to_num() - time[i].to_num();
        offset.insert("Timezone".into(), (change(ZONE_HOUR) * 60.0 + change(ZONE_MINUTE)).into());
    }
}

/// Apply the shift from previously calculated offsets.
fn shift_by_offset(offset: &HashRef, mode: Option<&'static str>, time: &Parts, decimals: i32) -> Result<Parts, PStr> {
    let offset = offset.borrow();
    let get = |key: &str| offset.get(key.as_bytes()).cloned().unwrap_or_default();
    let mut to = Parts::default();
    // apply the previous date/time shift if necessary
    if let Some(mode) = mode {
        let (fields, fraction) = time_fields(time, time);
        let mut t = num::add(&time::timegm(fields)?, &fraction.into());
        t = num::add(&t, &get(mode)); // apply the shift
        // save fractional seconds in shifted time
        let whole = num::int(&t);
        let mut fraction = num::sub(&t, &whole).to_num();
        t = whole;
        // must account for any rounding that could occur
        if fraction + 0.5 * 10f64.powf((-decimals).into()) >= 1.0 {
            t = num::add(&t, &1.into());
            fraction = 0.0;
        }
        let tm = time::gmtime_sv(Some(&t)).unwrap_or_default();
        let seconds = tm.sec as f64 + fraction; // add the fractional seconds back in
        let values = [tm.year + 1900, tm.mon + 1, tm.mday, tm.hour, tm.min].map(Sv::from);
        to[YEAR..SECOND].clone_from_slice(&values);
        to[SECOND] = seconds.into();
    }
    // apply the previous timezone shift if necessary
    if time[ZONE_HOUR].is_defined() {
        let minutes = time[ZONE_HOUR].to_num() * 60.0 + time[ZONE_MINUTE].to_num() + get("Timezone").to_num();
        let (h, m) = split_zone(minutes);
        (to[ZONE_HOUR], to[ZONE_MINUTE]) = (h.into(), m.into());
    }
    Ok(to)
}

/// Insert shifted time components back into original string.
fn insert_parts(val: &PStr, time: &Parts, mut to: Parts) -> PStr {
    let mut val = val.clone();
    let mut pos = 0;
    let is_same = |to: &Parts, i: usize| to[i].to_num() == time[i].to_num();
    for i in 0..to.len() {
        if time[i].is_undef() || to[i].is_undef() {
            continue;
        }
        let mut sign = "";
        let found = if i != ZONE_HOUR {
            let Some(m) = rx!(r"(?=\d|\.\d)\d*(\.\d*)?").captures_at(&val, pos) else { break };
            if is_same(&to, i) {
                pos = m.end();
                continue;
            }
            m
        } else {
            if is_same(&to, i) && is_same(&to, i + 1) {
                break;
            }
            let Some(m) = rx!(r"[-+](?=\d|\.\d)\d*(\.\d*)?").captures_at(&val, pos) else { break };
            sign = "+";
            if to[i].to_num() < 0.0 || to[i + 1].to_num() < 0.0 {
                sign = "-";
                (to[i], to[i + 1]) = (num::neg(&to[i]), num::neg(&to[i + 1]));
            }
            m
        };
        let width = (found.end() - found.start() - sign.len()) as i64;
        let new = match found.get(1).map_or(0, |d| d.len() as i64 - 1) {
            0 => psprintf!("%s%0*d", sign, width, to[i].clone()),
            decimals => psprintf!("%s%0*.*f", sign, width, decimals, to[i].clone()),
        };
        pos = found.start() + new.len();
        val = [found.before(), &new, found.after()].concat().into();
    }
    val
}

/// `ShiftTime($val, $shift, $dir, $shiftOffset)`: shift a date, a time or both. `dir` is 1 or
/// -1, or 0 for the sign of the shift. The change is stored in `offset` and used for all later
/// calls with it, so that months are the same number of days in all of them.
///
/// @perl Image::ExifTool::ShiftTime
pub fn shift_time(val: &mut PStr, shift: &[u8], dir: i64, offset: Option<&HashRef>) -> Result<(), PStr> {
    let (mut shift, mut dir) = (shift, dir);
    if dir == 0 {
        dir = if shift.starts_with(b"-") { -1 } else { 1 };
        shift = shift.strip_prefix(b"-").or(shift.strip_prefix(b"+")).unwrap_or(shift);
    }
    // figure out what we are dealing with (time, date or date/time)
    let Some(mut time) = split_time(val, None) else {
        return Err([b"Invalid time string (", &val[..], b")"].concat().into());
    };
    let mode = match (time[YEAR].is_defined(), time[HOUR].is_defined()) {
        (true, _) if time[YEAR].str_eq("0000") => return Err("Can't shift from year 0000".into()),
        (true, true) => Some("DateTime"),
        (true, false) => Some("Date"),
        (false, true) => Some("Time"),
        (false, false) => None,
    };
    // get number of digits after the seconds decimal point
    let decimals = rx!(r"\.(\d+)").captures(&time[SECOND].to_pstr()).map_or(0, |m| m[1].len() as i32);
    let is_known = |h: &&HashRef, key: &str| h.borrow().get(key.as_bytes()).is_some_and(Sv::is_defined);
    let known = offset
        .filter(|h| mode.is_some_and(|m| is_known(h, m)))
        .filter(|h| time[ZONE_HOUR].is_undef() || is_known(h, "Timezone"));
    // change 'Z' timezone to '+00:00' only if necessary
    let mut add_zone = |time: &mut Parts| {
        let start = val.strip_suffix(b"\n").unwrap_or(val);
        if let (true, Some(date)) = (time[ZONE_HOUR].is_undef(), start.strip_suffix(b"Z")) {
            *val = [date, b"+00:00", &val[start.len()..]].concat().into();
            (time[ZONE_HOUR], time[ZONE_MINUTE]) = (Sv::Int(0), Sv::Int(0));
        }
    };
    let to = if let Some(offset) = known {
        if offset.borrow().get(&b"Timezone"[..]).is_some_and(Sv::truthy) {
            add_zone(&mut time);
        }
        shift_by_offset(offset, mode, &time, decimals)?
    } else {
        // apply date/time shift the hard way
        let Some(parts) = split_time(shift, Some(&time)) else {
            return Err([b"Invalid shift string (", shift, b")"].concat().into());
        };
        if parts[ZONE_HOUR].is_defined() {
            add_zone(&mut time);
        }
        let (to, rounded) = shift_components(&time, &parts, dir as f64, decimals);
        if let Some(offset) = offset {
            save_offset(offset, mode, &time, &to, rounded);
        }
        to
    };
    *val = insert_parts(val, &time, to);
    Ok(())
}

/// `CheckShift($type, $shift)`: is this a valid shift for a tag? `kind` is the `Shift` attribute
/// of its definition.
///
/// @perl Image::ExifTool::CheckShift
pub fn check_shift(kind: &str, shift: &[u8]) -> Result<(), PStr> {
    if kind != "Time" {
        return Err(format!("Unknown shift type ({kind})").into());
    }
    if !matches!(shift.first(), Some(b'+' | b'-')) {
        return Err("No shift direction".into());
    }
    // do a test shift to validate the shift string
    shift_time(&mut "2005:11:02 09:00:13.25-04:00".into(), shift, 0, None)
}

impl ExifTool {
    /// `$self->ApplyShift($func, $shift, $val, $nvHash)`: shift the raw value of a tag, and store
    /// the result as its new value. `kind` is "Time" or "Number".
    ///
    /// @perl Image::ExifTool::ApplyShift, Image::ExifTool::ShiftNumber
    pub fn apply_shift(&mut self, kind: &str, shift: &PStr, val: &Sv, nv: &NvRef) -> Result<(), PStr> {
        // get shift direction from first character in shift string
        let dir = if shift.starts_with(b"-") { -1 } else { 1 };
        let shift = shift.strip_prefix(b"-").or(shift.strip_prefix(b"+")).unwrap_or(shift);
        let offset = match &*nv.shift_offset.borrow() {
            Sv::Hash(h) => h.clone(),
            _ => HashRef::default(),
        };
        *nv.shift_offset.borrow_mut() = Sv::Hash(offset.clone());
        // shift is applied to ValueConv value, so we must ValueConv-Shift-ValueConvInv
        let mut val = self.convert_for_shift(&nv.tag, "ValueConv", nv.tag.value_conv(), val.clone())?;
        val = checked(|| match kind {
            "Time" => {
                let mut time = val.to_pstr();
                shift_time(&mut time, shift, dir, Some(&offset)).map(|()| time.into())
            }
            "Number" => {
                let shift = num::numify_warn(&shift.into(), "multiplication (*)");
                if val.is_undef() {
                    warn("Use of uninitialized value $val in addition (+)\n");
                    return Ok(num::mul(&shift, &dir.into()));
                }
                Ok(num::add(&num::numify_warn(&val, "addition (+)"), &num::mul(&shift, &dir.into())))
            }
            _ => Err(format!("Undefined subroutine &Image::ExifTool::Shift{kind} called").into()),
        })?;
        val = self.convert_for_shift(&nv.tag, "ValueConvInv", nv.tag.value_conv_inv(), val)?;
        *nv.value.borrow_mut() = Some(vec![val]);
        Ok(())
    }

    fn convert_for_shift(&mut self, tag: &TagRef, name: &str, conv: Option<Conv>, val: Sv) -> Result<Sv, PStr> {
        match conv {
            None => Ok(val),
            Some(Conv::Code(c)) => checked(|| self.call_conv(&c, val)),
            Some(Conv::Expr(e)) => {
                let mut vars = Vars::new();
                vars.set("val", val);
                vars.set("tag", tag.name());
                vars.set("self", Sv::Et);
                checked(|| self.eval_expr(&e, &mut vars))
            }
            Some(_) => Err(format!("Can't handle {name} for {} in ApplyShift()", tag.name()).into()),
        }
    }
}

/// Run something where a warning is an error.
fn checked(f: impl FnOnce() -> Result<Sv, PStr>) -> Result<Sv, PStr> {
    globals::set_warning(None);
    let result = catch_warnings(f);
    if let Err(e) = result {
        return Err(globals::clean_warning(Some(&e)).unwrap_or_default());
    }
    match globals::clean_warning(None) {
        Some(warning) => Err(warning),
        None => result,
    }
}

/// `ShiftTime($val, $shift, $dir, $shiftOffset)` called from an expression, where the last two
/// are optional. The value is changed. If there is only a shift, this is the value of `$_`.
fn shift_time_sub(a: &mut [Sv]) -> Sv {
    if let [shift] = a {
        let topic = symtab::topic();
        let args = &mut [topic.get(), shift.clone()];
        let error = shift_time_sub(args);
        topic.set(std::mem::take(&mut args[0]));
        return error;
    }
    let [val, shift, rest @ ..] = a else {
        // (without arguments, both are undefined)
        return shift_time_sub(&mut [Sv::Undef, Sv::Undef]);
    };
    let dir = rest.first().map_or(0, Sv::to_int);
    let offset = match rest.get(1) {
        Some(Sv::Hash(h)) => Some(h),
        _ => None,
    };
    if dir == 0 && shift.is_undef() {
        num::warn_undef_var("$shift", "substitution (s///)");
    }
    let mut time = val.to_pstr();
    match shift_time(&mut time, &shift.to_pstr(), dir, offset) {
        Ok(()) => {
            *val = time.into();
            Sv::Undef
        }
        Err(e) => {
            for (text, arg, name) in [("Invalid time", &*val, "$val"), ("Invalid shift", &*shift, "$shift")] {
                if e.starts_with(text.as_bytes()) && arg.is_undef() {
                    num::warn_undef_var(name, "concatenation (.) or string");
                }
            }
            e.into()
        }
    }
}

crate::subs! { "Image::ExifTool" =>
    Mut ShiftTime = |_, a| shift_time_sub(a);
    Val CheckShift = |_, a| {
        let [kind, shift] = [0, 1].map(|i| a.get(i).cloned().unwrap_or_default());
        check_shift(&kind.to_text(), &shift.to_pstr()).err().into()
    };
    Val DaysInMonth = |_, a| {
        let [month, year] = [0, 1].map(|i| a.get(i).map_or(0, Sv::to_int));
        days_in_month(month, year).into()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compared with Perl.
    #[test]
    fn days() {
        let days = |m, y| days_in_month(m, y);
        assert_eq!([days(1, 2000), days(2, 2000), days(2, 1900), days(2, 2023), days(2, 2024)], [31, 29, 28, 28, 29]);
        let far = [days(0, 2000), days(-9, 2001), days(14, 1999), days(26, 1998), days(18, 2000)];
        assert_eq!(far, [31, 31, 29, 29, 30]);
    }

    /// `ShiftTime("-1:0:0 0")` changes `$_`.
    #[test]
    fn shift_of_topic() {
        let topic = symtab::topic();
        topic.set("2005:11:02 09:00:13");
        assert!(shift_time_sub(&mut ["-1:0:0 0".into()]).is_undef());
        assert_eq!(topic.get().to_text(), "2004:11:02 09:00:13");
        assert_eq!(shift_time_sub(&mut ["x".into()]).to_text(), "Invalid shift string (x)");
        topic.set(Sv::Undef);
    }
}
