// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `TNEF.pm`: Transport Neutral Encapsulation Format, the "winmail.dat" files of
//! Microsoft Outlook. They contain attributes of a message and its attachments, some of
//! which consist of properties in a format of their own.

use super::asf::get_guid;
use crate::engine::binary::{get16u, get32u, le16, le32, read_value, set_order, Order, Pos};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, make_tag_name, table, Table};
use crate::engine::tag::{TagId, TagInfo};
use crate::engine::ExifTool;
use crate::perl::pstr::substr_from;
use crate::perl::regex::split_words;
use crate::perl::{num, PStr, Sv};
use crate::{pdata, psprintf, rx};

/// Start of the data that the first back references of compressed text refer to.
const RTF_DICTIONARY: &[u8] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}\
    {\\f0\\fnil \\froman \\fswiss \\fmodern \
    \\fscript \\fdecor MS Sans SerifSymbolArialTimes\
    \x20New RomanCourier{\\colortbl\\red0\\green0\\blue0\
    \r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";

/// Values with no data are extracted at most this many times. (ExifTool has no limit, but it
/// can't finish such files.)
const MAX_NULLS: i64 = 100_000;

/// ExifTool has empty values for numbers behind the end of the data. If there are more of them, they
/// are left out. (Their number may be up to 4 billion, for which ExifTool takes hours.)
const MAX_MISSING: i64 = 1_000_000;

/// Decompress RTF text (ref <https://metacpan.org/pod/Mail::Exchange::Message>). Returns an
/// empty string on error.
///
/// @perl Image::ExifTool::TNEF::DecompressRTF
fn decompress_rtf(et: &mut ExifTool, data: &[u8]) -> PStr {
    if data.len() <= 16 {
        return PStr::EMPTY;
    }
    match le32(data, 8) {
        0x414c_454d => return substr_from(data, 16).into(),
        0x7546_5a4c => {}
        comp => {
            et.warn(format!("Unknown RTF compression 0x{comp:x}"));
            return PStr::EMPTY;
        }
    }
    let mut dict = RTF_DICTIONARY.to_vec();
    let mut dict_pos = dict.len();
    let mut out = Vec::new();
    let mut add = |dict: &mut Vec<u8>, ch: u8| {
        match dict.get_mut(dict_pos % 4096) {
            Some(b) => *b = ch,
            None => dict.push(ch),
        }
        dict_pos += 1;
        out.push(ch);
        dict_pos % 4096
    };
    let mut bytes = data[16..].iter().copied();
    let mut next = RTF_DICTIONARY.len(); // next position to write in the dictionary
    'data: while let Some(control) = bytes.next() {
        for bit in 0..8 {
            let Some(first) = bytes.next() else { break 'data };
            if control & (1 << bit) == 0 {
                next = add(&mut dict, first);
                continue;
            }
            let Some(second) = bytes.next() else { break 'data };
            let reference = usize::from(u16::from_be_bytes([first, second]));
            let offset = reference >> 4;
            if offset == next || offset >= dict.len() {
                break 'data;
            }
            for i in offset..offset + (reference & 0x0f) + 2 {
                let ch = dict.get(i % 4096).copied().unwrap_or_default();
                next = add(&mut dict, ch);
            }
        }
    }
    out.into()
}

/// Reader for the properties of a message or an attachment.
struct Properties<'a> {
    data: &'a PStr,
    data_pos: i64,
    len: i64,
    pos: i64,
    table: Table,
}

/// Type of a property.
struct PropType {
    code: i64,
    /// Name of the format
    format: PStr,
    /// Number of values
    count: i64,
    /// Set if there is a count in the data, and any number of values
    multi: bool,
}

impl Properties<'_> {
    /// Read the ID of a named property (ID with bit 0x8000 set).
    fn read_name(&mut self, et: &mut ExifTool) -> Option<TagId> {
        let start = self.pos;
        if start + 24 > self.len {
            return None;
        }
        let guid = get_guid(&self.data.substr(start, 16));
        let guid = guid.strip_suffix(b"-0000-0000-C000-000000000046").unwrap_or(&guid); // remove common suffix
        let kind = get32u(self.data, start + 16);
        let n = get32u(self.data, start + 20);
        self.pos += 24;
        match kind {
            // number
            0 => Some(TagId::new([guid, format!("_{n:08x}").as_bytes()].concat().into())),
            // string
            1 if self.pos + n <= self.len && n >= 2 => {
                // decode string (ignoring null terminator)
                let name = et.decode(&self.data.substr(self.pos, n - 2), "UTF16");
                let id = TagId::new([guid, b"_", &name].concat().into());
                if !self.table.contains(&id) {
                    add_tag_to_table(self.table, &id, TagInfo::new(make_tag_name(&name)), false);
                }
                self.pos += (n + 3) & 0xffff_fffc; // (padded to an even 4 bytes)
                Some(id)
            }
            _ => None, // error
        }
    }

    /// Read a property. Returns `None` if it is damaged.
    fn read(&mut self, et: &mut ExifTool, index: i64) -> Option<()> {
        if self.pos + 4 > self.len {
            return None;
        }
        let mut code = get16u(self.data, self.pos);
        let id = get16u(self.data, self.pos + 2);
        self.pos += 4;
        let id = if id & 0x8000 != 0 { self.read_name(et)? } else { TagId::Int(id) };
        let multi = code & 0x1000 != 0;
        let mut count = 1;
        if multi {
            code &= 0x0fff;
            if self.pos + 4 > self.len {
                return None;
            }
            count = get32u(self.data, self.pos);
            self.pos += 4;
        }
        let format = pdata!("TNEF.pm/propType").lookup_int(code)?.to_pstr();
        if format == "null" {
            count = count.min(MAX_NULLS);
        }
        self.read_values(et, &id, PropType { code, format, count, multi }, index);
        Some(())
    }

    /// Extract the values of a property.
    fn read_values(&mut self, et: &mut ExifTool, id: &TagId, mut kind: PropType, index: i64) {
        while kind.count != 0 {
            let format = kind.format.to_text();
            // byte count for non-integer fixed-size formats
            let mut size = pdata!("TNEF.pm/fmtSize").lookup(&kind.format).map_or(0, |n| n.to_int());
            let mut val = Sv::Undef;
            if size == 0 {
                if let Some(c) = rx!(r"(\d+)").captures(&kind.format) {
                    size = kind.count * c.int(1) / 8;
                } else if format == "null" {
                    val = "".into(); // (size is already 0)
                } else {
                    // skip 1 count for "special case" stupidity
                    if !kind.multi {
                        self.pos += 4;
                    }
                    if self.pos + 4 > self.len {
                        break;
                    }
                    size = get32u(self.data, self.pos);
                    self.pos += 4;
                    if self.pos + size > self.len {
                        break;
                    }
                    val = self.data.substr(self.pos, size).into();
                }
            }
            if val.is_undef() {
                val = self.read_numbers(&kind, size);
                kind.count = 1; // (read them all already)
            } else {
                val = convert_text(et, &format, val.to_pstr());
            }
            let parms = Parms {
                data_pos: Some(self.data_pos),
                format: Some(format!("{format}, type 0x{:02x}", kind.code).into()),
                index: Some(index),
                ..Parms::at(self.data, self.pos, size)
            };
            et.handle_tag_with(self.table, id, val, parms);
            self.pos += (size + 3) & 0xffff_fffc;
            kind.count -= 1;
        }
    }

    /// Read values with a fixed size.
    ///
    /// (GUID's are not a supported format, so there is a warning on the console for these, and
    /// they are extracted as binary data. ExifTool has code to convert them to text, but it
    /// isn't reached.)
    fn read_numbers(&self, kind: &PropType, size: i64) -> Sv {
        let val = self.read_list(kind, size);
        let convert: fn(&Sv) -> Sv = match kind.code {
            // currency
            0x06 => |v| num::div(v, &10000.into()).unwrap_or_default(),
            // OLE date: convert time from days since Dec 30, 1899
            0x07 => |v| {
                let days = v.to_num();
                let time = if days == 0.0 { v.clone() } else { ((days - 25569.0) * 24.0 * 3600.0).into() };
                convert_unix_time(&time, false, None).into()
            },
            // boolean
            0x0b => |v| if v.truthy() { "True" } else { "False" }.into(),
            // SYSTIME: convert time from 100-ns intervals since Jan 1, 1601
            0x40 => |v| convert_unix_time(&(v.to_num() / 1e7 - 11_644_473_600.0).into(), true, None).into(),
            _ => return val,
        };
        let mut list: Vec<Sv> = split_words(&val.to_pstr()).into_iter().map(|w| convert(&w.into())).collect();
        if list.len() > 1 {
            Sv::list(list)
        } else {
            list.pop().unwrap_or_default()
        }
    }

    /// `ReadValue` for a list that may be longer than the data. ExifTool has empty values for the
    /// numbers behind the end, except for the first one: this is left out, or if it has 64 bits,
    /// the missing bytes count as zero. (ExifTool dies if there are more of these.)
    fn read_list(&self, kind: &PropType, size: i64) -> Sv {
        let val = read_value(self.data, self.pos, &kind.format, Some(kind.count), Some(size));
        if self.pos + size <= self.len {
            return val;
        }
        let mut text = val.to_pstr().into_vec();
        let item = (size / kind.count).max(1);
        let complete = (self.len - self.pos).max(0) / item;
        let missing = kind.count - complete;
        match kind.code {
            0x06 | 0x14 | 0x40 => {
                if complete > 0 {
                    text.push(b' ');
                }
                text.extend_from_slice(get32u(self.data, self.pos + complete * item).to_string().as_bytes());
            }
            0x02 | 0x03 | 0x0a if complete + missing > 2 && missing <= MAX_MISSING => {
                // (there is a space between two values)
                let spaces = if complete == 0 { missing - 2 } else { missing - 1 };
                text.resize(text.len() + spaces.at(), b' ');
            }
            _ => return val,
        }
        PStr::from(text).into()
    }
}

/// Convert a value with a variable size.
fn convert_text(et: &mut ExifTool, format: &str, val: PStr) -> Sv {
    let trim = |v: PStr| rx!(r"\0+$").replace(&v, |_| PStr::EMPTY).unwrap_or(v);
    match format {
        "Unicode" => trim(et.decode(&val, "UTF16")).into(),
        "string" => {
            let val = trim(val);
            // convert from specified code page if supported
            let charset = et.get("Charset");
            if charset.truthy() { et.decode(&val, &charset.to_text()).into() } else { val.into() }
        }
        "undef" if !val.is_empty() => Sv::bin(val), // change to a binary data reference
        _ => val.into(),
    }
}

/// Process TNEF message properties.
///
/// @perl Image::ExifTool::TNEF::ProcessProps
fn process_props(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data().clone();
    if data.len() <= 4 {
        return 0;
    }
    let entries = le32(&data, 0);
    et.verbose_dir("TNEF Properties", Some(entries), None);
    let len = data.len() as i64;
    let mut props = Properties { data: &data, data_pos: dir.data_pos.unwrap_or(0), len, pos: 4, table };
    let complete = (0..entries).all(|i| props.read(et, i).is_some());
    if !complete {
        et.warn("Error parsing message properties");
    }
    1
}

/// Extract information from a TNEF file.
///
/// @perl Image::ExifTool::TNEF::ProcessTNEF
fn process_tnef(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // verify this is a valid TNEF file (read TNEFHeader and TNEFVersion)
    let Some(head) = raf.read_exact(0x15) else { return 0 };
    if !raf.seek(6, 0) || !rx!(r"^\x78\x9f\x3e\x22..\x01\x06\x90\x08\0"; "s").is_match(&head) {
        return 0;
    }
    et.set_file_type_to(Some("TNEF"), None, None);
    set_order(Order::Little);
    let table = table("TNEF::Main");
    // read through the attributes
    while let Some(head) = raf.read_exact(9) {
        // (ignore the attrLevel byte: 1 for message, 2 for attachment)
        let (tag, len) = (le32(&head, 1), le32(&head, 5));
        // increment document number for each attachment
        if tag == 0x069002 {
            et.next_doc();
        }
        let Some(data) = raf.read_exact(len) else { break };
        let format = table.info(tag).and_then(|info| info.format());
        let val = match &format {
            Some(f) if f == "date" && data.len() >= 12 => {
                let d: [i64; 6] = std::array::from_fn(|i| le16(&data, 2 * i));
                psprintf!("%.4d:%.2d:%.2d %.2d:%.2d:%.2d", d[0], d[1], d[2], d[3], d[4], d[5]).into()
            }
            Some(_) => Sv::Undef,
            None => data.clone().into(),
        };
        let parms = Parms {
            data_pt: Some(data),
            data_pos: Some(raf.tell() - len),
            format,
            ..Parms::default()
        };
        et.handle_tag_with(table, tag, val, parms);
        if tag == 0x069005 {
            et.doc_num = Sv::Undef; // end of attachment
        }
        raf.seek(2, 1); // skip checksum
    }
    et.doc_num = Sv::Undef;
    1
}

crate::subs! { "Image::ExifTool::TNEF" =>
    Process ProcessTNEF = process_tnef;
    Process ProcessProps = process_props;
    Val DecompressRTF = |et, a| decompress_rtf(et, &a.get(1).cloned().unwrap_or_default().to_pstr()).into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtf_dictionary() {
        assert_eq!(RTF_DICTIONARY.len(), 207);
        assert!(RTF_DICTIONARY.ends_with(b"blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx"));
    }
}
