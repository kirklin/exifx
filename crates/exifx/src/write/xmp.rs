// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing XMP.
//!
//! XMP is never edited in place. All properties are read into a list ([`Capture`]), which is
//! changed ([`change`]) and written as new XML ([`serialize`]). The key of a property is its path:
//! the names of all elements that contain it below `rdf:Description`, separated by slashes. The
//! number after the name of a list item is its index with the number of digits in front ("10",
//! "11", ... "19", "210"), so that the items are in the right order when the paths are sorted.

mod change;
pub(crate) mod path;
mod serialize;

use crate::rx;
use crate::engine::{addr, convert, ExifTool};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{TagId, TagInfo, TagRef};
use crate::engine::value::ValueType;
use crate::formats::xmp::{
    convert_rational, convert_xmp_date, escape_xml, get_xmp_tag_id, is_description, ns_uri, process_xmp,
    register_namespace, std_ns, strip_pattern, unescape_xml, Attrs, Capture, NsMap,
};
use crate::formats::xmp_struct::{add_new_struct, check_struct, delete_struct, inflate_struct};
use crate::tables::xmp::STD_PATH;
use crate::value::{num, Hv, LookUp, Str, Value};
use crate::warnings::warn;
use crate::write::new_value::NvRef;
use crate::write::values::rationalize;
use change::Changes;
use serialize::Serializer;
use std::collections::btree_map::Entry;

// Headers and trailers of a packet, of XML, of the element for XMP, and of RDF.
const PACKET_OPEN: &str = "<?xpacket begin='\u{feff}' id='W5M0MpCehiHzreSzNTczkc9d'?>\n";
const PACKET_CLOSE_READ: &str = "<?xpacket end='r'?>";
const PACKET_CLOSE_WRITE: &str = "<?xpacket end='w'?>";
const XML_OPEN: &str = "<?xml version='1.0' encoding='UTF-8'?>\n";
const XMP_OPEN: &str = "<x:xmpmeta xmlns:x='adobe:ns:meta/'";
const XMP_CLOSE: &str = "</x:xmpmeta>\n";
const RDF_OPEN: &str = "<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n";
const RDF_CLOSE: &str = "</rdf:RDF>\n";

// ---- values ---------------------------------------------------------------------------------

/// Check a packet of XMP, and set read (`r`) or read/write (`w`) mode. The header and trailer of the packet are added if necessary. Returns true if the XMP is
/// good.
pub fn validate_xmp(xmp: &mut Str, mode: char) -> bool {
    // remove leading comment if it exists
    if let Some(new) = rx!(r"^\s*<!--.*?-->\s*"; "s").replace(xmp, |_| Str::EMPTY) {
        *xmp = new;
    }
    if !rx!(r"^\0*<\0*\?\0*x\0*p\0*a\0*c\0*k\0*e\0*t").is_match(xmp) {
        if !rx!("^<x(mp)?:x[ma]pmeta").is_match(xmp) {
            return false;
        }
        // add required xpacket header/trailer
        *xmp = [PACKET_OPEN.as_bytes(), xmp, PACKET_CLOSE_WRITE.as_bytes()].concat().into();
    }
    let start = xmp.len().saturating_sub(32);
    // check for proper xpacket trailer and set r/w mode if necessary
    let end = rx!(r#"(e\0*n\0*d\0*=\0*['"]\0*)([rw])(\0*['"]\0*\?\0*>)"#);
    let Some(pos) = end.captures(&xmp[start..]).and_then(|m| Some(start + m.span(2)?.start)) else { return false };
    if xmp[pos] != mode as u8 {
        let mut data = xmp.to_vec();
        data[pos] = mode as u8;
        *xmp = data.into();
    }
    true
}

/// Date and time in the format of XMP for one in the format of EXIF, or
/// `None` if it isn't valid. (The format of XMP is accepted as well.)
pub fn format_xmp_date(val: &Str) -> Option<Str> {
    const TIME: &str = r"(\d{2}:\d{2}(?::\d{2}(?:\.\d*)?)?)(.*)";
    let find = |pattern: &str| crate::regex::Regex::cached(pattern.replace("TIME", TIME).as_bytes(), "").ok()?.captures(val);
    let (mut out, zone) = if let Some(m) =
        find(r"(\d{4}):(\d{2}):(\d{2}) TIME").or_else(|| find(r"(\d{4})-(\d{2})-(\d{2})TTIME"))
    {
        ([&m[1], b"-", &m[2], b"-", &m[3], b"T", &m[4]].concat(), m.str(5))
    } else if rx!(r"^\s*\d{4}(:\d{2}){0,2}\s*$").is_match(val) {
        // this is just a date (YYYY, YYYY-mm or YYYY-mm-dd)
        (val.iter().map(|&b| if b == b':' { b'-' } else { b }).collect(), Str::EMPTY)
    } else {
        // this is just a time
        let m = find(r"^\s*TIME\s*$")?;
        (m[1].to_vec(), m.str(2))
    };
    if zone.truthy() {
        if !rx!(r"^(Z|[+-]\d{2}:\d{2})$").is_match(&zone) {
            return None;
        }
        out.extend_from_slice(&zone);
    }
    Some(out.into())
}

/// Check a value before it is written, and convert it to the format of XMP. Returns an error message if it isn't valid. The type of the
/// conversion matters only for boolean values.
///
/// (Structures are copied, to avoid conflicts with calling code.)
pub fn check_xmp(et: &mut ExifTool, tag: &TagRef, val: &mut Value, ty: Option<ValueType>) -> Option<Str> {
    if let Some(fields) = tag.struct_table() {
        return check_structures(et, tag, val, fields);
    }
    let format = tag.writable().filter(Str::truthy).unwrap_or_default();
    match &format[..] {
        // (if no format specified, value is a simple string)
        b"" | b"string" | b"lang-alt" => *val = check_text(et, val.to_str()).into(),
        b"rational" => {
            // make sure the value is a valid floating point number
            // (allow 'inf' and 'undef' rational values)
            let is_valid = convert::is_float(val) || {
                let text = val.to_str();
                text == "inf" || text == "undef" || convert::is_rational(&text)
            };
            if !is_valid {
                return Some("Not a floating point number".into());
            }
            let (n, d) = rationalize(val, 0xffff_ffff);
            *val = [&n.to_str()[..], b"/", &d.to_str()].concat().into();
        }
        b"real" => {
            if !convert::is_float(val) {
                return Some("Not a floating point number".into());
            }
        }
        b"integer" => {
            // make sure the value is integer
            // (converting to 'int' would remove leading '+')
            let text = val.to_str();
            if !convert::is_int(&text) {
                if !convert::is_hex(&text) {
                    return Some("Not an integer".into());
                }
                *val = num::hex(&text);
            }
        }
        b"date" => match format_xmp_date(&val.to_str()).filter(Str::truthy) {
            Some(date) => *val = date.into(),
            None => return Some("Invalid date/time (use YYYY:mm:dd HH:MM:SS[.ss][+/-HH:MM|Z])".into()),
        },
        b"boolean" => {
            // (allow lower-case 'true' and 'false' if not setting PrintConv value)
            let keep = !matches!(ty, None | Some(ValueType::PrintConv));
            let text = val.to_str();
            let has_false = text.windows(5).any(|w| w.eq_ignore_ascii_case(b"false"));
            let is_no = text.strip_suffix(b"\n").unwrap_or(&text).eq_ignore_ascii_case(b"no");
            let (lower, value) =
                if !text.truthy() || has_false || is_no { ("false", "False") } else { ("true", "True") };
            if !(keep && text == lower) {
                *val = value.into();
            }
        }
        b"1" => {
            // this is the entire XMP data block
            let mut xmp = val.to_str();
            if !validate_xmp(&mut xmp, 'w') {
                return Some("Invalid XMP data".into());
            }
            *val = xmp.into();
        }
        _ => return Some([b"Unknown XMP format: ", &format[..]].concat().into()),
    }
    None
}

/// Check a new value for a tag of XMP: this is the function of the tables.
pub fn check_xmp_value(et: &mut ExifTool, tag: &TagRef, val: &mut Value) -> Option<Str> {
    let ty = et.w.check_type;
    check_xmp(et, tag, val, ty)
}

/// Text in UTF-8 without invalid characters.
fn check_text(et: &mut ExifTool, text: Str) -> Str {
    if et.options.charset.to_str() != "UTF8" {
        // convert from Charset to UTF-8 if necessary
        return if text.is_ascii() { text } else { et.encode(&text, "UTF8", crate::engine::charset::TextOrder::Current) };
    }
    // translate invalid XML characters to "."
    let is_invalid = |b: u8| matches!(b, 0..=8 | 11 | 12 | 14..=31);
    let mut text = if text.iter().any(|&b| is_invalid(b)) {
        text.iter().map(|&b| if is_invalid(b) { b'.' } else { b }).collect::<Vec<u8>>().into()
    } else {
        text
    };
    // fix any malformed UTF-8 characters
    if crate::engine::charset::fix_utf8(&mut text, None) && !et.flag("WarnBadUTF8") {
        et.warn("Malformed UTF-8 character(s)");
        et.set("WarnBadUTF8", 1);
    }
    text
}

/// Check the value of a tag which is a structure, or a list of structures.
fn check_structures(et: &mut ExifTool, tag: &TagRef, val: &mut Value, fields: Table) -> Option<Str> {
    const BAD: &str = "Improperly formed structure";
    let mut warning = None;
    if !matches!(val, Value::Hash(_) | Value::Array(_)) {
        let mut text = val.to_str();
        (*val, warning) = inflate_struct(et, &mut text);
        // expect a structure HASH ref or ARRAY of structures
        if !matches!(val, Value::Hash(_) | Value::Array(_)) {
            if val.to_str().is_empty() {
                *val = Value::hash(Hv::new()); // allow empty structures
                return None;
            }
            return Some(BAD.into());
        }
    }
    let mut error = None;
    if let Value::Array(items) = val {
        if !tag.is_list() {
            return Some("Not a list tag".into());
        }
        let mut copy = items.borrow().clone(); // copy the list for ExifTool to use
        for item in &mut copy {
            if !item.is_hash() {
                let mut text = item.to_str();
                let w;
                (*item, w) = inflate_struct(et, &mut text); // deserialize structure
                warning = w.filter(Str::truthy).or(warning);
                if item.is_hash() {
                    continue; // (the fields aren't checked)
                }
                error = Some(BAD.into());
                break;
            }
            let checked = check_struct(et, item, fields);
            (*item, error) = split_result(checked);
            if error.is_some() {
                break;
            }
        }
        *val = Value::list(copy); // return the copy
    } else {
        let checked = check_struct(et, val, fields);
        (*val, error) = split_result(checked);
    }
    if let Some(w) = warning.filter(Str::truthy) {
        et.w.check_warn = Some(w);
    }
    error
}

/// Value and error message.
fn split_result(r: Result<Value, Str>) -> (Value, Option<Str>) {
    match r {
        Ok(v) => (v, None),
        Err(e) => (Value::Undef, Some(e)),
    }
}

// ---- property paths -----------------------------------------------------------------------------

/// Property path of a tag, or `None` if its namespace isn't known.
pub fn get_property_path(tag: &TagRef) -> Option<Str> {
    if !tag.flag("PropertyPath") {
        if let Some(table) = tag.table() {
            set_property_path(table, &tag.id());
        }
    }
    tag.str("PropertyPath").filter(Str::truthy)
}

/// Set the property path of a tag, and those of all fields if
/// it is a structure. Flattened tags are added if they don't exist.
pub fn set_property_path(table: Table, id: &TagId) {
    let Some(tag) = table.info(id) else { return };
    // don't override existing main table entry if already set by a Struct
    if tag.flag("PropertyPath") {
        return;
    }
    // use the property path of the original tag if this is an alternate-language tag
    if let Some(src) = tag.source() {
        if let Some(path) = get_property_path(&src) {
            tag.set("PropertyPath", path);
            return;
        }
    }
    // set property path for all flattened tags in structure if necessary
    let mut root = tag.parent();
    while let Some(parent) = root.as_ref().and_then(|t| t.parent()) {
        root = Some(parent);
    }
    if let Some(root) = root {
        set_property_path(table, &root.id());
        if tag.flag("PropertyPath") {
            return;
        }
        warn([b"Internal Error: Didn't set path from root for ", &id.to_str()[..], b"\n"].concat());
        warn("(Is the Struct NAMESPACE defined?)\n");
    }
    if let Some(path) = add_property(table, table, &tag, id, None, &[]) {
        tag.set("PropertyPath", path);
    }
}

/// Set the property path of a structure field in its flattened tag. `parent` is the ID of the tag
/// for the structure, and `props` its property path.
fn set_field_path(table: Table, fields: Table, id: &TagId, parent: &Str, props: &[Str]) {
    let Some(field) = fields.info(id) else { return };
    let flat_id = flat_id(parent, id);
    let flat = match table.entry(&flat_id) {
        Some(e) => match e.single() {
            Some(t) if !t.flag("PropertyPath") => t.clone(),
            _ => return,
        },
        None if props.len() > 50 => return, // avoid deep recursion
        None => {
            // flattened tag doesn't exist, so create it now
            // (could happen if we were just writing a structure)
            let flat = TagInfo::new(flat_id.ucfirst());
            flat.set_flat(1);
            add_tag_to_table(table, flat_id, flat, false)
        }
    };
    if let Some(path) = add_property(table, fields, &field, id, Some(parent), props) {
        flat.set("PropertyPath", path);
    }
}

/// ID of the flattened tag for a field.
fn flat_id(parent: &Str, id: &TagId) -> Str {
    [&parent[..], &id.to_str().ucfirst()].concat().into()
}

/// The property path of a tag, or of a structure field, after setting those of its own fields.
fn add_property(
    table: Table,
    fields: Table,
    tag: &TagRef,
    id: &TagId,
    parent: Option<&Str>,
    props: &[Str],
) -> Option<Str> {
    let ns = tag.str("Namespace").filter(Str::truthy).or_else(|| fields.namespace().filter(Str::truthy));
    let Some(ns) = ns else {
        warn([b"No namespace for ", &id.to_str()[..], b"\n"].concat());
        return None;
    };
    let mut props = props.to_vec();
    let mut name = [&ns[..], b":", &id.to_str()].concat();
    // (undefined, or 1 if all items are in the same element)
    let list = tag.list().filter(|l| l.truthy() && *l != "1");
    let add_list = |props: &mut Vec<Str>, kind: &[u8]| {
        props.push([b"rdf:", kind].concat().into());
        props.push("rdf:li 10".into());
    };
    // lang-alt lists are handled specially, signified by Writable='lang-alt'
    if tag.writable().is_some_and(|w| w == "lang-alt") {
        // remove language code from property path if it exists
        if let Some(lang) = tag.lang_code().filter(Str::truthy) {
            if name.ends_with(&[b"-", &lang[..]].concat()) {
                name.truncate(name.len() - lang.len() - 1);
            }
        }
        props.push(name.into());
        // handle lists of lang-alt lists (eg. XMP-plus:Custom tags)
        if let Some(list) = list {
            add_list(&mut props, &list);
        }
        add_list(&mut props, b"Alt");
    } else {
        props.push(name.into());
        // add required properties if this is a list
        if let Some(list) = list {
            add_list(&mut props, &list);
        }
    }
    // set PropertyPath for all flattened tags of this structure if necessary
    if let Some(structure) = tag.struct_table() {
        // must test NoSubStruct flag to avoid infinite recursion
        let is_last = |p: &Str| p.len() > 500 || table.info(p).is_some_and(|t| t.flag("NoSubStruct"));
        if !parent.is_some_and(is_last) {
            // make sure the structure namespace has been registered
            register_namespace(structure);
            let full_id = parent.map_or_else(|| id.to_str(), |p| flat_id(p, id));
            for field in structure.keys() {
                // ignore any lang-alt fields we may have added
                let is_lang = |t: TagRef| t.lang_code().is_some_and(|l| l.truthy());
                if !structure.info(&field).is_some_and(is_lang) {
                    set_field_path(table, structure, &field, &full_id, &props);
                }
            }
        }
    }
    Some(path::join(&props))
}

/// Use the same namespace prefixes as the file. (The
/// specification of XMP only suggests 'preferred' namespace prefixes.)
pub(crate) fn conform_path(used: &NsMap, path: &Str) -> Str {
    let props = path.split(|&b| b == b'/').map(|prop| {
        // (the prefix has at least one character)
        let colon = prop.iter().skip(1).position(|&b| b == b':').map(|i| i + 1);
        let Some((ns, name)) = colon.map(|i| prop.split_at(i)) else { return prop.to_vec() };
        if used.get(ns).is_some_and(Str::truthy) {
            return prop.to_vec();
        }
        let Some(uri) = ns_uri(ns).filter(Str::truthy) else {
            warn([b"No URI for namespace prefix ", ns, b"!\n"].concat());
            return prop.to_vec();
        };
        match used.iter().find(|(_, u)| **u == uri) {
            Some((ns2, _)) => [&ns2[..], name].concat(), // use the existing namespace prefix instead of ours
            None => prop.to_vec(),
        }
    });
    props.collect::<Vec<_>>().join(&b'/').into()
}

/// Called by the XML parser for each property while XMP is read in order to change it.
pub fn capture_xmp(et: &mut ExifTool, props: &mut Vec<Str>, val: &Str, attrs: Attrs) {
    if props.len() <= 2 {
        return;
    }
    if props[0] == "rdf:RDF" && is_description(&props[1]) {
        // set flag so we don't write x:xmpmeta element
        et.xmp().no_xmpmeta = true;
        // add missing x:xmpmeta element
        props.insert(0, "x:xmpmeta".into());
    }
    if !((props[0] == "x:xmpmeta" || props[0] == "x:xapmeta") && props[1] == "rdf:RDF" && is_description(&props[2])) {
        let msg = [b"Improperly enclosed XMP property: ", &path::join(props)[..]].concat();
        et.xmp().error = Some(msg.into());
        return;
    }
    // no properties to save yet if this is just the description
    let [_, _, _, .., last] = &props[..] else { return };
    let parent = &props[props.len() - 2];
    // ignore empty list properties
    if matches!(&last[..], b"rdf:Bag" | b"rdf:Seq" | b"rdf:Alt") {
        et.warn_minor([b"Ignored empty ", &last[..], b" list for ", parent].concat(), 1);
        return;
    }
    // save information about this property
    let path = path::join(&props[3..]);
    let state = et.xmp();
    match state.capture.get_or_insert_default().entry(path) {
        Entry::Occupied(entry) => {
            state.error = Some([b"Duplicate XMP property: ", &entry.key()[..]].concat().into());
        }
        Entry::Vacant(entry) => _ = entry.insert((val.clone(), attrs)),
    }
}

// ---- spherical video ------------------------------------------------------------------------------

/// Read SphericalVideoXML (see the
/// documentation of the XMP-GSpherical tags).
pub fn process_gspherical(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    // extract SphericalVideoXML as a block if requested
    if et.req_tag_lookup.contains(&b"sphericalvideoxml"[..]) {
        let data = dir.data();
        et.found_tag("SphericalVideoXML", data.slice(data.len().min(16)..));
    }
    process_xmp(et, dir, table)
}

/// Write SphericalVideoXML with the functions for XMP.
pub fn write_gspherical(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<Str> {
    dir.set("Compact", 1);
    let data = dir.data();
    if data.truthy() {
        // make it look like XMP for writing
        // (the pattern in the header was probably meant for something else, but it doesn't matter)
        let header = "<?xpacket begin='.*?' id='W5M0MpCehiHzreSzNTczkc9d'?>\n<x:xmpmeta xmlns:x='adobe:ns:meta/'>\
                      <rdf:RDF";
        let xmp = replace(&data, rx!("<rdf:SphericalVideo"), header);
        let xmp = replace(&xmp, rx!(r"\s*xmlns:GSpherical"; "s"), ">\n<rdf:Description xmlns:GSpherical");
        let xmp = replace(&xmp, rx!("</rdf:SphericalVideo>"), "</rdf:Description>");
        let xmp: Str = [&xmp[..], b"</rdf:RDF></x:xmpmeta><?xpacket end='w'?>"].concat().into();
        dir.dir_len = Some(xmp.len() as i64 - dir.start());
        dir.data_pt = Some(xmp);
    }
    let xmp = write_xmp(et, dir, table)?;
    if !xmp.truthy() {
        return Some(xmp);
    }
    // change back to rdf:SphericalVideo structure
    let xmp = replace(&xmp, rx!(r"^<\?xpacket begin.*?<rdf:RDF"; "s"), "<rdf:SphericalVideo\n");
    let xmp = replace(&xmp, rx!(r">\s*<rdf:Description rdf:about=''\s*"), "\n ");
    let end = rx!(r"\s*</rdf:Description>\s*(</rdf:RDF>)"; "s");
    let xmp = replace(&xmp, end, "\n</rdf:SphericalVideo></rdf:RDF>");
    Some(replace(&xmp, rx!(r"\s*</rdf:RDF>\s*</x:xmpmeta>.*"; "s"), ""))
}

/// The rest of the URI of a namespace in the RDF/XML output of ExifTool.
fn exiftool_uri(uri: &[u8]) -> Option<&[u8]> {
    strip_pattern(uri, b"http://ns.exiftool.ca/").or_else(|| strip_pattern(uri, b"http://ns.exiftool.org/"))
}

/// Replace the first match of a pattern.
fn replace(s: &Str, pattern: &crate::regex::Regex, new: &'static str) -> Str {
    pattern.replace(s, |_| Str::from_static(new.as_bytes())).unwrap_or_else(|| s.clone())
}

// ---- the XMP as a whole -----------------------------------------------------------------------------------

/// What [`rewrite`] did.
enum Outcome {
    /// The new XMP.
    New(Str),
    /// Nothing to change.
    Same,
    /// The XMP can't be written.
    Failed,
    /// This isn't an XMP file, or it is damaged.
    Invalid,
    /// The file has been written already.
    Done(i64),
}

/// Change the information in an XMP file. Returns 1 on success, 0 if
/// this isn't a valid XMP file, or -1 on write error.
pub fn write_xmp_file(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    let data = match rewrite(et, dir, Table::none()) {
        Outcome::New(data) => Some(data),
        Outcome::Same => dir.data_pt.clone(), // just rewrite original XMP
        Outcome::Failed => return -1,
        Outcome::Invalid => return 0,
        Outcome::Done(result) => return result,
    };
    let is_written = |d: Str| dir.out_file.as_ref().is_some_and(|out| out.write(d));
    if data.is_none_or(is_written) { 1 } else { -1 }
}

/// Change a block of XMP, or create one. Returns the new
/// data (empty if there is no information left), or `None` if nothing changes or on error.
///
/// These entries of `dir` have an influence:
/// - `InPlace`: write as many bytes as before, or more if this is 2
/// - `ReadOnly`: write as read-only XMP ('r' mode and no padding)
/// - `Compact`: don't add 2 kB of padding
/// - `NoDelete`: write something even if no properties are left
/// - `MaxDataLen`: limit for the length of the data. The rest is returned in `ExtendedXMP`, with
///   its ID in `ExtendedGUID`, if extended XMP is required.
/// - `WriteGroup`: write only tags for this group
pub fn write_xmp(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<Str> {
    match rewrite(et, dir, table) {
        Outcome::New(data) => Some(data),
        _ => None,
    }
}

/// Read, change and write XMP. There is no tag table for an XMP file.
fn rewrite(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Outcome {
    let is_file = table.is_none();
    if !check_location(et) {
        return Outcome::Failed;
    }
    // extract existing XMP information
    // (a list of properties also tells the XML parser that XMP is read in order to write it)
    et.delete("XMP_CAPTURE");
    let state = et.xmp();
    state.capture = Some(Capture::new());
    state.used_ns = NsMap::default();
    state.no_xmpmeta = false;
    state.no_xpacket = 0;
    state.is_xml = false;
    state.is_svg = false;
    let mut changed = 0;
    let dir_len = length(dir);
    let about = match read_existing(et, dir, table, &mut changed) {
        Ok(about) => about,
        Err(outcome) => {
            et.xmp().capture = None;
            return outcome;
        }
    };
    // handle writing XMP as a block to XMP file
    if is_file {
        if let Some(nv) = new_value(et, "Extra", "XMP") {
            et.xmp().capture = None;
            let data = et.get_new_value(&nv).map(|v| v.data()).filter(|v| !v.is_empty());
            let Some(data) = data else { return Outcome::Done(1) };
            et.vprint(0, "  Writing XMP as a block\n");
            et.w.changed += 1;
            let is_written = dir.out_file.as_ref().is_some_and(|out| out.write(data));
            return Outcome::Done(if is_written { 1 } else { -1 });
        }
    }
    let state = et.xmp();
    let capture = state.capture.take().unwrap_or_default();
    let used_ns = std::mem::take(&mut state.used_ns);
    let mut changes = Changes::new(et, capture, used_ns, changed, is_file);
    changes.delete_groups();
    // handle xmptk tag first
    let xmp_open = if changes.et.xmp().no_xmpmeta { Str::EMPTY } else { xmp_open(changes.et) };
    changes.change_tags(dir.get("WriteGroup").defined().map(|g| g.to_str()));
    let Changes { capture, used_ns, changed, .. } = changes;

    let max_len = Some(dir.get("MaxDataLen").to_int()).filter(|n| *n != 0).map(|n| usize::try_from(n).unwrap_or(0));
    // return now if we didn't change anything
    // (the data may have been set by process_xmp)
    let is_too_long = max_len.is_some_and(|max| dir.data_pt.as_ref().is_some_and(|d| d.len() > max));
    if changed == 0 && !is_too_long {
        return Outcome::Same;
    }
    // write out the new XMP information
    let mut out = Serializer::new(et, used_ns, about);
    out.start(et, &xmp_open);
    out.write_properties(et, &capture, max_len.is_some(), is_file);
    if let Some(max) = max_len {
        out.limit_size(et, dir, max);
    }
    let Some(mut xmp) = out.finish(et, dir, dir_len, is_file) else { return Outcome::Failed };
    // return empty data if no properties exist and this is allowed
    if capture.is_empty() && !is_file && !dir.flag("InPlace") && !dir.flag("NoDelete") {
        xmp.clear();
    }
    if out.has_failed() {
        return Outcome::Failed;
    }
    et.w.changed += changed;
    Outcome::New(xmp.into())
}

/// Length of the existing XMP.
fn length(dir: &DirInfo) -> usize {
    match (dir.dir_len, &dir.data_pt) {
        (Some(len), _) => usize::try_from(len).unwrap_or(0),
        (None, data) => data.as_ref().map_or(0, |d| d.len()),
    }
}

/// The new value for a tag that isn't written like the others.
fn new_value(et: &ExifTool, table_name: &str, tag: &str) -> Option<NvRef> {
    et.w.new_value.get(&addr(&table(table_name).info(tag)?)).cloned()
}

/// Avoid writing XMP in non-standard location when StrictXMP option is set.
fn check_location(et: &mut ExifTool) -> bool {
    let standard = STD_PATH.look_up(&et.file_type).map(Str::from);
    let path = et.metadata_path();
    if standard.is_none_or(|p| !p.truthy() || p == path) {
        return true;
    }
    let is_strict = et.option("StrictXMP").truthy();
    let text: &[u8] = if is_strict { b"Not editing" } else { b"Editing" };
    et.warn([text, b" non-standard XMP at ", &path].concat());
    !is_strict
}

/// Read the existing XMP into `State::capture`. Returns the value of the `rdf:about` attribute.
fn read_existing(et: &mut ExifTool, dir: &mut DirInfo, table: Table, changed: &mut i64) -> Result<Str, Outcome> {
    let is_file = table.is_none();
    // get value for new rdf:about
    let about = new_value(et, "XMP::rdf", "about").map(|nv| {
        let val = et.get_new_value(&nv).map(|v| v.to_str());
        val.filter(Str::truthy).unwrap_or_default()
    });
    if !is_file && length(dir) == 0 {
        // (don't increment $changed here because we need another tag to be written)
        let Some(about) = about else { return Ok(Str::EMPTY) };
        et.verbose_value("+ XMP-rdf:About", &(&about).into(), "");
        return Ok(escape_xml(&about)); // must escape for XML
    }
    et.xmp().error = None;
    // extract all existing XMP information
    let success = process_xmp(et, dir, table);
    // don't continue if there is nothing to parse or if we had a parsing error
    let error = et.xmp().error.clone();
    if success == 0 || error.is_some() {
        let msg = error.clone().unwrap_or_else(|| "Error parsing XMP".into());
        // may ignore this error only if we were successful
        if !is_file {
            if et.warn_minor(msg, if success == 1 { 2 } else { success }) {
                return Err(Outcome::Failed);
            }
        } else if success != 0 || dir.raf.as_ref().is_none_or(|raf| !raf.seek(0, 2) || raf.tell() != 0) {
            // (allow empty XMP data so we can create something from nothing)
            if error.is_none() {
                et.set("XMP_CAPTURE", 1); // (ExifTool doesn't reset this here)
                return Err(Outcome::Invalid); // no error message if not an XMP file
            }
            if et.error_minor(msg, success != 0) {
                return Err(Outcome::Invalid);
            }
        }
    }
    let about = match about {
        Some(about) => {
            if et.verbose() > 1 {
                if let Some(old) = et.xmp().about.clone() {
                    et.verbose_value("- XMP-rdf:About", &unescape_xml(&old).into(), "");
                }
                et.verbose_value("+ XMP-rdf:About", &(&about).into(), "");
            }
            *changed += 1;
            escape_xml(&about) // must escape for XML
        }
        None => et.xmp().about.clone().filter(Str::truthy).unwrap_or_default(),
    };
    et.xmp().error = None;
    // call InitWriteDirs to initialize FORCE_WRITE flags if necessary
    if is_file && et.get_new_extra("ForceWrite").0.is_some_and(|v| v.truthy()) {
        et.init_write_dirs_map(&[], Some("XMP"), None);
    }
    // set changed if the ForceWrite tag was set to "XMP"
    if et.w.force_write.contains(&b"XMP"[..]) {
        *changed += 1;
    }
    Ok(about)
}

/// Opening tag of the `x:xmpmeta` element, with the name of the program that
/// writes it.
fn xmp_open(et: &mut ExifTool) -> Str {
    let toolkit = match new_value(et, "XMP::x", "xmptk") {
        Some(nv) => {
            let val = et.get_new_value(&nv).unwrap_or_default();
            et.verbose_value(if val.truthy() { "+ XMP-x:XMPToolkit" } else { "- XMP-x:XMPToolkit" }, &val, "");
            et.w.changed += 1;
            Some(val.to_str()).filter(Str::truthy)
        }
        None => Some(format!("Image::ExifTool {}", crate::EXIFTOOL_VERSION).into()),
    };
    let toolkit = toolkit.map_or_else(Vec::new, |t| [b" x:xmptk='", &escape_xml(&t)[..], b"'"].concat());
    [XMP_OPEN.as_bytes(), &toolkit, b">\n"].concat().into()
}

#[cfg(test)]
mod tests;
