// SPDX-License-Identifier: GPL-3.0-or-later
//! Stores the test images of ExifTool with the results for them, for the integration test
//! `crates/exifx/tests/images.rs`, which describes the format.

use crate::util;
use std::process::Stdio;

const USAGE: &str = "\
Usage: cargo xtask images

Copies the test images of ExifTool to tests/images and writes the results of ExifTool to
tests/images.txt. They are used by `cargo test`. This is only necessary for a new version of
ExifTool.";

/// Sets of options, as in the integration test.
const SETS: [&str; 3] =
    ["default:", "unknown:Unknown=1,ExtractEmbedded=3,Struct=1", "verbose:Verbose=3,Unknown=1"];

pub fn main(args: &[String]) -> bool {
    if !args.is_empty() {
        eprintln!("{USAGE}");
        return false;
    }
    let result = run();
    match &result {
        Ok(n) => println!("Stored the results for {n} images"),
        Err(e) => eprintln!("{e}"),
    }
    result.is_ok()
}

fn run() -> Result<usize, String> {
    let from = util::exiftool_dir().join("t/images");
    let tests = util::root().join("tests");
    let to = tests.join("images");
    let error = |e: std::io::Error| e.to_string();
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).map_err(error)?;
    let mut names = Vec::new();
    for f in util::files_below(&from) {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        std::fs::copy(&f, to.join(&name)).map_err(error)?;
        names.push(name);
    }
    // read the copies with ExifTool
    let list = std::env::temp_dir().join(format!("exifx-images-{}", std::process::id()));
    let out = list.with_extension("out");
    std::fs::write(&list, names.join("\n")).map_err(error)?;
    let mut c = util::perl();
    c.envs(util::perl_modules().iter().map(|(name, path)| (name, path)));
    c.arg(util::root().join("tools/testing/dump.pl")).arg(util::exiftool_dir()).arg(&to).arg(&list).arg(&out);
    let ok = c.args(SETS).env("TZ", "UTC").stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = (std::fs::remove_file(&list), std::fs::remove_file(&out));
    if !ok || text.is_empty() {
        return Err("dump.pl has failed".into());
    }
    std::fs::write(tests.join("images.txt"), convert(&text)).map_err(error)?;
    Ok(names.len())
}

/// Convert the output of dump.pl to the format of images.txt.
fn convert(text: &str) -> String {
    let mut out = String::new();
    // (each part begins with a line "F<tab>NAME" or "S<tab>NAME")
    for file in format!("\n{text}").split("\nF\t").skip(1) {
        let (name, rest) = file.split_once('\n').unwrap_or((file, ""));
        let mut sums = Vec::new();
        let mut tags = String::new();
        for (i, set) in format!("\n{rest}").split("\nS\t").skip(1).enumerate() {
            let lines = set.lines().skip(1);
            if i == 0 {
                tags = list(lines);
            } else if let Some(v) = set.lines().find_map(|l| l.strip_prefix("V\t")) {
                sums.push(checksum(&v.replace('\t', " ")));
            } else {
                // key, value, printed value and groups of each tag
                let line = |l: &str| {
                    let f: Vec<&str> = l.split('\t').collect();
                    if f.len() < 7 { String::new() } else { format!("{}\t{}\t{}\t{}\n", f[1], f[4], f[5], f[6]) }
                };
                sums.push(checksum(&lines.map(line).collect::<String>()));
            }
        }
        out += &format!("# {name} {}\n{tags}", sums.join(" "));
    }
    out
}

/// The tags by group, in the order in which they were found.
fn list<'a>(lines: impl Iterator<Item = &'a str>) -> String {
    let mut out = String::new();
    let mut last = "";
    for line in lines {
        let ["T", key, _, _, value, print, groups] = line.split('\t').collect::<Vec<_>>()[..] else { continue };
        let group = groups.split(':').nth(1).unwrap_or("");
        if group != last {
            out += &format!("[{group}]\n");
            last = group;
        }
        out += &format!("{key}={}\n", shorten(if print == "=" { value } else { print }));
    }
    out
}

fn shorten(v: &str) -> String {
    let short: String = v.chars().take(100).collect();
    if short.len() == v.len() { short } else { format!("{short}...{}", checksum(v)) }
}

/// Sum of all bytes and sum of all partial sums, as in Gen.pm.
fn checksum(text: &str) -> String {
    let (mut a, mut b) = (1u64, 0u64);
    for c in text.bytes() {
        a += u64::from(c);
        b += a;
    }
    format!("{:x}-{:x}", a % 65521, b % 65521)
}
