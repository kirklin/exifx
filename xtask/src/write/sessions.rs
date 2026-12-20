// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares both programs when one process runs many commands (`--sessions`). ExifTool then
//! remembers things: the modules that were loaded, tags that were added to tables, and more that it
//! should forget. The other tests start a new process where the result depends on that.

use super::reference::{has_died, needs_module};
use super::run::{BLOCK, Dirs, Outcome, Runner, exiftool, exifx};
use super::{Opts, Test, command_line};
use crate::conform::diff_lines;
use crate::util;
use std::path::Path;

/// How many orders of hashes are tried if a result is different.
const ORDERS: u32 = 8;

/// A test with another result.
struct Difference {
    /// Position in the list of tests
    test: usize,
    /// Position of the first command of the process
    first: usize,
    /// Results of ExifTool and exifx
    outcomes: [Outcome; 2],
}

/// Run all tests with both programs, `BLOCK` of them in each process. Returns false if there are
/// differences that aren't random.
pub fn compare(o: &Opts, tests: &[Test], dirs: &Dirs, program: &Path) -> bool {
    // (a process that reads commands from standard input can't read a file from there)
    let tests: Vec<&Test> = tests.iter().filter(|t| t.input().is_none()).collect();
    let progress = super::run::Progress::new(tests.len());
    println!("Running {} tests in sessions of {BLOCK} commands", tests.len());
    let blocks: Vec<&[&Test]> = tests.chunks(BLOCK).collect();
    let both = Both { dirs, program };
    let found = util::parallel(blocks.len(), o.jobs, |b, worker| {
        let mut found = both.differences(blocks[b], worker);
        progress.add(blocks[b].len());
        for d in &mut found {
            d.first = b * BLOCK;
            d.test += b * BLOCK;
        }
        found
    });
    let affected = found.iter().filter(|f| !f.is_empty()).count();
    let found: Vec<Difference> = found.into_iter().flatten().collect();
    println!(
        "{} of {} results are the same ({:.0} s), {affected} of {} sessions have differences",
        tests.len() - found.len(),
        tests.len(),
        progress.seconds(),
        blocks.len()
    );
    // (the first difference of a session may be the cause of others)
    let mut last = None;
    let first: Vec<&Difference> = found.iter().filter(|d| last.replace(d.first) != Some(d.first)).take(o.max).collect();
    let causes = util::parallel(first.len(), o.jobs, |n, worker| {
        let d = first[n];
        both.cause(&tests[d.first..d.test], tests[d.test], worker)
    });
    for (d, cause) in first.iter().zip(causes) {
        let t = tests[d.test];
        println!("\nDIFFERENT #{:08x} {} {} ({}): {}", t.key >> 32, t.kind, t.name, t.file_type, command_line(t));
        match cause {
            Some(cause) if cause.is_empty() => println!("  (also in a new process)"),
            Some(cause) => cause.iter().for_each(|c| println!("  after #{:08x} {}", c.key >> 32, command_line(c))),
            None => println!("  (it can't be repeated)"),
        }
        for (what, get) in [("output", (|o| &o.out) as fn(&Outcome) -> &Vec<u8>), ("messages", |o| &o.err)] {
            let [perl, own] = [get(&d.outcomes[0]), get(&d.outcomes[1])];
            if perl != own {
                println!("  {what}:");
                for (c, line) in diff_lines(perl, own).iter().take(o.show.max(4)) {
                    println!("    {c} {}", String::from_utf8_lossy(line).chars().take(200).collect::<String>());
                }
            }
        }
        if d.outcomes[0].hashes().1 != d.outcomes[1].hashes().1 {
            println!("  files are different");
        }
    }
    found.is_empty()
}

/// Both programs.
struct Both<'a> {
    dirs: &'a Dirs,
    program: &'a Path,
}

impl Both<'_> {
    /// Run tests in one process of ExifTool.
    fn perl(&self, tests: &[&Test], seed: u32, worker: usize) -> Vec<Outcome> {
        let command = move || exiftool(seed);
        let mut runner = Runner::new(self.dirs.worker(&format!("perl{worker}")), &command);
        runner.keep = true;
        let run = |t: &&Test| {
            let o = runner.run(t, false);
            if has_died(&o) {
                runner.restart();
            }
            o
        };
        tests.iter().map(run).collect()
    }

    /// Run tests in one process of exifx. It is started again where ExifTool had to be.
    fn own(&self, tests: &[&Test], perl: &[Outcome], worker: usize) -> Vec<Outcome> {
        let command = || exifx(self.program);
        let mut runner = Runner::new(self.dirs.worker(&format!("exifx{worker}")), &command);
        runner.keep = true;
        let run = |(t, p): (&&Test, &Outcome)| {
            let o = runner.run(t, false);
            if has_died(p) || p.end.is_some() {
                runner.restart();
            }
            o
        };
        tests.iter().zip(perl).map(run).collect()
    }

    /// Tests with results that are different, but not random.
    fn differences(&self, tests: &[&Test], worker: usize) -> Vec<Difference> {
        let mut perl = self.perl(tests, 0, worker);
        let mut own = self.own(tests, &perl, worker);
        let mut wrong: Vec<usize> = (0..tests.len()).filter(|&i| is_different(tests[i], &perl[i], &own[i])).collect();
        for seed in 1..ORDERS {
            if wrong.is_empty() {
                break;
            }
            // (what comes later doesn't matter)
            let end = wrong.last().map_or(0, |i| i + 1);
            let other = self.perl(&tests[..end], seed, worker);
            wrong.retain(|&i| is_different(tests[i], &other[i], &own[i]) && !is_different(tests[i], &perl[i], &other[i]));
        }
        let mut take = |i: usize| [std::mem::take(&mut perl[i]), std::mem::take(&mut own[i])];
        wrong.into_iter().map(|test| Difference { test, first: 0, outcomes: take(test) }).collect()
    }

    /// Find out which of the commands before a test are the reason that its result is different. None if
    /// it isn't different any more.
    fn cause<'a, 't>(&self, before: &[&'a Test<'t>], t: &Test, worker: usize) -> Option<Vec<&'a Test<'t>>> {
        let differs = |before: &[&Test]| {
            let all: Vec<&Test> = before.iter().copied().chain([t]).collect();
            let perl = self.perl(&all, 0, worker);
            let own = self.own(&all, &perl, worker);
            perl.last().zip(own.last()).is_some_and(|(p, o)| is_different(t, p, o))
        };
        if differs(&[]) {
            return Some(Vec::new());
        }
        let mut cause = before.to_vec();
        if !differs(&cause) {
            return None;
        }
        // leave out as many as possible, in smaller and smaller parts
        let mut size = cause.len().div_ceil(2);
        loop {
            let mut start = 0;
            while start < cause.len() && cause.len() > 1 {
                let mut fewer = cause.clone();
                fewer.drain(start..(start + size).min(cause.len()));
                if differs(&fewer) {
                    cause = fewer;
                } else {
                    start += size;
                }
            }
            if size == 1 {
                return Some(cause);
            }
            size = size.div_ceil(2);
        }
    }
}

/// Is the result of exifx (or of another run of ExifTool) another one? Results that ExifTool only has
/// because a module is missing or because Perl stopped can't be compared.
fn is_different(t: &Test, perl: &Outcome, other: &Outcome) -> bool {
    let usable = !t.is_unstable() && !needs_module(perl) && !has_died(perl) && perl.end.is_none();
    let same = || {
        let (p, o) = (perl.hashes(), other.hashes());
        p == o || p.1 == o.1 && perl.is_warned && (other.hash_without_warnings(), o.1) == p
    };
    usable && !same()
}
