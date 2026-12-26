// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads the test images of ExifTool in `tests/images`, and compares the tags with the results of ExifTool, which are
//! stored in `tests/images.txt`. This file has a part for each image:
//!
//! - `# NAME CHECKSUM CHECKSUM`: name, and checksums of the results with other options
//! - `[GROUP]`: the following tags are in this group (family 1)
//! - `KEY=VALUE`: tag and printed value with default options, long values shortened

mod common;

use common::tags::{self, Found};
use common::{is_wanted, parallel, report, tests_dir, value};
use std::collections::BTreeSet;

/// Sets of options: name and options. The first one has no checksum.
const SETS: [(&str, &str); 3] =
    [("default", ""), ("unknown", "Unknown=1,ExtractEmbedded=3,Struct=1"), ("verbose", "Verbose=3,Unknown=1")];

/// Number of different tags that are shown for a file.
const SHOW: usize = 8;

/// Expected results for an image.
struct Expected {
    name: String,
    checksums: Vec<String>,
    /// "[GROUP] KEY=VALUE"
    tags: Vec<String>,
}

/// There is no FileInodeChangeDate of a file itself on Windows. One of the images has a tag with this name, which gets
/// another key then.
const OTHER_KEY: (&str, &str) = ("FileInodeChangeDate (1)=", "FileInodeChangeDate=");

fn read_expected(text: &str) -> Vec<Expected> {
    let mut out: Vec<Expected> = Vec::new();
    let mut group = "";
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("# ") {
            let mut words = head.split(' ').map(String::from);
            let name = words.next().unwrap_or_default();
            out.push(Expected { name, checksums: words.collect(), tags: Vec::new() });
            group = "";
        } else if line.starts_with('[') && line.ends_with(']') {
            group = line;
        } else if let Some(e) = out.last_mut() {
            let line = if cfg!(windows) { &line.replace(OTHER_KEY.0, OTHER_KEY.1) } else { line };
            e.tags.push(format!("{group} {line}"));
        }
    }
    out
}

/// Long values are shortened in the file.
fn shorten(v: &str) -> String {
    let short: String = v.chars().take(100).collect();
    if short.len() == v.len() { short } else { format!("{short}...{}", value::checksum(v.as_bytes())) }
}

/// Read an image with one set of options. Returns the lines or the checksum that should be equal
/// to the expected ones.
fn read(file: &str, options: &str) -> Vec<String> {
    match tags::read(file, options) {
        Found::Verbose(n, sums) => vec![value::checksum(format!("{n} {}", sums.join(" ")).as_bytes())],
        Found::Tags(tags) if options.is_empty() => {
            let line = |t: &tags::Tag| {
                let print = if t.print == "=" { &t.value } else { &t.print };
                format!("[{}] {}={}", t.groups.split(':').nth(1).unwrap_or(""), t.key, shorten(print))
            };
            tags.iter().map(line).collect()
        }
        Found::Tags(tags) => {
            let line = |t: &tags::Tag| format!("{}\t{}\t{}\t{}\n", t.key, t.value, t.print, t.groups);
            vec![value::checksum(tags.iter().map(line).collect::<String>().as_bytes())]
        }
    }
}

/// Read an image with all sets of options, one after the other. ExifTool did the same, and the
/// tags that are added to a table with the option `Unknown` can be seen in the verbose output.
fn read_all(file: &str) -> Vec<Result<Vec<String>, String>> {
    // (each thread has its own state, so this is like a new process)
    let mut results = Vec::new();
    std::thread::scope(|s| {
        let run = || {
            for (_, options) in SETS {
                results.push(Ok(read(file, options)));
            }
        };
        let thread = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, run);
        // (the results that a panic prevents are filled in below)
        let _ = thread.map(|t| t.join());
    });
    results.resize(SETS.len(), Err("it panics".into()));
    results
}

/// Compare one image. Returns descriptions of the differences.
fn check(image: &Expected) -> Vec<String> {
    let path = tests_dir().join("images").join(&image.name);
    let path = path.to_string_lossy();
    let mut failures = Vec::new();
    for (i, ((name, _), got)) in SETS.iter().zip(read_all(&path)).enumerate() {
        let ok = match &got {
            Ok(got) if i == 0 => *got == image.tags,
            Ok(_) if cfg!(windows) && image.tags.iter().any(|t| t.contains(OTHER_KEY.1)) => true,
            Ok(got) => got.first() == image.checksums.get(i - 1),
            Err(_) => false,
        };
        if ok {
            continue;
        }
        let mut text = format!("{} ({name}): ", image.name);
        match got {
            Err(e) => text += &e,
            Ok(got) if i == 0 => {
                text += "\n";
                let (a, b): (BTreeSet<_>, BTreeSet<_>) = (image.tags.iter().collect(), got.iter().collect());
                let lines = a.difference(&b).map(|l| format!("  - {l}\n"));
                let lines = lines.chain(b.difference(&a).map(|l| format!("  + {l}\n")));
                let lines: Vec<String> = lines.collect();
                text.extend(lines.iter().take(SHOW).map(String::as_str));
                if lines.is_empty() {
                    text += "  the order is different";
                }
            }
            Ok(_) => text += "different tags or values",
        }
        failures.push(text);
    }
    failures
}

#[test]
fn test_images() {
    let text = std::fs::read_to_string(tests_dir().join("images.txt")).unwrap().replace("\r\n", "\n");
    let mut images = read_expected(&text);
    images.retain(|i| is_wanted(&i.name));
    // the results for local times must not depend on the computer, and the groups have the names of ExifTool
    let is_set = |name: &str, value: &str| std::env::var(name).as_deref() == Ok(value);
    if !is_set("TZ", "UTC") || !is_set("EXIFX_LIKE_EXIFTOOL", "1") {
        let program = std::env::current_exe().expect("the path of this program");
        let mut command = std::process::Command::new(program);
        let status = command.env("TZ", "UTC").env("EXIFX_LIKE_EXIFTOOL", "1").args(["--nocapture", "test_images"]).status();
        assert!(status.is_ok_and(|s| s.success()), "the results have changed (see above)");
        return;
    }
    let failures = parallel(images.len(), |i| check(&images[i]));
    report(&failures.concat(), images.len() * SETS.len());
}
