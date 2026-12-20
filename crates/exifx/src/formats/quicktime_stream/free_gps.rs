// SPDX-License-Identifier: GPL-3.0-or-later
//! "freeGPS " blocks: the positions stored by Novatek and many other dashcams. All of them start
//! with a length and "freeGPS ", but almost every brand has its own format after that.

use super::{
    convert_lat_lon, found_something, join, set_gps_date_time, signed, times, KNOTS_TO_KPH, MPS_TO_KPH,
};
use crate::engine::binary::{
    be16, be32, double_or_undef, float_or_undef, get8u, get_double, get_float, int32s_or_undef, le16, le32, set_order,
    Order,
};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, require, Table};
use crate::engine::tag::TagInfo;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::formats::ligo_gps::process_ligo_gps;
use crate::formats::xmp::decode_base64;
use crate::perl::time::{gmtime, timelocal};
use crate::perl::{num, Captures, PStr, Sv};
use crate::{psprintf, rx};

/// Values of one GPS fix. Everything is optional.
#[derive(Default)]
struct Fix {
    /// Year, month, day, hour, minute and second. The time is without a date if the year isn't
    /// defined.
    time: [Sv; 6],
    lat: Sv,
    /// 'N' or 'S'
    lat_ref: u8,
    lon: Sv,
    /// 'E' or 'W'
    lon_ref: u8,
    speed: Sv,
    track: Sv,
    altitude: Sv,
    acc: Vec<Sv>,
    /// Other tags
    extra: Vec<(PStr, Sv)>,
    /// lat/long are in decimal degrees, and not in DDDMM.MMMM format.
    decimal: bool,
}

/// 32-bit unsigned number, or undef if it is outside the data.
fn long(data: &[u8], pos: usize) -> Sv {
    if pos + 4 > data.len() { Sv::Undef } else { Sv::Int(le32(data, pos)) }
}

/// 6 of these numbers starting at a position.
fn longs(data: &[u8], pos: usize) -> [Sv; 6] {
    [0, 4, 8, 12, 16, 20].map(|i| long(data, pos + i))
}

/// Three readings of an accelerometer: signed 32-bit integers divided by a scale factor.
fn readings(data: &[u8], pos: usize, scale: f64) -> Vec<Sv> {
    let data = data.get(pos..).unwrap_or_default();
    data.as_chunks().0.iter().take(3).map(|d| Sv::Num(f64::from(i32::from_le_bytes(*d)) / scale)).collect()
}

/// The groups of a match.
fn groups<const N: usize>(m: &Captures<'_>, list: [usize; N]) -> [Sv; N] {
    list.map(|i| m.get(i).into())
}

/// Process "freeGPS " data blocks.
///
/// Returns 1 on success (or 0 on unrecognized or "measurement-void" GPS data). The byte order
/// is little-endian afterwards. The data is changed for some of the formats.
///
/// @perl Image::ExifTool::QuickTime::ProcessFreeGPS
pub fn process_free_gps(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    if data.len() < 82 {
        return 0;
    }
    let old_order = set_order(Order::Little);
    et.set("FoundEmbedded", 1);
    let fix = decode(et, dir, &data, table);
    set_order(old_order);
    // (the functions return nothing if they stored all tags already, or if there aren't any)
    let Some(fix) = fix else { return et.doc_num.truthy().into() };
    fix.store(et, dir, table)
}

/// Store the type of the GPS information if the "Debug" option is set.
fn found_type(et: &mut ExifTool, kind: impl Into<Sv>) {
    if et.options.get("Debug").is_some_and(|v| v.truthy()) {
        et.found_tag("GPSType", kind);
    }
}

/// Find out which format it is. The order of the tests is important.
fn decode(et: &mut ExifTool, dir: &mut DirInfo, data: &PStr, table: Table) -> Option<Fix> {
    if data[18..26] == *b"\xaa\xaa\xf2\xe1\xf0\xee\x54\x54" {
        found_type(et, 1);
        return Some(azdome(et, data));
    }
    if let Some(m) = rx!(r"^.{52}(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})"; "s").captures(data) {
        found_type(et, 2);
        return Some(nextbase_512gw(data, &m));
    }
    if let Some(m) = rx!(r"^(.{37}|.{85})\0\0\0A([NS])([EW])\0"; "s").captures(data) {
        return Some(novatek(et, dir, data, &m));
    }
    if let Some(m) = rx!(r"^(.{16}|.{48}|.{80}|.{116})LIGOGPSINFO\0"; "s").captures(data) {
        let pos = m[1].len();
        if data.len() >= pos + 0x84 {
            found_type(et, 5);
            ligo_gps(et, data, pos, table);
            return None;
        }
    }
    if let Some(m) = rx!(r"^.{60}A\0{3}.{4}([NS])\0{3}.{4}([EW])\0{3}"; "s").captures(data) {
        found_type(et, 6);
        return Some(akaso(data, &m));
    }
    if data.len() >= 140 && rx!(r"^.{60}4W`b]S<"; "s").is_match(data) {
        found_type(et, 7);
        return shifted_nmea(data);
    }
    if rx!(r"^.{64}[\x01-\x0c]\0{3}[\x01-\x1f]\0{3}A[NS][EW]\0{5}"; "s").is_match(data) {
        found_type(et, 8);
        return Some(akaso_v1(et, data));
    }
    if rx!(r"^.{12}\xac\0\0\0.{44}(.{72})"; "s").is_match(data) {
        found_type(et, 9);
        // EACHPAI dash cam
        //  0000: 00 00 80 00 66 72 65 65 47 50 53 20 ac 00 00 00 [....freeGPS ....]
        //  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
        //  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
        //  0030: 00 00 00 00 00 00 00 00 00 00 00 00 34 57 60 62 [............4W`b]
        //  0040: 5d 53 3c 41 47 45 45 42 42 3e 40 40 40 3c 51 3c []S<AGEEBB>@@@<Q<]
        //  0050: 44 42 44 40 3e 48 46 43 45 3c 5e 3c 40 48 43 41 [DBD@>HFCE<^<@HCA]
        //  0060: 42 3e 46 42 47 48 3c 67 3c 40 3e 40 42 3c 43 3e [B>FBGH<g<@>@B<C>]
        //  0070: 43 41 3c 40 42 40 46 42 40 3c 3c 3c 51 3a 47 46 [CA<@B@FB@<<<Q:GF]
        //  0080: 00 2a 36 35 00 00 00 00 00 00 00 00 00 00 00 00 [.*65............]
        et.warn_minor("Can't yet decrypt EACHPAI timed GPS", 1);
        // (see https://exiftool.org/forum/index.php?topic=5095.msg61266#msg61266)
        return None;
    }
    if let Some(m) = rx!(r"^.{64}A([NS])([EW])\0"; "s").captures(data) {
        found_type(et, 10);
        return vantrue_s1(data, &m);
    }
    if data.get(0x45..0x48) == Some(b"ATC") {
        found_type(et, 11);
        atc(et, dir, data, table);
        return None;
    }
    if data.len() >= 0x88 {
        if let Some(m) = rx!(r"^.{60}A\0.{10}([NS])\0.{14}([EW])\0"; "s").captures(data) {
            found_type(et, 12);
            return Some(double_precision(data, &m));
        }
    }
    if rx!(r"^.{16}A([NS])([EW])\0"; "s").is_match(data) {
        found_type(et, 13);
        innovv(et, data, table);
        return None;
    }
    if rx!(r"^.{20}[\0-\x18][\0-\x3b]{2}[\0-\x09]A([NS])([EW])"; "s").is_match(data) {
        found_type(et, 14);
        xbht(et, data, table);
        return None;
    }
    if let Some(m) = rx!(r"^.{28}A.{11}([NS]).{15}([EW])"; "s").captures(data) {
        found_type(et, 15);
        return Some(vantrue_n4(data, &m));
    }
    if rx!(r"^.{72}A[NS][EW]\0"; "s").is_match(data) {
        return Some(viofo(et, data));
    }
    if let Some(m) = rx!(r"^.{23}(\d{4})/(\d{2})/(\d{2}) (\d{2}):(\d{2}):(\d{2}) [N|S]"; "s").captures(data) {
        found_type(et, 18);
        return Some(xgody(dir, data, &m, table));
    }
    if rx!(r"^.{30}A.{20}VV").is_match(data) {
        found_type(et, 19);
        // 70mai A810 dashcam (note: no timestamps in the samples I have)
        //  0000: 00 00 40 00 66 72 65 65 47 50 53 20 ed 01 00 00 [..@.freeGPS ....]
        //  0010: 03 00 ed 01 00 00 00 0f 00 00 70 08 00 00 41 66 [..........p...Af]
        //  0020: 13 7d 1e 3c 11 dc 03 5d 01 00 00 01 00 00 00 23 [.}.<...].......#]
        //  0030: 00 00 00 56 56 00 00 00 00 00 00 00 00 00 00 00 [...VV...........]
        //  0040: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
        set_gps_date_time(et, table, &dir.get("SampleTime"), false);
        let signed = |pos: usize| le32(data, pos) as i32 as f64;
        return Some(Fix {
            lat: (signed(31) / 1e5).into(),
            lon: (signed(35) / 1e5).into(),
            speed: signed(43).into(), // (seems to be km/h but not confirmed)
            // offset 475 - int16u=N string[N] - some sort of settings?:
            // eg. "\x15\x00{pA:V,rA:V,sF:0,tF:2}"
            ..Fix::default()
        });
    }
    found_type(et, 20);
    nextbase_512g(et, data, table);
    None
}

impl Fix {
    /// Save the tag values. Returns 0 if they can't be right.
    fn store(self, et: &mut ExifTool, dir: &DirInfo, table: Table) -> i64 {
        let [year, month, day, hour, min, sec] = &self.time;
        let has_date = year.is_defined();
        // quick sanity check
        if has_date && !(1.0..=12.0).contains(&num::use_as_number(month, "$mon", "numeric lt (<)")) {
            return 0;
        }
        found_something(et, table, &dir.get("SampleTime"), &dir.get("SampleDuration"));
        let mut sec = sec.to_pstr();
        if !rx!(r"^\d{2}").is_match(&sec) {
            sec = [b"0", &sec[..]].concat().into(); // pad integer part of seconds to 2 digits
        }
        if has_date {
            let mut year = year.to_int();
            if year < 2000 {
                year += 2000;
            }
            if day.is_undef() {
                num::warn_undef_var("$day", "sprintf"); // (the data ends before it)
            }
            let time = psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%sZ", year, month, day, hour, min, sec);
            et.handle_tag(table, "GPSDateTime", time);
        } else if hour.is_defined() {
            et.handle_tag(table, "GPSTimeStamp", psprintf!("%.2d:%.2d:%sZ", hour, min, sec));
        }
        if self.lat.is_defined() && self.lon.is_defined() {
            let degrees = |val: &Sv, negative: bool| {
                signed(if self.decimal { val.clone() } else { convert_lat_lon(val.clone()) }, negative)
            };
            et.handle_tag(table, "GPSLatitude", degrees(&self.lat, self.lat_ref == b'S'));
            et.handle_tag(table, "GPSLongitude", degrees(&self.lon, self.lon_ref == b'W'));
        }
        for (name, val) in [("GPSAltitude", self.altitude), ("GPSSpeed", self.speed), ("GPSTrack", self.track)] {
            if val.is_defined() {
                et.handle_tag(table, name, val);
            }
        }
        for (name, val) in self.extra {
            et.handle_tag(table, name, val);
        }
        if !self.acc.is_empty() {
            et.handle_tag(table, "Accelerometer", join(&self.acc));
        }
        1
    }
}

/// Type 1: encrypted ASCII-based GPS (DashCam Azdome GS63H, ref 5). This is very similar to the
/// encrypted text format.
///
/// ```text
/// header looks like this in my sample:
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 05 01 00 00 [....freeGPS ....]
///  0010: 01 03 aa aa f2 e1 f0 ee 54 54 98 9a 9b 92 9a 93 [........TT......]
///  0020: 98 9e 98 98 9e 93 98 92 a6 9f 9f 9c 9d ed fa 8a [................]
/// decrypted (from byte 18):
///  0000: 00 00 58 4b 5a 44 fe fe 32 30 31 38 30 39 32 34 [..XKZD..20180924]
///  0010: 32 32 34 39 32 38 0c 35 35 36 37 47 50 20 20 20 [224928.5567GP   ]
///  0020: 00 00 00 00 00 03 4e 34 30 34 36 34 33 35 30 57 [......N40464350W]
///  0030: 30 30 37 30 34 30 33 30 38 30 30 30 30 30 30 30 [0070403080000000]
///  0040: 37 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [7...............]
///  [...]
///  00a0: 00 00 00 00 00 00 00 00 00 00 00 00 00 2b 30 39 [.............+09]
///  00b0: 33 2d 30 30 33 2d 30 30 35 00 00 00 00 00 00 00 [3-003-005.......]
/// header looks like this for EEEkit gps:
///  0000: 00 00 04 00 66 72 65 65 47 50 53 20 f0 03 00 00 [....freeGPS ....]
///  0010: 01 03 aa aa f2 e1 f0 ee 54 54 98 9a 98 9a 9a 9f [........TT......]
///  0020: 9b 93 9b 9c 98 99 99 9f a6 9a 9a 98 9a 9a 9f 9b [................]
///  0030: 93 9b 9c 98 99 99 9c a9 e4 99 9d 9e 9f 98 9e 9b [................]
///  0040: 9c fd 9b 98 98 98 9f 9f 9a 9a 93 81 9a 9b 9d 9f [................]
/// decrypted (from byte 18):
///  0000: 00 00 58 4b 5a 44 fe fe 32 30 32 30 30 35 31 39 [..XKZD..20200519]
///  0010: 31 36 32 33 33 35 0c 30 30 32 30 30 35 31 39 31 [162335.002005191]
///  0020: 36 32 33 33 36 03 4e 33 37 34 35 32 34 31 36 57 [62336.N37452416W]
///  0030: 31 32 32 32 35 35 30 30 39 2b 30 31 37 35 30 31 [122255009+017501]
///  0040: 31 2b 30 31 34 2b 30 30 32 2b 30 32 36 2b 30 31 [1+014+002+026+01]
/// ```
fn azdome(et: &mut ExifTool, data: &PStr) -> Fix {
    let text: Vec<u8> = data.substr(18, 0x101).iter().map(|b| b ^ 0xaa).collect();
    if et.verbose() > 1 {
        et.vprint(1, "[decrypted freeGPS data]");
        et.verbose_dump(&text, DumpOpts::default());
    }
    let mut fix = Fix::default();
    let mut label: Option<PStr> = None;
    // (extract longitude as 9 digits, not 8, ref PH)
    let re = rx!(r"^.{8}(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2}).(.{15})([NS])(\d{8})([EW])(\d{9})(\d{8})?"; "s");
    if let Some(m) = re.captures(&text) {
        fix.time = groups(&m, [1, 2, 3, 4, 5, 6]);
        label = Some(m.pstr(7));
        (fix.lat_ref, fix.lon_ref) = (m[8][0], m[10][0]);
        [fix.lat, fix.lon] = groups(&m, [9, 11]).map(|v| (v.to_num() / 1e4).into());
        // (remove leading 0's of the speed)
        if let Some(speed) = m.get(12) {
            fix.speed = Sv::from(speed).numify(); // (Azdome)
        } else if let Some(m) = rx!(r"^.{57}([-+]\d{4})(\d{3})"; "s").captures(&text) {
            // (EEEkit)
            // $alt = $1 + 0;  (doesn't look right for my sample, but the Ambarella A12 text has this)
            fix.speed = Sv::from(m.pstr(2)).numify();
        }
    }
    // extract accelerometer data (ref PH)
    let hundredths = |m: &Captures<'_>, first: usize| {
        groups(m, [first, first + 1, first + 2]).map(|v| Sv::Num(v.to_num() / 100.0)).to_vec()
    };
    if let Some(m) = rx!(r"^.{65}(([-+]\d{3})([-+]\d{3})([-+]\d{3})([-+]\d{3})*)"; "s").captures(&text) {
        fix.acc = hundredths(&m, 2);
        let list = m[1].chunks(4).collect::<Vec<_>>().join(&b' ');
        fix.extra.push(("AccelerometerData".into(), list.into()));
    } else if let Some(m) = rx!(r"^.{173}([-+]\d{3})([-+]\d{3})([-+]\d{3})"; "s").captures(&text) {
        // (Azdome)
        // (Adzome may contain acc and date/time/label even if GPS doesn't exist)
        fix.acc = hundredths(&m, 1);
        let re = rx!(r"^.{8}(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2}).(.{15})"; "s");
        if let Some(m) = re.captures(&text).filter(|_| fix.time[0].is_undef()) {
            fix.time = groups(&m, [1, 2, 3, 4, 5, 6]);
            label = Some(m.pstr(7));
        }
    }
    if let Some(label) = label {
        // truncate at null and remove trailing spaces
        let label = label.before_null();
        let label = rx!(r"\s+$").replace(&label, |_| PStr::EMPTY).unwrap_or(label);
        if !label.is_empty() {
            fix.extra.push(("UserLabel".into(), label.into()));
        }
    }
    fix
}

/// Type 2: NMEA-format GPS data (Nextbase 512GW dashcam, ref PH)
///
/// ```text
/// header looks like this in my sample:
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 40 01 00 00 [....freeGPS @...]
///  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0030: 00 00 00 00 32 30 31 38 30 39 31 39 31 30 30 39 [....201809191009]
///  0040: 35 39 00 00 1c 01 00 00 06 00 00 00 ef ff ff ff [59..............]
///  0050: 20 24 47 50 52 4d 43 2c 30 38 30 39 35 31 2e 30 [ $GPRMC,080951.0]
///  0060: 30 30 2c 41 2c 35 32 30 37 2e 39 30 39 37 2c 4e [00,A,5207.9097,N]
///  0070: 2c 30 30 35 30 35 2e 35 31 37 35 2c 45 2c 35 35 [,00505.5175,E,55]
///  0080: 2e 31 31 2c 31 32 35 2e 35 38 2c 31 39 30 39 31 [.11,125.58,19091]
///  0090: 38 2c 2c 2c 41 2a 35 39 0d 0a 00 00 00 00 00 00 [8,,,A*59........]
/// ```
fn nextbase_512gw(data: &PStr, date: &Captures<'_>) -> Fix {
    let mut fix = Fix::default();
    let t = |i: usize| date.text(i);
    let date = format!("{}:{}:{} {}:{}:{}", t(1), t(2), t(3), t(4), t(5), t(6));
    let rmc = rx!(r"\$[A-Z]{2}RMC,(\d{2})(\d{2})(\d+(\.\d*)?),A?,(\d+\.\d+),([NS]),(\d+\.\d+),([EW]),(\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)"; "s");
    if let Some(m) = rmc.captures(data) {
        fix.set_nmea(&m);
    }
    let gga = rx!(r"\$[A-Z]{2}GGA,(\d{2})(\d{2})(\d+(\.\d*)?),(\d+\.\d+),([NS]),(\d+\.\d+),([EW]),[1-6]?,(\d+)?,(\.\d+|\d+\.?\d*)?,(-?\d+\.?\d*)?,M?"; "s");
    if let Some(m) = gga.captures(data) {
        if fix.time[0].is_undef() {
            let [hour, min, sec] = groups(&m, [1, 2, 3]);
            fix.time = [Sv::Undef, Sv::Undef, Sv::Undef, hour, min, sec];
            [fix.lat, fix.lon] = groups(&m, [5, 7]);
            (fix.lat_ref, fix.lon_ref) = (m[6][0], m[8][0]);
        }
        fix.altitude = m.get(11).into();
        // (there is a warning for values that don't exist)
        fix.extra = vec![("GPSDOP".into(), m.get(10).into()), ("GPSSatellites".into(), m.get(9).into())];
    }
    fix.extra.push(("CameraDateTime".into(), date.into()));
    if fix.lat.is_defined() {
        // extract accelerometer readings if GPS was valid
        // and change to signed integer and divide by 256
        fix.acc = readings(data, 68, 256.0);
    }
    fix
}

impl Fix {
    /// Set the values from the groups of an RMC sentence: hour, minute, second, (fraction),
    /// latitude, N/S, longitude, E/W, speed, track, day, month and year.
    fn set_nmea(&mut self, m: &Captures<'_>) {
        self.time = groups(m, [13, 12, 11, 1, 2, 3]);
        let year = self.time[0].to_num();
        self.time[0] = (year + if year >= 70.0 { 1900.0 } else { 2000.0 }).into();
        [self.lat, self.lon] = groups(m, [5, 7]);
        (self.lat_ref, self.lon_ref) = (m[6][0], m[8][0]);
        if !m[9].is_empty() {
            self.speed = times(m.pstr(9), KNOTS_TO_KPH).into();
        }
        if !m[10].is_empty() {
            self.track = m.pstr(10).into();
        }
    }
}

/// Types 3 and 4: binary (similar to Novatek GPS format), or with coordinates as strings.
fn novatek(et: &mut ExifTool, dir: &mut DirInfo, data: &PStr, m: &Captures<'_>) -> Fix {
    let mut data = data.clone();
    if m[1].len() == 85 {
        // Kenwood DRV-A510W (header is 48 bytes longer)
        // 0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
        // 0010: 4d 4e 3a 44 52 56 2d 41 35 31 30 57 40 56 31 2e [MN:DRV-A510W@V1.]
        // 0020: 37 5f 42 44 5a 49 43 5a 5f 43 00 00 00 00 00 00 [7_BDZICZ_C......]
        // 0030: 00 00 00 00 00 00 00 00 3a 3a 73 74 61 72 74 40 [........::start@]
        // 0040: 0c 00 00 00 10 00 00 00 16 00 00 00 ea 07 00 00 [................]
        // 0050: 02 00 00 00 1c 00 00 00 41 4e 57 00 55 e7 a5 45 [........ANW.U..E]
        // 0060: d7 84 52 43 52 b8 d8 41 48 21 9a 43 f9 ff ff ff [..RCR..AH!.C....]
        // 0070: ff ff ff ff 01 00 00 00 00 00 00 00 00 00 00 00 [................]
        data = data.slice(48..);
        dir.data_pt = Some(data.clone());
    }
    let [hour, min, sec, year, month, day] = longs(&data, 16);
    let mut fix = Fix {
        time: [year, month, day, hour, min, sec],
        lat_ref: m[2][0],
        lon_ref: m[3][0],
        ..Fix::default()
    };
    // test for base64-encoded and encrypted lucky gps strings
    let (mut lat, mut lon) = (PStr::EMPTY, PStr::EMPTY);
    let mut encoded = false;
    let mut text = false;
    if data.len() >= 0x78 {
        lat = data.substr(0x2c, 20);
        lon = data.substr(0x40, 20);
        let both = |re: &crate::perl::Regex| re.is_match(&lat) && re.is_match(&lon);
        encoded = both(rx!(r"^[A-Za-z0-9+\/]{8,20}={0,2}\0*$"));
        text = both(rx!(r"^\d{1,5}\.\d+\0*$"));
    }
    if !encoded && !text {
        found_type(et, 3);
        viofo_a119v3(et, &data, &mut fix);
        return fix;
    }

    found_type(et, 4);
    // decode freeGPS from E-ACE B44 dashcam
    // 0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
    // 0010: 08 00 00 00 22 00 00 00 01 00 00 00 18 00 00 00 [...."...........]
    // 0020: 08 00 00 00 10 00 00 00 41 4e 45 00 67 4e 69 69 [........ANE.gNii]
    // 0030: 5a 38 4a 54 74 48 63 61 36 74 77 3d 00 00 00 00 [Z8JTtHca6tw=....]
    // 0040: 68 74 75 69 5a 4d 4a 53 73 58 55 58 37 4e 6f 3d [htuiZMJSsXUX7No=]
    // 0050: 00 00 00 00 64 3b ac 41 e1 3a 1d 43 2b 01 00 00 [....d;.A.:.C+...]
    // 0060: fd ff ff ff 43 00 00 00 32 4a 37 31 50 70 55 48 [....C...2J71PpUH]
    // 0070: 37 69 68 66 00 00 00 00 00 00 00 00 00 00 00 00 [7ihf............]
    // (16-byte string at 0x68 is base64 encoded and encrypted 'luckychip' string)
    fix.speed = (get_float(&data, 0x54) * KNOTS_TO_KPH).into();
    fix.track = get_float(&data, 0x58).into();
    fix.acc = readings(&data, 92, 1.0);
    // (accelerometer scaling is roughly 1G=250-300, but it varies depending on the axis,
    //  so leave the values as raw.  The axes are positive acceleration up,left,forward)
    if !encoded {
        let trim = |s: PStr| rx!(r"\0+$").replace(&s, |_| PStr::EMPTY).unwrap_or(s);
        (fix.lat, fix.lon) = (trim(lat).into(), trim(lon).into());
        return fix;
    }
    // decode base64 strings
    require("Image::ExifTool::XMP");
    let (lat, lon) = (decode_base64(&lat), decode_base64(&lon));
    // try various keys to decrypt lat/lon
    let other_keys = (b'a'..=b's').map(|c| format!("customer {0}{0} gps", char::from(c)));
    for key in std::iter::once("luckychip gps".to_owned()).chain(other_keys) {
        (fix.lat, fix.lon) = (Sv::Undef, Sv::Undef);
        let text = decrypt_lucky(&lat, key.as_bytes());
        if !rx!(r"^\d{1,4}\.\d+$").is_match(&text) {
            continue;
        }
        fix.lat = text.into();
        let text = decrypt_lucky(&lon, key.as_bytes());
        if rx!(r"^\d{1,5}\.\d+$").is_match(&text) {
            fix.lon = text.into();
            return fix;
        }
    }
    et.warn("Unknown encryption for latitude/longitude");
    fix
}

/// Type 3: ViofoA119v3 dashcam (similar to Novatek GPS format)
///
/// ```text
/// 0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
/// 0010: 05 00 00 00 2f 00 00 00 03 00 00 00 13 00 00 00 [..../...........]
/// 0020: 09 00 00 00 1b 00 00 00 41 4e 57 00 25 d1 99 45 [........ANW.%..E]
/// 0030: f1 47 40 46 66 66 d2 41 85 eb 83 41 00 00 00 00 [.G@Fff.A...A....]
/// ```
fn viofo_a119v3(et: &mut ExifTool, data: &PStr, fix: &mut Fix) {
    let [year, month, day, hour, min, sec] = fix.time.each_ref().map(Sv::to_int);
    if year >= 2000 {
        // Kenwood dashcam sometimes stores absolute year and local time
        // (but sometimes year since 2000 and UTC time in same video!)
        // (ExifTool stops with an error if the time isn't valid)
        if let Ok(time) = timelocal([sec, min, hour, day, month - 1, year]) {
            let t = gmtime(time.to_int());
            fix.time = [t.year + 1900, t.mon + 1, t.mday, t.hour, t.min, t.sec].map(Sv::Int);
        }
        et.warn_minor("Converting GPSDateTime to UTC based on local time zone", 1);
    }
    fix.lat = float_or_undef(data, 0x2c);
    fix.lon = float_or_undef(data, 0x30);
    fix.speed = times(float_or_undef(data, 0x34), KNOTS_TO_KPH).into();
    fix.track = float_or_undef(data, 0x38);
    // (may be all zeros or int16u counting from 1 to 6 if not valid)
    let acc = data.substr(60, 12);
    if acc != b"\0\0\0\0\0\0\0\0\0\0\0\0" && acc != b"\x01\0\x02\0\x03\0\x04\0\x05\0\x06\0" {
        fix.acc = readings(&acc, 0, 256.0);
    }
}

/// Decrypt Lucky data (this is RC4).
///
/// @perl Image::ExifTool::QuickTime::DecryptLucky
fn decrypt_lucky(data: &[u8], key: &[u8]) -> PStr {
    let mut enc: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for (i, k) in (0..256).zip(key.iter().cycle()) {
        j = j.wrapping_add(enc[i]).wrapping_add(*k);
        enc.swap(i, j.into());
    }
    let (mut j, mut k) = (0u8, 0u8);
    let decrypt = |b: &u8| {
        j = j.wrapping_add(1);
        k = k.wrapping_add(enc[usize::from(j)]);
        enc.swap(j.into(), k.into());
        b ^ enc[usize::from(enc[usize::from(j)].wrapping_add(enc[usize::from(k)]))]
    };
    data.iter().map(decrypt).collect::<Vec<u8>>().into()
}

/// Type 5: LIGOGPSINFO
///
/// ```text
/// iiway s1 dual dash cam - offset 16, encrypted and fuzzed with scale 1
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
///  0010: 4c 49 47 4f 47 50 53 49 4e 46 4f 00 00 00 00 05 [LIGOGPSINFO.....]
///  0020: 0a 00 00 00 23 23 23 23 6a 00 00 00 c0 20 20 20 [....####j....   ]
///  0030: 20 f0 12 10 12 22 e1 0e 10 12 2f 90 10 13 02 f2 [ ...."..../.....]
/// XGODY 12" 4K Dashcam - offset 16, encrypted and fuzzed with scale 1
///  0000: 00 00 00 a8 66 72 65 65 47 50 53 20 98 00 00 00 [....freeGPS ....]
///  0010: 4c 49 47 4f 47 50 53 49 4e 46 4f 00 00 00 00 05 [LIGOGPSINFO.....]
///  0020: cd 61 00 00 23 23 23 23 6d 00 00 00 c1 ec 41 20 [.a..####m.....A ]
///  0030: 20 f0 12 10 12 24 e5 0e 10 11 2f 92 10 12 00 f6 [ ....$..../.....]
/// ABASK A8 4K Dashcam - offset 16, encrypted and fuzzed with scale 3
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
///  0010: 4c 49 47 4f 47 50 53 49 4e 46 4f 00 00 00 00 05 [LIGOGPSINFO.....]
///  0020: 00 00 00 00 23 23 23 23 69 00 00 00 c0 20 20 20 [....####i....   ]
///  0030: 20 f0 12 10 12 23 e5 0e 10 12 2f 99 10 11 02 f2 [ ....#..../.....]
/// Unknown dashcam (forum16060) - offset 16, enciphered and fuzzed with scale 1
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 98 00 00 00 [..@.freeGPS ....]
///  0010: 4c 49 47 4f 47 50 53 49 4e 46 4f 00 00 00 00 0d [LIGOGPSINFO.....]
///  0020: 0a 00 00 00 23 23 23 23 3b 00 a0 34 46 44 46 31 [....####;..4FDF1]
///  0030: 2f 44 39 2f 45 38 20 44 3d 4c 47 4a 4c 39 38 20 [/D9/E8 D=LGJL98 ]
/// Rexing dashcam V1GW-4K - offset 48, encrypted and fuzzed with scale 1
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
///  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0030: 4c 49 47 4f 47 50 53 49 4e 46 4f 00 00 00 00 05 [LIGOGPSINFO.....]
///  0040: 01 00 00 00 23 23 23 23 73 00 00 00 c0 20 20 20 [....####s....   ]
///  0050: 20 f0 12 10 12 23 e5 0e 10 12 2f 95 10 12 01 f3 [ ....#..../.....]
/// Kingslim D4 dashcam - offset 80, encrypted and fuzzed with scale 1
///  0000: 0a 00 00 00 0b 00 00 00 07 00 00 00 e5 07 00 00 [................]
///  0010: 06 00 00 00 03 00 00 00 41 4e 57 31 91 52 83 45 [........ANW1.R.E]
///  0020: 15 70 fe c5 29 5c c3 41 ae c7 af 42 00 00 d1 be [.p..)\.A...B....]
///  0030: 00 00 80 3b 00 00 2c 3e 00 00 00 00 00 00 00 00 [...;..,>........]
///  0040: 00 00 00 00 00 00 00 00 00 00 00 00 26 26 26 26 [............&&&&]
///  0050: 4c 49 47 4f 47 50 53 49 4e 46 4f 00 00 00 00 05 [LIGOGPSINFO.....]
///  0060: 01 00 00 00 23 23 23 23 75 00 00 00 c0 22 20 20 [....####u...."  ]
///  0070: 20 f0 12 10 12 21 e5 0e 10 12 2f 90 10 13 01 f2 [ ....!..../.....]
/// ```
///
/// When offset is 0x50 (Kingslim), the GPS also exists in the format of the first bytes: hour,
/// minute, second, year, month and day, "A", latitude and longitude ref, then speed (knots) at
/// 0x24, track at 0x28 and 3 accelerometer readings from 0x2c. But it isn't known how to decode
/// the latitude and longitude at 0x1c and 0x20.
fn ligo_gps(et: &mut ExifTool, data: &PStr, pos: usize, table: Table) {
    // (this is weak, but the only difference I could find between these 2 headers)
    // (NOTE: ../testpics/gps_video/forum16229.mp4 uses this word for a counter!)
    if pos == 16 && rx!(r"^.{12}\xf0\x03\0\0.{16}\0{4}"; "s").is_match(data) {
        et.set("LigoGPSScale", 3);
    }
    let mut dir = DirInfo {
        data_pt: Some(data.clone()),
        dir_start: Some(pos as i64),
        dir_name: Some(format!("LigoGPS_{pos}").into()),
        ..DirInfo::default()
    };
    process_ligo_gps(et, &mut dir, table, false);
}

/// Type 6: Akaso dashcam
///
/// ```text
/// 0000: 00 00 80 00 66 72 65 65 47 50 53 20 60 00 00 00 [....freeGPS `...]
/// 0010: 78 2e 78 78 00 00 00 00 00 00 00 00 00 00 00 00 [x.xx............]
/// 0020: 30 30 30 30 30 00 00 00 00 00 00 00 00 00 00 00 [00000...........]
/// 0030: 12 00 00 00 2f 00 00 00 19 00 00 00 41 00 00 00 [..../.......A...]
/// 0040: 13 b3 ca 44 4e 00 00 00 29 92 fb 45 45 00 00 00 [...DN...)..EE...]
/// 0050: d9 ee b4 41 ec d1 d3 42 e4 07 00 00 01 00 00 00 [...A...B........]
/// 0060: 0c 00 00 00 01 00 00 00 05 00 00 00 00 00 00 00 [................]
/// (unknown dashcam, "Anticlock 2 2020_1125_1455_007.MOV"):
/// 0000: 00 00 80 00 66 72 65 65 47 50 53 20 68 00 00 00 [....freeGPS h...]
/// 0010: 32 30 31 33 30 33 32 35 41 00 00 00 00 00 00 00 [20130325A.......]
/// 0020: 41 70 72 20 20 36 20 32 30 31 36 2c 20 31 36 3a [Apr  6 2016, 16:]
/// 0030: 0e 00 00 00 38 00 00 00 22 00 00 00 41 00 00 00 [....8..."...A...]
/// 0040: 8a 63 24 45 53 00 00 00 9f e6 42 45 45 00 00 00 [.c$ES.....BEE...]
/// 0050: 59 c0 04 3f 52 b8 42 41 14 00 00 00 0b 00 00 00 [Y..?R.BA........]
/// 0060: 19 00 00 00 06 00 00 00 05 00 00 00 f6 ff ff ff [................]
/// 0070: 03 00 00 00 04 00 00 00 00 00 00 00 00 00 00 00 [................]
/// ```
fn akaso(data: &PStr, m: &Captures<'_>) -> Fix {
    let [year, month, day, ..] = longs(data, 0x58);
    let mut fix = Fix {
        time: [year, month, day, long(data, 0x30), long(data, 0x34), long(data, 0x38)],
        lat_ref: m[1][0],
        lon_ref: m[2][0],
        lat: float_or_undef(data, 0x40),
        lon: float_or_undef(data, 0x48),
        speed: float_or_undef(data, 0x50),
        track: float_or_undef(data, 0x54),
        ..Fix::default()
    };
    if &data[16..20] == b"x.xx" {
        let track = fix.track.to_num() + 180.0; // (why is this off by 180?)
        fix.track = if track >= 360.0 { track - 360.0 } else { track }.into();
    } else {
        fix.acc = readings(data, 0x64, 1000.0); // (NC)
    }
    fix
}

/// Type 7: enciphered NMEA
///
/// ```text
/// 0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 01 00 00 [..@.freeGPS ....]
/// 0010: 5a 58 53 42 4e 58 59 53 00 00 00 00 00 00 00 00 [ZXSBNXYS........]
/// 0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
/// 0030: 00 00 00 00 00 00 00 00 00 00 00 00 34 57 60 62 [............4W`b]
/// 0040: 5d 53 3c 41 44 45 41 41 42 3e 40 40 3c 51 3c 45 []S<ADEAAB>@@<Q<E]
/// 0050: 41 40 43 3e 41 47 49 48 44 3c 5e 3c 40 41 46 43 [A@C>AGIHD<^<@AFC]
/// 0060: 42 3e 49 49 40 42 45 3c 55 3c 45 47 3e 45 43 41 [B>II@BE<U<EG>ECA]
/// ```
fn shifted_nmea(data: &PStr) -> Option<Fix> {
    // decipher $GPRMC by subtracting 16 from each character value
    let text: Vec<u8> = data.substr(60, 80).iter().map(|b| b.saturating_sub(16)).collect();
    let re = rx!(r"[A-Z]{2}RMC,(\d{2})(\d{2})(\d+(\.\d*)?),A?,(\d*?\d{1,2}\.\d+),([NS]),(\d*?\d{1,2}\.\d+),([EW]),(\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)");
    let mut fix = Fix::default();
    fix.set_nmea(&re.captures(&text)?);
    Some(fix)
}

/// Type 8: coordinates with an unknown encryption
///
/// ```text
/// Akaso V1 dascham
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 78 00 00 00 [....freeGPS x...]
///  0010: 59 6e 64 41 6b 61 73 6f 43 61 72 00 00 00 00 00 [YndAkasoCar.....]
///  0020: 30 30 30 30 30 00 00 00 00 00 00 00 00 00 00 00 [00000...........]
///  0030: 0e 00 00 00 27 00 00 00 2c 00 00 00 e3 07 00 00 [....'...,.......]
///  0040: 05 00 00 00 1d 00 00 00 41 4e 45 00 00 00 00 00 [........ANE.....]
///  0050: f1 4e 3e 3d 90 df ca 40 e3 50 bf 0b 0b 31 a0 40 [.N>=...@.P...1.@]
///  0060: 4b dc c8 41 9a 79 a7 43 34 58 43 31 4f 37 31 35 [K..A.y.C4XC1O715]
///  0070: 35 31 32 36 36 35 37 35 59 4e 44 53 0d e7 cc f9 [51266575YNDS....]
///  0080: 00 00 00 00 05 00 00 00 00 00 00 00 00 00 00 00 [................]
/// Redtiger F7N dashcam
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 01 00 00 [..@.freeGPS ....]
///  0010: 0a 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0020: 01 00 00 00 b0 56 50 01 7b 18 68 45 17 02 3f 46 [.....VP.{.hE..?F]
///  0030: 13 00 00 00 01 00 00 00 06 00 00 00 15 00 00 00 [................]
///  0040: 0c 00 00 00 1c 00 00 00 41 4e 57 00 00 00 00 00 [........ANW.....]
///  0050: 80 d4 26 4e 36 11 b5 40 74 b5 15 7b cd 7b f3 40 [..&N6..@t..{.{.@]
///  0060: 0a d7 a3 3d cd 4c 4e 43 38 34 37 41 45 48 31 36 [...=.LNC847AEH16]
///  0070: 33 36 30 38 32 34 35 37 59 53 4b 4a 01 00 00 00 [36082457YSKJ....]
///  0080: ec ff ff ff 00 00 00 00 0e 00 00 00 01 00 00 00 [................]
///  0090: 0a 00 00 00 e5 07 00 00 0c 00 00 00 1c 00 00 00 [................]
/// ```
fn akaso_v1(et: &mut ExifTool, data: &PStr) -> Fix {
    et.warn("GPSLatitude/Longitude encryption is not yet known, so these will be wrong");
    // (see https://exiftool.org/forum/index.php?topic=11320.0)
    let [hour, min, sec, year, month, day] = longs(data, 0x30);
    let speed = float_or_undef(data, 0x60);
    let track = num::numify_warn(&float_or_undef(data, 0x64), "addition (+)").to_num();
    Fix {
        time: [year, month, day, hour, min, sec],
        lat_ref: get8u(data, 73) as u8,
        lon_ref: get8u(data, 74) as u8,
        lat: double_or_undef(data, 0x50), // latitude is here, but encrypted somehow
        lon: double_or_undef(data, 0x58), // longitude is here, but encrypted somehow
        speed,
        track: (track + 180.0).into(), // (why is this off by 180?)
        decimal: true,                 // don't convert until we know what the format is
        // (the serial number is at 0x68, 20 bytes (confirmed))
        ..Fix::default()
    }
}

/// Type 10: Vantrue S1 dashcam
///
/// ```text
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 78 00 00 00 [....freeGPS x...]
///  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0030: 68 6f 72 73 6f 6e 74 65 63 68 00 00 00 00 00 00 [horsontech......]
///  0040: 41 4e 45 00 15 00 00 00 07 00 00 00 02 00 00 00 [ANE.............]
///  0050: 03 00 00 00 35 00 00 00 05 00 00 00 4f 74 4c 44 [....5.......OtLD]
///  0060: e2 77 a0 45 89 c1 98 42 71 bd ac 42 02 ab 0d 43 [.w.E...Bq..B...C]
///  0070: 05 00 00 00 7f 00 00 00 07 01 00 00 00 00 00 00 [................]
/// ```
fn vantrue_s1(data: &PStr, m: &Captures<'_>) -> Option<Fix> {
    let time = longs(data, 68);
    if !(1..=12).contains(&time[1].to_int()) || !(1..=31).contains(&time[2].to_int()) {
        return None;
    }
    Some(Fix {
        time,
        lat_ref: m[1][0],
        lon_ref: m[2][0],
        lat: float_or_undef(data, 0x60),
        lon: float_or_undef(data, 0x5c),
        speed: times(float_or_undef(data, 0x64), KNOTS_TO_KPH).into(),
        track: float_or_undef(data, 0x68),
        altitude: float_or_undef(data, 0x6c),
        acc: readings(data, 112, 1000.0), // (not sure about acc scaling)
        ..Fix::default()
    })
}

/// What we know about the ring buffer with ATC records (`$$et{FreeGPS2}`).
#[derive(Default)]
struct AtcState {
    /// Date and time of the most recent record: year, month, day, hour, minute, second.
    then: [i64; 6],
    /// Its position.
    recent_pos: Option<usize>,
}

/// Type 11: encrypted ATC records
///
/// ```text
/// header looks like this: (sample 1)
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 38 06 00 00 [....freeGPS 8...]
///  0010: 49 51 53 32 30 31 33 30 33 30 36 42 00 00 00 00 [IQS20130306B....]
///  0020: 4d 61 79 20 31 35 20 32 30 31 35 2c 20 31 39 3a [May 15 2015, 19:]
/// (sample 2)
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 4c 06 00 00 [....freeGPS L...]
///  0010: 32 30 31 33 30 33 31 38 2e 30 31 00 00 00 00 00 [20130318.01.....]
///  0020: 4d 61 72 20 31 38 20 32 30 31 33 2c 20 31 34 3a [Mar 18 2013, 14:]
/// ```
///
/// Loop through records in the ATC-type GPS block until we find the most recent.
/// If we have already found one, then we only need to check the first record
/// (in case the buffer wrapped around), and the record after the position of
/// the last record we found, because the others will be old.  Odd, but this
/// is the way it is done...  I have only seen one new 52-byte record in the
/// entire 32 kB block, but the entire device ring buffer (containing 30
/// entries in my samples) is stored every time.  The code below allows for
/// the possibility of missing blocks and multiple new records in a single
/// block, but I have never seen this.  Note that there may be some earlier
/// GPS records at the end of the first block that we will miss decoding, but
/// these should (I believe) be before the start of the video
fn atc(et: &mut ExifTool, dir: &DirInfo, data: &PStr, table: Table) {
    const REC_LEN: usize = 52;
    /// maximums for validating the date and time
    const DATE_MAX: [i64; 6] = [2200, 12, 31, 24, 59, 59];
    let mut last_pos = None;
    let mut next = 0x30;
    while next + REC_LEN < data.len() {
        let pos = next;
        next += REC_LEN;
        let encrypted = data.slice(pos..pos + REC_LEN); // isolate a single record
        let rec = decrypt_atc(&encrypted);
        // validate date/time
        let byte = |i: usize| i64::from(rec[i]);
        let hour = (byte(0x0d) + 1) & 0xff; // increment hour
        let now = [le16(&rec, 0x2c), byte(0x2e), byte(0x2f), hour, byte(0x0e), byte(0x0f)];
        if now.iter().zip(DATE_MAX).any(|(val, max)| *val > max) {
            et.warn("Invalid GPS date/time");
            continue; // ignore this record
        }
        // look for next ATC record in temporal sequence
        let then = et.state::<AtcState>().then;
        if now < then {
            if last_pos.is_some() {
                break;
            }
        } else if now > then {
            // we found a more recent record -- extract it and remember its location
            if et.verbose() != 0 {
                et.vprint(2, "  + [encrypted GPS record]\n");
                et.verbose_dump(&encrypted, DumpOpts { data_pos: dir.pos() + pos as i64, ..DumpOpts::default() });
                et.vprint(2, "  + [decrypted GPS record]\n");
                et.verbose_dump(&rec, DumpOpts::default());
            }
            // don't skip to location of previous recent record in ring buffer
            // since we found a more recent record here
            *et.state::<AtcState>() = AtcState { then: now, recent_pos: None };
            et.next_doc();
            store_atc(et, &rec, now, table);
            last_pos = Some(pos);
        }
        // skip older records
        if let Some(recent) = et.state::<AtcState>().recent_pos.filter(|recent| pos < *recent) {
            next = recent + REC_LEN;
        }
    }
    // save position of most recent record (needed when parsing the next freeGPS block)
    et.state::<AtcState>().recent_pos = last_pos;
}

/// Decrypt an ATC record:
///
/// | Offset | Size | Contents (ref PH) |
/// |---|---|---|
/// | 0x00 | 4 bytes | byte 0=1, 1=counts to 255, 2=record index, 3=0 (ref 3) |
/// | 0x04 | 4 bytes | int32u: bits 0-4=day, 5-8=mon, 9-19=year (ref 3) |
/// | 0x08 | 4 bytes | int32u: bits 0-5=sec, 6-11=min, 12-16=hour (ref 3) |
/// | 0x0c | 1 byte | seen values of 0,1,2 - GPS status maybe? |
/// | 0x0d | 1 byte | hour minus 1 |
/// | 0x0e | 1 byte | minute |
/// | 0x0f | 1 byte | second |
/// | 0x10 | 4 bytes | int32s latitude * 1e7 |
/// | 0x14 | 1 byte | always 0 (used for decryption) |
/// | 0x15 | 3 bytes | always "ATC" |
/// | 0x18 | 4 bytes | int32s longitude * 1e7 |
/// | 0x1c | 1 byte | always 0 (used for decryption) |
/// | 0x1d | 3 bytes | always "001" |
/// | 0x20 | 4 bytes | int32s speed * 100 (m/s) |
/// | 0x24 | 2 bytes | int16u heading * 100 (-180 to 180 deg) |
/// | 0x26 | 2 bytes | always zero |
/// | 0x28 | 4 bytes | int32s altitude * 1000 (ref 3) |
/// | 0x2c | 2 bytes | int16u year |
/// | 0x2e | 1 byte | month |
/// | 0x2f | 1 byte | day |
/// | 0x30 | 1 byte | unknown |
/// | 0x31 | 1 byte | always zero |
/// | 0x32 | 2 bytes | checksum ? |
fn decrypt_atc(data: &[u8]) -> Vec<u8> {
    let (key1, key2) = (data[0x14], data[0x1c]);
    let key = |i: usize| match i {
        0..=0x14 | 0x18..=0x1b => key1,
        0x1c | 0x20..=0x32 => key2,
        _ => 0,
    };
    data.iter().enumerate().map(|(i, b)| b ^ key(i)).collect()
}

/// Store the tags of an ATC record.
fn store_atc(et: &mut ExifTool, rec: &[u8], time: [i64; 6], table: Table) {
    let signed = |pos: usize| le32(rec, pos) as i32 as f64;
    let mut track = le16(rec, 0x24) as i16 as f64 / 100.0;
    if track < 0.0 {
        track += 360.0;
    }
    let [year, month, day, hour, min, sec] = time;
    let time = format!("{year:04}:{month:02}:{day:02} {hour:02}:{min:02}:{sec:02}Z");
    et.handle_tag(table, "GPSDateTime", time);
    et.handle_tag(table, "GPSLatitude", signed(0x10) / 1e7);
    et.handle_tag(table, "GPSLongitude", signed(0x18) / 1e7);
    et.handle_tag(table, "GPSSpeed", signed(0x20) / 100.0 * MPS_TO_KPH);
    et.handle_tag(table, "GPSTrack", track);
    et.handle_tag(table, "GPSAltitude", signed(0x28) / 1000.0);
}

/// Type 12: double-precision coordinates
///
/// ```text
/// header looks like this in my sample:
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 08 01 00 00 [....freeGPS ....]
///  0010: 32 30 31 33 30 38 31 35 2e 30 31 00 00 00 00 00 [20130815.01.....]
///  0020: 4a 75 6e 20 31 30 20 32 30 31 37 2c 20 31 34 3a [Jun 10 2017, 14:]
/// Type 2 (ref PH):
/// 0x30 - int32u hour
/// 0x34 - int32u minute
/// 0x38 - int32u second
/// 0x3c - int32u GPS status ('A' or 'V')
/// 0x40 - double latitude  (DDMM.MMMMMM)
/// 0x48 - int32u latitude ref  ('N' or 'S')
/// 0x50 - double longitude (DDMM.MMMMMM)
/// 0x58 - int32u longitude ref ('E' or 'W')
/// 0x60 - double speed (knots)
/// 0x68 - double heading (deg)
/// 0x70 - int32u year - 2000
/// 0x74 - int32u month
/// 0x78 - int32u day
/// 0x7c - int32s[3] accelerometer * 1000
/// ```
fn double_precision(data: &PStr, m: &Captures<'_>) -> Fix {
    let v = |pos: usize| long(data, pos);
    Fix {
        time: [v(0x70), v(0x74), v(0x78), v(0x30), v(0x34), v(0x38)],
        lat_ref: m[1][0],
        lon_ref: m[2][0],
        lat: get_double(data, 0x40).into(),
        lon: get_double(data, 0x50).into(),
        speed: (get_double(data, 0x60) * KNOTS_TO_KPH).into(),
        track: get_double(data, 0x68).into(),
        acc: readings(data, 0x7c, 1000.0),
        ..Fix::default()
    }
}

/// Type 13: INNOVV MP4 video (same format as INNOVV TS)
///
/// ```text
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
///  0010: 41 4e 45 00 e4 56 96 45 86 b1 ca 44 5c 8f e2 40 [ANE..V.E...D\..@]
///  0020: 33 33 58 43 c3 00 00 00 30 00 00 00 a0 fe ff ff [33XC....0.......]
///  0030: 41 4e 45 00 e3 56 96 45 82 b1 ca 44 5c 8f fa 40 [ANE..V.E...D\..@]
///  0040: c3 75 56 43 8c ff ff ff 8c 00 00 00 c3 fd ff ff [.uVC............]
/// ```
fn innovv(et: &mut ExifTool, data: &PStr, table: Table) {
    for m in rx!(r"(A[NS][EW]\0.{28})"; "s").captures_iter(data) {
        let rec = &m[1];
        // (abs just to be safe)
        let degrees = |pos: usize| convert_lat_lon(get_float(rec, pos).abs());
        et.next_doc();
        et.handle_tag(table, "GPSLatitude", signed(degrees(4), rec[1] == b'S'));
        et.handle_tag(table, "GPSLongitude", signed(degrees(8), rec[2] == b'W'));
        et.handle_tag(table, "GPSSpeed", get_float(rec, 12) * KNOTS_TO_KPH);
        et.handle_tag(table, "GPSTrack", get_float(rec, 16));
        et.handle_tag(table, "Accelerometer", join(&readings(rec, 20, 1.0)));
    }
}

/// Type 14: XBHT motorcycle dashcam Model XB702
///
/// ```text
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
///  0010: 00 17 05 11 0d 25 18 00 41 4e 45 64 83 3f 00 00 [.....%..ANEd.?..]
///  0020: 44 3d c5 02 48 6d ff 07 df 03 00 00 6b 00 00 00 [D=..Hm......k...]
///  0030: 00 00 00 00 00 17 05 11 0d 25 18 01 41 4e 45 64 [.........%..ANEd]
///  0040: 8b 3f 00 00 30 3d c5 02 50 6d ff 07 df 03 00 00 [.?..0=..Pm......]
/// ```
fn xbht(et: &mut ExifTool, data: &PStr, table: Table) {
    for m in rx!(r"(.{7}[\0-\x09]A[NS][EW].{25})"; "s").captures_iter(data) {
        let rec = &m[1];
        let b = |i: usize| rec[i];
        let time = format!(
            "{:04}:{:02}:{:02} {:02}:{:02}:{:02}.{}",
            2000 + i64::from(b(1)),
            b(2),
            b(3),
            b(4),
            b(5),
            b(6),
            b(7)
        );
        let degrees = |pos: usize| convert_lat_lon(le32(rec, pos) as f64 / 1e4);
        et.next_doc();
        et.handle_tag(table, "GPSDateTime", time);
        // (ExifTool extracts "N/S" and "E/W" as numbers, so the coordinates are never negative)
        et.handle_tag(table, "GPSLatitude", degrees(16));
        et.handle_tag(table, "GPSLongitude", degrees(20));
        et.handle_tag(table, "GPSSpeed", le16(rec, 28));
    }
}

/// Type 15: Vantrue N4 dashcam
///
/// ```text
///  0000: 00 00 40 00 66 72 65 65 47 50 53 20 f0 03 00 00 [..@.freeGPS ....]
///  0010: 0d 00 00 00 16 00 00 00 1e 00 00 00 41 00 00 00 [............A...]
///  0020: 2c b7 b4 1a 5a 71 b2 40 4e 00 00 00 00 00 00 00 [,...Zq.@N.......]
///  0030: fb ae 08 fe 77 f6 89 40 45 00 00 00 00 00 00 00 [....w..@E.......]
///  0040: be 9f 1a 2f dd 84 36 40 5c 8f c2 f5 28 fc 68 40 [.../..6@\...(.h@]
///  0050: 16 00 00 00 0c 00 00 00 0e 00 00 00 f2 fb ff ff [................]
///  0060: 42 00 00 00 02 00 00 00 20 24 47 4e 52 4d 43 2c [B....... $GNRMC,]
///  0070: 31 33 32 32 33 30 2e 30 30 30 2c 41 2c 34 37 32 [132230.000,A,472]
///  0080: 31 2e 33 35 31 39 37 2c 4e 2c 30 30 38 33 30 2e [1.35197,N,00830.]
///  0090: 38 30 38 35 39 2c 45 2c 32 32 2e 35 31 39 2c 31 [80859,E,22.519,1]
///  00a0: 39 39 2e 38 38 2c 31 34 31 32 32 32 2c 2c 2c 41 [99.88,141222,,,A]
///  00b0: 2a 37 35 0d 0a 00 00 00 00 00 00 00 00 00 00 00 [*75.............]
/// ```
///
/// (not necessary to read RMC sentence because we already have it all)
fn vantrue_n4(data: &PStr, m: &Captures<'_>) -> Fix {
    let v = |pos: usize| long(data, pos);
    Fix {
        time: [v(80), v(84), v(88), v(16), v(20), v(24)],
        lat_ref: m[1][0],
        lon_ref: m[2][0],
        lat: get_double(data, 32).abs().into(), // (abs just to be safe)
        lon: get_double(data, 48).abs().into(), // (abs just to be safe)
        speed: (get_double(data, 64) * KNOTS_TO_KPH).into(),
        track: get_double(data, 72).into(),
        acc: readings(data, 92, 1000.0), // (NC)
        ..Fix::default()
    }
}

/// Types 16 and 17: binary GPS format (Viofo A119S, ref 2)
///
/// ```text
/// header looks like this in my sample:
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 4c 00 00 00 [....freeGPS L...]
///  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
///  0030: 10 00 00 00 2d 00 00 00 14 00 00 00 11 00 00 00 [....-...........]
///  0040: 0c 00 00 00 1f 00 00 00 41 4e 45 00 5d 9a a9 45 [........ANE.]..E]
///  0050: ab 1e e5 44 ec 51 f0 40 b8 5e a5 43 00 00 00 00 [...D.Q.@.^.C....]
/// (records are same structure as Type 3 Novatek GPS:)
/// Type 3 (Novatek GPS, ref 2):
/// 0x30 - int32u hour
/// 0x34 - int32u minute
/// 0x38 - int32u second
/// 0x3c - int32u year - 2000
/// 0x40 - int32u month
/// 0x44 - int32u day
/// 0x48 - int8u  GPS status ('A' or 'V')
/// 0x49 - int8u  latitude ref  ('N' or 'S')
/// 0x4a - int8u  longitude ref ('E' or 'W')
/// 0x4b - 0
/// 0x4c - float  latitude  (DDMM.MMMMMM)
/// 0x50 - float  longitude (DDMM.MMMMMM)
/// 0x54 - float  speed (knots)
/// 0x58 - float  heading (deg)
/// Type 3b, same as above for 0x30-0x4a (ref PH)
/// 0x4c - int32s latitude (decimal degrees * 1e7)
/// 0x50 - int32s longitude (decimal degrees * 1e7)
/// 0x54 - int32s speed (m/s * 100)
/// 0x58 - float  altitude (m * 1000, NC)
/// ```
fn viofo(et: &mut ExifTool, data: &PStr) -> Fix {
    let [hour, min, sec, year, month, day] = longs(data, 0x30);
    let mut fix = Fix {
        time: [year, month, day, hour, min, sec],
        lat_ref: data[0x49],
        lon_ref: data[0x4a],
        ..Fix::default()
    };
    // (the longitude is undefined if the block ends before it)
    let (mut lat, mut lon, mut speed);
    let known = |lon: Option<f64>, op: &str| lon.unwrap_or_else(|| {
        num::warn_undef_var("$lon", op);
        0.0
    });
    if &data[16..19] == b"IQS" {
        found_type(et, 16);
        // IQS variant (ref PH)
        // header looks like this in my sample:
        //  0000: 00 00 80 00 66 72 65 65 47 50 53 20 4c 00 00 00 [....freeGPS L...]
        //  0010: 49 51 53 5f 41 37 5f 32 30 31 35 30 34 31 37 00 [IQS_A7_20150417.]
        //  0020: 4d 61 72 20 32 39 20 32 30 31 37 2c 20 31 36 3a [Mar 29 2017, 16:]
        let number = |val: Sv| num::numify_warn(&val, "division (/)").to_num();
        fix.decimal = true;
        lat = (number(int32s_or_undef(data, 0x4c)) / 1e7).abs();
        lon = Some((number(int32s_or_undef(data, 0x50)) / 1e7).abs());
        speed = number(int32s_or_undef(data, 0x54)) / 100.0 * MPS_TO_KPH;
        fix.altitude = (number(float_or_undef(data, 0x58)) / 1000.0).into(); // (NC)
    } else {
        lat = get_float(data, 0x4c);
        lon = float_or_undef(data, 0x50).defined().map(|v| v.to_num());
        speed = times(float_or_undef(data, 0x54), KNOTS_TO_KPH);
        fix.track = float_or_undef(data, 0x58); // (NC, may be GPSImageDirection)
        if et.get("KodakVersion").str_eq("3.01.054") {
            // Rexing V1-4k dashcam scales the lat/lon
            // (recognize this dashcam by the KodakVersion, "3.01.054" for my sample)
            //  0000: 00 00 80 00 66 72 65 65 47 50 53 20 4c 00 00 00 [....freeGPS L...]
            //  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
            //  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
            //  0030: 0e 00 00 00 22 00 00 00 28 00 00 00 14 00 00 00 [...."...(.......]
            //  0040: 02 00 00 00 16 00 00 00 41 4e 57 00 e9 7e 90 43 [........ANW..~.C]
            //  0050: 48 76 17 45 0c 02 48 42 14 6e 85 43 00 00 00 00 [Hv.E..HB.n.C....]
            found_type(et, "17b");
            lat = (lat - 187.982162849635) / 3.0;
            lon = Some((known(lon, "subtraction (-)") - 2199.19873715495) / 2.0);
            fix.decimal = true;
        } else if le32(data, 0) == 0x400000 && lat.abs() <= 90.0 && known(lon, "abs").abs() <= 180.0 {
            found_type(et, "17c");
            // Transcend Drive Body Camera 70
            //  0000: 00 00 40 00 66 72 65 65 47 50 53 20 4c 00 00 00 [..@.freeGPS L...]
            //  0010: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
            //  0020: 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [................]
            //  0030: 09 00 00 00 26 00 00 00 15 00 00 00 e9 07 00 00 [....&...........]
            //  0040: 05 00 00 00 10 00 00 00 41 53 45 00 6c 59 ee 41 [........ASE.lY.A]
            //  0050: 9f 1a f7 41 3c 6b 0f 41 9a 99 99 43 00 00 00 00 [...A<k.A...C....]
            fix.decimal = true; // already in decimal degrees
            speed /= KNOTS_TO_KPH; // already in km/h
        } else {
            found_type(et, 17);
        }
    }
    if data.len() >= 0xb0 {
        // lat/lon also stored as doubles by Transcend Driver Pro 230 (ref PH)
        let (lat2, lon2) = (get_double(data, 0x70), get_double(data, 0x80));
        // (0xa0 is altitude, don't know what 0x98 and 0xa8 are)
        if (lat2 - lat).abs() < 0.001 && lon.is_some_and(|lon| (lon2 - lon).abs() < 0.001) {
            (lat, lon) = (lat2, Some(lon2));
            fix.altitude = get_double(data, 0xa0).into();
        }
    }
    (fix.lat, fix.lon, fix.speed) = (lat.into(), lon.into(), speed.into());
    fix
}

/// Type 18: XGODY 12" 4K Dashcam
///
/// ```text
///  0000: 00 00 00 a8 66 72 65 65 47 50 53 20 98 00 00 00 [....freeGPS ....]
///  0010: 6e 6f 72 6d 61 6c 3a 32 30 32 34 2f 30 35 2f 32 [normal:2024/05/2]
///  0020: 32 20 30 32 3a 35 34 3a 32 39 20 4e 3a 34 32 2e [2 02:54:29 N:42.]
///  0030: 33 38 32 34 37 30 20 57 3a 38 33 2e 33 38 39 35 [382470 W:83.3895]
///  0040: 37 30 20 35 33 2e 36 20 6b 6d 2f 68 20 78 3a 2d [70 53.6 km/h x:-]
///  0050: 30 2e 30 32 20 79 3a 30 2e 39 39 20 7a 3a 30 2e [0.02 y:0.99 z:0.]
///  0060: 31 30 20 41 3a 32 36 39 2e 32 20 48 3a 32 34 35 [10 A:269.2 H:245]
///  0070: 2e 35 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [.5..............]
/// ```
fn xgody(dir: &mut DirInfo, data: &PStr, m: &Captures<'_>, table: Table) -> Fix {
    let mut fix = Fix { time: groups(m, [1, 2, 3, 4, 5, 6]), decimal: true, ..Fix::default() };
    // remove trailing nulls
    let data = rx!(r"\0+$").replace(data, |_| PStr::EMPTY).unwrap_or(data.clone());
    dir.data_pt = Some(data.clone());
    for item in data.substr(43, i64::MAX).split(|b| b.is_ascii_whitespace() || *b == 0x0b) {
        let Some(m) = rx!(r"^([A-Z]):([-+]?\d+(\.\d+)?)$"; "i").captures(item) else {
            // (the "km/h" after spd is display units? because the value is stored in knots)
            if fix.lon.is_defined() && fix.speed.is_undef() && rx!(r"^\d+\.\d+$").is_match(item) {
                fix.speed = times(item, KNOTS_TO_KPH).into();
            }
            continue;
        };
        let val: Sv = m.pstr(2).into();
        match m[1][0] {
            c @ (b'N' | b'S') => (fix.lat, fix.lat_ref) = (val, c),
            c @ (b'E' | b'W') => (fix.lon, fix.lon_ref) = (val, c),
            b'x' | b'y' | b'z' => fix.acc.push(val),
            b'A' => fix.track = val, // (verified, but why 'A'?)
            // seen 'H' - one might expect altitude ('H'eight), but it doesn't fit
            // the sample data, so save all other information as an "Unknown_X" tag
            c => {
                let id = PStr::from(&[c][..]);
                if !table.contains(&id) {
                    let info = TagInfo::new(format!("Unknown_{}", char::from(c)));
                    info.set("Unknown", 1);
                    add_tag_to_table(table, &id, info, false);
                }
                fix.extra.push((id, val));
            }
        }
    }
    fix
}

/// Type 20: binary GPS as stored by Nextbase 512G (ref PH)
///
/// ```text
///  0000: 00 00 80 00 66 72 65 65 47 50 53 20 78 01 00 00 [....freeGPS x...]
///  0010: 78 2e 78 78 00 00 00 00 00 00 00 00 00 00 00 00 [x.xx............]
///  0020: 30 30 30 30 30 00 00 00 00 00 00 00 00 00 00 00 [00000...........]
///  0030: 24 53 02 79 d4 85 07 e2 0a 08 06 2a 01 d1 02 20 [$S.y.......*... ]
///  0040: 14 98 ff ff 21 67 97 10 00 00 00 00 00 00 00 00 [....!g..........]
///  0050: 24 53 02 a2 d4 42 07 e2 0a 08 06 2a 01 d2 02 20 [$S...B.....*... ]
///  0060: 14 98 e3 ff 21 67 3b 10 00 00 00 00 00 00 00 00 [....!g;.........]
/// 32-byte record structure (big endian!):
/// 0x30 - int16u unknown (seen: 0x24 0x53 = "$S")
/// 0x32 - int16u speed (m/s * 100)
/// 0x34 - int16s heading (deg * 100) (or GPSImgDirection?)
/// 0x36 - int16u year
/// 0x38 - int8u  month
/// 0x39 - int8u  day
/// 0x3a - int8u  hour
/// 0x3b - int8u  min
/// 0x3c - int16u sec * 10
/// 0x3e - int8u  unknown (seen: 2)
/// 0x3f - int32s latitude (decimal degrees * 1e7)
/// 0x43 - int32s longitude (decimal degrees * 1e7)
/// 0x47 - int8u  unknown (seen: 16)
/// 0x48-0x4f -   all zero
/// ```
///
/// (ExifTool only reads the first record: the condition for the next one is never true)
fn nextbase_512g(et: &mut ExifTool, data: &PStr, table: Table) {
    let byte = |pos: usize| get8u(data, pos);
    let (year, month, day) = (be16(data, 0x36), byte(0x38), byte(0x39));
    let (hour, min, sec) = (byte(0x3a), byte(0x3b), be16(data, 0x3c));
    // validate record using date/time
    let valid_date = (2000..=2200).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    if !valid_date || hour > 59 || min > 59 || sec > 600 {
        return;
    }
    let mut track = be16(data, 0x34) as i16 as f64 / 100.0;
    if track < 0.0 {
        track += 360.0;
    }
    let time =
        psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%04.1fZ", year, month, day, hour, min, sec as f64 / 10.0);
    et.next_doc();
    et.handle_tag(table, "GPSDateTime", time);
    et.handle_tag(table, "GPSLatitude", be32(data, 0x3f) as i32 as f64 / 1e7);
    et.handle_tag(table, "GPSLongitude", be32(data, 0x43) as i32 as f64 / 1e7);
    et.handle_tag(table, "GPSSpeed", be16(data, 0x32) as f64 / 100.0 * MPS_TO_KPH);
    et.handle_tag(table, "GPSTrack", track);
}
