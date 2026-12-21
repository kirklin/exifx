// SPDX-License-Identifier: GPL-3.0-or-later
//! Returning information: selecting and sorting tags, and their groups and
//! descriptions.

use super::table::make_description;
use super::tag::{Groups, GroupsRef, TagId, TagRef};
use super::value::{do_escape, ValueType};
use super::{EtHandle, ExifTool, TagExtra};
use crate::data::{Kind, Node};
use crate::perl::num::{to_iv, to_uv};
use crate::perl::regex::Variable;
use crate::perl::{PStr, Regex, Sv};
use indexmap::IndexMap;
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Ordering;
use std::ops::{Deref, DerefMut};

/// Values of tags, in a defined order: the information about a file.
///
/// The values are found by their tag key. This is the name of the tag, followed by a number if
/// there are several tags with this name: "ModifyDate", "ModifyDate (1)". The other methods
/// are those of [`IndexMap`].
///
/// ```no_run
/// let info = exifx::image_info("photo.jpg");
/// if let Some(model) = info.get("Model") {
///     println!("Taken with {model}");
/// }
/// for (tag, val) in &info {
///     println!("{tag}: {val}");
/// }
/// ```
#[derive(Clone, Debug, Default)]
pub struct Info(IndexMap<PStr, Sv>);

impl Info {
    pub fn new() -> Info {
        Info::default()
    }

    /// Value of a tag.
    pub fn get(&self, key: impl AsRef<[u8]>) -> Option<&Sv> {
        self.0.get(key.as_ref())
    }

    /// Value of a tag as text, or the empty string if the tag doesn't exist.
    pub fn text(&self, key: impl AsRef<[u8]>) -> String {
        self.get(key).map(Sv::to_string).unwrap_or_default()
    }
}

impl Deref for Info {
    type Target = IndexMap<PStr, Sv>;
    fn deref(&self) -> &IndexMap<PStr, Sv> {
        &self.0
    }
}
impl DerefMut for Info {
    fn deref_mut(&mut self) -> &mut IndexMap<PStr, Sv> {
        &mut self.0
    }
}
impl FromIterator<(PStr, Sv)> for Info {
    fn from_iter<I: IntoIterator<Item = (PStr, Sv)>>(iter: I) -> Info {
        Info(iter.into_iter().collect())
    }
}
impl IntoIterator for Info {
    type Item = (PStr, Sv);
    type IntoIter = indexmap::map::IntoIter<PStr, Sv>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
impl<'a> IntoIterator for &'a Info {
    type Item = (&'a PStr, &'a Sv);
    type IntoIter = indexmap::map::Iter<'a, PStr, Sv>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// What a group name is wanted for.
pub enum GroupOf<'a> {
    Key(&'a [u8]),
    Tag(&'a TagRef),
}

impl<'a> From<&'a PStr> for GroupOf<'a> {
    fn from(k: &'a PStr) -> Self {
        GroupOf::Key(k)
    }
}
impl<'a> From<&'a str> for GroupOf<'a> {
    fn from(k: &'a str) -> Self {
        GroupOf::Key(k.as_bytes())
    }
}
impl<'a> From<&'a TagRef> for GroupOf<'a> {
    fn from(t: &'a TagRef) -> Self {
        GroupOf::Tag(t)
    }
}

/// Order in the file of tags that were requested but don't exist: they come last.
const MISSING_ORDER: f64 = 999_999_999.0;

/// Tags selected by [`ExifTool::set_found_tags`].
#[derive(Clone, Default, Debug)]
pub struct FoundTags {
    /// Tag keys, in the order the tags were requested.
    pub keys: Vec<PStr>,
    /// Indices of the tags requested by value ("Tag#"), in increasing order.
    pub by_value: Vec<usize>,
    /// Indices of the tags requested with a wildcard or "all", in increasing order.
    pub wild: Vec<usize>,
}

impl FoundTags {
    fn push(&mut self, keys: Vec<PStr>, by_value: bool, wild: bool) {
        let range = self.keys.len()..self.keys.len() + keys.len();
        if by_value {
            self.by_value.extend(range.clone());
        }
        if wild {
            self.wild.extend(range);
        }
        self.keys.extend(keys);
    }

    /// Keep only some of the tags, and update the indices.
    ///
    /// @perl Image::ExifTool::RemoveTagsFromList
    fn retain(&mut self, keep: impl Fn(&PStr) -> bool) {
        let mut new_index = Vec::with_capacity(self.keys.len());
        let mut n = 0;
        for k in &self.keys {
            new_index.push(keep(k).then_some(n));
            n += usize::from(keep(k));
        }
        for list in [&mut self.by_value, &mut self.wild] {
            *list = list.iter().filter_map(|&i| new_index[i]).collect();
        }
        let mut i = 0;
        self.keys.retain(|_| {
            i += 1;
            new_index[i - 1].is_some()
        });
    }
}

/// `GetTagName($key)`: tag name without the number of a duplicate.
///
/// @perl Image::ExifTool::GetTagName
pub fn get_tag_name(key: &PStr) -> PStr {
    match key.iter().position(|&b| b == b' ') {
        Some(i) => key.slice(..i),
        None => key.clone(),
    }
}

/// Number of a duplicate: 2 for "Make (2)".
pub(crate) fn copy_number(key: &[u8]) -> Option<i64> {
    let digits = key.strip_suffix(b")")?;
    let i = digits.iter().rposition(|b| !b.is_ascii_digit())?;
    let n = std::str::from_utf8(&digits[i + 1..]).ok()?;
    if digits[i] == b'(' { n.parse().ok() } else { None }
}

/// Split a tag argument at the last colon that is followed by a name
/// (`/^(.*):(.+)/`): "EXIF:IFD0:Make" gives "EXIF:IFD0" and "Make". Only the first line is used.
pub(crate) fn split_group(tag: &[u8]) -> Option<(&[u8], &[u8])> {
    let tag = tag.split(|&b| b == b'\n').next()?;
    let i = (0..tag.len().saturating_sub(1)).rev().find(|&i| tag[i] == b':')?;
    Some((&tag[..i], &tag[i + 1..]))
}

/// `/^(\*|all)$/i` ("$" also matches before a newline at the end)
pub(crate) fn is_all(name: &[u8]) -> bool {
    let name = name.strip_suffix(b"\n").unwrap_or(name);
    name == b"*" || name.eq_ignore_ascii_case(b"all")
}

/// `s/#$//`: the name of a tag that is requested without its print conversion.
fn strip_hash(tag: &[u8]) -> Option<PStr> {
    let name = |s: &[u8], end: &[u8]| PStr::from([s, end].concat());
    tag.strip_suffix(b"#").map(|s| name(s, b"")).or_else(|| tag.strip_suffix(b"#\n").map(|s| name(s, b"\n")))
}

/// `/^[-\w]+$/` ("$" also matches before a newline at the end)
fn is_name(tag: &[u8]) -> bool {
    let name = tag.strip_suffix(b"\n").unwrap_or(tag);
    !name.is_empty() && name.iter().all(|&b| is_name_char(b))
}

/// `[-\w]`: may this character be part of a tag or group name?
fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

/// Find a family 8 group ("File1:") in the argument for a tag (`/\bfile(\d+):/i`).
/// Returns the number.
fn alt_file_number(tag: &[u8]) -> Option<&[u8]> {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    (0..tag.len()).find_map(|i| {
        let rest = tag[i..].get(4..).filter(|_| tag[i..i + 4].eq_ignore_ascii_case(b"file"))?;
        let n = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let ok = n > 0 && rest.get(n) == Some(&b':') && (i == 0 || !is_word(tag[i - 1]));
        ok.then(|| &rest[..n])
    })
}

/// Does a name match a pattern with the wildcards `*` and `?`? They only stand for
/// characters that are allowed in names. The case isn't significant.
pub(crate) fn glob_match(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => {
            let n = name.iter().take_while(|&&b| is_name_char(b)).count();
            (0..=n).rev().any(|i| glob_match(rest, &name[i..]))
        }
        Some((c, rest)) => match name.split_first() {
            Some((d, name)) => {
                (c.eq_ignore_ascii_case(d) || *c == b'?' && is_name_char(*d)) && glob_match(rest, name)
            }
            None => false,
        },
    }
}

/// Regular expression for a tag name in which the wildcards `*` and `?` stand for characters that are
/// allowed in names. (ExifTool doesn't quote anything else, so the name can also have other parts of
/// expressions.)
pub(crate) fn wildcard_expression(tag: &[u8]) -> Vec<u8> {
    let mut re = Vec::with_capacity(tag.len() + 8);
    for &b in tag {
        match b {
            b'*' => re.extend_from_slice(br"[-\w]*"),
            b'?' => re.extend_from_slice(br"[-\w]"),
            _ => re.push(b),
        }
    }
    re
}

/// Has the tag only characters that are allowed in names, and wildcards?
pub(crate) fn is_glob(tag: &[u8]) -> bool {
    tag.iter().all(|&b| is_name_char(b) || matches!(b, b'*' | b'?'))
}

/// `IsSameID($id, $group)`: does the name of a family 7 group (without "ID-") match a
/// tag ID?
///
/// @perl Image::ExifTool::IsSameID
pub(crate) fn is_same_id(id: &PStr, group: &[u8]) -> bool {
    let mut id = id.clone();
    let mut group = group.to_vec();
    loop {
        if group == id[..] {
            return true; // decimal ID's or raw ID's
        }
        if !id.is_empty() && id.iter().all(u8::is_ascii_digit) {
            // numerical ID's may be in hex
            if let Some(hex) = group.strip_prefix(b"0x") {
                let zeros = hex.iter().take_while(|&&b| b == b'0').count();
                group = hex[zeros..].to_vec();
                if group == format!("{:x}", Sv::Str(id.clone()).to_int()).as_bytes() {
                    return true;
                }
            }
        } else if id_group_name(&id)[..] == group[..] {
            return true; // other ID's may conform to ExifTool group name conventions
        }
        // remove language code if it exists
        match id.iter().position(|&b| b == b'-') {
            Some(i) => id = id.slice(..i),
            None => return false,
        }
    }
}

/// Tag ID as used in a family 7 group name: other characters are replaced by their hex
/// codes.
fn id_group_name(id: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(id.len());
    for &b in id {
        if is_name_char(b) {
            out.push(b);
        } else {
            out.extend_from_slice(format!("{b:02x}").as_bytes());
        }
    }
    out
}

/// Additional names that match a MIE group: "MIE-Doc" is also "MIE1", "MIE1-Doc",
/// "MIE-Doc1" and "MIE1-Doc1".
fn mie_groups(g1: &[u8]) -> Vec<PStr> {
    let Some(rest) = g1.strip_prefix(b"MIE") else { return Vec::new() };
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    let (n1, rest) = rest.split_at(digits);
    let Some(name) = rest.strip_prefix(b"-").filter(|n| !n.is_empty()) else { return Vec::new() };
    // (the name has at least one character, which may be a digit)
    let end = name.iter().rposition(|b| !b.is_ascii_digit()).map_or(1, |i| i + 1);
    let (name, n3) = name.split_at(end);
    let is_true = |n: &[u8]| !n.is_empty() && n != b"0";
    let first: &[u8] = if is_true(n1) { n1 } else { b"1" };
    let other1: &[u8] = if is_true(n1) { b"" } else { b"1" };
    let other3: &[u8] = if is_true(n3) { b"" } else { b"1" };
    vec![
        [b"MIE", first].concat().into(),
        [b"MIE", other1, b"-", name, n3].concat().into(),
        [b"MIE", n1, b"-", name, other3].concat().into(),
        [b"MIE", other1, b"-", name, other3].concat().into(),
    ]
}

/// The group names of a tag definition for families 0-2, filling in names that aren't
/// defined from the table the first time.
fn tag_groups(info: &TagRef) -> GroupsRef {
    let groups = info.groups().unwrap_or_else(|| {
        let g = GroupsRef::default();
        info.set_groups(g.clone());
        g
    });
    if !info.got_groups() {
        match info.table() {
            Some(t) => groups.fill_from(&t.groups()),
            None => groups.fill_from(&Groups::default()),
        }
        info.set_got_groups(1);
    }
    groups
}

/// `$name || ''`: a group name, unless it is false.
fn set_name(name: Option<&PStr>) -> Option<PStr> {
    name.filter(|n| !n.is_empty() && **n != "0").cloned()
}

/// What is needed to find the groups of a tag.
struct GroupSource<'a> {
    name: &'a [u8],
    info: Option<TagRef>,
    groups: GroupsRef,
    /// Only for tags that were extracted.
    extra: Option<&'a TagExtra>,
    is_key: bool,
    hex_ids: bool,
}

impl GroupSource<'_> {
    /// Name for one family, or `None` if the tag has no such group.
    fn get(&self, family: i64) -> Option<PStr> {
        let dynamic = || self.extra.and_then(|x| set_name(x.group(family)));
        match family {
            0 | 2 => Some(dynamic().unwrap_or_else(|| self.groups.name(family as usize))),
            1 => Some(match dynamic() {
                // (a leading "+" indicates a suffix)
                Some(g) if g[0] == b'+' => [&self.groups.name(1)[..], &g[1..]].concat().into(),
                Some(g) => g,
                None => self.groups.name(1),
            }),
            3 => Some(match dynamic() {
                Some(g) => [b"Doc", &g[..]].concat().into(),
                None => "Main".into(),
            }),
            4 => {
                let digits = |k: &[u8]| {
                    let k = k.strip_suffix(b")")?;
                    let i = k.iter().rposition(|b| !b.is_ascii_digit())?;
                    let n = &k[i + 1..];
                    (k[i] == b'(' && !n.is_empty() && n != b"0").then(|| [b"Copy", n].concat().into())
                };
                Some(digits(self.name).unwrap_or_default())
            }
            // (all of the following exist only for tags that were extracted)
            _ if !self.is_key => None,
            5 => match self.extra.and_then(|x| x.g5.as_ref()) {
                Some(g) => set_name(Some(g)).or_else(|| self.get(1)),
                None => Some(PStr::EMPTY),
            },
            6 => Some(self.extra.and_then(|x| x.g6.clone()).unwrap_or_default()),
            7 => Some([b"ID-", &self.id()[..]].concat().into()),
            8 => dynamic(),
            _ => None,
        }
    }

    /// Tag ID for the family 7 group.
    fn id(&self) -> Vec<u8> {
        let Some(id) = self.info.as_ref().and_then(tag_id_of) else { return Vec::new() };
        match &id {
            TagId::Int(n @ 0..) if self.hex_ids => format!("0x{n:x}").into_bytes(),
            TagId::Int(n @ 0..) => n.to_string().into_bytes(),
            other => {
                let id = other.to_pstr();
                if self.hex_ids && !id.is_empty() && id.iter().all(u8::is_ascii_digit) {
                    return format!("0x{:x}", to_uv(&id.into())).into_bytes();
                }
                id_group_name(&id)
            }
        }
    }

    /// Names for all families that this tag has. `extended` adds other names by which
    /// MIE groups are known.
    fn all(&self, extended: bool) -> Vec<PStr> {
        let last = if !self.is_key {
            4
        } else if self.get(8).is_some() {
            8
        } else {
            7
        };
        let mut l: Vec<PStr> = (0..=last).map(|f| self.get(f).unwrap_or_default()).collect();
        if extended {
            let more = mie_groups(&l[1]);
            l.extend(more);
        }
        l
    }

    /// Names for several families, given as "0:1", joined with colons.
    fn spec(&self, families: &[u8]) -> Option<PStr> {
        let numbers = || families.split(|b| !b.is_ascii_digit()).filter(|n| !n.is_empty());
        if families.iter().all(u8::is_ascii_digit) {
            let family = to_iv(&families.into());
            // (these two are looked up by the text and not by the number)
            let is_other_text = matches!(family, 0 | 2) && families.len() > 1;
            return (!is_other_text).then(|| self.numbered(family, true));
        }
        if numbers().next().is_none() {
            return self.get(0);
        }
        // create list of group names (without identical adjacent groups if simplifying)
        let simplify = families[0] != b':';
        let has_id = numbers().count() > 1 || numbers().any(|n| to_iv(&n.into()) == 7);
        let mut names: Vec<PStr> = Vec::new();
        for f in numbers() {
            let name = set_name(Some(&self.numbered(to_iv(&f.into()), has_id)));
            if simplify && (name.is_none() || name.as_ref() == names.last()) {
                continue;
            }
            names.push(name.unwrap_or_default());
        }
        // remove leading "Main:" if simplifying
        if simplify && names.len() > 1 && names[0] == "Main" {
            names.remove(0);
        }
        Some(names.join(&b':').into())
    }

    /// Item of the list with the names for all families. (Numbers that are too large for Perl
    /// are negative as an index, and count from the end of the list. The list is shorter if
    /// it is made without the group for the tag ID.)
    fn numbered(&self, family: i64, has_id: bool) -> PStr {
        if family >= 0 {
            return self.get(family).unwrap_or_default();
        }
        let mut names = self.all(false);
        if !has_id {
            let last = self.extra.map_or(4, |x| match x {
                x if x.g8.is_some() => 8,
                x if x.g6.is_some() => 6,
                x if x.g5.is_some() => 5,
                _ => 4,
            });
            names.truncate(last + 1);
        }
        let from_end = usize::try_from(family.unsigned_abs()).ok().and_then(|n| names.len().checked_sub(n));
        from_end.and_then(|i| names.get(i).cloned()).unwrap_or_default()
    }
}

/// `$$tagInfo{KeysID} || $$tagInfo{TagID}`
fn tag_id_of(info: &TagRef) -> Option<TagId> {
    let keys_id = info.get("KeysID");
    if keys_id.truthy() { Some(TagId::from(keys_id)) } else { info.id_opt() }
}

/// One of the group names given to [`ExifTool::group_matches`].
struct GroupPattern {
    /// Name in lower case (except for a tag ID).
    name: Vec<u8>,
    family: Option<i64>,
    any: bool,
}

impl GroupPattern {
    fn new(s: &[u8]) -> GroupPattern {
        let digits = s.iter().take_while(|b| b.is_ascii_digit()).count();
        let (number, name) = s.split_at(digits);
        if name.len() >= 3 && name[..3].eq_ignore_ascii_case(b"id-") {
            // (don't convert tag ID's to lower case)
            let name = name[3..].to_vec();
            let any = name == b"*" || name == b"all";
            return GroupPattern { name, family: Some(7), any };
        }
        let mut name = name.to_ascii_lowercase();
        let any = name == b"*" || name == b"all";
        if name == b"copy0" {
            name.clear(); // accept 'Copy0' for primary tag
        }
        let family = (digits > 0).then(|| Sv::from(number).to_int());
        GroupPattern { name, family, any }
    }

    fn matches(&self, src: &GroupSource<'_>) -> bool {
        if self.any {
            return true;
        }
        match self.family {
            Some(7) if src.is_key => {
                src.info.as_ref().and_then(tag_id_of).is_some_and(|id| is_same_id(&id.to_pstr(), &self.name))
            }
            Some(f) => src.get(f).is_some_and(|g| g.eq_ignore_ascii_case(&self.name)),
            None => {
                let same = |g: &PStr| g.eq_ignore_ascii_case(&self.name);
                // (family 7 needs a prefix, so there is no need to look at tag ID's here)
                if self.name.iter().all(|&b| is_name_char(b)) {
                    return [0, 1, 2, 3, 4, 5, 6, 8].iter().any(|&f| src.get(f).as_ref().is_some_and(same))
                        || src.get(1).is_some_and(|g| mie_groups(&g).iter().any(same));
                }
                let re = Regex::cached(&[b"^", &self.name[..], b"$"].concat(), "i");
                re.is_ok_and(|re| src.all(true).iter().any(|g| re.is_match(g)))
            }
        }
    }
}

/// Tags to exclude: "Group:Tag" with optional wildcards.
struct Exclusion {
    groups: Option<Vec<u8>>,
    tag: Vec<u8>,
}

impl Exclusion {
    /// `grep(/^$tag( |$)/i, @tags)`
    fn matches(&self, keys: &[PStr]) -> Vec<PStr> {
        if is_all(&self.tag) {
            return keys.to_vec();
        }
        // allow wildcards in tag names
        if is_glob(&self.tag) {
            return keys.iter().filter(|k| glob_match(&self.tag, &get_tag_name(k))).cloned().collect();
        }
        thread_local!(static PATTERN: Variable = const { Variable::new() });
        let re = [b"^", &wildcard_expression(&self.tag)[..], b"( |$)"].concat();
        match PATTERN.with(|p| p.compile(&re, "i")) {
            Ok(re) => keys.iter().filter(|k| re.is_match(k)).cloned().collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// Group names requested or excluded by the "Group#" options, by family.
struct GroupFilter {
    /// Priority of each group in the order they were specified, or 0 if it is excluded.
    wanted: Vec<(PStr, FxHashMap<PStr, usize>)>,
    /// No groups were requested, only excluded.
    all: bool,
}

impl GroupFilter {
    fn new(options: &[(PStr, Sv)]) -> GroupFilter {
        let mut f = GroupFilter { wanted: Vec::new(), all: true };
        let mut order = 0;
        for (name, val) in options {
            // /^Group(\d*(:\d+)*)/
            let family = family_spec(&name[5..]);
            let i = f.wanted.iter().position(|(k, _)| *k == family).unwrap_or_else(|| {
                f.wanted.push((family, FxHashMap::default()));
                f.wanted.len() - 1
            });
            for g in super::options::to_list(val) {
                // groups have priority in order they were specified
                order += 1;
                match g.strip_prefix(b"-") {
                    // excluded group begins with '-'
                    Some(g) => f.wanted[i].1.insert(g.into(), 0),
                    None => {
                        f.all = false;
                        f.wanted[i].1.insert(g, order)
                    }
                };
            }
        }
        f
    }

    /// The best (lowest) priority of a tag, or `None` if it isn't wanted.
    fn priority(&self, src: &GroupSource<'_>) -> Option<usize> {
        let mut want = usize::from(self.all);
        for (family, groups) in &self.wanted {
            match groups.get(&src.spec(family).unwrap_or_default()) {
                None => {}
                Some(0) => return None,
                Some(&w) if want != 0 && want < w => {}
                Some(&w) => want = w,
            }
        }
        (want != 0).then_some(want)
    }
}

/// Families at the start of a string (`/^\d*(:\d+)*/`), "0" if there are none.
fn family_spec(s: &[u8]) -> PStr {
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let mut end = digits(s);
    while s.get(end) == Some(&b':') && digits(&s[end + 1..]) > 0 {
        end += 1 + digits(&s[end + 1..]);
    }
    if end == 0 { "0".into() } else { s[..end].into() }
}

/// Is the family of a "Group#" sort order given? Returns the families.
fn sort_families(sort: &str) -> Option<PStr> {
    sort.strip_prefix("Group").map(|s| family_spec(s.as_bytes()))
}

impl ExifTool {
    // ---- returning values ---------------------------------------------------------------

    /// `$self->GetInfo(undef)`: values of the tags that were requested when the file was read
    /// (all if none were requested), in the order of the `Sort` option. Use
    /// [`ExifTool::get_info_for`] to get other tags.
    ///
    /// @perl Image::ExifTool::GetInfo
    pub fn get_info(&mut self) -> Info {
        self.get_info_list().0
    }

    /// Same as [`ExifTool::get_info`], and also returns the sorted list of tag keys. In addition
    /// to the tags in `Info` this has the requested tags that don't exist, with keys like
    /// "Tag (0)".
    pub fn get_info_list(&mut self) -> (Info, Vec<PStr>) {
        // get list of tags for which we will return info
        let mut found = self.set_found_tags();

        // build hash of tag information
        let mut info: FxHashMap<PStr, Sv> = FxHashMap::default();
        let mut ignored: FxHashSet<PStr> = FxHashSet::default();
        let conv = if self.options.print_conv.truthy() { ValueType::PrintConv } else { ValueType::ValueConv };
        for key in &found.keys {
            match self.get_value(key, Some(conv)) {
                Sv::Undef => {
                    ignored.insert(key.clone());
                }
                val => {
                    info.insert(key.clone(), val);
                }
            }
        }
        self.use_value_conv(&mut found, &mut info);

        // remove ignored tags from the list
        let requested = !self.requested_tags.is_empty();
        if !ignored.is_empty() && (!requested || !found.wild.is_empty()) {
            // (tags that were requested by name are kept)
            let mut i = 0;
            found.keys.retain(|k| {
                let wild = !requested || found.wild.binary_search(&i).is_ok();
                i += 1;
                !wild || !ignored.contains(k)
            });
            self.found_tags = Some(found.keys.clone());
        }

        // use file order by default if no tags specified
        // (no such thing as 'Input' order in this case)
        let mut sort = self.options.sort.to_text();
        if !requested && (sort.is_empty() || sort == "0" || sort == "Input") {
            sort = "File".into();
        }
        // return tags in specified sort order
        let sort2 = self.options.sort2.to_text();
        let keys = self.get_tag_list(found.keys, Some(&sort), Some(&sort2));
        let info = keys.iter().filter_map(|k| Some((k.clone(), info.get(k)?.clone()))).collect();
        (info, keys)
    }

    /// Override tags that were requested by value ("Tag#") with their ValueConv value.
    fn use_value_conv(&mut self, found: &mut FoundTags, info: &mut FxHashMap<PStr, Sv>) {
        if found.by_value.is_empty() {
            return;
        }
        // first determine the number of times each non-ValueConv value is used
        let mut non_val: FxHashMap<PStr, i64> = FxHashMap::default();
        for k in &found.keys {
            *non_val.entry(k.clone()).or_default() += 1;
        }
        for &i in &found.by_value {
            *non_val.entry(found.keys[i].clone()).or_default() -= 1;
        }
        // loop through ValueConv tags, updating tag keys and returned values
        for &i in &found.by_value {
            let key = found.keys[i].clone();
            let val = self.get_value(&key, Some(ValueType::ValueConv));
            if val.is_undef() {
                continue;
            }
            // generate a new tag key like "Tag #" or "Tag #(1)"
            let name = get_tag_name(&key);
            let rest = key.get(name.len() + 1..).unwrap_or(&[]);
            let new: PStr = [&name[..], b" #", rest].concat().into();
            if !self.value.get(&new).is_some_and(Sv::is_defined) {
                self.copy_tag(&key, &new);
                // remove existing PrintConv entry unless we are using it too
                if non_val.get(&key).is_none_or(|n| *n == 0) {
                    info.remove(&key);
                }
            }
            found.keys[i] = new.clone(); // store ValueConv value with new tag key
            info.insert(new, val); // return ValueConv value
        }
        self.found_tags = Some(found.keys.clone());
    }

    /// Make a tag available under another key.
    fn copy_tag(&mut self, from: &PStr, to: &PStr) {
        if let Some(v) = self.value.get(from).cloned() {
            self.value.insert(to.clone(), v);
        }
        if let Some(t) = self.tag_info.get(from).cloned() {
            self.tag_info.insert(to.clone(), t);
        }
        if let Some(x) = self.tag_extra.get(from).cloned() {
            self.tag_extra.insert(to.clone(), x);
        }
        if let Some(n) = self.file_order.get(from).copied() {
            self.file_order.insert(to.clone(), n);
        }
    }

    /// `$self->GetInfo(@tags)`: values of the given tags, which are used instead of those
    /// requested when the file was read. This may also be called while a file is being
    /// processed.
    pub fn get_info_for<T: AsRef<[u8]>>(&mut self, tags: &[T]) -> Info {
        self.get_info_list_for(tags).0
    }

    /// Same as [`ExifTool::get_info_for`], and also returns the list of tag keys (see
    /// [`ExifTool::get_info_list`]).
    pub fn get_info_list_for<T: AsRef<[u8]>>(&mut self, tags: &[T]) -> (Info, Vec<PStr>) {
        // save necessary members to allow this to be called while reading
        let saved = self
            .flag("InExtract")
            .then(|| (self.requested_tags.clone(), self.req_tag_lookup.clone()));
        let options = self.options.clone();
        // (this has an effect on files in values that are read while writing)
        self.filename.get_or_insert(PStr::EMPTY);
        self.parse_tag_args(tags);
        let info = self.get_info_list();
        self.options = options;
        if let Some((tags, lookup)) = saved {
            self.requested_tags = tags;
            self.req_tag_lookup = lookup;
        }
        info
    }

    /// `$self->CombineInfo(@infos)`: combine several results. Unless the `Duplicates`
    /// option is set, the first value found for each tag takes priority.
    ///
    /// @perl Image::ExifTool::CombineInfo
    pub fn combine_info(&self, infos: &[Info]) -> Info {
        let mut combined = Info::new();
        if self.options.duplicates.truthy() {
            for info in infos {
                combined.extend(info.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
        } else {
            let mut have: FxHashSet<PStr> = FxHashSet::default();
            for (k, v) in infos.iter().flatten() {
                if have.insert(get_tag_name(k)) {
                    combined.insert(k.clone(), v.clone());
                }
            }
        }
        combined
    }

    // ---- sorting --------------------------------------------------------------------------

    /// Order of two tags in the file. (Ties can only come from copies of a tag. They are
    /// sorted by key to get a defined order.)
    fn cmp_file_order(&self, a: &PStr, b: &PStr) -> Ordering {
        let order = |k: &PStr| self.file_order.get(k).copied().unwrap_or(0.0);
        order(a).total_cmp(&order(b)).then_with(|| a.cmp(b))
    }

    /// Keys of all tags in the order they were found (`keys %{$$self{VALUE}}`), including the
    /// few that were found without a value.
    pub fn all_keys(&self) -> Vec<PStr> {
        let order = |k: &PStr| self.file_order.get(k).copied().unwrap_or(0.0);
        let mut keys: Vec<(f64, PStr)> = self.value.keys().map(|k| (order(k), k.clone())).collect();
        keys.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        keys.into_iter().map(|(_, k)| k).collect()
    }

    /// The first one of these keys for which a condition is true.
    pub fn first_key(&self, condition: impl Fn(&PStr) -> bool) -> Option<PStr> {
        self.value.keys().filter(|k| condition(k)).min_by(|a, b| self.cmp_file_order(a, b)).cloned()
    }

    /// `$self->GetTagList($info, $sort, $sort2)`: sort tag keys. The order is one of
    /// "Input" (unchanged), "File", "Tag", "Descr" or "Group#" where # is a group family or
    /// several separated by colons. `sort2` is the order of the tags in a group. The defaults
    /// are the `Sort` and `Sort2` options.
    ///
    /// @perl Image::ExifTool::GetTagList
    pub fn get_tag_list(&mut self, mut tags: Vec<PStr>, sort: Option<&str>, sort2: Option<&str>) -> Vec<PStr> {
        // make sure a FILE_ORDER entry exists for all tags
        for k in &tags {
            if !self.file_order.contains_key(k) {
                self.file_order.insert(k.clone(), 999.0);
            }
        }
        let is_set = |s: &&str| !s.is_empty() && *s != "0";
        let sort = sort.filter(is_set).map_or_else(|| self.options.sort.to_text(), str::to_string);
        let by_order = |et: &ExifTool, a: &PStr, b: &PStr| {
            let order = |k: &PStr| et.file_order.get(k).copied().unwrap_or(0.0);
            order(a).total_cmp(&order(b))
        };
        match &sort[..] {
            // return original list if no sort order specified
            "" | "0" | "Input" => {}
            "Tag" | "Alpha" => tags.sort(),
            "Descr" => {
                let desc = self.get_descriptions(&tags);
                tags.sort_by(|a, b| desc[a].cmp(&desc[b]).then_with(|| a.cmp(b)));
            }
            s if s.starts_with("Group") => {
                let families = sort_families(s).unwrap_or_default();
                // want to maintain a basic file order with the groups
                // ordered in the way they appear in the file
                let mut in_order = tags.clone();
                in_order.sort_by(|a, b| by_order(self, a, b));
                let mut count: FxHashMap<PStr, usize> = FxHashMap::default();
                let mut group: FxHashMap<PStr, usize> = FxHashMap::default();
                for k in in_order {
                    let g = self.group_source(GroupOf::Key(&k)).spec(&families).unwrap_or_default();
                    let next = count.len() + 1;
                    group.insert(k, *count.entry(g).or_insert(next));
                }
                let sort2 = sort2.filter(is_set).map_or_else(|| self.options.sort2.to_text(), str::to_string);
                match &sort2[..] {
                    "Tag" | "Alpha" => tags.sort_by(|a, b| group[a].cmp(&group[b]).then_with(|| a.cmp(b))),
                    "Descr" => {
                        let desc = self.get_descriptions(&tags);
                        tags.sort_by(|a, b| group[a].cmp(&group[b]).then_with(|| desc[a].cmp(&desc[b])));
                    }
                    _ => tags.sort_by(|a, b| group[a].cmp(&group[b]).then_with(|| by_order(self, a, b))),
                }
            }
            _ => tags.sort_by(|a, b| by_order(self, a, b)),
        }
        tags
    }

    /// `$self->GetFoundTags($sort, $sort2)`: keys of the tags found by the last call to
    /// [`ExifTool::get_info`], or of the requested tags if it wasn't called.
    ///
    /// @perl Image::ExifTool::GetFoundTags
    pub fn get_found_tags(&mut self, sort: Option<&str>, sort2: Option<&str>) -> Vec<PStr> {
        let tags = match &self.found_tags {
            Some(t) => t.clone(),
            None => self.set_found_tags().keys,
        };
        self.get_tag_list(tags, sort, sort2)
    }

    /// `$self->GetRequestedTags()`: the tags that were requested, after shortcuts were
    /// replaced.
    ///
    /// @perl Image::ExifTool::GetRequestedTags
    pub fn get_requested_tags(&self) -> &[PStr] {
        &self.requested_tags
    }

    // ---- groups ---------------------------------------------------------------------------

    fn group_source<'a>(&'a self, tag: GroupOf<'a>) -> GroupSource<'a> {
        let hex_ids = self.options.hex_tag_ids.truthy();
        match tag {
            GroupOf::Key(key) => {
                let info = self.tag_info.get(key).cloned();
                let groups = info.as_ref().map(tag_groups).unwrap_or_default();
                GroupSource { name: key, info, groups, extra: self.tag_extra.get(key), is_key: true, hex_ids }
            }
            GroupOf::Tag(t) => GroupSource {
                name: b"",
                info: Some(t.clone()),
                groups: tag_groups(t),
                extra: None,
                is_key: false,
                hex_ids,
            },
        }
    }

    /// `$self->GetGroup($tag, $family)`: group name of a tag for one family (0-8). The
    /// result is empty if the tag has no such group.
    pub fn get_group<'a>(&self, tag: impl Into<GroupOf<'a>>, family: i64) -> PStr {
        self.group_source(tag.into()).get(family).unwrap_or_default()
    }

    /// `$self->GetGroup($tag, "0:1")`: names for several families joined with colons.
    /// Identical names that follow each other are only used once, unless the families
    /// start with a colon.
    pub fn get_group_spec<'a>(&self, tag: impl Into<GroupOf<'a>>, families: &str) -> PStr {
        self.group_name(tag, families).unwrap_or_default()
    }

    /// Same as [`ExifTool::get_group_spec`], but `None` if the name is undefined in Perl. This
    /// is the case for the families 0 and 2 with leading zeros ("00").
    pub(crate) fn group_name<'a>(&self, tag: impl Into<GroupOf<'a>>, families: &str) -> Option<PStr> {
        self.group_source(tag.into()).spec(families.as_bytes())
    }

    /// `$self->GetGroup($tag)` in list context: names for all families. If `extended`
    /// (`$self->GetGroup($tag, -1)`), other names for the group of family 1 are included.
    ///
    /// @perl Image::ExifTool::GetGroup
    pub fn get_all_groups_of<'a>(&self, tag: impl Into<GroupOf<'a>>, extended: bool) -> Vec<PStr> {
        self.group_source(tag.into()).all(extended)
    }

    /// `$self->GetGroups($info, $family)`: sorted names of the groups of some tags, or of
    /// all extracted tags.
    ///
    /// @perl Image::ExifTool::GetGroups
    pub fn get_groups(&self, tags: Option<&[PStr]>, families: &str) -> Vec<PStr> {
        let all;
        let tags = match tags {
            Some(t) => t,
            None => {
                all = self.all_keys();
                &all
            }
        };
        let mut groups: Vec<PStr> = tags.iter().map(|k| self.get_group_spec(k, families)).collect();
        groups.sort();
        groups.dedup();
        groups
    }

    /// `$self->GroupMatches($group, $tags)`: the tags that are in a group. `group` may have
    /// several names separated by colons, each with an optional family number
    /// ("Author:1IPTC").
    ///
    /// @perl Image::ExifTool::GroupMatches
    pub fn group_matches(&self, group: &[u8], tags: &[PStr]) -> Vec<PStr> {
        tags.iter().filter(self.group_filter(group)).cloned().collect()
    }

    /// `scalar $self->GroupMatches($group, $tags)`: the first tag that is in a group. (The others
    /// aren't looked at. This matters because a tag gets its default groups when somebody asks for
    /// them, and a directory has the name of the group only after that.)
    pub fn first_group_match(&self, group: &[u8], tags: &[PStr]) -> Option<PStr> {
        tags.iter().find(self.group_filter(group)).cloned()
    }

    /// The test for [`group_matches`](Self::group_matches).
    fn group_filter(&self, group: &[u8]) -> impl Fn(&&PStr) -> bool + '_ {
        // check each group name individually
        let end = group.iter().rposition(|&b| b != b':').map_or(0, |i| i + 1);
        let names: Vec<GroupPattern> =
            group[..end].split(|&b| b == b':').filter(|_| end > 0).map(GroupPattern::new).collect();
        move |k| {
            let src = self.group_source(GroupOf::Key(k));
            names.iter().all(|n| n.matches(&src))
        }
    }

    // ---- information about tags -------------------------------------------------------------

    /// `$self->GetDescription($tag)`: description of a tag in the current language. If the
    /// tag has none, it is made from the name.
    ///
    /// @perl Image::ExifTool::GetDescription
    pub fn get_description(&mut self, key: &PStr) -> PStr {
        self.description(key, true)
    }

    fn description(&mut self, key: &PStr, escape: bool) -> PStr {
        // (there is no definition for missing tags extracted with -f)
        let info = self.tag_info.get(key).cloned();
        if let Some(info) = &info {
            // use alternate language description if available
            if let Some(desc) = self.cur_lang.and_then(|l| lang_description(l, info)) {
                // escape description if necessary
                let mut desc = Sv::Str(desc);
                if let Some(e) = self.escape_proc.filter(|_| escape) {
                    do_escape(&mut desc, e);
                }
                // return description in proper Charset
                return self.decode(&desc.to_pstr(), "UTF8");
            }
            if let Some(d) = info.description().filter(PStr::truthy) {
                return d;
            }
        }
        // just make the tag more readable if description doesn't exist
        let desc = make_description(&get_tag_name(key), None);
        // save description in tag information
        if let Some(info) = info {
            info.set_description(&desc);
        }
        desc
    }

    /// `$self->GetDescriptions($tags)`: descriptions of several tags for sorting. They are
    /// not escaped.
    ///
    /// @perl Image::ExifTool::GetDescriptions
    fn get_descriptions(&mut self, tags: &[PStr]) -> FxHashMap<PStr, PStr> {
        tags.iter().map(|k| (k.clone(), self.description(k, false))).collect()
    }

    /// `$self->GetTagID($tag)`: the ID and language code of a tag.
    ///
    /// @perl Image::ExifTool::GetTagID
    pub fn get_tag_id(&self, key: &PStr) -> (Option<TagId>, Option<PStr>) {
        match self.tag_info.get(key) {
            Some(t) if t.id_opt().is_some() => (tag_id_of(t), t.lang_code()),
            _ => (None, None),
        }
    }

    /// `$self->GetTableName($tag)`: name of the tag table ("Exif::Main").
    ///
    /// @perl Image::ExifTool::GetTableName
    pub fn get_table_name(&self, key: &PStr) -> PStr {
        self.tag_info.get(key).and_then(|t| t.table()).map(|t| t.short_name()).unwrap_or_default()
    }

    /// `$self->GetTagIndex($tag)`: position in a list of definitions with the same ID.
    ///
    /// @perl Image::ExifTool::GetTagIndex
    pub fn get_tag_index(&self, key: &PStr) -> Option<i64> {
        self.tag_info.get(key).and_then(|t| t.index())
    }

    /// `$et->FindValue($tag, $group1)`: raw value of a tag in a group.
    ///
    /// @perl Image::ExifTool::FindValue
    pub fn find_value(&self, tag: &str, group1: &str) -> Sv {
        let mut key = PStr::from(tag);
        for i in 1.. {
            match self.value.get(&key) {
                None | Some(Sv::Undef) => break,
                Some(v) if self.get_group(&key, 1) == group1 => return v.clone(),
                _ => key = format!("{tag} ({i})").into(),
            }
        }
        Sv::Undef
    }

    /// `$self->NextTagKey($tag)`: key of the next duplicate ("Make (1)" for "Make"), if it
    /// exists.
    ///
    /// @perl Image::ExifTool::NextTagKey
    pub fn next_tag_key(&self, key: &PStr) -> Option<PStr> {
        let next: PStr = match copy_number(key) {
            Some(n) => format!("{} ({})", get_tag_name(key), n + 1).into(),
            None => format!("{key} (1)").into(),
        };
        self.value.get(&next).is_some_and(Sv::is_defined).then_some(next)
    }

    // ---- finding requested tags ---------------------------------------------------------------

    /// `$self->SetFoundTags()`: find the requested tags, or all tags if none were
    /// requested, and remove the excluded ones.
    ///
    /// @perl Image::ExifTool::SetFoundTags
    pub fn set_found_tags(&mut self) -> FoundTags {
        let duplicates = self.options.duplicates.truthy();
        let exclude: Option<Vec<PStr>> =
            self.options.exclude.clone().defined().filter(Sv::truthy).map(|v| super::options::to_list(&v));
        let mut groups: Vec<(PStr, Sv)> =
            self.options.extra().iter().filter(|(k, v)| k.starts_with(b"Group") && v.truthy()).cloned().collect();
        groups.sort_by(|a, b| a.0.cmp(&b.0));
        let dups = duplicates || exclude.is_some() || !groups.is_empty();

        let mut found = if self.requested_tags.is_empty() {
            // no requested tags, so we want all tags
            // (only include tag if it doesn't end in a copy number unless we want duplicates)
            let mut keys = self.all_keys();
            keys.retain(|k| dups || !k.contains(&b' '));
            FoundTags { keys, ..FoundTags::default() }
        } else {
            self.find_requested(dups)
        };

        // filter excluded tags and group options
        if let Some(exclude) = exclude.filter(|_| !found.keys.is_empty()) {
            let mut drop: FxHashSet<PStr> = FxHashSet::default();
            for pat in &exclude {
                let e = self.parse_exclusion(pat);
                let mut keys = e.matches(&found.keys);
                if let Some(g) = e.groups.filter(|g| !g.is_empty() && g != b"0") {
                    keys = self.group_matches(&g, &keys);
                }
                drop.extend(keys);
            }
            // remove excluded tags from return list(s)
            found.retain(|k| !drop.contains(k));
            if !duplicates || !groups.is_empty() {
                self.filter_groups(&mut found, &groups, duplicates);
            }
        } else if !groups.is_empty() {
            self.filter_groups(&mut found, &groups, duplicates);
        }
        self.found_tags = Some(found.keys.clone()); // save found tags
        found
    }

    fn parse_exclusion(&mut self, pat: &PStr) -> Exclusion {
        match split_group(pat) {
            Some((g, tag)) => {
                let groups = if is_all(g) { None } else { Some(self.check_group_name(g)) };
                Exclusion { groups, tag: tag.to_vec() }
            }
            None => Exclusion { groups: None, tag: pat.to_vec() },
        }
    }

    /// Only names, digits and colons are allowed in the groups of a tag.
    fn check_group_name(&mut self, group: &[u8]) -> Vec<u8> {
        if group.iter().all(|&b| is_name_char(b) || b == b':') {
            return group.to_vec();
        }
        self.warn([b"Invalid group name '", group, b"'"].concat());
        b"invalid".to_vec()
    }

    /// Filter groups if requested, or to remove duplicates.
    fn filter_groups(&self, found: &mut FoundTags, options: &[(PStr, Sv)], duplicates: bool) {
        let filter = GroupFilter::new(options);
        let mut keep: FxHashMap<PStr, usize> = FxHashMap::default();
        let mut best: FxHashMap<PStr, PStr> = FxHashMap::default();
        // loop through all tags and decide which ones we want
        for key in &found.keys {
            let Some(want) = filter.priority(&self.group_source(GroupOf::Key(key))) else { continue };
            if duplicates {
                keep.insert(key.clone(), 1);
                continue;
            }
            // determine which tag we want to keep
            let name = get_tag_name(key);
            if let Some(old) = best.get(&name) {
                let old_want = keep.get(old).copied().unwrap_or(0);
                if want > old_want {
                    continue;
                }
                if want == old_want {
                    // want two tags with the same name -- keep the latest one
                    if let Some(n) = copy_number(key) {
                        if copy_number(old).is_none_or(|o| o > n) {
                            continue;
                        }
                    }
                }
                keep.remove(old); // this tag is better, so delete old best tag
            }
            keep.insert(key.clone(), want); // keep this tag (for now...)
            best.insert(name, key.clone()); // this is our current best tag
        }
        // include only tags we want to keep in return lists
        found.retain(|k| keep.contains_key(k));
    }

    /// Scan through the requested tags and generate a list of tags we found.
    fn find_requested(&mut self, dups: bool) -> FoundTags {
        let mut found = FoundTags::default();
        let mut keys = self.all_keys();
        // object with the tags of the file that is searched, if it isn't the main file
        // (as in ExifTool, this isn't reset if nothing matches a tag with wildcards)
        let mut alt: Option<EtHandle> = None;
        for req in self.requested_tags.clone() {
            let (mut group, mut all_groups, mut g8) = (None, false, None);
            let mut tag: PStr = req.clone();
            if let Some((g, t)) = split_group(&req) {
                tag = t.into();
                if is_all(g) {
                    all_groups = true;
                } else if let Some(n) = alt_file_number(&req) {
                    let name: PStr = [b"File", n].concat().into();
                    alt = self.alt_exiftool.get(&name).cloned();
                    keys = match &alt {
                        Some(h) => h.0.borrow().all_keys(),
                        None => self.all_keys(),
                    };
                    g8 = Some(name);
                    group = Some(g.to_vec());
                } else {
                    group = Some(self.check_group_name(g));
                }
            }
            // (where the groups are looked up and priorities are found)
            let other = if g8.is_some() { alt.clone() } else { None };
            let mut by_value = false;
            if let Some(t) = strip_hash(&tag) {
                by_value = self.options.print_conv.truthy();
                tag = t;
            }
            let has_group = group.is_some() || all_groups;
            let mut wild = false;
            let mut matches: Vec<PStr> = Vec::new();
            let is_defined = |values: &FxHashMap<PStr, Sv>| values.get(&req).is_some_and(Sv::is_defined);
            let exists = match &alt {
                Some(h) => is_defined(&h.0.borrow().value),
                None => is_defined(&self.value),
            };
            if !dups && exists {
                matches.push(tag.clone());
            } else if is_all(&tag) {
                // tag name of '*' or 'all' matches all tags
                let skip = if dups || all_groups { b'#' } else { b' ' };
                matches = keys.iter().filter(|k| !k.contains(&skip)).cloned().collect();
                wild = true;
            } else if tag.iter().any(|b| matches!(b, b'*' | b'?')) {
                // allow wildcards in tag names
                let pat: Vec<u8> =
                    tag.iter().copied().filter(|&b| is_name_char(b) || matches!(b, b'*' | b'?')).collect(); // sterilize
                let any_copy = dups || all_groups;
                matches = keys.iter().filter(|k| match_key(k, any_copy, |n| glob_match(&pat, n))).cloned().collect();
                wild = true;
            } else if dups || has_group {
                tag = tag.iter().copied().filter(|&b| is_name_char(b)).collect::<Vec<u8>>().into(); // sterilize
                // must also look for tags like "Tag (1)"
                // (but be sure not to match temporary ValueConv entries like "Tag #")
                let same = |k: &&PStr| match_key(k, true, |n| n.eq_ignore_ascii_case(&tag));
                matches = keys.iter().filter(same).cloned().collect();
            } else if is_name(&tag) {
                // find first matching value
                matches.extend(keys.iter().find(|k| k.eq_ignore_ascii_case(&tag)).cloned());
            } else {
                self.warn([b"Invalid tag name '", &tag[..], b"'"].concat());
            }
            // don't want entry in list for wildcard tags
            if wild && matches.is_empty() {
                continue;
            }
            // keep only specified group
            if let Some(g) = &group {
                matches = match &other {
                    Some(h) => h.0.borrow().group_matches(g, &matches),
                    None => self.group_matches(g, &matches),
                };
                if wild && matches.is_empty() {
                    continue;
                }
            }
            if matches.len() > 1 {
                // (the original file order was maintained for multiple tags)
                // return only the highest priority tag unless duplicates wanted
                if !(dups || wild || all_groups) {
                    let best = match &other {
                        Some(h) => best_priority(&h.0.borrow(), &matches),
                        None => best_priority(self, &matches),
                    };
                    matches = vec![best];
                }
            } else if matches.is_empty() {
                // put entry in return list even without value (value is undef)
                let key: PStr = [&tag[..], if by_value { b" #(0)" } else { b" (0)" }].concat().into();
                // bogus file order entry to avoid warning if sorting in file order
                self.file_order.insert(key.clone(), MISSING_ORDER);
                matches.push(key);
            }
            // copy over necessary information for tags from alternate files
            if let Some(g8) = g8 {
                self.copy_alt_info(&g8, &mut matches);
                // restore variables to original values for main file
                alt = None;
                keys = self.all_keys();
            }
            found.push(matches, by_value, wild);
        }
        found
    }
}

/// Does a tag key consist of a matching name, optionally followed by the number of a
/// duplicate?
fn match_key(key: &[u8], any_copy: bool, name: impl Fn(&[u8]) -> bool) -> bool {
    match key.iter().position(|&b| b == b' ') {
        Some(i) => any_copy && key[i..].starts_with(b" (") && name(&key[..i]),
        None => name(key),
    }
}

/// The tag with the highest priority. The last one is used if there are several.
fn best_priority(et: &ExifTool, keys: &[PStr]) -> PStr {
    let or_one = |p: i64| if p == 0 { 1 } else { p };
    let mut best = &keys[0];
    let mut old = or_one(et.priority.get(best).copied().unwrap_or(0));
    for k in &keys[1..] {
        let p = et.priority.get(k).copied().unwrap_or(1);
        if p >= old {
            best = k;
            old = or_one(p);
        }
    }
    best.clone()
}

/// Description of a tag from the translations of a language.
fn lang_description(lang: Node, info: &TagRef) -> Option<PStr> {
    let text = |n: Node| {
        // must look up Description if this tag also has a PrintConv
        let n = if n.kind() == Kind::Hash { n.lookup("Description")? } else { n };
        Some(n.to_pstr()).filter(|d| !d.is_empty())
    };
    let name = info.name();
    if let Some(n) = lang.lookup(&name) {
        return text(n);
    }
    // look up default language of lang-alt tag
    let code = info.lang_code().filter(|c| !c.is_empty())?;
    let base = name.strip_suffix(&code[..])?.strip_suffix(b"-")?;
    let desc = text(lang.lookup(base)?)?;
    Some([&desc[..], b" (", &code, b")"].concat().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_requested_tags() {
        let split = |s: &'static str| split_group(s.as_bytes()).map(|(g, t)| [g, t].map(String::from_utf8_lossy));
        assert_eq!(split("EXIF:IFD0:Make").unwrap(), ["EXIF:IFD0", "Make"]);
        assert_eq!(split("EXIF:Make:").unwrap(), ["EXIF", "Make:"]);
        assert_eq!(split(":Make").unwrap(), ["", "Make"]);
        assert_eq!(split("EXIF:Make\n\n").unwrap(), ["EXIF", "Make"]);
        assert!(split("Make").is_none() && split("EXIF:").is_none() && split("\nEXIF:Make").is_none());

        assert!([&b"all"[..], b"ALL\n", b"*", b"*\n"].iter().all(|n| is_all(n)));
        assert!(![&b"all\n\n"[..], b"**", b"", b"\n"].iter().any(|n| is_all(n)));

        assert_eq!(strip_hash(b"Make#"), Some("Make".into()));
        assert_eq!(strip_hash(b"Make##\n"), Some("Make#\n".into()));
        assert_eq!(strip_hash(b"Make"), None);
    }
}
