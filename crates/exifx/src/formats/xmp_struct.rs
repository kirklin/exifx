// SPDX-License-Identifier: GPL-3.0-or-later
//! Structures in XMP (XMPStruct.pl).
//!
//! A structure is a hash with the names of the fields as keys. In text it is written as
//! `{Field1=value,Field2=[item1,item2]}`, or as JSON.

mod write;

pub(crate) use write::{add_new_struct, check_struct, delete_struct};

use super::xmp::{decode_base64, encode_base64, is_space, std_ns, unknown_struct};
use crate::engine::charset;
use crate::engine::table::{add_tag_to_table, require};
use crate::engine::tag::{Groups, TagRef};
use crate::engine::value::{ordered_keys, ValueType};
use crate::engine::{addr, ExifTool, FxIndexMap};
use crate::perl::{self, num, Hv, PStr, Sv};
use crate::{pdata, rx};
use rustc_hash::{FxHashMap, FxHashSet};
use std::rc::Rc;

crate::subs! { "Image::ExifTool::XMP" =>
    Val EscapeJSON =
        |_, a| escape_json(a.first().unwrap_or(&Sv::Undef), a.get(1).is_some_and(Sv::truthy)).into();
    Val SerializeStruct = |et, a| serialize_struct(et, a.get(1).unwrap_or(&Sv::Undef)).into();
    // (the last value of the list in scalar context)
    Ctx InflateStruct = (|et, a| inflate_argument(et, a).1, |et, a| {
        let (val, warn) = inflate_argument(et, a);
        vec![val, warn]
    });
}

/// `InflateStruct($et, \$str, $delim)`
fn inflate_argument(et: &mut ExifTool, a: &[Sv]) -> (Sv, Sv) {
    let Some(Sv::Ref(text)) = a.get(1) else { return Default::default() };
    let ket = a.get(2).filter(|d| d.truthy()).and_then(|d| d.to_pstr().first().copied());
    let mut rest = text.borrow().to_pstr();
    let (val, warn) = inflate(&mut rest, et.options.struct_format.truthy(), ket, 0);
    *text.borrow_mut() = rest.into();
    (val, warn.map_or(Sv::Undef, Sv::Str))
}

/// Everything else in ExifTool loads this file before it calls one of its functions.
pub const FILE: &str = "Image/ExifTool/XMPStruct.pl";

/// Structures can't have more levels than this, because they could use up the stack.
const MAX_LEVELS: usize = 1000;

/// `SerializeStruct($et, $obj)`: text for a structure or a list, in the format of the
/// StructFormat option: `{field=text with {braces|}|, and a comma, field2=[a,b]}` by default.
///
/// @perl Image::ExifTool::XMP::SerializeStruct
pub fn serialize_struct(et: &ExifTool, obj: &Sv) -> PStr {
    require(FILE);
    let format = et.options.struct_format.to_pstr();
    let mut out = Vec::new();
    let quote = format.truthy().then(|| format == "JSONQ");
    serialize(obj, quote, None, &mut out);
    out.into()
}

/// `quote` is defined for JSON, and true if numbers must be quoted. `ket` is the bracket that
/// closes the structure or list which contains the object.
fn serialize(obj: &Sv, quote: Option<bool>, ket: Option<u8>, out: &mut Vec<u8>) {
    let _call = perl::enter("Image::ExifTool::XMP::SerializeStruct");
    match obj {
        Sv::Hash(h) => {
            let h = h.borrow();
            out.push(b'{');
            // support hashes with ordered keys
            for (i, key) in ordered_keys(&h).into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                if quote.is_some() {
                    out.extend_from_slice(&escape_json(&Sv::from(&key), false));
                    out.push(b':');
                } else {
                    out.extend_from_slice(&key);
                    out.push(b'=');
                }
                serialize(h.get(&key).unwrap_or(&Sv::Undef), quote, Some(b'}'), out);
            }
            out.push(b'}');
        }
        Sv::Array(a) => {
            out.push(b'[');
            for (i, v) in a.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                serialize(v, quote, Some(b']'), out);
            }
            out.push(b']');
        }
        Sv::Undef => {
            // (allow undefined list items)
            if quote.is_some() {
                out.extend_from_slice(b"null");
            }
        }
        v => {
            let text = if v.is_scalar_ref() { v.data() } else { v.to_pstr() };
            if let Some(quote) = quote {
                out.extend_from_slice(&escape_json(&Sv::from(&text), quote));
                return;
            }
            // must escape opening bracket or whitespace at start of string
            if matches!(text.first(), Some(b'[' | b'{' | b' ' | 9..=13)) {
                out.push(b'|');
            }
            // escape necessary characters in string (closing bracket plus "," and "|")
            for &b in text.iter() {
                if matches!(b, b',' | b'|') || ket == Some(b) {
                    out.push(b'|');
                }
                out.push(b);
            }
        }
    }
}

/// `InflateStruct($et, \$str)`: structure, list or simple value from text. Returns a warning if
/// there is something wrong with it, and an undefined value if this is an error. The text that
/// was used is removed from the string.
///
/// @perl Image::ExifTool::XMP::InflateStruct
pub fn inflate_struct(et: &ExifTool, text: &mut PStr) -> (Sv, Option<PStr>) {
    require(FILE);
    let is_json = et.options.struct_format.truthy();
    inflate(text, is_json, None, 0)
}

/// Remove white space and one of these characters from the start of a string.
fn eat(text: &mut PStr, c: u8) -> bool {
    let i = text.iter().take_while(|b| is_space(b)).count();
    let found = text.get(i) == Some(&c);
    if found {
        *text = text.slice(i + 1..);
    }
    found
}

/// `ket` is the bracket that ends a simple value, in addition to the comma.
fn inflate(text: &mut PStr, is_json: bool, ket: Option<u8>, level: usize) -> (Sv, Option<PStr>) {
    if level > MAX_LEVELS {
        return (Sv::Undef, Some("Too many levels in structure".into()));
    }
    let _call = perl::enter("Image::ExifTool::XMP::InflateStruct");
    let mut warn: Option<PStr> = None;
    if eat(text, b'{') {
        let mut fields = Hv::new();
        // (field names may have a trailing "#" to disable the print conversion)
        let name = if is_json { rx!(r#"^\s*"(.*?)"\s*:"#; "s") } else { rx!(r"^\s*([-\w:.]+#?)\s*="; "s") };
        while let Some((tag, len)) = name.captures(text).map(|m| (m.pstr(1), m.end())) {
            *text = text.slice(len..);
            let (v, w) = inflate(text, is_json, Some(b'}'), level + 1);
            warn = warn.or(w);
            if v.is_undef() {
                return (v, warn);
            }
            fields.insert(tag, v);
            // eat comma separator, or all done if there wasn't one
            if !eat(text, b',') {
                break;
            }
        }
        // eat closing brace and warn if we didn't find one
        if !eat(text, b'}') && warn.is_none() {
            warn = Some(if text.is_empty() {
                "Missing closing brace for structure".into()
            } else {
                let part = text.slice(text.iter().take_while(|b| is_space(b)).count()..);
                let line = part.iter().position(|b| matches!(b, b'\r' | b'\n')).unwrap_or(part.len());
                let part = part.slice(..line);
                let (part, more) = if part.len() > 30 { (part.slice(..27), "...") } else { (part, "") };
                [b"Invalid structure field at '", &part[..], more.as_bytes(), b"'"].concat().into()
            });
        }
        return (Sv::hash(fields), warn);
    }
    if eat(text, b'[') {
        let mut list = Vec::new();
        loop {
            let (v, w) = inflate(text, is_json, Some(b']'), level + 1);
            warn = warn.or(w);
            if v.is_undef() {
                return (v, warn);
            }
            list.push(v);
            if !eat(text, b',') {
                break;
            }
        }
        // eat closing bracket and warn if we didn't find one
        if !eat(text, b']') && warn.is_none() {
            warn = Some("Missing closing bracket for list".into());
        }
        return (Sv::list(list), warn);
    }
    // remove leading whitespace
    *text = text.slice(text.iter().take_while(|b| is_space(b)).count()..);
    if !is_json {
        return (inflate_text(text, ket).into(), None);
    }
    if text.starts_with(b"\"") {
        *text = text.slice(1..);
        return (inflate_json_string(text), None);
    }
    if let Some(m) = rx!(r"^(true|false)\b").captures(text) {
        let val = [b"\"", &m.pstr(1).ucfirst()[..], b"\""].concat();
        *text = text.slice(m.end()..);
        return (Sv::str(val), None);
    }
    if let Some(m) = rx!(r"^([+-]?(?=\d|\.\d)\d*(\.\d*)?([Ee]([+-]?\d+))?)").captures(text) {
        let val = m.pstr(1);
        *text = text.slice(m.end()..);
        return (val.into(), None);
    }
    (Sv::str("\"\""), Some("Unknown JSON object".into()))
}

/// Read a value up to the next delimiter, which is a comma or `ket`. Characters after "|" are
/// taken as they are.
fn inflate_text(text: &mut PStr, ket: Option<u8>) -> PStr {
    let mut val = Vec::new();
    let mut i = 0;
    loop {
        match text.get(i) {
            Some(b'|') => {
                val.extend(text.get(i + 1));
                i += 2;
            }
            // (a newline at the end isn't part of the value)
            Some(b'\n') if i + 1 == text.len() => break,
            Some(b) if *b != b',' && Some(*b) != ket => {
                val.push(*b);
                i += 1;
            }
            _ => break,
        }
    }
    *text = text.slice(i..);
    val.into()
}

/// Read a JSON string after its opening quote.
fn inflate_json_string(text: &mut PStr) -> Sv {
    let mut val: Vec<u8> = Vec::new();
    while let Some(quote) = text.iter().position(|b| *b == b'"') {
        // (text before a line break stays where it is)
        let start = text[..quote].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        val.extend_from_slice(&text[start..quote]);
        *text = if start == 0 { text.slice(quote + 1..) } else { [&text[..start], &text[quote + 1..]].concat().into() };
        if val.iter().rev().take_while(|b| **b == b'\\').count() % 2 == 0 {
            break;
        }
        val.pop(); // (was an escaped quote)
        val.push(b'"');
    }
    if let Some(data) = val.strip_prefix(b"base64:") {
        return Sv::bin(decode_base64(data));
    }
    // un-escape characters in JSON string
    let mut out = Vec::with_capacity(val.len());
    let mut chars = val.iter();
    while let Some(&b) = chars.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match chars.next() {
            Some(c) => match pdata!("XMPStruct.pl/jsonEsc").lookup([*c]) {
                Some(n) => out.extend_from_slice(n.bytes()),
                None => out.extend_from_slice(&[b'\\', *c]),
            },
            None => out.push(b),
        }
    }
    Sv::str(out)
}

/// `EscapeJSON($str, $quote)`: a value in JSON format. Numbers and boolean values don't get
/// quotes, unless `quote` is set.
///
/// @perl Image::ExifTool::XMP::EscapeJSON
pub fn escape_json(val: &Sv, quote: bool) -> PStr {
    let text = &val.to_pstr();
    if !quote {
        if val.is_undef() {
            return "null".into();
        }
        let word = text.strip_suffix(b"\n").unwrap_or(text);
        // JSON boolean (true or false)
        if word.eq_ignore_ascii_case(b"true") || word.eq_ignore_ascii_case(b"false") {
            return text.to_ascii_lowercase().into();
        }
        // JSON number (see json.org for numerical format)
        // (big numbers caused problems for some JSON parsers, so be conservative)
        if is_json_number(word) {
            return text.clone();
        }
    }
    // encode JSON string in base64 if necessary
    if charset::is_utf8(text, false) < 0 {
        return [b"\"base64:", &encode_base64(text, true)[..], b"\""].concat().into();
    }
    // escape special characters, and remove all nulls
    let mut out = Vec::with_capacity(text.len() + 2);
    out.push(b'"');
    for &b in text.iter() {
        match b {
            0 => {}
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', b]),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            1..=0x1f => out.extend_from_slice(format!("\\u{b:04X}").as_bytes()),
            _ => out.push(b),
        }
    }
    out.push(b'"');
    out.into() // return the quoted string
}

/// `/^-?(\d|[1-9]\d{1,14})(\.\d{1,16})?(e[-+]?\d{1,3})?$/i`
fn is_json_number(s: &[u8]) -> bool {
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let mut s = s.strip_prefix(b"-").unwrap_or(s);
    let n = digits(s);
    if n == 0 || n > 15 || (n > 1 && s[0] == b'0') {
        return false;
    }
    s = &s[n..];
    if let Some(f) = s.strip_prefix(b".") {
        let n = digits(f);
        if n == 0 || n > 16 {
            return false;
        }
        s = &f[n..];
    }
    if let Some(e) = s.strip_prefix(b"e").or_else(|| s.strip_prefix(b"E")) {
        let e = e.strip_prefix(b"-").or_else(|| e.strip_prefix(b"+")).unwrap_or(e);
        let n = digits(e);
        return n > 0 && n <= 3 && n == e.len();
    }
    s.is_empty()
}

/// `GetLangCode($tag)`: split the name of a tag and a language code ("Title-en-US"). The code is
/// in standard case, and empty for "x-default".
///
/// @perl Image::ExifTool::XMP::GetLangCode
pub fn get_lang_code(tag: &PStr) -> (PStr, Option<PStr>) {
    let re = rx!(r"^(\w+)[-_]([a-z]{2,3}|[xi])([-_][a-z\d]{2,8}([-_][a-z\d]{1,8})*)?$"; "i");
    let Some(m) = re.captures(tag) else { return (tag.clone(), None) };
    // normalize case of language codes
    let mut lang = m[2].to_ascii_lowercase();
    let sub = &m[3];
    lang.extend(if sub.len() == 3 { sub.to_ascii_uppercase() } else { sub.to_ascii_lowercase() });
    // RFC 3066 specifies '-' as a separator
    for b in lang.iter_mut().filter(|b| **b == b'_') {
        *b = b'-';
    }
    if lang.eq_ignore_ascii_case(b"x-default") {
        lang.clear();
    }
    (m.pstr(1), Some(lang.into()))
}

// @perl Image::ExifTool::XMP::DumpStruct (not needed)

/// A property that contributes to a structure: its name, followed by the list indices after it.
pub type StructProp = Vec<PStr>;

/// A new structure for a tag, and its position among the other tags.
struct NewStruct {
    info: TagRef,
    order: f64,
}

/// Split at the last colon: `/(.+):(.+)/`
fn split_group(tag: &PStr) -> Option<(PStr, PStr)> {
    let i = tag.get(..tag.len().checked_sub(1)?)?.iter().rposition(|&b| b == b':').filter(|&i| i > 0)?;
    Some((tag.slice(..i), tag.slice(i + 1..)))
}

/// List index without the number of its digits (`substr $index, 1`)
fn list_index(index: &[u8]) -> usize {
    std::str::from_utf8(index).ok().and_then(|s| s.get(1..)?.parse().ok()).unwrap_or(0)
}

/// `RestoreStruct($et, $keepFlat)`: put structures and lists (including multi-dimensional) of
/// extracted XMP together from the flattened tags. The original tags are removed, unless
/// `keep_flat` is set.
///
/// @perl Image::ExifTool::XMP::RestoreStruct
pub fn restore_struct(et: &mut ExifTool, keep_flat: bool) {
    require(FILE);
    let in_struct = et.tag_extra.iter().filter(|(_, x)| x.struct_props.is_some());
    let mut keys: Vec<PStr> = in_struct.map(|(k, _)| k.clone()).collect();
    let order = |et: &ExifTool, key: &PStr| et.file_order.get(key).copied().unwrap_or(0.0);
    keys.sort_by(|a, b| order(et, a).total_cmp(&order(et, b)));

    // structures and lists by the address of the definition of their tag
    let mut structs: FxIndexMap<usize, Sv> = FxIndexMap::default();
    let mut new_structs: FxHashMap<usize, NewStruct> = FxHashMap::default();
    // lists which may have undefined items
    let mut lists: Vec<Sv> = Vec::new();
    let mut list_addrs = FxHashSet::default();
    // key of the tag for a list
    let mut list_keys: FxHashMap<PStr, PStr> = FxHashMap::default();
    for key in keys {
        // (don't re-use)
        let Some(props) = et.tag_extra.get_mut(&key).and_then(|x| x.struct_props.take()) else { continue };
        let Some(info) = et.tag_info.get(&key).cloned() else { continue }; // tagInfo for flattened tag
        if props.len() > MAX_LEVELS {
            continue; // (ExifTool has no limit)
        }
        let Some(top) = structure_tag(et, &info, &props) else { continue };
        let id = addr(&top);
        let val = et.value.get(&key).cloned().unwrap_or_default();
        let value = structs.get(&id).cloned().unwrap_or_default();
        let old = value.clone();
        let mut builder = Builder { value, lists: Vec::new() };
        let result = builder.add(&info, props, val);
        for l in builder.lists {
            if list_addrs.insert(l.addr()) {
                lists.push(l);
            }
        }
        structs.insert(id, builder.value.clone());
        if let Err(e) = result {
            // this may happen if we have a structural error in the XMP
            // (like an improperly contained list for example)
            if !et.flag("NO_STRUCT_WARN") {
                let ns = info.str("Namespace").filter(PStr::truthy);
                let ns = ns.or_else(|| info.table()?.namespace()).unwrap_or_default();
                let text = format!("Error {e} placing ");
                let name = [text.as_bytes(), &ns, b":", &info.id().to_pstr(), b" in structure or list"].concat();
                et.warn_minor(name, 1);
            }
            if !old.truthy() {
                structs.shift_remove(&id);
            }
        } else if Rc::ptr_eq(&info, &top) {
            // just a regular list tag (or an empty structure)
            if old.truthy() {
                // keep tag with lowest numbered key (well, not exactly, since
                // "Tag (10)" is lt "Tag (2)", but at least "Tag" is lt
                // everything else, and this is really what we care about)
                if let Some(k) = list_keys.get(&old.to_pstr()).cloned() {
                    // (there is none for an empty structure)
                    let (first, second) = (order(et, &k), order(et, &key));
                    if k < key {
                        // keep lowest file order
                        if first > second {
                            et.file_order.insert(k, second);
                        }
                        et.delete_tag(&key);
                        continue;
                    }
                    if second > first {
                        et.file_order.insert(key.clone(), first);
                    }
                    et.delete_tag(&k); // remove tag with greater copy number
                }
            }
            // replace existing value with new list
            list_keys.insert(builder.value.to_pstr(), key.clone()); // save key for this list tag
            et.value.insert(key, builder.value);
        } else {
            // save definition and file order
            // (set file order to just before the first associated flattened tag)
            let order = order(et, &key);
            let new = new_structs.entry(id).or_insert_with(|| NewStruct { info: top, order: order - 0.5 });
            if new.order > order {
                new.order = order - 0.5;
            }
            // preserve original flattened tags if requested
            let extra = et.tag_extra.get_mut(&key).filter(|_| keep_flat);
            match extra {
                Some(x) if x.no_list.is_some() => {
                    // restore list behaviour of this flattened tag
                    let list = x.no_list.take().map_or(Sv::Undef, Sv::list);
                    et.value.insert(key, list);
                }
                Some(x) if !x.no_list_del => {}
                // delete the flattened tag, or this tag if its value was included in another list
                None if keep_flat => {}
                _ => et.delete_tag(&key),
            }
        }
    }
    // fill in undefined items in lists.  In theory, undefined list items should
    // be fine, but in practice the calling code may not check for this (and
    // historically this wasn't necessary, so do this for backward compatibility)
    for list in &lists {
        if let Sv::Array(l) = list {
            for v in l.borrow_mut().iter_mut().filter(|v| v.is_undef()) {
                *v = Sv::str("");
            }
        }
    }
    // make a list of all new structures we generated
    let mut new: Vec<(NewStruct, Sv)> =
        structs.into_iter().filter_map(|(id, v)| Some((new_structs.remove(&id)?, v))).collect();
    // save new structures in the same order they were read from file
    new.sort_by(|(a, _), (b, _)| a.order.total_cmp(&b.order));
    for (NewStruct { info, order }, val) in new {
        // test to see if a tag for this structure has already been generated
        // (this could happen only if one of the structures in a list was empty)
        let mut key = info.name();
        let mut found = false;
        if et.value.get(&key).is_some_and(Sv::truthy) {
            let id = val.to_pstr();
            let is_copy = |k: &PStr| *k == key || k.strip_prefix(&key[..]).is_some_and(is_copy_number);
            found = et.value.iter().any(|(k, v)| is_copy(k) && v.is_ref() == val.is_ref() && v.to_pstr() == id);
        }
        if !found {
            // otherwise, generate a new tag for this structure
            let Some(k) = et.found_tag(&info, "") else { continue };
            et.value.insert(k.clone(), val);
            key = k;
        }
        et.file_order.insert(key, order);
    }
}

/// `/^ \(\d+\)$/`
fn is_copy_number(s: &[u8]) -> bool {
    let n = s.strip_prefix(b" (").and_then(|s| s.strip_suffix(b")"));
    n.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
}

/// Definition of the tag for the outermost structure of a flattened tag (or of the tag itself if
/// it isn't in a structure). A tag for an unknown structure is added to the table.
fn structure_tag(et: &mut ExifTool, info: &TagRef, props: &[StructProp]) -> Option<TagRef> {
    if props.len() == 1 {
        return Some(info.clone()); // normal list tag
    }
    let table = info.table()?;
    let tag = props.first()?.first()?;
    // this could happen for invalid XMP containing mixed lists
    // (or for something like this -- what should we do here?:
    // <meta:user-defined meta:name="License">test</meta:user-defined>)
    let warn_no_structure = |et: &mut ExifTool, name: Option<PStr>| {
        if !et.flag("NO_STRUCT_WARN") {
            let name = name.unwrap_or_else(|| {
                num::warn_undef("concatenation (.) or string");
                PStr::EMPTY
            });
            et.warn([&name[..], b" is not a structure!"].concat());
        }
    };
    if let Some(entry) = table.entry(tag) {
        let info = entry.single()?.clone(); // (just to be safe)
        if !info.flag("Struct") {
            warn_no_structure(et, Some(info.name()));
            return None;
        }
        return Some(info);
    }
    // (the attributes of a table aren't tags, but ExifTool finds them here)
    match table.attribute(&tag.into()) {
        Some(Sv::Hash(_)) => {
            warn_no_structure(et, None);
            return None;
        }
        Some(v) if v.truthy() => return None,
        _ => {}
    }
    // create new entry in tag table for this structure
    let mut g1 = Some(table.group(0)).filter(PStr::truthy).unwrap_or_else(|| "XMP".into());
    let mut name = tag.clone();
    // tag keys will have a group 1 prefix when coming from import of XML from -X option
    if let Some((ns, n)) = split_group(tag) {
        name = n;
        // remove leading "XMP-" if it exists because we add it later
        let ns = ns.strip_prefix(b"XMP-").map_or_else(|| ns.clone(), PStr::from);
        g1 = [&g1[..], b"-", &std_ns(&ns)].concat().into();
    }
    let new = crate::taginfo! { "Name" => name.ucfirst() };
    new.set_groups(Rc::new(Groups::new(None, Some(g1), None)));
    new.set_struct_table(Some(unknown_struct()));
    Some(add_tag_to_table(table, tag, new, false))
}

/// Adds values to a structure or list.
struct Builder {
    /// The structure or list itself.
    value: Sv,
    /// All lists that were changed.
    lists: Vec<Sv>,
}

/// Where a value belongs.
enum Place {
    /// The structure or list for the tag.
    Top,
    /// A field of a structure.
    Field(Sv, PStr),
    /// An item of a list.
    Item(Sv, usize),
}

impl Builder {
    fn get(&self, place: &Place) -> Sv {
        match place {
            Place::Top => self.value.clone(),
            Place::Field(s, name) => s.as_hash().and_then(|h| h.get(name).cloned()).unwrap_or_default(),
            Place::Item(l, i) => l.at(*i),
        }
    }

    fn set(&mut self, place: &Place, val: Sv) -> Sv {
        match place {
            Place::Top => self.value = val.clone(),
            Place::Field(s, name) => {
                if let Sv::Hash(h) = s {
                    h.borrow_mut().insert(name.clone(), val.clone());
                }
            }
            Place::Item(l, i) => {
                if let Sv::Array(a) = l {
                    let mut a = a.borrow_mut();
                    if a.len() <= *i {
                        a.resize(i + 1, Sv::Undef);
                    }
                    a[*i] = val.clone();
                }
            }
        }
        val
    }

    /// Walk through the stored structure property information to rebuild this structure.
    /// Returns an error number if there is something else at this place.
    fn add(&mut self, info: &TagRef, props: Vec<StructProp>, val: Sv) -> Result<(), i64> {
        // (fyi: 'lang-alt' Writable type will be valid even if tag is not pre-defined)
        let is_lang_alt = info.writable().is_some_and(|w| w == "lang-alt");
        let lang = info.lang_code().filter(PStr::truthy);
        let mut place = Place::Top;
        let mut props = props.into_iter().peekable();
        while let Some(mut prop) = props.next() {
            let is_last = props.peek().is_none();
            // (the name of a top-level tag isn't used)
            if let Place::Field(s, _) = place {
                let name = prop.first().cloned().unwrap_or_default();
                // tag in variable-namespace tables will have a leading
                // XMP namespace on the tag name.  In this case, add
                // the corresponding group1 name to the tag ID.
                let name = match split_group(&name) {
                    Some((ns, name)) => [b"XMP-", &std_ns(&ns)[..], b":", &name.ucfirst()].concat().into(),
                    None => name.ucfirst(),
                };
                place = Place::Field(s, name);
            }
            let mut index = prop.get(1).cloned();
            if index.is_some() && is_last {
                // ignore this list if it is a simple lang-alt tag
                if is_lang_alt {
                    prop.pop(); // remove lang-alt index
                    if prop.len() < 2 {
                        index = None;
                    }
                }
                // add language code if necessary
                if let (Some(lang), Place::Field(s, name)) = (&lang, &place) {
                    place = Place::Field(s.clone(), [&name[..], b"-", lang].concat().into());
                }
            }
            let next = self.get(&place);
            let inner = if let Some(index) = index {
                // the field is a list
                let mut list = match &next {
                    Sv::Array(_) => next,
                    v if v.truthy() => return Err(2),
                    _ => self.set(&place, Sv::list(Vec::new())),
                };
                let mut index = list_index(&index); // remove digit count
                let mut next = list.at(index);
                // descend into multi-dimensional lists
                for i in prop.iter().skip(2) {
                    if next.truthy() {
                        if !next.is_array() {
                            break;
                        }
                        list = next;
                    } else {
                        self.lists.push(list.clone());
                        list = self.set(&Place::Item(list, index), Sv::list(Vec::new()));
                    }
                    next = list.at(index);
                    index = list_index(i);
                }
                if next.is_hash() {
                    next // continue building sub-structure
                } else {
                    self.lists.push(list.clone());
                    let place = Place::Item(list, index);
                    if is_last {
                        self.set(&place, val);
                        return Ok(());
                    }
                    self.set(&place, Sv::hash(Hv::new()))
                }
            } else if next.truthy() {
                if !next.is_hash() {
                    return Err(3);
                }
                next
            } else if is_last {
                self.set(&place, val);
                return Ok(());
            } else {
                self.set(&place, Sv::hash(Hv::new()))
            };
            place = Place::Field(inner, PStr::EMPTY);
        }
        Ok(())
    }
}

/// `ConvertStruct($et, $tagInfo, $value, $type)`: convert the values of the fields of a
/// structure, or of a list of structures. Undefined fields are left out.
///
/// @perl Image::ExifTool::XMP::ConvertStruct
pub fn convert_struct(et: &mut ExifTool, info: &TagRef, value: &Sv, ty: ValueType) -> Sv {
    require(FILE);
    convert_fields(et, info, value, ty, None)
}

/// `parent` is the ID of the flattened tag for the structure.
fn convert_fields(et: &mut ExifTool, info: &TagRef, value: &Sv, ty: ValueType, parent: Option<&PStr>) -> Sv {
    let _call = perl::enter("Image::ExifTool::XMP::ConvertStruct");
    match value {
        Sv::Hash(h) => {
            let h = h.borrow().clone();
            let table = info.table();
            let parent = parent.filter(|p| !p.is_empty()).cloned().unwrap_or_else(|| info.id().to_pstr());
            let is_ordered = h.contains_key(&b"_ordered_keys_"[..]);
            let mut out = Hv::new();
            let mut keys = Vec::new();
            for key in ordered_keys(&h) {
                let mut id: PStr = [&parent[..], &key.ucfirst()].concat().into();
                let mut flat = table.and_then(|t| t.info(&id));
                if flat.is_none() {
                    // handle variable-namespace structures
                    if let Some((ns, name)) = split_namespace(&key) {
                        id = [ns, &parent, &PStr::from(name).ucfirst()].concat().into();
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

    fn hash(fields: &[(&str, Sv)]) -> Sv {
        Sv::hash(fields.iter().map(|(k, v)| ((*k).into(), v.clone())).collect())
    }

    #[test]
    fn serialize_structures() {
        let mut et = ExifTool::new();
        let list = Sv::list(vec!["p]q".into(), Sv::Undef, " z".into()]);
        let val = hash(&[("a", "x,y".into()), ("b", "[1]".into()), ("c", list), ("d", hash(&[("e", "a}b|".into())]))]);
        assert_eq!(serialize_struct(&et, &val), "{a=x|,y,b=|[1],c=[p|]q,,| z],d={e=a|}b||}}");
        assert_eq!(serialize_struct(&et, &Sv::list(vec!["{x".into(), "a}b".into()])), "[|{x,a}b]");
        assert_eq!(serialize_struct(&et, &Sv::bin("abc,d")), "abc|,d");
        let list = Sv::list(vec!["t\tn\nr\r\x01\x7f\0z".into(), Sv::Undef, "TRUE".into()]);
        let binary = hash(&[("e", Sv::str(b"\xff\xfe"))]);
        let val = hash(&[("a", "x\"y\\".into()), ("1", "2.5".into()), ("c", list), ("d", binary)]);
        et.set_option("StructFormat", "JSON");
        let json = r#"{1:2.5,"a":"x\"y\\","c":["t\tn\nr\r\u0001?z",null,true],"d":{"e":"base64://4="}}"#;
        assert_eq!(serialize_struct(&et, &val), json.replace('?', "\x7f"));
        et.set_option("StructFormat", "JSONQ");
        let json = r#"{1:"2.5","a":"x\"y\\","c":["t\tn\nr\r\u0001?z",null,"TRUE"],"d":{"e":"base64://4="}}"#;
        assert_eq!(serialize_struct(&et, &val), json.replace('?', "\x7f"));
    }

    #[test]
    fn json_values() {
        for s in ["1.5", "-3", "1e5", "123456789012345", "0"] {
            assert_eq!(escape_json(&s.into(), false), s);
        }
        for s in ["01", "1e1234", "1234567890123456", ".5", "a/b", "1.", "-", ""] {
            assert_eq!(escape_json(&s.into(), false), format!("\"{s}\""));
        }
        assert_eq!(escape_json(&"True".into(), false), "true");
        assert_eq!(escape_json(&"-12".into(), true), "\"-12\"");
        assert_eq!(escape_json(&Sv::Undef, false), "null");
        assert_eq!(escape_json(&Sv::Undef, true), "\"\"");
    }
}
