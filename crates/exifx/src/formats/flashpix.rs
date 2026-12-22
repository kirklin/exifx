// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `FlashPix.pm`: compound files of Microsoft Windows, and FlashPix images.
//!
//! A compound file is like a small file system. It has sectors of (usually) 512 bytes, and a
//! file allocation table (FAT) with the number of the next sector for each of them. Small
//! streams are in the smaller sectors of the "Ministream", which has its own table (mini-FAT).
//! Each entry of the directory points to its siblings and its first child.
//!
//! FlashPix images are such files, and so are the documents of old versions of Microsoft Word,
//! Excel and PowerPoint, 3ds Max, Flash and others. Most metadata is in [property
//! sets](properties). Some cameras store the streams of a FlashPix image in APP2 segments of
//! JPEG images, where they are listed in a segment of their own.

mod contents;
mod properties;
mod word;

pub(crate) use properties::read_variant;

use crate::engine::binary::{be16, be32, get16u, get32u, get8u, set_order, Order};
use crate::engine::charset::{convert, TextOrder};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{get_tag_table, table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::pstr::substr_from;
use crate::perl::symtab::warnings_enabled;
use crate::perl::{self, PStr, Sv};
use contents::ImagePosition;
use rustc_hash::{FxHashMap, FxHashSet};
use std::ops::ControlFlow;

crate::subs! { "Image::ExifTool::FlashPix" =>
    // (constants of the file format and of its types of values)
    Val HDR_SIZE = |_, _| Sv::Int(512);
    Val DIF_SECT = |_, _| Sv::Int(0xffff_fffc);
    Val FAT_SECT = |_, _| Sv::Int(0xffff_fffd);
    Val END_OF_CHAIN = |_, _| Sv::Int(END_OF_CHAIN);
    Val FREE_SECT = |_, _| Sv::Int(FREE_SECTOR);
    Val VT_VECTOR = |_, _| Sv::Int(0x1000);
    Val VT_ARRAY = |_, _| Sv::Int(0x2000);
    Val VT_BYREF = |_, _| Sv::Int(0x4000);
    Val VT_RESERVED = |_, _| Sv::Int(0x8000);
    Val VT_VARIANT = |_, _| Sv::Int(12);
    Val VT_LPSTR = |_, _| Sv::Int(30);
    Process ProcessFPX = process_fpx;
    Process ProcessFPXR = process_fpxr;
    Process ProcessProperties = properties::process_properties;
    Process ProcessContents = contents::process_contents;
    Process ProcessWordDocument = word::process_word_document;
    Process ProcessCommentBy = word::process_comment_by;
    Process ProcessLastSavedBy = word::process_last_saved_by;
    Val ProcessHyperlinks = |et, a| a.first().map(|v| properties::hyperlinks(et, &v.to_pstr())).unwrap_or_default();
    Val ConvertDTTM = |_, a| word::convert_dttm(&a.first().cloned().unwrap_or_default()).into();
}

/// `FPXR`: the list of all streams in FPXR segments. It stays for the next file if the last
/// segment is damaged.
#[derive(Default)]
struct Streams(Option<Vec<FpxrStream>>);

#[derive(Default)]
struct State {
    /// `FujiPreview`: preview image from FPXR segments that aren't in this list
    preview: Option<Vec<u8>>,
    /// `IeImg_lkup` and `IeImg_class`: positions of the images in a vignette file by number
    images: FxHashMap<i64, ImagePosition>,
}

// ---- APP2 segments of JPEG images ------------------------------------------------------------

/// A stream in FPXR segments. (The default value and the class ID aren't used.)
struct FpxrStream {
    name: PStr,
    /// Number of bytes, or [`STORAGE`]
    size: i64,
    tag: Option<TagRef>,
    /// The part of the stream that was read. `None` before the first segment and after the last.
    data: Option<Vec<u8>>,
}

/// Size of a storage, which is a directory and has a class ID.
const STORAGE: i64 = 0xffff_ffff;

/// Size of the header of a segment with stream data.
const STREAM_HEADER: i64 = 13;

/// Extract information from a JPEG APP2 FPXR segment.
///
/// @perl Image::ExifTool::FlashPix::ProcessFPXR
fn process_fpxr(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    if dir.len() < STREAM_HEADER {
        et.warn("FPXR segment too small");
        return 0;
    }
    // get version and segment type (version is 0 in all my samples)
    let (version, kind) = (get8u(&data, 5), get8u(&data, 6));
    match kind {
        // a "Contents List" segment
        1 => {
            if version != 0 {
                et.warn(format!("Untested FPXR version {version}"));
            }
            if et.kept_state::<Streams>().0.take().is_some() {
                et.warn("Multiple FPXR contents lists");
            }
            // (must do this last so we don't save list on error)
            match read_contents_list(et, &data, dir.len(), table) {
                Ok(list) => et.kept_state::<Streams>().0 = Some(list),
                Err(msg) => {
                    et.warn(msg);
                    return 0;
                }
            }
        }
        // a "Stream Data" segment
        2 => add_stream_data(et, &data, dir, table),
        // a "Reserved" segment
        3 => {}
        _ => {
            et.warn(format!("Unknown FPXR segment (type {kind})"));
        }
    }
    // clean up if this was the last FPXR segment
    if dir.flag("LastFPXR") {
        for stream in et.kept_state::<Streams>().0.take().unwrap_or_default() {
            if let Some(data) = stream.data.filter(|d| !d.is_empty()) {
                // parse it even though it isn't the proper length
                handle_stream(et, table, &stream.name, stream.tag, data.into());
            }
        }
        if let Some(preview) = et.state::<State>().preview.take() {
            et.found_tag("PreviewImage", preview);
        }
    }
    1
}

/// Read the list of all streams. Returns a warning if it is damaged.
fn read_contents_list(
    et: &mut ExifTool,
    data: &PStr,
    len: i64,
    table: Table,
) -> Result<Vec<FpxrStream>, &'static str> {
    let num = be16(data, 7);
    et.verbose_dir("Contents List", Some(num), None);
    let mut pos = 9;
    let mut list = Vec::new();
    for entry in 0..num {
        if pos as i64 + 4 > len {
            return Err("Truncated FPXR contents");
        }
        let size = be32(data, pos);
        pos += 5;
        // according to the spec, this string is little-endian
        // (very odd, since the size word is big-endian),
        // and the first char must be '/'
        let path = stream_path(data, pos).ok_or("Invalid FPXR stream name")?;
        pos += path.len() + 2;
        // convert stream pathname to ascii
        let path = convert(&path, "UTF16", Order::Little, "Latin", TextOrder::Current);
        if et.verbose() != 0 {
            let size = if size == STORAGE { "storage".into() } else { format!("{size} bytes") };
            let (before, after) = (format!("  |  {entry}) Name: '"), format!("' [{size}]\n"));
            et.vprint(0, [before.as_bytes(), &path, after.as_bytes()].concat());
        }
        // remove directory specification
        let name = path.rsplit(|&c| c == b'/').next().map(PStr::from).unwrap_or_default();
        // skip storage class ID if necessary
        if size == STORAGE {
            pos += 16;
            if pos > data.len() {
                return Err("Truncated FPXR storage class ID");
            }
        }
        // find the tagInfo if available
        let tag = if table.is_true(&TagId::from(&name)) { None } else { find_instance(et, table, &name, false) };
        list.push(FpxrStream { name, size, tag, data: None });
    }
    Ok(list)
}

/// Path of a stream at a position: UTF-16 text that starts with a slash, up to a null.
fn stream_path(data: &PStr, pos: usize) -> Option<PStr> {
    let text = data.get(pos..)?;
    let len = text.as_chunks::<2>().0.iter().position(|c| c == b"\0\0")? * 2;
    text.starts_with(b"/\0").then(|| text[..len].into())
}

/// Definition of a tag after removing the instance number or class ID from the name of its
/// stream. Files may also have the instance numbers of `IeImg` streams.
fn find_instance(et: &mut ExifTool, table: Table, name: &PStr, file: bool) -> Option<TagRef> {
    let digits = u8::is_ascii_digit;
    let hex = |c: &u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
    let name = without_newline(name);
    let id = strip_instance(table, name, b' ', 6, digits)
        .or_else(|| strip_instance(table, name, b'_', 16, hex))
        .or_else(|| strip_instance(table, name, b'_', 4, digits).filter(|_| file))?;
    et.get_tag_info(table, id)
}

/// A name without a newline at its end, which may follow the number of an instance.
fn without_newline(name: &[u8]) -> &[u8] {
    name.strip_suffix(b"\n").unwrap_or(name)
}

/// Remove a separator and a number of digits from the end of a name, if the rest is a known tag.
fn strip_instance(table: Table, name: &[u8], sep: u8, len: usize, is_digit: impl Fn(&u8) -> bool) -> Option<TagId> {
    let (id, number) = name.split_at_checked(name.len().checked_sub(len + 1)?)?;
    let id = TagId::from(id);
    (number[0] == sep && number[1..].iter().all(is_digit) && table.is_true(&id)).then_some(id)
}

/// Add the data of a segment to its stream.
fn add_stream_data(et: &mut ExifTool, data: &PStr, dir: &DirInfo, table: Table) {
    // get the contents list index and stream data offset
    let (index, offset) = (be16(data, 7), be32(data, 9));
    let (start, len) = (dir.start(), dir.len());
    let streams = et.kept_state::<Streams>().0.as_mut();
    let Some(stream) = streams.and_then(|l| l.get_mut(index as usize)) else {
        let state = et.state::<State>();
        // hack for improperly stored FujiFilm PreviewImage (stored with no contents list)
        let image = substr_from(data, start + 60);
        if index == 512 && len > 60 && (state.preview.is_some() || len > 64 && image.starts_with(b"\xff\xd8\xff\xdb")) {
            // recombine PreviewImage, skipping 13-byte FPXR header + 47-byte Fuji header
            state.preview.get_or_insert_default().extend_from_slice(image);
        } else if index != 255 {
            // (Kodak uses index 255 for a free segment in images from some cameras)
            et.warn(format!("Unlisted FPXR segment (index {index})"));
        }
        return;
    };
    let mut start = start + STREAM_HEADER;
    let mut bad_offset = false;
    if let Some(old) = &stream.data {
        // add data at the proper offset to the stream
        let overlap = old.len() as i64 - offset;
        if overlap < 0 || len - overlap < STREAM_HEADER {
            bad_offset = true;
        } else {
            // ignore any overlapping data in this segment
            // (this seems to be the convention)
            start += overlap;
        }
    }
    // (the offset for first segment of this type is ignored: in
    // my sample images, this isn't always zero as one would expect)
    let all = stream.data.get_or_insert_default();
    all.extend_from_slice(substr_from(data, start));
    // save value for this tag if stream is complete
    let (found, size) = (all.len() as i64, stream.size);
    let complete = (found >= size).then(|| (stream.name.clone(), stream.tag.clone(), stream.data.take()));
    if bad_offset {
        et.warn_minor(format!("Bad FPXR stream {index} offset"), 1);
    }
    if let Some((name, tag, Some(mut data))) = complete {
        et.vprint(0, format!("  + [FPXR stream {index}, {found} bytes]\n"));
        if found > size {
            et.warn("Extra data in FPXR segment (truncated)");
            data.truncate(size as usize);
        }
        handle_stream(et, table, &name, tag, data.into());
    }
}

/// Extract the information from a complete stream.
fn handle_stream(et: &mut ExifTool, table: Table, name: &PStr, tag: Option<TagRef>, data: PStr) {
    let parms = Parms { data_pt: Some(data.clone()), tag_info: tag, ..Parms::default() };
    et.handle_tag_with(table, name, data, parms);
}

// ---- sectors ---------------------------------------------------------------------------------

/// Size of the header of a file.
const HEADER_SIZE: i64 = 512;

/// Sector numbers with a special meaning.
const END_OF_CHAIN: i64 = 0xffff_fffe;
const FREE_SECTOR: i64 = 0xffff_ffff;

/// A file or stream that is divided into sectors.
struct Sectors {
    raf: Raf,
    /// Size of each sector
    size: i64,
    /// Size of the header
    start: i64,
    /// Number of the next sector for each sector
    fat: PStr,
    large_files: bool,
}

impl Sectors {
    /// Read a sector.
    fn read(&self, sector: i64) -> Option<PStr> {
        self.raf.read_at(self.position(sector), self.size)
    }

    fn position(&self, sector: i64) -> i64 {
        sector.saturating_mul(self.size).saturating_add(self.start)
    }

    /// Load chain of sectors.
    ///
    /// @perl Image::ExifTool::FlashPix::LoadChain
    fn load_chain(&self, first: i64) -> Option<PStr> {
        let mut chain = Vec::new();
        let mut loaded = FxHashSet::default();
        let mut sector = first;
        while sector < END_OF_CHAIN {
            if !loaded.insert(sector) {
                return None; // avoid infinite loop
            }
            if self.position(sector) > 0x7fff_ffff && !self.large_files {
                return None;
            }
            chain.extend_from_slice(&self.read(sector)?);
            // step to next sector in chain
            if sector * 4 > self.fat.len() as i64 - 4 {
                return None;
            }
            sector = get32u(&self.fat, sector * 4);
        }
        Some(chain.into())
    }
}

/// Size of a sector from its shift in the header: `1 << $n`
fn sector_size(shift: i64) -> u64 {
    u32::try_from(shift).ok().and_then(|n| 1_u64.checked_shl(n)).unwrap_or(0)
}

/// Size to use for reading. (No file is larger than this limit.)
fn limited(size: u64) -> i64 {
    size.min(1 << 40) as i64
}

/// The header of a file.
struct Header {
    data: PStr,
    /// Number of FAT sectors
    fat_count: i64,
    /// First directory sector
    dir_start: i64,
    /// Minimum size for big-FAT streams
    mini_cutoff: i64,
    /// First sector of mini-FAT
    mini_start: i64,
    /// First sector and number of sectors with more sector numbers of the FAT (DIF)
    dif_start: i64,
    dif_count: i64,
}

impl Header {
    fn new(data: PStr) -> Header {
        Header {
            fat_count: get32u(&data, 0x2c),
            dir_start: get32u(&data, 0x30),
            mini_cutoff: get32u(&data, 0x38),
            mini_start: get32u(&data, 0x3c),
            dif_start: get32u(&data, 0x44),
            dif_count: get32u(&data, 0x48),
            data,
        }
    }

    fn sector_size(&self) -> i64 {
        limited(sector_size(get16u(&self.data, 0x1e)))
    }

    fn mini_size(&self) -> i64 {
        limited(sector_size(get16u(&self.data, 0x20)))
    }

    fn print(&self, et: &ExifTool) {
        let [size, mini_size] = [0x1e, 0x20].map(|pos| sector_size(get16u(&self.data, pos)));
        et.vprint(0, format!("  Sector size={size}\n  FAT: Count={}\n", self.fat_count));
        et.vprint(0, format!("  DIR: Start={}\n", self.dir_start));
        let (start, count, cutoff) = (self.mini_start, get32u(&self.data, 0x40), self.mini_cutoff);
        et.vprint(
            0,
            format!("  MiniFAT: Mini-sector size={mini_size} Start={start} Count={count} Cutoff={cutoff}\n"),
        );
        et.vprint(0, format!("  DIF FAT: Start={} Count={}\n", self.dif_start, self.dif_count));
    }

    /// Load the FAT. Returns an error if it can't be read.
    fn load_fat(&self, et: &mut ExifTool, file: &Sectors) -> Result<PStr, String> {
        let mut fat = Vec::new();
        let mut count = 0;
        let mut dif_count = 0;
        let mut next = self.dif_start;
        let mut loaded = FxHashSet::default();
        // the first sector numbers are in the header
        let mut numbers = self.data.slice(0x4c..);
        loop {
            for pos in (0..numbers.len() / 4).map(|i| i * 4) {
                let sector = get32u(&numbers, pos);
                if sector == FREE_SECTOR {
                    continue;
                }
                let data = file.read(sector).ok_or_else(|| format!("Error reading FAT from sector {sector}"))?;
                fat.extend_from_slice(&data);
                count += 1;
            }
            if next >= END_OF_CHAIN {
                break;
            }
            // read next DIF (Dual Indirect FAT) sector
            dif_count += 1;
            if dif_count > self.dif_count {
                et.warn("Unterminated DIF FAT");
                break;
            }
            if !loaded.insert(next) {
                et.warn("Cyclical reference in DIF FAT");
                break;
            }
            let data = file.read(next).ok_or_else(|| format!("Error reading DIF sector {next}"))?;
            // the last number is the next DIF in chain
            let end = file.size - 4;
            next = get32u(&data, end);
            numbers = data.substr(0, end.max(0));
        }
        if count != self.fat_count {
            let expected = self.fat_count;
            et.warn(format!("Bad number of FAT sectors (expected {expected} but found {count})"));
        }
        Ok(fat.into())
    }
}

// ---- directory -------------------------------------------------------------------------------

/// An entry of the directory.
struct Entry {
    index: i64,
    /// Type: 0=invalid, 1=storage, 2=stream, 3=lockbytes, 4=property, 5=root
    kind: i64,
    name: PStr,
    /// 0=red, 1=black
    color: i64,
    /// Left and right sibling, first child
    links: [Option<i64>; 3],
    /// Start sector number
    sector: i64,
    /// Stream length
    size: i64,
}

impl Entry {
    const SIZE: usize = 128;

    fn new(index: usize, data: &PStr) -> Entry {
        // get entry name (note: this is supposed to be length in 2-byte
        // characters but this isn't what is done in my sample FPX file, so
        // be very tolerant of this count -- it's null terminated anyway)
        let len = get16u(data, 0x40).min(32);
        let name = convert(&data.substr(0, len * 2), "UTF16", Order::Little, "Latin", TextOrder::Current);
        let link = |pos| Some(get32u(data, pos)).filter(|&n| n != FREE_SECTOR);
        Entry {
            index: index as i64,
            kind: get8u(data, 0x42),
            name: name.before_null(), // (in case length was wrong)
            color: get8u(data, 0x43),
            links: [link(0x44), link(0x48), link(0x4c)],
            sector: get32u(data, 0x74),
            size: get32u(data, 0x78),
        }
    }

    /// Name of the type.
    fn type_name(&self) -> &'static str {
        ["INVALID", "STORAGE", "STREAM", "LOCKBYTES", "PROPERTY", "ROOT"].get(self.kind as usize).unwrap_or(&"")
    }
}

/// What a stream may contain.
enum Stream {
    Unknown,
    /// An object with a numbered name. The type isn't known until the data is read.
    Embedded,
    Known(TagRef),
}

impl Stream {
    fn tag(&self) -> Option<&TagRef> {
        if let Stream::Known(t) = self { Some(t) } else { None }
    }
}

/// Reads the streams of a file.
struct Directory {
    table: Table,
    file: Sectors,
    /// The "Ministream" with its mini-FAT. It is loaded with the first entry of the directory.
    mini: Option<Sectors>,
    mini_size: i64,
    mini_fat: PStr,
    mini_cutoff: i64,
    /// Number of the next object to extract, if the ExtractEmbedded option is set
    next_object: Option<i64>,
    /// The hierarchy of all entries
    tree: FxHashMap<i64, Node>,
    /// Index of the entry for the number of each tag (`NUM_FOUND`)
    sources: FxHashMap<i64, i64>,
}

impl Directory {
    /// Process one entry.
    fn process(&mut self, et: &mut ExifTool, entry: &Entry) -> ControlFlow<()> {
        if entry.kind == 0 {
            return ControlFlow::Continue(()); // skip invalid entries
        }
        if entry.kind > 5 {
            et.warn(format!("Invalid directory entry type {}", entry.kind));
            return ControlFlow::Break(()); // rest of directory is probably garbage
        }
        if entry.name == "0" && self.next_object.is_none() {
            et.warn_minor("Use the ExtractEmbedded option to extract embedded information", 3);
        }
        // load Ministream (referenced from first directory entry)
        if self.mini.is_none() {
            let Some(data) = self.file.load_chain(entry.sector) else {
                et.warn("Error loading Mini-FAT stream");
                return ControlFlow::Break(());
            };
            let raf = Raf::from_data(data);
            let fat = self.mini_fat.clone();
            self.mini = Some(Sectors { raf, size: self.mini_size, start: 0, fat, large_files: false });
        }
        let stream = self.identify(et, &entry.name);
        // save information about object hierarchy
        self.tree.entry(entry.index).or_default().links = entry.links;
        if matches!(stream, Stream::Unknown) && et.verbose() == 0 {
            return ControlFlow::Continue(());
        }
        let data = self.load(et, entry, stream.tag());
        if et.verbose() != 0 {
            print_entry(et, entry, stream.tag(), &data);
        }
        if data.truthy() {
            let first = et.num_found + 1;
            self.extract(et, entry, &stream, data);
            // save object index number for all found tags
            self.sources.extend((first..=et.num_found).map(|n| (n, entry.index)));
        }
        ControlFlow::Continue(())
    }

    /// Find out what is in a stream by its name.
    fn identify(&mut self, et: &mut ExifTool, name: &PStr) -> Stream {
        let id = TagId::from(name);
        let tag = if self.table.is_true(&id) {
            et.get_tag_info(self.table, id)
        } else if let Some(n) = self.next_object.filter(|n| *name == format!("{n:x}")) {
            self.next_object = Some(n + 1); // tag to look for next
            return Stream::Embedded;
        } else {
            find_instance(et, self.table, name, true)
        };
        tag.map_or(Stream::Unknown, Stream::Known)
    }

    /// Load the data for stream types.
    fn load(&self, et: &mut ExifTool, entry: &Entry, tag: Option<&TagRef>) -> PStr {
        let mini = self.mini.as_ref();
        match entry.type_name() {
            "STREAM" => {
                let data = if entry.size >= self.mini_cutoff {
                    // stream is in the main FAT
                    self.file.load_chain(entry.sector)
                } else if entry.size != 0 {
                    // stream is in the mini-FAT
                    mini.and_then(|m| m.load_chain(entry.sector))
                } else {
                    Some(PStr::EMPTY)
                };
                data.unwrap_or_else(|| {
                    let name = tag.map_or_else(|| "unknown".into(), |t| t.name());
                    et.warn([b"Error reading ", &name[..], b" stream"].concat());
                    PStr::EMPTY
                })
            }
            "ROOT" => mini.and_then(|m| m.raf.mem_data()).unwrap_or_default(),
            _ => PStr::EMPTY,
        }
    }

    /// Extract the information from a stream.
    fn extract(&self, et: &mut ExifTool, entry: &Entry, stream: &Stream, mut data: PStr) {
        let tag = match stream {
            Stream::Unknown => return,
            Stream::Embedded => None,
            Stream::Known(tag) => Some(tag),
        };
        if let Some((tag, sub)) = tag.and_then(|t| Some((t, t.sub_dir()?))) {
            let mut dir = DirInfo {
                dir_start: sub.get("DirStart").defined().map(|v| v.to_int()),
                dir_len: Some(data.len() as i64),
                multi: tag.get("Multi").defined().map(|v| v.to_int()),
                data_pt: Some(data),
                ..DirInfo::default()
            };
            if let Some(table) = sub.tag_table.as_ref().and_then(get_tag_table) {
                et.process_directory_with(&mut dir, table, sub.process_proc.as_ref());
            }
            return;
        }
        // (only streams and the root have a size)
        if matches!(entry.type_name(), "STREAM" | "ROOT") {
            if entry.size > data.len() as i64 {
                et.warn("Truncated object");
                return;
            }
            data = data.substr(0, entry.size);
        }
        match (tag, image_number(&entry.name)) {
            (Some(tag), Some(num)) => self.extract_image(et, tag, num, data),
            (Some(tag), None) => {
                et.found_tag(tag, data);
            }
            (None, _) => self.extract_embedded(et, &data),
        }
    }

    /// Extract an image from a vignette file, and its position if it is known.
    fn extract_image(&self, et: &mut ExifTool, tag: &TagRef, num: i64, data: PStr) {
        // set document number for embedded images and their positions
        et.doc_count += 1;
        et.doc_num = et.doc_count.into();
        et.found_tag(tag, data);
        if let Some(image) = et.state::<State>().images.remove(&num) {
            et.handle_tag(self.table, "IeImg_rect", image.rect);
            if let Some(class) = image.class.filter(PStr::truthy) {
                et.handle_tag(self.table, "IeImg_class", class);
            }
        }
        et.doc_num = Sv::Undef;
    }

    /// Extract some embedded information from PNG Plus images.
    fn extract_embedded(&self, et: &mut ExifTool, data: &PStr) {
        const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
        const JPEG: &[u8] = b"\xff\xd8\xff\xe0";
        let image = (19..=40).rev().map(|n| substr_from(data, n)).find(|d| d.starts_with(JPEG) || d.starts_with(PNG));
        if let Some(image) = image {
            let id = if image.starts_with(JPEG) { "_eeJPG" } else { "_eePNG" };
            et.handle_tag(self.table, id, image);
        } else if data.starts_with(b"\0\x80\0\0\x01\0\0\0\x0e\0") && data.len() > 18 {
            let len = get8u(data, 17);
            if len + 18 <= data.len() as i64 {
                let name = et.decode_order(&data.substr(18, len), "UTF16", Order::Little);
                et.handle_tag(self.table, "_eeLink", name);
            }
        }
    }
}

/// Number of an embedded image: `/^IeImg_0*(\d+)$/`
fn image_number(name: &[u8]) -> Option<i64> {
    let digits = without_newline(name).strip_prefix(b"IeImg_")?;
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    // (if the number is too large, there is no position for it)
    std::str::from_utf8(digits).ok().filter(|d| !d.is_empty()).map(|d| d.parse().unwrap_or(i64::MAX))
}

/// Print an entry of the directory.
fn print_entry(et: &mut ExifTool, entry: &Entry, tag: Option<&TagRef>, data: &PStr) {
    let kind = entry.type_name();
    let mut extra = if kind == "ROOT" { " (Ministream)".to_string() } else { String::new() };
    let color = match entry.color {
        0 => "Red".into(),
        1 => "Black".into(),
        n => n.to_string(),
    };
    extra += &format!(" Type={kind} Flags={color}");
    for (name, link) in ["Left", "Right", "Child"].iter().zip(entry.links) {
        if let Some(n) = link {
            extra += &format!(" {name}={n}");
        }
    }
    if matches!(kind, "STREAM" | "ROOT") {
        // (this isn't given as Size so we can see the rest of the stream if larger)
        extra += &format!(" Size={}", entry.size);
    }
    let number = without_newline(&entry.name);
    let is_number = matches!(number.len(), 1..=3) && number.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
    let parms = Parms {
        index: Some(entry.index),
        value: Some(data.clone().into()),
        data_pt: Some(data.clone()),
        extra: Some(extra.into()),
        name: (tag.is_none() && is_number).then(|| [b"Unknown_0x", &entry.name[..]].concat().into()),
        ..Parms::default()
    };
    et.verbose_info(Some(&TagId::from(&entry.name)), tag, &parms);
}

/// Extract information from a FlashPix (FPX) file.
///
/// @perl Image::ExifTool::FlashPix::ProcessFPX
fn process_fpx(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    // handle FPX format in memory from PNG cpIp chunk
    let raf = dir.raf.clone().unwrap_or_else(|| Raf::from_data(dir.data()));
    // read header and check signature
    let Some(header) = raf.read_exact(HEADER_SIZE) else { return 0 };
    if !header.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        return 0;
    }
    // set FileType initially based on file extension (we may override this later)
    let ext = et.file_ext.clone().filter(|e| pdata!("FlashPix.pm/fpxFileType").contains(e));
    et.set_file_type_to(Some(&ext.map_or("FPX".into(), |e| e.to_text().into_owned())), None, None);
    set_order(if header[0x1c..0x1e] == *b"\xff\xfe" { Order::Big } else { Order::Little });

    let header = Header::new(header);
    header.print(et);
    let size = header.sector_size();
    let large_files = et.options.large_file_support.truthy();
    let mut file = Sectors { raf, size, start: size.max(HEADER_SIZE), fat: PStr::EMPTY, large_files };
    file.fat = match header.load_fat(et, &file) {
        Ok(fat) => fat,
        Err(msg) => {
            et.error(msg);
            return 1;
        }
    };
    // load the mini-FAT and the directory
    let (mini_fat, data) = (file.load_chain(header.mini_start), file.load_chain(header.dir_start));
    let (Some(mini_fat), Some(data)) = (mini_fat, data) else {
        et.error("Error reading mini-FAT or directory stream");
        return 1;
    };
    for (name, data) in [("FAT", &file.fat), ("Mini-FAT", &mini_fat), ("Directory", &data)] {
        et.vprint(0, format!("  {name} [{} bytes]:\n", data.len()));
        et.verbose_dump(data, DumpOpts::default());
    }

    // process the directory
    let indent = et.indent.clone();
    if et.verbose() != 0 {
        et.indent += "| ";
        et.verbose_dir("FPX", None, Some(data.len() as i64));
    }
    let mut directory = Directory {
        table: table("FlashPix::Main"),
        file,
        mini: None,
        mini_size: header.mini_size(),
        mini_fat,
        mini_cutoff: header.mini_cutoff,
        next_object: et.options.extract_embedded.truthy().then_some(0),
        tree: FxHashMap::default(),
        sources: FxHashMap::default(),
    };
    for (i, entry) in data.as_chunks::<{ Entry::SIZE }>().0.iter().enumerate() {
        if directory.process(et, &Entry::new(i, &entry.into())).is_break() {
            break;
        }
    }
    // set document numbers for tags extracted from embedded documents
    if !et.doc_num.truthy() {
        set_doc_groups(et, &mut directory.tree, &directory.sources);
    }
    et.indent = indent;
    // try to better identify the file type
    if et.str("FileType") == "FPX" {
        let program = [et.get("CompObjUserType"), et.get("Software")].into_iter().find(Sv::truthy);
        if let Some(t) = program.and_then(|p| file_type(&p.to_pstr())) {
            et.override_file_type(t, None, None);
        }
    }
    // process Word document table
    word::process_document_table(et);

    if !et.state::<State>().images.is_empty() {
        et.warn("Image positions exist without corresponding images");
    }
    1
}

/// Type of a file by the name of the program that wrote it.
fn file_type(program: &PStr) -> Option<&'static str> {
    let has = |name: &[u8]| program.windows(name.len()).any(|w| w == name);
    if has(b"Excel") {
        Some("XLS")
    } else if has(b"PowerPoint") {
        Some("PPT")
    } else if has(b"Word") {
        Some("DOC")
    } else {
        program.starts_with(b"3ds Max").then_some("MAX")
    }
}

// ---- document numbers ------------------------------------------------------------------------

/// An entry in the hierarchy of the directory.
#[derive(Default)]
struct Node {
    /// Left and right sibling, first child
    links: [Option<i64>; 3],
    /// `DocNum`: the document it belongs to. `None` if it isn't in the hierarchy
    doc: Option<Doc>,
}

/// Index of a document in [`Documents`], or `None` for the main document.
type Doc = Option<usize>;

/// Document numbers: a list of numbers for each document. Only the last one is stored, together
/// with the document that has the others, since a damaged directory may have many levels.
#[derive(Default)]
struct Documents(Vec<Document>);

struct Document {
    parent: Doc,
    number: i64,
    /// How many numbers there are before this one
    level: usize,
}

impl Documents {
    fn add(&mut self, parent: Doc, number: i64) -> Doc {
        self.0.push(Document { parent, number, level: self.level(parent) });
        Some(self.0.len() - 1)
    }

    /// The document that has all but the last number.
    fn parent(&self, doc: Doc) -> Doc {
        self.0.get(doc?)?.parent
    }

    /// How many numbers a document has.
    fn level(&self, doc: Doc) -> usize {
        doc.and_then(|i| self.0.get(i)).map_or(0, |d| d.level + 1)
    }

    /// All numbers of a document, for the group name.
    fn name(&self, doc: Doc) -> String {
        let all = std::iter::successors(doc, |&i| self.parent(Some(i)));
        let mut numbers: Vec<String> = all.filter_map(|i| Some(self.0.get(i)?.number.to_string())).collect();
        numbers.reverse();
        numbers.join("-")
    }
}

/// Position in the hierarchy while document numbers are set.
#[derive(Clone, Copy)]
struct Level {
    index: i64,
    doc: Doc,
    /// The list of document numbers used at each level
    used: Option<usize>,
    /// Set for metadata levels
    meta: bool,
    /// How many calls of the original function are active
    depth: usize,
}

/// Set document number for objects, beginning at the root.
///
/// (This isn't recursive since a damaged directory may have more levels than fit on the stack.)
///
/// @perl Image::ExifTool::FlashPix::SetDocNum
fn set_doc_numbers(tree: &mut FxHashMap<i64, Node>) -> Documents {
    enum Step {
        Object(Level),
        Child(Level),
    }
    let mut docs = Documents::default();
    let mut used: Vec<Vec<i64>> = Vec::new();
    let mut steps = vec![Step::Object(Level { index: 0, doc: None, used: None, meta: false, depth: 1 })];
    while let Some(step) = steps.pop() {
        match step {
            Step::Object(level) => {
                if level.depth == 100 && warnings_enabled() {
                    perl::warn("Deep recursion on subroutine \"Image::ExifTool::FlashPix::SetDocNum\"\n");
                }
                let depth = level.depth + 1;
                let Some(node) = tree.get_mut(&level.index).filter(|n| n.doc.is_none()) else { continue };
                node.doc = Some(level.doc);
                let [left, right, child] = node.links;
                // the last step is done first: left, then right, then the child
                let siblings = [right, left].map(|n| n.filter(|&n| n != 0));
                steps.extend(child.map(|index| Step::Child(Level { index, depth, ..level })));
                steps.extend(siblings.into_iter().flatten().map(|index| Step::Object(Level { index, depth, ..level })));
            }
            Step::Child(Level { index, mut doc, used: list, meta, depth }) => {
                let list = list.unwrap_or_else(|| {
                    used.push(Vec::new());
                    used.len() - 1
                });
                // we must dive down 2 levels for each sub-document, so use the
                // meta flag to add a sub-document level only for every 2nd generation
                let parent = if meta { doc } else { docs.parent(doc) };
                let level = docs.level(parent);
                let numbers = &mut used[list];
                if numbers.len() <= level {
                    numbers.resize(level + 1, 0);
                }
                if meta {
                    doc = docs.add(parent, numbers[level]);
                } else if doc.is_some() {
                    numbers[level] += 1;
                    doc = docs.add(parent, numbers[level]);
                }
                steps.push(Step::Object(Level { index, doc, used: Some(list), meta: !meta, depth }));
            }
        }
    }
    docs
}

/// Set family 3 group name for all tags in embedded documents.
fn set_doc_groups(et: &mut ExifTool, tree: &mut FxHashMap<i64, Node>, sources: &FxHashMap<i64, i64>) {
    let docs = set_doc_numbers(tree);
    let mut priority = Vec::new();
    for (key, num) in &et.file_order {
        // (the numbers of tags which were inserted later aren't integers)
        let source = sources.get(&(*num as i64)).filter(|_| num.fract() == 0.0);
        let doc = source.filter(|&&i| i != 0).and_then(|i| tree.get(i)?.doc.flatten());
        if doc.is_none() {
            continue;
        }
        et.tag_extra.entry(key.clone()).or_default().g3 = Some(docs.name(doc).into());
        if !key.contains(&b' ') {
            priority.push(key.clone()); // save keys for priority sub-doc tags
        }
    }
    // swap priority sub-document tags with main document tags if they exist
    for key in priority {
        let copies = (1..).map(|n| PStr::from([&key[..], format!(" ({n})").as_bytes()].concat()));
        // not Main if family 3 group is set
        let is_main = |k: &PStr| !et.tag_extra.get(k).and_then(|e| e.g3.as_ref()).is_some_and(PStr::truthy);
        let exists = |k: &PStr| et.value.get(k).is_some_and(Sv::is_defined);
        let Some(copy) = copies.take_while(exists).find(is_main) else { continue };
        swap(&mut et.priority, &key, &copy);
        swap(&mut et.value, &key, &copy);
        swap(&mut et.file_order, &key, &copy);
        swap(&mut et.tag_info, &key, &copy);
        swap(&mut et.tag_extra, &key, &copy);
    }
}

/// Exchange the values of two keys.
fn swap<V>(map: &mut FxHashMap<PStr, V>, a: &PStr, b: &PStr) {
    let (old_a, old_b) = (map.remove(a), map.remove(b));
    map.extend(old_a.map(|v| (b.clone(), v)));
    map.extend(old_b.map(|v| (a.clone(), v)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_numbers() {
        // left and right sibling, and child of each entry, and its document number (from Perl)
        let entries: &[(i64, [i64; 3], &str)] = &[
            (0, [-1, -1, 3], ""),
            (1, [-1, -1, -1], ""),
            (2, [1, -1, -1], ""),
            (3, [2, 8, -1], ""),
            (4, [-1, -1, 6], ""),
            (5, [-1, -1, -1], "0"),
            (6, [5, 7, 9], "0"),
            (7, [-1, -1, 10], "0"),
            (8, [4, 11, 12], ""),
            (9, [-1, -1, 13], "2"),
            (10, [-1, 14, -1], "1"),
            (11, [-1, 0, 15], ""),
            (12, [16, 17, -1], "3"),
            (13, [-1, -1, 18], "2-0"),
            (14, [-1, -1, 99], "1"),
            (15, [6, 19, 20], "2"),
            (16, [-1, -1, 21], "3"),
            (17, [-1, -1, 22], "3"),
            (18, [-1, -1, -1], "2-1"),
            (19, [-1, -1, -1], "2"),
            (20, [-1, -1, -1], "3"),
            (21, [-1, 23, -1], "4"),
            (22, [-1, -1, -1], "5"),
            (23, [-1, -1, 24], "4"),
            (24, [-1, -1, 25], "4-1"),
            (25, [-1, -1, 26], "4-2"),
            (26, [-1, -1, -1], "4-2-0"),
        ];
        let link = |n: i64| Some(n).filter(|&n| n >= 0);
        let node = |links: [i64; 3]| Node { links: links.map(link), doc: None };
        let mut tree: FxHashMap<i64, Node> = entries.iter().map(|e| (e.0, node(e.1))).collect();
        let docs = set_doc_numbers(&mut tree);
        for (index, _, expected) in entries {
            let doc = tree[index].doc.map(|d| docs.name(d));
            assert_eq!(doc.as_deref(), Some(*expected), "{index}");
        }
        // many levels
        let mut tree: FxHashMap<i64, Node> = (0..100_000).map(|i| (i, node([-1, -1, i + 1]))).collect();
        let docs = set_doc_numbers(&mut tree);
        assert_eq!(tree[&5].doc.map(|d| docs.name(d)), Some("1-1".into()));
        assert_eq!(tree[&99_999].doc.map(|d| docs.level(d)), Some(49_999));
    }

    #[test]
    fn stream_paths() {
        assert_eq!(stream_path(&"xx/\0a\0\0\0b".into(), 2), Some("/\0a\0".into()));
        assert_eq!(stream_path(&"/\0a\0\0b\0\0\0".into(), 0), Some("/\0a\0\0b".into()));
        assert_eq!(stream_path(&"a\0\0\0".into(), 0), None);
        assert_eq!(stream_path(&"/\0a\0\0".into(), 0), None);
        assert_eq!(stream_path(&"/".into(), 4), None);
    }

    #[test]
    fn image_numbers() {
        for (name, num) in [("IeImg_0000", Some(0)), ("IeImg_0120", Some(120)), ("IeImg_", None), ("IeImg_1a", None)] {
            assert_eq!(image_number(name.as_bytes()), num);
        }
    }
}
