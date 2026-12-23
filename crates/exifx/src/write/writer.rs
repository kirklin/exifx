// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `Writer.pl`: setting new values and rewriting files.

use super::fixup::FixupRef;
use crate::tables;
pub use super::new_value::TagsById;
use crate::engine::out::OutFile;
use crate::engine::raf::Raf;
use crate::engine::value::ValueType;
use crate::engine::{EtHandle, ExifTool};
use crate::value::Str;
use std::fs::File;
use std::path::Path;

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
    pub group: Option<Str>,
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
    Tag(Str),
    /// Options for the tags that follow.
    Opts(SetOpts),
}

/// Where [`ExifTool::write_info`] writes.
pub enum Dest {
    /// Replace the file that is read.
    Overwrite,
    /// To a new file with this name ("-" for the standard output). It must not exist.
    Path(Str),
    /// To an open file or to memory.
    Out(OutFile),
}

impl From<&str> for SetArg {
    fn from(tag: &str) -> SetArg {
        SetArg::Tag(tag.into())
    }
}
impl From<String> for SetArg {
    fn from(tag: String) -> SetArg {
        SetArg::Tag(tag.into())
    }
}
impl From<Str> for SetArg {
    fn from(tag: Str) -> SetArg {
        SetArg::Tag(tag)
    }
}
impl From<SetOpts> for SetArg {
    fn from(opts: SetOpts) -> SetArg {
        SetArg::Opts(opts)
    }
}

/// A string or path is the name of a file.
impl From<&str> for Dest {
    fn from(name: &str) -> Dest {
        Dest::Path(name.into())
    }
}
impl From<String> for Dest {
    fn from(name: String) -> Dest {
        Dest::Path(name.into())
    }
}
impl From<Str> for Dest {
    fn from(name: Str) -> Dest {
        Dest::Path(name)
    }
}
impl From<&Path> for Dest {
    fn from(path: &Path) -> Dest {
        Dest::Path(path.as_os_str().as_encoded_bytes().into())
    }
}
impl From<OutFile> for Dest {
    fn from(out: OutFile) -> Dest {
        Dest::Out(out)
    }
}
impl From<File> for Dest {
    fn from(file: File) -> Dest {
        Dest::Out(OutFile::from_file(file))
    }
}

impl ExifTool {
    /// `SetAlternateFile`: file for the tags of a family 8 group
    /// ("File1"). The name may contain tag names with a leading "$". Without a name, the
    /// file is no longer used. False if the group name isn't valid.
    pub fn set_alternate_file(&mut self, g8: &str, file: Option<&Str>) -> bool {
        crate::engine::binary::init_order();
        let digits = match g8.get(..4) {
            Some(s) if s.eq_ignore_ascii_case("file") => &g8[4..],
            _ => return false,
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let g8 = Str::from(format!("File{digits}"));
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

    /// `SetNewGroups`: set the priority of groups for new tags. The
    /// default is used if none are given.
    pub fn set_new_groups(&mut self, groups: &[&str]) {
        let groups: Vec<Str> = if groups.is_empty() {
            tables::general::DEFAULT_WRITE_GROUPS.iter().map(|g| Str::from(*g)).collect()
        } else {
            groups.iter().map(|g| Str::from(*g)).collect()
        };
        let n = groups.len() as i64;
        // set write priority (higher # is higher priority)
        let lc = |g: &Str| Str::from(g.to_ascii_lowercase());
        self.w.write_priority = groups.iter().zip(0..).map(|(g, i)| (lc(g), (n - i) * 10)).collect();
        self.w.write_priority.insert("file".into(), 500); // 'File' group is always written (Comment)
        self.w.write_priority.insert("composite".into(), 500); // 'Composite' group is always written
        self.w.write_groups = groups;
    }

    /// `GetNewGroups`
    pub fn get_new_groups(&self) -> Vec<Str> {
        self.w.write_groups.clone()
    }
}

/// Which side of [`copy_block`] failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyError {
    Read,
    Write,
}

/// `CopyBlock`: copy data from the current position of a file.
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
