// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `RIFF.pm`: AVI, WAV and WebP files, and some other files made of RIFF chunks.

use crate::engine::binary::{get32s, get32u, get64u_sv, get8u, le32, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::{TagId, TagInfo};
use crate::engine::ExifTool;
use crate::perl::eval::Vars;
use crate::perl::regex::split_words;
use crate::perl::{num, PStr, Sv};
use crate::{pdata, psprintf, rx};

crate::subs! { "Image::ExifTool::RIFF" =>
    Process ProcessRIFF = |et, dir, _| process_riff(et, dir);
    Process ProcessChunks = process_chunks;
    Process ProcessStreamData = process_stream_data;
    Process ProcessSGLT = process_sglt;
    Process ProcessSLLT = process_sllt;
    Process ProcessLucas = process_lucas;
    Val ConvertRIFFDate = |_, a| a.first().map_or(Sv::Undef, |v| convert_riff_date(&v.to_pstr()).into());
    Val ConvertTimecode = |_, a| convert_timecode(&a.first().cloned().unwrap_or_default()).into();
    Val CalcDuration = |et, a| calc_duration(et, a.get(1..).unwrap_or_default());
}

// @perl Image::ExifTool::RIFF::AUTOLOAD (not needed)

/// Convert RIFF date to EXIF format.
///
/// @perl Image::ExifTool::RIFF::ConvertRIFFDate
fn convert_riff_date(val: &PStr) -> PStr {
    let part = split_words(val);
    if let [_, month, day, time, year, ..] = &part[..] {
        let mut name = month.to_ascii_lowercase();
        if let Some(c) = name.first_mut() {
            c.make_ascii_uppercase();
        }
        if let Some(mon) = pdata!("RIFF.pm/monthNum").lookup(&name) {
            // the standard AVI date format (eg. "Mon Mar 10 15:04:43 2003")
            return psprintf!("%.4d:%.2d:%.2d %s", year, mon.to_int(), day, time);
        }
    }
    if let Some(m) = rx!(r"(\d{4})/\s*(\d+)/\s*(\d+)/?\s+(\d+):\s*(\d+)\s*(P?)").captures(val) {
        // but the Casio QV-3EX writes dates like "2001/ 1/27  1:42PM",
        // and the Casio EX-Z30 writes "2005/11/28/ 09:19"... doh!
        let hour = m.int(4) + if m[6].is_empty() { 0 } else { 12 };
        return psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:00", m.pstr(1), m.pstr(2), m.pstr(3), hour, m.pstr(5));
    }
    if let Some(m) = rx!(r"(\d{4})[-/](\d+)[-/](\d+)\s+(\d+:\d+:\d+)").captures(val) {
        // the Konica KD500Z writes "2002-12-16  15:35:01\0\0"
        return [&m[1], b":", &m[2], b":", &m[3], b" ", &m[4]].concat().into();
    }
    val.clone()
}

/// Print time given in seconds.
///
/// @perl Image::ExifTool::RIFF::ConvertTimecode
fn convert_timecode(val: &Sv) -> PStr {
    let mut val = val.to_num();
    let mut hr = (val / 3600.0).trunc();
    val -= hr * 3600.0;
    let mut min = (val / 60.0).trunc();
    val -= min * 60.0;
    let mut ss = psprintf!("%05.2f", val);
    if Sv::Str(ss.clone()).to_num() >= 60.0 {
        // handle round-off problems
        ss = "00.00".into();
        min += 1.0;
        if min >= 60.0 {
            min -= 60.0;
            hr += 1.0;
        }
    }
    psprintf!("%d:%.2d:%s", hr, min, ss)
}

/// Calculate duration of RIFF in seconds, given `RIFF:FrameRate` and `FrameCount`,
/// `VideoFrameRate` and `VideoFrameCount`. Sums duration of all sub-documents (concatenated
/// AVI files).
///
/// @perl Image::ExifTool::RIFF::CalcDuration
fn calc_duration(et: &mut ExifTool, val: &[Sv]) -> Sv {
    const TAGS: [&str; 4] = ["FrameRate", "FrameCount", "VideoFrameRate", "VideoFrameCount"];
    let mut val: Vec<Sv> = (0..4).map(|i| val.get(i).cloned().unwrap_or_default()).collect();
    // available keys for each tag
    let keys = TAGS.map(|tag| {
        let name = |i| if i == 0 { PStr::from(tag) } else { PStr::from(format!("{tag} ({i})")) };
        let exists = |k: &PStr| et.value.get(k).is_some_and(Sv::is_defined);
        (0..).map(name).take_while(exists).collect::<Vec<_>>()
    });
    let mut total = Sv::Int(0);
    for doc in 1.. {
        // this is annoying.  Apparently (although I couldn't verify this), FrameCount
        // in the RIFF header includes multiple video tracks if they exist (eg. with the
        // FujiFilm REAL 3D AVI's), but the video stream information isn't reliable for
        // some cameras (eg. Olympus FE models), so use the video stream information
        // only if the RIFF header duration is 2 to 3 times longer
        // (also see https://github.com/exiftool/exiftool/issues/371)
        let ratio = |a: &Sv, b: &Sv| if b.truthy() { num::div(a, b) } else { None };
        let mut duration = ratio(&val[1], &val[0]);
        if let (true, Some(d)) = (val[3].truthy(), ratio(&val[3], &val[2])) {
            let rat = num::div(&duration.clone().unwrap_or_default(), &d).unwrap_or_default().to_num();
            if rat > 1.9 && rat < 3.1 {
                duration = Some(d);
            }
        }
        if let Some(d) = duration {
            total = num::add(&total, &d);
        }
        if doc > et.doc_count {
            break;
        }
        // get tag values for next sub-document
        for (i, keys) in keys.iter().enumerate() {
            // find key for tag in this sub-document (tags 0 and 1 also in RIFF group)
            let group = if i < 2 { format!("Doc{doc}:RIFF") } else { format!("Doc{doc}") };
            let key = et.group_matches(group.as_bytes(), keys).into_iter().next();
            val[i] = key.and_then(|k| et.value.get(&k).cloned()).unwrap_or_default();
        }
        if val[0].is_undef() || val[1].is_undef() {
            break; // (Require'd tags)
        }
    }
    total
}

/// Process stream data. Returns 1 on success.
///
/// @perl Image::ExifTool::RIFF::ProcessStreamData
fn process_stream_data(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let (start, size) = (dir.start(), dir.len());
    if size < 4 {
        return 0;
    }
    et.verbose_dir(dir.name(), Some(0), Some(size));
    let tag = data.substr(start, 4);
    let info = et.get_tag_info(table, &tag).or_else(|| et.get_tag_info(table, "unknown"));
    let Some(info) = info else { return 1 };
    let Some(sub) = info.sub_dir() else {
        let p = Parms { data_pos: dir.data_pos, tag_info: Some(info), ..Parms::at(&data, start, size) };
        et.handle_tag_with(table, &tag, Sv::Undef, p);
        return 1;
    };
    // (the start is always a number in this table)
    let offset = sub.start.as_ref().map_or(0, |e| Sv::from(&e.src).to_int());
    let shift = dir.pos() + start + offset;
    let mut sub_dir = DirInfo {
        data_pos: Some(dir.pos() - shift),
        base: Some(dir.base() + shift),
        data_len: dir.data_len,
        dir_start: Some(start + offset),
        dir_len: Some(size - offset),
        dir_name: sub.dir_name.clone(),
        parent: dir.dir_name.clone(),
        ..DirInfo::from_data(data)
    };
    if offset == 0 {
        // allow processing of 2nd directory at the same address
        let addr = sub_dir.start() + sub_dir.pos() + sub_dir.base();
        et.processed.remove(&addr);
    }
    if let Some(t) = sub.tag_table.as_ref().and_then(get_tag_table) {
        et.process_directory(&mut sub_dir, t);
    }
    1
}

/// Make tag information for unknown tag.
///
/// @perl Image::ExifTool::RIFF::MakeTagInfo
fn make_tag_info(table: Table, tag: &PStr) {
    let special = |b: &u8| !(0x20..0x7f).contains(b);
    let name = if tag.iter().filter(|b| special(b)).count() > 2 {
        // print in hex if tag is numerical
        format!("0x{:04x}", tag.iter().take(4).fold(0u32, |n, b| n << 8 | u32::from(*b)))
    } else {
        tag.iter().map(|b| if special(b) { format!("x{b:02x}") } else { char::from(*b).into() }).collect()
    };
    let info = TagInfo::new(format!("Unknown_{name}"));
    info.set_description(format!("Unknown {name}"));
    info.set_unknown(1);
    info.set_binary(1);
    add_tag_to_table(table, tag, info, false);
}

/// Process RIFF chunks. Returns 1 on success.
///
/// @perl Image::ExifTool::RIFF::ProcessChunks
fn process_chunks(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut start = dir.start();
    let end = start + dir.len();
    let base = dir.base();
    let make_unknown = et.options.verbose.truthy() || et.options.unknown.truthy();
    let mut charset = et.options.charset_riff.clone();
    if !charset.truthy() {
        let page = et.get("CodePage");
        if page.truthy() {
            charset = page;
        } else if charset.str_eq("0") {
            charset = Sv::str("Latin");
        }
    }
    et.verbose_dir(dir.name(), Some(0), Some(dir.len()));

    while start + 8 < end {
        let mut tag = data.substr(start, 4);
        let mut len = get32u(&data, start + 4);
        // end processing on null tag (70Mai SkipInfoLE)
        if len == 0 && tag == b"\0\0\0\0" {
            break;
        }
        start += 8;
        if start + len > end {
            et.warn([b"Bad ", &tag[..], b" chunk"].concat());
            return 0;
        }
        if tag == b"LIST" && len >= 4 {
            tag = [b"LIST_", &data.substr(start, 4)[..]].concat().into();
            len -= 4;
            start += 4;
        }
        let mut shift = 0;
        let mut val = Sv::Undef;
        if let Some(info) = et.get_tag_info(table, &tag) {
            if let Some(sub) = info.sub_dir() {
                // adjust base if necessary (needed for Ricoh maker notes)
                if let Some(expr) = &sub.base {
                    // different than your average Base eval...
                    // here we use an absolute $start address
                    let mut vars = Vars::new();
                    vars.set("start", start + base);
                    vars.set("base", base);
                    shift = et.eval_int(expr, &mut vars) - base;
                }
            } else if !info.binary() {
                let format = info.format().filter(PStr::truthy).or_else(|| table.format());
                if format.is_some_and(|f| f == "string") {
                    let mut text = data.substr(start, len).trim_nulls(); // remove trailing nulls from strings
                    // decode if necessary
                    if charset.truthy() {
                        text = et.decode(&text, &charset.to_text());
                    }
                    val = Sv::Str(text);
                }
            }
        } else if make_unknown {
            make_tag_info(table, &tag);
        }
        let p = Parms {
            data_pos: Some(dir.pos() - shift),
            base: Some(base + shift),
            addr: Some(base + shift + start),
            ..Parms::at(&data, start, len)
        };
        et.handle_tag_with(table, &tag, val, p);
        start += len + (len & 1); // must account for padding if odd number of bytes
    }
    1
}

/// Store samples of timed metadata in the RIFF group, as sub-documents. `f` returns false
/// when there are no more samples.
fn process_samples(et: &mut ExifTool, mut f: impl FnMut(&mut ExifTool) -> bool) {
    et.set_group0 = Some("RIFF".into());
    et.set_group1 = Some("RIFF".into());
    while f(et) {}
    et.set_group0 = None;
    et.set_group1 = None;
    et.doc_num = Sv::Int(0);
}

/// Process records of some length. Only the first one is read without the ExtractEmbedded
/// option.
fn process_records(et: &mut ExifTool, data: &PStr, len: usize, what: &str, f: impl Fn(&mut ExifTool, &[u8])) {
    let all = et.options.extract_embedded.truthy();
    let mut records = data.chunks_exact(len);
    process_samples(et, |et| {
        let Some(record) = records.next() else { return false };
        et.next_doc();
        f(et, record);
        if !all {
            et.warn_minor(format!("Use ExtractEmbedded option to extract {what}"), 3);
        }
        all
    });
}

/// Process BikeBro SGLT chunk (accelerometer data) (ref PH).
///
/// @perl Image::ExifTool::RIFF::ProcessSGLT
fn process_sglt(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // example accelerometer record:
    // 0           1  2  3           4  5           6  7
    // 00 00 00 24 02 00 00 01 17 04 00 00 00 00 00 00 00 00 9b 02
    // frame------ ?? Xs X---------- Ys Y---------- Zs Z----------
    process_records(et, &dir.data(), 20, "all accelerometer data", |et, rec| {
        use crate::engine::binary::be32;
        let axis = |pos: usize| {
            let sign = if get8u(rec, pos) != 0 { -1 } else { 1 };
            Sv::Num((be32(rec, pos + 1) * sign) as f64 / 1e5)
        };
        et.handle_tag(table, "FrameNumber", be32(rec, 0));
        et.handle_tag(table, "Accelerometer", Sv::join(" ", &[axis(5), axis(10), axis(15)]));
    });
    0
}

/// Process BikeBro SLLT chunk (GPS information) (ref PH). Returns 1 on success.
///
/// @perl Image::ExifTool::RIFF::ProcessSLLT
fn process_sllt(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // example GPS record:
    // 0           1  2     3           4     5           6     7     8  9  10 11    12 13 14 15
    // 00 00 00 17 01 00 00 03 fa 21 ec 00 35 01 6e c0 06 00 08 00 62 10 0b 1b 07 e2 03 0e 57 4e
    // frame------ ?? lonDD lonDDDDDDDD latDD latDDDDDDDD alt-- spd-- hr mn sc yr--- mn dy EW NS
    process_records(et, &dir.data(), 30, "timed GPS", |et, rec| {
        use crate::engine::binary::{be16, be32};
        // - is byte 4 perhaps GPSStatus? (only seen 1, or perhaps record type 1=GPS, 2=acc?)
        let byte = |i: usize| get8u(rec, i);
        let time = psprintf!(
            "%.4d:%.2d:%.2d %.2d:%.2d:%.2dZ",
            be16(rec, 24), byte(26), byte(27), byte(21), byte(22), byte(23)
        );
        let degrees = |pos: usize, negative: bool| {
            let fraction = Sv::Num(be32(rec, pos + 2) as f64 / 1e8);
            num::mul(&num::add(&Sv::Int(be16(rec, pos)), &fraction), &Sv::Int(if negative { -1 } else { 1 }))
        };
        et.handle_tag(table, "FrameNumber", be32(rec, 0));
        et.handle_tag(table, "GPSDateTime", time);
        et.handle_tag(table, "GPSLatitude", degrees(11, rec.get(29) == Some(&b'S')));
        et.handle_tag(table, "GPSLongitude", degrees(5, rec.get(28) == Some(&b'W')));
        et.handle_tag(table, "GPSAltitude", be16(rec, 17));
        et.handle_tag(table, "GPSSpeed", be16(rec, 19));
        et.handle_tag(table, "GPSSpeedRef", "K");
    });
    1
}

/// Lengths of the records in Lucas GPS information (not including 4-byte ID).
const LUCAS_ACC_LEN: i64 = 24;
const LUCAS_GPS_LEN: i64 = 48;

/// Process Lucas streaming GPS information (Lucas LK-7900 Ace) (ref PH). Returns 1 on
/// success.
///
/// @perl Image::ExifTool::RIFF::ProcessLucas
fn process_lucas(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    if !et.options.extract_embedded.truthy() {
        et.warn_minor("Use ExtractEmbedded option to extract timed GPS", 3);
        return 1;
    }
    let data = dir.data();
    let data_len = data.len() as i64;
    let mut fix = LucasFix::default();
    let mut from = 0;
    process_samples(et, |et| {
        let Some(m) = rx!(r"(0GDA|0GPS)").captures_at(&data, from) else { return false };
        let is_gps = &m[1] == b"0GPS";
        let mut pos = m.end() as i64;
        let rec_len = if is_gps { LUCAS_GPS_LEN } else { LUCAS_ACC_LEN };
        if pos + rec_len > data_len {
            et.warn(format!("Truncated {} record", m.text(1)));
            return false;
        }
        et.next_doc();
        // records start with int64u sample date/time in ms since 1970
        let time = num::div(&get64u_sv(&data, pos), &Sv::Int(1000)).unwrap_or_default();
        et.handle_tag(table, "SampleDateTime", time);
        if is_gps {
            let len = get32u(&data, pos + 8);
            if pos + rec_len + len > data_len {
                et.warn("Truncated 0GPS record");
                return false;
            }
            fix.read(et, table, &data.substr(pos + rec_len, len));
            pos += len;
        } else {
            // this is an accelerometer (0GDA) record
            // record has 4 more int32s values (the last is always 57 or 58 --
            // maybe related to sample time in ms? -- not extracted)
            let acc = [8, 12, 16].map(|i| Sv::Num(get32s(&data, pos + i) as f64 / 256.0));
            et.handle_tag(table, "Accelerometer", Sv::join(" ", &acc));
        }
        from = (pos + rec_len) as usize;
        true
    });
    1
}

/// GPS fix collected from several NMEA-like sentences of a Lucas dashcam.
#[derive(Default)]
struct LucasFix {
    date: Sv,
    lat: Sv,
    lon: Sv,
    speed: Sv,
    alt: Sv,
    satellites: Sv,
    dop: Sv,
}

impl LucasFix {
    /// Read the sentences of a record, and store each fix.
    fn read(&mut self, et: &mut ExifTool, table: Table, buff: &PStr) {
        for m in rx!(r"\$(GC|GA),(\d+),").captures_iter(buff) {
            let is_gc = &m[1] == b"GC";
            let end = if is_gc { self.read_gc(buff, m.end()) } else { self.read_ga(buff, m.end()) };
            // look ahead to next NMEA-like sentence, and store the fix
            // now only if the next sentence is not at the same time
            // (the search begins at the start, so it is successful, if this sentence is invalid)
            // (NOTE: ExifTool also searches the following data for another sentence at the same
            // time, but this doesn't work: it compares the type of the sentence with the time)
            let same_time = rx!(r"\$(?:GC|GA),(\d+),").captures_iter(&buff.slice(end..)).any(|n| n[1] == m[2]);
            if !same_time {
                self.store(et, table, &m.pstr(2));
            }
        }
    }

    /// Read a "$GC" sentence from its date. Returns the end of the match, or 0 if there is
    /// none.
    fn read_gc(&mut self, buff: &PStr, pos: usize) -> usize {
        //     time   date   dist    ? sat dop alt  A
        // $GC,052350,180914,0000955,1,08,1.1,0017,,A*45\x0d\x0a\0
        let Some(m) = rx!(r"\G(\d+),\d*,\d*,(\d+),([-\d.]+),(\d+),\d*,A").captures_at(buff, pos) else { return 0 };
        self.date = m.pstr(1).into();
        self.satellites = m.pstr(2).into();
        self.dop = m.pstr(3).into();
        self.alt = m.pstr(4).into();
        m.end()
    }

    /// Read a "$GA" sentence from its status.
    fn read_ga(&mut self, buff: &PStr, pos: usize) -> usize {
        //     time   A lat       lon        spd N W
        // $GA,052351,A,0949.6626,07635.4439,049,N,E,*4C\x0d\x0a\0
        let Some(m) = rx!(r"\GA,([\d.]+),([\d.]+),(\d+),([NS]),([EW])").captures_at(buff, pos) else { return 0 };
        // lat/long are in DDDMM.MMMM format
        let degrees = |val: PStr, negative: bool| {
            let (val, hundred) = (Sv::Str(val), Sv::Int(100));
            let deg = num::int(&num::div(&val, &hundred).unwrap_or_default());
            let min = num::sub(&val, &num::mul(&deg, &hundred));
            let val = num::add(&deg, &num::div(&min, &Sv::Int(60)).unwrap_or_default());
            if negative { num::mul(&val, &Sv::Int(-1)) } else { val }
        };
        self.lat = degrees(m.pstr(1), &m[4] == b"S");
        self.lon = degrees(m.pstr(2), &m[5] == b"W");
        self.speed = m.pstr(3).into();
        m.end()
    }

    fn store(&mut self, et: &mut ExifTool, table: Table, time: &PStr) {
        let digits = rx!(r"(\d{2})(\d{2})(\d{2})");
        let time = digits
            .replace(time, |m| [&m[1], b":", &m[2], b":", &m[3], b"Z"].concat().into())
            .unwrap_or_else(|| time.clone());
        if self.date.truthy() {
            let date = self.date.to_pstr();
            let date = digits
                .replace(&date, |m| [b"20", &m[3], b":", &m[2], b":", &m[1]].concat().into())
                .unwrap_or(date);
            et.handle_tag(table, "GPSDateTime", [&date[..], b" ", &time[..]].concat());
            self.date = date.into();
        } else {
            et.handle_tag(table, "GPSTimeStamp", time);
        }
        if self.lat.is_defined() {
            et.handle_tag(table, "GPSLatitude", std::mem::take(&mut self.lat));
            et.handle_tag(table, "GPSLongitude", self.lon.clone());
            et.handle_tag(table, "GPSSpeed", self.speed.clone());
        }
        if self.alt.is_defined() {
            et.handle_tag(table, "GPSAltitude", std::mem::take(&mut self.alt));
            et.handle_tag(table, "GPSSatellites", self.satellites.clone());
            et.handle_tag(table, "GPSDOP", self.dop.clone());
        }
    }
}

/// Read the header of a file: the type of the file ("WAV"), its first bytes, and the
/// position of the RIFF header. The file is positioned after the header.
fn read_header(raf: &Raf) -> Option<(Sv, PStr, i64)> {
    let types = pdata!("RIFF.pm/riffType");
    let file_type = |id: &[u8]| types.lookup(id).map_or(Sv::Undef, |n| n.to_sv());
    let buff = raf.read_exact(12)?;
    if buff.starts_with(b"RIFF") || buff.starts_with(b"RF64") {
        return Some((file_type(&buff[8..12]), buff, 0));
    }
    // minimal support for a few obscure lossless audio formats...
    if !rx!(r"^(LA0[234]|OFR |LPAC|wvpk)").is_match(&buff) {
        return None;
    }
    let more = raf.read(1024);
    if more.is_empty() {
        return None;
    }
    let ty = file_type(&buff[..4]);
    let buff = PStr::from([&buff[..], &more[..]].concat());
    let end = rx!(r"WAVE(.{4})?(junk|fmt )"; "s").captures(&buff)?.end() as i64;
    raf.seek(end - 4, 0).then_some((ty, buff, end - 16))
}

/// A length or position as a Perl number: it is a floating point number if it doesn't fit into
/// an unsigned integer. (Only the size of the 'data' chunk may be that large.)
fn number(n: i128) -> Sv {
    u64::try_from(n).map_or_else(|_| i64::try_from(n).map_or(Sv::Num(n as f64), Sv::Int), Sv::uint)
}

/// The largest possible file position instead of a larger number.
fn limited(n: i128) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Offset for seeking, as Perl converts it: large numbers become negative, so seeking goes
/// backwards.
fn offset(n: i128) -> i64 {
    u64::try_from(n).map_or(-1, |n| n as i64)
}

/// What to do after reading a chunk.
enum Next {
    /// Go on with the next chunk.
    Chunk,
    /// The file is corrupted: skip the movie data if we are in it, or stop.
    Error,
    /// Stop reading: `true` if there was an error.
    Stop(bool),
}

/// State while reading the chunks of a file.
struct Reader {
    raf: Raf,
    table: Table,
    file_type: Sv,
    /// Position of the RIFF header, added to the positions of all data.
    base: i64,
    pos: i128,
    /// End of the RIFF data according to the header.
    riff_end: i128,
    /// End of the movie data while its chunks are being read.
    movie_end: Option<i64>,
    /// Set after going back in the file because of an invalid length.
    went_back: bool,
}

impl Reader {
    /// Seek to the end of the movie data after there was a problem parsing it. Returns
    /// `None` to go on, or whether there was an error.
    fn skip_movie(&mut self, et: &mut ExifTool) -> Option<bool> {
        let Some(end) = self.movie_end.take() else { return Some(true) };
        if end > 0x7fffffff {
            if !et.options.large_file_support.truthy() {
                et.warn("Possibly corrupt LIST_movi data");
                et.warn("Stopped parsing at large LIST_movi chunk (LargeFileSupport not set)");
                return Some(false);
            }
            if et.options.large_file_support.str_eq("2") {
                et.warn("Processing large chunk (LargeFileSupport is 2)");
            }
        }
        let ok = if et.options.validate.truthy() {
            // (must actually try to read something after seeking to detect error)
            self.raf.seek(end - 1, 0) && self.raf.read(1).len() == 1
        } else {
            self.raf.seek(end, 0)
        };
        if !ok {
            return Some(true);
        }
        self.pos = end.into();
        et.warn("Possibly corrupt LIST_movi data");
        None
    }

    /// Read the next chunk.
    fn read_chunk(&mut self, et: &mut ExifTool) -> Next {
        let validate = et.options.validate.truthy();
        let embedded = et.options.extract_embedded.truthy();
        if let Some(end) = self.movie_end.map(i128::from) {
            if self.pos > end {
                return Next::Error; // error if we parsed past the end of the movie data
            }
            if self.pos == end {
                self.movie_end = None; // parsed all movie data
            }
        }
        let head = self.raf.read(8);
        if head.len() < 8 {
            if self.movie_end.is_some() {
                return Next::Error;
            }
            if validate && self.pos != self.riff_end {
                et.warn(format!("Incorrect RIFF chunk size {} vs. {}", number(self.pos), number(self.riff_end)));
            }
            return Next::Stop(!head.is_empty());
        }
        self.pos += 8;
        let mut tag = head.slice(..4);
        let mut len = i128::from(le32(&head, 4));
        // tweak WEBP type if this is an extended WebP
        if tag == b"VP8X" {
            if self.file_type.is_undef() {
                num::warn_undef_var("$type", "string eq");
            }
            if self.file_type.str_eq("WEBP") {
                et.override_file_type("Extended WEBP", None, Some("webp"));
            }
        }
        // special case: construct new tag name from specific LIST type
        if tag == b"LIST" {
            let Some(ty) = self.raf.read_exact(4) else { return Next::Error };
            self.pos += 4;
            tag = [b"LIST_", &ty[..]].concat().into();
            len -= 4; // already read 4 bytes (the LIST type)
        } else if tag == b"data" {
            let size64 = et.get("DataSize64");
            if len == 0xffffffff && size64.truthy() {
                len = i128::from(size64.to_int() as u64);
            }
            let total = num::add(&et.get("RIFFDataLen"), &number(len));
            et.set("RIFFDataLen", total);
        }
        et.vprint(0, [b"RIFF '", &tag[..], format!("' chunk ({len} bytes of data):\n").as_bytes()].concat());
        if len <= 0 {
            if self.movie_end.is_some() {
                return Next::Error;
            }
            if len < 0 {
                et.warn("Invalid chunk length");
            } else if tag == b"\0\0\0\0" {
                // avoid reading through corupted files filled with nulls because it takes forever
                et.warn("Encountered empty null chunk. Processing aborted");
            } else {
                return Next::Chunk;
            }
            return Next::Stop(false);
        }
        // stop when we hit the audio data or AVI index or AVI movie data
        // --> no more because Adobe Bridge stores XMP after this!!
        // (so now we only do this on the FastScan option)
        let is_movie = tag == b"LIST_movi";
        if et.options.fast_scan.truthy() && (tag == b"data" || tag == b"idx1" || is_movie && !embedded) {
            et.vprint(0, "(end of parsing)\n");
            return Next::Stop(false);
        }
        // RIFF chunks are padded to an even number of bytes
        let padded_len = len + (len & 1);
        // change name of stream txts data depending on the Codec
        if let ([a @ b'0'..=b'9', b @ b'0'..=b'9', b't', b'x'], true) = (&tag[..], embedded) {
            let codec = et.get("RIFFStreamCodec").at(usize::from((a - b'0') * 10 + (b - b'0')));
            let codec = if codec.truthy() { codec.to_pstr() } else { "Unknown".into() };
            tag = [b"tx_", &codec[..]].concat().into();
            if !self.table.contains(&tag) {
                tag = "tx_Unknown".into();
            }
            et.next_doc();
        }
        let known = self.table.is_true(&TagId::from(&tag));
        if known || (et.options.verbose.truthy() || et.options.unknown.truthy()) && !is_data(&tag) {
            if !self.process_chunk(et, &tag, limited(len), limited(padded_len), known) {
                return Next::Error;
            }
        } else if tag == b"RIFF" {
            if validate && self.pos - 8 != self.riff_end {
                et.warn("Incorrect RIFF chunk size");
            }
            self.riff_end += padded_len + 8;
            // don't read into RIFF chunk (eg. concatenated video file)
            if self.raf.read(4).len() != 4 {
                return Next::Error; // (skip RIFF type word)
            }
            self.pos += 4;
            // extract information from remaining file as an embedded file
            et.next_doc();
            return Next::Chunk; // (must not increment the position)
        } else {
            let start = self.raf.tell();
            // do hash if required
            let hash = et.image_hash.is_some() && is_image_data(&tag);
            if hash {
                let what = [b"'", &tag[..], b"' chunk"].concat();
                let what = String::from_utf8_lossy(&what);
                et.image_data_hash(&self.raf, Some(limited(padded_len)), Some(&what), false);
            }
            if is_movie && embedded {
                if hash && !self.raf.seek(start, 0) {
                    return Next::Error;
                }
                // save end-of-movie offset so we can seek there if we get errors parsing the movie data
                self.movie_end = Some(self.raf.tell() + limited(padded_len));
                return Next::Chunk; // parse into movi chunk
            }
            if !hash {
                if let Some(next) = self.skip_chunk(et, &tag, len, padded_len) {
                    return next;
                }
            }
        }
        self.pos += padded_len;
        Next::Chunk
    }

    /// Process the data of a chunk. Returns false if there isn't enough data.
    fn process_chunk(&mut self, et: &mut ExifTool, tag: &PStr, len: i64, padded_len: i64, known: bool) -> bool {
        let buff = self.raf.read(padded_len);
        let size = buff.len() as i64;
        if size < len {
            return false;
        }
        if size != padded_len {
            et.warn([b"No padding on odd-sized ", &tag[..], b" chunk"].concat());
        }
        if is_image_data(tag) {
            if let Some(hash) = &mut et.image_hash {
                hash.add(&buff);
                let what = format!("' chunk, {padded_len} bytes)\n");
                let text = [et.indent.as_bytes(), b"(ImageDataHash: '", &tag[..], what.as_bytes()].concat();
                et.vprint(0, text);
            }
        }
        if !known {
            make_tag_info(self.table, tag);
        }
        let entry = self.table.entry(tag);
        let group = entry.as_ref().and_then(|e| e.single()).and_then(|t| t.str("SetGroups")).filter(PStr::truthy);
        if group.is_some() {
            et.set_group0 = group.clone();
            et.set_group1 = group.clone();
        }
        let base = limited(self.pos).saturating_add(self.base);
        let p = Parms { data_pos: Some(0), base: Some(base), ..Parms::at(&buff, 0, len) };
        et.handle_tag_with(self.table, tag, Sv::Str(buff), p);
        if group.is_some() {
            et.set_group0 = None;
            et.set_group1 = None;
        }
        if et.options.extract_embedded.truthy() {
            et.doc_num = Sv::Undef;
        }
        true
    }

    /// Skip the data of a chunk. Returns what to do if this isn't possible.
    fn skip_chunk(&mut self, et: &mut ExifTool, tag: &PStr, len: i128, padded_len: i128) -> Option<Next> {
        if len > 0x7fffffff {
            if !et.options.large_file_support.truthy() {
                let mut name = String::new();
                for b in tag.iter() {
                    match b {
                        0x20..0x7f => name.push(char::from(*b)),
                        _ => name.push_str(&format!("\\x{b:02x}")),
                    }
                }
                et.warn(format!("Stopped parsing at large {name} chunk (LargeFileSupport not set)"));
                return Some(Next::Stop(false));
            }
            if et.options.large_file_support.str_eq("2") {
                et.warn("Processing large chunk (LargeFileSupport is 2)");
            }
        }
        if offset(padded_len) < 0 && std::mem::replace(&mut self.went_back, true) {
            return Some(Next::Error); // (ExifTool may read the same chunks again and again)
        }
        let ok = if et.options.validate.truthy() {
            // (must actually try to read something after seeking to detect error)
            let last = if padded_len > u64::MAX.into() { padded_len } else { padded_len - 1 };
            self.raf.seek(offset(last), 1) && self.raf.read(1).len() == 1
        } else {
            self.raf.seek(offset(padded_len), 1)
        };
        (!ok).then_some(Next::Error)
    }
}

/// Chunks with image or audio data that isn't shown in verbose output.
/// (in LIST_movi chunk: ##db = uncompressed DIB, ##dc = compressed DIB, ##wb = audio data)
fn is_data(tag: &[u8]) -> bool {
    match tag {
        b"data" | b"idx1" | b"LIST_movi" | b"RIFF" => true,
        [b'0'..=b'9', b'0'..=b'9', kind @ ..] => matches!(kind, b"db" | b"dc" | b"wb"),
        _ => false,
    }
}

/// RIFF chunks containing image data (to include in ImageDataHash digest).
fn is_image_data(tag: &[u8]) -> bool {
    pdata!("RIFF.pm/isImageData").contains(tag)
}

/// Extract information from a RIFF file. Returns 1 on success, 0 if this wasn't a valid RIFF
/// file.
///
/// @perl Image::ExifTool::RIFF::ProcessRIFF
pub fn process_riff(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid RIFF file
    let Some((file_type, buff, base)) = read_header(&raf) else { return 0 };
    if et.options.fast_scan.truthy() {
        raf.set_no_buffer(true); // disable buffering in FastScan mode
    }
    let name = file_type.to_text();
    let mime = pdata!("RIFF.pm/riffMimeType").lookup(&name).map(|n| n.text());
    et.set_file_type_to(file_type.is_defined().then_some(&name[..]), mime, None);
    if buff.starts_with(b"RF64") {
        if let Some(v) = et.value.get_mut(&b"FileType"[..]).filter(|v| v.truthy()) {
            *v = Sv::from(format!("{} (RF64)", v.to_text()));
        }
    }
    et.set("RIFFStreamType", ""); // initialize stream type
    et.set("RIFFStreamCodec", Sv::list(Vec::new())); // initialize codec array
    set_byte_order("II");
    let riff_end = le32(&buff, 4) + 8;
    let mut reader = Reader {
        raf,
        table: table("RIFF::Main"),
        file_type,
        base,
        pos: 12,
        riff_end: (riff_end + (riff_end & 1)).into(), // (account for padding)
        movie_end: None,
        went_back: false,
    };
    // Read chunks in RIFF image
    let err = loop {
        match reader.read_chunk(et) {
            Next::Chunk => {}
            Next::Error => {
                if let Some(err) = reader.skip_movie(et) {
                    break err;
                }
            }
            Next::Stop(err) => break err,
        }
    };
    et.doc_num = Sv::Undef;
    if err {
        et.warn("Error reading RIFF file (corrupted?)");
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        let conv = |s: &str| convert_riff_date(&s.into()).to_text().into_owned();
        assert_eq!(conv("Mon Mar 10 15:04:43 2003"), "2003:03:10 15:04:43");
        assert_eq!(conv("MON mAR 1 1:2:3 99\n\0"), "0099:03:01 1:2:3");
        assert_eq!(conv("2001/ 1/27  1:42PM"), "2001:01:27 13:42:00");
        assert_eq!(conv("2005/11/28/ 09:19"), "2005:11:28 09:19:00");
        assert_eq!(conv("2002-12-16  15:35:01\0\0"), "2002:12:16 15:35:01");
        assert_eq!(conv("2002/12/16 15:35:01"), "2002:12:16 15:35:00");
        assert_eq!(conv("Mon Foo 10 15:04:43 2003"), "Mon Foo 10 15:04:43 2003");
        assert_eq!(conv(""), "");
    }

    #[test]
    fn times() {
        let conv = |v: f64| convert_timecode(&Sv::Num(v)).to_text().into_owned();
        assert_eq!(conv(0.0), "0:00:00.00");
        assert_eq!(conv(3661.5), "1:01:01.50");
        assert_eq!(conv(59.999), "0:01:00.00");
        assert_eq!(conv(3599.996), "1:00:00.00");
        assert_eq!(conv(7199.995), "1:59:59.99");
        assert_eq!(conv(172800.0), "48:00:00.00");
    }
}
