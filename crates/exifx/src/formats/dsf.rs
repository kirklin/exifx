// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DSF.pm`: DSD Stream Files.

use crate::engine::binary::{get64u, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::PStr;

crate::subs! { "Image::ExifTool::DSF" =>
    Process ProcessDSF = |et, dir, _| process_dsf(et, dir);
}

/// Process DSF audio file. Returns 1 on success, 0 if this wasn't a valid DSF file.
///
/// @perl Image::ExifTool::DSF::ProcessDSF
pub fn process_dsf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid DSF file
    let Some(head) = raf.read_exact(40) else { return 0 };
    if !head.starts_with(b"DSD \x1c\0\0\0\0\0\0\0") || !head[28..].starts_with(b"fmt ") {
        return 0;
    }
    et.set_file_type(); // set the FileType tag
    set_byte_order("II");
    let fmt_len = get64u(&head, 32);
    let fmt = if fmt_len > 12 && fmt_len < 1000 { raf.read_exact(fmt_len - 12) } else { None };
    let Some(fmt) = fmt else {
        et.warn("Error reading DSF fmt chunk");
        return 1;
    };
    let file_size = get64u(&head, 12);
    let meta_pos = get64u(&head, 20);

    // process the DSF 'fmt ' chunk
    let buff = PStr::from([&head[28..], &fmt[..]].concat());
    let len = buff.len() as i64;
    let mut d = DirInfo { data_pt: Some(buff), dir_start: Some(0), dir_len: Some(len), ..DirInfo::default() };
    et.process_binary_data(&mut d, table("DSF::Main"));

    // process ID3v2 if it exists
    let meta_len = file_size.wrapping_sub(meta_pos);
    if meta_pos > 0 && meta_len > 0 && meta_len < 20_000_000 && raf.seek(meta_pos, 0) {
        if let Some(buff) = raf.read_exact(meta_len) {
            d.data_pt = Some(buff);
            d.data_pos = Some(meta_pos);
            d.dir_len = Some(meta_len);
            et.process_directory(&mut d, table("ID3::Main"));
        }
    }
    1
}
