// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteQuickTime.pl`: writing files made of atoms, such as QuickTime and MP4 videos
//! and HEIC images.
//!
//! | Module | Contents |
//! |---|---|
//! | this one | the walk through the atoms ([`write_atoms`]), which changes and adds tags |
//! | [`keys`] | 'keys' boxes with the names of tags |
//! | [`items`] | metadata in the items of HEIC and AVIF files |
//! | [`media`] | changes of the media data, and the offsets that refer to it |
//! | [`values`] | formats of values, languages |
//!
//! All atoms except for 'mdat' are written to memory first. The offsets that refer to the media
//! data are collected at the same time (see [`ChunkOffset`]), and fixed when the length of the
//! atoms is known.

pub mod items;
pub mod keys;
pub mod media;
pub mod values;

use crate::data::Node;
use crate::engine::binary::{be16, be32, get16u, get32u, read_value, set_byte_order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{get_tag_table, is_set_up, require, sub_dir_table, table, Entry, Table};
use crate::engine::tag::{code_from_sv, SubDir, TagId, TagRef};
use crate::engine::{ExifTool, FxIndexMap};
use crate::formats::quicktime::convert::{get_lang_code, printable_tag_id, quicktime_format, unpack_lang};
use crate::formats::quicktime::items::{parse_item_prop_assoc, warn_unsorted};
use crate::formats::quicktime::{identify_trailers, sub_dir_base, trim_null, Trailer};
use crate::perl::{num, PStr, Sv};
use crate::write::new_value::NvRef;
use crate::write::values::write_value;
use crate::write::writer::TagsById;
use crate::{pdata, rx};
use keys::{keys_group, media_name, source_tag, Keys};
use media::{Chunk, ChunkOffset, ChunkOffsets, Edit, OffsetKind};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use values::{data_type, format_qt_value, get_lang_info, pack_lang_code};

crate::subs! { "Image::ExifTool::QuickTime" =>
    Write WriteQuickTime = write_quicktime;
    Write WriteKeys = keys::write_keys;
    Write WriteNextbase = |et, dir, _| keys::write_nextbase(et, dir);
    Process WriteMOV = |et, dir, _| write_mov(et, dir);
    Lang GetLangInfo = |_, tag, lang| {
        require(PERL_FILE);
        get_lang_info(tag, Some(&lang.into()))
    };
    Check CheckQTValue = |_, tag, val| {
        require(PERL_FILE);
        values::check_qt_value(tag, val)
    };
    Val ConvInvISO6709 = |_, a| values::conv_inv_iso6709(&arg(a)).into();
    Val PrintInvGPSCoordinates = |_, a| values::print_inv_gps_coordinates(&arg(a)).into();
}

fn arg(args: &[Sv]) -> PStr {
    args.first().map(Sv::to_pstr).unwrap_or_default()
}

/// The tag tables are changed when this file is loaded: see [`on_load`].
const PERL_FILE: &str = "Image/ExifTool/WriteQuickTime.pl";

/// Numeric code for default ('und') language
const UND_LANG: i64 = 0x55c4;

/// Maximum size of atom to read into memory (100 MB)
const MAX_READ_LEN: i64 = 100_000_000;

/// Changes made to the QuickTime tables when `WriteQuickTime.pl` is loaded: mark UserData tags
/// that don't have ItemList counterparts as Preferred, and set Preferred to 0 for any Avoid-ed
/// tag. Also, for now, set Writable to 0 for any tag with a RawConv and no RawConvInv.
pub fn on_load() {
    let mut preferred = HashSet::new();
    // (Tags that only have a name get a definition when their table is set up. This is done first, except
    // when all tables are loaded for a list. Then the names of ItemList tags don't matter for them.)
    let is_set_up = is_set_up("Image::ExifTool::QuickTime::UserData");
    let user_data = table("QuickTime::UserData");
    let only_names = user_data.keys().into_iter().filter(|id| !is_set_up && user_data.is_only_name(id));
    for t in only_names.filter_map(|id| user_data.info(id)) {
        t.set("Preferred", 1);
    }
    let single_tags = |name| {
        let table = table(name);
        table.keys().into_iter().filter_map(move |id| table.entry(id)?.single().cloned())
    };
    // (returns true for tags that are avoided)
    let check = |t: &TagRef| {
        if t.raw_conv().is_some() && t.raw_conv_inv().is_none() {
            t.set_writable("0");
        }
        if t.avoid() {
            t.set("Preferred", 0);
        }
        t.avoid()
    };
    for t in single_tags("QuickTime::ItemList") {
        if !check(&t) && t.get("Preferred").defined().is_none_or(|p| p.truthy()) {
            preferred.insert(t.name());
        }
    }
    for t in single_tags("QuickTime::UserData") {
        if !check(&t) && !t.has("Preferred") && !preferred.contains(&t.name()) {
            t.set("Preferred", 1);
        }
    }
}

// ---- state ----------------------------------------------------------------------------

/// What is known about the file being written.
#[derive(Default)]
pub struct State {
    /// `DirMap`: parent of each directory in this type of file
    dir_map: Option<Node>,
    /// `DidTag`: new values that have been written
    did_tag: HashSet<*const crate::write::new_value::NewValue>,
    /// Entries of the 'keys' boxes by the name of their group
    keys: HashMap<&'static str, Keys>,
    /// `QtDataRef`: data references of the current track
    data_refs: Option<Vec<DataRef>>,
    /// `QtDataFlg`: where the media data of the last track is: 0x01=in this file,
    /// 0x02=in some other file
    data_flag: i64,
    /// `AssumedDataRef`: it is assumed to be in this file
    assumed_data_ref: bool,
    /// `mdatEdit`: changes of the media data
    edits: Option<Vec<Edit>>,
}

impl State {
    fn did(&self, nv: &NvRef) -> bool {
        self.did_tag.contains(&Rc::as_ptr(nv))
    }

    fn set_did(&mut self, nv: &NvRef) {
        self.did_tag.insert(Rc::as_ptr(nv));
    }
}

/// Reference to a file with media data.
struct DataRef {
    /// Type: "alis", "rsrc", "url "
    kind: PStr,
    /// Version and flags
    flags: i64,
}

impl DataRef {
    /// Is the data in the file being written?
    fn is_this_file(&self) -> bool {
        self.flags == 1 && self.kind != "rsrc"
    }
}

/// Place of a box in the data being written.
#[derive(Clone, Copy, Debug)]
pub struct BoxPos {
    pos: i64,
    len: i64,
    /// Version of a new 'iref' box
    version: Option<i64>,
}

/// Boxes that have been written, by their type. (Only the last one of each type.)
#[derive(Default)]
pub struct Boxes(FxIndexMap<PStr, BoxPos>);

impl Boxes {
    fn get(&self, tag: &str) -> Option<&BoxPos> {
        self.0.get(tag.as_bytes())
    }

    fn insert(&mut self, tag: impl Into<PStr>, place: BoxPos) {
        self.0.insert(tag.into(), place);
    }
}

/// The file or atom can't be written. (The reason has been stored as an error.)
#[derive(Debug)]
pub struct Fail;

/// Why the loop over the atoms ends.
enum Stop {
    /// Nothing else to do
    Last,
    /// There is an error that could possibly be due to an unknown trailer
    Problem(PStr),
    /// Give up
    Fail,
}

impl From<Fail> for Stop {
    fn from(_: Fail) -> Stop {
        Stop::Fail
    }
}

fn problem(msg: impl Into<PStr>) -> Stop {
    Stop::Problem(msg.into())
}

/// What to do with an atom.
enum Edited {
    /// Copy it
    Keep,
    /// Copy it with this data, which was changed by the function for the directory
    KeepSorted(PStr),
    /// Don't write it
    Drop,
    /// Replace its data. The offsets in it are relative to its start.
    New(PStr, Vec<ChunkOffset>),
}

/// What to create for new tags in the groups for keys.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CreateKeys {
    No,
    /// New directories
    Dirs,
    /// The same if the track contains audio or video (which isn't known yet)
    TrackDirs,
    /// New tags in the item list
    Tags,
}

/// Definition of a tag to add.
enum NewTag {
    One(TagRef),
    /// The one that applies must be looked up.
    Conditional,
}

/// An atom that has been read.
struct Atom {
    /// Size, tag ID, and extended size if there is one
    header: Vec<u8>,
    /// Size without the header
    size: i64,
    data: PStr,
}

// ---- the atoms of a directory ---------------------------------------------------------

/// The atoms of a file or of another atom, and the state while they are rewritten.
struct Atoms {
    raf: Raf,
    table: Table,
    /// Data of the containing atom. `None` if reading from a file.
    data: Option<PStr>,
    dir_name: PStr,
    dir_id: PStr,
    parent: PStr,
    dir_base: i64,
    /// The atoms may contain 'data' atoms
    has_data: bool,

    /// `$curPath`, `$writePath`: path of this directory, and the one where a directory with
    /// this name is created
    path: PStr,
    write_path: PStr,
    keys_group: &'static str,
    keys_path: &'static str,
    create_keys: CreateKeys,
    /// New tags may be created here
    can_create: bool,
    /// `$delGrp`: this group is being deleted
    delete_group: bool,
    /// New tags for this directory
    new_tags: TagsById,
    /// Those in other languages, by the ID of the tag for the default language
    lang_tags: HashMap<PStr, BTreeMap<PStr, TagRef>>,

    /// Atoms that have been written
    out: Vec<u8>,
    offsets: Vec<ChunkOffset>,
    /// `%boxPos`: where these atoms are
    boxes: Boxes,
    /// `%didDir`: IDs of the tags with a sub-directory that have been found
    did_dir: HashSet<PStr>,
    /// `%writeLast`: atoms to write after the media data, by their order
    write_last: BTreeMap<PStr, Vec<u8>>,
    /// Media data
    mdat: Vec<Chunk>,
    trailer: Option<Box<Trailer>>,
    /// Terminator at the end of the atoms
    terminator: Option<PStr>,

    /// Number of the atom in an 'ipco' box
    index: Option<i64>,
    /// Number of atoms that are left, if it is limited
    count: Option<i64>,
    /// Number of tracks
    track: i64,
    /// Number of tags that have been deleted without a message
    deleted: i64,
    /// ID of the current atom, and of the last one that is known
    tag: PStr,
    last_tag: PStr,
    /// Position of the current atom
    last_pos: i64,
}

/// Write the atoms in another atom. Returns `None` if this isn't possible.
///
/// @perl Image::ExifTool::QuickTime::WriteQuickTime
pub fn write_quicktime(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    require(PERL_FILE);
    let data = dir.data_pt.clone()?;
    let mut atoms = Atoms::new(et, dir, table, Raf::from_data(data));
    atoms.rewrite(et).ok()?;
    if !atoms.write_last.is_empty() {
        et.error("Internal error: WriteLast not on top-level atom!\n");
    }
    if let Some(offsets) = &dir.chunk_offsets {
        offsets.borrow_mut().append(&mut atoms.offsets);
    }
    Some(atoms.out.into())
}

/// Write the atoms of a file. Returns false if there was a write error.
fn write_atoms(et: &mut ExifTool, dir: &DirInfo, table: Table) -> bool {
    let (Some(raf), Some(out)) = (&dir.raf, &dir.out_file) else { return false };
    // check for trailer at end of file
    let trailer = match identify_trailers(raf) {
        Ok(t) => t,
        Err(msg) => {
            et.error(msg);
            return true;
        }
    };
    let mut atoms = Atoms::new(et, dir, table, raf.clone());
    atoms.trailer = trailer;
    match atoms.rewrite(et).and_then(|()| atoms.move_media_data(et)) {
        Ok(()) => atoms.write_file(et, out),
        Err(Fail) => true,
    }
}

impl Atoms {
    fn new(et: &mut ExifTool, dir: &DirInfo, table: Table, raf: Raf) -> Atoms {
        let dir_name = dir.name();
        let path = PStr::from(et.path.join(&b'-'));
        if dir.start() != 0 {
            raf.seek(dir.start(), 1); // skip header if it exists
        }
        // (note: these won't be correct now if we haven't yet processed the Media box,
        // but in this case they won't be needed until after we set them properly below)
        let keys_group = keys_group(et);
        let keys_path = if keys_group == "Keys" { "MOV-Movie" } else { "MOV-Movie-Track" };
        let count = table.var("ATOM_COUNT").defined().map(|n| n.to_int());
        let mut atoms = Atoms {
            raf,
            table,
            data: dir.data_pt.clone(),
            dir_id: dir.dir_id.as_ref().map(Sv::to_pstr).unwrap_or_default(),
            parent: dir.parent(),
            dir_base: dir.base(),
            has_data: dir.flag("HasData"),
            write_path: write_path(et, &dir_name),
            path,
            keys_group,
            keys_path,
            create_keys: CreateKeys::No,
            can_create: false,
            delete_group: false,
            new_tags: TagsById::default(),
            lang_tags: HashMap::new(),
            out: Vec::new(),
            offsets: Vec::new(),
            boxes: Boxes::default(),
            did_dir: HashSet::new(),
            write_last: BTreeMap::new(),
            mdat: Vec::new(),
            trailer: None,
            terminator: None,
            index: (dir_name == "ItemPropertyContainer").then_some(0),
            count,
            track: 0,
            deleted: 0,
            tag: PStr::EMPTY,
            last_tag: PStr::EMPTY,
            last_pos: 0,
            dir_name,
        };
        atoms.find_new_tags(et);
        if atoms.path == atoms.write_path || atoms.create_keys != CreateKeys::No {
            atoms.can_create = true;
            // (must check the appropriate Keys delete flag if this is a Keys ItemList)
            let group = match atoms.create_keys {
                CreateKeys::No => atoms.dir_name.clone(),
                _ => keys_group.into(),
            };
            atoms.delete_group = et.w.deletes(group);
        }
        atoms
    }

    /// Get new tags to edit/create in this directory.
    fn find_new_tags(&mut self, et: &mut ExifTool) {
        let path = self.path.to_text().into_owned();
        let in_track = path.starts_with("MOV-Movie-Track");
        let track_keys = et.w.adds_dir("AudioKeys") || et.w.adds_dir("VideoKeys");
        // hack to create Keys directories if necessary (its containing Meta is in a different
        // location)
        if et.w.adds_dir("Keys") && matches!(&path[..], "MOV-Movie" | "MOV-Movie-Meta") {
            self.create_keys = CreateKeys::Dirs; // create new Keys directories
        } else if track_keys && matches!(&path[..], "MOV-Movie-Track" | "MOV-Movie-Track-Meta") {
            self.create_keys = CreateKeys::TrackDirs; // (must wait until MediaType is known)
        } else if path == "MOV-Movie-Meta-ItemList"
            || (in_track && path == "MOV-Movie-Track-Meta-ItemList" && media_name(et).is_some())
        {
            self.create_keys = CreateKeys::Tags; // create new Keys tags
            self.find_new_keys(et);
        } else {
            self.new_tags = et.get_new_tag_info_hash(&[self.table]);
            // make lookup of language tags for each ID
            for (id, t) in &self.new_tags {
                if let Some(source) = source_tag(t).filter(|_| has_lang(t)) {
                    let tags = self.lang_tags.entry(source.id().to_pstr()).or_default();
                    tags.insert(id.to_pstr(), t.clone());
                }
            }
        }
    }

    /// Add new tag entries for existing Keys tags, now that we know their ID's.
    fn find_new_keys(&mut self, et: &mut ExifTool) {
        let new_tags = et.get_new_tag_info_hash(&[table(&format!("QuickTime::{}", self.keys_group))]);
        let Some(keys) = et.qt.writing.keys.get(self.keys_group) else { return };
        // first make lookup to convert Keys tagInfo ref to index number
        let index_of = |t: &TagRef| {
            let is_kept = |i: &i64| keys.new_index(*i).is_some_and(|n| n != 0);
            keys.info.iter().rev().find(|(i, info)| Rc::ptr_eq(info, t) && is_kept(i)).map(|(i, _)| *i)
        };
        for (tag, t) in new_tags {
            let Some(index) = index_of(&t).or_else(|| index_of(&source_tag(&t)?)) else { continue };
            let mut id = (index as u32).to_be_bytes().to_vec();
            if let Some(lang) = t.lang_code().filter(PStr::truthy) {
                // add to lookup of language tags we are writing with this ID
                self.lang_tags.entry(id[..].into()).or_default().insert(tag.to_pstr(), t.clone());
                id.push(b'-');
                id.extend_from_slice(&lang);
            }
            self.new_tags.insert(PStr::from(id).into(), t);
        }
    }

    /// Write all atoms to memory.
    fn rewrite(&mut self, et: &mut ExifTool) -> Result<(), Fail> {
        if self.dir_name == "ItemProperties" {
            self.read_property_associations(et);
        }
        // loop through all atoms at this level
        loop {
            match self.write_next(et) {
                Ok(()) => {}
                Err(Stop::Last) => break,
                Err(Stop::Problem(msg)) => {
                    self.find_unknown_trailer(et, msg)?;
                    break;
                }
                Err(Stop::Fail) => return Err(Fail),
            }
        }
        if self.deleted != 0 {
            let s = if self.deleted == 1 { "" } else { "s" };
            et.vprint(0, format!("  [deleting {} {} tag{s}]\n", self.deleted, self.dir_name));
        }
        self.add_new(et);
        // write HEIC metadata after top-level 'meta' box has been processed if editing this
        // information
        if self.path == "MOV-Meta" && et.w.edits_dir("ItemInformation") {
            let edits = items::write_item_info(et, &mut self.boxes, &mut self.out, &mut self.offsets);
            if let Some(edits) = edits {
                if et.qt.writing.edits.is_some() {
                    et.error("Multiple top-level Meta containers");
                }
                et.qt.writing.edits = Some(edits);
            }
        }
        // write out any necessary terminator
        if let Some(term) = self.terminator.take().filter(|_| !self.out.is_empty()) {
            self.out.extend_from_slice(&term);
        }
        if self.dir_name == "Meta" {
            self.finish_meta(et);
        }
        Ok(())
    }

    /// Delete an empty Meta box, and temporary Keys variables after Meta is processed.
    fn finish_meta(&mut self, et: &mut ExifTool) {
        // delete any Meta box with no useful information (ie. only 'hdlr','keys','lang','ctry')
        let empty = pdata!("WriteQuickTime.pl/emptyMeta");
        let names: Option<Vec<&str>> = self.boxes.0.keys().map(|tag| Some(empty.lookup(tag)?.text())).collect();
        if let Some(mut names) = names {
            if !names.is_empty() {
                names.sort_unstable();
                et.vprint(0, format!("  Deleting {}", names.join("+")));
            }
            self.out.clear();
        }
        if self.path == format!("{}-Meta", self.keys_path) {
            // prevent creation of another Meta for Keys tags
            et.w.add_dirs.shift_remove(self.keys_group.as_bytes());
            et.qt.writing.keys.remove(self.keys_group);
        }
    }

    /// Read ahead to parse item property associations if this is 'iprp' ItemProperties
    /// (necessary to determine which properties belong to primary item in HEIC file).
    fn read_property_associations(&mut self, et: &mut ExifTool) {
        let pos = self.raf.tell();
        while let Some(header) = self.raf.read_exact(8) {
            let size = be32(&header, 0) - 8; // (atom size without 8-byte header)
            if size < 0 {
                break;
            }
            if header[4..] == *b"ipma" {
                if let Some(data) = self.raf.read_exact(size) {
                    parse_item_prop_assoc(et, &data);
                }
                break;
            }
            self.raf.seek(size, 1);
        }
        self.raf.seek(pos, 0);
    }

    /// Current length of the data being written
    fn out_len(&self) -> i64 {
        self.out.len() as i64
    }

    /// Process the next atom. The result is `Ok` if others may follow it.
    fn write_next(&mut self, et: &mut ExifTool) -> Result<(), Stop> {
        if let Some(i) = &mut self.index {
            *i += 1;
        }
        self.last_pos = self.raf.tell();
        // stop processing if we reached a known trailer
        if let Some(t) = self.trailer.take_if(|t| self.last_pos >= t.start) {
            // account for 'inst' atom at end of file that looks like an Insta260 trailer
            if self.tag != "inst" || t.name != "Insta360" {
                let is_ok = self.last_pos == t.start;
                let msg = format!("Corrupted {} trailer", t.name);
                self.trailer = Some(t);
                return Err(if is_ok { Stop::Last } else { problem(msg) });
            }
            self.last_pos = t.start + t.len;
        }
        if self.table.contains(&self.tag) {
            self.last_tag = self.tag.clone(); // keep track of last known tag
        }
        if let (Some(count), Some(data)) = (&mut self.count, &self.data) {
            *count -= 1;
            if *count < 0 {
                // stop processing now and just copy the rest of the atom
                self.out.extend_from_slice(&data.substr(self.raf.tell(), data.len() as i64));
                return Err(Stop::Last);
            }
        }
        let Some((mut header, size)) = self.read_header(et)? else { return Ok(()) };
        if self.is_skipped(et, &header, size)? {
            return Ok(());
        }
        // read the atom data (but only first 64kB if data is huge)
        let data = self.raf.read(if size > MAX_READ_LEN { 0x10000 } else { size });
        if data.len() as i64 != size {
            self.check_garbage(et, header.len() as i64, size, data.len() as i64)?;
            header.clear();
        }
        let data = if header.is_empty() { PStr::EMPTY } else { data };
        let mut atom = Atom { header, size, data };
        // save the handler type of the track media
        if self.tag == "hdlr" && atom.data.len() >= 12 && et.path.last().is_some_and(|d| d == "Media") {
            et.set("MediaType", atom.data.substr(8, 4));
        }
        self.save_offsets(et, &atom)?;
        self.write_atom(et, &mut atom)
    }

    /// Read the header of an atom. Returns it with the size of the data, or `None` if the atom
    /// should be ignored.
    fn read_header(&mut self, et: &mut ExifTool) -> Result<Option<(Vec<u8>, i64)>, Stop> {
        let header = self.raf.read(8);
        let n = header.len();
        if n != 8 {
            if n == 4 && header == "\0\0\0\0" {
                // "for historical reasons" the udta is optionally terminated by 4 zeros (ref 1)
                // --> hold this terminator to the end
                self.terminator = Some(header);
            } else if n > 3 || header.iter().any(|&b| b != 0) {
                // warn unless this is 1-3 pad bytes
                et.error_minor(format!("Unknown {n} bytes at end of file"), true);
            }
            return Err(Stop::Last);
        }
        let mut header = header.to_vec();
        let mut size = be32(&header, 0) - 8; // (atom size without 8-byte header)
        self.tag = header[4..].into();
        if size == -7 {
            // read the extended size
            let ext = self.raf.read_exact(8).ok_or_else(|| problem("Truncated extended atom"))?;
            header.extend_from_slice(&ext);
            size = self.extended_size(et, be32(&ext, 0), be32(&ext, 4))?;
        } else if size == -8 {
            match self.fix_full_box(et)? {
                Some(fixed) => (header, size) = fixed,
                None => {
                    // size of zero is only valid for top-level atom, and
                    // indicates the atom extends to the end of file
                    // (save in mdat list to write later; with zero end position to copy rest of file)
                    self.mdat.push(Chunk::new(self.raf.tell(), 0, &header));
                    return Err(Stop::Last);
                }
            }
        } else if size < 0 {
            return Err(problem("Invalid atom size"));
        } else if size == 0 && self.tag == "ilst" {
            // (hack to ignore empty 'ilst' written by Insta360 X6)
            et.vprint(0, "  Ignoring empty ItemList");
            return Ok(None);
        }
        Ok(Some((header, size)))
    }

    /// Size of an atom without its header if the size has 64 bits.
    fn extended_size(&self, et: &mut ExifTool, hi: i64, lo: i64) -> Result<i64, Stop> {
        if hi != 0 || lo > 0x7fff_ffff {
            let large = et.options.large_file_support.clone();
            if hi > 0x7fff_ffff {
                return Err(problem("Invalid atom size"));
            } else if !large.truthy() {
                et.error("End of processing at large atom (LargeFileSupport not enabled)");
                return Err(Stop::Last);
            } else if large.str_eq("2") {
                et.warn("Processing large atom (LargeFileSupport is 2)");
            }
        }
        let size = (hi << 32) + lo - 16;
        if size < 0 { Err(problem("Invalid extended atom size")) } else { Ok(size) }
    }

    /// Handle an atom with a size of zero. In a file, this returns `None`. In another atom it is
    /// the end, except for the Insta360 X6 which writes Movie-Meta as a fullbox: then this
    /// returns the header and size of the first atom.
    fn fix_full_box(&mut self, et: &mut ExifTool) -> Result<Option<(Vec<u8>, i64)>, Stop> {
        let Some(data) = &self.data else { return Ok(None) };
        if self.dir_name == "CanonCNTH" {
            return Err(Stop::Last); // (this is normal for Canon CNTH atom)
        }
        let pos = self.raf.tell() - 4;
        let size = be32(&self.tag, 0) - 8;
        if pos == 4 && size >= 0 && size + 12 <= data.len() as i64 {
            if let Some(tag) = self.raf.read_exact(4).filter(|t| t.iter().all(u8::is_ascii_alphabetic)) {
                // re-make header without erroneous version/flags word (the tag is the size word)
                let header = [&self.tag[..], &tag].concat();
                self.tag = tag;
                let name = format!("{}-{}", self.parent, self.dir_name);
                if et.options.ignore_minor_errors.truthy() {
                    et.warn(format!("Fixed {name} box format"));
                } else {
                    et.error_minor(format!("{name} appears to be a fullbox, not a simple box"), true);
                }
                return Ok(Some((header, size)));
            }
        }
        self.raf.seek(0, 2);
        let n = self.raf.tell() - pos;
        et.error_minor(format!("Terminator found in {} with {n} bytes remaining", self.dir_name), true);
        Err(Stop::Last)
    }

    /// Skip some atoms: 'mdat' is written later, 'wide' isn't needed.
    fn is_skipped(&mut self, et: &mut ExifTool, header: &[u8], size: i64) -> Result<bool, Stop> {
        match &self.tag[..] {
            // keep track of 'mdat' atom locations for writing later
            b"mdat" => {
                if self.data.is_some() {
                    et.error("'mdat' not at top level");
                    return Err(Stop::Last);
                }
                let pos = self.raf.tell();
                self.mdat.push(Chunk::new(pos, pos.wrapping_add(size), header));
                if !self.raf.seek(size, 1) {
                    et.error("Seek error in mdat atom");
                    return Err(Stop::Fail);
                }
            }
            b"cmov" => {
                et.error("Can't yet write compressed movie metadata");
                return Err(Stop::Fail);
            }
            b"wide" => {
                if size != 0 {
                    et.warn(format!("Incorrect size for 'wide' atom ({size} bytes)"));
                    if !self.raf.seek(size, 1) {
                        et.error("Truncated wide atom");
                    }
                }
                // drop 'wide' tag
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Handle a truncated atom: ignore up to 256 bytes of garbage at end of file. Returns `Ok`
    /// if the atom can be deleted.
    fn check_garbage(&mut self, et: &mut ExifTool, header_len: i64, size: i64, got: i64) -> Result<(), Stop> {
        let mut kind = "garbage";
        let is_garbage = got <= 256 && size >= 1024;
        if !is_garbage && got < 3000 && matches!((size as u32).to_be_bytes(), [b'<', b'b', b'r' | b'>', _]) {
            kind = "extraneous HTML";
        } else if !is_garbage {
            let tag = printable_tag_id(&self.tag, 3);
            self.tag = tag.clone();
            return Err(problem(if size > MAX_READ_LEN && got == 0x10000 {
                let mb = (size as f64 / 1_048_576.0 + 0.5) as i64;
                format!("'{tag}' atom is too large for rewriting ({mb} MB)")
            } else {
                format!("Truncated '{tag}' atom")
            }));
        }
        let bytes = got + header_len;
        if et.options.ignore_minor_errors.truthy() {
            et.warn(format!("Deleted {kind} at end of file ({bytes} bytes)"));
            return Ok(());
        }
        et.error_minor(format!("Possible {kind} at end of file ({bytes} bytes)"), true);
        Err(Stop::Fail)
    }

    /// If this atom stores offsets, save its location so we can fix up offsets later
    /// (are there any other atoms that may store absolute file offsets?).
    fn save_offsets(&mut self, et: &mut ExifTool, atom: &Atom) -> Result<(), Stop> {
        // position of the data in the new file
        let start = self.out_len() + atom.header.len() as i64;
        let len = atom.data.len() as i64;
        match &self.tag[..] {
            b"mfra" | b"moof" => {
                et.error("Can't yet handle movie fragments when writing");
                return Err(Stop::Fail);
            }
            b"sidx" | b"saio" => {
                et.error(format!("Can't yet handle {} box when writing", self.tag));
                return Err(Stop::Fail);
            }
            b"iloc" => {
                if items::handle_iloc(et, &atom.data, self.out.len() as i64, &mut self.offsets).is_none() {
                    et.error("Error parsing iloc atom");
                }
            }
            // (only care about the 'gps ' box in 'moov')
            b"gps " if self.dir_id == "moov" && len > 8 => {
                let n = get32u(&atom.data, 4).min((len - 8) / 8);
                self.offsets.extend((0..n).map(|i| ChunkOffset::single("gps ", start + 8 + i * 8, 4, None)));
            }
            // hack for updating CR3 CTBO offsets
            b"CTBO" | b"uuid" => {
                let kind = if self.tag == "uuid" { OffsetKind::Uuid } else { OffsetKind::Ctbo };
                let size = atom.header.len() as i64 + atom.size;
                self.offsets.push(ChunkOffset::table(kind, self.out_len(), size));
            }
            // (note that we only need to do this if the media data is stored in this file)
            b"stco" | b"co64" => match et.qt.writing.data_flag {
                flag @ (0 | 1) => {
                    // assume "1" if stsd is yet to be read
                    if flag == 0 {
                        et.qt.writing.assumed_data_ref = true;
                    }
                    // must update offsets since the data is in this file
                    let kind = if self.tag == "stco" { OffsetKind::Stco } else { OffsetKind::Co64 };
                    self.offsets.push(ChunkOffset::table(kind, start, atom.size));
                }
                3 => {
                    et.error("Can't write files with mixed internal/external media data");
                    return Err(Stop::Fail);
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    // ---- changing an atom -------------------------------------------------------------

    /// Rewrite an atom, or copy it if nothing changes.
    fn write_atom(&mut self, et: &mut ExifTool, atom: &mut Atom) -> Result<(), Stop> {
        let val = Sv::Str(atom.data.clone());
        let mut info = et.find_tag_info(self.table, &TagId::from(&self.tag), Some(&val), None, None).found();
        // call write hook if it exists
        if let Some(hook) = info.as_ref().and_then(|t| code_from_sv(&t.get("WriteHook"))) {
            if let Err(msg) = et.call_uncaught(&hook, &mut [val, Sv::Et]) {
                et.warn(msg);
            }
        }
        // allow numerical tag ID's (ItemList entries defined by Keys)
        if info.is_none() && self.dir_name == "ItemList" {
            let index = be32(&self.tag, 0);
            if let Some(keys) = et.qt.writing.keys.get(self.keys_group) {
                if let Some(new_index) = keys.new_index(index) {
                    info = keys.info.get(&index).cloned();
                    if new_index == 0 {
                        match &info {
                            Some(t) => et.vprint(1, format!("    - Keys:{}", t.name())),
                            None => self.deleted += 1,
                        }
                        et.w.changed += 1;
                        return Ok(());
                    }
                    // use the new Keys index of this item if it changed
                    if new_index != index {
                        let id = (new_index as u32).to_be_bytes();
                        self.tag = id[..].into();
                        // (the header is empty if this is garbage at the end of the file)
                        if let Some(old) = atom.header.get_mut(4..8) {
                            old.copy_from_slice(&id);
                        }
                    }
                }
            }
        }
        // delete all ItemList tags when deleting group, but take care not to delete UserData Meta
        if self.delete_group {
            let is_dir = info.as_ref().is_some_and(|t| t.is_sub_dir());
            if self.dir_name == "ItemList" || (self.dir_name == "UserData" && !is_dir) {
                self.deleted += 1;
                et.w.changed += 1;
                return Ok(());
            }
        }
        // don't write this tag unless associated with the primary item
        // (Note: This relies on iinf and dimg coming before iprp)
        info = info.filter(|t| !t.added_unknown() && self.is_primary_property(et));

        if let Some(info) = info.as_ref().filter(|t| t.writable().is_none_or(|w| w.truthy())) {
            let edited = match info.sub_dir() {
                Some(sub) => self.edit_directory(et, info, &sub, atom),
                None => self.edit_tag(et, info, atom),
            };
            match edited {
                Edited::Keep => {}
                Edited::KeepSorted(data) => atom.data = data,
                Edited::Drop => return Ok(()),
                Edited::New(data, offsets) => return self.write_new(et, info, atom, data, offsets),
            }
        }
        self.save_data_refs(et, atom)?;
        let last = info.as_ref().and_then(|t| t.str("WriteLast")).filter(PStr::truthy);
        self.write_box(last, &atom.header, &atom.data);
        Ok(())
    }

    /// Write the header and data of an atom, either now or after the media data.
    fn write_box(&mut self, last: Option<PStr>, header: &[u8], data: &[u8]) {
        let out = match last {
            Some(order) => self.write_last.entry(order).or_default(),
            None => {
                // save position of this box in the output buffer
                let place = BoxPos { pos: self.out_len(), len: (header.len() + data.len()) as i64, version: None };
                self.boxes.insert(self.tag.clone(), place);
                &mut self.out
            }
        };
        out.extend_from_slice(header);
        out.extend_from_slice(data);
    }

    /// Does this property belong to the primary item of a HEIC file? (True for all other atoms.)
    fn is_primary_property(&self, et: &mut ExifTool) -> bool {
        let primary = et.get("PrimaryItem").defined().map(|v| v.to_int());
        let (Some(index), Some(items)) = (self.index, &mut et.qt.items) else { return true };
        if primary.is_none() {
            warn_unsorted(items);
        }
        let primary = primary.or_else(|| items.keys().next().copied()).unwrap_or(0);
        warn_unsorted(items);
        let primary_refs = items.get(&primary).map(|i| i.refers_to.clone()).unwrap_or_default();
        let dont = pdata!("Image::ExifTool::QuickTime::dontInherit").lookup(&self.tag).map_or(0, |n| n.to_int());
        items.iter().any(|(&id, item)| {
            item.association.iter().flatten().any(|&prop| prop == index)
                && (id == primary
                    || (dont == 0 && item.refers_to.contains(&primary))
                    // special case to assume this property belongs to the primary
                    // image if it belongs to an item referred to by the primary
                    || (dont != 1 && primary_refs.contains(&id)))
        })
    }

    /// Process atoms in this container from a buffer in memory.
    fn edit_directory(&mut self, et: &mut ExifTool, info: &TagRef, sub: &SubDir, atom: &Atom) -> Edited {
        let is_track = self.tag == "trak";
        if is_track {
            et.set("MediaType", ""); // init media type for this track
            et.qt.writing.assumed_data_ref = false;
        }
        let sub_table = sub_dir_table(sub);
        let name = sub.dir_name.clone().filter(PStr::truthy).unwrap_or_else(|| info.name());
        let (start, local_base) = sub_dir_base(et, sub);
        let mut base = self.dir_base + self.raf.tell() - atom.size;
        let mut header_len = start;
        // handle case where known trailer is the payload of a "DontRead" box (eg. 'inst')
        if info.flag("DontRead") {
            if let Some(t) = self.trailer.take_if(|t| t.start == base) {
                self.trailer = t.next;
            }
        }
        if let Some(local_base) = local_base {
            base += local_base;
            // get length of header before base offset
            if local_base <= header_len {
                header_len -= local_base;
            }
        }
        let chunk_offsets = ChunkOffsets::default();
        let mut dir = DirInfo {
            parent: Some(self.dir_name.clone()),
            dir_name: Some(name.clone()),
            tag_info: Some(info.clone()),
            dir_id: Some(Sv::Str(self.tag.clone())),
            data_pt: Some(atom.data.clone()),
            data_len: Some(atom.size),
            data_pos: Some(-local_base.unwrap_or(0)),
            dir_start: Some(start),
            dir_len: Some(atom.size - start),
            base: Some(base),
            multi: sub.get("Multi").defined().map(|v| v.to_int()), // necessary?
            out_file: Some(OutFile::mem()),
            // hold details about chunk offset table
            chunk_offsets: Some(chunk_offsets.clone()),
            ..DirInfo::default()
        };
        dir.set("Name", info.name());
        dir.set("HasData", sub.get("HasData"));
        dir.set("NoRefTest", 1); // don't check directory references
        dir.set("WriteGroup", info.get("WriteGroup"));
        dir.set("Permanent", info.get("Permanent"));
        // set InPlace flag so XMP will be padded properly when
        // QuickTimePad is used if this is an XMP directory
        if et.options.quick_time_pad.truthy() {
            dir.set("InPlace", 2);
        }
        // pass the header pointer if necessary (for EXIF IFD's
        // where the Base offset is at the end of the header)
        if header_len != 0 && header_len < atom.size {
            dir.header = Some(Rc::new(atom.data.substr(0, header_len).to_vec().into()));
        }
        if sub.byte_order.as_ref().is_some_and(|o| o.starts_with(b"Little")) {
            set_byte_order("II");
        }
        let old_group = et.get("CUR_WRITE_GROUP");
        if name == "Track" {
            self.track += 1;
            et.set("CUR_WRITE_GROUP", format!("Track{}", self.track));
        }
        // demote non-QuickTime errors to warnings
        if sub_table.group(0) != "QuickTime" {
            et.set("DemoteErrors", 1);
        }
        let old_changed = et.w.changed;
        let mut new = et.write_directory_with(&mut dir, sub_table, sub.write_proc.as_ref());
        if et.int("DemoteErrors") > 1 {
            // just copy existing subdirectory if a non-quicktime error occurred
            et.w.changed = old_changed;
            new = None;
        }
        et.delete("DemoteErrors");
        let permanent = info.get("Permanent").defined().map(|p| p.truthy());
        let is_permanent = permanent.unwrap_or_else(|| self.table.flag("PERMANENT"));
        if is_permanent && new.as_ref().is_some_and(|n| n.is_empty()) {
            // do nothing if trying to delete tag from a PERMANENT table
            et.w.changed = old_changed;
            new = None;
        }
        if is_track {
            et.set("MediaType", ""); // reset media type at end of track
            if std::mem::take(&mut et.qt.writing.assumed_data_ref) {
                let group = write_group(et, &self.dir_name);
                et.error(format!("Can't locate data reference to update offsets for {group}"));
            }
        }
        et.set("CUR_WRITE_GROUP", old_group);
        set_byte_order("MM");
        // the directory exists, so we don't need to add it
        if self.path == self.write_path && self.is_added_here(et, &name) {
            et.w.add_dirs.shift_remove(&name);
        }
        self.did_dir.insert(self.tag.clone()); // (note: keyed by tag ID)
        let Some(mut new) = new else {
            return dir.get("SortedData").defined().map_or(Edited::Keep, |d| Edited::KeepSorted(d.data()));
        };
        let mut offsets = chunk_offsets.take();
        // add back header if necessary
        if start != 0 && (!new.is_empty() || permanent == Some(false)) {
            new = [&atom.data.substr(0, start)[..], &new].concat().into();
            offsets.iter_mut().for_each(|co| co.pos += start);
        }
        Edited::New(new, offsets)
    }

    /// Is a directory with this name to be created in this one?
    fn is_added_here(&self, et: &ExifTool, name: &PStr) -> bool {
        et.w.add_dirs.get(name).is_some_and(|parent| parent.as_ref() == Some(&self.dir_name))
    }

    /// Modify existing QuickTime tags in various formats.
    fn edit_tag(&mut self, et: &mut ExifTool, info: &TagRef, atom: &Atom) -> Edited {
        let default = et.get_new_value_hash(info, None);
        if default.is_none() && !self.lang_tags.contains_key(&self.tag) && !self.delete_group {
            return Edited::Keep;
        }
        // (this is /\0...data\0/)
        if self.has_data && atom.data.windows(9).any(|w| w[0] == 0 && w[4..] == *b"data\0") {
            let new = self.edit_data_atoms(et, info, default, atom);
            return new.map_or(Edited::Keep, |new| Edited::New(new.into(), Vec::new()));
        }
        let format = info.format().filter(PStr::truthy);
        let text_len = info.int("IText");
        let is_text = self.tag.starts_with(b"\xa9") || text_len != 0;
        let mut lang_info = Some(info.clone());
        let mut nv = default.clone();
        let mut text = None;
        let val;
        if let Some(format) = &format {
            val = read_value(&atom.data, 0, format, None, Some(atom.size));
        } else if is_text && atom.size >= if text_len != 0 { text_len } else { 4 } {
            let t = Text::read(et, info, text_len, atom);
            lang_info = get_lang_info(info, unpack_lang(t.lang, true).as_ref());
            nv = lang_info.as_ref().and_then(|t| et.get_new_value_hash(t, None));
            if let Some(default) = default.filter(|_| nv.is_none()) {
                if t.lang == UND_LANG && !et.qt.writing.did(&default) {
                    nv = Some(default);
                } else if self.can_create {
                    // delete other languages when writing default
                    let name = full_name(et, lang_info.as_ref());
                    et.verbose_value(format!("- {name}"), &Sv::Str(t.val), "");
                    et.w.changed += 1;
                    return Edited::Drop;
                }
            }
            val = Sv::Str(t.val.clone());
            text = Some(t);
        } else {
            val = Sv::Str(atom.data.clone());
            if is_text {
                et.warn(format!("Corrupted {} value", info.name()));
            }
        }
        let Some(nv) = nv.filter(|_| val.is_defined()) else { return Edited::Keep };
        let mut new = None;
        if et.is_overwriting(&nv, Some(&val)) != 0 {
            new = et.get_new_value(&nv);
            if new.is_none() && !self.can_create {
                new = Some("".into());
            }
            et.w.changed += 1;
            let name = full_name(et, lang_info.as_ref());
            et.verbose_value(format!("- {name}"), &val, "");
            // must not delete items from iprp because it will mess up the ordering
            if (new.is_none() || et.qt.writing.did(&nv)) && self.index.is_none() {
                return Edited::Drop;
            }
            et.verbose_value(format!("+ {name}"), new.as_ref().unwrap_or(&Sv::Undef), "");
            new = new.and_then(|new| match (&text, &format) {
                // add back necessary header and encode as necessary
                (Some(text), _) => Some(text.format(et, info, text_len, &new.data()).into()),
                (_, Some(f)) if !f.starts_with(b"string") || info.binary() || info.value_conv().is_some() => {
                    if info.binary() {
                        return Some(new);
                    }
                    // format new value for writing
                    write_value(&new, &f.to_text(), info.count()).map(Sv::from)
                }
                // write all strings as UTF-8
                _ => Some(et.encode(&new.data(), "UTF8", None).into()),
            });
        }
        et.qt.writing.set_did(&nv); // set flag so we don't add this tag again
        new.map_or(Edited::Keep, |new| Edited::New(new.data(), Vec::new()))
    }

    /// Modify the 'data' atoms of a tag: there may be several for different languages. Returns
    /// `None` if nothing changed.
    fn edit_data_atoms(
        &mut self,
        et: &mut ExifTool,
        info: &TagRef,
        default: Option<NvRef>,
        atom: &Atom,
    ) -> Option<Vec<u8>> {
        let buff = &atom.data;
        let size = atom.size;
        let mut format = info.format().filter(PStr::truthy);
        let mut new: Option<Vec<u8>> = None;
        let mut pos = 0;
        while pos + 16 <= size {
            let mut len = be32(buff, pos);
            let kind = buff.substr(pos + 4, 4);
            let mut flags = be32(buff, pos + 8);
            let country = be16(buff, pos + 12);
            let mut lang = be16(buff, pos + 14);
            if lang == 0 {
                lang = UND_LANG; // treat both 0 and 'und' as 'und'
            }
            let mut delete = self.delete_group;
            let (lang_info, mut nv) = find_language(et, info, lang, country);
            // set flag to delete language tag when writing default
            // (except for a default-language Keys entry)
            if let Some(default) = default.as_ref().filter(|_| nv.is_none()) {
                if lang == UND_LANG && country == 0 && !et.qt.writing.did(default) {
                    nv = Some(default.clone()); // write existing default
                } else {
                    delete = true; // delete tag
                }
            }
            if pos + len > size || len == 0 {
                break;
            }
            if kind == "data" && len >= 16 {
                pos += 16;
                len -= 16;
                let end = pos + len;
                let val = decode_data(et, info, buff.substr(pos, len), &mut flags, &mut format);
                let is_new = nv.as_ref().is_some_and(|nv| et.is_overwriting(nv, Some(&val)) != 0);
                if is_new || delete {
                    let name = full_name(et, lang_info.as_ref());
                    let value = nv.as_ref().and_then(|nv| et.get_new_value(nv));
                    let done = nv.as_ref().is_some_and(|nv| et.qt.writing.did(nv));
                    // copy data up to start of this tag to delete this value
                    let copy = || buff.substr(0, pos - 16).to_vec();
                    let Some(value) = value.filter(|_| !delete && !done) else {
                        // delete the tag
                        et.verbose_value(format!("- {name}"), &val, "");
                        new.get_or_insert_with(copy);
                        et.w.changed += 1;
                        pos = end;
                        continue;
                    };
                    // format new value for writing (and get new flags)
                    let (data, flags) = format_qt_value(et, &value, info, format.as_ref());
                    let Some(data) = data else {
                        pos = end;
                        continue;
                    };
                    et.verbose_value(format!("- {name}"), &val, "");
                    et.verbose_value(format!("+ {name}"), &value, "");
                    let is_default = lang == UND_LANG && !et.options.quick_time_und_lang.truthy();
                    let lang = if is_default { 0 } else { lang };
                    add_data_atom(new.get_or_insert_with(copy), &data, flags, country, lang);
                    et.w.changed += 1;
                } else if let Some(new) = &mut new {
                    new.extend_from_slice(&buff.substr(pos - 16, len + 16));
                }
            } else if let Some(new) = &mut new {
                new.extend_from_slice(&buff.substr(pos, len));
            }
            if let Some(nv) = &nv {
                et.qt.writing.set_did(nv);
            }
            pos += len;
        }
        if pos + 16 > size {
            self.add_languages(et, info, format.as_ref(), &buff.substr(0, pos), &mut new);
        }
        if let Some(new) = new.as_mut().filter(|_| pos < size) {
            new.extend_from_slice(&buff.substr(pos, size - pos));
        }
        new
    }

    /// Add any new alternate language tags to the 'data' atoms of a tag. (ExifTool tries to add
    /// the default language here as well, but doesn't find the new value.)
    fn add_languages(
        &self,
        et: &mut ExifTool,
        info: &TagRef,
        format: Option<&PStr>,
        before: &[u8],
        new: &mut Option<Vec<u8>>,
    ) {
        for tag in self.lang_tags.get(&self.tag).into_iter().flat_map(BTreeMap::values) {
            let nv = et.get_new_value_hash(tag, None);
            let Some(nv) = nv.filter(|nv| !et.qt.writing.did(nv)) else { continue };
            et.qt.writing.set_did(&nv);
            if !nv.is_creating() || et.is_overwriting(&nv, None) == 0 {
                continue;
            }
            let Some(value) = et.get_new_value(&nv) else { continue };
            let (Some(data), flags) = format_qt_value(et, &value, info, format) else { continue };
            let Some((lang, country)) = pack_lang_code(et, tag) else { continue };
            add_data_atom(new.get_or_insert_with(|| before.to_vec()), &data, flags, country, lang);
            let name = full_name(et, Some(tag));
            et.verbose_value(format!("+ {name}"), &value, "");
            et.w.changed += 1;
        }
    }

    /// Write an atom that was modified.
    fn write_new(
        &mut self,
        et: &mut ExifTool,
        info: &TagRef,
        atom: &Atom,
        data: PStr,
        mut offsets: Vec<ChunkOffset>,
    ) -> Result<(), Stop> {
        let mut data = data.to_vec();
        // pad to original size if specified, otherwise give verbose message about the changed size
        let name = info.name();
        if atom.data.len() > data.len() && info.flag("PreservePadding") && et.options.quick_time_pad.truthy() {
            data.resize(atom.data.len(), 0);
            et.vprint(1, format!("    ({name} padded to original size)"));
        } else if atom.data.len() != data.len() {
            et.vprint(1, format!("    ({name} changed size)"));
        }
        let len = data.len() as i64 + 8;
        if len > 0x7fff_ffff {
            et.error(format!("{name} to large to write"));
            return Err(Stop::Last);
        }
        // update size in ChunkOffset list for modified 'uuid' atom
        if self.tag == "uuid" {
            if let Some(uuid) = self.offsets.last_mut() {
                uuid.size = len;
            }
        }
        if len <= 8 {
            return Ok(()); // don't write empty atom header
        }
        // maintain pointer to chunk offsets if necessary
        let start = self.out_len() + 8;
        offsets.iter_mut().for_each(|co| co.pos += start);
        self.offsets.append(&mut offsets);
        // write the updated directory with its atom header
        let header = [&(len as u32).to_be_bytes()[..], &self.tag].concat();
        self.write_box(info.str("WriteLast").filter(PStr::truthy), &header, &data);
        Ok(())
    }

    /// Keep track of data references in this track.
    fn save_data_refs(&mut self, et: &mut ExifTool, atom: &Atom) -> Result<(), Stop> {
        let data = &atom.data;
        if self.tag == "dinf" {
            et.qt.writing.data_refs = Some(Vec::new()); // initialize list of data references
        } else if self.parent == "DataInfo" && data.len() >= 4 {
            // save data reference type and version/flags
            let dref = DataRef { kind: self.tag.clone(), flags: get32u(data, 0) };
            et.qt.writing.data_refs.get_or_insert_default().push(dref);
        } else if self.tag == "stsd" && data.len() >= 8 {
            let refs = et.qt.writing.data_refs.as_deref().unwrap_or_default();
            let flag = match media_data_flag(data, refs) {
                Ok(flag) => flag,
                // (allow empty sample description for non-audio/video handler types, eg. 'url ', 'meta')
                // (also, incorrectly written 'mett' SampleEntry by Google phones,
                //  see https://exiftool.org/forum/index.php?msg=91158)
                Err(msg) if media_name(et).is_some() => {
                    let group = write_group(et, &self.parent);
                    et.error(format!("{msg} for {group}"));
                    return Err(Stop::Fail);
                }
                Err(_) => 1, // (this seems to be the case)
            };
            et.qt.writing.data_flag = flag;
            if std::mem::take(&mut et.qt.writing.assumed_data_ref) && flag != 1 {
                let group = write_group(et, &self.parent);
                et.error(format!("Assumed incorrect data reference for {group} (was {flag})"));
            }
        }
        Ok(())
    }

    /// Handle an error that could possibly be due to an unknown trailer: find its type from the
    /// first bytes.
    fn find_unknown_trailer(&mut self, et: &mut ExifTool, msg: PStr) -> Result<(), Fail> {
        let is_known = self.table.entry(&self.tag).is_some_and(|e| !matches!(&e, Entry::One(t) if t.unknown() != 0));
        if self.data.is_some() || is_known || !(self.last_tag == "mdat" || self.last_tag == "moov") {
            et.error(msg);
            return Err(Fail);
        }
        let start = self.last_pos;
        let buff = if self.raf.seek(start, 0) { self.raf.read(8) } else { PStr::EMPTY };
        let name = if buff == "CCCCCCCC" {
            "Kenwood"
        } else if rx!(r"^(gpsa|gps0|gsen|gsea)...\0"; "s").is_match(&buff) {
            "RIFF"
        } else {
            "Unknown"
        };
        // determine length of this trailer
        let end = match &self.trailer {
            Some(t) => t.start, // runs to start of next trailer
            None if self.raf.seek(0, 2) => self.raf.tell(), // runs to end of file
            None => {
                et.error("Seek error");
                return Err(Fail);
            }
        };
        // add to start of linked list of trailers
        self.trailer = Some(Box::new(Trailer { name, start, len: end - start, next: self.trailer.take() }));
        Ok(())
    }

    // ---- adding atoms -----------------------------------------------------------------

    /// Add new directories/tags at this level if necessary.
    fn add_new(&mut self, et: &mut ExifTool) {
        // can finally set necessary variables for creating Video/AudioKeys tags
        if self.create_keys == CreateKeys::TrackDirs {
            if media_name(et).is_some() {
                self.create_keys = CreateKeys::Dirs;
                self.keys_group = keys_group(et);
                self.keys_path = "MOV-Movie-Track";
            } else {
                self.can_create = false;
            }
        }
        if self.create_keys == CreateKeys::Dirs && !et.w.adds_dir(self.keys_group) {
            self.create_keys = CreateKeys::No; // (Keys may have been written)
        }
        let creating = self.create_keys != CreateKeys::No;
        if !self.can_create || !(creating || et.w.edits_any_dir(&self.dir_name)) {
            return;
        }
        // get a hash of tagInfo references to add to this directory
        let mut dirs = self.new_directories(et);
        // make sorted list of new tags to be added
        let mut tags: Vec<PStr> = dirs.keys().cloned().collect();
        tags.extend(self.new_tags.keys().map(TagId::to_pstr));
        tags.sort();
        // add Keys tags if necessary
        if creating {
            let meta_path = format!("{}-Meta", self.keys_path);
            if self.path == self.keys_path {
                // add Meta for Keys if necessary
                if !self.did_dir.contains(&b"meta"[..]) {
                    add_entry(&mut dirs, &mut tags, table("QuickTime::Movie"), "meta");
                }
            } else if self.path == meta_path {
                // special case for Keys Meta -- reset directories and start again
                tags.clear();
                dirs.clear();
                for tag in ["keys", "ilst"] {
                    // don't add again
                    if !self.did_dir.contains(tag.as_bytes()) {
                        add_entry(&mut dirs, &mut tags, table("QuickTime::Meta"), tag);
                    }
                }
            } else if let Some(keys) = et
                .qt
                .writing
                .keys
                .get(self.keys_group)
                .filter(|_| self.path == format!("{meta_path}-ItemList"))
            {
                for (&index, t) in &keys.add {
                    let id = PStr::from(&(index as u32).to_be_bytes()[..]);
                    self.new_tags.insert(TagId::from(&id), t.clone());
                    tags.push(id);
                }
            } else {
                dirs = self.new_directories(et);
                let mut names: Vec<PStr> = dirs.keys().cloned().collect();
                names.sort();
                tags.extend(names);
            }
        }
        // (note that the tag may be a binary Keys index here)
        for tag in tags {
            let info = match dirs.get(&tag) {
                Some(NewTag::One(t)) => Some(t.clone()),
                // (this happens if Meta exists but Keys does not since 'keys' has several definitions.
                //  SonyPMW-EX1R.mp4 has a Movie-Meta atom with XML and no Keys that triggers this
                //  issue.  Note that in this case the Meta HandlerType is 'meta' instead of 'mdta',
                //  which isn't a problem for ExifTool, but may be for other software?)
                Some(NewTag::Conditional) => et.get_tag_info(self.table, &tag),
                None => self.new_tags.get(&TagId::from(&tag)).cloned(),
            };
            let Some(info) = info else { continue };
            if info.get("CanCreate").defined().is_some_and(|c| !c.truthy())
                || info.get("MediaType").defined().is_some_and(|m| m.to_pstr() != et.str("MediaType"))
            {
                continue;
            }
            self.tag = tag;
            match info.sub_dir() {
                Some(sub) => self.add_directory(et, &info, &sub),
                None => self.add_tag(et, &info),
            }
        }
    }

    /// Directories that must be created in this one, by their tag ID.
    fn new_directories(&self, et: &mut ExifTool) -> HashMap<PStr, NewTag> {
        let (add, _) = et.get_add_dir_hash(self.table, Some(&self.dir_name));
        add.into_iter().map(|(id, t)| (id.to_pstr(), NewTag::One(t))).collect()
    }

    /// Add a new tag to this directory.
    fn add_tag(&mut self, et: &mut ExifTool, info: &TagRef) {
        let Some(nv) = et.get_new_value_hash(info, None).filter(|nv| !et.qt.writing.did(nv)) else { return };
        if !nv.is_creating() || et.is_overwriting(&nv, None) == 0 {
            return;
        }
        let Some(value) = et.get_new_value(&nv) else { return };
        let (Some(data), flags) = format_qt_value(et, &value, info, None) else { return };
        // handle alternate languages
        if has_lang(info) {
            self.tag = self.tag.substr(0, 4); // strip language code from tag ID
        }
        let Some((lang, country)) = pack_lang_code(et, info) else { return };
        let name = full_name(et, Some(info));
        let text_len = info.int("IText");
        let mut new = data.to_vec();
        if self.has_data {
            // add 'data' header
            new = Vec::new();
            add_data_atom(&mut new, &data, flags, country, lang);
        } else if self.tag.starts_with(b"\xa9") || text_len != 0 {
            if country != 0 {
                et.warn(format!("Can't use country code for {name}"));
                return;
            }
            new = add_text_header(new, lang, text_len);
        } else if country != 0 || (lang != 0 && lang != UND_LANG) {
            et.warn(format!("Can't use language code for {name}"));
            return;
        }
        let header = [&(new.len() as u32 + 8).to_be_bytes()[..], &self.tag].concat();
        self.write_box(info.str("WriteLast").filter(PStr::truthy), &header, &new);
        et.verbose_value(format!("+ {name}"), &value, "");
        et.qt.writing.set_did(&nv);
        et.w.changed += 1;
    }

    /// Add a new directory to this one.
    fn add_directory(&mut self, et: &mut ExifTool, info: &TagRef, sub: &SubDir) {
        let name = sub.dir_name.clone().filter(PStr::truthy).unwrap_or_else(|| info.name());
        let creating = self.create_keys != CreateKeys::No;
        // QuickTime hierarchy is complex, so check full directory path before adding
        let data: &[u8] = if creating && self.path == self.keys_path && name == "Meta" {
            et.vprint(0, "  Creating Meta with mdta Handler and Keys\n");
            // init Meta box for Keys tags with mdta Handler and empty Keys+ItemList
            b"\0\0\0\x20hdlr\0\0\0\0\0\0\0\0mdta\0\0\0\0\0\0\0\0\0\0\0\0\
              \0\0\0\x10keys\0\0\0\0\0\0\0\0\
              \0\0\0\x08ilst"
        } else if creating && self.path == format!("{}-Meta", self.keys_path) {
            if name == "Keys" { &[0; 8] } else { b"" }
        } else if name == "Meta" && et.options.quick_time_handler.truthy() {
            et.vprint(0, "  Creating Meta with mdir Handler\n");
            // init Meta box for ItemList tags with mdir Handler
            b"\0\0\0\x20hdlr\0\0\0\0\0\0\0\0mdir\0\0\0\0\0\0\0\0\0\0\0\0"
        } else if self.path == self.write_path && self.is_added_here(et, &name) {
            b"" // write from scratch
        } else {
            return;
        };
        let Some(sub_table) = sub.tag_table.as_ref().and_then(get_tag_table) else { return };
        let mut dir = DirInfo {
            parent: Some(self.dir_name.clone()),
            dir_name: Some(name.clone()),
            data_pt: Some(data.into()),
            dir_start: Some(0),
            out_file: Some(OutFile::mem()),
            ..DirInfo::default()
        };
        dir.set("HasData", sub.get("HasData"));
        dir.set("WriteGroup", info.get("WriteGroup"));
        let new = et.write_directory_with(&mut dir, sub_table, sub.write_proc.as_ref());
        if let Some(new) = new.filter(|n| n.truthy() && n.len() <= 0x7fff_fff7) {
            // add atom version or ID if necessary
            let start = sub_dir_base(et, sub).0;
            let prefix = new_prefix(et, info, start);
            let len = (8 + new.len() + prefix.len()) as u32;
            let header = [&len.to_be_bytes()[..], &self.tag, &prefix].concat();
            let last = info.str("WriteLast").filter(PStr::truthy);
            if last.is_none() && self.tag == "uuid" {
                // add offset for new uuid (needed for CR3 CTBO offsets)
                self.offsets.push(ChunkOffset::table(OffsetKind::Uuid, self.out_len(), len.into()));
            }
            self.write_box(last, &header, &new);
        }
        // add only once (must delete _after_ call to WriteDirectory())
        // (Keys tags are a special case, and are handled separately)
        if !creating {
            et.w.add_dirs.shift_remove(&name);
        }
    }

    // ---- the end of the file ----------------------------------------------------------

    /// Change the media data as required, and fix the offsets that refer to it.
    fn move_media_data(&mut self, et: &mut ExifTool) -> Result<(), Fail> {
        // issue minor error if we didn't find an 'mdat' atom
        if self.mdat.is_empty() {
            if self.offsets.iter().any(|co| co.kind != OffsetKind::Uuid) {
                et.error("Media data referenced but not found");
                return Err(Fail);
            }
            if et.str("FileType") != "MIF3" {
                et.warn_minor("No media data", 1);
            }
        }
        // edit mdat blocks as required
        let edits = et.qt.writing.edits.take().unwrap_or_default();
        media::edit_chunks(et, &mut self.mdat, edits, &mut self.out, &self.offsets)?;
        media::set_positions(&mut self.mdat, self.out.len() as i64);
        media::fix_offsets(et, &mut self.out, &self.offsets, &self.mdat)
    }

    /// Write everything to the output file. Returns false if there was an error.
    fn write_file(&mut self, et: &mut ExifTool, out: &OutFile) -> bool {
        // write the metadata
        let mut ok = out.write(&self.out);
        // write the media data
        ok &= media::write_chunks(et, &self.raf, out, &self.mdat);
        // write the stuff that must come last
        for data in self.write_last.values() {
            ok &= out.write(data);
        }
        ok && self.copy_trailers(et, out)
    }

    /// Copy trailers if necessary.
    fn copy_trailers(&mut self, et: &mut ExifTool, out: &OutFile) -> bool {
        let raf = &self.raf;
        let mut next = self.trailer.take();
        while let Some(t) = next {
            // are we deleting the trailers?
            let value = table("Extra").info("Trailer").and_then(|tag| et.get_new_value_hash(&tag, None));
            let no_value = |nv: NvRef| {
                let value = nv.value.borrow();
                !value.as_ref().and_then(|v| v.first()).is_some_and(Sv::truthy)
            };
            if et.w.deletes("Trailer") || et.w.deletes(t.name) || value.is_some_and(no_value) {
                et.warn_minor(format!("Deleted {} trailer", t.name), 1);
                et.w.changed += 1;
                next = t.next;
                continue;
            }
            if !raf.seek(t.start, 0) {
                return false;
            }
            if t.name == "MIE" {
                require("Image::ExifTool::MIE");
                let mut dir = DirInfo { out_file: Some(out.clone()), ..DirInfo::from_raf(raf) };
                let proc = find_code("Image::ExifTool::MIE::ProcessMIE");
                if et.call_process(&proc, &mut dir, Table::none()) <= 0 {
                    et.error("Error writing MIE trailer");
                    return false;
                }
            } else {
                let place = format!("offset 0x{:x} ({} bytes)", t.start, t.len);
                et.warn_minor(format!("Copying {} trailer from {place}", t.name), 1);
                if crate::write::writer::copy_block(raf, out, t.len).is_err() {
                    et.error(format!("Error copying {} trailer", t.name));
                    return false;
                }
            }
            next = t.next; // step to next trailer in linked list
        }
        true
    }
}

// ---- helpers --------------------------------------------------------------------------

/// Path of the place where a directory is created: "MOV-Movie-UserData-Meta-ItemList".
fn write_path(et: &ExifTool, dir_name: &PStr) -> PStr {
    let mut path = dir_name.to_vec();
    let mut dir = dir_name.clone();
    while let Some(parent) = et.qt.writing.dir_map.and_then(|map| map.lookup(&dir)) {
        dir = parent.to_pstr();
        path = [&dir[..], b"-", &path].concat();
    }
    path.into()
}

/// The group being written, or the name of a directory if there is none.
fn write_group(et: &ExifTool, dir_name: &PStr) -> PStr {
    et.get("CUR_WRITE_GROUP").defined().map(|g| g.to_pstr()).filter(PStr::truthy).unwrap_or_else(|| dir_name.clone())
}

/// Is this the definition of a tag for another language?
fn has_lang(info: &TagRef) -> bool {
    info.lang_code().is_some_and(|l| l.truthy())
}

/// Name of a tag with its group. There is no tag if the language of a value is unknown.
fn full_name(et: &ExifTool, info: Option<&TagRef>) -> String {
    let Some(info) = info else {
        // (GetGroup looks for the undefined tag, and the name is undefined as well)
        num::warn_undef_var("$tag", "hash element");
        num::warn_undef_var("$tag", "hash element");
        num::warn_undef_var("$tag", "pattern match (m//)");
        num::warn_undef("concatenation (.) or string");
        return ":".into();
    };
    format!("{}:{}", et.get_group(info, 1), info.name())
}

/// Add the definition(s) for a tag to the directories to be created.
fn add_entry(dirs: &mut HashMap<PStr, NewTag>, tags: &mut Vec<PStr>, table: Table, tag: &str) {
    let new = match table.entry(tag) {
        Some(Entry::One(t)) => NewTag::One(t),
        _ => NewTag::Conditional,
    };
    dirs.insert(tag.into(), new);
    tags.push(tag.into());
}

/// Data that precedes a new directory with this start: a version number or a UUID.
fn new_prefix(et: &mut ExifTool, info: &TagRef, start: i64) -> Vec<u8> {
    match start {
        0 => Vec::new(),
        4 => vec![0; 4], // a simple version number
        _ => {
            // get UUID from Condition expression
            let cond = info.condition().map(|e| e.src.clone()).unwrap_or_default();
            let uuid = rx!(r"=~\s*\/\^(.*)/").captures(&cond).map(|c| unescape(&c[1])).unwrap_or_default();
            if uuid.len() as i64 != start {
                et.error("Internal UUID error");
            }
            uuid
        }
    }
}

/// Find out where the media data of a track is from its sample descriptions: 0x01=in this file,
/// 0x02=in some other file.
fn media_data_flag(data: &[u8], refs: &[DataRef]) -> Result<i64, String> {
    let len = data.len() as i64;
    let n = get32u(data, 4); // get number of sample descriptions in table
    let (mut pos, mut flag) = (8, 0);
    // loop through sample descriptions
    for i in 0..n {
        let size = get32u(data, pos);
        if pos + 16 > len || pos + size > len {
            return Err("Truncated sample table".into());
        }
        let index = get16u(data, pos + 14) as usize;
        flag |= match index.checked_sub(1).map(|i| refs.get(i)) {
            None => 0x01, // in this file if data reference index is 0 (if like iloc)
            Some(Some(dref)) if dref.is_this_file() => 0x01,
            Some(Some(_)) => 0x02,
            Some(None) => return Err(format!("No data reference for sample description {i}")),
        };
        if size == 0 {
            break; // (all others would be the same)
        }
        pos += size;
    }
    Ok(flag)
}

/// Find the definition and new value for the language of a 'data' atom.
fn find_language(et: &mut ExifTool, info: &TagRef, lang: i64, country: i64) -> (Option<TagRef>, Option<NvRef>) {
    let code = get_lang_code(lang, country, true);
    let find = |code: Option<&PStr>| {
        let lang_info = get_lang_info(info, code);
        let nv = lang_info.as_ref().and_then(|t| et.get_new_value_hash(t, None));
        (lang_info, nv)
    };
    let found = find(code.as_ref());
    if found.1.is_some() || country == 0 || lang != UND_LANG || code.is_some_and(|c| c.len() == 2) {
        return found;
    }
    // check to see if tag was written with a 2-char country code only
    let country = PStr::from((country as u16).to_be_bytes().to_ascii_lowercase());
    find(Some(&country))
}

/// Decode the value of a 'data' atom (see `read_data` of the reader for an explanation). Changes
/// the flags to those of the format being written.
fn decode_data(et: &mut ExifTool, info: &TagRef, val: PStr, flags: &mut i64, format: &mut Option<PStr>) -> Sv {
    if let Some(enc) = pdata!("Image::ExifTool::QuickTime::stringEncoding").lookup_int(*flags) {
        let mut val = et.decode(&val, enc.text());
        if !info.binary() {
            val = trim_null(val, false);
        }
        *flags = 0x01; // write all strings as UTF-8
        return val.into();
    }
    if let Some(format) = format {
        // update flags for the format we are writing
        let kind = info.writable().as_ref().and_then(data_type).or_else(|| data_type(format));
        *flags = kind.unwrap_or(*flags);
    } else {
        *format = quicktime_format(*flags, val.len() as i64).map(PStr::from);
    }
    match format {
        Some(f) => read_value(&val, 0, &*f, info.count(), Some(val.len() as i64)),
        None => val.into(),
    }
}

/// Add a 'data' atom to a tag.
fn add_data_atom(out: &mut Vec<u8>, data: &[u8], flags: i64, country: i64, lang: i64) {
    out.extend_from_slice(&(data.len() as u32 + 16).to_be_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(flags as u32).to_be_bytes());
    out.extend_from_slice(&(country as u16).to_be_bytes());
    out.extend_from_slice(&(lang as u16).to_be_bytes());
    out.extend_from_slice(data);
}

/// Add the header with the language to a text. If its length is 6 or more, there is also a
/// trailing null, and other data before the language if it is more than 6.
fn add_text_header(mut text: Vec<u8>, lang: i64, header_len: i64) -> Vec<u8> {
    let lang = (lang as u16).to_be_bytes();
    let Ok(n) = usize::try_from(header_len - 6) else {
        return [&(text.len() as u16).to_be_bytes()[..], &lang, &text].concat();
    };
    pad_text(&mut text, n);
    [b"\0\0\0\0", &text[..n], &lang, &text[n..], b"\0"].concat()
}

/// Add `n` spaces to a text that is shorter than this. (It isn't padded to a length of `n`, so
/// some spaces are left for the text after the language.)
fn pad_text(text: &mut Vec<u8>, n: usize) {
    if text.len() < n {
        text.resize(text.len() + n, b' ');
    }
}

/// A text with its language.
struct Text {
    val: PStr,
    lang: i64,
    /// `CharsetQuickTime` option if the text uses this character set
    charset: PStr,
}

impl Text {
    /// Read a text with a header of 4 bytes, or 6 or more if `header_len` is given.
    fn read(et: &mut ExifTool, info: &TagRef, header_len: i64, atom: &Atom) -> Text {
        let data = &atom.data;
        let size = atom.size;
        let mut lang;
        let mut val;
        let mut extra = PStr::EMPTY; // (data before the language)
        if header_len >= 6 {
            lang = be16(data, header_len - 2);
            extra = data.substr(4, header_len - 6);
            val = data.substr(header_len, size - header_len);
        } else {
            let mut len = be16(data, 0);
            lang = be16(data, 2);
            if 4 + len > size {
                len -= 4; // (see `read_international_text` of the reader for explanation)
            }
            if len > size - 4 || len < 0 {
                len = size - 4;
            }
            val = data.substr(4, len);
        }
        if lang == 0 {
            lang = UND_LANG; // treat both 0 and 'und' as 'und'
        }
        let mut charset = PStr::EMPTY;
        let mut enc: PStr = "UTF8".into();
        if let Some(text) = val.strip_prefix(b"\xfe\xff") {
            enc = "UTF16".into();
            val = text.into();
        } else if lang < 0x400 {
            charset = et.options.charset_quick_time.to_pstr();
            enc = charset.clone();
        }
        if !info.flag("NoDecode") {
            val = et.decode(&val, &enc.to_text());
            val = trim_null(val, true); // remove trailing nulls if they exist
        }
        if !extra.is_empty() {
            val = [&extra[..], &val].concat().into();
        }
        Text { val, lang, charset }
    }

    /// Add the header back to a new text.
    fn format(&self, et: &mut ExifTool, info: &TagRef, header_len: i64, new: &PStr) -> Vec<u8> {
        let extra = (header_len - 6).max(0) as usize;
        let mut new = new.to_vec();
        pad_text(&mut new, extra);
        if !info.flag("NoDecode") {
            let charset = if self.lang < 0x400 { self.charset.to_text().into_owned() } else { "UTF8".into() };
            let text = et.encode(&new[extra..].into(), &charset, None);
            new.truncate(extra);
            new.extend_from_slice(&text);
        }
        let is_default = self.lang == UND_LANG && !et.options.quick_time_und_lang.truthy();
        add_text_header(new, if is_default { 0 } else { self.lang }, header_len)
    }
}

/// Value of a regular expression with fixed text and escape sequences, as a string.
fn unescape(re: &[u8]) -> Vec<u8> {
    let digit = |b: Option<&u8>| b.and_then(|&b| (b as char).to_digit(16)).unwrap_or(0) as u8;
    let mut out = Vec::new();
    let mut i = 0;
    while i < re.len() {
        match &re[i..] {
            [b'\\', b'x', ..] => {
                out.push(digit(re.get(i + 2)) << 4 | digit(re.get(i + 3)));
                i += 4;
            }
            [b'\\', c, ..] => {
                out.push(if *c == b'0' { 0 } else { *c });
                i += 2;
            }
            [c, ..] => {
                out.push(*c);
                i += 1;
            }
            [] => break,
        }
    }
    out
}

// ---- files ----------------------------------------------------------------------------

/// Write QuickTime-format MOV/MP4 file. Returns 1 on success, 0 if this wasn't a valid QuickTime
/// file, or -1 if a write error occurred.
///
/// @perl Image::ExifTool::QuickTime::WriteMOV
pub fn write_mov(et: &mut ExifTool, dir: &mut DirInfo) -> i64 {
    require(PERL_FILE);
    let Some(raf) = dir.raf.clone() else { return 0 };
    // read the first atom header
    let Some(header) = raf.read_exact(8) else { return 0 };
    let size = be32(&header, 0);
    let tag = &header[4..];
    // validate the file format
    let table = table("QuickTime::Main");
    if (size < 8 && size != 1) || !table.contains(PStr::from(tag)) {
        return 0;
    }
    // determine the file type (by default, assume MP4 if 'ftyp' exists
    // without 'qt  ' as a compatible brand, but HEIC is an exception)
    let mut file_type = "MOV";
    if tag == b"ftyp" && (12..100_000).contains(&size) {
        if let Some(brands) = raf.read_exact(size - 8) {
            // (these FileType's may differ when reading, but we need only
            //  differentiate the different structural types here for purposes
            //  of deciding where the metadata is written)
            file_type = match &brands[..4] {
                _ if brands.as_chunks::<4>().0.iter().skip(1).any(|b| b == b"qt  ") => "MOV",
                b"crx " => "CR3",
                b"heic" | b"mif1" | b"msf1" | b"heix" | b"hevc" | b"hevx" | b"avif" => "HEIC",
                b"msf3" => {
                    // need documentation for this format
                    et.error("Can't currently write msf3 files");
                    return 1;
                }
                b"mif3" => "MIF3",
                _ => "MP4",
            };
        }
    }
    et.set_file_type_to(Some(file_type), None, None); // need to set "FileType" tag for a Condition
    // EXIF is preferred in HEIC files (also prefer in MIF3 for now)
    let preferred = if matches!(file_type, "HEIC" | "MIF3") { "EXIF" } else { "XMP" };
    let map = pdata!("WriteQuickTime.pl/dirMap").lookup(file_type);
    let parents = map.into_iter().flat_map(Node::iter).map(|(dir, parent)| (dir.into(), parent.to_sv())).collect();
    et.init_write_dirs_map(&parents, Some(preferred), Some("QuickTime"));
    et.qt.writing.dir_map = map; // need access to directory map when writing
    // track tags globally to avoid creating multiple tags in the case of duplicate directories
    et.qt.writing.did_tag.clear();
    set_byte_order("MM");
    raf.seek(0, 0);

    // write the file
    et.set("MediaType", "");
    dir.parent = Some(PStr::EMPTY);
    dir.dir_name = Some("MOV".into());
    if write_atoms(et, dir, table) { 1 } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_with_a_language() {
        let text = |t: &str, len| add_text_header(t.into(), 0x15c7, len);
        assert_eq!(text("abc", 0), b"\0\x03\x15\xc7abc");
        assert_eq!(text("abc", 4), b"\0\x03\x15\xc7abc");
        assert_eq!(text("abc", 6), b"\0\0\0\0\x15\xc7abc\0");
        assert_eq!(text("1 abc", 8), b"\0\0\0\x001 \x15\xc7abc\0");
        // (more spaces than necessary are added)
        assert_eq!(text("a", 9), b"\0\0\0\0a  \x15\xc7 \0");
    }

    #[test]
    fn text_is_read_and_written() {
        let mut et = ExifTool::new();
        let title = table("QuickTime::UserData").info(&b"\xa9nam"[..]).unwrap();
        let mut change = |data: &[u8], header_len: i64, new: &str| {
            let atom = Atom { header: vec![0; 8], size: data.len() as i64, data: data.into() };
            let text = Text::read(&mut et, &title, header_len, &atom);
            (text.val.to_text().into_owned(), text.lang, text.format(&mut et, &title, header_len, &new.into()))
        };
        let new = b"\0\x03\x1a\x41\xc3\xa9t".to_vec();
        assert_eq!(change(b"\0\x03\x1a\x41\xc3\xa9a", 0, "\u{e9}t"), ("\u{e9}a".into(), 0x1a41, new));
        // Macintosh language and character set, and UTF-16
        assert_eq!(change(b"\0\x02\0\x01\x8eb", 0, "\u{e8}"), ("\u{e9}b".into(), 1, b"\0\x01\0\x01\x8f".to_vec()));
        let utf16 = b"\0\x06\x55\xc4\xfe\xff\0a\0\xe9";
        assert_eq!(change(utf16, 0, "x"), ("a\u{e9}".into(), UND_LANG, b"\0\x01\0\0x".to_vec()));
        // the length may include the header, or it is too long
        assert_eq!(change(b"\0\x07\0\0abc", 0, "x").0, "abc");
        assert_eq!(change(b"\0\xff\0\0abc", 0, "x").0, "abc");
        assert_eq!(change(b"\0\0\0\0\x15\xc7abc\0\0", 6, "x"), ("abc".into(), 0x15c7, b"\0\0\0\0\x15\xc7x\0".to_vec()));
    }

    #[test]
    fn data_references() {
        let entry = |size: u32, index: u16| [&size.to_be_bytes()[..], b"avc1", &[0; 6], &index.to_be_bytes()].concat();
        let flag = |entries: &[Vec<u8>], refs: &[(&str, i64)]| {
            let data = [&[0; 4], &(entries.len() as u32).to_be_bytes()[..], &entries.concat()].concat();
            let refs: Vec<_> = refs.iter().map(|&(kind, flags)| DataRef { kind: kind.into(), flags }).collect();
            media_data_flag(&data, &refs)
        };
        assert_eq!(flag(&[entry(16, 1)], &[("alis", 1)]), Ok(1));
        assert_eq!(flag(&[entry(16, 1)], &[("url ", 0)]), Ok(2));
        assert_eq!(flag(&[entry(16, 1)], &[("rsrc", 1)]), Ok(2));
        assert_eq!(flag(&[entry(16, 0)], &[]), Ok(1));
        assert_eq!(flag(&[entry(16, 1), entry(16, 2)], &[("alis", 1), ("url ", 0)]), Ok(3));
        let error = |entries: &[Vec<u8>]| flag(entries, &[("alis", 1)]).unwrap_err();
        assert_eq!(error(&[entry(16, 1), entry(16, 2)]), "No data reference for sample description 1");
        assert_eq!(error(&[entry(17, 1)]), "Truncated sample table");
        assert_eq!(error(&[entry(16, 1)[..15].to_vec()]), "Truncated sample table");
    }

    #[test]
    fn ids_of_new_uuid_atoms() {
        assert_eq!(unescape(br"\x00\x11aB\$\/"), b"\x00\x11aB$/");
        let mut et = ExifTool::new();
        let mut uuid = |table_name: &str, name: &str| {
            let entry = table(table_name).entry("uuid").unwrap();
            let info = entry.iter().find(|t| t.name() == name).unwrap();
            let start = sub_dir_base(&mut et, &info.sub_dir().unwrap()).0;
            (start, new_prefix(&mut et, info, start))
        };
        let xmp = b"\xbe\x7a\xcf\xcb\x97\xa9\x42\xe8\x9c\x71\x99\x94\x91\xe3\xaf\xac";
        assert_eq!(uuid("QuickTime::Main", "XMP"), (16, xmp.to_vec()));
        // (this one can't be created)
        assert_eq!(uuid("QuickTime::Main", "UUID-PROF").1, b"PROF!\xd2\x4f\xce\xbb\x88\x69\x5c\xfa\xc9\xc7\x40");
        assert_eq!(et.get_value("Error", None).to_text(), "Internal UUID error");
    }
}
