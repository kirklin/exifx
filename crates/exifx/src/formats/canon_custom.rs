// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `CanonCustom.pm`: custom functions of Canon cameras, which are in the maker notes
//! and in CRW files.

use crate::rx;
use crate::engine::ExifTool;
use crate::engine::binary::{get16u, get32u, read_value, set16};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::Table;
use crate::engine::tag::{TagId, TagRef};
use crate::value::{num, Str, Value};
use crate::write::values::{check_value, write_value};
use crate::write::writer::TagsById;

// ---- conversions --------------------------------------------------------------------

/// Print conversion for the personal functions of the 1D.
pub fn convert_pfn(val: &Value) -> Value {
    if !val.truthy() {
        "Off".into()
    } else if num::numify_warn(val, "numeric eq (==)").to_num() == 1.0 {
        "On".into()
    } else {
        [b"On (", &val.to_str()[..], b")"].concat().into()
    }
}

/// The number for a fraction such as "1/8000" (undefined if it isn't one).
pub fn eval_fraction(text: &Value) -> Value {
    let number = |digits: &[u8]| -> Option<Value> {
        let is_octal = digits.len() > 1 && digits[0] == b'0' && !digits.contains(&b'.');
        let is_valid = digits.iter().any(u8::is_ascii_digit) && digits.iter().filter(|c| **c == b'.').count() < 2;
        match is_valid {
            true if is_octal => i64::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok().map(Value::from),
            true => Some(num::parse_num(digits)),
            false => None,
        }
    };
    let text = text.to_str();
    let mut numbers = text.split(|c| *c == b'/').map(number);
    let first = numbers.next().flatten();
    let divide = |a: Value, b: Option<Value>| b.filter(|b| b.to_num() != 0.0).map(|b| a / b);
    first.and_then(|first| numbers.try_fold(first, divide)).unwrap_or_default()
}

/// Inverse print conversion for the personal functions.
pub fn convert_pfn_inv(val: &Value) -> Value {
    if val.is_undef() {
        (0..3).for_each(|_| num::warn_undef_var("$val", "pattern match (m//)"));
        return Value::Undef;
    }
    let val = val.to_str();
    if let Some(m) = rx!(r"(\d+)").captures(&val) {
        return Value::Str(m.str(1));
    }
    let contains = |word: &[u8]| val.windows(word.len()).any(|w| w.eq_ignore_ascii_case(word));
    if contains(b"on") {
        1.into()
    } else if contains(b"off") {
        0.into()
    } else {
        Value::Undef
    }
}

// ---- custom functions 2 -------------------------------------------------------------

/// Process the custom functions of newer cameras (since the 1D Mark III). Returns 1 on
/// success.
pub fn process_canon_custom2(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let mut data = dir.data();
    custom2(et, &mut data, dir.start(), dir.len(), t, false).into()
}

/// Write the custom functions of newer cameras. Returns the new data.
pub fn write_canon_custom2(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<Str> {
    // edit a copy of the custom function 2 data
    let mut data = dir.data().substr(dir.start(), dir.len());
    custom2(et, &mut data, 0, dir.len(), t, true).then_some(data)
}

/// Read or edit the custom functions of newer cameras. Returns false if they are damaged.
fn custom2(et: &mut ExifTool, data: &mut Str, offset: i64, size: i64, t: Table, write: bool) -> bool {
    if size < 2 {
        return false;
    }
    // first entry in array must be the size
    let len = get16u(data, offset);
    if len != size || len < 8 {
        et.warn("Invalid CanonCustom2 data");
        return false;
    }
    // get group count
    let count = get32u(data, offset + 4);
    let mut new_tags = None;
    if write {
        new_tags = Some(et.get_new_tag_info_hash(&[t]));
        et.vprint(0, "  Rewriting CanonCustom2\n");
    } else {
        et.verbose_dir("CanonCustom2", Some(count), Some(len));
    }
    let mut pos = offset + 8;
    let end = offset + size;
    // loop through group records
    while pos + 12 <= end {
        let group = get32u(data, pos);
        let len = get32u(data, pos + 4);
        let count = get32u(data, pos + 8);
        if len < 8 {
            break; // must be at least 8 bytes for the group number and the length
        }
        pos += 12;
        let group_end = pos + len - 8;
        if group_end > end {
            et.warn(format!("Corrupted CanonCustom2 group {group}"));
            return false;
        }
        if !write {
            et.verbose_dir(format!("CanonCustom2 group {group}"), Some(count), Some(len));
        }
        let found = custom2_group(et, data, pos, group_end, t, new_tags.as_ref());
        if found != count {
            let missing = count - found;
            et.warn_minor(format!("Missing {missing} entries in CanonCustom2 group {group} directory"), 1);
        }
        pos = group_end;
    }
    if pos != end {
        // Note: a firmware bug in the EOS M5 and M6 stores an incorrect size for the 2nd
        // CanonCustom2 record, so this message is expected for these models...
        et.warn("Possibly corrupted CanonCustom2 data");
        return false;
    }
    true
}

/// Read or edit a group of functions. Returns the number of entries.
fn custom2_group(
    et: &mut ExifTool,
    data: &mut Str,
    mut pos: i64,
    end: i64,
    t: Table,
    new_tags: Option<&TagsById>,
) -> i64 {
    let mut index = 0;
    while pos + 8 < end {
        let tag = get32u(data, pos);
        let mut count = get32u(data, pos + 4);
        let next = pos + 8 + count * 4;
        if next > end {
            break;
        }
        // patch for EOS-1DXmkIII firmware 1.0.0 bug:
        if tag == 0x70c && count == 0x66 && next + 8 < end && get32u(data, next + 4) == 0x70f {
            et.warn_minor("Fixed incorrect CanonCustom tag 0x70c size", 1);
            count += 1; // (count should be one greater)
        }
        pos += 8;
        let val = read_value(data, pos, "int32s", Some(count), Some(count * 4));
        match new_tags {
            Some(new_tags) => edit_custom2(et, data, pos, t, tag, count, &val, new_tags),
            None => {
                let parms = Parms {
                    index: Some(index),
                    format: Some("int32u".into()),
                    count: Some(count),
                    size: Some(count * 4),
                    ..Parms::default()
                };
                extract_custom2(et, t, tag, val, parms);
            }
        }
        index += 1;
        pos += 4 * count;
    }
    index
}

/// Save extracted tag
fn extract_custom2(et: &mut ExifTool, t: Table, tag: i64, val: Value, parms: Parms) {
    let id = TagId::Int(tag);
    let is_known = t.contains(&id);
    et.handle_tag_with(t, tag, val, parms);
    // generate properly formatted description if we just added the tag
    if let Some(info) = t.info(tag).filter(|_| !is_known) {
        let name = info.name().to_text().replace('_', " ");
        info.set("Description", name.replacen("CanonCustom Functions", "Canon Custom Functions ", 1));
    }
}

/// Write new value
#[allow(clippy::too_many_arguments)]
fn edit_custom2(
    et: &mut ExifTool,
    data: &mut Str,
    pos: i64,
    t: Table,
    tag: i64,
    count: i64,
    val: &Value,
    new_tags: &TagsById,
) {
    let id = TagId::Int(tag);
    if !new_tags.contains_key(&id) {
        return;
    }
    let Some(info) = et.find_tag_info(t, &id, Some(val), None, Some(count)).found() else { return };
    let Some(new) = new_value(et, &info, val) else { return };
    if let Some(bytes) = write_value(&new, "int32s", Some(count)) {
        *data = data.splice(pos, bytes.len() as i64, &bytes);
    }
    report_change(et, "CanonCustom", &info, val, &new);
}

/// The value that replaces the existing one. (Tags can't be deleted from a custom table.)
fn new_value(et: &mut ExifTool, info: &TagRef, old: &Value) -> Option<Value> {
    let nv = et.get_new_value_hash(info, None)?;
    (et.is_overwriting(&nv, Some(old)) != 0).then(|| et.get_new_value(&nv)).flatten()
}

fn report_change(et: &mut ExifTool, group: &str, info: &TagRef, old: &Value, new: &Value) {
    et.verbose_value(format!("- {group}:{}", info.name()), old, "");
    et.verbose_value(format!("+ {group}:{}", info.name()), new, "");
    et.w.changed += 1;
}

// ---- custom functions ---------------------------------------------------------------

/// The number at a position. It is undefined if the data end before it, which gives a warning for
/// each of these uses.
fn entry(data: &Str, pos: i64, name: &str, uses: &[&str]) -> i64 {
    if pos + 2 > data.len() as i64 {
        uses.iter().for_each(|op| num::warn_undef_var(name, op));
    }
    get16u(data, pos)
}

/// Is the size in the first entry right?
fn is_valid(et: &mut ExifTool, data: &Str, offset: i64, size: i64) -> bool {
    let len = entry(data, offset, "$len", &["numeric eq (==)"]);
    let valid = len == size
        || (rx!(r"\bD60\b").is_match(&et.str("Model")) && entry(data, offset, "$len", &["addition (+)"]) + 2 == size);
    if !valid {
        et.warn("Invalid CanonCustom data");
    }
    valid
}

/// Process Canon custom directory. Returns 1 on success.
pub fn process_canon_custom(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> i64 {
    let data = dir.data();
    let (offset, size) = (dir.start(), dir.len());
    if !is_valid(et, &data, offset, size) {
        return 0;
    }
    et.verbose_dir_num("CanonCustom", size as f64 / 2.0 - 1.0, &Value::Undef);
    // (this is the position within custom directory)
    for pos in (2..size).step_by(2) {
        let val = entry(&data, offset + pos, "$val", &["right bitshift (>>)", "bitwise and (&)"]);
        let parms = Parms {
            index: Some(pos / 2 - 1),
            format: Some("int8u".into()),
            count: Some(1),
            size: Some(1),
            ..Parms::default()
        };
        et.handle_tag_with(t, val >> 8, val & 0xff, parms);
    }
    1
}

/// Check new value for Canon custom data block.
pub fn check_canon_custom(_: &mut ExifTool, _: &TagRef, val: &mut Value) -> Option<Str> {
    check_value(val, "int8u", None)
}

/// Write Canon custom data. Returns the new data.
pub fn write_canon_custom(et: &mut ExifTool, dir: &mut DirInfo, t: Table) -> Option<Str> {
    let data = dir.data();
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    let mut data = data.substr(start, len);
    if !data.truthy() || !is_valid(et, &data, 0, len) {
        return None;
    }
    let name = dir.name();
    let group = name.to_text();
    let new_tags = et.get_new_tag_info_hash(&[t]);
    for pos in (2..len).step_by(2) {
        let val = entry(&data, pos, "$val", &["right bitshift (>>)"]);
        let tag = val >> 8;
        let Some(info) = new_tags.get(&TagId::Int(tag)) else { continue };
        entry(&data, pos, "$val", &["bitwise and (&)"]);
        let old = Value::Int(val & 0xff);
        let Some(new) = new_value(et, info, &old) else { continue };
        data = data.splice(pos, 2, set16((new.to_int() & 0xff) + (tag << 8)));
        report_change(et, &group, info, &old, &new);
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::{put16, set32, set_order, Order};
    use crate::engine::out::OutFile;
    use crate::engine::table::table;
    use crate::warnings::collect_warnings;

    /// An object that writes the verbose output to memory
    fn verbose() -> (ExifTool, OutFile) {
        let out = OutFile::mem();
        let mut et = ExifTool::new();
        et.set_option("Verbose", 1);
        et.options.text_out = out.clone();
        et.indent = "  ".into();
        (et, out)
    }

    /// The data may end within a number, also if their size is right.
    #[test]
    fn short_custom_functions() {
        let order = set_order(Order::Little);
        let read = |data: &[u8]| {
            let t = table("CanonCustom::Functions10D");
            let mut dir = DirInfo::from_data(data);
            let (result, warnings) = collect_warnings(|| process_canon_custom(&mut ExifTool::new(), &mut dir, t));
            let text = warnings.iter().map(|w| w.to_text().replace("Use of uninitialized value ", ""));
            (result, text.collect::<String>())
        };
        assert_eq!(read(b""), (1, "$len in numeric eq (==)\n".into()));
        assert_eq!(read(b"\x01"), (0, "$len in numeric eq (==)\n".into()));
        assert_eq!(read(b"\x04\0\x01\x02"), (1, String::new()));
        let expected = "$val in right bitshift (>>)\n$val in bitwise and (&)\n";
        assert_eq!(read(b"\x05\0\x01\x02\x03"), (1, expected.into()));
        set_order(order);
    }

    /// The expected output in these tests is from ExifTool.
    #[test]
    fn custom_functions2() {
        let order = set_order(Order::Little);
        let longs = |v: &[i64]| v.iter().flat_map(|n| set32(*n)).collect::<Vec<_>>();
        let mut data = longs(&[0, 2]);
        data.extend(longs(&[1, 32, 2, 0x102, 1, 1, 0x104, 1, 2]));
        data.extend(longs(&[4, 24, 2, 0x7ff, 2, 5, -1]));
        put16(data.len() as i64, &mut data, 0);
        let (mut et, out) = verbose();
        let t = table("CanonCustom::Functions2");
        assert_eq!(process_canon_custom2(&mut et, &mut DirInfo::from_data(data.clone()), t), 1);
        let expected = "\
+ [CanonCustom2 directory with 2 entries, 72 bytes]
+ [CanonCustom2 group 1 directory with 2 entries, 32 bytes]
  0)  ISOSpeedIncrements = 1
  1)  AEBAutoCancel = 2
+ [CanonCustom2 group 4 directory with 2 entries, 24 bytes]
  0)  CanonCustom_Functions2_0x07ff = 5 -1
  Warning = [minor] Missing 1 entries in CanonCustom2 group 4 directory
";
        assert_eq!(out.take().to_text(), expected);
        let info = t.info(0x7ff).unwrap();
        assert_eq!(info.get("Description").to_text(), "Canon Custom Functions 2 0x07ff");
        // damaged data
        data.push(0);
        assert_eq!(process_canon_custom2(&mut et, &mut DirInfo::from_data(data), t), 0);
        assert_eq!(out.take().to_text(), "  Warning = Invalid CanonCustom2 data\n");
        set_order(order);
    }

    #[test]
    fn custom_functions() {
        let order = set_order(Order::Little);
        let (mut et, out) = verbose();
        let data = b"\x07\0\x01\x01\x03\x02\x05";
        let t = table("CanonCustom::FunctionsD30");
        assert_eq!(process_canon_custom(&mut et, &mut DirInfo::from_data(&data[..]), t), 1);
        let expected = "\
+ [CanonCustom directory with 2.5 entries]
  0)  LongExposureNoiseReduction = 1
  1)  Shutter-AELock = 3
  2)  CanonCustom_FunctionsD30_0x0000 = 0
";
        assert_eq!(out.take().to_text(), expected);
        set_order(order);
    }

    #[test]
    fn personal_functions() {
        let print = |v: i64| convert_pfn(&v.into()).to_text();
        assert_eq!([0, 1, 2].map(print), ["Off", "On", "On (2)"]);
        assert_eq!(convert_pfn(&Value::from(b"\xe9".to_vec())).data(), b"On (\xe9)"[..]);
        assert_eq!(["on", "OFF", "x"].map(|v| convert_pfn_inv(&v.into()).to_text()), ["1", "0", ""]);
    }
}
