// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Red.pm`: Redcode R3D videos.

use crate::engine::binary::{be32, get16u, get8u, set_byte_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{PStr, Sv};

/// Process metadata from a Redcode R3D video. Returns 0 if this isn't a valid R3D file.
///
/// R3D file structure:
/// - each block starts with int32u block size followed by 4-byte block type
/// - first block type is either "RED1" (version 1) or "RED2" (version 2)
/// - blocks begin on even 0x1000 byte boundaries for version 2 files
///
/// @perl Image::ExifTool::Red::ProcessR3D
pub fn process_r3d(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // validate the file header
    let Some(header) = raf.read_exact(8) else { return 0 };
    let version = match header[..] {
        [0, 0, _, _, b'R', b'E', b'D', n @ (b'1' | b'2')] => n - b'0',
        _ => return 0,
    };
    let size = be32(&header, 0);
    if size < 8 {
        return 0;
    }
    et.set_file_type();
    set_byte_order("MM");
    let tags = table("Red::Main");
    let truncated = |et: &mut ExifTool| i64::from(et.warn("Truncated R3D file"));

    // read the first block of the file
    let Some(block) = raf.read_exact(size - 8) else { return truncated(et) };
    let mut data: PStr = [&header[..], &block].concat().into();

    // extract tags from the header
    let p = Parms { data_pt: Some(data.clone()), ..Parms::default() };
    et.handle_tag_with(tags, &format!("RED{version}")[..], Sv::Undef, p);

    // read the second block from a version 1 file because
    // the first block doesn't contain a Red directory
    let mut data_pos = 0;
    let mut pos;
    if version == 1 {
        // (read more than we need)
        data = raf.read(0x10000);
        if data.is_empty() {
            return truncated(et);
        }
        data_pos = size;
        pos = 0x22; // directory starts at offset 0x22
    } else {
        // calculate position of Red directory start
        pos = 0x44;
        if (data.len() as i64) < pos {
            return truncated(et);
        }
        pos += get8u(&data, 0x40) * 0x18; // skip "rdi" records
        pos += get8u(&data, 0x41) * 0x14; // skip "rda" records
        pos += get8u(&data, 0x42) * 0x10; // skip "rdx" records
    }
    let len = data.len() as i64;
    let mut dir_len = None;
    if pos + 8 <= len {
        dir_len = Some(get16u(&data, pos)); // get length of Red directory
        pos += 2; // skip length word
    }
    // do sanity check on the directory size (in case our assumptions were wrong)
    dir_len = dir_len.filter(|n| (300..10000).contains(n) && pos + n <= len);
    let end = if let Some(n) = dir_len {
        pos + n
    } else {
        // tag 0x1000 with length 0x000f should be near the directory start
        // (0xad sample is from github443)
        let is_start = |w: &[u8]| matches!(w, [0, 0x0f, 0x10, 0 | 0x06 | 0xad]);
        let Some(start) = data.windows(4).position(is_start) else {
            return i64::from(et.warn("Can't find Red directory. Please submit sample for testing"));
        };
        pos = start as i64;
        et.warn("This R3D file is different. Please submit a sample for testing");
        len
    };
    let indent = et.indent.clone();
    if et.verbose() > 0 {
        et.indent.push_str("| ");
        et.verbose_dir("Red", None, dir_len);
    }
    // process the first Red directory
    while pos + 4 <= end {
        let n = get16u(&data, pos);
        if n < 4 || pos + n > end {
            break;
        }
        let id = get16u(&data, pos + 2);
        // format is top 4 bits of tag ID (ref PH)
        let Some(format) = pdata!("Red.pm/redFormat").lookup_int(id >> 12) else {
            if dir_len.is_some() {
                et.warn("Unknown format code");
            }
            break;
        };
        let p = Parms {
            data_pos: Some(data_pos),
            format: Some(format.text().into()),
            ..Parms::at(&data, pos + 4, n - 4)
        };
        et.handle_tag_with(tags, id, Sv::Undef, p);
        pos += n;
    }
    et.indent = indent;
    1
}

crate::subs! { "Image::ExifTool::Red" =>
    Process ProcessR3D = |et, dir, _| process_r3d(et, dir);
}
