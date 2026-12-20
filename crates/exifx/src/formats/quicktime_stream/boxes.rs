// SPDX-License-Identifier: GPL-3.0-or-later
//! Boxes and samples with the positions and sensor data of different cameras. Most of them are
//! a list of records with a fixed size.

use super::text::{process_text, process_text_dir};
use super::{
    convert_lat_lon, ee_warn, join, set_gps_date_time, signed, stream_table, times, KNOTS_TO_KPH, MPH_TO_KPH,
};
use crate::engine::binary::{
    get16s, get16u, get32s, get32u, get64s, get64u, get8s, get8u, get_double, le16, le32, read_value, set_order, Order,
};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{require, table as tag_table, Table};
use crate::engine::ExifTool;
use crate::formats::import::read_json;
use crate::formats::xmp::decode_base64;
use crate::perl::{Hv, Sv};
use crate::{psprintf, rx};

/// Length of the directory to process: only the first record without the ExtractEmbedded
/// option.
fn limit_records(et: &mut ExifTool, dir: &DirInfo, rec_len: i64) -> i64 {
    let len = dir.len();
    if len > rec_len && !et.options.extract_embedded.truthy() {
        ee_warn(et);
        return rec_len;
    }
    len
}

/// Process QuickTime '3gf' timed metadata (Pittasoft Blackvue dashcam).
///
/// @perl Image::ExifTool::QuickTime::Process_3gf
pub fn process_3gf(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    const REC_LEN: i64 = 10;
    let data = dir.data();
    et.verbose_dir("3gf", None, dir.dir_len);
    let end = limit_records(et, dir, REC_LEN);
    let mut pos = 0;
    while pos + REC_LEN <= end {
        et.next_doc();
        let time = get32u(&data, pos);
        if time == 0xffffffff {
            break;
        }
        let acc = [4, 6, 8].map(|i| Sv::Num(get16s(&data, pos + i) as f64 / 10.0));
        et.handle_tag(table, "TimeCode", time as f64 / 1000.0);
        et.handle_tag(table, "Accelerometer", join(&acc));
        pos += REC_LEN;
    }
    et.doc_num = Sv::Undef;
    1
}

/// Process DuDuBell M1 dashcam / VSYS M6L 'gps0' atom.
/// (Lamax S9 dual dashcam also uses 'gps0' atom, but encrypted text format)
///
/// @perl Image::ExifTool::QuickTime::Process_gps0
pub fn process_gps0(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("gps0", None, dir.dir_len);
    // check for encrypted format written by Lamax S9 dual dashcam
    // (similar to Ambarella A12, but in multiple 311-byte records)
    let encrypted = rx!(r"^.{2}\xf2\xe1\xf0\xeeTT\x98"; "s");
    if encrypted.is_match(&data) {
        const REC_LEN: i64 = 311;
        let mut pos = 0;
        while pos + REC_LEN <= dir.len() {
            let rec = data.substr(pos, REC_LEN);
            if !encrypted.is_match(&rec) {
                break;
            }
            et.next_doc();
            process_text(et, &rec, table, false);
            pos += 2 * REC_LEN; // (skips every other record)
        }
        et.doc_num = Sv::Undef;
        return 1;
    }
    const REC_LEN: i64 = 32;
    set_order(Order::Little);
    let end = limit_records(et, dir, REC_LEN);
    let mut pos = 0;
    while pos + REC_LEN <= end {
        et.next_doc();
        let start = pos;
        pos += REC_LEN;
        // lat/long are in DDDMM.MMMM format
        let (lat, lon) = (get_double(&data, start), get_double(&data, start + 8));
        if lat.abs() > 9000.0 || lon.abs() > 18000.0 {
            continue;
        }
        let d = |i: i64| get8u(&data, start + 22 + i); // date/time
        let date = psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2dZ", d(0) + 2000, d(1), d(2), d(3), d(4), d(5));
        et.handle_tag(table, "GPSDateTime", date);
        et.handle_tag(table, "GPSLatitude", convert_lat_lon(lat));
        et.handle_tag(table, "GPSLongitude", convert_lat_lon(lon));
        et.handle_tag(table, "GPSSpeed", get16u(&data, start + 0x14));
        et.handle_tag(table, "GPSTrack", get8u(&data, start + 0x1c) * 2); // (NC)
        et.handle_tag(table, "GPSAltitude", get32s(&data, start + 0x10));
        // yet to be decoded:
        // 0x1d - int8u[3] seen: "1 1 0"
    }
    et.doc_num = Sv::Undef;
    set_order(Order::Big);
    1
}

/// Process DuDuBell M1 dashcam / VSYS M6L 'gsen' atom.
///
/// @perl Image::ExifTool::QuickTime::Process_gsen
pub fn process_gsen(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    const REC_LEN: i64 = 3;
    let data = dir.data();
    et.verbose_dir("gsen", None, dir.dir_len);
    let end = limit_records(et, dir, REC_LEN);
    let mut pos = 0;
    while pos + REC_LEN <= end {
        et.next_doc();
        let acc = [0, 1, 2].map(|i| Sv::Num(get8s(&data, pos + i) as f64 / 16.0));
        et.handle_tag(table, "Accelerometer", join(&acc));
        // (there are no associated timestamps, but these are sampled at 5 Hz in my test video)
        pos += REC_LEN;
    }
    et.doc_num = Sv::Undef;
    1
}

/// Process 'gdat' atom Base64-encoded JSON-format timed GPS used by Nextbase software.
///
/// @perl Image::ExifTool::QuickTime::Process_gdat
pub fn process_gdat(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    if !et.options.extract_embedded.truthy() {
        et.warn_minor("Use the ExtractEmbedded option to extract timed GPSData", 3);
        return 0;
    }
    require("Image::ExifTool::XMP");
    let mut database = Hv::new();
    // (there is no record if the text isn't valid)
    let _ = read_json(&Raf::from_data(decode_base64(&dir.data())), &mut database, None, None);
    let Some(info) = database.get(&b"*"[..]) else { return 0 };
    let model = info.get("cameraModel");
    if model.truthy() {
        et.handle_tag(table, "CameraModel", model);
    }
    let gps = info.get("gpsData");
    let Some(list) = gps.as_list() else { return 0 };
    for fix in list.iter().filter(|fix| fix.is_hash() && fix.get("gpsStatus").str_eq("A")) {
        et.next_doc();
        let date = fix.get("datetime");
        if date.truthy() {
            let replace = |b: &u8| match b {
                b'-' => b':',
                b'T' => b' ',
                _ => *b,
            };
            et.handle_tag(table, "GPSDateTime", date.to_pstr().iter().map(replace).collect::<Vec<u8>>());
        }
        let names = [("lat", "GPSLatitude"), ("lon", "GPSLongitude"), ("speed", "GPSSpeed"), ("bearing", "GPSTrack")];
        for (key, name) in names {
            let Some(val) = fix.get(key).defined() else { continue };
            et.handle_tag(table, name, if key == "speed" { times(val, MPH_TO_KPH).into() } else { val });
        }
        let acc = ["xAcc", "yAcc", "zAcc"].map(|key| fix.get(key));
        if acc.iter().all(Sv::is_defined) {
            et.handle_tag(table, "Accelerometer", join(&acc));
        }
    }
    et.doc_num = Sv::Undef;
    1
}

/// Extract GPS from Nextbase 'nbmt' atom.
///
/// @perl Image::ExifTool::QuickTime::Process_nbmt
pub fn process_nbmt(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    if !et.options.extract_embedded.truthy() {
        et.warn_minor("Use the ExtractEmbedded option to extract timed GPSData", 3);
        return 1;
    }
    let forget = |et: &mut ExifTool| {
        et.delete("UnknownTextCount");
        et.delete("NoMoreTextDecoding");
    };
    et.doc_num = Sv::Int(et.doc_count + 1);
    forget(et);
    et.set_group1 = Some("Nextbase".into());
    process_text_dir(et, dir, table, true);
    et.set_group1 = None;
    forget(et);
    et.doc_num = Sv::Undef;
    1
}

/// Process Kenwood drv-a301w dashcam 'udta' atom. Sample data:
///
/// ```text
/// 0000: 56 49 44 45 4f 55 55 55 55 55 55 55 55 55 55 55 [VIDEOUUUUUUUUUUU]
/// 0010: 55 55 55 55 55 55 55 55 55 55 55 fe fe 32 30 32 [UUUUUUUUUUU..202]
/// 0020: 33 30 31 30 37 31 31 31 39 31 34 2e 32 30 32 33 [30107111914.2023]
/// 0030: 30 31 30 37 31 31 31 39 31 35 03 4e 34 37 33 37 [0107111915.N4737]
/// 0040: 37 30 35 33 57 31 32 32 30 39 39 30 31 34 2b 30 [7053W122099014+0]
/// 0050: 30 35 38 30 30 30 2b 30 30 36 2b 30 30 39 2b 30 [058000+006+009+0]
/// 0060: 30 34 2b 30 30 32 2b 30 30 39 2b 30 30 35 2b 30 [04+002+009+005+0]
/// ```
///
/// @perl Image::ExifTool::QuickTime::ProcessKenwood
pub fn process_kenwood(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    for record in rx!(r"\xfe\xfe([^\xfe]+)").captures_iter(&data) {
        if !kenwood_record(et, &record[1], table) {
            continue;
        }
        if !et.options.extract_embedded.truthy() {
            et.warn_minor("Use the ExtractEmbedded option to extract all timed GPS", 3);
            break;
        }
    }
    et.doc_num = Sv::Undef;
    1
}

/// One record of a Kenwood dashcam. False if it isn't complete.
fn kenwood_record(et: &mut ExifTool, data: &[u8], table: Table) -> bool {
    let date = rx!(r"\G(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})."; "s");
    let Some(m) = date.captures(data) else { return false };
    let t = |i: usize| m.text(i);
    // (likely local time zone, but not confirmed)
    let time = format!("{}:{}:{} {}:{}:{}", t(1), t(2), t(3), t(4), t(5), t(6));
    // ignore second date (what is this for?)
    let Some(m) = date.captures_at(data, m.end()) else { return false };
    let Some(m) = rx!(r"\G([NS])(\d+)([EW])(\d+)").captures_at(data, m.end()) else { return false };
    let degrees = |i: usize| convert_lat_lon(Sv::from(m.pstr(i)).to_num() / 1e4);
    et.next_doc();
    et.handle_tag(table, "GPSDateTime", time);
    et.handle_tag(table, "GPSLatitude", signed(degrees(2), &m[1] == b"S"));
    et.handle_tag(table, "GPSLongitude", signed(degrees(4), &m[3] == b"W"));
    let Some(m) = rx!(r"\G([-+]\d{4})(\d+)").captures_at(data, m.end()) else { return false };
    et.handle_tag(table, "GPSAltitude", Sv::from(m.pstr(1)).numify()); // (NC, educated guess)
    et.handle_tag(table, "GPSSpeed", m.pstr(2)); // (km/h)
    let mut acc = Vec::new();
    let mut pos = m.end();
    while let Some(m) = rx!(r"\G([-+]\d+)([-+]\d+)([-+]\d+)").captures_at(data, pos) {
        acc.extend((1..=3).map(|i| Sv::Num(Sv::from(m.pstr(i)).to_num() / 1000.0)));
        pos = m.end();
    }
    if !acc.is_empty() {
        et.handle_tag(table, "Accelerometer", join(&acc));
    }
    true
}

/// Process CAMM metadata.
///
/// @perl Image::ExifTool::QuickTime::ProcessCAMM
pub fn process_camm(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - pos);
    let mut result = 0;
    while pos + 4 < end {
        let kind = get16u(&data, pos + 2);
        // camm record size for each type, including 4-byte header
        let size = match kind {
            1 => 12,
            2 | 3 | 4 | 7 => 16,
            5 => 28,
            6 => 60,
            _ => {
                et.warn(format!("Unknown camm record type {kind}"));
                break;
            }
        };
        if pos + size > end {
            et.warn(format!("Truncated camm record {kind}"));
            break;
        }
        dir.dir_start = Some(pos);
        dir.dir_len = Some(size);
        if et.process_binary_data(dir, tag_table(&format!("QuickTime::camm{kind}"))) != 0 {
            result = 1;
        }
        // not sure if this is according to specification, but I have seen multiple
        // camm records all in a single sample, so step forward to process the next one
        pos += size;
    }
    result
}

/// Process Garmin GPS 'uuid' atom.
///
/// Note: This format is used by the Garmin DriveAssist 51, but the DriveAssist 50
/// uses a completely different format.  :(
///
/// @perl Image::ExifTool::QuickTime::ProcessGarminGPS
pub fn process_garmin_gps(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    const REC_LEN: usize = 20;
    /// time is relative to Jan 1, 1904
    const EPOCH: i64 = (66 * 365 + 17) * 24 * 3600;
    /// scaling factor for lat/lon
    const SCALE: f64 = 180.0 / (32768.0 * 65536.0);
    /// Coordinates without a GPS fix
    const NO_FIX: i64 = -2147483648;
    let data = dir.data();
    let mut pos = 33;
    et.verbose_dir("GarminGPS", None, None);
    et.set_group1 = Some("Garmin".into());
    while pos + REC_LEN <= data.len() {
        et.next_doc();
        let time = convert_unix_time(&(get32u(&data, pos) - EPOCH).into(), false, None);
        let (lat, lon) = (get32s(&data, pos + 12), get32s(&data, pos + 16));
        let speed = get16u(&data, pos + 4); // (in mph)
        et.handle_tag(table, "GPSDateTime", [&time[..], b"Z"].concat());
        // skip bad GPS fixes
        if lat != NO_FIX || lon != NO_FIX {
            et.handle_tag(table, "GPSLatitude", lat as f64 * SCALE);
            et.handle_tag(table, "GPSLongitude", lon as f64 * SCALE);
            et.handle_tag(table, "GPSSpeed", speed);
            et.handle_tag(table, "GPSSpeedRef", "M");
        }
        pos += REC_LEN;
    }
    et.doc_num = Sv::Undef;
    et.set_group1 = None;
    1
}

/// Process 360Fly 'uuid' atom containing sensor data.
/// (ref <https://github.com/JamesHeinrich/getID3/blob/master/getid3/module.audio-video.quicktime.php>)
///
/// @perl Image::ExifTool::QuickTime::Process360Fly
pub fn process_360fly(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    const REC_LEN: i64 = 32;
    /// Type of GPS records
    const GPS: i64 = 5;
    let data = dir.data();
    let mut last_time = None;
    let mut pos = 16;
    while pos + REC_LEN <= data.len() as i64 {
        let kind = get8u(&data, pos);
        let time = get64u(&data, pos + 2); // (only valid for some types)
        if table.contains(kind) && last_time != Some(time) {
            et.next_doc();
            last_time = Some(time);
        }
        et.handle_tag_with(table, kind, Sv::Undef, Parms::at(&data, pos, REC_LEN));
        // synthesize GPSDateTime from the timestamp for GPS records
        if kind == GPS {
            set_gps_date_time(et, stream_table(), &Sv::Num(time as u64 as f64 / 1e6), false);
        }
        pos += REC_LEN;
    }
    et.doc_num = Sv::Undef;
    1
}

/// Process GPS from Vantrue N2S dashcam:
///
/// ```text
/// 0000: 46 4d 41 53 00 00 00 00 00 00 00 00 00 00 00 00 [FMAS............]
/// 0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0030: 02 08 01 08 06 08 02 04 07 02 06 00 00 00 00 00 [................]
/// 0040: 00 00 00 00 00 00 00 00 4f 46 4e 49 4d 4d 41 53 [........OFNIMMAS]
/// 0050: 53 41 4d 4d 01 00 00 00 00 00 00 00 00 00 00 00 [SAMM............]
/// 0060: e5 07 09 18 08 00 22 00 02 00 00 00 a1 82 8a bf [......".........]
/// 0070: 89 23 8e bd 0b 2c 30 bc 41 57 4e 51 16 00 a1 01 [.#...,0.AWNQ....]
/// 0080: 29 26 27 0c 4b 00 49 00 00 00 00 00 00 00 00 00 [)&'.K.I.........]
/// 0090: 00 00 00 00 00 00 00 00 00 52 00 00 00 00 00 00 [.........R......]
/// ```
///
/// @perl Image::ExifTool::QuickTime::ProcessFMAS
pub fn process_fmas(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    if data.len() < 160 || !rx!(r"^FMAS\0\0\0\0.{72}SAMM.{36}A"; "s").is_match(&data) {
        return 0;
    }
    et.verbose_dir("FMAS", None, Some(data.len() as i64));
    set_order(Order::Little);
    let acc = read_value(&data, 0x6c, "float", Some(3), None); // (looks like Z comes first in my sample)
    let byte = |pos: usize| get8u(&data, pos);
    let degrees = |deg: usize, min: usize, sec: usize| {
        byte(deg) as f64 + (byte(min) as f64 + le16(&data, sec) as f64 / 6000.0) / 60.0
    };
    let lon = degrees(0x7b, 0x7c, 0x7e); // (why zero byte at 0x7d?)
    let lat = degrees(0x80, 0x81, 0x82);
    let date = psprintf!(
        "%.4d:%.2d:%.2d %.2d:%.2d:%.2d",
        le16(&data, 0x60),
        byte(0x62),
        byte(0x63),
        byte(0x64),
        byte(0x65),
        byte(0x66)
    );
    et.handle_tag(table, "GPSDateTime", date);
    et.handle_tag(table, "GPSLatitude", signed(lat, data.get(0x7a) == Some(&b'S')));
    et.handle_tag(table, "GPSLongitude", signed(lon, data.get(0x79) == Some(&b'W')));
    et.handle_tag(table, "GPSSpeed", le16(&data, 0x84) as f64 * MPH_TO_KPH); // convert mph -> kph
    et.handle_tag(table, "GPSTrack", le16(&data, 0x86));
    et.handle_tag(table, "Accelerometer", acc);
    set_order(Order::Big);
    1
}

/// Process GPS from Wolfbox G900 Dashcam and Redtiger F9 4K:
///
/// ```text
/// 0000: 65 00 00 00 00 00 00 00 31 01 01 00 e3 ff 00 00 [e.......1.......]
/// 0010: 04 00 00 00 10 00 00 00 2a 00 00 00 00 00 00 00 [........*.......]
/// 0020: 01 00 00 00 00 00 00 00 8b 33 ff 51 00 00 00 00 [.........3.Q....]
/// 0030: a0 86 01 00 00 00 00 00 4d 5e 07 fa ff ff ff ff [........M^......]
/// 0040: a0 86 01 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0050: 64 00 00 00 00 00 00 00 90 21 00 00 00 00 00 00 [d........!......]
/// 0060: 64 00 00 00 00 00 00 00 18 00 00 00 03 00 00 00 [d...............]
/// 0070: e8 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0080: 00 00 00 00 00 00 00 00 30 30 30 30 30 30 30 30 [........00000000]
/// 0090: 30 30 30 30 30 30 30 30 48 59 54 48 00 00 00 00 [00000000HYTH....]
/// 00a0: 0c 00 00 00 10 00 00 00 2a 00 00 00 00 00 00 00 [........*.......]
/// 00b0: 4f 3f 0c 1f 00 00 00 00 a0 86 01 00 00 00 00 00 [O?..............]
/// 00c0: 7f cf 2d ff ff ff ff ff a0 86 01 00 00 00 00 00 [..-.............]
/// 00d0: 01 00 00 00 08 00 00 00 0a 00 00 00 00 00 00 00 [................]
/// 00e0: 0a 00 00 00 00 00 00 00 e8 03 00 00 00 00 00 00 [................]
/// 00f0: 0a 00 00 00 00 00 00 00 4d 00 00 00 00 00 00 00 [........M.......]
/// ```
///
/// lat/lon at 0xb0/0xc0 and 0x128/0x138, h/m/s at 0x10 and 0xa0 and 0x148 (the first imprinted
/// on the video, and the latter 2 presumed UTC, but there is a 1 second offset for the
/// Redtiger), spd at 0x48, dir at 0x58, alt at 0xe8.
///
/// Redtiger F9 4K Dual Front and Rear Mini Dash Cam:
///
/// ```text
/// 0000: 01 00 00 00 00 00 00 00 f4 ff 5d fe 24 00 00 00 [..........].$...]
/// 0010: 10 00 00 00 2d 00 00 00 25 00 00 00 00 00 00 00 [....-...%.......]
/// 0020: 01 00 00 00 00 00 00 00 44 eb 8f 00 00 00 00 00 [........D.......]
/// 0030: 10 27 00 00 00 00 00 00 1b 94 8a 04 00 00 00 00 [.'..............]
/// 0040: 10 27 00 00 00 00 00 00 8c 69 00 00 00 00 00 00 [.'.......i......]
/// 0050: e8 03 00 00 00 00 00 00 ba 47 00 00 00 00 00 00 [.........G......]
/// 0060: 64 00 00 00 00 00 00 00 19 00 00 00 05 00 00 00 [d...............]
/// 0070: e9 07 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0080: 00 00 00 00 00 00 00 00 30 30 30 30 30 30 30 30 [........00000000]
/// 0090: 30 30 30 30 30 30 30 30 58 58 58 58 00 00 00 00 [00000000XXXX....]
/// 00a0: 08 00 00 00 2d 00 00 00 24 00 00 00 00 00 00 00 [....-...$.......]
/// 00b0: 90 eb 8f 00 00 00 00 00 10 27 00 00 00 00 00 00 [.........'......]
/// 00c0: 20 94 8a 04 00 00 00 00 10 27 00 00 00 00 00 00 [ ........'......]
/// 00d0: 01 00 00 00 11 00 00 00 40 00 00 00 00 00 00 00 [........@.......]
/// 00e0: 64 00 00 00 00 00 00 00 8a 00 00 00 00 00 00 00 [d...............]
/// 00f0: 0a 00 00 00 00 00 00 00 4d 00 00 00 00 00 00 00 [........M.......]
/// ```
///
/// @perl Image::ExifTool::QuickTime::ProcessWolfbox
pub fn process_wolfbox(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    if data.len() < 0xf8 {
        return 0;
    }
    et.verbose_dir("Wolfbox", None, Some(data.len() as i64));
    set_order(Order::Little);
    let t = |pos: usize| le32(&data, pos);
    let time =
        psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2dZ", t(0x70), t(0x6c), t(0x68), t(0xa0), t(0xa4), t(0xa8));
    let [speed, track, lat, lon, altitude] = [0x48, 0x58, 0xb0, 0xc0, 0xe8].map(|pos: usize| {
        let scale = get64s(&data, pos + 8);
        get64s(&data, pos) as f64 / if scale == 0 { 1.0 } else { scale as f64 }
    });
    et.handle_tag(table, "GPSDateTime", time);
    et.handle_tag(table, "GPSLatitude", convert_lat_lon(lat));
    et.handle_tag(table, "GPSLongitude", convert_lat_lon(lon));
    et.handle_tag(table, "GPSSpeed", speed * KNOTS_TO_KPH);
    et.handle_tag(table, "GPSTrack", track);
    et.handle_tag(table, "GPSAltitude", altitude);
    1
}
