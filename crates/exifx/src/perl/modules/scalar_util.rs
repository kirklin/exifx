// SPDX-License-Identifier: GPL-3.0-or-later
//! `Scalar::Util` and `Sub::Util`: what kind of value something is.

use super::text;
use crate::perl::interp::result;
use crate::perl::{io, num, objects, CodeRef, Sv};

library! {
    "Scalar::Util::blessed" ("sv") |_, a, _| result::value(objects::class_of(&a[0]));
    "Scalar::Util::reftype" ("sv") |_, a, _| {
        result::value(if a[0].is_ref() { objects::base_type(&a[0]).into() } else { Sv::Undef })
    };
    "Scalar::Util::refaddr" ("sv") |_, a, _| result::value(if a[0].is_ref() { a[0].addr().into() } else { Sv::Undef });
    "Scalar::Util::looks_like_number" ("sv") |_, a, _| result::boolean(match &a[0] {
        Sv::Undef => false,
        Sv::Str(s) => num::looks_like_number(s),
        v => !v.is_ref(),
    });
    // (there are no such values here: the text is used)
    "Scalar::Util::dualvar" ("num, str") |it, a, _| {
        let text = it.pv(&a[1])?;
        if matches!(a[0], Sv::Undef | Sv::Str(_)) {
            it.nv(&a[0])?;
        }
        result::value(text)
    };
    "Scalar::Util::isdual" ("sv") |_, _, _| result::boolean(false);
    "Scalar::Util::isvstring" ("sv") |_, _, _| result::boolean(false);
    "Scalar::Util::weaken" ("sv") |_, _, _| result::list(Vec::new());
    "Scalar::Util::unweaken" ("sv") |_, _, _| result::list(Vec::new());
    "Scalar::Util::isweak" ("sv") |_, _, _| result::boolean(false);
    "Scalar::Util::tainted" ("sv") |_, _, _| result::boolean(false);
    "Scalar::Util::readonly" ("sv") |_, _, _| result::value(0);
    "Scalar::Util::openhandle" ("sv") |_, a, _| {
        let open = objects::handle_of(&a[0]).and_then(|g| io::stream(&g)).is_some_and(|h| h.is_open());
        result::value(if open { a[0].clone() } else { Sv::Undef })
    };
    "Sub::Util::set_prototype" ("proto, code") |it, a, _| {
        let Sv::Code(code) = &a[1] else {
            let what = if a[1].is_ref() { "not a subroutine reference" } else { "not a reference" };
            return Err(it.error(format!("set_prototype: {what}")));
        };
        if let CodeRef::Perl(s) = code {
            s.set_prototype(a[0].clone().defined().map(|v| v.to_pstr()));
        }
        result::value(a[1].clone())
    };

    "Sub::Util::subname" ("code") |it, a, _| match &a[0] {
        Sv::Code(c) => {
            let name = c.name();
            result::value(if name.contains("::") { name.to_string() } else { format!("main::{name}") })
        }
        _ => Err(it.error("Not a subroutine reference")),
    };
    "Sub::Util::set_subname" ("name, sub") |it, a, _| {
        let Sv::Code(code) = &a[1] else { return Err(it.error("Not a subroutine reference")) };
        let name = text(a, 0).to_text().into_owned();
        let name = if name.contains("::") { name } else { format!("main::{name}") };
        if let CodeRef::Perl(s) = code {
            s.rename(&name);
        }
        result::value(a[1].clone())
    };
}
