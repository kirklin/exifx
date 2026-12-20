// SPDX-License-Identifier: GPL-3.0-or-later
//! Protocol buffers (`Protobuf.pm`): records with a number as ID and one of a few basic types,
//! which may contain other records.
//!
//! The names of tags are defined in the tables of the modules that use this. An ID there is the
//! name of the protocol (from a value like "dvtm_ac203.proto"), followed by the numbers of the
//! records on the way to the value: "dvtm_ac203_2-2-3-1". Tag definitions support these formats:
//!
//! | Type | Formats |
//! |---|---|
//! | VARINT (type 0) | 'signed', 'unsigned' and 'int64s' |
//! | I64 (type 1) | 'int64u', 'int64s', 'rational64u', 'rational64s' and 'double' |
//! | LEN (type 2) | 'undef', 'string' and 'rational' |
//! | I32 (type 5) | 'int32u', 'int32s', 'rational32u', 'rational32s', 'fixed32u', 'fixed32s' and 'float' |
//!
//! Reference: <https://protobuf.dev/programming-guides/encoding/>

use crate::engine::binary::{get32s, get32u, get_double, get_float, read_value, set_order, Order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{num, PStr, Sv};
use crate::{psprintf, rx};
use rustc_hash::FxHashMap;

crate::subs! { "Image::ExifTool::Protobuf" =>
    Process ProcessProtobuf = process_protobuf;
}

/// Smallest unsigned integer that we interpret as int64s.
const INT64S_MIN: u64 = 0xffffffff00000000;

/// Records in more directories than this are too deep to be real.
const MAX_DEPTH: usize = 200;

/// Reads records.
struct Reader<'a> {
    data: &'a PStr,
    pos: usize,
    /// Bit 0 of the last number (necessary for numbers that are too large to be exact)
    bit0: bool,
}

/// Payload of a record.
struct Record {
    data: Sv,
    id: u64,
    kind: u64,
}

impl<'a> Reader<'a> {
    fn new(data: &'a PStr) -> Reader<'a> {
        Reader { data, pos: 0, bit0: false }
    }

    /// Read bytes. `None` if there are less.
    ///
    /// @perl Image::ExifTool::Protobuf::GetBytes
    fn bytes(&mut self, count: usize) -> Option<PStr> {
        let end = self.pos.checked_add(count).filter(|end| *end <= self.data.len())?;
        let bytes = self.data.slice(self.pos..end);
        self.pos = end;
        Some(bytes)
    }

    fn byte(&mut self) -> Option<i64> {
        let byte = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(byte.into())
    }

    /// Read a variable-length integer. It is a floating-point number if it doesn't fit in 64
    /// bits.
    ///
    /// @perl Image::ExifTool::Protobuf::VarInt
    fn var_int(&mut self) -> Option<Sv> {
        let mut byte = self.byte()?;
        let mut val = Sv::Int(byte & 0x7f);
        self.bit0 = byte & 0x01 != 0;
        let mut factor = Sv::Int(128);
        let mut count = 0;
        while byte & 0x80 != 0 {
            byte = self.byte()?;
            val = num::add(&val, &num::mul(&Sv::Int(byte & 0x7f), &factor));
            count += 1;
            if byte & 0x80 != 0 && count > 32 {
                return None; // (a reasonable limit)
            }
            factor = num::mul(&factor, &Sv::Int(128));
        }
        Some(val)
    }

    /// Read a record. `None` if there is an error.
    ///
    /// @perl Image::ExifTool::Protobuf::ReadRecord
    fn record(&mut self) -> Option<Record> {
        let head = num::to_uv(&self.var_int()?);
        let (id, kind) = (head >> 3, head & 0x07);
        let data = match kind {
            // varInt
            0 => self.var_int()?,
            // 64-bit number
            1 => self.bytes(8)?.into(),
            // string, bytes or protobuf
            2 => match self.var_int().map_or(0, |len| num::to_uv(&len)) {
                0 => PStr::EMPTY.into(),
                len => self.bytes(usize::try_from(len).ok()?)?.into(),
            },
            // (deprecated start and end group)
            3 | 4 => PStr::EMPTY.into(),
            // 32-bit number
            5 => self.bytes(4)?.into(),
            _ => return None,
        };
        Some(Record { data, id, kind })
    }
}

/// Check to see if this could be a protobuf object.
///
/// @perl Image::ExifTool::Protobuf::IsProtobuf
fn is_protobuf(data: &PStr) -> bool {
    let mut reader = Reader::new(data);
    while reader.record().is_some() {
        if reader.pos == data.len() {
            return true;
        }
    }
    false
}

/// Process protobuf data (eg. DJI djmd timed data from Action4 videos) (ref 1). The byte order is
/// little-endian afterwards.
///
/// `dir` has `data_pt`, `data_pos`, `dir_name` and `base`.
///
/// @perl Image::ExifTool::Protobuf::ProcessProtobuf
pub fn process_protobuf(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    process(et, dir, table, "", 0);
    1
}

/// Prefix for the IDs of tags in each type of directory, from the name of the protocol
/// (`$$et{ProtoPrefix}`).
#[derive(Default)]
struct ProtoPrefix(FxHashMap<PStr, PStr>);

/// Process a directory. `prefix` has the IDs of the parents.
fn process(et: &mut ExifTool, dir: &DirInfo, table: Table, prefix: &str, depth: usize) {
    let data = dir.data();
    let dir_name = dir.name();
    let start = dir.start();
    let len = dir.dir_len.filter(|n| *n != 0).unwrap_or(data.len() as i64 - start);
    let dir_end = start + len;
    let data_pos = dir.base() + dir.pos();
    let unknown = et.unknown() != 0 || et.verbose() != 0;

    let mut reader = Reader::new(&data);
    reader.pos = start.max(0) as usize;
    et.verbose_dir("Protobuf", None, Some(len));
    if prefix.is_empty() {
        set_order(Order::Little);
    }
    loop {
        let pos = reader.pos;
        if pos as i64 >= dir_end {
            break;
        }
        let Some(record) = reader.record() else {
            et.warn("Protobuf format error");
            break;
        };
        let value = record.data.to_pstr();
        if record.kind == 2 && rx!(r"\.proto$").is_match(&value) {
            // save protocol name separately for directory type
            let protocol = [&value.substr(0, -6)[..], b"_"].concat().into();
            et.state::<ProtoPrefix>().0.insert(dir_name.clone(), protocol);
            et.handle_tag(table, "Protocol", &value);
        }
        let protocol = et.state::<ProtoPrefix>().0.get(&dir_name).cloned().unwrap_or_default();
        let id = PStr::from([&protocol[..], format!("{prefix}{}", record.id).as_bytes()].concat());
        let tag = match table.info(&id) {
            Some(tag) if record.kind != 2 && tag.unknown() != 0 && !unknown => continue,
            Some(tag) => tag,
            None if record.kind != 2 && !unknown => continue,
            None => {
                let info = TagInfo::default();
                info.set("Unknown", 1);
                add_tag_to_table(table, &id, info, false)
            }
        };
        // set IsProtobuf flag (only for Unknown tags) if necessary
        if record.kind == 2 && tag.unknown() != 0 {
            let flag = tag.get("IsProtobuf");
            if flag.truthy() {
                if !is_protobuf(&value) {
                    tag.set("IsProtobuf", 0);
                }
            } else if flag.is_undef() && value.iter().any(|b| !matches!(b, 0x20..=0x7e)) && is_protobuf(&value) {
                tag.set("IsProtobuf", 1);
            }
            if !tag.flag("IsProtobuf") && !unknown {
                continue;
            }
        }
        if record.kind == 2
            && tag.format().is_none()
            && tag.sub_dir().is_none()
            && tag.flag("IsProtobuf")
            && depth < MAX_DEPTH
        {
            // process Unknown protobuf directories
            let table_prefix = table.tag_prefix();
            let (name, sep) = if table_prefix.is_empty() { ("Protobuf".into(), " ") } else { (table_prefix, "_") };
            let size = format!(" ({} bytes) -->\n", value.len());
            et.vprint(1, [et.indent.as_bytes(), &name[..], sep.as_bytes(), &id[..], size.as_bytes()].concat());
            let addr = data_pos + (reader.pos - value.len()) as i64;
            et.verbose_dump(&value, DumpOpts { addr: Some(addr), ..DumpOpts::default() });
            let mut sub_dir = DirInfo { data_pt: Some(value), data_pos: Some(addr), ..DirInfo::default() };
            sub_dir.dir_name = Some(dir_name.clone());
            et.indent.push_str("| ");
            process(et, &sub_dir, table, &format!("{prefix}{}-", record.id), depth + 1);
            et.indent.truncate(et.indent.len().saturating_sub(2));
            continue;
        }
        let (val, format) = format_value(&record, &value, reader.bit0, &tag);
        // get length of data in the record
        let start = if record.kind == 0 { pos + 1 } else { reader.pos - value.len() };
        let parms = Parms {
            data_pos: Some(data_pos),
            format,
            extra: Some(format!(", type={}", record.kind).into()),
            ..Parms::at(&data, start as i64, (reader.pos - start) as i64)
        };
        et.handle_tag_with(table, &id, val, parms);
    }
    // warn if we didn't finish exactly at the end of the buffer
    if prefix.is_empty() && reader.pos as i64 != dir_end {
        et.warn("Truncated protobuf data");
    }
}

/// Format binary payload into a useful value. Also returns the format of the data.
fn format_value(record: &Record, data: &PStr, bit0: bool, tag: &TagRef) -> (Sv, Option<PStr>) {
    let Some(format) = tag.format().filter(|f| Sv::from(f).truthy()) else {
        // (known sub-directories don't have a value)
        let is_dir = record.kind == 2 && tag.sub_dir().is_some();
        return (if is_dir { Sv::Undef } else { unknown_value(record, data) }, None);
    };
    let val = match record.kind {
        0 if format == "signed" => zigzag(&record.data, bit0),
        // hack for DJI drones which store 64-bit signed integers improperly
        0 if format == "int64s" => signed64(&record.data).unwrap_or(record.data.clone()),
        0 => record.data.clone(),
        2 if format == "rational" => {
            let mut reader = Reader::new(data);
            let num = reader.var_int();
            match (num, reader.var_int()) {
                (Some(num), Some(denom)) => num::div(&num, &denom).unwrap_or("err".into()),
                _ => "err".into(),
            }
        }
        _ => {
            // (formats that are protobuf only aren't possible here)
            let format = if format == "signed" || format == "unsigned" { "undef".into() } else { format };
            let val = read_value(data, 0, &format, None, Some(data.len() as i64));
            return (val, Some(format));
        }
    };
    (val, Some(format))
}

/// Signed value of a number with the sign in the lowest bit.
fn zigzag(val: &Sv, negative: bool) -> Sv {
    if num::cmp(val, &Sv::Uint(u64::MAX)).is_some_and(|o| o.is_gt()) {
        // use double math (15 decimal digits precision)
        let half = val.to_num() / 2.0;
        return Sv::Num(if negative { -half.trunc() - 1.0 } else { half });
    }
    // use integer math
    let val = num::to_uv(val);
    let half = (val >> 1) as i64;
    Sv::Int(if val & 1 != 0 { -half - 1 } else { half })
}

/// Signed value of a number with all upper 32 bits set (the upper 32 bits are just tossed), or
/// `None` for other numbers.
fn signed64(val: &Sv) -> Option<Sv> {
    let min = Sv::Uint(INT64S_MIN);
    if num::cmp(val, &min)?.is_lt() {
        return None;
    }
    // Note: do the two subtractions because the sum
    // is too large for a 64-bit integer
    Some(num::sub(&num::sub(val, &min), &Sv::Int(4294967296)))
}

/// Value of a tag without a format: all interpretations that are possible.
fn unknown_value(record: &Record, data: &PStr) -> Sv {
    let hex = || data.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let text = match record.kind {
        // varInt
        0 => {
            let val = &record.data;
            let (kind, signed) = match signed64(val) {
                Some(n) => ("int64s", n),
                None => ("signed", zigzag(val, false)),
            };
            let hex = psprintf!("%x", val);
            format!("{} (0x{}, {kind} {})", val.to_text(), hex.to_text(), signed.to_text())
        }
        // 64-bit number
        1 => format!("0x{} (double {})", hex(), Sv::Num(get_double(data, 0)).to_text()),
        // string or bytes
        2 => return unknown_bytes(data).into(),
        // 32-bit number
        5 => {
            let mut text = format!("0x{} (int32u {}", hex(), get32u(data, 0));
            if data.get(3).is_some_and(|b| b & 0x80 != 0) {
                text.push_str(&format!(", int32s {}", get32s(data, 0)));
            }
            text + &format!(", float {})", Sv::Num(get_float(data, 0)).to_text())
        }
        _ => return record.data.clone(),
    };
    text.into()
}

/// Bytes of an unknown record as text or hexadecimal digits.
fn unknown_bytes(data: &PStr) -> PStr {
    // check for rational value (2 varInt values)
    let mut reader = Reader::new(data);
    let mut rational = String::new();
    if let Some(num) = reader.var_int() {
        if let Some(denom) = reader.var_int().filter(|n| n.truthy() && reader.pos == data.len()) {
            rational = format!(" (rational {}/{})", num.to_text(), denom.to_text());
        }
    }
    let is_text = data.iter().all(|b| matches!(b, b'\r' | b'\n' | b'\t' | 0x20..=0x7e));
    let text = if is_text {
        data.to_vec() // assume this is an ASCII string
    } else {
        // (group in 4-byte blocks)
        let size = if data.len().is_multiple_of(4) { 4 } else { data.len() };
        let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        format!("0x{}", data.chunks(size).map(hex).collect::<Vec<_>>().join(" ")).into_bytes()
    };
    [&text[..], rational.as_bytes()].concat().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hex(hex: &str) -> PStr {
        let digits: Vec<u8> = hex.bytes().filter(u8::is_ascii_hexdigit).collect();
        let byte = |d: &[u8]| u8::from_str_radix(std::str::from_utf8(d).unwrap(), 16).unwrap();
        digits.chunks(2).map(byte).collect::<Vec<_>>().into()
    }

    // (the expected values are from ExifTool)

    #[test]
    fn variable_length_integers() {
        let read = |hex: &str| {
            let data = from_hex(hex);
            let mut reader = Reader::new(&data);
            let val = reader.var_int().map(|v| v.to_text());
            (val.unwrap_or_default(), reader.bit0, reader.pos)
        };
        assert_eq!(read("05"), ("5".into(), true, 1));
        assert_eq!(read("8001"), ("128".into(), false, 2));
        assert_eq!(read("ffffffffffffffffff01"), ("18446744073709551615".into(), true, 10));
        assert_eq!(read("feffffffffffffffff01"), ("18446744073709551614".into(), false, 10));
        // these don't fit in 64 bits
        assert_eq!(read("ffffffffffffffffff02"), ("2.76701161105643e+19".into(), true, 10));
        assert_eq!(read("ffffffffffffffffffff01"), ("2.36118324143482e+21".into(), true, 11));
        assert_eq!(read(&("80".repeat(33) + "01")), ("3.45087317339528e+69".into(), false, 34));
        // errors
        assert_eq!(read("80"), ("".into(), false, 1));
        assert_eq!(read(""), ("".into(), false, 0));
        assert_eq!(read(&("80".repeat(34) + "01")), ("".into(), false, 34));
    }

    #[test]
    fn values_without_format() {
        set_order(Order::Little);
        let value = |hex: &str| {
            let data = from_hex(hex);
            let record = Reader::new(&data).record().unwrap();
            unknown_value(&record, &record.data.to_pstr()).to_text()
        };
        assert_eq!(value("0805"), "5 (0x5, signed -3)");
        assert_eq!(value("08ffffffffffffffffff01"), "18446744073709551615 (0xffffffffffffffff, int64s -1)");
        assert_eq!(
            value("0880808080808080808001"),
            "9223372036854775808 (0x8000000000000000, signed 4611686018427387904)"
        );
        assert_eq!(
            value("08ffffffffffffffffff02"),
            "2.76701161105643e+19 (0xffffffffffffffff, int64s 9.22337203685478e+18)"
        );
        assert_eq!(value("0881808080f0ffffffff01"), "18446744069414584321 (0xffffffff00000001, int64s -4294967295)");
        assert_eq!(value("0980a1b2c3d4e5f63f"), "0x80a1b2c3d4e5f63f (double 1.43111111111111)");
        assert_eq!(value("0a0474657374"), "test");
        assert_eq!(value("0a0400010203"), "0x00010203");
        assert_eq!(value("0a020102"), "0x0102 (rational 1/2)");
        assert_eq!(value("0a0880808001ff000102"), "0x80808001 ff000102");
        assert_eq!(value("0a00"), "");
        assert_eq!(value("0d00000080"), "0x00000080 (int32u 2147483648, int32s -2147483648, float 0)");
        assert_eq!(value("0d0000803f"), "0x0000803f (int32u 1065353216, float 1)");
        assert_eq!(value("0b"), "");
    }

    #[test]
    fn signed_values() {
        let value = |hex: &str| {
            let data = from_hex(hex);
            let mut reader = Reader::new(&data);
            let val = reader.var_int().unwrap();
            zigzag(&val, reader.bit0).to_text()
        };
        assert_eq!(value("05"), "-3");
        assert_eq!(value("06"), "3");
        assert_eq!(value("ffffffffffffffffff01"), "-9223372036854775808");
        assert_eq!(value("feffffffffffffffff01"), "9223372036854775807");
        assert_eq!(value("ffffffffffffffffff02"), "-1.38350580552822e+19");
        assert_eq!(value("feffffffffffffffff02"), "1.38350580552822e+19");
    }

    #[test]
    fn check_for_protobuf() {
        assert!(is_protobuf(&from_hex("08011002")));
        assert!(!is_protobuf(&from_hex("0801100201")));
        assert!(!is_protobuf(&from_hex("0f")));
        assert!(!is_protobuf(&from_hex("")));
        assert!(is_protobuf(&from_hex("0aff")));
    }
}
