// SPDX-License-Identifier: GPL-3.0-or-later
//! XMP, and other formats based on XML (XMP.pm).
//!
//! [`process_xmp`] identifies the kind of data and its encoding, [`parser`] walks through the
//! XML elements, and [`found_xmp`] stores each value. A value is identified by its property
//! path: the names of all elements that contain it, starting with `x:xmpmeta`, `rdf:RDF` and
//! `rdf:Description`. There is a tag table for each XMP namespace; definitions for tags which
//! aren't in these tables are added while a file is read.
//!
//! Fields of structures are stored as separate ("flattened") tags. If the Struct option is
//! set, [`super::xmp_struct`] puts the structures together again in the end.

// @perl Image::ExifTool::XMP::AUTOLOAD (not needed)

mod blank;
mod found;
mod parser;
mod process;
mod xml;

pub use blank::{process_blank_info, save_blank_info, BlankInfo};
pub use found::found_xmp;
pub(super) use found::unknown_struct;
pub use process::process_xmp;
pub use xml::{
    decode_base64, encode_base64, escape_xml, full_escape_xml, full_unescape_xml, unescape_with, unescape_xml,
    EntityLookup,
};

use super::xmp_struct::restore_struct;
use crate::data::Node;
use crate::engine::binary::{byte_order, set_byte_order, set_order};
use crate::engine::charset;
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::raf::Raf;
use crate::engine::table::{self, add_tag_to_table, get_tag_table, raw_table, Table};
use crate::engine::tag::{Conv, Groups, TagId, TagInfo, TagRef};
use crate::engine::{ExifTool, FxIndexMap};
use crate::{pcat, pdata};
use crate::perl::regex::split_words;
use crate::perl::{num, warn, Hv, PStr, Sv};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;

crate::subs! { "Image::ExifTool::XMP" =>
    Process ProcessXMP = process_xmp;
    Lang GetLangInfo = get_lang_info;
    Val EscapeXML = |_, a| escape_xml(&arg(a, 0)).into();
    Val UnescapeXML = |_, a| unescape_xml(&arg(a, 0)).into();
    Val FullEscapeXML = |_, a| full_escape_xml(&arg(a, 0)).into();
    Val FullUnescapeXML = |_, a| full_unescape_xml(&arg(a, 0)).into();
    Mut FixUTF8 = fix_utf8;
    Mut ConvertRational = |_, a| match a.first().and_then(|v| convert_rational(&v.to_pstr())) {
        Some(number) => {
            a[0] = number;
            Sv::Int(1)
        }
        None => Sv::Undef,
    };
    Val DecodeBase64 = |_, a| Sv::bin(decode_base64(&arg(a, 0)));
    Val StandardLangCase = |_, a| standard_lang_case(&arg(a, 0)).into();
    Val PrintLensID = print_lens_id;
    Ctx ConvertXMPDate = (
        |_, a| convert_xmp_date(&arg(a, 0), a.get(1).is_some_and(Sv::truthy)).0.into(),
        |_, a| {
            let (date, is_complete) = convert_xmp_date(&arg(a, 0), a.get(1).is_some_and(Sv::truthy));
            std::iter::once(date.into()).chain(is_complete.then_some(Sv::Int(1))).collect()
        },
    );
    Val ConvertRationalList = |_, a| convert_rational_list(&arg(a, 0)).into();
    Val RegisterNamespace = |_, a| a.first().map_or(Sv::Undef, register_namespace_of);
}

/// An argument of a subroutine as a string.
fn arg(a: &[Sv], i: usize) -> PStr {
    a.get(i).map(Sv::to_pstr).unwrap_or_default()
}

/// `FixUTF8(\$str, $bad)`
fn fix_utf8(_: &mut ExifTool, a: &mut [Sv]) -> Sv {
    let bad = a.get(1).filter(|b| b.is_defined()).map(Sv::to_pstr);
    let Some(Sv::Ref(r)) = a.first() else { return Sv::Undef };
    let mut s = r.borrow().to_pstr();
    let fixed = charset::fix_utf8(&mut s, bad.as_deref());
    if fixed {
        *r.borrow_mut() = s.into();
    }
    Sv::bool(fixed)
}

// ---- interface to the parser -------------------------------------------------------------

/// Attributes of an XML element.
pub type Attrs = FxIndexMap<PStr, PStr>;

/// Called for each value with the names of the elements that contain it (the last one is the
/// property itself), its attributes if it is the text of an element, and the tag table.
/// Returns 1 if this was a valid tag.
pub type FoundProc = fn(&mut ExifTool, Table, &[PStr], &PStr, Option<&Attrs>) -> i64;

/// Called for each element before its attributes are used: may change the attributes (names
/// in their original order, and values by name), the name and the text of the element.
/// Returns true if the text was changed.
pub type AttrProc = fn(&mut Vec<PStr>, &mut Attrs, &mut PStr, &mut PStr) -> bool;

/// `XMPParseOpts`: functions that replace parts of the XMP parser for other kinds of XML.
/// Set [`DirInfo::xmp_opts`] before calling [`process_xmp`].
#[derive(Clone, Copy, Default)]
pub struct ParseOpts {
    pub attr_proc: Option<AttrProc>,
    pub found_proc: Option<FoundProc>,
}

/// Namespace prefixes, or anything else that is looked up by name.
type NameMap = FxHashMap<PStr, PStr>;

/// `%nsUsed`: URI of the namespaces in a file by prefix.
pub type NsMap = FxIndexMap<PStr, PStr>;

/// What the functions in this module keep in the ExifTool object.
#[derive(Default)]
pub struct State {
    /// `curURI`: namespace URI for each prefix used so far in this XMP.
    cur_uri: NameMap,
    /// `curNS`: prefix for each of these URIs.
    cur_ns: NameMap,
    /// `xlatNS`: translation of prefixes in the current element.
    xlat_ns: Rc<RefCell<NameMap>>,
    /// `definedNS`: prefixes that are defined (1), out of scope (0), or were reported as
    /// undefined (-1).
    defined_ns: FxHashMap<PStr, i64>,
    /// `XMPParseOpts`
    opts: ParseOpts,
    /// `XmpAbout`: the `rdf:about` attribute.
    pub about: Option<PStr>,
    /// `XmpValidate`: property paths found so far, if XMP should be validated.
    validate: Option<FxHashSet<PStr>>,
    /// `XmpValidateLangAlt`: property paths of alternate languages with the language.
    validate_lang: FxHashSet<(PStr, PStr)>,
    /// `NO_STRUCT`: don't save information about structures.
    no_struct: bool,
    /// `IsStruct`: found structures to be restored.
    is_struct: bool,
    /// `XMP_IS_XML`
    pub is_xml: bool,
    /// `XMP_IS_SVG`
    pub is_svg: bool,
    /// `XMP_NO_XPACKET`: 1 if there is no xpacket element, 2 if there is a byte order mark,
    /// or else 0.
    pub no_xpacket: i64,
    /// `XMP_CAPTURE`: properties found while XMP is read in order to write it.
    pub capture: Option<Capture>,
    /// `XMP_NS`: namespaces used in this XMP.
    pub used_ns: NsMap,
    /// `XMP_ERROR`
    pub error: Option<PStr>,
    /// `XMP_NO_XMPMETA`: there was no `x:xmpmeta` element.
    pub no_xmpmeta: bool,
    /// `XmpIgnoreProps`: outermost properties that are removed from all property paths.
    pub ignore_props: Vec<PStr>,
    /// `ShortenXmpTags`: function to shorten names of tags that aren't known.
    pub shorten_tags: Option<fn(&PStr) -> PStr>,
}

/// `%capture`: value and attributes of each property by its path.
pub type Capture = std::collections::BTreeMap<PStr, (PStr, Attrs)>;

impl ExifTool {
    /// State of the XMP functions.
    pub fn xmp(&mut self) -> &mut State {
        self.state::<State>()
    }

    /// Are the properties only collected, because XMP is read in order to write it? (ExifTool
    /// also does this for the next file after it couldn't write a file that isn't XMP, so nothing
    /// is found there.)
    fn is_capturing_xmp(&mut self) -> bool {
        self.xmp().capture.is_some() || self.flag("XMP_CAPTURE")
    }
}

// ---- namespaces ---------------------------------------------------------------------------

/// Lookups for namespaces. They grow when namespaces are registered, and by names found in
/// files.
struct Namespaces {
    /// `%nsURI`: URI by prefix.
    uri: NameMap,
    /// `%uri2ns`: prefix by URI.
    prefix: FxIndexMap<PStr, PStr>,
    /// `%stdXlatNS`: the name that ExifTool uses for some prefixes.
    std_xlat: NameMap,
    /// `%xmpNS`: the reverse of this.
    xmp_ns: NameMap,
    /// `%ignoreProp`: other properties that don't contribute to tag names.
    ignore_prop: FxHashSet<PStr>,
}

thread_local! {
    static NAMESPACES: RefCell<Namespaces> = RefCell::new(Namespaces::load());
}

impl Namespaces {
    fn load() -> Namespaces {
        let pairs = |n: Node| n.iter().map(|(k, v)| (PStr::from_static(k), v.to_pstr()));
        Namespaces {
            uri: pairs(pdata!("Image::ExifTool::XMP::nsURI")).collect(),
            prefix: pairs(pdata!("XMP.pm/uri2ns")).collect(),
            std_xlat: pairs(pdata!("Image::ExifTool::XMP::stdXlatNS")).collect(),
            xmp_ns: pairs(pdata!("XMP.pm/xmpNS")).collect(),
            ignore_prop: FxHashSet::default(),
        }
    }
}

/// `$nsURI{$ns}`
pub fn ns_uri(ns: &[u8]) -> Option<PStr> {
    NAMESPACES.with_borrow(|n| n.uri.get(ns).cloned())
}

/// `$uri2ns{$uri}`
pub fn uri_ns(uri: &[u8]) -> Option<PStr> {
    NAMESPACES.with_borrow(|n| n.prefix.get(uri).cloned())
}

/// `$stdXlatNS{$ns} || $ns`: name of a namespace in the group names of ExifTool.
pub fn std_ns(ns: &PStr) -> PStr {
    NAMESPACES.with_borrow(|n| n.std_xlat.get(ns).unwrap_or(ns).clone())
}

/// `$xmpNS{$ns}`: standard prefix for a namespace that ExifTool calls differently.
fn xmp_ns(ns: &PStr) -> Option<PStr> {
    NAMESPACES.with_borrow(|n| n.xmp_ns.get(ns).cloned())
}

/// White space in regular expressions
pub(crate) fn is_space(b: &u8) -> bool {
    matches!(b, b' ' | 9..=13)
}

/// Split a property name at its first colon: `/(.*?):(.*)/`.
fn split_prefix(prop: &PStr) -> Option<(PStr, PStr)> {
    let i = prop.iter().position(|&b| b == b':')?;
    Some((prop.slice(..i), prop.slice(i + 1..)))
}

/// The rest of a string after a prefix in which '.' stands for any character.
pub(crate) fn strip_pattern<'a>(s: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (start, rest) = s.split_at_checked(prefix.len())?;
    start.iter().zip(prefix).all(|(b, p)| b == p || (*p == b'.' && *b != b'\n')).then_some(rest)
}

/// Is this the element that contains the properties? (`/rdf:Description( |$)/`)
pub(crate) fn is_description(prop: &[u8]) -> bool {
    let name = b"rdf:Description";
    prop.windows(name.len()).enumerate().any(|(i, w)| w == name && matches!(prop.get(i + name.len()), None | Some(b' ')))
}

/// The number after a name: "10" for "rdf:li 10".
fn list_index<'a>(prop: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let n = prop.strip_prefix(name)?.strip_prefix(b" ")?;
    (!n.is_empty() && n.iter().all(u8::is_ascii_digit)).then_some(n)
}

/// `$ignoreNamespace{$ns} or $ignoreProp{$prop} or $ignoreEtProp{$et_prop}`
fn is_ignored(ns: &[u8], prop: &[u8], et_prop: &[u8]) -> bool {
    pdata!("XMP.pm/ignoreNamespace").contains(ns)
        || NAMESPACES.with_borrow(|n| !n.ignore_prop.is_empty() && n.ignore_prop.contains(prop))
        || (ns == b"et" && pdata!("XMP.pm/ignoreEtProp").contains(et_prop))
}

/// The main table, which has a tag for each namespace.
fn main_table() -> Table {
    raw_table("Image::ExifTool::XMP::Main").unwrap_or_else(|| table::table("XMP::Main"))
}

/// The table for a namespace, if ExifTool knows it.
fn ns_table(ns: &PStr) -> Option<Table> {
    let info = main_table().info(ns)?;
    let name = info.sub_dir()?.tag_table.clone()?;
    get_tag_table(&name)
}

/// `RegisterNamespace($table)`: add the namespace of a user-defined table or structure to the
/// lookups if it is given with its URI. Afterwards, the `NAMESPACE` of the table is a string,
/// which is returned.
///
/// @perl Image::ExifTool::XMP::RegisterNamespace
pub fn register_namespace(table: Table) -> PStr {
    let ns = table.get("NAMESPACE");
    let Some(prefix) = add_namespaces(&ns) else { return ns.to_pstr() };
    table.set("NAMESPACE", &prefix);
    prefix
}

/// The same for a table in Perl code. In a configuration file this is still a normal hash.
fn register_namespace_of(table: &Sv) -> Sv {
    match table {
        Sv::Table(t) => register_namespace(*t).into(),
        Sv::Hash(h) => {
            let ns = table.get("NAMESPACE");
            let Some(prefix) = add_namespaces(&ns) else { return ns };
            h.borrow_mut().insert("NAMESPACE".into(), prefix.clone().into());
            prefix.into()
        }
        _ => Sv::Undef,
    }
}

/// Add the namespaces that are given with their URIs, and return the prefix (the first one if
/// there are several). The result is `None` if this is only a prefix.
fn add_namespaces(ns: &Sv) -> Option<PStr> {
    match ns {
        // recognize as either a list or hash
        Sv::Array(l) => {
            let l = l.borrow();
            let item = |i: usize| l.get(i).map(Sv::to_pstr).unwrap_or_default();
            let (ns, uri) = (item(0), item(1));
            add_namespace(&ns, &uri);
            Some(ns)
        }
        Sv::Hash(h) => {
            // allow multiple namespace definitions
            let mut list: Vec<(PStr, PStr)> = h.borrow().iter().map(|(k, v)| (k.clone(), v.to_pstr())).collect();
            list.sort();
            for (ns, uri) in list.iter().rev() {
                if ns_uri(ns).is_some_and(|u| u.truthy() && u != *uri) {
                    warn(format!("User-defined namespace prefix '{ns}' conflicts with existing namespace\n"));
                }
                add_namespace(ns, uri);
            }
            Some(list.first().map(|(ns, _)| ns.clone()).unwrap_or_default())
        }
        _ => None,
    }
}

fn add_namespace(ns: &PStr, uri: &PStr) {
    NAMESPACES.with_borrow_mut(|n| {
        n.uri.insert(ns.clone(), uri.clone());
        n.prefix.insert(uri.clone(), ns.clone());
    });
}

// ---- tags ---------------------------------------------------------------------------------

/// `GetXMPTagID($props, \@structProps, \@nsList)`: tag ID for a property path, and the
/// namespace of the first property that contributes to it (empty if there is none).
///
/// `struct_props` receives a list for each property which contributes to the tag ID: its name,
/// followed by the list indices after it. `ns_list` receives the namespaces of these properties.
///
/// @perl Image::ExifTool::XMP::GetXMPTagID
pub fn get_xmp_tag_id(
    props: &[PStr],
    mut struct_props: Option<&mut Vec<Vec<PStr>>>,
    mut ns_list: Option<&mut Vec<PStr>>,
) -> (Option<PStr>, PStr) {
    let mut tag: Option<Vec<u8>> = None;
    let mut namespace = PStr::EMPTY;
    for prop in props {
        // split name into namespace and property name
        // (Note: namespace can be '' for property qualifiers)
        let (ns, nm) = split_prefix(prop).unwrap_or_else(|| (PStr::EMPTY, prop.clone()));
        if is_ignored(&ns, prop, prop) {
            // special case: don't ignore rdf numbered items
            // (not technically allowed in XMP, but used in RDF/XML)
            match prop.strip_prefix(b"rdf:_") {
                Some(n) if !n.is_empty() && n.iter().all(u8::is_ascii_digit) => {
                    if let Some(tag) = &mut tag {
                        tag.push(b'_');
                        tag.extend_from_slice(n);
                    }
                }
                _ => {
                    // save list index if necessary for structures
                    if let Some(last) = struct_props.as_mut().and_then(|p| p.last_mut()) {
                        last.extend(list_index(prop, b"rdf:li").map(PStr::from));
                    }
                    continue;
                }
            }
        } else {
            let nm = tag_name(&ns, nm);
            match &mut tag {
                Some(tag) => tag.extend_from_slice(&nm.ucfirst()), // add to tag name
                None => tag = Some(nm.to_vec()),
            }
            // save structure information if necessary
            if let Some(p) = &mut struct_props {
                p.push(vec![nm]);
                if let Some(l) = &mut ns_list {
                    l.push(ns.clone());
                }
            }
        }
        // save namespace of first property to contribute to tag name
        if !namespace.truthy() {
            namespace = ns;
        }
    }
    (tag.map(PStr::from), if namespace.truthy() { namespace } else { PStr::EMPTY })
}

/// The part of a tag ID that comes from one property.
fn tag_name(ns: &PStr, nm: PStr) -> PStr {
    // remove nodeID if it exists
    let nm = match nm.iter().position(|&b| b == b' ') {
        Some(i) => nm.slice(..i),
        None => nm,
    };
    if nm.iter().any(u8::is_ascii_lowercase) {
        return nm;
    }
    // all uppercase is ugly, so convert it (unless the tag exists)
    if ns_table(&std_ns(ns)).is_some_and(|t| t.contains(&nm) || (table::is_special(&nm) && t.flag(&nm.to_text()))) {
        return nm;
    }
    let mut out = Vec::with_capacity(nm.len());
    let mut chars = nm.iter().map(u8::to_ascii_lowercase).peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(next) if c == b'_' && next.is_ascii_lowercase() => {
                out.push(next.to_ascii_uppercase());
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out.into()
}

/// The structure of a tag. If it is given by the name of a structure in the configuration file,
/// which is allowed for backward compatibility only, the name is replaced.
pub(crate) fn struct_table(info: &TagRef) -> Option<Table> {
    if let Some(t) = info.struct_table() {
        return Some(t);
    }
    let name = info.str("Struct")?;
    let Sv::Hash(all) = crate::perl::eval::package_hash("Image::ExifTool::UserDefined::xmpStruct")? else {
        return None;
    };
    let def = all.borrow().get(&name).cloned()?;
    let t = match def {
        Sv::Table(t) => t,
        Sv::Hash(_) => {
            let t = Table::struct_from_sv(&def);
            all.borrow_mut().insert(name.clone(), Sv::Table(t)); // (used by all tags with this name)
            t
        }
        _ => return None,
    };
    if !t.flag("STRUCT_NAME") {
        t.set("STRUCT_NAME", format!("XMP {name}"));
    }
    info.set_struct_table(Some(t));
    info.set_sub_dir(None); // deprecated use of SubDirectory in Struct tags
    Some(t)
}

/// `AddFlattenedTags($table, $tagID, $noSubStruct, $hidden)`: add a tag for each field of the
/// structures in a table, or of a single one. Returns the number of tags added.
///
/// @perl Image::ExifTool::XMP::AddFlattenedTags
pub fn add_flattened_tags(table: Table, id: Option<&TagId>, no_sub_struct: bool, hidden: bool) -> i64 {
    let ids = match id {
        Some(id) => vec![id.clone()],
        None => {
            let has_struct = |id: &TagId| table.info(id).is_some_and(|t| t.flag("Struct"));
            table.keys().into_iter().filter(has_struct).collect()
        }
    };
    let mut count = 0;
    for id in &ids {
        let Some(info) = table.info(id) else { continue };
        if info.flag("Flattened") {
            continue; // only generate flattened tags once
        }
        info.set("Flattened", 1);
        let Some(fields) = struct_table(&info) else { continue };
        for field in fields.keys() {
            let Some(def) = fields.info(&field) else { continue };
            // don't flatten lang-alt tags, or sub-structures if specified
            if def.lang_code().is_some_and(|l| l.truthy()) || (no_sub_struct && def.flag("Struct")) {
                continue;
            }
            let (flat, added) = match flattened_tag(table, id, &info, &field.to_pstr(), &def, hidden) {
                Some(f) => f,
                None => continue,
            };
            count += i64::from(added);
            set_flattened(table, &info, fields, &def, &flat);
            // recursively generate flattened tags for sub-structures
            if !flat.flag("Struct") {
                continue;
            }
            let flat_id = flat_id(id, &field.to_pstr());
            if flat_id.len() > 250 {
                warn(format!("Possible deep recursion for tag {flat_id}\n"));
                break;
            }
            // reset flattened tag just in case we flattened hierarchy in the wrong order
            // because we must start from the outermost structure to get the List flags right
            // (this should only happen when building tag tables)
            flat.delete("Flattened");
            count += add_flattened_tags(table, Some(&flat_id.into()), flat.flag("NoSubStruct"), false);
        }
    }
    count
}

/// ID of the flattened tag for a field.
fn flat_id(id: &TagId, field: &PStr) -> PStr {
    [&id.to_pstr()[..], &field.ucfirst()].concat().into()
}

/// The flattened tag for a field of a structure, which is added to the table if it doesn't
/// exist (then the second result is true). `None` if there is another tag with this ID.
fn flattened_tag(
    table: Table,
    id: &TagId,
    parent: &TagRef,
    field: &PStr,
    def: &TagRef,
    hidden: bool,
) -> Option<(TagRef, bool)> {
    let flat_id = flat_id(id, field);
    if let Some(entry) = table.entry(&flat_id) {
        let Some(flat) = entry.single() else {
            warn(format!("{flat_id} is not a HASH!\n")); // (to be safe)
            return None;
        };
        // pre-defined flattened tags should have Flat flag set
        if flat.flat().is_none() && flat.flag("NotFlat") {
            return None;
        }
        flat.set_flat(0);
        // copy all missing entries from field information
        for key in def.keys() {
            let key = key.to_text();
            // must not copy PropertyPath (but can't delete it afterwards
            // because the flat tag may already have this set)
            if key == "PropertyPath" || flat.has(&key) {
                continue;
            }
            match (&key[..], def.groups()) {
                ("Groups", Some(g)) => flat.set_groups(Rc::new(g.copy())),
                _ => flat.set(&key, def.get(&key)),
            }
        }
        // re-generate List flag unless it is set to 0
        if flat.is_list() {
            flat.delete("List");
        }
        return Some((flat.clone(), false));
    }
    // generate new flattened tag information based on structure field
    let prefix = parent.str("FlatName").unwrap_or_else(|| parent.name());
    let field_flat = def.str("FlatName").filter(|n| n.truthy());
    let name = [&prefix[..], &field_flat.clone().unwrap_or_else(|| field.ucfirst())].concat();
    let flat = TagInfo::clone(def);
    flat.set_name(&name);
    flat.set_flat(0);
    if !hidden {
        flat.set_hidden(0);
    }
    if field_flat.is_some() {
        flat.set("FlatName", name);
    }
    // make a copy of the Groups hash if necessary
    if let Some(g) = def.groups() {
        flat.set_groups(Rc::new(g.copy()));
    }
    // add new flattened tag to table
    Some((add_tag_to_table(table, flat_id, flat, false), true))
}

/// Set the attributes of a flattened tag that come from the structure and the tag for it.
fn set_flattened(table: Table, parent: &TagRef, fields: Table, def: &TagRef, flat: &TagRef) {
    // propagate List flag (unless set to 0 in pre-defined flattened tag)
    if flat.list().is_none() {
        if def.is_list() {
            flat.set("List", def.list());
        } else if parent.is_list() {
            flat.set_list("1");
        }
    }
    // set group 2 name from the first existing family 2 group in the:
    // 1) structure field Groups, 2) structure table GROUPS, 3) structure tag Groups
    let group2 = |g: Option<PStr>| g.filter(|g| g.truthy());
    let name = group2(def.groups().and_then(|g| g.get(2)))
        .or_else(|| group2(fields.groups().get(2)))
        .or_else(|| group2(parent.groups().and_then(|g| g.get(2))))
        .unwrap_or_else(|| table.group(2));
    match flat.groups() {
        Some(g) => g.set(2, name),
        None => flat.set_groups(Rc::new(Groups::new(None, None, Some(name)))),
    }
    // save reference to top-level and parent structures
    let root = parent.get("RootTagInfo");
    flat.set("RootTagInfo", if root.truthy() { root } else { parent.into() });
    flat.set("ParentTagInfo", parent);
}

/// `GetLangInfo($tagInfo, $langCode)`: definition of a tag for another language, or `None` if
/// the tag doesn't support alternate languages.
///
/// @perl Image::ExifTool::XMP::GetLangInfo
pub fn get_lang_info(_: &mut ExifTool, tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    // only allow alternate language tags in lang-alt lists
    if tag.writable()? != "lang-alt" {
        return None;
    }
    // RFC 3066 specifies '-' as a separator
    let lang: Vec<u8> = lang.iter().map(|&b| if b == b'_' { b'-' } else { b }).collect();
    table::get_lang_info(tag, &lang)
}

/// `StandardLangCase($lang)`: language code in standard case ("en-US").
///
/// @perl Image::ExifTool::XMP::StandardLangCase
pub fn standard_lang_case(lang: &[u8]) -> PStr {
    // make 2nd subtag uppercase only if it is 2 letters
    let first = match lang.iter().take_while(|b| b.is_ascii_alphabetic()).count() {
        1 if matches!(lang[0], b'x' | b'X' | b'i' | b'I') => 1,
        n @ 2..=3 => n,
        _ => 0,
    };
    let mut out = lang.to_ascii_lowercase();
    if first > 0 && lang.get(first) == Some(&b'-') {
        let sub = &lang[first + 1..];
        let is_word = |b: Option<&u8>| b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
        if sub.len() >= 2 && sub[..2].iter().all(u8::is_ascii_alphabetic) && !is_word(sub.get(2)) {
            out[first + 1..first + 3].make_ascii_uppercase();
            out.truncate(out.iter().position(|&b| b == b'\n').unwrap_or(out.len()));
        }
    }
    out.into()
}

/// `ScanForXMP($et, $raf)`: look for XMP anywhere in a file. Returns true if there is any.
/// (Currently only recognizes UTF8-encoded XMP.)
///
/// @perl Image::ExifTool::XMP::ScanForXMP
pub fn scan_for_xmp(et: &mut ExifTool, raf: &Raf) -> bool {
    const BEGIN: &[u8] = b"<?xpacket begin=";
    et.vprint(0, "Scanning for XMP\n");
    let mut last = Vec::new();
    let mut xmp: Option<Vec<u8>> = None;
    let mut buff: Option<PStr> = None;
    let xmp = loop {
        let mut data = match buff.take() {
            Some(b) => b,
            None => {
                let b = raf.read(65536);
                if b.is_empty() {
                    return false;
                }
                b
            }
        };
        let mut found = match xmp.take() {
            Some(x) => x,
            None => {
                last.extend_from_slice(&data);
                let Some(i) = find(&last, 0, BEGIN) else {
                    // must keep last 15 bytes to match 16-byte "xpacket begin" string
                    last = data[data.len().saturating_sub(15)..].to_vec();
                    continue;
                };
                data = last[i + BEGIN.len()..].into();
                BEGIN.to_vec()
            }
        };
        // start for "xpacket end" scan (18 = length("<?xpacket end...") - 1)
        let start = found.len().saturating_sub(18);
        found.extend_from_slice(&data); // add new data to our XMP
        let Some(end) = find_packet_end(&found, start) else {
            xmp = Some(found);
            continue;
        };
        buff = Some(found[end..].into()); // save data after end of XMP
        found.truncate(end); // isolate XMP
        // check XMP for validity (not valid if it contains null bytes)
        match found.iter().rposition(|&b| b == 0) {
            None => break found,
            Some(i) => last = found[i + 1..].to_vec(), // re-parse beginning after last null byte
        }
    };
    if !et.flag("FileType") {
        let ext = et.get("FILE_EXT");
        et.set("FILE_TYPE", ext);
        et.set_file_type_to(Some("<unknown file containing XMP>"), None, Some(""));
    }
    let mut dir = DirInfo::from_data(xmp);
    process_xmp(et, &mut dir, Table::none());
    true
}

/// Position after `/<\?xpacket end=['"][wr]['"]\?>/`
fn find_packet_end(d: &[u8], mut pos: usize) -> Option<usize> {
    const END: &[u8] = b"<?xpacket end=";
    loop {
        let i = find(d, pos, END)? + END.len();
        if let Some([b'\'' | b'"', b'w' | b'r', b'\'' | b'"', b'?', b'>']) = d.get(i..i + 5) {
            return Some(i + 5);
        }
        pos = i;
    }
}

/// Position of a string at or after `from`.
fn find(d: &[u8], from: usize, s: &[u8]) -> Option<usize> {
    let first = *s.first()?;
    let mut pos = from;
    loop {
        pos += d.get(pos..)?.iter().position(|&b| b == first)?;
        if d[pos..].starts_with(s) {
            return Some(pos);
        }
        pos += 1;
    }
}

// ---- conversions ----------------------------------------------------------------------------

/// `PrintLensID($self, $id, $make, $info, $focalLength, $lensModel, $maxAv)`: print conversion
/// for XMP-aux:LensID. (Yes, this is ugly: blame Adobe.)
///
/// @perl Image::ExifTool::XMP::PrintLensID
fn print_lens_id(et: &mut ExifTool, a: &[Sv]) -> Sv {
    let val = |i: usize| a.get(i).cloned().unwrap_or_default();
    let mut id = val(1).to_pstr();
    let (make, info, focal, model, max_av) = (val(2).to_pstr().to_ascii_lowercase(), val(3), val(4), val(5), val(6));
    let contains = |s: &str| find(&make, 0, s.as_bytes()).is_some();
    // (missing: Olympus, no XMP:LensID written by Adobe)
    for mk in ["Canon", "Nikon", "Pentax", "Sony", "Sigma", "Samsung", "Leica"] {
        // (Pentax changed its name to Ricoh)
        if !contains(&mk.to_ascii_lowercase()) && !(mk == "Pentax" && contains("ricoh")) {
            continue;
        }
        // get name of module containing the lens lookup (default "Make.pm")
        let module = match mk {
            "Sigma" => "SigmaRaw",
            "Leica" => "Panasonic",
            _ => mk,
        };
        table::require(module);
        // get the name of the lens name lookup (default "makeLensTypes")
        let name = if mk == "Nikon" { "nikonLensIDs".into() } else { format!("{}LensTypes", mk.to_ascii_lowercase()) };
        let Some(lenses) = Node::root(&format!("Image::ExifTool::{module}::{name}")) else { break };
        // short and long focal length, max aperture at short focal length and at long focal length
        let mut lens = [Sv::Undef, Sv::Undef, Sv::Undef, Sv::Undef];
        if info.truthy() {
            for (l, v) in lens.iter_mut().zip(split_words(&info.to_pstr())) {
                if v != "undef" {
                    *l = v.into();
                }
            }
            // for Sony and ambiguous LensID, $info data may be incorrect:
            // use only if it agrees with $focalLength and $maxAv (ref JR)
            // (the values may be text, about which Perl warns)
            let is_less = |v: &Sv, lo: &Sv, d: f64| {
                let lo = num::use_as_number(lo, "", "subtraction (-)") - d;
                num::use_as_number(v, "", "numeric lt (<)") < lo
            };
            let is_greater = |v: &Sv, hi: &Sv, d: f64| {
                let hi = num::use_as_number(hi, "", "addition (+)") + d;
                num::use_as_number(v, "", "numeric gt (>)") > hi
            };
            let outside = |v: &Sv, lo: &Sv, hi: &Sv, d: f64| {
                v.truthy() && ((lo.truthy() && is_less(v, lo, d)) || (hi.truthy() && is_greater(v, hi, d)))
            };
            let [sf, lf, sa, la] = &lens;
            if mk == "Sony" && (outside(&focal, sf, lf, 0.5) || outside(&max_av, sa, la, 0.15)) {
                lens = Default::default();
            } else if max_av.truthy() {
                // (using the short-focal-length max aperture in place of MaxAperture
                // is a bad approximation, so don't do this if MaxApertureValue exists)
                lens[2] = Sv::Undef;
            }
        }
        if mk == "Pentax" && !id.is_empty() && id.iter().all(u8::is_ascii_digit) {
            // for Pentax, CS4 stores an int16u, but we use 2 x int8u
            let n = Sv::Str(id.clone()).to_int();
            id = format!("{} {}", n >> 8 & 0xff, n & 0xff).into();
        }
        let conv = if mk == "Nikon" { nikon_lenses(lenses, &mut id) } else { lenses.to_sv() };
        let known = conv.as_hash().and_then(|h| h.get(&id).cloned()).filter(Sv::truthy);
        let text = known.unwrap_or_else(|| pcat!["Unknown (", id, ")"].into());
        let [sf, lf, sa, _] = lens;
        let args = [Sv::Et, text, conv, Sv::Undef, id.into(), focal, sa, max_av, sf, lf, model];
        return match et.call_code(
            &crate::engine::registry::find_code("Image::ExifTool::Exif::PrintLensID"),
            &mut args.to_vec(),
        ) {
            Ok(v) => v,
            Err(e) => {
                warn(e);
                Sv::Undef
            }
        };
    }
    pcat!["Unknown (", id, ")"].into()
}

/// All lenses of Nikon whose ID begins with the given number. (Nikon is a special case because
/// Adobe doesn't store the full LensID. Apple Photos does, but we have to convert it back to hex.)
fn nikon_lenses(lenses: Node, id: &mut PStr) -> Sv {
    let mut hex = crate::perl::sprintf(b"%X", &[Sv::Str(id.clone())]).to_string();
    if hex.len() & 1 != 0 {
        hex.insert(0, '0'); // pad with leading 0 if necessary
    }
    // put spaces between bytes
    let bytes: Vec<&str> = (0..hex.len()).step_by(2).filter_map(|i| hex.get(i..i + 2)).collect();
    *id = bytes.join(" ").into();
    let mut conv = Hv::new();
    let mut used = FxHashSet::default();
    for (_, lens) in lenses.iter().filter(|(k, _)| k.starts_with(id)) {
        // avoid duplicates
        if used.insert(lens.bytes()) {
            let key = if conv.is_empty() { id.clone() } else { format!("{id}.{}", conv.len()).into() };
            conv.insert(key, lens.to_sv());
        }
    }
    Sv::hash(conv)
}

/// `ConvertXMPDate($val, $unsure)`: XMP date/time in the format of EXIF, and true if this was a
/// complete date with a time. With `unsure`, a date without time isn't converted because it
/// might be something else.
///
/// @perl Image::ExifTool::XMP::ConvertXMPDate
pub fn convert_xmp_date(val: &PStr, unsure: bool) -> (PStr, bool) {
    if let Some(v) = convert_date_time(val) {
        return (v.into(), true);
    }
    if !unsure && val.len() >= 4 && val[..4].iter().all(u8::is_ascii_digit) {
        return (val.iter().map(|&b| if b == b'-' { b':' } else { b }).collect::<Vec<u8>>().into(), false);
    }
    (val.clone(), false)
}

/// `/^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}:\d{2})(:\d{2})?\s*(\S*)$/`
fn convert_date_time(val: &[u8]) -> Option<Vec<u8>> {
    let matches = |s: &[u8], pat: &[u8]| {
        s.len() == pat.len()
            && s.iter().zip(pat).all(|(b, p)| match p {
                b'0' => b.is_ascii_digit(),
                b'T' => matches!(b, b'T' | b' '),
                _ => b == p,
            })
    };
    if !matches(val.get(..16)?, b"0000-00-00T00:00") {
        return None;
    }
    let mut out = val[..16].to_vec();
    out[4] = b':';
    out[7] = b':';
    out[10] = b' ';
    // (seconds may be missing)
    let mut rest = &val[16..];
    if rest.get(..3).is_some_and(|s| matches(s, b":00")) {
        out.extend_from_slice(&rest[..3]);
        rest = &rest[3..];
    }
    let start = rest.iter().take_while(|b| is_space(b)).count();
    let zone = &rest[start..];
    let zone = zone.strip_suffix(b"\n").unwrap_or(zone);
    if zone.iter().any(is_space) {
        return None;
    }
    out.extend_from_slice(zone);
    Some(out)
}

/// `ConvertRational($val)`: number for a fraction ("1/2"), "inf" or "undef" if the denominator
/// is zero, or `None` if this isn't a fraction.
///
/// @perl Image::ExifTool::XMP::ConvertRational
pub fn convert_rational(val: &[u8]) -> Option<Sv> {
    let val = val.strip_suffix(b"\n").unwrap_or(val);
    let (n, d) = val.split_at(val.iter().position(|&b| b == b'/')?);
    let (n, d) = (n.strip_prefix(b"+").unwrap_or(n), &d[1..]);
    let is_int = |s: &[u8]| {
        let s = s.strip_prefix(b"-").unwrap_or(s);
        !s.is_empty() && s.iter().all(u8::is_ascii_digit)
    };
    if !is_int(n) || !is_int(d) {
        return None;
    }
    Some(match num::div(&n.into(), &d.into()) {
        Some(v) => v,
        None if n != b"0" => "inf".into(),
        None => "undef".into(),
    })
}

/// `ConvertRationalList($val)`: convert a list of 4 fractions to numbers. Anything else is
/// returned unchanged.
///
/// @perl Image::ExifTool::XMP::ConvertRationalList
pub fn convert_rational_list(val: &PStr) -> PStr {
    let vals = split_words(val);
    if vals.len() != 4 {
        return val.clone();
    }
    let nums: Option<Vec<PStr>> = vals.iter().map(|v| Some(convert_rational(v)?.to_pstr())).collect();
    nums.map_or_else(|| val.clone(), |n| n.iter().map(|v| &v[..]).collect::<Vec<_>>().join(&b' ').into())
}

#[cfg(test)]
mod tests;
