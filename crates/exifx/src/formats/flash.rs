// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Flash.pm`: Shockwave Flash (SWF) and Flash Video files (FLV).

use crate::engine::binary::{be32, get16s, get16u, get32u, get8u, get_double, set_byte_order};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::zlib::{Inflate, Status, Wrap};
use crate::perl::{num, PStr, Sv};
use crate::{pdata, rx};

crate::subs! { "Image::ExifTool::Flash" =>
    Process ProcessMeta = process_meta;
    Process ProcessFLV = |et, dir, _| process_flv(et, dir);
    Process ProcessSWF = |et, dir, _| process_swf(et, dir);
}

/// Largest number of values that contain each other.
const MAX_DEPTH: usize = 200;

/// Name of an AMF data type.
fn amf_type(kind: u8) -> Option<&'static str> {
    pdata!("@Flash.pm/amfType").items().nth(kind.into()).map(|name| name.text())
}

/// Tests for AMF structure types (object, mixed array or typed object).
fn is_struct(kind: Option<u8>) -> bool {
    matches!(kind, Some(0x03 | 0x08 | 0x10))
}

/// A value in an AMF packet.
#[derive(Default)]
struct Value {
    /// Type of the value. `None` at the end of the data, and for types that aren't supported.
    kind: Option<u8>,
    /// The value. This is an empty string for structures, because their tags are extracted when
    /// they are read, and undef if there isn't enough data.
    val: Sv,
    /// False if the data ends before the value.
    is_complete: bool,
}

/// Reads values in ActionScript Message Format.
struct Amf<'a> {
    et: &'a mut ExifTool,
    data: PStr,
    data_pos: Option<i64>,
    /// Position of the next value.
    pos: usize,
    /// Added to the start of tag names.
    struct_name: Option<PStr>,
    /// Number of structures and arrays that contain the current value.
    depth: usize,
}

/// Process Flash Video AMF Meta packet.
///
/// @perl Image::ExifTool::Flash::ProcessMeta
fn process_meta(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    et.verbose_dir("Meta", None, None);
    let mut amf = Amf { et, data: dir.data(), data_pos: dir.data_pos, pos: 0, struct_name: None, depth: 0 };
    for rec in 0.. {
        let value = amf.read(table);
        if rec == 0 {
            amf.check(&value);
        }
        if !value.is_complete {
            break;
        }
        if is_struct(value.kind) {
            continue;
        }
        let val = value.val.to_pstr();
        // only process certain Meta packets
        if value.kind == Some(0x02) && rec == 0 {
            let is_known = pdata!("Flash.pm/processMetaPacket").contains(&val);
            let verb: &[u8] = if is_known { b"processing" } else { b"ignoring" };
            amf.et.vprint(0, [b"  | (", verb, b" ", &val, b" information)\n"].concat());
            if !is_known {
                break;
            }
        } else {
            // give verbose indication if we ignore a lone value
            let kind = value.kind.and_then(amf_type).unwrap_or_default().as_bytes();
            amf.et.vprint(1, [b"  | (ignored lone ", kind, b" value '", &val, b"')\n"].concat());
        }
    }
    1
}

impl Amf<'_> {
    /// Next `len` bytes.
    fn take(&mut self, len: usize) -> Option<PStr> {
        let data = self.data.get(self.pos..self.pos.checked_add(len)?)?;
        self.pos += len;
        Some(data.into())
    }

    /// Next string, after a length with a size of 2 or 4 bytes.
    fn take_string(&mut self, size: usize) -> Option<PStr> {
        let start = self.pos;
        let len = self.take(size)?;
        let len = if size == 2 { get16u(&len, 0) } else { get32u(&len, 0) };
        let val = self.take(len as usize);
        if val.is_none() {
            self.pos = start;
        }
        val
    }

    /// Read a value in a structure or array.
    fn read_value(&mut self, table: Table) -> Value {
        let value = self.read(table);
        self.check(&value);
        value
    }

    /// Warn if there is no value because the data isn't complete.
    fn check(&mut self, value: &Value) {
        if let Some(kind) = value.kind.filter(|_| value.val.is_undef()) {
            self.et.warn(format!("Truncated AMF record 0x{kind:x}"));
        }
    }

    /// Read a value, and extract the tags in it.
    fn read(&mut self, table: Table) -> Value {
        let mut value = Value { kind: self.data.get(self.pos).copied(), ..Value::default() };
        if let Some(kind) = value.kind {
            self.pos += 1;
            self.depth += 1;
            value.is_complete = self.read_data(kind, table, &mut value).is_some();
            self.depth -= 1;
        }
        value
    }

    /// Read the data of a value. Returns `None` if it isn't complete.
    fn read_data(&mut self, kind: u8, table: Table, value: &mut Value) -> Option<()> {
        value.val = match kind {
            0x00 => get_double(&self.take(8)?, 0).into(),
            0x0b => {
                // convert to seconds
                let time = num::div(&get_double(&self.take(8)?, 0).into(), &1000.into()).unwrap_or_default();
                value.val = time.clone();
                let tz = get16s(&self.take(2)?, 0);
                let sign = if tz < 0 { "-" } else { "+" };
                let (hours, minutes) = (tz.abs() / 60, tz.abs() % 60);
                let zone = format!("{sign}{hours:02}:{minutes:02}");
                [&convert_unix_time(&time, false, Some(6))[..], zone.as_bytes()].concat().into()
            }
            0x01 => match get8u(&self.take(1)?, 0) {
                0 => "No".into(),
                1 => "Yes".into(),
                n => n.into(),
            },
            0x02 => self.take_string(2)?.into(),
            0x03 | 0x08 | 0x10 | 0x0a if self.depth > MAX_DEPTH => {
                self.et.warn("AMF nesting too deep");
                value.kind = None;
                return None;
            }
            // object, mixed array or typed object
            0x03 | 0x08 | 0x10 => {
                value.val = PStr::EMPTY.into(); // dummy value
                self.read_struct(kind, table)?;
                PStr::EMPTY.into()
            }
            // null, undefined, dirLen of object, or unsupported
            0x05 | 0x06 | 0x09 | 0x0d => PStr::EMPTY.into(),
            0x07 => get16u(&self.take(2)?, 0).into(), // reference
            0x0a => self.read_array(table)?,
            0x0c | 0x0f => self.take_string(4)?.into(), // long string or XML
            // movie clip (0x04), record set (0x0e) and AMF3 data (0x11) are not supported
            // (can't add support for AMF3 without a test sample)
            _ => {
                let kind = amf_type(kind).map_or_else(|| format!("type 0x{kind:x}"), str::to_string);
                self.et.warn(format!("AMF {kind} record not yet supported"));
                value.kind = None; // (so we don't print another warning)
                return None; // can't continue
            }
        };
        Some(())
    }

    /// Extract the tags in an object, mixed array or typed object. Returns `None` if the data
    /// isn't complete.
    fn read_struct(&mut self, kind: u8, table: Table) -> Option<()> {
        let kind_name = amf_type(kind).unwrap_or_default();
        self.et.vprint(1, format!("  + [{kind_name}]\n"));
        if kind == 0x08 {
            self.take(4)?; // skip last array index for mixed array
        }
        // first string of a typed object is the object name
        let mut is_object_name = kind == 0x10;
        loop {
            // get tag ID (or typed object name)
            let has_len = self.pos + 2 <= self.data.len();
            let Some(mut tag) = self.take_string(2) else {
                if has_len {
                    self.et.warn(format!("Truncated {kind_name} record"));
                }
                return None;
            };
            if std::mem::take(&mut is_object_name) {
                self.et.vprint(1, [b"  | (object name '", &tag[..], b"')\n"].concat());
                continue; // (ignore name for now)
            }
            // descend into Flash SubDirectory
            let mut sub_table = table;
            if let Some(info) = table.info(&tag) {
                let name = info.sub_dir().and_then(|d| d.tag_table.clone()).unwrap_or_default();
                if name.starts_with(b"Image::ExifTool::Flash::") {
                    tag = info.name(); // use our name for the tag
                    sub_table = get_tag_table(&name).unwrap_or(table);
                }
            }
            // get object value
            let val_pos = self.pos + 1;
            let struct_name = self.struct_name.clone();
            // add structure name to start of tag name
            if let Some(name) = &struct_name {
                tag = [&name[..], &tag.ucfirst()].concat().into();
            }
            self.struct_name = Some(tag.clone()); // set new structure name
            let Value { kind, val, .. } = self.read_value(sub_table);
            self.struct_name = struct_name; // restore original structure name
            if kind.is_none() || val.is_undef() {
                return None;
            }
            if is_struct(kind) {
                continue; // already handled tags in sub-structures
            }
            if matches!(&val, Sv::Array(list) if list.borrow().is_empty()) {
                continue; // ignore empty arrays
            }
            if kind == Some(0x09) {
                return Some(()); // (end of object)
            }
            if !sub_table.is_true(&(&tag).into()) && rx!(r"^\w+$").is_match(&tag) {
                add_tag_to_table(sub_table, &tag, TagInfo::new(tag.ucfirst()), false);
                self.et.vprint(1, [b"  | (adding ", &tag[..], b")\n"].concat());
            }
            let parms = Parms {
                data_pos: self.data_pos,
                format: kind.and_then(amf_type).map(PStr::from),
                ..Parms::at(&self.data, val_pos as i64, (self.pos - val_pos) as i64)
            };
            self.et.handle_tag_with(sub_table, &tag, val, parms);
        }
    }

    /// Read the values in an array, and extract the tags of structures in it.
    fn read_array(&mut self, table: Table) -> Option<Sv> {
        let start = self.pos;
        let num = get32u(&self.take(4)?, 0);
        let struct_name = self.struct_name.clone();
        let mut vals = Vec::new();
        for i in 0..num {
            // add array index to compound tag name
            if let Some(name) = &struct_name {
                self.struct_name = Some([&name[..], i.to_string().as_bytes()].concat().into());
            }
            let value = self.read_value(table);
            if value.val.is_undef() {
                self.pos = start;
                return None;
            }
            // save value unless contained in a sub-structure
            if !is_struct(value.kind) {
                vals.push(value.val);
            }
        }
        self.struct_name = struct_name;
        Some(Sv::list(vals))
    }
}

/// Read information from a Flash Video file.
///
/// @perl Image::ExifTool::Flash::ProcessFLV
fn process_flv(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(head) = raf.read_exact(9).filter(|head| head.starts_with(b"FLV\x01")) else { return 0 };
    set_byte_order("MM");
    et.set_file_type();
    let (flags, offset) = (get8u(&head, 4), be32(&head, 5));
    if offset > 9 && !raf.seek(offset - 9, 1) {
        return 1;
    }
    let mut flags = flags & 0x05; // only look for audio/video
    let mut found = 0;
    let packets = table("Flash::FLV");
    while let Some(head) = raf.read_exact(15) {
        let (kind, mut len) = (get8u(&head, 4), be32(&head, 4) & 0xffffff);
        let info = et.get_tag_info(packets, kind);
        if et.verbose() > 1 {
            let name = info.as_ref().map_or_else(|| format!("type {kind}").into(), |t| t.name());
            et.vprint(1, [b"FLV ", &name[..], format!(" packet, len {len}\n").as_bytes()].concat());
        }
        let mut buff = None;
        if let Some(info) = info.filter(|t| t.is_sub_dir()) {
            let mask = info.int("BitMask");
            if mask == 0 {
                buff = raf.read_exact(len);
                if buff.is_none() {
                    et.warn("Truncated Meta packet");
                    break;
                }
                len = 0;
            } else if found & mask == 0 {
                // handle audio or video packet
                found |= mask;
                flags &= !mask;
                buff = raf.read_exact(1).filter(|_| len >= 1);
                if buff.is_none() {
                    et.warn([b"Bad ", &info.name()[..], b" packet"].concat());
                    break;
                }
                len -= 1;
            }
        }
        if let Some(buff) = buff {
            let data_pos = raf.tell() - buff.len() as i64;
            let parms = Parms { data_pt: Some(buff), data_pos: Some(data_pos), ..Parms::default() };
            et.handle_tag_with(packets, kind, Sv::Undef, parms);
        }
        if flags == 0 || len != 0 && !raf.seek(len, 1) {
            break;
        }
    }
    1
}

/// Reads the data of a file that may be compressed.
struct Reader {
    raf: Raf,
    inflate: Option<Inflate>,
    buff: PStr,
}

impl Reader {
    /// Add at least `len` bytes to the buffer if possible (more if the data is compressed).
    ///
    /// @perl Image::ExifTool::Flash::ReadCompressed
    fn read(&mut self, len: i64) -> Result<(), &'static str> {
        let mut data = self.raf.read(len);
        if data.is_empty() {
            return Err("Error reading file");
        }
        // uncompress if necessary
        if let Some(inflate) = &mut self.inflate {
            let mut inflated = Vec::new();
            // read 64 more bytes at a time and inflate until we get enough uncompressed data
            loop {
                let (part, status) = inflate.inflate(&data);
                if status == Status::DataError {
                    return Err("Error inflating compressed Flash data");
                }
                inflated.extend_from_slice(&part);
                if inflated.len() as i64 >= len || status == Status::StreamEnd {
                    break;
                }
                data = self.raf.read(64); // must read a bit more data
                if data.is_empty() {
                    break;
                }
            }
            if inflated.is_empty() {
                return Err("Error inflating compressed Flash data");
            }
            data = inflated.into();
        }
        self.buff = [&self.buff[..], &data].concat().into();
        Ok(())
    }

    /// Make sure that the buffer contains `size` bytes at a position. Returns false if there
    /// isn't enough data.
    fn fill(&mut self, pos: i64, size: i64) -> Result<bool, &'static str> {
        if pos + size > self.buff.len() as i64 {
            // (read 2 extra bytes if available to get next tag word)
            self.read(size + 2)?;
        }
        Ok(pos + size <= self.buff.len() as i64)
    }
}

/// Read information from a Flash file.
///
/// @perl Image::ExifTool::Flash::ProcessSWF, Image::ExifTool::Flash::FoundFlashTag
fn process_swf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let head = raf.read(8);
    let [kind @ (b'F' | b'C'), b'W', b'S', version @ 1..=255, _, _, _, _] = head[..] else { return 0 };
    let is_compressed = kind == b'C';
    set_byte_order("II");
    et.set_file_type();
    let main = table("Flash::Main");
    et.handle_tag(main, "FlashVersion", i64::from(version));
    et.handle_tag(main, "Compressed", i64::from(is_compressed));
    let inflate = is_compressed.then(|| Inflate::new(Wrap::Zlib));
    let mut reader = Reader { raf, inflate, buff: PStr::EMPTY };
    if let Err(message) = read_header(et, main, &mut reader).and_then(|size| read_tags(et, main, &mut reader, size)) {
        et.warn(message);
    }
    1
}

/// Extract the image size and the frame rate. Returns the size of this data.
fn read_header(et: &mut ExifTool, main: Table, reader: &mut Reader) -> Result<i64, &'static str> {
    // read the next 64 bytes of the file (and inflate if necessary)
    reader.read(64)?;
    let buff = &reader.buff;
    // unpack elements of bit-packed Flash Rect structure
    let num_bits = get8u(buff, 0) >> 3; // bits in x1,x2,y1,y2 elements
    let size = (5 + num_bits * 4 + 7) / 8; // byte length of Rect structure
    if (buff.len() as i64) < size + 4 {
        return Err("Truncated Flash file");
    }
    let element = |i: i64| {
        let start = 5 + i * num_bits;
        (start..start + num_bits).fold(0, |val, bit| val << 1 | get8u(buff, bit / 8) >> (7 - bit % 8) & 1)
    };
    let ratio = |a: i64, b: i64| num::div(&a.into(), &b.into()).unwrap_or_default();
    // calculate and store ImageWidth/Height
    et.handle_tag(main, "ImageWidth", ratio(element(1) - element(0), 20));
    et.handle_tag(main, "ImageHeight", ratio(element(3) - element(2), 20));
    // get frame rate and count
    let (rate, count) = (get16u(buff, size), get16u(buff, size + 2));
    et.handle_tag(main, "FrameRate", ratio(rate, 256));
    et.handle_tag(main, "FrameCount", count);
    if rate != 0 {
        et.handle_tag(main, "Duration", ratio(count * 256, rate));
    }
    Ok(size + 4)
}

/// Scan through the tags to find FlashAttributes and XMP, starting at a position in the data.
fn read_tags(et: &mut ExifTool, main: Table, reader: &mut Reader, start: i64) -> Result<(), &'static str> {
    let mut start = start;
    let mut has_metadata = false;
    loop {
        reader.buff = reader.buff.substr(start, i64::MAX); // remove everything before the next tag
        if reader.buff.len() < 2 {
            return Ok(());
        }
        let code = get16u(&reader.buff, 0);
        let (tag, mut size) = (code >> 6, code & 0x3f);
        let mut pos = 2;
        et.vprint(1, format!("SWF tag {tag} ({size} bytes):\n"));
        if tag != 69 && tag != 77 && !has_metadata {
            return Ok(());
        }
        // read enough to get a complete short record
        if !reader.fill(pos, size)? {
            return Ok(());
        }
        // read extended record if necessary
        if size == 0x3f {
            if pos + 4 > reader.buff.len() as i64 {
                return Ok(());
            }
            size = get32u(&reader.buff, pos);
            pos += 4;
            // don't read anything huge
            if size > 1000000 || !reader.fill(pos, size)? {
                return Ok(());
            }
            et.vprint(1, format!("  [extended size {size} bytes]\n"));
        }
        if tag == 69 {
            // FlashAttributes
            if size == 0 {
                return Ok(());
            }
            let flags = get8u(&reader.buff, pos);
            et.handle_tag(main, tag, flags);
            if flags & 0x10 == 0 {
                return Ok(()); // only continue if we have metadata (XMP)
            }
            has_metadata = true;
        } else if tag == 77 {
            // Metadata
            et.handle_tag(main, tag, reader.buff.substr(pos, size));
            return Ok(());
        }
        if pos + 2 > reader.buff.len() as i64 {
            return Ok(());
        }
        start = pos;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_types() {
        assert_eq!(amf_type(0), Some("double"));
        assert_eq!(amf_type(0x11), Some("AMF3data"));
        assert_eq!(amf_type(0x12), None);
        for kind in 0..=0x12 {
            let is_known = pdata!("Flash.pm/isStruct").contains(kind.to_string());
            assert_eq!(is_struct(Some(kind)), is_known, "{kind}");
        }
    }

    /// Compressed data is read in small pieces.
    #[test]
    fn compressed_data() {
        let data: Vec<u8> = (0..20000u32).map(|i| ((i * i) >> 7) as u8).collect();
        let raf = Raf::from_data(crate::perl::zlib::deflate(&data));
        let mut reader = Reader { raf, inflate: Some(Inflate::new(Wrap::Zlib)), buff: PStr::EMPTY };
        assert_eq!(reader.read(64), Ok(()));
        assert!(reader.buff.len() >= 64 && data.starts_with(&reader.buff));
        assert_eq!(reader.fill(100, 15000), Ok(true));
        assert!(reader.buff.len() >= 15100 && data.starts_with(&reader.buff));
        assert_eq!(reader.fill(100, 40000), Ok(false));
        assert_eq!(reader.buff[..], data);
        assert_eq!(reader.read(10), Err("Error reading file"));
        let raf = Raf::from_data(b"this is not compressed".to_vec());
        let mut reader = Reader { raf, inflate: Some(Inflate::new(Wrap::Zlib)), buff: PStr::EMPTY };
        assert_eq!(reader.read(64), Err("Error inflating compressed Flash data"));
    }
}
