// SPDX-License-Identifier: GPL-3.0-or-later
//! Processing of a file or a block of XMP: finds out what kind of XML it is and how it is encoded.

use super::parser::parse_xmp;
use super::*;

/// What is known about the XML before it is parsed.
#[derive(Default)]
struct Source {
    data: PStr,
    /// Position and length of the XMP in the data.
    start: usize,
    len: usize,
    /// Length given by the caller, if there is less data (as for the XML of Office documents).
    /// It is only printed.
    given_len: Option<i64>,
    /// Format of the characters if they have more than one byte (`n`, `v`, `N` or `V`, as in the
    /// `unpack` function of Perl).
    format: Option<char>,
    /// The byte order mark, if the text might be encoded twice.
    double: Option<PStr>,
    has_bom: bool,
    is_xml: bool,
    is_rdf: bool,
    is_svg: bool,
}

/// Is there any of the names of the outermost element in XMP: `/^<x(mp)?:x[ma]pmeta/`
fn is_xmpmeta(d: &[u8]) -> Option<usize> {
    [&b"<x:xmpmeta"[..], b"<x:xapmeta", b"<xmp:xmpmeta", b"<xmp:xapmeta"]
        .iter()
        .find(|s| d.starts_with(s))
        .map(|s| s.len())
}

/// Position after the first of these names.
fn find_xmpmeta(d: &[u8]) -> Option<usize> {
    let mut pos = 0;
    loop {
        pos = find(d, pos, b"<x")?;
        if let Some(n) = is_xmpmeta(&d[pos..]) {
            return Some(pos + n);
        }
        pos += 1;
    }
}

/// Does the data begin with this text, with any number of null characters before each character?
fn starts_with_spaced(d: &[u8], text: &[u8]) -> bool {
    let mut d = d.iter();
    text.iter().all(|c| d.find(|b| **b != 0) == Some(c))
}

/// Byte order mark at the beginning of the data: `/((\0\0)?\xfe\xff|\xff\xfe(\0\0)?|\xef\xbb\xbf)/`
fn byte_order_mark(d: &[u8]) -> Option<&[u8]> {
    let marks: [&[u8]; 5] = [b"\0\0\xfe\xff", b"\xfe\xff", b"\xff\xfe\0\0", b"\xff\xfe", b"\xef\xbb\xbf"];
    marks.into_iter().find(|m| d.starts_with(m))
}

/// `ProcessXMP($et, $dirInfo, $tagTablePtr)`: extract information from XMP data, or from an XMP,
/// SVG, INX, PLIST or other XML file. Returns 1 on success.
///
/// The following flavours of XMP files are currently recognized:
/// - standard XMP with xpacket, x:xmpmeta and rdf:RDF elements
/// - XMP that is missing the xpacket and/or x:xmpmeta elements
/// - mutant Microsoft XMP with xmp:xmpmeta element
/// - XML files beginning with `<xml`
/// - SVG files that begin with `<svg` or `<!DOCTYPE svg`
/// - XMP and XML files beginning with a UTF-8 byte order mark
/// - UTF-8, UTF-16 and UTF-32 encoded XMP
/// - erroneously double-UTF8 encoded XMP
/// - otherwise valid files with leading XML comment
///
/// @perl Image::ExifTool::XMP::ProcessXMP
pub fn process_xmp(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let mut table = Some(table).filter(|t| !t.is_none());
    let path = et.metadata_path();
    // namespaces and prefixes currently in effect while parsing the file,
    // and lookup to translate brain-dead-Microsoft-Photo-software prefixes
    let state = et.xmp();
    state.clear_ns();
    state.about = None;
    state.validate = None; // don't validate by default
    state.validate_lang.clear();

    if !check_path(et, dir, &path) {
        return 1;
    }
    let mut src = match &dir.data_pt {
        Some(_) => from_directory(dir),
        None => match from_file(et, dir, &mut table) {
            Ok(s) => s,
            Err(result) => return result,
        },
    };
    // decode the first layer of double-encoded UTF text (if necessary)
    if let Some(bom) = src.double.take() {
        decode_double(et, &mut src, &bom, dir.raf.is_some());
    }
    if extract_block(et, dir, &src) {
        return 1;
    }
    let table = table.unwrap_or_else(|| table::table("XMP::Main"));
    if et.options.verbose.truthy() && !et.is_capturing_xmp() {
        let name = if src.is_svg { "SVG".into() } else { table.group(1) };
        et.verbose_dir(name, Some(0), Some(src.given_len.unwrap_or(src.len as i64)));
    }
    find_encoding(et, &mut src);
    // warn if standard XMP is missing xpacket wrapper
    if et.xmp().no_xpacket != 0
        && et.options.validate.truthy()
        && standard_path(et).is_some_and(|p| p.truthy() && p == path)
        && !dir.flag("IsExtended")
        && !et.doc_num.truthy()
    {
        et.warn_minor("XMP is missing xpacket wrapper", 1);
    }
    if let Some(format) = src.format {
        // convert into UTF-8
        let data = src.data.slice(src.start..src.start + src.len);
        let mut out = Vec::with_capacity(data.len());
        for c in unpack(&data, format) {
            charset::push_utf8(&mut out, c);
        }
        src.data = out.into();
        src.start = 0;
        src.len = src.data.len();
    }
    // avoid scanning for XMP later in case ScanForXMP is set
    if table == main_table() {
        et.set("FoundXMP", 1);
    }
    // set XMP parsing options
    et.xmp().opts = dir.xmp_opts.unwrap_or_default();
    // ignore any specified properties (XML hack)
    let ignored = dir.get("IgnoreProp").as_hash().map(|h| {
        h.iter().filter(|(_, v)| v.truthy()).map(|(k, _)| k.clone()).collect::<FxHashSet<PStr>>()
    });
    NAMESPACES.with_borrow_mut(|n| n.ignore_prop = ignored.unwrap_or_default());

    // need to preserve list indices to be able to handle multi-dimensional lists
    let mut keep_flat = false;
    if et.options.struct_.truthy() {
        if et.options.struct_.to_pstr() == "2" {
            keep_flat = true; // preserve flattened tags
            // setting NO_LIST to 0 combines list items in a TAG_EXTRA "NoList" element
            // to allow them to be re-listed later if necessary.  A "NoListDel" element
            // is also created for tags that wouldn't have existed.
            et.no_list = Some(false);
        } else {
            et.no_list = Some(true);
        }
    }
    // don't generate structures if this isn't real XMP
    if dir.flag("BlockInfo") || dir.flag("NoStruct") {
        et.xmp().no_struct = true;
    }

    // parse the XMP
    let mut result = 0;
    if parse_xmp(et, table, &src.data, src.start..src.start + src.len) != 0 {
        result = 1;
    } else if dir.name() == "XMP" {
        // if DirName was 'XMP' we expect well-formed XMP, so set Warning since it wasn't
        // (but allow empty XMP as written by some PhaseOne cameras)
        let xmp = &src.data[src.start..src.start + src.len];
        if dir.raf.is_none() && dir.start() > dir.data().len() as i64 {
            warn("substr outside of string");
            num::warn_undef_var("$xmp", "pattern match (m//)");
        }
        let blank = xmp.iter().take_while(|b| **b == b' ').count();
        let null = xmp[blank..].iter().take_while(|b| **b == 0).count();
        if matches!(xmp[blank + null..], [] | [b'\n']) {
            et.warn("Invalid XMP");
        } else {
            et.warn_minor("Empty XMP", 1);
            result = 1;
        }
    }
    et.xmp().no_struct = false;

    // return the data if successful in case we want it for writing
    if result != 0 && dir.raf.is_some() {
        dir.data_pt = Some(src.data);
    }
    // restore structures if necessary
    if et.xmp().is_struct {
        if !dir.flag("NoStruct") {
            restore_struct(et, keep_flat);
        }
        et.xmp().is_struct = false;
    }
    // reset NO_LIST flag (must do this _after_ restore_struct() above)
    et.no_list = None;
    let state = et.xmp();
    state.opts = ParseOpts::default();
    state.clear_ns();
    result
}

impl State {
    /// Forget the namespaces that were found in the XML.
    fn clear_ns(&mut self) {
        self.cur_uri.clear();
        self.cur_ns.clear();
        self.xlat_ns = Rc::default(); // (outer levels may still use the old one)
        self.defined_ns.clear();
    }
}

/// `$stdPath{$$et{FILE_TYPE}}`: standard location of the XMP in this type of file.
fn standard_path(et: &ExifTool) -> Option<PStr> {
    pdata!("Image::ExifTool::XMP::stdPath").lookup(&et.file_type).map(|n| n.to_pstr())
}

/// Check if this is the standard location for XMP, if that is important. Returns false if the
/// XMP must be ignored.
fn check_path(et: &mut ExifTool, dir: &DirInfo, path: &PStr) -> bool {
    // ignore non-standard XMP while in strict MWG compatibility mode
    let is_strict = crate::formats::mwg::is_strict();
    let validate = et.options.validate.truthy();
    if !(is_strict || validate)
        || et.is_capturing_xmp()
        || et.doc_num.truthy()
        || (dir.name() != "XMP" && et.file_type != "XMP")
    {
        return true;
    }
    if validate {
        et.xmp().validate = Some(FxHashSet::default());
    }
    let message = |text: &str| [text.as_bytes(), path].concat();
    let is_standard = standard_path(et).is_none_or(|p| !p.truthy() || p == *path);
    if !is_standard && is_strict {
        et.warn(message("Ignored non-standard XMP at "));
        return false;
    }
    if !is_standard {
        et.warn_minor(message("Non-standard XMP at "), 1);
    } else if !dir.flag("IsExtended") {
        if et.dir_count.get(&b"XMP"[..]).is_some_and(|n| *n != 0) {
            et.warn(message("Duplicate XMP at "));
        }
        *et.dir_count.entry("XMP".into()).or_insert(0) += 1; // count standard XMP
    }
    true
}

/// XMP in memory.
fn from_directory(dir: &DirInfo) -> Source {
    let data = dir.data();
    let start = usize::try_from(dir.start()).unwrap_or(0).min(data.len());
    let len = dir.dir_len.filter(|n| *n != 0).map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(0));
    let rest = data.len() - start;
    let given_len = dir.dir_len.filter(|n| *n > rest as i64);
    let mut src = Source { start, len: len.min(rest), given_len, ..Source::default() };
    // check leading BOM (may indicate double-encoded UTF)
    if let Some(bom) = byte_order_mark(&data[start..]) {
        let text = &data[start + bom.len()..];
        if starts_with_spaced(text, b"<?xpacket") {
            src.double = Some(bom.into());
        } else if starts_with_spaced(text, b"<?xml ") {
            // handle UTF-16/32 XML
            // (UTF-8 is taken as UTF-16 here, as in ExifTool)
            src.format = Some(match (bom.ends_with(b"\xfe\xff"), bom.len() == 4) {
                (true, true) => 'N',
                (true, false) => 'n',
                (false, true) => 'V',
                (false, false) => 'v',
            });
            src.is_xml = true;
        }
    }
    src.data = data;
    src
}

/// Remove null characters, which is a cheap conversion to UTF-8.
fn without_nulls(d: &[u8]) -> Vec<u8> {
    d.iter().copied().filter(|b| *b != 0).collect()
}

/// Length of a comment with the white space around it: `/^\s*<!--.*?-->\s+/s`. The result is
/// `None` if there is no comment, and 0 if it isn't complete.
fn leading_comment(d: &[u8]) -> Option<usize> {
    let start = d.iter().take_while(|b| is_space(b)).count();
    if !d[start..].starts_with(b"<!--") {
        return None;
    }
    let mut pos = start + 4;
    while let Some(i) = find(d, pos, b"-->") {
        let space = d[i + 3..].iter().take_while(|b| is_space(b)).count();
        if space > 0 {
            return Some(i + 3 + space);
        }
        pos = i + 1;
    }
    Some(0)
}

/// Identify a file, and read it. The error is the return value of [`process_xmp`].
fn from_file(et: &mut ExifTool, dir: &mut DirInfo, table: &mut Option<Table>) -> Result<Source, i64> {
    let Some(raf) = dir.raf.clone() else { return Err(0) };
    // read information from XMP file
    let mut buff = raf.read(256).to_vec();
    if buff.is_empty() {
        return Err(0);
    }
    let mut text = without_nulls(&buff);
    // remove leading comments if they exist (eg. ImageIngester)
    while let Some(len) = leading_comment(&text) {
        // remove the comment if it is complete
        if len > 0 {
            text.drain(..len);
            // continue with parsing if we have more than 128 bytes remaining
            if text.len() > 128 {
                continue;
            }
        } else if text.len() > 10000 {
            return Err(0); // don't read more than 10k when looking for the end of comment
        }
        let more = raf.read(256); // read more data if available
        if more.is_empty() {
            break;
        }
        text.extend(without_nulls(&more));
        buff.extend_from_slice(&more);
    }
    let mut src = Source::default();
    let mut file_type: Option<PStr> = None;
    let mut mime = None;
    let mut has_xmp = false;
    // check to see if this is XMP format
    // (CS2 writes .XMP files without the "xpacket begin")
    let first = &text[text.iter().take_while(|b| is_space(b)).count()..];
    if first.starts_with(b"<?xpacket begin=") || is_xmpmeta(first).is_some() {
        has_xmp = true;
    } else {
        // also recognize XML files and .XMP files with BOM and without x:xmpmeta
        let marks: [&[u8]; 3] = [b"\xfe\xff", b"\xff\xfe", b"\xef\xbb\xbf"];
        let bom = marks.into_iter().find(|m| text.starts_with(m)).unwrap_or_default();
        let rest = &text[bom.len()..];
        let is_word = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
        let is_svg = rest.strip_prefix(b"<svg").is_some_and(|r| !is_word(r.first()));
        let is_xml = rest.starts_with(b"<?xml");
        let is_rdf = rest.starts_with(b"<rdf:RDF");
        let mut is_utf8 = false;
        if is_xml || is_rdf || is_xmpmeta(rest).is_some() || (bom.len() != 2 && is_svg) {
            match bom {
                b"\xfe\xff" => src.format = Some('n'), // UTF-16 or 32 MM with BOM
                b"\xff\xfe" => src.format = Some('v'), // UTF-16 or 32 II with BOM
                _ => is_utf8 = true, // UTF-8 with BOM or unknown encoding without BOM
            }
        } else if !bom.is_empty() && rest.starts_with(b"<?xpacket begin=") {
            src.double = Some(bom.into()); // double-encoded UTF
        } else {
            return Err(0); // not recognized XMP or XML
        }
        src.has_bom = !bom.is_empty();
        if is_xml {
            if is_utf8 && is_indesign(&text) {
                if et.is_capturing_xmp() {
                    et.error("ExifTool does not yet support writing of INX files");
                    return Err(0);
                }
                et.xmp().validate = None; // don't validate INX
                file_type = Some("INX".into());
            } else if find_xmpmeta(&text).is_some() {
                has_xmp = true;
            } else {
                et.xmp().validate = None; // don't validate XML
                // identify SVG images and PLIST files by DOCTYPE if available
                if let Some(name) = doc_type(&text) {
                    match name {
                        b"svg" => src.is_svg = true,
                        b"plist" => file_type = Some("PLIST".into()),
                        b"REDXIF" => {
                            file_type = Some("RMD".into());
                            mime = Some("application/xml");
                        }
                        b"fcpxml" => {} // Final Cut Pro XML
                        _ => return Err(0),
                    }
                } else if has_element(&text, b"<svg") {
                    src.is_svg = true;
                } else if find(&text, 0, b"<rdf:RDF").is_some() {
                    src.is_rdf = true;
                } else if has_element(&text, b"<plist") {
                    file_type = Some("PLIST".into());
                }
            }
            src.is_xml = true;
        } else if is_rdf {
            src.is_rdf = true; // recognize XMP without x:xmpmeta element
        } else if is_svg {
            src.is_svg = true;
            src.is_xml = true;
        }
        if src.is_svg && et.is_capturing_xmp() {
            et.error("ExifTool does not yet support writing of SVG images");
            return Err(0);
        }
        src.format = match buff[..] {
            [0, 0, ..] => Some('N'),       // UTF-32 MM with or without BOM
            [_, _, 0, 0, ..] => Some('V'), // UTF-32 II with or without BOM
            _ if src.format.is_some() => src.format,
            [0, ..] => Some('n'),    // UTF-16 MM without BOM
            [_, 0, ..] => Some('v'), // UTF-16 II without BOM
            _ => None,
        };
    }
    let ext = et.file_ext.clone().unwrap_or_default();
    match &file_type {
        Some(t) if *t == "PLIST" => {
            if ext == "MODD" {
                file_type = Some(ext);
            }
            *table = get_tag_table("Image::ExifTool::PLIST::Main");
            dir.xmp_opts.get_or_insert_default().found_proc = Some(crate::formats::plist::found_tag);
        }
        Some(_) => {}
        None if src.is_svg => file_type = Some("SVG".into()),
        None if src.is_xml && !has_xmp && !src.is_rdf => {
            // recognize COS by extension
            file_type = Some(if ext == "COS" { ext } else { "XML".into() });
        }
        None => {}
    }
    et.set_file_type_to(file_type.as_ref().map(|t| t.to_text()).as_deref(), mime, None);
    if et.options.fast_scan.to_num() == 3.0 {
        return Err(1);
    }
    if file_type.is_some_and(|t| t == "INX") {
        src.data = read_inx(et, &raf)?;
    } else {
        // read the entire file
        if !raf.seek(0, 2) {
            return Err(0);
        }
        let size = raf.tell();
        if size <= 0 || !raf.seek(0, 0) {
            return Err(0);
        }
        src.data = raf.read(size);
        if src.data.len() as i64 != size {
            return Err(0);
        }
    }
    src.len = src.data.len();
    Ok(src)
}

/// Is this an InDesign file: `/^[^\n\r]*[\n\r]+<\?aid /s`
fn is_indesign(d: &[u8]) -> bool {
    let is_end = |b: &u8| matches!(b, b'\n' | b'\r');
    let Some(end) = d.iter().position(is_end) else { return false };
    let next = end + d[end..].iter().take_while(|b| is_end(b)).count();
    d[next..].starts_with(b"<?aid ")
}

/// Name of the document type: `/<!DOCTYPE\s+(\w+)/`
fn doc_type(d: &[u8]) -> Option<&[u8]> {
    const START: &[u8] = b"<!DOCTYPE";
    let mut pos = 0;
    loop {
        pos = find(d, pos, START)? + START.len();
        let start = pos + d[pos..].iter().take_while(|b| is_space(b)).count();
        let len = d[start..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
        if start > pos && len > 0 {
            return Some(&d[start..start + len]);
        }
    }
}

/// Is there an element with this name: `/<svg[\s>]/`
fn has_element(d: &[u8], name: &[u8]) -> bool {
    let mut pos = 0;
    while let Some(i) = find(d, pos, name) {
        pos = i + name.len();
        if d.get(pos).is_some_and(|b| is_space(b) || *b == b'>') {
            return true;
        }
    }
    false
}

/// Brute force search for the first XMP packet in an INX file:
/// - start: `<![CDATA[<?xpacket begin` (24 bytes)
/// - end: `<?xpacket end="r"?>]]>` (22 bytes)
fn read_inx(et: &mut ExifTool, raf: &Raf) -> Result<PStr, i64> {
    const START: &[u8] = b"<![CDATA[<?xpacket begin";
    const END: &[u8] = b"<?xpacket end=\"";
    if !raf.seek(0, 0) {
        return Err(0);
    }
    let mut buff = raf.read(65536).to_vec();
    if buff.is_empty() {
        return Err(1);
    }
    let start = loop {
        if let Some(i) = find(&buff, 0, START) {
            break i;
        }
        let more = raf.read(65536);
        if more.is_empty() {
            return Err(1);
        }
        buff.drain(..buff.len().saturating_sub(24));
        buff.extend_from_slice(&more);
    };
    buff.drain(..start + 9); // (discard '<![CDATA[' and before)
    let mut pos = 0;
    loop {
        while let Some(i) = find(&buff, pos, END) {
            pos = i + END.len();
            if let Some([b'r' | b'w', b'"', b'?', b'>', b']', b']', b'>']) = buff.get(pos..pos + 7) {
                buff.truncate(pos + 4); // (discard ']]>' and after)
                return Ok(buff.into());
            }
        }
        // don't miss end pattern if it was split
        // (this counts from the end of the new data if there was less than that before)
        let n = buff.len();
        let more = raf.read(65536);
        if more.is_empty() {
            et.warn("Missing xpacket end");
            return Err(1);
        }
        buff.extend_from_slice(&more);
        pos = if n >= 22 { n - 22 } else { (buff.len() + n).saturating_sub(22) };
    }
}

/// `unpack("$fmt*", $data)`
fn unpack(d: &[u8], format: char) -> impl Iterator<Item = u32> + '_ {
    let size = if matches!(format, 'n' | 'v') { 2 } else { 4 };
    let is_big = matches!(format, 'n' | 'N');
    d.chunks_exact(size).map(move |c| {
        let add = |n: u32, b: &u8| n << 8 | u32::from(*b);
        if is_big { c.iter().fold(0, add) } else { c.iter().rev().fold(0, add) }
    })
}

/// Decode text that has a byte order mark. If its characters are bytes of UTF-8, it was
/// converted to UTF twice, otherwise only the mark is removed.
fn decode_double(et: &mut ExifTool, src: &mut Source, bom: &PStr, is_file: bool) {
    // remove leading BOM
    let data = src.data.slice(src.start + bom.len()..);
    let decoded: Option<Vec<u8>> = if *bom == "\u{feff}" {
        let (chars, is_bad) = charset::decode_utf8(&data);
        chars.into_iter().map(|c| u8::try_from(c).ok()).collect::<Option<_>>().filter(|_| !is_bad)
    } else {
        let format = match (bom.len(), bom.ends_with(b"\xfe\xff")) {
            (2, true) => 'n',
            (2, false) => 'v',
            (_, true) => 'N',
            (_, false) => 'V',
        };
        unpack(&data, format).map(|c| u8::try_from(c).ok()).collect()
    };
    src.data = match decoded {
        Some(d) => {
            et.warn("XMP is double UTF-encoded");
            d.into() // use the decoded XMP
        }
        None => {
            if !is_file {
                et.warn("Superfluous BOM at start of XMP");
            }
            data // use XMP with the BOM removed
        }
    };
    src.start = 0;
    src.len = src.data.len();
    src.given_len = None;
}

/// Extract XMP/XML as a block if specified. Returns true if nothing else should be extracted.
fn extract_block(et: &mut ExifTool, dir: &DirInfo, src: &Source) -> bool {
    let info = match dir.get("BlockInfo") {
        Sv::Tag(t) => Some(t),
        _ => None,
    };
    let name = info.as_ref().map_or_else(|| "XMP".into(), |t| t.name());
    let lc = name.to_ascii_lowercase();
    let extract = et.option("BlockExtract");
    let is_requested = et.req_tag_lookup.contains(&lc[..])
        || (et.flag("TAGS_FROM_FILE") && !et.excl_tag_lookup.contains(&lc[..]))
        || extract.truthy();
    let is_file = name == "XMP" && et.str("FileType") == "XMP";
    if !is_requested || !(is_file || (name.truthy() && dir.name() == name)) {
        return false;
    }
    let block = src.data.slice(src.start..src.start + src.len);
    match &info {
        Some(t) => et.found_tag(t, block),
        None => et.found_tag("XMP", block),
    };
    extract.truthy() && extract.to_num() > 1.0
}

/// Look for UTF-16 or UTF-32 encoded XMP, and save what is known about the XML.
fn find_encoding(et: &mut ExifTool, src: &mut Source) {
    const BEGIN: &[u8] = b"<?xpacket begin=";
    let no_xpacket = 1 + i64::from(src.has_bom);
    let state = et.xmp();
    state.is_xml = false;
    state.is_svg = false;
    let data = &src.data[src.start..];
    if src.is_xml || src.is_rdf {
        state.is_xml = src.is_xml;
        state.is_svg = src.is_svg;
        state.no_xpacket = no_xpacket;
        return;
    }
    state.no_xpacket = 0;
    if data.starts_with(BEGIN) {
        return;
    }
    if src.len > 0 && find_xmpmeta(&data[..src.len - 1]).is_some() {
        state.no_xpacket = no_xpacket;
        return;
    }
    // the text with null characters after each character
    let spaced = |d: &[u8], nulls: usize| {
        let mut text = Vec::new();
        for c in BEGIN {
            text.push(*c);
            text.resize(text.len() + nulls, 0);
        }
        // (there must be another character)
        (d.starts_with(&text) && d.len() > text.len()).then_some(text.len() + 1)
    };
    let mut is_bad = false;
    src.format = None; // (no encoded XMP)
    // check for UTF-16 encoding (one \0 between characters), then
    // for UTF-32 encoding (with three \0's between characters)
    for (nulls, big, little, big_mark, little_mark) in [
        (1, 'n', 'v', &b"\xfe\xff"[..], &b"\0\xff\xfe"[..]),
        (3, 'N', 'V', b"\0\0\xfe\xff", b"\0\0\0\xff\xfe\0\0"),
    ] {
        // should be big-endian if we have leading nulls
        let is_big = data.len() > nulls && data[..nulls].iter().all(|b| *b == 0);
        let start = if is_big { nulls } else { 0 };
        if let Some(n) = spaced(&data[start..], nulls) {
            // validate byte ordering by checking for U+FEFF character
            src.format = Some(if is_big { big } else { little });
            is_bad = !data[start + n..].starts_with(if is_big { big_mark } else { little_mark });
            break;
        }
    }
    if is_bad {
        et.warn("Invalid XMP encoding marker");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        assert_eq!(byte_order_mark(b"\xff\xfe\0\0<\0\0\0"), Some(&b"\xff\xfe\0\0"[..]));
        assert_eq!(byte_order_mark(b"\xff\xfe<\0"), Some(&b"\xff\xfe"[..]));
        assert_eq!(byte_order_mark(b"\0\xfe\xff"), None);
        assert!(starts_with_spaced(b"\0<\0\0?x\0", b"<?x"));
        assert!(!starts_with_spaced(b"\0<\0\0?", b"<?x"));
    }

    #[test]
    fn comments() {
        assert_eq!(leading_comment(b"<?xml"), None);
        assert_eq!(leading_comment(b" <!-- a -->"), Some(0));
        assert_eq!(leading_comment(b" <!-- a --> \n<?xml"), Some(13));
        assert_eq!(leading_comment(b"<!-->--> <?xml"), Some(9));
    }

    #[test]
    fn kinds_of_xml() {
        assert_eq!(doc_type(b"<?xml?><!DOCTYPE plist PUBLIC"), Some(&b"plist"[..]));
        assert_eq!(doc_type(b"<!DOCTYPE>"), None);
        assert!(is_indesign(b"<?xml version=\"1.0\"?>\r\n<?aid style=\"33\"?>"));
        assert!(!is_indesign(b"<?aid "));
        assert!(has_element(b"<svgx><svg\n", b"<svg"));
        assert!(!has_element(b"<svgx>", b"<svg"));
        assert_eq!(find_xmpmeta(b"<x><xmp:xmpmeta"), Some(15));
    }

    #[test]
    fn characters() {
        assert_eq!(unpack(b"\0a\0b\0", 'n').collect::<Vec<_>>(), [97, 98]);
        assert_eq!(unpack(b"a\0\0\0", 'V').collect::<Vec<_>>(), [97]);
    }
}
