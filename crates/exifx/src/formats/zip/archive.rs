// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading of ZIP archives, the way `Archive::Zip` 1.68 does it.
//!
//! ExifTool uses this Perl module for everything that is based on ZIP files. The results are
//! the same for damaged files, because they decide between two ways of reading a file. This
//! includes some odd behaviour, like values of a member that change when it is extracted.

use crate::engine::binary::{le16, le32};
use crate::engine::raf::Raf;
use crate::perl::regex::Regex;
use crate::perl::utf8::{decode_char, downgrade};
use crate::perl::zlib::{crc32, Inflate, Status, Wrap};
use crate::perl::PStr;

const LOCAL_FILE: i64 = 0x0403_4b50;
const CENTRAL_FILE: i64 = 0x0201_4b50;
const END: i64 = 0x0605_4b50;
const DATA_DESCRIPTOR: i64 = 0x0807_4b50;
const ZIP64_END: i64 = 0x0606_4b50;
const ZIP64_LOCATOR: i64 = 0x0706_4b50;

/// Sizes of the records, not counting their signature.
const END_LEN: i64 = 18;
const ZIP64_END_LEN: i64 = 52;
const ZIP64_LOCATOR_LEN: i64 = 16;
const CENTRAL_LEN: i64 = 42;
const LOCAL_LEN: i64 = 26;

/// The end record is searched for in this many bytes at the end of the file.
const SEARCH_LEN: i64 = 32768;

/// Bits of the general purpose flag.
const ENCRYPTED: i64 = 0x0001;
const HAS_DESCRIPTOR: i64 = 0x0008;
const IS_UTF8: i64 = 0x0800;

/// Compression methods that are supported.
const STORED: i64 = 0;
const DEFLATED: i64 = 8;

/// Why an archive or one of its files can't be read. The numbers are those of
/// `Archive::Zip`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failure {
    /// `AZ_ERROR`: anything else
    Error = 2,
    /// `AZ_FORMAT_ERROR`: wrong data
    Format = 3,
    /// `AZ_IO_ERROR`: missing data
    Io = 4,
}

const FORMAT_ERROR: i64 = Failure::Format as i64;
const IO_ERROR: i64 = Failure::Io as i64;

type Result<T> = std::result::Result<T, Failure>;

/// File handle that an archive is read from.
struct Handle {
    raf: Raf,
    /// Size of data in memory. `IO::String` treats positions outside of the data in its own
    /// way: before the start it uses the start, and it adds zeros to the end.
    mem_len: Option<i64>,
}

impl Handle {
    fn seek(&mut self, mut pos: i64) -> Result<()> {
        if let Some(len) = &mut self.mem_len {
            pos = pos.max(0);
            *len = pos.max(*len);
        }
        if self.raf.seek(pos, 0) { Ok(()) } else { Err(Failure::Io) }
    }

    /// Skip a number of bytes.
    fn skip(&mut self, n: u64) -> Result<()> {
        self.seek(self.tell().saturating_add(to_i64(n)))
    }

    fn tell(&self) -> i64 {
        self.raf.tell()
    }

    fn len(&self) -> i64 {
        self.mem_len.or_else(|| self.raf.len()).unwrap_or(0)
    }

    /// Read up to `n` bytes.
    fn read(&self, n: i64) -> PStr {
        /// Don't create more zeros than this for damaged files.
        const MAX_ZEROS: i64 = 0x400_0000;
        let start = self.tell();
        let data = self.raf.read(n);
        let got = data.len() as i64;
        let zeros = self.mem_len.map_or(0, |len| n.min(len - start) - got);
        if !(1..=MAX_ZEROS).contains(&zeros) {
            return data;
        }
        let mut data = data.into_vec();
        data.resize((got + zeros) as usize, 0);
        self.raf.seek(start + got + zeros, 0);
        data.into()
    }

    fn read_exact(&self, n: i64) -> Result<PStr> {
        let data = self.read(n);
        if data.len() as i64 == n { Ok(data) } else { Err(Failure::Io) }
    }

    fn signature(&self) -> Result<i64> {
        Ok(le32(&self.read_exact(4)?, 0))
    }

    /// Read a record with the given signature at some position.
    fn expect(&mut self, pos: i64, signature: i64) -> Result<()> {
        self.seek(pos)?;
        if self.signature()? == signature { Ok(()) } else { Err(Failure::Format) }
    }
}

fn to_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn le32u(d: &[u8], pos: usize) -> u64 {
    le32(d, pos) as u64
}

fn le64(d: &[u8], pos: usize) -> u64 {
    le32u(d, pos) | le32u(d, pos + 4) << 32
}

/// A file or directory in an archive.
#[derive(Clone, Default)]
pub struct Member {
    pub version_needed: i64,
    pub bit_flag: i64,
    pub method: i64,
    /// Modification date and time in the format of DOS.
    pub date_time: i64,
    pub crc32: i64,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub comment: PStr,
    name: PStr,
    /// The name has characters above 0xff, so it is different from any string of bytes.
    wide: bool,
    is_dir: bool,
    /// Checksum according to the central directory.
    central_crc32: i64,
    /// Compression method that was requested for the output.
    desired: i64,
    /// Position of the local header.
    offset: i64,
    /// Added to the position if there is no local header: the size of other data in front of
    /// the archive.
    shift: i64,
    /// Is this an archive in zip64 format?
    zip64: bool,
}

/// An open archive.
pub struct Zip {
    file: Handle,
    members: Vec<Member>,
    /// Comment of the archive (may be empty).
    pub comment: PStr,
}

impl Zip {
    /// Read the directory of an archive from a file.
    pub fn from_file(raf: &Raf) -> Result<Zip> {
        Zip::open(Handle { raf: raf.clone(), mem_len: None })
    }

    /// Read the directory of an archive in memory.
    pub fn from_data(data: impl Into<PStr>) -> Result<Zip> {
        let data = data.into();
        let len = data.len() as i64;
        Zip::open(Handle { raf: Raf::from_data(data), mem_len: Some(len) })
    }

    fn open(mut file: Handle) -> Result<Zip> {
        let end = EndRecord::read(&mut file)?;
        file.seek(end.pos.saturating_sub(to_i64(end.dir_size)))?;
        // try to detect garbage at the beginning of archives (this should be 0)
        let shift = i128::from(end.pos) - i128::from(end.dir_size) - i128::from(end.dir_offset);
        let shift = shift.clamp(i64::MIN.into(), i64::MAX.into()) as i64;
        let mut members = Vec::new();
        loop {
            match file.signature()? {
                END if !end.zip64 => break,
                ZIP64_END if end.zip64 => break,
                // (anything that is known is taken for the header of a file)
                CENTRAL_FILE | LOCAL_FILE | END | DATA_DESCRIPTOR | ZIP64_END | ZIP64_LOCATOR => {}
                _ => return Err(Failure::Format),
            }
            let mut member = Member { shift, zip64: end.zip64, ..Member::default() };
            member.read_central_header(&file)?;
            if member.name.ends_with(b"/") && member.uncompressed_size == 0 {
                let here = file.tell();
                let done = member.read_local_header(&mut file);
                file.seek(here)?;
                done.map_err(|_| Failure::Error)?;
                member.is_dir = true;
            }
            if member.bit_flag & IS_UTF8 != 0 {
                (member.name, member.wide) = decode_utf8(&member.name);
            }
            members.push(member);
        }
        Ok(Zip { file, members, comment: end.comment })
    }

    /// Number of files and directories.
    pub fn len(&self) -> usize {
        self.members.len()
    }

    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// All files and directories.
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// `$zip->memberNamed($name)`: index of the first file with this name.
    pub fn member_named(&self, name: impl AsRef<[u8]>) -> Option<usize> {
        self.members.iter().position(|m| !m.wide && m.name == name.as_ref())
    }

    /// `$zip->membersMatching($pattern)`: indices of the files whose names match.
    pub fn members_matching(&self, pattern: &Regex) -> Vec<usize> {
        (0..self.len()).filter(|&i| pattern.is_match(&self.members[i].name)).collect()
    }

    /// `$zip->contents($member)`: extract a file.
    pub fn contents(&mut self, index: usize) -> Result<PStr> {
        let member = self.members.get_mut(index).ok_or(Failure::Error)?;
        member.contents(&mut self.file)
    }
}

/// What is at the end of an archive.
struct EndRecord {
    /// Position after the directory.
    pos: i64,
    zip64: bool,
    dir_size: u64,
    dir_offset: u64,
    comment: PStr,
}

impl EndRecord {
    fn read(file: &mut Handle) -> Result<EndRecord> {
        let pos = EndRecord::find(file)?;
        let zip64 = EndRecord::find_zip64(file, pos)?;
        file.seek(pos.saturating_add(4))?;
        let d = file.read_exact(END_LEN)?;
        let mut end = match zip64 {
            Some((pos, dir_size, dir_offset)) => {
                EndRecord { pos, zip64: true, dir_size, dir_offset, comment: PStr::EMPTY }
            }
            None => EndRecord {
                pos,
                zip64: false,
                dir_size: le32u(&d, 8),
                dir_offset: le32u(&d, 12),
                comment: PStr::EMPTY,
            },
        };
        let is_marker = (0..4).any(|i| le16(&d, 2 * i) == 0xffff) || [8, 12].iter().any(|&i| le32(&d, i) == 0xffff_ffff);
        if !end.zip64 && is_marker {
            return Err(Failure::Format);
        }
        end.comment = file.read_exact(le16(&d, 16))?;
        Ok(end)
    }

    /// Search for the end record, starting at the end of the file.
    fn find(file: &mut Handle) -> Result<i64> {
        let len = file.len();
        if len < END_LEN + 4 {
            return Err(Failure::Format);
        }
        let mut n = 0;
        loop {
            n = (n + 512).min(len);
            file.seek(len - n)?;
            let data = file.read_exact(n)?;
            if let Some(i) = data.windows(4).rposition(|w| w == (END as u32).to_le_bytes()) {
                return Ok(len - n + i as i64);
            }
            if n == len || n >= SEARCH_LEN {
                return Err(Failure::Format);
            }
        }
    }

    /// Look for the end record of the zip64 format, which comes first. Returns its position,
    /// and the size and offset of the directory. Nothing is an error here except for missing
    /// data.
    ///
    /// Archive::Zip doesn't check the signatures, because it takes the last value of
    /// `($status, $signature)` for the status. So only the numbers of its errors matter.
    fn find_zip64(file: &mut Handle, end: i64) -> Result<Option<(i64, u64, u64)>> {
        let locator_pos = end - ZIP64_LOCATOR_LEN - 4;
        if locator_pos < 0 {
            return Ok(None);
        }
        let mut record = |pos: i64, len: i64| {
            file.seek(pos)?;
            match file.signature()? {
                IO_ERROR => Err(Failure::Io),
                FORMAT_ERROR => Ok(None),
                _ => file.read_exact(len).map(Some),
            }
        };
        let Some(d) = record(locator_pos, ZIP64_LOCATOR_LEN)? else { return Ok(None) };
        let pos = match i64::try_from(le64(&d, 4)) {
            Ok(pos) if pos <= locator_pos - ZIP64_END_LEN - 4 => pos,
            _ => return Ok(None),
        };
        let Some(d) = record(pos, ZIP64_END_LEN)? else { return Ok(None) };
        // one final check, hoping that everyone follows the recommendation of the
        // specification for the size of this record
        if i128::from(pos) + 12 + i128::from(le64(&d, 0)) != i128::from(locator_pos) {
            return Ok(None);
        }
        Ok(Some((pos, le64(&d, 36), le64(&d, 44))))
    }
}

impl Member {
    /// `$member->fileName()`
    ///
    /// Names in UTF-8 are given in Latin-1 if possible, as Perl prints them.
    pub fn name(&self) -> &PStr {
        &self.name
    }

    /// The name has characters above 0xff, so it is in UTF-8.
    pub fn has_wide_name(&self) -> bool {
        self.wide
    }

    /// Read the entry of the central directory.
    fn read_central_header(&mut self, file: &Handle) -> Result<()> {
        let d = file.read_exact(CENTRAL_LEN)?;
        self.version_needed = le16(&d, 2);
        self.bit_flag = le16(&d, 4);
        self.method = le16(&d, 6);
        self.date_time = le32(&d, 8);
        self.crc32 = le32(&d, 12);
        self.central_crc32 = self.crc32;
        let (name_len, extra_len, comment_len) = (le16(&d, 24), le16(&d, 26), le16(&d, 28));
        // uncompressed size, compressed size, offset, disk number
        let mut fields = [le32u(&d, 20), le32u(&d, 16), le32u(&d, 38), le16(&d, 30) as u64];
        // (it isn't an error if the name is incomplete)
        self.name = file.read(name_len);
        let extra = file.read_exact(extra_len)?;
        if self.zip64 {
            zip64_extra(&extra, &mut fields)?;
        }
        self.uncompressed_size = fields[0];
        self.compressed_size = fields[1];
        self.offset = to_i64(fields[2]);
        self.comment = file.read_exact(comment_len)?;
        // avoid problems with manipulated headers
        if self.method == STORED {
            self.uncompressed_size = self.compressed_size;
        }
        self.set_desired(self.method);
        Ok(())
    }

    /// Read the local header of a directory, which must have the same values.
    fn read_local_header(&mut self, file: &mut Handle) -> Result<()> {
        self.seek_to_local_header(file)?;
        let d = file.read_exact(LOCAL_LEN)?;
        self.version_needed = le16(&d, 0);
        self.bit_flag = le16(&d, 2);
        self.method = le16(&d, 4);
        self.date_time = le32(&d, 6);
        let mut fields = [le32u(&d, 18), le32u(&d, 14)];
        let (name_len, extra_len) = (le16(&d, 22), le16(&d, 24));
        if name_len != 0 {
            self.name = slashes(&file.read_exact(name_len)?);
        }
        let extra = file.read_exact(extra_len)?;
        let zip64 = self.zip64 && zip64_extra(&extra, &mut fields)?;
        if self.bit_flag & HAS_DESCRIPTOR != 0 {
            file.skip(self.compressed_size)?;
            self.read_data_descriptor(file, zip64)
        } else if self.crc32 != le32(&d, 10) || self.uncompressed_size != fields[0] {
            Err(Failure::Format)
        } else {
            Ok(())
        }
    }

    /// Go to the position after the signature of the local header.
    fn seek_to_local_header(&mut self, file: &mut Handle) -> Result<()> {
        match file.expect(self.offset, LOCAL_FILE) {
            Err(Failure::Format) if self.shift != 0 => {
                let pos = self.offset.saturating_add(self.shift);
                file.expect(pos, LOCAL_FILE)?;
                self.offset = pos;
                self.shift = 0;
                Ok(())
            }
            r => r,
        }
    }

    /// Go to the start of the data. If the sizes follow the data, they are checked.
    fn skip_local_header(&mut self, file: &mut Handle) -> Result<()> {
        let d = file.read_exact(LOCAL_LEN)?;
        let (bit_flag, name_len, extra_len) = (le16(&d, 2), le16(&d, 22), le16(&d, 24));
        if name_len != 0 {
            file.skip(name_len as u64)?;
        }
        let extra = file.read_exact(extra_len)?;
        let zip64 = self.zip64 && zip64_extra(&extra, &mut [0, 0])?;
        let start = file.tell();
        if bit_flag & HAS_DESCRIPTOR != 0 {
            // skip over the compressed data (assumes that the size in the central directory
            // was correct)
            file.skip(self.compressed_size)?;
            let mut old_size = i128::from(self.uncompressed_size);
            self.read_data_descriptor(file, zip64)?;
            let size = i128::from(self.uncompressed_size);
            // (encrypted data has another header of 12 bytes)
            if self.bit_flag & ENCRYPTED != 0 && old_size > size {
                old_size -= 12;
            }
            if self.central_crc32 != self.crc32 || old_size != size {
                return Err(Failure::Format);
            }
            if self.method == STORED {
                self.crc32 = 0;
            }
        }
        file.seek(start)
    }

    /// Read the checksum and sizes that are stored after the data.
    fn read_data_descriptor(&mut self, file: &Handle, zip64: bool) -> Result<()> {
        let width = if zip64 { 8 } else { 4 };
        let signature = file.signature()?;
        // the signature is optional
        let crc32 = if signature == DATA_DESCRIPTOR && signature != self.crc32 { file.signature()? } else { signature };
        let sizes = file.read_exact(2 * width)?;
        let get = if zip64 { le64 } else { le32u };
        self.crc32 = crc32;
        self.compressed_size = get(&sizes, 0);
        self.uncompressed_size = get(&sizes, width as usize);
        Ok(())
    }

    /// `$member->desiredCompressionMethod($method)`: returns the old one.
    fn set_desired(&mut self, method: i64) -> i64 {
        if method == STORED && self.uncompressed_size == 0 {
            self.bit_flag &= !HAS_DESCRIPTOR;
        }
        std::mem::replace(&mut self.desired, method)
    }

    fn contents(&mut self, file: &mut Handle) -> Result<PStr> {
        if self.is_dir {
            return Ok(PStr::EMPTY);
        }
        let old = self.set_desired(STORED);
        let size = self.rewind(file)?;
        let data = self.read_data(file, size);
        self.set_desired(old);
        data
    }

    /// Prepare for reading the data, and return its size.
    fn rewind(&mut self, file: &mut Handle) -> Result<i64> {
        let size = match self.method {
            // (the checksum will be calculated)
            STORED => {
                self.crc32 = 0;
                self.uncompressed_size
            }
            DEFLATED => self.compressed_size,
            _ => return Err(Failure::Error),
        };
        self.seek_to_local_header(file)?;
        self.skip_local_header(file)?;
        Ok(to_i64(size))
    }

    fn read_data(&mut self, file: &Handle, size: i64) -> Result<PStr> {
        if size == 0 {
            return Ok(PStr::EMPTY);
        }
        let mut data = file.read(size);
        if data.is_empty() {
            return Err(Failure::Io);
        }
        let complete = if data.len() as i64 == size { Ok(()) } else { Err(Failure::Io) };
        // there is no password for encrypted files, so nothing is left of the data
        if self.bit_flag & ENCRYPTED != 0 && data.truthy() {
            data = PStr::EMPTY;
        }
        if self.method == STORED {
            self.crc32 = crc32(&data, self.crc32 as u32).into();
            return complete.map(|()| data);
        }
        match Inflate::new(Wrap::Raw).inflate_all(&data) {
            (out, Status::StreamEnd) => Ok(out.into()),
            // (it isn't an error if the end of the compressed data is missing)
            (out, Status::Ok) => complete.map(|()| out.into()),
            (_, Status::DataError) => Err(Failure::Error),
        }
    }
}

/// Get values from the zip64 field of the extra data. `fields` are the uncompressed and
/// compressed sizes, then the offset and the disk number (only for the central directory):
/// those that didn't fit are replaced. Returns true if there is such a field.
fn zip64_extra(extra: &[u8], fields: &mut [u64]) -> Result<bool> {
    let mut rest = extra;
    let mut found = None;
    while rest.len() >= 4 {
        let end = 4 + le16(rest, 2) as usize;
        let value = rest.get(4..end).ok_or(Failure::Format)?;
        if le16(rest, 0) == 1 {
            found = Some(value);
        }
        rest = &rest[end..];
    }
    if !rest.is_empty() {
        return Err(Failure::Format);
    }
    let Some(value) = found else { return Ok(false) };
    // some programs add values which did fit, so rely on the size if it is typical
    let count = match (fields.len(), value.len()) {
        (2, 16) => Some(2),
        (_, 24) => Some(3),
        (_, 28) => Some(4),
        _ => None,
    };
    const MARKERS: [u64; 4] = [0xffff_ffff, 0xffff_ffff, 0xffff_ffff, 0xffff];
    let mut pos = 0;
    for (i, marker) in MARKERS.into_iter().enumerate() {
        if !count.map_or_else(|| fields.get(i) == Some(&marker), |n| i < n) {
            continue;
        }
        let (val, size) = if i < 3 { (le64(value, pos), 8) } else { (le32u(value, pos), 4) };
        if let Some(field) = fields.get_mut(i) {
            *field = val;
        }
        pos += size;
    }
    if pos == value.len() { Ok(true) } else { Err(Failure::Format) }
}

/// Replace backslashes, and slashes that are repeated, by one slash (`y{\\/}{/}s`).
fn slashes(name: &[u8]) -> PStr {
    let mut out = Vec::with_capacity(name.len());
    let mut last = false;
    for &b in name {
        let slash = matches!(b, b'\\' | b'/');
        if !(slash && last) {
            out.push(if slash { b'/' } else { b });
        }
        last = slash;
    }
    out.into()
}

/// `Encode::decode_utf8($name)`: characters above 0x7f become Latin-1, which is what Perl
/// prints for such a string. If there are others, then this is still UTF-8, and the second
/// value is true.
fn decode_utf8(name: &[u8]) -> (PStr, bool) {
    let mut out = Vec::with_capacity(name.len());
    let mut pos = 0;
    while pos < name.len() {
        let (c, n) = decode_char(&name[pos..]);
        match c {
            Some(_) => out.extend_from_slice(&name[pos..pos + n]),
            None => out.extend_from_slice("\u{fffd}".as_bytes()),
        }
        pos += n.max(1);
    }
    match downgrade(&out) {
        Some(latin) => (latin.into(), false),
        None => (out.into(), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(slashes(br"a\\b/\c//d/"), "a/b/c/d/");
        assert_eq!(decode_utf8(b"a/b"), ("a/b".into(), false));
        assert_eq!(decode_utf8("caf\u{e9}".as_bytes()), (PStr::from(&b"caf\xe9"[..]), false));
        assert_eq!(decode_utf8("\u{e9}\u{4e2d}".as_bytes()), ("\u{e9}\u{4e2d}".into(), true));
        // (compared with Perl)
        for (bad, chars) in [
            (&b"a\xe9b"[..], "a\u{fffd}b"),
            (b"\xe4\xb8x", "\u{fffd}x"),
            (b"\xff\xfe", "\u{fffd}\u{fffd}"),
            (b"\x80\x80", "\u{fffd}\u{fffd}"),
            (b"\xe0\x80\x80", "\u{fffd}"),
            (b"\xc3\xc3\xa9", "\u{fffd}\u{e9}"),
        ] {
            assert_eq!(decode_utf8(bad), (chars.into(), true));
        }
    }

    #[test]
    fn zip64_values() {
        let field = |d: &[u8]| [&[1, 0, d.len() as u8, 0], d].concat();
        let long = |n: u64| n.to_le_bytes().to_vec();
        const MAX: u64 = 0xffff_ffff;
        // only what didn't fit
        let mut f = [MAX, 5, MAX, 0];
        assert_eq!(zip64_extra(&field(&[long(7), long(8)].concat()), &mut f), Ok(true));
        assert_eq!(f, [7, 5, 8, 0]);
        assert_eq!(zip64_extra(&field(&long(7)), &mut [MAX, MAX, 0, 0]), Err(Failure::Format));
        // everything
        let mut f = [1, 2, 3, 4];
        let all = [long(5), long(6), long(7), vec![8, 0, 0, 0]].concat();
        assert_eq!(zip64_extra(&field(&all), &mut f), Ok(true));
        assert_eq!(f, [5, 6, 7, 8]);
        let mut f = [1, 2];
        assert_eq!(zip64_extra(&field(&all), &mut f), Ok(true));
        assert_eq!(f, [5, 6]);
        // other fields, and damaged ones
        assert_eq!(zip64_extra(&[5, 0, 1, 0, 9], &mut [1, 2]), Ok(false));
        assert_eq!(zip64_extra(&[5, 0, 1, 0, 9, 1], &mut [1, 2]), Err(Failure::Format));
        assert_eq!(zip64_extra(&[5, 0, 2, 0, 9], &mut [1, 2]), Err(Failure::Format));
    }
}
