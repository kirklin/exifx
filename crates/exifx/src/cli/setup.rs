// SPDX-License-Identifier: GPL-3.0-or-later
//! What follows the arguments: check the combination of options, and set everything that depends
//! on more than one of them.

use super::args::{load_module, Parsed};
use super::bytes::cat;
use super::names::{abs_path, clean_filename};
use super::read::image_info;
use super::state::*;
use crate::engine::files::Mode;
use crate::engine::out::OutFile;
use crate::engine::{convert, filetype, table, ExifTool};
use crate::perl::{num, PStr, Sv};
use std::cmp::Ordering;
use std::collections::HashMap;

/// Names of the character sets in the header of an XML file
/// (see <http://www.iana.org/assignments/character-sets>).
const XML_CHARSETS: [(&str, &str); 11] = [
    ("UTF8", "UTF-8"),
    ("Latin", "windows-1252"),
    ("Latin2", "windows-1250"),
    ("Cyrillic", "windows-1251"),
    ("Greek", "windows-1253"),
    ("Turkish", "windows-1254"),
    ("Hebrew", "windows-1255"),
    ("Arabic", "windows-1256"),
    ("Baltic", "windows-1257"),
    ("Vietnam", "windows-1258"),
    ("MacRoman", "macintosh"),
];

impl Command {
    /// Get ready for processing the files, after all arguments are known.
    pub fn set_up(&mut self, app: &App, et: &mut ExifTool, parsed: Parsed) -> Step {
        // set "OK" UserParam based on result of last command
        et.set_option("UserParam", if app.prev_status == 0 { "OK=1" } else { "OK=" });
        // set verbose output to STDERR if output could be to console
        if self.src_stdin && (self.is_writing() || !self.w.new_values.is_empty()) {
            self.vout = OutFile::stderr();
        }
        if self.vout.is_stderr() {
            et.options.text_out = self.vout.clone();
        }
        // change default EXIF string encoding if MWG used
        if parsed.use_mwg && et.option("CharsetEXIF").is_undef() {
            et.set_option("CharsetEXIF", "UTF8");
        }
        // allow geolocation without input file if set to a position
        if self.files.is_empty() && !self.w.has_output() && self.w.new_values.is_empty() {
            let place = et.option("Geolocation");
            if place.truthy() && !place.str_eq("1") {
                // use undocumented feature to input JSON file directly from command line
                self.files.push("@JSON:{}".into());
                self.geo_only = true;
            }
        }
        // print help
        let has_tags = !self.tags.is_empty() && !self.w.has_output();
        if !has_tags && self.files.is_empty() && self.w.new_values.is_empty() && !self.geo_only {
            if self.used_wildcards {
                return self.stop("No matching files\n");
            }
            if self.w.has_output() {
                return self.stop("Nothing to write\n");
            }
            if !app.helped {
                super::help::show_manual();
            }
            return Err(Abort);
        }
        self.check_options()?;
        self.set_single_output(et)?;
        self.set_format_options(et);
        self.set_structured_format(et);
        if self.arg_format {
            self.format = 3;
            if self.show_group.is_some() {
                self.all_group = Some(true);
            }
        }
        // can't do anything if no file specified
        if self.files.is_empty() {
            if !self.w.has_output() {
                return self.stop(if self.used_wildcards { "No matching files\n" } else { "No file specified\n" });
            }
            self.files.push(PStr::EMPTY); // create file from nothing
        }
        for file in &mut self.files {
            *file = clean_filename(std::mem::take(file)); // change to forward slashes if necessary
        }
        self.set_verbose(et);
        self.set_new_values(et, parsed)?;
        self.multi_file = self.files.len() > 1;
        if !self.exclude.is_empty() {
            et.set_option("Exclude", Sv::list(self.exclude.iter().map(Sv::from).collect()));
        }
        self.set_binary_output(et);
        // sort by groups to look nicer depending on options
        if let Some(families) = &self.show_group {
            let is_list = !self.tags.is_empty() && (self.group_for_all() || self.csv.is_some());
            if !is_list && self.sort != Some(false) {
                et.set_option("Sort", format!("Group{families}"));
            }
        }
        if let Some(format) = self.text_out.format.take() {
            let format = clean_filename(format); // make all forward slashes
            // add '.' before output extension if necessary
            let is_ext = !format.iter().any(|b| b".%".contains(b)) && self.text_out.per_tag.is_none();
            self.text_out.format = Some(if is_ext { cat![".", format].into() } else { format });
        }
        self.set_writable_types()?;
        // initialize alternate encoding flag
        let charset = et.options.charset.to_pstr();
        // set flag to fix description lengths if necessary
        self.count_columns = charset == "UTF8" && !et.options.lang.str_eq("en");
        self.alt_charset = Some(charset).filter(|c| *c != "UTF8");
        self.order_files(et);
        self.complete_database(et);
        Ok(())
    }

    /// Print an error message, and end the command.
    pub fn stop(&mut self, msg: impl AsRef<[u8]>) -> Step {
        self.error(msg.as_ref());
        Err(Abort)
    }

    /// Reject options that can't be combined.
    fn check_options(&mut self) -> Step {
        // do sanity check on -delete_original and -restore_original
        if let Some(what) = self.originals {
            let is_delete = matches!(what, Originals::Delete { .. });
            if self.w.new_values.is_empty() && !self.tags.is_empty() {
                let verb = if is_delete { "deleting" } else { "restoring from" };
                return self.stop(format!("Can't specify tags when {verb} originals\n"));
            }
            if !self.w.new_values.is_empty() {
                if is_delete {
                    self.error("Can't use -delete_original when writing.\n");
                    return self.stop("Maybe you meant -overwrite_original ?\n");
                }
                return self.stop("It makes no sense to use -restore_original when writing\n");
            }
        }
        if self.w.overwrite == Overwrite::InPlace && self.w.has_output() {
            return self.stop("Can't overwrite in place when -o option is used\n");
        }
        let is_special = self.csv.is_some()
            || self.json.is_some()
            || !self.print_format.is_empty()
            || self.tab_format
            || self.xml
            || self.plot.is_some()
            || (self.verbose() != 0 && self.html != Html::No);
        if is_special && (self.is_tag_output() || self.diff.is_some()) {
            let opt = if self.is_tag_output() { "-W" } else { "-diff" };
            return self.stop(format!("Sorry, {opt} may not be combined with -csv, -htmlDump, -j, -p, -t or -X\n"));
        }
        Ok(())
    }

    /// Settings for formats that combine the information of all files (CSV and plots).
    fn set_single_output(&mut self, et: &mut ExifTool) -> Step {
        if self.csv == Some(Database::Csv) && !self.is_writing() {
            self.json = None; // (not compatible)
            self.text_out.single = self.text_out.format.take();
            if self.binary == Binary::Raw {
                self.binary = Binary::Encoded;
                self.charset.get_or_insert_with(|| "default".into());
            }
            if !self.print_format.is_empty() {
                self.warn("The -csv option has no effect when -p is used\n");
                self.csv = None;
            }
            if self.charset.is_some() {
                load_module("XMP");
            }
        }
        if self.plot.is_some() {
            if let Some(format) = self.text_out.format.take() {
                self.text_out.single = Some(format);
            }
        }
        let Some(name) = self.text_out.single.clone() else { return Ok(()) };
        if self.text_out.overwrite > 1 {
            self.text_out.single = None;
            return self.stop("Can not append to multi-file output format\n");
        }
        if self.text_out.overwrite == 0 && et.exists(&name, true) {
            self.text_out.single = None;
            return self.stop(cat!["Output file ", name, " already exists\n"]);
        }
        // make sure we can write the output text file before processing all input files
        self.create_directory(et, &name); // create directory if necessary
        if et.open(&name, Mode::Write).is_err() {
            self.text_out.single = None;
            return self.stop(cat!["Error creating ", name, "\n"]);
        }
        et.unlink(&[name]); // (this was just a test)
        Ok(())
    }

    /// Set the options for escaping, sorting and structures.
    fn set_format_options(&mut self, et: &mut ExifTool) {
        if self.escape_html || self.json.is_some() {
            // must be UTF8 for HTML conversion and JSON output
            if self.json.is_some() {
                et.set_option("Charset", "UTF8");
            }
            // use Escape option to do our HTML escaping unless XML output
            if self.escape_html && !self.xml {
                et.set_option("Escape", "HTML");
            }
        } else if self.escape_xml && !self.xml {
            et.set_option("Escape", "XML");
        }
        if self.sort == Some(true) {
            // (note that -csv sorts alphabetically by default anyway if more than 1 file)
            let by_name =
                self.format > 0 || self.xml || self.json.is_some() || self.csv.is_some() || self.plot.is_some();
            let sort = if by_name { "Tag" } else { "Descr" };
            et.set_option("Sort", sort);
            et.set_option("Sort2", sort);
        }
        // (this may also be set by the API option)
        self.structured = et.option("Struct").truthy();
        if self.structured {
            table::require("Image/ExifTool/XMPStruct.pl");
        }
    }

    /// Set up for RDF/XML, JSON and PHP output formats.
    fn set_structured_format(&mut self, et: &mut ExifTool) {
        if let Some(plot) = &mut self.plot {
            self.join_lists = false;
            et.set_option("ListJoin", Sv::Undef);
            plot.settings(&et.option("Plot"));
        } else if self.xml {
            load_module("XMP"); // for EscapeXML()
            // switch to UTF-8 if we don't have a standard encoding name
            let charset = et.options.charset.to_text();
            let known = XML_CHARSETS.iter().find(|(name, _)| *name == charset);
            let (name, encoding) = known.unwrap_or(&XML_CHARSETS[0]);
            if known.is_none() {
                et.set_option("Charset", *name);
            }
            // set file header/trailer for XML output
            self.header = format!(
                "<?xml version='1.0' encoding='{encoding}'?>\n\
                 <rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n"
            )
            .into();
            self.trailer = "</rdf:RDF>\n".into();
            // extract as a list unless short output format
            if self.format > 0 {
                self.join_lists = true;
            }
            if !self.join_lists {
                et.set_option("ListJoin", Sv::Undef);
            }
            self.show_group = Some("1".into()); // always show group 1
            self.all_group = Some(true);
            // binary data is encoded in the XML
            if self.binary == Binary::Raw {
                self.binary = if self.format > 0 { Binary::Off } else { Binary::Encoded };
            }
            self.set_table_format();
        } else if let Some(json) = self.json {
            let (header, trailer) = match json {
                Json::Json => ("[", "]\n"),
                Json::Php => ("Array(", ");\n"),
            };
            self.header = header.into();
            self.trailer = trailer.into();
            if self.binary == Binary::Raw {
                self.binary = Binary::Encoded;
            }
            if !self.join_lists {
                et.set_option("ListJoin", Sv::Undef);
            }
            self.set_table_format();
        } else if self.structured {
            et.set_option("ListJoin", Sv::Undef);
        } else {
            self.join_lists = true; // join lists for all other unstructured output formats
        }
    }

    /// The `-t` option adds information about the tag tables to structured formats.
    fn set_table_format(&mut self) {
        if self.tab_format {
            self.show_id.get_or_insert(IdFormat::Decimal);
        }
    }

    /// Set the Verbose and HtmlDump options.
    fn set_verbose(&mut self, et: &mut ExifTool) {
        match self.verbose {
            None => {}
            // auto-flush output when -v0 is used
            Some(0) => OutFile::stdout().set_autoflush(),
            Some(verbose) => {
                self.no_output = self.tags.is_empty() && self.exclude.is_empty() && !self.is_tag_output();
                if !self.is_tag_output() {
                    self.binary = Binary::Off; // disable conflicting option
                }
                if self.html != Html::No {
                    self.html = Html::Dump;
                    et.set_option("HtmlDump", verbose);
                } else if !self.is_tag_output() {
                    et.set_option("Verbose", verbose);
                }
            }
        }
    }

    /// Set the options for printing binary data without anything else (`-b`).
    fn set_binary_output(&mut self, et: &mut ExifTool) {
        if self.html != Html::No {
            self.binary = Binary::Off;
        }
        if self.binary != Binary::Raw {
            return;
        }
        self.format = 99; // shortest possible output format
        et.set_option("PrintConv", 0);
        if self.text_out.format.is_none() && !self.binary_stdout {
            self.set_binary_stdout();
            self.vout = OutFile::stderr();
            et.options.text_out = self.vout.clone();
        }
        // disable conflicting options
        self.show_group = None;
    }

    /// Determine if we should scan for only writable files.
    fn set_writable_types(&mut self) -> Step {
        let Some(out) = self.w.out.clone().filter(PStr::truthy) else {
            if self.is_writing() || self.originals.is_some() {
                self.scan_writable = Some(Writable::Any);
            }
            return Ok(());
        };
        if let Some(mut file_type) = filetype::get_file_type(&out) {
            // (must test original file name because we can write .webp but not other RIFF types)
            match filetype::can_write(&out) {
                Some(true) => {}
                result => {
                    if result == Some(false) {
                        file_type = filetype::get_file_extension(&out).unwrap_or(out.to_ascii_uppercase().into());
                    }
                    return self.stop(cat!["Can't write ", file_type, " files\n"]);
                }
            }
            // (metadata of any supported file may be written to a new file of this type)
            if filetype::can_create(&file_type) != Some(true) {
                self.scan_writable = Some(Writable::Type(file_type));
            }
        } else {
            self.scan_writable = Some(Writable::Any);
        }
        self.w.active = self.w.active.max(1); // set writing flag
        Ok(())
    }

    /// Sort input files if specified, and count them for progress messages.
    fn order_files(&mut self, et: &mut ExifTool) {
        if !self.file_order.is_empty() {
            let mut files = Vec::new();
            self.process_files(et, Some(&mut files));
            self.files = self.sort_files(et, files);
        } else if self.progress.show.is_some() {
            // expand FILE argument to count the number of files to process
            let mut files = Vec::new();
            self.process_files(et, Some(&mut files));
            self.files = files;
        }
        if self.progress.show.is_some() {
            self.progress.max = Some(self.files.len() as i64);
        }
    }

    /// Sort files by the values of some tags (`-fileOrder`).
    fn sort_files(&mut self, et: &ExifTool, mut files: Vec<PStr>) -> Vec<PStr> {
        let mut tool = ExifTool::new();
        if let Some(fast) = self.file_order_fast.filter(|f| *f != 0) {
            tool.set_option("FastScan", fast);
        }
        tool.set_option("PrintConv", et.option("PrintConv"));
        tool.set_option("Duplicates", 0);
        // a leading dash reverses the order
        let order: Vec<(PStr, bool)> = self
            .file_order
            .iter()
            .map(|t| t.strip_prefix(b"-").map_or((t.clone(), false), |t| (t.into(), true)))
            .collect();
        let mut keys: HashMap<PStr, Vec<SortKey>> = HashMap::new();
        for file in &files {
            let mut tags: Vec<PStr> = order.iter().map(|(t, _)| t.clone()).collect();
            let info = image_info(&mut tool, self.infile(file, true), &mut tags, &[]);
            keys.insert(file.clone(), tags.iter().map(|t| SortKey::new(info.get(t))).collect());
        }
        let missing = SortKey::new(None);
        files.sort_by(|a, b| {
            let compare = |(i, (_, reverse)): (usize, &(PStr, bool))| {
                let key = |f: &PStr| keys.get(f).and_then(|k| k.get(i)).unwrap_or(&missing);
                let cmp = key(a).cmp(key(b));
                if *reverse { cmp.reverse() } else { cmp }
            };
            let cmp = order.iter().enumerate().map(compare).find(|c| c.is_ne());
            cmp.unwrap_or_else(|| a.cmp(b)) // default to sort by name
        });
        files
    }

    /// Store duplicate database information under absolute path and with standardized case.
    fn complete_database(&mut self, et: &ExifTool) {
        let entries: Vec<(PStr, Sv)> = self.w.database.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (name, tags) in entries {
            let db = &mut self.w.database;
            // allow for backslashes in SourceFile
            let name = if name.contains(&b'\\') {
                let name: PStr = super::bytes::replace(&name, b"\\", b"/").into();
                db.insert(name.clone(), tags.clone());
                name
            } else {
                name
            };
            // (the script means the name in lower case, but this is the word "lc", so a file with
            // this name gets the tags of the first entry)
            db.entry("lc".into()).or_insert_with(|| tags.clone());
            // (don't convert the file name here, so the path may be a mix of encodings)
            let path = abs_path(&name, &et.options.windows_long_path);
            let note = match path {
                Some(path) => {
                    db.entry(path.clone()).or_insert_with(|| tags.clone());
                    db.entry(path.to_ascii_lowercase().into()).or_insert(tags);
                    cat!["full path: '", path, "'"]
                }
                None => b"no full path".to_vec(),
            };
            if self.verbose() > 1 {
                self.say(cat!["Imported entry for '", name, "' (", note, ")\n"]);
            }
        }
    }
}

/// Value of a tag for sorting files.
enum SortKey {
    /// (numbers come first)
    Number(Sv),
    Text(PStr),
}

impl SortKey {
    fn new(val: Option<&Sv>) -> SortKey {
        // (files without this tag come last)
        let Some(val) = val.filter(|v| v.is_defined()) else { return SortKey::Text("~".into()) };
        let mut n = val.clone();
        if convert::is_float(&mut n) {
            return SortKey::Number(n.numify());
        }
        // pad numbers to 12 digits to keep them sequential
        let text = val.to_pstr();
        let mut out = Vec::new();
        let mut rest = &text[..];
        while !rest.is_empty() {
            let (digits, r) = super::bytes::split_digits(rest);
            if digits.is_empty() {
                out.push(rest[0]);
                rest = &rest[1..];
            } else {
                out.extend(std::iter::repeat_n(b'0', 12_usize.saturating_sub(digits.len())));
                out.extend_from_slice(digits);
                rest = r;
            }
        }
        SortKey::Text(out.into())
    }

    fn cmp(&self, other: &SortKey) -> Ordering {
        match (self, other) {
            (SortKey::Number(a), SortKey::Number(b)) => num::cmp(a, b).unwrap_or(Ordering::Equal),
            (SortKey::Text(a), SortKey::Text(b)) => a.cmp(b),
            (SortKey::Number(_), SortKey::Text(_)) => Ordering::Less,
            (SortKey::Text(_), SortKey::Number(_)) => Ordering::Greater,
        }
    }
}
