// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `M2TS.pm`: MPEG-2 transport streams, as in AVCHD videos and those of dashcams.
//!
//! PES = Packetized Elementary Stream, PAT = Program Association Table, PMT = Program Map
//! Table, PCR = Program Clock Reference, PID = Packet Identifier

mod gps;

use super::h264::parse_h264_video;
use super::ligo_gps::process_ligo_gps;
use super::misb::parse_misb;
use super::mpeg::{parse_mpeg_audio, parse_mpeg_audio_video};
use crate::engine::binary::{be32, get16u, get32u, get8u, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{require, table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::num::{fmt_num, warn_undef_var};
use crate::perl::sprintf::sprintf;
use crate::perl::PStr;
use crate::{outf, pdata, rx};
use std::collections::{BTreeMap, HashMap};

crate::subs! { "Image::ExifTool::M2TS" =>
    Process ProcessM2TS = |et, dir, _| process_m2ts(et, dir);
}

/// PIDs that may contain GPS info of dashcams.
const GPS_PIDS: [i64; 4] = [
    0x0300, // Novatek INNOVV, DOD_LS600W
    0x01e4, // vsys a6l dashcam
    0x0e1b, // Jomise T860S-GM dashcam GPS
    0x0e1a, // Jomise T860S-GM dashcam accelerometer
];

/// Type of streams with GPS info that aren't in the program map.
const UNREGISTERED: i64 = -1;

/// Extract information from an AC-3 audio stream.
///
/// Reference: http://www.atsc.org/standards/a_52b.pdf
///
/// @perl Image::ExifTool::M2TS::ParseAC3Audio
fn parse_ac3_audio(et: &mut ExifTool, data: &[u8]) {
    let Some(m) = rx!(r"\x0b\x77..(.)"; "s").captures(data) else { return };
    let sample_rate = m.get(1).map_or(0, |b| get8u(b, 0)) >> 6;
    et.handle_tag(table("M2TS::AC3"), "AudioSampleRate", sample_rate);
}

/// Extract information from an AC-3 stream descriptor. This information is duplicated in the
/// audio stream, but it is somewhat easier to extract it from the descriptor instead.
///
/// @perl Image::ExifTool::M2TS::ParseAC3Descriptor
fn parse_ac3_descriptor(et: &mut ExifTool, data: &[u8]) {
    let &[_, v1, v2, ..] = data else { return };
    let ac3 = table("M2TS::AC3");
    et.handle_tag(ac3, "AudioBitrate", i64::from(v1 >> 2));
    et.handle_tag(ac3, "SurroundMode", i64::from(v1 & 0x03));
    et.handle_tag(ac3, "AudioChannels", i64::from((v2 >> 1) & 0x0f));
    // don't (yet) decode any more (language codes, etc)
}

/// Parse the data of a stream. Returns whether we want to parse more of these, or `None` if
/// it can't be parsed yet because we don't know the type (the program map may be later in
/// the file).
///
/// @perl Image::ExifTool::M2TS::ParsePID
fn parse_stream(et: &mut ExifTool, pid: i64, kind: Option<i64>, name: &str, data: &PStr) -> Option<bool> {
    let kind = kind?;
    if et.verbose() > 1 {
        outf!(et.options.text_out, "Parsing stream 0x{pid:04x} ({name}) {} bytes\n", data.len());
        et.verbose_dump(data, DumpOpts::default());
    }
    Some(match kind {
        // MPEG-1/MPEG-2 Video
        0x01 | 0x02 => {
            require("Image::ExifTool::MPEG");
            !parse_mpeg_audio_video(et, data)
        }
        // MPEG-1/MPEG-2 Audio
        0x03 | 0x04 => {
            require("Image::ExifTool::MPEG");
            !parse_mpeg_audio(et, data, false)
        }
        // LIGOGPSINFO etc.
        0x06 if pid == 0x0300 => gps::parse_private_data(et, data),
        // H.264 Video
        0x1b => {
            require("Image::ExifTool::H264");
            let more = parse_h264_video(et, data);
            // force parsing additional H264 frames with ExtractEmbedded option
            if et.options.extract_embedded.truthy() {
                return Some(true);
            }
            if !et.options.validate.truthy() {
                et.warn_minor("The ExtractEmbedded option may find more tags in the video data", 7);
            }
            more
        }
        0x81 | 0x87 | 0x91 => {
            parse_ac3_audio(et, data);
            false
        }
        0x06 | 0x15 => parse_metadata(et, data),
        ..=UNREGISTERED => gps::parse_dashcam(et, pid, data),
        _ => false,
    })
}

/// Parse packetized metadata. Returns true if we want to parse more of these.
fn parse_metadata(et: &mut ExifTool, data: &PStr) -> bool {
    // look for MISB code, possibly starting after 5-byte header
    let is_misb = |start| data.get(start..).is_some_and(|d| d.starts_with(b"\x06\x0e\x2b\x34"));
    let Some(start) = [5, 0].into_iter().find(|n| is_misb(*n)) else { return false };
    let found = parse_misb(et, data, table("MISB::Main"), start as i64);
    if !et.options.extract_embedded.truthy() {
        // extract from only the first packet unless ExtractEmbedded is used
        et.warn_minor("Use the ExtractEmbedded option to extract all timed metadata", 7);
        return false;
    }
    // read past unknown packets if ExtractEmbedded > 2
    found || et.options.extract_embedded.to_num() > 2.0
}

/// Find the first of four packets in a row: returns its position and the length of the
/// timecode in front of each packet.
fn find_packets(data: &[u8]) -> Option<(i64, i64)> {
    let is_sync = |pos: i64, step: i64| (0..4).all(|i| data.get((pos + i * step) as usize) == Some(&0x47));
    (0..192).find_map(|pos| {
        if is_sync(pos, 192) {
            // handle the case where all 4 of the first timecodes contained 0x47 in the same location
            let skip = (1..=4).rev().find(|n| is_sync(pos + n, 192)).unwrap_or(0);
            return Some((pos + skip, 4));
        }
        is_sync(pos, 188).then_some((pos, 0))
    })
}

/// What we know about the packets with one PID.
#[derive(Default)]
struct Stream {
    name: Option<String>,
    /// Stream type.
    kind: Option<i64>,
    /// True for a program map.
    is_map: bool,
    /// Whether we are done with this PID. (`Some(false)`: we never parse it.)
    done: Option<bool>,
    /// Data from the packets, until there is enough for parsing it.
    data: Option<Vec<u8>>,
    /// True if we read `data` from the start of a section.
    from_start: bool,
    /// Full length of the section in `data`.
    section_len: Option<i64>,
    /// Packet length from the PES header.
    packet_len: Option<i64>,
}

/// How to go on after a packet.
#[derive(PartialEq)]
enum Next {
    /// Go on with the next packet.
    Packet,
    /// Same, and we don't need any more packets with this PID.
    Done,
    /// Stop reading packets.
    Stop,
}

/// Search for the last PCR, going backwards from the end of the file.
struct BackScan {
    /// Start of the data in the buffer, relative to the end of the file.
    pos: i64,
    /// How far back we will go.
    limit: i64,
}

/// State of reading a transport stream.
struct Parser<'a> {
    et: &'a mut ExifTool,
    table: Table,
    verbose: i64,
    raf: Raf,
    buff: PStr,
    /// End of the current packet in the buffer.
    end: i64,
    /// True if we have read to the end of the file.
    eof: bool,
    packet_len: i64,
    timecode_len: i64,
    streams: HashMap<i64, Stream>,
    /// PIDs that we still need to parse. False if we found some, but still want more.
    needed: BTreeMap<i64, bool>,
    start_time: Option<i64>,
    end_time: Option<i64>,
    /// Last time found when reading forwards, used if there is none in all remaining packets.
    forward_time: Option<i64>,
    back: Option<BackScan>,
}

/// Extract information from an M2TS file.
///
/// @perl Image::ExifTool::M2TS::ProcessM2TS
fn process_m2ts(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read enough to guarantee 4 full packets
    let Some(head) = raf.read_exact(768) else { return 0 };
    let Some((start, timecode_len)) = find_packets(&head) else { return 0 };
    // (add a packet if all or part of first timecode was missing)
    let start = (start - timecode_len).rem_euclid(192);
    let packet_len = 188 + timecode_len;
    raf.seek(start, 0); // rewind to start
    let buff = raf.read(64 * packet_len);
    if (buff.len() as i64) < packet_len * 4 {
        return 0; // require at least 4 packets
    }
    // (use M2T instead of M2TS just as an indicator that there is no timecode)
    et.set_file_type_to(Some(if timecode_len != 0 { "M2TS" } else { "M2T" }), None, None);
    if start != 0 {
        et.warn("File doesn't begin with the start of a packet");
    }
    set_byte_order("MM");
    let parser = Parser {
        table: table("M2TS::Main"),
        verbose: et.verbose(),
        et,
        raf,
        buff,
        end: 0,
        eof: false,
        packet_len,
        timecode_len,
        streams: known_streams(),
        needed: BTreeMap::from([(0, true)]),
        start_time: None,
        end_time: None,
        forward_time: None,
        back: None,
    };
    parser.parse_file();
    process_ligo_trailer(et, dir);
    1
}

/// Streams that don't depend on the program map. (We will add to this with entries from the
/// program map tables.)
fn known_streams() -> HashMap<i64, Stream> {
    let stream = |name: &str, done| Stream { name: Some(name.into()), done, ..Stream::default() };
    HashMap::from([
        (0, stream("Program Association Table", None)),
        (1, stream("Conditional Access Table", Some(false))),
        (2, stream("Transport Stream Description Table", Some(false))),
        (0x1fff, stream("Null Packet", Some(false))),
    ])
}

/// Look for a LIGOGPSINFO trailer.
fn process_ligo_trailer(et: &mut ExifTool, dir: &DirInfo) {
    let Some(raf) = &dir.raf else { return };
    if !et.options.extract_embedded.truthy() || !raf.seek(-8, 2) {
        return;
    }
    let Some(footer) = raf.read_exact(8) else { return };
    if !(footer.starts_with(b"&&&&") || footer.starts_with(b"####")) {
        return;
    }
    let len = be32(&footer, 4);
    if len >= raf.tell() || !raf.seek(-len, 2) {
        return;
    }
    let Some(data) = raf.read_exact(len) else { return };
    let mut dir =
        DirInfo { data_pt: Some(data), dir_start: Some(8), dir_name: Some("LigoTrailer".into()), ..DirInfo::default() };
    process_ligo_gps(et, &mut dir, table("QuickTime::Stream"), false);
}

/// Descriptors of a program or a stream: their tags and data.
fn descriptors(data: &PStr, start: i64, len: i64) -> Vec<(i64, PStr)> {
    let mut list = Vec::new();
    let mut pos = 0;
    while pos < len - 2 {
        let tag = get8u(data, start + pos);
        let size = get8u(data, start + pos + 1);
        pos += 2;
        if pos + size > len {
            break;
        }
        list.push((tag, data.substr(start + pos, size)));
        pos += size;
    }
    list
}

/// Data of a descriptor in readable form.
fn escape(data: &[u8]) -> String {
    let char = |b: &u8| if (b' '..=b'~').contains(b) { char::from(*b).into() } else { format!("\\x{b:02x}") };
    data.iter().map(char).collect()
}

impl Parser<'_> {
    /// Read the packets, then finish what is left.
    fn parse_file(mut self) {
        // scan entire file for GPS programs if ExtractEmbedded option is 3 or higher
        // (some dashcams write these programs but don't include it in the PMT)
        if self.et.options.extract_embedded.to_num() > 2.0 {
            for pid in GPS_PIDS {
                self.needed.insert(pid, true);
                let stream = self.stream(pid);
                stream.kind = Some(UNREGISTERED);
                stream.name = Some("unregistered dashcam GPS".into());
            }
        }
        // parse packets from MPEG-2 Transport Stream
        while !self.needed.is_empty() || self.start_time.is_some() && self.start_backscan() {
            let Some(pos) = self.next_packet() else { break };
            let (pid, next) = self.parse_packet(pos);
            match next {
                Next::Packet => {}
                Next::Done => self.set_done(pid),
                Next::Stop => break,
            }
        }
        self.finish();
    }

    fn stream(&mut self, pid: i64) -> &mut Stream {
        self.streams.entry(pid).or_default()
    }

    /// We don't need any more packets with this PID.
    fn set_done(&mut self, pid: i64) {
        self.needed.remove(&pid);
        self.stream(pid).done = Some(true);
    }

    /// Position in the file of the end of the current packet.
    fn file_pos(&self) -> i64 {
        self.raf.tell() - self.buff.len() as i64 + self.end
    }

    /// Print a line of verbose output.
    fn print(&self, text: impl AsRef<[u8]>) {
        self.et.options.text_out.write(text.as_ref());
    }

    /// Reconfigure to seek backwards for the last PCR, if this hasn't been done yet. Returns
    /// false if we don't want to look for it.
    fn start_backscan(&mut self) -> bool {
        if self.back.is_some() {
            return true;
        }
        let last_time = self.end_time.take();
        if self.et.options.fast_scan.truthy() {
            return false;
        }
        if self.verbose != 0 {
            self.print("[Starting backscan for last PCR]\n");
        }
        // remember how far we got when reading forward through the file
        let forward_pos = self.file_pos();
        // determine the position of the last packet relative to the EOF
        if !self.raf.seek(0, 2) {
            return false;
        }
        let size = self.raf.tell();
        let pos = size / self.packet_len * self.packet_len - size;
        // set limit on how far back we will go
        let mut limit = forward_pos - size;
        // scan back a maximum of 512k (have seen last PCR at -276k)
        let max_packets = 512000 / self.packet_len;
        if max_packets < -limit / self.packet_len {
            limit = pos - max_packets * self.packet_len;
        } else {
            self.forward_time = last_time;
        }
        self.back = Some(BackScan { pos, limit });
        self.end = 0;
        true
    }

    /// Step to the next packet (or the previous one, if we are going backwards), and read more
    /// if necessary. Returns the position of the packet in the buffer.
    fn next_packet(&mut self) -> Option<i64> {
        let len = self.packet_len;
        let read_size = 64 * len;
        let mut pos = self.end;
        if let Some(back) = &mut self.back {
            if self.end_time.is_some() {
                return None;
            }
            pos -= 2 * len;
            if pos < 0 {
                // read another buffer from end of file
                let size = read_size.min(back.pos - back.limit);
                if size <= 0 {
                    return None;
                }
                back.pos -= size;
                if !self.raf.seek(back.pos, 2) {
                    return None;
                }
                self.buff = self.raf.read_exact(size)?;
                pos = size - len;
            }
        } else if pos + len > self.buff.len() as i64 {
            self.buff = self.raf.read(read_size);
            if (self.buff.len() as i64) < len {
                self.eof = true;
                return None;
            }
            pos = 0;
        }
        self.end = pos + len;
        (pos + self.timecode_len >= 0).then_some(pos)
    }

    /// Parse a packet. Returns its PID.
    fn parse_packet(&mut self, start: i64) -> (i64, Next) {
        // decode the packet prefix
        let mut pos = start + self.timecode_len;
        let prefix = be32(&self.buff, pos);
        let pid = (prefix & 0x001fff00) >> 8;
        // validate sync byte
        if prefix & 0xff000000 != 0x47000000 {
            if self.back.is_none() {
                self.et.warn("M2TS synchronization error");
            }
            return (pid, Next::Stop);
        }
        let payload_unit_start_indicator = prefix & 0x00400000 != 0;
        let adaptation_field_exists = prefix & 0x00000020 != 0;
        let payload_data_exists = prefix & 0x00000010 != 0;
        if self.verbose > 1 {
            self.print_packet(start, pid, payload_unit_start_indicator);
        }
        pos += 4;
        // handle adaptation field
        if adaptation_field_exists {
            let len = get8u(&self.buff, pos);
            pos += 1;
            if pos + len > self.end {
                self.et.warn("Invalid adaptation field length");
                return (pid, Next::Stop);
            }
            self.read_time(pos, len);
            pos += len;
        }
        // all done with this packet unless it carries a payload
        // or if we are just looking for the last timestamp
        if !payload_data_exists || self.back.is_some() {
            return (pid, Next::Packet);
        }
        // decode payload data
        let stream = self.stream(pid);
        let next = if pid == 0 || stream.is_map {
            self.parse_table(pid, pos, payload_unit_start_indicator)
        } else if stream.done.is_none() {
            self.parse_payload(pid, pos, payload_unit_start_indicator)
        } else {
            Next::Done
        };
        // delete from the lookup of PID's we still need to parse if we parsed a section with this PID
        (pid, if next == Next::Done && !self.needed.contains_key(&pid) { Next::Packet } else { next })
    }

    fn print_packet(&self, pos: i64, pid: i64, is_start: bool) {
        // (not an integer if the file doesn't begin with the start of a packet)
        let number = self.file_pos() as f64 / self.packet_len as f64 - 1.0;
        self.print(format!("Transport packet {}:\n", fmt_num(number)));
        let addr = number * self.packet_len as f64;
        let opts = DumpOpts {
            start: pos,
            len: Some(self.packet_len),
            addr: Some(addr as i64),
            fraction: addr.fract(),
            ..DumpOpts::default()
        };
        self.et.verbose_dump(&self.buff, opts);
        if self.timecode_len != 0 {
            self.print(format!("  Timecode:   0x{:04x}\n", get32u(&self.buff, pos)));
        }
        let name = match self.streams.get(&pid).and_then(|s| s.name.as_ref()) {
            Some(name) => format!("({name})"),
            None => "<not in Program Map Table!>".into(),
        };
        self.print(format!("  Packet ID:  0x{pid:04x} {name}\n"));
        self.print(format!("  Start Flag: {}\n", if is_start { "Yes" } else { "No" }));
    }

    /// Read the PCR value of an adaptation field for calculation of Duration.
    fn read_time(&mut self, pos: i64, len: i64) {
        if len <= 6 || get8u(&self.buff, pos) & 0x10 == 0 {
            return; // no PCR_flag
        }
        // combine 33-bit program_clock_reference_base and 9-bit extension
        let base = get32u(&self.buff, pos + 1);
        let ext = get16u(&self.buff, pos + 5);
        // ignore separate programs (PID's) and store just the
        // first and last timestamps found in the file (is this OK?)
        let time = 300 * (2 * base + (ext >> 15)) + (ext & 0x01ff);
        self.end_time = Some(time);
        self.start_time.get_or_insert(time);
    }

    /// Add data to an incomplete section. Returns the section if it is complete now.
    fn continue_section(&mut self, pid: i64, pos: i64) -> Option<PStr> {
        let stream = self.streams.get_mut(&pid)?;
        let section_len = stream.section_len?;
        let data = stream.data.get_or_insert_default();
        let more = section_len - data.len() as i64;
        // (`pos` should be relative to the packet here. As it isn't, this works only for the first
        // packet in the buffer. For others, data is added until there is too much.)
        let size = more.min(self.packet_len - pos);
        data.extend_from_slice(&self.buff.substr(pos, size));
        if size != more {
            return None;
        }
        stream.from_start = false;
        stream.section_len = None;
        stream.data.take().map(PStr::from)
    }

    /// Parse the program association table or a program map table.
    fn parse_table(&mut self, pid: i64, mut pos: i64, is_start: bool) -> Next {
        // must interpret pointer field if payload_unit_start_indicator is set
        let data = if is_start {
            // skip to start of section
            if pos >= self.buff.len() as i64 {
                warn_undef_var("$pointer_field", "addition (+)");
            }
            pos += 1 + get8u(&self.buff, pos);
            if pos >= self.end {
                self.et.warn("Bad pointer field");
                return Next::Stop;
            }
            let start = self.end - self.packet_len;
            pos -= start;
            self.buff.substr(start, self.packet_len)
        } else {
            // not the start of a section
            let Some(section) = self.continue_section(pid, pos) else { return Next::Packet };
            pos = 0;
            section
        };
        let len = data.len() as i64;
        if pos + 8 > len {
            self.et.warn("Truncated payload");
            return Next::Stop;
        }
        // validate table ID
        let table_id = get8u(&data, pos);
        let name = match pdata!("M2TS.pm/tableID").lookup_int(table_id) {
            Some(name) => format!("{} Table", name.text()),
            None => format!("Unknown (0x{table_id:x}) Table"),
        };
        if table_id != if pid != 0 { 0x02 } else { 0x00 } {
            if self.verbose > 1 {
                self.print(format!("  (skipping {name})\n"));
            }
            self.set_done(pid);
            return Next::Packet;
        }
        // validate section syntax indicator for parsed tables (PAT, PMT)
        if get8u(&data, pos + 1) & 0xc0 != 0x80 {
            self.et.warn(format!("Bad {name}"));
            return Next::Stop;
        }
        let section_length = get16u(&data, pos + 1) & 0x0fff;
        if section_length > 1021 {
            self.et.warn(format!("Invalid {name} length"));
            return Next::Stop;
        }
        if len < section_length + 3 {
            // (3 bytes for table_id + section_length)
            // must wait until we have the full section
            let stream = self.stream(pid);
            stream.data = Some(data.substr(pos, len).into_vec());
            stream.section_len = Some(section_length + 3);
            return Next::Packet;
        }
        let program_number = get16u(&data, pos + 3);
        if self.verbose > 1 {
            self.print(format!("  {name} length: {section_length}\n"));
            self.print(match pid {
                0 => format!("  Stream ID:  0x{program_number:x}\n"),
                _ => format!("  Program No: {program_number}\n"),
            });
            self.print(format!("  Section No: {}\n", get8u(&data, pos + 6)));
            self.print(format!("  Last Sect.: {}\n", get8u(&data, pos + 7)));
        }
        let end = pos + section_length + 3 - 4; // (don't read 4-byte CRC)
        pos += 8;
        if pid == 0 {
            self.parse_association_table(&data, pos, end);
        } else if let Err(message) = self.parse_map_table(pid, program_number, &data, pos, end) {
            self.et.warn(message);
            return Next::Stop;
        }
        Next::Done
    }

    /// Set the name of a stream, and print it.
    fn set_name(&mut self, pid: i64, name: String) {
        if self.verbose != 0 {
            self.print(format!("  PID(0x{pid:04x}) --> {name}\n"));
        }
        self.stream(pid).name = Some(name);
    }

    /// We want to parse the packets of this stream, unless this has been done already.
    fn set_needed(&mut self, pid: i64) {
        if self.stream(pid).done != Some(true) {
            self.needed.insert(pid, true);
        }
    }

    /// Decode PAT (Program Association Table).
    fn parse_association_table(&mut self, data: &PStr, mut pos: i64, end: i64) {
        while pos <= end - 4 {
            let program_number = get16u(data, pos);
            let program_map_pid = get16u(data, pos + 2) & 0x1fff;
            self.stream(program_map_pid).is_map = true; // save our PMT PID's
            self.set_needed(program_map_pid);
            self.set_name(program_map_pid, format!("Program {program_number} Map"));
            pos += 4;
        }
    }

    /// Decode PMT (Program Map Table). The error is a message if it is truncated.
    fn parse_map_table(
        &mut self,
        pid: i64,
        program_number: i64,
        data: &PStr,
        mut pos: i64,
        end: i64,
    ) -> Result<(), &'static str> {
        let len = data.len() as i64;
        if pos + 4 > len {
            return Err("Truncated PMT");
        }
        let pcr_pid = get16u(data, pos) & 0x1fff;
        let program_info_length = get16u(data, pos + 2) & 0x0fff;
        self.set_name(pcr_pid, format!("Program {program_number} Clock Reference"));
        pos += 4;
        if pos + program_info_length > len {
            return Err("Truncated program info");
        }
        // dump program information descriptors if verbose
        if self.verbose > 1 {
            for (tag, desc) in descriptors(data, pos, program_info_length) {
                // (the text is part of the format in this case)
                let format = format!("    Program Descriptor: Type=0x%.2x \"{}\"\n", escape(&desc));
                self.print(sprintf(format.as_bytes(), &[tag.into()]));
            }
        }
        pos += program_info_length; // skip descriptors (for now)
        while pos <= end - 5 {
            let stream_type = get8u(data, pos);
            let elementary_pid = get16u(data, pos + 1) & 0x1fff;
            let es_info_length = get16u(data, pos + 3) & 0x0fff;
            self.add_stream(elementary_pid, program_number, stream_type);
            pos += 5;
            if pos + es_info_length > len {
                self.et.warn("Truncated ES info");
                break;
            }
            // parse elementary stream descriptors
            for (tag, desc) in descriptors(data, pos, es_info_length) {
                // interested in any stream with a 'KLVA' descriptor
                if desc == "KLVA" {
                    self.set_needed(elementary_pid);
                }
                if self.verbose > 1 {
                    self.print(format!("    ES Descriptor: Type=0x{tag:02x} \"{}\"\n", escape(&desc)));
                }
                // parse type-specific descriptor information (once)
                if tag == 0x81 && self.stream(pid).done != Some(true) {
                    parse_ac3_descriptor(self.et, &desc);
                }
            }
            pos += es_info_length;
        }
        Ok(())
    }

    /// Add an elementary stream of a program.
    fn add_stream(&mut self, pid: i64, program_number: i64, stream_type: i64) {
        let name = match pdata!("M2TS.pm/streamType").lookup_int(stream_type) {
            Some(name) => name.text(),
            None if stream_type < 0x7f => "Reserved",
            None => "Private",
        };
        let name = format!("Program {program_number} {name} (0x{stream_type:02x})");
        let known = self.stream(pid).name.is_some();
        // we want to parse all Audio and Video streams
        let kind = [("Audio", "AudioStreamType"), ("Video", "VideoStreamType")]
            .into_iter()
            .filter_map(|(kind, tag)| name.find(kind).map(|i| (i, tag)))
            .min();
        self.set_name(pid, name);
        if let Some((_, tag)) = kind {
            if !known {
                self.et.handle_tag(self.table, tag, stream_type);
            }
            self.set_needed(pid);
        }
        self.stream(pid).kind = Some(stream_type);
    }

    /// Parse the data collected for a stream (see [`parse_stream`]).
    fn parse_data(&mut self, pid: i64, data: &PStr) -> Option<bool> {
        let stream = self.streams.get(&pid)?;
        parse_stream(self.et, pid, stream.kind, stream.name.as_deref().unwrap_or(""), data)
    }

    /// Save data from the start of each elementary stream, and parse it when we have enough.
    fn parse_payload(&mut self, pid: i64, mut pos: i64, is_start: bool) -> Next {
        if is_start {
            if let Some(data) = self.stream(pid).data.take() {
                // we must have a whole section, so parse now
                self.stream(pid).from_start = false;
                if self.parse_data(pid, &data.into()) == Some(false) {
                    self.set_done(pid);
                    return Next::Packet;
                }
                // set flag indicating we found this PID but we still want more
                // (start fresh even if we couldn't process this PID yet)
                self.needed.insert(pid, false);
            }
            let Some((start, packet_len)) = self.parse_header(pos) else { return Next::Packet };
            pos = start;
            let data = self.buff.substr(pos, self.end - pos).into_vec();
            let stream = self.stream(pid);
            stream.data = Some(data);
            // set flag that we read this payload from the start
            stream.from_start = true;
            // save the packet length (where are the 8 extra bytes? - PH)
            stream.packet_len = Some(packet_len - 8).filter(|n| *n > 0);
        } else {
            // (vsys a6l dashcam GPS record doesn't have a start indicator)
            let more = self.buff.substr(pos, self.end - pos);
            let stream = self.stream(pid);
            if stream.data.is_none() && !GPS_PIDS.contains(&pid) {
                return Next::Packet;
            }
            // accumulate data for each elementary stream
            stream.data.get_or_insert_default().extend_from_slice(&more);
        }
        let stream = self.stream(pid);
        // save only the first 256 bytes of most streams, except for
        // unknown, H.264 or metadata streams where we save up to 1 kB
        let save_len = match stream.kind.unwrap_or(0) {
            0 | 0x1b => 1024,
            // use 1024 or actual size of metadata packet if smaller
            0x15 => stream.packet_len.map_or(1024, |n| n.min(1024)),
            _ => 256,
        };
        let from_start = stream.from_start;
        let Some(data) = stream.data.take_if(|d| d.len() as i64 >= save_len) else { return Next::Packet };
        let data = PStr::from(data);
        let Some(more) = self.parse_data(pid, &data) else {
            // wait for program map table (hopefully not too long)
            self.stream(pid).data = Some(data.into_vec());
            return Next::Packet;
        };
        self.stream(pid).from_start = false;
        // don't stop parsing if we weren't successful and may have missed the start
        if more || !from_start {
            self.needed.insert(pid, false); // parse more of these
        } else {
            self.set_done(pid);
        }
        Next::Packet
    }

    /// Check for a PES header. Returns the start of the data and the packet length.
    fn parse_header(&mut self, mut pos: i64) -> Option<(i64, i64)> {
        if pos + 6 > self.end {
            return None;
        }
        let start_code = get32u(&self.buff, pos);
        if start_code & 0xffffff00 != 0x00000100 {
            return None;
        }
        let stream_id = start_code & 0xff;
        let packet_length = get16u(&self.buff, pos + 4);
        if self.verbose > 1 {
            self.print(format!("  Stream ID:  0x{stream_id:02x}\n"));
            self.print(format!("  Packet Len: {packet_length}\n"));
        }
        pos += 6;
        if pdata!("M2TS.pm/noSyntax").lookup_int(stream_id).is_none() {
            if pos + 3 > self.end {
                return None;
            }
            // validate PES syntax
            if get8u(&self.buff, pos) & 0xc0 != 0x80 {
                self.et.warn("Bad PES syntax");
                return None;
            }
            // skip PES header
            pos += 3 + get8u(&self.buff, pos + 2);
            if pos >= self.end {
                return None;
            }
        }
        Some((pos, packet_length))
    }

    /// Save the duration, and parse what is left after the last packet.
    fn finish(mut self) {
        // calculate Duration if available
        if let (Some(start), Some(mut end)) = (self.start_time, self.end_time.or(self.forward_time)) {
            if start > end {
                end += 0x80000000 * 1200; // handle 33-bit wrap
            }
            self.et.handle_tag(self.table, "Duration", end - start);
        }
        if self.verbose != 0 {
            let mut missing: Vec<_> =
                self.needed.iter().filter(|(_, missing)| **missing).map(|(pid, _)| format!("0x{pid:02x}")).collect();
            missing.sort();
            if missing.is_empty() {
                let what = if self.eof { "of file" } else { "scan" };
                self.print(format!("End {what}.  All PID's parsed.\n"));
            } else {
                self.print(format!("End of file.  Missing PID(s): {}\n", missing.join(" ")));
            }
        }
        // parse any remaining partial PID streams
        let mut rest: Vec<_> = self.streams.iter().filter(|(_, s)| s.data.is_some()).map(|(pid, _)| *pid).collect();
        rest.sort_by_key(i64::to_string);
        for pid in rest {
            if let Some(data) = self.stream(pid).data.take() {
                self.parse_data(pid, &data.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Data with sync bytes at the given positions.
    fn sync(positions: impl IntoIterator<Item = usize>) -> Vec<u8> {
        let mut data = vec![0; 768];
        positions.into_iter().for_each(|i| data[i] = 0x47);
        data
    }

    #[test]
    fn first_packet() {
        assert_eq!(find_packets(&sync([4, 196, 388, 580])), Some((4, 4)));
        assert_eq!(find_packets(&sync([0, 188, 376, 564])), Some((0, 0)));
        assert_eq!(find_packets(&sync([0, 188, 376])), None);
        // sync byte in the timecodes as well
        let twice = [2, 4].into_iter().flat_map(|i| (0..4).map(move |n| i + 192 * n));
        assert_eq!(find_packets(&sync(twice)), Some((4, 4)));
        // a sync byte that is something else
        assert_eq!(find_packets(&sync([1, 11, 199, 387, 575])), Some((11, 0)));
    }

    #[test]
    fn stream_descriptors() {
        let data = PStr::from(b"\x05\x04KLVA\x81\x01%\x02\x09x");
        assert_eq!(descriptors(&data, 0, 12), [(5, "KLVA".into()), (0x81, "%".into())]);
        assert_eq!(escape(b"a\"\x00\x7f\xff~"), "a\"\\x00\\x7f\\xff~");
    }
}
