// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `XMPStruct.pl`.

use crate::engine::charset;
use crate::engine::tag::TagRef;
use crate::engine::value::{ordered_keys, ValueType};
use crate::engine::ExifTool;
use crate::perl::{Hv, PStr, Sv};

crate::subs! { "Image::ExifTool::XMP" =>
}

/// `SerializeStruct($et, $obj)`: text for a structure, a list or a value, in the format
/// of the `StructFormat` option.
///
/// ```text
/// {field=text with {braces|}|, and a comma, field2=val2,field3={field4=[a,b]}}
/// ```
pub fn serialize_struct(et: &ExifTool, obj: &Sv) -> PStr {
    let format = et.options.struct_format.clone().defined().map(|f| f.to_pstr()).filter(|f| !f.is_empty());
    let mut out = Vec::new();
    serialize(&mut out, obj, format.as_deref(), None);
    out.into()
}

/// `SerializeStruct($et, $obj, $ket)`: `bracket` is the closing bracket of the structure
/// or list that contains the value, which must be escaped.
///
/// @perl Image::ExifTool::XMP::SerializeStruct
fn serialize(out: &mut Vec<u8>, obj: &Sv, format: Option<&[u8]>, bracket: Option<u8>) {
    match obj {
        Sv::Hash(h) => {
            let h = h.borrow();
            out.push(b'{');
            // support hashes with ordered keys
            for (i, key) in ordered_keys(&h).iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                match format {
                    Some(_) => {
                        out.extend_from_slice(&escape_json(&Sv::Str(key.clone()), false));
                        out.push(b':');
                    }
                    None => {
                        out.extend_from_slice(key);
                        out.push(b'=');
                    }
                }
                serialize(out, h.get(key).unwrap_or(&Sv::Undef), format, Some(b'}'));
            }
            out.push(b'}');
        }
        Sv::Array(a) => {
            out.push(b'[');
            for (i, v) in a.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                serialize(out, v, format, Some(b']'));
            }
            out.push(b']');
        }
        Sv::Undef => {
            // (allow undefined list items)
            if format.is_some() {
                out.extend_from_slice(b"null");
            }
        }
        v => {
            let v = match v {
                Sv::Ref(r) => r.borrow().clone(),
                v => v.clone(),
            };
            match format {
                Some(f) => out.extend_from_slice(&escape_json(&v, f == b"JSONQ")),
                None => {
                    // escape necessary characters in string (closing bracket plus "," and "|")
                    let text = v.to_pstr();
                    // also must escape opening bracket or whitespace at start of string
                    // (vertical tabs are whitespace in Perl, too)
                    if text.first().is_some_and(|b| matches!(b, b'[' | b'{' | b' ' | b'\t'..=b'\r')) {
                        out.push(b'|');
                    }
                    for &b in text.iter() {
                        if matches!(b, b',' | b'|') || Some(b) == bracket {
                            out.push(b'|');
                        }
                        out.push(b);
                    }
                }
            }
        }
    }
}

/// `EscapeJSON($str, $quote)`: a value for a JSON file, in quotes if it isn't a number or a
/// boolean. If `quote`, numbers are in quotes, too.
///
/// @perl Image::ExifTool::XMP::EscapeJSON
pub fn escape_json(val: &Sv, quote: bool) -> PStr {
    let s = val.to_pstr();
    if !quote {
        if val.is_undef() {
            return "null".into();
        }
        // JSON boolean (true or false)
        let word = s.strip_suffix(b"\n").unwrap_or(&s);
        if word.eq_ignore_ascii_case(b"true") || word.eq_ignore_ascii_case(b"false") {
            return s.to_ascii_lowercase().into();
        }
        if is_json_number(word) {
            return s;
        }
    }
    // encode JSON string in base64 if necessary
    if charset::is_utf8(&s, false) < 0 {
        return [b"\"base64:", &base64(&s)[..], b"\""].concat().into();
    }
    let mut out = Vec::with_capacity(s.len() + 2);
    out.push(b'"');
    for &b in s.iter() {
        match b {
            // escape special characters
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', b]),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            0 => {} // remove all nulls
            // escape other control characters with \u
            1..=0x1f => out.extend_from_slice(format!("\\u{b:04X}").as_bytes()),
            _ => out.push(b),
        }
    }
    out.push(b'"');
    out.into()
}

/// `/^-?(\d|[1-9]\d{1,14})(\.\d{1,16})?(e[-+]?\d{1,3})?$/i`: is it a number that all JSON
/// parsers can read? (big numbers caused problems for some of them)
fn is_json_number(s: &[u8]) -> bool {
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let mut s = s.strip_prefix(b"-").unwrap_or(s);
    let n = digits(s);
    if n == 0 || n > 15 || (n > 1 && s[0] == b'0') {
        return false;
    }
    s = &s[n..];
    if let Some(fraction) = s.strip_prefix(b".") {
        let n = digits(fraction);
        if n == 0 || n > 16 {
            return false;
        }
        s = &fraction[n..];
    }
    if let [b'e' | b'E', exp @ ..] = s {
        let exp = if let [b'-' | b'+', exp @ ..] = exp { exp } else { exp };
        return (1..=3).contains(&digits(exp)) && digits(exp) == exp.len();
    }
    s.is_empty()
}

/// `EncodeBase64($str, 1)`: base64 without line breaks.
fn base64(data: &[u8]) -> Vec<u8> {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bits = chunk.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let c = CHARS[(bits >> (18 - 6 * i)) as usize & 0x3f];
            out.push(if i <= chunk.len() { c } else { b'=' });
        }
    }
    out
}

/// `ConvertStruct($et, $tagInfo, $value, $type)`: convert the values of the fields of a
/// structure, or of a list of structures. Undefined fields are left out.
///
/// @perl Image::ExifTool::XMP::ConvertStruct
pub fn convert_struct(et: &mut ExifTool, info: &TagRef, value: &Sv, ty: ValueType) -> Sv {
    convert_fields(et, info, value, ty, None)
}

/// `parent` is the ID of the flattened tag for the structure.
fn convert_fields(et: &mut ExifTool, info: &TagRef, value: &Sv, ty: ValueType, parent: Option<&PStr>) -> Sv {
    match value {
        Sv::Hash(h) => {
            let h = h.borrow().clone();
            let table = info.table();
            let parent = parent.filter(|p| !p.is_empty()).cloned().unwrap_or_else(|| info.id().to_pstr());
            let is_ordered = h.contains_key(&b"_ordered_keys_"[..]);
            let mut out = Hv::new();
            let mut keys = Vec::new();
            for key in ordered_keys(&h) {
                let mut id: PStr = [&parent[..], &ucfirst(&key)].concat().into();
                let mut flat = table.and_then(|t| t.info(&id));
                if flat.is_none() {
                    // handle variable-namespace structures
                    if let Some((ns, name)) = split_namespace(&key) {
                        id = [ns, &parent, &ucfirst(name)].concat().into();
                        flat = table.and_then(|t| t.info(&id));
                    }
                }
                let flat = flat.unwrap_or_else(|| info.clone());
                let v = match h.get(&key) {
                    Some(v) if v.is_ref() => convert_fields(et, &flat, v, ty, Some(&id)),
                    v => et.convert_value(&flat, ty, v.cloned().unwrap_or_default()),
                };
                if v.is_defined() {
                    // maintain ordered keys if necessary
                    keys.push(Sv::Str(key.clone()));
                    out.insert(key, v);
                }
            }
            if is_ordered {
                out.insert("_ordered_keys_".into(), Sv::list(keys));
            }
            Sv::hash(out)
        }
        Sv::Array(a) => {
            let items = a.borrow().clone();
            let li = et.options.list_item.clone();
            if li.is_undef() {
                let list = items.iter().map(|v| convert_fields(et, info, v, ty, parent)).filter(Sv::is_defined);
                return Sv::list(list.collect());
            }
            let i = li.to_int();
            let i = if i < 0 { i + items.len() as i64 } else { i };
            let Some(v) = usize::try_from(i).ok().and_then(|i| items.get(i)).filter(|v| v.is_defined()) else {
                return Sv::Undef;
            };
            et.options.list_item = Sv::Undef; // only do top-level list
            let v = convert_fields(et, info, v, ty, parent);
            et.options.list_item = li;
            v
        }
        v => et.convert_value(info, ty, v.clone()),
    }
}

/// `ucfirst($str)`
fn ucfirst(s: &[u8]) -> Vec<u8> {
    let mut v = s.to_vec();
    if let Some(c) = v.first_mut() {
        c.make_ascii_uppercase();
    }
    v
}

/// Split the name of a field of a variable-namespace structure (`/^XMP-(.*?:)(.*)/`):
/// "XMP-dc:title" gives "dc:" and "title".
fn split_namespace(key: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = key.strip_prefix(b"XMP-")?;
    let i = rest.iter().position(|&b| b == b':')?;
    Some(rest.split_at(i + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structures() {
        let text = |s: &str| Sv::from(s);
        let mut inner = Hv::new();
        inner.insert("t".into(), text("TRUE"));
        let mut h = Hv::new();
        h.insert("a".into(), text(" x}|,y]"));
        h.insert("b".into(), Sv::list(vec![text("1"), text("[z"), text("q]"), text("-3.5e10"), Sv::Undef]));
        h.insert("c".into(), Sv::hash(inner));
        h.insert("d".into(), Sv::Str(PStr::from(b"\xff\0\x01".to_vec())));
        h.insert("_ordered_keys_".into(), Sv::list(["a", "b", "c", "d"].map(Sv::from).to_vec()));
        let obj = Sv::hash(h);
        let mut et = ExifTool::new();
        let mut result = |format: Sv| {
            et.options.struct_format = format;
            serialize_struct(&et, &obj)
        };
        assert_eq!(&result(Sv::Undef)[..], b"{a=| x|}|||,y],b=[1,|[z,q|],-3.5e10,],c={t=TRUE},d=\xff\0\x01}");
        let json = r#"{"a":" x}|,y]","b":[1,"[z","q]",-3.5e10,null],"c":{"t":true},"d":"base64:/wAB"}"#;
        assert_eq!(result("JSON".into()), json);
        let json = r#"{"a":" x}|,y]","b":["1","[z","q]","-3.5e10",null],"c":{"t":"TRUE"},"d":"base64:/wAB"}"#;
        assert_eq!(result("JSONQ".into()), json);
    }

    #[test]
    fn json() {
        let cases: &[(&[u8], &str, &str)] = &[
            (b"12", "12", r#""12""#),
            (b"012", r#""012""#, r#""012""#),
            (b"1234567890123456", r#""1234567890123456""#, r#""1234567890123456""#),
            (b"-1.5E+003", "-1.5E+003", r#""-1.5E+003""#),
            (b"a\"b\\c\n\t\x01\0z", r#""a\"b\\c\n\t\u0001z""#, r#""a\"b\\c\n\t\u0001z""#),
            (b"1\n", "1\n", r#""1\n""#),
            (b"False", "false", r#""False""#),
            (b"", r#""""#, r#""""#),
            ("\u{e9}".as_bytes(), "\"\u{e9}\"", "\"\u{e9}\""),
            (b"\xe9", r#""base64:6Q==""#, r#""base64:6Q==""#),
        ];
        for (s, plain, quoted) in cases {
            let v = Sv::Str(PStr::from(s.to_vec()));
            assert_eq!(escape_json(&v, false), *plain);
            assert_eq!(escape_json(&v, true), *quoted);
        }
    }
}
