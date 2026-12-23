// SPDX-License-Identifier: GPL-3.0-or-later
//! The state of the program. The script keeps it in about 150 global variables, whose
//! names are given in the comments.

use super::diff::OtherFile;
use super::print_format::PrintFormat;
use crate::engine::ExifTool;
use crate::engine::extract::Source;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::formats::plot::Plot;
use crate::value::{Hv, Str, Value};
use crate::write::writer::{SetArg, SetOpts};
use indexmap::{IndexMap, IndexSet};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::File;

/// The command can't be carried out. The reason has been printed.
#[derive(Debug)]
pub struct Abort;

/// Result of a step that may end the command (`next Command`).
pub type Step<T = ()> = Result<T, Abort>;

/// What lasts for all commands of a session. (Commands are separated by `-execute`.)
#[derive(Default)]
pub struct App {
    /// `@ARGV`: arguments that haven't been processed yet.
    pub args: VecDeque<Str>,
    /// `@commonArgs`: arguments after `-common_args`, which are added to every command.
    pub common_args: Vec<Str>,
    /// `@moreArgs`: arguments to process when the `-stay_open` file is closed.
    pub more_args: Vec<Str>,
    pub stay_open: StayOpen,
    /// `$helped`: something useful was done, so don't show the help text if there are no files.
    pub helped: bool,
    /// `$pause`: wait for a key before exiting.
    pub pause: bool,
    /// `$rtnValPrev`: status of the previous command.
    pub prev_status: i32,
    /// `$rtnValApp`: exit status of the program: that of the last command that failed.
    pub exit_status: i32,
}

/// The file that arguments are read from with `-stay_open`.
#[derive(Default)]
pub struct StayOpen {
    /// `$stayOpen`
    pub state: StayOpenState,
    /// `$stayOpenFile`: name of the file.
    pub name: Str,
    /// `STAYOPEN`
    pub file: Option<File>,
    /// `$stayOpenBuff`: data that was read but not processed yet.
    pub buf: Vec<u8>,
    /// `$stayOpenStdin`: reading from a pipe that ends when the other side closes it.
    pub is_pipe: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum StayOpenState {
    /// Normal behavior.
    #[default]
    Off,
    /// Received "-stay_open true" and waiting for an argfile to keep open.
    Waiting,
    /// Reading from the open argfile.
    Reading,
    /// Waiting for `-@` to switch to a new argfile.
    Switching,
}

impl StayOpen {
    /// Is there an open argfile?
    pub fn is_open(&self) -> bool {
        self.state >= StayOpenState::Reading
    }

    /// Close the argfile, and go back to normal behavior.
    pub fn close(&mut self) {
        self.file = None;
        self.state = StayOpenState::Off;
    }
}

/// Style of an HTML output (`$html`).
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Html {
    #[default]
    No,
    /// `-h`: a table of tags.
    Table,
    /// `-htmlDump`: a hex dump of the EXIF data.
    Dump,
}

/// Style of a structured output (`$json`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Json {
    Json,
    Php,
}

/// `$binaryOutput`: treatment of binary data.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Binary {
    /// Print a description of binary data (undef).
    #[default]
    Off,
    /// `-b`: print the values and nothing else (1).
    Raw,
    /// `-b` with a structured format: binary data is encoded (0).
    Encoded,
}

/// Format of tag IDs (`$showTagID`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdFormat {
    Decimal,
    Hex,
}

/// Which files of a directory are written (`$scanWritable`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Writable {
    Any,
    /// Only files of this type, because it can't be created from others.
    Type(Str),
}

/// What to do with "_original" files (`$deleteOrig`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Originals {
    Restore,
    Delete { ask: bool },
}

/// How the original file is replaced (`$overwriteOrig`).
#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Overwrite {
    /// Keep the original with "_original" added to its name.
    #[default]
    No,
    /// Rename the new file.
    Replace,
    /// Copy the data of the new file to the original file.
    InPlace,
}

/// Dates of the original file that are given to the new file (`$preserveTime`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PreserveTime {
    No,
    /// Only the creation date (the default on Windows, because the new file is another one).
    Created,
    /// All dates (`-P`).
    All,
}

impl Default for PreserveTime {
    fn default() -> PreserveTime {
        if cfg!(windows) { PreserveTime::Created } else { PreserveTime::No }
    }
}

/// Origin of new values that are imported for each file (`$csv`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Database {
    Csv,
    Json,
}

impl Database {
    pub fn name(self) -> &'static str {
        match self {
            Database::Csv => "CSV",
            Database::Json => "JSON",
        }
    }
}

/// What tags on the command line are for (`$tagsFrom`).
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum TagsFrom {
    /// They are extracted.
    #[default]
    None,
    /// They are written with values from an imported database.
    Database,
    /// They are copied from another file.
    File,
}

/// Numbers of files for the summary.
#[derive(Default, Debug)]
pub struct Counts {
    /// `$count`: files read.
    pub read: i64,
    /// `$countBad`: files that couldn't be read.
    pub bad: i64,
    /// `$countBadCr`, `$countBadWr`: files not created and not written due to errors.
    pub bad_created: i64,
    pub bad_written: i64,
    /// `$countCopyWr`: files copied without being changed.
    pub copied: i64,
    /// `$countDir`: directories scanned.
    pub dirs: i64,
    /// `$countFailed`: files that failed the `-if` condition.
    pub failed: i64,
    /// `$countGoodCr`, `$countGoodWr`: files created and written.
    pub created: i64,
    pub written: i64,
    /// `$countNewDir`: directories created.
    pub new_dirs: i64,
    /// `$countSameWr`: files that were left unchanged.
    pub same: i64,
    /// `%countLink`: links created, and those that failed.
    pub hard_links: i64,
    pub bad_hard_links: i64,
    pub sym_links: i64,
    pub bad_sym_links: i64,
}

impl Counts {
    /// Files created and written, including those that failed or were left unchanged.
    pub fn total_written(&self) -> i64 {
        self.written + self.bad_written + self.same + self.copied + self.created + self.bad_created
    }

    pub fn any_links(&self) -> bool {
        self.hard_links + self.bad_hard_links + self.sym_links + self.bad_sym_links > 0
    }
}

/// Progress messages and the title of the terminal window.
#[derive(Default, Debug)]
pub struct Progress {
    /// `$progress`: the number of files is determined first if this is set, and shown if it
    /// is true.
    pub show: Option<bool>,
    /// `$progressCount`: number of files processed.
    pub count: i64,
    /// `$progressIncr`: show a message for every n-th file.
    pub incr: i64,
    /// `$progressMax`: total number of files.
    pub max: Option<i64>,
    /// `$progressNext`: number of the next file to show.
    pub next: Option<i64>,
    /// `$progStr`: text added to messages, or `None` if it isn't time for a message.
    pub text: Option<String>,
    /// `$windowTitle`: format of the window title.
    pub title: Option<Str>,
}

/// Text output files (`-w` and `-W`).
#[derive(Default)]
pub struct TextOut {
    /// `$textOut`: extension or name format.
    pub format: Option<Str>,
    /// `$textOut2`: name of the only output file, for formats that combine all files.
    pub single: Option<Str>,
    /// `$textOverwrite`: 1 to overwrite existing files, 2 to append to them, 3 to append
    /// only to files created by the same command.
    pub overwrite: i64,
    /// `$tagOut`: true for a file for each tag (`-W`), false to append all tags to one file.
    pub per_tag: Option<bool>,
    /// `%wext`: extensions to write (true) or not (false), "*" for all others.
    pub ext: HashMap<Str, bool>,
    /// `%created`, `%appended`
    pub created: IndexSet<Str>,
    pub appended: IndexSet<Str>,
    /// `%outComma`: files that need a comma before the next entry.
    pub comma: HashMap<Str, bool>,
    /// `%outTrailer`: text to add at the end of each file.
    pub trailer: IndexMap<Str, Str>,
    /// `%wroteHEAD`: files to which the header of the print format was written.
    pub wrote_head: HashSet<Str>,
}

/// An entry in the list of new values (`@newValues`).
#[derive(Clone, Debug)]
pub enum NewValue {
    /// Save the values set so far.
    Save(i64),
    /// "TAG=VALUE"
    Assign(Str),
}

/// Values that depend on the file being written (`@dynamicFiles`).
#[derive(Clone)]
pub enum Dynamic {
    /// `-tagsFromFile FMT`
    TagsFromFile(Str),
    /// `-TAG<=FMT`
    ValueFromFile { tag: Str, format: Str, opts: SetOpts },
    /// `-csv=FILE`, `-json=FILE`
    Database,
}

/// Values and tags to write.
#[derive(Default)]
pub struct Writing {
    /// `$isWriting`: number of tags set, or true for another reason.
    pub active: i64,
    /// `@newValues`
    pub new_values: Vec<NewValue>,
    pub dynamic: Vec<Dynamic>,
    /// `%setTags`: tags to set from each source file.
    pub set_tags: IndexMap<Str, Vec<SetArg>>,
    /// `%setTagsList`: earlier lists for the same source file.
    pub set_tags_list: HashMap<Str, Vec<Vec<SetArg>>>,
    /// `$saveCount`: number of times that new values are (or will be) saved.
    pub save_count: i64,
    /// `$dbSaveCount`: save count of the last imported database.
    pub db_save_count: i64,
    /// `$dbAdd`: add values of the database to existing lists.
    pub db_add: i64,
    /// `%database`: imported values by file name.
    pub database: Hv,
    /// `$outOpt`: output file or directory.
    pub out: Option<Str>,
    /// `$noCopy`: don't create the output file if nothing changed (`-o-`).
    pub no_copy: bool,
    pub overwrite: Overwrite,
    /// `$preserveTime`
    pub preserve_time: PreserveTime,
    /// `%preserveTime`: dates to set again at the end.
    pub times: IndexMap<Str, [Option<f64>; 3]>,
    /// `$doSetFileName`: the name of the file may be changed.
    pub sets_file_name: bool,
    /// `%usedFileName`: names used by the TestName feature.
    pub used_names: HashMap<Str, bool>,
}

impl Writing {
    /// Was an output file or directory specified? (An empty name and "0" are false in Perl, and
    /// only used when a file is written.)
    pub fn has_output(&self) -> bool {
        self.out.as_ref().is_some_and(Str::truthy)
    }
}

/// Information collected for CSV output.
#[derive(Default)]
pub struct Csv {
    /// `$csvDelim`
    pub delim: Str,
    /// `@csvFiles`: files in the order they were read.
    pub files: Vec<Str>,
    /// Values of each file by lower case tag name.
    pub values: HashMap<Str, HashMap<Str, Option<Str>>>,
    /// `@csvTags`: order of the tags if there is only one file.
    pub order: Vec<Str>,
    /// `%csvTags`: names of all tags by lower case name (empty if not found in any file).
    pub tags: HashMap<Str, Str>,
}

/// One command: its arguments, and everything that is remembered while it is carried out.
pub struct Command {
    /// `$rtnVal`: 0 if there was no error.
    pub status: i32,
    pub count: Counts,

    // ---- what to read ------------------------------------------------------------
    /// `@files`
    pub files: Vec<Str>,
    /// `$srcStdin`: one of the files is the standard input.
    pub src_stdin: bool,
    /// `@tags`: tags to extract, or to write from a database.
    pub tags: Vec<Str>,
    /// `@exclude`
    pub exclude: Vec<Str>,
    /// `@csvExclude`: tags excluded from the import of a database.
    pub db_exclude: Vec<Str>,
    /// `@requestTags`: tags used in `-if` and `-p` arguments.
    pub request_tags: Vec<Str>,
    /// `@condition`
    pub conditions: Vec<Str>,
    /// `$_` when conditions are evaluated: the last argument, or undef for the files of a
    /// directory. Conditions can change it.
    pub topic: RefCell<Value>,
    /// A condition asked for stopping after this file, or for skipping the other files in this directory.
    pub end: bool,
    pub end_dir: bool,
    /// `$fastCondition`: level of `-fast` when evaluating conditions.
    pub fast_condition: Option<i64>,
    /// `$failCondition`: the condition is known to be false.
    pub fail_condition: bool,
    /// `@srcFmt`: names of source files.
    pub src_formats: Vec<Str>,
    /// `%altFile`: names of alternate files by group ("file1").
    pub alt_files: BTreeMap<Str, Str>,
    /// `$diff`: name format of the file to compare with.
    pub diff: Option<Str>,
    /// This file, after it was read.
    pub other_file: Option<Box<OtherFile>>,
    /// `$geoOnly`: only geolocation tags are wanted.
    pub geo_only: bool,
    /// `$recurse`: 1 to scan subdirectories, 2 to include hidden ones.
    pub recurse: i64,
    /// `$listDir`: treat directories as files.
    pub list_dir: bool,
    /// `$doUnzip`: read files with extension .gz and .bz2.
    pub unzip: bool,
    /// `%filterExt`: extensions to accept or not.
    pub filter_ext: HashMap<Str, bool>,
    /// `$filterFlag`: 1 deny extensions, 2 accept only some, 4 accept more.
    pub filter_flag: i64,
    /// `%ignore`: names of directories to ignore.
    pub ignore: HashSet<Str>,
    /// `$ignoreHidden`
    pub ignore_hidden: bool,
    pub scan_writable: Option<Writable>,
    pub originals: Option<Originals>,
    /// `@fileOrder`: tags to sort the files by.
    pub file_order: Vec<Str>,
    /// `$fileOrderFast`
    pub file_order_fast: Option<i64>,

    // ---- output format -----------------------------------------------------------
    /// `$outFormat`: -1 long, 0 normal, 1 tag names, 2 no alignment, 3 only values.
    pub format: i64,
    pub html: Html,
    pub json: Option<Json>,
    pub xml: bool,
    /// `$csv`: print CSV, or import a database if writing.
    pub csv: Option<Database>,
    pub plot: Option<Box<Plot>>,
    /// `%printFmt`
    pub print_format: PrintFormat,
    /// `$argFormat`: format of ExifTool arguments.
    pub arg_format: bool,
    /// `$tabFormat`: columns separated by tabs.
    pub tab_format: bool,
    pub binary: Binary,
    /// `$noBinary`: ignore binary tags.
    pub no_binary: bool,
    /// `$showGroup`: families of groups to show ("0:1").
    pub show_group: Option<String>,
    /// `$allGroup`: show the group for each tag.
    pub all_group: Option<bool>,
    pub show_id: Option<IdFormat>,
    /// `$forcePrint`: value for missing tags.
    pub force_print: Option<Str>,
    /// `$escapeHTML`, `$escapeXML`, `$escapeC`
    pub escape_html: bool,
    pub escape_xml: bool,
    pub escape_c: bool,
    /// `$listSep`, `$binSep`, `$binTerm`: separators for list items, and terminator.
    pub list_sep: Str,
    pub bin_sep: Option<Str>,
    pub bin_term: Option<Str>,
    /// `$joinLists`: print a list as one string.
    pub join_lists: bool,
    /// `$listItem`: print only this item of lists.
    pub list_item: Option<i64>,
    /// `$structOpt`: value of the Struct option.
    pub structured: bool,
    /// `$sortOpt`: `-sort`, or `--sort`.
    pub sort: Option<bool>,
    /// `$langOpt`
    pub lang: Option<Str>,
    /// `$setCharset`: character set given with `-charset`, or "default".
    pub charset: Option<Str>,
    /// `$altEnc`: character set of the output if it isn't UTF-8.
    pub alt_charset: Option<Str>,
    /// `$fixLen`: descriptions may have characters of more than one byte.
    pub count_columns: bool,

    // ---- messages and output -----------------------------------------------------
    /// `$quiet`: 1 for no messages, 2 for no warnings.
    pub quiet: i64,
    /// `$verbose`
    pub verbose: Option<i64>,
    /// `$vout`: destination of verbose messages.
    pub vout: OutFile,
    /// `$disableOutput`: print only verbose messages.
    pub no_output: bool,
    /// `$fileHeader`, `$fileTrailer`: printed before the first and after the last file.
    pub header: Vec<u8>,
    pub trailer: Str,
    /// `$comma`: the next entry needs a comma.
    pub comma: bool,
    /// `$sectHeader`, `$sectTrailer`: current section of the print format.
    pub section: Option<Str>,
    pub section_trailer: Str,
    pub text_out: TextOut,
    pub csv_out: Csv,
    pub progress: Progress,
    /// `@efile`: files for the names of files with errors (0), unchanged (1), that failed
    /// the condition (2), updated (3) and created (4).
    pub efile: [Option<Str>; 5],
    /// `@echo3`, `@echo4`: text for standard output and standard error at the end.
    pub echo_out: Vec<Str>,
    pub echo_err: Vec<Str>,
    /// `$executeID`: number of the `-execute` option.
    pub execute_id: Option<Str>,
    /// `$binaryStdout`: binary data is written to the standard output.
    pub binary_stdout: bool,

    // ---- writing -----------------------------------------------------------------
    pub w: Writing,
    /// `@delFiles`: originals to delete.
    pub to_delete: Vec<Str>,

    // ---- while processing files --------------------------------------------------
    /// `$multiFile`: more than one file is processed.
    pub multi_file: bool,
    /// `$doGlob` is 2: some file names had wildcards (only on Windows).
    pub used_wildcards: bool,
    /// `$validFile`: a file wasn't rejected because of its extension.
    pub valid_file: bool,
    /// `$filtered`: a file was rejected because of its extension.
    pub filtered: bool,
    /// `%endDir`: directories to skip because of `EndDir()`.
    pub end_dirs: HashSet<Str>,
    /// `$seqFileNum`, `$seqFileDir`: number of the file, and its number in the directory.
    pub seq_num: i64,
    pub seq_dir: i64,
    /// `%seqFileDir`
    pub seq_dirs: HashMap<Str, i64>,
    /// `%utf8FileName`: files whose names are known to be UTF-8.
    pub utf8_names: HashSet<Str>,
    /// `%warnedOnce`
    pub warned: HashSet<Str>,
    /// `$rafStdin`: standard input, kept to read it again.
    pub stdin: Option<Raf>,
    /// `$purge`: remove generated tag definitions from memory after each file.
    pub purge: Option<i64>,
}

impl Default for Command {
    fn default() -> Command {
        Command {
            status: 0,
            count: Counts::default(),
            files: Vec::new(),
            src_stdin: false,
            tags: Vec::new(),
            exclude: Vec::new(),
            db_exclude: Vec::new(),
            request_tags: Vec::new(),
            conditions: Vec::new(),
            topic: RefCell::default(),
            end: false,
            end_dir: false,
            fast_condition: None,
            fail_condition: false,
            src_formats: Vec::new(),
            alt_files: BTreeMap::new(),
            diff: None,
            other_file: None,
            geo_only: false,
            recurse: 0,
            list_dir: false,
            unzip: false,
            filter_ext: HashMap::new(),
            filter_flag: 0,
            ignore: HashSet::new(),
            ignore_hidden: false,
            scan_writable: None,
            originals: None,
            file_order: Vec::new(),
            file_order_fast: None,
            format: 0,
            html: Html::No,
            json: None,
            xml: false,
            csv: None,
            plot: None,
            print_format: PrintFormat::default(),
            arg_format: false,
            tab_format: false,
            binary: Binary::Off,
            no_binary: false,
            show_group: None,
            all_group: None,
            show_id: None,
            force_print: None,
            escape_html: false,
            escape_xml: false,
            escape_c: false,
            list_sep: ", ".into(),
            bin_sep: None,
            bin_term: None,
            join_lists: false,
            list_item: None,
            structured: false,
            sort: None,
            lang: None,
            charset: None,
            alt_charset: None,
            count_columns: false,
            quiet: 0,
            verbose: None,
            vout: OutFile::stdout(),
            no_output: false,
            header: Vec::new(),
            trailer: Str::EMPTY,
            comma: false,
            section: None,
            section_trailer: Str::EMPTY,
            text_out: TextOut::default(),
            csv_out: Csv { delim: ",".into(), ..Csv::default() },
            progress: Progress { incr: 1, text: Some(String::new()), ..Progress::default() },
            efile: Default::default(),
            echo_out: Vec::new(),
            echo_err: Vec::new(),
            execute_id: None,
            binary_stdout: false,
            w: Writing::default(),
            to_delete: Vec::new(),
            multi_file: false,
            used_wildcards: false,
            valid_file: false,
            filtered: false,
            end_dirs: HashSet::new(),
            seq_num: 0,
            seq_dir: 0,
            seq_dirs: HashMap::new(),
            utf8_names: HashSet::new(),
            warned: HashSet::new(),
            stdin: None,
            purge: None,
        }
    }
}

impl Command {
    /// The verbose level (0 if the option wasn't used).
    pub fn verbose(&self) -> i64 {
        self.verbose.unwrap_or(0)
    }

    pub fn is_writing(&self) -> bool {
        self.w.active != 0
    }

    /// Write binary data to the standard output (`binmode`). This also writes its buffer.
    pub fn set_binary_stdout(&mut self) {
        if !self.binary_stdout {
            OutFile::stdout().set_binary();
            self.binary_stdout = true;
        }
    }

    /// Is the group printed for each tag?
    pub fn group_for_all(&self) -> bool {
        self.all_group == Some(true)
    }

    /// Source for reading a file. The standard input is buffered if it may have to be read
    /// more than once.
    pub fn infile(&mut self, file: &Str, buffer_stdin: bool) -> Source {
        if *file == "-" && (buffer_stdin || self.stdin.is_some()) {
            if let Some(raf) = &self.stdin {
                raf.seek(0, 0); // rewind
            }
            return self.stdin.get_or_insert_with(Raf::stdin_again).clone().into();
        }
        file.into()
    }

    /// Convert a file name to the character set of the output.
    pub fn convert_file_name(&self, et: &mut ExifTool, file: &Str) -> Str {
        if !self.utf8_names.contains(file) {
            return et.convert_file_name(file);
        }
        let old = et.set_option("CharsetFileName", "UTF8");
        let name = et.convert_file_name(file);
        et.set_option("CharsetFileName", old);
        name
    }
}
