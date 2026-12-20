// SPDX-License-Identifier: GPL-3.0-or-later
//! Trailers of Auto-Vox, Kenwood and Insta360 cameras, and the TomTom TTAD box, which has
//! different types of records too.

use super::{convert_lat_lon, ee_warn, found_something, join, stream_table, KNOTS_TO_KPH, MPS_TO_KPH};
use crate::engine::binary::{
    get16u, get32s, get32u, get64u, get8s, get8u, get_double, le16, le32, set_order, Order,
};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table as tag_table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{self, num, PStr, Sv};
use crate::write::tiff::make_tiff_header;
use crate::{psprintf, rx};

/// Process RIFF-format trailer written by Auto-Vox dashcam.
///
/// Note: This trailer is basically RIFF chunks added to a QuickTime-format file (augh!),
/// but there are differences in the record formats so we can't just call
/// `ProcessRIFF` to process the gps0 and gsen atoms using the usual functions.
///
/// @perl Image::ExifTool::QuickTime::ProcessRIFFTrailer
pub fn process_riff_trailer(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let verbose = et.verbose();
    set_order(Order::Little);
    while let Some(head) = raf.read_exact(8) {
        let (tag, len) = (head.slice(..4), le32(&head, 4));
        if tag == b"\0\0\0\0" {
            break;
        }
        if !rx!(r"^[\w ]{4}").is_match(&tag) || len >= 0x2000000 {
            et.warn("Bad RIFF trailer");
            break;
        }
        let data = raf.read(len);
        if data.len() as i64 != len {
            et.warn([b"Truncated ", &tag[..], b" record in RIFF trailer"].concat());
            break;
        }
        if verbose != 0 {
            et.vprint(0, [b"  - RIFF trailer '", &tag[..], format!("' ({len} bytes)\n").as_bytes()].concat());
            if verbose > 2 {
                et.verbose_dump(&data, DumpOpts { addr: Some(raf.tell() - len), ..DumpOpts::default() });
            }
            et.indent.push_str("| ");
            if tag == b"gps0" || tag == b"gsen" {
                et.verbose_dir(tag.clone(), None, Some(len));
            }
        }
        match &tag[..] {
            b"gps0" => riff_gps(et, &data, table),
            b"gsen" => riff_accelerometer(et, &data, table),
            // also seen, but not decoded:
            // gpsa (8 bytes): hex "01 20 00 00 08 03 02 08 "
            // gsea (20 bytes): all zeros
            _ => {}
        }
        if verbose != 0 {
            et.indent.truncate(et.indent.len().saturating_sub(2));
        }
    }
    et.doc_num = Sv::Undef;
    set_order(Order::Big);
    1
}

/// GPS records in the RIFF trailer. (similar to record decoded in Process_gps0, but with some
/// differences)
///
/// ```text
/// 0000: 41 49 54 47 74 46 94 f6 c6 c5 b4 40 34 a2 b4 37 [AITGtF.....@4..7]
/// 0010: f8 7b 8a 40 ff ff 00 00 38 00 77 0a 1a 0c 12 28 [.{.@....8.w....(]
/// 0020: 8d 01 02 40 29 07 00 00                         [...@)...]
/// 0x00 - undef[4] 'AITG'
/// 0x04 - double   latitude  (always positive)
/// 0x0c - double   longitude (always positive)
/// 0x14 - ?        seen hex "ff ff 00 00" (altitude in Process_gps0 record)
/// 0x18 - int16u   speed in knots (different than km/hr in Process_gps0)
/// 0x1a - int8u[6] yr-1900,mon,day,hr,min,sec (different than -2000 in Process_gps0)
/// 0x20 - int8u    direction in degrees / 2
/// 0x21 - int8u    guessing that this is 1=N, 2=S - PH
/// 0x22 - int8u    guessing that this is 1=E, 2=W - PH
/// 0x23 - ?        seen hex "40"
/// 0x24 - in32u    time since start of video (ms)
/// ```
fn riff_gps(et: &mut ExifTool, data: &[u8], table: Table) {
    const REC_LEN: usize = 0x28;
    let mut pos = 0;
    // (the last record is ignored if nothing follows it)
    while pos + REC_LEN < data.len() {
        if &data[pos..pos + 4] != b"AITG" {
            et.warn("Unrecognized gps0 record");
            break;
        }
        et.next_doc();
        // lat/long are in DDDMM.MMMM format
        let (lat, lon) = (get_double(data, pos + 4), get_double(data, pos + 12));
        if (lat.abs() > 9000.0 || lon.abs() > 18000.0) && et.warn("Bad gps0 record") {
            break;
        }
        let byte = |i: usize| get8u(data, pos + i);
        let signed = |val: f64, i: usize| {
            let val = convert_lat_lon(val);
            if byte(i) == 2 { num::neg(&val) } else { val } // wild guess
        };
        let date = psprintf!(
            "%.4d:%.2d:%.2d %.2d:%.2d:%.2dZ",
            byte(26) + 1900, // (different than Proces_gps0)
            byte(27),
            byte(28),
            byte(29),
            byte(30),
            byte(31)
        );
        et.handle_tag(table, "SampleTime", get32u(data, pos + 0x24) as f64 / 1000.0);
        et.handle_tag(table, "GPSDateTime", date);
        et.handle_tag(table, "GPSLatitude", signed(lat, 0x21));
        et.handle_tag(table, "GPSLongitude", signed(lon, 0x22));
        et.handle_tag(table, "GPSSpeed", get16u(data, pos + 0x18) as f64 * KNOTS_TO_KPH);
        et.handle_tag(table, "GPSTrack", byte(0x20) * 2);
        pos += REC_LEN;
    }
}

/// Accelerometer records in the RIFF trailer. (similar to record decoded in Process_gsen)
///
/// ```text
/// 0000: 41 49 54 53 1a 0d 05 ff c8 00 00 00 [AITS........]
/// 0x00 - undef[4] 'AITS'
/// 0x04 - int8s[3] accelerometer readings
/// 0x07 - ?        seen hex "ff"
/// 0x08 - in32u    time since start of video (ms)
/// ```
fn riff_accelerometer(et: &mut ExifTool, data: &[u8], table: Table) {
    const REC_LEN: usize = 0x0c;
    let mut pos = 0;
    while pos + REC_LEN < data.len() {
        if &data[pos..pos + 4] != b"AITS" {
            et.warn("Unrecognized gsen record");
            break;
        }
        et.next_doc();
        let acc = [4, 5, 6].map(|i| Sv::Num(get8s(data, pos + i) as f64 / 24.0));
        et.handle_tag(table, "SampleTime", get32u(data, pos + 8) as f64 / 1000.0);
        // 0=+Up, 1=+Right, 3=+Forward (calibration of 24 counts/g is a wild guess - PH)
        et.handle_tag(table, "Accelerometer", join(&acc));
        pos += REC_LEN;
    }
}

/// Process Kenwood Dashcam trailer (forum16229). Sample data (chained 512-byte records
/// starting like this):
///
/// ```text
/// 0000:  43 43 43 43 43 43 43 43 43 43 43 43 43 43 47 50 [CCCCCCCCCCCCCCGP]
/// 0010:  53 44 41 54 41 2d 2d 32 30 32 34 30 37 31 31 31 [SDATA--202407111]
/// 0020:  32 30 34 31 32 4e 35 30 2e 36 31 32 33 38 36 30 [20412N50.6123860]
/// 0030:  36 37 37 45 38 2e 37 30 32 37 31 38 30 39 38 39 [677E8.7027180989]
/// 0040:  35 33 33 2e 30 30 30 30 30 30 30 30 30 30 30 30 [533.000000000000]
/// 0050:  2e 30 30 30 30 30 30 30 30 30 30 30 30 30 2e 30 [.0000000000000.0]
/// 0060:  31 39 39 39 39 39 39 39 35 35 33 2d 30 2e 30 39 [19999999553-0.09]
/// 0070:  30 30 30 30 30 30 33 35 37 2d 30 2e 31 34 30 30 [000000357-0.1400]
/// 0080:  30 30 30 30 30 35 39 47 50 53 44 41 54 41 2d 2d [0000059GPSDATA--]
/// ```
///
/// @perl Image::ExifTool::QuickTime::ProcessKenwoodTrailer
pub fn process_kenwood_trailer(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // current file position is 8 bytes into the 14 C's, so test the next 6:
    if raf.read(14) != b"CCCCCCCCCCCCCC" {
        return 0;
    }
    et.verbose_dir("Kenwood trailer", None, None);
    if !et.options.extract_embedded.truthy() {
        et.warn_minor("Use the ExtractEmbedded option to extract timed GPSData from Kenwood trailer", 3);
        return 1;
    }
    let date = rx!(r"^GPSDATA--(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})");
    loop {
        let data = raf.read(121);
        let Some(m) = date.captures(&data) else { break };
        found_something(et, table, &Sv::Undef, &Sv::Undef);
        let t = |i: usize| m.text(i);
        et.handle_tag(table, "GPSDateTime", format!("{}:{}:{} {}:{}:{}", t(1), t(2), t(3), t(4), t(5), t(6)));
        let mut acc = Vec::new();
        for (i, tag) in ["GPSLatitude", "GPSLongitude", "GPSSpeed", "", "acc", "acc", "acc"].into_iter().enumerate() {
            let start = 9 + 14 + 14 * i;
            let missing = start > data.len();
            if missing {
                perl::warn("substr outside of string\n");
            }
            if tag.is_empty() {
                continue; // (unknown)
            }
            if missing {
                num::warn_undef_var("$val", "substitution (s///)");
                num::warn_undef_var("$val", "pattern match (m//)");
                continue;
            }
            let mut val = data.substr(start as i64, 14);
            let mut negative = false;
            if let Some(b @ (b'N' | b'S' | b'E' | b'W')) = val.first() {
                negative = matches!(b, b'S' | b'W');
                val = val.slice(1..);
            }
            if !rx!(r"^[-+]?\d+\.\d+$").is_match(&val) {
                continue;
            }
            let val = Sv::from(val);
            if tag == "acc" {
                acc.push(val);
            } else {
                et.handle_tag(table, tag, if negative { num::neg(&val) } else { val });
            }
        }
        if acc.len() == 3 {
            et.handle_tag(table, "Accelerometer", join(&acc));
        }
    }
    et.doc_num = Sv::Undef;
    1
}

/// Lengths of known TomTom records.
fn tomtom_record_len(kind: i64) -> Option<i64> {
    Some(match kind {
        0 => 12, // angular velocity (NC)
        1 => 4,  // ?
        2 => 12, // ?
        3 => 12, // accelerometer (NC)
        // (haven't seen a record 4 yet)
        5 => 92,   // GPS
        0xff => 4, // timecode
        _ => return None,
    })
}

/// Process TomTom Bandit Action Cam TTAD atom.
///
/// @perl Image::ExifTool::QuickTime::ProcessTTAD
pub fn process_ttad(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    /// Time code
    const TIME: i64 = 0xff;
    let data = dir.data();
    let end = dir.len();
    let mut pos = 76;
    if end < pos {
        return 0;
    }
    et.verbose_dir("TTAD", None, dir.dir_len);
    set_order(Order::Little);
    let extract_all = et.options.extract_embedded.truthy();
    let mut found = 0;
    let mut sample_time = 0;
    let mut resync = true;
    let mut skipped = 0;
    let mut warned = false;
    while pos < end {
        // get next record type
        let kind = get8u(&data, pos);
        pos += 1;
        // resync if necessary by skipping data until next timecode record
        if resync && kind != TIME {
            skipped += 1;
            if skipped > 0x100 {
                et.warn_minor("Unrecognized or bad TTAD data", 1);
                break;
            }
            continue;
        }
        let Some(len) = tomtom_record_len(kind) else {
            // skip unknown records
            if !warned {
                et.warn_minor(format!("Unknown TTAD record type {kind}"), 1);
            }
            resync = true;
            warned = true;
            skipped += 1;
            continue;
        };
        if pos + len > end {
            break;
        }
        if kind == TIME {
            let time = get32u(&data, pos);
            // validate timecode if skipping unknown data
            if resync {
                if time < sample_time || time > sample_time + 250 {
                    skipped += 1;
                    continue;
                }
                resync = false;
                skipped = 0;
            }
            pos += len;
            sample_time = time;
            continue;
        }
        if !extract_all {
            // only extract one of each type without -ee option
            if found & (1 << kind) != 0 {
                pos += len;
                continue;
            }
            found |= 1 << kind;
        }
        tomtom_record(et, &data, pos, kind, sample_time as f64 / 1000.0, table);
        // without -ee, stop after we find types 0,3,5 (ie. bitmask 0x29)
        if !extract_all && found & 0x29 == 0x29 {
            ee_warn(et);
            break;
        }
        pos += len;
    }
    set_order(Order::Big);
    et.doc_num = Sv::Undef;
    1
}

/// One TomTom record (but not a time code) at a time in seconds.
fn tomtom_record(et: &mut ExifTool, data: &[u8], pos: i64, kind: i64, time: f64, table: Table) {
    let unknown = et.unknown() != 0;
    let time = Sv::Num(time);
    let double = |i: i64| get_double(data, pos + i);
    match kind {
        0 | 3 => {
            // (these are both just educated guesses - PH)
            found_something(et, table, &time, &Sv::Undef);
            let vals = [0, 4, 8].map(|i| Sv::Num(get32s(data, pos + i) as f64 / 1000.0));
            et.handle_tag(table, if kind == 0 { "AngularVelocity" } else { "Accelerometer" }, join(&vals));
        }
        5 => {
            // example records unpacked with 'dVddddVddddv*'
            // datetime                 ? spd  ele    lat        lon       ? trk   ?     ?      ?      ? ? ? ?     ? ?
            // 2019:03:05 07:52:58.999Z 3 0.02 242    48.0254203 7.8497567 0 45.69 13.34 17.218 17.218 0 0 0 32760 5 0
            // 2019:03:05 07:52:59.999Z 3 0.14 242    48.0254203 7.8497567 0 45.7  12.96 15.662 15.662 0 0 0 32760 5 0
            // 2019:03:05 07:53:00.999Z 3 0.67 243.78 48.0254584 7.8497907 0 50.93  9.16 10.84  10.84  0 0 0 32760 5 0
            // (I think "5" may be the number of satellites.  seen: 5,6,7 - PH)
            found_something(et, table, &time, &Sv::Undef);
            let date = convert_unix_time(&double(0).into(), false, Some(3));
            et.handle_tag(table, "GPSDateTime", [&date[..], b"Z"].concat());
            et.handle_tag(table, "GPSLatitude", double(0x1c));
            et.handle_tag(table, "GPSLongitude", double(0x24));
            et.handle_tag(table, "GPSAltitude", double(0x14));
            et.handle_tag(table, "GPSSpeed", double(0x0c) * MPS_TO_KPH);
            et.handle_tag(table, "GPSTrack", double(0x30));
            if unknown {
                et.handle_tag(table, "Unknown03", join(&[0x38, 0x40, 0x48].map(|i| Sv::Num(double(i)))));
            }
        }
        // as yet unknown:
        // 1 - int32s[1]? (values around 98k)
        // 2 - int32s[3] (values like "806 8124 4323" -- probably something * 1000 again)
        _ if unknown => {
            found_something(et, table, &time, &Sv::Undef);
            let count = if kind == 1 { 1 } else { 3 };
            let vals: Vec<Sv> = (0..count).map(|i| Sv::Int(get32s(data, pos + 4 * i))).collect();
            et.handle_tag(table, format!("Unknown0{kind}"), join(&vals));
        }
        _ => {}
    }
}

/// Length of the last record and the magic number at the end of an Insta360 trailer.
const INSTA360_FOOTER: i64 = 78;

/// Extract information from Insta360 trailer (INSV, INSP and MP4 files) or 'inst' box.
///
/// `dir` is optional, for returning trailer info. It has `offset` from end of trailer to end of
/// file or `DirEnd` absolute end of trailer.
///
/// Notes: There looks to be some useful information by telemetry-parser, but
/// the code is cryptic:  <https://github.com/AdrianEddy/telemetry-parser>
///
/// @perl Image::ExifTool::QuickTime::ProcessInsta360
pub fn process_insta360(et: &mut ExifTool, dir: Option<&mut DirInfo>) -> i64 {
    let Some(raf) = et.raf.clone() else { return 0 };
    let mut offset = dir.as_ref().and_then(|d| d.offset).unwrap_or(0);
    if let Some(end) = dir.as_ref().map(|d| d.get("DirEnd")).filter(Sv::truthy) {
        raf.seek(0, 2);
        offset = raf.tell() - end.to_int();
    }
    if !raf.seek(-INSTA360_FOOTER - offset, 2) {
        return 0;
    }
    let Some(footer) = raf.read_exact(INSTA360_FOOTER) else { return 0 };
    // check magic number
    if !footer.ends_with(b"8db42d694ccc418790edff439fe026bf") {
        return 0;
    }
    let trail_end = raf.tell();
    let trailer_len = le32(&footer, 38);
    if trailer_len > trail_end {
        et.warn("Bad Insta360 trailer size");
        return 0;
    }
    if let Some(dir) = dir {
        dir.dir_len = Some(trailer_len);
        dir.data_pos = Some(trail_end - trailer_len);
        if let Some(out) = &dir.out_file {
            if et.w.del_group.contains_key(&b"Insta360"[..]) {
                et.w.changed += 1;
                return 1;
            }
            // just copy the trailer when writing
            let copied = raf.seek(trail_end - trailer_len, 0)
                && raf.read_exact(trailer_len).is_some_and(|data| out.write(&data));
            return copied.into();
        }
        if et.verbose() != 0 || et.is_dump() {
            et.dump_trailer(dir);
        }
    }
    if !et.options.extract_embedded.truthy() {
        // can arrive here when reading Insta360 trailer on JPEG image (INSP file)
        et.warn_minor("Use ExtractEmbedded option to extract timed metadata from Insta360 trailer", 3);
        return 1;
    }
    et.set_group0 = Some("Trailer".into());
    et.set_group1 = Some("Insta360".into());
    set_order(Order::Little);
    insta360_records(et, &raf, Insta360 { offset, trail_end, trailer_len }, footer);
    et.doc_num = Sv::Undef;
    set_order(Order::Big);
    et.set_group0 = None;
    et.set_group1 = None;
    1
}

/// Where the Insta360 trailer is.
struct Insta360 {
    /// Distance from the end of the trailer to the end of the file.
    offset: i64,
    trail_end: i64,
    trailer_len: i64,
}

/// Loop through all records in the trailer, from last to first.
fn insta360_records(et: &mut ExifTool, raf: &Raf, trailer: Insta360, mut footer: PStr) {
    let Insta360 { offset, trail_end, trailer_len } = trailer;
    // directory table with the location of the records, and the current position in it
    let mut directory: Option<(PStr, i64)> = None;
    // position relative to end of trailer (avoids using large offsets for files > 2 GB)
    let mut end_pos = -INSTA360_FOOTER;
    loop {
        let (id, len) = (le16(&footer, 0), le32(&footer, 2));
        end_pos -= len;
        if end_pos + trailer_len < 0 || !raf.seek(end_pos - offset, 2) {
            return;
        }
        if et.verbose() != 0 {
            let pos = trail_end + end_pos;
            et.vprint(0, format!("Insta360 Record 0x{id:x} (offset 0x{pos:x}, {len} bytes):\n"));
        }
        let Some((data, rec_len)) = insta360_data(et, raf, id, len, end_pos - offset) else { return };
        if rec_len != 0 {
            insta360_record(et, id, &data, rec_len);
        } else if id == 0x101 {
            insta360_maker_notes(et, &data);
        } else if id == 0 {
            if data.is_empty() {
                return;
            }
            // example directory table for record locations from Insta360AcePro MP4 video:
            //  vv vv                         - record ID
            //        vv vv vv vv             - record size
            //                    vv vv vv vv - offset from start of footer
            //  00 00 00 00 00 00 00 00 00 00
            //  01 01 82 04 00 00 1b 45 62 00
            //  02 00 28 46 05 00 ed fe 5c 00
            //  03 00 40 aa 24 00 ed fe 34 00
            //  04 00 00 c1 01 00 ed fe 30 00
            //  [...]
            if directory.is_none() && data != b"0" {
                directory = Some((data, 0));
            }
        }
        // step through directory table instead of sequential scanning if possible
        if let Some((table, pos)) = &mut directory {
            let Some(next) = next_insta360_record(table, pos, trailer_len) else { return };
            end_pos = next;
        } else {
            end_pos -= 6; // step back to previous record
            if end_pos + trailer_len < 0 {
                return;
            }
        }
        // seek to start of next footer
        if !raf.seek(end_pos - offset, 2) {
            return;
        }
        let Some(next) = raf.read_exact(6) else { return };
        footer = next;
    }
}

/// End of the next record in the directory table, relative to the end of the trailer.
fn next_insta360_record(table: &[u8], pos: &mut i64, trailer_len: i64) -> Option<i64> {
    while *pos + 10 <= table.len() as i64 {
        let (id, size, offset) = (le16(table, *pos), le32(table, *pos + 2), le32(table, *pos + 6));
        *pos += 10;
        if id != 0 && size != 0 && offset + size < trailer_len {
            return Some(offset + size - trailer_len);
        }
    }
    None
}

/// Read the data of an Insta360 record. Also returns the length of each entry in it, or 0 for
/// records without a known format.
fn insta360_data(et: &mut ExifTool, raf: &Raf, id: i64, mut len: i64, pos: i64) -> Option<(PStr, i64)> {
    // data lengths for each INSV/INSP record type
    let rec_len = match id {
        // PreviewImage (any size) (a duplicate of PreviewImage in APP2 of INSP files)
        0x200 => len,
        // accelerometer (could be either 20 or 56 bytes):
        // 1. 56 byte records
        // 0000: 4a f7 02 00 00 00 00 00 00 00 00 00 00 1e e7 3f [J..............?]
        // 0010: 00 00 00 00 00 b2 ef bf 00 00 00 00 00 70 c1 bf [.............p..]
        // 0020: 00 00 00 e0 91 5c 8c bf 00 00 00 20 8f ff 87 bf [.....\..... ....]
        // 0030: 00 00 00 00 88 7f c9 bf
        // 2. 20 byte records
        // 0000: c1 d8 d9 0b 00 00 00 00 f5 83 14 80 df 7f fe 7f [................]
        // 0010: fe 7f 01 80
        0x300 if len % 20 != 0 && len % 56 == 0 => 56,
        0x300 if len % 56 != 0 && len % 20 == 0 => 20,
        0x300 => {
            let first = raf.read_exact(20);
            if !raf.seek(pos, 2) {
                return None;
            }
            first.map_or(0, |d| if &d[16..19] == b"\0\0\0" { 56 } else { 20 })
        }
        0x400 => 16, // exposure (ref 6)
        0x600 => 8,  // timestamps (ref 6)
        0x700 => 53, // GPS
        // 0x900 => 48,    // ? (Insta360 X3)
        // 0xa00 => 5?,    // ? (Insta360 ONE RS)
        // 0xb00 => 10,    // ? (Insta360 X3)
        // 0xd00 => 10,    // ? (Insta360 Ace Pro)
        // 0x1200 ?        // ? (Insta360 Ace Pro)
        // 0x1600 ?        // ? (?)
        _ => 0,
    };
    // limit the default amount of data we read for some record types
    // (to avoid running out of memory)
    const MAX_RECORDS: i64 = 20000; // maximum of 20000 accelerometer records
    if id == 0x300 && rec_len != 0 && len > MAX_RECORDS * rec_len {
        let msg =
            format!("Insta360 accelerometer data is huge. Processing only the first {MAX_RECORDS} records");
        if et.warn_minor(msg, 2) {
            len = MAX_RECORDS * rec_len;
        }
    }
    let data = raf.read(len);
    if data.len() as i64 != len {
        return None;
    }
    if et.verbose() > 2 {
        et.verbose_dump(&data, DumpOpts::default());
    }
    Some((data, rec_len))
}

/// Time in milliseconds as seconds.
fn seconds(data: &[u8], pos: usize) -> PStr {
    psprintf!("%.3f", get64u(data, pos) as u64 as f64 / 1000.0)
}

/// An Insta360 record with a known format.
fn insta360_record(et: &mut ExifTool, id: i64, data: &PStr, rec_len: i64) {
    let table = stream_table();
    let len = data.len();
    let size = rec_len as usize;
    if !len.is_multiple_of(size) && id != 0x700 {
        // (have seen one 0x700 record which was expected format but not multiple of 53 bytes)
        et.warn(format!("Unexpected Insta360 record 0x{id:x} length"));
        return;
    }
    match id {
        0x200 => insta360_preview(et, data, rec_len),
        0x300 => {
            for pos in (0..len).step_by(size) {
                et.next_doc();
                let vals: Vec<Sv> = if size == 56 {
                    (1..=6).map(|i| Sv::Num(get_double(data, pos + 8 * i))).collect()
                } else {
                    (4..10).map(|i| Sv::Num((le16(data, pos + 2 * i) - 0x8000) as f64 / 1000.0)).collect()
                };
                et.handle_tag(table, "TimeCode", seconds(data, pos));
                et.handle_tag(table, "Accelerometer", join(&vals[..3])); // (NC)
                et.handle_tag(table, "AngularVelocity", join(&vals[3..])); // (NC)
            }
        }
        0x400 => {
            for pos in (0..len).step_by(size) {
                et.next_doc();
                et.handle_tag(table, "TimeCode", seconds(data, pos));
                et.handle_tag(table, "ExposureTime", get_double(data, pos + 8)); //6
            }
        }
        0x600 => {
            for pos in (0..len).step_by(size) {
                et.next_doc();
                et.handle_tag(table, "VideoTimeStamp", seconds(data, pos)); //6
            }
        }
        0x700 => {
            for rec in data.chunks_exact(size) {
                if !insta360_gps(et, rec, table) {
                    break;
                }
            }
        }
        _ => {}
    }
}

/// There are 4 types of record 0x200:
///
/// 1. JPEG preview (starts with ff d8 ff e1)
/// 2. TIFF preview (starts with 01 00 00 00, then record length)
/// 3. Unknown 1 (starts with 00 00 00 01)
/// 4. Unknown 2 (starts with 00 00 01 34)
fn insta360_preview(et: &mut ExifTool, data: &PStr, rec_len: i64) {
    if data.starts_with(b"\xff\xd8\xff") {
        et.found_tag("PreviewImage", data.clone());
    } else if rx!(r"^\x01\0\0\0(.{4})\x01"; "s").is_match(data) && le32(data, 4) == rec_len {
        let (width, height) = (le32(data, 16), le32(data, 20));
        // build the TIFF image (could the 1 at byte 9 be the SamplesPerPixel?)
        let header = make_tiff_header(width, height, 1, 8, None, None);
        et.found_tag("PreviewTIFF", [&header[..], &data.substr(40, i64::MAX)].concat());
    }
}

/// A GPS record of an Insta360 trailer. False if it isn't valid.
fn insta360_gps(et: &mut ExifTool, rec: &[u8], table: Table) -> bool {
    let (status, north, east) = (rec[10], rec[19], rec[28]);
    // (quick validation)
    // (odd, but I've seen "O" instead of "W".  Perhaps
    //  when the language is french? ie. "Ouest"?)
    if !matches!(north, b'N' | b'S') || !matches!(east, b'E' | b'W' | b'O') {
        if status == b'V' {
            return true; // void fixes don't have N/S E/W
        }
        et.warn("Unrecognized INSV GPS format");
        return false;
    }
    if status != b'A' {
        return true; // (ignore void fixes)
    }
    et.next_doc();
    let [lat, lon, speed, track, altitude] = [11, 20, 29, 37, 45].map(|i: usize| get_double(rec, i));
    // (abs just in case it was already signed)
    let signed = |val: Sv, negative: bool| if negative { num::neg(&num::abs(&val)) } else { val };
    let ms = match le16(rec, 8) {
        0 => String::new(),
        n => format!(".{n:03}").trim_end_matches('0').to_owned(),
    };
    let time = convert_unix_time(&le32(rec, 0).into(), false, None);
    et.handle_tag(table, "GPSDateTime", [&time[..], ms.as_bytes(), b"Z"].concat());
    et.handle_tag(table, "GPSLatitude", signed(lat.into(), north == b'S'));
    et.handle_tag(table, "GPSLongitude", signed(lon.into(), east != b'E'));
    et.handle_tag(table, "GPSSpeed", speed * MPS_TO_KPH);
    et.handle_tag(table, "GPSTrack", track);
    et.handle_tag(table, "GPSAltitude", altitude);
    if et.unknown() != 0 {
        et.handle_tag(table, "Unknown02", le32(rec, 4));
    }
    true
}

/// Information about the camera: up to 4 entries with an ID, a length and a string.
fn insta360_maker_notes(et: &mut ExifTool, data: &PStr) {
    let table = tag_table("QuickTime::INSV_MakerNotes");
    let mut pos = 0;
    for _ in 0..4 {
        let (Some(id), Some(len)) = (data.get(pos), data.get(pos + 1)) else { break };
        let end = pos + 2 + usize::from(*len);
        if end > data.len() {
            break;
        }
        et.handle_tag(table, i64::from(*id), data.slice(pos + 2..end));
        pos = end;
    }
}
