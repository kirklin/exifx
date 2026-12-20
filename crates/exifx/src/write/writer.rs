// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Writer.pl`: setting new values and rewriting files.

use super::fixup::FixupRef;
pub use super::new_value::TagsById;
use crate::data::Node;
use crate::engine::extract::Source;
use crate::engine::info::Info;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::value::ValueType;
use crate::engine::{EtHandle, ExifTool};
use crate::pdata;
use crate::perl::PStr;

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
