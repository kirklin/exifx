// SPDX-License-Identifier: GPL-3.0-or-later
//! Images stored in IFDs: thumbnails and previews.

use super::{format_bytes, format_number, number};
use crate::engine::binary::{byte_order, put32, set16, set32};
use crate::engine::table::table;
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{num, warn, PStr, Sv};
use crate::write::values::write_value;
use std::cell::Cell;

/// `GenerateTIFF($entries, $dataPt)`: TIFF file in the current byte order with one IFD
/// and the raw image data. The entries must be sorted by tag ID, with several values
/// separated by spaces.
///
/// @perl Image::ExifTool::Exif::GenerateTIFF
pub fn generate_tiff(entries: &[(i64, Sv)], image: &[u8]) -> Option<PStr> {
    let count = entries.len() as i64;
    let mut ifd = byte_order().name().as_bytes().to_vec();
    ifd.extend_from_slice(&set16(42));
    ifd.extend_from_slice(&set32(8));
    ifd.extend_from_slice(&set16(count));
    let mut values: Vec<u8> = Vec::new();
    let mut offset_pos = None;
    let tags = table("Exif::Main");
    for (id, val) in entries {
        let format = match tags.info(*id) {
            Some(t) => t.writable()?,
            None => "int32u".into(),
        };
        let val = write_value(val, &format.to_text(), Some(-1))?;
        let number = format_number(&format)?;
        ifd.extend_from_slice(&set16(*id));
        ifd.extend_from_slice(&set16(number));
        ifd.extend_from_slice(&set32(val.len() as i64 / format_bytes(number)));
        if *id == 0x111 {
            offset_pos = Some(ifd.len()); // (remember StripOffsets position)
        }
        if val.len() > 4 {
            ifd.extend_from_slice(&set32(10 + 12 * count + 4 + values.len() as i64));
            values.extend_from_slice(&val);
        } else {
            ifd.extend_from_slice(&val);
            ifd.resize(ifd.len() + 4 - val.len(), 0);
        }
    }
    ifd.extend_from_slice(&[0; 4]); // (no IFD1)
    let pos = offset_pos?;
    let start = ifd.len() + values.len();
    put32(start as i64, &mut ifd, pos);
    Some([&ifd[..], &values, image].concat().into())
}

/// Tags needed to rebuild a TIFF image, with the numbers of the values that were used as such.
struct TiffValues(Vec<(&'static str, Sv, Cell<Option<f64>>)>);

impl TiffValues {
    /// Find the values in the same group as a SubfileType tag. `None` if one is missing.
    fn find(et: &ExifTool, group: &str, compression: &Sv) -> Option<TiffValues> {
        const TAGS: [&str; 10] = [
            "ImageWidth",
            "ImageHeight",
            "BitsPerSample",
            "PhotometricInterpretation",
            "StripOffsets",
            "SamplesPerPixel",
            "RowsPerStrip",
            "StripByteCounts",
            "PlanarConfiguration",
            "Orientation",
        ];
        let mut vals = vec![("Compression", compression.clone(), Cell::default())];
        for tag in TAGS {
            let default = || matches!(tag, "PlanarConfiguration" | "Orientation").then_some(Sv::Int(1));
            vals.push((tag, et.find_value(tag, group).defined().or_else(default)?, Cell::default()));
        }
        Some(TiffValues(vals))
    }

    fn get(&self, tag: &str) -> Sv {
        self.0.iter().find(|v| v.0 == tag).map_or(Sv::Undef, |v| v.1.clone())
    }

    /// Number of a value. Like in Perl, only the first use of a value that isn't one gives a
    /// warning.
    fn number(&self, tag: &str, op: &str) -> f64 {
        let Some((_, val, known)) = self.0.iter().find(|v| v.0 == tag) else { return 0.0 };
        let n = known.get().unwrap_or_else(|| number(val, op));
        known.set(Some(n));
        n
    }

    fn list(&self, tag: &str) -> Vec<Sv> {
        split_words(&self.get(tag).to_pstr()).into_iter().map(Sv::from).collect()
    }

    /// Bytes in one row of the image.
    fn row_bytes(&self) -> i64 {
        let bytes = |bits| ((number(&bits, "addition (+)") + 7.0) / 8.0).trunc();
        let sizes = self.list("BitsPerSample").into_iter().map(bytes);
        sizes.map(|n| self.number("ImageWidth", "multiplication (*)") * n).sum::<f64>() as i64
    }

    /// Is this a preview, and not only a thumbnail?
    fn is_large(&self) -> bool {
        self.number("ImageWidth", "numeric gt (>)") > 256.0
    }

    /// Read the strips of the image.
    fn read_image(&self, et: &mut ExifTool, row_bytes: i64) -> Option<Vec<u8>> {
        let sizes = self.list("StripByteCounts");
        let mut data = Vec::new();
        for (i, offset) in self.list("StripOffsets").into_iter().enumerate() {
            let expected = row_bytes as f64 * self.number("RowsPerStrip", "multiplication (*)");
            let size = sizes.get(i).unwrap_or(&Sv::Undef);
            if number(size, "numeric eq (==)") != expected {
                return None;
            }
            data.extend_from_slice(&et.extract_binary(offset, size.to_int(), None)?);
        }
        Some(data)
    }

    /// Entries for the IFD of a file with only this image.
    fn entries(&self, row_bytes: i64) -> Vec<(i64, Sv)> {
        let height = self.get("ImageHeight");
        let size = num::mul(&num::numify_warn(&height, "multiplication (*)"), &row_bytes.into());
        vec![
            (0x0fe, 0.into()),                              // SubfileType = 0
            (0x100, self.get("ImageWidth")),                // ImageWidth
            (0x101, height.clone()),                        // ImageHeight
            (0x102, self.get("BitsPerSample")),             // BitsPerSample
            (0x103, self.get("Compression")),               // Compression
            (0x106, self.get("PhotometricInterpretation")), // PhotometricInterpretation
            (0x111, 0.into()),                              // StripOffsets (will be adjusted later)
            (0x112, self.get("Orientation")),               // Orientation
            (0x115, self.get("SamplesPerPixel")),           // SamplesPerPixel
            (0x116, height.clone()),                        // RowsPerStrip
            (0x117, size),                                  // StripByteCounts
            (0x11a, 72.into()),                             // XResolution = 72
            (0x11b, 72.into()),                             // YResolution = 72
            (0x11c, self.get("PlanarConfiguration")),       // PlanarConfiguration
            (0x128, 2.into()),                              // ResolutionUnit = 2
        ]
    }
}

/// Rebuild uncompressed TIFF thumbnails and previews as separate files in the current
/// byte order. Returns the first small image with the family 0 and 1 groups of its IFD.
/// The others are stored as PreviewTIFF.
///
/// @perl Image::ExifTool::Exif::RebuildTIFF
pub fn rebuild_tiff(et: &mut ExifTool) -> Option<(PStr, PStr, PStr)> {
    if et.file_type == "RWZ" {
        return None;
    }
    let mut found = None;
    for i in 0.. {
        let key: PStr = if i == 0 { "SubfileType".into() } else { format!("SubfileType ({i})").into() };
        let Some(subfile_type) = et.value.get(&key).filter(|v| v.is_defined()).cloned() else { break };
        // (no warning for EXIF tags: their RawConv has made a number of the value before)
        let is_exif = et.get_group(&key, 0) == "EXIF";
        let subfile_type = if is_exif { subfile_type.to_num() } else { number(&subfile_type, "numeric eq (==)") };
        if subfile_type != 1.0 {
            continue; // (not a reduced-resolution image)
        }
        let group = et.get_group(&key, 1);
        let group = group.to_text();
        let compression = et.find_value("Compression", &group);
        if compression.is_undef() {
            warn("Use of uninitialized value $cmp in numeric eq (==)\n");
            continue;
        }
        if number(&compression, "numeric eq (==)") != 1.0 {
            continue; // (compressed)
        }
        let Some(vals) = TiffValues::find(et, &group, &compression) else { continue };
        let row_bytes = vals.row_bytes();
        let Some(image) = vals.read_image(et, row_bytes) else { continue };
        let tiff = generate_tiff(&vals.entries(row_bytes), &image);
        let Some(tiff) = tiff else {
            et.warn(format!("Invalid {}TIFF data", if vals.is_large() { "Preview" } else { "Thumbnail" }));
            continue;
        };
        let (g0, g1) = (et.get_group(&key, 0), et.get_group(&key, 1));
        if found.is_some() || vals.is_large() {
            et.found_tag_in("PreviewTIFF", Sv::bin(tiff), Some(g0), Some(g1));
        } else {
            found = Some((tiff, g0, g1));
        }
    }
    found
}

/// `ExtractImage($self, $offset, $len, $tag)`: an image from the EXIF data or the file, or
/// a "Binary data" message if it wasn't requested. `None` if it can't be read.
///
/// @perl Image::ExifTool::Exif::ExtractImage
pub fn extract_image(et: &mut ExifTool, offset: &Sv, len: &Sv, tag: Option<&str>) -> Option<PStr> {
    // no image if length is zero, and don't try to extract binary from XMP file
    if !len.truthy() || et.file_type == "XMP" {
        return None;
    }
    // take data from EXIF block if possible
    let mut used = [false; 2];
    let image = match image_in_exif(et, offset, len, &mut used) {
        Some(i) => i,
        None => {
            let image = et.extract_block(offset, len, used, tag)?;
            fix_a100_thumbnail(et, offset.to_int(), len.to_int(), tag, &image).unwrap_or(image)
        }
    };
    et.validate_image(image, tag.unwrap_or_default())
}

/// An image that is inside of the EXIF data. `used` tells if the offset and the length were
/// converted to numbers for this.
fn image_in_exif(et: &ExifTool, offset: &Sv, len: &Sv, used: &mut [bool; 2]) -> Option<PStr> {
    let (data, pos) = (et.patches.apply(et.exif_data.as_ref()?), et.exif_pos?);
    used[0] = true;
    // (these numbers may have a fraction)
    let start = num::numify_warn(offset, "numeric ge (>=)").to_num();
    if start < pos as f64 {
        return None;
    }
    used[1] = true;
    let len = num::numify_warn(len, "addition (+)").to_num();
    let is_inside = start + len <= (pos + data.len() as i64) as f64;
    is_inside.then(|| data.substr((start - pos as f64) as i64, len as i64))
}

/// Patch for incorrect ThumbnailOffset in some Sony DSLR-A100 ARW images.
fn fix_a100_thumbnail(et: &mut ExifTool, offset: i64, len: i64, tag: Option<&str>, image: &[u8]) -> Option<PStr> {
    if tag != Some("ThumbnailImage")
        || et.tiff_type != "ARW"
        || et.str("Model") != "DSLR-A100"
        || offset >= 0x10000
        || image.starts_with(b"Binary data")
        || image.starts_with(b"\xff\xd8\xff")
    {
        return None;
    }
    let image = et.extract_binary(offset + 0x10000, len, tag).filter(|i| i.starts_with(b"\xff\xd8\xff"))?;
    let start = et.value.entry("ThumbnailOffset".into()).or_default();
    *start = num::add(start, &Sv::Int(0x10000));
    et.warn_minor("Adjusted incorrect A100 ThumbnailOffset", 1);
    Some(image)
}
