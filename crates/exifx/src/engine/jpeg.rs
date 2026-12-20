// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading of JPEG files.
//!
//! A JPEG file is a list of segments. Each one starts with a marker: 0xff and a byte
//! that tells its type. [`next_marker`] finds the next marker, and
//! [`AppType::identify`] recognizes the metadata formats that are stored in
//! application segments (APP0 to APP15). [`ExifTool::process_jpeg`] reads one segment
//! after the other up to the image data, then the trailers behind the image.
//!
//! The same format is used by J2C (the image in JPEG 2000 files) and EXV files.

mod app;

use super::binary::{get8u, Order};
use super::dirinfo::DirInfo;
use super::raf::Raf;
use super::registry::find_code;
use super::table::{table, Table};
use super::value::ValueType;
use super::verbose::{hex_dump, DumpOpts};
use super::ExifTool;
use crate::formats::{jpeg_digest, panasonic};
use crate::perl::num::fmt_num;
use crate::perl::pstr::is_space;
use crate::perl::{unpack, PStr, Sv};
use crate::{outf, pdata};
use crate::pcat;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Start of APP1 segments with EXIF.
pub const EXIF_HEADER: &[u8] = b"Exif\0\0";
/// Start of APP1 segments with XMP.
pub const XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// Start of APP1 segments with a part of the extended XMP.
pub const EXTENDED_XMP_HEADER: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
/// Start of APP13 segments with Photoshop resources.
pub const PHOTOSHOP_HEADER: &[u8] = b"Photoshop 3.0\0";
/// The same for old versions of Photoshop.
pub const OLD_PHOTOSHOP_HEADER: &[u8] = b"Adobe_Photoshop2.5:";
/// Maximum size of the data in a segment.
pub const MAX_SEGMENT_LEN: usize = 0xfffd;

/// End of image.
pub const EOI: u8 = 0xd9;
/// Start of scan: image data follows.
pub const SOS: u8 = 0xda;
/// Start of data in a J2C image.
pub const SOD: u8 = 0x93;
/// Quantization table.
pub const DQT: u8 = 0xdb;
/// Comment.
pub const COM: u8 = 0xfe;

/// Name of a marker: "APP1", "SOS"...
///
/// @perl Image::ExifTool::JpegMarkerName
pub fn jpeg_marker_name(marker: u8) -> PStr {
    /// Names of all markers without and with those of JPEG 2000 codestreams
    static NAMES: OnceLock<[Vec<PStr>; 2]> = OnceLock::new();
    let names = NAMES.get_or_init(|| [false, true].map(|j2c| (0..=255).map(|m| marker_name(m, j2c).into()).collect()));
    names[usize::from(J2C_MARKERS.get())].get(marker as usize).cloned().unwrap_or_default()
}

fn marker_name(marker: u8, j2c: bool) -> String {
    if let Some(n) = known_marker(marker, j2c) {
        return n.to_string();
    }
    match known_marker(marker & 0xf0, j2c).and_then(|n| n.strip_suffix('0')) {
        Some(n) => format!("{n}{}", marker & 0x0f),
        None => format!("marker 0x{marker:02x}"),
    }
}

thread_local! {
    /// Were the markers of JPEG 2000 codestreams added to the others?
    static J2C_MARKERS: Cell<bool> = const { Cell::new(false) };
}

/// Add the markers of JPEG 2000 codestreams to `%jpegMarker`. This is done when the first of
/// these files is read, and they stay there.
pub fn add_j2c_markers() {
    J2C_MARKERS.set(true);
}

/// `$jpegMarker{$marker}`
pub fn jpeg_marker(marker: u8) -> Option<&'static str> {
    known_marker(marker, J2C_MARKERS.get())
}

fn known_marker(marker: u8, j2c: bool) -> Option<&'static str> {
    Some(match marker {
        0x00 => "NULL",
        0x01 => "TEM",
        0xc0 => "SOF0", // to SOF15, with a few exceptions below
        0xc4 => "DHT",
        0xc8 => "JPGA",
        0xcc => "DAC",
        0xd0 => "RST0", // to RST7
        0xd8 => "SOI",
        EOI => "EOI",
        SOS => "SOS",
        DQT => "DQT",
        0xdc => "DNL",
        0xdd => "DRI",
        0xde => "DHP",
        0xdf => "EXP",
        0xe0 => "APP0", // to APP15
        0xf0 => "JPG0",
        COM => "COM",
        _ if j2c => pdata!("Jpeg2000.pm/j2cMarker").lookup_int(marker.into())?.text(),
        _ => return None,
    })
}

/// Size of the length word after a marker (`%markerLenBytes`): 0 for markers without
/// data, 2 for nearly all others.
pub fn marker_len_bytes(marker: u8) -> i64 {
    match marker {
        0x00 | 0x01 | 0xd0..=0xda => 0,
        0x30..=0x3f | 0x4f | 0x92 | 0x93 => 0, // J2C
        0x74 | 0x75 | 0x77 => 4,               // J2C extensions
        _ => 2,
    }
}

/// Start of a frame: SOF0 to SOF15, except DHT (0xc4), JPGA (0xc8) and DAC (0xcc).
pub fn is_sof(marker: u8) -> bool {
    marker & 0xf0 == 0xc0 && (marker == 0xc0 || marker & 0x03 != 0)
}

/// RST0 to RST7
fn is_restart(marker: u8) -> bool {
    marker & 0xf8 == 0xd0
}

/// What [`next_marker`] found.
pub struct Found {
    /// Data in front of the marker, including the 0xff that starts it.
    pub before: PStr,
    /// Number of extra 0xff bytes in front of the marker.
    pub padding: i64,
    /// The marker, or `None` if the file ends here.
    pub marker: Option<u8>,
}

/// Read up to and including the next marker. `None` at the end of the file.
pub fn next_marker(raf: &Raf) -> Option<Found> {
    let before = raf.read_line_sep(b"\xff")?;
    // JPEG markers can be padded with unlimited 0xff's
    let mut padding = 0;
    let marker = loop {
        match raf.read(1).first() {
            Some(0xff) => padding += 1,
            m => break m.copied(),
        }
    };
    Some(Found { before, padding, marker })
}

/// Does the data start with a header? The headers are used as regular expressions in
/// ExifTool, so a dot in a header matches any character.
pub fn has_header(data: &[u8], header: &[u8]) -> bool {
    data.len() >= header.len() && header.iter().zip(data).all(|(h, d)| h == d || (*h == b'.' && *d != b'\n'))
}

/// Metadata formats of application segments that can be recognized by their contents.
/// (Others depend on the camera or on the segments before.)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppType {
    // APP0
    Jfif,
    /// JFIF extension, with the type of the thumbnail.
    Jfxx(u8),
    Ciff,
    Avi1,
    Ocad,
    // APP1
    /// EXIF after a number of unknown bytes (normally 0).
    Exif(usize),
    ExtendedXmp,
    Qvci,
    Flir,
    Parrot,
    /// XMP with a standard or other header, or without any.
    Xmp,
    // APP2
    IccProfile,
    /// (also in APP4)
    FlashPix,
    Mpf,
    InfiRayVersion,
    /// Preview image after a header of some bytes (also in APP3).
    Preview(usize),
    XiaomiPreview,
    Urn,
    // APP3
    KodakMeta,
    Stim,
    Jps,
    // APP4
    Scalado,
    QualcommDualCamera,
    // APP5
    RicohRmeta,
    SamsungUniqueId,
    // APP6
    Eppim,
    Nitf,
    HpTdhd,
    GoPro,
    DjiDtat,
    // APP7
    /// Pentax maker notes: length of the header, and byte order.
    Pentax(usize, Order),
    Huawei(Order),
    DjiDebug,
    Qualcomm,
    // APP8
    Spiff,
    /// (also in APP9)
    Seal,
    // APP9
    MediaJukebox,
    // APP10
    PhotoStudio,
    Arot,
    // APP11
    JpegHdr,
    Jumbf,
    // APP12
    Ducky,
    // APP13
    Photoshop,
    OldPhotoshop,
    AdobeCm,
    // APP14
    Adobe,
    // APP15
    GraphicConverter,
}

impl AppType {
    /// Recognize the contents of an application segment.
    pub fn identify(marker: u8, data: &[u8]) -> Option<AppType> {
        let len = data.len();
        let is = |s: &[u8]| data.starts_with(s);
        // (the rest of the data after a header)
        let after = |s: &[u8]| data.strip_prefix(s);
        Some(match marker {
            0xe0 => match data {
                _ if is(b"JFIF\0") => AppType::Jfif,
                [b'J', b'F', b'X', b'X', 0, tag @ (0x10 | 0x11 | 0x13), ..] => AppType::Jfxx(*tag),
                _ if order_mark(data).is_some() && data.get(6..14) == Some(b"HEAPJPGM") => AppType::Ciff,
                _ if is(b"AVI1") => AppType::Avi1,
                _ if is(b"Ocad") => AppType::Ocad,
                _ => return None,
            },
            0xe1 => {
                // (some Kodak cameras don't put a second "\0", and I have seen an
                //  example where there was a second 4-byte APP1 segment header)
                let exif = |n: &usize| data.get(*n..n + 5).is_some_and(|s| s.eq_ignore_ascii_case(b"Exif\0"));
                if let Some(n) = (0..=4).rev().filter(|n| len > n + 5).find(exif) {
                    AppType::Exif(n)
                } else if has_header(data, EXTENDED_XMP_HEADER) {
                    AppType::ExtendedXmp
                } else if is(b"QVCI\0") {
                    AppType::Qvci
                } else if is(b"FLIR\0") && len >= 8 {
                    AppType::Flir
                } else if after(b"PARROT\0").is_some_and(is_tiff) {
                    AppType::Parrot
                } else if is(b"http") || is(b"XMP\0") || has(data, b"<exif:") || has(data, b"<?xpacket") {
                    AppType::Xmp
                } else {
                    return None;
                }
            }
            0xe2 => {
                let preview = [&b""[..], b"QVGA\0", b"BGTH"].into_iter().find(|s| {
                    after(s).is_some_and(|d| matches!(d, [0xff, 0xd8, 0xff, 0xdb | 0xe0 | 0xe1, ..]))
                });
                if is(b"ICC_PROFILE\0") && len >= 14 {
                    AppType::IccProfile
                } else if is(b"FPXR\0") {
                    AppType::FlashPix
                } else if is(b"MPF\0") {
                    AppType::Mpf
                } else if data.get(4..10) == Some(b"IJPEG\0") {
                    AppType::InfiRayVersion
                } else if let Some(s) = preview {
                    // Samsung/GE/GoPro="", BenQ DC C1220/Pentacon/Polaroid="QVGA\0",
                    // Digilife DDC-690/Rollei="BGTH"
                    AppType::Preview(s.len())
                } else if is(b"XMTH") {
                    AppType::XiaomiPreview
                } else if is(b"urn:") {
                    AppType::Urn
                } else {
                    return None;
                }
            }
            0xe3 => match data {
                _ if is(b"Meta\0\0") || is(b"META\0\0") || is(b"Exif\0\0") => AppType::KodakMeta,
                _ if is(b"Stim\0") => AppType::Stim,
                _ if is(b"_JPSJPS_") => AppType::Jps,
                [0xff, 0xd8, 0xff, 0xdb, ..] => AppType::Preview(0),
                _ => return None,
            },
            0xe4 => match data {
                _ if is(b"SCALADO\0") && len >= 16 => AppType::Scalado,
                _ if is(b"Qualcomm Dual Camera Attributes") => AppType::QualcommDualCamera,
                _ if is(b"FPXR\0") => AppType::FlashPix,
                _ => return None,
            },
            0xe5 => match data {
                _ if is(b"RMETA\0") => AppType::RicohRmeta,
                _ if is(b"ssuniqueid\0") => AppType::SamsungUniqueId,
                _ => return None,
            },
            0xe6 => match data {
                _ if is(b"EPPIM\0") => AppType::Eppim,
                _ if is(b"NITF\0") => AppType::Nitf,
                _ if is(b"TDHD\x01\0\0\0") && len > 12 => AppType::HpTdhd,
                _ if is(b"GoPro\0") => AppType::GoPro,
                [b'D', b'T', b'A', b'T', 0, 0, _, b'{', ..] => AppType::DjiDtat,
                _ => return None,
            },
            0xe7 => {
                let pentax = [&b"PENTAX \0"[..], b"RICOH\0"].into_iter().find_map(|s| {
                    let order = order_mark(after(s)?)?;
                    Some(AppType::Pentax(s.len() + 2, order))
                });
                if let Some(t) = pentax {
                    t
                } else if let Some(order) = after(b"HUAWEI\0\0").and_then(order_mark) {
                    AppType::Huawei(order)
                } else if is(b"DJI-DBG\0") {
                    AppType::DjiDebug
                } else if is(b"\x1aQualcomm Camera Attributes") {
                    AppType::Qualcomm
                } else {
                    return None;
                }
            }
            0xe8 | 0xe9 if is(b"SEAL\0") => AppType::Seal,
            // my sample SPIFF has 32 bytes of data, but spec states 30
            0xe8 if is(b"SPIFF\0") && len == 32 => AppType::Spiff,
            0xe9 if is(b"Media Jukebox\0") && len > 22 => AppType::MediaJukebox,
            0xea if is(b"UNICODE\0") => AppType::PhotoStudio,
            0xea if is(b"AROT\0\0") && len >= 10 => AppType::Arot,
            0xeb if is(b"HDR_RI ") => AppType::JpegHdr,
            0xeb if is(b"JP") && len >= 16 => AppType::Jumbf,
            0xec if is(b"Ducky") => AppType::Ducky,
            0xed if has_header(data, PHOTOSHOP_HEADER) => AppType::Photoshop,
            0xed if has_header(data, OLD_PHOTOSHOP_HEADER) => AppType::OldPhotoshop,
            0xed if is(b"Adobe_CM") => AppType::AdobeCm,
            0xee if is(b"Adobe") => AppType::Adobe,
            0xef if len == 4 && quality(data).is_some() => AppType::GraphicConverter,
            _ => return None,
        })
    }
}

/// Byte order mark at the start of TIFF data.
fn order_mark(data: &[u8]) -> Option<Order> {
    data.get(..2).and_then(Order::parse)
}

fn is_tiff(data: &[u8]) -> bool {
    data.starts_with(b"II\x2a\0") || data.starts_with(b"MM\0\x2a")
}

fn has(data: &[u8], text: &[u8]) -> bool {
    data.windows(text.len()).any(|w| w == text)
}

/// Quality written by GraphicConverter: "Q 80"
fn quality(data: &[u8]) -> Option<PStr> {
    let d = data.strip_prefix(b"Q")?;
    let d = &d[d.iter().take_while(|b| is_space(**b)).count()..];
    let n = d.iter().take_while(|b| b.is_ascii_digit()).count();
    (n > 0).then(|| PStr::from(&d[..n]))
}

/// Adjust the start of a directory. If there is a base for the offsets (relative to
/// `DataPos`), `DataPos` is changed to be relative to it. By default offsets are
/// relative to the start of the file.
///
/// @perl Image::ExifTool::DirStart
fn dir_start(dir: &mut DirInfo, start: i64, base: Option<i64>) {
    dir.dir_start = Some(start);
    dir.dir_len = dir.dir_len.map(|n| n - start);
    if let Some(base) = base {
        dir.base = Some(dir.pos() + base);
        dir.data_pos = Some(-base);
    }
}

/// A segment that was read.
struct Segment {
    /// `None` for the end of the file, if that is a valid end.
    marker: Option<u8>,
    /// Data after the length word, or `None` if there is none (or it was skipped).
    data: Option<PStr>,
}

/// What to do after a segment.
#[derive(PartialEq, Eq)]
enum Flow {
    Next,
    Last,
}

/// Parts of a block of data that is spread over several segments with numbers.
#[derive(Default)]
struct Chunks {
    parts: BTreeMap<i64, Vec<u8>>,
    /// Number of parts so far, or `None` if there is nothing (more) to do.
    count: Option<i64>,
    total: Option<i64>,
}

/// Chunks of extended XMP by their offset.
#[derive(Default)]
struct ExtendedXmp {
    size: i64,
    chunks: BTreeMap<i64, PStr>,
}

/// Preview of Xiaomi cameras that is split into segments.
struct XiaomiPreview {
    size: i64,
    num: i64,
    count: i64,
}

/// State while reading a JPEG file.
struct Reader {
    raf: Raf,
    verbose: i64,
    fast: i64,
    /// Indent of messages.
    indent: String,
    dump_opts: DumpOpts,
    /// `$optionalTagTable`: these are only segments without the header of a file.
    only_segments: bool,
    /// `XiaomiMess`: APP segments at a strange place in a HEIC file.
    xiaomi: bool,
    /// Must the length of the image be calculated?
    calc_len: bool,
    /// Is the image data added to the hash?
    hashing: bool,
    hash_size: i64,
    /// Number of directories that contain this file.
    depth: usize,

    // ---- position in the file ----
    /// Segment after the current one.
    next: Option<Segment>,
    /// Position of the data of the last segment that has data.
    next_pos: i64,
    success: bool,
    /// End of the part of the file that is in the HTML dump.
    dump_end: i64,
    /// Total size of the application segments.
    app_bytes: i64,
    found_sos: bool,
    got_size: bool,

    // ---- information collected from segments ----
    /// Data of several segments that belong together.
    combined: Option<Vec<u8>>,
    /// Position of the first of these.
    first_pos: i64,
    /// Headers between them.
    skip: Vec<Sv>,
    icc: Chunks,
    flir: Chunks,
    extended_xmp: BTreeMap<PStr, ExtendedXmp>,
    jumbf: BTreeMap<PStr, Vec<Option<PStr>>>,
    preview: Option<Vec<u8>>,
    scalado: Option<Vec<u8>>,
    xmth: Option<XiaomiPreview>,
    dqt: [Option<PStr>; 4],
    /// Sampling factors of all components (hex).
    sub_sampling: Option<String>,

    // ---- what follows the image ----
    /// Must the trailer be read?
    want_trailer: bool,
    trailer: Option<DirInfo>,
}

impl ExifTool {
    /// `$self->ProcessJPEG($dirInfo, $table)`: read a JPEG file, or only a list of
    /// segments if a table is given. Returns 0 if this isn't a valid JPEG file.
    ///
    /// @perl Image::ExifTool::ProcessJPEG
    pub fn process_jpeg(&mut self, dir: &mut DirInfo, optional: Option<Table>) -> i64 {
        let verbose = self.verbose();
        let fast = self.options.fast_scan.to_int();
        let xiaomi = dir.flag("XiaomiMess");
        let raf = match &dir.raf {
            Some(r) => r.clone(),
            None => {
                let (data, start) = (dir.data(), dir.start());
                let size = data.len() as i64 - start;
                let raf = Raf::from_data(data);
                raf.seek(start, 0);
                self.verbose_dir("JPEG", None, Some(size));
                raf
            }
        };
        // use hash object if it exists and we are the top-level JPEG or JP2
        let top = (self.file_type == "JPEG" || self.file_type == "JP2") && !self.doc_num.truthy();
        // check to be sure this is a valid JPG (or J2C, or EXV) file
        let mut only_segments = optional.is_some();
        let mut head = raf.read(2);
        if matches!(head[..], [0xff, 0xd8 | 0x4f | 0x01]) {
            only_segments = false;
        } else if only_segments {
            if matches!(head[..], [0xff, 0xe0..=0xef]) {
                if !raf.seek(-2, 1) {
                    self.error("Seek error");
                    return 1;
                }
            } else {
                if !xiaomi || head != "\0\0" {
                    return 0;
                }
                head = raf.read(2);
                if head != "\0\x0a" {
                    return 0;
                }
                only_segments = false; // (standard JPEG APP segments)
            }
        }
        let is_exv = head == b"\xff\x01";
        if is_exv {
            if raf.read(5) != "Exiv2" {
                return 0;
            }
            self.file_type = "EXV".into();
        }
        let embedded = self.doc_num.truthy() && self.options.extract_embedded.truthy();
        if !self.raw_value("FileType").truthy() || embedded {
            self.set_file_type(); // set FileType tag
            if fast > 2 {
                return 1; // don't process file when FastScan > 2
            }
            self.low_priority_dir.insert("IFD1".into()); // lower priority of IFD1 tags
        }
        if self.options.fast_scan.truthy() {
            raf.set_no_buffer(true); // disable buffering in FastScan mode
        }
        let mut dump_end = 0;
        if self.is_dump() && !only_segments {
            dump_end = raf.tell();
            let (n, name, marker) = if is_exv { (7, "EXV", "TEM") } else { (2, "JPEG", "SOI") };
            let pos = dump_end - n;
            if pos != 0 {
                self.hdump(0, pos, "[unknown header]", None, 0, None);
            }
            self.hdump(pos, n, &format!("{name} header"), Some(&format!("{marker} Marker")), 0, None);
        }
        let mut reader = Reader {
            raf,
            verbose,
            fast,
            indent: self.indent.strip_suffix("  ").unwrap_or(&self.indent).to_string(),
            dump_opts: DumpOpts {
                prefix: self.indent.clone(),
                max_len: if verbose < 4 { 128 } else { 0 },
                ..DumpOpts::default()
            },
            only_segments,
            xiaomi,
            calc_len: self.is_requested("jpegimagelength") || self.options.request_all.to_int() > 2,
            hashing: top && self.image_hash.is_some(),
            hash_size: 0,
            depth: self.path.len(),
            next: None,
            next_pos: 0,
            success: false,
            dump_end,
            app_bytes: 0,
            found_sos: false,
            got_size: false,
            combined: None,
            first_pos: 0,
            skip: Vec::new(),
            icc: Chunks::default(),
            flir: Chunks::default(),
            extended_xmp: BTreeMap::new(),
            jumbf: BTreeMap::new(),
            preview: None,
            scalado: None,
            xmth: None,
            dqt: Default::default(),
            sub_sampling: None,
            want_trailer: false,
            trailer: None,
        };
        reader.read_segments(self);
        reader.finish(self);
        1
    }
}

impl Reader {
    /// Process all segments. This stops at the start of the image data, unless
    /// something from the end of the file is needed.
    fn read_segments(&mut self, et: &mut ExifTool) {
        loop {
            // set marker and data for current segment
            let current = self.next.take();
            let pos = self.next_pos;
            if current.as_ref().is_some_and(|s| s.marker.is_none()) {
                return;
            }
            let marker = current.as_ref().and_then(|s| s.marker);
            // read ahead to the next segment unless we have reached EOI, SOS or SOD
            let mut skipped = 0;
            let stop = match marker {
                Some(EOI | SOD) => true,
                Some(SOS) => !self.want_trailer && !self.hashing,
                _ => false,
            };
            if !stop {
                match self.read_ahead(et, marker) {
                    Some(n) => skipped = n,
                    None => return,
                }
            }
            // read second segment too if this was the first
            let (Some(marker), Some(segment)) = (marker, current) else { continue };
            // set some useful variables for the current segment
            let name = jpeg_marker_name(marker);
            self.set_path(et, name.clone());
            // issue warning if we skipped some garbage
            if skipped != 0 && !self.found_sos && marker != SOS {
                et.warn_minor(format!("Skipped unknown {skipped} bytes after JPEG {name} segment"), 1);
                if et.is_dump() {
                    let start = self.next_pos - 4 - skipped;
                    et.hdump(start, skipped, &format!("[unknown {skipped} bytes]"), None, 0x08, None);
                    self.dump_end = self.next_pos - 4;
                }
            }
            // parse the current segment
            let flow = match (marker, segment.data) {
                (EOI, _) => self.end_of_image(et),
                (SOS, _) => self.start_of_scan(et),
                (SOD, _) => self.start_of_data(et),
                (_, Some(data)) if is_sof(marker) => {
                    self.start_of_frame(et, marker, &data, pos);
                    Flow::Next
                }
                (_, Some(data)) => {
                    self.segment(et, marker, data, pos);
                    Flow::Next
                }
                // handle other stand-alone markers and segments we skipped over
                _ => {
                    if self.verbose != 0 && marker != 0 && (self.verbose >= 4 || !is_restart(marker)) {
                        self.print(et, format!("JPEG {name}\n"));
                    }
                    Flow::Next
                }
            };
            if flow == Flow::Last {
                return;
            }
        }
    }

    /// Read the segment after the current one. Returns the number of unknown bytes in
    /// between, or `None` if reading must stop here.
    fn read_ahead(&mut self, et: &mut ExifTool, marker: Option<u8>) -> Option<i64> {
        let Some(found) = next_marker(&self.raf) else {
            if marker.is_none() || !(self.only_segments || self.xiaomi) {
                return None;
            }
            self.next = Some(Segment { marker: None, data: None });
            self.success = true;
            return Some(0);
        };
        let before = found.before.slice(..found.before.len() - 1);
        let mut skipped = before.len() as i64 + found.padding;
        // ignore any extra junk between segments in the Xiaomi mess
        if self.xiaomi && (matches!(found.marker, None | Some(0)) || marker.unwrap_or(0) == 0) {
            skipped = 0;
        }
        let Some(next) = found.marker else {
            if !self.xiaomi {
                return None;
            }
            self.next = Some(Segment { marker: None, data: None });
            self.success = true;
            return Some(skipped);
        };
        let mut data = None;
        // read segment data if it exists
        match marker_len_bytes(next) {
            2 => {
                let len = i64::from(u16::from_be_bytes(self.raf.read_exact(2)?[..].try_into().ok()?));
                if len < 2 {
                    return None;
                }
                self.next_pos = self.raf.tell();
                data = Some(self.raf.read_exact(len - 2)?);
            }
            4 => {
                // handle J2C extensions with 4-byte length word
                let len = i64::from(u32::from_be_bytes(self.raf.read_exact(4)?[..].try_into().ok()?));
                if len < 4 {
                    return None;
                }
                self.next_pos = self.raf.tell();
                if !self.raf.seek(len - 4, 1) {
                    return None;
                }
            }
            _ => {
                if let (true, Some(m)) = (self.hashing, marker.filter(|m| matches!(m, 0 | &SOS) || is_restart(*m))) {
                    // calculate hash for image data (includes leading ff d9 but not trailing ff da)
                    if let Some(h) = &mut et.image_hash {
                        h.add(&[0xff, m]);
                        h.add(&before);
                        h.add(&vec![0xff; found.padding as usize]);
                    }
                    self.hash_size += skipped + 2;
                }
            }
        }
        self.next = Some(Segment { marker: Some(next), data });
        Some(skipped)
    }

    fn set_path(&self, et: &mut ExifTool, name: PStr) {
        et.path.truncate(self.depth);
        et.path.push(name);
    }

    fn print(&self, et: &ExifTool, text: String) {
        outf!(et.options.text_out, "{}{text}", self.indent);
    }

    /// Name and size of a segment in verbose output.
    fn print_segment(&self, et: &ExifTool, name: &PStr, data: &PStr, pos: i64, max_len: i64) {
        self.print(et, format!("JPEG {name} ({} bytes):\n", data.len()));
        if self.verbose > 2 {
            let opts = DumpOpts { addr: Some(pos), max_len, ..self.dump_opts.clone() };
            hex_dump(data, &opts, &et.options.text_out);
        }
    }

    /// SOF: size of the image.
    fn start_of_frame(&mut self, et: &mut ExifTool, marker: u8, data: &PStr, pos: i64) {
        let name = jpeg_marker_name(marker);
        let len = data.len() as i64;
        if self.verbose != 0 {
            self.print_segment(et, &name, data, pos, self.dump_opts.max_len);
        } else if et.is_dump() {
            et.hdump(pos - 4, len + 4, &format!("[JPEG {name}]"), None, 0x08, None);
            self.dump_end = pos + len;
        }
        if len < 6 || self.got_size {
            return;
        }
        self.got_size = true; // (ignore subsequent SOF segments in probably corrupted JPEG)
        // extract some useful information
        let sof = table("JPEG::SOF");
        let v = unpack("Cn2C", data);
        let at = |i: usize| v.get(i).cloned().unwrap_or_default();
        et.handle_tag(sof, "ImageWidth", at(2));
        et.handle_tag(sof, "ImageHeight", at(1));
        et.handle_tag(sof, "EncodingProcess", i64::from(marker) - 0xc0);
        et.handle_tag(sof, "BitsPerSample", at(0));
        et.handle_tag(sof, "ColorComponents", at(3));
        if at(3).to_int() != 3 || len < 15 {
            return;
        }
        // loop through all components to determine sampling frequency
        let factors: Vec<i64> = (0..3).map(|i| get8u(data, 7 + 3 * i)).collect();
        self.sub_sampling = Some(factors.iter().map(|f| format!("{f:02x}")).collect());
        // isolate horizontal and vertical components
        let ratio = |part: fn(i64) -> i64| {
            let f = || factors.iter().map(|f| part(*f));
            let (min, max) = (f().min()?, f().max()?);
            (min != 0).then(|| fmt_num(max as f64 / min as f64))
        };
        if let (Some(h), Some(v)) = (ratio(|f| f >> 4), ratio(|f| f & 0x0f)) {
            et.handle_tag(sof, "YCbCrSubSampling", format!("{h} {v}"));
        }
    }

    // ---- end of the image --------------------------------------------------------

    /// EOI: read what follows the image.
    fn end_of_image(&mut self, et: &mut ExifTool) -> Flow {
        et.path.pop();
        if self.verbose != 0 {
            self.print(et, "JPEG EOI\n".into());
        }
        let pos = self.raf.tell();
        if !et.doc_num.truthy() {
            et.set("TrailerStart", pos);
        }
        if et.is_dump() && self.dump_end != 0 {
            et.hdump(self.dump_end, pos - 2 - self.dump_end, "[JPEG Image Data]", None, 0x08, None);
            et.hdump(pos - 2, 2, "JPEG EOI", None, 0, None);
            self.dump_end = 0;
        }
        if self.found_sos || et.file_type == "EXV" {
            self.success = true;
        } else if self.xiaomi {
            self.success = true;
            return Flow::Next; // continue parsing APP segments after EOI (crazy I know!)
        } else {
            et.warn("Missing JPEG SOS");
        }
        if et.is_requested("trailer") {
            // read entire trailer into memory
            if self.raf.seek(0, 2) {
                let len = self.raf.tell() - pos;
                if len != 0 {
                    self.raf.seek(pos, 0);
                    if let Some(d) = self.raf.read_exact(len) {
                        et.found_tag("Trailer", Sv::bin(d));
                    }
                    self.raf.seek(pos, 0);
                }
            } else {
                et.warn("Error seeking in file");
            }
        }
        // we are here because we are looking for trailer information
        if self.want_trailer {
            let start = et.get("PreviewImageStart");
            if start.truthy() || et.options.extract_embedded.truthy() {
                self.find_preview(et, &start, pos);
                self.raf.seek(pos, 0);
            }
        }
        // process trailer now or finish processing trailers
        // and scan for AFCP if necessary
        let mut from_end = 0;
        if let Some(mut trailer) = self.trailer.take() {
            trailer.set("ScanForTrailer", 1); // scan now if necessary
            et.process_trailers(&mut trailer);
            // save offset from end of file to start of first trailer
            from_end = trailer.offset.unwrap_or(0);
        }
        if let Some(leica) = &mut et.w.leica_trailer {
            self.raf.seek(0, 2);
            leica.trail_pos = Some(pos);
            leica.trail_len = Some(self.raf.tell() - pos - from_end);
            panasonic::process_leica_trailer(et, None);
        }
        // finally, dump remaining information in JPEG trailer
        if self.verbose != 0 || et.is_dump() {
            let mut end = et.int("LeicaTrailerPos");
            if end == 0 {
                self.raf.seek(0, 2);
                end = self.raf.tell() - from_end;
            }
            if end > pos {
                let mut dir = DirInfo::from_raf(&self.raf);
                dir.data_pos = Some(pos);
                dir.dir_len = Some(end - pos);
                et.dump_unknown_trailer(dir);
            }
        }
        if self.calc_len {
            et.found_tag("JPEGImageLength", pos - self.app_bytes);
        }
        Flow::Last // all done parsing file
    }

    /// Look for a preview image or video in the trailer.
    fn find_preview(&self, et: &mut ExifTool, start: &Sv, pos: i64) {
        // most previews start right after the JPEG EOI, but the Olympus E-20
        // preview is 508 bytes into the trailer, the K-M Maxxum 7D preview is
        // 979 bytes in, and Sony previews can start up to 32 kB into the trailer.
        // (and Minolta and Sony previews can have a random first byte...)
        let make = et.str("Make").to_ascii_lowercase();
        let is_sony = has(&make, b"sony");
        let data = self.raf.read(if is_sony { 65536 } else { 1024 });
        if data.is_empty() {
            return;
        }
        if data.get(4..8) == Some(b"ftyp") {
            if !self.raf.seek(0, 2) {
                et.warn("Error seeking to end of file");
                return;
            }
            let len = self.raf.tell() - pos;
            let val = if et.options.binary.truthy() {
                self.raf.seek(pos, 0);
                self.raf.read_exact(len)
            } else {
                Some(format!("Binary data {len} bytes").into())
            };
            match val {
                Some(v) => {
                    et.found_tag("EmbeddedVideo", Sv::bin(v));
                }
                None => {
                    et.warn("Error reading trailer");
                }
            }
            return;
        }
        let jpeg = |w: &[u8]| matches!(w, [0xff, 0xd8, 0xff, b] if *b != b'\n');
        // (with a random first byte)
        let other = |w: &[u8]| matches!(w, [b, 0xd8, 0xff, 0xdb] if *b != b'\n');
        let mut at = data.windows(4).position(jpeg);
        if at.is_none() && (is_sony || has(&make, b"minolta")) {
            at = data.windows(4).position(other);
        }
        let Some(at) = at else { return };
        // adjust PreviewImageStart to this location
        let actual = pos + at as i64;
        if start.truthy() {
            if !start.str_eq(actual.to_string()) && self.verbose > 1 {
                self.print(et, format!("(Fixed PreviewImage location: {} -> {actual})\n", start.to_text()));
            }
            // update preview image offsets
            if et.raw_value("PreviewImageStart").truthy() {
                et.value.insert("PreviewImageStart".into(), actual.into());
            }
            et.set("PreviewImageStart", actual);
        }
        // load preview now if we tried and failed earlier
        let len = et.int("PreviewImageLength");
        if et.flag("PreviewError") && len != 0 && self.raf.seek(actual, 0) {
            let image = self.raf.read(len);
            if !image.is_empty() {
                et.found_tag("PreviewImage", image);
                et.delete("PreviewError");
            }
        }
    }

    /// SOS: all done with meta information unless we have a trailer.
    fn start_of_scan(&mut self, et: &mut ExifTool) -> Flow {
        et.path.pop();
        self.found_sos = true;
        if self.verbose != 0 {
            self.print(et, "JPEG SOS\n".into());
        }
        // process extended XMP now if it existed
        // (must do this before trailers because XMP is required to process Google trailer)
        self.process_extended_xmp(et);
        if self.fast == 0 {
            self.trailer = et.identify_trailer(&self.raf, 0);
            // process trailer now unless we are doing verbose dump
            if let (Some(trailer), true) = (&mut self.trailer, self.verbose < 3 && !et.is_dump()) {
                // process trailers (keep trailer to finish processing later
                // only if we can't finish without scanning from JPEG EOF)
                if et.process_trailers(trailer) != 0 {
                    self.trailer = None;
                }
            }
            let preview = et.int("PreviewImageStart");
            if self.want_trailer && preview != 0 {
                // seek ahead and validate preview image
                let pos = self.raf.tell();
                if self.raf.seek(preview, 0) {
                    let d = self.raf.read(4);
                    if matches!(d[..], [b, 0xd8, 0xff, 0xc4 | 0xdb | 0xe0..=0xef] if b != b'\n') {
                        self.want_trailer = false;
                    }
                }
                if !self.raf.seek(pos, 0) {
                    return Flow::Last;
                }
            }
            // seek ahead and process Leica trailer
            if et.w.leica_trailer.is_some() {
                panasonic::process_leica_trailer(et, None);
                self.want_trailer |= et.w.leica_trailer.is_some();
            } else if et.options.extract_embedded.truthy()
                || (et.raw_value("HiddenDataOffset").truthy()
                    && et.raw_value("HiddenDataLength").truthy()
                    && (et.options.validate.truthy() || et.is_requested("hiddendata")))
            {
                self.want_trailer = true;
            }
            if self.trailer.is_some() || self.want_trailer || self.verbose > 2 || et.is_dump() {
                return Flow::Next;
            }
        }
        // must scan to EOI if Validate or JpegCompressionFactor used
        if et.options.validate.truthy() || self.calc_len || et.is_requested("trailer") || self.hashing {
            return Flow::Next;
        }
        // nothing interesting to parse after start of scan (SOS)
        self.success = true;
        Flow::Last // all done parsing file
    }

    /// Put the extended XMP together from its chunks and process it.
    fn process_extended_xmp(&mut self, et: &mut ExifTool) {
        if self.extended_xmp.is_empty() {
            return;
        }
        // GUID indicated by the last main XMP segment
        let good_guid = et.raw_value("HasExtendedXMP").defined().filter(Sv::truthy).map(|v| v.to_pstr());
        let good_guid = good_guid.unwrap_or_default();
        // GUID of the extended XMP that we will process ('2' for all)
        let mut read_guid = et.options.extended_xmp.to_pstr();
        if read_guid == "1" {
            read_guid = good_guid.clone();
        }
        for (guid, xmp) in std::mem::take(&mut self.extended_xmp) {
            // make sure we have all chunks, and create a list of sorted offsets
            let mut data = Vec::new();
            while (data.len() as i64) < xmp.size {
                match xmp.chunks.get(&(data.len() as i64)) {
                    Some(d) => data.extend_from_slice(d),
                    None => break,
                }
            }
            if data.len() as i64 != xmp.size {
                et.warn(pcat!["Incomplete extended XMP (GUID ", guid, ")"]);
                self.extended_xmp.insert(guid, xmp);
                continue;
            }
            let other = if guid == good_guid { "" } else { "non-" };
            if guid == read_guid || read_guid == "2" {
                let mut dir = DirInfo {
                    data_pt: Some(data.into()),
                    parent: Some("APP1".into()),
                    ..DirInfo::default()
                }
                .with("IsExtended", 1);
                self.set_path(et, "APP1".into());
                et.process_directory(&mut dir, table("XMP::Main"));
                et.path.pop();
                if !other.is_empty() {
                    et.warn(pcat!["Reading ", other, "standard extended XMP (GUID ", guid, ")"]);
                }
            } else {
                et.warn(pcat!["Ignored ", other, "standard extended XMP (GUID ", guid, ")"]);
            }
        }
    }

    /// SOD: start of the data in a J2C image.
    fn start_of_data(&mut self, et: &mut ExifTool) -> Flow {
        et.path.pop();
        if self.verbose != 0 {
            self.print(et, "JPEG SOD\n".into());
        }
        self.success = true;
        if self.hashing && et.file_type == "JP2" {
            let pos = self.raf.tell();
            et.image_data_hash(&self.raf, None, Some("SOD"), false);
            self.raf.seek(pos, 0);
        }
        if self.verbose > 2 || et.is_dump() {
            return Flow::Next;
        }
        Flow::Last // all done parsing file
    }

    /// Things that can only be done after everything was read.
    fn finish(&mut self, et: &mut ExifTool) {
        // print verbose hash message if necessary
        if self.hash_size != 0 && self.verbose != 0 {
            self.print(et, format!("(ImageDataHash: {} bytes of JPEG image data)\n", self.hash_size));
        }
        // calculate JPEGDigest if requested
        if self.dqt.iter().any(Option::is_some) {
            jpeg_digest::calculate(et, &self.dqt, self.sub_sampling.as_deref());
        }
        // issue necessary warnings
        if !self.jumbf.is_empty() {
            et.warn("Invalid JUMBF size or missing JUMBF chunk");
        }
        if self.icc.count.is_some() {
            et.warn_minor("Incomplete ICC_Profile record", 1);
        }
        if self.flir.count.is_some() {
            et.warn_minor("Incomplete FLIR record", 1);
        }
        if et.flag("PreviewError") {
            et.warn_minor("Error reading PreviewImage", 1);
        }
        if !self.success {
            et.warn("JPEG format error");
        }
        et.path.truncate(self.depth);
    }
}

fn process_jpeg_sub(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    et.process_jpeg(dir, Some(table).filter(|t| !t.is_none()))
}

crate::subs! { "Image::ExifTool" =>
    Process ProcessJPEG = process_jpeg_sub;
    // @perl Image::ExifTool::ProcessEXV
    Process ProcessEXV = process_jpeg_sub;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_names() {
        let name = |m| jpeg_marker_name(m).to_text().into_owned();
        let expected = [
            (0x00, "NULL"),
            (0x02, "marker 0x02"),
            (0x4f, "marker 0x4f"),
            (0xc0, "SOF0"),
            (0xc2, "SOF2"),
            (0xc4, "DHT"),
            (0xcf, "SOF15"),
            (0xd7, "RST7"),
            (0xda, "SOS"),
            (0xe1, "APP1"),
            (0xef, "APP15"),
            (0xf7, "JPG7"),
            (0xfe, "COM"),
        ];
        for (m, n) in expected {
            assert_eq!(name(m), n);
        }
    }

    #[test]
    fn markers_in_data() {
        let raf = Raf::from_data(&b"\xff\xd8junk\xff\xff\xff\xe1\0\x04ab\xff"[..]);
        let f = next_marker(&raf).unwrap();
        assert_eq!((f.before, f.padding, f.marker), (PStr::from(b"\xff"), 0, Some(0xd8)));
        let f = next_marker(&raf).unwrap();
        assert_eq!((f.before, f.padding, f.marker), (PStr::from(b"junk\xff"), 2, Some(0xe1)));
        assert_eq!(raf.read(4), "\0\x04ab");
        let f = next_marker(&raf).unwrap();
        assert_eq!((f.padding, f.marker), (0, None));
        assert!(next_marker(&raf).is_none());
    }

    #[test]
    fn segment_types() {
        let id = |m, d: &[u8]| AppType::identify(m, d);
        assert_eq!(id(0xe0, b"JFIF\0\x01\x02"), Some(AppType::Jfif));
        assert_eq!(id(0xe0, b"JFXX\0\x13"), Some(AppType::Jfxx(0x13)));
        assert_eq!(id(0xe0, b"JFXX\0\x12"), None);
        assert_eq!(id(0xe0, b"II\x1a\0\0\0HEAPJPGM"), Some(AppType::Ciff));
        assert_eq!(id(0xe1, b"Exif\0\0II"), Some(AppType::Exif(0)));
        assert_eq!(id(0xe1, b"exif\0"), None);
        assert_eq!(id(0xe1, b"\xff\xe1\x01\x02EXIF\0\0"), Some(AppType::Exif(4)));
        assert_eq!(id(0xe1, XMP_HEADER), Some(AppType::Xmp));
        assert_eq!(id(0xe1, EXTENDED_XMP_HEADER), Some(AppType::ExtendedXmp));
        assert_eq!(id(0xe1, b"  <?xpacket begin"), Some(AppType::Xmp));
        assert_eq!(id(0xe2, b"BGTH\xff\xd8\xff\xe1"), Some(AppType::Preview(4)));
        assert_eq!(id(0xe2, b"\0\0\0\0IJPEG\0"), Some(AppType::InfiRayVersion));
        assert_eq!(id(0xe7, b"PENTAX \0MM"), Some(AppType::Pentax(10, Order::Big)));
        assert_eq!(id(0xe8, b"SEAL\0"), Some(AppType::Seal));
        assert_eq!(id(0xed, b"Photoshop 3.0\0"), Some(AppType::Photoshop));
        assert_eq!(id(0xef, b"Q 80"), Some(AppType::GraphicConverter));
        assert_eq!(id(0xef, b"Q 80 "), None);
    }
}
