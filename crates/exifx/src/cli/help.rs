// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything the program tells about itself: usage, version, and lists of tags, groups, file
//! types and options.

use super::args::Parser;
use super::bytes::cat;
use super::state::Command;
use crate::data::Node;
use crate::engine::out::OutFile;
use crate::engine::{filetype, lists, shortcuts, ExifTool};
use crate::formats::html::escape_html;
use crate::formats::tag_info_xml;
use crate::pdata;
use crate::perl::PStr;

/// Text that is shown if there is nothing to do.
const USAGE: &str = include_str!("usage.txt");

/// Longest line of a list, without the space at the start of each name.
const LINE_LENGTH: usize = 77;

/// Print a summary of all options.
pub fn print_usage() {
    OutFile::stdout().write(USAGE);
}

/// `-api` without an option
pub fn print_api_options() {
    let out = OutFile::stdout();
    out.write("Available API Options:\n");
    for opt in pdata!("@ExifTool.pm/availableOptions").items() {
        let field = |i: usize| opt.at(i).map(Node::to_pstr).unwrap_or_default();
        // (undocumented options have a flag)
        if matches!(&field(3)[..], b"" | b"0") {
            out.write(format!("  {:<17} - {}\n", field(0).to_text(), field(2).to_text()));
        }
    }
}

/// `-charset` without a character set
pub fn print_charsets(cmd: &Command) {
    let mut names: Vec<PStr> = pdata!("Image::ExifTool::charsetName").iter().map(|(_, n)| n.to_pstr()).collect();
    names.sort();
    names.dedup();
    cmd.print_list("Available character sets", &names);
}

/// List of the languages that tag names and values can be translated to.
pub fn languages(cmd: &Command, et: &mut ExifTool) -> PStr {
    let mut text = Vec::new();
    if cmd.quiet == 0 {
        text.extend_from_slice(b"Available languages:\n");
    }
    let names = pdata!("Image::ExifTool::langName");
    for lang in pdata!("@Image::ExifTool::langs").items().map(Node::to_pstr) {
        text.extend(cat!["  ", lang, " - ", names.lookup(&lang).map(Node::to_pstr).unwrap_or_default(), "\n"]);
    }
    // display dashes instead of underlines in language codes
    let mut text: PStr = text.iter().map(|&b| if b == b'_' { b'-' } else { b }).collect::<Vec<_>>().into();
    if cmd.escape_html {
        text = escape_html(&text);
    }
    et.decode(&text, "UTF8")
}

impl Parser<'_> {
    /// `-list`, `-listw` and `-listx`: list tags, or only those of one group.
    pub fn print_tags(&mut self, option: &str, group: Option<&PStr>) {
        if option == "listx" {
            return self.print_tags_xml(group);
        }
        let group_name = group.map_or(Vec::new(), |g| cat![" ", g]);
        let group = group.map(|g| &g[..]);
        if option == "listw" {
            return self.cmd.print_list(cat!["Writable", group_name, " tags"], &lists::get_writable_tags(group));
        }
        self.cmd.print_list(cat!["Available", group_name, " tags"], &lists::get_all_tags(group));
        // also print shortcuts if listing all tags
        if group.is_none() {
            let names = shortcuts::names();
            if !names.is_empty() {
                self.cmd.print_list("Command-line shortcuts", &names);
            }
        }
    }

    /// `-listx`: tags with their translations in XML format.
    fn print_tags_xml(&mut self, group: Option<&PStr>) {
        let contents = tag_info_xml::Contents {
            flags: self.cmd.force_print.is_some(),
            no_desc: self.cmd.format > 0,
            lang: self.cmd.lang.clone(),
        };
        tag_info_xml::write(None, group, &contents);
    }

    /// The options for other lists: `-listf`, `-listg1`...
    pub fn list_other(&mut self, option: &str, num: i64) {
        let cmd = &*self.cmd;
        match option {
            "listwf" => {
                let writable = |t: &PStr| filetype::can_write(t) == Some(true);
                let types: Vec<PStr> = filetype::supported_extensions(false).into_iter().filter(writable).collect();
                cmd.print_list("Writable file extensions", &types);
            }
            "listf" => cmd.print_list("Supported file extensions", &filetype::supported_extensions(false)),
            "listr" => cmd.print_list("Recognized file extensions", &filetype::supported_extensions(true)),
            "listd" => cmd.print_list("Deletable groups", &lists::get_delete_groups()),
            "listgeo" => self.list_cities(),
            _ => {
                let groups = lists::get_all_groups(num);
                cmd.print_list(format!("Groups in family {num}"), &groups);
            }
        }
    }

    /// `-listgeo`: the geolocation database in CSV format.
    fn list_cities(&mut self) {
        // TODO(port)
    }

    /// `-ver`, with details if the verbose option was used
    pub fn print_version(&self) {
        let out = OutFile::stdout();
        let version = crate::EXIFTOOL_VERSION;
        let verbose = self.cmd.verbose();
        if verbose == 0 {
            out.write(format!("{version}\n"));
            return;
        }
        out.write(format!("ExifTool version {version}\n"));
        out.write(format!("exifx version {}\n", env!("CARGO_PKG_VERSION")));
        out.write(format!("Platform: {}\n", crate::perl::OS_NAME));
        if verbose > 8 {
            let show = |label: &str, path: std::io::Result<std::path::PathBuf>| {
                if let Ok(path) = path {
                    out.write(cat![format!("{label:<13}"), crate::engine::files::path_bytes(&path), "\n"]);
                }
            };
            show("Current Dir:", std::env::current_dir());
            show("Exe Name:", std::env::current_exe());
        }
    }
}

impl Command {
    /// Print a list of tags or other names.
    ///
    /// @perl main::PrintTagList
    pub fn print_list(&self, title: impl AsRef<[u8]>, names: &[PStr]) {
        let title = title.as_ref();
        let mut out: Vec<u8> = Vec::new();
        if self.quiet == 0 {
            out.extend(cat![title, ":\n"]);
        }
        if (self.format < 0 || self.verbose() != 0) && title.ends_with(b"file extensions") && !names.is_empty() {
            for name in names {
                let desc = filetype::get_file_description(name);
                out.extend(cat![format!("  {:<11} ", name.to_text()), desc, "\n"]);
            }
            OutFile::stdout().write(out);
            return;
        }
        let indent = if self.quiet != 0 { "" } else { "  " };
        let (mut len, mut pad) = (0, indent);
        for name in names {
            if len + name.len() > LINE_LENGTH {
                out.push(b'\n');
                (len, pad) = (0, indent);
            }
            out.extend(cat![pad, name]);
            len += name.len() + 1;
            pad = " ";
        }
        if names.is_empty() {
            out.extend(cat![pad, "[empty list]"]);
        }
        out.push(b'\n');
        OutFile::stdout().write(out);
    }
}
