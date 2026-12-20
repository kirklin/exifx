// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys: names of tags, which are referenced by their index in the item list that follows.

use crate::engine::binary::{be32, get32u, put32, set32};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{require, Table};
use crate::engine::tag::{same_tag, TagId, TagRef};
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::write::new_value::NvRef;
use crate::{pdata, psprintf, rx};
use std::collections::{BTreeMap, HashSet};

/// Name of the group of the tags in 'keys' boxes: they are in different groups for audio and
/// video tracks.
pub fn keys_group(et: &ExifTool) -> &'static str {
    match media_name(et) {
        Some("Audio") => "AudioKeys",
        Some("Video") => "VideoKeys",
        _ => "Keys",
    }
}

/// "Audio" or "Video" if this is the type of the current track.
pub fn media_name(et: &ExifTool) -> Option<&'static str> {
    pdata!("Image::ExifTool::QuickTime::avType").lookup(et.str("MediaType")).map(|n| n.text())
}

/// What has become of the entries of a 'keys' box (`$$et{Keys}`). This is needed to write the
/// item list.
#[derive(Default)]
pub struct Keys {
    /// `Remap`: new index for each old one (0 if the item is deleted)
    remap: BTreeMap<i64, i64>,
    /// Number of entries if all of them are deleted
    deleted: i64,
    /// `Info`: definition of the tags by their old index
    pub info: BTreeMap<i64, TagRef>,
    /// `Add`: tags to create by their new index
    pub add: BTreeMap<i64, TagRef>,
}

impl Keys {
    /// New index of an item: 0 if it is deleted, `None` if there is no such entry.
    pub fn new_index(&self, old: i64) -> Option<i64> {
        self.remap.get(&old).copied().or_else(|| (1..=self.deleted).contains(&old).then_some(0))
    }
}

/// Write Meta Keys to add/delete entries as necessary ('mdta' handler) (ref PH). Returns the
/// new data of the box.
///
/// Note: Residual entries may be left in the 'keys' directory when deleting tags with language
/// codes because the language code(s) are not known until the corresponding ItemList entry(s)
/// are processed.
///
/// @perl Image::ExifTool::QuickTime::WriteKeys
pub fn write_keys(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> Option<PStr> {
    require("Image/ExifTool/WriteQuickTime.pl");
    let mut data = dir.data();
    let group = keys_group(et);
    let mut keys = Keys::default();
    let mut len = data.len() as i64;
    if len < 8 {
        et.warn("Short Keys box");
        len = 8;
        data = [0; 8][..].into();
    }
    if et.w.deletes(group) {
        len = 8; // delete all existing keys
        // deleted keys are identified by a zero entry in the Remap lookup
        let n = get32u(&data, 4);
        keys.deleted = n;
        et.vprint(0, format!("  [deleting {n} {group} entr{}]\n", if n == 1 { "y" } else { "ies" }));
        et.w.changed += 1;
    }
    let mut pos = 8;
    let new_tags = et.get_new_tag_info_hash(&[table]);
    let mut out = data[..8].to_vec();
    let mut done = HashSet::new();
    let mut new_index = 1;
    let mut index = 1;
    while pos < len - 4 {
        let size = be32(&data, pos);
        if size < 8 || pos + size > len {
            break;
        }
        let namespace = data.substr(pos + 4, 4);
        let mut tag = data.substr(pos + 8, size - 8).before_null(); // truncate at null
        if namespace == "mdta" {
            // remove apple quicktime domain
            tag = tag.strip_prefix(b"com.apple.quicktime.").map_or(tag.clone(), PStr::from);
        }
        if !tag.truthy() {
            tag = [b"Tag_", &namespace[..]].concat().into();
        }
        done.insert(tag.clone()); // set flag to avoid creating this tag
        if let Some(info) = et.get_tag_info(table, &tag) {
            keys.info.insert(index, info.clone());
            if new_tags.contains_key(&TagId::from(&tag)) && is_deleted(et, &info, new_tags.values()) {
                // delete this key
                let indent = et.indent.clone();
                et.vprint(1, psprintf!("%s[deleting %s entry %d '%s']\n", &indent, group, index, &tag));
                pos += size;
                keys.remap.insert(index, 0);
                index += 1;
                et.w.changed += 1;
                continue;
            }
        }
        // add to the Keys box data
        out.extend_from_slice(&data.substr(pos, size));
        keys.remap.insert(index, new_index);
        index += 1;
        new_index += 1;
        pos += size;
    }
    // add keys for any tags we need to create
    let mut new_tags: Vec<(PStr, TagRef)> = new_tags.into_iter().map(|(id, t)| (id.to_pstr(), t)).collect();
    new_tags.sort_by(|a, b| a.0.cmp(&b.0));
    for (tag, info) in new_tags {
        let source = source_tag(&info).filter(|_| info.lang_code().is_some_and(|l| l.truthy()));
        let id = source.map_or(tag, |t| t.id().to_pstr());
        if done.contains(&id) {
            continue;
        }
        let Some(nv) = et.get_new_value_hash(&info, None).filter(|nv| nv.is_creating()) else { continue };
        if et.is_overwriting(&nv, None) == 0 || et.get_new_value(&nv).is_none() {
            continue;
        }
        // add new entry to 'keys' data
        let is_full = rx!(r"^(.*?)\.")
            .captures(&id)
            .is_some_and(|c| pdata!("WriteQuickTime.pl/fullKeysID").contains(&c[1]));
        let val = if is_full { id.to_vec() } else { [b"com.apple.quicktime.", &id[..]].concat() };
        out.extend_from_slice(&set32(8 + val.len() as i64));
        out.extend_from_slice(b"mdta");
        out.extend_from_slice(&val);
        let indent = et.indent.clone();
        et.vprint(1, psprintf!("%s[adding %s entry %d '%s']\n", &indent, group, new_index, &id));
        keys.add.insert(new_index, info);
        new_index += 1;
        et.w.changed += 1;
    }
    let num = new_index - 1;
    if num != 0 {
        put32(num, &mut out, 4); // update count in header
    } else {
        out.clear(); // delete empty Keys box
    }
    // save temporary variables for use when writing ItemList
    et.qt.writing.keys.insert(group, keys);
    Some(out.into())
}

/// The definition of a tag for the default language.
pub fn source_tag(info: &TagRef) -> Option<TagRef> {
    match info.get("SrcTagInfo") {
        Sv::Tag(t) => Some(t),
        _ => None,
    }
}

/// Is a tag being deleted? A key isn't deleted if we could be writing any alternate-language
/// version of this tag.
fn is_deleted<'a>(et: &mut ExifTool, info: &TagRef, mut new_tags: impl Iterator<Item = &'a TagRef>) -> bool {
    let value = |et: &mut ExifTool, nv: &NvRef| et.get_new_value(nv);
    let Some(nv) = et.get_new_value_hash(info, None) else { return false };
    if et.is_overwriting(&nv, None) <= 0 || value(et, &nv).is_some() {
        return false;
    }
    !new_tags.any(|t| {
        source_tag(t).is_some_and(|source| same_tag(&source, info))
            && et.get_new_value_hash(t, None).is_some_and(|nv| {
                et.is_overwriting(&nv, None) != 0 && value(et, &nv).is_some()
            })
    })
}

/// Write Nextbase infi atom (ref PH): it can only be deleted.
///
/// @perl Image::ExifTool::QuickTime::WriteNextbase
pub fn write_nextbase(et: &mut ExifTool, dir: &DirInfo) -> Option<PStr> {
    require("Image/ExifTool/WriteQuickTime.pl");
    if et.w.deletes("Nextbase") {
        et.w.changed += 1;
        return Some(PStr::EMPTY);
    }
    dir.data_pt.clone()
}
