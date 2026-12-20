// SPDX-License-Identifier: GPL-3.0-or-later
//! The part of the test tools that calls exifx as a library. It is started by the tasks
//! in `xtask` (see docs/TESTING.md) and isn't meant to be used directly.

mod definitions;
mod dump;
mod memory;
mod progress;
mod serve;
mod tables;
mod tags;
mod value;

#[global_allocator]
static MEMORY: memory::Limited = memory::Limited;

fn main() {
    let mut args = std::env::args().skip(1);
    let task = args.next().unwrap_or_default();
    let args: Vec<String> = args.collect();
    let run: fn(&[String]) = match task.as_str() {
        "definitions" => definitions::main,
        "dump" => dump::main,
        "serve" => serve::main,
        "tables" => tables::main,
        _ => {
            eprintln!("Use `cargo xtask` to run the test tools.");
            std::process::exit(2);
        }
    };
    // the state of exifx is separate for each thread, and a thread can have a larger stack
    let done = std::thread::Builder::new().stack_size(64 << 20).spawn(move || run(&args)).map(|t| t.join());
    std::process::exit(i32::from(!matches!(done, Ok(Ok(())))));
}
