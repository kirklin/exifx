// SPDX-License-Identifier: GPL-3.0-or-later
//! Numbers in binary data.
//!
//! As in ExifTool, the byte order is a global setting which applies to all
//! functions here: set it with [`set_byte_order`], and restore the old one when
//! done. Integers are returned as `i64` so they can be used in calculations
//! without casts. Reading past the end of the data gives 0.

use crate::perl::num::fmt_g;
use crate::perl::pstr::substr;
use crate::perl::{warn, PStr, Sv};
use std::cell::Cell;

/// Byte order of the data being processed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Order {
    /// Big endian ("MM", Motorola)
    #[default]
    Big,
    /// Little endian ("II", Intel)
    Little,
}

impl Order {
    /// "MM" or "II"
    pub fn name(self) -> &'static str {
        match self {
            Order::Big => "MM",
            Order::Little => "II",
        }
    }

    /// The order for "MM", "II", "BigEndian", "LittleEndian" and similar.
    pub fn parse(s: impl AsRef<[u8]>) -> Option<Order> {
        let s = s.as_ref();
        let starts = |p: &[u8]| s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p);
        match s {
            b"MM" => Some(Order::Big),
            b"II" => Some(Order::Little),
            _ if starts(b"big") => Some(Order::Big),
            _ if starts(b"little") => Some(Order::Little),
            _ => None,
        }
    }

    pub fn reversed(self) -> Order {
        match self {
            Order::Big => Order::Little,
            Order::Little => Order::Big,
        }
    }
}

thread_local! {
    static ORDER: Cell<Order> = const { Cell::new(Order::Big) };
}

/// `GetByteOrder()`
pub fn byte_order() -> Order {
    ORDER.get()
}

/// Set the byte order, returning the previous one.
pub fn set_order(o: Order) -> Order {
    ORDER.replace(o)
}

/// `SetByteOrder($order)`: false if the order isn't recognized.
///
/// @perl Image::ExifTool::SetByteOrder
pub fn set_byte_order(s: impl AsRef<[u8]>) -> bool {
    match Order::parse(s) {
        Some(o) => {
            ORDER.set(o);
            true
        }
        None => false,
    }
}

/// `ToggleByteOrder()`
pub fn toggle_byte_order() {
    ORDER.set(ORDER.get().reversed());
}

/// Position in data. Any integer type can be used.
pub trait Pos: Copy {
    fn at(self) -> usize;
}

macro_rules! pos {
    ($($t:ty),*) => { $(impl Pos for $t {
        fn at(self) -> usize { usize::try_from(self).unwrap_or(usize::MAX) }
    })* };
}
pos!(i32, i64, u8, u16, u32, u64, usize);

fn bytes<const N: usize>(d: &[u8], pos: impl Pos) -> [u8; N] {
    let p = pos.at();
    match d.get(p..p.saturating_add(N)) {
        Some(b) => b.try_into().unwrap_or([0; N]),
        None => [0; N],
    }
}

macro_rules! getters {
    ($($(#[$m:meta])* $name:ident $rev:ident $t:ty, $n:literal;)*) => { $(
        $(#[$m])*
        pub fn $name(d: &[u8], pos: impl Pos) -> i64 {
            let b = bytes::<$n>(d, pos);
            (if byte_order() == Order::Big { <$t>::from_be_bytes(b) } else { <$t>::from_le_bytes(b) }) as i64
        }
        #[doc = concat!("Same as [`", stringify!($name), "`] with the opposite byte order.")]
        pub fn $rev(d: &[u8], pos: impl Pos) -> i64 {
            let b = bytes::<$n>(d, pos);
            (if byte_order() == Order::Big { <$t>::from_le_bytes(b) } else { <$t>::from_be_bytes(b) }) as i64
        }
    )* };
}

getters! {
    get16u get16u_rev u16, 2;
    get16s get16s_rev i16, 2;
    get32u get32u_rev u32, 4;
    get32s get32s_rev i32, 4;
    /// Values above `i64::MAX` are returned as negative numbers. Use [`get64u_sv`]
    /// for the value of a tag.
    get64u get64u_rev u64, 8;
    get64s get64s_rev i64, 8;
}

/// `unpack("x${pos}n", $data)`: numbers whose byte order doesn't depend on the current one.
pub fn be16(d: &[u8], pos: impl Pos) -> i64 {
    u16::from_be_bytes(bytes(d, pos)).into()
}

/// `unpack("x${pos}N", $data)`
pub fn be32(d: &[u8], pos: impl Pos) -> i64 {
    u32::from_be_bytes(bytes(d, pos)).into()
}

/// `unpack("x${pos}v", $data)`
pub fn le16(d: &[u8], pos: impl Pos) -> i64 {
    u16::from_le_bytes(bytes(d, pos)).into()
}

/// `unpack("x${pos}V", $data)`
pub fn le32(d: &[u8], pos: impl Pos) -> i64 {
    u32::from_le_bytes(bytes(d, pos)).into()
}

pub fn get8u(d: &[u8], pos: impl Pos) -> i64 {
    i64::from(bytes::<1>(d, pos)[0])
}

pub fn get8s(d: &[u8], pos: impl Pos) -> i64 {
    i64::from(bytes::<1>(d, pos)[0] as i8)
}

/// `Get64u` as a Perl number.
pub fn get64u_sv(d: &[u8], pos: impl Pos) -> Sv {
    Sv::uint(get64u(d, pos) as u64)
}

pub fn get_float(d: &[u8], pos: impl Pos) -> f64 {
    let b = bytes::<4>(d, pos);
    f64::from(if byte_order() == Order::Big { f32::from_be_bytes(b) } else { f32::from_le_bytes(b) })
}

pub fn get_double(d: &[u8], pos: impl Pos) -> f64 {
    let b = bytes::<8>(d, pos);
    if byte_order() == Order::Big { f64::from_be_bytes(b) } else { f64::from_le_bytes(b) }
}

/// `GetExtended`: 80-bit floating point number.
///
/// @perl Image::ExifTool::GetExtended
pub fn get_extended(d: &[u8], pos: impl Pos) -> f64 {
    let p = pos.at();
    let big = byte_order() == Order::Big;
    let (sig, exp) = if big {
        (get64u(d, p.saturating_add(2)), get16u(d, p))
    } else {
        (get64u(d, p), get16u(d, p.saturating_add(8)))
    };
    let sign = if exp & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = (exp & 0x7fff) - 16383 - 63; // (fractional part is 63 bits)
    sign * (sig as u64 as f64) * 2f64.powi(exp as i32)
}

/// `RoundFloat`: a number rounded to a number of significant digits, as text.
///
/// @perl Image::ExifTool::RoundFloat
pub fn round_float(val: f64, sig: usize) -> PStr {
    fmt_g(val, sig, false, false).into()
}

fn rational(num: i64, den: i64, sig: usize) -> (Sv, PStr) {
    let v = match (num, den) {
        (0, 0) => Sv::from("undef"),
        (_, 0) => Sv::from("inf"),
        _ => Sv::Str(round_float(num as f64 / den as f64, sig)),
    };
    (v, format!("{num}/{den}").into())
}

/// Value of a rational number, or "inf" or "undef" if the denominator is zero.
pub fn get_rational64u(d: &[u8], pos: impl Pos) -> Sv {
    let p = pos.at();
    rational(get32u(d, p), get32u(d, p.saturating_add(4)), 10).0
}
pub fn get_rational64s(d: &[u8], pos: impl Pos) -> Sv {
    let p = pos.at();
    rational(get32s(d, p), get32s(d, p.saturating_add(4)), 10).0
}
pub fn get_rational32u(d: &[u8], pos: impl Pos) -> Sv {
    let p = pos.at();
    rational(get16u(d, p), get16u(d, p.saturating_add(2)), 7).0
}
pub fn get_rational32s(d: &[u8], pos: impl Pos) -> Sv {
    let p = pos.at();
    rational(get16s(d, p), get16s(d, p.saturating_add(2)), 7).0
}

pub fn get_fixed16s(d: &[u8], pos: impl Pos) -> f64 {
    let v = get16s(d, pos) as f64 / 256.0;
    (v * 1000.0 + if v < 0.0 { -0.5 } else { 0.5 }).trunc() / 1000.0
}
pub fn get_fixed16u(d: &[u8], pos: impl Pos) -> f64 {
    (get16u(d, pos) as f64 / 256.0 * 1000.0 + 0.5).trunc() / 1000.0
}
pub fn get_fixed32s(d: &[u8], pos: impl Pos) -> f64 {
    let v = get32s(d, pos) as f64 / 65536.0;
    (v * 1e5 + if v > 0.0 { 0.5 } else { -0.5 }).trunc() / 1e5
}
pub fn get_fixed32u(d: &[u8], pos: impl Pos) -> f64 {
    (get32u(d, pos) as f64 / 65536.0 * 1e5 + 0.5).trunc() / 1e5
}
/// @perl Image::ExifTool::GetFixed64s
pub fn get_fixed64s(d: &[u8], pos: impl Pos) -> f64 {
    let v = get64s(d, pos) as f64 / 4294967296.0;
    // remove insignificant digits
    (v * 1e10 + if v > 0.0 { 0.5 } else { -0.5 }).trunc() / 1e10
}

// ---- writing ------------------------------------------------------------------

macro_rules! setters {
    ($($name:ident $put:ident $t:ty;)*) => { $(
        /// The bytes of an integer. Bits that don't fit are lost.
        pub fn $name(v: i64) -> [u8; std::mem::size_of::<$t>()] {
            if byte_order() == Order::Big { (v as $t).to_be_bytes() } else { (v as $t).to_le_bytes() }
        }
        /// Write an integer into existing data (nothing is written past the end).
        pub fn $put(v: i64, d: &mut [u8], pos: impl Pos) {
            put_bytes(d, pos, &$name(v));
        }
    )* };
}

setters! {
    set8 put8 u8;
    set16 put16 u16;
    set32 put32 u32;
    set64 put64 u64;
}

pub fn set16_rev(v: i64) -> [u8; 2] {
    let mut b = set16(v);
    b.reverse();
    b
}

/// Overwrite part of some data.
pub fn put_bytes(d: &mut [u8], pos: impl Pos, b: &[u8]) {
    let p = pos.at();
    if let Some(s) = d.get_mut(p..p.saturating_add(b.len())) {
        s.copy_from_slice(b);
    }
}

pub fn set_float(v: f64) -> [u8; 4] {
    if byte_order() == Order::Big { (v as f32).to_be_bytes() } else { (v as f32).to_le_bytes() }
}

pub fn set_double(v: f64) -> [u8; 8] {
    if byte_order() == Order::Big { v.to_be_bytes() } else { v.to_le_bytes() }
}

// ---- formats ------------------------------------------------------------------

/// `$formatSize{$format}`: size of a value in bytes, or 0 if the format isn't known.
///
/// @perl Image::ExifTool::FormatSize
pub fn format_size(format: impl AsRef<[u8]>) -> i64 {
    match format.as_ref() {
        b"int8u" | b"int8s" | b"string" | b"undef" | b"binary" | b"ue7" | b"utf8" => 1,
        b"int16u" | b"int16s" | b"int16uRev" | b"fixed16u" | b"fixed16s" | b"unicode" => 2,
        b"int32u" | b"int32s" | b"int32uRev" | b"rational32u" | b"rational32s" | b"fixed32u" | b"fixed32s"
        | b"float" | b"ifd" => 4,
        b"rational64u" | b"rational64s" | b"int64u" | b"int64s" | b"double" | b"complex" | b"fixed64s" | b"ifd64" => 8,
        b"extended" => 10,
        _ => 0,
    }
}

/// Read one number of the given format. `None` for formats that aren't numbers.
/// Also gives the original fraction of a rational number.
fn read_one(d: &[u8], p: usize, format: &[u8]) -> Option<(Sv, Option<PStr>)> {
    let q = p.saturating_add(4);
    let ratio = |n, d, sig| {
        let (v, r) = rational(n, d, sig);
        (v, Some(r))
    };
    let v = match format {
        b"int8u" => Sv::Int(get8u(d, p)),
        b"int8s" => Sv::Int(get8s(d, p)),
        b"int16u" => Sv::Int(get16u(d, p)),
        b"int16s" => Sv::Int(get16s(d, p)),
        b"int16uRev" => Sv::Int(get16u_rev(d, p)),
        b"int32u" | b"ifd" => Sv::Int(get32u(d, p)),
        b"int32s" => Sv::Int(get32s(d, p)),
        b"int32uRev" => Sv::Int(get32u_rev(d, p)),
        b"int64u" | b"ifd64" => get64u_sv(d, p),
        b"int64s" => Sv::Int(get64s(d, p)),
        b"rational64u" => return Some(ratio(get32u(d, p), get32u(d, q), 10)),
        b"rational64s" => return Some(ratio(get32s(d, p), get32s(d, q), 10)),
        b"rational32u" => return Some(ratio(get16u(d, p), get16u(d, p + 2), 7)),
        b"rational32s" => return Some(ratio(get16s(d, p), get16s(d, p + 2), 7)),
        b"fixed16u" => Sv::Num(get_fixed16u(d, p)),
        b"fixed16s" => Sv::Num(get_fixed16s(d, p)),
        b"fixed32u" => Sv::Num(get_fixed32u(d, p)),
        b"fixed32s" => Sv::Num(get_fixed32s(d, p)),
        b"fixed64s" => Sv::Num(get_fixed64s(d, p)),
        b"float" => Sv::Num(get_float(d, p)),
        b"double" => Sv::Num(get_double(d, p)),
        b"extended" => Sv::Num(get_extended(d, p)),
        _ => return None,
    };
    Some((v, None))
}

/// Result of [`read_value_rat`]: the value and the fractions it was made from.
pub type ValueRat = (Sv, Option<PStr>);

/// `ReadValue($dataPt, $offset, $format, $count, $size)`: read a value from binary
/// data in the current byte order.
///
/// `count` is the number of items, or `None` to use all data. `size` is the length
/// of valid data after `offset`, or `None` for all. Several numbers are joined with
/// spaces. Returns undef if the data isn't there.
pub fn read_value(d: &[u8], offset: i64, format: impl AsRef<[u8]>, count: Option<i64>, size: Option<i64>) -> Sv {
    read_value_rat(d, offset, format, count, size).0
}

/// Same as [`read_value`], and also returns rational numbers as "1/2 3/4".
///
/// @perl Image::ExifTool::ReadValue
pub fn read_value_rat(
    d: &[u8],
    offset: i64,
    format: impl AsRef<[u8]>,
    count: Option<i64>,
    size: Option<i64>,
) -> ValueRat {
    let format = format.as_ref();
    let (len, mut count) = match value_count(d, offset, format, count, size) {
        Ok(x) => x,
        Err(v) => return (v, None),
    };
    let mut p = offset.max(0) as usize;
    let Some((first, mut rat)) = read_one(d, p, format) else {
        // handle undef/binary/string (also unsupported unicode/complex)
        let mut v = substr(d, offset, count.saturating_mul(len));
        // truncate string at null terminator if necessary
        if format == b"string" {
            if let Some(i) = v.iter().position(|&b| b == 0) {
                v = &v[..i];
            }
        }
        return (Sv::from(v), None);
    };
    if count <= 1 {
        return (first, rat);
    }
    let mut out = first.to_pstr().into_vec();
    let mut rats = rat.take().map(PStr::into_vec);
    while count > 1 {
        count -= 1;
        p += len as usize;
        let Some((v, r)) = read_one(d, p, format) else { break };
        out.push(b' ');
        out.extend_from_slice(&v.to_pstr());
        if let (Some(all), Some(r)) = (&mut rats, r) {
            all.push(b' ');
            all.extend_from_slice(&r);
        }
    }
    (Sv::from(out), rats.map(PStr::from))
}

/// `ReadValue` in list context.
pub fn read_values(d: &[u8], offset: i64, format: impl AsRef<[u8]>, count: Option<i64>, size: Option<i64>) -> Vec<Sv> {
    let format = format.as_ref();
    let (len, count) = match value_count(d, offset, format, count, size) {
        Ok(x) => x,
        Err(v) => return vec![v],
    };
    if read_one(d, 0, format).is_none() {
        return vec![read_value(d, offset, format, Some(count), size)];
    }
    let p = offset.max(0) as usize;
    (0..count as usize).filter_map(|i| read_one(d, p + i * len as usize, format)).map(|x| x.0).collect()
}

/// Size of one item and number of items; or the value to return if there are none.
fn value_count(
    d: &[u8],
    offset: i64,
    format: &[u8],
    count: Option<i64>,
    size: Option<i64>,
) -> Result<(i64, i64), Sv> {
    let mut len = format_size(format);
    if len == 0 {
        warn(format!("Unknown format {}", String::from_utf8_lossy(format)));
        len = 1;
    }
    let size = size.unwrap_or(d.len() as i64 - offset);
    let mut count = match count {
        Some(0) => return Err(Sv::Str(PStr::EMPTY)),
        None if size < len => return Err(Sv::Str(PStr::EMPTY)),
        None => size / len,
        Some(n) => n,
    };
    // make sure entry is inside data
    if len.saturating_mul(count) > size {
        count = size / len; // shorten count if necessary
        if count < 1 {
            return Err(Sv::Undef); // return undefined if no data
        }
    }
    Ok((len, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_and_order() {
        let d = [0x12, 0x34, 0x56, 0x78, 0xff, 0xff, 0xff, 0xfe];
        set_order(Order::Big);
        assert_eq!(get16u(&d, 0), 0x1234);
        assert_eq!(get32s(&d, 4), -2);
        assert_eq!(get16u_rev(&d, 0), 0x3412);
        assert_eq!(get32u(&d, 6), 0);
        assert!(set_byte_order("LittleEndian"));
        assert_eq!(get16u(&d, 0), 0x3412);
        assert_eq!(set32(1), [1, 0, 0, 0]);
        assert!(!set_byte_order("xx"));
        set_order(Order::Big);
    }

    #[test]
    fn values() {
        set_order(Order::Big);
        let d = [0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 5, 0, 0, 0, 0];
        let (v, r) = read_value_rat(&d, 0, "rational64u", None, None);
        assert_eq!(v.to_text(), "0.3333333333 inf");
        assert_eq!(r.unwrap(), "1/3 5/0");
        assert_eq!(read_value(b"abc\0def", 0, "string", None, None).to_text(), "abc");
        assert_eq!(read_value(&d, 0, "int16u", Some(3), None).to_text(), "0 1 0");
        assert!(read_value(&d, 14, "int32u", Some(1), None).is_undef());
        assert_eq!(read_value(&d, 0, "int16u", Some(0), None).to_text(), "");
        assert_eq!(read_values(&d, 0, "int32u", None, None).len(), 4);
        assert_eq!(round_float(0.000123456789, 3), "0.000123");
        assert_eq!(round_float(1.0 / 65536.0, 7), "1.525879e-05");
    }
}
