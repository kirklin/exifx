// SPDX-License-Identifier: GPL-3.0-or-later
//! Composite tags that follow the guidelines of the Metadata Working Group.

use crate::engine::{addr, modules, ExifTool};
use crate::engine::table::{add_composite_tags, table};
use crate::tables::def::Conv;
use crate::value::{Str, Value};
use crate::write::new_value::NvRef;
use crate::write::writer::SetOpts;
use std::cell::Cell;

thread_local! {
    static STRICT: Cell<bool> = const { Cell::new(false) };
}

/// Make the MWG Composite tags available. This also enables strict MWG conformance: EXIF, IPTC and XMP are ignored in
/// places where they shouldn't be.
pub fn load() {
    if STRICT.replace(true) {
        return;
    }
    modules::require("MWG");
    add_composite_tags("MWG");
    // modify EXIF:Artist to behave as a list-type tag
    modules::require("Exif");
    if let Some(artist) = table("Exif::Main").info(0x13b) {
        artist.set("List", 1);
        artist.set("IsOverwriting", 1); // (see `overwrite_string_list`)
        artist.set_raw_conv(Some(Conv::Func(|v, cx| string_to_list(cx, &v.to_str()))));
    }
}

/// Is strict MWG conformance enabled? This is so if the tags of MWG are used.
pub fn is_strict() -> bool {
    STRICT.get()
}

/// Change a list of values to a string using MWG rules.
fn list_to_string(vals: &[Value]) -> Str {
    let mut out: Vec<u8> = Vec::new();
    for (i, v) in vals.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(b"; ");
        }
        let v = v.to_str();
        // double all quotes in value and quote the value if it begins
        // with a quote or contains a semicolon-space separator
        if v.starts_with(b"\"") || v.windows(2).any(|w| w == b"; ") {
            out.push(b'"');
            for &b in v.iter() {
                if b == b'"' {
                    out.push(b'"');
                }
                out.push(b);
            }
            out.push(b'"');
        } else {
            out.extend_from_slice(&v);
        }
    }
    out.into()
}

/// Change a string value to a list of values using MWG rules. The result is a list only if
/// there is more than one value.
fn string_to_list(et: &mut ExifTool, s: &Str) -> Value {
    if s.is_empty() {
        return Value::Undef;
    }
    let mut vals: Vec<Vec<u8>> = Vec::new();
    let mut in_quotes = false;
    let mut rest: Option<&[u8]> = Some(s);
    while let Some(text) = rest {
        let end = text.windows(2).position(|w| w == b"; ");
        let mut part = text[..end.unwrap_or(text.len())].to_vec();
        rest = end.map(|i| &text[i + 2..]);
        let was_quotes = in_quotes;
        if !in_quotes && part.first() == Some(&b'"') {
            in_quotes = true;
            part.remove(0);
        }
        if in_quotes {
            // remove the last quote and reset the flag if
            // the value ended in an odd number of quotes
            let end = part.len() - usize::from(part.ends_with(b"\n"));
            let quotes = part[..end].iter().rev().take_while(|&&b| b == b'"').count();
            if quotes % 2 == 1 {
                part.remove(end - 1);
                in_quotes = false;
            }
            part = undouble(&part); // un-double the contained quotes
        }
        match vals.last_mut().filter(|_| was_quotes) {
            // previous separator was quoted, so concatenate with previous value
            Some(last) => {
                last.extend_from_slice(b"; ");
                last.append(&mut part);
            }
            None => vals.push(part),
        }
    }
    if in_quotes {
        et.warn("Incorrectly quoted MWG string-list value");
    }
    let mut vals: Vec<Value> = vals.into_iter().map(|v| Value::Str(v.into())).collect();
    if vals.len() == 1 { vals.remove(0) } else { Value::list(vals) }
}

/// Items of a list, or the value itself.
fn items(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.borrow().clone(),
        v => vec![v],
    }
}

/// `s/""/"/g`
fn undouble(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        out.push(s[i]);
        i += if s[i..].starts_with(b"\"\"") { 2 } else { 1 };
    }
    out
}

/// Handle logic for overwriting an EXIF string that is a list-type tag: EXIF:Artist, which has
/// `IsOverwriting` in this case. `val` is the old value if there is one. Returns the new value
/// (undefined to delete the tag), or `None` if the tag must not be changed.
pub fn overwrite_string_list(et: &mut ExifTool, nv: &NvRef, val: Option<&Value>) -> Option<Value> {
    let mode = et.options.write_mode.to_str();
    if mode != "wcg" {
        let flag = if val.is_some() { b'w' } else { b'c' };
        if !mode.to_ascii_lowercase().contains(&flag) {
            return None;
        }
    }
    let mut new: Vec<Value> = Vec::new();
    let mut del_index = None;
    if let (Some(del), Some(val)) = (&*nv.del_value.borrow(), val) {
        // preserve specified old values
        for v in items(string_to_list(et, &val.to_str())) {
            if del.iter().any(|d| d.to_str() == v.to_str()) {
                // (the location of the first deleted value, or of the next one if it was
                // before all others)
                del_index = del_index.filter(|&i| i != 0).or(Some(new.len()));
            } else {
                new.push(v);
            }
        }
    }
    // add new values (at location of deleted values, if any)
    if let Some(vals) = &*nv.value.borrow() {
        let at = del_index.unwrap_or(new.len());
        new.splice(at..at, vals.iter().cloned());
    }
    // convert back to string format
    Some(if new.is_empty() { Value::Undef } else { list_to_string(&new).into() })
}

/// Reconcile IPTC digest after writing an MWG tag: set new value for IPTCDigest if not done
/// already. Returns the empty string.
pub fn reconcile_iptc_digest(et: &mut ExifTool) -> Value {
    let info = modules::is_loaded("Photoshop").then(|| table("Photoshop::Main").info(0x0425));
    if !info.flatten().is_some_and(|t| et.w.new_value.contains_key(&addr(&t))) {
        // write new IPTCDigest only if it doesn't exist or
        // is the same as the digest of the original IPTC
        let opts = SetOpts { protected: 1, ..SetOpts::default() };
        et.set_new_value("Photoshop:IPTCDigest", "old", &SetOpts { del_value: 1, ..opts.clone() });
        et.set_new_value("Photoshop:IPTCDigest", "new", &opts);
    }
    "".into()
}

/// Recover strings which were truncated by the IPTC dataset length limit. Handles the case
/// where the IPTC and/or XMP values are lists.
pub fn recover_truncated_iptc(iptc: &Value, xmp: &Value, limit: i64) -> Value {
    if xmp.is_undef() {
        return iptc.clone();
    }
    if let Value::Array(list) = iptc {
        let xmp = items(xmp.clone());
        let recover = |(i, v)| recover_truncated_iptc(v, xmp.get(i).unwrap_or(&Value::Undef), limit);
        return Value::list(list.borrow().iter().enumerate().map(recover).collect());
    }
    let text = iptc.to_str();
    if iptc.is_defined() && text.len() as i64 == limit {
        // take first element of list
        let full = match xmp {
            Value::Array(a) => a.borrow().first().cloned().unwrap_or_default(),
            v => v.clone(),
        };
        let long = full.to_str();
        if long.len() > text.len() && long.starts_with(&text) {
            return full;
        }
    }
    iptc.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_lists() {
        let cases: &[(&str, &[&str], bool, &str)] = &[
            (r"a", &[r"a"], false, r"a"),
            (r"a; b", &[r"a", r"b"], false, r"a; b"),
            (r"", &[], false, r""),
            (r"; ", &[r"", r""], false, r"; "),
            (r#""a; b"; c"#, &[r"a; b", r"c"], false, r#""a; b"; c"#),
            (r#""a ""b""; c"#, &[r#"a "b"; c"#], true, r#""a ""b""; c""#),
            (r#"a; ""b""#, &[r"a", r#""b"#], false, r#"a; """b""#),
            (r#""a"""; b"#, &[r#"a""#, r"b"], false, r#"a"; b"#),
            (r#""""""#, &[r#"""#], false, r#""""""#),
            (r#""a; b"#, &[r"a; b"], true, r#""a; b""#),
            ("\"a; b\"\n; c", &["a; b\n", r"c"], false, "\"a; b\n\"; c"),
            (r#"x"; "y"#, &[r#"x""#, r"y"], true, r#"x"; y"#),
            (r#""x; "y"; z""#, &[r#"x; "y"#, r#"z""#], false, r#""x; ""y"; z""#),
            (r#""a""; b""#, &[r#"a"; b"#], false, r#""a""; b""#),
        ];
        for (s, vals, warned, back) in cases {
            let mut et = ExifTool::new();
            let list = match string_to_list(&mut et, &(*s).into()) {
                Value::Undef => Vec::new(),
                v => items(v),
            };
            let text: Vec<Str> = list.iter().map(Value::to_str).collect();
            assert_eq!(text, *vals, "{s}");
            assert_eq!(et.raw_value("Warning").is_defined(), *warned, "{s}");
            assert_eq!(list_to_string(&list), *back, "{s}");
        }
    }

    #[test]
    fn truncated_values() {
        let list = |v: &[&str]| Value::list(v.iter().map(|s| Value::from(*s)).collect());
        let iptc = list(&["abc", "abcd", "wxyz", "abcd"]);
        let xmp = list(&["abcdef", "abcdef", "abcdef"]);
        let result: Vec<Str> = items(recover_truncated_iptc(&iptc, &xmp, 4)).iter().map(Value::to_str).collect();
        assert_eq!(result, ["abc", "abcdef", "wxyz", "abcd"]);
        assert_eq!(recover_truncated_iptc(&"abcd".into(), &xmp, 4).to_str(), "abcdef");
        assert!(recover_truncated_iptc(&Value::Undef, &xmp, 4).is_undef());
    }

    #[test]
    fn strict_mode() {
        assert!(!is_strict());
        load();
        assert!(is_strict());
    }
}
