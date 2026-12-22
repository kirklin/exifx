// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `PNG.pm`: PNG images, and the related formats MNG and JNG.
//!
//! These files consist of chunks with names of four letters. There are chunks for some kinds of
//! meta information, and text chunks with a keyword and a value, which may be compressed.
//! ImageMagick stores the directories of other formats as hexadecimal digits in text chunks.
//!
//! The functions of this module are used for writing too. The changed value of a chunk is
//! returned in the entry `OutBuff` of the directory: it stays undefined if the chunk must be
//! copied, and is empty if it must be deleted.

use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::jpeg::{has_header, EXIF_HEADER, XMP_HEADER};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{self, add_tag_to_table, get_tag_table, table, Table};
use crate::engine::tag::{SubDir, TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::sv::ScalarRef;
use crate::perl::zlib;
use crate::perl::{pack, warn, PStr, Sv};
use crate::write::png::{add_chunks, add_iccp, build_text_chunk, chunk_crc, done_dir, hex_encode, profile_name, PngState};
use crate::write::writer::copy_block;
use crate::{pdata, psprintf, rx};
use std::collections::VecDeque;

crate::subs! { "Image::ExifTool::PNG" =>
    Process ProcessPNG = process_png;
    Process ProcessPNG_Compressed = process_compressed;
    Process ProcessPNG_eXIf = process_exif;
    Process ProcessPNG_iTXt = process_international_text;
    Process ProcessPNG_tEXt = process_text;
    Process ProcessProfile = process_profile;
    Val ConvertPNGDate = |et, a| convert_png_date(et, &a[0].to_pstr()).into();
    Val InversePNGDate = |et, a| inverse_png_date(et, &a[0].to_pstr()).into();
    Lang GetLangInfo = get_lang_info;
    Val StandardLangCase = |_, a| standard_lang_case(&a.first().map(Sv::to_pstr).unwrap_or_default()).into();
    Val HexEncode = |_, a| {
        PStr::from(crate::write::png::hex_encode(&a.first().map(Sv::data).unwrap_or_default())).into()
    };
    Val CalculateCRC = |_, a| {
        let number = |i: usize| a.get(i).filter(|v| v.is_defined()).map(Sv::to_int);
        let data = a.first().map(Sv::data).unwrap_or_default();
        let part = data.substr(number(2).unwrap_or(0), number(3).unwrap_or(i64::MAX));
        i64::from(zlib::crc32(&part, number(1).unwrap_or(0) as u32)).into()
    };
}

/// Largest chunk of image data to read into memory.
const CHUNK_SIZE_LIMIT: i64 = 10_000_000;

/// Get standard case for language code (as in the XMP module).
///
/// @perl Image::ExifTool::PNG::StandardLangCase
fn standard_lang_case(lang: &PStr) -> PStr {
    // make 2nd subtag uppercase only if it is 2 letters
    match rx!(r"^([a-z]{2,3}|[xi])(-[a-z]{2})\b(.*)"; "i").captures(lang) {
        Some(m) => [m[1].to_ascii_lowercase(), m[2].to_ascii_uppercase(), m[3].to_ascii_lowercase()].concat().into(),
        None => lang.to_ascii_lowercase().into(),
    }
}

/// Convert date from PNG to EXIF format.
///
/// @perl Image::ExifTool::PNG::ConvertPNGDate
fn convert_png_date(et: &mut ExifTool, val: &PStr) -> PStr {
    // standard format is like "Mon, 1 Jan 2018 12:10:22 EST" (RFC-1123 section 5.2.14)
    let date = rx!(r"(\d+)\s*(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)\s*(\d+)\s+(\d+):(\d{2})(:\d{2})?\s*(\S*)"; "i");
    if let Some(m) = date.captures(val) {
        // boost year to 4 digits if necessary
        let mut year = Sv::Str(m.pstr(3));
        let n = year.to_num();
        if n < 100.0 {
            year = Sv::Int(n as i64 + if n > 70.0 { 1900 } else { 2000 });
        }
        let name = ucfirst(&m[2].to_ascii_lowercase());
        let month = pdata!("PNG.pm/monthNum").lookup(&name).map(|n| n.to_sv());
        let zone = m.pstr(7);
        let zone = if !zone.truthy() {
            Some(PStr::EMPTY)
        } else if let Some(z) = pdata!("PNG.pm/tzConv").lookup(zone.to_ascii_uppercase()) {
            Some(z.to_pstr())
        } else {
            rx!(r"^([-+]\d+):?(\d{2})").captures(&zone).map(|m| [&m[1], b":", &m[2]].concat().into())
            // (otherwise it is a non-standard date)
        };
        if let (Some(month), Some(zone)) = (month, zone) {
            let sec = Some(m.pstr(6)).filter(PStr::truthy).unwrap_or_else(|| ":00".into());
            let (day, hour, min) = (m.pstr(1), m.pstr(4), m.pstr(5));
            return psprintf!("%.4d:%.2d:%.2d %.2d:%.2d%s%s", year, month, day, hour, min, sec, zone);
        }
    }
    if (et.options.strict_date.truthy() && !et.flag("TAGS_FROM_FILE")) || et.options.validate.truthy() {
        et.warn_minor("Non standard PNG date/time format", 1);
    }
    val.clone()
}

/// Convert EXIF date/time to PNG format. Returns `None` with a warning if it isn't valid.
///
/// @perl Image::ExifTool::PNG::InversePNGDate
fn inverse_png_date(et: &mut ExifTool, val: &PStr) -> Option<PStr> {
    if !et.options.strict_date.truthy() {
        return Some(val.clone());
    }
    let date = rx!(r"^(\d{4}):(\d{2}):(\d{2}) (\d{2})(:\d{2})(:\d{2})?(?:\.\d*)?\s*(\S*)");
    let Some(m) = date.captures(val) else { return Some(val.clone()) };
    let number = m.int(2);
    let month = pdata!("PNG.pm/monthNum").iter().find(|(_, n)| n.to_int() == number).map(|(name, _)| name);
    let mut zone = m.pstr(7);
    let valid = zone.is_empty() || rx!(r"^(Z|[-+]\d{2}:?\d{2})").is_match(&zone);
    let Some(month) = month.filter(|_| valid) else {
        warn("Invalid date/time (use YYYY:mm:dd HH:MM:SS[.ss][+/-HH:MM|Z])\n");
        return None;
    };
    if !zone.is_empty() {
        zone = b" ".iter().chain(zone.iter().filter(|b| **b != b':')).copied().collect::<Vec<_>>().into();
    }
    Some([&m[3], b" ", month, b" ", &m[1], b" ", &m[4], &m[5], &m[6], &zone].concat().into())
}

/// Get localized version of a tag, or `None` if there can't be any.
///
/// @perl Image::ExifTool::PNG::GetLangInfo
fn get_lang_info(_: &mut ExifTool, tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    // RFC 3066 specifies '-' as a separator
    let lang: Vec<u8> = lang.iter().map(|b| if *b == b'_' { b'-' } else { *b }).collect();
    // no alternate languages for XMP or raw profile directories
    if tag.is_sub_dir() {
        return None;
    }
    // language code must normalized for use in tag ID
    table::get_lang_info(tag, &standard_lang_case(&lang.into()))
}

fn ucfirst(s: &[u8]) -> PStr {
    let mut s = s.to_vec();
    if let Some(c) = s.first_mut() {
        c.make_ascii_uppercase();
    }
    s.into()
}

// ---- tags and directories -------------------------------------------------------------------

/// How the value of a chunk or of a text entry is stored.
#[derive(Clone, Default)]
struct Coding {
    /// 0 = not compressed, 1 = unknown compression, otherwise compression method + 2.
    compressed: i64,
    /// Character set of the text (text chunks only).
    charset: Option<&'static str>,
    /// Language code.
    lang: Option<PStr>,
}

/// A value while it is being processed.
struct Entry {
    table: Table,
    /// ID of the tag without a language code.
    tag: PStr,
    /// The same with the language code.
    id: PStr,
    val: PStr,
    compressed: i64,
    /// The value was compressed, but isn't any more.
    was_compressed: bool,
    deflate_err: Option<PStr>,
    charset: Option<&'static str>,
    lang: Option<PStr>,
}

/// Found a PNG tag: extract info from subdirectory or decompress data if necessary. The changed
/// value is stored in `out` when writing. Returns 1 on success.
///
/// @perl Image::ExifTool::PNG::FoundPNG
fn found_png(et: &mut ExifTool, table: Table, tag: &PStr, val: Option<PStr>, coding: Coding, out: Option<&ScalarRef>) -> i64 {
    let Some(val) = val else { return 0 };
    let mut e = Entry {
        table,
        tag: tag.clone(),
        id: tag.clone(), // generate tag ID which includes language code
        val,
        compressed: coding.compressed,
        was_compressed: false,
        deflate_err: None,
        charset: coding.charset,
        lang: coding.lang.filter(PStr::truthy),
    };
    if let Some(lang) = &mut e.lang {
        // case of language code must be normalized since they are case insensitive
        *lang = standard_lang_case(lang);
        e.id = [&tag[..], b"-", lang].concat().into();
    }
    let mut info = e.find_tag(et);
    // uncompress data if necessary
    if e.compressed > 1 {
        e.decompress(et, info.as_ref(), out.is_some());
    }
    // translate character encoding if necessary (tEXt/zTXt/iTXt string values only)
    if let Some(charset) = e.charset {
        if e.compressed == 0 && !info.as_ref().is_some_and(|t| t.is_sub_dir()) {
            e.val = et.decode(&e.val, charset);
        }
    }
    // extract information from subdirectory if available
    if let Some(info) = &info {
        let mut processed = false;
        if let Some(sub) = info.sub_dir() {
            match e.directory(et, info, &sub, out) {
                Some(p) => processed = p,
                None => return 1,
            }
        }
        if let Some(out) = out {
            e.write_value(et, info, out);
            e.encode_output(et, info, out);
            return 1;
        }
        if processed {
            return 1;
        }
    } else if let Some(out) = out {
        if et.w.deletes("PNG") && e.table == self::table("PNG::TextualData") {
            // delete all TextualData tags if deleting the PNG group
            *out.borrow_mut() = PStr::EMPTY.into();
            et.w.changed += 1;
            et.verbose_value(format!("- PNG:{tag}"), &e.val.into(), "");
        }
        return 1;
    }
    let info = info.take().unwrap_or_else(|| e.add_tag(et));
    e.store(et, &info);
    1
}

impl Entry {
    fn find_tag(&self, et: &mut ExifTool) -> Option<TagRef> {
        // (some software forgets to capitalize first letter)
        let find = |et: &mut ExifTool, id: &PStr| {
            et.get_tag_info(self.table, id).or_else(|| et.get_tag_info(self.table, ucfirst(id)))
        };
        find(et, &self.id).or_else(|| {
            // create alternate language tag if necessary
            let lang = self.lang.as_ref()?;
            let info = find(et, &self.tag)?;
            get_lang_info(et, &info, lang)
        })
    }

    fn decompress(&mut self, et: &mut ExifTool, info: Option<&TagRef>, is_writing: bool) {
        if self.compressed == 2 {
            // Inflate/Deflate compression
            match zlib::inflate_or_rest(&self.val) {
                Ok(data) => {
                    self.val = data.into();
                    self.compressed = 0;
                    self.was_compressed = true;
                }
                Err(rest) => {
                    self.val = rest.into(); // (inflate has removed what it has read)
                    self.deflate_err = Some(psprintf!("Error inflating %s", &self.tag));
                }
            }
        } else {
            self.compressed -= 2;
            self.deflate_err = Some(psprintf!("Unknown compression method %d for %s", self.compressed, &self.tag));
        }
        if self.compressed != 0 && et.options.verbose.truthy() {
            if let Some(info) = info.filter(|t| t.is_sub_dir()) {
                et.verbose_dir(psprintf!("Unable to decompress %s", info.name()), Some(0), Some(self.val.len() as i64));
            }
        }
        // issue warning if relevant
        if let Some(err) = self.deflate_err.clone().filter(|_| !is_writing) {
            et.warn(err);
        }
    }

    /// Process the directory in this value. Returns whether it was processed, or `None` if
    /// there is nothing else to do.
    fn directory(&mut self, et: &mut ExifTool, info: &TagRef, sub: &SubDir, out: Option<&ScalarRef>) -> Option<bool> {
        let non_standard = info.get("NonStandard");
        if et.options.validate.truthy() && non_standard.truthy() {
            et.warn_minor(psprintf!("Non-standard %s in PNG %s chunk", non_standard.clone(), &self.tag), 1);
        }
        let dir_name = sub.dir_name.clone().filter(PStr::truthy).unwrap_or_else(|| info.name());
        if self.compressed == 0 {
            return self.process(et, info, sub, &dir_name, out);
        }
        if let Some(out) = out {
            let has = |f: &dyn Fn(&str) -> bool| f(&dir_name.to_text()) || (dir_name == "EXIF" && f("IFD0"));
            if has(&|g| et.w.deletes(g)) {
                *out.borrow_mut() = PStr::EMPTY.into();
                et.w.changed += 1;
                et.vprint(0, psprintf!("  Deleting %s chunk", &self.tag));
            } else {
                if has(&|d| et.w.edits_dir(d)) {
                    et.warn(psprintf!("Can't write %s. Requires Compress::Zlib", &dir_name));
                }
                // pretend we did this directory so we don't try to recreate it
                done_dir(et, &dir_name, out, non_standard.truthy());
            }
        }
        Some(false)
    }

    /// The same if the data isn't compressed any more.
    fn process(
        &mut self,
        et: &mut ExifTool,
        info: &TagRef,
        sub: &SubDir,
        dir_name: &PStr,
        out: Option<&ScalarRef>,
    ) -> Option<bool> {
        let len = self.val.len() as i64;
        if et.options.verbose.truthy() && et.indent != "  " {
            if self.was_compressed && et.verbose() > 2 {
                et.verbose_dir(psprintf!("Decompressed %s", info.name()), Some(0), Some(len));
                et.verbose_dump(&self.val, DumpOpts::default());
            }
            // don't indent next directory (since it is really the same data)
            unindent(et);
        }
        let table = sub.tag_table.as_ref().and_then(get_tag_table)?;
        if let Some(out) = out.filter(|_| table.write_proc().is_none()) {
            // nothing more to do if writing and subdirectory is not writable
            if et.w.deletes(dir_name) {
                // non-writable directories may be deleted as a group (eg. SEAL)
                et.vprint(0, psprintf!("  Deleting %s\n", dir_name));
                *out.borrow_mut() = PStr::EMPTY.into();
                et.w.changed += 1;
            }
            return None;
        }
        let mut dir = DirInfo {
            dir_name: Some(dir_name.clone()),
            tag_info: Some(info.clone()),
            ..DirInfo::from_data(self.val.clone())
        };
        dir.set("ReadOnly", 1); // (used only by WriteXMP)
        if let Some(out) = out {
            dir.set("OutBuff", Sv::Ref(out.clone()));
        }
        dir.set("IgnoreProp", sub.get("IgnoreProp")); // (XML hack for meTa chunk)
        // no need to re-decompress if already done
        let is_compressed = |c: &&crate::perl::CodeRef| c.is("Image::ExifTool::PNG::ProcessPNG_Compressed");
        let proc = sub.process_proc.as_ref().filter(|c| !(self.was_compressed && is_compressed(c)));
        let mut processed = false;
        match out {
            // rewrite this directory if necessary (but always process TextualData normally)
            Some(out) if proc.is_none() && table != self::table("PNG::TextualData") => {
                if !et.w.edits_dir(dir_name) {
                    return None;
                }
                let mut new = et.write_directory(&mut dir, table);
                if let Some(data) = new.as_mut().filter(|d| d.truthy() && info.name() == "XMP") {
                    // make sure the XMP is marked as read-only
                    crate::write::xmp::validate_xmp(data, 'r');
                }
                *out.borrow_mut() = new.into();
                done_dir(et, dir_name, out, info.flag("NonStandard"));
            }
            _ => {
                // embedded directories use offsets relative to their own PNG chunk (github453)
                let save = std::mem::take(&mut et.processed);
                processed = et.process_directory_with(&mut dir, table, proc) != 0;
                et.processed = save;
                self.val = dir.data(); // (an invalid header may have been removed)
            }
        }
        self.compressed = 1; // pretend this is compressed since it is binary data
        Some(processed)
    }

    /// Write new value for this tag if necessary.
    fn write_value(&self, et: &mut ExifTool, info: &TagRef, out: &ScalarRef) {
        let writable = info.writable();
        if !writable.as_ref().is_some_and(PStr::truthy)
            && !(self.table.writable().is_some_and(|w| w.truthy()) && writable.is_none() && !info.is_sub_dir())
        {
            return;
        }
        let mut new = None;
        let mut val = Sv::Str(self.val.clone());
        let mut overwriting;
        if et.w.deletes("PNG") {
            // remove this tag now, but keep in ADD_PNG list to add back later
            overwriting = 1;
        } else {
            // remove this from the list of PNG tags to add
            let add = &mut et.state::<PngState>().add;
            add.shift_remove(&TagId::from(&self.id));
            // (also handle case of tEXt tags written with lowercase first letter)
            add.shift_remove(&TagId::from(&ucfirst(&self.id)));
            let nv = et.get_new_value_hash(info, None);
            overwriting = nv.as_ref().map_or(0, |nv| et.is_overwriting(nv, None));
            if let Some(err) = &self.deflate_err {
                new = nv.and_then(|nv| et.get_new_value(&nv));
                // can only write tag now if always overwriting
                if overwriting > 0 {
                    val = "<deflate error>".into();
                } else if overwriting != 0 {
                    overwriting = 0; // can't overwrite
                    et.warn(err.clone());
                }
            } else if let Some(nv) = nv {
                if overwriting < 0 {
                    overwriting = et.is_overwriting(&nv, Some(&val));
                }
                // (must get new value after IsOverwriting() in case it was shifted)
                new = et.get_new_value(&nv);
            }
        }
        if overwriting != 0 {
            *out.borrow_mut() = new.clone().unwrap_or_else(|| PStr::EMPTY.into());
            et.w.changed += 1;
            let name = info.name();
            et.verbose_value(format!("- PNG:{name}"), &val, "");
            if let Some(new) = new {
                et.verbose_value(format!("+ PNG:{name}"), &new, "");
            }
        }
    }

    /// Turn the new value into the contents of a chunk.
    fn encode_output(&self, et: &mut ExifTool, info: &TagRef, out: &ScalarRef) {
        let data = out.borrow().to_pstr();
        if data.is_empty() {
            return;
        }
        let new = if self.charset.is_some() {
            // must be tEXt/zTXt/iTXt if $enc is set
            build_text_chunk(et, &self.tag, info, &data, self.lang.as_ref())
        } else if self.was_compressed {
            // re-compress the output data
            let new = zlib::deflate(&data);
            if self.tag.eq_ignore_ascii_case(b"zxif") {
                // add zXIf header
                [b"\0", &(data.len() as u32).to_be_bytes()[..], &new].concat().into()
            } else {
                new.into()
            }
        } else {
            return;
        };
        *out.borrow_mut() = new.into();
    }

    /// Make a definition for an unknown tag.
    fn add_tag(&self, et: &ExifTool) -> TagRef {
        // remove white space from tag name
        let name = rx!(r"\s+(.)").replace_all(&self.tag, |m| m[1].to_ascii_uppercase().into());
        let info = TagInfo::new(name.unwrap_or_else(|| self.tag.clone()));
        if let Some(lang) = &self.lang {
            info.set_lang_code(lang);
        }
        // make unknown profiles binary data type
        if self.tag.starts_with(b"Raw profile type ") {
            info.set("Binary", 1);
        }
        et.vprint(0, psprintf!("  [adding %s]\n", &self.tag));
        add_tag_to_table(self.table, &self.tag, info, false)
    }

    /// Store this tag information.
    fn store(self, et: &mut ExifTool, info: &TagRef) {
        if et.options.verbose.truthy() {
            // temporarily remove subdirectory so it isn't printed in verbose information
            // since we aren't decoding it anyway;
            let sub = info.sub_dir();
            info.set_sub_dir(None);
            let parms = Parms { table: Some(self.table), data_pt: Some(self.val.clone()), ..Parms::default() };
            et.verbose_info(Some(&TagId::from(&self.tag)), Some(info), &parms);
            info.set_sub_dir(sub.map(|s| SubDir::clone(&s)));
        }
        // set the RawConv dynamically depending on whether this is binary or not
        if self.compressed != 0 && !info.has("ValueConv") {
            info.delete("RawConv");
            et.found_tag(info, Sv::bin(self.val));
        } else {
            et.found_tag(info, self.val);
        }
    }
}

/// `$$et{INDENT} =~ s/..$//`
fn unindent(et: &mut ExifTool) {
    let n = et.indent.len();
    if n >= 2 {
        et.indent.truncate(n - 2);
    }
}

/// `$$dirInfo{OutBuff}`
fn out_buff(dir: &DirInfo) -> Option<ScalarRef> {
    match dir.get("OutBuff") {
        Sv::Ref(r) => Some(r),
        _ => None,
    }
}

/// `split /\0/, $data, 2`: a keyword and the value after it.
fn split_null(data: &PStr) -> (PStr, Option<PStr>) {
    match data.iter().position(|b| *b == 0) {
        Some(i) => (data.slice(..i), Some(data.slice(i + 1..))),
        None => (data.clone(), None),
    }
}

/// Process encoded PNG profile information.
///
/// @perl Image::ExifTool::PNG::ProcessProfile
fn process_profile(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let Some(info) = dir.tag_info.clone() else { return 0 };
    let out = out_buff(dir);
    let tag_name = info.name();

    // ImageMagick 5.3.6 writes profiles with the following headers:
    // "\nICC Profile\n", "\nIPTC profile\n", "\n\xaa\x01{generic prof\n"
    // and "\ngeneric profile\n"
    let data = dir.data();
    let Some(m) = rx!(r"^\n(.*?)\n\s*(\d+)\n(.*)"; "s").captures(&data) else { return 0 };
    let (profile_type, len) = (m.pstr(1), m.pstr(2));
    // data is encoded in hex, so change back to binary
    let buff = pack::pack("H*", &[split_words(&m[3]).concat().into()]);
    let actual_len = buff.len();
    if len != actual_len.to_string() {
        et.warn(format!("{tag_name} is wrong size (should be {len} bytes but is {actual_len})"));
    }
    if et.options.verbose.truthy() {
        if et.verbose() > 2 {
            et.verbose_dir(psprintf!("Decoded %s", &tag_name), Some(0), Some(actual_len as i64));
            et.verbose_dump(&buff, DumpOpts::default());
        }
        // don't indent next directory (since it is really the same data)
        unindent(et);
    }
    let mut new = DirInfo {
        parent: Some("PNG".into()),
        base: Some(0),
        out_file: out.as_ref().map(|_| OutFile::mem()),
        ..DirInfo::from_data(buff)
    };
    et.processed.clear(); // reset processed directory offsets
    let old_changed = et.w.changed;
    let Some((processed, result)) = profile_directory(et, &mut new, tags, &info, &profile_type, out.is_some()) else {
        return 1;
    };
    if let Some(out) = out {
        let done = |et: &mut ExifTool, dir: &str, data: Option<PStr>| {
            *out.borrow_mut() = data.into();
            done_dir(et, dir, &out, info.flag("NonStandard"));
        };
        match result {
            Written::Directory(name, data) => done(et, &name.to_text(), data),
            Written::Deleted => {
                *out.borrow_mut() = PStr::EMPTY.into();
                return 1;
            }
            Written::Nothing => {}
        }
        let data = out.borrow().clone().defined().map(|d| d.to_pstr()).filter(|d| !d.is_empty());
        if let Some(data) = data {
            *out.borrow_mut() = if et.w.changed != old_changed {
                let header = psprintf!("\n%s\n%8d\n", profile_type, data.len());
                // hex encode the data
                PStr::from([&header[..], &hex_encode(&data)].concat()).into()
            } else {
                Sv::Undef
            };
        }
    }
    processed
}

/// Result of writing a profile.
enum Written {
    /// Name of the directory, and its new data.
    Directory(PStr, Option<PStr>),
    Deleted,
    Nothing,
}

/// Process the directory in a profile. Returns `None` if it isn't being edited.
fn profile_directory(
    et: &mut ExifTool,
    dir: &mut DirInfo,
    tags: Table,
    info: &TagRef,
    profile_type: &PStr,
    is_writing: bool,
) -> Option<(i64, Written)> {
    let buff = dir.data();
    let tag_name = info.name();
    let write_tiff = find_code("Image::ExifTool::WriteTIFF");
    let deletes_exif = et.w.deletes("EXIF") || et.w.deletes("IFD0");
    let is_exif = tags == table("Exif::Main");
    let mut skip = |header: &[u8]| {
        dir.dir_start = Some(header.len() as i64);
        dir.dir_len = Some(buff.len() as i64 - header.len() as i64);
    };
    let mut processed = 0;
    let mut written = Written::Nothing;
    if !is_exif {
        // this is unfortunate, but the "IPTC" profile may be stored as either
        // IPTC IIM or a Photoshop IRB resource, so we must test for this
        let is_iptc = tag_name == "IPTC_Profile" && buff.starts_with(b"\x1c");
        let tags = if is_iptc { table("IPTC::Main") } else { tags };
        // process non-EXIF and non-APP1 profile as-is
        if is_writing {
            // no need to rewrite this if not editing tags in this directory
            let name = match tag_name.strip_suffix(b"_Profile") {
                Some(name) if !tag_name.starts_with(b"ICC") => name.into(),
                _ => tag_name,
            };
            if !et.w.edits_dir(&name) {
                return None;
            }
            written = Written::Directory(name, et.write_directory(dir, tags));
        } else {
            processed = et.process_directory(dir, tags);
        }
    } else if has_header(&buff, EXIF_HEADER) {
        // APP1 EXIF information
        if is_writing && !et.w.edits_dir("IFD0") {
            return None;
        }
        skip(EXIF_HEADER);
        if !is_writing {
            processed = et.process_tiff(dir, None);
        } else if deletes_exif {
            // delete non-standard EXIF if recreating from scratch
            et.vprint(0, "  Deleting non-standard APP1 EXIF information");
            written = Written::Deleted;
        } else {
            let new = et.write_directory_with(dir, tags, Some(&write_tiff));
            let new = new.map(|d| if d.truthy() { [EXIF_HEADER, &d].concat().into() } else { d });
            written = Written::Directory("IFD0".into(), new);
        }
    } else if has_header(&buff, XMP_HEADER) {
        // APP1 XMP information
        skip(XMP_HEADER);
        if !is_writing {
            processed = et.process_directory(dir, table("XMP::Main"));
        } else if !et.w.edits_dir("XMP") {
            return None;
        } else {
            let new = et.write_directory(dir, table("XMP::Main"));
            let new = new.map(|d| if d.truthy() { [XMP_HEADER, &d].concat().into() } else { d });
            written = Written::Directory("XMP".into(), new);
        }
    } else if buff.starts_with(b"MM\0\x2a") || buff.starts_with(b"II\x2a\0") {
        // TIFF information
        if is_writing && !et.w.edits_dir("IFD0") {
            return None;
        }
        if !is_writing {
            processed = et.process_tiff(dir, None);
        } else if deletes_exif {
            // delete non-standard EXIF if recreating from scratch
            et.vprint(0, "  Deleting non-standard EXIF/TIFF information");
            written = Written::Deleted;
        } else {
            written = Written::Directory("IFD0".into(), et.write_directory_with(dir, tags, Some(&write_tiff)));
        }
    } else {
        let name: Vec<u8> =
            profile_type.iter().map(|b| if matches!(b, 0..=0x1f | 0x7f..=0xff) { b'.' } else { *b }).collect();
        et.warn(psprintf!("Unknown raw profile '%s'", PStr::from(name)));
    }
    Some((processed, written))
}

/// Process PNG compressed zTXt or iCCP chunk.
///
/// @perl Image::ExifTool::PNG::ProcessPNG_Compressed
fn process_compressed(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let (tag, Some(val)) = split_null(&dir.data()) else { return 0 };
    // set compressed to 2 + compression method to decompress the data
    let method = val.slice(..val.len().min(1));
    let compressed = 2 + method.first().map_or(0, |m| *m as i64);
    let val = (!val.is_empty()).then(|| val.slice(1..)); // remove compression method byte
    let out = out_buff(dir);
    // use the PNG chunk tag instead of the embedded tag name for iCCP chunks
    if !dir.tag_info.as_ref().is_some_and(|t| t.name() == "ICC_Profile") {
        let coding = Coding { compressed, charset: Some("Latin"), lang: None };
        return found_png(et, tags, &tag, val, coding, out.as_ref());
    }
    et.verbose_dir("iCCP", None, None);
    let main = table("PNG::Main");
    if !tag.is_empty() && out.is_none() {
        found_png(et, main, &"iCCP-name".into(), Some(tag.clone()), Coding::default(), None);
    }
    let coding = Coding { compressed, ..Coding::default() };
    let success = found_png(et, main, &"iCCP".into(), val, coding, out.as_ref());
    if let Some(out) = out {
        let data = out.borrow().to_pstr();
        if data.truthy() {
            let mut name = tag;
            if let Some(new) = profile_name(et) {
                et.verbose_value("+ PNG:ProfileName", &Sv::from(&new), "");
                name = new;
            }
            *out.borrow_mut() = PStr::from([&name[..], b"\0", &method, &data].concat()).into();
        }
    }
    success
}

/// The text chunks aren't indented, because there is one more directory (`tEXt` in `PNG`).
fn unindent_text(et: &mut ExifTool) {
    if et.options.verbose.truthy() {
        let n = et.indent.len().saturating_sub(2);
        et.indent.truncate(n);
    }
}

/// Process PNG tEXt chunk.
///
/// @perl Image::ExifTool::PNG::ProcessPNG_tEXt
fn process_text(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let (tag, val) = split_null(&dir.data());
    unindent_text(et);
    let coding = Coding { charset: Some("Latin"), ..Coding::default() };
    found_png(et, tags, &tag, val, coding, out_buff(dir).as_ref())
}

/// Process PNG iTXt chunk.
///
/// @perl Image::ExifTool::PNG::ProcessPNG_iTXt
fn process_international_text(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let (tag, Some(data)) = split_null(&dir.data()) else { return 0 };
    if data.len() < 4 {
        return 0;
    }
    let (lang, rest) = split_null(&data.slice(2..));
    // (the keyword is translated too, but this isn't used)
    let val = rest.and_then(|r| split_null(&r).1);
    // set compressed flag so we will decompress it in FoundPNG()
    let compressed = if data[0] != 0 { 2 + data[1] as i64 } else { 0 };
    unindent_text(et);
    let coding = Coding { compressed, charset: Some("UTF8"), lang: Some(lang) };
    found_png(et, tags, &tag, val, coding, out_buff(dir).as_ref())
}

/// Process PNG eXIf/zXIf chunk.
///
/// @perl Image::ExifTool::PNG::ProcessPNG_eXIf
fn process_exif(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let out = out_buff(dir);
    let Some(info) = dir.tag_info.clone() else { return 0 };
    let tag = info.id().to_pstr();
    let delete = out.is_some() && (et.w.deletes("EXIF") || et.w.deletes("IFD0"));
    if dir.data().starts_with(b"Exif\0\0") {
        et.warn("Improper \"Exif00\" header in EXIF chunk");
        let data = dir.data().slice(6..);
        dir.data_len = Some(data.len() as i64);
        dir.dir_len = dir.dir_len.map(|n| if n != 0 { n - 6 } else { n });
        dir.data_pt = Some(data);
    }
    let data = dir.data();
    let deleted = |et: &mut ExifTool, message: &str| {
        et.vprint(0, format!("  Deleting {message}{tag} chunk"));
        if let Some(out) = &out {
            *out.borrow_mut() = PStr::EMPTY.into();
        }
        et.w.changed += 1;
        1
    };
    if data.first() == Some(&0) {
        // this is compressed EXIF: go around again to uncompress the data
        let coding = Coding { compressed: 2, ..Coding::default() };
        let val = data.slice(data.len().min(5)..);
        return found_png(et, table("PNG::Main"), &tag, Some(val), coding, out.as_ref());
    }
    if !data.starts_with(b"II") && !data.starts_with(b"MM") {
        if delete {
            return deleted(et, "invalid ");
        }
        et.warn(format!("Invalid {tag} chunk"));
        return 0;
    }
    let Some(out) = &out else { return et.process_tiff(dir, None) };
    // (zxIf was not adopted)
    if delete && tag.eq_ignore_ascii_case(b"zxif") {
        return deleted(et, "");
    }
    if et.w.edits_dir("IFD0") {
        let new = et.write_directory_with(dir, tags, Some(&find_code("Image::ExifTool::WriteTIFF")));
        *out.borrow_mut() = new.into();
        done_dir(et, "IFD0", out, info.flag("NonStandard"));
    }
    1
}

// ---- files ---------------------------------------------------------------------------------

/// State while going through the chunks of a file.
struct Png {
    raf: Raf,
    out: Option<OutFile>,
    write_error: bool,
    /// PNG, MNG or JNG.
    file_type: PStr,
    header_chunk: PStr,
    end_chunk: PStr,
    main: Table,
    mng: Option<Table>,
    /// Name of the chunk with image data being read (empty for other chunks), number of these
    /// chunks in a row, and their size.
    data_chunk: PStr,
    data_count: i64,
    data_bytes: i64,
    was_header: bool,
    was_end: bool,
    /// Last chunk with image data.
    was_data: Option<PStr>,
    was_trailer: bool,
    /// Positions of text chunks after the image data, and where to go on after moving them.
    text_offsets: VecDeque<i64>,
    /// Are these chunks being moved? This is false if they can't be moved any more.
    move_text: Option<bool>,
}

/// A chunk as it is in the file.
struct Chunk {
    name: PStr,
    len: i64,
    /// Size and name.
    header: PStr,
    data: PStr,
    crc: PStr,
}

fn is_data_chunk(name: &PStr) -> bool {
    pdata!("PNG.pm/isDatChunk").contains(name)
}

fn is_text_chunk(name: &PStr) -> bool {
    pdata!("PNG.pm/isTxtChunk").contains(name)
}

/// Chunks that we shouldn't move other chunks across.
fn is_barrier(name: &PStr) -> bool {
    pdata!("PNG.pm/noLeapFrog").contains(name)
}

/// Size and name of a chunk.
fn parse_header(header: &PStr) -> (i64, PStr) {
    (crate::engine::binary::be32(header, 0), header.slice(4..8))
}

/// Extract meta information from a PNG image, or write it. Returns 0 if this isn't a valid PNG
/// image, or -1 on write error.
///
/// @perl Image::ExifTool::PNG::ProcessPNG
fn process_png(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check to be sure this is a valid PNG/MNG/JNG image
    let Some(sig) = raf.read_exact(8) else { return 0 };
    let Some(types) = pdata!("PNG.pm/pngLookup").lookup(&sig) else { return 0 };
    let name = |i| types.at(i).map(|n| n.to_pstr()).unwrap_or_default();
    let mut png = Png {
        raf,
        out: dir.out_file.clone(),
        write_error: false,
        file_type: name(0),
        header_chunk: name(1),
        end_chunk: name(2),
        main: table("PNG::Main"),
        mng: None,
        data_chunk: PStr::EMPTY,
        data_count: 0,
        data_bytes: 0,
        was_header: false,
        was_end: false,
        was_data: None,
        was_trailer: false,
        text_offsets: VecDeque::new(),
        move_text: None,
    };
    if png.out.is_some() {
        png.write(&[&sig]);
        // can only add tags in Main and TextualData tables
        let add = et.get_new_tag_info_hash(&[table("PNG::Main"), table("PNG::TextualData")]);
        *et.state::<PngState>() = PngState { add, text_chunk: None };
        // initialize with same directories, with PNG tags taking priority
        if let Some(map) = pdata!("PNG.pm/pngMap").to_sv().as_hash() {
            et.init_write_dirs_map(&map, Some("PNG"), None);
        }
    } else if et.options.fast_scan.truthy() {
        // disable buffering in FastScan mode
        png.raf.set_no_buffer(true);
    }
    et.set_file_type_to(Some(&png.file_type.to_text()), None, None); // set the FileType tag
    crate::engine::binary::set_order(crate::engine::binary::Order::Big); // PNG files are big-endian
    if png.file_type != "PNG" {
        png.mng = Some(table("MNG::Main"));
    }
    // scan ahead to find offsets of all text chunks after IDAT
    if png.out.is_some() && !png.find_text() {
        et.error("Error seeking in file");
        return -1;
    }
    // process the PNG/MNG/JNG chunks
    while png.next_chunk(et).is_some() {}
    et.set_group1 = None;
    // read Samsung trailer if it exists
    if png.was_trailer && png.out.is_none() && png.raf.seek(-8, 2) {
        let end = png.raf.read(8);
        // (have only seen SEFT type)
        if rx!(r"\0\0(QDIOBS|SEFT)$").is_match(&end) {
            let mut dir = DirInfo { dir_name: Some("Samsung".into()), ..DirInfo::from_raf(&png.raf) };
            table::require("Image::ExifTool::Samsung");
            crate::formats::samsung::process_samsung(et, &mut dir);
        }
    }
    if png.out.is_some() && (png.write_error || !png.was_end) {
        return -1;
    }
    1 // this was a valid PNG/MNG/JNG image
}

impl Png {
    fn write(&mut self, data: &[&[u8]]) {
        if let Some(out) = &self.out {
            if !data.iter().all(|d| out.write(d)) {
                self.write_error = true;
            }
        }
    }

    fn print(&self, et: &ExifTool, text: impl AsRef<[u8]>) {
        et.options.text_out.write(text.as_ref());
    }

    /// Find text chunks after the image data. Returns false if the file isn't seekable.
    fn find_text(&mut self) -> bool {
        let mut was_data = false;
        while let Some(header) = self.raf.read_exact(8) {
            let (len, name) = parse_header(&header);
            if len > 0x7fff_ffff {
                break;
            }
            if was_data {
                if is_barrier(&name) {
                    break; // (don't move text across these chunks)
                }
                if is_text_chunk(&name) {
                    self.text_offsets.push_back(self.raf.tell() - 8);
                }
            } else if is_data_chunk(&name) {
                was_data = true;
            }
            // skip chunk data
            if !self.raf.seek(len + 4, 1) {
                break;
            }
        }
        self.raf.seek(8, 0)
    }

    /// Process one chunk. Returns `None` after the last one.
    fn next_chunk(&mut self, et: &mut ExifTool) -> Option<()> {
        if self.move_text == Some(true) {
            // read text chunks that were found after IDAT so we can write them before
            let pos = self.text_offsets.pop_front().unwrap_or(0);
            if !self.raf.seek(pos, 0) {
                et.error("Seek error");
                return None;
            }
            // (this is the IDAT offset if @txtOffset is now empty)
            if self.text_offsets.is_empty() {
                self.move_text = None;
            }
        }
        let header = self.read_header(et)?;
        let (len, name) = parse_header(&header);
        if len > 0x7fff_ffff {
            if !self.was_end {
                et.warn(format!("Invalid {} chunk size", self.file_type));
            }
            return None;
        }
        self.start_chunk(et, &name, len);
        if self.out.is_some() && (is_data_chunk(&name) || name == self.end_chunk) && !self.text_offsets.is_empty() {
            // continue processing here after we move the text chunks from after IDAT
            self.text_offsets.push_back(self.raf.tell() - 8);
            self.move_text = Some(true); // process text chunks now
            return Some(());
        }
        if is_data_chunk(&name) {
            let fast = et.options.fast_scan.clone();
            if fast.to_num() >= 2.0 {
                et.vprint(0, psprintf!("End processing at %s chunk due to FastScan=%s setting", &name, fast));
                return None;
            }
            self.data_chunk = name.clone();
            self.data_count += 1;
            self.data_bytes += len;
            self.was_data = Some(name.clone());
        } else {
            self.data_chunk = PStr::EMPTY;
        }
        if let Some(out) = self.out.clone() {
            // add text chunks (including XMP) before any data chunk end chunk
            if !self.data_chunk.is_empty() || name == self.end_chunk {
                // write iCCP chunk now if requested because AddChunks will try
                // to add it as a text profile chunk if this isn't successful
                // (ie. if Compress::Zlib wasn't available)
                add_iccp(et, &out);
                self.write_error |= !add_chunks(et, &out, None); // add all text chunks
                self.write_error |= !add_chunks(et, &out, Some("IFD0")); // and eXIf chunk
            } else if name == "PLTE" {
                // iCCP chunk must come before PLTE (and IDAT, handled above)
                // (ignore errors -- will add later as text profile if this fails)
                add_iccp(et, &out);
            }
        }
        if name == self.end_chunk {
            return self.finish_image(et, &header);
        }
        if !self.data_chunk.is_empty() {
            if self.copy_data(et, &header, len)? {
                return Some(());
            }
        } else if let Some(data) = self.was_data.clone().filter(|_| is_text_chunk(&name)) {
            let message = if self.out.is_none() {
                "may be ignored by some readers"
            } else if self.move_text.is_some() {
                // $doTxt == 0 if we crossed a noLeapFrog chunk
                "can't be moved" // (but could be deleted then added back again)
            } else {
                "fixed"
            };
            let file_type = et.str("FileType");
            et.warn_minor(format!("Text/EXIF chunk(s) found after {file_type} {data} ({message})"), 1);
        }
        // read chunk data and CRC
        let Some((data, crc)) = self.raf.read_exact(len).and_then(|d| Some((d, self.raf.read_exact(4)?))) else {
            if !self.was_end {
                et.warn(format!("Corrupted {} image", self.file_type));
            }
            return None;
        };
        let chunk = Chunk { name, len, header, data, crc };
        if self.check_chunk(et, &chunk) {
            self.process_chunk(et, chunk);
        }
        Some(())
    }

    /// Read size and name of the next chunk.
    fn read_header(&mut self, et: &mut ExifTool) -> Option<PStr> {
        let header = self.raf.read(8);
        if self.was_end {
            if header.is_empty() {
                return None; // stop now if normal end of PNG
            }
            et.warn_minor(format!("Trailer data after {} {} chunk", self.file_type, self.end_chunk), 1);
            self.was_trailer = true;
            if header.len() < 8 {
                return None;
            }
            et.set_group1 = Some("Trailer".into());
        } else if header.len() != 8 {
            et.warn(format!("Truncated {} image", self.file_type));
            return None;
        }
        Some(header)
    }

    /// Print information about the chunks before this one, and check the first one.
    fn start_chunk(&mut self, et: &mut ExifTool, name: &PStr, len: i64) {
        if et.options.verbose.truthy() {
            if self.move_text == Some(true) {
                self.print(et, psprintf!("  Moving %s from after IDAT (%d bytes)\n", name, len));
            }
            // don't dump image data chunks in verbose mode (only give count instead)
            if self.data_count != 0 && *name != self.data_chunk {
                let s = if self.data_count > 1 { "s" } else { "" };
                let (chunk, count, bytes) = (&self.data_chunk, self.data_count, self.data_bytes);
                self.print(et, format!("{} {chunk} ({count} chunk{s}, total {bytes} bytes)\n", self.file_type));
                if et.image_hash.is_some() {
                    self.print(et, format!("{}(ImageDataHash: {bytes} bytes of {chunk} data)\n", et.indent));
                }
                self.data_count = 0;
                self.data_bytes = 0;
            }
        }
        if !self.was_header {
            if *name == self.header_chunk {
                self.was_header = true;
            } else if self.header_chunk == "IHDR" && *name == "CgBI" {
                et.warn("Non-standard PNG image (Apple iPhone format)");
            } else {
                et.warn(format!("{} image did not start with {}", self.file_type, self.header_chunk));
            }
        }
    }

    /// Process the last chunk of the image, and copy the trailer when writing.
    fn finish_image(&mut self, et: &mut ExifTool, header: &PStr) -> Option<()> {
        let (file_type, name) = (self.file_type.clone(), self.end_chunk.clone());
        // read CRC
        let Some(crc) = self.raf.read_exact(4) else {
            if !self.was_end {
                et.warn(format!("Truncated {file_type} {name} chunk"));
            }
            return None;
        };
        let verbose = et.options.verbose.truthy();
        if verbose {
            self.print(et, format!("{file_type} {name} (end of image)\n"));
        }
        self.was_end = true;
        if self.out.is_none() {
            return Some(());
        }
        // write the IEND/MEND chunk with CRC
        self.write(&[header, &crc]);
        if et.w.deletes("Trailer") {
            if !self.raf.read(1).is_empty() {
                if verbose {
                    self.print(et, "  Deleting PNG trailer\n");
                }
                et.w.changed += 1;
            }
        } else {
            // copy over any existing trailer data
            let mut total = 0;
            loop {
                let data = self.raf.read(65536);
                if data.is_empty() {
                    break;
                }
                total += data.len();
                self.write(&[&data]);
            }
            if total != 0 && verbose {
                self.print(et, format!("  Copying PNG trailer ({total} bytes)\n"));
            }
        }
        None
    }

    /// Copy or skip image data if possible. Returns false if the chunk must be read, and
    /// `None` if there is an error.
    fn copy_data(&mut self, et: &mut ExifTool, header: &PStr, len: i64) -> Option<bool> {
        if let Some(out) = self.out.clone() {
            // avoid loading very large data chunks into memory
            if len <= CHUNK_SIZE_LIMIT {
                return Some(false);
            }
            self.write(&[header]);
            if copy_block(&self.raf, &out, len + 4).is_err() {
                et.error(format!("Error copying {}", self.data_chunk));
            }
            return Some(true);
        }
        // skip over data chunks if possible/necessary
        if et.options.validate.truthy() && len <= CHUNK_SIZE_LIMIT {
            return Some(false);
        }
        if et.image_hash.is_some() {
            et.image_data_hash(&self.raf, Some(len), None, false);
            if self.raf.read_exact(4).is_none() {
                et.warn("Truncated data");
                return None;
            }
        } else if !self.raf.seek(len + 4, 1) {
            et.warn("Seek error");
            return None;
        }
        Some(true)
    }

    /// Check the CRC if necessary. Returns false if the chunk needs no further processing.
    fn check_chunk(&mut self, et: &mut ExifTool, chunk: &Chunk) -> bool {
        let is_data = !self.data_chunk.is_empty();
        if let Some(hash) = et.image_hash.as_mut().filter(|_| is_data) {
            hash.add(&chunk.data); // add to hash if necessary
        }
        let verbose = et.options.verbose.truthy();
        let is_writing = self.out.is_some();
        if !verbose && !et.options.validate.truthy() && !(is_writing && !et.options.fast_scan.truthy()) {
            return true;
        }
        // check CRC when in verbose mode (since we don't care about speed)
        if chunk_crc(&[&chunk.name, &chunk.data]) != chunk.crc[..] {
            let message = psprintf!("Bad CRC for %s chunk", &chunk.name);
            if is_writing {
                et.error_minor(message, true);
            } else {
                et.warn(message);
            }
        }
        if is_data {
            self.write(&[&chunk.header, &chunk.data, &chunk.crc]);
            return false;
        }
        // just skip over any text chunk found after IDAT
        if is_writing && self.was_data.is_some() {
            if is_text_chunk(&chunk.name) && self.move_text.is_none() {
                if et.w.force_write.contains(&b"PNG"[..]) {
                    et.w.changed += 1;
                }
                if verbose {
                    self.print(et, format!("  Deleting {} that was moved ({} bytes)\n", chunk.name, chunk.len));
                }
                return false;
            }
            // done moving text if we hit one of these chunks
            if is_barrier(&chunk.name) {
                self.move_text = Some(false);
            }
        }
        if verbose {
            self.print(et, psprintf!("%s %s (%d bytes):\n", &self.file_type, &chunk.name, chunk.len));
            let addr = self.raf.tell() - chunk.len - 4;
            et.verbose_dump(&chunk.data, DumpOpts { addr: Some(addr), ..DumpOpts::default() });
        }
        true
    }

    /// Extract the information from a chunk, or change it.
    fn process_chunk(&mut self, et: &mut ExifTool, chunk: Chunk) {
        let mut name = chunk.name.clone();
        let is_writing = self.out.is_some();
        // translate case of chunk names that have changed since the first implementation
        let standard = pdata!("Image::ExifTool::PNG::stdCase").lookup(name.to_ascii_lowercase());
        if let Some(standard) = standard.filter(|_| !self.main.contains(&name)).map(|n| n.to_pstr()) {
            if is_writing && et.w.edits_dir("IFD0") {
                et.warn_minor(psprintf!("Changed %s chunk to %s", &name, &standard), 1);
                et.w.changed += 1;
            } else {
                et.warn_minor(psprintf!("%s chunk should be %s", &name, &standard), 1);
            }
            name = standard;
        }
        // only extract information from chunks in our tables
        let out = is_writing.then(ScalarRef::default);
        let tables = [Some(self.main), self.mng];
        if let Some(table) = tables.into_iter().flatten().find(|t| t.contains(&name)) {
            found_png(et, table, &name, Some(chunk.data.clone()), Coding::default(), out.as_ref());
        }
        let Some(out) = out else { return };
        let Some(data) = out.take().defined().map(|d| d.to_pstr()) else {
            self.write(&[&chunk.header, &chunk.data, &chunk.crc]);
            return;
        };
        if data.is_empty() {
            return; // empty if we deleted the information
        }
        // change chunk type if necessary
        if let Some(t) = et.state::<PngState>().text_chunk.take() {
            name = t.into();
        }
        let len = (data.len() as u32).to_be_bytes();
        self.write(&[&len, &name, &data, &chunk_crc(&[&name, &data])]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::collect_warnings;

    /// Results of ConvertPNGDate in Perl.
    #[test]
    fn dates() {
        let mut et = ExifTool::new();
        for (val, expected) in [
            ("Mon, 1 Jan 2018 12:10:22 EST", "2018:01:01 12:10:22-05:00"),
            ("1 Jan 18 1:10", "2018:01:01 01:10:00"),
            ("11 dec 71 11:10:22 +0530", "1971:12:11 11:10:22+05:30"),
            ("2018-01-01", "2018-01-01"),
            ("3Feb2001 1:02:03 X9", "3Feb2001 1:02:03 X9"),
            ("31 Dec 1999 23:59:59 -5:00", "1999:12:31 23:59:59-5:00"),
            ("1 Jan 99999999999999999999 1:02 z", "-0001:01:01 01:02:00+00:00"),
            ("x 1 JAN 2018 12:10:22 gmt and more", "2018:01:01 12:10:22+00:00"),
            ("1 Jan 2018 12:10:22 -10:3", "1 Jan 2018 12:10:22 -10:3"),
            ("1 May 5 1:00:00", "2005:05:01 01:00:00"),
        ] {
            assert_eq!(convert_png_date(&mut et, &val.into()).to_text(), expected, "{val}");
        }
        assert!(et.raw_value("Warning").is_undef());
        et.options.strict_date = Sv::Int(1);
        convert_png_date(&mut et, &"junk".into());
        assert_eq!(et.raw_value("Warning").to_text(), "[minor] Non standard PNG date/time format");
    }

    /// Results of InversePNGDate in Perl with the option StrictDate.
    #[test]
    fn inverse_dates() {
        let mut et = ExifTool::new();
        assert_eq!(inverse_png_date(&mut et, &"2018:13:02 03:04:05".into()).unwrap(), "2018:13:02 03:04:05");
        et.options.strict_date = Sv::Int(1);
        for (val, expected) in [
            ("2018:01:02 03:04:05", Some("02 Jan 2018 03:04:05")),
            ("2018:01:02 03:04:05.123+05:30", Some("02 Jan 2018 03:04:05 +0530")),
            ("2018:01:02 03:04Z", Some("02 Jan 2018 03:04 Z")),
            ("2018:13:02 03:04:05", None),
            ("2018:01:02 03:04:05 EST", None),
            ("junk", Some("junk")),
            ("2018:01:02 03:04:05-0500 x", Some("02 Jan 2018 03:04:05 -0500")),
            ("2018:02:30 03:04:05Zulu", Some("30 Feb 2018 03:04:05 Zulu")),
        ] {
            let (date, warnings) = collect_warnings(|| inverse_png_date(&mut et, &val.into()));
            assert_eq!(date.map(|d| d.to_text().into_owned()).as_deref(), expected, "{val}");
            assert_eq!(warnings.len(), usize::from(expected.is_none()), "{val}");
        }
    }

    /// Results of StandardLangCase in Perl.
    #[test]
    fn language_codes() {
        for (code, expected) in [
            ("en", "en"),
            ("EN-us", "en-US"),
            ("en-US-x", "en-US-x"),
            ("x-default", "x-default"),
            ("I-klingon", "i-klingon"),
            ("de_DE", "de_de"),
            ("zh-hans-cn", "zh-hans-cn"),
            ("EN-GB-oxendict", "en-GB-oxendict"),
            ("x-ab-CD", "x-AB-cd"),
        ] {
            assert_eq!(standard_lang_case(&code.into()), expected, "{code}");
        }
    }
}
