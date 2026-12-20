// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `ICC_Profile.pm`: ICC color profiles.

use crate::engine::binary::{be32, get16u, get32u, read_value, read_value_count, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, get_lang_info, get_tag_table, table, Table};
use crate::engine::tag::{Conv, SubDir, TagId, TagInfo, TagRef};
use crate::engine::ExifTool;
use crate::perl::eval::Vars;
use crate::perl::num::warn_undef_var;
use crate::perl::pstr::is_space;
use crate::perl::regex::split_words;
use crate::perl::{PStr, Sv};
use crate::{pdata, psprintf, taginfo};

/// Convert an MD5 digest from a list of numbers to hex.
///
/// @perl Image::ExifTool::ICC_Profile::HexID
fn hex_id(val: &Sv) -> Sv {
    if val.is_undef() {
        warn_undef_var("$val", "split");
    }
    let text = val.to_pstr();
    let vals: Vec<PStr> = split_words(&text);
    // return a simple zero if no MD5 done
    if vals.iter().all(|v| v.starts_with(b"0")) {
        return 0.into();
    }
    vals.into_iter().flat_map(|v| psprintf!("%.2x", v).to_vec()).collect::<Vec<u8>>().into()
}

/// Get formatted value from ICC tag (which has the type embedded), or undef if the format
/// isn't supported.
///
/// The following types are handled by BinaryTables: chromaticityType, colorantTableType,
/// measurementType, viewingConditionsType.
/// The following types are currently not handled (most are large tables): curveType,
/// lut16Type, lut8Type, lutAtoBType, lutBtoAType, namedColor2Type, parametricCurveType,
/// profileSeqDescType, responseCurveSet16Type.
/// The multiLocalizedUnicodeType must be handled by the calling routine.
///
/// @perl Image::ExifTool::ICC_Profile::FormatICCTag
fn format_icc_tag(data: &PStr, offset: i64, size: i64) -> Sv {
    if size < 8 {
        return Sv::Undef;
    }
    let start = offset + 8; // (after the type and 4 bytes of padding)
    let len = size - 8;
    let text = |n: i64| data.substr(start, n);
    let array = |format: &str, item: f64| {
        read_value_count(data, start, format.as_bytes(), Some(len as f64 / item), Some(len))
    };
    match &data.substr(offset, 4)[..] {
        // colorantOrderType
        b"clro" if size >= 12 && size >= get32u(data, start) + 12 => {
            let items = data.substr(offset + 12, get32u(data, start));
            items.iter().map(|b| (*b as i8).to_string()).collect::<Vec<_>>().join(" ").into()
        }
        // dataType: format 0 is UTF-8 data
        // binary data and other data types treat as binary (ie. don't format)
        b"data" if size >= 12 && get32u(data, start) == 0 => data.substr(offset + 12, size - 12).into(),
        // dateTimeType
        b"dtim" if size >= 20 => {
            let v = |i: i64| get16u(data, start + 2 * i);
            format!("{:04}:{:02}:{:02} {:02}:{:02}:{:02}", v(0), v(1), v(2), v(3), v(4), v(5)).into()
        }
        // s15Fixed16ArrayType
        b"sf32" => array("fixed32s", 4.0),
        // signatureType
        b"sig " if size >= 12 => text(4).into(),
        // textType
        b"text" => text(len).into(),
        // textDescriptionType (ref 2, replaced by multiLocalizedUnicodeType)
        b"desc" if size >= 12 && size >= get32u(data, start) + 12 => {
            // truncate at null terminator
            data.substr(offset + 12, get32u(data, start)).before_null().into()
        }
        // u16Fixed16ArrayType
        b"uf32" => array("fixed32u", 4.0),
        // uInt32ArrayType
        b"ui32" => array("int32u", 4.0),
        // uInt64ArrayType
        b"ui64" => array("int64u", 8.0),
        // uInt8ArrayType
        b"ui08" => array("int8u", 1.0),
        // XYZType
        b"XYZ " => {
            let xyz = |pos: i64| read_value(data, offset + pos, "fixed32s", Some(3), Some(size - pos));
            let items = (8..).step_by(12).take_while(|pos| pos + 12 <= size).map(|pos| xyz(pos).to_pstr());
            items.collect::<Vec<_>>().join(&b", "[..]).into()
        }
        _ => Sv::Undef, // data type is not supported
    }
}

/// Process ICC metadata record (ref 5).
///
/// @perl Image::ExifTool::ICC_Profile::ProcessMetadata
fn process_metadata(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let (data, start, len) = (dir.data(), dir.start(), dir.len());
    if len < 16 || data.substr(start, 4) != "dict" {
        et.warn("Invalid ICC meta dictionary");
        return 0;
    }
    let num = get32u(&data, start + 8);
    et.verbose_dir("Metadata", Some(num), None);
    let size = get32u(&data, start + 12);
    if size < 16 {
        et.warn("Invalid ICC meta record size");
        return 0;
    }
    // NOTE: In the example the minimum offset is 20,
    // but this doesn't jive with the table (both in ref 5)
    let min = 16 + size * num;
    for index in 0..num {
        let entry = start + 16 + size * index;
        if entry + size > start + len {
            et.warn("Truncated ICC meta dictionary");
            break;
        }
        let field = |i: i64| get32u(&data, entry + 4 * i);
        let (name, name_len, value, value_len) = (field(0), field(1), field(2), field(3));
        if name == 0 || value == 0 {
            continue; // ignore if offsets are zero
        }
        if name < min || name + name_len > len || value < min || value + value_len > len {
            et.warn("Corrupted ICC meta dictionary");
            break;
        }
        let tag = data.substr(start + name, name_len);
        let val = data.substr(start + value, value_len);
        let tag = et.decode_to(&tag, Some("UTF16"), Order::Big, Some("UTF8"), None);
        let val = et.decode_order(&val, "UTF16", Order::Big);
        // generate tagInfo if it doesn't exist
        let id = TagId::new(tag.clone());
        if !table.contains(&id) {
            let name = metadata_name(&tag);
            if name.is_empty() {
                continue;
            }
            et.vprint(0, psprintf!("%s[adding %s]\n", &et.indent, &tag));
            add_tag_to_table(table, &id, TagInfo::new(name), false);
        }
        et.handle_tag(table, id, val);
    }
    1
}

/// Make a name from a key like "CMF_product": spaces are removed and words capitalized.
fn metadata_name(key: &[u8]) -> Vec<u8> {
    let mut name = Vec::new();
    let mut start = true; // (of a word)
    for &b in key {
        if is_space(b) {
            start = true;
            continue;
        }
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
            name.push(if start { b.to_ascii_uppercase() } else { b });
        }
        start = false;
    }
    name
}

/// Write ICC profile file. Returns 1 on success, 0 if this wasn't a valid ICC file, or -1
/// if a write error occurred.
///
/// @perl Image::ExifTool::ICC_Profile::WriteICC
fn write_icc(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // first make sure this is a valid ICC file (or no file at all)
    let head = dir.raf.as_ref().map(|r| r.read(24)).unwrap_or_default();
    if !head.is_empty() && validate_icc(&head).is_some() {
        return 0;
    }
    // now write the new ICC
    match write_icc_profile(et, dir, table).filter(|d| !d.is_empty()) {
        Some(data) => {
            if !dir.out_file.as_ref().is_some_and(|out| out.write(&data)) {
                return -1;
            }
        }
        None => {
            et.error("No ICC information to write");
        }
    }
    1
}

/// Write ICC data as a block.
///
/// @perl Image::ExifTool::ICC_Profile::WriteICC_Profile
fn write_icc_profile(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> Option<PStr> {
    // (don't write AsShotICCProfile or CurrentICCProfile here)
    if !dir.name().is_empty() && dir.name() != "ICC_Profile" {
        return None;
    }
    let nv = et.get_new_value_hash(&table("Extra").info("ICC_Profile")?, None)?;
    let val = et.get_new_value(&nv).unwrap_or_else(|| "".into());
    if et.is_overwriting(&nv, Some(&val)) == 0 {
        return None;
    }
    et.w.changed += 1;
    Some(val.data())
}

/// Validate ICC data. Returns an error message if there is a problem.
///
/// @perl Image::ExifTool::ICC_Profile::ValidateICC
pub fn validate_icc(data: &PStr) -> Option<String> {
    if data.len() < 24 {
        return Some("Invalid ICC profile".into());
    }
    let color_space = |s: &[u8]| match s {
        b"XYZ " | b"Lab " | b"Luv " | b"YCbr" | b"Yxy " | b"RGB " | b"GRAY" | b"HSV " => true,
        b"HLS " | b"CMYK" | b"CMY " | b"\0\0\0\0" => true,
        [b'2'..=b'9' | b'A'..=b'F', b'C', b'L', b'R'] => true,
        [b'n', b'c', a, b] => *a != b'\n' && *b != b'\n',
        _ => false,
    };
    let bad = if !color_space(&data[20..24]) {
        "connection space"
    } else if !color_space(&data[16..20]) {
        "color space"
    } else if !pdata!("ICC_Profile.pm/profileClass").contains(&data[12..16]) {
        "profile class"
    } else {
        return None;
    };
    Some(format!("Invalid ICC profile (bad {bad})"))
}

/// Process ICC profile file.
///
/// @perl Image::ExifTool::ICC_Profile::ProcessICC
fn process_icc(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    // check to see if this is a valid ICC profile file
    let Some(head) = raf.read_exact(24).filter(|d| validate_icc(d).is_none()) else { return 0 };
    et.set_file_type();
    // read the profile
    let size = be32(&head, 0);
    if size < 128 || size & 0x8000_0000 != 0 {
        et.error(format!("Bad ICC Profile length ({size})"));
        return 1;
    }
    raf.seek(0, 0);
    let Some(data) = raf.read_exact(size) else {
        et.error("Truncated ICC profile");
        return 1;
    };
    process_icc_profile(et, &mut DirInfo::from_data(data), table("ICC_Profile::Main"))
}

/// Process ICC_Profile record.
///
/// @perl Image::ExifTool::ICC_Profile::ProcessICC_Profile
pub fn process_icc_profile(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let (data, start, dir_len) = (dir.data(), dir.start(), dir.len());
    if dir_len < 4 {
        return 0;
    }
    // extract binary ICC_Profile data block if binary mode or requested
    // (don't extract from AsShotICCProfile or CurrentICCProfile)
    let name = dir.get("Name").to_pstr();
    if (et.is_requested("icc_profile")
        || (et.flag("TAGS_FROM_FILE") && !et.excl_tag_lookup.contains(&b"icc_profile"[..])))
        && (name.is_empty() || name == "ICC_Profile")
    {
        et.found_tag("ICC_Profile", data.substr(start, dir_len));
    }
    set_order(Order::Big); // ICC_Profile is always big-endian

    // check length of table
    let len = get32u(&data, start);
    if len != dir_len || len < 128 {
        et.warn(format!("Bad length ICC_Profile (length {len})"));
        if len < 128 || dir_len < len {
            return 0;
        }
    }
    let pos = start + 128; // position at start of table
    let num = get32u(&data, pos);
    if !(1..0x100).contains(&num) || num * 12 + 132 > dir_len {
        let num = if pos + 4 > data.len() as i64 {
            // (there is no table at all)
            warn_undef_var("$numEntries", "numeric lt (<)");
            warn_undef_var("$numEntries", "concatenation (.) or string");
            String::new()
        } else {
            num.to_string()
        };
        et.warn(format!("Bad ICC_Profile table ({num} entries)"));
        return 0;
    }
    if et.options.verbose.truthy() {
        et.verbose_dir("ICC_Profile", Some(num), Some(dir_len));
        let header = TagInfo::new("ProfileHeader");
        header.set_sub_dir(Some(SubDir::default()));
        et.verbose_info(None, Some(&header.into_ref()), &Parms::default());
    }
    // increment ICC dir count
    let count = et.dir_count.entry("ICC".into()).or_default();
    *count += 1;
    if *count > 1 {
        et.set_group1 = Some(format!("+{count}").into());
    }
    // process the header block
    let sub_dir = |name: PStr, start: i64, len: i64| {
        DirInfo {
            data_pt: Some(data.clone()),
            data_len: dir.data_len,
            dir_start: Some(start),
            dir_len: Some(len),
            parent: Some(dir.name()),
            dir_name: Some(name.clone()),
            ..DirInfo::default()
        }
        .with("Name", name)
    };
    let mut header = sub_dir("ProfileHeader".into(), start, 128);
    header.dir_name = Some("Header".into());
    et.process_directory(&mut header, table("ICC_Profile::Header"));

    let pos = pos + 4; // skip item count
    for index in 0..num {
        let entry = pos + 12 * index;
        let id = TagId::new(data.substr(entry, 4));
        let (offset, size) = (get32u(&data, entry + 4), get32u(&data, entry + 8));
        let mut info = et.get_tag_info(tags, &id);
        // unknown tags aren't generated automatically by GetTagInfo()
        // if the tagID's aren't numeric, so we must do this manually:
        if info.is_none() && (et.options.unknown.truthy() || et.options.verbose.truthy()) {
            info = Some(add_tag_to_table(tags, &id, taginfo! { "Unknown" => 1 }, false));
        }
        let Some(info) = info else { continue };
        if offset + size > dir_len {
            et.warn("Bad ICC_Profile table (truncated)");
            break;
        }
        let tag = Element { tags, id, info, index, start: start + offset, size };
        // handle multiLocalizedUnicodeType
        if tag.kind(&data) == "mluc" && !tag.info.is_sub_dir() {
            tag.process_languages(et, &data);
            continue;
        }
        let Some(sub) = tag.info.sub_dir() else {
            tag.process_value(et, &data);
            continue;
        };
        tag.verbose_info(et, &data, Sv::Undef);
        let name = tag.info.name();
        let mut sub_info = sub_dir(name.clone(), tag.start, tag.size);
        sub_info.data_pos = dir.data_pos;
        let Some(new_table) = sub.tag_table.as_ref().and_then(get_tag_table) else {
            crate::perl::warn(format!("Must specify TagTable for SubDirectory {name}\n"));
            continue;
        };
        if let Some(e) = &sub.validate {
            let mut vars = Vars::et();
            vars.set("type", tag.kind(&data));
            if !et.run_expr(e, &mut vars).is_ok_and(|v| v.truthy()) {
                et.warn(format!("Invalid ICC {name} data"));
                continue;
            }
        }
        et.process_directory_with(&mut sub_info, new_table, sub.process_proc.as_ref());
    }
    et.set_group1 = None;
    1
}

/// An element of the profile.
struct Element {
    tags: Table,
    id: TagId,
    info: TagRef,
    index: i64,
    start: i64,
    size: i64,
}

impl Element {
    /// Type of the data.
    fn kind(&self, data: &PStr) -> PStr {
        if self.size > 4 {
            data.substr(self.start, 4)
        } else {
            "err ".into()
        }
    }

    fn parms(&self, data: &PStr) -> Parms {
        Parms {
            table: Some(self.tags),
            index: Some(self.index),
            format: Some([b"type '", &self.kind(data)[..], b"'"].concat().into()),
            ..Parms::at(data, self.start, self.size)
        }
    }

    fn verbose_info(&self, et: &mut ExifTool, data: &PStr, value: Sv) {
        if et.options.verbose.truthy() {
            let parms = Parms { value: value.defined(), ..self.parms(data) };
            et.verbose_info(Some(&self.id), Some(&self.info), &parms);
        }
    }

    fn process_value(&self, et: &mut ExifTool, data: &PStr) {
        // format the value
        let value = format_icc_tag(data, self.start, self.size);
        self.verbose_info(et, data, value.clone());
        if value.is_defined() {
            et.found_tag(&self.info, value);
        } else {
            // treat unsupported formats as binary data
            if self.info.value_conv().is_none() {
                self.info.set_value_conv(Some(Conv::expr("\\$val")));
            }
            et.found_tag(&self.info, data.substr(self.start, self.size));
        }
    }

    /// The definition of the tag for a language like "deDE", or `None` for the default language
    /// and invalid codes.
    fn language(&self, code: &[u8]) -> Option<TagRef> {
        let &[a, b, c, d] = code else { return None };
        // validate language code and change to standard case (just in case)
        if !code.iter().all(u8::is_ascii_alphabetic) {
            return None;
        }
        let lang = [a | 0x20, b | 0x20, b'-', c & !0x20, d & !0x20];
        if lang == *b"en-US" { None } else { get_lang_info(&self.info, &lang) }
    }

    /// multiLocalizedUnicodeType: a string in one or more languages.
    fn process_languages(&self, et: &mut ExifTool, data: &PStr) {
        let count = get32u(data, self.start + 8);
        let record_len = get32u(data, self.start + 12);
        if self.size < 28 || record_len < 12 {
            return;
        }
        for i in 0..count {
            let pos = self.start + 16 + i * record_len;
            let is_complete = pos + record_len <= self.start + self.size;
            // (this adds the definition for the language even if the text turns out to be missing)
            let info = if is_complete { self.language(&data.substr(pos, 4)) } else { None };
            let (len, start) = (get32u(data, pos + 4), get32u(data, pos + 8));
            if !is_complete || start + len > self.size {
                et.warn(format!("Corrupted {} data", self.info.name()));
                return;
            }
            let text = et.decode(&data.substr(self.start + start, len), "UTF16");
            let parms = Parms {
                tag_info: Some(info.unwrap_or_else(|| self.info.clone())),
                value: Some(Sv::from(&text)),
                start: Some(self.start + start),
                size: Some(len),
                ..self.parms(data)
            };
            et.handle_tag_with(self.tags, &self.id, text, parms);
        }
    }
}

crate::subs! { "Image::ExifTool::ICC_Profile" =>
    Process ProcessICC = process_icc;
    Process WriteICC = write_icc;
    Process ProcessICC_Profile = process_icc_profile;
    Process ProcessMetadata = process_metadata;
    Write WriteICC_Profile = write_icc_profile;
    Val HexID = |_, a| hex_id(&a.first().cloned().unwrap_or_default());
    Val ValidateICC = |_, a| validate_icc(&a.first().map(Sv::data).unwrap_or_default()).into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::set32;

    #[test]
    fn values() {
        set_order(Order::Big);
        let format = |kind: &str, data: &[u8]| {
            let d = [kind.as_bytes(), &[0; 4], data].concat();
            format_icc_tag(&d.as_slice().into(), 0, d.len() as i64).defined().map(|v| v.to_text())
        };
        let format_ok = |kind, data: &[u8]| format(kind, data).unwrap();
        assert_eq!(format_ok("clro", &[0, 0, 0, 3, 1, 2, 0xff]), "1 2 -1");
        assert_eq!(format_ok("data", b"\0\0\0\0text"), "text");
        assert!(format("data", b"\0\0\0\x01text").is_none());
        assert_eq!(format_ok("dtim", &[7, 0xe8, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5]), "2024:01:02 03:04:05");
        assert_eq!(format_ok("sf32", &[0, 1, 0x80, 0, 0xff, 0xff, 0, 0]), "1.5 -1");
        // (an incomplete number at the end is read as well)
        let data = PStr::from(&b"sf32\0\0\0\0\x00\x01\x80\x00\x00\x02\x40\x00"[..]);
        assert_eq!(format_icc_tag(&data, 0, 14).to_text(), "1.5 2.25");
        assert_eq!(format_ok("sf32", b""), "");
        assert_eq!(format_ok("sig ", b"ABCDEF"), "ABCD");
        assert_eq!(format_ok("desc", b"\0\0\0\x08name\0abc"), "name");
        assert_eq!(format_ok("ui08", &[1, 2, 255]), "1 2 255");
        let xyz = [set32(0x10000), set32(0x8000), set32(0), set32(0x4000), set32(0), set32(0)].concat();
        assert_eq!(format_ok("XYZ ", &xyz), "1 0.5 0, 0.25 0 0");
        assert_eq!(format_ok("XYZ ", b""), "");
        assert!(format("curv", b"\0\0\0\0").is_none());
    }

    #[test]
    fn helpers() {
        assert_eq!(hex_id(&"1 2 171".into()).to_text(), "0102ab");
        assert_eq!(hex_id(&"0 0 0".into()).to_text(), "0");
        assert_eq!(metadata_name(b"CMF_product (a b) x"), b"CMF_productaBX");
        let head = |class: &[u8], space: &[u8], pcs: &[u8]| [&[0; 12], class, space, pcs].concat().into();
        assert_eq!(validate_icc(&head(b"mntr", b"RGB ", b"XYZ ")), None);
        assert_eq!(validate_icc(&head(b"mntr", b"6CLR", b"\0\0\0\0")), None);
        assert_eq!(validate_icc(&head(b"mntx", b"RGB ", b"XYZ ")).unwrap(), "Invalid ICC profile (bad profile class)");
        assert_eq!(validate_icc(&head(b"mntx", b"rgb ", b"XYZ ")).unwrap(), "Invalid ICC profile (bad color space)");
        assert_eq!(validate_icc(&"short".into()).unwrap(), "Invalid ICC profile");
    }
}
