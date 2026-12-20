// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Writer.pl`: setting new values and rewriting files.

use crate::engine::extract::Source;
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::engine::value::ValueType;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};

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
    /// ("File1"). False if the group name isn't valid.
    ///
    /// @perl Image::ExifTool::SetAlternateFile
    pub fn set_alternate_file(&mut self, g8: &str, file: Option<&PStr>) -> bool {
        let _ = (g8, file);
        false // TODO(port)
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
        let _ = groups; // TODO(port)
    }

    /// `$self->GetNewGroups()`
    ///
    /// @perl Image::ExifTool::GetNewGroups
    pub fn get_new_groups(&self) -> Vec<PStr> {
        Vec::new() // TODO(port)
    }
}

crate::subs! { "Image::ExifTool" =>
}
