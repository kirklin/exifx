// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Minolta.pm`.

use crate::perl::Sv;
use crate::{pdata, psprintf};

/// Print conversion for the white balance.
///
/// @perl Image::ExifTool::Minolta::ConvertWhiteBalance
fn convert_white_balance(val: &Sv) -> Sv {
    let names = pdata!("Minolta.pm/minoltaWhiteBalance");
    if let Some(name) = names.lookup(val.to_pstr()) {
        return name.to_sv();
    }
    let v = val.to_int();
    if v & 0xffff_0000 == 0 {
        return format!("Unknown ({})", val.to_text()).into();
    }
    // the A2 values can be shifted by +- 3 settings, where
    // each setting adds or subtracts 0x0010000 (ref 2)
    let kind = (v & 0xff00_0000) + 0x80_0000;
    match names.lookup_int(kind) {
        Some(name) => psprintf!("%s%+.8g", name.text(), (v - kind) as f64 / 65536.0).into(),
        None => psprintf!("Unknown (0x%x)", val).into(),
    }
}

crate::subs! { "Image::ExifTool::Minolta" =>
    Val ConvertWhiteBalance = |_, a| convert_white_balance(&a[0]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_balance() {
        for (val, want) in [
            (0x80_0000, "Auto"),
            (0x83_0000, "Auto+3"),
            (0x7f_8000, "Auto-0.5"),
            (0x0a80_0000, "Unknown (0xa800000)"),
            (5, "Custom"),
            (6, "Unknown (6)"),
        ] {
            assert_eq!(convert_white_balance(&Sv::Int(val)).to_text(), want);
        }
    }
}
