// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for tests with many cases.
#![allow(dead_code)] // (each test is a program of its own, and uses only some of them)

pub mod tags;
pub mod value;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Number of failures that are described.
const SHOW: usize = 20;

/// The directory `tests` of the repository.
pub fn tests_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests"))
}

/// Run a function for all numbers up to `count` with several threads. The results are in this order.
pub fn parallel<T: Send>(count: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() * 2 / 3).max(2));
    std::thread::scope(|s| {
        for _ in 0..threads.min(count) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    break;
                }
                let r = f(i);
                results.lock().unwrap().push((i, r));
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, r)| r).collect()
}

/// Is this test selected with the environment variable `EXIFX_TEST`?
pub fn is_wanted(name: &str) -> bool {
    std::env::var("EXIFX_TEST").map_or(true, |text| name.contains(&text))
}

/// Stop with a list of the failures.
pub fn report(failures: &[String], count: usize) {
    for f in failures.iter().take(SHOW) {
        println!("{f}");
    }
    if failures.len() > SHOW {
        println!("... and {} others", failures.len() - SHOW);
    }
    assert!(count > 0, "no test has this name");
    assert!(failures.is_empty(), "{} of {count} tests have another result than ExifTool", failures.len());
}
