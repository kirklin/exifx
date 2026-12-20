// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of all tags that are found in files, one by one. The two programs that list
//! the tags are tools/testing/dump.pl and crates/exifx/examples/testtools/dump.rs.
//!
//! This shows better than the output of the command line (`cargo xtask conform`) which tags
//! are wrong, and it is much faster since one process reads many files.

use crate::util;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Options that all tasks with files have.
pub const OPTIONS: &str = "\
  -n, --max N          show the N tags with the most differences (default 20)
      --show N         number of examples for each of them (default 1)
      --by-table       list the results by table instead of by module
      --save FILE      save the number of differences for each table
      --baseline FILE  fail only if a table has more differences than in this file
      --release        test the release build
  -j, --jobs N         number of processes (default: EXIFX_JOBS, or two thirds of the
                       number of processors)
      --refresh        make the files and run ExifTool again
      --set SET        read the files with these options instead, such as \"all:Unknown=2,FastScan=1\";
                       the part before the colon is a name for it (may be repeated)
  TEXT                 count only tags whose TABLE::NAME contains this";

/// Seconds that exifx may take for one file. (It needs much more memory than time when something
/// is wrong, and the program `testtools` limits that, too.)
const TIME_LIMIT: u32 = 30;

/// Values for `PERL_HASH_SEED`. Files with differences are read by ExifTool a second time, with another
/// order of the keys of its hashes.
const SEEDS: [&str; 2] = ["0", "1"];

/// Reason for a missing result of exifx: ExifTool has none either.
const LEFT_OUT: &str = "left out";

/// Tags that ExifTool doesn't give in the same way each time, by file with options. Some depend on
/// the order of a hash, others are made from the address of a list in memory.
type Random = HashMap<String, HashSet<String>>;

pub struct Opts {
    pub max: usize,
    pub show: usize,
    pub by_table: bool,
    pub save: Option<PathBuf>,
    pub baseline: Option<PathBuf>,
    pub release: bool,
    pub jobs: usize,
    pub refresh: bool,
    pub sets: Vec<String>,
    pub text: Option<String>,
}

impl Opts {
    pub fn new() -> Opts {
        Opts {
            max: 20,
            show: 1,
            by_table: false,
            save: None,
            baseline: None,
            release: false,
            jobs: util::jobs(),
            refresh: false,
            sets: Vec::new(),
            text: None,
        }
    }

    /// Parse one of the common options. Returns false if it isn't one, or a value is missing.
    pub fn parse<'a>(&mut self, arg: &str, it: &mut impl Iterator<Item = &'a String>) -> bool {
        let mut number = |to: &mut usize| it.next().and_then(|n| n.parse().ok()).map(|n| *to = n).is_some();
        match arg {
            "-n" | "--max" => return number(&mut self.max),
            "--show" => return number(&mut self.show),
            "-j" | "--jobs" => return number(&mut self.jobs),
            "--by-table" => self.by_table = true,
            "--save" => return it.next().map(|f| self.save = Some(f.into())).is_some(),
            "--baseline" => return it.next().map(|f| self.baseline = Some(f.into())).is_some(),
            "--release" => self.release = true,
            "--refresh" => self.refresh = true,
            "--set" => return it.next().filter(|s| s.contains(':')).map(|s| self.sets.push(s.clone())).is_some(),
            s if s.starts_with('-') || self.text.is_some() => return false,
            s => self.text = Some(s.to_lowercase()),
        }
        true
    }
}

/// Files to read.
pub struct Files {
    pub root: PathBuf,
    /// Names relative to `root`
    pub names: Vec<String>,
    /// Sets of options, as "NAME:OPTION=VALUE,..."
    pub sets: Vec<String>,
}

/// A tag that was found in a file.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Tag<'a> {
    /// Name without the number of the copy
    name: &'a str,
    table: &'a str,
    id: &'a str,
    value: &'a str,
    print: &'a str,
    groups: &'a str,
}

/// What one of the programs found in one file with one set of options.
#[derive(Default, Clone)]
struct Found<'a> {
    keys: Vec<&'a str>,
    tags: Vec<Tag<'a>>,
    /// Warnings of Perl about the code of ExifTool
    warnings: Vec<&'a str>,
    /// Checksums of the verbose output
    verbose: Vec<&'a str>,
    /// Result of writing the file: returned value, size, checksum, and messages
    written: Vec<&'a str>,
    /// The program died, for this reason
    error: Option<&'a str>,
}

/// Number of tags, and of those that are different.
#[derive(Default, Clone, Copy)]
struct Count {
    tags: u64,
    wrong: u64,
    missing: u64,
    extra: u64,
}

struct Example {
    place: String,
    expected: String,
    got: String,
}

#[derive(Default)]
struct Report {
    files: u64,
    /// Files with the same tags for all sets of options
    same: u64,
    /// Names of the others
    differing: Vec<String>,
    tables: BTreeMap<String, Count>,
    /// By kind of difference and tag
    differences: HashMap<(&'static str, String), (u64, Vec<Example>)>,
    crashes: Vec<String>,
    /// Files for which one of the programs didn't give all results, so that they can't be compared
    incomplete: Vec<String>,
    /// Files that ExifTool can't read either
    dies: u64,
    /// Tags that are left out because ExifTool doesn't give them in the same way each time
    random: u64,
}

/// Read all files with both programs, and print a report. Returns false if there are
/// differences.
pub fn compare(o: &Opts, files: &Files) -> bool {
    let Some(program) = util::build(Some("testtools"), o.release) else { return false };
    if files.names.is_empty() {
        eprintln!("There are no such files");
        return false;
    }
    let sets = if o.sets.is_empty() { &files.sets } else { &o.sets };
    let files = &Files { root: files.root.clone(), names: files.names.clone(), sets: sets.clone() };
    let started = Instant::now();
    let cache = util::work_dir().join("dump");
    let _ = std::fs::create_dir_all(&cache);
    clean(&cache);
    let scripts = util::root().join("tools/testing");
    let mut version = util::exiftool_version().into_bytes();
    for f in ["dump.pl", "Gen.pm", "perl/ExifxTagOrder.pm"] {
        version.extend(std::fs::read(scripts.join(f)).unwrap_or_default());
    }
    let chunks: Vec<&[String]> = files.names.chunks(12).collect();
    // (the names of the files are given to the programs in another file)
    let with_list = |names: &[String], run: &dyn Fn(&Path, &Path) -> String| {
        let key = cache.join(format!("{:016x}", key(&version, files, names)));
        let list = key.with_extension(format!("{}.list", std::process::id()));
        let _ = std::fs::write(&list, names.join("\n"));
        let text = run(&list, &key);
        let _ = std::fs::remove_file(&list);
        text
    };
    let script = scripts.join("dump.pl");
    let expected = |names: &[String], seed: &str| {
        with_list(names, &|list, key| {
            let name = if seed == SEEDS[0] { "txt".into() } else { format!("{seed}.txt") };
            expected(o, files, &key.with_extension(name), list, &script, seed)
        })
    };
    let reports = util::parallel(chunks.len(), o.jobs, |i, _| {
        let want = expected(chunks[i], SEEDS[0]);
        let read = |files: &Files, names: &[String]| {
            with_list(names, &|list, _| tested(files, &program, list, names, TIME_LIMIT))
        };
        let got = without_endless(files, &want, read(files, chunks[i]), &read);
        let mut r = Report::default();
        r.compare(o, files, chunks[i], &want, &got, &Random::new());
        if r.differing.is_empty() {
            return r;
        }
        let random = random_tags(&want, &expected(&r.differing, SEEDS[1]));
        if !random.is_empty() {
            r = Report::default();
            r.compare(o, files, chunks[i], &want, &got, &random);
        }
        r
    });
    let mut all = Report::default();
    for r in reports {
        all.add(r, o.show);
    }
    all.print(o);
    println!("The files are in {} ({:.1} s)", files.root.display(), started.elapsed().as_secs_f64());
    all.save(o)
}

/// Remove results that nobody needs any more.
fn clean(cache: &Path) {
    for e in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        let age = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a > Duration::from_secs(7 * 24 * 3600)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The results depend on the content of the files, the options and the script.
fn key(version: &[u8], files: &Files, names: &[String]) -> u64 {
    let mut data = version.to_vec();
    for s in &files.sets {
        data.extend_from_slice(s.as_bytes());
        data.push(0);
    }
    for n in names {
        data.extend_from_slice(n.as_bytes());
        data.push(0);
        data.extend(util::hash(&std::fs::read(files.root.join(n)).unwrap_or_default()).to_le_bytes());
    }
    util::hash(&data)
}

/// Result of ExifTool, from the cache if it is there.
fn expected(o: &Opts, files: &Files, cached: &Path, list: &Path, script: &Path, seed: &str) -> String {
    if !o.refresh {
        // (there may be a replacement for a missing module now)
        if let Some(text) = std::fs::read_to_string(cached).ok().filter(|t| !util::needs_module(t.as_bytes())) {
            return text;
        }
    }
    let tmp = cached.with_extension(format!("{}.tmp", std::process::id()));
    let mut c = util::perl();
    c.envs(util::perl_modules().iter().map(|(name, path)| (name, path))).env("PERL_HASH_SEED", seed);
    c.arg(script).arg(util::exiftool_dir()).arg(&files.root).arg(list).arg(&tmp).args(&files.sets);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let result = util::spawn(&mut c).and_then(Child::wait_with_output);
    let ok = result.as_ref().is_ok_and(|r| r.status.success());
    if let (Ok(r), false) = (&result, ok) {
        eprintln!("ExifTool: {} {}", r.status, String::from_utf8_lossy(&r.stderr).lines().last().unwrap_or_default());
    }
    let text = std::fs::read_to_string(&tmp).unwrap_or_default();
    // (others may be using the cache)
    if !ok || std::fs::rename(&tmp, cached).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    text
}

/// Result of exifx. The process is started again after a crash. `limit` is the time in seconds
/// that one file may take.
fn tested(files: &Files, program: &Path, list: &Path, names: &[String], limit: u32) -> String {
    let mut text = String::new();
    let mut first = 0;
    while first < names.len() {
        let mut c = Command::new(program);
        c.arg("dump").arg(&files.root).arg(list).arg(first.to_string()).args(&files.sets);
        c.env("TZ", util::TIME_ZONE).env("LC_ALL", "C").env("TIME_LIMIT", limit.to_string()).stdin(Stdio::null());
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let out = match util::spawn(&mut c).and_then(Child::wait_with_output) {
            Ok(out) => out,
            Err(e) => {
                eprintln!("{}: {e}", program.display());
                break;
            }
        };
        let part = String::from_utf8_lossy(&out.stdout);
        first += part.lines().filter(|l| l.starts_with("F\t")).count();
        text.push_str(&part);
        if out.status.success() {
            break;
        }
        // (99: the reason has been printed)
        if out.status.code() != Some(99) {
            let message = String::from_utf8_lossy(&out.stderr);
            // the name of the thread isn't interesting
            let message = message.lines().find(|l| !l.is_empty()).unwrap_or_default();
            let name = names.get(first).map_or("", |n| n.as_str());
            text.push_str(&format!("F\t{name}\nX\t{}: {message}\n", out.status));
            first += 1;
        }
    }
    text
}

/// The verbose output of some damaged files is endless, since they have directories that contain
/// themselves. ExifTool is stopped then, and exifx needs too much memory for all of it. Read
/// such files once more, with those sets of options that ExifTool has results for.
fn without_endless(files: &Files, want: &str, got: String, read: &dyn Fn(&Files, &[String]) -> String) -> String {
    let (expected, found) = (parse(want), parse(&got));
    let mut text = String::new();
    for (file, sets) in &found {
        let has_failed = |s: &&String| {
            let name = s.split(':').next().unwrap_or_default();
            expected.get(file).and_then(|f| f.get(name)).is_some_and(|f| f.error.is_some())
        };
        let (failed, others): (Vec<&String>, Vec<&String>) = files.sets.iter().partition(has_failed);
        if failed.is_empty() || sets.get("").is_none_or(|f| f.error.is_none()) {
            continue;
        }
        let names = [file.to_string()];
        let sets = others.into_iter().cloned().collect();
        text += &read(&Files { root: files.root.clone(), names: names.to_vec(), sets }, &names);
        for name in failed.iter().filter_map(|s| s.split(':').next()) {
            text += &format!("S\t{name}\nX\t{LEFT_OUT}\n");
        }
    }
    drop((expected, found));
    if text.is_empty() { got } else { replace(&got, &text) }
}

/// Replace the results of some files with new ones.
fn replace(old: &str, new: &str) -> String {
    let again: HashSet<&str> = new.lines().filter_map(|l| l.strip_prefix("F\t")).collect();
    let mut is_old = false;
    let kept = old.split_inclusive('\n').filter(|l| {
        if let Some(file) = l.strip_prefix("F\t") {
            is_old = again.contains(file.trim_end());
        }
        !is_old
    });
    kept.collect::<String>() + new
}

/// Split the output into files and sets of options.
fn parse(text: &str) -> HashMap<&str, BTreeMap<&str, Found<'_>>> {
    let mut out: HashMap<&str, BTreeMap<&str, Found>> = HashMap::new();
    let (mut file, mut set) = ("", "");
    for line in text.lines() {
        let Some((kind, rest)) = line.split_once('\t') else { continue };
        match kind {
            "F" => {
                (file, set) = (rest, "");
                out.entry(file).or_default();
                continue;
            }
            "S" => set = rest,
            _ => {}
        }
        let found = out.entry(file).or_default().entry(set).or_default();
        match kind {
            "T" => {
                let mut f = rest.split('\t');
                let mut next = || f.next().unwrap_or("");
                let key = next();
                let name = key.split_once(" (").map_or(key, |(n, _)| n);
                found.keys.push(key);
                found.tags.push(Tag { name, table: next(), id: next(), value: next(), print: next(), groups: next() });
            }
            "P" => found.warnings = rest.split('\t').collect(),
            "V" => found.verbose = rest.split('\t').collect(),
            "W" => found.written = rest.split('\t').collect(),
            "X" => found.error = Some(rest),
            _ => {}
        }
    }
    out
}

/// Find the tags that are different in two results of ExifTool.
fn random_tags(first: &str, second: &str) -> Random {
    let first = parse(first);
    let mut random = Random::new();
    for (file, sets) in parse(second) {
        for (set, found) in sets {
            let Some(first) = first.get(file).and_then(|f| f.get(set)) else { continue };
            let (a, b) = (first.by_kind(), found.by_kind());
            let differs = |kind: &&String| a.get(*kind) != b.get(*kind);
            let kinds: HashSet<String> = a.keys().chain(b.keys()).filter(differs).cloned().collect();
            if !kinds.is_empty() {
                random.insert(place(file, set), kinds);
            }
        }
    }
    random
}

/// A file with a set of options, for the report.
fn place(file: &str, set: &str) -> String {
    format!("{file} ({set})")
}

impl<'a> Found<'a> {
    fn by_kind(&self) -> HashMap<String, Vec<&'a str>> {
        let mut kinds: HashMap<String, Vec<&str>> = HashMap::new();
        for t in &self.tags {
            kinds.entry(t.kind()).or_default().extend([t.id, t.value, t.print, t.groups]);
        }
        for w in self.warnings.iter().map(|w| message(w)) {
            kinds.entry(general_warning(w)).or_default().push(w);
        }
        kinds
    }

    /// Leave out some kinds of tags. Returns their number.
    fn without(&self, kinds: &HashSet<String>) -> (Found<'a>, u64) {
        let mut found = Found { tags: Vec::new(), keys: Vec::new(), ..self.clone() };
        found.warnings.retain(|w| !kinds.contains(&general_warning(message(w))));
        for t in self.tags.iter().filter(|t| !kinds.contains(&t.kind())) {
            found.tags.push(*t);
            // (the numbers of the copies depend on the tags that were left out)
            found.keys.push(t.name);
        }
        let n = self.tags.len() - found.tags.len();
        (found, n as u64)
    }
}

impl Report {
    fn compare(&mut self, o: &Opts, files: &Files, names: &[String], want: &str, got: &str, random: &Random) {
        let (want, got) = (parse(want), parse(got));
        let none = BTreeMap::new();
        for name in names {
            let (want, got) = (want.get(name.as_str()).unwrap_or(&none), got.get(name.as_str()).unwrap_or(&none));
            self.files += 1;
            // (a set without a name is for the whole file)
            if let Some(e) = got.get("").and_then(|f| f.error) {
                self.crashes.push(format!("{name}: {e}"));
                continue;
            }
            if want.len() != files.sets.len() || got.len() != want.len() {
                self.incomplete.push(name.clone());
                continue;
            }
            let mut same = true;
            for (set, w) in want {
                let place = place(name, set);
                let Some(g) = got.get(set) else { continue };
                if let Some(e) = g.error.filter(|e| *e != LEFT_OUT) {
                    self.crashes.push(format!("{place}: {e}"));
                    same = false;
                } else if w.error.is_some() {
                    self.dies += 1;
                } else if let Some(kinds) = random.get(&place) {
                    let ((w, n), (g, _)) = (w.without(kinds), g.without(kinds));
                    self.random += n;
                    same &= self.compare_set(o, &place, &w, &g);
                } else {
                    same &= self.compare_set(o, &place, w, g);
                }
            }
            if same {
                self.same += 1;
            } else {
                self.differing.push(name.clone());
            }
        }
    }

    /// Compare what was found with one set of options.
    fn compare_set<'a>(&mut self, o: &Opts, place: &str, want: &'a Found<'a>, got: &'a Found<'a>) -> bool {
        let wanted = |t: &Tag| match &o.text {
            Some(text) => format!("{}::{}", t.table, t.name).to_lowercase().contains(text.as_str()),
            None => true,
        };
        if want.verbose != got.verbose {
            if o.text.is_none() {
                let sums = |f: &'a Found| f.verbose.iter().skip(1);
                let same = sums(want).zip(sums(got)).take_while(|(a, b)| a == b).count();
                let lines = |f: &Found| format!("{} lines", f.verbose.first().unwrap_or(&"0"));
                let place = format!("{place} after line {}", same * 50);
                self.difference(o, "verbose", "(verbose output)".into(), &place, lines(want), lines(got));
            }
            return false;
        }
        if want.written != got.written {
            // the result, the size and checksum of the file, and the messages
            let part = |f: &Found| f.written.iter().take(3).copied().collect::<Vec<_>>().join(" ");
            let messages = |f: &'a Found| f.written.get(3..).unwrap_or_default();
            let (a, b) = (messages(want), messages(got));
            if a != b {
                let first = a.iter().find(|m| !b.contains(m)).or_else(|| b.iter().find(|m| !a.contains(m)));
                let label = first.map_or("(order of the messages)".into(), |m| general(m));
                self.difference(o, "message", label, place, a.join("; "), b.join("; "));
            } else {
                self.difference(o, "written", "(contents of the file)".into(), place, part(want), part(got));
            }
            return false;
        }
        let mut same = true;
        for (is_missing, a, b) in [(true, want, got), (false, got, want)] {
            let others: HashSet<&str> = b.warnings.iter().map(|w| message(w)).collect();
            for w in a.warnings.iter().filter(|w| !others.contains(message(w))) {
                same = false;
                let (kind, expected, got) = match is_missing {
                    true => ("missing", w.to_string(), String::new()),
                    false => ("extra", String::new(), w.to_string()),
                };
                self.difference(o, kind, general_warning(w), place, expected, got);
            }
        }
        for t in want.tags.iter().filter(|t| wanted(t)) {
            self.tables.entry(t.table.into()).or_default().tags += 1;
        }
        // take out those that are the same, then those with the same identity
        let mut rest: HashMap<Tag, Vec<usize>> = HashMap::new();
        for (i, t) in got.tags.iter().enumerate().rev() {
            rest.entry(*t).or_default().push(i);
        }
        let mut is_same = |t: &&Tag<'a>| rest.get_mut(t).and_then(Vec::pop).is_some();
        let left: Vec<Tag> = want.tags.iter().filter(|t| !is_same(t)).copied().collect();
        let mut rest: Vec<usize> = rest.into_values().flatten().collect();
        rest.sort_unstable();
        let mut others: HashMap<(&str, &str, &str), Vec<Tag>> = HashMap::new();
        for t in rest.iter().rev().map(|i| got.tags[*i]) {
            others.entry(t.identity()).or_default().push(t);
        }
        same &= left.is_empty() && others.is_empty();
        for t in &left {
            let other = others.get_mut(&t.identity()).and_then(Vec::pop);
            if !wanted(t) {
                continue;
            }
            let label = t.label();
            let count = self.tables.entry(t.table.into()).or_default();
            let Some(g) = other else {
                count.missing += 1;
                self.difference(o, "missing", label, place, t.describe(), String::new());
                continue;
            };
            count.wrong += 1;
            let (kind, a, b) = if t.value != g.value {
                ("value", t.value, g.value)
            } else if t.print != g.print {
                ("print", t.print, g.print)
            } else {
                ("groups", t.groups, g.groups)
            };
            let from = if kind == "print" { format!("{} = ", t.value) } else { String::new() };
            self.difference(o, kind, label, place, format!("{from}{a}"), format!("{from}{b}"));
        }
        for t in others.values().flatten().filter(|t| wanted(t)) {
            self.tables.entry(t.table.into()).or_default().extra += 1;
            self.difference(o, "extra", t.label(), place, String::new(), t.describe());
        }
        if same && want.keys != got.keys && o.text.is_none() {
            same = false;
            let i = want.keys.iter().zip(&got.keys).position(|(a, b)| a != b).unwrap_or(0);
            let list = |f: &Found| f.keys.iter().skip(i).take(4).copied().collect::<Vec<_>>().join(", ");
            let table = want.tags.get(i).map_or("", |t| t.table);
            self.difference(o, "order", format!("{table}::*"), place, list(want), list(got));
        }
        same
    }

    fn difference(&mut self, o: &Opts, kind: &'static str, tag: String, place: &str, expected: String, got: String) {
        let e = self.differences.entry((kind, tag)).or_default();
        e.0 += 1;
        if e.1.len() < o.show {
            e.1.push(Example { place: place.into(), expected, got });
        }
    }

    fn add(&mut self, other: Report, show: usize) {
        self.files += other.files;
        self.same += other.same;
        self.dies += other.dies;
        self.random += other.random;
        self.crashes.extend(other.crashes);
        self.incomplete.extend(other.incomplete);
        for (k, c) in other.tables {
            self.tables.entry(k).or_default().add(c);
        }
        for (k, (n, examples)) in other.differences {
            let e = self.differences.entry(k).or_default();
            e.0 += n;
            e.1.extend(examples);
            e.1.truncate(show);
        }
    }

    fn print(&self, o: &Opts) {
        let mut list: Vec<_> = self.differences.iter().collect();
        list.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(b.0)));
        for ((kind, tag), (n, examples)) in list.iter().take(o.max) {
            println!("{n:7} {kind}: {tag}");
            for e in examples {
                println!("          {}", e.place);
                for (sign, text) in [('-', &e.expected), ('+', &e.got)] {
                    if !text.is_empty() {
                        println!("            {sign} {}", shorten(text, 300));
                    }
                }
            }
        }
        if list.len() > o.max {
            println!("... and {} other differences (use -n to see more)", list.len() - o.max);
        }
        if !self.crashes.is_empty() {
            println!("\nCrashes: {}", self.crashes.len());
            for c in self.crashes.iter().take(o.max.max(5)) {
                println!("  {}", shorten(c, 300));
            }
        }
        let mut groups: BTreeMap<&str, Count> = BTreeMap::new();
        let mut all = Count::default();
        for (table, c) in &self.tables {
            let name = if o.by_table { table } else { table.split("::").next().unwrap_or(table) };
            groups.entry(name).or_default().add(*c);
            all.add(*c);
        }
        let head = if o.by_table { "Table" } else { "Module" };
        println!("\n{head:36}{:>10}{:>10}{:>10}{:>10}{:>10}", "Tags", "Right", "Wrong", "Missing", "Extra");
        for (name, c) in groups.iter().filter(|(_, c)| c.failed() > 0) {
            c.print(name);
        }
        all.print("All");
        let good = groups.values().filter(|c| c.failed() == 0).count();
        println!("\n{good} of {} {} have no differences", groups.len(), if o.by_table { "tables" } else { "modules" });
        println!("{} of {} files are the same", self.same, self.files);
        if let Some(name) = self.incomplete.first() {
            println!("There are no results for {} files, such as {name}", self.incomplete.len());
        }
        if self.dies > 0 {
            println!("ExifTool dies or takes too long for {} of the results", self.dies);
        }
        if self.random > 0 {
            println!("{} tags are left out because ExifTool gives other values each time", self.random);
        }
    }

    /// Save or compare the number of differences.
    fn save(&self, o: &Opts) -> bool {
        if let Some(f) = &o.save {
            let lines = self.tables.iter().filter(|(_, c)| c.failed() > 0);
            let text: String = lines.map(|(t, c)| format!("{t} {}\n", c.failed())).collect();
            if let Err(e) = std::fs::write(f, text) {
                eprintln!("{}: {e}", f.display());
            }
        }
        let complete = self.crashes.is_empty() && self.incomplete.is_empty();
        let Some(f) = &o.baseline else { return complete && self.differences.is_empty() };
        let old = std::fs::read_to_string(f).unwrap_or_default();
        let old: HashMap<&str, u64> =
            old.lines().filter_map(|l| l.rsplit_once(' ')).filter_map(|(k, n)| Some((k, n.parse().ok()?))).collect();
        let worse = |(t, c): &(&String, &Count)| c.failed() > old.get(t.as_str()).copied().unwrap_or(0);
        let worse: Vec<_> = self.tables.iter().filter(worse).collect();
        if !worse.is_empty() {
            println!("\nTables with more differences than before:");
        }
        for (t, c) in &worse {
            println!("  {t}: {} -> {}", old.get(t.as_str()).copied().unwrap_or(0), c.failed());
        }
        worse.is_empty() && complete
    }
}

impl<'a> Tag<'a> {
    /// Is this a warning or an error of ExifTool?
    fn is_message(&self) -> bool {
        self.table == "Extra" && matches!(self.name, "Warning" | "Error")
    }

    /// Two tags with the same identity should also have the same values.
    fn identity(&self) -> (&'a str, &'a str, &'a str) {
        // (a different message isn't the same one with a wrong value)
        (self.name, self.table, if self.is_message() { self.value } else { self.id })
    }

    /// Tags that are left out together if ExifTool gives other ones each time.
    fn kind(&self) -> String {
        if self.is_message() { self.label() } else { format!("{}::{}", self.table, self.name) }
    }

    /// Name for the report. All unknown tags of a table are together, and so are messages that
    /// differ only in numbers and quoted values.
    fn label(&self) -> String {
        if self.is_message() {
            return format!("{}::{}: {}", self.table, self.name, general(self.value.trim_start_matches('s')));
        }
        let hex = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_hexdigit());
        let name = match self.name.split_once("_0x") {
            Some((n, id)) if hex(id) => format!("{n}_0x*"),
            _ => self.name.into(),
        };
        format!("{}::{name}", self.table)
    }

    fn describe(&self) -> String {
        let print = if self.print == "=" { String::new() } else { format!(" = {}", self.print) };
        format!("{}{print} [{}]", self.value, self.groups)
    }
}

impl Count {
    fn failed(&self) -> u64 {
        self.wrong + self.missing + self.extra
    }

    fn add(&mut self, c: Count) {
        self.tags += c.tags;
        self.wrong += c.wrong;
        self.missing += c.missing;
        self.extra += c.extra;
    }

    fn print(&self, name: &str) {
        let right = self.tags - self.wrong - self.missing;
        println!("{name:36}{:>10}{right:>10}{:>10}{:>10}{:>10}", self.tags, self.wrong, self.missing, self.extra);
    }
}

/// A warning of Perl without the place where it comes from. (exifx numbers the expressions of the tag tables
/// in another way.)
fn message(warning: &str) -> &str {
    if let Some((text, _)) = warning.rsplit_once(" at (eval ").filter(|(_, place)| place.ends_with('.')) {
        return text;
    }
    warning.rsplit_once(" [").filter(|(_, place)| place.ends_with(']')).map_or(warning, |(text, _)| text)
}

/// A warning of Perl without quoted values, for the report. (The place makes it easy to find the reason.)
fn general_warning(warning: &str) -> String {
    let text = message(warning);
    let general = match text.split_once('"').and_then(|(start, rest)| Some((start, rest.rsplit_once('"')?.1))) {
        Some((start, end)) => format!("{start}\"...\"{end}"),
        None => text.into(),
    };
    format!("(Perl) {general}{}", &warning[text.len()..])
}

/// A message without the numbers and quoted values in it.
fn general(message: &str) -> String {
    let mut out = String::new();
    // (every second part is in quotation marks, except for apostrophes as in "isn't")
    for (i, part) in message.split('"').enumerate() {
        if i % 2 == 1 {
            out += "\"...\"";
            continue;
        }
        for c in part.chars() {
            if !c.is_ascii_digit() {
                out.push(c);
            } else if !out.ends_with('#') {
                out.push('#');
            }
        }
    }
    out
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { s.chars().take(max).chain("...".chars()).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process that crashes, hangs or needs too much memory must be noticed, and the files
    /// after it must still be read.
    #[test]
    fn test_problems() {
        let program = util::build(Some("testtools"), false).expect("the program for the tests");
        let names = ["panic", "abort", "none", "memory", "time", "none"].map(|n| format!("test:{n}"));
        let list = std::env::temp_dir().join(format!("exifx-problems-{}", std::process::id()));
        std::fs::write(&list, names.join("\n")).expect("a temporary file");
        let files = Files { root: std::env::temp_dir(), names: names.to_vec(), sets: vec!["default:".into()] };
        let text = tested(&files, &program, &list, &names, 2);
        let _ = std::fs::remove_file(&list);

        let mut report = Report::default();
        report.compare(&Opts::new(), &files, &names, "", &text, &Random::new());
        assert_eq!((report.crashes.len(), report.incomplete.len(), report.same), (3, 3, 0), "{text}");
        let errors: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("X\t")).collect();
        assert_eq!(text.lines().filter(|l| l.starts_with("F\t")).count(), names.len(), "{text}");
        assert_eq!(errors.len(), 4, "{text}");
        assert!(errors[0].starts_with("a test"), "{text}");
        assert!(errors[1].contains("signal"), "{text}");
        assert!(errors[2].contains("signal"), "{text}");
        assert_eq!(errors[3], "takes too long", "{text}");
    }

    /// If exifx fails for a file that ExifTool can't read with one of the sets of options either, the
    /// other sets must still be compared.
    #[test]
    fn endless_output() {
        let names = ["a", "b"].map(String::from);
        let sets = ["default:", "verbose:Verbose=5"].map(String::from).to_vec();
        let files = Files { root: "".into(), names: names.to_vec(), sets };
        let tag = "T\tMake\tExif::Main\t271\tX\t=\tEXIF";
        let want = format!("F\ta\nS\tdefault\n{tag}\nS\tverbose\nX\ttimeout\nF\tb\nS\tdefault\nS\tverbose\nV\t1\t1\n");
        let got = "F\ta\nX\tsignal: 6\nF\tb\nS\tdefault\nS\tverbose\nV\t1\t1\n";
        let read = |files: &Files, names: &[String]| {
            assert_eq!((files.sets.concat(), names.concat()), ("default:".into(), "a".into()));
            format!("F\ta\nS\tdefault\n{tag}\n")
        };
        let got = without_endless(&files, &want, got.into(), &read);
        let mut report = Report::default();
        report.compare(&Opts::new(), &files, &names, &want, &got, &Random::new());
        assert_eq!((report.files, report.same, report.dies, report.crashes.len()), (2, 2, 1, 0), "{got}");
    }
}
