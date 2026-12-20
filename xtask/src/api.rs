// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the functions of the library: the scripts in tests/api call the methods of Image::ExifTool with
//! many arguments, and print what they return. They run with ExifTool, and with the module that forwards all
//! calls to exifx (tools/testing/upstream).

use crate::{conform, util};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const USAGE: &str = "\
Usage: cargo xtask api [OPTIONS] [NAME...]

Runs the scripts in tests/api with ExifTool and with exifx, and compares what they print. NAME
selects scripts, such as reading.

      --show [N]       show up to N differences for each script (default: 20)
      --release        test the release build
  -j, --jobs N         number of scripts to run at the same time";

/// Time limit for a script.
const LIMIT: Duration = Duration::from_secs(300);

struct Opts {
    names: Vec<String>,
    show: usize,
    release: bool,
    jobs: usize,
}

/// What a script has printed.
struct Output {
    status: String,
    text: Vec<u8>,
    messages: Vec<u8>,
}

pub fn main(args: &[String]) -> bool {
    let Some(o) = parse(args) else {
        eprintln!("{USAGE}");
        return false;
    };
    let Some(program) = util::build(Some("testtools"), o.release) else { return false };
    let corpus = util::work_dir().join("corpus");
    conform::prepare(&corpus);
    let started = Instant::now();
    let scripts = scripts(&o.names);
    let tmp = std::env::temp_dir().join(format!("exifx-api-{}", std::process::id()));
    // (each script has both programs, so that long ones don't have to wait for each other)
    let outputs = util::parallel(scripts.len() * 2, o.jobs, |i, _| {
        let tested = (i % 2 == 1).then_some(program.as_path());
        run(&scripts[i / 2], tested, &corpus, &tmp.join(i.to_string()))
    });
    let _ = std::fs::remove_dir_all(&tmp);
    let mut good = 0;
    for (script, pair) in scripts.iter().zip(outputs.chunks(2)) {
        let [want, got] = pair else { continue };
        good += usize::from(is_same(&name(script), want, got, o.show));
    }
    println!("{good} of {} scripts print the same ({:.1} s)", scripts.len(), started.elapsed().as_secs_f64());
    good == scripts.len()
}

fn parse(args: &[String]) -> Option<Opts> {
    let mut o = Opts { names: Vec::new(), show: 20, release: false, jobs: util::jobs() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--show" => o.show = it.next()?.parse().ok()?,
            "--release" => o.release = true,
            "-j" | "--jobs" => o.jobs = it.next()?.parse().ok()?,
            s if s.starts_with('-') => return None,
            s => o.names.push(s.trim_end_matches(".pl").into()),
        }
    }
    Some(o)
}

fn name(script: &Path) -> String {
    script.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// The selected scripts.
fn scripts(names: &[String]) -> Vec<PathBuf> {
    let mut all = util::files_below(&util::root().join("tests/api"));
    all.retain(|f| f.extension().is_some_and(|e| e == "pl") && (names.is_empty() || names.contains(&name(f))));
    all.sort();
    all
}

/// Run a script with ExifTool, or with exifx if there is a program for this, in a new directory.
fn run(script: &Path, tested: Option<&Path>, corpus: &Path, dir: &Path) -> Output {
    let _ = std::fs::create_dir_all(dir.join("work"));
    let mut c = util::perl();
    // (ExifTool enables warnings only in its own script, and exifx always has them)
    c.arg("-w");
    match tested {
        Some(program) => {
            c.arg("-I").arg(util::root().join("tools/testing/upstream")).env("EXIFX_SERVER", program);
        }
        None => {
            c.arg("-I").arg(util::exiftool_dir().join("lib"));
            for (name, value) in util::perl_modules() {
                c.env(name, value);
            }
        }
    }
    // (no configuration file)
    c.arg(script).current_dir(dir.join("work")).env("HOME", dir).env("EXIFTOOL_HOME", dir);
    c.env("IMAGES", corpus.join("images"));
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (status, text, messages) =
        conform::output(c, LIMIT).unwrap_or_else(|| ("it doesn't end".into(), Vec::new(), Vec::new()));
    Output { status, text, messages }
}

/// Compare the output of a script, and show the differences.
fn is_same(name: &str, want: &Output, got: &Output, max: usize) -> bool {
    let lines = conform::diff_lines(&want.text, &got.text);
    if lines.is_empty() && want.status == got.status && !want.text.is_empty() {
        return true;
    }
    println!("{name}: {} lines differ, {} and {}", lines.len(), want.status, got.status);
    for (program, output) in [("ExifTool", want), ("exifx", got)] {
        if !output.status.ends_with(" 0") {
            println!("  {program}: {}", String::from_utf8_lossy(&output.messages).trim_end());
        }
    }
    for (c, line) in lines.iter().take(max) {
        let line: String = String::from_utf8_lossy(line).chars().take(600).collect();
        println!("  {c} {line}");
    }
    false
}
