// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Writer.pl`: setting new values and rewriting files.

use super::fixup::FixupRef;
use super::new_value::NvRef;
use crate::engine::binary::{byte_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::extract::Source;
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::table::{table, Table};
use crate::engine::tag::{TagId, TagRef};
use crate::engine::value::ValueType;
use crate::engine::{addr, EtHandle, ExifTool, FxIndexMap};
use crate::data::Node;
use crate::pdata;
use crate::perl::{CodeRef, Hv, PStr, Sv};

/// Options of [`ExifTool::set_new_value`].
#[derive(Clone, Default)]
pub struct SetOpts {
    /// `Type`: form of the value. The default depends on the `PrintConv` option.
    pub ty: Option<ValueType>,
    /// `AddValue`: add to a list of existing values instead of replacing them.
    pub add_value: i64,
    /// `DelValue`: delete this value from a list, delete a tag only if it has this value,
    /// or shift a time.
    pub del_value: i64,
    /// `Group`: family 0 or 1 group name.
    pub group: Option<PStr>,
    /// `Replace`: what to do with new values set before (0, 1 or 2).
    pub replace: Option<i64>,
    /// `Protected`: bit mask of protections to ignore.
    pub protected: i64,
    /// `EditOnly`: only change existing tags.
    pub edit_only: bool,
    /// `EditGroup`: only change existing groups.
    pub edit_group: bool,
    /// `Shift`: shift the value (0, 1 or -1).
    pub shift: Option<i64>,
    /// `NoFlat`: treat flattened tags as unsafe.
    pub no_flat: bool,
    /// `NoShortcut`: don't look up shortcut tags.
    pub no_shortcut: bool,
    /// `ProtectSaved`: keep new values with a save count greater than this.
    pub protect_saved: Option<i64>,
    /// `IgnorePermanent`: ignore attempts to delete a permanent tag.
    pub ignore_permanent: bool,
    /// `Fixup`: pointers in maker notes that are set as a block.
    pub fixup: Option<FixupRef>,
}

/// Argument of [`ExifTool::set_new_values_from_file`].
#[derive(Clone)]
pub enum SetArg {
    /// Tag to copy: "TAG", "-TAG", "DST<SRC", "SRC>DST", "TAG=VALUE"...
    Tag(PStr),
    /// Options for the tags that follow.
    Opts(SetOpts),
}

/// Where [`ExifTool::write_info`] writes.
pub enum Dest {
    /// Replace the input file.
    Overwrite,
    /// File name.
    Path(PStr),
    /// Open file or memory.
    Out(OutFile),
}

impl ExifTool {
    /// `$self->SetNewValue($tag, $value, %options)`: set the new value of a tag. The value
    /// may be a list; undef deletes the tag. Returns the number of tags set, and an error
    /// message if something went wrong.
    ///
    /// @perl Image::ExifTool::SetNewValue
    pub fn set_new_value(
        &mut self,
        tag: impl AsRef<[u8]>,
        value: impl Into<Sv>,
        opts: &SetOpts,
    ) -> (i64, Option<PStr>) {
        let _ = (tag.as_ref(), value.into(), opts);
        (0, Some("Writing isn't implemented yet".into())) // TODO(port)
    }

    /// `$self->SetNewValue()`: forget all new values.
    pub fn clear_new_values(&mut self) {
        // TODO(port)
    }

    /// `$self->SetNewValuesFromFile($file, @tags)`: copy tags from another file. Returns
    /// the information that was set, with an Error or Warning if something went wrong.
    ///
    /// @perl Image::ExifTool::SetNewValuesFromFile
    pub fn set_new_values_from_file(&mut self, src: impl Into<Source>, tags: &[SetArg]) -> Info {
        let _ = (src.into(), tags);
        Info::new() // TODO(port)
    }

    /// `$self->SetNewValuesFromFile($exifTool, @tags)`: copy tags that were read with another
    /// object. Returns the same as [`ExifTool::set_new_values_from_file`].
    pub fn set_new_values_from(&mut self, src: &mut ExifTool, tags: &[SetArg]) -> Info {
        let _ = (src, tags);
        Info::new() // TODO(port)
    }

    /// `$self->GetNewValues($tag)`: raw new values of a tag.
    ///
    /// @perl Image::ExifTool::GetNewValue
    pub fn get_new_values(&mut self, tag: impl AsRef<[u8]>) -> Vec<Sv> {
        let _ = tag.as_ref();
        Vec::new() // TODO(port)
    }

    /// `$self->CountNewValues()`: number of new values, and how many of them don't require
    /// rewriting the file.
    ///
    /// @perl Image::ExifTool::CountNewValues
    pub fn count_new_values(&mut self) -> (i64, i64) {
        (0, 0) // TODO(port)
    }

    /// `$self->SaveNewValues()`: returns how often the new values have been saved.
    ///
    /// @perl Image::ExifTool::SaveNewValues
    pub fn save_new_values(&mut self) -> i64 {
        0 // TODO(port)
    }

    /// `$self->RestoreNewValues()`
    ///
    /// @perl Image::ExifTool::RestoreNewValues
    pub fn restore_new_values(&mut self) {
        // TODO(port)
    }

    /// `$self->SetAlternateFile($group, $file)`: file for the tags of a family 8 group
    /// ("File1"). The name may contain tag names with a leading "$". Without a name, the
    /// file is no longer used. False if the group name isn't valid.
    ///
    /// @perl Image::ExifTool::SetAlternateFile
    pub fn set_alternate_file(&mut self, g8: &str, file: Option<&PStr>) -> bool {
        let digits = match g8.get(..4) {
            Some(s) if s.eq_ignore_ascii_case("file") => &g8[4..],
            _ => return false,
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let g8 = PStr::from(format!("File{digits}"));
        let Some(file) = file else {
            self.alt_exiftool.shift_remove(&g8);
            return true;
        };
        // keep the same file if already initialized (possibly has metadata extracted)
        let same = |h: &EtHandle| !file.contains(&b'$') && h.0.borrow().str("ALT_FILE") == *file;
        if !self.alt_exiftool.get(&g8).is_some_and(same) {
            let mut alt = ExifTool::new();
            alt.set("ALT_FILE", file);
            self.alt_exiftool.insert(g8, EtHandle::new(alt));
        }
        true
    }

    /// `$self->WriteInfo($infile, $outfile, $type)`: write the new values to a file.
    /// Returns 1 if the file was written, 2 if nothing changed, 0 if there was an error.
    /// Without a source, a new file is created.
    ///
    /// @perl Image::ExifTool::WriteInfo
    pub fn write_info(&mut self, src: Option<Source>, dst: Dest, file_type: Option<&str>) -> i64 {
        let _ = (src, dst, file_type);
        0 // TODO(port)
    }

    /// `$self->SetNewGroups(@groups)`: set the priority of groups for new tags. The
    /// default is used if none are given.
    ///
    /// @perl Image::ExifTool::SetNewGroups
    pub fn set_new_groups(&mut self, groups: &[&str]) {
        let groups: Vec<PStr> = if groups.is_empty() {
            pdata!("@ExifTool.pm/defaultWriteGroups").items().map(Node::to_pstr).collect()
        } else {
            groups.iter().map(|g| PStr::from(*g)).collect()
        };
        let n = groups.len() as i64;
        // set write priority (higher # is higher priority)
        let lc = |g: &PStr| PStr::from(g.to_ascii_lowercase());
        self.w.write_priority = groups.iter().zip(0..).map(|(g, i)| (lc(g), (n - i) * 10)).collect();
        self.w.write_priority.insert("file".into(), 500); // 'File' group is always written (Comment)
        self.w.write_priority.insert("composite".into(), 500); // 'Composite' group is always written
        self.w.write_groups = groups;
    }

    /// `$self->GetNewGroups()`
    ///
    /// @perl Image::ExifTool::GetNewGroups
    pub fn get_new_groups(&self) -> Vec<PStr> {
        self.w.write_groups.clone()
    }
}

/// Tag definitions by their ID.
pub type TagsById = FxIndexMap<TagId, TagRef>;

/// What the functions that write a format need to know about the new values.
impl ExifTool {
    /// `$self->GetNewTagInfoList($table)`: definitions of all tags that have a new value,
    /// in the order they were set. Only those of one table if it is given.
    ///
    /// @perl Image::ExifTool::GetNewTagInfoList
    pub fn get_new_tag_info_list(&self, table: Option<Table>) -> Vec<TagRef> {
        let _ = table;
        Vec::new() // TODO(port)
    }

    /// `$self->GetNewTagInfoHash(@tables)`: the same by tag ID, for one or more tables.
    ///
    /// @perl Image::ExifTool::GetNewTagInfoHash
    pub fn get_new_tag_info_hash(&self, tables: &[Table]) -> TagsById {
        let _ = tables;
        TagsById::default() // TODO(port)
    }

    /// `$self->GetAddDirHash($table, $parent)`: the tags of a table with a sub-directory
    /// that must be created, and those with one that must be edited (which includes the
    /// former). The default for the name of the parent directory is group 0 of the table.
    ///
    /// @perl Image::ExifTool::GetAddDirHash
    pub fn get_add_dir_hash(&mut self, table: Table, parent: Option<&PStr>) -> (TagsById, TagsById) {
        let _ = (table, parent);
        (TagsById::default(), TagsById::default()) // TODO(port)
    }

    /// `$self->GetNewValueHash($tagInfo, $writeGroup)`: the new value of a tag for a write
    /// group, or the first one if no group is given.
    ///
    /// @perl Image::ExifTool::GetNewValueHash
    pub fn get_new_value_hash(&self, tag: &TagRef, write_group: Option<&PStr>) -> Option<NvRef> {
        let _ = (tag, write_group);
        None // TODO(port)
    }

    /// `$self->IsOverwriting($nvHash, $val)`: 1 if the existing value of a tag should be
    /// replaced (or deleted), 0 if not, and -1 if that depends on the value, which wasn't
    /// given. A new value that is a shift is applied to the old value.
    ///
    /// @perl Image::ExifTool::IsOverwriting
    pub fn is_overwriting(&mut self, nv: &NvRef, val: Option<&Sv>) -> i64 {
        let _ = (nv, val);
        0 // TODO(port)
    }

    /// `$self->GetNewValue($nvHash)` in scalar context: the raw value to write, or `None`
    /// to delete the tag. Call it after [`ExifTool::is_overwriting`].
    pub fn get_new_value(&mut self, nv: &NvRef) -> Option<Sv> {
        self.get_new_value_list(nv).into_iter().next() // TODO(port)
    }

    /// `$self->GetNewValue($nvHash)` in list context: all raw values to write.
    pub fn get_new_value_list(&mut self, nv: &NvRef) -> Vec<Sv> {
        let _ = nv;
        Vec::new() // TODO(port)
    }

    /// `$self->GetNewValue('Name', \$nvHash)` for a tag of the Extra table, such as
    /// "CanonVRD": the raw value to write, and the entry it comes from.
    pub fn get_new_extra(&mut self, name: &str) -> (Option<Sv>, Option<NvRef>) {
        let tag = table("Extra").info(name);
        let nv = tag.and_then(|t| self.get_new_value_hash(&t, None));
        (nv.as_ref().and_then(|nv| self.get_new_value(nv)), nv)
    }

    /// `$$self{NEW_VALUE}{$tagInfo}`: is there a new value for a tag (or is it deleted)?
    pub fn has_new_value(&self, tag: &TagRef) -> bool {
        self.w.new_value.contains_key(&addr(tag))
    }

    /// Same as [`ExifTool::has_new_value`] for a tag of the Extra table.
    pub fn has_new_extra(&self, name: &str) -> bool {
        table("Extra").info(name).is_some_and(|t| self.has_new_value(&t))
    }

    /// `$self->InitWriteDirs($fileType, $preferredGroup, $altGroup)`: find out which
    /// directories must be edited or created in a type of file.
    pub fn init_write_dirs(&mut self, file_type: &str, preferred: Option<&str>, alt: Option<&str>) {
        let _ = (file_type, preferred, alt); // TODO(port)
    }

    /// Same as [`ExifTool::init_write_dirs`] with the parent of each directory: a name, a
    /// list of names, or undef.
    ///
    /// @perl Image::ExifTool::InitWriteDirs
    pub fn init_write_dirs_map(&mut self, dirs: &Hv, preferred: Option<&str>, alt: Option<&str>) {
        let _ = (dirs, preferred, alt); // TODO(port)
    }

    /// `$self->WriteDirectory($dirInfo, $table)`: the new data of a directory. It is empty
    /// if the directory is deleted or wasn't created, and `None` if it stays as it is.
    pub fn write_directory(&mut self, dir: &mut DirInfo, table: Table) -> Option<PStr> {
        self.write_directory_with(dir, table, None)
    }

    /// Same as [`ExifTool::write_directory`] with a specific function to write it.
    ///
    /// @perl Image::ExifTool::WriteDirectory
    pub fn write_directory_with(&mut self, dir: &mut DirInfo, table: Table, proc: Option<&CodeRef>) -> Option<PStr> {
        let _ = (dir, table, proc);
        None // TODO(port)
    }

    /// `$self->SetPreferredByteOrder($default)`: set the byte order for new information, and
    /// return it.
    ///
    /// @perl Image::ExifTool::SetPreferredByteOrder
    pub fn set_preferred_byte_order(&mut self, default: Option<Order>) -> Order {
        let _ = default;
        byte_order() // TODO(port)
    }

    /// `$self->IsRawType()`: 1 if the file being written is a RAW image, 2 for CR3 files, 0
    /// for others.
    ///
    /// @perl Image::ExifTool::IsRawType
    pub fn is_raw_type(&self) -> i64 {
        0 // TODO(port)
    }

    /// `$self->WriteTrailerBuffer($trailInfo, $outfile)`: write the trailers which
    /// `process_trailers` has collected. False if there was a write error.
    ///
    /// @perl Image::ExifTool::WriteTrailerBuffer
    pub fn write_trailer_buffer(&mut self, trailer: &DirInfo, out: &OutFile) -> bool {
        let _ = (trailer, out);
        true // TODO(port)
    }

    /// `$self->AddNewTrailers($trailPt, @types)`: add trailers that are written as a block to
    /// some data ("CanonVRD", "CanonDR4"; all if no types are given). `None` if there is
    /// nothing to write.
    ///
    /// @perl Image::ExifTool::AddNewTrailers
    pub fn add_new_trailers(&mut self, data: Option<PStr>, types: &[&str]) -> Option<PStr> {
        let _ = types;
        data // TODO(port)
    }
}

/// Which side of [`copy_block`] failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyError {
    Read,
    Write,
}

/// `CopyBlock($raf, $outfile, $size)`: copy data from the current position of a file.
///
/// @perl Image::ExifTool::CopyBlock
pub fn copy_block(raf: &Raf, out: &OutFile, size: i64) -> Result<(), CopyError> {
    let mut left = size;
    while left > 0 {
        let n = left.min(65536);
        let data = raf.read_exact(n).ok_or(CopyError::Read)?;
        if !out.write(&data) {
            return Err(CopyError::Write);
        }
        left -= n;
    }
    Ok(())
}

crate::subs! { "Image::ExifTool" =>
}
