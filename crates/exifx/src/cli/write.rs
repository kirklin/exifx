// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing files, and setting new values from the arguments.

use super::args::{all_to_star, Parsed};
use super::bytes::{cat, find, is_word};
use super::files::{Outcome, TextFile};
use super::messages::is_suppressed;
use super::names::{has_name_codes, TagParts};
use super::output::is_true;
use super::read::error_info;
use super::signals::{self, set_temporary, temporary, Temp};
use super::state::{Abort, Command, Dynamic, NewValue, Overwrite, PreserveTime, Step};
use crate::engine::files::Mode;
use crate::engine::filetype::{can_create, get_file_type};
use crate::engine::info::Info;
use crate::engine::lookup::is_writable;
use crate::engine::out::OutFile;
use crate::engine::ExifTool;
use crate::perl::eval::OuterMatch;
use crate::perl::{PStr, Sv};
use crate::write::files::get_new_file_name;
use crate::write::writer::{Dest, SetArg, SetOpts};
use std::collections::HashMap;
use std::io::{Read, Seek, Write};

/// Nothing is left to do for a file. The value says if it was processed successfully.
struct Done(bool);

/// A file being written.
#[derive(Default)]
struct Job {
    /// `$infile`: name of the file for messages.
    infile: PStr,
    /// `$file`: name of the file. This is empty if the output file is created from nothing.
    file: PStr,
    /// `$orig`: name on the command line.
    orig: PStr,
    /// `$outfile`: name of the output file, or `None` to replace the original.
    out: Option<PStr>,
    /// `$outType`: type of the output file, if it isn't clear from its name.
    out_type: Option<PStr>,
    /// `$isStdout`: write to the standard output.
    is_stdout: bool,
    /// `$restored`: the new values for the previous file have been removed.
    restored: bool,
    /// `$tagsFromSrc`: tags to copy from this file, instead of those of "-tagsFromFile @".
    tags_from_src: Option<Vec<SetArg>>,
    /// `$sameFile`: new name of the file if only the case is different.
    same_file: Option<PStr>,
    /// `$isTemporary`: the output file replaces the original when it is complete.
    is_temporary: bool,
    links: Links,
}

/// Other names for the output file.
#[derive(Default)]
struct Links {
    /// `$hardLink`, `$symLink`: links to create.
    hard: Option<PStr>,
    symbolic: Option<PStr>,
    /// `$testName`: new name to print without changing it.
    test: Option<PStr>,
}

impl Links {
    fn any(&self) -> bool {
        self.hard.is_some() || self.symbolic.is_some() || self.test.is_some()
    }
}

/// Setting new values before any files are processed.
impl Command {
    /// Add a list for tags to be copied from a file (or a name format).
    ///
    /// @perl main::AddSetTagsFile
    pub fn add_set_tags_file(&mut self, file: &PStr, mut opts: SetOpts) {
        let w = &mut self.w;
        w.save_count += 1;
        // add option to protect the tags which are assigned after this
        // (this is the mechanism by which the command-line order-of-operations is preserved)
        opts.protect_saved = Some(w.save_count);
        if let Some(tags) = w.set_tags.insert(file.clone(), vec![SetArg::Opts(opts)]) {
            // move these tags aside for the next invocation of this file
            w.set_tags_list.entry(file.clone()).or_default().push(tags);
        }
        // insert marker to save new values now (necessary even if this is not a dynamic
        // file in case the same file is source'd multiple times in a single command)
        w.new_values.push(NewValue::Save(w.save_count));
        w.new_values.push(NewValue::Assign(cat!["TagsFromFile=", file].into()));
    }

    /// Set all new values that don't depend on the file being written.
    pub fn set_new_values(&mut self, et: &mut ExifTool, parsed: Parsed) -> Step {
        let mut need_save = true;
        if !self.w.new_values.is_empty() {
            // assume -geotime value if -geotag specified without -geotime
            if let Some(arg) = parsed.add_geotime.filter(|a| !a.is_empty()) {
                if parsed.set_tags_file.is_none_or(|f| f != "@") {
                    self.add_set_tags_file(&"@".into(), SetOpts::default());
                }
                self.w.set_tags.entry("@".into()).or_default().push(SetArg::Tag(arg.clone()));
                if self.verbose() != 0 {
                    self.say(cat!["Using default \"-", arg, "\"\n"]);
                }
            }
            let result = self.assign_values(et);
            et.outer_match = OuterMatch::default();
            need_save = result?;
            // exclude specified tags
            for tag in &self.exclude {
                et.set_new_value_or_warn(tag, Sv::Undef, &SetOpts { replace: Some(2), ..SetOpts::default() });
                need_save = true;
            }
            if !self.is_writing() && !self.w.has_output() && self.tags.is_empty() {
                return self.stop("Nothing to do.\n");
            }
        } else if self.exclude.iter().any(|t| *t == "*" || *t == "*:*") {
            return self.stop("All tags excluded -- nothing to do.\n");
        }
        if self.is_writing() {
            if self.diff.is_some() {
                return self.stop("Can't use -diff option when writing tags\n");
            }
            if self.plot.is_some() {
                return self.stop("Can't use -plot option when writing tags\n");
            }
            if !self.w.has_output() && self.csv.is_none() {
                match &self.tags[..] {
                    [] => {}
                    [tag] => self.warn(cat!["Ignored superfluous tag name or invalid option: -", tag, "\n"]),
                    [tag, ..] => self.warn(cat!["Ignored superfluous tag names or invalid options: -", tag, " ...\n"]),
                }
            }
        }
        // save current state of new values if setting values from target file
        // or if we may be translating to a different format
        if self.w.has_output() || (!self.w.dynamic.is_empty() && need_save) {
            et.save_new_values();
        }
        Ok(())
    }

    /// Process the assignments in the order of the arguments. Returns true if values were set
    /// after they were saved for the last time.
    fn assign_values(&mut self, et: &mut ExifTool) -> Step<bool> {
        let mut need_save = true;
        // number of lists used for each file
        let mut used: HashMap<PStr, usize> = HashMap::new();
        self.w.save_count = 0;
        for value in self.w.new_values.clone() {
            let arg = match value {
                NewValue::Save(n) => {
                    // save new values now if we stored a marker
                    self.w.save_count = et.save_new_values();
                    need_save = false;
                    // insert marker to load values from CSV file now if this was the CSV file
                    if n == self.w.db_save_count {
                        self.w.dynamic.push(Dynamic::Database);
                    }
                    continue;
                }
                NewValue::Assign(arg) => arg,
            };
            let Some(i) = arg.iter().position(|&b| b == b'=') else { continue };
            let mut tag = all_to_star(&arg.slice(..i));
            let mut val = Some(arg.slice(i + 1..));
            // (the last match with groups, unless the name was changed by a match without groups)
            et.outer_match = OuterMatch::new(&[&arg[..i], &arg[i + 1..]]);
            if *tag != arg[..i] {
                et.outer_match = OuterMatch::new(&[]);
            }
            // an empty value deletes the tag, except with "^="
            let signs = tag.iter().rposition(|b| !b"-+".contains(b)).map_or(0, |i| i + 1);
            if signs > 0 && tag[signs - 1] == b'^' {
                et.outer_match = OuterMatch::new(&[&tag[signs..]]);
                tag = cat![&tag[..signs - 1], &tag[signs..]].into();
            } else {
                val.take_if(|v| v.is_empty());
            }
            if tag.eq_ignore_ascii_case(b"tagsfromfile") || tag.eq_ignore_ascii_case(b"alltagsfromfile") {
                need_save |= self.copy_from_file(et, val, &mut used)?;
            } else {
                need_save |= self.assign_value(et, tag, val);
            }
        }
        Ok(need_save)
    }

    /// `-tagsFromFile FILE`. Returns true if values were set.
    fn copy_from_file(&mut self, et: &mut ExifTool, file: Option<PStr>, used: &mut HashMap<PStr, usize>) -> Step<bool> {
        let Some(file) = file else {
            return self.stop("Need file name for -tagsFromFile\n").map(|()| false);
        };
        self.w.active += 1;
        // can't set tags yet if we are using tags from other files with the -fileNUM option
        let tags = self.w.set_tags.get(&file).into_iter().flatten();
        let uses_other_file = tags.into_iter().any(|t| matches!(t, SetArg::Tag(t) if has_file_group(t)));
        if file == "@" || has_name_codes(&file) || uses_other_file {
            self.w.dynamic.push(Dynamic::TagsFromFile(file)); // set tags from dynamic file later
            return Ok(false);
        }
        if !et.exists(&file, false) && file != "-" {
            return self.stop(cat!["File '", file, "' does not exist for -tagsFromFile option\n"]).map(|()| false);
        }
        // set specified tags from this file
        let tags = self.tags_to_copy(&file, used, None);
        if !self.set_from_file(et, &file, &tags) {
            self.status = 1;
            return Err(Abort);
        }
        Ok(true)
    }

    /// The tags to copy from a file. If there are multiple `-tagsFromFile` options with this
    /// file, these are the tags of the next one.
    fn tags_to_copy(
        &self,
        file: &PStr,
        used: &mut HashMap<PStr, usize>,
        default: Option<&Vec<SetArg>>,
    ) -> Vec<SetArg> {
        let mut tags = default.or_else(|| self.w.set_tags.get(file));
        if let Some(lists) = self.w.set_tags_list.get(file) {
            let i = used.entry(file.clone()).or_default();
            tags = lists.get(*i).or(tags);
            *i += 1;
        }
        tags.cloned().unwrap_or_default()
    }

    /// `-TAG=VALUE` or `-TAG<=FILE`. Returns true if a value was set.
    fn assign_value(&mut self, et: &mut ExifTool, mut tag: PStr, mut val: Option<PStr>) -> bool {
        // shift values if possible instead of adding/deleting
        let mut opts = SetOpts { shift: Some(0), ..SetOpts::default() };
        // allow writing of 'Unsafe' tags unless specified by wildcard
        let has_wildcard = tag.iter().any(|b| b"?*".contains(b));
        opts.protected = i64::from(!has_wildcard);
        if has_wildcard {
            et.outer_match = OuterMatch::new(&[]); // (from the test for wildcards)
        }

        if let Some(i) = tag.iter().position(|&b| b == b'<') {
            tag = cat![&tag[..i], &tag[i + 1..]].into();
            et.outer_match = OuterMatch::new(&[]);
            if let Some(file) = &val {
                if has_name_codes(file) {
                    self.add_dynamic_value(tag, file.clone(), opts);
                    return false;
                }
                val = self.slurp_file(et, file); // read file data
                if val.is_none() {
                    return false;
                }
            }
        }
        let with_sign = tag.clone();
        let del = take_sign(&mut tag, &mut opts);
        if del.is_some() {
            et.outer_match = OuterMatch::new(&[&with_sign[tag.len()..]]);
        }
        if del == Some(b'-') {
            val.get_or_insert_default(); // deleting nothing
        }
        if self.escape_c {
            val = val.map(|v| unescape_c(&v));
        }
        let (count, msg) = et.set_new_value(&tag, val, &opts);
        if count != 0 {
            self.w.active += 1;
        }
        if let Some(msg) = msg {
            self.warning(et, msg);
        }
        true
    }

    /// Remember a tag with a value from a file whose name depends on the file being written.
    fn add_dynamic_value(&mut self, mut tag: PStr, format: PStr, mut opts: SetOpts) {
        take_sign(&mut tag, &mut opts);
        // verify that this tag can be written
        match is_writable(&tag) {
            Some(true) => {
                opts.protect_saved = Some(self.w.save_count); // protect new values set after this
                self.w.dynamic.push(Dynamic::ValueFromFile { tag, format, opts });
                self.w.active += 1;
            }
            Some(false) => self.warn(cat!["Tag '", tag, "' is not writable\n"]),
            None => self.warn(cat!["Tag '", tag, "' does not exist\n"]),
        }
    }

    /// Set new values from the tags of a file. Returns false if there was an error.
    ///
    /// @perl main::DoSetFromFile
    fn set_from_file(&mut self, et: &mut ExifTool, file: &PStr, tags: &[SetArg]) -> bool {
        if self.verbose() != 0 {
            self.say(cat!["Setting new values from ", file, "\n"]);
        }
        let src = self.infile(file, true);
        let mut info = et.set_new_values_from_file(src, tags);
        let mut count = info.len();
        let value = |info: &Info, key: &str| info.get(key.as_bytes()).filter(|v| v.truthy()).cloned();
        if let Some(err) = value(&info, "Error") {
            // delete all error and warning tags
            let is_message = |k: &PStr| {
                let rest = k.strip_prefix(b"Error").or(k.strip_prefix(b"Warning"));
                rest.is_some_and(|r| r.first().is_none_or(|&b| !is_word(b)))
            };
            info.retain(|k, _| !is_message(k));
            count = info.len();
            // issue a warning only for the main error
            if !is_suppressed(et, &err.to_pstr()) {
                info.insert("Warning".into(), err);
            }
        } else if value(&info, "Warning").is_some() {
            let more = (1..).take_while(|i| value(&info, &format!("Warning ({i})")).is_some()).count();
            count = count.saturating_sub(1 + more);
        }
        if self.print_errors(et, &info, file) {
            self.fail_write(et, file);
            return false;
        }
        if count == 0 {
            self.warning(et, cat!["No writable tags set from ", file]);
        }
        true
    }
}

/// Writing one file.
impl Command {
    /// Write a file, and print the warnings.
    pub fn write_file(&mut self, et: &mut ExifTool, file: &PStr, orig: &PStr, text: Option<TextFile>) {
        if self.verbose.is_some() {
            self.progress(&self.vout.clone(), cat!["======== ", file]);
        }
        self.set_image_info(et, file, orig);
        let info = error_info(et);
        self.print_errors(et, &info, file);
        // close output text file if necessary
        if let Some(text) = text.filter(|t| t.name.is_some()) {
            et.options.text_out = self.vout.clone();
            if info.get(&b"Error"[..]).is_some_and(Sv::truthy) {
                self.discard_text(et, &text); // erase bad file
            } else {
                text.out.flush();
                set_temporary(Temp::Text, None);
                self.count_text_file(&text);
            }
        }
    }

    /// Count a file that couldn't be written.
    fn fail_write(&mut self, et: &mut ExifTool, file: &PStr) {
        self.efile(et, file, Outcome::Error);
        self.count.bad_written += 1;
    }

    /// Print an error about a file that can't be written.
    fn reject(&mut self, et: &mut ExifTool, msg: impl AsRef<[u8]>, infile: &PStr) -> Done {
        self.warn(msg.as_ref());
        self.fail_write(et, infile);
        Done(false)
    }

    /// Write the new values to a file. Returns true if there was no error.
    ///
    /// @perl main::SetImageInfo
    fn set_image_info(&mut self, et: &mut ExifTool, file: &PStr, orig: &PStr) -> bool {
        // clean up old temporary file if necessary
        if let Some(name) = temporary(Temp::Image) {
            et.unlink(&[name]);
            set_temporary(Temp::Image, None);
        }
        // clear any existing errors or warnings since we check these on return
        et.value.remove(&b"Error"[..]);
        et.value.remove(&b"Warning"[..]);

        let mut job = Job { infile: file.clone(), file: file.clone(), orig: orig.clone(), ..Job::default() };
        let ready = self
            .choose_output(et, &mut job)
            .and_then(|()| self.set_dynamic_values(et, &mut job))
            .and_then(|()| self.choose_file_name(et, &mut job));
        if let Err(Done(ok)) = ready {
            return ok;
        }
        // rewrite the file
        let src = Some(self.infile(&job.file, false)); // (the name is empty for a new file)
        let dest = match &job.out {
            _ if job.is_stdout => Dest::Out(OutFile::stdout()),
            Some(name) => Dest::Path(name.clone()),
            None => Dest::Overwrite,
        };
        let out_type = job.out_type.as_ref().map(PStr::to_text);
        let result = et.write_info(src, dest, out_type.as_deref());
        // create hard link if specified
        if result != 0 && job.links.any() {
            self.make_links(et, job.out.as_ref().unwrap_or(&job.file), &job.links);
        }
        let ok = self.finish_file(et, &job, result);
        if ok || result == 0 {
            set_temporary(Temp::Image, None);
        } // (else a temporary file that couldn't be used is erased later)
        ok
    }

    /// First, try to determine our output file name so we can return quickly if it already
    /// exists. (This test must be delayed until after we set tags from dynamic files if writing
    /// FileName or Directory.)
    fn choose_output(&mut self, et: &mut ExifTool, job: &mut Job) -> Result<(), Done> {
        let Some(format) = self.w.out.clone() else {
            job.is_stdout = job.file == "-";
            return Ok(());
        };
        let mut out: PStr;
        if format == "-" || format.strip_prefix(b"-.").is_some_and(|e| !e.is_empty() && e.iter().all(|&b| is_word(b))) {
            // allow output file type to be specified with "-o -.EXT"
            if format != "-" {
                job.out_type = get_file_type(&format);
            }
            out = "-".into();
            job.is_stdout = true;
        } else {
            out = self.name_for(&format, &job.orig);
            if out.is_empty() {
                self.warn(cat!["Error: Can't create file with zero-length name from ", job.orig, "\n"]);
                return Err(self.fail_create(et, &job.infile));
            }
        }
        if !job.is_stdout && ((et.is_directory(&out) && !self.list_dir) || out.ends_with(b"/")) {
            let name = &job.file[job.file.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1)..];
            out = cat![out, if out.ends_with(b"/") { "" } else { "/" }, name].into();
        } else {
            self.choose_type(et, job, &out)?;
        }
        if !job.is_stdout {
            out = self.next_unused_filename(out, None);
            if et.exists(&out, true) && !self.w.sets_file_name {
                let msg = cat!["Error: '", out, "' already exists - ", job.infile, "\n"];
                return Err(self.reject(et, msg, &job.infile));
            }
        }
        job.out = Some(out);
        Ok(())
    }

    fn fail_create(&mut self, et: &mut ExifTool, file: &PStr) -> Done {
        self.efile(et, file, Outcome::Error);
        self.count.bad_created += 1;
        Done(false)
    }

    /// If the output file has another type than the source, create it only from the metadata.
    fn choose_type(&mut self, et: &mut ExifTool, job: &mut Job, out: &PStr) -> Result<(), Done> {
        let src_type = get_file_type(&job.file);
        if job.out_type.is_none() {
            job.out_type = get_file_type(out);
        }
        let Some(out_type) = job.out_type.clone() else { return Ok(()) };
        if (src_type.as_ref() == Some(&out_type) && out_type != "ICC") || job.file == "-" {
            return Ok(());
        }
        if can_create(&out_type) != Some(true) {
            let what = if src_type.is_some() { "other types" } else { "scratch" };
            // (the script wants to print this only once, but doesn't remember that it did)
            self.warn(cat!["Error: Can't create ", out_type, " files from ", what, "\n"]);
            return Err(self.fail_create(et, &job.infile));
        }
        if job.file.is_empty() {
            return Ok(());
        }
        // restore previous new values
        et.restore_new_values();
        job.restored = true;
        // translate to this type by setting specified tags from file
        let excluded = self.exclude.iter().map(|t| cat!["-", t].into());
        let mut tags: Vec<SetArg> = self.tags.iter().cloned().chain(excluded).map(SetArg::Tag).collect();
        // force some tags to be copied for certain file types
        match &out_type[..] {
            b"ICC" => tags.push(SetArg::Tag("ICC_Profile".into())),
            b"VRD" => tags.push(SetArg::Tag("CanonVRD".into())),
            b"DR4" => tags.push(SetArg::Tag("CanonDR4".into())),
            _ => {}
        }
        // assume "-tagsFromFile @" unless -tagsFromFile already specified
        // (the lists aren't empty if -tagsFromFile was used)
        let same_file = self.w.set_tags.get(&b"@"[..]);
        if self.w.set_tags.is_empty() || (!tags.is_empty() && same_file.is_none()) {
            if !self.set_from_file(et, &job.file.clone(), &tags) {
                return Err(Done(false));
            }
        } else if !tags.is_empty() {
            // add orphaned tags to existing "-tagsFromFile @" for this file only
            tags.extend(same_file.into_iter().flatten().cloned());
            job.tags_from_src = Some(tags);
        }
        // all done with source file -- create from meta information alone
        job.file = PStr::EMPTY;
        Ok(())
    }

    /// Set new values that depend on the file.
    fn set_dynamic_values(&mut self, et: &mut ExifTool, job: &mut Job) -> Result<(), Done> {
        if self.w.dynamic.is_empty() {
            return Ok(());
        }
        // restore previous values if necessary
        if !job.restored {
            et.restore_new_values();
        }
        let mut used = HashMap::new();
        for value in self.w.dynamic.clone() {
            match value {
                Dynamic::TagsFromFile(format) => {
                    let is_src = format == "@";
                    let file = if is_src {
                        job.orig.clone()
                    } else {
                        let Some(file) = self.format_name(&format, &job.orig, &TagParts::default()) else {
                            self.fail_write(et, &job.infile);
                            return Err(Done(false));
                        };
                        file
                    };
                    let from_src = job.tags_from_src.as_ref().filter(|_| is_src);
                    let tags = self.tags_to_copy(&format, &mut used, from_src);
                    // set new values from file
                    if !self.set_from_file(et, &file, &tags) {
                        return Err(Done(false));
                    }
                }
                Dynamic::ValueFromFile { tag, format, opts } => {
                    // a dynamic file containing a simple tag value
                    let file = self.format_name(&format, &job.orig, &TagParts::default());
                    let mut count = 0;
                    if let Some((file, data)) = file.and_then(|f| self.slurp_file(et, &f).map(|data| (f, data))) {
                        if self.verbose() != 0 {
                            self.say(cat!["Reading ", tag, " from ", file, "\n"]);
                        }
                        let msg;
                        (count, msg) = et.set_new_value(&tag, data, &opts);
                        if let Some(msg) = msg {
                            self.warn(cat![msg, "\n"]);
                        }
                    }
                    if count == 0 {
                        // remove this tag if we couldn't set it properly
                        let opts =
                            SetOpts { replace: Some(2), protect_saved: opts.protect_saved, ..SetOpts::default() };
                        et.set_new_value_or_warn(&tag, Sv::Undef, &opts);
                    }
                }
                Dynamic::Database => {
                    if !self.set_from_database(et, &job.file) {
                        return Err(Done(false));
                    }
                }
            }
        }
        Ok(())
    }

    /// Determine the names of the output file and of links from the new values. If the content of
    /// the file doesn't change, then everything is done here.
    fn choose_file_name(&mut self, et: &mut ExifTool, job: &mut Job) -> Result<(), Done> {
        if job.is_stdout {
            self.set_binary_stdout();
            return Ok(());
        }
        let mut new = |tag: &str| et.get_new_values(tag).first().map(Sv::to_pstr);
        // get names of links if we are creating any
        let name = |fmt: Option<PStr>| fmt.and_then(|f| self.format_name(&f, &job.orig, &TagParts::default()));
        job.links = Links { hard: name(new("HardLink")), symbolic: name(new("SymLink")), test: new("TestName") };
        // determine what our output file name should be
        let mut new_name = new("FileName");
        let new_dir = new("Directory");
        if new_name.take_if(|n| n.is_empty()).is_some() {
            self.warning(et, cat!["New file name is empty - ", job.infile]);
        }
        if let Some(test) = &job.links.test {
            let err = if job.out.is_some() {
                "The -o option shouldn't be used with TestFile"
            } else if new_name.is_some() || new_dir.is_some() {
                "You shouldn't write FileName or Directory with TestFile"
            } else {
                ""
            };
            if !err.is_empty() {
                return Err(self.reject(et, cat!["Error: ", err, " - ", job.infile, "\n"], &job.infile));
            }
            let mut test = self.name_for(test, &job.orig);
            if !job.file.is_empty() {
                test = get_new_file_name(&job.file, &test);
            }
            job.links.test = Some(test);
        }
        if new_name.is_some() || new_dir.is_some() || (self.w.sets_file_name && job.out.is_some()) {
            self.change_file_name(et, job, new_name, new_dir)?;
        }
        if let Some(out) = &job.out {
            if self.verbose.is_some() {
                self.say(cat!["'", job.infile, "' --> '", out, "'\n"]);
            }
            // create output directory if necessary
            self.create_directory(et, out);
            // set temporary file (automatically erased on abnormal exit)
            if self.w.out.is_some() {
                set_temporary(Temp::Image, Some(out.clone()));
            }
        }
        if temporary(Temp::Image).is_none() {
            self.write_pseudo_tags(et, job)?;
            if job.out.is_none() || job.same_file.is_some() {
                // write to a truly temporary file
                let out: PStr = cat![job.file, "_exiftool_tmp"].into();
                if et.exists(&out, false) {
                    let msg = cat!["Error: Temporary file already exists: ", out, "\n"];
                    return Err(self.reject(et, msg, &job.infile));
                }
                job.out = Some(out);
                job.is_temporary = true;
            }
            // new output file is temporary until we know it has been written properly
            set_temporary(Temp::Image, job.out.clone());
        }
        Ok(())
    }

    /// Apply the new values of FileName and Directory to the name of the output file.
    fn change_file_name(
        &mut self,
        et: &mut ExifTool,
        job: &mut Job,
        new_name: Option<PStr>,
        new_dir: Option<PStr>,
    ) -> Result<(), Done> {
        if let Some(name) = new_name.filter(|n| is_true(n)) {
            let name = self.name_for(&name, &job.orig);
            if let Some(mut out) = job.out.take() {
                if !job.file.is_empty() {
                    out = get_new_file_name(&job.file, &out);
                }
                job.out = Some(get_new_file_name(&out, &name));
            } else if !job.file.is_empty() {
                job.out = Some(get_new_file_name(&job.file, &name));
            }
        }
        if let Some(dir) = new_dir.filter(|d| is_true(d)) {
            let dir = self.name_for(&dir, &job.orig);
            job.out = Some(get_new_file_name(job.out.as_ref().unwrap_or(&job.file), &dir));
        }
        let out = self.next_unused_filename(job.out.take().unwrap_or_default(), Some(&job.infile));
        if et.exists(&out, true) {
            if job.infile == out {
                return Ok(()); // not changing the file name after all
            }
            // (allow for case-insensitive filesystems)
            if !et.is_same_file(&job.infile, &out) {
                let msg = cat!["Error: '", out, "' already exists - ", job.infile, "\n"];
                return Err(self.reject(et, msg, &job.infile));
            }
            job.same_file = Some(out.clone()); // same file, but the name has a different case
        }
        job.out = Some(out);
        Ok(())
    }

    /// Quickly rename the file and/or set its date if this is all we are doing.
    fn write_pseudo_tags(&mut self, et: &mut ExifTool, job: &mut Job) -> Result<(), Done> {
        // count the number of tags and pseudo-tags we are writing
        let (mut count, pseudo) = et.count_new_values();
        if count != pseudo && et.is_directory(&job.file) {
            if self.verbose.is_some() {
                self.say(cat!["Can't write real tags to a directory - ", job.infile, "\n"]);
            }
            count = pseudo;
        }
        if et.exists(&job.file, false) {
            if count == 0 {
                // no need to write if no tags set
                if self.verbose.is_some() {
                    self.say(cat!["Nothing changed in ", job.file, "\n"]);
                }
                self.efile(et, &job.infile, Outcome::Unchanged);
                self.count.same += 1;
                return Err(Done(true));
            }
        } else if can_create(&job.file) == Some(true) {
            if count == pseudo {
                // no need to write if no real tags
                self.warn(cat!["Error: Nothing to write - ", job.file, "\n"]);
                self.efile(et, &job.infile, Outcome::Unchanged);
                self.count.bad_written += 1;
                return Err(Done(false));
            }
            if job.out.is_none() {
                // create file from scratch
                job.out = Some(std::mem::take(&mut job.file));
            }
        } else {
            // file doesn't exist, and we can't create it
            let done = self.reject(et, cat!["Error: File not found - ", job.file, "\n"], &job.infile);
            self.file_not_found(&job.file);
            return Err(done);
        }
        if count != pseudo {
            return Ok(());
        }
        let mut results = [0; 4];
        if let Some(out) = &job.out {
            results[0] = et.set_file_name(&job.file, Some(out), None, None);
            if results[0] > 0 {
                job.file = et.str("NewName"); // continue with new name if changed
            }
        }
        if results[0] >= 0 {
            results[1] = et.set_file_modify_date(&job.file, None, Some("FileCreateDate"), false);
            results[2] = et.set_file_modify_date(&job.file, None, None, false);
            results[3] = et.set_system_tags(&job.file);
        }
        if results.iter().any(|&r| r > 0) {
            self.count_written(et, &job.infile);
        } else if results.iter().any(|&r| r < 0) {
            self.fail_write(et, &job.infile);
            return Err(Done(false));
        } else {
            self.efile(et, &job.infile, Outcome::Unchanged);
            self.count.same += 1;
        }
        if job.links.any() {
            self.make_links(et, &job.file, &job.links);
        }
        Err(Done(true))
    }

    /// Count a file that was updated.
    fn count_written(&mut self, et: &mut ExifTool, infile: &PStr) {
        self.efile(et, infile, Outcome::Updated);
        self.count.written += 1;
    }

    /// Replace the original by the new file, or delete it if writing failed. `result` is 1 if the
    /// file was written, 2 if there were no changes, and 0 if there was an error.
    fn finish_file(&mut self, et: &mut ExifTool, job: &Job, result: i64) -> bool {
        // get file time if preserving it
        let mut times = None;
        let preserve = self.w.preserve_time;
        if preserve != PreserveTime::No && !job.file.is_empty() && result != 0 {
            let time = et.get_file_time(&job.file);
            // don't override date/time values written by the user
            let written = |et: &ExifTool, tag: &str| et.w.written.get(tag.as_bytes()).is_some_and(|n| *n != 0);
            let created = time.map(|t| t.2).filter(|_| !written(et, "FileCreateDate"));
            if preserve == PreserveTime::All && !written(et, "FileModifyDate") {
                times = Some([time.map(|t| t.0), time.map(|t| t.1), created]);
            } else if created.is_some() {
                times = Some([None, None, created]); // only preserve FileCreateDate
            }
        }
        let temp = temporary(Temp::Image);
        match result {
            1 => return self.finish_written(et, job, temp, times),
            0 => {
                self.fail_write(et, &job.infile);
                et.unlink(temp.as_slice());
                return false;
            }
            _ => {}
        }
        self.efile(et, &job.infile, Outcome::Unchanged);
        if job.is_temporary || self.w.no_copy {
            // just erase the temporary file since no changes were made
            et.unlink(temp.as_slice());
            self.count.same += 1;
        } else {
            if let Some([a, m, c]) = times {
                match &job.out {
                    Some(out) if !job.is_stdout => et.set_file_time(out, a, m, c, false),
                    _ => et.set_stdout_time(a, m, c),
                };
            }
            if self.w.overwrite != Overwrite::No && et.unlink(std::slice::from_ref(&job.file)) == 0 {
                self.warn(cat!["Error erasing original ", job.file, "\n"]);
            }
            self.count.copied += 1;
        }
        if self.verbose.is_some() {
            self.say(cat!["Nothing changed in ", job.file, "\n"]);
        }
        true
    }

    /// Finish a file which was written successfully. Returns false if there was an error.
    fn finish_written(
        &mut self,
        et: &mut ExifTool,
        job: &Job,
        temp: Option<PStr>,
        times: Option<[Option<f64>; 3]>,
    ) -> bool {
        let Some(temp) = temp else {
            self.count_written(et, &job.infile);
            return true;
        };
        if !et.exists(&job.file, false) {
            // this file was created from scratch, not edited
            self.efile(et, &job.infile, Outcome::Created);
            self.count.created += 1;
            return true;
        }
        // preserve the original file times
        if let Some([a, m, c]) = times {
            et.set_file_time(&temp, a, m, c, false);
        }
        if job.is_temporary {
            return self.replace_original(et, job, &temp, times);
        }
        if self.w.overwrite != Overwrite::No {
            // erase original file
            self.efile(et, &job.infile, Outcome::Updated);
            if et.unlink(std::slice::from_ref(&job.file)) == 0 {
                self.warn(cat!["Error erasing original ", job.file, "\n"]);
            }
            self.count.written += 1;
        } else {
            self.efile(et, &job.infile, Outcome::Created);
            self.count.created += 1;
        }
        true
    }

    /// Put the temporary file in the place of the original.
    fn replace_original(
        &mut self,
        et: &mut ExifTool,
        job: &Job,
        temp: &PStr,
        times: Option<[Option<f64>; 3]>,
    ) -> bool {
        let file = &job.file;
        // preserve original file attributes if possible
        et.copy_file_attrs(file, temp);
        // move original out of the way
        let original: PStr = cat![file, "_original"].into();
        if self.w.overwrite == Overwrite::No && !et.exists(&original, false) {
            // rename the file and check again to be sure the file doesn't exist
            // (in case, say, the filesystem truncated the file extension)
            if !et.rename_file(file, &original) || et.exists(file, false) {
                self.error(cat!["Error renaming ", file, "\n"]);
                return false;
            }
        }
        if self.w.overwrite == Overwrite::InPlace {
            return self.overwrite_in_place(et, job, temp, times);
        }
        let dest = job.same_file.as_ref().unwrap_or(file);
        // simply rename temporary file to replace original
        // (if we didn't already rename it to add "_original")
        if et.rename_file(temp, dest) {
            self.count_written(et, &job.infile);
            return true;
        }
        set_temporary(Temp::Image, None); // (avoid deleting file if we get interrupted)
        // unlink may fail if already renamed or no permission
        let deleted = et.unlink(std::slice::from_ref(file)) != 0;
        // try renaming again now that the target has been deleted
        if deleted && et.rename_file(temp, dest) {
            self.count_written(et, &job.infile);
            return true;
        }
        self.warn(cat!["Error renaming temporary file to ", dest, "\n"]);
        self.fail_write(et, &job.infile);
        if !deleted {
            et.unlink(std::slice::from_ref(temp));
        } // (else don't delete the temporary file because it is all we have left)
        true
    }

    /// Copy the temporary file over top of the original to preserve attributes. Returns false if
    /// there was an error that leaves the temporary file as the only good copy.
    fn overwrite_in_place(
        &mut self,
        et: &mut ExifTool,
        job: &Job,
        temp: &PStr,
        times: Option<[Option<f64>; 3]>,
    ) -> bool {
        let file = &job.file;
        let Ok(new) = et.open(temp, Mode::Read) else {
            self.error(cat!["Error opening ", temp, "\n"]);
            return false;
        };
        // temporarily disable CTRL-C during this critical operation
        let _critical = signals::Critical::begin();
        set_temporary(Temp::Image, None); // handle deletion of temporary file ourself
        let Ok(orig) = et.open(file, Mode::Update) else {
            self.warn(cat!["Error opening ", file, " for writing\n"]);
            self.fail_write(et, &job.infile);
            et.unlink(std::slice::from_ref(temp));
            return true;
        };
        if copy_over(new, orig).is_err() {
            self.warn(cat!["Couldn't overwrite in place - ", file, "\n"]);
            let renamed = et.rename_file(temp, file)
                || (et.unlink(std::slice::from_ref(file)) != 0 && et.rename_file(temp, file));
            if !renamed {
                self.error(cat!["Error renaming ", temp, " to ", file, "\n"]);
                return false;
            }
        } else {
            let [a, m, c] = times.unwrap_or_default();
            et.set_file_modify_date(file, c.map(Sv::from), Some("FileCreateDate"), true);
            et.set_file_modify_date(file, m.map(Sv::from), Some("FileModifyDate"), true);
            et.unlink(std::slice::from_ref(temp));
            if times.is_some() {
                et.set_file_time(file, a, m, c, false);
                // save time to set it later again to patch OS X 10.6 bug
                self.w.times.insert(file.clone(), [a, m, c]);
            }
        }
        self.count_written(et, &job.infile);
        true
    }

    /// Create links, and print the name that the file would get with TestName.
    ///
    /// @perl main::DoHardLink
    fn make_links(&mut self, et: &mut ExifTool, src: &PStr, links: &Links) {
        if let Some(name) = &links.hard {
            let name = self.next_unused_filename(name.clone(), None);
            if et.set_file_name(src, Some(&name), Some("Link"), None) > 0 {
                self.count.hard_links += 1;
            } else {
                self.count.bad_hard_links += 1;
            }
        }
        if let Some(name) = &links.symbolic {
            let name = self.next_unused_filename(name.clone(), None);
            if et.set_file_name(src, Some(&name), Some("SymLink"), None) > 0 {
                self.count.sym_links += 1;
            } else {
                self.count.bad_sym_links += 1;
            }
        }
        if let Some(name) = &links.test {
            let name = self.next_unused_filename(name.clone(), Some(src));
            let used = self.w.used_names.get(&name).copied();
            if used == Some(true) {
                et.warn(cat!["File '", name, "' would exist"]);
            } else if et.set_file_name(src, Some(&name), Some("Test"), used) == 1 {
                self.w.used_names.insert(name, true);
                self.w.used_names.insert(src.clone(), false);
            }
        }
    }
}

/// Copy a file over an existing file, which may be longer.
fn copy_over(mut new: std::fs::File, mut orig: std::fs::File) -> std::io::Result<()> {
    let mut buf = vec![0; 65536];
    loop {
        let n = new.read(&mut buf)?;
        if n == 0 {
            break;
        }
        orig.write_all(&buf[..n])?;
    }
    let size = orig.stream_position()?;
    orig.set_len(size)
}

/// Remove "+" or "-" at the end of a tag name, and set the option for it. Returns the sign.
fn take_sign(tag: &mut PStr, opts: &mut SetOpts) -> Option<u8> {
    // (the last one is a dash as it is found in text copied from the documentation)
    for (sign, len) in [("+", 1), ("-", 1), ("\u{2212}", 3)] {
        if tag.ends_with(sign.as_bytes()) {
            *tag = tag.slice(..tag.len() - len);
            if sign == "+" {
                opts.add_value = 1;
            } else {
                opts.del_value = 1;
            }
            return sign.bytes().next();
        }
    }
    None
}

/// Replace C-style escape sequences: "\xHH", "\n", "\t"...
fn unescape_c(val: &[u8]) -> PStr {
    let mut out: Vec<u8> = Vec::with_capacity(val.len());
    let mut rest = val;
    while let Some(i) = rest.iter().position(|&b| b == b'\\') {
        out.extend_from_slice(&rest[..i]);
        rest = &rest[i + 1..];
        let hex = rest.get(1..3).filter(|d| rest[0] == b'x' && d.iter().all(u8::is_ascii_hexdigit));
        if let Some(b) = hex.and_then(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 16).ok()) {
            out.push(b);
            rest = &rest[3..];
            continue;
        }
        let Some((&c, after)) = rest.split_first() else {
            out.push(b'\\'); // (at the end)
            break;
        };
        rest = after;
        out.push(match c {
            b'a' => 7,
            b'b' => 8,
            b'f' => 12,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'0' => 0,
            c => c,
        });
    }
    out.extend_from_slice(rest);
    out.into()
}

/// Does a tag refer to the group of an alternate file (`/\bfile\d+:/i`)?
fn has_file_group(tag: &[u8]) -> bool {
    let lower = tag.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(i) = find(&lower[pos..], b"file") {
        let start = pos + i;
        let (digits, rest) = super::bytes::split_digits(&lower[start + 4..]);
        if (start == 0 || !is_word(lower[start - 1])) && !digits.is_empty() && rest.starts_with(b":") {
            return true;
        }
        pos = start + 4;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_signs() {
        let sign = |tag: &str| {
            let mut tag = PStr::from(tag);
            let mut opts = SetOpts::default();
            let sign = take_sign(&mut tag, &mut opts);
            (tag.to_text().into_owned(), sign, opts.add_value, opts.del_value)
        };
        assert_eq!(sign("Keywords"), ("Keywords".into(), None, 0, 0));
        assert_eq!(sign("Keywords+"), ("Keywords".into(), Some(b'+'), 1, 0));
        assert_eq!(sign("Keywords-"), ("Keywords".into(), Some(b'-'), 0, 1));
        assert_eq!(sign("Keywords\u{2212}"), ("Keywords".into(), Some(0xe2), 0, 1));
    }

    #[test]
    fn escape_sequences() {
        // (results from the script)
        assert_eq!(unescape_c(br"a\nb\x41\q\\x41\x4"), "a\nbAq\\x41x4");
        assert_eq!(unescape_c(br"\0\t\\\x7e\"), "\0\t\\~\\");
    }

    #[test]
    fn file_groups() {
        assert!(has_file_group(b"Artist<File1:Artist"));
        assert!(has_file_group(b"x<$file12:Artist"));
        assert!(!has_file_group(b"File:FileName"));
        assert!(!has_file_group(b"myfile1:Artist"));
    }
}
