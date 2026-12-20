// SPDX-License-Identifier: GPL-3.0-or-later
//! The results of ExifTool. They are kept as checksums, so that those of hundreds of thousands
//! of tests can be loaded in a moment.

use super::run::{BLOCK, Dirs, Outcome, Progress, Runner, blocks, exiftool};
use super::{Opts, Test, command_line};
use crate::util;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Checksums of the result of a test.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Record {
    pub text: u64,
    pub files: u64,
    flags: u64,
}

/// ExifTool doesn't always give the same result.
const UNSTABLE: u64 = 1;
/// The result depends on what was done before, so a process is started just for this test.
const ALONE: u64 = 2;
/// A file was written that isn't just a copy.
const WRITTEN: u64 = 4;
/// A Perl module isn't installed that ExifTool needs for this.
const MODULE: u64 = 8;
/// Perl stopped with an error, such as "Can't take log of -0.01".
const DIED: u64 = 16;

impl Record {
    fn new(o: &Outcome, flags: u64) -> Record {
        let (text, files) = o.hashes();
        let flag = |is_set, flag| if is_set { flag } else { 0 };
        // (there is no result if it took too long)
        let flags = flags | flag(o.end.is_some(), UNSTABLE);
        let flags = flags | flag(o.is_written(), WRITTEN) | flag(needs_module(o), MODULE) | flag(has_died(o), DIED);
        Record { text, files, flags }
    }

    /// Can this be compared? exifx has the functions of all optional modules, so it gives another
    /// result where one is missing, and it goes on where Perl stops with an error.
    pub fn is_usable(&self, t: &Test) -> bool {
        self.flags & (UNSTABLE | MODULE | DIED) == 0 && !t.is_unstable()
    }

    /// Is the result always the same?
    pub fn is_stable(&self) -> bool {
        self.flags & UNSTABLE == 0
    }

    /// Does the result depend on the commands before it?
    pub fn is_alone(&self) -> bool {
        self.flags & ALONE != 0
    }

    /// Is a Perl module missing that ExifTool needs?
    pub fn needs_module(&self) -> bool {
        self.flags & MODULE != 0
    }

    /// Did Perl stop with an error?
    pub fn has_died(&self) -> bool {
        self.flags & DIED != 0
    }

    /// Was a file written?
    pub fn is_written(&self) -> bool {
        self.flags & WRITTEN != 0
    }
}

/// Did Perl stop with an error? (ExifTool itself returns 0, 1 or 2.)
fn has_died(o: &Outcome) -> bool {
    let err = String::from_utf8_lossy(&o.err);
    let status = err.split("{status ").skip(1).filter_map(|s| s.split('}').next()?.parse::<i32>().ok());
    status.max().is_some_and(|n| n > 2)
}

fn needs_module(o: &Outcome) -> bool {
    [&o.out, &o.err].iter().any(|text| util::needs_module(text))
}

/// A file with records of `N` numbers. The first one is the key of a test. Records are only added,
/// so that several processes can use the file, and later ones replace earlier ones.
struct Store<const N: usize> {
    path: PathBuf,
}

impl<const N: usize> Store<N> {
    fn new(dir: &Path, name: &str) -> Store<N> {
        let _ = std::fs::create_dir_all(dir);
        Store { path: dir.join(format!("{name}-{}", util::exiftool_version())) }
    }

    fn load(&self) -> Vec<[u64; N]> {
        let data = std::fs::read(&self.path).unwrap_or_default();
        let number = |r: &[u8], i: usize| r[i * 8..].first_chunk().map_or(0, |b| u64::from_le_bytes(*b));
        data.chunks_exact(N * 8).map(|r| std::array::from_fn(|i| number(r, i))).collect()
    }

    fn add(&self, new: impl Iterator<Item = [u64; N]>) {
        let data: Vec<u8> = new.flatten().flat_map(u64::to_le_bytes).collect();
        // (one call, so that records aren't mixed with those of others)
        let file = std::fs::File::options().create(true).append(true).open(&self.path);
        if let Err(e) = file.and_then(|mut f| f.write_all(&data)) {
            eprintln!("{}: {e}", self.path.display());
        }
    }
}

/// Results of ExifTool by the key of the test.
pub struct Cache {
    store: Store<4>,
    records: HashMap<u64, Record>,
    others: Store<{ 1 + 2 * ORDERS }>,
}

impl Cache {
    pub fn load(dir: &Path) -> Cache {
        let store = Store::new(dir, "results");
        let record = |[key, text, files, flags]: [u64; 4]| (key, Record { text, files, flags });
        let records = store.load().into_iter().map(record).collect();
        Cache { store, records, others: Store::new(dir, "random") }
    }

    fn add(&self, new: &[(u64, Record)]) {
        self.store.add(new.iter().map(|(key, r)| [*key, r.text, r.files, r.flags]));
    }
}

/// How many other orders of hashes are tried for a test.
const ORDERS: usize = 12;

/// Is the session of a test so short that its commands can be repeated for each order of hashes?
/// (All tests of such a session run in the same block.)
pub fn has_short_session(t: &Test, tests: &[Test]) -> bool {
    tests.iter().filter(|b| b.session == t.session).take(51).count() <= 50
}

/// Checksums of messages and files.
type Hashes = (u64, u64);

/// Some results of ExifTool depend on the order of its hashes, which is different each time. Run
/// some tests again with other orders, and return which results are possible. Tests that aren't
/// alone in their process need those before them, because the order also depends on what was done
/// before.
pub fn other_results(
    o: &Opts,
    tests: &[(&Test, Vec<&Test>)],
    cache: &Cache,
    dirs: &Dirs,
) -> HashMap<u64, Vec<Hashes>> {
    let pairs = |r: &[u64]| r.as_chunks::<2>().0.iter().map(|[text, files]| (*text, *files)).collect();
    let wanted: HashSet<u64> = tests.iter().map(|(t, _)| t.key).collect();
    let mut known: HashMap<u64, Vec<Hashes>> = HashMap::new();
    if !o.refresh {
        let stored = cache.others.load().into_iter().filter(|r| wanted.contains(&r[0]));
        known.extend(stored.map(|r| (r[0], pairs(&r[1..]))));
    }
    let missing: Vec<_> = tests.iter().filter(|(t, _)| !known.contains_key(&t.key)).collect();
    if missing.is_empty() {
        return known;
    }
    println!("Trying other orders of hashes for {} tests (this is only done once)", missing.len());
    let new = util::parallel(missing.len(), o.jobs, |n, worker| {
        let (t, before) = missing[n];
        let mut record = [t.key; 1 + 2 * ORDERS];
        for (pass, out) in record[1..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let command = || exiftool(2 + pass as u32);
            let mut runner = Runner::new(dirs.worker(&format!("random{worker}")), &command);
            before.iter().for_each(|b| drop(runner.run(b, false)));
            let (text, files) = runner.run(t, before.is_empty()).hashes();
            *out = [text, files];
        }
        record
    });
    cache.others.add(new.iter().copied());
    known.extend(new.iter().map(|r| (r[0], pairs(&r[1..]))));
    known
}

/// Get the results of ExifTool for all tests, from the cache or by running it.
pub fn reference(o: &Opts, tests: &[Test], cache: &Cache, dirs: &Dirs) -> HashMap<u64, Record> {
    let mut known = HashMap::with_capacity(tests.len());
    let mut missing = Vec::new();
    for (i, t) in tests.iter().enumerate() {
        match cache.records.get(&t.key) {
            // (there may be a replacement for a missing module now)
            Some(r) if !o.refresh && !r.needs_module() => drop(known.insert(t.key, *r)),
            _ => missing.push(i),
        }
    }
    if missing.is_empty() {
        return known;
    }
    println!("Getting the results of ExifTool for {} tests (this is only done once)", missing.len());
    let progress = Progress::new(missing.len() * 2);
    // (in parts, so that not everything is lost if this is interrupted)
    for part in missing.chunks(20_000) {
        let new = record(o, tests, part, dirs, &progress);
        cache.add(&new);
        known.extend(new);
    }
    println!("  done after {:.0} s", progress.seconds());
    known
}

/// Run ExifTool twice to see if the results are reproducible and don't depend on other tests.
/// The second time, the order of the tests is reversed and Perl uses another order for hashes.
fn record(o: &Opts, tests: &[Test], which: &[usize], dirs: &Dirs, progress: &Progress) -> Vec<(u64, Record)> {
    let texts = Mutex::new(HashMap::new());
    let run = |order: &[usize], pass: u32| {
        let command = move || exiftool(pass);
        let blocks = blocks(order, BLOCK / 4, |i| tests[*i].session);
        let runners: Vec<Mutex<Option<Runner>>> = (0..o.jobs).map(|_| Mutex::new(None)).collect();
        let results = util::parallel(blocks.len(), o.jobs, |b, worker| {
            let Ok(mut runner) = runners[worker].lock() else { return Vec::new() };
            let runner = runner.get_or_insert_with(|| Runner::new(dirs.worker(&format!("perl{worker}")), &command));
            let mut out = Vec::new();
            for &i in blocks[b] {
                let t = &tests[i];
                // Tags that are read often depend on the modules that are loaded. In that case the
                // order doesn't help, but the result of a new process is different.
                let reads = matches!(t.kind, "options" | "input");
                let result = runner.run(t, t.is_alone() || pass == 1 && reads);
                if o.show > 0 {
                    let text = [&result.out[..], &result.err].concat();
                    let _ = texts.lock().map(|mut m| m.insert((pass, i), text));
                }
                out.push((i, Record::new(&result, 0)));
            }
            progress.add(blocks[b].len());
            out
        });
        results.into_iter().flatten().collect::<HashMap<usize, Record>>()
    };
    let mut results = run(which, 0);
    if util::coverage_dir().is_some() {
        return results.into_iter().map(|(i, r)| (tests[i].key, r)).collect();
    }
    // (a result that contains the current time is different in the next second)
    std::thread::sleep(Duration::from_millis(1100));
    let reverse: Vec<usize> = which.iter().rev().copied().collect();
    let second = run(&reverse, 1);
    let differs: Vec<usize> = which.iter().copied().filter(|i| results.get(i) != second.get(i)).collect();
    if differs.is_empty() {
        return results.into_iter().map(|(i, r)| (tests[i].key, r)).collect();
    }
    if let Ok(texts) = texts.lock() {
        show_changes(o, tests, &differs, &texts);
    }
    // does the result depend on other tests, or on something else?
    let run_alone = |pass: u32| {
        util::parallel(differs.len(), o.jobs, |n, worker| {
            let command = move || exiftool(pass);
            let mut runner = Runner::new(dirs.worker(&format!("perl{worker}")), &command);
            Record::new(&runner.run(&tests[differs[n]], true), ALONE)
        })
    };
    let first = run_alone(0);
    std::thread::sleep(Duration::from_millis(1100));
    for ((i, mut a), b) in differs.iter().zip(first).zip(run_alone(1)) {
        if a != b {
            a.flags |= UNSTABLE;
        }
        results.insert(*i, a);
    }
    results.into_iter().map(|(i, r)| (tests[i].key, r)).collect()
}

/// Get the results of ExifTool in a new process for tests that fail, and keep them instead of the recorded
/// ones, which may depend on the modules that other tests have loaded. (This isn't noticed when they are
/// recorded if it is the same both times.)
pub fn check(
    o: &Opts,
    failed: &[&Test],
    known: &HashMap<u64, Record>,
    cache: &Cache,
    dirs: &Dirs,
) -> Vec<(u64, Record)> {
    let is_alone = |t: &Test| t.is_alone() || known.get(&t.key).is_some_and(Record::is_alone);
    let unsure: Vec<&Test> = failed.iter().filter(|t| !is_alone(t)).copied().collect();
    if unsure.is_empty() {
        return Vec::new();
    }
    println!("Checking the results of ExifTool for {} tests (this is only done once)", unsure.len());
    let new = util::parallel(unsure.len(), o.jobs, |n, worker| {
        let mut runner = Runner::new(dirs.worker(&format!("perl{worker}")), &|| exiftool(0));
        (unsure[n].key, Record::new(&runner.run(unsure[n], true), ALONE))
    });
    cache.add(&new);
    new
}

/// Is a result one of several that are possible? If they are all the same, ExifTool doesn't give a
/// random result. It depends on the commands before it if the known one is different.
pub fn is_random(mut possible: impl Iterator<Item = u64> + Clone, own: u64) -> bool {
    possible.clone().any(|r| r == own) && possible.any(|r| r != own)
}

/// Print what is different when ExifTool runs again (with `--show`).
fn show_changes(o: &Opts, tests: &[Test], differs: &[usize], texts: &HashMap<(u32, usize), Vec<u8>>) {
    if o.show == 0 {
        return;
    }
    println!("{} results aren't the same when ExifTool runs again in another order", differs.len());
    for i in differs.iter().step_by((differs.len() / o.max.max(1)).max(1)) {
        println!("{}", command_line(&tests[*i]));
        if let (Some(a), Some(b)) = (texts.get(&(0, *i)), texts.get(&(1, *i))) {
            for (c, line) in crate::conform::diff_lines(a, b).iter().take(o.show) {
                println!("    {c} {}", String::from_utf8_lossy(line));
            }
        }
    }
}

/// Print how many tests there are, and how many of them change a file.
pub fn summary(tests: &[Test], known: &HashMap<u64, Record>, missing: usize) {
    let count = |f: fn(&Record) -> bool| tests.iter().filter(|t| known.get(&t.key).is_some_and(f)).count();
    let mut formats: BTreeMap<(&str, &str), (usize, usize)> = BTreeMap::new();
    let mut names: HashMap<&str, bool> = HashMap::new();
    for t in tests {
        let written = known.get(&t.key).is_some_and(Record::is_written);
        let f = formats.entry((t.kind, t.format)).or_default();
        f.0 += 1;
        f.1 += usize::from(written);
        if t.kind == "tags" {
            *names.entry(t.name).or_default() |= written;
        }
    }
    println!("{:32} {:>8} {:>8}", "Tests", "total", "written");
    for ((kind, format), (n, written)) in &formats {
        println!("{:32} {n:8} {written:8}", format!("{kind} {format}"));
    }
    println!("\n{} tests", tests.len());
    if !names.is_empty() {
        let written = names.values().filter(|w| **w).count();
        let all = names.len();
        println!("{written} of {all} tags are written by at least one of them, {missing} others have no file");
    }
    println!(
        "{} results depend on other commands of the same process, {} are different each time, for {} ExifTool \
         needs a Perl module that isn't installed, and {} times it stops with an error of Perl",
        count(|r| r.is_alone() && r.is_stable()),
        count(|r| !r.is_stable()),
        count(Record::needs_module),
        count(Record::has_died)
    );
}

/// List tests with some property.
pub fn list(what: &str, tests: &[Test], known: &HashMap<u64, Record>) {
    let written = |t: &Test| known.get(&t.key).is_some_and(Record::is_written);
    if what == "unwritten" {
        let done: HashSet<&str> = tests.iter().filter(|t| written(t)).map(|t| t.name).collect();
        let mut seen = HashSet::new();
        for t in tests.iter().filter(|t| t.kind == "tags" && !done.contains(t.name) && seen.insert(t.name)) {
            println!("{} ({}): {}", t.name, t.format, command_line(t));
        }
        return;
    }
    let wanted = |r: &Record| match what {
        "unstable" => !r.is_stable(),
        "module" => r.needs_module(),
        "died" => r.has_died(),
        _ => r.is_alone(),
    };
    for t in tests.iter().filter(|t| known.get(&t.key).is_none_or(wanted)) {
        println!("#{:08x} {} ({}): {}", t.key >> 32, t.name, t.file_type, command_line(t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_random() {
        let is_random = |possible: &[u64], own| super::is_random(possible.iter().copied(), own);
        assert!(is_random(&[1, 2, 2], 1));
        assert!(is_random(&[1, 2, 2], 2));
        assert!(!is_random(&[1, 2, 2], 3), "never a result of ExifTool");
        assert!(!is_random(&[1, 1, 1], 1), "always the same");
    }

    #[test]
    fn test_store() {
        let dir = std::env::temp_dir().join(format!("exifx-store-{}", std::process::id()));
        let store = Store::<3>::new(&dir, "test");
        assert!(store.load().is_empty());
        store.add([[1, 2, 3], [u64::MAX, 0, 5]].into_iter());
        store.add(std::iter::once([1, 7, 8]));
        assert_eq!(store.load(), [[1, 2, 3], [u64::MAX, 0, 5], [1, 7, 8]]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
