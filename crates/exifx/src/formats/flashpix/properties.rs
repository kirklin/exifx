// SPDX-License-Identifier: GPL-3.0-or-later
//! Property sets.
//!
//! A property set has a list of property numbers, each with the position of a value and its
//! type. The first property may be a dictionary with the names of the others.

use crate::formats::asf::get_guid;
use crate::engine::binary::{be32, format_size, get16u, get32u, get64u_sv, get_double, read_values, toggle_byte_order, Order};
use crate::engine::charset::charset_name;
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{num, PStr, Sv};
use rustc_hash::FxHashMap;

/// `VT_VECTOR`: flag for a list of values
const VECTOR: i64 = 0x1000;
/// `VT_VARIANT`: format of a value that has its own type
const VARIANT: i64 = 12;

/// Vectors of vectors aren't read if they are nested deeper than this.
const MAX_DEPTH: usize = 500;

/// Process hyperlinks from PID_HYPERLINKS array. Returns the list of links.
/// (ref http://msdn.microsoft.com/archive/default.asp?url=/archive/en-us/dnaro97ta/html/msdn_hyper97.asp)
///
/// @perl Image::ExifTool::FlashPix::ProcessHyperlinks
pub(super) fn hyperlinks(et: &mut ExifTool, data: &PStr) -> Sv {
    // process as an array of VT_VARIANT's
    let reader = Reader { data, end: data.len() as i64, code_page: Sv::Undef };
    if reader.end < 4 {
        return Sv::Undef;
    }
    let mut pos = 4;
    let mut vals = Vec::new();
    for _ in 0..get32u(data, 0) {
        // read VT_BLOB entries as an array of VT_VARIANT's
        match reader.read(et, &mut pos, VARIANT, false, 0).join(et) {
            Some(val) => vals.push(val.to_pstr()),
            None => break,
        }
    }
    // filter values to extract only the links
    let links = vals.chunks(6).map(|link| {
        // address and subaddress
        match (link.get(4), link.get(5).filter(|s| !s.is_empty())) {
            (Some(address), Some(sub)) => Sv::Str([&address[..], b"#", sub].concat().into()),
            (address, _) => address.cloned().into(),
        }
    });
    Sv::list(links.collect())
}

/// Read data which starts with the type of its value, as in the Xtra atom of videos. The values
/// of a vector are joined. Undefined if there was an error.
pub fn read_variant(et: &mut ExifTool, data: &PStr) -> Sv {
    let reader = Reader { data, end: data.len() as i64, code_page: Sv::Undef };
    reader.read(et, &mut 0, VARIANT, true, 0).join(et).unwrap_or_default()
}

/// Values of a property.
enum Values {
    Numbers(Vec<Sv>),
    /// Values with formats that are only used in properties
    Other(Vec<Sv>),
}

impl Values {
    fn into_vec(self) -> Vec<Sv> {
        let (Values::Numbers(v) | Values::Other(v)) = self;
        v
    }

    /// All values as one, or `None` if there are none.
    fn join(self, et: &ExifTool) -> Option<Sv> {
        let sep = match self {
            Values::Numbers(_) => " ".into(),
            Values::Other(_) => et.options.list_sep.clone(),
        };
        let mut vals = self.into_vec();
        if vals.len() > 1 { Some(Sv::join(&sep, &vals).into()) } else { vals.pop() }
    }
}

/// Reads the values of properties.
struct Reader<'a> {
    data: &'a PStr,
    end: i64,
    code_page: Sv,
}

impl Reader<'_> {
    /// Read FlashPix value. `pos` is updated to the end of the value. Text of a vector isn't
    /// padded, or if `no_pad` is set. There are no values if there was an error.
    ///
    /// @perl Image::ExifTool::FlashPix::ReadFPXValue
    fn read(&self, et: &mut ExifTool, pos: &mut i64, mut kind: i64, no_pad: bool, depth: usize) -> Values {
        // (variants of variants don't need recursion)
        let mut nested = false;
        while kind & 0xffff == VARIANT {
            let Some(sub) = self.read_type(et, pos) else { return Values::Other(Vec::new()) };
            kind = sub;
            nested = true;
        }
        let mut vals = self.read_plain(et, pos, kind, no_pad, depth);
        if kind == 0 {
            vals = Values::Other(vec!["".into()]); // (VT_EMPTY)
        }
        if nested { Values::Other(vals.join(et).into_iter().collect()) } else { vals }
    }

    /// Read the type of a variant.
    fn read_type(&self, et: &mut ExifTool, pos: &mut i64) -> Option<i64> {
        if !self.check_size(et, *pos, "VT_VARIANT") {
            return None;
        }
        let kind = get32u(self.data, *pos);
        *pos += 4;
        Some(kind)
    }

    /// Is there enough data for a value? Its size doesn't include text and other contents.
    fn check_size(&self, et: &mut ExifTool, pos: i64, format: &str) -> bool {
        let ok = pos + ole_format_size(format) <= self.end;
        if !ok {
            et.warn(format!("Truncated FPX {format} value"));
        }
        ok
    }

    /// Read a value, or all values of a vector.
    fn read_plain(&self, et: &mut ExifTool, pos: &mut i64, kind: i64, mut no_pad: bool, depth: usize) -> Values {
        let mut vals = Vec::new();
        let Some(format) = ole_format(kind) else { return Values::Other(vals) };
        let mut count = 1;
        match kind & 0xf000 {
            0 => {}
            VECTOR => {
                no_pad = true; // values sometimes aren't padded inside vectors!!
                if *pos + 4 > self.end {
                    et.warn("Incorrect FPX VT_VECTOR size");
                    return Values::Other(vals);
                }
                count = get32u(self.data, *pos);
                if count == 0 {
                    vals.push("".into()); // allow zero-element vector
                }
                *pos += 4;
            }
            _ => {
                // can't yet handle this property flag
                et.warn("Unknown FPX property");
                return Values::Other(vals);
            }
        }
        if !format.starts_with("VT_") {
            let size = format_size(format) * count;
            if *pos + size > self.end {
                et.warn(format!("Incorrect FPX {format} size"));
                return Values::Numbers(vals);
            }
            vals = read_values(self.data, *pos, format, Some(count), Some(size));
            // update position to end of value plus padding
            // (ExifTool multiplies the size by the number of values again)
            *pos += count.saturating_mul(size).saturating_add(3) & 0xffff_fffc;
            return Values::Numbers(vals);
        }
        let mut text_len = 0; // (of the last value)
        for _ in 0..count {
            if !self.check_size(et, *pos, format) {
                break;
            }
            // sometimes VT_VECTOR items are padded to even 4-byte boundaries, and sometimes they aren't
            if no_pad && text_len % 4 != 0 {
                let pad = 4 - text_len % 4;
                // skip padding if all zeros
                let is_padding = self.data.substr(*pos, pad).iter().all(|&b| b == 0);
                if *pos + pad + ole_format_size(format) <= self.end && is_padding {
                    *pos += pad;
                }
            }
            let val = if format == "VT_VARIANT" {
                self.read_variant(et, pos, no_pad, depth)
            } else {
                self.read_item(et, pos, format, no_pad, &mut text_len)
            };
            match val {
                Some(v) => vals.push(v),
                None => break,
            }
        }
        Values::Other(vals)
    }

    /// Read a variant in a vector.
    fn read_variant(&self, et: &mut ExifTool, pos: &mut i64, no_pad: bool, depth: usize) -> Option<Sv> {
        if depth >= MAX_DEPTH {
            et.warn("Too many levels of FPX values");
            return None;
        }
        let kind = self.read_type(et, pos)?;
        self.read(et, pos, kind, no_pad, depth + 1).join(et)
    }

    /// Read a value which isn't a variant. `text_len` is set to the number of bytes if it has a
    /// text that may not be padded, or to 0.
    fn read_item(
        &self,
        et: &mut ExifTool,
        pos: &mut i64,
        format: &str,
        no_pad: bool,
        text_len: &mut i64,
    ) -> Option<Sv> {
        *text_len = 0;
        let start = *pos + ole_format_size(format);
        let mut len = 0; // (of the contents)
        let val = match format {
            "VT_FILETIME" => file_time(self.data, *pos),
            "VT_DATE" => {
                // shift zero from Dec 30, 1899 to Jan 1, 1970 and convert to secs
                let days = get_double(self.data, *pos);
                let time = if days != 0.0 { (days - 25569.0) * 24.0 * 3600.0 } else { days };
                convert_unix_time(&time.into(), false, None).into()
            }
            "VT_CLSID" => get_guid(&self.data.substr(*pos, 16)).into(),
            _ => {
                len = get32u(self.data, *pos);
                if format == "VT_LPWSTR" {
                    len *= 2; // convert to byte count
                }
                if start + len > self.end {
                    et.warn(format!("Truncated {format} value"));
                    return None;
                }
                let data = self.data.substr(start, len);
                // (the spec states that strings should be padded to align
                //  on even 32-bit boundaries, but this isn't always the case)
                let is_text = format.ends_with("STR");
                if is_text {
                    *text_len = len;
                }
                if !(is_text && no_pad) {
                    len = (len + 3) & 0xffff_fffc;
                }
                if is_text { self.decode(et, data, format).before_null().into() } else { data.into() }
            }
        };
        *pos = start + len;
        Some(val)
    }

    /// Convert text to the current character set.
    fn decode(&self, et: &mut ExifTool, text: PStr, format: &str) -> PStr {
        if format == "VT_LPWSTR" {
            // convert wide string from Unicode
            et.decode(&text, "UTF16")
        } else if !self.code_page.truthy() {
            text
        } else if let Some(charset) = charset_name(&[b"cp", &self.code_page.to_pstr()[..]].concat()) {
            et.decode(&text, &charset.to_text())
        } else if self.code_page.to_num() == 1200.0 {
            et.decode_order(&text, "UTF16", Order::Little) // UTF-16, little endian
        } else {
            text
        }
    }
}

/// Name of the format for a property type, or `None` if it is unknown or has no value.
fn ole_format(kind: i64) -> Option<&'static str> {
    pdata!("FlashPix.pm/oleFormat").lookup_int(kind & 0x0fff).map(|n| n.text()).filter(|f| !f.is_empty())
}

/// Size of the fixed part of a value.
fn ole_format_size(format: &str) -> i64 {
    pdata!("FlashPix.pm/oleFormatSize").lookup(format).map_or(0, |n| n.to_int())
}

/// Convert from time in 100 ns increments since January 1, 1601.
fn file_time(data: &PStr, pos: i64) -> Sv {
    const DAY: f64 = 24.0 * 3600.0;
    // shift from Jan 1, 1601 to Jan 1, 1970
    const UNIX_TIME_ZERO: f64 = 134_774.0 * DAY;
    const CENTURY: f64 = 100.0 * 365.0 * DAY;
    let mut val = 1e-7 * get64u_sv(data, pos).to_num();
    // print as date/time if value is greater than one year (PH hack)
    if val <= 365.0 * DAY {
        return val.into();
    }
    val -= UNIX_TIME_ZERO;
    // there are a lot of bad programmers out there...
    if !(0.0..=CENTURY).contains(&val) {
        // some software writes the wrong byte order (but the proper word order)
        let swapped = (be32(data, pos + 4) as u64) << 32 | be32(data, pos) as u64;
        let time = swapped as f64 * 1e-7 - UNIX_TIME_ZERO;
        if time > 0.0 && time < CENTURY {
            val = time;
        // also check for wrong time base
        } else if val < 0.0 && val + UNIX_TIME_ZERO > 0.0 {
            val += UNIX_TIME_ZERO;
        }
    }
    convert_unix_time(&val.into(), false, None).into()
}

/// Check FPX byte order mark (BOM) and set byte order appropriately.
///
/// @perl Image::ExifTool::FlashPix::CheckBOM
fn check_bom(data: &PStr, pos: i64) -> bool {
    match get16u(data, pos) {
        0xfffe => true,
        0xfeff => {
            toggle_byte_order();
            true
        }
        _ => false,
    }
}

/// Process FlashPix properties.
///
/// @perl Image::ExifTool::FlashPix::ProcessProperties
pub(super) fn process_properties(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let len = dir.dir_len.filter(|&n| n != 0).unwrap_or(data.len() as i64 - pos);
    let end = pos + len;
    if len < 48 {
        et.warn("Truncated FPX properties");
        return 0;
    }
    // check and set our byte order if necessary
    if !check_bom(&data, pos) {
        et.warn("Bad FPX property byte order mark");
        return 0;
    }
    // get position of start of section
    pos = get32u(&data, pos + 44);
    if pos < 48 {
        et.warn("Bad FPX property section offset");
        return 0;
    }
    for _ in 0..2 {
        if pos + 8 > end {
            break;
        }
        // read property section header
        let size = get32u(&data, pos);
        if size == 0 {
            break;
        }
        let num = get32u(&data, pos + 4);
        et.verbose_dir("Property Info", Some(num), Some(size));
        if pos + 8 + 8 * num > end {
            et.warn("Truncated property list");
            break;
        }
        let reader = Reader { data: &data, end, code_page: Sv::Undef };
        let mut section = Section { table, reader, start: pos, dictionary: FxHashMap::default() };
        // issue warning if we hit end of property section prematurely
        if !(0..num).all(|index| section.process_entry(et, index)) {
            et.warn("Truncated property data");
        }
        if !dir.multi.is_some_and(|m| m != 0) {
            break;
        }
        pos += size;
    }
    1
}

/// A section of a property set.
struct Section<'a> {
    table: Table,
    reader: Reader<'a>,
    /// Position of the section in the data
    start: i64,
    /// Dictionary to translate user-defined properties
    dictionary: FxHashMap<i64, PStr>,
}

impl Section<'_> {
    /// Process an entry of the list. Returns false if its value is after the end of the data.
    fn process_entry(&mut self, et: &mut ExifTool, index: i64) -> bool {
        let data = self.reader.data;
        let entry = self.start + 8 + 8 * index;
        let (id, offset) = (get32u(data, entry), get32u(data, entry + 4));
        let start = self.start + 4 + offset;
        if start >= self.reader.end {
            return false;
        }
        let kind = get32u(data, self.start + offset);
        if id == 0 {
            self.read_dictionary(et, start, kind);
        } else {
            self.process_property(et, index, id, start, kind);
        }
        true
    }

    /// Read dictionary to get tag name lookup for this property set.
    fn read_dictionary(&mut self, et: &mut ExifTool, mut pos: i64, count: i64) {
        let data = self.reader.data;
        for _ in 0..count {
            if pos + 8 > self.reader.end {
                break;
            }
            let (id, len) = (get32u(data, pos), get32u(data, pos + 4));
            pos += 8;
            if pos + len > self.reader.end {
                break;
            }
            let name = data.substr(pos, len).before_null();
            pos += len;
            if name.is_empty() {
                continue;
            }
            self.dictionary.insert(id, name.clone());
            let id = TagId::from(&name);
            if self.table.is_true(&id) || self.table.flag(&name.to_text()) {
                continue;
            }
            let name = tag_name(&name);
            if name.is_empty() {
                continue;
            }
            if et.verbose() != 0 {
                et.vprint(0, format!("{}[adding {}]\n", et.indent, name.to_text()));
            }
            add_tag_to_table(self.table, id, TagInfo::new(name), false);
        }
    }

    /// Process a property which isn't the dictionary.
    fn process_property(&mut self, et: &mut ExifTool, index: i64, id: i64, start: i64, kind: i64) {
        // use tag name from dictionary if available
        let custom = self.dictionary.get(&id).map(TagId::from);
        let mut pos = start;
        let mut vals = self.reader.read(et, &mut pos, kind, false, 0).into_vec();
        if vals.is_empty() {
            et.warn("Error reading property value");
        }
        let mut val = if vals.len() > 1 { Sv::list(vals) } else { vals.pop().unwrap_or_default() };
        // check for common tag ID's: Dictionary, CodePage and LocaleIndicator
        // (must be done before masking because masked tags may overlap these ID's)
        let tag = if custom.is_none() && matches!(id, 1 | 0x8000_0000) {
            if id == 1 {
                if !val.is_ref() {
                    let num = num::numify_named(&val, "$val", "numeric lt (<)");
                    if num.to_num() < 0.0 {
                        val = num::add(&num, &Sv::Int(0x10000)); // (may be incorrectly stored as int16s)
                    }
                }
                self.reader.code_page = val.clone(); // save code page for translating values
            }
            // get tagInfo from SummaryInfo table
            et.get_tag_info(table("FlashPix::SummaryInfo"), id)
        } else {
            let key = custom.clone().unwrap_or_else(|| id.into());
            if self.table.is_true(&key) {
                et.get_tag_info(self.table, key)
            } else if custom.is_none() {
                self.masked_tag(et, id)
            } else {
                None
            }
        };
        let parms = Parms {
            data_pt: Some(self.reader.data.clone()),
            start: Some(start),
            size: Some(pos - start),
            format: Some(type_name(kind).into()),
            index: Some(index),
            tag_info: tag,
            extra: Some(format!(", type={kind}").into()),
            ..Parms::default()
        };
        et.handle_tag_with(self.table, custom.unwrap_or_else(|| id.into()), val, parms);
    }

    /// Mask off insignificant bits of tag ID if necessary.
    fn masked_tag(&self, et: &mut ExifTool, id: i64) -> Option<TagRef> {
        // (the keys are the masks, and the values are lookups for the tag ID's)
        let vars = self.table.get("VARS");
        let masked = vars.as_hash()?.iter().find_map(|(mask, ids)| {
            let masked = id & Sv::Str(mask.clone()).to_int();
            ids.get(&masked.to_string()).truthy().then_some(masked)
        })?;
        et.get_tag_info(self.table, masked)
    }
}

/// Name of the tag for a property in the dictionary.
fn tag_name(name: &PStr) -> PStr {
    // start with uppercase, also after spaces, and remove illegal characters
    let before = std::iter::once(&b' ').chain(name.iter());
    let upper = name.iter().zip(before).map(|(&c, &before)| if before == b' ' { c.to_ascii_uppercase() } else { c });
    upper.filter(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')).collect::<Vec<_>>().into()
}

/// Description of a property type, for verbose output.
fn type_name(kind: i64) -> String {
    let format = kind & 0x0fff;
    let flags = kind & 0xf000;
    let mut name = ole_format(kind).map_or_else(|| format!("Type {format}"), str::to_string);
    if flags != 0 {
        name.push('|');
        match pdata!("FlashPix.pm/oleFlags").lookup_int(flags) {
            Some(flag) => name += flag.text(),
            None => name += &format!("0x{flags:x}"),
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::set_order;

    /// Read a value from data. Returns the values, the position after it, and the warning.
    fn read(et: &mut ExifTool, kind: i64, data: &[u8]) -> (Values, i64, Option<PStr>) {
        et.was_warned.clear();
        et.value.clear();
        let data = PStr::from(data);
        let reader = Reader { data: &data, end: data.len() as i64, code_page: Sv::Undef };
        let mut pos = 0;
        let vals = reader.read(et, &mut pos, kind, false, 0);
        (vals, pos, et.value.get(&b"Warning"[..]).map(Sv::to_pstr))
    }

    #[test]
    #[rustfmt::skip]
    fn read_values() {
        const TRUNCATED: Option<&str> = Some("Truncated FPX VT_VARIANT value");
        // type and data; all values, position after them, warning (from Perl)
        let tests: &[(i64, &[u8], &[&str], i64, Option<&str>)] = &[
            (0x2, b"\xff\xff\0\0", &["-1"], 4, None),
            (0x3, b"\x01\0\0\x80", &["-2147483647"], 4, None),
            (0x1002, b"\x03\0\0\0\x01\0\x02\0\x03\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0", &["1", "2", "3"], 24, None),
            (0x5, b"\0\0\0\0\0\0\xf8?", &["1.5"], 8, None),
            (0x7, b"\0\0\0\0\xd0\xd5\xe1@", &["2000:01:01 12:00:00"], 8, None),
            (0x7, b"\0\0\0\0\0\0\0\0", &["0000:00:00 00:00:00"], 8, None),
            (0x40, b"\0@m%\xebS\xbf\x01", &["2000:01:01 00:00:00"], 8, None),
            (0x40, b"5\x1c\xdc\xdf\x02\0\0\0", &["1234.5678901"], 8, None),
            (0x40, b"\x01\xbfS\xeb%m@\0", &["2027:06:19 21:33:34"], 8, None),
            (0x40, b"\0\0\xa37\xc1/\xbd\x0d", &["4738:03:10 08:00:00"], 8, None),
            (0x8, b"\x05\0\0\0abc\0d\0\0\0", &["abc"], 12, None),
            (0x1e, b"\x05\0\0\0ab", &[], 0, Some("Truncated VT_LPSTR value")),
            (0x1f, b"\x03\0\0\0a\0\xe9\0\0\0\0\0", &["a\u{e9}"], 12, None),
            (0x41, b"\x03\0\0\0abc\0", &["abc"], 8, None),
            (0x47, b"\x01\0\0\0x", &["x"], 8, None),
            (0x48, b"\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10",
                &["04030201-0605-0807-090A-0B0C0D0E0F10"], 16, None),
            (0x0, b"abc", &[""], 0, None),
            (0x1, b"abc", &[], 0, None),
            (0xd, b"abc", &[], 0, None),
            (0x2003, b"\0\0\0\0", &[], 0, Some("Unknown FPX property")),
            (0x101e, b"\x03\0\0\0\x02\0\0\0a\0\0\0\x03\0\0\0bc\0\x01\0\0\0\0", &["a", "bc", ""], 24, None),
            (0x101e, b"\0\0\0\0", &[""], 4, None),
            (0x1003, b"\0\0\0\0", &[""], 4, None),
            (0x101e, b"\x02\0\0\0\x02\0\0\0a\0", &["a"], 10, Some("Truncated FPX VT_LPSTR value")),
            (0xc, b"\x0c\0\0\0\x0c\0\0\0\x03\0\0\0\x07\0\0\0", &["7"], 16, None),
            (0xc, b"\x0c\0\0\0\x0c\0\0\0\x03\0\0", &[], 8, TRUNCATED),
            (0xc, b"\0\0\0\0", &[""], 4, None),
            (0x100c, b"\x03\0\0\0\x1e\0\0\0\x02\0\0\0a\0\0\0\x03\0\0\0\x09\0\0\0\x02\x10\0\0\x02\0\0\0\x01\0\x02\0\0\0\0\0",
                &["a"], 18, None),
            (0x100c, b"\x02\0\0\0\x03\0\0\0\x07\0\0\0\x0d\0\0\0", &["7"], 16, None),
            (0x1040, b"\x02\0\0\0\x80\x96\x98\0\0\0\0\0\x80\xc3\xc9\x01\0\0\0\0", &["1", "3"], 20, None),
            (0x1048, b"\x01\0\0\0abcdefghijklmnop", &["64636261-6665-6867-696A-6B6C6D6E6F70"], 20, None),
            (0x1041, b"\x02\0\0\0\x01\0\0\0a\0\0\0\x02\0\0\0bc\0\0", &["a", "bc"], 20, None),
            (0x4, b"\xcd\xcc\xcc=", &["0.100000001490116"], 4, None),
        ];
        let mut et = ExifTool::new();
        let old = set_order(Order::Little);
        for &(kind, data, expected, end, warning) in tests {
            let (vals, pos, msg) = read(&mut et, kind, data);
            let vals: Vec<PStr> = vals.into_vec().iter().map(Sv::to_pstr).collect();
            assert_eq!(vals, expected, "{kind:x} {data:?}");
            assert_eq!((pos, msg), (end, warning.map(PStr::from)), "{kind:x} {data:?}");
        }
        // as one value
        for (kind, data, expected) in [
            (0x1002, &b"\x02\0\0\0\x01\0\x02\0\0\0\0\0"[..], "1 2"),
            (0x1041, b"\x02\0\0\0\x01\0\0\0a\0\0\0\x02\0\0\0bc\0\0", "a, bc"),
        ] {
            assert_eq!(read(&mut et, kind, data).0.join(&et).map(|v| v.to_pstr()), Some(expected.into()));
        }
        // this must not use up the stack
        let nested = b"\x0c\x10\0\0\x01\0\0\0".repeat(100_000);
        assert!(read(&mut et, 0x100c, &nested[4..]).0.into_vec().is_empty());
        set_order(old);
    }

    #[test]
    fn links() {
        let text = |s: &str| {
            let mut d = b"\x1f\0\0\0".to_vec();
            d.extend((s.len() as u32 + 1).to_le_bytes());
            d.extend(s.bytes().chain([0]).flat_map(|c| [c, 0]));
            d.resize(d.len().next_multiple_of(4), 0);
            d
        };
        let num = b"\x03\0\0\0\x07\0\0\0".repeat(4);
        let data = [
            b"\x0e\0\0\0", &num[..], &text("http://a/b"), &text(""), &num, &text("c.doc"), &text("sub"), &num[..8],
        ];
        let mut et = ExifTool::new();
        let old = set_order(Order::Little);
        let links = hyperlinks(&mut et, &data.concat().into());
        set_order(old);
        let links: Vec<PStr> = links.as_list().unwrap().iter().map(Sv::to_pstr).collect();
        assert_eq!(links, ["http://a/b", "c.doc#sub", ""]);
    }

    #[test]
    fn names() {
        for (name, tag) in [("_PID_GUID", "_PID_GUID"), ("my own  value 2", "MyOwnValue2"), ("(x) y.z", "xYz"), (" ", "")] {
            assert_eq!(tag_name(&name.into()), tag);
        }
    }
}
