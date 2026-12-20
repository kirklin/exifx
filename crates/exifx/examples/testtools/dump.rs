// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists all tags that exifx finds in files, with values and groups, in the same form as
//! tools/testing/dump.pl does for ExifTool. The format is described there.
//!
//! usage: `testtools dump ROOT LIST FIRST SET...`
//!
//! FIRST is the number of files at the beginning of the list to skip. The parent process
//! uses it to continue after a crash: what has been printed before belongs to complete
//! files, so the next one is the reason. The environment variable `TIME_LIMIT` is the number of
//! seconds that a file with all sets of options may take.

use crate::memory;
use crate::progress::catch;
use crate::tags::{read, Found};
use crate::value::esc;
use std::fmt::Write as _;
use std::io::Write;
use std::sync::mpsc;
use std::time::Duration;

/// Exit status after a file that took too long.
const HANGS: i32 = 99;

pub fn main(args: &[String]) {
    let [root, list, first, sets @ ..] = args else { return eprintln!("wrong number of arguments") };
    let files = match std::fs::read_to_string(list) {
        Ok(t) => t,
        Err(e) => return eprintln!("{list}: {e}"),
    };
    if let Err(e) = std::env::set_current_dir(root) {
        return eprintln!("{root}: {e}");
    }
    crate::progress::keep_panics();
    let limit = std::env::var("TIME_LIMIT").ok().and_then(|s| s.parse().ok()).unwrap_or(30);
    for file in files.lines().skip(first.parse().unwrap_or(0)) {
        // the state of exifx belongs to a thread, so each file starts with unchanged tables
        let (send, receive) = mpsc::channel();
        let (name, sets) = (file.to_string(), sets.to_vec());
        memory::start();
        let run = move || {
            let text: String = sets.iter().map(|s| read_file(&name, s)).collect();
            let _ = send.send(text);
        };
        let started = std::thread::Builder::new().stack_size(64 << 20).spawn(run);
        let result = receive.recv_timeout(Duration::from_secs(limit));
        let hangs = matches!(result, Err(mpsc::RecvTimeoutError::Timeout));
        let text = match result {
            Ok(text) => text,
            Err(_) if hangs => "X\ttakes too long\n".into(),
            Err(_) => "X\tthe thread has ended\n".into(),
        };
        print!("F\t{file}\n{text}");
        let _ = std::io::stdout().flush();
        if hangs {
            // (a thread can't be stopped)
            std::process::exit(HANGS);
        }
        let _ = started.map(|t| t.join());
    }
}

/// Read a file with some options.
fn read_file(file: &str, set: &str) -> String {
    let (name, options) = set.split_once(':').unwrap_or((set, ""));
    let head = format!("S\t{name}\n");
    let run = || {
        if let Some(problem) = file.strip_prefix("test:") {
            cause(problem);
        }
        list_tags(file, options)
    };
    match catch(run) {
        Ok(text) => head + &text,
        Err(message) => format!("{head}X\t{}\n", esc(message.as_bytes())),
    }
}

/// Cause a problem, to test if the parent process notices it.
fn cause(problem: &str) {
    match problem {
        "panic" => panic!("a test"),
        "abort" => std::process::abort(),
        "time" => std::thread::sleep(Duration::from_secs(3600)),
        "memory" => drop(std::hint::black_box(vec![1u8; 600 << 20])),
        _ => {}
    }
}

fn list_tags(file: &str, options: &str) -> String {
    let mut text = String::new();
    match read(file, options) {
        Found::Tags(tags) => {
            for t in tags {
                let _ = writeln!(text, "T\t{}\t{}\t{}\t{}\t{}\t{}", t.key, t.table, t.id, t.value, t.print, t.groups);
            }
        }
        Found::Verbose(lines, sums) => {
            let _ = writeln!(text, "V\t{lines}\t{}", sums.join("\t"));
        }
    }
    text
}
