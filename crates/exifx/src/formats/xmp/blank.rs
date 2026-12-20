// SPDX-License-Identifier: GPL-3.0-or-later
//! Blank nodes of RDF: resources without a name that are identified by `rdf:nodeID`.
//!
//! The properties of such a resource may be described in one place and the resource used in
//! another one, so all properties below an element with a node ID are collected while the XML
//! is parsed. Afterwards each of them is stored for every path that leads to the resource.

use super::{found_xmp, Attrs};
use crate::engine::table::Table;
use crate::engine::ExifTool;
use crate::perl::regex::Variable;
use crate::perl::{num, warn, PStr};
use crate::write::xmp::capture_xmp;
use std::collections::{BTreeMap, BTreeSet};

/// A property that was found inside of an element with a node ID.
struct Property {
    val: PStr,
    attrs: Option<Attrs>,
    /// Property path where it was found.
    path: PStr,
}

/// What is known about one node ID.
#[derive(Default)]
struct BlankNode {
    /// Property paths that lead to the resource.
    pre: BTreeSet<PStr>,
    /// Properties of the resource by the rest of the property path.
    post: BTreeMap<PStr, Property>,
}

/// All blank nodes found so far.
#[derive(Default)]
pub struct BlankInfo {
    nodes: BTreeMap<PStr, BlankNode>,
    /// Node ID that applies to the element being parsed.
    pub node_id: Option<PStr>,
}

/// Node IDs in a property path: `m{ #([^ /]*)}g`
fn node_ids(path: &[u8]) -> Vec<PStr> {
    let mut ids = Vec::new();
    let mut i = 0;
    while i + 1 < path.len() {
        if path[i..].starts_with(b" #") {
            let len = path[i + 2..].iter().take_while(|b| !matches!(b, b' ' | b'/')).count();
            ids.push(path[i + 2..i + 2 + len].into());
            i += 2 + len;
        } else {
            i += 1;
        }
    }
    ids
}

/// The property path before the first element with a node ID, the name of this element, and the
/// path after it (which may be undefined): `m{^(.*?)/([^/]*) #$id((/.*)?)$}`
fn split_at_node(path: &PStr, id: &PStr) -> Option<(PStr, PStr, Option<PStr>)> {
    thread_local!(static PATTERN: Variable = const { Variable::new() });
    let pattern = [b"^(.*?)/([^/]*) #", &id[..], b"((/.*)?)$"].concat();
    let is_special = |b: &u8| br"\|()[{^$*+?.".contains(b);
    if path.contains(&b'\n') || id.iter().any(is_special) {
        // (the ID isn't quoted in ExifTool)
        let split = PATTERN.with(|p| p.compile(&pattern, "")).ok()?;
        let m = split.captures(path)?;
        return Some((m.get(1)?.into(), m.pstr(2), m.get(3).map(PStr::from)));
    }
    PATTERN.with(|p| p.replace(&pattern));
    let slash = |from: usize| path[from..].iter().position(|&b| b == b'/').map(|i| from + i);
    let mark = [b" #", &id[..]].concat();
    let mut start = slash(0)? + 1;
    loop {
        let end = slash(start);
        let prop = path.slice(start..end.unwrap_or(path.len()));
        if let Some(name) = prop.strip_suffix(&mark[..]) {
            let post = end.map_or(PStr::EMPTY, |end| path.slice(end..));
            return Some((path.slice(..start - 1), prop.slice(..name.len()), Some(post)));
        }
        start = end? + 1;
    }
}

/// `SaveBlankInfo($blankInfo, $propListPt, $val, $attrs)`: remember a property which is inside
/// of an element with a node ID.
///
/// @perl Image::ExifTool::XMP::SaveBlankInfo
pub fn save_blank_info(info: &mut BlankInfo, props: &[PStr], val: &PStr, attrs: Option<&Attrs>) {
    let path: PStr = props.iter().map(|p| &p[..]).collect::<Vec<_>>().join(&b'/').into();
    // split the property path at each nodeID
    for id in node_ids(&path) {
        let Some((mut pre, prop, mut post)) = split_at_node(&path, &id) else {
            warn("internal error parsing nodeID's\n");
            continue;
        };
        // the element with the nodeID should be in the path prefix for subject
        // nodes and the path suffix for object nodes
        if prop != "rdf:Description" {
            match post.as_mut().filter(|p| p.truthy()) {
                None => pre = [&pre[..], b"/", &prop].concat().into(),
                Some(post) => *post = [b"/", &prop[..], &post[..]].concat().into(),
            }
        }
        let node = info.nodes.entry(id).or_default();
        node.pre.insert(pre);
        if post.as_ref().is_some_and(|p| !p.is_empty()) || !val.is_empty() {
            // save the property value and attributes for each unique path suffix
            let post = post.unwrap_or_else(|| {
                num::warn_undef_var("$post", "hash element");
                PStr::EMPTY
            });
            node.post.insert(post, Property { val: val.clone(), attrs: attrs.cloned(), path: path.clone() });
        }
    }
}

/// `split m{/}, $path` (empty names at the end are removed)
fn split_path(path: &[u8]) -> Vec<PStr> {
    let mut v: Vec<PStr> = path.split(|&b| b == b'/').map(PStr::from).collect();
    while v.last().is_some_and(|p| p.is_empty()) {
        v.pop();
    }
    v
}

/// `ProcessBlankInfo($et, $tagTablePtr, $blankInfo, $isWriting)`: store the properties of all
/// blank nodes.
///
/// @perl Image::ExifTool::XMP::ProcessBlankInfo
pub fn process_blank_info(et: &mut ExifTool, table: Table, info: BlankInfo, is_writing: bool) {
    if info.nodes.is_empty() {
        return;
    }
    let found = |et: &mut ExifTool, path: &[u8], p: &Property| {
        let mut props = split_path(path);
        if is_writing {
            capture_xmp(et, &mut props, &p.val, p.attrs.clone().unwrap_or_default());
        } else {
            found_xmp(et, table, &props, &p.val, None);
        }
    };
    if !is_writing {
        et.vprint(1, "  [Elements with nodeID set:]\n");
    }
    // handle each nodeID separately
    for node in info.nodes.values() {
        let mut is_used = false;
        // combine property paths for all possible paths through this node
        for pre in &node.pre {
            // there will be no description for the object of a blank node
            if !pre.windows(17).any(|w| w == b"/rdf:Description/") {
                continue;
            }
            for (post, p) in &node.post {
                found(et, &[&pre[..], post].concat(), p);
            }
            is_used = true;
        }
        // save information from unused properties (if RDF is malformed like f-spot output)
        if !is_used && !node.post.is_empty() {
            if et.options.verbose.truthy() {
                et.warn("An XMP resource is about nothing");
            }
            for p in node.post.values() {
                found(et, &p.path, p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_node_ids() {
        let path = |s: &str| PStr::from(s);
        let split = |p: &str, id: &str| {
            let (pre, prop, post) = split_at_node(&path(p), &path(id))?;
            Some([pre, prop, post.unwrap_or_default()].map(|s| s.to_text().into_owned()))
        };
        let parts = |a: &str, b: &str, c: &str| Some([a.to_string(), b.to_string(), c.to_string()]);
        // (results of the regular expression in Perl)
        assert_eq!(split("rdf:RDF/rdf:Description #a1/dc:title", "a1"), parts("rdf:RDF", "rdf:Description", "/dc:title"));
        assert_eq!(split("r/d #a/x:y #b", "b"), parts("r/d #a", "x:y", ""));
        assert_eq!(split("r/d #a/x:y #b/z", "a"), parts("r", "d", "/x:y #b/z"));
        assert_eq!(split("r/d #ab/d #a", "a"), parts("r/d #ab", "d", ""));
        assert_eq!(split("r/d #aXb/d #a.b/e", "a.b"), parts("r", "d", "/d #a.b/e"));
        assert_eq!(split("d #a/e", "a"), None);
        assert_eq!(node_ids(b"r/d #a/x:y #b1 10/ #"), ["a", "b1", ""]);
    }
}
