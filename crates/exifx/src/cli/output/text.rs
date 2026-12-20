// SPDX-License-Identifier: GPL-3.0-or-later
//! Text output in all its variants, and HTML tables.

use super::{Printer, Tag};
use crate::cli::bytes::{cat, split_digits};
use crate::cli::state::{Html, IdFormat};
use crate::perl::{wide, PStr};

impl Printer<'_> {
    /// Tag ID for text output: "-" if it isn't a number.
    fn text_id(&self, key: &PStr) -> PStr {
        let (id, _) = self.tag_id(key, |id| {
            // /^(\d+)(\.\d+)?$/
            let (int, rest) = split_digits(&id);
            let is_number = !int.is_empty()
                && rest.strip_prefix(b".").is_some_and(|d| !d.is_empty() && d.iter().all(u8::is_ascii_digit));
            match (is_number, self.cmd.show_id) {
                (true, Some(IdFormat::Hex)) => super::hex_id(int),
                (true, _) => id.clone(),
                _ => "-".into(),
            }
        });
        id
    }

    /// Print a tag in a line of text, or as a row of an HTML table.
    pub(super) fn print_text(&mut self, tag: &Tag<'_>) {
        // get description if we need it (use tag name if a short format is used)
        let format = self.cmd.format;
        let desc = if format > 0 { tag.name.clone() } else { self.et.get_description(tag.key) };
        let id = self.cmd.show_id.map(|_| self.text_id(tag.key));
        let val = self.cmd.one_line(&tag.val.to_pstr());
        let group = tag.group.as_ref();
        if self.cmd.html != Html::No {
            let cell = |s: &PStr| cat!["<td>", s, "</td>"];
            let desc = (format <= 1).then_some(&desc);
            let cells: Vec<Vec<u8>> = [group, id.as_ref(), desc, Some(&val)].into_iter().flatten().map(cell).collect();
            self.print(cat!["<tr>", cells.concat(), "</tr>\n"]);
            return;
        }
        // the group and ID come first in most formats
        let start = |before: &str, after: &str| {
            let mut s = Vec::new();
            if let Some(g) = group {
                s = cat![before, g, after];
            }
            if let Some(id) = &id {
                s.extend_from_slice(id);
                s.push(b' ');
            }
            s
        };
        let line = if self.cmd.tab_format {
            let names = [group, id.as_ref()].into_iter().flatten();
            let names: Vec<u8> = names.flat_map(|s| cat![s, "\t"]).collect();
            if format <= 1 {
                cat![names, desc, "\t", val, "\n"]
            } else {
                // all values of a file are printed in one row at the end
                // (but the groups and IDs are printed immediately)
                self.row = Some(match self.row.take() {
                    Some(row) => wide::concat(&[row, "\t".into(), val]),
                    None => val,
                });
                names
            }
        } else if format < 0 {
            cat![start("[", "] "), desc, "\n      ", val, "\n"]
        } else if format <= 1 {
            self.aligned_line(group, id.as_ref(), &desc, &val)
        } else if format == 2 {
            cat![start("[", "] "), tag.name, ": ", val, "\n"]
        } else if self.cmd.arg_format {
            let suffix = if tag.key.contains(&b'#') { "#" } else { "" };
            let group = group.map(|g| cat![g, ":"]).unwrap_or_default();
            cat!["-", group, tag.name, suffix, "=", val, "\n"]
        } else {
            cat![start("", " "), val, "\n"]
        };
        self.print(line);
    }

    /// The default format: columns are aligned as far as possible.
    fn aligned_line(&self, group: Option<&PStr>, id: Option<&PStr>, desc: &PStr, val: &PStr) -> Vec<u8> {
        let mut line = Vec::new();
        let mut width = 0_usize; // width of the columns so far, without what is too long
        if let Some(g) = group {
            line = pad(cat!["[", g, "]"], 15);
            line.push(b' ');
            width = 16;
        }
        if let Some(id) = id {
            let id_width = if self.cmd.show_id == Some(IdFormat::Decimal) { 5 } else { 6 };
            width += id_width + 1;
            // (this column is narrower if the group was too long)
            let id_width = width.saturating_sub(line.len() + 1).max(1);
            line.extend(std::iter::repeat_n(b' ', id_width.saturating_sub(id.len())));
            line.extend_from_slice(id);
            line.push(b' ');
        }
        let desc_width = (32 + width).saturating_sub(line.len() + self.cmd.text_width(desc));
        cat![line, desc, " ".repeat(desc_width), ": ", val, "\n"]
    }

    /// Print the name of a group in the HTML table.
    pub(super) fn print_html_group(&self, group: &PStr) {
        let columns = 1 + i64::from((0..=1).contains(&self.cmd.format)) + i64::from(self.cmd.show_id.is_some());
        self.print(cat!["<tr><td colspan=", columns.to_string(), " bgcolor='#dddddd'>", group, "</td></tr>\n"]);
    }
}

/// Add spaces up to a width.
fn pad(mut s: Vec<u8>, width: usize) -> Vec<u8> {
    s.resize(s.len().max(width), b' ');
    s
}
