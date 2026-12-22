// SPDX-License-Identifier: GPL-3.0-or-later
//! XMP, and other formats based on XML.
//!
//! [`process_xmp`] identifies the kind of data and its encoding, [`parser`] walks through the
//! XML elements, and [`found_xmp`] stores each value. A value is identified by its property
//! path: the names of all elements that contain it, starting with `x:xmpmeta`, `rdf:RDF` and
//! `rdf:Description`. There is a tag table for each XMP namespace; definitions for tags which
//! aren't in these tables are added while a file is read.
//!
//! Fields of structures are stored as separate ("flattened") tags. If the Struct option is
//! set, [`super::xmp_struct`] puts the structures together again in the end.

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

pub use crate::write::xmp::format_xmp_date;

use super::exif::lens::{identify, LensNames};
use super::xmp_struct::restore_struct;
use crate::strcat;
use crate::engine::{ExifTool, FxIndexMap};
use crate::engine::binary::{byte_order, set_byte_order, set_order};
use crate::engine::dirinfo::{DirInfo, Parms};
use crate::engine::modules::require;
use crate::engine::raf::Raf;
use crate::engine::table::{self, add_tag_to_table, Table};
use crate::engine::tag::{Groups, TagId, TagInfo, TagRef};
use crate::regex::split_words;
use crate::tables::{canon, nikon, panasonic, pentax, samsung, sony, xmp as tables};
use crate::tables::def::{Conv, Namespace, SubDir, TextNames};
use crate::value::{num, LookUp, Str, Value, Values};
use crate::warnings::warn;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::rc::Rc;

// ---- interface to the parser -------------------------------------------------------------

/// Attributes of an XML element.
pub type Attrs = FxIndexMap<Str, Str>;

/// Called for each value with the names of the elements that contain it (the last one is the
/// property itself), its attributes if it is the text of an element, and the tag table.
/// Returns 1 if this was a valid tag.
pub type FoundProc = fn(&mut ExifTool, Table, &[Str], &Str, Option<&Attrs>) -> i64;

/// Called for each element before its attributes are used: may change the attributes (names
/// in their original order, and values by name), the name and the text of the element.
/// Returns true if the text was changed.
pub type AttrProc = fn(&mut Vec<Str>, &mut Attrs, &mut Str, &mut Str) -> bool;

/// Functions that replace parts of the XMP parser for other kinds of XML.
/// Set [`DirInfo::xmp_opts`] before calling [`process_xmp`].
#[derive(Clone, Copy, Default)]
pub struct ParseOpts {
    pub attr_proc: Option<AttrProc>,
    pub found_proc: Option<FoundProc>,
}

/// Namespace prefixes, or anything else that is looked up by name.
type NameMap = FxHashMap<Str, Str>;

/// URIs of the namespaces in a file by prefix.
pub type NsMap = FxIndexMap<Str, Str>;

/// What the functions in this module keep in the ExifTool object.
#[derive(Default)]
pub struct State {
    /// Namespace URI for each prefix used so far in this XMP.
    cur_uri: NameMap,
    /// Prefix for each of these URIs.
    cur_ns: NameMap,
    /// Translation of prefixes in the current element.
    xlat_ns: Rc<RefCell<NameMap>>,
    /// Prefixes that are defined (1), out of scope (0), or were reported as undefined (-1).
    defined_ns: FxHashMap<Str, i64>,
    opts: ParseOpts,
    /// The `rdf:about` attribute.
    pub about: Option<Str>,
    /// Property paths found so far, if XMP should be validated.
    validate: Option<FxHashSet<Str>>,
    /// Property paths of alternate languages with the language.
    validate_lang: FxHashSet<(Str, Str)>,
    /// Don't save information about structures.
    no_struct: bool,
    /// Found structures to be restored.
    is_struct: bool,
    pub is_xml: bool,
    pub is_svg: bool,
    /// 1 if there is no xpacket element, 2 if there is a byte order mark,
    /// or else 0.
    pub no_xpacket: i64,
    /// Properties found while XMP is read in order to write it.
    pub capture: Option<Capture>,
    /// Namespaces used in this XMP.
    pub used_ns: NsMap,
    pub error: Option<Str>,
    /// There was no `x:xmpmeta` element.
    pub no_xmpmeta: bool,
    /// Outermost properties that are removed from all property paths.
    pub ignore_props: Vec<Str>,
    /// Function to shorten names of tags that aren't known.
    pub shorten_tags: Option<fn(&Str) -> Str>,
}

/// Value and attributes of each property by its path.
pub type Capture = std::collections::BTreeMap<Str, (Str, Attrs)>;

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
    /// URI by prefix.
    uri: NameMap,
    /// Prefix by URI.
    prefix: FxIndexMap<Str, Str>,
    /// The name that ExifTool uses for some prefixes.
    std_xlat: NameMap,
    /// The reverse of this.
    xmp_ns: NameMap,
    /// Other properties that don't contribute to tag names, for the XML that is being read.
    ignore_prop: FxHashSet<Str>,
}

thread_local! {
    static NAMESPACES: RefCell<Namespaces> = RefCell::new(Namespaces::load());
}

impl Namespaces {
    fn load() -> Namespaces {
        let pairs = |list: TextNames| list.iter().map(|(k, v)| (Str::from(*k), Str::from(*v)));
        Namespaces {
            uri: pairs(tables::NS_URI).collect(),
            prefix: pairs(tables::URI_TO_NS).collect(),
            std_xlat: pairs(tables::STD_XLAT_NS).collect(),
            xmp_ns: pairs(tables::XMP_NS).collect(),
            ignore_prop: FxHashSet::default(),
        }
    }
}

/// The URI of a namespace.
pub fn ns_uri(ns: &[u8]) -> Option<Str> {
    NAMESPACES.with_borrow(|n| n.uri.get(ns).cloned())
}

/// The prefix for the URI of a namespace.
pub fn uri_ns(uri: &[u8]) -> Option<Str> {
    NAMESPACES.with_borrow(|n| n.prefix.get(uri).cloned())
}

/// Name of a namespace in the group names of ExifTool.
pub fn std_ns(ns: &Str) -> Str {
    NAMESPACES.with_borrow(|n| n.std_xlat.get(ns).unwrap_or(ns).clone())
}

/// Standard prefix for a namespace that ExifTool calls differently.
fn xmp_ns(ns: &Str) -> Option<Str> {
    NAMESPACES.with_borrow(|n| n.xmp_ns.get(ns).cloned())
}

/// White space in regular expressions
pub(crate) fn is_space(b: &u8) -> bool {
    matches!(b, b' ' | 9..=13)
}

/// Split a property name at its first colon.
fn split_prefix(prop: &Str) -> Option<(Str, Str)> {
    let i = prop.iter().position(|&b| b == b':')?;
    Some((prop.slice(..i), prop.slice(i + 1..)))
}

/// The rest of a string after a prefix in which '.' stands for any character.
pub(crate) fn strip_pattern<'a>(s: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let (start, rest) = s.split_at_checked(prefix.len())?;
    start.iter().zip(prefix).all(|(b, p)| b == p || (*p == b'.' && *b != b'\n')).then_some(rest)
}

/// Is this the element that contains the properties?
pub(crate) fn is_description(prop: &[u8]) -> bool {
    let name = b"rdf:Description";
    prop.windows(name.len()).enumerate().any(|(i, w)| w == name && matches!(prop.get(i + name.len()), None | Some(b' ')))
}

/// The number after a name: "10" for "rdf:li 10".
fn list_index<'a>(prop: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let n = prop.strip_prefix(name)?.strip_prefix(b" ")?;
    (!n.is_empty() && n.iter().all(u8::is_ascii_digit)).then_some(n)
}

/// Is this a property that doesn't contribute to the names of tags? For an attribute, `prop` is the property to which it
/// belongs, and `name` its own name.
fn is_ignored(ns: &[u8], prop: &[u8], name: &[u8]) -> bool {
    tables::IGNORE_NAMESPACE.has(ns)
        || NAMESPACES.with_borrow(|n| !n.ignore_prop.is_empty() && n.ignore_prop.contains(prop))
        || (ns == b"et" && tables::IGNORE_ET_PROP.has(name))
}

/// The table for a namespace, if ExifTool knows it.
fn ns_table(ns: &Str) -> Option<Table> {
    table::table("XMP::Main").info(ns)?.sub_dir()?.table()
}

/// Remember the namespace of a table or structure if it isn't one of the well-known ones. Returns its prefix.
pub fn register_namespace(table: Table) -> Str {
    if let Namespace::New(prefix, uri) = table.def().namespace {
        let (prefix, uri) = (Str::from(prefix), Str::from(uri));
        NAMESPACES.with_borrow_mut(|n| {
            n.uri.insert(prefix.clone(), uri.clone());
            n.prefix.insert(uri, prefix);
        });
    }
    table.namespace().unwrap_or_default()
}

// ---- tags ---------------------------------------------------------------------------------

/// Tag ID for a property path, and the namespace of the first property that contributes to it (empty if there is none).
///
/// `struct_props` receives a list for each property which contributes to the tag ID: its name,
/// followed by the list indices after it. `ns_list` receives the namespaces of these properties.
pub fn get_xmp_tag_id(
    props: &[Str],
    mut struct_props: Option<&mut Vec<Vec<Str>>>,
    mut ns_list: Option<&mut Vec<Str>>,
) -> (Option<Str>, Str) {
    let mut tag: Option<Vec<u8>> = None;
    let mut namespace = Str::EMPTY;
    for prop in props {
        // split name into namespace and property name
        // (Note: namespace can be '' for property qualifiers)
        let (ns, nm) = split_prefix(prop).unwrap_or_else(|| (Str::EMPTY, prop.clone()));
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
                        last.extend(list_index(prop, b"rdf:li").map(Str::from));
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
    (tag.map(Str::from), if namespace.truthy() { namespace } else { Str::EMPTY })
}

/// The part of a tag ID that comes from one property.
fn tag_name(ns: &Str, nm: Str) -> Str {
    // remove nodeID if it exists
    let nm = match nm.iter().position(|&b| b == b' ') {
        Some(i) => nm.slice(..i),
        None => nm,
    };
    if nm.iter().any(u8::is_ascii_lowercase) {
        return nm;
    }
    // all uppercase is ugly, so convert it (unless the tag exists)
    if ns_table(&std_ns(ns)).is_some_and(|t| t.contains(&nm) || t.has_attribute(&(&nm).into())) {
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

/// Add a tag for each field of the structures in a table, or of a single one. Returns the number of tags added.
pub fn add_flattened_tags(table: Table, id: Option<&TagId>, no_sub_struct: bool, hidden: bool) -> i64 {
    let ids = match id {
        Some(id) => vec![id.clone()],
        None => {
            let has_struct = |id: &TagId| table.info(id).is_some_and(|t| t.is_struct());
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
        let Some(fields) = info.struct_table() else { continue };
        for field in fields.keys() {
            let Some(def) = fields.info(&field) else { continue };
            // don't flatten lang-alt tags, or sub-structures if specified
            if def.lang_code().is_some_and(|l| l.truthy()) || (no_sub_struct && def.is_struct()) {
                continue;
            }
            let (flat, added) = match flattened_tag(table, id, &info, &field.to_str(), &def, hidden) {
                Some(f) => f,
                None => continue,
            };
            count += i64::from(added);
            set_flattened(table, &info, fields, &def, &flat);
            // recursively generate flattened tags for sub-structures
            if !flat.is_struct() {
                continue;
            }
            let flat_id = flat_id(id, &field.to_str());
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
fn flat_id(id: &TagId, field: &Str) -> Str {
    [&id.to_str()[..], &field.ucfirst()].concat().into()
}

/// The flattened tag for a field of a structure, which is added to the table if it doesn't
/// exist (then the second result is true). `None` if there is another tag with this ID.
fn flattened_tag(
    table: Table,
    id: &TagId,
    parent: &TagRef,
    field: &Str,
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
        flat.fill_from(def);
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
    let group2 = |g: Option<Str>| g.filter(|g| g.truthy());
    let name = group2(def.groups().and_then(|g| g.get(2)))
        .or_else(|| group2(fields.groups().get(2)))
        .or_else(|| group2(parent.groups().and_then(|g| g.get(2))))
        .unwrap_or_else(|| table.group(2));
    match flat.groups() {
        Some(g) => g.set(2, name),
        None => flat.set_groups(Rc::new(Groups::new(None, None, Some(name)))),
    }
    flat.set_parent(parent);
}

/// Definition of a tag for another language, or `None` if the tag doesn't support alternate languages.
pub fn get_lang_info(_: &mut ExifTool, tag: &TagRef, lang: &[u8]) -> Option<TagRef> {
    // only allow alternate language tags in lang-alt lists
    if tag.writable()? != "lang-alt" {
        return None;
    }
    // RFC 3066 specifies '-' as a separator
    let lang: Vec<u8> = lang.iter().map(|&b| if b == b'_' { b'-' } else { b }).collect();
    table::get_lang_info(tag, &lang)
}

/// Language code in standard case ("en-US").
pub fn standard_lang_case(lang: &[u8]) -> Str {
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

/// Look for XMP anywhere in a file. Returns true if there is any. (Currently only recognizes UTF8-encoded XMP.)
pub fn scan_for_xmp(et: &mut ExifTool, raf: &Raf) -> bool {
    const BEGIN: &[u8] = b"<?xpacket begin=";
    et.vprint(0, "Scanning for XMP\n");
    let mut last = Vec::new();
    let mut xmp: Option<Vec<u8>> = None;
    let mut buff: Option<Str> = None;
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

/// Position after the end of the packet: `<?xpacket end="w"?>`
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

/// The lens for the tag LensID of Adobe. The values are the ID, the make, the LensInfo, the focal length, the LensModel and
/// the MaxApertureValue. (Yes, this is ugly: blame Adobe.)
pub fn print_lens_id(et: &mut ExifTool, val: &Values) -> Value {
    let [id, make, info, focal, model, max_av] = val.array();
    let mut id = id.to_str();
    let make = make.to_str().to_ascii_lowercase();
    let contains = |s: &str| find(&make, 0, s.as_bytes()).is_some();
    // (missing: Olympus, no XMP:LensID written by Adobe)
    let makers = [
        ("Canon", "Canon", Conv::Lookup(&canon::CANON_LENS_TYPES)),
        ("Nikon", "Nikon", Conv::Lookup(&nikon::NIKON_LENS_IDS)),
        ("Pentax", "Pentax", Conv::Lookup(&pentax::PENTAX_LENS_TYPES)),
        ("Sony", "Sony", Conv::Lookup(&sony::SONY_LENS_TYPES)),
        // (ExifTool looks for the lenses of Sigma in a module that doesn't have them)
        ("Sigma", "SigmaRaw", Conv::None),
        ("Samsung", "Samsung", Conv::Map(samsung::SAMSUNG_LENS_TYPES)),
        ("Leica", "Panasonic", Conv::Lookup(&panasonic::LEICA_LENS_TYPES)),
    ];
    // (Pentax changed its name to Ricoh)
    let is_maker = |mk: &str| contains(&mk.to_ascii_lowercase()) || (mk == "Pentax" && contains("ricoh"));
    let Some((mk, module, lenses)) = makers.into_iter().find(|m| is_maker(m.0)) else {
        return strcat!["Unknown (", id, ")"].into();
    };
    require(module);
    if !lenses.is_lookup() {
        return strcat!["Unknown (", id, ")"].into();
    }
    // short and long focal length, max aperture at short focal length and at long focal length
    let mut lens = [Value::Undef, Value::Undef, Value::Undef, Value::Undef];
    if info.truthy() {
        for (l, v) in lens.iter_mut().zip(split_words(&info.to_str())) {
            if v != "undef" {
                *l = v.into();
            }
        }
        // for Sony and ambiguous LensID, $info data may be incorrect:
        // use only if it agrees with $focalLength and $maxAv (ref JR)
        // (the values may be text, which causes a warning)
        let is_less = |v: &Value, lo: &Value, d: f64| {
            let lo = num::use_as_number(lo, "", "subtraction (-)") - d;
            num::use_as_number(v, "", "numeric lt (<)") < lo
        };
        let is_greater = |v: &Value, hi: &Value, d: f64| {
            let hi = num::use_as_number(hi, "", "addition (+)") + d;
            num::use_as_number(v, "", "numeric gt (>)") > hi
        };
        let outside = |v: &Value, lo: &Value, hi: &Value, d: f64| {
            v.truthy() && ((lo.truthy() && is_less(v, lo, d)) || (hi.truthy() && is_greater(v, hi, d)))
        };
        let [sf, lf, sa, la] = &lens;
        if mk == "Sony" && (outside(&focal, sf, lf, 0.5) || outside(&max_av, sa, la, 0.15)) {
            lens = Default::default();
        } else if max_av.truthy() {
            // (using the short-focal-length max aperture in place of MaxAperture
            // is a bad approximation, so don't do this if MaxApertureValue exists)
            lens[2] = Value::Undef;
        }
    }
    if mk == "Pentax" && !id.is_empty() && id.iter().all(u8::is_ascii_digit) {
        // for Pentax, CS4 stores an int16u, but we use 2 x int8u
        let n = Value::Str(id.clone()).to_int();
        id = format!("{} {}", n >> 8 & 0xff, n & 0xff).into();
    }
    let names = if mk == "Nikon" { nikon_lenses(&mut id) } else { LensNames::Conv(lenses) };
    let text = names.get(&id).unwrap_or_else(|| strcat!["Unknown (", id, ")"]);
    let [sf, lf, sa, _] = lens;
    let val = Values::from(vec![id.into(), focal, sa, max_av, sf, lf, model]);
    identify(et, &text.into(), Some((names, false)), &Value::Undef, &val)
}

/// All lenses of Nikon whose ID begins with the given number. (Nikon is a special case because
/// Adobe doesn't store the full LensID. Apple Photos does, but we have to convert it back to hex.)
fn nikon_lenses(id: &mut Str) -> LensNames {
    let mut hex = crate::value::sprintf(b"%X", &[Value::Str(id.clone())]).to_string();
    if hex.len() & 1 != 0 {
        hex.insert(0, '0'); // pad with leading 0 if necessary
    }
    // put spaces between bytes
    let bytes: Vec<&str> = (0..hex.len()).step_by(2).filter_map(|i| hex.get(i..i + 2)).collect();
    let start = bytes.join(" ");
    *id = start.as_str().into();
    let mut names: Vec<&'static str> = Vec::new();
    for (_, lens) in nikon::NIKON_LENS_IDS.texts.iter().filter(|(k, _)| k.starts_with(&start)) {
        // avoid duplicates
        if !names.contains(lens) {
            names.push(lens);
        }
    }
    LensNames::numbered(&start, names.into_iter().map(Str::from))
}

/// XMP date/time in the format of EXIF, and true if this was a complete date with a time. With `unsure`, a date without time isn't converted because it
/// might be something else.
pub fn convert_xmp_date(val: &Str, unsure: bool) -> (Str, bool) {
    if let Some(v) = convert_date_time(val) {
        return (v.into(), true);
    }
    if !unsure && val.len() >= 4 && val[..4].iter().all(u8::is_ascii_digit) {
        return (val.iter().map(|&b| if b == b'-' { b':' } else { b }).collect::<Vec<u8>>().into(), false);
    }
    (val.clone(), false)
}

/// The same for a formula in any table.
pub fn xmp_date(val: &Value, unsure: bool) -> Value {
    require("XMP");
    convert_xmp_date(&val.to_str(), unsure).0.into()
}

/// The binary data of a text in base64.
pub fn base64_data(val: &Value) -> Value {
    require("XMP");
    Value::bin(decode_base64(&val.to_str()))
}

/// Data as a text in base64, in several lines if it is long.
pub fn base64_text(val: &Value) -> Value {
    encode_base64(&val.to_str(), false).into()
}

/// A date like "2024-12-31T23:59:59+01:00" in the format of EXIF.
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

/// Number for a fraction ("1/2"), "inf" or "undef" if the denominator
/// is zero, or `None` if this isn't a fraction.
pub fn convert_rational(val: &[u8]) -> Option<Value> {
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

/// Convert a list of 4 fractions to numbers. Anything else is
/// returned unchanged.
pub fn convert_rational_list(val: &Str) -> Str {
    let vals = split_words(val);
    if vals.len() != 4 {
        return val.clone();
    }
    let nums: Option<Vec<Str>> = vals.iter().map(|v| Some(convert_rational(v)?.to_str())).collect();
    nums.map_or_else(|| val.clone(), |n| n.iter().map(|v| &v[..]).collect::<Vec<_>>().join(&b' ').into())
}

#[cfg(test)]
mod tests;
