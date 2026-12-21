// SPDX-License-Identifier: GPL-3.0-or-later
//! Files with a valid structure and random content (tools/testing/random.pl).

use crate::files::{self, Files};
use crate::{synth, util};
use std::path::PathBuf;

const USAGE: &str = "\
Usage: cargo xtask random [OPTIONS] [TEXT]

Makes files that have a valid structure, but random parts and values, and now and then an
error, and compares all tags and warnings. The files are the same each time. Use --first to
test others.

  -p, --part FORMAT    only files of this format, such as mov (may be repeated)
  -f, --file TEXT      only files whose name contains this (may be repeated)
  -c, --count N        number of files of each format (default 60)
      --first N        number of the first file (default 1)
      --verbose        also compare the verbose output
      --write          change tags of these files, and compare the results";

/// Sets of options that make a difference for these formats
const SETS: [&str; 4] = [
    "default:",
    "unknown:Unknown=1,ExtractEmbedded=3,Struct=1",
    "validate:Validate=1,ExtractEmbedded=1,LargeFileSupport=0",
    "fast:FastScan=1",
];
/// Changes of the files
const CHANGES: [&str; 9] = [
    "write:Artist=An artist,XMP:Subject=a word,IPTC:City=A town,Comment=Some text",
    "write-dates:QuickTime:CreateDate=2024:02:03 04:05:06,QuickTime:Title=A title,Keys:Author=Me,Rotation=90",
    "write-one:XMP:Title=A title",
    "write-delete:all=",
    "write-compressed:-Compress=1,Artist=An artist,XMP:Title=A title,QuickTime:Rotation=180",
    "write-plain:-Compress=0,-LargeFileSupport=0,XMP:Title=A title,Rotation=270",
    "write-exif:EXIF:all=,XMP:Title=A title,UserData:Artist=An artist",
    "write-metadata:XMP:all=,QuickTime:all=,Artist=An artist",
    "write-languages:ItemList:Title-fra=Titre,UserData:Title-deu=Titel,Keys:Title=,Keys:Title-spa=Nombre,\
        UserData:Copyright-FRA-CA=x,MotionPhotoVideo=abc",
];

pub fn main(args: &[String]) -> bool {
    let mut o = files::Opts::new();
    let (mut formats, mut names) = (Vec::new(), Vec::new());
    let (mut count, mut first) = (60, 1);
    let (mut verbose, mut write, mut ok) = (false, false, true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut number = |to: &mut usize| it.next().and_then(|n| n.parse().ok()).map(|n| *to = n).is_some();
        match a.as_str() {
            "-c" | "--count" => ok &= number(&mut count),
            "--first" => ok &= number(&mut first),
            "-p" | "--part" => formats.extend(it.next().cloned()),
            "-f" | "--file" => names.extend(it.next().cloned()),
            "--verbose" => verbose = true,
            "--write" => write = true,
            _ => ok &= o.parse(a, &mut it),
        }
    }
    if !ok {
        eprintln!("{USAGE}\n{}", files::OPTIONS);
        return false;
    }
    let Some(root) = generate(&o, formats, count, first) else { return false };
    let mut found: Vec<String> = util::files_below(&root)
        .iter()
        .filter(|f| synth::is_test_file(&root, f))
        .filter_map(|f| Some(f.strip_prefix(&root).ok()?.to_string_lossy().into_owned()))
        .collect();
    found.retain(|n| names.is_empty() || names.iter().any(|t| n.contains(t.as_str())));
    let mut sets: Vec<String> = SETS.map(String::from).to_vec();
    if write {
        sets = CHANGES.map(String::from).to_vec();
    }
    if verbose {
        sets.push(synth::VERBOSE.into());
    }
    files::compare(&o, &Files { root, names: found, sets })
}

/// Make the files, unless they already exist.
fn generate(o: &files::Opts, mut formats: Vec<String>, count: usize, first: usize) -> Option<PathBuf> {
    let scripts = util::root().join("tools/testing");
    let script = scripts.join("random.pl");
    if formats.is_empty() {
        let list = util::perl().arg(&script).arg("--formats").output().ok()?;
        formats = String::from_utf8_lossy(&list.stdout).lines().map(String::from).collect();
    }
    let mut key = format!("{formats:?} {count} {first}").into_bytes();
    for f in util::files_below(&scripts.join("random")).iter().chain([&script]) {
        key.extend(std::fs::read(f).unwrap_or_default());
    }
    util::generated_from("random", &key, o.refresh, |dir| {
        let make = |i: usize, _| {
            let mut c = util::perl();
            c.arg(&script).arg(dir.join(&formats[i])).arg(&formats[i]).arg(count.to_string()).arg(first.to_string());
            c.status().is_ok_and(|s| s.success())
        };
        let ok = util::parallel(formats.len(), o.jobs, make).iter().all(|ok| *ok);
        ok && util::files_below(dir).iter().all(|f| util::set_test_date(f).is_ok())
    })
}
