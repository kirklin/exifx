// SPDX-License-Identifier: GPL-3.0-or-later
//! Constants of the modules `POSIX`, `Fcntl` and `Errno`: those of the C library.

use super::{langinfo, posix_constants};
use crate::perl::{system, Sv};

/// The error of a function that gets an argument that it can't use.
pub const EINVAL: i32 = 22;

/// Constants that are the same everywhere.
const COMMON: &[(&str, i64)] = &[
    ("BUFSIZ", 1024), ("CHAR_BIT", 8), ("CHAR_MAX", 127), ("CHAR_MIN", -128), ("CLK_TCK", 100),
    ("CLOCKS_PER_SEC", 1_000_000), ("DBL_DIG", 15), ("DBL_MANT_DIG", 53), ("DBL_MAX_10_EXP", 308),
    ("DBL_MAX_EXP", 1024), ("DBL_MIN_10_EXP", -307), ("DBL_MIN_EXP", -1021), ("EOF", -1), ("EXIT_FAILURE", 1),
    ("EXIT_SUCCESS", 0), ("FLT_DIG", 6), ("FLT_MANT_DIG", 24), ("FLT_MAX_10_EXP", 38), ("FLT_MAX_EXP", 128),
    ("FLT_MIN_10_EXP", -37), ("FLT_MIN_EXP", -125), ("FLT_RADIX", 2), ("FLT_ROUNDS", 1), ("F_OK", 0),
    ("INT_MAX", i32::MAX as i64), ("INT_MIN", i32::MIN as i64), ("LONG_MAX", i64::MAX), ("LONG_MIN", i64::MIN),
    ("NULL", 0), ("RAND_MAX", 2_147_483_647), ("R_OK", 4), ("SCHAR_MAX", 127), ("SCHAR_MIN", -128),
    ("SHRT_MAX", 32767), ("SHRT_MIN", -32768), ("SSIZE_MAX", i64::MAX), ("STDERR_FILENO", 2), ("STDIN_FILENO", 0),
    ("STDOUT_FILENO", 1), ("UCHAR_MAX", 255), ("UINT_MAX", u32::MAX as i64), ("USHRT_MAX", 65535), ("W_OK", 2),
    ("X_OK", 1),
];

/// Values that aren't integers.
const NUMBERS: &[(&str, f64)] = &[
    ("DBL_EPSILON", f64::EPSILON), ("DBL_MAX", f64::MAX), ("DBL_MIN", f64::MIN_POSITIVE),
    ("FLT_EPSILON", f32::EPSILON as f64), ("FLT_MAX", f32::MAX as f64), ("FLT_MIN", f32::MIN_POSITIVE as f64),
    ("HUGE_VAL", f64::INFINITY), ("INFINITY", f64::INFINITY), ("Inf", f64::INFINITY), ("NAN", f64::NAN),
    ("NaN", f64::NAN), ("M_1_PI", std::f64::consts::FRAC_1_PI), ("M_2_PI", std::f64::consts::FRAC_2_PI),
    ("M_2_SQRTPI", std::f64::consts::FRAC_2_SQRT_PI), ("M_E", std::f64::consts::E),
    ("M_LN10", std::f64::consts::LN_10), ("M_LN2", std::f64::consts::LN_2),
    ("M_LOG10E", std::f64::consts::LOG10_E), ("M_LOG2E", std::f64::consts::LOG2_E),
    ("M_PI", std::f64::consts::PI), ("M_PI_2", std::f64::consts::FRAC_PI_2), ("M_PI_4", std::f64::consts::FRAC_PI_4),
    ("M_SQRT1_2", std::f64::consts::FRAC_1_SQRT_2), ("M_SQRT2", std::f64::consts::SQRT_2),
];

/// Constants for files that both `Fcntl` and `POSIX` have.
const SEEK: &[(&str, i64)] = &[("SEEK_SET", 0), ("SEEK_CUR", 1), ("SEEK_END", 2)];

const GLOB: &[(&str, i64)] = &[
    ("GLOB_ABEND", -2), ("GLOB_ALPHASORT", 0x2000), ("GLOB_ALTDIRFUNC", 0x40), ("GLOB_BRACE", 0x80), ("GLOB_ERR", 4),
    ("GLOB_LIMIT", 0x4000), ("GLOB_MARK", 8), ("GLOB_NOCASE", 0x1000), ("GLOB_NOCHECK", 0x10), ("GLOB_NOMAGIC", 0x200),
    ("GLOB_NOSORT", 0x20), ("GLOB_NOSPACE", -1), ("GLOB_QUOTE", 0x400), ("GLOB_TILDE", 0x800), ("GLOB_CSH", 0x2e80),
];

/// Constants of `IO::Handle` and `IO::Poll`
const IO: &[(&str, i64)] = &[
    ("Handle::SEEK_CUR", 1), ("Handle::SEEK_END", 2), ("Handle::SEEK_SET", 0), ("Handle::_IOFBF", 0),
    ("Handle::_IOLBF", 1), ("Handle::_IONBF", 2), ("Poll::POLLERR", 8), ("Poll::POLLHUP", 16), ("Poll::POLLIN", 1),
    ("Poll::POLLNORM", 64), ("Poll::POLLNVAL", 32), ("Poll::POLLOUT", 4), ("Poll::POLLPRI", 2),
    ("Poll::POLLRDBAND", 128), ("Poll::POLLRDNORM", 64), ("Poll::POLLWRBAND", 256), ("Poll::POLLWRNORM", 4),
];

const LOCK: &[(&str, i64)] = &[("LOCK_SH", 1), ("LOCK_EX", 2), ("LOCK_NB", 4), ("LOCK_UN", 8)];

fn integers(list: &'static [(&str, i64)]) -> impl Iterator<Item = (&'static str, Sv)> {
    list.iter().map(|(name, v)| (*name, Sv::Int(*v)))
}

fn small(list: &'static [(&str, i32)]) -> impl Iterator<Item = (&'static str, Sv)> {
    list.iter().map(|(name, v)| (*name, Sv::Int(i64::from(*v))))
}

/// The constants that a module gets when it is loaded.
pub fn of_module(module: &str) -> Vec<(&'static str, Sv)> {
    let [open_flags, file_modes] = system::file_constants();
    let [errors, own_errors] = system::error_numbers();
    match module {
        "Errno" => small(errors).chain(small(own_errors)).collect(),
        "Fcntl" => integers(SEEK).chain(integers(LOCK)).chain(small(open_flags)).chain(small(file_modes)).collect(),
        "File::Glob" => integers(GLOB).collect(),
        "I18N::Langinfo" => integers(langinfo::ITEMS).collect(),
        "IO" => integers(IO).collect(),
        "POSIX" => integers(COMMON)
            .chain(NUMBERS.iter().map(|(name, v)| (*name, Sv::Num(*v))))
            .chain([("ULONG_MAX", Sv::Uint(u64::MAX))])
            // (it doesn't have this one)
            .chain(small(errors).filter(|(name, _)| *name != "EMULTIHOP"))
            .chain(posix_constants::values().map(|(name, v)| (name, Sv::Int(v))))
            .collect(),
        _ => Vec::new(),
    }
}
