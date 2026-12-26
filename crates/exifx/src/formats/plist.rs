// SPDX-License-Identifier: GPL-3.0-or-later
//! Apple property lists (`PLIST.pm`) in binary, XML and JSON format. Sony MODD files also use
//! the XML format, but with a few quirks.
//!
//! The ID of a tag is made of the keys of all dictionaries that contain the value, like
//! "slowMotion/rate". Tags are generated on the fly for most keys.

use super::json::process_json;
use super::xmp::{self, Attrs};
use crate::value::ToSize;
use crate::{groups, taginfo};
use crate::codec::zlib::raw_inflate;
use crate::engine::{addr, ExifTool};
use crate::engine::binary::{be16, be32, get64u, get64u_sv, get8u, get_double, get_float, set_order, Order};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::DirInfo;
use crate::engine::modules::require;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, capitalize_words, remove_illegal, table, Table};
use crate::engine::tag::{same_tag, TagRef};
use crate::tables::{self, print_date};
use crate::tables::def::Conv;
use crate::value::{Hv, LookUp, Str, Value};

/// What is remembered while a property list is read.
#[derive(Default)]
struct State {
    /// `PListKeys`: the keys that contain the current value.
    keys: Vec<Str>,
    /// `LastPListTag`: the last tag that was found.
    last_tag: Option<TagRef>,
}

/// Allow list-behaviour only for consecutive tags with the same ID.
fn next_tag(et: &mut ExifTool, info: &TagRef) {
    if let Some(last) = et.state::<State>().last_tag.replace(info.clone()) {
        if !same_tag(&last, info) {
            et.list_tags.remove(&addr(&last));
        }
    }
}

/// Add the definition of a tag which isn't in the table.
fn add_tag(et: &mut ExifTool, table: Table, tag: &Str, name: &[u8], is_date: bool) -> TagRef {
    if et.options.verbose.truthy() {
        et.vprint(0, [et.indent.as_bytes(), b"[adding ", tag, b"]\n"].concat());
    }
    let info = taginfo! { "Name" => Str::from(name).ucfirst(), "List" => 1 };
    if is_date {
        info.set_groups(groups!(2 => "Time"));
        info.set_print_conv(Some(Conv::Func(print_date)));
    }
    add_tag_to_table(table, tag, info, false)
}

// ---- XML ----------------------------------------------------------------------------------

/// `FoundTag`: we found a PLIST XML property name/value.
/// `props` are the names of all elements that contain the value. Returns 1 if this was a valid
/// tag.
pub fn found_tag(et: &mut ExifTool, table: Table, props: &[Str], val: &Str, _: Option<&Attrs>) -> i64 {
    let Some(prop) = props.last() else { return 0 };
    if et.verbose() > 1 {
        let text = et.printable(&val.into(), None);
        et.vprint(0, [et.indent.as_bytes(), b"[", &props.join(&b'/'), b" = ", &text, b"]\n"].concat());
    }
    // un-escape XML character entities
    let mut val = Value::Str(xmp::unescape_xml(val));

    // handle the various PLIST properties
    match prop.as_bytes() {
        b"data" => val = Value::bin(decode_data(&val.to_str())),
        b"date" => val = xmp::convert_xmp_date(&val.to_str(), false).0.into(),
        b"true" | b"false" => val = prop.ucfirst().into(),
        _ => {
            // convert from UTF8 to ExifTool Charset
            let text = et.decode(&val.to_str(), "UTF8");
            if prop == "key" {
                let keys = &mut et.state::<State>().keys;
                // (a top-level key should be plist/dict/key)
                let level = props.len().saturating_sub(3);
                keys.resize(level, Str::EMPTY);
                // save key names to be used in tag name
                keys.push(text);
                return 0;
            }
            val = text.into();
        }
    }
    let keys = &et.state::<State>().keys;
    if keys.is_empty() {
        return 0; // can't store value if no associated key
    }
    let tag = Str::from(keys.join(&b'/')); // generate tag ID from 'key' values
    let info = table.info(&tag).unwrap_or_else(|| {
        // generate tag name from ID
        let name = tag.strip_prefix(b"MetaDataList//").unwrap_or(&tag); // shorten long MODD metadata tag names
        let mut name = strip_name(name).to_vec();
        capitalize_words(&mut name);
        remove_illegal(&mut name);
        add_tag(et, table, &tag, &name, prop == "date")
    });
    next_tag(et, &info);
    // override file type if applicable
    if let Some(file_type) = tables::plist::PLIST_TYPE.look_up(&tag[..]) {
        if et.file_type == "XMP" {
            et.override_file_type(file_type, None, None);
        }
    }
    // handle compressed PLIST/JSON data
    if info.flag("CompressedPLIST") && val.is_scalar_ref() && !val.data().starts_with(b"bplist00") {
        match raw_inflate(&val.data()) {
            Some(data) => val = Value::bin(data),
            None => {
                et.warn(format!("Error inflating PLIST::{}", info.name()));
            }
        }
    }
    // save the tag
    et.handle_tag(table, &tag, val);
    1
}

/// Remove unnecessary MODD "name" property: `s{//name$}{}`
fn strip_name(name: &[u8]) -> &[u8] {
    name.strip_suffix(b"\n").unwrap_or(name).strip_suffix(b"//name").unwrap_or(name)
}

/// MODD files use ASCII-hex encoded "data", but the PLIST DTD specifies Base64 encoding.
fn decode_data(val: &Str) -> Str {
    let digits = val.strip_suffix(b"\n").unwrap_or(val);
    let is_hex = !digits.is_empty() && digits.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !is_hex || val.len() & 1 != 0 {
        return xmp::decode_base64(val);
    }
    let digit = |b: u8| (if b.is_ascii_alphabetic() { b + 9 } else { b }) & 0x0f;
    val.as_chunks::<2>().0.iter().map(|&[a, b]| digit(a) << 4 | digit(b)).collect::<Vec<u8>>().into()
}

// ---- binary format ------------------------------------------------------------------------

/// What is needed to read the objects of a binary property list.
struct Objects {
    raf: Raf,
    /// `RefSize`: size of a reference to another object.
    ref_size: i64,
    /// `Table`: positions of all objects.
    table: Vec<i64>,
    /// `TagTablePtr`: table for the tags, or `None` to return dictionaries as they are.
    tags: Option<Table>,
    /// `DateFormat`: the last value was a date.
    is_date: bool,
    /// How many more objects may be read. An object may be contained in many others, and in
    /// invalid files also in itself.
    left: usize,
    depth: usize,
    /// `Depth`: number of arrays, sets and dictionaries that contain each other.
    nesting: usize,
}

/// Objects with the size of other objects can't be nested deeper than this.
const MAX_DEPTH: usize = 1000;

/// Access routines to read various-sized integer values.
fn read_int(d: &[u8], pos: i64, size: i64) -> Option<Value> {
    Some(match size {
        1 => get8u(d, pos).into(),
        2 => be16(d, pos).into(),
        3 => (be16(d, pos) << 8 | get8u(d, pos + 2)).into(), // (big-endian 24-bit integer)
        4 => be32(d, pos).into(),
        8 => get64u_sv(d, pos),
        _ => return None,
    })
}

impl Objects {
    /// `ExtractObject`: extract object at the current file position.
    /// `parent` is the ID of the tag that contains it. Returns `None` if there was an error.
    /// Tags are saved while dictionaries are read, which are returned as empty hashes then.
    fn extract(&mut self, et: &mut ExifTool, parent: Option<&Str>) -> Option<Value> {
        self.left = self.left.checked_sub(1)?;
        if self.depth >= MAX_DEPTH {
            et.warn("Possible deep recursion while parsing PLIST");
            self.left = 0;
            return None;
        }
        self.depth += 1;
        let val = self.extract_value(et, parent);
        self.depth -= 1;
        val
    }

    fn extract_value(&mut self, et: &mut ExifTool, parent: Option<&Str>) -> Option<Value> {
        let buff = self.raf.read_exact(1)?;
        let (kind, size) = (buff[0] >> 4, i64::from(buff[0] & 0x0f));
        match kind {
            // null/bool/fill
            0 => match size {
                0x00 => Some("<null>".into()),
                0x08 => Some("True".into()),
                0x09 => Some("False".into()),
                0x0f => Some("<fill>".into()),
                _ => None,
            },
            // int, float or date
            1..=3 => self.extract_number(kind, 1 << size),
            // UID
            8 => {
                let buff = self.raf.read_exact(size + 1)?;
                Some(read_int(&buff, 0, size + 1).unwrap_or_else(|| match size + 1 {
                    16 => {
                        require("ASF");
                        super::asf::get_guid(&buff).into()
                    }
                    _ => buff.iter().fold("0x".to_owned(), |s, b| s + &format!("{b:02x}")).into(),
                }))
            }
            _ => {
                let size = if size == 0x0f {
                    // size is stored in extra integer object
                    let n = self.extract(et, None)?.to_str();
                    let digits = n.strip_suffix(b"\n").unwrap_or(&n);
                    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                        return None;
                    }
                    Value::Str(n).to_int()
                } else {
                    size
                };
                self.extract_sized(et, kind, size, parent)
            }
        }
    }

    fn extract_number(&mut self, kind: u8, size: i64) -> Option<Value> {
        if kind == 1 {
            return read_int(&self.raf.read_exact(size)?, 0, size);
        }
        let val = match size {
            4 => get_float(&self.raf.read_exact(4)?, 0),
            8 => get_double(&self.raf.read_exact(8)?, 0),
            _ => return None,
        };
        if kind == 2 {
            return Some(val.into());
        }
        // dates are referenced to Jan 1, 2001 (11323 days from Unix time zero)
        self.is_date = true;
        Some(convert_unix_time(&(val + 11323.0 * 24.0 * 3600.0).into(), true, None).into())
    }

    /// The part of `ExtractObject` for types with a size.
    fn extract_sized(&mut self, et: &mut ExifTool, kind: u8, size: i64, parent: Option<&Str>) -> Option<Value> {
        match kind {
            // data (return reference for binary data)
            4 if size < 1_000_000 || et.options.binary.truthy() => self.raf.read_exact(size).map(Value::bin),
            4 => Some(Value::bin(format!("Binary data {size} bytes"))),
            // ASCII string
            5 => self.raf.read_exact(size).map(Value::from),
            // UCS-2BE string (might as well support surrogates too)
            6 => {
                let buff = self.raf.read_exact(size.checked_mul(2)?)?;
                Some(et.decode(&buff, "UTF16").into())
            }
            // array, set or dict: these types store a list of references
            10 | 12 | 13 => {
                if self.nesting >= 100 {
                    et.warn("Deep recursion in PLIST");
                    return None;
                }
                self.nesting += 1;
                let val = self.extract_references(et, kind, size, parent);
                self.nesting -= 1;
                val
            }
            _ => None,
        }
    }

    /// The part of `ExtractObject` for an array, set or dictionary.
    fn extract_references(&mut self, et: &mut ExifTool, kind: u8, size: i64, parent: Option<&Str>) -> Option<Value> {
        let num = if kind == 13 { size.checked_mul(2)? } else { size };
        let buff = self.raf.read_exact(num.checked_mul(self.ref_size)?)?;
        let mut refs = Vec::new();
        for i in 0..num {
            let n = read_int(&buff, i * self.ref_size, self.ref_size)?.to_num();
            if n >= self.table.len() as f64 {
                return Some(0.into());
            }
            refs.push(self.table[n as usize]);
        }
        if kind == 13 {
            return self.extract_dict(et, &refs, parent);
        }
        // extract the referenced objects
        let mut list = Vec::new();
        for pos in refs {
            if !self.raf.seek(pos, 0) {
                return None;
            }
            list.extend(self.extract(et, parent).filter(|v| !v.is_hash()));
        }
        Some(Value::list(list))
    }

    /// The part of `ExtractObject` for a dictionary, given the positions of the keys and after
    /// them those of the values.
    fn extract_dict(&mut self, et: &mut ExifTool, refs: &[i64], parent: Option<&Str>) -> Option<Value> {
        // prevent infinite recursion
        if parent.is_some_and(|p| p.len() > 1000) {
            et.warn("Possible deep recursion while parsing PLIST");
            return None;
        }
        let mut dict = Hv::new(); // return dictionary (will stay empty if tags are saved)
        let (keys, values) = refs.split_at(refs.len() / 2);
        for (i, (&key_pos, &val_pos)) in keys.iter().zip(values).enumerate() {
            // get the entry key
            if !self.raf.seek(key_pos, 0) {
                return None;
            }
            let key = match self.extract(et, None) {
                Some(k) if !k.to_str().is_empty() => k.to_str(),
                _ => continue, // silently ignore bad dict entries
            };
            // get the entry value
            if !self.raf.seek(val_pos, 0) {
                return None;
            }
            // generate an ID for this tag
            let tag = parent.map_or_else(|| key.clone(), |p| [p, &b"/"[..], &key].concat().into());
            self.is_date = false;
            let Some(obj) = self.extract(et, Some(&tag)) else { continue };
            let Some(table) = self.tags else {
                dict.insert(field_name(&key, i), obj);
                continue;
            };
            if obj.is_hash() {
                continue;
            }
            let info = et.get_tag_info(table, &tag).unwrap_or_else(|| {
                let mut name = tag.to_vec();
                capitalize_words(&mut name);
                remove_illegal(&mut name);
                if name.len() < 2 || matches!(name[0], b'-' | b'0'..=b'9') {
                    name = [b"Tag", &Str::from(name).ucfirst()[..]].concat();
                }
                add_tag(et, table, &tag, &name, self.is_date)
            });
            next_tag(et, &info);
            et.handle_tag(table, &tag, obj);
        }
        Some(Value::hash(dict))
    }
}

/// Make sure this is a valid structure field name.
fn field_name(key: &Str, index: usize) -> Str {
    let valid = key.strip_suffix(b"\n").unwrap_or(key);
    if valid.is_empty() || !valid.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        format!("Tag{index}").into() // (generate fake tag name if it had illegal characters)
    } else if !key[0].is_ascii_alphabetic() && key[0] != b'_' {
        [b"_", &key[..]].concat().into() // (must begin with alpha or underline)
    } else {
        key.clone()
    }
}

/// Process binary PLIST data. Returns true on success, with the value of the property list in
/// the "Value" entry of `dir`. Without a table no tags are saved, but the value contains all
/// dictionaries.
pub fn process_binary_plist(et: &mut ExifTool, dir: &mut DirInfo, table: Option<Table>) -> bool {
    if !dir.flag("NoVerboseDir") {
        et.verbose_dir("Binary PLIST", None, None);
    }
    set_order(Order::Big);
    if let Some(data) = &dir.data_pt {
        let is_part = dir.start() != 0 || dir.dir_len.is_some_and(|n| n != 0 && n != data.len() as i64);
        let part = if is_part { data.substr(dir.start(), dir.dir_len.unwrap_or(0)) } else { data.clone() };
        dir.raf = Some(Raf::from_data(part));
    }
    let Some(objects) = dir.raf.clone().and_then(|raf| read_offset_table(raf, table)) else { return false };
    let (mut objects, top) = objects;
    // position file pointer at the top object, and extract it
    if !objects.raf.seek(top, 0) {
        return false;
    }
    let val = objects.extract(et, None);
    let ok = val.is_some();
    dir.set("Value", val);
    ok
}

/// The same for a directory.
pub fn process_binary_plist_dir(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    process_binary_plist(et, dir, Some(table).filter(|t| !t.is_none())).into()
}

/// Read and parse the trailer and the offset table. Also returns the position of the top object.
fn read_offset_table(raf: Raf, tags: Option<Table>) -> Option<(Objects, i64)> {
    if !raf.seek(-32, 2) {
        return None;
    }
    let buff = raf.read_exact(32)?;
    let (int_size, ref_size) = (get8u(&buff, 6), get8u(&buff, 7));
    let number = |pos: i64| Some(get64u(&buff, pos)).filter(|n| *n >= 0);
    let (num_obj, top_obj, table_off) = (number(8)?, number(16)?, number(24)?);
    let is_valid_size = |n: i64| matches!(n, 1..=4 | 8);
    if top_obj >= num_obj || !is_valid_size(int_size) || !is_valid_size(ref_size) || !raf.seek(table_off, 0) {
        return None;
    }
    let buff = raf.read_exact(int_size.checked_mul(num_obj)?)?;
    let table: Vec<i64> =
        (0..num_obj).filter_map(|i| read_int(&buff, i * int_size, int_size)).map(|n| n.to_int()).collect();
    let top = *table.get(top_obj.to_size())?;
    let left = table.len().saturating_mul(100).max(1_000_000);
    Some((Objects { raf, ref_size, table, tags, is_date: false, left, depth: 0, nesting: 0 }, top))
}

/// Extract information from a PLIST file (binary, XML or JSON format). Returns 1 on success, 0
/// if this wasn't valid PLIST.
pub fn process_plist(et: &mut ExifTool, dir: &mut DirInfo, tag_table: Table) -> i64 {
    let start = dir.start().max(0).to_size();
    if dir.data_pt.as_ref().is_none_or(|d| d.get(start) == Some(&b'<')) {
        // process XML PLIST data using the XMP module
        dir.xmp_opts = Some(xmp::ParseOpts { found_proc: Some(found_tag), ..xmp::ParseOpts::default() });
        let result = xmp::process_xmp(et, dir, tag_table);
        dir.xmp_opts = None;
        if result != 0 {
            return result;
        }
    }
    let data = match (&dir.raf, &dir.data_pt) {
        (Some(raf), _) => {
            let buff = if raf.seek(0, 0) { raf.read(64) } else { Str::EMPTY };
            if buff.is_empty() {
                return 0;
            }
            buff
        }
        (None, Some(data)) => data.clone(),
        _ => return 0,
    };
    if data.get(start..).is_some_and(|d| d.starts_with(b"bplist0")) {
        // binary PLIST file
        et.set_file_type_to(Some("PLIST"), Some("application/x-plist"), None);
        et.set_group1 = Some("PLIST".into());
        if !process_binary_plist(et, dir, Some(table("PLIST::Main"))) {
            et.error("Error reading binary PLIST file");
        }
        et.set_group1 = None;
        1
    } else if data.starts_with(b"{\"") {
        // JSON PLIST
        if let Some(raf) = &dir.raf {
            raf.seek(0, 0);
        }
        process_json(et, dir, Table::none())
    } else if et.file_ext.as_ref().is_some_and(|e| *e == "PLIST") && data.starts_with(b"\xfe\xff\0") {
        // (have seen very old PLIST files encoded as UCS-2BE with leading BOM)
        et.error("Old PLIST format currently not supported");
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::testing;

    fn read(data: &[u8]) -> Option<String> {
        let mut dir = DirInfo { data_pt: Some(data.into()), ..DirInfo::default() };
        process_binary_plist(&mut ExifTool::new(), &mut dir, None).then(|| dir.get("Value").to_string())
    }

    /// Objects with one byte for each reference and position.
    fn plist(objects: &[&[u8]]) -> Vec<u8> {
        let mut data = b"bplist00".to_vec();
        let mut table = Vec::new();
        for obj in objects {
            table.push(data.len() as u8);
            data.extend_from_slice(obj);
        }
        let offset = data.len() as u8;
        data.extend(table);
        data.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        for n in [objects.len() as u8, 0, offset] {
            data.extend([0, 0, 0, 0, 0, 0, 0, n]);
        }
        data
    }

    // (expected values are those of ExifTool, which has "True" and "False" the wrong way around)
    #[test]
    fn binary_format() {
        let data = b"bplist00\xd5\x01\x02\x03\x04\x05\x06\x07\x10\x17\x18QaTlistQcSbigSuid\x10\x01\xa5\x08\x09\x0a\x0b\x0d\
            \x09Qx#?\xf8\0\0\0\0\0\0\xd1\x0c\x06Wdropped\xa2\x0e\x0f\x10\x02\x10\x03\xd3\x11\x12\x13\x14\x15\x16R2dSe eb\0f\0\xe9\
            B\x01\x02\x13\xff\xff\xff\xff\xff\xff\xff\xffb\0\xe9 \xac\x13\0\0\x01\0\0\0\0\0\x81\x01,\
            \x08\x13\x15\x1a\x1c $&,-/8;CFHJQTX]`inw\0\0\0\0\0\0\x01\x01\
            \0\0\0\0\0\0\0\x19\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0z";
        let fields = "_2d=(Binary data 2 bytes),Tag1=18446744073709551615,Tag2=\u{e9}\u{20ac}";
        let expected = format!("{{a=1,list=[False, x, 1.5, 2, 3],c={{{fields}}},big=1099511627776,uid=300}}");
        assert_eq!(read(data).unwrap(), expected);
        assert_eq!(read(&data[..data.len() - 1]), None);
        assert_eq!(read(b"bplist00"), None);
    }

    #[test]
    fn objects_that_contain_themselves() {
        assert_eq!(read(&plist(&[b"\xa1\x01", b"\x10\x05"])).unwrap(), "5");
        let val = read(&plist(&[b"\xd1\x01\x00", b"Qk"])).unwrap();
        assert_eq!(val.matches("k=").count(), 99);
        // (ExifTool would take almost forever for this)
        assert!(read(&plist(&[b"\xa2\x00\x00"])).is_some());
        assert!(read(&plist(&[b"\xd2\x01\x01\x00\x00", b"Qk"])).is_some());
    }

    #[test]
    fn xml_format() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
            \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>a</key>\
            <string>x&amp;y</string><key>list</key><array><integer>1</integer><real>2.5</real><true/></array>\n\
            <key>d</key><dict><key>date</key><date>2020-01-02T03:04:05Z</date><key>bin</key><data>AAEC</data></dict>\
            <key>arr</key><array><dict><key>k</key><string>1</string></dict><dict><key>k</key><string>2</string>\
            </dict></array></dict></plist>";
        let tags = [
            "XML:TagA=x&y",
            "XML:List=[1,2.5,True]",
            "XML:DDate=2020:01:02 03:04:05Z",
            r"XML:DBin=REF<\x00\x01\x02>",
            "XML:ArrK=[1,2]",
        ];
        assert_eq!(testing::read(&mut ExifTool::new(), |et, dir| process_plist(et, dir, Table::none()), xml), tags);
    }
}
