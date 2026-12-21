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
use crate::value::{checksum, esc};
use exifx::engine::extract::Source;
use exifx::engine::out::OutFile;
use exifx::perl::{collect_warnings, PStr};
use exifx::write::writer::{Dest, SetOpts};
use exifx::{ExifTool, Sv};
use std::fmt::Write as _;
use std::io::Write;
use std::sync::mpsc;
use std::time::Duration;

/// Stack size of the threads.
const STACK_SIZE: usize = 64 << 20;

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
            exifx::set_stack_size(STACK_SIZE);
            let text: String = sets.iter().map(|s| read_file(&name, s)).collect();
            let _ = send.send(text);
        };
        let started = std::thread::Builder::new().stack_size(STACK_SIZE).spawn(run);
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
        if name.starts_with("write") { write_file(file, options) } else { list_tags(file, options) }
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

/// Change some tags of a file. (A name that starts with "-" is the one of an option.)
fn write_file(file: &str, tags: &str) -> String {
    let mut et = ExifTool::new();
    for (tag, value) in tags.split(',').filter_map(|t| t.split_once('=')) {
        if let Some(option) = tag.strip_prefix('-') {
            et.set_option(option, value);
            continue;
        }
        let value = if value.is_empty() { Sv::Undef } else { value.into() };
        let _ = et.set_new_value(tag, value, &SetOpts::default());
    }
    let out = OutFile::mem();
    let (result, warnings) = collect_warnings(|| et.write_info(Some(Source::from(file)), Dest::Out(out.clone()), None));
    let out = out.take();
    let mut text = format!("W\t{result}\t{}\t{}", out.len(), checksum(&out));
    for key in et.all_keys() {
        let name = key.split(|c| *c == b' ').next().unwrap_or_default();
        if matches!(name, b"Warning" | b"Error") {
            let _ = write!(text, "\t{}: {}", String::from_utf8_lossy(name), esc(&et.raw_value(&key).to_pstr()));
        }
    }
    text + "\n" + &different(&warnings)
}

/// The different warnings that Perl would print.
fn different(warnings: &[PStr]) -> String {
    let mut list: Vec<String> = Vec::new();
    for w in warnings.iter().map(|w| esc(w.strip_suffix(b"\n").unwrap_or(w))) {
        if !list.contains(&w) {
            list.push(w);
        }
    }
    if list.is_empty() { String::new() } else { format!("P\t{}\n", list.join("\t")) }
}

fn list_tags(file: &str, options: &str) -> String {
    let mut text = String::new();
    let (found, warnings) = collect_warnings(|| read(file, options));
    match found {
        Found::Tags(tags) => {
            for t in tags {
                let _ = writeln!(text, "T\t{}\t{}\t{}\t{}\t{}\t{}", t.key, t.table, t.id, t.value, t.print, t.groups);
            }
        }
        Found::Verbose(lines, sums) => {
            let _ = writeln!(text, "V\t{lines}\t{}", sums.join("\t"));
            return text;
        }
    }
    text + &different(&warnings)
}
