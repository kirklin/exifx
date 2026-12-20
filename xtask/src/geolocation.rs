// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares `build_geolocation` with the program of ExifTool: what they print, and all files that they write.
//! The input is a small copy of the files from geonames.org (tests/geonames), and random files in the same
//! format (tools/testing/geonames.pl).

use crate::{conform, util};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const USAGE: &str = "\
Usage: cargo xtask geolocation [OPTIONS]

Runs build_geolocation of ExifTool and that of exifx with all arguments in tests/geonames/arguments.txt,
and with random input files. Compares what they print, and the files that they write.

      --seed N         number of the first random files (default: 1)
      --count N        how many different random files (default: 20)
      --cities N       number of cities in each of them (default: 300)
      --release        test the release build
  -j, --jobs N         number of processes to run at the same time";

/// Arguments for the random files.
const ARGUMENTS: [&str; 6] = [
    "input",
    "-v input",
    "-v -ver 1.02 input",
    "-v -p 0 -c +LK input",
    "-v -p 100 -cp +ADM1,X1,X2,X3 -ver 1.02 input",
    "-v -p 0 -c +ADM1,LK,OTHER,X1,X2,X3,X4,X5,X6,X7,X8,X9,X10,X11,X12,X13,X14,X15,X16,X17,X18,X19,X20,X21,X22,\
     X23,X24,X25,X26,X27,X28,X29,X30,X31,X32,X33,X34,X35,X36,X37,X38,X39,X40 -p CA,GB=1 -l de,fr,ru,zh-cn,xx,en-ca input",
];

/// Time limit for a run.
const LIMIT: Duration = Duration::from_secs(300);

struct Opts {
    seed: usize,
    count: usize,
    cities: usize,
    release: bool,
    jobs: usize,
}

/// Input files and arguments.
struct Test {
    input: PathBuf,
    arguments: String,
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let Some(program) = util::build_program("build_geolocation", o.release) else { return false };
    let started = Instant::now();
    let tmp = std::env::temp_dir().join(format!("exifx-geolocation-{}", std::process::id()));
    let files = util::root().join("tests/geonames");
    let list = std::fs::read_to_string(files.join("arguments.txt")).unwrap_or_default();
    let mut tests: Vec<Test> = list
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| Test { input: files.join("input"), arguments: l.into() })
        .collect();
    let random: Vec<Option<PathBuf>> = util::parallel(o.count, o.jobs, |i, _| {
        let dir = tmp.join(format!("random-{}", o.seed + i));
        make_files(&dir, o.seed + i, o.cities).then_some(dir)
    });
    if random.contains(&None) {
        eprintln!("The random files can't be made.");
        return false;
    }
    for input in random.into_iter().flatten() {
        tests.extend(ARGUMENTS.map(|a| Test { input: input.clone(), arguments: a.into() }));
    }
    let messages = util::parallel(tests.len(), o.jobs, |i, _| compare(&tests[i], &program, &tmp.join(i.to_string())));
    let _ = std::fs::remove_dir_all(&tmp);
    for (test, message) in tests.iter().zip(&messages).filter(|(_, m)| !m.is_empty()) {
        let name = test.input.file_name().unwrap_or_default().to_string_lossy();
        println!("{name}: build_geolocation {}\n{message}", test.arguments);
    }
    let good = messages.iter().filter(|m| m.is_empty()).count();
    println!("{good} of {} runs have the same result ({:.1} s)", tests.len(), started.elapsed().as_secs_f64());
    good == tests.len()
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts { seed: 1, count: 20, cities: 300, release: false, jobs: util::jobs() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--seed" => o.seed = it.next()?.parse().ok()?,
            "--count" => o.count = it.next()?.parse().ok()?,
            "--cities" => o.cities = it.next()?.parse().ok()?,
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            _ => return None,
        }
    }
    Some(o)
}

/// Make random input files.
fn make_files(dir: &Path, seed: usize, cities: usize) -> bool {
    let _ = std::fs::create_dir_all(dir);
    let mut c = util::perl();
    c.arg(util::root().join("tools/testing/geonames.pl")).arg(dir).args([seed.to_string(), cities.to_string()]);
    c.status().is_ok_and(|s| s.success())
}

/// Run both programs. Returns a description of the differences.
fn compare(test: &Test, program: &Path, tmp: &Path) -> String {
    let mut original = util::perl();
    original.arg(util::exiftool_dir().join("build_geolocation"));
    let want = run(original, test, &tmp.join("exiftool"));
    let got = run(Command::new(program), test, &tmp.join("exifx"));
    let _ = std::fs::remove_dir_all(tmp);
    conform::difference(&want, &got, 20)
}

/// Run a program in a new directory with a copy of the input.
fn run(mut c: Command, test: &Test, dir: &Path) -> conform::Outcome {
    let input = dir.join("input");
    let _ = std::fs::create_dir_all(&input);
    for file in util::files_below(&test.input) {
        let _ = std::fs::copy(&file, input.join(file.file_name().unwrap_or_default()));
    }
    c.args(util::shell_words(&test.arguments)).current_dir(dir);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut result = conform::Outcome::new(conform::output(c, LIMIT));
    if let Some(messages) = result.parts.get_mut("stderr") {
        *messages = conform::without_places(messages);
    }
    let is_written = |f: &PathBuf| !f.starts_with(&input) || f.iter().any(|p| p == "Geolocation_out");
    for file in util::files_below(dir).into_iter().filter(is_written) {
        let mut data = std::fs::read(&file).unwrap_or_default();
        remove_date(&mut data);
        let name = file.strip_prefix(dir).unwrap_or(&file).display();
        result.parts.insert(format!("file {name}"), data);
    }
    result
}

/// Remove the date in the second line of the database, which is that of the run: "# 2026-12-31 Cities...".
fn remove_date(data: &mut [u8]) {
    let Some(start) = data.iter().position(|b| *b == b'\n').map(|i| i + 1) else { return };
    if let Some(line) = data.get_mut(start..start + 19).filter(|l| l.starts_with(b"# ") && l.ends_with(b" Cities")) {
        line[2..12].fill(b'-');
    }
}
