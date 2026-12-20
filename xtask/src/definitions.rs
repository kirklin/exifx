// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of the definitions of all tags: every attribute in the tag tables of ExifTool,
//! after all modules have been loaded, must be the same in exifx.

use crate::util;
use std::collections::BTreeMap;
use std::process::Command;

const USAGE: &str = "\
Usage: cargo xtask definitions [OPTIONS] [TEXT]

Compares the attributes of all tags and tag tables. With TEXT, only those are listed whose
place (table, tag ID, number of the definition, attribute) contains it.

  -n, --max N      number of differences to list for each attribute (default 5)
      --refresh    get the tables of ExifTool again";

struct Opts {
    text: String,
    max: usize,
    refresh: bool,
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts { text: String::new(), max: 5, refresh: false };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-n" | "--max" => o.max = it.next()?.parse().ok()?,
            "--refresh" => o.refresh = true,
            s if s.starts_with('-') || !o.text.is_empty() => return None,
            s => o.text = s.into(),
        }
    }
    Some(o)
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let Some(program) = util::build(Some("testtools"), false) else { return false };
    let script = util::root().join("tools/testing/definitions.pl");
    let dir = util::generated("definitions", &[&script], o.refresh, |dir| {
        let out = util::perl().arg(&script).arg(util::exiftool_dir()).output();
        out.is_ok_and(|x| x.status.success() && std::fs::write(dir.join("tables.txt"), x.stdout).is_ok())
    });
    let Some(dir) = dir else { return false };
    let path = dir.join("tables.txt");
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    let got = match Command::new(program).arg("definitions").arg(&path).output() {
        Ok(x) if x.status.success() => String::from_utf8_lossy(&x.stdout).into_owned(),
        Ok(x) => {
            eprintln!("{}", String::from_utf8_lossy(&x.stderr));
            return false;
        }
        Err(e) => {
            eprintln!("{e}");
            return false;
        }
    };
    report(&o, &attributes(&expected), &attributes(&got))
}

/// Value of each attribute by its place.
fn attributes(text: &str) -> BTreeMap<&str, &str> {
    text.lines().filter_map(|l| l.rsplit_once('\t')).map(|(k, v)| if k == "table" { (v, "") } else { (k, v) }).collect()
}

/// A difference: place, value of ExifTool and value of exifx.
type Difference<'a> = (&'a str, Option<&'a str>, Option<&'a str>);

fn report<'a>(o: &Opts, expected: &BTreeMap<&'a str, &'a str>, got: &BTreeMap<&'a str, &'a str>) -> bool {
    let mut all: Vec<Difference<'a>> = Vec::new();
    all.extend(expected.iter().map(|(&k, &v)| (k, Some(v), got.get(k).copied())).filter(|(_, a, b)| a != b));
    all.extend(got.iter().filter(|(k, _)| !expected.contains_key(*k)).map(|(&k, &v)| (k, None, Some(v))));
    // sort them by the name of the attribute
    let mut found: BTreeMap<&str, Vec<Difference<'a>>> = BTreeMap::new();
    for d in all.into_iter().filter(|d| d.0.contains(&o.text)) {
        found.entry(d.0.rsplit('\t').next().unwrap_or_default()).or_default().push(d);
    }
    for (name, list) in &found {
        println!("{name}: {} differences", list.len());
        for (place, a, b) in list.iter().take(o.max) {
            println!("  {}", place.trim_start_matches("Image::ExifTool::").replace('\t', " "));
            for (sign, v) in [('-', a), ('+', b)] {
                if let Some(v) = v {
                    println!("    {sign} {}", v.chars().take(500).collect::<String>());
                }
            }
        }
    }
    let total: usize = found.values().map(Vec::len).sum();
    println!("{} attributes compared, {total} differences", expected.len());
    total == 0
}
