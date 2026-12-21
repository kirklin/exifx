// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PDF.pm`: reading PDF files.
//!
//! [`Pdf`] holds the state of the file that is being read. `write::pdf` uses it to update the
//! file: if the `PDF_CAPTURE` member of the ExifTool object is set, the dictionaries that it
//! needs are kept, and [`take_captured`] returns them after the file has been read.

mod crypt;
mod dict;
mod filter;
pub mod object;
pub mod xref;

use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::regex::{split_words, split_words_limit};
use crate::perl::{num, pstr, PStr, Sv};
use crate::rx;
pub use crypt::{Encryption, KeyExt};
pub use object::{DictRef, Obj};
use object::{is_space, parse_object, Number};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use xref::{Location, Xref, XrefEntry};

crate::subs! { "Image::ExifTool::PDF" =>
    Process ProcessPDF = process_pdf;
    Val ConvertPDFDate = |_, args| args.first().map_or(Sv::Undef, |d| convert_pdf_date(&d.to_pstr()).into());
}

// @perl Image::ExifTool::PDF::AUTOLOAD (not needed)

/// Limit for object streams in object streams, which aren't allowed at all.
const MAX_STREAM_DEPTH: usize = 20;

/// Why a file can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// There was a warning already.
    Reported,
    Seek,
    Read,
    XrefTable,
    XrefOffset,
    XrefRead,
    MainDict,
    XrefStream,
}

impl Failure {
    fn message(self) -> Option<&'static str> {
        Some(match self {
            Failure::Reported => return None,
            Failure::Seek => "Error seeking in file",
            Failure::Read => "Error reading file",
            Failure::XrefTable => "Invalid xref table",
            Failure::XrefOffset => "Invalid xref offset",
            Failure::XrefRead => "Error reading xref table",
            Failure::MainDict => "Error reading main dictionary",
            Failure::XrefStream => "Invalid xref stream in main dictionary",
        })
    }
}

/// Everything the writer needs to know about a file (`$$et{PDF_CAPTURE}`).
#[derive(Default)]
pub struct Capture {
    /// Trailer dictionary of the newest version, and of the one before
    pub main: Option<DictRef>,
    pub prev: Option<DictRef>,
    pub info: Option<DictRef>,
    pub root: Option<DictRef>,
    /// `startxref`: position of the last cross-reference table, as written in the file
    pub start_xref: PStr,
    /// `mainFree`: free objects in this table by object number
    pub free: BTreeMap<i64, XrefEntry>,
    pub error: Option<PStr>,
}

impl Capture {
    /// The place for a dictionary, by its name in the `CAPTURE` list of a table.
    fn slot(&mut self, name: &[u8]) -> Option<&mut Option<DictRef>> {
        Some(match name {
            b"Main" => &mut self.main,
            b"Prev" => &mut self.prev,
            b"Info" => &mut self.info,
            b"Root" => &mut self.root,
            _ => return None,
        })
    }
}

/// A PDF file that is being read.
pub struct Pdf {
    raf: Raf,
    /// `PDFBase`: position of the header, which is added to all other positions.
    pub base: i64,
    /// `$/`: how lines end in this file
    pub newline: PStr,
    /// `$pdfVer`: version of PDF from the header of the file
    pub version: f64,
    pub xref: Xref,
    pub crypt: Encryption,
    /// `$lastFetched`: reference of the last object that was read, which is used to decrypt
    /// it. `None` if the object was already decrypted, eg. an object from a stream.
    pub last_fetched: Option<PStr>,
    /// Was there an entry for this object in the cross-reference tables (`defined $lastOffset`)?
    last_located: bool,
    /// `%streamObjs`: object streams by reference. `None` if they can't be used.
    object_streams: FxHashMap<PStr, Option<DictRef>>,
    /// `%fetched`: dictionaries which have been processed (to avoid cyclical recursion)
    fetched: FxHashSet<PStr>,
    /// Set if the file is to be changed
    pub capture: Option<Capture>,
}

impl Pdf {
    fn new(raf: Raf, capture: bool) -> Pdf {
        Pdf {
            raf,
            base: 0,
            newline: PStr::from_static(b"\n"),
            version: 0.0,
            xref: Xref::default(),
            crypt: Encryption::default(),
            last_fetched: None,
            last_located: false,
            object_streams: FxHashMap::default(),
            fetched: FxHashSet::default(),
            capture: capture.then(Capture::default),
        }
    }

    fn read_line(&self) -> Option<PStr> {
        self.raf.read_line_sep(&self.newline)
    }

    /// Check that the correct object is located at the specified file offset. Returns the
    /// first non-blank line at the start of the object.
    ///
    /// @perl Image::ExifTool::PDF::CheckObject
    fn check_object(&self, et: &mut ExifTool, tag: &PStr, reference: &PStr, offset: i64) -> Option<PStr> {
        if !self.raf.seek(offset.saturating_add(self.base), 0) {
            et.warn([b"Bad ", &tag[..], b" offset"].concat());
            return None;
        }
        let next_line = |et: &mut ExifTool| {
            let line = self.read_line();
            if line.is_none() {
                et.warn([b"Error reading ", &tag[..], b" data"].concat());
            }
            line
        };
        // verify that we are reading the expected object
        let object = [reference.strip_suffix(b"R").unwrap_or(reference), b"obj"].concat();
        let mut data = loop {
            let mut data = next_line(et)?;
            if data.starts_with(&object) {
                break data.slice(object.len()..);
            }
            if is_blank(&data) {
                continue; // keep reading if this was a blank line
            }
            // handle cases where other whitespace characters are used in the object ID string
            while is_partial_id(&data) {
                let Some(more) = self.read_line() else { break };
                data = [&data[..], &more].concat().into();
            }
            let Some((start, end)) = find_object_id(&data, &object) else {
                let msg = [b" object (", &object[..], b") not found at offset "].concat();
                et.warn([&tag.ucfirst()[..], &msg, offset.to_string().as_bytes()].concat());
                return None;
            };
            break [&data[..start], &data[end..]].concat().into();
        };
        // read the first line of data from the object (ignoring blank lines and comments)
        while matches!(data.iter().find(|b| !is_space(**b)), None | Some(b'%')) {
            data = next_line(et)?;
        }
        Some(data)
    }

    /// Fetch indirect object from file (from inside a stream if required). `tag` is only
    /// used for messages.
    ///
    /// @perl Image::ExifTool::PDF::FetchObject
    pub fn fetch_object(&mut self, et: &mut ExifTool, reference: &PStr, tag: impl Into<PStr>) -> Obj {
        self.fetch_nested(et, reference, &tag.into(), 0)
    }

    fn fetch_nested(&mut self, et: &mut ExifTool, reference: &PStr, tag: &PStr, depth: usize) -> Obj {
        self.last_fetched = Some(reference.clone()); // save this for decoding if necessary
        let location = self.xref.locate_any(reference);
        self.last_located = location.is_some();
        match location {
            None => {
                et.warn([b"Bad ", &tag[..], b" reference"].concat());
                Obj::Undef
            }
            Some(Location::File(0)) => Obj::Undef,
            Some(Location::File(offset)) => {
                // load the start of the object
                match self.check_object(et, tag, reference, offset) {
                    Some(mut data) => self.extract_object(et, &mut data),
                    None => Obj::Undef,
                }
            }
            Some(Location::Stream(index, stream)) => {
                let Some(dict) = self.object_stream(et, &stream, tag, depth) else { return Obj::Undef };
                // use the original object number
                let num = split_words(reference).first().cloned().map_or(Sv::Undef, Sv::from);
                let Some(data) = stream_object(&dict, index, &num) else {
                    et.warn([b"Bad index for stream object ", &tag[..]].concat());
                    return Obj::Undef;
                };
                // avoid re-decrypting data in already decrypted streams
                if self.crypt.streams {
                    self.last_fetched = None;
                }
                let Some(mut data) = data else {
                    num::warn_undef("pattern match (m//)");
                    num::warn_undef("substitution (s///)");
                    return Obj::Undef;
                };
                parse_object(et, &mut data, &mut || None)
            }
        }
    }

    /// Get a stream that contains objects.
    fn object_stream(&mut self, et: &mut ExifTool, reference: &PStr, tag: &PStr, depth: usize) -> Option<DictRef> {
        if let Some(found) = self.object_streams.get(reference) {
            return found.clone();
        }
        if depth > MAX_STREAM_DEPTH {
            return None;
        }
        // don't try to load the same object stream twice
        self.object_streams.insert(reference.clone(), None);
        let obj = self.fetch_nested(et, reference, tag, depth + 1);
        // make sure it contains everything we need
        let dict = obj.as_dict()?;
        if !(dict.flag("First") && dict.flag("N") && self.decode_stream(et, dict)) {
            return None;
        }
        // read the list of object number/offset pairs from the stream header
        let data = dict.borrow().stream.clone()?;
        let count = dict.num("N", "multiplication (*)") * 2.0;
        let mut words = split_words_limit(&data, count as i64, false);
        if words.len() as f64 != count {
            return None;
        }
        // trim excess from last number
        if let Some(last) = words.last_mut() {
            let digits = last.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0 {
                *last = last.slice(..digits);
            }
        }
        dict.borrow_mut().table = words.into_iter().map(Number::new).collect();
        // remove everything before first object in stream
        let first = dict.num("First", "substr") as i64;
        dict.borrow_mut().stream = data.try_substr(first, None);
        // save the object stream so we don't have to re-load it later
        self.object_streams.insert(reference.clone(), Some(dict.clone()));
        Some(dict.clone())
    }

    /// Extract an object from data that continues in the file, and the stream after a
    /// dictionary. The data that isn't used remains in `data`.
    pub fn extract_object(&mut self, et: &mut ExifTool, data: &mut PStr) -> Obj {
        let obj = parse_object(et, data, &mut || self.read_line());
        if let Obj::Dict(dict) = &obj {
            self.read_stream(et, dict, data);
        }
        obj
    }

    /// Extract the stream object after a dictionary (a part of ExtractObject).
    fn read_stream(&mut self, et: &mut ExifTool, dict: &DictRef, data: &mut PStr) {
        // dictionary must specify stream Length
        let length = match dict.get("Length") {
            Obj::Ref(r) => self.stream_length(et, &r),
            n @ Obj::Plain(_) if n.truthy() => Some(n),
            _ => None,
        };
        let Some(length) = length else { return };
        // find the stream token
        while is_blank(data) {
            let Some(line) = self.read_line() else { return };
            *data = [&data[..], &line].concat().into();
        }
        if data.split(|b| is_space(*b)).find(|w| !w.is_empty()) != Some(b"stream") {
            return;
        }
        // read an extra line because it may contain our \x0a
        if let Some(line) = self.read_line() {
            *data = [&data[..], &line].concat().into();
        }
        // remove our stream header
        if let Some(end) = rx!(r"^\s*stream(\x0a|\x0d\x0a)").captures(data).map(|m| m.end()) {
            *data = data.slice(end..);
        }
        let length = length.num("subtraction (-)") as i64;
        let more = length.saturating_sub(data.len() as i64);
        if more > 0 {
            let start = std::mem::take(data);
            match self.raf.read_exact(more) {
                Some(rest) => dict.set_stream([&start[..], &rest].concat()),
                None => {
                    et.warn("Error reading stream data");
                }
            }
        } else {
            dict.set_stream(data.substr(0, length));
            *data = pstr::substr_from(data, length).into();
        }
    }

    /// Read the length of a stream from another object.
    fn stream_length(&mut self, et: &mut ExifTool, reference: &PStr) -> Option<Obj> {
        let old_pos = self.raf.tell();
        // get the location of the object specifying the length
        // (compressed objects are not allowed)
        let offset = self.xref.locate(reference).filter(|n| *n != 0)?;
        let data = self.check_object(et, &"stream Length".into(), reference, offset)?;
        let start = data.iter().take_while(|b| is_space(**b)).count();
        let digits = data[start..].iter().take_while(|b| b.is_ascii_digit()).count();
        if digits == 0 {
            et.warn("Stream Length not found");
            return None;
        }
        self.raf.seek(old_pos, 0); // restore position to start of stream
        Some(Obj::Plain(data.slice(start..start + digits)))
    }

    /// Convert a PDF value to something readable: decode strings and names, and decrypt
    /// strings.
    ///
    /// @perl Image::ExifTool::PDF::ReadPDFValue
    pub fn read_value(&mut self, obj: &Obj) -> Obj {
        let s = match obj {
            // decode all strings in an array
            // create new list to not alter the original data when rewriting
            Obj::Array(a) => return Obj::array(a.borrow().iter().map(|v| self.read_value(v)).collect()),
            Obj::Plain(s) => s,
            _ => return obj.clone(),
        };
        match s.first() {
            Some(b'(') => Obj::Plain(self.decrypt_string(literal_string(s))),
            Some(b'<') => Obj::Plain(self.decrypt_string(hex_string(s))),
            Some(b'/') => Obj::Plain(self.name(s)),
            _ => obj.clone(),
        }
    }

    fn decrypt_string(&mut self, s: PStr) -> PStr {
        match &self.last_fetched {
            Some(obj) if self.crypt.strings => self.crypt.crypt(s, KeyExt::Object(obj), false),
            _ => s,
        }
    }

    /// Remove the slash from a name, and convert escape codes (PDF 1.2 or later).
    fn name(&self, s: &PStr) -> PStr {
        let s = s.slice(1..);
        if self.version >= 1.2 { unescape_name(&s) } else { s }
    }
}

fn is_blank(line: &[u8]) -> bool {
    line.iter().all(|b| is_space(*b))
}

/// Is this only the object number, or the object number and the generation number?
fn is_partial_id(data: &[u8]) -> bool {
    let mut words = data.split(|b| is_space(*b)).filter(|w| !w.is_empty());
    let starts_with_digit = data.first().is_some_and(u8::is_ascii_digit);
    starts_with_digit && words.by_ref().take(2).all(|w| w.iter().all(u8::is_ascii_digit)) && words.next().is_none()
}

/// Find the ID of an object if it isn't written as usual ("12  0 obj"). Returns its start
/// and end.
fn find_object_id(data: &[u8], object: &[u8]) -> Option<(usize, usize)> {
    let words: Vec<&[u8]> = object.split(|b| *b == b' ').collect();
    (0..data.len()).find_map(|start| {
        let mut pos = start;
        for (i, w) in words.iter().enumerate() {
            let space = data[pos..].iter().take_while(|b| is_space(**b)).count();
            if i > 0 {
                pos += space;
            }
            if (i > 0 && space == 0) || !data[pos..].starts_with(w) {
                return None;
            }
            pos += w.len();
        }
        Some((start, pos))
    })
}

/// The data of an object in a stream that contains objects (undefined if it is outside of the stream).
/// `None` if there is another object at this index.
fn stream_object(dict: &DictRef, index: i64, num: &Sv) -> Option<Option<PStr>> {
    const MINUS: &str = "subtraction (-)";
    let i = usize::try_from(index).ok()?.checked_mul(2)?;
    let number = |n: Option<&Number>, name: &str, op: &str| match n {
        Some(n) => n.get(op),
        None => {
            num::warn_undef_var(name, op);
            0.0
        }
    };
    let count = dict.num("N", "numeric lt (<)");
    let d = dict.borrow();
    // verify that we have the specified object
    if index as f64 >= count || number(d.table.get(i), "", "numeric eq (==)") != num.to_num() {
        return None;
    }
    // extract the object at the specified index in the stream
    // (offsets in table are in sequential order, so we can subtract from
    //  the next offset to get the object length)
    let offset = d.table.get(i + 1);
    let start = number(offset, "$offset", MINUS);
    let end = match (d.table.get(i + 3).filter(|n| n.truthy()), &d.stream) {
        (None, Some(data)) => data.len() as f64,
        (next, _) => number(next, "", MINUS),
    };
    if offset.is_none() {
        num::warn_undef_var("$offset", "substr");
    }
    let data = d.stream.clone().unwrap_or_else(|| {
        num::warn_undef("substr");
        PStr::EMPTY
    });
    Some(data.try_substr(start as i64, Some((end - start) as i64)))
}

/// Decode a literal string.
fn literal_string(s: &PStr) -> PStr {
    // remove brackets
    let s = s.iter().rposition(|b| *b == b')').map_or_else(|| s.clone(), |end| s.slice(1..end));
    if !s.contains(&b'\\') {
        return s;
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
            b'\r' if rest.get(1) == Some(&b'\n') => 2,
            b'\r' | b'\n' => 1,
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

/// Decode a hex string.
fn hex_string(s: &[u8]) -> PStr {
    let digits: Vec<u8> = s.iter().filter_map(|b| (*b as char).to_digit(16)).map(|d| d as u8).collect();
    // (the last digit is 0 if it is missing)
    digits.chunks(2).map(|c| c[0] << 4 | c.get(1).copied().unwrap_or(0)).collect::<Vec<_>>().into()
}

/// Translate "#20" in names.
fn unescape_name(s: &PStr) -> PStr {
    let hex = |m: &crate::perl::Captures| hex_string(&m[1]);
    rx!(r"#([0-9a-f]{2})"; "i").replace_all(s, hex).unwrap_or_else(|| s.clone())
}

/// Convert from PDF to EXIF-style date/time: "D:YYYYmmddHHMMSS+HH'MM'" to
/// "YYYY:mm:dd HH:MM:SS+HH:MM".
///
/// @perl Image::ExifTool::PDF::ConvertPDFDate
pub fn convert_pdf_date(date: &PStr) -> PStr {
    // remove optional 'D:' prefix
    let date = date.strip_prefix(b"D:").map_or_else(|| date.clone(), PStr::from);
    // fill in default values if necessary
    //              YYYYmmddHHMMSS
    let default = b"00000101000000";
    let date: PStr = [&date[..], default.get(date.len()..).unwrap_or(&[])].concat().into();
    let Some(m) = rx!(r"^(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})(.*)").captures(&date) else {
        return date;
    };
    let mut out = [&m[1], b":", &m[2], b":", &m[3], b" ", &m[4], b":", &m[5], b":", &m[6]].concat();
    let tz = &m[7];
    if rx!(r"^\s*Z"; "i").is_match(tz) {
        // ignore any "HH'mm'" after the Z (OS X 10.6 does this)
        out.push(b'Z');
    // tolerate some improper formatting in timezone specification
    } else if let Some(z) = rx!(r"^\s*([-+])\s*(\d+)[': ]+(\d*)").captures(tz) {
        let min = if matches!(&z[3], b"" | b"0") { b"00" } else { &z[3] };
        out.extend_from_slice(&[&z[1], &z[2], b":", min].concat());
    }
    out.into()
}

/// `ProcessPDF`: extract information from a PDF file.
///
/// @perl Image::ExifTool::PDF::ProcessPDF
fn process_pdf(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let mut pdf = Pdf::new(raf, et.flag("PDF_CAPTURE"));
    let Some(start) = pdf.read_header(et) else { return 0 };
    if let Err(e) = pdf.read(et, start) {
        if let Some(msg) = e.message() {
            et.warn(msg);
        }
    }
    // clean up and return
    pdf.object_streams.clear();
    pdf.fetched.clear();
    if pdf.capture.is_some() {
        et.state::<Captured>().0 = Some(pdf);
    }
    1
}

/// The last file, if the writer needs it.
#[derive(Default)]
struct Captured(Option<Pdf>);

/// The PDF file that was read last, if `PDF_CAPTURE` was set in the ExifTool object. Objects
/// can still be read from it, and its encryption key is known.
pub fn take_captured(et: &mut ExifTool) -> Option<Pdf> {
    et.state::<Captured>().0.take()
}

impl Pdf {
    /// Validate a PDF file, and extract its version. Returns the first 1024 bytes, or `None`
    /// if this isn't a PDF file.
    fn read_header(&mut self, et: &mut ExifTool) -> Option<PStr> {
        // (linearization dictionary must be in the first 1024 bytes of the file)
        let data = self.raf.read(1024);
        let m = rx!(r"^(\s*)%PDF-(\d+\.\d+)").captures(&data).filter(|_| data.len() >= 8)?;
        let version = Sv::Str(m.pstr(2));
        self.base = m[1].len() as i64;
        if self.base != 0 {
            et.warn_minor("PDF header is not at start of file", 1);
        }
        self.version = version.to_num();
        et.set("PDFVersion", version.clone());
        et.set_file_type(); // set the FileType tag
        // store PDFVersion tag
        et.handle_tag(table("PDF::Root"), "Version", version);
        Some(data)
    }

    /// Read a file after its header.
    ///
    /// @perl Image::ExifTool::PDF::ReadPDF
    fn read(&mut self, et: &mut ExifTool, start: PStr) -> Result<(), Failure> {
        // check for a linearized PDF (only if reading)
        if self.capture.is_none() {
            self.check_linearized(et, start);
        }
        // read the xref tables referenced from startxref at the end of the file
        let offset = self.find_start_xref(et)?;
        if let Some(c) = &mut self.capture {
            c.start_xref = offset.clone();
        }
        let (trailers, encrypt, id) = self.read_xrefs(et, offset)?;
        // extract encryption information if necessary
        if encrypt.truthy() {
            let encrypt = match &encrypt {
                Obj::Ref(r) => self.fetch_object(et, r, "Encrypt"),
                _ => encrypt,
            };
            // generate Encryption tag information
            if let Err(e) = self.decrypt_init(et, &encrypt, id) {
                return Err(self.crypt_failure(et, e));
            }
        }
        self.process_trailers(et, trailers)
    }

    /// Issue the warning for a problem with the encryption, and save it for the writer.
    fn crypt_failure(&mut self, et: &mut ExifTool, msg: PStr) -> Failure {
        et.warn(msg.clone());
        if let Some(c) = &mut self.capture {
            c.error = Some(msg);
        }
        Failure::Reported
    }

    /// Find out if a file is linearized. The size of the file is in its first object then.
    fn check_linearized(&mut self, et: &mut ExifTool, start: PStr) {
        let mut linearized = "false";
        if let Some(pos) = pstr::index(&start, b"<<", 0) {
            let dict = parse_object(et, &mut start.slice(pos..), &mut || None);
            if let Obj::Dict(d) = dict {
                if d.flag("Linearized") && d.flag("L") {
                    let size = et.value.get(&b"FileSize"[..]).filter(|v| v.truthy());
                    let Some(size) = size else { return }; // can't determine if it is linearized
                    if d.get("L").to_sv().to_num() == size.to_num() - self.base as f64 {
                        linearized = "true";
                    }
                }
            }
        }
        et.handle_tag(table("PDF::Main"), "_linearized", linearized);
    }

    /// Find the position of the last xref table at the end of the file. This also sets the
    /// line separator.
    fn find_start_xref(&mut self, et: &mut ExifTool) -> Result<PStr, Failure> {
        let seek = |raf: &Raf, pos| if raf.seek(pos, 2) { Ok(raf.tell()) } else { Err(Failure::Seek) };
        // the %%EOF must occur within the last 1024 bytes of the file (PDF spec, appendix H)
        let len = seek(&self.raf, 0)?.min(1024);
        seek(&self.raf, -len)?;
        let data = self.raf.read_exact(len).ok_or(Failure::Read)?;
        // find the LAST xref table in the file (may be multiple %%EOF marks,
        // and comments between "startxref" and "%%EOF")
        let m = rx!(r"^.*startxref(\s+)(\d+)(\s+)((%[^\x0d\x0a]*\s+)*)%%EOF"; "s").captures(&data);
        let m = m.ok_or(Failure::XrefTable)?;
        // parse comments to read SEAL information
        for line in m[4].split(|b| *b == b'\r') {
            if let Some(start) = rx!(r"^%+\s*(<)seal seal=").captures(line).and_then(|m| m.span(1)) {
                let mut dir = DirInfo { data_pt: Some(line[start.start..].into()), ..DirInfo::default() };
                et.process_directory(&mut dir, table("XMP::SEAL"));
            }
        }
        // set input record separator
        let space = [&m[1], &m[3]].concat();
        if let Some(nl) = rx!(r"\x0d\x0a|\x0d|\x0a").captures(&space) {
            self.newline = nl.pstr(0);
        }
        Ok(m.pstr(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (All expected values were made with ExifTool.)
    #[test]
    fn dates() {
        for (date, expected) in [
            ("D:20050711123456+01'00'", "2005:07:11 12:34:56+01:00"),
            ("D:20050711123456-05'30", "2005:07:11 12:34:56-05:30"),
            ("20050711123456Z", "2005:07:11 12:34:56Z"),
            ("D:20050711123456Z00'00'", "2005:07:11 12:34:56Z"),
            ("D:2005", "2005:01:01 00:00:00"),
            ("D:200507", "2005:07:01 00:00:00"),
            ("20050711123456 + 1 : 5", "2005:07:11 12:34:56+1:5"),
            ("20050711123456+0100", "2005:07:11 12:34:56"),
            ("20050711123456-01'", "2005:07:11 12:34:56-01:00"),
            ("Monday", "Monday01000000"),
            ("D:20050711 12:34:56", "20050711 12:34:56"),
            ("20050711123456.5", "2005:07:11 12:34:56"),
            ("", "0000:01:01 00:00:00"),
            ("20050711123456 z", "2005:07:11 12:34:56Z"),
            ("20050711123456-7:0", "2005:07:11 12:34:56-7:00"),
        ] {
            assert_eq!(convert_pdf_date(&date.into()), expected);
        }
    }

    #[test]
    fn object_ids() {
        assert_eq!(find_object_id(b"12  0\r\nobj<<", b"12 0 obj"), Some((0, 10)));
        assert_eq!(find_object_id(b"x112 0 obj", b"12 0 obj"), Some((2, 10)));
        assert_eq!(find_object_id(b"12 0obj", b"12 0 obj"), None);
        assert!(is_partial_id(b"12 \n"));
        assert!(is_partial_id(b"12 0\r"));
        assert!(!is_partial_id(b"12 0 obj"));
        assert!(!is_partial_id(b" 12 0"));
        assert!(!is_partial_id(b"12 x"));
    }
}
