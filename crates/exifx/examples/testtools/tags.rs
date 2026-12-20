// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists all tags that are found in a file, in the form that tools/testing/dump.pl uses for
//! ExifTool. The integration test `images` includes this module as well.

use super::value::{checksum, esc, out as out_value};
use exifx::engine::out::OutFile;
use exifx::engine::value::ValueType;
use exifx::{ExifTool, PStr, Sv};

/// Lines of verbose output with a common checksum.
const LINES: usize = 50;

/// A tag. All values are in the text form of [`super::value`].
pub struct Tag {
    pub key: String,
    pub table: String,
    pub id: String,
    pub value: String,
    /// Value after print conversion, or "=" if it is the same
    pub print: String,
    /// Groups of all families, separated by colons
    pub groups: String,
}

/// What was found in a file.
pub enum Found {
    Tags(Vec<Tag>),
    /// Number of lines of the verbose output, and a checksum for each block of lines
    Verbose(usize, Vec<String>),
}

/// Read a file. The options are given as "NAME=VALUE,NAME=VALUE".
pub fn read(file: &str, options: &str) -> Found {
    let mut et = ExifTool::new();
    for (key, value) in options.split(',').filter_map(|o| o.split_once('=')) {
        et.set_option(key, value);
    }
    let verbose = et.option("Verbose").truthy() || et.option("HtmlDump").truthy();
    let out = OutFile::mem();
    if verbose {
        et.options.text_out = out.clone();
    }
    et.extract_file(file, &[]);
    if verbose {
        let text = out.take();
        let lines: Vec<&[u8]> = text.split(|&c| c == b'\n').filter(|l| !is_variable(l)).collect();
        return Found::Verbose(lines.len(), lines.chunks(LINES).map(|c| checksum(&c.join(&b'\n'))).collect());
    }
    let keys = et.all_keys();
    let mut tags: Vec<Tag> = keys.iter().filter_map(|k| describe(&mut et, k)).collect();
    // (conversions may have added warnings)
    for key in et.all_keys().iter().filter(|k| !keys.contains(k)) {
        tags.extend(describe(&mut et, key));
    }
    Found::Tags(tags)
}

/// Is this a line of the verbose output that depends on the file system or the version?
fn is_variable(line: &[u8]) -> bool {
    let Some(name) = line.strip_prefix(b"  ").and_then(|l| l.split(|&c| c == b' ').next()) else { return false };
    let names: [&[u8]; 8] = [
        b"ExifToolVersion", b"FileName", b"Directory", b"FileModifyDate", b"FileAccessDate", b"FileCreateDate",
        b"FileInodeChangeDate", b"FilePermissions",
    ];
    names.contains(&name)
}

/// Get everything about a tag, or `None` for those that depend on the file system or the
/// version.
fn describe(et: &mut ExifTool, key: &PStr) -> Option<Tag> {
    let mut groups = et.get_all_groups_of(key, false);
    if groups.get(1).is_some_and(|g| *g == "System") || *key == "ExifToolVersion" {
        return None;
    }
    let both = et.get_value(key, Some(ValueType::Both));
    let get = |i: usize| both.at(i).defined().map_or("-".into(), |v: Sv| out_value(&v));
    let (value, print) = (get(0), get(1));
    let (id, _) = et.get_tag_id(key);
    let table = et.get_table_name(key).to_string().trim_start_matches("Image::ExifTool::").to_string();
    // (the number of the copy only shows how many messages came before)
    let name = key.split(|&c| c == b' ').next().unwrap_or_default();
    if table == "Extra" && (name == b"Warning" || name == b"Error") {
        if let Some(copy) = groups.get_mut(4) {
            *copy = PStr::EMPTY;
        }
    }
    Some(Tag {
        key: hide_address(esc(key)),
        table,
        id: id.map_or(String::new(), |i| hide_address(esc(&i.to_pstr()))),
        print: if print == value { "=".into() } else { print },
        value,
        groups: hide_address(groups.iter().map(|g| esc(g)).collect::<Vec<_>>().join(":")),
    })
}

/// Binary data as the key of a CBOR map gives a tag with an address in its name.
fn hide_address(mut text: String) -> String {
    let Some(at) = text.find("SCALAR").map(|p| p + "SCALAR".len()) else { return text };
    let rest = &text[at..];
    let hex = rest.trim_start_matches('(').trim_start_matches("28");
    if let Some(digits) = hex.strip_prefix("0x") {
        let end = digits.trim_start_matches(|c: char| c.is_ascii_hexdigit()).trim_start_matches(')');
        text.replace_range(at..text.len() - end.len(), "");
    }
    text
}
