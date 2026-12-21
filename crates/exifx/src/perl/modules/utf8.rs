// SPDX-License-Identifier: GPL-3.0-or-later
//! The functions of the package `utf8`, which change how a string is stored, and the names of characters for
//! `use charnames`. They always exist.

use crate::perl::interp::{result, Interp, Out, R};
use crate::perl::unicode::names;
use crate::perl::utf8::is_valid;
use crate::perl::Sv;

library! {
    "utf8::is_utf8" ("sv") |_, a, _| result::boolean(matches!(&a[0], Sv::Str(s) if s.is_utf8()));
    "utf8::valid" ("sv") |it, a, _| {
        let s = it.pv(&a[0])?;
        result::boolean(!s.is_utf8() || is_valid(&s))
    };
    // the characters become the bytes of their UTF-8
    "utf8::encode" (Args "sv") |it, a, _| {
        a[0] = it.pv(&a[0])?.upgraded().with_utf8(false).into();
        result::list(Vec::new())
    };
    // the opposite, if the string is UTF-8
    "utf8::decode" (Args "sv") |it, a, _| {
        let s = it.pv(&a[0])?;
        let Some(bytes) = s.downgraded() else { return result::boolean(false) };
        let is_utf8 = is_valid(&bytes);
        let is_ascii = bytes.is_ascii();
        a[0] = bytes.with_utf8(is_utf8 && !is_ascii).into();
        result::boolean(is_utf8)
    };
    "utf8::upgrade" (Args "sv") |it, a, _| {
        let s = it.pv(&a[0])?.upgraded();
        let len = s.len();
        a[0] = s.into();
        result::value(len)
    };
    "utf8::downgrade" (Args "sv, failok=0") |it, a, _| {
        if a[0].is_undef() {
            return result::boolean(true);
        }
        let s = it.object_text(&a[0])?;
        if !s.is_utf8() {
            return result::boolean(true);
        }
        let new = s.downgraded();
        if new.is_none() && !a.get(1).is_some_and(Sv::truthy) {
            return Err(it.error("Wide character in subroutine entry"));
        }
        let done = new.is_some();
        if let Some(new) = new {
            a[0] = new.into();
        }
        result::boolean(done)
    };
    "_charnames::table" ("") |_, _, _| result::value(names::table());
    "utf8::native_to_unicode" ("sv") |it, a, _| code_point(it, &a[0]);
    "utf8::unicode_to_native" ("sv") |it, a, _| code_point(it, &a[0]);
}

/// The number of a character is the same on all computers with ASCII.
fn code_point(it: &mut Interp, v: &Sv) -> R<Out> {
    let n = it.iv(v)?;
    result::value(Sv::uint(n as u64))
}
