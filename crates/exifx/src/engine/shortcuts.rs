// SPDX-License-Identifier: GPL-3.0-or-later
//! Shortcut tags (`Shortcuts.pm`): names that stand for a list of tags.

use super::{globals, FxIndexMap};
use crate::data::Node;
use crate::pdata;
use crate::perl::eval::package_hash;
use crate::perl::{PStr, Sv};
use std::rc::Rc;

/// Tag names by shortcut (`%Image::ExifTool::Shortcuts::Main`).
pub type Shortcuts = FxIndexMap<PStr, Vec<PStr>>;

/// All shortcuts. They are loaded when first used.
fn shortcuts() -> Rc<Shortcuts> {
    if let Some(s) = globals::with(|g| g.shortcuts.clone()) {
        return s;
    }
    super::table::require("Image::ExifTool::Shortcuts");
    let mut all: Shortcuts = pdata!("Image::ExifTool::Shortcuts::Main")
        .iter()
        .map(|(name, tags)| (PStr::from_static(name), tags.items().map(Node::to_pstr).collect()))
        .collect();
    // (the first is for backward compatibility, renamed in ExifTool 7.75)
    for name in ["Image::ExifTool::Shortcuts::UserDefined", "Image::ExifTool::UserDefined::Shortcuts"] {
        add_user_defined(&mut all, package_hash(name));
    }
    let all = Rc::new(all);
    globals::with(|g| g.shortcuts = Some(all.clone()));
    all
}

/// Add the shortcuts defined in a configuration file.
///
/// @perl Image::ExifTool::Shortcuts::LoadShortcuts
fn add_user_defined(all: &mut Shortcuts, defs: Option<Sv>) {
    let Some(defs) = defs else { return };
    let Some(defs) = defs.as_hash() else { return };
    for (name, tags) in defs.iter() {
        // also allow simple aliases
        all.insert(name.clone(), super::options::to_list(tags));
    }
}

/// `GetShortcuts()`: names of all shortcuts, sorted.
///
/// @perl Image::ExifTool::GetShortcuts
pub fn names() -> Vec<PStr> {
    let mut names: Vec<PStr> = shortcuts().keys().cloned().collect();
    names.sort();
    names
}

/// The tags of a shortcut. The case of its name isn't significant.
pub fn find(name: &[u8]) -> Option<Vec<PStr>> {
    let all = shortcuts();
    all.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, tags)| tags.clone())
}

/// Use the shortcuts defined in a configuration file
/// (`%Image::ExifTool::UserDefined::Shortcuts`) which was read after shortcuts were used.
pub fn load_user_defined() {
    globals::with(|g| g.shortcuts = None);
}

/// Split "Tag<SRC" and similar arguments, which are used to copy tags, before the operator
/// (`/(.+?)([-+]?[<>].+)/s`).
fn split_redirection(tag: &[u8]) -> Option<(&[u8], &[u8])> {
    let i = (1..tag.len()).find(|&i| {
        let op = i + usize::from(matches!(tag[i], b'-' | b'+'));
        matches!(tag.get(op), Some(b'<' | b'>')) && op + 1 < tag.len()
    })?;
    Some(tag.split_at(i))
}

/// Split "Group:Tag" after the last colon (`/(.+:)(.+)/`). The first part is empty if there
/// is no group.
fn split_prefix(tag: &[u8]) -> (&[u8], &[u8]) {
    match (1..tag.len().saturating_sub(1)).rev().find(|&i| tag[i] == b':') {
        Some(i) => tag.split_at(i + 1),
        None => tag.split_at(0),
    }
}

/// Take a trailing "#" (for the ValueConv value) off a tag name.
fn split_suffix(tag: &[u8]) -> (&[u8], bool) {
    match tag.strip_suffix(b"#") {
        Some(t) => (t, true),
        None => (tag, false),
    }
}

/// `ExpandShortcuts($tags, $removeSuffix)`: replace shortcuts by their tags. Handles a
/// leading "-" for excluded tags, a trailing "#" for the ValueConv value (which can be
/// removed), multiple group names, and redirected tags.
///
/// @perl Image::ExifTool::ExpandShortcuts
pub fn expand(tags: &mut Vec<PStr>, remove_suffix: bool) {
    if tags.is_empty() {
        return;
    }
    let all = shortcuts();
    let find = |name: &[u8]| all.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, tags)| tags);
    let suffix = |is_value: bool| if is_value && !remove_suffix { &b"#"[..] } else { b"" };
    let mut out: Vec<PStr> = Vec::with_capacity(tags.len());
    for entry in tags.iter() {
        // remove leading '-'
        let (excl, mut tag) = match entry.strip_prefix(b"-") {
            Some(t) => (&b"-"[..], t),
            None => (&b""[..], &entry[..]),
        };
        let mut posts: Vec<PStr> = vec![PStr::EMPTY];
        // handle redirection
        if let Some((t, post)) = split_redirection(tag).filter(|_| excl.is_empty()) {
            tag = t;
            posts = vec![post.into()];
            let op_len = usize::from(matches!(post[0], b'-' | b'+')) + 1;
            if post[op_len - 1] == b'>' || !post.contains(&b'$') {
                // expand shortcuts in postfix (rhs of redirection)
                let (op, src) = post.split_at(op_len);
                let (pre, name) = split_prefix(src);
                let (name, is_value) = split_suffix(name);
                if let Some(list) = find(name) {
                    let v = suffix(is_value);
                    posts = list
                        .iter()
                        .filter(|t| !t.starts_with(b"-")) // ignore excluded tags
                        .map(|t| {
                            // group of expanded tag takes precedence
                            let pre = if split_prefix(t).0.is_empty() { pre } else { b"" };
                            [op, pre, t, v].concat().into()
                        })
                        .collect();
                }
            }
        }
        // handle group names
        let (pre, tag) = split_prefix(tag);
        let (tag, is_value) = split_suffix(tag);
        let v = suffix(is_value);
        // loop over all postfixes
        for post in posts {
            // expand the tag name
            match find(tag) {
                // entry starts with '-', so exclude all tags in this shortcut
                Some(list) if !excl.is_empty() => {
                    // (ignore excluded exclude tags)
                    out.extend(list.iter().filter(|t| !t.starts_with(b"-")).map(|t| {
                        let pre = if split_prefix(t).0.is_empty() { pre } else { b"" };
                        PStr::from([excl, pre, t].concat())
                    }));
                }
                Some(list) => out.extend(list.iter().map(|t| {
                    let (minus, name) = match t.strip_prefix(b"-") {
                        Some(n) => (&b"-"[..], n),
                        None => (&b""[..], &t[..]),
                    };
                    let pre = if split_prefix(name).0.is_empty() { pre } else { b"" };
                    PStr::from([minus, pre, name, v, &post].concat())
                })),
                None => out.push([excl, pre, tag, v, &post].concat().into()),
            }
        }
    }
    *tags = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expanded(tags: &[&str], remove_suffix: bool) -> String {
        let mut v: Vec<PStr> = tags.iter().map(|t| PStr::from(*t)).collect();
        expand(&mut v, remove_suffix);
        v.iter().map(|s| s.to_text()).collect::<Vec<_>>().join(" ")
    }

    // (expected values are from ExifTool)
    #[test]
    fn expansion() {
        assert_eq!(expanded(&["alldates"], false), "DateTimeOriginal CreateDate ModifyDate");
        assert_eq!(expanded(&["Make", "EXIF:alldates#"], false),
            "Make EXIF:DateTimeOriginal# EXIF:CreateDate# EXIF:ModifyDate#");
        assert_eq!(expanded(&["-exif:AllDates", "Foo#"], true),
            "-exif:DateTimeOriginal -exif:CreateDate -exif:ModifyDate Foo");
        assert_eq!(expanded(&["x:ColorSpaceTags"], false),
            "ExifIFD:ColorSpace ExifIFD:Gamma InteropIFD:InteropIndex x:ICC_Profile");
    }

    #[test]
    fn redirection() {
        assert_eq!(expanded(&["alldates<filename"], false),
            "DateTimeOriginal<filename CreateDate<filename ModifyDate<filename");
        assert_eq!(expanded(&["foo<xmp:alldates#"], false),
            "foo<xmp:DateTimeOriginal# foo<xmp:CreateDate# foo<xmp:ModifyDate#");
        assert_eq!(expanded(&["foo<$alldates"], false), "foo<$alldates");
        assert_eq!(expanded(&["alldates>g:x"], false), "DateTimeOriginal>g:x CreateDate>g:x ModifyDate>g:x");
        assert_eq!(expanded(&["all-<alldates"], false), "all-<DateTimeOriginal all-<CreateDate all-<ModifyDate");
    }

    #[test]
    fn names_are_sorted() {
        let n = names();
        assert_eq!(n[0], "AllDates");
        assert!(n.windows(2).all(|w| w[0] < w[1]));
    }
}
