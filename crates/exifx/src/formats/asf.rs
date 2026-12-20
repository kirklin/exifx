// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ASF.pm`: ASF, WMA and WMV files.

use crate::perl::PStr;

crate::subs! { "Image::ExifTool::ASF" =>
    Val GetGUID = |_, a| a.first().map(|v| get_guid(&v.to_pstr())).into();
}

/// GUID as text from 16 bytes of binary data. Other data is returned unchanged.
///
/// @perl Image::ExifTool::ASF::GetGUID
pub fn get_guid(data: &PStr) -> PStr {
    let Ok(b) = <[u8; 16]>::try_from(&data[..]) else { return data.clone() };
    // (the first three numbers are stored in little-endian order)
    let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut s = String::with_capacity(36);
    for (n, i) in order.into_iter().enumerate() {
        if matches!(n, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s += &format!("{:02X}", b[i]);
    }
    s.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid() {
        let d = PStr::from(b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c");
        assert_eq!(get_guid(&d), "75B22630-668E-11CF-A6D9-00AA0062CE6C");
        assert_eq!(get_guid(&"abc".into()), "abc");
    }
}
