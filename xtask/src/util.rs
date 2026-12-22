// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

/// Directory of the workspace.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new(".")).to_path_buf()
}

/// Directory with a copy of ExifTool.
pub fn exiftool_dir() -> PathBuf {
    let dir = std::env::var_os("EXIFTOOL_DIR").map_or_else(|| root().join("target/exiftool"), PathBuf::from);
    if !dir.join("lib/Image/ExifTool.pm").is_file() {
        eprintln!("ExifTool not found in {}. Get it with:", dir.display());
        eprintln!("  git clone --branch 13.70 https://github.com/exiftool/exiftool.git {}", dir.display());
        std::process::exit(2);
    }
    dir.canonicalize().unwrap_or(dir)
}

/// Version of the copy of ExifTool.
pub fn exiftool_version() -> String {
    let text = std::fs::read(exiftool_dir().join("lib/Image/ExifTool.pm")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let version = text.split_once("$VERSION = '").and_then(|(_, r)| r.split_once('\''));
    version.map_or("unknown", |(v, _)| v).to_string()
}

/// The times of the last change and of the last access that all test files have.
fn test_dates() -> (SystemTime, SystemTime) {
    // (The system changes the access time when the file is read, but only if it is before the time of the
    // last change. For Linux, it must also be less than a day ago: a time in the future is never changed.)
    let accessed = if cfg!(target_os = "linux") { 2_208_988_800 } else { 1_577_966_400 };
    let time = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    (time(1_577_880_000), time(accessed))
}

/// Give a test file a fixed date.
pub fn set_test_date(file: &Path) -> std::io::Result<()> {
    let (modified, accessed) = test_dates();
    let times = std::fs::FileTimes::new().set_modified(modified).set_accessed(accessed);
    std::fs::File::options().write(true).open(file)?.set_times(times)
}

/// Does a test file still have the date of [`set_test_date`]?
pub fn has_test_date(file: &Path) -> bool {
    let dates = std::fs::metadata(file).and_then(|m| Ok((m.modified()?, m.accessed()?)));
    dates.is_ok_and(|dates| dates == test_dates())
}

/// Split a line into words as a shell does, with single and double quotes.
pub fn shell_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\'' | '"' => {
                let w = cur.get_or_insert_default();
                w.extend(it.by_ref().take_while(|&x| x != c));
            }
            c if c.is_whitespace() => out.extend(cur.take()),
            c => cur.get_or_insert_default().push(c),
        }
    }
    out.extend(cur);
    out
}

/// Files below a directory, sorted by path.
pub fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push(e.path()),
                Ok(_) => out.push(e.path()),
                Err(_) => {}
            }
        }
    }
    out.sort();
    out
}

/// Directory for test files and the results of ExifTool. It can be shared by several
/// copies of the source.
pub fn work_dir() -> PathBuf {
    let default = || std::env::var_os("EXIFX_CONFORM").map_or_else(|| root().join("target/conform"), PathBuf::from);
    // (ExifTool has to run if its lines are recorded, so the known results can't be used)
    let dir = coverage_dir().map_or_else(default, |d| d.join("work"));
    let _ = std::fs::create_dir_all(&dir);
    dir.canonicalize().unwrap_or(dir)
}

/// The Perl interpreter that runs ExifTool.
pub fn perl() -> Command {
    let mut c = Command::new(if Path::new("/usr/bin/perl").exists() { "/usr/bin/perl" } else { "perl" });
    // the results depend on these
    c.env("TZ", TIME_ZONE).env("LC_ALL", "C").env("PERL_HASH_SEED", "0").env("PERL_PERTURB_KEYS", "0");
    c
}

/// Environment variables with which ExifTool finds the replacements for Perl modules that may not
/// be installed (`tools/testing/perl`), since exifx always has the functions of these modules. One
/// more module there makes the order of the fields in structures the same each time.
pub fn perl_modules() -> &'static [(&'static str, PathBuf)] {
    static VARS: OnceLock<Vec<(&str, PathBuf)>> = OnceLock::new();
    VARS.get_or_init(|| {
        let mut vars = vec![("PERL5LIB", root().join("tools/testing/perl")), ("PERL5OPT", "-MExifxTagOrder".into())];
        // (the program that does the work of the modules for compression)
        vars.extend(build(Some("testserver"), false).map(|p| ("EXIFX_CODEC", p)));
        // record which lines of ExifTool run
        if let Some(dir) = coverage_dir() {
            vars.extend([("EXIFX_COVERAGE", dir), ("PERL5OPT", "-d:ExifxCoverage".into())]);
        }
        vars
    })
}

/// Start a program. Only one thread does this at a time: on macOS, a pipe can't be opened and marked as
/// private in one step. A program that another thread starts in between would inherit it, and
/// whoever reads from the pipe would wait until that program ends, too.
pub fn spawn(c: &mut Command) -> std::io::Result<Child> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _lock = LOCK.lock();
    c.spawn()
}

/// Directory for lists of the lines of ExifTool that run in tests, if they are wanted.
pub fn coverage_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("EXIFX_COVERAGE")?);
    std::fs::create_dir_all(&dir).ok()?;
    dir.canonicalize().ok()
}

/// Is there a message of ExifTool such as "Install IO::Uncompress::Brotli to decode ..."?
pub fn needs_module(text: &[u8]) -> bool {
    let text = String::from_utf8_lossy(text);
    text.split("Install ").skip(1).any(|s| s.split(' ').next().is_some_and(|w| w.contains("::")))
}

/// Time zone for all tests.
pub const TIME_ZONE: &str = "America/Toronto";

/// Number of processes to run at the same time: `EXIFX_JOBS`, or two thirds of the number of
/// processors to leave some for others.
pub fn jobs() -> usize {
    let n = std::env::var("EXIFX_JOBS").ok().and_then(|s| s.parse().ok());
    n.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| (n.get() * 2 / 3).max(2)))
}

/// Build the exifx program, or an example. Returns its path.
pub fn build(example: Option<&str>, release: bool) -> Option<PathBuf> {
    match example {
        Some(name) => build_target("--example", name, release),
        None => build_program("exifx", release),
    }
}

/// Build one of the programs. Returns its path.
pub fn build_program(name: &str, release: bool) -> Option<PathBuf> {
    build_target("--bin", name, release)
}

fn build_target(kind: &str, name: &str, release: bool) -> Option<PathBuf> {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.current_dir(root()).args(["build", "--quiet", "--package", "exifx", "--message-format", "json-render-diagnostics"]);
    c.args([kind, name]);
    if release {
        c.arg("--release");
    }
    let out = c.stderr(Stdio::inherit()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    // the path of the program is in the last message that has one
    let text = String::from_utf8_lossy(&out.stdout);
    let key = "\"executable\":\"";
    let p = text.lines().filter_map(|l| l.split_once(key)).filter_map(|(_, r)| r.split_once('"')).next_back()?.0;
    Some(PathBuf::from(p.replace("\\\\", "\\")))
}

/// Call a function for all numbers below `count`, in several threads. The function also
/// gets the number of the thread. Returns the results in order.
pub fn parallel<R: Send>(count: usize, jobs: usize, f: impl Fn(usize, usize) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(count));
    std::thread::scope(|s| {
        for w in 0..jobs.clamp(1, count.max(1)) {
            let (next, results, f) = (&next, &results, &f);
            s.spawn(move || loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    break;
                }
                let r = f(i, w);
                results.lock().unwrap().push((i, r));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, r)| r).collect()
}

/// FNV-1a hash, for names in the cache.
pub fn hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3))
}

/// Get a directory of files made by a script from ExifTool. They are only made again if
/// the script or something else they depend on has changed.
///
/// `make` gets the name of an empty directory and returns false if it fails.
pub fn generated(kind: &str, depends: &[&Path], refresh: bool, make: impl FnOnce(&Path) -> bool) -> Option<PathBuf> {
    let mut data = std::fs::read(exiftool_dir().join("lib/Image/ExifTool.pm")).unwrap_or_default();
    data.extend(depends.iter().flat_map(|p| std::fs::read(p).unwrap_or_default()));
    generated_from(kind, &data, refresh, make)
}

/// The same for files that depend on something else, given by `key`.
pub fn generated_from(kind: &str, key: &[u8], refresh: bool, make: impl FnOnce(&Path) -> bool) -> Option<PathBuf> {
    let key = hash(key);
    let parent = work_dir().join(kind);
    let dir = parent.join(format!("{key:016x}"));
    if dir.join("complete").exists() {
        if !refresh {
            return Some(dir);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    // remove those of old versions of the script (others may have directories here, too)
    let day = Duration::from_secs(24 * 3600);
    for e in std::fs::read_dir(&parent).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let generated = match name.strip_prefix('.') {
            Some(pid) => pid.parse::<u32>().is_ok(),
            None => name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit()),
        };
        let age = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if generated && age.is_some_and(|a| a > day) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    // (another process may be doing the same)
    let tmp = parent.join(format!(".{}", std::process::id()));
    std::fs::create_dir_all(&tmp).ok()?;
    if !make(&tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return None;
    }
    std::fs::write(tmp.join("complete"), "").ok()?;
    if std::fs::rename(&tmp, &dir).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    dir.join("complete").exists().then_some(dir)
}
