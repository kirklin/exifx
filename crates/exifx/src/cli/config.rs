// SPDX-License-Identifier: GPL-3.0-or-later
//! Configuration files (`-config FILE` or `.ExifTool_config`), and arguments that must come
//! before all others.

use super::args::next_arg_if;
use super::bytes::{cat, find};
use super::messages::print_stderr;
use crate::engine::files::{path, path_bytes};
use crate::engine::out::without_crlf;
use crate::engine::{config, globals, ExifTool};
use crate::perl::{symtab, PStr, Sv};
use std::collections::VecDeque;
use std::io::Read;

/// Directory of the program, where configuration files and argument files are looked for, too.
pub fn program_dir() -> PStr {
    let exe = std::env::current_exe().ok();
    // (links aren't followed on Windows)
    let exe = if symtab::is_windows() { exe } else { exe.and_then(|p| p.canonicalize().ok()) };
    exe.and_then(|p| p.parent().map(path_bytes)).unwrap_or_else(|| ".".into())
}

/// Remove `-config FILE` arguments from the start of the command line. Returns the names of
/// the files.
pub fn config_args(args: &mut VecDeque<PStr>) -> Vec<PStr> {
    // (undocumented option for the path of the program)
    next_arg_if(args, |a| a.eq_ignore_ascii_case(b"-xpath"));
    let mut files = Vec::new();
    while next_arg_if(args, |a| a.eq_ignore_ascii_case(b"-config")).is_some() {
        files.extend(args.pop_front());
    }
    files
}

/// Load configuration files, or the default one if none are given. An empty name disables the
/// default file.
pub fn load(et: &mut ExifTool, files: Vec<PStr>) {
    set_include_path();
    if files.is_empty() {
        let env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        // look for the config file in 1) the home directory, 2) the program directory
        let home = env("EXIFTOOL_HOME").or_else(|| env("HOME")).or_else(|| {
            let mut dir = env("HOMEDRIVE").unwrap_or_default();
            dir.push(env("HOMEPATH").unwrap_or_default());
            Some(dir)
        });
        let home = home.filter(|h| !h.is_empty()).unwrap_or_else(|| ".".into());
        let home = path_bytes(home.as_ref());
        load_file(et, &cat![home, "/.ExifTool_config"].into(), ".ExifTool_config", false);
        return;
    }
    for name in files {
        if name.is_empty() || !load_file(et, &name, &name, true) {
            break;
        }
    }
}

/// Set the directories where modules of the user are looked for (`@INC`).
fn set_include_path() {
    let mut dirs: Vec<Sv> = vec![PStr::from(cat![program_dir(), "/lib"]).into()];
    if let Some(list) = std::env::var_os("PERL5LIB") {
        dirs.extend(std::env::split_paths(&list).map(|dir| Sv::from(path_bytes(&dir))));
    }
    *symtab::glob(b"main::INC").array().borrow_mut() = dirs;
}

/// Is a default value for an option set in a configuration file?
pub fn user_option(name: &str) -> bool {
    let options = globals::with(|g| g.user_options.clone());
    options.is_some_and(|o| o.borrow().get(name.as_bytes()).is_some_and(Sv::is_defined))
}

/// `@Image::ExifTool::UserDefined::Arguments`: arguments that are added to every command.
pub fn user_arguments() -> Vec<PStr> {
    config::package_array("Image::ExifTool::UserDefined::Arguments").iter().map(Sv::to_pstr).collect()
}

/// Load one file. Returns false if it doesn't exist.
fn load_file(et: &mut ExifTool, file: &PStr, name: impl AsRef<[u8]>, required: bool) -> bool {
    let result = if *file == "-" {
        const TOO_LARGE: u64 = 100_000_000;
        let mut src = Vec::new();
        let _ = std::io::stdin().take(TOO_LARGE).read_to_end(&mut src);
        if src.len() as u64 == TOO_LARGE {
            print_stderr("Piped config file is too large\n");
            return true;
        }
        config::run_piped(et, &without_crlf(src))
    } else {
        // also check program directory unless path is absolute
        let name = name.as_ref();
        let is_readable = |file: &PStr| std::fs::File::open(path(file)).is_ok();
        let mut file = file.clone();
        if !is_readable(&file) && !name.starts_with(b"/") {
            file = cat![program_dir(), "/", name].into();
        }
        if !is_readable(&file) {
            if required {
                print_stderr("Config file not found\n");
            }
            return false;
        }
        config::load(et, &file)
    };
    if let Err(msg) = result {
        // (the message continues with "Compilation failed in require at ...")
        let end = find(&msg, b"Compilation failed").unwrap_or(msg.len());
        print_stderr(&msg[..end]);
    }
    true
}
