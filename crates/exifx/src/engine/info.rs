// SPDX-License-Identifier: GPL-3.0-or-later
//! Returning information: selecting and sorting tags, and their groups and
//! descriptions.

use super::tag::{TagId, TagRef};
use super::ExifTool;
use crate::perl::{PStr, Sv};
use indexmap::IndexMap;

/// Values by tag key, in the order they were found.
pub type Info = IndexMap<PStr, Sv>;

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

/// `GetTagName($key)`: tag name without the number of a duplicate.
///
/// @perl Image::ExifTool::GetTagName
pub fn get_tag_name(key: &PStr) -> PStr {
    match key.iter().position(|&b| b == b' ') {
        Some(i) => key.slice(..i),
        None => key.clone(),
    }
}

impl ExifTool {
    /// `$self->GetInfo()`: values of the requested tags.
    ///
    /// @perl Image::ExifTool::GetInfo
    pub fn get_info(&mut self) -> Info {
        Info::new() // TODO(port)
    }

    /// `$self->GetTagList($info, $sort, $sort2)`: sort tag keys. The defaults are the
    /// `Sort` and `Sort2` options.
    ///
    /// @perl Image::ExifTool::GetTagList
    pub fn get_tag_list(&mut self, tags: Vec<PStr>, sort: Option<&str>, sort2: Option<&str>) -> Vec<PStr> {
        let _ = (sort, sort2);
        tags // TODO(port)
    }

    /// `$self->GetFoundTags($sort, $sort2)`
    ///
    /// @perl Image::ExifTool::GetFoundTags
    pub fn get_found_tags(&mut self, sort: Option<&str>, sort2: Option<&str>) -> Vec<PStr> {
        let tags = self.found_tags.clone().unwrap_or_default();
        self.get_tag_list(tags, sort, sort2)
    }

    /// `$self->GetGroup($tag, $family)`: group name of a tag for one family.
    pub fn get_group<'a>(&mut self, tag: impl Into<GroupOf<'a>>, family: i64) -> PStr {
        let _ = (tag.into(), family);
        PStr::EMPTY // TODO(port)
    }

    /// `$self->GetGroup($tag, "0:1")`: names for several families joined with colons.
    pub fn get_group_spec<'a>(&mut self, tag: impl Into<GroupOf<'a>>, families: &str) -> PStr {
        let _ = (tag.into(), families);
        PStr::EMPTY // TODO(port)
    }

    /// `$self->GetGroup($tag)` in list context: names for all families. Family 7
    /// etc. are included if `extended` (`$self->GetGroup($tag, -1)`).
    ///
    /// @perl Image::ExifTool::GetGroup
    pub fn get_all_groups_of<'a>(&mut self, tag: impl Into<GroupOf<'a>>, extended: bool) -> Vec<PStr> {
        let _ = (tag.into(), extended);
        Vec::new() // TODO(port)
    }

    /// `$self->GetGroups($info, $family)`: names of the groups in use, sorted.
    ///
    /// @perl Image::ExifTool::GetGroups
    pub fn get_groups(&mut self, tags: Option<&[PStr]>, family: &str) -> Vec<PStr> {
        let _ = (tags, family);
        Vec::new() // TODO(port)
    }

    /// `$self->GetDescription($tag)`
    ///
    /// @perl Image::ExifTool::GetDescription
    pub fn get_description(&mut self, key: &PStr) -> PStr {
        key.clone() // TODO(port)
    }

    /// `$self->GetTagID($tag)`: the ID and language code of a tag.
    ///
    /// @perl Image::ExifTool::GetTagID
    pub fn get_tag_id(&self, key: &PStr) -> (Option<TagId>, Option<PStr>) {
        let _ = key;
        (None, None) // TODO(port)
    }

    /// `$self->GetTableName($tag)`
    pub fn get_table_name(&self, key: &PStr) -> PStr {
        self.tag_info.get(key).and_then(|t| t.table()).map(|t| t.name()).unwrap_or_default()
    }

    /// `$self->GetTagIndex($tag)`
    pub fn get_tag_index(&self, key: &PStr) -> Option<i64> {
        self.tag_info.get(key).and_then(|t| t.index())
    }

    /// `$et->FindValue($tag, $group1)`: raw value of a tag in a group.
    ///
    /// @perl Image::ExifTool::FindValue
    pub fn find_value(&mut self, tag: &str, group1: &str) -> Sv {
        let _ = (tag, group1);
        Sv::Undef // TODO(port)
    }

    /// `$self->NextTagKey($tag)`: key of the next duplicate.
    ///
    /// @perl Image::ExifTool::NextTagKey
    pub fn next_tag_key(&self, key: &PStr) -> Option<PStr> {
        let _ = key;
        None // TODO(port)
    }

    /// `$self->GroupMatches($group, $tags)`: the tags that are in a group ("0Exif:IFD0").
    ///
    /// @perl Image::ExifTool::GroupMatches
    pub fn group_matches(&mut self, group: &[u8], tags: &[PStr]) -> Vec<PStr> {
        let _ = (group, tags);
        Vec::new() // TODO(port)
    }

    /// `$self->SetFoundTags()`: find the requested tags. Returns their keys, the
    /// indices of the tags requested by value ("Tag#"), and the indices of tags
    /// requested with wildcards or "all".
    ///
    /// @perl Image::ExifTool::SetFoundTags
    pub fn set_found_tags(&mut self) -> (Vec<PStr>, Vec<usize>, Vec<usize>) {
        (Vec::new(), Vec::new(), Vec::new()) // TODO(port)
    }

    /// `$self->CombineInfo(@infos)`: the first value found for each tag.
    ///
    /// @perl Image::ExifTool::CombineInfo
    pub fn combine_info(&self, infos: &[Info]) -> Info {
        let _ = infos;
        Info::new() // TODO(port)
    }
}
