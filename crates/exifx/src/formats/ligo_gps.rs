// SPDX-License-Identifier: GPL-3.0-or-later
//! LIGOGPSINFO: timed GPS records of many dashcams (`LigoGPS.pm`).
//!
//! A record is a line of text with a date, coordinates and speed. There are four ways to
//! store it:
//!
//! - as it is,
//! - encrypted: 3 bits of every fifth byte tell how the bytes after it are changed,
//! - enciphered: characters are replaced by others. The table of replacements is found from
//!   the last digit of the seconds, which counts up from one record to the next,
//! - in JSON format.
//!
//! In addition to this, the coordinates may be "fuzzed" (mixed up and scaled).

use super::import::read_json;
use super::quicktime_stream::convert_lat_lon;
use crate::engine::binary::le32;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::{num, Hv, PStr, Regex, Sv};
use crate::{psprintf, rx};
use std::collections::BTreeMap;

crate::subs! { "Image::ExifTool::LigoGPS" =>
    Process ProcessLigoGPS = |et, dir, table| process_ligo_gps(et, dir, table, false);
    Process ProcessLigoJSON = |et, dir, table| process_ligo_json(et, &dir.data(), 0, table);
    Process ProcessGKU = process_gku;
}

/// knots --> km/h
const KNOTS_TO_KPH: f64 = 1.852;

/// Size of the records after the header.
const RECORD_LEN: i64 = 0x84;

/// Flags for [`parse_ligo_gps`]: the coordinates aren't fuzzed.
const NOT_FUZZED: u8 = 0x01;
/// The speed is in km/h (only used together with [`NOT_FUZZED`]).
const SPEED_IN_KPH: u8 = 0x02;

/// Replacement for each enciphered character.
type CipherTable = [u8; 256];

/// What is known about the cipher so far (`$$et{LigoCipher}`).
#[derive(Default)]
struct Cipher {
    /// Records that can't be deciphered yet.
    cache: Vec<PStr>,
    /// Characters that came after each last digit of the seconds.
    next: BTreeMap<u8, Vec<u8>>,
    /// Last digit of the seconds in the previous record.
    last_digit: Option<u8>,
    /// The cipher, when all digits are known.
    table: Option<Box<CipherTable>>,
}

/// Clean up cipher variables and print warning if deciphering was unsuccessful.
///
/// @perl Image::ExifTool::LigoGPS::CleanupCipher
fn cleanup_cipher(et: &mut ExifTool) {
    if et.state::<Option<Cipher>>().take().is_some_and(|c| c.table.is_none()) {
        et.warn("Not enough GPS points to determine cipher for decoding LIGOGPSINFO");
    }
}

/// Un-do LIGOGPS fuzzing of a latitude and longitude.
///
/// @perl Image::ExifTool::LigoGPS::UnfuzzLigoGPS
fn unfuzz(lat: f64, lon: f64, scale: f64) -> (f64, f64) {
    let lat2 = (lat / 10.0).trunc() * 10.0;
    let lon2 = (lon / 10.0).trunc() * 10.0;
    (lat2 + (lon - lon2) * scale, lon2 + (lat - lat2) * scale)
}

/// Decrypt a LIGOGPSINFO record (starting with "####" and the size of the encrypted data).
/// The result starts with a 4-byte counter. `None` if the data is invalid.
///
/// @perl Image::ExifTool::LigoGPS::DecryptLigoGPS
fn decrypt(rec: &[u8]) -> Option<PStr> {
    let len = le32(rec, 4);
    if len < 4 {
        return None;
    }
    let len = len.min(RECORD_LEN) as usize; // (be safe)
    let mut data = rec.get(8..)?;
    data = &data[..len.min(data.len())];
    let mut out = Vec::new();
    while let Some((&b, rest)) = data.split_first() {
        // upper 3 bits steer the decryption for this round
        let steering = b >> 5;
        let count = match steering {
            6 | 7 => 4,
            2..=5 => 3,
            0 => 1,
            _ => return None, // (shouldn't happen)
        };
        // the next bytes are encrypted data
        let (enc, rest) = rest.split_at_checked(count)?;
        data = rest;
        let c = |i: usize, mask: u8| (enc[i] | b & mask) ^ 0x20;
        match steering {
            0 => out.push(enc[0] | b & 0x13),
            2 => out.extend([0x20, c(0, 0x01), c(1, 0x06), c(2, 0x18)]),
            3 => out.extend([c(0, 0x03), 0x20, c(1, 0x04), c(2, 0x18)]),
            4 => out.extend([c(0, 0x03), c(1, 0x0c), 0x20, c(2, 0x10)]),
            5 => out.extend([c(0, 0x01), c(1, 0x06), c(2, 0x18), 0x20]),
            _ => out.extend([c(0, 0x01), c(1, 0x02), c(2, 0x0c), enc[3] ^ 0x20 | b & 0x30]),
        }
    }
    Some(out.into())
}

/// Determine correct ordering of enciphered digits (unit digits of seconds), starting with
/// the character `ch`. `next` has the characters that may follow each one. True if a
/// consistent ordering was found, which is then in `order`.
///
/// - tries all possible orders until a complete cycle is established
/// - this complexity is necessary because GPS may skip some seconds
///
/// @perl Image::ExifTool::LigoGPS::OrderCipherDigits
fn order_digits(mut ch: u8, next: &BTreeMap<u8, Vec<u8>>, order: &mut Vec<u8>, mut used: Vec<u8>) -> bool {
    while let Some(list) = next.get(&ch) {
        if order.len() >= 10 {
            // success if we have cycled through all 10 digits and back to the first
            return order[0] == ch;
        }
        if used.contains(&ch) {
            break;
        }
        order.push(ch);
        used.push(ch);
        // continue with next character if there is only one possibility
        if let [c] = list[..] {
            ch = c;
            continue;
        }
        // otherwise, test all possibilities
        let n = order.len();
        for &c in list {
            if order_digits(c, next, order, used.clone()) {
                return true;
            }
            order.truncate(n); // restore order and try next possibility
        }
        break;
    }
    false
}

/// Is this one of the enciphered characters ('0' - '_')?
fn is_enciphered(b: u8) -> bool {
    (0x30..=0x5f).contains(&b)
}

impl Cipher {
    /// Remember a record, and try to find the cipher. `first` is the first digit of the year,
    /// `colon` the separator in the time, and `digit` the last digit of the seconds. True if
    /// the cipher is known now.
    fn add(&mut self, et: &mut ExifTool, rec: &PStr, first: u8, colon: u8, digit: u8) -> bool {
        self.cache.push(rec.clone()); // cache records until we can decipher them
        let Some(last) = self.last_digit.replace(digit) else { return false };
        if last == digit {
            return false; // ignore duplicate sequential digits
        }
        let list = self.next.entry(last).or_default();
        if list.contains(&digit) {
            return false; // don't add twice
        }
        list.push(digit);
        // must wait until the lookup contains all 10 digits
        if self.next.len() < 10 {
            return false;
        }
        // protect against trying to decipher bad data
        if self.next.len() > 10 {
            self.next.clear();
            return false;
        }
        let mut order = Vec::new();
        if !order_digits(last, &self.next, &mut order, Vec::new()) {
            return false;
        }
        // get index of enciphered "2" in ordered array
        let Some(two) = order.iter().position(|&c| c == first) else {
            et.warn("Problem deciphering LIGOGPSINFO");
            return false;
        };
        let mut table = Box::new([0; 256]);
        for (i, c) in table.iter_mut().enumerate() {
            // fill in unknown entries with '?'
            *c = if is_enciphered(i as u8) { b'?' } else { i as u8 };
        }
        table[colon as usize] = b':'; // (':' is the time separator)
        for i in 0..10 {
            table[order[(i + two + 8) % 10] as usize] = b'0' + i as u8;
        }
        add_quadrant(et, &mut table, rec, colon);
        self.table = Some(table);
        true
    }
}

/// We may also know the lat/lon quadrant from the signs of the coordinates.
fn add_quadrant(et: &mut ExifTool, table: &mut CipherTable, rec: &[u8], colon: u8) {
    // (some characters have a special meaning since the original doesn't quote them. The
    // expression may be invalid then, which is the end of the program there)
    let colon = colon as char;
    let re = format!(" ([0-_]){colon}(-?).*? ([0-_]){colon}(-?)");
    let Some((ns, ew, south, west)) = Regex::cached(re.as_bytes(), "").ok().and_then(|re| {
        let m = re.captures(rec)?;
        let letter = |i| m.get(i).and_then(|c| c.first().copied());
        Some((letter(1), letter(3), !m[2].is_empty(), !m[4].is_empty()))
    }) else {
        return;
    };
    let mut set = |ch: Option<u8>, letter: u8| {
        if let Some(c) = ch {
            table[c as usize] = letter;
        }
    };
    set(ns, if south { b'S' } else { b'N' });
    set(ew, if west { b'W' } else { b'E' });
    if south || west {
        return;
    }
    match rx!(r"^([NS])([EW])$"; "i").captures(&et.options.gps_quadrant.to_pstr()) {
        Some(m) => {
            set(ns, m[1][0].to_ascii_uppercase());
            set(ew, m[2][0].to_ascii_uppercase());
        }
        None => {
            et.warn("May need to set API GPSQuadrant option (eg. \"NW\")");
        }
    }
}

/// Decipher and parse a LIGOGPSINFO record (starting with "####"). True if this looked like
/// an enciphered string. Handles contained tags, but may defer this until the full cipher is
/// known.
///
/// @perl Image::ExifTool::LigoGPS::DecipherLigoGPS
fn decipher_ligo_gps(et: &mut ExifTool, rec: &PStr, table: Table, flags: u8) -> bool {
    // (enciphered characters must be in the range 0x30-0x5f ('0' - '_'))
    let re = rx!(r"^####.{4}([0-_])[0-_]{3}/[0-_]{2}/[0-_]{2} ..([0-_])..([0-_]).([0-_]) "; "s");
    let Some(m) = re.captures(rec) else { return false };
    if m[2] != m[3] {
        return false; // (colons in time string must be the same)
    }
    let mut cipher = match et.state::<Option<Cipher>>().take() {
        Some(c) => c,
        None => {
            et.add_cleanup(cleanup_cipher);
            Cipher::default()
        }
    };
    let mut records = vec![rec.clone()];
    // determine the cipher code table based on the advancing 1's digit of seconds
    if cipher.table.is_none() {
        records = if cipher.add(et, rec, m[1][0], m[2][0], m[4][0]) {
            std::mem::take(&mut cipher.cache) // start deciphering at oldest cache entry
        } else {
            Vec::new()
        };
    }
    // apply reverse cipher and extract GPS information
    for rec in records {
        let Some(code) = &cipher.table else { break };
        let header = rec.slice(4..8); // save second 4 bytes of header
        // remove 8-byte header and null padding
        let text: Vec<u8> = rec.slice(8..).trim_nulls().iter().map(|&b| code[b as usize]).collect();
        if et.verbose() > 1 {
            let hex: String = header.iter().map(|b| format!("{b:02x}")).collect();
            let start = format!("{}(Deciphered: {hex} ", et.indent);
            et.vprint(1, [start.as_bytes(), &text, b")\n"].concat());
        }
        // add back leading 4 bytes (int16u counter plus 2 unknown bytes), and parse
        parse_ligo_gps(et, &[&header[..], &text].concat(), table, flags);
    }
    *et.state() = Some(cipher);
    true
}

/// Parse a decrypted or deciphered (but not defuzzed) LIGOGPSINFO record. It starts with a
/// 4-byte counter followed by the text:
///
/// "2022/09/19 12:45:24 N:31.285065 W:124.759483 46.93 km/h x:-0.000 y:-0.000 z:-0.000"
///
/// @perl Image::ExifTool::LigoGPS::ParseLigoGPS
fn parse_ligo_gps(et: &mut ExifTool, rec: &[u8], table: Table, flags: u8) {
    let re = rx!(r"^.{4}(\S+ \S+)\s+([NS?]):(-?)([.\d]+)\s+([EW?]):(-?)([\.\d]+)\s+([.\d]+)"; "s");
    let Some(m) = re.captures(rec) else {
        et.warn("LIGOGPSINFO format error");
        return;
    };
    let fuzzed = flags & NOT_FUZZED == 0;
    let mut speed_scale = match flags {
        _ if fuzzed => Sv::Num(1.85407333),
        _ if flags & SPEED_IN_KPH != 0 => Sv::Int(1),
        _ => Sv::Num(KNOTS_TO_KPH),
    };
    et.next_doc();
    let time: Vec<u8> = m[1].iter().map(|&b| if b == b'/' { b':' } else { b }).collect();
    let (mut lat, mut lon) = (Sv::from(m.pstr(4)), Sv::from(m.pstr(7)));
    // convert from DDMM.MMMMMM to DD.DDDDDD if necessary
    // (speed wasn't scaled in my 1 sample with this format)
    let is_converted = rx!(r"^\d{3}").is_match(&m[4]);
    if is_converted || fuzzed {
        // (there are warnings if the coordinates aren't numbers, for example with two decimal points)
        (lat, lon) = (num::numify_warn(&lat, "division (/)"), num::numify_warn(&lon, "division (/)"));
    }
    if is_converted {
        (lat, lon) = (convert_lat_lon(lat.to_num()).into(), convert_lat_lon(lon.to_num()).into());
        speed_scale = Sv::Int(1);
    }
    if fuzzed {
        // unfuzz the coordinates
        let scale = match et.options.get("LigoGPSScale").filter(Sv::truthy).unwrap_or_else(|| et.get("LigoGPSScale")) {
            s if s.str_eq("1") || !s.truthy() => 1.524855137,
            s if s.str_eq("2") => 1.456027985,
            s if s.str_eq("3") => 1.15368,
            s => s.to_num(),
        };
        let (a, b) = unfuzz(lat.to_num(), lon.to_num(), scale);
        (lat, lon) = (a.into(), b.into());
    }
    // a final sanity check
    let is_above = |val: &mut Sv, max| {
        *val = num::numify_warn(val, "numeric gt (>)");
        val.to_num() > max
    };
    if is_above(&mut lat, 90.0) || is_above(&mut lon, 180.0) {
        et.warn("LIGOGPSINFO coordinates out of range");
        return;
    }
    et.set_group1 = Some("LIGO".into());
    et.handle_tag(table, "GPSDateTime", time);
    // (ignore N/S/E/W if coordinate is signed)
    let sign = |minus: &[u8], reference: &[u8], negative: &[u8]| {
        Sv::Int(if !minus.is_empty() || reference == negative { -1 } else { 1 })
    };
    et.handle_tag(table, "GPSLatitude", num::mul(&lat, &sign(&m[3], &m[2], b"S")));
    et.handle_tag(table, "GPSLongitude", num::mul(&lon, &sign(&m[6], &m[5], b"W")));
    let speed = num::numify_warn(&m.pstr(8).into(), "multiplication (*)");
    et.handle_tag(table, "GPSSpeed", num::mul(&speed, &speed_scale));
    let mut optional = |tag: &str, re: &Regex| {
        if let Some(m) = re.captures(rec) {
            et.handle_tag(table, tag, m.pstr(1));
        }
    };
    optional("GPSTrack", rx!(r"\bA:(\S+)"));
    optional("GPSAltitude", rx!(r"\bH:(\S+)"));
    optional("MagneticVariation", rx!(r"\bM:(\S+)"));
    // (have a sample where tab is used to separate acc components)
    if let Some(m) = rx!(r"x:(\S+)\sy:(\S+)\sz:(\S+)").captures(rec) {
        et.handle_tag(table, "Accelerometer", [&m[1], &m[2], &m[3]].join(&b' '));
    }
    et.set_group1 = None;
}

/// Process a GKU dashcam trailer containing JSON-format LigoGPS.
///
/// @perl Image::ExifTool::LigoGPS::ProcessGKU
fn process_gku(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let pos = le32(&data, 0);
    if data.len() < 4 || data.substr(pos, 13) != "LIGOGPSINFO {" {
        return 0;
    }
    process_ligo_json(et, &data, pos as usize, table)
}

/// Process LIGOGPSINFO data (non-JSON format). The directory data should start with the string
/// "LIGOGPSINFO\0". `no_fuzz` is set if the coordinates and speed weren't fuzzed.
///
/// @perl Image::ExifTool::LigoGPS::ProcessLigoGPS
pub fn process_ligo_gps(et: &mut ExifTool, dir: &mut DirInfo, table: Table, no_fuzz: bool) -> i64 {
    let data = dir.data();
    let end = data.len() as i64;
    let mut pos = dir.start() + 0x14;
    if pos > end {
        return 0;
    }
    let had_cipher = et.state::<Option<Cipher>>().is_some();
    let name = dir.dir_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| "LigoGPS".into());
    let add_path = !dir.dir_id.as_ref().is_some_and(Sv::truthy);
    if add_path {
        et.path.push(name.clone());
    }
    // not fuzzed if header =~ /LIGOGPSINFO\0\0\0\0[\x01\x14]/ (\x01=BlueSkySeaDV688)
    // (also see notes in github issue #470)
    let no_fuzz = no_fuzz || matches!(data.substr(pos - 8, 4)[..], [0, 0, 0, 0x01 | 0x14]);
    let flags = if no_fuzz { NOT_FUZZED } else { 0 };
    et.verbose_dir(&name, None, None);
    while pos + RECORD_LEN <= end {
        process_record(et, &data.substr(pos, RECORD_LEN), table, flags, had_cipher);
        pos += RECORD_LEN;
    }
    if add_path {
        et.path.pop();
    }
    et.doc_num = Sv::Undef;
    1
}

/// One record of LIGOGPSINFO data. `had_cipher` is set if there was an enciphered record in a
/// directory before this one.
fn process_record(et: &mut ExifTool, rec: &PStr, table: Table, flags: u8, had_cipher: bool) {
    if !rec.starts_with(b"####") {
        // (have seen blank records filled with zeros, so keep trying)
        if rx!(r"^.{4}\d{4}/\d{2}/\d{2} "; "s").is_match(rec) {
            // non-encrypted format written by Redtiger F9 4K
            parse_ligo_gps(et, &rec.trim_nulls(), table, NOT_FUZZED | SPEED_IN_KPH);
        }
        return;
    }
    // decipher if we already know the encryption
    let known = had_cipher && et.state::<Option<Cipher>>().as_ref().is_some_and(|c| c.table.is_some());
    if known && decipher_ligo_gps(et, rec, table, flags) {
        return;
    }
    let Some(text) = decrypt(rec) else {
        decipher_ligo_gps(et, rec, table, flags); // try to decipher
        return;
    };
    if et.verbose() > 1 {
        let count = if text.len() < 4 { String::new() } else { le32(&text, 0).to_string() };
        let start = format!("{}(Decrypted: {count} ", et.indent);
        et.vprint(1, [start.as_bytes(), &text.slice(4..), b")\n"].concat());
    }
    parse_ligo_gps(et, &text, table, flags);
}

/// Process LIGOGPSINFO JSON-format GPS (Yada RoadCam Pro 4K BT58189), starting to look for
/// records at `pos`. Sample data (chained 512-byte records starting like this):
///
/// ```text
/// 0000: 4c 49 47 4f 47 50 53 49 4e 46 4f 20 7b 22 48 6f [LIGOGPSINFO {"Ho]
/// 0010: 75 72 22 3a 20 22 32 33 22 2c 20 22 4d 69 6e 75 [ur": "23", "Minu]
/// 0020: 74 65 22 3a 20 22 31 30 22 2c 20 22 53 65 63 6f [te": "10", "Seco]
/// 0030: 6e 64 22 3a 20 22 32 32 22 2c 20 22 59 65 61 72 [nd": "22", "Year]
/// 0040: 22 3a 20 22 32 30 32 33 22 2c 20 22 4d 6f 6e 74 [": "2023", "Mont]
/// 0050: 68 22 3a 20 22 31 32 22 2c 20 22 44 61 79 22 3a [h": "12", "Day":]
/// 0060: 20 22 32 38 22 2c 20 22 73 74 61 74 75 73 22 3a [ "28", "status":]
/// ```
///
/// @perl Image::ExifTool::LigoGPS::ProcessLigoJSON
pub fn process_ligo_json(et: &mut ExifTool, data: &PStr, mut pos: usize, table: Table) -> i64 {
    et.verbose_dir("LIGO_JSON", None, Some(data.len().saturating_sub(pos) as i64));
    et.set_group1 = Some("LIGO".into());
    while let Some(m) = rx!(r"LIGOGPSINFO (\{.*?\})").captures_at(data, pos) {
        pos = m.end();
        let mut database = Hv::new();
        // (records with errors are ignored)
        let _ = read_json(&Raf::from_data(m.pstr(1)), &mut database, None, None);
        let Some(info) = database.get(&b"*"[..]) else { continue };
        // only read if GPS is active
        if !info.get("status").str_eq("A") {
            continue;
        }
        et.next_doc();
        json_record(et, info, table);
        if !et.options.extract_embedded.truthy() {
            et.warn_minor("Use the ExtractEmbedded option to extract all timed GPS", 3);
            break;
        }
    }
    et.doc_num = Sv::Undef;
    et.set_group1 = None;
    1
}

/// One record of LIGOGPSINFO in JSON format.
///
/// My sample contains the following JSON fields (in this order):
///
/// - Hour Minute Second Year Month Day (GPS UTC time)
/// - status NS EW Latitude Longitude Speed (speed in knots)
/// - GsensorX GsensorY GsensorZ (units? - only seen "000" for all)
/// - MHour MMinute MSecond MYear MMonth MDay (local dashcam clock time)
/// - OLatitude OLongitude (? same values as Latitude/Longitude)
fn json_record(et: &mut ExifTool, info: &Sv, table: Table) {
    let all = |names: &[&str]| -> Option<Vec<Sv>> { names.iter().map(|n| info.get(n).defined()).collect() };
    let time = |v: Vec<Sv>| psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", &v[0], &v[1], &v[2], &v[3], &v[4], &v[5]);
    let signed = |val: Sv, name: &str, negative: &str| {
        if info.get(name).str_eq(negative) { num::neg(&val) } else { val }
    };
    if let Some(v) = all(&["Year", "Month", "Day", "Hour", "Minute", "Second"]) {
        // this is the GPS time in UTC
        et.handle_tag(table, "GPSDateTime", [&time(v)[..], b"Z"].concat());
    }
    let (lat, lon) = (info.get("Latitude"), info.get("Longitude"));
    if lat.truthy() && lon.truthy() {
        et.handle_tag(table, "GPSLatitude", signed(lat, "NS", "S"));
        et.handle_tag(table, "GPSLongitude", signed(lon, "EW", "W"));
    }
    if let Some(speed) = info.get("Speed").defined() {
        et.handle_tag(table, "GPSSpeed", num::mul(&speed, &KNOTS_TO_KPH.into()));
    }
    if let Some(v) = all(&["GsensorX", "GsensorY", "GsensorZ"]) {
        // (don't know conversion factor for accel data, so leave it raw for now)
        let v: Vec<PStr> = v.iter().map(Sv::to_pstr).collect();
        et.handle_tag(table, "Accelerometer", v.join(&b' '));
    }
    if let Some(v) = all(&["MYear", "MMonth", "MDay", "MHour", "MMinute", "MSecond"]) {
        // this is the dashcam clock time (local time zone)
        et.handle_tag(table, "DateTimeOriginal", time(v));
    }
    if let (Some(lat), Some(lon)) = (info.get("OLatitude").defined(), info.get("OLongitude").defined()) {
        et.handle_tag(table, "GPSLatitude2", signed(lat, "NS", "S"));
        et.handle_tag(table, "GPSLongitude2", signed(lon, "EW", "W"));
    }
}
