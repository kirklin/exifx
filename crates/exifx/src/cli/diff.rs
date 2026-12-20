// SPDX-License-Identifier: GPL-3.0-or-later
//! The `-diff` option: compare the metadata of two files.

use super::bytes::cat;
use super::files::TextFile;
use super::output::{is_equal, is_true};
use super::read::image_info;
use super::state::Command;
use crate::engine::extract::Source;
use crate::engine::info::get_tag_name;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use std::collections::{HashSet, VecDeque};

/// The other file, and its tags which haven't been compared yet.
pub struct OtherFile {
    et: ExifTool,
    tags: Vec<PStr>,
}

/// State while comparing two files.
struct Diff<'a> {
    cmd: &'a Command,
    et: &'a mut ExifTool,
    et2: &'a mut ExifTool,
    families: String,
    /// `$g2`: current group, or `None` before the first one.
    group: Option<PStr>,
    /// `$same`: number of tags with equal values in this group.
    same: i64,
    /// `@diffs`: lines for the differences in this group.
    lines: Vec<Vec<u8>>,
    /// `@groupTags2`: tags of the other file in this group.
    group_tags: Vec<PStr>,
    /// `%done`, `%done2`: tags of both files that were compared.
    done: HashSet<PStr>,
    done2: HashSet<PStr>,
}

impl Command {
    /// Read the file to compare with. Returns false after an error message if this failed.
    pub fn read_other_file(&mut self, et: &mut ExifTool, file: &PStr, file2: &PStr) -> bool {
        if file == file2 {
            self.warn(cat!["Error: Diffing file with itself - ", file2, "\n"]);
            self.fail_file(et, file);
            return false;
        }
        let mut error = Sv::from("Diff file not found");
        if et.exists(file2, false) {
            let families = self.show_group.get_or_insert_with(|| "1".into()).clone();
            self.all_group.get_or_insert(true);
            et.set_option("Duplicates", 1);
            et.set_option("Sort", format!("Group{families}"));
            et.set_option("Verbose", 0);
            let mut et2 = ExifTool::new();
            et2.options = et.options.clone();
            (et2.cur_lang, et2.escape_proc) = (et.cur_lang, et.escape_proc);
            let mut tags = self.tags.clone();
            let info = image_info(&mut et2, Source::from(file2), &mut tags, &[]);
            error = info.get(&b"Error"[..]).cloned().unwrap_or_default();
            self.other_file = Some(Box::new(OtherFile { et: et2, tags }));
        }
        if error.truthy() {
            self.warn(cat!["Error: ", error.to_pstr(), " - ", file2, "\n"]);
            self.fail_file(et, file);
            return false;
        }
        true
    }

    /// Print the differences between the tags of two files.
    pub fn print_differences(&mut self, et: &mut ExifTool, text: &TextFile, file: &PStr, file2: &PStr, tags: &[PStr]) {
        let Some(mut other) = self.other_file.take() else { return };
        text.out.write(cat!["======== diff < ", file, " > ", file2, "\n"]);
        let mut diff = Diff {
            cmd: self,
            et,
            et2: &mut other.et,
            families: self.show_group.clone().unwrap_or_else(|| "1".into()),
            group: None,
            same: 0,
            lines: Vec::new(),
            group_tags: Vec::new(),
            done: HashSet::new(),
            done2: HashSet::new(),
        };
        let found = diff.compare(text, tags, other.tags.into());
        if !found {
            text.out.write("(no metadata differences)\n");
        }
        if let Some(name) = &text.name {
            text.out.flush();
            self.text_out.created.insert(name.clone());
            super::signals::set_temporary(super::signals::Temp::Text, None);
        }
        self.count.read += 1;
    }
}

impl Diff<'_> {
    /// Compare all tags. Returns true if there are any differences.
    fn compare(&mut self, text: &TextFile, tags: &[PStr], mut tags2: VecDeque<PStr>) -> bool {
        let mut found = false;
        let mut tags = tags.iter();
        loop {
            let tag = tags.next();
            let mut group = PStr::EMPTY;
            if let Some(tag) = tag {
                self.done.insert(tag.clone());
                group = self.et.get_group_spec(tag, &self.families);
            }
            // (the group could be empty for a tag that doesn't exist, and this will sort last)
            let mut tag2 = None;
            if !is_true(&group) {
                group = PStr::EMPTY;
                while let Some(t) = tags2.pop_front() {
                    if !self.done2.contains(&t) {
                        group = self.et2.get_group_spec(&t, &self.families);
                        tag2 = Some(t);
                        break;
                    }
                }
            }
            if self.group.as_ref() != Some(&group) {
                self.add_missing();
                found |= self.print_group(text);
                if !is_true(&group) {
                    return found;
                }
                self.group = Some(group.clone());
                self.same = 0;
                // build list of all tags in the new group of the diff file
                self.group_tags = tag2.into_iter().collect();
                for t in &tags2 {
                    if !self.done2.contains(t) && self.et2.get_group_spec(t, &self.families) == group {
                        self.group_tags.push(t.clone());
                    }
                }
            }
            if let Some(tag) = tag {
                self.compare_tag(tag);
            }
        }
    }

    /// Add outstanding tags from the other file not yet handled in the current group.
    fn add_missing(&mut self) {
        for tag in std::mem::take(&mut self.group_tags) {
            if self.done2.contains(&tag) {
                continue;
            }
            let val = self.et2.get_value(&tag, None);
            if val.is_undef() {
                continue;
            }
            let name = if self.cmd.format < 1 { self.et2.get_description(&tag) } else { get_tag_name(&tag) };
            let names = self.names(&name);
            self.add_line(">", &names, &val);
            self.done2.insert(tag);
        }
    }

    /// Print the differences of the current group. Returns true if there are any.
    fn print_group(&mut self, text: &TextFile) -> bool {
        let verbose = self.cmd.verbose();
        let same = self.same;
        let note = if verbose > 1 || (verbose != 0 && same != 0) {
            format!("  ({same} same tag{})", if same == 1 { "" } else { "s" })
        } else {
            String::new()
        };
        if let Some(group) = &self.group {
            if !self.cmd.group_for_all() {
                if !note.is_empty() || !self.lines.is_empty() {
                    text.out.write(cat!["---- ", group, " ----", note, "\n"]);
                }
            } else if !note.is_empty() {
                text.out.write(format!("   {:<13}{note}\n", group.to_text()));
            }
        }
        for line in &self.lines {
            text.out.write(line);
        }
        !std::mem::take(&mut self.lines).is_empty()
    }

    /// The names at the start of a line: "[Group]        Description         ".
    fn names(&self, desc: &[u8]) -> Vec<u8> {
        let align = self.cmd.format < 2;
        let mut names = Vec::new();
        if self.cmd.group_for_all() {
            names = cat!["[", self.group.as_deref().unwrap_or_default(), "]"];
            if align {
                names.resize(names.len().max(15), b' ');
            }
            names.push(b' ');
        }
        names.extend_from_slice(desc);
        if align {
            names.extend(std::iter::repeat_n(b' ', 32_usize.saturating_sub(self.cmd.text_width(desc))));
        }
        names
    }

    /// Add a line for a tag of the first ("<") or second (">") file.
    fn add_line(&mut self, file: &str, names: &[u8], val: &Sv) {
        let val = self.cmd.printable(self.et, val);
        self.lines.push(cat![file, " ", names, ": ", val, "\n"]);
    }

    /// Compare a tag with the tag of the same name and group in the other file.
    fn compare_tag(&mut self, tag: &PStr) {
        let val = self.et.get_value(tag, None);
        if val.is_undef() {
            return; // (just in case)
        }
        let name = get_tag_name(tag);
        let desc = if self.cmd.format < 1 { self.et.get_description(tag) } else { name.clone() };
        let (tag2, val2) = match self.find_match(&name, &val) {
            Match::Same(tag2) => {
                self.same += 1;
                self.done2.insert(tag2);
                return;
            }
            Match::Different(tag2, val2) => (Some(tag2), val2),
            Match::None(tag2) => (tag2, Sv::Undef),
        };
        let mut names = self.names(&desc);
        self.add_line("<", &names, &val);
        if val2.is_defined() {
            // print the names again only with -v3
            if self.cmd.verbose() < 3 {
                names = vec![b' '; self.cmd.text_width(&names)];
            }
            self.add_line(">", &names, &val2);
        }
        self.done2.extend(tag2);
    }

    /// Find the tag to compare with in the current group of the other file.
    fn find_match(&mut self, name: &PStr, val: &Sv) -> Match {
        let is_named = |t: &&PStr| t.strip_prefix(&name[..]).is_some_and(|r| r.is_empty() || r[0] == b' ');
        let candidates: Vec<PStr> = self.group_tags.iter().filter(is_named).cloned().collect();
        let mut duplicates: Option<Vec<PStr>> = None;
        let mut used: HashSet<PStr> = HashSet::new();
        let mut last = None;
        for tag2 in candidates {
            if self.done2.contains(&tag2) {
                continue;
            }
            last = Some(tag2.clone());
            let val2 = self.et2.get_value(&tag2, None);
            if val2.is_undef() {
                continue;
            }
            if is_equal(val, &val2, false) {
                return Match::Same(tag2);
            }
            // look ahead for upcoming duplicate tags in this group to see
            // if any would later match this value (and skip those for now)
            if duplicates.as_ref().is_none_or(Vec::is_empty) {
                duplicates = Some(self.upcoming(name));
            }
            let later = duplicates.iter().flatten().find(|d| {
                !used.contains(*d) && {
                    let v = self.et.get_value(*d, None);
                    v.is_defined() && is_equal(&v, &val2, false)
                }
            });
            match later {
                Some(d) => {
                    used.insert(d.clone()); // would match this upcoming tag
                    last = None;
                }
                None => return Match::Different(tag2, val2),
            }
        }
        Match::None(last)
    }

    /// Duplicates of a tag in the current group that will be compared later.
    fn upcoming(&self, name: &PStr) -> Vec<PStr> {
        let count = self.et.dupl_tag.get(name).copied().unwrap_or(0);
        if count == 0 {
            return Vec::new();
        }
        let keys = (0..=count).map(|i| if i == 0 { name.clone() } else { format!("{name} ({i})").into() });
        let mut keys: Vec<PStr> = keys
            .filter(|k| !self.done.contains(k) && Some(self.et.get_group_spec(k, &self.families)) == self.group)
            .collect();
        let order = |k: &PStr| self.et.file_order.get(k).copied().unwrap_or(0.0);
        keys.sort_by(|a, b| order(a).total_cmp(&order(b)));
        keys
    }
}

/// Result of looking for a tag in the other file.
enum Match {
    Same(PStr),
    Different(PStr, Sv),
    /// There is none, or only one without a value.
    None(Option<PStr>),
}
