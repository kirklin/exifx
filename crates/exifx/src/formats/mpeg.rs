// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MPEG.pm`: frame headers of MPEG-1 and MPEG-2 audio and video.

use crate::engine::binary::be32;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::tag::TagId;
use crate::engine::ExifTool;
use crate::perl::pstr::index;
use crate::perl::{num, PStr};
use crate::rx;

crate::subs! { "Image::ExifTool::MPEG" =>
    Process ProcessMPEG = process_mpeg;
}

/// Extract the fields of an MPEG audio or video frame header, given as 32-bit words.
///
/// @perl Image::ExifTool::MPEG::ProcessFrameHeader
fn process_frame_header(et: &mut ExifTool, table: Table, words: &[i64]) {
    let mut ids: Vec<PStr> = table.keys().iter().map(TagId::to_pstr).collect();
    ids.sort();
    for id in ids {
        let Some((first, last)) = bit_range(&id) else { continue };
        let i = first / 32;
        let word = words.get(i as usize).copied().unwrap_or_else(|| {
            num::warn_undef_var("$word", "right bitshift (>>)");
            0
        });
        let mask = (0..=last - first).fold(0, |m, bit| m | 1 << bit);
        let val = (word >> (31 + 32 * i - last)) & mask;
        et.handle_tag(table, &id, val);
    }
}

/// First and last bit of a field from its tag ID ("Bit16-19" or "Bit23").
fn bit_range(id: &[u8]) -> Option<(i64, i64)> {
    let m = rx!(r"^Bit(\d{2})-?(\d{2})?").captures(id)?;
    let last = if m.get(2).is_some() { m.int(2) } else { m.int(1) };
    Some((m.int(1), last))
}

/// Find a valid audio frame header: returns the header word and the position after it.
/// The search ends at the first header that is invalid, unless this should be an MP3 file.
fn find_audio_header(data: &[u8], mp3: bool, is_mp3_file: bool) -> Option<(i64, usize)> {
    let mut pos = 0;
    loop {
        // find frame sync
        let start = pos + data.get(pos..)?.iter().position(|b| *b == 0xff)?;
        if start + 4 > data.len() {
            return None;
        }
        let word = be32(data, start);
        if word & 0xffe00000 != 0xffe00000 {
            pos = start + 2; // next possible location for frame sync
            continue;
        }
        // validate header as much as possible
        if word & 0x180000 == 0x080000      // 01 is a reserved version ID
            || word & 0x060000 == 0         // 00 is a reserved layer description
            || word & 0x00f000 == 0         // 0000 is the "free" bitrate index
            || word & 0x00f000 == 0x00f000  // 1111 is a bad bitrate index
            || word & 0x000c00 == 0x000c00  // 11 is a reserved sampling frequency
            || word & 0x000003 == 0x000002  // 10 is a reserved emphasis
            || mp3 && word & 0x060000 != 0x020000 // must be layer 3 for MP3
        {
            // give up easily unless this really should be an MP3 file
            if !is_mp3_file {
                return None;
            }
            pos = start + 3;
            continue;
        }
        return Some((word, start + 4));
    }
}

/// Read an MPEG audio frame header, and the Xing and LAME headers that may follow it.
/// Set `mp3` to recognize only MP3 files. Returns false if no audio header was found.
///
/// @perl Image::ExifTool::MPEG::ParseMPEGAudio
pub fn parse_mpeg_audio(et: &mut ExifTool, data: &PStr, mp3: bool) -> bool {
    let is_mp3_file = et.file_ext.as_ref().is_some_and(|e| *e == "MP3");
    let Some((word, pos)) = find_audio_header(data, mp3, is_mp3_file) else { return false };
    // set file type if not done already
    et.set_file_type();
    process_frame_header(et, table("MPEG::Audio"), &[word]);
    let (version, mode) = (et.get("MPEG_Vers"), et.get("MPEG_Mode"));
    if version.is_defined() && mode.is_defined() {
        let side_info = match (version.to_int() == 3, mode.to_int() == 3) {
            (true, true) | (false, false) => 17,
            (true, false) => 32,
            (false, true) => 9,
        };
        read_vbr_header(et, data, (pos + side_info) as i64);
    }
    true
}

/// Extract the VBR information (ref MP3::Info) from a Xing or Info frame. Returns `None`
/// where the original stops because there is no more data or nothing of interest.
fn read_vbr_header(et: &mut ExifTool, data: &PStr, start: i64) -> Option<()> {
    let mut pos = start;
    let len = data.len() as i64;
    let xing = table("MPEG::Xing");
    let head = data.substr(pos, 8);
    if pos + 8 > len || !(head.starts_with(b"Xing") || head.starts_with(b"Info")) {
        return None;
    }
    let is_vbr = !head.starts_with(b"Info"); // Info frame is not VBR (ref 5)
    let flags = be32(&head, 4);
    pos += 8;
    let mut scale = None;
    let fields = [
        (0x01, 1, 4),   // VBRFrames
        (0x02, 2, 4),   // VBRBytes
        (0x04, 0, 100), // VBR_TOC (ignored for now)
        (0x08, 3, 4),   // VBRScale
    ];
    for (flag, id, size) in fields {
        if flags & flag == 0 {
            continue;
        }
        if pos + size > len {
            return None;
        }
        let val = be32(data, pos);
        if id == 3 {
            scale = Some(val);
        }
        if is_vbr && id != 0 {
            et.handle_tag(xing, id, val);
        }
        pos += size;
    }
    // process Lame header (ref 5)
    if flags & 0x10 != 0 {
        if pos + 348 > len {
            return None;
        }
    } else if pos + 4 <= len && !matches!(&data.substr(pos, 4)[..], b"LAME" | b"GOGO") {
        et.handle_tag(xing, 4, other_encoder(data)?);
        return None;
    }
    if len - pos < 9 {
        return None;
    }
    let encoder = data.substr(pos, 9);
    if encoder.as_bytes() >= b"LAME3.90".as_slice() {
        et.handle_tag(xing, 4, encoder);
        let scale = scale.unwrap_or_else(|| {
            num::warn_undef_var("$vbrScale", "numeric le (<=)");
            num::warn_undef_var("$vbrScale", "subtraction (-)");
            0
        });
        if scale <= 100 {
            et.handle_tag(xing, 5, (100 - scale) / 10);
            et.handle_tag(xing, 6, (100 - scale) % 10);
        }
        let mut dir = DirInfo {
            data_pt: Some(data.clone()),
            dir_start: Some(pos),
            dir_len: Some(len - pos),
            ..DirInfo::default()
        };
        et.process_directory(&mut dir, table("MPEG::Lame"));
    } else {
        et.handle_tag(xing, 4, data.substr(pos, 20));
    }
    Some(())
}

/// Attempt to identify encoders other than LAME and GOGO.
fn other_encoder(data: &PStr) -> Option<PStr> {
    if index(data, b"RCA mp3PRO Encoder", 0).is_some() {
        return Some("RCA mp3PRO".into());
    }
    if let Some(i) = index(data, b"THOMSON mp3PRO Encoder", 0) {
        let version = data.slice(i + 22..i + 28);
        return Some(match version.len() {
            6 => [b"Thomson mp3PRO ", &version[..]].concat().into(),
            _ => "Thomson mp3PRO".into(),
        });
    }
    index(data, b"MPGE", 0).map(|_| "Gogo (<3.0)".into())
}

/// Read an MPEG video frame header at the start of the data. Returns false if it isn't valid.
///
/// @perl Image::ExifTool::MPEG::ProcessMPEGVideo
fn process_mpeg_video(et: &mut ExifTool, data: &PStr) -> bool {
    if data.len() < 4 {
        return false;
    }
    let words = [be32(data, 0), be32(data, 4)];
    let w1 = words[0];
    // validate as much as possible
    let (aspect, rate) = (w1 >> 4 & 0x0f, w1 & 0x0f);
    // aspect ratio: 0000 is forbidden, 1111 is reserved; frame rate must be 1-8
    if aspect == 0 || aspect == 0x0f || rate == 0 || rate > 8 {
        return false;
    }
    // set file type if not done already
    if !et.flag("FileType") {
        et.set_file_type_to(Some("MPEG"), None, None);
    }
    // (the second word is undefined if there isn't enough data)
    process_frame_header(et, table("MPEG::Video"), if data.len() < 8 { &words[..1] } else { &words });
    true
}

/// Read the first MPEG audio and video frame headers in the data. Returns false if there
/// is none.
///
/// To do: properly parse MPEG streams:
/// ```text
///   0xb7 - sequence end
///   0xb9 - end code
///   0xba - pack start code
///   0xbb - system header
///   0xbc - program map <-- should parse this
///   0xbd - private stream 1 --> for VOB, this contains sub-streams:
///           0x20-0x3f - pictures
///           0x80-0x87 - audio (AC3,DTS,SDDS)
///           0xa0-0xa7 - audio (LPCM)
///   0xbe - padding
///   0xbf - private stream 2
///   0xc0-0xdf - audio stream
///   0xe0-0xef - video stream
/// ```
///
/// @perl Image::ExifTool::MPEG::ParseMPEGAudioVideo
pub fn parse_mpeg_audio_video(et: &mut ExifTool, data: &PStr) -> bool {
    let (mut found_audio, mut found_video) = (false, false);
    let mut did_header = false;
    let mut result = false;
    et.delete("AudioBitrate");
    et.delete("VideoBitrate");

    let mut pos = 0;
    while let Some(i) = index(data, b"\0\0\x01", pos) {
        let is_video = match data.get(i + 3) {
            Some(0xb3) => true,
            Some(0xc0) => false,
            _ => {
                pos = i + 1;
                continue;
            }
        };
        pos = i + 4;
        if !did_header {
            // make sure we didn't miss an audio frame sync before this (eg. MP3 file)
            // (the last byte of the 4-byte MP3 audio frame header word may be zero,
            // but the 2nd last must be non-zero, so we need only check to pos-3)
            if parse_mpeg_audio(et, &data.slice(..pos - 3), false) {
                found_audio = true;
            }
            did_header = true;
        }
        let found = if is_video { &mut found_video } else { &mut found_audio };
        if *found {
            continue;
        }
        if data.len() - pos < 4 {
            break;
        }
        // process MPEG audio or video
        let part = data.slice(pos..pos + 256);
        *found = if is_video { process_mpeg_video(et, &part) } else { parse_mpeg_audio(et, &part, false) };
        result |= *found;
        // done if we found audio and video
        if found_audio && found_video {
            break;
        }
    }
    result
}

/// Read information from an MPEG file.
///
/// @perl Image::ExifTool::MPEG::ProcessMPEG
fn process_mpeg(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(head) = raf.read_exact(4) else { return 0 };
    if !(head.starts_with(b"\0\0\x01") && matches!(head.last(), Some(0xb0..=0xbf))) {
        return 0;
    }
    et.set_file_type();
    raf.seek(0, 0);
    let data = raf.read(65536 * 4);
    if data.is_empty() {
        return 0;
    }
    parse_mpeg_audio_video(et, &data).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_header() {
        // MPEG 1 layer 3, 128 kbps, 44.1 kHz
        let head = [0xff, 0xfb, 0x90, 0x64];
        assert_eq!(find_audio_header(&head, true, false), Some((0xfffb9064, 4)));
        // a sync byte that isn't followed by the rest of the sync word is skipped
        let data = [&[0, 0xff, 0x00, 0x00][..], &head[..]].concat();
        assert_eq!(find_audio_header(&data, true, false), Some((0xfffb9064, 8)));
        // layer 2 is an error only for MP3 files
        let layer2 = [0xff, 0xfd, 0x90, 0x64];
        assert_eq!(find_audio_header(&layer2, false, false), Some((0xfffd9064, 4)));
        assert_eq!(find_audio_header(&layer2, true, false), None);
        // the search goes on in a file named .mp3
        let data = [&layer2[..], &head[..]].concat();
        assert_eq!(find_audio_header(&data, true, false), None);
        assert_eq!(find_audio_header(&data, true, true), Some((0xfffb9064, 8)));
        assert_eq!(find_audio_header(&head[..3], false, true), None);
        assert_eq!(find_audio_header(&[], false, true), None);
    }

    #[test]
    fn encoder_names() {
        let id = |s: &str| other_encoder(&s.into()).map(|e| e.to_text().into_owned());
        assert_eq!(id("xxTHOMSON mp3PRO Encoder v1.0.2"), Some("Thomson mp3PRO  v1.0.".into()));
        assert_eq!(id("xxTHOMSON mp3PRO Encoder v1"), Some("Thomson mp3PRO".into()));
        assert_eq!(id("RCA mp3PRO Encoder"), Some("RCA mp3PRO".into()));
        assert_eq!(id("MPGE"), Some("Gogo (<3.0)".into()));
        assert_eq!(id("other"), None);
    }
}
