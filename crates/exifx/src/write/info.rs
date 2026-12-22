// SPDX-License-Identifier: GPL-3.0-or-later
//! Rewriting a file: from the arguments of `WriteInfo` to the finished file.

use super::files::get_new_file_name;
use super::new_value::NvRef;
use super::writer::Dest;
use crate::data::Kind;
use crate::engine::dirinfo::DirInfo;
use crate::engine::extract::Source;
use crate::engine::files::{Mode, Target};
use crate::engine::filetype;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{get_tag_table, require, table};
use crate::engine::ExifTool;
use crate::pdata;
use crate::perl::symtab::is_mac;
use crate::perl::{PStr, Sv};
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};

/// Amount of data to read at once when copying a file.
const BLOCK: i64 = 65536;

/// New values that change a file without changing its contents.
#[derive(Default)]
struct FileChanges {
    /// Is there a new FileModifyDate or FileCreateDate?
    modify_date: bool,
    create_date: bool,
    /// Original times of the file if these dates are shifted.
    modify_time: Option<Sv>,
    create_time: Option<Sv>,
    /// Links to create, and the name to show for TestName.
    hard_link: Option<PStr>,
    sym_link: Option<PStr>,
    test_name: Option<PStr>,
}

/// The file to rewrite.
struct Input {
    raf: Raf,
    /// Its name (or a description if there is no file), unless it was already open.
    name: Option<PStr>,
    /// Was the file opened here?
    opened: bool,
    /// Extension of the file name.
    ext: Option<PStr>,
    /// Type according to the name.
    file_type: Option<PStr>,
    /// All types that the file may have.
    types: Vec<PStr>,
    /// Type for a file with the structure of a TIFF file.
    tiff_type: PStr,
    /// Type of the new file if it was given, or if it is created from scratch.
    new_type: Option<PStr>,
}

/// The file to write.
struct Output {
    /// This is missing if the file couldn't be created.
    file: Option<OutFile>,
    name: Option<PStr>,
    /// Was the file created here?
    created: bool,
    /// Position before anything was written.
    pos: i64,
}

/// Result of the writer of a format that returns `undef` in ExifTool. It means the same as if this type of
/// file couldn't be written.
pub const UNDEFINED: i64 = i64::MIN;

/// Something that is changed in place: the new contents are written to memory first.
enum InPlace<'a> {
    Data(&'a mut Vec<u8>),
    File(&'a mut File),
}

impl InPlace<'_> {
    /// Replace the old contents. Returns false if that failed.
    fn replace(&mut self, new: PStr) -> bool {
        match self {
            InPlace::Data(data) => {
                **data = new.into_vec();
                true
            }
            InPlace::File(file) => replace_contents(file, &new).is_ok(),
        }
    }

    /// What Perl shows as the name.
    fn name(&self) -> &'static str {
        match self {
            InPlace::Data(_) => "SCALAR(0x0)",
            InPlace::File(_) => "GLOB(0x0)",
        }
    }
}

fn replace_contents(file: &mut File, new: &[u8]) -> io::Result<()> {
    let size = file.seek(SeekFrom::End(0))?;
    file.rewind()?;
    file.write_all(new)?;
    // shorten the file if necessary
    let len = new.len() as u64;
    if len < size { file.set_len(len) } else { Ok(()) }
}

/// How the writer of a format ended (`$rtnVal`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Written {
    /// Everything was written.
    Ok,
    /// The file has a different format.
    WrongFormat,
    /// Files of this type can't be written.
    NotSupported,
    WriteError,
}

impl From<i64> for Written {
    fn from(result: i64) -> Written {
        match result {
            0 => Written::WrongFormat,
            1.. => Written::Ok,
            UNDEFINED => Written::NotSupported,
            _ => Written::WriteError,
        }
    }
}

/// What was found out about the file that was written.
struct Contents {
    written: Written,
    /// Type of the file, unless it was just copied.
    file_type: Option<PStr>,
    /// Is the original file empty?
    is_empty: bool,
}

impl ExifTool {
    /// `$self->WriteInfo($infile, $outfile, $type)`: write the new values to a file.
    /// Returns 1 if the file was written, 2 if nothing changed, 0 if there was an error.
    /// Without a source, a new file is created. `file_type` is its type if that can't be
    /// determined from the name.
    ///
    /// The file is replaced with [`Dest::Overwrite`]. Use [`ExifTool::edit_data`] and
    /// [`ExifTool::edit_file`] for data in memory and files that are open.
    ///
    /// The messages are in the values of the tags Error and Warning.
    ///
    /// ```no_run
    /// use exifx::{Dest, ExifTool, SetOpts};
    ///
    /// let mut et = ExifTool::new();
    /// et.set_new_value("Artist", "Ada", &SetOpts::default());
    /// // write to a new file
    /// if et.write_info(Some("a.jpg".into()), "b.jpg".into(), None) == 0 {
    ///     eprintln!("{}", et.get_value("Error", None));
    /// }
    /// // change the file itself (keep a copy of files that matter)
    /// et.write_info(Some("a.jpg".into()), Dest::Overwrite, None);
    /// // make a new file with only the new values
    /// et.write_info(None, "a.xmp".into(), None);
    /// ```
    ///
    /// @perl Image::ExifTool::WriteInfo, Image::ExifTool::Tell, Image::ExifTool::Write
    pub fn write_info(&mut self, src: Option<Source>, dst: Dest, file_type: Option<&str>) -> i64 {
        self.write(src, dst, file_type, None)
    }

    /// `$self->WriteInfo(\$data, undef, $type)`: same as [`ExifTool::write_info`] for data in
    /// memory, which is replaced. It stays the same if there is an error.
    ///
    /// ```
    /// use exifx::{ExifTool, SetOpts};
    ///
    /// let mut et = ExifTool::new();
    /// et.set_new_value("Comment", "just a test", &SetOpts::default());
    /// let mut jpeg = b"\xff\xd8\xff\xda\0\x02\xff\xd9".to_vec();
    /// assert_eq!(et.edit_data(&mut jpeg, None), 1);
    /// assert_eq!(exifx::image_info(jpeg).text("Comment"), "just a test");
    /// ```
    ///
    /// @perl Image::ExifTool::WriteInfo
    pub fn edit_data(&mut self, data: &mut Vec<u8>, file_type: Option<&str>) -> i64 {
        let original = PStr::from(std::mem::take(data));
        let src = Source::Raf(Raf::from_data(original.clone()));
        let result = self.write(Some(src), Dest::Overwrite, file_type, Some(InPlace::Data(data)));
        // (the new contents are never empty)
        if data.is_empty() {
            *data = original.into_vec();
        }
        result
    }

    /// `$self->WriteInfo($fh, undef, $type)`: same as [`ExifTool::write_info`] for a file that is
    /// open for reading and writing. Its contents are replaced, and stay the same if there is an
    /// error. The result is 0 if the file can't be read.
    ///
    /// ```no_run
    /// use exifx::{ExifTool, SetOpts};
    ///
    /// let mut et = ExifTool::new();
    /// et.set_new_value("Artist", "Ada", &SetOpts::default());
    /// let mut file = std::fs::File::options().read(true).write(true).open("a.jpg")?;
    /// et.edit_file(&mut file, None);
    /// # std::io::Result::Ok(())
    /// ```
    ///
    /// @perl Image::ExifTool::WriteInfo
    pub fn edit_file(&mut self, file: &mut File, file_type: Option<&str>) -> i64 {
        let Ok(copy) = file.try_clone() else {
            self.error("Error opening file");
            return 0;
        };
        self.write(Some(copy.into()), Dest::Overwrite, file_type, Some(InPlace::File(file)))
    }

    fn write(&mut self, src: Option<Source>, dst: Dest, file_type: Option<&str>, in_place: Option<InPlace>) -> i64 {
        crate::engine::binary::init_order();
        let raf = self.raf.clone();
        let result = self.rewrite(src, dst, file_type, in_place);
        self.raf = raf; // set things back to the way they were
        result
    }

    fn rewrite(
        &mut self,
        mut src: Option<Source>,
        mut dst: Dest,
        file_type: Option<&str>,
        mut in_place: Option<InPlace>,
    ) -> i64 {
        // initialize member variables
        self.init();
        self.set("IsWriting", 1);

        let mut changes = self.file_changes(src.as_ref());
        let (num_new, num_pseudo) = self.count_new_values();
        let only_pseudo = num_new == num_pseudo;
        let mut erase = false;
        if let (Dest::Overwrite, Some(infile)) = (&dst, &mut src) {
            let name = |v: Option<Sv>| v.map(|v| v.to_pstr()).filter(|v| !v.is_empty());
            changes.hard_link = name(self.new_value("HardLink"));
            changes.sym_link = name(self.new_value("SymLink"));
            changes.test_name = name(self.new_value("TestName"));
            // do quick in-place change of file dir/name or date if that is all we are doing
            if only_pseudo {
                return self.change_file(infile, &changes, in_place.as_ref());
            }
            if let Some(name) = self.new_output_name(infile) {
                dst = Dest::Path(name);
                erase = matches!(infile, Source::File(_)); // delete original
                in_place = None;
            } else if in_place.is_some() {
                dst = Dest::Out(OutFile::mem()); // write to memory first
            }
        }
        let tmp = match (&dst, &src) {
            // write to a temporary file if no output file given
            (Dest::Overwrite, Some(Source::File(f))) if !f.is_empty() => {
                Some(PStr::from([&f[..], b"_exiftool_tmp"].concat()))
            }
            _ => None,
        };
        let Some(input) = self.open_input(src, &dst, file_type) else { return 0 };
        let Some(mut output) = self.open_output(dst, tmp.as_ref()) else { return 0 };

        // write the file
        let mut result = 0;
        if let Some(out) = output.file.clone().filter(|_| !self.has_error()) {
            input.raf.set_binary();
            let contents = if only_pseudo {
                // just do a straight copy of the file (no "real" tags are being changed)
                copy_contents(&input.raf, &out)
            } else {
                self.write_contents(&input, &out, output.pos)
            };
            result = self.check_contents(&contents, &out, input.new_type.as_ref());
            if let Some(target) = &mut in_place {
                // rewrite original file in place if something changed
                if result > 0 && self.w.changed > 0 && !target.replace(out.take()) {
                    result = -1;
                }
            }
        }

        // close input file if we opened it
        if input.opened {
            input.raf.close();
            if let (1.., Some(from)) = (result, &input.name) {
                if !self.copy_resource_fork(from, output.name.as_ref()) {
                    result = 0;
                }
                // erase input file if renaming while editing information in place
                if erase && self.unlink(std::slice::from_ref(from)) == 0 {
                    self.warn("Error erasing original file");
                }
            }
        }
        if let (1.., Some(InPlace::File(file))) = (result, &in_place) {
            self.w.changed += i64::from(self.set_system_tags(&**file) > 0);
        }
        if output.created {
            result = self.close_output(&input, &mut output, tmp.is_some(), result);
            if let (1.., Some(target)) = (result, &output.name) {
                self.set_attributes(target, input.opened, &changes);
            }
        }
        // check for write error and set appropriate error message and return value
        match result {
            ..=-1 => {
                if !self.has_error() {
                    self.error("Error writing output file");
                }
                0 // return 0 on failure
            }
            1.. if self.w.changed == 0 => 2,
            _ => result,
        }
    }

    /// `$$self{VALUE}{Error}`
    fn has_error(&self) -> bool {
        self.raw_value("Error").truthy()
    }

    /// `$self->GetNewValue($tag)`
    fn new_value(&mut self, tag: &str) -> Option<Sv> {
        self.get_new_values(tag).into_iter().next()
    }

    /// `$self->GetNewValue($tag, \$nvHash)` for a tag that doesn't belong to a format.
    fn new_value_hash(&mut self, tag: &str) -> Option<(NvRef, Sv)> {
        let info = table("Extra").info(tag)?;
        let nv = self.get_new_value_hash(&info, None)?;
        let val = self.get_new_value(&nv)?;
        Some((nv, val))
    }

    // ---- changes of the file itself --------------------------------------------------

    /// Find out which dates have to be set.
    fn file_changes(&mut self, src: Option<&Source>) -> FileChanges {
        let mut changes = FileChanges::default();
        let modify = self.new_value_hash("FileModifyDate");
        let create = self.new_value_hash("FileCreateDate");
        changes.modify_date = modify.is_some();
        changes.create_date = create.is_some();
        // save original file dates if they are shifted
        // (do this now in case we are modifying file in place)
        if let Some(Source::File(name)) = src {
            let mut is_shift = |v: Option<(NvRef, Sv)>| v.is_some_and(|(nv, _)| self.is_overwriting(&nv, None) < 0);
            let (modify, create) = (is_shift(modify), is_shift(create));
            if modify || create {
                let times = self.get_file_time(name);
                changes.modify_time = times.filter(|_| modify).map(|t| Sv::Num(t.1));
                changes.create_time = times.filter(|_| create).map(|t| Sv::Num(t.2));
            }
        }
        changes
    }

    /// Change the name, dates and attributes of a file without rewriting it. The return value
    /// is the same as for `write_info`.
    fn change_file(&mut self, src: &mut Source, changes: &FileChanges, in_place: Option<&InPlace>) -> i64 {
        let mut changed = false;
        let mut name = PStr::EMPTY;
        if let Source::File(file) = src {
            match self.apply_new_name(file) {
                1.. => {
                    *file = self.get("NewName").to_pstr(); // file name changed
                    changed = true;
                }
                0 => {}
                _ => return 0, // don't try to do anything else
            }
            name = file.clone();
        }
        let target = match (&*src, in_place) {
            (Source::File(_), _) => Some(Target::Name(name.clone())),
            (_, Some(InPlace::File(file))) => Some(Target::Open(file)),
            _ => None,
        };
        if let Some(file) = target {
            if changes.modify_date {
                changed |= self.set_file_modify_date(file.clone(), None, None, false) > 0;
            }
            if changes.create_date {
                changed |= self.set_file_modify_date(file.clone(), None, Some("FileCreateDate"), false) > 0;
            }
            changed |= self.set_system_tags(file) > 0;
        }
        if let Source::Raf(_) = src {
            // (ExifTool tries to make links also if there is no name)
            name = in_place.map_or("File::RandomAccess=HASH(0x0)", InPlace::name).into();
        }
        let links =
            [(&changes.hard_link, "HardLink"), (&changes.sym_link, "SymLink"), (&changes.test_name, "Test")];
        for (new, option) in links {
            if let Some(new) = new.as_ref().filter(|n| **n != "0") {
                // (an error counts as a change too)
                changed |= self.set_file_name(&name, Some(new), Some(option), None) != 0;
            }
        }
        if changed { 1 } else { 2 }
    }

    /// Rename a file if there is a new value of FileName or Directory. The return value is the same
    /// as for `set_file_name`.
    fn apply_new_name(&mut self, file: &PStr) -> i64 {
        let has_dir = self.new_value("Directory").is_some_and(|d| !d.to_pstr().is_empty());
        if has_dir || self.new_value("FileName").is_some() { self.set_file_name(file, None, None, None) } else { 0 }
    }

    /// Name of the output file from the new values of FileName and Directory. We can't simply
    /// rename the file because it must be rewritten.
    fn new_output_name(&mut self, src: &Source) -> Option<PStr> {
        let file = match src {
            Source::File(f) => Some(f),
            Source::Raf(_) => None,
        };
        let mut out = None;
        if let Some((nv, name)) = self.new_value_hash("FileName") {
            let name = name.to_pstr();
            if !name.is_empty() {
                match file {
                    None => out = Some(name),
                    Some(f) => {
                        if self.is_overwriting(&nv, Some(&f.into())) != 0 {
                            out = Some(get_new_file_name(f, &name));
                        }
                    }
                }
            }
        }
        // set new directory if specified
        if let Some(dir) = self.new_value("Directory").map(|d| d.to_pstr()).filter(|d| !d.is_empty()) {
            let dir = if dir.ends_with(b"/") { dir } else { [&dir[..], b"/"].concat().into() };
            out = out.as_ref().or(file).map(|name| get_new_file_name(name, &dir));
        }
        out
    }

    /// Set dates and attributes of the new file, and create links to it.
    fn set_attributes(&mut self, file: &PStr, all: bool, changes: &FileChanges) {
        // set file permissions if requested
        let mut changed = i64::from(self.set_system_tags(file) > 0);
        if all {
            if changes.modify_date {
                changed += i64::from(self.set_file_modify_date(file, changes.modify_time.clone(), None, true) > 0);
            }
            if changes.create_date {
                let time = changes.create_time.clone();
                changed += i64::from(self.set_file_modify_date(file, time, Some("FileCreateDate"), true) > 0);
            }
            // create links if requested and no output filename specified
            for (name, option) in [(&changes.hard_link, "HardLink"), (&changes.sym_link, "SymLink")] {
                if name.is_some() {
                    changed += i64::from(self.set_file_name(file, name.as_ref(), Some(option), None) != 0);
                }
            }
            if changes.test_name.is_some() {
                self.set_file_name(file, changes.test_name.as_ref(), Some("Test"), None);
            }
        }
        self.w.changed += changed;
    }

    // ---- input and output -------------------------------------------------------------

    /// Open the original file, or make an empty one if a new file is created. Returns `None`
    /// if there was an error.
    fn open_input(&mut self, src: Option<Source>, dst: &Dest, new_type: Option<&str>) -> Option<Input> {
        let new_type = new_type.filter(|t| !t.is_empty()).map(PStr::from);
        let mut types = Vec::new();
        let mut input = match src {
            Some(Source::Raf(raf)) => {
                raf.seek(0, 0); // make sure we are at the start of the file
                Input {
                    raf,
                    name: None,
                    opened: false,
                    ext: None,
                    file_type: None,
                    types: Vec::new(),
                    tiff_type: PStr::EMPTY,
                    new_type,
                }
            }
            Some(Source::File(name)) if !name.is_empty() => {
                let Ok(raf) = self.open_raf(&name) else {
                    self.error("Error opening file");
                    return None;
                };
                let ext = filetype::get_file_extension(&name);
                types = filetype::get_file_types(&name, false);
                self.file_ext = ext.clone();
                self.vprint(0, [b"Rewriting ", &name[..], b"...\n"].concat());
                Input {
                    raf,
                    opened: true,
                    file_type: filetype::get_file_type(&name),
                    tiff_type: ext.clone().unwrap_or_default(),
                    ext,
                    name: Some(name),
                    types: Vec::new(),
                    new_type,
                }
            }
            _ => self.new_file(dst, new_type)?,
        };
        if types.is_empty() {
            match &input.file_type {
                Some(t) => types.push(t.clone()),
                None => {
                    types = filetype::tested_types().collect();
                    input.tiff_type = "TIFF".into();
                }
            }
        }
        input.types = types;
        Some(input)
    }

    /// Empty input for creating a file from scratch.
    fn new_file(&mut self, dst: &Dest, new_type: Option<PStr>) -> Option<Input> {
        let new_type = match dst {
            Dest::Overwrite => {
                self.error("WriteInfo(): Must specify infile or outfile\n");
                return None;
            }
            Dest::Path(name) => new_type.or_else(|| filetype::get_file_extension(name)),
            Dest::Out(_) => new_type,
        };
        let Some(file_type) = new_type else {
            self.error("Can't create file (unknown type)");
            return None;
        };
        if filetype::can_create(&file_type) != Some(true) {
            self.error(format!("Can't create {file_type} files"));
            return None;
        }
        if !self.options.write_mode.to_pstr().iter().any(|b| b.eq_ignore_ascii_case(&b'g')) {
            self.error(format!("Not creating new {file_type} file (disallowed by WriteMode)"));
            return None;
        }
        let name = PStr::from(format!("{file_type} file")); // make bogus file name
        self.vprint(0, format!("Creating {name}...\n"));
        Some(Input {
            raf: Raf::from_data(PStr::EMPTY),
            name: Some(name),
            opened: false,
            ext: None,
            file_type: Some(file_type.clone()),
            types: Vec::new(),
            tiff_type: file_type.clone(), // use output file type if no input file
            new_type: Some(file_type),
        })
    }

    /// Create the output file. If that isn't possible, this sets an error.
    fn open_output(&mut self, dst: Dest, tmp: Option<&PStr>) -> Option<Output> {
        let name = match (dst, tmp) {
            (Dest::Out(out), _) => {
                out.set_binary();
                let pos = out.tell();
                return Some(Output { file: Some(out), name: None, created: false, pos });
            }
            (Dest::Path(name), _) => name,
            (Dest::Overwrite, Some(tmp)) => tmp.clone(),
            (Dest::Overwrite, None) => {
                self.error("Can't edit File::RandomAccess object in place");
                return None;
            }
        };
        let mut file = None;
        if self.exists(&name, true) {
            self.error([b"File already exists: ", &name[..]].concat());
        } else {
            match self.open(&name, Mode::Write) {
                Ok(f) => file = Some(OutFile::from_file(f)),
                Err(_) => {
                    let kind = if tmp.is_some() { " temporary" } else { "" };
                    self.error([format!("Error creating{kind} file: ").as_bytes(), &name[..]].concat());
                }
            }
        }
        Some(Output { created: file.is_some(), file, name: Some(name), pos: 0 })
    }

    /// Copy the resource fork of a file on macOS. (This isn't possible if the output file has
    /// no name.) Returns false if there was an error.
    fn copy_resource_fork(&mut self, from: &PStr, to: Option<&PStr>) -> bool {
        if !is_mac() {
            return true;
        }
        let fork = |name: &PStr| PStr::from([&name[..], b"/..namedfork/rsrc"].concat());
        let (from, to) = (fork(from), to.map(fork));
        if !std::fs::metadata(self.encode_file_name(&from)).is_ok_and(|m| m.len() > 0) {
            return true;
        }
        if self.w.del_group.get(&b"RSRC"[..]).is_some_and(|n| *n != 0) {
            self.vprint(0, "Deleting Mac OS resource fork\n");
            self.w.changed += 1;
            return true;
        }
        self.vprint(0, "Copying Mac OS resource fork\n");
        let err = match self.open(&from, Mode::Read) {
            Err(_) => Some("opening"),
            Ok(src) => match to.and_then(|to| self.open(&to, Mode::Write).ok()) {
                Some(dst) => {
                    let (src, dst) = (Raf::from_file(src), OutFile::from_file(dst));
                    let copied = copy_contents(&src, &dst).written == Written::Ok;
                    match (copied, dst.close()) {
                        (false, _) => Some("copying"),
                        (_, false) => Some("closing"),
                        _ => None,
                    }
                }
                None => {
                    // (this is normal if the destination filesystem isn't Mac OS)
                    self.warn("Error creating Mac OS resource fork");
                    None
                }
            },
        };
        !err.is_some_and(|e| self.error_minor(format!("Error {e} Mac OS resource fork"), true))
    }

    /// Close the output file and give it its final name. The file is deleted if it is of no
    /// use.
    fn close_output(&mut self, input: &Input, output: &mut Output, is_tmp: bool, mut result: i64) -> i64 {
        let Some(name) = output.name.clone() else { return result };
        // close file and set result to -1 if there was an error
        if output.file.as_ref().is_some_and(|f| !f.close()) && result != 0 {
            result = -1;
        }
        if result <= 0 {
            // erase the output file if we weren't successful
            self.unlink(&[name]);
            return result;
        }
        let Some(original) = input.name.clone().filter(|_| is_tmp) else { return result };
        // rename temporary file
        self.copy_file_attrs(&original, &name); // copy attributes to new file
        if !self.rename_file(&name, &original) {
            // some filesystems won't overwrite with 'rename', so try erasing original
            if self.unlink(std::slice::from_ref(&original)) == 0 {
                self.unlink(&[name]);
                self.error("Error renaming temporary file");
                return 0;
            }
            if !self.rename_file(&name, &original) {
                self.error("Error renaming temporary file after deleting original");
                return 0;
            }
        }
        // the output file should now have the name of the original infile
        output.name = Some(original);
        result
    }

    // ---- contents ---------------------------------------------------------------------

    /// Rewrite the contents of a file, trying all types that it may have.
    fn write_contents(&mut self, input: &Input, out: &OutFile, out_pos: i64) -> Contents {
        let raf = &input.raf;
        let in_pos = raf.tell();
        self.raf = Some(raf.clone());
        let mut dir = DirInfo::from_raf(raf);
        dir.out_file = Some(out.clone());
        let header = raf.read(filetype::TEST_LEN);
        let mut seek_ok = raf.seek(in_pos, 0);
        let mut written = Written::WrongFormat;
        let mut wrong_type = false;
        let mut file_type = None;
        let mut types = input.types.iter().peekable();
        while seek_ok {
            let Some(t) = types.next() else { break };
            file_type = Some(t.clone());
            // do quick test to see if this is the right file type
            if !header.is_empty() && filetype::matches_magic(t, &header) == Some(false) {
                if types.peek().is_some() {
                    continue;
                }
                wrong_type = true;
                break;
            }
            written = self.write_type(t, input, &mut dir, out);
            // all done unless we got the wrong type
            if matches!(written, Written::Ok | Written::WriteError) || types.peek().is_none() {
                break;
            }
            // seek back to original position in files for next try
            seek_ok = raf.seek(in_pos, 0);
            if out.with_mem(|d| d.truncate(out_pos as usize)).is_none() {
                out.seek(0, 0);
            }
        }
        // print file format errors
        if matches!(written, Written::WrongFormat | Written::NotSupported) {
            let err = if seek_ok {
                self.format_error(input, written, wrong_type, &header)
            } else {
                Some("Error seeking in file".into())
            };
            if let Some(e) = err {
                self.error(e);
            }
        }
        Contents { written, file_type, is_empty: header.is_empty() }
    }

    /// Rewrite the contents of a file as a specific type.
    fn write_type(&mut self, file_type: &PStr, input: &Input, dir: &mut DirInfo, out: &OutFile) -> Written {
        // save file type in member variable
        self.file_type = file_type.clone();
        match self.path.first_mut() {
            Some(p) => *p = file_type.clone(),
            None => self.path.push(file_type.clone()),
        }
        dir.parent = Some(file_type.clone());
        // determine which directories we must write for this file type
        self.init_write_dirs(&file_type.to_text(), None, None);
        match &file_type[..] {
            b"JPEG" | b"EXV" => self.write_jpeg(dir).into(),
            b"TIFF" => {
                // disallow writing of some TIFF-based RAW images:
                if filetype::is_write_disabled(b"TIFF", &input.tiff_type) == Some(true) {
                    return Written::NotSupported;
                }
                if input.tiff_type == "FFF" {
                    // (see https://exiftool.org/forum/index.php?topic=10848.0)
                    self.error_minor("Phocus may not properly update previews of edited FFF images", true);
                }
                dir.parent = Some(input.tiff_type.clone());
                self.call_process_sub("Image::ExifTool::ProcessTIFF", dir).into()
            }
            b"EXIF" => {
                // go through WriteDirectory so block writes, etc are handled
                let Some(exif) = get_tag_table("Image::ExifTool::Exif::Main") else {
                    return Written::WrongFormat;
                };
                let write = find_code("Image::ExifTool::WriteTIFF");
                match self.write_directory_with(dir, exif, Some(&write)) {
                    Some(d) if out.write(&d) => Written::Ok,
                    Some(_) => Written::WriteError,
                    None => Written::WrongFormat,
                }
            }
            _ => match writer_name(file_type) {
                Some(sub) => self.call_process_sub(&sub, dir).into(),
                None if *file_type == "ORF" || *file_type == "RAW" => {
                    self.call_process_sub("Image::ExifTool::ProcessTIFF", dir).into()
                }
                None => Written::NotSupported, // we don't write this type of file
            },
        }
    }

    /// Error message if no writer could handle the file. This is `None` if there is an error
    /// message already.
    fn format_error(&self, input: &Input, written: Written, wrong_type: bool, header: &[u8]) -> Option<PStr> {
        // (these are writable in general, but not this kind)
        let is_tiff = self.file_type == "TIFF" && !wrong_type;
        let file_type = match &input.file_type {
            _ if written == Written::NotSupported && is_tiff => &input.tiff_type,
            Some(t) => t,
            None => return Some("Writing of this type of file is not supported".into()),
        };
        if written == Written::NotSupported {
            // get specific type of file from extension
            let name = input.name.as_ref().filter(|n| filetype::get_file_type(n).is_some());
            let ext = name.map(|n| filetype::get_file_extension(n).unwrap_or_default());
            return Some(format!("Writing of {} files is not yet supported", ext.as_ref().unwrap_or(file_type)).into());
        }
        if self.has_error() {
            None // existing error message will do
        } else if *file_type == "RAW" {
            Some("Writing this type of RAW file is not supported".into())
        } else if wrong_type {
            let tiff_type = if *file_type == "TIFF" { &input.tiff_type } else { file_type };
            let expected = input.ext.as_ref().filter(|e| !e.is_empty()).unwrap_or(tiff_type);
            // do a quick check to see what this file looks like
            let found = filetype::tested_types().find(|t| filetype::matches_magic(t, header) == Some(true));
            let found = found.map_or(String::new(), |t| format!(" (looks more like a {t})"));
            Some(format!("Not a valid {expected}{found}").into())
        } else {
            Some("Format error in file".into())
        }
    }

    /// Check what has been written. Returns 1 if everything is good, 0 if there was any error,
    /// -1 for a write error.
    fn check_contents(&mut self, contents: &Contents, out: &OutFile, new_type: Option<&PStr>) -> i64 {
        match contents.written {
            Written::Ok => {}
            Written::WriteError => return -1,
            Written::WrongFormat | Written::NotSupported => return 0,
        }
        // don't return success code if any error occurred
        if let (Some(new), Some(t)) = (new_type, &contents.file_type) {
            if t != new && !filetype::get_file_types(new, false).contains(t) {
                self.error(format!("Can't create {new} file from {t}"));
                return 0;
            }
        }
        if out.tell() == 0 && !self.has_error() {
            // don't write a file with zero length
            if contents.is_empty {
                self.error("Nothing to write");
            } else {
                let t = contents.file_type.clone().unwrap_or_else(|| "<unk>".into());
                self.error(format!("Can't delete all meta information from {t} file"));
            }
        }
        i64::from(!self.has_error())
    }
}

/// Copy a file as it is.
fn copy_contents(raf: &Raf, out: &OutFile) -> Contents {
    let mut written = Written::Ok;
    loop {
        let data = raf.read(BLOCK);
        if data.is_empty() {
            break;
        }
        if !out.write(&data) {
            written = Written::WriteError;
            break;
        }
    }
    Contents { written, file_type: None, is_empty: true }
}

/// Name of the subroutine that writes a type of file, after loading its module.
fn writer_name(file_type: &PStr) -> Option<String> {
    let entry = pdata!("Writer.pl/writableType").lookup(file_type)?;
    let text = |n: Option<crate::data::Node>| n.map(|n| n.to_pstr().to_text().into_owned()).filter(|s| !s.is_empty());
    let (module, func) = match entry.kind() {
        Kind::List => (text(entry.at(0)), text(entry.at(1))),
        _ => (text(Some(entry)), None),
    };
    let module = module.unwrap_or_else(|| file_type.to_text().into_owned());
    let func = func.unwrap_or_else(|| format!("Process{file_type}"));
    require(&format!("Image::ExifTool::{module}"));
    Some(format!("Image::ExifTool::{module}::{func}"))
}
