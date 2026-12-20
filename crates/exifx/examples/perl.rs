// SPDX-License-Identifier: GPL-3.0-or-later
//! Evaluate Perl code as in an expression of ExifTool, and print the result.
//!
//!     cargo run --example perl -- '$val / 100' val=250

use exifx::perl::eval::{self, Vars};
use exifx::perl::{collect_warnings, Sv};
use exifx::ExifTool;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(code) = args.next() else {
        eprintln!("Usage: perl CODE [NAME=VALUE...]");
        return;
    };
    let mut vars = Vars::new();
    for a in args {
        if let Some((name, value)) = a.split_once('=') {
            // (the names must live as long as the program)
            vars.set(Box::leak(name.to_string().into_boxed_str()), Sv::str(value));
        }
    }
    let mut et = ExifTool::new();
    let (result, warnings) = collect_warnings(|| {
        let prog = eval::compile(code.as_bytes())?;
        eval::run_list(&mut et, &prog, &mut vars)
    });
    for w in warnings {
        print!("Warning: {}", w.to_text());
    }
    match result {
        Ok(list) => println!("{list:?}"),
        Err(e) => print!("Error: {}", e.to_text()),
    }
}
