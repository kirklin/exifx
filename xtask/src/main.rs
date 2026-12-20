// SPDX-License-Identifier: GPL-3.0-or-later
//! Development tasks: `cargo xtask TASK`.

// (tasks that need a Unix system)
#[cfg(unix)]
mod api;
#[cfg(unix)]
mod conform;
#[cfg(unix)]
mod coverage;
#[cfg(unix)]
mod damage;
#[cfg(unix)]
mod definitions;
#[cfg(unix)]
mod files;
#[cfg(unix)]
mod geolocation;
#[cfg(unix)]
mod images;
#[cfg(unix)]
mod ledger;
#[cfg(unix)]
mod photos;
#[cfg(unix)]
mod random;
#[cfg(unix)]
mod session;
#[cfg(unix)]
mod synth;
#[cfg(unix)]
mod tables;
#[cfg(unix)]
mod upstream;
#[cfg(unix)]
mod write;

#[cfg_attr(not(unix), allow(dead_code))]
mod util;
mod windows;

const USAGE: &str = "\
Usage: cargo xtask TASK [OPTIONS]

Tasks:
  conform   compare the output of exifx with that of ExifTool
  tables    compare the conversions of all tags with those of ExifTool
  definitions
            compare the definitions of all tags with those of ExifTool
  write     compare written files, and the output for combinations of options
  synth     compare the tags found in files that are generated from the tag tables
  damage    compare the tags found in damaged files, and look for crashes
  random    compare the tags found in files with random content
  photos    compare the tags found in photos of real cameras
  api       compare the functions of the library with those of the Perl module
  geolocation
            compare the databases of cities that build_geolocation makes
  upstream  run the test scripts of ExifTool with exifx
  images    renew the test images and results that `cargo test` uses
  ledger    show which subroutines of ExifTool have been ported
  coverage  show which lines of ExifTool have run in the tests
  extract   regenerate the data in crates/exifx/data from ExifTool
  windows   compare what is different on Windows with ExifTool for Windows

All others than the last one need a Unix system. All tasks need a copy of ExifTool, in the directory
given by the environment variable EXIFTOOL_DIR or in target/exiftool. `cargo xtask TASK --help` lists
the options.";

fn main() {
    let mut args = std::env::args().skip(1);
    let task = args.next().unwrap_or_default();
    let args: Vec<String> = args.collect();
    let ok = match task.as_str() {
        "extract" => extract(),
        "windows" => windows::main(&args),
        task => run(task, &args),
    };
    std::process::exit(i32::from(!ok));
}

#[cfg(unix)]
fn run(task: &str, args: &[String]) -> bool {
    match task {
        "conform" => conform::main(args),
        "tables" => tables::main(args),
        "definitions" => definitions::main(args),
        "write" => write::main(args),
        "synth" => synth::main(args),
        "damage" => damage::main(args),
        "photos" => photos::main(args),
        "random" => random::main(args),
        "api" => api::main(args),
        "geolocation" => geolocation::main(args),
        "upstream" => upstream::main(args),
        "images" => images::main(args),
        "ledger" => ledger::main(args),
        "coverage" => coverage::main(args),
        _ => {
            eprintln!("{USAGE}");
            false
        }
    }
}

#[cfg(not(unix))]
fn run(_: &str, _: &[String]) -> bool {
    eprintln!("{USAGE}");
    false
}

fn extract() -> bool {
    let root = util::root();
    std::process::Command::new("perl")
        .arg(root.join("tools/extract.pl"))
        .arg(util::exiftool_dir())
        .arg(root.join("crates/exifx/data"))
        .status()
        .is_ok_and(|s| s.success())
}
