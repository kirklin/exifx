// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `AAC.pm`: Advanced Audio Coding files.

use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::rx;

crate::subs! { "Image::ExifTool::AAC" =>
    Process ProcessAAC = |et, dir, _| process_aac(et, dir);
}

/// Extract information from an AAC audio file. Returns 1 on success, 0 if this wasn't a
/// valid AAC file.
///
/// Format of the frame header (7 bytes):
/// ```text
/// SSSS SSSS SSSS ILLC PPRR RRpC CCoh csff ffff ffff fffb bbbb bbbb bbNN
/// 1111 1111 1111 0001 0110 0000 0100 0000 0000 0101 0101 1111 1111 1100 (eg.)
///  S = sync word                o = original/copy
///  I = ID                       h = home
///  L = layer (00)               c = copyright ID
///  C = CRC absent               s = copyright start
///  P = profile object type      f = frame length
///  R = sampling rate index      b = buffer fullness
///  p = private                  N = number of raw data blocks in frame
///  C = channel configuration
/// ```
///
/// @perl Image::ExifTool::AAC::ProcessAAC
pub fn process_aac(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(buff) = raf.read_exact(7) else { return 0 };
    let &[0xff, 0xf0 | 0xf1, _, _, _, _, last] = &buff[..] else { return 0 };
    // (the numbers are big-endian regardless of the current byte order)
    let t0 = buff[..4].iter().fold(0, |n, b| n << 8 | i64::from(*b));
    let t1 = i64::from(buff[4]) << 8 | i64::from(buff[5]);
    if (t0 >> 16) & 0x03 == 3 {
        return 0; // (reserved profile type)
    }
    if (t0 >> 12) & 0x0f > 12 {
        return 0; // validate sampling frequency index
    }
    let len = ((t0 << 11) & 0x1800) | ((t1 >> 5) & 0x07ff);
    if len < 7 {
        return 0;
    }
    et.set_file_type();
    let table = table("AAC::Main");
    et.process_directory(&mut DirInfo { data_pt: Some(buff.clone()), ..DirInfo::default() }, table);

    // read the first frame data to check for a filler with the encoder name
    if len <= 8 {
        return 1;
    }
    let Some(data) = raf.read_exact(len - 7) else { return 1 };
    let no_crc = t0 & 0x0001_0000 != 0;
    let blocks = usize::from(last & 0x03);
    let mut pos = if no_crc { 0 } else { 2 + 2 * blocks };
    let Some(&[a, b]) = data.get(pos..pos + 2) else { return 1 };
    let tmp = usize::from(a) << 8 | usize::from(b);
    // read filler payload
    if tmp >> 13 == 6 {
        let mut count = (tmp >> 9) & 0x0f;
        pos += 1;
        if count == 15 {
            count += (tmp >> 1) & 0xff;
            count -= 1;
            pos += 1;
        }
        if let Some(d) = data.get(pos..pos + count) {
            let n = d.iter().take_while(|b| **b == 0).count();
            let d = rx!(r"\0+$").replace(&d[n..], |_| "".into()).unwrap_or_else(|| d[n..].into());
            if rx!(r"^[\x20-\x7e]+$").is_match(&d) {
                et.handle_tag(table, "Encoder", d);
            }
        }
    }
    1
}
