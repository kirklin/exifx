// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag values in a string: `$make $model`, `${createdate;DateFmt("%Y")}` (from `Writer.pl`).

use super::ExifTool;
use crate::perl::{Hv, PStr};
use rustc_hash::FxHashMap;

/// What [`ExifTool::insert_tag_values`] does with tags that don't exist.
pub enum Missing<'a> {
    /// Use an empty string (or the value of the MissingTagValue option).
    Empty,
    /// Issue a minor error, and return `None`.
    Error,
    /// Issue a minor warning, and return `None`.
    Warn,
    /// Return `None`.
    Silent,
    /// Return an expression with `$info{TAG}` for each tag, and store the values.
    Info(&'a mut Hv),
}

impl ExifTool {
    /// `$self->InsertTagValues($string, $foundTags, $opt, $docGrp, $cache)`: replace the
    /// tag names in a string by their values.
    ///
    /// @perl Image::ExifTool::InsertTagValues
    pub fn insert_tag_values(
        &mut self,
        s: &PStr,
        found: Option<&[PStr]>,
        missing: Missing<'_>,
        doc_group: Option<&str>,
        cache: Option<&mut FxHashMap<PStr, Vec<PStr>>>,
    ) -> Option<PStr> {
        let _ = (s, found, missing, doc_group, cache);
        None // TODO(port)
    }
}
