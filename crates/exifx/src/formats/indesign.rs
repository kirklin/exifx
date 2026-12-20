// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `InDesign.pm`: XMP in Adobe InDesign files.
//!
//! These files are databases with pages of 4096 bytes: two master pages (the newer one is
//! valid), the database, and then a list of "contiguous objects", which are streams of data
//! between a header and a trailer. One of them contains the XMP.

use crate::engine::binary::{get32u, get8u, put32, set_byte_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::sv::Hv;
use crate::perl::{PStr, Sv};
use crate::write::writer::{copy_block, CopyError};
use crate::{outf, rx};

crate::subs! { "Image::ExifTool::InDesign" =>
    Process ProcessIND = process_ind;
}

// GUIDs used in InDesign files
const MASTER_PAGE: &[u8] = b"\x06\x06\xed\xf5\xd8\x1d\x46\xe5\xbd\x31\xef\xe7\xfe\x74\xb7\x1d";
const OBJECT_HEADER: &[u8] = b"\xde\x39\x39\x79\x51\x88\x4b\x6c\x8E\x63\xee\xf8\xae\xe0\xdd\x38";
const OBJECT_TRAILER: &[u8] = b"\xfd\xce\xdb\x70\xf7\x86\x4b\x4f\xa4\xd3\xc7\x28\xb3\x41\x71\x06";

const PAGE_SIZE: i64 = 4096;

/// Why a file can't be processed.
enum Failure {
    /// Something is wrong with the file.
    Message(String),
    /// The new file can't be written (or there was a warning already, when reading).
    Silent,
}

impl From<&str> for Failure {
    fn from(msg: &str) -> Failure {
        Failure::Message(msg.into())
    }
}

type Result<T> = std::result::Result<T, Failure>;

/// An InDesign file that is read or written.
struct Document {
    raf: Raf,
    out: Option<OutFile>,
    /// Byte order of stream data, which may be different than in headers.
    stream_order: Order,
    found_xmp: bool,
    /// Number of bytes written after the database.
    written: i64,
    /// A problem that doesn't stop processing.
    problem: Option<Failure>,
}

/// Read or write meta information in an InDesign file. Returns 1 on success, 0 if this
/// wasn't a valid InDesign file, or -1 on write error.
///
/// @perl Image::ExifTool::InDesign::ProcessIND
fn process_ind(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // validate the InDesign file
    if raf.read(16) != MASTER_PAGE {
        return 0;
    }
    let Some(kind) = raf.read_exact(8) else { return 0 };
    et.set_file_type_to(Some(if kind == "DOCUMENT" { "INDD" } else { "IND" }), None, None);

    let out = dir.out_file.clone();
    let writing = out.is_some();
    let mut doc = Document { raf, out, stream_order: Order::Little, found_xmp: false, written: 0, problem: None };
    let failure = doc.process(et).err().or(doc.problem);
    match failure {
        None if writing && !doc.found_xmp => {
            et.warn("No XMP stream to edit");
        }
        None => {}
        Some(Failure::Silent) if writing => return -1,
        Some(Failure::Silent) => {}
        Some(Failure::Message(msg)) if writing => {
            et.error(msg);
        }
        Some(Failure::Message(msg)) => {
            et.warn(msg);
        }
    }
    1
}

impl Document {
    fn process(&mut self, et: &mut ExifTool) -> Result<()> {
        self.process_database(et)?;
        // scan through the contiguous objects for XMP
        let result = self.process_objects(et);
        // write null padding if necessary
        // (InDesign files must be an even number of 4096-byte blocks)
        let part = self.written % PAGE_SIZE;
        if part != 0 {
            self.write(&vec![0; (PAGE_SIZE - part) as usize])?;
        }
        result
    }

    /// Write data, unless this file is only read.
    fn write(&self, data: &[u8]) -> Result<()> {
        if self.out.as_ref().is_none_or(|out| out.write(data)) { Ok(()) } else { Err(Failure::Silent) }
    }

    /// Copy data to the new file, or skip it if this file is only read.
    fn copy(&self, size: i64, read_error: &str) -> Result<()> {
        match &self.out {
            Some(out) => copy_block(&self.raf, out, size).map_err(|e| match e {
                CopyError::Read => read_error.into(),
                CopyError::Write => Failure::Silent,
            }),
            None if self.raf.seek(size, 1) => Ok(()),
            None => Err("Seek error".into()),
        }
    }

    /// Read the master pages, and go to the first contiguous object.
    fn process_database(&mut self, et: &mut ExifTool) -> Result<()> {
        let raf = &self.raf;
        if !raf.seek(0, 0) {
            return Err("Seek error".into());
        }
        let (Some(page1), Some(page2)) = (raf.read_exact(PAGE_SIZE), raf.read_exact(PAGE_SIZE)) else {
            return Err("Unexpected end of file".into());
        };
        set_byte_order("II");
        if !page2.starts_with(MASTER_PAGE) {
            return Err("Second master page is invalid".into());
        }
        // take the most current master page
        let page = if sequence(&page2) > sequence(&page1) { &page2 } else { &page1 };
        self.stream_order = match get8u(page, 24) {
            1 => Order::Little,
            2 => Order::Big,
            _ => return Err("Invalid stream byte order".into()),
        };
        let pages = get32u(page, 280);
        if pages < 2 {
            return Err("Invalid page count".into());
        }
        let pos = pages * PAGE_SIZE;
        if pos > 0x7fffffff {
            let support = et.option("LargeFileSupport");
            if !support.truthy() {
                return Err("InDesign files larger than 2 GB not supported (LargeFileSupport not set)".into());
            }
            if support.to_pstr() == "2" {
                et.warn("Processing large file (LargeFileSupport is 2)");
            }
        }
        if self.out.is_some() {
            // make XMP the preferred group for writing
            // (map for writing metadata to InDesign files: currently only write XMP)
            let dirs = Hv::from_iter([(PStr::from("XMP"), Sv::from("IND"))]);
            et.init_write_dirs_map(&dirs, Some("XMP"), None);
            self.write(&page1)?;
            self.write(&page2)?;
        }
        self.copy(pos - 2 * PAGE_SIZE, "Error reading InDesign database")
    }

    fn process_objects(&mut self, et: &mut ExifTool) -> Result<()> {
        loop {
            let header = self.raf.read(32);
            if header.len() != 32 || !header.starts_with(OBJECT_HEADER) {
                return self.process_padding(et, header);
            }
            self.process_object(et, header)?;
        }
    }

    /// Check the end of the file. This must be null padding or we have a possible error
    /// (could be up to 4095 bytes of non-null garbage plus 4095 null bytes from ExifTool).
    fn process_padding(&mut self, et: &mut ExifTool, start: PStr) -> Result<()> {
        if start.is_empty() || rx!(r"^\0+$").is_match(&start) {
            return Ok(());
        }
        let data: PStr = [&start[..], &self.raf.read(8192)].concat().into();
        let n = data.len();
        // remove trailing nulls
        let data = rx!(r"\0+$").replace(&data, |_| PStr::EMPTY).unwrap_or(data);
        if n > 8190 || data.len() > 4095 {
            return Err("Corrupt file or unsupported InDesign version".into());
        }
        let msg = "Non-null padding at end of file";
        if self.out.is_none() {
            et.warn_minor(msg, 1);
        } else if !et.error_minor(msg, true) {
            self.written += data.len() as i64;
            self.write(&data)?;
        }
        Ok(())
    }

    /// Process an object with this header.
    fn process_object(&mut self, et: &mut ExifTool, header: PStr) -> Result<()> {
        let mut len = get32u(&header, 24);
        self.dump(et, len);
        let mut header = header.into_vec();
        let mut start = PStr::EMPTY; // the part that is written before the rest is copied
        // check for XMP if stream data is long enough
        // (56 bytes is just enough for XMP header)
        if len > 56 {
            start = self.raf.read_exact(56).ok_or("Unexpected end of file")?;
            if rx!(r#"^(....)<\?xpacket begin=(['"])\xef\xbb\xbf\2 id=(['"])W5M0MpCehiHzreSzNTczkc9d\3"#; "s")
                .is_match(&start)
            {
                self.found_xmp = true;
                start = self.process_xmp(et, &mut header, start.slice(..4), len - 4)?;
                len = 0; // we got the full stream (nothing left to read)
            } else {
                len -= 56; // we got 56 bytes of the stream
            }
        }
        // write object header and data
        self.write(&header)?;
        self.write(&start)?;
        if len != 0 {
            self.copy(len, "Truncated stream data")?;
        }
        self.written += if self.out.is_some() { 32 + start.len() as i64 + len } else { 0 };

        let trailer = self.raf.read_exact(32).ok_or("Unexpected end of file")?;
        if !trailer.starts_with(OBJECT_TRAILER) {
            return Err("Invalid object trailer".into());
        }
        if self.out.is_some() {
            // make sure object UID and ClassID are the same in the trailer
            if header[16..24] != trailer[16..24] {
                return Err("Non-matching object trailer".into());
            }
            // write object trailer
            self.write(OBJECT_TRAILER)?;
            self.write(&header[16..])?;
            self.written += 32;
        }
        Ok(())
    }

    /// Show the position of an object with the Verbose option, and its data on higher levels.
    fn dump(&mut self, et: &mut ExifTool, len: i64) {
        let verbose = et.verbose();
        if verbose == 0 {
            return;
        }
        let pos = self.raf.tell();
        outf!(et.options.text_out, "Contiguous object at offset 0x{pos:x} ({len} bytes):\n");
        if verbose > 2 {
            let data = self.raf.read(len.min(1024000));
            if !self.raf.seek(-(data.len() as i64), 1) {
                self.problem = Some(Failure::Silent);
            }
            et.verbose_dump(&data, DumpOpts { addr: Some(self.raf.tell()), ..DumpOpts::default() });
        }
    }

    /// Read the XMP in an object, after its first 56 bytes. Returns the new data of this
    /// object when writing. `len_word` is the length of the XMP according to the first bytes
    /// of the object, and `len` the length according to the header.
    fn process_xmp(&mut self, et: &mut ExifTool, header: &mut [u8], len_word: PStr, len: i64) -> Result<PStr> {
        let writing = self.out.is_some();
        // I have a sample where the XMP is 107 MB, and ActivePerl may run into
        // memory troubles (with its apparent 1 GB limit) if the XMP is larger
        // than about 400 MB, so guard against this
        if len > 300 * 1024 * 1024 {
            let msg = format!("Insanely large XMP ({:.0} MiB)", len as f64 / (1024 * 1024) as f64);
            if writing {
                if et.error_minor(msg, true) {
                    return Err(Failure::Silent);
                }
            } else if et.option("IgnoreMinorErrors").truthy() {
                et.warn(msg);
            } else {
                et.warn_minor(format!("{msg}. Ignored."), 1);
                return Err(Failure::Silent);
            }
        }
        // load and parse the XMP data
        self.raf.seek(-52, 1);
        let data = self.raf.read_exact(len).ok_or("Error reading XMP stream")?;
        let mut dir = DirInfo { data_pt: Some(data.clone()), parent: Some("IND".into()), ..DirInfo::default() }
            .with("NoDelete", 1); // do not allow this to be deleted when writing
        // validate xmp data length (should be same as length in header - 4)
        let word = <[u8; 4]>::try_from(&len_word[..]).unwrap_or_default();
        let xmp_len = i64::from(match self.stream_order {
            Order::Big => u32::from_be_bytes(word),
            _ => u32::from_le_bytes(word),
        });
        if xmp_len < len {
            dir.dir_len = Some(xmp_len);
        } else if xmp_len > len {
            self.problem = Some(Failure::Message(format!("Truncated XMP stream (missing {} bytes)", xmp_len - len)));
        }
        let tags = table("XMP::Main");
        if !writing {
            et.process_directory(&mut dir, tags);
            return Ok(PStr::EMPTY);
        }
        if let Some(problem) = self.problem.take() {
            return Err(problem);
        }
        // make sure that XMP is writable
        if get32u(header, 20) & 0x40000000 == 0 {
            return Err("XMP stream is not writable".into());
        }
        let xmp = et.write_directory(&mut dir, tags);
        if let Some(xmp) = xmp.as_ref().filter(|x| !x.is_empty()) {
            // write new xmp with leading length word
            let n = xmp.len() as u32;
            let word = if self.stream_order == Order::Big { n.to_be_bytes() } else { n.to_le_bytes() };
            // update header with new length and invalid checksum
            put32(i64::from(n) + 4, header, 24);
            put32(0xffffffff, header, 28);
            return Ok([&word[..], xmp].concat().into());
        }
        et.w.changed = 0; // didn't change anything
        if xmp.is_some() {
            et.warn("Can't delete XMP as a block from InDesign file");
        }
        // put length word back at start of stream
        Ok([&len_word[..], &data].concat().into())
    }
}

/// Sequence number of a master page.
fn sequence(page: &[u8]) -> u64 {
    page.get(264..272).and_then(|b| b.try_into().ok()).map_or(0, u64::from_le_bytes)
}
