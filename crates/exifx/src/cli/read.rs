// SPDX-License-Identifier: GPL-3.0-or-later
//! Processing one file: reading and printing its information. (Writing is in `write.rs`.)

use super::bytes::cat;
use super::files::{compressed_type, Outcome, TextFile};
use super::names::{filename_sprintf, TagParts};
use super::signals::{set_temporary, Temp};
use super::state::{Command, Html, Json, Originals};
use crate::engine::extract::Source;
use crate::engine::files::split_file_name;
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::ExifTool;
use crate::perl::{wide, PStr, Sv};

/// `$et->ImageInfo($src, \@tags, \%opts)`: read a file. `tags` has the tags to extract (all if
/// it is empty), and is replaced by the list of tag keys in the order they should be printed.
pub fn image_info(et: &mut ExifTool, src: Source, tags: &mut Vec<PStr>, opts: &[(&str, Sv)]) -> Info {
    let saved = et.options.clone();
    (et.filename, et.raf) = match src {
        Source::File(name) => (Some(name), None),
        Source::Raf(raf) => (None, Some(raf)),
    };
    for (name, val) in opts {
        et.set_option(name, val.clone());
    }
    et.parse_tag_args(tags);
    et.extract_info();
    let info;
    (info, *tags) = et.get_info_list();
    et.options = saved;
    info
}

/// `$et->GetInfo('Warning', 'Error')`
pub fn error_info(et: &mut ExifTool) -> Info {
    et.get_info_for(&["Warning", "Error"])
}

/// What was read from a file: the values, and all tag keys in the order they are printed.
pub type Found = (Info, Vec<PStr>);

/// The names of the file that is processed.
struct Names {
    /// File on the command line or in a directory.
    orig: PStr,
    /// File that is read, which may be another one (`-srcfile`).
    file: PStr,
    /// What is opened to read it: a command if it is compressed.
    src: PStr,
}

impl Command {
    /// Read the information of a file and print it, or write the file.
    ///
    /// @perl main::GetImageInfo
    pub fn get_image_info(&mut self, et: &mut ExifTool, orig: &PStr) {
        // set window title for this file if necessary
        self.progress_title(orig);
        if orig.is_empty() && !self.w.has_output() {
            self.warn("Error: Zero-length file name - \"\"\n");
            self.count.bad += 1;
            return;
        }
        let mut file = self.source_file(et, orig);
        self.set_alternate_files(et, orig);
        let Some(src) = self.source(et, &file) else { return };

        let mut found: Option<Found> = None;
        let mut found_tags = Vec::new();
        if !self.conditions.is_empty() {
            let src = self.infile(&src, self.is_writing());
            let Some(info) = self.check_conditions(et, src, &file) else {
                if self.verbose() != 0 {
                    self.progress(&self.vout.clone(), cat!["-------- ", file, " (failed condition)"]);
                }
                self.efile(et, &file, Outcome::FailedCondition);
                self.count.failed += 1;
                return;
            };
            found_tags = info.1.clone();
            found = self.reusable_info(et, &file, info);
        } else if let Some(json) = file.strip_prefix(b"@JSON:") {
            // read JSON file from command line (only the first line, the others stay in the file name)
            let (json, rest) = json.split_at(json.iter().position(|&b| b == b'\n').unwrap_or(json.len()));
            let mut tags = Vec::new();
            let mut info = image_info(et, Raf::from_data(json).into(), &mut tags, &[]);
            file = cat!["@JSON:", rest].into();
            if self.geo_only {
                info.retain(|k, _| k.starts_with(b"Geolocation"));
                file = " ".into();
            }
            found = Some((info, tags));
        }
        if let Some(what) = self.originals {
            self.restore_or_delete_original(et, &file, what);
            return;
        }
        self.seq_num += 1; // increment our file counter
        let seq_dir = self.seq_dirs.entry(split_file_name(orig).0).or_default();
        *seq_dir += 1;
        self.seq_dir = *seq_dir;

        // the text output file is for everything that is printed while processing the file
        let mut text = None;
        let direct = (self.verbose() != 0 || et.option("PrintCSV").truthy())
            && !(self.is_tag_output() || self.diff.is_some() || self.plot.is_some());
        if self.text_out.format.is_some() && direct {
            let Some(t) = self.open_text(et, &file, orig) else { return };
            et.options.text_out = t.out.clone();
            text = Some(t);
        }
        if self.is_writing() {
            self.write_file(et, &file, orig, text);
            return;
        }
        // extract information from this file
        if file != "-" && found.is_none() && !et.exists(&file, false) {
            self.warn(cat!["Error: File not found - ", file, "\n"]);
            self.file_not_found(&file);
            if let Some(t) = &text {
                self.discard_text(et, t);
            }
            self.fail_file(et, &file);
            return;
        }
        self.print_file_name(&file);
        let names = Names { orig: orig.clone(), file: file.clone(), src };
        let Some((info, tags)) = self.extract(et, &names, found, found_tags) else { return };
        let mut line_count = 0;
        if let Some(t) = &text {
            // all done now if we already wrote output text file (eg. verbose option)
            et.options.text_out = OutFile::stdout();
            set_temporary(Temp::Text, None);
            if let Some(err) = info.get(&b"Error"[..]).filter(|e| e.truthy()) {
                self.discard_text(et, t); // erase bad file
                self.warn(cat!["Error: ", err.to_pstr(), " - ", file, "\n"]);
                self.fail_file(et, &file);
                return;
            }
            line_count = 1; // output text file (likely) is not empty
        }
        self.check_errors(et, &info, &file);
        // open output file (or stdout if no output file) if not done already
        if text.is_none() && !self.is_tag_output() {
            text = self.open_text(et, &file, orig);
            if text.is_none() {
                return;
            }
        }
        if let Some(diff) = &self.diff {
            // print differences if requested
            let file2 = filename_sprintf(diff, orig, &TagParts::default()).unwrap_or_default();
            if let Some(t) = text {
                self.print_differences(et, &t, &file, &file2, &tags);
            }
            return;
        }
        line_count += self.print_info(et, text.as_mut(), &file, orig, info, tags);
        if let Some(t) = text.filter(|t| t.name.is_some()) {
            self.close_text(et, &t, line_count);
        }
        self.count.read += 1;
    }

    /// Is a separate file written for each tag (`-W`)?
    pub fn is_tag_output(&self) -> bool {
        self.text_out.per_tag == Some(true)
    }

    /// Count a file that couldn't be read.
    pub fn fail_file(&mut self, et: &mut ExifTool, file: &PStr) {
        self.efile(et, file, Outcome::Error);
        self.count.bad += 1;
    }

    /// Determine the name of the source file based on the original input file name.
    fn source_file(&mut self, et: &mut ExifTool, orig: &PStr) -> PStr {
        if self.src_formats.is_empty() {
            return orig.clone();
        }
        let mut first = None;
        let mut file = None;
        for fmt in &self.src_formats {
            let name = if *fmt == "@" { orig.clone() } else { self.name_for(fmt, orig) };
            // use this file if it exists
            if et.exists(&name, false) {
                file = Some(name);
                break;
            }
            if self.verbose() != 0 {
                self.say(cat!["Source file ", name, " does not exist\n"]);
            }
            first.get_or_insert(name);
        }
        let (dir, name) = split_file_name(orig);
        et.set_option("UserParam", cat!["OriginalDirectory#=", dir]);
        et.set_option("UserParam", cat!["OriginalFileName#=", name]);
        file.or(first).unwrap_or_else(|| orig.clone())
    }

    /// Set the names of the files for the groups File1 etc. (`-fileNUM` options).
    fn set_alternate_files(&mut self, et: &mut ExifTool, orig: &PStr) {
        for (group, fmt) in &self.alt_files {
            let name = if *fmt == "@" {
                Some(orig.clone())
            } else {
                // must double any '$' symbols in the original file name because
                // they are used for tag names in a -fileNUM argument
                self.format_name(fmt, &super::args::quote_dollars(orig), &TagParts::default())
            };
            et.set_alternate_file(&group.to_text(), name.as_ref());
        }
    }

    /// Source to read a file from: this is a command if the file must be uncompressed first
    /// (`-z`). `None` if this can't be done.
    fn source(&mut self, et: &mut ExifTool, file: &PStr) -> Option<PStr> {
        let Some(program) = compressed_type(file).filter(|_| self.unzip) else { return Some(file.clone()) };
        if !file.iter().all(|&b| b.is_ascii_alphanumeric() || b"-_.'/\\".contains(&b)) {
            self.warn("Error: Insecure zip file name. Skipped\n");
            self.fail_file(et, file);
            return None;
        }
        et.set("TRUST_PIPE", 1);
        Some(cat![program, " -dc \"", file, "\" |"].into())
    }

    /// Decide if the information that was read for a condition can also be printed.
    fn reusable_info(&mut self, et: &mut ExifTool, file: &PStr, (info, tags): Found) -> Option<Found> {
        // can't make use of the information if verbose because we must reprocess
        // the file anyway to generate the verbose output
        // (also if writing just to avoid double-incrementing FileSequence)
        if self.is_writing() || self.verbose() != 0 || self.fast_condition.is_some() || self.diff.is_some() {
            et.file_sequence -= 1;
            return None;
        }
        // (discard it for a file that doesn't exist)
        (*file == "-" || et.exists(file, false)).then_some((info, tags))
    }

    /// `-restore_original` and `-delete_original`
    fn restore_or_delete_original(&mut self, et: &mut ExifTool, file: &PStr, what: Originals) {
        if self.verbose.is_some() {
            self.progress(&self.vout.clone(), cat!["======== ", file]);
        }
        self.count.read += 1;
        let original: PStr = cat![file, "_original"].into();
        if !et.exists(&original, false) {
            return;
        }
        if let Originals::Delete { .. } = what {
            if self.verbose() != 0 {
                self.say(cat!["Scheduled for deletion: ", original, "\n"]);
            }
            self.to_delete.push(original);
        } else if et.rename_file(&original, file) {
            if self.verbose() != 0 {
                self.say(cat!["Restored from ", original, "\n"]);
            }
            self.efile(et, file, Outcome::Updated);
            self.count.written += 1;
        } else {
            self.warn(cat!["Error renaming ", original, "\n"]);
            self.fail_file(et, file);
        }
    }

    /// Open the output file for the text of a file. It is deleted if the program ends before it
    /// is complete. Counts the file as bad if it can't be opened.
    fn open_text(&mut self, et: &mut ExifTool, file: &PStr, orig: &PStr) -> Option<TextFile> {
        let text = self.open_output_file(et, orig, &TagParts::default());
        match &text {
            Some(t) if !t.append => set_temporary(Temp::Text, t.name.clone()),
            Some(_) => {}
            None => self.fail_file(et, file),
        }
        text
    }

    /// Delete an incomplete text output file.
    pub fn discard_text(&mut self, et: &mut ExifTool, text: &TextFile) {
        set_temporary(Temp::Text, None);
        if let Some(name) = &text.name {
            text.out.flush();
            et.unlink(std::slice::from_ref(name));
        }
    }

    /// Print the file name before its information.
    fn print_file_name(&mut self, file: &PStr) {
        let show_progress = self.progress.show == Some(true);
        let mut out = None;
        let other_format = self.is_raw_binary()
            || self.text_out.format.is_some()
            || !self.print_format.is_empty()
            || self.html == Html::Dump
            || self.csv.is_some()
            || self.plot.is_some();
        if other_format {
            // these formats don't show it
        } else if self.html != Html::No {
            let name = crate::formats::html::escape_html(file);
            OutFile::stdout().write(cat!["<!-- ", name, " -->\n"]);
        } else if self.json.is_none() && !self.xml && self.diff.is_none() {
            out = ((self.multi_file && self.quiet == 0) || show_progress).then(OutFile::stdout);
        }
        if show_progress && out.is_none() {
            out = Some(OutFile::stderr());
        }
        if let Some(out) = out {
            self.progress(&out, cat!["======== ", file]);
        }
    }

    /// Extract the information, unless this was already done for a condition. `found_tags` are
    /// the tags that were found then. `None` if the file can't be compared with the other
    /// one (`-diff`).
    fn extract(
        &mut self,
        et: &mut ExifTool,
        names: &Names,
        found: Option<Found>,
        found_tags: Vec<PStr>,
    ) -> Option<Found> {
        if let Some(found) = found {
            if !self.tags.is_empty() && self.print_format.is_empty() {
                return Some(et.get_info_list_for(&self.tags)); // get the information we wanted
            }
            return Some(found);
        }
        // request specified tags unless using print format option
        let duplicates = et.option("Duplicates");
        let mut tags = found_tags;
        if self.print_format.is_empty() {
            tags = self.tags.clone();
        } else {
            et.set_option("Duplicates", 1);
            et.set_option("RequestTags", Sv::list(self.request_tags.iter().map(Sv::from).collect()));
            if self.print_format.sets_tags {
                // initialize options so we can set any tags we want
                et.set("TAGS_FROM_FILE", 1);
                et.set_option("MakerNotes", 1);
                et.set_option("Struct", 2);
                et.set_option("ListJoin", Sv::Undef);
                if !et.option("CoordFormat").truthy() {
                    et.set_option("CoordFormat", "%d %d %.8f");
                }
            }
        }
        if let Some(diff) = self.diff.clone() {
            let file2 = self.name_for(&diff, &names.orig);
            if !self.read_other_file(et, &names.file, &file2) {
                return None;
            }
        }
        let src = self.infile(&names.src, false);
        let info = image_info(et, src, &mut tags, &[]);
        et.set_option("Duplicates", duplicates);
        Some((info, tags))
    }

    /// Print warnings to stderr if using binary output (because we are likely ignoring them and
    /// piping stdout to a file), or if there is none of the requested information available.
    fn check_errors(&mut self, et: &mut ExifTool, info: &Info, file: &PStr) {
        if self.is_raw_binary() || info.is_empty() {
            let errors = error_info(et);
            if self.print_errors(et, &errors, file) {
                self.efile(et, file, Outcome::Error);
                self.status = 1;
            }
        } else if et.get_value("Error", None).truthy()
            || (et.flag("Validate") && et.get_value("Warning", None).truthy())
        {
            self.status = 1;
        }
    }

    /// Finish the text output file of a source file.
    fn close_text(&mut self, et: &mut ExifTool, text: &TextFile, line_count: usize) {
        let Some(name) = &text.name else { return };
        if self.text_out.overwrite & 0x02 != 0 {
            // save state of this file if we may be appending
            self.text_out.comma.insert(name.clone(), self.comma);
            let trailer = wide::concat(&[self.section_trailer.clone(), self.trailer.clone()]);
            self.text_out.trailer.insert(name.clone(), trailer);
        } else {
            // write section and file trailers before closing the file
            text.out.write(&self.section_trailer);
            text.out.write(&self.trailer);
        }
        self.section_trailer = PStr::EMPTY;
        text.out.flush();
        set_temporary(Temp::Text, None);
        if line_count > 0 {
            self.count_text_file(text);
        } else if !text.append {
            et.unlink(std::slice::from_ref(name)); // don't keep empty output files
        }
        self.comma = false;
    }

    /// Is this the JSON format, and not PHP?
    pub fn is_json(&self) -> bool {
        self.json == Some(Json::Json)
    }
}
