// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing TIFF files: headers and byte order. The IFDs are written by [`super::exif`].

use crate::engine::binary::{byte_order, set_byte_order, set_order, Order};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{warn, PStr, Sv};

impl ExifTool {
    /// `$self->SetPreferredByteOrder($default)`: set the byte order for new information, and
    /// return it. This is the first one of these that is given:
    ///
    /// 1. the ByteOrder option
    /// 2. the new value for ExifByteOrder
    /// 3. `default`
    /// 4. the byte order of the maker notes in the last file read
    /// 5. big endian
    ///
    /// @perl Image::ExifTool::SetPreferredByteOrder
    pub fn set_preferred_byte_order(&mut self, default: Option<Order>) -> Order {
        let maker_notes = self.w.maker_note_byte_order.unwrap_or(Order::Big);
        let given = Some(self.options.byte_order.clone()).filter(Sv::truthy);
        let given = given.or_else(|| self.get_new_extra("ExifByteOrder").0.filter(Sv::truthy));
        match given.map(|v| v.to_pstr()) {
            Some(order) => {
                if !set_byte_order(&order) {
                    if self.verbose() != 0 {
                        warn([b"Invalid byte order '", &order[..], b"'\n"].concat());
                    }
                    set_order(maker_notes);
                }
            }
            None => {
                set_order(default.unwrap_or(maker_notes));
            }
        }
        byte_order()
    }

    /// `$self->IsRawType()`: 1 if the file being written is a RAW image, 2 for CR3 files, 0
    /// for others.
    ///
    /// @perl Image::ExifTool::IsRawType
    pub fn is_raw_type(&self) -> i64 {
        pdata!("Writer.pl/rawType").lookup(self.str("FileType")).map_or(0, |n| n.to_int())
    }
}

/// `MakeTiffHeader($width, $height, $components, $bits, $resolution, $colorMap)`: header that
/// makes a TIFF file from raw image data. The samples must be little-endian if they have more
/// than 8 bits.
///
/// `resolution` is 72 by default. `color_map` is the palette (all red values, then green, then
/// blue) with 8 or 16 bits for each value.
///
/// @perl Image::ExifTool::MakeTiffHeader
pub fn make_tiff_header(
    width: i64,
    height: i64,
    components: i64,
    bits: i64,
    resolution: Option<i64>,
    color_map: Option<&[u8]>,
) -> PStr {
    let short = |n: i64| (n as u16).to_le_bytes();
    let long = |n: i64| (n as u32).to_le_bytes();
    let colors = 1usize.checked_shl(bits.clamp(0, 63) as u32).unwrap_or(0);
    let map: Vec<u8> = match color_map {
        // convert to short
        Some(m) if m.len() == 3 * colors => m.iter().flat_map(|&b| [b, b]).collect(),
        Some(m) if m.len() == 6 * colors => m.to_vec(),
        _ => Vec::new(),
    };
    let has_map = !map.is_empty();
    let shift = if has_map { 12 } else { 0 }; // offset due to ColorMap IFD entry
    // (the values of BitsPerSample follow the IFD if there are 3 components)
    let bits_value = if components == 1 { bits } else { 0xb6 + shift };
    let interpretation = match (has_map, components) {
        (true, _) => 3,
        (false, 1) => 1,
        _ => 2,
    };
    let data_start = 0xcc + shift + map.len() as i64;
    let size = width.wrapping_mul(height).wrapping_mul(components).wrapping_mul((bits + 7) / 8);
    // tag ID, format (3 = int16u, 4 = int32u, 5 = rational64u), count, value
    let mut entries = vec![
        (0xfe, 4, 1, 0),                    // SubfileType = 0
        (0x100, 4, 1, width),               // ImageWidth
        (0x101, 4, 1, height),              // ImageHeight
        (0x102, 3, components, bits_value), // BitsPerSample
        (0x103, 3, 1, 1),                   // Compression = 1
        (0x106, 3, 1, interpretation),      // PhotometricInterpretation
        (0x111, 4, 1, data_start),          // StripOffsets
        (0x115, 3, 1, components),          // SamplesPerPixel
        (0x116, 4, 1, height),              // RowsPerStrip
        (0x117, 4, 1, size),                // StripByteCounts
        (0x11a, 5, 1, 0xbc + shift),        // XResolution
        (0x11b, 5, 1, 0xc4 + shift),        // YResolution
        (0x11c, 3, 1, 1),                   // PlanarConfiguration = 1
        (0x128, 3, 1, 2),                   // ResolutionUnit = 2
    ];
    // (the number of entries doesn't include the ColorMap)
    let mut out = [&b"II\x2a\0\x08\0\0\0"[..], &short(entries.len() as i64)].concat();
    if has_map {
        entries.push((0x140, 3, 3 * colors as i64, 0xd8)); // ColorMap
    }
    for (id, format, count, value) in entries {
        out.extend_from_slice(&short(id));
        out.extend_from_slice(&short(format));
        out.extend_from_slice(&long(count));
        out.extend_from_slice(&long(value));
    }
    out.extend_from_slice(&[0; 4]); // (no IFD1)
    out.extend_from_slice(&short(bits).repeat(3)); // BitsPerSample value
    let resolution = resolution.filter(|r| *r != 0).unwrap_or(72);
    for _ in ["XResolution", "YResolution"] {
        out.extend_from_slice(&long(resolution));
        out.extend_from_slice(&long(1));
    }
    out.extend_from_slice(&map);
    out.into()
}

crate::subs! { "Image::ExifTool" =>
    Val MakeTiffHeader = |_, a| {
        let num = |i: usize| a.get(i).map_or(0, Sv::to_int);
        let map = a.get(5).filter(|m| m.truthy()).map(Sv::to_pstr);
        make_tiff_header(num(0), num(1), num(2), num(3), Some(num(4)), map.as_deref()).into()
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(components: i64, bits: i64, color_map: Option<&[u8]>) -> Vec<u8> {
        make_tiff_header(2, 2, components, bits, None, color_map).into_vec()
    }

    /// Compared with Perl.
    #[test]
    fn headers_of_tiff_files() {
        let h = make_tiff_header(640, 480, 3, 8, None, None);
        assert_eq!(h.len(), 204);
        assert_eq!(h[..10], b"II\x2a\0\x08\0\0\0\x0e\0"[..]);
        assert_eq!(h[0x2e..0x3a], b"\x02\x01\x03\0\x03\0\0\0\xb6\0\0\0"[..]);
        assert_eq!(h[0x7c - 6..0x82], b"\x17\x01\x04\0\x01\0\0\0\0\x10\x0e\0"[..]);
        assert_eq!(h[0xb2..], b"\0\0\0\0\x08\0\x08\0\x08\0\x48\0\0\0\x01\0\0\0\x48\0\0\0\x01\0\0\0"[..]);
        let h = make_tiff_header(70000, 3, 1, 16, Some(300), None);
        assert_eq!(h[0x2e..0x3a], b"\x02\x01\x03\0\x01\0\0\0\x10\0\0\0"[..]);
        assert_eq!(h[0xbc..], b"\x2c\x01\0\0\x01\0\0\0\x2c\x01\0\0\x01\0\0\0"[..]);
        // the palette is stored with 16 bits
        let short = header(1, 1, Some(b"\x01\x02\x03\x04\x05\x06"));
        assert_eq!(short.len(), 228);
        assert_eq!(short[0xb2..0xc2], b"\x40\x01\x03\0\x06\0\0\0\xd8\0\0\0\0\0\0\0"[..]);
        assert_eq!(short[0xd8..], b"\x01\x01\x02\x02\x03\x03\x04\x04\x05\x05\x06\x06"[..]);
        let long = header(1, 1, Some(b"\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c"));
        assert_eq!(long[..0xd8], short[..0xd8]);
        assert_eq!(long[0xd8..], b"\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c"[..]);
        // a palette with the wrong size is ignored
        assert_eq!(header(1, 1, Some(b"abc")), header(1, 1, None));
    }
}
