// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DICOM.pm`: medical images in DICOM and ACR-NEMA files.
//!
//! A file is a list of elements, identified by two numbers (group and element). The type of an
//! element is its value representation (VR), two letters. It may be missing (implicit VR).

use crate::engine::binary::{get16u, get32u, read_value, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagRef;
use crate::engine::ExifTool;
use crate::perl::zlib::{Inflate, Status, Wrap};
use crate::perl::{PStr, Regex, Sv};
use crate::{pdata, rx, taginfo};

crate::subs! { "Image::ExifTool::DICOM" =>
    Process ProcessDICOM = process_dicom;
}

/// Length of an element that has a list of items, and ends with a special element.
const UNDEFINED_LENGTH: i64 = 0xffff_ffff;

/// Read a DICOM or ACR-NEMA file.
///
/// @perl Image::ExifTool::DICOM::ProcessDICOM
fn process_dicom(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // identify the DICOM or ACR-NEMA file
    let Some(start) = raf.read_exact(12) else { return 0 }; // save for ACR identification later
    if !raf.seek(128, 0) {
        return 0; // (skip to end of DICM header)
    }
    let Some(signature) = raf.read_exact(4) else { return 0 };
    let implicit = if signature == "DICM" {
        // file meta information transfer syntax is explicit little endian
        set_order(Order::Little);
        et.set_file_type_to(Some("DICOM"), None, None);
        false
    } else {
        let Some(implicit) = identify_acr(&start) else { return 0 };
        // rewind to start of file
        if !raf.seek(0, 0) {
            return 0;
        }
        et.set_file_type_to(Some("ACR"), None, None);
        implicit
    };
    let pos = raf.tell();
    let mut reader = Reader { et, raf, pos, implicit, transfer_syntax: PStr::EMPTY, group2_end: 0 };
    let reason = loop {
        if let Err(stop) = reader.read_element() {
            break stop;
        }
    };
    if let Stop::Corrupted = reason {
        et.warn("Error reading DICOM file (corrupted?)");
    }
    1
}

/// Test for a RAW DCM image (ACR-NEMA format, ie. no header). The byte order is set if it is
/// one. The result is true if elements don't have a VR.
fn identify_acr(data: &[u8]) -> Option<bool> {
    [Order::Little, Order::Big].into_iter().find_map(|order| {
        set_order(order);
        let group = get16u(data, 0);
        let element = get16u(data, 2);
        // expect group number to be small and even, and a low element number at start
        if !matches!(group, 2 | 4 | 6 | 8) || element > 0x20 {
            return None;
        }
        // look for explicit VR
        let vr = data.get(4..6).filter(|vr| is_vr(vr));
        let len = match vr {
            Some(vr) if has_long_length(vr) => {
                if get16u(data, 6) != 0 {
                    return None; // must be 2 zero bytes
                }
                get32u(data, 8)
            }
            Some(vr) => {
                if element == 0 && vr != b"UL" {
                    return None; // group length must be UL
                }
                get16u(data, 6)
            }
            None => get32u(data, 4),
        };
        // group length value must be 4 bytes, and the first element shouldn't be too long
        let is_valid = if element == 0 { len == 4 } else { len <= 64 };
        is_valid.then_some(vr.is_none())
    })
}

/// Is this a value representation?
fn is_vr(vr: &[u8]) -> bool {
    vr.len() == 2 && vr.iter().all(u8::is_ascii_uppercase)
}

/// Does this value representation have a 32-bit length in explicit VR syntax?
fn has_long_length(vr: &[u8]) -> bool {
    pdata!("DICOM.pm/vr32").contains(vr)
}

/// Why reading stopped.
enum Stop {
    /// This is the end of the file.
    EndOfFile,
    /// The file is damaged.
    Corrupted,
    /// Can't continue. There was a warning already.
    Failed,
}

struct Reader<'a> {
    et: &'a mut ExifTool,
    raf: Raf,
    /// Position in the file (not changed if the rest of the file is decompressed)
    pos: i64,
    /// Elements don't have a VR
    implicit: bool,
    /// Syntax of the elements after group 2 (empty once it is in effect)
    transfer_syntax: PStr,
    /// End of group 2, or 0 if it isn't known
    group2_end: i64,
}

impl Reader<'_> {
    fn read(&mut self, len: i64) -> Result<PStr, Stop> {
        let data = self.raf.read_exact(len).ok_or(Stop::Corrupted)?;
        self.pos += len;
        Ok(data)
    }

    /// Read an element and store its value.
    fn read_element(&mut self) -> Result<(), Stop> {
        let mut header = self.read(8).map_err(|_| Stop::EndOfFile)?;
        // implement the transfer syntax at the end of the group 2 data
        let is_end = get16u(&header, 0) != 2 || self.group2_end != 0 && self.pos > self.group2_end;
        if is_end && self.transfer_syntax.truthy() {
            let syntax = std::mem::take(&mut self.transfer_syntax);
            header = self.apply_transfer_syntax(&syntax, header)?;
        }
        let (group, element) = (get16u(&header, 0), get16u(&header, 2));
        let id = format!("{group:04X},{element:04X}");
        let mut vr = PStr::EMPTY;
        let mut len;
        if self.implicit || pdata!("DICOM.pm/implicitVR").contains(&id) {
            // treat everything as string if implicit VR because it
            // isn't worth it to generate the necessary VR lookup tables
            // for the thousands of defined data elements
            len = get32u(&header, 4);
        } else {
            vr = header.slice(4..6);
            if !is_vr(&vr) {
                return Err(Stop::Corrupted);
            }
            if has_long_length(&vr) {
                len = get32u(&self.read(4)?, 0);
                if vr == "SQ" {
                    len = 0; // just recurse into sequences
                }
            } else {
                len = get16u(&header, 6);
            }
        }
        let has_verbose = self.et.options.verbose.truthy();
        if len == UNDEFINED_LENGTH {
            len = 0; // don't read value if undefined length
            if has_verbose {
                // start list of items in verbose output
                self.et.vprint(0, format!("{}+ [List of items]\n", self.et.indent));
                self.et.indent += "| ";
            }
        }
        // read the element value
        let data = self.read(len)?;
        let (id, tag) = self.find_tag(id, group, element);
        // get VR from our tag information if implicit
        if let Some(t) = tag.as_ref().filter(|_| vr.is_empty()) {
            vr = t.str("VR").filter(PStr::truthy).unwrap_or("  ".into());
        }
        if element == 0 {
            vr = "UL".into(); // group length element is always unsigned long
        }
        self.store_value(group, element, &id, tag.as_ref(), &vr, data, len);
        // stop indenting for list if we reached EndOfItems tag
        if has_verbose && id == "FFFE,E00D" {
            let len = self.et.indent.len();
            self.et.indent.truncate(if len < 2 { len } else { len - 2 });
        }
        Ok(())
    }

    /// Change the syntax of elements. This returns the header of the element that is being
    /// read, because it is compressed in deflated files.
    ///
    /// 1.2.840.10008.1.2 = implicit VR little endian,
    /// 1.2.840.10008.1.2.2 = explicit VR big endian,
    /// 1.2.840.10008.1.2.x = explicit VR little endian,
    /// 1.2.840.10008.1.2.1.99 = deflated
    fn apply_transfer_syntax(&mut self, syntax: &PStr, header: PStr) -> Result<PStr, Stop> {
        let Some(c) = rx!(r"^1\.2\.840\.10008\.1\.2(\.\d+)?(\.\d+)?").captures(syntax) else {
            self.et.warn([b"Unrecognized transfer syntax ", &syntax[..]].concat());
            return Err(Stop::Corrupted);
        };
        match (c.get(1), c.get(2)) {
            (None, _) => self.implicit = true,
            (Some(b".2"), _) => {
                set_order(Order::Big);
            }
            (Some(b".1"), Some(b".99")) => return self.inflate(),
            _ => {}
        }
        Ok(header)
    }

    /// Decompress the rest of the file, starting with the current element.
    fn inflate(&mut self) -> Result<PStr, Stop> {
        if !self.raf.seek(-8, 1) {
            return Err(Stop::Corrupted);
        }
        // (DICOM deflated data doesn't have the zlib header - ref 3)
        let mut stream = Inflate::new(Wrap::Raw);
        let mut data = Vec::new();
        loop {
            let part = self.raf.read(65536);
            if part.is_empty() {
                break;
            }
            let (out, status) = stream.inflate(&part);
            if status == Status::DataError {
                self.et.warn("Error inflating compressed data stream");
                return Err(Stop::Failed);
            }
            data.extend_from_slice(&out);
            if status == Status::StreamEnd {
                break;
            }
        }
        self.raf = Raf::from_data(data);
        // re-read start of stream (now decompressed)
        self.raf.read_exact(8).ok_or(Stop::Corrupted)
    }

    /// Find the definition of an element. IDs in the table may have "x" for a wildcard. This
    /// makes a definition if the Unknown option is set.
    fn find_tag(&self, id: String, group: i64, element: i64) -> (String, Option<TagRef>) {
        let main = table("DICOM::Main");
        if let Some(tag) = main.info(&*id) {
            return (id, Some(tag));
        }
        // patterns: '60xx,1203', '0020,31xx', '0028,04x2', '1000,xxx0', '1010,xxxx'
        for range in [2..4, 7..9, 7..8, 5..8, 5..9] {
            let mut pattern = id.clone();
            pattern.replace_range(range.clone(), &"x".repeat(range.len()));
            if let Some(tag) = main.info(&*pattern) {
                return (pattern, Some(tag));
            }
        }
        if !self.et.options.unknown.truthy() {
            return (id, None);
        }
        // create tag info hash for unknown elements
        let (name, description) = if element == 0 {
            // element zero is group length
            (format!("Group{group:04X}_Length"), format!("Group {group:04X} Length"))
        } else {
            (format!("DICOM_{group:04X}_{element:04X}"), format!("DICOM {group:04X},{element:04X}"))
        };
        let info = taginfo! { "Name" => name, "Description" => description, "Unknown" => 1 };
        let tag = add_tag_to_table(main, &*id, info, false);
        (id, Some(tag))
    }

    /// Convert the value of an element, and store it.
    #[allow(clippy::too_many_arguments)]
    fn store_value(
        &mut self,
        group: i64,
        element: i64,
        id: &str,
        tag: Option<&TagRef>,
        vr: &PStr,
        mut data: PStr,
        len: i64,
    ) {
        let mut format = pdata!("DICOM.pm/dicomFormat").lookup(vr).map(|f| f.to_pstr());
        // remove trailing space used to pad to an even number of characters
        if format.is_none() && data.len().is_multiple_of(2) {
            data = remove(rx!(r" $"), data);
        }
        let val = if len > 1024 {
            // treat large data elements as binary data
            self.binary_value(tag, &data, len)
        } else if let Some(f) = &format {
            read_value(&data, 0, f, None, Some(len))
        } else {
            format = Some("string".into());
            string_value(tag, vr, &data, len).into()
        };
        // save the group 2 end position and transfer syntax
        match (group, element) {
            (2, 0) => self.group2_end = self.pos + val.to_int(),
            (2, 0x10) => self.transfer_syntax = val.to_pstr(),
            _ => {}
        }
        // handle the new tag information
        let parms = Parms {
            data_pos: Some(self.pos - len),
            format,
            extra: Some(format!(" ({vr})").into()),
            ..Parms::at(&data, 0, len)
        };
        self.et.handle_tag_with(table("DICOM::Main"), id, val, parms);
    }

    /// Binary data, or a description of it if it wasn't requested.
    fn binary_value(&self, tag: Option<&TagRef>, data: &PStr, len: i64) -> Sv {
        let name = tag.map_or_else(|| b"unknown".to_vec(), |t| t.name().to_ascii_lowercase());
        let is_requested = self.et.req_tag_lookup.contains(&name[..])
            || self.et.options.binary.truthy() && !self.et.excl_tag_lookup.contains(&name[..]);
        if is_requested { Sv::bin(data) } else { Sv::bin(format!("Binary data {len} bytes")) }
    }
}

/// Remove what matches a regular expression.
fn remove(re: &Regex, s: PStr) -> PStr {
    re.replace(&s, |_| PStr::EMPTY).unwrap_or(s)
}

/// Convert a value that isn't a number.
fn string_value(tag: Option<&TagRef>, vr: &PStr, data: &PStr, len: i64) -> PStr {
    let val = data.clone();
    match vr.as_bytes() {
        // date values
        b"DA" => rx!(r"^ *(\d{4})(\d{2})(\d{2})")
            .replace(&val, |c| format!("{}:{}:{}", c.text(1), c.text(2), c.text(3)).into())
            .unwrap_or(val),
        // time values
        b"TM" => rx!(r"^ *(\d{2})(\d{2})(\d{2}[^ ]*)")
            .replace(&val, |c| [&c[1], &c[2], &c[3]].join(&b':').into())
            .unwrap_or(val),
        // date/time values
        b"DT" => rx!(r"^ *(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2}[^ ]*)")
            .replace(&val, |c| {
                [[&c[1], &c[2], &c[3]].join(&b':'), [&c[4], &c[5], &c[6]].join(&b':')].join(&b' ').into()
            })
            .unwrap_or(val),
        // convert attribute tag ID to hex format
        b"AT" if len == 4 => format!("{:04X},{:04X}", get16u(data, 0), get16u(data, 2)).into(),
        b"UI" => {
            let val = val.before_null(); // truncate at null
            if let Some(tag) = tag {
                // add PrintConv to translate registered UID's
                let uids = pdata!("Image::ExifTool::DICOM::uid");
                if uids.contains(&val) {
                    tag.set("PrintConv", uids.to_sv());
                }
                if !tag.has("Hidden") {
                    tag.set("Hidden", ""); // (don't add PrintConv to -listx output)
                }
            }
            val
        }
        // leading/trailing spaces not significant
        b"AE" | b"CS" | b"DS" | b"IS" | b"LO" | b"PN" | b"SH" => remove(rx!(r"^ +"), remove(rx!(r" +$"), val)),
        // trailing spaces not significant
        b"LT" | b"ST" | b"UT" => remove(rx!(r" +$"), val),
        _ => val,
    }
}
