// SPDX-License-Identifier: GPL-3.0-or-later
//! Converting values for printing, and comparing them.

use super::width::columns;
use crate::cli::args::load_module;
use crate::cli::bytes::{cat, trim_end};
use crate::cli::state::{Binary, Command, Html};
use crate::engine::charset::is_utf8;
use crate::engine::ExifTool;
use crate::formats::xmp::encode_base64;
use crate::perl::num::warn_undef;
use crate::perl::{self, wide, Hv, PStr, Sv};

/// Is this string true in Perl?
pub fn is_true(s: &[u8]) -> bool {
    !s.is_empty() && s != b"0"
}

/// `join($sep, @$list)`
pub fn join(sep: &[u8], list: &[Sv]) -> PStr {
    list.iter().map(Sv::to_pstr).collect::<Vec<_>>().join(sep).into()
}

/// Convert binary data for printing, also in lists and structures. `None` if binary data isn't
/// wanted.
///
/// @perl main::ConvertBinary
pub fn convert_binary(cmd: &Command, val: &Sv) -> Option<Sv> {
    let _call = perl::enter("main::ConvertBinary");
    Some(match val {
        Sv::Hash(h) => {
            let mut out = Hv::new();
            for (k, v) in h.borrow().iter() {
                let v = if v.is_ref() { convert_binary(cmd, v)? } else { v.clone() };
                out.insert(k.clone(), v);
            }
            Sv::hash(out)
        }
        Sv::Array(a) => {
            let items = a.borrow();
            let list = items.iter().map(|v| if v.is_ref() { convert_binary(cmd, v) } else { Some(v.clone()) });
            Sv::list(list.collect::<Option<_>>()?)
        }
        Sv::Ref(r) if val.is_scalar_ref() => {
            if cmd.no_binary {
                return None;
            }
            if cmd.binary == Binary::Off {
                return Some(describe_binary(cmd, val).into());
            }
            if !r.borrow().is_defined() {
                return None; // (data that couldn't be read)
            }
            let data = val.data();
            if cmd.is_json() && !is_text(&data) {
                // encode in base64 if necessary
                cat!["base64:", encode_base64(&data, true)].into()
            } else {
                data.into()
            }
        }
        v => v.clone(),
    })
}

/// Text that is printed instead of binary data.
fn describe_binary(cmd: &Command, val: &Sv) -> PStr {
    let data = val.data();
    if val.is_unreadable() {
        warn_undef("pattern match (m//)");
    }
    // (-b is not valid for HTML output)
    let option = if cmd.html == Html::No { ", use -b option to extract" } else { "" };
    let is_description = data
        .strip_prefix(b"Binary data ")
        .and_then(|d| d.strip_suffix(b" bytes"))
        .is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
    if is_description {
        cat!["(", data, option, ")"].into()
    } else {
        format!("(Binary data {} bytes{option})", val.data_len()).into()
    }
}

/// Is this UTF-8 text without control characters? (0xf7 allows for up to 21-bit UTF-8 code
/// space.)
fn is_text(d: &[u8]) -> bool {
    d.iter().all(|b| matches!(b, 9 | 10 | 13 | 0x20..=0x7e | 0x80..=0xf7)) && is_utf8(d, false) >= 0
}

/// Are two values the same? Any binary data is the same as anything else if `any_binary` is set,
/// because it isn't changed by the print conversion.
///
/// @perl main::IsEqual
pub fn is_equal(a: &Sv, b: &Sv, any_binary: bool) -> bool {
    match (a, b) {
        (Sv::Ref(_), _) if a.is_scalar_ref() => any_binary || (b.is_scalar_ref() && a.data() == b.data()),
        (Sv::Hash(x), Sv::Hash(y)) => {
            let (x, y) = (x.borrow(), y.borrow());
            let same = |(k, v): (&PStr, &Sv)| is_equal(v, y.get(k).unwrap_or(&Sv::Undef), any_binary);
            x.len() == y.len() && x.iter().all(same)
        }
        (Sv::Array(x), Sv::Array(y)) => {
            let (x, y) = (x.borrow(), y.borrow());
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(v, w)| is_equal(v, w, any_binary))
        }
        _ => a.to_pstr() == b.to_pstr(), // (for other references these are their addresses)
    }
}

/// Characters with a letter for their escape sequence in C.
const C_ESCAPES: [(u8, u8); 4] = [(b'\n', b'n'), (b'\r', b'r'), (b'\t', b't'), (b'\\', b'\\')];

impl Command {
    /// Make a value printable in one line: control characters are escaped (`-ec`) or replaced,
    /// and white space at the end is removed.
    pub fn one_line(&self, val: &PStr) -> PStr {
        let line = wide::changed(val, self.one_line_of_bytes(val));
        if wide::is_wide(&line) && !self.escape_c { wide::trim_end(&line) } else { line }
    }

    fn one_line_of_bytes(&self, val: &[u8]) -> PStr {
        if !self.escape_c {
            if !val.iter().any(u8::is_ascii_control) {
                return trim_end(val).into();
            }
            let out: Vec<u8> = val
                .iter()
                .filter(|b| **b != 0)
                .map(|&b| if b < 0x20 || b == 0x7f { b'.' } else { b })
                .collect();
            return trim_end(&out).into();
        }
        let mut out = Vec::with_capacity(val.len());
        for &b in val {
            match C_ESCAPES.iter().find(|(c, _)| *c == b) {
                Some((_, letter)) => out.extend([b'\\', *letter]),
                None if b < 0x20 || b == 0x7f => out.extend(format!("\\x{b:02x}").bytes()),
                None => out.push(b),
            }
        }
        out.into()
    }

    /// Text for a value of any type, as it is shown by `-diff`.
    ///
    /// @perl main::Printable
    pub fn printable(&self, et: &mut ExifTool, val: &Sv) -> PStr {
        let text = match val {
            v if v.is_ref() && self.structured => {
                load_module("XMP");
                crate::formats::xmp_struct::serialize_struct(et, v)
            }
            Sv::Array(l) => join(&self.list_sep, &l.borrow()),
            v if v.is_scalar_ref() => format!("(Binary data {} bytes)", val.data_len()).into(),
            v => v.to_pstr(),
        };
        self.one_line(&text)
    }

    /// Number of columns of a description. (Descriptions in other languages may contain UTF-8
    /// characters.)
    ///
    /// @perl main::LengthUTF8
    pub fn text_width(&self, s: &[u8]) -> usize {
        if self.count_columns { columns(&String::from_utf8_lossy(s)) } else { s.len() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary() {
        let mut cmd = Command::default();
        let text = |cmd: &Command, v: Sv| convert_binary(cmd, &v).map(|v| v.to_text());
        assert_eq!(text(&cmd, Sv::bin("abc")).as_deref(), Some("(Binary data 3 bytes, use -b option to extract)"));
        let desc = "Binary data 1000 bytes";
        assert_eq!(text(&cmd, Sv::bin(desc)).as_deref(), Some("(Binary data 1000 bytes, use -b option to extract)"));
        cmd.html = Html::Table;
        assert_eq!(text(&cmd, Sv::bin("")).as_deref(), Some("(Binary data 0 bytes)"));
        let unreadable = Sv::new_ref(Sv::Undef);
        assert_eq!(text(&cmd, unreadable.clone()).as_deref(), Some("(Binary data  bytes)"));
        cmd.binary = Binary::Encoded;
        assert_eq!(text(&cmd, unreadable), None);
        assert_eq!(text(&cmd, Sv::bin("")).as_deref(), Some(""));
        cmd.no_binary = true;
        assert_eq!(text(&cmd, Sv::list(vec![Sv::from("a"), Sv::bin("")])), None);
    }

    #[test]
    fn equality() {
        let l = |v: &[&str]| Sv::list(v.iter().map(|s| Sv::from(*s)).collect());
        assert!(is_equal(&Sv::Int(12), &Sv::from("12"), false));
        assert!(is_equal(&l(&["a", "b"]), &l(&["a", "b"]), false));
        assert!(!is_equal(&l(&["a", "b"]), &l(&["a"]), false));
        assert!(!is_equal(&l(&["a"]), &Sv::from("a"), false));
        assert!(is_equal(&Sv::bin("a"), &Sv::from("x"), true));
        assert!(!is_equal(&Sv::bin("a"), &Sv::from("a"), false));
        assert!(is_equal(&Sv::bin("a"), &Sv::bin("a"), false));
    }

    #[test]
    fn control_characters() {
        let mut cmd = Command::default();
        assert_eq!(cmd.one_line(&"a\tb\0c\x7f \n ".into()), "a.bc. .");
        cmd.escape_c = true;
        assert_eq!(cmd.one_line(&"a\tb\0c\\\x7f \x07\n ".into()), "a\\tb\\x00c\\\\\\x7f \\x07\\n ");
    }
}
