// SPDX-License-Identifier: GPL-3.0-or-later
//! Apple PICT images.
//!
//! A PICT image is a list of drawing commands (opcodes). They are only read if the verbose or
//! unknown option is set: there is no metadata in them except for a preview image.
use crate::engine::ExifTool;
use crate::engine::binary::{be16, format_size, get_fixed32s, read_value, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::tag::TagRef;
use crate::engine::verbose::{hex_dump, DumpOpts};
use crate::value::{Hv, LookUp, Str, Value};
use Field::{Many, One, Pixels};

/// Ranges of reserved opcodes. The first one of each is in the tag table.
const RESERVED: &[(i64, i64)] = &[
    (0x0017, 0x0019), (0x0024, 0x0027), (0x0035, 0x0037), (0x003d, 0x003f), (0x0045, 0x0047),
    (0x004d, 0x004f), (0x0055, 0x0057), (0x005d, 0x005f), (0x0065, 0x0067), (0x006d, 0x006f),
    (0x0075, 0x0077), (0x007d, 0x007f), (0x0085, 0x0087), (0x008d, 0x008f), (0x0092, 0x0097),
    (0x00a2, 0x00af), (0x00b0, 0x00cf), (0x00d0, 0x00fe), (0x0100, 0x01ff), (0x0300, 0x0bfe),
    (0x0c01, 0x7eff), (0x7f00, 0x7fff), (0x8000, 0x80ff), (0x8100, 0x81ff), (0x8201, 0xffff),
];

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
pub fn process_pict(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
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

/// A field of a structure: its name, its format and the number of values.
enum Field {
    One(&'static str, &'static str),
    /// (The number may depend on the fields before it.)
    Many(&'static str, &'static str, fn(&Fields) -> Value),
    /// The pixels of the "pixMap" field.
    Pixels(&'static str),
}

/// The fields of a structure that were read already.
struct Fields(Hv);

impl Fields {
    fn get(&self, name: &str) -> Value {
        self.0.get(name.as_bytes()).cloned().unwrap_or_default()
    }
}

/// One if there is a matte, otherwise zero.
fn has_matte(v: &Fields) -> Value {
    i64::from(v.get("matteSize").truthy()).into()
}

/// The size of the description of the matte. (The size of its data belongs to it, but ExifTool doesn't count it.)
fn matte_size(v: &Fields) -> Value {
    if v.get("matteSize").truthy() { v.get("matteDescr").get("size") } else { 0.into() }
}

/// Data structures of Apple in PICT images.
static STRUCTS: &[(&str, &[Field])] = &[
    ("Arc", &[One("rect", "Rect"), One("startAng", "int16s"), One("arcAng", "int16s")]),
    ("BitMap", &[
        // (no baseAddr)
        One("rowBytes", "int16u"), One("bounds", "Rect"),
    ]),
    // (BitsRect data for PICT version 1)
    ("BitsRect1", &[
        One("bitMap", "BitMap"), One("srcRect", "Rect"), One("dstRect", "Rect"), One("mode", "int16u"),
        One("dataSize", "int16u"), Many("bitData", "binary", |v| v.get("dataSize")),
    ]),
    // (BitsRect data for PICT version 2)
    ("BitsRect2", &[
        One("pixMap", "PixMap"), One("colorTable", "ColorTable"), One("srcRect", "Rect"), One("dstRect", "Rect"),
        One("mode", "int16u"), Pixels("pixData"),
    ]),
    // (BitsRgn data for PICT version 1)
    ("BitsRgn1", &[
        One("bitMap", "BitMap"), One("srcRect", "Rect"), One("dstRect", "Rect"), One("mode", "int16u"),
        One("maskRgn", "Rgn"), One("dataSize", "int16u"), Many("bitData", "binary", |v| v.get("dataSize")),
    ]),
    // (BitsRgn data for PICT version 2)
    ("BitsRgn2", &[
        One("pixMap", "PixMap"), One("colorTable", "ColorTable"), One("srcRect", "Rect"), One("dstRect", "Rect"),
        One("mode", "int16u"), One("maskRgn", "Rgn"), Pixels("pixData"),
    ]),
    ("ColorSpec", &[One("value", "int16u"), One("rgb", "RGBColor")]),
    ("ColorTable", &[
        One("ctSeed", "int32u"), One("ctFlags", "int16u"), One("ctSize", "int16u"),
        Many("ctTable", "ColorSpec", |v| v.get("ctSize") + 1),
    ]),
    ("CompressedQuickTime", &[
        One("size", "int32u"), // size NOT including size word
        One("version", "int16u"), Many("matrix", "int32u", |_| 9.into()), One("matteSize", "int32u"),
        One("matteRect", "Rect"), One("mode", "int16u"), One("srcRect", "Rect"), One("accuracy", "int32u"),
        One("maskSize", "int32u"), Many("matteDescr", "Int32uData", has_matte),
        Many("matteData", "int8u", |v| v.get("matteSize")), Many("maskRgn", "int8u", |v| v.get("maskSize")),
        One("imageDescr", "ImageDescription"),
        // (the size should be the "dataSize" of the description, but this is unreliable)
        Many("imageData", "binary", |v| {
            v.get("size") - 68 - v.get("maskSize") - v.get("imageDescr").get("size") - matte_size(v)
        }),
    ]),
    ("DirectBitsRect", &[
        One("baseAddr", "int32u"), One("pixMap", "PixMap"), One("srcRect", "Rect"), One("dstRect", "Rect"),
        One("mode", "int16u"), Pixels("pixData"),
    ]),
    ("DirectBitsRgn", &[
        One("baseAddr", "int32u"), One("pixMap", "PixMap"), One("srcRect", "Rect"), One("dstRect", "Rect"),
        One("mode", "int16u"), One("maskRgn", "Rgn"), Pixels("pixData"),
    ]),
    ("FontName", &[
        One("size", "int16u"), // size NOT including size word
        One("oldFontID", "int16u"), One("nameLen", "int8u"), Many("fontName", "string", |v| v.get("nameLen")),
        Many("padding", "binary", |v| v.get("size") - v.get("nameLen") - 3),
    ]),
    ("ImageDescription", &[
        One("size", "int32u"), // size INCLUDING size word
        Many("cType", "string", |_| 4.into()), One("res1", "int32u"), One("res2", "int16u"),
        One("dataRefIndex", "int16u"), One("version", "int16u"), One("revision", "int16u"),
        Many("vendor", "string", |_| 4.into()), One("temporalQuality", "int32u"), One("quality", "int32u"),
        One("width", "int16u"), One("height", "int16u"), One("hRes", "fixed32u"), One("vRes", "fixed32u"),
        One("dataSize", "int32u"), One("frameCount", "int16u"), One("nameLen", "int8u"),
        Many("compressor", "string", |_| 31.into()), One("depth", "int16u"), One("clutID", "int16u"),
        Many("clutData", "binary", |v| v.get("size") - 86),
    ]),
    ("Int16Data", &[
        One("size", "int16u"), // size NOT including size word
        Many("data", "int8u", |v| v.get("size")),
    ]),
    ("Int32uData", &[
        One("size", "int32u"), // size NOT including size word
        Many("data", "int8u", |v| v.get("size")),
    ]),
    ("Int8u2Text", &[
        Many("val", "int8u", |_| 2.into()), One("count", "int8u"), Many("text", "string", |v| v.get("count")),
    ]),
    ("Int8uText", &[One("val", "int8u"), One("count", "int8u"), Many("text", "string", |v| v.get("count"))]),
    ("LongComment", &[
        One("kind", "int16u"),
        One("size", "int16u"), // size of data only
        Many("data", "binary", |v| v.get("size")),
    ]),
    ("PixMap", &[
        // Note: does not contain baseAddr
        // (except for DirectBits opcodes in which it is loaded separately)
        One("rowBytes", "int16u"), One("bounds", "Rect"), One("pmVersion", "int16u"), One("packType", "int16u"),
        One("packSize", "int32u"), One("hRes", "fixed32s"), One("vRes", "fixed32s"), One("pixelType", "int16u"),
        One("pixelSize", "int16u"), One("cmpCount", "int16u"), One("cmpSize", "int16u"), One("planeBytes", "int32u"),
        One("pmTable", "int32u"), One("pmReserved", "int32u"),
    ]),
    ("PixPat", &[
        One("patType", "int16u"), // 1 = non-dithered, 2 = dithered
        Many("pat1Data", "int8u", |_| 8.into()),
        // dithered PixPat has RGB entry
        Many("RGB", "RGBColor", |v| i64::from(v.get("patType").to_int() == 2).into()),
        // non-dithered PixPat has other stuff instead
        Many("nonDithered", "PixPatNonDithered", |v| i64::from(v.get("patType").to_int() != 2).into()),
    ]),
    ("PixPatNonDithered", &[One("pixMap", "PixMap"), One("colorTable", "ColorTable"), Pixels("pixData")]),
    ("Point", &[One("v", "int16s"), One("h", "int16s")]),
    ("PointText", &[One("txLoc", "Point"), One("count", "int8u"), Many("text", "string", |v| v.get("count"))]),
    ("Polygon", &[
        One("polySize", "int16u"), One("polyBBox", "Rect"),
        Many("polyPoints", "int16u", |v| (v.get("polySize") - 10) / 2),
    ]),
    ("RGBColor", &[One("red", "int16u"), One("green", "int16u"), One("blue", "int16u")]),
    ("Rect", &[One("topLeft", "Point"), One("botRight", "Point")]),
    ("Rgn", &[One("rgnSize", "int16u"), One("rgnBBox", "Rect"), Many("data", "int8u", |v| v.get("rgnSize") - 10)]),
    ("ShortLine", &[One("pnLoc", "Point"), One("dh", "int8s"), One("dv", "int8s")]),
    ("UncompressedQuickTime", &[
        One("size", "int32u"), // size NOT including size word
        One("version", "int16u"), Many("matrix", "int32u", |_| 9.into()), One("matteSize", "int32u"),
        One("matteRect", "Rect"), Many("matteDescr", "Int32uData", has_matte),
        Many("matteData", "binary", |v| v.get("matteSize")),
        Many("subOpcodeData", "binary", |v| v.get("size") - 50 - matte_size(v)),
    ]),
];

// ---- opcodes ---------------------------------------------------------------------------

/// Tag for an opcode. The first of a range of reserved opcodes is defined in the table.
fn opcode_tag(et: &mut ExifTool, opcode: i64) -> Option<TagRef> {
    let main = table("PICT::Main");
    if let Some(tag) = et.get_tag_info(main, opcode) {
        return Some(tag);
    }
    // search for reserved tag info
    // (ExifTool stops at the first range that is too low, so it only finds this one)
    let (first, last) = *RESERVED.iter().find(|r| opcode >= r.0)?;
    (opcode <= last).then(|| et.get_tag_info(main, first))?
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
            let Some(format) = tag.format().filter(Str::truthy) else {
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
                Some((f, count)) => self.read_value(&name.to_text(), f, &Value::from(count), 0),
                None => self.read_value(&name.to_text(), &format, &Value::Int(1), 0),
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
    fn find_preview(&mut self, val: &Value) {
        let data = val.get("imageData");
        if val.get("imageDescr").get("compressor").str_eq("Photo - JPEG") && data.is_scalar_ref() {
            if let Some(image) = self.et.validate_image(data.data(), "PreviewImage") {
                self.et.found_tag("PreviewImage", Value::bin(image));
            }
        }
    }

    // ---- values ------------------------------------------------------------------------

    /// Read `count` values of a format, or structures. The result is a string, a reference to
    /// binary data, a hash (one structure) or a list of hashes. `None` on error.
    fn read_value(&mut self, name: &str, format: &str, count: &Value, level: usize) -> Option<Value> {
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
        Some(if format == "binary" { Value::bin(val) } else { val.into() })
    }

    /// Read and convert the data for `count` values. `None` if there isn't enough data, and
    /// `Some(None)` if there is no complete value.
    fn read_simple(&self, format: &str, count: &Value, size: i64) -> Option<Option<Str>> {
        let count = count.to_num();
        let data = self.raf.read_exact((count * size as f64) as i64)?;
        let val = read_value(&data, 0, format, Some(count as i64), Some(data.len() as i64));
        if count.fract() == 0.0 {
            return Some(val.defined().map(|v| v.to_str()));
        }
        // the size of a polygon may be odd: the last value is missing then
        Some((count > 1.0).then(|| [&val.to_str()[..], b" "].concat().into()))
    }

    /// Read `count` structures.
    fn read_structs(&mut self, format: &str, count: &Value, level: usize) -> Option<Value> {
        let fields = STRUCTS.look_up(format)?;
        let mut list = Vec::new();
        let count = count.to_num();
        while (list.len() as f64) < count {
            let mut vals = Fields(Hv::new());
            for field in fields {
                let (name, val) = match field {
                    Field::One(name, format) => (name, self.read_value(name, format, &Value::Int(1), level)?),
                    Field::Many(name, format, count) => {
                        (name, self.read_value(name, format, &count(&vals), level)?)
                    }
                    Field::Pixels(name) => (name, self.read_pix_data(name, &vals.get("pixMap"), level)?),
                };
                vals.0.insert((*name).into(), val);
            }
            list.push(Value::hash(vals.0));
        }
        if count == 1.0 { list.pop() } else { Some(Value::list(list)) }
    }

    /// Read image data and print it in verbose mode.
    fn read_pix_data(&mut self, name: &str, pix_map: &Value, level: usize) -> Option<Value> {
        let data = get_pix_data(pix_map, &self.raf)?;
        self.print(format!("{}{name} (binary[{}]) = <binary data>\n", "  ".repeat(level), data.len()));
        self.dump(&data);
        Some(Value::bin(data))
    }
}

/// Split a format with a count ("int8u[4]").
fn split_count(format: &str) -> Option<(&str, &str)> {
    let (format, count) = format.rsplit_once('[')?;
    let (count, _) = count.rsplit_once(']')?;
    (!format.is_empty() && !count.is_empty()).then_some((format, count))
}

/// Read image data as described by a PixMap.
fn get_pix_data(pix_map: &Value, raf: &Raf) -> Option<Str> {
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
    /// ExifTool also prints a warning about that. (The values are from ExifTool.)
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
        let val = reader.read_value("CompressedQuickTime", "CompressedQuickTime", &Value::Int(1), 0).unwrap();
        assert_eq!(val.get("matteData").to_str(), "97 98 99");
        assert_eq!(val.get("maskRgn").to_str(), "88 89");
        assert_eq!(val.get("imageData").data(), (1..=15).collect::<Vec<u8>>()[..]);
    }
}
