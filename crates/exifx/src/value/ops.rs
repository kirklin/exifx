// SPDX-License-Identifier: GPL-3.0-or-later
//! Operators for values.
//!
//! Whole numbers stay exact as long as they fit into 64 bits, and everything else is a floating point number. A division
//! gives a whole number if there is no remainder. Bit operators work on whole numbers, or on the bytes of two texts.

use super::Value;
use super::warnings::{check_number, fail, warn_undefined};
use crate::value::num;
use std::cmp::Ordering;
use std::ops::{Add, AddAssign, BitAnd, BitOr, BitXor, Div, Mul, Neg, Not, Rem, Shl, Shr, Sub, SubAssign};

/// What can be an operand: values and constant numbers.
pub trait Operand {
    fn with<R>(&self, f: impl FnOnce(&Value) -> R) -> R;
}

impl Operand for i64 {
    #[inline]
    fn with<R>(&self, f: impl FnOnce(&Value) -> R) -> R {
        f(&Value::Int(*self))
    }
}

impl Operand for f64 {
    #[inline]
    fn with<R>(&self, f: impl FnOnce(&Value) -> R) -> R {
        f(&Value::Num(*self))
    }
}

impl Operand for Value {
    #[inline]
    fn with<R>(&self, f: impl FnOnce(&Value) -> R) -> R {
        f(self)
    }
}

impl<T: Operand> Operand for &T {
    #[inline]
    fn with<R>(&self, f: impl FnOnce(&Value) -> R) -> R {
        (**self).with(f)
    }
}

/// Warn about operands that aren't numbers: first the right one, then the left one. If the right one isn't a whole
/// number, the left one may be "inf" or "nan" with something after it.
fn check(x: &Value, y: &Value, op: &str) {
    if let (Value::Int(_), Value::Int(_)) = (x, y) {
        return;
    }
    check_number(y, op);
    check_left(x, num::is_integer(y), op);
}

fn check_left(x: &Value, needs_integer: bool, op: &str) {
    if needs_integer || !matches!(x, Value::Str(s) if num::looks_like_float(s)) {
        check_number(x, op);
    }
}

fn add(x: &Value, y: &Value) -> Value {
    check(x, y, "addition (+)");
    num::add(x, y)
}

fn sub(x: &Value, y: &Value) -> Value {
    check(x, y, "subtraction (-)");
    num::sub(x, y)
}

fn mul(x: &Value, y: &Value) -> Value {
    check(x, y, "multiplication (*)");
    num::mul(x, y)
}

fn div(x: &Value, y: &Value) -> Value {
    check(x, y, "division (/)");
    num::div(x, y).unwrap_or_else(|| fail("Illegal division by zero"))
}

fn rem(x: &Value, y: &Value) -> Value {
    const OP: &str = "modulus (%)";
    check_number(y, OP);
    check_left(x, num::is_integer(y) || y.to_num().abs() < 2f64.powi(64), OP);
    num::rem(x, y).unwrap_or_else(|| fail("Illegal modulus zero"))
}

/// `x` to the power of `y`.
pub fn pow(x: impl Operand, y: impl Operand) -> Value {
    x.with(|x| {
        y.with(|y| {
            check(x, y, "exponentiation (**)");
            num::pow(x, y)
        })
    })
}

/// The operand of a bit operator.
fn bits(v: &Value) -> Value {
    match v {
        Value::Int(_) | Value::Num(_) => v.clone(),
        Value::Str(s) if num::special_text(s).is_some() => num::special_bits(s),
        v => v.numify(),
    }
}

fn bit_operator(symbol: u8, x: &Value, y: &Value) -> Value {
    let op = match symbol {
        b'&' => "bitwise and (&)",
        b'|' => "bitwise or (|)",
        _ => "bitwise xor (^)",
    };
    let is_number = |v: &Value| matches!(v, Value::Int(_) | Value::Num(_) | Value::Uint(_));
    if !is_number(x) && !is_number(y) {
        for v in [x, y].into_iter().filter(|v| v.is_undef()) {
            warn_undefined(v, op);
        }
        return num::bitop(symbol, x, y);
    }
    check_number(y, op);
    check_number(x, op);
    num::bitop(symbol, &bits(x), &bits(y))
}

fn bit_and(x: &Value, y: &Value) -> Value {
    bit_operator(b'&', x, y)
}

fn bit_or(x: &Value, y: &Value) -> Value {
    bit_operator(b'|', x, y)
}

fn bit_xor(x: &Value, y: &Value) -> Value {
    bit_operator(b'^', x, y)
}

fn shift_left(x: &Value, y: &Value) -> Value {
    const OP: &str = "left bitshift (<<)";
    check_number(y, OP);
    check_number(x, OP);
    num::shl(&bits(x), &bits(y))
}

fn shift_right(x: &Value, y: &Value) -> Value {
    const OP: &str = "right bitshift (>>)";
    check_number(y, OP);
    check_number(x, OP);
    num::shr(&bits(x), &bits(y))
}

macro_rules! operators {
    ($($trait:ident $method:ident = $f:ident;)*) => { $(
        impl<T: Operand> $trait<T> for &Value {
            type Output = Value;
            #[inline]
            fn $method(self, other: T) -> Value {
                other.with(|other| $f(self, other))
            }
        }

        impl<T: Operand> $trait<T> for Value {
            type Output = Value;
            #[inline]
            fn $method(self, other: T) -> Value {
                other.with(|other| $f(&self, other))
            }
        }

        operators!($trait $method = $f, i64, Value);
        operators!($trait $method = $f, i64, &Value);
        operators!($trait $method = $f, f64, Value);
        operators!($trait $method = $f, f64, &Value);
    )* };
    ($trait:ident $method:ident = $f:ident, $left:ty, $right:ty) => {
        impl $trait<$right> for $left {
            type Output = Value;
            #[inline]
            fn $method(self, other: $right) -> Value {
                self.with(|this| other.with(|other| $f(this, other)))
            }
        }
    };
}

operators! {
    Add add = add;
    Sub sub = sub;
    Mul mul = mul;
    Div div = div;
    Rem rem = rem;
    BitAnd bitand = bit_and;
    BitOr bitor = bit_or;
    BitXor bitxor = bit_xor;
    Shl shl = shift_left;
    Shr shr = shift_right;
}

/// A missing value can be changed without a warning: it is 0.
impl<T: Operand> AddAssign<T> for Value {
    fn add_assign(&mut self, other: T) {
        *self = if self.is_undef() { 0 + &other.with(Value::clone) } else { &*self + other };
    }
}

impl<T: Operand> SubAssign<T> for Value {
    fn sub_assign(&mut self, other: T) {
        *self = if self.is_undef() { 0 - &other.with(Value::clone) } else { &*self - other };
    }
}

impl Neg for &Value {
    type Output = Value;

    /// A text that starts with a letter gets a sign: `-"abc"` is "-abc".
    fn neg(self) -> Value {
        if !matches!(self, Value::Str(s) if s.first().is_some_and(|c| c.is_ascii_alphabetic() || b"_-+".contains(c))) {
            check_number(self, "negation (-)");
        }
        num::neg(self)
    }
}

impl Neg for Value {
    type Output = Value;

    fn neg(self) -> Value {
        -&self
    }
}

/// All bits are inverted.
impl Not for &Value {
    type Output = Value;

    fn not(self) -> Value {
        if self.is_undef() {
            warn_undefined(self, "1's complement (~)");
        }
        num::bitnot(self)
    }
}

impl Not for Value {
    type Output = Value;

    fn not(self) -> Value {
        !&self
    }
}

// ---- comparison ----------------------------------------------------------------------------------

macro_rules! number_comparison {
    ($($(#[$doc:meta])* $name:ident $op:literal $test:expr;)*) => { $(
        $(#[$doc])*
        pub fn $name(x: impl Operand, y: impl Operand) -> bool {
            // (the order is unknown if one of the numbers is "nan")
            let test: fn(Option<Ordering>) -> bool = $test;
            x.with(|x| y.with(|y| {
                check(x, y, $op);
                test(num::cmp(x, y))
            }))
        }
    )* };
}

number_comparison! {
    /// Are two numbers equal?
    num_eq "numeric eq (==)" |o| o == Some(Ordering::Equal);
    /// Are two numbers different?
    num_ne "numeric ne (!=)" |o| o != Some(Ordering::Equal);
    /// Is the first number less than the second?
    num_lt "numeric lt (<)" |o| o.is_some_and(Ordering::is_lt);
    /// Is the first number greater than the second?
    num_gt "numeric gt (>)" |o| o.is_some_and(Ordering::is_gt);
    /// Is the first number not greater than the second?
    num_le "numeric le (<=)" |o| o.is_some_and(Ordering::is_le);
    /// Is the first number not less than the second?
    num_ge "numeric ge (>=)" |o| o.is_some_and(Ordering::is_ge);
}

macro_rules! text_comparison {
    ($($(#[$doc:meta])* $name:ident $op:literal $test:path;)*) => { $(
        $(#[$doc])*
        pub fn $name(x: impl super::Text, y: impl super::Text) -> bool {
            let (x, y) = (x.text($op), y.text($op));
            $test(x[..].cmp(&y[..]))
        }
    )* };
}

text_comparison! {
    /// Are two texts equal?
    text_eq "string eq" Ordering::is_eq;
    /// Are two texts different?
    text_ne "string ne" Ordering::is_ne;
    /// Is the first text before the second one?
    text_lt "string lt" Ordering::is_lt;
    /// Is the first text after the second one?
    text_gt "string gt" Ordering::is_gt;
    /// Is the first text before the second one, or the same?
    text_le "string le" Ordering::is_le;
    /// Is the first text after the second one, or the same?
    text_ge "string ge" Ordering::is_ge;
}

macro_rules! compare_with_number {
    ($($value:ty, $number:ty;)*) => { $(
        impl PartialEq<$number> for $value {
            fn eq(&self, other: &$number) -> bool {
                num_eq(self, *other)
            }

            #[expect(clippy::partialeq_ne_impl, reason = "the warnings are different, and \"nan\" isn't equal to itself")]
            fn ne(&self, other: &$number) -> bool {
                num_ne(self, *other)
            }
        }

        impl PartialOrd<$number> for $value {
            fn partial_cmp(&self, other: &$number) -> Option<Ordering> {
                self.with(|this| other.with(|other| num::cmp(this, other)))
            }

            fn lt(&self, other: &$number) -> bool {
                num_lt(self, *other)
            }

            fn gt(&self, other: &$number) -> bool {
                num_gt(self, *other)
            }

            fn le(&self, other: &$number) -> bool {
                num_le(self, *other)
            }

            fn ge(&self, other: &$number) -> bool {
                num_ge(self, *other)
            }
        }
    )* };
}

compare_with_number! {
    Value, i64;
    Value, f64;
    &Value, i64;
    &Value, f64;
}

macro_rules! compare_with_text {
    ($($text:ty),*) => { $(
        /// (this is for references to values as well)
        impl PartialEq<$text> for Value {
            fn eq(&self, other: &$text) -> bool {
                text_eq(self, other)
            }

            #[expect(clippy::partialeq_ne_impl, reason = "the warnings are different")]
            fn ne(&self, other: &$text) -> bool {
                text_ne(self, other)
            }
        }
    )* };
}
compare_with_text!(str, &str);

/// Texts that aren't UTF-8
impl<const N: usize> PartialEq<&[u8; N]> for Value {
    fn eq(&self, other: &&[u8; N]) -> bool {
        text_eq(self, other)
    }

    #[expect(clippy::partialeq_ne_impl, reason = "the warnings are different")]
    fn ne(&self, other: &&[u8; N]) -> bool {
        text_ne(self, other)
    }
}

impl<const N: usize> PartialEq<[u8; N]> for Value {
    fn eq(&self, other: &[u8; N]) -> bool {
        text_eq(self, other)
    }

    #[expect(clippy::partialeq_ne_impl, reason = "the warnings are different")]
    fn ne(&self, other: &[u8; N]) -> bool {
        text_ne(self, other)
    }
}
