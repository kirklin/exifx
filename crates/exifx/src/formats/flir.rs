// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `FLIR.pm`: images and videos of thermal cameras.

use crate::engine::binary::{byte_order, get16u, get32u, set_byte_order, toggle_byte_order, Order};
use crate::engine::charset::{pack_utf8, recompose, TextOrder};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};
use crate::rx;
use crate::write::tiff::make_tiff_header;

// ---- conversions -----------------------------------------------------------------------

/// Get the type of a raw image from its data. The image itself, with a TIFF header if
/// necessary, is stored in the member of the ExifTool object with the name of the tag.
///
/// @perl Image::ExifTool::FLIR::GetImageType
fn get_image_type(et: &mut ExifTool, val: &Sv, tag: &str) -> Sv {
    let (width, height) = (et.get(format!("{tag}Width")), et.get(format!("{tag}Height")));
    let mut data = val.to_pstr();
    let mut image_type = "DAT";
    // add TIFF header only if this looks like 16-bit raw data
    // (note: make_tiff_header currently works only for little-endian,
    //  and I haven't seen any big-endian samples, but check anyway)
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        image_type = "PNG";
    } else if data.starts_with(b"\xff\xd8\xff") {
        image_type = "JPG"; // (haven't seen this, but just in case - PH)
    } else if data.len() as i64 != image_area(&width, &height) * 2 {
        et.warn(format!("Unrecognized FLIR {tag} data format"));
    } else if byte_order() == Order::Little {
        data = [&make_tiff_header(width.to_int(), height.to_int(), 1, 16, None, None)[..], &data].concat().into();
        image_type = "TIFF";
    } else {
        et.warn(format!("Don't yet support big-endian TIFF {tag}"));
    }
    // save image data
    et.set(tag, data);
    image_type.into()
}

/// `$w * $h`
fn image_area(width: &Sv, height: &Sv) -> i64 {
    for (val, name) in [(height, "$h"), (width, "$w")] {
        if val.is_undef() {
            num::warn_undef_var(name, "multiplication (*)");
        }
    }
    width.to_int().saturating_mul(height.to_int())
}

/// Unescape a FLIR Unicode character: the text after a backslash.
///
/// @perl Image::ExifTool::FLIR::UnescapeFLIR
fn unescape_flir(code: &[u8]) -> PStr {
    if code.len() != 4 {
        return code.into(); // escaped ASCII char (eg. '\\')
    }
    pack_utf8(&[num::hex(code).to_int() as u32])
}

// ---- records --------------------------------------------------------------------------------

/// Process a FLIR text info record.
///
/// @perl Image::ExifTool::FLIR::ProcessFLIRText
fn process_flir_text(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let len = dir.dir_len.unwrap_or(0);
    if len < 12 {
        return 0;
    }
    et.verbose_dir("FLIR Text", None, None);
    let text = dir.data().substr(dir.start() + 12, len - 12);
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    let text = text.slice(..end); // truncate at null

    // the parameter text contains an additional header entry...
    if tags == table("FLIR::ParamInfo") {
        if let Some(m) = rx!(r"# (Generated) at (.*?)[\n\r]").captures(&text) {
            et.handle_tag(tags, m.pstr(1), m.pstr(2));
        }
    }
    for m in rx!(r#".(\d+).(label|value|param) (unicode|text) "(.*)""#).captures_iter(&text) {
        let id: PStr = [&m.pstr(2).ucfirst()[..], &m[1]].concat().into();
        let mut val = m.pstr(4);
        if m[3] == *b"unicode" && val.contains(&b'\\') {
            // convert escaped Unicode characters (backslash followed by 4 hex digits)
            let escaped = rx!(r"\\([0-9a-fA-F]{4}|.)"; "s");
            if let Some(v) = escaped.replace_all(&val, |c| unescape_flir(&c[1])) {
                val = v;
            }
            // (the original doesn't use the result, so the text stays UTF-8 for any character set)
            et.decode(&val, "UTF8");
        }
        if !tags.contains(&id) {
            add_tag_to_table(tags, &id, TagInfo::new(id.clone()), false);
        }
        et.handle_tag(tags, &id, val);
    }
    1
}

/// Process a FLIR measurement tool record.
///
/// (code-driven decoding isn't pretty, but sometimes it is necessary)
///
/// @perl Image::ExifTool::FLIR::ProcessMeasInfo
fn process_meas_info(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let start = dir.start();
    let end = start + dir.dir_len.unwrap_or(0);
    let mut pos = start + 12;
    if pos > end {
        return 0;
    }
    if get16u(&data, start) >= 0x100 {
        toggle_byte_order();
    }
    for i in 1.. {
        if pos + 2 > end {
            break;
        }
        let len = get16u(&data, pos);
        if len < 0x28 || pos + len > end {
            break;
        }
        et.verbose_dir(format!("MeasInfo {i}"), None, Some(len));
        let opts = DumpOpts {
            start: pos,
            len: Some(len),
            data_pos: dir.data_pos.unwrap_or(0),
            ..DumpOpts::default()
        };
        et.verbose_dump(&data, opts);
        let coord_len = get16u(&data, pos + 4);
        let id = |name: &str| PStr::from(format!("Meas{i}{name}"));
        // generate tag table entries for this tool if necessary
        for name in ["Type", "Params", "Label"] {
            if tags.contains(id(name)) {
                break;
            }
            let info = TagInfo::new(id(name));
            let first = tags.entry(format!("Meas1{name}").as_str());
            info.set_print_conv(first.as_ref().and_then(|e| e.single()).and_then(|t| t.print_conv()));
            add_tag_to_table(tags, id(name), info, false);
        }
        let at = |start: i64, size: i64| Parms { data_pos: dir.data_pos, ..Parms::at(&data, start, size) };
        // extract measurement tool type
        et.handle_tag_with(tags, id("Type"), Sv::Undef, at(pos + 0x0a, 2));
        let label = pos + 0x24 + coord_len;
        if label > end {
            break;
        }
        // extract measurement parameters
        et.handle_tag_with(tags, id("Params"), Sv::Undef, at(pos + 0x24, coord_len));
        // extract label (sometimes-null-terminated Unicode)
        // FLIR Tools v2.0 for Mac doesn't properly null-terminate these strings,
        // so end the string at any funny character
        let chars = (label..pos + len - 1).step_by(2).map(|p| get16u(&data, p) as u32);
        let chars: Vec<u32> = chars.take_while(|c| (0x20..=0x7f).contains(c)).collect();
        // convert to the ExifTool character set
        let val = recompose(Some(et), &chars, None, TextOrder::Current);
        et.handle_tag_with(tags, id("Label"), val, at(label, 2 * chars.len() as i64));
        pos += len; // step to next record
    }
    1
}

// ---- files ------------------------------------------------------------------------------------

/// Set the byte order of an FFF header by validating the version number.
///
/// (in my samples FLIR APP1 is big-endian, FFF files are little-endian)
fn find_byte_order(header: &[u8]) -> bool {
    // (have seen 100 and 101 - PH)
    let valid = || (100..200).contains(&get32u(header, 0x14));
    if valid() {
        return true;
    }
    toggle_byte_order();
    if valid() {
        return true;
    }
    toggle_byte_order();
    false
}

/// Process a FLIR FFF record. The table is `None` when reading an FFF or SEQ file.
/// Returns 1 if this was a valid FFF record.
///
/// FLIR file header (ref 3):
/// - 0x00 - string\[4] file format ID = "FFF\0"
/// - 0x04 - string\[16] file creator: seen "\0","MTX IR\0","CAMCTRL\0"
/// - 0x14 - int32u file format version = 100
/// - 0x18 - int32u offset to record directory
/// - 0x1c - int32u number of entries in record directory
/// - 0x20 - int32u next free index ID = 2
/// - 0x24 - int16u swap pattern = 0 (?)
/// - 0x28 - int16u\[7] spares
/// - 0x34 - int32u\[2] reserved
/// - 0x3c - int32u checksum
///
/// @perl Image::ExifTool::FLIR::ProcessFLIR
pub fn process_flir(et: &mut ExifTool, dir: &mut DirInfo, tags: Option<Table>) -> i64 {
    let raf = dir.raf.clone().unwrap_or_else(|| Raf::from_data(dir.data()));
    let base = raf.tell();
    // read and verify FFF header
    let Some(header) = raf.read_exact(0x40) else { return 0 };
    let kind = match header[..4] {
        [b'F', b'F', b'F', 0] => "FFF",
        [b'A', b'F', b'F', 0] => "AFF",
        _ => return 0,
    };
    // set file type if reading from FFF or SEQ file
    if tags.is_none() {
        et.set_file_type_to(Some(if kind == "FFF" { "FLIR" } else { "SEQ" }), None, None);
    }
    let in_doc = et.doc_num.truthy();
    if !find_byte_order(&header) {
        if in_doc {
            return 0;
        }
        et.warn(format!("Unsupported FLIR {kind} version"));
        return 1;
    }
    // read the FLIR record directory
    let pos = get32u(&header, 0x18);
    let num = get32u(&header, 0x1c);
    let entries = if raf.seek(base + pos, 0) { raf.read_exact(num * 0x20) } else { None };
    let Some(entries) = entries else {
        et.warn("Truncated FLIR FFF directory");
        return i64::from(!in_doc);
    };
    let tags = tags.unwrap_or_else(|| {
        et.set_group0 = Some("FLIR".into()); // (set group 0 to 'FLIR' for FFF files)
        table(if kind == "FFF" { "FLIR::FFF" } else { "FLIR::AFF" })
    });
    // process the header data
    et.handle_tag(tags, "_header", header);

    let indent = et.indent.clone();
    et.indent.push_str("| ");
    et.verbose_dir(kind, Some(num), None);
    let success = process_records(et, &raf, base, &entries, tags);
    et.set_group0 = None;
    et.indent = indent;

    // extract information from subsequent frames in SEQ file if ExtractEmbedded is used
    if dir.raf.is_some() && et.options.extract_embedded.truthy() && !in_doc {
        loop {
            et.doc_num = Sv::Int(et.doc_count + 1);
            let start = raf.tell();
            // (the document count will be incremented automatically if we extracted any tags)
            if process_flir(et, dir, Some(tags)) == 0 || raf.tell() <= start {
                break; // (the original never ends if a damaged frame points to itself)
            }
        }
        et.doc_num = Sv::Undef;
    }
    i64::from(success)
}

/// Process the records of an FFF file at the offset `base`. Returns false if no more
/// documents should be read.
///
/// FLIR record entry (ref 3):
/// - 0x00 - int16u record type
/// - 0x02 - int16u record subtype: RawData 1=BE, 2=LE, 3=PNG; 1 for other record types
/// - 0x04 - int32u record version: seen 0x64,0x66,0x67,0x68,0x6f,0x104
/// - 0x08 - int32u index id = 1
/// - 0x0c - int32u record offset from start of FLIR data
/// - 0x10 - int32u record length
/// - 0x14 - int32u parent = 0 (?)
/// - 0x18 - int32u object number = 0 (?)
/// - 0x1c - int32u checksum: 0 for no checksum
fn process_records(et: &mut ExifTool, raf: &Raf, base: i64, entries: &PStr, tags: Table) -> bool {
    let in_doc = et.doc_num.truthy();
    for i in 0..entries.len() as i64 / 0x20 {
        let entry = i * 0x20;
        let kind = get16u(entries, entry);
        if kind == 0 {
            et.vprint(0, format!("{}{i}) FLIR Record 0x00 (empty)\n", et.indent));
            continue;
        }
        let pos = get32u(entries, entry + 0x0c);
        let len = get32u(entries, entry + 0x10);
        et.vprint(
            0,
            format!("{}{i}) FLIR Record 0x{kind:02x}, offset 0x{pos:04x}, length 0x{len:04x}\n", et.indent),
        );
        // skip RawData records for embedded documents
        if kind == 1 && in_doc && et.options.extract_embedded.to_num() < 2.0 {
            if !raf.seek(base + pos + len, 0) {
                return false;
            }
            continue;
        }
        let record = if raf.seek(base + pos, 0) { raf.read_exact(len) } else { None };
        let Some(record) = record else {
            if in_doc {
                return false; // abort processing more documents
            }
            et.warn("Invalid FLIR record");
            break;
        };
        if tags.contains(kind) {
            let p = Parms { base: Some(base), data_pos: Some(pos), ..Parms::at(&record, 0, len) };
            et.handle_tag_with(tags, kind, Sv::Undef, p);
        } else if et.verbose() > 2 {
            et.verbose_dump(&record, DumpOpts { len: Some(len), data_pos: pos, ..DumpOpts::default() });
        }
    }
    true
}

/// Process a FLIR public image format (FPF) file.
///
/// @perl Image::ExifTool::FLIR::ProcessFPF
pub fn process_fpf(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    let Some(raf) = &dir.raf else { return 0 };
    let Some(data) = raf.read_exact(892).filter(|d| d.starts_with(b"FPF Public Image Format\0")) else {
        return 0;
    };
    // I think these are always little-endian, but check FPFVersion just in case
    set_byte_order("II");
    if get32u(&data, 0x20) & 0xffff == 0 {
        toggle_byte_order();
    }
    et.set_file_type();
    let mut d = DirInfo { data_pt: Some(data), parent: Some("FPF".into()), ..DirInfo::default() };
    et.process_directory(&mut d, table("FLIR::FPF"));
    1
}

crate::subs! { "Image::ExifTool::FLIR" =>
    Val UnescapeFLIR = |_, a| unescape_flir(&a.first().map(Sv::to_pstr).unwrap_or_default()).into();
    Val GetImageType = |et, a| match a {
        [_, val, tag, ..] => get_image_type(et, val, &tag.to_text()),
        _ => Sv::Undef,
    };
    Process ProcessFLIRText = process_flir_text;
    Process ProcessMeasInfo = process_meas_info;
    Process ProcessFLIR = |et, dir, tags| process_flir(et, dir, Some(tags).filter(|t| *t != Table::none()));
    Process ProcessFPF = |et, dir, _| process_fpf(et, dir);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_characters() {
        assert_eq!(unescape_flir(b"00e9"), "\u{e9}");
        assert_eq!(unescape_flir(b"20AC"), "\u{20ac}");
        assert_eq!(unescape_flir(b"0041"), "A");
        assert_eq!(unescape_flir(b"\\"), "\\");
        assert_eq!(unescape_flir(b"d800"), &b"\xed\xa0\x80"[..]);
    }

    /// ExifTool converts the text to another character set, but doesn't use the result.
    #[test]
    fn text_with_unicode() {
        let mut et = ExifTool::new();
        et.init();
        et.options.charset = "Latin".into();
        let text = br#".01.label unicode "Gr\00fc\00dfe \20ac \041f"
.02.label text "x\\y""#;
        let text = [&[0; 12][..], text].concat();
        et.process_directory(&mut DirInfo::from_data(text), table("FLIR::TextInfo"));
        let value = |tag: &str| et.value.get(tag.as_bytes()).map(Sv::to_text).unwrap_or_default();
        assert_eq!(value("Label01"), "Gr\u{fc}\u{df}e \u{20ac} \u{41f}");
        assert_eq!(value("Label02"), r"x\\y");
        assert_eq!(value("Warning"), "Some character(s) could not be encoded in Latin");
    }

    #[test]
    fn image_types() {
        let mut et = ExifTool::new();
        et.set("PaintImageWidth", 2);
        et.set("PaintImageHeight", 1);
        set_byte_order("II");
        assert_eq!(get_image_type(&mut et, &"abcd".into(), "PaintImage").to_text(), "TIFF");
        assert_eq!(et.str("PaintImage").len(), 0xcc + 4);
        assert_eq!(get_image_type(&mut et, &"abc".into(), "PaintImage").to_text(), "DAT");
        assert_eq!(et.str("PaintImage"), "abc");
        let png = Sv::from(&b"\x89PNG\r\n\x1a\n1234"[..]);
        assert_eq!(get_image_type(&mut et, &png, "PaintImage").to_text(), "PNG");
        set_byte_order("MM");
        assert_eq!(get_image_type(&mut et, &"abcd".into(), "PaintImage").to_text(), "DAT");
    }
}
