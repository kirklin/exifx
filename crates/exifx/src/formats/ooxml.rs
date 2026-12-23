// SPDX-License-Identifier: GPL-3.0-or-later
//! Office Open XML files (DOCX, XLSX, PPTX and others), which are ZIP archives of XML files. The metadata is in the
//! `docProps` directory.

use super::xmp::{convert_xmp_date, unescape_xml, Attrs, ParseOpts};
use super::zip::{handle_member, Zip};
use crate::{groups, rx};
use crate::engine::ExifTool;
use crate::engine::charset::pack_utf8;
use crate::engine::dirinfo::DirInfo;
use crate::engine::filetype::mime_type;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::tables::{self, print_date};
use crate::tables::def::Conv;
use crate::value::{num, tr, LookUp, Str, Value};
use std::cell::RefCell;
use std::collections::HashMap;

/// What has to be remembered until the next value.
#[derive(Default)]
struct Queue {
    /// `%queuedAttrs`: attributes that are used for the name of the next tag.
    attrs: HashMap<Str, Str>,
    /// `$vectorCount`: number of items that are left in a vector.
    vector_count: Value,
    /// `@vectorVals`: items to accumulate as a list.
    vector_vals: Vec<Value>,
}

thread_local! {
    /// (as in ExifTool, this isn't reset for the next file)
    static QUEUE: RefCell<Queue> = RefCell::new(Queue::default());
}

/// Split a property name into namespace and name at the first colon.
fn split_name(prop: &Str) -> (&[u8], &[u8]) {
    match prop.iter().position(|&b| b == b':') {
        Some(i) => (&prop[..i], &prop[i + 1..]),
        None => (b"", prop),
    }
}

/// `ucfirst`
fn uc_first(s: &[u8]) -> Vec<u8> {
    let mut v = s.to_vec();
    if let Some(c) = v.first_mut() {
        c.make_ascii_uppercase();
    }
    v
}

/// Generate a tag ID for this XML tag. Returns it with the outermost interesting namespace.
fn get_tag_id(props: &[Str]) -> (Option<Str>, Str) {
    let mut tag: Option<Vec<u8>> = None;
    let mut namespace: &[u8] = b"";
    for prop in props {
        // (the namespace can be '' for property qualifiers)
        let (ns, name) = split_name(prop);
        if ns == b"vt" {
            continue; // ignore 'vt' properties
        }
        if let Some(t) = &mut tag {
            t.extend(uc_first(name)); // add to tag name
        } else if !matches!(&prop[..], b"Properties" | b"cp:coreProperties" | b"property") {
            tag = Some(name.to_vec());
            // save namespace of first property to contribute to tag name
            namespace = ns;
        }
    }
    (tag.map(Str::from), namespace.into())
}

/// The standard XMP table for a namespace, if there is one in the modules that were loaded already.
fn xmp_table(ns: &Str) -> Option<Table> {
    table("XMP::Main").info(ns)?.sub_dir()?.table()
}

/// Definition of a tag named by the attributes of its element.
fn queued_tag(tag: &Str, name: Str, is_time: bool) -> TagInfo {
    let info = TagInfo::new(tag.clone());
    info.set("Description", name);
    // format as a date/time value if type is 'vt:filetime'
    if is_time {
        info.set_groups(groups!(2 => "Time"));
        info.set("Format", "date");
        info.set_print_conv(Some(Conv::Func(print_date)));
    }
    info
}

/// Handle an XML property found by the XMP parser. Returns 1 if a valid tag was found.
fn found_tag(et: &mut ExifTool, main: Table, props: &[Str], val: &Str, _: Option<&Attrs>) -> i64 {
    let Some(prop) = props.last() else { return 0 };
    let verbose = et.verbose();
    if verbose > 1 {
        et.vprint(0, [b"  | - Tag '", &props.join(&b'/')[..], b"'\n"].concat());
    }
    // un-escape XML character entities
    let mut val = unescape_xml(val);
    // convert OOXML-escaped characters (eg. "_x0000d_" is a newline)
    let code = |c: &crate::regex::Captures<'_>| pack_utf8(&[num::hex(&c[1]).to_int() as u32]);
    if let Some(v) = rx!(r"_x([0-9a-f]{4})_"; "i").replace_all(&val, code) {
        val = v;
    }
    // convert from UTF8 to ExifTool Charset
    let val = et.decode(&val, "UTF8");
    // queue this attribute for later if necessary
    if tables::ooxml::QUEUE_ATTRS.has(prop) {
        QUEUE.with_borrow_mut(|q| q.attrs.insert(prop.clone(), val));
        return 0;
    }
    let mut tags = main;
    let mut val = Value::from(val);
    let (tag, ns) = get_tag_id(props);
    let tag = if let Some(tag) = tag.filter(|t| t.truthy()) {
        if tag == "xmlns" {
            // ignore namespaces (for now)
            return 0;
        } else if table("XMP::Main").info(&ns).is_some_and(|i| i.is_sub_dir()) {
            // use standard XMP table if it exists
            tags = xmp_table(&ns).unwrap_or(tags);
        } else if props.len() > 2 && props.iter().any(|p| p == "vt:vector") {
            // handle vector properties (accumulate as lists)
            match QUEUE.with_borrow_mut(|q| q.vector_item(prop, val)) {
                Some(v) => val = v,
                None => return 0,
            }
        }
        tag
    } else {
        // all properties are in ignored namespaces
        // so 'name' from our queued attributes for the tag
        let name = QUEUE.with_borrow(|q| q.attrs.get(&b"name"[..]).cloned().unwrap_or_default());
        if !name.truthy() {
            return 0;
        }
        // start words with uppercase
        let name = rx!(r"(^| )([a-z])").replace_all(&name, |c| c[0].to_ascii_uppercase().into()).unwrap_or(name);
        let tag = tr::keep(&name, b"-_a-zA-Z0-9");
        if tag.is_empty() {
            return 0;
        }
        if !tags.contains(&tag) {
            let info = queued_tag(&tag, name, prop == "vt:filetime");
            if verbose != 0 {
                et.vprint(0, [b"  | [adding ", &tag[..], b"]\n"].concat());
            }
            add_tag_to_table(tags, &tag, info, false);
        }
        tag
    };
    // add any unknown tags to table
    if tags.contains(&tag) {
        if let Some(info) = tags.info(&tag) {
            // reformat date/time values
            let format = [info.format(), info.str("Writable")].into_iter().flatten().find(|f| f.truthy());
            if format.is_some_and(|f| f == "date") {
                val = convert_xmp_date(&val.to_str(), false).0.into();
            }
        }
    } else {
        if verbose != 0 {
            et.vprint(0, [b"  [adding ", &tag[..], b"]\n"].concat());
        }
        add_tag_to_table(tags, &tag, TagInfo::new(uc_first(&tag)), false);
    }
    // save the tag
    et.handle_tag(tags, &tag, val);

    // start fresh for next tag
    QUEUE.with_borrow_mut(|q| {
        q.vector_count = Value::Undef;
        q.attrs.clear();
    });
    1
}

impl Queue {
    /// Handle a property in a vector. Returns the value to store, or `None` if it has to wait
    /// for the rest of the vector.
    fn vector_item(&mut self, prop: &Str, val: Value) -> Option<Value> {
        if prop == "vt:size" {
            self.vector_count = val;
            self.vector_vals.clear();
            return None;
        } else if prop == "vt:baseType" {
            return None; // ignore baseType
        } else if self.vector_count.truthy() {
            self.vector_count = num::sub(&self.vector_count, &Value::Int(1));
            if self.vector_count.truthy() {
                self.vector_vals.push(val);
                return None;
            }
            if !self.vector_vals.is_empty() {
                return Some(Value::list(self.vector_vals.iter().cloned().chain([val]).collect()));
            }
            // (we will lose any improper-sized vector elements here)
        }
        Some(val)
    }
}

/// Get the file type from the MIME type of the main document ('DOCX' by default).
fn file_type(et: &mut ExifTool, mime: Option<Str>) -> Str {
    let mime = mime.unwrap_or_else(|| mime_type("DOCX").unwrap_or_default().into());
    let ext = et.file_ext.clone().filter(Str::truthy);
    if let Some(t) = tables::ooxml::FILE_TYPE.look_up(&mime) {
        // THMX is a special case because its contents.main MIME types is PPTX
        let is_theme = t == "PPTX" && ext.as_ref().is_some_and(|e| e == "THMX");
        return if is_theme { "THMX" } else { t }.into();
    }
    et.vprint(0, [b"Unrecognized MIME type: ", &mime[..], b"\n"].concat());
    // get MIME type according to file extension
    // default to 'DOCX' if this isn't a known OOXML extension
    ext.filter(|e| tables::ooxml::IS_OOXML.has(e)).unwrap_or_else(|| "DOCX".into())
}

/// Extract information from an OOXML file. Upon entry to this routine, the file type has
/// already been verified. `mime` is the MIME type of the main document from
/// `[Content_Types].xml`.
pub fn process_docx(et: &mut ExifTool, zip: &mut Zip, mime: Option<Str>) {
    let main = table("OOXML::Main");
    let file_type = file_type(et, mime);
    et.set_file_type_to(Some(&file_type.to_text()), None, None);

    // extract meta information from all files in ZIP "docProps" directory
    for i in 0..zip.len() {
        // get filename of this ZIP member
        let file = zip.members()[i].name().clone();
        et.vprint(0, [b"File: ", &file[..], b"\n"].concat());
        // set the document number and extract ZIP tags
        et.doc_num = Value::from(i + 1);
        handle_member(et, &zip.members()[i]);
        // process only XML and JPEG/WMF thumbnail images in "docProps" directory
        if !rx!(r"^docProps/(.*\.xml|(thumbnail\.(jpe?g|wmf)))$"; "i").is_match(&file) {
            continue;
        }
        // get the file contents
        let Ok(data) = zip.contents(i) else {
            et.warn([b"Error extracting ", &file[..]].concat());
            continue;
        };
        // extract docProps/thumbnail.(jpg|mwf) as PreviewImage|PreviewMWF
        if let Some(c) = rx!(r"\.(jpe?g|wmf)$"; "i").captures(&file) {
            let tag = if c[1].eq_ignore_ascii_case(b"wmf") { "PreviewWMF" } else { "PreviewImage" };
            et.found_tag(tag, Value::bin(data));
            continue;
        }
        // process XML files (docProps/app.xml, docProps/core.xml, docProps/custom.xml)
        // (skip over XML header if it exists)
        let start = rx!(r"<\?xml\s+.*?\?>").captures(&data).map_or(0, |c| c.end() as i64);
        let mut dir = DirInfo {
            dir_start: Some(start),
            dir_len: Some(data.len() as i64),
            xmp_opts: Some(ParseOpts { found_proc: Some(found_tag), ..ParseOpts::default() }),
            ..DirInfo::from_data(data)
        };
        et.process_directory(&mut dir, main);
    }
    et.doc_num = Value::Undef;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_ids() {
        let id = |props: &[&str]| {
            let props: Vec<Str> = props.iter().map(|&p| p.into()).collect();
            let (tag, ns) = get_tag_id(&props);
            (tag.map(|t| t.to_text().into_owned()), ns.to_text().into_owned())
        };
        let some = |t: &str, ns: &str| (Some(t.to_string()), ns.to_string());
        assert_eq!(id(&["cp:coreProperties", "dc:title"]), some("title", "dc"));
        assert_eq!(id(&["Properties", "TitlesOfParts", "vt:vector", "vt:lpstr"]), some("TitlesOfParts", ""));
        assert_eq!(id(&["Properties", "a:b", "c:d", "e"]), some("bDE", "a"));
        assert_eq!(id(&["Properties", "property", "vt:lpwstr"]), (None, String::new()));
    }
}
