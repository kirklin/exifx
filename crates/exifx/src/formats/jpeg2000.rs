// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Jpeg2000.pm`: JPEG 2000 images, the container of JPEG XL images, and C2PA
//! metadata (JUMBF) in many kinds of files.
//!
//! All of these consist of "boxes": a length, a type of four characters, and the contents,
//! which may be other boxes. [`Boxes`] goes through a list of boxes, either in a file or in
//! memory. When writing, each box is copied, changed or dropped, and new ones are added in
//! front of the image data or at the end of the file.

use super::jxl;
use crate::engine::binary::{be32, get32u, get8u, read_value_rat, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::dirs::TagLookup;
use crate::engine::jpeg::add_j2c_markers;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{add_tag_to_table, get_tag_table, make_description, table, Table};
use crate::engine::tag::{SubDir, TagId, TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::{ExifTool, FxIndexMap};
use crate::pdata;
use crate::perl::brotli::{bro, unbro, MAX_LEN};
use crate::perl::eval::Vars;
use crate::perl::pstr::substr;
use crate::perl::{tr, PStr, Sv};
use crate::rx;
use crate::write::writer::TagsById;

crate::subs! { "Image::ExifTool::Jpeg2000" =>
    Process ProcessJP2 = process_jp2;
    Process ProcessJUMBF = process_jumbf;
    Process ProcessJUMB = process_jumb;
    Process ProcessJUMD = process_jumd;
    Both ProcessJpeg2000Box = (process_boxes, write_boxes);
    Both ProcessBrotli = (process_brotli, write_brotli);
}

/// What the functions of this module remember while a file is processed.
#[derive(Default)]
struct State {
    /// `jumd_level`: number of the JUMBF sub-document on each level. (There is also a member
    /// with this name since conditions in the tag table use it.)
    level: Vec<i64>,
    /// `JUMBFLabel`: name for the tags in the current JUMBF box.
    label: Option<PStr>,
    /// `AddJp2Tags`, `AddJp2Dirs`: tags and directories that must be created.
    add_tags: TagsById,
    add_dirs: FxIndexMap<PStr, Option<PStr>>,
}

/// Top-level boxes containing image data (`%isImageData`).
fn is_image_data(id: &[u8]) -> bool {
    matches!(id, b"jp2c" | b"jxlp" | b"jxlc")
}

/// Header of a box with some contents.
pub(super) fn box_header(len: usize, id: &[u8]) -> Vec<u8> {
    [&(len as u32 + 8).to_be_bytes()[..], id].concat()
}

// ---- JUMBF ---------------------------------------------------------------------------------

/// Read JUMBF box to keep track of sub-document numbers.
///
/// @perl Image::ExifTool::Jpeg2000::ProcessJUMB
fn process_jumb(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    if let Some(n) = et.state::<State>().level.last_mut() {
        *n += 1; // increment current sub-document number
    } else {
        et.doc_count += 1; // new top-level sub-document
        let n = et.doc_count;
        et.state::<State>().level.push(n);
        et.set("jumd_level", 1);
        et.set_group0 = Some("JUMBF".into());
    }
    let level = &mut et.state::<State>().level;
    let doc = level.iter().map(i64::to_string).collect::<Vec<_>>().join("-");
    level.push(0);
    et.doc_num = doc.into();
    process_boxes(et, dir, table);
    et.doc_num = Sv::Undef;
    let state = et.state::<State>();
    state.label = None;
    state.level.pop();
    if state.level.len() < 2 {
        state.level.clear();
        et.delete("jumd_level");
        et.set_group0 = None;
    }
    1
}

/// Read JUMBF description box (ref https://github.com/thorfdbg/codestream-parser).
///
/// @perl Image::ExifTool::Jpeg2000::ProcessJUMD
fn process_jumd(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.len();
    et.verbose_dir("JUMD", Some(0), Some(end - pos));
    et.state::<State>().label = None;
    if dir.len() < 17 {
        et.warn("Truncated JUMD directory");
        return 0;
    }
    et.handle_tag(table, "type", data.substr(pos, 16));
    pos += 16;
    let flags = get8u(&data, pos);
    pos += 1;
    et.handle_tag(table, "toggles", flags);
    if flags & 0x02 != 0 {
        // label exists?
        let rest = data.slice(pos.max(0) as usize..);
        let Some(len) = rest.iter().position(|&b| b == 0) else {
            et.warn("Missing JUMD label terminator");
            return 0;
        };
        let name = rest.slice(..=len);
        et.handle_tag(table, "label", name.clone());
        pos += name.len() as i64;
        et.state::<State>().label = Some(tag_name(&name));
    }
    if flags & 0x04 != 0 {
        // ID exists?
        if pos + 4 > end {
            et.warn("Missing JUMD ID");
            return 0;
        }
        et.handle_tag(table, "id", get32u(&data, pos));
        pos += 4;
    }
    if flags & 0x08 != 0 {
        // signature exists?
        if pos + 32 > end {
            et.warn("Missing JUMD signature");
            return 0;
        }
        et.handle_tag(table, "sig", data.substr(pos, 32));
        pos += 32;
    }
    let more = end - pos;
    if more >= 8 {
        // (may find c2sh box hiding after JUMD record)
        let mut private = DirInfo {
            data_pt: Some(data),
            data_len: dir.data_len,
            dir_start: Some(pos),
            dir_len: Some(more),
            dir_name: Some("JUMDPrivate".into()),
            ..DirInfo::default()
        };
        et.process_directory(&mut private, crate::engine::table::table("Jpeg2000::Main"));
    } else if more != 0 {
        et.warn_minor(format!("Extra data in JUMD box {more} bytes)"), 1);
    }
    1
}

/// Make a tag name from the label of a JUMBF box, which ends with a null byte.
fn tag_name(label: &PStr) -> PStr {
    // capitalize characters after illegal characters
    let name = rx!(r"[^-_a-zA-Z0-9]([a-z])").replace_all(label, |m| m.pstr(1).to_ascii_uppercase().into());
    let name = tr::keep(name.as_ref().unwrap_or(label), b"-_a-zA-Z0-9"); // remove other illegal characters
    let name = rx!("__").replace(&name, |_| "_".into()).unwrap_or(name); // collapse double underlines
    let name = name.ucfirst(); // capitalize first letter
    let name = rx!("C2pa").replace(&name, |_| "C2PA".into()).unwrap_or(name); // capitalize C2PA
    if name.len() < 2 {
        return [&b"Tag"[..], &name].concat().into(); // must at least 2 characters long
    }
    name
}

/// Read meta information from a C2PA/JUMBF file.
///
/// @perl Image::ExifTool::Jpeg2000::ProcessJUMBF
fn process_jumbf(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check to be sure this is a valid JPG2000 file
    let Some(header) = raf.read_exact(20).filter(|_| raf.seek(0, 0)) else { return 0 };
    let Some(m) = rx!(r"^.{4}jumb\0.{3}jumd(.{4})").captures(&header) else { return 0 };
    et.set_file_type_to(Some(if &m[1] == b"c2pa" { "C2PA" } else { "JUMBF" }), None, None);
    let mut dir = DirInfo { dir_name: Some("JUMBF".into()), ..DirInfo::from_raf(&raf) };
    et.process_directory(&mut dir, table("Jpeg2000::Main"))
}

// ---- Brotli --------------------------------------------------------------------------------

/// What [`brotli_warn`] is about.
#[derive(Clone, Copy, PartialEq)]
enum Coding {
    Encoding,
    Decoding,
}

/// Warn about error in Brotli compression/decompression.
///
/// @perl Image::ExifTool::Jpeg2000::BrotliWarn
fn brotli_warn(et: &mut ExifTool, id: &PStr, what: Coding) {
    let (verb, module) = match what {
        Coding::Encoding => ("encoding", "Compress"),
        Coding::Decoding => ("decoding", "Uncompress"),
    };
    et.warn(format!("Error {verb} '{id}' brob box"));
    et.warn(format!("Try updating to IO::{module}::Brotli 0.004 or later"));
}

/// Contents of a 'brob' box.
struct Brotli {
    /// Type of the uncompressed box: "Exif", "xml " or "jumb"
    id: PStr,
    data: PStr,
}

impl Brotli {
    /// Uncompress a 'brob' box. Returns `None` with a warning if this isn't possible.
    fn read(et: &mut ExifTool, data: &PStr) -> Option<Brotli> {
        let id = data.substr(0, 4);
        let known = match &id.to_ascii_lowercase()[..] {
            b"exif" => "Exif",
            b"xml " => "xml ",
            b"jumb" => "jumb",
            _ => {
                et.warn_minor("Unknown Brotli box type", 1);
                return None;
            }
        };
        if id != known {
            et.warn(format!("Incorrect case for Brotli '{id}' data (should be '{known}')"));
        }
        let id: PStr = known.into();
        match unbro(&data.slice(4..), MAX_LEN) {
            Some(data) => Some(Brotli { id, data: data.into() }),
            None => {
                brotli_warn(et, &id, Coding::Decoding);
                None
            }
        }
    }

    /// Directory with the metadata. `None` (with a warning) if the header is wrong.
    fn dir_info(&self, et: &mut ExifTool) -> Option<DirInfo> {
        // (the name is necessary for block read/write)
        let mut dir = DirInfo { data_pt: Some(self.data.clone()), ..DirInfo::default() };
        if self.id == "xml " {
            dir.dir_name = Some("XMP".into());
        } else if self.id == "Exif" {
            let start = 4 + if self.data.len() > 4 { be32(&self.data, 0) } else { 0 };
            if start > self.data.len() as i64 {
                et.warn("Corrupted Brotli 'Exif' data");
                return None;
            }
            dir.dir_name = Some("EXIF".into());
            dir.dir_start = Some(start);
        }
        Some(dir)
    }

    /// Write the metadata. Returns the new contents of the box before compression.
    fn write(&self, et: &mut ExifTool, mut dir: DirInfo, table: Table) -> Option<PStr> {
        match &self.id[..] {
            b"xml " => {
                if et.options.compress.truthy() {
                    dir.set("Compact", 1); // (no need to add padding if writing compressed)
                }
                et.write_directory(&mut dir, table)
            }
            b"Exif" => {
                let code = find_code("Image::ExifTool::WriteTIFF");
                // add back header word
                et.write_directory_with(&mut dir, table, Some(&code)).map(|d| match d.is_empty() {
                    true => d,
                    false => [&[0; 4], &d[..]].concat().into(),
                })
            }
            _ => None, // (can't yet write JUMBF)
        }
    }
}

/// Read Brotli-encoded metadata.
/// (ref https://libjxl.readthedocs.io/en/latest/api_decoder.html)
///
/// @perl Image::ExifTool::Jpeg2000::ProcessBrotli
fn process_brotli(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    if data.len() <= 4 {
        return 0;
    }
    et.verbose_dir([&b"Uncompressed Brotli '"[..], &data[..4], b"'"].concat(), None, None);
    let Some(brotli) = Brotli::read(et, &data) else { return 1 };
    if et.verbose() > 2 {
        et.verbose_dump(&brotli.data, DumpOpts { prefix: format!("{}  ", et.indent), ..DumpOpts::default() });
    }
    let Some(mut dir) = brotli.dir_info(et) else { return 1 };
    let name = match &brotli.id[..] {
        b"xml " => "Image::ExifTool::XMP::ProcessXMP",
        b"Exif" => "Image::ExifTool::ProcessTIFF",
        _ => "Image::ExifTool::Jpeg2000::ProcessJUMB", // (untested)
    };
    et.call_process(&find_code(name), &mut dir, table);
    1
}

/// Write Brotli-encoded metadata. Returns the new contents of the box, which aren't compressed
/// if the Compress option is 0, or `None` if nothing changed.
fn write_brotli(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    let data = dir.data();
    if data.len() <= 4 {
        return None;
    }
    let brotli = Brotli::read(et, &data)?;
    let compress = et.options.compress.clone();
    let changed = et.w.changed;
    let new = match brotli.dir_info(et) {
        Some(dir) => brotli.write(et, dir, table).filter(|_| et.w.changed != changed)?,
        // (corrupted data is compressed again too, but this isn't used because nothing changed)
        None => brotli.data.clone(),
    };
    // rewrite as uncompressed if Compress option is set to 0 (or '')
    if compress.is_defined() && !compress.truthy() {
        return Some(new);
    }
    let Some(new) = bro(&new) else {
        brotli_warn(et, &brotli.id, Coding::Encoding);
        return None;
    };
    et.vprint(0, format!("  Writing Brotli-compressed {}\n", brotli.id));
    Some([&brotli.id[..], &new].concat().into())
}

// ---- creating boxes ------------------------------------------------------------------------

/// Create new JPEG 2000 boxes when writing.
/// (Currently only supports adding top-level Writable JPEG2000 tags and certain UUID boxes.)
/// Returns false if there was a write error.
///
/// @perl Image::ExifTool::Jpeg2000::CreateNewBoxes
fn create_new_boxes(et: &mut ExifTool, out: &OutFile) -> bool {
    if jxl::has_jbrd(et) {
        return true; // completely different logic if jbrd box exists (grrr)
    }
    let state = et.state::<State>();
    let tags = std::mem::take(&mut state.add_tags);
    let dirs = std::mem::take(&mut state.add_dirs);
    // add JPEG2000 tags
    let mut tags: Vec<(PStr, TagRef)> = tags.into_iter().map(|(id, tag)| (id.to_pstr(), tag)).collect();
    tags.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, tag) in tags {
        let Some(nv) = et.get_new_value_hash(&tag, None) else { continue };
        // (native JPEG2000 information is always preferred, so don't check IsCreating)
        if !tag.is_list() && et.is_overwriting(&nv, None) <= 0 || nv.edit_only.get() {
            continue;
        }
        for val in et.get_new_value_list(&nv) {
            let val = val.to_pstr();
            if !out.write(box_header(val.len(), &tag.id().to_pstr())) || !out.write(&val) {
                return false;
            }
            et.w.changed += 1;
            et.verbose_value(format!("+ Jpeg2000:{}", tag.name()), &val.into(), "");
        }
    }
    // add UUID boxes (and/or JXL Exif/XML boxes)
    let mut names: Vec<PStr> = dirs.into_keys().collect();
    names.sort();
    names.iter().all(|name| match &name[..] {
        // handle JPEG XL XMP and EXIF
        b"xml " | b"Exif" => create_metadata_box(et, out, name),
        _ => create_uuid_box(et, out, name),
    })
}

/// Create the box with the XMP or EXIF of a JPEG XL image.
fn create_metadata_box(et: &mut ExifTool, out: &OutFile, id: &PStr) -> bool {
    let is_exif = id == "Exif";
    let name = if is_exif { "EXIF" } else { "XMP" };
    let list = table("Jpeg2000::Main").info_list(id.clone());
    let Some(tag) = list.get(usize::from(!is_exif)) else { return true }; // (hack for stupid JXL XMP)
    let sub = tag.sub_dir().unwrap_or_default();
    let mut dir =
        DirInfo { dir_name: Some(name.into()), parent: Some(id.clone()), ..DirInfo::default() };
    let compress = et.flag("IsJXL") && et.options.compress.truthy();
    if compress {
        dir.set("Compact", 1);
    }
    let sub_table = table(if is_exif { "Exif::Main" } else { "XMP::Main" });
    let new = et.write_directory_with(&mut dir, sub_table, sub.write_proc.as_ref());
    let Some(new) = new.filter(|d| !d.is_empty()) else { return true };
    // not sure why, but EXIF box is padded with leading 0's in my sample
    let pad: &[u8] = if is_exif { &[0; 4] } else { b"" };
    let data = [pad, &new].concat();
    if compress {
        // create as Brotli-compressed metadata
        match bro(&data) {
            Some(d) => {
                et.vprint(0, format!("  Writing Brotli-compressed {name}\n"));
                return out.write(box_header(d.len() + 4, b"brob")) && out.write(id) && out.write(d);
            }
            None => brotli_warn(et, id, Coding::Encoding),
        }
    }
    out.write(box_header(data.len(), id)) && out.write(data)
}

/// UUIDs for writable UUID directories by tag name (`%uuid`). An empty one or "0" flags a
/// warning.
fn known_uuid(name: &[u8]) -> Option<PStr> {
    pdata!("Jpeg2000.pm/uuid").lookup(name).map(|n| n.to_pstr())
}

/// Create a UUID box.
fn create_uuid_box(et: &mut ExifTool, out: &OutFile, name: &PStr) -> bool {
    let Some(uuid) = known_uuid(name).filter(PStr::truthy) else { return true };
    for tag in table("Jpeg2000::Main").info_list("uuid").iter().filter(|t| t.name() == *name) {
        let Some(sub) = tag.sub_dir() else { continue };
        let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else { continue };
        // remove "UUID-" from start of directory name to allow appropriate
        // directories to be written as a block
        let dir_name = sub.dir_name.clone().filter(PStr::truthy).unwrap_or(name.clone());
        let mut dir = DirInfo {
            dir_name: Some(without_prefix(&dir_name)),
            parent: Some("JP2".into()),
            ..DirInfo::default()
        };
        let new = et.write_directory_with(&mut dir, sub_table, sub.write_proc.as_ref());
        if let Some(new) = new.filter(|d| !d.is_empty()) {
            return out.write(box_header(new.len() + 16, b"uuid")) && out.write(uuid) && out.write(new);
        }
    }
    true
}

/// `s/^UUID-//`
fn without_prefix(name: &PStr) -> PStr {
    name.strip_prefix(b"UUID-").map_or_else(|| name.clone(), PStr::from)
}

/// Create Color Specification Box. Returns true on success.
///
/// @perl Image::ExifTool::Jpeg2000::CreateColorSpec
fn create_color_spec(et: &mut ExifTool, out: &OutFile) -> bool {
    let mut get = |tag: &str| et.get_new_values(tag).into_iter().next().filter(Sv::is_defined);
    let method = get("Jpeg2000:ColorSpecMethod").filter(Sv::truthy).map(|m| m.to_text());
    let precedence = get("Jpeg2000:ColorSpecPrecedence").map_or(0, |v| v.to_int());
    let approximation = get("Jpeg2000:ColorSpecApproximation").map_or(0, |v| v.to_int());
    let icc = get("ICC_Profile");
    let space = get("Jpeg2000:ColorSpace");
    let data = get("Jpeg2000:ColorSpecData");
    let method = match (method, &icc, &space, &data) {
        (Some(m), ..) => m,
        (_, Some(p), ..) if p.truthy() => "2".into(),
        (_, _, Some(_), _) => "1".into(),
        (.., Some(_)) => "4".into(),
        _ => {
            et.warn("Color space not defined");
            return false;
        }
    };
    let (method, data) = match &method[..] {
        "1" => (1, space.map(|s| PStr::from(&(s.to_int() as u32).to_be_bytes())).ok_or("Must specify ColorSpace")),
        "2" => (2, icc.map(|p| p.data()).ok_or("Must specify ICC_Profile")),
        "3" => (3, icc.map(|p| p.data()).ok_or("Must specify ICC_Profile")),
        "4" => (4, data.map(|d| d.data()).ok_or("Must specify ColorSpecData")),
        _ => (0, Err("Unknown ColorSpecMethod")),
    };
    let data: PStr = match data {
        Ok(d) => d,
        Err(msg) => {
            et.warn(msg);
            return false;
        }
    };
    let head = [method, precedence as u8, approximation as u8];
    if !out.write(box_header(data.len() + 3, b"colr")) || !out.write(head) || !out.write(data) {
        return false;
    }
    et.w.changed += 1;
    et.vprint(1, "    + Jpeg2000:ColorSpec\n");
    true
}

// ---- reading and writing of boxes ----------------------------------------------------------

/// Why a list of boxes can't be processed to its end.
enum Problem {
    Truncated,
    /// Error when writing the new file (reported elsewhere)
    Write,
    Other(&'static str),
    /// Error that was reported already
    Reported,
}

/// What to do with the 'colr' boxes when writing the JPEG 2000 header.
#[derive(Clone, Copy, PartialEq)]
enum Color {
    Keep,
    /// A new box must be written after the 'ihdr' box
    Create,
    /// It was written, so the old boxes are removed
    Created,
}

/// Box that is being processed.
struct Current {
    id: PStr,
    /// Length of the header: 8, or 16 with an extended length
    header: i64,
    /// Position of the contents in the data
    value: i64,
    len: i64,
}

/// A list of boxes in a file or in memory.
struct Boxes {
    table: Table,
    /// File, if the boxes aren't in memory
    raf: Option<Raf>,
    out: Option<OutFile>,
    /// All boxes, or a part of the current box if reading from a file
    data: PStr,
    /// `DataPos`, `DataLen` and `Base` of this data
    data_pos: i64,
    data_len: Option<i64>,
    base: i64,
    pos: i64,
    end: i64,
    verbose: bool,
    hashing: bool,
    color: Color,
}

/// Read JPEG 2000 boxes, or write them to a file. Returns 1 on success, or -1 on write error.
///
/// @perl Image::ExifTool::Jpeg2000::ProcessJpeg2000Box
fn process_boxes(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    if dir.data_pt.is_some() {
        if et.flag("IsWriting") {
            // hack necessary to write Jpeg2000 directory in other file types (eg. C2PA in TIFF)
            return i64::from(write_boxes(et, dir, table).is_some());
        }
        save_block(et, dir);
    }
    let writing = dir.data_pt.is_none() && dir.out_file.is_some();
    match Boxes::new(et, dir, table).run(et, dir) {
        Err(()) if writing => -1,
        _ => 1,
    }
}

/// Write JPEG 2000 boxes that are in memory. Returns the new data, or `None` if there was an
/// error.
fn write_boxes(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    dir.data_pt.as_ref()?;
    let out = OutFile::mem();
    let mut boxes = Boxes::new(et, dir, table);
    boxes.out = Some(out.clone());
    // determine if we will be writing colr box
    let has = |et: &mut ExifTool, tag: &str| et.get_new_values(tag).first().is_some_and(Sv::is_defined);
    if dir.name() == "JP2Header"
        && (["ColorSpecMethod", "ColorSpecPrecedence", "ColorSpace", "ColorSpecApproximation", "ColorSpecData"]
            .iter()
            .any(|tag| has(et, tag))
            || et.get_new_values("ICC_Profile").first().is_some_and(Sv::truthy))
    {
        boxes.color = Color::Create;
    }
    boxes.verbose = false; // (must not set verbose flag when writing!)
    boxes.run(et, dir).ok()?;
    Some(out.take())
}

/// Save C2PA JUMBF as a block if requested.
fn save_block(et: &mut ExifTool, dir: &DirInfo) {
    if let Some(data) = dir.data_pt.as_ref().filter(|_| dir.name() == "JUMBF") {
        if et.req_tag_lookup.contains(&b"jumbf"[..]) && !dir.flag("NoBlockSave") {
            et.found_tag("JUMBF", Sv::bin(data.substr(dir.start(), dir.dir_len.unwrap_or(0))));
        }
    }
}

impl Boxes {
    fn new(et: &mut ExifTool, dir: &DirInfo, table: Table) -> Boxes {
        let raf = if dir.data_pt.is_none() { dir.raf.clone() } else { None };
        let out = dir.out_file.clone().filter(|_| raf.is_some());
        let start = dir.start();
        Boxes {
            table,
            data: dir.data(),
            data_pos: dir.pos(),
            data_len: dir.data_len,
            base: dir.base(),
            pos: start,
            end: start + dir.dir_len.unwrap_or(0),
            verbose: et.options.verbose.truthy() && out.is_none(),
            // do hash if requested, but only for top-level image data
            hashing: et.image_hash.is_some() && raf.is_some() && out.is_none(),
            color: Color::Keep,
            raf,
            out,
        }
    }

    /// Process all boxes, and report problems.
    fn run(&mut self, et: &mut ExifTool, dir: &mut DirInfo) -> Result<(), ()> {
        if self.verbose {
            et.verbose_dir(dir.name(), None, None);
        }
        let result = loop {
            match self.next_box(et, dir) {
                Ok(true) => {}
                Ok(false) => break Ok(()),
                Err(e) => break Err(e),
            }
        };
        if jxl::has_jbrd(et) && !matches!(result, Err(Problem::Reported)) {
            et.error("Internal error. jbrd not processed");
            jxl::forget_jbrd(et);
        }
        let msg = match result {
            Ok(()) => return Ok(()),
            Err(Problem::Write | Problem::Reported) => return Err(()),
            Err(Problem::Truncated) => "Truncated JPEG 2000 box",
            Err(Problem::Other(msg)) => msg,
        };
        if self.out.is_some() {
            et.error(msg);
        } else {
            et.warn(msg);
        }
        Err(())
    }

    fn write(&self, data: impl AsRef<[u8]>) -> Result<(), Problem> {
        match &self.out {
            Some(out) if !out.write(data.as_ref()) => Err(Problem::Write),
            _ => Ok(()),
        }
    }

    /// Read a box from the file, or move to the next one in memory, and process it. Returns
    /// false at the end.
    fn next_box(&mut self, et: &mut ExifTool, dir: &mut DirInfo) -> Result<bool, Problem> {
        if let Some(raf) = &self.raf {
            self.data_pos = raf.tell() - self.base;
            self.data = raf.read(8);
            (self.pos, self.end) = (0, 8);
            if self.data.len() != 8 {
                if !self.data.is_empty() {
                    return Err(Problem::Truncated);
                }
                return self.create_new_boxes(et).map(|_| false);
            }
        } else if self.pos >= self.end - 8 {
            return if self.pos == self.end { Ok(false) } else { Err(Problem::Truncated) };
        }
        let mut len = be32(&self.data, self.pos); // (length includes header and data)
        let id = self.data.substr(self.pos + 4, 4);
        // (ftbl box contains flst boxes with absolute file offsets, not currently handled)
        if self.out.is_some() {
            if id == "ftbl" {
                et.error("Can't yet handle fragmented JPX files");
                return Err(Problem::Reported);
            }
            if id == "colr" && self.color != Color::Keep {
                // remove old colr boxes if necessary
                if self.color == Color::Created {
                    // (we did successfully write the new colr box)
                    et.vprint(1, "    - Jpeg2000:ColorSpec\n");
                    if self.raf.is_some() {
                        et.error("Unexpected top-level 'colr' box");
                    }
                    et.w.changed += 1;
                    if len < 8 {
                        return Err(Problem::Other("Invalid JPEG 2000 box length")); // (avoid an endless loop)
                    }
                    self.pos += len;
                    return Ok(true);
                }
                et.warn("Out-of-order colr box encountered");
                self.color = Color::Keep;
            }
        }
        self.pos += 8; // move to end of box header
        let mut header = 8;
        if len == 1 {
            // box header contains an additional 8-byte integer for length
            if let Some(more) = self.raf.as_ref().and_then(|raf| raf.read_exact(8)) {
                self.data = [&self.data[..], &more].concat().into();
                self.end = 16;
            }
            if self.pos > self.end - 8 {
                return Err(Problem::Truncated);
            }
            if be32(&self.data, self.pos) != 0 {
                return Err(Problem::Other("Can't currently handle JPEG 2000 boxes > 4 GB"));
            }
            header = 16;
            len = be32(&self.data, self.pos + 4) - header; // length of remaining box data
            self.pos += 8; // move to end of extended-length box header
        } else if len == 0 {
            if self.raf.is_some() {
                self.last_box(et, &id)?;
                return Ok(false); // (ignore the rest of the file when reading)
            }
            len = self.end - self.pos; // data runs to end of file
        } else {
            len -= header; // length of remaining box data
        }
        if len < 0 {
            return Err(Problem::Other("Invalid JPEG 2000 box length"));
        }
        self.known_box(et, dir, Current { id, header, value: self.pos, len })?;
        self.pos += len;
        Ok(true)
    }

    fn create_new_boxes(&self, et: &mut ExifTool) -> Result<(), Problem> {
        match &self.out {
            Some(out) if !create_new_boxes(et, out) => Err(Problem::Write),
            _ => Ok(()),
        }
    }

    /// Process a box that extends to the end of the file.
    fn last_box(&self, et: &mut ExifTool, id: &PStr) -> Result<(), Problem> {
        let Some(raf) = &self.raf else { return Ok(()) };
        if self.out.is_some() {
            self.create_new_boxes(et)?;
            // copy over the rest of the file
            self.write(&self.data)?;
            loop {
                let buff = raf.read(65536);
                if buff.is_empty() {
                    return Ok(());
                }
                self.write(buff)?;
            }
        }
        if self.verbose {
            let from = self.data_pos + self.base + self.pos;
            let text = format!("' (offset 0x{from:04x} to end of file)\n");
            et.vprint(0, [et.indent.as_bytes(), b"- Tag '", id, text.as_bytes()].concat());
        }
        if self.hashing && is_image_data(id) {
            et.image_data_hash(raf, None, Some(&id.to_text()), false);
        }
        Ok(())
    }

    /// Skip a box without a tag definition, or read it and process its contents.
    fn known_box(&mut self, et: &mut ExifTool, dir: &mut DirInfo, mut cur: Current) -> Result<(), Problem> {
        let id = TagId::from(cur.id.clone());
        let mut lookup = et.find_tag_info(self.table, &id, None, None, None);
        if matches!(lookup, TagLookup::None) && !self.verbose {
            // no need to process this box
            return self.skip_box(et, &cur);
        }
        if let Some(raf) = self.raf.clone() {
            // read the box data
            self.data_pos = raf.tell() - self.base;
            self.data = raf.read_exact(cur.len).ok_or(Problem::Truncated)?;
            if self.hashing && is_image_data(&cur.id) {
                if let Some(hash) = &mut et.image_hash {
                    hash.add(&self.data);
                }
                et.vprint(0, format!("{}(ImageDataHash: {} bytes of {} data)\n", et.indent, cur.len, cur.id));
            }
            cur.value = 0;
            self.data_len = Some(cur.len);
            let is_image = cur.id == "jxlc" || cur.id == "jxlp" && self.data.first().is_some_and(|b| b & 0x80 != 0);
            if is_image && jxl::has_jbrd(et) {
                // read/write jbrd-affected metadata now that we have everything we need
                jxl::finish_jbrd(et, dir);
            }
        } else if cur.value + cur.len > self.end {
            return Err(Problem::Truncated);
        }
        if matches!(lookup, TagLookup::NeedValue) {
            // the value was required for a Condition
            let val = Sv::Str(self.data.substr(cur.value, cur.len.min(128)));
            lookup = et.find_tag_info(self.table, &id, Some(&val), None, None);
        }
        let mut tag = lookup.found();
        if let (true, Some(tag)) = (self.out.is_some(), &tag) {
            if self.is_deleted(et, tag, &cur) {
                return Ok(());
            }
        }
        if let Some(t) = &tag {
            // create new tag for JUMBF data values with name corresponding to JUMBFLabel
            let label = et.state::<State>().label.clone();
            if let Some(label) = label.filter(|_| !t.is_sub_dir() || t.flag("BlockExtract")) {
                tag = Some(self.named_by_label(t, &label, &cur.id));
            }
        }
        if self.verbose {
            let parms = Parms {
                table: Some(self.table),
                addr: Some(cur.value + self.data_pos + self.base),
                ..Parms::at(&self.data, cur.value, cur.len)
            };
            et.verbose_info(Some(&id), tag.as_ref(), &parms);
        }
        match tag {
            Some(tag) => match tag.sub_dir() {
                Some(sub) => self.sub_directory(et, &tag, &sub, cur),
                None => self.value(et, &tag, &cur),
            },
            None => self.copy_box(&cur),
        }
    }

    /// Skip a box, or copy it to the new file.
    fn skip_box(&self, et: &mut ExifTool, cur: &Current) -> Result<(), Problem> {
        match (&self.raf, &self.out) {
            (Some(raf), Some(_)) => {
                self.write(&self.data)?;
                self.write(raf.read_exact(cur.len).ok_or(Problem::Truncated)?)
            }
            (Some(raf), None) if self.hashing && is_image_data(&cur.id) => {
                et.image_data_hash(raf, Some(cur.len), Some(&cur.id.to_text()), false);
                Ok(())
            }
            (Some(raf), None) if !raf.seek(cur.len, 1) => Err(Problem::Other("Seek error")),
            (None, Some(_)) => self.write(substr(&self.data, cur.value - cur.header, cur.len + cur.header)),
            _ => Ok(()),
        }
    }

    /// Copy a box that has been read.
    fn copy_box(&self, cur: &Current) -> Result<(), Problem> {
        if self.out.is_none() {
            return Ok(());
        }
        self.write(box_header(cur.len as usize, &cur.id))?;
        self.write(substr(&self.data, cur.value, cur.len))
    }

    /// Delete all UUID boxes and any writable box if deleting all information. Returns true if
    /// the box must not be written.
    fn is_deleted(&self, et: &mut ExifTool, tag: &TagRef, cur: &Current) -> bool {
        if cur.id == "uuid" && et.w.del_group.contains_key(&b"*"[..]) {
            et.vprint(0, format!("  Deleting {}\n", tag.name()));
            et.w.changed += 1;
            return true;
        }
        if !tag.is_writable() {
            return false;
        }
        let deleting = et.w.del_group.contains_key(&b"Jpeg2000"[..])
            || et.get_new_value_hash(tag, None).is_some_and(|nv| et.is_overwriting(&nv, None) != 0);
        if deleting {
            let val = self.data.substr(cur.value, cur.len);
            et.verbose_value(format!("- Jpeg2000:{}", tag.name()), &val.into(), "");
            et.w.changed += 1;
        } else if !tag.is_list() {
            et.state::<State>().add_tags.shift_remove(&TagId::from(cur.id.clone()));
        }
        deleting
    }

    /// Copy of a tag definition with a name made from the label of the JUMBF box.
    fn named_by_label(&self, tag: &TagRef, label: &PStr, id: &PStr) -> TagRef {
        let new = TagInfo::clone(tag);
        let name: PStr = [&label[..], &tag.str("JUMBF_Suffix").unwrap_or_default()].concat().into();
        let text = make_description(&name, None);
        new.set("Description", rx!("C2 PA").replace(&text, |_| "C2PA".into()).unwrap_or(text));
        new.set_name(name);
        let new = add_tag_to_table(self.table, PStr::from([b"_JUMBF_", &label[..]].concat()), new, false);
        new.delete("Protected"); // (must do this so -j -b returns JUMBF binary data)
        new.set_id(id.clone());
        new
    }

    /// Process a box that contains a directory.
    fn sub_directory(&mut self, et: &mut ExifTool, tag: &TagRef, sub: &SubDir, cur: Current) -> Result<(), Problem> {
        let (mut start, mut len) = (cur.value, cur.len);
        if let Some(expr) = &sub.start {
            let mut vars = Vars::et();
            vars.set("valuePtr", cur.value);
            vars.set_ref("dataPt", Sv::Str(self.data.clone()));
            start = et.run_int(expr, &mut vars);
            len -= start - cur.value;
            if len < 0 {
                (start, len) = (cur.value, 0);
            }
        }
        let name = sub.dir_name.clone().filter(PStr::truthy).unwrap_or(tag.name());
        let mut dir = DirInfo {
            parent: Some("JP2".into()),
            data_pt: Some(self.data.clone()),
            data_pos: Some(-start), // (relative to Base)
            data_len: self.data_len,
            dir_start: Some(start),
            dir_len: Some(len),
            // remove "UUID-" prefix to allow appropriate directories to be written as a block
            dir_name: Some(without_prefix(&name)),
            out_file: self.out.clone(),
            base: Some(self.base + self.data_pos + start),
            ..DirInfo::default()
        };
        // I have seen 'brob' ID's with funny cases, so standardize these
        let real_id: PStr = match &self.data.substr(0, 4).to_ascii_lowercase()[..] {
            b"xml " if cur.id == "brob" => "xml ".into(),
            b"exif" if cur.id == "brob" => "Exif".into(),
            _ => cur.id.clone(),
        };
        // completely different logic if jbrd box exists in JXL (grrr)
        if (real_id == "xml " || real_id == "Exif") && jxl::has_jbrd(et) {
            jxl::defer_box(et, &real_id, &cur.id, &self.data);
            if self.verbose {
                et.vprint(2, format!("{}  (deferred processing)\n", et.indent));
            }
            return Ok(()); // process later
        }
        let sub_table = sub.tag_table.as_ref().and_then(get_tag_table).unwrap_or(self.table);
        let uuid = known_uuid(&tag.name());
        if self.out.is_some() {
            return self.write_sub_directory(et, dir, SubBox { tag, sub, sub_table, uuid, real_id, start, len, cur });
        }
        // extract as a block if specified
        if tag.flag("BlockExtract") {
            dir.set("BlockInfo", Sv::Tag(tag.clone()));
        }
        if uuid.is_some_and(|u| u == "0") {
            et.warn(format!("Reading non-standard {} box", tag.name()));
        }
        if et.process_directory_with(&mut dir, sub_table, sub.process_proc.as_ref()) == 0 {
            if sub_table == self.table {
                return Err(Problem::Other("JPEG 2000 format error"));
            }
            et.warn(format!("Error processing {} box", tag.name()));
        }
        Ok(())
    }

    /// Edit a box that contains a directory, or copy it.
    fn write_sub_directory(&mut self, et: &mut ExifTool, mut dir: DirInfo, b: SubBox) -> Result<(), Problem> {
        let mut new = None;
        let mut id = b.cur.id.clone();
        // part of the data in front of the directory
        let mut prefix = self.data.substr(b.cur.value, b.start - b.cur.value);
        let is_jxl = et.flag("IsJXL");
        let is_metadata = b.real_id == "Exif" || b.real_id == "xml " && is_jxl;
        // only edit writable UUID, Exif and jp2h boxes
        if b.uuid.as_ref().is_some_and(PStr::truthy)
            || is_metadata
            || id == "jp2h" && et.w.edits_dir("jp2h")
        {
            let compress = et.options.compress.clone();
            dir.parent = Some(b.real_id.clone());
            if is_jxl && compress.truthy() {
                dir.set("Compact", 1);
            }
            let changed = et.w.changed;
            new = et.write_directory_with(&mut dir, b.sub_table, b.sub.write_proc.as_ref());
            if et.w.changed == changed {
                new = None;
            }
            if new.as_ref().is_some_and(|d| d.is_empty()) {
                return Ok(()); // deleting the box
            }
            // compress JXL EXIF or XMP metadata if requested
            if let (Some(data), true) = (&new, is_jxl && is_metadata && compress.is_defined()) {
                if compress.truthy() && id != "brob" {
                    // rewrite as a Brotli-compressed 'brob' box
                    let pad: &[u8] = if id == "Exif" { &[0; 4] } else { b"" };
                    match bro(&[pad, data].concat()) {
                        Some(d) => {
                            et.vprint(0, format!("  Writing Brotli-compressed {id}\n"));
                            new = Some([&id[..], &d].concat().into());
                            id = "brob".into();
                            prefix = PStr::EMPTY;
                            et.w.changed += 1;
                        }
                        None => brotli_warn(et, &id, Coding::Encoding),
                    }
                } else if !compress.truthy() && id == "brob" {
                    // (in this case, write_brotli has returned uncompressed data,
                    //  so change to the uncompressed 'xml ' or 'Exif' box type)
                    et.vprint(0, format!("  Writing uncompressed {}\n", b.real_id));
                    id = b.real_id.clone();
                    prefix = PStr::EMPTY;
                    et.w.changed += 1;
                }
            }
        } else if id == "jbrd" && jxl::has_jbrd(et) {
            // process jbrd now and write later
            et.process_directory(&mut dir, b.sub_table);
            return Ok(());
        } else if b.uuid.is_some() {
            et.warn_minor(format!("Not editing {} box", b.tag.name()), 1);
        }
        // remove this directory from our create list
        let add_dirs = &mut et.state::<State>().add_dirs;
        add_dirs.shift_remove(&b.real_id); // (eg. 'Exif' or 'xml ')
        if id == "brob" {
            // (can't make tag Name 'XMP' or 'Exif' for Brotli-compressed tags because it
            //  would break the logic in WriteDirectory(), so we do a lookup here instead)
            match &b.real_id[..] {
                b"xml " => add_dirs.shift_remove(&b"XMP"[..]),
                b"Exif" => add_dirs.shift_remove(&b"EXIF"[..]),
                _ => {
                    crate::perl::num::warn_undef("delete");
                    None
                }
            };
        } else {
            add_dirs.shift_remove(&b.tag.name()); // (eg. 'EXIF' or 'XMP')
        }
        // use old box data if not changed
        let new = new.unwrap_or_else(|| self.data.substr(b.start, b.len));
        self.write(box_header(prefix.len() + new.len(), &id))?;
        self.write(prefix)?;
        self.write(new)?;
        // write new colr box immediately after ihdr
        if self.color != Color::Keep && id == "ihdr" {
            // (shouldn't be multiple ihdr boxes, but just in case, write only 1)
            let created = match (&self.out, self.color) {
                (Some(out), Color::Create) => create_color_spec(et, out),
                _ => false,
            };
            self.color = if created { Color::Created } else { Color::Keep };
        }
        Ok(())
    }

    /// Extract the value of a box, or copy the box.
    fn value(&self, et: &mut ExifTool, tag: &TagRef, cur: &Current) -> Result<(), Problem> {
        if self.out.is_some() {
            return self.copy_box(cur);
        }
        // only save tag values if Format was specified
        let Some(format) = tag.format().filter(PStr::truthy) else { return Ok(()) };
        let (val, rational) = read_value_rat(&self.data, cur.value, format, None, Some(cur.len));
        if val.is_defined() {
            let key = et.found_tag(tag, val);
            // save Rational value
            if let (Some(key), Some(r)) = (key, rational) {
                et.tag_extra.entry(key).or_default().rational = Some(r);
            }
        }
        Ok(())
    }
}

/// A box with a directory that may be changed.
struct SubBox<'a> {
    tag: &'a TagRef,
    sub: &'a SubDir,
    sub_table: Table,
    /// Entry of `%uuid` for this tag
    uuid: Option<PStr>,
    /// Type of the box after decompression
    real_id: PStr,
    /// Position and length of the directory in the data
    start: i64,
    len: i64,
    cur: Current,
}

// ---- files ---------------------------------------------------------------------------------

/// Read/write meta information from a JPEG 2000 image. Returns 1 on success, 0 if this wasn't a
/// valid JPEG 2000 file, or -1 on write error.
///
/// @perl Image::ExifTool::Jpeg2000::ProcessJP2
pub(super) fn process_jp2(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check to be sure this is a valid JPG2000 file
    let Some(header) = raf.read_exact(12) else { return 0 };
    let is_jxl = et.flag("IsJXL");
    if !matches!(&header[..], b"\0\0\0\x0cjP  \x0d\x0a\x87\x0a" | b"\0\0\0\x0cjP\x1a\x1a\x0d\x0a\x87\x0a") && !is_jxl {
        if !header.starts_with(b"\xff\x4f\xff\x51\0") {
            return 0; // check for JP2 codestream format
        }
        if dir.out_file.is_some() {
            et.error("Writing of J2C files is not yet supported");
            return 0;
        }
        add_j2c_markers(); // add J2C markers if not done already
        et.set_file_type_to(Some("J2C"), None, None);
        raf.seek(0, 0);
        return et.process_jpeg(dir, None); // decode with JPEG processor
    }
    if let Some(out) = &dir.out_file {
        if !out.write(header) {
            return -1;
        }
        let mut tags = TagsById::default(); // (don't add JP2 tags in JXL files)
        if jxl::has_jbrd(et) {
            // JXL with jbrd box (grrr)
            et.init_write_dirs("JPEG", None, None); // will assemble JPEG file for writing
            et.w.add_dirs.shift_remove(&b"ICC_Profile"[..]); // can't add ICC_Profile
        } else if is_jxl {
            init_write_dirs(et, pdata!("Jpeg2000.pm/jxlMap"));
        } else {
            init_write_dirs(et, pdata!("Jpeg2000.pm/jp2Map"));
            tags = et.get_new_tag_info_hash(&[table("Jpeg2000::Main")]);
        }
        // save list of directories to create
        let dirs = et.w.add_dirs.clone(); // (make a copy)
        let state = et.state::<State>();
        state.add_tags = tags;
        state.add_dirs = dirs;
    } else {
        // recognize JPX and JPM as unique types of JP2
        let buff = raf.read(12);
        let brand = buff.get(8..12).filter(|_| &buff[4..8] == b"ftyp");
        let file_type = match brand {
            Some(b"jpx ") => Some("JPX"),
            Some(b"jpm ") => Some("JPM"),
            Some(b"jxl ") => Some("JXL"),
            Some(b"jph ") => Some("JPH"),
            _ => None,
        };
        raf.seek(-(buff.len() as i64), 1);
        et.set_file_type_to(file_type, None, None);
    }
    set_order(Order::Big); // JPEG 2000 files are big-endian
    let mut boxes = DirInfo {
        dir_name: Some("JP2".into()),
        out_file: dir.out_file.clone(),
        ..DirInfo::from_raf(&raf)
    };
    et.process_directory(&mut boxes, table("Jpeg2000::Main"))
}

fn init_write_dirs(et: &mut ExifTool, map: crate::data::Node) {
    if let Some(map) = map.to_sv().as_hash() {
        et.init_write_dirs_map(&map, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_labels() {
        // (values from Perl)
        for (label, name) in [
            ("c2pa.assertions\0", "C2PAAssertions"),
            ("urn:uuid:F9168C5E-CEB2-4faa\0", "UrnUuidF9168C5E-CEB2-4faa"),
            ("stds.schema-org.CreativeWork__1\0", "StdsSchema-orgCreativeWork_1"),
            ("a\0", "TagA"),
            ("\0", "Tag"),
            ("adobe.crypto  c2pa c2pa\0", "AdobeCryptoC2PAC2pa"),
        ] {
            assert_eq!(tag_name(&label.into()), name);
        }
    }
}
