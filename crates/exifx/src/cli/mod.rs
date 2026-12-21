// SPDX-License-Identifier: GPL-3.0-or-later
//! The command-line application (the `exiftool` script).
//!
//! The arguments are those of ExifTool, and so are the output, the messages and the exit
//! status. One run of the program may carry out many commands: they are separated by
//! `-execute`, and more of them can be read from a file with `-stay_open`. The modules, in the
//! order they are used for a command:
//!
//! - [`argfile`], [`args`] and `arg_charset`: read the arguments, and set the fields of
//!   [`state::Command`] and the options of the ExifTool object.
//! - [`help`]: manual, version and lists.
//! - [`setup`]: check the combination of options and set what depends on more than one.
//! - [`files`]: go through the files and directories.
//! - [`read`], [`condition`], [`diff`], [`output`] and [`print_format`]: read a file and print
//!   its information; [`write`] and [`database`]: write a file.
//! - [`summary`]: the messages at the end.

#[cfg(any(windows, test))]
mod arg_charset;
mod argfile;
mod args;
mod bytes;
pub(crate) mod condition;
mod config;
mod database;
mod diff;
mod files;
mod glob;
mod help;
mod messages;
mod names;
mod output;
mod panics;
mod print_format;
mod read;
mod setup;
mod signals;
mod state;
mod summary;
mod terminal;
mod windows;
mod write;

pub use config::load as load_config;

use crate::engine::files::path_bytes;
use crate::engine::out::{end_of_stdout, OutFile};
use crate::engine::ExifTool;
use crate::perl::{eval, symtab, PStr, Sv};
use messages::print_stderr;
use state::{App, Command, Step};

/// Stack size of the thread that does all the work. (Structures in files may be nested deeply.)
const STACK_SIZE: usize = 256 << 20;

/// Run the application with the arguments of the process. Returns the exit status.
pub fn main() -> i32 {
    start(std::env::args_os().skip(1).map(|a| path_bytes(a.as_ref())).collect())
}

/// Run the application like a new process with these arguments. Returns the exit status.
pub fn start(args: Vec<PStr>) -> i32 {
    signals::install();
    // (the values of the arguments can't be sent to another thread)
    let args: Vec<Vec<u8>> = args.into_iter().map(|a| a.to_vec()).collect();
    let run_all = move || {
        crate::set_stack_size(STACK_SIZE);
        let status = run(args.into_iter().map(PStr::from).collect());
        if crate::perl::is_copied_process() {
            // (the thread that waits for this one doesn't exist)
            std::process::exit(status);
        }
        status
    };
    match std::thread::Builder::new().stack_size(STACK_SIZE).spawn(run_all) {
        Ok(thread) => {
            signals::leave_to_worker();
            // (the reason for a panic outside of the processing of a file has been printed)
            thread.join().unwrap_or(1)
        }
        Err(e) => {
            print_stderr(format!("Error starting: {e}\n"));
            1
        }
    }
}

/// Run the application with these arguments. Returns the exit status.
pub fn run(args: Vec<PStr>) -> i32 {
    OutFile::buffer_stdout();
    crate::perl::at_exit(signals::remove_temporary_files);
    let mut app = App { args: args.into(), ..App::default() };
    let config_files = config::config_args(&mut app.args);
    // (the configuration can read and change the arguments)
    let argv = symtab::glob(b"main::ARGV").array();
    argv.borrow_mut().extend(app.args.iter().cloned().map(Sv::Str));
    config::load(&mut ExifTool::without_tables(), config_files);
    crate::perl::modules::load("File::Glob"); // (needed by the rest of the program in Perl)
    eval::run_start_blocks(&mut ExifTool::without_tables());
    app.args = argv.take().iter().map(Sv::to_pstr).collect();
    #[cfg(windows)]
    arg_charset::recode(&mut app.args);
    if symtab::is_windows() {
        // (before other command-line arguments)
        let added = windows::args_in_name(&windows::program_path());
        app.args = added.into_iter().chain(app.args).collect();
    }
    app.split_common_args();
    if let Err(message) = crate::perl::catch_death(|| while app.run_command() {}) {
        crate::perl::exit_after_death(&message);
    }
    app.stay_open.close();
    app.exit()
}

impl App {
    /// Isolate the arguments that are common to all commands.
    fn split_common_args(&mut self) {
        let is_option = |a: &PStr| a.eq_ignore_ascii_case(b"-common_args");
        let end = self.args.iter().position(|a| *a == "--").unwrap_or(self.args.len());
        if let Some(i) = self.args.iter().position(is_option).filter(|&i| i < end) {
            self.common_args = self.args.drain(i..).filter(|a| !is_option(a)).collect();
        }
    }

    /// Carry out one command. Returns false if this was the last one.
    fn run_command(&mut self) -> bool {
        let mut cmd = Command::default();
        // (the reason why a command can't be completed has been printed)
        let _ = self.execute(&mut cmd);
        cmd.print_echo();
        // save our previous return codes
        self.prev_status = cmd.status;
        if cmd.status != 0 {
            self.exit_status = cmd.status;
        }
        // exit now if we are all done processing commands
        if self.args.is_empty() && !self.stay_open.is_open() && self.common_args.is_empty() {
            return false;
        }
        // write text again
        if cmd.binary_stdout && symtab::is_windows() {
            OutFile::stdout().set_crlf(true);
        }
        // write everything and print "{ready}" message if -stay_open is in effect
        if self.stay_open.is_open() {
            if cmd.quiet == 0 || cmd.execute_id.is_some() {
                let id = cmd.execute_id.unwrap_or_default();
                OutFile::stdout().write(format!("{{ready{id}}}\n"));
            }
            OutFile::stdout().flush();
        }
        true
    }

    fn execute(&mut self, cmd: &mut Command) -> Step {
        condition::reset();
        let mut et = ExifTool::new();
        let et = &mut et;
        // don't extract duplicates by default unless set by UserDefined::Options
        if !config::user_option("Duplicates") {
            et.set_option("Duplicates", 0);
        }
        // default is to join lists if the ListJoin option was set in the config file
        cmd.join_lists = et.options.list == Some(false);
        // add user-defined command-line arguments
        for arg in config::user_arguments().into_iter().rev() {
            self.args.push_front(arg);
        }
        let (own, library) = (crate::EXIFTOOL_VERSION, crate::engine::config::version());
        if library != *own {
            cmd.warn(format!("Application version {own} does not match Image::ExifTool library version {library}\n"));
        }
        let parsed = args::Parser::new(self, cmd, et).parse()?;
        cmd.set_up(self, et, parsed)?;
        // process all specified files
        cmd.process_files(et, None);
        cmd.finish(et);
        cmd.clean_up(et);
        Ok(())
    }

    /// The end of the program. Waits for a key if the `-k` option was used.
    ///
    /// @perl main::Exit
    fn exit(&self) -> i32 {
        OutFile::stdout().flush();
        if self.pause {
            terminal::wait_for_key();
        }
        end_of_stdout(eval::run_end_blocks(self.exit_status))
    }
}

impl Command {
    /// Print the texts of the `-echo3` and `-echo4` options.
    fn print_echo(&self) {
        let text = |lines: &[PStr]| {
            let text = [lines.join(&b'\n'), b"\n".to_vec()].concat();
            replace_status(&text, self.status)
        };
        if !self.echo_out.is_empty() {
            OutFile::stdout().write(text(&self.echo_out));
        }
        if !self.echo_err.is_empty() {
            print_stderr(text(&self.echo_err));
        }
    }

    /// Clean up after each command.
    ///
    /// @perl main::Cleanup, main::PreserveTime
    fn clean_up(&mut self, et: &mut ExifTool) {
        signals::remove_temporary_files();
        for (file, [accessed, modified, created]) in std::mem::take(&mut self.w.times) {
            et.set_file_time(&file, accessed, modified, created, false);
        }
        messages::set_window_title(b"");
    }
}

/// Replace "${status}", in upper or lower case.
fn replace_status(text: &[u8], status: i32) -> Vec<u8> {
    const NAME: &str = "${status}";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(&b) = rest.first() {
        if let Some(r) = bytes::strip_prefix_nocase(rest, NAME) {
            out.extend(status.to_string().bytes());
            rest = r;
        } else {
            out.push(b);
            rest = &rest[1..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_args() {
        let split = |args: &[&str]| {
            let mut app = App { args: args.iter().map(|a| PStr::from(*a)).collect(), ..App::default() };
            app.split_common_args();
            let text = |l: &mut dyn Iterator<Item = &PStr>| l.map(|a| a.to_text()).collect::<Vec<_>>().join(" ");
            (text(&mut app.args.iter()), text(&mut app.common_args.iter()))
        };
        assert_eq!(split(&["-a", "x", "-Common_args", "-b", "--", "y"]), ("-a x".into(), "-b -- y".into()));
        assert_eq!(split(&["-a", "--", "-common_args", "-b"]), ("-a -- -common_args -b".into(), "".into()));
    }

    #[test]
    fn status() {
        assert_eq!(replace_status(b"a ${status}/${STATUS} $status", 2), b"a 2/2 $status");
    }
}
