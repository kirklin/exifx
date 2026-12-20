// SPDX-License-Identifier: GPL-3.0-or-later
//! What is printed when all files of a command have been processed: trailers, output that
//! combines all files, and the numbers of files.

use super::bytes::cat;
use super::output::is_true;
use super::state::{Command, Html, Originals, Overwrite};
use crate::engine::files::Mode;
use crate::engine::out::{to_text, OutFile};
use crate::engine::{table, ExifTool};
use std::io::{BufRead, Write};

impl Command {
    /// Finish a command after its files were processed, and set the exit status.
    pub fn finish(&mut self, et: &mut ExifTool) {
        if self.filtered && !self.valid_file {
            self.error("No file with specified extension\n");
        }
        // print folder/file trailer if necessary
        if self.text_out.format.is_some() {
            self.append_trailers(et);
        } else {
            let out = OutFile::stdout();
            out.write(&self.section_trailer);
            if self.header.is_empty() {
                out.write(&self.trailer);
            }
            self.print_combined(et);
        }
        match self.originals {
            Some(what) => {
                if !self.finish_originals(et, what) {
                    return;
                }
            }
            None if (!self.binary_stdout || self.verbose() != 0) && self.quiet == 0 => self.print_summary(),
            None => {}
        }
        // set error status if we had any errors or if all files failed the "-if" condition
        let c = &self.count;
        if c.bad_written + c.bad_created + c.bad > 0 {
            self.status = 1;
        } else if c.failed > 0 && c.read + c.total_written() == 0 && self.status == 0 {
            self.status = 2;
        }
        if self.purge.is_some() {
            table::purge(0); // do final purging
        }
    }

    /// Add trailers to the text output files that were written with `-w+`.
    fn append_trailers(&mut self, et: &mut ExifTool) {
        for (name, trailer) in std::mem::take(&mut self.text_out.trailer) {
            if !is_true(&trailer) {
                continue;
            }
            match et.open(&name, Mode::Append) {
                Ok(mut f) => _ = f.write_all(&to_text(&trailer)),
                Err(_) => self.error(cat!["Error appending to ", name, "\n"]),
            }
        }
    }

    /// Print the CSV or SVG file with the information from all files.
    fn print_combined(&mut self, et: &mut ExifTool) {
        let mut out = OutFile::stdout();
        let single = self.text_out.single.clone();
        if let Some(name) = &single {
            match et.open(name, Mode::Write) {
                Ok(f) => out = OutFile::text_file(f),
                Err(_) => {
                    self.error(cat!["Error creating ", name, "\n"]);
                    return;
                }
            }
        }
        if self.csv.is_some() && !self.is_writing() {
            self.print_csv(&out);
        }
        let mut ok = true;
        if let Some(mut plot) = self.plot.take() {
            plot.draw(&out);
            if let Some(msg) = &plot.error {
                self.error(cat!["Error: ", msg, "\n"]);
                ok = false;
            } else if let Some(msg) = &plot.warning {
                self.warn(cat!["Warning: ", msg, "\n"]);
            }
            self.plot = Some(plot);
        }
        if let Some(name) = single {
            if out.flush() && ok {
                self.text_out.created.insert(name);
            } else {
                et.unlink(&[name]);
            }
        }
    }

    /// Delete originals, and print the summary for `-delete_original` and `-restore_original`.
    /// Returns false if the user doesn't want to delete them.
    fn finish_originals(&mut self, et: &mut ExifTool, what: Originals) -> bool {
        let out = OutFile::stdout();
        let line = |n: i64, what: &str| _ = out.write(format!("{n:5} {what}\n"));
        if self.quiet == 0 {
            let c = &self.count;
            for (n, what) in [
                (c.dirs, "directories scanned"),
                (c.new_dirs, "directories created"),
                (c.failed, "files failed condition"),
            ] {
                if n != 0 {
                    line(n, what);
                }
            }
            line(c.read, "image files found");
        }
        if !self.to_delete.is_empty() {
            let total = self.to_delete.len() as i64;
            // verify deletion unless "-delete_original!" was specified
            if what == (Originals::Delete { ask: true }) {
                out.write(format!("{total:5} originals will be deleted!  Are you sure [y/n]? "));
                out.show_question();
                let mut answer = String::new();
                let _ = std::io::stdin().lock().read_line(&mut answer);
                if !matches!(&answer.trim_end().to_ascii_lowercase()[..], "y" | "yes") {
                    self.warn("Originals not deleted.\n");
                    return false;
                }
            }
            self.count.written = et.unlink(&self.to_delete);
            self.count.bad = total - self.count.written;
        }
        if self.quiet != 0 {
            return true; // no more messages
        }
        let c = &self.count;
        if c.read != 0 && c.written == 0 && c.bad == 0 {
            line(0, "original files found");
            return true;
        }
        let (done, failed) = match what {
            Originals::Delete { .. } => ("original files deleted", "originals not deleted due to errors"),
            Originals::Restore => ("image files restored from original", "files not restored due to errors"),
        };
        if c.read != 0 {
            line(c.written, done);
        }
        if c.bad != 0 {
            line(c.bad, failed);
        }
        true
    }

    /// Print the numbers of files.
    fn print_summary(&self) {
        let c = &self.count;
        let t = &self.text_out;
        let written = c.total_written();
        let total = c.read + c.bad;
        if c.dirs + written + c.failed == 0 && total <= 1 && t.format.is_none() && !c.any_links() {
            return;
        }
        let is_data = self.html != Html::No
            || self.json.is_some()
            || self.xml
            || !self.print_format.is_empty()
            || self.csv.is_some()
            || self.plot.is_some();
        let out = if is_data && t.format.is_none() { OutFile::stderr() } else { self.vout.clone() };
        let line = |show: bool, n: i64, what: &str| {
            if show {
                out.write(format!("{n:5} {what}\n"));
            }
        };
        let copied = if self.w.overwrite == Overwrite::No { "image files copied" } else { "image files moved" };
        let updated = written - c.created - c.bad_created - c.copied;
        line(c.dirs != 0, c.dirs, "directories scanned");
        line(c.new_dirs != 0, c.new_dirs, "directories created");
        line(c.failed != 0, c.failed, "files failed condition");
        line(c.created != 0, c.created, "image files created");
        line(updated != 0, c.written, "image files updated");
        line(c.same != 0, c.same, "image files unchanged");
        line(c.copied != 0, c.copied, copied);
        line(c.bad_written != 0, c.bad_written, "files weren't updated due to errors");
        line(c.bad_created != 0, c.bad_created, "files weren't created due to errors");
        line(total + c.failed > 1 || (c.dirs != 0 && written == 0), c.read, "image files read");
        line(c.bad != 0, c.bad, "files could not be read");
        let (created, appended) = (t.created.len() as i64, t.appended.len() as i64);
        line(t.format.is_some() || t.single.is_some(), created, "output files created");
        line(appended != 0, appended, "output files appended");
        line(c.hard_links + c.bad_hard_links != 0, c.hard_links, "hard links created");
        line(c.bad_hard_links != 0, c.bad_hard_links, "hard links could not be created");
        line(c.sym_links + c.bad_sym_links != 0, c.sym_links, "symbolic links created");
        line(c.bad_sym_links != 0, c.bad_sym_links, "symbolic links could not be created");
    }
}
