// SPDX-License-Identifier: GPL-3.0-or-later
//! Mathematical functions of the C library that Rust doesn't have.

use std::ffi::{c_char, c_int, CString};

mod c {
    use super::{c_char, c_int};

    #[rustfmt::skip]
    unsafe extern "C" {
        pub safe fn acosh(x: f64) -> f64;
        pub safe fn asinh(x: f64) -> f64;
        pub safe fn atanh(x: f64) -> f64;
        pub safe fn erf(x: f64) -> f64;
        pub safe fn erfc(x: f64) -> f64;
        pub safe fn exp2(x: f64) -> f64;
        #[cfg_attr(windows, link_name = "_j0")]
        pub safe fn j0(x: f64) -> f64;
        #[cfg_attr(windows, link_name = "_j1")]
        pub safe fn j1(x: f64) -> f64;
        #[cfg_attr(windows, link_name = "_jn")]
        pub safe fn jn(n: c_int, x: f64) -> f64;
        pub safe fn lgamma(x: f64) -> f64;
        pub safe fn logb(x: f64) -> f64;
        pub safe fn nextafter(x: f64, y: f64) -> f64;
        pub safe fn remainder(x: f64, y: f64) -> f64;
        pub fn remquo(x: f64, y: f64, quotient: *mut c_int) -> f64;
        pub safe fn scalbn(x: f64, n: c_int) -> f64;
        pub fn strtod(s: *const c_char, end: *mut *mut c_char) -> f64;
        pub safe fn tgamma(x: f64) -> f64;
        #[cfg_attr(windows, link_name = "_y0")]
        pub safe fn y0(x: f64) -> f64;
        #[cfg_attr(windows, link_name = "_y1")]
        pub safe fn y1(x: f64) -> f64;
        #[cfg_attr(windows, link_name = "_yn")]
        pub safe fn yn(n: c_int, x: f64) -> f64;
        pub safe fn fegetround() -> c_int;
        pub safe fn fesetround(mode: c_int) -> c_int;
    }
}

/// Functions that Rust code can use like its own.
macro_rules! functions {
    ($( $name:ident($($a:ident: $t:ty),*); )*) => {
        $( pub fn $name($($a: $t),*) -> f64 { c::$name($($a),*) } )*
    };
}

functions! {
    acosh(x: f64); asinh(x: f64); atanh(x: f64); erf(x: f64); erfc(x: f64); exp2(x: f64); j0(x: f64); j1(x: f64);
    jn(n: i32, x: f64); lgamma(x: f64); logb(x: f64); nextafter(x: f64, y: f64); remainder(x: f64, y: f64);
    tgamma(x: f64); y0(x: f64); y1(x: f64); yn(n: i32, x: f64);
}

pub fn rounding() -> i64 {
    c::fegetround().into()
}

pub fn set_rounding(mode: i64) -> i64 {
    c::fesetround(mode as c_int).into()
}

pub fn remquo(x: f64, y: f64) -> (f64, i64) {
    let mut quotient = 0;
    // SAFETY: the function writes one integer
    let rest = unsafe { c::remquo(x, y, &mut quotient) };
    (rest, quotient.into())
}

/// `x * 2**n`
pub fn scale(x: f64, n: i64) -> f64 {
    c::scalbn(x, n.clamp(-100_000, 100_000) as c_int)
}

/// The number at the start of a text, and how many characters it has.
pub fn strtod(s: &[u8]) -> (f64, usize) {
    let Ok(text) = CString::new(s) else { return (0.0, 0) };
    let start = text.as_ptr();
    let mut end = std::ptr::null_mut();
    // SAFETY: the text ends with a NUL, and the function sets `end` to a position in it
    unsafe {
        let n = c::strtod(start, &mut end);
        (n, end.cast_const().offset_from(start) as usize)
    }
}

/// A number between 0.5 and 1, and the exponent for 2.
pub fn frexp(x: f64) -> (f64, i64) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let exp = logb(x) as i64 + 1;
    (scale(x, -exp), exp)
}

/// `ilogb`: the exponent of a number, or one of the values `FP_ILOGB0`, `FP_ILOGBNAN` and `INT_MAX`.
pub fn ilogb(x: f64) -> i64 {
    match x {
        0.0 => ILOGB_0,
        x if x.is_nan() => ILOGB_NAN,
        x if x.is_infinite() => i32::MAX.into(),
        x => logb(x) as i64,
    }
}

/// (Only Linux on ARM has other values.)
const IS_USUAL: bool = cfg!(any(target_os = "macos", target_arch = "x86_64"));
const ILOGB_0: i64 = if IS_USUAL { i32::MIN as i64 } else { -(i32::MAX as i64) };
const ILOGB_NAN: i64 = if IS_USUAL { i32::MIN as i64 } else { i32::MAX as i64 };

/// `FP_INFINITE`, `FP_NAN`, `FP_NORMAL`, `FP_SUBNORMAL` and `FP_ZERO`
pub const CLASSES: [(&str, i64); 5] = if cfg!(target_os = "macos") {
    [("FP_INFINITE", 2), ("FP_NAN", 1), ("FP_NORMAL", 4), ("FP_SUBNORMAL", 5), ("FP_ZERO", 3)]
} else if cfg!(windows) {
    [("FP_INFINITE", 1), ("FP_NAN", 2), ("FP_NORMAL", -1), ("FP_SUBNORMAL", -2), ("FP_ZERO", 0)]
} else {
    [("FP_INFINITE", 1), ("FP_NAN", 0), ("FP_NORMAL", 4), ("FP_SUBNORMAL", 3), ("FP_ZERO", 2)]
};

pub fn classify(x: f64) -> i64 {
    CLASSES[match x.classify() {
        std::num::FpCategory::Infinite => 0,
        std::num::FpCategory::Nan => 1,
        std::num::FpCategory::Normal => 2,
        std::num::FpCategory::Subnormal => 3,
        std::num::FpCategory::Zero => 4,
    }]
    .1
}
