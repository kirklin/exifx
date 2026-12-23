// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares track logs, geotagging, the geolocation database and plots with ExifTool.
//!
//! The commands and the results of ExifTool are in `tests/data/geo.txt`, or in the file given by
//! the environment variable `EXIFX_GEO_CASES`. The lines after a command that start with two spaces are its results. In the
//! arguments, `\n`, `\r`, `\t` and `\xNN` are escapes. The commands are:
//!
//! - `new`: start again with a new object and a new plot
//! - `opt NAME [VALUE]`: set an option
//! - `track TEXT`: load a track log
//! - `sync VALUE`: convert a value of the Geosync tag
//! - `geotag TEXT`: write the Geotag tag
//! - `set NAME VALUE`: write another tag, and show the new values of the GPS tags
//! - `geo ARG`: search the database: numbers of the entries, distances and bearings
//! - `entry N [LANG [SORTED]]`: get an entry
//! - `sort FIELD`: sort the database
//! - `add FIELD|FIELD...`: add an entry
//! - `plot SETTINGS`: change the settings of the plot
//! - `points TAG=VAL<TAB>...`: add the values of a file (a list starts with "[" and is separated by "|")
//! - `draw`: draw the plot: number of bytes and MD5 of the SVG text

use exifx::engine::info::Info;
use exifx::engine::out::OutFile;
use exifx::formats::geolocation::{self, SearchOptions};
use exifx::formats::geotag::{convert_geosync, load_track_log};
use exifx::formats::plot::Plot;
use exifx::sys::time::set_tz;
use exifx::value::{HashRef, Str, Value};
use exifx::warnings::collect_warnings;
use exifx::write::writer::SetOpts;
use exifx::ExifTool;
use md5::{Digest, Md5};
use std::fmt::Write;

const GPS_TAGS: [&str; 20] = [
    "GPSLatitude", "GPSLatitudeRef", "GPSLongitude", "GPSLongitudeRef", "GPSAltitude", "GPSAltitudeRef",
    "GPSTrack", "GPSTrackRef", "GPSSpeed", "GPSSpeedRef", "GPSImgDirection", "GPSImgDirectionRef",
    "CameraElevationAngle", "AmbientTemperature", "GPSHPositioningError", "GPSMeasureMode", "GPSDOP",
    "GPSDateStamp", "GPSTimeStamp", "GPSCoordinates",
];

/// Replace "\n", "\r", "\t" and "\xNN".
fn unescape(s: &str) -> Vec<u8> {
    let mut parts = s.split('\\');
    let mut out = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let (byte, len) = match &part[..1] {
            "n" => (b'\n', 1),
            "r" => (b'\r', 1),
            "t" => (b'\t', 1),
            _ => (u8::from_str_radix(&part[1..3], 16).expect("escape"), 3),
        };
        out.push(byte);
        out.extend_from_slice(&part.as_bytes()[len..]);
    }
    out
}

fn show(val: impl AsRef<[u8]>) -> String {
    let mut out = String::new();
    for &b in val.as_ref() {
        match b {
            b'\\' | ..0x20 | 0x7f.. => write!(out, "\\x{b:02x}").expect("text"),
            _ => out.push(b.into()),
        }
    }
    out
}

fn member(hash: &HashRef, key: &str) -> Value {
    hash.borrow().get(key.as_bytes()).cloned().unwrap_or_default()
}

fn hash(val: Value) -> HashRef {
    if let Value::Hash(h) = val { h } else { HashRef::default() }
}

/// The entries of a hash with a defined value as "KEY=VAL", sorted by their keys.
fn entries(hash: &HashRef) -> Vec<String> {
    let mut list: Vec<String> = hash
        .borrow()
        .iter()
        .filter(|(_, v)| v.is_defined())
        .map(|(k, v)| format!("{}={}", show(k), show(v.to_str())))
        .collect();
    list.sort();
    list
}

/// All fixes of a track, and its flags.
fn fixes(track: Value) -> Vec<String> {
    let Value::Hash(track) = track else { return vec![show(track.to_str())] };
    let points = hash(member(&track, "Points"));
    let mut times: Vec<Str> = points.borrow().keys().cloned().collect();
    times.sort_by(|a, b| Value::from(a).to_num().total_cmp(&Value::from(b).to_num()));
    let mut lines: Vec<String> = times
        .iter()
        .map(|t| format!("{} {}", show(t), entries(&hash(points.borrow()[t].clone())).join(" ")))
        .collect();
    let has: Vec<String> = entries(&hash(member(&track, "Has"))).iter().map(|e| e.replace("=1", "")).collect();
    lines.push(format!("has {}", has.join(" ")));
    let flags = ["DateTimeOnly", "IsDate", "NoDate"].into_iter().filter(|f| member(&track, f).truthy());
    lines.push(["flags"].into_iter().chain(flags).collect::<Vec<_>>().join(" "));
    lines
}

/// What the commands change.
struct State {
    et: ExifTool,
    plot: Plot,
}

impl State {
    fn new() -> State {
        State { et: ExifTool::new(), plot: Plot::default() }
    }

    fn set(&mut self, tag: &str, val: impl Into<Value>) -> String {
        let (count, error) = self.et.set_new_value(tag, val, &SetOpts::default());
        error.map_or_else(|| count.to_string(), |e| format!("{count} {}", show(e)))
    }

    fn run(&mut self, command: &str, arg: &[u8]) -> Result<Vec<String>, Str> {
        let text = String::from_utf8_lossy(arg);
        let args: Vec<&str> = text.split(' ').collect();
        let field = |i: usize| args.get(i).copied().unwrap_or_default();
        Ok(match command {
            "new" => {
                *self = State::new();
                vec![]
            }
            "opt" => {
                self.et.set_option(field(0), text.split_once(' ').map_or(Value::Undef, |(_, v)| v.into()));
                vec![]
            }
            "track" => fixes(load_track_log(&mut self.et, &arg.into())?),
            "sync" => match convert_geosync(&mut self.et, &arg.into())? {
                Value::Hash(sync) => {
                    let mut lines = vec![show(member(&sync, "Offset").to_str())];
                    lines.extend(entries(&hash(member(&sync, "Points"))).iter().map(|e| e.replace('=', " ")));
                    lines
                }
                _ => vec!["undef".into()],
            },
            "geotag" => vec![self.set("Geotag", arg)],
            "set" => {
                let val = arg.get(field(0).len() + 1..).map_or(Value::Undef, Value::from);
                let mut lines = vec![self.set(field(0), val)];
                for tag in GPS_TAGS {
                    if let Some(val) = self.et.get_new_values(tag).first() {
                        lines.push(format!("{tag} {}", show(val.to_str())));
                    }
                }
                lines
            }
            "geo" => match geolocation::geolocate(arg, &SearchOptions::from(&self.et.options)) {
                Some(found) => {
                    let mut lines = vec![found.cities.iter().map(usize::to_string).collect::<Vec<_>>().join(" ")];
                    if let Some(distances) = found.distances {
                        let list = distances.iter().map(|(distance, bearing)| format!("{}/{bearing}", show(distance)));
                        lines.push(list.collect::<Vec<_>>().join(" "));
                    }
                    lines
                }
                None => vec!["none".into()],
            },
            "entry" => {
                let number = field(0).parse().expect("number");
                let entry = geolocation::get_entry(number, field(1).as_bytes(), !field(2).is_empty());
                let fields = entry.map(|e| e.into_list().iter().map(|v| show(v.to_str())).collect::<Vec<_>>());
                vec![fields.map_or("none".into(), |f| f.join("|"))]
            }
            "sort" => vec![i64::from(geolocation::sort_database(arg)).to_string()],
            "add" => {
                let fields: Vec<Value> = text.split('|').map(Value::from).collect();
                vec![i64::from(geolocation::add_entry(&fields)).to_string()]
            }
            "plot" => {
                self.plot.settings(&arg.into());
                vec![]
            }
            "points" => {
                let (mut info, mut tags) = (Info::new(), Vec::new());
                for (tag, val) in text.split('\t').filter_map(|item| item.split_once('=')) {
                    tags.push(Str::from(tag));
                    let list = val.strip_prefix('[').map(|l| Value::list(l.split('|').map(Value::from).collect()));
                    info.insert(tag.into(), list.unwrap_or_else(|| val.into()));
                }
                self.plot.add_points(&info, &tags);
                vec![]
            }
            "draw" => {
                let out = OutFile::mem();
                self.plot.draw(&out);
                let svg = out.take();
                let md5 = Md5::digest(&svg).iter().fold(String::new(), |s, b| s + &format!("{b:02x}"));
                let mut lines = vec![format!("{} {md5}", svg.len())];
                lines.extend(self.plot.error.take().map(|e| format!("Error: {e}")));
                lines.extend(self.plot.warning.take().map(|w| format!("Warn: {w}")));
                lines
            }
            _ => panic!("unknown command {command}"),
        })
    }
}

#[test]
fn same_results_as_exiftool() {
    // (this matters for times without a time zone; Windows doesn't know its name)
    set_tz(if cfg!(windows) { "EST5EDT" } else { "America/Toronto" });
    let data = match std::env::var_os("EXIFX_GEO_CASES") {
        Some(file) => std::fs::read_to_string(file).expect("file with test cases"),
        None => include_str!("data/geo.txt").into(),
    };
    let mut state = State::new();
    let mut lines = data.lines().enumerate().peekable();
    let (mut count, mut failed) = (0, 0);
    while let Some((number, line)) = lines.next() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut expected = Vec::new();
        while let Some((_, result)) = lines.next_if(|(_, l)| l.starts_with("  ")) {
            expected.push(&result[2..]);
        }
        let (command, arg) = line.split_once(' ').unwrap_or((line, ""));
        // (SetNewValue uses the warnings of conversions itself)
        let (result, warnings) = match command {
            "geotag" | "set" => (state.run(command, &unescape(arg)), Vec::new()),
            _ => collect_warnings(|| state.run(command, &unescape(arg))),
        };
        let mut results = result.unwrap_or_else(|e| vec![format!("error: {}", show(e.trim_ascii_end()))]);
        results.extend(warnings.iter().map(|w| format!("warning: {}", show(w.trim_ascii_end()))));
        count += 1;
        if results != expected {
            failed += 1;
            let end = line.char_indices().nth(120).map_or(line.len(), |(i, _)| i);
            println!("line {}: {}", number + 1, &line[..end]);
            println!("  expected {expected:#?}\n  but got {results:#?}");
        }
    }
    assert!(count > 0, "there are no commands");
    assert_eq!(failed, 0, "{failed} of {count} commands have other results");
}
