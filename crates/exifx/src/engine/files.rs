// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the file system.

use super::raf::Raf;
use super::ExifTool;
use crate::perl::PStr;
use std::fs::File;
use std::io;
use std::path::PathBuf;

/// How a file is opened.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Read,
    Write,
    /// Read and write an existing file.
    Update,
    Append,
}

/// Path for a file name, which can have any encoding.
pub fn path(name: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(name))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(name).into_owned())
    }
}

/// Name of a path as a byte string.
pub fn path_bytes(p: &std::path::Path) -> PStr {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PStr::from(p.as_os_str().as_bytes())
    }
    #[cfg(not(unix))]
    {
        PStr::from(p.to_string_lossy())
    }
}

/// The text of an error as Perl shows it for `$!` ("No such file or directory").
pub fn errno_text(e: &io::Error) -> String {
    #[cfg(unix)]
    if let Some(n) = e.raw_os_error() {
        // SAFETY: strerror returns a valid C string for any number
        let s = unsafe { std::ffi::CStr::from_ptr(libc::strerror(n)) };
        return s.to_string_lossy().into_owned();
    }
    e.to_string()
}

/// `SplitFileName($file)`: directory (without trailing slash) and name.
///
/// @perl Image::ExifTool::SplitFileName
pub fn split_file_name(file: &PStr) -> (PStr, PStr) {
    let _ = file;
    (PStr::EMPTY, file.clone()) // TODO(port)
}

impl ExifTool {
    /// `$self->Open($file, $mode)`
    ///
    /// @perl Image::ExifTool::Open
    pub fn open(&mut self, name: &PStr, mode: Mode) -> io::Result<File> {
        let mut o = File::options();
        match mode {
            Mode::Read => o.read(true),
            Mode::Write => o.write(true).create(true).truncate(true),
            Mode::Update => o.read(true).write(true),
            Mode::Append => o.append(true).create(true),
        };
        o.open(path(name)) // TODO(port)
    }

    /// Open a file for reading.
    pub fn open_raf(&mut self, name: &PStr) -> io::Result<Raf> {
        self.open(name, Mode::Read).map(Raf::from_file)
    }

    /// `$self->Exists($file)`
    ///
    /// @perl Image::ExifTool::Exists
    pub fn exists(&mut self, name: &PStr) -> bool {
        path(name).exists() // TODO(port)
    }

    /// `$self->IsDirectory($file)`
    ///
    /// @perl Image::ExifTool::IsDirectory
    pub fn is_directory(&mut self, name: &PStr) -> bool {
        path(name).is_dir()
    }

    /// `$self->CreateDirectory($file)`: create the directory for a file if necessary.
    /// Returns true if a directory was created.
    ///
    /// @perl Image::ExifTool::CreateDirectory
    pub fn create_directory(&mut self, file: &PStr) -> Result<bool, PStr> {
        let _ = file;
        Ok(false) // TODO(port)
    }
}
