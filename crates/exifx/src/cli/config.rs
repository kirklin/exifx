// SPDX-License-Identifier: GPL-3.0-or-later
//! Arguments that must come before all others.

use super::args::next_arg_if;
use super::bytes::cat;
use super::messages::print_stderr;
use crate::engine::files::{path, path_bytes};
use crate::value::Str;
use std::collections::VecDeque;

/// Directory of the program, where argument files are looked for, too.
pub fn program_dir() -> Str {
    let exe = std::env::current_exe().ok();
    // (links aren't followed on Windows)
    let exe = if crate::sys::system::is_windows() { exe } else { exe.and_then(|p| p.canonicalize().ok()) };
    exe.and_then(|p| p.parent().map(path_bytes)).unwrap_or_else(|| ".".into())
}

/// Remove `-config FILE` arguments from the start of the command line. These files are programs in Perl, which can't be
/// used here. An empty name is often given so that no file is loaded.
pub fn remove_config_args(args: &mut VecDeque<Str>) {
    // (undocumented option for the path of the program)
    next_arg_if(args, |a| a.eq_ignore_ascii_case(b"-xpath"));
    while next_arg_if(args, |a| a.eq_ignore_ascii_case(b"-config")).is_some() {
        if let Some(file) = args.pop_front().filter(|file| !file.is_empty()) {
            let is_found = &file[..] == b"-" || std::fs::File::open(path(&file)).is_ok();
            print_stderr(match is_found {
                true => cat!["Configuration files of ExifTool aren't supported: ", file, "\n"],
                false => "Config file not found\n".into(),
            });
        }
    }
}
