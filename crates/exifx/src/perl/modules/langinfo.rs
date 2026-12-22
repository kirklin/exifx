// SPDX-License-Identifier: GPL-3.0-or-later
//! `I18N::Langinfo`: words and formats of the language of the system.

use super::constants::EINVAL;
use crate::perl::interp::result;
use crate::perl::{io, PStr, Sv};

/// The constants, with the numbers of macOS.
pub const ITEMS: &[(&str, i64)] = &[
    ("CODESET", 0), ("D_T_FMT", 1), ("D_FMT", 2), ("T_FMT", 3), ("T_FMT_AMPM", 4), ("AM_STR", 5), ("PM_STR", 6),
    ("DAY_1", 7), ("DAY_2", 8), ("DAY_3", 9), ("DAY_4", 10), ("DAY_5", 11), ("DAY_6", 12), ("DAY_7", 13),
    ("ABDAY_1", 14), ("ABDAY_2", 15), ("ABDAY_3", 16), ("ABDAY_4", 17), ("ABDAY_5", 18), ("ABDAY_6", 19),
    ("ABDAY_7", 20), ("MON_1", 21), ("MON_2", 22), ("MON_3", 23), ("MON_4", 24), ("MON_5", 25), ("MON_6", 26),
    ("MON_7", 27), ("MON_8", 28), ("MON_9", 29), ("MON_10", 30), ("MON_11", 31), ("MON_12", 32), ("ABMON_1", 33),
    ("ABMON_2", 34), ("ABMON_3", 35), ("ABMON_4", 36), ("ABMON_5", 37), ("ABMON_6", 38), ("ABMON_7", 39),
    ("ABMON_8", 40), ("ABMON_9", 41), ("ABMON_10", 42), ("ABMON_11", 43), ("ABMON_12", 44), ("ERA", 45),
    ("ERA_D_FMT", 46), ("ERA_D_T_FMT", 47), ("ERA_T_FMT", 48), ("ALT_DIGITS", 49), ("RADIXCHAR", 50), ("THOUSEP", 51),
    ("YESEXPR", 52), ("NOEXPR", 53), ("YESSTR", 54), ("NOSTR", 55), ("CRNCYSTR", 56),
];

library! {
    "I18N::Langinfo::langinfo" ("code") |it, a, _| {
        let item = it.iv(&a[0])?;
        if item < 0 {
            io::set_errno(EINVAL);
            return result::value(Sv::Undef);
        }
        result::value(text(item))
    };
}

/// The text of the C library in the language of the user.
#[cfg(target_os = "macos")]
fn text(item: i64) -> PStr {
    use std::ffi::{c_char, c_int, CStr};
    unsafe extern "C" {
        fn nl_langinfo_l(item: c_int, locale: libc::locale_t) -> *const c_char;
    }
    // SAFETY: the name of the locale is a valid string, and the function returns a text that ends with a NUL. It is
    // copied before the locale is freed.
    unsafe {
        let locale = libc::newlocale(libc::LC_ALL_MASK, c"".as_ptr(), std::ptr::null_mut());
        let text = nl_langinfo_l(item as c_int, locale);
        let text = if text.is_null() { PStr::EMPTY } else { CStr::from_ptr(text).to_bytes().into() };
        if !locale.is_null() {
            libc::freelocale(locale);
        }
        text
    }
}

/// Only names of days and months are in the language of the user. The rest is like without a language.
#[cfg(not(target_os = "macos"))]
fn text(item: i64) -> PStr {
    match item {
        0 => (if is_utf8() { "UTF-8" } else { "US-ASCII" }).into(),
        1 => "%a %b %e %H:%M:%S %Y".into(),
        2 => "%m/%d/%y".into(),
        3 => "%H:%M:%S".into(),
        4 => "%I:%M:%S %p".into(),
        5 => word("%p", 9, 0, 0),
        6 => word("%p", 15, 0, 0),
        7..=13 => word("%A", 0, 0, item - 7),
        14..=20 => word("%a", 0, 0, item - 14),
        21..=32 => word("%B", 0, item - 21, 0),
        33..=44 => word("%b", 0, item - 33, 0),
        50 => ".".into(),
        52 => "^[yY]".into(),
        53 => "^[nN]".into(),
        54 => "yes".into(),
        55 => "no".into(),
        _ => PStr::EMPTY,
    }
}

/// The name of a day or month, or of a part of the day.
#[cfg(not(target_os = "macos"))]
fn word(format: &str, hour: i64, month: i64, day_of_week: i64) -> PStr {
    // (1 January 2012 was a Sunday)
    let day = 1 + day_of_week;
    let args = [Sv::str(format), 0.into(), 0.into(), hour.into(), day.into(), month.into(), 112.into()];
    crate::perl::time::strftime_sv(&args).unwrap_or_default()
}

/// Is this the character set of the language of the system?
#[cfg(not(target_os = "macos"))]
fn is_utf8() -> bool {
    let name = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().filter_map(std::env::var_os).find(|v| !v.is_empty());
    name.is_some_and(|v| v.to_string_lossy().to_ascii_uppercase().replace('-', "").ends_with("UTF8"))
}
