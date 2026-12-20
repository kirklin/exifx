// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `BPG.pm`: BPG (Better Portable Graphics) images.

use crate::engine::binary::{get8u, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::Sv;

crate::subs! { "Image::ExifTool::BPG" =>
    Process ProcessBPG = process_bpg;
}

/// `Get_ue7($dataPt, $offset)`: read an integer of up to 32 bits stored with 7 bits per
/// byte. Returns the value (undef on error) and its size in bytes.
///
/// @perl Image::ExifTool::BPG::Get_ue7
pub fn get_ue7(data: &[u8], offset: i64) -> (Sv, i64) {
    let mut val = 0i64;
    for i in 0..5 {
        let Some(&byte) = usize::try_from(offset + i).ok().and_then(|p| data.get(p)) else { break };
        val = (val << 7) | i64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            if i == 4 && byte & 0x70 != 0 {
                break; // error if bits 32-34 are set
            }
            return (Sv::Int(val), i + 1); // this was the last byte
        }
        if i == 0 && byte == 0x80 {
            break; // error if first byte is 0x80
        }
    }
    (Sv::Undef, 0)
}

/// Extract information from a BPG image.
///
/// @perl Image::ExifTool::BPG::ProcessBPG
fn process_bpg(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid BPG file (21 bytes is maximum header length)
    let Some(header) = raf.read_exact(21).filter(|h| h.starts_with(b"BPG\xfb")) else { return 0 };
    et.set_file_type();

    set_order(Order::Big);
    let mut hdr = DirInfo::from_data(header).with("VarFormatData", Sv::list(Vec::new()));
    et.process_directory(&mut hdr, table("BPG::Main"));

    // all done unless extension flag is set
    if et.raw_value("Flags").to_int() & 0x0008 != 0 {
        // add the size of the variable-length integers to determine the position in the file
        let var_size = hdr.get("VarFormatData").as_list().and_then(|l| l.last().map(|v| v.at(1).to_int()));
        process_extensions(et, &raf, 9 + var_size.unwrap_or(0));
    }
    1
}

/// Read the extensions, which contain the metadata.
fn process_extensions(et: &mut ExifTool, raf: &Raf, mut data_pos: i64) {
    // read extension length
    let Some(buff) = raf.read_at(data_pos, 5) else {
        et.warn("Missing BPG extension data");
        return;
    };
    let (size, n) = get_ue7(&buff, 0);
    if size.is_undef() {
        et.warn("Corrupted BPG extension length");
        return;
    }
    let size = size.to_int();
    data_pos += n;
    if size > 10_000_000 {
        et.warn("BPG extension is too large");
        return;
    }
    let Some(buff) = raf.read_at(data_pos, size) else {
        et.warn("Truncated BPG extension");
        return;
    };
    let table = table("BPG::Extensions");
    // loop through the individual extensions
    let mut pos = 0;
    while pos < size {
        let ty = get8u(&buff, pos);
        pos += 1;
        // get length of this extension
        let (len, n) = get_ue7(&buff, pos);
        if len.is_undef() {
            et.warn("Corrupted BPG extension");
            break;
        }
        let mut len = len.to_int();
        pos += n; // point to start of data for this extension
        if pos + len > size {
            et.warn("Invalid BPG extension size");
            break;
        }
        if !table.contains(ty) {
            et.warn_minor(format!("Unrecognized BPG extension {ty} ({len} bytes)"), 1);
            pos += len;
            continue;
        }
        // libbpg (in my opinion) incorrectly copies the padding byte after the
        // "EXIF\0" APP1 header to the start of the BPG EXIF extension, so issue a
        // minor warning and ignore the padding if we find it before the TIFF header
        if ty == 1 && len > 3 && matches!(&buff.substr(pos + 1, 2)[..], b"II" | b"MM") {
            et.warn_minor("Ignored extra byte at start of EXIF extension", 1);
            pos += 1;
            len -= 1;
        }
        let parms = Parms { data_pos: Some(data_pos), parent: Some("BPG".into()), ..Parms::at(&buff, pos, len) };
        et.handle_tag_with(table, ty, Sv::Undef, parms);
        pos += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_length_integers() {
        let val = |d: &[u8]| {
            let (v, n) = get_ue7(d, 0);
            (v.defined().map(|v| v.to_int()), n)
        };
        assert_eq!(val(&[0x05]), (Some(5), 1));
        assert_eq!(val(&[0x81, 0x00]), (Some(128), 2));
        assert_eq!(val(&[0x8f, 0xff, 0xff, 0xff, 0x7f]), (None, 0)); // more than 32 bits
        assert_eq!(val(&[0x8f, 0xff, 0xff, 0xff, 0x0f]), (Some(4_294_967_183), 5));
        assert_eq!(val(&[0x80, 0x01]), (None, 0));
        assert_eq!(val(&[0x81]), (None, 0));
        assert_eq!(val(&[]), (None, 0));
        assert_eq!(get_ue7(&[0xff, 0x81, 0x01], 1).1, 2);
    }
}
