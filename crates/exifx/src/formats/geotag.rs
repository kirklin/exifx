// SPDX-License-Identifier: GPL-3.0-or-later
//! Geotagging: read GPS track logs, determine the position for the date and time of an image, and
//! set the new values of the GPS tags. Port of `Geotag.pm`.
//!
//! The raw value of the Geotag tag is a hash with the data of all tracks that were loaded:
//!
//! - `Points`: hash of GPS fixes by their Unix time
//! - `Times`: sorted list of these times
//! - `NoDate`: flag if some points have no date (they are relative to 1970:01:01)
//! - `IsDate`: flag if some points have a date
//! - `Has`: flags for the available information (pos, track, alt, orient, atemp, err, dop)
//! - `DateTimeOnly`: flag to write only the date and time
//!
//! Each fix is a hash that may contain:
//!
//! - `lat`, `lon`: signed latitude and longitude (required)
//! - `alt`: signed altitude (m)
//! - `time`: time of the fix in UTC as XML string
//! - `fixtype`: type of fix ("none", "2d", "3d", "dgps" or "pps")
//! - `pdop`, `hdop`, `vdop`: dilution of precision
//! - `sats`: list of active satellites, separated by commas
//! - `nsats`: number of active satellites
//! - `track`: track heading (degrees true)
//! - `dir`: image direction (degrees true)
//! - `pitch`, `roll`: angles (degrees)
//! - `speed`: speed (knots)
//! - `atemp`, `err`: ambient temperature, and horizontal positioning error
//! - `first`: flag for the first fix of a track
//! - `isDate`: flag if the time includes a date (NMEA and IGC)
//! - `span`: number of the time span (KML)
//! - "_" and the name of a tag: user-defined tags

use crate::engine::convert::{convert_unix_time, get_unix_time, time_zone_string};
use crate::engine::globals;
use crate::engine::value::ValueType;
use crate::engine::{files, ExifTool};
use crate::perl::eval::Vars;
use crate::perl::num::{self, fmt_num};
use crate::perl::{die, time, warn, ArrayRef, HashRef, Hv, PStr, Sv, Var};
use crate::write::writer::SetOpts;
use crate::{pdata, psprintf, rx};
use std::cell::RefCell;
use std::rc::Rc;

/// `join '', $a, $b...`
macro_rules! join {
    ($($part:expr),+) => {{
        let mut out = Vec::new();
        $( out.extend_from_slice(::std::convert::AsRef::<[u8]>::as_ref(&$part)); )+
        PStr::from(out)
    }};
}

mod track_log;

pub use track_log::load_track_log;

crate::subs! { "Image::ExifTool::Geotag" =>
    Val LoadTrackLog = |et, a| load_track_log(et, &arg(a, 1).unwrap_or_default()).unwrap_or_else(die);
    Val SetGeoValues = |et, a| set_geo_values(et, arg(a, 1), arg(a, 2).as_ref()).map_or_else(die, Sv::from);
    Val ConvertGeosync = |et, a| convert_geosync(et, &arg(a, 1).unwrap_or_default()).unwrap_or_else(die);
    Val GetTime = |_, a| track_log::get_time(&arg(a, 0).unwrap_or_default()).map_or_else(die, Sv::from);
    Val PrintFixTime = |_, a| print_fix_time(a.first().unwrap_or(&Sv::Undef)).into();
    List SplitCSV = |_, a| {
        let vals = track_log::split_csv(&arg(a, 0).unwrap_or_default(), &arg(a, 1).unwrap_or_default());
        vals.into_iter().map(Sv::from).collect()
    };
    Val JITTER = |_, _| Sv::Int(track_log::JITTER as i64);
}

fn arg(args: &[Sv], i: usize) -> Option<PStr> {
    args.get(i).filter(|v| v.is_defined()).map(Sv::to_pstr)
}

/// Seconds per day.
const SECS_PER_DAY: f64 = 86400.0;

thread_local! {
    /// `%userTag`: user-defined XML tags. The key is the name in lower case, the value the name of
    /// the tag to write with a leading underscore (this prevents conflicts).
    static USER_TAGS: RefCell<Hv> = RefCell::default();
}

/// Name of the information for a user-defined tag of a track log.
fn user_tag(lc_name: &[u8]) -> Option<PStr> {
    USER_TAGS.with_borrow(|tags| tags.get(lc_name).map(Sv::to_pstr))
}

/// Read the names of user-defined tags from the `GeoUserTag` option.
///
/// @perl Image::ExifTool::Geotag::InitUserTags
fn init_user_tags(et: &mut ExifTool) {
    let mut tags = Hv::new();
    let option = et.options.geo_user_tag.clone();
    if option.truthy() {
        for item in rx!(r"\s*,\s*").split(&option.to_pstr(), 0) {
            let Some(m) = rx!(r"^(.+)=(.+)$").captures(&item) else { continue };
            let name = m[2].to_ascii_lowercase();
            if xml_tag(&name).is_some_and(|tag| !tag.is_empty()) {
                et.warn([b"User-defined GPX tag '", &m[2], b"' conflicts with existing tag"].concat());
                continue;
            }
            tags.insert(name.into(), Sv::from([b"_", &m[1]].concat()));
        }
    }
    USER_TAGS.set(tags);
}

/// `%xmlTag`: XML elements and attributes that we recognize, by their names in lower case. The
/// name is empty for elements that contain a fix.
fn xml_tag(lc_name: &[u8]) -> Option<&'static str> {
    pdata!("Geotag.pm/xmlTag").lookup(lc_name).map(|n| n.text())
}

/// `%keyCategory`: category of some of the information.
fn key_category(key: &[u8]) -> Option<&'static str> {
    Some(match key {
        b"track" | b"speed" => "track",
        b"alt" => "alt",
        b"dir" | b"pitch" | b"roll" => "orient",
        b"hdop" | b"pdop" | b"vdop" => "dop",
        _ => return None,
    })
}

/// `%fixInfoKeys`: fix information for each of our general categories.
const FIX_INFO_KEYS: [(&str, &[&str]); 7] = [
    ("pos", &["lat", "lon"]),
    ("track", &["track", "speed"]),
    ("alt", &["alt"]),
    ("orient", &["dir", "pitch", "roll"]),
    ("atemp", &["atemp"]),
    ("err", &["err"]),
    ("dop", &["hdop", "vdop", "pdop"]),
];

/// `%sepTags`: information which may exist separately in some formats (e.g. CSV), and other
/// information that we don't want to scan outwards for.
fn is_separate(key: &[u8]) -> bool {
    matches!(key, b"dir" | b"pitch" | b"roll" | b"track" | b"speed" | b"hdop" | b"pdop" | b"vdop")
}

/// Conversion factor from knots to a unit of GPSSpeed (standard EXIF units only), and the unit.
/// Lower case and other names of the units are allowed.
fn speed_unit(unit: &[u8]) -> Option<(f64, &'static str)> {
    match unit {
        b"K" | b"k" | b"km/h" => Some((1.852, "K")),
        b"M" | b"m" | b"mph" => Some((1.150779448, "M")),
        _ => None,
    }
}

/// `$$hash{$key}`
fn get(hash: &HashRef, key: &str) -> Sv {
    hash.borrow().get(key.as_bytes()).cloned().unwrap_or_default()
}

/// `$$hash{$key} = $val`
fn set(hash: &HashRef, key: impl Into<PStr>, val: impl Into<Sv>) {
    hash.borrow_mut().insert(key.into(), val.into());
}

/// The GPS fix for a time.
fn fix_at(points: &HashRef, time: &Sv) -> Option<HashRef> {
    match points.borrow().get(&time.to_pstr()) {
        Some(Sv::Hash(fix)) => Some(fix.clone()),
        _ => None,
    }
}

/// `$et->GetNewValue($name)` for a tag with a hash as raw value.
fn new_value_hash(et: &mut ExifTool, name: &str) -> Option<HashRef> {
    match et.get_new_extra(name).0 {
        Some(Sv::Hash(h)) => Some(h),
        _ => None,
    }
}

/// Second, minute, hour, day, month (1-12) and year.
type Fields<'a> = [&'a [u8]; 6];

/// The arguments of the functions of `Time::Local`.
fn local_args(f: Fields) -> [Sv; 6] {
    let mut args = f.map(Sv::from);
    args[4] = num::sub(&num::numify_warn(&args[4], "subtraction (-)"), &Sv::Int(1));
    args
}

/// Unix time of a date and time in UTC, or the error of Perl if one of the numbers is out of
/// range.
fn time_gm(f: Fields) -> Result<f64, PStr> {
    time::timegm(local_args(f)).map(|t| t.to_num())
}

/// `GetUnixTime($str, $isLocal)`, with the error for a date and time that isn't valid.
fn unix_time(s: &[u8], is_local: i64) -> Result<Option<Sv>, PStr> {
    if let Some(t) = get_unix_time(s, is_local) {
        return Ok(Some(t));
    }
    match rx!(r"^(\d+)[-:](\d+)[-:](\d+)\s+(\d+):(\d+):(\d+)").captures(s) {
        Some(m) => time_gm([&m[6], &m[5], &m[4], &m[3], &m[2], &m[1]]).map(|_| None),
        None => Ok(None),
    }
}

/// `TimeZoneString([$sec,$min,$hour,$day...], $time)`: difference between a local time and the
/// date and time in UTC for a Unix time.
fn time_zone_at(local: Fields, time: f64) -> String {
    let [_, min, hour, day, ..] = local.map(|v| Sv::from(v).to_int());
    let gm = time::gmtime(time as i64);
    let mut minutes = hour * 60 + min - (gm.hour * 60 + gm.min);
    if day != gm.mday {
        // account for case where one date wraps to the first of the next month
        let days = match day - gm.mday {
            d @ (1 | -1) => d,
            _ if day == 1 => 1,
            _ => -1,
        };
        // adjust for the +/- one day difference
        minutes += days * 24 * 60;
    }
    time_zone_string(minutes)
}

/// Print the time of a fix (in UTC, with fractional seconds).
///
/// @perl Image::ExifTool::Geotag::PrintFixTime
fn print_fix_time(time: &Sv) -> PStr {
    [&convert_unix_time(time, false, Some(3))[..], b" UTC"].concat().into()
}

/// Information of the fixes at some times, with leading indent and trailing newline.
///
/// @perl Image::ExifTool::Geotag::PrintFix
fn print_fix(points: &HashRef, times: &[&Sv]) -> Vec<u8> {
    let mut out = Vec::new();
    for time in times {
        out.extend_from_slice(b"    ");
        out.extend_from_slice(&print_fix_time(time));
        out.extend_from_slice(b" -");
        if let Some(fix) = fix_at(points, time) {
            let fix = fix.borrow();
            let mut info: Vec<_> = fix.iter().filter(|(k, v)| *k != "time" && v.is_defined()).collect();
            info.sort_by(|a, b| a.0.cmp(b.0));
            for (key, val) in info {
                out.push(b' ');
                out.extend_from_slice(key);
                out.push(b'=');
                val.append_to(&mut out);
            }
        }
        out.push(b'\n');
    }
    out
}

/// Index of the last time before the given one, and of the first one that isn't. The time must
/// be between the first and the last of the list.
fn surrounding(times: &[Sv], time: f64) -> (usize, usize) {
    let (mut i0, mut i1) = (0, times.len().saturating_sub(1));
    while i1 > i0 + 1 {
        let pt = (i0 + i1) / 2;
        if time < times[pt].to_num() {
            i1 = pt;
        } else {
            i0 = pt;
        }
    }
    (i0, i1)
}

/// Interpolation factor for a time between two others.
fn factor(time: f64, t0: f64, t1: f64) -> f64 {
    if t1 == t0 { 0.0 } else { (time - t0) / (t1 - t0) }
}

/// `$v1 * $f + $v0 * (1 - $f)`
fn interpolate(v0: &Sv, v1: &Sv, f: f64) -> Sv {
    num::add(&num::mul(v1, &Sv::Num(f)), &num::mul(v0, &Sv::Num(1.0 - f)))
}

/// Difference between GPS time and the time of the camera for a Unix time, from the Geosync tag.
///
/// @perl Image::ExifTool::Geotag::ApplySyncCorr
fn sync_correction(et: &mut ExifTool, time: f64) -> Option<f64> {
    let sync = new_value_hash(et, "Geosync")?;
    let Sv::Array(times) = get(&sync, "Times") else {
        return Some(get(&sync, "Offset").to_num()); // use fixed time offset
    };
    // find the nearest 2 sync points
    let times = times.borrow();
    let (i0, i1) = surrounding(&times, time);
    let (Some(t0), Some(t1)) = (times.get(i0), times.get(i1)) else { return Some(0.0) };
    // interpolate/extrapolate to account for linear camera clock drift
    let points = get(&sync, "Points");
    let offset = |t: &Sv| points.as_hash().and_then(|p| p.get(&t.to_pstr()).map(Sv::to_num)).unwrap_or(0.0);
    let f = factor(time, t0.to_num(), t1.to_num());
    Some(offset(t1) * f + offset(t0) * (1.0 - f))
}

/// Date and time in a value of the Geotime tag.
struct GeoTime {
    /// Unix time
    time: f64,
    /// There was no date.
    no_date: bool,
    /// Verbose message about the synchronization and the time zone.
    comment: String,
}

/// A track log with the options for the interpolation.
struct Track<'a> {
    et: &'a mut ExifTool,
    points: HashRef,
    times: ArrayRef,
    has: HashRef,
    /// `$$geotag{DateTimeOnly}`
    date_time_only: bool,
    /// `GeoMaxIntSecs` and `GeoMaxExtSecs`: maximum time from the nearest GPS fix when a position
    /// is still considered valid.
    max_int_secs: Sv,
    max_ext_secs: f64,
    /// Index of the nearest fix if this isn't an interpolation (`$iExt`).
    nearest: Option<usize>,
    /// Direction to scan from there: -1, 1 or 0 for both (`$iDir`).
    direction: i64,
}

/// The result of [`Track::find`].
struct Position {
    fix: HashRef,
    time: f64,
    no_date: bool,
}

impl Track<'_> {
    fn new(et: &mut ExifTool, geotag: HashRef) -> Track<'_> {
        let hash = |key: &str| match get(&geotag, key) {
            Sv::Hash(h) => h,
            _ => HashRef::default(),
        };
        let (points, has) = (hash("Points"), hash("Has"));
        let times = match get(&geotag, "Times") {
            Sv::Array(times) => times,
            _ => {
                // generate sorted timestamp list for binary search
                let mut times: Vec<(f64, Sv)> =
                    points.borrow().keys().map(Sv::from).map(|k| (k.to_num(), k)).collect();
                times.sort_by(|a, b| a.0.total_cmp(&b.0));
                let times = Rc::new(Var::new(times.into_iter().map(|(_, k)| k).collect::<Vec<_>>()));
                set(&geotag, "Times", Sv::Array(ArrayRef::clone(&times)));
                times
            }
        };
        // use 30 minutes for a default
        let max_int_secs = et.options.geo_max_int_secs.clone().or(1800);
        let max_ext_secs = et.options.geo_max_ext_secs.clone().or(1800).to_num();
        let date_time_only = get(&geotag, "DateTimeOnly").truthy();
        Track { et, points, times, has, date_time_only, max_int_secs, max_ext_secs, nearest: None, direction: 0 }
    }

    /// Print a message with some fixes at a high verbose level.
    fn print_fixes(&self, msg: &str, times: &[&Sv]) {
        if self.et.verbose() > 2 {
            self.et.vprint(2, [msg.as_bytes(), &print_fix(&self.points, times)].concat());
        }
    }

    /// Convert the value of the Geotime tag to UTC and apply the time synchronization.
    fn geo_time(&mut self, val: &[u8]) -> Result<Option<GeoTime>, PStr> {
        let date_time = rx!(r"^(\d{4}):(\d+):(\d+)\s+(\d+):(\d+):(\d+)(\.\d*)?(Z|([-+])(\d+):(\d+))?");
        let time_only = rx!(r"^(\d{2}):(\d+):(\d+)(\.\d*)?(Z|([-+])(\d+):(\d+))?");
        let (m, i) = match date_time.captures(val) {
            Some(m) => (m, 4),
            None => match time_only.captures(val) {
                Some(m) => (m, 1),
                None => return Ok(None),
            },
        };
        let no_date = i == 1;
        // use Jan. 2 to avoid going negative after tz adjustment
        let [year, mon, day] = if no_date { [&b"1970"[..], b"1", b"2"] } else { [&m[1], &m[2], &m[3]] };
        let fields = [&m[i + 2], &m[i + 1], &m[i], day, mon, year];
        let has_zone = m.get(i + 4).is_some();
        let mut time = if has_zone {
            // use timezone from date/time value
            let minutes = m.int(i + 6) * 60 + m.int(i + 7);
            time_gm(fields)? - (if &m[i + 5] == b"-" { -minutes } else { minutes } * 60) as f64
        } else {
            // assume local timezone
            time::timelocal(local_args(fields))?.to_num()
        };
        // add fractional seconds
        time += m.get(i + 3).map_or(0.0, |s| Sv::from(s).to_num());

        // bring UTC time back to Jan. 1 if no date is given
        if no_date {
            time -= (time / SECS_PER_DAY).trunc() * SECS_PER_DAY;
        }
        // apply time synchronization if available
        let sync = sync_correction(self.et, time);
        time += sync.unwrap_or(0.0);

        let mut comment = String::new();
        if self.et.verbose() > 1 {
            if let Some(sync) = sync {
                comment += &psprintf!(" (incl. Geosync offset of %+.3f sec)", sync).to_text();
            }
            if !has_zone {
                comment += &format!(" (local timezone is {})", time_zone_at(fields, time));
            }
        }
        Ok(Some(GeoTime { time, no_date, comment }))
    }

    /// Get the position for a date and time. If there is no date, or none of the fixes is near
    /// enough but some have no date, only the time is used.
    fn find(&mut self, mut val: PStr, no_date: bool) -> Result<Result<Position, &'static str>, PStr> {
        let mut err = "";
        let mut second_try = false;
        loop {
            if self.times.borrow().is_empty() && !self.date_time_only {
                return Ok(Err("GPS track is empty"));
            }
            let Some(t) = self.geo_time(&val)? else {
                return Ok(Err("Invalid date/time (use YYYY:mm:dd HH:MM:SS[.ss][+/-HH:MM|Z])"));
            };
            let time = t.time;
            if self.et.verbose() > 1 && !second_try {
                let out = [b"  Geotime value:   ", &print_fix_time(&Sv::Num(time))[..], t.comment.as_bytes(), b"\n"];
                self.et.options.text_out.write(out.concat());
            }
            match self.fix_for(time) {
                Ok(fix) => return Ok(Ok(Position { fix, time, no_date: t.no_date })),
                Err(e) if err.is_empty() => err = e,
                Err(_) => {}
            }
            // try again with no date since some of our track points are date-less
            match rx!(r"^\S+\s+").captures(&val) {
                Some(m) if no_date && !t.no_date => val = m.after().into(),
                _ => return Ok(Err(err)),
            }
            second_try = true;
        }
    }

    /// Interpolate the GPS track, or use the nearest fix.
    fn fix_for(&mut self, time: f64) -> Result<HashRef, &'static str> {
        let times = self.times.clone();
        let times = times.borrow();
        let (Some(first), Some(last)) = (times.first(), times.last()) else {
            return Ok(HashRef::default()); // dummy fix to geotag date/time only
        };
        let (t0, t1) = (first.to_num(), last.to_num());
        let (t, too_far, error, label, i, dir) = if time < t0 {
            let too_far = time < t0 - self.max_ext_secs;
            (first, too_far, "Time is too far before track", "  Track start:     ", 0, 1)
        } else if time > t1 {
            let too_far = time > t1 + self.max_ext_secs;
            (last, too_far, "Time is too far beyond track", "  Track end:       ", times.len() - 1, -1)
        } else {
            return self.fix_between(time, &times);
        };
        if too_far {
            if self.et.verbose() > 2 {
                self.et.vprint(2, [label.as_bytes(), &print_fix_time(t), b"\n"].concat());
            }
            return self.too_far(error);
        }
        (self.nearest, self.direction) = (Some(i), dir);
        self.print_fixes("  Taking pos from fix:\n", &[t]);
        fix_at(&self.points, t).ok_or(error)
    }

    /// There is no fix for a time, but the date and time may be written.
    fn too_far(&self, error: &'static str) -> Result<HashRef, &'static str> {
        if self.date_time_only { Ok(HashRef::default()) } else { Err(error) }
    }

    /// Get the position for a time between two fixes.
    fn fix_between(&mut self, time: f64, times: &[Sv]) -> Result<HashRef, &'static str> {
        const TOO_FAR: &str = "Time is too far from nearest GPS fix";
        // find nearest 2 points in time
        let (i0, i1) = surrounding(times, time);
        let (k0, k1) = (&times[i0], &times[i1]);
        let (t0, t1) = (k0.to_num(), k1.to_num());
        let (Some(p0), Some(p1)) = (fix_at(&self.points, k0), fix_at(&self.points, k1)) else { return Err(TOO_FAR) };
        // check to see if we are extrapolating before the first entry in a track
        let is_first = get(&p1, "first").truthy() && self.max_int_secs.truthy();
        let max_secs = if is_first { self.max_ext_secs } else { self.max_int_secs.to_num() };
        // find nearest fix
        let i = if time - t0 < t1 - time { i0 } else { i1 };
        let nearest = &times[i];
        self.nearest = Some(i);
        // don't interpolate if fixes are too far apart
        // (but always interpolate fixes inside the same TimeSpan)
        let (s0, s1) = (get(&p0, "span"), get(&p1, "span"));
        if t1 - t0 > max_secs && !(s0.truthy() && s1.truthy() && s0.num_eq(&s1)) {
            // treat as an extrapolation -- use nearest fix if close enough
            let diff = (time - nearest.to_num()).abs();
            if diff > self.max_ext_secs {
                if self.et.verbose() > 2 {
                    let secs = format!(" ({} sec away)\n", fmt_num(diff.trunc()));
                    self.et.vprint(2, [b"  Nearest fix:     ", &print_fix_time(nearest)[..], secs.as_bytes()].concat());
                }
                return self.too_far(TOO_FAR);
            }
            self.print_fixes("  Taking pos from fix:\n", &[nearest]);
            return fix_at(&self.points, nearest).ok_or(TOO_FAR);
        }
        let f = factor(time, t0, t1);
        self.print_fixes(&format!("  Interpolating between fixes (f={}):\n", fmt_num(f)), &[k0, k1]);
        let fix = HashRef::default();
        // copy user-defined tags from nearest fix
        let source = if i == i0 { &p0 } else { &p1 };
        USER_TAGS.with_borrow(|tags| {
            for tag in tags.values().map(Sv::to_pstr) {
                let val = source.borrow().get(&tag).cloned();
                set(&fix, tag, val.unwrap_or_default());
            }
        });
        // loop through available fix information categories
        for (category, keys) in FIX_INFO_KEYS {
            if get(&self.has, category).truthy() {
                let ends = [End { i: i0, fix: p0.clone() }, End { i: i1, fix: p1.clone() }];
                self.interpolate_category(&fix, time, (category, keys), ends, times, max_secs);
            }
        }
        Ok(fix)
    }

    /// Interpolate the information of one category between two fixes.
    fn interpolate_category(
        &self,
        fix: &HashRef,
        time: f64,
        (category, keys): (&str, &[&'static str]),
        ends: [End; 2],
        times: &[Sv],
        max_secs: f64,
    ) {
        let f0 = factor(time, times[ends[0].i].to_num(), times[ends[1].i].to_num());
        // fixes with this information if it is missing from the nearest ones
        let mut others: Option<(HashRef, HashRef, f64)> = None;
        // loop through specific fix information keys
        for key in keys {
            let v = [get(&ends[0].fix, key), get(&ends[1].fix, key)];
            let ([v0, v1], f) = if v.iter().all(Sv::is_defined) {
                (v, f0)
            } else if let Some((p0, p1, f)) = &others {
                let v = [get(p0, key), get(p1, key)];
                if v.iter().any(Sv::is_undef) {
                    continue;
                }
                (v, *f)
            } else if is_separate(key.as_bytes()) {
                continue; // (don't scan outwards for some formats, eg. CSV)
            } else {
                // scan outwards looking for fixes with the required information
                let scan = |end: usize, dir: i64| {
                    let e = &ends[end];
                    match v[end].clone().defined() {
                        Some(_) => Some((times[e.i].clone(), e.fix.clone())),
                        None => self.scan_outwards(key, e.i, dir, max_secs),
                    }
                };
                let Some((t0, p0)) = scan(0, -1) else { return };
                let Some((t1, p1)) = scan(1, 1) else { return };
                // re-calculate the interpolation factor
                let f = factor(time, t0.to_num(), t1.to_num());
                let msg = format!("  Interpolating {category} between fixes (f={}):\n", fmt_num(f));
                self.print_fixes(&msg, &[&t0, &t1]);
                let v = [get(&p0, key), get(&p1, key)];
                others = Some((p0, p1, f));
                (v, f)
            };
            set(fix, *key, interpolate_info(key, v0, v1, f));
        }
    }

    /// Scan outwards for a fix containing the requested information. Returns its time and the fix.
    ///
    /// @perl Image::ExifTool::Geotag::ScanOutwards
    fn scan_outwards(&self, key: &str, start: usize, dir: i64, max_secs: f64) -> Option<(Sv, HashRef)> {
        let times = self.times.borrow();
        let t0 = times.get(start)?.to_num();
        let mut i = start as i64;
        loop {
            i += dir;
            let t = times.get(usize::try_from(i).ok()?)?;
            if (t.to_num() - t0).abs() > max_secs {
                return None; // don't look too far
            }
            if let Some(fix) = fix_at(&self.points, t).filter(|p| get(p, key).is_defined()) {
                return Some((t.clone(), fix));
            }
        }
    }

    /// Find the fix containing the specified information that is nearest to the one of the
    /// position.
    ///
    /// @perl Image::ExifTool::Geotag::FindFix
    fn find_fix(&self, key: &str) -> Option<HashRef> {
        let start = self.nearest?;
        let scan = |dir| self.scan_outwards(key, start, dir, self.max_ext_secs);
        let (time, fix) = if self.direction != 0 {
            scan(self.direction)?
        } else {
            match (scan(-1), scan(1)) {
                // both surrounding points are valid, so take the closest one
                // (this is always the first, because Perl compares them with an undefined time)
                (Some(a), Some(b)) => if -a.0.to_num() < b.0.to_num() { a } else { b },
                (a, b) => a.or(b)?,
            }
        };
        self.print_fixes(&format!("  Taking {key} from fix:\n"), &[&time]);
        Some(fix)
    }

    /// The fix with some information: the given one, or another one if it is missing there and
    /// we aren't interpolating.
    fn fix_with(&self, key: &str, fix: &HashRef) -> HashRef {
        match get(fix, key) {
            Sv::Undef => self.find_fix(key).unwrap_or_else(|| fix.clone()),
            _ => fix.clone(),
        }
    }
}

/// One of the two fixes of an interpolation.
struct End {
    i: usize,
    fix: HashRef,
}

/// Interpolate a value. The values of angles are interpolated around the circle.
fn interpolate_info(key: &str, mut v0: Sv, mut v1: Sv, f: f64) -> Sv {
    let is_cyclical = matches!(key, "lon" | "track" | "dir" | "pitch" | "roll");
    if !is_cyclical || (v1.to_num() - v0.to_num()).abs() <= 180.0 {
        return interpolate(&v0, &v1, f); // simple linear interpolation
    }
    // the acute angle spans the discontinuity, so add
    // 360 degrees to the smaller angle before interpolating
    let circle = Sv::Int(360);
    if v0.to_num() < v1.to_num() {
        // (ExifTool adds this twice, because "$a ? $b += 360 : $c += 360" doesn't mean what it seems
        // to say in Perl. So the result is wrong if a track crosses the date line from east to west.)
        v0 = num::add(&num::add(&v0, &circle), &circle);
    } else {
        v1 = num::add(&v1, &circle);
    }
    let val = interpolate(&v0, &v1, f);
    // some ranges are -180 to 180, others are 0 to 360
    let max = if matches!(key, "lon" | "pitch" | "roll") { 180.0 } else { 360.0 };
    if val.to_num() >= max { num::sub(&val, &circle) } else { val }
}

/// `SetGeoValues($et, $val, $writeGroup)`: set the new values of the GPS tags for a date and time,
/// using the track data stored in the new value of the Geotag tag. Without a date and time, the
/// tags are deleted. Returns an error message, or an empty string on success.
///
/// @perl Image::ExifTool::Geotag::SetGeoValues
pub fn set_geo_values(et: &mut ExifTool, val: Option<PStr>, write_group: Option<&PStr>) -> Result<&'static str, PStr> {
    let Some(mut val) = val else {
        delete_gps_tags(et, false, write_group);
        return Ok("");
    };
    let geotag = new_value_hash(et, "Geotag");
    // remove date if none of our fixes had date information
    if geotag.as_ref().is_some_and(|g| !get(g, "IsDate").truthy()) {
        if let Some(m) = rx!(r"^\S+\s+").captures(&val) {
            val = m.after().into();
        }
    }
    let geotag = geotag.unwrap_or_default();
    let no_date = get(&geotag, "NoDate").truthy();
    let mut track = Track::new(et, geotag);
    match track.find(val, no_date)? {
        Ok(pos) => track.set_gps_tags(&pos, write_group),
        Err(msg) => {
            delete_gps_tags(et, true, write_group);
            return Ok(msg);
        }
    }
    Ok("")
}

/// Delete the new values of all tags that we may have set, or delete the tags.
fn delete_gps_tags(et: &mut ExifTool, replace: bool, write_group: Option<&PStr>) {
    let mut opts = SetOpts { ignore_permanent: true, ..SetOpts::default() };
    if replace {
        opts.replace = Some(2); // remove existing new values
    }
    // reset user-defined GPX tags
    init_user_tags(et); // (won't be set yet because we didn't read a GPX file)
    for tag in USER_TAGS.with_borrow(|tags| tags.values().map(Sv::to_pstr).collect::<Vec<_>>()) {
        et.set_new_value(&tag[1..], Sv::Undef, &opts);
    }
    opts.group = write_group.filter(|g| g.truthy()).cloned();
    // reset any GPS values we might have already set
    for tag in [
        "GPSLatitude", "GPSLatitudeRef", "GPSLongitude", "GPSLongitudeRef",
        "GPSAltitude", "GPSAltitudeRef", "GPSDateStamp", "GPSTimeStamp", "GPSDateTime",
        "GPSTrack", "GPSTrackRef", "GPSSpeed", "GPSSpeedRef", "GPSImgDirection",
        "GPSImgDirectionRef", "GPSPitch", "GPSRoll", "CameraElevationAngle",
        "AmbientTemperature", "GPSHPositioningError", "GPSCoordinates",
        "GPSMeasureMode", "GPSDOP",
    ] {
        et.set_new_value(tag, Sv::Undef, &opts);
    }
}

impl Track<'_> {
    /// Set new GPS tag values (EXIF, or XMP if write group is 'xmp').
    fn set_gps_tags(&mut self, pos: &Position, write_group: Option<&PStr>) {
        let fix = &pos.fix;
        // write ValueConv values
        let mut opts = SetOpts { ty: Some(ValueType::ValueConv), ..SetOpts::default() };
        opts.group = write_group.filter(|g| g.truthy()).cloned();
        let group = opts.group.clone().unwrap_or_default();
        // write GPSAltitude tags if altitude included in track log, otherwise delete them
        let mut alt = get(fix, "alt");
        if alt.is_undef() && get(&self.has, "alt").truthy() {
            alt = self.find_fix("alt").map_or(Sv::Undef, |f| get(&f, "alt"));
        }
        let (lat, lon) = (get(fix, "lat"), get(fix, "lon"));
        // set QuickTime GPSCoordinates
        let mut coords = join!(lat.to_pstr(), " ", lon.to_pstr());
        let (mut gps_alt, mut gps_alt_ref) = (Sv::Undef, Sv::Undef);
        if alt.is_defined() {
            gps_alt = num::abs(&alt);
            gps_alt_ref = i64::from(alt.to_num() < 0.0).into();
            coords = join!(coords, " ", alt.to_pstr());
        }
        self.et.set_new_value("GPSCoordinates", coords, &opts);
        self.set_geolocate(&lat, &lon);
        if rx!(r"^(quicktime|keys|itemlist|userdata)$"; "i").is_match(&group) {
            return; // all done if writing to QuickTime only
        }
        self.et.set_new_value("GPSLatitude", lat.clone(), &opts);
        self.et.set_new_value("GPSLongitude", lon.clone(), &opts);
        self.et.set_new_value("GPSAltitude", gps_alt, &opts);
        self.et.set_new_value("GPSAltitudeRef", gps_alt_ref, &opts);
        self.set_motion(fix, &opts);
        self.set_dop(fix, &opts);
        self.set_date_time(pos, &lat, &lon, opts, &group);
        // set user-defined tags
        let mut tags: Vec<PStr> = USER_TAGS.with_borrow(|tags| tags.values().map(Sv::to_pstr).collect());
        tags.sort();
        for tag in tags {
            if let Some(val) = fix.borrow().get(&tag).cloned().and_then(Sv::defined) {
                self.et.set_new_value(&tag[1..], val, &SetOpts::default());
            }
        }
    }

    /// Also set the location if the Geolocate tag was set to "geotag".
    fn set_geolocate(&mut self, lat: &Sv, lon: &Sv) {
        let (Some(geoloc), nv) = self.et.get_new_extra("Geolocate") else { return };
        let geoloc = geoloc.to_pstr();
        if !rx!(r"\bgeotag\b"; "i").is_match(&geoloc) {
            return;
        }
        let group = nv.and_then(|nv| nv.want_group()).filter(PStr::truthy);
        let tag = group.map_or_else(|| "Geolocate".into(), |g| join!(g, ":Geolocate"));
        // pass along any regular expressions to qualify geolocation search
        let parms: Vec<PStr> =
            rx!(r"\s*,\s*").split(&geoloc, 0).into_iter().filter(|p| p.contains(&b'/')).collect();
        let parms = parms.join(&b","[..]);
        let mut val = join!(lat.to_pstr(), ",", lon.to_pstr());
        if !parms.is_empty() {
            val = join!(val, ",", parms, ",both");
        }
        self.et.set_new_value(tag, val, &SetOpts::default());
        // (the Geolocate tag will be restored to its original value
        // by RestoreNewValues before the next file in batch processing)
    }

    /// Set the track, speed, orientation, temperature and positioning error.
    fn set_motion(&mut self, fix: &HashRef, opts: &SetOpts) {
        let has = |track: &Track, key: &str| get(&track.has, key).truthy();
        // reference direction for an angle: true north
        let true_north = |v: &Sv| if v.is_defined() { "T".into() } else { Sv::Undef };
        if has(self, "track") || has(self, "speed") {
            let from = self.fix_with(if has(self, "track") { "track" } else { "speed" }, fix);
            let track = get(&from, "track");
            self.et.set_new_value("GPSTrack", track.clone(), opts);
            self.et.set_new_value("GPSTrackRef", true_north(&track), opts);
            let mut speed = get(&from, "speed");
            let mut reference = Sv::Undef;
            if speed.is_defined() {
                reference = "N".into(); // knots by default
                // convert to specified units if necessary
                if let Some((f, unit)) = speed_unit(&self.et.options.geo_speed_ref.to_pstr()) {
                    speed = num::mul(&speed, &Sv::Num(f));
                    reference = unit.into();
                }
            }
            self.et.set_new_value("GPSSpeed", speed, opts);
            self.et.set_new_value("GPSSpeedRef", reference, opts);
        }
        if has(self, "orient") {
            let from = self.fix_with("dir", fix);
            let dir = get(&from, "dir");
            self.et.set_new_value("GPSImgDirection", dir.clone(), opts);
            self.et.set_new_value("GPSImgDirectionRef", true_north(&dir), opts);
            self.et.set_new_value("CameraElevationAngle", get(&from, "pitch"), opts);
            // Note: GPSPitch and GPSRoll are non-standard, and must be user-defined
            self.et.set_new_value("GPSPitch", get(&from, "pitch"), opts);
            self.et.set_new_value("GPSRoll", get(&from, "roll"), opts);
        }
        if has(self, "atemp") {
            // (not all fixes have atemp, so try interpolating specifically for this)
            let from = self.fix_with("atemp", fix);
            self.et.set_new_value("AmbientTemperature", get(&from, "atemp"), opts);
        }
        if has(self, "err") {
            self.et.set_new_value("GPSHPositioningError", get(fix, "err"), opts);
        }
    }

    /// Set the dilution of precision.
    fn set_dop(&mut self, fix: &HashRef, opts: &SetOpts) {
        if !get(&self.has, "dop").truthy() {
            return;
        }
        let [pdop, hdop, vdop] = ["pdop", "hdop", "vdop"].map(|key| get(fix, key));
        let (dop, mode) = if pdop.is_defined() {
            (pdop, 3)
        } else if hdop.is_undef() {
            return;
        } else if vdop.is_defined() {
            let (h, v) = (hdop.to_num(), vdop.to_num());
            ((h * h + v * v).sqrt().into(), 3)
        } else {
            (hdop, 2)
        };
        self.et.set_new_value("GPSMeasureMode", mode, opts);
        self.et.set_new_value("GPSDOP", dop.clone(), opts);
        // also set GPSHPositioningError if specified
        let expr = self.et.options.geo_h_pos_err.clone();
        if !expr.truthy() {
            return;
        }
        let expr = expr.to_pstr();
        let expr = rx!(r"gpsdop"; "i").replace(&expr, |_| "GPSDOP".into()).unwrap_or(expr);
        let mut vars = Vars::new();
        vars.set("GPSDOP", dop);
        let result = self.et.eval_src(&expr, &mut vars);
        let err = globals::get_warning().filter(PStr::truthy).or_else(|| result.as_ref().err().cloned());
        match (err, result) {
            (None, Ok(val)) => {
                self.et.set_new_value("GPSHPositioningError", val, opts);
            }
            (err, _) => {
                let err = globals::clean_warning(Some(&err.unwrap_or_default())).unwrap_or_default();
                self.et.warn_minor([b"Error calculating GPSHPositioningError: ", &err[..]].concat(), 1);
            }
        }
    }

    /// Set the date and time, and the reference directions of the coordinates.
    fn set_date_time(&mut self, pos: &Position, lat: &Sv, lon: &Sv, mut opts: SetOpts, group: &PStr) {
        let t = time::gmtime(pos.time as i64);
        let text = fmt_num(pos.time);
        let fraction = rx!(r"(\.\d+)$").captures(text.as_bytes()).map_or("".into(), |m| m.text(1).into_owned());
        let gps_time = format!("{:02}:{:02}:{:02}{fraction}", t.hour, t.min, t.sec);
        // write GPSDateStamp if date included in track log, otherwise delete it
        let date = (!pos.no_date).then(|| format!("{:02}:{:02}:{:02}", t.year + 1900, t.mon + 1, t.mday));
        let date_time = format!("{} {gps_time}", date.as_deref().unwrap_or(""));
        if !rx!(r"xmp"; "i").is_match(group) {
            let reference = |v: &Sv, positive: &str, negative: &str| match v {
                Sv::Undef => Sv::Undef,
                v if v.to_num() > 0.0 => positive.into(),
                _ => negative.into(),
            };
            self.et.set_new_value("GPSLatitudeRef", reference(lat, "N", "S"), &opts);
            self.et.set_new_value("GPSLongitudeRef", reference(lon, "E", "W"), &opts);
            self.et.set_new_value("GPSDateStamp", date.map_or(Sv::Undef, Sv::from), &opts);
            self.et.set_new_value("GPSTimeStamp", gps_time, &opts);
            // set options to edit XMP:GPSDateTime only if it already exists
            opts.edit_only = true;
            opts.group = Some("XMP".into());
        }
        if !rx!(r"^(exif|gps)$"; "i").is_match(group) {
            self.et.set_new_value("GPSDateTime", date_time, &opts);
        }
    }
}

/// `ConvertGeosync($et, $val)`: convert the value of the Geosync tag: a time difference
/// ("[+-]DD MM:HH:SS.ss"), the name of a file with GPS time, "GPSTIME@IMAGETIME", or
/// "GPSTIME@FILENAME". Returns a hash with these members, or undef after a warning:
///
/// - `Offset`: offset in seconds for the latest synchronization (GPS - image time)
/// - `Points`: hash of all sync offsets keyed by image times in seconds
/// - `Times`: sorted list of image synchronization times (keys of the Points hash)
///
/// More than one synchronization point causes time drift correction to be implemented.
///
/// @perl Image::ExifTool::Geotag::ConvertGeosync
pub fn convert_geosync(et: &mut ExifTool, val: &PStr) -> Result<Sv, PStr> {
    let sync = new_value_hash(et, "Geosync").unwrap_or_default();
    let is_file = |name: &[u8]| {
        files::check_name(name, "ftfile");
        let path = files::path(name);
        if !path.exists() {
            files::line_break_warning(name, "stat").into_iter().for_each(warn);
        }
        path.is_file()
    };
    let (mut sync_file, mut gps_time, mut img_time) = (None, None, None);
    if let Some(m) = rx!(r"(.*?)\@(.*)").captures(val) {
        gps_time = Some(m.pstr(1)).filter(PStr::truthy);
        if is_file(&m[2]) {
            sync_file = Some(m.pstr(2));
        } else {
            img_time = Some(m.pstr(2));
        }
    } else if !(rx!(r"^\d").is_match(val) && val.contains(&b':')) && is_file(val) {
        sync_file = Some(val.clone());
    }
    if gps_time.is_none() && sync_file.is_none() {
        // (this is a simple time difference)
        let Some(offset) = time_difference(val) else {
            warn("Invalid value (please refer to geotag documentation)\n");
            return Ok(Sv::Undef);
        };
        // set constant sync offset
        set(&sync, "Offset", offset);
        return Ok(Sv::Hash(sync));
    }
    // (this is a time synchronization vector)
    if let Some(file) = sync_file {
        let Some((gps, img)) = file_times(et, &file, gps_time) else { return Ok(Sv::Undef) };
        (gps_time, img_time) = (Some(gps), Some(img));
    }
    let times = SyncTimes::new(gps_time.unwrap_or_default(), img_time.unwrap_or_default());
    let Some((gps_secs, img_secs)) = times.to_unix()? else { return Ok(Sv::Undef) };
    // save the synchronization offset
    set(&sync, "Offset", gps_secs - img_secs);
    // save this synchronization point if either timestamp had a date
    if !times.no_date {
        add_sync_point(et, &sync, gps_secs, img_secs);
    }
    Ok(Sv::Hash(sync))
}

/// Seconds for a time difference like "1 02:30:15.5".
fn time_difference(val: &[u8]) -> Option<Sv> {
    // (allow decimal values too)
    let numbers = rx!(r"(?=\d|\.\d)\d*(?:\.\d*)?").captures_iter(val);
    let vals: Vec<Sv> = numbers.map(|m| m.pstr(0).into()).collect();
    if vals.is_empty() {
        return None;
    }
    // (large numbers without a fraction are exact)
    let parts = vals.iter().rev().zip([1.0, 60.0, 3600.0, SECS_PER_DAY]);
    let secs = parts.fold(Sv::Int(0), |secs, (v, f)| num::add(&secs, &num::mul(&f.into(), v)));
    Some(if rx!(r"^\s*-").is_match(val) { num::neg(&secs) } else { secs })
}

/// Get the time of the GPS (unless it is given) and of the camera from a file. Returns `None`
/// after a warning if there is none.
fn file_times(et: &mut ExifTool, file: &PStr, gps_time: Option<PStr>) -> Option<(PStr, PStr)> {
    // check the following tags in order to obtain the image timestamp
    const TIME_TAGS: [&str; 7] = [
        "SubSecDateTimeOriginal", "SubSecCreateDate", "SubSecModifyDate",
        "DateTimeOriginal", "CreateDate", "ModifyDate", "FileModifyDate",
    ];
    let mut et2 = ExifTool::new();
    et2.set_option("PrintConv", 0);
    let info = et2.image_info(file, &[&TIME_TAGS[..], &["GPSDateTime", "GPSTimeStamp"]].concat());
    let value = |tag: &str| info.get(tag.as_bytes()).filter(|v| v.truthy()).map(Sv::to_pstr);
    if value("Error").is_some() {
        warn("\n"); // (the message is missing in ExifTool too)
        return None;
    }
    let gps_time = gps_time.or_else(|| value("GPSDateTime")).or_else(|| value("GPSTimeStamp").map(|t| join!(t, "Z")));
    let Some(gps_time) = gps_time else {
        warn(join!("No GPSTimeStamp in '", file, "\n"));
        return None;
    };
    let Some((tag, img_time)) = TIME_TAGS.iter().find_map(|tag| Some((tag, value(tag)?))) else {
        warn(join!("No image timestamp in '", file, "'\n"));
        return None;
    };
    et.vprint(2, join!(format!("Geosyncing with {tag} from '"), file, "'\n"));
    Some((gps_time, img_time))
}

/// Times of the GPS and of the camera at the same moment.
struct SyncTimes {
    gps_time: PStr,
    img_time: PStr,
    /// The same with a date.
    gps_date_time: PStr,
    img_date_time: PStr,
    /// None of them had a date.
    no_date: bool,
}

impl SyncTimes {
    /// Add date to date-less timestamps.
    fn new(gps_time: PStr, img_time: PStr) -> SyncTimes {
        let date_time = rx!(r"^(\d+:\d+:\d+)\s+\d+");
        let (gps, img) = (date_time.captures(&gps_time), date_time.captures(&img_time));
        let no_date = gps.is_none() && img.is_none();
        let date = match img.as_ref().or(gps.as_ref()) {
            Some(m) => m.pstr(1),
            None => {
                // use a today's date (so hopefully the DST setting will be intuitive)
                let t = time::localtime(time::now() as i64);
                format!("{:04}:{:02}:{:02}", t.year + 1900, t.mon + 1, t.mday).into()
            }
        };
        let add = |time: &PStr, has_date: bool| if has_date { time.clone() } else { join!(&date, " ", time) };
        SyncTimes {
            gps_date_time: add(&gps_time, gps.is_some()),
            img_date_time: add(&img_time, img.is_some()),
            no_date,
            gps_time: gps_time.clone(),
            img_time: img_time.clone(),
        }
    }

    /// Calculate Unix seconds since the epoch. Returns `None` after a warning.
    fn to_unix(&self) -> Result<Option<(f64, f64)>, PStr> {
        let Some(img_secs) = unix_time(&self.img_date_time, 1)? else {
            warn(join!("Invalid image time '", &self.img_time, "'\n"));
            return Ok(None);
        };
        let Some(gps_secs) = unix_time(&self.gps_date_time, 1)? else {
            warn(join!("Invalid GPS time '", &self.gps_time, "'\n"));
            return Ok(None);
        };
        // add fractional seconds
        let fraction = |t: &[u8]| rx!(r"(\.\d+)").captures(t).map_or(0.0, |m| Sv::from(m.pstr(1)).to_num());
        let mut gps_secs = gps_secs.to_num() + fraction(&self.gps_time);
        let mut img_secs = img_secs.to_num() + fraction(&self.img_time);
        // shift dates within 12 hours of each other if either timestamp was date-less
        let had_gps_date = self.gps_date_time == self.gps_time;
        if !had_gps_date || self.img_date_time != self.img_time {
            let day = Sv::Num(SECS_PER_DAY);
            let mut diff = num::rem(&Sv::Num(img_secs - gps_secs), &day).unwrap_or_default().to_num();
            if diff > SECS_PER_DAY / 2.0 {
                diff -= SECS_PER_DAY;
            }
            if had_gps_date {
                img_secs = gps_secs + diff;
            } else {
                gps_secs = img_secs - diff;
            }
        }
        Ok(Some((gps_secs, img_secs)))
    }
}

/// Save a synchronization point.
fn add_sync_point(et: &ExifTool, sync: &HashRef, gps_secs: f64, img_secs: f64) {
    let points = match get(sync, "Points") {
        Sv::Hash(points) => points,
        _ => {
            let points = HashRef::default();
            set(sync, "Points", Sv::Hash(points.clone()));
            points
        }
    };
    set(&points, fmt_num(img_secs), gps_secs - img_secs);
    // print verbose output
    if et.verbose() > 1 {
        // print GPS and image timestamps in UTC
        let (gps, img) = (print_fix_time(&Sv::Num(gps_secs)), print_fix_time(&Sv::Num(img_secs)));
        let msg = join!("Added Geosync point:\n  GPS time stamp:  ", gps, "\n  Image date/time: ", img, "\n");
        et.vprint(1, msg);
    }
    // save sorted list of image sync times if we have more than one
    let mut times: Vec<Sv> = points.borrow().keys().map(Sv::from).collect();
    if times.len() > 1 {
        times.sort_by(|a, b| a.to_num().total_cmp(&b.to_num()));
        set(sync, "Times", Sv::list(times));
    }
}
