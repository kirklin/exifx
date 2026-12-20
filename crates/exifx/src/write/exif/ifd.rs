// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing of IFDs, the directories of TIFF.
//!
//! The new data has these parts, in this order:
//!
//! 1. IFD0, followed by its values
//! 2. SubIFDs, each with its values, thumbnail and image
//! 3. GlobalParameters, EXIF, GPS and Interop IFDs, each with its values
//! 4. IFD1, IFD2..., each with its values
//! 5. thumbnails and image data for each IFD, with the image of IFD0 at the end
//!
//! A new directory is made by going through the entries of the old one and the new tags at
//! the same time, both sorted by tag ID. Each entry is either kept, changed, deleted or
//! added. Pointers can only be set when everything that comes first is known, so their
//! positions are kept in [`Fixup`]s until then. Large image data isn't loaded: it is copied
//! by the caller, who gets a list of blocks.

use super::entry::OldEntry;
use super::offsets::Offsets;
use super::value::NewEntry;
use super::{sort_ifd, validate_ifd, validate_image_data};
use crate::engine::binary::{byte_order, get16u, get32u, put32, set16};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::Table;
use crate::engine::tag::{TagId, TagRef};
use crate::engine::ExifTool;
use crate::formats::exif::ifd::OffsetInfo;
use crate::formats::exif::{format_bytes, format_name, format_number};
use crate::formats::maker_notes;
use crate::perl::{PStr, Sv};
use crate::write::fixup::{Fixup, FixupRef};
use crate::write::image_data::{BlockRef, ImageData};
use crate::write::writer::TagsById;
use crate::{outf, pdata, rx};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;

/// Reason to stop writing: `None` is an error, and empty data means that the directory is
/// dropped.
pub(super) struct Stop(pub Option<PStr>);

pub(super) type Res<T = ()> = Result<T, Stop>;

/// `return undef`
pub(super) const FAIL: Stop = Stop(None);

/// Value of an offset in new data until the position of the sub-directory is known.
pub(super) const DIR_PLACEHOLDER: i64 = 0xfeed_f00d;

/// Format of a value: the number in the directory entry and the name.
#[derive(Clone, Default)]
pub(super) struct Format {
    /// 0 if this isn't a format of IFDs.
    pub id: i64,
    pub name: PStr,
}

impl Format {
    pub fn new(name: impl Into<PStr>) -> Format {
        let name = name.into();
        Format { id: format_number(&name).unwrap_or(0), name }
    }

    pub fn from_id(id: i64) -> Format {
        Format { id, name: format_name(id).unwrap_or("").into() }
    }

    /// Size of one value in bytes.
    pub fn size(&self) -> i64 {
        format_bytes(self.id)
    }

    /// Number of values in some data (a fraction if the size doesn't fit).
    pub fn count(&self, size: i64) -> f64 {
        match self.size() {
            0 => 0.0,
            n => size as f64 / n as f64,
        }
    }
}

/// New value for a tag ID (the values of `%set`).
#[derive(Clone)]
pub(super) enum NewTag {
    /// There are conditions, which can only be evaluated when all data members of the tags
    /// before this one are known.
    Later,
    Tag(TagRef),
    /// Mandatory tag which this table doesn't have.
    Missing,
}

/// The mandatory tags of a directory. It is deleted if nothing else is left.
#[derive(Default)]
pub(super) struct Mandatory {
    /// Default value by tag ID.
    pub values: FxHashMap<i64, Sv>,
    /// `$allMandatory`: number of tags so far if all of them are mandatory and have the
    /// default value, `None` if there are others.
    pub all: Option<i64>,
    /// `$addMandatory`: number of tags that were added.
    pub added: i64,
}

/// A sub-directory that is added after the values of an IFD.
pub(super) struct SubDirData {
    pub data: PStr,
    pub fixup: Option<FixupRef>,
    /// Position of the pointer to this directory: in the values, or in the entries.
    pub offset: i64,
    pub in_values: bool,
    /// Image data that is copied later.
    pub blocks: Vec<BlockRef>,
    /// Tag that contained the directory if it isn't new.
    pub tag_id: Option<i64>,
}

/// State of `WriteExif` that is kept for all IFDs of a chain.
pub(super) struct IfdWriter<'a> {
    pub et: &'a mut ExifTool,
    pub table: Table,
    /// `$origDirInfo`: the directory as described by the caller. Some entries are changed
    /// for him.
    pub orig: &'a mut DirInfo,
    /// Private copy of this for an IFD that was read from the file.
    copy: Option<DirInfo>,

    /// Data that contains the IFD, and its position in the file relative to `base`.
    pub data: PStr,
    pub data_pos: i64,
    pub data_len: i64,
    /// Start of the IFD in the data. It must be read from the file if it isn't there.
    pub dir_start: i64,
    pub dir_len: i64,
    pub base: i64,
    /// The base before it was fixed.
    pub first_base: i64,
    pub raf: Option<Raf>,
    /// Name of the IFD.
    pub dir_name: String,
    /// Name for messages, which is more specific for maker notes.
    pub name: String,
    /// `$imageDataFlag`: level of this IFD. Only some image data can be copied later.
    pub image_flag: ImageData,
    /// Large data may be copied later.
    pub can_defer: bool,
    pub in_maker_notes: bool,
    /// `$strEnc`: character set of strings.
    pub charset: Option<String>,

    /// `$newData`
    pub out: Vec<u8>,
    pub fixup: FixupRef,
    /// `$nextIfdPos`: position of the pointer to the next IFD in the new data.
    next_ifd_pos: Option<i64>,
    /// `$deleteAll`: number of IFDs with mandatory tags only, `None` if there are others.
    pub delete_all: Option<i64>,
    /// `%offsetData`: new image data by `DataTag`.
    pub offset_data: FxHashMap<PStr, PStr>,
    /// `@offsetInfo`: offsets and sizes of image data for each IFD.
    pub offsets: Vec<Offsets>,
    /// `%validateInfo`
    pub validate_info: OffsetInfo,
    /// `%xDelete`: tags to delete because they are written in another directory.
    pub cross_deleted: FxHashSet<i64>,
    /// `@imageData`: blocks to copy later.
    pub blocks: Vec<BlockRef>,
}

/// An IFD while it is being written.
pub(super) struct Ifd {
    /// Number in the chain.
    pub number: usize,
    /// `$newStart`: start in the new data.
    pub new_start: i64,

    // ---- existing directory ----
    pub num_entries: i64,
    /// End of the entries.
    pub dir_end: i64,
    /// `%hasOldID`
    old_ids: FxHashSet<i64>,
    /// The entries aren't sorted by tag ID.
    unsorted: bool,
    /// Entry to read next.
    pub index: i64,
    /// `$lastTagID`: ID of the last tag read.
    pub last_id: i64,
    /// `$offList`: offsets of all values, to correct wrong counts.
    pub offset_list: Option<Vec<i64>>,
    /// `$valEnd`: end of the values so far, to correct wrong offsets.
    pub val_end: Sv,
    /// Number of invalid entries, and of those with a wrong count.
    pub ignored: i64,
    pub fixed_counts: i64,

    // ---- new values ----
    /// `@newTagInfo`: all tags of this table with a new value.
    pub new_tag_info: Vec<TagRef>,
    /// `%hasNewID`
    new_ids: FxHashSet<i64>,
    /// `%set`: tags to add, change or delete.
    pub set: FxHashMap<i64, NewTag>,
    /// `%mayDelete`: tags that are deleted if the condition is true for the old value.
    pub may_delete: FxHashSet<i64>,
    /// `@newTags`: IDs of the tags to write next.
    pub new_tags: VecDeque<i64>,
    /// `$addDirs`: tags with a sub-directory to create.
    pub add_dirs: TagsById,
    pub mandatory: Mandatory,
    /// `$wrongDir`: IFD where tags are deleted when they are written in this one instead.
    pub wrong_dir: Option<PStr>,

    // ---- position in both ----
    /// Existing tag, or `None` after the last one.
    pub old_id: Option<i64>,
    /// Tag that was written last. The next entry is read if it is the existing one.
    pub new_id: Option<i64>,

    // ---- new directory ----
    /// `$dirBuff`: the entries.
    pub entries: Vec<u8>,
    /// `$valBuff`: values that don't fit in the entries.
    pub values: Vec<u8>,
    /// Offsets in the entries (`None` if the directory is deleted).
    pub dir_fixup: Option<FixupRef>,
    /// Offsets in the values.
    pub val_fixups: Vec<FixupRef>,
    /// Offsets in the entries that are relative to the entry.
    pub entry_based_fixup: Option<FixupRef>,
    pub sub_dirs: Vec<SubDirData>,
}

impl Ifd {
    fn new(number: usize, new_start: i64) -> Ifd {
        Ifd {
            number,
            new_start,
            num_entries: 0,
            dir_end: 0,
            old_ids: FxHashSet::default(),
            unsorted: false,
            index: 0,
            last_id: -1,
            offset_list: None,
            val_end: Sv::Undef,
            ignored: 0,
            fixed_counts: 0,
            new_tag_info: Vec::new(),
            new_ids: FxHashSet::default(),
            set: FxHashMap::default(),
            may_delete: FxHashSet::default(),
            new_tags: VecDeque::new(),
            add_dirs: TagsById::default(),
            mandatory: Mandatory::default(),
            wrong_dir: None,
            old_id: Some(-1),
            new_id: Some(-1),
            entries: Vec::new(),
            values: Vec::new(),
            dir_fixup: Some(Fixup::new()),
            val_fixups: Vec::new(),
            entry_based_fixup: None,
            sub_dirs: Vec::new(),
        }
    }

    /// `defined $set{$id}`
    pub fn is_set(&self, id: i64) -> bool {
        matches!(self.set.get(&id), Some(NewTag::Later | NewTag::Tag(_)))
    }

    /// `$set{$id}`: definition of a new tag, if it is known already.
    pub fn new_tag(&self, id: i64) -> Option<TagRef> {
        match self.set.get(&id) {
            Some(NewTag::Tag(t)) => Some(t.clone()),
            _ => None,
        }
    }

    /// `$$addDirs{$id}`
    pub fn new_dir(&self, id: i64) -> Option<&TagRef> {
        self.add_dirs.get(&TagId::Int(id))
    }

    /// The value of the entry that is added next is a pointer.
    pub fn add_pointer(&self, marker: Option<&PStr>) {
        if let Some(fixup) = &self.dir_fixup {
            fixup.add_pointer(self.entries.len() as i64 + 8, marker.cloned(), false);
        }
    }

    /// Which entry comes next: the ID, and how the old ID compares to it (`$isNew`). `None`
    /// at the end.
    fn next_id(&mut self) -> Option<(i64, std::cmp::Ordering)> {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let (old, new) = match (self.old_id, self.new_tags.front().copied()) {
            (None, None) => return None,
            (None, Some(new)) => return Some((new, Greater)),
            // maker notes will have no new tags defined
            (Some(old), None) => return Some((old, if self.is_set(old) { Equal } else { Less })),
            (Some(old), Some(new)) => (old, new),
        };
        let mut order = old.cmp(&new);
        // special logic needed if directory has out-of-order entries
        if self.unsorted && order != Equal {
            if order == Greater && self.old_ids.contains(&new) {
                // we wanted to create the new tag, but an old tag
                // does exist with this ID, so defer writing the new tag
                order = Less;
            }
            if order == Less && self.new_ids.contains(&old) {
                // we wanted to write the old tag, but we have
                // a new tag with this ID, so move it up in the order
                self.new_tags.retain(|id| *id != old);
                self.new_tags.push_front(old);
                order = Equal;
            }
        }
        Some((if order == Greater { new } else { old }, order))
    }
}

/// `$n || $default` for a number that may be missing.
fn or_default(n: Option<i64>, default: i64) -> i64 {
    n.filter(|n| *n != 0).unwrap_or(default)
}

/// The name of an IFD without its number, and the number (0 if there is none).
pub(super) fn split_name(name: &str) -> (&str, i64) {
    let start = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (start, name[start.len()..].parse().unwrap_or(0))
}

impl<'a> IfdWriter<'a> {
    pub fn new(et: &'a mut ExifTool, dir: &'a mut DirInfo, table: Table) -> IfdWriter<'a> {
        let data = dir.data();
        let dir_start = dir.start();
        let data_len = or_default(dir.data_len, data.len() as i64);
        let dir_name = match dir.name() {
            n if n.is_empty() || n == "0" => "unknown".to_string(),
            n => n.to_text().into_owned(),
        };
        // use the name of the tag for sub-directories of maker notes
        let name = dir.get("Name").to_text();
        let specific = !matches!(&name[..], "" | "0") && dir_name == "MakerNotes" && !name.starts_with("MakerNote");
        // save byte order of existing EXIF
        if dir_name == "IFD0" || dir_name == "ExifIFD" {
            et.set("SaveExifByteOrder", byte_order().name());
        }
        // set encoding for strings
        let charset = Some(&et.options.charset_exif).filter(|c| table.group(0) == "EXIF" && c.truthy());
        let charset = charset.map(Sv::to_text);
        // allow multiple IFD's in IFD0-IFD1-IFD2... chain
        if (dir_name == "IFD0" || dir_name == "SubIFD") && dir.multi.is_none() {
            dir.multi = Some(1);
        }
        IfdWriter {
            data_pos: dir.pos(),
            data_len,
            dir_start,
            dir_len: or_default(dir.dir_len, data_len - dir_start),
            base: dir.base(),
            first_base: dir.base(),
            raf: dir.raf.clone(),
            name: if specific { name } else { dir_name.clone() },
            dir_name,
            can_defer: dir.image_data.is_set(),
            image_flag: dir.image_data.clone(),
            in_maker_notes: table.group(0) == "MakerNotes",
            charset,
            out: Vec::new(),
            fixup: dir.fixup.clone().unwrap_or_default(),
            next_ifd_pos: None,
            delete_all: Some(0),
            offset_data: FxHashMap::default(),
            offsets: Vec::new(),
            validate_info: OffsetInfo::default(),
            cross_deleted: FxHashSet::default(),
            blocks: Vec::new(),
            et,
            table,
            orig: dir,
            copy: None,
            data,
        }
    }

    /// Write the chain of IFDs and the image data.
    pub fn write(mut self) -> Option<PStr> {
        match self.write_all() {
            Ok(()) => {}
            Err(Stop(data)) => return data,
        }
        // return ImageData list
        if !self.blocks.is_empty() {
            self.orig.image_data = ImageData::Blocks(self.blocks);
        }
        // return empty string if no entries in directory
        // (could be up to 10 bytes and still be empty)
        if self.out.len() < 12 {
            return Some(PStr::EMPTY);
        }
        // set changed if ForceWrite tag was set to "EXIF"
        if self.et.w.force_write.contains(&b"EXIF"[..]) {
            self.et.w.changed += 1;
        }
        Some(self.out.into())
    }

    fn write_all(&mut self) -> Res {
        let mut number = 0;
        while self.write_ifd(number)? {
            number += 1;
        }
        // do our fixups now so we can more easily calculate offsets below
        self.fixup.apply(&mut self.out);
        self.write_images()
    }

    /// `$dirInfo` for the current IFD.
    pub fn dir(&self) -> &DirInfo {
        self.copy.as_ref().unwrap_or(self.orig)
    }

    /// Write one IFD, its values and sub-directories. Returns true if another IFD follows.
    fn write_ifd(&mut self, number: usize) -> Res<bool> {
        // make sure that Compression and SubfileType are defined for this IFD (for Condition's)
        self.et.set("Compression", "");
        self.et.set("SubfileType", "");
        let mut ifd = Ifd::new(number, self.out.len() as i64);
        self.load_ifd()?;
        self.scan_entries(&mut ifd)?;
        self.find_new_tags(&mut ifd);
        self.fix_base();
        self.find_mandatory(&mut ifd);
        self.list_new_tags(&mut ifd);
        self.write_entries(&mut ifd)?;
        self.report_problems(&mut ifd);
        self.finish_ifd(ifd)
    }

    /// `ExifErr($self, $msg, $table)`: report an error in a directory. The result is empty
    /// data if it is only a minor error that is ignored.
    ///
    /// @perl Image::ExifTool::Exif::ExifErr
    pub fn exif_err(&mut self, msg: String) -> Stop {
        // MakerNote errors are minor by default
        let mut minor = self.in_maker_notes || self.et.file_type == "MOV";
        if self.table.var("MINOR_ERRORS").truthy() {
            if minor && self.et.warn(format!("{msg}. IFD dropped.")) {
                return Stop(Some(PStr::EMPTY));
            }
            minor = true;
        }
        if self.et.error_minor(msg, minor) { FAIL } else { Stop(Some(PStr::EMPTY)) }
    }

    /// `UpdateTiffEnd($self, $end)`: remember where the known data of a TIFF file ends.
    ///
    /// @perl Image::ExifTool::Exif::UpdateTiffEnd
    pub fn update_tiff_end(&mut self, end: impl Into<Sv>) {
        let end = end.into();
        let old = self.et.get("TIFF_END");
        if old.is_defined() && old.to_num() < end.to_num() {
            self.et.set("TIFF_END", end);
        }
    }

    // ---- existing directory -------------------------------------------------------

    /// Read the IFD from the file if it isn't contained in our data.
    fn load_ifd(&mut self) -> Res {
        if (0..=self.data_len - 2).contains(&self.dir_start) {
            let end = || self.dir_start + 2 + 12 * get16u(&self.data, self.dir_start);
            if self.dir_len < 2 || end() <= self.data_len {
                return Ok(());
            }
        }
        let Some(raf) = self.raf.clone() else {
            // error if we can't load IFD (unless we are creating
            // from scratch, in which case dirLen will be zero)
            if self.dir_len != 0 && self.dir_start + 4 >= self.data_len {
                let what = if self.et.options.ignore_minor_errors.truthy() { "Deleted bad" } else { "Bad" };
                self.et.error_minor(format!("{what} {} directory", self.name), true);
            }
            return Ok(());
        };
        // read the count of entries in this IFD
        let offset = self.dir_start + self.data_pos;
        let count = raf.seek(offset + self.base, 0).then(|| raf.read_exact(2)).flatten();
        let Some(count) = count else {
            return Err(self.exif_err(format!("Bad IFD or truncated file in {}", self.name)));
        };
        let mut len = 12 * get16u(&count, 0);
        // (also read next IFD pointer if available)
        let entries = raf.read(len + 4);
        if (entries.len() as i64) < len {
            return Err(self.exif_err(format!("Error reading {}", self.name)));
        }
        self.data = [count, entries].concat().into();
        // update directory parameters for the newly loaded IFD
        self.dir_start = 0;
        self.data_pos = offset;
        self.data_len = self.data.len() as i64;
        self.dir_len = self.data_len;
        // make copy of dirInfo since we're going to modify it
        let mut dir = self.dir().clone();
        dir.data_pt = Some(self.data.clone());
        dir.dir_start = Some(0);
        dir.data_pos = Some(offset);
        dir.data_len = Some(self.data_len);
        dir.dir_len = Some(self.data_len);
        // only account for nextIFD pointer if we are going to use it
        let multi = dir.multi.is_some_and(|m| m != 0);
        if self.data_len == len + 6 && (multi || rx!(r"\0{4}$").is_match(&self.data)) {
            len += 4;
        }
        self.copy = Some(dir);
        self.update_tiff_end(offset + self.base + 2 + len);
        Ok(())
    }

    /// Look at the IDs of the existing entries, and sort them if necessary.
    fn scan_entries(&mut self, ifd: &mut Ifd) -> Res {
        ifd.dir_end = self.dir_start;
        if self.dir_start + 4 >= self.data_len {
            return Ok(());
        }
        ifd.num_entries = get16u(&self.data, self.dir_start);
        ifd.dir_end += 2 + 12 * ifd.num_entries;
        if ifd.dir_end > self.data_len {
            let n = (self.data_len - self.dir_start - 2) / 12;
            let Stop(dropped) = self.exif_err(format!("Truncated {} directory", self.name));
            if n == 0 || dropped.is_none() {
                return Err(FAIL);
            }
            ifd.num_entries = n; // continue processing the entries we have
        }
        // create lookup for existing tag ID's and determine if directory is sorted
        let allow_zero = self.table.contains(0);
        let mut last_id = -1;
        for i in 0..ifd.num_entries {
            let id = get16u(&self.data, self.dir_start + 2 + 12 * i);
            ifd.old_ids.insert(id);
            // check for proper sequence (but ignore null entries at end)
            if id < last_id && (id != 0 || allow_zero) {
                ifd.unsorted = true;
            }
            last_id = id;
        }
        // sort entries if out-of-order (but not in maker notes IFDs or RAW files)
        if ifd.unsorted && !self.in_maker_notes && self.et.is_raw_type() == 0 {
            let mut data = std::mem::take(&mut self.data).into_vec();
            sort_ifd(&mut data, self.dir_start, ifd.num_entries, allow_zero);
            self.data = data.into();
            if self.copy.is_none() {
                // (the caller must use the sorted data as well if it writes the original again)
                self.orig.set("SortedData", &self.data);
            }
            let msg = format!("Entries in {} were out of sequence. Fixed.", self.name);
            self.et.warn_minor(msg, 1);
            ifd.unsorted = false;
        }
        Ok(())
    }

    /// Fix base offsets of maker notes. (Some cameras incorrectly write them in IFD0.)
    fn fix_base(&mut self) {
        let dir = self.copy.as_mut().unwrap_or(self.orig);
        let in_exif = matches!(&dir.parent()[..], b"ExifIFD" | b"IFD0");
        if self.dir_name != "MakerNotes"
            || !in_exif
            || matches!(&self.et.tiff_type[..], b"ARW" | b"SR2")
            || self.et.flag("LeicaTrailerPos")
            || maker_notes::fix_base(self.et, dir) == 0
        {
            return;
        }
        self.base = dir.base();
        self.data_pos = dir.pos();
        // changed if ForceWrite tag was was set to "FixBase"
        if self.et.w.force_write.contains(&b"FixBase"[..]) {
            self.et.w.changed += 1;
        }
        let (make, model) = (self.et.str("Make"), self.et.str("Model"));
        if self.et.tiff_type == "SRW" && make == "SAMSUNG" && model == "EK-GN120" {
            self.et.error("EK-GN120 SRW files are too buggy to write");
        }
    }

    // ---- new values -----------------------------------------------------------------

    /// Get the new values for tags of this table.
    fn find_new_tags(&mut self, ifd: &mut Ifd) {
        ifd.wrong_dir = pdata!("WriteExif.pl/crossDelete").lookup(&self.dir_name).map(|n| n.to_pstr());
        ifd.new_tag_info = self.et.get_new_tag_info_list(Some(self.table));
        for tag in &ifd.new_tag_info {
            let Some(id) = tag.id().as_int() else { continue };
            ifd.new_ids.insert(id);
            // must evaluate Condition later when we have all DataMember's available
            let several = self.table.entry(id).is_some_and(|e| e.single().is_none());
            let later = several || tag.condition().is_some();
            ifd.set.insert(id, if later { NewTag::Later } else { NewTag::Tag(tag.clone()) });
        }
    }

    /// Add the mandatory tags if a new directory is created.
    fn find_mandatory(&mut self, ifd: &mut Ifd) {
        let no_mandatory = self.et.options.no_mandatory.truthy();
        let values = pdata!("WriteExif.pl/mandatory").lookup(&self.dir_name).filter(|_| !no_mandatory);
        let Some(values) = values else {
            self.delete_all = None; // don't remove directory (no mandatory entries)
            return;
        };
        let mandatory = &mut ifd.mandatory;
        mandatory.all = Some(0);
        let mut ids: Vec<i64> = Vec::new();
        for (id, val) in values.iter() {
            let id = Sv::from(id).to_int();
            ids.push(id);
            mandatory.values.insert(id, val.to_sv());
        }
        // use X/Y resolution values from JFIF if available
        if self.dir_name == "IFD0" && self.et.get("JFIFYResolution").is_defined() {
            let unit = self.et.int("JFIFResolutionUnit") + 1;
            let resolution = [
                (0x11a, self.et.get("JFIFXResolution")),
                (0x11b, self.et.get("JFIFYResolution")),
                (0x128, unit.into()),
            ];
            ids.extend(resolution.iter().map(|(id, _)| *id));
            mandatory.values.extend(resolution);
        }
        // add mandatory tags if creating a new directory
        if ifd.num_entries == 0 {
            for id in ids {
                if !ifd.is_set(id) {
                    ifd.set.insert(id, self.table.info(id).map_or(NewTag::Missing, NewTag::Tag));
                }
            }
        }
    }

    /// Make the sorted list of tags and sub-directories to write.
    fn list_new_tags(&mut self, ifd: &mut Ifd) {
        let mut ids: Vec<i64>;
        if self.in_maker_notes {
            // can't currently add new directories in MakerNotes, but allow
            // non-permanent makernotes tags to be added
            // (note: we may get into trouble if there are too many of these
            //  because we allow out-of-order tags in MakerNote IFD's but our
            //  logic to add new tags relies on ordered entries)
            let may_add = |id: &i64| ifd.new_tag(*id).is_some_and(|t| t.permanent() == Some(0));
            ids = ifd.set.keys().copied().filter(may_add).collect();
        } else {
            // get a hash of directories we will be writing in this one
            ifd.add_dirs = self.et.get_add_dir_hash(self.table, Some(&(&self.dir_name).into())).0;
            // make a union of tags & dirs (can set whole dirs, like MakerNotes)
            ids = ifd.set.keys().copied().chain(ifd.add_dirs.keys().filter_map(TagId::as_int)).collect();
        }
        ids.sort_unstable();
        ids.dedup();
        ifd.new_tags = ids.into();
    }

    // ---- entries ----------------------------------------------------------------------

    /// Loop through the entries of the new directory.
    fn write_entries(&mut self, ifd: &mut Ifd) -> Res {
        // patch for Canon EOS 40D firmware 1.0.4 bug (incorrect directory counts)
        if self.in_maker_notes && self.et.str("Model") == "Canon EOS 40D" {
            let format = get16u(&self.data, self.dir_start + 2 + 12 * (ifd.num_entries - 1) + 2);
            if !(1..=13).contains(&format) {
                // adjust the number of directory entries
                ifd.num_entries -= 1;
                ifd.dir_end -= 12;
                ifd.ignored = 1;
            }
        }
        let mut old = OldEntry::default();
        loop {
            if ifd.old_id.is_some() && ifd.old_id == ifd.new_id {
                // read next entry from existing directory
                if ifd.index >= ifd.num_entries {
                    ifd.old_id = None; // no more existing entries
                } else if !self.read_entry(ifd, &mut old)? {
                    continue;
                }
            }
            // write out all new tags, up to and including this one
            let Some((id, order)) = ifd.next_id() else { return Ok(()) };
            ifd.new_id = Some(id);
            let mut new = NewEntry::new(id, order, &old);
            if self.prepare_entry(ifd, &mut old, &mut new)? {
                self.add_entry(ifd, &old, new);
            }
        }
    }

    /// Check the image data, and warn about entries that were changed.
    fn report_problems(&mut self, ifd: &mut Ifd) {
        if !self.validate_info.is_empty() {
            let info = std::mem::take(&mut self.validate_info);
            validate_image_data(self.et, &info, &self.dir_name, true);
        }
        if ifd.ignored != 0 {
            let entries = if ifd.ignored > 1 { "ies" } else { "y" };
            let verb = if self.dir().fix_base.unwrap_or(0) != 0 { "Ignored" } else { "Removed" };
            let msg = format!("{verb} {} invalid entr{entries} from {}", ifd.ignored, self.name);
            self.et.warn_minor(msg, 1);
        }
        if ifd.fixed_counts != 0 {
            let s = if ifd.fixed_counts > 1 { "s" } else { "" };
            let msg = format!("Fixed invalid count{s} for {} {} tag{s}", ifd.fixed_counts, self.name);
            self.et.warn_minor(msg, 1);
        }
    }

    // ---- end of a directory -----------------------------------------------------------

    /// Write the directory counts, the entries, the pointer to the next IFD and the values,
    /// and add the sub-directories. Returns true if another IFD follows.
    fn finish_ifd(&mut self, mut ifd: Ifd) -> Res<bool> {
        let out = self.et.options.text_out.clone();
        let verbose = self.et.verbose();
        // determine now if there is or will be another IFD after this one
        let next_offset = if ifd.dir_end + 4 <= self.data_len { get32u(&self.data, ifd.dir_end) } else { 0 };
        let has_next = self.dir().multi.unwrap_or(0) != 0
            && (next_offset != 0
                // account for the case where we will create the next IFD
                // (IFD1 only, but not in TIFF-format images)
                || (self.dir_name == "IFD0" && self.et.w.adds_dir("IFD1") && self.et.file_type != "TIFF"));
        // calculate number of entries in new directory
        let mut count = ifd.entries.len() as i64 / 12;
        // delete entire directory if we deleted a tag and only mandatory tags remain or we
        // attempted to create a directory with only mandatory tags and there is no nextIFD
        if let Some(all @ 1..) = ifd.mandatory.all {
            if !has_next && (count < ifd.num_entries || ifd.num_entries == 0) {
                count = 0;
                ifd.entries.clear();
                ifd.values.clear();
                ifd.dir_fixup = None; // no fixups in this directory
                self.delete_all = self.delete_all.map(|n| n + 1);
                if verbose > 1 {
                    outf!(out, "    - {all} mandatory tag(s)\n");
                }
                self.et.w.changed -= ifd.mandatory.added; // didn't change these after all
            }
        }
        if ifd.number > 0 && count == 0 {
            if verbose != 0 {
                outf!(out, "  Deleting IFD1\n");
            }
            return Ok(false); // don't write IFD1 if empty
        }
        // apply one-time fixup for entry-based offsets
        if let Some(fixup) = ifd.entry_based_fixup.take() {
            fixup.shift.set(ifd.entries.len() as i64 + 4);
            fixup.apply(&mut ifd.entries);
        }
        // initialize next IFD pointer to zero
        let next_ifd = vec![0; self.next_ifd_size()];
        // add directory entry count to start of IFD and next IFD pointer to end
        self.out.extend_from_slice(&set16(count));
        self.out.extend_from_slice(&ifd.entries);
        self.out.extend_from_slice(&next_ifd);
        // get position of value data in the new data
        let val_pos = self.out.len() as i64;
        // go back now and set next IFD pointer if this isn't the first IFD
        if let Some(pos) = self.next_ifd_pos.filter(|p| *p != 0) {
            put32(ifd.new_start, &mut self.out, pos);
            self.fixup.add_marked(pos, "NextIFD"); // add fixup for this offset
        }
        // remember position of 'next IFD' pointer so we can set it next time around
        self.next_ifd_pos = (!next_ifd.is_empty()).then_some(val_pos - next_ifd.len() as i64);
        // add value data after IFD
        self.out.extend_from_slice(&ifd.values);
        self.add_sub_dirs(&mut ifd)?;
        // add fixup for all offsets in directory according to value data position
        // (which is at the end of this directory)
        if let Some(fixup) = &ifd.dir_fixup {
            fixup.start.set(ifd.new_start + 2);
            fixup.shift.set(val_pos - fixup.start.get());
            self.fixup.add_fixup(fixup);
        }
        // add valueData fixups, adjusting for position of value data
        for fixup in &ifd.val_fixups {
            fixup.add_start(val_pos);
            self.fixup.add_fixup(fixup);
        }
        // stop if no next IFD pointer
        Ok(has_next && self.start_next_ifd(next_offset))
    }

    /// Number of null bytes after the entries. Some cameras use a different amount of padding
    /// after the makernote IFD.
    fn next_ifd_size(&self) -> usize {
        if self.dir_name == "MakerNotes" && matches!(&self.dir().parent()[..], b"ExifIFD" | b"IFD0") {
            if let Some(pad @ (0 | 5..=32)) = maker_notes::get_maker_note_offset(self.et).1.first() {
                return *pad as usize;
            }
        }
        4
    }

    /// Add the sub-directories after the values, and set the pointers to them.
    fn add_sub_dirs(&mut self, ifd: &mut Ifd) -> Res {
        // The Sony Imaging Edge applications refuse to open an ARW/ARQ image whose
        // SubIFD comes before the ExifIFD in the file.  Sub-directories are generated
        // in tag order, and SubIFD (0x014a) sorts before ExifIFD (0x8769), so every
        // edit inverted Sony's order.  Write the ExifIFD first for Sony RAW
        // images to avoid this.  Each sub-directory carries its own pointer offset
        // and fixups, so appending them in a different order is safe. (github465)
        if matches!(&self.et.str("FileType")[..], b"ARW" | b"ARQ" | b"SR2") {
            // (don't reorder a directory with image data blocks to transfer)
            ifd.sub_dirs.sort_by_key(|s| !(s.tag_id == Some(0x8769) && s.blocks.is_empty()));
        }
        for sub in std::mem::take(&mut ifd.sub_dirs) {
            let len = self.out.len() as i64; // position of subdirectory in data
            if let Some(fixup) = &sub.fixup {
                fixup.add_start(len);
                self.fixup.add_fixup(fixup);
            }
            // must also update start position for ImageData fixups
            let mut block_size = 0;
            for block in &sub.blocks {
                if let Some(fixup) = &*block.fixup.borrow() {
                    fixup.add_start(len);
                    // save expected image data offset for calculating shift later
                    block.expected.set(Some(sub.data.len() as i64 + block_size));
                }
                block_size += block.total();
            }
            self.out.extend_from_slice(&sub.data); // add subdirectory to our data
            // set the pointer
            let mut offset = sub.offset;
            // if offset is in the values, it was added to the end of the entries
            // (plus 4 bytes for nextIFD pointer)
            if sub.in_values {
                offset += ifd.entries.len() as i64 + 4;
            }
            offset += ifd.new_start + 2; // get offset in the new data
            // check to be sure we got the right offset
            if get32u(&self.out, offset) != DIR_PLACEHOLDER {
                self.et.error(format!("Internal error while rewriting {}", self.name));
                return Err(FAIL);
            }
            // set the offset to the subdirectory data
            put32(len, &mut self.out, offset);
            self.fixup.add(offset); // add fixup for this offset
        }
        Ok(())
    }

    /// Continue with the next IFD of the chain. False if it shouldn't be written.
    fn start_next_ifd(&mut self, next_offset: i64) -> bool {
        let out = self.et.options.text_out.clone();
        let verbose = self.et.verbose() != 0;
        if next_offset != 0 {
            // continue with next IFD
            self.dir_start = next_offset - self.data_pos;
        } else {
            // create IFD1 if necessary
            if verbose {
                outf!(out, "  Creating IFD1\n");
            }
            self.use_empty_ifd();
        }
        // increment IFD name
        let (start, number) = split_name(&self.dir_name);
        self.name = format!("{}{}", split_name(&self.name).0, number + 1);
        self.dir_name = format!("{start}{}", number + 1);
        self.et.dir_name = Some((&self.dir_name).into());
        if let Some(last) = self.et.path.last_mut() {
            *last = (&self.dir_name).into();
        }
        if next_offset == 0 {
            return true;
        }
        // guard against writing the same directory twice
        let addr = next_offset + self.base;
        if let Some(prev) = self.et.processed.get(&addr) {
            let msg = format!("{} pointer references previous {prev} directory", self.name);
            self.et.error_minor(msg, true);
            return false;
        }
        self.et.processed.insert(addr, (&self.name).into());

        if self.dir_name == "SubIFD1" && !validate_ifd(self.dir(), Some(self.dir_start)) {
            if self.et.tiff_type == "TIFF" {
                self.et.error_minor("Ignored bad IFD linked from SubIFD", true);
            } else if verbose {
                self.et.warn("Ignored bad IFD linked from SubIFD");
            }
            return false; // don't write bad IFD
        }
        let delete = self.et.w.del_group.get(self.dir_name.as_bytes()).copied().unwrap_or(0);
        if delete == 0 {
            if verbose {
                outf!(out, "  Rewriting {}\n", self.name);
            }
            return true;
        }
        if verbose {
            outf!(out, "  Deleting {}\n", self.dir_name);
        }
        if self.raf.is_some() {
            let msg = format!("Deleting {} also deletes subsequent IFD's and possibly image data", self.dir_name);
            self.et.error_minor(msg, true);
        }
        self.et.w.changed += 1;
        if delete != 2 || !self.et.w.adds_dir(&self.dir_name) {
            return false; // don't write this IFD (or any subsequent IFD)
        }
        self.use_empty_ifd(); // start with empty IFD
        true
    }

    /// Continue with an IFD without entries.
    fn use_empty_ifd(&mut self) {
        self.data = PStr::from_static(&[0, 0]);
        self.dir_start = 0;
        self.dir_len = 2;
        self.data_len = 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(split_name("IFD0"), ("IFD", 0));
        assert_eq!(split_name("SubIFD"), ("SubIFD", 0));
        assert_eq!(split_name("IFD10"), ("IFD", 10));
    }

    #[test]
    fn next_ids() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let mut ifd = Ifd::new(0, 0);
        ifd.new_tags = [3, 5].into();
        ifd.old_id = Some(2);
        assert_eq!(ifd.next_id(), Some((2, Less)));
        ifd.old_id = Some(3);
        assert_eq!(ifd.next_id(), Some((3, Equal)));
        ifd.old_id = Some(4);
        assert_eq!(ifd.next_id(), Some((3, Greater)));
        // an existing tag with the same ID comes later
        ifd.unsorted = true;
        ifd.old_ids.insert(3);
        assert_eq!(ifd.next_id(), Some((4, Less)));
        // this tag is in the list, but not at the right place
        ifd.old_id = Some(5);
        ifd.new_ids.insert(5);
        assert_eq!(ifd.next_id(), Some((5, Equal)));
        assert_eq!(ifd.new_tags, [5, 3]);
        ifd.new_tags.clear();
        ifd.old_id = None;
        assert_eq!(ifd.next_id(), None);
    }
}
