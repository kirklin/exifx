// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Ogg.pm`: Ogg container files with Vorbis, Theora, Opus or FLAC streams.

use super::{flac, id3};
use crate::engine::binary::{get32u, get8u, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, require};
use crate::engine::tag::TagId;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::outf;
use crate::perl::PStr;
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::Ogg" =>
    Process ProcessOGG = |et, dir, _| process_ogg(et, dir);
}

/// Maximum number of packets to scan from each stream in a file.
const MAX_PACKETS: i64 = 2;

/// Name of the codec and ID of the header in a packet: "Vorbis", 3.
fn packet_type(data: &[u8]) -> Option<(&'static str, TagId, i64)> {
    if let (Some(n), Some(name)) = (data.first(), data.get(1..7)) {
        match name {
            b"vorbis" => return Some(("Vorbis", TagId::from(*n), 7)),
            b"theora" => return Some(("Theora", TagId::from(*n), 7)),
            _ => {}
        }
    }
    match data.get(..8) {
        Some(id @ (b"OpusHead" | b"OpusTags")) => Some(("Opus", TagId::from(id), 8)),
        _ => None,
    }
}

/// Process Ogg packet. Returns 1 on success.
///
/// @perl Image::ExifTool::Ogg::ProcessPacket
fn process_packet(et: &mut ExifTool, data: PStr) -> i64 {
    let Some((codec, tag, pos)) = packet_type(&data) else { return 0 };
    // this is an OGV file if it contains Theora video
    if codec == "Theora" && et.file_type == "OGG" {
        et.override_file_type("OGV", None, None);
    }
    if codec == "Opus" && et.file_type == "OGG" {
        et.override_file_type("OPUS", None, None);
    }
    let Some(main) = get_tag_table(format!("Image::ExifTool::{codec}::Main")) else { return 0 };
    let Some(info) = et.get_tag_info(main, tag) else { return 0 };
    let Some(sub) = info.sub_dir() else { return 0 };
    let mut dir =
        DirInfo { data_pt: Some(data), dir_name: Some(info.name()), dir_start: Some(pos), ..DirInfo::default() };
    let sub_table = sub.tag_table.as_ref().and_then(get_tag_table);
    // set group1 so Theoris comments can be distinguised from Vorbis comments
    if codec == "Theora" {
        et.set_group1 = Some(codec.into());
    }
    if let Some(o) = &sub.byte_order {
        set_byte_order(o);
    }
    let rtn = sub_table.map_or(0, |t| et.process_directory(&mut dir, t));
    set_byte_order("II");
    et.set_group1 = None;
    rtn
}

/// Is this the first page of a packet that is parsed?
fn is_header(data: &[u8]) -> bool {
    packet_type(data).is_some()
}

/// Extract information from an Ogg file. Returns 1 on success, 0 if this wasn't a valid Ogg
/// file.
///
/// @perl Image::ExifTool::Ogg::ProcessOGG
pub fn process_ogg(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // must first check for leading/trailing ID3 information
    if !et.flag("DoneID3") {
        require("Image::ExifTool::ID3");
        if id3::process_id3(et, dir) != 0 {
            return 1;
        }
    }
    let mut raf = dir.raf.clone();
    let mut success = 0;
    let mut page = Some(0i64);
    let mut packets = 0;
    let mut streams = 0;
    let mut stream = 0i64;
    let mut buff = PStr::EMPTY;
    let mut vals: FxHashMap<i64, Vec<u8>> = FxHashMap::default();
    let mut stream_page: FxHashMap<i64, i64> = FxHashMap::default();
    let mut num_flac: Option<i64> = None;
    loop {
        let flag;
        // must read ahead to next page to see if it is a continuation
        // (this code would be a lot simpler if the continuation flag
        //  was on the leading instead of the trailing page!)
        let head = raf.as_ref().and_then(|r| {
            buff = r.read(28);
            (buff.len() == 28).then(|| buff.clone())
        });
        if let Some(head) = head {
            // validate magic number
            if !head.starts_with(b"OggS") {
                if success != 0 {
                    et.warn("Lost synchronization");
                }
                break;
            }
            if success == 0 {
                // set file type and initialize on first page
                success = 1;
                et.set_file_type();
                set_byte_order("II");
            }
            flag = get8u(&head, 5); // page flag
            stream = get32u(&head, 14); // stream serial number
            if flag & 0x02 != 0 {
                streams += 1; // count start-of-stream pages
                page = Some(0);
                stream_page.insert(stream, 0);
            } else {
                page = stream_page.get(&stream).copied();
            }
            if flag & 0x01 == 0 {
                packets += 1; // keep track of packet count
            }
        } else {
            // all done unless we have to process our last packet
            // (take a stream: the numbers are sorted as strings)
            let Some(s) = vals.keys().copied().min_by_key(|s| s.to_string()) else { break };
            stream = s;
            flag = 0; // no continuation
            raf = None; // flag for done reading
        }
        if let Some(n) = num_flac.as_mut() {
            // stop to process FLAC headers if we hit the end of file
            if raf.is_none() {
                break;
            }
            *n -= 1; // one less header packet to read
        } else {
            // can finally process previous packet from this stream
            // unless this is a continuation page
            if flag & 0x01 == 0 {
                if let Some(v) = vals.remove(&stream) {
                    process_packet(et, v.into());
                    // only read the first MAX_PACKETS packets from each stream
                    if (packets > MAX_PACKETS * streams || raf.is_none()) && vals.is_empty() {
                        break; // all done (success!)
                    }
                }
            }
            // stop processing Ogg if we have scanned enough packets
            if packets > MAX_PACKETS * streams && vals.is_empty() {
                break;
            }
        }
        if raf.is_none() && buff.len() != 27 {
            // (ExifTool dies here if there is more than one stream, and if 27 bytes are left at the
            // end of the file, the other streams are ignored)
            continue;
        }
        // continue processing the current page
        let page_num = get32u(&buff, 18); // page sequence number
        let nseg = get8u(&buff, 26); // number of segments
        // calculate total data length
        let mut len = get8u(&buff, 27);
        if nseg != 0 {
            let Some(r) = &raf else { break };
            buff = r.read(nseg - 1);
            if buff.len() as i64 != nseg - 1 {
                break;
            }
            // could check that all these (but the last) are 255...
            len += buff.iter().map(|b| i64::from(*b)).sum::<i64>();
        }
        if let Some(p) = page {
            if p == page_num {
                page = Some(p + 1);
                stream_page.insert(stream, p + 1);
            } else {
                et.warn("Missing page(s) in Ogg file");
                page = None;
                stream_page.remove(&stream);
            }
        }
        // read page data
        let Some(r) = &raf else { break };
        buff = r.read(len);
        if buff.len() as i64 != len {
            break;
        }
        if et.verbose() > 1 {
            outf!(et.options.text_out, "Page {page_num}, stream 0x{stream:x}, flag 0x{flag:x} ({len} bytes)\n");
            et.verbose_dump(&buff, DumpOpts { data_pos: r.tell() - len, ..DumpOpts::default() });
        }
        if let Some(v) = vals.get_mut(&stream) {
            v.extend_from_slice(&buff); // add this continuation page
        } else if flag & 0x01 == 0 {
            // ignore remaining pages of a continued packet
            // ignore the first page of any packet we aren't parsing
            if is_header(&buff) {
                vals.insert(stream, buff.to_vec()); // save this page
            } else if buff.len() >= 9 && buff.starts_with(b"\x7fFLAC") {
                num_flac = Some(i64::from(buff[7]) << 8 | i64::from(buff[8]));
                vals.insert(stream, buff[9..].to_vec());
            }
        }
        if let Some(n) = num_flac {
            // stop to process FLAC headers if we have them all
            if n <= 0 {
                break;
            }
        } else if flag & 0x04 != 0 {
            // process Ogg packet now if end-of-stream bit is set
            if let Some(v) = vals.remove(&stream) {
                process_packet(et, v.into());
            }
        }
    }
    if num_flac.is_some() {
        if let Some(v) = vals.remove(&stream) {
            // process FLAC headers as if it was a complete FLAC file
            require("Image::ExifTool::FLAC");
            flac::process_flac(et, &mut DirInfo::from_raf(&Raf::from_data(v)));
        }
    }
    success
}
