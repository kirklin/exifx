// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `WriteIPTC.pl`: writing IPTC information, and the conversions of its values that
//! are needed only for writing.

use crate::data::Node;
use crate::engine::charset::fix_utf8;
use crate::engine::convert::{is_hex, is_int, time_zone_string};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{get_tag_table, require, table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::{addr, ExifTool};
use crate::formats::iptc::{
    big_endian, fix_swapped, handle_coded_charset, is_standard_iptc, translate_coded_string, warn_outside,
};
use crate::perl::regex::split_words;
use crate::perl::time::{gmtime, localtime, now, timelocal, Tm};
use crate::perl::{self, num, pack, unpack, PStr, Sv};
use crate::{pdata, psprintf, rx};
use md5::{Digest, Md5};
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, VecDeque};

/// Dataset 1:90 with the character set of the other strings.
const CODED_CHARACTER_SET: (i64, i64) = (1, 90);

// ---- conversions -------------------------------------------------------------------------

/// Inverse print conversion for CodedCharacterSet.
///
/// @perl Image::ExifTool::IPTC::PrintInvCodedCharset
fn print_inv_coded_charset(val: &PStr) -> PStr {
    if let Some(code) = pdata!("WriteIPTC.pl/iptcCharsetInv").lookup(val.to_ascii_uppercase()) {
        return code.to_pstr();
    }
    // translate ESC chars
    let Some(code) = rx!(r"ESC *"; "i").replace_all(val, |_| "\x1b".into()) else {
        perl::warn("Bad syntax (use 'UTF8' or 'ESC X Y[, ...]')\n");
        return val.clone();
    };
    // remove comma separators and spaces
    let code = rx!(r", \x1b").replace_all(&code, |_| "\x1b".into()).unwrap_or(code);
    code.iter().copied().filter(|b| *b != b' ').collect::<Vec<u8>>().into()
}

/// Generate IPTC-format date (YYYYmmdd) from an EXIF-format date or date/time string.
/// Returns undef and issues a warning on error.
///
/// @perl Image::ExifTool::IPTC::IptcDate
fn iptc_date(val: &PStr) -> Sv {
    let date = rx!(r"^.*?(\d{4})[-:/.]?(\d{2})[-:/.]?(\d{2}).*"; "s");
    match date.replace(val, |m| [m.pstr(1), m.pstr(2), m.pstr(3)].concat().into()) {
        Some(date) => date.into(),
        None => {
            perl::warn("Invalid date format (use YYYY:mm:dd)\n");
            Sv::Undef
        }
    }
}

/// Generate IPTC-format time (HHMMSS+HHMM) from an EXIF-format time (HH:MM:SS[+/-HH:MM]) or
/// date/time string. Returns undef and issues a warning on error.
///
/// @perl Image::ExifTool::IPTC::IptcTime
fn iptc_time(val: &PStr) -> Sv {
    let time = rx!(r"(.*?)\b(\d{1,2})(:?)(\d{2})(:?)(\d{2})(\S*)\s*$"; "s").captures(val);
    let Some(m) = time.filter(|m| !m.pstr(3).is_empty() || m.pstr(5).is_empty()) else {
        perl::warn("Invalid time format (use HH:MM:SS[+/-HH:MM])\n");
        return Sv::Undef; // time format error
    };
    let time = psprintf!("%.2d%.2d%.2d", m.pstr(2), m.pstr(4), m.pstr(6));
    let zone = m.pstr(7);
    let zone = if let Some(z) = rx!(r"([+-]\d{1,2}):?(\d{2})").captures(&zone) {
        psprintf!("%+.2d%.2d", z.pstr(1), z.pstr(2))
    } else if zone.iter().any(|b| b.eq_ignore_ascii_case(&b'z')) {
        "+0000".into() // UTC
    } else {
        // use local system timezone by default
        match local_zone(&m.pstr(1), [m.int(2), m.int(4), m.int(6)]) {
            Ok(zone) => zone.replace(':', "").into(),
            Err(msg) => return perl::die(msg),
        }
    };
    [time, zone].concat().into()
}

/// The local time zone at a time of a day.
fn local_zone(date: &[u8], [hour, min, sec]: [i64; 3]) -> Result<String, PStr> {
    let (tm, time) = match rx!(r"^(\d{4}):(\d{2}):(\d{2})\s*$").captures(date) {
        // we were given a date too, so determine the local timezone
        // offset at the specified date/time
        Some(d) => {
            let (year, mon, mday) = (d.int(1), d.int(2) - 1, d.int(3));
            let time = timelocal([sec, min, hour, mday, mon, year])?;
            (Tm { sec, min, hour, mday, ..Tm::default() }, time.to_int())
        }
        // it is difficult to get the proper local timezone offset for this
        // time because the date tag is written separately.  (The offset may be
        // different on a different date due to daylight savings time.)  In this
        // case the best we can do easily is to use the current timezone offset.
        None => {
            let time = now() as i64;
            (localtime(time), time)
        }
    };
    // compute the number of minutes between this and UTC
    let gm = gmtime(time);
    let days = match tm.mday - gm.mday {
        d @ -1..=1 => d,
        // account for case where one date wraps to the first of the next month
        _ if tm.mday == 1 => 1,
        _ => -1,
    };
    Ok(time_zone_string((tm.hour - gm.hour) * 60 + tm.min - gm.min + days * 24 * 60))
}

/// Inverse print conversion for IPTC date or time value: it may be "now".
///
/// @perl Image::ExifTool::IPTC::InverseDateOrTime
fn inverse_date_or_time(et: &mut ExifTool, val: &Sv) -> Sv {
    if val.data().eq_ignore_ascii_case(b"now") {
        return et.time_now(true).into();
    }
    val.clone()
}

/// Convert picture number.
///
/// @perl Image::ExifTool::IPTC::ConvertPictureNumber
fn convert_picture_number(val: &PStr) -> PStr {
    if val[..] == [0; 16] {
        return "Unknown".into();
    }
    let vals = if val.len() >= 16 { unpack("nNA8n", val) } else { Vec::new() };
    let [manufacturer, equipment, date, number] = &vals[..] else { return "<format error>".into() };
    let name = pdata!("WriteIPTC.pl/manufacturer").lookup_int(manufacturer.to_int());
    let name = name.map(|n| format!(" ({})", n.text())).unwrap_or_default();
    let date = date.to_pstr();
    let date = rx!(r"(\d{4})(\d{2})(\d{2})")
        .replace(&date, |m| [&m.pstr(1)[..], b":", &m.pstr(2), b":", &m.pstr(3)].concat().into())
        .unwrap_or(date);
    let start = format!("{}{name}, equip {}, ", manufacturer.to_text(), equipment.to_text());
    [start.as_bytes(), &date, format!(", no. {}", number.to_text()).as_bytes()].concat().into()
}

/// Inverse picture number conversion. Returns undef on error.
///
/// @perl Image::ExifTool::IPTC::InvConvertPictureNumber
fn inv_convert_picture_number(val: &PStr) -> Sv {
    // remove manufacturer description
    let val = rx!(r"\(.*\)").replace_all(val, |_| PStr::EMPTY).unwrap_or_else(|| val.clone());
    // remove date separators, and turn remaining non-numbers to spaces
    let digit_or_space = |b: &u8| if b.is_ascii_digit() { *b } else { b' ' };
    let text: Vec<u8> = val.iter().filter(|b| **b != b':').map(digit_or_space).collect();
    let vals: Vec<Sv> = split_words(&text).into_iter().map(Sv::from).collect();
    // (ExifTool also accepts "unknown", but the letters are gone at this point)
    if vals.len() >= 4 { Sv::str(pack("nNA8n", &vals)) } else { Sv::Undef }
}

// ---- formats -----------------------------------------------------------------------------

/// Format of a dataset, or the default of its table.
fn format_of(info: &TagRef) -> PStr {
    let format = info.format().filter(|f| !f.is_empty());
    format.or_else(|| info.table()?.format()).unwrap_or_default()
}

/// Minimum and maximum length of a value. The maximum is the same as the minimum if there is
/// none.
fn limits(min: i64, max: i64) -> (i64, i64) {
    (min, if max != 0 { max } else { min })
}

/// Validate a raw value for writing, and possibly change it. Returns a message if it is not
/// valid.
///
/// @perl Image::ExifTool::IPTC::CheckIPTC
fn check_iptc(et: &mut ExifTool, info: &TagRef, val: &mut Sv) -> Option<PStr> {
    let format = format_of(info);
    if let Some(m) = rx!(r"^int(\d+)").captures(&format) {
        return check_int(m.int(1) / 8, val);
    }
    let Some(m) = rx!(r"^(string|digits|undef)\[?(\d+),?(\d*)\]?$").captures(&format) else {
        return Some(format!("Bad IPTC Format ({format})").into());
    };
    let (kind, (min, max)) = (m.pstr(1), limits(m.int(2), m.int(3)));
    if kind == "string" {
        return None; // (must truncate strings later, after recoding)
    }
    let mut data = val.data();
    if kind == "digits" {
        if !rx!(r"^\d*$").is_match(&data) {
            return Some("Non-numeric characters in value".into());
        }
        let missing = min - data.len() as i64;
        if missing > 0 && !data.is_empty() {
            // left pad with zeros if necessary
            data = [vec![b'0'; missing as usize], data.to_vec()].concat().into();
            *val = data.clone().into();
        }
    }
    let len = data.len() as i64;
    let ignore = et.options.ignore_minor_errors.truthy();
    if len < min {
        if !ignore {
            return Some(format!("[Minor] String too short (minlen is {min})").into());
        }
        et.w.check_warn = Some(format!("String too short for IPTC:{} (written anyway)", info.name()).into());
    } else if len > max && !ignore {
        et.w.check_warn = Some(format!("[Minor] IPTC:{} exceeds length limit (truncated)", info.name()).into());
        *val = data.substr(0, max).into();
    }
    None
}

/// Check an integer of a number of bytes.
fn check_int(bytes: i64, val: &mut Sv) -> Option<PStr> {
    if !matches!(bytes, 1 | 2 | 4) {
        return Some(format!("Can't write {bytes}-byte integer").into());
    }
    let text = val.data();
    if !is_int(&text) {
        if !is_hex(&text) {
            return Some("Not an integer".into());
        }
        *val = num::hex(&text);
    }
    (num::to_uv(val) >> (8 * bytes) != 0).then(|| format!("Value too large for {bytes}-byte format").into())
}

/// Format a value for writing, or convert an existing value (`read`). `rec` is the number of
/// the record. The character set for the translation is changed if this is the tag for it.
///
/// @perl Image::ExifTool::IPTC::FormatIPTC
fn format_iptc(et: &mut ExifTool, info: &TagRef, val: &mut Sv, set: &mut Option<PStr>, rec: i64, read: bool) {
    let format = format_of(info);
    if let Some(m) = rx!(r"^int(\d+)").captures(&format) {
        if !read {
            let number = num::to_uv(val);
            *val = Sv::str(match m.int(1) / 8 {
                1 => vec![number as u8],
                2 => (number as u16).to_be_bytes().to_vec(),
                _ => (number as u32).to_be_bytes().to_vec(),
            });
        } else if val.data().len() <= 8 {
            // limit integer conversion to 8 bytes long
            *val = big_endian(&val.data()).into();
        }
        return;
    }
    if !format.starts_with(b"string") {
        return;
    }
    let mut text = val.data();
    if rec == 1 {
        if info.name() == "CodedCharacterSet" {
            *set = handle_coded_charset(et, &text);
        }
    } else if set.is_some() && rec < 7 && !text.is_ascii() {
        translate_coded_string(et, &mut text, set, read);
    }
    // must check length now (after any string recoding)
    let limit = rx!(r"^string\[(\d+),?(\d*)\]$").captures(&format).filter(|_| !read);
    if let Some((min, max)) = limit.map(|m| limits(m.int(1), m.int(2))) {
        let len = text.len() as i64;
        if len < min {
            if et.warn_minor(format!("String too short for IPTC:{} (padded)", info.name()), 2) {
                text = [&text[..], &vec![b' '; (min - len) as usize]].concat().into();
            }
        } else if len > max && et.warn_minor(format!("IPTC:{} exceeds length limit (truncated)", info.name()), 2) {
            text = text.substr(0, max);
            // make sure UTF-8 is still valid
            if set.clone().unwrap_or_else(|| et.options.charset.to_pstr()) == "UTF8" {
                require("Image::ExifTool::XMP");
                fix_utf8(&mut text, Some(b"."));
            }
        }
    }
    *val = text.into();
}

// ---- writing -----------------------------------------------------------------------------

/// What happened to a tag (`%foundRec`): it existed before, it was deleted, it was created.
const EXISTED: u8 = 1;
const DELETED: u8 = 2;
const CREATED: u8 = 4;

/// A dataset of the old data.
struct Dataset {
    rec: i64,
    tag: i64,
    /// Position of the value
    start: i64,
    /// Position of the next dataset
    end: i64,
    has_size: bool,
}

impl Dataset {
    /// Read the dataset at some position. `None` if there is none.
    fn read(data: &PStr, mut pos: i64, end: i64) -> Option<Dataset> {
        if pos + 5 > end {
            return None;
        }
        // (values may be missing if the data is shorter than it should be)
        warn_outside(data, pos, "$buff", "unpack");
        let head = data.substr(pos, 5);
        if head.is_empty() {
            num::warn_undef_var("$id", "numeric eq (==)");
        }
        if head.first() != Some(&0x1c) {
            return None;
        }
        if head.len() == 1 {
            num::warn_undef_var("$rec", "numeric lt (<)");
        }
        let rec = head.get(1).copied().unwrap_or(0);
        let tag = head.get(2).map_or(-1, |b| i64::from(*b));
        let mut len = head.get(3..5).map_or(0, |b| u64::from(b[0]) << 8 | u64::from(b[1]));
        pos += 5; // step to after field header
        // handle extended IPTC entry if necessary
        if len & 0x8000 != 0 {
            let n = (len & 0x7fff) as i64; // get num bytes in length field
            if pos + n <= end && n <= 8 {
                // determine length (a big-endian, variable sized int)
                len = big_endian(&data.substr(pos, n));
                pos += n;
            } else {
                len = end as u64; // invalid length
            }
        }
        // make sure we don't go past the end of data
        // (this can only happen if original data is bad)
        let next = pos.saturating_add(i64::try_from(len).unwrap_or(i64::MAX)).min(end);
        Some(Dataset { rec: rec.into(), tag, start: pos, end: next, has_size: head.len() == 5 })
    }

    fn value(&self, data: &PStr) -> PStr {
        data.substr(self.start, self.end - self.start)
    }
}

/// Mandatory tags of a record and their values, by tag ID.
fn mandatory_tags(rec: i64) -> Option<Node> {
    pdata!("WriteIPTC.pl/mandatory").lookup_int(rec)
}

/// The new data and what must still be written.
struct Editor {
    dir_name: PStr,
    /// Is this `IPTC::Main`? (Only its records have mandatory tags.)
    is_main: bool,
    /// Table with the tags of each record
    tables: FxHashMap<i64, Table>,
    /// New tags of each record, sorted by tag ID (`@recordList` and `%iptcInfo`)
    new_tags: BTreeMap<i64, VecDeque<TagRef>>,
    /// A tag to write now, because its old value was deleted
    add_now: Option<TagRef>,
    /// Character set of the strings, if it isn't the same as in ExifTool
    charset: Option<PStr>,
    /// What happened to each tag, by the number of the record and the tag ID
    found: FxHashMap<(i64, i64), u8>,
    /// Number of the current record, and its start in the new data
    rec: i64,
    rec_start: usize,
    /// Not 0 if the current record has only mandatory tags; above 1 if one was deleted
    all_mandatory: i64,
    out: Vec<u8>,
}

impl Editor {
    /// Collect the new values for the tables of the records.
    fn new(et: &ExifTool, dir_name: PStr, table: Table) -> Editor {
        // generate lookup so we can find the record numbers
        let mut tables = FxHashMap::default();
        for id in table.keys() {
            let sub_dir = table.info(id.clone()).and_then(|t| get_tag_table(t.sub_dir()?.tag_table.as_ref()?));
            if let (Some(rec), Some(tags)) = (id.as_int(), sub_dir) {
                tables.insert(rec, tags);
            }
        }
        // loop through new values and accumulate all IPTC information
        // into lists based on their IPTC record type
        // (might as well be organized and write our records in order of record number first,
        //  then tag number)
        let mut new_tags: BTreeMap<i64, VecDeque<TagRef>> = BTreeMap::new();
        for info in et.get_new_tag_info_list(None) {
            // ignore tags we aren't writing to this directory
            let rec = tables.iter().find(|(_, t)| info.table() == Some(**t)).map(|(rec, _)| *rec);
            if let Some(rec) = rec {
                new_tags.entry(rec).or_default().push_back(info);
            }
        }
        for tags in new_tags.values_mut() {
            tags.make_contiguous().sort_by_key(tag_id);
        }
        // start by assuming default IPTC encoding
        let charset = Some(et.options.charset_iptc.to_pstr()).filter(|s| *s != et.options.charset.to_pstr());
        Editor {
            dir_name,
            is_main: table.name() == "Image::ExifTool::IPTC::Main",
            tables,
            new_tags,
            add_now: None,
            charset,
            found: FxHashMap::default(),
            rec: -1,
            rec_start: 0,
            all_mandatory: 0,
            out: Vec::new(),
        }
    }

    /// Number of the next record that has new tags.
    fn next_new_record(&self) -> Option<i64> {
        self.new_tags.keys().next().copied()
    }

    fn start_record(&mut self, rec: i64) {
        (self.rec, self.rec_start, self.all_mandatory) = (rec, self.out.len(), 1);
    }

    /// Write out all our records that come before the next record of the old data (or all if
    /// there is no more), or only the tag whose old value was just deleted if the next
    /// dataset is in the same record.
    fn write_new_tags(&mut self, et: &mut ExifTool, next: Option<i64>) {
        if let Some(info) = self.add_now.take() {
            if let Some(rec) = self.next_new_record() {
                self.add_tag(et, rec, &info);
            }
            if next == Some(self.rec) {
                return;
            }
        }
        loop {
            let rec = self.next_new_record();
            if rec != Some(self.rec) {
                self.finish_record(et);
            }
            let Some(rec) = rec else { return };
            if rec != self.rec {
                self.start_record(rec);
            }
            // compare current entry with entry next in line to write out
            // (write out our tags in numerical order even though
            // this isn't required by the IPTC spec)
            if next.is_some_and(|n| n <= rec) {
                return;
            }
            // write the next tag, and remove it from the sorted write list
            let Some(tags) = self.new_tags.get_mut(&rec) else { return };
            let info = tags.pop_front();
            if tags.is_empty() {
                self.new_tags.remove(&rec);
            }
            if let Some(info) = info {
                self.add_tag(et, rec, &info);
            }
        }
    }

    /// Handle mandatory tags in last record unless it was empty.
    fn finish_record(&mut self, et: &mut ExifTool) {
        let rec = self.rec;
        if self.out.len() <= self.rec_start {
            return;
        }
        if self.all_mandatory > 1 {
            // entire record contained mandatory tags, and at least one tag
            // was deleted, so delete entire record unless we specifically
            // added a mandatory tag
            let states = || self.found.iter().filter(|(id, _)| id.0 == rec).map(|(_, state)| state);
            let left = states().filter(|s| *s & (EXISTED | DELETED) == EXISTED).count();
            if left > 0 && states().all(|s| s & CREATED == 0) {
                self.out.truncate(self.rec_start);
                et.vprint(1, format!("    - {left} mandatory tags\n"));
            }
        } else if self.is_main {
            // add required mandatory tags
            let tags = mandatory_tags(rec).map(|t| t.iter());
            let mut tags: Vec<_> = tags.into_iter().flatten().map(|(id, v)| (TagId::new(id.into()), v)).collect();
            tags.sort_by_key(|(id, _)| id.as_int());
            for (id, value) in tags {
                let Some(id) = id.as_int().filter(|id| !self.found.contains_key(&(rec, *id))) else { continue };
                let Some(info) = self.tables.get(&rec).and_then(|t| t.info(id)) else {
                    perl::warn("WriteIPTC: Internal error 2\n");
                    continue;
                };
                let mut value = value.to_sv();
                et.verbose_value(format!("+ IPTC:{}", info.name()), &value, " (mandatory)");
                // apply necessary format conversions
                format_iptc(et, &info, &mut value, &mut self.charset, rec, false);
                // (don't mark as changed if just mandatory tags changed)
                let value = value.data();
                self.out.extend([0x1c, rec as u8, id as u8]);
                self.out.extend((value.len() as u16).to_be_bytes());
                self.out.extend_from_slice(&value);
            }
        }
    }

    /// Reset the flag if a non-mandatory tag is written.
    fn check_mandatory(&mut self, rec: i64, tag: i64) {
        let tags = mandatory_tags(rec);
        if tag < 0 && tags.is_some() && self.all_mandatory != 0 {
            num::warn_undef_var("$tag", "hash element");
        }
        if !tags.is_some_and(|t| t.lookup_int(tag).is_some()) {
            self.all_mandatory = 0;
        }
    }

    /// Write the new values of a tag, if there are any.
    fn add_tag(&mut self, et: &mut ExifTool, rec: i64, info: &TagRef) {
        let Some(nv) = et.get_new_value_hash(info, None) else { return };
        let tag = tag_id(info);
        // only add new values if...
        let found = self.found.get(&(rec, tag)).copied().unwrap_or(0);
        let add = if found & DELETED != 0 {
            // ...tag existed before and was deleted (unless we already added it)
            found & CREATED == 0
        } else if found != 0 {
            // ...tag is List and it existed before
            info.is_list() && !nv.create_only.get()
        } else {
            // ...tag didn't exist before and we are creating it
            nv.is_creating()
        };
        if !add {
            return;
        }
        let values = et.get_new_value_list(&nv);
        if !values.is_empty() {
            self.found.insert((rec, tag), found | CREATED);
        }
        // write tags for each value in list
        for mut value in values {
            et.verbose_value(format!("+ {}:{}", self.dir_name, info.name()), &value, "");
            self.check_mandatory(rec, tag);
            // apply necessary format conversions
            format_iptc(et, info, &mut value, &mut self.charset, rec, false);
            // (note: IPTC string values are NOT null terminated)
            let value = value.data();
            // generate our new entry
            self.out.extend([0x1c, rec as u8, tag as u8]);
            if value.len() <= 0x7fff {
                self.out.extend((value.len() as u16).to_be_bytes());
            } else {
                // extended dataset tag
                self.out.extend(0x8004_u16.to_be_bytes());
                self.out.extend((value.len() as u32).to_be_bytes());
            }
            self.out.extend_from_slice(&value); // add entry to new IPTC data
            et.w.changed += 1;
        }
    }

    /// Decide what to do with a dataset of the old data. Returns false if it is deleted.
    fn keep(&mut self, et: &mut ExifTool, data: &PStr, entry: &Dataset, info: Option<&TagRef>) -> bool {
        let id = (entry.rec, entry.tag);
        if entry.tag < 0 {
            (0..3).for_each(|_| num::warn_undef_var("$tag", "hash element")); // (the data is incomplete)
        }
        // set flag indicating we found this tag
        let state = self.found.entry(id).or_default();
        *state = (*state).max(EXISTED);
        let value = entry.value(data);
        let Some(info) = info else {
            // handle CodedCharacterSet tag
            if id == CODED_CHARACTER_SET {
                self.charset = handle_coded_charset(et, &value);
            }
            return true;
        };
        // write out this record unless we are setting it with a new value
        let Some(nv) = et.get_new_value_hash(info, None) else { return true };
        // remove null terminator if it exists (written by braindead software like Picasa 2.0)
        let is_string = info.format().is_some_and(|f| f.starts_with(b"string"));
        let mut value = Sv::from(if is_string { value.trim_nulls() } else { value });
        let old_charset = self.charset.clone();
        if entry.start > data.len() as i64 {
            value = Sv::Undef; // (the data is shorter than it should be)
        } else {
            format_iptc(et, info, &mut value, &mut self.charset, entry.rec, true);
        }
        if et.is_overwriting(&nv, Some(&value).filter(|v| v.is_defined())) == 0 {
            return true;
        }
        self.charset = old_charset; // don't change translation (not writing this value)
        et.verbose_value(format!("- {}:{}", self.dir_name, info.name()), &value, "");
        et.w.changed += 1;
        // set deleted flag to indicate we found and deleted this tag
        let state = self.found.entry(id).or_default();
        *state |= DELETED;
        // increment flag to indicate a tag was removed
        if self.all_mandatory != 0 {
            self.all_mandatory += 1;
        }
        // write this tag now if overwriting an existing value
        let has_value = nv.value.borrow().as_ref().is_some_and(|v| !v.is_empty());
        if has_value && *state & CREATED == 0 && self.next_new_record() == Some(entry.rec) {
            self.add_now = Some(info.clone());
        }
        false
    }
}

/// Tag ID as a number.
fn tag_id(info: &TagRef) -> i64 {
    info.id().as_int().unwrap_or(-1)
}

/// Write IPTC data record. The result may be empty if there is no IPTC data, and it is
/// `None` if nothing should be changed.
///
/// @perl Image::ExifTool::IPTC::DoWriteIPTC
fn do_write_iptc(et: &mut ExifTool, dir: &DirInfo, table: Table) -> Option<PStr> {
    // avoid editing IPTC directory unless necessary:
    // - improves speed
    // - avoids changing current MD5 digest unnecessarily
    // - avoids adding mandatory tags unless some other IPTC is changed
    let is_main = table.name() == "Image::ExifTool::IPTC::Main";
    // standard IPTC tags in other locations should be edited too (eg. AFCP_IPTC)
    if !et.w.edits_any_dir(dir.name()) && !(is_main && et.w.edits_any_dir("IPTC")) {
        return None;
    }
    let (mut data, mut pos) = (dir.data(), dir.start());
    // make sure our dataLen is defined (note: allow zero length directory)
    let len = dir.dir_len.unwrap_or_else(|| dir.data_len.unwrap_or(data.len() as i64) - pos);
    // quick check for improperly byte-swapped IPTC
    if let Some(swapped) = fix_swapped(et, &data, pos, len) {
        (data, pos) = (swapped, 0);
        // NOTE: MUST NOT access data and start of dir after this!
    }
    let end = pos + len;
    let mut editor = Editor::new(et, dir.name(), table);
    // all tags to set
    let set: FxHashMap<(i64, i64), TagRef> =
        editor.new_tags.iter().flat_map(|(rec, tags)| tags.iter().map(|t| ((*rec, tag_id(t)), t.clone()))).collect();

    // run through the old IPTC data, inserting our records in
    // sequence and deleting existing records where necessary
    // (the IPTC specification states that records must occur in
    // numerical order, but tags within records need not be ordered)
    loop {
        // get next IPTC record from input directory
        let mut entry = Dataset::read(&data, pos, end);
        let has_number = pos + 1 != data.len() as i64;
        if !has_number && entry.is_some() && editor.rec > 0 {
            num::warn_undef_var("$rec", "numeric eq (==)");
        }
        match entry.as_ref().map(|e| e.rec) {
            Some(0) if editor.rec > 0 => {
                if et.warn_minor("IPTC record 0 encountered, subsequent records ignored", 2) {
                    return None;
                }
                entry = None;
            }
            Some(rec) if rec < editor.rec => {
                if et.warn_minor("IPTC doesn't conform to spec: Records out of sequence", 2) {
                    return None;
                }
            }
            _ => {}
        }
        if entry.as_ref().is_some_and(|e| !e.has_size) {
            num::warn_undef_var("$len", "bitwise and (&)");
            num::warn_undef_var("$len", "addition (+)");
        }
        if !has_number {
            entry = None; // (just the first byte of a record)
        }
        let rec = entry.as_ref().map(|e| e.rec);
        let is_new_record = rec != Some(editor.rec);
        if is_new_record || editor.add_now.is_some() {
            editor.write_new_tags(et, rec);
        }
        // all done if no more records to write
        let Some(entry) = entry else { break };
        if is_new_record {
            editor.start_record(entry.rec);
        }
        if editor.keep(et, &data, &entry, set.get(&(entry.rec, entry.tag))) {
            editor.check_mandatory(entry.rec, entry.tag);
            // write out the record
            editor.out.extend_from_slice(&data.substr(pos, entry.end - pos));
        }
        pos = entry.end;
    }
    // make sure the rest of the data is zero
    if pos < end {
        warn_outside(&data, pos, "$pad", "pattern match (m//)");
    }
    if data.substr(pos, end - pos).iter().any(|b| *b != 0)
        && et.warn_minor("Unrecognized data in IPTC padding", 2)
    {
        return None;
    }
    Some(editor.out.into())
}

/// Calculate standard IPTC digests, only if we are writing or deleting
/// Photoshop:IPTCDigest with a value of 'new' or 'old'.
///
/// This may change the data: if it can't be edited but is a value on its own, the new value is
/// saved as "PaddedData" in `dir`.
fn calculate_digests(et: &mut ExifTool, dir: &mut DirInfo, new_data: &mut Option<PStr>) {
    let digest_info = table("Photoshop::Main").info(0x0425);
    let Some(nv) = digest_info.and_then(|t| et.w.new_value.get(&addr(&t)).cloned()) else { return };
    if is_standard_iptc(&et.metadata_path()) != Some(true) {
        return;
    }
    let mut values = et.get_new_value_list(&nv);
    values.extend(nv.del_value.borrow().iter().flatten().cloned());
    let [new, old] = ["new", "old"].map(|name| values.iter().any(|v| v.data() == *name));
    let old_data = dir.data().substr(dir.start(), dir.dir_len.unwrap_or(0));
    let digest = |data: &PStr| Sv::str(Md5::digest(data).to_vec());
    if new {
        let mut data = new_data.clone().unwrap_or_else(|| old_data.clone());
        // set NewIPTCDigest data member unless IPTC is being deleted
        if !data.is_empty() {
            // hack: must pad to an even 4 bytes if writing in IFD0 as int32u (augh!!)
            if dir.parent() == "IFD0" && data.len() & 3 != 0 {
                data = [&data[..], &[0; 3][..4 - (data.len() & 3)]].concat().into();
                match new_data {
                    Some(new_data) => *new_data = data.clone(),
                    // (a part of a larger block isn't changed, although its digest doesn't match then)
                    None if dir.start() == 0 && dir.data().len() as i64 == dir.len() => {
                        dir.set("PaddedData", &data);
                    }
                    None => {}
                }
            }
            et.set("NewIPTCDigest", digest(&data));
        }
    }
    if old {
        if new && new_data.is_none() {
            let digest = et.get("NewIPTCDigest");
            et.set("OldIPTCDigest", digest);
        } else if !old_data.is_empty() {
            // (there is no old data when creating new IPTC)
            et.set("OldIPTCDigest", digest(&old_data));
        }
    }
}

/// Write IPTC data record and calculate its digests. The result may be empty if there is no
/// IPTC data, and it is `None` if nothing was changed.
///
/// @perl Image::ExifTool::IPTC::WriteIPTC
fn write_iptc(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    let mut data = do_write_iptc(et, dir, table);
    calculate_digests(et, dir, &mut data);
    // set changed if ForceWrite tag was set to "IPTC"
    if data.as_ref().is_some_and(|d| !d.is_empty()) && et.w.force_write.contains(&b"IPTC"[..]) {
        et.w.changed += 1;
    }
    data
}

/// An argument of a conversion as a string.
fn text(args: &[Sv], i: usize) -> PStr {
    args.get(i).map(Sv::to_pstr).unwrap_or_default()
}

crate::subs! { "Image::ExifTool::IPTC" =>
    Write WriteIPTC = write_iptc;
    Check CheckIPTC = check_iptc;
    Val PrintInvCodedCharset = |_, a| print_inv_coded_charset(&text(a, 0)).into();
    Val IptcDate = |_, a| iptc_date(&text(a, 0));
    Val IptcTime = |_, a| iptc_time(&text(a, 0));
    Val InverseDateOrTime = |et, a| inverse_date_or_time(et, a.get(1).unwrap_or(&Sv::Undef));
    Val ConvertPictureNumber = |_, a| convert_picture_number(&text(a, 0)).into();
    Val InvConvertPictureNumber = |_, a| inv_convert_picture_number(&text(a, 0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::catch_warnings;

    /// Without the messages of conversions that fail
    fn quiet<R>(f: impl FnOnce() -> R) -> R {
        catch_warnings(f)
    }

    #[test]
    fn character_sets() {
        let code = |v: &str| quiet(|| print_inv_coded_charset(&v.into()));
        assert_eq!(code("utf8"), "\x1b%G");
        assert_eq!(code("ESC % G"), "\x1b%G");
        assert_eq!(code("esc  - A, ESC . B"), "\x1b-A\x1b.B");
        assert_eq!(code("ESC % / I,ESC G"), "\x1b%/I,\x1bG");
        assert_eq!(code("Latin1"), "Latin1");
    }

    #[test]
    fn dates_and_times() {
        let date = |v: &str| quiet(|| iptc_date(&v.into())).defined().map(|d| d.to_text());
        assert_eq!(date("2024:03:10").as_deref(), Some("20240310"));
        assert_eq!(date("taken 2024/03.10 12:00:00").as_deref(), Some("20240310"));
        assert_eq!(date("1999:12:31\n").as_deref(), Some("19991231"));
        assert_eq!(date("12024:03:10").as_deref(), Some("20240310"));
        assert_eq!(date("2024-3-10"), None);
        let time = |v: &str| quiet(|| iptc_time(&v.into())).defined().map(|t| t.to_text());
        assert_eq!(time("1:02:03-5:30").as_deref(), Some("010203-0530"));
        assert_eq!(time("2024:03:10 12:34:56Z").as_deref(), Some("123456+0000"));
        assert_eq!(time("12:3456+0200").as_deref(), Some("123456+0200"));
        assert_eq!(time("12:34:56.78+01:00 ").as_deref(), Some("123456+0100"));
        assert_eq!(time("1234:56+0200"), None);
        assert_eq!(time("2024:01:02T03:04:05-00:30"), None);
    }

    #[test]
    fn picture_numbers() {
        let raw = b"\0\x05\0\0\0\x0720240310\0\x09";
        let text = "5 (Nikon Corporation, Japan), equip 7, 2024:03:10, no. 9";
        assert_eq!(convert_picture_number(&raw.into()), text);
        assert_eq!(convert_picture_number(&b"\x01\0\0\0\0\x07abc     \0\x09extra".into()), "256, equip 7, abc, no. 9");
        assert_eq!(convert_picture_number(&[0; 16][..].into()), "Unknown");
        assert_eq!(convert_picture_number(&"short".into()), "<format error>");
        assert_eq!(inv_convert_picture_number(&text.into()).data(), raw[..]);
        assert_eq!(inv_convert_picture_number(&"1 2 3 4 5".into()).data(), b"\0\x01\0\0\0\x023       \0\x04"[..]);
        assert!(inv_convert_picture_number(&"Unknown".into()).is_undef());
    }

    fn tag(record: &str, id: i64) -> TagRef {
        table(&format!("IPTC::{record}")).info(id).expect("tag")
    }

    #[test]
    fn checks() {
        let mut et = ExifTool::new();
        let mut check = |id: i64, val: &str, ignore: i64| {
            et.set_option("IgnoreMinorErrors", ignore);
            et.w.check_warn = None;
            let mut val = Sv::from(val);
            let err = check_iptc(&mut et, &tag("ApplicationRecord", id), &mut val);
            (err.or(et.w.check_warn.take()).unwrap_or_default().to_text().into_owned(), val.to_text())
        };
        let ok = |val: &str| (String::new(), val.to_owned());
        assert_eq!(check(0, "4", 0), ok("4"));
        assert_eq!(check(0, "0x10", 0), ok("16"));
        assert_eq!(check(0, "-1", 0).0, "Value too large for 2-byte format");
        assert_eq!(check(0, "x", 0).0, "Not an integer");
        assert_eq!(check(55, "2024", 0), ok("00002024"));
        let long = "[Minor] IPTC:DateCreated exceeds length limit (truncated)";
        assert_eq!(check(55, "202403101", 0), (long.into(), "20240310".into()));
        assert_eq!(check(55, "20240310\n", 0), (long.into(), "20240310".into()));
        assert_eq!(check(55, "202403101", 1), ok("202403101"));
        assert_eq!(check(55, "2024 ", 0).0, "Non-numeric characters in value");
        assert_eq!(check(55, "", 0).0, "[Minor] String too short (minlen is 8)");
        assert_eq!(check(55, "", 1).0, "String too short for IPTC:DateCreated (written anyway)");
        assert_eq!(check(60, "12", 0), ok("12"));
    }

    #[test]
    fn formats() {
        let mut et = ExifTool::new();
        let mut format = |rec: i64, id: i64, val: &[u8], set: Option<&str>, read: bool| {
            let record = if rec == 1 { "EnvelopeRecord" } else { "ApplicationRecord" };
            let (mut val, mut set) = (Sv::from(PStr::from(val)), set.map(PStr::from));
            format_iptc(&mut et, &tag(record, id), &mut val, &mut set, rec, read);
            (val.data(), set.unwrap_or_default())
        };
        assert_eq!(format(2, 0, b"4", None, false).0, b"\0\x04"[..]);
        assert_eq!(format(2, 0, b"\x01\x02", None, true).0, "258");
        assert_eq!(format(2, 5, b"caf\xc3\xa9", Some("Latin"), false).0, b"caf\xe9"[..]);
        assert_eq!(format(2, 5, b"caf\xe9", Some("Latin"), true).0, "caf\u{e9}");
        // (truncated in the middle of a character)
        let long = [&[b'a'; 63][..], "\u{e9}".as_bytes()].concat();
        assert_eq!(format(2, 5, &long, None, false).0, [&[b'a'; 63][..], b"."].concat()[..]);
        assert_eq!(format(2, 5, &long, Some("Latin"), false).0, [&[b'a'; 63][..], b"\xe9"].concat()[..]);
        assert_eq!(format(2, 100, b"x", None, false).0, "x  ");
        assert_eq!(format(1, 90, b"\x1b%A", Some("Latin"), false).1, "bad");
        assert_eq!(format(1, 90, b"\x1b%G", Some("Latin"), false).1, "");
        assert_eq!(format(1, 90, b"\x1b-A", None, false).1, "Latin");
    }
}
