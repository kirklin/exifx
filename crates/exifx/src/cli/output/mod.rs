// SPDX-License-Identifier: GPL-3.0-or-later
//! Printing the information of a file in one of the output formats.

mod csv;
mod json;
mod text;
mod value;
mod width;
mod width_tables;
mod xml;

pub use value::{convert_binary, is_equal, is_true};

use super::bytes::cat;
use super::files::TextFile;
use super::names::TagParts;
use super::signals::{set_temporary, Temp};
use super::state::{Binary, Command, Html, IdFormat};
use crate::engine::info::{get_tag_name, Info};
use crate::engine::out::Output;
use crate::engine::ExifTool;
use crate::pcat;
use crate::perl::num::to_uv;
use crate::perl::{PStr, Sv};
use rustc_hash::FxHashMap;
use std::collections::{HashMap, HashSet, VecDeque};

/// Prints the tags of one file.
struct Printer<'a> {
    cmd: &'a mut Command,
    et: &'a mut ExifTool,
    /// Name of the file, and the name given on the command line.
    file: &'a PStr,
    orig: &'a PStr,
    info: Info,
    /// Where to print. This is opened for each tag with `-W`.
    text: Option<TextFile>,
    /// `$lineCount`: number of tags printed.
    line_count: usize,
    /// `$lastGroup`: group of the previous tags if they are printed under a heading.
    last_group: PStr,
    /// `%noDups`: tags printed so far, for formats that don't allow duplicates.
    printed: HashSet<PStr>,
    /// `$noDups`
    no_duplicates: bool,
    /// `$line`: values of a file printed in one row.
    row: Option<PStr>,
    /// `%csvInfo`: values by lower case tag name.
    csv: HashMap<PStr, Option<PStr>>,
}

/// A tag to print.
struct Tag<'t> {
    key: &'t PStr,
    name: PStr,
    /// Position in the list of tags.
    index: usize,
    /// Group to print with the tag.
    group: Option<PStr>,
    /// Undefined only for a missing tag with CSV output.
    val: Sv,
    /// More values, if each item of a list is written to its own file.
    more: VecDeque<Sv>,
    /// `$isBinary`: the value is binary data.
    is_binary: bool,
}

/// `sprintf("0x%.4x", $id)`
fn hex_id(id: &[u8]) -> PStr {
    format!("0x{:04x}", to_uv(&PStr::from(id).into())).into()
}

/// The key of the tag that takes priority over a duplicate: "Make" for "Make (1)".
fn priority_key(key: &PStr) -> Option<PStr> {
    let i = key.iter().position(|&b| b == b'(')?;
    Some(key.slice(..if i > 0 && key[i - 1] == b' ' { i - 1 } else { i }))
}

impl Command {
    /// Print the information of a file. Returns the number of tags or lines.
    pub fn print_info(
        &mut self,
        et: &mut ExifTool,
        text: Option<&mut TextFile>,
        file: &PStr,
        orig: &PStr,
        info: Info,
        tags: Vec<PStr>,
    ) -> usize {
        // restore state of comma flag for this file if appending
        if let Some(t) = text.as_ref().filter(|t| t.append && self.text_out.overwrite & 0x02 != 0) {
            let name = t.name.clone().unwrap_or_default();
            self.comma = self.text_out.comma.get(&name).copied().unwrap_or(false);
        }
        if !self.print_format.is_empty() {
            let Some(t) = text else { return 0 };
            let n = self.print_with_format(et, &t.out, t.name.as_ref(), &tags);
            let errors = super::read::error_info(et);
            if self.print_errors(et, &errors, file) {
                self.efile(et, file, super::files::Outcome::Error);
            }
            return n;
        }
        if let Some(plot) = &mut self.plot {
            // add points from this file to the plot
            plot.doc_num = document_numbers(et, &info);
            plot.extract_embedded |= et.option("ExtractEmbedded").truthy();
            plot.add_points(&info, &tags);
            return 0;
        }
        if self.no_output {
            return 0;
        }
        let no_duplicates = self.json.is_some() || (self.xml && self.format > 0);
        let mut p = Printer {
            cmd: self,
            et,
            file,
            orig,
            info,
            text: text.map(|t| t.clone()),
            line_count: 0,
            last_group: PStr::EMPTY,
            printed: HashSet::new(),
            no_duplicates,
            row: None,
            csv: HashMap::new(),
        };
        p.start_file(&tags);
        for (index, key) in tags.iter().enumerate() {
            p.print_tag(index, key);
        }
        p.end_file();
        p.line_count
    }
}

/// Number of the main document that each tag comes from.
fn document_numbers(et: &ExifTool, info: &Info) -> FxHashMap<PStr, i64> {
    let doc = |key: &PStr| {
        let g3 = et.tag_extra.get(key)?.group(3)?;
        let digits = &g3[g3.iter().position(u8::is_ascii_digit)?..];
        Some((key.clone(), super::bytes::number(super::bytes::split_digits(digits).0)))
    };
    info.keys().filter_map(doc).collect()
}

impl Printer<'_> {
    fn print(&self, s: impl Output) {
        if let Some(t) = &self.text {
            t.out.write(s);
        }
    }

    fn start_file(&mut self, tags: &[PStr]) {
        let Some(text) = &self.text else { return };
        // print file header (only once)
        if !self.cmd.header.is_empty() {
            let t = &self.cmd.text_out;
            if !text.name.as_ref().is_some_and(|n| t.created.contains(n) || t.appended.contains(n)) {
                text.out.write(&self.cmd.header);
            }
            if t.format.is_none() {
                self.cmd.header.clear();
            }
        }
        if self.cmd.html != Html::No {
            self.print("<table>\n");
        } else if self.cmd.xml {
            self.start_xml(tags);
        } else if self.cmd.json.is_some() {
            self.start_json();
        }
    }

    fn end_file(&mut self) {
        if self.text.is_none() {
            return;
        }
        if self.cmd.html != Html::No {
            self.print("</table>\n");
        } else if self.cmd.xml {
            self.end_xml();
        } else if self.cmd.json.is_some() {
            self.end_json();
        } else if self.cmd.csv.is_some() {
            self.save_csv();
        } else if let Some(row) = self.row.take().filter(|_| self.cmd.tab_format && self.cmd.format > 1) {
            self.print(pcat![row, "\n"]);
        }
    }

    fn print_tag(&mut self, index: usize, key: &PStr) {
        let Some((val, more, is_binary)) = self.tag_value(key) else { return };
        let mut tag = Tag { key, name: get_tag_name(key), index, group: None, val, more, is_binary };
        if !self.find_group(&mut tag) {
            return;
        }
        self.line_count += 1; // we are printing something meaningful
        if !self.cmd.is_tag_output() {
            self.print_value(&tag);
            return;
        }
        while self.open_tag_file(&tag) {
            self.print_value(&tag);
            self.close_tag_file(&tag);
            // loop over values of List tag
            match tag.more.pop_front() {
                Some(v) => tag.val = v,
                None => break,
            }
        }
    }

    /// Print the value in one of the formats.
    fn print_value(&mut self, tag: &Tag<'_>) {
        if self.cmd.is_raw_binary() {
            self.print(tag.val.to_pstr());
            if let Some(term) = &self.cmd.bin_term {
                self.print(term);
            }
        } else if self.cmd.csv.is_some() {
            self.add_csv_value(tag);
        } else if self.cmd.xml || self.cmd.json.is_some() {
            if self.cmd.format <= 0 {
                // (this saves the description in the definition of the tag even if it isn't
                // printed, and QuickTime makes other definitions from it)
                self.et.get_description(tag.key);
            }
            if self.cmd.xml {
                self.print_xml(tag);
            } else {
                self.print_json(tag);
            }
        } else {
            self.print_text(tag);
        }
    }

    /// The value to print, more values if they are written to separate files, and whether it is
    /// binary data. `None` if this tag isn't printed.
    fn tag_value(&mut self, key: &PStr) -> Option<(Sv, VecDeque<Sv>, bool)> {
        let mut val = self.info.get(key).cloned().unwrap_or_default();
        let mut more = VecDeque::new();
        let is_binary = val.is_scalar_ref() && self.cmd.binary != Binary::Off;
        if val.is_ref() {
            if self.cmd.binary == Binary::Encoded && self.is_unwanted_block(key) {
                return None;
            }
            val = convert_binary(self.cmd, &val)?;
            if self.cmd.structured && val.is_ref() {
                // serialize structure if necessary
                if !self.cmd.xml && self.cmd.json.is_none() {
                    val = crate::formats::xmp_struct::serialize_struct(self.et, &val).into();
                }
            } else if let Some(list) = val.as_list().map(|l| l.clone()) {
                if let Some(item) = self.cmd.list_item {
                    // take only the specified item
                    let i = if item < 0 { item + list.len() as i64 } else { item };
                    val = usize::try_from(i).ok().and_then(|i| list.get(i)).cloned().unwrap_or_default();
                } else if self.cmd.is_raw_binary() {
                    // join arrays of simple values (with newlines for binary output)
                    if self.cmd.is_tag_output() {
                        more = list.into();
                        val = more.pop_front().unwrap_or_default();
                    } else {
                        let sep = self.cmd.bin_sep.clone().unwrap_or_else(|| "\n".into());
                        val = Sv::join(sep, &list).into();
                    }
                } else if self.cmd.join_lists {
                    val = Sv::join(&self.cmd.list_sep, &list).into();
                }
            }
        }
        if val.is_undef() {
            // ignore tags that weren't found unless necessary
            if self.cmd.is_raw_binary() {
                return None;
            }
            match &self.cmd.force_print {
                Some(missing) => val = missing.into(), // forced to print all tag values
                None if self.cmd.csv.is_none() => return None,
                None => {}
            }
        }
        Some((val, more, is_binary))
    }

    /// Avoid extracting unsafe binary tags (eg. data blocks) with -b and -X, -j or -php, unless
    /// they were requested.
    fn is_unwanted_block(&self, key: &PStr) -> bool {
        let name = key.split(|&b| b == b' ').next().unwrap_or_default().to_ascii_lowercase();
        self.et.tag_info.get(key).is_some_and(|t| t.protected() != 0)
            && !self.et.req_tag_lookup.contains(&name[..])
            && self.et.options.request_all.to_int() <= 2
    }

    /// Set the group to print with the tag, or print it as a heading. Returns false if the tag
    /// should not be printed because it is a duplicate.
    fn find_group(&mut self, tag: &mut Tag<'_>) -> bool {
        // (note that the tag key may look like "TAG #(1)" when the "#" feature is used)
        let priority = priority_key(tag.key).filter(|k| self.no_duplicates && self.info.contains_key(k));
        let Some(families) = self.cmd.show_group.clone() else {
            // don't allow duplicates, but avoid suppressing the priority tag
            return priority.is_none();
        };
        let mut group = self.et.group_name(tag.key, &families);
        // look ahead to see if this tag may suppress a priority tag in
        // the same group, and if so suppress this tag instead
        if priority.is_some_and(|k| self.et.group_name(&k, &families) == group) {
            return false;
        }
        let for_all = self.cmd.group_for_all();
        if !group.as_deref().is_some_and(is_true) && (self.cmd.xml || self.cmd.json.is_some() || self.cmd.csv.is_some()) {
            if !families.split(':').any(|f| f == "4") {
                group = Some("Unknown".into());
            } else if self.cmd.json.is_some() && !for_all {
                group = Some("Copy0".into());
            }
        }
        if self.text.is_some() && !for_all && self.cmd.csv.is_none() {
            let group = group.unwrap_or_default();
            if self.last_group != group {
                self.print_group(&group);
                self.last_group = group;
            }
        } else {
            tag.group = group;
        }
        true
    }

    /// Print a group as a heading.
    fn print_group(&mut self, group: &PStr) {
        if self.cmd.html != Html::No {
            self.print_html_group(group);
        } else if self.cmd.json.is_some() {
            self.start_json_group(group);
        } else {
            self.print(pcat!["---- ", group, " ----\n"]);
        }
    }

    /// Open the output file for a tag. Returns false if it isn't written.
    fn open_tag_file(&mut self, tag: &Tag<'_>) -> bool {
        // determine suggested extension for output file
        let ext = self.cmd.suggested_extension(self.et, &tag.val.to_pstr(), &tag.name);
        let wanted = &self.cmd.text_out.ext;
        if !wanted.is_empty() && !wanted.get(&ext).or_else(|| wanted.get(&b"*"[..])).copied().unwrap_or(false) {
            if self.cmd.verbose() > 1 {
                self.cmd.say(cat!["Not writing ", ext, " output file for ", tag.name, "\n"]);
            }
            return false;
        }
        let mut original = self.et.get_value("OriginalRawFileName", None);
        if !original.truthy() {
            original = self.et.get_value("OriginalFileName", None);
        }
        let groups = self.et.get_all_groups_of(tag.key, false);
        let parts = TagParts { tag: tag.name.clone(), groups, ext, original: original.to_pstr() };
        self.text = self.cmd.open_output_file(self.et, self.orig, &parts);
        match &self.text {
            Some(t) if !t.append => set_temporary(Temp::Text, t.name.clone()),
            Some(_) => {}
            None => self.cmd.count.bad += 1,
        }
        self.text.is_some()
    }

    fn close_tag_file(&mut self, tag: &Tag<'_>) {
        let Some(text) = self.text.take() else { return };
        self.cmd.count_text_file(&text);
        if text.name.is_some() {
            text.out.flush();
        }
        set_temporary(Temp::Text, None);
        if self.cmd.verbose() != 0 {
            self.cmd.say(cat!["Wrote ", tag.name, " to ", text.name.unwrap_or_default(), "\n"]);
        }
    }

    /// ID and language code of a tag. A numeric ID is converted to hexadecimal if necessary, and
    /// other IDs are converted by a function.
    fn tag_id(&self, key: &PStr, other: impl FnOnce(PStr) -> PStr) -> (PStr, Option<PStr>) {
        let (id, lang) = self.et.get_tag_id(key);
        let id = id.map(|id| id.to_pstr()).unwrap_or_default();
        let id = if id.is_empty() || !id.iter().all(u8::is_ascii_digit) {
            other(id)
        } else if self.cmd.show_id == Some(IdFormat::Hex) {
            hex_id(&id)
        } else {
            id
        };
        (id, lang.filter(|l| is_true(l)))
    }
}
