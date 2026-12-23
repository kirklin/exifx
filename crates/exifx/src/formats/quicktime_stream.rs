// SPDX-License-Identifier: GPL-3.0-or-later
//! Metadata embedded in the media data of videos (`QuickTimeStream.pl`): mostly GPS positions
//! and the readings of other sensors with the time of the sample.
//!
//! | Module | Contents |
//! |---|---|
//! | [`samples`] | samples of a track: where they are, and what they contain |
//! | [`text`] | metadata in subtitles, and NMEA sentences |
//! | [`free_gps`] | "freeGPS " blocks of Novatek and many other dashcams |
//! | [`boxes`] | other formats, in samples or boxes |
//! | [`trailers`] | trailers after the last box, and the TomTom and Insta360 formats |
//! | [`scan`] | search for metadata that no track refers to |
//!
//! Set the API option "Debug" to get a GPSType tag for each "freeGPS " block.

pub mod boxes;
pub mod free_gps;
pub mod samples;
pub mod scan;
pub mod text;
pub mod trailers;

pub use free_gps::process_free_gps;
pub use samples::{parse_tag, process_samples, save_meta_keys};
pub use scan::scan_media_data;
pub use trailers::{process_insta360, process_kenwood_trailer, process_riff_trailer};

use crate::engine::ExifTool;
use crate::engine::convert::{convert_unix_time, get_time_zone};
use crate::engine::table::{table, Table};
use crate::value::{num, Value};

/// knots --> km/h
const KNOTS_TO_KPH: f64 = 1.852;
/// m/s --> km/h
const MPS_TO_KPH: f64 = 3.6;
/// mph --> km/h
const MPH_TO_KPH: f64 = 1.60934;

/// The table for all tags of this module that don't have their own one.
fn stream_table() -> Table {
    table("QuickTime::Stream")
}

/// Warn that there is more to find with the ExtractEmbedded option.
fn ee_warn(et: &mut ExifTool) {
    et.warn_minor("The ExtractEmbedded option may find more tags in the media data", 3);
}

/// We found some tags for this sample, so set document number and save timing information.
fn found_something(et: &mut ExifTool, table: Table, time: &Value, duration: &Value) {
    et.next_doc();
    if time.is_defined() {
        et.handle_tag(table, "SampleTime", time.clone());
    }
    if duration.is_defined() {
        et.handle_tag(table, "SampleDuration", duration.clone());
    }
}

/// Approximate GPSDateTime value from sample time (in seconds) and CreateDate. `is_utc` is set
/// if CreateDate is UTC. If the member "CreateDateAtEnd" is set, then the duration of the video
/// is subtracted.
fn set_gps_date_time(et: &mut ExifTool, table: Table, time: &Value, is_utc: bool) {
    let created = et.raw_value("CreateDate");
    if time.is_undef() || !created.truthy() {
        return;
    }
    // adjust sample time to seconds since the epoch
    // (the date is text if it comes from other metadata, such as XMP)
    let mut time = time.to_num() + num::use_as_number(&created, "", "addition (+)");
    if et.flag("CreateDateAtEnd") {
        // adjust if CreateDate is at end of video
        let (scale, duration) = (et.raw_value("TimeScale"), et.raw_value("Duration"));
        if !scale.truthy() || !duration.truthy() {
            return;
        }
        time -= num::use_as_number(&duration, "", "division (/)") / num::use_as_number(&scale, "", "division (/)");
        et.warn_minor("Approximating GPSDateTime as CreateDate - Duration + SampleTime", 1);
    } else {
        et.warn_minor("Approximating GPSDateTime as CreateDate + SampleTime", 1);
    }
    // (allow QuickTimeUTC=0 to override the default)
    if !et.options.quick_time_utc.clone().defined().map_or(is_utc, |v| v.truthy()) {
        let offset = match et.get("tzOff").defined() {
            Some(v) => v.to_int(), // use previously calculated offset
            None => {
                // adjust to UTC, assuming time is local
                let v = get_time_zone(&created.numify()) * 60;
                et.set("tzOff", v);
                v
            }
        };
        time -= offset as f64; // shift from local time to UTC
    }
    et.set_group0 = Some("Composite".into());
    let date = [&convert_unix_time(&time.into(), false, Some(3))[..], b"Z"].concat();
    et.handle_tag(table, "GPSDateTime", date);
    et.set_group0 = None;
}

/// Convert a latitude or longitude from DDDMM.MMMM format to decimal degrees.
/// (This works fine for negative coordinates. Perl calculates with integers if the numbers are whole.)
pub fn convert_lat_lon(val: impl Into<Value>) -> Value {
    let val = val.into();
    let deg = num::int(&divided(&val, 100));
    let min = num::sub(&val, &num::mul(&deg, &Value::Int(100)));
    num::add(&deg, &divided(&min, 60))
}

/// Division by a constant
fn divided(val: &Value, divisor: i64) -> Value {
    num::div(val, &Value::Int(divisor)).unwrap_or(Value::Undef)
}

/// Multiply a number from a text or the data, with the warning of Perl if it isn't one (such as ".") or
/// doesn't exist.
fn times(val: impl Into<Value>, factor: f64) -> f64 {
    num::numify_warn(&val.into(), "multiplication (*)").to_num() * factor
}

/// `$val * ($ref eq 'S' ? -1 : 1)`
fn signed(val: impl Into<Value>, negative: bool) -> Value {
    num::mul(&val.into(), &Value::Int(if negative { -1 } else { 1 }))
}

/// Values separated by spaces: `"@vals"`
fn join(vals: &[Value]) -> Vec<u8> {
    vals.iter().map(Value::to_str).collect::<Vec<_>>().join(&b' ')
}
