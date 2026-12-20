// SPDX-License-Identifier: GPL-3.0-or-later
//! Search the media data for metadata that no track refers to.

use super::{process_free_gps, stream_table};
use crate::engine::binary::be32;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::require;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::formats::gopro::process_gp6;
use crate::perl::{num, pstr, PStr, Sv};
use crate::{perl, rx};

/// Typical (minimum?) size of freeGPS block.
const GPS_BLOCK_SIZE: i64 = 0x8000;
/// In all of my samples the first freeGPS block is within 2 MB of the start of the mdat, so
/// limit the scan to the first 20 MB to be fast and safe.
const SCAN_LIMIT: i64 = 20_000_000;
/// Header of a GoPro GPS record.
const GOPRO: &[u8] = b"GP\x06\0\0";

/// What was found so far.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    Nothing,
    /// Something that looks like a GoPro record, but isn't valid.
    MaybeGoPro,
    FreeGps,
    GoPro,
}

/// Scan media data for "freeGPS" and GoPro metadata if not found already.
///
/// @perl Image::ExifTool::QuickTime::ScanMediaData
pub fn scan_media_data(et: &mut ExifTool) {
    let Some(raf) = et.raf.clone() else { return };
    // don't rescan for freeGPS if we already found embedded metadata
    let data_pos = et.int("MediaDataOffset");
    if et.flag("FoundEmbedded") || data_pos == 0 {
        return;
    }
    let mut data_len = et.int("MediaDataSize");
    if et.options.extract_embedded.to_num() > 2.0 {
        // scan entire file from start of mdat if ExtractEmbedded > 2
        raf.seek(0, 2);
        data_len = raf.tell() - data_pos;
    }
    if data_len == 0 || !raf.seek(data_pos, 0) {
        return;
    }
    let found = scan(et, &raf, data_pos, data_len);
    if matches!(found, Found::FreeGps | Found::GoPro) {
        et.doc_num = Sv::Undef; // reset DOC_NUM after extracting embedded metadata
        et.vprint(0, "--------------------------\n");
        et.indent.truncate(et.indent.len().saturating_sub(2));
    }
}

/// Loop through 'mdat' media data looking for GPS information.
fn scan(et: &mut ExifTool, raf: &Raf, data_pos: i64, mut data_len: i64) -> Found {
    let scan_all = et.options.extract_embedded.to_num() > 1.0;
    let mut found = Found::Nothing;
    let mut pos = 0;
    let mut rest = PStr::EMPTY; // data that was read already
    let mut undefined = false; // is it undefined in Perl?
    while data_len != 0 {
        let size = if GPS_BLOCK_SIZE + pos > data_len { data_len - pos } else { GPS_BLOCK_SIZE };
        if undefined {
            num::warn_undef("numeric gt (>)");
        }
        if size <= rest.len() as i64 {
            break;
        }
        if std::mem::take(&mut undefined) {
            num::warn_undef("subtraction (-)");
        }
        let more = raf.read(size - rest.len() as i64);
        if more.is_empty() {
            break;
        }
        let mut data: PStr = if rest.is_empty() { more } else { [&rest[..], &more[..]].concat().into() };
        // look for "freeGPS " or GoPro record
        // (freeGPS found on an absolute 0x8000-byte boundary in all of my samples,
        //  but allow for any alignment when searching)
        let re = rx!(r"(\0..\0freeGPS |GP\x06\0\0)"; "s");
        let Some((match_start, match_end)) = re.captures(&data).map(|m| (m.start() as i64, m.end() as i64)) else {
            rest = pstr::substr_from(&data, -12).into();
            pos += data.len() as i64 - 12;
            if found == Found::FreeGps || found == Found::GoPro || pos < SCAN_LIMIT || scan_all {
                continue;
            }
            break;
        };
        if data[match_start as usize..].starts_with(GOPRO) {
            // (found in Chigee Aio-5 Lite and some Insta360 videos)
            let file_pos = raf.tell();
            let start = file_pos - data.len() as i64 + match_start;
            if !raf.seek(start, 0) {
                break;
            }
            if found == Found::Nothing {
                et.vprint(0, "---- Extract Embedded ----\n");
                et.indent.push_str("| ");
                found = Found::MaybeGoPro;
            }
            et.vprint(0, format!("Unreferenced GoPro record at 0x{file_pos:x}\n"));
            let mut dir = DirInfo::from_raf(raf);
            dir.dir_len = Some(data_len - (start - data_pos));
            require("Image::ExifTool::GoPro");
            let len = process_gp6(et, &dir);
            if len != 0 {
                if found == Found::MaybeGoPro {
                    // scan entire file if we found a valid GoPro record
                    // (some records may exist in trailer)
                    if raf.seek(0, 2) {
                        data_len = raf.tell() - data_pos;
                    }
                    found = Found::GoPro;
                }
                if !raf.seek(start + len, 0) {
                    break;
                }
                pos = start + len - data_pos;
                rest = PStr::EMPTY;
            } else {
                // (could have been a random match -- continue with search)
                if !raf.seek(file_pos, 0) {
                    break;
                }
                rest = data.slice(match_end as usize..);
                pos += match_end;
            }
            continue;
        }
        if (data.len() as i64) < GPS_BLOCK_SIZE {
            break;
        }
        if found != Found::FreeGps {
            // initialize variables for extracting metadata from this block
            et.vprint(0, "---- Extract Embedded ----\n");
            et.indent.push_str("| ");
            found = Found::FreeGps;
        }
        pos += match_start;
        data = data.slice(match_start as usize..);
        // make sure we have the full freeGPS record
        let mut len = be32(&data, 0);
        if len < 12 {
            len = 12;
        } else {
            let more = len - data.len() as i64;
            if more > 0 {
                let Some(d) = raf.read_exact(more) else { break };
                data = [&data[..], &d[..]].concat().into();
            }
            if et.verbose() != 0 {
                et.verbose_dir("GPS", None, Some(len));
                et.verbose_dump(&data, DumpOpts { data_pos: pos + data_pos, ..DumpOpts::default() });
            }
            let mut dir = DirInfo {
                data_pt: Some(data.clone()),
                data_pos: Some(pos + data_pos),
                dir_len: Some(len),
                ..DirInfo::default()
            };
            process_free_gps(et, &mut dir, stream_table());
            et.set("FoundGPSByScan", 1);
            // (some formats change the data)
            data = dir.data();
        }
        pos += len;
        undefined = len > data.len() as i64;
        if undefined {
            perl::warn("substr outside of string\n"); // (a format without zeros at the end)
        }
        rest = pstr::substr_from(&data, len).into();
    }
    found
}
