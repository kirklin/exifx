// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Font.pm`: font files in the formats TrueType and OpenType (including font
//! collections), WOFF and WOFF2, PostScript Type 1 (PFA, PFB) and its metrics (PFM, AFM).

mod woff;

use crate::engine::binary::{get16u, get32u, le32, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{get_lang_info, require, table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::formats::postscript::{get_input_record_separator, process_ps};
use crate::perl::{num, tr, PStr, Sv};
use crate::{pdata, rx};
use rustc_hash::FxHashMap;

/// OTF tags to process (skip all others)
fn is_processed(tag: &[u8]) -> bool {
    matches!(tag, b"name" | b"C2PA")
}

/// Is only the file type wanted (`FastScan` is 3)?
fn is_type_only(et: &ExifTool) -> bool {
    et.options.fast_scan.to_num() == 3.0
}

/// Read information from a TrueType font collection (TTC) (refs 2,3).
///
/// @perl Image::ExifTool::Font::ProcessTTC
fn process_ttc(et: &mut ExifTool, raf: &Raf, base: i64) -> i64 {
    let Some(head) = raf.read_exact(12) else { return 0 };
    if !rx!(r"^ttcf\0[\x01\x02]\0\0").is_match(&head) {
        return 0;
    }
    set_order(Order::Big);
    let num = get32u(&head, 8);
    // might as well put a limit on the number of fonts we will parse (< 256)
    if num >= 0x100 {
        return 0;
    }
    let Some(offsets) = raf.read_exact(num * 4) else { return 0 };
    et.set_file_type_to(Some("TTC"), None, None);
    if is_type_only(et) {
        return 1;
    }
    et.handle_tag(table("Font::Main"), "numfonts", num);
    // loop through all fonts in the collection
    for i in 0..num {
        let n = i + 1;
        et.vprint(0, format!("Font {n}:\n"));
        et.set_group1 = Some(format!("+{n}").into());
        if !raf.seek(get32u(&offsets, i * 4), 0) || process_otf(et, raf, base) == 0 {
            break;
        }
    }
    et.set_group1 = None;
    1
}

/// Read the languages of the language-tag record (in format 1 Naming table only) (ref 2).
/// `pos` is the position after the names.
fn read_languages(et: &mut ExifTool, data: &PStr, pos: i64, strings: i64) -> FxHashMap<i64, PStr> {
    let size = data.len() as i64;
    let mut languages = FxHashMap::default();
    if get16u(data, 0) != 1 || pos + 2 > size {
        return languages;
    }
    let count = get16u(data, pos);
    if pos + 2 + count * 4 >= size {
        return languages;
    }
    for i in 0..count {
        let pt = pos + 2 + i * 4;
        let len = get16u(data, pt);
        // make sure the language string length is reasonable (UTF-16BE)
        if len == 0 || len & 0x01 != 0 || len > 40 {
            break;
        }
        let start = get16u(data, pt + 2) + strings;
        if start + len > size {
            break;
        }
        let lang = et.decode_to(&data.substr(start, len), Some("UCS2"), Order::Big, Some("UTF8"), None);
        languages.insert(i + 0x8000, tr::keep(&lang, b"-_a-zA-Z0-9")); // remove naughty characters
    }
    languages
}

/// Process an OTF tag table entry (refs 1,2). `index` is the number of the entry, `offset`
/// its position in the file, or 0 if it was compressed, and `transformed` is true to skip
/// because data is transformed. Returns true to stop processing the table. (The data is `None` if the
/// entry starts behind the end of the uncompressed data.)
///
/// @perl Image::ExifTool::Font::ProcessTableEntry
fn process_table_entry(
    et: &mut ExifTool,
    index: i64,
    tag: &[u8],
    data: Option<&PStr>,
    offset: i64,
    transformed: bool,
) -> bool {
    let missing = |name: &str, op: &str| {
        if data.is_none() {
            num::warn_undef_var(name, op);
        }
    };
    let data = &data.cloned().unwrap_or_default();
    let size = data.len() as i64;
    if et.verbose() != 0 {
        missing("$size", "sprintf");
        let name = rx!(r"([\0-\x1f\x7f-\xff])").replace_all(tag, |c| format!("\\x{:02x}", c[1][0]).into());
        let name = name.unwrap_or_else(|| tag.into());
        let start = format!("{}{index}) Tag '", et.indent);
        let end = format!("' (offset 0x{offset:04x}, {size} bytes)\n");
        et.vprint(0, [start.as_bytes(), &name, end.as_bytes()].concat());
        if et.verbose() > 2 {
            missing("", "subtraction (-)");
            et.verbose_dump(data, DumpOpts { addr: Some(offset), ..DumpOpts::default() });
        }
        if !is_processed(tag) {
            return false;
        }
    }
    if transformed {
        return false;
    }
    missing("$size", "numeric lt (<)");
    if size < 8 {
        return false;
    }
    if tag != b"name" {
        et.handle_tag_with(table("Font::Main"), tag, Sv::Undef, Parms::first(data, Some(size)));
        return false;
    }
    // process the 'name' tag
    let entries = get16u(data, 2);
    let end = 6 + entries * 12;
    if end > size {
        et.warn("Truncated name record");
        return true;
    }
    let strings = get16u(data, 4);
    if strings < end || strings > size {
        et.warn("Invalid string offset");
        return true;
    }
    let languages = read_languages(et, data, end, strings);
    let old_indent = et.indent.clone();
    et.indent += "| ";
    let is_verbose = et.verbose() != 0;
    if is_verbose {
        et.verbose_dir("Name", Some(entries), None);
    }
    for i in 0..entries {
        process_name(et, data, offset, i, strings, &languages);
    }
    et.indent = old_indent;
    !is_verbose
}

/// Extract an entry of the naming table. `strings` is the start of the strings.
fn process_name(
    et: &mut ExifTool,
    data: &PStr,
    offset: i64,
    index: i64,
    strings: i64,
    languages: &FxHashMap<i64, PStr>,
) {
    let field = |i: i64| get16u(data, 6 + index * 12 + 2 * i);
    let (platform, encoding, lang_id, name_id, len, pos) = (field(0), field(1), field(2), field(3), field(4), field(5));
    let pos = pos + strings;
    if pos + len > data.len() as i64 {
        return;
    }
    let mut val = data.substr(pos, len);
    let mut lang = None;
    let mut charset = None;
    let system = pdata!("Font.pm/ttPlatform").lookup_int(platform).map(|n| n.text());
    // translate from specified encoding
    if let Some(sys) = system {
        lang = pdata!("Image::ExifTool::Font::ttLang")
            .lookup(sys)
            .and_then(|l| l.lookup_int(lang_id))
            .map(|n| n.to_pstr())
            .or_else(|| languages.get(&lang_id).cloned())
            .filter(PStr::truthy);
        // (uninterpreted text has an empty character set)
        let set = pdata!("Font.pm/ttCharset").lookup(sys).and_then(|c| c.lookup_int(encoding)).map(|n| n.text());
        charset = set.filter(|s| !s.is_empty());
        if let Some(charset) = charset {
            // translate to ExifTool character set
            val = et.decode(&val, charset);
        } else if set.is_none() && !et.flag("FontWarn") {
            et.warn(format!("Unknown {sys} character set ({encoding})"));
            et.set("FontWarn", 1);
        }
    } else {
        et.warn(format!("Unknown platform ({platform}) for name {name_id}"));
    }
    // get the tagInfo for our specific language (use 'en' for default)
    let names = table("Font::Name");
    let mut info = et.get_tag_info(names, name_id);
    if let (Some(i), Some(lang)) = (&info, lang.as_ref().filter(|l| *l != "en")) {
        if let Some(i) = get_lang_info(i, lang) {
            info = Some(i);
        }
    }
    let extra = (et.verbose() != 0).then(|| {
        let lang_id = if lang_id > 0x400 { format!("0x{lang_id:x}") } else { lang_id.to_string() };
        format!(
            ", Plat={platform}/{}, Enc={encoding}/{}, Lang={lang_id}/{}",
            system.unwrap_or("Unknown"),
            charset.unwrap_or("Unknown"),
            lang.as_ref().map_or("Unknown".into(), |l| l.to_text())
        )
        .into()
    });
    let parms = Parms {
        tag_info: info,
        data_pos: Some(offset),
        index: Some(index),
        extra,
        ..Parms::at(data, pos, len)
    };
    et.handle_tag_with(names, name_id, val, parms);
}

/// Read information from a TrueType font file (OTF or TTF) (refs 1,2).
///
/// @perl Image::ExifTool::Font::ProcessOTF
fn process_otf(et: &mut ExifTool, raf: &Raf, base: i64) -> i64 {
    let Some(head) = raf.read_exact(12) else { return 0 };
    if !rx!(r"^(\0\x01\0\0|OTTO|true|typ1|\xa5(kbd|lst))[\0\x01]").is_match(&head) {
        return 0;
    }
    et.set_file_type_to(Some(if head.starts_with(b"OTTO") { "OTF" } else { "TTF" }), None, None);
    if is_type_only(et) {
        return 1;
    }
    set_order(Order::Big);
    let count = get16u(&head, 4);
    if count == 0 || count >= 0x200 {
        return 0;
    }
    let Some(entries) = raf.read_exact(count * 16) else { return 0 };
    for (i, entry) in entries.as_chunks::<16>().0.iter().enumerate() {
        // look for tags to process
        let tag = &entry[..4];
        if !is_processed(tag) && et.verbose() == 0 {
            continue;
        }
        let (offset, size) = (get32u(entry, 8), get32u(entry, 12));
        let Some(data) = raf.read_at(offset + base, size) else {
            et.warn([b"Error reading '", tag, b"' data"].concat());
            continue;
        };
        if process_table_entry(et, i as i64, tag, Some(&data), offset, false) {
            break;
        }
    }
    1
}

/// Read information from an Adobe Font Metrics file (AFM, ACFM, AMFM) (ref 6).
///
/// @perl Image::ExifTool::Font::ProcessAFM
fn process_afm(et: &mut ExifTool, raf: &Raf) -> i64 {
    require("Image::ExifTool::PostScript");
    // (everything is one line if there are no line breaks at the beginning)
    let separator = get_input_record_separator(raf).unwrap_or_default();
    let line = raf.read_line_sep(separator).unwrap_or_default();
    let Some(c) = rx!(r"^Start(Comp|Master)?FontMetrics\s+\d+").captures(&line) else { return 0 };
    let file_type = match c.get(1) {
        Some(b"Comp") => "ACFM",
        Some(_) => "AMFM",
        None => "AFM",
    };
    et.set_file_type_to(Some(file_type), Some("application/x-font-afm"), None);
    if is_type_only(et) {
        return 1;
    }
    let table = table("Font::AFM");
    let mut comment: Option<PStr> = None;
    while let Some(line) = raf.read_line_sep(separator) {
        if !rx!(r"^Comment\s").is_match(&line) {
            if let Some(comment) = comment.take() {
                et.found_tag("Comment", comment);
            }
        }
        let Some(c) = rx!(r"^(\w+)\s+(.*?)[\x0d\x0a]").captures(&line) else { continue };
        let (mut tag, mut val) = (c.pstr(1), c.pstr(2));
        if tag == "Comment" {
            if let Some(c) = rx!(r"^(Creation Date):\s+(.*)").captures(&c[2]) {
                (tag, val) = (c.pstr(1), c.pstr(2));
            }
        }
        // (some values may be in brackets)
        if let Some(v) = rx!(r"^\((.*)\)$").replace(&val, |c| c.pstr(1)) {
            val = v;
        }
        if tag == "Comment" {
            // concatinate all comments into a single value
            comment = Some(comment.map_or(val.clone(), |c| [&c[..], b"\n", &val].concat().into()));
            continue;
        }
        let key = et.handle_tag(table, &tag, val);
        // end parsing if we start any subsection
        if !key.is_some_and(|k| k.truthy()) && tag.starts_with(b"Start") && tag != "StartDirection" {
            break;
        }
    }
    1
}

/// Read information from a Printer Font Metrics file. `head` is the start of the file.
/// Returns 0 if this isn't one.
fn process_pfm(et: &mut ExifTool, raf: &Raf, head: &[u8]) -> i64 {
    // validate file size
    if !raf.seek(0, 2) || raf.tell() <= 117 || raf.tell() != le32(head, 2) || !raf.seek(0, 0) {
        return 0;
    }
    // read PFM header
    let Some(head) = raf.read_exact(117) else { return 0 };
    set_order(Order::Little);
    // validate "DeviceType" string (must be "PostScript\0")
    // the DeviceType should be "PostScript\0", but FontForge
    // incorrectly writes "Postscript\0", so ignore case
    let device = raf.read_at(get32u(&head, 101), 11);
    if !device.is_some_and(|d| d.eq_ignore_ascii_case(b"postscript\0")) {
        return 0;
    }
    et.set_file_type_to(Some("PFM"), None, None);
    if is_type_only(et) {
        return 1;
    }
    let table = table("Font::Main");
    // process the PFM header
    let name_pos = get32u(&head, 105);
    et.handle_tag(table, "PFM", head);
    // extract the font names
    if raf.seek(name_pos, 0) {
        if let Some(c) = rx!(r"^([\x20-\xff]+)\0([\x20-\xff]+)\0").captures(&raf.read(256)) {
            et.handle_tag(table, "fontname", c.pstr(1));
            et.handle_tag(table, "postfont", c.pstr(2));
        }
    }
    1
}

/// Read information from various format font files.
///
/// @perl Image::ExifTool::Font::ProcessFont
fn process_font(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let base = dir.base.unwrap_or(0);
    let head = raf.read(24);
    if head.is_empty() || !raf.seek(0, 0) {
        return 0;
    }
    if rx!(r"^(\0\x01\0\0|OTTO|true|typ1)[\0\x01]").is_match(&head) {
        process_otf(et, &raf, base) // OTF, TTF
    } else if rx!(r"^ttcf\0[\x01\x02]\0\0").is_match(&head) {
        process_ttc(et, &raf, base) // TTC
    } else if rx!(r"^Start(Comp|Master)?FontMetrics\s+\d+").is_match(&head) {
        process_afm(et, &raf) // AFM
    } else if let Some(c) = rx!(r"^(.{6})?%!(PS-(AdobeFont-|Bitstream )|FontType1-)"; "s").captures(&head) {
        // PFA, PFB
        if c.get(1).is_some() && raf.seek(6, 0) {
            et.set_file_type_to(Some("PFB"), None, None);
        }
        require("Image::ExifTool::PostScript");
        process_ps(et, dir, Table::none())
    } else if matches!(head[..], [0, 1 | 2, ..]) {
        process_pfm(et, &raf, &head) // PFM
    } else {
        woff::process_woff(et, &raf)
    }
}

crate::subs! { "Image::ExifTool::Font" =>
    Process ProcessFont = process_font;
    Process ProcessOTF = |et, dir, _| match &dir.raf {
        Some(raf) => process_otf(et, &raf.clone(), dir.base.unwrap_or(0)),
        None => 0,
    };
}
