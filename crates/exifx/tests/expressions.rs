// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes a value with expressions, and compares the results with those of ExifTool, which were recorded.

mod common;

use common::report;
use std::process::{Command, Stdio};

#[test]
fn expressions() {
    let cases = include_str!("data/expressions.txt").lines().filter(|l| !l.starts_with('#'));
    let cases: Vec<Vec<&str>> = cases.map(|l| l.split('\t').collect()).collect();
    let image = common::tests_dir().join("images/Canon.jpg");
    let failures = common::parallel(cases.len(), |i| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_exifx"));
        command.args(["-p", &format!("${{make;{}}}", cases[i][0])]).arg(&image).stdin(Stdio::null());
        let output = command.output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n");
        let warning = text(&output.stderr);
        let warning = warning.split(" for 'make' - ").next().unwrap_or("").trim_start_matches("Warning: ").trim_end();
        let result = text(&output.stdout);
        let result = [result.trim_end_matches('\n'), warning];
        let expected = [cases[i][1], cases[i].get(2).copied().unwrap_or("")];
        if result == expected { vec![] } else { vec![format!("{}: {result:?} instead of {expected:?}", cases[i][0])] }
    });
    report(&failures.concat(), cases.len());
}
