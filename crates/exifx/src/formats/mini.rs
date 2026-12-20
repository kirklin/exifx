// SPDX-License-Identifier: GPL-3.0-or-later
//! The 'mini' box of mif3 low-overhead HEIF and AVIF files (`Mini.pm`, "SlimHEIF").
//!
//! The box starts with a header of bit fields. Which fields there are depends on the values of
//! the fields before them. It is followed by up to 11 chunks of data without any more structure,
//! and three of these contain metadata: the ICC profile, EXIF and XMP.
//!
//! Reference: <https://github.com/MediaArea/MediaInfoLib>

use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{get_tag_table, Table};
use crate::engine::ExifTool;
use crate::perl::zlib::{self, Inflate, Status, Wrap};
use crate::perl::{PStr, Sv};
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::Mini" =>
    Process Process_mini = process_mini;
    Write Write_mini = write_mini;
}

/// Values of the header fields by name.
type Vars = FxHashMap<&'static str, i64>;

/// Largest chunk of metadata for a header without and with `large_metadata_flag`.
const MAX_SIZE: usize = 0x400;
const MAX_LARGE_SIZE: usize = 0x100000;

/// The bit fields of the header, which are read or written (most-significant bit first).
struct Bits<'a> {
    data: Vec<u8>,
    /// Current position in bits
    pos: usize,
    vars: Vars,
    write: bool,
    /// Extract the values as tags of this table
    extract: Option<(&'a mut ExifTool, Table)>,
}

impl Bits<'_> {
    /// Value of a field that was read before (0 if there isn't one).
    fn var(&self, name: &str) -> i64 {
        self.vars.get(name).copied().unwrap_or(0)
    }

    /// Read or write a field. Returns false if there is no data left.
    fn field(&mut self, count: usize, name: &'static str) -> bool {
        if self.write {
            self.set(count, self.var(name));
            return true;
        }
        let Some(val) = self.get(count) else { return false };
        self.vars.insert(name, val);
        if let Some((et, table)) = &mut self.extract {
            let parms = Parms { make_tag_info: 2, ..Parms::default() };
            et.handle_tag_with(*table, name, val, parms);
        }
        true
    }

    /// Skip bits, or write zeros.
    fn skip(&mut self, count: usize) {
        if self.write {
            self.set(count, 0);
        } else {
            self.get(count);
        }
    }

    /// Get bits from current position in data block.
    ///
    /// @perl Image::ExifTool::Mini::GetBits
    fn get(&mut self, count: usize) -> Option<i64> {
        let end = self.pos + count;
        if end > self.data.len() * 8 {
            return None;
        }
        let val = (self.pos..end).fold(0, |val, i| (val << 1) | i64::from(self.data[i / 8] >> (7 - i % 8) & 1));
        self.pos = end;
        Some(val)
    }

    /// Set bits at current position in data block.
    ///
    /// @perl Image::ExifTool::Mini::SetBits
    fn set(&mut self, count: usize, val: i64) {
        for i in (0..count).rev() {
            if self.pos.is_multiple_of(8) {
                self.data.push(0);
            }
            if let Some(byte) = self.data.last_mut() {
                *byte |= ((val >> i & 1) as u8) << (7 - self.pos % 8);
            }
            self.pos += 1;
        }
    }
}

/// Read or write the header. Returns the sizes of all chunks (the first one is the header), or
/// `None` if there isn't enough data.
///
/// @perl Image::ExifTool::Mini::Process_mini
fn header(bits: &mut Bits<'_>) -> Option<Vec<i64>> {
    bits.field(2, "mini_version");
    bits.field(1, "explicit_codec_types_flag");
    bits.field(1, "float_flag");
    bits.field(1, "full_range_flag");
    bits.field(1, "alpha_flag");
    bits.field(1, "explicit_cicp_flag");
    bits.field(1, "hdr_flag");
    bits.field(1, "icc_flag");
    bits.field(1, "exif_flag");
    bits.field(1, "xmp_flag");
    bits.field(2, "chroma_subsampling");
    bits.field(3, "orientation_minus1");
    if !bits.field(1, "large_dimensions_flag") {
        return None;
    }
    let dimension_size = if bits.var("large_dimensions_flag") != 0 { 15 } else { 7 };
    bits.field(dimension_size, "width_minus1");
    bits.field(dimension_size, "height_minus1");
    skip_chroma(bits, "chroma_subsampling");
    if bits.var("float_flag") != 0 {
        bits.field(2, "bit_depth_log2_minus4");
    } else {
        bits.field(1, "high_bit_depth_flag");
        if bits.var("high_bit_depth_flag") != 0 {
            bits.field(3, "bit_depth_minus_9");
        }
    }
    if bits.var("alpha_flag") != 0 {
        bits.field(1, "alpha_is_premultiplied");
    }
    if bits.var("explicit_cicp_flag") != 0 {
        bits.field(8, "colour_primaries");
        bits.field(8, "transfer_characteristics");
        if bits.var("chroma_subsampling") != 0 {
            bits.field(8, "matrix_coefficients");
        }
    }
    if bits.var("explicit_codec_types_flag") != 0 {
        bits.field(32, "infe_type");
        bits.field(32, "codec_config_type");
    }
    if bits.var("hdr_flag") != 0 {
        bits.field(1, "gainmap_flag");
        if bits.var("gainmap_flag") != 0 {
            gainmap(bits, dimension_size);
        }
    }
    if ["icc_flag", "exif_flag", "xmp_flag", "gainmap_flag"].iter().any(|flag| bits.var(flag) != 0) {
        bits.field(1, "large_metadata_flag");
    } else {
        bits.vars.insert("large_metadata_flag", 0);
    }
    bits.field(1, "large_codec_config_flag");
    bits.field(1, "large_item_data_flag");
    let metadata_size = if bits.var("large_metadata_flag") != 0 { 20 } else { 10 };
    let config_size = if bits.var("large_codec_config_flag") != 0 { 12 } else { 3 };
    let data_size = if bits.var("large_item_data_flag") != 0 { 28 } else { 15 };
    if bits.var("icc_flag") != 0 {
        bits.field(metadata_size, "icc_data_size_minus1");
    }
    if bits.var("tmap_icc_flag") != 0 {
        bits.field(metadata_size, "tmap_icc_data_size_minus1");
    }
    if bits.var("gainmap_flag") != 0 {
        bits.field(metadata_size, "gainmap_metadata_size");
        bits.field(data_size, "gainmap_item_data_size");
        if bits.var("gainmap_item_data_size") != 0 {
            bits.field(config_size, "gainmap_item_codec_config_size");
        }
    }
    bits.field(config_size, "main_item_codec_config_size");
    if !bits.field(data_size, "main_item_data_size_minus1") {
        return None;
    }
    if bits.var("alpha_flag") != 0 {
        bits.field(data_size, "alpha_item_data_size");
        if bits.var("alpha_item_data_size") != 0 {
            bits.field(config_size, "alpha_item_codec_config_size");
        }
    }
    if bits.var("exif_flag") != 0 || bits.var("xmp_flag") != 0 {
        bits.field(1, "exif_xmp_compressed_flag");
    } else {
        bits.vars.insert("exif_xmp_compressed_flag", 0);
    }
    if bits.var("exif_flag") != 0 {
        bits.field(metadata_size, "exif_data_size_minus1");
    }
    if bits.var("xmp_flag") != 0 {
        bits.field(metadata_size, "xmp_data_size_minus1");
    }
    Some(chunk_sizes(bits))
}

/// Skip the position of the chroma samples.
fn skip_chroma(bits: &mut Bits<'_>, name: &str) {
    match bits.var(name) {
        1 => {
            bits.skip(1);
            bits.skip(1);
        }
        2 => bits.skip(1),
        _ => {}
    }
}

/// The part of the header for a gain map.
fn gainmap(bits: &mut Bits<'_>, dimension_size: usize) {
    bits.field(dimension_size, "gainmap_width_minus1");
    bits.field(dimension_size, "gainmap_height_minus1");
    bits.field(8, "gainmap_matrix_coefficients");
    bits.field(1, "gainmap_full_range_flag");
    bits.field(2, "gainmap_chroma_subsampling");
    skip_chroma(bits, "gainmap_chroma_subsampling");
    bits.field(1, "gainmap_float_flag");
    if bits.var("gainmap_float_flag") != 0 {
        bits.field(2, "gainmap_bit_depth_log2_minus4");
    } else {
        bits.field(1, "gainmap_high_bit_depth_flag");
        if bits.var("gainmap_high_bit_depth_flag") != 0 {
            bits.field(3, "gainmap_bit_depth_minus9");
        }
    }
    bits.field(1, "tmap_icc_flag");
    bits.field(1, "tmap_explicit_cicp_flag");
    if bits.var("tmap_explicit_cicp_flag") != 0 {
        bits.field(8, "tmap_colour_primaries");
        bits.field(8, "tmap_transfer_characteristics");
        bits.field(8, "tmap_matrix_coefficients");
        bits.field(1, "tmap_full_range_flag");
    }
}

/// Sizes of all chunks from the fields of the header.
fn chunk_sizes(bits: &Bits<'_>) -> Vec<i64> {
    let minus1 = |name: &str| bits.vars.get(name).map_or(0, |n| n + 1);
    vec![
        bits.pos.div_ceil(8) as i64,                 // 0) header chunk
        bits.var("main_item_codec_config_size"),     // 1) main item codec config chunk
        bits.var("alpha_item_codec_config_size"),    // 2) alpha codec config chunk
        bits.var("gainmap_item_codec_config_size"),  // 3) gainmap coded config chunk
        minus1("icc_data_size_minus1"),              // 4) icc profile chunk
        minus1("tmap_icc_data_size_minus1"),         // 5) tmap icc chunk
        bits.var("gainmap_metadata_size"),           // 6) gainmap metadata chunk
        bits.var("alpha_item_data_size"),            // 7) alpha chunk
        bits.var("gainmap_item_data_size"),          // 8) gainmap chunk
        minus1("main_item_data_size_minus1"),        // 9) main item data chunk
        minus1("exif_data_size_minus1"),             // 10) exif chunk
        minus1("xmp_data_size_minus1"),              // 11) xmp chunk
    ]
}

/// Offsets of all chunks, and the end of the last one.
fn chunk_offsets(sizes: &[i64]) -> (Vec<i64>, i64) {
    let mut end = 0;
    let mut offsets = Vec::new();
    for size in sizes {
        offsets.push(end);
        end += size;
    }
    (offsets, end)
}

/// IDs of the tags for the chunks with metadata.
const METADATA: [&str; 3] = ["icc", "exif", "xmp"];

/// Read a 'mini' box of a mif3 file.
///
/// @perl Image::ExifTool::Mini::Process_mini
pub fn process_mini(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    et.verbose_dir("Mini", None, Some(data.len() as i64));
    // need documentation for the msf3 mini box
    if et.get("FileType").str_eq("MSF3") {
        et.warn("Can't yet read msf3 mini metadata");
        return 1;
    }
    let extract = Some((&mut *et, table));
    let mut bits = Bits { data: data.to_vec(), pos: 0, vars: Vars::default(), write: false, extract };
    let Some(sizes) = header(&mut bits) else { return 0 };
    let is_compressed = bits.var("exif_xmp_compressed_flag") != 0;
    let (offsets, end) = chunk_offsets(&sizes);
    // process the metadata chunks (icc, exif and xmp)
    for id in METADATA {
        let Some(tag) = table.info(id) else { continue };
        let i = tag.int("Index") as usize; // get chunk number in 'mini' box
        let (Some(&start), Some(&size)) = (offsets.get(i), sizes.get(i)) else { continue };
        if size == 0 || start + size > data.len() as i64 {
            continue;
        }
        let mut parms = Parms::at(&data, start, size);
        if tag.flag("Compressible") && is_compressed {
            match inflate(et, &tag.name(), &data.substr(start, size)) {
                Some((data, _)) => parms = Parms::at(&data, 0, data.len() as i64),
                None => continue,
            }
        }
        parms.name = Some(tag.name());
        et.processed.clear(); // (bypass recursion protection)
        et.handle_tag_with(table, id, Sv::Undef, parms);
    }
    if end != data.len() as i64 {
        et.warn("Unexpected mini box size");
    }
    1
}

/// Inflate data block. Also returns the data that follows it, or `None` after a warning.
///
/// @perl Image::ExifTool::Mini::Inflate
fn inflate(et: &mut ExifTool, name: &PStr, data: &PStr) -> Option<(PStr, PStr)> {
    et.vprint(0, [et.indent.as_bytes(), b"[Inflating compressed ", &name[..], b"]\n"].concat());
    let mut inflate = Inflate::new(Wrap::Zlib);
    match inflate.inflate(data) {
        (out, Status::StreamEnd) => Some((out.into(), inflate.unused().into())),
        _ => {
            et.warn([b"Error inflating ", &name[..]].concat());
            None
        }
    }
}

/// Deflate data block. (This can't fail here.)
///
/// @perl Image::ExifTool::Mini::Deflate
fn deflate(et: &mut ExifTool, name: &PStr, data: &PStr) -> PStr {
    et.vprint(0, [et.indent.as_bytes(), b"[Deflating ", &name[..], b" metadata]\n"].concat());
    zlib::deflate(data).into()
}

/// A chunk to write.
enum Chunk {
    /// The original data
    Old(PStr),
    New(PStr),
}

impl Chunk {
    fn data(&self) -> &PStr {
        match self {
            Chunk::Old(data) | Chunk::New(data) => data,
        }
    }
}

/// State while a box is written.
struct Writer {
    vars: Vars,
    chunks: Vec<Chunk>,
    was_compressed: bool,
    is_compressed: bool,
    /// Largest size of metadata for this header
    max_size: usize,
    /// Is there compressed and uncompressed EXIF or XMP in the new box?
    has_compressed: bool,
    has_uncompressed: bool,
}

/// Write a 'mini' box. Returns `None` if nothing changed.
///
/// @perl Image::ExifTool::Mini::Write_mini
pub fn write_mini(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    if !et.w.edits_dir("Mini") {
        return None;
    }
    let data = dir.data();
    // read only the bitstream header
    let mut bits = Bits { data: data.to_vec(), pos: 0, vars: Vars::default(), write: false, extract: None };
    let sizes = header(&mut bits).filter(|sizes| chunk_offsets(sizes).1 == data.len() as i64);
    let Some(sizes) = sizes else {
        et.warn("Format error in mif3 mini box");
        return None;
    };
    let was_compressed = bits.var("exif_xmp_compressed_flag") != 0;
    let (offsets, _) = chunk_offsets(&sizes);
    let mut writer = Writer {
        chunks: offsets.iter().zip(&sizes).map(|(start, size)| Chunk::Old(data.substr(*start, *size))).collect(),
        was_compressed,
        is_compressed: was_compressed,
        max_size: if bits.var("large_metadata_flag") != 0 { MAX_LARGE_SIZE } else { MAX_SIZE },
        has_compressed: false,
        has_uncompressed: false,
        vars: bits.vars,
    };
    // set compressed flag according to Compress option setting
    if let Some(compress) = et.option("Compress").defined() {
        writer.is_compressed = compress.truthy();
        writer.vars.insert("exif_xmp_compressed_flag", compress.truthy().into());
    }
    writer.set_orientation(et, table);
    // edit ICC, EXIF and XMP chunks
    // (this is fairly straightforward, but dealing with changing the compression
    //  flag and/or compression/decompression failures complicates things somewhat)
    for id in METADATA {
        writer.edit_chunk(et, table, id);
    }
    if et.w.changed == 0 {
        return None; // rewrite original data if nothing changed
    }
    writer.finish(et)
}

impl Writer {
    /// Set Orientation if specified.
    fn set_orientation(&mut self, et: &mut ExifTool, table: Table) {
        let Some(tag) = table.info("orientation_minus1") else { return };
        let Some(nv) = et.get_new_value_hash(&tag, None) else { return };
        let Some(val) = et.get_new_value(&nv) else { return };
        let old = self.vars.get("orientation_minus1").copied().unwrap_or(0);
        if et.is_overwriting(&nv, Some(&old.into())) != 0 && val.to_num() != old as f64 {
            self.vars.insert("orientation_minus1", val.to_int());
            et.w.changed += 1;
        }
    }

    /// Edit one chunk of metadata.
    fn edit_chunk(&mut self, et: &mut ExifTool, table: Table, id: &'static str) {
        let Some(tag) = table.info(id) else { return };
        let Some(sub_dir) = tag.sub_dir() else { return };
        let i = tag.int("Index") as usize; // chunk number
        let name = tag.name();
        let compressible = tag.flag("Compressible");
        let edit_dir = et.w.edits_dir(&name);
        // edit this chunk if compressible and the compression changed
        let new_compression = compressible && self.is_compressed != self.was_compressed;
        let Some(mut old) = self.chunks.get(i).map(|c| c.data().clone()) else { return };
        if !et.w.adds_dir(&name) && (old.is_empty() || !(edit_dir || new_compression)) {
            return;
        }
        let mut old_data = old.clone();
        if compressible && self.was_compressed && !old.is_empty() {
            match inflate(et, &name, &old) {
                // (the compressed data is used up)
                Some((data, rest)) => (old_data, old) = (data, rest),
                None => return,
            }
        }
        let old_changed = et.w.changed;
        let mut new = None;
        if edit_dir {
            let Some(sub_table) = sub_dir.tag_table.as_ref().and_then(get_tag_table) else { return };
            let mut dir = DirInfo::from_data(old_data.clone());
            new = et.write_directory_with(&mut dir, sub_table, sub_dir.write_proc.as_ref());
        }
        // re-use original data if nothing changed (eg. avoid unnecessary restructuring)
        if et.w.changed == old_changed {
            new = Some(old_data.clone());
        }
        et.w.changed = old_changed; // (we'll handle this later)
        let new = match new {
            Some(new) if new != old_data => new,
            // the data for this chunk didn't change, so unless the
            // compression changed, just rewrite the original data
            _ if !new_compression => return,
            // use old data if necessary to change compression
            new => new.unwrap_or(old),
        };
        let new = if compressible && self.is_compressed && !new.is_empty() { deflate(et, &name, &new) } else { new };
        if new.len() > self.max_size {
            if new.len() > MAX_LARGE_SIZE {
                let text = if self.is_compressed { "" } else { ", try using the Compress option" };
                et.warn([&name[..], b" too large to write", text.as_bytes()].concat());
                return;
            }
            et.vprint(
                0,
                [et.indent.as_bytes(), b"[Setting large_metadata_flag due to ", &name[..], b"]\n"].concat(),
            );
            self.vars.insert("large_metadata_flag", 1);
            self.max_size = MAX_LARGE_SIZE;
        }
        self.replace(id, i, compressible, new);
        et.w.changed += 1; // success!
    }

    /// Replace a chunk of metadata.
    fn replace(&mut self, id: &str, i: usize, compressible: bool, data: PStr) {
        let (flag, size) = match id {
            "icc" => ("icc_flag", "icc_data_size_minus1"),
            "exif" => ("exif_flag", "exif_data_size_minus1"),
            _ => ("xmp_flag", "xmp_data_size_minus1"),
        };
        self.vars.insert(flag, (!data.is_empty()).into());
        if data.is_empty() {
            self.chunks[i] = Chunk::Old(data);
            return;
        }
        self.vars.insert(size, data.len() as i64 - 1);
        self.chunks[i] = Chunk::New(data);
        if compressible {
            self.has_compressed |= self.is_compressed;
            self.has_uncompressed |= !self.is_compressed;
        }
    }

    /// Build the new box.
    fn finish(mut self, et: &mut ExifTool) -> Option<PStr> {
        // account for unedited EXIF or XMP in the compression flags
        for chunk in &self.chunks[10..] {
            // if this chunk wasn't changed, the compression state is same as original
            if matches!(chunk, Chunk::Old(data) if !data.is_empty()) {
                self.has_compressed |= self.was_compressed;
                self.has_uncompressed |= !self.was_compressed;
            }
        }
        // verify the compression status of EXIF and XMP (it is possible to be
        // inconsistent if we had an inflate/deflate error in one of the types)
        if (self.has_compressed && !self.is_compressed) || (self.has_uncompressed && self.is_compressed) {
            et.error("Compression error when writing Mini box");
        }
        // rebuild mini box header
        let mut bits = Bits { data: Vec::new(), pos: 0, vars: self.vars, write: true, extract: None };
        header(&mut bits)?;
        let mut out = bits.data;
        // add back all blocks (block 0 header is already there)
        for chunk in &self.chunks[1..] {
            out.extend_from_slice(chunk.data());
        }
        Some(out.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(data: &[u8], write: bool) -> Bits<'static> {
        Bits { data: data.to_vec(), pos: 0, vars: Vars::default(), write, extract: None }
    }

    #[test]
    fn read_bits() {
        let mut bits = bits(&[0xa5, 0x0f, 0xff, 0x01], false);
        assert_eq!((bits.get(1), bits.get(3), bits.get(6)), (Some(1), Some(2), Some(0x14)));
        assert_eq!((bits.get(20), bits.pos), (Some(0x3ffc0), 30));
        assert_eq!((bits.get(3), bits.pos), (None, 30));
        assert_eq!((bits.get(2), bits.get(1)), (Some(1), None));
    }

    #[test]
    fn write_bits() {
        let mut bits = bits(&[], true);
        for (count, val) in [(1, 1), (3, 2), (6, 0x14), (20, 0x3ff01), (2, 5)] {
            bits.set(count, val);
        }
        assert_eq!((&bits.data[..], bits.pos), (&[0xa5, 0x0f, 0xfc, 0x05][..], 32));
    }
}
