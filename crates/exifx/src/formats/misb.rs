// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MISB.pm`: metadata of the Motion Industry Standards Board in M2TS videos.

use crate::engine::binary::{get16u, get8u, read_value, Pos};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::{SubDir, TagInfo};
use crate::engine::ExifTool;
use crate::perl::pstr::substr;
use crate::perl::{num, warn, PStr, Sv};

crate::subs! { "Image::ExifTool::MISB" =>
    Process ProcessKLV = process_klv;
    Val GetFloat16 = |_, a| {
        get_float16(&a.first().map(Sv::data).unwrap_or_default(), a.get(1).map_or(0, Sv::to_int)).into()
    };
}

/// Read a 16-bit IEEE floating-point value.
///
/// @perl Image::ExifTool::MISB::GetFloat16
fn get_float16(data: &[u8], pos: i64) -> f64 {
    let bits = get16u(data, pos) as u32;
    let sign = (bits & 0x8000) << 16;
    let exp = (bits & 0x7c00) >> 10;
    let mut mant = bits & 0x03ff;
    let float = match exp {
        0 if mant == 0 => sign, // signed zero
        0 => {
            // normalize subnormal number
            let mut exp = 127 - 14;
            while mant & 0x0400 == 0 {
                mant <<= 1;
                exp -= 1;
            }
            sign | exp << 23 | (mant & 0x03ff) << 13
        }
        // Inf or NaN (bias 255 in float)
        0x1f => sign | 0x7f800000 | mant << 13,
        // normalized: adjust bias from 15 to 127 (+112)
        _ => sign | (exp + 112) << 23 | mant << 13,
    };
    f32::from_bits(float).into()
}

const BITWISE_AND: &str = "bitwise and (&)";

/// Read a BER-OID value, and step to the position after it. `None` if it is invalid or at the end of the
/// data.
///
/// @perl Image::ExifTool::MISB::ReadBEROID
fn read_ber_oid(data: &[u8], pos: &mut i64, end: i64) -> Option<i64> {
    let mut p = *pos + 1;
    let Some(first) = data.get(pos.at()) else {
        num::warn_undef_var("$val", BITWISE_AND);
        return None;
    };
    let mut val = i64::from(*first);
    // handle multi-byte values
    if val & 0x80 != 0 {
        val &= 0x7f;
        loop {
            if val & 0xfe000000 != 0 || p >= end {
                return None;
            }
            let more = get8u(data, p);
            p += 1;
            val = val << 7 | more & 0x7f;
            if more & 0x80 == 0 {
                break;
            }
        }
    }
    *pos = p;
    Some(val)
}

/// Read the length of a KLV value in the short or long form of the Basic Encoding Rules,
/// and step to the position after it. `None` if it extends past `end` or if the data ends there.
/// (The length may be larger than any integer in damaged files.)
fn read_ber_length(data: &[u8], pos: &mut i64, end: i64) -> Option<Sv> {
    let Some(first) = data.get(pos.at()) else {
        num::warn_undef_var("$len", BITWISE_AND);
        num::warn_undef_var("$len", "addition (+)");
        return None;
    };
    let first = i64::from(*first);
    *pos += 1;
    if first & 0x80 == 0 {
        return Some(first.into());
    }
    let n = first & 0x7f;
    if *pos + n > end {
        return None;
    }
    let mut len = Sv::Int(0);
    for _ in 0..n {
        len = num::add(&num::mul(&len, &256.into()), &get8u(data, *pos).into());
        *pos += 1;
    }
    Some(len)
}

/// Read an MISB IMAPB value, which maps integers to the range from `min` to `max`.
/// Returns '<err>' on error.
///
/// @perl Image::ExifTool::MISB::ReadIMAPB
fn read_imapb(data: &[u8], pos: i64, len: i64, min: f64, max: f64) -> Sv {
    if !(1..=8).contains(&len) {
        return "<err>".into();
    }
    // read high byte and check for ST1201 special values (>= 0xc8)
    match get8u(data, pos) {
        0xc8 => return "+inf".into(),
        0xe8 => return "-inf".into(),
        0xd0..=0xd7 => return "NaN".into(), // Quiet/Signaling NaN
        0xf0..=0xf7 => return "undef".into(),
        0xc9.. => return "<reserved>".into(),
        _ => {}
    }
    let raw = (pos..pos + len).fold(0u64, |v, p| v << 8 | get8u(data, p) as u64);
    // compute scaling factor: $scl = ceil(log2($max - $min))
    let dif = max - min;
    let mut scale = (dif.ln() / 2f64.ln()) as i32;
    if 2f64.powi(scale) < dif {
        scale += 1; // account for possible round-off errors
    }
    let range = 2f64.powi(scale - 8 * len as i32 + 1);
    // map to floating-point value (and round off values near zero)
    let val = min + range * raw as f64;
    if min < 0.0 && max > 0.0 && val.abs() < 0.5 * range {
        return 0.into();
    }
    val.into()
}

/// Format of a number by the size of its data.
fn number_format(tag: Option<&TagInfo>, len: i64) -> Option<&'static str> {
    if tag.is_some_and(|t| t.signed().unwrap_or(0) != 0) {
        return Some(match len {
            1 => "int8s",
            2 => "int16s",
            4 => "int32s",
            8 => "int64s",
            _ => return None,
        });
    }
    Some(match len {
        1 => "int8u",
        2 => "int16u",
        4 => "int32u",
        8 => "int64u",
        _ => return None,
    })
}

/// Range of standard MISB integers that corresponds to the range of values given by Min
/// and Max.
fn integer_range(format: &[u8]) -> Option<(f64, f64)> {
    Some(match format {
        b"int8u" => (0.0, 255.0),
        b"int16u" => (0.0, 65535.0),
        b"int32u" => (0.0, 4294967295.0),
        b"int8s" => (-127.0, 127.0),
        b"int16s" => (-32767.0, 32767.0),
        b"int32s" => (-2147483647.0, 2147483647.0),
        _ => return None,
    })
}

/// Best guess at decoding a value. Returns the value and its format, or `None` if it can't
/// be read.
fn read_klv_value(data: &PStr, pos: i64, len: i64, tag: Option<&TagInfo>) -> Option<(Sv, Option<PStr>)> {
    let limits = || tag.map_or((0.0, 0.0), |t| (t.get("Min").to_num(), t.get("Max").to_num()));
    let given = tag.and_then(|t| t.format()).filter(|f| !f.is_empty());
    let format: Option<PStr> = match given {
        None => number_format(tag, len).map(Into::into),
        Some(f) if f == "float" => match len {
            2 => Some("float16".into()),
            4 => Some("float".into()),
            8 => Some("double".into()),
            _ => None,
        },
        given => given,
    };
    let Some(format) = format else {
        // treat as string or binary data
        let val = data.substr(pos, len);
        let is_text = val.iter().all(|b| matches!(b, b'\t' | b'\n' | b'\r' | 0x20..=0x7e));
        return Some((if is_text { val.into() } else { Sv::bin(val) }, None));
    };
    let val = match &format[..] {
        b"IMAPB" => {
            let (min, max) = limits();
            read_imapb(data, pos, len, min, max)
        }
        b"BER-OID" => read_ber_oid(data, &mut { pos }, pos + len).into(),
        b"float16" => get_float16(data, pos).into(),
        _ => {
            let val = read_value(data, pos, &format, None, Some(len)).defined()?;
            match integer_range(&format) {
                Some((low, high)) if tag.is_some_and(|t| t.has("Min")) && !val.str_eq("") => {
                    // scale according to min/max values
                    // (there may be several numbers)
                    let n = num::numify_warn(&val, "numeric lt (<)").to_num();
                    let (min, max) = limits();
                    if n < low {
                        "n/a".into() // (0x80, 0x8000 and 0x80000000 are error values)
                    } else {
                        (min + (n - low) / (high - low) * (max - min)).into()
                    }
                }
                _ => val,
            }
        }
    };
    Some((val, Some(format)))
}

/// Process KLV (Key-Length-Value) metadata. Returns 1 if anything was extracted (and sets
/// `FoundKLV`).
///
/// @perl Image::ExifTool::MISB::ProcessKLV
fn process_klv(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let end = dir.start() + dir.len();
    let verbose = et.verbose() != 0;
    let mut found = 0;
    et.verbose_dir(dir.name(), None, dir.dir_len);
    // loop through KLV packets
    let mut pos = dir.start();
    while pos < end - 1 {
        let Some(id) = read_ber_oid(&data, &mut pos, end) else { break };
        let Some(len) = read_ber_length(&data, &mut pos, end) else { break };
        if pos as f64 + len.to_num() > end as f64 {
            break;
        }
        let len = len.to_int();
        let tag = table.info(id);
        let Some((val, format)) = read_klv_value(&data, pos, len, tag.as_deref()) else {
            pos += len;
            continue;
        };
        let extra = tag.filter(|t| verbose && t.has("Min"));
        let extra = extra.map(|t| format!(", Min={}, Max={}", t.get("Min").to_text(), t.get("Max").to_text()));
        let parms = Parms { format, extra: extra.map(Into::into), ..Parms::at(&data, pos, len) };
        et.handle_tag_with(table, id, val, parms);
        et.set("FoundKLV", 1);
        found = 1;
        pos += len;
    }
    found
}

/// Parse MISB metadata: 16-byte keys, each followed by a local set of tags. Returns true if
/// something was extracted.
///
/// `start` allows us to skip the 5-byte Metadata Access Unit Cell header if necessary (ref 1
/// pg. 68). This header exists for stream type 0x15 "Synchronized Metadata", but not for
/// type 0x06 "Private Data":
/// ```text
///   0 - int8u: metadata service ID (0x00)
///   1 - int8u: sequence number (increments each packet)
///   2 - int8u: 0x0f (bits: cell fragmentation 00, decoder config 0, random access 0, reserved 1111)
///   3-4 - int16u: data length (ie. packet length - 5)
/// ```
///
/// @perl Image::ExifTool::MISB::ParseMISB
pub fn parse_misb(et: &mut ExifTool, data: &PStr, table: Table, start: i64) -> bool {
    let end = data.len() as i64;
    let mut found = false;
    et.set("FoundKLV", 0);
    // increment document number in case we find any tags
    et.next_doc();
    et.indent += "| ";
    let mut pos = start;
    while pos + 16 < end {
        let key: String = data.substr(pos, 16).iter().map(|b| format!("{b:02x}")).collect();
        pos += 16;
        let Some(len) = read_ber_length(data, &mut pos, end) else { break };
        let is_truncated = pos as f64 + len.to_num() > end as f64;
        let size = if is_truncated { end - pos } else { len.to_int() };
        let tag = match table.info(&key[..]) {
            Some(tag) => {
                // (so Segment and Amend tags will carry these family 1 group names)
                et.set_group1 = tag.str("SetGroup1");
                tag
            }
            None if et.verbose() != 0 || et.unknown() != 0 => {
                let tag = TagInfo::new(format!("MISB_{key}"));
                // (byte 4 is 0x02 or 0x03 for a local set)
                if pos + 4 > end {
                    warn("substr outside of string\n");
                    num::warn_undef("pattern match (m//)");
                }
                if matches!(substr(data, pos + 4, 1), [2 | 3]) {
                    tag.set_sub_dir(Some(SubDir::table("Image::ExifTool::MISB::Unknown")));
                }
                et.vprint(0, format!("  [adding {}]\n", tag.name()));
                add_tag_to_table(table, &key[..], tag, false)
            }
            None => {
                pos += size; // skip this record
                continue;
            }
        };
        if is_truncated {
            et.vprint(0, format!("{}(truncated record, {} bytes not available)\n", et.indent, len.to_text()));
        }
        et.handle_tag_with(table, &key[..], Sv::Undef, Parms::at(data, pos, size));
        et.set_group1 = None;
        if et.flag("FoundKLV") || !tag.is_sub_dir() {
            found = true;
        }
        pos += size;
    }
    et.indent.truncate(et.indent.len().saturating_sub(2));
    et.doc_num = Sv::Undef;
    if !found {
        et.doc_count -= 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::binary::set_byte_order;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn half_floats() {
        set_byte_order("MM");
        let values = [
            ("0000", "0"),
            ("3c00", "1"),
            ("c000", "-2"),
            ("3555", "0.333251953125"),
            ("0001", "5.96046447753906e-08"),
            ("03ff", "6.09755516052246e-05"),
            ("7bff", "65504"),
            ("7c00", "Inf"),
            ("fc00", "-Inf"),
            ("7e00", "NaN"),
        ];
        for (hex, expected) in values {
            assert_eq!(Sv::Num(get_float16(&bytes(hex), 0)).to_text(), expected, "{hex}");
        }
    }

    #[test]
    fn mapped_integers() {
        let values = [
            ("80aa", 0.0, 360.0, "514.65625"),
            ("8000", -900.0, 40000.0, "64636"),
            ("0c8d2a", 0.0, 1500000.0, "205642.5"),
            ("c8", 0.0, 1.0, "+inf"),
            ("e8", 0.0, 1.0, "-inf"),
            ("d1", 0.0, 1.0, "NaN"),
            ("f2", 0.0, 1.0, "undef"),
            ("ff", 0.0, 1.0, "<reserved>"),
            ("4000", -90.0, 90.0, "38"),
            ("0123456789abcdef", 0.0, 1e12, "9773436691.34222"),
            ("7f", 0.0, 0.2, "0.248046875"),
            ("2e", -1000.0, 1000.0, "-264"),
            ("", 0.0, 1.0, "<err>"),
            ("c7ffffffffffffff", 0.0, 360.0, "800"),
            ("000001", 0.0, 1.0, "1.19209289550781e-07"),
        ];
        for (hex, min, max, expected) in values {
            let data = bytes(hex);
            assert_eq!(read_imapb(&data, 0, data.len() as i64, min, max).to_text(), expected, "{hex}");
        }
    }

    #[test]
    fn object_identifiers() {
        let values = [
            ("05", Some(5), 1),
            ("8105", Some(133), 2),
            ("ff7f", Some(16383), 2),
            ("ff", None, 0),
            ("8f8f8f0f", Some(31704975), 4),
            ("ffffffffff7f", None, 0),
            ("8080", None, 0),
            ("", None, 0),
        ];
        for (hex, expected, end) in values {
            let data = bytes(hex);
            let mut pos = 0;
            assert_eq!(read_ber_oid(&data, &mut pos, data.len() as i64), expected, "{hex}");
            assert_eq!(pos, end, "{hex}");
        }
    }
}
