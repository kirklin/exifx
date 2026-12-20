// SPDX-License-Identifier: GPL-3.0-or-later
//! Shows how many tests pass, and what is different in the others.

use super::reference::Record;
use super::run::{Dirs, Outcome, Runner, exiftool, exifx};
use super::{Opts, Results, Test, command_line};
use crate::conform::{diff_lines, first_byte};
use crate::util;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

pub struct Report<'a> {
    pub o: &'a Opts,
    pub tests: &'a [Test<'a>],
    pub known: &'a HashMap<u64, Record>,
    pub results: &'a Results,
    pub dirs: &'a Dirs,
    pub program: &'a Path,
    /// Number of tests that weren't selected
    pub skipped: usize,
}

/// Number of tests, and how many of them pass: for all tests and for those that write a file.
#[derive(Default, Clone, Copy)]
struct Count {
    all: [usize; 2],
    written: [usize; 2],
}

impl Count {
    fn add(&mut self, ok: bool, written: bool) {
        for (c, counts) in [(&mut self.all, true), (&mut self.written, written)] {
            c[0] += usize::from(counts && ok);
            c[1] += usize::from(counts);
        }
    }

    fn row(&self, name: &str) {
        let [a, b] = self.all;
        let mark = if a == b { "" } else { "  *" };
        if self.written[1] == 0 {
            println!("{name:32} {a:7} / {b:6}{:19}{mark}", "");
        } else {
            println!("{name:32} {a:7} / {b:6}   {:6} / {:6} {mark}", self.written[0], self.written[1]);
        }
    }
}

impl Report<'_> {
    /// Does this test pass? (None if there is no reliable result of ExifTool.)
    fn passes(&self, i: usize) -> Option<bool> {
        let k = self.known.get(&self.tests.get(i)?.key)?;
        let (text, files, _) = self.results.get(i)?.as_ref()?;
        Some(k.text == *text && k.files == *files)
    }

    /// Print the number of tests that pass. Returns false if a test fails that shouldn't.
    pub fn print(&self, time: Duration) -> bool {
        let mut formats: BTreeMap<(&str, &str), Count> = BTreeMap::new();
        let mut types: BTreeMap<&str, Count> = BTreeMap::new();
        let (mut passed, mut sum, mut crashed) = (HashSet::new(), Count::default(), 0);
        let (mut unstable, mut modules, mut died) = (0, 0, 0);
        let (mut text_only, mut files_only) = (0, 0);
        for (i, t) in self.tests.iter().enumerate() {
            let Some(ok) = self.passes(i) else {
                match self.known.get(&t.key) {
                    Some(k) if k.needs_module() => modules += 1,
                    Some(k) if k.has_died() => died += 1,
                    _ => unstable += 1,
                }
                continue;
            };
            let (Some(k), Some(Some((text, _, end)))) = (self.known.get(&t.key), self.results.get(i)) else { continue };
            if ok {
                passed.insert(t.key);
            } else {
                crashed += usize::from(end.is_some());
                text_only += usize::from(k.text != *text && self.files_match(i));
                files_only += usize::from(k.text == *text);
            }
            for c in [&mut sum, formats.entry((t.kind, t.format)).or_default(), types.entry(t.file_type).or_default()] {
                c.add(ok, k.is_written());
            }
        }
        println!("{:32} {:>7} / total   written / total", "Tests", "pass");
        for ((kind, format), c) in &formats {
            c.row(&format!("{kind} {format}"));
        }
        if types.len() > 1 {
            println!("\n{:32} {:>7} / total   written / total", "File type", "pass");
            types.iter().for_each(|(t, c)| c.row(t));
        }
        let [pass, total] = sum.all;
        let [written, all] = sum.written;
        println!("\n{pass} of {total} tests pass, {written} of {all} that write a file ({:.1} s)", time.as_secs_f64());
        if pass < total {
            println!(
                "{} fail: only the messages differ in {text_only}, only the files in {files_only}; \
                 {crashed} crashed or took too long",
                total - pass
            );
        }
        if self.skipped > 0 {
            println!("{} other tests weren't selected (use --all or another --seed)", self.skipped);
        }
        if unstable > 0 {
            println!("{unstable} tests aren't used because the result of ExifTool isn't always the same");
        }
        if modules > 0 {
            println!("{modules} tests aren't used because ExifTool needs a Perl module that isn't installed");
        }
        if died > 0 {
            println!("{died} tests aren't used because ExifTool stops with an error of Perl");
        }
        self.save(&passed);
        self.baseline(&passed).unwrap_or(pass == total)
    }

    fn files_match(&self, i: usize) -> bool {
        let record = self.known.get(&self.tests[i].key);
        matches!((record, &self.results[i]), (Some(k), Some((_, files, _))) if k.files == *files)
    }

    fn save(&self, passed: &HashSet<u64>) {
        let Some(f) = &self.o.save else { return };
        let mut keys: Vec<String> = passed.iter().map(|k| format!("{k:016x}\n")).collect();
        keys.sort();
        if let Err(e) = std::fs::write(f, keys.concat()) {
            eprintln!("{}: {e}", f.display());
        }
    }

    /// Compare with a list of tests that passed before.
    fn baseline(&self, passed: &HashSet<u64>) -> Option<bool> {
        let text = std::fs::read_to_string(self.o.baseline.as_ref()?).unwrap_or_default();
        let old: HashSet<u64> = text.lines().filter_map(|l| u64::from_str_radix(l, 16).ok()).collect();
        let lost: Vec<&Test> =
            self.tests.iter().filter(|t| old.contains(&t.key) && !passed.contains(&t.key)).collect();
        if !lost.is_empty() {
            println!("\n{} tests passed before but fail now:", lost.len());
            for t in lost.iter().take(40) {
                println!("  {} {} {} #{:08x}", t.kind, t.name, t.file_type, t.key >> 32);
            }
        }
        Some(lost.is_empty())
    }

    /// Show what is different in the tests that failed.
    pub fn details(&self) {
        let failed: Vec<&Test> = match self.results.is_empty() {
            true => self.tests.iter().collect(),
            false => (0..self.tests.len()).filter(|i| self.passes(*i) == Some(false)).map(|i| &self.tests[i]).collect(),
        };
        if failed.is_empty() {
            return;
        }
        println!();
        if self.o.view {
            let (want, got) = self.run_again(&[failed[0]], |_, want, got| (want, got)).swap_remove(0);
            return view(failed[0], &want, &got, self.dirs);
        }
        if self.o.group {
            return self.groups(&failed);
        }
        // failures for different tags are more interesting than for different values
        let mut seen = HashSet::new();
        let (mut list, rest): (Vec<&Test>, Vec<&Test>) =
            failed.iter().partition(|t| seen.insert((t.kind, t.format, t.name)));
        list.extend(rest);
        let step = (list.len() / self.o.max.max(1)).max(1);
        let list: Vec<&Test> = list.into_iter().step_by(step).take(self.o.max).collect();
        let texts = match self.o.show {
            0 => vec![String::new(); list.len()],
            n => self.run_again(&list, |t, want, got| self.compare(t, &want, &got, n).1),
        };
        for (t, text) in list.iter().zip(texts) {
            println!("FAIL {}\n{text}", describe(t));
        }
        if failed.len() > self.o.max {
            println!("... and {} others (use -n to see more, or --group)", failed.len() - self.o.max);
        }
    }

    /// Run some tests with both programs.
    fn run_again<R: Send>(&self, tests: &[&Test], f: impl Fn(&Test, Outcome, Outcome) -> R + Sync) -> Vec<R> {
        let (reference, tested) = (|| exiftool(0), || exifx(self.program));
        let runners: Vec<Mutex<Option<[Runner; 2]>>> = (0..self.o.jobs).map(|_| Mutex::new(None)).collect();
        util::parallel(tests.len(), self.o.jobs, |i, worker| {
            let t = tests[i];
            let mut runner = runners[worker].lock().unwrap_or_else(|e| e.into_inner());
            let [perl, rust] = runner.get_or_insert_with(|| {
                [
                    Runner::new(self.dirs.worker(&format!("perl{worker}")), &reference),
                    Runner::new(self.dirs.worker(&format!("exifx{worker}")), &tested),
                ]
            });
            let alone = t.is_alone() || self.known.get(&t.key).is_some_and(Record::is_alone);
            f(t, perl.run(t, alone), rust.run(t, alone))
        })
    }

    /// Compare the results of both programs in detail: kind of the difference and description.
    fn compare(&self, t: &Test, want: &Outcome, got: &Outcome, max: usize) -> (String, String) {
        let recorded = self.known.get(&t.key).is_some_and(|k| (k.text, k.files) == want.hashes());
        if !recorded {
            const TEXT: &str = "the result of ExifTool isn't the recorded one any more (use --refresh)";
            return (TEXT.into(), format!("    {TEXT}\n"));
        }
        (kind_of_difference(want, got), difference(want, got, max))
    }

    /// Group the failures by the kind of the difference, with an example for each.
    fn groups(&self, failed: &[&Test]) {
        // (running ExifTool again for all of them would take too long)
        let most = self.o.max.max(2000);
        let step = failed.len().div_ceil(most).max(1);
        let some: Vec<&Test> = failed.iter().step_by(step).copied().collect();
        let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
        let kinds = self.run_again(&some, |t, want, got| self.compare(t, &want, &got, 4));
        for (i, (kind, _)) in kinds.iter().enumerate() {
            groups.entry(kind.clone()).or_default().push(i);
        }
        let mut list: Vec<(&String, &Vec<usize>)> = groups.iter().collect();
        list.sort_by_key(|(kind, tests)| (std::cmp::Reverse(tests.len()), *kind));
        println!("{} of {} failures in {} groups:", some.len(), failed.len(), list.len());
        for (kind, tests) in list.iter().take(self.o.max) {
            // (the shortest command is the best example)
            let Some(&i) = tests.iter().min_by_key(|i| some[**i].args.len()) else { continue };
            let formats: BTreeSet<&str> = tests.iter().map(|i| some[*i].format).collect();
            let formats: Vec<&str> = formats.into_iter().take(6).collect();
            println!("\n{} times ({}): {kind}", tests.len(), formats.join(", "));
            println!("  {}\n{}", describe(some[i]), kinds[i].1);
        }
        if list.len() > self.o.max {
            println!("... and {} other groups (use -n to see more)", list.len() - self.o.max);
        }
    }
}

fn describe(t: &Test) -> String {
    format!("#{:08x} {} {} {} ({}): {}", t.key >> 32, t.kind, t.name, t.file_type, t.format, command_line(t))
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
        let lines = diff_lines(a, b);
        for (c, line) in lines.iter().take(max) {
            let line: String = String::from_utf8_lossy(line).chars().take(300).collect();
            s += &format!("    {c} {line}\n");
        }
        if lines.len() > max {
            s += "    ...\n";
        }
    }
    let names: BTreeSet<&String> = want.files.keys().chain(got.files.keys()).collect();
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
            s += &format!("    {name}: {}", first_byte(&a.0, &b.0));
        }
    }
    s
}

/// Text that is the same for differences that probably have the same cause.
fn kind_of_difference(want: &Outcome, got: &Outcome) -> String {
    if let Some(e) = &got.end {
        let err = String::from_utf8_lossy(&got.err);
        let panic = err.lines().find(|l| l.contains("panicked at")).unwrap_or("");
        return format!("{e} {panic}");
    }
    for (a, b) in [(&want.err, &got.err), (&want.out, &got.out)] {
        let lines = diff_lines(a, b);
        if lines.is_empty() {
            continue;
        }
        let first = |sign: char| {
            let line = lines.iter().find(|(c, _)| *c == sign).map(|(_, l)| String::from_utf8_lossy(l).into_owned());
            line.map_or_else(String::new, |l| format!("\n  {sign} {}", without_values(&l)))
        };
        return first('-') + &first('+');
    }
    let names: BTreeSet<&String> = want.files.keys().chain(got.files.keys()).collect();
    for name in names {
        match (want.files.get(name), got.files.get(name)) {
            (Some(a), Some(b)) if a.0 != b.0 => {
                let size = b.0.len() as i64 - a.0.len() as i64;
                let size = if size == 0 { "same size".into() } else { format!("{size:+} bytes") };
                return format!("different content, {size}");
            }
            (Some(a), Some(b)) if a.1 != b.1 => return "different attributes".into(),
            (Some(_), None) => return "file missing".into(),
            (None, Some(_)) => return "file that shouldn't be there".into(),
            _ => {}
        }
    }
    "none when run again".into()
}

/// Remove numbers, and the names of tags and files, from a message.
fn without_values(line: &str) -> String {
    let mut s = String::new();
    let mut quoted = false;
    for c in line.chars().take(200) {
        match c {
            '\'' if quoted || s.ends_with(' ') || s.ends_with('(') => quoted = !quoted,
            _ if quoted => continue,
            '0'..='9' if s.ends_with('N') => continue,
            '0'..='9' => {
                s.push('N');
                continue;
            }
            _ => {}
        }
        s.push(c);
    }
    // "Can't convert value for IFD0:Artist"
    let is_tag = |w: &str| w.split_once(':').is_some_and(|(a, b)| a.len() > 1 && b.len() > 1);
    let words: Vec<&str> = s.split(' ').map(|w| if is_tag(w) { "TAG" } else { w }).collect();
    words.join(" ")
}

/// Show everything about a test.
fn view(t: &Test, want: &Outcome, got: &Outcome, dirs: &Dirs) {
    println!("{}\n", describe(t));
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
    let write = |f: &Path, content: &[u8]| {
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&keep));
        let _ = std::fs::write(f, content);
    };
    for (dir, o) in [("exiftool", want), ("exifx", got)] {
        o.files.iter().for_each(|(name, (content, _))| write(&keep.join(dir).join(name), content));
    }
    println!("\nThe files are in {}", keep.display());
    let runner = Runner::new(dirs.worker("view"), &|| exiftool(0));
    for (name, a) in &want.files {
        let Some(b) = got.files.get(name).filter(|b| b.0 != a.0) else { continue };
        println!("\nDifferences of {name} (exiftool -v3 -U):");
        let dump = |content: &[u8]| {
            write(&runner.dir.join("out").join(name), content);
            runner.run_alone(&["-v3".into(), "-U".into(), format!("out/{name}").into_bytes()], None).out
        };
        for (c, line) in diff_lines(&dump(&a.0), &dump(&b.0)).iter().take(200) {
            println!("{c} {}", String::from_utf8_lossy(line));
        }
    }
}

/// Show what ExifTool prints and writes for some of the tests.
pub fn view_reference(o: &Opts, tests: &[Test], known: &HashMap<u64, Record>, dirs: &Dirs) {
    let command = || exiftool(0);
    let mut runner = Runner::new(dirs.worker("perl"), &command);
    for t in tests.iter().step_by((tests.len() / o.max.max(1)).max(1)) {
        let r = runner.run(t, t.is_alone() || known.get(&t.key).is_some_and(Record::is_alone));
        println!("\n{}", describe(t));
        print!("{}{}", String::from_utf8_lossy(&r.out), String::from_utf8_lossy(&r.err));
        r.files.iter().for_each(|(name, (d, a))| println!("{name}: {} bytes {a}", d.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_without_values() {
        let check = |line: &str, want: &str| assert_eq!(without_values(line), want);
        check("Warning: Can't convert IFD0:Artist (not in PrintConv)", "Warning: Can't convert TAG (not in PrintConv)");
        check("Warning: Tag 'xyz' is not defined", "Warning: Tag '' is not defined");
        check("    12 image files updated", "    N image files updated");
        check("Error: File not found - out/a10.jpg", "Error: File not found - out/aN.jpg");
    }

    #[test]
    fn kinds_of_differences() {
        let file = |s: &str| {
            let files = [("a".to_string(), (s.into(), String::new()))].into();
            Outcome { files, ..Outcome::default() }
        };
        assert_eq!(kind_of_difference(&file("abc"), &file("abd")), "different content, same size");
        assert_eq!(kind_of_difference(&file("abc"), &file("ab")), "different content, -1 bytes");
        assert_eq!(kind_of_difference(&file("abc"), &Outcome::default()), "file missing");
        let text = |s: &str| Outcome { err: s.into(), ..Outcome::default() };
        assert_eq!(kind_of_difference(&text("a 1\nb\n"), &text("a 2\nb\n")), "\n  - a N\n  + a N");
    }
}
