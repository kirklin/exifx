// SPDX-License-Identifier: GPL-3.0-or-later
//! `Encode`: convert text between character sets.

use super::{arg, text};
use crate::engine::binary::Order;
use crate::engine::charset;
use crate::perl::{die, PStr, Sv};

library! {
    "Encode::encode" Val |_, a| recode(&arg(a, 1), None, Some(&text(a, 0)));
    "Encode::decode" Val |_, a| recode(&arg(a, 1), Some(&text(a, 0)), None);
    "Encode::encode_utf8" Val |_, a| arg(a, 0);
    "Encode::decode_utf8" Val |_, a| arg(a, 0);
    "Encode::is_utf8" Val |_, _| Sv::bool(false);
    "Encode::_utf8_on" Val |_, _| Sv::Undef;
    "Encode::_utf8_off" Val |_, _| Sv::Undef;
    "Encode::from_to" Mut |_, a| {
        let v = recode(&arg(a, 0), Some(&text(a, 1)), Some(&text(a, 2)));
        let n = v.to_pstr().len();
        if let Some(x) = a.first_mut() {
            *x = v;
        }
        n.into()
    };
}

/// Convert text between character sets. Strings of Perl characters are UTF-8 here, which is what
/// `None` stands for.
fn recode(v: &Sv, from: Option<&PStr>, to: Option<&PStr>) -> Sv {
    if v.is_undef() {
        return Sv::Undef;
    }
    let charset = |n: Option<&PStr>| -> Option<Option<&'static str>> {
        let Some(n) = n else { return Some(None) };
        let name: String = n.to_text().to_ascii_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
        Some(match &name[..] {
            "utf8" | "utf8strict" | "ascii" | "usascii" => None,
            "latin1" | "iso88591" | "cp1252" | "windows1252" => Some("Latin"),
            "latin2" | "iso88592" | "cp1250" | "windows1250" => Some("Latin2"),
            "cp1251" | "windows1251" => Some("Cyrillic"),
            "cp1253" | "windows1253" => Some("Greek"),
            "cp1254" | "windows1254" => Some("Turkish"),
            "cp1255" | "windows1255" => Some("Hebrew"),
            "cp1256" | "windows1256" => Some("Arabic"),
            "cp1257" | "windows1257" => Some("Baltic"),
            "cp1258" | "windows1258" => Some("Vietnam"),
            "cp874" => Some("Thai"),
            "macroman" => Some("MacRoman"),
            "shiftjis" | "sjis" | "cp932" => Some("ShiftJIS"),
            "utf16" | "utf16be" | "utf16le" | "ucs2" | "ucs2be" | "ucs2le" => Some("UTF16"),
            _ => return None,
        })
    };
    let (Some(source), Some(target)) = (charset(from), charset(to)) else {
        let name = if charset(from).is_none() { from } else { to };
        let name = name.cloned().unwrap_or_default();
        return die(format!("Unknown encoding '{name}'").into());
    };
    // the byte order is part of the name, or big-endian
    let order = |n: Option<&PStr>| {
        let little = n.is_some_and(|n| n.to_ascii_lowercase().ends_with(b"le"));
        if little { Order::Little } else { Order::Big }
    };
    charset::convert(&v.to_pstr(), source.unwrap_or("UTF8"), order(from), target.unwrap_or("UTF8"), order(to)).into()
}
