// SPDX-License-Identifier: GPL-3.0-or-later
//! Processing directories and finding tag definitions.

use super::binary::{byte_order, set_order};
pub use super::dirinfo::DirInfo;
use super::stack::{Level, TOO_DEEP};
use super::table::{add_tag_to_table, is_special, make_description, Table};
use super::tag::{Condition, TagId, TagInfo, TagRef};
use super::{convert, globals, ExifTool};
use crate::formats::exif::ifd::process_exif;
use crate::strcat;
use crate::value::{Str, Value};
use crate::warnings::warn;
use crate::tables::def::{Conv, ProcessFn};
use crate::tables::Cx;

/// Result of looking up a tag that may have a `Condition`.
#[derive(Clone)]
pub enum TagLookup {
    Found(TagRef),
    /// The condition depends on the value, which wasn't given.
    NeedValue,
    None,
}

impl TagLookup {
    pub fn found(self) -> Option<TagRef> {
        match self {
            TagLookup::Found(t) => Some(t),
            _ => None,
        }
    }
}

impl ExifTool {
    /// Process a directory with the function of its table. Returns 1 on success.
    pub fn process_directory(&mut self, dir: &mut DirInfo, table: Table) -> i64 {
        self.process_directory_with(dir, table, None)
    }

    /// Same as [`ExifTool::process_directory`] with a specific processing function.
    pub fn process_directory_with(&mut self, dir: &mut DirInfo, table: Table, process: Option<ProcessFn>) -> i64 {
        // use the function of the table or the one for EXIF if no function is specified
        let process = process.or(table.process()).unwrap_or(process_exif);
        // set directory name from default group0 name if not done already
        let name = match dir.dir_name.clone().filter(Str::truthy) {
            Some(n) => n,
            None => {
                let g0 = table.group(0);
                // (use specific APP name)
                let app = g0.strip_prefix(b"APP").is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
                let n = if app { table.group(1) } else { g0 };
                dir.dir_name = Some(n.clone());
                n
            }
        };
        let Some(_level) = Level::enter() else {
            self.warn(TOO_DEEP);
            return 0;
        };
        // guard against cyclical recursion into the same directory
        // (directories don't overlap if the length is zero)
        if let (Some(start), Some(pos), true) = (dir.dir_start, dir.data_pos, dir.dir_len != Some(0)) {
            let addr = [pos, dir.base(), self.base].iter().fold(start, |a, b| a.wrapping_add(*b));
            if let Some(prev) = self.processed.get(&addr).cloned() {
                if !dir.flag("NotDup") {
                    self.warn(format!("{name} pointer references previous {prev} directory"));
                    // patch for bug in Windows phone 7.5 O/S that writes incorrect InteropIFD pointer
                    if !(name == "GPS" && prev == "InteropIFD") {
                        return 0;
                    }
                }
            }
            if !table.var("ALLOW_REPROCESS").truthy() {
                self.processed.insert(addr, name.clone());
            }
        }
        let old_order = byte_order();
        let indent = self.indent.clone();
        let dir_name = self.dir_name.take();
        let compression = self.get("Compression");
        let subfile = self.get("SubfileType");
        self.list_tags.clear(); // don't build lists across different directories
        self.indent.push_str("| ");
        self.dir_name = Some(name.clone());
        self.path.push(name.clone());
        self.found_dir.insert(name);

        // process the directory
        let rtn = process(self, dir, table);

        self.path.pop();
        self.indent = indent;
        self.dir_name = dir_name;
        self.set("Compression", compression);
        self.set("SubfileType", subfile);
        set_order(old_order);
        rtn
    }

    /// `MetadataPath`: names of the directories being processed, joined with "-".
    pub fn metadata_path(&self) -> Str {
        self.path.iter().map(|p| p.as_bytes()).collect::<Vec<_>>().join(&b'-').into()
    }

    /// The definition of a tag. `None` if there is none, or if its condition depends on the value.
    pub fn get_tag_info(&mut self, table: Table, id: impl Into<TagId>) -> Option<TagRef> {
        self.find_tag_info(table, &id.into(), None, None, None).found()
    }

    /// The definition of a tag: the first one whose condition is true. The value is binary data (or something else,
    /// depending on the kind of information).
    pub fn find_tag_info(
        &mut self,
        table: Table,
        id: &TagId,
        val: Option<&Value>,
        format: Option<&Str>,
        count: Option<i64>,
    ) -> TagLookup {
        let entry = table.entry(id);
        for info in entry.iter().flat_map(|e| e.iter()) {
            if let Some(cond) = info.condition() {
                let is_true = match (cond, val) {
                    (Condition::Data(_) | Condition::Start(_), None) => return TagLookup::NeedValue,
                    (Condition::Start(start), Some(val)) if val.starts_with(start) => true,
                    (Condition::Start(_), Some(_)) => continue,
                    (Condition::Any(f) | Condition::Data(f), _) => {
                        let mut cx = Cx { format: format.into(), count: count.into(), ..Cx::of(self, info) };
                        cx.data = val.unwrap_or(&Value::Undef);
                        cx.check(f)
                    }
                };
                if !is_true {
                    if let Some(w) = globals::clean_warning(None) {
                        self.warn(strcat!["Condition ", info.name(), ": ", w]);
                    }
                    continue;
                }
            }
            // don't return Unknown tags unless that option is set or we are writing
            if info.unknown() != 0
                && !self.options.unknown.truthy()
                && (!self.flag("IsWriting") || info.added_unknown())
                && !(self.options.verbose.truthy()
                    || self.html_dump.is_some()
                    || (self.options.validate.truthy() && !info.added_unknown()))
            {
                return TagLookup::None;
            }
            return TagLookup::Found(info.clone());
        }
        if entry.is_none() && matches!(id, TagId::Str(s) if is_special(s)) {
            // (hopefully this won't happen)
            warn(format!("Tag {id} conflicts with internal ExifTool variable in Image::ExifTool::{}\n", table.name()));
        }
        // generate information for unknown tags (numerical only) if required
        // (also if there are definitions, but none with a true condition)
        if !self.no_unknown
            && id.is_digits()
            && (self.options.unknown.truthy() || self.options.verbose.truthy() || self.html_dump.is_some())
        {
            return TagLookup::Found(unknown_tag(table, id));
        }
        TagLookup::None
    }
}

/// Definition for a tag that isn't in the table.
fn unknown_tag(table: Table, id: &TagId) -> TagRef {
    // (without a conversion, limit length of printout, because this can be very long)
    let conv = Conv::Func(table.print_conv().unwrap_or(convert::limit_long_value));
    let hex = id.to_hex();
    let prefix = table.tag_prefix();
    let t = TagInfo::new(format!("{prefix}_{hex}"));
    t.set_description(make_description(&prefix, Some(hex.as_bytes())));
    t.set_unknown(1);
    t.set_writable("0"); // can't write unknown tags
    t.set_print_conv(Some(conv));
    t.set_added_unknown(1);
    // add tag information to table
    add_tag_to_table(table, id, t, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::define_table;
    use crate::tables::def::TableDef;
    use crate::taginfo;

    /// Unknown tags are generated even if there is a definition for the ID, unless one of its
    /// conditions is true.
    #[test]
    fn unknown_tags() {
        let t = define_table(TableDef { tag_prefix: Some("Dirs"), ..TableDef::new("Test::Dirs") });
        let tag = TagInfo::new("Conditional");
        tag.set_condition(Some(Condition::Any(|_| false)));
        t.insert(5, tag.into_ref());
        t.insert(6, taginfo! { "Name" => "Unknown6", "Unknown" => 1 }.into_ref());
        let mut et = ExifTool::new();
        for id in ["5", "6", "7", "012"] {
            assert!(et.get_tag_info(t, id).is_none(), "{id}");
        }
        et.options.unknown = Value::Int(1);
        let names = [("5", "Dirs_0x0005"), ("6", "Unknown6"), ("7", "Dirs_0x0007"), ("012", "Dirs_0x000c")];
        for (id, name) in names {
            assert_eq!(et.get_tag_info(t, id).unwrap().name(), name);
        }
        for id in ["-1", "1.5", "x", ""] {
            assert!(et.get_tag_info(t, id).is_none(), "{id}");
        }
        // the definition with a condition is still there, the others were added
        assert_eq!(t.info(5).unwrap().name(), "Conditional");
        assert_eq!(t.info(7).unwrap().description().unwrap(), "Dirs 0x0007");
        et.no_unknown = true;
        assert!(et.get_tag_info(t, 8).is_none());
        assert!(et.get_tag_info(t, 7).is_some());
    }

    #[test]
    fn directories_are_processed_once() {
        let t = define_table(TableDef { groups: ["APP2", "Special", "Other"], ..TableDef::binary("Test::Dirs2") });
        let mut et = ExifTool::new();
        et.init();
        let dir = |len| DirInfo { data_pos: Some(100), dir_len: len, ..DirInfo::from_data(b"abcd") };
        assert_eq!(et.process_directory(&mut dir(None), t), 1);
        assert_eq!(et.process_directory(&mut dir(None), t), 0);
        assert_eq!(et.value[&b"Warning"[..]].to_text(), "Special pointer references previous Special directory");
        // (empty directories may overlap others)
        assert_eq!(et.process_directory(&mut dir(Some(0)), t), 1);
        assert_eq!(et.process_directory(&mut dir(Some(2)).with("NotDup", 1), t), 1);
        assert!(et.path.is_empty() && et.dir_name.is_none());
    }
}
