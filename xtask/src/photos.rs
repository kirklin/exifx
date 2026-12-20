// SPDX-License-Identifier: GPL-3.0-or-later
//! Photos of real cameras. They aren't part of the repository, so their directory is given by an
//! environment variable.

use crate::files::{self, Files};
use crate::{synth, util};
use std::path::PathBuf;

const USAGE: &str = "\
Usage: cargo xtask photos [OPTIONS] [TEXT]

Compares all tags that are found in the files below the directory given by the environment
variable EXIFX_PHOTOS. To change these files, use `cargo xtask write -k photos`.

  -f, --file TEXT      only files whose name contains this (may be repeated)
      --verbose        also compare the verbose output";

/// Sets of options: the defaults, and more tags.
const SETS: [&str; 2] = ["default:", "unknown:Unknown=1,ExtractEmbedded=3,Struct=1"];

pub fn main(args: &[String]) -> bool {
    let mut o = files::Opts::new();
    let (mut texts, mut verbose, mut ok) = (Vec::new(), false, true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-f" | "--file" => texts.extend(it.next().cloned()),
            "--verbose" => verbose = true,
            _ => ok &= o.parse(a, &mut it),
        }
    }
    if !ok {
        eprintln!("{USAGE}\n{}", files::OPTIONS);
        return false;
    }
    let Some((root, mut names)) = find() else { return false };
    names.retain(|n| texts.is_empty() || texts.iter().any(|t| n.contains(t.as_str())));
    let mut sets: Vec<String> = SETS.map(String::from).to_vec();
    if verbose {
        sets.push(synth::VERBOSE.into());
    }
    files::compare(&o, &Files { root, names, sets })
}

/// The directory with the photos, and the names of the files in it.
pub fn find() -> Option<(PathBuf, Vec<String>)> {
    let Some(root) = std::env::var_os("EXIFX_PHOTOS").map(PathBuf::from) else {
        eprintln!("EXIFX_PHOTOS must be set to a directory with photos (see docs/TESTING.md)");
        return None;
    };
    let name = |f: &PathBuf| Some(f.strip_prefix(&root).ok()?.to_str()?.to_string());
    let mut names: Vec<String> = util::files_below(&root).iter().filter_map(name).collect();
    names.sort();
    Some((root, names))
}
