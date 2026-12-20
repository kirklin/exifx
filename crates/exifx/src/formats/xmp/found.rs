// SPDX-License-Identifier: GPL-3.0-or-later
//! Storing the value of an XMP property.

use super::*;
use crate::engine::tag::SubDir;

/// A property that was found, and what is known about its tag so far.
struct Property<'a> {
    /// Names of the elements that contain the value.
    props: &'a [PStr],
    /// `xml:lang` attribute.
    lang: Option<PStr>,
    /// The value isn't there, but the attributes say that this is a structure.
    is_empty_struct: bool,
    /// Tag table for the namespace.
    table: Table,
    /// ID of the tag in this table.
    id: PStr,
    /// Tag ID without namespace.
    tag: PStr,
    /// Namespace, as it is used in group names.
    ns: PStr,
    /// Standard prefix of the namespace, for tables that contain several of them.
    xmp_ns: Option<PStr>,
    /// Properties of structures with their list indices (only if the Struct option is set).
    struct_props: Vec<Vec<PStr>>,
    /// Names of the properties that contribute to the tag ID if a new tag was added.
    added: Option<Vec<PStr>>,
}

/// `FoundXMP($et, $tagTablePtr, $props, $val, $attrs)`: store the value of a property. The last
/// element of `props` is the property itself. Returns 1 if this is a valid tag.
///
/// @perl Image::ExifTool::XMP::FoundXMP
pub fn found_xmp(et: &mut ExifTool, table: Table, props: &[PStr], val: &PStr, attrs: Option<&Attrs>) -> i64 {
    let mut struct_props = Vec::new();
    let is_struct = et.options.struct_.truthy();
    let (tag, ns) = get_xmp_tag_id(props, is_struct.then_some(&mut struct_props), None);
    // ignore things that aren't valid tags
    let Some(tag) = tag.filter(|t| t.truthy()) else { return 0 };

    // translate namespace if necessary
    let attr = |name: &str| attrs.and_then(|a| a.get(name.as_bytes()));
    let mut p = Property {
        props,
        lang: attr("xml:lang").cloned(),
        is_empty_struct: val.is_empty() && attr("rdf:parseType").is_some_and(|t| *t == "Resource"),
        table,
        id: PStr::EMPTY,
        tag,
        ns: std_ns(&ns),
        xmp_ns: None,
        struct_props,
        added: None,
    };
    let is_xml_groups = p.find_table(et);
    let mut info = et.get_tag_info(p.table, &p.id);

    // must add a new tag table entry if this tag isn't pre-defined
    // (or initialize from structure field if this is a pre-defined flattened tag)
    if info.as_ref().is_none_or(|t| t.flat().is_some_and(|f| f != 0)) {
        info = Some(p.define_tag(et, info));
    }
    let Some(mut info) = info else { return 0 };
    let (base, has_lang) = (info.clone(), p.lang.as_ref().filter(|l| !l.eq_ignore_ascii_case(b"x-default")));
    if let Some(l) = has_lang {
        if let Some(t) = get_lang_info(et, &base, &standard_lang_case(l)) {
            info = t;
        }
    }
    let val = match decode_value(val, attrs) {
        Sv::Str(s) => {
            // un-escape XML character entities, and decode from UTF8
            let s = unescape_cdata(&s);
            Sv::Str(et.decode(&s, "UTF8"))
        }
        binary => binary,
    };
    p.store(et, &info, val, is_xml_groups)
}

/// Decode a value if necessary (et:encoding was used before exiftool 7.71). Binary data is
/// returned as a reference.
fn decode_value(val: &PStr, attrs: Option<&Attrs>) -> Sv {
    let attr = |name: &str| attrs.and_then(|a| a.get(name.as_bytes())).filter(|v| v.truthy());
    let enc = attr("rdf:datatype").or_else(|| attr("et:encoding"));
    if enc.is_none_or(|e| find(e, 0, b"base64").is_none()) {
        return Sv::Str(val.clone());
    }
    let data = decode_base64(val);
    // (the pattern in ExifTool contains "\0x0c" by mistake, so these characters
    // are taken as binary, too)
    let is_binary = |b: &u8| matches!(b, 0..=8 | 0x0b | 0x0e..=0x1f | b'x' | b'0' | b'c');
    if data.len() > 100 || data.iter().any(is_binary) { Sv::bin(data) } else { Sv::Str(data) }
}

/// Un-escape XML character references, except in CDATA sections.
fn unescape_cdata(val: &PStr) -> PStr {
    const START: &[u8] = b"<![CDATA[";
    const END: &[u8] = b"]]>";
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = find(val, pos, START) {
        let Some(j) = find(val, i + START.len(), END) else { break };
        out.extend_from_slice(&unescape_xml(&val.slice(pos..i)));
        out.extend_from_slice(&val[i + START.len()..j]);
        pos = j + END.len();
    }
    if pos == 0 {
        return unescape_xml(val);
    }
    out.extend_from_slice(&unescape_xml(&val.slice(pos..)));
    out.into()
}

impl Property<'_> {
    /// Find the tag table and the tag ID for the property. Returns true if the family 0 and 1
    /// groups are "XML" and "XML-ns" instead of the ones of the table.
    fn find_table(&mut self, et: &mut ExifTool) -> bool {
        let has_ns = self.ns.truthy();
        let mut name = None;
        // (the groups of the table are found, too, if a namespace has this name)
        let info = self.table.entry(&self.ns);
        if info.is_some() || self.ns == "GROUPS" {
            name = info.and_then(|i| i.single()?.sub_dir()?.tag_table.clone());
            if name.is_none() {
                warn([b"Missing TagTable for ", &self.tag[..], b"!\n"].concat());
            }
        } else if self.props.first().is_some_and(|p| *p == "svg:svg") {
            if !has_ns {
                // disambiguate MetadataID by adding back the 'metadata' we ignored
                if self.tag == "id" && self.props.get(1).is_some_and(|p| *p == "svg:metadata") {
                    self.tag = "metadataId".into();
                }
                // use SVG namespace in SVG files if nothing better to use
                name = Some("Image::ExifTool::XMP::SVG".into());
            } else if !self.props.iter().any(|p| p.starts_with(b"rdf:")) {
                // only other SVG information if not inside RDF (call it XMP if in RDF)
                name = Some("Image::ExifTool::XMP::otherSVG".into());
            }
        }
        let group0 = self.table.group(0);
        if !has_ns && group0 != "XMP" {
            self.id = self.tag.clone();
            return false;
        }
        if group0 == "XML" && name.is_none() {
            // this is an XML table (no namespace lookup)
            self.id = [&self.ns[..], b":", &self.tag].concat().into();
            return false;
        }
        // look up this tag in the appropriate table
        let name = name.unwrap_or_else(|| "Image::ExifTool::XMP::other".into());
        if let Some(t) = get_tag_table(&name) {
            self.table = t;
        }
        if self.table.flag("NAMESPACE") {
            self.id = self.tag.clone();
        } else {
            let ns = match xmp_ns(&self.ns) {
                Some(ns) => ns,
                None => self.validate_prefix(et),
            };
            // add XMP namespace prefix to avoid collisions in variable-namespace tables
            self.id = [&ns[..], b":", &self.tag].concat().into();
            // add namespace to top-level structure property
            if let Some(p) = self.struct_props.first_mut().and_then(|p| p.first_mut()) {
                *p = [&ns[..], b":", p].concat().into();
            }
            self.xmp_ns = Some(ns);
        }
        group0 == "XML"
    }

    /// Check the prefix of an unknown namespace, and change it if it can't be used for the
    /// name of a group. Returns the original prefix.
    fn validate_prefix(&mut self, et: &mut ExifTool) -> PStr {
        let prefix = self.ns.clone();
        let is_start = |b: &u8| b.is_ascii_alphabetic() || *b == b'_' || *b >= 0x80;
        let is_valid = |b: &u8| is_start(b) || b.is_ascii_digit() || matches!(b, b'-' | b'.');
        if prefix.is_empty() || (prefix.first().is_some_and(is_start) && prefix.iter().all(is_valid)) {
            return prefix;
        }
        et.warn([b"Invalid XMP namespace prefix '", &prefix[..], b"'"].concat());
        // clean up prefix for use as an ExifTool group name
        let mut ns: Vec<u8> = prefix.iter().copied().filter(is_valid).collect();
        if !ns.first().is_some_and(is_start) {
            ns.splice(0..0, *b"ns_");
        }
        self.ns = ns.into();
        NAMESPACES.with_borrow_mut(|n| {
            n.std_xlat.insert(prefix.clone(), self.ns.clone());
            n.xmp_ns.insert(self.ns.clone(), prefix.clone());
        });
        prefix
    }

    /// Add a tag to the table for an unknown property, or generate the flattened tags of the
    /// structure that contains it.
    fn define_tag(&mut self, et: &mut ExifTool, found: Option<TagRef>) -> TagRef {
        let mut tag_list = Vec::new();
        let mut ns_list = Vec::new();
        get_xmp_tag_id(self.props, Some(&mut tag_list), Some(&mut ns_list));
        let names: Vec<PStr> = tag_list.iter().filter_map(|l| l.first().cloned()).collect();
        // build tag ID strings for each level in the property path
        // (each one is the start of the next)
        let mut path = Vec::new();
        let mut ranges = Vec::with_capacity(names.len());
        let mut start = 0;
        for n in &names {
            if matches!(path[start..], [] | [b'0']) {
                start = path.len();
                path.extend_from_slice(n);
            } else {
                path.extend_from_slice(&n.ucfirst());
            }
            ranges.push(start..path.len());
        }
        let path = PStr::from(path);
        let ids: Vec<PStr> = ranges.into_iter().map(|r| path.slice(r)).collect();
        // generate flattened tags for top-level structure if necessary
        let mut info = found;
        let top = ids.iter().find(|id| self.table.info(*id).is_some_and(|t| t.flag("Struct")));
        if let Some(top) = top {
            if add_flattened_tags(self.table, Some(&top.into()), false, false) != 0 {
                // all done if we generated the tag we are looking for
                info = self.table.info(&self.id);
                if let Some(t) = info {
                    return t;
                }
            }
        }
        let mut name: PStr = self.tag.ucfirst();
        // search for the innermost containing structure
        // (in case tag is an unknown field in a known structure)
        // (only necessary if we found a structure above)
        if top.is_some() {
            self.find_structure(et, &names, &ids, &ns_list, &mut name, &mut info);
        }
        // generate a default tagInfo hash if necessary
        let info = info.unwrap_or_else(|| {
            // shorten tag name if necessary
            if let Some(shorten) = et.xmp().shorten_tags {
                name = shorten(&name);
            }
            crate::taginfo! { "Name" => name, "IsDefault" => 1, "Priority" => 0 }.into_ref()
        });
        // add tag Namespace entry for tags in variable-namespace tables
        if let Some(ns) = self.xmp_ns.as_ref().filter(|n| n.truthy()) {
            info.set("Namespace", ns);
        }
        if let Some((g0, g1)) = et.xmp().cur_uri.get(&self.ns).and_then(|u| exiftool_groups(u)) {
            info.set_groups(Rc::new(Groups::new(Some(g0), Some(g1), None)));
            // flag to avoid setting group 1 later
            info.set("StaticGroup1", 1);
        }
        // construct tag information for this unknown tag
        // -> make this a List or lang-alt tag if necessary
        if let [_, .., list, item] = self.props {
            let kind = list.strip_prefix(b"rdf:").filter(|l| matches!(*l, b"Bag" | b"Seq" | b"Alt"));
            if let (Some(kind), Some(_)) = (kind, list_index(item, b"rdf:li")) {
                if kind == b"Alt" && self.lang.as_ref().is_some_and(PStr::truthy) {
                    info.set_writable("lang-alt");
                } else {
                    info.set_list(kind);
                }
            }
        }
        let existing = self.table.info(&self.id);
        if existing.is_some_and(|t| Rc::ptr_eq(&t, &info)) {
            return info;
        }
        // save property list for verbose "adding" message unless this tag already exists
        if !self.table.contains(&self.id) {
            self.added = Some(names);
        }
        // if this is an empty structure, we must add a Struct field
        if self.is_empty_struct && !info.flag("Struct") {
            info.set_struct_table(Some(unknown_struct()));
        }
        info.set_hidden(2); // (don't show in -list outputs)
        let info = Rc::try_unwrap(info).unwrap_or_else(|t| TagInfo::clone(&t));
        add_tag_to_table(self.table, &self.id, info, false)
    }

    /// Look for a known structure that contains the property, and make the name of the tag from
    /// it. If this is a structure with fields of any namespace, a tag for the field is made from
    /// the definition of the top-level tag with the same name.
    fn find_structure(
        &mut self,
        et: &mut ExifTool,
        names: &[PStr],
        ids: &[PStr],
        ns_list: &[PStr],
        name: &mut PStr,
        info: &mut Option<TagRef>,
    ) {
        let mut field: PStr = PStr::EMPTY; // relative tag ID
        for i in (0..ids.len().saturating_sub(1)).rev() {
            field = [&names[i + 1][..], &field.ucfirst()].concat().into();
            let Some(parent) = self.table.info(&ids[i]) else { continue };
            let Some(fields) = parent.struct_table() else { continue };
            let flat = parent.str("FlatName").unwrap_or_else(|| parent.name());
            *name = [&flat[..], &field.ucfirst()].concat().into();
            // don't continue if structure is known but field is not
            if fields.flag("NAMESPACE") || !fields.exists("NAMESPACE") {
                return;
            }
            // this is a variable-namespace structure, so we must:
            // 1) get tagInfo from corresponding top-level XMP tag if it exists
            // 2) add new entry in this tag table, but with namespace prefix on tag ID
            // (translate to standard ExifTool namespace)
            let Some(ns) = ns_list.get(i + 1).map(std_ns) else { return };
            let xns = xmp_ns(&ns).filter(|n| n.truthy()).unwrap_or_else(|| ns.clone()); // standard XMP namespace
            // no need to continue with variable-namespace logic if
            // we are in our own namespace (right?)
            if xns == self.table.namespace().unwrap_or_default() {
                return;
            }
            let prefixed = |s: &PStr| PStr::from([&xns[..], b":", s].concat());
            self.id = prefixed(&self.tag); // add namespace to avoid collisions
            // change structure properties to add the standard XMP namespace
            // prefix for this field (needed for variable-namespace fields)
            if let Some(p) = self.struct_props.get_mut(i + 1).and_then(|p| p.first_mut()) {
                *p = prefixed(p);
            }
            // copy tagInfo entries from the existing top-level XMP tag
            let Some(source) = ns_table(&ns).and_then(|t| top_level_tag(et, t, names, i, &field)) else { return };
            // use existing definition if we already added this tag
            if let Some(t) = self.table.info(&self.id) {
                *info = Some(t);
                return;
            }
            // generate new tagInfo hash based on existing top-level tag
            let t = TagInfo::clone(&source);
            t.set_name([&flat[..], &source.name()].concat());
            // be careful not to copy elements we shouldn't...
            t.delete("Description"); // Description will be different
            // can't copy group hash because group 1 will be different and
            // we need to check this when writing tag to a specific group
            t.delete("Groups");
            if let Some(g) = source.groups() {
                t.set_groups(Rc::new(Groups::new(None, None, g.get(2))));
            }
            *info = Some(t.into_ref());
            return;
        }
    }

    /// Convert the value to a more sensible format and store it.
    fn store(&mut self, et: &mut ExifTool, info: &TagRef, val: Sv, is_xml_groups: bool) -> i64 {
        // convert rational and date values
        let format = info.writable().filter(|f| f.truthy());
        let auto = info.flag("IsDefault") && et.options.xmp_auto_conv.truthy();
        let raw = val.clone(); // save raw value for verbose output
        let mut val = val;
        let mut rational = None;
        let is_format = |f: &str| format.as_ref().is_some_and(|x| *x == f);
        let has_format = format.is_some() || auto;
        if let (Sv::Str(s), true) = (&raw, has_format) {
            let number = if auto || is_format("rational") { convert_rational(s) } else { None };
            if let Some(n) = number {
                val = n;
                rational = Some(s.clone());
            } else if auto || is_format("date") {
                let (date, is_std) = convert_xmp_date(s, auto);
                val = date.into();
                if is_std && self.added.is_some() {
                    match info.groups() {
                        Some(g) => g.set(2, "Time"),
                        None => info.set_groups(crate::groups!(2 => "Time")),
                    }
                    info.set_print_conv(Some(Conv::expr("$self->ConvertDateTime($val)")));
                }
            }
        }
        if has_format {
            // (this includes the references to binary values)
            if is_format("boolean") && et.xmp().validate.is_some() {
                self.validate_boolean(et, info, &val.to_pstr());
            }
            // protect against large binary data in unknown tags
            if auto && val.to_pstr().len() > 65536 {
                info.set_binary(1);
            }
        }
        if et.options.verbose.truthy() {
            let path = TagId::from(PStr::from(self.props.iter().map(|p| &p[..]).collect::<Vec<_>>().join(&b'/')));
            let shown = if raw.truthy() { raw } else { val.clone() };
            et.verbose_info(Some(&path), Some(info), &Parms::value(shown));
        }
        // store the value for this tag
        let Some(key) = et.found_tag(info, val) else { return 0 };
        self.set_extra(et, &key, info, rational, is_xml_groups);
        // allow read-only subdirectories (eg. embedded base64 XMP/IPTC in NKSC files)
        if let Some(sub) = info.sub_dir().filter(|_| !et.flag("IsWriting")) {
            self.process_sub_dir(et, &key, info, &sub);
        }
        1
    }

    fn validate_boolean(&self, et: &mut ExifTool, info: &TagRef, val: &PStr) {
        // (the anchors apply to one of the two words only)
        let is_one = |a: &str, b: &str| {
            let val = val.strip_suffix(b"\n").unwrap_or(val);
            val.starts_with(a.as_bytes()) || val.ends_with(b.as_bytes())
        };
        if is_one("True", "False") {
            return;
        }
        let tag = format!("Boolean value for XMP-{}:{} should be", self.ns, info.name());
        if is_one("true", "false") {
            et.warn_minor(format!("{tag} capitalized"), 1);
        } else {
            et.warn_minor(format!("{tag} \"True\" or \"False\""), 1);
        }
    }

    /// Save what belongs to this value but not to the definition of the tag, and tell about a
    /// new tag.
    fn set_extra(&mut self, et: &mut ExifTool, key: &PStr, info: &TagRef, rational: Option<PStr>, is_xml: bool) {
        // save original components of rational numbers (used when copying)
        if rational.is_some() {
            et.tag_extra.entry(key.clone()).or_default().rational = rational;
        }
        // save structure/list information if necessary
        let p = std::mem::take(&mut self.struct_props);
        if (p.len() > 1 || p.first().is_some_and(|p| p.len() > 1)) && !et.xmp().no_struct {
            et.tag_extra.entry(key.clone()).or_default().struct_props = Some(p);
            et.xmp().is_struct = true;
        }
        let ns = &self.ns;
        if is_xml {
            et.set_group_family(key, "XML", 0);
            et.set_group_family(key, [b"XML-", &ns[..]].concat(), 1);
        } else if ns.truthy() && !info.flag("StaticGroup1") {
            // set group1 dynamically according to the namespace
            et.set_group(key, [&self.table.group(0)[..], b"-", ns].concat());
        }
        if let (Some(names), true) = (&self.added, et.options.verbose.truthy()) {
            let mut props = Vec::new();
            if names.len() > 1 {
                info.set_flat(0); // this is a flattened tag
                let path = names.iter().map(|n| &n[..]).collect::<Vec<_>>().join(&b'/');
                props = [b" (", &path[..], b")"].concat();
            }
            let g1 = et.get_group(key, 1);
            let text = [et.indent.as_bytes(), b"[adding ", &g1, b":", &self.tag, b"]", &props, b"\n"].concat();
            et.vprint(0, text);
        }
    }

    fn process_sub_dir(&self, et: &mut ExifTool, key: &PStr, info: &TagRef, sub: &SubDir) {
        let mut data = et.raw_value(key).data();
        // decode if necessary (eg. Nikon XMP-ast:XMLPackets)
        if info.str("Encoding").is_some_and(|e| e == "Base64") {
            data = decode_base64(&data);
        }
        // process subdirectory information
        let mut dir = DirInfo::from_data(data);
        dir.dir_name = Some(sub.dir_name.clone().filter(|n| n.truthy()).unwrap_or_else(|| info.name()));
        dir.tag_info = Some(info.clone());
        dir.set("IgnoreProp", sub.get("IgnoreProp")); // (allow XML to ignore specified properties)
        dir.set("IsExtended", 1); // (hack to avoid Duplicate warning for embedded XMP)
        dir.set("NoStruct", 1); // (don't try to build structures since this isn't true XMP)
        dir.set("NoBlockSave", 1); // (don't save as a block because we already did this)
        let old_order = byte_order();
        if let Some(o) = sub.byte_order.as_ref().filter(|o| o.truthy()) {
            set_byte_order(o);
        }
        let old_ns = std::mem::take(&mut et.xmp().defined_ns);
        let table = sub.tag_table.as_ref().and_then(get_tag_table).unwrap_or(self.table);
        et.process_directory_with(&mut dir, table, sub.process_proc.as_ref());
        set_order(old_order);
        et.xmp().defined_ns = old_ns;
    }
}

/// Definition of the top-level tag that corresponds to the field at `i + 1` of a structure.
fn top_level_tag(et: &mut ExifTool, table: Table, names: &[PStr], i: usize, field: &PStr) -> Option<TagRef> {
    let tag = et.get_tag_info(table, field);
    if tag.as_ref().is_some_and(|t| t.flat().is_none_or(|f| f == 0)) {
        return tag;
    }
    // again, we must initialize flattened tags if necessary
    // (but don't bother to recursively apply full logic to
    //  allow nested variable-namespace structures until someone
    //  actually wants to do such a silly thing)
    let mut id = PStr::EMPTY;
    for name in &names[i + 1..] {
        id = [&name[..], &id.ucfirst()].concat().into();
        if table.info(&id).is_some_and(|t| t.flag("Struct")) {
            let added = add_flattened_tags(table, Some(&id.into()), false, false);
            return if added != 0 { table.info(field) } else { tag };
        }
    }
    tag
}

/// `{ STRUCT_NAME => 'XMP Unknown' }`: a structure without known fields.
pub fn unknown_struct() -> Table {
    Table::empty_struct("XMP Unknown")
}

/// Family 0 and 1 groups from a namespace URI in an RDF/XML file that was written by ExifTool:
/// `m{^http://ns.exiftool.(?:ca|org)/(.*?)/(.*?)/}`
fn exiftool_groups(uri: &[u8]) -> Option<(PStr, PStr)> {
    let rest = strip_pattern(uri, b"http://ns.exiftool.")?;
    let rest = rest.strip_prefix(b"ca/").or_else(|| rest.strip_prefix(b"org/"))?;
    let mut parts = rest.splitn(3, |&b| b == b'/');
    let (g0, g1, _) = (parts.next()?, parts.next()?, parts.next()?);
    // apply a little magic to recover original group names
    // from this exiftool-written RDF/XML file
    if g1 == b"System" {
        return Some(("XML".into(), "XML-System".into()));
    }
    if g1.first().is_some_and(u8::is_ascii_digit) {
        // URI's with only family 0 are internal tags from the source file,
        // so change the group name to avoid confusion with tags from this file
        return Some(("XML".into(), [b"XML-", g0].concat().into()));
    }
    Some((g0.into(), g1.into()))
}
