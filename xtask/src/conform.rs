// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of exifx with ExifTool.
//!
//! There are two kinds of tests. Option sets (`tests/conformance/sets.txt`) read each
//! file of the corpus with some options. Cases (`tests/conformance/cases/*.sh`) are
//! shell snippets that may write files, run in an empty directory.
//!
//! The results of ExifTool are kept in a cache, so they are only slow to get once.
//!
//! Tests that differ on purpose are listed in `tests/conformance/expected.txt`.

use crate::{files, synth, util};
use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const USAGE: &str = "\
Usage: cargo xtask conform [OPTIONS]

  -s, --set NAME       only this option set (may be repeated; a trailing * matches any end)
  -f, --file TEXT      only files (or cases) whose name contains this (may be repeated)
  -c, --cases          run the cases instead of the option sets
      --all            run both
  -x, --extra          read files made by `cargo xtask synth` instead of the images (a part
                       of them unless -f is used), with a few option sets unless others
                       are given
      --show [N]       show the first N lines that differ for each failure (default 10)
      --save FILE      save the list of tests that pass (only those that have some output)
      --baseline FILE  fail if a test in this list doesn't pass any more, instead of on any failure
      --bin FILE       program to test (built from the workspace by default)
      --release        test the release build
  -j, --jobs N         number of tests to run at the same time (default: EXIFX_JOBS,
                       or two thirds of the number of processors)
      --list           list the option sets and cases
      --refresh        run ExifTool again for the selected tests

The corpus and the results of ExifTool are kept in the directory given by the environment
variable EXIFX_CONFORM, or in target/conform.";

/// Option sets for generated files. There are too many files to use all, and only one of
/// `EXTRA_STEP` files is used. (`cargo xtask synth` compares the tags in all of them.)
const EXTRA_SETS: [&str; 3] = ["unknown2", "numeric", "verbose3"];
const EXTRA_STEP: usize = 5;

struct Opts {
    sets: Vec<String>,
    files: Vec<String>,
    run_sets: bool,
    run_cases: bool,
    extra: bool,
    show: usize,
    save: Option<PathBuf>,
    baseline: Option<PathBuf>,
    bin: Option<PathBuf>,
    release: bool,
    jobs: usize,
    list: bool,
    refresh: bool,
}

/// How long one test may take. (Some tests start more than a hundred programs, which takes a while on a busy
/// computer. The result of ExifTool, which has to start Perl each time, is only needed once.)
const LIMIT: Duration = Duration::from_secs(300);
const LIMIT_OF_EXIFTOOL: Duration = Duration::from_secs(600);

/// One thing to compare.
struct Test {
    group: String,
    name: String,
    kind: Kind,
}

enum Kind {
    /// Arguments, with the path of the file relative to the corpus
    Read(Vec<String>),
    /// Shell script
    Case(String),
}

/// What a program did.
#[derive(PartialEq)]
pub struct Outcome {
    /// Sections by name: "stdout", "stderr", "status" and the files that were written
    pub parts: BTreeMap<String, Vec<u8>>,
}

impl Outcome {
    /// From the exit status, standard output and standard error (`None`: it took too long).
    pub fn new(r: Option<(String, Vec<u8>, Vec<u8>)>) -> Outcome {
        let mut parts = BTreeMap::new();
        match r {
            Some((status, out, err)) => {
                parts.insert("status".into(), status.into_bytes());
                parts.insert("stdout".into(), out);
                parts.insert("stderr".into(), err);
            }
            None => {
                parts.insert("status".into(), b"TIMEOUT".to_vec());
            }
        }
        Outcome { parts }
    }

    /// Did it take too long?
    fn is_incomplete(&self) -> bool {
        self.parts.get("status").is_none_or(|s| s == b"TIMEOUT")
    }

    /// Leave out what Perl itself writes about the code of ExifTool. If there is something, then
    /// exifx may write such warnings too.
    fn remove_perl_messages(&mut self, got: &mut Outcome) {
        let Some(err) = self.parts.get_mut("stderr") else { return };
        let len = err.len();
        *err = without_perl_messages(err, false);
        let found = err.len() < len;
        if let Some(err) = got.parts.get_mut("stderr") {
            *err = without_perl_messages(err, found);
        }
    }

    /// Was a Perl module missing that ExifTool needs?
    fn needs_module(&self) -> bool {
        ["stdout", "stderr"].iter().filter_map(|k| self.parts.get(*k)).any(|v| util::needs_module(v))
    }

    /// Was nothing printed or written?
    fn is_silent(&self) -> bool {
        self.parts.iter().all(|(k, v)| k == "status" || (v.is_empty() && !k.starts_with("file ")))
    }
}

/// Result of one comparison.
struct Outcomes {
    /// Index of the test
    test: usize,
    ok: bool,
    /// Why this test may fail, if it does
    excuse: Option<String>,
    /// Description of the differences
    msg: String,
    /// ExifTool doesn't print anything, so passing this doesn't mean much
    silent: bool,
}

/// Warnings of Perl about values that the code of ExifTool doesn't expect. They say nothing about
/// the file, and depend on how the code is written.
const PERL_WARNINGS: [&str; 14] = [
    "Use of uninitialized value",
    "Wide character in ",
    "Argument \"",
    "Unescaped left brace in regex",
    "substr outside of string",
    "splice() offset past end of array",
    "Negative repeat count",
    "Malformed UTF-8 character",
    "Illegal hexadecimal digit",
    "Integer overflow in ",
    "Hexadecimal number > ",
    "Odd number of elements in ",
    "Redundant argument in ",
    "Missing argument in ",
];

/// Remove these warnings from the standard error, and the place in the code that Perl adds to
/// other messages. Warnings without a place are only removed if `all` is set.
pub fn without_perl_messages(err: &[u8], all: bool) -> Vec<u8> {
    let is_warning = |d: &[u8]| PERL_WARNINGS.iter().any(|w| d.starts_with(w.as_bytes()));
    let mut out = Vec::with_capacity(err.len());
    for line in err.split_inclusive(|b| *b == b'\n') {
        match without_place(line) {
            Some(msg) if is_warning(msg) => {}
            None if all && is_warning(line) => {}
            Some(msg) => out.extend_from_slice(&[msg, b"\n"].concat()),
            None => out.extend_from_slice(line),
        }
    }
    out
}

/// Remove the place in the code that Perl adds to messages.
pub fn without_places(err: &[u8]) -> Vec<u8> {
    let lines = err.split_inclusive(|b| *b == b'\n');
    lines.flat_map(|l| without_place(l).map_or_else(|| l.to_vec(), |msg| [msg, b"\n"].concat())).collect()
}

/// The part of a message before " at FILE line 12.", where the file is a part of ExifTool.
fn without_place(line: &[u8]) -> Option<&[u8]> {
    fn before<'a>(d: &'a [u8], text: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
        let i = d.windows(text.len()).rposition(|w| w == text)?;
        Some((&d[..i], &d[i + text.len()..]))
    }
    let is_number = |d: &[u8]| !d.is_empty() && d.iter().all(u8::is_ascii_digit);
    let line = line.strip_suffix(b"\n").unwrap_or(line).strip_suffix(b".")?;
    // (the last file that was read may follow: ", <GEN0> line 5")
    let place = match before(line, b", <") {
        Some((d, handle)) if handle.contains(&b'>') => d,
        _ => line,
    };
    let (rest, number) = before(place, b" line ")?;
    let (msg, file) = before(rest, b" at ")?;
    let is_code =
        file.starts_with(b"(eval ") || [&b".pm"[..], b".pl", b"exiftool", b"build_geolocation"].iter().any(|e| file.ends_with(e));
    (is_number(number) && is_code).then_some(msg)
}

/// A difference that is intended, from `tests/conformance/expected.txt`.
struct Difference {
    /// Name of the file or case, where `*` matches any text
    name: String,
    /// Option sets (all if there are none)
    sets: Vec<String>,
    reason: String,
}

impl Difference {
    fn list() -> Vec<Difference> {
        let file = util::root().join("tests/conformance/expected.txt");
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines().filter(|l| !l.starts_with('#')).filter_map(Difference::parse).collect()
    }

    /// Parse a line: `NAME [SET,SET]: REASON`
    fn parse(line: &str) -> Option<Difference> {
        let (head, reason) = line.split_once(": ")?;
        let (name, sets) = head.split_once('[').unwrap_or((head, ""));
        let sets = sets.trim_end_matches(']').split(',').map(|s| s.trim().to_string());
        Some(Difference {
            name: name.trim().into(),
            sets: sets.filter(|s| !s.is_empty()).collect(),
            reason: reason.trim().into(),
        })
    }

    fn is_for(&self, t: &Test) -> bool {
        let mut parts = self.name.split('*');
        let Some(mut rest) = t.name.strip_prefix(parts.next().unwrap_or("")) else { return false };
        let mut parts = parts.peekable();
        while let Some(p) = parts.next() {
            let i = if parts.peek().is_none() { rest.ends_with(p).then(|| rest.len() - p.len()) } else { rest.find(p) };
            let Some(i) = i else { return false };
            rest = &rest[i + p.len()..];
        }
        rest.is_empty() && matches(&self.sets, &t.group)
    }
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let work = util::work_dir();
    let up = util::exiftool_dir();
    let corpus = work.join("corpus");
    prepare(&corpus);
    let version = util::exiftool_version();
    let cache = work.join(if version == "13.69" { "cache".into() } else { format!("cache-{version}") });
    restore_dates(&corpus.join("images"), &cache);
    let extra = if o.extra {
        let options = files::Opts { jobs: o.jobs, ..files::Opts::new() };
        let Some(dir) = synth::generate(&options) else { return false };
        Some(dir)
    } else {
        None
    };
    let tests = collect(&o, &corpus, extra.as_deref());
    if o.list {
        let mut last = "";
        for t in &tests {
            if t.group != last {
                println!("{}", t.group);
                last = &t.group;
            }
        }
        return true;
    }
    // most tests are run by a server, and only those of the command line by the program itself
    let is_case = |t: &Test| matches!(t.kind, Kind::Case(_));
    let bin = match &o.bin {
        Some(b) => b.canonicalize().unwrap_or_else(|_| b.clone()),
        None if !tests.iter().any(is_case) => PathBuf::from("exifx"),
        None => match util::build(None, o.release) {
            Some(b) => b,
            None => return false,
        },
    };
    let server = match o.bin.is_none() && !tests.iter().all(is_case) {
        true => match util::build(Some("testserver"), o.release) {
            Some(b) => Some(b),
            None => return false,
        },
        false => None,
    };
    let reference = program(
        &work.join("bin-exiftool"),
        &format!("/usr/bin/env perl '{}'", up.join("exiftool").display()),
        &windows_command(
            &format!("cp '{}'", up.join("windows_exiftool").display()),
            &format!("PERLIO=:crlf /usr/bin/env perl '-I{}' \"-I$TOOLS/windows\"", up.join("lib").display()),
        ),
    );
    let tested = program(
        &work.join(format!("bin-{:x}", util::hash(bin.as_os_str().as_encoded_bytes()))),
        &format!("'{}'", bin.display()),
        &windows_command(&format!("ln -s '{}'", bin.display()), ""),
    );
    let started = Instant::now();
    let tmp = std::env::temp_dir().join(format!("exifx-conform-{}", std::process::id()));
    // (for generated files it is removed together with them)
    let cache = extra.as_ref().map_or(cache, |dir| dir.join(".cache"));
    let differences = Difference::list();
    let servers: Vec<Mutex<Option<Server>>> = (0..o.jobs.max(1)).map(|_| Mutex::new(None)).collect();
    let results = util::parallel(tests.len(), o.jobs, |i, worker| {
        let t = &tests[i];
        let tmp = tmp.join(worker.to_string());
        let cache = cache.join(&t.group).join(t.name.replace('/', "%"));
        let mut want = expected(t, &cache, &reference, &corpus, &tmp, o.refresh);
        let mut got = match (&t.kind, &server) {
            (Kind::Read(args), Some(bin)) => {
                let mut s = servers[worker].lock().unwrap();
                Server::run(&mut s, bin, args, |c| environment(c, &tested, &corpus, &tmp))
            }
            _ => run(t, &tested, &corpus, &tmp, &[], LIMIT),
        };
        want.remove_perl_messages(&mut got);
        let ok = want == got;
        let msg = if ok || o.show == 0 { String::new() } else { difference(&want, &got, o.show) };
        let excuse = differences.iter().find(|d| !ok && d.is_for(t)).map(|d| d.reason.clone());
        Outcomes { test: i, ok, excuse, msg, silent: want.is_silent() }
    });
    let _ = std::fs::remove_dir_all(&tmp);
    report(&o, &tests, &results, started.elapsed())
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts {
        sets: Vec::new(),
        files: Vec::new(),
        run_sets: true,
        run_cases: false,
        extra: false,
        show: 0,
        save: None,
        baseline: None,
        bin: None,
        release: false,
        jobs: util::jobs(),
        list: false,
        refresh: false,
    };
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-s" | "--set" => o.sets.push(it.next()?.clone()),
            "-f" | "--file" => o.files.push(it.next()?.clone()),
            "-c" | "--cases" => (o.run_sets, o.run_cases) = (false, true),
            "--all" => (o.run_sets, o.run_cases) = (true, true),
            "-x" | "--extra" => o.extra = true,
            "--show" => {
                o.show = 10;
                if let Some(n) = it.peek().and_then(|n| n.parse().ok()) {
                    o.show = n;
                    it.next();
                }
            }
            "--save" => o.save = Some(it.next()?.into()),
            "--baseline" => o.baseline = Some(it.next()?.into()),
            "--bin" => o.bin = Some(it.next()?.into()),
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            "--list" => o.list = true,
            "--refresh" => o.refresh = true,
            _ => return None,
        }
    }
    if o.extra && o.sets.is_empty() {
        o.sets = EXTRA_SETS.map(String::from).to_vec();
    }
    Some(o)
}

/// Directory with an `exiftool` command that runs the given program, and the command
/// `windows_exiftool` with the given text.
fn program(dir: &Path, cmd: &str, windows: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::create_dir_all(dir);
    for (name, text) in [("exiftool", format!("exec {cmd} \"$@\"\n")), ("windows_exiftool", windows.into())] {
        let f = dir.join(name);
        let text = format!("#!/bin/sh\n{text}");
        if std::fs::read_to_string(&f).ok().as_deref() != Some(&text) {
            let _ = std::fs::write(&f, text);
            let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755));
        }
    }
    dir.to_path_buf()
}

/// The command `windows_exiftool NAME ARGS...`, which runs the version for Windows under a name.
/// `copy` puts the program in another place, where it is run with `start`. A configuration file
/// lets the program believe that this is Windows (see `tools/testing/windows`).
fn windows_command(copy: &str, start: &str) -> String {
    format!(
        "name=$1; shift\nmkdir bin && {copy} \"bin/$name\"\n\
         {start} \"bin/$name\" -config \"$TOOLS/windows/windows.config\" \"$@\"\n\
         status=$?; rm -r bin; exit $status\n"
    )
}

/// Make a copy of the test images of ExifTool, with fixed dates.
pub fn prepare(corpus: &Path) {
    /// Directories of ExifTool, and their names here
    const DIRS: [(&str, &str); 5] = [
        ("t/images", "images"),
        ("config_files", "config_files"),
        ("fmt_files", "fmt_files"),
        ("arg_files", "arg_files"),
        ("t", "t"),
    ];
    if corpus.join("complete").exists() {
        return;
    }
    let up = util::exiftool_dir();
    println!("Preparing the corpus in {}", corpus.display());
    // (others may be doing the same, so the directories are renamed when they are complete)
    let tmp = corpus.with_file_name(format!(".corpus-{}", std::process::id()));
    let mut ok = true;
    for (from, to) in DIRS {
        for f in util::files_below(&up.join(from)) {
            let Ok(rel) = f.strip_prefix(up.join(from)) else { continue };
            if from == "t" && rel.starts_with("images") {
                continue;
            }
            let dst = tmp.join(to).join(rel);
            let _ = std::fs::create_dir_all(dst.parent().unwrap_or(corpus));
            if let Err(e) = std::fs::copy(&f, &dst).and_then(|_| util::set_test_date(&dst)) {
                eprintln!("{}: {e}", dst.display());
                ok = false;
            }
        }
    }
    // (the corpus may exist already with the generated files of "synth")
    let _ = std::fs::create_dir_all(corpus);
    for (_, to) in DIRS {
        ok &= std::fs::rename(tmp.join(to), corpus.join(to)).is_ok() || corpus.join(to).exists();
    }
    if ok {
        let _ = std::fs::write(corpus.join("complete"), "");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Set the dates of the images again if a program has changed them, since they are in the results. This
/// changes another date of the file, so the results of ExifTool for it are removed from the cache.
fn restore_dates(images: &Path, cache: &Path) {
    let changed = util::files_below(images).into_iter().filter(|file| !util::has_test_date(file));
    for file in changed {
        println!("The dates of {} have changed. Setting them again", file.display());
        if let Err(e) = util::set_test_date(&file) {
            eprintln!("{}: {e}", file.display());
        }
        let name = format!("images%{}", file.strip_prefix(images).unwrap_or(&file).to_string_lossy().replace('/', "%"));
        for group in std::fs::read_dir(cache).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(group.path().join(&name));
        }
    }
}

fn matches(list: &[String], name: &str) -> bool {
    list.is_empty()
        || list.iter().any(|s| match s.strip_suffix('*') {
            Some(p) => name.starts_with(p),
            None => name == s,
        })
}

/// The tests that were selected. `extra` is the directory with generated files if these are
/// used instead of the images.
fn collect(o: &Opts, corpus: &Path, extra: Option<&Path>) -> Vec<Test> {
    let mut out = Vec::new();
    let dir = util::root().join("tests/conformance");
    let wanted = |name: &str| o.files.is_empty() || o.files.iter().any(|f| name.contains(f.as_str()));
    if o.run_sets {
        let images = corpus.join("images");
        let mut files: Vec<String> = util::files_below(extra.unwrap_or(&images))
            .into_iter()
            .filter(|f| extra.is_none_or(|dir| synth::is_test_file(dir, f)))
            .filter_map(|f| Some(f.strip_prefix(corpus).ok()?.to_string_lossy().into_owned()))
            .collect();
        if extra.is_some() && o.files.is_empty() {
            files = files.into_iter().step_by(EXTRA_STEP).collect();
        }
        let text = std::fs::read_to_string(dir.join("sets.txt")).unwrap_or_default();
        for line in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let Some((head, args)) = line.split_once(':') else { continue };
            let (name, exts) = match head.split_once('[') {
                Some((n, e)) => (n.trim(), Some(e.trim_end_matches([']', ' ']))),
                None => (head.trim(), None),
            };
            if !matches(&o.sets, name) {
                continue;
            }
            for f in files.iter().filter(|f| wanted(f)) {
                let ext = f.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                if exts.is_some_and(|e| !e.split(',').any(|x| x.trim() == ext)) {
                    continue;
                }
                // (-config must be the first argument, but the position of the file is free)
                let mut a = util::shell_words(args);
                a.push(f.clone());
                out.push(Test { group: name.into(), name: f.clone(), kind: Kind::Read(a) });
            }
        }
    }
    if o.run_cases {
        for f in util::files_below(&dir.join("cases")) {
            if f.extension().is_none_or(|e| e != "sh") {
                continue;
            }
            let group = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if !matches(&o.sets, &group) {
                continue;
            }
            // each case starts with a line "### name"
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for c in text.split("\n### ").skip(1) {
                let (name, script) = c.split_once('\n').unwrap_or((c, ""));
                let name = name.trim();
                if wanted(name) || wanted(&group) {
                    out.push(Test { group: format!("case-{group}"), name: name.into(), kind: Kind::Case(script.into()) });
                }
            }
        }
    }
    out
}

/// The result of ExifTool, from the cache if it is there.
fn expected(t: &Test, cache: &Path, program: &Path, corpus: &Path, tmp: &Path, refresh: bool) -> Outcome {
    let key = match &t.kind {
        Kind::Read(a) => a.join("\0"),
        Kind::Case(s) => s.clone() + &tools_used(s),
    };
    let head = format!("exifx-conform 1 {:x}\n", util::hash(key.as_bytes()));
    if !refresh {
        let known = std::fs::read(cache).ok().and_then(|d| unpack(d.strip_prefix(head.as_bytes())?));
        // (there may be a replacement for a missing module now)
        if let Some(o) = known.filter(|o| !o.needs_module() && !o.is_incomplete()) {
            return o;
        }
    }
    let o = run(t, program, corpus, tmp, util::perl_modules(), LIMIT_OF_EXIFTOOL);
    if o.is_incomplete() {
        return o;
    }
    let mut d = head.into_bytes();
    for (k, v) in &o.parts {
        d.extend_from_slice(format!("{k}\0{}\n", v.len()).as_bytes());
        d.extend_from_slice(v);
    }
    let _ = std::fs::create_dir_all(cache.parent().unwrap_or(cache));
    // (write to a temporary name first since others may be using the cache)
    let part = cache.with_file_name(format!(".{}-{:?}", std::process::id(), std::thread::current().id()));
    if std::fs::write(&part, d).is_ok() {
        let _ = std::fs::rename(&part, cache);
    }
    o
}

/// Get the content of the scripts that a case uses, since its results depend on them as well.
fn tools_used(script: &str) -> String {
    let mut names: Vec<_> = script.split("$TOOLS/").skip(1).filter_map(|s| s.split_whitespace().next()).collect();
    names.sort();
    names.dedup();
    let tools = util::root().join("tools/testing");
    let mut files: Vec<_> = names.iter().map(|n| tools.join(n)).collect();
    if script.contains("windows_exiftool") {
        files.extend(util::files_below(&tools.join("windows")));
    }
    files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).collect()
}

fn unpack(mut d: &[u8]) -> Option<Outcome> {
    let mut parts = BTreeMap::new();
    while !d.is_empty() {
        let i = d.iter().position(|&b| b == b'\n')?;
        let line = std::str::from_utf8(&d[..i]).ok()?;
        let (k, n) = line.split_once('\0')?;
        let n: usize = n.parse().ok()?;
        parts.insert(k.to_string(), d.get(i + 1..i + 1 + n)?.to_vec());
        d = &d[i + 1 + n..];
    }
    Some(Outcome { parts })
}

/// Set the environment variables of a test.
fn environment(c: &mut Command, program: &Path, corpus: &Path, tmp: &Path) {
    let home = tmp.join("home");
    let _ = std::fs::create_dir_all(&home);
    c.env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", program.display()))
        .env("HOME", &home)
        .env("TZ", util::TIME_ZONE)
        .env("LC_ALL", "C")
        .env("CORPUS", corpus)
        .env("IMAGES", corpus.join("images"))
        .env("TOOLS", util::root().join("tools/testing"))
        .env("EXIFTOOL_DIR", util::exiftool_dir());
    if c.get_current_dir().is_none() {
        c.current_dir(corpus);
    }
}

/// A process that runs commands of exifx (see `examples/testserver.rs`).
struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn start(bin: &Path, setup: impl Fn(&mut Command)) -> Option<Server> {
        let mut c = Command::new(bin);
        setup(&mut c);
        let mut child = util::spawn(c.stdin(Stdio::piped()).stdout(Stdio::piped())).ok()?;
        let (stdin, stdout) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
        Some(Server { child, stdin, stdout })
    }

    /// Run a command with the server, which is started if necessary.
    fn run(server: &mut Option<Server>, bin: &Path, args: &[String], setup: impl Fn(&mut Command)) -> Outcome {
        if server.is_none() {
            *server = Server::start(bin, setup);
        }
        let answer = server.as_mut().and_then(|s| s.request(args));
        if answer.is_none() {
            *server = None;
        }
        Outcome::new(answer.flatten())
    }

    /// Send a request. The inner result is `None` if the command took too long, and the
    /// outer one if the server doesn't work.
    fn request(&mut self, args: &[String]) -> Option<Option<(String, Vec<u8>, Vec<u8>)>> {
        let bytes = |n: usize| (n as u32).to_ne_bytes();
        let mut request = bytes(args.len()).to_vec();
        for a in args {
            request.extend(bytes(a.len()));
            request.extend_from_slice(a.as_bytes());
        }
        self.stdin.write_all(&request).and_then(|_| self.stdin.flush()).ok()?;
        fn number(r: &mut impl Read) -> Option<i32> {
            let mut b = [0; 4];
            r.read_exact(&mut b).ok().map(|_| i32::from_ne_bytes(b))
        }
        fn block(r: &mut impl Read) -> Option<Vec<u8>> {
            let mut v = vec![0; number(r)? as usize];
            r.read_exact(&mut v).ok().map(|_| v)
        }
        let r = &mut self.stdout;
        let (status, out, err) = (number(r)?, block(r)?, block(r)?);
        use std::os::unix::process::ExitStatusExt;
        Some((status != -1).then(|| (std::process::ExitStatus::from_raw(status).to_string(), out, err)))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Run a test with a program, with additional environment variables.
fn run(t: &Test, program: &Path, corpus: &Path, tmp: &Path, vars: &[(&str, PathBuf)], limit: Duration) -> Outcome {
    let dir = tmp.join("work");
    let mut c = match &t.kind {
        Kind::Read(args) => {
            let mut c = Command::new(program.join("exiftool"));
            c.args(args).current_dir(corpus);
            c
        }
        Kind::Case(script) => {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
            let mut c = Command::new("/bin/sh");
            c.arg("-c").arg(script).current_dir(&dir);
            c
        }
    };
    environment(&mut c, program, corpus, tmp);
    c.envs(vars.iter().map(|(name, path)| (name, path)));
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut parts = Outcome::new(output(c, limit)).parts;
    if matches!(t.kind, Kind::Case(_)) {
        // the names of the directories are different for each run
        for v in parts.values_mut() {
            *v = replace(v, dir.as_os_str().as_encoded_bytes(), b"DIR");
        }
        for f in util::files_below(&dir) {
            if let Ok(rel) = f.strip_prefix(&dir) {
                parts.insert(format!("file {}", rel.display()), std::fs::read(&f).unwrap_or_default());
            }
        }
    }
    Outcome { parts }
}

/// Replace a byte string everywhere.
pub fn replace(d: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len());
    let mut i = 0;
    while i < d.len() {
        if d[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(d[i]);
            i += 1;
        }
    }
    out
}

/// Run a command, with a time limit. Returns the exit status and what was printed.
pub fn output(mut c: Command, limit: Duration) -> Option<(String, Vec<u8>, Vec<u8>)> {
    fn reader(r: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut v = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut v);
            }
            v
        })
    }
    let mut child = util::spawn(&mut c).ok()?;
    let (out, err) = (reader(child.stdout.take()), reader(child.stderr.take()));
    let start = Instant::now();
    let mut wait = Duration::from_micros(200);
    let status = loop {
        match child.try_wait().ok()? {
            Some(s) => break s,
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(5));
            }
        }
    };
    Some((status.to_string(), out.join().unwrap_or_default(), err.join().unwrap_or_default()))
}

/// Description of the first differences.
pub fn difference(want: &Outcome, got: &Outcome, max: usize) -> String {
    let mut s = String::new();
    let mut left = max;
    let keys: std::collections::BTreeSet<&String> = want.parts.keys().chain(got.parts.keys()).collect();
    for k in keys {
        let (a, b) = (want.parts.get(k), got.parts.get(k));
        if a == b {
            continue;
        }
        let (Some(a), Some(b)) = (a, b) else {
            s += &format!("    {k}: only from {}\n", if a.is_some() { "ExifTool" } else { "exifx" });
            continue;
        };
        if k.starts_with("file ") {
            s += &format!("    {k}: {}", first_byte(a, b));
            continue;
        }
        s += &format!("    {k}:\n");
        for (c, line) in diff_lines(a, b) {
            if left == 0 {
                s += "    ...\n";
                break;
            }
            left -= 1;
            let line = String::from_utf8_lossy(line);
            let short: String = line.chars().take(300).collect();
            s += &format!("    {c} {short}\n");
        }
    }
    s
}

/// Show the first byte that is different, and those around it.
pub fn first_byte(a: &[u8], b: &[u8]) -> String {
    let i = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let mut s = format!("differs at {i:#x} (size {} and {})\n", a.len(), b.len());
    for (c, d) in [('-', a), ('+', b)] {
        let part = &d[i.saturating_sub(8).min(d.len())..(i + 24).min(d.len())];
        let hex: Vec<String> = part.iter().map(|x| format!("{x:02x}")).collect();
        s += &format!("    {c} {}  {}\n", hex.join(" "), part.escape_ascii());
    }
    s
}

/// Lines that are only in one of two texts. (Looks for the next line in common.)
pub fn diff_lines<'a>(a: &'a [u8], b: &'a [u8]) -> Vec<(char, &'a [u8])> {
    let a: Vec<&[u8]> = a.split(|&c| c == b'\n').collect();
    let b: Vec<&[u8]> = b.split(|&c| c == b'\n').collect();
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        // the closest pair of lines that are the same
        let mut best = (a.len(), b.len());
        for n in 1..400 {
            let hit = (0..=n).find(|&k| {
                let (x, y) = (i + k, j + n - k);
                x < a.len() && y < b.len() && a[x] == b[y] && !a[x].is_empty()
            });
            if let Some(k) = hit {
                best = (i + k, j + n - k);
                break;
            }
        }
        out.extend(a[i..best.0].iter().map(|l| ('-', *l)));
        out.extend(b[j..best.1].iter().map(|l| ('+', *l)));
        (i, j) = best;
        if out.len() > 2000 {
            break;
        }
    }
    out
}

fn report(o: &Opts, tests: &[Test], results: &[Outcomes], time: Duration) -> bool {
    let mut groups: Vec<(&str, usize, usize)> = Vec::new();
    let mut files: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut passed = std::collections::BTreeSet::new();
    let (mut silent, mut excused) = (0, 0);
    for Outcomes { test, ok, excuse, msg, silent: quiet } in results {
        let t = &tests[*test];
        let is_failure = !ok && excuse.is_none();
        if groups.last().is_none_or(|g| g.0 != t.group) {
            groups.push((&t.group, 0, 0));
        }
        if let Some(g) = groups.last_mut() {
            g.1 += usize::from(!is_failure);
            g.2 += 1;
        }
        let f = files.entry(&t.name).or_default();
        f.0 += usize::from(!is_failure);
        f.1 += 1;
        if *ok && *quiet {
            silent += 1;
        } else if *ok {
            passed.insert(format!("{} {}", t.group, t.name));
        }
        excused += usize::from(!ok && !is_failure);
        if !ok && o.show > 0 {
            let how = match &t.kind {
                Kind::Read(a) => a.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "),
                Kind::Case(_) => String::new(),
            };
            match excuse {
                None => println!("FAIL {} {}: {how}\n{msg}", t.group, t.name),
                Some(why) => println!("Expected {} {}: {how}\n    ({why})\n{msg}", t.group, t.name),
            }
        }
    }
    let total = results.len();
    if groups.len() > 1 {
        println!("{:24} pass / total", "Set");
        for (g, a, n) in &groups {
            println!("{g:24} {a:4} / {n:4}{}", if a == n { "" } else { "  *" });
        }
    }
    if files.len() > 1 {
        // those that are closest to passing everything first
        let mut bad: Vec<_> = files.iter().filter(|(_, (a, n))| a != n).collect();
        bad.sort_by_key(|(_, (a, n))| n - a);
        println!("\n{} of {} files pass everything", files.len() - bad.len(), files.len());
        if !bad.is_empty() {
            let list: Vec<String> = bad.iter().take(60).map(|(f, (a, n))| format!("{f} ({a}/{n})")).collect();
            let more = if bad.len() > 60 { format!(" and {} more", bad.len() - 60) } else { String::new() };
            println!("Others: {}{more}", list.join(", "));
        }
    }
    let good = passed.len() + silent;
    let excused_text = if excused > 0 { format!(", {excused} differ as expected") } else { String::new() };
    println!(
        "\n{good} of {total} tests pass, {silent} of them without any output{excused_text} ({:.1} s)",
        time.as_secs_f64()
    );
    if let Some(f) = &o.save {
        let text: String = passed.iter().map(|p| format!("{p}\n")).collect();
        if let Err(e) = std::fs::write(f, text) {
            eprintln!("{}: {e}", f.display());
        }
    }
    if let Some(f) = &o.baseline {
        let old = std::fs::read_to_string(f).unwrap_or_default();
        let ran: std::collections::BTreeSet<String> =
            results.iter().filter(|r| r.excuse.is_none()).map(|r| format!("{} {}", tests[r.test].group, tests[r.test].name)).collect();
        let lost: Vec<&str> = old.lines().filter(|l| ran.contains(*l) && !passed.contains(*l)).collect();
        if !lost.is_empty() {
            println!("\n{} tests passed before but fail now:", lost.len());
            for l in lost.iter().take(40) {
                println!("  {l}");
            }
        }
        return lost.is_empty();
    }
    good + excused == total
}

/// Quote a word for the shell if necessary.
pub fn quote(w: &str) -> String {
    if !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./:=,@%+".contains(&b)) {
        w.into()
    } else {
        format!("'{}'", w.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perl_messages() {
        let clean = |s: &str| String::from_utf8(without_perl_messages(s.as_bytes(), false)).unwrap();
        let file = "/x/lib/Image/ExifTool.pm";
        assert_eq!(clean(&format!("Unknown format GUID at {file} line 6312.\n")), "Unknown format GUID\n");
        assert_eq!(clean(&format!("Use of uninitialized value $x in division (/) at {file} line 5, <F> line 2.\n")), "");
        assert_eq!(clean("Wide character in print at /x/exiftool line 3073.\nabc"), "abc");
        for line in ["Error: File not found - at a.jpg line 5.\n", "Warning: Bad IFD0 - a at b.pm line 5\n", ".", "\n"] {
            assert_eq!(clean(line), line);
        }
        // ours have no place, and are only left out if Perl warns too
        let line = "Use of uninitialized value in sprintf\n";
        assert_eq!(clean(line), line);
        assert_eq!(without_perl_messages(line.as_bytes(), true), b"");
    }

    #[test]
    fn expected_differences() {
        let is_for = |line: &str, group: &str, name: &str| {
            let kind = Kind::Case(String::new());
            Difference::parse(line).unwrap().is_for(&Test { group: group.into(), name: name.into(), kind })
        };
        assert!(is_for("images/a*.jxl: why", "json", "images/a: b.jxl"));
        assert!(is_for("*a*b*: why", "json", "x/aab"));
        assert!(!is_for("a*ab: why", "json", "ab"));
        assert!(!is_for("a: why", "json", "ab"));
        assert!(is_for("a.jpg [json, xml*]: why", "xml-long", "a.jpg"));
        assert!(!is_for("a.jpg [json, xml*]: why", "csv", "a.jpg"));
    }
}
