// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `JXL.pm`: JPEG XL images.
//!
//! A JPEG XL file is either a codestream, or a list of boxes like in JPEG 2000 files (see
//! [`super::jpeg2000`]) with the codestream in one of them.
//!
//! If the image was made from a JPEG file, there may be a 'jbrd' box with everything that is
//! needed to restore this file. It has a stream of bits that describes the segments of the
//! JPEG file, followed by the contents of some of them, compressed with Brotli. The main EXIF
//! and XMP are in separate boxes as usual, but without what doesn't fit into one segment. So
//! this metadata is read and written by building a JPEG file with it, and only processed when
//! all boxes in front of the image are known.

use super::jpeg2000::{box_header, process_jp2};
use crate::engine::binary::{be32, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::jpeg::{jpeg_marker, COM, EOI, EXIF_HEADER, EXTENDED_XMP_HEADER, SOS, XMP_HEADER};
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::brotli::{bro, unbro, MAX_LEN};
use crate::perl::{self, num, PStr, Sv};
use std::fmt;
use std::ops::Range;

crate::subs! { "Image::ExifTool::JXL" =>
    Process ProcessJXL = process_jxl;
    Process ProcessJXLCodestream = process_codestream;
    Process Process_jbrd = process_jbrd;
}

// ---- bit streams -----------------------------------------------------------------------------

/// Four choices for the number of bits of a value, and what is added to it.
type Select = [(u32, i64); 4];

/// Reads bits, least significant bit first. After the end of the data all bits are 0.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    /// Set if there weren't enough bits
    error: bool,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> BitReader<'a> {
        BitReader { data, pos, error: false }
    }

    /// Get up to 32 bits from the current position.
    ///
    /// @perl Image::ExifTool::JXL::GetBits
    fn get(&mut self, num: u32) -> i64 {
        if num == 0 {
            return 0;
        }
        let first = self.pos / 8;
        let shift = self.pos % 8;
        self.pos += num as usize;
        let last = (self.pos - 1) / 8;
        let Some(bytes) = self.data.get(first..=last) else {
            self.error = true;
            return 0;
        };
        let word = bytes.iter().rev().fold(0u64, |v, &b| v << 8 | u64::from(b));
        (word >> shift & ((1 << num) - 1)) as i64
    }

    fn flag(&mut self) -> bool {
        self.get(1) != 0
    }

    /// Skip bits.
    ///
    /// @perl Image::ExifTool::JXL::SkipBits
    fn skip(&mut self, num: usize) {
        self.pos += num;
    }

    /// Read bits with a 4-choice bit selector.
    ///
    /// @perl Image::ExifTool::JXL::GetSel4
    fn get_select(&mut self, select: &Select) -> i64 {
        let (num, add) = select[self.get(2) as usize & 3];
        self.get(num) + add
    }

    /// Number of bytes up to the current position.
    fn byte_pos(&self) -> usize {
        self.pos.div_ceil(8)
    }
}

/// Writes bits, least significant bit first.
#[derive(Default)]
struct BitWriter {
    data: Vec<u8>,
    pos: usize,
    error: bool,
}

impl BitWriter {
    /// Add bits at the end. Values that need more bits are an error.
    ///
    /// @perl Image::ExifTool::JXL::SetBits
    fn put(&mut self, num: u32, val: i64) {
        if !(0..1 << num).contains(&val) {
            self.error = true;
            return;
        }
        for i in 0..num {
            if self.pos.is_multiple_of(8) {
                self.data.push(0);
            }
            if let Some(byte) = self.data.last_mut() {
                *byte |= ((val >> i & 1) as u8) << (self.pos % 8);
            }
            self.pos += 1;
        }
    }

    /// Add bits with a 4-choice bit selector.
    ///
    /// @perl Image::ExifTool::JXL::SetSel4
    fn put_select(&mut self, select: &Select, val: i64) {
        match select.iter().position(|&(num, add)| (add..add + (1 << num)).contains(&val)) {
            Some(i) => {
                let (num, add) = select[i];
                self.put(2, i as i64);
                self.put(num, val - add);
            }
            None => self.error = true,
        }
    }

    /// Copy bits from another stream.
    ///
    /// @perl Image::ExifTool::JXL::CopyBits
    fn copy(&mut self, src: &[u8], range: Range<usize>) {
        let mut reader = BitReader::new(src, range.start);
        while reader.pos < range.end {
            let n = (range.end - reader.pos).min(32) as u32; // copy max 32 bits at once
            let val = reader.get(n);
            self.put(n, val);
        }
        self.error |= reader.error; // propagate errors
    }

    /// Add everything from another stream.
    fn append(&mut self, src: &BitWriter) {
        self.copy(&src.data, 0..src.pos);
        self.error |= src.error;
    }
}

// ---- Brotli ----------------------------------------------------------------------------------

/// What some Brotli data belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Content {
    /// Data of the 'jbrd' box, with its uncompressed length
    Jbrd(usize),
    Meta,
}

/// Brotli compress data. The result isn't compressed if there is an error in case of the 'jbrd'
/// box, or `None` in other cases.
///
/// @perl Image::ExifTool::JXL::BrotliCompress
fn brotli_compress(et: &mut ExifTool, data: &[u8], what: Content) -> Option<Vec<u8>> {
    // handle simple case of compressing zero-length data
    if data.is_empty() {
        return Some(b"\x3b".to_vec()); // terminator with is_last and is_last_empty bits set
    }
    if let Some(d) = bro(data) {
        return Some(d);
    }
    et.warn("Compress error. Try updating to IO::Compress::Brotli 0.004 or later");
    if what == Content::Meta {
        return None; // (other types will revert back to 'Exif' or 'xml ' box)
    }
    if data.len() > 0x100_0000 {
        et.error("Exceeded jbrd size limit");
        return None;
    }
    Some(brotli_store(data))
}

/// Build Brotli stream with uncompressed data.
fn brotli_store(data: &[u8]) -> Vec<u8> {
    let mut bits = BitWriter::default();
    bits.put(4, 0x0b); // wbits
    bits.put(1, 0); // is_last
    bits.put_select(&[(16, 0), (20, 0), (24, 0), (32, 0)], data.len() as i64 - 1);
    bits.put(1, 1); // is_uncompressed
    [&bits.data[..], data, b"\x03"].concat() // 0x03 is the end marker
}

/// Uncompress Brotli data. `None` if it is damaged.
///
/// @perl Image::ExifTool::JXL::BrotliUncompress
fn brotli_uncompress(et: &mut ExifTool, data: &PStr, what: Content) -> Option<PStr> {
    // handle trivial case of compressed zero-length data
    if matches!(data[..], [b] if b & 0x30 == 0x30) {
        return Some(PStr::EMPTY);
    }
    let limit = match what {
        Content::Jbrd(len) if len != 0 => len,
        _ => MAX_LEN,
    };
    if let Some(d) = unbro(data, limit) {
        return Some(d.into());
    }
    // check for uncompressed data and return it if possible
    if let Some(d) = brotli_stored(data) {
        return Some(d);
    }
    let msg = "Uncompress error. Try updating to IO::Uncompress::Brotli 0.004 or later";
    if et.flag("IsWriting") {
        et.error(msg);
    } else {
        et.warn(msg);
    }
    None
}

/// Contents of a Brotli stream which has nothing but one uncompressed block.
fn brotli_stored(data: &PStr) -> Option<PStr> {
    let mut bits = BitReader::new(data, 4); // (4 to skip WBITS)
    if bits.flag() {
        return None; // is_last?
    }
    let len = bits.get_select(&[(16, 0), (20, 0), (24, 0), (0, -1)]) + 1;
    if len <= 0 || !bits.flag() {
        return None; // is_uncompressed
    }
    let pos = bits.byte_pos() as i64;
    (pos + len + 1 == data.len() as i64).then(|| data.substr(pos, len))
}

// ---- JPEG reconstruction data ----------------------------------------------------------------

/// Information from the 'jbrd' box and the metadata boxes (`$$et{jbrdInfo}`), collected
/// until it is processed by [`finish_jbrd`].
#[derive(Default)]
struct Jbrd {
    /// `GreyFlag`
    is_grey: bool,
    /// `DataPt`: original jbrd box data.
    data: PStr,
    /// `Markers`: list of JPEG markers.
    markers: Vec<u8>,
    /// `BitPos`: bit positions of the unchanged parts in the bitstream, which are before and
    /// after the length of the trailer.
    unchanged: [Range<usize>; 2],
    /// `Intermarkers`, `Trailer`: data from uncompressed jbrd payload.
    intermarkers: PStr,
    trailer: PStr,
    /// `Segment`: list of APP/COM segments.
    segments: Vec<Segment>,
    /// `BoxMeta`: contents of the 'Exif' and 'xml ' boxes.
    exif: Option<MetaBox>,
    xmp: Option<MetaBox>,
}

/// APP or COM segment of the JPEG file.
struct Segment {
    kind: SegmentKind,
    /// Position and length of the contents in the payload of the 'jbrd' box
    pos: usize,
    len: usize,
    /// The complete segment, if its contents are in the payload. `None` if they aren't, or if the
    /// payload has a wrong size
    data: Option<PStr>,
}

impl Segment {
    /// The complete segment, for this operation of the original.
    fn data(&self, op: &str) -> PStr {
        self.data.clone().unwrap_or_else(|| {
            num::warn_undef(op);
            PStr::EMPTY
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SegmentKind {
    /// 0 for unknown APP segments, 1 for ICC profile, 2 for main EXIF, 3 for main XMP
    App(i64),
    Comment,
    /// Added to the JPEG file, or deleted
    Done,
}

/// Box with the main EXIF or XMP.
#[derive(Default)]
struct MetaBox {
    /// Type of the box: "Exif", "xml ", or "brob" if it is compressed
    id: PStr,
    /// Contents. `None` if they aren't needed any more, or can't be read
    data: Option<PStr>,
}

/// The two types of metadata boxes.
#[derive(Clone, Copy, PartialEq)]
enum Meta {
    Exif,
    Xmp,
}

impl Meta {
    const ALL: [Meta; 2] = [Meta::Exif, Meta::Xmp];

    /// Type of the box.
    fn id(self) -> &'static str {
        match self {
            Meta::Exif => "Exif",
            Meta::Xmp => "xml ",
        }
    }

    /// Tag name for the metadata (`%tagName`).
    fn tag_name(self) -> &'static str {
        match self {
            Meta::Exif => "EXIF",
            Meta::Xmp => "XMP",
        }
    }

    /// Header of additional segments in the JPEG file.
    fn extended_header(self) -> &'static [u8] {
        match self {
            Meta::Exif => EXIF_HEADER,
            Meta::Xmp => EXTENDED_XMP_HEADER,
        }
    }
}

impl fmt::Display for Meta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag_name())
    }
}

impl Jbrd {
    fn meta(&mut self, kind: Meta) -> &mut Option<MetaBox> {
        match kind {
            Meta::Exif => &mut self.exif,
            Meta::Xmp => &mut self.xmp,
        }
    }
}

#[derive(Default)]
struct State {
    /// `jbrdInfo`: exists if there is a 'jbrd' box in front of the image that wasn't
    /// processed yet.
    jbrd: Option<Jbrd>,
}

/// Is there JPEG reconstruction data that must be processed before the image?
pub(super) fn has_jbrd(et: &mut ExifTool) -> bool {
    et.state::<State>().jbrd.is_some()
}

/// `delete $$et{jbrdInfo}`
pub(super) fn forget_jbrd(et: &mut ExifTool) {
    et.state::<State>().jbrd = None;
}

/// Keep the contents of an 'Exif' or 'xml ' box for [`finish_jbrd`]. `box_id` is "brob" if they
/// are compressed.
pub(super) fn defer_box(et: &mut ExifTool, id: &PStr, box_id: &PStr, data: &PStr) {
    if let Some(jbrd) = &mut et.state::<State>().jbrd {
        let kind = if id == "Exif" { Meta::Exif } else { Meta::Xmp };
        *jbrd.meta(kind) = Some(MetaBox { id: box_id.clone(), data: Some(data.clone()) });
    }
}

/// Write 'Exif' and 'xml ' metadata boxes, or compressed 'brob' if specified. Returns false if
/// there was a write error.
///
/// @perl Image::ExifTool::JXL::WriteMetaBoxes
fn write_meta_boxes(et: &mut ExifTool, out: &OutFile, jbrd: &mut Jbrd) -> bool {
    for kind in Meta::ALL {
        let Some(meta) = jbrd.meta(kind).take() else { continue };
        let Some(mut data) = meta.data else { continue };
        if kind == Meta::Exif {
            data = [&[0; 4], &data[..]].concat().into(); // add header if necessary
        }
        let compress = match &et.options.compress {
            // default is to keep it compressed if it was in a brob box
            Sv::Undef => meta.id == "brob",
            c => c.truthy(),
        };
        let compressed = if compress { brotli_compress(et, &data, Content::Meta) } else { None };
        let id = kind.id();
        if let Some(d) = compressed {
            if !out.write(box_header(d.len() + 4, b"brob")) || !out.write(id) || !out.write(d) {
                return false;
            }
            et.vprint(0, format!("  Writing Brotli-compressed {kind}\n"));
        } else {
            if !out.write(box_header(data.len(), id.as_bytes())) || !out.write(data) {
                return false;
            }
            et.vprint(0, format!("  Writing {kind}\n"));
        }
    }
    true
}

/// Number of bits for the type of an APP segment.
const APP_TYPE: Select = [(0, 0), (0, 1), (1, 2), (2, 4)];
/// Number of bits for the length of the trailer.
const TAIL_LEN: Select = [(0, 0), (8, 1), (16, 257), (22, 65793)];

/// The parts of a new 'jbrd' box that depend on the segments of the JPEG file.
#[derive(Default)]
struct Layout {
    /// All markers
    markers: BitWriter,
    /// Types and lengths of the APP segments
    apps: BitWriter,
    /// Lengths of the comments
    comments: BitWriter,
    payload: Vec<u8>,
    comment_data: Vec<u8>,
}

impl Layout {
    /// Iterate through the segments of the edited JPEG, and generate a new payload. The main
    /// EXIF and XMP are stored for the metadata boxes. Returns the position of the trailer, or
    /// `None` if the file isn't valid.
    fn add_segments(&mut self, jpeg: &PStr, jbrd: &mut Jbrd) -> Option<usize> {
        let mut pos = 2; // (skip JPEG SOI)
        while pos + 1 < jpeg.len() {
            let marker = match jpeg[pos..] {
                [0xff, m, ..] => m,
                _ => return None,
            };
            pos += 2;
            if marker == EOI {
                break;
            }
            if marker == SOS {
                pos += 15; // (ignore SOS)
                continue;
            }
            // (only markers 0xfe and 0xe0-0xef remain)
            self.markers.put(6, i64::from(marker) - 0xc0);
            let len = usize::from(u16::from_be_bytes(*jpeg.get(pos..)?.first_chunk()?));
            let segment = jpeg.get(pos..pos + len)?;
            let has_exif = jbrd.exif.as_ref().is_some_and(|m| m.data.is_some());
            let contents = segment.get(2..).unwrap_or_default();
            if marker == COM {
                self.comment_data.extend_from_slice(&jpeg[pos - 1..pos + len]);
                self.comments.put(16, len as i64); // (length - 1)
            } else if let Some(exif) = contents.strip_prefix(EXIF_HEADER).filter(|_| !has_exif) {
                // main EXIF (first one is main)
                jbrd.exif.get_or_insert_default().data = Some(exif.into());
                self.apps.put_select(&APP_TYPE, 2);
                // (interesting: length is calculated as if it is stored as an
                // unknown APP segment, even though it isn't.  Same for XMP)
                self.apps.put(16, len as i64);
            } else if let Some(xmp) = contents.strip_prefix(XMP_HEADER) {
                // main XMP
                jbrd.xmp.get_or_insert_default().data = Some(xmp.into());
                self.apps.put_select(&APP_TYPE, 3);
                self.apps.put(16, len as i64);
            } else {
                // extended EXIF/XMP and other unknown APP segments
                self.payload.extend_from_slice(&jpeg[pos - 1..pos + len]);
                self.apps.put_select(&APP_TYPE, 0);
                self.apps.put(16, len as i64); // (length - 1)
            }
            pos += len;
            if pos + 2 > jpeg.len() {
                return None;
            }
        }
        Some(pos)
    }
}

/// Write new jbrd box and associated metadata boxes. Returns true on success.
///
/// @perl Image::ExifTool::JXL::Write_jbrd
fn write_jbrd(et: &mut ExifTool, out: &OutFile, jpeg: &PStr, jbrd: &mut Jbrd) -> bool {
    let mut new = Layout::default();
    new.markers.put(1, i64::from(jbrd.is_grey));
    let Some(pos) = new.add_segments(jpeg, jbrd) else { return false };
    // add back ICC segments (order doesn't matter -- easiest to just put them last)
    for seg in jbrd.segments.iter().filter(|s| s.kind == SegmentKind::App(1)) {
        new.markers.put(6, 0xee - 0xc0); // ICC segment
        new.apps.put_select(&APP_TYPE, 1);
        new.apps.put(16, seg.len as i64 - 1);
    }
    // write remaining JPEG markers to list
    for &marker in jbrd.markers.iter().filter(|&&m| m != 0xd8 && m != COM && m & 0xf0 != 0xe0) {
        new.markers.put(6, i64::from(marker) - 0xc0);
    }
    // add comments after APP segments in payload, then intermarker and trailer data
    let trailer = jpeg.slice(pos..);
    let payload = [&new.payload[..], &new.comment_data, &jbrd.intermarkers, &trailer].concat();
    // Brotli-compress the completed payload
    let Some(payload) = brotli_compress(et, &payload, Content::Jbrd(0)) else { return false };

    // Combine all edited fields of the bitstream with the sections of the old
    // bitstream that didn't change, then add the Brotli payload and write to file
    let mut bits = new.markers;
    bits.append(&new.apps); // add AppMarker table
    bits.append(&new.comments); // comment lengths
    let [first, second] = &jbrd.unchanged;
    bits.copy(&jbrd.data, first.clone()); // copy unchanged bits up to tail length
    bits.put_select(&TAIL_LEN, trailer.len() as i64); // set tail length
    bits.copy(&jbrd.data, second.clone()); // copy remaining bits
    if bits.error {
        return false;
    }
    let len = bits.data.len() + payload.len();
    if !out.write(box_header(len, b"jbrd")) || !out.write(bits.data) || !out.write(payload) {
        return false;
    }
    et.vprint(0, format!("{}Rewriting JPEGReconstructionData\n", et.indent));

    // Finally, write the main EXIF and XMP, compressing if required
    write_meta_boxes(et, out, jbrd);
    true
}

/// Finish processing jbrd-related metadata by rebuilding the JPEG then processing it.
///
/// @perl Image::ExifTool::JXL::Finish_jbrd
pub(super) fn finish_jbrd(et: &mut ExifTool, dir: &mut DirInfo) {
    let Some(mut jbrd) = et.state::<State>().jbrd.take() else { return };
    let writing = et.flag("IsWriting");
    let deleting = writing && is_deleting_jbrd(et);
    let changed = et.w.changed;
    // list of boxes to write if nothing changes
    let mut boxes = vec![(PStr::from("jbrd"), jbrd.data.clone())];
    let mut jpeg = b"\xff\xd8".to_vec();
    for kind in Meta::ALL {
        if !add_metadata(et, &mut jbrd, kind, deleting, &mut jpeg, &mut boxes) {
            break;
        }
    }
    if let (true, Some(out)) = (deleting, &dir.out_file) {
        write_without_jbrd(et, out, &mut jbrd);
        return;
    }
    add_other_segments(et, &mut jbrd, &mut jpeg);
    let jpeg = PStr::from(jpeg);
    if let Some(out) = &dir.out_file {
        write_jpeg(et, out, jpeg, &mut jbrd, boxes, changed);
    } else if jpeg.len() > 21 {
        // the JPEG contains some metadata
        et.vprint(0, "---- Reconstructed JPEG ----\n");
        as_jpeg(et, |et| {
            let mut dir = DirInfo { data_pt: Some(jpeg), dir_name: Some("jbrd".into()), ..DirInfo::default() };
            et.process_jpeg(&mut dir, None)
        });
        et.vprint(0, "----------------------------\n");
    } else {
        et.vprint(0, "  | |  (no metadata for reconstructed JPEG)\n");
    }
}

/// The Extra tag that reports 'jbrd' existence also allows its deletion.
fn is_deleting_jbrd(et: &mut ExifTool) -> bool {
    let tag = table("Extra").info("JPEGReconstructionData");
    tag.is_some_and(|t| et.get_new_value_hash(&t, None).is_some())
}

/// Is one of these groups deleted?
fn is_deleting(et: &ExifTool, groups: &[&str]) -> bool {
    groups.iter().any(|g| et.w.del_group.contains_key(g.as_bytes()))
}

/// Add the metadata from the 'Exif' or 'xml ' box to the JPEG file, with the extended segments
/// from the 'jbrd' box. If this box is deleted, the metadata is put together in `jbrd` instead.
/// Returns false if nothing more can be added.
fn add_metadata(
    et: &mut ExifTool,
    jbrd: &mut Jbrd,
    kind: Meta,
    deleting: bool,
    jpeg: &mut Vec<u8>,
    boxes: &mut Vec<(PStr, PStr)>,
) -> bool {
    let Some(meta) = jbrd.meta(kind).take() else { return true };
    let mut all = None;
    if is_deleting(et, &["*", kind.tag_name()]) {
        et.vprint(0, format!("  Deleting {kind}\n"));
        et.w.changed += 1;
    } else {
        let id = meta.id;
        *jbrd.meta(kind) = Some(MetaBox { id: id.clone(), data: None });
        let data = meta.data.unwrap_or_default();
        boxes.push((id.clone(), data.clone()));
        match main_metadata(et, kind, &id, data, deleting, jpeg) {
            Added::Ok(data) => all = data.map(|d| d.to_vec()),
            Added::Skip => return true,
            Added::Stop => return false,
        }
    }
    // add (or delete) corresponding extended segments
    if !is_deleting(et, &["*"]) {
        for seg in jbrd.segments.iter_mut().filter(|s| s.kind == SegmentKind::App(0)) {
            let header = kind.extended_header();
            let data = seg.data("pattern match (m//)");
            if !data.starts_with(b"\xff\xe1") || !data.slice(4..).starts_with(header) {
                continue;
            }
            if is_deleting(et, &[kind.tag_name()]) {
                et.vprint(0, format!("  Deleting extended {kind}\n"));
                et.w.changed += 1;
            } else if let Some(all) = &mut all {
                // deleting jbrd box, so assemble EXIF/XMP for separate processing
                // (blindly assemble extended XMP boxes. will work  most of the time)
                all.extend_from_slice(&data.slice(if kind == Meta::Exif { 10 } else { 79 }..));
            } else {
                jpeg.extend_from_slice(&data);
            }
            seg.kind = SegmentKind::Done; // (don't write later)
        }
    }
    if let (Some(meta), Some(all)) = (jbrd.meta(kind), all) {
        meta.data = Some(all.into());
    }
    true
}

/// Result of [`main_metadata`].
enum Added {
    /// Success. If the 'jbrd' box is deleted, this is the metadata.
    Ok(Option<PStr>),
    /// Leave out this metadata
    Skip,
    /// Leave out all other metadata, too
    Stop,
}

/// Add the contents of an 'Exif' or 'xml ' box to the JPEG file.
fn main_metadata(et: &mut ExifTool, kind: Meta, id: &PStr, mut data: PStr, deleting: bool, jpeg: &mut Vec<u8>) -> Added {
    if id == "brob" {
        data = match brotli_uncompress(et, &data.slice(4..), Content::Meta) {
            Some(d) => d,
            None => return Added::Stop,
        };
        if et.verbose() > 2 && !et.flag("IsWriting") {
            let text = format!("{} Uncompressed Brotli '{}' box ({} bytes):\n", et.indent, kind.id(), data.len());
            et.vprint(0, text);
            et.verbose_dump(&data, DumpOpts::default());
        }
    }
    if data.len() > 65533 && !deleting {
        let msg = format!("Box '{}' too large for recoverable JPG", kind.id());
        if et.flag("IsWriting") {
            et.error(msg);
        } else {
            et.warn(msg);
        }
        return Added::Stop;
    }
    if kind == Meta::Exif {
        if data.len() < 4 {
            et.warn("Short Exif data");
            return Added::Skip;
        }
        let start = be32(&data, 0) + 4;
        if start > data.len() as i64 {
            et.warn("Bad Exif header");
            return Added::Skip;
        }
        data = data.substr(start, data.len() as i64 - start);
        if deleting {
            return Added::Ok(Some(data)); // deleting jbrd box, so assemble full EXIF
        }
    } else if deleting {
        et.set_new_value("ForceWrite", "XMP", &Default::default()); // (to reassemble into a single packet)
        return Added::Ok(Some(data));
    }
    let header = if kind == Meta::Exif { EXIF_HEADER } else { XMP_HEADER };
    let Ok(len) = u16::try_from(2 + header.len() + data.len()) else {
        et.warn(if kind == Meta::Exif { "Exif too large" } else { "XMP too large" });
        return Added::Stop;
    };
    for part in [b"\xff\xe1", &len.to_be_bytes()[..], header, &data] {
        jpeg.extend_from_slice(part);
    }
    Added::Ok(None)
}

/// Write the metadata boxes if the 'jbrd' box is deleted. We didn't reconstruct the JPEG in this
/// case. Instead we accumulated the EXIF/XMP together with their extended segments.
fn write_without_jbrd(et: &mut ExifTool, out: &OutFile, jbrd: &mut Jbrd) {
    et.vprint(0, "  Deleting JPEGReconstructionData");
    // we are deleting the 'jbrd' box -- process EXIF/XMP and write without segmenting
    for kind in Meta::ALL {
        let Some(data) = jbrd.meta(kind).as_ref().and_then(|m| m.data.clone()) else { continue };
        let mut dir =
            DirInfo { dir_name: Some(kind.tag_name().into()), data_pt: Some(data.clone()), ..DirInfo::default() };
        let new = match kind {
            Meta::Exif => {
                let code = find_code("Image::ExifTool::WriteTIFF");
                et.write_directory_with(&mut dir, table("Exif::Main"), Some(&code))
            }
            Meta::Xmp => et.write_directory(&mut dir, table("XMP::Main")),
        };
        let data = new.unwrap_or(data);
        match jbrd.meta(kind) {
            Some(meta) if !data.is_empty() => meta.data = Some(data),
            meta => *meta = None,
        }
    }
    write_meta_boxes(et, out, jbrd);
    et.w.changed += 1;
}

/// Add comments, the remaining APP segments and the trailer to the JPEG file, or delete them.
fn add_other_segments(et: &mut ExifTool, jbrd: &mut Jbrd, jpeg: &mut Vec<u8>) {
    let mut deleted = Vec::new();
    for (kind, name, groups) in
        [(SegmentKind::Comment, "COM", &["File", "*"][..]), (SegmentKind::App(0), "APP", &["*"][..])]
    {
        let segments = jbrd.segments.iter().filter(|s| s.kind == kind);
        if !is_deleting(et, groups) {
            segments.for_each(|s| jpeg.extend_from_slice(&s.data("concatenation (.) or string")));
        } else if segments.count() != 0 {
            deleted.push(name);
        }
    }
    if !deleted.is_empty() {
        et.vprint(0, format!("  Deleting {} segments\n", deleted.join(" and ")));
        et.w.changed += 1;
    }
    // finish the JPG file (dummy SOS is necessary to trigger scan for trailers)
    jpeg.extend_from_slice(b"\xff\xda\x00\x0c\x03\x01\x00\x02\x11\x03\x11\x00\x3f\x00\xb3\x00\x1f\xff\xd9");
    let trailer = std::mem::take(&mut jbrd.trailer);
    if !trailer.is_empty() {
        // add trailer
        if is_deleting(et, &["Trailer", "*"]) {
            et.vprint(0, "  Deleting Trailer\n");
            et.w.changed += 1;
        } else {
            jpeg.extend_from_slice(&trailer);
        }
    }
}

/// Process something as if it is a separate JPEG file.
fn as_jpeg<R>(et: &mut ExifTool, f: impl FnOnce(&mut ExifTool) -> R) -> R {
    let file_type = std::mem::replace(&mut et.file_type, "JPEG".into());
    let processed = std::mem::take(&mut et.processed);
    let indent = std::mem::replace(&mut et.indent, "  ".into());
    let result = f(et);
    et.file_type = file_type;
    et.processed = processed;
    et.indent = indent;
    result
}

/// Edit the JPEG file, and write new 'jbrd' and metadata boxes made from it.
fn write_jpeg(
    et: &mut ExifTool,
    out: &OutFile,
    jpeg: PStr,
    jbrd: &mut Jbrd,
    boxes: Vec<(PStr, PStr)>,
    changed: i64,
) {
    let new_jpeg = OutFile::mem();
    // temporarily set Compact NoPadding flag if this will be Brotli-compressed
    let compact = et.options.compact.clone();
    if et.options.compress.truthy() || jbrd.xmp.as_ref().is_some_and(|m| m.id == "brob") {
        let mut flags = compact.as_hash().map(|h| h.clone()).unwrap_or_default();
        flags.insert("NoPadding".into(), Sv::Int(1));
        et.options.compact = Sv::hash(flags);
    }
    let path = std::mem::replace(&mut et.path, vec!["JPEG".into()]);
    let mut ok = as_jpeg(et, |et| {
        et.vprint(0, "---- Reconstructed JPEG ----\n");
        let mut dir = DirInfo {
            data_pt: Some(jpeg.clone()),
            dir_name: Some("jbrd".into()),
            out_file: Some(new_jpeg.clone()),
            ..DirInfo::from_raf(&Raf::from_data(jpeg))
        };
        let ok = et.write_jpeg(&mut dir) == 1;
        et.vprint(0, "----------------------------\n");
        if changed != et.w.changed {
            // generate new jbrd from this JPEG and write jbrd/Exif/xml boxes
            if !write_jbrd(et, out, &new_jpeg.take(), jbrd) {
                et.error("Error writing jbrd box");
            }
        }
        ok
    });
    et.path = path;
    et.options.compact = compact;
    if changed == et.w.changed {
        // nothing changed, so copy original jbrd/Exif/xml boxes
        // (ExifTool writes the type and the length in the wrong order, and the length is wrong)
        for (id, data) in boxes {
            ok &= out.write(id) && out.write((data.len() as u32).to_be_bytes()) && out.write(data);
        }
    }
    if !ok {
        et.error("Write error");
    }
}

/// The values of a 'jbrd' bitstream that are needed.
struct Counts {
    quant_tables: i64,
    huffman_tables: i64,
    /// Length of the data between markers, and after the end of the image
    intermarkers: usize,
    trailer: usize,
}

/// Read JPEG reconstruction data ('jbrd' box).
///
/// @perl Image::ExifTool::JXL::Process_jbrd
fn process_jbrd(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(mut jbrd) = et.state::<State>().jbrd.take() else { return 0 };
    let ok = read_jbrd(et, dir, &mut jbrd);
    if ok != Payload::Damaged {
        et.state::<State>().jbrd = Some(jbrd);
    }
    i64::from(ok == Payload::Ok)
}

/// Result of [`read_jbrd`].
#[derive(PartialEq)]
enum Payload {
    Ok,
    /// The compressed data can't be read, so the box is ignored
    Damaged,
    WrongSize,
}

fn read_jbrd(et: &mut ExifTool, dir: &DirInfo, jbrd: &mut Jbrd) -> Payload {
    let writing = et.flag("IsWriting");
    let verbose = if writing { 0 } else { et.verbose() };
    if !writing {
        et.verbose_dir("JPEGReconstructionData", None, None);
        et.found_tag("JPEGReconstructionData", "Exists");
    }
    let data = dir.data();
    let mut bits = BitReader::new(&data, 0);
    let (counts, payload_len) = jbrd.read_bits(et, &mut bits, verbose);
    let pos = bits.byte_pos();
    if verbose > 1 {
        let indent = &et.indent;
        et.vprint(1, format!("{indent}Num quantization tables: {}\n", counts.quant_tables));
        et.vprint(1, format!("{indent}Num Huffman tables: {}\n", counts.huffman_tables));
        et.vprint(1, format!("{indent}Intermarker data length: {}\n", counts.intermarkers));
        et.vprint(1, format!("{indent}Tail data length: {}\n", counts.trailer));
        et.vprint(1, format!("{indent}Bitstream size: {} bits ({pos} bytes)\n", bits.pos));
    }
    // Extract data from the Brotli-compressed stream:
    //   1) Unknown app markers
    //   2) COM segments
    //   3) intermarkers
    //   4) tail data
    let more = data.len() as i64 - pos as i64;
    let problem = |et: &mut ExifTool, msg: String| if writing { et.error(msg) } else { et.warn(msg) };
    if bits.error || more < 1 || more == 1 && payload_len != 0 {
        problem(et, "Error parsing jbrd bitstream".into());
    }
    if verbose > 1 {
        et.vprint(1, format!("{}Compressed 'jbrd' payload ({more} bytes):\n", et.indent));
        et.verbose_dump(&data, DumpOpts { start: pos as i64, base: dir.base(), ..DumpOpts::default() });
    }
    if writing {
        jbrd.data = data.clone(); // save necessary information for rewriting this box
    }
    // all done here unless we need to uncompress any of the payload
    if payload_len <= counts.intermarkers && !(writing && counts.intermarkers != 0) {
        return Payload::Ok;
    }
    // special case: no need to uncompress if no intermarkers and deleting all metadata
    if writing && is_deleting(et, &["*"]) && counts.intermarkers == 0 {
        return Payload::Ok;
    }
    if pos > data.len() {
        // (the original goes on with an undefined value)
        perl::warn("substr outside of string\n");
        num::warn_undef("numeric eq (==)");
        num::warn_undef("subroutine entry"); // unbro
        // (four attempts to read bits of uncompressed data)
        (0..4).for_each(|_| num::warn_undef("numeric ge (>=)"));
    }
    let Some(payload) = brotli_uncompress(et, &data.slice(pos.min(data.len())..), Content::Jbrd(payload_len)) else {
        return Payload::Damaged;
    };
    if verbose > 1 {
        et.vprint(1, format!("{}Uncompressed 'jbrd' payload ({} bytes):\n", et.indent, payload.len()));
        et.verbose_dump(&payload, DumpOpts::default());
    }
    if payload.len() != payload_len {
        let msg = format!("Incorrect jbrd payload size (found {} bytes, expected {payload_len})", payload.len());
        problem(et, msg);
        return Payload::WrongSize;
    }
    jbrd.split_payload(et, &payload, &counts, verbose);
    Payload::Ok
}

/// Dump a part of the payload.
fn dump_payload(et: &ExifTool, what: &str, data: &PStr, start: usize, pos: usize) {
    et.vprint(1, format!("{}{what} data: pos=0x{pos:x} len={}\n", et.indent, data.len() - start));
    let opts = DumpOpts { start: start as i64, addr: Some(pos as i64), ..DumpOpts::default() };
    et.verbose_dump(data, opts);
}

impl Jbrd {
    /// Read the jbrd bitstream. Also returns the length of the uncompressed payload.
    fn read_bits(&mut self, et: &mut ExifTool, bits: &mut BitReader<'_>, verbose: i64) -> (Counts, usize) {
        self.is_grey = bits.flag();
        self.markers.clear();
        loop {
            let marker = 0xc0 + bits.get(6) as u8;
            self.markers.push(marker);
            // (after the end of damaged data it would never stop)
            if marker == EOI || bits.error {
                break;
            }
        }
        if verbose != 0 {
            let name = |m: u8| match (jpeg_marker(m), m) {
                (Some(name), _) => name.to_string(),
                (_, 0xe1..=0xef) => format!("APP{}", m & 0x0f),
                (_, 0xff) => "0xff".into(),
                _ => "UNK".into(),
            };
            let names: Vec<String> = self.markers.iter().map(|&m| name(m)).collect();
            et.vprint(0, format!("{}JPEG Markers: {}\n", et.indent, names.join(" ")));
        }
        let mut payload_len = self.read_segments(et, bits, verbose);
        let start = bits.pos; // bit position at end of COM lengths
        let count = |f: fn(u8) -> bool| self.markers.iter().filter(|&&m| f(m)).count();
        let num_scans = count(|m| m == SOS);
        let (quant_tables, huffman_tables) = skip_tables(bits, num_scans, count(|m| m == 0xdd) != 0);
        let mut intermarkers = 0;
        for _ in 0..count(|m| m == 0xff) {
            intermarkers += bits.get(16) as usize;
        }
        payload_len += intermarkers;
        let tail = bits.pos; // bit position at start of tailLen
        let trailer = bits.get_select(&TAIL_LEN) as usize;
        let rest = bits.pos; // bit position at end of tailLen
        payload_len += trailer;
        if bits.flag() {
            let n = bits.get(24) as usize;
            bits.skip(n); // skip any padding
        }
        self.unchanged = [start..tail, rest..bits.pos];
        (Counts { quant_tables, huffman_tables, intermarkers, trailer }, payload_len)
    }

    /// Read types and lengths of the APP and COM segments. Returns their total length in the
    /// payload.
    fn read_segments(&mut self, et: &mut ExifTool, bits: &mut BitReader<'_>, verbose: i64) -> usize {
        let mut pos = 0;
        self.segments.clear();
        for _ in 0..self.markers.iter().filter(|&&m| m & 0xf0 == 0xe0).count() {
            // type: 0=unknown, 1=ICC, 2=EXIF, 3=XMP
            let app_type = bits.get_select(&APP_TYPE);
            let len = bits.get(16) as usize + 1; // stored data length (0xff not stored)
            // unknown app segments are stored in jbrd payload
            self.segments.push(Segment { kind: SegmentKind::App(app_type), pos, len, data: None });
            if verbose != 0 {
                let name = match app_type {
                    0 => format!("APP segment: pos={pos}"),
                    1 => "ICC segment:".into(),
                    2 => "EXIF segment:".into(),
                    3 => "XMP segment:".into(),
                    n => format!("{n} segment:"),
                };
                et.vprint(1, format!("{}{name} len={len}\n", et.indent));
            }
            if app_type == 0 {
                pos += len;
            }
        }
        for _ in 0..self.markers.iter().filter(|&&m| m == COM).count() {
            let len = bits.get(16) as usize + 1; // comment length(s)
            self.segments.push(Segment { kind: SegmentKind::Comment, pos, len, data: None });
            if verbose != 0 {
                et.vprint(1, format!("{}COM segment: pos=0x{pos:x} len={len}\n", et.indent));
            }
            pos += len;
        }
        pos
    }

    /// Extract necessary information from Brotli stream for later processing
    /// (wait until after we have the main EXIF/XMP).
    fn split_payload(&mut self, et: &ExifTool, payload: &PStr, counts: &Counts, verbose: i64) {
        for seg in &mut self.segments {
            let name = match seg.kind {
                SegmentKind::App(0) => "APP",
                SegmentKind::Comment => "COM",
                _ => continue,
            };
            // (contrary to documentation, COM segment data begins with 0xfe)
            let data = [b"\xff", &payload.slice(seg.pos..seg.pos + seg.len)[..]].concat().into();
            if verbose > 1 {
                dump_payload(et, name, &data, 1, seg.pos);
            }
            seg.data = Some(data);
        }
        let tail = payload.len() - counts.trailer;
        if counts.intermarkers != 0 && (et.flag("IsWriting") || verbose > 1) {
            let pos = tail - counts.intermarkers;
            self.intermarkers = payload.slice(pos..tail);
            if verbose > 1 {
                dump_payload(et, "Intermarker", &self.intermarkers, 0, pos);
            }
        }
        if counts.trailer != 0 {
            self.trailer = payload.slice(tail..);
            if verbose > 1 {
                dump_payload(et, "Tail", &self.trailer, 0, tail);
            }
        }
    }
}

/// Skip the parts of the bitstream that describe quantization and Huffman tables, and scans.
/// Returns the number of tables of both types.
fn skip_tables(bits: &mut BitReader<'_>, num_scans: usize, has_restarts: bool) -> (i64, i64) {
    let num_quant = bits.get(2) + 1;
    bits.skip(4 * num_quant as usize); // skip quantTables
    let num_comp = match bits.get(2) {
        3 => {
            let n = bits.get(2) as usize + 1;
            bits.skip(8 * n); // component ID's
            n
        }
        0 => 1,
        _ => 3,
    };
    bits.skip(2 * num_comp); // skip component Q indices
    let num_huff = bits.get_select(&[(0, 4), (3, 2), (4, 10), (6, 26)]);
    for _ in 0..num_huff {
        bits.skip(4); // ac,id,last
        let mut sum = 0;
        for _ in 0..17 {
            sum += bits.get_select(&[(0, 0), (0, 1), (3, 2), (8, 0)]); // (17, not 16!)
        }
        for _ in 0..sum {
            bits.get_select(&[(2, 0), (2, 4), (4, 8), (8, 1)]);
        }
    }
    for _ in 0..num_scans {
        let num_comps = bits.get(2) as usize + 1;
        bits.skip(20 + 6 * num_comps); // skip various parameters
        bits.get_select(&[(0, 0), (0, 1), (0, 2), (3, 3)]);
    }
    if has_restarts {
        bits.skip(16);
    }
    const COUNT: Select = [(0, 0), (2, 1), (4, 4), (16, 20)];
    const BLOCK: Select = [(0, 0), (3, 1), (5, 9), (28, 41)];
    for _ in 0..num_scans {
        for _ in 0..bits.get_select(&COUNT) {
            bits.get_select(&BLOCK); // reset points
        }
        for _ in 0..bits.get_select(&COUNT) {
            // extra zero runs
            bits.get_select(&[(0, 1), (2, 2), (4, 5), (8, 20)]);
            bits.get_select(&BLOCK);
        }
    }
    (num_quant, num_huff)
}

// ---- image -----------------------------------------------------------------------------------

/// Extract parameters from JPEG XL codestream.
fn process_codestream(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    read_codestream(et, &dir.data(), table);
    1
}

/// Extract parameters from JPEG XL codestream. Returns false if this isn't one.
///
/// @perl Image::ExifTool::JXL::ProcessJXLCodestream
fn read_codestream(et: &mut ExifTool, data: &PStr, table: Table) -> bool {
    let data = data.strip_prefix(&[0; 4]).unwrap_or(data); // remove jxlp header word
    if !data.starts_with(b"\xff\x0a") {
        return false; // validate codestream
    }
    // ignore if already extracted (ie. subsequent jxlp boxes)
    if et.flag("ProcessedJXLCodestream") {
        return true;
    }
    et.set("ProcessedJXLCodestream", 1);
    et.verbose_dir("JXLCodestream", None, None);
    // work with the first bytes of codestream data
    // (and add padding if necessary to avoid unpacking past end of data)
    let mut start = [0; 32];
    for (to, from) in start.iter_mut().zip(data) {
        *to = *from;
    }
    let (width, height, orientation) = size_header(&start);
    et.handle_tag(table, "ImageWidth", width);
    et.handle_tag(table, "ImageHeight", height);
    et.handle_tag(table, "Orientation", orientation);
    true
}

/// Image width, height and orientation from the start of a codestream.
fn size_header(data: &[u8]) -> (i64, i64, i64) {
    let mut bits = BitReader::new(data, 16); // (start at bit 16)
    let small = bits.flag();
    let get_size = |bits: &mut BitReader<'_>| {
        if small {
            (bits.get(5) + 1) * 8
        } else {
            let n = [9, 13, 18, 30][bits.get(2) as usize & 3];
            bits.get(n) + 1
        }
    };
    let y = get_size(&mut bits);
    let x = match bits.get(3) {
        0 => get_size(&mut bits),
        1 => y,
        2 => y * 12 / 10,
        3 => y * 4 / 3,
        4 => y * 3 / 2,
        5 => y * 16 / 9,
        6 => y * 5 / 4,
        _ => y * 2,
    };
    let orientation = if !bits.flag() && bits.flag() { bits.get(3) + 1 } else { 1 };
    (x, y, orientation)
}

/// Read/write meta information in a JPEG XL image. Returns 1 on success, 0 if this wasn't a valid
/// JPEG XL file, -1 on write error.
///
/// @perl Image::ExifTool::JXL::ProcessJXL
fn process_jxl(et: &mut ExifTool, dir: &mut DirInfo, main: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(header) = raf.read_exact(12) else { return 0 };
    let mut wrap = false;
    if header == b"\0\0\0\x0cJXL \x0d\x0a\x87\x0a" {
        // JPEG XL in ISO BMFF container
        et.set("IsJXL", 1);
    } else if header.starts_with(b"\xff\x0a") {
        // JPEG XL codestream
        if dir.out_file.is_none() {
            et.set_file_type_to(Some("JXL Codestream"), Some("image/jxl"), Some("jxl"));
            if et.image_hash.is_some() && raf.seek(0, 0) {
                et.image_data_hash(&raf, None, Some("JXL"), false);
            }
            return i64::from(read_codestream(et, &header, table("JXL::Main")));
        }
        if et.options.ignore_minor_errors.truthy() {
            et.warn("Wrapped JXL codestream in ISO BMFF container");
        } else {
            et.error_minor("Will wrap JXL codestream in ISO BMFF container for writing", true);
            return 0;
        }
        et.set("IsJXL", 2);
        wrap = true;
        // add metadata to empty ISO BMFF container
        let container = b"\0\0\0\x0cJXL \x0d\x0a\x87\x0a\0\0\0\x14ftypjxl \0\0\0\0jxl ";
        dir.raf = Some(Raf::from_data(&container[..]));
    } else {
        return 0;
    }
    if !raf.seek(0, 0) {
        et.error("Seek error");
        return 0;
    }
    find_jbrd(et, &raf);
    if !raf.seek(0, 0) {
        et.error("Seek error");
        return 0;
    }
    let success = process_jp2(et, dir, main);
    if let (Some(out), true, true) = (&dir.out_file, success > 0, wrap) {
        return if attach_codestream(&raf, out) { success } else { -1 };
    }
    success
}

/// Quickly scan ahead to first jxlc or main jxlp to see if jbrd box exists.
fn find_jbrd(et: &mut ExifTool, raf: &Raf) {
    let mut found = false;
    let mut before_image = false;
    while let Some(head) = raf.read_exact(8) {
        let mut len = be32(&head, 0) - 8; // length of box payload
        let id = head.slice(4..);
        if id == "jxlc" {
            before_image = true;
            break;
        }
        if len == -7 {
            let Some(size) = raf.read_exact(8) else { break };
            if be32(&size, 0) != 0 {
                et.warn("Can't currently handle JPEG 2000 boxes > 4 GB");
                break;
            }
            len = be32(&size, 4) - 16; // length of remaining box data
        }
        if len < 0 {
            break;
        }
        if id == "jbrd" {
            found = true;
        } else if id == "jxlp" {
            let Some(first) = raf.read_exact(1).filter(|_| len > 1) else { break };
            if first[0] & 0x80 != 0 {
                before_image = true;
                break;
            }
            len -= 1;
        }
        if !raf.seek(len, 1) {
            break; // skip box data
        }
    }
    // jbrd box is meaningless unless it comes before the main image
    if found && !before_image {
        et.warn("Out-of-place jbrd box is ignored");
    }
    et.state::<State>().jbrd = (found && before_image).then(Jbrd::default);
}

/// Attach the JXL codestream box to the ISO BMFF file. Returns false if there was an error.
fn attach_codestream(raf: &Raf, out: &OutFile) -> bool {
    if !raf.seek(0, 2) {
        return false;
    }
    let size = raf.tell();
    if !raf.seek(0, 0) {
        return false;
    }
    set_order(Order::Big);
    if !out.write(box_header(size as usize, b"jxlc")) {
        return false;
    }
    loop {
        let data = raf.read(65536);
        if data.is_empty() {
            return true;
        }
        if !out.write(data) {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // (all values are from Perl)

    #[test]
    fn read_bits() {
        let mut bits = BitReader::new(b"\x0b\xa5\x3c\xff\x01\x80\x77", 0);
        let values = [1, 3, 7, 0, 13, 2, 30].map(|n| bits.get(n));
        assert_eq!(values, [1, 5, 80, 0, 1940, 3, 501_219_455]);
        assert_eq!((bits.pos, bits.error, bits.byte_pos()), (56, false, 7));
        assert_eq!(bits.get(1), 0);
        assert_eq!((bits.pos, bits.error, bits.byte_pos()), (57, true, 8));
    }

    #[test]
    fn write_bits() {
        let mut bits = BitWriter::default();
        for (n, v) in [(1, 1), (3, 5), (7, 100), (0, 0), (13, 8000), (32, 0xdead_beef)] {
            bits.put(n, v);
        }
        assert_eq!(bits.data, b"\x4b\x06\xfa\xef\xbe\xad\xde");
        assert!(!bits.error);
        let mut bits = BitWriter::default();
        bits.put(5, 9);
        bits.copy(b"\x0b\xa5\x3c\xff\x01\x80\x77", 3..50);
        assert_eq!((&bits.data[..], bits.pos), (&b"\x29\x94\xf2\xfc\x07\x00\x0e"[..], 52));
        bits.put(2, 4);
        assert!(bits.error);
    }

    #[test]
    fn select_bits() {
        for (val, data) in [
            (0, &b"\0"[..]),
            (1, b"\x01\0"),
            (256, b"\xfd\x03"),
            (257, b"\x02\0\0"),
            (300, b"\xae\0\0"),
            (65792, b"\xfe\xff\x03"),
            (65793, b"\x03\0\0"),
            (4_260_096, b"\xff\xff\xff"),
        ] {
            let mut bits = BitWriter::default();
            bits.put_select(&TAIL_LEN, val);
            assert_eq!(bits.data, data);
            assert_eq!(BitReader::new(data, 0).get_select(&TAIL_LEN), val);
        }
        let mut bits = BitWriter::default();
        bits.put_select(&TAIL_LEN, 4_260_097);
        assert!(bits.error);
    }

    #[test]
    fn stored_brotli() {
        assert_eq!(brotli_store(b"abc"), b"\x0b\x01\x80abc\x03");
        for n in [1, 70_000, 2_000_000] {
            let data = vec![b'x'; n];
            let stored = PStr::from(brotli_store(&data));
            assert_eq!(brotli_stored(&stored), Some(data.into()));
            assert_eq!(brotli_stored(&stored.slice(..stored.len() - 1)), None);
        }
    }

    #[test]
    fn image_size() {
        for (data, size) in [
            (&b"\xff\x0a\xa7\x91\x0c\xbb\x87\xa6\xac\xda\x61\x3a\x11\x3b\x55"[..], (200, 160, 1)),
            (b"\xff\x0a\xf6\xe2\xbe\xd0\x01\x9b\x7b\xaa\x32\xb6\x63\x8a\x0a", (109, 974_642_271, 1)),
            (b"\xff\x0a\x8e\xff\x00\x32\x97\x43\x07\x23\xc5\xb1\xdd\x27\x61", (855_648_920, 641_736_690, 1)),
            (b"\xff\x0a\x03\x26\xf5\xf7\x7c\x1f\xa3\x18\x7b\x09\x4d\x0d\x6b", (160, 16, 1)),
            (b"\xff\x0a\x34\xd3\x37\x68\x22\xc6\x22\xaa\xc6\x40\x26\x5b\x40", (195_175, 195_175, 1)),
            (b"\xff\x0a\x84\x80\xf5\x55\x88\x03\xf2\x11\x7b\x11\x97\xf9\x5a", (352_290, 176_145, 1)),
            (b"\xff\x0a\x52\x5d\xd3\xea\x32\x44\x64\x21\x43\x8f\xaa\x73\x5c", (3982, 2987, 7)),
            (b"\xff\x0a\xb4\xf2\xc7\x69\x94\xac\x3a\xf1\x2e\x2c\x70\x5c\x51", (81388, 65111, 1)),
            (b"\xff\x0a\x07\0\0\0\0\0\0\0\0\0\0\0\0", (8, 32, 1)),
        ] {
            assert_eq!(size_header(data), size);
        }
    }
}
