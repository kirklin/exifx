// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteXMP.pl`.

use crate::engine::ExifTool;
use crate::formats::xmp::Attrs;
use crate::perl::PStr;
use crate::{pdata, rx};

crate::subs! { "Image::ExifTool::XMP" =>
}

/// `CaptureXMP($et, $propList, $val, $attrs)`: called by the XML parser for each property while
/// XMP is read in order to change it.
///
/// @perl Image::ExifTool::XMP::CaptureXMP
pub fn capture_xmp(et: &mut ExifTool, props: &mut Vec<PStr>, val: &PStr, attrs: Attrs) {
    let _ = (et, props, val, attrs); // TODO(port)
}

/// Validate XMP packet and set read (`r`) or read/write (`w`) mode. The header and trailer of
/// the packet are added if necessary. Returns true if the XMP is good.
///
/// @perl Image::ExifTool::XMP::ValidateXMP
pub fn validate_xmp(xmp: &mut PStr, mode: char) -> bool {
    // remove leading comment if it exists
    if let Some(new) = rx!(r"^\s*<!--.*?-->\s*"; "s").replace(xmp, |_| PStr::EMPTY) {
        *xmp = new;
    }
    if !rx!(r"^\0*<\0*\?\0*x\0*p\0*a\0*c\0*k\0*e\0*t").is_match(xmp) {
        if !rx!("^<x(mp)?:x[ma]pmeta").is_match(xmp) {
            return false;
        }
        // add required xpacket header/trailer
        let (open, close) = (pdata!("$WriteXMP.pl/pktOpen").to_pstr(), pdata!("$WriteXMP.pl/pktCloseW").to_pstr());
        *xmp = [&open[..], xmp, &close].concat().into();
    }
    let start = xmp.len().saturating_sub(32);
    // check for proper xpacket trailer and set r/w mode if necessary
    let end = rx!(r#"(e\0*n\0*d\0*=\0*['"]\0*)([rw])(\0*['"]\0*\?\0*>)"#);
    let Some(pos) = end.captures(&xmp[start..]).and_then(|m| Some(start + m.span(2)?.start)) else { return false };
    if xmp[pos] != mode as u8 {
        let mut data = xmp.to_vec();
        data[pos] = mode as u8;
        *xmp = data.into();
    }
    true
}
