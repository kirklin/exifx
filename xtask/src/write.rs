// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of written files, and of the output for combinations of options.
//!
//! The tests are made by tools/testing/write.pl from the tag tables of ExifTool. Both programs
//! run them in `-stay_open` mode in several processes. Only checksums of the results of
//! ExifTool are kept, and a test that fails is run again to show what is different.

use crate::session::Session;
use crate::util;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

const USAGE: &str = "\
Usage: cargo xtask write [OPTIONS] [TEXT]

Writes files with ExifTool and exifx, and compares the files and what is printed. With TEXT,
only tests are run whose name contains it (\"Canon::ShotInfo\"), or the test with this number
from the list of failures (\"#1a2b3c4d\").

  -k, --kind NAME      only this kind of test (may be repeated):
                       tags     every writable tag with several values
                       types    every file type with every kind of change
                       options  combinations of options for reading
                       input    files with values, such as CSV, JSON and track logs
  -f, --file TEXT      only tests with a file whose name contains this (may be repeated)
      --all            use all values (some of them are only used for a part of the tags
                       otherwise)
      --seed N         make another selection of values
  -n, --max N          number of failures to list (default 20)
      --show [N]       show the first N lines that differ for each of them (default 10). This also
                       shows what differs if ExifTool is run again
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
      --reference      only get the results of ExifTool
      --refresh        run ExifTool again for the selected tests
      --list WHAT      only list the tests for which the result of ExifTool is \"unstable\" (not
                       always the same) or \"alone\" (depends on the commands before it), or the
                       tags that are \"unwritten\" (not changed by any test)

The tests and the results of ExifTool are kept in the directory given by the environment
variable EXIFX_CONFORM, or in target/conform.";

/// Part of the tests with optional values that are used in the normal run, in percent.
const SELECTED: u64 = 25;

/// Time limit for one command.
const LIMIT: Duration = Duration::from_secs(20);

/// Number of tests that a process runs before it is started again, so that memory and state
/// don't grow without limit.
const BLOCK: usize = 500;

#[derive(Default)]
struct Opts {
    text: Option<String>,
    kinds: Vec<String>,
    files: Vec<String>,
    all: bool,
    seed: u64,
    max: usize,
    show: usize,
    view: bool,
    save: Option<PathBuf>,
    baseline: Option<PathBuf>,
    bin: Option<PathBuf>,
    release: bool,
    jobs: usize,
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
            "--view" => o.view = true,
            "--save" => o.save = Some(it.next()?.into()),
            "--baseline" => o.baseline = Some(it.next()?.into()),
            "--bin" => o.bin = Some(it.next()?.into()),
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            "--reference" => o.reference = true,
            "--refresh" => o.refresh = true,
            "--list" => o.list = Some(it.next()?.clone()),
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
    let work = util::work_dir();
    crate::conform::prepare(&work.join("corpus"));
    let program = match &o.bin {
        _ if o.reference || o.list.is_some() => None,
        Some(b) => Some(b.canonicalize().unwrap_or_else(|_| b.clone())),
        None => match util::build(None, o.release) {
            Some(b) => Some(b),
            None => return false,
        },
    };
    let Some(dir) = generate(&o) else { return false };
    let texts = read_parts(&dir.join("parts"));
    let sources = Sources::new(&dir, &work.join("corpus"));
    let (tests, skipped) = collect(&o, &texts, &sources);
    if tests.is_empty() {
        eprintln!("There is no such test");
        return false;
    }
    let dirs = Dirs::new(&dir, &work.join("corpus"));
    let started = Instant::now();
    let cache = Cache::load(&work.join("write"));
    let known = reference(&o, &tests, &cache, &dirs);
    let Some(program) = program else {
        match &o.list {
            Some(what) => list(what, &tests, &known),
            None => summary_of_reference(&tests, &known),
        }
        if o.view {
            let command = || exiftool(0);
            for t in tests.iter().step_by((tests.len() / o.max.max(1)).max(1)) {
                let alone = t.alone() || known.get(&t.key).is_some_and(|r| r.flags & ALONE != 0);
                let r = Runner::new(dirs.worker("perl"), &command).run(t, alone);
                println!("\n#{:08x} {} ({}): {}", t.key >> 32, t.name, t.file_type, command_line(t));
                print!("{}{}", String::from_utf8_lossy(&r.out), String::from_utf8_lossy(&r.err));
                r.files.iter().for_each(|(name, (d, a))| println!("{name}: {} bytes {a}", d.len()));
            }
        }
        return true;
    };
    let mut results = Vec::new();
    if !(o.view && o.text.as_deref().is_some_and(|t| t.starts_with('#'))) {
        results = run_all(&o, &tests, &dirs, &|| exifx(&program), &|i| {
            known.get(&tests[i].key).is_none_or(|r| r.flags & UNSTABLE != 0)
        });
        let changed = dirs.damaged();
        if !changed.is_empty() {
            println!("exifx has changed files that it should only read: {}", changed.join(", "));
        }
    }
    let ok = Report { o: &o, tests: &tests, known: &known, results: &results, skipped }.print(started.elapsed());
    details(&o, &tests, &known, &results, &dirs, &program);
    ok
}

//------------------------------------------------------------------------------
// tests

/// Files with tests, and the files to be changed that were made for them.
fn generate(o: &Opts) -> Option<PathBuf> {
    let scripts = util::root().join("tools/testing");
    let mut depends: Vec<PathBuf> = util::files_below(&scripts)
        .into_iter()
        .filter(|f| f.extension().is_some_and(|e| e == "pm") || f.file_stem().is_some_and(|s| s == "write"))
        .collect();
    depends.sort();
    let depends: Vec<&Path> = depends.iter().map(PathBuf::as_path).collect();
    util::generated("write-tests", &depends, false, |dir| {
        println!("Making the tests (this is only done once)");
        util::perl()
            .arg(scripts.join("write.pl"))
            .arg(util::exiftool_dir())
            .arg(util::work_dir().join("corpus"))
            .arg(dir)
            .arg(o.jobs.to_string())
            .status()
            .is_ok_and(|s| s.success())
    })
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
    fn alone(&self) -> bool {
        self.setup.split(' ').any(|s| s == "alone")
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
    hashes: HashMap<String, u64>,
}

impl Sources {
    fn new(dir: &Path, corpus: &Path) -> Sources {
        let mut hashes = HashMap::new();
        for (name, dir) in [("src", dir.join("src")), ("images", corpus.join("images")), ("extra", corpus.join("extra"))] {
            for f in util::files_below(&dir) {
                let Ok(rel) = f.strip_prefix(&dir) else { continue };
                let content = std::fs::read(&f).unwrap_or_default();
                hashes.insert(format!("{name}/{}", rel.display()), util::hash(&content));
            }
        }
        Sources { hashes }
    }

    /// Identifies a test by what is done, including the content of the files.
    fn key(&self, setup: &str, args: &str) -> u64 {
        let mut h = util::hash(setup.as_bytes()) ^ util::hash(args.as_bytes()).rotate_left(1);
        let end = |c: char| matches!(c, '\t' | ' ' | '~' | '=' | '<' | '}' | ')' | '\'' | '"');
        for text in [setup, args] {
            for dir in ["src/", "images/", "extra/"] {
                for (i, _) in text.match_indices(dir) {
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
    let number = o.text.as_deref().and_then(|t| u64::from_str_radix(t.strip_prefix('#')?, 16).ok());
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
            if number.is_none() {
                if o.text.as_deref().is_some_and(|t| !name.contains(t)) {
                    continue;
                }
                if !o.files.is_empty() && !o.files.iter().any(|f| setup.contains(f.as_str()) || args.contains(f.as_str())) {
                    continue;
                }
            }
            let key = sources.key(setup, args);
            if number.is_some_and(|n| n != key >> 32) || !seen.insert(key) {
                continue;
            }
            let selected = o.all || what == "T" || number.is_some() || {
                (key ^ o.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd) >> 32 & 0xffff
                    < SELECTED * 0x10000 / 100
            };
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
// running a program

/// Directories where the tests run.
struct Dirs {
    /// Removed at the end
    root: PathBuf,
    src: PathBuf,
    corpus: PathBuf,
}

impl Dirs {
    fn new(dir: &Path, corpus: &Path) -> Dirs {
        let root = std::env::temp_dir().join(format!("exifx-write-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        let d = Dirs { root: root.canonicalize().unwrap_or(root), src: dir.join("src"), corpus: corpus.into() };
        // (copies, because a mistake in exifx could damage them)
        for (name, from) in [("src", &d.src), ("images", &d.corpus.join("images")), ("extra", &d.corpus.join("extra"))] {
            let to = d.root.join(name);
            let _ = std::fs::create_dir_all(&to);
            for f in util::files_below(from) {
                let Ok(rel) = f.strip_prefix(from) else { continue };
                let dst = to.join(rel);
                let _ = std::fs::create_dir_all(dst.parent().unwrap_or(&to));
                if std::fs::copy(&f, &dst).is_ok() {
                    let _ = util::set_test_date(&dst);
                }
            }
        }
        d
    }

    /// Names of the files that aren't the same as before.
    fn damaged(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (name, from) in [("src", self.src.clone()), ("images", self.corpus.join("images"))] {
            let dir = self.root.join(name);
            for f in util::files_below(&from) {
                let Ok(rel) = f.strip_prefix(&from) else { continue };
                if std::fs::read(dir.join(rel)).ok() != std::fs::read(&f).ok() {
                    out.push(format!("{name}/{}", rel.display()));
                }
            }
        }
        out
    }

    /// A directory with the source files and an empty directory "out".
    fn worker(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        let _ = std::fs::create_dir_all(dir.join("out"));
        let _ = std::fs::create_dir_all(self.root.join("home"));
        for name in ["src", "images", "extra"] {
            let link = dir.join(name);
            if !link.exists() {
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(self.root.join(name), &link);
            }
        }
        dir
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Command for ExifTool. The number changes the order of hashes in Perl.
fn exiftool(hash_seed: u32) -> Command {
    let mut c = util::perl();
    let path = c.get_program().to_os_string();
    c = Command::new(path);
    c.arg(util::exiftool_dir().join("exiftool"));
    c.env_clear().env("PERL_HASH_SEED", hash_seed.to_string()).env("PERL_PERTURB_KEYS", hash_seed.to_string());
    c
}

fn exifx(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.env_clear();
    c
}

fn environment(c: &mut Command, dir: &Path) {
    c.current_dir(dir)
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir.with_file_name("home"))
        .env("TZ", util::TIME_ZONE)
        .env("LC_ALL", "C");
}

/// What a program did.
#[derive(Default)]
struct Outcome {
    out: Vec<u8>,
    err: Vec<u8>,
    /// Files by name, with their attributes
    files: BTreeMap<String, (Vec<u8>, String)>,
    end: Option<String>,
}

impl Outcome {
    /// Checksums of what is printed, and of the files.
    fn hashes(&self) -> (u64, u64) {
        let mut text = self.out.clone();
        text.push(0);
        text.extend(&self.err);
        text.extend(self.end.iter().flat_map(|e| e.bytes()));
        let mut files = Vec::new();
        for (name, (content, attributes)) in &self.files {
            files.extend(format!("{name}\0{attributes}\0{:x}\n", util::hash(content)).as_bytes());
        }
        (util::hash(&text), util::hash(&files))
    }
}

/// A place where tests are run, with the program that is running there.
struct Runner<'a> {
    dir: PathBuf,
    command: &'a (dyn Fn() -> Command + Sync),
    session: Option<Session>,
    /// Number of commands that were run in this session, and number of the session in the tests
    count: usize,
    number: usize,
}

impl<'a> Runner<'a> {
    fn new(dir: PathBuf, command: &'a (dyn Fn() -> Command + Sync)) -> Runner<'a> {
        Runner { dir, command, session: None, count: 0, number: 0 }
    }

    fn run(&mut self, t: &Test, alone: bool) -> Outcome {
        self.prepare(t);
        if self.number != t.session || self.count >= BLOCK {
            self.session = None;
            self.number = t.session;
        }
        let mut o = Outcome::default();
        for args in t.commands() {
            let p = if alone { self.run_alone(&args) } else { self.run_open(&args) };
            o.out.extend(p.out);
            o.err.extend(p.err);
            if p.end.is_some() {
                o.end = p.end;
                break;
            }
        }
        self.collect(&mut o);
        o
    }

    /// Make the files that are changed by a test.
    fn prepare(&self, t: &Test) {
        for item in t.setup.split(' ') {
            let Some((to, from)) = item.split_once('=') else { continue };
            let mut parts = from.split('~');
            let from = self.dir.join(parts.next().unwrap_or(""));
            let to = self.dir.join(to);
            let _ = std::fs::create_dir_all(to.parent().unwrap_or(&self.dir));
            let mut content = std::fs::read(&from).unwrap_or_default();
            for change in parts {
                edit(&mut content, change);
            }
            let _ = std::fs::write(&to, content);
            let _ = util::set_test_date(&to);
        }
    }

    fn run_open(&mut self, args: &[Vec<u8>]) -> crate::session::Printed {
        if self.session.is_none() {
            self.count = 0;
            let mut c = (self.command)();
            environment(&mut c, &self.dir);
            match Session::start(c, &self.dir.with_extension("err")) {
                Ok(s) => self.session = Some(s),
                Err(e) => return crate::session::Printed { end: Some(e.to_string()), ..Default::default() },
            }
        }
        self.count += 1;
        let Some(s) = &mut self.session else { return crate::session::Printed::default() };
        // (the exit status is only available this way)
        let status: [&[u8]; 2] = [b"-echo4", b"{status ${status}}"];
        let p = s.run(args.iter().map(Vec::as_slice).chain(status), LIMIT);
        if p.end.is_some() {
            self.session = None;
        }
        p
    }

    fn run_alone(&self, args: &[Vec<u8>]) -> crate::session::Printed {
        use std::os::unix::ffi::OsStrExt;
        let mut c = (self.command)();
        environment(&mut c, &self.dir);
        c.args(args.iter().map(|a| std::ffi::OsStr::from_bytes(a)));
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        match crate::conform::output(c, LIMIT) {
            Some((status, out, err)) => {
                let end = (!status.starts_with("exit status")).then(|| format!("the program ended ({status})"));
                let mut err = err;
                err.extend(format!("{{{}}}\n", status.replace("exit status:", "status")).as_bytes());
                crate::session::Printed { out, err, end }
            }
            None => crate::session::Printed { end: Some("takes too long".into()), ..Default::default() },
        }
    }

    /// Get the files that were written, and remove them.
    fn collect(&self, o: &mut Outcome) {
        let dir = self.dir.join("out");
        for v in [&mut o.out, &mut o.err] {
            if v.windows(12).any(|w| w == b"exifx-write-") {
                *v = crate::conform::replace(v, self.dir.as_os_str().as_encoded_bytes(), b"DIR");
            }
        }
        o.err = without_perl_warnings(&o.err);
        hide_current_time(&mut o.out);
        hide_current_time(&mut o.err);
        let files = util::files_below(&dir);
        for f in &files {
            let Ok(rel) = f.strip_prefix(&dir) else { continue };
            let content = std::fs::read(f).unwrap_or_default();
            o.files.insert(rel.to_string_lossy().into_owned(), (content, attributes(f)));
            let _ = std::fs::remove_file(f);
        }
        if std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
        }
    }
}

/// Attributes of a file that can be set: the date unless it is the current date, and permissions.
fn attributes(f: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let Ok(m) = std::fs::symlink_metadata(f) else { return String::new() };
    let mut s = String::new();
    if let Ok(t) = m.modified() {
        let age = SystemTime::now().duration_since(t).unwrap_or(Duration::MAX);
        if age > Duration::from_secs(3600) {
            let secs = t.duration_since(SystemTime::UNIX_EPOCH).map_or(-1, |d| d.as_secs() as i64);
            s += &format!("modified {secs} ");
        }
    }
    let mode = m.permissions().mode() & 0o7777;
    if mode != 0o644 {
        s += &format!("mode {mode:o} ");
    }
    if m.file_type().is_symlink() {
        s += &format!("link to {}", std::fs::read_link(f).unwrap_or_default().display());
    }
    s
}

/// Change the content of a file: "cut:SIZE", "set:POSITION:HEX", "del:POSITION:SIZE" or
/// "ins:POSITION:HEX".
fn edit(d: &mut Vec<u8>, change: &str) {
    let f: Vec<&str> = change.split(':').collect();
    let number = |i: usize| f.get(i).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
    let bytes = |i: usize| -> Vec<u8> {
        let s = f.get(i).copied().unwrap_or("");
        (0..s.len() / 2).filter_map(|k| u8::from_str_radix(s.get(2 * k..2 * k + 2)?, 16).ok()).collect()
    };
    let at = number(1).min(d.len());
    match f[0] {
        "cut" => d.truncate(at),
        "del" => drop(d.drain(at..(at + number(2)).min(d.len()))),
        "ins" => drop(d.splice(at..at, bytes(2))),
        "set" => {
            let b = bytes(2);
            let end = (at + b.len()).min(d.len());
            let n = end - at;
            d[at..end].copy_from_slice(&b[..n]);
        }
        _ => {}
    }
}

/// Replace dates of today, such as "2026:12:22 14:10:15-05:00", since files that are written
/// have the current date.
fn hide_current_time(text: &mut Vec<u8>) {
    let days = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400);
    // (it may be another day in other time zones)
    let near: Vec<[u8; 10]> = (days.saturating_sub(1)..=days + 1).map(date).collect();
    let digits = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit() || matches!(c, b':' | b'.')).count();
    let mut i = 0;
    while let Some(k) = text[i..].windows(10).position(|w| near.iter().any(|d| d == w)) {
        let start = i + k;
        let mut end = start + 10;
        if matches!(text.get(end), Some(b' ' | b'T')) {
            end += 1 + digits(&text[end + 1..]);
            match text.get(end) {
                Some(b'Z') => end += 1,
                Some(b'+' | b'-') => end += 1 + digits(&text[end + 1..]),
                _ => {}
            }
        }
        text.splice(start..end, *b"NOW");
        i = start + 3;
    }
}

/// Date for a number of days since 1970, such as "2026:12:22".
fn date(days: u64) -> [u8; 10] {
    let leap = |y: u64| y % 4 == 0 && y % 100 != 0 || y % 400 == 0;
    let (mut year, mut left) = (1970, days);
    while left >= if leap(year) { 366 } else { 365 } {
        left -= if leap(year) { 366 } else { 365 };
        year += 1;
    }
    let mut month = 1;
    for n in [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if left < n {
            break;
        }
        left -= n;
        month += 1;
    }
    let mut out = [b':'; 10];
    out.iter_mut().zip(format!("{year:04}:{month:02}:{:02}", left + 1).bytes()).for_each(|(a, b)| *a = b);
    out
}

/// Remove warnings of Perl about the code of ExifTool, which aren't part of its messages
/// ("Use of uninitialized value $x in addition (+) at .../Exif.pm line 123.").
fn without_perl_warnings(err: &[u8]) -> Vec<u8> {
    let is_warning = |l: &[u8]| {
        let l = String::from_utf8_lossy(l);
        let Some((_, end)) = l.rsplit_once(" line ") else { return false };
        l.contains(" at ") && end.starts_with(|c: char| c.is_ascii_digit()) && (l.contains(".pm line") || l.contains(".pl line") || l.contains("exiftool line") || l.contains("(eval "))
    };
    if !err.windows(6).any(|w| w == b" line ") {
        return err.to_vec();
    }
    err.split_inclusive(|&c| c == b'\n').filter(|l| !is_warning(l)).flatten().copied().collect()
}

//------------------------------------------------------------------------------
// results of ExifTool

/// Checksums of the result of a test.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Record {
    text: u64,
    files: u64,
    flags: u64,
}

/// ExifTool doesn't always give the same result.
const UNSTABLE: u64 = 1;
/// The result depends on what was done before, so a process is started just for this test.
const ALONE: u64 = 2;
/// A file was written that isn't just a copy.
const WRITTEN: u64 = 4;

/// Results of ExifTool. The file is only extended, so that several processes can use it.
struct Cache {
    path: PathBuf,
    records: HashMap<u64, Record>,
}

impl Cache {
    fn load(dir: &Path) -> Cache {
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join(format!("results-{}", util::exiftool_version()));
        let data = std::fs::read(&path).unwrap_or_default();
        let mut records = HashMap::with_capacity(data.len() / 32);
        for r in data.chunks_exact(32) {
            let n = |i: usize| u64::from_le_bytes(r[i * 8..i * 8 + 8].try_into().unwrap_or_default());
            records.insert(n(0), Record { text: n(1), files: n(2), flags: n(3) });
        }
        Cache { path, records }
    }

    fn add(&self, new: &[(u64, Record)]) {
        let mut data = Vec::with_capacity(new.len() * 32);
        for (key, r) in new {
            for n in [*key, r.text, r.files, r.flags] {
                data.extend(n.to_le_bytes());
            }
        }
        // (one call, so that records aren't mixed with those of others)
        let file = std::fs::File::options().create(true).append(true).open(&self.path);
        if let Err(e) = file.and_then(|mut f| f.write_all(&data)) {
            eprintln!("{}: {e}", self.path.display());
        }
    }
}

/// Get the results of ExifTool for all tests.
fn reference(o: &Opts, tests: &[Test], cache: &Cache, dirs: &Dirs) -> HashMap<u64, Record> {
    let mut known = HashMap::with_capacity(tests.len());
    let mut missing = Vec::new();
    for (i, t) in tests.iter().enumerate() {
        match cache.records.get(&t.key) {
            Some(r) if !o.refresh => drop(known.insert(t.key, *r)),
            _ => missing.push(i),
        }
    }
    if missing.is_empty() {
        return known;
    }
    println!("Getting the results of ExifTool for {} tests", missing.len());
    let started = Instant::now();
    // (in parts, so that not everything is lost if this is interrupted)
    for part in missing.chunks(40_000) {
        let new = record(o, tests, part, dirs);
        cache.add(&new);
        known.extend(new);
    }
    println!("({:.0} s)", started.elapsed().as_secs_f64());
    known
}

/// Run ExifTool twice, in different order, to see if the results are reproducible.
fn record(o: &Opts, tests: &[Test], which: &[usize], dirs: &Dirs) -> Vec<(u64, Record)> {
    let progress = Progress::new(which.len() * 2);
    let texts = Mutex::new(HashMap::new());
    let run = |order: &[usize], seed: u32| {
        let command = move || exiftool(seed);
        let blocks: Vec<&[usize]> = order.chunks(BLOCK / 4).collect();
        let runners: Vec<Mutex<Option<Runner>>> = (0..o.jobs).map(|_| Mutex::new(None)).collect();
        let results = util::parallel(blocks.len(), o.jobs, |b, worker| {
            let mut runner = runners[worker].lock().unwrap();
            let runner = runner.get_or_insert_with(|| Runner::new(dirs.worker(&format!("perl{worker}")), &command));
            let mut out = Vec::new();
            for &i in blocks[b] {
                let result = runner.run(&tests[i], tests[i].alone());
                let (text, files) = result.hashes();
                if o.show > 0 {
                    texts.lock().unwrap().insert((seed, i), [&result.out[..], &result.err].concat());
                }
                out.push((i, Record { text, files, flags: if is_written(&result) { WRITTEN } else { 0 } }));
            }
            progress.add(blocks[b].len());
            out
        });
        results.into_iter().flatten().collect::<HashMap<usize, Record>>()
    };
    let first = run(which, 0);
    // (a result that contains the current time is different in the next second)
    std::thread::sleep(Duration::from_millis(1100));
    let reverse: Vec<usize> = which.iter().rev().copied().collect();
    let second = run(&reverse, 1);
    let differs: Vec<usize> = which.iter().copied().filter(|i| first.get(i) != second.get(i)).collect();
    if o.show > 0 {
        println!("{} results aren't the same when ExifTool runs again in another order", differs.len());
        for i in differs.iter().step_by((differs.len() / o.max.max(1)).max(1)) {
            println!("{}", command_line(&tests[*i]));
            let texts = texts.lock().unwrap();
            if let (Some(a), Some(b)) = (texts.get(&(0, *i)), texts.get(&(1, *i))) {
                for (c, line) in crate::conform::diff_lines(a, b).iter().take(o.show) {
                    println!("    {c} {}", String::from_utf8_lossy(line));
                }
            }
        }
    }
    // does the result depend on other tests, or on something else?
    let run_alone = |seed: u32| {
        util::parallel(differs.len(), o.jobs, |n, worker| {
            let command = move || exiftool(seed);
            let result = Runner::new(dirs.worker(&format!("perl{worker}")), &command).run(&tests[differs[n]], true);
            let (text, files) = result.hashes();
            Record { text, files, flags: ALONE | if is_written(&result) { WRITTEN } else { 0 } }
        })
    };
    let mut results = first;
    if !differs.is_empty() {
        let first = run_alone(0);
        std::thread::sleep(Duration::from_millis(1100));
        for ((i, mut a), b) in differs.iter().zip(first).zip(run_alone(1)) {
            if a != b {
                a.flags |= UNSTABLE;
            }
            results.insert(*i, a);
        }
    }
    results.into_iter().map(|(i, r)| (tests[i].key, r)).collect()
}

/// Has ExifTool written a file with changes?
fn is_written(o: &Outcome) -> bool {
    // (messages are printed to standard error for some options)
    let text = [&o.out[..], &o.err].concat();
    let text = String::from_utf8_lossy(&text);
    !o.files.is_empty() && (text.contains(" updated") && !text.contains("    0 image files updated") || text.contains(" created"))
}

/// Shows how much is done.
struct Progress {
    total: usize,
    done: AtomicUsize,
    started: Instant,
    last: Mutex<Instant>,
}

impl Progress {
    fn new(total: usize) -> Progress {
        Progress { total, done: AtomicUsize::new(0), started: Instant::now(), last: Mutex::new(Instant::now()) }
    }

    fn add(&self, n: usize) {
        let done = self.done.fetch_add(n, Ordering::Relaxed) + n;
        let Ok(mut last) = self.last.lock() else { return };
        if last.elapsed() > Duration::from_secs(10) {
            *last = Instant::now();
            println!("  {}% after {} s", done * 100 / self.total.max(1), self.started.elapsed().as_secs());
        }
    }
}

fn summary_of_reference(tests: &[Test], known: &HashMap<u64, Record>) {
    let count = |flag: u64| tests.iter().filter(|t| known.get(&t.key).is_some_and(|r| r.flags & flag != 0)).count();
    let mut formats: BTreeMap<(&str, &str), (usize, usize)> = BTreeMap::new();
    let mut names: HashMap<(&str, &str), bool> = HashMap::new();
    for t in tests {
        let written = known.get(&t.key).is_some_and(|r| r.flags & WRITTEN != 0);
        let f = formats.entry((t.kind, t.format)).or_default();
        f.0 += 1;
        f.1 += usize::from(written);
        *names.entry((t.kind, t.name)).or_default() |= written;
    }
    println!("{:32} {:>8} {:>8}", "Tests", "total", "written");
    for ((kind, format), (n, written)) in &formats {
        println!("{:32} {n:8} {written:8}", format!("{kind} {format}"));
    }
    let tags = names.iter().filter(|((kind, _), _)| *kind == "tags");
    let written = tags.clone().filter(|(_, w)| **w).count();
    println!("\n{} tests. {written} of {} tags are written by at least one of them.", tests.len(), tags.count());
    println!(
        "{} results depend on other commands of the same process, {} are different each time.",
        count(ALONE) - count(UNSTABLE),
        count(UNSTABLE)
    );
}

/// List tests with some property.
fn list(what: &str, tests: &[Test], known: &HashMap<u64, Record>) {
    let flags = |t: &Test| known.get(&t.key).map_or(UNSTABLE, |r| r.flags);
    if what == "unwritten" {
        let written: HashSet<&str> = tests.iter().filter(|t| flags(t) & WRITTEN != 0).map(|t| t.name).collect();
        let mut seen = HashSet::new();
        for t in tests.iter().filter(|t| !written.contains(t.name) && seen.insert(t.name)) {
            println!("{} ({}): {}", t.name, t.format, command_line(t));
        }
        return;
    }
    let flag = if what == "unstable" { UNSTABLE } else { ALONE };
    for t in tests.iter().filter(|t| flags(t) & flag != 0) {
        println!("#{:08x} {} ({}): {}", t.key >> 32, t.name, t.file_type, command_line(t));
    }
}

//------------------------------------------------------------------------------
// results of exifx

/// Checksums of the results, or why there is none.
type Results = Vec<Option<(u64, u64, Option<String>)>>;

fn run_all(
    o: &Opts,
    tests: &[Test],
    dirs: &Dirs,
    command: &(dyn Fn() -> Command + Sync),
    skip: &(dyn Fn(usize) -> bool + Sync),
) -> Results {
    let block = 50;
    let runners: Vec<Mutex<Option<Runner>>> = (0..o.jobs).map(|_| Mutex::new(None)).collect();
    let results = util::parallel(tests.len().div_ceil(block), o.jobs, |b, worker| {
        let mut runner = runners[worker].lock().unwrap();
        let runner = runner.get_or_insert_with(|| Runner::new(dirs.worker(&format!("exifx{worker}")), command));
        let range = b * block..((b + 1) * block).min(tests.len());
        range
            .map(|i| {
                if skip(i) {
                    return None;
                }
                let r = runner.run(&tests[i], tests[i].alone());
                let (text, files) = r.hashes();
                Some((text, files, r.end))
            })
            .collect::<Vec<_>>()
    });
    results.into_iter().flatten().collect()
}

struct Report<'a> {
    o: &'a Opts,
    tests: &'a [Test<'a>],
    known: &'a HashMap<u64, Record>,
    results: &'a Results,
    skipped: usize,
}

impl Report<'_> {
    fn print(&self, time: Duration) -> bool {
        if self.results.is_empty() {
            return true;
        }
        let mut formats: BTreeMap<(&str, &str), (usize, usize)> = BTreeMap::new();
        let mut types: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        let (mut passed, mut total, mut unstable, mut crashed) = (HashSet::new(), 0, 0, 0);
        let (mut text_only, mut files_only) = (0, 0);
        for (t, r) in self.tests.iter().zip(self.results) {
            let (Some(k), Some((text, files, end))) = (self.known.get(&t.key), r) else {
                unstable += 1;
                continue;
            };
            let ok = k.text == *text && k.files == *files;
            total += 1;
            crashed += usize::from(end.is_some());
            text_only += usize::from(k.text != *text && k.files == *files);
            files_only += usize::from(k.text == *text && k.files != *files);
            if ok {
                passed.insert(t.key);
            }
            for c in [formats.entry((t.kind, t.format)).or_default(), types.entry(t.file_type).or_default()] {
                c.0 += usize::from(ok);
                c.1 += 1;
            }
        }
        println!("{:32} {:>7} / total", "Tests", "pass");
        for ((kind, format), c) in &formats {
            row(&format!("{kind} {format}"), *c);
        }
        if types.len() > 1 {
            println!("\n{:32} {:>7} / total", "File type", "pass");
            for (t, c) in &types {
                row(t, *c);
            }
        }
        println!("\n{} of {total} tests pass ({:.1} s)", passed.len(), time.as_secs_f64());
        let failed = total - passed.len();
        if failed > 0 {
            println!(
                "{failed} fail: only the messages differ in {text_only}, only the files in {files_only}; {crashed} crashed or took too long"
            );
        }
        if self.skipped > 0 {
            println!("{} other tests weren't selected (use --all or another --seed)", self.skipped);
        }
        if unstable > 0 {
            println!("{unstable} tests aren't used because the result of ExifTool isn't always the same");
        }
        if let Some(f) = &self.o.save {
            let mut keys: Vec<String> = passed.iter().map(|k| format!("{k:016x}\n")).collect();
            keys.sort();
            if let Err(e) = std::fs::write(f, keys.concat()) {
                eprintln!("{}: {e}", f.display());
            }
        }
        if let Some(f) = &self.o.baseline {
            let old: HashSet<u64> = std::fs::read_to_string(f)
                .unwrap_or_default()
                .lines()
                .filter_map(|l| u64::from_str_radix(l, 16).ok())
                .collect();
            let lost: Vec<&Test> =
                self.tests.iter().filter(|t| old.contains(&t.key) && !passed.contains(&t.key)).collect();
            if !lost.is_empty() {
                println!("\n{} tests passed before but fail now:", lost.len());
                for t in lost.iter().take(40) {
                    println!("  {} {} {} #{:08x}", t.kind, t.name, t.file_type, t.key >> 32);
                }
            }
            return lost.is_empty();
        }
        failed == 0
    }
}

fn row(name: &str, (pass, total): (usize, usize)) {
    println!("{name:32} {pass:7} / {total:6}{}", if pass == total { "" } else { "  *" });
}

/// Show what is different in the tests that failed.
fn details(o: &Opts, tests: &[Test], known: &HashMap<u64, Record>, results: &Results, dirs: &Dirs, program: &Path) {
    let failed: Vec<&Test> = if results.is_empty() {
        tests.iter().collect()
    } else {
        let differs = |(t, r): &(&Test, &Option<(u64, u64, Option<String>)>)| match (known.get(&t.key), r) {
            (Some(k), Some((text, files, _))) => k.text != *text || k.files != *files,
            _ => false,
        };
        tests.iter().zip(results).filter(differs).map(|(t, _)| t).collect()
    };
    if failed.is_empty() {
        return;
    }
    let reference = || exiftool(0);
    let tested = || exifx(program);
    let mut perl = Runner::new(dirs.worker("perl"), &reference);
    let mut rust = Runner::new(dirs.worker("exifx"), &tested);
    let alone = |t: &Test| t.alone() || known.get(&t.key).is_some_and(|r| r.flags & ALONE != 0);
    if o.view {
        let t = failed[0];
        view(t, &perl.run(t, alone(t)), &rust.run(t, alone(t)), dirs);
        return;
    }
    // failures for different tags are more interesting than for different values
    let mut seen = HashSet::new();
    let (mut list, rest): (Vec<&Test>, Vec<&Test>) = failed.iter().partition(|t| seen.insert((t.kind, t.format, t.name)));
    list.extend(rest);
    let step = (list.len() / o.max.max(1)).max(1);
    println!();
    for t in list.iter().step_by(step).take(o.max) {
        println!("FAIL #{:08x} {} {} {} ({}): {}", t.key >> 32, t.kind, t.name, t.file_type, t.format, command_line(t));
        if o.show > 0 {
            let (want, got) = (perl.run(t, alone(t)), rust.run(t, alone(t)));
            print!("{}", difference(&want, &got, o.show));
        }
    }
    if failed.len() > o.max {
        println!("... and {} others (use -n to see more)", failed.len() - o.max);
    }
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

/// Description of the first differences.
fn difference(want: &Outcome, got: &Outcome, max: usize) -> String {
    let mut s = String::new();
    if let Some(e) = &got.end {
        s += &format!("    {e}\n");
    }
    for (name, a, b) in [("stdout", &want.out, &got.out), ("stderr", &want.err, &got.err)] {
        if a == b {
            continue;
        }
        s += &format!("    {name}:\n");
        let lines = crate::conform::diff_lines(a, b);
        for (c, line) in lines.iter().take(max) {
            let line: String = String::from_utf8_lossy(line).chars().take(300).collect();
            s += &format!("    {c} {line}\n");
        }
        if lines.len() > max {
            s += "    ...\n";
        }
    }
    let names: std::collections::BTreeSet<&String> = want.files.keys().chain(got.files.keys()).collect();
    for name in names {
        let (a, b) = match (want.files.get(name), got.files.get(name)) {
            (Some(a), Some(b)) => (a, b),
            (a, _) => {
                s += &format!("    {name}: only written by {}\n", if a.is_some() { "ExifTool" } else { "exifx" });
                continue;
            }
        };
        if a.1 != b.1 {
            s += &format!("    {name}: attributes \"{}\" and \"{}\"\n", a.1, b.1);
        }
        if a.0 != b.0 {
            s += &format!("    {name}: ");
            s += &crate::conform::first_byte(&a.0, &b.0);
        }
    }
    s
}

/// Show everything about a test.
fn view(t: &Test, want: &Outcome, got: &Outcome, dirs: &Dirs) {
    println!("#{:08x} {} {} {} ({})", t.key >> 32, t.kind, t.name, t.file_type, t.format);
    println!("{}\n", command_line(t));
    println!("ExifTool:\n{}{}", String::from_utf8_lossy(&want.out), String::from_utf8_lossy(&want.err));
    if want.out == got.out && want.err == got.err && got.end.is_none() {
        println!("exifx prints the same");
    } else {
        println!("exifx:\n{}{}", String::from_utf8_lossy(&got.out), String::from_utf8_lossy(&got.err));
    }
    print!("{}", difference(want, got, 0));
    // keep the files, and compare what ExifTool shows for them
    let keep = util::root().join("target/write");
    let _ = std::fs::remove_dir_all(&keep);
    for (dir, o) in [("exiftool", want), ("exifx", got)] {
        for (name, (content, _)) in &o.files {
            let f = keep.join(dir).join(name);
            let _ = std::fs::create_dir_all(f.parent().unwrap_or(&keep));
            let _ = std::fs::write(&f, content);
        }
    }
    println!("\nThe files are in {}", keep.display());
    let runner = Runner::new(dirs.worker("view"), &|| exiftool(0));
    for (name, a) in &want.files {
        let Some(b) = got.files.get(name).filter(|b| b.0 != a.0) else { continue };
        println!("\nDifferences of {name} (exiftool -v3 -U):");
        let mut dumps = Vec::new();
        for content in [&a.0, &b.0] {
            let f = runner.dir.join("out").join(name);
            let _ = std::fs::create_dir_all(f.parent().unwrap_or(&keep));
            let _ = std::fs::write(&f, content);
            let args = ["-v3".into(), "-U".into(), format!("out/{name}").into_bytes()];
            dumps.push(runner.run_alone(&args).out);
        }
        for (c, line) in crate::conform::diff_lines(&dumps[0], &dumps[1]).iter().take(200) {
            println!("{c} {}", String::from_utf8_lossy(line));
        }
    }
}
