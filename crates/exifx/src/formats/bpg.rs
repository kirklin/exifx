// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `BPG.pm`.

crate::subs! { "Image::ExifTool::BPG" =>
}

use crate::perl::Sv;

/// `Get_ue7($dataPt, $offset)`: read an exponential Golomb-like integer. Returns the
/// value (undef on error) and its size.
///
/// @perl Image::ExifTool::BPG::Get_ue7
pub fn get_ue7(data: &[u8], offset: i64) -> (Sv, i64) {
    let mut val = 0i64;
    for i in 0..5 {
        let Some(&b) = usize::try_from(offset + i).ok().and_then(|p| data.get(p)) else {
            break;
        };
        val = (val << 7) | i64::from(b & 0x7f);
        if b & 0x80 == 0 {
            return (Sv::Int(val), i + 1);
        }
    }
    (Sv::Undef, 0)
}
