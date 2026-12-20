// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing structures: the functions of XMPStruct.pl that are used only for this.

use super::get_lang_code;
use crate::engine::lookup::find_tags;
use crate::engine::table::Table;
use crate::engine::tag::{TagInfo, TagRef};
use crate::engine::value::{ordered_keys, ValueType};
use crate::engine::ExifTool;
use crate::formats::xmp::{
    escape_xml, is_space, register_namespace, std_ns, struct_table, Attrs, Capture, NsMap,
};
use crate::pcat;
use crate::perl::regex::Variable;
use crate::perl::{self, warn, Hv, PStr, Sv};
use crate::write::new_value::NvRef;
use crate::write::xmp::{add_struct_type, check_xmp, conform_path, get_property_path, path};
use std::collections::{btree_map::Entry, BTreeMap, HashMap};
use std::thread::LocalKey;

/// Name of the field which stands for an empty structure in XMP. (It starts with '~' so it will
/// come after all valid structure fields, which is necessary when serializing the XMP later.)
pub const DUMMY_FIELD: &str = "~dummy~";

thread_local! {
    /// The expressions with the names of fields in `CheckStruct`.
    static FIELD: Variable = const { Variable::new() };
    static TRANSLATED_FIELD: Variable = const { Variable::new() };
}

fn text(parts: &[&[u8]]) -> PStr {
    parts.concat().into()
}

fn is_lang_alt(field: &TagRef) -> bool {
    field.writable().is_some_and(|w| w == "lang-alt")
}

// ---- checking new values ----------------------------------------------------------------------

/// `CheckStruct($et, $struct, $strTable)`: check a structure before it is written. The result is
/// a copy with the correct names of the fields. The inverse conversions are applied to the
/// values of the fields, except for the PrintConv if the name of a field ends with "#".
///
/// Fields that can't be written are left out with a warning (`CHECK_WARN`). It is an error if no
/// other fields are left.
///
/// @perl Image::ExifTool::XMP::CheckStruct
pub fn check_struct(et: &mut ExifTool, value: &Sv, fields: Table) -> Result<Sv, PStr> {
    let _call = perl::enter("Image::ExifTool::XMP::CheckStruct");
    let name = fields.get("STRUCT_NAME").to_pstr();
    let name = if name.truthy() { name } else { text(&[b"XMP ", &register_namespace(fields)]) };
    let Sv::Hash(value) = value else { return Err(text(&[b"Expecting ", &name, b" structure"])) };
    let value = value.borrow().clone();
    let is_ordered = value.get(&b"_ordered_keys_"[..]).is_some_and(Sv::truthy);
    let mut copy = Hv::new();
    let mut order = Vec::new();
    let mut warning = None;
    for key in ordered_keys(&value) {
        let val = value.get(&key).cloned().unwrap_or_default();
        match check_field(et, &key, val, fields, &name) {
            Ok(Some((field, val))) => {
                order.push(field.clone().into()); // save ordered keys
                copy.insert(field, val);
            }
            Ok(None) => {}
            Err(e) => warning = Some(e),
        }
    }
    if is_ordered {
        copy.insert("_ordered_keys_".into(), Sv::list(order));
    }
    match warning {
        Some(w) if copy.is_empty() => return Err(w),
        Some(w) => et.w.check_warn = Some(w),
        None => {}
    }
    Ok(Sv::hash(copy))
}

/// Check one field. Returns its correct name and the new value, or nothing if the field must be
/// ignored without a warning. `name` is the name of the structure.
fn check_field(
    et: &mut ExifTool,
    key: &PStr,
    val: Sv,
    fields: Table,
    name: &PStr,
) -> Result<Option<(PStr, Sv)>, PStr> {
    // allow trailing '#' to disable print conversion on a per-field basis
    let (id, ty) = match key.strip_suffix(b"#") {
        Some(id) => (PStr::from(id), Some(ValueType::ValueConv)),
        // (the end of the name may also be before a newline)
        None => match key.strip_suffix(b"#\n") {
            Some(id) => (pcat![id, "\n"], Some(ValueType::ValueConv)),
            None => (key.clone(), None),
        },
    };
    let (id, field) = match find_field(fields, &id, &FIELD) {
        Some(found) => found,
        None => add_field(et, fields, &id, name)?,
    };
    let no_structure = || text(&[&id, b" is not a structure in ", name]);
    let structure = struct_table(&field);
    let is_struct = structure.is_some() || field.flag("Struct"); // (its name may be unknown)
    let val = match &val {
        // recursively check this structure
        Sv::Hash(_) => check_struct(et, &val, structure.ok_or_else(no_structure)?)?,
        Sv::Array(items) => {
            if !field.is_list() {
                return Err(text(&[&id, b" is not a list in ", name]));
            }
            // check all items in the list
            let items = items.borrow().clone();
            let mut copy = Vec::with_capacity(items.len());
            for item in items {
                copy.push(match &item {
                    Sv::Hash(_) => check_struct(et, &item, structure.ok_or_else(no_structure)?)?,
                    v if v.is_ref() => return Err(text(&[b"Invalid value for ", &id, b" in ", name])),
                    v if is_struct => {
                        // (allow empty structures)
                        if !v.to_pstr().iter().all(is_space) {
                            return Err(text(&[&id, b" items are not valid structures"]));
                        }
                        Sv::hash(Hv::new())
                    }
                    v => check_value(et, v.clone(), &field, &id, name, ty, true)?.unwrap_or_default(),
                });
            }
            Sv::list(copy)
        }
        _ if is_struct => return Err(text(&[b"Improperly formed structure in ", name, b" ", &id])),
        _ => {
            let Some(val) = check_value(et, val, &field, &id, name, ty, false)? else { return Ok(None) };
            // turn this into a list if necessary
            if field.is_list() { Sv::list(vec![val]) } else { val }
        }
    };
    Ok(Some((id, val)))
}

/// Convert and check a simple value. The result is `None` if it must be ignored. Items of lists
/// aren't ignored: an empty string is used for missing ones.
fn check_value(
    et: &mut ExifTool,
    val: Sv,
    field: &TagRef,
    id: &PStr,
    name: &PStr,
    ty: Option<ValueType>,
    is_item: bool,
) -> Result<Option<Sv>, PStr> {
    let or_empty = |v: Sv| if is_item && v.is_undef() { Sv::from("") } else { v };
    let val = et.sanitize(&or_empty(val));
    let (val, error) = et.conv_inv(val, field, id, name, ty, Some(&PStr::EMPTY));
    if let Some(e) = error.filter(PStr::truthy) {
        return Err(e);
    }
    let mut val = or_empty(val);
    if val.is_undef() {
        return Ok(None);
    }
    match check_xmp(et, field, &mut val, None).filter(PStr::truthy) {
        Some(e) => Err(text(&[&e, b" in ", name, b" ", id])),
        None => Ok(Some(val)),
    }
}

/// Find a field by its name. The case of the name is corrected if necessary, with the given expression.
fn find_field(fields: Table, id: &PStr, pattern: &'static LocalKey<Variable>) -> Option<(PStr, TagRef)> {
    if let Some(field) = fields.info(id) {
        return Some((id.clone(), field));
    }
    // (ExifTool uses the name as a regular expression. Names in JSON format may have any characters.)
    let is_plain = id.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b' '));
    let expression = pcat!["^", id, "$"];
    let re = match is_plain {
        true => {
            pattern.with(|p| p.replace(&expression));
            None
        }
        false => Some(pattern.with(|p| p.compile(&expression, "i")).ok()?),
    };
    let is_same = |k: &PStr| match &re {
        Some(re) => re.is_match(k),
        None => k.eq_ignore_ascii_case(id),
    };
    // (sort in reverse to get lower case (not special) tags first)
    let keys = fields.keys().into_iter().map(|k| k.to_pstr()).chain(fields.attributes());
    let fixed = keys.filter(is_same).max()?;
    let field = fields.info(&fixed)?;
    Some((fixed, field))
}

/// Add a field to a structure if this is possible: any XMP tag to a structure without a
/// namespace, or another language of a field.
fn add_field(et: &mut ExifTool, fields: Table, id: &PStr, name: &PStr) -> Result<(PStr, TagRef), PStr> {
    // generate wildcard fields on the fly (eg. mwg-rs:Extensions)
    if !fields.namespace().is_some_and(|ns| ns.truthy()) {
        return add_wildcard_field(et, fields, id)
            .ok_or_else(|| text(&[b"'", id, b"' is not a writable XMP tag"]));
    }
    // generate lang-alt fields on the fly (eg. Iptc4xmpExt:AOTitle)
    let (base, lang) = get_lang_code(id);
    if let Some(lang) = lang {
        if let Some((base, src)) = find_field(fields, &base, &TRANSLATED_FIELD).filter(|(_, f)| is_lang_alt(f)) {
            let id = if lang.truthy() { text(&[&base, b"-", &lang]) } else { id.clone() };
            // create new structure field if necessary
            let field = fields.info(&id).unwrap_or_else(|| {
                let field = TagInfo::clone(&src);
                field.set_id(&base);
                field.set_lang_code(&lang);
                let field = field.into_ref();
                fields.insert(&id, field.clone());
                field
            });
            return Ok((id, field)); // write this lang-alt field
        }
    }
    Err(text(&[b"'", id, b"' is not a field of ", name]))
}

/// Add a field for an XMP tag to a structure that may have any fields.
fn add_wildcard_field(et: &mut ExifTool, fields: Table, id: &PStr) -> Option<(PStr, TagRef)> {
    // (there must be something before and after the colon)
    let colon = id.iter().enumerate().skip(1).rev().skip(1).find(|(_, b)| **b == b':').map(|(i, _)| i);
    let (group, mut name) = match colon {
        // (ExifTool intended to ignore a group of 'XMP', but this doesn't work)
        Some(i) => (PStr::from(id[..i].to_ascii_lowercase()), id.slice(i + 1..)),
        None => (PStr::EMPTY, id.clone()),
    };
    let mut lang = None;
    let mut matches = find_tags(&name);
    // also look for lang-alt tags
    if matches.is_empty() {
        (name, lang) = get_lang_code(&name);
        if lang.is_some() {
            matches = find_tags(&name);
        }
    }
    // find best matching tag
    let mut best: Option<(i64, TagRef, PStr)> = None;
    for tag in matches {
        let group1 = et.get_group(&tag, 1);
        if et.get_group(&tag, 0) != "XMP"
            || (group.truthy() && !group1.eq_ignore_ascii_case(&group))
            // must be lang-alt tag if we are writing an alternate language
            || (lang.is_some() && !is_lang_alt(&tag))
        {
            continue;
        }
        let priority = Some(tag.int("Priority")).filter(|p| *p != 0).unwrap_or(1) - if tag.avoid() { 10 } else { 0 };
        if best.as_ref().is_none_or(|(p, ..)| *p < priority) {
            best = Some((priority, tag, group1));
        }
    }
    let (_, tag, group1) = best?;
    get_property_path(&tag); // make sure property path is generated for this tag
    let mut id = tag.name();
    if group.truthy() {
        id = text(&[&group1, b":", &id]);
    }
    let lang_suffix = lang.as_ref().filter(|l| l.truthy());
    if let Some(lang) = lang_suffix {
        id = text(&[&id, b"-", lang]);
    }
    if let Some(field) = fields.info(&id) {
        return Some((id, field));
    }
    // create new structure field if necessary
    // (also copies the necessary TagID and PropertyPath)
    let field = TagInfo::clone(&tag);
    let ns = tag.str("Namespace").filter(PStr::truthy).or_else(|| tag.table()?.namespace());
    field.set("Namespace", ns);
    field.set("LangCode", lang);
    // delete stuff we don't need (shouldn't cause harm, but better safe than sorry)
    // - need to keep StructType and Table in case we need to call add_struct_type() later
    field.delete("Description");
    field.delete("Groups");
    let field = field.into_ref();
    fields.insert(&id, field.clone());
    Some((id, field))
}

// ---- deleting structures ------------------------------------------------------------------------

/// Result of [`delete_struct`].
#[derive(Clone, Copy, Default)]
pub struct Deleted {
    /// Existing structures were deleted.
    pub is_deleted: bool,
    /// The structure is added to an existing list, or it starts a new one.
    pub is_added: bool,
    /// There was at least one structure.
    pub has_existed: bool,
}

/// A property path with the group name in front of it, as it is printed.
fn printable_path(path: &PStr) -> Vec<u8> {
    let n = path.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
    [b"XMP-", &std_ns(&path.slice(..n))[..], &path[n..]].concat()
}

/// `DeleteStruct($et, $capture, \$path, $nvHash, \$changed)`: delete existing structures if they
/// must be overwritten. The path is changed to the path of the new structure.
///
/// @perl Image::ExifTool::XMP::DeleteStruct
pub fn delete_struct(
    et: &mut ExifTool,
    capture: &mut Capture,
    path: &mut PStr,
    nv: &NvRef,
    changed: &mut i64,
) -> Deleted {
    // find all existing elements belonging to this structure
    let root_len = |p: &PStr| path::match_structure(p, path);
    let paths: Vec<PStr> = capture.keys().filter(|p| root_len(p).is_some()).cloned().collect();
    let root = |p: Option<&PStr>| p.and_then(|p| Some(p.slice(..root_len(p)?)));
    let mut result = Deleted { has_existed: !paths.is_empty(), ..Deleted::default() };
    let del_value = nv.del_value.borrow().clone();
    let (mut deleted, new_path) = match del_value {
        // delete only structures with matching fields if necessary
        // (don't delete anything if there are no values)
        Some(values) => matching_structures(capture, path, &paths, nv, &values),
        None => (paths.clone(), root(paths.first())), // delete all
    };
    if !deleted.is_empty() {
        if et.verbose() > 1 {
            deleted.sort();
        }
        for p in &deleted {
            let old = capture.remove(p);
            if et.verbose() > 1 {
                let val = old.map(|(val, _)| val);
                et.verbose_value([b"- ", &printable_path(p)[..]].concat(), &val.into(), "");
            }
            result.is_deleted = true;
            *changed += 1;
        }
        match new_path {
            Some(p) => *path = p, // return path of first element deleted
            None => {
                warn("Internal error 1 in DeleteStruct\n");
                result.is_deleted = false;
            }
        }
    } else if nv.tag.is_list() {
        // NOTE: we don't yet properly handle lang-alt elements!!!!
        if let Some(last) = root(paths.last()) {
            // delete any improperly formatted xmp
            if let Some((val, _)) = capture.remove(&last) {
                // an error unless this was an empty structure
                if val.truthy() {
                    et.error_minor(text(&[b"Improperly structured XMP (", &last, b")"]), true);
                }
            }
            // (match last index to put in same lang-alt list for Bag of lang-alt items)
            let Some(at) = path::last_index(&last) else {
                warn("Internal error 3 in DeleteStruct\n");
                return result;
            };
            // add after last item in list
            let next = path::index_number(&last[at.clone()]) + 1;
            *path = path::set_index(&last, &at, &path::index(next));
        }
        result.is_added = true;
    }
    result
}

/// Find all structures whose fields have the given values. Returns the paths of all their
/// properties, and the path of the first structure.
fn matching_structures(
    capture: &Capture,
    path: &PStr,
    paths: &[PStr],
    nv: &NvRef,
    values: &[Sv],
) -> (Vec<PStr>, Option<PStr>) {
    let mut deleted = Vec::new();
    let mut first: Option<PStr> = None;
    let Some(fields) = struct_table(&nv.tag) else { return (deleted, first) };
    // (the paths of all previous fields are compared again if the structure isn't in a list,
    // those of previous values too, as in ExifTool)
    let mut candidates: Vec<PStr> = Vec::new();
    // all fields must match corresponding elements in the same
    // root structure for it to be deleted
    for val in values.iter().filter(|v| v.is_hash()) {
        // (the namespace prefixes of the file aren't used here)
        let mut wanted = Capture::new();
        if add_new_struct(None, &NsMap::default(), &mut wanted, path, val, fields) == 0 {
            continue;
        }
        let mut num_matches: BTreeMap<PStr, usize> = BTreeMap::new();
        for (p, (val, attrs)) in &wanted {
            if p.contains(&b' ') {
                candidates = paths.iter().filter(|q| path::matches(q, p)).cloned().collect();
            } else {
                candidates.push(p.clone());
            }
            for q in &candidates {
                let Some(n) = path::match_start(q, path, path::Names::Same) else { continue };
                let Some((old, old_attrs)) = capture.get(q) else { continue };
                // language attribute must also match if it exists
                let lang = |a: &Attrs| a.get(&b"xml:lang"[..]).filter(|l| l.truthy()).cloned();
                if old == val && lang(attrs).is_none_or(|l| lang(old_attrs) == Some(l)) {
                    // (the start is the root path for this structure)
                    *num_matches.entry(q.slice(..n)).or_default() += 1;
                }
            }
        }
        // do nothing unless all fields matched the same structure
        for (root, _) in num_matches.into_iter().filter(|(_, n)| *n == wanted.len()) {
            // delete all elements of this structure
            deleted.extend(paths.iter().filter(|p| p.starts_with(&root)).cloned());
            // remember path of first deleted structure
            if first.as_ref().is_none_or(|p| *p > root) {
                first = Some(root);
            }
        }
    }
    (deleted, first)
}

// ---- adding structures ----------------------------------------------------------------------------

/// `AddNewTag($et, $tagInfo, $capture, $path, \$val, \%langIdx)`: add a field of a structure.
/// `lang_index` counts the languages for each property path.
///
/// @perl Image::ExifTool::XMP::AddNewTag
fn add_new_tag(
    et: Option<&mut ExifTool>,
    field: &TagRef,
    capture: &mut Capture,
    path: &PStr,
    val: &Sv,
    lang_index: &mut HashMap<PStr, u64>,
) {
    let mut path = path.clone();
    let mut val = escape_xml(&val.to_pstr());
    let mut attrs = Attrs::default();
    // support writing RDF "resource" values
    if field.flag("Resource") {
        attrs.insert("rdf:resource".into(), std::mem::take(&mut val));
    }
    if is_lang_alt(field) {
        // write the lang-alt tag: add indexed lang-alt list properties
        let count = lang_index.entry(path.clone()).or_default();
        if let Some(at) = path::last_index(&path).filter(|_| *count != 0) {
            path = path::set_index(&path, &at, &path::index(*count)); // set list index
        }
        *count += 1; // save next list index
        let lang = field.lang_code().filter(PStr::truthy);
        attrs.insert("xml:lang".into(), lang.unwrap_or_else(|| "x-default".into()));
    }
    // print verbose message
    if let Some(et) = et.filter(|et| et.verbose() > 1) {
        et.verbose_value([b"+ ", &printable_path(&path)[..]].concat(), &(&val).into(), "");
    }
    capture.insert(path, (val, attrs));
}

/// `AddNewStruct($et, $tagInfo, $capture, $basePath, $struct, $strTable)`: add all fields of a
/// structure to the properties of XMP. `used` are the namespaces of the file. There are no
/// messages without an ExifTool object. Returns the number of tags changed.
///
/// @perl Image::ExifTool::XMP::AddNewStruct
pub fn add_new_struct(
    mut et: Option<&mut ExifTool>,
    used: &NsMap,
    capture: &mut Capture,
    base: &PStr,
    value: &Sv,
    fields: Table,
) -> i64 {
    let _call = perl::enter("Image::ExifTool::XMP::AddNewStruct");
    let Sv::Hash(value) = value else { return 0 };
    // add dummy field to allow empty structures
    if value.borrow().is_empty() {
        value.borrow_mut().insert(DUMMY_FIELD.into(), "".into());
    }
    let value = value.borrow().clone();
    let ns = fields.namespace().filter(PStr::truthy).unwrap_or_default();
    let mut lang_index = HashMap::new();
    let mut changed = 0;
    for id in ordered_keys(&value) {
        let field = match fields.info(&id) {
            Some(f) => f,
            // create dummy field info for dummy structure
            None if id == DUMMY_FIELD => TagInfo::default().into_ref(),
            None => continue,
        };
        let val = value.get(&id).cloned().unwrap_or_default();
        let prop_path = field_path(&field, &ns, &id);
        let path = text(&[base, b"/", &conform_path(used, &prop_path)]);
        let mut added_tag = false;
        match &val {
            Sv::Hash(_) => {
                let Some(fields) = struct_table(&field) else { continue };
                changed += add_new_struct(et.as_deref_mut(), used, capture, &path, &val, fields);
            }
            Sv::Array(items) => {
                if !field.is_list() {
                    continue;
                }
                let mut i = 0;
                let is_simple_list = path::last_index(&prop_path).is_some() && path::outer_index(&prop_path).is_none();
                // loop through all list items (note: can't yet write multi-dimensional lists)
                for item in items.borrow().iter() {
                    let path = if i == 0 { path.clone() } else { list_item_path(used, base, &prop_path, i) };
                    if item.is_hash() {
                        let Some(fields) = struct_table(&field) else { continue };
                        if add_new_struct(et.as_deref_mut(), used, capture, &path, item, fields) == 0 {
                            continue;
                        }
                    // don't write empty items in upper-level list
                    } else if !item.to_pstr().is_empty() || (item.is_defined() && is_simple_list) {
                        add_new_tag(et.as_deref_mut(), &field, capture, &path, item, &mut lang_index);
                        added_tag = true;
                    }
                    changed += 1;
                    i += 1;
                }
            }
            _ => {
                add_new_tag(et.as_deref_mut(), &field, capture, &path, &val, &mut lang_index);
                added_tag = true;
                changed += 1;
            }
        }
        // this is tricky, but we must add the rdf:type for contained structures
        // in the case that a whole hierarchy was added at once by writing a
        // flattened tag inside a variable-namespace structure
        if let Some(table) = field.table().filter(|_| added_tag && field.flag("StructType")) {
            add_struct_type(used, table, capture, &prop_path, Some(base));
        }
    }
    // add 'rdf:type' property if necessary
    let kind = fields.get("TYPE").to_pstr();
    if kind.truthy() && changed != 0 {
        let path = text(&[base, b"/", &conform_path(used, &"rdf:type".into())]);
        if let Entry::Vacant(entry) = capture.entry(path) {
            if let Some(et) = et.filter(|et| et.verbose() > 1) {
                et.verbose_value([b"+ ", &printable_path(entry.key())[..]].concat(), &(&kind).into(), "");
            }
            let attrs = Attrs::from_iter([("rdf:resource".into(), kind)]);
            entry.insert((PStr::EMPTY, attrs));
        }
    }
    changed
}

/// Property path of a field below its structure, which is saved for the next time.
fn field_path(field: &TagRef, ns: &PStr, id: &PStr) -> PStr {
    if let Some(path) = field.str("PropertyPath").filter(PStr::truthy) {
        return path;
    }
    let ns = field.str("Namespace").filter(PStr::truthy).unwrap_or_else(|| ns.clone());
    let id = field.id_opt().map(|i| i.to_pstr()).filter(PStr::truthy).unwrap_or_else(|| id.clone());
    let mut path = [&ns[..], b":", &id].concat();
    if let Some(list) = field.list().filter(PStr::truthy) {
        path.extend_from_slice(&[b"/rdf:", &list[..], b"/rdf:li 10"].concat());
    }
    if is_lang_alt(field) {
        path.extend_from_slice(b"/rdf:Alt/rdf:li 10");
    }
    let path = PStr::from(path);
    field.set("PropertyPath", &path);
    path
}

/// Path of another item of a list: with another first index in the path of the field, because
/// this may be a list of lang-alt lists.
fn list_item_path(used: &NsMap, base: &PStr, prop_path: &PStr, i: u64) -> PStr {
    let path = conform_path(used, prop_path);
    let path = match path::first_index(&path) {
        Some(at) => path::set_index(&path, &at, &path::index(i)),
        None => path,
    };
    text(&[base, b"/", &path])
}

#[cfg(test)]
mod tests {
    //! The expected values are results of ExifTool.

    use super::*;
    use crate::engine::table::table;
    use crate::formats::xmp_struct::{inflate_struct, serialize_struct};
    use crate::write::new_value::NewValue;
    use std::rc::Rc;

    const CONTACT: (&str, &str) = ("XMP::iptcCore", "CreatorContactInfo");
    const HISTORY: (&str, &str) = ("XMP::xmpMM", "History");
    const ARTWORK: (&str, &str) = ("XMP::iptcExt", "ArtworkOrObject");
    const REGIONS: (&str, &str) = ("MWG::Regions", "Regions");

    fn tag((name, id): (&str, &str)) -> (TagRef, Table) {
        let tag = table(name).info(id).unwrap();
        let fields = struct_table(&tag).unwrap();
        (tag, fields)
    }

    /// Check a structure given as text. The result is text too, with the warning after it.
    fn check(et: &mut ExifTool, fields: Table, s: &str) -> Result<(Sv, String), String> {
        let (value, _) = inflate_struct(et, &mut s.into());
        et.w.check_warn = None;
        let checked = check_struct(et, &value, fields).map_err(|e| e.to_text().into_owned())?;
        let mut shown = serialize_struct(et, &checked).to_text().into_owned();
        if let Some(w) = &et.w.check_warn {
            shown += &format!(" ({})", w.to_text());
        }
        Ok((checked, shown))
    }

    fn list(capture: &Capture) -> Vec<String> {
        let attrs = |a: &Attrs| a.iter().map(|(k, v)| format!(" {}={}", k.to_text(), v.to_text())).collect::<String>();
        capture.iter().map(|(p, (v, a))| format!("{} = {}{}", p.to_text(), v.to_text(), attrs(a))).collect()
    }

    #[test]
    fn checked_structures() {
        let mut et = ExifTool::new();
        for (name, value, want) in [
            (
                CONTACT,
                "{CiAdrCity=x,ciadrctry=y,NoSuch=z}",
                Ok("{CiAdrCity=x,CiAdrCtry=y} ('NoSuch' is not a field of ContactInfo)"),
            ),
            (CONTACT, "{NoSuch=z}", Err("'NoSuch' is not a field of ContactInfo")),
            (CONTACT, "{CiAdrCity=[a,b]}", Err("CiAdrCity is not a list in ContactInfo")),
            (CONTACT, "{CiAdrCity={a=b}}", Err("CiAdrCity is not a structure in ContactInfo")),
            (CONTACT, "{}", Ok("{}")),
            (
                HISTORY,
                "{When=2020:01:02 03:04:05,Action=saved,Parameters=a|&b}",
                Ok("{action=saved,parameters=a&b,when=2020-01-02T03:04:05}"),
            ),
            (
                HISTORY,
                "{When=nonsense}",
                Err("Invalid date/time (use YYYY:mm:dd HH:MM:SS[.ss][+/-HH:MM|Z]) in ResourceEvent:when (PrintConvInv)"),
            ),
            (
                ARTWORK,
                "{AOTitle=t,AOTitle-de=d,AOTitle-x-default=e,aocreator=[a,b]}",
                Ok("{AOCreator=[a,b],AOTitle=t,AOTitle-de=d,AOTitle-x-default=e}"),
            ),
            (
                ARTWORK,
                "{AOCreator=one,AOCopyrightNotice-de=x}",
                Ok("{AOCreator=[one]} ('AOCopyrightNotice-de' is not a field of ArtworkOrObjectDetails)"),
            ),
            (REGIONS, "{RegionList=[x]}", Err("RegionList items are not valid structures")),
            (REGIONS, "{RegionList=x}", Err("Improperly formed structure in MWG RegionInfo RegionList")),
            (REGIONS, "{AppliedToDimensions={W=a}}", Err("Not a floating point number in Dimensions w")),
        ] {
            let result = check(&mut et, tag(name).1, value).map(|(_, shown)| shown);
            assert_eq!(result.as_ref().map(String::as_str).map_err(String::as_str), want, "{value}");
        }
        assert_eq!(check_struct(&mut et, &"x".into(), tag(CONTACT).1).unwrap_err(), "Expecting ContactInfo structure");
    }

    #[test]
    fn added_structures() {
        let mut et = ExifTool::new();
        let mut add = |name, s: &str| {
            let (tag, fields) = tag(name);
            let (value, _) = check(&mut et, fields, s).unwrap();
            let mut capture = Capture::new();
            let path = get_property_path(&tag).unwrap();
            let n = add_new_struct(Some(&mut et), &NsMap::default(), &mut capture, &path, &value, fields);
            (n, list(&capture))
        };
        let (n, properties) = add(ARTWORK, "{AOTitle=t,AOTitle-de=d,AOTitle-x-default=e,aocreator=[a,b&c]}");
        assert_eq!(n, 5);
        let base = "Iptc4xmpExt:ArtworkOrObject/rdf:Bag/rdf:li 10/Iptc4xmpExt:";
        let want = [
            "AOCreator/rdf:Seq/rdf:li 10 = a",
            "AOCreator/rdf:Seq/rdf:li 11 = b&amp;c",
            "AOTitle/rdf:Alt/rdf:li 10 = t xml:lang=x-default",
            "AOTitle/rdf:Alt/rdf:li 11 = d xml:lang=de",
            "AOTitle/rdf:Alt/rdf:li 12 = e xml:lang=x-default",
        ];
        assert_eq!(properties, want.map(|s| format!("{base}{s}")));

        // any XMP tag may be written in "Extensions"
        let value = "{RegionList=[{Name=n,Area={X=0.5,Unit=normalized},\
                      Extensions={XMP-dc:Title-de=q,Creator=me}},{}]}";
        let (n, properties) = add(REGIONS, value);
        assert_eq!(n, 2);
        let want = [
            "10/mwg-rs:Area/stArea:unit = normalized",
            "10/mwg-rs:Area/stArea:x = 0.5",
            "10/mwg-rs:Extensions/dc:creator/rdf:Seq/rdf:li 10 = me",
            "10/mwg-rs:Extensions/dc:title/rdf:Alt/rdf:li 10 = q xml:lang=de",
            "10/mwg-rs:Name = n",
            "11/mwg-rs:~dummy~ = ",
        ];
        assert_eq!(properties, want.map(|s| format!("mwg-rs:Regions/mwg-rs:RegionList/rdf:Bag/rdf:li {s}")));
        let dummy = "Iptc4xmpCore:CreatorContactInfo/Iptc4xmpCore:~dummy~ = ";
        assert_eq!(add(CONTACT, "{}"), (1, vec![dummy.to_string()]));
    }

    #[test]
    fn deleted_structures() {
        let mut et = ExifTool::new();
        let (tag, fields) = tag(HISTORY);
        let base = get_property_path(&tag).unwrap();
        let mut value = |s: &str| check(&mut et, fields, s).unwrap().0;
        let mut history = Capture::new();
        for (i, s) in ["{Action=a,When=2020}", "{Action=b,When=2021}", "{Action=a,When=2022}", "{Action=c}"]
            .iter()
            .enumerate()
        {
            let path = path::set_index(&base, &path::last_index(&base).unwrap(), &path::index(i as u64));
            add_new_struct(None, &NsMap::default(), &mut history, &path, &value(s), fields);
        }
        assert_eq!(history.len(), 7);
        let some = |values: &[&'static str]| Some(values.to_vec());
        // (values to delete; indexes of what is left; deleted, added; number; index for the new structure)
        for (values, left, flags, num, index) in [
            (None, vec![], (true, false), 7, "10"),
            (some(&[]), vec!["10", "11", "12", "13"], (false, true), 0, "14"),
            (some(&["{Action=a}"]), vec!["11", "13"], (true, false), 4, "10"),
            (some(&["{Action=b,When=2021}", "{Action=c}"]), vec!["10", "12"], (true, false), 3, "11"),
            (some(&["{Action=a,When=2021}"]), vec!["10", "11", "12", "13"], (false, true), 0, "14"),
        ] {
            let nv = Rc::new(NewValue::new(&tag, "XMP".into(), 0));
            nv.del_value.replace(values.clone().map(|v| v.into_iter().map(&mut value).collect()));
            let (mut capture, mut path, mut changed) = (history.clone(), base.clone(), 0);
            let r = delete_struct(&mut ExifTool::new(), &mut capture, &mut path, &nv, &mut changed);
            assert_eq!((r.is_deleted, r.is_added, r.has_existed), (flags.0, flags.1, true), "{values:?}");
            assert_eq!((changed, path), (num, text(&[b"xmpMM:History/rdf:Seq/rdf:li ", index.as_bytes()])));
            let mut indexes: Vec<String> =
                capture.keys().map(|p| p.slice(path::last_index(p).unwrap()).to_text().into_owned()).collect();
            indexes.dedup();
            assert_eq!(indexes, left, "{values:?}");
        }
    }
}
