// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a file: from the arguments of `ImageInfo` to the finished set of tags.

use super::binary::{byte_order, set_order};
use super::convert::convert_file_size;
use super::dirinfo::DirInfo;
use super::filetype::{self, Module};
use super::info::{get_tag_name, Info};
use super::insert::Missing;
use super::options::{split_tag_arg, to_list};
use super::raf::Raf;
use super::registry::find_code;
use super::stack::{Level, MAX_FILES, TOO_DEEP};
use super::table::{get_tag_table, require, Table};
use super::{files, generate, image_hash, shortcuts, EtHandle, ExifTool};
use crate::perl::num::to_num_warn;
use crate::perl::symtab::{is_mac, is_windows};
use crate::perl::{CodeRef, Hv, PStr, Sv};
use rustc_hash::FxHashSet;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Where information is read from. Functions that read a file accept everything that can be
/// converted to this:
///
/// ```
/// use exifx::Source;
/// // a string or path is the name of a file
/// let by_name = Source::from("photo.jpg");
/// // bytes are the contents of a file
/// let contents: Vec<u8> = b"\xff\xd8\xff\xd9".to_vec();
/// let info = exifx::image_info(contents);
/// ```
///
/// A [`std::fs::File`] can be used too, and a [`Raf`] for other streams.
#[derive(Clone)]
pub enum Source {
    /// Name of a file ("-" for standard input, "cmd |" to read from a command).
    File(PStr),
    /// An open file, a stream or data in memory.
    Raf(Raf),
}

impl From<&str> for Source {
    fn from(s: &str) -> Source {
        Source::File(s.into())
    }
}
impl From<String> for Source {
    fn from(s: String) -> Source {
        Source::File(s.into())
    }
}
impl From<&Path> for Source {
    fn from(p: &Path) -> Source {
        Source::File(p.as_os_str().as_encoded_bytes().into())
    }
}
impl From<PathBuf> for Source {
    fn from(p: PathBuf) -> Source {
        p.as_path().into()
    }
}
impl From<Vec<u8>> for Source {
    fn from(contents: Vec<u8>) -> Source {
        Source::Raf(Raf::from_data(contents))
    }
}
impl From<File> for Source {
    fn from(f: File) -> Source {
        Source::Raf(Raf::from_file(f))
    }
}
impl From<PStr> for Source {
    fn from(s: PStr) -> Source {
        Source::File(s)
    }
}
impl From<&PStr> for Source {
    fn from(s: &PStr) -> Source {
        Source::File(s.clone())
    }
}
impl From<Raf> for Source {
    fn from(r: Raf) -> Source {
        Source::Raf(r)
    }
}

/// `ImageInfo($file)`: all information from a file, with the default options. See
/// [`ExifTool::image_info`].
///
/// ```no_run
/// let info = exifx::image_info("photo.jpg");
/// println!("{} by {}", info.text("Title"), info.text("Artist"));
/// ```
pub fn image_info(src: impl Into<Source>) -> Info {
    ExifTool::new().image_info(src, &[])
}

const SEEK_ERROR: &str = "Error seeking in file";

/// How reading a file ended.
enum Outcome {
    /// It is a directory.
    Directory,
    /// The file type is known (but there may have been an error).
    Known,
    Unknown,
}

/// The settings that `ExtractInfo` reads before it evaluates its arguments. They decide about the
/// tags that are only generated on request, so the tags that are given in the same call don't
/// count for those.
#[derive(Clone, Default, Debug)]
pub(crate) struct CallState {
    /// The tags that were requested before
    requested: FxHashSet<PStr>,
    request_all: Sv,
    fast_scan: f64,
    html_dump: bool,
}

impl CallState {
    /// `$$req{$tag}`; the name is in lower case.
    fn wants(&self, tag: &str) -> bool {
        self.requested.contains(tag.as_bytes())
    }
}

/// What is known about the current file from the file system.
#[derive(Default)]
struct Input {
    /// Process an embedded file with the state of the main file.
    reentry: bool,
    /// File name that determines the possible types. This isn't the same as the
    /// file name when reading from a pipe.
    realname: PStr,
    is_dir: bool,
    /// Size of the resource fork (macOS).
    resource_size: u64,
    /// Does it have a Zone.Identifier stream (Windows)?
    has_zone: bool,
}

/// What is needed to identify a file.
struct Identify {
    /// Upper case extension of the file name.
    ext: Option<PStr>,
    /// Types that this extension may have.
    types: Vec<PStr>,
    /// Data at the start of the file, and its position.
    start: PStr,
    pos: i64,
    fast: f64,
}

/// Results of `stat` that are only returned on request.
struct FileInfo {
    mode: i64,
    dev: i64,
    ino: i64,
    nlink: i64,
    uid: i64,
    gid: i64,
    rdev: i64,
    /// (not on Windows)
    block_size: Option<i64>,
    blocks: Option<i64>,
    /// Attributes of a Windows file.
    attributes: Option<u32>,
}

impl FileInfo {
    #[cfg(unix)]
    fn new(m: &Metadata) -> FileInfo {
        use std::os::unix::fs::MetadataExt;
        FileInfo {
            mode: m.mode().into(),
            dev: m.dev() as i64,
            ino: m.ino() as i64,
            nlink: m.nlink() as i64,
            uid: m.uid().into(),
            gid: m.gid().into(),
            rdev: m.rdev() as i64,
            block_size: Some(m.blksize() as i64),
            blocks: Some(m.blocks() as i64),
            attributes: None,
        }
    }

    #[cfg(not(unix))]
    fn new(m: &Metadata) -> FileInfo {
        // (the mode bits that Perl makes up on Windows)
        let mode = if m.is_dir() { 0o40777 } else { 0o100_666 };
        let mode = if m.permissions().readonly() { mode & !0o222 } else { mode };
        #[cfg(windows)]
        let attributes = Some(std::os::windows::fs::MetadataExt::file_attributes(m));
        #[cfg(not(windows))]
        let attributes = None;
        FileInfo { mode, attributes, ..FileInfo::windows_device() }
    }

    /// A device of Windows such as "nul".
    fn windows_device() -> FileInfo {
        FileInfo {
            mode: 0o20000,
            dev: 0,
            ino: 0,
            nlink: 1,
            uid: 0,
            gid: 0,
            rdev: 0,
            block_size: None,
            blocks: None,
            attributes: None,
        }
    }
}

/// Name of the resource fork of a file on macOS.
fn resource_fork(filename: &PStr) -> PStr {
    [&filename[..], b"/..namedfork/rsrc"].concat().into()
}

/// Find a JPEG or TIFF header in data. Returns its position and the file type.
fn find_image(d: &[u8]) -> Option<(i64, &'static str)> {
    (0..d.len()).find_map(|i| match &d[i..] {
        [0xff, 0xd8, 0xff, ..] => Some((i as i64, "JPEG")),
        [b'M', b'M', 0, 0x2a, ..] | [b'I', b'I', 0x2a, 0, ..] => Some((i as i64, "TIFF")),
        _ => None,
    })
}

/// `[-\w]`
fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

/// Find the name of an XMP tag with its group in an argument (`/(xmp-.*:[-\w]+)#?/i`).
fn xmp_tag(s: &[u8]) -> Option<&[u8]> {
    let start = s.windows(4).position(|w| w.eq_ignore_ascii_case(b"xmp-"))?;
    let s = &s[start..];
    let colon = (4..s.len().saturating_sub(1)).rev().find(|&i| s[i] == b':' && is_name_char(s[i + 1]))?;
    let n = s[colon + 1..].iter().take_while(|&&b| is_name_char(b)).count();
    Some(&s[..colon + 1 + n])
}

impl ExifTool {
    /// `$self->ImageInfo($file, @tags)`: read a file and return the values of the
    /// requested tags (all if none are given). Tags may have groups, wildcards, a
    /// leading "-" to exclude them, or a trailing "#" for unconverted values.
    ///
    /// If the file can't be read, there is a tag "Error" with a message. Problems with parts
    /// of the file are in "Warning".
    ///
    /// ```no_run
    /// let mut et = exifx::ExifTool::new();
    /// let tags = ["Model", "GPS*", "Orientation#", "XMP:all", "-XMP:Subject"];
    /// let info = et.image_info("photo.jpg", &tags);
    /// if let Some(e) = info.get("Error") {
    ///     eprintln!("{e}");
    /// }
    /// ```
    ///
    /// @perl Image::ExifTool::ImageInfo
    pub fn image_info(&mut self, src: impl Into<Source>, tags: &[&str]) -> Info {
        self.image_info_list(src, tags).0
    }

    /// `$self->ImageInfo($file, \@tags)`: same as [`ExifTool::image_info`], and also returns the
    /// sorted list of tag keys, with those of requested tags that don't exist (see
    /// [`ExifTool::get_info_list`]).
    pub fn image_info_list(&mut self, src: impl Into<Source>, tags: &[&str]) -> (Info, Vec<PStr>) {
        let saved = self.options.clone();
        self.set_source(src.into());
        self.parse_tag_args(tags);
        self.extract_info();
        let info = self.get_info_list();
        self.options = saved;
        info
    }

    fn set_source(&mut self, src: Source) {
        (self.filename, self.raf) = match src {
            Source::File(f) => (Some(f), None),
            // (an empty name indicates that we have a file but didn't open it)
            Source::Raf(r) => (Some(PStr::EMPTY), Some(r)),
        };
    }

    /// The part of `ParseArguments` that handles tag names: sets the requested and
    /// excluded tags.
    ///
    /// @perl Image::ExifTool::ParseArguments
    pub fn parse_tag_args<T: AsRef<[u8]>>(&mut self, tags: &[T]) {
        crate::perl::modules::load("Scalar::Util"); // (by the module overload)
        self.requested_tags.clear();
        if !self.flag("ReqTagAlreadySet") {
            self.req_tag_lookup.clear();
        }
        self.excl_tag_lookup.clear();
        self.excl_xmp_lookup = None;
        let mut exclude: Vec<PStr> = Vec::new();
        for t in tags.iter().map(AsRef::as_ref) {
            match t.strip_prefix(b"-") {
                Some(t) => exclude.push(t.into()),
                None => self.requested_tags.push(t.into()),
            }
        }
        // add additional requested tags to lookup
        if self.options.request_tags.truthy() {
            self.req_tag_lookup.extend(to_list(&self.options.request_tags));
        }
        // expand shortcuts in tag arguments if provided
        shortcuts::expand(&mut self.requested_tags, false);
        // initialize lookup for requested tags
        for t in &self.requested_tags {
            let Some((groups, tag)) = split_tag_arg(t, true) else { continue };
            if !tag.is_empty() && tag != b"0" {
                self.req_tag_lookup.insert(tag.to_ascii_lowercase().into());
            }
            for g in groups.split(|&b| b == b':').filter(|_| !groups.is_empty()) {
                self.req_tag_lookup.insert([&g.to_ascii_lowercase()[..], b":"].concat().into());
            }
        }
        if !exclude.is_empty() {
            // must add existing excluded tags
            if self.options.exclude.truthy() {
                exclude.extend(to_list(&self.options.exclude));
            }
            // expand shortcuts in new exclude list
            shortcuts::expand(&mut exclude, true); // (also remove '#' suffix)
            self.options.exclude = Sv::list(exclude.into_iter().map(Sv::Str).collect());
        }
        // generate lookup for excluded tags
        if self.options.exclude.truthy() {
            for t in to_list(&self.options.exclude) {
                let name = t.strip_suffix(b"#").unwrap_or(&t);
                let n = name.iter().rev().take_while(|&&b| is_name_char(b)).count();
                if n > 0 {
                    self.excl_tag_lookup.insert(name[name.len() - n..].to_ascii_lowercase().into());
                }
                if let Some(t) = xmp_tag(&t) {
                    self.excl_xmp_lookup.get_or_insert_default().insert(t.to_ascii_lowercase().into());
                }
            }
            // exclude list is used only for the lookup when TAGS_FROM_FILE is set
            if self.flag("TAGS_FROM_FILE") {
                self.options.exclude = Sv::Undef;
            }
        }
    }

    /// `$self->ExtractInfo($file, @tags)`: extract information from a file, which can
    /// then be read with [`ExifTool::get_info`] and [`ExifTool::get_value`]. The options
    /// are not changed. Returns false if the file couldn't be read or wasn't recognized.
    ///
    /// In contrast to [`ExifTool::image_info`], this doesn't convert the values. Tags that are only
    /// generated on request, such as "FilePath" or "ImageDataHash", have to be requested before: those in
    /// `tags` are only found when the next file is read.
    ///
    /// ```no_run
    /// let mut et = exifx::ExifTool::new();
    /// if et.extract_file("photo.jpg", &[]) {
    ///     let camera = et.get_info_for(&["Make", "Model", "LensID"]);
    ///     let gps = et.get_info_for(&["GPS:all"]);
    /// }
    /// ```
    pub fn extract_file(&mut self, src: impl Into<Source>, tags: &[&str]) -> bool {
        let state = self.call_state();
        let saved = self.options.clone();
        self.set_source(src.into());
        self.parse_tag_args(tags);
        let ok = self.extract_with(state);
        self.options = saved;
        ok
    }

    /// `$self->ExtractInfo()`: extract information from the current file. Returns
    /// false if the file couldn't be read or wasn't recognized.
    ///
    /// @perl Image::ExifTool::ExtractInfo
    pub fn extract_info(&mut self) -> bool {
        let state = self.call_state();
        self.extract_with(state)
    }

    /// The settings for [`ExifTool::extract_with`].
    pub(crate) fn call_state(&self) -> CallState {
        CallState {
            requested: self.req_tag_lookup.clone(),
            request_all: self.options.request_all.clone(),
            fast_scan: self.options.fast_scan.to_num(),
            html_dump: self.options.html_dump.truthy(),
        }
    }

    /// `$self->ExtractInfo(...)` after the arguments have been evaluated. `state` has the settings
    /// from before that.
    pub(crate) fn extract_with(&mut self, state: CallState) -> bool {
        let validate = state.wants("validate");
        let saved = (state.html_dump || validate).then(|| self.options.clone());
        // require duplicates for html dump
        if state.html_dump {
            self.set_option("Duplicates", 1);
        }
        // enable Validate option if Validate tag is requested
        if validate {
            self.set_option("Validate", 1);
        }
        // ignore all tags and set ExtractEmbedded if outputting CSV directly
        if self.options.print_csv.truthy() {
            let mut all = Hv::new();
            all.insert("all".into(), Sv::Int(1));
            self.options.ignore_tags = Sv::hash(all);
            self.set_option("ExtractEmbedded", 1);
        }
        self.call = state;
        let ok = self.extract_main();
        // restore original options
        if let Some(o) = saved {
            self.options = o;
        }
        self.delete("InExtract");
        ok
    }

    /// Extract information from the current file, and finish with the tags that aren't in
    /// the file.
    fn extract_main(&mut self) -> bool {
        // initialize ExifTool object members
        self.init();
        self.set("InExtract", 1); // set flag indicating we are inside ExtractInfo
        self.w.maker_note_fixup = None;
        self.w.maker_note_byte_order = None;
        let start = Instant::now();
        self.generated_tags();
        let known = match self.process_source(false) {
            Outcome::Directory => return true,
            Outcome::Unknown => false,
            Outcome::Known => true,
        };
        // Note: This should be the only tag generated after build_composite_tags(),
        // and as such it can't be used in user-defined Composite tags
        if self.call.wants("processingtime") || self.call.request_all.truthy() {
            self.found_tag("ProcessingTime", start.elapsed().as_secs_f64());
        }
        self.count_warnings();
        // call cleanup routines if necessary
        for f in std::mem::take(&mut self.cleanup) {
            f(self);
        }
        self.clean_up_perl();
        known && !self.value.contains_key(&b"Error"[..])
    }

    /// Call the subroutines that Perl code has given to `AddCleanup`.
    fn clean_up_perl(&mut self) {
        let subs = self.delete("Cleanup");
        let subs: Vec<Sv> = subs.as_list().map(|l| l.clone()).unwrap_or_default();
        for sub in subs {
            if let Sv::Code(code) = sub {
                if let Err(e) = self.call_uncaught(&code, &mut [Sv::Et]) {
                    crate::perl::warn(e);
                }
            }
        }
    }

    /// `$self->ExtractInfo($raf, { ReEntry => 1 })`: process an embedded file with the
    /// state of the current one.
    pub fn extract_embedded(&mut self, raf: Raf) -> bool {
        let level = Level::enter().filter(|_| self.embedded_level < MAX_FILES);
        if level.is_none() {
            self.warn(TOO_DEEP);
            return false;
        }
        self.embedded_level += 1;
        // save necessary members for restoring later
        let saved_raf = self.raf.replace(raf);
        let processed = std::mem::take(&mut self.processed);
        let (exif_data, exif_pos) = (self.exif_data.take(), self.exif_pos.take());
        let file_type = self.file_type.clone();
        let order = byte_order();
        let state = self.call_state();
        let outer = std::mem::replace(&mut self.call, state);
        let result = self.process_source(true);
        self.call = outer;
        if !matches!(result, Outcome::Directory) {
            self.count_warnings();
        }
        self.embedded_level -= 1;
        self.raf = saved_raf;
        self.processed = processed;
        self.exif_data = exif_data;
        self.exif_pos = exif_pos;
        self.file_type = file_type;
        set_order(order);
        // (the type may be unknown without an Error when processing sub-documents)
        match result {
            Outcome::Directory => true,
            Outcome::Known => !self.value.contains_key(&b"Error"[..]),
            Outcome::Unknown => false,
        }
    }

    /// Tags that have nothing to do with the contents of the file.
    fn generated_tags(&mut self) {
        let all = self.call.request_all.truthy();
        let want = |et: &ExifTool, tag: &str| all || et.call.wants(tag);
        // return our version number
        self.found_tag("ExifToolVersion", super::config::version());
        if want(self, "now") {
            let now = self.time_now(true);
            self.found_tag("Now", now);
        }
        if want(self, "newguid") {
            self.found_tag("NewGUID", generate::new_guid());
        }
        if want(self, "newuuid") {
            self.found_tag("NewUUID", generate::new_uuid());
        }
        // generate sequence number if necessary
        if want(self, "filesequence") {
            self.found_tag("FileSequence", self.file_sequence);
        }
        // create hash object if ImageDataHash is requested
        if self.call.wants("imagedatahash") {
            self.image_hash = Some(image_hash::ImageHash::new(&self.options.image_hash_type.to_text()));
        }
        self.file_sequence += 1; // count files read
    }

    /// Open the current file if necessary, and process it.
    fn process_source(&mut self, reentry: bool) -> Outcome {
        // name of the file, if we have to open it (or already did for the main document)
        let filename = self.filename.clone().filter(|f| !f.is_empty());
        let mut input = Input { reentry, realname: filename.clone().unwrap_or_default(), ..Input::default() };
        if self.raf.is_none() {
            let Some(name) = &filename else {
                self.error("No file specified");
                return Outcome::Unknown;
            };
            if *name != "-" {
                self.file_name_tags(name, &mut input);
            }
            match self.open_raf(name) {
                Ok(raf) => self.raf = Some(raf),
                Err(_) if self.is_directory(name) => input.is_dir = true,
                Err(_) => {
                    self.error("Error opening file");
                    // continue to process alt files if necessary
                    self.done_extract();
                    return Outcome::Unknown;
                }
            }
        }
        let raf = self.raf.clone();
        if !reentry {
            self.file_system_tags(raf.as_ref(), filename.as_ref(), &mut input);
        }
        // do whatever else we can with directories, then return
        let Some(raf) = raf.filter(|_| !input.is_dir) else {
            self.found_tag("FileType", "DIR");
            self.found_tag("FileTypeExtension", "");
            self.done_extract();
            if let Some(raf) = &self.raf {
                raf.close();
            }
            return Outcome::Directory;
        };
        let known = self.process_file(&raf, &input);
        if known { Outcome::Known } else { Outcome::Unknown }
    }

    // ---- file system information ------------------------------------------------------------

    /// Tags for the name of the file.
    fn file_name_tags(&mut self, filename: &PStr, input: &mut Input) {
        let want = |et: &ExifTool, tag: &str| {
            let all = et.call.request_all.truthy() && !et.excl_tag_lookup.contains(tag.as_bytes());
            all || et.call.wants(tag)
        };
        // extract file name from pipe if necessary
        if filename.ends_with(b"|") {
            let mut quoted = filename.split(|&b| b == b'"').skip(1);
            if let (Some(name), Some(_)) = (quoted.next(), quoted.next()) {
                input.realname = name.into();
            }
        }
        let (dir, name) = files::split_file_name(&input.realname);
        self.found_tag("FileName", &name);
        if want(self, "basename") {
            let end = name.iter().rposition(|&b| b == b'.').unwrap_or(name.len());
            self.found_tag("BaseName", name.slice(..end));
        }
        if !dir.is_empty() {
            self.found_tag("Directory", dir);
        }
        if want(self, "filepath") {
            match self.absolute_path(filename) {
                Some(p) => {
                    self.found_tag("FilePath", p);
                }
                None if self.call.wants("filepath") => {
                    self.warn("The Perl Cwd module must be installed to use FilePath");
                }
                None => {}
            }
        }
        if is_mac() && !self.flag("IN_RESOURCE") {
            // get size of resource fork on Mac OS
            let path = self.encode_file_name(&resource_fork(filename));
            input.resource_size = std::fs::metadata(path).map_or(0, |m| m.len());
        }
        if is_windows() {
            // check to see if Zone.Identifier file exists in Windows
            let zone = [&filename[..], b":Zone.Identifier"].concat().into();
            input.has_zone = self.encode_file_name(&zone).exists();
        }
    }

    /// Absolute path of a file with forward slashes. The file itself doesn't have to exist.
    pub fn absolute_path(&mut self, file: &PStr) -> Option<PStr> {
        let name = files::path_bytes(&self.encode_file_name(file));
        if is_windows() && self.options.windows_long_path.truthy() {
            return Some(files::forward_slashes(&files::windows_long_path(&name)));
        }
        files::real_path(&name)
    }

    /// Tags with file system information.
    fn file_system_tags(&mut self, raf: Option<&Raf>, filename: Option<&PStr>, input: &mut Input) {
        let (meta, size) = match raf {
            None => (filename.and_then(|f| std::fs::metadata(self.encode_file_name(f)).ok()), None),
            // get file size from image in memory
            Some(r) if r.is_mem() => (None, r.len()),
            Some(r) => (r.metadata(), None),
        };
        // (pipe buffer size isn't useful)
        let file_size = meta.as_ref().filter(|_| !raf.is_some_and(Raf::is_fifo)).map(|m| m.len() as i64);
        if let Some(n) = size.or(file_size) {
            self.found_tag("FileSize", n);
        }
        if input.resource_size > 0 {
            self.found_tag("ResourceForkSize", input.resource_size);
        }
        if input.has_zone {
            self.found_tag("ZoneIdentifier", "Exists");
        }
        let Some(meta) = meta else {
            if raf.is_some_and(Raf::is_windows_device) {
                for tag in ["FileSize", "FileModifyDate", "FileAccessDate", "FileCreateDate"] {
                    self.found_tag(tag, 0);
                }
                self.system_tags(&FileInfo::windows_device());
            }
            return;
        };
        input.is_dir |= meta.is_dir();
        let (accessed, modified, created) = files::file_times(&meta);
        self.found_tag("FileModifyDate", modified);
        self.found_tag("FileAccessDate", accessed);
        self.found_tag(if is_windows() { "FileCreateDate" } else { "FileInodeChangeDate" }, created);
        if cfg!(target_os = "linux") {
            let created = meta.created().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            if let Some(t) = created.map(|t| t.as_secs_f64()).filter(|t| *t != 0.0) {
                self.found_tag("FileCreateDate", t);
            }
        }
        self.system_tags(&FileInfo::new(&meta));
        // extract MDItem tags if requested (only on plain files)
        if let (true, Some(name), Some(_)) = (is_mac(), filename, file_size) {
            self.mac_os_tags(name, raf.is_some() && meta.is_file());
        }
    }

    /// Permissions, and more system info if the `SystemTags` option is set.
    fn system_tags(&mut self, info: &FileInfo) {
        self.found_tag("FilePermissions", info.mode);
        let sys = self.options.system_tags.truthy()
            || (self.call.request_all.truthy() && self.options.system_tags.is_undef());
        if sys || self.call.wants("fileattributes") {
            let mut attr = format!("{} {}", info.mode & 0xf000, info.mode & 0x0e00);
            // add Windows file attributes if available
            if let Some(a) = info.attributes {
                attr = format!("{attr} {a}");
            }
            self.found_tag("FileAttributes", attr);
        }
        for (tag, val) in [
            ("FileDeviceNumber", Some(info.dev)),
            ("FileInodeNumber", Some(info.ino)),
            ("FileHardLinks", Some(info.nlink)),
            ("FileUserID", Some(info.uid)),
            ("FileGroupID", Some(info.gid)),
            ("FileDeviceID", Some(info.rdev)),
            ("FileBlockSize", info.block_size),
            ("FileBlockCount", info.blocks),
        ] {
            if sys || self.call.wants(&tag.to_ascii_lowercase()) {
                self.found_tag(tag, val.map_or_else(|| Sv::str(""), Sv::Int));
            }
        }
    }

    /// Tags stored by macOS, if they are requested.
    fn mac_os_tags(&mut self, filename: &PStr, plain_file: bool) {
        use crate::formats::mac_os;
        let all = self.call.request_all.to_int() > 1 || self.call.wants("macos:");
        let any = |et: &ExifTool, start: &[u8]| et.call.requested.iter().any(|t| t.starts_with(start));
        if all || self.call.wants("filecreatedate") {
            mac_os::get_file_create_date(self, filename);
        }
        let md_item = all || self.options.md_item_tags.truthy() || any(self, b"mditem");
        let x_attr = all || self.options.x_attr_tags.truthy() || any(self, b"xattr");
        if md_item && plain_file {
            mac_os::extract_md_item_tags(self, filename);
        }
        if x_attr {
            mac_os::extract_x_attr_tags(self, filename);
        }
    }

    // ---- processing the file -----------------------------------------------------------------

    /// Identify and process a file, then finish extracting. Returns false if its type
    /// isn't known.
    fn process_file(&mut self, raf: &Raf, input: &Input) -> bool {
        let fast = self.call.fast_scan;
        let ext = filetype::get_file_extension(&input.realname);
        self.file_ext = ext.clone();
        let types = filetype::get_file_types(&input.realname, false);
        if fast >= 4.0 {
            // don't read the file
            let known = match types.first() {
                Some(t) => {
                    self.file_type = t.clone();
                    self.set_file_type_to(Some(&t.to_text()), None, None);
                    true
                }
                None => {
                    self.error("Unknown file type");
                    false
                }
            };
            self.done_extract();
            return known;
        }
        let pos = raf.tell(); // get file position so we can rewind
        // read start of file for testing
        let start = raf.read(filetype::TEST_LEN);
        let mut err = match start.is_empty() {
            true => raf.error().map(PStr::from),
            false => (!raf.seek(pos, 0)).then(|| SEEK_ERROR.into()),
        };
        let mut known = false;
        if err.is_none() {
            let id = Identify { ext, types, start: start.clone(), pos, fast };
            match self.process_types(raf, id) {
                Ok(k) => known = k,
                Err(e) => (known, err) = (true, Some(e.into())),
            }
        }
        if err.is_none() && !known && !self.doc_num.truthy() {
            err = Some(self.unknown_file_error(raf, &input.realname, &start));
        }
        if let Some(e) = err {
            self.error(e);
        } else if self.options.scan_for_xmp.truthy() && (!known || (fast == 0.0 && !self.flag("FoundXMP"))) {
            // scan for XMP
            raf.seek(pos, 0);
            require("Image::ExifTool::XMP");
            if crate::formats::xmp::scan_for_xmp(self, raf) {
                known = true;
            }
        }
        self.exif_block();
        if !input.reentry {
            self.path.clear(); // reset PATH
            self.done_extract();
            // do our HTML dump if requested
            self.finish_html_dump(raf);
        }
        if let Some(name) = self.filename.clone().filter(|n| !n.is_empty()) {
            raf.close(); // close the file if we opened it
            // process the resource fork as an embedded file on Mac filesystems
            if input.resource_size > 0 && self.options.extract_embedded.truthy() {
                self.process_resource_fork(&name);
            }
        }
        known
    }

    /// Try all file types that are possible until one of them can be processed. Returns
    /// false if there is none.
    fn process_types(&mut self, raf: &Raf, id: Identify) -> Result<bool, &'static str> {
        // set if this file type is recognized by extension only
        let recognized_ext = id.ext.clone().filter(|e| filetype::is_extension_only(e));
        let tiff_type: PStr =
            if id.types.is_empty() { "TIFF".into() } else { id.ext.clone().unwrap_or_default() };
        // don't do magic number test on MXF or DV files
        let no_magic = |t: &PStr| !id.types.is_empty() && id.fast != 3.0 && (*t == "MXF" || *t == "DV");
        // add remaining types to end of list so we test them all
        let others = filetype::tested_types().filter(|t| !id.types.contains(t));
        // loop through list of file types to test (with an empty type as end of list marker)
        for file_type in id.types.iter().cloned().chain(others).chain([PStr::EMPTY]) {
            let mut file_type = file_type;
            let mut start = id.pos;
            let mut has_magic = false;
            let mut unknown_header = false;
            let is_last = file_type.is_empty();
            if !is_last {
                // do quick test for this file type to avoid loading module unnecessarily
                match filetype::matches_magic(&file_type, &id.start) {
                    Some(false) if !no_magic(&file_type) => continue,
                    Some(m) => has_magic = m,
                    // keep checking for other types if we recognize this file only by extension
                    None if filetype::is_extension_only(&file_type) => continue,
                    None if id.fast > 2.0 => continue, // keep checking if we aren't processing the file
                    None => {}
                }
                if filetype::has_weak_magic(&file_type) && recognized_ext.is_some() {
                    continue;
                }
            } else if let Some(ext) = &recognized_ext {
                file_type = ext.clone(); // set type from recognized file extension only
            } else {
                // last ditch effort to scan past unknown header for JPEG/TIFF
                let Some((skip, t)) = find_image(&id.start) else { return Ok(false) };
                file_type = t.into();
                start += skip;
                if !raf.seek(start, 0) {
                    return Err(SEEK_ERROR);
                }
                self.warn(format!("Processing {t}-like data after unknown {skip}-byte header"));
                unknown_header = !self.doc_num.truthy();
            }
            // save file type in member variable
            self.file_type = file_type.clone();
            let parent = if file_type == "TIFF" { tiff_type.clone() } else { file_type.clone() };
            // don't process the file when FastScan > 2
            if id.fast > 2.0 && !filetype::is_typed_by_process(&file_type) {
                if !filetype::has_weak_magic(&file_type) || id.ext.as_ref() == Some(&file_type) {
                    self.set_file_type_to(Some(&parent.to_text()), None, None);
                }
                return Ok(true);
            }
            let ty = file_type.to_text();
            let func = match filetype::module(&file_type) {
                Some(Module::Unsupported) => {
                    self.set_file_type();
                    self.warn("Unsupported file type");
                    return Ok(true);
                }
                Some(Module::Core) => format!("Image::ExifTool::Process{ty}"),
                other => {
                    let module = if let Some(Module::Named(m)) = other { m } else { &*ty };
                    // load module if necessary (even if it doesn't recognize the file, its Composite
                    // tags are available from now on)
                    if filetype::needs_own_module(&file_type) {
                        self.load_own_module(&ty);
                    } else {
                        require(&format!("Image/ExifTool/{module}.pm"));
                    }
                    format!("Image::ExifTool::{module}::Process{ty}")
                }
            };
            let mut dir = DirInfo::from_raf(raf).with("TestBuff", Sv::bin(id.start.clone()));
            dir.base = Some(start);
            dir.parent = Some(parent);
            self.path.push(file_type.clone()); // save file type in metadata PATH
            // process the file
            let ok = match find_code(&func) {
                CodeRef::Missing(_) => self.without_contents(&file_type, has_magic, &id),
                code => self.call_process(&code, &mut dir, Table::none()) != 0,
            };
            self.path.pop();
            if ok {
                // all done if successful
                if unknown_header {
                    for tag in ["FileType", "FileTypeExtension", "MIMEType"] {
                        self.delete_tag(&tag.into());
                    }
                    self.vprint(0, "Reset file type due to unknown header\n");
                }
                return Ok(true);
            }
            // seek back to try again from the same position in the file
            if !raf.seek(id.pos, 0) {
                return Err(SEEK_ERROR);
            }
        }
        Ok(false)
    }

    /// Load the module of the user for a file type that he has added to `@fileTypes`.
    fn load_own_module(&mut self, file_type: &str) {
        let source = format!("require Image::ExifTool::{file_type}");
        if let Err(message) = self.run_src(&source.into(), &mut crate::perl::eval::Vars::new()) {
            crate::perl::die_uncaught(message);
        }
    }

    /// Accept a file type for which there is no code, unless the file might have a
    /// different type.
    fn without_contents(&mut self, file_type: &PStr, has_magic: bool, id: &Identify) -> bool {
        let is_sure = has_magic && !filetype::has_weak_magic(file_type);
        if !is_sure && !id.types.contains(file_type) {
            return false;
        }
        self.set_file_type();
        true
    }

    /// The error for a file of unknown type.
    fn unknown_file_error(&mut self, raf: &Raf, name: &PStr, start: &PStr) -> PStr {
        // if we were given a single image with a known type there
        // must be a format error since we couldn't read it, otherwise
        // it is likely we don't support images of this type
        let Some(&ch) = start.first() else { return "File is empty".into() };
        if start.len() < 16 || start.iter().any(|&b| b != ch) {
            return match filetype::get_file_type(name) {
                Some(t) if t == "RAW" => "Unsupported RAW file type",
                Some(t) if !t.is_empty() => "File format error",
                _ => "Unknown file type",
            }
            .into();
        }
        // provide some insight into the content of some corrupted files
        let what = if self.call.fast_scan != 0.0 {
            "File header is all".to_string()
        } else {
            match self.count_leading(raf, ch) {
                Some(n) => format!("First {n} of file is"),
                None => "Entire file is".to_string(),
            }
        };
        match ch {
            0 => format!("{what} binary zeros"),
            b' ' => format!("{what} ASCII spaces"),
            c if c.is_ascii_alphanumeric() => format!("{what} ASCII '{}' characters", char::from(c)),
            c => format!("{what} binary 0x{c:02x}'s"),
        }
        .into()
    }

    /// Size of the part at the start of a file that consists of only one character, or
    /// `None` if this is the whole file.
    fn count_leading(&mut self, raf: &Raf, ch: u8) -> Option<PStr> {
        let mut n = 0;
        loop {
            let d = raf.read(65536);
            if d.is_empty() {
                return None;
            }
            match d.iter().position(|&b| b != ch) {
                Some(i) => {
                    n += i;
                    break;
                }
                None => n += d.len(),
            }
        }
        // (the ByteUnit option doesn't apply here)
        (n > 0).then(|| convert_file_size(&n.into(), false))
    }

    /// Extract binary EXIF data block only if requested.
    fn exif_block(&mut self) {
        let Some(data) = self.exif_data.clone().filter(|d| d.len() > 16) else { return };
        if self.call.wants("exif")
            // (not extracted normally, so check TAGS_FROM_FILE)
            || (self.flag("TAGS_FROM_FILE") && !self.excl_tag_lookup.contains(&b"exif"[..]))
        {
            let data = self.patches.apply(&data);
            self.found_tag("EXIF", data);
        }
    }

    /// Write the HTML dump of the file if requested.
    fn finish_html_dump(&mut self, raf: &Raf) {
        let Some(mut dump) = self.html_dump.take() else { return };
        raf.seek(0, 2); // seek to end of file
        dump.finish_tiff_dump(self, raf.tell());
        let pos = match self.options.html_dump_base.clone().defined() {
            Some(p) => p.to_int(),
            None => self.first_exif_pos.unwrap_or(0),
        };
        let same_pos = self.exif_pos.is_none_or(|p| p == pos);
        // can't use EXIF block if not contiguous
        let data = self.exif_data.as_ref().filter(|_| same_pos && !self.flag("ExtendedEXIF"));
        let data = data.map(|d| self.patches.apply(d));
        let title: PStr = match self.filename.as_ref().filter(|f| !f.is_empty()) {
            Some(f) => [b"HTML Dump (", &f[..], b")"].concat().into(),
            None => "HTML Dump".into(),
        };
        let out = self.options.text_out.clone();
        let level = to_num_warn(&self.options.html_dump, "numeric le (<=)");
        if let Err(what) = dump.print(raf, data, pos, &out, level, &title) {
            self.warn([b"Error reading ", &what[..]].concat());
        }
        self.html_dump = Some(dump);
    }

    /// Process the resource fork of a file as an embedded document.
    fn process_resource_fork(&mut self, filename: &PStr) {
        match self.open_raf(&resource_fork(filename)) {
            Ok(raf) => {
                self.doc_num = Sv::Int(self.doc_count + 1);
                self.set("IN_RESOURCE", 1);
                self.extract_embedded(raf);
                self.delete("IN_RESOURCE");
            }
            Err(_) => {
                self.warn("Error opening resource fork");
            }
        }
    }

    /// Add numbers to warnings with multiple occurrences.
    fn count_warnings(&mut self) {
        if self.was_warned.is_empty() {
            return;
        }
        let mut key = PStr::from("Warning");
        for i in 1.. {
            let Some(v) = self.value.get_mut(&key).filter(|v| v.truthy()) else { break };
            let msg = v.to_pstr();
            if let Some(n) = self.was_warned.get(&msg).filter(|n| **n > 1) {
                *v = [&msg[..], format!(" [x{n}]").as_bytes()].concat().into();
            }
            key = format!("Warning ({i})").into();
        }
    }

    // ---- after reading ------------------------------------------------------------------------

    /// `$self->DoneExtract()`: finish after reading: Composite tags, alternate files.
    ///
    /// The sequencing here is a bit tricky because tags from the main file may be used in
    /// the names of alternate files, so we finish generating all main file tags first
    /// (including all Composite tags which don't rely on alternate files) before
    /// extracting tags from alternate files, then we finish by generating the remaining
    /// Composite tags.
    ///
    /// @perl Image::ExifTool::DoneExtract
    pub fn done_extract(&mut self) {
        // generate ImageDataHash if requested
        // (don't store empty digest)
        if let Some(digest) = self.image_hash.take().and_then(image_hash::ImageHash::hex_digest) {
            self.found_tag("ImageDataHash", digest);
        }
        // generate Validate tag if requested
        if self.options.validate.truthy() {
            let requested = self.is_requested("validate");
            crate::formats::validate::finish_validate(self, requested);
        }
        // generate geolocation tags if requested
        if self.options.geolocation.truthy() {
            self.geolocation_tags();
        }
        // generate tags for user-defined parameters that ended with '#'
        self.user_param_tags();
        if self.options.composite.truthy() && self.options.fast_scan.to_num() < 5.0 {
            // build all composite tags except those requiring tags from alternate files
            self.build_composite_tags(false);
        }
        let mut names: Vec<PStr> = self.alt_exiftool.keys().cloned().collect();
        names.sort();
        for g8 in names {
            self.extract_alt_file(&g8);
        }
        // if necessary, build composite tags that rely on tags from alternate files
        if self.flag("DoAltComposite") {
            self.build_composite_tags(true);
        }
    }

    /// Generate tags for user-defined parameters that ended with '#'.
    fn user_param_tags(&mut self) {
        let params = self.options.user_param.clone();
        let Some(params) = params.as_hash() else { return };
        let mut names: Vec<&PStr> = params.keys().filter(|k| k.ends_with(b"#")).collect();
        if names.is_empty() {
            return;
        }
        let Some(table) = get_tag_table("Image::ExifTool::UserParam") else { return };
        names.sort();
        self.vprint(0, "UserParam tags:\n");
        for name in names {
            // normalize case of user param to match existing tag
            if let Some(info) = table.info(name) {
                let same = |k: &PStr| k.eq_ignore_ascii_case(&info.name());
                if let Some(k) = self.first_key(same) {
                    info.set("Name", k);
                }
            }
            self.handle_tag(table, name, params[name].clone());
        }
    }

    /// Extract tags from the alternate file of a family 8 group ("File1").
    fn extract_alt_file(&mut self, g8: &PStr) {
        let Some(handle) = self.alt(&g8.to_text()) else { return };
        let mut alt = handle.0.borrow_mut();
        if alt.flag("DID_EXTRACT") {
            return; // avoid extracting twice
        }
        alt.options = self.options.clone();
        alt.global_time_offset = self.global_time_offset.clone();
        alt.req_tag_lookup = self.req_tag_lookup.clone();
        alt.set("ReqTagAlreadySet", 1);
        let mut file = alt.str("ALT_FILE");
        // allow tags from the main file to be used in the alternate file names
        // (eg. -file1 '$originalfilename')
        if file.contains(&b'$') {
            let mut tags = self.all_keys();
            tags.sort_by(|a, b| b.cmp(a));
            match self.insert_tag_values(&file, Some(&tags), Missing::Warn, None, None) {
                Some(f) => file = f,
                None => return,
            }
        }
        alt.extract_file(&file, &[]);
        if alt.flag("GeolocationRead") {
            // (both files have the same options in Perl, and looking for the location changes them)
            self.options.print_conv = Sv::Int(0);
            self.options.duplicates = Sv::Int(0);
        }
        let err = alt.raw_value("Error");
        if err.truthy() {
            self.warn([&err.to_pstr()[..], b" \"", &file, b"\""].concat());
        }
        // set family 8 group name for all tags
        for key in alt.all_keys() {
            alt.set_group_family(&key, g8, 8);
        }
        // prepare our sorted list of found tags
        alt.set_found_tags();
        alt.set("DID_EXTRACT", 1);
    }

    /// `$self->CopyAltInfo($group8, $tags)`: copy tags from an alternate file. The keys
    /// are changed to those used in this object.
    ///
    /// @perl Image::ExifTool::CopyAltInfo
    pub fn copy_alt_info(&mut self, g8: &PStr, tags: &mut [PStr]) {
        let digits: Vec<u8> = g8.iter().copied().filter(u8::is_ascii_digit).collect();
        let Some(handle) = self.alt_exiftool.get(g8).cloned().filter(|_| !digits.is_empty()) else { return };
        let alt = handle.0.borrow();
        // increment file order
        let alt_order = (Sv::from(digits).to_num() + 1.0) * 100_000.0;
        for tag in tags {
            // (key is like "Make #[File1]", or "Make #[File1](1)" for a duplicate)
            let name = get_tag_name(tag);
            let number = tag.get(name.len() + 1..).unwrap_or(&[]);
            let key: PStr = [&name[..], b" #[", g8, b"]", number].concat().into();
            if !self.value.get(&key).is_some_and(Sv::is_defined) {
                if let Some(v) = alt.value.get(tag) {
                    self.value.insert(key.clone(), v.clone());
                }
                if let Some(t) = alt.tag_info.get(tag) {
                    self.tag_info.insert(key.clone(), t.clone());
                }
                self.tag_extra.insert(key.clone(), alt.tag_extra.get(tag).cloned().unwrap_or_default());
                let order = alt.file_order.get(tag).copied().unwrap_or(0.0);
                self.file_order.insert(key.clone(), order + alt_order);
            }
            *tag = key;
        }
    }

    /// `$self->AddCleanup($sub)`: function to call before returning from ExtractInfo.
    ///
    /// @perl Image::ExifTool::AddCleanup
    pub fn add_cleanup(&mut self, f: fn(&mut ExifTool)) {
        self.cleanup.push(f);
    }

    /// `$self->ExtractBinary($offset, $length, $tag)`: read binary data from the file,
    /// or return a description of it if the tag wasn't requested. `None` on error. (The offset
    /// and the length may be values of tags that aren't numbers.)
    ///
    /// @perl Image::ExifTool::ExtractBinary
    pub fn extract_binary(
        &mut self,
        offset: impl Into<Sv>,
        length: impl Into<Sv>,
        tag: Option<&str>,
    ) -> Option<PStr> {
        self.extract_block(&offset.into(), &length.into(), [false; 2], tag)
    }

    /// The same as [`extract_binary`](Self::extract_binary). `used` says that the offset and the
    /// length were numbers in a calculation before, so that Perl gives no warning about them again.
    pub fn extract_block(
        &mut self,
        offset: &Sv,
        length: &Sv,
        used: [bool; 2],
        tag: Option<&str>,
    ) -> Option<PStr> {
        let mut is_preview = false;
        if let Some(tag) = tag.filter(|t| !t.is_empty()) {
            if tag == "PreviewImage" {
                // save PreviewImage start/length in case we want to dump trailer
                self.set("PreviewImageStart", offset);
                self.set("PreviewImageLength", length);
                is_preview = true;
            }
            let lc = tag.to_ascii_lowercase();
            if (!self.options.binary.truthy() || self.excl_tag_lookup.contains(lc.as_bytes()))
                && !self.options.verbose.truthy()
                && !self.options.validate.truthy()
                && !self.req_tag_lookup.contains(lc.as_bytes())
            {
                return Some([b"Binary data ", &length.to_pstr()[..], b" bytes"].concat().into());
            }
        }
        let raf = self.raf();
        let number = |val: &Sv, used: bool| if used { val.numify() } else { val.clone() };
        if raf.seek_to(&number(offset, used[0])) {
            if let Some(d) = raf.read_size(&number(length, used[1])) {
                return Some(d);
            }
        }
        if is_preview && !self.flag("BuildingComposite") {
            self.set("PreviewError", 1);
        } else {
            let tag = tag.filter(|t| !t.is_empty()).unwrap_or("binary data");
            self.warn_minor(format!("Error reading {tag} from file"), i64::from(is_preview));
        }
        None
    }

    /// The object for an alternate file ("File1"), if there is one.
    pub fn alt(&self, g8: &str) -> Option<EtHandle> {
        self.alt_exiftool.get(g8.as_bytes()).cloned()
    }

    /// `$$self{REQ_TAG_LOOKUP}{lc $tag}`: was this tag requested by name?
    pub fn is_requested(&self, tag: &str) -> bool {
        self.req_tag_lookup.contains(tag.to_ascii_lowercase().as_bytes())
    }

    /// Should a directory be extracted as a block of data? This depends on the BlockExtract
    /// option, and on whether the tag was requested by name or is to be copied to another file.
    pub fn wants_block(&self, tag: &PStr) -> bool {
        let tag = tag.to_ascii_lowercase();
        self.option("BlockExtract").truthy()
            || self.req_tag_lookup.contains(&tag[..])
            || (self.flag("TAGS_FROM_FILE") && !self.excl_tag_lookup.contains(&tag[..]))
    }

    /// Value of a tag that was stored ([`Sv::Undef`] if it doesn't exist).
    pub fn raw_value(&self, key: impl AsRef<[u8]>) -> Sv {
        self.value.get(key.as_ref()).cloned().unwrap_or_default()
    }
}
