// SPDX-License-Identifier: GPL-3.0-or-later
//! Which lines of ExifTool run in the tests. Where no test goes, nobody knows if exifx does the
//! same.
//!
//! The lines are recorded by `tools/testing/perl/Devel/ExifxCoverage.pm`.

use crate::util;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const USAGE: &str = "\
Usage: cargo xtask coverage [OPTIONS] [FILE...]

Shows how many lines of the files of ExifTool have run in tests. For FILE (such as Canon.pm,
Writer.pl or exiftool) the lines that haven't run are listed.

  -a, --all            list the lines of all files

To record the lines, run other tasks while the environment variable EXIFX_COVERAGE has the name of
a directory. They then keep their files in this directory, too, so that ExifTool really runs.";

/// Lines with statements in a file of ExifTool.
#[derive(Default)]
struct Lines {
    all: BTreeSet<usize>,
    ran: BTreeSet<usize>,
}

pub fn main(args: &[String]) -> bool {
    let (mut all, mut only) = (false, Vec::new());
    for a in args {
        match a.as_str() {
            "-a" | "--all" => all = true,
            a if a.starts_with('-') => {
                eprintln!("{USAGE}");
                return false;
            }
            a => only.push(a),
        }
    }
    let Some(dir) = util::coverage_dir() else {
        eprintln!("EXIFX_COVERAGE must be set to a directory with results (see --help)");
        return false;
    };
    let mut files: BTreeMap<String, Lines> = BTreeMap::new();
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        add(&mut files, &std::fs::read_to_string(f.path()).unwrap_or_default());
    }
    if all || !only.is_empty() {
        for (name, lines) in files.iter().filter(|(name, _)| all || only.contains(&name.as_str())) {
            list(name, lines);
        }
        return true;
    }
    println!("{:24} {:>8} {:>8} {:>7}", "File", "missing", "lines", "run");
    let mut rows: Vec<(&str, usize, usize)> =
        files.iter().map(|(name, l)| (name.as_str(), l.all.len() - l.ran.len(), l.all.len())).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    let sum = rows.iter().fold(("All files", 0, 0), |s, r| (s.0, s.1 + r.1, s.2 + r.2));
    for (name, missing, n) in rows.into_iter().chain([sum]) {
        let percent = 100.0 * (n - missing) as f64 / n.max(1) as f64;
        println!("{name:24} {missing:8} {n:8} {percent:6.1}%");
    }
    true
}

/// Add the result of a process: a line for each file, with the name, the lines that have run,
/// and all lines.
fn add(files: &mut BTreeMap<String, Lines>, text: &str) {
    for line in text.lines() {
        if let [name, ran, all] = line.split('\t').collect::<Vec<_>>()[..] {
            let lines = files.entry(name.into()).or_default();
            lines.all.extend(numbers(all));
            lines.ran.extend(numbers(ran));
        }
    }
}

/// The numbers in a list such as "3-5,8".
fn numbers(list: &str) -> impl Iterator<Item = usize> + '_ {
    list.split(',').filter_map(|r| {
        let (first, last) = r.split_once('-').unwrap_or((r, r));
        Some(first.parse().ok()?..=last.parse().ok()?)
    }).flatten()
}

/// List the lines that haven't run, with the subroutines.
fn list(name: &str, lines: &Lines) {
    let source = source(name).and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    let source = String::from_utf8_lossy(&source).into_owned();
    println!("\n{name}: {} of {} lines haven't run", lines.all.len() - lines.ran.len(), lines.all.len());
    let (mut sub, mut shown) = ("", None);
    for (i, text) in source.lines().enumerate() {
        if let Some(s) = text.strip_prefix("sub ") {
            sub = s.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
        } else if text.starts_with('}') {
            sub = "";
        }
        if lines.all.contains(&(i + 1)) && !lines.ran.contains(&(i + 1)) {
            if shown != Some(sub) {
                println!("  {}", if sub.is_empty() { "(tables)" } else { sub });
                shown = Some(sub);
            }
            println!("{:7} {text}", i + 1);
        }
    }
}

/// Path of a file of ExifTool.
fn source(name: &str) -> Option<PathBuf> {
    let dir = util::exiftool_dir();
    ["", "lib/Image", "lib/Image/ExifTool", "lib/File"].iter().map(|d| dir.join(d).join(name)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add() {
        let mut files = BTreeMap::new();
        add(&mut files, "PNG.pm\t3-5\t3-5,8,10-11\nexiftool\t\t2\n");
        add(&mut files, "PNG.pm\t8,10\t3-5,8,10-11\n");
        let lines = &files["PNG.pm"];
        assert_eq!(lines.all.difference(&lines.ran).collect::<Vec<_>>(), [&11]);
        assert_eq!((files["exiftool"].all.len(), files["exiftool"].ran.len()), (1, 0));
    }
}
