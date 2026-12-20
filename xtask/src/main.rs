// SPDX-License-Identifier: GPL-3.0-or-later
//! Development tasks: `cargo xtask TASK`.

mod api;
mod conform;
mod coverage;
mod damage;
mod definitions;
mod files;
mod images;
mod ledger;
mod photos;
mod session;
mod synth;
mod tables;
mod upstream;
mod util;
mod write;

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
  photos    compare the tags found in photos of real cameras
  api       compare the functions of the library with those of the Perl module
  upstream  run the test scripts of ExifTool with exifx
  images    renew the test images and results that `cargo test` uses
  ledger    show which subroutines of ExifTool have been ported
  coverage  show which lines of ExifTool have run in the tests
  extract   regenerate the data in crates/exifx/data from ExifTool

All tasks need a copy of ExifTool, in the directory given by the environment variable
EXIFTOOL_DIR or in target/exiftool. `cargo xtask TASK --help` lists the options.";

fn main() {
    let mut args = std::env::args().skip(1);
    let task = args.next().unwrap_or_default();
    let args: Vec<String> = args.collect();
    let ok = match task.as_str() {
        "conform" => conform::main(&args),
        "tables" => tables::main(&args),
        "definitions" => definitions::main(&args),
        "write" => write::main(&args),
        "synth" => synth::main(&args),
        "damage" => damage::main(&args),
        "photos" => photos::main(&args),
        "api" => api::main(&args),
        "upstream" => upstream::main(&args),
        "images" => images::main(&args),
        "ledger" => ledger::main(&args),
        "coverage" => coverage::main(&args),
        "extract" => extract(),
        _ => {
            eprintln!("{USAGE}");
            false
        }
    };
    std::process::exit(i32::from(!ok));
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
