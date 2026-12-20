// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DJI.pm`.

use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::rx;

/// Process DJI beauty settings.
///
/// @perl Image::ExifTool::DJI::ProcessSettings
fn process_settings(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir(&dir.name()[..], None, Some(data.len() as i64));
    for setting in data.split(|c| *c == b';') {
        let mut parts = setting.split(|c| *c == b'=');
        if let (Some(id), Some(val)) = (parts.next(), parts.next()) {
            et.handle_tag_with(tags, PStr::from(id), val, Parms { make_tag_info: 1, ..Parms::default() });
        }
    }
    1
}

/// Process DJI info: names and values in square brackets.
///
/// @perl Image::ExifTool::DJI::ProcessDJIInfo
fn process_dji_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let mut data = dir.data();
    let start = dir.start();
    if start != 0 {
        let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
        data = data.substr(start, len);
    }
    et.verbose_dir("DJIInfo", None, Some(data.len() as i64));
    for m in rx!(r"\G\[(.*?)\](?=(\[|$))"; "s").captures_iter(&data) {
        let mut parts = m[1].splitn(2, |c| *c == b':');
        let (Some(id), Some(val)) = (parts.next(), parts.next()) else { continue };
        let val = match rx!(r"^([\x20-\x7e]+)\0*$").captures(val) {
            Some(m) => Sv::from(m.pstr(1)),
            None => Sv::bin(val),
        };
        et.handle_tag_with(tags, PStr::from(id), val, Parms { make_tag_info: 1, ..Parms::default() });
    }
    1
}

crate::subs! { "Image::ExifTool::DJI" =>
    Process ProcessSettings = process_settings;
    Process ProcessDJIInfo = process_dji_info;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::out::OutFile;
    use crate::engine::table::table;

    /// Names of unknown tags that aren't ASCII are printed as they are in the file. (Expected
    /// output from ExifTool.)
    #[test]
    fn unknown_names() {
        let mut et = ExifTool::new();
        et.init();
        et.options.verbose = 1.into();
        et.options.text_out = OutFile::mem();
        et.indent.clear();
        let data = PStr::from(&b"[a\xe9b_c:12][ae_dbg_info:x]"[..]);
        let mut dir = DirInfo { data_pt: Some(data), ..DirInfo::default() };
        assert_eq!(process_dji_info(&mut et, &mut dir, table("DJI::Info")), 1);
        let expected = b"+ [DJIInfo directory, 25 bytes]\n[adding a\xe9b_c]\nAB_C = 12\nAEDebugInfo = x\n";
        assert_eq!(et.options.text_out.take(), PStr::from(&expected[..]));
    }
}
