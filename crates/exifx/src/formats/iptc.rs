// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `IPTC.pm`: reading IPTC information. (Writing is in
//! [`write::iptc`](crate::write::iptc).)
// @perl Image::ExifTool::IPTC::AUTOLOAD (not needed)

use crate::engine::binary::{be16, format_size};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, get_tag_table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::{addr, ExifTool};
use crate::formats::mwg;
use crate::perl::{num, PStr, Sv};
use crate::{pdata, rx, taginfo};
use md5::{Digest, Md5};
use rustc_hash::FxHashSet;

/// Value of a character set that can't be converted.
const BAD: &str = "bad";

/// Print conversion for CodedCharacterSet.
///
/// @perl Image::ExifTool::IPTC::PrintCodedCharset
fn print_coded_charset(val: &PStr) -> PStr {
    if let Some(name) = pdata!("Image::ExifTool::IPTC::iptcCharset").lookup(val) {
        return name.to_pstr();
    }
    // put a space before each character, and write escape as text
    let mut text = Vec::new();
    for &b in val.iter() {
        match b {
            b'\n' => text.push(b),
            0x1b => text.extend_from_slice(b", ESC"),
            _ => text.extend([b' ', b]),
        }
    }
    text.strip_prefix(b", ").or(text.strip_prefix(b" ")).unwrap_or(&text).into()
}

/// Handle CodedCharacterSet. Returns the IPTC character set if translation is required (or
/// "bad" if it is unknown).
///
/// @perl Image::ExifTool::IPTC::HandleCodedCharset
pub fn handle_coded_charset(et: &ExifTool, val: &PStr) -> Option<PStr> {
    let set = match pdata!("Image::ExifTool::IPTC::iptcCharset").lookup(val) {
        Some(name) => name.to_pstr(),
        // some unknown character set invoked
        None if val.starts_with(b"\x1b\x25") => BAD.into(), // flag unsupported coding
        None => et.options.charset_iptc.to_pstr(),
    };
    // no need to translate if Charset is the same
    Some(set).filter(|s| *s != et.options.charset.to_pstr())
}

/// Encode or decode (`read`) coded string. The character set is reset if it is "bad".
///
/// @perl Image::ExifTool::IPTC::TranslateCodedString
pub fn translate_coded_string(et: &mut ExifTool, val: &mut PStr, set: &mut Option<PStr>, read: bool) {
    let name = set.clone().unwrap_or_default().to_text().to_string();
    if name == BAD {
        et.warn("Some IPTC characters not converted (unsupported CodedCharacterSet)");
        *set = None;
    } else if !read {
        *val = et.decode_to(val, None, None, Some(&name), None);
    } else if !val.iter().any(|b| matches!(b, 0x14 | 0x15 | 0x1b)) {
        *val = et.decode(val, &name);
    } else {
        // don't yet support reading ISO 2022 shifted character sets
        et.warn("Some IPTC characters not converted (ISO 2022 shifting not supported)");
    }
}

/// Is this IPTC in a standard location, given the current metadata path? Returns true if
/// the path is standard, false if the file type doesn't have standard IPTC, or `None` if IPTC
/// is non-standard.
///
/// @perl Image::ExifTool::IPTC::IsStandardIPTC
pub fn is_standard_iptc(path: &PStr) -> Option<bool> {
    let standard = pdata!("IPTC.pm/isStandardIPTC");
    if standard.lookup(path).is_some_and(|n| n.to_int() != 0) {
        return Some(true);
    }
    let word = path.iter().position(|b| !b.is_ascii_alphanumeric() && *b != b'_').unwrap_or(path.len());
    if word != 0 && standard.contains(&path[..word]) {
        return None; // non-standard
    }
    Some(false)
}

/// Is this IPTC where it should be? If so, calculate its digest. Otherwise give its tags a
/// lower priority and another group name. Returns false if it should be ignored.
fn check_location(et: &mut ExifTool, data: &[u8]) -> bool {
    let path = et.metadata_path();
    let standard = is_standard_iptc(&path);
    if standard.is_some() && !et.dir_count.contains_key(&b"STD_IPTC"[..]) {
        // set flag to ensure we only have one family 1 "IPTC" group
        et.dir_count.insert("STD_IPTC".into(), 1);
        // calculate MD5 (truly standard IPTC only)
        if standard == Some(true) {
            et.found_tag("CurrentIPTCDigest", Md5::digest(data).to_vec());
        }
        return true;
    }
    let strict = mwg::is_strict();
    if (strict || et.options.validate.truthy()) && matches!(&et.file_type[..], b"JPEG" | b"TIFF" | b"PSD") {
        if strict {
            // ignore non-standard IPTC while in strict MWG compatibility mode
            et.warn(format!("Ignored non-standard IPTC at {path}"));
            return false;
        }
        et.warn_minor(format!("Non-standard IPTC at {path}"), 1);
    }
    // extract non-standard IPTC
    let count = et.dir_count.entry("IPTC".into()).or_default(); // count non-standard IPTC
    *count += 1;
    et.set_group1 = Some(format!("+{}", *count + 1).into()); // add number to family 1 group name
    et.low_priority_dir.insert("IPTC".into()); // lower priority of non-standard IPTC
    true
}

/// The data in the right order if each group of 4 bytes is reversed, with a warning. `None`
/// if it is not.
pub(crate) fn fix_swapped(et: &mut ExifTool, data: &PStr, start: i64, len: i64) -> Option<PStr> {
    if len < 4 {
        return None;
    }
    warn_outside(data, start, "", "string ne");
    if data.substr(start, 1) == "\x1c" {
        return None;
    }
    warn_outside(data, start + 3, "", "string eq");
    if data.substr(start + 3, 1) != "\x1c" {
        return None;
    }
    et.warn("IPTC data was improperly byte-swapped");
    let padded = [&data.substr(start, len)[..], &[0; 3]].concat();
    Some(padded.as_chunks::<4>().0.iter().flat_map(|c| [c[3], c[2], c[1], c[0]]).collect::<Vec<u8>>().into())
}

/// The messages of Perl for a part of the data that starts after its end, and for the first use of its
/// value. (Damaged PSD files can have less data than they should when they are written.)
pub(crate) fn warn_outside(data: &PStr, pos: i64, name: &str, operation: &str) {
    if pos > data.len() as i64 {
        crate::perl::warn("substr outside of string");
        num::warn_undef_var(name, operation);
    }
}

/// A record: the numbers of its datasets are the tag IDs of a table.
struct Record {
    number: u8,
    name: PStr,
    table: Table,
}

/// Get IPTC info.
///
/// @perl Image::ExifTool::IPTC::ProcessIPTC
pub fn process_iptc(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let (mut data, mut pos, dir_len) = (dir.data(), dir.start(), dir.dir_len.unwrap_or(0));
    let mut end = pos + dir_len;
    let validate = et.options.validate.truthy();
    let mut success = 0;
    let mut record: Option<Record> = None;
    let mut seen = FxHashSet::default();

    et.verbose_dir("IPTC", Some(0), dir.dir_len);
    if table.name() == "Image::ExifTool::IPTC::Main" && !check_location(et, &data.substr(pos, dir_len)) {
        return 1;
    }
    // begin by assuming default IPTC encoding
    let mut set = Some(et.options.charset_iptc.to_pstr()).filter(|s| *s != et.options.charset.to_pstr());

    // quick check for improperly byte-swapped IPTC
    if let Some(swapped) = fix_swapped(et, &data, pos, dir_len) {
        (data, pos, end) = (swapped, 0, dir_len);
        // NOTE: MUST NOT access data and start of dir after this!
    }
    // extract IPTC as a block if specified
    if et.is_requested("iptc") || (et.flag("TAGS_FROM_FILE") && !et.excl_tag_lookup.contains(&b"iptc"[..])) {
        et.found_tag("IPTC", data.substr(pos, end - pos));
    }
    while pos + 5 <= end {
        let head = data.substr(pos, 5);
        let &[id, rec, tag, ..] = &head[..] else { break };
        if id != 0x1c {
            // scan the rest of the data an give warning unless all zeros
            // (iMatch pads the IPTC block with nulls for some reason)
            if id != 0 || data.substr(pos, end - pos).iter().any(|b| *b != 0) {
                et.warn(format!("Bad IPTC data tag (marker 0x{id:x})"));
            }
            break;
        }
        pos += 5; // step to after field header
        let mut len = be16(&head, 3) as u64;
        // handle extended IPTC entry if necessary
        if len & 0x8000 != 0 {
            let n = (len & 0x7fff) as i64; // get num bytes in length field
            if pos + n > end || n > 8 {
                et.vprint(0, format!("Invalid extended IPTC entry (dataset {rec}:{tag}, len {len})\n"));
                success = 0;
                break;
            }
            // determine length (a big-endian, variable sized int)
            len = big_endian(&data.substr(pos, n));
            pos += n;
        }
        if len > (end - pos) as u64 {
            et.vprint(0, format!("Invalid IPTC entry (dataset {rec}:{tag}, len {len})\n"));
            success = 0;
            break;
        }
        let len = len as i64;
        if record.as_ref().is_none_or(|r| r.number != rec) {
            if validate && record.as_ref().is_some_and(|r| rec < r.number) {
                et.warn_minor("IPTC doesn't conform to spec: Records out of sequence", 1);
            }
            let Some(info) = table.info(i64::from(rec)) else {
                et.warn(format!("Unrecognized IPTC record {rec} (ignored)"));
                pos += len;
                continue; // ignore this entry
            };
            let Some(tags) = info.sub_dir().and_then(|s| get_tag_table(s.tag_table.as_ref()?)) else {
                et.warn(format!("No table for IPTC record {rec}!"));
                break; // this shouldn't happen
            };
            let name = info.name();
            et.vprint(0, format!("{}-- {name} record --\n", et.indent));
            record = Some(Record { number: rec, name, table: tags });
        }
        let Some(record) = &record else { break };
        let id = i64::from(tag);
        // add tagInfo for all unknown tags:
        if !record.table.contains(id) {
            // - no Format so format is auto-detected
            // - no Name so name is generated automatically with decimal tag number
            add_tag_to_table(record.table, id, taginfo! { "Unknown" => 1 }, false);
        }
        let mut info = et.get_tag_info(record.table, id);
        if validate {
            match &info {
                Some(t) if !t.is_list() && t.unknown() == 0 && !seen.insert(addr(t)) => {
                    et.warn(format!("Multiple IPTC {} tags", t.name()));
                }
                Some(_) => {}
                // (when validating, unknown tags get an empty definition of their own)
                None => info = Some(TagInfo::default().into_ref()),
            }
        }
        let mut val = Sv::Str(data.substr(pos, len));
        let format = value_format(et, info.as_ref(), &val.data());
        if let Some(format) = &format {
            convert_value(et, &mut val, format, info.as_ref(), (rec, tag), &mut set);
        }
        if et.options.verbose.truthy() {
            let parms = Parms {
                table: Some(table),
                value: Some(val.clone()),
                data_pos: dir.data_pos,
                extra: Some(format!(", {} record", record.name).into()),
                format,
                ..Parms::at(&data, pos, len)
            };
            et.verbose_info(Some(&id.into()), info.as_ref(), &parms);
        }
        if let Some(info) = info {
            et.found_tag(&info, val);
        }
        success = 1;
        pos += len; // increment to next field
    }
    et.set_group1 = None;
    et.low_priority_dir.remove(&b"IPTC"[..]);
    success
}

/// Integer of up to 8 bytes.
pub(crate) fn big_endian(data: &[u8]) -> u64 {
    data.iter().fold(0, |n, b| n << 8 | u64::from(*b))
}

/// Format of a value. Its length is checked if the Validate option is set.
fn value_format(et: &mut ExifTool, info: Option<&TagRef>, val: &[u8]) -> Option<PStr> {
    // (could use FORMAT of the table if no Format below, but don't do this to
    //  be backward compatible with improperly written PhotoMechanic tags)
    let len = val.len() as i64;
    let Some((info, format)) = info.and_then(|t| Some((t, t.format().filter(|f| !f.is_empty())?))) else {
        // guess at "int" format if not specified
        return (len <= 4 && len != 3 && val.iter().any(|b| *b <= 8)).then(|| "int".into());
    };
    if et.options.validate.truthy() {
        let (kind, min, max) = match rx!(r"(.*)\[(\d+)(,(\d+))?\]").captures(&format) {
            Some(c) => (c.pstr(1), c.int(2), if c.int(4) != 0 { c.int(4) } else { c.int(2) }),
            None => (format.clone(), 1, 1),
        };
        let size = format_size(&kind).max(1);
        let (min, max) = (min * size, max * size);
        if len < min || len > max {
            let should = if min == max {
                min.to_string()
            } else if len < min {
                format!("{min} min")
            } else {
                format!("{max} max")
            };
            let what = if len < size * min { "short" } else { "long" };
            et.warn_minor(format!("IPTC {} too {what} ({len} bytes; should be {should})", info.name()), 1);
        }
    }
    Some(format)
}

/// Convert a value of a dataset, given its format. The character set changes if this is the
/// tag for it.
fn convert_value(
    et: &mut ExifTool,
    val: &mut Sv,
    format: &PStr,
    info: Option<&TagRef>,
    (rec, tag): (u8, u8),
    set: &mut Option<PStr>,
) {
    let is = |name: &[u8]| format.starts_with(name);
    let data = val.data();
    if is(b"int") {
        if data.len() <= 8 {
            // limit integer conversion to 8 bytes long
            *val = big_endian(&data).into();
        }
    } else if is(b"string") || is(b"digits") {
        // some braindead softwares add null terminators
        let mut text = data.trim_nulls();
        if text.len() != data.len() && et.options.validate.truthy() {
            let name = info.map(|t| t.name()).unwrap_or_default();
            et.warn_minor(format!("IPTC {name} improperly terminated"), 1);
        }
        if is(b"digits") {
        } else if rec == 1 {
            // handle CodedCharacterSet tag
            if tag == 90 {
                *set = handle_coded_charset(et, &text);
            }
        } else if set.is_some() && rec < 7 && !text.is_ascii() {
            // translate characters if necessary and special characters exist
            translate_coded_string(et, &mut text, set, true);
        }
        *val = text.into();
    } else if !is(b"undef") {
        // (this would be a programming error)
        crate::perl::warn(format!("Invalid IPTC format: {format}\n"));
    }
}

crate::subs! { "Image::ExifTool::IPTC" =>
    Process ProcessIPTC = process_iptc;
    Val IsStandardIPTC = |_, a| {
        let path = a.first().map(Sv::to_pstr).unwrap_or_default();
        is_standard_iptc(&path).map_or(Sv::Undef, |standard| Sv::Int(standard.into()))
    };
    Val PrintCodedCharset = |_, a| print_coded_charset(&a.first().map(Sv::to_pstr).unwrap_or_default()).into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_sets() {
        let print = |v: &str| print_coded_charset(&v.into()).to_text().to_string();
        assert_eq!(print("\x1b%G"), "UTF8");
        assert_eq!(print("\x1b,A\x1b-A"), "ESC , A, ESC - A");
        assert_eq!(print("abc"), "a b c");
        let et = ExifTool::new();
        assert_eq!(handle_coded_charset(&et, &"\x1b%G".into()), None);
        assert_eq!(handle_coded_charset(&et, &"\x1b%/G".into()).unwrap(), "bad");
        assert_eq!(handle_coded_charset(&et, &"\x1b-A".into()).unwrap(), "Latin");
    }

    #[test]
    fn locations() {
        assert_eq!(is_standard_iptc(&"JPEG-APP13-Photoshop-IPTC".into()), Some(true));
        assert_eq!(is_standard_iptc(&"JPEG-APP1-IFD0-IPTC".into()), None);
        assert_eq!(is_standard_iptc(&"PDF-IPTC".into()), Some(false));
        assert_eq!(is_standard_iptc(&"JPEG".into()), None);
    }
}
