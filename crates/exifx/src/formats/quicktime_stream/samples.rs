// SPDX-License-Identifier: GPL-3.0-or-later
//! Samples of a track: where they are in the file, and which metadata they contain.
//!
//! [`parse_tag`] collects the tables of a track while its boxes are read, and
//! [`process_samples`] goes through the samples when the last one was found.

use super::text::process_text;
use super::{found_something, process_free_gps, set_gps_date_time, stream_table, MPH_TO_KPH};
use crate::engine::binary::{be16, be32, get16u, get32s, get32u, get8u, le32, read_value, read_values, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::formats::h264::parse_h264_video;
use crate::formats::quicktime::convert::printable_tag_id;
use crate::perl::{num, PStr, Sv};
use crate::{pcat, rx};
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// More samples than this are an error.
const MAX_SAMPLES: i64 = 100_000_000;

/// Sizes of the samples.
enum Sizes {
    /// They all have the same size.
    Same { size: i64, count: usize },
    Each(Vec<i64>),
    /// The table is empty or damaged. It counts as one size then: an undefined value or an empty string.
    Missing(Sv),
}

impl Sizes {
    fn len(&self) -> usize {
        match self {
            Sizes::Same { count, .. } => *count,
            Sizes::Each(v) => v.len(),
            Sizes::Missing(_) => 1,
        }
    }

    fn get(&self, i: usize) -> i64 {
        match self {
            Sizes::Same { size, .. } => *size,
            Sizes::Each(v) => v.get(i).copied().unwrap_or(0),
            Sizes::Missing(_) => 0,
        }
    }

    /// Read a table of numbers, which starts at offset 12.
    fn read(data: &[u8], format: &str, count: Option<i64>) -> Sizes {
        let values = read_values(data, 12, format, count, Some(data.len() as i64 - 12));
        match &values[..] {
            [v] if v.is_undef() || v.str_eq("") => Sizes::Missing(v.clone()),
            _ => Sizes::Each(values.iter().map(Sv::to_int).collect()),
        }
    }
}

/// What a local ID in 'mebx' metadata means.
#[derive(Clone)]
struct Key {
    tag: PStr,
    format: &'static str,
}

type Keys = Rc<FxHashMap<PStr, Key>>;

/// Information about the samples of the current track (`$$et{ee}`).
#[derive(Default)]
struct SampleTables {
    /// Positions of the samples, if they are known.
    start: Option<Vec<i64>>,
    size: Option<Sizes>,
    /// Positions of the chunks, which contain one or more samples (`None` if it isn't valid).
    stco: Option<Vec<Option<i64>>>,
    /// First chunk and samples per chunk, for ranges of chunks with the same number of samples.
    stsc: Vec<(i64, i64)>,
    /// Number of samples and their duration, for ranges of samples with the same duration.
    stts: Vec<(i64, i64)>,
    /// AVC compressor configuration
    avcc: Option<PStr>,
    /// There is a JPEG box.
    jpeg: bool,
    keys: Keys,
}

/// The tables of the current track. They are created when necessary.
fn tables(et: &mut ExifTool) -> &mut SampleTables {
    et.state::<Option<SampleTables>>().get_or_insert_default()
}

/// Format in the terms of ExifTool for a type of data (`%qtFmt`,
/// <https://developer.apple.com/library/content/documentation/QuickTime/QTFF/Metadata/Metadata.html#//apple_ref/doc/uid/TP40000939-CH1-SW35>)
fn data_format(id: i64) -> &'static str {
    match id {
        1 => "string", // (UTF-8)
        // 2 - UTF-16
        // 3 - shift-JIS
        // 4 - UTF-8 sort
        // 5 - UTF-16 sort
        // 13 - JPEG image
        // 14 - PNG image
        // 21 - signed integer (1,2,3 or 4 bytes)
        // 22 - unsigned integer (1,2,3 or 4 bytes)
        23 => "float",
        24 => "double",
        // 27 - BMP image
        // 28 - QuickTime atom
        65 => "int8s",
        66 => "int16s",
        67 => "int32s",
        70 => "float", // float[2] x,y
        71 => "float", // float[2] width,height
        72 => "float", // float[4] x,y,width,height
        74 => "int64s",
        75 => "int8u",
        76 => "int16u",
        77 => "int32u",
        78 => "int64u",
        79 => "float", // float[9] transform matrix
        80 => "float", // float[8] face coordinates
        _ => "undef",
    }
}

/// Save information from keys in OtherSampleDesc directory for processing timed metadata.
/// (See "Timed Metadata Media" in
/// <https://developer.apple.com/library/content/documentation/QuickTime/QTFF/QTFFChap3/qtff3.html>)
///
/// @perl Image::ExifTool::QuickTime::SaveMetaKeys
pub fn save_meta_keys(et: &mut ExifTool, dir: &DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let end = data.len() as i64;
    if end <= 8 {
        return 0;
    }
    let old_indent = et.indent.clone();
    let mut keys = std::mem::take(&mut tables(et).keys);
    if et.verbose() != 0 {
        et.verbose_dir(dir.name(), None, Some(end));
    }
    // loop through metadata key table
    let mut pos = 0;
    while pos + 8 < end {
        let size = get32u(&data, pos);
        let id = data.substr(pos + 4, 4);
        let entry_end = (pos + size).min(end);
        if et.verbose() != 0 {
            let id = printable_tag_id(&id, 1);
            et.vprint(0, format!("{old_indent}+ [Metadata Key entry, Local ID={id}, {size} bytes]\n"));
            et.indent.push_str("| ");
        }
        pos += 8;
        if let Some(key) = key_entry(et, dir, &data, &mut pos, entry_end, table) {
            if et.verbose() != 0 {
                let (id, tag) = (printable_tag_id(&id, 1), printable_tag_id(&key.tag, 0));
                et.vprint(0, format!("{}Added Local ID {id} = {tag} ({})\n", et.indent, key.format));
            }
            Rc::make_mut(&mut keys).insert(id, key);
        }
        et.indent.clone_from(&old_indent);
    }
    tables(et).keys = keys;
    1
}

/// The boxes of one entry in the metadata key table.
fn key_entry(et: &mut ExifTool, dir: &DirInfo, data: &PStr, pos: &mut i64, end: i64, table: Table) -> Option<Key> {
    let verbose = et.verbose();
    let mut key: Option<PStr> = None;
    let mut format = None;
    while *pos + 4 < end {
        let len = be32(data, *pos);
        if len < 8 || *pos + len > end {
            break;
        }
        let tag = data.substr(*pos + 4, 4);
        let base = dir.base() + *pos + 8;
        let val = data.substr(*pos + 8, len - 8);
        *pos += len;
        let mut text: Option<Vec<u8>> = None;
        if tag == "keyd" {
            let id = rx!(r"^(mdta|fiel)com\.apple\.quicktime\.").replace(&val, |_| PStr::EMPTY).unwrap_or(val.clone());
            key = Some(if Sv::from(&id).truthy() { id } else { [b"Tag_", &val[..]].concat().into() });
            let spaced = rx!(r"(.{4})").replace(&val, |m| [&m[1], b" "].concat().into());
            text = Some(spaced.unwrap_or(val.clone()).into_vec());
        } else if tag == "dtyp" {
            if val.len() < 4 {
                continue;
            }
            match be32(&val, 0) {
                0 if val.len() < 8 => {
                    et.warn("Short dtyp data");
                    continue;
                }
                0 => {
                    let id = be32(&val, 4);
                    format = Some(data_format(id));
                    text = Some(format!("{id} ({})", data_format(id)).into_bytes());
                }
                1 => {
                    format = Some("undef");
                    text = Some([&val[4..], b" (undef)"].concat());
                }
                _ => format = Some("undef"),
            }
        } else {
            let parms = Parms { data_pt: Some(val), base: Some(base), ..Parms::default() };
            et.handle_tag_with(table, tag, Sv::Undef, parms);
            continue;
        }
        if verbose > 1 {
            let name = printable_tag_id(&tag, 2);
            let mut line = format!("{}- Tag '{name}' ({} bytes)", et.indent, len - 8).into_bytes();
            if let Some(text) = text {
                line.extend_from_slice(b" = ");
                line.extend(text.iter().map(|&b| if matches!(b, 0..=0x1f | 0x7f..) { b'.' } else { b }));
            }
            line.push(b'\n');
            et.vprint(1, line);
            et.verbose_dump(&val, DumpOpts { base, ..DumpOpts::default() });
        }
    }
    Some(Key { tag: key?, format: format? })
}

/// Extract embedded information referenced from a track.
///
/// @perl Image::ExifTool::QuickTime::ParseTag
pub fn parse_tag(et: &mut ExifTool, tag: &[u8], data: &PStr) {
    let len = data.len() as i64;
    match tag {
        b"stsz" => {
            // read the sample sizes
            let (size, count) = (be32(data, 4), be32(data, 8));
            tables(et).size = Some(Sizes::Each(Vec::new()));
            if count > MAX_SAMPLES {
                et.warn("Maximum sample count exceeded. Not extracting timed metadata");
                return;
            }
            let count = (len >= 12).then_some(count);
            if count.is_none() {
                num::warn_undef_var("$num", "numeric gt (>)");
            }
            if len < 8 {
                num::warn_undef_var("$sz", "numeric eq (==)");
            }
            tables(et).size = Some(match (size, count) {
                (1.., Some(count)) => Sizes::Same { size, count: count as usize },
                (1.., None) => {
                    num::warn_undef_var("$num", "repeat (x)");
                    Sizes::Each(Vec::new())
                }
                _ => Sizes::read(data, "int32u", count),
            });
        }
        b"stz2" if len > 12 => {
            let (size, count) = (be32(data, 4) & 0xff, be32(data, 8));
            tables(et).size = Some(Sizes::Each(Vec::new()));
            if count > MAX_SAMPLES {
                et.warn("Maximum sample count exceeded. Not extracting timed metadata");
                return;
            }
            tables(et).size = Some(match size {
                // (the upper bits of the second one aren't removed)
                4 => match Sizes::read(data, "int8u", Some((count + 1) / 2)) {
                    Sizes::Each(bytes) => Sizes::Each(bytes.iter().flat_map(|b| [b >> 4, b & 0xff]).collect()),
                    Sizes::Missing(empty) => {
                        num::numify_warn(&empty, "right bitshift (>>)");
                        Sizes::Each(vec![0, 0])
                    }
                    sizes => sizes,
                },
                8 => Sizes::read(data, "int8u", Some(count)),
                16 => Sizes::read(data, "int16u", Some(count)),
                _ => Sizes::Each(Vec::new()),
            });
        }
        b"stco" | b"co64" if tag == b"stco" || len > 8 => {
            // read the chunk offsets
            let format = if tag == b"stco" { "int32u" } else { "int64u" };
            let count = (len >= 8).then_some(be32(data, 4));
            let vals = read_values(data, 8, format, count, Some(len - 8));
            tables(et).stco = Some(vals.iter().map(|v| Some(v).filter(|v| !v.str_eq("")).map(Sv::to_int)).collect());
        }
        b"stsc" if len > 8 => {
            // read the sample-to-chunk box
            let count = be32(data, 4);
            if len >= 8 + count * 12 {
                // list of (first-chunk, samples-per-chunk, sample-description-index)
                tables(et).stsc = (0..count).map(|i| (be32(data, 8 + i * 12), be32(data, 12 + i * 12))).collect();
            }
        }
        b"stts" if len > 8 => {
            // read the time-to-sample box
            let count = be32(data, 4);
            if len >= 8 + count * 8 {
                tables(et).stts = (0..count).map(|i| (be32(data, 8 + i * 8), be32(data, 12 + i * 8))).collect();
            }
        }
        // read the AVC compressor configuration (minimum length is 7)
        b"avcC" => {
            if len >= 7 {
                tables(et).avcc = Some(data.clone());
            }
        }
        b"JPEG" => tables(et).jpeg = Sv::from(data).truthy(),
        b"gps " if len > 8 => {
            // decode Novatek 'gps ' box (see http://sergei.nz/files/nvtk_mp42gpx.py)
            let mut count = get32u(data, 4);
            if count * 8 + 8 > len {
                count = (len - 8) / 8;
            }
            let ee = tables(et);
            ee.start = Some((0..count).map(|i| get32u(data, 8 + i * 8)).collect());
            ee.size = Some(Sizes::Each((0..count).map(|i| get32u(data, 12 + i * 8)).collect()));
            et.set("HandlerType", tag); // fake handler type
            process_samples(et); // we have all we need to process sample data now
        }
        b"GPS " => parse_gps_tag(et, data),
        _ => {}
    }
}

/// A 'GPS ' box with records of 36 bytes.
fn parse_gps_tag(et: &mut ExifTool, data: &PStr) {
    let table = stream_table();
    set_order(Order::Little);
    let mut pos = 0;
    while pos + 36 < data.len() {
        let rec = &data[pos..pos + 36];
        if rec.iter().all(|&b| b == 0) {
            break;
        }
        et.next_doc();
        // 0=1, 1=1, 2=secs, 3=?
        set_gps_date_time(et, table, &le32(rec, 8).into(), false);
        let coordinate = |pos: usize, negative: u8| {
            let val = super::convert_lat_lon(le32(rec, pos + 1) as f64 / 1e3);
            if rec[pos] == negative { num::neg(&num::abs(&val)) } else { val }
        };
        et.handle_tag(table, "GPSLatitude", coordinate(16, b'S'));
        et.handle_tag(table, "GPSLongitude", coordinate(21, b'W'));
        et.handle_tag(table, "GPSSpeed", le32(rec, 12) as f64 / 1e3);
        pos += 36;
    }
    set_order(Order::Big);
    et.doc_num = Sv::Undef;
}

/// Position and size of a sample, and its time and duration in seconds.
struct Sample {
    start: i64,
    size: i64,
    /// The value that is there instead of the size if the size isn't known.
    no_size: Option<Sv>,
    /// This value was used as a number already, so there was a warning.
    no_size_used: bool,
    time: Sv,
    duration: Sv,
}

impl Sample {
    /// A sample without a time.
    fn new(start: i64, size: i64) -> Sample {
        Sample { start, size, no_size: None, no_size_used: false, time: Sv::Undef, duration: Sv::Undef }
    }
}

/// Goes through the samples, determining their start offsets from the chunk offsets (stco) and
/// the sample-to-chunk table (stsc), and their time and duration from time-to-sample (stts).
struct SampleIter<'a> {
    sizes: &'a Sizes,
    chunks: &'a [Option<i64>],
    stsc: &'a [(i64, i64)],
    stts: &'a [(i64, i64)],
    time_scale: f64,
    /// Number of the next chunk, and of the first one that has a different number of samples.
    chunk: i64,
    next_range: i64,
    samples_per_chunk: i64,
    /// Samples left in this chunk.
    left: i64,
    /// Position and number of the next sample.
    pos: i64,
    index: usize,
    /// Time of the next sample (`None` if it isn't known), its duration, and the number of
    /// samples with the same duration.
    time: Option<i64>,
    delta: i64,
    delta_count: i64,
    /// Total size of each chunk so far.
    chunk_sizes: Vec<i64>,
    /// There are chunks with more samples than there should be.
    size_error: bool,
    /// The missing size of a sample was added to the size of the chunk.
    size_missing: bool,
}

impl<'a> SampleIter<'a> {
    fn new(tables: &'a SampleTables, sizes: &'a Sizes, chunks: &'a [Option<i64>], time_scale: f64) -> SampleIter<'a> {
        SampleIter {
            sizes,
            chunks,
            stsc: &tables.stsc,
            stts: &tables.stts,
            time_scale,
            chunk: 1,
            next_range: 0,
            samples_per_chunk: 0,
            left: 0,
            pos: 0,
            index: 0,
            time: (!tables.stts.is_empty()).then_some(0),
            delta: 0,
            delta_count: 0,
            chunk_sizes: Vec::new(),
            size_error: false,
            size_missing: false,
        }
    }

    /// Start with the next chunk. `None` if there is none.
    fn next_chunk(&mut self) -> Option<()> {
        let (start, rest) = self.chunks.split_first()?;
        self.chunks = &[]; // (in case we stop here)
        if let (true, Some((range, others))) = (self.chunk >= self.next_range, self.stsc.split_first()) {
            self.samples_per_chunk = range.1;
            self.stsc = others;
            if let Some(next) = others.first() {
                self.next_range = next.0;
            }
        }
        if (self.sizes.len() as i64) < self.index as i64 + self.samples_per_chunk {
            self.size_error = true;
            return None;
        }
        self.pos = (*start)?;
        self.left = self.samples_per_chunk.max(1);
        self.chunk += 1;
        self.chunks = rest;
        self.chunk_sizes.push(0);
        Some(())
    }

    /// Time and duration of the next sample. `None` if this was the last entry.
    fn next_time(&mut self) -> Option<(Sv, Sv)> {
        while self.delta_count == 0 {
            let Some((entry, rest)) = self.stts.split_first() else {
                self.time = None;
                return None;
            };
            (self.delta_count, self.delta) = *entry;
            self.stts = rest;
        }
        let time = self.time?;
        self.time = Some(time + self.delta);
        self.delta_count -= 1;
        Some((Sv::Num(time as f64 / self.time_scale), Sv::Num(self.delta as f64 / self.time_scale)))
    }
}

impl Iterator for SampleIter<'_> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.left == 0 {
            self.next_chunk()?;
        }
        let mut sample = Sample::new(self.pos, self.sizes.get(self.index));
        if let Sizes::Missing(val) = self.sizes {
            sample.no_size = Some(val.clone());
        }
        let size = sample.size;
        self.index += 1;
        self.left -= 1;
        if self.time.is_some() {
            let Some((time, duration)) = self.next_time() else {
                self.left = 0; // (the rest of this chunk is ignored)
                return Some(sample);
            };
            (sample.time, sample.duration) = (time, duration);
        }
        // (eventually should use the description indices)
        if let Some(total) = self.chunk_sizes.last_mut() {
            *total += size;
            sample.no_size_used = sample.no_size.is_some();
            self.size_missing |= sample.no_size_used;
        }
        self.pos = self.pos.saturating_add(size);
        Some(sample)
    }
}

/// What to do after a sample.
#[derive(PartialEq)]
enum Next {
    /// Generate an approximate GPSDateTime if there was none.
    SetTime,
    /// Continue with the next sample.
    Continue,
    /// Stop here.
    Stop,
}

/// A track that is being processed.
struct Track {
    /// Type of the data (handler type, or 'avcC' or 'JPEG' for videos).
    kind: PStr,
    /// Format of the metadata.
    format: PStr,
    /// Number of samples.
    count: usize,
    table: Table,
    /// Meaning of local IDs in 'mebx' metadata.
    keys: Keys,
    /// The data is included in the hash of the media data.
    hash: bool,
    /// Number of bytes in the hash.
    hash_size: i64,
    /// Start and end of the media data, for range-checking samples when hash is done.
    limits: Option<(i64, i64)>,
}

/// Does this type of handler have metadata in formats that are listed in our table?
/// (`%processByMetaFormat`)
fn uses_meta_format(kind: &[u8]) -> bool {
    match kind {
        b"meta" => true, // ('CTMD' in CR3 images, 'priv' unknown in DJI video)
        b"data" => true, // ('RVMI')
        b"sbtl" => true, // (subtitle; 'tx3g' in Yuneec drone videos)
        b"ctbx" => true, // ('marl' in GM videos)
        _ => false,
    }
}

/// Extract embedded metadata from media samples.
///
/// - may be called either due to ExtractEmbedded option, or ImageDataHash requested
/// - hash includes only video and audio data
/// - uses the members "HandlerType", "MetaFormat", "MediaTS", "MediaDataOffset" and
///   "MediaDataSize"
///
/// @perl Image::ExifTool::QuickTime::ProcessSamples
pub fn process_samples(et: &mut ExifTool) {
    // use only once
    let Some(tables) = et.state::<Option<SampleTables>>().take() else { return };
    let ee = et.options.extract_embedded.truthy();
    let mut kind = et.str("HandlerType");
    let mut hash = false;
    if kind == "vide" || kind == "soun" {
        hash = et.image_hash.is_some();
        // only process specific video types if ExtractEmbedded was used
        // (otherwise we are only here to calculate the audio/video hash)
        if kind == "vide" && ee && tables.avcc.is_some() {
            kind = "avcC".into();
        } else if kind == "vide" && ee && tables.jpeg {
            kind = "JPEG".into();
        } else if !hash {
            return;
        }
    } else if !ee {
        return; // (don't do hash on other types)
    }
    let Some(sizes) = &tables.size else { return };
    let (samples, count): (Box<dyn Iterator<Item = Sample> + '_>, usize) = match (&tables.start, &tables.stco) {
        (Some(start), _) => {
            let list = start.iter().enumerate().take(sizes.len()).map(|(i, start)| Sample::new(*start, sizes.get(i)));
            (Box::new(list), start.len())
        }
        (None, Some(chunks)) if !tables.stsc.is_empty() => {
            let scale = Some(et.get("MediaTS")).filter(Sv::truthy).map_or(1.0, |v| v.to_num());
            let all = SampleIter::new(&tables, sizes, chunks, scale);
            let mut check = SampleIter::new(&tables, sizes, chunks, scale);
            let count = check.by_ref().count();
            if let (true, Sizes::Missing(val)) = (check.size_missing, sizes) {
                num::numify_warn(val, "addition (+)");
            }
            if check.size_error {
                et.warn("Sample size error");
            }
            if count != sizes.len() {
                et.warn("Incorrect sample start/size count");
                return;
            }
            if kind == "soun" || kind == "vide" {
                // process as chunks if we are only interested in calculating hash
                let total = chunks.len();
                let list = chunks.iter().zip(check.chunk_sizes);
                let list = list.map(|(start, size)| Sample::new(start.unwrap_or(0), size));
                (Box::new(list), total)
            } else {
                (Box::new(all), count)
            }
        }
        _ => return,
    };
    // extract and parse the sample data
    let raf = et.raf();
    let tell = raf.tell();
    let old_indent = et.indent.clone();
    if et.verbose() != 0 {
        et.vprint(0, "---- Extract Embedded ----\n");
        et.indent.clear();
    }
    let mut limits = None;
    if let (true, Some(size), Some(start)) =
        (hash, et.get("MediaDataSize").defined(), et.get("MediaDataOffset").defined())
    {
        limits = Some((start.to_int(), start.to_int() + size.to_int()));
    }
    let format = Some(et.get("MetaFormat")).filter(Sv::truthy).unwrap_or_default().to_pstr();
    let mut track =
        Track { kind, format, count, table: stream_table(), keys: tables.keys.clone(), hash, hash_size: 0, limits };
    for (i, mut sample) in samples.enumerate() {
        // initialize our flags for setting GPSDateTime
        et.delete("FoundGPSLatitude");
        et.delete("FoundGPSDateTime");
        let Some(data) = read_sample(et, &raf, &mut track, i, &mut sample) else { continue };
        let next = match &tables.avcc {
            Some(config) if track.kind == "avcC" => video_sample(et, config, &data),
            _ => process_sample(et, &track, i, &sample, &data),
        };
        match next {
            Next::Stop => break,
            Next::Continue => continue,
            Next::SetTime => {}
        }
        // generate approximate GPSDateTime if necessary
        if et.flag("FoundGPSLatitude") && !et.flag("FoundGPSDateTime") {
            set_gps_date_time(et, track.table, &sample.time, false);
        }
    }
    if et.verbose() != 0 {
        if track.hash_size != 0 {
            let what = if track.kind == "soun" { "Audio" } else { "Video" };
            et.vprint(0, format!("{}(ImageDataHash: {} bytes of {what} data)\n", et.indent, track.hash_size));
        }
        et.indent = old_indent;
        et.vprint(0, "--------------------------\n");
    }
    // clean up
    raf.seek(tell, 0); // restore original file position
    et.doc_num = Sv::Undef;
    et.set("HandlerType", "");
}

/// Read the data of a sample. Its size changes if there is less.
fn read_sample(et: &mut ExifTool, raf: &Raf, track: &mut Track, i: usize, sample: &mut Sample) -> Option<PStr> {
    let kind = track.kind.to_text().into_owned();
    // range check the sample data for hash if necessary
    if let Some((start, end)) = track.limits {
        if sample.start < start {
            et.warn(format!("Sample {i} for '{kind}' data is before start of mdat"));
        } else if sample.start.saturating_add(sample.size) > end {
            et.warn(format!("Sample {i} for '{kind}' data runs off end of mdat"));
            sample.size = (end - sample.start).max(0);
        } else if let Some(val) = &sample.no_size {
            num::numify_named(val, "$size", "addition (+)");
        }
    }
    // read the sample data
    if !raf.seek(sample.start, 0) {
        et.warn(format!("Seek error in {kind} data"));
        return None;
    }
    let data = raf.read(sample.size);
    match &sample.no_size {
        Some(Sv::Undef) => raf.warn_read_undef("$size"),
        Some(empty) if !sample.no_size_used => {
            num::numify_warn(empty, "bitwise and (&)");
            num::numify_warn(empty, "numeric eq (==)");
        }
        _ => {}
    }
    if data.len() as i64 != sample.size {
        et.warn(format!("Error reading {kind} data"));
        if data.is_empty() {
            return None;
        }
        sample.size = data.len() as i64;
    }
    if let (true, Some(hash)) = (track.hash, &mut et.image_hash) {
        hash.add(&data);
        track.hash_size += data.len() as i64;
    }
    Some(data)
}

/// A frame of H.264 video.
fn video_sample(et: &mut ExifTool, config: &[u8], data: &PStr) -> Next {
    // get required information from avcC box
    let header_len = (get8u(config, 4) & 0x03) + 1;
    let len = data.len() as i64;
    let mut pos = 0;
    if len <= header_len {
        return Next::Continue;
    }
    // scan through all NAL units and send them to ParseH264Video()
    loop {
        let size = match header_len {
            4 => be32(data, pos),
            2 => be16(data, pos),
            _ => get8u(data, pos),
        };
        if pos + header_len + size > len {
            break;
        }
        parse_h264_video(et, &[b"\0\0\0\x01", &data.substr(pos + header_len, size)[..]].concat().into());
        pos += header_len + size;
        if pos + header_len >= len {
            break;
        }
    }
    if et.flag("GotNAL06") && et.options.extract_embedded.to_num() < 3.0 { Next::Stop } else { Next::Continue }
}

/// A sample that isn't H.264 video.
fn process_sample(et: &mut ExifTool, track: &Track, i: usize, sample: &Sample, data: &PStr) -> Next {
    let kind = &track.kind;
    if et.verbose() > 1 {
        let header = match &et.set_group1 {
            Some(group) => pcat![group, " Type='", kind, "' Format='", track.format, "'"],
            None => pcat!["Type='", kind, "'"],
        };
        let size = match &sample.no_size {
            Some(val) => {
                if val.is_undef() {
                    num::warn_undef_var("$size", "concatenation (.) or string");
                }
                String::new()
            }
            None => sample.size.to_string(),
        };
        et.vprint(1, pcat![header, format!(", Sample {} of {} ({size} bytes)
", i + 1, track.count)]);
        et.verbose_dump(data, DumpOpts { addr: Some(sample.start), ..DumpOpts::default() });
    }
    if *kind == "text"
        // (PNDM is normally 'text', but was sbtl/tx3g in concatenated Garmin sample output_3videos.mp4)
        || (*kind == "sbtl" && track.format == "tx3g" && data.get(2..6) == Some(b"PNDM"))
    {
        return text_sample(et, track.table, sample, data);
    }
    if uses_meta_format(kind) {
        meta_sample(et, track, sample, data);
    } else if *kind == "gps " {
        // (ie. GPSDataList tag)
        if data.get(4..12) == Some(b"freeGPS ") {
            // parse freeGPS data unless done already in brute-force scan
            // (some videos don't reference all freeGPS info from 'gps ' table, eg. INNOV,
            //  and some videos don't put 'gps ' data in mdat, eg XGODY 12" 4K Dashcam)
            if et.flag("FoundGPSByScan") {
                return Next::Stop;
            }
            // decode "freeGPS " data (Novatek and others)
            let dir = DirInfo { data_pt: Some(data.clone()), data_pos: Some(sample.start), ..DirInfo::default() };
            let mut dir = dir.with("SampleTime", sample.time.clone()).with("SampleDuration", sample.duration.clone());
            process_free_gps(et, &mut dir, track.table);
        }
    } else if track.table.contains(kind) {
        if let Some(tag) = et.find_tag_info(track.table, &kind.into(), Some(&data.into()), None, None).found() {
            found_something(et, track.table, &sample.time, &sample.duration);
            handle_sample(et, track.table, kind, sample, data, tag);
        }
    }
    Next::SetTime
}

/// Handle a sample as the value of a tag.
fn handle_sample(et: &mut ExifTool, table: Table, id: &PStr, sample: &Sample, data: &PStr, tag: TagRef) {
    let parms = Parms {
        data_pt: Some(data.clone()),
        base: Some(sample.start), // (Base must be set for CR3 files)
        tag_info: Some(tag),
        ..Parms::default()
    };
    et.handle_tag_with(table, id, Sv::Undef, parms);
}

/// A sample of a 'text' track.
fn text_sample(et: &mut ExifTool, table: Table, sample: &Sample, data: &PStr) -> Next {
    let mut data = data.clone();
    let mut size = sample.size;
    let mut handled = false;
    found_something(et, table, &sample.time, &sample.duration);
    if !data.starts_with(b"$BEGIN") {
        // remove ending "encd" box if it exists
        if let Some(d) = rx!(r"\0\0\0\x0cencd\0\0\x01\0$").replace(&data, |_| PStr::EMPTY) {
            data = d;
            size -= 12;
        }
        // cameras such as the CanonPowerShotN100 store ASCII time codes with a
        // leading 2-byte integer giving the length of the string
        // (and chapter names start with a 2-byte integer too)
        if sample.no_size.as_ref().is_some_and(Sv::is_undef) {
            num::warn_undef_var("$size", "numeric ge (>=)");
        }
        if size >= 2 && be16(&data, 0) == size - 2 {
            if size == 2 {
                return Next::Continue;
            }
            data = data.slice(2..);
        }
        let mut decrypted = false;
        // check for encrypted GPS text as written by E-PRANCE B47FS camera
        if data.first() == Some(&0) && rx!(r"\x0a$").is_match(&data) && data.len() > 5 {
            // decode simple ASCII difference cipher,
            // based on known value of 4th-last char = '*'
            let diff = b'*'.wrapping_sub(data[data.len() - 4]);
            let text: Vec<u8> = data[1..data.len() - 1].iter().map(|b| b.wrapping_add(diff)).collect();
            if et.verbose() > 2 {
                et.vprint(0, "[decrypted text]\n");
                et.verbose_dump(&text, DumpOpts::default());
            }
            if let Some(m) = rx!(r"^(.*?)(\$[A-Z]{2}RMC.*)"; "s").captures(&text) {
                let sensor: Vec<u8> = m[1].iter().map(|&b| if b == b'\t' { b' ' } else { b }).collect();
                if !sensor.is_empty() {
                    et.handle_tag(table, "RawGSensor", sensor);
                }
                data = m.pstr(2);
                decrypted = true;
            }
        } else if let Some(m) = rx!(r"^(\0.{3})?PNDM"; "s").captures(&data) {
            // Garmin Dashcam format (actually binary, not text)
            let n = if m[1].is_empty() { 0 } else { 4 }; // skip leading 4-byte size word if it exists
            if data.len() < 20 + n {
                return Next::Continue;
            }
            let degrees = |pos: usize| get32s(&data, pos) as f64 * 180.0 / 2147483648.0;
            et.handle_tag(table, "GPSLatitude", degrees(12 + n));
            et.handle_tag(table, "GPSLongitude", degrees(16 + n));
            et.handle_tag(table, "GPSSpeed", get16u(&data, 8 + n) as f64 * MPH_TO_KPH);
            set_gps_date_time(et, table, &sample.time, true);
            return Next::Continue; // all done (don't store/process as text)
        }
        if !decrypted && !rx!(r"\0[^\0]").is_match(&data) {
            // just store any other plain text
            et.handle_tag(table, "Text", &data);
            handled = true;
        }
    }
    process_text(et, &data, table, handled);
    Next::SetTime
}

/// A sample with metadata in one of the formats in our table.
fn meta_sample(et: &mut ExifTool, track: &Track, sample: &Sample, data: &PStr) {
    let (table, format) = (track.table, &track.format);
    if !table.contains(format) {
        if et.verbose() != 0 {
            et.vprint(0, pcat!["Unknown ", track.kind, " format (", format, ")"]);
        }
        return;
    }
    let tag = et.find_tag_info(table, &format.into(), Some(&data.into()), None, None).found();
    if let Some(tag) = tag.filter(|t| t.unknown() == 0 || et.unknown() >= t.unknown()) {
        found_something(et, table, &sample.time, &sample.duration);
        // need ee information for 'keys'
        tables(et).keys = track.keys.clone();
        handle_sample(et, table, format, sample, data, tag);
        *et.state::<Option<SampleTables>>() = None;
        // synthesize GPSDateTime if necessary for djmd metadata
        if *format == "djmd" {
            if et.get("GPSLatitude").is_defined() && et.get("GPSLongitude").is_defined() && !et.flag("GPSDateTime") {
                set_gps_date_time(et, table, &sample.time, true); // (NC)
            }
            for name in ["GPSLatitude", "GPSLongitude", "GPSDateTime"] {
                et.delete(name);
            }
        }
    } else if *format == "camm" && data.starts_with(b"X") {
        // seen 'camm' metadata in this format (X/Y/Z acceleration and G force? + GPRMC + ?)
        // "X0000.0000Y0000.0000Z0000.0000G0000.0000$GPRMC,000125,V,,,,,000.0,,280908,002.1,N*71~, 794021  \x0a"
        found_something(et, table, &sample.time, &sample.duration);
        if let Some(m) = rx!(r"X(.*?)Y(.*?)Z(.*?)G(.*?)\$").captures(data) {
            et.handle_tag(table, "Accelerometer", [&m[1], &m[2], &m[3], &m[4]].join(&b' '));
        }
        process_text(et, data, table, false);
    }
}

/// Process QuickTime 'mebx' timed metadata. Uses the keys stored by a previous call to
/// [`save_meta_keys`].
///
/// @perl Image::ExifTool::QuickTime::Process_mebx
pub fn process_mebx(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let Some(keys) = et.state::<Option<SampleTables>>().as_ref().map(|t| t.keys.clone()) else { return 0 };
    if keys.is_empty() {
        return 0;
    }
    let data = dir.data();
    let end = data.len() as i64;
    // parse using information from 'keys' table (eg. Apple iPhone7+ hevc 'Core Media Data Handler')
    et.verbose_dir("mebx", None, Some(end));
    let mut pos = 0;
    while pos + 8 < end {
        let len = get32u(&data, pos);
        if len < 8 || pos + len > end {
            break;
        }
        let (start, size) = (pos + 8, len - 8);
        let id = data.substr(pos + 4, 4);
        pos += len;
        let Some(key) = keys.get(&id) else {
            et.warn(format!("No key information for mebx ID {}", printable_tag_id(&id, 1).to_text()));
            continue;
        };
        if !table.contains(&key.tag) {
            if !rx!(r"^[-\w.]+$").is_match(&key.tag) {
                continue;
            }
            // create info for tags with reasonable id's
            let name = rx!(r"[-.](.)").replace_all(&key.tag, |m| m[1].to_ascii_uppercase().into());
            let mut name = name.unwrap_or_else(|| key.tag.clone()).into_vec();
            if let Some(c) = name.first_mut() {
                c.make_ascii_uppercase();
            }
            add_tag_to_table(table, &key.tag, TagInfo::new(name), false);
        }
        let val = read_value(&data, start, key.format, None, Some(size));
        let parms = Parms { base: dir.base, ..Parms::at(&data, start, size) };
        et.handle_tag_with(table, &key.tag, val, parms);
    }
    1
}
