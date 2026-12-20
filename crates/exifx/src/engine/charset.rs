// SPDX-License-Identifier: GPL-3.0-or-later
//! Character sets (`Charset.pm`): converting text between encodings.

use super::binary::Order;
use super::ExifTool;
use crate::pdata;
use crate::perl::PStr;

/// `$charsetName{lc $name}`: standard name of a character set.
pub fn charset_name(name: &[u8]) -> Option<PStr> {
    pdata!("Image::ExifTool::charsetName").lookup(name.to_ascii_lowercase()).map(|n| n.to_pstr())
}

/// `Image::ExifTool::Charset::Decompose($et, $val, $charset, $byteOrder)`: Unicode
/// code points of a string.
///
/// @perl Image::ExifTool::Charset::Decompose
pub fn decompose(et: Option<&mut ExifTool>, val: &[u8], charset: &str, order: Option<Order>) -> Vec<u32> {
    let _ = (et, charset, order);
    val.iter().map(|&b| u32::from(b)).collect() // TODO(port)
}

/// `Image::ExifTool::Charset::Recompose($et, $chars, $charset, $byteOrder)`: string in a
/// character set from Unicode code points.
///
/// @perl Image::ExifTool::Charset::Recompose
pub fn recompose(et: Option<&mut ExifTool>, chars: &[u32], charset: &str, order: Option<Order>) -> PStr {
    let _ = (et, charset, order);
    chars.iter().filter_map(|&c| char::from_u32(c)).collect::<String>().into() // TODO(port)
}

/// `IsUTF8($val)`: 0 if the string is plain ASCII, -1 if it isn't valid UTF-8, 1 if
/// it is, or 2 if it has characters that need more than 16 bits. With `trunc`, the
/// last character may be incomplete.
///
/// @perl Image::ExifTool::IsUTF8
pub fn is_utf8(val: &[u8], trunc: bool) -> i64 {
    let _ = trunc;
    match std::str::from_utf8(val) {
        Ok(_) if val.is_ascii() => 0,
        Ok(s) => if s.chars().any(|c| c as u32 > 0xffff) { 2 } else { 1 },
        Err(_) => -1,
    } // TODO(port)
}

/// `FixUTF8($val, $bad)`: replace invalid characters of UTF-8 text.
///
/// @perl Image::ExifTool::XMP::FixUTF8
pub fn fix_utf8(val: &mut PStr, bad: Option<&[u8]>) -> bool {
    let _ = (val, bad);
    false // TODO(port)
}

/// `Decode(undef, $val, $from, $fromOrder, $to, $toOrder)`: convert between two
/// character sets, for use where there is no ExifTool object.
pub fn convert(val: &PStr, from: &str, from_order: Option<Order>, to: &str, to_order: Option<Order>) -> PStr {
    let _ = (from, from_order, to, to_order);
    val.clone() // TODO(port)
}

impl ExifTool {
    /// `$self->Decode($val, $from)`: convert text to the character set of the
    /// `Charset` option (UTF-8 by default).
    pub fn decode(&mut self, val: &PStr, from: &str) -> PStr {
        self.decode_order(val, from, None)
    }

    /// `$self->Decode($val, $from, $byteOrder)`: for UTF-16 and other sets with a byte
    /// order. The default is the current byte order.
    pub fn decode_order(&mut self, val: &PStr, from: &str, order: Option<Order>) -> PStr {
        self.decode_to(val, Some(from), order, None, None)
    }

    /// `$self->Decode($val, $from, $fromOrder, $to, $toOrder)`
    ///
    /// @perl Image::ExifTool::Decode
    pub fn decode_to(
        &mut self,
        val: &PStr,
        from: Option<&str>,
        from_order: Option<Order>,
        to: Option<&str>,
        to_order: Option<Order>,
    ) -> PStr {
        let _ = (from, from_order, to, to_order);
        val.clone() // TODO(port)
    }

    /// `$self->Encode($val, $to, $toOrder)`: convert text from the character set of the
    /// `Charset` option.
    ///
    /// @perl Image::ExifTool::Encode
    pub fn encode(&mut self, val: &PStr, to: &str, order: Option<Order>) -> PStr {
        self.decode_to(val, None, None, Some(to), order)
    }
}
