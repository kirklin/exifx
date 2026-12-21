// SPDX-License-Identifier: GPL-3.0-or-later
//! Comparison of both programs on Windows, where names of files, their attributes and times, the arguments and
//! the ends of lines are different.
//!
//! Groups of commands (`tests/windows/commands.txt`) run in the same directory with ExifTool and then with exifx. They
//! must print the same, and leave the same files. The other tasks need a Unix system, since they use its shell and run
//! parts of ExifTool in processes that are copied. This one runs there, too, which shows whether a command
//! is worth testing.

use crate::util;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const USAGE: &str = "\
Usage: cargo xtask windows [OPTIONS] [TEXT]

Compares the output of the commands in tests/windows/commands.txt and the files that they write with
those of ExifTool. Only groups with this TEXT in their title are run. The complete output of commands
with differences is kept in target/windows/exiftool.txt and target/windows/exifx.txt.

  --exiftool PROGRAM   the program to compare with (default: the script in EXIFTOOL_DIR)
  --show N             number of different lines to show for each command (default 12)
  --release            test the release build";

/// Files that are longer are described by their checksum only.
const MAX_TEXT: usize = 200;

/// A command that takes longer than this is stopped.
const TIME_LIMIT: Duration = Duration::from_secs(60);

struct Opts {
    exiftool: Option<PathBuf>,
    show: usize,
    release: bool,
    text: String,
}

/// Commands that run in the same directory.
struct Group<'a> {
    title: &'a str,
    lines: Vec<&'a str>,
}

/// What a program printed.
struct Output {
    command: String,
    /// The standard output, the standard error, and the exit status with the files.
    parts: [Vec<u8>; 3],
}

pub fn main(args: &[String]) -> bool {
    let mut opts = Opts { exiftool: None, show: 12, release: false, text: String::new() };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--exiftool" => opts.exiftool = args.next().map(PathBuf::from),
            "--show" => opts.show = args.next().and_then(|n| n.parse().ok()).unwrap_or(opts.show),
            "--release" => opts.release = true,
            text if !text.starts_with('-') => opts.text = text.into(),
            _ => {
                eprintln!("{USAGE}");
                return false;
            }
        }
    }
    let Some(exifx) = util::build(None, opts.release) else { return false };
    let text = match std::fs::read_to_string(util::root().join("tests/windows/commands.txt")) {
        Ok(text) => text.replace("\r\n", "\n"),
        Err(e) => {
            eprintln!("tests/windows/commands.txt: {e}");
            return false;
        }
    };
    let kept = ["exiftool", "exifx"].map(|name| work_dir().join(name).with_extension("txt"));
    for file in &kept {
        let _ = std::fs::remove_file(file);
    }
    let (mut total, mut failed) = (0, 0);
    for group in groups(&text).iter().filter(|g| g.title.contains(&opts.text)) {
        let start = Instant::now();
        let theirs = run(group, "exiftool", || exiftool(opts.exiftool.as_deref()));
        let between = Instant::now();
        let ours = run(group, "exifx", || Command::new(&exifx));
        println!("[{}] {:.1?} and {:.1?}", group.title, between - start, between.elapsed());
        for (theirs, ours) in theirs.iter().zip(&ours) {
            total += 1;
            let difference = compare(theirs, ours, opts.show);
            if !difference.is_empty() {
                failed += 1;
                println!("\n[{}] {}\n{difference}", group.title, theirs.command);
                for (file, output) in kept.iter().zip([theirs, ours]) {
                    if let Err(e) = keep(file, group.title, output) {
                        eprintln!("{}: {e}", file.display());
                    }
                }
            }
        }
    }
    println!("\n{} of {total} commands have the same result", total - failed);
    total > 0 && failed == 0
}

/// Where the commands run and the results are kept.
fn work_dir() -> PathBuf {
    util::root().join("target/windows")
}

/// Add everything that a command has printed to a file.
fn keep(file: &Path, title: &str, output: &Output) -> std::io::Result<()> {
    let mut f = File::options().create(true).append(true).open(file)?;
    writeln!(f, "\n=== [{title}] {}", output.command)?;
    output.parts.iter().try_for_each(|part| f.write_all(&hide_times(part)))
}

fn groups(text: &str) -> Vec<Group<'_>> {
    let mut groups: Vec<Group> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            groups.push(Group { title, lines: Vec::new() });
        } else if let Some(group) = groups.last_mut().filter(|_| !line.is_empty() && !line.starts_with('#')) {
            group.lines.push(line);
        }
    }
    groups
}

/// The command that starts ExifTool.
fn exiftool(program: Option<&Path>) -> Command {
    let Some(program) = program else {
        let mut c = util::perl();
        c.env_remove("TZ").envs(util::perl_modules().iter().cloned()).arg(util::exiftool_dir().join("exiftool"));
        return c;
    };
    let mut c = Command::new(program);
    // (the order of the keys of hashes is always the same)
    c.env("PERL_HASH_SEED", "0").env("PERL_PERTURB_KEYS", "0");
    c
}

/// Run a group of commands with a program in an empty directory. The directory keeps the name of the program afterwards.
fn run(group: &Group, name: &str, program: impl Fn() -> Command) -> Vec<Output> {
    let work = work_dir();
    let dir = work.join("test");
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("{}: {e}", dir.display());
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut before = describe(&dir);
    for line in &group.lines {
        if let Some(step) = line.strip_prefix(':') {
            let words = util::shell_words(step);
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            if words == ["windows"] {
                if !cfg!(windows) {
                    break;
                }
            } else if let Err(e) = prepare(&dir, &words) {
                eprintln!("[{}]{step}: {e}", group.title);
            }
            before = describe(&dir);
            continue;
        }
        let mut result = execute(line, &dir, program());
        // only files that have changed
        let after = describe(&dir);
        for file in after.iter().filter(|f| !before.contains(f)) {
            result.parts[2].extend_from_slice(format!("{file}\n").as_bytes());
        }
        for file in before.iter().filter(|f| !after.contains(f)) {
            let name = file.split(" (").next().unwrap_or_default();
            if !after.iter().any(|a| a.split(" (").next() == Some(name)) {
                result.parts[2].extend_from_slice(format!("no longer there: {name}\n").as_bytes());
            }
        }
        before = after;
        out.push(result);
    }
    // keep the files of the last group for inspection
    let kept = work.join(name).join(group.title);
    let _ = std::fs::remove_dir_all(&kept);
    let _ = std::fs::create_dir_all(work.join(name));
    if std::fs::rename(&dir, &kept).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    out
}

/// Create files for the commands.
fn prepare(dir: &Path, words: &[&str]) -> std::io::Result<()> {
    let images = util::root().join("tests/images");
    match words {
        ["mkdir", name] => std::fs::create_dir_all(dir.join(name)),
        ["copy", "*", name] => {
            std::fs::create_dir_all(dir.join(name))?;
            for image in util::files_below(&images) {
                copy(&image, &dir.join(name).join(image.file_name().unwrap_or_default()))?;
            }
            Ok(())
        }
        ["copy", image] => copy(&images.join(image), &dir.join(image)),
        ["copy", image, name] => copy(&images.join(image), &dir.join(name)),
        ["add", name] => copy(&util::root().join("tests/windows").join(name), &dir.join(name)),
        ["write", name, text] => {
            let file = dir.join(name);
            std::fs::write(&file, unescape(text))?;
            // (a stream of a file has no times of its own)
            if name.contains(':') { Ok(()) } else { util::set_test_date(&file) }
        }
        ["attributes", number, name] => set_attributes(&dir.join(name), number.parse().unwrap_or(0)),
        _ => Err(std::io::ErrorKind::InvalidInput.into()),
    }
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::write(to, std::fs::read(from)?)?;
    util::set_test_date(to)
}

/// Replace \n, \r, \t, \\ and \xNN.
fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, more @ ..] = rest {
        rest = more;
        match (first, more) {
            (b'\\', [b'x', a, b, after @ ..]) => {
                let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                out.push(digit(*a) << 4 | digit(*b));
                rest = after;
            }
            (b'\\', [c, after @ ..]) => {
                out.push(match c {
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    c => *c,
                });
                rest = after;
            }
            (c, _) => out.push(*c),
        }
    }
    out
}

#[cfg(windows)]
fn set_attributes(file: &Path, attributes: u32) -> std::io::Result<()> {
    Command::new("attrib")
        .args([(1, "r"), (2, "h"), (4, "s")].map(|(bit, c)| format!("{}{c}", if attributes & bit != 0 { "+" } else { "-" })))
        .arg(file)
        .status()
        .map(|_| ())
}

#[cfg(not(windows))]
fn set_attributes(file: &Path, attributes: u32) -> std::io::Result<()> {
    let mut permissions = std::fs::metadata(file)?.permissions();
    permissions.set_readonly(attributes & 1 != 0);
    std::fs::set_permissions(file, permissions)
}

/// Run a command.
fn execute(line: &str, dir: &Path, mut c: Command) -> Output {
    let mut words = util::shell_words(line);
    let start = words.iter().position(|w| w == "exiftool").unwrap_or(0);
    for var in words.drain(..start) {
        let (name, value) = var.split_once('=').unwrap_or((&var, ""));
        c.env(name, value);
    }
    let input = words.iter().position(|w| w == "<").map(|i| words.split_off(i)).unwrap_or_default();
    let stdin = match input.get(1).map(|name| File::open(dir.join(name))) {
        Some(Ok(file)) => file.into(),
        Some(Err(e)) => {
            eprintln!("{line}: {e}");
            Stdio::null()
        }
        None => Stdio::null(),
    };
    c.args(words.iter().skip(1).map(OsString::from)).current_dir(dir).stdin(stdin);
    let parts = match c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(child) => finish(child),
        Err(e) => [Vec::new(), e.to_string().into_bytes(), Vec::new()],
    };
    Output { command: line.to_string(), parts }
}

/// The output of a program and its exit status.
fn finish(mut child: Child) -> [Vec<u8>; 3] {
    fn read(pipe: Option<impl Read>) -> Vec<u8> {
        let mut data = Vec::new();
        let _ = pipe.map(|mut p| p.read_to_end(&mut data));
        data
    }
    let (out, err) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|s| {
        let (out, err) = (s.spawn(|| read(out)), s.spawn(|| read(err)));
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break format!("exit status {}\n", status.code().unwrap_or(-1)),
                Ok(None) if start.elapsed() < TIME_LIMIT => std::thread::sleep(Duration::from_millis(2)),
                Ok(None) => {
                    stop(&mut child);
                    break format!("stopped after {} seconds\n", TIME_LIMIT.as_secs());
                }
                Err(e) => break format!("{e}\n"),
            }
        };
        [out.join().unwrap_or_default(), err.join().unwrap_or_default(), status.into_bytes()]
    })
}

/// Stop a program. (On Windows, ExifTool is started by another program, so that must be done for both.)
fn stop(child: &mut Child) {
    if cfg!(windows) {
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Description of all files below a directory: name, attributes, length and contents, and the times if they aren't
/// those of the test.
fn describe(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for file in util::files_below(dir) {
        let name = file.strip_prefix(dir).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        let mut data = Vec::new();
        let read = File::open(&file).and_then(|mut f| f.read_to_end(&mut data));
        let mut text = match read {
            Ok(n) => format!("{name} ({n} bytes {:08x}", util::hash(&hide_times(&data)) as u32),
            Err(e) => format!("{name} ({e}"),
        };
        if let Ok(info) = file.symlink_metadata() {
            let days = |t: std::io::Result<std::time::SystemTime>| {
                let t = t.ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
                let is_new = t.as_secs().abs_diff(now()) < 24 * 3600;
                Some(if is_new { "now".into() } else { t.as_secs().to_string() })
            };
            text += &format!(", modified {}", days(info.modified()).unwrap_or_default());
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                text += &format!(", created {}", days(info.created()).unwrap_or_default());
                text += &format!(", attributes {:x}", info.file_attributes());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                text += &format!(", mode {:o}", info.mode());
            }
        }
        text += ")";
        if !data.is_empty() && data.len() <= MAX_TEXT {
            text += &format!(" {}", data.escape_ascii());
        }
        out.push(text);
    }
    out
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

/// The lines that are different, or an empty string.
fn compare(theirs: &Output, ours: &Output, max: usize) -> String {
    let mut out = String::new();
    let names = ["standard output", "standard error", "files and status"];
    for (name, (a, b)) in names.iter().zip(theirs.parts.iter().zip(&ours.parts)) {
        let (a, b) = (hide_times(a), hide_times(b));
        if a == b {
            continue;
        }
        let (a, b): (Vec<&[u8]>, Vec<&[u8]>) = (lines(&a), lines(&b));
        let mut shown = Vec::new();
        for (sign, line) in diff(&a, &b) {
            let text = line.escape_ascii().to_string();
            shown.push(format!("    {sign} {}", text.chars().take(300).collect::<String>()));
        }
        out += &format!("  {name}: {} different lines (- ExifTool, + exifx)\n", shown.len());
        let more = shown.len().saturating_sub(max);
        shown.truncate(max);
        out += &(shown.join("\n") + "\n");
        if more > 0 {
            out += &format!("    ({more} more)\n");
        }
    }
    out
}

fn lines(text: &[u8]) -> Vec<&[u8]> {
    text.split_inclusive(|b| *b == b'\n').collect()
}

/// Lines that are only in one of the texts, in order. After a difference, the texts continue with the next line that
/// both have.
fn diff<'a>(a: &[&'a [u8]], b: &[&'a [u8]]) -> Vec<(char, &'a [u8])> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
            continue;
        }
        // the nearest pair of equal lines
        let next = (1..200).find_map(|n| {
            (0..=n).map(|k| (i + k, j + n - k)).find(|&(x, y)| x < a.len() && y < b.len() && a[x] == b[y])
        });
        let (x, y) = next.unwrap_or(((i + 1).min(a.len()), (j + 1).min(b.len())));
        out.extend(a[i..x].iter().map(|l| ('-', *l)));
        out.extend(b[j..y].iter().map(|l| ('+', *l)));
        (i, j) = (x, y);
    }
    out.extend(a[i..].iter().map(|l| ('-', *l)));
    out.extend(b[j..].iter().map(|l| ('+', *l)));
    out
}

/// Replace the times of today and yesterday, which are different each time: dates like "2026:12:23 01:02:03.45-05:00" and
/// seconds since 1970.
fn hide_times(text: &[u8]) -> Vec<u8> {
    let days = [now(), now() - 24 * 3600].map(date);
    let digits = |text: &[u8]| text.iter().take_while(|b| b.is_ascii_digit()).count();
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let len = if let Some(day) = days.iter().find(|d| rest.starts_with(d.as_bytes())) {
            day.len() + rest[day.len()..].iter().take_while(|b| b" 0123456789:.+-Z".contains(b)).count()
        } else if digits(rest) == 10 && !out.last().is_some_and(u8::is_ascii_digit) {
            let time = rest[..10].iter().fold(0, |n, b| n * 10 + u64::from(b - b'0'));
            // (there may be a fraction)
            let fraction = rest[10..].strip_prefix(b".").map_or(0, |f| digits(f) + 1);
            if time.abs_diff(now()) < 24 * 3600 { 10 + fraction } else { 0 }
        } else {
            0
        };
        if len > 0 {
            i += len;
            out.extend_from_slice(b"(now)");
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// A date like "2026:12:23".
fn date(time: u64) -> String {
    // (from Howard Hinnant's algorithms for dates)
    let days = (time / 86400) as i64 + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    format!("{}:{m:02}:{d:02}", year + era * 400 + i64::from(m <= 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(0), "1970:01:01");
        assert_eq!(date(951_782_400), "2000:02:29");
        assert_eq!(date(1_798_000_000), "2026:12:23");
        let text = format!("Date: {} 01:02:03.25-05:00\nMake: 2020:01:01 00:00:00", date(now()));
        assert_eq!(hide_times(text.as_bytes()), b"Date: (now)\nMake: 2020:01:01 00:00:00");
        let text = format!("x {}.5 {}0 12345", now() - 100, now());
        assert_eq!(hide_times(text.as_bytes()), format!("x (now) {}0 12345", now()).as_bytes());
    }

    #[test]
    fn different_lines() {
        let show = |a: &str, b: &str| {
            let (a, b) = (lines(a.as_bytes()), lines(b.as_bytes()));
            diff(&a, &b).iter().map(|(sign, l)| format!("{sign}{}", l.trim_ascii_end().escape_ascii())).collect::<Vec<_>>()
        };
        assert!(show("a\nb\n", "a\nb\n").is_empty());
        assert_eq!(show("a\nb\nc\n", "a\nc\n"), ["-b"]);
        assert_eq!(show("a\nb\nc\n", "a\nx\nc\nd\n"), ["-b", "+x", "+d"]);
    }

    #[test]
    fn escapes() {
        assert_eq!(unescape(r"a\nb\\\xff\t"), b"a\nb\\\xff\t");
    }
}
