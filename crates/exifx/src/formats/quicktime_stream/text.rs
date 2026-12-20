// SPDX-License-Identifier: GPL-3.0-or-later
//! Metadata in subtitles and other text: NMEA sentences, and what dashcams and drones write
//! instead of them.

use super::{divided, found_something, join, signed, times, KNOTS_TO_KPH, MPS_TO_KPH};
use crate::engine::binary::{le16, read_value, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::num::numify_warn;
use crate::perl::{num, Captures, PStr, Sv};
use crate::{psprintf, rx};
use std::collections::BTreeMap;

/// Tags found in a text, which are stored in alphabetical order.
type Tags = BTreeMap<&'static str, Sv>;

/// Numeric value of a group (0 if it is empty).
fn number(m: &Captures<'_>, i: usize) -> f64 {
    Sv::from(m.get(i)).to_num()
}

/// `$deg + $min / $unit` for two groups. (Perl calculates with integers if the numbers are whole.)
fn degrees(m: &Captures<'_>, deg: usize, min: usize, unit: i64) -> Sv {
    num::add(&m.pstr(deg).into(), &divided(&m.pstr(min).into(), unit))
}

/// Coordinate from the groups with the degrees, the minutes and the direction.
fn coordinate(m: &Captures<'_>, deg: usize, min: usize, positive: u8) -> Sv {
    signed(degrees(m, deg, min, 60), m[min + 1] != [positive])
}

/// `$year + ($year >= 70 ? 1900 : 2000)`
fn full_year(m: &Captures<'_>, i: usize) -> Sv {
    let century = if number(m, i) >= 70.0 { 1900 } else { 2000 };
    num::add(&m.pstr(i).into(), &Sv::Int(century))
}

/// Handle tags that we found in the subtitle 'text'. The list is empty then.
///
/// @perl Image::ExifTool::QuickTime::HandleTextTags
fn handle_text_tags(et: &mut ExifTool, table: Table, tags: &mut Tags) {
    tags.remove("done");
    if tags.get("GPSDateTime").is_some_and(Sv::truthy) {
        tags.remove("GPSTimeStamp");
    }
    for (name, val) in std::mem::take(tags) {
        et.handle_tag(table, name, val);
    }
    et.set("UnknownTextCount", 0);
}

/// Handle new time in NMEA stream and store queued tags if necessary.
///
/// @perl Image::ExifTool::QuickTime::HandleNewTime
fn handle_new_time(et: &mut ExifTool, time: &str, table: Table, tags: &mut Tags) {
    let last = et.get("LastTime");
    if last.truthy() {
        if last.str_eq(time) {
            // combine with the previous NMEA sentence
            et.doc_num = et.get("LastDoc");
        } else if !tags.is_empty() {
            // handle existing tags and start a new document
            // (see https://exiftool.org/forum/index.php?msg=75422)
            handle_text_tags(et, table, tags);
            // increment document number and update document count if necessary
            et.doc_num = num::inc(&et.doc_num);
            et.doc_count = et.doc_count.max(et.doc_num.to_int());
        }
    }
    et.set("LastTime", time);
    et.set("LastDoc", et.doc_num.clone());
}

/// Process a directory with subtitle text. `handled` is set if text was already stored.
pub fn process_text_dir(et: &mut ExifTool, dir: &mut DirInfo, table: Table, handled: bool) -> i64 {
    if !et.flag("NoMoreTextDecoding") {
        let data = dir.data();
        et.verbose_dir(dir.name(), None, Some(data.len() as i64));
        process_text(et, &data, table, handled);
    }
    0
}

/// Process subtitle 'text'. `handled` is set if text was already stored.
///
/// @perl Image::ExifTool::QuickTime::Process_text
pub fn process_text(et: &mut ExifTool, data: &PStr, table: Table, handled: bool) {
    if et.flag("NoMoreTextDecoding") {
        return;
    }
    let mut tags = Tags::new();
    dollar_tags(et, data, table, handled, &mut tags);
    if !tags.is_empty() {
        if !tags.get("Accelerometer").is_some_and(Sv::truthy) {
            // (probably unnecessary test)
            nextbase_accelerometer(data, &mut tags);
        }
        let truthy = |name: &str| tags.get(name).is_some_and(Sv::truthy);
        let date = et.get("LastDate");
        if truthy("GPSTimeStamp") && !truthy("GPSDateTime") && date.truthy() {
            // hack to fill in missing date for NextBase 662GW
            // (note: this doesn't necessarily handle day rollover properly)
            let time = tags.get("GPSTimeStamp").map(Sv::to_text).unwrap_or_default();
            tags.insert("GPSDateTime", format!("{} {time}Z", date.to_text()).into());
        }
        handle_text_tags(et, table, &mut tags);
        return;
    }
    enciphered_gps(data, &mut tags);
    if tags.is_empty() {
        dji_telemetry(et, data, &mut tags);
    }
    if tags.is_empty() {
        mini_0806(data, &mut tags);
    }
    if !tags.is_empty() {
        handle_text_tags(et, table, &mut tags);
        return;
    }
    // (the decoded text of a Roadhawk dashcam has GPRMC)
    let decoded = roadhawk(data, &mut tags);
    thinkware(decoded.as_ref().unwrap_or(data), &mut tags);
    if !tags.is_empty() {
        handle_text_tags(et, table, &mut tags);
        return;
    }
    let count = et.int("UnknownTextCount") + 1;
    et.set("UnknownTextCount", count);
    // give up trying to decode useful information if we haven't found anything for a while
    if count > 100 {
        et.set("NoMoreTextDecoding", 1);
    }
}

/// Items that start with a "$": NMEA sentences, and other information in the same style.
fn dollar_tags(et: &mut ExifTool, data: &[u8], table: Table, handled: bool, tags: &mut Tags) {
    let rmc = rx!(r"^,(\d{2})(\d{2})(\d+(?:\.\d*)),A?,(\d*?)(\d{1,2}\.\d+),([NS]),(\d*?)(\d{1,2}\.\d+),([EW]),(\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)");
    let gga = rx!(r"^,(\d{2})(\d{2})(\d+(?:\.\d*)?),(\d*?)(\d{1,2}\.\d+),([NS]),(\d*?)(\d{1,2}\.\d+),([EW]),[1-6]?,(\d+)?,(\.\d+|\d+\.?\d*)?,(-?\d+\.?\d*)?,M?"; "s");
    // ($G and $GS are ref https://exiftool.org/forum/index.php?topic=13115.msg71743#msg71743)
    let g = rx!(r":(\d{4})-(\d{2})-(\d{2}) (\d{2}:\d{2}:\d{2})-([NS])(\d+\.\d+)-([EW])(\d+\.\d+)-S(\d+)");
    let gs = rx!(r":([-+]?\d+),([-+]?\d+),([-+]?\d+)");
    let sensor = rx!(r"^:([-+]\d+\.\d+):([-+]\d+\.\d+):([-+]\d+\.\d+)");
    let add_text = |tags: &mut Tags, text: &[u8]| {
        let old = tags.get("Text").map(Sv::to_pstr).unwrap_or_default();
        tags.insert("Text", [&old[..], text].concat().into());
    };
    for item in rx!(r"\$(\w+)([^\$\0]*)").captures_iter(data) {
        let (tag, dat) = (&item[1], &item[2]);
        if rx!(r"^[A-Z]{2}RMC$").is_match(tag) {
            let Some(m) = rmc.captures(dat) else {
                if !handled {
                    add_text(tags, &item[0]);
                }
                if rx!(r"^,\d+\.?\d*,V,").is_match(dat) {
                    et.set("UnknownTextCount", 0); // (allow any number of void fixes)
                }
                continue;
            };
            let time = format!("{}:{}:{}", m.text(1), m.text(2), m.text(3));
            handle_new_time(et, &time, table, tags);
            let date = psprintf!("%.4d:%.2d:%.2d", full_year(&m, 14), m.pstr(13), m.pstr(12)).to_text().into_owned();
            tags.insert("GPSDateTime", format!("{date} {time}Z").into());
            et.set("LastDate", date);
            tags.insert("GPSLatitude", coordinate(&m, 4, 5, b'N'));
            tags.insert("GPSLongitude", coordinate(&m, 7, 8, b'E'));
            if !m[10].is_empty() {
                tags.insert("GPSSpeed", times(m.pstr(10), KNOTS_TO_KPH).into());
            }
            if !m[11].is_empty() {
                tags.insert("GPSTrack", m.pstr(11).into());
            }
        } else if let Some(m) = gga.captures(dat).filter(|_| rx!(r"^[A-Z]{2}GGA$").is_match(tag)) {
            let time = format!("{}:{}:{}", m.text(1), m.text(2), m.text(3));
            handle_new_time(et, &time, table, tags);
            tags.insert("GPSTimeStamp", time.into());
            tags.insert("GPSLatitude", coordinate(&m, 4, 5, b'N'));
            tags.insert("GPSLongitude", coordinate(&m, 7, 8, b'E'));
            for (i, name) in [(10, "GPSSatellites"), (11, "GPSDOP"), (12, "GPSAltitude")] {
                if let Some(val) = m.get(i) {
                    tags.insert(name, val.into());
                }
            }
        } else if let Some(m) = g.captures(dat).filter(|_| tag == b"G") {
            let date = format!("{}:{}:{} {}", m.text(1), m.text(2), m.text(3), m.text(4));
            tags.insert("GPSDateTime", date.into());
            // (unlike in calculations with numbers, the zero of a text has a sign)
            let sign = |i: usize, negative: &[u8]| Sv::Int(if &m[i] == negative { -1 } else { 1 });
            tags.insert("GPSLatitude", num::mul(&m.pstr(6).into(), &sign(5, b"S")));
            tags.insert("GPSLongitude", num::mul(&m.pstr(8).into(), &sign(7, b"W")));
            tags.insert("GPSSpeed", m.pstr(9).into());
        } else if let Some(m) = gs.captures(dat).filter(|_| tag == b"GS") {
            // scale and re-arrange to match gsensor output from Win app (forum11665)
            let acc = [(number(&m, 2) + 2432.0), (number(&m, 3) + 361.0), (number(&m, 1) - 3708.0)];
            tags.insert("Accelerometer", join(&acc.map(|v| Sv::Num(v / 1000.0))).into());
        } else if let Some(m) = sensor.captures(dat).filter(|_| tag == b"BEGINGSENSOR") {
            tags.insert("Accelerometer", [&m[1], &m[2], &m[3]].join(&b' ').into());
        } else if let Some(m) = rx!(r"^:(\d+)").captures(dat).filter(|_| tag == b"TIME") {
            let scale = Some(et.get("MediaTS")).filter(Sv::truthy).map_or(1.0, |v| v.to_num());
            tags.insert("TimeCode", (number(&m, 1) / scale).into());
        } else if tag == b"BEGIN" {
            if !dat.is_empty() {
                tags.insert("Text", dat.into());
            }
            tags.insert("done", 1.into()); // (so that this counts as known text)
        } else if tag != b"END" && !handled {
            add_text(tags, &item[0]);
        }
    }
}

/// Accelerometer data of a NextBase 622GW. Example (leading 2-byte length word has been
/// stripped already):
///
/// ```text
/// 0000: 00 00 00 00 32 30 32 32 30 39 30 35 31 36 34 30 [....202209051640]
/// 0010: 33 33 00 00 29 00 ba ff 48 ff 18 00 f2 07 5a ff [33..)...H.....Z.]
/// 0020: 64 ff e8 ff 58 ff e8 ff c1 07 43 ff 41 ff d2 ff [d...X.....C.A...]
/// 0030: 58 ff ea ff dc 07 50 ff 30 ff e0 ff 72 ff d8 ff [X.....P.0...r...]
/// 0040: f5 07 51 ff 16 ff dc ff 6a ff ca ff 33 08 45 ff [..Q.....j...3.E.]
/// ```
fn nextbase_accelerometer(data: &[u8], tags: &mut Tags) {
    let re = rx!(r"^\0{4}(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})\0\0.{2}"; "s");
    let Some(m) = re.captures(data) else { return };
    tags.insert("DateTimeStamp", date_time(&m).into());
    let count = le16(data, 20) as usize; // number of accelerometer readings
    if count != 0 && count * 12 + 22 < data.len() {
        let acc: Vec<Sv> = (0..count * 6).map(|i| Sv::Int((le16(data, 22 + i * 2) as i16).into())).collect();
        tags.insert("AccelerometerData", join(&acc).into());
    }
}

/// `"$1:$2:$3 $4:$5:$6"`
fn date_time(m: &Captures<'_>) -> String {
    format!("{}:{}:{} {}:{}:{}", m.text(1), m.text(2), m.text(3), m.text(4), m.text(5), m.text(6))
}

/// Enciphered binary GPS data:
///
/// ```text
/// BlueSkySea:
///   0000: 00 00 aa aa aa aa 54 54 98 9a 9b 93 9a 92 98 9a [......TT........]
///   0010: 9a 9d 9f 9b 9f 9d aa aa aa aa aa aa aa aa aa aa [................]
///   0020: aa aa aa aa aa a9 e4 9e 92 9f 9b 9f 92 9d 99 ef [................]
///   0030: 9a 9a 98 9b 93 9d 9d 9c 93 aa aa aa aa aa 9a 99 [................]
///   0040: 9b aa aa aa aa aa aa aa aa aa aa aa aa aa aa aa [................]
///   [...]
///  decrypted:
///   0000: aa aa 00 00 00 00 fe fe 32 30 31 39 30 38 32 30 [........20190820]
///   0010: 30 37 35 31 35 37 00 00 00 00 00 00 00 00 00 00 [075157..........]
///   0020: 00 00 00 00 00 03 4e 34 38 35 31 35 38 37 33 45 [......N48515873E]
///   0030: 30 30 32 31 39 37 37 36 39 00 00 00 00 00 30 33 [002197769.....03]
///   0040: 31 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 [1...............]
///   [...]
/// Ambarella A12:
///   0000: 00 00 f2 e1 f0 ee 54 54 98 9a 9b 93 9b 9b 9b 9c [......TT........]
///   0010: 9b 9a 9a 93 9a 9b a6 9a 9b 9b 93 9b 9a 9b 9c 9a [................]
///   0020: 9d 9a 92 9f 93 a9 e4 9f 9f 9e 9f 9b 9b 9c 9d ef [................]
///   0030: 9a 99 9d 9e 99 9a 9a 9e 9b 81 9a 9b 9f 9d 9a 9a [................]
///   0040: 9a 87 9a 9a 9a 87 9a 98 99 87 9a 9a 99 87 9a 9a [................]
///   [...]
///  decrypted:
///   0000: aa aa 58 4b 5a 44 fe fe 32 30 31 39 31 31 31 36 [..XKZD..20191116]
///   0010: 31 30 30 39 30 31 0c 30 31 31 39 31 30 31 36 30 [100901.011910160]
///   0020: 37 30 38 35 39 03 4e 35 35 34 35 31 31 36 37 45 [70859.N55451167E]
///   0030: 30 33 37 34 33 30 30 34 31 2b 30 31 35 37 30 30 [037430041+015700]
///   0040: 30 2d 30 30 30 2d 30 32 33 2d 30 30 33 2d 30 30 [0-000-023-003-00]
///   [...]
///   0100: aa 55 57 ed ed 45 58 54 44 00 01 30 30 30 30 31 [.UW..EXTD..00001]
///   0110: 31 30 38 30 30 30 58 00 58 00 58 00 58 00 58 00 [108000X.X.X.X.X.]
///   0120: 58 00 58 00 58 00 58 00 00 00 00 00 00 00 00 00 [X.X.X.X.........]
///   0130: 00 00 00 00 00 00 00                            [.......]
/// ```
fn enciphered_gps(data: &PStr, tags: &mut Tags) {
    if data.len() < 282 || !rx!(r"^\0\0(..\xaa\xaa|\xf2\xe1\xf0\xee)"; "s").is_match(data) {
        return;
    }
    let decrypt = |start: i64, len: i64| -> PStr {
        data.substr(start, len).iter().map(|b| b ^ 0xaa).collect::<Vec<u8>>().into()
    };
    let date = decrypt(8, 14);
    let Some(m) = rx!(r"^(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})$").captures(&date) else { return };
    tags.insert("GPSDateTime", date_time(&m).into());
    if let Some(m) = rx!(r"^([NS])(\d{2})(\d+$)$").captures(&decrypt(38, 9)) {
        tags.insert("GPSLatitude", signed(degrees(&m, 2, 3, 600000), &m[1] == b"S"));
    }
    if let Some(m) = rx!(r"^([EW])(\d{3})(\d+$)$").captures(&decrypt(47, 10)) {
        tags.insert("GPSLongitude", signed(degrees(&m, 2, 3, 600000), &m[1] == b"W"));
    }
    let altitude = decrypt(0x39, 5);
    if rx!(r"^[-+]\d+$").is_match(&altitude) {
        tags.insert("GPSAltitude", Sv::from(altitude).numify());
    }
    let speed = decrypt(0x3e, 3);
    if rx!(r"^\d+$").is_match(&speed) {
        tags.insert("GPSSpeed", Sv::from(speed).numify());
    }
    if data[4..6] == [0xaa, 0xaa] {
        // (BlueSkySea)
        // the first X,Y,Z accelerometer readings from the AccelerometerData
        if let Some(m) = rx!(r"^([-+]\d{3})([-+]\d{3})([-+]\d{3})$").captures(&decrypt(0xad, 12)) {
            tags.insert("Accelerometer", [&m[1], &m[2], &m[3]].join(&b' ').into());
            let old_order = set_order(Order::Little);
            tags.insert("AccelerometerData", read_value(&decrypt(0xba, 96), 0, "float", None, None));
            set_order(old_order);
        }
    } else {
        // (Ambarella)
        let val = decrypt(0x41, 195);
        let mut acc = Vec::new();
        let mut pos = 0;
        while let Some(m) = rx!(r"\G([-+]\d{3})([-+]\d{3})([-+]\d{3})").captures_at(&val, pos) {
            acc.extend((1..=3).map(|i| Sv::from(m.pstr(i))));
            pos = m.end();
        }
        if !acc.is_empty() {
            tags.insert("Accelerometer", join(&acc).into());
        }
    }
}

/// DJI telemetry data, eg:
///
/// "F/3.5, SS 1000, ISO 100, EV 0, GPS (8.6499, 53.1665, 18), D 24.26m,
/// H 6.00m, H.S 2.10m/s, V.S 0.00m/s \n"
fn dji_telemetry(et: &mut ExifTool, data: &[u8], tags: &mut Tags) {
    let Some(m) = rx!(r"GPS \(([-+]?\d*\.\d+),\s*([-+]?\d*\.\d+)").captures(data) else { return };
    et.set("CreateDateAtEnd", 1); // set flag indicating the file creation date is at the end
    tags.insert("GPSLatitude", m.pstr(2).into());
    tags.insert("GPSLongitude", m.pstr(1).into());
    if let Some(m) = rx!(r",\s*H\s+([-+]?\d+\.?\d*)m").captures(data) {
        tags.insert("GPSAltitude", m.pstr(1).into());
    }
    if let Some(m) = rx!(r",\s*H.S\s+([-+]?\d+\.?\d*)").captures(data) {
        tags.insert("GPSSpeed", (number(&m, 1) * MPS_TO_KPH).into());
    }
    if let Some(m) = rx!(r",\s*D\s+(\d+\.?\d*)m").captures(data) {
        tags.insert("Distance", (number(&m, 1) * MPS_TO_KPH).into());
    }
    if let Some(m) = rx!(r",\s*V.S\s+([-+]?\d+\.?\d*)").captures(data) {
        tags.insert("VerticalSpeed", m.pstr(1).into());
    }
    if let Some(m) = rx!(r"\bF\/(\d+\.?\d*)").captures(data) {
        tags.insert("FNumber", m.pstr(1).into());
    }
    // (ExifTool stops with an error if it has to divide by zero)
    if let Some(m) = rx!(r"\bSS\s+(\d+\.?\d*)").captures(data).filter(|m| number(m, 1) != 0.0) {
        tags.insert("ExposureTime", (1.0 / number(&m, 1)).into());
    }
    if let Some(m) = rx!(r"\bEV\s+([-+]?\d+\.?\d*)(\/\d+)?").captures(data) {
        // (ExifTool also stops for a fraction, since it divides by "/3" instead of "3")
        let divisor = m.get(2).map_or(1.0, |d| Sv::from(&d[1..]).to_num());
        if divisor != 0.0 {
            tags.insert("ExposureCompensation", (number(&m, 1) / divisor).into());
        }
    }
    if let Some(m) = rx!(r"\bISO\s+(\d+\.?\d*)").captures(data) {
        tags.insert("ISO", m.pstr(1).into());
    }
}

/// GPS of the Mini 0806 dashcam, eg:
///
/// "A,270519,201555.000,3356.8925,N,08420.2071,W,000.0,331.0M,+01.84,-09.80,-00.61;\n"
fn mini_0806(data: &[u8], tags: &mut Tags) {
    let re = rx!(r"^A,(\d{2})(\d{2})(\d{2}),(\d{2})(\d{2})(\d{2}(\.\d+)?)");
    let Some(m) = re.captures(data) else { return };
    let date = format!("20{}:{}:{}", m.text(3), m.text(2), m.text(1));
    tags.insert("GPSDateTime", format!("{date} {}:{}:{}Z", m.text(4), m.text(5), m.text(6)).into());
    if let Some(m) = rx!(r"^A,.*?,.*?,(\d{2})(\d+\.\d+),([NS])").captures(data) {
        tags.insert("GPSLatitude", signed(degrees(&m, 1, 2, 60), &m[3] == b"S"));
    }
    if let Some(m) = rx!(r"^A,.*?,.*?,.*?,.*?,(\d{3})(\d+\.\d+),([EW])").captures(data) {
        tags.insert("GPSLongitude", signed(degrees(&m, 1, 2, 60), &m[3] == b"W"));
    }
    let list = rx!(",").split(data, 0);
    let item = |i: usize| list.get(i).cloned().unwrap_or_default();
    if let Some(altitude) = rx!(r"M$").replace(&item(8), |_| PStr::EMPTY) {
        tags.insert("GPSAltitude", altitude.into());
    }
    if rx!(r"^\d+\.\d+$").is_match(&item(7)) {
        tags.insert("GPSSpeed", item(7).into()); // (NC)
    }
    if let Some(last) = rx!(r";\s*$").replace(&item(11), |_| PStr::EMPTY) {
        tags.insert("Accelerometer", [&item(9)[..], &item(10), &last].join(&b' ').into());
    }
}

/// Text of a Roadhawk dashcam:
///
/// ".;;;;D?JL;6+;;;D;R?;4;;;;DBB;;O;;;=D;L;;HO71G>F;-?=J-F:FNJJ;DPP-JF3F;;PL=DBRLBF0F;=?DNF-RD-PF;N;?=JF;;?D=F:*6F~"
///
/// decoded:
///
/// "X0000.2340Y-000.0720Z0000.9900G0001.0400$GPRMC,082138,A,5330.6683,N,00641.9749,W,012.5,87.86,050213,002.1,A"
///
/// (note: "002.1" is magnetic variation and is not decoded; it should have ",E" or ",W"
/// afterward for direction)
fn roadhawk(data: &PStr, tags: &mut Tags) -> Option<PStr> {
    // (ref https://reverseengineering.stackexchange.com/questions/11582/how-to-reverse-engineer-dash-cam-metadata)
    const DECODE: &[u8] = b"-I8XQWRVNZOYPUTA0B1C2SJ9K.L,M$D3E4F5G6H7";
    if !rx!(r"\*[0-9A-F]{2}~$").is_match(data) {
        return None;
    }
    let decode = |c: &u8| c.checked_sub(43).and_then(|n| DECODE.get(n as usize)).unwrap_or(c).to_owned();
    let text: Vec<u8> = data.substr(0, -4).iter().map(decode).collect();
    let m = rx!(r"X(.*?)Y(.*?)Z(.*?)G(.*?)\$").captures(&text)?;
    // yup. the decoding worked out
    tags.insert("Accelerometer", [&m[1], &m[2], &m[3], &m[4]].join(&b' ').into());
    Some(text.into())
}

/// Thinkware format (and other NMEA RMC), eg:
///
/// "gsensori,4,512,-67,-12,100;GNRMC,161313.00,A,4529.87489,N,07337.01215,W,6.225,35.34,310819,,,A*52..;
/// CAR,0,0,0,0.0,0,0,0,0,0,0,0,0"
fn thinkware(data: &[u8], tags: &mut Tags) {
    let re = rx!(r"[A-Z]{2}RMC,(\d{2})(\d{2})(\d+(\.\d*)?),A?,(\d*?)(\d{1,2}\.\d+),([NS]),(\d*?)(\d{1,2}\.\d+),([EW]),(\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)");
    // do some basic sanity checks on the date
    let valid = |m: &Captures<'_>| number(m, 13) <= 31.0 && number(m, 14) <= 12.0 && number(m, 15) <= 99.0;
    if let Some(m) = re.captures(data).filter(valid) {
        let p = |i: usize| m.pstr(i);
        let date = psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2dZ", full_year(&m, 15), p(14), p(13), p(1), p(2), p(3));
        tags.insert("GPSDateTime", date.into());
        tags.insert("GPSLatitude", coordinate(&m, 5, 6, b'N'));
        tags.insert("GPSLongitude", coordinate(&m, 8, 9, b'E'));
        if !m[11].is_empty() {
            tags.insert("GPSSpeed", times(m.pstr(11), KNOTS_TO_KPH).into());
        }
        if !m[12].is_empty() {
            tags.insert("GPSTrack", m.pstr(12).into());
        }
    }
    if let Some(m) = rx!(r"\bgsensori,(.*?)(;|$)").captures(data) {
        tags.insert("GSensor", m.pstr(1).into());
    }
    if let Some(m) = rx!(r"\bCAR,(.*?)(;|$)").captures(data) {
        tags.insert("Car", m.pstr(1).into());
    }
}

/// Process Yuneec 'tx3g' and Autel sbtl metadata.
///
/// @perl Image::ExifTool::QuickTime::Process_tx3g
pub fn process_tx3g(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    if data.len() < 2 {
        return 0;
    }
    et.verbose_dir("tx3g", None, Some(data.len() as i64 - 2));
    let text = data.slice(2..); // remove 2-byte length word
    et.handle_tag(table, "Text", &text);
    let date = rx!(r"^\w{3} (\d{4})-(\d{2})-(\d{2}) (\d{2}:\d{2}:\d{2}) ?([-+])(\d{2}):?(\d{2})$"; "s");
    if text.starts_with(b"HOME(") {
        for line in rx!(r"\x0a").split(&text, 0) {
            autel_line(et, &line, table);
        }
    } else if let Some(m) = date.captures(&text) {
        let t = |i: usize| m.text(i);
        let val = format!("{}:{}:{} {}{}{}:{}", t(1), t(2), t(3), t(4), t(5), t(6), t(7));
        et.handle_tag(table, "DateTime", val);
    } else {
        for m in rx!(r"(\w+):([^:]*[^:\s])(\s|$)"; "s").captures_iter(&text) {
            et.handle_tag(table, m.pstr(1), m.pstr(2));
        }
    }
    1
}

/// One line of the text of Autel drones. Sample text from Autel Evo II drone:
///
/// ```text
/// HOME(W: 109.318642, N: 40.769371) 2023-09-12 10:28:07
/// GPS(W: 109.339287, N: 40.768574, 2371.76m)
/// HDR ISO:100 SHUTTER:1000 EV:-0.7 F-NUM:1.8
/// F.PRY (1.0\xc2\xb0, -3.7\xc2\xb0, -59.0\xc2\xb0), G.PRY (-51.1\xc2\xb0, 0.0\xc2\xb0, -58.9\xc2\xb0)
/// ```
fn autel_line(et: &mut ExifTool, line: &[u8], table: Table) {
    // (longitude is first)
    let position = |m: &Captures<'_>| {
        let val = |i: usize, negative: &[u8]| {
            let v = Sv::from(m.pstr(i + 1));
            if &m[i] == negative { num::neg(&v) } else { v }
        };
        (val(1, b"W"), val(3, b"S"))
    };
    let home = rx!(r"^HOME\(([EW]):\s*(\d+\.\d+),\s*([NS]):\s*(\d+\.\d+)\)\s*(.*)");
    let gps = rx!(r"^GPS\(([EW]):\s*(\d+\.\d+),\s*([NS]):\s*(\d+\.\d+),\s*(.*)m");
    let flight = rx!(r"^F\.PRY\s*\((-?[\d.]+)\xc2\xb0,\s*(-?[\d.]+)\xc2\xb0,\s*(-?[\d.]+)\xc2\xb0");
    let gimbal = rx!(r"G\.PRY\s*\((-?[\d.]+)\xc2\xb0,\s*(-?[\d.]+)\xc2\xb0,\s*(-?[\d.]+)\xc2\xb0");
    if let Some(m) = home.captures(line) {
        let (lon, lat) = position(&m);
        // (likely local time zone, but not confirmed)
        let time: Vec<u8> = m[5].iter().map(|&b| if b == b'-' { b':' } else { b }).collect();
        et.handle_tag(table, "GPSDateTime", time);
        et.handle_tag(table, "HomeLat", lat);
        et.handle_tag(table, "HomeLon", lon);
    } else if let Some(m) = gps.captures(line) {
        let (lon, lat) = position(&m);
        et.handle_tag(table, "Lat", lat);
        et.handle_tag(table, "Lon", lon);
        et.handle_tag(table, "Alt", m.pstr(5));
    } else if let Some(m) = flight.captures(line) {
        for (i, name) in ["Yaw", "Pitch", "Roll"].into_iter().enumerate() {
            et.handle_tag(table, name, m.pstr(i + 1));
        }
        if let Some(m) = gimbal.captures(line) {
            for (i, name) in ["GimYaw", "GimPitch", "GimRoll"].into_iter().enumerate() {
                et.handle_tag(table, name, m.pstr(i + 1));
            }
        }
    } else {
        for m in rx!(r"([-\w]+):([^:]*[^:\s])(\s|$)"; "s").captures_iter(line) {
            et.handle_tag(table, m.pstr(1), m.pstr(2));
        }
    }
}

/// A position from NMEA sentences with the same time.
#[derive(Default)]
struct Fix {
    /// Time in the sentence
    time: PStr,
    /// Time code in front of the RMC sentence
    code: Option<PStr>,
    date: Option<PStr>,
    lat: Option<Sv>,
    lon: Option<Sv>,
    speed: Option<PStr>,
    track: Option<PStr>,
    satellites: Option<PStr>,
    dop: Option<PStr>,
    altitude: Option<PStr>,
}

impl Fix {
    /// Store the tags if it is complete.
    fn store(self, et: &mut ExifTool, table: Table) {
        let (Some(date), Some(lat), Some(lon)) = (self.date, self.lat, self.lon) else { return };
        let mut time = Sv::Undef;
        let start = et.get("StartTime");
        if let (Some(code), true) = (self.code.map(Sv::from).filter(Sv::truthy), start.truthy()) {
            time = ((code.to_num() - start.to_num()) / 1000.0).into();
        }
        found_something(et, table, &time, &Sv::Undef);
        et.handle_tag(table, "GPSDateTime", date);
        et.handle_tag(table, "GPSLatitude", lat);
        et.handle_tag(table, "GPSLongitude", lon);
        if let Some(v) = self.speed {
            et.handle_tag(table, "GPSSpeed", times(v, KNOTS_TO_KPH));
        }
        if let Some(v) = self.track {
            et.handle_tag(table, "GPSTrack", v);
        }
        if let Some(v) = self.altitude {
            et.handle_tag(table, "GPSAltitude", v);
        }
        if let Some(v) = self.satellites {
            et.handle_tag(table, "GPSSatellites", Sv::from(v).numify());
        }
        if let Some(v) = self.dop {
            et.handle_tag(table, "GPSDOP", v);
        }
    }
}

/// Process 'gps ' atom containing NMEA from Pittasoft Blackvue dashcam.
///
/// @perl Image::ExifTool::QuickTime::ProcessNMEA
fn process_nmea(et: &mut ExifTool, data: &[u8], table: Table) {
    let sentence = rx!(r"(?:\[(\d+)\])?\$[A-Z]{2}(RMC|GGA),(\d{2}\d{2}\d+(\.\d*)?),");
    // (parsing of NMEA strings copied from Geotag.pm)
    let rmc = rx!(r"\G(\d{2})(\d{2})(\d+(\.\d*)?),A?,(\d*?)(\d{1,2}\.\d+),([NS]),(\d*?)(\d{1,2}\.\d+),([EW]),(\d*\.?\d*),(\d*\.?\d*),(\d{2})(\d{2})(\d+)");
    let gga = rx!(r"\G(\d{2})(\d{2})(\d+(\.\d*)?),(\d*?)(\d{1,2}\.\d+),([NS]),(\d*?)(\d{1,2}\.\d+),([EW]),[1-6]?,(\d+)?,(\.\d+|\d+\.?\d*)?,(-?\d+\.?\d*)?,M?");
    let mut fix = Fix::default();
    let mut pos = 0;
    // parse only RMC and GGA sentence [with leading timecode] for now
    loop {
        let found = sentence.captures_at(data, pos);
        let time = found.as_ref().map(|m| m.pstr(3)).unwrap_or_default();
        // write out last fix now if complete
        // (use the GPS timestamps because they may be different for the same timecode)
        if !fix.time.is_empty() && (found.is_none() || !Sv::from(&fix.time).num_eq(&Sv::from(&time))) {
            std::mem::take(&mut fix).store(et, table);
        }
        let Some(head) = found else { break };
        pos = head.end();
        let start = head.end() - time.len() - 1; // start of the time
        fix.time = time;
        if &head[2] == b"RMC" {
            let Some(m) = rmc.captures_at(data, start) else { continue };
            pos = m.end();
            fix.code = head.get(1).map(PStr::from); // use timecode of RMC sentence
            let p = |i: usize| m.pstr(i);
            let date = psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%sZ", full_year(&m, 15), p(14), p(13), p(1), p(2), p(3));
            fix.date = Some(date);
            fix.lat = Some(coordinate(&m, 5, 6, b'N'));
            fix.lon = Some(coordinate(&m, 8, 9, b'E'));
            if !m[11].is_empty() {
                fix.speed = Some(p(11));
            }
            if !m[12].is_empty() {
                fix.track = Some(p(12));
            }
        } else {
            let Some(m) = gga.captures_at(data, start) else { continue };
            pos = m.end();
            fix.lat = Some(coordinate(&m, 5, 6, b'N'));
            fix.lon = Some(coordinate(&m, 8, 9, b'E'));
            let optional = |i: usize| m.get(i).map(PStr::from);
            (fix.satellites, fix.dop, fix.altitude) = (optional(11), optional(12), optional(13));
        }
    }
    et.doc_num = Sv::Undef;
}

/// Process 'gps ' or 'udat' atom possibly containing NMEA.
///
/// @perl Image::ExifTool::QuickTime::ProcessGPSLog
pub fn process_gps_log(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    // try NMEA format first
    // (its result isn't defined, so the other format is always tried as well)
    process_nmea(et, &data, table);

    // DENVER ACG-8050WMK2 format looks like this:
    // 210318073213[1][N][52200970][E][006362321][+00152][100][00140][C000000]+000+000+000+000+000+000+000+000
    // YYMMDDHHMMSS A? NS lat       EW lon         alt    kph  dir    kCal    accel
    let re = rx!(r"\b(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})\[1\]\[([NS])\]\[(\d{8})\]\[([EW])\]\[(\d{9})\]\[([-+]?\d*)\]\[(\d*)\]\[(\d*)\]\[C?(\d*)\](([-+]\d{3})+)");
    let mut result = 0;
    for m in re.captures_iter(&data) {
        let num = |d: &[u8]| Sv::from(d).to_num();
        let lat = num(&m[8][..2]) + num(&m[8][2..]) / 600000.0;
        let lon = num(&m[10][..3]) + num(&m[10][3..]) / 600000.0;
        et.next_doc();
        et.handle_tag(table, "GPSDateTime", format!("20{}Z", date_time(&m)));
        et.handle_tag(table, "GPSLatitude", signed(lat, &m[7] == b"S"));
        et.handle_tag(table, "GPSLongitude", signed(lon, &m[9] == b"W"));
        for (i, name, divisor) in
            [(11, "GPSAltitude", 10.0), (12, "GPSSpeed", 1.0), (13, "GPSTrack", 1.0), (14, "KiloCalories", 10.0)]
        {
            if !m[i].is_empty() {
                // (the altitude may be only a sign)
                et.handle_tag(table, name, numify_warn(&m.pstr(i).into(), "division (/)").to_num() / divisor);
            }
        }
        et.handle_tag(table, "Accelerometer", m.pstr(15));
        result = 1;
    }
    et.doc_num = Sv::Undef;
    result
}
