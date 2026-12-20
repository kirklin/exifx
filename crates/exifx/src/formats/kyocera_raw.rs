// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `KyoceraRaw.pm`.

use crate::engine::binary::set_byte_order;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::num::warn_undef;
use crate::perl::PStr;

/// Reverse the order of the characters in a string.
///
/// @perl Image::ExifTool::KyoceraRaw::ReverseString
fn reverse_string(s: &PStr) -> PStr {
    s.iter().rev().copied().collect::<Vec<u8>>().into()
}

/// Extract information from a Kyocera RAW image. Returns 0 if it isn't valid.
///
/// @perl Image::ExifTool::KyoceraRaw::ProcessRAW
pub fn process_raw(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    // (the header has 156 bytes)
    let Some(header) = dir.raf.as_ref().and_then(|raf| raf.read_exact(156)) else { return 0 };
    // validate Make string ('KYOCERA' reversed)
    if header.substr(0x19, 7) != "ARECOYK" {
        return 0;
    }
    et.set_file_type();
    set_byte_order("MM");
    let mut d = DirInfo { data_pos: Some(0), ..DirInfo::from_data(header) };
    et.process_directory(&mut d, table("KyoceraRaw::Main"));
    1
}

crate::subs! { "Image::ExifTool::KyoceraRaw" =>
    Val ReverseString = |_, a| {
        if a[0].is_undef() {
            warn_undef("unpack");
        }
        reverse_string(&a[0].to_pstr()).into()
    };
    Process ProcessRAW = |et, dir, _| process_raw(et, dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversing() {
        assert_eq!(reverse_string(&"ARECOYK".into()), "KYOCERA");
    }
}
