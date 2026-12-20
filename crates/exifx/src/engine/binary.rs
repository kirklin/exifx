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
    /// Byte order of this machine.
    const NATIVE: Order = if cfg!(target_endian = "big") { Order::Big } else { Order::Little };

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
    /// Byte order of signed integers and floating point numbers, see [`init_order`].
    static SIGNED_ORDER: Cell<Order> = const { Cell::new(Order::NATIVE) };
}

/// `GetByteOrder()`
pub fn byte_order() -> Order {
    ORDER.get()
}

/// Set the byte order, returning the previous one.
pub fn set_order(o: Order) -> Order {
    SIGNED_ORDER.set(o);
    ORDER.replace(o)
}

/// Read signed integers and floating point numbers in the current byte order too.
///
/// Until ExifTool sets the byte order for the first time, it reads them in the byte order of
/// the machine, although it is big-endian for unsigned integers. (This makes a difference for
/// `RVA2` in ID3 information and for GoPro data in JPEG files, if these are read before anything
/// else.) Loading the code for writing (`Writer.pl`) sets the byte order too, so the functions
/// from there that are used before or while a file is read call this.
pub fn init_order() {
    thread_local!(static IS_LOADED: Cell<bool> = const { Cell::new(false) });
    if !IS_LOADED.replace(true) {
        super::table::require("Image/ExifTool/Writer.pl");
    }
    set_order(byte_order());
}

/// `SetByteOrder($order)`: false if the order isn't recognized.
///
/// @perl Image::ExifTool::SetByteOrder
pub fn set_byte_order(s: impl AsRef<[u8]>) -> bool {
    match Order::parse(s) {
        Some(o) => {
            set_order(o);
            true
        }
        None => false,
    }
}

/// `ToggleByteOrder()`
pub fn toggle_byte_order() {
    set_order(byte_order().reversed());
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
    ($($(#[$m:meta])* $name:ident $rev:ident $t:ty, $n:literal, $order:ident;)*) => { $(
        $(#[$m])*
        pub fn $name(d: &[u8], pos: impl Pos) -> i64 {
            let b = bytes::<$n>(d, pos);
            (if $order.get() == Order::Big { <$t>::from_be_bytes(b) } else { <$t>::from_le_bytes(b) }) as i64
        }
        #[doc = concat!("Same as [`", stringify!($name), "`] with the opposite byte order.")]
        pub fn $rev(d: &[u8], pos: impl Pos) -> i64 {
            let b = bytes::<$n>(d, pos);
            (if $order.get() == Order::Big { <$t>::from_le_bytes(b) } else { <$t>::from_be_bytes(b) }) as i64
        }
    )* };
}

getters! {
    get16u get16u_rev u16, 2, ORDER;
    get16s get16s_rev i16, 2, SIGNED_ORDER;
    get32u get32u_rev u32, 4, ORDER;
    get32s get32s_rev i32, 4, SIGNED_ORDER;
    /// Values above `i64::MAX` are returned as negative numbers. Use [`get64u_sv`]
    /// for the value of a tag.
    ///
    /// @perl Image::ExifTool::Get64u
    get64u get64u_rev u64, 8, WIDE_ORDER;
    /// @perl Image::ExifTool::Get64s
    get64s get64s_rev i64, 8, WIDE_ORDER;
}

/// Byte order of 64-bit numbers. ExifTool's functions for these are in `Writer.pl`, so the
/// first call has the effect of [`init_order`].
struct WideOrder;
const WIDE_ORDER: WideOrder = WideOrder;

impl WideOrder {
    fn get(&self) -> Order {
        init_order();
        ORDER.get()
    }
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
    f64::from(if SIGNED_ORDER.get() == Order::Big { f32::from_be_bytes(b) } else { f32::from_le_bytes(b) })
}

pub fn get_double(d: &[u8], pos: impl Pos) -> f64 {
    let b = bytes::<8>(d, pos);
    if SIGNED_ORDER.get() == Order::Big { f64::from_be_bytes(b) } else { f64::from_le_bytes(b) }
}

/// `GetExtended`: 80-bit floating point number.
///
/// With little endian byte order, ExifTool looks for the exponent in the wrong place. (There is no
/// file format that uses this.)
///
/// @perl Image::ExifTool::GetExtended
pub fn get_extended(d: &[u8], pos: impl Pos) -> f64 {
    let p = pos.at();
    let (exp, sig) = if byte_order() == Order::Big { (p, p.saturating_add(2)) } else { (p.saturating_add(2), p) };
    let (exp, sig) = (get16u(d, exp), get64u(d, sig));
    let sign = if exp & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = (exp & 0x7fff) - 16383 - 63; // (fractional part is 63 bits)
    sign * (sig as u64 as f64) * 2f64.powf(exp as f64)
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

/// Truncate like Perl's `int`, which has an integer as result, so zero has no sign.
fn int(v: f64) -> f64 {
    v.trunc() + 0.0
}

pub fn get_fixed16s(d: &[u8], pos: impl Pos) -> f64 {
    let v = get16s(d, pos) as f64 / 256.0;
    int(v * 1000.0 + if v < 0.0 { -0.5 } else { 0.5 }) / 1000.0
}
pub fn get_fixed16u(d: &[u8], pos: impl Pos) -> f64 {
    (get16u(d, pos) as f64 / 256.0 * 1000.0 + 0.5).trunc() / 1000.0
}
pub fn get_fixed32s(d: &[u8], pos: impl Pos) -> f64 {
    let v = get32s(d, pos) as f64 / 65536.0;
    int(v * 1e5 + if v > 0.0 { 0.5 } else { -0.5 }) / 1e5
}
pub fn get_fixed32u(d: &[u8], pos: impl Pos) -> f64 {
    (get32u(d, pos) as f64 / 65536.0 * 1e5 + 0.5).trunc() / 1e5
}
/// @perl Image::ExifTool::GetFixed64s
pub fn get_fixed64s(d: &[u8], pos: impl Pos) -> f64 {
    let v = get64s(d, pos) as f64 / 4294967296.0;
    // remove insignificant digits
    int(v * 1e10 + if v > 0.0 { 0.5 } else { -0.5 }) / 1e10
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

/// Formats of numbers (`%readValueProc`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum NumFormat {
    Int8u,
    Int8s,
    Int16u,
    Int16s,
    Int16uRev,
    Int32u,
    Int32s,
    Int32uRev,
    Int64u,
    Int64s,
    Rational32u,
    Rational32s,
    Rational64u,
    Rational64s,
    Fixed16u,
    Fixed16s,
    Fixed32u,
    Fixed32s,
    Fixed64s,
    Float,
    Double,
    Extended,
}

impl NumFormat {
    fn new(format: &[u8]) -> Option<NumFormat> {
        Some(match format {
            b"int8u" => NumFormat::Int8u,
            b"int8s" => NumFormat::Int8s,
            b"int16u" => NumFormat::Int16u,
            b"int16s" => NumFormat::Int16s,
            b"int16uRev" => NumFormat::Int16uRev,
            b"int32u" | b"ifd" => NumFormat::Int32u,
            b"int32s" => NumFormat::Int32s,
            b"int32uRev" => NumFormat::Int32uRev,
            b"int64u" | b"ifd64" => NumFormat::Int64u,
            b"int64s" => NumFormat::Int64s,
            b"rational32u" => NumFormat::Rational32u,
            b"rational32s" => NumFormat::Rational32s,
            b"rational64u" => NumFormat::Rational64u,
            b"rational64s" => NumFormat::Rational64s,
            b"fixed16u" => NumFormat::Fixed16u,
            b"fixed16s" => NumFormat::Fixed16s,
            b"fixed32u" => NumFormat::Fixed32u,
            b"fixed32s" => NumFormat::Fixed32s,
            b"fixed64s" => NumFormat::Fixed64s,
            b"float" => NumFormat::Float,
            b"double" => NumFormat::Double,
            b"extended" => NumFormat::Extended,
            _ => return None,
        })
    }

    /// Read one number. For a rational number, its fraction is also returned.
    fn read(self, d: &[u8], p: usize) -> (Sv, Option<PStr>) {
        let ratio = |get: fn(&[u8], usize) -> i64, size, sig| {
            let (v, r) = rational(get(d, p), get(d, p.saturating_add(size)), sig);
            (v, Some(r))
        };
        let v = match self {
            NumFormat::Int8u => Sv::Int(get8u(d, p)),
            NumFormat::Int8s => Sv::Int(get8s(d, p)),
            NumFormat::Int16u => Sv::Int(get16u(d, p)),
            NumFormat::Int16s => Sv::Int(get16s(d, p)),
            NumFormat::Int16uRev => Sv::Int(get16u_rev(d, p)),
            NumFormat::Int32u => Sv::Int(get32u(d, p)),
            NumFormat::Int32s => Sv::Int(get32s(d, p)),
            NumFormat::Int32uRev => Sv::Int(get32u_rev(d, p)),
            NumFormat::Int64u => get64u_sv(d, p),
            NumFormat::Int64s => Sv::Int(get64s(d, p)),
            NumFormat::Rational32u => return ratio(get16u, 2, 7),
            NumFormat::Rational32s => return ratio(get16s, 2, 7),
            NumFormat::Rational64u => return ratio(get32u, 4, 10),
            NumFormat::Rational64s => return ratio(get32s, 4, 10),
            NumFormat::Fixed16u => Sv::Num(get_fixed16u(d, p)),
            NumFormat::Fixed16s => Sv::Num(get_fixed16s(d, p)),
            NumFormat::Fixed32u => Sv::Num(get_fixed32u(d, p)),
            NumFormat::Fixed32s => Sv::Num(get_fixed32s(d, p)),
            NumFormat::Fixed64s => Sv::Num(get_fixed64s(d, p)),
            NumFormat::Float => Sv::Num(get_float(d, p)),
            NumFormat::Double => Sv::Num(get_double(d, p)),
            NumFormat::Extended => Sv::Num(get_extended(d, p)),
        };
        (v, None)
    }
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
pub fn read_value_rat(
    d: &[u8],
    offset: i64,
    format: impl AsRef<[u8]>,
    count: Option<i64>,
    size: Option<i64>,
) -> ValueRat {
    read_value_count(d, offset, format.as_ref(), count.map(|n| n as f64), size)
}

/// Same as [`read_value_rat`] for a count that may have a fraction, which is the result of
/// expressions such as "$size/2" in some tag tables. An incomplete item is read as well if
/// the data continues after `size`.
///
/// @perl Image::ExifTool::ReadValue
pub(crate) fn read_value_count(
    d: &[u8],
    offset: i64,
    format: &[u8],
    count: Option<f64>,
    size: Option<i64>,
) -> ValueRat {
    let items = match items(d, offset, format, count, size) {
        Ok(x) => x,
        Err(v) => return (v, None),
    };
    let mut nums = match items {
        Items::Numbers(n) => n,
        Items::Bytes(b) => return (Sv::from(b), None),
    };
    let Some((first, mut rats)) = nums.next() else { return (Sv::Undef, None) };
    let Some(second) = nums.next() else { return (first, rats) };
    // join several numbers with spaces
    // (the count may be far too large in a damaged file, so don't reserve memory for all of them)
    let left = nums.left.min(d.len() / nums.len.max(1));
    let mut out = Vec::with_capacity(4 * left.max(4));
    first.append_to(&mut out);
    let mut all = rats.take().map(PStr::into_vec);
    for (v, r) in std::iter::once(second).chain(nums) {
        out.push(b' ');
        v.append_to(&mut out);
        if let (Some(all), Some(r)) = (&mut all, r) {
            all.push(b' ');
            all.extend_from_slice(&r);
        }
    }
    (Sv::from(out), all.map(PStr::from))
}

/// `ReadValue` in list context.
pub fn read_values(d: &[u8], offset: i64, format: impl AsRef<[u8]>, count: Option<i64>, size: Option<i64>) -> Vec<Sv> {
    match items(d, offset, format.as_ref(), count.map(|n| n as f64), size) {
        Ok(Items::Numbers(n)) => n.map(|x| x.0).collect(),
        Ok(Items::Bytes(b)) => vec![Sv::from(b)],
        Err(v) => vec![v],
    }
}

/// What there is to read for `ReadValue`.
enum Items<'a> {
    Numbers(Numbers<'a>),
    Bytes(&'a [u8]),
}

/// Iterator over the numbers in binary data.
struct Numbers<'a> {
    data: &'a [u8],
    pos: usize,
    len: usize,
    left: usize,
    format: NumFormat,
}

impl Iterator for Numbers<'_> {
    type Item = (Sv, Option<PStr>);

    fn next(&mut self) -> Option<Self::Item> {
        let end = self.pos.checked_add(self.len)?;
        if self.left == 0 || end > self.data.len() && !self.is_calculated() {
            return None;
        }
        let v = self.format.read(self.data, self.pos);
        self.left -= 1;
        self.pos = end;
        Some(v)
    }
}

impl Numbers<'_> {
    /// Is there a value for a number with missing bytes? Perl has none for those that are read
    /// with `unpack`, but it uses 0 for undefined parts of values that are calculated. (It stops
    /// with an error if an unsigned part starts after the end of the data.)
    fn is_calculated(&self) -> bool {
        // (not all callers check the size)
        let is_long = self.left > 0x10000;
        match self.format {
            NumFormat::Rational32s | NumFormat::Rational64s => !is_long,
            NumFormat::Fixed16s | NumFormat::Fixed32s => !is_long,
            NumFormat::Rational32u | NumFormat::Rational64u => self.pos + self.len / 2 <= self.data.len(),
            NumFormat::Fixed16u | NumFormat::Fixed32u => self.pos <= self.data.len(),
            _ => false,
        }
    }
}

/// Find the data for `ReadValue`, or the value to return if there isn't any.
fn items<'a>(
    d: &'a [u8],
    offset: i64,
    format: &[u8],
    count: Option<f64>,
    size: Option<i64>,
) -> Result<Items<'a>, Sv> {
    let mut len = format_size(format);
    if len == 0 {
        warn(format!("Unknown format {}", String::from_utf8_lossy(format)));
        len = 1;
    }
    let size = size.unwrap_or_else(|| (d.len() as i64).saturating_sub(offset));
    let mut count = match count {
        Some(0.0) => return Err(Sv::Str(PStr::EMPTY)),
        None if size < len => return Err(Sv::Str(PStr::EMPTY)),
        None => (size / len) as f64,
        Some(n) => n,
    };
    // make sure entry is inside data
    if len as f64 * count > size as f64 {
        if size < len {
            return Err(Sv::Undef); // return undefined if no data
        }
        count = (size / len) as f64; // shorten count if necessary
    }
    Ok(match NumFormat::new(format) {
        Some(format) => Items::Numbers(Numbers {
            data: d,
            pos: offset.at(),
            len: len as usize,
            left: count.max(1.0).ceil() as usize, // (one is read even if count is negative)
            format,
        }),
        None => {
            // handle undef/binary/string (also unsupported unicode/complex)
            let mut v = substr(d, offset, (count * len as f64) as i64);
            // truncate string at null terminator if necessary
            if format == b"string" {
                if let Some(i) = v.iter().position(|&b| b == 0) {
                    v = &v[..i];
                }
            }
            Items::Bytes(v)
        }
    })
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

    /// Until the byte order is set, only unsigned numbers are big-endian.
    #[test]
    fn initial_order() {
        let read = || {
            let d = [1, 2];
            let before = (get16u(&d, 0), get16s(&d, 0));
            init_order();
            (before, get16s(&d, 0))
        };
        let native = i16::from_ne_bytes([1, 2]).into();
        assert_eq!(std::thread::spawn(read).join().unwrap(), ((0x102, native), 0x102));
        // reading a 64-bit number has the same effect
        let read = || (get16s(&[1, 2], 0), get64u(&[0, 0, 0, 0, 0, 0, 1, 2], 0), get16s(&[1, 2], 0));
        assert_eq!(std::thread::spawn(read).join().unwrap(), (native, 0x102, 0x102));
    }

    #[test]
    fn fixed_numbers() {
        set_order(Order::Big);
        // zero is never negative
        for v in [get_fixed16s(&[0; 2], 0), get_fixed32s(&[0; 4], 0), get_fixed64s(&[0; 8], 0)] {
            assert!(v == 0.0 && v.is_sign_positive());
        }
        assert_eq!((get_fixed32s(&[0xff; 4], 0), get_fixed32s(&[0xff, 0xff, 0xff, 0xf0], 0)), (-2e-5, -0.00024));
        assert_eq!((get_fixed16s(&[0xff; 2], 0), get_fixed64s(&[0xff; 8], 0)), (-0.004, -2e-10));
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

    /// Results of `ReadValue` in Perl for unusual sizes and counts ("-" is undef).
    #[test]
    fn counts_and_sizes() {
        set_order(Order::Big);
        let d = [1, 2, 3, 4, 5];
        let read = |f: &str, count: Option<f64>, size: Option<i64>| {
            let v = read_value_count(&d, 0, f.as_bytes(), count, size).0;
            if v.is_undef() { "-".to_string() } else { v.to_text() }
        };
        for (f, count, size, want) in [
            // one more number is read if the count has a fraction, unless the data ends there
            ("int16u", Some(2.5), Some(5), "258 772"),
            ("int16u", Some(1.5), Some(5), "258 772"),
            ("int16u", Some(0.5), Some(5), "258"),
            ("int16s", Some(2.5), Some(5), "258 772"),
            ("int16u", Some(-1.0), Some(5), "258"),
            ("int16u", Some(-1.0), Some(1), "258"),
            ("undef", Some(2.5), Some(5), "\x01\x02"),
            ("undef", Some(-1.0), Some(5), "\x01\x02\x03\x04"),
            ("string", Some(-2.0), Some(5), "\x01\x02\x03"),
            ("unicode", Some(2.5), Some(5), "\x01\x02\x03\x04\x05"),
            ("int32u", None, Some(3), ""),
            ("int32u", None, None, "16909060"),
            ("int32u", Some(2.0), Some(100), "16909060"),
            ("int32u", Some(2.0), Some(3), "-"),
            ("double", Some(1.0), Some(100), "-"),
            ("int16u", Some(0.0), Some(5), ""),
            ("int16u", Some(9.0), Some(4), "258 772"),
        ] {
            assert_eq!(read(f, count, size), want, "{f} {count:?} {size:?}");
        }
        // incomplete numbers
        for (f, count, want) in [
            ("int16u", 3, "258 772"),
            ("int16s", 4, "258 772"),
            ("int8s", 6, "1 2 3 4 5"),
            ("float", 2, "2.38793926059066e-38"),
            ("rational32s", 1, "0.3341969"),
            ("rational32s", 3, "0.3341969 undef undef"),
            ("rational64u", 1, "inf"),
            ("rational64s", 1, "inf"),
            ("fixed32s", 2, "258.01178 0"),
            ("fixed16s", 3, "1.008 3.016 0"),
            ("fixed16u", 3, "1.008 3.016 0"),
        ] {
            assert_eq!(read(f, Some(count as f64), Some(100)), want, "{f} {count}");
        }
        assert_eq!(read_value(b"ab\0cd", 0, "utf8", None, None).to_text(), "ab\0cd");
        assert_eq!(read_values(&d, 0, "int16u", Some(9), None).len(), 2);
        assert_eq!(read_values(&d, 0, "undef", None, None).len(), 1);
        assert!(read_value(&d, i64::MAX, "int8u", Some(1), Some(1)).is_undef());
    }

    /// Results of `ReadValue` in Perl for all formats.
    #[test]
    fn number_formats() {
        set_order(Order::Big);
        let ext = |hi: u16, sig: u64| [&hi.to_be_bytes()[..], &sig.to_be_bytes()].concat();
        let one = 1u64 << 63;
        for (f, d, want) in [
            ("int16uRev", vec![b'a', b'b', 0, b'c'], "25185 25344"),
            ("int32uRev", vec![b'a', b'b', 0, b'c'], "1660969569"),
            ("int64u", vec![255; 8], "18446744073709551615"),
            ("int64s", vec![255, 255, 255, 255, 255, 255, 255, 254], "-2"),
            ("fixed64s", vec![255, 255, 255, 255, 255, 255, 255, 254], "-5e-10"),
            ("fixed64s", vec![0; 8], "0"),
            ("float", vec![0x7f, 0xc0, 0, 0, 0xff, 0x80, 0, 0, 0x80, 0, 0, 0], "NaN -Inf 0"),
            ("float", vec![0, 0, 0, 1, 0x40, 0x49, 0x0f, 0xdb], "1.40129846432482e-45 3.14159274101257"),
            ("double", vec![0x40, 0x49, 0x0f, 0xdb, 0, 0, 0, 0], "50.1238708496094"),
            ("extended", ext(0x3fff, one), "1"),
            ("extended", ext(0xbfff, 3 << 62), "-1.5"),
            ("extended", ext(1, one), "0"),
            ("extended", ext(0x7fff, one), "Inf"),
            ("extended", ext(0x3c0e, one), "1.8227805048891e-304"),
            ("extended", ext(0x43fe, u64::MAX), "Inf"),
            ("fixed16s", vec![255, 255], "-0.004"),
            ("fixed32s", vec![255; 4], "-2e-05"),
            ("fixed32s", vec![0; 4], "0"),
            ("fixed32u", vec![0, 1, 0x80, 0], "1.5"),
            ("rational32s", vec![0, 2, 0, 3, 255, 255, 255, 254, 0, 0, 0, 3], "0.6666667 0.5 0"),
            ("rational32u", vec![0, 2, 0, 3, 255, 255, 255, 254, 0, 0, 0, 3], "0.6666667 1.000015 0"),
        ] {
            assert_eq!(read_value(&d, 0, f, None, None).to_text(), want, "{f} {d:?}");
        }
        let (v, r) = read_value_rat(&[0, 0, 0, 2, 0, 0, 0, 3, 255, 255, 255, 254, 0, 0, 0, 3], 0, "rational64s", None, None);
        assert_eq!((v.to_text(), r.unwrap()), ("0.6666666667 -0.6666666667".into(), "2/3 -2/3".into()));
    }
}
