// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WritePDF.pl`: write PDF files.
//!
//! The original file isn't changed. New versions of the Info, Metadata and Root objects are
//! added after its end (an "incremental update"), between two comments. When a file is
//! written again, the last update of ExifTool is replaced, and it can be reverted by deleting
//! the "PDF-update" group.
//!
//! Dictionary structure: `Main --+--> Info`, `+--> Root --> Metadata`

use super::writer::copy_block;
use crate::engine::binary::Order;
use crate::engine::convert::is_int;
use crate::engine::dirinfo::DirInfo;
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::formats::pdf::xref::{Xref, XrefEntry};
use crate::formats::pdf::{take_captured, DictRef, Encryption, KeyExt, Obj, Pdf};
use crate::perl::num;
use crate::perl::sv::Hv;
use crate::perl::{PStr, Sv};
use crate::rx;
use std::cmp::Ordering;
use std::collections::BTreeMap;

crate::subs! { "Image::ExifTool::PDF" =>
    Process WritePDF = write_pdf;
    Check CheckPDF = check_pdf;
    // (used for a date in XMP, which isn't encrypted)
    Val WritePDFValue = |et, args| {
        let [_, val, format] = args else { return Sv::Undef };
        let newline = PStr::from_static(b"\n");
        let mut encoder = Encoder { crypt: None, newline: &newline, version: 0.0 };
        encoder.value(et, &val.to_pstr(), &format.to_pstr()).into()
    };
}

// comments to mark beginning and end of ExifTool incremental update
const BEGIN_COMMENT: &str = "%BeginExifToolUpdate";
const END_COMMENT: &str = "%EndExifToolUpdate ";

/// Tags that ExifTool uses in dictionary objects for itself. They are never written.
const INTERNAL_TAGS: [&str; 7] =
    ["_tags", "_stream", "_decrypted", "_needCrypt", "_filtered", "_entry_size", "_table"];

/// Validate raw PDF values for writing (string date integer real boolean name).
///
/// @perl Image::ExifTool::PDF::CheckPDF
fn check_pdf(_: &mut ExifTool, tag: &TagRef, val: &mut Sv) -> Option<PStr> {
    let Some(format) = writable(tag) else { return Some("No writable format".into()) };
    let text = val.to_pstr();
    let error = match &format[..] {
        // (encode later because list-type string tags need to be encoded as a unit)
        b"string" => return None,
        // be flexible about this for now
        b"date" if !rx!(r"^\d{4}").is_match(&text) => "Bad date format",
        b"integer" if !is_int(&text) => "Not an integer",
        b"real" if !rx!(r"^[+-]?(?=\d|\.\d)\d*(\.\d*)?$").is_match(&text) => "Not a real number",
        b"name" if text.contains(&0) => "Invalid PDF name",
        b"date" | b"integer" | b"real" | b"name" => return None,
        b"boolean" => {
            let is_true = val.truthy() && !matches!(text.first(), Some(b'f' | b'F'));
            *val = if is_true { "true" } else { "false" }.into();
            return None;
        }
        _ => return Some([b"Invalid PDF format '", &format[..], b"'"].concat().into()),
    };
    Some(error.into())
}

/// Format in which a tag is written.
fn writable(tag: &TagRef) -> Option<PStr> {
    tag.writable().filter(PStr::truthy).or_else(|| tag.table()?.writable()).filter(PStr::truthy)
}

/// Formats and encrypts values for the current object.
struct Encoder<'a> {
    /// Encryption of the file, and the number of the object which is part of the key.
    crypt: Option<(&'a mut Encryption, &'a PStr)>,
    newline: &'a PStr,
    /// Version of the file we are writing.
    version: f64,
}

impl Encoder<'_> {
    /// Format value for writing to PDF file. `None` on error.
    ///
    /// @perl Image::ExifTool::PDF::WritePDFValue
    fn value(&mut self, et: &mut ExifTool, val: &PStr, format: &PStr) -> Option<PStr> {
        match &format[..] {
            // encode as UCS2 if it contains any special characters
            b"string" if val.iter().any(|b| *b >= 0x80) => {
                let text = et.encode(val, "UCS2", Order::Big);
                Some(self.string([b"\xfe\xff", &text[..]].concat().into()))
            }
            b"string" => Some(self.string(val.clone())),
            b"date" => Some(self.string(pdf_date(val))),
            // no reformatting necessary
            b"integer" | b"real" | b"boolean" => Some(val.clone()),
            b"name" => self.name(val),
            _ => None,
        }
    }

    fn name(&self, val: &PStr) -> Option<PStr> {
        let is_special = |b: u8| b"\t\n\x0c\r ()<>[]{}/%".contains(&b);
        if val.contains(&0) || (self.version < 1.2 && val.iter().any(|b| is_special(*b))) {
            return None;
        }
        let mut name = b"/".to_vec(); // add leading '/'
        for b in val.iter() {
            if self.version >= 1.2 && (is_special(*b) || *b == b'#') {
                name.extend_from_slice(format!("#{b:02x}").as_bytes());
            } else {
                name.push(*b);
            }
        }
        Some(name.into())
    }

    /// Encode PDF string.
    ///
    /// @perl Image::ExifTool::PDF::EncodeString
    fn string(&mut self, s: PStr) -> PStr {
        let s = match &mut self.crypt {
            Some((crypt, obj)) => crypt.crypt(s, KeyExt::Object(obj), true), // encrypt if necessary
            None => s,
        };
        // encode as hex if we have any control characters (except tab)
        let mut out = Vec::with_capacity(s.len() + 2);
        if s.iter().any(|b| matches!(b, 0..=8 | 0x0a..=0x1f | 0x7f | 0xff)) {
            out.push(b'<');
            for (i, bytes) in s.chunks(40).enumerate() {
                if i > 0 {
                    out.extend_from_slice(self.newline); // break into reasonable-length lines
                }
                out.extend(bytes.iter().flat_map(|b| format!("{b:02x}").into_bytes()));
            }
            out.push(b'>');
        } else {
            out.push(b'(');
            for b in s.iter() {
                if matches!(b, b'(' | b')' | b'\\') {
                    out.push(b'\\'); // must escape round brackets and backslashes
                }
                out.push(*b);
            }
            out.push(b')');
        }
        out.into()
    }
}

/// Convert date to "D:YYYYmmddHHMMSS+-HH'MM'" format.
fn pdf_date(val: &PStr) -> PStr {
    let replace = |re: &crate::perl::Regex, val: PStr, f: &dyn Fn(&crate::perl::Captures) -> Vec<u8>| {
        re.replace(&val, |m| f(m).into()).unwrap_or(val)
    };
    // remove sub-seconds
    let val = replace(rx!(r"(:\d{2})\.\d*"), val.clone(), &|m| m[1].to_vec());
    // change timezone delimiters if necessary
    let val = replace(rx!(r"([-+]\d{2}):(\d{2})"), val, &|m| [&m[1], b"'", &m[2], b"'"].concat());
    // remove spaces and colons
    let mut date = b"D:".to_vec(); // add leading "D:"
    date.extend(val.iter().filter(|b| !matches!(b, b' ' | b':')));
    date.into()
}

/// Write PDF File. Returns 1 on success, 0 if not valid PDF file, -1 on write error.
///
/// @perl Image::ExifTool::PDF::WritePDF
fn write_pdf(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let (Some(raf), Some(out)) = (dir.raf.clone(), dir.out_file.clone()) else { return 0 };
    // make sure this is a PDF file
    let pos = raf.tell();
    let start = raf.read(1024);
    let header = rx!(r"^(\s*)%PDF-(\d+\.\d+)").captures(&start).filter(|_| start.len() >= 8);
    let Some(base) = header.map(|m| m[1].len() as i64) else { return 0 };
    raf.seek(pos, 0);

    // create a new ExifTool object and use it to read PDF and XMP information
    let mut reader = ExifTool::new();
    reader.set_option("ListJoin", Sv::Undef);
    reader.set_option("Password", et.option("Password"));
    reader.set_option("NoPDFList", et.option("NoPDFList"));
    reader.set("PDF_CAPTURE", 1);
    let mut info = reader.image_info(raf.clone(), &["XMP", "PDF:*", "Error", "Warning"]);
    // not a valid PDF file unless we got a version number
    let version = reader.get("PDFVersion");
    let captured = take_captured(&mut reader).filter(|_| version.truthy());
    let Some(mut pdf) = captured else {
        et.error("Missing PDF:PDFVersion");
        return 0;
    };
    // check version number
    if version.to_num() > 2.0
        && et.error_minor([b"Writing PDF ", &version.to_pstr()[..], b" is untested"].concat(), true)
    {
        return 0;
    }
    let capture = pdf.capture.take().unwrap_or_default();
    // fail if we had any serious errors while extracting information
    let error = capture.error.clone().filter(PStr::truthy);
    if let Some(e) = error.or_else(|| info.get("Error").map(Sv::to_pstr).filter(PStr::truthy)) {
        et.error(e);
        return 1;
    }
    // make sure we have everything we need to rewrite this file
    let (main, root) = match (capture.main, capture.root) {
        (Some(main), Some(root)) => (main, root),
        (main, _) => {
            // any warning we received may give a clue about why this object is missing
            if let Some(warning) = info.get("Warning").filter(|w| w.truthy()) {
                et.error(warning.to_pstr());
            }
            et.error(format!("Can't find {} object", if main.is_none() { "Main" } else { "Root" }));
            return 1;
        }
    };
    // map for directories that we can add
    et.init_write_dirs_map(&Hv::from_iter([(PStr::from("XMP"), Sv::from("PDF"))]), Some("XMP"), None);

    // get the position of the last update of ExifTool
    // (comment, startxref & EOF with 11-digit offsets and 2-byte newlines is 63 bytes)
    let end = if raf.seek(-64, 2) { raf.read(64) } else { PStr::EMPTY };
    if end.is_empty() || !raf.seek(0, 0) {
        return -1;
    }
    // (now the comment is before "startxref", but pre-7.41 we wrote it after the EOF)
    let previous =
        rx!(r"%EndExifToolUpdate (\d+)\s+(startxref\s+\d+\s+%%EOF\s+)?$"; "s").captures(&end).map(|m| m.int(1));
    let mut update = Update {
        version: version.to_num(),
        base,
        previous: previous.filter(|n| *n != 0),
        next_object: Obj::Undef,
        meta_ref: None,
        main,
        root,
        key: PStr::EMPTY,
        objects: BTreeMap::new(),
        xref: BTreeMap::new(),
        failed: false,
        pdf,
        out,
    };
    let result = update.copy_original(et, &raf, previous).and_then(|()| {
        update.start(capture.prev.as_ref())?;
        update.info(et, &mut info, capture.info, capture.prev.as_ref())?;
        update.xmp(et, info.get("XMP").filter(|v| v.truthy()).map(Sv::data));
        update.root()
    });
    match result {
        Ok(()) => {}
        Err(Stop::Done) => return update.result(),
        Err(Stop::Error(msg)) => {
            et.error(msg);
            return update.result();
        }
    }
    // write incremental update if anything was changed
    if et.w.changed != 0 {
        update.write(capture.start_xref, capture.free);
    } else if let Some(previous) = update.previous {
        // nothing new changed, so copy over previous incremental update
        if !raf.seek(previous + base, 0) {
            update.failed = true;
        }
        update.copy_rest(&raf);
    }
    if !update.failed && et.w.changed != 0 && (et.w.deletes("PDF") || et.w.deletes("XMP")) {
        et.warn_minor("ExifTool PDF edits are reversible. Deleted tags may be recovered!", 1);
    }
    update.result()
}

/// Why the update isn't written.
enum Stop {
    /// Everything is done already.
    Done,
    Error(&'static str),
}

/// Changes to a PDF file.
struct Update {
    pdf: Pdf,
    /// `$pdfVer`: version of the file, which may be higher than the one in its header.
    version: f64,
    out: OutFile,
    /// `PDFBase`: position of the header in the file. Other positions are relative to it.
    base: i64,
    /// `$prevUpdate`: start of the last update made by ExifTool, which is replaced.
    previous: Option<i64>,
    main: DictRef,
    root: DictRef,
    /// `$metaRef`: reference of the Metadata object, if it can be used again.
    meta_ref: Option<PStr>,
    /// `$nextObject`: number for the next object that is added. (Until then, this is the Size of
    /// the file. If it isn't a number, it is written again, but it can't be used for a reference.)
    next_object: Obj,
    /// `$keyExt`: number of the current object, which is a part of the encryption key.
    key: PStr,
    /// `%newObj`: objects to write by their reference, or `None` to free them.
    objects: BTreeMap<PStr, Option<DictRef>>,
    /// `%newXRef`: new entries of the cross-reference table by object number.
    xref: BTreeMap<Id, XrefEntry>,
    /// There was a write error.
    failed: bool,
}

impl Update {
    fn result(&self) -> i64 {
        if self.failed { -1 } else { 1 }
    }

    fn write(&mut self, start_xref: PStr, free: BTreeMap<i64, XrefEntry>) {
        // remember position of original EOF
        let old_end = self.tell();
        self.write_bytes(BEGIN_COMMENT);
        self.write_objects();
        // Prev points to old xref table
        if self.previous.is_none() {
            self.main.set("Prev", Obj::Plain(start_xref));
        }
        self.add_free_entries(free);
        // prepare our main dictionary for writing
        self.main.set("Size", self.next_object.clone()); // update number of objects
        self.change_id();
        // remember position of xref table in file (we will write this next)
        let start = self.tell() + self.newline_len();
        // must write xref as a stream in xref-stream-only files
        if self.main.get("Type").is("/XRef") {
            self.write_xref_stream();
        } else {
            self.write_xref_table();
        }
        let newline = self.pdf.newline.clone();
        let nl = newline.to_string();
        // write trailing comment (marker to allow edits to be reverted)
        self.write_bytes(format!("{nl}{END_COMMENT}{old_end}{nl}"));
        // write pointer to main xref table and EOF marker
        self.write_bytes(format!("startxref{nl}{start}{nl}%%EOF{nl}"));
    }

    fn write_bytes(&mut self, data: impl AsRef<[u8]>) {
        self.failed |= !self.out.write(data.as_ref());
    }

    /// Position in the new file, relative to its header.
    fn tell(&self) -> i64 {
        self.out.tell() - self.base
    }

    fn newline_len(&self) -> i64 {
        self.pdf.newline.len() as i64
    }

    fn copy_rest(&mut self, raf: &Raf) {
        loop {
            let data = raf.read(65536);
            if data.is_empty() {
                break;
            }
            self.write_bytes(&data);
        }
    }

    /// Was an object written by the last update? It must be written again then.
    fn is_updated(&mut self, reference: &PStr) -> bool {
        let Some(previous) = self.previous else { return false };
        self.pdf.xref.locate(reference).is_some_and(|pos| pos > previous)
    }

    /// Copy file up to start of previous exiftool update or end of file. This also reverts
    /// the last update if the PDF-update group is deleted.
    fn copy_original(&mut self, et: &mut ExifTool, raf: &Raf, previous: Option<i64>) -> Result<(), Stop> {
        let revert = et.w.deletes("PDF-update");
        let Some(previous) = previous else {
            if revert {
                return Err(Stop::Error("File contains no previous ExifTool update"));
            }
            // rewrite the whole file
            self.copy_rest(raf);
            return Ok(());
        };
        // rewrite the file up to the original EOF
        self.failed = copy_block(raf, &self.out, previous + self.base).is_err();
        // verify that we are now at the start of an ExifTool update
        if raf.read(BEGIN_COMMENT.len() as i64) != BEGIN_COMMENT {
            return Err(Stop::Error("Previous ExifTool update is corrupted"));
        }
        self.failed |= !raf.seek(previous + self.base, 0);
        if revert {
            et.vprint(0, "  Reverted previous ExifTool updates\n");
            et.w.changed += 1;
            return Err(Stop::Done);
        }
        Ok(())
    }

    /// Find the number for new objects. `prev` is the trailer dictionary before the last
    /// update.
    fn start(&mut self, prev: Option<&DictRef>) -> Result<(), Stop> {
        let mut meta_ref = match self.root.get("Metadata") {
            Obj::Ref(r) => Some(r),
            _ => None,
        };
        if self.previous.is_some() {
            let prev = prev.ok_or(Stop::Error("Can't locate trailer dictionary prior to last edit"))?;
            // start from previous size so the xref table doesn't continue
            // to grow if we repeatedly add and delete the Metadata object
            self.next_object = prev.get("Size");
            // don't re-use Meta reference if object was added in a previous update
            meta_ref = meta_ref.filter(|r| object_id(r).is_none_or(|(num, _)| self.is_old(num)));
        } else {
            self.next_object = self.main.get("Size");
        }
        self.meta_ref = meta_ref;
        Ok(())
    }

    /// Is this the number of an object that wasn't added by us?
    fn is_old(&self, id: i64) -> bool {
        (id as f64) < self.next_object.to_sv().to_num()
    }

    /// Reference of the next object, if its generation number is 0.
    fn next_reference(&self) -> PStr {
        [&self.next_object.text()[..], b" 0 R"].concat().into()
    }

    fn count_object(&mut self) {
        self.next_object = Obj::Plain(num::inc(&self.next_object.to_sv()).to_pstr());
    }

    /// Change the Info dictionary. The parameters are the information in the file, this
    /// dictionary if it exists, and the trailer dictionary before the last update.
    fn info(
        &mut self,
        et: &mut ExifTool,
        info: &mut Info,
        dict: Option<DictRef>,
        prev: Option<&DictRef>,
    ) -> Result<(), Stop> {
        // start by finding reference for info object in case it was deleted
        // in a previous edit so we can re-use it here if adding PDF Info
        let trailer = prev.filter(|_| self.previous.is_some()).unwrap_or(&self.main);
        let old_ref = trailer.get("Info").if_true();
        let mut changed = 0;
        // delete entire PDF group if specified
        let dict = dict.filter(|_| {
            let delete = et.w.deletes("PDF");
            if delete {
                info.retain(|tag, _| tag == "XMP"); // remove extracted PDF tags
                et.vprint(0, "  Deleting PDF Info dictionary\n");
                changed += 1;
            }
            !delete
        });
        // create new Info dictionary if necessary
        let dict = dict.unwrap_or_default();
        // must pre-determine Info reference to be used in encryption
        let is_new = old_ref.is_none();
        let info_ref = match old_ref {
            None => self.next_reference(),
            Some(Obj::Ref(r)) => r,
            Some(_) => return Err(Stop::Error("Info dictionary is not an indirect object")),
        };
        self.key = info_ref.clone();
        // must encrypt all values in dictionary if they came from an encrypted stream
        if dict.borrow().need_crypt.is_some() {
            self.crypt_object(&Obj::Dict(dict.clone()));
        }
        changed += self.info_tags(et, info, &dict);
        if changed != 0 {
            et.w.changed += changed;
        } else if self.is_updated(&info_ref) {
            // must still write Info dictionary if it was previously updated
            changed = 1;
        }
        // create new Info dictionary if necessary
        if changed != 0 {
            // increment object count if we used a new object here
            if !dict.keys().is_empty() || dict.borrow().stream.is_some() {
                self.objects.insert(info_ref.clone(), Some(dict)); // save to write later
                self.main.set("Info", Obj::Ref(info_ref)); // add reference to trailer dictionary
                if is_new {
                    self.count_object();
                }
            } else {
                // remove Info from Main (trailer) dictionary
                self.main.remove("Info");
                // write free entry in xref table if Info existed prior to all edits
                if !is_new {
                    self.objects.insert(info_ref, None);
                }
            }
        }
        Ok(())
    }

    /// Rewrite PDF Info tags. Returns the number of changes.
    fn info_tags(&mut self, et: &mut ExifTool, info: &Info, dict: &DictRef) -> i64 {
        let mut changed = 0;
        let mut tags: Vec<_> = et.get_new_tag_info_hash(&[table("PDF::Info")]).into_iter().collect();
        tags.sort_by_cached_key(|(id, _)| id.to_pstr());
        for (id, tag) in tags {
            let (id, name) = (id.to_pstr(), tag.name());
            if self.version >= 2.0 && !tag.flag("PDF2") {
                let msg = [b"Writing PDF:", &name[..], b" is deprecated for PDF 2.0 documents"].concat();
                if et.warn_minor(msg, 2) {
                    continue;
                }
            }
            let Some(nv) = et.get_new_value_hash(&tag, None) else { continue };
            // must check for tag key with copy number
            let old = info.get(&name).filter(|v| v.is_defined());
            let old = old.or_else(|| info.iter().find(|(key, _)| key.starts_with(&name)).map(|(_, v)| v));
            let list = tag.get("List");
            let (mut vals, mut deleted) = (Vec::new(), false);
            if let Some(old) = old.filter(|v| v.is_defined()) {
                let items = old.as_list().map(|l| l.clone()).unwrap_or_else(|| vec![old.clone()]);
                for val in items {
                    if et.is_overwriting(&nv, Some(&val)) > 0 {
                        deleted = true;
                        et.verbose_value(format!("- PDF:{name}"), &val, "");
                        changed += 1;
                    } else {
                        vals.push(val);
                    }
                }
                // don't write this out if we deleted all values
                if vals.is_empty() {
                    dict.remove(&id);
                }
            } else if nv.edit_only.get() {
                continue;
            }
            // decide whether we want to write this tag
            // (native PDF information is always preferred, so don't check IsCreating)
            if !(deleted || list.truthy() || !dict.contains(&id)) {
                continue;
            }
            // add new values to existing ones
            let new = et.get_new_value_list(&nv);
            if !new.is_empty() {
                changed += 1;
                for val in &new {
                    et.verbose_value(format!("+ PDF:{name}"), val, "");
                }
                vals.extend(new);
            }
            if vals.is_empty() {
                // remove this entry from the Info dictionary if no values remain
                dict.remove(&id);
                continue;
            }
            match self.info_value(et, &tag, &list, &vals) {
                Some(val) => {
                    dict.set(id, val);
                    changed += 1;
                }
                None => {
                    et.warn([b"Error converting ", &name[..], b" value"].concat());
                }
            }
        }
        changed
    }

    /// Format value(s) of a tag for writing to PDF file.
    fn info_value(&mut self, et: &mut ExifTool, tag: &TagRef, list: &Sv, vals: &[Sv]) -> Option<Obj> {
        let format = writable(tag).unwrap_or_default();
        let sep = et.options.list_sep.clone();
        let mut encoder = self.encoder();
        let vals: Vec<PStr> = vals.iter().map(Sv::to_pstr).collect();
        Some(if !list.truthy() {
            Obj::Plain(encoder.value(et, vals.first()?, &format)?)
        } else if list.to_pstr() == "array" {
            let vals: Option<Vec<_>> = vals.iter().map(|v| encoder.value(et, v, &format).map(Obj::Plain)).collect();
            Obj::array(vals?)
        } else {
            Obj::Plain(encoder.value(et, &vals.join(&sep[..]).into(), &format)?)
        })
    }

    fn encoder(&mut self) -> Encoder<'_> {
        Encoder {
            crypt: Some((&mut self.pdf.crypt, &self.key)),
            newline: &self.pdf.newline,
            version: self.version,
        }
    }

    /// Encrypt an object in place, and return it. For a dictionary this is done according to
    /// its list of entries to encrypt, which is deleted then.
    ///
    /// @perl Image::ExifTool::PDF::CryptObject
    fn crypt_object(&mut self, obj: &Obj) -> Obj {
        match obj {
            // only literal strings and hex strings are encrypted
            Obj::Plain(s) if matches!(s.first(), Some(b'(' | b'<')) => {
                self.pdf.last_fetched = None; // (reset this just in case)
                let val = self.pdf.read_value(obj);
                // (the line separator of the file isn't used yet)
                let newline = PStr::from_static(b"\n");
                let mut encoder = Encoder { newline: &newline, ..self.encoder() };
                match val {
                    Obj::Plain(s) => return Obj::Plain(encoder.string(s)),
                    other => return other,
                }
            }
            Obj::Dict(dict) => {
                let need_crypt = dict.borrow_mut().need_crypt.take(); // avoid re-re-crypting
                for key in dict.keys() {
                    // re-encrypt necessary objects only (others are still encrypted)
                    // (this is really annoying, but is necessary because objects stored
                    // in encrypted streams are decrypted when extracting, but strings stored
                    // as direct objects are decrypted later since they must be decoded
                    // before being decrypted)
                    let needed = need_crypt.as_ref().is_none_or(|n| {
                        n.get(&key).or_else(|| n.get(&b"*"[..])).copied().unwrap_or(false)
                    });
                    if needed {
                        let val = self.crypt_object(&dict.get(&key));
                        dict.set(key, val);
                    }
                }
            }
            Obj::Array(items) => {
                let new = items.borrow().iter().map(|v| self.crypt_object(v)).collect();
                *items.borrow_mut() = new;
            }
            _ => {}
        }
        obj.clone()
    }

    /// Rewrite XMP.
    fn xmp(&mut self, et: &mut ExifTool, old: Option<PStr>) {
        let mut dir = DirInfo { data_pt: old.clone(), parent: Some("PDF".into()), ..DirInfo::default() };
        let old_changed = et.w.changed;
        let new = et.write_directory(&mut dir, table("XMP::Main"));
        let new = new.unwrap_or_else(|| old.clone().unwrap_or_default());
        // WriteDirectory() will increment CHANGED erroneously if non-existent
        // XMP is deleted as a block -- so check for this
        if !new.truthy() && old.is_none() {
            et.w.changed = old_changed;
            et.vprint(0, "  (XMP not changed -- still empty)\n");
        }
        let old_ref = match self.root.get("Metadata") {
            Obj::Ref(r) => Some(r),
            _ => None,
        };
        // must still write Metadata dictionary if it was previously updated
        let changed = et.w.changed != old_changed || old_ref.as_ref().is_some_and(|r| self.is_updated(r));
        if !changed {
            return;
        }
        if new.truthy() {
            let reference = self.meta_ref.clone().unwrap_or_else(|| {
                // allocate new PDF object
                let reference = self.next_reference();
                self.count_object();
                self.root.set("Metadata", Obj::Ref(reference.clone()));
                self.root_changed();
                reference
            });
            // create the new metadata dictionary to write later
            // (Length is set when it is written)
            let dict = DictRef::new();
            dict.push("Type".into(), Obj::plain("/Metadata"));
            dict.push("Subtype".into(), Obj::plain("/XML"));
            dict.set_stream(new);
            dict.borrow_mut().decrypted = Some(true); // (this will be ignored if EncryptMetadata is false)
            self.objects.insert(reference, Some(dict));
        } else if self.root.flag("Metadata") {
            // free existing metadata object
            if let Some(reference) = old_ref {
                self.objects.insert(reference, None);
            }
            self.root.remove("Metadata");
            self.root_changed();
        }
    }

    /// Replace the Root dictionary.
    fn root_changed(&mut self) {
        if let Obj::Ref(r) = self.main.get("Root") {
            self.objects.insert(r, Some(self.root.clone()));
        }
    }

    /// Add new Root dictionary if necessary.
    fn root(&mut self) -> Result<(), Stop> {
        match self.main.get("Root") {
            // must still write Root dictionary if it was previously updated
            Obj::Ref(reference) => {
                if self.is_updated(&reference) {
                    self.root_changed();
                }
                Ok(())
            }
            // (written with the trailer if it is a part of it)
            root if root.truthy() => Ok(()),
            _ => Err(Stop::Error("Can't find Root dictionary")),
        }
    }

    /// Write new objects.
    fn write_objects(&mut self) {
        for (reference, dict) in std::mem::take(&mut self.objects) {
            let Some((id, mut generation)) = object_id(&reference) else {
                self.failed = true;
                break;
            };
            let Some(dict) = dict else {
                if generation < 65535 {
                    generation += 1;
                }
                // write free entry in xref table
                self.xref.insert(id.into(), XrefEntry { offset: 0, generation, free: true });
                continue;
            };
            let offset = self.tell() + self.newline_len();
            self.xref.insert(id.into(), XrefEntry { offset, generation, free: false });
            self.write_object(format!("{id} {generation} obj"), &dict);
        }
        // add xref entry for head of free-object list
        self.xref.insert(0.into(), XrefEntry { offset: 0, generation: 65535, free: true });
    }

    /// Write an object with the given text at its start.
    fn write_object(&mut self, start: impl Into<PStr>, dict: &DictRef) {
        self.key = start.into(); // (must set for stream encryption)
        let mut text = [&self.pdf.newline[..], &self.key].concat();
        self.format_object(&Obj::Dict(dict.clone()), &mut text);
        text.extend_from_slice(&self.pdf.newline);
        text.extend_from_slice(b"endobj");
        self.write_bytes(text);
    }

    /// Format PDF object. White space is inserted before the object, but none afterward.
    ///
    /// @perl Image::ExifTool::PDF::WriteObject
    fn format_object(&mut self, obj: &Obj, out: &mut Vec<u8>) {
        let newline = self.pdf.newline.clone();
        let dict = match obj {
            Obj::Array(items) => {
                let items = items.borrow();
                out.extend_from_slice(if items.len() > 10 { &newline } else { b" " });
                out.push(b'[');
                for item in items.iter() {
                    self.format_object(item, out);
                }
                out.extend_from_slice(b" ]");
                return;
            }
            Obj::Dict(dict) => dict,
            // string, number, name or object reference
            Obj::Plain(s) | Obj::Ref(s) => {
                out.push(b' ');
                out.extend_from_slice(s);
                return;
            }
            Obj::Undef => {
                // (an item of a list that is an empty dictionary)
                num::warn_undef_var("$_[1]", "print");
                return out.push(b' ');
            }
            Obj::BadRef => return out.push(b' '),
        };
        out.extend_from_slice(&newline);
        out.extend_from_slice(b"<<");
        // prepare object as required if it has a stream
        let has_stream = dict.stream().is_some();
        if has_stream {
            // encrypt stream if necessary (must be done before determining Length)
            if dict.borrow().decrypted == Some(true) {
                self.pdf.crypt.crypt_stream(dict, Some(&self.key));
            }
            // write "Length" entry in dictionary
            let len = dict.borrow().stream.as_ref().map_or(0, |s| s.len());
            dict.push("Length".into(), number(len as i64));
            // delete Filter-related entries since we don't yet write filtered streams
            for key in ["Filter", "DecodeParms", "DL"] {
                dict.remove(key);
            }
        }
        // write tags in original order, adding new ones later alphabetically
        let mut keys = dict.keys();
        keys.sort();
        let mut tags = dict.tags();
        tags.extend(keys);
        let mut written = std::collections::HashSet::new();
        for tag in tags {
            // ignore already-written or missing entries
            let val = dict.get(&tag);
            if val.is_undef() || INTERNAL_TAGS.iter().any(|t| tag == *t) || !written.insert(tag.clone()) {
                continue;
            }
            out.extend_from_slice(&newline);
            out.push(b'/');
            out.extend_from_slice(&tag);
            self.format_object(&val, out);
        }
        out.extend_from_slice(&newline);
        out.extend_from_slice(b">>");
        if has_stream {
            // write object stream
            // (a single 0x0d may not follow 'stream', so use 0x0d+0x0a here to be sure)
            out.extend_from_slice(&newline);
            out.extend_from_slice(b"stream\r\n");
            out.extend_from_slice(&dict.borrow().stream.clone().unwrap_or_default());
            out.extend_from_slice(&newline);
            out.extend_from_slice(b"endstream");
        }
    }

    /// Insert free xref entries from previous exiftool update if applicable, and connect the
    /// linked list of free objects. `free` has the entries if there was a normal table.
    fn add_free_entries(&mut self, free: BTreeMap<i64, XrefEntry>) {
        if self.previous.is_some() {
            // extract free entries from our previous Main xref stream
            // (free entries from Main xref table already captured for us)
            let is_stream = self.main.get("Type").is("/XRef");
            let old = if is_stream { free_entries(&self.pdf.xref) } else { free };
            for (id, entry) in old {
                self.xref.entry(id.into()).or_insert(entry);
            }
        }
        // no need to add free entry for objects added by us
        // in previous edits then freed again
        let size = self.next_object.to_sv().to_num();
        self.xref.retain(|id, entry| !entry.free || id.num < size);
        // connect linked list of free object in our xref table
        let mut prev_free = 0;
        for (id, entry) in self.xref.iter_mut().rev().filter(|(_, entry)| entry.free) {
            entry.offset = prev_free;
            prev_free = id.num as i64;
        }
    }

    /// Must change the ID if it exists: increment first byte since this is an easy change to
    /// make.
    fn change_id(&mut self) {
        let Obj::Array(ids) = self.main.get("ID") else { return };
        let mut ids = ids.borrow_mut();
        let Some(Obj::Plain(id)) = ids.get_mut(1) else { return };
        let mut new = id.to_vec();
        match new[..] {
            [b'<', a, b, ..] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit() => {
                let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0);
                let byte = (digit(a) * 16 + digit(b) + 1) & 0xff;
                new.splice(1..3, format!("{byte:02x}").into_bytes());
            }
            [b'(', c, ..] if !matches!(c, b'\\' | b')' | b'(') => {
                // avoid generating characters that could cause problems
                new[1] = match c.wrapping_add(1) {
                    b'(' | b')' | b'\\' | 0..=8 | 0x0a..=0x1f | 0x7f | 0xff => b'a',
                    c => c,
                };
            }
            _ => {}
        }
        *id = new.into();
    }

    /// Write the xref table as a stream.
    fn write_xref_stream(&mut self) {
        // create entry for the xref stream object itself
        let id = Id::new(&self.next_object.to_sv());
        self.count_object();
        let offset = self.tell() + self.newline_len();
        self.xref.insert(id, XrefEntry { offset, generation: 0, free: false });
        self.main.set("Size", self.next_object.clone());
        // create xref stream and Index entry (switch to 64-bit integer offsets if necessary)
        let is_large = self.xref.values().any(|e| e.offset > 0xffffffff);
        let widths = [1, if is_large { 8 } else { 4 }, 2]; // int8u, int32u/int64u, int16u
        let mut stream = Vec::new();
        for e in self.xref.values() {
            stream.push(u8::from(!e.free));
            let offset = e.offset.to_be_bytes();
            stream.extend_from_slice(if is_large { &offset } else { &offset[4..] });
            stream.extend_from_slice(&(e.generation as u16).to_be_bytes());
        }
        let index = self.sections().into_iter().flat_map(|s| [Obj::Plain(s[0].text.clone()), number(s.len() as i64)]);
        self.main.set("Index", Obj::array(index.collect()));
        self.main.set("W", Obj::array(widths.map(number).to_vec()));
        self.main.set_stream(stream);
        // write the xref stream object (it should NOT be encrypted)
        // (ExifTool uses the last number in the table, even if this is another object)
        let last = self.xref.keys().next_back().map_or(PStr::EMPTY, |last| last.text.clone());
        let main = self.main.clone();
        self.write_object([&last[..], b" 0 obj"].concat(), &main);
    }

    /// Numbers of the objects in the xref table, in groups of contiguous numbers.
    fn sections(&self) -> Vec<Vec<&Id>> {
        let mut sections: Vec<Vec<&Id>> = Vec::new();
        for id in self.xref.keys() {
            match sections.last_mut() {
                Some(s) if s.last().is_some_and(|last| last.num + 1.0 == id.num) => s.push(id),
                _ => sections.push(vec![id]),
            }
        }
        sections
    }

    /// Write new xref table and the trailer dictionary.
    fn write_xref_table(&mut self) {
        let newline = self.pdf.newline.to_string();
        let mut text = format!("{newline}xref{newline}");
        // lines must be exactly 20 bytes, so pad newline if necessary
        let pad = if newline.len() == 1 { " " } else { "" };
        for section in self.sections() {
            // write this (contiguous-numbered object) section of the xref table
            text += &format!("{} {}{newline}", section[0].text, section.len());
            for entry in section.into_iter().filter_map(|id| self.xref.get(id)) {
                let kind = if entry.free { 'f' } else { 'n' };
                text += &format!("{:010} {:05} {kind}{pad}{newline}", entry.offset, entry.generation);
            }
        }
        // write main (trailer) dictionary
        let mut text = text.into_bytes();
        text.extend_from_slice(b"trailer");
        self.format_object(&Obj::Dict(self.main.clone()), &mut text);
        self.write_bytes(text);
    }
}

fn number(n: i64) -> Obj {
    Obj::plain(n.to_string())
}

/// Number of an object in the new cross-reference table. For the table itself this is the old `Size`,
/// which may be something like "1e3" in a file that isn't valid.
struct Id {
    num: f64,
    text: PStr,
}

impl Id {
    fn new(n: &Sv) -> Id {
        Id { num: n.to_num(), text: n.to_pstr() }
    }
}

impl From<i64> for Id {
    fn from(n: i64) -> Id {
        Id { num: n as f64, text: n.to_string().into() }
    }
}

impl Ord for Id {
    fn cmp(&self, other: &Id) -> Ordering {
        self.num.total_cmp(&other.num).then_with(|| self.text.cmp(&other.text))
    }
}

impl PartialOrd for Id {
    fn partial_cmp(&self, other: &Id) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Id {
    fn eq(&self, other: &Id) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Id {}

/// Object and generation number at the start of a reference.
fn object_id(reference: &PStr) -> Option<(i64, i64)> {
    rx!(r"^(\d+) (\d+)").captures(reference).map(|m| (m.int(1), m.int(2)))
}

/// Get free entries from xref stream dictionary that we wrote previously.
///
/// @perl Image::ExifTool::PDF::GetFreeEntries
fn free_entries(xref: &Xref) -> BTreeMap<i64, XrefEntry> {
    let mut free = BTreeMap::new();
    let Some(dict) = xref.newest_stream() else { return free };
    // we write xref stream entries in 'CNn' or 'CNNn' format (with 8-byte 'NN' offset),
    // (ExifTool doesn't find any free entries in the latter by mistake)
    let widths = dict.get("W").items().unwrap_or_default();
    let is_ours = widths.len() == 3 && widths.iter().zip(["1", "4", "2"]).all(|(w, n)| w.is(n));
    let (Some(stream), Some(index)) = (dict.borrow().stream.clone(), dict.get("Index").items()) else { return free };
    if !is_ours {
        return free;
    }
    // scan the table for free objects
    let mut entries = stream.as_chunks::<7>().0.iter();
    for range in index.chunks(2) {
        let [start, count] = range else { break };
        for i in 0..count.int() {
            let Some([kind, a, b, c, d, e, f]) = entries.next() else { break };
            // add entry if object was free
            if *kind == 0 {
                let entry = XrefEntry {
                    offset: u32::from_be_bytes([*a, *b, *c, *d]).into(),
                    generation: u16::from_be_bytes([*e, *f]).into(),
                    free: true,
                };
                free.insert(start.int() + i, entry);
            }
        }
    }
    free
}

/// (All expected values were made with ExifTool.)
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tag::TagInfo;

    #[test]
    fn values() {
        let mut et = ExifTool::new();
        let mut encode = |format: &str, val: &[u8]| {
            let newline = PStr::from_static(b"\r\n");
            let mut encoder = Encoder { crypt: None, newline: &newline, version: 1.1 };
            encoder.value(&mut et, &val.into(), &format.into()).map(|v| v.to_string())
        };
        for (format, val, expected) in [
            ("string", "abc", "(abc)"),
            ("string", "a(b)\\c\td", "(a\\(b\\)\\\\c\td)"),
            ("string", "a\nb", "<610a62>"),
            ("string", "caf\u{e9}", "<feff00630061006600e9>"),
            ("date", "2005:07:11 12:34:56.78-05:30", "(D:20050711123456-05'30')"),
            ("date", "2005:07:11 12:34:56Z", "(D:20050711123456Z)"),
            ("date", "2005:07:11", "(D:20050711)"),
            ("date", "2005:07:11 12:34+01:00", "(D:200507111234+01'00')"),
            ("integer", "12", "12"),
            ("real", "1.5", "1.5"),
        ] {
            assert_eq!(encode(format, val.as_bytes()).as_deref(), Some(expected), "{format} {val}");
        }
        assert_eq!(encode("string", &[1; 41]), Some(format!("<{}\r\n01>", "01".repeat(40))));
        assert_eq!(encode("name", b"a b"), None);
        assert_eq!(encode("other", b"x"), None);
    }

    #[test]
    fn checked_values() {
        let mut et = ExifTool::new();
        let mut check = |format: &str, val: &str| {
            let info = TagInfo::new("Test");
            info.set("Writable", format);
            let mut val = Sv::from(val);
            match check_pdf(&mut et, &info.into_ref(), &mut val) {
                Some(e) => e.to_string(),
                None => val.to_text(),
            }
        };
        assert_eq!(check("string", "x\0"), "x\0");
        assert_eq!(check("date", "2005"), "2005");
        assert_eq!(check("date", "-3"), "Bad date format");
        for val in ["2005", "-3", "+4\n"] {
            assert_eq!(check("integer", val), val);
            assert_eq!(check("real", val), val);
        }
        for val in ["x", ".", "-", "", "a\0"] {
            assert_eq!(check("integer", val), "Not an integer");
            assert_eq!(check("real", val), "Not a real number");
        }
        assert_eq!(check("integer", "1.5"), "Not an integer");
        assert_eq!(check("real", ".5"), ".5");
        assert_eq!(check("real", "1."), "1.");
        for (val, expected) in [("-3", "true"), ("True", "true"), ("F", "false"), ("", "false"), ("0", "false")] {
            assert_eq!(check("boolean", val), expected);
        }
        assert_eq!(check("name", "a b"), "a b");
        assert_eq!(check("name", "a\0"), "Invalid PDF name");
        assert_eq!(check("xx", "1"), "Invalid PDF format 'xx'");
    }
}
