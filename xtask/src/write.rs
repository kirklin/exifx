// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of written files, and of the output for combinations of options.
//!
//! The tests are made by tools/testing/write.pl from the tag tables of ExifTool. Both programs
//! run them in `-stay_open` mode in several processes. Only checksums of the results of
//! ExifTool are kept, and a test that fails is run again to show what is different.

mod photos;
mod reference;
mod report;
mod run;
mod sessions;

use crate::util;
use reference::{Cache, Record, reference};
use report::Report;
use run::{Dirs, Progress, Runner, blocks, exifx};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

const USAGE: &str = "\
Usage: cargo xtask write [OPTIONS] [TEXT]...

Writes files with ExifTool and exifx, and compares the files and what is printed. With TEXT,
only tests are run whose name contains it (\"Canon::ShotInfo\"), or the tests with these numbers
from the list of failures (\"#1a2b3c4d\").

  -k, --kind NAME      only this kind of test (may be repeated):
                       tags     every writable tag with several values
                       types    every file type with every kind of change
                       options  combinations of options for reading
                       input    files with values, such as CSV, JSON and track logs
                       photos   changes of the photos in the directory EXIFX_PHOTOS (these
                                tests only run if this kind is given)
  -f, --file TEXT      only tests with a file whose name contains this (may be repeated)
      --all            use all values (some of them are only used for a part of the tags
                       otherwise)
      --seed N         make another selection of values
  -n, --max N          number of failures to list (default 20)
      --show [N]       show the first N lines that differ for each of them (default 10). This also
                       shows what differs if ExifTool is run again
      --group          list the kinds of differences, the most common first, instead of tests
      --view           show everything about the first test that fails, or about the test with
                       the given number: the commands, the messages, the first byte that
                       differs, and the differences of the files as shown by exiftool -v3
      --save FILE      save the list of tests that pass
      --baseline FILE  fail if a test in this list doesn't pass any more, instead of on any
                       failure
      --bin FILE       program to test (built from the workspace by default)
      --release        test the release build
  -j, --jobs N         number of processes (default: EXIFX_JOBS, or two thirds of the
                       processors)
      --sessions       compare both programs while each runs 500 commands in one process, and find
                       out which earlier command is the reason for a difference
      --reference      only get the results of ExifTool (and print them with --view)
      --refresh        run ExifTool again for the selected tests
      --list WHAT      only list the tests for which the result of ExifTool is \"unstable\" (not
                       always the same), \"alone\" (depends on the commands before it), \"module\"
                       (a Perl module isn't installed) or \"died\" (Perl stops with an error), or
                       the tags that are \"unwritten\" (not changed by any test) or \"missing\"
                       (there is no file for them)

The tests and the results of ExifTool are kept in the directory given by the environment
variable EXIFX_CONFORM, or in target/conform.";

/// Part of the tests with optional values that are used in the normal run, in percent.
const SELECTED: u64 = 20;

#[derive(Default)]
struct Opts {
    /// Parts of names
    texts: Vec<String>,
    /// Numbers of tests
    numbers: Vec<u64>,
    kinds: Vec<String>,
    files: Vec<String>,
    all: bool,
    seed: u64,
    max: usize,
    show: usize,
    group: bool,
    view: bool,
    save: Option<PathBuf>,
    baseline: Option<PathBuf>,
    bin: Option<PathBuf>,
    release: bool,
    jobs: usize,
    sessions: bool,
    reference: bool,
    refresh: bool,
    list: Option<String>,
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts { max: 20, seed: 1, jobs: util::jobs(), ..Opts::default() };
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-k" | "--kind" => o.kinds.push(it.next()?.clone()),
            "-f" | "--file" => o.files.push(it.next()?.clone()),
            "--all" => o.all = true,
            "--seed" => o.seed = it.next()?.parse().ok()?,
            "-n" | "--max" => o.max = it.next()?.parse().ok()?,
            "--show" => {
                o.show = 10;
                if let Some(n) = it.peek().and_then(|n| n.parse().ok()) {
                    o.show = n;
                    it.next();
                }
            }
            "--group" => o.group = true,
            "--view" => o.view = true,
            "--save" => o.save = Some(it.next()?.into()),
            "--baseline" => o.baseline = Some(it.next()?.into()),
            "--bin" => o.bin = Some(it.next()?.into()),
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            "--sessions" => o.sessions = true,
            "--reference" => o.reference = true,
            "--refresh" => o.refresh = true,
            "--list" => o.list = Some(it.next()?.clone()),
            s if s.starts_with('-') => return None,
            s => match s.strip_prefix('#') {
                Some(n) => o.numbers.push(u64::from_str_radix(n, 16).ok()?),
                None => o.texts.push(s.into()),
            },
        }
    }
    Some(o)
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let work = util::work_dir();
    let corpus = work.join("corpus");
    crate::conform::prepare(&corpus);
    let program = match &o.bin {
        _ if o.reference || o.list.is_some() => None,
        Some(b) => Some(b.canonicalize().unwrap_or_else(|_| b.clone())),
        None => match util::build(None, o.release) {
            Some(b) => Some(b),
            None => return false,
        },
    };
    let Some((dir, extra)) = generate(&corpus) else { return false };
    let mut input = vec![("src", dir.join("src")), ("extra", extra)];
    input.extend(["images", "arg_files", "fmt_files", "config_files"].map(|n| (n, corpus.join(n))));
    let missing = std::fs::read_to_string(dir.join("missing.txt")).unwrap_or_default();
    if o.list.as_deref() == Some("missing") {
        print!("{missing}");
        return true;
    }
    let mut texts = read_parts(&dir.join("parts"));
    if o.kinds.iter().any(|k| k == "photos") {
        let Some((root, names)) = crate::photos::find() else { return false };
        texts.push(("photos".into(), photos::make(&names)));
        input.push(("photos", root));
    }
    let (tests, skipped) = collect(&o, &texts, &Sources::new(&input));
    if tests.is_empty() {
        eprintln!("There is no such test");
        return false;
    }
    let dirs = Dirs::new(&input);
    if let (true, Some(program)) = (o.sessions, &program) {
        return sessions::compare(&o, &tests, &dirs, program);
    }
    let cache = Cache::load(&work.join("write"));
    let mut known = reference(&o, &tests, &cache, &dirs);
    let Some(program) = program else {
        match &o.list {
            Some(what) => reference::list(what, &tests, &known),
            None => reference::summary(&tests, &known, missing.lines().count()),
        }
        if o.view {
            report::view_reference(&o, &tests, &known, &dirs);
        }
        return true;
    };
    let started = Instant::now();
    let one = o.view && !o.numbers.is_empty();
    let mut results = if one { Vec::new() } else { run_all(&o, &tests, &known, &dirs, &program) };
    let failed = failed(&tests, &known, &results);
    known.extend(reference::check(&o, &failed, &cache, &dirs));
    let random = accept_random(&o, &tests, &known, &cache, &dirs, &mut results);
    let time = started.elapsed();
    let r =
        Report { o: &o, tests: &tests, known: &known, results: &results, dirs: &dirs, program: &program, skipped };
    let ok = one || r.print(time);
    if random > 0 {
        println!("{random} of the results are random in ExifTool, and that of exifx is one of them");
    }
    r.details();
    ok
}

//------------------------------------------------------------------------------
// tests

/// Make the tests, and the files to be changed. Returns the directory with these, and the one
/// with files that are made for all tag tables.
fn generate(corpus: &Path) -> Option<(PathBuf, PathBuf)> {
    let extra = synthetic_files(corpus);
    let scripts = util::root().join("tools/testing");
    let mut depends: Vec<PathBuf> = util::files_below(&scripts)
        .into_iter()
        .filter(|f| f.extension().is_some_and(|e| e == "pm") || f.file_stem().is_some_and(|s| s == "write"))
        .collect();
    depends.sort();
    depends.extend(util::files_below(&extra));
    let depends: Vec<&Path> = depends.iter().map(PathBuf::as_path).collect();
    let dir = util::generated("write-tests", &depends, false, |dir| {
        println!("Making the tests (this is only done once)");
        util::perl()
            .arg(scripts.join("write.pl"))
            .arg(util::exiftool_dir())
            .args([corpus, &extra, dir])
            .status()
            .is_ok_and(|s| s.success())
    })?;
    Some((dir, extra))
}

/// Files with all known tags, made by "cargo xtask synth".
fn synthetic_files(corpus: &Path) -> PathBuf {
    let dirs = std::fs::read_dir(corpus.join("extra")).into_iter().flatten().flatten().map(|e| e.path());
    let mut dirs: Vec<PathBuf> = dirs.filter(|d| d.join("complete").exists()).collect();
    dirs.sort_by_key(|d| std::fs::metadata(d).and_then(|m| m.modified()).ok());
    dirs.pop().unwrap_or_else(|| corpus.join("extra"))
}

/// Read all files with tests: kind of the tests and content.
fn read_parts(dir: &Path) -> Vec<(String, String)> {
    let read = |f: PathBuf| {
        let kind = f.file_name()?.to_str()?.split('-').next()?.to_string();
        Some((kind, std::fs::read_to_string(&f).ok()?))
    };
    util::files_below(dir).into_iter().filter_map(read).collect()
}

struct Test<'a> {
    kind: &'a str,
    /// Metadata format, or kind of change
    format: &'a str,
    /// Type of the file
    file_type: &'a str,
    name: &'a str,
    /// What to do before: files to copy, or special conditions
    setup: &'a str,
    /// Arguments, separated by tabs
    args: &'a str,
    key: u64,
    /// A new process is started when this number changes
    session: usize,
}

impl Test<'_> {
    /// Commands with their arguments.
    fn commands(&self) -> Vec<Vec<Vec<u8>>> {
        let args = self.args.split('\t').map(unescape);
        let mut out = vec![Vec::new()];
        for a in args {
            if a == b"-execute" {
                out.push(Vec::new());
            } else if let Some(c) = out.last_mut() {
                c.push(a);
            }
        }
        out
    }

    /// Is a process started just for this test?
    fn is_alone(&self) -> bool {
        // (this tag has the ID of a field of another tag, and it is written at another place if the
        // fields of that tag have been used before)
        let is_ambiguous = self.name == "XMP::crs:LookName";
        let needs_process = |s: &str| s == "alone" || s.starts_with("stdin=");
        is_ambiguous || self.setup.split(' ').any(needs_process) || self.writes_structure()
    }

    /// Is the value of a tag a structure? ExifTool remembers how its fields are written. If the
    /// fields of another structure of the same type are used for the first time after that, they
    /// are written at the wrong place ("Error finding parent structure").
    fn writes_structure(&self) -> bool {
        self.args.split('\t').any(|a| a.starts_with('-') && (a.contains("={") || a.contains("=[")))
    }

    /// Is the result different each time in a way that can't be recognized? (This is the case for the
    /// length of the time that was needed to read a file.)
    fn is_unstable(&self) -> bool {
        self.args.contains("RequestAll") && self.args.contains("=length")
    }

    /// File for standard input.
    fn input(&self) -> Option<&str> {
        self.setup.split(' ').find_map(|s| s.strip_prefix("stdin="))
    }
}

/// Decode a field of a line.
fn unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 == b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        i += 2;
        match b[i - 1] {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'x' => {
                let hex = s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
                out.extend(hex);
                i += 2;
            }
            c => out.push(c),
        }
    }
    out
}

/// Checksums of the files that are read by the tests.
struct Sources {
    /// Start of the names, such as "images/"
    dirs: Vec<String>,
    hashes: HashMap<String, u64>,
}

impl Sources {
    fn new(input: &[(&'static str, PathBuf)]) -> Sources {
        let mut hashes = HashMap::new();
        for (name, dir) in input {
            for f in util::files_below(dir) {
                let Ok(rel) = f.strip_prefix(dir) else { continue };
                let content = std::fs::read(&f).unwrap_or_default();
                hashes.insert(format!("{name}/{}", rel.display()), util::hash(&content));
            }
        }
        Sources { dirs: input.iter().map(|(name, _)| format!("{name}/")).collect(), hashes }
    }

    /// Identifies a test by what is done, including the content of the files.
    fn key(&self, setup: &str, args: &str) -> u64 {
        let mut h = util::hash(setup.as_bytes()) ^ util::hash(args.as_bytes()).rotate_left(1);
        let end = |c: char| matches!(c, '\t' | ' ' | '~' | '=' | '<' | '}' | ')' | '\'' | '"');
        for text in [setup, args] {
            for dir in &self.dirs {
                for (i, _) in text.match_indices(dir.as_str()) {
                    let name = text[i..].split(end).next().unwrap_or("");
                    if let Some(x) = self.hashes.get(name) {
                        h = (h.rotate_left(5) ^ x).wrapping_mul(0x0100_0000_01b3);
                    }
                }
            }
        }
        h
    }
}

/// Get the tests for a run, and the number of those that aren't used.
fn collect<'a>(o: &Opts, texts: &'a [(String, String)], sources: &Sources) -> (Vec<Test<'a>>, usize) {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let (mut skipped, mut session) = (0, 0);
    for (kind, text) in texts {
        if !o.kinds.is_empty() && !o.kinds.contains(kind) {
            continue;
        }
        let (mut format, mut file_type) = ("", "");
        session += 1;
        for line in text.lines() {
            if line == "S" {
                session += 1;
                continue;
            }
            let mut f = line.splitn(5, '\t');
            let (Some(what), Some(a), Some(b)) = (f.next(), f.next(), f.next()) else { continue };
            if what == "F" {
                (format, file_type) = (a, b);
                continue;
            }
            let (name, setup) = (a, b);
            let Some(args) = line.get(what.len() + name.len() + setup.len() + 3..) else { continue };
            let uses = |f: &String| setup.contains(f.as_str()) || args.contains(f.as_str());
            let wanted = (o.texts.is_empty() || o.texts.iter().any(|t| name.contains(t.as_str())))
                && (o.files.is_empty() || o.files.iter().any(uses));
            if o.numbers.is_empty() && !wanted {
                continue;
            }
            let key = sources.key(setup, args);
            let chosen = o.numbers.contains(&(key >> 32));
            if !o.numbers.is_empty() && !chosen || !seen.insert(key) {
                continue;
            }
            let random = (key ^ o.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd) >> 48;
            let selected = o.all || what == "T" || chosen || random < SELECTED * 0x10000 / 100;
            if selected {
                out.push(Test { kind, format, file_type, name, setup, args, key, session });
            } else {
                skipped += 1;
            }
        }
    }
    (out, skipped)
}

//------------------------------------------------------------------------------
// running the program to test

/// Checksums of the results, with the reason if the program ended. None for tests that aren't
/// used because there is no reliable result of ExifTool.
type Results = Vec<Option<(u64, u64, Option<String>)>>;

fn run_all(o: &Opts, tests: &[Test], known: &HashMap<u64, Record>, dirs: &Dirs, program: &Path) -> Results {
    let blocks = blocks(tests, 50, |t| t.session);
    let (command, reference) = (|| exifx(program), || run::exiftool(0));
    let runners: Vec<Mutex<Option<Runner>>> = (0..o.jobs).map(|_| Mutex::new(None)).collect();
    println!("Running {} tests", tests.len());
    let progress = Progress::new(tests.len());
    let results = util::parallel(blocks.len(), o.jobs, |b, worker| {
        let mut runner = runners[worker].lock().unwrap_or_else(|e| e.into_inner());
        let runner = runner.get_or_insert_with(|| Runner::new(dirs.worker(&format!("exifx{worker}")), &command));
        let mut perl = None;
        let mut run = |t: &Test| {
            let k = known.get(&t.key)?;
            // (ExifTool has also run this test together with the others, and those after it may
            // depend on that)
            if !t.is_alone() && (k.is_alone() || !k.is_usable(t)) {
                runner.run(t, false);
            }
            if k.has_died() {
                runner.restart();
            }
            if !k.is_usable(t) {
                return None;
            }
            let alone = t.is_alone() || k.is_alone();
            let mut r = runner.run(t, alone);
            if !alone && r.hashes() != (k.text, k.files) {
                // (the result may depend on earlier commands of the process, which aren't always the
                // same, and the recorded one is that of a new process)
                let other = runner.run(t, true);
                if other.hashes() == (k.text, k.files) || !reference::has_short_session(t, tests) {
                    r = other;
                }
            }
            let (mut text, files) = r.hashes();
            if text != k.text && r.hash_without_warnings() == k.text {
                // this isn't a difference if ExifTool causes warnings of Perl, too
                let dir = || dirs.worker(&format!("perl{worker}"));
                let perl = perl.get_or_insert_with(|| Runner::new(dir(), &reference));
                if perl.run(t, alone).is_warned {
                    text = k.text;
                }
            }
            Some((text, files, r.end))
        };
        progress.add(blocks[b].len());
        blocks[b].iter().map(&mut run).collect::<Vec<_>>()
    });
    results.into_iter().flatten().collect()
}

/// The tests with a result that isn't the known one of ExifTool. (Those that ended early aren't among them.)
fn failed<'a, 't>(tests: &'a [Test<'t>], known: &HashMap<u64, Record>, results: &Results) -> Vec<&'a Test<'t>> {
    let is_wrong = |t: &Test, r: &Option<(u64, u64, Option<String>)>| match (r, known.get(&t.key)) {
        (Some((text, files, None)), Some(k)) => (*text, *files) != (k.text, k.files),
        _ => false,
    };
    tests.iter().zip(results).filter(|(t, r)| is_wrong(t, r)).map(|(t, _)| t).collect()
}

/// Accept results that are different from those of ExifTool, but that ExifTool has if its hashes have
/// another order. Returns the number of these tests.
fn accept_random<'t>(
    o: &Opts,
    tests: &'t [Test],
    known: &HashMap<u64, Record>,
    cache: &Cache,
    dirs: &Dirs,
    results: &mut Results,
) -> usize {
    /// Trying other orders is slow, and pointless if something is wrong in general.
    const MOST: usize = 500;
    let mut wrong = Vec::new();
    for (t, r) in tests.iter().zip(results) {
        if let (Some((text, files, None)), Some(k)) = (r, known.get(&t.key))
            && (*text, *files) != (k.text, k.files)
        {
            wrong.push((t, k, text, files));
        }
    }
    if wrong.len() > MOST {
        return 0;
    }
    let with_others = |&(t, k, ..): &(&'t Test, &Record, _, _)| {
        let is_alone = t.is_alone() || k.is_alone() || !reference::has_short_session(t, tests);
        let before = tests.iter().filter(|b| !is_alone && b.session == t.session && !b.is_alone());
        (t, before.take_while(|b| b.key != t.key).collect())
    };
    let others = reference::other_results(o, &wrong.iter().map(with_others).collect::<Vec<_>>(), cache, dirs);
    let mut count = 0;
    for (t, k, text, files) in wrong {
        let Some(others) = others.get(&t.key) else { continue };
        let is_ok = |own: u64, known: u64, get: fn(&(u64, u64)) -> u64| {
            own == known || reference::is_random(others.iter().map(get), own)
        };
        if is_ok(*text, k.text, |r| r.0) && is_ok(*files, k.files, |r| r.1) {
            if o.show > 0 {
                let what = if *files == k.files { "messages" } else { "files" };
                println!("Random {what} #{:08x} {}, {}: {}", t.key >> 32, t.name, t.kind, command_line(t));
            }
            (*text, *files) = (k.text, k.files);
            count += 1;
        }
    }
    count
}

/// The commands of a test, as they would be typed.
fn command_line(t: &Test) -> String {
    let words = |args: Vec<Vec<u8>>| {
        let w: Vec<String> = args.iter().map(|a| crate::conform::quote(&String::from_utf8_lossy(a))).collect();
        w.join(" ")
    };
    let commands: Vec<String> = t.commands().into_iter().map(words).collect();
    let setup = if t.setup == "-" { String::new() } else { format!("[{}] ", t.setup) };
    setup + &commands.join(" -execute ")
}
