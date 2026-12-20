// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing the properties as XML: the last part of `WriteXMP`.

use super::{exiftool_uri, path, xml, xmp_open};
use crate::engine::dirinfo::DirInfo;
use crate::engine::ExifTool;
use crate::formats::xmp::{ns_uri, Attrs, Capture, NsMap};
use crate::pdata;
use crate::perl::pstr::index;
use crate::perl::{PStr, Sv};
use md5::{Digest, Md5};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Name of the element which contains the properties.
const DESCRIPTION: &str = "rdf:Description";
/// Field of an empty structure.
const DUMMY: &[u8] = b":~dummy~";
/// Placeholder for the ID of the extended XMP.
const NO_GUID: &[u8] = b"00000000000000000000000000000000";

/// Settings of the `Compact` option.
struct Style {
    shorthand: bool,
    one_desc: bool,
    no_indent: bool,
    no_padding: bool,
    /// A space for the indentation, and the end of a line (or nothing).
    sp: &'static [u8],
    nl: &'static [u8],
}

/// XML of a description or a structure that isn't complete.
#[derive(Default)]
struct Resource {
    /// Properties that are written as elements.
    long: Vec<u8>,
    /// Properties that are written as attributes of the description.
    short: Vec<u8>,
}

/// What is known about an open element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It can't have shorthand properties.
    Element,
    /// The top level description, if shorthand properties are allowed.
    Description,
    /// A structure with its own entry in the list of resources.
    Structure,
}

/// Writer for the XML text.
pub(super) struct Serializer {
    style: Style,
    used_ns: NsMap,
    about: PStr,
    /// Text that is complete.
    out: Vec<u8>,
    /// The resources that are open. New properties are added to the last one.
    resources: Vec<Resource>,
    /// The elements that are open, with their list index.
    open: Vec<(PStr, Kind)>,
    /// Namespaces declared by the current description: URI by prefix.
    cur_ns: BTreeMap<PStr, PStr>,
    /// Positions of the descriptions in `out`, and of the first one recommended for extended
    /// XMP. These are used only if the length is limited.
    desc_start: Vec<usize>,
    ext_start: Option<usize>,
    /// Last error message.
    error: Option<PStr>,
}

/// Append several strings to a buffer.
fn push(out: &mut Vec<u8>, parts: &[&[u8]]) {
    for part in parts {
        out.extend_from_slice(part);
    }
}

fn spaces(n: usize) -> Vec<u8> {
    vec![b' '; n]
}

/// Name of an element without the list index.
fn element_name(prop: &PStr) -> PStr {
    prop.slice(..prop.iter().position(|&b| b == b' ').unwrap_or(prop.len()))
}

/// `TypeFirst`: compare paths alphabetically, but with `rdf:type` first in the structure.
///
/// @perl Image::ExifTool::XMP::TypeFirst
fn sort_paths(paths: &mut [&PStr]) {
    const TYPE: &[u8] = b"rdf:type";
    let is_type = |p: &PStr| p.ends_with(TYPE);
    let key = |p: &PStr| p.slice(..if is_type(p) { p.len() - TYPE.len() } else { p.len() });
    // (the complete paths of two types are compared, so the order isn't defined if there is
    // another path between them)
    if !paths.iter().any(|p| is_type(p)) {
        paths.sort_unstable();
        return;
    }
    paths.sort_by(|a, b| match key(a).cmp(&key(b)) {
        Ordering::Equal => a.cmp(b),
        order => order,
    });
    for types in paths.chunk_by_mut(|a, b| is_type(a) && is_type(b)) {
        types.sort_unstable();
    }
}

/// Separate the properties to write last because of their size, if the length is limited.
fn split_large<'a>(paths: Vec<&'a PStr>, capture: &Capture) -> (Vec<&'a PStr>, Vec<&'a PStr>) {
    let threshold = pdata!("$WriteXMP.pl/newDescThresh").to_int() as usize;
    let is_extended = |name: &[u8]| pdata!("WriteXMP.pl/extendedRes").lookup(name).is_some_and(|n| n.truthy());
    let root = |p: &PStr| p.slice(..p.iter().position(|&b| b == b'/').unwrap_or(p.len()));
    let (mut first, mut last) = (Vec::new(), Vec::new());
    // (all paths with the same root stay together)
    for group in paths.chunk_by(|a, b| root(a) == root(b)) {
        let Some(name) = group.first().map(|p| root(p)) else { continue };
        let ns = name.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
        let size: usize = group.iter().filter_map(|p| capture.get(*p)).map(|(val, _)| val.len()).sum();
        let is_last = is_extended(&name) || is_extended(&name[..ns]) || size > threshold;
        if is_last { &mut last } else { &mut first }.extend_from_slice(group);
    }
    (first, last)
}

impl Serializer {
    pub fn new(et: &ExifTool, used_ns: NsMap, about: PStr) -> Serializer {
        let is_set = |name| et.compact(name);
        let style = Style {
            shorthand: is_set("Shorthand"),
            one_desc: is_set("OneDesc"),
            no_indent: is_set("NoIndent"),
            no_padding: is_set("NoPadding"),
            sp: if is_set("NoIndent") { b"" } else { b" " },
            nl: if is_set("NoNewline") { b"" } else { b"\n" },
        };
        Serializer {
            style,
            used_ns,
            about,
            out: Vec::new(),
            resources: vec![Resource::default()],
            open: Vec::new(),
            cur_ns: BTreeMap::new(),
            desc_start: Vec::new(),
            ext_start: None,
            error: None,
        }
    }

    /// Was there an error?
    pub fn has_failed(&self) -> bool {
        self.error.is_some()
    }

    /// Write everything before the first description.
    pub fn start(&mut self, et: &mut ExifTool, xmp_open: &PStr) {
        let state = et.xmp();
        match state.no_xpacket {
            0 => self.out.extend_from_slice(&xml!("$WriteXMP.pl/pktOpen")),
            2 => self.out.extend_from_slice(b"\xef\xbb\xbf"), // write BOM if flag is set
            _ => {}
        }
        if state.is_xml {
            self.out.extend_from_slice(&xml!("$WriteXMP.pl/xmlOpen"));
        }
        push(&mut self.out, &[xmp_open, &xml!("$WriteXMP.pl/rdfOpen")]);
    }

    /// Write all properties. The large ones are written last if `is_limited` is set.
    pub fn write_properties(&mut self, et: &mut ExifTool, capture: &Capture, is_limited: bool, is_file: bool) {
        let mut paths: Vec<&PStr> = capture.keys().collect();
        sort_paths(&mut paths);
        let (first, last) = if is_limited { split_large(paths, capture) } else { (paths, Vec::new()) };
        for (is_last, paths) in [(false, first), (true, last)] {
            for (i, path) in paths.iter().enumerate() {
                let Some((val, attrs)) = capture.get(*path) else { continue };
                let mut props = path::split(path);
                props.insert(0, DESCRIPTION.into()); // must open/close rdf:Description too
                // make sure we have defined all necessary namespaces
                let (mut new_ns, needs_ns) = self.needed_namespaces(et, &props, is_file);
                // (start with a new description for the extended data)
                let is_new = needs_ns || (is_last && i == 0);
                let mut close_to = 0;
                if is_new {
                    self.look_ahead(&paths[i + 1..], &mut new_ns);
                } else {
                    // find first property where the current path differs from the new path
                    close_to = self.open.iter().zip(&props).take_while(|((a, _), b)| a == *b).count();
                }
                // close out properties down to the common base path
                while self.open.len() > close_to {
                    self.close_property();
                }
                if is_new {
                    // extended data starts after this
                    // (this isn't known if a new description is necessary anyway)
                    if !needs_ns {
                        self.ext_start = Some(self.out.len());
                    }
                    // save rdf:Description start positions so we can reorder them if necessary
                    if is_limited {
                        self.desc_start.push(self.out.len());
                    }
                    self.open_description(et, new_ns);
                }
                self.write_property(&props, val, attrs);
            }
        }
        // close out all open properties
        while !self.open.is_empty() {
            self.close_property();
        }
    }

    /// URI of an existing or new namespace.
    fn uri(&self, ns: &[u8]) -> Option<PStr> {
        self.used_ns.get(ns).cloned().filter(PStr::truthy).or_else(|| ns_uri(ns).filter(PStr::truthy))
    }

    /// Namespaces for a path, and whether some of them aren't declared by the current
    /// description.
    fn needed_namespaces(
        &mut self,
        et: &mut ExifTool,
        props: &[PStr],
        is_file: bool,
    ) -> (BTreeMap<PStr, PStr>, bool) {
        let mut found = BTreeMap::new();
        let mut is_new = false;
        for prop in props {
            let Some(ns) = prop.iter().rposition(|&b| b == b':').map(|i| prop.slice(..i)) else { continue };
            if ns == "rdf" {
                continue; // rdf namespace already defined
            }
            let Some(uri) = self.uri(&ns) else {
                // (namespace prefix may be empty if trying to write empty XMP structure, forum12384)
                let msg = PStr::from([b"Undefined XMP namespace: ", &ns[..]].concat());
                if !ns.is_empty() && self.error.as_ref() != Some(&msg) {
                    if is_file { et.error(&msg) } else { et.warn(&msg) };
                    self.error = Some(msg);
                }
                continue;
            };
            // need a new description if any new namespaces
            is_new |= !self.cur_ns.contains_key(&ns);
            found.insert(ns, uri);
        }
        (found, is_new)
    }

    /// Look forward to see if we will want to also open other namespaces at this level (this is
    /// necessary to keep lists and structures from being broken if a property introduces a new
    /// namespace; plus it improves formatting).
    fn look_ahead(&self, paths: &[&PStr], new_ns: &mut BTreeMap<PStr, PStr>) {
        for path in paths {
            let mut is_opening = self.style.one_desc;
            for prop in path.split(|&b| b == b'/') {
                // (the prefix has at least one character)
                let Some(ns) = prop.iter().skip(1).position(|&b| b == b':').map(|i| &prop[..i + 1]) else { continue };
                if ns == b"rdf" {
                    continue;
                }
                if new_ns.contains_key(ns) {
                    is_opening = true;
                    continue;
                }
                if !is_opening {
                    break;
                }
                let Some(uri) = self.uri(ns) else { break };
                new_ns.insert(ns.into(), uri); // also open this namespace
            }
            if !is_opening {
                break;
            }
        }
    }

    fn open_description(&mut self, et: &mut ExifTool, namespaces: BTreeMap<PStr, PStr>) {
        let (sp, nl) = (self.style.sp, self.style.nl);
        let start = [b"\n", sp, sp, b"xmlns:"].concat();
        let out = &mut self.out;
        push(out, &[nl, sp, b"<", DESCRIPTION.as_bytes(), b" rdf:about='", &self.about, b"'"]);
        // generate et:toolkit attribute if this is an exiftool RDF/XML output file
        let is_exiftool = namespaces.values().next().is_some_and(|uri| exiftool_uri(uri).is_some());
        if is_exiftool && et.xmp().no_xmpmeta {
            push(out, &[&start, b"et='http://ns.exiftool.org/1.0/' et:toolkit='Image::ExifTool "]);
            push(out, &[crate::EXIFTOOL_VERSION.as_bytes(), b"'"]);
        }
        for (ns, uri) in &namespaces {
            push(out, &[&start, ns, b"='", uri, b"'"]);
        }
        self.cur_ns = namespaces; // save current namespaces
        let kind = if self.style.shorthand { Kind::Description } else { Kind::Element };
        self.open.push((DESCRIPTION.into(), kind));
    }

    /// The text to which new elements are added.
    fn long(&mut self) -> &mut Vec<u8> {
        match self.resources.last_mut() {
            Some(resource) => &mut resource.long,
            None => &mut self.out,
        }
    }

    fn write_property(&mut self, props: &[PStr], val: &PStr, attrs: &Attrs) {
        let nl = self.style.nl;
        let no_indent = self.style.no_indent;
        let indent = |n: usize| if no_indent { Vec::new() } else { spaces(n) };
        let (shorthand, last) = (self.style.shorthand, props.len().saturating_sub(1));
        // open new properties if necessary
        for n in self.open.len()..last {
            let (prop, next) = (&props[n], &props[n + 1]);
            let name = element_name(prop);
            // (we may add parseType and shorthand properties later,
            // so leave off the trailing ">" for now)
            let start = indent(self.open.len() + 1);
            push(self.long(), &[&start, b"<", &name]);
            let is_struct = name != DESCRIPTION
                && (!next.starts_with(b"rdf:") || (next == "rdf:type" && n + 1 == last));
            if !is_struct {
                push(self.long(), &[b">", nl]); // (will be no shorthand properties)
            } else if next.ends_with(DUMMY) {
                // this is an empty structure
                push(self.long(), &[b" rdf:parseType='Resource'/>", nl]);
                return;
            } else if !shorthand {
                // use rdf:parseType='Resource' to avoid new 'rdf:Description'
                push(self.long(), &[b" rdf:parseType='Resource'>", nl]);
            } else {
                self.resources.push(Resource::default());
            }
            let kind = if is_struct && shorthand { Kind::Structure } else { Kind::Element };
            self.open.push((prop.clone(), kind));
        }
        // add element unless it was a dummy structure field
        let Some(prop) = props.last().filter(|p| !(val.is_empty() && p.ends_with(DUMMY))) else { return };
        let name = element_name(prop);
        let start = indent(self.open.len() + 1);
        let can_be_short = self.open.last().is_some_and(|(_, kind)| *kind != Kind::Element);
        // (can't write as shortcut if it has attributes or CDATA)
        if can_be_short && attrs.is_empty() && index(val, b"<![CDATA[", 0).is_none() {
            if let Some(resource) = self.resources.last_mut() {
                push(&mut resource.short, &[b"\n", &start, &name, b"='", val, b"'"]);
            }
            return;
        }
        let out = self.long();
        push(out, &[&start, b"<", &name]);
        // write out attributes
        let mut attrs: Vec<(&PStr, &PStr)> = attrs.iter().collect();
        attrs.sort();
        for (attr, val) in attrs {
            let quote: &[u8] = if val.contains(&b'\'') { b"\"" } else { b"'" };
            push(out, &[b" ", attr, b"=", quote, val, quote]);
        }
        if val.is_empty() {
            push(out, &[b"/>", nl]);
        } else {
            push(out, &[b">", val, b"</", &name, b">", nl]);
        }
    }

    /// `CloseProperty`: close the element that was opened last.
    ///
    /// @perl Image::ExifTool::XMP::CloseProperty
    fn close_property(&mut self) {
        let Some((prop, kind)) = self.open.pop() else { return };
        let nl = self.style.nl;
        let pad = self.style.sp.repeat(self.open.len() + 1);
        let end = [&pad[..], b"</", &element_name(&prop), b">", nl].concat();
        if kind == Kind::Element {
            // close this property (no chance of shorthand)
            self.long().extend_from_slice(&end);
            if self.open.is_empty() {
                // add properties now that this top-level Description is complete
                let text = std::mem::take(self.long());
                push(&mut self.out, &[b">", nl, &text]);
            }
            return;
        }
        let Resource { mut long, mut short } = self.resources.pop().unwrap_or_default();
        if kind == Kind::Description {
            // close this top level Description with possible shorthand values
            if long.is_empty() {
                push(&mut self.out, &[&short, b"/>", nl]); // empty element (ie. all shorthand)
            } else {
                push(&mut self.out, &[&short, b">", nl, &long, &end]);
            }
            self.resources.push(Resource::default());
            return;
        }
        // close this XMP structure with possible shorthand properties
        if short.is_empty() {
            // use "parseType" instead of opening a new Description
            self.long().extend_from_slice(b" rdf:parseType=\"Resource\"");
            push(&mut short, &[if long.is_empty() { b"/>" } else { b">" }, nl]);
        } else if long.is_empty() {
            // simply close empty property if all shorthand
            push(&mut short, &[b"/>", nl]);
        } else {
            // require a new Description if both longhand and shorthand properties
            push(self.long(), &[b">", nl, &pad, b"<", DESCRIPTION.as_bytes()]);
            push(&mut short, &[b">", nl]);
            push(&mut long, &[&pad, b"</", DESCRIPTION.as_bytes(), b">", nl]);
        }
        if !long.is_empty() {
            long.extend_from_slice(&end);
        }
        push(self.long(), &[&short, &long]);
    }

    /// Limit the length of the XMP to `max` bytes. Everything else goes into the extended XMP, which
    /// is returned in `ExtendedXMP` and `ExtendedGUID` of the directory information.
    pub fn limit_size(&mut self, et: &mut ExifTool, dir: &mut DirInfo, max: usize) {
        // allow room for closing elements
        let room = [xml!("$WriteXMP.pl/rdfClose"), xml!("$WriteXMP.pl/xmpClose"), xml!("$WriteXMP.pl/pktCloseW")].iter().map(|s| s.len()).sum();
        let max = max.saturating_sub(room);
        let extended = self.split_extended(et, max);
        let (data, guid) = extended.map_or((Sv::Undef, Sv::Undef), |(data, guid)| (Sv::bin(data), guid.into()));
        dir.set("ExtendedXMP", data);
        dir.set("ExtendedGUID", guid);
        // compact if necessary to fit
        if self.out.len() + 101 * pad_lines() > max {
            self.style.no_padding = true;
        }
    }

    /// `LimitXMPSize`: move descriptions to the extended XMP if the text is too long. Returns the
    /// extended XMP and its ID.
    ///
    /// @perl Image::ExifTool::XMP::LimitXMPSize
    fn split_extended(&mut self, et: &mut ExifTool, max: usize) -> Option<(Vec<u8>, String)> {
        // return straight away if it isn't too big
        if self.out.len() < max {
            return None;
        }
        let ext_start = self.ext_start.unwrap_or(self.out.len());
        let (sp, nl) = (self.style.sp, self.style.nl);
        let old = std::mem::take(&mut self.out);
        // calculate all description block sizes
        let ends = self.desc_start.iter().skip(1).copied().chain([old.len()]);
        let mut blocks: Vec<(usize, &[u8])> =
            self.desc_start.iter().zip(ends).map(|(&start, end)| (start, &old[start..end])).collect();
        let mut main = old[..self.desc_start.first().copied().unwrap_or(old.len())].to_vec();
        // write the required xmpNote:HasExtendedXMP property
        let uri = ns_uri(b"xmpNote").unwrap_or_default();
        push(&mut main, &[nl, sp, b"<rdf:Description rdf:about='", &self.about, b"'\n", sp, sp]);
        push(&mut main, &[b"xmlns:xmpNote='", &uri, b"'"]);
        if self.style.shorthand {
            push(&mut main, &[b"\n", sp, sp, b"xmpNote:HasExtendedXMP='", NO_GUID, b"'/>\n"]);
        } else {
            push(&mut main, &[b">", nl, sp, sp, b"<xmpNote:HasExtendedXMP>", NO_GUID]);
            push(&mut main, &[b"</xmpNote:HasExtendedXMP>", nl, sp, b"</rdf:Description>\n"]);
        }
        // write the descriptions from smallest to largest, as many in main XMP as possible
        blocks.sort_by_key(|(_, text)| text.len());
        let mut extended = [&xmp_open(et)[..], &xml!("$WriteXMP.pl/rdfOpen")].concat();
        for is_last in [false, true] {
            // write main XMP first (in order of size), then extended XMP afterwards (in order)
            for (_, text) in blocks.iter().filter(|(start, _)| (*start >= ext_start) == is_last) {
                let is_too_long = main.len() + text.len() > max;
                if is_too_long { &mut extended } else { &mut main }.extend_from_slice(text);
            }
        }
        push(&mut extended, &[&xml!("$WriteXMP.pl/rdfClose"), &xml!("$WriteXMP.pl/xmpClose")]); // close rdf:RDF and x:xmpmeta
        // calculate GUID from MD5 of extended XMP data
        let guid: String = Md5::digest(&extended).iter().map(|b| format!("{b:02X}")).collect();
        // update GUID in main XMP segment
        if let Some(at) = index(&main, NO_GUID, 0) {
            main[at..at + NO_GUID.len()].copy_from_slice(guid.as_bytes());
        }
        et.verbose_value("+ XMP-xmpNote:HasExtendedXMP", &(&guid[..]).into(), "");
        self.out = main;
        Some((extended, guid))
    }

    /// Close out the XMP. `dir_len` is the length of the original data. Returns `None` if there
    /// isn't enough room in the original place.
    pub fn finish(&mut self, et: &mut ExifTool, dir: &DirInfo, dir_len: usize, is_file: bool) -> Option<Vec<u8>> {
        let mut out = std::mem::take(&mut self.out);
        out.extend_from_slice(&xml!("$WriteXMP.pl/rdfClose"));
        let state = et.xmp();
        if !std::mem::take(&mut state.no_xmpmeta) {
            out.extend_from_slice(&xml!("$WriteXMP.pl/xmpClose"));
        }
        if state.no_xpacket != 0 {
            return Some(out);
        }
        // (the XMP standard recommends writing 2k-4k of white space before the
        // packet trailer, with a newline every 100 characters)
        let pad = [spaces(100), b"\n".to_vec()].concat();
        let trailer = xml!("$WriteXMP.pl/pktCloseW");
        let is_read_only = dir.flag("ReadOnly");
        // get current XMP length without padding
        let len = out.len() + trailer.len();
        let in_place = dir.get("InPlace");
        if in_place.truthy() && !(in_place.to_int() == 2 && len > dir_len) {
            // pad to specified DirLen
            let Some(room) = dir_len.checked_sub(len) else {
                let hint = if self.style.shorthand { "" } else { ". Try Shorthand feature" };
                et.warn(format!("Not enough room to edit XMP in place{hint}"));
                return None;
            };
            out.extend_from_slice(&pad.repeat(room / pad.len()));
            let rest = room % pad.len();
            if rest > 0 {
                push(&mut out, &[&spaces(rest - 1), b"\n"]);
            }
        } else if !self.style.no_padding && !dir.flag("Compact") && !is_file && !is_read_only {
            out.extend_from_slice(&pad.repeat(pad_lines()));
        }
        out.extend_from_slice(if is_read_only { xml!("$WriteXMP.pl/pktCloseR") } else { trailer }.as_ref());
        Some(out)
    }
}

/// Number of lines with white space at the end of the XMP.
fn pad_lines() -> usize {
    pdata!("$WriteXMP.pl/numPadLines").to_int() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_of_paths() {
        let sorted = |paths: &[&str]| {
            let paths: Vec<PStr> = paths.iter().map(|p| (*p).into()).collect();
            let mut refs: Vec<&PStr> = paths.iter().collect();
            sort_paths(&mut refs);
            refs.iter().map(|p| p.to_text().into_owned()).collect::<Vec<_>>()
        };
        // (results of sort with TypeFirst in Perl)
        assert_eq!(sorted(&["a:s/b:x", "a:s/rdf:type", "a:r", "a:s/a:x"]), ["a:r", "a:s/rdf:type", "a:s/a:x", "a:s/b:x"]);
        assert_eq!(
            sorted(&["a:s/rdf:type", "a:s/b:t/rdf:type", "a:s/b:t/c:u"]),
            ["a:s/b:t/rdf:type", "a:s/rdf:type", "a:s/b:t/c:u"]
        );
    }
}
