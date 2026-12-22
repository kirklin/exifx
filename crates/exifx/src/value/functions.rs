// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for formulas.

use super::{missing, Argument, Operand, Str, Text, Value, Values};
use super::text::float_for;
use super::warnings::{check_number, fail, own, warn, warn_undefined};
use crate::engine::convert;
use crate::engine::binary::{self, Order};
use crate::value::{num, pack as packing, string};
use crate::write::values::number_bytes;
use std::borrow::Cow;

// ---- conditions ----------------------------------------------------------------------------------

/// The value if a condition is true, and otherwise an undefined one, which means that the tag doesn't exist.
pub fn when(condition: bool, v: impl Into<Value>) -> Value {
    if condition { v.into() } else { Value::Undef }
}

/// The value unless a condition is true.
pub fn unless(condition: bool, v: impl Into<Value>) -> Value {
    when(!condition, v)
}

/// Binary data, which is only shown if it is asked for.
pub fn binary(v: impl Into<Value>) -> Value {
    Value::new_ref(v.into())
}

/// Is this a number? A comma may be used as the decimal point.
pub fn is_float(v: &Value) -> bool {
    convert::is_float(&mut v.clone())
}

/// The value if it is a number. A comma used as the decimal point is changed to a period.
pub fn float(v: &Value) -> Option<Value> {
    let mut v = v.clone();
    convert::is_float(&mut v).then_some(v)
}

/// Is this a whole number?
pub fn is_int(v: &Value) -> bool {
    if v.is_undef() {
        warn_undefined(missing("$_[0]"), "pattern match (m//)");
    }
    matches!(v, Value::Int(_) | Value::Uint(_)) || convert::is_int(&v.to_str())
}

/// The first number in a text.
pub fn to_float(v: &Value) -> Value {
    convert::to_float(v)
}

// ---- numbers -------------------------------------------------------------------------------------

/// The number without its decimals.
pub fn int(v: impl Operand) -> Value {
    v.with(|v| {
        check_number(v, "int");
        num::int(v)
    })
}

/// The number without its sign.
pub fn abs(v: impl Operand) -> Value {
    v.with(|v| {
        check_number(v, "abs");
        num::abs(v)
    })
}

/// *e* to the power of a number.
pub fn exp(v: impl Operand) -> Value {
    v.with(|v| float_for(v, "exp").exp().into())
}

/// The natural logarithm.
pub fn ln(v: impl Operand) -> Value {
    match v.with(|v| float_for(v, "log")) {
        n if n <= 0.0 => fail(format!("Can't take log of {}", num::fmt_g(n, 6, false, false))),
        n => n.ln().into(),
    }
}

/// The square root.
pub fn sqrt(v: impl Operand) -> Value {
    match v.with(|v| float_for(v, "sqrt")) {
        n if n < 0.0 => fail(format!("Can't take sqrt of {}", num::fmt_g(n, 6, false, false))),
        n => n.sqrt().into(),
    }
}

/// The sine of an angle in radians.
pub fn sin(v: impl Operand) -> Value {
    v.with(|v| float_for(v, "sin").sin().into())
}

/// The cosine of an angle in radians.
pub fn cos(v: impl Operand) -> Value {
    v.with(|v| float_for(v, "cos").cos().into())
}

/// The angle in radians of the point (x, y).
pub fn atan2(y: impl Operand, x: impl Operand) -> Value {
    y.with(|y| {
        x.with(|x| {
            let x = float_for(x, "atan2");
            float_for(y, "atan2").atan2(x).into()
        })
    })
}

/// The number of a hexadecimal text.
pub fn hex(v: impl Text) -> Value {
    num::hex(&v.text("hex"))
}

/// The number of an octal text, or of a hexadecimal one that starts with "0x".
pub fn oct(v: impl Text) -> Value {
    num::oct(&v.text("oct"))
}

/// The byte with this number as a text.
pub fn chr(v: impl Operand) -> Value {
    v.with(|v| {
        if let Some(n) = num::special(v) {
            return fail(format!("Cannot chr {}", num::fmt_num(n)));
        }
        check_number(v, "chr");
        match num::to_iv(v) {
            n @ 0..=0xff => vec![n as u8].into(),
            n if n < 0 => {
                warn(format!("Invalid negative number ({}) in chr", v.to_text()));
                Str::utf8("\u{fffd}").into()
            }
            n => Str::from_chars([n as u64]).into(),
        }
    })
}

/// The names of the bits that are set, or their numbers if there are no names. The value has a list of numbers with
/// `size` bits.
pub fn bits(v: &Value, names: &[(i64, &str)], size: i64) -> Value {
    convert::decode_bits_with(v, |bit| names.iter().find(|n| n.0 == bit).map(|n| n.1.into()), names.is_empty(), size).into()
}

// ---- texts for numbers ---------------------------------------------------------------------------

/// "0.50 s", "1:02:03" or "2 days 1:02:03" for a number of seconds.
pub fn duration(v: impl Operand) -> Value {
    v.with(convert::convert_duration)
}

/// "128 kbps" for a number of bits per second.
pub fn bitrate(v: impl Operand) -> Value {
    v.with(convert::convert_bitrate)
}

/// "12 kB" for a number of bytes.
pub fn file_size(v: impl Operand) -> Value {
    v.with(|v| convert::convert_file_size(v, false).into())
}

/// "+01:00" for a number of minutes.
pub fn time_zone(v: impl Operand) -> Value {
    v.with(|v| convert::time_zone_string(v).into())
}

/// "5 seconds" or "2.5 minutes" for a number of ticks with this number of seconds.
pub fn time_span(v: &Value, tick: Option<f64>) -> Value {
    convert::convert_time_span(v, tick)
}

/// The bytes of a text as hexadecimal numbers.
pub fn hex_text(v: &Value) -> Value {
    if v.is_undef() {
        warn_undefined(missing("$val"), "unpack");
    }
    convert::print_hex(&v.to_str()).into()
}

/// The date and time for a number of seconds since 1970, in the time zone of the computer if `local` is set.
pub fn unix_time(v: impl Operand, local: bool) -> Value {
    v.with(|v| convert::convert_unix_time(v, local, None).into())
}

/// The same with this number of decimals for the seconds. If it is negative, zeros at the end are removed.
pub fn unix_time_digits(v: impl Operand, local: bool, digits: i64) -> Value {
    v.with(|v| convert::convert_unix_time(v, local, Some(digits)).into())
}

/// The number of seconds since 1970 for a date and time.
pub fn get_unix_time(v: &Value, local: bool) -> Value {
    if v.is_undef() {
        warn_undefined(missing("$timeStr"), "string eq");
        warn_undefined(missing("$timeStr"), "pattern match (m//)");
        return Value::Undef;
    }
    convert::try_get_unix_time(&v.to_str(), local.into()).map_or_else(fail, Option::unwrap_or_default)
}

// ---- binary data ---------------------------------------------------------------------------------

/// The byte order of the data that is being read: "II" (little endian) or "MM".
pub fn byte_order() -> &'static str {
    binary::byte_order().name()
}

/// Change to the other byte order.
pub fn toggle_byte_order() {
    binary::toggle_byte_order();
}

/// Change the byte order. False if this isn't one.
pub fn set_byte_order(order: impl Text) -> bool {
    binary::set_byte_order(&order.text("pattern match (m//)")[..])
}

/// A number in binary data. It is an error if it starts after the end, and it is undefined if it isn't complete.
fn unpacked<T: Into<Value>>(data: &Value, pos: i64, size: usize, get: impl Fn(&[u8], usize) -> T) -> Value {
    let data = data.data();
    match usize::try_from(pos) {
        Err(_) => fail("Invalid type '-' in unpack"),
        Ok(p) if p > data.len() => fail("'x' outside of string in unpack"),
        Ok(p) if p + size > data.len() => Value::Undef,
        Ok(p) => get(&data, p).into(),
    }
}

/// The same with a warning if it starts after the end.
fn from_part<T: Into<Value>>(data: &Value, pos: i64, size: usize, get: impl Fn(&[u8], usize) -> T) -> Value {
    let data = data.data();
    let pos = if pos < 0 { pos + data.len() as i64 } else { pos };
    match usize::try_from(pos) {
        Ok(p) if p + size <= data.len() => get(&data, p).into(),
        Ok(p) if p <= data.len() => Value::Undef,
        _ => {
            warn("substr outside of string\n");
            Value::Undef
        }
    }
}

/// The same for numbers that are read byte by byte if their byte order isn't that of the computer. There is a warning
/// for each missing byte then.
fn by_bytes<T: Into<Value>>(data: &Value, pos: i64, size: usize, get: impl Fn(&[u8], usize) -> T) -> Value {
    if (binary::byte_order() == Order::Little) == cfg!(target_endian = "little") {
        return from_part(data, pos, size, get);
    }
    let data = data.data();
    let mut bytes = Vec::with_capacity(size);
    for i in (0..size as i64).rev() {
        match string::clip(data.len(), pos.saturating_add(i), Some(1)) {
            Some((a, b)) => bytes.extend_from_slice(&data[a..b]),
            None => {
                warn("substr outside of string\n");
                warn_undefined(&Value::Undef, "concatenation (.) or string");
            }
        }
    }
    bytes.reverse();
    if bytes.len() < size { Value::Undef } else { get(&bytes, 0).into() }
}

/// An 8-bit number at a position in binary data.
pub fn get8u(data: &Value, pos: i64) -> Value {
    unpacked(data, pos, 1, binary::get8u)
}

/// A 16-bit number.
pub fn get16u(data: &Value, pos: i64) -> Value {
    unpacked(data, pos, 2, binary::get16u)
}

/// A 16-bit number with a sign.
pub fn get16s(data: &Value, pos: i64) -> Value {
    by_bytes(data, pos, 2, binary::get16s)
}

/// A 32-bit number.
pub fn get32u(data: &Value, pos: i64) -> Value {
    unpacked(data, pos, 4, binary::get32u)
}

/// A 32-bit number with a sign.
pub fn get32s(data: &Value, pos: i64) -> Value {
    by_bytes(data, pos, 4, binary::get32s)
}

/// A floating point number with 32 bits.
pub fn get_float(data: &Value, pos: i64) -> Value {
    by_bytes(data, pos, 4, binary::get_float)
}

/// A floating point number with 64 bits.
pub fn get_double(data: &Value, pos: i64) -> Value {
    from_part(data, pos, 8, binary::get_double)
}

/// A number with 16 bits for its decimals.
pub fn get_fixed32s(data: &Value, pos: i64) -> Value {
    from_part(data, pos, 4, binary::get_fixed32s)
}

/// The quotient of two 32-bit numbers.
pub fn get_rational64u(data: &Value, pos: i64) -> Value {
    unpacked(data, pos, 8, binary::get_rational64u)
}

macro_rules! setters {
    ($($(#[$doc:meta])* $name:ident $format:literal;)*) => { $(
        $(#[$doc])*
        pub fn $name(v: impl Operand) -> Value {
            v.with(|v| number_bytes(v, $format).map_or_else(fail, Value::from))
        }
    )* };
}

setters! {
    /// The bytes of an 8-bit number.
    set8u "int8u";
    /// The bytes of a 16-bit number.
    set16u "int16u";
    /// The bytes of a 16-bit number with a sign.
    set16s "int16s";
    /// The bytes of a 32-bit number.
    set32u "int32u";
    /// The bytes of a quotient of two 32-bit numbers.
    set_rational64u "rational64u";
    /// The bytes of a number with 16 bits for its decimals.
    set_fixed32s "fixed32s";
}

/// The values of binary data. The template says how they are stored: `unpack("x2nN", v)` skips two bytes, and then
/// there are a 16-bit and a 32-bit number in big-endian byte order.
pub fn unpack(template: impl Text, data: impl Text) -> Values {
    let (template, data) = (template.text("unpack"), data.text("unpack"));
    packing::try_unpack(&template[..], &data).map_or_else(
        |error| {
            fail(error);
            Values::default()
        },
        Values::from,
    )
}

/// The first value of binary data, see [`unpack`].
pub fn unpack1(template: impl Text, data: impl Text) -> Value {
    let (template, data) = (template.text("unpack"), data.text("unpack"));
    packing::try_unpack1(&template[..], &data).unwrap_or_else(fail)
}

/// All values of the arguments.
fn all<'a>(args: &'a [&'a dyn Argument]) -> Vec<Cow<'static, Value>> {
    let mut values = Vec::with_capacity(args.len());
    for a in args {
        a.for_each(&mut |v| values.push(own(v)));
    }
    values
}

/// See [`pack!`](crate::pack).
pub fn pack_values(template: impl Text, args: &[&dyn Argument]) -> Value {
    let template = template.text("pack");
    let args = all(args);
    let args: Vec<&Value> = args.iter().map(|v| &**v).collect();
    packing::try_pack_refs(&template[..], &args).map_or_else(fail, Value::from)
}

/// See [`sprintf!`](crate::sprintf).
pub fn format_values(format: impl Text, args: &[&dyn Argument]) -> Value {
    let format = format.text("sprintf");
    let args = all(args);
    let args: Vec<&Value> = args.iter().map(|v| &**v).collect();
    crate::value::sprintf::try_sprintf_refs(&format, &args).map_or_else(fail, Value::from)
}

/// See [`list!`](crate::list).
pub fn list_of(args: &[&dyn Argument]) -> Values {
    Values::from_items(all(args))
}

/// The bytes of values, see [`unpack`] for the templates: `pack!("nN", 1, v)`.
#[macro_export]
macro_rules! pack {
    ($template:expr $(, $value:expr)* $(,)?) => {
        $crate::value::pack_values($template, &[ $( &$value ),* ])
    };
}

/// Format values: `sprintf!("%.1f mm", v)`.
#[macro_export]
macro_rules! sprintf {
    ($format:expr $(, $value:expr)* $(,)?) => {
        $crate::value::format_values($format, &[ $( &$value ),* ])
    };
}

/// A list of values, or of all the items if some of them are lists: `list![1, v]`.
#[macro_export]
macro_rules! list {
    ($($value:expr),* $(,)?) => {
        $crate::value::list_of(&[ $( &$value ),* ])
    };
}
