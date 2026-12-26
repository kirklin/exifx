// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs commands that read and write files, and compares everything that they print and write with the results of
//! ExifTool. These were recorded, so this needs neither ExifTool nor Perl:
//!
//! - `tests/options.txt`: each of the test images is read with many sets of options
//! - `tests/commands.txt`: commands for all functions and formats, with the files that they need in `tests/commands.z`
//!
//! The environment variable `EXIFX_TEST` selects the tests whose name contains this text. With `EXIFX_TEST_SAVE`, the
//! results that differ are saved in this directory.
//!
//! # Format of `commands.txt`
//!
//! A test starts with `# NAME`. It has its own directory, `{ROOT}`, where the commands run in the directory `work`, and
//! `home` is the home directory. `{CORPUS}` has copies of the images. Words are quoted with `'` where necessary.
//!
//! - `+ PATH #CHECKSUM`: make this file with contents from `commands.z`. `=PATH` instead of the checksum is a copy of
//!   another file, `=same` only changes something else, and `link=PATH` makes a link. `mode=644` and `time=123` may follow
//! - `+ PATH/`: make this directory. `=PATH/` may follow, and then it is a copy of another one
//! - `- PATH`: remove this file or directory
//! - `$ NAME=VALUE`: change an environment variable for the next command (without a value: remove it)
//! - `< #CHECKSUM`: standard input of the next command
//! - `cd PATH`: directory of the next command
//! - `> STATUS OUTPUT ERRORS ARGUMENT...`: run exifx. OUTPUT and ERRORS are the checksums of what it prints, `-` for
//!   nothing, or `?` for something that is different each time. In a text with `~`, all times are replaced by "D". The
//!   argument `{#CHECKSUM}` is a long text from `commands.z`
//! - `* PATH CHECKSUM`: the command has made or changed this file (`-` if it was removed). `* ?`: any files
#![cfg(target_os = "macos")] // (the results have dates and attributes of files that other systems don't have)

mod common;

use common::{is_wanted, parallel, report, tests_dir};
use exifx::codec::zlib::{inflate, Wrap};
use md5::{Digest, Md5};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Time zone for all tests.
const TIME_ZONE: &str = "America/Toronto";

/// Time of the last change of the images, and of the last access.
const TIMES: (u64, u64) = (1_577_880_000, 1_577_966_400);

fn time(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// A directory for the tests, which is removed at the end.
struct Directory(PathBuf);

impl Directory {
    /// Make the directory, with copies of the images and of other files in `corpus`.
    fn new(name: &str) -> Directory {
        // (a long path would be shortened in the verbose output)
        let dir = Path::new("/private/tmp").join(format!("exifx-{name}-{}", std::process::id()));
        let top = tests_dir().join("..");
        for (from, to) in [("tests/images", "images"), ("fmt_files", "fmt_files"), ("arg_files", "arg_files")] {
            let to = dir.join("corpus").join(to);
            fs::create_dir_all(&to).unwrap();
            for f in fs::read_dir(top.join(from)).unwrap().map(|f| f.unwrap().path()) {
                let copy = to.join(f.file_name().unwrap());
                fs::write(&copy, fs::read(&f).unwrap()).unwrap();
                fs::set_permissions(&copy, fs::metadata(&f).unwrap().permissions()).unwrap();
                set_time(&copy, TIMES.0, TIMES.1);
            }
        }
        Directory(dir)
    }

    fn corpus(&self) -> PathBuf {
        self.0.join("corpus")
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn set_time(file: &Path, modified: u64, accessed: u64) {
    let times = fs::FileTimes::new().set_modified(time(modified)).set_accessed(time(accessed));
    fs::File::open(file).and_then(|f| f.set_times(times)).unwrap();
}

/// What a command has printed.
struct Outcome {
    status: i32,
    out: Vec<u8>,
    err: Vec<u8>,
}

/// Run exifx with only these environment variables, and without the tag that ExifTool doesn't have.
fn run(args: &[Vec<u8>], dir: &Path, vars: &BTreeMap<OsString, OsString>, input: Option<Vec<u8>>) -> Outcome {
    let mut c = Command::new(env!("CARGO_BIN_EXE_exifx"));
    c.args(args.iter().map(|a| OsString::from_vec(a.clone()))).current_dir(dir).env_clear().envs(vars);
    c.env("EXIFX_LIKE_EXIFTOOL", "1");
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let writer = child.stdin.take().zip(input).map(|(mut stdin, input)| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input); // (it doesn't have to read everything)
        })
    });
    let r = child.wait_with_output().unwrap();
    if let Some(w) = writer {
        w.join().unwrap();
    }
    Outcome { status: r.status.code().unwrap_or(-1), out: r.stdout, err: r.stderr }
}

fn variables(home: &Path) -> BTreeMap<OsString, OsString> {
    let vars = [("PATH", "/usr/bin:/bin".into()), ("HOME", home.into()), ("TZ", TIME_ZONE.into()), ("LC_ALL", "C".into())];
    vars.into_iter().map(|(name, value): (&str, OsString)| (name.into(), value)).collect()
}

/// Replace a string everywhere.
fn replace(d: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len());
    let mut rest = d;
    while let Some(i) = memchr::memmem::find(rest, from) {
        out.extend_from_slice(&rest[..i]);
        out.extend_from_slice(to);
        rest = &rest[i + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// Replace all dates and times by "D": "2024:01:31 12:34:56.78+01:00", "12:34:56" and Unix times.
fn without_times(d: &[u8]) -> Vec<u8> {
    let times = exifx::rx!(
        r"\d{4}[:-]\d\d[:-]\d\d[ T]\d\d:\d\d(?::\d\d)?(?:\.\d+)?(?:[+-]\d\d:?\d\d|Z)?|\d\d:\d\d:\d\d|\b1[578]\d{8}(?:\.\d+)?\b"
    );
    times.replace_all(d, |_| "D".into()).map_or_else(|| d.to_vec(), |s| s.to_vec())
}

/// Remove an attribute that macOS adds to files if they are made by some programs, such as a terminal, but not by others.
fn without_provenance(d: &[u8]) -> Vec<u8> {
    d.split_inclusive(|b| *b == b'\n').filter(|line| !line.starts_with(b"X Attr Provenance ")).collect::<Vec<_>>().concat()
}

/// Remove the times when copies of files were made and read from a comparison of two files (`-diff`): they are only shown
/// if they are different, which depends on the speed of the computer.
fn without_access_times(d: &[u8]) -> Vec<u8> {
    let times = exifx::rx!(r"^< .*File (?:Access|Inode Change) Date/Time +: .*\n> .*\n"; "m");
    times.replace_all(d, |_| "".into()).map_or_else(|| d.to_vec(), |s| s.to_vec())
}

fn checksum(d: &[u8]) -> String {
    let mut text = String::new();
    for b in &Md5::digest(d)[..6] {
        let _ = write!(text, "{b:02x}");
    }
    text
}

/// Does this have the expected checksum? ("-": it is empty, "?": it is different each time)
fn is_expected(d: &[u8], expected: &str) -> bool {
    match expected.strip_prefix('~') {
        Some(sum) => checksum(&without_times(d)) == sum,
        None => expected == "?" || if expected == "-" { d.is_empty() } else { checksum(d) == expected },
    }
}

/// Replace a directory in what a command has printed.
fn without_path(d: &[u8], dir: &Path, name: &str) -> Vec<u8> {
    replace(d, dir.as_os_str().as_bytes(), name.as_bytes())
}

/// Describe a result that isn't expected, and save it if this is wanted.
fn describe(what: &str, result: &[u8]) -> String {
    let mut saved = String::new();
    if let Some(dir) = std::env::var_os("EXIFX_TEST_SAVE") {
        let name: String = what.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(150).collect();
        let file = Path::new(&dir).join(name);
        fs::create_dir_all(&dir).and_then(|()| fs::write(&file, result)).unwrap();
        saved = format!(" (saved in {})", file.display());
    }
    let start = String::from_utf8_lossy(&result[..result.len().min(300)]).lines().take(4).collect::<Vec<_>>().join("\n      ");
    format!("  {what}: {} bytes{saved}\n      {start}\n", result.len())
}

/// Split a line into words. In quotes, special characters are written as "\n" or "\xff", and a quote as "\q".
fn words(line: &str) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut word: Option<Vec<u8>> = None;
    let mut is_quoted = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\'' {
            is_quoted = !is_quoted;
            word.get_or_insert_default();
        } else if c == ' ' && !is_quoted {
            out.extend(word.take());
        } else if c == '\\' && is_quoted {
            let b = match chars.next().unwrap() {
                'n' => b'\n',
                'r' => b'\r',
                't' => b'\t',
                'q' => b'\'',
                'x' => u8::from_str_radix(&chars.by_ref().take(2).collect::<String>(), 16).unwrap(),
                c => c as u8,
            };
            word.get_or_insert_default().push(b);
        } else {
            word.get_or_insert_default().push(c as u8);
        }
    }
    out.extend(word);
    out
}

/// The files that the tests need, by their checksums.
struct Contents(HashMap<String, Vec<u8>>);

impl Contents {
    /// Read the file: a list of checksums and sizes with an empty line at its end, and then the contents.
    fn read() -> Contents {
        let data = inflate(&fs::read(tests_dir().join("commands.z")).unwrap(), Wrap::Zlib).unwrap();
        let end = memchr::memmem::find(&data, b"\n\n").unwrap();
        let mut rest = &data[end + 2..];
        let list = std::str::from_utf8(&data[..end]).unwrap().lines().map(|line| {
            let (sum, size) = line.split_once(' ').unwrap();
            let (part, after) = rest.split_at(size.parse().unwrap());
            rest = after;
            (sum.to_string(), part.to_vec())
        });
        Contents(list.collect())
    }
}

/// A test from `commands.txt` while it runs.
struct Test<'a> {
    name: &'a str,
    contents: &'a Contents,
    root: PathBuf,
    corpus: PathBuf,
    /// What is set for the next command
    vars: BTreeMap<OsString, OsString>,
    input: Option<Vec<u8>>,
    dir: PathBuf,
    /// Number of the last command in this test
    number: usize,
    /// Permissions that are set before the next command (files can't be made in a directory after that)
    modes: Vec<(PathBuf, u32)>,
    /// The last command, and the files that it has made, changed or removed
    command: String,
    changed: BTreeSet<PathBuf>,
    failures: String,
}

/// Copy the contents of a directory with the permissions and times.
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(from)? {
        let (path, copy) = (entry.as_ref().unwrap().path(), to.join(entry?.file_name()));
        if path.is_dir() {
            fs::create_dir_all(&copy)?;
            copy_all(&path, &copy)?;
        } else {
            fs::copy(&path, &copy)?;
            let info = fs::metadata(&path)?;
            fs::File::open(&copy)?.set_times(fs::FileTimes::new().set_modified(info.modified()?))?;
        }
    }
    Ok(())
}

/// The checksums of all files below a directory. (Directories have none.)
fn tree(dir: &Path, files: &mut BTreeMap<PathBuf, String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, kind) = (entry.path(), entry.file_type().unwrap());
        let sum = if kind.is_dir() {
            tree(&path, files);
            String::new()
        } else if kind.is_symlink() {
            fs::read_link(&path).unwrap().display().to_string()
        } else {
            checksum(&fs::read(&path).unwrap_or_default())
        };
        files.insert(path, sum);
    }
}

impl Test<'_> {
    /// Replace `{ROOT}` and `{CORPUS}` by the directories.
    fn with_paths(&self, d: &[u8]) -> Vec<u8> {
        let d = replace(d, b"{CORPUS}", self.corpus.as_os_str().as_bytes());
        replace(&d, b"{ROOT}", self.root.as_os_str().as_bytes())
    }

    fn without_paths(&self, d: &[u8]) -> Vec<u8> {
        without_path(&without_path(d, &self.corpus, "{CORPUS}"), &self.root, "{ROOT}")
    }

    fn path(&self, name: &[u8]) -> PathBuf {
        self.root.join(OsString::from_vec(self.with_paths(name)))
    }

    fn content(&self, sum: &[u8]) -> Vec<u8> {
        self.with_paths(&self.contents.0[std::str::from_utf8(sum).unwrap()])
    }

    /// Run one line of the test.
    fn line(&mut self, line: &str) {
        let (kind, rest) = line.split_once(' ').unwrap();
        let words = words(rest);
        let name = &words[0];
        match kind {
            "+" => {
                if let Err(e) = self.make(name, &words[1..]) {
                    self.fail(&format!("new file {}", String::from_utf8_lossy(name)), e.to_string().as_bytes());
                }
            }
            "-" => {
                let path = self.path(name);
                let _ = fs::remove_file(&path).or_else(|_| fs::remove_dir_all(&path)); // (it may be a directory)
            }
            "$" => {
                let i = name.iter().position(|b| *b == b'=');
                let var = OsString::from_vec(name[..i.unwrap_or(name.len())].to_vec());
                match i {
                    Some(i) => self.vars.insert(var, OsString::from_vec(self.with_paths(&name[i + 1..]))),
                    None => self.vars.remove(&var),
                };
            }
            "<" => self.input = Some(self.content(&name[1..])),
            "cd" => self.dir = self.path(name),
            ">" => self.command(rest, &words),
            "*" => self.check_file(name, &words[1..]),
            _ => panic!("{line}"),
        }
    }

    /// Make a file or directory.
    fn make(&mut self, name: &[u8], words: &[Vec<u8>]) -> std::io::Result<()> {
        let path = self.path(name);
        if name.ends_with(b"/") {
            fs::create_dir_all(&path)?;
        }
        let mut modified = None;
        for w in words {
            let text = || String::from_utf8_lossy(w.rsplit(|b| *b == b'=').next().unwrap_or(w)).into_owned();
            if let Some(sum) = w.strip_prefix(b"#") {
                let _ = fs::remove_file(&path);
                fs::write(&path, self.content(sum))?;
            } else if let Some(to) = w.strip_prefix(b"link=") {
                let _ = fs::remove_file(&path);
                std::os::unix::fs::symlink(OsString::from_vec(self.with_paths(to)), &path)?;
            } else if let Some(from) = w.strip_prefix(b"hard=") {
                let _ = fs::remove_file(&path);
                fs::hard_link(self.path(from), &path)?;
            } else if w.starts_with(b"mode=") {
                self.modes.push((path.clone(), u32::from_str_radix(&text(), 8).unwrap()));
            } else if w.starts_with(b"time=") {
                modified = text().parse().ok();
            } else if name.ends_with(b"/") {
                copy_all(&self.path(&w[1..]), &path)?;
            } else if w != b"=same" {
                let data = fs::read(self.path(&w[1..]))?;
                let _ = fs::remove_file(&path);
                fs::write(&path, data)?;
            }
        }
        if let Some(t) = modified {
            set_time(&path, t, t);
        }
        Ok(())
    }

    /// Run a command: status, checksums of the output and errors, arguments.
    fn command(&mut self, line: &str, words: &[Vec<u8>]) {
        self.check_changes();
        let arg = |w: &Vec<u8>| match w.strip_prefix(b"{#").and_then(|w| w.strip_suffix(b"}")) {
            Some(sum) => self.content(sum),
            None => self.with_paths(w),
        };
        let args: Vec<Vec<u8>> = words[3..].iter().map(arg).collect();
        self.number += 1;
        for (path, mode) in std::mem::take(&mut self.modes) {
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(mode));
        }
        let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
        tree(&self.root, &mut before);
        let r = run(&args, &self.dir, &self.vars, self.input.take());
        tree(&self.root, &mut after);
        self.changed = before.keys().chain(after.keys()).filter(|k| before.get(*k) != after.get(*k)).cloned().collect();
        self.command = line.splitn(4, ' ').nth(3).unwrap_or("").to_string();
        let text = |i: usize| String::from_utf8_lossy(&words[i]).into_owned();
        if text(0) != "?" && r.status.to_string() != text(0) {
            self.fail("status", r.status.to_string().as_bytes());
        }
        for (what, result, expected) in [("output", &r.out, text(1)), ("errors", &r.err, text(2))] {
            let result = without_access_times(&without_provenance(&self.without_paths(result)));
            if !is_expected(&result, &expected) {
                self.fail(what, &result);
            }
        }
        self.vars = variables(&self.root.join("home"));
        self.dir = self.root.join("work");
    }

    /// Check a file that the last command should have made, changed or removed.
    fn check_file(&mut self, name: &[u8], words: &[Vec<u8>]) {
        if name == b"?" {
            return self.changed.clear();
        }
        let path = self.path(name);
        let label = format!("file {}", String::from_utf8_lossy(name));
        for w in words {
            if let Some(to) = w.strip_prefix(b"link=") {
                let link = fs::read_link(&path).unwrap_or_default();
                if self.without_paths(link.as_os_str().as_bytes()) != to {
                    self.fail(&label, link.as_os_str().as_bytes());
                }
            } else if let Some(t) = w.strip_prefix(b"time=") {
                let seconds = |t: SystemTime| t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
                let modified = fs::metadata(&path).and_then(|m| m.modified()).map_or(0, seconds).to_string();
                if modified.as_bytes() != t {
                    self.fail(&format!("time of {label}"), modified.as_bytes());
                }
            } else if w == b"-" {
                // (the case of the name may have changed)
                let is_same = |f: std::io::Result<fs::DirEntry>| f.is_ok_and(|f| f.path() == path);
                if fs::read_dir(path.parent().unwrap()).is_ok_and(|mut files| files.any(is_same)) {
                    self.fail(&format!("{label} still exists"), b"");
                }
            } else if w != b"same" {
                match fs::read(&path) {
                    Ok(d) => {
                        let d = self.without_paths(&d);
                        if !is_expected(&d, std::str::from_utf8(w).unwrap()) {
                            self.fail(&label, &d);
                        }
                    }
                    Err(e) => self.fail(&label, e.to_string().as_bytes()),
                }
            }
        }
        if name.ends_with(b"/") && !path.is_dir() {
            self.fail(&format!("{label} doesn't exist"), b"");
        }
        self.changed.remove(&path.components().collect::<PathBuf>()); // (without a slash at the end)
    }

    /// Were files changed that the last command shouldn't change?
    fn check_changes(&mut self) {
        for path in std::mem::take(&mut self.changed) {
            self.fail(&format!("changed {}", path.strip_prefix(&self.root).unwrap_or(&path).display()), b"");
        }
    }

    fn fail(&mut self, what: &str, result: &[u8]) {
        let text = describe(&format!("{} {} {what}", self.name, self.number), result);
        let _ = write!(self.failures, "  exifx {}\n{text}", self.command);
    }
}

#[test]
fn commands() {
    let dir = Directory::new("commands");
    let contents = Contents::read();
    let text = fs::read_to_string(tests_dir().join("commands.txt")).unwrap();
    let tests: Vec<(&str, &str)> =
        text.split("\n# ").skip(1).filter_map(|t| t.split_once('\n')).filter(|(name, _)| is_wanted(name)).collect();
    let failures = parallel(tests.len(), |i| {
        let (name, lines) = tests[i];
        let root = dir.0.join(i.to_string());
        for d in ["work", "home"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        let mut test = Test {
            name,
            contents: &contents,
            corpus: dir.corpus(),
            vars: variables(&root.join("home")),
            input: None,
            dir: root.join("work"),
            number: 0,
            modes: Vec::new(),
            command: String::new(),
            changed: BTreeSet::new(),
            failures: String::new(),
            root,
        };
        lines.lines().filter(|l| !l.is_empty()).for_each(|l| test.line(l));
        test.check_changes();
        let _ = fs::remove_dir_all(&test.root);
        (!test.failures.is_empty()).then(|| format!("{name}:\n{}", test.failures))
    });
    report(&failures.into_iter().flatten().collect::<Vec<_>>(), tests.len());
}

/// Each part of `options.txt` starts with `# NAME: ARGUMENTS`. A line for each image follows: its name, and the status and
/// checksums as in `commands.txt`.
#[test]
fn options() {
    let dir = Directory::new("options");
    let corpus = dir.corpus();
    let home = dir.0.join("home");
    fs::create_dir_all(&home).unwrap();
    let vars = variables(&home);
    let text = fs::read_to_string(tests_dir().join("options.txt")).unwrap();
    let mut tests = Vec::new();
    for part in text.split("\n# ").skip(1) {
        let (head, lines) = part.split_once('\n').unwrap();
        let (name, args) = head.split_once(": ").unwrap_or((head.trim_end_matches(':'), ""));
        let args = words(args);
        tests.extend(lines.lines().filter(|l| !l.is_empty()).map(|line| (format!("{name} {line}"), args.clone())));
    }
    tests.retain(|(name, _)| is_wanted(name));
    let failures = parallel(tests.len(), |i| {
        let (line, args) = &tests[i];
        let parts: Vec<&str> = line.split(' ').collect();
        let mut args = args.clone();
        args.push(format!("images/{}", parts[1]).into_bytes());
        let r = run(&args, &corpus, &vars, None);
        let mut text = String::new();
        if r.status.to_string() != parts[2] {
            let _ = writeln!(text, "  status {}", r.status);
        }
        for (what, result, expected) in [("output", &r.out, parts[3]), ("errors", &r.err, parts[4])] {
            let result = without_path(result, &corpus, "{CORPUS}");
            if !is_expected(&result, expected) {
                text += &describe(&format!("{} {} {what}", parts[0], parts[1]), &result);
            }
        }
        (!text.is_empty()).then_some(text)
    });
    report(&failures.into_iter().flatten().collect::<Vec<_>>(), tests.len());
}
