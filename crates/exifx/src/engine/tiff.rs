// SPDX-License-Identifier: GPL-3.0-or-later
//! TIFF files, and TIFF data in other files (EXIF).

use super::binary::{get16u, get32u, get8u, put16, put32, set32, set_byte_order, Order};
use super::dirinfo::DirInfo;
use super::out::OutFile;
use super::raf::Raf;
use super::table::{get_tag_table, require, table, Table};
use super::ExifTool;
use crate::data::Kind;
use crate::formats::sony::finish_arw;
use crate::formats::{bigtiff, geotiff};
use crate::perl::{PStr, Sv};
use crate::write::canon_raw::write_cr2;
use crate::write::image_data::ImageData;
use crate::write::writer::copy_block;
use crate::{pdata, rx};
use std::cell::RefCell;
use std::rc::Rc;

/// First bytes of Panasonic RW2 and RWL files after the TIFF header.
const RW2_MAGIC: &[u8; 16] = b"\x88\xe7\x74\xd8\xf8\x25\x1d\x4d\x94\x7a\x6e\x77\x82\x2b\x5d\x6a";

/// The start of TIFF data.
pub struct TiffHeader {
    /// The header with an optional signature, or all data if it isn't read from a file.
    pub data: PStr,
    pub base: i64,
    /// Byte order: "II" or "MM".
    pub order: PStr,
    /// Number that identifies the format: 0x2a for TIFF, but some RAW formats have their own.
    pub identifier: i64,
    /// Offset of the first IFD.
    pub offset: i64,
    /// Type of TIFF data (APP1, TIFF, NEF...).
    pub file_type: PStr,
    pub table: Option<Table>,
    pub raf: Option<Raf>,
    /// Signature of Canon RAW files.
    pub canon_sig: Option<PStr>,
    /// Other signature after the header.
    pub other_sig: Option<PStr>,
    /// Was there an error while copying the data before the header?
    pub write_error: bool,
}

impl ExifTool {
    /// `$self->ProcessTIFF($dirInfo, $table)`: read or write TIFF data, from a file (`raf`) or
    /// from memory. `Parent` is the type of the data. The table for the first IFD is EXIF by
    /// default. Returns 1 if this looks like valid TIFF data, 0 if not, and -1 if there was a
    /// write error. This may be called while other EXIF is being processed.
    ///
    /// @perl Image::ExifTool::ProcessTIFF, Image::ExifTool::ProcessEXIF
    pub fn process_tiff(&mut self, dir: &mut DirInfo, table: Option<Table>) -> i64 {
        let (data, pos) = (self.exif_data.clone(), self.exif_pos);
        let result = self.do_process_tiff(dir, table);
        // restore original EXIF information (in case this is nested)
        if data.is_some() {
            self.exif_data = data;
            self.exif_pos = pos;
        }
        result
    }

    /// Process TIFF data as an embedded document.
    ///
    /// @perl Image::ExifTool::ProcessSubTIFF
    fn process_sub_tiff(&mut self, dir: &mut DirInfo, table: Option<Table>) -> i64 {
        self.next_doc();
        let result = self.process_tiff(dir, table);
        self.doc_num = Sv::Undef;
        result
    }

    /// @perl Image::ExifTool::DoProcessTIFF
    fn do_process_tiff(&mut self, dir: &mut DirInfo, given_table: Option<Table>) -> i64 {
        let mut header = match self.read_tiff_header(dir, given_table) {
            Ok(h) => h,
            Err(result) => return result,
        };
        let writing = dir.out_file.is_some();
        // (accommodate CR3 images which have a TIFF directory with ExifIFD at the top level)
        let mut name = dir.name();
        if name != "ExifIFD" && name != "GPS" {
            name = "IFD0".into();
        }
        match header.table.filter(|t| t.group(0) != "EXIF") {
            None => {
                if !writing {
                    self.found_tag("ExifByteOrder", &header.order);
                }
                self.set("ExifByteOrder", &header.order);
            }
            // (for writing CR3 maker notes)
            Some(t) if t.group(0) == "MakerNotes" => name = t.group(0),
            Some(t) => name = t.group(1),
        }
        if self.is_dump() {
            let endian = if header.order == "II" { "Little" } else { "Big" };
            let tip = format!(
                "Byte order: {endian} endian\nIdentifier: 0x{:04x}\n{name} offset: 0x{:04x}",
                header.identifier, header.offset
            );
            self.hdump(header.base, 8, "TIFF header", Some(&tip), 0, None);
        }
        // remember where we found the TIFF data (APP1, APP3, TIFF, NEF, etc...)
        self.tiff_type = header.file_type.clone();

        let ifd_table = *header.table.get_or_insert_with(|| table("Exif::Main"));
        let len = header.data.len() as i64;
        let mut ifd = DirInfo {
            base: Some(header.base),
            data_pt: Some(header.data.clone()),
            data_len: Some(len),
            data_pos: Some(0),
            dir_start: Some(header.offset),
            dir_len: Some(len - header.offset),
            raf: header.raf.clone(),
            dir_name: Some(name),
            parent: Some(header.file_type.clone()),
            multi: dir.multi,
            ..DirInfo::default()
        };
        if writing {
            ifd.image_data = ImageData::Main; // (copy main image data later)
            return self.rewrite_tiff(dir, &header, ifd, ifd_table);
        }
        self.process_directory(&mut ifd, ifd_table);
        self.finish_tiff(header.raf.as_ref());
        1
    }

    /// What must be done after reading all IFDs.
    fn finish_tiff(&mut self, raf: Option<&Raf>) {
        // process GeoTiff information if available
        if self.value.get(&b"GeoTiffDirectory"[..]).is_some_and(Sv::truthy) {
            geotiff::process_geotiff(self);
        }
        // process information in recognized trailers
        if let Some(raf) = raf {
            let mut trailer = self.identify_trailer(raf, 0);
            if let Some(t) = &mut trailer {
                // scan to find AFCP if necessary (Note: we are scanning
                // from a random file position in the TIFF)
                t.set("ScanForTrailer", 1);
                self.process_trailers(t);
            }
            // dump any other known trailer (eg. A100 RAW Data)
            let known = self.get("KnownTrailer");
            if self.is_dump() && known.truthy() {
                raf.seek(0, 2);
                let start = known.get("Start").to_int();
                // account for other trailers
                let len = raf.tell() - start - trailer.and_then(|t| t.offset).unwrap_or(0);
                if len > 0 {
                    self.hdump(start, len, &format!("[{}]", known.get("Name").to_text()), None, 0, None);
                }
            }
        }
        // update FileType if necessary now that we know more about the file
        let file_type = self.str("FileType");
        if self.flag("DNGVersion") && self.file_type == "TIFF" && file_type != "DNG" && file_type != "GPR" {
            // override whatever FileType we set since we now know it is DNG
            self.tiff_type = "DNG".into();
            self.override_file_type("DNG", None, None);
        }
        if self.tiff_type == "TIFF" {
            self.found_page_count();
        } else if self.tiff_type == "NRW" && self.value.get(&b"NEFLinearizationTable"[..]).is_some_and(Sv::truthy) {
            // fix NEF type if misidentified as NRW
            self.tiff_type = "NEF".into();
            self.override_file_type("NEF", None, None);
        }
        let a100 = self.get("A100DataOffset");
        if let Some(raf) = raf.filter(|_| self.image_hash.is_some() && a100.truthy()) {
            if raf.seek(a100.to_int(), 0) {
                self.image_data_hash(raf, None, Some("A100"), false);
            }
        }
    }

    fn found_page_count(&mut self) {
        if self.flag("MultiPage") {
            let count = self.get("PageCount");
            self.found_tag("PageCount", count);
        }
    }

    // ---- writing ----------------------------------------------------------------------

    /// Rewrite the image. Returns 1, or -1 if there was a write error.
    fn rewrite_tiff(&mut self, dir: &DirInfo, header: &TiffHeader, mut ifd: DirInfo, table: Table) -> i64 {
        let Some(out) = dir.out_file.clone() else { return -1 };
        let mut ok = !header.write_error;
        if dir.flag("NoTiffEnd") {
            self.delete("TIFF_END");
        } else {
            // initialize this so it will be updated by the writer of the IFDs
            self.set("TIFF_END", 0);
        }
        if header.canon_sig.is_some() {
            // write Canon CR2 specially because it has a header we want to preserve,
            // and possibly trailers added by the Canon utilities and/or PhotoMechanic
            ifd.out_file = Some(out.clone());
            require("Image::ExifTool::CanonRaw");
            ok &= write_cr2(self, &mut ifd, table) != 0;
        } else {
            ok = self.write_tiff_data(header, &mut ifd, table, &out, ok);
        }
        // make local copy of this now (it may be reset when processing trailers)
        let end = self.get("TIFF_END");
        self.delete("TIFF_END");
        // rewrite trailers if they exist
        if let Some(raf) = header.raf.as_ref().filter(|_| ok && end.truthy()) {
            ok = self.rewrite_tiff_trailers(raf, &out, end.to_num());
        }
        self.check_dng_version();
        if ok { 1 } else { -1 }
    }

    /// Write the TIFF header, the IFDs and the image data. Returns false if there was an error,
    /// also if there was one before (`ok`).
    fn write_tiff_data(
        &mut self,
        header: &TiffHeader,
        ifd: &mut DirInfo,
        table: Table,
        out: &OutFile,
        mut ok: bool,
    ) -> bool {
        // write TIFF header (8 bytes [plus optional signature] followed by IFD)
        let sig = match &header.other_sig {
            _ if header.file_type == "EXIF" => "ExifMeta".into(), // force this signature for all EXIF files
            Some(sig) => sig.clone(),
            None => PStr::EMPTY,
        };
        let offset = 8 + sig.len() as i64;
        // construct tiff header
        let new_header = [&header.data.substr(0, 4)[..], &set32(offset), &sig].concat();
        let new_header = Rc::new(RefCell::new(new_header));
        ifd.set("NewDataPos", offset);
        ifd.header = Some(new_header.clone());
        // preserve padding between image data blocks in ORF images
        // (otherwise dcraw has problems because it assumes fixed block spacing)
        if header.file_type == "ORF" || header.identifier != 0x2a {
            ifd.set("PreserveImagePadding", 1);
        }
        match self.write_directory(ifd, table) {
            None => ok = false,
            Some(data) if data.is_empty() => {}
            Some(data) => {
                // update header length in case more was added
                let len = new_header.borrow().len() as i64;
                if len != 8 {
                    put32(len, &mut new_header.borrow_mut(), 4);
                    // also update preview fixup if necessary
                    if let Some(preview) = &self.w.preview_info {
                        preview.fixup.add_start(len - 8);
                    }
                }
                if self.tiff_type == "ARW" && ok {
                    // write any required ARW trailer and patch other ARW quirks
                    // (this copies the image data as well)
                    require("Image::ExifTool::Sony");
                    let image_data = std::mem::take(&mut ifd.image_data);
                    if let Err(problem) = finish_arw(self, out, data, image_data.blocks()) {
                        self.error(problem);
                    }
                } else {
                    ok &= out.write(&*new_header.borrow()) && out.write(&data);
                }
            }
        }
        // copy over image data now if necessary
        match ifd.image_data.blocks() {
            Some(blocks) if ok => self.copy_image_data(blocks, out),
            _ => ok,
        }
    }

    /// Copy or rewrite everything after the end of the TIFF data. Returns false if there was an
    /// error. (The end isn't a whole number if the size of the image data isn't one.)
    fn rewrite_tiff_trailers(&mut self, raf: &Raf, out: &OutFile, end: f64) -> bool {
        let mut ok = raf.seek(0, 2);
        let mut extra = raf.tell() as f64 - end;
        let mut end_pos = end as i64;
        let mut trailer = None;
        // check for trailer and process if possible
        if extra > 12.0 {
            raf.seek(end_pos, 0); // seek back to end of image
            trailer = self.identify_trailer(raf, 0);
        }
        if let Some(t) = &mut trailer {
            t.out_file = Some(OutFile::mem()); // rewrite trailer(s)
            t.set("ScanForTrailer", 1); // scan for AFCP if necessary
            self.set("TrailerStart", Sv::Num(end));
            // rewrite all trailers to buffer
            if self.process_trailers(t) != 0 {
                // calculate unused bytes before trailer
                extra = t.pos_after(end);
            } else {
                trailer = None;
                ok = false;
            }
        }
        // ignore a single zero byte if used for padding
        if extra > 0.0 && end_pos & 1 != 0 {
            ok &= raf.seek(end_pos, 0);
            match raf.read_exact(1) {
                Some(b) if b == b"\0"[..] => {
                    extra -= 1.0;
                    end_pos += 1;
                }
                Some(_) => {}
                None => ok = false,
            }
        }
        if extra > 0.0 {
            ok &= self.copy_unknown_trailer(raf, out, end_pos, extra);
        }
        // write trailer buffer if necessary
        if let Some(t) = &trailer {
            ok &= self.write_trailer_buffer(t, out);
        }
        // add any new trailers we are creating
        if let Some(new) = self.add_new_trailers(None, &[]) {
            ok &= out.write(&new);
        }
        ok
    }

    /// Copy the data between the end of the image and the known trailers, unless the trailers
    /// are deleted or the data is blank. Returns false if there was an error.
    fn copy_unknown_trailer(&mut self, raf: &Raf, out: &OutFile, start: i64, exact_size: f64) -> bool {
        let known = self.get("KnownTrailer");
        // (a part of a byte can't be copied)
        let size = exact_size.ceil() as i64;
        let is_whole = exact_size.fract() == 0.0;
        let bytes = Sv::Num(exact_size);
        if self.w.deletes("Trailer") && !known.truthy() {
            self.vprint(0, format!("  Deleting unknown trailer ({bytes} bytes)\n"));
            self.w.changed += 1;
            return true;
        }
        if known.truthy() {
            self.vprint(0, format!("  Copying {} ({bytes} bytes)\n", known.get("Name").to_text()));
            let found = raf.seek(start, 0);
            return copy_block(raf, out, size).is_ok() && found && is_whole;
        }
        let found = raf.seek(start, 0);
        // preserve unknown trailer only if it contains non-null data
        // (Photoshop CS adds a trailer with 2 null bytes)
        let mut left = size;
        while left > 0 {
            let n = left.min(65536);
            let Some(data) = raf.read_exact(n).filter(|_| is_whole || left > n) else { return false };
            if data.iter().any(|b| *b != 0) {
                self.vprint(0, format!("  Preserving unknown trailer ({bytes} bytes)\n"));
                // copy the trailer since it contains non-null data
                let written = (left == size || out.write(vec![0; (size - left) as usize])) && out.write(&data);
                return written && copy_block(raf, out, left - n).is_ok() && found && is_whole;
            }
            left -= n;
        }
        self.vprint(0, format!("  Deleting blank trailer ({bytes} bytes)\n"));
        found
    }

    /// Check that the version of a DNG file is one that is known (currently up to 1.7).
    fn check_dng_version(&mut self) {
        let version = self.get("DNGVersion");
        if !version.truthy() {
            return;
        }
        let version = version.to_pstr();
        let known = rx!(r"^(\d+) (\d+)").captures(&version).is_some_and(|c| {
            Sv::from([&c[1], b".", &c[2]].concat()).to_num() <= 1.7
        });
        if !known {
            let version: Vec<u8> = version.iter().map(|b| if *b == b' ' { b'.' } else { *b }).collect();
            self.error_minor([b"DNG Version ", &version[..], b" not yet tested"].concat(), true);
        }
    }

    // ---- the header -------------------------------------------------------------------

    /// Read the header, identify the type of the file, and set the byte order. The error is
    /// the result of [`ExifTool::process_tiff`] if the data shouldn't be processed any further.
    fn read_tiff_header(&mut self, dir: &mut DirInfo, table: Option<Table>) -> Result<TiffHeader, i64> {
        let mut raf = dir.raf.clone();
        let base = dir.base();
        let mut write_error = false;
        if let Some(file) = &raf {
            if !self.read_exif_block(dir, file, &mut write_error)? {
                raf = None;
            }
        } else {
            self.copy_exif_block(dir);
        }
        let data = match self.exif_data.clone() {
            Some(data) => data,
            None => {
                // create TIFF information from scratch
                // (set default byte order for creating new GPS in CR3 images)
                let default = if dir.name() == "GPS" { Order::parse(self.str("SaveExifByteOrder")) } else { None };
                let order = self.set_preferred_byte_order(default);
                let data: &[u8; 8] = match order {
                    Order::Big => b"MM\0\x2a\0\0\0\x08",
                    Order::Little => b"II\x2a\0\x08\0\0\0",
                };
                self.exif_data = Some(data.into());
                data.into()
            }
        };
        self.exif_pos = Some(base + self.base);
        self.first_exif_pos = self.first_exif_pos.or(self.exif_pos);

        // set byte ordering
        let order = data.substr(0, 2);
        if !set_byte_order(&order) {
            return Err(0);
        }
        // identifier is 0x2a for TIFF, but various files use different values
        // (RW2/RWL=0x55, HDP=0xbc, BTF=0x2b, ORF=0x4f52/0x5352/0x????)
        let identifier = get16u(&data, 2);
        let file_type = dir.parent();
        if file_type == "APP1" && identifier != 0x2a {
            self.warn("Invalid magic number in EXIF TIFF header");
        }
        // get offset to IFD0
        let offset = get32u(&data, 4);
        if data.len() < 8 || offset < 8 {
            return Err(0);
        }
        let mut header = TiffHeader {
            data,
            base,
            order,
            identifier,
            offset,
            file_type,
            table,
            raf,
            canon_sig: None,
            other_sig: None,
            write_error,
        };
        if let Some(raf) = header.raf.clone() {
            self.identify_tiff(dir, &mut header, &raf)?;
        }
        Ok(header)
    }

    /// Read the header from the file, or all data of an EXIF file so that it can be copied as
    /// a block. Returns false if a new EXIF file must be created.
    fn read_exif_block(&mut self, dir: &DirInfo, raf: &Raf, write_error: &mut bool) -> Result<bool, i64> {
        let base = dir.base();
        match &dir.out_file {
            Some(out) => {
                if !raf.seek(0, 0) {
                    return Err(0);
                }
                if base != 0 {
                    let before = raf.read_exact(base).ok_or(0)?;
                    *write_error = !out.write(&before);
                }
            }
            None if !raf.seek(base, 0) => return Err(0),
            None => {}
        }
        // extract full EXIF block (for block copy) from EXIF file
        let is_exif = dir.parent() == "EXIF";
        let amount = if is_exif { 65536 * 8 } else { 8 };
        // (this must be a copy: if a value is read from the same place and changed, that isn't seen here)
        let mut data = PStr::from(raf.read(amount).to_vec());
        let n = data.len() as i64;
        if n < 8 {
            if n != 0 || dir.out_file.is_none() || !is_exif {
                return Err(0);
            }
            self.exif_data = None;
            return Ok(false);
        }
        if n > 8 {
            raf.seek(8, 0);
            if n == amount {
                data = data.substr(0, 8);
                self.warn("EXIF too large to extract as a block"); // (shouldn't happen)
            }
        }
        self.exif_data = Some(data);
        Ok(true)
    }

    /// Save a copy of EXIF data from memory.
    fn copy_exif_block(&mut self, dir: &DirInfo) {
        let writing = dir.out_file.is_some();
        self.exif_data = match dir.data_pt.as_ref().filter(|d| !d.is_empty()) {
            Some(data) => {
                let start = dir.start();
                let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
                if self.verbose() != 0 && self.indent.len() > 2 && !writing {
                    self.verbose_dir("TIFF", None, None);
                }
                // (create from scratch if there is no data, or if it starts after the end)
                ((len > 0 || !writing) && start <= data.len() as i64).then(|| data.substr(start, len))
            }
            None => (!writing).then_some(PStr::EMPTY),
        };
    }

    /// Repair an integer in the data of a directory. The change is seen wherever this data is used
    /// (see [`Patches`](super::patches::Patches)).
    pub fn patch16(&mut self, dir: &mut DirInfo, pos: i64, val: i64) {
        let Ok(pos) = usize::try_from(pos) else { return };
        let mut new = [0; 2];
        put16(val, &mut new, 0);
        dir.data_pt = Some(self.patches.change(&dir.data(), pos, &new));
    }

    /// Find out the type of a file from its header, and set the FileType tag.
    fn identify_tiff(&mut self, dir: &mut DirInfo, header: &mut TiffHeader, raf: &Raf) -> Result<(), i64> {
        let base = header.base;
        let file_type = header.file_type.to_text().into_owned();
        // check for canon or EXIF signature
        // (Canon CR2 images should have an offset of 16, but it may be
        //  greater if edited by PhotoMechanic)
        if header.identifier == 0x2a && header.offset >= 16 {
            let sig = raf.read_exact(8).ok_or(0)?;
            header.data = [&header.data[..], &sig].concat().into();
            self.exif_data = Some(header.data.clone());
            if sig == "ExifMeta" {
                header.file_type = "EXIF".into();
                self.set_file_type_to(Some("EXIF"), None, None);
                header.other_sig = Some(sig);
            } else if sig.starts_with(b"CR\x02\0") || sig.starts_with(b"\xba\xb0\xac\xbb") {
                header.file_type = if sig.starts_with(b"CR") { "CR2" } else { "Canon 1D RAW" }.into();
                header.canon_sig = Some(sig);
            } else {
                return self.set_tiff_file_type(dir, header);
            }
            self.hdump(base + 8, 8, &format!("[{} header]", header.file_type), None, 0, None);
        } else if header.identifier == 0x55 && matches!(&file_type[..], "RAW" | "RW2" | "RWL" | "TIFF") {
            // panasonic RAW, RW2 or RWL file
            // test for RW2/RWL magic number
            let magic = if header.offset >= 0x18 { raf.read(16) } else { PStr::EMPTY };
            if magic[..] == RW2_MAGIC[..] {
                if file_type != "RWL" {
                    header.file_type = "RW2".into();
                }
                self.hdump(base + 8, 16, "[RW2/RWL header]", None, 0, None);
                header.other_sig = Some(magic); // save signature for writing
            } else {
                header.file_type = "RAW".into();
            }
            header.table = get_tag_table("Image::ExifTool::PanasonicRaw::Main");
        } else if file_type == "TIFF" {
            self.identify_other_magic(dir, header, raf)?;
        } else if file_type == "ARW" {
            self.low_priority_dir.insert("IFD1".into()); // lower priority of IFD1 tags in ARW files
        }
        self.set_tiff_file_type(dir, header)
    }

    /// Identify the formats which have their own magic number instead of 0x2a.
    fn identify_other_magic(&mut self, dir: &mut DirInfo, header: &mut TiffHeader, raf: &Raf) -> Result<(), i64> {
        match header.identifier {
            // this looks like a BigTIFF image
            0x2b => {
                raf.seek(0, 0);
                if bigtiff::process_btf(self, dir) != 0 {
                    self.found_page_count();
                    return Err(1);
                }
            }
            // Olympus ORF image (set FileType now because base type is 'ORF')
            0x4f52 | 0x5352 => {
                header.file_type = "ORF".into();
                self.set_file_type_to(Some("ORF"), None, None);
            }
            0x4352 => header.file_type = "DCP".into(),
            n if header.order == "II" && n & 0xff == 0xbc => {
                header.file_type = "HDP".into(); // Windows HD Photo file
                let version = get8u(&header.data, 3);
                if version > 1 {
                    self.error(format!("Windows HD Photo version {version} files not yet supported"));
                    return Err(1);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// We have a valid TIFF (or whatever) file: set its type.
    fn set_tiff_file_type(&mut self, dir: &DirInfo, header: &TiffHeader) -> Result<(), i64> {
        let ty = &header.file_type;
        if !ty.is_empty() && !self.value.get(&b"FileType"[..]).is_some_and(Sv::truthy) {
            // use file extension to pre-determine type if extension is TIFF-based or type is RAW
            let known = is_tiff_based(ty) || ty.windows(3).any(|w| w == b"RAW");
            let ty = ty.to_text();
            self.set_file_type_to(known.then_some(&ty[..]), None, None);
        }
        // don't process file if FastScan > 2
        if dir.out_file.is_none() && self.options.fast_scan.to_num() > 2.0 {
            return Err(1);
        }
        Ok(())
    }
}

/// Is this file type based on TIFF?
fn is_tiff_based(file_type: &PStr) -> bool {
    let types = pdata!("Image::ExifTool::fileTypeLookup");
    let entry = types.lookup(file_type).and_then(|n| match n.kind() {
        Kind::List => Some(n),
        _ => types.lookup(n.bytes()), // (the same as another type)
    });
    let base = entry.and_then(|n| n.at(0)).and_then(|n| match n.kind() {
        Kind::List => n.at(0), // (the first of several possible types)
        _ => Some(n),
    });
    base.is_some_and(|b| b.bytes() == b"TIFF")
}

/// Table for the functions that are called to process a file or a directory.
fn optional(table: Table) -> Option<Table> {
    Some(table).filter(|t| !t.is_none())
}

/// Write TIFF data to memory.
///
/// @perl Image::ExifTool::WriteTIFF
fn write_tiff(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    let out = OutFile::mem();
    dir.out_file = Some(out.clone());
    (et.process_tiff(dir, optional(table)) > 0).then(|| out.data())
}

crate::subs! { "Image::ExifTool" =>
    Process ProcessTIFF = |et, dir, table| et.process_tiff(dir, optional(table));
    Process ProcessEXIF = |et, dir, table| et.process_tiff(dir, optional(table));
    Process DoProcessTIFF = |et, dir, table| et.do_process_tiff(dir, optional(table));
    Process ProcessSubTIFF = |et, dir, table| et.process_sub_tiff(dir, optional(table));
    Write WriteTIFF = write_tiff;
}
