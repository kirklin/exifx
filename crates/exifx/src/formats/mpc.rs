// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MPC.pm`: Musepack audio files.

use crate::engine::ExifTool;
use crate::engine::binary::set_byte_order;
use crate::engine::dirinfo::DirInfo;
use crate::engine::modules::require;
use crate::engine::table::table;
use crate::engine::verbose::DumpOpts;

/// Extract information from an MPC file. Returns 1 on success, 0 if this wasn't a valid MPC
/// file.
pub fn process_mpc(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // must first check for leading ID3 information
    if !et.flag("DoneID3") {
        require("ID3");
        if super::id3::process_id3(et, dir) != 0 {
            return 1;
        }
    }
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check MPC signature
    let Some(buff) = raf.read_exact(32) else { return 0 };
    let Some(vers) = buff.strip_prefix(b"MP+").and_then(|b| b.first()) else { return 0 };
    et.set_file_type();

    // extract audio information (currently only from version 7 MPC files)
    if vers & 0x0f == 0x07 {
        set_byte_order("II");
        let pos = raf.tell() - 32;
        if et.options.verbose.truthy() {
            et.vprint(0, "MPC Header (32 bytes):\n");
            et.verbose_dump(&buff, DumpOpts { data_pos: pos, ..DumpOpts::default() });
        }
        let mut d = DirInfo { data_pt: Some(buff), data_pos: Some(pos), ..DirInfo::default() };
        et.process_directory(&mut d, table("MPC::Main"));
    } else {
        et.warn("Audio info currently not extracted from this version MPC file");
    }

    // process APE trailer if it exists
    require("APE");
    super::ape::process_ape(et, dir);
    1
}
