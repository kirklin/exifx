// SPDX-License-Identifier: GPL-3.0-or-later
//! Extraction of tags from the dictionaries of PDF files.

use super::object::{DictRef, Obj};
use super::{convert_pdf_date, unescape_name, Failure, Pdf};
use crate::engine::binary::Order;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::{SubDir, TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::{addr, ExifTool};
use crate::formats::pdf::crypt::Method;
use crate::perl::regex::split_words;
use crate::perl::{PStr, Sv};
use crate::rx;
use std::collections::{BTreeMap, VecDeque};

/// What to do with 'Next' links in verbose mode. They are followed after all other entries,
/// and at the same level to avoid deep recursion.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NextLink {
    None,
    /// There is one, but it has to wait.
    Waiting,
    Following,
}

/// State of [`Pdf::process_dict`] while it goes through a dictionary.
struct Walk {
    table: Table,
    dict: DictRef,
    nesting: u32,
    /// Entries that are left.
    tags: VecDeque<PStr>,
    next: NextLink,
    /// Number of the entry for verbose output.
    index: i64,
    /// Extract all unknown tags.
    unknown: bool,
    /// Extract known tags with a number at the end of their ID.
    numbered: bool,
    /// Check if tags are deprecated.
    validate: bool,
    /// `%join`: streams of numbered tags that must be joined.
    join: BTreeMap<PStr, BTreeMap<u64, PStr>>,
}

/// Embedded document for tags with a number.
struct SubDoc {
    old_num: Sv,
    old_found: i64,
}

impl SubDoc {
    /// Increment the document number.
    fn begin(et: &mut ExifTool) -> SubDoc {
        et.doc_count += 1;
        let old_num = std::mem::replace(&mut et.doc_num, et.doc_count.into());
        SubDoc { old_num, old_found: et.num_found }
    }

    /// Restore the original document number, and revert the counter if we didn't add any
    /// new tags.
    fn end(self, et: &mut ExifTool) {
        et.doc_num = self.old_num;
        if self.old_found == et.num_found {
            et.doc_count -= 1;
        }
    }
}

impl Pdf {
    /// Extract the tags of a dictionary. `kind` is the name of a dictionary that must be
    /// captured, if it isn't always the first one of its table.
    ///
    /// @perl Image::ExifTool::PDF::ProcessDict
    pub(super) fn process_dict(
        &mut self,
        et: &mut ExifTool,
        tags: Table,
        dict: &DictRef,
        nesting: u32,
        kind: Option<&str>,
    ) {
        let nesting = nesting + 1;
        if nesting > 50 {
            et.warn("Nesting too deep (directory ignored)");
            return;
        }
        self.save_dict(tags, dict, kind);
        let unknown = tags.get("EXTRACT_UNKNOWN");
        let mut walk = Walk {
            table: tags,
            dict: dict.clone(),
            nesting,
            tags: dict.tags().into(),
            next: NextLink::None,
            index: 0,
            unknown: unknown.truthy(),
            numbered: unknown.is_defined() && !unknown.truthy() && et.option("ExtractEmbedded").truthy(),
            validate: et.option("Validate").truthy() && tags == table("PDF::Info"),
            join: BTreeMap::new(),
        };
        // extract information from all tags in the dictionary
        loop {
            let tag = match walk.tags.pop_front() {
                Some(t) => t,
                None if walk.next == NextLink::Waiting => {
                    walk.next = NextLink::Following;
                    "Next".into()
                }
                None => break,
            };
            self.process_entry(et, &mut walk, &tag);
        }
        self.process_joined(et, &mut walk);
        self.process_stream(et, &walk);
    }

    /// Save a dictionary for rewriting if its table says so.
    fn save_dict(&mut self, tags: Table, dict: &DictRef, kind: Option<&str>) {
        let Some(capture) = &mut self.capture else { return };
        let names = tags.var("CAPTURE");
        for name in names.as_list().iter().flat_map(|l| l.iter()) {
            // make sure we load the right type if indicated
            if kind.is_some_and(|k| !name.str_eq(k)) {
                continue;
            }
            if let Some(slot @ None) = capture.slot(&name.to_pstr()) {
                *slot = Some(dict.clone());
                break;
            }
        }
    }

    fn process_entry(&mut self, et: &mut ExifTool, walk: &mut Walk, tag: &PStr) {
        let mut val = walk.dict.get(tag);
        let mut info = et.get_tag_info(walk.table, tag);
        let mut is_sub_doc = false;
        if let Some(t) = &info {
            if t.flag("NoProcess") {
                info = None;
            }
        } else if let Some((name, num)) = self.numbered_tag(walk, tag, &val) {
            info = et.get_tag_info(walk.table, &name);
            if info.as_ref().is_some_and(|t| t.flag("JoinStreams")) {
                info = None; // don't process
                if !self.load_part(et, walk, tag, &val, name, num) {
                    return;
                }
            } else {
                is_sub_doc = true; // treat as a sub-document
            }
        }
        if walk.validate && et.get("PDFVersion").to_num() >= 2.0 && !info.as_ref().is_some_and(|t| t.flag("PDF2")) {
            let mut msg = b"PDF".to_vec();
            match &info {
                Some(t) => msg.extend_from_slice(&[b":", &t.name()[..]].concat()),
                None => msg.extend_from_slice(&[b" Info tag '", &tag[..], b"'"].concat()),
            }
            msg.extend_from_slice(b" is deprecated in PDF 2.0");
            et.warn(msg);
        }
        if et.verbose() != 0 && !self.show_entry(et, walk, tag, &mut val, &mut info) {
            return;
        }
        let info = match info {
            Some(t) => t,
            // add any tag found in Info dictionary to table
            None if walk.unknown => new_tag(walk.table, tag),
            None => return,
        };
        // increment document number if necessary
        let doc = is_sub_doc.then(|| SubDoc::begin(et));
        if info.is_sub_dir() {
            self.process_sub_dicts(et, walk, tag, val, &info);
        } else {
            self.process_value(et, walk, tag, val, &info);
        }
        if let Some(d) = doc {
            d.end(et);
        }
    }

    /// Split an unknown tag like "Im12" if the part before the number is known.
    fn numbered_tag(&self, walk: &Walk, tag: &PStr, val: &Obj) -> Option<(PStr, u64)> {
        // (only fetch objects once)
        if !walk.numbered || matches!(val, Obj::Ref(r) if self.fetched.contains(r)) {
            return None;
        }
        let digits = tag.iter().rev().take_while(|b| b.is_ascii_digit()).count();
        let (name, num) = (tag.slice(..tag.len() - digits), tag.slice(tag.len() - digits..));
        let known = !num.is_empty() && walk.table.is_true(&TagId::from(&name));
        known.then(|| (name, Sv::Str(num).to_int() as u64))
    }

    /// Save the data of a stream that must be joined with others later. False if there is
    /// nothing else to do.
    fn load_part(
        &mut self,
        et: &mut ExifTool,
        walk: &mut Walk,
        tag: &PStr,
        val: &Obj,
        name: PStr,
        num: u64,
    ) -> bool {
        let Obj::Ref(r) = val else { return false };
        self.fetched.insert(r.clone());
        let obj = self.fetch_object(et, r, tag);
        let parts = walk.join.entry(name).or_default();
        let Some(dict) = obj.as_dict().filter(|d| d.stream().is_some()) else { return false };
        self.decode_stream(et, dict);
        parts.insert(num, dict.borrow().stream.clone().unwrap_or_default());
        true
    }

    /// Print information about an entry in verbose mode. This also fetches the value if it
    /// is an indirect object, and finds a definition for unknown dictionaries. False if
    /// the entry must not be processed now.
    fn show_entry(
        &mut self,
        et: &mut ExifTool,
        walk: &mut Walk,
        tag: &PStr,
        val: &mut Obj,
        info: &mut Option<TagRef>,
    ) -> bool {
        // text to show instead of the value
        let mut text: Option<PStr> = None;
        let mut extra: PStr = match &*val {
            Obj::Dict(_) => ", direct dictionary".into(),
            Obj::Array(a) => format!(", direct array of {} objects", a.borrow().len()).into(),
            _ => ", direct object".into(),
        };
        if let Obj::Ref(r) = val.clone() {
            extra = [b", indirect object (", &r[..], b")"].concat().into();
            if self.fetched.contains(&r) {
                text = Some([b"ref(", &r[..], b")"].concat().into());
            } else if *tag == "Next" && walk.next != NextLink::Following {
                // handle 'Next' links after all others
                walk.next = NextLink::Waiting;
                return false;
            } else {
                self.fetched.insert(r.clone());
                *val = self.fetch_object(et, &r, tag);
                if val.is_undef() {
                    let (short, long) =
                        if self.last_located { ("<free>", "Object was freed") } else { ("<err>", "Error reading object") };
                    text = Some(short.into());
                    et.vprint(0, format!("{}{long}:\n", et.indent));
                }
            }
        }
        let is_sub_dir = match &*val {
            Obj::Dict(_) => true,
            // recurse into objects in arrays only if they are lists of
            // dictionaries or indirect objects which could be dictionaries
            Obj::Array(a) => {
                let a = a.borrow();
                !a.is_empty() && a.iter().all(|v| matches!(v, Obj::Dict(_) | Obj::Ref(_)))
            }
            _ => false,
        };
        if is_sub_dir {
            // create bogus subdirectory to recurse into this dict
            info.get_or_insert_with(|| {
                let t = TagInfo::new(tag);
                t.set_sub_dir(Some(SubDir::table("Image::ExifTool::PDF::Unknown")));
                t.into_ref()
            });
        } else {
            if let Obj::Array(a) = &*val {
                text = Some(expand_array(&a.borrow()));
            }
            // generate tag info if we will use it later
            if info.is_none() && !val.is_undef() && walk.unknown {
                *info = Some(new_tag(walk.table, tag));
            }
        }
        let parms = Parms {
            value: Some(text.map_or_else(|| val.to_sv(), Sv::Str)),
            extra: Some(extra),
            index: Some(walk.index),
            ..Parms::default()
        };
        walk.index += 1;
        et.verbose_info(Some(&tag.into()), info.as_ref(), &parms);
        !val.is_undef()
    }

    /// Process the dictionaries of a tag.
    fn process_sub_dicts(&mut self, et: &mut ExifTool, walk: &mut Walk, tag: &PStr, val: Obj, info: &TagRef) {
        let Some(sub_table) = info.sub_dir().and_then(|s| s.tag_table.clone()) else { return };
        for sub in sub_dicts(val, info) {
            // save last fetched object in case we fetch another one here
            let prev_fetched = self.last_fetched.clone();
            let mut sub = sub;
            if let Obj::Ref(r) = &sub {
                // only fetch once (other copies are obsolete)
                if self.fetched.contains(r) {
                    continue;
                }
                if info.flag("IgnoreDuplicates") {
                    let flag = [b"ProcessedPDF_", &tag[..]].concat();
                    if et.flag(&flag) {
                        if et.warn_minor([b"Ignored duplicate ", &tag[..], b" dictionary"].concat(), 2) {
                            continue;
                        }
                    } else {
                        et.set(&flag, 1);
                    }
                }
                // load dictionary via an indirect reference
                self.fetched.insert(r.clone());
                let obj = self.fetch_object(et, r, tag);
                if obj.is_undef() {
                    if !self.last_located {
                        et.warn([b"Error reading ", &tag[..], b" object (", r, b")"].concat());
                    }
                    continue;
                }
                sub = obj;
            }
            let dict = match sub {
                Obj::Dict(d) => d,
                Obj::Array(a) if a.borrow().len() >= 2 => pairs_to_dict(&mut a.borrow_mut()),
                _ => continue,
            };
            // set flag to re-crypt all strings when rewriting if the dictionary
            // came from an encrypted stream
            if self.last_fetched.is_none() {
                dict.borrow_mut().need_crypt.get_or_insert_default().insert("*".into(), true);
            }
            let Some(sub_table) = get_tag_table(&sub_table) else { continue };
            let verbose = et.verbose() != 0;
            if verbose && walk.next == NextLink::Following {
                // handle 'Next' links at this level to avoid deep recursion
                walk.next = NextLink::None;
                walk.index = 0;
                walk.table = sub_table;
                walk.tags = dict.tags().into();
                walk.dict = dict;
                et.verbose_dir(tag, Some(walk.tags.len() as i64), None);
            } else {
                let saved = verbose.then(|| (et.indent.clone(), et.dir_name.clone()));
                if verbose {
                    et.indent += "| ";
                    et.dir_name = Some(tag.clone());
                    et.verbose_dir(tag, Some(dict.borrow().tags.len() as i64), None);
                }
                self.process_with_proc(et, sub_table, &dict, walk.nesting);
                if let Some((indent, name)) = saved {
                    et.indent = indent;
                    et.dir_name = name;
                }
            }
            self.last_fetched = prev_fetched;
        }
    }

    /// Process a dictionary with the function of its table.
    fn process_with_proc(&mut self, et: &mut ExifTool, tags: Table, dict: &DictRef, nesting: u32) {
        match tags.process_proc() {
            None => {}
            Some(p) if p.is("Image::ExifTool::PDF::ProcessAcroForm") => {
                self.process_acro_form(et, tags, dict, nesting);
                return;
            }
            Some(p) if p.is("Image::ExifTool::PDF::ProcessAF") => {
                self.process_af(et, tags, dict, nesting);
                return;
            }
            // (the functions of other formats don't expect a dictionary)
            Some(_) => return,
        }
        self.process_dict(et, tags, dict, nesting, None);
    }

    /// Process AcroForm dictionary to set HasXFA flag.
    ///
    /// @perl Image::ExifTool::PDF::ProcessAcroForm
    fn process_acro_form(&mut self, et: &mut ExifTool, tags: Table, dict: &DictRef, nesting: u32) {
        et.handle_tag(tags, "_has_xfa", if dict.flag("XFA") { "true" } else { "false" });
        if et.verbose() != 0 {
            self.process_dict(et, tags, dict, nesting, None);
        }
    }

    /// Process AF dictionary to extract C2PA manifest.
    ///
    /// @perl Image::ExifTool::PDF::ProcessAF
    fn process_af(&mut self, et: &mut ExifTool, tags: Table, dict: &DictRef, nesting: u32) {
        let relationship = dict.get("AFRelationship").if_true();
        // go no further unless Verbose or this is the C2PA_Manifest item
        let is_manifest = relationship.as_ref().is_some_and(|r| r.is("/C2PA_Manifest"));
        et.set("AFRelationship", relationship.map_or_else(|| "".into(), |r| r.to_sv()));
        if et.verbose() != 0 || is_manifest {
            self.process_dict(et, tags, dict, nesting, None);
        }
    }

    /// Extract the value of a simple tag.
    fn process_value(&mut self, et: &mut ExifTool, walk: &Walk, tag: &PStr, val: Obj, info: &TagRef) {
        // fetch object if necessary
        // (OS X 10.6 writes indirect objects in the Info dictionary!)
        let val = if let Obj::Ref(r) = &val {
            let prev_fetched = self.last_fetched.clone();
            // (note: fetching the same object multiple times is OK here)
            let obj = self.fetch_object(et, r, tag);
            if obj.is_undef() {
                return;
            }
            let val = self.read_value(&obj);
            // set flag to re-encrypt if necessary if rewritten
            if self.crypt.strings {
                let encrypt = self.last_fetched.is_none();
                walk.dict.borrow_mut().need_crypt.get_or_insert_default().insert(tag.clone(), encrypt);
            }
            self.last_fetched = prev_fetched; // restore last fetched object reference
            val
        } else {
            self.read_value(&val)
        };
        match val {
            Obj::Array(a) => {
                if info.is_list() {
                    et.list_tags.remove(&addr(info));
                }
                for v in a.borrow().iter() {
                    et.found_tag(info, v.to_sv());
                }
            }
            Obj::Plain(s) => found_string(et, info, s),
            _ => {}
        }
    }

    /// Extract information from joined streams.
    fn process_joined(&mut self, et: &mut ExifTool, walk: &mut Walk) {
        for (tag, parts) in std::mem::take(&mut walk.join) {
            let Some(first) = parts.get(&1).filter(|p| p.starts_with(b"%")) else { break };
            // add PS header with same line break
            let breaks = first[1..].iter().take_while(|b| matches!(b, b'\r' | b'\n')).count();
            let mut data = [b"%!PS-Adobe-3.0", &first[1..=breaks]].concat();
            for part in (1..).map_while(|i| parts.get(&i)) {
                data.extend_from_slice(part);
            }
            drop(parts); // free memory
            // increment document number for tags extracted from embedded EPS
            let doc = SubDoc::begin(et);
            // extract PostScript information
            et.handle_tag(walk.table, &tag, data);
            doc.end(et);
            et.doc_num = Sv::Undef;
        }
    }

    /// Extract information from the stream of a dictionary if it exists (eg. Metadata
    /// stream).
    fn process_stream(&mut self, et: &mut ExifTool, walk: &Walk) {
        let dict = &walk.dict;
        if dict.stream().is_none() {
            return;
        }
        // add Subtype (if it exists) to stream name and remove leading '/'
        let mut tag = PStr::from("_stream");
        if let Some(t) = dict.get("Subtype").if_true() {
            let t = t.text();
            tag = [t.strip_prefix(b"/").unwrap_or(&t), &tag[..]].concat().into();
        }
        if !walk.table.is_true(&TagId::from(&tag)) {
            return;
        }
        let Some(info) = et.get_tag_info(walk.table, &tag) else { return };
        let Some(sub_dir) = info.sub_dir() else {
            // don't build filter lists across different images
            if let Some(filter) = walk.table.info("Filter") {
                et.list_tags.remove(&addr(&filter));
            }
            self.process_image(et, dict, &info);
            return;
        };
        // decode stream if necessary
        if self.is_slow(dict) {
            let name = info.name();
            if et.option("IgnoreMinorErrors").truthy() {
                et.warn([b"Decrypting large ", &name[..], b" (will be slow)"].concat());
            } else {
                et.warn_minor([b"Skipping large AES-encrypted ", &name[..]].concat(), 2);
                return;
            }
        }
        if !self.decode_stream(et, dict) {
            return;
        }
        let data = dict.borrow().stream.clone().unwrap_or_default();
        if et.verbose() > 2 {
            let name = et.dir_name.clone().unwrap_or_default();
            et.vprint(2, [et.indent.as_bytes(), &name, b" stream data\n"].concat());
            et.verbose_dump(&data, DumpOpts::default());
        }
        // extract information from stream
        let mut dir = DirInfo {
            parent: Some("PDF".into()),
            dir_name: sub_dir.dir_name.clone(),
            ..DirInfo::from_data(data)
        };
        let Some(sub_table) = sub_dir.tag_table.as_ref().and_then(get_tag_table) else { return };
        if et.process_directory(&mut dir, sub_table) == 0 {
            et.warn([b"Error processing ", &info.name()[..], b" information"].concat());
        }
    }

    /// Would it take ExifTool a long time to decrypt this stream?
    fn is_slow(&self, dict: &DictRef) -> bool {
        let length = dict.get("Length");
        let large = |n| length.truthy() && length.int() > n;
        let slow = match self.crypt.method {
            Method::Rc4 => false,
            Method::AesV2 => true,
            Method::AesV3 => large(10000),
        };
        let done = dict.borrow().decrypted == Some(true);
        let metadata = dict.get("Type").is("/Metadata");
        // (capturing PDF for writing?)
        self.crypt.is_active() && slow && !done && self.capture.is_none() && (!metadata || large(100_000))
    }

    /// Extract an embedded image, and information from it. We arrive here only with the
    /// ExtractEmbedded option.
    fn process_image(&mut self, et: &mut ExifTool, dict: &DictRef, info: &TagRef) {
        // - only extract known image types and ignore others
        let filter = dict.get("Filter");
        // (get last Filter type)
        let filter = filter.items().map_or(filter, |mut f| f.pop().unwrap_or_default());
        let mut file_type = "(unsupported)";
        if filter.is("/DCTDecode") || filter.is("/JPXDecode") {
            if !self.decode_stream(et, dict) {
                return;
            }
            // save the image itself
            let data = dict.borrow().stream.clone().unwrap_or_default();
            et.found_tag(info, Sv::bin(&data));
            // extract information from embedded image
            if et.extract_embedded(Raf::from_data(data)) {
                return;
            }
            file_type = "(unknown)";
        }
        et.found_tag("FileType", file_type);
    }

    /// Extract the information beginning with each of the main dictionaries, and handle
    /// any decryption errors (the last part of ReadPDF).
    pub(super) fn process_trailers(
        &mut self,
        et: &mut ExifTool,
        trailers: super::xref::Trailers,
    ) -> Result<(), Failure> {
        let main = table("PDF::Main");
        let num = trailers.len();
        for (i, (dict, kind)) in trailers.iter().enumerate() {
            let n = dict.borrow().tags.len();
            et.vprint(0, format!("PDF dictionary ({} of {num}) with {n} entries:\n", i + 1));
            self.process_dict(et, main, dict, 0, Some(kind));
        }
        match self.crypt.error.take() {
            Some(e) => Err(self.crypt_failure(et, e)),
            None => Ok(()),
        }
    }
}

/// The dictionaries of a tag, or references to them. The list ends at a false value.
fn sub_dicts(val: Obj, info: &TagRef) -> Vec<Obj> {
    let Some(mut items) = val.items() else { return val.if_true().into_iter().collect() };
    // hack to convert array to dictionary if necessary
    if let ([Obj::Plain(name), val], true) = (&items[..], info.flag("ConvertToDict")) {
        let dict = DictRef::new();
        dict.push(name.strip_prefix(b"/").map_or_else(|| name.clone(), PStr::from), val.clone()); // remove name
        return vec![Obj::Dict(dict)];
    }
    let n = items.iter().take_while(|v| v.truthy()).count();
    items.truncate(n);
    items
}

/// Convert an array of key/value pairs to a dictionary. This removes them from the array.
fn pairs_to_dict(items: &mut Vec<Obj>) -> DictRef {
    let dict = DictRef::new();
    let rest = items.split_off(items.len() / 2 * 2);
    let mut pairs = std::mem::replace(items, rest).into_iter();
    while let (Some(key), Some(val)) = (pairs.next(), pairs.next()) {
        let key = key.text();
        dict.push(key.strip_prefix(b"/").map_or_else(|| key.clone(), PStr::from), val);
    }
    dict
}

/// Extract a string value, or its parts if the tag is a list.
fn found_string(et: &mut ExifTool, info: &TagRef, val: PStr) {
    let mut val = val;
    // convert from UTF-16 (big endian) to UTF-8 or Latin if necessary
    // unless this is binary data (hex-encoded strings would not have been converted)
    let format = [info.format(), info.writable()].into_iter().flatten().find(|f| f.truthy());
    if format.is_some_and(|f| f == "date") {
        val = convert_pdf_date(&val);
    }
    if !info.binary() && val.iter().any(|b| matches!(b, 0x18..=0x1f | 0x80..)) {
        // text string is already in Unicode if it starts with "\xfe\xff",
        // otherwise we must first convert from PDFDocEncoding
        val = match val.strip_prefix(b"\xfe\xff") {
            Some(s) => et.decode_order(&s.into(), "UTF16", Order::Big),
            None => et.decode_order(&val, "PDFDoc", Order::Big),
        };
    }
    if !info.is_list() || et.option("NoPDFList").truthy() {
        // a simple tag value
        et.found_tag(info, val);
        return;
    }
    // separate tokens in comma or whitespace delimited lists
    let count = |c| val.iter().filter(|b| **b == c).count();
    let (comma, semi) = (count(b','), count(b';'));
    let values: Vec<PStr> = if comma == 0 && semi == 0 {
        split_words(&val)
    } else if comma > semi {
        rx!(r",+\s*").split(&val, 0)
    } else {
        rx!(r";+\s*").split(&val, 0)
    };
    for v in values {
        et.found_tag(info, v);
    }
}

/// Generate a new PDF tag (based on its ID) and add it to a tag table.
///
/// @perl Image::ExifTool::PDF::NewPDFTag
fn new_tag(tags: Table, tag: &PStr) -> TagRef {
    // translate URL-like escape sequences
    let name = unescape_name(tag);
    // translate invalid characters to an underline
    let name = rx!(r"[^-\w]+").replace_all(&name, |_| "_".into()).unwrap_or(name);
    // start words with upper case
    let name = rx!(r"(?:^|_)([a-z])").replace_all(&name, |m| m[1].to_ascii_uppercase().into()).unwrap_or(name);
    add_tag_to_table(tags, tag, TagInfo::new(name), false)
}

/// Expand array into a string.
///
/// @perl Image::ExifTool::PDF::ExpandArray
fn expand_array(items: &[Obj]) -> PStr {
    let items: Vec<PStr> = items
        .iter()
        .map(|v| match v {
            Obj::Ref(r) => [b"ref(", &r[..], b")"].concat().into(),
            Obj::Array(a) => expand_array(&a.borrow()),
            Obj::Undef => "<undef>".into(),
            _ => v.text(),
        })
        .collect();
    [b"[", &items.join(&b","[..])[..], b"]"].concat().into()
}
