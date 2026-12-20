// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Apple.pm`.

use super::plist::process_binary_plist;
use super::xmp_struct::serialize_struct;
use crate::engine::dirinfo::DirInfo;
use crate::engine::ExifTool;
use crate::perl::Sv;

/// Convert from binary PLIST format to a tag value we can use. The byte order is that of the
/// property list afterwards. (ExifTool tries to restore it with `$et->SetByteOrder($oldOrder)`,
/// but this isn't a method, so it does nothing. This only matters for little-endian maker notes
/// if a value is converted while they are written.)
///
/// @perl Image::ExifTool::Apple::ConvertPLIST
fn convert_plist(et: &mut ExifTool, val: &Sv) -> Sv {
    let mut dir = DirInfo { data_pt: Some(val.to_pstr()), ..DirInfo::default() }.with("NoVerboseDir", 1);
    process_binary_plist(et, &mut dir, None);
    let mut val = dir.get("Value");
    if val.as_hash().is_some() && !et.options.struct_.truthy() {
        val = serialize_struct(et, &val).into();
    }
    val
}

crate::subs! { "Image::ExifTool::Apple" =>
    Val ConvertPLIST = |et, a| convert_plist(et, &a[0]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::PStr;

    fn convert(hex: &str, structured: bool) -> Sv {
        let data: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
        let mut et = ExifTool::new();
        et.options.struct_ = i64::from(structured).into();
        convert_plist(&mut et, &Sv::from(PStr::from(data)))
    }

    /// The values are those of ExifTool.
    #[test]
    fn property_lists() {
        let hash = "62706c6973743030d20102030751625161a3040506100123400400000000000053787c79d10809516309080d0f1115172024272\
                    90000000000000101000000000000000a0000000000000000000000000000002a";
        assert_eq!(convert(hash, false).to_text(), "{a={c=False},b=[1,2.5,x||y]}");
        let val = convert(hash, true);
        assert_eq!(val.get("b").at(2).to_text(), "x|y");
        assert_eq!(val.get("a").get("c").to_text(), "False");

        let list = "62706c6973743030a301020310011002557468726565080c0e10000000000000010100000000000000040000000000000000000\
                    0000000000016";
        let val = convert(list, false);
        assert_eq!([val.at(0), val.at(1), val.at(2), val.at(3)].map(|v| v.to_text()), ["1", "2", "three", ""]);

        let text = "62706c697374303054746578740800000000000001010000000000000001000000000000000000000000000000\
                    0d";
        assert_eq!(convert(text, false).to_text(), "text");
        let negative = "62706c6973743030d10102546f6e6c7913fffffffffffffffd080b1000000000000001010000000000000003000000000000\
                        00000000000000000019";
        assert_eq!(convert(negative, false).to_text(), "{only=18446744073709551613}");
        assert!(convert("0102", false).is_undef());
        assert!(convert("", false).is_undef());
    }
}
