// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `QuickTime.pm`: QuickTime and MP4 videos, M4A audio, HEIC and AVIF images, and
//! other files made of atoms ("boxes").
//!
//! | Module | Contents |
//! |---|---|
//! | this one | the walk through the atoms ([`process_mov`]) |
//! | [`dirs`] | directories that have a format of their own |
//! | [`items`] | items of HEIC and AVIF files |
//! | [`convert`] | conversions of values, languages, tag IDs |

// @perl Image::ExifTool::QuickTime::AUTOLOAD, Image::ExifTool::LigoGPS::AUTOLOAD (not needed)

pub mod convert;
pub mod dirs;
pub mod items;

use super::quicktime_stream as stream;
use crate::engine::binary::{be16, be32, get32u, get64u, read_value, set_byte_order, set_order};
use crate::engine::charset::is_utf8;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::dirs::TagLookup;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{add_tag_to_table, require, sub_dir_table, table, Table};
use crate::engine::tag::{SubDir, TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::eval::Vars;
use crate::perl::num::numify_warn;
use crate::perl::{sprintf, tr, CodeRef, PStr, Sv};
use crate::{pdata, psprintf, rx, taginfo};
use convert::{get_lang_code, get_lang_info_qt, printable_tag_id, quicktime_format, unpack_lang};
use std::collections::HashSet;

crate::subs! { "Image::ExifTool::QuickTime" =>
    Process ProcessMOV = process_mov;
    Process ProcessQTIF = |et, dir, _| process_qtif(et, dir);
    Process ProcessMetaData = dirs::process_meta_data;
    Process ProcessSampleDesc = dirs::process_sample_desc;
    Process ProcessHybrid = dirs::process_hybrid;
    Process ProcessRights = dirs::process_rights;
    Process ProcessNextbase = dirs::process_nextbase;
    Process ProcessEncodingParams = dirs::process_encoding_params;
    Process ProcessKeys = dirs::process_keys;
    Process ProcessMetaKeys = dirs::process_meta_keys;
    Val ParseItemLocation = |et, a| { items::parse_item_location(et, &arg(a, 0).to_pstr()); Sv::Undef };
    Val ParseContentDescribes = |et, a| { items::parse_content_describes(et, &arg(a, 0).to_pstr()); Sv::Undef };
    Val ParseItemInfoEntry = |et, a| { items::parse_item_info_entry(et, &arg(a, 0).to_pstr()); Sv::Undef };
    Val ParseItemPropAssoc = |et, a| { items::parse_item_prop_assoc(et, &arg(a, 0).to_pstr()); Sv::Undef };
    Val ParseAlternatives = |et, a| { items::parse_alternatives(et, &arg(a, 0).to_pstr()); Sv::Undef };
    // (because of the warning, the matrix isn't written if the angle is missing or isn't a number)
    Val GetRotationMatrix =
        |_, a| convert::get_rotation_matrix(numify_warn(&arg(a, 0), "multiplication (*)").to_num()).into();
    Val GetRotationAngle = |_, a| convert::get_rotation_angle(&arg(a, 0).to_pstr()).map_or(Sv::Undef, Sv::Num);
    Val PrintableTagID = |_, a| convert::printable_tag_id(&arg(a, 0).to_pstr(), arg(a, 1).to_int()).into();
    Val GetLangCode = |_, a| {
        let lang = arg(a, 0);
        match convert::get_lang_code(lang.to_int(), arg(a, 1).to_int(), arg(a, 2).truthy()) {
            None if !lang.truthy() => lang, // (nothing to unpack)
            code => code.into(),
        }
    };
    Val CalcRotation = |et, _| convert::calc_rotation(et).map_or(Sv::Undef, Sv::Num);
    Val GetMatrixStructure = |et, a| convert::get_matrix_structure(et, &arg(a, 0).to_pstr()).into();
    Val CalcSampleRate = |et, a| convert::calc_sample_rate(et, &arg(a, 1).data());
    Val FixWrongFormat = |_, a| convert::fix_wrong_format(&arg(a, 0));
    Val ConvertISO6709 = |_, a| convert::convert_iso6709(&arg(a, 0).to_pstr()).into();
    Val ConvertChapterList = |_, a| convert::convert_chapter_list(&arg(a, 0).to_pstr());
    Val PrintChapter = |_, a| match arg(a, 0) {
        // (the first item of an empty list)
        Sv::Undef => {
            crate::perl::num::warn_undef_var("$val", "pattern match (m//)");
            Sv::Undef
        }
        v => convert::print_chapter(&v.to_pstr()).into(),
    };
    Val PrintGPSCoordinates = |et, a| {
        if arg(a, 0).is_undef() {
            crate::perl::num::warn_undef_var("$val", "split");
        }
        convert::print_gps_coordinates(et, &arg(a, 0).to_pstr()).into()
    };
    Val UnpackLang = |_, a| convert::unpack_lang_value(&arg(a, 0), arg(a, 1).truthy());
    Val EEWarn = |et, _| { ee_warn(et); Sv::Undef };
}

fn arg(args: &[Sv], i: usize) -> Sv {
    args.get(i).cloned().unwrap_or_default()
}

/// What is known about the file being read or written, in addition to the data members set
/// by the tag tables.
#[derive(Default)]
pub struct State {
    /// `InQuickTime`: the atoms of a file have been or are being processed
    pub in_quicktime: bool,
    /// `KeysCount`: number of the current 'keys' directory (`None` before the first atom)
    pub keys_count: Option<i64>,
    /// `QTLang`: names of the tags in languages other than the default one
    pub lang_tags: Vec<PStr>,
    /// `ItemInfo`: items of a HEIC file
    pub items: Option<items::Items>,
    /// `ItemPropertyContainer`: 'ipco' box, which is processed after all others
    pub item_properties: Option<(DirInfo, Table, Option<CodeRef>)>,
    /// `IsItemProperty`: this is happening now
    pub is_item_property: bool,
    /// `MediaDataInfo`: position and size of the 'idat' box
    pub media_data: Option<(i64, i64)>,
    /// `ValidatePath`: paths of the atoms found, to look for duplicates
    pub validate_path: HashSet<PStr>,
    /// Everything used only when writing
    pub writing: crate::write::quicktime::State,
}

/// Warn if ExtractEmbedded option isn't used.
///
/// @perl Image::ExifTool::QuickTime::EEWarn
pub fn ee_warn(et: &mut ExifTool) {
    et.warn_minor("The ExtractEmbedded option may find more tags in the media data", 3);
}

// ---- trailers -------------------------------------------------------------------------

/// A trailer after the last atom, with those that follow it.
pub struct Trailer {
    pub name: &'static str,
    /// Position in the file
    pub start: i64,
    pub len: i64,
    pub next: Option<Box<Trailer>>,
}

/// ExifTool 13.70 doesn't find any trailers here, because it returns if their length (which
/// isn't known yet) is zero. Set this when that has been changed.
const FIND_TRAILERS: bool = false;

/// Identify the trailers at the end of a file. Returns the first one, or a message if there
/// is a problem. The file position doesn't change.
///
/// @perl Image::ExifTool::QuickTime::IdentifyTrailers
pub fn identify_trailers(raf: &Raf) -> Result<Option<Box<Trailer>>, &'static str> {
    if !FIND_TRAILERS {
        return Ok(None);
    }
    let pos = raf.tell();
    let mut first = None;
    let mut offset = 0; // positive offset back from end of file
    while raf.seek(-40 - offset, 2) {
        let Some(buff) = raf.read_exact(40) else { break };
        let (name, len) = if buff[8..] == *b"8db42d694ccc418790edff439fe026bf" {
            ("Insta360", i64::from(u32::from_le_bytes([buff[0], buff[1], buff[2], buff[3]])))
        } else if rx!(r"\&\&\&\&(.{4})$").is_match(&buff) {
            ("LigoGPS", get32u(&buff, 36))
        } else if let Some(c) = rx!(r"~\0\x04\0zmie~\0\0\x06.{4}([\x10\x18])(\x04)$"; "s")
            .captures(&buff)
            .or_else(|| rx!(r"~\0\x04\0zmie~\0\0\x0a.{8}([\x10\x18])(\x08)$"; "s").captures(&buff))
        {
            let old = crate::engine::binary::byte_order();
            set_byte_order(if c[1] == *b"\x10" { "MM" } else { "II" });
            let len = if c[2] == *b"\x04" { get32u(&buff, 34) } else { get64u(&buff, 30) };
            set_order(old);
            ("MIE", len)
        } else {
            break;
        };
        first = Some(Box::new(Trailer { name, start: raf.tell() - len, len, next: first }));
        offset += len;
    }
    if !raf.seek(pos, 0) {
        return Err("Seek error");
    }
    Ok(first)
}

/// Process the trailers of a file.
fn process_trailers(et: &mut ExifTool, raf: &Raf, first: Option<Box<Trailer>>, last_pos: i64, ee: bool) {
    let mut next = first;
    while let Some(mut t) = next {
        next = t.next.take();
        if last_pos > t.start {
            continue; // skip if we have already processed this as an atom
        }
        if !raf.seek(t.start, 0) {
            break;
        }
        match t.name {
            "LigoGPS" => {
                let buff = raf.read(8);
                if buff.len() != 8 || !buff[4..].eq_ignore_ascii_case(b"skip") {
                    continue;
                }
                if !ee {
                    et.warn_minor("Use the ExtractEmbedded option to decode timed GPS", 3);
                    continue;
                }
                let data = raf.read_exact((get32u(&buff, 0) - 16).max(0));
                let Some(data) = data.filter(|d| d.starts_with(b"LIGOGPSINFO\0")) else {
                    et.warn("Unrecognized data in LigoGPS trailer");
                    continue;
                };
                let data_pos = t.start + 8;
                et.verbose_dump(&data, DumpOpts { data_pos, ..DumpOpts::default() });
                let mut dir = DirInfo {
                    data_pt: Some(data),
                    data_pos: Some(data_pos),
                    dir_name: Some("LigoGPSTrailer".into()),
                    ..DirInfo::default()
                };
                let proc = find_code("Image::ExifTool::LigoGPS::ProcessLigoGPS");
                et.call_process(&proc, &mut dir, table("QuickTime::Stream"));
            }
            "Insta360" if ee => {
                // process Insta360 trailer if it exists
                if !raf.seek(0, 2) {
                    et.warn("Seek error");
                    break;
                }
                let mut dir = DirInfo::from_raf(raf);
                dir.dir_name = Some(t.name.into());
                dir.offset = Some(raf.tell() - t.start - t.len);
                stream::process_insta360(et, Some(&mut dir));
            }
            "MIE" => {
                require("Image::ExifTool::MIE");
                let mut dir = DirInfo::from_raf(raf).with("Trailer", 1);
                dir.dir_name = Some("MIE".into());
                et.call_process(&find_code("Image::ExifTool::MIE::ProcessMIE"), &mut dir, Table::none());
            }
            _ => {}
        }
    }
}

// ---- atoms ----------------------------------------------------------------------------

/// Why the loop over the atoms ends.
enum Stop {
    /// Nothing else to do
    End,
    /// There is a problem to warn about
    Problem(PStr),
    /// The directory can't be processed
    Fail,
}

fn problem(msg: impl Into<PStr>) -> Stop {
    Stop::Problem(msg.into())
}

/// The atoms of a file or of another atom, and the state while going through them.
struct Atoms {
    raf: Raf,
    table: Table,
    /// Data of the containing atom. `None` if reading from a file.
    data: Option<PStr>,
    dir_name: PStr,
    /// Tag ID of the containing atom
    dir_id: PStr,
    /// The atoms may contain 'data' atoms
    has_data: bool,
    is_user_data: bool,
    dir_base: i64,
    /// Position in the file of the data of this atom
    data_pos: i64,
    /// Position of the end of the directory
    end: Option<i64>,

    // options
    verbose: bool,
    validate: bool,
    fast: i64,
    charset: PStr,
    /// `ExtractEmbedded` option, or the image data is to be hashed (`ImageDataHash`)
    ee: bool,
    ee_level: i64,
    hash: bool,
    unknown: Sv,
    /// `ExtractEmbedded` as it was before it was changed for CRX files
    saved_ee: Option<Sv>,

    /// Number of the atom, if they are counted
    index: Option<i64>,
    /// Number of atoms that are left, if it is limited
    count: Option<i64>,
    /// Number of tracks
    track: i64,
    /// 'mean' and 'name' atoms before a 'data' atom with iTunes information
    mean: PStr,
    name: PStr,

    /// ID of this atom. It is changed to the ID in the tag table if it is different.
    tag: PStr,
    /// Size of its data
    size: i64,
    /// The last bytes read from the file: the atom header, or its extended size
    buff: PStr,
    /// The last tag that is known
    last_tag: PStr,
    /// Position of this atom
    last_pos: i64,
    trailer: Option<Box<Trailer>>,
}

/// Process a QuickTime atom, or a file.
///
/// @perl Image::ExifTool::QuickTime::ProcessMOV
pub fn process_mov(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let top_level = !et.qt.in_quicktime;
    et.qt.in_quicktime = true;
    if top_level {
        for name in ["HandlerType", "MetaFormat", "MediaType"] {
            et.set(name, "");
        }
    }
    // flag to generate default language tags
    let default_lang = et.qt.keys_count.is_none();
    if default_lang {
        et.qt.keys_count = Some(0); // initialize ItemList key directory count
    }
    let Some(mut atoms) = Atoms::open(et, dir, table, top_level) else { return 0 };
    let warning = loop {
        match atoms.process_atom(et) {
            Ok(()) => {}
            Err(Stop::End) => break None,
            Err(Stop::Problem(msg)) => break Some(msg),
            Err(Stop::Fail) => return 0,
        }
    };
    if let Some(msg) = warning {
        atoms.warn(et, &msg);
    }
    // tweak file type based on track content ("iso*" and "dash" ftyp only ["mp42" added in 13.39])
    if top_level && et.get("FileType").str_eq("MP4") {
        let brand = et.str("save_ftyp");
        let handler = et.get("HasHandler");
        if [&b"iso"[..], b"dash", b"mp42"].iter().any(|b| brand.starts_with(b))
            && handler.get("soun").truthy()
            && !handler.get("vide").truthy()
        {
            et.override_file_type("M4A", Some("audio/mp4"), None);
        }
    }
    if default_lang {
        add_default_languages(et);
    }
    // process item information now that we are done processing its 'meta' container
    if top_level || atoms.dir_id == "meta" {
        items::handle_item_info(et);
    }
    process_trailers(et, &atoms.raf, atoms.trailer, atoms.last_pos, atoms.ee);
    // brute force scan for metadata embedded in media data
    // (and process Insta360 trailer if it exists)
    if atoms.ee && top_level && !et.options.fast_scan.truthy() {
        stream::scan_media_data(et);
    }
    // restore any changed options
    if let Some(old) = atoms.saved_ee {
        et.set_option("ExtractEmbedded", old);
    }
    1
}

/// Process a QuickTime Image File.
///
/// @perl Image::ExifTool::QuickTime::ProcessQTIF
pub fn process_qtif(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    process_mov(et, dir, table("QuickTime::ImageFile"))
}

/// Fill in missing defaults for alternate language tags (the first language is taken as the
/// default).
fn add_default_languages(et: &mut ExifTool) {
    let names = std::mem::take(&mut et.qt.lang_tags);
    'tags: for tag in names {
        let Some(value) = et.value.get(&tag).filter(|v| v.is_defined()).cloned() else { continue };
        let Some(Sv::Tag(info)) = et.tag_info.get(&tag).map(|t| t.get("SrcTagInfo")) else { continue };
        let name = info.name();
        // loop through all instances of this tag name and generate the default-language
        // version only if we don't already have a QuickTime tag with this name
        let mut key = name.clone();
        for i in 1.. {
            if !et.tag_info.contains_key(&key) {
                break;
            }
            if et.get_group(&key, 0) == "QuickTime" {
                continue 'tags;
            }
            key = format!("{name} ({i})").into();
        }
        let raw_conv = info.raw_conv();
        info.set_raw_conv(None); // (avoid doing RawConv twice)
        let key = et.found_tag(&info, value);
        info.set_raw_conv(raw_conv);
        // copy extra tag information (groups, etc) to the synthetic tag
        if let Some(key) = key {
            let extra = et.tag_extra.get(&tag).cloned().unwrap_or_default();
            et.tag_extra.insert(key, extra);
        }
        et.vprint(0, format!("(synthesized default-language tag for QuickTime:{name})"));
    }
}

/// How to process a subdirectory: the default is [`process_mov`].
fn sub_dir_proc(sub: &SubDir, table: Table) -> Option<CodeRef> {
    let default = || table.process_proc().is_none().then(|| find_code("Image::ExifTool::QuickTime::ProcessMOV"));
    sub.process_proc.clone().or_else(default)
}

/// Start of a sub-directory in the data of an atom, and its base in this data if it has one.
pub fn sub_dir_base(et: &mut ExifTool, sub: &SubDir) -> (i64, Option<i64>) {
    let start = sub.start.as_ref().map_or(0, |e| Sv::Str(e.src.clone()).to_int());
    let base = sub.base.as_ref().map(|e| {
        let mut vars = Vars::et();
        vars.set("start", start);
        et.run_int(e, &mut vars)
    });
    (start, base)
}

/// `s/\0$//` or `s/\0+$//`: remove one or all null bytes from the end of a text (or before a
/// newline at the end).
pub fn trim_null(s: PStr, all: bool) -> PStr {
    let end = if s.ends_with(b"\0\n") { s.len() - 1 } else { s.len() };
    let mut n = s[..end].iter().rev().take_while(|b| **b == 0).count();
    if !all {
        n = n.min(1);
    }
    match n {
        0 => s,
        _ if end == s.len() => s.slice(..end - n),
        _ => [&s[..end - n], b"\n"].concat().into(),
    }
}

impl Atoms {
    /// Prepare for reading, and read the header of the first atom. `None` if this isn't
    /// possible, or if a file doesn't start with a known atom.
    fn open(et: &mut ExifTool, dir: &DirInfo, table: Table, top_level: bool) -> Option<Atoms> {
        let dir_base = dir.base();
        let start = dir.start();
        let mut data_pos = dir_base;
        let mut end = None;
        // more convenient to package data as a RandomAccess file
        let raf = dir.raf.clone().unwrap_or_else(|| {
            end = dir.dir_len.filter(|&n| n != 0).map(|n| data_pos + n + start);
            Raf::from_data(dir.data())
        });
        // skip leading bytes if necessary
        if start != 0 {
            if !raf.seek(start, 1) {
                return None;
            }
            data_pos += start;
        }
        // read size/tag name atom header
        let buff = raf.read_exact(8)?;
        data_pos += 8;
        let table = if table.is_none() { crate::engine::table::table("QuickTime::Main") } else { table };
        let fast = et.options.fast_scan.clone();
        // check for Insta360, LIGOGPSINFO or MIE trailer
        let mut trailer = None;
        if top_level && !fast.truthy() {
            match identify_trailers(&raf) {
                Ok(t) => trailer = t,
                Err(msg) => {
                    et.warn(msg);
                    return None;
                }
            }
        }
        let mut atoms = Atoms {
            table,
            data: dir.data_pt.clone(),
            dir_name: dir.name(),
            dir_id: dir.dir_id.as_ref().filter(|v| v.truthy()).map_or(PStr::EMPTY, Sv::to_pstr),
            has_data: dir.flag("HasData"),
            is_user_data: table == crate::engine::table::table("QuickTime::UserData"),
            dir_base,
            data_pos,
            end,
            verbose: et.verbose() != 0,
            validate: et.options.validate.truthy(),
            fast: fast.to_int(),
            charset: et.options.charset_quick_time.to_pstr(),
            ee: false,
            ee_level: 0,
            hash: et.image_hash.is_some(),
            unknown: et.options.unknown.clone(),
            saved_ee: None,
            index: None,
            count: None,
            track: 0,
            mean: PStr::EMPTY,
            name: PStr::EMPTY,
            tag: buff.slice(4..),
            size: be32(&buff, 0),
            buff,
            last_tag: PStr::EMPTY,
            last_pos: 0,
            trailer,
            raf,
        };
        if atoms.data.is_some() {
            if atoms.verbose {
                et.verbose_dir(&atoms.dir_name, None, None);
            }
            atoms.skip_full_box(et, start);
        } else {
            atoms.identify_file(et)?;
        }
        if fast.truthy() {
            atoms.raf.set_no_buffer(true); // disable buffering in FastScan mode
        }
        let ee = &et.options.extract_embedded;
        (atoms.ee, atoms.ee_level) = (ee.truthy(), ee.to_int());
        if atoms.ee || atoms.hash {
            require("Image/ExifTool/QuickTimeStream.pl");
        }
        let int = |name| table.var(name).defined().map(|v| v.to_int());
        atoms.index = int("START_INDEX");
        atoms.count = int("ATOM_COUNT");
        Some(atoms)
    }

    /// Hack for the Insta360 X6: skip the version and flags of a box that shouldn't have them.
    fn skip_full_box(&mut self, et: &mut ExifTool, start: i64) {
        let Some(data) = self.data.as_ref().filter(|_| self.size == 0 && start == 0) else { return };
        let size = be32(&self.tag, 0);
        let tag = data.substr(8, 4);
        if size >= 8 && size + 4 <= data.len() as i64 && tag.len() == 4 && tag.iter().all(u8::is_ascii_alphabetic) {
            et.warn(psprintf!("%s fullbox found when a simple box was expected", &self.dir_name));
            self.size = size;
            self.tag = self.raf.read(4);
        }
    }

    /// Check on file type if called with a file.
    fn identify_file(&mut self, et: &mut ExifTool) -> Option<()> {
        if !self.table.contains(&self.tag) {
            return None;
        }
        let mut file_type = PStr::EMPTY;
        if self.tag == "ftyp" && self.size >= 12 {
            // read ftyp atom to see what type of file this is
            let n = self.size - 8;
            self.buff = self.raf.read(n);
            if self.buff.len() as i64 == n {
                if !self.raf.seek(-n, 1) {
                    et.warn("Seek error");
                    return None;
                }
                let mut brand = self.buff.substr(0, 4);
                et.set("save_ftyp", &brand);
                // see if we know the extension for this file type
                if (brand == "mif3" || brand == "msf3") && self.size >= 16 {
                    // mif3 puts CompatibleBrand in the place of MinorVersion (grrr)
                    brand = self.buff.substr(4, 4);
                    if !pdata!("QuickTime.pm/ftypLookup").contains(&brand) {
                        brand = "HEIF".into();
                    }
                }
                file_type = file_type_for_brand(&brand, &self.buff);
            }
            if file_type.is_empty() {
                file_type = "MP4".into(); // default to MP4
            }
            // set file type from extension if appropriate
            if let Some(ext) = &et.file_ext {
                if pdata!("QuickTime.pm/useExt").lookup(ext).is_some_and(|t| file_type == t.bytes()) {
                    file_type = ext.clone();
                }
            }
            let mime = pdata!("QuickTime.pm/mimeLookup").lookup(&file_type).map_or("video/mp4", |m| m.text());
            et.set_file_type_to(Some(&file_type.to_text()), Some(mime), None);
            // temporarily set ExtractEmbedded option for CRX files
            if file_type == "CRX" {
                self.saved_ee = Some(et.set_option("ExtractEmbedded", 1));
            }
        } else {
            et.set_file_type(); // MOV
        }
        set_byte_order("MM");
        // have XMP take priority except for HEIC
        if file_type != "HEIC" {
            et.priority_dir = "XMP".into();
        }
        Some(())
    }

    /// Issue a warning about a problem that ended the loop.
    fn warn(&self, et: &mut ExifTool, msg: &PStr) {
        // assume this is an unknown trailer if it comes immediately after
        // mdat or moov and has a tag name we don't recognize
        let known = self
            .table
            .entry(&self.tag)
            .is_some_and(|e| e.single().is_none_or(|t| t.unknown() == 0));
        if !known && (self.last_tag == "mdat" || self.last_tag == "moov") {
            let mut msg = msg.to_vec();
            if let Some(c) = msg.first_mut() {
                c.make_ascii_lowercase();
            }
            et.warn([b"Unknown trailer with ", &msg[..]].concat());
        } else {
            et.warn(msg);
        }
    }

    /// The tag ID in a message.
    fn printable_tag(&self) -> PStr {
        printable_tag_id(&self.tag, 2)
    }

    /// Process an atom, and read the header of the next one.
    fn process_atom(&mut self, et: &mut ExifTool) -> Result<(), Stop> {
        if let Some(n) = &mut self.count {
            *n -= 1;
            if *n < 0 {
                return Err(Stop::End);
            }
        }
        self.finish_size(et)?;
        if self.validate {
            self.check_atom(et);
        }
        self.add_track_name(et);
        // set flag to store additional information for ExtractEmbedded option
        let extract = self.is_sample_info(et);
        let info = self.find_tag(et, extract);
        // save required tag sizes
        if self.table.contains(self.tag_with("-size")) {
            et.handle_tag(self.table, self.tag_with("-size"), self.size);
            if self.table.contains(self.tag_with("-offset")) {
                et.handle_tag(self.table, self.tag_with("-offset"), self.raf.tell() + self.dir_base);
            }
        }
        // save position/size of 'idat'
        if self.tag == "idat" {
            et.qt.media_data = Some((self.raf.tell() + self.dir_base, self.size));
        }
        // stop processing at mdat/idat if -fast2 is used
        if self.fast > 1 && (self.tag == "mdat" || (self.tag == "idat" && !et.get("FileType").str_eq("HEIC"))) {
            return Err(Stop::End);
        }
        // load values only if associated with a tag (or verbose) and not too big
        // (start to get worried above 32 MiB)
        let ignore = self.size > 0x200_0000 && self.is_too_big(et, &info, extract)?;
        let read = match &info {
            TagLookup::Found(t) => !t.flag("DontRead"),
            TagLookup::NeedValue => true,
            TagLookup::None => false,
        };
        if read && !ignore {
            self.read_atom(et, info, extract)?;
        } else {
            self.skip_atom(et, info.found().as_ref())?;
        }
        if self.tag == "trak" {
            et.set("MediaType", ""); // reset track type at end of track
        }
        self.next_atom(et)
    }

    /// Read the header of the next atom.
    fn next_atom(&mut self, et: &mut ExifTool) -> Result<(), Stop> {
        self.data_pos += self.size + 8; // point to start of next atom data
        if self.end.is_some_and(|end| self.data_pos >= end) {
            return Err(Stop::End); // (note: ignores last value if 0 bytes)
        }
        self.last_pos = self.raf.tell() + self.dir_base;
        if let Some(t) = self.trailer.take_if(|t| self.last_pos >= t.start) {
            if self.tag == "inst" && t.name == "Insta360" {
                self.last_pos = t.start + t.len;
            } else {
                et.warn_minor(format!("{} trailer at offset 0x{:x} ({} bytes)", t.name, t.start, t.len), 1);
                self.trailer = Some(t);
            }
            return Err(Stop::End);
        }
        self.buff = self.raf.read(8);
        if self.buff.len() != 8 {
            return Err(Stop::End);
        }
        // (Insta360 sometimes puts free block before trailer)
        if self.table.contains(&self.tag) && self.tag != "free" {
            self.last_tag = self.tag.clone();
        }
        self.size = be32(&self.buff, 0);
        self.tag = self.buff.slice(4..);
        if let Some(i) = &mut self.index {
            *i += 1;
        }
        Ok(())
    }

    /// ID of an extra tag for this atom ("mdat-size").
    fn tag_with(&self, suffix: &str) -> TagId {
        TagId::new([&self.tag[..], suffix.as_bytes()].concat().into())
    }

    /// Get the size of the data of the atom from the size in its header.
    fn finish_size(&mut self, et: &mut ExifTool) -> Result<(), Stop> {
        if self.size >= 8 {
            self.size -= 8;
            return Ok(());
        }
        if self.size == 0 {
            self.last_atom(et)?;
            return Err(Stop::End);
        }
        if self.size != 1 {
            return Err(problem("Invalid atom size"));
        }
        // read extended atom size
        self.buff = self.raf.read(8);
        if self.buff.len() != 8 {
            return Err(problem("Truncated atom header"));
        }
        self.data_pos += 8;
        let (hi, lo) = (be32(&self.buff, 0), be32(&self.buff, 4));
        if hi != 0 || lo > 0x7fff_ffff {
            let support = &et.options.large_file_support;
            if hi > 0x7fff_ffff {
                return Err(problem("Invalid atom size"));
            } else if !support.truthy() {
                return Err(problem("End of processing at large atom (LargeFileSupport not enabled)"));
            } else if support.str_eq("2") {
                et.warn("Processing large atom (LargeFileSupport is 2)");
            }
        }
        self.size = (hi << 32) + lo - 16;
        if self.size < 0 {
            return Err(problem("Invalid extended size"));
        }
        Ok(())
    }

    /// An atom with a size of zero extends to the end of the file.
    fn last_atom(&mut self, et: &mut ExifTool) -> Result<(), Stop> {
        let to_end = |et: &mut ExifTool, raf: &Raf| {
            if raf.seek(0, 2) {
                return Ok(raf.tell());
            }
            et.warn("Seek error");
            Err(Stop::Fail)
        };
        if self.data.is_some() {
            // a zero size isn't legal for contained atoms, but Canon uses it to
            // terminate the CNTH atom (eg. CanonEOS100D.mov), so tolerate it here
            let pos = self.raf.tell() - 4;
            let size = to_end(et, &self.raf)? - pos;
            let (indent, name) = (&et.indent, &self.dir_name);
            et.vprint(0, psprintf!("%s[Terminator found in %s with %d bytes remaining]", indent, name, size));
            return Ok(());
        }
        et.vprint(0, format!("{}Tag '{}' extends to end of file", et.indent, self.printable_tag()));
        if self.table.contains(self.tag_with("-size")) {
            let pos = self.raf.tell();
            if self.fast == 0 {
                let size = to_end(et, &self.raf)? - pos;
                et.handle_tag(self.table, self.tag_with("-size"), size);
            }
            if self.table.contains(self.tag_with("-offset")) {
                et.handle_tag(self.table, self.tag_with("-offset"), pos);
            }
        }
        Ok(())
    }

    /// Look for duplicate atoms, with the Validate option.
    fn check_atom(&mut self, et: &mut ExifTool) {
        if self.tag == "wide" && self.size != 0 {
            et.warn("Invalid 'wide' atom size");
        }
        let mut path: PStr = [&et.metadata_path()[..], b"-", &self.tag].concat().into();
        if let Some(group) = et.set_group1.clone().filter(PStr::truthy) {
            let group = [b"-", &group[..], b"-"].concat();
            path = rx!(r"-Track-").replace(&path, |_| group.into()).unwrap_or(path);
        }
        if et.qt.validate_path.contains(&path)
            && !pdata!("QuickTime.pm/dupTagOK").contains(&self.tag)
            && !pdata!("QuickTime.pm/dupDirOK").contains(&self.dir_id)
        {
            let i = get32u(&self.tag, 0);
            let what = if i < 255 { format!("index {i}") } else { format!("tag '{}'", self.printable_tag()) };
            // remove tag name (only if it is a single character, because of the missing "+")
            path = rx!(r"-[^-+]$").replace(&path, |_| PStr::EMPTY).unwrap_or(path);
            et.warn(psprintf!("Duplicate %s at %s", what, &path));
            if path == "MOV-moov" {
                et.qt.validate_path.clear(); // avoid warnings for all contained dups
            }
        }
        et.qt.validate_path.insert(path);
    }

    /// Add track name to UserData tags inside tracks.
    fn add_track_name(&mut self, et: &mut ExifTool) {
        let Some(track) = et.set_group1.clone().filter(|g| self.is_user_data && g.truthy()) else { return };
        let info = et.get_tag_info(self.table, &self.tag);
        if info.as_ref().is_some_and(|t| t.is_sub_dir()) {
            return;
        }
        self.tag = [&track[..], &self.tag].concat().into();
        let Some(info) = info.filter(|_| !self.table.contains(&self.tag)) else { return };
        let new = TagInfo::clone(&info);
        let name = |s: PStr| {
            let s = [&track[..], &s].concat();
            // remove duplicate "Track" in name
            rx!(r"^(Track\d+)Track").replace(&s, |c| c.pstr(1)).unwrap_or_else(|| s.into())
        };
        new.set_name(name(info.name()));
        if let Some(desc) = info.description().filter(PStr::truthy) {
            new.set_description(name(desc));
        }
        add_tag_to_table(self.table, &self.tag, new, false);
    }

    /// Is this an atom that is needed to find the samples of a track?
    fn is_sample_info(&self, et: &ExifTool) -> bool {
        let handler = et.str("HandlerType");
        let in_box = |boxes: crate::data::Node| boxes.lookup(&handler).and_then(|b| b.lookup(&self.tag));
        if let Some(dir) = in_box(pdata!("Image::ExifTool::QuickTime::eeBox")) {
            // (there is another 'gps ' box with a track log that doesn't contain offsets)
            return (self.ee || self.hash) && (self.tag != "gps " || self.dir_id == dir.to_pstr());
        }
        (self.ee_level > 1 && in_box(pdata!("QuickTime.pm/eeBox2")).is_some())
            || (self.hash && in_box(pdata!("QuickTime.pm/hashBox")).is_some())
    }

    /// Find the definition of this tag, or make one if it isn't known.
    fn find_tag(&mut self, et: &mut ExifTool, extract: bool) -> TagLookup {
        if extract {
            et.options.unknown = Sv::Int(1); // temporarily enable "Unknown" option
        }
        let mut info = et.find_tag_info(self.table, &TagId::from(&self.tag), None, None, None);
        if extract {
            et.options.unknown = self.unknown.clone(); // restore Unknown option
        }
        // allow numerical tag ID's
        if !matches!(info, TagLookup::Found(_)) {
            let id = PStr::from(format!("{}.{}", et.qt.keys_count.unwrap_or(0), be32(&self.tag, 0)));
            if self.table.contains(&id) {
                info = et.find_tag_info(self.table, &TagId::from(&id), None, None, None);
                self.tag = id;
            }
        }
        // generate tagInfo if Unknown option set
        if matches!(info, TagLookup::None)
            && (et.options.unknown.truthy() || self.verbose || self.tag.starts_with(b"\xa9"))
        {
            let name = printable_tag_id(&self.tag, 1).to_text().into_owned();
            let new = if let Some(name) = name.strip_prefix("xa9") {
                taginfo! { "Name" => format!("UserData_{name}"), "Description" => format!("User Data {name}") }
            } else {
                let new = TagInfo::from_sv(&pdata!("QuickTime.pm/unknownInfo").to_sv());
                new.set_name(format!("Unknown_{name}"));
                new.set_description(format!("Unknown {name}"));
                new
            };
            info = TagLookup::Found(add_tag_to_table(self.table, &self.tag, new, false));
        }
        info
    }

    /// Decide what to do with an atom of more than 32 MiB: true to ignore it.
    fn is_too_big(&mut self, et: &mut ExifTool, info: &TagLookup, extract: bool) -> Result<bool, Stop> {
        // check for RIFF trailer (written by Auto-Vox dashcam)
        if rx!(r"^(gpsa|gps0|gsen|gsea)...\0"; "s").is_match(&self.buff) {
            // (yet seen only gpsa as first record)
            et.vprint(0, format!("Found RIFF trailer at offset 0x{:x}", self.last_pos));
            if !self.ee {
                ee_warn(et);
            } else if self.raf.seek(-8, 1) {
                // (at the start of the trailer now)
                stream::process_riff_trailer(et, &mut DirInfo::from_raf(&self.raf), table("QuickTime::Stream"));
            }
            return Err(Stop::End);
        }
        if self.buff == "CCCCCCCC" {
            et.vprint(0, format!("Found Kenwood trailer at offset 0x{:x}", self.last_pos));
            stream::process_kenwood_trailer(et, &mut DirInfo::from_raf(&self.raf), table("QuickTime::Stream"));
            return Err(Stop::End);
        }
        let TagLookup::Found(info) = info else { return Ok(true) };
        let tag = self.printable_tag();
        Ok(if info.unknown() != 0 {
            true
        } else if self.size > 0x800_0000 {
            et.warn_minor(format!("Skipping '{tag}' atom > 128 MiB"), if extract { 2 } else { 1 })
        } else {
            !extract && et.warn_minor(format!("Skipping '{tag}' atom > 32 MiB"), 2)
        })
    }

    /// Go to the end of an atom that isn't loaded.
    fn skip_atom(&mut self, et: &mut ExifTool, info: Option<&TagRef>) -> Result<(), Stop> {
        let pos = self.raf.tell();
        if self.verbose {
            let extra = format!(" at offset 0x{pos:04x}");
            let parms = Parms { size: Some(self.size), extra: Some(extra.into()), ..Parms::default() };
            et.verbose_info(Some(&TagId::from(&self.tag)), info, &parms);
        }
        let seek_to = pos + self.size;
        if let Some((info, sub)) = info.filter(|t| t.flag("DontRead")).and_then(|t| Some((t, t.sub_dir()?))) {
            // ignore first trailer if it is the payload of this box
            if self.trailer.as_ref().is_some_and(|t| t.start == pos) {
                self.trailer = self.trailer.take().and_then(|t| t.next);
            }
            let mut dir = DirInfo::from_raf(&self.raf).with("DirEnd", seek_to);
            dir.dir_name = Some(info.name());
            dir.dir_id = Some(Sv::Str(self.tag.clone()));
            let table = sub_dir_table(&sub);
            et.process_directory_with(&mut dir, table, sub_dir_proc(&sub, table).as_ref());
            self.raf.seek(seek_to, 0);
        }
        if self.size != 0 && !(self.raf.seek(seek_to - 1, 0) && self.raf.read(1).len() == 1) {
            let html = (self.size as u32).to_be_bytes();
            // check for corrupted HEIC file downloaded from heic.digital
            return Err(problem(if html.starts_with(b"<br") || html.starts_with(b"<b>") {
                format!("Extraneous HTML text appended to file at offset 0x{:x}", self.last_pos)
            } else {
                format!("Truncated '{}' data at offset 0x{:x}", self.printable_tag(), self.last_pos)
            }));
        }
        Ok(())
    }

    /// Load the data of an atom and extract information from it.
    fn read_atom(&mut self, et: &mut ExifTool, info: TagLookup, extract: bool) -> Result<(), Stop> {
        // set document number for this item property if necessary
        if et.qt.is_item_property {
            self.set_item_document(et);
        }
        let mut val = self.raf.read(self.size);
        let missing = self.size - val.len() as i64;
        if missing != 0 {
            let tag = self.printable_tag();
            return Err(problem(format!("Truncated '{tag}' data (missing {missing} bytes)")));
        }
        // use value to get tag info if necessary
        let mut info = match info {
            TagLookup::Found(t) => Some(t),
            _ => self.find_tag_for(et, &val),
        };
        let has_data = self.has_data && val.get(4..9) == Some(&b"data\0"[..]);
        if self.verbose && !has_data {
            self.show_atom(et, info.as_ref(), &val);
        }
        // extract metadata from stream if ExtractEmbedded option is enabled
        if extract {
            stream::parse_tag(et, &self.tag, &val);
            // forget this tag if we generated it only for ExtractEmbedded
            info = info.filter(|t| t.unknown() == 0 || self.unknown.truthy());
        }
        // handle iTunesInfo mean/name/data triplets
        let mut binary = false;
        if let Some(t) = info.clone().filter(|t| t.flag("Triplet")) {
            info = self.add_triplet(et, &t, &mut val, &mut binary);
        }
        let Some(info) = info else { return Ok(()) };
        let found = if let Some(sub) = info.sub_dir() {
            self.process_sub_dir(et, &info, &sub, val);
            Vec::new()
        } else if has_data {
            self.read_data_atoms(et, &info, &val)
        } else if self.tag.starts_with(b"\xa9") || info.flag("IText") {
            self.read_international_text(et, &info, &val)
        } else {
            vec![self.read_simple_value(et, &info, if binary { Sv::bin(val) } else { Sv::Str(val) })]
        };
        // tweak family 1 group names for Keys/ItemList/UserData tags in a track
        let track = et.set_group1.clone().filter(PStr::truthy);
        if let Some(track) = track.filter(|_| self.dir_id == "ilst" || self.dir_id == "udta") {
            if let Some(suffix) = pdata!("QuickTime.pm/trackPath").lookup(et.metadata_path()) {
                let av = pdata!("Image::ExifTool::QuickTime::avType").lookup(et.str("MediaType"));
                let group = [&av.map_or(track, |a| a.to_pstr())[..], suffix.bytes()].concat();
                for key in found.iter().flatten() {
                    et.set_group(key, &group[..]);
                }
            }
        }
        Ok(())
    }

    /// Find the definition for the value of this tag.
    fn find_tag_for(&self, et: &mut ExifTool, val: &PStr) -> Option<TagRef> {
        et.find_tag_info(self.table, &TagId::from(&self.tag), Some(&Sv::Str(val.clone())), None, None).found()
    }

    /// Set the document number for the properties of an item in a HEIC file.
    fn set_item_document(&mut self, et: &mut ExifTool) {
        let primary = et.int("PrimaryItem");
        let index = self.index.unwrap_or(0);
        let inherit = pdata!("Image::ExifTool::QuickTime::dontInherit").lookup(&self.tag).map_or(0, |n| n.to_int());
        let mut doc_num: Option<i64> = None;
        let mut lowest = None;
        let items = et.qt.items.get_or_insert_default();
        items::warn_unsorted(items);
        let primary_refs = items.get(&primary).map(|i| i.refers_to.clone()).unwrap_or_default();
        'items: for (&id, item) in items.iter().rev() {
            for _ in item.association.iter().flatten().filter(|&&prop| prop == index) {
                if id == primary
                    || (inherit == 0 && item.refers_to.contains(&primary))
                    // special case to assume this property belongs to the primary
                    // image if it belongs to an item referred to by the primary
                    || (inherit != 1 && primary_refs.contains(&id))
                {
                    // this is associated with the primary item or an item describing
                    // the primary item, so consider this part of the main document
                    doc_num = None;
                    lowest = None;
                    break 'items;
                } else if item.doc_num != 0 {
                    // this property is already associated with an item that has
                    // an ExifTool document number, so use the lowest associated DocNum
                    doc_num = Some(doc_num.map_or(item.doc_num, |n| n.min(item.doc_num)));
                } else {
                    // keep track of the lowest associated item ID
                    lowest = Some(id);
                }
            }
        }
        if let (None, Some(lowest)) = (doc_num, lowest) {
            // this is the first time we've seen metadata from this item,
            // so use a new document number
            et.doc_count += 1;
            doc_num = Some(et.doc_count);
            items.entry(lowest).or_default().doc_num = et.doc_count;
        }
        et.doc_num = doc_num.into();
    }

    /// Print verbose information about an atom.
    fn show_atom(&mut self, et: &mut ExifTool, info: Option<&TagRef>, val: &PStr) {
        let len = val.len() as i64;
        let format = info.and_then(|t| t.format()).filter(PStr::truthy);
        let value = format.as_ref().map(|f| read_value(val, 0, f, info.and_then(|t| t.count()), Some(len)));
        let parms = Parms {
            value,
            data_pt: Some(val.clone()),
            data_pos: Some(self.data_pos),
            size: Some(self.size),
            format,
            index: self.index,
            ..Parms::default()
        };
        et.verbose_info(Some(&TagId::from(&self.tag)), info, &parms);
        // print iref item ID numbers
        if self.dir_id == "iref" {
            let (id, count, to) = match items::item_reference(val, et.flag("ItemRefVersion")) {
                Some((id, count, to)) => (id.to_string(), count, to),
                None => ("<err>".to_string(), 0, Vec::new()),
            };
            let wrong = if count == to.len() as i64 { String::new() } else { format!(" (wrong count: {count})") };
            // convert sequential numbers to a range
            let runs = to.chunk_by(|a, b| *b == a + 1);
            let text: Vec<String> = runs
                .map(|r| match r {
                    [a, .., b] => format!("{a}-{b}"),
                    _ => r.iter().map(i64::to_string).collect(),
                })
                .collect();
            et.vprint(1, format!("{}  Item {id}{wrong} refers to: {}\n", et.indent, text.join(",")));
        }
    }

    /// Handle iTunesInfo mean/name/data triplets. Returns the definition of the tag when all
    /// of them have been found.
    fn add_triplet(&mut self, et: &mut ExifTool, info: &TagRef, val: &mut PStr, binary: &mut bool) -> Option<TagRef> {
        let _ = info;
        if self.tag != "data" || !self.mean.truthy() || !self.name.truthy() {
            if val.len() > 4 {
                match &self.tag[..] {
                    b"mean" => self.mean = val.slice(4..),
                    b"name" => self.name = val.slice(4..),
                    _ => {}
                }
            }
            return None; // don't store this tag
        }
        self.tag = self.name.clone();
        // add 'mean' to name unless it is 'com.apple.iTunes'
        if self.mean != "com.apple.iTunes" {
            self.tag = [&self.mean[..], b"/", &self.tag].concat().into();
        }
        let info = self.find_tag_for(et, val).unwrap_or_else(|| {
            let name = tr::keep(&self.name, b"-_a-zA-Z0-9");
            let mut desc = self.name.to_vec();
            tr::tr(&mut desc, b"_", b" ", "");
            et.vprint(0, format!("{}[adding QuickTime:{name}]\n", et.indent));
            let new = taginfo! { "Name" => &name, "Description" => PStr::from(desc) };
            add_tag_to_table(self.table, &self.tag, new, false)
        });
        // ignore 8-byte header
        if val.len() >= 8 {
            *val = val.slice(8..);
        }
        // extract as binary if it contains any non-ASCII or control characters
        *binary = !info.format().is_some_and(|f| f.truthy())
            && !info.is_sub_dir()
            && val.iter().any(|b| !(0x20..=0x7e).contains(b));
        info.set_list("1"); // (allow any of these tags to have multiple data elements)
        if self.verbose {
            let value = if *binary { Sv::bin(val.clone()) } else { Sv::Str(val.clone()) };
            et.verbose_info(Some(&TagId::from(&self.tag)), Some(&info), &Parms::value(value));
        }
        Some(info)
    }

    /// Process a subdirectory.
    fn process_sub_dir(&mut self, et: &mut ExifTool, info: &TagRef, sub: &SubDir, val: PStr) {
        let (start, base) = sub_dir_base(et, sub);
        let base = base.unwrap_or(0);
        let mut dir = DirInfo {
            data_pt: Some(val),
            data_len: Some(self.size),
            dir_start: Some(start),
            dir_len: Some(self.size - start),
            dir_name: sub.dir_name.clone().filter(PStr::truthy).or_else(|| info.name_opt()),
            dir_id: Some(Sv::Str(self.tag.clone())),
            multi: sub.get("Multi").defined().map(|v| v.to_int()),
            data_pos: Some(-base),
            base: Some(self.data_pos + base), // (needed for IsOffset tags in binary data)
            ..DirInfo::default()
        };
        for name in ["HasData", "IgnoreProp"] {
            dir.set(name, sub.get(name));
        }
        if info.flag("BlockExtract") {
            dir.set("BlockInfo", info);
        }
        if sub.byte_order.as_ref().is_some_and(|o| o.starts_with(b"Little")) {
            set_byte_order("II");
        }
        let old_group1 = et.set_group1.clone();
        if sub.tag_table.as_ref().is_some_and(|t| *t == "Image::ExifTool::QuickTime::Track") {
            self.track += 1;
            et.set_group1 = Some(format!("Track{}", self.track).into());
        }
        let table = sub_dir_table(sub);
        let proc = sub_dir_proc(sub, table);
        if self.size > start {
            // delay processing of ipco box until after all other boxes
            if self.tag == "ipco" && !et.qt.is_item_property {
                et.qt.item_properties = Some((dir, table, proc));
                et.vprint(0, format!("{}[Process ipco box later]", et.indent));
            } else if self.fast < 2 || info.maker_notes().unwrap_or(0) == 0 {
                et.process_directory_with(&mut dir, table, proc.as_ref());
            }
        }
        if self.tag == "stbl" {
            // process sample data when exiting SampleTable box if extracting embedded
            if self.ee || self.hash {
                stream::process_samples(et);
            }
        } else if self.tag == "minf" {
            et.set("HandlerType", ""); // reset handler type at end of media info box
        }
        et.set_group1 = old_group1;
        set_byte_order("MM");
    }

    /// Handle atoms containing 'data' tags
    /// (currently ignore contained atoms: 'itif', 'name', etc.).
    fn read_data_atoms(&mut self, et: &mut ExifTool, info: &TagRef, val: &PStr) -> Vec<Option<PStr>> {
        let mut found = Vec::new();
        let mut pos = 0;
        while pos + 16 <= self.size {
            let mut len = be32(val, pos);
            let kind = val.substr(pos + 4, 4);
            let flags = be32(val, pos + 8);
            let (country, lang) = (be16(val, pos + 12), be16(val, pos + 14));
            if pos + len > self.size || len == 0 {
                break;
            }
            let mut value = Sv::Undef;
            let mut format = info.format().filter(PStr::truthy);
            if kind == "data" && len >= 16 {
                pos += 16;
                len -= 16;
                (value, format) = read_data(et, info, val.substr(pos, len), flags);
            }
            let mut lang_info = None;
            if let Some(code) = get_lang_code(lang, country, false).filter(|_| country != 0 || lang != 0) {
                // get tagInfo for other language
                lang_info = get_lang_info_qt(et, info, &code);
                // save other language tag ID's so we can delete later if necessary
                if let Some(t) = &lang_info {
                    let mut others = info.get("OtherLang");
                    others.push(t.id().to_sv());
                    info.set("OtherLang", others);
                }
            }
            let lang_info = lang_info.as_ref().unwrap_or(info);
            if self.verbose {
                let name = pdata!("QuickTime.pm/qtFlags").lookup_int(flags);
                let name = name.map_or(String::new(), |n| format!(" ({})", n.text()));
                // (the type is part of the format string)
                let extra = [b", Type='", &kind[..], b"', Flags=0x%x%s, Lang=0x%.4x"].concat();
                let parms = Parms {
                    value: if value.is_ref() { Some(Sv::Str(value.data())) } else { value.clone().defined() },
                    data_pt: Some(val.clone()),
                    data_pos: Some(self.data_pos),
                    start: Some(pos),
                    size: Some(len),
                    format,
                    index: self.index,
                    extra: Some(sprintf(&extra, &[flags.into(), name.into(), lang.into()])),
                    ..Parms::default()
                };
                et.verbose_info(Some(&TagId::from(&self.tag)), Some(lang_info), &parms);
            }
            if value.is_defined() {
                // use "Keys" in path instead of ItemList if this was defined by a Keys tag
                // (the only reason for this is to have "Keys" in the family 5 group name)
                // Note that the Keys group is specifically set by the ProcessKeys routine,
                // even though this tag would be in the ItemList table
                let is_keys = info.groups().is_some_and(|g| g.name(1) == "Keys");
                let old = et.path.last_mut().filter(|_| is_keys).map(|d| std::mem::replace(d, "Keys".into()));
                found.push(et.found_tag(lang_info, value));
                if let (Some(old), Some(dir)) = (old, et.path.last_mut()) {
                    *dir = old;
                }
            }
            pos += len;
        }
        found
    }

    /// Parse international text to extract all languages.
    fn read_international_text(&mut self, et: &mut ExifTool, info: &TagRef, val: &PStr) -> Vec<Option<PStr>> {
        let mut found = Vec::new();
        let size = self.size;
        let mut pos = 0;
        if let Some(format) = info.format().filter(PStr::truthy) {
            let v = read_value(val, 0, &format, None, Some(val.len() as i64));
            found.push(et.found_tag(info, v));
            pos = size;
        }
        // size of the header, if there is only one string
        let header = info.int("IText");
        loop {
            let (mut len, lang);
            if header >= 6 {
                if pos + header > size {
                    break;
                }
                pos += header;
                lang = be16(val, pos - 2);
                len = size - pos;
            } else {
                if pos + 4 > size {
                    break;
                }
                (len, lang) = (be16(val, pos), be16(val, pos + 2));
                pos += 4;
                // according to the QuickTime spec (ref 12), $len should include
                // 4 bytes for length and type words, but nobody (including
                // Apple, Pentax and Kodak) seems to add these in, so try
                // to allow for either
                if pos + len > size {
                    len -= 4;
                    if pos + len > size || len < 0 {
                        break;
                    }
                }
            }
            // ignore any empty entries (or null padding) after the first
            if len == 0 {
                continue;
            }
            let mut text = val.substr(pos, len);
            let (lang, enc) = self.text_language(lang, &mut text);
            if !info.flag("NoDecode") {
                // (also remove any trailing nulls, eg. 3gp tags)
                text = trim_null(et.decode(&text, &enc.to_text()), true);
            }
            if header > 6 {
                // add back extra bytes (eg. 'rtng' box)
                let n = header - 6;
                text = [&val.substr(pos - n - 2, n)[..], &text].concat().into();
            }
            let lang_info = lang.filter(PStr::truthy).and_then(|l| get_lang_info_qt(et, info, &l));
            found.push(et.found_tag(lang_info.as_ref().unwrap_or(info), text));
            pos += len;
        }
        found
    }

    /// Language and character set of a string in international text. (A mark for the byte order
    /// is removed from the text.)
    fn text_language(&self, lang: i64, text: &mut PStr) -> (Option<PStr>, PStr) {
        if (lang >= 0x400 && lang != 0x7fff) || text.starts_with(b"\xfe\xff") {
            // convert language code to ASCII (ignore read-only bit),
            // may be either UTF-8 or UTF-16BE
            let lang = unpack_lang(lang, false);
            return match text.strip_prefix(b"\xfe\xff") {
                Some(t) => {
                    *text = t.into();
                    (lang, "UTF16".into())
                }
                None => (lang, "UTF8".into()),
            };
        }
        // this is a Macintosh language code
        // a language code of 0 is Macintosh english, so treat as default
        let lang = match lang {
            // for the default language code of 0x0000, use UTF-8 instead
            // of the CharsetQuickTime setting if obviously UTF8
            0 if is_utf8(text, false) > 0 => return (None, "UTF8".into()),
            0 => None,
            // technically, ISO 639-2 doesn't have a 2-character
            // equivalent for 'und', but use 'un' anyway
            0x7fff => Some("un".into()),
            _ => {
                // use Font.pm to look up language string
                require("Image::ExifTool::Font");
                let langs = pdata!("Image::ExifTool::Font::ttLang").lookup("Macintosh");
                langs.and_then(|l| l.lookup_int(lang)).map(|l| l.to_pstr())
            }
        };
        // the spec says only "Macintosh text encoding", but
        // allow this to be configured by the user
        (lang, self.charset.clone())
    }

    /// Extract the value of an atom that contains nothing else.
    fn read_simple_value(&mut self, et: &mut ExifTool, info: &TagRef, mut val: Sv) -> Option<PStr> {
        let format = info.format().filter(PStr::truthy);
        if let Some(f) = &format {
            let data = val.to_pstr();
            val = read_value(&data, 0, f, info.count(), Some(data.len() as i64));
        }
        let old_base = et.base;
        if info.flag("SetBase") {
            et.base = self.data_pos;
        }
        let is_ref = val.is_ref();
        let key = et.found_tag(info, val);
        et.base = old_base;
        // decode if necessary (NOTE: must be done after RawConv)
        if let Some(key) = key.as_ref().filter(|_| {
            format.is_none_or(|f| f.starts_with(b"string"))
                && info.unknown() == 0
                && info.value_conv().is_none()
                && !info.binary()
                && !is_ref
        }) {
            if let Some(Sv::Str(v)) = et.value.get(key).cloned() {
                if v.len() <= 65536 && !v.is_ascii() {
                    // the encoding of this is not specified, so use CharsetQuickTime
                    // unless the string is valid UTF-8
                    let enc = if is_utf8(&v, false) > 0 { "UTF8".into() } else { self.charset.to_text() };
                    let text = et.decode(&v, &enc);
                    et.value.insert(key.clone(), Sv::Str(text));
                }
            }
        }
        key
    }
}

/// File type for the major brand of an 'ftyp' atom, or for the compatible brands if this
/// isn't known. Empty if there is none.
fn file_type_for_brand(brand: &PStr, data: &PStr) -> PStr {
    let known = pdata!("QuickTime.pm/ftypLookup").lookup(brand);
    if let Some(c) = known.and_then(|n| rx!(r"\(\.(\w+)").captures(n.bytes())) {
        return c.pstr(1);
    }
    // check compatible brands (the first one is always skipped)
    let brands = data.get(12..).unwrap_or(&[]).as_chunks::<4>().0;
    let has = |list: &[&[u8; 4]]| brands.iter().any(|b| list.contains(&b));
    if has(&[b"mp41", b"mp42", b"avc1"]) {
        "MP4".into()
    } else if has(&[b"f4v "]) {
        "F4V".into()
    } else if has(&[b"qt  "]) {
        "MOV".into()
    } else {
        PStr::EMPTY
    }
}

/// Value of a 'data' atom and its format, if it is a number.
///
/// Format flags (ref 12):
/// 0x0=binary, 0x1=UTF-8, 0x2=UTF-16, 0x3=ShiftJIS,
/// 0x4=UTF-8  0x5=UTF-16, 0xd=JPEG, 0xe=PNG,
/// 0x15=signed int, 0x16=unsigned int, 0x17=float,
/// 0x18=double, 0x1b=BMP, 0x1c='meta' atom
fn read_data(et: &mut ExifTool, info: &TagRef, data: PStr, flags: i64) -> (Sv, Option<PStr>) {
    let mut format = info.format().filter(PStr::truthy);
    if let Some(enc) = pdata!("Image::ExifTool::QuickTime::stringEncoding").lookup_int(flags) {
        // handle all string formats
        let text = et.decode(&data, enc.text());
        // (shouldn't be null terminated, but some software writes it anyway)
        return (Sv::Str(if info.binary() { text } else { trim_null(text, false) }), format);
    }
    let len = data.len() as i64;
    match &format {
        None => format = quicktime_format(flags, len).map(PStr::from),
        Some(f) => {
            // adjust integer to available length (but not int64)
            if let Some(c) = rx!(r"^int\d+([us])$").captures(f) {
                let size = match len {
                    1 => "int8",
                    2 => "int16",
                    4 => "int32",
                    _ => "",
                };
                if !size.is_empty() {
                    format = Some([size.as_bytes(), &c[1]].concat().into());
                }
            }
        }
    }
    let value = match &format {
        Some(f) => read_value(&data, 0, f, info.count(), Some(len)),
        // make binary data a scalar reference unless a ValueConv exists
        None if info.value_conv().is_none() => Sv::bin(data),
        None => Sv::Str(data),
    };
    (value, format)
}
