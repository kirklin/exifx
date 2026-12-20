// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `7Z.pm`: 7z archives. The names and times of the files are in a header at the end
//! of the archive, which is usually compressed.
//!
//! ExifTool never finishes reading some damaged files. Here, these are reported as corrupted.

use crate::engine::binary::get8s;
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::lzma::decode_raw;
use crate::perl::{num, PStr, Sv};
use crate::psprintf;

/// The compressed header is read in blocks of this size.
const BLOCK_SIZE: i64 = 32768;
/// Limit for the size of the uncompressed header.
const MAX_HEADER: i64 = 1 << 30;

/// Error in the structure of a file.
struct Corrupted;

type Result<T> = std::result::Result<T, Corrupted>;

/// Reads the numbers in a header. Missing data is read as 0.
struct Reader<'a> {
    raf: &'a Raf,
    /// Length of the file
    len: i64,
}

impl<'a> Reader<'a> {
    fn new(raf: &'a Raf) -> Reader<'a> {
        Reader { raf, len: raf.len().unwrap_or(i64::MAX) }
    }

    /// Read data, and add zeros if it isn't complete.
    fn array<const N: usize>(&self, len: usize) -> [u8; N] {
        let data = self.raf.read(len as i64);
        std::array::from_fn(|i| data.get(i).copied().unwrap_or(0))
    }

    fn byte(&self) -> u8 {
        self.array::<1>(1)[0]
    }

    /// @perl Image::ExifTool::7Z::ReadUInt32
    fn skip_uint32(&self) {
        self.raf.read(4); // (only used for checksums, which aren't verified)
    }

    /// Read an integer with a variable size. The number of high bits that are set in the
    /// first byte is the number of bytes that follow, and the other bits are the highest
    /// part of the number.
    ///
    /// @perl Image::ExifTool::7Z::ReadUInt64
    fn uint64(&self) -> u64 {
        self.try_uint64().unwrap_or(0)
    }

    /// Same as [`Reader::uint64`], but `None` if a number with 8 bytes is incomplete.
    fn try_uint64(&self) -> Option<u64> {
        let first = self.byte();
        let len = first.leading_ones();
        if len == 8 {
            return self.real_uint64(); // read real uint64
        }
        let low = u64::from_le_bytes(self.array(len as usize)); // (may be incomplete)
        let high = u64::from(first) & (0x7f >> len);
        Some(low + (high << (len * 8)))
    }

    /// Read a number, and print it if the verbose option is set. If it is incomplete, it is undefined in the
    /// message and in these operations.
    fn shown_uint64(&self, et: &ExifTool, label: &str, name: &str, ops: &[&str]) -> u64 {
        let num = self.try_uint64();
        if num.is_none() {
            ["concatenation (.) or string"].iter().chain(ops).for_each(|op| num::warn_undef_var(name, op));
        }
        et.vprint(0, format!("{label}: {}\n", num.map(|n| n.to_string()).unwrap_or_default()));
        num.unwrap_or(0)
    }

    /// @perl Image::ExifTool::7Z::ReadRealUInt64
    fn real_uint64(&self) -> Option<u64> {
        self.raf.read(8)[..].try_into().ok().map(u64::from_le_bytes)
    }

    /// Read a number of items.
    fn count(&self) -> Result<i64> {
        self.check_count(self.uint64())
    }

    /// There is an error if there can't be so many items in the file. (Every item needs at
    /// least one byte somewhere.)
    fn check_count(&self, count: u64) -> Result<i64> {
        i64::try_from(count).ok().filter(|&n| n <= self.len).ok_or(Corrupted)
    }

    /// Read a boolean value for each item. With `check_all`, there is a byte before which is
    /// set if all of them are true.
    ///
    /// @perl Image::ExifTool::7Z::ReadBoolean
    fn booleans(&self, count: i64, check_all: bool) -> Vec<bool> {
        let count = count.max(0) as usize;
        if check_all && self.byte() != 0 {
            return vec![true; count];
        }
        let mut bits = 0;
        (0..count)
            .map(|i| {
                if i % 8 == 0 {
                    bits = self.byte();
                }
                bits & (0x80 >> (i % 8)) != 0
            })
            .collect()
    }

    /// Read a null-terminated UTF-16 string.
    ///
    /// @perl Image::ExifTool::7Z::ReadUTF16
    fn utf16(&self) -> PStr {
        let mut val = Vec::new();
        for _ in 0..65536 {
            let ch = self.raf.read(2);
            if matches!(ch[..], [] | [0, 0]) {
                break;
            }
            val.extend_from_slice(&ch);
        }
        val.into()
    }
}

/// Position and sizes of the compressed data.
struct PackInfo {
    pos: u64,
    sizes: Vec<u64>,
}

/// A compression method.
struct Coder {
    method: PStr,
    out_streams: i64,
}

/// Data that is compressed together, and how to decompress it.
struct Folder {
    coders: Vec<Coder>,
    unpack_sizes: Vec<u64>,
    has_digest: bool,
}

struct StreamsInfo {
    pack_info: Option<PackInfo>,
    folders: Vec<Folder>,
}

/// @perl Image::ExifTool::7Z::ReadPackInfo
fn read_pack_info(et: &ExifTool, r: &Reader) -> Result<PackInfo> {
    let pos = r.uint64();
    let count = r.shown_uint64(et, "Number Of Streams", "$numstreams", &[]);
    let mut id = r.byte();
    let mut sizes = Vec::new();
    if id == 9 {
        // size
        let count = r.check_count(count)?;
        sizes = (0..count).map(|_| r.uint64()).collect();
        id = r.byte();
        if id == 10 {
            // crc
            for has_crc in r.booleans(count, true) {
                if has_crc {
                    r.skip_uint32();
                }
            }
            id = r.byte();
        }
    }
    // end id expected
    if id == 0 { Ok(PackInfo { pos, sizes }) } else { Err(Corrupted) }
}

/// @perl Image::ExifTool::7Z::ReadFolder
// @perl Image::ExifTool::7Z::findInBinPair (not needed: the result isn't used)
fn read_folder(et: &ExifTool, r: &Reader) -> Result<Folder> {
    let count = r.shown_uint64(et, "Number of coders", "$num_coders", &["numeric lt (<)"]);
    let mut coders = Vec::new();
    let (mut total_in, mut total_out) = (0, 0);
    for i in 0..r.check_count(count)? {
        let flags = r.byte();
        let method = r.raf.read(i64::from(flags & 0x0f));
        let (mut in_streams, mut out_streams) = (1, 1);
        // is this a complex coder?
        if flags & 0x10 != 0 {
            in_streams = r.count()?;
            out_streams = r.count()?;
        }
        total_in += in_streams;
        total_out += out_streams;
        // skip attributes
        if flags & 0x20 != 0 {
            r.raf.read(i64::try_from(r.uint64()).unwrap_or(i64::MAX));
        }
        et.vprint(0, format!("Reading coder {i}\n"));
        coders.push(Coder { method, out_streams });
    }
    // skip the pairs of connected streams, and the numbers of the packed streams
    let pairs = total_out - 1;
    let packed = total_in - pairs;
    let skipped = 2 * pairs.max(0) + if packed == 1 { 0 } else { packed.max(0) };
    for _ in 0..r.check_count(skipped as u64)? {
        r.uint64();
    }
    Ok(Folder { coders, unpack_sizes: Vec::new(), has_digest: false })
}

/// @perl Image::ExifTool::7Z::RetrieveCodersInfo
fn retrieve_coders_info(et: &ExifTool, r: &Reader, folders: &mut [Folder]) -> Result<()> {
    // coders unpack size id expected
    if r.byte() != 0x0c {
        return Err(Corrupted);
    }
    for folder in &mut *folders {
        let count = r.check_count(folder.coders.iter().map(|c| c.out_streams as u64).sum())?;
        folder.unpack_sizes = (0..count).map(|_| r.uint64()).collect();
    }
    let mut id = r.byte();
    if id == 0x0a {
        // crc
        et.vprint(0, format!("Number of folders: {}\n", folders.len()));
        let defined = r.booleans(folders.len() as i64, true);
        for (folder, has_digest) in folders.iter_mut().zip(defined) {
            folder.has_digest = has_digest;
            if has_digest {
                r.skip_uint32();
            }
        }
        id = r.byte();
    }
    check_end(et, id)
}

/// Check the ID for the end of a structure.
fn check_end(et: &ExifTool, id: u8) -> Result<()> {
    if id != 0 {
        et.vprint(0, format!("Invalid PID: {id}\n"));
        return Err(Corrupted);
    }
    Ok(())
}

/// @perl Image::ExifTool::7Z::ReadUnpackInfo
fn read_unpack_info(et: &ExifTool, r: &Reader) -> Result<Vec<Folder>> {
    // folder id expected
    if r.byte() != 0x0b {
        return Err(Corrupted);
    }
    let count = r.count()?;
    // (external folders are not supported)
    if r.byte() != 0 || count == 0 {
        return Err(Corrupted);
    }
    let mut folders = Vec::new();
    for i in 0..count {
        et.vprint(0, format!("Reading folder {i}\n"));
        folders.push(read_folder(et, r)?);
    }
    retrieve_coders_info(et, r, &mut folders)?;
    Ok(folders)
}

/// Read through the information about the files in the folders, which isn't used.
///
/// @perl Image::ExifTool::7Z::ReadSubstreamsInfo
fn read_substreams_info(et: &ExifTool, r: &Reader, folders: &[Folder]) -> Result<()> {
    let mut id = r.byte();
    let mut streams = vec![1; folders.len()]; // number of files in the folders
    if id == 13 {
        // num unpack stream
        et.vprint(0, "Num unpack stream detected.\n");
        for n in &mut streams {
            *n = r.count()?;
        }
        id = r.byte();
    }
    let total = r.check_count(streams.iter().map(|&n| n as u64).sum())?;
    if id == 9 {
        // size property
        et.vprint(0, "Size property detected.\n");
        for n in &streams {
            for _ in 1..*n {
                r.uint64();
            }
        }
        id = r.byte();
    }
    let digests = folders.iter().zip(&streams).filter(|(f, n)| **n != 1 || !f.has_digest).map(|(_, n)| n).sum();
    et.vprint(0, format!("Num Digests Total: {total}\n"));
    if id == 10 {
        // crc property
        et.vprint(0, "CRC property detected.\n");
        // (these are read even if the boolean values are false)
        for _ in r.booleans(digests, true) {
            r.skip_uint32();
        }
        id = r.byte();
    }
    // end id expected
    if id == 0 { Ok(()) } else { Err(Corrupted) }
}

/// @perl Image::ExifTool::7Z::ReadStreamsInfo
fn read_streams_info(et: &ExifTool, r: &Reader) -> Result<StreamsInfo> {
    let mut info = StreamsInfo { pack_info: None, folders: Vec::new() };
    let mut id = r.byte();
    if id == 6 {
        // pack info
        info.pack_info = Some(read_pack_info(et, r)?);
        id = r.byte();
    }
    if id == 7 {
        // unpack info
        et.vprint(0, "Unpack info data detected.\n");
        info.folders = read_unpack_info(et, r)?;
        id = r.byte();
    }
    if id == 8 {
        // substreams info
        et.vprint(0, "Substreams info data detected.\n");
        read_substreams_info(et, r, &info.folders)?;
        id = r.byte();
    }
    check_end(et, id)?;
    Ok(info)
}

/// Decompress the data of a folder, which starts at the current position.
///
/// ExifTool uses a new decoder for each block of input, so it works only if there is just
/// one. All blocks are read here. As in ExifTool, the properties of the method are ignored:
/// 7-Zip has always used the default values for headers. Anything but encryption is
/// considered to be LZMA.
///
/// @perl Image::ExifTool::7Z::IsNativeCoder, Image::ExifTool::7Z::GetDecompressor
/// @perl Image::ExifTool::7Z::ReadData, Image::ExifTool::7Z::Decompress_Internal
/// @perl Image::ExifTool::7Z::Decompress
fn decompress(et: &mut ExifTool, raf: &Raf, folder: &Folder, size: u64) -> Result<Vec<u8>> {
    if folder.coders.iter().any(|c| c.method.starts_with(b"\x06\xf1\x07\x01")) {
        et.warn("File is encrypted."); // (7zAES)
        return Err(Corrupted);
    }
    let unpacked = folder.unpack_sizes.last().copied().unwrap_or(0);
    if unpacked == 0 {
        return Ok(Vec::new());
    }
    let unpacked = i64::try_from(unpacked).ok().filter(|&n| n <= MAX_HEADER).ok_or(Corrupted)?;
    let mut data = Vec::new();
    let mut left = i64::try_from(size).map_err(|_| Corrupted)?;
    while left > 0 {
        let len = left.min(BLOCK_SIZE);
        let block = raf.read(len);
        et.vprint(0, format!("Compressed size: {len}\n"));
        if block.is_empty() {
            break;
        }
        data.extend_from_slice(&block);
        left -= len;
    }
    // (this may be more than expected)
    let data = decode_raw(&data, MAX_HEADER as usize);
    // (more than one coder doesn't work)
    if folder.coders.len() != 1 || (data.len() as i64) < unpacked { Err(Corrupted) } else { Ok(data) }
}

/// A file in the archive.
#[derive(Clone, Default)]
struct File {
    name: Sv,
    modify_time: Sv,
}

/// @perl Image::ExifTool::7Z::ReadTimes
fn read_times(et: &mut ExifTool, r: &Reader, files: &mut [File]) {
    let defined = r.booleans(files.len() as i64, true);
    if r.byte() != 0 {
        et.warn("Invalid or corrupted file. (ReadTimes)");
        return;
    }
    for (file, is_defined) in files.iter_mut().zip(defined) {
        file.modify_time = Sv::Undef;
        if is_defined {
            let time = r.real_uint64();
            if time.is_none() {
                num::warn_undef_var("$value", "division (/)");
            }
            let time = num::div(&time.unwrap_or(0).into(), &10_000_000.into()).unwrap_or_default();
            file.modify_time = num::sub(&time, &11_644_473_600_i64.into());
        }
    }
}

/// Read the properties of the files. `None` if there are too many.
///
/// @perl Image::ExifTool::7Z::ReadFilesInfo, Image::ExifTool::7Z::ReadName
fn read_files_info(et: &mut ExifTool, r: &Reader) -> Option<Vec<File>> {
    let count = r.shown_uint64(et, "Number of files", "$numfiles", &["numeric gt (>)", "numeric lt (<)"]);
    if count > 100_000 {
        et.warn("Too many files in archive");
        return None;
    }
    let mut files = vec![File::default(); count as usize];
    loop {
        let property = r.byte();
        if property == 0 {
            return Some(files); // end
        }
        let size = i64::try_from(r.uint64()).unwrap_or(i64::MAX);
        if property == 25 {
            // dummy (ExifTool goes back if the size is very large, and never ends)
            r.raf.seek(size, 1);
            continue;
        }
        let data = Raf::from_data(r.raf.read(size));
        let data = Reader::new(&data);
        match property {
            // name
            17 => {
                et.vprint(0, "Name prop detected.\n");
                if data.byte() == 0 {
                    for file in &mut files {
                        file.name = data.utf16().into();
                    }
                }
            }
            // last write time
            20 => {
                et.vprint(0, "Last write time detected.\n");
                read_times(et, &data, &mut files);
            }
            // attributes (not used, but because of a mistake a byte after them is skipped)
            // @perl Image::ExifTool::7Z::ReadAttributes (not needed)
            21 => {
                et.vprint(0, "File attributes detected.\n");
                r.byte();
            }
            // (14 is a list of empty streams, and 15 is one of empty files)
            _ => {}
        }
    }
}

/// Returns the files, or `None` if there is no information about them.
///
/// @perl Image::ExifTool::7Z::ExtractHeaderInfo
fn extract_header_info(et: &mut ExifTool, r: &Reader) -> Result<Option<Vec<File>>> {
    let mut id = r.byte();
    let mut files = None;
    if id == 0x04 {
        if read_streams_info(et, r).is_err() {
            et.warn("Invalid or corrupted file. (ExtractHeaderInfo)");
            return Err(Corrupted);
        }
        id = r.byte();
    }
    if id == 0x05 {
        et.vprint(0, "File info pid reached.\n");
        files = read_files_info(et, r);
        id = r.byte();
    }
    check_end(et, id)?;
    Ok(files)
}

/// @perl Image::ExifTool::7Z::DisplayFiles
fn display_files(et: &mut ExifTool, files: Vec<File>) {
    let table = table("ZIP::RAR5");
    let count = files.len();
    for (i, file) in files.into_iter().enumerate() {
        et.doc_num = Sv::from(i + 1);
        et.handle_tag(table, "ModifyDate", file.modify_time);
        et.handle_tag(table, "ArchivedFileName", file.name);
    }
    et.doc_num = Sv::Undef;
    if count > 1 && !et.options.duplicates.truthy() {
        et.warn_minor(format!("Use the Duplicates option to extract tags for all {count} files"), 1);
    }
}

/// Decompress the header at the current position. `None` if this isn't a header.
fn read_encoded_header(et: &mut ExifTool, raf: &Raf) -> Result<Option<Vec<u8>>> {
    et.vprint(0, "Encoded Header detected. trying to decode\n");
    let info = read_streams_info(et, &Reader::new(raf))?;
    let mut data = None;
    for folder in &info.folders {
        let size = info.pack_info.as_ref().and_then(|p| p.sizes.first().copied()).unwrap_or(0);
        let start = info.pack_info.as_ref().map_or(0, |p| p.pos).saturating_add(32);
        raf.seek(i64::try_from(start).map_err(|_| Corrupted)?, 0);
        data = Some(decompress(et, raf, folder, size)?);
    }
    data.map(Some).ok_or(Corrupted)
}

/// Extract information from a 7z file.
///
/// @perl Image::ExifTool::7Z::Process7Z
fn process_7z(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    if raf.read(6)[..] != *b"7z\xbc\xaf\x27\x1c" {
        return 0;
    }
    et.set_file_type();
    let version = raf.read(2);
    let version = psprintf!("7z v%d.%.2d", get8s(&version, 0), get8s(&version, 1));
    et.handle_tag(table("ZIP::RAR5"), "FileVersion", version);
    raf.seek(4, 1); // skip Start Header CRC

    let head = raf.read(20);
    let next = |i: usize, name: &str| {
        let bytes = head.get(i..i + 8).and_then(|d| d.try_into().ok());
        if bytes.is_none() {
            num::warn_undef_var(name, "concatenation (.) or string");
        }
        bytes.map(u64::from_le_bytes)
    };
    let (offset, size) = (next(0, "$nextheaderoffset"), next(8, "$nextheadersize"));
    let show = |n: Option<u64>| n.map(|n| n.to_string()).unwrap_or_default();
    et.vprint(0, format!("NextHeaderOffset: {}, NextHeaderSize: {}\n", show(offset), show(size)));
    // going to next header offset (the system takes it as a number with a sign, so very large ones
    // go backwards, but not in a buffer)
    let buffered = raf.is_mem() || raf.is_pipe();
    if offset.is_none() {
        num::warn_undef_var("$num", if buffered { "addition (+)" } else { "seek" });
    }
    let offset = offset.unwrap_or(0);
    raf.seek(if buffered { i64::try_from(offset).unwrap_or(i64::MAX) } else { offset as i64 }, 1);

    let files = match Reader::new(&raf).byte() {
        // normal header
        1 => {
            et.vprint(0, "Normal header detected. trying to decode\n");
            extract_header_info(et, &Reader::new(&raf))
        }
        // encoded header
        23 => match read_encoded_header(et, &raf) {
            Ok(Some(data)) => {
                let raf = Raf::from_data(data);
                if Reader::new(&raf).byte() != 1 {
                    return 0; // header field expected
                }
                extract_header_info(et, &Reader::new(&raf))
            }
            _ => Err(Corrupted),
        },
        // Unknown header
        _ => return 0,
    };
    match files {
        Ok(files) => display_files(et, files.unwrap_or_default()),
        Err(Corrupted) => {
            et.warn("Invalid or corrupted file.");
        }
    }
    1
}

crate::subs! { "Image::ExifTool::7Z" =>
    Process Process7Z = process_7z;
}
