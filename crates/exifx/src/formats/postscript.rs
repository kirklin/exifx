// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PostScript.pm`: PostScript, EPS and Adobe Illustrator files, and Type 1 fonts.
//!
//! Metadata is in comments that follow Adobe's document structuring conventions, and in
//! blocks of data between two of these comments.

use crate::engine::binary::{get32u, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::TagId;
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::zlib::{Inflate, Status, Wrap};
use crate::perl::{pstr, PStr, Sv};
use crate::rx;
use std::collections::VecDeque;

crate::subs! { "Image::ExifTool::PostScript" =>
    Process ProcessPS = process_ps;
    Process ProcessEPS = process_ps;
    Val ImageSize = image_size;
    Val UnescapePostScript = |_, a| unescape(&a.first().map(Sv::to_pstr).unwrap_or_default(), true).into();
}

// @perl Image::ExifTool::PostScript::AUTOLOAD (not needed)

/// Limit for compressed Illustrator data in compressed data, which isn't normal at all.
const MAX_DEPTH: u32 = 10;

/// Get image width or height from the values of ImageData and BoundingBox.
///
/// @perl Image::ExifTool::PostScript::ImageSize
fn image_size(_: &mut ExifTool, args: &[Sv]) -> Sv {
    let [vals, height] = args else { return Sv::Undef };
    let height = height.truthy();
    if let Some(m) = rx!(r"^(\d+) (\d+)").captures(&vals.at(0).to_pstr()) {
        return Sv::Str(m.pstr(1 + usize::from(height)));
    }
    if let Some(m) = rx!(r"^(\d+) (\d+) (\d+) (\d+)").captures(&vals.at(1).to_pstr()) {
        let n = |i| Sv::Str(m.pstr(i)).to_num();
        return if height { n(4) - n(2) } else { n(3) - n(1) }.into();
    }
    Sv::Undef
}

/// Set PostScript format error warning, and the file type if not done already.
///
/// @perl Image::ExifTool::PostScript::PSErr
fn ps_err(et: &mut ExifTool, msg: &str) -> i64 {
    let ai = et.file_ext.as_ref().is_some_and(|e| *e == "AI");
    et.set_file_type_to(Some(if ai { "AI" } else { "PS" }), None, None);
    et.warn(format!("PostScript format error ({msg})"));
    1
}

/// Return input record separator to use for the specified file: how the first line ends.
/// `None` if there are no line breaks in the next 256 bytes.
///
/// @perl Image::ExifTool::PostScript::GetInputRecordSeparator
pub fn get_input_record_separator(raf: &Raf) -> Option<&'static [u8]> {
    let pos = raf.tell(); // save current position
    let data = raf.read(256);
    if data.is_empty() {
        return None;
    }
    let find = |c| data.iter().position(|b| *b == c).unwrap_or(999);
    let (lf, cr) = (find(b'\n'), find(b'\r'));
    raf.seek(pos, 0); // restore original position
    if lf == cr {
        None // (there is none)
    } else if lf == cr + 1 {
        Some(b"\r\n")
    } else if cr == lf + 1 {
        Some(b"\n\r")
    } else {
        Some(if cr < lf { b"\r" } else { b"\n" })
    }
}

/// Split into lines ending in any CR, LF or CR+LF combination
/// (this is annoying, and could be avoided if EPS files didn't mix linefeeds!)
///
/// @perl Image::ExifTool::PostScript::SplitLine
fn split_line(data: &PStr, lines: &mut VecDeque<PStr>) {
    let mut rest = data.clone();
    while let Some(i) = rest.iter().position(|b| matches!(b, b'\r' | b'\n')) {
        // (remember, CR+LF is a DOS newline...)
        let end = if rest[i..].starts_with(b"\r\n") { i + 2 } else { i + 1 };
        if end == rest.len() {
            break;
        }
        // continue to split into separate lines
        lines.push_back(rest.slice(..end));
        rest = rest.slice(end..);
    }
    lines.push_back(rest);
}

/// The lines of a PostScript file.
pub(crate) struct Lines {
    pub raf: Raf,
    /// How lines end in this file (`$/`). Other line breaks may occur as well.
    pub newline: PStr,
    /// Lines that have been read but not used.
    pub queue: VecDeque<PStr>,
    /// `PSEnd`: end of the PostScript data if there is something else after it.
    pub end: Option<i64>,
}

impl Lines {
    pub fn new(raf: &Raf, newline: &'static [u8], end: Option<i64>) -> Lines {
        Lines { raf: raf.clone(), newline: PStr::from_static(newline), queue: VecDeque::new(), end }
    }

    /// The other character that may end a line.
    fn other_newline(&self) -> u8 {
        if self.newline == "\r" { b'\n' } else { b'\r' }
    }

    /// Check to be sure we haven't read past end of PS data in DOS-style file. Otherwise
    /// shorten the data that was read, and go to the end of the file.
    ///
    /// @perl Image::ExifTool::PostScript::CheckPSEnd
    pub fn check_end(&self, data: PStr) -> PStr {
        let pos = self.raf.tell();
        let Some(end) = self.end.filter(|e| *e != 0 && pos >= *e) else { return data };
        self.raf.seek(0, 2); // seek to end of file so we can't read any more
        if pos > end { data.substr(0, data.len() as i64 - pos + end) } else { data }
    }

    /// Read the next line, and split it if it contains other newline sequences. False at the
    /// end of the file.
    ///
    /// @perl Image::ExifTool::PostScript::GetNextLine
    // (a workaround for memory problems of Perl for Windows isn't needed)
    pub fn read_more(&mut self) -> bool {
        let Some(data) = self.raf.read_line_sep(&self.newline) else { return false };
        let data = self.check_end(data);
        if data.contains(&self.other_newline()) {
            split_line(&data, &mut self.queue);
        } else {
            self.queue.push_back(data);
        }
        true
    }

    /// The next line, with its line break.
    pub fn next_line(&mut self) -> Option<PStr> {
        if self.queue.is_empty() {
            self.read_more();
        }
        self.queue.pop_front()
    }

    /// The next line for reading. Other line breaks than the usual one are removed.
    fn next_split(&mut self) -> Option<PStr> {
        if let Some(line) = self.queue.pop_front() {
            return Some(line);
        }
        let data = self.raf.read_line_sep(&self.newline)?;
        // check for alternate newlines as efficiently as possible
        let other = self.other_newline();
        if !data.contains(&other) {
            return Some(data);
        }
        // split into separate lines
        let mut parts = data.split(|b| *b == other);
        let first = parts.next().unwrap_or(&[]);
        self.queue.extend(parts.map(PStr::from));
        if self.queue.len() == 1 && self.queue[0] == self.newline {
            // handle case of DOS newline data inside file using Unix newlines
            self.queue.clear();
            return Some([first, &self.newline].concat().into());
        }
        Some(data.slice(..first.len()))
    }
}

/// Remove trailing CR, LF or CR/LF.
fn remove_newline(line: &PStr) -> PStr {
    let end = |s: &[u8], c| s.iter().rposition(|b| *b != c).map_or(0, |i| i + 1);
    let n = end(line, b'\n');
    line.slice(..end(&line[..n], b'\r'))
}

/// Decode comment from PostScript file. This handles multi-line comments and escape
/// sequences. The result is a list if there are several strings in brackets. Extra lines
/// that are read from the file are added to `data`.
///
/// @perl Image::ExifTool::PostScript::DecodeComment
pub(crate) fn decode_comment(val: &PStr, lines: &mut Lines, mut data: Option<&mut Vec<u8>>) -> Sv {
    let mut val = remove_newline(val);
    // check for continuation comments
    while !lines.queue.is_empty() || lines.read_more() {
        // is the next line a continuation?
        if !lines.queue.front().is_some_and(|l| l.starts_with(b"%%+")) {
            break;
        }
        let line = lines.queue.pop_front().unwrap_or_default();
        if let Some(d) = &mut data {
            d.extend_from_slice(&line);
        }
        // add to value (without leading "%%+")
        val = [&val[..], &remove_newline(&line)[3..]].concat().into();
    }
    // handle bracketed string values: remove brackets if necessary
    let Some(m) = rx!(r"^\((.*)\)$").captures(&val) else { return Sv::Str(val) };
    let inner = [&m[1], &val[m.end()..]].concat().into();
    let mut vals: Vec<Sv> = split_strings(inner).iter().map(|v| Sv::Str(unescape(v, false))).collect();
    if vals.len() > 1 { Sv::list(vals) } else { vals.remove(0) }
}

/// Split the contents of brackets into an array of strings if necessary: "a) (b) (c".
fn split_strings(text: PStr) -> Vec<PStr> {
    let mut vals = Vec::new();
    let mut val = text;
    let mut nesting = 1;
    let mut pos = 0;
    while let Some(i) = val[pos..].iter().position(|b| matches!(b, b'(' | b')')) {
        let at = pos + i;
        pos = at + 1;
        // (ExifTool doesn't look at the first character, but at the last one if the bracket
        // is at the start)
        let mut before = at as i64 - 1;
        while before != 0 && val.substr(before, 1) == "\\" {
            before -= 1;
        }
        if (at as i64 - 1 - before) % 2 != 0 {
            continue; // escaped if odd number
        }
        if val[at] == b'(' {
            nesting += 1;
            continue;
        }
        nesting -= 1;
        if nesting == 0 {
            vals.push(val.slice(..at));
            val = val.slice(pos..);
            pos = 0;
            // remove the next bracket and white space before it
            if let Some(i) = val.iter().position(|b| *b == b'(') {
                let space = val[..i].iter().rev().take_while(|b| b.is_ascii_whitespace() || **b == 0x0b).count();
                val = [&val[..i - space], &val[i + 1..]].concat().into();
                nesting += 1;
            }
        }
    }
    vals.push(val);
    vals
}

/// Unescape PostScript string. If `continued` is set, line breaks after a backslash are
/// removed.
///
/// @perl Image::ExifTool::PostScript::UnescapePostScript
pub(crate) fn unescape(s: &PStr, continued: bool) -> PStr {
    if !s.contains(&b'\\') {
        return s.clone();
    }
    // decode escape sequences in literal strings
    let mut out = Vec::with_capacity(s.len());
    let mut rest = &s[..];
    while let [c, tail @ ..] = rest {
        rest = tail;
        if *c != b'\\' || rest.is_empty() {
            out.push(*c);
            continue;
        }
        let n = match rest[0] {
            b'0'..=b'7' => {
                // convert octal escape code (up to 3 digits)
                let n = rest.iter().take(3).take_while(|b| matches!(b, b'0'..=b'7')).count();
                out.push(rest[..n].iter().fold(0u32, |v, b| v * 8 + u32::from(b - b'0')) as u8);
                n
            }
            // the string is continued if the line ends with '\'
            b'\r' if continued && rest.get(1) == Some(&b'\n') => 2,
            b'\r' | b'\n' if continued => 1,
            c => {
                // convert escaped characters
                out.push(match c {
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'b' => 8,
                    b'f' => 12,
                    c => c,
                });
                1
            }
        };
        rest = &rest[n..];
    }
    out.into()
}

/// Data of a kind that ExifTool knows, between two comments.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    Xmp,
    Photoshop,
    IccProfile,
    Document,
}

impl Block {
    /// Name of the directory.
    pub fn name(self) -> &'static str {
        match self {
            Block::Xmp => "XMP",
            Block::Photoshop => "Photoshop",
            Block::IccProfile => "ICC_Profile",
            Block::Document => "Document",
        }
    }
}

/// What follows after a line was processed.
enum Step {
    /// Go on with the next line.
    Next,
    /// A block of data is complete.
    Process,
    /// Don't read the rest of the file.
    Stop,
}

/// Dictionary at the start of a font file.
struct FontInfo {
    table: Table,
    /// PostScript font files may contain an unformatted comments which may
    /// contain useful information, so accumulate these for the Comment tag.
    comment: Option<Vec<u8>>,
}

/// State of [`process_ps`] while it goes through a file.
struct Parser {
    table: Table,
    lines: Lines,
    depth: u32,
    /// Extract information from embedded documents.
    embedded: bool,
    font: Option<FontInfo>,
    /// Block that is being read, and its data.
    mode: Option<Block>,
    buff: Vec<u8>,
    /// Comments at the start and end of this block. There is no end token for XMP outside of
    /// a known block.
    begin_token: PStr,
    end_token: Option<PStr>,
    /// Comment at the end of the embedded document.
    end_doc: Option<PStr>,
    /// Number of the embedded document ("1-2").
    doc_num: String,
    /// Number of the last document at the next level.
    sub_doc_num: i64,
}

/// `ProcessPS`: extract information from EPS, PS or AI file.
///
/// @perl Image::ExifTool::PostScript::ProcessPS
/// @perl Image::ExifTool::PostScript::ProcessEPS
pub fn process_ps(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    process(et, dir, table, 0)
}

fn process(et: &mut ExifTool, dir: &DirInfo, tags: Table, depth: u32) -> i64 {
    // allow read from data
    let raf = dir.raf.clone().unwrap_or_else(|| {
        et.verbose_dir("PostScript", None, None);
        Raf::from_data(dir.data())
    });
    let (mut dos, mut end, mut font) = (None, None, None);
    // determine if this is a postscript file
    // (accept either ASCII or DOS binary postscript file format)
    let start = raf.read(4);
    match &start[..] {
        // I've seen PS files start with "%!Adobe-PS"...
        b"%!Ad" if raf.read(6) == "obe-PS" => {}
        b"\xc5\xd0\xd3\xc6" => {
            // process DOS binary file header
            // - save DOS header then seek ahead and check PS header
            let Some(header) = raf.read_exact(26) else { return 0 };
            set_byte_order("II");
            let ps_start = get32u(&header, 0);
            if !raf.seek(ps_start, 0) || raf.read(4) != "%!PS" {
                return ps_err(et, "invalid header");
            }
            end = Some(ps_start + get32u(&header, 4)); // set end of PostScript data
            dos = Some(header);
        }
        b"%!PS" | b"%!Fo" => {
            // check for PostScript font file (PFA or PFB)
            let start = [&start[..], &raf.read(12)].concat();
            if ["%!PS-AdobeFont-", "%!PS-Bitstream ", "%!FontType1-"].iter().any(|s| start.starts_with(s.as_bytes())) {
                et.set_file_type_to(Some("PFA"), None, None); // PostScript ASCII font file
                let comment = Some(b"1".to_vec());
                font = get_tag_table("Image::ExifTool::Font::PSInfo").map(|table| FontInfo { table, comment });
            }
            raf.seek(-(start.len() as i64), 1);
        }
        _ => return 0,
    }
    // set the newline type based on the first newline found in the file
    let Some(newline) = get_input_record_separator(&raf) else {
        return ps_err(et, "invalid PS data");
    };
    // set file type (PostScript or EPS)
    let first = raf.read_line_sep(newline).unwrap_or_default();
    let file_type = if pstr::index(&first, b"EPSF", 0).is_some() {
        "EPS"
    } else {
        // read next line to see if this is an Illustrator file
        let pos = raf.tell();
        let line = raf.read_line_sep(newline).unwrap_or_default();
        raf.seek(pos, 0);
        if line.starts_with(b"%%Creator: Adobe Illustrator") { "AI" } else { "PS" }
    };
    et.set_file_type_to(Some(file_type), None, None);
    if et.option("FastScan").to_num() == 3.0 {
        return 1;
    }
    let tags = if tags.is_none() { table("PostScript::Main") } else { tags };
    if let Some(header) = dos {
        extract_tiff(et, tags, &raf, &header);
    }
    // end on any LF (even if DOS CR+LF)
    let newline: &[u8] = if newline == b"\r" { b"\r" } else { b"\n" };
    let mut parser = Parser {
        table: tags,
        lines: Lines::new(&raf, newline, end),
        depth,
        embedded: et.option("ExtractEmbedded").truthy(),
        font,
        mode: None,
        buff: Vec::new(),
        begin_token: PStr::EMPTY,
        end_token: None,
        end_doc: None,
        doc_num: String::new(),
        sub_doc_num: 0,
    };
    parser.parse(et);
    1
}

/// Extract TIFF information from DOS header.
fn extract_tiff(et: &mut ExifTool, tags: Table, raf: &Raf, header: &PStr) {
    let base = get32u(header, 16);
    if base == 0 {
        return;
    }
    let pos = raf.tell();
    // extract the TIFF preview
    let val = et.extract_binary(base, get32u(header, 20), Some("TIFFPreview"));
    let is_valid = |v: &PStr| [&b"MM\0\x2a"[..], b"II\x2a\0", b"Binary"].iter().any(|s| v.starts_with(s));
    match val.filter(is_valid) {
        Some(v) => {
            et.handle_tag(tags, "TIFFPreview", v);
        }
        None => {
            et.warn("Bad TIFF preview image");
        }
    }
    // extract information from TIFF in DOS header
    // (set Parent to '' to avoid setting FileType tag again)
    let mut dir = DirInfo { parent: Some(PStr::EMPTY), base: Some(base), ..DirInfo::from_raf(raf) };
    if et.process_tiff(&mut dir, None) == 0 {
        et.warn("Bad embedded TIFF");
    }
    // position file pointer to extract PS information
    raf.seek(pos, 0);
}

impl Parser {
    /// Parse the postscript.
    fn parse(&mut self, et: &mut ExifTool) {
        while let Some(line) = self.lines.next_split() {
            let step = match self.mode {
                Some(mode) => self.block_line(mode, &line),
                None => self.line(et, &line),
            };
            match step {
                Step::Next => {}
                Step::Process => self.process_block(et),
                Step::Stop => break,
            }
        }
        if self.end_doc.is_some() {
            self.mode.get_or_insert(Block::Document);
        }
        if let Some(mode) = self.mode {
            ps_err(et, &format!("unterminated {} data", mode.name()));
        }
    }

    /// Process a line in a block of data.
    fn block_line(&mut self, mode: Block, line: &PStr) -> Step {
        let Some(end_token) = &self.end_token else {
            self.buff.extend_from_slice(line);
            return if is_xmp_end(line) { Step::Process } else { Step::Next };
        };
        let at_end = starts_with_token(line, end_token);
        match mode {
            Block::Document if at_end => {
                self.leave_document(); // decrement document nesting level
                // done with Document mode if we are back at the top level
                if self.doc_num.is_empty() {
                    self.mode = None;
                }
                return Step::Next;
            }
            Block::Document => {
                // ignore embedded documents, but keep track of nesting level
                if line.starts_with(&self.begin_token) {
                    self.doc_num += "-1";
                }
            }
            _ if at_end => return Step::Process,
            Block::Xmp => self.buff.extend_from_slice(line),
            // data is ASCII-hex encoded
            _ => self.buff.extend_from_slice(&decode_hex(line)),
        }
        Step::Next
    }

    /// Process a line outside of any block.
    fn line(&mut self, et: &mut ExifTool, line: &PStr) -> Step {
        if self.end_doc.as_ref().is_some_and(|t| starts_with_token(line, t)) {
            self.sub_doc_num = self.leave_document(); // remember our last sub-document number
            et.doc_num = Sv::from(&self.doc_num[..]);
            if self.doc_num.is_empty() {
                self.end_doc = None; // done with document if top level
            }
            return Step::Next;
        }
        if line.starts_with(b"%") {
            let begin = rx!(r"^(%{1,2})(Begin)(_xml_packet|Photoshop|ICCProfile|Document|Binary)"; "i");
            if let Some(m) = begin.captures(line) {
                return self.begin_block(et, line, &m[1], &m[2], &m[3]);
            }
        } else if rx!(r"^<\?xpacket begin=.{7,13}W5M0MpCehiHzreSzNTczkc9d").is_match(line) {
            // pick up any stray XMP data
            self.mode = Some(Block::Xmp);
            self.buff = line.to_vec();
            self.end_token = None; // no end token (just look for xpacket end)
            // XMP could be contained in a single line (if newlines are different)
            return if is_xmp_end(line) { Step::Process } else { Step::Next };
        }
        if let Some(m) = rx!(r"^%%?(\w+): ?(.*)"; "s").captures(line) {
            let tag = m.pstr(1);
            if self.table.is_true(&TagId::from(&tag)) {
                // only allow 'ImageData' and AI tags to have single leading '%'
                if rx!(r"^%(%|AI\d+_)").is_match(line) || tag == "ImageData" {
                    // decode comment string (reading continuation lines if necessary)
                    let val = decode_comment(&m.pstr(2), &mut self.lines, None);
                    et.handle_tag(self.table, &tag, val);
                }
                return Step::Next;
            }
        }
        if self.embedded && line.starts_with(AI_DATA) {
            self.process_ai_data(et, line);
            return Step::Stop;
        }
        if let Some(mut font) = self.font.take() {
            if font.process_line(et, line) {
                self.font = Some(font);
            }
        }
        Step::Next
    }

    /// Decrement the nesting level of documents. Returns the number at the last level.
    fn leave_document(&mut self) -> i64 {
        let digits = self.doc_num.bytes().rev().take_while(u8::is_ascii_digit).count();
        let num = self.doc_num.split_off(self.doc_num.len() - digits);
        if digits > 0 && self.doc_num.ends_with('-') {
            self.doc_num.pop();
        }
        Sv::from(num).to_int()
    }

    /// Process the beginning of a data block. The parameters are the parts of its token.
    fn begin_block(&mut self, et: &mut ExifTool, line: &PStr, percent: &[u8], begin: &[u8], name: &[u8]) -> Step {
        let mode = match &name.to_ascii_lowercase()[..] {
            b"_xml_packet" => Block::Xmp,
            b"photoshop" => Block::Photoshop,
            b"iccprofile" => Block::IccProfile,
            b"document" => Block::Document,
            _ => {
                let size = rx!(r"^%{1,2}BeginBinary:\s*(\d+)"; "i").captures(line).map(|m| m.int(1));
                return match size.filter(|_| self.lines.queue.is_empty()) {
                    // skip binary data
                    Some(n) if !self.lines.raf.seek(n, 1) => Step::Stop,
                    _ => Step::Next,
                };
            }
        };
        self.mode = Some(mode);
        self.buff.clear();
        self.begin_token = [percent, begin, name].concat().into();
        let end = if begin == b"begin" { b"end" } else { b"End" };
        self.end_token = Some([percent, end, name].concat().into());
        if mode != Block::Document {
            return Step::Next;
        }
        // this is either the 1st sub-document or Nth document
        if self.doc_num.is_empty() {
            // this is the Nth document
            self.doc_num = (et.doc_count + 1).to_string();
        } else {
            // increase nesting level
            self.doc_num += &format!("-{}", self.sub_doc_num + 1);
        }
        self.sub_doc_num = 0; // new level, so reset
        if !self.embedded {
            return Step::Next; // skip over this document
        }
        // set document number for family 4-7 group names
        et.doc_num = Sv::from(&self.doc_num[..]);
        et.list_tags.clear(); // don't build lists across different documents
        et.processed.clear(); // re-initialize processed directory lookup too
        self.end_doc = self.end_token.take(); // parse to EndDocument token
        // reset mode to allow parsing into sub-directories
        self.mode = None;
        // save document name if available
        if let Some(m) = rx!(r"^%{1,2}BeginDocument:\s+([^\n\r]+)"; "i").captures(line) {
            // remove brackets if necessary
            let name = m.pstr(1);
            let inner = name.strip_prefix(b"(").and_then(|n| n.strip_suffix(b")")).map(PStr::from);
            et.handle_tag(self.table, "EmbeddedFileName", inner.unwrap_or(name));
        }
        Step::Next
    }

    /// Extract information from buffered data.
    fn process_block(&mut self, et: &mut ExifTool) {
        let Some(mode) = self.mode.take() else { return };
        let name = mode.name();
        let mut dir = DirInfo { parent: Some("PostScript".into()), ..DirInfo::from_data(std::mem::take(&mut self.buff)) };
        if et.process_directory(&mut dir, table(&format!("{name}::Main"))) == 0 {
            et.warn(format!("Error processing {name} information in PostScript file"));
        }
    }

    /// Extract information from the compressed data of Illustrator files. The rest of the file
    /// is compressed.
    fn process_ai_data(&mut self, et: &mut ExifTool, line: &PStr) {
        // seek back to find the start of the compressed data in the file
        let queue = &self.lines.queue;
        let len = line.len() + queue.len() + queue.iter().map(|l| l.len()).sum::<usize>();
        let raf = &self.lines.raf;
        if !raf.seek((raf.tell() - len as i64 - 64).max(0), 0) {
            return;
        }
        let mut data = raf.read(2048);
        let Some(at) = pstr::index(&data, AI_DATA, 0) else { return };
        let line_start = data[..at].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        data = [&data[..line_start], &data[at + AI_DATA.len()..]].concat().into();
        // generate a PS-like file in memory from the compressed data
        let verbose = et.verbose() > 1;
        if verbose {
            et.verbose_dir("AI12_CompressedData (first 4kB)", None, None);
            et.verbose_dump(&data, DumpOpts::default());
        }
        // remove header if it exists (Windows AI files only)
        if let Some(end) = rx!(r"^.{0,256}EndData[\x0d\x0a]+"; "s").captures(&data).map(|m| m.end()) {
            data = data.slice(end..);
        }
        let Some(val) = inflate_ai_data(raf, data, &self.lines.newline) else {
            et.warn("Error inflating AI compressed data");
            return;
        };
        if verbose {
            et.verbose_dir("Uncompressed AI12 Data", None, None);
            et.verbose_dump(&val, DumpOpts::default());
        }
        // extract information from embedded images in the uncompressed data
        if self.depth < MAX_DEPTH {
            process(et, &DirInfo::from_data(val), Table::none(), self.depth + 1);
        }
    }
}

/// Start of the line with the compressed data of Illustrator files.
const AI_DATA: &[u8] = b"%AI12_CompressedData";

/// Decompress the data of an Illustrator file, which starts with the given data. `None` if
/// it is damaged.
fn inflate_ai_data(raf: &Raf, start: PStr, newline: &[u8]) -> Option<Vec<u8>> {
    let mut inflate = Inflate::new(Wrap::Zlib);
    let mut data = start;
    let mut val: Option<Vec<u8>> = None;
    loop {
        let (part, status) = inflate.inflate(&data);
        match (status, &mut val) {
            (Status::DataError, _) => return None,
            (_, Some(v)) => v.extend_from_slice(&part),
            (Status::Ok, None) if !part.starts_with(b"%!PS") => {
                // add postscript header (for file recognition) if it doesn't exist
                val = Some([b"%!PS-Adobe-3.0", newline, &part].concat());
            }
            _ => val = Some(part),
        }
        if status == Status::StreamEnd {
            return val;
        }
        data = raf.read(65536);
        if data.is_empty() {
            return val;
        }
    }
}

impl FontInfo {
    /// Extract information from a line of a font file. False if there is nothing else to
    /// extract.
    fn process_line(&mut self, et: &mut ExifTool, line: &PStr) -> bool {
        if let Some(comment) = &mut self.comment {
            // extract initial comments from PostScript Font files
            if let Some(m) = rx!(r"^%\s+(.*?)[\x0d\x0a]").captures(line) {
                if !matches!(&comment[..], b"" | b"0") {
                    comment.push(b'\n');
                }
                comment.extend_from_slice(&m[1]);
                return true;
            }
            if !line.starts_with(b"%") {
                // stop extracting comments at the first non-comment line
                if !comment.is_empty() {
                    et.found_tag("Comment", std::mem::take(comment));
                }
                self.comment = None;
            }
        }
        if let Some(m) = rx!(r"^\s*/(\w+)\s*(.*)").captures(line) {
            let tag = m.pstr(1);
            if self.table.is_true(&TagId::from(&tag)) {
                let mut val = m.pstr(2);
                if let Some(s) = rx!(r"^\((.*)\)").captures(&val) {
                    val = unescape(&s.pstr(1), true);
                } else if let Some(s) = rx!(r"/?(\S+)").captures(&val) {
                    val = s.pstr(1);
                }
                et.handle_tag(self.table, &tag, val);
                return true;
            }
        }
        // only extract tags from initial FontInfo dict
        !line.starts_with(b"currentdict end")
    }
}

fn is_xmp_end(line: &[u8]) -> bool {
    rx!(r"<\?xpacket end=.(w|r).\?>(\n|\r|$)").is_match(line)
}

/// Does a line start with a token, ignoring case?
fn starts_with_token(line: &[u8], token: &[u8]) -> bool {
    line.get(..token.len()).is_some_and(|s| s.eq_ignore_ascii_case(token))
}

/// Translate from hex, ignoring everything but hex characters.
pub(crate) fn decode_hex(line: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = line.iter().filter_map(|b| (*b as char).to_digit(16)).map(|d| d as u8).collect();
    // (the last digit is 0 if it is missing)
    digits.chunks(2).map(|c| c[0] << 4 | c.get(1).copied().unwrap_or(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(v: &Sv) -> String {
        match v.as_list() {
            Some(l) => format!("[{}]", l.iter().map(text).collect::<Vec<_>>().join("|")),
            None => v.to_text(),
        }
    }

    fn lines(file: &'static str) -> Lines {
        Lines::new(&Raf::from_data(PStr::from_static(file.as_bytes())), b"\n", None)
    }

    /// Comments, followed by the rest of the file, with values from ExifTool.
    #[test]
    fn comments() {
        let cases: &[(&'static str, &'static str, &str)] = &[
            ("(abc)\n", "", "abc"),
            ("(a\\(b) (c) (d (e) f)\r\n", "", "[a(b|c|d (e) f]"),
            ("abc\n\r", "", "abc\n"),
            ("(ab\n", "%%+cd) (ef\n%%+gh)\nnext\n", "[abcd|efgh]"),
            ("(x\\\\) (y)\n", "", "[x\\|y]"),
            ("(x\\101\\7z\\n\\q)\n", "", "xA\x07z\nq"),
            ("(a) b  (c)\n", "", "[a| bc]"),
            ("(a) tail\n", "", "(a) tail"),
            ("12 34\r\r\n\n", "", "12 34"),
            ("((a) (b))\n", "", "(a) (b)"),
            ("(\\)\n", "", "\\"),
            ("()\n", "", ""),
            ("(a) (b\\\n", "", "(a) (b\\"),
            ("())\\)\n", "", "[)|\\]"),
            ("(a\n", "%%+b\r%%+c\r%%+d)\nzz", "abcd"),
            ("(abc)\n\r", "", "abc\n"),
            ("(a) (\n", "%%+)\n", "[a|]"),
            ("(a))\n", "", "[a|]"),
            ("(\\)\\)\n", "", "[\\|\\]"),
        ];
        for (val, file, expected) in cases {
            let val = PStr::from_static(val.as_bytes());
            assert_eq!(text(&decode_comment(&val, &mut lines(file), None)), *expected, "{val:?}");
        }
        // lines that belong to the comment, and the one that doesn't
        let (mut rest, mut data) = (lines("%%+cd)\r\n%%+e\nnext\n"), Vec::new());
        decode_comment(&"(ab\n".into(), &mut rest, Some(&mut data));
        assert_eq!(data, b"%%+cd)\r\n%%+e\n");
        assert_eq!(rest.next_line().unwrap(), "next\n");
        assert!(rest.next_line().is_none());
    }

    #[test]
    fn unescaped_strings() {
        let cases = [
            ("a\\\r\nb", "ab"),
            ("a\\\nb", "ab"),
            ("a\\\rb", "ab"),
            ("\\1234", "S4"),
            ("\\400", "\0"),
            ("\\b\\f\\t\\)\\", "\x08\x0c\x09)\\"),
            ("\\\\n", "\\n"),
        ];
        for (s, expected) in cases {
            assert_eq!(unescape(&s.into(), true), expected, "{s:?}");
        }
    }

    #[test]
    fn line_breaks() {
        let separator = |s: &str| get_input_record_separator(&Raf::from_data(PStr::from(s)));
        assert_eq!(separator("abc\ndef\r"), Some(&b"\n"[..]));
        assert_eq!(separator("abc\rdef\n"), Some(&b"\r"[..]));
        assert_eq!(separator("abc\r\ndef"), Some(&b"\r\n"[..]));
        assert_eq!(separator("abc\n\rdef"), Some(&b"\n\r"[..]));
        assert_eq!(separator("abc"), None);
        assert_eq!(separator(""), None);
        assert_eq!(separator(&("a".repeat(255) + "\r\n")), Some(&b"\r"[..]));
        assert_eq!(separator(&("a".repeat(256) + "\n")), None);

        let split = |s: &str| {
            let mut lines = VecDeque::new();
            split_line(&s.into(), &mut lines);
            lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("|")
        };
        assert_eq!(split("a\rb\nc\r\nd"), "a\r|b\n|c\r\n|d");
        assert_eq!(split("a\r\r\nb\n"), "a\r|\r\n|b\n");
        assert_eq!(split("a\n\rb"), "a\n|\r|b");
        assert_eq!(split("\r"), "\r");
        assert_eq!(split("abc"), "abc");
        assert_eq!(split("a\r\nb\r"), "a\r\n|b\r");
    }

    /// The PostScript data ends before the end of the file.
    #[test]
    fn end_of_postscript() {
        let raf = Raf::from_data(PStr::from("line 1\nline 2\nbinary\n"));
        let mut lines = Lines::new(&raf, b"\n", Some(12));
        assert_eq!(lines.next_line().unwrap(), "line 1\n");
        assert_eq!(lines.next_line().unwrap(), "line ");
        assert!(lines.next_line().is_none());
    }

    #[test]
    fn image_sizes() {
        let mut et = ExifTool::new();
        let mut size = |vals: [&str; 2]| {
            let vals = Sv::list(vals.map(Sv::from).to_vec());
            let [w, h] = [0, 1].map(|i| image_size(&mut et, &[vals.clone(), Sv::from(i)]));
            format!("{} {}", w.to_text(), h.to_text())
        };
        assert_eq!(size(["10 20 1 3", ""]), "10 20");
        assert_eq!(size(["", "10 20 110 220"]), "100 200");
        assert_eq!(size(["x", "1 2 3"]), " ");
        assert_eq!(size(["", "5 6 7 9"]), "2 3");
        assert_eq!(size(["010 020", ""]), "010 020");
    }

    #[test]
    fn hexadecimal_data() {
        assert_eq!(decode_hex(b"% 48 65,6C\n"), b"Hel");
        assert_eq!(decode_hex(b"% 485"), b"HP");
    }
}
