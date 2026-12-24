// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that can only be made on purpose: directories that are nested thousands of times or contain
//! themselves, numbers of items that can't be true, and thousands of small items. Reading and writing
//! them must not crash, take long or need much memory. Random damage never leads
//! to such files.
//!
//! Each file is read in a thread with the stack that threads have by default (2 MB). What is found
//! is compared with the results of ExifTool where it can read the file. The environment variable
//! `EXIFX_EXTREME` gives a directory for the files, so that ExifTool can read them. (Limit its memory:
//! it needs many gigabytes for some of them.)

#[path = "common/memory.rs"]
mod memory;

use exifx::engine::out::OutFile;
use exifx::write::writer::{Dest, SetOpts};
use exifx::{ExifTool, Raf};
use std::io::Write;
use std::path::Path;
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

#[global_allocator]
static ALLOCATOR: memory::Limited = memory::Limited;

/// Longest time for one file.
const TIME_LIMIT: Duration = Duration::from_secs(20);

/// Time after which the test doesn't wait any longer.
const GIVE_UP: Duration = Duration::from_secs(200);

/// Show the progress at once, and not only if the test fails.
fn show(text: String) {
    let _ = std::io::stderr().write_all((text + "\n").as_bytes());
}

/// The time that this process has used so far. (On Unix this is the time of the processor, so the tests
/// don't fail if other programs keep the computer busy.)
fn used_time() -> Duration {
    #[cfg(unix)]
    {
        let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: the pointer is valid
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) };
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    }
    #[cfg(not(unix))]
    {
        static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
        START.elapsed()
    }
}

fn be16(n: usize) -> [u8; 2] {
    (n as u16).to_be_bytes()
}

fn be32(n: usize) -> [u8; 4] {
    (n as u32).to_be_bytes()
}

fn le32(n: usize) -> [u8; 4] {
    (n as u32).to_le_bytes()
}

/// TIFF file with these bytes after the header.
fn tiff(body: &[u8]) -> Vec<u8> {
    [b"II*\0\x08\0\0\0", body].concat()
}

/// Entry of an IFD.
fn entry(tag: u16, format: u16, count: usize, value: usize) -> Vec<u8> {
    [&tag.to_le_bytes()[..], &format.to_le_bytes(), &le32(count), &le32(value)].concat()
}

/// IFD with these entries.
fn ifd(entries: &[u8], next: usize) -> Vec<u8> {
    [&((entries.len() / 12) as u16).to_le_bytes()[..], entries, &le32(next)].concat()
}

/// Atom of a QuickTime file, or box of a JPEG 2000 file.
fn atom(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [&be32(data.len() + 8)[..], kind, data].concat()
}

/// An atom that contains one of the same kind, and so on.
fn nested(kind: &[u8; 4], n: usize) -> Vec<u8> {
    (0..n).flat_map(|i| [be32(8 * (n - i)), *kind].concat()).collect()
}

fn movie(data: &[u8]) -> Vec<u8> {
    [atom(b"ftyp", b"isom\0\0\0\0isom"), atom(b"moov", data)].concat()
}

/// Segment of a JPEG image.
fn segment(marker: u8, data: &[u8]) -> Vec<u8> {
    [&[0xff, marker][..], &be16(data.len() + 2), data].concat()
}

fn jpeg(segments: &[u8]) -> Vec<u8> {
    [b"\xff\xd8", segments, b"\xff\xda\0\x08\x01\x01\0\0\x3f\0\xff\xd9"].concat()
}

/// JPEG image with JUMBF boxes that describe themselves as CBOR, and contain this.
fn jpeg_with_cbor(data: &[u8]) -> Vec<u8> {
    let id = b"cbor\0\x11\0\x10\x80\0\0\xaa\0\x38\x9b\x71\x03a\0";
    let boxes = atom(b"jumb", &[atom(b"jumd", id), atom(b"cbor", data)].concat());
    jpeg(&segment(0xeb, &[b"JP\0\x01\0\0\0\x01", &boxes[..]].concat()))
}

/// Binary PLIST with these objects, which refer to each other with four bytes.
fn plist(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"bplist00".to_vec();
    let mut table = Vec::new();
    for o in objects {
        table.extend(be32(out.len()));
        out.extend(o);
    }
    let start = out.len();
    out.extend(table);
    out.extend(b"\0\0\0\0\0\0\x04\x04\0\0\0\0");
    out.extend(be32(objects.len()));
    out.extend([0; 12]);
    out.extend(be32(start));
    out
}

/// Array of a binary PLIST.
fn array(items: &[usize]) -> Vec<u8> {
    let items = items.iter().flat_map(|i| be32(*i));
    std::iter::once(0xa0 | (items.clone().count() / 4) as u8).chain(items).collect()
}

/// PDF file with these objects. The first one is the catalog, the second one the document
/// information.
fn pdf(objects: &[&[u8]]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut table = String::from("0000000000 65535 f \n");
    for (i, o) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes().chain(o.iter().copied()).chain(*b"\nendobj\n"));
    }
    let (start, n) = (out.len(), objects.len() + 1);
    out.extend(format!("xref\n0 {n}\n{table}trailer\n<< /Size {n} /Root 1 0 R /Info 2 0 R >>\n").bytes());
    out.extend(format!("startxref\n{start}\n%%EOF\n").bytes());
    out
}

const CATALOG: &[u8] = b"<< /Type /Catalog /Pages 3 0 R >>";
const NO_PAGES: &[u8] = b"<< /Type /Pages /Count 1 /Kids [] >>";

fn xmp(attributes: &str, content: &str) -> Vec<u8> {
    let head = "<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>";
    let spaces = "xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:a='http://a/'";
    let end = "</rdf:Description></rdf:RDF></x:xmpmeta>";
    format!("{head}<rdf:Description {spaces}{attributes}>{content}{end}").into()
}

fn png(chunks: &[u8]) -> Vec<u8> {
    let header = chunk(b"IHDR", b"\0\0\0\x01\0\0\0\x01\x08\0\0\0\0");
    [b"\x89PNG\r\n\x1a\n", &header[..], chunks, &chunk(b"IEND", b"")].concat()
}

/// Chunk of a PNG image. (The checksums are only verified when writing.)
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [&be32(data.len())[..], kind, data, &[0; 4]].concat()
}

/// Read a file with all options that find more. Returns the number of tags, and the values of all
/// tags with the given name.
fn read(data: Vec<u8>, tag: &'static str) -> (usize, Vec<String>) {
    let mut et = ExifTool::new();
    for (name, value) in [("Unknown", 1), ("ExtractEmbedded", 3), ("Struct", 1), ("Duplicates", 1), ("Binary", 1)] {
        et.set_option(name, value);
    }
    et.extract_file(Raf::from_data(data), &[]);
    let keys = et.all_keys();
    let is_wanted = |k: &&exifx::Str| k.split(|c| *c == b' ').next() == Some(tag.as_bytes());
    let values = keys.iter().filter(is_wanted).map(|k| et.raw_value(k).to_str().to_text().into_owned());
    let values = values.collect();
    et.get_info(); // (this converts all values)
    (keys.len(), values)
}

/// Write two tags. Whether this is possible depends on the file.
fn write(data: Vec<u8>) {
    let mut et = ExifTool::new();
    et.set_option("IgnoreMinorErrors", 1);
    for tag in ["Artist", "XMP:Title"] {
        et.set_new_value(tag, "me", &SetOpts::default());
    }
    let result = et.write_info(Some(Raf::from_data(data).into()), Dest::Out(OutFile::mem()), None);
    let error = et.value.get(&b"Error"[..]).map(|e| e.to_str());
    show(format!("    written: {result} {}", error.unwrap_or_default()));
}

/// Only one file at a time, since the limit of memory is for the whole process.
static TURN: Mutex<()> = Mutex::new(());

/// Read and write a file. `tag` is the name of a tag that must be found with these values; there may be more
/// after them.
fn check(name: &str, data: Vec<u8>, tag: &'static str, expected: &[&str]) {
    if let Some(dir) = std::env::var_os("EXIFX_EXTREME") {
        std::fs::write(Path::new(&dir).join(name.replace(' ', "_")), &data).expect("a file for ExifTool");
    }
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    show(format!("{name}: {} bytes", data.len()));
    memory::start();
    let started = used_time();
    let (sender, receiver) = mpsc::channel();
    let thread = std::thread::Builder::new().stack_size(2 << 20).spawn(move || {
        let found = read(data.clone(), tag);
        write(data);
        let _ = sender.send(found);
    });
    drop(thread.expect("a new thread"));
    let (count, values) = receiver.recv_timeout(GIVE_UP).unwrap_or_else(|e| panic!("{name}: {e}"));
    let time = used_time() - started;
    show(format!("    {count} tags in {time:?}, {} times {tag}: {:?}", values.len(), &values[..values.len().min(3)]));
    assert!(time < TIME_LIMIT, "{name} takes {time:?}");
    let first: Vec<&str> = values.iter().take(expected.len()).map(String::as_str).collect();
    assert_eq!(first, expected, "{name}");
}

#[test]
fn tiff_files() {
    let too_deep = "Nesting too deep (directory ignored)";
    let n = 50_000;
    check("IFD in itself", tiff(&ifd(&entry(0x14a, 4, 1, 8), 8)), "Warning", &[
        "SubIFD pointer references previous SubIFD directory",
        "Ignored bad IFD linked from SubIFD",
        "IFD1 pointer references previous SubIFD directory",
    ]);
    let sub_ifds = |n: usize| -> Vec<u8> {
        let nested = (1..=n).flat_map(|i| ifd(&entry(0x14a, 4, 1, 8 + 18 * i), 0));
        tiff(&nested.chain(ifd(&entry(0x100, 3, 1, 7), 0)).collect::<Vec<u8>>())
    };
    check("SubIFDs in SubIFDs", sub_ifds(50), "ImageWidth", &["7"]);
    check("many SubIFDs in SubIFDs", sub_ifds(n), "Warning", &[too_deep]);
    let chain: Vec<u8> = (1..=10_000).flat_map(|i| ifd(&entry(0x100, 3, 1, i), 8 + 18 * i)).collect();
    check("chain of IFDs", tiff(&[&chain[..], &ifd(&[], 0)].concat()), "ImageWidth", &["1", "2"]);
    let entries: Vec<u8> = (0..65535).flat_map(|i| entry(i, 3, 1, 1)).collect();
    check("all possible entries", tiff(&ifd(&entries, 0)), "ImageWidth", &["1"]);
    let huge = [entry(0x10f, 2, 0x7fff_ffff, 8), entry(0x111, 4, 0x3fff_ffff, 8), entry(0x927c, 7, 0xffff_ffff, 8)];
    check("large counts", tiff(&ifd(&huge.concat(), 0)), "Warning", &[]);
}

#[test]
fn quicktime_files() {
    for kind in [b"moov", b"trak", b"udta", b"meta", b"mdia", b"ilst", b"moof", b"traf", b"jumb"] {
        let name = format!("atoms in atoms {}", String::from_utf8_lossy(kind));
        check(&name, movie(&nested(kind, 50_000)), "FileType", &["MP4"]);
    }
    check("small atoms", movie(&atom(b"free", b"").repeat(100_000)), "FileType", &["MP4"]);
    check("many tracks", movie(&atom(b"trak", &atom(b"tkhd", &[0; 84])).repeat(10_000)), "TrackID", &["0", "0"]);
    // a track with timed metadata that has a lot of samples without data
    let track = |samples: usize| {
        let table = |kind: &[u8; 4], values: &[usize]| {
            atom(kind, &[0].iter().chain(values).flat_map(|n| be32(*n)).collect::<Vec<u8>>())
        };
        let kind = atom(b"hdlr", b"\0\0\0\0\0\0\0\0meta\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let format = atom(b"stsd", &[&be32(0)[..], &be32(1), &be32(24), b"mebx", &[0; 16]].concat());
        let sizes = [table(b"stsz", &[1, samples]), table(b"stsc", &[1, 1, samples, 1]), table(b"stco", &[1, 8])];
        let samples = atom(b"stbl", &[&format[..], &sizes.concat(), &table(b"stts", &[1, samples, 1])].concat());
        movie(&atom(b"trak", &atom(b"mdia", &[kind, atom(b"minf", &samples)].concat())))
    };
    check("a million samples", track(1_000_000), "FileType", &["MP4"]);
    check("two billion samples", track(0x7fff_ffff), "FileType", &["MP4"]);
    // the code for these records doesn't check their length
    let telemetry = atom(b"prrt", &[0; 16]);
    check("records without data", [movie(b""), telemetry].concat(), "ARDroneTelemetry", &["\0".repeat(16).as_str()]);
}

#[test]
fn jpeg_files() {
    let boxes = [b"JP\0\x01\0\0\0\x01", &nested(b"jumb", 7000)[..]].concat();
    check("boxes in boxes", jpeg(&segment(0xeb, &boxes)), "FileType", &["JPEG"]);
    check("CBOR arrays in arrays", jpeg_with_cbor(&[[0x81].repeat(60_000), vec![1]].concat()), "Warning", &[
        "Too many nested CBOR values",
    ]);
    check("CBOR tags with tags", jpeg_with_cbor(&[[0xc1].repeat(60_000), vec![1]].concat()), "Warning", &[
        "Too many nested CBOR values",
    ]);
    let exif = segment(0xe1, b"Exif\0\0II*\0\x08\0\0\0\0\0\0\0\0\0");
    check("many EXIF segments", jpeg(&exif.repeat(20_000)), "ExifByteOrder", &["II"]);
    check("many comments", jpeg(&segment(0xfe, b"x").repeat(100_000)), "Comment", &["x", "x"]);
    check("fill bytes", [&b"\xff\xd8"[..], &[0xff; 5_000_000]].concat(), "FileType", &["JPEG"]);
    let keywords = b"\x1c\x02\x19\0\x02ab".repeat(9000);
    let photoshop = [b"Photoshop 3.0\08BIM\x04\x04\0\0", &be32(keywords.len())[..], &keywords].concat();
    check("many keywords", jpeg(&segment(0xed, &photoshop).repeat(12)), "FileType", &["JPEG"]);
    let id = [&b"http://ns.adobe.com/xmp/extension/\0"[..], &[b'A'; 32], &be32(0xffff_ffff), &be32(0)].concat();
    check("large extended XMP", jpeg(&segment(0xe1, &id).repeat(1000)), "FileType", &["JPEG"]);
    let profile = |i: u8| segment(0xe2, &[&b"ICC_PROFILE\0"[..], &[i, 255], &[b'x'; 60_000]].concat());
    check("large ICC profile", jpeg(&(1..=255).flat_map(profile).collect::<Vec<u8>>()), "FileType", &["JPEG"]);
}

#[test]
fn plist_files() {
    let too_deep = "Deep recursion in PLIST";
    check("array in itself", plist(&[array(&[0])]), "Warning", &[too_deep]);
    // (ExifTool would never finish this; exifx stops after a million objects)
    let twice = plist(&[array(&[1, 1]), array(&[0, 0])]);
    check("arrays in each other", twice, "Warning", &["Deep recursion in PLIST [x499956]"]);
    let dict = [&[0xd1][..], &be32(1), &be32(0)].concat();
    check("dictionary in itself", plist(&[dict, b"\x51a".to_vec()]), "Warning", &[too_deep]);
    let doubled: Vec<_> = (1..=40).map(|i| array(&[i, i])).chain([b"\x51a".to_vec()]).collect();
    check("a trillion strings", plist(&doubled), "FileType", &["PLIST"]);
    let chain: Vec<_> = (1..=50_000).map(|i| array(&[i])).chain([b"\x51a".to_vec()]).collect();
    check("arrays in arrays", plist(&chain), "Warning", &[too_deep]);
    for (name, kind) in [("large array", 0xaf), ("large data", 0x4f), ("large string", 0x6f)] {
        let object = [&[kind, 0x12][..], &be32(0x7fff_ffff), &be32(0)].concat();
        check(name, plist(&[object]), "FileType", &["PLIST"]);
    }
    let xml = |kind: &str| {
        let (open, close) = (format!("<{kind}>").repeat(3000), format!("</{kind}>").repeat(3000));
        format!("<?xml version='1.0'?><plist version='1.0'>{open}<string>x</string>{close}</plist>").into_bytes()
    };
    check("XML arrays in arrays", xml("array"), "FileType", &["PLIST"]);
    check("XML dictionaries in dictionaries", xml("dict"), "FileType", &["PLIST"]);
}

#[test]
fn xmp_files() {
    let nested = |start: &str, end: &str, n| xmp("", &format!("{}x{}", start.repeat(n), end.repeat(n)));
    check("structures in structures", nested("<a:b rdf:parseType='Resource'>", "</a:b>", 3000), "FileType", &["XMP"]);
    check("lists in lists", nested("<rdf:Bag><rdf:li>", "</rdf:li></rdf:Bag>", 3000), "FileType", &["XMP"]);
    check("elements without end", xmp("", &"<a:b>".repeat(50_000)), "FileType", &["XMP"]);
    let items = format!("<dc:subject><rdf:Bag>{}</rdf:Bag></dc:subject>", "<rdf:li>w</rdf:li>".repeat(100_000));
    check("many items", xmp("", &items), "Warning", &[
        "[Minor] Extracted only 1000 dc:subject items. Ignore minor errors to extract all",
    ]);
    let elements: String = (0..10_000).map(|i| format!("<a:p{i}>v</a:p{i}>")).collect();
    check("many elements", xmp("", &elements), "P0", &["v"]);
    let attributes: String = (0..10_000).map(|i| format!(" a:p{i}='v'")).collect();
    check("many attributes", xmp(&attributes, ""), "P0", &["v"]);
}

#[test]
fn pdf_files() {
    let title = |open: &str, close: &str, n| format!("<< /Title {}(x){} >>", open.repeat(n), close.repeat(n));
    let file = |info: &str| pdf(&[CATALOG, info.as_bytes(), NO_PAGES]);
    check("PDF arrays in arrays", file(&title("[", "]", 20_000)), "PageCount", &["1"]);
    check("PDF dictionaries in dictionaries", file(&title("<< /A ", " >>", 10_000)), "PageCount", &["1"]);
    let pages = b"<< /Type /Pages /Count 1 /Kids [ 3 0 R 4 0 R ] >>";
    let kids = b"<< /Type /Pages /Kids [ 3 0 R 4 0 R ] /Parent 3 0 R >>";
    check("pages in themselves", pdf(&[CATALOG, b"<< /Title (x) >>", pages, kids]), "Title", &["x"]);
    let catalog = b"<< /Type /Catalog /Pages 3 0 R /Metadata 4 0 R >>";
    check("references to references", pdf(&[catalog, b"2 0 R", b"4 0 R", b"3 0 R"]), "FileType", &["PDF"]);
}

#[test]
fn other_files() {
    let deep = |open: &str, close: &str| format!("{}1{}", open.repeat(100_000), close.repeat(100_000)).into_bytes();
    check("JSON arrays in arrays", deep("[", "]"), "FileType", &["URL"]);
    check("JSON objects in objects", deep("{\"a\":", "}"), "FileType", &["TXT"]);
    let text = |i: usize| chunk(b"tEXt", format!("Comment\0{i}").as_bytes());
    check("many text chunks", png(&(0..30_000).flat_map(text).collect::<Vec<u8>>()), "Comment", &["0", "1"]);
    let gif = [&b"GIF89a\x01\0\x01\0\0\0\0"[..], &b"!\xfe\x01a\0".repeat(100_000), b";"].concat();
    check("many GIF comments", gif, "Comment", &["a", "a"]);
    let list = |i: usize| [&b"LIST"[..], &le32(12 * i - 8), b"INFO"].concat();
    let lists: Vec<u8> = (1..=50_000).rev().flat_map(list).collect();
    check("RIFF lists in lists", [&b"RIFF"[..], &le32(lists.len() + 4), b"AVI ", &lists].concat(), "FileType", &["AVI"]);
    let group = b"~\x10\x04\0Meta".repeat(20_000);
    check("MIE groups in groups", [b"~\x10\x04\xfe0MIE\0\0\0\0", &group[..]].concat(), "FileType", &["MIE"]);
    let header = b"\x1a\x45\xdf\xa3\x84\x42\x86\x81\x01";
    let matroska = [&header[..], b"\x18\x53\x80\x67\x01\xff\xff\xff\xff\xff\xff\xff\x12\x54\xc3\x67\xff"].concat();
    let tags = b"\x73\x73\xff\x67\xc8\xff".repeat(20_000);
    check("Matroska tags in tags", [&matroska[..], &tags].concat(), "FileType", &["MKV"]);
    check("a very long line", vec![b'a'; 20_000_000], "FileType", &["TXT"]);
    let events = "BEGIN:VEVENT\r\n".repeat(20_000);
    let calendar = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}");
    check("events in events", calendar.into(), "FileType", &["ICS"]);
    let torrent = [&b"d4:info"[..], &b"l".repeat(100_000)].concat();
    check("torrent lists in lists", torrent, "FileType", &["Torrent"]);
}
