// SPDX-License-Identifier: GPL-3.0-or-later
//! CSV output: values are collected while reading, and printed when all files were read.

use super::{is_true, Printer, Tag};
use crate::cli::bytes::{cat, find, is_space, replace, strip_prefix_nocase};
use crate::cli::state::{Command, Html};
use crate::engine::charset::is_utf8;
use crate::engine::out::OutFile;
use crate::formats::xmp::encode_base64;
use crate::perl::{wide, PStr, Sv};
use std::collections::hash_map::Entry;

impl Printer<'_> {
    /// Save the value of a tag.
    pub(super) fn add_csv_value(&mut self, tag: &Tag<'_>) {
        let suffix = if tag.key.contains(&b'#') { "#" } else { "" }; // add ValueConv suffix if used
        let name = cat![tag.name, suffix];
        let group = tag.group.as_ref().filter(|g| is_true(g));
        let full: PStr = match group {
            Some(g) => cat![g, ":", name].into(),
            None => name.clone().into(),
        };
        // (tag-name case may be different if some tags don't exist
        // in a file, so all logic must use lower-case tag names)
        let lc: PStr = full.to_ascii_lowercase().into();
        let val = tag.val.clone().defined().map(|v| v.to_pstr());
        let is_found = self.info.get(tag.key).is_some_and(Sv::is_defined);
        // override existing entry only if top priority
        if self.csv.get(&lc).is_some_and(Option::is_some) && tag.key.contains(&b'(') {
            return;
        }
        self.csv.insert(lc.clone(), val.clone());
        let csv = &mut self.cmd.csv_out;
        if let Entry::Occupied(mut e) = csv.tags.entry(lc.clone()) {
            // overwrite with actual extracted tag name
            // (note: can't check if there is a value here because -f may be used)
            if is_found {
                e.insert(full);
            }
            return;
        }
        // must check for "Unknown" group (for tags that don't exist)
        if let (Some(group), Some(old)) = (group, csv.order.get(tag.index).cloned()) {
            let start = old.len().saturating_sub(name.len() + 1);
            let old_name = strip_prefix_nocase(&old[start..], ":");
            if old.len() > name.len() && old_name.is_some_and(|n| n.eq_ignore_ascii_case(&name)) {
                if *group == "Unknown" {
                    return; // nothing more to do if we don't know tag group
                }
                if old[..start] == *b"unknown" {
                    // replace unknown entry in CSV tag lookup and list
                    csv.tags.remove(&old);
                    csv.tags.insert(lc.clone(), if val.is_some() { full } else { PStr::EMPTY });
                    csv.order[tag.index] = lc;
                    return;
                }
            }
        }
        // (don't save unextracted tag name unless -f was used)
        csv.tags.insert(lc.clone(), if val.is_some() { full } else { PStr::EMPTY });
        // (there are no files in the list if another format is chosen, too)
        let is_other = self.cmd.html != Html::No || self.cmd.xml || self.cmd.json.is_some();
        if csv.files.is_empty() && !is_other {
            csv.order.push(lc); // save order of tags for first file
        } else {
            csv.order.clear();
        }
    }

    /// Save the values of this file.
    pub(super) fn save_csv(&mut self) {
        let name = self.cmd.convert_file_name(self.et, self.file);
        self.cmd.csv_out.values.insert(name.clone(), std::mem::take(&mut self.csv));
        self.cmd.csv_out.files.push(name);
    }
}

impl Command {
    /// Format a value for a CSV file.
    ///
    /// @perl main::FormatCSV
    fn format_csv(&self, text: &PStr) -> PStr {
        let mut val = text.to_vec();
        let mut outer_space = wide::is_wide(text) && wide::has_outer_space(text);
        // check for valid encoding if the Charset option was used
        if let Some(charset) = &self.charset {
            let is_text =
                !wide::is_wide(text) && val.iter().all(|b| matches!(b, 9 | 10 | 13 | 0x20..=0x7e | 0x80..));
            if !is_text || (*charset == "UTF8" && !wide::all(text, |s| is_utf8(s, false) >= 0)) {
                val = cat!["base64:", encode_base64(&wide::low_bytes(text), true)];
                outer_space = false;
            }
        }
        // currently, there is a chance that the value may contain NULL characters unless
        // the -b option is used to encode as Base64.  It is unclear whether or not this
        // is valid CSV, but some readers may not like it.
        let at_edge = |b: Option<&u8>| b.is_some_and(|b| is_space(*b));
        let must_quote = val.contains(&b'"')
            || outer_space
            || at_edge(val.first())
            || at_edge(val.last())
            || val.iter().any(|b| b"\r\n".contains(b))
            || self.csv_out.delim.is_empty()
            || find(&val, &self.csv_out.delim).is_some();
        let val = if must_quote { cat!["\"", replace(&val, b"\"", b"\"\""), "\""] } else { val };
        wide::changed(text, val)
    }

    /// Print the information of all files.
    ///
    /// @perl main::PrintCSV
    pub fn print_csv(&mut self, out: &OutFile) {
        let csv = &self.csv_out;
        let mut order = csv.order.clone();
        if order.is_empty() {
            order = csv.tags.keys().cloned().collect();
            order.sort();
        }
        // make a list of tags actually found
        order.retain(|t| csv.tags.get(t).is_some_and(|name| is_true(name)));
        let names = order.iter().map(|t| self.format_csv(&csv.tags[t]));
        let row: Vec<PStr> = std::iter::once("SourceFile".into()).chain(names).collect();
        let print = |row: &[PStr]| {
            out.write(wide::concat(&[wide::join(&csv.delim, row), "\n".into()]));
        };
        print(&row);
        let missing = self.force_print.clone().unwrap_or_default();
        for file in &csv.files {
            let mut row = vec![self.format_csv(file)]; // start with full file name
            let values = csv.values.get(file);
            row.extend(order.iter().map(|t| match values.and_then(|v| v.get(t)) {
                Some(Some(val)) => self.format_csv(val),
                _ => missing.clone(),
            }));
            print(&row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        // (results of the Perl function)
        let mut cmd = Command::default();
        let f = |cmd: &Command, s: &str| cmd.format_csv(&s.into()).to_text().into_owned();
        assert_eq!(f(&cmd, "a b"), "a b");
        assert_eq!(f(&cmd, "a,b"), "\"a,b\"");
        assert_eq!(f(&cmd, "say \"x\""), "\"say \"\"x\"\"\"");
        assert_eq!(f(&cmd, "a "), "\"a \"");
        assert_eq!(f(&cmd, "a\nb"), "\"a\nb\"");
        assert_eq!(f(&cmd, ""), "");
        assert_eq!(f(&cmd, "a\x01"), "a\x01");
        cmd.charset = Some("UTF8".into());
        assert_eq!(f(&cmd, "a\x01"), "base64:YQE=");
        cmd.csv_out.delim = "\t".into();
        assert_eq!(f(&cmd, "a,b"), "a,b");
    }
}
