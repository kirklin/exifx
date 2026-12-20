// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DV.pm`: raw digital video.

use crate::data::Node;
use crate::engine::binary::get8u;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::Sv;
use crate::{pdata, rx};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// `$$profile{Duration}`: the duration of the last file with each profile. It is shown for the
    /// next one as well if the size of that file isn't known.
    static DURATIONS: RefCell<HashMap<usize, Sv>> = RefCell::default();
}

crate::subs! { "Image::ExifTool::DV" =>
    Process ProcessDV = process_dv;
}

/// Size of a DIF block.
const BLOCK: i64 = 80;

/// Read a DV file.
///
/// @perl Image::ExifTool::DV::ProcessDV
fn process_dv(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let data = raf.read(12000);
    let Some(start) = find_header(&data) else { return 0 };
    // must at least have a full DIF header
    if start + BLOCK * 6 > data.len() as i64 {
        return 0;
    }
    et.set_file_type();
    let Some(index) = find_profile(&data, start) else {
        et.warn("Unrecognized DV profile");
        return 1;
    };
    let Some(profile) = pdata!("@DV.pm/dvProfiles").at(index) else { return 1 };
    let mut vals: HashMap<&str, Sv> = HashMap::new();
    for (key, val) in profile.iter() {
        vals.insert(std::str::from_utf8(key).unwrap_or(""), val.to_sv());
    }
    // calculate total bit rate and duration
    let number = |key: &str| profile.lookup(key).map_or(0.0, Node::to_num);
    let byte_rate = number("FrameSize") * number("FrameRate");
    vals.insert("TotalBitrate", (8.0 * byte_rate).into());
    let duration = et.raw_value("FileSize").defined().map(|size| Sv::from(size.to_num() / byte_rate));
    if let Some(val) = &duration {
        DURATIONS.with_borrow_mut(|d| d.insert(index, val.clone()));
    }
    if let Some(val) = duration.or_else(|| DURATIONS.with_borrow(|d| d.get(&index).cloned())) {
        vals.insert("Duration", val);
    }
    read_video_control(&data, start, &mut vals);
    read_audio_control(&data, start, &mut vals);
    // save our metadata
    let main = table("DV::Main");
    for tag in pdata!("@DV.pm/dvTags").items() {
        if let Some(val) = vals.remove(tag.text()) {
            et.handle_tag(main, tag.text(), val);
        }
    }
    1
}

/// Find the start of the DIF header.
fn find_header(data: &[u8]) -> Option<i64> {
    if let Some(c) = rx!(r"\x1f\x07\0[\x3f\xbf]"; "s").captures(data) {
        return Some(c.start() as i64);
    }
    rx!(r"[\0\xff]\x3f\x07\0.{76}\xff\x3f\x07\x01"; "s")
        .captures_iter(data)
        .map(|c| c.end() as i64 - 163)
        .find(|start| *start >= 0)
}

/// Index of the properties of this type of video.
fn find_profile(data: &[u8], start: i64) -> Option<usize> {
    let dsf = (get8u(data, start + 3) & 0x80) >> 7;
    let stype = get8u(data, start + BLOCK * 5 + 48 + 3) & 0x1f;
    // 576i50 25Mbps 4:1:1 is a special case
    if dsf == 1 && stype == 0 && get8u(data, 4) & 0x07 != 0 {
        return Some(2);
    }
    let is = |p: Node, key: &str, val: i64| p.lookup(key).is_some_and(|n| n.to_int() == val);
    pdata!("@DV.pm/dvProfiles").items().position(|p| is(p, "DSF", dsf) && is(p, "VideoSType", stype))
}

/// Read DVPack metadata from the VAUX DIF's to extract video tags.
fn read_video_control(data: &[u8], start: i64, vals: &mut HashMap<&str, Sv>) {
    let byte = |pos: i64| get8u(data, pos);
    let (mut date, mut time): (Option<String>, Option<String>) = (None, None);
    let mut control = None;
    for pos in (1..6).map(|i| start + i * BLOCK) {
        if byte(pos) & 0xf0 != 0x50 {
            continue; // look for VAUX types
        }
        for p in (0..15).map(|i| pos + i * 5 + 3) {
            match (byte(p), &date) {
                (0x61, _) => {
                    // video control
                    let apt = byte(start + 4) & 0x07;
                    let aspect = byte(p + 2) & 0x07;
                    let is_wide = aspect == 0x02 || apt == 0 && aspect == 0x07;
                    control = Some((is_wide, byte(p + 3) & 0x10 != 0)); // (ref 2)
                }
                (0x62, _) => {
                    // date: mask off unused bits
                    // (ignore timezone in byte 0 until we can test this properly - see ref 2)
                    let d = format!("{:02x}:{:02x}:{:02x}", byte(p + 4), byte(p + 3) & 0x1f, byte(p + 2) & 0x3f);
                    let is_valid = !d.contains(|c: char| c.is_ascii_lowercase());
                    // add century (this will work until 2089)
                    date = is_valid.then(|| format!("{}{d}", if *d < *"9" { "20" } else { "19" }));
                    time = None;
                }
                (0x63, Some(_)) => {
                    // time (ignore frames past second in byte 0 for now - see ref 2)
                    time = Some(format!(
                        "{:02x}:{:02x}:{:02x}",
                        byte(p + 4) & 0x3f,
                        byte(p + 3) & 0x7f,
                        byte(p + 2) & 0x7f
                    ));
                    break;
                }
                _ => time = None, // must be consecutive
            }
        }
    }
    let (Some(date), Some(time)) = (date, time) else { return };
    vals.insert("DateTimeOriginal", format!("{date} {time}").into());
    if let Some((is_wide, is_interlaced)) = control {
        vals.insert("AspectRatio", if is_wide { "16:9" } else { "4:3" }.into());
        vals.insert("VideoScanType", if is_interlaced { "Interlaced" } else { "Progressive" }.into());
    }
}

/// Read audio tags if available.
fn read_audio_control(data: &[u8], start: i64, vals: &mut HashMap<&str, Sv>) {
    let pos = start + BLOCK * 6 + BLOCK * 16 * 3 + 3;
    if pos + 4 >= data.len() as i64 || get8u(data, pos) != 0x50 {
        return;
    }
    let freq = (get8u(data, pos + 4) >> 3) & 0x07;
    let stype = get8u(data, pos + 3) & 0x1f;
    let quant = get8u(data, pos + 4) & 0x07;
    if let Some(rate) = [48000, 44100, 32000].get(freq as usize) {
        vals.insert("AudioSampleRate", Sv::Int(*rate));
    }
    let channels = match stype {
        0 if quant != 0 && freq == 2 => Some(4),
        0 => Some(2),
        1 => Some(0),
        2 => Some(4),
        _ => None,
    };
    if let Some(n) = channels {
        vals.insert("AudioChannels", Sv::Int(n));
    }
    vals.insert("AudioBitsPerSample", Sv::Int(if quant != 0 { 12 } else { 16 }));
}
