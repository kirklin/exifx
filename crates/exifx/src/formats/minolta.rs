// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Minolta.pm`.

use crate::perl::num::{self, numify_named, warn_undef_var};
use crate::perl::Sv;
use crate::{pcat, pdata, psprintf};

/// Print conversion for the white balance.
///
/// @perl Image::ExifTool::Minolta::ConvertWhiteBalance
fn convert_white_balance(val: &Sv) -> Sv {
    let names = pdata!("Minolta.pm/minoltaWhiteBalance");
    if val.is_undef() {
        warn_undef_var("$val", "hash element");
    }
    if let Some(name) = names.lookup(val.to_pstr()) {
        return name.to_sv();
    }
    numify_named(val, "$val", "bitwise and (&)");
    if num::to_uv(val) & 0xffff_0000 == 0 {
        if val.is_undef() {
            warn_undef_var("$val", "concatenation (.) or string");
        }
        return psprintf!(&pcat!["Unknown (", val.to_pstr(), ")"]).into();
    }
    // the A2 values can be shifted by +- 3 settings, where
    // each setting adds or subtracts 0x0010000 (ref 2)
    let val = val.numify();
    let kind = (num::to_uv(&val) & 0xff00_0000) as i64 + 0x80_0000;
    match names.lookup_int(kind) {
        Some(name) => psprintf!("%s%+.8g", name.text(), num::sub(&val, &kind.into()).to_num() / 65536.0).into(),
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
        for (val, want) in [
            ("8388608.5", "Auto+7.6293945e-06"),
            ("16777216.75", "Daylight-127.99999"),
            ("1e400", "Unknown (0xInf)"),
            ("inf", "Unknown (inf)"),
            ("100%d", "Unknown (1000)"),
            ("", "Unknown ()"),
        ] {
            assert_eq!(convert_white_balance(&val.into()).to_text(), want);
        }
    }
}
