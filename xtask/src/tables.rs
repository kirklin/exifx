// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of the conversions of all tags in the tag tables.
//!
//! The test cases and the results of ExifTool are written by tools/testing/tables.pl.
//! They are run by the `testtools` example of the exifx crate, in several processes.

use crate::util;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

const USAGE: &str = "\
Usage: cargo xtask tables [OPTIONS] [TEXT]

Compares the conversions of all tags for many values. With TEXT, only tags are tested whose
name (\"Canon::ShotInfo::AutoISO\") or conversion contains it.

  -m, --module NAME    only the tables of this module, such as Canon (may be repeated)
  -k, --kind KINDS     only these kinds of tests (letters, see below)
  -n, --max N          number of failing conversions to list (default 30)
      --show N         number of examples for each of them (default 1)
      --by-table       list the results of each table that has failures
      --save FILE      save the number of failures of each table
      --baseline FILE  fail only if a table has more failures than in this file
      --release        test the release build
  -j, --jobs N         number of processes (default: EXIFX_JOBS, or two thirds of the processors)
      --refresh        get the results of ExifTool again

Kinds of tests: C = which of several definitions is used, V = conversion of raw values,
X = Composite tags, P = conversion of printed values to raw values, B = all tags found in
random data that is processed as a directory";

struct Opts {
    text: Option<String>,
    modules: Vec<String>,
    kinds: Option<String>,
    max: usize,
    show: usize,
    by_table: bool,
    save: Option<PathBuf>,
    baseline: Option<PathBuf>,
    release: bool,
    jobs: usize,
    refresh: bool,
}

/// Results of one or more files.
#[derive(Default)]
struct Totals {
    /// Cases and failures by table and kind
    tables: BTreeMap<(String, String), (u64, u64)>,
    /// Number of failures by kind of test, stage and conversion
    failed: HashMap<(String, String, String), u64>,
    /// Examples for each stage and conversion
    examples: HashMap<(String, String), Vec<Vec<String>>>,
    /// Cases where the process crashed or took too long
    crashes: Vec<String>,
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts {
        text: None,
        modules: Vec::new(),
        kinds: None,
        max: 30,
        show: 1,
        by_table: false,
        save: None,
        baseline: None,
        release: false,
        jobs: util::jobs(),
        refresh: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-m" | "--module" => o.modules.push(it.next()?.clone()),
            "-k" | "--kind" => o.kinds = Some(it.next()?.to_uppercase()),
            "-n" | "--max" => o.max = it.next()?.parse().ok()?,
            "--show" => o.show = it.next()?.parse().ok()?,
            "--by-table" => o.by_table = true,
            "--save" => o.save = Some(it.next()?.into()),
            "--baseline" => o.baseline = Some(it.next()?.into()),
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            "--refresh" => o.refresh = true,
            s if s.starts_with('-') || o.text.is_some() => return None,
            s => o.text = Some(s.into()),
        }
    }
    Some(o)
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let Some(program) = util::build(Some("testtools"), o.release) else { return false };
    let Some(dir) = cases(&o) else { return false };
    let started = Instant::now();
    let mut files = util::files_below(&dir);
    files.retain(|f| f.extension().is_some_and(|e| e == "txt") && wanted(f, &o.modules));
    if files.is_empty() {
        eprintln!("There is no such module");
        return false;
    }
    // the largest files first, so that all processes finish at about the same time
    files.sort_by_key(|f| std::cmp::Reverse(f.metadata().map_or(0, |m| m.len())));
    let results = util::parallel(files.len(), o.jobs, |i, _| run(&o, &program, &files[i]));
    let mut totals = Totals::default();
    for r in results {
        totals.add(r);
    }
    totals.report(&o);
    println!("({:.1} s)", started.elapsed().as_secs_f64());
    totals.save(&o)
}

/// Get the files with the test cases.
fn cases(o: &Opts) -> Option<PathBuf> {
    let scripts = util::root().join("tools/testing");
    let script = scripts.join("tables.pl");
    util::generated("tables", &[&script, &scripts.join("Gen.pm")], o.refresh, |dir| {
        println!("Getting the results of ExifTool (this takes about half a minute, but only once)");
        util::perl()
            .arg(&script)
            .arg(util::exiftool_dir())
            .arg(dir)
            .arg(o.jobs.to_string())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// The names of the files are MODULE-N.txt.
fn wanted(file: &Path, modules: &[String]) -> bool {
    let name = file.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
    let Some((module, _)) = name.rsplit_once('-') else { return false };
    modules.is_empty() || modules.iter().any(|m| m.eq_ignore_ascii_case(module))
}

/// Run the cases of one file. The process is started again after a crash.
fn run(o: &Opts, program: &Path, file: &Path) -> Totals {
    let mut totals = Totals::default();
    let progress = std::env::temp_dir().join(format!(
        "exifx-tables-{}-{}",
        std::process::id(),
        file.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default()
    ));
    let mut from = 0;
    let mut skip: Vec<u64> = Vec::new();
    loop {
        let mut c = Command::new(program);
        c.arg("tables").arg(file).arg(&progress).env("TZ", util::TIME_ZONE).env("LC_ALL", "C");
        c.args(["--show", &o.show.max(1).to_string(), "--from", &from.to_string()]);
        for n in &skip {
            c.args(["--skip", &n.to_string()]);
        }
        if let Some(t) = &o.text {
            c.args(["--only", t]);
        }
        if let Some(k) = &o.kinds {
            c.args(["--kinds", k]);
        }
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let out = match util::spawn(&mut c).and_then(Child::wait_with_output) {
            Ok(out) => out,
            Err(e) => {
                totals.crashes.push(format!("{}: {e}", program.display()));
                break;
            }
        };
        // (results of a table that wasn't finished are printed again after the crash)
        let text = String::from_utf8_lossy(&out.stdout);
        let mut start = from;
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[..] {
                ["B", n] => start = n.parse().unwrap_or(start),
                _ => totals.line(&f, o.show),
            }
        }
        if out.status.success() {
            break;
        }
        let number = std::fs::read(&progress).ok().and_then(|d| d.try_into().ok()).map_or(0, u64::from_le_bytes);
        let message = String::from_utf8_lossy(&out.stderr);
        let message = message.lines().next().unwrap_or_default();
        let place = describe(file, number);
        totals.crashes.push(format!("{place}\n    {}: {message}", status(&out.status)));
        if number == 0 || skip.contains(&number) || skip.len() >= 100 {
            totals.crashes.push(format!("{}: the other cases weren't tested", file.display()));
            break;
        }
        from = start;
        skip.push(number);
    }
    let _ = std::fs::remove_file(&progress);
    totals
}

fn status(s: &std::process::ExitStatus) -> String {
    match s.code() {
        Some(99) => "takes too long".into(),
        _ => s.to_string(),
    }
}

/// Describe the case at a line of a file.
fn describe(file: &Path, number: u64) -> String {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let (mut table, mut tag) = ("", "");
    for (i, line) in text.lines().enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[..] {
            ["T", name] => table = name,
            ["G", _, _, name] => tag = name,
            _ => {}
        }
        if i as u64 + 1 == number {
            return format!("{} {tag}: {}", short(table), f[..f.len().min(4)].join(" "));
        }
    }
    format!("{} (no test was running)", file.display())
}

fn short(table: &str) -> &str {
    table.trim_start_matches("Image::ExifTool::")
}

impl Totals {
    /// Add a line of the output.
    fn line(&mut self, f: &[&str], show: usize) {
        match *f {
            ["T", table, kind, n, failed] => {
                let t = self.tables.entry((table.into(), kind.into())).or_default();
                t.0 += n.parse::<u64>().unwrap_or(0);
                t.1 += failed.parse::<u64>().unwrap_or(0);
            }
            ["E", kind, stage, conv, n] => {
                *self.failed.entry((kind.into(), stage.into(), conv.into())).or_default() += n.parse::<u64>().unwrap_or(0);
            }
            ["F", kind, stage, conv, ref rest @ ..] => {
                let list = self.examples.entry((format!("{kind} {stage}"), conv.into())).or_default();
                if list.len() < show {
                    list.push(rest.iter().map(|s| s.to_string()).collect());
                }
            }
            _ => {}
        }
    }

    fn add(&mut self, other: Totals) {
        for (k, (n, failed)) in other.tables {
            let t = self.tables.entry(k).or_default();
            t.0 += n;
            t.1 += failed;
        }
        for (k, n) in other.failed {
            *self.failed.entry(k).or_default() += n;
        }
        for (k, list) in other.examples {
            self.examples.entry(k).or_default().extend(list);
        }
        self.crashes.extend(other.crashes);
    }

    fn report(&mut self, o: &Opts) {
        self.list_conversions(o);
        if !self.crashes.is_empty() {
            println!("Crashes:");
            for c in self.crashes.iter().take(20) {
                println!("  {c}");
            }
            println!();
        }
        // results by table or module
        let mut groups: BTreeMap<String, BTreeMap<&str, (u64, u64)>> = BTreeMap::new();
        for ((table, kind), (n, failed)) in &self.tables {
            let name = short(table);
            let name = if o.by_table { name } else { name.split("::").next().unwrap_or(name) };
            for g in [name, ""] {
                let t = groups.entry(g.into()).or_default().entry(kind).or_default();
                t.0 += n;
                t.1 += failed;
            }
        }
        let all = groups.remove("").unwrap_or_default();
        let kinds = [("C", "Conditions"), ("V", "Values"), ("X", "Composite"), ("P", "Inverse"), ("B", "Directories")];
        let row = |name: &str, g: &BTreeMap<&str, (u64, u64)>| {
            let cells = kinds.iter().filter(|(k, _)| all.contains_key(k)).map(|(k, _)| match g.get(k) {
                Some((n, failed)) => format!("{:>8} /{n:>7}", n - failed),
                None => format!("{:>17}", ""),
            });
            println!("{name:32}{}", cells.collect::<String>());
        };
        let heads = kinds.iter().filter(|(k, _)| all.contains_key(k)).map(|(_, h)| format!("{h:>17}"));
        println!("{:32}{}", if o.by_table { "Table" } else { "Module" }, heads.collect::<String>());
        let bad = groups.iter().filter(|(_, g)| g.values().any(|t| t.1 > 0));
        for (name, g) in bad.clone() {
            row(name, g);
        }
        row("All", &all);
        let what = if o.by_table { "tables" } else { "modules" };
        println!("\n{} of {} {what} have no failures", groups.len() - bad.count(), groups.len());
    }

    /// Print the conversions with the most failures.
    fn list_conversions(&mut self, o: &Opts) {
        let mut list: Vec<_> = self.failed.iter().collect();
        list.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for ((kind, stage, conv), n) in list.iter().take(o.max) {
            println!("{n:7} {kind} {stage}: {}", shorten(conv, 400));
            let key = (format!("{kind} {stage}"), conv.clone());
            for e in self.examples.get(&key).into_iter().flatten().take(o.show) {
                let [table, tag, state, input, expected, got] = &e[..] else { continue };
                let state = if state == "{}" { String::new() } else { format!(" with {state}") };
                println!("          {}::{tag} {}{}", short(table), shorten(input, 200), shorten(&state, 300));
                println!("            - {}\n            + {}", shorten(expected, 300), shorten(got, 300));
            }
        }
        if list.len() > o.max {
            println!("... and {} other conversions (use -n to see more)", list.len() - o.max);
        }
        if !list.is_empty() && o.max > 0 {
            println!();
        }
    }

    /// Save or compare the number of failures.
    fn save(&self, o: &Opts) -> bool {
        let lines = self.tables.iter().map(|((table, kind), (_, failed))| (format!("{table} {kind}"), *failed));
        if let Some(f) = &o.save {
            let text: String = lines.clone().filter(|(_, n)| *n > 0).map(|(k, n)| format!("{k} {n}\n")).collect();
            if let Err(e) = std::fs::write(f, text) {
                eprintln!("{}: {e}", f.display());
            }
        }
        let Some(f) = &o.baseline else {
            return self.crashes.is_empty() && self.tables.values().all(|t| t.1 == 0);
        };
        let old = std::fs::read_to_string(f).unwrap_or_default();
        let old: HashMap<&str, u64> =
            old.lines().filter_map(|l| l.rsplit_once(' ')).filter_map(|(k, n)| Some((k, n.parse().ok()?))).collect();
        let worse: Vec<String> = lines
            .filter_map(|(k, n)| {
                let before = old.get(k.as_str()).copied().unwrap_or(0);
                (n > before).then(|| format!("  {k}: {before} -> {n}"))
            })
            .collect();
        if !worse.is_empty() {
            println!("\nTables with more failures than before:\n{}", worse.join("\n"));
        }
        worse.is_empty()
    }
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { s.chars().take(max).chain("...".chars()).collect() }
}
