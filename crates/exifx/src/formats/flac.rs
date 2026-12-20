// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `FLAC.pm`: Free Lossless Audio Codec files, and bit streams in general.

use crate::engine::binary::{byte_order, get32u, get8u, set_byte_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{table, Table};
use crate::engine::tag::TagId;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};
use crate::{outf, rx};

crate::subs! { "Image::ExifTool::FLAC" =>
    Process ProcessBitStream = process_bit_stream;
    Process ProcessFLAC = |et, dir, _| process_flac(et, dir);
}

/// Process information in a bit stream. The tag IDs are like "Bit004-013".
///
/// The byte order is used to determine the ordering of bits in the stream: for `MM` bit 0
/// is most significant, for `II` it is least significant. This can handle arbitrarily wide
/// values (eg. 8-byte or larger integers).
///
/// @perl Image::ExifTool::FLAC::ProcessBitStream
pub fn process_bit_stream(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    let verbose = et.options.verbose.truthy();
    let order = byte_order();
    if verbose {
        et.vprint(0, format!("  + [BitStream directory, {len} bytes, '{}' order]\n", order.name()));
    }
    let mut tags: Vec<PStr> = table.keys().iter().map(TagId::to_pstr).collect();
    tags.sort_unstable();
    for tag in tags {
        let Some(m) = rx!(r"^Bit(\d+)-?(\d+)?").captures(&tag) else { continue };
        // start/end bit numbers in stream
        let b1 = m.int(1);
        let b2 = if m.int(2) != 0 { m.int(2) } else { b1 };
        let (i1, i2) = (b1 / 8, b2 / 8); // start/end byte numbers
        if i2 >= len {
            break;
        }
        let mut val = Sv::Undef;
        let mut extra = None;
        // if Format is unspecified, convert the specified number of bits to an unsigned integer,
        // otherwise allow handle_tag to convert whole bytes the normal way (via an undefined value)
        if table.info(&tag).and_then(|t| t.format()).is_none_or(|f| f.is_empty()) {
            let (v, masks) = bits(&data, start, (b1, b2), order);
            val = v;
            if verbose && (b1 % 8 != 0 || b2 % 8 != 7) {
                extra = Some(PStr::from(format!(", Mask=0x{masks}")));
            }
        }
        let p = Parms { data_pos: dir.data_pos, extra, ..Parms::at(&data, start + i1, i2 - i1 + 1) };
        et.handle_tag_with(table, &tag, val, p);
    }
    1
}

/// Value of a range of bits as an unsigned number, and the masks applied to the bytes in hex.
fn bits(data: &[u8], start: i64, (b1, b2): (i64, i64), order: Order) -> (Sv, String) {
    let (i1, i2) = (b1 / 8, b2 / 8);
    let (f1, f2) = (b1 % 8, b2 % 8); // start/end bit numbers within each byte
    let mut val = Sv::Int(0);
    let mut masks = String::new();
    let mut mask = 0xffi64;
    // loop from high byte to low byte
    // (FLAC is big-endian, but little-endian bit streams are used by other modules)
    for n in 0..=i2 - i1 {
        let i = if order == Order::Big { i1 + n } else { i2 - n };
        mask = 0xff;
        if order == Order::Big {
            if i == i1 {
                mask &= 0xff >> f1; // mask off high bits in first word (0 is high bit)
            }
            if i == i2 {
                mask &= 0xff << (7 - f2); // mask off low bits in last word (7 is low bit)
            }
        } else {
            if i == i1 {
                mask &= 0xff << f1; // mask off low bits in first word (0 is low bit)
            }
            if i == i2 {
                mask &= 0xff >> (7 - f2); // mask off high bits in last word (7 is high bit)
            }
        }
        val = num::add(&num::mul(&val, &Sv::Int(256)), &Sv::Int(mask & get8u(data, i + start)));
        masks += &format!("{mask:02x}");
    }
    // shift word down until low bit is in position 0
    while mask != 0 && mask & 1 == 0 {
        val = num::div(&val, &Sv::Int(2)).unwrap_or_default();
        mask >>= 1;
    }
    (val, masks)
}

/// Extract information from a FLAC file. Returns 1 on success, 0 if this wasn't a valid
/// FLAC file.
///
/// @perl Image::ExifTool::FLAC::ProcessFLAC
pub fn process_flac(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // must first check for leading/trailing ID3 information
    if !et.flag("DoneID3") {
        crate::engine::table::require("Image::ExifTool::ID3");
        if super::id3::process_id3(et, dir) != 0 {
            return 1;
        }
    }
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check FLAC signature
    if raf.read(4) != "fLaC" {
        return 0;
    }
    et.set_file_type();
    set_byte_order("MM");
    let table = table("FLAC::Main");
    let mut err = false;
    // read next metadata block header
    while let Some(head) = raf.read_exact(4) {
        let flag = get8u(&head, 0);
        let size = get32u(&head, 0) & 0x00ff_ffff;
        let Some(buff) = raf.read_exact(size) else {
            err = true;
            break;
        };
        let last = flag & 0x80 != 0; // last-metadata-block flag
        let tag = flag & 0x7f; // tag bits
        let pos = raf.tell() - size;
        if et.options.verbose.truthy() {
            outf!(et.options.text_out, "FLAC metadata block, type {tag}:\n");
            et.verbose_dump(&buff, DumpOpts { data_pos: pos, ..DumpOpts::default() });
        }
        et.handle_tag_with(table, tag, &buff, Parms { data_pos: Some(pos), ..Parms::at(&buff, 0, size) });
        if last {
            break; // all done if this is set
        }
    }
    if err {
        et.warn("Format error in FLAC file");
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_ranges() {
        let d = b"\x12\x34\x56\x78\x9a\xbc\xde\xf0\x12\x34";
        let big = |a, b| {
            let (v, m) = bits(d, 0, (a, b), Order::Big);
            (v.to_text(), m)
        };
        let little = |a, b| {
            let (v, m) = bits(d, 0, (a, b), Order::Little);
            (v.to_text(), m)
        };
        assert_eq!(big(0, 15), ("4660".into(), "ffff".into()));
        assert_eq!(big(4, 13), ("141".into(), "0ffc".into()));
        assert_eq!(big(3, 3), ("1".into(), "10".into()));
        assert_eq!(big(0, 71), ("3.3581272767073e+20".into(), "ffffffffffffffffff".into()));
        assert_eq!(little(0, 15), ("13330".into(), "ffff".into()));
        assert_eq!(little(4, 13), ("833".into(), "3ff0".into()));
        assert_eq!(little(1, 1), ("1".into(), "02".into()));
    }
}
