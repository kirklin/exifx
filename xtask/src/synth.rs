// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that are generated from the tag tables of ExifTool (tools/testing/synth.pl).

use crate::files::{self, Files};
use crate::util;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: cargo xtask synth [OPTIONS] [TEXT]

Generates files that contain all tags in the tables of ExifTool, with maker notes for
each manufacturer, and compares all tags that are found.

  -p, --part NAME      only the files in this directory, such as Canon (may be repeated)
  -f, --file TEXT      only files whose name contains this (may be repeated)
      --images         use the test images of ExifTool instead
      --verbose        also compare the verbose output";

/// Sets of options: the defaults, and more tags. (`Unknown=2` would add a tag for each byte
/// of binary data that isn't in a table. `cargo xtask tables` tests this with less data.)
const SETS: [&str; 2] = ["default:", "unknown:Unknown=1,ExtractEmbedded=3,Struct=1"];
pub const VERBOSE: &str = "verbose:Verbose=3,Unknown=1";

pub fn main(args: &[String]) -> bool {
    let mut o = files::Opts::new();
    let (mut parts, mut names, mut images, mut verbose, mut ok) = (Vec::new(), Vec::new(), false, false, true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-p" | "--part" => parts.extend(it.next().map(|p| format!("{p}/"))),
            "-f" | "--file" => names.extend(it.next().cloned()),
            "--images" => images = true,
            "--verbose" => verbose = true,
            _ => ok &= o.parse(a, &mut it),
        }
    }
    if !ok {
        eprintln!("{USAGE}\n{}", files::OPTIONS);
        return false;
    }
    let root = if images { Some(util::exiftool_dir().join("t/images")) } else { generate(&o) };
    let Some(root) = root else { return false };
    let mut found: Vec<String> = util::files_below(&root)
        .iter()
        .filter(|f| is_test_file(&root, f))
        .filter_map(|f| Some(f.strip_prefix(&root).ok()?.to_string_lossy().into_owned()))
        .collect();
    found.retain(|n| parts.is_empty() || parts.iter().any(|p| n.starts_with(p.as_str())));
    found.retain(|n| names.is_empty() || names.iter().any(|t| n.contains(t.as_str())));
    let mut sets: Vec<String> = SETS.map(String::from).to_vec();
    if verbose {
        sets.push(VERBOSE.into());
    }
    files::compare(&o, &Files { root, names: found, sets })
}

/// Is this one of the generated files? (The directory also has results of ExifTool.)
pub fn is_test_file(dir: &Path, file: &Path) -> bool {
    file.strip_prefix(dir).is_ok_and(|f| f != Path::new("complete") && !f.starts_with(".cache"))
}

/// Generate the files, unless they already exist.
pub fn generate(o: &files::Opts) -> Option<PathBuf> {
    let scripts = util::root().join("tools/testing");
    let script = scripts.join("synth.pl");
    // (it uses all of the modules, and these scripts)
    let mut files = util::files_below(&scripts);
    let folders = [scripts.clone(), scripts.join("archives")];
    files.retain(|f| folders.iter().any(|d| f.parent() == Some(d)) && f.extension().is_some_and(|e| e == "pm"));
    let others =
        ["archives.pl", "cameras.pl", "canon_nikon.pl", "damaged.pl", "documents.pl", "formats.pl", "raw.pl"];
    files.extend(others.iter().map(|f| scripts.join(f)).chain([script.clone()]));
    let depends: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    util::generated("corpus/extra", &depends, o.refresh, |dir| {
        println!("Generating files from the tag tables of ExifTool (only once)");
        let ok = util::perl()
            .arg(&script)
            .arg(util::exiftool_dir())
            .arg(dir)
            .arg(o.jobs.to_string())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        // (the command line shows the dates of files)
        ok && util::files_below(dir).iter().all(|f| util::set_test_date(f).is_ok())
    })
}
