// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Photoshop.pm`: image resources and PSD files. (Writing resources is in
//! [`write::photoshop`](crate::write::photoshop).)
// @perl Image::ExifTool::Photoshop::AUTOLOAD (not needed)

use crate::engine::binary::{get16s, get16u, get32s, get32u, get64u, get8u, set32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::formats::mwg;
use crate::pdata;
use crate::perl::{num, PStr, Sv};
use crate::write::photoshop::write_photoshop;
use crate::write::writer::copy_block;
use std::collections::BTreeMap;

/// The `CharsetPhotoshop` option.
fn charset(et: &ExifTool) -> String {
    let set = &et.options.charset_photoshop;
    if set.truthy() { set.to_text().to_string() } else { "Latin".into() }
}

/// Convert pascal string(s) to something we can use: concatenated with ', '.
///
/// @perl Image::ExifTool::Photoshop::ConvertPascalString
pub fn convert_pascal_string(et: &mut ExifTool, val: &PStr) -> PStr {
    let mut strings = Vec::new();
    let mut i = 0;
    while let Some(&n) = val.get(i) {
        let end = i + 1 + usize::from(n);
        let Some(s) = val.get(i + 1..end) else { break };
        strings.push(s);
        i = end;
    }
    let set = charset(et);
    et.decode(&strings.join(&b", "[..]).into(), &set)
}

/// Process Photoshop Notes annotations from an 'Anno' tagged block.
///
/// @perl Image::ExifTool::Photoshop::ProcessAnnotations
fn process_annotations(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let len = data.len() as i64;
    if len < 8 || get16u(&data, 0) != 2 || get16u(&data, 2) != 1 {
        return 0;
    }
    let num = get32u(&data, 4);
    et.verbose_dir("Annotations", Some(num), Some(len));
    et.handle_tag(table, "NoteCount", num);
    let set = charset(et);
    let mut pos = 8;
    for _ in 0..num {
        if pos + 54 > len {
            break;
        }
        let size = get32u(&data, pos);
        let end = pos + size;
        if size < 54 || end > len {
            break;
        }
        let kind = data.substr(pos + 4, 4);
        let rect: Vec<String> = (0..4).map(|i| get32s(&data, pos + 12 + 4 * i).to_string()).collect();
        // author, name and modification date Pascal strings (each padded to even)
        let mut p = pos + 54;
        let [author, _, date] = [(); 3].map(|()| {
            let n = if p < end { get8u(&data, p) } else { 0 };
            let text = if p + 1 + n <= end { data.substr(p + 1, n) } else { PStr::EMPTY };
            p += (n + 2) & !1; // pad to even length
            text
        });
        let mut text = PStr::EMPTY;
        if p + 12 <= end && data.substr(p + 4, 4) == "txtC" {
            let n = get32u(&data, p + 8).min(end - p - 12);
            let val = data.substr(p + 12, n);
            text = if val.starts_with(b"\xfe\xff") {
                // UTF16 (not UCS2) so non-BMP characters in the note (eg. emoji,
                // stored as surrogate pairs) decode correctly instead of turning
                // into invalid UTF-8
                et.decode_order(&val.slice(2..), "UTF16", Order::Big)
            } else {
                et.decode(&val, &set)
            };
            text = text.iter().map(|b| if *b == b'\r' { b'\n' } else { *b }).collect::<Vec<u8>>().into();
        }
        let kind = match &kind[..] {
            b"txtA" => "Text".into(),
            b"sndA" => "Sound".into(),
            _ => kind,
        };
        et.handle_tag(table, "NoteTypes", kind);
        let author = et.decode(&author, &set);
        et.handle_tag(table, "NoteAuthors", author);
        et.handle_tag(table, "NoteDates", date);
        et.handle_tag(table, "NoteRectangles", rect.join(" "));
        et.handle_tag(table, "NoteTexts", text);
        pos = end;
    }
    1
}

/// A size of 8 bytes for PSB files, or 4 bytes for PSD files.
fn get_size(data: &[u8], psb: bool) -> i64 {
    if psb {
        (get64u(data, 0) as u64).min(MAX_SIZE as u64) as i64
    } else {
        get32u(data, 0)
    }
}

/// Larger sizes are limited to this, so that it is safe to calculate with them.
const MAX_SIZE: i64 = 1 << 60;

/// Read a Photoshop resource header at `pos`, which must be before `end`. Returns the tag
/// name and data size, and updates the position to the start of the data.
///
/// @perl Image::ExifTool::Photoshop::ReadResource
fn read_resource(raf: &Raf, psb: bool, end: i64, pos: &mut i64) -> Result<(PStr, i64), &'static str> {
    let head = raf.read_exact(8).ok_or("Error reading resource")?;
    let (order, sig, tag) = match &head[..] {
        [b'8', b'B', b'I', b'M', ..] | [b'8', b'B', b'6', b'4', ..] => (Order::Big, head.slice(..4), head.slice(4..)),
        // (little-endian resources)
        &[a, b, b'B', b'8', e, f, g, h] if matches!([a, b], [b'M', b'I'] | [b'4', b'6']) => {
            (Order::Little, [b'8', b'B', b, a][..].into(), [h, g, f, e][..].into())
        }
        _ => return Err("Bad resource type"),
    };
    set_order(order);
    // an 8B64 signature indicates an 8-byte size (observed in PSB files
    // written by Photoshop 2026; not mentioned in the specification),
    // plus the following 8BIM tags use an 8-byte size in PSB files regardless
    let large = matches!(
        &tag[..],
        b"LMsk" | b"Lr16" | b"Lr32" | b"Layr" | b"Mt16" | b"Mt32" | b"Mtrn" | b"Alph" | b"FMsk" | b"lnk2"
            | b"FEid" | b"FXid" | b"PxSD"
    );
    let large = sig == "8B64" || (psb && large);
    if large && *pos + 16 > end {
        return Err("Short PSB resource");
    }
    let size = raf.read_exact(if large { 8 } else { 4 }).ok_or("Truncated PSB resource")?;
    *pos += if large { 16 } else { 12 };
    Ok((tag, get_size(&size, large)))
}

/// Process Photoshop layers and mask information section of PSD/PSB file. Returns true on
/// success (and seeks to the end of this section).
///
/// @perl Image::ExifTool::Photoshop::ProcessLayersAndMask
fn process_layers_and_mask(et: &mut ExifTool, raf: &Raf, table: Table) -> bool {
    let psb = match &et.str("FileType")[..] {
        b"PSD" => false,
        b"PSB" => true,
        _ => return false, // (no layer section in CS1 files)
    };
    read_layers_and_mask(et, raf, table, psb).is_some()
}

fn read_layers_and_mask(et: &mut ExifTool, raf: &Raf, table: Table, psb: bool) -> Option<()> {
    // (some words are 4 bytes in PSD files and 8 bytes in PSB)
    let word = if psb { 8 } else { 4 };
    let ok = |success: bool| success.then_some(());

    // read the layer information header
    let data = raf.read_exact(word * 2 + 2)?;
    let total = get_size(&data, psb); // length of layer and mask info
    if total == 0 {
        return Some(());
    }
    let end = raf.tell() - word - 2 + total;
    let mut data = data.slice(word as usize..);
    let len = get_size(&data, psb); // length of layer info section
    let num = get16s(&data, word);
    // remember where the global layer mask (then global tagged blocks) begins
    let global_pos = raf.tell() - 2 + len;
    // check for Lr16 block if layers length is 0 (ref https://forums.adobe.com/thread/1540914)
    if len == 0 && num == 0 {
        let head = raf.read_exact(10)?;
        if head.ends_with(b"8BIMLr16") {
            data = raf.read_exact(word + 2)?;
        } else if head.ends_with(b"8BIMMt16") {
            // (have seen Mt16 before Lr16, ref PH)
            raf.read_exact(word)?;
            if raf.read_exact(8)? == "8BIMLr16" {
                data = raf.read_exact(word + 2)?;
            } else {
                ok(raf.seek(-18 - word, 1))?;
            }
        } else {
            ok(raf.seek(-10, 1))?;
        }
    }
    ok(raf.seek(-2, 1))?;
    et.set("IsPSB", if psb { Sv::Int(1) } else { Sv::Undef }); // set PSB flag
    // include layer count with layer info section
    let exact = if psb { Sv::uint(get64u(&data, 0) as u64) } else { get32u(&data, 0).into() };
    read_layers(et, raf, table, get_size(&data, psb) + 2, &num::add(&exact, &2.into()));

    // scan the global tagged blocks (after the global layer mask) for
    // the 'Anno' block containing Photoshop Notes annotations
    let mask = if raf.seek(global_pos, 0) { raf.read_exact(4) } else { None };
    if let Some(mask) = mask {
        let mut pos = global_pos + 4 + get32u(&mask, 0); // skip global layer mask
        while pos + 12 <= end {
            raf.seek(pos, 0);
            let (tag, size) = match read_resource(raf, psb, end, &mut pos) {
                Ok(r) => r,
                Err(e) => {
                    et.warn(e);
                    break;
                }
            };
            if tag == "Anno" {
                if let Some(data) = Some(size).filter(|n| *n < 0x100_0000).and_then(|n| raf.read_exact(n)) {
                    let mut dir = DirInfo {
                        data_pt: Some(data),
                        data_pos: Some(pos),
                        dir_name: Some("Annotations".into()),
                        ..DirInfo::default()
                    };
                    et.process_directory(&mut dir, crate::engine::table::table("Photoshop::Annotations"));
                }
                break;
            }
            pos += (size + 3) & !3; // pad size to multiple of 4
        }
    }
    // seek to the end of this section
    ok(raf.seek(end, 0))
}

/// Process Photoshop channel options (ref forum16762).
///
/// @perl Image::ExifTool::Photoshop::ProcessChannelOptions
fn process_channel_options(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let end = dir.start() + dir.len();
    dir.dir_len = Some(13);
    let mut i = 0;
    while dir.start() + 13 <= end {
        et.set_group1 = Some(format!("Channel{i}").into());
        et.process_binary_data(dir, table);
        dir.dir_start = Some(dir.start() + 13);
        i += 1;
    }
    et.set_group1 = None;
    1
}

/// Process Photoshop layers (beginning with layer count). The "IsPSB" member tells whether
/// the file is in PSB format.
///
/// @perl Image::ExifTool::Photoshop::ProcessLayers
fn process_layers(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let len = dir.dir_len.unwrap_or(0);
    read_layers(et, &raf, table, len, &len.into())
}

/// Process layers. The length of the section may be too large to calculate with it, so its exact value is
/// also given.
fn read_layers(et: &mut ExifTool, raf: &Raf, table: Table, len: i64, exact_len: &Sv) -> i64 {
    let base = raf.tell();
    let Some(data) = Some(2).filter(|n| len >= *n).and_then(|n| raf.read_exact(n)) else { return 0 };
    // number of layers (first channel is transparency data if negative)
    let num = get16s(&data, 0).abs();
    et.verbose_dir_num("Layers", num, exact_len);
    let parms = Parms { base: Some(base), ..Parms::at(&data, 0, 2) };
    et.handle_tag_with(table, "_xcnt", num, parms); // LayerCount
    let old_indent = et.indent.clone();
    et.indent += "| ";
    let (raf, psb) = (raf.clone(), et.flag("IsPSB"));
    let mut layers = Layers { raf, table, len, base, psb, pos: 2, count: BTreeMap::new() };
    for i in 0..num {
        // process each layer
        et.vprint(0, format!("{old_indent}+ [Layer {} of {num}]\n", i + 1));
        if layers.read_layer(et, i).is_none() {
            break;
        }
    }
    // pad lists if necessary to have an entry for each layer
    for (tag, count) in layers.count {
        for _ in count..num {
            add_empty(et, table, &tag);
        }
    }
    et.indent = old_indent;
    1
}

/// Add an entry for a layer that doesn't have some information.
fn add_empty(et: &mut ExifTool, table: Table, tag: &PStr) {
    et.handle_tag(table, tag, if *tag == "lsct" { Sv::Int(0) } else { "".into() });
}

/// State while reading layers.
struct Layers {
    raf: Raf,
    table: Table,
    /// Length of the section.
    len: i64,
    /// Start of the section in the file.
    base: i64,
    psb: bool,
    /// Current position in the section.
    pos: i64,
    /// Number of values for each type of additional information.
    count: BTreeMap<PStr, i64>,
}

impl Layers {
    /// Extract a value from data which was read at a position of the section.
    fn handle_tag(&self, et: &mut ExifTool, tag: &PStr, data: &PStr, pos: i64, start: i64, size: i64) {
        let parms = Parms { base: Some(self.base), data_pos: Some(pos), ..Parms::at(data, start, size) };
        et.handle_tag_with(self.table, tag, Sv::Undef, parms);
    }

    /// Read some bytes unless they are beyond the end of the section.
    fn read(&self, size: i64) -> Option<PStr> {
        if self.pos + size > self.len {
            return None;
        }
        self.raf.read_exact(size)
    }

    fn skip(&self, size: i64) -> Option<()> {
        self.raf.seek(size, 1).then_some(())
    }

    /// Read a layer. Returns `None` if there is a problem.
    fn read_layer(&mut self, et: &mut ExifTool, index: i64) -> Option<()> {
        let data = self.read(18)?;
        // save the layer rectangle
        self.handle_tag(et, &"_xrct".into(), &data, self.pos, 0, 16);
        let channels = get16u(&data, 16);
        let size = (2 + if self.psb { 8 } else { 4 }) * channels; // size of channel information
        self.skip(size)?;
        self.pos += 18 + size;
        let data = self.read(20)?;
        // verify signature
        if !data.starts_with(b"8BIM") && !data.starts_with(b"MIB8") {
            return None;
        }
        self.handle_tag(et, &"_xbnd".into(), &data, self.pos, 4, 4);
        self.handle_tag(et, &"_xopc".into(), &data, self.pos, 8, 1);
        self.handle_tag(et, &"_xvis".into(), &data, self.pos, 10, 1);
        let next = self.pos + 16 + get32u(&data, 12);
        let size = get32u(&data, 16); // get size of layer mask data
        self.pos += 20 + size; // skip layer mask data
        if self.pos + 4 > self.len {
            return None;
        }
        self.skip(size)?;
        let size = get32u(&self.read(4)?, 0); // get size of layer blending ranges
        self.pos += 4 + size; // skip layer blending ranges data
        if self.pos + 1 > self.len {
            return None;
        }
        self.skip(size)?;
        let size = get8u(&self.read(1)?, 0); // get length of layer name
        if self.pos + 1 + size > self.len {
            return None;
        }
        let name = self.raf.read_exact(size)?;
        self.handle_tag(et, &"_xnam".into(), &name, self.pos + 1, 0, size);
        // +1 for length byte then pad to multiple of 4 bytes
        let padded = (size + 4) & !3;
        self.skip(padded - size - 1)?;
        self.pos += padded;
        // process additional layer info
        while self.pos + 12 <= next && self.read_info(et, index, next).is_some() {}
        self.pos = next;
        Some(())
    }

    /// Read additional information about a layer.
    fn read_info(&mut self, et: &mut ExifTool, index: i64, end: i64) -> Option<()> {
        let (tag, size) = match read_resource(&self.raf, self.psb, end, &mut self.pos) {
            Ok(r) => r,
            Err(e) => {
                et.warn(e);
                return None;
            }
        };
        if self.pos + size > end {
            return None;
        }
        let padded = (size + 3) & !3; // pad to multiple of 4 bytes (PH)
        if self.table.contains(&tag) || et.options.verbose.truthy() {
            // pad with empty entries if necessary to keep the same index for each item in the layer
            let count = *self.count.entry(tag.clone()).or_default();
            let data = self.raf.read_exact(size)?;
            for _ in count..index {
                add_empty(et, self.table, &tag);
            }
            self.handle_tag(et, &tag, &data, self.pos, 0, size);
            self.count.insert(tag, count.max(index) + 1);
            self.skip(padded - size)?;
        } else {
            self.skip(padded)?;
        }
        self.pos += padded; // step to start of next structure
        Some(())
    }
}

/// Process Photoshop ImageSourceData.
///
/// @perl Image::ExifTool::Photoshop::ProcessDocumentData
fn process_document_data(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    et.verbose_dir("Photoshop Document Data", None, dir.dir_len);
    let raf = match &dir.raf {
        Some(raf) => raf.clone(),
        None => {
            let raf = Raf::from_data(dir.data());
            raf.seek(dir.start(), 0);
            let opts = DumpOpts {
                start: dir.start(),
                len: Some(dir.len()),
                base: dir.base(),
                ..DumpOpts::default()
            };
            et.verbose_dump(&dir.data(), opts);
            raf
        }
    };
    let len = dir.len();
    let head = raf.read(36);
    let kind = head.strip_prefix(b"Adobe Photoshop Document Data ").filter(|_| head.len() == 36);
    let psb = match kind.and_then(|k| k.first_chunk::<6>()) {
        Some(b"Block\0") => false,
        Some(b"V0002\0") => true,
        _ => {
            et.warn("Invalid Photoshop Document Data");
            return 0;
        }
    };
    et.set("IsPSB", i64::from(psb)); // set PSB flag (needed when handling Layers directory)
    let mut pos = 36;
    while pos + 12 <= len {
        let (tag, size) = match read_resource(&raf, psb, len, &mut pos) {
            Ok(resource) => resource,
            Err(e) => {
                // (ExifTool gives this warning here and at the end)
                et.warn(e);
                et.warn(e);
                break;
            }
        };
        match document_block(et, &raf, table, &tag, size, len - pos) {
            Ok(n) => pos += n, // step to start of next structure
            Err(e) => {
                et.warn(e);
                break;
            }
        }
    }
    1
}

/// Process a block of Photoshop ImageSourceData, of which `left` bytes are left. Returns its size with
/// the padding.
fn document_block(
    et: &mut ExifTool,
    raf: &Raf,
    table: Table,
    tag: &PStr,
    size: i64,
    left: i64,
) -> Result<i64, &'static str> {
    let check = |ok: bool, error| if ok { Ok(()) } else { Err(error) };
    check(size <= left, "Truncated photoshop resource")?;
    let padded = (size + 3) & !3;
    let info = table.info(tag);
    if info.is_none() && !et.options.verbose.truthy() {
        check(raf.seek(padded, 1), "Seek error")?;
    } else if let Some(sub) = info.and_then(|t| t.sub_dir()) {
        let next = raf.tell() + padded;
        if let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) {
            et.process_directory(&mut DirInfo { dir_len: Some(size), ..DirInfo::from_raf(raf) }, sub_table);
        }
        check(raf.seek(next, 0), "Seek error")?;
    } else {
        let data_pos = Some(raf.tell());
        let data = raf.read_exact(size).ok_or("Error reading photoshop resource")?;
        et.handle_tag_with(table, tag, Sv::Undef, Parms { data_pos, ..Parms::at(&data, 0, size) });
        check(raf.seek(padded - size, 1), "Seek error")?;
    }
    Ok(padded)
}

/// Is this Photoshop information in a standard location? If not, it is ignored in strict MWG
/// compatibility mode (then this returns false).
fn check_location(et: &mut ExifTool) -> bool {
    let strict = mwg::is_strict();
    if !(strict || et.options.validate.truthy()) || !matches!(&et.file_type[..], b"JPEG" | b"TIFF" | b"PSD") {
        return true;
    }
    let path = et.metadata_path();
    if matches!(&path[..], b"JPEG-APP13-Photoshop" | b"TIFF-IFD0-Photoshop" | b"PSD") {
        return true;
    }
    if strict {
        et.warn(format!("Ignored non-standard Photoshop at {path}"));
        return false;
    }
    et.warn_minor(format!("Non-standard Photoshop at {path}"), 1);
    true
}

/// Process Photoshop APP13 record.
///
/// @perl Image::ExifTool::Photoshop::ProcessPhotoshop
pub fn process_photoshop(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    let mut success = 0;

    if !check_location(et) {
        return 1;
    }
    if et.file_type == "JPEG" && dir.parent() != "APP13" {
        et.low_priority_dir.insert("*".into()); // lower priority of all these tags
    }
    set_order(Order::Big); // Photoshop is always big-endian
    et.verbose_dir("Photoshop", Some(0), dir.dir_len);

    // scan through resource blocks:
    // Format: 0) Type, 4 bytes - '8BIM' (or the rare 'PHUT', 'DCSR', 'AgHg' or 'MeSa')
    //         1) TagID,2 bytes
    //         2) Name, pascal string padded to even no. bytes
    //         3) Size, 4 bytes - N
    //         4) Data, N bytes
    while pos + 8 < end {
        let kind = data.substr(pos, 4);
        let tags = match &kind[..] {
            b"8BIM" => table,
            // (PHUT~ImageReady, MeSa~PhotoDeluxe)
            b"PHUT" | b"DCSR" | b"AgHg" | b"MeSa" => crate::engine::table::table("Photoshop::Unknown"),
            _ => {
                let text: String = kind.iter().map(|b| printable(*b)).collect();
                et.warn(format!("Bad Photoshop IRB resource \"{text}\""));
                break;
            }
        };
        let tag = get16u(&data, pos + 4);
        pos += 6; // point to start of name
        // skip resource block name (pascal string, padded to an even # of bytes)
        let name_len = get8u(&data, pos);
        let name = data.substr(pos + 1, name_len);
        pos += (name_len + 2) & !1;
        if pos + 4 > end {
            et.warn("Bad Photoshop resource block");
            break;
        }
        let size = get32u(&data, pos);
        pos += 4;
        if size + pos > end {
            et.warn(format!("Bad Photoshop resource data size {size}"));
            break;
        }
        success = 1;
        let info = et.get_tag_info(tags, tag);
        // append resource name to value if requested (braced by "/#...#/")
        let mut val = Sv::Undef;
        if info.as_ref().and_then(|t| t.str("SetResourceName")).is_some_and(|v| v == "1") && !has_marker(&name) {
            val = Sv::from([&data.substr(pos, size)[..], b"/#", &name, b"#/"].concat());
        }
        let parms = Parms {
            tag_info: info,
            extra: (name_len != 0).then(|| [b", Name=\"", &name[..], b"\""].concat().into()),
            data_pos: dir.data_pos,
            base: dir.base,
            parent: dir.dir_name.clone(),
            ..Parms::at(&data, pos, size)
        };
        et.handle_tag_with(tags, tag, val, parms);
        pos += (size + 1) & !1; // size is padded to an even # bytes
    }
    // warn about incorrect IPTCDigest
    let (old, new) = (et.raw_value("IPTCDigest"), et.raw_value("CurrentIPTCDigest"));
    if old.truthy() && new.truthy() && old.data() != new.data() {
        et.warn("IPTCDigest is not current. XMP may be out of sync");
    }
    et.low_priority_dir.remove(&b"*"[..]);
    success
}

/// Does the name of a resource contain "/#"?
fn has_marker(name: &[u8]) -> bool {
    name.windows(2).any(|w| w == b"/#")
}

/// A byte in a message.
fn printable(b: u8) -> String {
    if b.is_ascii_alphanumeric() || b == b'_' {
        char::from(b).into()
    } else {
        format!("\\x{b:02x}")
    }
}

/// Extract information from Photoshop PSD file, or write one. Returns 1 if this was a valid
/// PSD file, or -1 on write error.
///
/// @perl Image::ExifTool::Photoshop::ProcessPSD
fn process_psd(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(head) = raf.read_exact(30) else { return 0 };
    let kind = match &head[..6] {
        b"8BPS\0\x01" => "PSD",
        b"8BPS\0\x02" => "PSB",
        _ => return 0,
    };
    set_order(Order::Big);
    et.set_file_type_to(Some(kind), None, None); // set the FileType tag
    if let Some(out) = &dir.out_file {
        return write_psd(et, &raf, out, &head);
    }
    let photoshop = |data: PStr| {
        DirInfo { dir_name: Some("Photoshop".into()), data_len: None, ..DirInfo::from_data(data) }
    };
    // process the header
    et.process_directory(&mut photoshop(head.clone()), table("Photoshop::Header"));
    let ok = raf.seek(get32u(&head, 26), 1); // skip over color mode data
    // read image resource section
    let len = raf.read_exact(4);
    if len.is_none() {
        raf.warn_read_undef("$len");
    }
    let data = len.and_then(|n| raf.read_exact(get32u(&n, 0)));
    let Some(data) = data.filter(|_| ok) else {
        et.warn("File format error");
        return 1;
    };
    // read IRB resources
    process_photoshop(et, &mut photoshop(data), table("Photoshop::Main"));
    // read layer and mask information section
    let old_indent = et.indent.clone();
    et.indent += "| ";
    if process_layers_and_mask(et, &raf, table("Photoshop::Layers")) {
        // read compression mode from image data section
        if let Some(data) = raf.read_exact(2) {
            let data_pos = Some(raf.tell() - 2);
            let mut dir = DirInfo { data_pt: Some(data), data_pos, ..DirInfo::default() };
            et.process_directory(&mut dir, table("Photoshop::ImageData"));
        }
    }
    et.indent = old_indent;
    // process trailers if they exist
    if let Some(mut trailer) = et.identify_trailer(&raf, 0) {
        et.process_trailers(&mut trailer);
    }
    1
}

/// Rewrite the rest of a PSD file.
fn write_psd(et: &mut ExifTool, raf: &Raf, out: &OutFile, head: &PStr) -> i64 {
    let mut ok = out.write(head);
    let Some(color) = raf.read_exact(get32u(head, 26)) else { return -1 };
    ok &= out.write(&color); // write color mode data
    // initialize map of where things are written
    if let Some(map) = pdata!("Photoshop.pm/psdMap").to_sv().as_hash() {
        et.init_write_dirs_map(&map, None, None);
    }
    // read image resource section
    let len = raf.read_exact(4);
    if len.is_none() {
        raf.warn_read_undef("$len");
    }
    ok &= len.is_some();
    let len = len.map_or(0, |d| get32u(&d, 0));
    let data = raf.read(len);
    ok &= data.len() as i64 == len;
    // rewrite IRB resources
    let mut dir = DirInfo {
        data_pt: Some(data),
        dir_start: Some(0),
        dir_len: Some(len),
        dir_name: Some("Photoshop".into()),
        ..DirInfo::default()
    };
    let data = write_photoshop(et, &mut dir, table("Photoshop::Main"));
    let Some(data) = data.filter(|d| !d.is_empty()) else { return -1 };
    ok &= out.write(set32(data.len() as i64)) && out.write(&data);
    if !write_trailer(et, raf, out, &mut ok) {
        // copy over the rest of the file
        loop {
            let data = raf.read(65536);
            if data.is_empty() {
                break;
            }
            ok &= out.write(&data);
        }
    }
    if ok { 1 } else { -1 }
}

/// Look for a trailer and edit it if necessary. Returns false if there is none that can be
/// written.
fn write_trailer(et: &mut ExifTool, raf: &Raf, out: &OutFile, ok: &mut bool) -> bool {
    let Some(mut trailer) = et.identify_trailer(raf, 0) else { return false };
    trailer.out_file = Some(OutFile::mem()); // rewrite trailer(s)
    // rewrite all trailers to buffer
    if et.process_trailers(&mut trailer) == 0 {
        return false;
    }
    let size = trailer.pos_after(raf.tell() as f64) as i64;
    if size < 0 {
        et.warn("Overlapping trailer");
        return false;
    }
    // copy remaining PSD file up to start of trailer
    *ok &= copy_block(raf, out, size).is_ok();
    // write the trailer (or not)
    *ok &= et.write_trailer_buffer(&trailer, out);
    true
}

crate::subs! { "Image::ExifTool::Photoshop" =>
    Process ProcessPSD = process_psd;
    Process ProcessPhotoshop = process_photoshop;
    Process ProcessLayers = process_layers;
    Process ProcessDocumentData = process_document_data;
    Process ProcessChannelOptions = process_channel_options;
    Process ProcessAnnotations = process_annotations;
    Val ConvertPascalString = |et, a| convert_pascal_string(et, &a.get(1).map(Sv::to_pstr).unwrap_or_default()).into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::byte_order;

    #[test]
    fn pascal_strings() {
        let mut et = ExifTool::new();
        let mut convert = |s: &[u8]| convert_pascal_string(&mut et, &s.into()).to_string();
        assert_eq!(convert(b""), "");
        assert_eq!(convert(b"\x03abc"), "abc");
        assert_eq!(convert(b"\x03abc\x02de"), "abc, de");
        assert_eq!(convert(b"\x03abc\x05de"), "abc");
        assert_eq!(convert(b"\0\0"), ", ");
        assert_eq!(convert(b"\x03ab\xe9"), "ab\u{e9}");
    }

    #[test]
    fn resource_headers() {
        let read = |data: &[u8], psb, end| {
            let mut pos = 0;
            let (tag, size) = read_resource(&Raf::from_data(data), psb, end, &mut pos)?;
            Ok((tag.to_string(), size, pos, byte_order()))
        };
        let ok = |tag: &str, size, pos, order| Ok((tag.to_string(), size, pos, order));
        assert_eq!(read(b"8BIMLr16\0\0\0\x10", false, 100), ok("Lr16", 16, 12, Order::Big));
        assert_eq!(read(b"8BIMLr16\0\0\0\0\0\0\0\x10", true, 100), ok("Lr16", 16, 16, Order::Big));
        assert_eq!(read(b"8BIMLr16\0\0\0\0\0\0\0\x10", true, 15), Err("Short PSB resource"));
        assert_eq!(read(b"8BIMLr16\0\0\0\0", true, 100), Err("Truncated PSB resource"));
        assert_eq!(read(b"MIB861rL\x10\0\0\0", false, 100), ok("Lr16", 16, 12, Order::Little));
        assert_eq!(read(b"46B8ABCD\x10\0\0\0\0\0\0\0", false, 100), ok("DCBA", 16, 16, Order::Little));
        assert_eq!(read(b"8B64ABCD\0\0\0\0\0\0\0\x20", false, 100), ok("ABCD", 32, 16, Order::Big));
        assert_eq!(read(b"8B6MABCD\0\0\0\0\0\0\0\x20", false, 100), Err("Bad resource type"));
        assert_eq!(read(b"8BIM", false, 100), Err("Error reading resource"));
        assert_eq!(read(b"8BIMabcd\0\0", false, 100), Err("Truncated PSB resource"));
        assert_eq!(read(b"8BIMabcd\0\0\0\x02", true, 100), ok("abcd", 2, 12, Order::Big));
    }
}
