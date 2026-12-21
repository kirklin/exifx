// SPDX-License-Identifier: GPL-3.0-or-later
//! Processing all files of a command: directories, filters by extension, and output files.

use super::bytes::cat;
use super::condition;
use super::names::{self, clean_filename, parent_dir, TagParts};
use super::state::{Binary, Command, Writable};
use crate::engine::charset::is_utf8;
use crate::engine::files::{path, path_bytes, split_file_name, Mode};
use crate::engine::filetype::{can_write, get_file_type};
use crate::engine::out::OutFile;
use crate::engine::{table, ExifTool};
use crate::perl::symtab::is_windows;
use crate::perl::{self, PStr, Sv};
use std::io::Read;

/// What happened to a file, for the lists of the `-efile` option.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Error = 0,
    Unchanged = 1,
    FailedCondition = 2,
    Updated = 3,
    Created = 4,
}

/// Destination for the text of one file, from [`Command::open_output_file`].
#[derive(Clone)]
pub struct TextFile {
    pub out: OutFile,
    /// Name of the file, or `None` for the standard output.
    pub name: Option<PStr>,
    /// The text is added to an existing file.
    pub append: bool,
}

/// Is a file found in a directory accepted because of its extension?
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Accept {
    No,
    /// The extension was specified, so the file is accepted even if its type isn't supported.
    Specifically,
    ByDefault,
}

impl Command {
    /// Process all files on the command line, or only list them.
    ///
    /// @perl main::ProcessFiles
    pub fn process_files(&mut self, et: &mut ExifTool, mut list: Option<&mut Vec<PStr>>) {
        let charset = et.option("CharsetFileName");
        for file in self.files.clone() {
            let is_utf8 = self.utf8_names.contains(&file);
            if is_utf8 {
                et.set_option("CharsetFileName", "UTF8");
            }
            self.count_progress();
            self.process_file(et, &file, list.as_deref_mut());
            if is_utf8 {
                et.set_option("CharsetFileName", charset.clone());
            }
            if condition::end_requested() {
                break;
            }
        }
    }

    /// Update the number of the current file for progress messages.
    fn count_progress(&mut self) {
        let p = &mut self.progress;
        let Some(max) = p.max else { return };
        let next = *p.next.get_or_insert_with(|| {
            let n = p.count + p.incr;
            (n - n % p.incr).min(max) // (show even multiples)
        });
        p.count += 1;
        if p.show == Some(true) {
            p.text = (p.count >= next).then(|| format!(" [{}/{max}]", p.count));
        }
    }

    /// Process a file or directory from the command line.
    fn process_file(&mut self, et: &mut ExifTool, file: &PStr, list: Option<&mut Vec<PStr>>) {
        if !self.list_dir && et.is_directory(file) {
            self.multi_file = true;
            self.valid_file = true;
            let topic = self.topic.take(); // (local $_)
            self.scan_dir(et, file, list);
            self.topic.replace(topic);
        } else if self.filter_flag != 0 && self.accept_file(file) == Accept::No {
            if et.exists(file, false) {
                self.filtered = true;
                if self.verbose() != 0 {
                    self.progress(&self.vout.clone(), cat!["-------- ", file, " (wrong extension)"]);
                }
            } else {
                self.error(cat!["Error: File not found - ", file, "\n"]);
                self.file_not_found(file);
            }
        } else {
            self.valid_file = true;
            if let Some(list) = list {
                list.push(file.clone());
                return;
            }
            if !self.end_dirs.is_empty() && self.end_dirs.contains(&split_file_name(file).0) {
                return;
            }
            self.do_file(et, file);
            if condition::end_requested() {
                self.warn(cat!["End called - ", file, "\n"]);
            }
            if condition::take_end_dir() {
                self.warn(cat!["EndDir called - ", file, "\n"]);
                self.end_dirs.insert(split_file_name(file).0);
            }
        }
    }

    /// Read or write a file. A failure inside the library is reported as an error of this file.
    pub fn do_file(&mut self, et: &mut ExifTool, file: &PStr) {
        let options = et.options.clone();
        let result = super::panics::catch(|| self.get_image_info(et, file));
        if let Err(msg) = result {
            // continue with the next file in a defined state
            et.options = options;
            et.raf = None;
            self.warn(cat!["Error: ", msg, " - ", file, "\n"]);
            self.efile(et, file, Outcome::Error);
            self.count.bad += 1;
            super::signals::remove_temporary_files();
        }
        if let Some(flag) = self.purge {
            table::purge(flag);
        }
    }

    /// Process the files in a directory, or only list them.
    ///
    /// @perl main::ScanDir
    fn scan_dir(&mut self, et: &mut ExifTool, dir: &PStr, mut list: Option<&mut Vec<PStr>>) {
        let _call = perl::enter("main::ScanDir");
        let charset = et.option("CharsetFileName");
        let mut dir = dir.clone();
        // recode as UTF-8 if necessary
        let mut is_utf8 = charset.truthy();
        if is_utf8 && !charset.str_eq("UTF8") {
            dir = et.decode_to(&dir, Some(&charset.to_text()), None, Some("UTF8"), None);
            et.set_option("CharsetFileName", "UTF8"); // now using UTF8
        }
        if self.ignore.contains(&dir) {
            return;
        }
        if is_windows() && self.check_utf8(&dir, &charset) {
            // (file names are always Unicode on Windows)
            et.set_option("CharsetFileName", "UTF8");
            is_utf8 = true;
        }
        let Some(files) = read_dir(&dir) else {
            self.warn(cat!["Error opening directory ", dir, "\n"]);
            return;
        };
        if dir.last() != Some(&b'/') {
            dir = cat![dir, "/"].into(); // make sure directory name ends with '/'
        }
        let mut end_this_dir = false;
        for file in files {
            let full: PStr = cat![dir, file].into();
            if et.is_directory(&full) {
                // ignore directories starting with "." by default
                let skip = self.recurse == 0 || (self.recurse == 1 && file.starts_with(b"."));
                if skip || self.is_ignored_dir(&file, &full) {
                    continue;
                }
                self.scan_dir(et, &full, list.as_deref_mut());
                if condition::end_requested() {
                    break;
                }
                continue;
            }
            // (hidden files are ignored if specified)
            if end_this_dir || (self.ignore_hidden && file.starts_with(b".")) || !self.is_wanted_file(&file) {
                continue;
            }
            if is_utf8 {
                self.utf8_names.insert(full.clone());
            }
            if let Some(list) = &mut list {
                list.push(full);
                continue;
            }
            self.do_file(et, &full);
            if condition::end_requested() {
                self.warn(cat!["End called - ", file, "\n"]);
                break;
            }
            if condition::take_end_dir() {
                self.warn(cat!["EndDir called - ", full, "\n"]);
                self.end_dirs.insert(full);
                end_this_dir = true;
            }
        }
        self.count.dirs += 1;
        et.set_option("CharsetFileName", charset); // restore original setting
    }

    /// Is this file name valid UTF-8? Prints a warning if it isn't.
    ///
    /// @perl main::CheckUTF8
    pub fn check_utf8(&mut self, file: &PStr, charset: &Sv) -> bool {
        let is_valid = is_utf8(file, false) >= 0;
        if !is_valid && charset.truthy() {
            self.warn(cat!["Invalid filename encoding for ", file, "\n"]);
        } else if !is_valid && charset.is_undef() {
            self.warn_once("FileName encoding not specified.  Use \"-charset FileName=CHARSET\"\n");
        }
        is_valid
    }

    fn is_ignored_dir(&self, name: &PStr, full: &PStr) -> bool {
        self.ignore.contains(name) || (self.ignore.contains(&b"SYMLINKS"[..]) && path(full).is_symlink())
    }

    /// Is this a file that should be processed if it is found in a directory?
    fn is_wanted_file(&self, file: &PStr) -> bool {
        // apply rules from -ext options
        if self.filter_flag != 0 {
            match self.accept_file(file) {
                Accept::No => return false,
                Accept::Specifically => return true,
                Accept::ByDefault => {}
            }
        }
        // read/write this file if it is a supported type
        match &self.scan_writable {
            Some(Writable::Any) => can_write(file) == Some(true),
            Some(Writable::Type(t)) => get_file_type(file).as_ref() == Some(t),
            None => get_file_type(file).is_some() || (self.unzip && compressed_type(file).is_some()),
        }
    }

    /// Apply the rules from `-ext` options. (Only called if there are any.)
    ///
    /// @perl main::AcceptFile
    fn accept_file(&self, file: &[u8]) -> Accept {
        // /^.*\.(.+)$/ (so this is "b." for "a.b.")
        let period = file.split_last().and_then(|(_, start)| start.iter().rposition(|&b| b == b'.'));
        let ext = period.map(|i| file[i + 1..].to_ascii_uppercase()).unwrap_or_default();
        match self.filter_ext.get(&ext[..]).or_else(|| self.filter_ext.get(&b"*"[..])) {
            Some(true) => Accept::Specifically,
            Some(false) => Accept::No,
            None if self.filter_flag & 0x02 != 0 => Accept::No, // reject if accepting specific extensions
            None => Accept::ByDefault,
        }
    }

    /// Explain an argument that was copied from the documentation.
    ///
    /// @perl main::FileNotFound
    pub fn file_not_found(&self, file: &[u8]) {
        let kind = match file {
            b"DIR" => "directory",
            b"FILE" => "file",
            _ => return,
        };
        self.warn(cat!["You were meant to enter any valid ", kind, " name, not \"", file, "\" literally.\n"]);
    }

    /// Create the directory for a file if necessary. Returns true if one was created.
    ///
    /// @perl main::CreateDirectory
    pub fn create_directory(&mut self, et: &mut ExifTool, file: &PStr) -> bool {
        match et.create_directory(file) {
            Ok(false) => false,
            Ok(true) => {
                if self.verbose() != 0 {
                    self.say(cat!["Created directory ", parent_dir(file), "\n"]);
                }
                self.count.new_dirs += 1;
                true
            }
            Err(msg) => {
                self.error(cat![msg, "\n"]);
                false
            }
        }
    }

    /// Open the text output file for a source file (or a tag in it), if there is one.
    /// `None` if it can't be opened.
    ///
    /// @perl main::OpenOutputFile
    pub fn open_output_file(&mut self, et: &mut ExifTool, file: &PStr, extra: &TagParts) -> Option<TextFile> {
        let Some(format) = self.text_out.format.clone() else {
            return Some(TextFile { out: OutFile::stdout(), name: None, append: false });
        };
        let mut name = clean_filename(file.clone());
        if names::has_codes(&format) || self.text_out.per_tag.is_some() {
            // make the file name from the format
            name = self.format_name(&format, &name, extra)?;
            name = self.next_unused_filename(name, None);
            self.create_directory(et, &name); // create directory if necessary
        } else {
            // replace the extension if there is one
            let start = name.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
            let end = name[start..].iter().rposition(|&b| b == b'.').map_or(name.len(), |i| start + i);
            name = cat![&name[..end], format].into();
        }
        let mut append = false;
        if output_exists(&name) {
            let overwrite = self.text_out.overwrite;
            if overwrite == 0 {
                self.warn(cat!["Output file ", name, " already exists for ", file, "\n"]);
                return None;
            }
            append = overwrite == 2 || (overwrite == 3 && self.text_out.created.contains(&name));
        }
        match et.open(&name, if append { Mode::Append } else { Mode::Write }) {
            Ok(f) => {
                let out = if self.is_raw_binary() { OutFile::from_file(f) } else { OutFile::text_file(f) };
                Some(TextFile { out, name: Some(name), append })
            }
            Err(_) => {
                let what = if append { "appending to" } else { "creating" };
                self.error(cat!["Error ", what, " ", name, "\n"]);
                None
            }
        }
    }

    /// Read a whole file. `None` if this failed, after a warning.
    ///
    /// @perl main::SlurpFile
    pub fn slurp_file(&self, et: &mut ExifTool, file: &PStr) -> Option<PStr> {
        let mut data = Vec::new();
        match et.open(file, Mode::Read) {
            Err(_) => {
                self.warn(cat!["Error opening file ", file, "\n"]);
                None
            }
            Ok(mut f) => {
                if f.read_to_end(&mut data).is_err() {
                    self.warn(cat!["Error reading ", file, "\n"]);
                    return None;
                }
                Some(data.into())
            }
        }
    }

    /// Remember a text output file for the summary.
    pub fn count_text_file(&mut self, file: &TextFile) {
        let Some(name) = &file.name else { return };
        if !file.append {
            self.text_out.created.insert(name.clone());
        } else if !self.text_out.created.contains(name) {
            self.text_out.appended.insert(name.clone());
        }
    }

    /// Are binary values printed as they are?
    pub fn is_raw_binary(&self) -> bool {
        self.binary == Binary::Raw
    }
}

/// Is there a file with this name that would be overwritten? (A named pipe doesn't count,
/// since it must exist to write to it.)
pub fn output_exists(file: &PStr) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        let Ok(m) = path(file).symlink_metadata() else { return false };
        let m = if m.is_symlink() { path(file).metadata().unwrap_or(m) } else { m };
        !m.file_type().is_fifo()
    }
    #[cfg(not(unix))]
    {
        path(file).symlink_metadata().is_ok()
    }
}

/// Numbers that are the same for two names of the same file, and different for other files. `None` if the file
/// doesn't exist, or if the system doesn't have such numbers.
pub fn file_id(file: &PStr) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        path(file).metadata().ok().map(|m| (m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = file;
        None
    }
}

/// Names of the files in a directory, in the order of the directory, without "." and "..".
/// `None` if the directory can't be read.
fn read_dir(dir: &PStr) -> Option<Vec<PStr>> {
    let entries = std::fs::read_dir(path(dir)).ok()?;
    Some(entries.map_while(Result::ok).map(|e| path_bytes(e.file_name().as_ref())).collect())
}

/// Program that uncompresses a file with this name.
pub fn compressed_type(file: &[u8]) -> Option<&'static str> {
    let ends = |ext: &str| {
        file.len() >= ext.len() && file[file.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
    };
    if ends(".gz") {
        Some("gzip")
    } else if ends(".bz2") {
        Some("bzip2")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        let mut cmd = Command::default();
        cmd.filter_ext.insert("JPG".into(), true);
        cmd.filter_flag = 2;
        assert_eq!(cmd.accept_file(b"a.jpg"), Accept::Specifically);
        assert_eq!(cmd.accept_file(b"a.png"), Accept::No);
        assert_eq!(cmd.accept_file(b"jpg"), Accept::No);
        assert_eq!(cmd.accept_file(b"a.jpg."), Accept::No);
        cmd.filter_flag = 4;
        assert_eq!(cmd.accept_file(b"a.png"), Accept::ByDefault);
        cmd.filter_ext.insert("*".into(), false);
        assert_eq!(cmd.accept_file(b"a.png"), Accept::No);
        assert_eq!(compressed_type(b"a/b.NEF.GZ"), Some("gzip"));
        assert_eq!(compressed_type(b"gz"), None);
    }
}
