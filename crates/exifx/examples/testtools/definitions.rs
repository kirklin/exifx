// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes all tag tables as text, in the form that is described in
//! tools/testing/definitions.pl. The argument is a file with the names of the tables.

use exifx::engine::lists::load_all_tables;
use exifx::engine::table::{get_tag_table, require, Table};
use exifx::engine::tag::TagInfo;
use exifx::perl::CodeRef;
use exifx::{PStr, Sv};
use std::fmt::Write as _;
use std::io::{BufWriter, Write as _};

pub fn main(args: &[String]) {
    let [path] = args else { return eprintln!("wrong number of files") };
    let list = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return eprintln!("{path}: {e}"),
    };
    require("Image::ExifTool");
    require("Image/ExifTool/Writer.pl");
    let names: Vec<&str> = list.lines().filter_map(|l| l.strip_prefix("table\t")).collect();
    let tables: Vec<(&str, Option<Table>)> = names.into_iter().map(|n| (n, get_tag_table(n))).collect();
    load_all_tables();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for (name, table) in tables {
        let Some(table) = table else { continue };
        let _ = writeln!(out, "table\t{name}");
        write_table(&mut out, name, table);
    }
}

fn write_table(out: &mut impl std::io::Write, name: &str, table: Table) {
    let mut keys = table.attributes();
    keys.sort();
    for key in keys.iter().filter(|k| *k != "NOTES") {
        let _ = writeln!(out, "{name}\t{key}\t{}", text(&table.get(&key.to_text())));
    }
    for id in table.keys() {
        for (i, tag) in table.info_list(&id).iter().enumerate() {
            let place = format!("{name}\t{}\t{i}", quote(&id.to_pstr()));
            for key in sorted_keys(tag) {
                let value = match tag.get(&key.to_text()) {
                    Sv::Table(t) if key == "Table" => t.name().to_string(),
                    v => text(&v),
                };
                let _ = writeln!(out, "{place}\t{key}\t{value}");
            }
        }
    }
}

fn sorted_keys(tag: &TagInfo) -> Vec<PStr> {
    let mut keys = tag.keys();
    keys.sort();
    keys
}

fn quote(s: &[u8]) -> String {
    let mut out = String::from("\"");
    for &b in s {
        match b {
            b' '..=b'~' if b != b'"' && b != b'\\' => out.push(char::from(b)),
            _ => _ = write!(out, "\\x{b:02x}"),
        }
    }
    out + "\""
}

fn text(v: &Sv) -> String {
    let mut out = String::new();
    write_value(&mut out, v, &mut Vec::new());
    out
}

/// Write a value. `busy` has the addresses of the containers it is in, because the
/// definitions of structures may contain themselves.
fn write_value(out: &mut String, v: &Sv, busy: &mut Vec<usize>) {
    let addr = v.addr();
    if v.is_ref() && busy.contains(&addr) {
        out.push('^');
        return;
    }
    busy.push(addr);
    match v {
        Sv::Undef => out.push_str("undef"),
        Sv::Ref(r) => {
            out.push('\\');
            write_value(out, &r.borrow(), busy);
        }
        Sv::Code(CodeRef::Perl(s)) if s.name().is_empty() => out.push_str("sub{...}"),
        Sv::Code(c) => _ = write!(out, "\\&{}", c.name()),
        Sv::Array(a) => {
            out.push('[');
            for (i, x) in a.borrow().iter().enumerate() {
                out.push_str(if i > 0 { "," } else { "" });
                write_value(out, x, busy);
            }
            out.push(']');
        }
        Sv::Hash(h) => {
            let items = h.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            write_hash(out, items, busy);
        }
        Sv::Tag(t) => write_hash(out, tag_items(t), busy),
        Sv::Table(t) => {
            let mut items: Vec<(PStr, Sv)> = t.attributes().into_iter().map(|k| (k.clone(), t.get(&k.to_text()))).collect();
            for id in t.keys() {
                let mut list: Vec<Sv> = t.info_list(&id).iter().map(Sv::from).collect();
                let value = if list.len() == 1 { list.remove(0) } else { Sv::list(list) };
                items.push((id.to_pstr(), value));
            }
            write_hash(out, items, busy);
        }
        other => out.push_str(&quote(&other.to_pstr())),
    }
    busy.pop();
}

fn tag_items(tag: &TagInfo) -> Vec<(PStr, Sv)> {
    tag.keys().into_iter().map(|k| (k.clone(), tag.get(&k.to_text()))).collect()
}

fn write_hash(out: &mut String, mut items: Vec<(PStr, Sv)>, busy: &mut Vec<usize>) {
    items.sort_by(|a, b| a.0.cmp(&b.0));
    out.push('{');
    for (i, (k, v)) in items.iter().enumerate() {
        out.push_str(if i > 0 { "," } else { "" });
        out.push_str(&quote(k));
        out.push_str("=>");
        write_value(out, v, busy);
    }
    out.push('}');
}
