// SPDX-License-Identifier: GPL-3.0-or-later
//! The command line. Arguments are processed in two passes: the first sets all options, the
//! second does what depends on them, like loading files and printing lists.

use super::bytes::{cat, find, is_word, number, replace, split_digits, strip_prefix_nocase};
use super::glob::find_file_windows;
use super::names::{clean_filename, has_name_codes, has_tag_codes, has_wildcards, is_module_name};
use super::print_format::requested_tags;
use super::state::*;
use crate::engine::files::Mode;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::{convert, globals, table, ExifTool};
use crate::formats::{import, mwg};
use crate::perl::eval::{self, Vars};
use crate::perl::glob::bsd_glob;
use crate::perl::symtab::is_windows;
use crate::perl::{catch_warnings, PStr, Sv};
use crate::rx;
use crate::write::writer::{SetArg, SetOpts};
use std::collections::VecDeque;

/// A dash as it is found in text copied from the documentation (U+2212).
const FUNNY_DASH: &[u8] = b"\xe2\x88\x92";

/// Tag that sets the time for geotagging unless another one is given.
const GEOTIME: &str = "Geotime<${DateTimeOriginal#;$_=$self->GetValue('SubSecDateTimeOriginal','ValueConv') || $_}";

/// Stands for a missing argument in the list for the second pass, so that the option doesn't use
/// one of the common arguments that may follow.
const MISSING: &[u8] = b"\0missing\0";

/// Remove the dash of an option.
pub fn strip_dash(arg: &[u8]) -> Option<&[u8]> {
    arg.strip_prefix(b"-").or(arg.strip_prefix(FUNNY_DASH))
}

/// `/^(-|\xe2\x88\x92)execute(\d+)?$/i`: the number of an -execute option (which may be
/// missing), or `None` if this is something else.
fn execute_id(arg: &[u8]) -> Option<Option<PStr>> {
    let (id, rest) = split_digits(strip_prefix_nocase(strip_dash(arg)?, "execute")?);
    matches!(rest, b"" | b"\n").then(|| (!id.is_empty()).then(|| id.into()))
}

/// Options that the script compares with `eq`. The other ones are found with a regular expression.
const EXACT_OPTIONS: &[&str] = &[
    "ver", "@", "api", "charset", "dateformat", "decimal", "-composite", "composite", "escapehtml", "eh", "ec",
    "escapec", "ex", "escapexml", "forceprint", "globaltimeshift", "geotag", "htmlformat", "hex", "long", "latin",
    "lang", "listitem", "nop", "overwrite_original", "overwrite_original_in_place", "plot", "preserve", "password",
    "require", "restore_original", "veryshort", "scanforxmp", "srcfile", "stay_open", "table", "use", "userparam",
    "wm", "writemode", "exclude", "xmlformat", "php",
];

/// The text of an option without the line break at its end: `$` in a regular expression also matches
/// before it. (Arguments from a file don't have one, but those of another program may.)
fn without_line_break(arg: &[u8]) -> &[u8] {
    let exact = |s: &&[u8]| EXACT_OPTIONS.iter().any(|o| o.as_bytes().eq_ignore_ascii_case(s));
    arg.strip_suffix(b"\n").filter(|s| !s.is_empty() && !exact(s)).unwrap_or(arg)
}

/// Does a tag name have the group MWG?
fn is_mwg_tag(tag: &[u8]) -> bool {
    rx!(r"^([-_0-9A-Z]+:)*1?mwg:"; "i").is_match(tag)
}

/// Does writing this tag change the name of the file?
fn is_file_name(tag: &[u8]) -> bool {
    rx!(r"^([-_0-9A-Z]+:)*(filename|directory|testname)\b"; "i").is_match(tag)
}

/// Parser for the arguments of one command.
pub struct Parser<'a> {
    pub app: &'a mut App,
    pub cmd: &'a mut Command,
    pub et: &'a mut ExifTool,
    pub pass: i64,
    /// `@nextPass`: arguments deferred to the next pass.
    next_pass: Vec<PStr>,
    /// `$badCmd`: ignore the remaining arguments of this command, because one was wrong.
    bad_command: bool,
    /// `$argsLeft`: number of arguments for other commands.
    args_left: Option<usize>,
    /// `$endOfOpts`: found "--", so all others are file names.
    end_of_options: bool,
    tags_from: TagsFrom,
    /// `$setTagsFile`: file of the last -tagsFromFile option.
    set_tags_file: Option<PStr>,
    /// `$addGeotime`: argument to add for geotagging, or empty if not necessary.
    add_geotime: Option<PStr>,
    /// `$useMWG`: load the MWG module.
    use_mwg: bool,
}

/// What the set-up must know about the arguments.
pub struct Parsed {
    pub set_tags_file: Option<PStr>,
    pub add_geotime: Option<PStr>,
    pub use_mwg: bool,
}

impl<'a> Parser<'a> {
    pub fn new(app: &'a mut App, cmd: &'a mut Command, et: &'a mut ExifTool) -> Parser<'a> {
        Parser {
            app,
            cmd,
            et,
            pass: 0,
            next_pass: Vec::new(),
            bad_command: false,
            args_left: None,
            end_of_options: false,
            tags_from: TagsFrom::None,
            set_tags_file: None,
            add_geotime: None,
            use_mwg: false,
        }
    }

    /// Process all arguments of a command.
    pub fn parse(mut self) -> Step<Parsed> {
        loop {
            // execute the command now if there are no more arguments or -execute is used
            let execute = self.app.args.front().and_then(|a| execute_id(a)).filter(|_| !self.end_of_options);
            if self.app.args.is_empty() || execute.is_some() {
                if let Some(id) = execute {
                    self.cmd.execute_id = id; // save the number for the "{ready}" response
                    self.app.helped = true; // don't show help if we used -execute
                    if self.bad_command {
                        self.app.args.pop_front();
                        self.cmd.status = 1;
                        return Err(Abort);
                    }
                } else if self.app.stay_open.is_open() {
                    self.app.read_stay_open(); // read more arguments
                    continue;
                } else if self.bad_command {
                    self.app.common_args.clear(); // all done
                    self.cmd.status = 1;
                    return Err(Abort);
                }
                if self.pass == 0 && self.end_first_pass() {
                    continue;
                }
                if !self.next_pass.is_empty() {
                    // process arguments which were deferred to the next pass
                    for arg in self.next_pass.drain(..).rev() {
                        self.app.args.push_front(arg);
                    }
                    self.end_of_options = false;
                    self.pass += 1;
                    continue;
                }
                self.app.args.pop_front(); // remove -execute
                return Ok(Parsed {
                    set_tags_file: self.set_tags_file,
                    add_geotime: self.add_geotime,
                    use_mwg: self.use_mwg,
                });
            }
            let Some(arg) = self.app.args.pop_front() else { continue };
            if self.bad_command {
                continue; // flush remaining arguments if aborting this command
            }
            if self.argument(arg).is_err() {
                self.bad_command = true;
            }
        }
    }

    /// All options are known. Returns true if arguments were added.
    fn end_first_pass(&mut self) -> bool {
        let count = |app: &App| app.args.len() + app.more_args.len();
        // insert common arguments now if not done already
        if !self.app.common_args.is_empty() && self.args_left.is_none() {
            // count the number of arguments remaining for subsequent commands
            let left = count(self.app);
            self.args_left = Some(left);
            for arg in self.app.common_args.iter().rev() {
                self.app.args.push_front(arg.clone());
            }
            // all done with the common arguments if this is the end of the command
            if left == 0 {
                self.app.common_args.clear();
            }
            return true;
        }
        // check if we have more arguments now than we did before we processed the common
        // arguments. If so, then we have an infinite processing loop
        if let Some(left) = self.args_left.filter(|&left| left < count(self.app)) {
            let first = self.app.args.front().cloned().unwrap_or_default();
            self.cmd.warn(cat!["Ignoring -common_args from ", first, " onwards to avoid infinite recursion\n"]);
            while left < count(self.app) {
                if self.app.args.pop_front().is_none() {
                    self.app.more_args.remove(0);
                }
            }
        }
        // load the MWG module if it is used in any argument
        // (this doesn't cover the -p option because these tags are parsed in the second pass)
        // (this pattern has a range from "-" to "_", unlike the others)
        let is_mwg = |t: &PStr| rx!(r"^([--_0-9A-Z]+:)*1?mwg:"; "i").is_match(t);
        self.use_mwg |= self.cmd.tags.iter().chain(&self.cmd.request_tags).any(is_mwg);
        if self.use_mwg {
            mwg::load();
        }
        // update necessary variables for the second pass
        if self.cmd.force_print.is_some() {
            if self.et.options.missing_tag_value.is_undef() {
                self.et.set_option("MissingTagValue", "-");
            }
            self.cmd.force_print = Some(self.et.options.missing_tag_value.to_pstr());
        }
        false
    }

    /// Process one argument.
    fn argument(&mut self, arg: PStr) -> Step {
        if !self.end_of_options {
            if let Some(opt) = strip_dash(&arg) {
                let opt = match opt.strip_prefix(FUNNY_DASH) {
                    Some(rest) => cat!["-", rest].into(), // translate double-dash too
                    None => arg.slice(arg.len() - opt.len()..),
                };
                self.cmd.topic.replace(Sv::from(&opt));
                if opt == "-" {
                    self.defer(&["--"]);
                    self.end_of_options = true;
                    return Ok(());
                }
                return self.option(opt);
            }
        }
        self.cmd.topic.replace(Sv::from(&arg));
        if self.pass == 0 {
            // defer to next pass so the filename charset is available
            self.next_pass.push(arg);
        } else if is_windows() && has_wildcards(&arg) {
            // (the shell doesn't replace wildcards on Windows)
            let files = self.find_files(&arg);
            self.cmd.files.extend(files);
            self.cmd.used_wildcards = true;
        } else {
            self.cmd.src_stdin |= arg == "-";
            self.cmd.files.push(arg);
        }
        Ok(())
    }

    /// Names of the files that match a pattern.
    fn find_files(&mut self, pattern: &PStr) -> Vec<PStr> {
        if !is_windows() {
            return bsd_glob(pattern);
        }
        let mut pattern = pattern.clone();
        let charset = self.et.option("CharsetFileName");
        if charset.truthy() && !charset.str_eq("UTF8") {
            pattern = self.et.decode_to(&pattern, Some(&charset.to_text()), None, Some("UTF8"), None);
        }
        let pattern = clean_filename(pattern); // use forward slashes
        let Some(files) = find_file_windows(&pattern) else {
            self.cmd.warn("Wildcards don't work in the directory specification\n");
            return Vec::new();
        };
        if !self.cmd.check_utf8(&pattern, &charset) {
            return Vec::new();
        }
        self.cmd.utf8_names.extend(files.iter().cloned());
        files
    }

    /// Process an argument again in the second pass. Returns true if this is the first pass.
    fn defer(&mut self, args: &[&str]) -> bool {
        if self.pass == 0 {
            self.next_pass.extend(args.iter().map(|&a| PStr::from(a)));
        }
        self.pass == 0
    }

    /// The next argument, which belongs to the current option.
    fn next_arg(&mut self) -> Option<PStr> {
        self.app.args.pop_front().filter(|a| a[..] != *MISSING)
    }

    /// Process an option with an argument again in the second pass.
    fn defer_with_arg(&mut self, option: impl Into<PStr>, arg: Option<PStr>) {
        self.next_pass.push(option.into());
        self.next_pass.push(arg.unwrap_or_else(|| MISSING.into()));
    }

    /// The next argument, or an error if there is none.
    fn required_arg(&mut self, error: impl AsRef<[u8]>) -> Step<PStr> {
        match self.next_arg() {
            Some(a) => Ok(a),
            None => self.fail(error),
        }
    }

    /// The next argument, or an error if there is none or it is empty (or "0").
    fn true_arg(&mut self, error: impl AsRef<[u8]>) -> Step<PStr> {
        match self.next_arg() {
            Some(a) if Sv::from(&a).truthy() => Ok(a),
            _ => self.fail(error),
        }
    }

    /// The next argument if it isn't an option.
    fn optional_arg(&mut self) -> Option<PStr> {
        next_arg_if(&mut self.app.args, |a| strip_dash(a).is_none())
    }

    /// Print an error message, and ignore this command.
    fn fail<T>(&mut self, msg: impl AsRef<[u8]>) -> Step<T> {
        self.cmd.error(msg.as_ref());
        Err(Abort)
    }

    fn set(&mut self, name: &str, val: impl Into<Sv>) {
        self.et.set_option(name, val);
    }

    /// Process an option (without its dash), or a tag.
    fn option(&mut self, arg: PStr) -> Step {
        let text = without_line_break(&arg);
        // split into name, number, and everything else: "echo", "2", "" or "csv", "", "=file"
        let dash = usize::from(text.first() == Some(&b'-'));
        let n = text[dash..].iter().position(|&b| !(b.is_ascii_alphabetic() || b == b'_' || b == b'@'));
        let (name, rest) = text.split_at(n.map_or(text.len(), |n| dash + n));
        let (num, rest) = split_digits(rest);
        // the case is significant only for single letters
        let mut name = String::from_utf8_lossy(name).into_owned();
        if name.len() > dash + 1 {
            name.make_ascii_lowercase();
        }
        let num = std::str::from_utf8(num).unwrap_or("");
        let value = |default: i64| if num.is_empty() { default } else { number(num.as_bytes()) };
        // values of options in the same argument end with the line
        let one_line = !rest.contains(&b'\n');
        match (&name[..], num, rest) {
            ("list" | "listw" | "listx", "", b"") => return self.list_tags(&arg, &name),
            ("listf" | "listr" | "listwf" | "listd" | "listgeo", "", b"") | ("listg", _, b"") => {
                if !self.defer(&[&format!("-{name}{num}")]) {
                    self.app.helped = true;
                    self.list_other(&name, num);
                }
            }
            ("ver", "", b"") => {
                if !self.defer(&["-ver"]) {
                    self.print_version();
                    self.app.helped = true;
                }
            }
            ("tagsfromfile" | "alltagsfromfile" | "addtagsfromfile", "", _)
                if rest.is_empty() || (rest.starts_with(b"=") && one_line) =>
            {
                let file = if rest.is_empty() { self.next_arg() } else { Some(rest[1..].into()) };
                let Some(file) = file.filter(|f| !f.is_empty()) else {
                    return self.fail("File must be specified for -tagsFromFile option\n");
                };
                // create necessary lists, etc. for this new -tagsFromFile file
                let replace = i64::from(name != "addtagsfromfile");
                self.cmd.add_set_tags_file(&file, SetOpts { replace: Some(replace), ..SetOpts::default() });
                self.set_tags_file = Some(file);
                self.tags_from = TagsFrom::File;
            }
            ("@", "", b"") => return self.arg_file(),
            ("a" | "A" | "duplicates", "", b"") => self.set("Duplicates", 1),
            ("-a" | "-A" | "-duplicates", "", b"") => self.set("Duplicates", 0),
            ("api", "", b"") => self.api_option(),
            ("args" | "argformat", "", b"") => self.cmd.arg_format = true,
            ("b" | "B" | "binary", "", b"") => self.binary(true),
            ("-b" | "-B" | "-binary", "", b"") => self.binary(false),
            ("c" | "C" | "coordformat", "", b"") => {
                let fmt = self.true_arg("Expecting coordinate format for -c option\n")?;
                self.set("CoordFormat", fmt);
            }
            ("charset", "", b"") => self.charset(),
            ("config", "", b"") => {
                self.cmd.warn("Ignored -config option (not first on command line)\n");
                self.next_arg();
            }
            ("csv" | "j" | "J" | "json", "", b"") => {
                if name == "csv" {
                    self.cmd.csv = Some(Database::Csv);
                } else {
                    self.structured(Some(Json::Json), false);
                    load_module("XMP"); // for FixUTF8()
                }
            }
            ("csv" | "j" | "J" | "json", "", _)
                if (rest.starts_with(b"=") || rest.starts_with(b"+=")) && one_line =>
            {
                let db = if name == "csv" { Database::Csv } else { Database::Json };
                self.import(&arg, db, &text[..text.len() - rest.len()], rest);
            }
            ("csvdelim", "", b"") => return self.csv_delimiter(),
            ("d" | "dateformat", "", b"") => {
                let fmt = self.true_arg("Expecting date format for -d option\n")?;
                self.set("DateFormat", fmt);
            }
            ("D" | "decimal", "", b"") => self.cmd.show_id = Some(IdFormat::Decimal),
            ("diff", "", b"") => {
                let file = self.required_arg(cat!["Expecting file name for -", arg, " option\n"])?;
                self.cmd.diff = Some(clean_filename(file));
            }
            ("delete_original", "", b"" | b"!") => {
                self.cmd.originals = Some(Originals::Delete { ask: rest.is_empty() });
            }
            ("list_dir", "", b"") => self.cmd.list_dir = true,
            ("e" | "-composite", "", b"") => self.set("Composite", 0),
            ("-e" | "composite", "", b"") => self.set("Composite", 1),
            ("E" | "escapehtml" | "eh", "", b"") => {
                load_module("HTML");
                self.cmd.escape_html = true;
            }
            ("ec" | "escapec", "", b"") => self.cmd.escape_c = true,
            ("ex" | "escapexml", "", b"") => self.cmd.escape_xml = true,
            ("echo", _, b"") if num.len() <= 1 => self.echo(value(1)),
            ("ee" | "extractembedded", _, b"") => {
                let n = value(1);
                self.set("ExtractEmbedded", if n == 0 { 1 } else { n });
                self.set("Duplicates", 1);
            }
            ("efile", _, b"" | b"!") => return self.efile_option(&arg, value(0), !rest.is_empty()),
            ("ext" | "extension" | "-ext" | "-extension", "", b"" | b"+") => {
                let ext = self.required_arg("Expecting extension for -ext option\n")?;
                let accept = dash == 0;
                self.cmd.filter_flag |= match (accept, rest.is_empty()) {
                    (false, _) => 0x01,
                    (true, true) => 0x02,
                    (true, false) => 0x04,
                };
                let ext = ext.strip_prefix(b".").unwrap_or(&ext); // remove leading '.' if it exists
                self.cmd.filter_ext.insert(ext.to_ascii_uppercase().into(), accept);
            }
            ("f" | "forceprint", "", b"") => self.cmd.force_print = Some("1".into()),
            ("F" | "fixbase", _, _) if is_offset(&cat![num, rest]) => self.set("FixBase", cat![num, rest]),
            ("fast", _, b"") => self.set("FastScan", value(1)),
            ("file", _, b"") if !num.is_empty() => {
                let file = self.true_arg("Expecting file name for -file option\n")?;
                self.cmd.alt_files.insert(format!("file{num}").into(), file);
            }
            ("fileorder", _, b"") => {
                let tag = self.next_arg();
                self.cmd.file_order.extend(tag);
                let fast = value(0);
                self.cmd.file_order_fast = Some(self.cmd.file_order_fast.map_or(fast, |f| f.min(fast)));
            }
            ("globaltimeshift", "", b"") => {
                let shift = self.next_arg();
                self.set("GlobalTimeShift", shift);
            }
            ("g" | "G" | "groupheadings" | "groupnames", _, _)
                if rest.iter().all(|b| b.is_ascii_digit() || *b == b':') =>
            {
                let spec = format!("{num}{}", String::from_utf8_lossy(rest));
                self.show_groups(spec, name == "G" || name == "groupnames");
            }
            ("geotag", "", b"") => return self.geotag(),
            ("h" | "htmlformat", "", b"") => {
                load_module("HTML");
                self.structured(None, false);
                self.cmd.html = Html::Table;
                self.cmd.escape_html = true;
            }
            ("H" | "hex", "", b"") => self.cmd.show_id = Some(IdFormat::Hex),
            ("htmldump", _, _) if is_offset(&cat![num, rest]) && !matches!(rest, b"-" | b"+") => {
                self.cmd.verbose = Some(self.cmd.verbose() + 1);
                self.cmd.html = Html::Dump;
                let base = cat![num, rest];
                if !base.is_empty() {
                    self.set("HtmlDumpBase", base);
                }
            }
            ("i" | "I" | "ignore", "", b"") => {
                let dir = self.required_arg("Expecting directory name for -i option\n")?;
                self.cmd.ignore_hidden |= dir == "HIDDEN";
                self.cmd.ignore.insert(dir);
            }
            ("if", _, b"") => return self.condition(num),
            ("k" | "K" | "pause", "", b"") => self.app.pause = true,
            ("l" | "long", "", b"") => self.cmd.format -= 1,
            ("L" | "latin", "", b"") => self.set("Charset", "Latin"),
            ("lang", "", b"") => return self.language(),
            ("listitem", "", b"") => match self.next_arg().filter(|a| convert::is_int(a)) {
                Some(item) => {
                    let item = Sv::from(item);
                    self.cmd.list_item = Some(item.to_int());
                    self.set("ListItem", item);
                }
                None => self.cmd.warn("Expecting integer for -listItem option\n"),
            },
            ("m" | "M" | "ignoreminorerrors", "", b"") => self.set("IgnoreMinorErrors", 1),
            ("n" | "N" | "-printconv", "", b"") => self.set("PrintConv", 0),
            ("-n" | "-N" | "printconv", "", b"") => self.set("PrintConv", 1),
            ("nop", "", b"") => self.app.helped = true, // (undocumented) no operation
            ("o" | "O" | "out", "", b"" | b"-") => {
                self.cmd.w.no_copy = !rest.is_empty();
                let out = self.required_arg("Expected output file or directory name for -o option\n")?;
                self.cmd.w.out = Some(clean_filename(out));
            }
            ("overwrite_original", "", b"") => self.cmd.w.overwrite = Overwrite::Replace,
            ("overwrite_original_in_place", "", b"") => self.cmd.w.overwrite = Overwrite::InPlace,
            ("plot", "", b"") => {
                load_module("Plot");
                self.cmd.plot = Some(Box::default());
            }
            ("p" | "printformat", "", b"" | b"-") => {
                let fmt = self.next_arg();
                if self.pass == 0 {
                    // defer to next pass so the filename charset is available
                    self.defer_with_arg(cat!["-", arg], fmt);
                } else {
                    let no_newline = !rest.is_empty() || self.cmd.binary == Binary::Raw;
                    self.cmd.load_print_format(self.et, fmt, no_newline);
                    // load MWG module now if necessary
                    if !self.use_mwg && self.cmd.request_tags.iter().any(|t| is_mwg_tag(t)) {
                        self.use_mwg = true;
                        mwg::load();
                    }
                }
            }
            ("P" | "preserve", "", b"") => self.cmd.w.preserve_time = PreserveTime::All,
            ("password", "", b"") => {
                let password = self.next_arg();
                self.set("Password", password);
            }
            ("progress", _, _) if rest.is_empty() || (rest.starts_with(b":") && one_line) => {
                self.progress(value(1), rest);
            }
            ("purge", _, b"") => {
                let flag = value(1).max(1); // (undocumented)
                self.cmd.purge = Some(flag);
                table::purge(flag);
            }
            ("q" | "Q" | "quiet", "", b"") => self.cmd.quiet += 1,
            ("r" | "R" | "recurse", "", b"" | b".") => self.cmd.recurse = if rest.is_empty() { 1 } else { 2 },
            ("require", "", b"") => return self.require_version(),
            ("restore_original", "", b"") => self.cmd.originals = Some(Originals::Restore),
            ("S" | "veryshort", "", b"") => self.cmd.format += 2,
            ("s" | "S" | "short", _, b"") => self.cmd.format = value(self.cmd.format + 1),
            ("scanforxmp", "", b"") => self.set("ScanForXMP", 1),
            ("sep" | "separator", "", b"") => return self.separator(),
            ("sort", "", b"") => self.cmd.sort = Some(true),
            ("-sort", "", b"") => self.cmd.sort = Some(false),
            ("srcfile", "", b"") => match self.next_arg() {
                Some(fmt) => self.cmd.src_formats.push(fmt),
                None => self.cmd.warn("Expecting FMT for -srcfile option\n"),
            },
            ("stay_open", "", b"") => self.stay_open(),
            ("struct", "", b"") => self.set("Struct", 1),
            ("-struct", "", b"") => self.set("Struct", 0),
            ("t", "", b"") => self.cmd.tab_format = true,
            ("tab", "", b"") if text == b"tab" => self.cmd.tab_format = true,
            ("T" | "table", "", b"") => {
                self.cmd.tab_format = true;
                self.cmd.force_print = Some("1".into());
                self.cmd.format += 2;
                self.cmd.quiet += 1;
            }
            ("u" | "U" | "unknown", "", b"") | ("unknown", "2", b"") => {
                let level = if name == "U" || num == "2" { 2 } else { 1 };
                self.set("Unknown", self.et.unknown() + level);
            }
            ("use", "", b"") => return self.use_module(),
            ("userparam", "", b"") => {
                let mut param = self.required_arg("Expected parameter for -userParam option\n")?;
                if !param.contains(&b'=') {
                    param = cat![param, "=1"].into();
                }
                self.set("UserParam", param);
            }
            ("v" | "V" | "verbose", _, b"") => self.cmd.verbose = Some(value(self.cmd.verbose() + 1)),
            ("w" | "W" | "textout" | "tagout", "", _) if rest.iter().all(|b| b"!+".contains(b)) => {
                self.text_out(&arg, name == "W" || name == "tagout", rest);
            }
            ("wext" | "tagoutext" | "-wext" | "-tagoutext", "", b"") => {
                let ext = self.required_arg("Expecting extension for -wext option\n")?;
                let accept = dash == 0;
                if !accept {
                    self.cmd.text_out.ext.insert("*".into(), true);
                }
                let ext = ext.strip_prefix(b".").unwrap_or(&ext);
                self.cmd.text_out.ext.insert(ext.to_ascii_lowercase().into(), accept);
            }
            ("wm" | "writemode", "", b"") => {
                let mode = self.required_arg(cat!["Expecting argument for -", arg, " option\n"])?;
                if !rx!(r"^[wcg]*$"; "i").is_match(&mode) {
                    return self.fail(cat!["Invalid argument for -", arg, " option\n"]);
                }
                self.set("WriteMode", mode);
            }
            ("x" | "exclude", "", b"") => {
                let tag = self.required_arg("Expecting tag name for -x option\n")?;
                self.exclude(all_to_star(&tag));
            }
            ("X" | "xmlformat", "", b"") => self.structured(None, true),
            ("php", "", b"") => self.structured(Some(Json::Php), false),
            ("z" | "Z" | "zip", "", b"") => {
                self.cmd.unzip = true;
                self.set("Compress", 1);
                self.et.use_xmp_shorthand();
                if !self.et.option("Compact").truthy() {
                    self.set("Compact", 1);
                }
            }
            _ if arg.is_empty() => {
                // read STDIN
                self.cmd.files.push("-".into());
                self.cmd.src_stdin = true;
            }
            _ if arg.len() == 1 && arg != "*" => return self.fail(cat!["Unknown option -", arg, "\n"]),
            _ => self.tag(arg),
        }
        Ok(())
    }

    /// `-b` and `--b`
    fn binary(&mut self, on: bool) {
        self.cmd.binary = if on { Binary::Raw } else { Binary::Off };
        self.cmd.no_binary = !on;
        let val = if on { Sv::Int(1) } else { Sv::Undef };
        self.set("Binary", val.clone());
        self.set("NoPDFList", val);
    }

    /// `-j`, `-php`, `-X`: these formats exclude each other.
    fn structured(&mut self, json: Option<Json>, xml: bool) {
        self.cmd.json = json;
        self.cmd.xml = xml;
        self.cmd.html = Html::No;
        if json.is_some() || xml {
            self.set("Duplicates", 1);
        }
    }

    /// `-g` and `-G`
    fn show_groups(&mut self, spec: String, for_all: bool) {
        let spec = if spec.is_empty() { "0".into() } else { spec };
        for (family, option) in [("5", "SavePath"), ("6", "SaveFormat")] {
            if spec.split(':').any(|f| f == family) {
                self.set(option, 1);
            }
        }
        self.cmd.show_group = Some(spec);
        self.cmd.all_group = Some(for_all);
    }

    /// `-api OPT[=VAL]`
    fn api_option(&mut self) {
        let opt = self.next_arg();
        match opt.as_ref().filter(|o| !o.is_empty()) {
            Some(opt) => {
                let (name, val) = match opt.iter().position(|&b| b == b'=') {
                    Some(i) => (&opt[..i], Sv::from(opt.slice(i + 1..))),
                    None => (&opt[..], Sv::Int(1)),
                };
                // an empty string means an undefined value unless ^= is used
                let (name, val) = match name.strip_suffix(b"^") {
                    Some(name) => (name, val),
                    None if val.to_pstr().is_empty() => (name, Sv::Undef),
                    None => (name, val),
                };
                self.set(&String::from_utf8_lossy(name), val);
            }
            None if self.pass == 0 => {
                self.next_pass.push("-api".into());
                self.next_pass.extend(opt);
            }
            None => {
                super::help::print_api_options();
                self.app.helped = true;
            }
        }
    }

    /// `-charset [[TYPE=]CHARSET]`
    fn charset(&mut self) {
        let arg = self.optional_arg();
        let Some(charset) = arg.clone().filter(|c| Sv::from(c).truthy()) else {
            if self.defer(&["-charset"]) {
                self.next_pass.extend(arg);
            } else {
                super::help::print_charsets(self.cmd);
                self.app.helped = true;
            }
            return;
        };
        let (ty, charset) = match charset.iter().position(|&b| !is_word(b)) {
            Some(i) if i > 0 && charset[i] == b'=' => (charset.slice(..i), charset.slice(i + 1..)),
            _ => ("ExifTool".into(), charset),
        };
        let ty = match &ty.to_ascii_lowercase()[..] {
            b"exiftool" => {
                globals::set_warning(None);
                catch_warnings(|| self.et.set_option("Charset", charset));
                match globals::get_warning() {
                    Some(msg) => self.cmd.warn(msg),
                    None => self.cmd.charset = Some(self.et.options.charset.to_pstr()),
                }
                return;
            }
            b"id3" => "ID3",
            b"iptc" => "IPTC",
            b"exif" => "EXIF",
            b"filename" => "FileName",
            b"photoshop" => "Photoshop",
            b"quicktime" => "QuickTime",
            b"riff" => "RIFF",
            _ => return self.cmd.warn(cat!["Unknown type for -charset option: ", ty, "\n"]),
        };
        self.set(&format!("Charset{ty}"), charset);
    }

    /// `-csv=FILE` and `-json=FILE`
    fn import(&mut self, arg: &PStr, db: Database, name: &[u8], rest: &[u8]) {
        // must process on the second pass so -f and -charset options are available
        if self.pass == 0 {
            if !self.cmd.tags.is_empty() {
                self.cmd.warn(cat!["Tag arguments should come after the -", name, "= option\n"]);
            }
            self.next_pass.push(cat!["-", arg].into());
            let w = &mut self.cmd.w;
            w.save_count += 1;
            w.new_values.push(NewValue::Save(w.save_count)); // marker to save new values now
            w.db_save_count = w.save_count;
            self.tags_from = TagsFrom::Database;
            return;
        }
        let file: PStr = match rest.strip_prefix(b"+=") {
            Some(f) => {
                self.cmd.w.db_add = 2;
                f.into()
            }
            None => rest[1..].into(),
        };
        if self.cmd.src_stdin {
            self.cmd.vout = OutFile::stderr();
        }
        if self.cmd.verbose() != 0 {
            self.cmd.say(cat!["Reading ", db.name(), " file ", file, "\n"]);
        }
        load_module("Import");
        let missing = self.cmd.force_print.clone();
        // (the standard input isn't always buffered here, so a file is a real file)
        let raf = if file == "-" { Ok(Raf::stdin_again()) } else { self.et.open_raf(&file) };
        let result = match raf {
            Ok(raf) => match db {
                Database::Csv => {
                    let delim = &self.cmd.csv_out.delim;
                    import::read_csv(&raf, &mut self.cmd.w.database, missing.as_deref(), Some(delim))
                }
                Database::Json => {
                    let charset = self.et.options.charset.to_text();
                    import::read_json(&raf, &mut self.cmd.w.database, missing.as_deref(), Some(&charset))
                }
            },
            Err(_) => Err(cat!["Error opening ", db.name(), " file '", file, "'"].into()),
        };
        if let Err(msg) = result {
            self.cmd.warn(cat![msg, "\n"]);
        }
        self.cmd.w.active = 1;
        self.cmd.csv = Some(db);
    }

    /// `-csvDelim STR`
    fn csv_delimiter(&mut self) -> Step {
        let delim = self.required_arg("Expecting argument for -csvDelim option\n")?;
        if delim.contains(&b'"') {
            return self.fail("CSV delimiter can not contain a double quote\n");
        }
        let delim = unescape(&delim, |c| match c {
            b't' => vec![b'\t'],
            b'n' => vec![b'\n'],
            b'r' => vec![b'\r'],
            b'\\' => vec![b'\\'],
            c => vec![b'\\', c],
        });
        self.cmd.csv_out.delim = delim.clone();
        self.set("CSVDelim", delim);
        Ok(())
    }

    /// `-echo[NUM] TEXT`
    fn echo(&mut self, num: i64) {
        let num = if num == 0 { 1 } else { num };
        let Some(text) = self.next_arg() else { return };
        match num {
            1 => _ = OutFile::stdout().write(cat![text, "\n"]),
            2 => super::messages::print_stderr(cat![text, "\n"]),
            3 => self.cmd.echo_out.push(text),
            4 => self.cmd.echo_err.push(text),
            _ => return self.cmd.warn("Invalid -echo number\n"),
        }
        self.app.helped = true;
    }

    /// `-efile[NUM][!] FILE`
    fn efile_option(&mut self, arg: &PStr, num: i64, erase: bool) -> Step {
        let file = self.required_arg(cat!["Expecting file name for -", arg, " option\n"])?;
        // (the last value is written "0x016" in the script)
        for (i, bits) in [0x01, 0x02, 0x04, 0x08, 0x16].into_iter().enumerate() {
            if num & bits != 0 || (i == 0 && num == 0) {
                self.cmd.efile[i] = Some(file.clone());
            }
        }
        if erase {
            let _ = std::fs::remove_file(crate::engine::files::path(&file));
        }
        Ok(())
    }

    /// `-geotag FILE`
    fn geotag(&mut self) -> Step {
        let file = self.next_arg();
        if self.pass == 0 {
            // defer to next pass so the filename charset is available
            self.defer_with_arg("-geotag", file);
            return Ok(());
        }
        let Some(mut file) = file.filter(|f| Sv::from(f).truthy()) else {
            return self.fail("Expecting file name for -geotag option\n");
        };
        // allow wildcards in file name
        if has_wildcards(&file) {
            let mut files = self.find_files(&file);
            let Some(last) = files.pop() else {
                return self.fail("No matching file found for -geotag option\n");
            };
            for f in files {
                self.cmd.w.new_values.push(NewValue::Assign(cat!["geotag=", f].into()));
            }
            file = last;
        }
        self.tag(cat!["geotag=", file].into());
        Ok(())
    }

    /// `-if[NUM] EXPR`
    fn condition(&mut self, fast: &str) -> Step {
        let expr = self.required_arg("Expecting expression for -if option\n")?;
        let fast = (!fast.is_empty()).then(|| number(fast.as_bytes()));
        // use the lowest -fast setting if there are multiple conditions
        if self.cmd.conditions.is_empty() || fast.is_none() || self.cmd.fast_condition > fast {
            self.cmd.fast_condition = fast;
        }
        // avoid processing files unnecessarily for the simple case of a failed '$ok' or 'not $ok'
        if self.app.prev_status == 0 && rx!(r"^\s*not\s*\$ok\s*$"; "i").is_match(&expr) {
            self.cmd.fail_condition = true;
        }
        // add to list of requested tags
        self.cmd.request_tags.extend(requested_tags(&expr));
        self.cmd.conditions.push(expr);
        Ok(())
    }

    /// `-lang [LANG]`
    fn language(&mut self) -> Step {
        let arg = self.optional_arg();
        self.cmd.lang = None;
        match arg.clone().filter(|l| Sv::from(l).truthy()) {
            Some(lang) => {
                // make lower case and use underline as a separator (eg. 'en_ca')
                let lang = lang.to_ascii_lowercase();
                let lang: PStr = lang.iter().map(|&b| if b == b'-' { b'_' } else { b }).collect::<Vec<_>>().into();
                self.cmd.lang = Some(lang.clone());
                self.set("Lang", &lang);
                if self.et.options.lang.str_eq(&lang) {
                    return Ok(());
                }
                let msg = super::help::languages(self.cmd, self.et);
                self.fail(cat!["Invalid or unsupported language '", lang, "'.\n", msg])
            }
            None => {
                if self.defer(&["-lang"]) {
                    self.next_pass.extend(arg);
                } else {
                    OutFile::stdout().write(super::help::languages(self.cmd, self.et));
                    self.app.helped = true;
                }
                Ok(())
            }
        }
    }

    /// `-progress[NUM][:[TITLE]]`
    fn progress(&mut self, incr: i64, title: &[u8]) {
        let p = &mut self.cmd.progress;
        p.incr = incr.max(1);
        p.next = Some(0); // start showing progress at the first file
        match title.strip_prefix(b":") {
            Some(title) => {
                let title: PStr = if title.is_empty() { "ExifTool %p%%".into() } else { title.into() };
                // the number of files is necessary for these codes
                let needs_total = (0..title.len()).any(|i| {
                    title[i] == b'%' && split_digits(&title[i + 1..]).1.first().is_some_and(|c| b"bpr".contains(c))
                });
                if needs_total && p.show.is_none() {
                    p.show = Some(false);
                }
                p.title = Some(title);
            }
            None => {
                p.show = Some(true);
                self.cmd.verbose.get_or_insert(0);
            }
        }
        self.cmd.progress.count = 0;
    }

    /// `-require VERSION` (undocumented)
    fn require_version(&mut self) -> Step {
        let version = self.next_arg().map_or(Sv::Undef, Sv::from);
        let mut num = version.clone();
        if version.is_undef() || !convert::is_float(&mut num) {
            return self.fail("Expecting version number for -require option\n");
        }
        if Sv::from(crate::engine::config::version()).to_num() < num.to_num() {
            return self.fail(cat!["Requires ExifTool version ", num.to_pstr(), " or later\n"]);
        }
        Ok(())
    }

    /// `-sep STR`
    fn separator(&mut self) -> Step {
        let sep = self.required_arg("Expecting list item separator for -sep option\n")?;
        // translate escape sequences
        let text = unescape(&sep, |c| match c {
            b't' => vec![b'\t'],
            b'n' => vec![b'\n'],
            b'r' => vec![b'\r'],
            c => vec![c],
        });
        if self.cmd.bin_sep.is_none() {
            self.cmd.bin_sep = Some(text);
        } else {
            self.cmd.bin_term = Some(text);
        }
        self.et.options.list_sep = sep.clone();
        self.cmd.join_lists = true;
        // also split when writing values
        let split = split_pattern(&sep);
        self.set("ListSplit", split);
        self.cmd.list_sep = sep;
        Ok(())
    }

    /// `-stay_open FLAG`
    fn stay_open(&mut self) {
        let Some(arg) = self.next_arg() else {
            return self.cmd.warn("Expecting argument for -stay_open option\n");
        };
        let state = self.app.stay_open.state;
        match &arg.to_ascii_lowercase()[..] {
            b"1" | b"true" => match state {
                StayOpenState::Off => self.app.stay_open.state = StayOpenState::Waiting,
                StayOpenState::Reading => self.app.stay_open.state = StayOpenState::Switching,
                _ => self.cmd.warn("-stay_open already active\n"),
            },
            b"0" | b"false" => {
                if self.app.stay_open.is_open() {
                    // close -stay_open argfile and process arguments up to this point
                    self.app.stay_open.file = None;
                    self.app.args.extend(self.app.more_args.drain(..));
                } else if state == StayOpenState::Off {
                    self.cmd.warn("-stay_open wasn't active\n");
                }
                self.app.stay_open.state = StayOpenState::Off;
            }
            _ => self.cmd.warn("Invalid argument for -stay_open\n"),
        }
    }

    /// `-use MODULE`
    fn use_module(&mut self) -> Step {
        let module = self.true_arg("Expecting module name for -use option\n")?;
        if module.eq_ignore_ascii_case(b"mwg") {
            self.use_mwg = true;
            return Ok(());
        }
        if !is_module_name(&module) {
            return self.fail(cat!["Invalid module name: ", module, "\n"]);
        }
        let et = &mut *self.et;
        let names = [cat!["Image::ExifTool::", module], module.to_vec(), cat!["'", module, "'"]];
        let mut load = |name: &Vec<u8>| {
            let code = PStr::from(cat!["require ", name]);
            let result = eval::compile_cached(&code).and_then(|p| eval::run(et, &p, &mut Vars::new()));
            result.is_ok_and(|v| v.truthy())
        };
        if !catch_warnings(|| names.iter().any(&mut load)) {
            return self.fail(cat!["Error using module ", module, "\n"]);
        }
        Ok(())
    }

    /// `-w EXT` and `-W FMT`
    fn text_out(&mut self, arg: &PStr, per_tag: bool, flags: &[u8]) {
        let format = self.next_arg().filter(|f| Sv::from(f).truthy());
        if format.is_none() {
            self.cmd.warn(cat!["Expecting argument for -", arg, " option\n"]);
        }
        let t = &mut self.cmd.text_out;
        t.overwrite = i64::from(flags.contains(&b'!')) + if flags.contains(&b'+') { 2 } else { 0 };
        t.per_tag = per_tag.then(|| {
            // append tags to one file if the name doesn't depend on the tag
            t.overwrite < 2 || format.as_ref().is_some_and(|f| has_tag_codes(f))
        });
        t.format = format;
    }

    /// `-x TAG`
    fn exclude(&mut self, tag: PStr) {
        match (self.tags_from, &self.set_tags_file) {
            (TagsFrom::None, _) => self.cmd.exclude.push(tag),
            (TagsFrom::File, Some(file)) => {
                self.cmd.w.set_tags.entry(file.clone()).or_default().push(SetArg::Tag(cat!["-", tag].into()));
            }
            _ => self.cmd.db_exclude.push(tag),
        }
    }

    /// A tag: to extract it, exclude it, assign a value to it, or copy it.
    fn tag(&mut self, arg: PStr) {
        if let Some((val, from_file)) = split_assignment(&arg) {
            return self.assign(arg, val, from_file);
        }
        // assume '-tagsFromFile @' if tags are being redirected
        // and not from CSV and -tagsFromFile hasn't already been specified
        let mut redirect = None;
        if self.set_tags_file.is_none() && self.tags_from != TagsFrom::Database {
            redirect = arg.iter().copied().find(|b| b"<>".contains(b));
            if redirect.is_some() {
                let file = PStr::from("@");
                self.cmd.add_set_tags_file(&file, SetOpts::default());
                self.set_tags_file = Some(file);
                self.tags_from = TagsFrom::File;
            }
        }
        if self.tags_from == TagsFrom::Database {
            match arg.strip_prefix(b"-") {
                Some(tag) => self.cmd.db_exclude.push(tag.into()),
                None => self.cmd.tags.push(arg),
            }
        } else if let Some(file) = self.set_tags_file.clone() {
            self.copy_tag(&arg, redirect);
            self.cmd.w.set_tags.entry(file).or_default().push(SetArg::Tag(arg));
        } else {
            let (tag, list) = match arg.strip_prefix(b"-") {
                Some(tag) => (tag.into(), &mut self.cmd.exclude),
                None => (arg, &mut self.cmd.tags),
            };
            let valid = is_tag_name(&tag);
            list.push(tag.clone()); // (push everything for backward compatibility)
            if !valid {
                self.cmd.warn(cat!["Invalid TAG name: \"", tag, "\"\n"]);
            }
        }
    }

    /// `-TAG=VALUE` and `-TAG<=FILE`
    fn assign(&mut self, arg: PStr, val: PStr, from_file: bool) {
        let w = &mut self.cmd.w;
        if from_file && !val.is_empty() && (val == "@" || has_name_codes(&val)) {
            // save new values before a value that depends on the file
            w.save_count += 1;
            w.new_values.push(NewValue::Save(w.save_count));
        }
        w.new_values.push(NewValue::Assign(arg.clone()));
        if is_mwg_tag(&arg) {
            self.use_mwg = true;
        } else if is_file_name(&arg) {
            w.sets_file_name = true;
        } else if let Some(m) =
            rx!(r"^([-_0-9A-Z]+:)*(geotag|geotime|geosync|geolocate)\b"; "i").captures(&arg)
        {
            if m[2].eq_ignore_ascii_case(b"geotime") {
                self.add_geotime = Some(PStr::EMPTY);
                return;
            }
            // add geotag/geosync/geolocate commands first
            w.new_values.rotate_right(1);
            let wanted = self.add_geotime.as_ref().is_none_or(|t| !t.is_empty());
            if m[2].eq_ignore_ascii_case(b"geotag") && wanted && !val.is_empty() {
                self.add_geotime = Some(cat![m.pstr(1), GEOTIME].into());
            }
        }
    }

    /// Check a tag that is copied with `-tagsFromFile`: "DST<SRC", "SRC>DST" or only "TAG".
    /// (As in the script, `redirect` is known only if this argument is the first of its kind.)
    fn copy_tag(&mut self, arg: &[u8], redirect: Option<u8>) {
        let sets_time = if redirect == Some(b'>') {
            self.use_mwg |= rx!(r"^(.*>\s*)?([-_0-9A-Z]+:)*1?mwg:"; "si").is_match(arg);
            self.cmd.w.sets_file_name |= rx!(r"\b(filename|directory|testname)#?$"; "i").is_match(arg);
            rx!(r"\bgeotime#?$"; "i").is_match(arg)
        } else {
            self.use_mwg |= rx!(r"^([^<]+<\s*(.*\$\{?)?)?([-_0-9A-Z]+:)*1?mwg:"; "si").is_match(arg);
            self.cmd.w.sets_file_name |= is_file_name(arg);
            rx!(r"^([-_0-9A-Z]+:)*geotime\b"; "i").is_match(arg)
        };
        if sets_time {
            self.add_geotime = Some(PStr::EMPTY);
        }
    }

    /// `-@ ARGFILE`
    fn arg_file(&mut self) -> Step {
        let name = self.true_arg("Expecting filename for -@ option\n")?;
        // switch to new ARGFILE if using chained -stay_open options
        match self.app.stay_open.state {
            StayOpenState::Waiting => {
                // defer remaining arguments until we close this argfile
                self.app.more_args = std::mem::take(&mut self.app.args).into();
            }
            StayOpenState::Switching => {
                let current = &self.app.stay_open.name;
                if !current.is_empty() && *current != "-" && name == *current {
                    // don't allow user to switch to the same -stay_open argfile
                    // because it will result in endless recursion
                    self.app.stay_open.state = StayOpenState::Reading;
                    let msg = cat!["Ignoring request to switch to the same -stay_open ARGFILE (", name, ")\n"];
                    self.cmd.warn(msg);
                    return Ok(());
                }
                self.app.stay_open.file = None;
                self.app.stay_open.state = StayOpenState::Waiting; // switch to this file
            }
            _ => {}
        }
        let mut file = self.et.open(&name, Mode::Read);
        if file.is_err() && !name.starts_with(b"/") {
            let alternate = cat![super::config::program_dir(), "/", name].into();
            file = self.et.open(&alternate, Mode::Read);
        }
        let Ok(file) = file else {
            return self.fail(cat!["Error opening arg file ", name, "\n"]);
        };
        if self.app.stay_open.state == StayOpenState::Waiting {
            self.app.stay_open.start(name, file);
            self.app.helped = true;
            self.app.read_stay_open();
            return Ok(());
        }
        let args = super::argfile::read_args(file);
        let rest = std::mem::take(&mut self.app.args);
        self.app.args = args.into_iter().chain(rest).collect::<VecDeque<_>>();
        Ok(())
    }

    /// `-list`, `-listw` and `-listx`, followed by an optional "-GROUP:All".
    fn list_tags(&mut self, arg: &PStr, name: &str) -> Step {
        if self.pass == 0 {
            self.next_pass.push(cat!["-", arg].into());
        }
        let group = self.app.args.front().and_then(|a| {
            let a = strip_dash(a)?;
            let a = a.strip_suffix(b"\n").unwrap_or(a);
            let i = a.iter().rposition(|&b| b == b':').filter(|&i| i > 0)?;
            let all = a[i + 1..].eq_ignore_ascii_case(b"all") || &a[i + 1..] == b"*";
            all.then(|| PStr::from(&a[..i]))
        });
        if group.is_some() {
            let next = self.next_arg();
            if self.pass == 0 {
                self.use_mwg |= group.is_some_and(|g| g.eq_ignore_ascii_case(b"mwg"));
                self.next_pass.extend(next);
                return Ok(());
            }
        } else if self.pass == 0 {
            return Ok(());
        }
        self.app.helped = true;
        if group.as_ref().is_some_and(|g| find(&g.to_ascii_uppercase(), b"IFD").is_some()) {
            self.cmd.warn("Can't list tags for specific IFD\n");
            return Ok(());
        }
        let group = group.filter(|g| *g != "all" && *g != "*" && g.truthy());
        self.print_tags(name, group.as_ref());
        Ok(())
    }
}

/// Load a module where the script does. (The order of Composite tags depends on the modules that
/// have been loaded.)
pub fn load_module(name: &str) {
    table::require(&format!("Image::ExifTool::{name}"));
}

/// Split "TAG=VALUE" or "TAG<=FILE". Returns the value or file name, and whether it is a file
/// name. (The value isn't complete if it contains more than one "=".)
fn split_assignment(arg: &PStr) -> Option<(PStr, bool)> {
    let m = rx!(r"^[^<]+(<?)=(.*)"; "s").captures(arg)?;
    Some((m.pstr(2), !m[1].is_empty()))
}

/// Is this a value for the -F option?
fn is_offset(s: &[u8]) -> bool {
    let digits = s.strip_prefix(b"-").or(s.strip_prefix(b"+")).unwrap_or(s);
    digits.iter().all(u8::is_ascii_digit)
}

fn is_tag_name(tag: &[u8]) -> bool {
    rx!(r"^([-_0-9A-Z*]+:)*([-_0-9A-Z*?]+)#?$"; "i").is_match(tag)
}

/// Replace the word "all" by "*".
pub fn all_to_star(tag: &PStr) -> PStr {
    rx!(r"\ball\b"; "i").replace_all(tag, |_| "*".into()).unwrap_or_else(|| tag.clone())
}

/// Replace each backslash with the character that follows it (`s/\\(.)/.../sg`).
pub fn unescape(s: &[u8], f: impl Fn(u8) -> Vec<u8>) -> PStr {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        match (s[i], s.get(i + 1)) {
            (b'\\', Some(&c)) => {
                out.extend(f(c));
                i += 2;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out.into()
}

/// Regular expression to split a value at a list separator.
fn split_pattern(sep: &[u8]) -> PStr {
    let quote = |b: &u8| if is_word(*b) { vec![*b] } else { vec![b'\\', *b] };
    let quoted: PStr = sep.iter().flat_map(quote).collect::<Vec<u8>>().into();
    // a space in the string matches zero or more white space characters
    let pattern = rx!(r"(\\ )+").replace_all(&quoted, |_| r"\s*".into()).unwrap_or(quoted);
    // but a single space alone matches one or more white space characters
    if pattern == r"\s*" { r"\s+".into() } else { pattern }
}

/// Double all "$" characters, which mark tag names in some arguments.
pub fn quote_dollars(s: &[u8]) -> PStr {
    replace(s, b"$", b"$$").into()
}

/// Take the first argument if a condition is true.
pub fn next_arg_if(args: &mut VecDeque<PStr>, condition: impl FnOnce(&PStr) -> bool) -> Option<PStr> {
    if args.front().is_some_and(condition) { args.pop_front() } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        assert_eq!(execute_id(b"-execute"), Some(None));
        assert_eq!(execute_id(b"\xe2\x88\x92EXECUTE12"), Some(Some("12".into())));
        assert_eq!(execute_id(b"-execute1x"), None);
        assert_eq!(execute_id(b"-execute2\n"), Some(Some("2".into())));
        assert_eq!(execute_id(b"execute"), None);
        assert!(is_mwg_tag(b"MWG:Keywords"));
        assert!(is_mwg_tag(b"XMP:1mwg:Keywords"));
        assert!(!is_mwg_tag(b"MWG"));
        assert!(!is_mwg_tag(b"a b:MWG:x"));
        assert!(is_file_name(b"File:System:FileName<x"));
        assert!(!is_file_name(b"FileNameX=y"));
        assert!(is_tag_name(b"EXIF:IFD0:Model#"));
        assert!(is_tag_name(b"*date?"));
        assert!(!is_tag_name(b"a?:b"));
        assert!(!is_tag_name(b"Foo.Bar"));
        assert!(!is_tag_name(b":Foo"));
        assert_eq!(all_to_star(&"All:EXIF:all#".into()), "*:EXIF:*#");
        assert_eq!(all_to_star(&"small-all".into()), "small-*");
    }

    #[test]
    fn line_breaks() {
        assert_eq!(without_line_break(b"g1\n"), b"g1");
        assert_eq!(without_line_break(b"csv=x\n\n"), b"csv=x\n");
        // these are compared exactly
        for option in ["ver\n", "Composite\n", "\n", "g1"] {
            assert_eq!(without_line_break(option.as_bytes()), option.as_bytes());
        }
    }

    #[test]
    fn assignments() {
        let split = |s: &str| split_assignment(&s.into()).map(|(v, f)| (v.to_text().into_owned(), f));
        assert_eq!(split("Title=a b"), Some(("a b".into(), false)));
        assert_eq!(split("Title="), Some(("".into(), false)));
        assert_eq!(split("Title<=x.txt"), Some(("x.txt".into(), true)));
        assert_eq!(split("Title<Model=x"), None);
        assert_eq!(split("Title"), None);
        assert_eq!(split("=x"), None);
    }

    #[test]
    fn separators() {
        // (results from the script)
        assert_eq!(split_pattern(b", "), "\\,\\s*");
        assert_eq!(split_pattern(b" "), "\\s+");
        assert_eq!(split_pattern(b"  "), "\\s+");
        assert_eq!(split_pattern(b"a  b c"), "a\\s*b\\s*c");
        assert_eq!(split_pattern(b"//"), "\\/\\/");
    }
}
