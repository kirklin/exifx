// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `H264.pm`: image size and camera information in H.264 video.
//!
//! RBSP = Raw Byte Sequence Payload

use crate::engine::binary::get8u;
use crate::engine::dirinfo::Parms;
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::outf;
use crate::perl::pstr::index;
use crate::perl::{PStr, Sv};

crate::subs! { "Image::ExifTool::H264" =>
    Process ProcessSEI = |et, dir, _| process_sei(et, &dir.data()).into();
}

/// Reader for the bits of an H.264 data unit.
struct BitStream<'a> {
    data: &'a [u8],
    /// Offset of the next word to read.
    pos: usize,
    /// Current word.
    word: i64,
    /// Mask for the next bit to read (0 when all data has been read).
    mask: i64,
}

impl<'a> BitStream<'a> {
    /// Returns `None` if there is no data.
    ///
    /// @perl Image::ExifTool::H264::NewBitStream
    fn new(data: &'a [u8]) -> Option<BitStream<'a>> {
        let mut b = BitStream { data, pos: 0, word: 0, mask: 0 };
        b.next_word().then_some(b)
    }

    /// Read the next word. Returns false if there is no more data.
    ///
    /// @perl Image::ExifTool::H264::ReadNextWord
    fn next_word(&mut self) -> bool {
        let rest = self.data.get(self.pos..).unwrap_or(&[]);
        if rest.is_empty() {
            return false;
        }
        // (the last word may be shorter)
        let n = rest.len().min(4);
        self.word = rest[..n].iter().fold(0, |w, b| w << 8 | i64::from(*b));
        self.mask = 0x80 << (8 * (n - 1));
        self.pos += n;
        true
    }

    /// Step to the next bit. Returns false at the end of the data.
    fn advance(&mut self) -> bool {
        self.mask >>= 1;
        self.mask != 0 || self.next_word()
    }

    /// Read an unsigned integer with the given number of bits.
    ///
    /// @perl Image::ExifTool::H264::GetIntN
    fn int(&mut self, bits: i64) -> i64 {
        let mut val = 0;
        for _ in 0..bits {
            val <<= 1;
            if self.mask & self.word != 0 {
                val |= 1;
            }
            if !self.advance() {
                break;
            }
        }
        val
    }

    /// Read an Exp-Golomb integer.
    ///
    /// @perl Image::ExifTool::H264::GetGolomb
    fn golomb(&mut self) -> i64 {
        // first, count the number of zero bits to get the integer bit width
        let mut count = 0;
        while self.mask & self.word == 0 {
            count += 1;
            if !self.advance() {
                break;
            }
        }
        // then return the adjusted integer
        self.int(count + 1).wrapping_sub(1)
    }

    /// Read a signed Exp-Golomb integer.
    ///
    /// @perl Image::ExifTool::H264::GetGolombS
    fn golomb_signed(&mut self) -> i64 {
        let val = self.golomb().wrapping_add(1);
        if val & 1 != 0 { -(val >> 1) } else { val >> 1 }
    }

    /// Has everything been read?
    fn at_end(&self) -> bool {
        self.mask == 0
    }
}

// @perl Image::ExifTool::H264::BitsLeft (not needed: used only to parse picture timing)

/// Skip the scaling matrices. Reference: http://ffmpeg.org/
///
/// @perl Image::ExifTool::H264::DecodeScalingMatrices
fn skip_scaling_matrices(bits: &mut BitStream<'_>) {
    if bits.int(1) == 0 {
        return;
    }
    for i in 0..8 {
        let size = if i < 6 { 16 } else { 64 };
        if bits.int(1) == 0 {
            continue;
        }
        let mut next = 8;
        for j in 0..size {
            if next != 0 {
                next = (8 + bits.golomb_signed()) & 0xff;
            }
            if j == 0 && next == 0 {
                break;
            }
        }
    }
}

/// Image size from an H.264 sequence parameter set RBSP (ref 1).
///
/// The original can also read the picture timing parameters, but this is disabled.
///
/// @perl Image::ExifTool::H264::ParseSeqParamSet
fn parse_seq_param_set(et: &mut ExifTool, table: Table, data: &[u8]) {
    let Some((width, height)) = image_size(data) else { return };
    // quick validity checks (just in case)
    if (160..=4096).contains(&width) && (120..=3072).contains(&height) {
        et.handle_tag(table, "ImageWidth", width);
        et.handle_tag(table, "ImageHeight", height);
        // (whew! -- so much work just to get ImageSize!!)
    }
}

// @perl Image::ExifTool::H264::ParsePictureTiming (not needed: for tests only, never called)

/// Decode a sequence parameter set to get the image size.
fn image_size(data: &[u8]) -> Option<(i64, i64)> {
    // the messy nature of H.264 encoding makes it difficult to use
    // data-driven structure parsing, so I code it explicitly (yuck!)
    let mut b = BitStream::new(data)?;
    let profile = b.int(8); // profile_idc
    b.int(16); // constraints and level_idc
    b.golomb(); // seq_parameter_set_id
    if profile >= 100 { // (ref b)
        let chroma_format = b.golomb(); // chroma_format_idc
        if chroma_format == 3 {
            b.int(1); // separate_colour_plane_flag
        }
        b.golomb(); // bit_depth_luma_minus8
        b.golomb(); // bit_depth_chroma_minus8
        b.int(1); // qpprime_y_zero_transform_bypass_flag
        skip_scaling_matrices(&mut b);
    }
    b.golomb(); // log2_max_frame_num_minus4
    match b.golomb() { // pic_order_cnt_type
        0 => {
            b.golomb(); // log2_max_pic_order_cnt_lsb_minus4
        }
        1 => {
            b.int(1); // delta_pic_order_always_zero_flag
            b.golomb(); // offset_for_non_ref_pic
            b.golomb(); // offset_for_top_to_bottom_field
            let n = b.golomb(); // num_ref_frames_in_pic_order_cnt_cycle
            for _ in 0..n {
                b.golomb(); // offset_for_ref_frame[i]
                if b.at_end() {
                    break; // (nothing changes after the end)
                }
            }
        }
        _ => {}
    }
    b.golomb(); // num_ref_frames
    b.int(1); // gaps_in_frame_num_value_allowed_flag
    let w = b.golomb(); // pic_width_in_mbs_minus1
    let h = b.golomb(); // pic_height_in_map_units_minus1
    let frame_mbs_only = b.int(1); // frame_mbs_only_flag
    if frame_mbs_only == 0 {
        b.int(1); // mb_adaptive_frame_field_flag
    }
    b.int(1); // direct_8x8_inference_flag
    // convert image size to pixels
    let mut w = w.wrapping_add(1).saturating_mul(16);
    let mut h = h.wrapping_add(1).saturating_mul(16 * (2 - frame_mbs_only));
    // account for cropping (if any)
    if b.int(1) != 0 { // frame_cropping_flag
        let unit = 4 - frame_mbs_only * 2;
        w = w.saturating_sub(b.golomb().saturating_mul(4)); // frame_crop_left_offset
        w = w.saturating_sub(b.golomb().saturating_mul(4)); // frame_crop_right_offset
        h = h.saturating_sub(b.golomb().saturating_mul(unit)); // frame_crop_top_offset
        h = h.saturating_sub(b.golomb().saturating_mul(unit)); // frame_crop_bottom_offset
    }
    (!b.at_end()).then_some((w, h))
}

/// Sum of the bytes up to the first one that isn't 255, and the position after it.
fn read_sei_number(data: &[u8], pos: &mut i64) -> Option<i64> {
    let mut n = 0;
    loop {
        let b = i64::from(*data.get(usize::try_from(*pos).ok()?)?);
        *pos += 1;
        n += b;
        if b != 255 {
            return Some(n);
        }
    }
}

/// Find the unregistered user data in H.264 Supplementary Enhancement Information:
/// returns its position and size.
///
/// ```text
/// Payload types:
///   0 - buffer period
///   1 - pic timing
///   2 - pan scan rect
///   3 - filler payload
///   4 - user data registered itu t t35
///   5 - user data unregistered
///   6 - recovery point
///   7 - dec ref pic marking repetition
///   8 - spare pic
///   9 - sene info
///  10 - sub seq info
///  11 - sub seq layer characteristics
///  12 - sub seq characteristics
///  13 - full frame freeze
///  14 - full frame freeze release
///  15 - full frame snapshot
///  16 - progressive refinement segment start
///  17 - progressive refinement segment end
///  18 - motion constrained slice group set
/// ```
fn find_user_data(et: &ExifTool, data: &[u8]) -> Option<(i64, i64)> {
    let mut pos = 0;
    loop {
        let kind = read_sei_number(data, &mut pos)?;
        if kind == 0x80 {
            return None; // terminator (ref PH - maybe byte alignment bits?)
        }
        let size = read_sei_number(data, &mut pos)?;
        if pos + size > data.len() as i64 {
            return None;
        }
        et.vprint(1, format!("    (SEI type {kind})\n"));
        if kind == 5 {
            return Some((pos, size));
        }
        pos += size;
    }
}

/// Process H.264 Supplementary Enhancement Information (ref 1/PH). Returns true if it
/// contained the camera information ("ModifiedDVPackMeta").
///
/// @perl Image::ExifTool::H264::ProcessSEI
fn process_sei(et: &mut ExifTool, data: &PStr) -> bool {
    let Some((mut pos, size)) = find_user_data(et, data) else { return false };
    // look for our 16-byte UUID
    // - plus "MDPM" for "ModifiedDVPackMeta"
    // - plus "GA94" for closed-caption data (currently not decoded)
    const ID: &[u8] = b"\x17\xee\x8c\x60\xf8\x4d\x11\xd9\x8c\xd6\x08\0\x20\x0c\x9a\x66MDPM";
    if size <= 20 || data.substr(pos, 20) != ID {
        return false;
    }
    // parse the MDPM records in the UUID 17ee8c60f84d11d98cd60800200c9a66
    // unregistered user data payload (ref PH)
    let table = table("H264::MDPM");
    let old_indent = et.indent.clone();
    et.indent += "| ";
    let end = pos + size; // end of payload
    pos += 20; // skip UUID + "MDPM"
    let num = get8u(data, pos); // get entry count
    pos += 1;
    et.verbose_dir("MDPM", Some(num), None);
    // walk through entries in the MDPM payload
    let mut last_tag = 0;
    let mut index = 0;
    while index < num && pos < end {
        let id = get8u(data, pos);
        if id <= last_tag { // should be in numerical order (PH)
            et.warn("Entries in MDPM directory are out of sequence");
            break;
        }
        last_tag = id;
        let mut value = data.substr(pos + 1, 4).into_vec();
        if let Some(info) = et.get_tag_info(table, id) {
            // use our own print conversion for Unknown tags
            if info.unknown() != 0 && !info.flag("SetPrintConv") {
                info.set("PrintConv", r#"sprintf("0x%.8x", unpack("N", $val))"#);
                info.set("SetPrintConv", 1);
            }
            // combine with next value(s) if necessary
            let first = index;
            let mut combine = table.info(id).map_or(0, |t| t.int("Combine"));
            while combine > 0 {
                // must be consecutive tag ID's
                if pos + 5 >= end || get8u(data, pos + 5) != last_tag + 1 {
                    break;
                }
                pos += 5;
                value.extend_from_slice(&data.substr(pos + 1, 4));
                index += 1;
                last_tag += 1;
                combine -= 1;
            }
            let parms = Parms {
                tag_info: Some(info),
                size: Some(value.len() as i64),
                data_pt: Some(value.into()),
                index: Some(index),
                index_range: (first != index).then(|| format!("{first}-{index}").into()),
                ..Parms::default()
            };
            et.handle_tag_with(table, id, Sv::Undef, parms);
        }
        pos += 5;
        index += 1;
    }
    et.indent = old_indent;
    true
}

/// Find the next start code (2 or 3 zeros and a 1) at or after a position. Returns the
/// start and end of it.
fn find_start_code(data: &[u8], from: usize) -> Option<(usize, usize)> {
    let i = index(data, b"\0\0\x01", from)?;
    let start = if i > from && data.get(i - 1) == Some(&0) { i - 1 } else { i };
    Some((start, i + 3))
}

/// Data of a NAL unit, with all 0x000003's converted to 0x0000 as per spec.
fn unescape_nal_unit(data: &PStr, start: usize, end: usize) -> PStr {
    let mut out = Vec::new();
    let mut pos = start;
    let mut from = start + 1;
    while let Some(i) = index(data, b"\0\0\x03", from) {
        from = i + 3;
        if from > end {
            break;
        }
        out.extend_from_slice(&data.slice(pos..from - 1));
        pos = from;
    }
    // (the length is negative for an empty unit, which gives the rest of the data)
    out.extend_from_slice(&data.substr(pos as i64, end as i64 - pos as i64));
    out.into()
}

/// Extract information from an H.264 video stream. Returns true if it should be called for
/// the next frame as well.
///
/// @perl Image::ExifTool::H264::ParseH264Video
pub fn parse_h264_video(et: &mut ExifTool, data: &PStr) -> bool {
    let table = table("H264::Main");
    let verbose = et.verbose();
    // NAL unit types to parse
    let (mut parse_sei, mut parse_params) = (true, true);
    let mut found_user_data = false;
    let len = data.len();
    let mut pos = 0;
    let mut search = 0;
    while pos < len {
        // find start of next NAL unit
        let (end, next) = match find_start_code(data, search) {
            Some((_, next)) if pos == 0 => {
                pos = next;
                search = next;
                continue;
            }
            Some(code) => code,
            None if pos == 0 => break,
            None => (len, len),
        };
        // parse NAL unit from pos to end
        let mut kind = get8u(data, pos);
        // check forbidden_zero_bit
        if kind & 0x80 != 0 {
            et.warn("H264 forbidden bit error");
            break;
        }
        kind &= 0x1f;
        let start = pos + 1;
        pos = next;
        search = next;
        // ignore this NAL unit unless we will parse it
        if !(kind == 6 && parse_sei || kind == 7 && parse_params || verbose != 0) {
            continue;
        }
        let unit = unescape_nal_unit(data, start, end);
        if verbose > 1 {
            outf!(et.options.text_out, "  NAL Unit Type: 0x{kind:x} ({} bytes)\n", unit.len());
            et.verbose_dump(&unit, DumpOpts::default());
        }
        match kind {
            0x06 => { // sei_rbsp (supplemental enhancement info)
                let found = et.int("GotNAL06");
                if found != 0 {
                    // process only the first SEI unless ExtractEmbedded is set
                    if !et.options.extract_embedded.truthy() {
                        continue;
                    }
                    et.doc_num = found.into();
                }
                found_user_data = process_sei(et, &unit);
                et.doc_num = Sv::Undef;
                // keep parsing SEI's until we find the user data
                if !found_user_data {
                    continue;
                }
                et.set("GotNAL06", found + 1);
                // we were successful, so don't parse this NAL unit type again
                parse_sei = false;
            }
            0x07 => { // sequence_parameter_set_rbsp
                // process this NAL unit type only once
                if et.flag("GotNAL07") {
                    continue;
                }
                et.set("GotNAL07", 1);
                parse_seq_param_set(et, table, &unit);
                parse_params = false;
            }
            _ => {}
        }
    }
    // parse one extra H264 frame if we didn't find the user data in this one
    // (Panasonic cameras don't put the SEI in the first frame)
    if found_user_data || et.flag("ParsedH264") {
        return false;
    }
    et.set("ParsedH264", 1);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect()
    }

    #[test]
    fn bit_stream() {
        let d = bytes("640028acd9407802278974");
        let mut b = BitStream::new(&d).unwrap();
        assert_eq!(b.int(3), 3);
        let g: Vec<i64> = (0..6).map(|_| b.golomb()).collect();
        assert_eq!(g, [3, 1300, 0, 5, 0, 0]);
        let g: Vec<i64> = (0..6).map(|_| b.golomb_signed()).collect();
        assert_eq!(g, [-2, 120, 17, -1, 0, 0]);
        assert_eq!(b.int(100), 0x0974);
        assert!(b.at_end());
        assert_eq!(b.golomb(), -1);
        assert_eq!(b.golomb_signed(), 0);
        assert!(BitStream::new(&[]).is_none());
    }

    #[test]
    fn size_from_sequence_parameters() {
        let size = |hex| image_size(&bytes(hex));
        assert_eq!(size("42001eab40501ed080"), Some((640, 480)));
        assert_eq!(size("640028ac2b403c0113f2e02d418041a0"), Some((1920, 1080)));
        assert_eq!(size("640028acd9407802278974"), Some((1888, 1084)));
        assert_eq!(size("4d401f967200a00b7602d404040500"), Some((1280, 720)));
        assert_eq!(size("42c01e92540501e8800000030080"), Some((640, 480)));
        assert_eq!(size("6400"), None);
        assert_eq!(size("00000000000000000000"), None);
    }

    #[test]
    fn nal_units() {
        let d = PStr::from(b"\0\0\0\x01\x06ab\0\0\x03cd\0\0\x01\x07\0\0\0\0\x01");
        assert_eq!(find_start_code(&d, 0), Some((0, 4)));
        assert_eq!(find_start_code(&d, 4), Some((12, 15)));
        assert_eq!(find_start_code(&d, 15), Some((17, 21)));
        assert_eq!(find_start_code(&d, 21), None);
        assert_eq!(unescape_nal_unit(&d, 5, 12), b"ab\0\0cd");
        assert_eq!(unescape_nal_unit(&d, 5, 5), b"");
    }
}
