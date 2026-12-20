// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ITC.pm`: iTunes Cover Flow artwork files.

use crate::engine::binary::set_byte_order;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

crate::subs! { "Image::ExifTool::ITC" =>
    Process ProcessITC = |et, dir, _| process_itc(et, dir);
}

/// Process an iTunes Cover Flow (ITC) file. Returns 1 on success, 0 if this wasn't a valid
/// ITC file.
///
/// @perl Image::ExifTool::ITC::ProcessITC
pub fn process_itc(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let mut rtn = 0;
    let mut err = false;
    // loop through all blocks in this image
    loop {
        // read the block header
        let buff = raf.read(8);
        if buff.len() != 8 {
            // no error if we reached the EOF normally
            if buff.is_empty() {
                err = false;
            }
            break;
        }
        let size = be32(&buff);
        let tag = buff.slice(4..);
        if rtn != 0 {
            if !(8..0x8000_0000).contains(&size) {
                break;
            }
        } else {
            // check to be sure this is a valid ITC image
            // (first block must be 'itch')
            if tag != "itch" || !(0x1c..0x10000).contains(&size) {
                break;
            }
            et.set_file_type();
            set_byte_order("MM");
            rtn = 1; // this is an ITC file
            err = true; // format error unless we read to EOF
        }
        let ok = if tag == "itch" {
            let pos = raf.tell();
            // (this is the size of remaining data in block)
            raf.read_exact(size - 8).map(|d| process_block(et, "ITC Header", d, pos, "ITC::Header")).is_some()
        } else if tag == "item" {
            process_item(et, &raf, size).is_some()
        } else {
            et.vprint(0, [b"Unknown ", &tag[..], format!(" block ({size} bytes)\n").as_bytes()].concat());
            raf.seek(size - 8, 1)
        };
        if !ok {
            break;
        }
    }
    if err {
        et.warn("ITC file format error");
    }
    rtn
}

/// `unpack('N', $data)`
fn be32(d: &[u8]) -> i64 {
    d.iter().take(4).fold(0, |n, b| n << 8 | i64::from(*b))
}

fn process_block(et: &mut ExifTool, name: &str, data: PStr, pos: i64, tab: &str) {
    let mut dir =
        DirInfo { dir_name: Some(name.into()), data_pt: Some(data), data_pos: Some(pos), ..DirInfo::default() };
    et.process_directory(&mut dir, table(tab));
}

/// Process an 'item' block. `None` if it isn't valid.
fn process_item(et: &mut ExifTool, raf: &Raf, size: i64) -> Option<()> {
    // don't want to read the entire item data (includes image)
    if size <= 12 {
        return None;
    }
    let mut len = be32(&raf.read_exact(4)?);
    if len < 0xd0 || len > size {
        return None;
    }
    let size = size - len; // size of data after item header
    len -= 12; // length of remaining item header
    // read in 4-byte blocks until we find the null terminator
    // (this is just a guess about how to parse this variable-length part)
    while len >= 4 {
        let Some(b) = raf.read_exact(4) else { break };
        len -= 4;
        if b == b"\0\0\0\0" {
            break;
        }
    }
    if len < 4 {
        return None;
    }
    let pos = raf.tell();
    let buff = raf.read_exact(len)?;
    if len < 0xb4 || buff.substr(0xb0, 4) != "data" {
        et.warn("Parsing error. Please submit this ITC file for testing");
        return None;
    }
    process_block(et, "ITC Item", buff, pos, "ITC::Item");
    // extract embedded image
    let pos = pos + len;
    if size > 0 {
        let info = et.get_tag_info(table("ITC::Main"), "data")?;
        let image = et.extract_binary(pos, size, Some(&info.name().to_text()));
        et.found_tag(&info, Sv::new_ref(image.into()));
        // skip the rest of the block if necessary
        if !raf.seek(pos + size, 0) {
            return None;
        }
    }
    Some(())
}
