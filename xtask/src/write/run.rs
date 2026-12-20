// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the tests with one of the programs, and collects what it prints and writes.

use super::Test;
use crate::session::{Printed, Session};
use crate::util;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Time limit for one command.
const LIMIT: Duration = Duration::from_secs(20);

/// Number of tests that a process runs before it is started again, so that memory and state
/// don't grow without limit.
pub const BLOCK: usize = 500;

/// Name of the temporary directories, followed by the number of the process.
const TEMPORARY: &str = "exifx-write-";

/// Split tests into blocks of about `size`. If possible, the tests of a session stay together,
/// because the result of a command may depend on those before it.
pub fn blocks<T>(tests: &[T], size: usize, session: impl Fn(&T) -> usize) -> Vec<&[T]> {
    let mut out = Vec::new();
    let mut rest = tests;
    while rest.len() > size {
        let is_border = |n: &usize| session(&rest[*n - 1]) != session(&rest[*n]);
        let end = match (size..rest.len().min(2 * size)).find(is_border) {
            Some(end) => end,
            None if rest.len() <= 2 * size => break,
            None => size,
        };
        let (block, more) = rest.split_at(end);
        out.push(block);
        rest = more;
    }
    out.push(rest);
    out
}

/// Directories where the tests run.
pub struct Dirs {
    /// Removed at the end
    root: PathBuf,
    /// Names of the directories with files that are read
    input: Vec<&'static str>,
}

impl Dirs {
    /// Make a temporary directory with copies of the files that are read. They are write-protected,
    /// because some commands try to change them, and because a mistake in exifx could.
    pub fn new(input: &[(&'static str, PathBuf)]) -> Dirs {
        remove_abandoned();
        let root = std::env::temp_dir().join(format!("{TEMPORARY}{}", std::process::id()));
        let _ = std::fs::create_dir_all(root.join("home"));
        // (the programs print names without symbolic links)
        let root = root.canonicalize().unwrap_or(root);
        for (name, from) in input {
            let to = root.join(name);
            let _ = std::fs::create_dir_all(&to);
            for f in util::files_below(from) {
                let Ok(rel) = f.strip_prefix(from) else { continue };
                let dst = to.join(rel);
                let _ = std::fs::create_dir_all(dst.parent().unwrap_or(&to));
                if std::fs::copy(&f, &dst).is_ok() {
                    let _ = util::set_test_date(&dst);
                    set_mode(&dst, 0o444);
                }
            }
            set_mode_of_dirs(&to, 0o555);
        }
        Dirs { root, input: input.iter().map(|(name, _)| *name).collect() }
    }

    /// A directory with links to the files that are read and an empty directory "out".
    pub fn worker(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        let _ = std::fs::create_dir_all(dir.join("out"));
        for name in &self.input {
            #[cfg(unix)]
            let _ = std::os::unix::fs::symlink(self.root.join(name), dir.join(name));
        }
        dir
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        remove(&self.root);
    }
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

fn set_mode_of_dirs(dir: &Path, mode: u32) {
    // (it must be possible to list the directory before and after the change)
    let list: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    for p in list {
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) {
            set_mode_of_dirs(&p, mode);
        }
    }
    set_mode(dir, mode);
}

/// Remove a temporary directory, which has directories that are write-protected.
fn remove(dir: &Path) {
    set_mode_of_dirs(dir, 0o755);
    let _ = std::fs::remove_dir_all(dir);
}

/// Remove the directories of processes that were killed.
fn remove_abandoned() {
    for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let name = e.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_prefix(TEMPORARY)) else { continue };
        let exists = Command::new("ps").args(["-p", id]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        if id.bytes().all(|c| c.is_ascii_digit()) && exists.is_ok_and(|s| !s.success()) {
            remove(&e.path());
        }
    }
}

/// Command for ExifTool. The number changes the order of hashes in Perl.
pub fn exiftool(hash_seed: u32) -> Command {
    let mut c = Command::new(util::perl().get_program());
    c.arg(util::exiftool_dir().join("exiftool"));
    c.env_clear().env("PERL_HASH_SEED", hash_seed.to_string()).env("PERL_PERTURB_KEYS", (hash_seed % 3).to_string());
    c.envs(util::perl_modules().iter().map(|(name, path)| (name, path)));
    c
}

/// Command for the program to test.
pub fn exifx(program: &Path) -> Command {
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
pub struct Outcome {
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// Files by name, with their attributes
    pub files: BTreeMap<String, (Vec<u8>, String)>,
    /// Why the program ended, if it wasn't supposed to
    pub end: Option<String>,
    /// Perl printed warnings about the code of ExifTool, which were removed.
    pub is_warned: bool,
}

impl Outcome {
    /// Checksums of what is printed, and of the files.
    pub fn hashes(&self) -> (u64, u64) {
        let mut files = Vec::new();
        for (name, (content, attributes)) in &self.files {
            files.extend(format!("{name}\0{attributes}\0{:x}\n", util::hash(content)).as_bytes());
        }
        (self.text_hash(&self.err), util::hash(&files))
    }

    /// Checksum of what is printed, without the warnings of exifx that are like those of Perl.
    pub fn hash_without_warnings(&self) -> u64 {
        self.text_hash(&crate::conform::without_perl_messages(&self.err, true))
    }

    fn text_hash(&self, err: &[u8]) -> u64 {
        let end = self.end.as_deref().unwrap_or("");
        util::hash(&[&self.out, &b"\0"[..], err, end.as_bytes()].concat())
    }

    /// Was a file written with changes?
    pub fn is_written(&self) -> bool {
        // (messages are printed to standard error for some options)
        let text = [&self.out[..], &self.err].concat();
        let text = String::from_utf8_lossy(&text);
        let updated = text.contains(" updated") && !text.contains("    0 image files updated");
        !self.files.is_empty() && (updated || text.contains(" created"))
    }
}

/// A place where tests are run, with the program that is running there.
pub struct Runner<'a> {
    pub dir: PathBuf,
    command: &'a (dyn Fn() -> Command + Sync),
    session: Option<Session>,
    /// Number of commands that were run in this session, and number of the session in the tests
    count: usize,
    number: usize,
    /// Files with or without OLE data
    ole: HashMap<String, bool>,
    /// Run everything in the same process.
    pub keep: bool,
}

impl<'a> Runner<'a> {
    pub fn new(dir: PathBuf, command: &'a (dyn Fn() -> Command + Sync)) -> Runner<'a> {
        Runner { dir, command, session: None, count: 0, number: 0, ole: HashMap::new(), keep: false }
    }

    /// Run the commands of a test, each in its own process if `alone` is set.
    pub fn run(&mut self, t: &Test, alone: bool) -> Outcome {
        self.prepare(t);
        if !self.keep && (self.number != t.session || self.count >= BLOCK) {
            self.session = None;
            self.number = t.session;
        }
        let mut o = Outcome::default();
        for args in t.commands() {
            let p = if alone { self.run_alone(&args, t.input()) } else { self.run_open(&args) };
            o.out.extend(without_identity(p.out));
            o.err.extend(p.err);
            if p.end.is_some() {
                o.end = p.end;
                break;
            }
        }
        self.collect(&mut o, t);
        if !self.keep && self.reads_ole_data(t) {
            self.session = None;
        }
        o
    }

    /// Start a new process for the next test.
    pub fn restart(&mut self) {
        self.session = None;
    }

    /// Does the test read a file with OLE data? ExifTool then loads the table for a preview image in
    /// such files, and previews in maker notes are lost if they are copied by a later command of the
    /// same process.
    fn reads_ole_data(&mut self, t: &Test) -> bool {
        let copied = t.setup.split(' ').filter_map(|s| s.split_once('=')?.1.split('~').next());
        let names = t.args.split('\t').chain(copied).filter(|a| a.contains('/') && !a.starts_with(['-', '/']));
        names.fold(false, |found, name| {
            if let Some(known) = self.ole.get(name) {
                return found || *known;
            }
            let data = std::fs::read(self.dir.join(name)).unwrap_or_default();
            let has = |s: &[u8]| data.windows(s.len()).any(|w| w == s);
            let is_ole = data.starts_with(b"\xd0\xcf\x11\xe0") || has(b"FPXR\0") || has(b"cpIp");
            self.ole.insert(name.into(), is_ole);
            found || is_ole
        })
    }

    /// Make the files that are changed by a test.
    fn prepare(&self, t: &Test) {
        for item in t.setup.split(' ') {
            let Some((to, from)) = item.split_once('=').filter(|(to, _)| *to != "stdin") else { continue };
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

    fn run_open(&mut self, args: &[Vec<u8>]) -> Printed {
        if self.session.is_none() {
            self.count = 0;
            let mut c = (self.command)();
            environment(&mut c, &self.dir);
            match Session::start(c, &self.dir.with_extension("err")) {
                Ok(s) => self.session = Some(s),
                Err(e) => return Printed { end: Some(e.to_string()), ..Printed::default() },
            }
        }
        self.count += 1;
        let Some(s) = &mut self.session else { return Printed::default() };
        // (the exit status is only available this way)
        let status: [&[u8]; 2] = [b"-echo4", b"{status ${status}}"];
        let p = s.run(args.iter().map(Vec::as_slice).chain(status), LIMIT);
        if p.end.is_some() {
            self.session = None;
        }
        p
    }

    /// Run a command in its own process. `input` is the name of a file for standard input.
    pub fn run_alone(&self, args: &[Vec<u8>], input: Option<&str>) -> Printed {
        use std::os::unix::ffi::OsStrExt;
        let mut c = (self.command)();
        environment(&mut c, &self.dir);
        c.args(args.iter().map(|a| std::ffi::OsStr::from_bytes(a)));
        let stdin = input.and_then(|f| std::fs::File::open(self.dir.join(f)).ok()).map_or(Stdio::null(), Stdio::from);
        c.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
        match crate::conform::output(c, LIMIT) {
            Some((status, out, mut err)) => {
                let end = (!status.starts_with("exit status")).then(|| format!("the program ended ({status})"));
                err.extend(format!("{{{}}}\n", status.replace("exit status:", "status")).as_bytes());
                Printed { out, err, end }
            }
            None => Printed { end: Some("takes too long".into()), ..Printed::default() },
        }
    }

    /// Get the files that were written, and remove them.
    fn collect(&self, o: &mut Outcome, t: &Test) {
        let dir = self.dir.join("out");
        let root = self.dir.parent().unwrap_or(&self.dir);
        for v in [&mut o.out, &mut o.err] {
            if v.windows(TEMPORARY.len()).any(|w| w == TEMPORARY.as_bytes()) {
                for (path, name) in [(self.dir.as_path(), "DIR"), (root, "ROOT")] {
                    *v = crate::conform::replace(v, path.as_os_str().as_encoded_bytes(), name.as_bytes());
                }
            }
        }
        let err = crate::conform::without_perl_messages(&o.err, false);
        o.is_warned = err.len() < o.err.len();
        o.err = err;
        let uses = |option: &str| t.args.contains(option);
        let mut changing = Changing::now();
        // (a configuration file may set the options, too)
        let all = uses("RequestAll") || uses("-config");
        changing.processing_time = all || uses("ProcessingTime");
        if all || uses("SystemTags") || uses("Inode") {
            changing.inodes = self.inodes();
        }
        changing.hide(&mut o.out);
        changing.hide(&mut o.err);
        for f in util::files_below(&dir) {
            let Ok(rel) = f.strip_prefix(&dir) else { continue };
            let mut content = std::fs::read(&f).unwrap_or_default();
            // (text files with the output)
            if std::str::from_utf8(&content).is_ok() {
                changing.hide(&mut content);
            }
            o.files.insert(rel.to_string_lossy().into_owned(), (content, attributes(&f, &dir)));
            let _ = std::fs::remove_file(f);
        }
        if std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
        }
    }

    /// Inode numbers of the files that are read. (They are copies, and so have new numbers in each run.)
    fn inodes(&self) -> HashSet<String> {
        use std::os::unix::fs::MetadataExt;
        let links = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let dirs = links.filter_map(|e| std::fs::read_link(e.path()).ok());
        let files = dirs.flat_map(|d| util::files_below(&d));
        files.filter_map(|f| Some(std::fs::metadata(f).ok()?.ino().to_string())).collect()
    }
}

/// Remove what a program prints about itself, since this is different on purpose: the manual, and the
/// versions of Perl and of its modules.
fn without_identity(mut out: Vec<u8>) -> Vec<u8> {
    const MANUAL: &[u8] = b" - Read and write meta information in files\n";
    if let Some(i) = out.windows(MANUAL.len()).position(|w| w == MANUAL) {
        let start = out[..i].windows(5).rposition(|w| w == b"NAME\n").unwrap_or(i);
        out.splice(start.., *b"(manual)\n");
    }
    if out.starts_with(b"ExifTool version ") {
        let own = [&b"Perl version"[..], b"exifx version", b"Optional ", b"  "];
        let is_own = |l: &[u8]| own.iter().any(|s| l.starts_with(s));
        out = out.split_inclusive(|b| *b == b'\n').filter(|l| !is_own(l)).flatten().copied().collect();
    }
    out
}

/// Attributes of a file that can be set: the date unless it is the current date, permissions, and the target
/// of a link. `dir` is the directory of the program.
fn attributes(f: &Path, dir: &Path) -> String {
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
        let to = std::fs::read_link(f).unwrap_or_default();
        let inside = dir.canonicalize().ok().and_then(|d| to.strip_prefix(d).ok());
        s += &match inside {
            Some(file) => format!("link to {} (absolute path)", file.display()),
            None => format!("link to {}", to.display()),
        };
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
        "set" => d[at..].iter_mut().zip(bytes(2)).for_each(|(a, b)| *a = b),
        _ => {}
    }
}

/// Finds values in the output which are different each time.
#[derive(Default)]
struct Changing {
    /// Yesterday, today and tomorrow, since it may be another day in other time zones
    dates: Vec<[u8; 10]>,
    /// Current time in seconds since 1970
    seconds: u64,
    /// Numbers of the files that are read
    inodes: HashSet<String>,
    /// The output may have the time that was needed to read a file.
    processing_time: bool,
}

impl Changing {
    fn now() -> Changing {
        let seconds = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let days = seconds / 86400;
        Changing { dates: (days.saturating_sub(1)..=days + 1).map(date).collect(), seconds, ..Changing::default() }
    }

    /// Replace dates of today, such as "2026:12:22 14:10:15-05:00", with "NOW", and also hide other
    /// values that change: inode numbers, times that were measured, NewGUID and NewUUID.
    fn hide(&self, text: &mut Vec<u8>) {
        let digits = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit() || matches!(c, b':' | b'.')).count();
        let mut i = 0;
        while i < text.len() {
            let w = &text[i..];
            if self.dates.iter().any(|d| w.starts_with(d)) {
                let mut end = i + 10;
                if matches!(text.get(end), Some(b' ' | b'T')) {
                    end += 1 + digits(&text[end + 1..]);
                    match text.get(end) {
                        Some(b'Z') => end += 1,
                        Some(b'+' | b'-') => end += 1 + digits(&text[end + 1..]),
                        _ => {}
                    }
                }
                text.splice(i..end, *b"NOW");
            } else if w.get(8) == Some(&b'-') && self.is_new_identifier(w) {
                text.splice(i..i + 36, *b"NEW");
            } else if let Some((range, name)) = self.changing_number(text, i) {
                text.splice(range, name.bytes());
            }
            i += 1;
        }
    }

    /// Does a number start here that is different each time? Returns its place, and a name for it.
    fn changing_number(&self, text: &[u8], i: usize) -> Option<(std::ops::Range<usize>, &'static str)> {
        let number = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit() || **c == b'.').count();
        let s = &text[i..];
        if self.processing_time && (s.starts_with(b"ProcessingTime") || s.starts_with(b"Processing Time")) {
            let line = s.split(|b| *b == b'\n').next()?;
            let start = line.iter().position(u8::is_ascii_digit)?;
            return Some((i + start..i + start + number(&s[start..]), "TIME"));
        }
        let is_start = s[0].is_ascii_digit() && !text[..i].last().is_some_and(|c| c.is_ascii_digit() || *c == b'.');
        let end = i + number(s);
        if !is_start {
            return None;
        }
        let n = std::str::from_utf8(&text[i..end]).ok()?;
        if n.len() == 10 && n.parse::<u64>().is_ok_and(|n| n.abs_diff(self.seconds) < 86400) {
            return Some((i..end, "NOW"));
        }
        if self.inodes.contains(n) {
            return Some((i..end, "INODE"));
        }
        // (the name of the tag isn't always there, or it is translated)
        let is_time = self.processing_time && matches!(text.get(end..end + 2), Some(b" s" | b" S"));
        is_time.then_some((i..end, "TIME"))
    }

    /// Is this a random UUID, or a GUID with the current date?
    fn is_new_identifier(&self, s: &[u8]) -> bool {
        let Some(s) = s.get(..36) else { return false };
        let valid = s.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => matches!(c, b'0'..=b'9' | b'A'..=b'F'),
        });
        let digits = s[..8].iter();
        valid && (s[14] == b'4' || self.dates.iter().any(|d| d.iter().filter(|c| **c != b':').eq(digits.clone())))
    }
}

/// Date for a number of days since 1970, such as "2026:12:22".
fn date(days: u64) -> [u8; 10] {
    let leap = |y: u64| y.is_multiple_of(4) && !y.is_multiple_of(100) || y.is_multiple_of(400);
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

/// Shows how much is done.
pub struct Progress {
    total: usize,
    done: AtomicUsize,
    started: Instant,
    last: Mutex<Instant>,
}

impl Progress {
    pub fn new(total: usize) -> Progress {
        Progress { total, done: AtomicUsize::new(0), started: Instant::now(), last: Mutex::new(Instant::now()) }
    }

    /// Time since the start.
    pub fn seconds(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Some more tests are done.
    pub fn add(&self, n: usize) {
        let done = self.done.fetch_add(n, Ordering::Relaxed) + n;
        let Ok(mut last) = self.last.lock() else { return };
        if last.elapsed() > Duration::from_secs(10) {
            *last = Instant::now();
            println!("  {}% after {} s", done * 100 / self.total.max(1), self.started.elapsed().as_secs());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blocks() {
        // sessions of three tests, and a long one
        let tests: Vec<usize> = (0..30).map(|i| if i < 15 { i / 3 } else { 9 }).collect();
        let sizes: Vec<usize> = blocks(&tests, 4, |t| *t).iter().map(|b| b.len()).collect();
        assert_eq!(sizes, [6, 6, 4, 4, 4, 6]);
        assert_eq!(blocks(&[1, 2], 4, |t| *t), [[1, 2]]);
        // the last session isn't divided either
        assert_eq!(blocks(&[1, 1, 1, 2, 2, 2], 4, |t| *t), [[1, 1, 1, 2, 2, 2]]);
    }

    #[test]
    fn dates() {
        assert_eq!(&date(0), b"1970:01:01");
        assert_eq!(&date(11_016), b"2000:02:29");
        assert_eq!(&date(20_809), b"2026:12:22");
        assert_eq!(&date(20_818), b"2026:12:31");
    }

    #[test]
    fn current_values_are_hidden() {
        let mut now = Changing { dates: vec![date(20_809)], seconds: 1_797_985_634, ..Changing::default() };
        let hide = |now: &Changing, s: &str, want: &str| {
            let mut v = s.as_bytes().to_vec();
            now.hide(&mut v);
            assert_eq!(String::from_utf8_lossy(&v), want);
        };
        let check = |s: &str, want: &str| hide(&now, s, want);
        check("a: 2026:12:22 14:10:15-05:00\n", "a: NOW\n");
        check("2026:12:22 14:10:15.12Z, 2026:12:22", "NOW, NOW");
        check("2026:12:21 14:10:15-05:00", "2026:12:21 14:10:15-05:00");
        check("x 20261222-1411-0900-0B21-B6C3E2360658", "x NEW");
        check("FF2311CF-4784-490F-9D4A-BC622420CF6C.", "NEW.");
        check("FF2311CF-4784-590F-9D4A-BC622420CF6C", "FF2311CF-4784-590F-9D4A-BC622420CF6C");
        check("Date = 1797985000\n", "Date = NOW\n");
        check("1577880000 11797985000 1797985000.5 0.5 s", "1577880000 11797985000 1797985000.5 0.5 s");
        now.inodes.insert("10163940".into());
        now.processing_time = true;
        let check = |s: &str, want: &str| hide(&now, s, want);
        check("Inode: 10163940, 110163940", "Inode: INODE, 110163940");
        check("Processing Time   : 0.109 s\n0.1 s\n", "Processing Time   : TIME s\nTIME s\n");
        check("\"ProcessingTime\": 0.109375,\n1.5", "\"ProcessingTime\": TIME,\n1.5");
        check("<x:ProcessingTime>0.1 s</x:ProcessingTime>\n12", "<x:ProcessingTime>TIME s</x:ProcessingTime>\n12");
    }

    #[test]
    fn identity() {
        let check = |s: &str, want: &str| {
            assert_eq!(String::from_utf8_lossy(&without_identity(s.into())), want);
        };
        let manual = "NAME\n    exifx - Read and write meta information in files\n\nSYNOPSIS\n";
        check(manual, "(manual)\n");
        check(&format!("a\n{manual}"), "a\n(manual)\n");
        let version = "ExifTool version 13.69\nPerl version 5\nPlatform: x\nOptional libraries:\n  A 1\n";
        check(version, "ExifTool version 13.69\nPlatform: x\n");
        check("13.69\n  a\n", "13.69\n  a\n");
    }

    #[test]
    fn edits() {
        let check = |change: &str, want: &[u8]| {
            let mut d = b"abcdef".to_vec();
            edit(&mut d, change);
            assert_eq!(d, want);
        };
        check("cut:2", b"ab");
        check("del:1:3", b"aef");
        check("ins:6:4142", b"abcdefAB");
        check("set:5:4142", b"abcdeA");
        check("set:9:41", b"abcdef");
    }
}
