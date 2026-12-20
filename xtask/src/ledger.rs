// SPDX-License-Identifier: GPL-3.0-or-later
//! Which subroutines of ExifTool have a counterpart in exifx.
//!
//! A comment with `@perl Image::ExifTool::Name` marks the function that does the job
//! of a subroutine. A function that contains `TODO(port)` isn't finished.

use crate::util;
use std::collections::BTreeMap;

const USAGE: &str = "\
Usage: cargo xtask ledger [-v] [FILE...]

  -v      list the subroutines that are missing or not finished
  FILE    only these files of ExifTool (Canon.pm, Writer.pl, exiftool...)";

#[derive(Clone, Copy, PartialEq)]
enum State {
    Done,
    Partial,
}

pub fn main(args: &[String]) -> bool {
    let mut verbose = false;
    let mut only = Vec::new();
    for a in args {
        match a.as_str() {
            "-v" => verbose = true,
            a if a.starts_with('-') => {
                eprintln!("{USAGE}");
                return false;
            }
            a => only.push(a.to_string()),
        }
    }
    let done = ported();
    let up = util::exiftool_dir();
    let mut files = vec![up.join("exiftool"), up.join("lib/Image/ExifTool.pm"), up.join("lib/File/RandomAccess.pm")];
    files.extend(util::files_below(&up.join("lib/Image/ExifTool")).into_iter().filter(|f| {
        f.parent().is_some_and(|p| p.ends_with("ExifTool")) && f.extension().is_some_and(|e| e == "pm" || e == "pl")
    }));
    let (mut all, mut ok) = ((0, 0), (0, 0));
    let mut known = std::collections::BTreeSet::new();
    println!("{:24} {:>11} {:>13}", "File", "subs", "lines");
    for f in files {
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let subs = subs(&String::from_utf8_lossy(&std::fs::read(&f).unwrap_or_default()));
        known.extend(subs.iter().map(|s| s.0.clone()));
        if subs.is_empty() || (!only.is_empty() && !only.contains(&name)) {
            continue;
        }
        let (mut n, mut lines, mut n_ok, mut lines_ok) = (0, 0, 0, 0);
        let mut missing = Vec::new();
        for (sub, len) in &subs {
            n += 1;
            lines += len;
            match done.get(sub) {
                Some(State::Done) => {
                    n_ok += 1;
                    lines_ok += len;
                }
                s => missing.push((sub, len, s.is_some())),
            }
        }
        println!("{name:24} {n_ok:4} / {n:4} {lines_ok:5} / {lines:5} {}", if n == n_ok { "" } else { "*" });
        if verbose {
            for (s, len, partial) in missing {
                println!("    {s} ({len} lines){}", if partial { " TODO" } else { "" });
            }
        }
        all = (all.0 + n, all.1 + lines);
        ok = (ok.0 + n_ok, ok.1 + lines_ok);
    }
    println!("{:24} {:4} / {:4} {:5} / {:5}", "Total", ok.0, all.0, ok.1, all.1);
    for s in done.keys().filter(|s| !known.contains(*s)) {
        println!("No such subroutine: {s}");
    }
    true
}

/// Subroutines defined in Perl source with their number of lines.
fn subs(text: &str) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    let mut package = "main".to_string();
    let mut open = false;
    // (TagInfoXML.pm has the end of another module as a text)
    let end = text.lines().filter(|l| l.starts_with("__END__")).count();
    let mut ends = 0;
    for line in text.lines() {
        if line.starts_with("__END__") {
            ends += 1;
            if ends == end {
                break;
            }
        }
        if let Some(p) = line.strip_prefix("package ").filter(|p| !p.contains('$')) {
            package = p.trim_end_matches(|c: char| !c.is_alphanumeric()).to_string();
        }
        if let Some(rest) = line.strip_prefix("sub ") {
            let name: String = rest.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':').collect();
            // (a declaration ends with a semicolon)
            let decl = rest.split('#').next().unwrap_or("").trim_end();
            if decl.ends_with(';') && !decl.contains('{') {
                continue;
            }
            let full = if name.contains("::") { name } else { format!("{package}::{name}") };
            out.push((full, 0));
            open = true;
        }
        if open {
            if let Some(s) = out.last_mut() {
                s.1 += 1;
            }
        }
        if line.starts_with('}') || (line.starts_with("sub ") && line.trim_end().ends_with('}')) {
            open = false;
        }
    }
    out
}

/// Markers in the source of exifx.
fn ported() -> BTreeMap<String, State> {
    let mut out = BTreeMap::new();
    for f in util::files_below(&util::root().join("crates/exifx/src")) {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        let mut current: Vec<String> = Vec::new();
        let mut in_comment = false;
        for line in text.lines() {
            let t = line.trim_start();
            if t.starts_with("//") {
                if !in_comment {
                    in_comment = true;
                    if t.starts_with("///") {
                        current.clear();
                    }
                }
                if let Some((_, names)) = t.split_once("@perl ") {
                    let names = names.split(" (").next().unwrap_or(names);
                    for n in names.split(',') {
                        let n: String =
                            n.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':').collect();
                        out.entry(n.clone()).or_insert(State::Done);
                        current.push(n);
                    }
                }
            } else {
                in_comment = false;
            }
            if t.contains("TODO(port)") {
                for n in &current {
                    out.insert(n.clone(), State::Partial);
                }
            }
        }
    }
    out
}
