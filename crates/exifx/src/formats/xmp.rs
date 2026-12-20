// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `XMP.pm`.

crate::subs! { "Image::ExifTool::XMP" =>
}

use crate::engine::raf::Raf;
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::PStr;

/// `EscapeXML($str)`
///
/// @perl Image::ExifTool::XMP::EscapeXML
pub fn escape_xml(s: &PStr) -> PStr {
    s.clone() // TODO(port)
}

/// `RegisterNamespace($table)`: add the namespace of a table to the lookups, and make
/// the `NAMESPACE` of the table a string.
///
/// @perl Image::ExifTool::XMP::RegisterNamespace
pub fn register_namespace(table: Table) {
    let _ = table; // TODO(port)
}

/// `ScanForXMP($et, $raf)`: find XMP anywhere in a file. Returns true if there is any.
///
/// @perl Image::ExifTool::XMP::ScanForXMP
pub fn scan_for_xmp(et: &mut ExifTool, raf: &Raf) -> bool {
    let _ = (et, raf);
    false // TODO(port)
}

/// `DecodeBase64($str)`: binary data from base 64 text. The text ends at the first character
/// that isn't allowed; padding and white space are ignored.
///
/// @perl Image::ExifTool::XMP::DecodeBase64
pub fn decode_base64(s: &[u8]) -> PStr {
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3);
    let (mut bits, mut n) = (0u32, 0);
    let mut count = 0;
    for &b in s {
        let code = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b' ' | b'\t' | b'\n' | b'\r' | 0x0c => continue,
            _ => break,
        };
        count += 1;
        bits = bits << 6 | u32::from(code);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    // Perl decodes blocks of 60 characters. A single character left over in the last one is
    // taken as the length of another line of data, which is filled with zeros.
    if count % 60 > 1 && count % 4 == 1 {
        out.resize(out.len() + (bits & 0x3f) as usize, 0);
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(decode_base64(b"aGVsbG8="), "hello");
        assert_eq!(decode_base64(b"aGVs\nbG8 h\0abc"), "hello!");
        assert_eq!(decode_base64(b"aGVsbG8hIQ"), "hello!!");
        assert_eq!(decode_base64(b"a"), "");
        assert_eq!(decode_base64(b"=="), "");
        assert_eq!(decode_base64(&[b'/'; 61]), [0xff; 45][..]);
        assert_eq!(decode_base64(b"////D"), b"\xff\xff\xff\0\0\0");
        assert_eq!(decode_base64(b"////A"), b"\xff\xff\xff");
    }
}
