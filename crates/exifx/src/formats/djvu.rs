// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `DjVu.pm`: annotations and metadata of DjVu documents. (The files are recognized
//! and their chunks are read by the AIFF module.)

use super::bzz;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, Table};
use crate::engine::verbose::DumpOpts;
use crate::engine::ExifTool;
use crate::perl::{tr, PStr, Sv};
use crate::{rx, taginfo};

crate::subs! { "Image::ExifTool::DjVu" =>
    Process ProcessAnt = process_ant;
    Process ProcessMeta = process_meta;
    Process ProcessBZZ = process_bzz;
}

/// Parse DjVu annotation "s-expression" syntax: lists in parentheses, quoted strings and
/// names. A list without items is left out. `None` if there are no items at all.
///
/// Notes: The DjVu annotation syntax is not well documented, so a number of assumptions are
/// made here! It requires that every single token be parsed in order to properly scan
/// through the items.
///
/// @perl Image::ExifTool::DjVu::ParseAnt
fn parse_ant(data: &[u8]) -> Option<Vec<Sv>> {
    // lists that aren't complete yet
    let mut open: Vec<Vec<Sv>> = vec![Vec::new()];
    let mut pos = 0;
    // find the next non-space character
    while let Some(n) = data.get(pos..).and_then(|d| d.iter().position(|b| !is_space(*b))) {
        pos += n + 1;
        match data[pos - 1] {
            b'(' => open.push(Vec::new()),
            b')' => {
                // (the end of the outermost list ends the annotations)
                if open.len() < 2 {
                    break;
                }
                close_list(&mut open);
            }
            b'"' => {
                let Some((text, end)) = parse_string(data, pos) else { break };
                pos = end;
                if let Some(list) = open.last_mut() {
                    list.push(Sv::Str(text));
                }
            }
            _ => {
                // allow anything in a name but whitespace, braces and double quotes
                // (this is one of those assumptions mentioned above)
                let start = pos - 1;
                let is_end = |b: &u8| is_space(*b) || matches!(b, b'(' | b')' | b'"');
                pos = data[start..].iter().position(is_end).map_or(data.len(), |n| start + n);
                if let Some(list) = open.last_mut() {
                    list.push(data[start..pos].into());
                }
            }
        }
    }
    while open.len() > 1 {
        close_list(&mut open);
    }
    open.pop().filter(|l| !l.is_empty())
}

/// `\s`
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t'..=b'\r')
}

/// Add the innermost open list to the one that contains it. The contents of deeply nested
/// lists aren't used, and are dropped to limit the depth of the structure.
fn close_list(open: &mut Vec<Vec<Sv>>) {
    let deep = open.len() > 8;
    if let (Some(list), Some(parent)) = (open.pop(), open.last_mut()) {
        if !list.is_empty() {
            parent.push(Sv::list(if deep { Vec::new() } else { list }));
        }
    }
}

/// Parse a quoted string starting after the quotation mark. Returns the text and the
/// position after it.
fn parse_string(data: &[u8], mut pos: usize) -> Option<(PStr, usize)> {
    let mut text: Vec<u8> = Vec::new();
    loop {
        // get string up to the next quotation mark
        let n = data.get(pos..)?.iter().position(|&b| b == b'"')?;
        text.extend_from_slice(&data[pos..pos + n]);
        pos += n + 1;
        // we're good unless quote was escaped by odd number of backslashes
        let end = text.strip_suffix(b"\n").unwrap_or(&text);
        if end.iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 0 {
            break;
        }
        text.push(b'"'); // quote is part of the string
    }
    // convert C escape sequences, allowed in quoted text
    // (note: this only converts a few of them!)
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.iter();
    while let Some(&b) = bytes.next() {
        match (b, bytes.as_slice().first()) {
            (b'\\', Some(&c)) => {
                bytes.next();
                match c {
                    b'a' => out.push(7),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'"' | b'\\' => out.push(c),
                    _ => out.extend_from_slice(&[b'\\', c]),
                }
            }
            _ => out.push(b),
        }
    }
    Some((out.into(), pos))
}

/// Process DjVu annotation chunk (ANTa or decoded ANTz).
///
/// @perl Image::ExifTool::DjVu::ProcessAnt
fn process_ant(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let data = dir.data();
    // quick pre-scan to check for metadata or XMP
    if !rx!(r#"\(\s*(metadata|xmp)[\s("]"#; "s").is_match(&data) {
        return 1;
    }
    // parse annotations into a tree structure
    let Some(items) = parse_ant(&data) else { return 0 };
    // process annotations individually
    for item in &items {
        let Some(item) = item.as_list().filter(|l| l.len() >= 2) else { continue };
        let tag = &item[0];
        if tag.is_ref() || !table.contains(tag) {
            continue;
        }
        if tag.str_eq("metadata") {
            et.handle_tag(table, tag, Sv::list(item[1..].to_vec()));
        } else if !item[1].is_ref() {
            // (only process simple values)
            et.handle_tag(table, tag, item[1].clone());
        }
    }
    1
}

/// Process DjVu metadata: a list of parsed entries.
///
/// @perl Image::ExifTool::DjVu::ProcessMeta
fn process_meta(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let list = dir.get("DataRef");
    let Some(items) = list.as_list() else { return 0 };
    et.verbose_dir("Metadata", Some(items.len() as i64), None);
    let mut err = false;
    for item in items.iter() {
        // make sure item is a simple tag/value pair
        let pair = item.as_list().filter(|l| l.len() >= 2 && !l[0].is_ref() && !l[1].is_ref());
        let Some((tag, val)) = pair.map(|l| (l[0].to_pstr(), l[1].clone())) else {
            err = true;
            continue;
        };
        // add any new tags to the table
        if !table.contains(&tag) {
            let name = tr::keep(&tag, b"-_a-zA-Z0-9"); // remove illegal characters
            if name.is_empty() {
                err = true;
                continue;
            }
            add_tag_to_table(table, &tag, taginfo! { "Name" => name.ucfirst() }, false);
        }
        et.handle_tag(table, &tag, val);
    }
    if err {
        et.warn("Ignored invalid metadata entry(s)");
    }
    1
}

/// Process BZZ-compressed data (in DjVu images).
///
/// @perl Image::ExifTool::DjVu::ProcessBZZ
fn process_bzz(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    crate::engine::table::require("Image::ExifTool::BZZ");
    let Some(data) = bzz::decode(&dir.data()) else {
        et.warn(format!("Error decoding {}", dir.name()));
        return 0;
    };
    let len = data.len() as i64;
    if et.verbose() >= 3 {
        // dump the decoded data in very verbose mode
        et.verbose_dir(format!("Decoded {}", dir.name()), Some(0), Some(len));
        et.verbose_dump(&data, DumpOpts::default());
    }
    dir.data_pt = Some(data);
    dir.data_len = Some(len);
    dir.dir_len = Some(len);
    // process the data using the default process proc for this table
    match table.process_proc() {
        Some(p) => et.call_process(&p, dir, table),
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items as text, with lists in brackets.
    fn show(items: &[Sv]) -> String {
        let text = |v: &Sv| match v.as_list() {
            Some(l) => format!("[{}]", show(&l)),
            None => v.to_text(),
        };
        items.iter().map(text).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn annotations() {
        // (values from Perl)
        let parse = |s: &str| parse_ant(s.as_bytes()).map(|l| show(&l));
        assert_eq!(parse(r#"(metadata (author "A B") (x "\"q\" \\ \101\n")) (xmp "z")"#).unwrap(),
            "[metadata|[author|A B]|[x|\"q\" \\ \\101\n]]|[xmp|z]");
        assert_eq!(parse("a () b)c d").unwrap(), "a|b");
        assert_eq!(parse("(a \"x\\\n\" y\")").unwrap(), "[a|x\\\n\" y]");
        assert_eq!(parse("\x0b(a\x0bb)c").unwrap(), "[a|b]|c");
        assert_eq!(parse("(a (b \"unterminated").unwrap(), "[a|[b]]");
        assert_eq!(parse("(a (b c").unwrap(), "[a|[b|c]]");
        assert_eq!(parse("  "), None);
        assert_eq!(parse("()"), None);
        // (must not overflow the stack)
        assert_eq!(parse(&"(".repeat(1_000_000)), None);
        assert!(parse(&"(a".repeat(1_000_000)).is_some());
    }
}
