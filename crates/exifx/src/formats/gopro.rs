// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `GoPro.pm`.

use super::quicktime::convert::printable_tag_id;
use crate::engine::binary::{be16, be32, format_size, get8u, read_value};
use crate::engine::convert::convert_unix_time;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{SubDir, TagInfo};
use crate::engine::ExifTool;
use crate::perl::regex::split_words;
use crate::perl::{num, PStr, Sv};
use crate::{pdata, rx};

// ---- conversions -----------------------------------------------------------------------

/// Convert system time to an EXIF-format date/time string with milliseconds.
///
/// @perl Image::ExifTool::GoPro::ConvertSystemTime
fn convert_system_time(et: &mut ExifTool, val: &Sv) -> Sv {
    if !et.flag("SystemTimeList") {
        return "<uncalibrated>".into();
    }
    if !et.flag("SystemTimeListSorted") {
        let mut list = et.get("SystemTimeList").as_list().map_or(vec![], |l| l.to_vec());
        list.sort_by(|a, b| a.at(0).to_num().total_cmp(&b.at(0).to_num()));
        et.set("SystemTimeList", Sv::list(list));
        et.set("SystemTimeListSorted", 1);
    }
    let list = et.get("SystemTimeList");
    let Some(times) = list.as_list().filter(|l| !l.is_empty()) else { return Sv::Undef };
    let known = |i: usize, column: usize| times.get(i).map_or(Sv::Undef, |t| t.at(column));
    let number = val.to_num();
    // perform binary search to find this system time value
    let (mut i, mut j) = (0, times.len() - 1);
    while j - i > 1 {
        let t = (i + j) / 2;
        if number < known(t, 0).to_num() { j = t } else { i = t }
    }
    let ((x0, y0), (x1, y1)) = ((known(i, 0), known(i, 1)), (known(j, 0), known(j, 1)));
    // interpolate between values
    let scaled = num::mul(&num::sub(&y1, &y0), &num::sub(val, &x0));
    let time = num::div(&scaled, &num::sub(&x1, &x0)).map_or(y0.clone(), |offset| num::add(&y0, &offset));
    // (a bit tricky to remove fractional seconds then add them back again after
    //  the date/time conversion while avoiding round-off errors which could
    //  put the seconds out by 1...)
    let text = time.to_pstr();
    let parts = rx!(r"^(\d+)(\.\d+)").captures(&text).map(|m| (Sv::from(m.pstr(1)), m.pstr(2)));
    let known_time = parts.is_some();
    let (seconds, fraction) = parts.unwrap_or_default();
    let date = convert_unix_time(&seconds, et.options.quick_time_utc.truthy(), None);
    if !known_time {
        num::warn_undef_var("$f", "concatenation (.) or string");
    }
    [&date[..], &fraction].concat().into()
}

const DIVISION: &str = "division (/)";

/// Scale values by the last 'SCAL' constants. `val` is a string of values or a list of them.
///
/// @perl Image::ExifTool::GoPro::ScaleValues
fn scale_values(val: &mut Sv, scale: &Sv) {
    // (a single constant of zero is ignored)
    if !val.truthy() || !scale.truthy() {
        return;
    }
    let numbers = |v: &Sv| split_words(&v.to_pstr()).into_iter().map(Sv::from).collect::<Vec<Sv>>();
    let mut scale = numbers(scale);
    if scale.is_empty() {
        return;
    }
    let mut scaled = |v: &Sv| -> Option<Sv> {
        let mut vals = numbers(v);
        for (i, n) in vals.iter_mut().enumerate() {
            let s = i % scale.len();
            // (there is only one warning if a constant isn't a number, but one for each value)
            scale[s] = num::numify_warn(&scale[s], DIVISION);
            num::numify_warn(n, DIVISION);
            *n = num::div(n, &scale[s])?;
        }
        Some(vals.iter().map(Sv::to_pstr).collect::<Vec<PStr>>().join(&b' ').into())
    };
    let new = match val.as_list() {
        Some(list) if list.len() == 1 => scaled(&list[0]),
        Some(list) => list.iter().map(scaled).collect::<Option<Vec<Sv>>>().map(Sv::list),
        None => scaled(val),
    };
    // (the original stops with an error if one of the constants is zero)
    let Some(new) = new else { return };
    *val = new;
}

/// Add units to values for human-readable output, given the key of the tag.
///
/// @perl Image::ExifTool::GoPro::AddUnits
fn add_units(et: &ExifTool, val: &Sv, key: &Sv) -> Sv {
    let units = et.tag_extra.get(&key.to_pstr()).map_or(Sv::Undef, |x| x.get("Units"));
    if !units.truthy() {
        return val.clone();
    }
    let units = units.as_list().map_or_else(|| vec![units.clone()], |u| u.to_vec());
    let mut vals = split_words(&val.to_pstr());
    if units.len() != vals.len() {
        return val.clone();
    }
    for (v, unit) in vals.iter_mut().zip(&units).filter(|(_, u)| u.truthy()) {
        *v = [&v[..], b" ", &unit.to_pstr()].concat().into();
    }
    vals.join(&b' ').into()
}

// ---- reading ------------------------------------------------------------------------------

/// Process a string of values (or an array of strings) to extract as separate tags.
///
/// @perl Image::ExifTool::GoPro::ProcessString
fn process_string(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let list = dir.get("DataRef");
    let list = list.as_list().map_or_else(|| vec![dir.data().into()], |l| l.to_vec());
    et.verbose_dir("GoPro structure", None, None);
    let doc = et.doc_num.clone();
    let mut sub_doc = 0;
    let mut next_doc = |et: &mut ExifTool| {
        sub_doc += 1;
        if doc.is_undef() {
            num::warn_undef_var("$docNum", "concatenation (.) or string");
        }
        et.doc_num = format!("{}-{sub_doc}", doc.to_text()).into();
    };
    for string in &list {
        let mut i = 0;
        for val in split_words(&string.to_pstr()) {
            et.handle_tag(tags, i, val);
            i += 1;
            if !tags.contains(i) {
                // increment subdoc for records stored as string of values (eg. GPS5)
                i = 0;
                next_doc(et);
            }
        }
        if i != 0 {
            // increment subdoc for records stored as array of strings (eg. GPS9)
            next_doc(et);
        }
    }
    et.doc_num = doc;
    1
}

/// Process "GP\x06\0" records in an MP4 'mdat' atom, given the file and the number of bytes.
/// Returns the size of the GoPro record, or 0 if there is an error.
///
/// @perl Image::ExifTool::GoPro::ProcessGP6
pub fn process_gp6(et: &mut ExifTool, dir: &DirInfo) -> i64 {
    let Some(raf) = &dir.raf else { return 0 };
    let mut len = dir.dir_len.unwrap_or(0);
    while len > 16 {
        let Some(header) = raf.read_exact(16) else { break };
        let size = be32(&header, 4);
        if size + 16 > len || !matches!(header[..], [b'G', b'P', _, _, 0, ..]) {
            break;
        }
        let Some(data) = raf.read_exact(size) else { break };
        if data.starts_with(b"DEVC") {
            et.next_doc();
            let mut d =
                DirInfo { data_pt: Some(data), data_pos: Some(raf.tell() - size), ..DirInfo::default() };
            process_gopro(et, &mut d, table("GoPro::GPMF"));
        }
        len -= size + 16;
    }
    et.doc_num = Sv::Undef;
    dir.dir_len.unwrap_or(0) - len
}

/// A record of GoPro metadata.
struct Record {
    id: PStr,
    /// Code of the format
    format: i64,
    len: i64,
    count: i64,
    /// Position of the values
    pos: i64,
}

impl Record {
    fn size(&self) -> i64 {
        self.len * self.count
    }

    /// ExifTool format for a code.
    fn format_name(code: i64) -> Option<PStr> {
        pdata!("GoPro.pm/goProFmt").lookup_int(code).map(|f| f.text().into())
    }

    /// Read the values. `struct_type` has the formats of the fields of a structure.
    fn read(&self, data: &PStr, struct_type: Option<&PStr>) -> Sv {
        let format = Record::format_name(self.format).unwrap_or_else(|| "undef".into());
        if let Some(fields) = struct_type.filter(|_| self.format == 0x3f) {
            // decode structure with format given by previous 'TYPE'
            let items = (0..self.count).map(|i| self.read_struct(data, self.pos + i * self.len, fields));
            let mut items: Vec<Sv> = items.filter(|s| !s.is_empty()).map(|s| s.join(&b' ').into()).collect();
            return if items.len() > 1 { Sv::list(items) } else { items.pop().unwrap_or_default() };
        }
        let is_text = format == "string";
        if (is_text || format == "undef") && self.count > 1 && self.len > 1 {
            // unpack multiple undef/string values as a list
            let items = (0..self.count).map(|i| data.substr(self.pos + i * self.len, self.len));
            let end = |s: &PStr| s.iter().rposition(|c| !matches!(c, 0 | 9..=13 | b' ')).map_or(0, |n| n + 1);
            let items = items.map(|s| if is_text { s.slice(..end(&s)) } else { s });
            return Sv::list(items.map(Sv::from).collect());
        }
        read_value(data, self.pos, &format, None, Some(self.size()))
    }

    fn read_struct(&self, data: &PStr, pos: i64, fields: &PStr) -> Vec<PStr> {
        let mut vals = Vec::new();
        let mut offset = 0;
        for code in fields.iter().map(|c| i64::from(*c)) {
            let Some(format) = Record::format_name(code) else { break };
            let len = pdata!("GoPro.pm/goProSize").lookup_int(code).map_or_else(|| format_size(&format), |n| n.to_int());
            if len == 0 || offset + len > self.len {
                break;
            }
            let val = read_value(data, pos + offset, &format, None, Some(len));
            if val.is_undef() {
                break;
            }
            vals.push(val.to_pstr());
            offset += len;
        }
        vals
    }
}

/// Process GoPro metadata (gpmd samples, GPMF box, or APP6).
///
/// @perl Image::ExifTool::GoPro::ProcessGoPro
fn process_gopro(et: &mut ExifTool, dir: &mut DirInfo, tags: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let end = pos + dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - pos);
    let verbose = et.verbose() > 0;
    if verbose {
        let name = dir.dir_name.clone().filter(PStr::truthy).unwrap_or_else(|| "GPMF".into());
        et.verbose_dir(&name[..], None, Some(end - pos));
    }
    et.set("FoundEmbedded", 1);
    // set group0 to "QuickTime" unless group1 is being changed (to Track#)
    let group0 = match (pos, dir.parent.as_ref()) {
        (1.., Some(parent)) if *parent == "APP6" => Some("APP6"),
        (0, _) if et.set_group1.is_none() => Some("QuickTime"),
        _ => None,
    };
    if let Some(name) = group0 {
        et.set_group0 = Some(name.into());
    }
    // values of the last TYPE, UNIT/SIUN and SCAL records
    let (mut fields, mut unit, mut scale) = (None, Sv::Undef, Sv::Undef);
    while pos + 8 <= end {
        let id = data.substr(pos, 4);
        let valid = |c: &u8| c.is_ascii_alphanumeric() || b"-_ ".contains(c);
        if !id.iter().all(valid) {
            if id != "\0\0\0\0" {
                et.warn("Unrecognized GoPro record");
            }
            break;
        }
        let (format, len, count) = (get8u(&data, pos + 4), get8u(&data, pos + 5), be16(&data, pos + 6));
        let r = Record { id, format, len, count, pos: pos + 8 };
        let size = r.size();
        if r.pos + size > end {
            et.warn("Truncated GoPro record");
            break;
        }
        pos = r.pos + ((size + 3) & 0xffff_fffc);
        let mut tag = et.get_tag_info(tags, &r.id);
        if size == 0 && !verbose {
            continue; // don't save empty values unless verbose
        }
        let mut val = r.read(&data, fields.as_ref());
        // save TYPE, UNIT/SIUN and SCAL values for later
        match &r.id[..] {
            b"TYPE" => fields = val.clone().defined().map(|v| v.to_pstr()),
            b"UNIT" | b"SIUN" => unit = val.clone(),
            b"SCAL" => scale = val.clone(),
            _ => {}
        }
        if tag.is_none() {
            if !verbose && et.unknown() == 0 {
                continue;
            }
            let name = printable_tag_id(&r.id, 0);
            let info = TagInfo::new(format!("GoPro_{name}"));
            info.set_description(format!("GoPro {name}"));
            info.set("Unknown", 1);
            if format == 0 {
                info.set_sub_dir(Some(SubDir::table("Image::ExifTool::GoPro::GPMF")));
            }
            tag = Some(add_tag_to_table(tags, &r.id, info, false));
        }
        // apply scaling if available to last tag in this container
        if r.id != "SCAL" && r.pos + size + 3 >= end {
            scale_values(&mut val, &scale);
        }
        let has_units = tag.as_ref().is_some_and(|t| t.flag("AddUnits"));
        let p = Parms {
            data_pos: dir.data_pos,
            base: dir.base,
            tag_info: tag,
            format: Some(Record::format_name(format).unwrap_or_else(|| "undef".into())),
            extra: verbose.then(|| {
                let code = if format != 0 { vec![format as u8] } else { b"\\0".to_vec() };
                [b", type='", &code[..], format!("' size={len} count={count}").as_bytes()].concat().into()
            }),
            ..Parms::at(&data, r.pos, size)
        };
        let key = et.handle_tag_with(tags, &r.id, val, p);
        // save units for adding in print conversion if specified
        if let Some(key) = key.filter(|_| has_units) {
            et.tag_extra.entry(key).or_default().set("Units", unit.clone());
        }
    }
    if group0.is_some() {
        et.set_group0 = None;
    }
    1
}

crate::subs! { "Image::ExifTool::GoPro" =>
    Val ConvertSystemTime = |et, a| convert_system_time(et, &a[0]);
    Val AddUnits = |et, a| match a {
        [_, val, key, ..] => add_units(et, val, key),
        _ => Sv::Undef,
    };
    Process ProcessString = process_string;
    Process ProcessGoPro = process_gopro;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perl::collect_warnings;

    #[test]
    fn system_time() {
        let mut et = ExifTool::new();
        assert_eq!(convert_system_time(&mut et, &"1.5".into()).to_text(), "<uncalibrated>");
        let known: Vec<Sv> = [["3", "1544123460.25"], ["1", "1544123456"], ["7", "1544123464.75"]]
            .iter()
            .map(|t| Sv::list(vec![t[0].into(), t[1].into()]))
            .collect();
        et.set("SystemTimeList", Sv::list(known));
        let mut convert = |val: &str| {
            let (date, warnings) = collect_warnings(|| convert_system_time(&mut et, &val.into()));
            (date.to_text().to_string(), warnings.last().map(|w| w.to_text().trim_end().to_string()))
        };
        assert_eq!(convert("2"), ("2018:12:06 19:10:58.125".into(), None));
        assert_eq!(convert("5"), ("2018:12:06 19:11:02.5".into(), None));
        // a time without a fraction isn't recognized
        let warning = "Use of uninitialized value $f in concatenation (.) or string";
        assert_eq!(convert("1"), ("0000:00:00 00:00:00".into(), Some(warning.into())));
    }

    #[test]
    fn scaling() {
        let scaled = |val: Sv, scale: &str| {
            let mut val = val;
            scale_values(&mut val, &scale.into());
            match val.as_list() {
                Some(l) => l.iter().map(Sv::to_text).collect::<Vec<_>>().join("|"),
                None => val.to_text(),
            }
        };
        assert_eq!(scaled("331264969 1171481 100".into(), "10000000 1000"), "33.1264969 1171.481 1e-05");
        assert_eq!(scaled(Sv::list(vec!["1 2 3".into(), "4".into()]), "3"), "0.333333333333333 0.666666666666667 1|1.33333333333333");
        assert_eq!(scaled(Sv::list(vec!["10".into()]), "4"), "2.5");
        assert_eq!(scaled("5".into(), ""), "5");
        // (there is a warning the first time that a constant isn't a number)
        let (_, warnings) = collect_warnings(|| assert_eq!(scaled("5 6 7 8 B".into(), "10 2z"), "0.5 3 0.7 4 0"));
        let warnings: Vec<String> = warnings.iter().map(|w| w.to_text().trim_end().to_string()).collect();
        assert_eq!(warnings, ["2z", "B"].map(|v| format!("Argument \"{v}\" isn't numeric in division (/)")));
        // large integers stay exact, and only the constants that are used must not be zero
        assert_eq!(scaled("18446744073709551611 5".into(), "1 2 0"), "18446744073709551611 2.5");
        assert_eq!(scaled("1 2".into(), "1 0"), "1 2");
    }
}
