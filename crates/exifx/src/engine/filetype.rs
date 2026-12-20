// SPDX-License-Identifier: GPL-3.0-or-later
//! File types: identification by extension and contents.

use crate::perl::PStr;

/// `GetFileExtension($name)`: upper case extension of a file name.
///
/// @perl Image::ExifTool::GetFileExtension
pub fn get_file_extension(name: &[u8]) -> Option<PStr> {
    let i = name.iter().rposition(|&b| b == b'.')?;
    let ext = name[i + 1..].to_ascii_uppercase();
    match &ext[..] {
        b"" => None,
        // convert TIF extension to TIFF because we use the
        // extension for the file type tag of TIFF images
        b"TIF" => Some("TIFF".into()),
        _ => Some(ext.into()),
    }
}

/// `GetFileType($file)` in list context: types that a file with this name may have.
/// With `any`, also types that aren't supported (`GetFileType($file, 0)`).
///
/// @perl Image::ExifTool::GetFileType
pub fn get_file_types(file: &[u8], any: bool) -> Vec<PStr> {
    let _ = (file, any);
    Vec::new() // TODO(port)
}

/// `GetFileType($file)` in scalar context.
pub fn get_file_type(file: &[u8]) -> Option<PStr> {
    get_file_types(file, false).into_iter().next()
}

/// `GetFileType($file, 1)`: description of the type of a file.
pub fn get_file_description(file: &[u8]) -> Option<PStr> {
    let _ = file;
    None // TODO(port)
}

/// `GetFileType()`: extensions of all supported file types.
pub fn supported_extensions() -> Vec<PStr> {
    Vec::new() // TODO(port)
}

/// `CanWrite($file)`: `Some(true)` if the type of the file can be written, `None` if
/// it isn't recognized.
///
/// @perl Image::ExifTool::CanWrite
pub fn can_write(file: &[u8]) -> Option<bool> {
    let _ = file;
    None // TODO(port)
}

/// `CanCreate($file)`
///
/// @perl Image::ExifTool::CanCreate
pub fn can_create(file: &[u8]) -> Option<bool> {
    let _ = file;
    None // TODO(port)
}

/// Does the start of a file match the magic number of a file type? `None` if there
/// is no magic number for it.
pub fn matches_magic(file_type: &str, start: &[u8]) -> Option<bool> {
    let _ = (file_type, start);
    None // TODO(port)
}
