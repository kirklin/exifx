// SPDX-License-Identifier: GPL-3.0-or-later
//! The XML parser: finds elements with their attributes, and the values of properties.
//!
//! In ExifTool, the function calls itself for the contents of an element. Here the levels are
//! kept in a list, so that thousands of nested elements in a damaged file don't use up the stack.

use super::*;
use crate::perl;
use crate::write::xmp::capture_xmp;
use std::collections::BTreeSet;
use std::ops::Range;

/// Name of the function that calls itself in ExifTool.
const FUNCTION: &str = "Image::ExifTool::XMP::ParseXMPElement";

/// The contents of an element (or all of the XML) while they are being parsed.
struct Level {
    /// Position of the next element.
    pos: usize,
    /// End of the contents.
    end: usize,
    /// The properties are captured in order to be written.
    is_writing: bool,
    is_svg: bool,
    opts: ParseOpts,
    /// Translation of namespace prefixes.
    xlat_ns: Rc<RefCell<NameMap>>,
    /// The translation in the containing scope, if it was changed here.
    save_ns: Option<Rc<RefCell<NameMap>>>,
    /// Node ID of the element that contains this level.
    node_id: Option<PStr>,
    /// Number of elements found.
    count: i64,
    /// Number of list items found.
    items: usize,
    /// Namespaces defined and used in this scope (only if the Validate option is set).
    is_validating: bool,
    defined_ns: BTreeSet<PStr>,
    used_ns: BTreeSet<PStr>,
    error: Option<PStr>,
    /// There is nothing left after the last element.
    is_done: bool,
    /// The element whose contents are parsed at the next level.
    element: Element,
    _call: perl::Call,
}

/// An element that contains the value of a property, or other elements.
#[derive(Default)]
struct Element {
    /// Name of the property.
    prop: PStr,
    /// The attributes as they are in the file.
    raw: PStr,
    attrs: Attrs,
    /// The value, if it was set by a special function for attributes.
    val: Option<PStr>,
    contents: Range<usize>,
    /// Position after the closing token.
    next: usize,
    /// There is a comment in the contents.
    has_comment: bool,
    /// The element isn't in the property list because it is just another way to write a
    /// structure.
    parse_resource: bool,
    node_id: Option<PStr>,
    /// Values of properties were given as attributes.
    is_shorthand: bool,
    /// Name of the last attribute that was ignored.
    ignored: Option<PStr>,
}

struct Parser {
    table: Table,
    data: PStr,
    /// Names of all elements that contain the current position.
    props: Vec<PStr>,
    blank: BlankInfo,
}

/// `ParseXMPElement($et, $tagTablePtr, $dataPt, $start, $end)`: parse XML data from `start` to
/// `end`, and store all values. Returns the number of elements at the top level.
///
/// @perl Image::ExifTool::XMP::ParseXMPElement
pub(super) fn parse_xmp(et: &mut ExifTool, table: Table, data: &PStr, range: Range<usize>) -> i64 {
    let mut parser = Parser { table, data: data.clone(), props: Vec::new(), blank: BlankInfo::default() };
    let mut levels = vec![Level::new(et, range, None)];
    loop {
        let is_root = levels.len() == 1;
        let Some(level) = levels.last_mut() else { return 0 };
        if let Some(contents) = parser.next_element(et, level) {
            let node_id = parser.blank.node_id.clone();
            levels.push(Level::new(et, contents, node_id));
            continue;
        }
        let Some(level) = levels.pop() else { return 0 };
        // handle any error which aborted processing
        if let Some(e) = level.error {
            if level.is_writing {
                et.error(e);
            } else {
                et.warn(e);
            }
        }
        // process resources referenced by blank nodeID's
        if is_root {
            let blank = std::mem::take(&mut parser.blank);
            process_blank_info(et, table, blank, level.is_writing);
        }
        // restore namespace lookup from the containing scope
        if let Some(ns) = level.save_ns {
            et.xmp().xlat_ns = ns;
        }
        match levels.last_mut() {
            Some(parent) => parser.finish_element(et, parent, level.count),
            None => return level.count, // return the number of elements found at this level
        }
    }
}

impl Level {
    fn new(et: &mut ExifTool, range: Range<usize>, node_id: Option<PStr>) -> Level {
        let is_validating = et.options.validate.truthy();
        let is_writing = et.is_capturing_xmp();
        let state = et.xmp();
        Level {
            pos: range.start,
            end: range.end,
            is_writing,
            is_svg: state.is_svg,
            opts: state.opts,
            xlat_ns: state.xlat_ns.clone(),
            save_ns: None,
            node_id,
            count: 0,
            items: 0,
            is_validating,
            defined_ns: BTreeSet::new(),
            used_ns: BTreeSet::new(),
            error: None,
            is_done: false,
            element: Element::default(),
            _call: perl::enter(FUNCTION),
        }
    }

    fn use_ns(&mut self, prefix: PStr) {
        if self.is_validating {
            self.used_ns.insert(prefix);
        }
    }

    /// Use the translation for a namespace prefix.
    fn translate(&self, name: &PStr, prefix: &PStr) -> Option<PStr> {
        let ns = self.xlat_ns.borrow().get(prefix).filter(|n| n.truthy()).cloned()?;
        Some([&ns[..], &name[prefix.len()..]].concat().into())
    }

    /// Change the translation of a namespace prefix for the rest of this level.
    fn change_ns(&mut self, et: &mut ExifTool) -> std::cell::RefMut<'_, NameMap> {
        // save translation used in containing scope if necessary
        // create new namespace translation for the scope of this element
        if self.save_ns.is_none() {
            let copy = Rc::new(RefCell::new(self.xlat_ns.borrow().clone()));
            self.save_ns = Some(std::mem::replace(&mut self.xlat_ns, copy.clone()));
            et.xmp().xlat_ns = copy;
        }
        self.xlat_ns.borrow_mut()
    }
}

impl Parser {
    /// Process the elements of a level until there is one whose contents must be parsed first.
    /// Returns their position, or `None` at the end of the level.
    fn next_element(&mut self, et: &mut ExifTool, level: &mut Level) -> Option<Range<usize>> {
        while !level.is_done {
            // all done if there isn't enough data for another element
            // (the smallest possible element is 4 bytes, eg. "<a/>")
            if level.pos + 4 > level.end {
                break;
            }
            // reset nodeID before processing each element
            self.blank.node_id = level.node_id.clone();
            // find start of next element, skipping over "<![CDATA[xxx]]>" sections
            let Some(token) = next_token(&self.data, level.pos, level.end) else { break };
            level.pos = token.end;
            match token.kind {
                // (the only reason we look for these is to keep from scanning past the
                //  "<?xpacket end..." terminator or other closing token)
                Kind::Other => {}
                Kind::CData => match find_end(&self.data, token.end, level.end, b"]]>") {
                    Some(end) => level.pos = end,
                    None => {
                        level.error = Some("Missing CDATA terminator".into());
                        break;
                    }
                },
                Kind::Comment => {
                    let text = &self.data[token.attrs];
                    if !text.strip_suffix(b"\n").unwrap_or(text).ends_with(b"--") {
                        match find_end(&self.data, token.end, level.end, b"-->") {
                            Some(end) => level.pos = end,
                            None => break,
                        }
                    }
                }
                Kind::Element => {
                    let name = self.data.slice(token.name);
                    let (raw, is_empty) = strip_slash(self.data.slice(token.attrs));
                    let mut closing = Closing { start: token.end, end: token.end, has_comment: false };
                    // only look for closing token if this is not an empty element
                    // (empty elements end with '/', eg. <a:b/>)
                    if !is_empty {
                        closing = match find_closing(&self.data, token.end, level.end, &name) {
                            Ok(c) => c,
                            Err(e) => {
                                level.error = Some(e);
                                break;
                            }
                        };
                    }
                    level.pos = closing.end; // start from here the next time around
                    level.element = Element {
                        prop: name,
                        raw,
                        contents: token.end..closing.start,
                        next: closing.end,
                        has_comment: closing.has_comment,
                        ..Element::default()
                    };
                    match self.start_element(et, level) {
                        Next::Skip => {}
                        Next::Stop => break,
                        Next::Parse => {
                            // look for additional elements contained within this one
                            let contents = level.element.contents.clone();
                            if contents.len() >= 4 && self.data[contents.clone()].contains(&b'<') {
                                return Some(contents);
                            }
                            drop(perl::enter(FUNCTION)); // (ExifTool also calls itself for text)
                            self.finish_element(et, level, 0);
                        }
                    }
                }
            }
        }
        None
    }

    /// Process the attributes of the current element, and add it to the property list.
    fn start_element(&mut self, et: &mut ExifTool, level: &mut Level) -> Next {
        let mut e = std::mem::take(&mut level.element);
        // ignore specified XMP namespaces/properties
        if !level.is_writing && is_excluded(et, &e.prop) {
            level.count += 1; // (pretend we found something so we don't store as a tag value)
            return Next::Skip;
        }
        // extract property attributes
        let mut names: Vec<PStr> = Vec::new(); // (to preserve their order)
        for (name, val) in attributes(&e.raw) {
            let (name, val) = self.namespace(et, level, &mut names, &mut e.attrs, name, val);
            names.push(name.clone());
            e.attrs.insert(name, val);
        }
        if let Some((prefix, _)) = split_prefix(&e.prop) {
            // tame wild namespace prefixes (patch for Microsoft stupidity)
            if let Some(p) = level.translate(&e.prop, &prefix) {
                e.prop = p;
            }
            level.use_ns(prefix);
        }

        if e.prop == "rdf:li" {
            // impose a reasonable maximum on the number of items in a list
            if level.items == 1000 {
                let (tag, ns) = get_xmp_tag_id(&self.props, None, None);
                let name = [&ns[..], b":", &tag.unwrap_or_default()].concat();
                if level.is_writing {
                    let msg = [b"Excessive number of items for ", &name[..], b". Processing may be slow"].concat();
                    et.warn_minor(msg, 1);
                } else if !et.options.ignore_minor_errors.truthy() {
                    let end = b" items. Ignore minor errors to extract all";
                    et.warn_minor([b"Extracted only 1000 ", &name[..], end].concat(), 2);
                    return Next::Stop;
                }
            }
            // add index to list items so we can keep them in order
            // (this also enables us to keep structure elements grouped properly
            // for lists of structures, like JobRef)
            // Note: the list index is prefixed by the number of digits so sorting
            // alphabetically gives the correct order while still allowing a flexible
            // number of digits -- this scheme allows up to 9 digits in the index,
            // with index numbers ranging from 0 to 999999999.  The sequence is:
            // 10,11,12-19,210,211-299,3100,3101-3999,41000...9999999999.
            e.prop = format!("rdf:li {}", list_index_name(level.items)).into();
            // reset LIST_TAGS at the start of the outtermost list
            // (avoids accumulating incorrectly-written elements in a correctly-written list)
            if level.items == 0 && !self.props.iter().any(|p| p.starts_with(b"rdf:li ")) {
                et.list_tags.clear();
            }
            level.items += 1;
        } else if e.prop == "rdf:Description" {
            // remove unnecessary rdf:Description elements since parseType='Resource'
            // is more efficient (also necessary to make property path consistent)
            if self.props.iter().any(|p| *p == "rdf:Description") {
                e.parse_resource = true;
                // set parseType so we know this is a structure
                e.attrs.insert("rdf:parseType".into(), "Resource".into());
            }
        } else if e.prop == "xmp:xmpmeta" {
            // patch MicrosoftPhoto unconformity
            e.prop = "x:xmpmeta".into();
            if et.xmp().validate.is_some() {
                et.warn("Wrong namespace for xmpmeta");
            }
        }

        // hook for special parsing of attributes
        if let Some(proc) = level.opts.attr_proc {
            let mut val = self.data.slice(e.contents.clone());
            if proc(&mut names, &mut e.attrs, &mut e.prop, &mut val) {
                // the value was changed, so there is nothing left to parse
                e.contents.start = e.contents.end;
            }
            e.val = Some(val);
        }

        // add nodeID to property path (with leading ' #') if it exists
        e.node_id = level.node_id.clone();
        if let Some(id) = e.attrs.shift_remove(&b"rdf:nodeID"[..]) {
            e.prop = [&e.prop[..], b" #", &id].concat().into();
            self.blank.node_id = Some(id.clone());
            e.node_id = Some(id);
            e.parse_resource = false; // can't ignore if this is a node
        }

        // push this property name onto our hierarchy list
        if !e.parse_resource {
            self.props.push(e.prop.clone());
        }
        if level.is_svg {
            // ignore everything but top level SVG tags and metadata unless Unknown set
            if et.unknown() <= 1
                && !et.options.verbose.truthy()
                && self.props.get(1).is_some_and(|p| !is_svg_metadata(p))
            {
                self.props.pop();
                return Next::Skip;
            }
            if e.prop == "svg" || e.prop == "metadata" {
                // add svg namespace prefix if missing to ignore these entries in the tag name
                if let Some(last) = self.props.last_mut() {
                    *last = [b"svg:", &e.prop[..]].concat().into();
                }
            }
        } else if !et.xmp().ignore_props.is_empty() {
            // ignore specified properties for tag name
            for name in et.xmp().ignore_props.clone() {
                if self.props.first() == Some(&name) {
                    self.props.pop();
                }
            }
        }
        self.shorthand(et, level, &mut e, &names);
        level.element = e;
        Next::Parse
    }

    /// Handle namespace prefixes of an attribute (defined by `xmlns:PREFIX`, or used with
    /// `PREFIX:tag`). Returns the attribute with its translated name.
    fn namespace(
        &mut self,
        et: &mut ExifTool,
        level: &mut Level,
        names: &mut [PStr],
        attrs: &mut Attrs,
        name: PStr,
        mut val: PStr,
    ) -> (PStr, PStr) {
        let Some((prefix, ns)) = split_prefix(&name) else { return (name, val) };
        if prefix != "xmlns" {
            let new = level.translate(&name, &prefix);
            level.use_ns(prefix);
            return (new.unwrap_or(name), val);
        }
        let mut std = uri_ns(&val).filter(|n| n.truthy());
        // keep track of namespace prefixes defined in this scope (for Validate)
        let defined = et.xmp().defined_ns.entry(ns.clone()).or_insert(0);
        if *defined == 0 {
            *defined = 1;
            if level.is_validating {
                level.defined_ns.insert(ns.clone());
            }
        }
        if std.is_none() {
            // patch for Nikon NX2 URI bug for Microsoft PhotoInfo namespace
            let other = match val.strip_suffix(b"/") {
                Some(v) => PStr::from(v),
                None => [&val[..], b"/"].concat().into(),
            };
            std = uri_ns(&other).filter(|n| n.truthy());
            if std.is_some() {
                val = other;
                et.warn_minor([b"Fixed incorrect URI for xmlns:", &ns[..]].concat(), 1);
            } else if strip_pattern(&val, b"http://ns.nikon.com/BASIC_PARAM").is_some() {
                et.override_file_type("NXD", Some("application/x-nikon-nxd"), None);
            } else if let Some(n) = other_version(&val) {
                // this is the same namespace with different version number
                let text = [et.indent.as_bytes(), b"[different ", &n, b" version: ", &val, b"]\n"].concat();
                et.vprint(0, text);
                std = Some(n);
            }
        }
        // tame wild namespace prefixes (patches Microsoft stupidity)
        let mut new_ns: Option<PStr> = None;
        if let Some(std) = std {
            // use standard namespace prefix if pre-defined
            if std != ns {
                new_ns = Some(std);
            } else if level.xlat_ns.borrow().get(&ns).is_some_and(PStr::truthy) {
                // this prefix is re-defined to the standard prefix in this scope
                new_ns = Some(PStr::EMPTY);
            }
        } else if let Some(used) = et.xmp().cur_ns.get(&val).filter(|n| n.truthy()) {
            // use a consistent prefix over the entire XMP for a given namespace URI
            if *used != ns {
                new_ns = Some(used.clone());
            }
        } else {
            let state = et.xmp();
            let is_set = |u: Option<&PStr>| u.is_some_and(PStr::truthy);
            let mut used = ns.clone();
            // use unique prefixes for all namespaces across the entire XMP
            if is_set(state.cur_uri.get(&ns)) || is_set(ns_uri(&ns).as_ref()) {
                // generate a temporary namespace prefix to resolve any conflict
                let mut i = 0;
                loop {
                    used = format!("tmp{i}").into();
                    if !is_set(state.cur_uri.get(&used)) {
                        break;
                    }
                    i += 1;
                }
                new_ns = Some(used.clone());
            }
            // keep track of the namespace prefixes and URI's used in this XMP
            state.cur_ns.insert(val.clone(), used.clone());
            state.cur_uri.insert(used, val.clone());
        }
        let Some(new_ns) = new_ns else { return (name, val) };
        let mut xlat = level.change_ns(et);
        if new_ns.is_empty() {
            xlat.remove(&ns);
            return (name, val);
        }
        // use the new namespace prefix
        xlat.insert(ns.clone(), new_ns.clone());
        // must go through previous attributes and change prefixes if necessary
        for name in names.iter_mut() {
            if ns == new_ns || split_prefix(name).is_none_or(|(p, _)| p != ns) {
                continue;
            }
            let new: PStr = [&new_ns[..], &name[ns.len()..]].concat().into();
            // (if it is there twice, the value is gone the second time)
            match attrs.shift_remove(name) {
                Some(v) => attrs.insert(new.clone(), v),
                None => attrs.shift_remove(&new),
            };
            *name = new;
        }
        ([b"xmlns:", &new_ns[..]].concat().into(), val)
    }

    /// Handle properties inside element attributes (RDF shorthand format):
    /// attributes take the form `a:b='c'` or `a:b="c"`.
    fn shorthand(&mut self, et: &mut ExifTool, level: &mut Level, e: &mut Element, names: &[PStr]) {
        // (used attributes are removed together in the end, because there may be very many)
        let mut is_used = vec![false; e.attrs.len()];
        for short in names {
            let Some((i, _, val)) = e.attrs.get_full(short).filter(|(i, ..)| !is_used[*i]) else { continue };
            let val = val.clone();
            let (ns, name, prop) = match split_prefix(short) {
                Some((ns, name)) => (ns, name, short.clone()), // specified namespace
                None => match e.prop.iter().position(|&b| b == b':') {
                    Some(i) => {
                        // assume same namespace as parent
                        let start = e.prop[..i].iter().rposition(is_space).map_or(0, |i| i + 1);
                        let ns = e.prop.slice(start..i);
                        let prop = [&ns[..], b":", short].concat().into(); // generate full property name
                        (ns, short.clone(), prop)
                    }
                    // a property qualifier is the only property name that may not
                    // have a namespace, and a qualifier shouldn't have attributes,
                    // but what the heck, let's allow this anyway
                    None => (PStr::EMPTY, short.clone(), short.clone()),
                },
            };
            if prop == "rdf:about" {
                check_about(et, level, &val);
            }
            if level.is_writing {
                // keep track of our namespaces when writing
                if ns == "xmlns" {
                    if uri_ns(&val).is_none_or(|n| n != "x" && n != "iX") {
                        et.xmp().used_ns.entry(name).or_insert(val);
                    }
                    is_used[i] = true; // (handled by namespace logic)
                    continue;
                } else if pdata!("XMP.pm/recognizedAttrs").contains(&prop) {
                    continue;
                }
            }
            // Note: this is the containing property (not the shorthand property)
            // so a property to be ignored ignores all attributes of the property
            if is_ignored(&ns, &e.prop, &prop) {
                // handle special attributes (extract as tags only once if not empty)
                if val.truthy() {
                    recognized_attr(et, &prop, &val);
                }
                e.ignored = Some(prop);
                continue;
            }
            is_used[i] = true; // don't re-use this attribute
            self.props.push(prop);
            // save this shorthand XMP property
            if e.node_id.is_some() {
                save_blank_info(&mut self.blank, &self.props, &val, None);
            } else if level.is_writing {
                capture_xmp(et, &mut self.props, &val, Attrs::default());
            } else {
                validate_property(et, &self.props, None);
                level.found(et, self.table, &self.props, &val, None);
            }
            self.props.pop();
            e.is_shorthand = true;
        }
        let mut is_used = is_used.into_iter();
        e.attrs.retain(|_, _| is_used.next() != Some(true));
    }

    /// Store the value of the current element of a level, unless there are other elements in it.
    fn finish_element(&mut self, et: &mut ExifTool, level: &mut Level, found: i64) {
        let mut e = std::mem::take(&mut level.element);
        if level.is_writing {
            if found != 0 {
                // (no value since we found more properties within this one)
                // set an error on any ignored attributes here, because they will be lost
                if let Some(name) = e.ignored.as_ref().filter(|n| n.truthy()) {
                    let msg = [b"Can't handle XMP attribute '", &name[..], b"'"].concat();
                    et.xmp().error = Some(msg.into());
                }
            } else if !e.is_shorthand || !e.contents.is_empty() {
                let mut val = self.data.slice(e.contents.clone());
                // remove comments and whitespace from rdf:Description only
                if e.prop == "rdf:Description" {
                    val = trim(&remove_comments(&val));
                }
                if e.node_id.is_some() {
                    save_blank_info(&mut self.blank, &self.props, &val, Some(&e.attrs));
                } else {
                    capture_xmp(et, &mut self.props, &val, std::mem::take(&mut e.attrs));
                }
            }
        } else if e.contents.is_empty() || found == 0 {
            self.store_value(et, level, &mut e);
        }
        if !e.parse_resource {
            self.props.pop();
        }
        level.count += 1;
        if level.is_validating {
            level.validate_ns(et);
        }
        level.is_done = e.next >= level.end;
        // skip white space after closing token
        level.pos = e.next + self.data[e.next..].iter().take_while(|b| is_space(b)).count();
    }

    /// Store the value of an element that contains no other elements.
    fn store_value(&mut self, et: &mut ExifTool, level: &mut Level, e: &mut Element) {
        let mut was_empty = false;
        let val = e.val.take().unwrap_or_else(|| {
            let mut val = self.data.slice(e.contents.clone());
            // remove comments and whitespace from rdf:Description only
            if e.prop == "rdf:Description" && val.truthy() {
                val = trim(&remove_comments(&val));
            } else if e.has_comment && val.truthy() {
                val = remove_comments(&val);
            }
            // if element value is empty, take value from RDF 'value' or 'resource' attribute
            // (preferentially) or 'about' attribute (if no 'value' or 'resource')
            if val.is_empty() {
                let attr = rdf_attribute(&e.raw, &[b"value", b"resource"]);
                if let Some(v) = attr.or_else(|| rdf_attribute(&e.raw, &[b"about"])) {
                    val = v;
                    was_empty = true;
                }
            }
            val
        });
        // there are no contained elements, so this must be a simple property value
        // (unless we already extracted shorthand values from this element)
        if val.is_empty() && e.is_shorthand {
            return;
        }
        let last = self.props.last().cloned().unwrap_or_default();
        if e.node_id.is_some() {
            save_blank_info(&mut self.blank, &self.props, &val, None);
        } else if last == "rdf:type" && was_empty {
            // do not extract empty structure types (for now)
        } else if last == "et:desc" || ((last == "et:prt" || last == "et:val") && level.count != 0) {
            // ignore et:desc, and et:val if preceded by et:prt
            level.count -= 1;
        } else {
            validate_property(et, &self.props, Some(&e.attrs));
            level.found(et, self.table, &self.props, &val, Some(&e.attrs));
        }
    }
}

/// What to do after the attributes of an element were processed.
enum Next {
    /// Parse the contents of the element.
    Parse,
    /// Go on with the next element.
    Skip,
    /// Ignore the rest of this level.
    Stop,
}

impl Level {
    /// Store a value.
    fn found(&self, et: &mut ExifTool, table: Table, props: &[PStr], val: &PStr, attrs: Option<&Attrs>) {
        self.opts.found_proc.unwrap_or(found_xmp)(et, table, props, val, attrs);
    }

    /// Validate namespace prefixes used at this level if necessary.
    fn validate_ns(&mut self, et: &mut ExifTool) {
        if et.xmp().validate.is_none() {
            return;
        }
        for ns in std::mem::take(&mut self.used_ns) {
            let defined = et.xmp().defined_ns.get(&ns).copied();
            if defined.is_some_and(|d| d != 0) || ns == "xml" {
                continue;
            }
            if defined.is_some() {
                et.warn([b"XMP namespace ", &ns[..], b" is used out of scope"].concat());
            } else {
                et.warn([b"Undefined XMP namespace: ", &ns[..]].concat());
            }
            et.xmp().defined_ns.insert(ns, -1); // (don't warn again for this namespace)
        }
        // reset namespaces that went out of scope
        for ns in std::mem::take(&mut self.defined_ns) {
            et.xmp().defined_ns.insert(ns, 0);
        }
    }
}

/// Length of a version number with the slash in front of it ("/1.0").
fn version_len(s: &[u8]) -> Option<usize> {
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let major = digits(s.strip_prefix(b"/")?);
    let minor = digits(s[1 + major..].strip_prefix(b".")?);
    (major > 0 && minor > 0).then_some(major + minor + 2)
}

/// The prefix of a known namespace with the same URI except for the version number.
fn other_version(uri: &[u8]) -> Option<PStr> {
    let slashes = (0..uri.len()).filter(|&i| uri[i] == b'/');
    let is_end = |i: usize| uri.get(i).is_none_or(|b| *b == b'/');
    let (start, len) = slashes.filter_map(|i| Some((i, version_len(&uri[i..])?))).find(|(i, len)| is_end(i + len))?;
    let is_same = |known: &PStr| {
        let version = known.strip_prefix(&uri[..start]);
        version.is_some_and(|v| version_len(v).is_some_and(|n| v[n..] == uri[start + len..]))
    };
    NAMESPACES.with_borrow(|n| n.prefix.iter().find(|(known, _)| is_same(known)).map(|(_, ns)| ns.clone()))
}

/// Should a property be ignored because it was excluded with `--XMP-ns:tag`?
fn is_excluded(et: &ExifTool, prop: &PStr) -> bool {
    let Some(excluded) = &et.excl_xmp_lookup else { return false };
    let Some(i) = prop.iter().rposition(|&b| b == b':').filter(|&i| i > 0) else { return false };
    let ns = std_ns(&prop.slice(..i)).to_ascii_lowercase();
    let name = prop[i + 1..].to_ascii_lowercase();
    let is_in = |ns: &[u8], name: &[u8]| excluded.contains(&[b"xmp-", ns, b":", name].concat()[..]);
    is_in(&ns, b"all") || is_in(&ns, &name) || is_in(b"all", &name)
}

/// Check that all `rdf:about` attributes are the same.
fn check_about(et: &mut ExifTool, level: &Level, val: &PStr) {
    const DIFFERENT: &str = "Different 'rdf:about' attributes";
    let about = &mut et.xmp().about;
    if !about.as_ref().is_some_and(PStr::truthy) {
        *about = Some(val.clone());
    } else if about.as_ref() != Some(val) {
        if level.is_writing {
            let msg = PStr::from(format!("{DIFFERENT} not handled"));
            if et.was_warned.get(&msg).is_none_or(|n| *n == 0) {
                et.error_minor(&msg, true);
                et.was_warned.insert(msg, 1);
            }
        } else if et.xmp().validate.is_some() {
            et.warn(DIFFERENT);
        }
    }
}

/// Store a special attribute as a tag (`%recognizedAttrs`), unless this value was found already.
fn recognized_attr(et: &mut ExifTool, prop: &PStr, val: &PStr) {
    let Some(attr) = pdata!("XMP.pm/recognizedAttrs").lookup(prop).filter(|n| n.len() == 3) else { return };
    let item = |i: usize| attr.at(i).map(|n| n.to_pstr()).unwrap_or_default();
    let val = unescape_xml(val);
    if et.value.get(&item(2)).is_some_and(|v| v.is_defined() && v.to_pstr() == val) {
        return;
    }
    if let Some(t) = get_tag_table(item(0)) {
        et.handle_tag(t, item(1), val);
    }
}

/// `ValidateProperty($et, $propList, $attr)`: warn about problems with a property if the
/// Validate option is set.
///
/// @perl Image::ExifTool::XMP::ValidateProperty
fn validate_property(et: &mut ExifTool, props: &[PStr], attrs: Option<&Attrs>) {
    if props.len() <= 2 || et.xmp().validate.is_none() {
        return;
    }
    let join = |props: &[PStr]| PStr::from(props.iter().map(|p| &p[..]).collect::<Vec<_>>().join(&b'/'));
    if (props[0] == "x:xmpmeta" || props[0] == "x:xapmeta") && props[1] == "rdf:RDF" && is_description(&props[2]) {
        let [.., previous, last] = props else { return };
        if props.len() <= 3 {
            return;
        }
        if matches!(&last[..], b"rdf:Bag" | b"rdf:Seq" | b"rdf:Alt") {
            et.warn_minor([b"Ignored empty ", &last[..], b" list for ", previous].concat(), 1);
            return;
        }
        let lang = attrs.and_then(|a| a.get(&b"xml:lang"[..])).filter(|l| l.truthy());
        if let (Some(lang), true) = (lang, *previous == "rdf:Alt" && props.len() >= 5) {
            let path = join(&props[3..props.len() - 2]);
            if !et.xmp().validate_lang.insert((path.clone(), lang.clone())) {
                et.warn([b"Duplicate language (", &lang[..], b") in lang-alt list: ", &path].concat());
            }
        }
        // the property itself, or the one that contains a list
        let list = props.get(props.len() - 3).filter(|_| *last == "rdf:li");
        if let Some((ns, name)) = standard_property(last).or_else(|| standard_property(list?)) {
            let table = get_tag_table(format!("Image::ExifTool::XMP::{ns}"));
            if table.is_some_and(|t| !t.contains(&name) && !t.flag(&name.to_text())) {
                et.warn([b"Non-standard XMP property: ", &ns[..], b":", &name].concat());
            }
        }
        let path = join(&props[3..]);
        if et.xmp().validate.as_mut().is_some_and(|v| !v.insert(path.clone())) {
            et.warn([b"Duplicate XMP property: ", &path[..]].concat());
        }
    } else if props[0] != "rdf:RDF" || !is_description(&props[1]) {
        et.warn([b"Improperly enclosed XMP property: ", &join(props)[..]].concat());
    }
}

/// `/^(\w+):(\w+)/` for one of the namespaces with a fixed set of properties (`%validateNS`)
fn standard_property(prop: &PStr) -> Option<(PStr, PStr)> {
    let is_word = |b: &&u8| b.is_ascii_alphanumeric() || **b == b'_';
    let n = prop.iter().take_while(is_word).count();
    let ns = prop.slice(..n);
    if !pdata!("WriteXMP.pl/validateNS").contains(&ns) {
        return None;
    }
    let name = prop[n..].strip_prefix(b":")?;
    let len = name.iter().take_while(is_word).count();
    (len > 0).then(|| (ns, name[..len].into()))
}

/// `/\b(metadata|desc|title)$/`
fn is_svg_metadata(prop: &[u8]) -> bool {
    [&b"metadata"[..], b"desc", b"title"].iter().any(|name| {
        let start = prop.strip_suffix(*name);
        start.is_some_and(|s| s.last().is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_'))
    })
}

/// List index with the number of its digits in front of it.
pub(super) fn list_index_name(n: usize) -> String {
    let n = n.to_string();
    format!("{}{n}", n.len())
}

// ---- scanning -----------------------------------------------------------------------------------

/// Characters in the name of an element: `[-\w:.\x80-\xff]`
fn is_name(b: &u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.') || *b >= 0x80
}

fn find_byte(d: &[u8], c: u8) -> Option<usize> {
    d.iter().position(|&b| b == c)
}

/// Position after the next `text` which ends at `end` or before.
fn find_end(d: &[u8], pos: usize, end: usize, text: &[u8]) -> Option<usize> {
    Some(find(d.get(..end)?, pos, text)? + text.len())
}

enum Kind {
    Element,
    /// `</...>` or `<?...>`
    Other,
    /// `<!--...>`
    Comment,
    /// `<![CDATA[`
    CData,
}

struct Token {
    kind: Kind,
    name: Range<usize>,
    /// The text between the name and ">".
    attrs: Range<usize>,
    /// Position after the token.
    end: usize,
}

/// Find the next token, which must not extend beyond `end`:
/// `m{<([?/]?)([-\w:.\x80-\xff]+|!--)([^>]*)>|(<!\[CDATA\[)}sg`
fn next_token(d: &[u8], mut pos: usize, end: usize) -> Option<Token> {
    let mut has_end = true; // is there another '>'?
    loop {
        pos += find_byte(d.get(pos..end)?, b'<')?;
        let text = &d[pos + 1..];
        let is_other = matches!(text.first(), Some(b'?' | b'/'));
        let start = pos + 1 + usize::from(is_other);
        let is_comment = d[start..].starts_with(b"!--");
        let len = if is_comment { 3 } else { d[start..].iter().take_while(|b| is_name(b)).count() };
        if len > 0 && has_end {
            let attrs = start + len;
            if let Some(n) = find_byte(&d[attrs..], b'>') {
                let kind = match (is_other, is_comment) {
                    (true, _) => Kind::Other,
                    (_, true) => Kind::Comment,
                    _ => Kind::Element,
                };
                let token = Token { kind, name: start..attrs, attrs: attrs..attrs + n, end: attrs + n + 1 };
                return (token.end <= end).then_some(token);
            }
            has_end = false;
        }
        if text.starts_with(b"![CDATA[") {
            let i = pos + 9;
            return (i <= end).then_some(Token { kind: Kind::CData, name: i..i, attrs: i..i, end: i });
        }
        pos += 1;
    }
}

/// Where the contents of an element end.
struct Closing {
    /// Start and end of the closing token.
    start: usize,
    end: usize,
    /// There is a comment in the contents.
    has_comment: bool,
}

/// Find the closing token of an element, or return an error message. Elements with the same name
/// may be nested.
fn find_closing(d: &[u8], mut pos: usize, end: usize, name: &[u8]) -> Result<Closing, PStr> {
    let not_closed = || PStr::from([b"XMP format error (no closing tag for ", name, b")"].concat());
    let mut nesting = 1;
    let mut has_comment = false;
    let mut has_end = true; // is there another '>'?
    loop {
        // find next matching closing token, or the next opening token
        // of a nested same-named element
        let next = d.get(pos..end).and_then(|s| find_byte(s, b'<'));
        pos += next.ok_or_else(not_closed)? + 1;
        let text = &d[pos..];
        // find end of CDATA or comment section
        if text.starts_with(b"![CDATA[") {
            if pos + 8 > end {
                return Err(not_closed());
            }
            pos = find_end(d, pos + 8, end, b"]]>").ok_or("Missing CDATA terminator")?;
            continue;
        }
        if text.starts_with(b"!--") {
            if pos + 3 > end {
                return Err(not_closed());
            }
            pos = find_end(d, pos + 3, end, b"-->").ok_or("Missing comment terminator")?;
            has_comment = true;
            continue;
        }
        let is_closing = text.starts_with(b"/");
        let Some(text) = text[usize::from(is_closing)..].strip_prefix(name).filter(|_| has_end) else { continue };
        let more = text.iter().take_while(|b| is_name(b)).count();
        let Some(n) = find_byte(&text[more..], b'>') else {
            has_end = false;
            continue;
        };
        pos += usize::from(is_closing) + name.len() + more + n + 1;
        if pos > end {
            return Err(not_closed());
        }
        if more > 0 && text[..more] != *b"0" {
            continue; // ignore opening properties with different names
        }
        if is_closing {
            nesting -= 1;
            if nesting == 0 {
                // this element is complete
                return Ok(Closing { start: pos - name.len() - n - 3, end: pos, has_comment });
            }
        } else if !text[more..more + n].ends_with(b"/") {
            nesting += 1; // this is a nested opening token
        }
    }
}

/// Remove the slash at the end of the attributes of an empty element. Returns true if there is one.
fn strip_slash(attrs: PStr) -> (PStr, bool) {
    if attrs.ends_with(b"/") {
        return (attrs.slice(..attrs.len() - 1), true);
    }
    match attrs.strip_suffix(b"/\n") {
        Some(a) => ([a, b"\n"].concat().into(), true),
        None => (attrs, false),
    }
}

/// Names and values of all attributes.
fn attributes(text: &PStr) -> Vec<(PStr, PStr)> {
    let mut list = Vec::new();
    let mut pos = 0;
    // avoid capturing tons of garbage if XMP is corrupted
    let next = if text.len() < 2000 { next_attribute } else { next_long_attribute };
    while let Some((name, quote)) = next(text, pos) {
        let start = quote + 1;
        let Some(len) = find_byte(&text[start..], text[quote]) else { break };
        list.push((text.slice(name), text.slice(start..start + len)));
        pos = start + len + 1;
    }
    list
}

/// Position after white space.
fn skip_space(d: &[u8], pos: usize) -> usize {
    pos + d.get(pos..).map_or(0, |s| s.iter().take_while(|b| is_space(b)).count())
}

/// Position of the quote in `\s*=\s*['"]`.
fn opening_quote(d: &[u8], pos: usize) -> Option<usize> {
    let equals = skip_space(d, pos);
    if d.get(equals) != Some(&b'=') {
        return None;
    }
    let quote = skip_space(d, equals + 1);
    matches!(d.get(quote), Some(b'"' | b'\'')).then_some(quote)
}

/// Name and position of the opening quote of an attribute: `/(\S+?)\s*=\s*(['"])/g`
fn next_attribute(d: &[u8], mut pos: usize) -> Option<(Range<usize>, usize)> {
    loop {
        let start = skip_space(d, pos);
        d.get(start)?;
        pos = start + 1;
        loop {
            if let Some(quote) = opening_quote(d, pos) {
                return Some((start..pos, quote));
            }
            if d.get(pos).is_none_or(is_space) {
                break;
            }
            pos += 1;
        }
    }
}

/// The same for text of 2000 characters or more: the name is all text without white space before
/// `/=\s*(['"])/g`, but the quote is at most 1000 characters after its start.
fn next_long_attribute(d: &[u8], mut pos: usize) -> Option<(Range<usize>, usize)> {
    loop {
        pos += find_byte(d.get(pos..)?, b'=')?;
        let Some(quote) = opening_quote(d, pos) else {
            pos += 1;
            continue;
        };
        let first = (quote + 1).saturating_sub(1000);
        let text = d.get(first..pos)?;
        let end = text.iter().rposition(|b| !is_space(b))? + 1;
        let start = text[..end].iter().rposition(is_space).map_or(0, |i| i + 1);
        return Some((first + start..first + end, quote));
    }
}

/// The value of one of these attributes: `/\brdf:(?:value|resource)=(['"])(.*?)\1/`
fn rdf_attribute(attrs: &PStr, names: &[&[u8]]) -> Option<PStr> {
    const PREFIX: &[u8] = b"rdf:";
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut pos = 0;
    loop {
        let start = find(attrs, pos, PREFIX)?;
        pos = start + 1;
        if start > 0 && is_word(attrs[start - 1]) {
            continue;
        }
        let text = &attrs[start + PREFIX.len()..];
        let Some(rest) = names.iter().find_map(|n| text.strip_prefix(*n)?.strip_prefix(b"=")) else { continue };
        let Some((quote @ (b'"' | b'\''), rest)) = rest.split_first() else { continue };
        if let Some(len) = rest.iter().position(|b| b == quote || *b == b'\n').filter(|&i| rest[i] == *quote) {
            let i = attrs.len() - rest.len();
            return Some(attrs.slice(i..i + len));
        }
    }
}

/// `s/<!--.*?-->//g` (a comment with a line break isn't removed)
fn remove_comments(val: &PStr) -> PStr {
    let mut out: Vec<u8> = Vec::new();
    let mut pos = 0;
    let mut done = 0;
    while let Some(start) = find(val, pos, b"<!--") {
        let line = val[start + 4..].iter().position(|&b| b == b'\n').map_or(val.len(), |i| start + 4 + i);
        match find_end(val, start + 4, line, b"-->") {
            Some(end) => {
                out.extend_from_slice(&val[done..start]);
                done = end;
                pos = end;
            }
            None => pos = start + 1,
        }
    }
    if done == 0 {
        return val.clone();
    }
    out.extend_from_slice(&val[done..]);
    out.into()
}

/// Remove white space at both ends.
fn trim(val: &PStr) -> PStr {
    let start = val.iter().take_while(|b| is_space(b)).count();
    let end = val.iter().rposition(|b| !is_space(b)).map_or(start, |i| i + 1);
    val.slice(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(text: &str) -> Vec<(String, String)> {
        let list = attributes(&text.into());
        list.iter().map(|(n, v)| (n.to_text().into_owned(), v.to_text().into_owned())).collect()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn attribute_names() {
        assert_eq!(attrs(" a:b='c'\n d = \"e'f\" "), [pair("a:b", "c"), pair("d", "e'f")]);
        assert_eq!(attrs("a='1'b='2'"), [pair("a", "1"), pair("b", "2")]);
        assert_eq!(attrs("x a=\"1\" b=2 c='3"), [pair("a", "1")]);
        assert_eq!(attrs("=='1' ='2'"), [pair("=", "1"), pair("=", "2")][..1]);
        // the end of the text decides for long ones
        let pad = " ".repeat(2000);
        assert_eq!(attrs(&format!("a='1'b='2'{pad}")), [pair("a", "1"), pair("a='1'b", "2")]);
        assert_eq!(attrs(&format!("a{pad}='1'")), []);
    }

    #[test]
    fn closing_tokens() {
        let close = |s: &str| find_closing(s.as_bytes(), 0, s.len(), b"a").map(|c| (c.start, c.end, c.has_comment));
        assert_eq!(close("xyz</a>"), Ok((3, 7, false)));
        assert_eq!(close("<a>x</a ></a>"), Ok((9, 13, false)));
        assert_eq!(close("<a/><ab></ab></a>"), Ok((13, 17, false)));
        assert_eq!(close("<!--</a>--></a>"), Ok((11, 15, true)));
        assert_eq!(close("<![CDATA[</a>]]></a>"), Ok((16, 20, false)));
        assert_eq!(close("<!--</a>").unwrap_err(), "Missing comment terminator");
        assert_eq!(close("<![CDATA[</a>").unwrap_err(), "Missing CDATA terminator");
        assert_eq!(close("</a").unwrap_err(), "XMP format error (no closing tag for a)");
        assert!(find_closing(b"xyz</a>", 0, 6, b"a").is_err());
    }

    #[test]
    fn tokens() {
        let token = |s: &'static str| {
            let t = next_token(s.as_bytes(), 0, s.len())?;
            Some((&s[t.name], &s[t.attrs], t.end))
        };
        assert_eq!(token("< a <b:c d='e'/>x"), Some(("b:c", " d='e'/", 16)));
        assert_eq!(token("<a <![CDATA["), Some(("", "", 12)));
        assert_eq!(token("<!-- x -->"), Some(("!--", " x --", 10)));
        assert_eq!(token("<a"), None);
        assert!(next_token(b"<a>", 0, 2).is_none());
    }

    #[test]
    fn comments_and_values() {
        assert_eq!(remove_comments(&"a<!--b-->c<!--\n-->d<!---->".into()), "ac<!--\n-->d");
        assert_eq!(remove_comments(&"<!--<!--a\n-->b-->".into()), "<!--<!--a\n-->b-->");
        assert_eq!(trim(&" \n a b\t".into()), "a b");
        assert_eq!(trim(&"  ".into()), "");
        let attr = |s: &str| rdf_attribute(&s.into(), &[b"value", b"resource"]);
        assert_eq!(attr("xrdf:value='1' rdf:about='2' rdf:resource=\"3'\""), Some("3'".into()));
        assert_eq!(attr("rdf:value='1\n' rdf:value='2'"), Some("2".into()));
        assert_eq!(attr("rdf:values='1'"), None);
    }

    #[test]
    fn svg_names() {
        assert!(is_svg_metadata(b"svg:desc"));
        assert!(is_svg_metadata(b"title"));
        assert!(!is_svg_metadata(b"subtitle"));
        assert!(!is_svg_metadata(b"titles"));
    }
}
