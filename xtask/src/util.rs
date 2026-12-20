// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::{Path, PathBuf};

/// Directory of the workspace.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new(".")).to_path_buf()
}

/// Directory with a copy of ExifTool.
pub fn exiftool_dir() -> PathBuf {
    let dir = std::env::var_os("EXIFTOOL_DIR").map_or_else(|| root().join("target/exiftool"), PathBuf::from);
    if !dir.join("lib/Image/ExifTool.pm").is_file() {
        eprintln!("ExifTool not found in {}. Get it with:", dir.display());
        eprintln!("  git clone --branch 13.69 https://github.com/exiftool/exiftool.git {}", dir.display());
        std::process::exit(2);
    }
    dir.canonicalize().unwrap_or(dir)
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

/// Number of processes to run at the same time: `EXIFX_JOBS`, or the number of processors.
pub fn jobs() -> usize {
    let n = std::env::var("EXIFX_JOBS").ok().and_then(|s| s.parse().ok());
    n.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()))
}
