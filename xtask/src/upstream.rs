// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the test scripts of ExifTool, unchanged, with exifx. They use a replacement for the
//! Perl module that forwards all calls (tools/testing/upstream).

use crate::{conform, util};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const USAGE: &str = "\
Usage: cargo xtask upstream [OPTIONS] [NAME...]

Runs the scripts in the directory t of ExifTool with exifx. NAME selects scripts, such as
Canon or Canon.t.

      --show           show what the scripts print for tests that fail
      --keep           keep the directory with the files written by failed tests
      --perl           run them with ExifTool itself
      --save FILE      save the list of tests that pass
      --baseline FILE  fail only if a test in this list doesn't pass any more
      --release        test the release build
  -j, --jobs N         number of scripts to run at the same time";

/// Time limit for a script.
const LIMIT: Duration = Duration::from_secs(120);

/// Tests of functions that exifx only has in another form, so that a script can't call them. The unit test
/// `decryption` in formats/pdf/crypt.rs has the same data.
const UNIT_TESTS: [(&str, usize); 4] = [("PDF", 3), ("PDF", 24), ("PDF", 25), ("PDF", 26)];

struct Opts {
    names: Vec<String>,
    show: bool,
    keep: bool,
    perl: bool,
    save: Option<PathBuf>,
    baseline: Option<PathBuf>,
    release: bool,
    jobs: usize,
}

/// Result of a script.
struct Script {
    name: String,
    /// Number of tests that it wants to run
    planned: usize,
    passed: BTreeSet<usize>,
    /// Tests that can't run on this computer, with the reason
    skipped: Vec<(usize, String)>,
    /// What it printed as warnings and errors
    messages: String,
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let program = match o.perl {
        true => PathBuf::new(),
        false => match util::build(Some("testtools"), o.release) {
            Some(p) => p,
            None => return false,
        },
    };
    let up = util::exiftool_dir();
    let started = Instant::now();
    // the scripts write files next to them
    let dir = std::env::temp_dir().join(format!("exifx-upstream-{}", std::process::id()));
    if let Err(e) = copy(&up, &dir) {
        eprintln!("{}: {e}", dir.display());
        return false;
    }
    let mut scripts: Vec<String> = util::files_below(&dir.join("t"))
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e == "t"))
        .filter_map(|f| Some(f.file_stem()?.to_string_lossy().into_owned()))
        .collect();
    scripts.retain(|s| o.names.is_empty() || o.names.iter().any(|n| n.trim_end_matches(".t").eq_ignore_ascii_case(s)));
    let lib = if o.perl { up.join("lib") } else { util::root().join("tools/testing/upstream") };
    let results = util::parallel(scripts.len(), o.jobs, |i, _| run(&scripts[i], &dir, &lib, &program));
    report(&o, &results, started.elapsed());
    if o.keep {
        println!("The files are in {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    check(&o, &results)
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts {
        names: Vec::new(),
        show: false,
        keep: false,
        perl: false,
        save: None,
        baseline: None,
        release: false,
        jobs: util::jobs(),
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--show" => o.show = true,
            "--keep" => o.keep = true,
            "--perl" => o.perl = true,
            "--save" => o.save = Some(it.next()?.into()),
            "--baseline" => o.baseline = Some(it.next()?.into()),
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            s if s.starts_with('-') => return None,
            s => o.names.push(s.into()),
        }
    }
    Some(o)
}

/// Copy the scripts and the files that they use.
fn copy(up: &Path, dir: &Path) -> std::io::Result<()> {
    for f in util::files_below(&up.join("t")) {
        let Ok(rel) = f.strip_prefix(up) else { continue };
        let to = dir.join(rel);
        std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
        std::fs::copy(&f, &to)?;
    }
    Ok(())
}

fn run(name: &str, dir: &Path, lib: &Path, program: &Path) -> Script {
    let mut c = util::perl();
    c.arg("-I").arg(lib).arg(format!("t/{name}.t")).current_dir(dir).env("EXIFX_SERVER", program);
    // (no configuration file)
    c.env("HOME", dir).env("EXIFTOOL_HOME", dir);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut script =
        Script { name: name.into(), planned: 0, passed: BTreeSet::new(), skipped: Vec::new(), messages: String::new() };
    let Some((status, out, err)) = conform::output(c, LIMIT) else {
        script.messages = "it doesn't end\n".into();
        script.planned = 1;
        return script;
    };
    for line in String::from_utf8_lossy(&out).lines() {
        // "1..3", "ok 2", "not ok 3" or "ok 4 # skip ..."
        if let Some(n) = line.strip_prefix("1..") {
            script.planned = n.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("ok ") {
            let Some(n) = rest.split(' ').next().and_then(|n| n.parse().ok()) else { continue };
            match rest.split_once("# skip ") {
                None => {
                    script.passed.insert(n);
                }
                // (skipped because a test before it has failed)
                Some((_, why)) if why.contains("Relies on") || why.contains(" test ") => {}
                Some((_, why)) => script.skipped.push((n, why.trim().into())),
            }
        }
    }
    script.messages = String::from_utf8_lossy(&err).into_owned();
    if script.planned == 0 {
        script.planned = 1;
        script.messages += &format!("{status}\n");
    }
    script
}

impl Script {
    fn failed(&self) -> Vec<usize> {
        let done = |n: &usize| {
            let elsewhere = UNIT_TESTS.contains(&(self.name.as_str(), *n));
            elsewhere || self.passed.contains(n) || self.skipped.iter().any(|s| s.0 == *n)
        };
        (1..=self.planned).filter(|n| !done(n)).collect()
    }
}

fn report(o: &Opts, results: &[Script], time: Duration) {
    for s in results {
        let failed = s.failed();
        if failed.is_empty() {
            continue;
        }
        let list: Vec<String> = failed.iter().map(usize::to_string).collect();
        println!("{:14} {:>3} of {:<3} failed: {}", s.name, s.passed.len(), s.planned, list.join(" "));
        if o.show {
            for line in s.messages.lines().filter(|l| !l.trim().is_empty()) {
                println!("    {line}");
            }
        }
    }
    let (passed, planned) = results.iter().fold((0, 0), |(a, b), s| (a + s.passed.len(), b + s.planned));
    let good = results.iter().filter(|s| s.failed().is_empty()).count();
    println!("{passed} of {planned} tests pass; all of them in {good} of {} scripts ({:.1} s)", results.len(), time.as_secs_f64());
    for s in results {
        for (n, why) in &s.skipped {
            println!("  skipped: {} {n} ({why})", s.name);
        }
        for (_, n) in UNIT_TESTS.iter().filter(|(name, n)| *name == s.name && !s.passed.contains(n)) {
            println!("  replaced by a unit test: {} {n}", s.name);
        }
    }
}

/// Save the list, or compare it with a saved one.
fn check(o: &Opts, results: &[Script]) -> bool {
    let passed: BTreeSet<String> =
        results.iter().flat_map(|s| s.passed.iter().map(|n| format!("{} {n}", s.name))).collect();
    if let Some(f) = &o.save {
        let text: String = passed.iter().map(|t| format!("{t}\n")).collect();
        if let Err(e) = std::fs::write(f, text) {
            eprintln!("{}: {e}", f.display());
        }
    }
    let Some(f) = &o.baseline else { return results.iter().all(|s| s.failed().is_empty()) };
    let text = std::fs::read_to_string(f).unwrap_or_default();
    let selected = |t: &&str| t.split(' ').next().is_some_and(|n| results.iter().any(|s| s.name == n));
    let lost: Vec<&str> = text.lines().filter(selected).filter(|t| !passed.contains(*t)).collect();
    if !lost.is_empty() {
        println!("Tests that passed before: {}", lost.join(", "));
    }
    lost.is_empty()
}
