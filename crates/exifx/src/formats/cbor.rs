// SPDX-License-Identifier: GPL-3.0-or-later
//! Metadata in CBOR format (`CBOR.pm`), which is used by the C2PA specification.
//!
//! Mistakes of ExifTool in the conversion of some rare types (negative integers, half-precision
//! floats) are kept, so that the values are the same.

use super::json::process_tag;
use super::xmp::convert_xmp_date;
use crate::engine::binary::{get64u_sv, get8u, get_double, get_float, read_value, set_order, Order};
use crate::engine::convert::{convert_unix_time, is_float, is_int};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{require, Table};
use crate::engine::verbose::{hex_dump, DumpOpts};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::{self, num, Hv, PStr, Sv};
use std::cell::RefCell;
use std::rc::Rc;

crate::subs! { "Image::ExifTool::CBOR" =>
    Process ProcessCBOR = process_cbor;
}

/// What the ExifTool object remembers between two values.
#[derive(Default)]
struct State {
    /// `cbor_pre`: index of the next value in a list for verbose output.
    pre: Option<String>,
    /// `cbor_datapos`: position of the data in the file.
    data_pos: i64,
}

/// Name of the operator in the warnings for undefined values.
const CONCAT: &str = "concatenation (.) or string";

/// Lists can't be nested deeper than this.
const MAX_DEPTH: usize = 1000;

/// A value, or `None` for the end of an indefinite list, and the position after it.
type Value = (Option<Sv>, i64);

/// CBOR data, and how to read it.
struct Reader<'a> {
    data: &'a [u8],
    end: i64,
    depth: usize,
}

impl Reader<'_> {
    /// `HexDump` for data of a value.
    fn dump(&self, et: &mut ExifTool, start: i64, end: i64, more: &str, max_len: i64) {
        if et.verbose() <= 2 {
            return;
        }
        let opts = DumpOpts {
            start,
            len: Some(end - start),
            data_pos: et.state::<State>().data_pos,
            prefix: format!("{}{more}", et.indent),
            max_len,
            ..DumpOpts::default()
        };
        hex_dump(self.data, &opts, &et.options.text_out);
    }

    /// `ReadCBORValue($et, $dataPt, $pos, $end)`: read the value at a position.
    ///
    /// @perl Image::ExifTool::CBOR::ReadCBORValue
    fn read(&mut self, et: &mut ExifTool, pos: i64) -> Result<Value, String> {
        if pos >= self.end {
            return Err("Truncated CBOR data".into());
        }
        if self.depth >= MAX_DEPTH {
            return Err("Too many nested CBOR values".into());
        }
        self.depth += 1;
        let _call = perl::enter("Image::ExifTool::CBOR::ReadCBORValue");
        let val = self.read_value(et, pos);
        self.depth -= 1;
        val
    }

    fn read_value(&mut self, et: &mut ExifTool, start: i64) -> Result<Value, String> {
        let first = get8u(self.data, start);
        let (kind, info) = (first >> 5, first & 0x1f);
        let mut pos = start + 1;
        let mut num = Sv::Int(info);
        if info == 31 {
            // indefinite count (not used in C2PA)
            num = Sv::Int(-1); // (flag for indefinite count)
            et.vprint(1, format!("{} (indefinite count):\n", et.indent));
        } else if info >= 24 {
            let size = match info {
                24 => 1,
                25 => 2,
                26 => 4,
                27 => 8,
                _ => return Err(format!("Invalid CBOR integer type {info}")),
            };
            if pos + size > self.end {
                return Err("Truncated CBOR integer value".into());
            }
            num = match size {
                8 => get64u_sv(self.data, pos),
                _ => read_value(self.data, pos, format!("int{}u", size * 8), Some(1), Some(size)),
            };
            pos += size;
        }
        let pre = if kind == 6 { None } else { et.state::<State>().pre.take() };
        let pre = pre.unwrap_or_default();
        let show = |et: &mut ExifTool, text: &[u8]| {
            et.vprint(1, [et.indent.as_bytes(), b" ", pre.as_bytes(), text, b"\n"].concat());
        };
        let mut dump_start = start;
        let val = match kind {
            // positive integer
            0 => {
                show(et, format!("int+: {}", num.to_text()).as_bytes());
                num
            }
            // negative integer
            1 => {
                let val = num::mul(&Sv::Int(-1), &num);
                show(et, format!("int-: {}", val.to_text()).as_bytes());
                val
            }
            // byte/UTF8 string
            2 | 3 => {
                let count = num.to_num();
                if pos as f64 + count > self.end as f64 {
                    return Err("Truncated CBOR string value".into());
                }
                if count < 0.0 {
                    return self.read_chunks(et, pos); // (should not happen in C2PA)
                }
                let text = PStr::from(perl::pstr::substr(self.data, pos, count as i64));
                pos += count as i64;
                if kind == 2 {
                    show(et, format!("byte: <binary data {} bytes>", text.len()).as_bytes());
                    Sv::bin(text) // use scalar reference for binary data
                } else {
                    let text = et.decode(&text, "UTF8");
                    show(et, &[b"text: '", &text[..], b"'"].concat());
                    text.into()
                }
            }
            // list/hash
            4 | 5 => {
                let what = if kind == 4 { ("list", "elements") } else { ("hash", "pairs") };
                show(et, format!("{}: <{} {}>", what.0, num.to_text(), what.1).as_bytes());
                let indent = et.indent.clone();
                et.indent += "  ";
                self.dump(et, start, pos, "", 0);
                let list;
                (list, pos) = self.read_list(et, pos, num, kind == 5)?;
                dump_start = pos;
                et.indent = indent;
                if kind == 5 {
                    to_hash(list)
                } else {
                    Sv::list(list)
                }
            }
            // optional tag
            6 => {
                if et.verbose() != 0 {
                    let name = pdata!("CBOR.pm/cborType6").lookup(&num.to_pstr()[..]);
                    let name = name.map_or_else(|| "unknown", |n| n.text());
                    let space = " ".repeat(et.state::<State>().pre.as_ref().map_or(0, String::len));
                    let n = num.to_text();
                    et.vprint(1, format!("{} {space}<CBOR optional type {n} ({name})>\n", et.indent));
                    self.dump(et, start, pos, "  ", 0);
                }
                // read next value (note: in the case of multiple tags,
                // this nesting will apply the tags in the correct order)
                let val;
                (val, pos) = self.read(et, pos)?;
                dump_start = pos;
                convert_tagged(num.to_int(), val.unwrap_or_default())
            }
            _ => {
                let val = simple_value(self.data, info, &num, pos)?;
                let text = val.as_ref().map_or_else(|| "<break>".into(), |v| v.to_text());
                show(et, format!("typ7: {text}").as_bytes());
                val.unwrap_or_default()
            }
        };
        let max_len = match et.verbose() {
            3 => 96,
            4 => 2048,
            _ => 0,
        };
        self.dump(et, dump_start, pos, "  ", max_len);
        Ok((val.defined(), pos))
    }

    /// Read the parts of a string with indefinite length.
    fn read_chunks(&mut self, et: &mut ExifTool, mut pos: i64) -> Result<Value, String> {
        let indent = et.indent.clone();
        et.indent += "  ";
        let mut text = Vec::new();
        loop {
            let val;
            (val, pos) = self.read(et, pos)?;
            let Some(val) = val else { break }; // hit the break?
            // (note: strictly we should be checking that this was a string we read)
            val.append_to(&mut text);
        }
        et.indent = indent;
        Ok((Some(text.into()), pos)) // return concatenated byte/text string
    }

    /// Read `num` values or pairs of them, or up to the terminator if it is negative.
    fn read_list(
        &mut self,
        et: &mut ExifTool,
        mut pos: i64,
        mut num: Sv,
        is_hash: bool,
    ) -> Result<(Vec<Sv>, i64), String> {
        let mut list = Vec::new();
        let mut index = 0;
        if is_hash {
            num = num::mul(&num, &Sv::Int(2));
        }
        while num.truthy() {
            let mut pre = format!("{index}) ");
            // (a huge number of values is odd, and doesn't get smaller)
            if !is_hash {
                index += 1;
            } else if matches!(num, Sv::Num(_)) || num.to_int() & 1 != 0 {
                pre = " ".repeat(pre.len()); // (value of a pair)
                index += 1;
            }
            et.state::<State>().pre = Some(pre);
            let val;
            (val, pos) = self.read(et, pos)?;
            match val {
                Some(v) => list.push(v),
                None if num.to_num() < 0.0 => break,
                None => return Err("Unexpected list terminator".into()),
            }
            num = num::dec(&num);
        }
        Ok((list, pos))
    }
}

/// Make a hash from a list of keys and values. The order of the keys is saved in it, unless one of
/// them has the same name.
fn to_hash(list: Vec<Sv>) -> Sv {
    let mut hash = Hv::new();
    let keys = Rc::new(RefCell::new(Vec::new()));
    hash.insert("_ordered_keys_".into(), Sv::Array(keys.clone()));
    let mut items = list.into_iter();
    while let (Some(key), Some(val)) = (items.next(), items.next()) {
        hash.insert(key.to_pstr(), val);
        keys.borrow_mut().push(key);
    }
    Sv::hash(hash)
}

/// Convert some values according to the optional tag number.
fn convert_tagged(tag: i64, mut val: Sv) -> Sv {
    match tag {
        // date/time string
        0 if !val.is_ref() => {
            require("Image::ExifTool::XMP");
            if val.is_undef() {
                // (the end of a list instead of a value)
                num::warn_undef_var("$val", "pattern match (m//)");
                num::warn_undef_var("$val", "pattern match (m//)");
                return val;
            }
            convert_xmp_date(&val.to_pstr(), false).0.into()
        }
        // epoch-based date/time
        1 if !val.is_ref() => {
            if is_float(&mut val) {
                let dec = if val.to_num() == val.to_num().trunc() { None } else { Some(6) };
                return convert_unix_time(&val, true, dec).into();
            }
            val
        }
        // pos/neg bignum
        2 | 3 if val.is_scalar_ref() => {
            let add = |n: Sv, b: &u8| num::add(&num::mul(&Sv::Int(256), &n), &Sv::Int((*b).into()));
            let big = val.data().iter().fold(Sv::Int(0), add);
            if tag == 2 { big } else { num::neg(&big) }
        }
        // decimal fraction or bigfloat
        4 | 5 => {
            let parts = val.as_list().map(|l| l.clone()).unwrap_or_default();
            match &parts[..] {
                [exp, mant] if is_int(&exp.to_pstr()) && is_int(&mant.to_pstr()) => {
                    num::mul(mant, &num::pow(&Sv::Int(if tag == 4 { 10 } else { 2 }), exp))
                }
                _ => val,
            }
        }
        _ => val,
    }
}

/// Value of type 7: a constant or floating point number, or `None` for the end of a list.
/// `pos` is the position after it.
fn simple_value(data: &[u8], info: i64, num: &Sv, pos: i64) -> Result<Option<Sv>, String> {
    Ok(Some(match info {
        24 => return Err(format!("Invalid CBOR type 7 variant {}", num.to_text())),
        // half-precision float
        25 => {
            let num = num.to_int();
            let (exp, mant) = (num >> 10 & 0x1f, num & 0x3ff);
            if exp != 0 {
                // (ExifTool calls the function "exp" here instead of using the variable)
                num::warn_undef_var("$_", "exp");
            }
            let val = match exp {
                0 => num::pow(&mant.into(), &Sv::Int(-24)),
                _ => num::pow(&(mant + 1024).into(), &(exp - 25).into()),
            };
            if num & 0x8000 != 0 {
                num::mul(&val, &Sv::Int(-1))
            } else {
                val
            }
        }
        26 => get_float(data, pos - 4).into(),
        27 => get_double(data, pos - 8).into(),
        31 => return Ok(None), // "break" = end of indefinite array/hash (not used in C2PA)
        _ => match pdata!("CBOR.pm/cborType7").lookup_int(info) {
            Some(n) => n.to_sv(),
            None => {
                num::warn_undef_var("$val", CONCAT);
                "Unknown ()".into()
            }
        },
    }))
}

/// Read CBOR box. Returns 1 on success.
///
/// @perl Image::ExifTool::CBOR::ProcessCBOR
fn process_cbor(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    let mut pos = dir.start();
    let mut reader = Reader { data: &data, end: pos + dir.dir_len.unwrap_or(0), depth: 0 };

    et.verbose_dir("CBOR", None, dir.dir_len);
    set_order(Order::Big);
    et.state::<State>().data_pos = dir.pos() + dir.base();

    while pos < reader.end {
        let val;
        (val, pos) = match reader.read(et, pos) {
            Ok((val, pos)) => (val.unwrap_or_default(), pos),
            Err(e) => {
                et.warn(e);
                break;
            }
        };
        if val.is_hash() {
            let keys = val.get("_ordered_keys_").as_list().map(|l| l.clone()).unwrap_or_default();
            for key in keys {
                let key = key.to_pstr();
                let field = val.as_hash().and_then(|h| h.get(&key).cloned());
                process_tag(et, table, &key, &field.unwrap_or_default());
            }
        } else if let Some(items) = val.as_list().map(|l| l.clone()) {
            for (i, item) in items.iter().enumerate() {
                process_tag(et, table, &format!("Item{i}").into(), item);
            }
        } else if val.str_eq("0") {
            et.vprint(1, format!("{} <CBOR end>\n", et.indent));
            break; // (treat as padding)
        } else {
            if val.is_undef() {
                num::warn_undef_var("$val", "string eq");
                num::warn_undef_var("$val", CONCAT);
            }
            et.vprint(1, [et.indent.as_bytes(), b" Unknown value: ", &val.to_pstr(), b"\n"].concat());
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(data: &[u8]) -> String {
        let mut et = ExifTool::new();
        set_order(Order::Big);
        let mut reader = Reader { data, end: data.len() as i64, depth: 0 };
        match reader.read(&mut et, 0) {
            Ok((val, pos)) => format!("{} @{pos}", val.unwrap_or_default()),
            Err(e) => e,
        }
    }

    // (expected values are those of ExifTool)
    #[test]
    fn values() {
        let data = b"\xa2\x61a\x89\x01\x21\x42\x01\x02\xfb\x3f\xf8\0\0\0\0\0\0\xf9\x3c\0\xf9\x80\0\xf5\xf6\xfa\x3f\xc0\0\0\
            \x61n\xc2\x49\x01\0\0\0\0\0\0\0\0";
        let list = "1, -1, (Binary data 2 bytes), 1.5, 7.88860905221012e-31, -Inf, True, null, 1.5";
        assert_eq!(read(data), format!("{{a=[{list}],n=1.84467440737096e+19}} @44"));
        assert_eq!(read(b"\xc4\x82\x21\x1a\0\0\x6a\xb3"), "2731.5 @8");
        assert_eq!(read(b"\xc5\x82\x20\x03"), "3 @4");
        assert_eq!(read(b"\xc3\x42\xff\xff"), "-65535 @4");
        assert_eq!(read(b"\x3b\xff\xff\xff\xff\xff\xff\xff\xff"), "-1.84467440737096e+19 @9");
        assert_eq!(read(b"\xf9\x7e\x01"), "1.31838788945951e+19 @3");
        assert_eq!(read(b"\xe3"), "Unknown () @1");
    }

    #[test]
    fn indefinite_length() {
        assert_eq!(read(b"\x9f\x01\x02\x61a\xff"), "1, 2, a @6");
        assert_eq!(read(b"\x7f\x61a\x61b\xff"), "ab @6");
        assert_eq!(read(b"\xbf\x61a\x01\xff"), "{a=1} @5");
    }

    #[test]
    fn errors() {
        assert_eq!(read(b"\x82"), "Truncated CBOR data");
        assert_eq!(read(b"\x81\xff"), "Unexpected list terminator");
        assert_eq!(read(b"\x1c"), "Invalid CBOR integer type 28");
        assert_eq!(read(b"\xf8\xff"), "Invalid CBOR type 7 variant 255");
        assert_eq!(read(b"\x19\x01"), "Truncated CBOR integer value");
        assert_eq!(read(b"\x62a"), "Truncated CBOR string value");
        assert_eq!(read(&[0x81; 100_000]), "Too many nested CBOR values");
    }
}
