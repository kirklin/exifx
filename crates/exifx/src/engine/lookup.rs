// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding writable tags by their name.
//!
//! The names of all writable tags are collected from the constant tables when the first one is needed. So only the tables
//! with a matching tag must be set up.

use super::info::{glob_match, is_glob, wildcard_expression};
use super::modules::{load_writer, require};
use super::table::{composite_id, make_tag_name, table, table_of};
use super::tag::{TagId, TagRef};
use crate::formats::xmp::add_flattened_tags;
use crate::regex::Variable;
use crate::sys::system::is_like_exiftool;
use crate::tables::{index, mwg};
use crate::tables::def::{Def, Info, TableDef};
use crate::value::Str;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::ops::ControlFlow;
use std::rc::Rc;

/// The table of all composite tags. Each module has one of its own with the tags that it adds.
const COMPOSITE: &str = "Composite";

/// The tags with some name in one table.
#[derive(Clone)]
struct Place {
    table: &'static TableDef,
    /// The tags are fields of this structure. They are added to the table with [`add_flattened_tags`] when they are used.
    root: Option<TagId>,
    ids: Vec<TagId>,
}

/// Where the writable tags are, by their name in lower case. The places are in the order of the names of the tables.
type Places = FxHashMap<Box<str>, Vec<Place>>;

/// A tag in the constant tables, or a field of a structure in them.
struct Found {
    name: Str,
    id: TagId,
    root: Option<TagId>,
    is_writable: bool,
}

/// A field of a structure for which the table has a definition of its own.
struct Field {
    root: TagId,
    info: &'static Info,
}

/// Goes through the tags of a table, including the fields of structures.
struct Visitor<'a> {
    table: &'static TableDef,
    found: &'a mut dyn FnMut(Found) -> ControlFlow<()>,
    fields: FxHashMap<TagId, Field>,
}

/// Call a function for all tags of a table that aren't hidden, until it returns `Break`.
fn visit(table: &'static TableDef, found: &mut dyn FnMut(Found) -> ControlFlow<()>) -> ControlFlow<()> {
    if table.var("NO_LOOKUP").is_some() {
        return ControlFlow::Continue(());
    }
    let mut visitor = Visitor { table, found, fields: FxHashMap::default() };
    if table.has_fields() {
        for tag in table.tags {
            if let (Def::One(info), root) = (&tag.def, TagId::from(tag.id)) {
                let name = info.text("FlatName").map_or_else(|| full_name(info, &root), Str::from);
                visitor.fields_of(info.structure(), false, &root, &root.to_str(), &name)?;
            }
        }
    }
    for tag in table.tags {
        let id = TagId::from(tag.id);
        for (i, info) in tag.def.infos().iter().enumerate() {
            if info.flag("Hidden") {
                // (all of them are hidden if this is the first one)
                if i == 0 {
                    break;
                }
                continue;
            }
            let field = visitor.fields.get(&id);
            let is_writable = table.can_write(info, field.map(|f| f.info));
            let root = field.map(|f| f.root.clone());
            (visitor.found)(Found { name: full_name(info, &id), id: id.clone(), root, is_writable })?;
        }
    }
    ControlFlow::Continue(())
}

/// The name of a tag, which may be made from its ID.
fn full_name(info: &Info, id: &TagId) -> Str {
    if info.name.is_empty() { make_tag_name(&id.to_str()) } else { Str::from_static(info.name.as_bytes()) }
}

impl Visitor<'_> {
    /// The tags for the fields of a structure. `id` and `name` are the start of their IDs and names. Fields that are
    /// structures themselves are left out if `no_structs` is set.
    fn fields_of(
        &mut self,
        fields: Option<&'static TableDef>,
        no_structs: bool,
        root: &TagId,
        id: &Str,
        name: &Str,
    ) -> ControlFlow<()> {
        let Some(fields) = fields else { return ControlFlow::Continue(()) };
        for field in fields.tags {
            let Def::One(info) = &field.def else { continue };
            if info.flag("LangCode") || (no_structs && info.structure().is_some()) {
                continue;
            }
            let field_name = TagId::from(field.id).to_str().ucfirst();
            let id: Str = [&id[..], &field_name].concat().into();
            let flat_name = info.text("FlatName");
            let own = self.table.infos(&TagId::from(&id)).first();
            let name = match own {
                // the table has its own definition of this field
                Some(own) => {
                    if own.flag("NotFlat") {
                        continue;
                    }
                    self.fields.insert(TagId::from(&id), Field { root: root.clone(), info });
                    own.text("FlatName").or(flat_name).map_or_else(|| full_name(own, &TagId::from(&id)), Str::from)
                }
                None => {
                    let name: Str = [&name[..], flat_name.filter(|n| !n.is_empty()).map_or(&field_name[..], str::as_bytes)].concat().into();
                    let is_writable = self.table.can_write(info, None);
                    let (id, root) = (TagId::from(&id), Some(root.clone()));
                    (self.found)(Found { name: name.clone(), id, root, is_writable })?;
                    name
                }
            };
            let fields = own.and_then(|own| own.structure()).or_else(|| info.structure());
            let no_structs = own.is_some_and(|own| own.flag("NoSubStruct")) || info.flag("NoSubStruct");
            self.fields_of(fields, no_structs, root, &id, &name)?;
        }
        ControlFlow::Continue(())
    }
}

impl TableDef {
    /// Are there tags for the fields of structures?
    fn has_fields(&self) -> bool {
        self.is_xmp() || self.var("ADD_FLATTENED").is_some()
    }

    fn is_xmp(&self) -> bool {
        self.groups[0] == "XMP" || self.groups[0].is_empty() && self.name.starts_with("XMP::")
    }

    /// Can this tag be written? `field` is the field of a structure from which the tag inherits.
    fn can_write(&self, info: &Info, field: Option<&Info>) -> bool {
        let is_writable = match info.writable().or_else(|| field?.writable()) {
            Some(writable) => writable,
            None => !matches!(self.writable, "" | "0") && !info.is_sub_dir(),
        };
        is_writable && self.has_writer()
    }

    /// Is there a function that writes this table? Its tags can't be written otherwise.
    fn has_writer(&self) -> bool {
        self.write.is_some() || self.is_xmp() || self.is_composite()
    }

    /// Are these the composite tags of a module?
    fn is_composite(&self) -> bool {
        self.name.ends_with(COMPOSITE)
    }
}

/// Collect the names of all writable tags.
fn collect(with_mwg: bool) -> Places {
    let mut places = Places::default();
    let mut lower_case = String::new();
    let mut add = |table: &'static TableDef, found: Found| {
        if !found.is_writable {
            return;
        }
        let id = match table.name.split_once("::") {
            Some((module, COMPOSITE)) => composite_id(module, &found.id),
            _ => found.id,
        };
        lower_case.clear();
        lower_case.push_str(&found.name.to_text());
        lower_case.make_ascii_lowercase();
        let Some(list) = places.get_mut(&*lower_case) else {
            places.insert((&*lower_case).into(), vec![Place { table, root: found.root, ids: vec![id] }]);
            return;
        };
        // (the composite tags of all modules are in the same table)
        let is_same = |t: &'static TableDef| std::ptr::eq(t, table) || t.is_composite() && table.is_composite();
        match list.iter_mut().find(|p| is_same(p.table)) {
            Some(place) => {
                place.root = place.root.take().or(found.root);
                if !place.ids.contains(&id) {
                    place.ids.push(id);
                }
            }
            None => list.push(Place { table, root: found.root, ids: vec![id] }),
        }
    };
    for table in index::ALL.iter().filter(|t| t.has_writer() && !std::ptr::eq(**t, &mwg::COMPOSITE)) {
        let _ = visit(table, &mut |found| {
            add(table, found);
            ControlFlow::Continue(())
        });
    }
    for list in places.values_mut() {
        // (the table with all composite tags has a different position than those of the modules)
        let name = |t: &TableDef| if t.is_composite() { COMPOSITE } else { t.name };
        list.sort_by_key(|p| name(p.table));
        list.iter_mut().for_each(|p| p.ids.sort_by_key(TagId::to_str));
    }
    // the tags of MWG are only used if this module was loaded with the option -use
    if with_mwg {
        let mut add = |found: Found| {
            let list = places.entry(found.name.to_text().to_ascii_lowercase().into()).or_default();
            let id = composite_id("MWG", &found.id);
            match list.iter_mut().find(|p| p.table.is_composite()) {
                Some(place) => place.ids.push(id),
                None => {
                    let i = list.partition_point(|p| p.table.name < COMPOSITE);
                    list.insert(i, Place { table: &mwg::COMPOSITE, root: None, ids: vec![id] });
                }
            }
        };
        let _ = visit(&mwg::COMPOSITE, &mut |found| {
            add(found);
            ControlFlow::Continue(())
        });
    }
    places
}

/// All names of writable tags.
fn places() -> Rc<Places> {
    thread_local!(static PLACES: RefCell<Option<(bool, Rc<Places>)>> = const { RefCell::new(None) });
    let with_mwg = crate::formats::mwg::is_strict();
    PLACES.with_borrow_mut(|p| match p {
        Some((mwg, places)) if *mwg == with_mwg => places.clone(),
        _ => p.insert((with_mwg, Rc::new(collect(with_mwg)))).1.clone(),
    })
}

/// Is there a tag with this name, writable or not?
pub fn tag_exists(tag: impl AsRef<[u8]>) -> bool {
    let tag = tag.as_ref();
    // (this one is only added when it is requested)
    if tag.eq_ignore_ascii_case(b"Validate") {
        return true;
    }
    if tag.eq_ignore_ascii_case(b"ExifxVersion") {
        return !is_like_exiftool();
    }
    let has_tag = |table: &'static TableDef| {
        let is_same = |found: Found| match found.name.eq_ignore_ascii_case(tag) {
            true => ControlFlow::Break(()),
            false => ControlFlow::Continue(()),
        };
        visit(table, &mut { is_same }).is_break()
    };
    index::ALL.iter().any(|t| (!std::ptr::eq(*t, &mwg::COMPOSITE) || crate::formats::mwg::is_strict()) && has_tag(t))
}

/// The places of all names that match a pattern, in the order of the names.
fn matching_places(places: &Places, pattern: &[u8]) -> Vec<Place> {
    thread_local!(static PATTERN: Variable = const { Variable::new() });
    let re = if is_glob(pattern) {
        None
    } else {
        let re = [b"^", &wildcard_expression(pattern)[..], b"$"].concat();
        match PATTERN.with(|p| p.compile(&re, "")) {
            Ok(re) => Some(re),
            Err(_) => return Vec::new(),
        }
    };
    let matches = |name: &str| match &re {
        Some(re) => re.is_match(name.as_bytes()),
        None => glob_match(pattern, name.as_bytes()),
    };
    let mut found: Vec<_> = places.iter().filter(|(name, _)| matches(name)).collect();
    found.sort_by_key(|(name, _)| *name);
    found.into_iter().flat_map(|(_, list)| list.iter().cloned()).collect()
}

/// The definitions of all writable tags with a name. The case isn't significant. The name may contain the wildcards `*`
/// and `?`.
pub fn find_tags(tag: impl AsRef<[u8]>) -> Vec<TagRef> {
    let name = tag.as_ref().to_ascii_lowercase();
    let places = places();
    let found = match std::str::from_utf8(&name).ok().and_then(|name| places.get(name)) {
        Some(list) => list.clone(),
        // allow wildcards in tag name
        None if name.iter().any(|b| matches!(b, b'*' | b'?')) => matching_places(&places, &name),
        None => Vec::new(),
    };
    let mut tags = Vec::new();
    for place in found {
        let module = place.table.name.strip_suffix("::Composite");
        let table = if module.is_some() { Some(table(COMPOSITE)) } else { table_of(place.table) };
        let Some(table) = table else { continue };
        if let Some(root) = &place.root {
            // this is a flattened tag, so now is the time to generate the flattened tags of the
            // top-level structure that contains it
            require("XMP");
            add_flattened_tags(table, Some(root), false, false);
        }
        for id in &place.ids {
            let mut list = table.info_list(id);
            if let (Some(_), true) = (module, list.is_empty()) {
                // load the module with the composite tag
                if let Some(module) = id.to_str().to_text().split('-').next() {
                    require(module);
                }
                list = table.info_list(id);
            }
            if list.len() > 1 {
                // must check tag list in case tags have different names
                list.retain(|t| t.name().eq_ignore_ascii_case(&name));
            }
            tags.append(&mut list);
        }
    }
    tags
}

/// Can this tag be written? The group name is ignored. `None` if there is no tag with this name.
pub fn is_writable(tag: &Str) -> Option<bool> {
    // (the pattern is greedy, but doesn't match a newline)
    let name = match tag.split(|&b| b == b'\n').next().unwrap_or_default().iter().rposition(|&b| b == b':') {
        Some(i) => tag.slice(i + 1..),
        None => tag.clone(),
    };
    let tags = find_tags(&name);
    if tags.is_empty() {
        return tag_exists(&name).then_some(false);
    }
    for t in &tags {
        if t.writable().is_some() {
            return Some(t.is_writable());
        }
        let Some(table) = t.table() else { continue };
        if table.is_writable() {
            return Some(true);
        }
        load_writer(table);
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ExifTool;

    /// The tags as "TABLE ID NAME".
    fn found(tag: &str) -> Vec<String> {
        let describe = |t: &TagRef| {
            let table = t.table().map(|t| t.name()).unwrap_or_default();
            format!("{table} {} {}", t.id().to_str(), t.name())
        };
        find_tags(tag).iter().map(describe).collect()
    }

    /// The first tag, and the number of tags.
    fn first(tag: &str) -> (String, usize) {
        let all = found(tag);
        (all.first().cloned().unwrap_or_default(), all.len())
    }

    #[test]
    fn find_by_name() {
        let _et = ExifTool::new();
        assert_eq!(found("ExifVersion"), ["Exif::Main 36864 ExifVersion", "XMP::exif ExifVersion ExifVersion"]);
        assert_eq!(first("artist"), ("Exif::Main 315 Artist".into(), 9));
        assert_eq!(first("LENSTYPE"), ("Canon::CameraInfo1000D 226 LensType".into(), 53));
        // composite tags have the name of the module in their ID
        assert_eq!(found("SubSecCreateDate"), ["Composite Exif-SubSecCreateDate SubSecCreateDate"]);
        let images = found("JpgFromRaw");
        assert_eq!(images.len(), 3);
        assert_eq!(images[1], "Composite Exif-JpgFromRaw JpgFromRaw");
        // tags in a list of conditional definitions
        assert_eq!(first("FlashMode"), ("Casio::Main 4 FlashMode".into(), 32));
        assert!(found("NoSuchTag").is_empty());
        assert!(found("IFD0:Artist").is_empty());
        assert!(found("").is_empty());
    }

    #[test]
    fn find_with_wildcards() {
        let _et = ExifTool::new();
        assert_eq!(found("Da?e"), ["Pentax::Main 6 Date", "XMP::dc date Date"]);
        assert_eq!(
            found("*SubjectDistance*"),
            [
                "Exif::Main 37382 SubjectDistance",
                "Kodak::Main 62 SubjectDistance",
                "XMP::exif SubjectDistance SubjectDistance",
                "Exif::Main 41996 SubjectDistanceRange",
                "XMP::exif SubjectDistanceRange SubjectDistanceRange",
            ]
        );
        assert_eq!(first("camera*id"), ("Google::GCreations CameraBurstID CameraBurstID".into(), 5));
    }

    #[test]
    fn find_fields_of_structures() {
        let _et = ExifTool::new();
        assert_eq!(found("RegionAreaX"), ["MWG::Regions RegionsRegionListAreaX RegionAreaX"]);
        assert_eq!(found("ACDSeeRegionAppliedToDimensionsH").len(), 1);
        assert_eq!(first("ContainerDirectoryItemMime").1, 1);
        assert_eq!(is_writable(&"XMP:RegionAreaX".into()), Some(true));
    }

    #[test]
    fn existing_and_writable() {
        let _et = ExifTool::new();
        assert_eq!(is_writable(&"IFD0:Artist".into()), Some(true));
        assert_eq!(is_writable(&"FileType".into()), Some(false));
        assert_eq!(is_writable(&"NoSuchTag".into()), None);
        assert!(tag_exists("artist") && tag_exists("FileType") && !tag_exists("NoSuchTag"));
        // names with wildcards aren't looked up
        assert!(!tag_exists("Arti*"));
    }
}
