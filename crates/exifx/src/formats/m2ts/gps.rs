// SPDX-License-Identifier: GPL-3.0-or-later
//! GPS and accelerometer data in the transport streams of dashcams.

use crate::engine::binary::{be16, be32, get8u, get_float, le32, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::formats::ligo_gps::process_ligo_gps;
use crate::formats::quicktime_stream::{convert_lat_lon, process_free_gps};
use crate::perl::pstr::substr;
use crate::perl::regex::Captures;
use crate::perl::{num, PStr, Sv};
use crate::{psprintf, rx};

/// Knots to km/h
const KNOTS_TO_KPH: f64 = 1.852;

/// Extract a tag of the QuickTime Stream table.
fn found(et: &mut ExifTool, tag: &str, val: impl Into<Sv>) {
    et.handle_tag(table("QuickTime::Stream"), tag, val);
}

/// Give a coordinate the sign of its hemisphere.
fn with_sign(val: impl Into<Sv>, is_negative: bool) -> Sv {
    times(val, if is_negative { -1 } else { 1 })
}

/// Multiply a number from the text of a record.
fn times(val: impl Into<Sv>, factor: impl Into<Sv>) -> Sv {
    num::mul(&num::numify_warn(&val.into(), "multiplication (*)"), &factor.into())
}

/// Join numbers with spaces.
fn join(values: &[i64]) -> String {
    values.iter().map(i64::to_string).collect::<Vec<_>>().join(" ")
}

/// Process LIGOGPSINFO data.
fn process_ligo(et: &mut ExifTool, data: &PStr, start: i64, name: String, no_fuzz: bool) {
    let dir = DirInfo { data_pt: Some(data.clone()), dir_start: Some(start), ..DirInfo::default() };
    let mut dir = DirInfo { dir_name: Some(name.into()), ..dir };
    process_ligo_gps(et, &mut dir, table("QuickTime::Stream"), no_fuzz);
    et.set("FoundGoodGPS", 1);
}

/// Parse private data with PID 0x0300. Returns true if we want to parse more of these.
pub(super) fn parse_private_data(et: &mut ExifTool, data: &PStr) -> bool {
    if data.starts_with(b"LIGOGPSINFO") {
        // unknown dashcam (160 bytes, not fuzzed)
        // Pruveeo D90 dashcam (200 bytes, fuzzed)
        process_ligo(et, data, 0, "Ligo0x0300".into(), data.len() != 200);
        return true;
    }
    // (Innovv N2 dashcam)
    // 0000: 56 69 69 64 75 72 65 32 30 32 36 2f 30 34 2f 31 [Viidure2026/04/1]
    // 0010: 36 20 30 31 3a 30 31 3a 30 32 20 4e 3a 34 32 2e [6 01:01:02 N:42.]
    // 0020: 32 31 31 34 32 34 20 57 3a 38 38 2e 33 32 30 39 [211424 W:88.3209]
    // 0030: 37 35 20 38 39 2e 31 20 6b 6d 2f 68 20 32 36 37 [75 89.1 km/h 267]
    // 0040: 2e 33 38 20 32 33 37 2e 38 30 20 31 30 20 78 3a [.38 237.80 10 x:]
    // 0050: 2d 30 2e 30 30 31 20 79 3a 2d 30 2e 30 30 31 20 [-0.001 y:-0.001 ]
    // 0060: 7a 3a 2d 30 2e 30 30 31 00 00 00 00 00 00 00 00 [z:-0.001........]
    let re = rx!(r"^Viidure(20\d{2})/(\d{2})/(\d{2})\ (\d{2}:\d{2}:\d{2})\ ([NS]):(\S+)\ ([EW]):(\S+)
        \ (\S+)\ km/h\ (\S+)\ (\S+)\ (\S+)\ x:(\S+)\ y:(\S+)\ z:(\S+)"; "sx");
    let Some(m) = re.captures(data) else { return false };
    et.next_doc();
    found(et, "GPSDateTime", format!("{}:{}:{} {}Z", m.text(1), m.text(2), m.text(3), m.text(4)));
    found(et, "GPSLatitude", with_sign(m.pstr(6), m.get(5) == Some(b"S")));
    found(et, "GPSLongitude", with_sign(m.pstr(8), m.get(7) == Some(b"W")));
    found(et, "GPSSpeed", m.pstr(9));
    found(et, "GPSTrack", m.pstr(10));
    found(et, "GPSAltitude", m.pstr(11));
    // (not sure what group 12 is -- was a constant "10" in my sample)
    found(et, "Accelerometer", [13, 14, 15].map(|i| m.pstr(i)).join(&b' '));
    et.set("FoundGoodGPS", 1);
    et.doc_num = Sv::Undef;
    true
}

/// Parse a stream that isn't in the program map. Returns true if we want to parse more of these.
pub(super) fn parse_dashcam(et: &mut ExifTool, pid: i64, data: &PStr) -> bool {
    let encrypted = rx!(r"^.{44}A\0{3}.{4}([NS])\0{3}.{4}([EW])\0{3}"; "s");
    let more = if let Some(m) = rx!(r"^(.{164})?(.{24})A[NS][EW]"; "s").captures(data) {
        parse_novatek(et, data, &m);
        true
    } else if rx!(r"^(V00|A([NS])([EW]))\0"; "s").is_match(data) {
        parse_innovv(et, data);
        true
    } else if rx!(r"^\$(GPSINFO|GSNRINFO),").is_match(data) {
        parse_gpsinfo(et, data);
        true
    } else if rx!(r"\$GPRMC,").is_match(data) {
        parse_encrypted_nmea(et, data);
        false
    } else if let Some(m) = rx!(r"\$GSENSORD,\s*(\d+),\s*(\d+),\s*(\d+),").captures(data) {
        // Jomise T860S-GM dashcam
        et.doc_num = et.doc_count.into();
        // (NC - values range from 0 to 6)
        found(et, "Accelerometer", [1, 2, 3].map(|i| m.pstr(i)).join(&b' '));
        false
    } else if let Some(m) = encrypted.captures(data).filter(|_| data.len() >= 84) {
        parse_encrypted_record(et, data, &m);
        true
    } else if data.len() >= 64 && substr(data, 32, 2) == b"$S" {
        parse_dod(et, data);
        true
    } else if rx!(r"^skip.{4}LIGOGPSINFO\0"; "s").is_match(data) {
        // (this record contains 2 copies of the same 'skip' atom in my sample --
        //  only extract data from the first one)
        process_ligo(et, data, 8, format!("Ligo0x{pid:04x}"), true);
        false
    } else {
        // (skip over unrecognized packets)
        et.flag("FoundGoodGPS")
    };
    et.doc_num = Sv::Undef;
    more
}

/// Blueskysea B4K, Novatek NT96670:
/// ```text
/// 0000: 01 00 ff 00 30 31 32 33 34 35 37 38 61 62 63 64 [....01234578abcd]
/// 0010: 65 66 67 0a 00 00 00 00 00 00 00 00 00 00 00 00 [efg.............]
/// 0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0030: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0040: 00 00 00 00 30 31 32 33 34 35 37 38 71 77 65 72 [....01234578qwer]
/// 0050: 74 79 75 69 6f 70 0a 00 00 00 00 00 00 00 00 00 [tyuiop..........]
/// 0060: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0070: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0080: 00 00 00 00 63 38 61 61 32 35 63 66 34 35 65 65 [....c8aa25cf45ee]
/// 0090: 61 39 65 32 34 34 32 66 61 65 62 35 65 30 39 39 [a9e2442faeb5e099]
/// 00a0: 30 37 64 34 15 00 00 00 10 00 00 00 1b 00 00 00 [07d4............]
/// 00b0: 15 00 00 00 01 00 00 00 09 00 00 00 41 4e 57 00 [............ANW.]
/// 00c0: 82 9a 57 45 98 b2 00 46 66 66 e4 41 d7 e3 14 43 [..WE...Fff.A...C]
/// 00d0: 01 00 02 00 03 00 04 00 05 00 06 00             [............]
/// ```
/// Viofo A119V3:
/// ```text
/// 0000: 08 00 00 00 07 00 00 00 18 00 00 00 15 00 00 00 [................]
/// 0010: 03 00 00 00 0b 00 00 00 41 4e 45 00 01 f2 ac 45 [........ANE....E]
/// 0020: 2d 7f 6e 45 b8 1e 97 41 d7 23 46 43 00 00 00 00 [-.nE...A.#FC....]
/// ```
fn parse_novatek(et: &mut ExifTool, data: &PStr, m: &Captures) {
    // pad with dummy header and parse with existing FreeGPS code (minimum 92 bytes)
    let start = m.get(1).map_or(0, <[u8]>::len);
    let record = [&[0; 16], data.get(start..).unwrap_or(&[]), &[0; 20]].concat();
    process_free_gps(et, &mut DirInfo::from_data(record), table("QuickTime::Stream"));
}

/// INNOVV TS video (same format as INNOVV MP4)
fn parse_innovv(et: &mut ExifTool, data: &PStr) {
    set_byte_order("II");
    for m in rx!(r"((V00|A[NS][EW])\0.{28})").captures_iter(data) {
        let d = m.get(1).unwrap_or(&[]);
        et.next_doc();
        if m.get(2) != Some(b"V00") {
            // (abs just to be safe)
            let lat = num::abs(&convert_lat_lon(get_float(d, 4).abs()));
            let lon = num::abs(&convert_lat_lon(get_float(d, 8).abs()));
            found(et, "GPSLatitude", with_sign(lat, d.get(1) == Some(&b'S')));
            found(et, "GPSLongitude", with_sign(lon, d.get(2) == Some(&b'W')));
            found(et, "GPSSpeed", get_float(d, 12) * KNOTS_TO_KPH);
            found(et, "GPSSpeedRef", "K");
            found(et, "GPSTrack", get_float(d, 16));
            found(et, "GPSTrackRef", "T");
        }
        let signed = |n: i64| if n >= 0x80000000 { n - 4294967296 } else { n };
        found(et, "Accelerometer", join(&[20, 24, 28].map(|i| signed(le32(d, i)))));
    }
    set_byte_order("MM");
    et.set("FoundGoodGPS", 1); // (necessary to skip over empty/unknown INNOV records)
}

/// ```text
/// $GPSINFO,0x0004,2021.08.09 13:27:36,2341.54561,12031.70135,8.0,51,153,0,0,\x0d
/// $GSNRINFO,0.01,0.04,0.25\0
/// ```
fn parse_gpsinfo(et: &mut ExifTool, data: &PStr) {
    let text: Vec<u8> =
        data.iter().filter(|b| **b != 0).map(|b| if *b == b'\r' { b'\n' } else { *b }).collect();
    let lines = rx!(r"\x0a").split(&text, 0);
    let mut last_time: Option<PStr> = None;
    for line in &lines {
        if line.starts_with(b"$GPSINFO") {
            // (always the first line in ExifTool)
            let fields = rx!(",").split(&lines[0], 0);
            let [_, _, time, lat, lon, speed, _, track, ..] = &fields[..] else { continue };
            // ignore duplicate fixes
            if last_time.as_ref().is_some_and(|t| t == time && Sv::from(t.clone()).truthy()) {
                continue;
            }
            last_time = Some(time.clone());
            et.next_doc();
            // (untested, and probably doesn't work for S/W hemispheres)
            let [lat, lon] = [lat, lon].map(|v| convert_lat_lon(num::numify_warn(&v.into(), "division (/)")));
            // field 1 - flags? values: '0x0001','0x0004','0x0008','0x0010'
            found(et, "GPSDateTime", time.split(|b| *b == b'.').collect::<Vec<_>>().join(&b':'));
            found(et, "GPSLatitude", lat);
            found(et, "GPSLongitude", lon);
            found(et, "GPSSpeed", speed.clone());
            found(et, "GPSSpeedRef", "K");
            // field 6 - values: 48-60
            found(et, "GPSTrack", track.clone());
            found(et, "GPSTrackRef", "T");
            // fields 8 and 9 - always 0
        } else if line.starts_with(b"$GSNRINFO") {
            let fields = rx!(",").split(line, 0);
            found(et, "Accelerometer", fields.get(1..).unwrap_or(&[]).join(&b' '));
        }
    }
}

/// Jomise T860S-GM dashcam:
/// ```text
/// $GPRMC,hhmmss.ss,A,ddmm.mmmmm,N,dddmm.mmmmm,W,spd-kts,dir-dg,DDMMYY,,M*cs - lat,lon,spd from video
/// $GPRMC,172255.00,A,:985.95194,N,17170.14674,W,029.678,170.68,240822,,,D*7B - N47.70428,W122.15338,35mph
/// $GPRMC,192643.00,A,:987.94979,N,17171.07268,W,010.059,079.61,111122,,,A*73 - N47.71862,W122.16437,12mph
/// $GPRMC,192743.00,A,:988.72110,N,17171.04873,W,017.477,001.03,111122,,,A*78 - N47.72421,W122.16408,20mph
/// $GPRMC,192844.00,A,:989.43771,N,17171.03538,W,016.889,001.20,111122,,,A*7B - N47.72932,W122.16393,19mph
/// $GPRMC,005241.00,A,:987.70873,N,17171.81293,W,000.284,354.78,141122,,,A*7F - N47.71687,W122.17318,0mph
/// $GPRMC,005341.00,A,:987.90851,N,17171.85380,W,000.080,349.36,141122,,,A*7C - N47.71832,W122.17367,0mph
/// $GPRMC,005441.00,A,:987.94538,N,17171.21783,W,029.686,091.09,141122,,,A*7A - N47.71859,W122.16630,35mph
/// $GPRMC,002816.00,A,6820.67273,N,13424.26599,W,000.045,000.00,261122,,,A*79 - N29.52096,W95.55953,0mph (seattle)
/// $GPRMC,035136.00,A,:981.47322,N,17170.14105,W,024.594,180.50,291122,,,D*79 - N47.67180,W122.15328,28mph
/// ```
fn parse_encrypted_nmea(et: &mut ExifTool, data: &PStr) {
    let re = rx!(r"\$[A-Z]{2}RMC,(\d{2})(\d{2})(\d+(\.\d*)?),A?,(.{2})(\d{2}\.\d+),([NS]),(.{3})(\d{2}\.\d+),([EW]),
        (\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)"; "x");
    for m in re.captures_iter(data) {
        let [day, month, year] = [13, 14, 15].map(|i| m.int(i));
        // do some basic sanity checks on the date
        if day > 31 || month > 12 || year > 99 {
            break;
        }
        et.next_doc();
        let year = year + if year >= 70 { 1900 } else { 2000 };
        let time = [1, 2, 3].map(|i| m.int(i));
        let time = psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2dZ", year, month, day, time[0], time[1], time[2]);
        found(et, "GPSDateTime", time);
        if m.get(11).is_some_and(|v| !v.is_empty()) {
            found(et, "GPSSpeed", times(m.pstr(11), KNOTS_TO_KPH));
        }
        if m.get(12).is_some_and(|v| !v.is_empty()) {
            found(et, "GPSTrack", m.pstr(12));
        }
        // it looks like maybe the degrees are xor-ed with something,
        // and the minutes have some scaling factor and offset?
        // (the code below is approximately correct for my only sample)
        let encrypted = [m.get(5), m.get(8)].map(Option::unwrap_or_default).concat();
        // (empirical based on 1 sample; may be completely off base)
        let chars: Vec<u8> = encrypted.iter().zip([0x0e, 0x0e, 0x00, 0x05, 0x03]).map(|(b, x)| b ^ x).collect();
        if !chars.iter().all(u8::is_ascii_digit) {
            et.warn("Error decrypting GPS degrees");
            continue;
        }
        et.warn("Decryption of this GPS is highly experimental. More testing samples are required");
        let number = |d: &[u8]| Sv::from(d).to_num();
        let minutes = |i| number(m.get(i).unwrap_or(&[]));
        let lat = number(substr(&chars, 0, 2)) + ((minutes(6) - 85.95194) / 2.43051724137931 + 42.2568) / 60.0;
        let lon = number(substr(&chars, 2, 3)) + ((minutes(9) - 70.14674) / 1.460987654320988 + 9.2028) / 60.0;
        found(et, "GPSLatitude", with_sign(lat, m.get(7) != Some(b"N")));
        found(et, "GPSLongitude", with_sign(lon, m.get(10) != Some(b"E")));
    }
}

/// Record with encrypted coordinates (forum11320).
fn parse_encrypted_record(et: &mut ExifTool, data: &PStr, m: &Captures) {
    set_byte_order("II");
    et.warn("GPSLatitude/Longitude encryption is not yet known, so these will be wrong");
    et.next_doc();
    let [hour, minute, second, year, month, day] = [32, 36, 40, 72, 76, 80].map(|i| le32(data, i));
    let time = psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", year + 2000, month, day, hour, minute, second);
    found(et, "GPSDateTime", time);
    // (abs just to be safe)
    found(et, "GPSLatitude", with_sign(get_float(data, 48).abs(), m.get(1) == Some(b"S")));
    found(et, "GPSLongitude", with_sign(get_float(data, 56).abs(), m.get(2) == Some(b"W")));
    found(et, "GPSSpeed", get_float(data, 64));
    found(et, "GPSSpeedRef", "K");
    found(et, "GPSTrack", get_float(data, 68));
    found(et, "GPSTrackRef", "T");
    set_byte_order("MM");
}

/// DOD_LS600W.TS: a cyclical list of 32-byte samples
fn parse_dod(et: &mut ExifTool, data: &PStr) {
    let len = data.len() as i64;
    let is_sample = |pos| substr(data, pos, 2) == b"$S";
    // find the earliest sample time in the cyclical list
    let mut pos = 32;
    let mut last: &[u8] = b"\0";
    for i in (32..len - 32).step_by(32) {
        let time = substr(data, i + 6, 8);
        if last > time {
            pos = i; // earliest sample if time goes backwards
            break;
        }
        last = time;
    }
    for _ in (32..len - 32).step_by(32) {
        if pos > len - 32 {
            pos = 32;
        }
        if !is_sample(pos) {
            break;
        }
        et.next_doc();
        let [month, day, hour, minute] = [8, 9, 10, 11].map(|i| get8u(data, pos + i));
        let second = be16(data, pos + 12) as f64 / 10.0;
        let date = psprintf!("%.4d:%.2d:%.2d", be16(data, pos + 6), month, day);
        let time = psprintf!("%.2d:%.2d:%04.1fZ", hour, minute, second);
        found(et, "GPSDateTime", [date, time].join(&b' '));
        found(et, "GPSLatitude", be32(data, pos + 15) as f64 * 1e-7);
        found(et, "GPSLongitude", be32(data, pos + 19) as f64 * 1e-7);
        found(et, "GPSSpeed", be16(data, pos + 2) as f64 * 0.036); // convert from metres per 100 s
        let mut track = be16(data, pos + 4);
        if track & 0x8000 != 0 {
            track += 36000 - 65536; // convert signed integer into range 0-36000
        }
        found(et, "GPSTrack", track as f64 / 100.0);
        pos += 32;
    }
    // Note: 10 bytes after last GPS record look like a single 3-axis accelerometer reading:
    // eg. fd ff 00 00 ff ff 00 00 01 00
    et.set("FoundGoodGPS", 1); // so we skip over unrecognized packets
}
