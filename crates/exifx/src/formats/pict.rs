// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PICT.pm`: Apple PICT images.
//!
//! A PICT image is a list of drawing commands (opcodes). They are only read if the verbose or
//! unknown option is set: there is no metadata in them except for a preview image.

use crate::data::{Kind, Node};
use crate::engine::binary::{be16, format_size, get_fixed32s, read_value, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::tag::TagRef;
use crate::engine::verbose::{hex_dump, DumpOpts};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::eval::Vars;
use crate::perl::{warn, Hv, PStr, Sv};

crate::subs! { "Image::ExifTool::PICT" =>
    Process ProcessPICT = process_pict;
}

/// Opcode at the end of a picture.
const END_OF_PICTURE: i64 = 0xff;

// ---- the header ----------------------------------------------------------------------

struct Header {
    /// Version of the format (1 or 2)
    version: usize,
    /// Is this an extended version 2 image? These contain the resolution, and the bounds are in
    /// 72-dpi equivalent units.
    resolution: Option<(f64, f64)>,
    width: i64,
    height: i64,
}

/// Read the header, or return `None` if this isn't a PICT image. This recognizes both PICT
/// files and PICT resources (PICT files have a 512-byte header that we ignore, but PICT
/// resources do not).
fn read_header(raf: &Raf) -> Option<Header> {
    let mut tried = false;
    let (bounds, version, resolution) = loop {
        let start = raf.read_exact(12)?;
        match be16(&start, 10) {
            0x1101 => break (start, 1, None), // check for PICT version 1 format
            0x0011 => {
                // check for PICT version 2 format
                let header = raf.read_exact(28)?;
                if header.starts_with(b"\x02\xff\x0c\x00\xff\xff") {
                    break (start, 2, None);
                }
                if header.starts_with(b"\x02\xff\x0c\x00\xff\xfe") {
                    break (start, 2, Some(header));
                }
            }
            _ => {}
        }
        if tried || !raf.seek(512, 0) {
            return None;
        }
        tried = true;
    };
    // the bounding rect is signed: top, left, bottom, right
    let [top, left, bottom, right] = [2, 4, 6, 8].map(|i| be16(&bounds, i) as i16 as i64);
    let (width, height) = (right - left, bottom - top);
    if width <= 0 || height <= 0 {
        return None;
    }
    set_order(Order::Big);
    let Some(header) = resolution else { return Some(Header { version, resolution: None, width, height }) };
    let (x, y) = (get_fixed32s(&header, 8), get_fixed32s(&header, 12));
    if x == 0.0 || y == 0.0 {
        return None;
    }
    let scale = |size: i64, res: f64| (size as f64 * res / 72.0 + 0.5) as i64;
    Some(Header { version, resolution: Some((x, y)), width: scale(width, x), height: scale(height, y) })
}

/// Read a PICT image.
///
/// @perl Image::ExifTool::PICT::ProcessPICT
fn process_pict(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(header) = read_header(&raf) else { return 0 };
    et.set_file_type();
    et.found_tag("ImageWidth", header.width);
    et.found_tag("ImageHeight", header.height);
    if let Some((x, y)) = header.resolution {
        et.found_tag("XResolution", x);
        et.found_tag("YResolution", y);
    }
    // don't extract image opcodes unless verbose
    let verbose = et.verbose();
    if verbose != 0 || et.options.unknown.truthy() {
        Reader { et, raf, verbose }.read_opcodes(&header);
    }
    1
}

// ---- opcodes ---------------------------------------------------------------------------

/// Tag for an opcode. The first of a range of reserved opcodes is defined in the table.
fn opcode_tag(et: &mut ExifTool, opcode: i64) -> Option<TagRef> {
    let main = table("PICT::Main");
    if let Some(tag) = et.get_tag_info(main, opcode) {
        return Some(tag);
    }
    // search for reserved tag info
    let limits: Vec<i64> = pdata!("@PICT.pm/reserved").items().map(Node::to_int).collect();
    let range = limits.as_chunks::<2>().0.iter().find(|r| opcode >= r[0])?;
    // (this only finds the first range, because the original stops at the first one that is
    // too low)
    if opcode > range[1] {
        return None;
    }
    et.get_tag_info(main, range[0])
}

/// Reads the values of opcodes, and prints them in verbose mode.
struct Reader<'a> {
    et: &'a mut ExifTool,
    raf: Raf,
    verbose: i64,
}

impl Reader<'_> {
    fn print(&self, text: impl AsRef<[u8]>) {
        if self.verbose != 0 {
            self.et.options.text_out.write(text.as_ref());
        }
    }

    /// Dump binary data in verbose mode.
    fn dump(&self, data: &[u8]) {
        if self.verbose > 2 {
            let max_len = if self.verbose < 4 { 96 } else { 0 };
            hex_dump(data, &DumpOpts { max_len, ..DumpOpts::default() }, &self.et.options.text_out);
        }
    }

    /// Read the opcodes of an image and their values.
    fn read_opcodes(&mut self, header: &Header) {
        let extended = if header.resolution.is_some() { " extended" } else { "" };
        self.print(format!("PICT version {}{extended}\n", header.version));
        while let Some(opcode) = self.next_opcode(header.version) {
            let Some(tag) = opcode_tag(self.et, opcode) else { break };
            if opcode == END_OF_PICTURE {
                self.print("End of picture\n");
                return;
            }
            let name = tag.name();
            let Some(format) = tag.format().filter(PStr::truthy) else {
                self.et.warn(format!("Missing format for {name}"));
                break;
            };
            // replace version number for version-dependent formats
            let mut format = format.to_text().into_owned();
            if format.ends_with('#') {
                format.pop();
                format += &header.version.to_string();
            }
            self.print(format!("Tag 0x{opcode:0width$x}, ", width = header.version * 2));
            let val = match split_count(&format) {
                Some((f, count)) => self.read_value(&name.to_text(), f, &Sv::from(count), 0),
                None => self.read_value(&name.to_text(), &format, &Sv::Int(1), 0),
            };
            let Some(val) = val else {
                self.et.warn(format!("Error reading {name} information"));
                break;
            };
            if name == "CompressedQuickTime" {
                self.find_preview(&val);
            }
        }
        self.et.warn("End of picture not found");
    }

    fn next_opcode(&self, version: usize) -> Option<i64> {
        if version == 1 {
            return self.raf.read_exact(1).map(|b| i64::from(b[0]));
        }
        // must start version 2 opcode on an even byte
        if self.raf.tell() & 1 != 0 {
            self.raf.read(1);
        }
        self.raf.read_exact(2).map(|b| be16(&b, 0))
    }

    /// Extract the JPEG image from the imageData of CompressedQuickTime.
    fn find_preview(&mut self, val: &Sv) {
        let data = val.get("imageData");
        if val.get("imageDescr").get("compressor").str_eq("Photo - JPEG") && data.is_scalar_ref() {
            if let Some(image) = self.et.validate_image(data.data(), "PreviewImage") {
                self.et.found_tag("PreviewImage", Sv::bin(image));
            }
        }
    }

    // ---- values ------------------------------------------------------------------------

    /// Read `count` values of a format, or structures. The result is a string, a reference to
    /// binary data, a hash (one structure) or a list of hashes. `None` on error.
    ///
    /// @perl Image::ExifTool::PICT::ReadPictValue
    fn read_value(&mut self, name: &str, format: &str, count: &Sv, level: usize) -> Option<Sv> {
        let indent = "  ".repeat(level);
        let is_single = count.to_num() == 1.0;
        let count_str = if is_single { String::new() } else { format!("[{}]", count.to_text()) };
        // no size if count is 0
        let size = if count.truthy() { format_size(format) } else { 0 };
        if size == 0 && count.truthy() && format != "null" {
            self.print(format!("{indent}{name} ({format}{count_str}):\n"));
            return self.read_structs(format, count, level + 1);
        }
        let val = if size == 0 { Some("".into()) } else { self.read_simple(format, count, size)? };
        self.print(format!("{indent}{name} ({format}{count_str})"));
        let Some(val) = val else {
            self.print(" = <undef>\n");
            return None;
        };
        if size == 0 {
            self.print("\n");
        } else if format == "binary" {
            self.print(" = <binary data>\n");
            self.dump(&val);
        } else {
            self.print([b" = ", &val[..], b"\n"].concat());
        }
        Some(if format == "binary" { Sv::bin(val) } else { val.into() })
    }

    /// Read and convert the data for `count` values. `None` if there isn't enough data, and
    /// `Some(None)` if there is no complete value.
    fn read_simple(&self, format: &str, count: &Sv, size: i64) -> Option<Option<PStr>> {
        let count = count.to_num();
        let data = self.raf.read_exact((count * size as f64) as i64)?;
        let val = read_value(&data, 0, format, Some(count as i64), Some(data.len() as i64));
        if count.fract() == 0.0 {
            return Some(val.defined().map(|v| v.to_pstr()));
        }
        // the size of a polygon may be odd: the last value is missing then
        Some((count > 1.0).then(|| [&val.to_pstr()[..], b" "].concat().into()))
    }

    /// Read `count` structures.
    fn read_structs(&mut self, format: &str, count: &Sv, level: usize) -> Option<Sv> {
        let fields: Vec<Node> = pdata!("PICT.pm/structs").lookup(format)?.items().collect();
        let mut list = Vec::new();
        let count = count.to_num();
        while (list.len() as f64) < count {
            let mut vals = Hv::new();
            for [name, format] in fields.as_chunks::<2>().0 {
                let name = name.text();
                let val = if format.kind() == Kind::Scalar {
                    // (an expression: this is the only one)
                    self.read_pix_data(name, vals.get(&b"pixMap"[..]), level)?
                } else if let Some((format, count)) = split_count(format.text()) {
                    let count = self.eval_count(count, &vals);
                    self.read_value(name, format, &count, level)?
                } else {
                    self.read_value(name, format.text(), &Sv::Int(1), level)?
                };
                vals.insert(name.into(), val);
            }
            list.push(Sv::hash(vals));
        }
        if count == 1.0 { list.pop() } else { Some(Sv::list(list)) }
    }

    /// Calculate the count of a field. It may depend on the fields before it (`%val`).
    fn eval_count(&mut self, count: &str, vals: &Hv) -> Sv {
        if let Ok(n) = count.parse::<i64>() {
            return n.into();
        }
        let mut vars = Vars::new();
        vars.set_hash("val", vals.clone());
        self.et.run_src(&count.into(), &mut vars).unwrap_or_else(|e| {
            warn(&e);
            Sv::Undef
        })
    }

    /// Read image data and print it in verbose mode.
    fn read_pix_data(&mut self, name: &str, pix_map: Option<&Sv>, level: usize) -> Option<Sv> {
        let data = get_pix_data(pix_map?, &self.raf)?;
        self.print(format!("{}{name} (binary[{}]) = <binary data>\n", "  ".repeat(level), data.len()));
        self.dump(&data);
        Some(Sv::bin(data))
    }
}

/// Split a format with a count ("int8u[4]").
fn split_count(format: &str) -> Option<(&str, &str)> {
    let (format, count) = format.rsplit_once('[')?;
    let (count, _) = count.rsplit_once(']')?;
    (!format.is_empty() && !count.is_empty()).then_some((format, count))
}

/// Read image data as described by a PixMap.
///
/// @perl Image::ExifTool::PICT::GetPixData
fn get_pix_data(pix_map: &Sv, raf: &Raf) -> Option<PStr> {
    let pack_type = pix_map.get("packType").to_int();
    let row_bytes = pix_map.get("rowBytes").to_int() & 0x3fff; // remove flags bits
    let bounds = pix_map.get("bounds");
    let height = bounds.get("botRight").get("v").to_int() - bounds.get("topLeft").get("v").to_int();
    if pack_type == 1 || row_bytes < 8 {
        return raf.read_exact(row_bytes * height); // unpacked data
    }
    if pack_type == 2 {
        // pad byte dropped
        return raf.read_exact(((row_bytes * height * 3) as f64 / 4.0 + 0.5) as i64);
    }
    let mut data = Vec::new();
    for _ in 0..height {
        let size = raf.read_exact(if row_bytes > 250 { 2 } else { 1 })?;
        data.extend_from_slice(&size);
        let size = size.iter().fold(0, |n, &b| n << 8 | i64::from(b));
        data.extend_from_slice(&raf.read_exact(size)?);
    }
    Some(data.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formula for the size of the image data has a wrong name for the size of the matte
    /// (`mattSize`), so the matte isn't subtracted. This isn't a conformance test because
    /// ExifTool also prints a warning of Perl. (The values are from ExifTool.)
    #[test]
    fn image_data_after_matte() {
        let mut data = b"\0\0\0\xaf".to_vec(); // size
        data.extend([0; 2 + 9 * 4]); // version and matrix
        data.extend(b"\0\0\0\x03"); // matteSize
        data.extend([0; 8 + 2 + 8 + 4]); // matteRect, mode, srcRect and accuracy
        data.extend(b"\0\0\0\x02"); // maskSize
        data.extend(b"\0\0\0\x04descabcXY"); // matteDescr, matteData and maskRgn
        data.extend(b"\0\0\0\x56jpeg"); // imageDescr
        data.extend([0; 78]);
        data.extend(1..=20);
        let mut et = ExifTool::new();
        let mut reader = Reader { et: &mut et, raf: Raf::from_data(data), verbose: 0 };
        let val = reader.read_value("CompressedQuickTime", "CompressedQuickTime", &Sv::Int(1), 0).unwrap();
        assert_eq!(val.get("matteData").to_pstr(), "97 98 99");
        assert_eq!(val.get("maskRgn").to_pstr(), "88 89");
        assert_eq!(val.get("imageData").data(), (1..=15).collect::<Vec<u8>>()[..]);
    }
}
