// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `XMP.pm`.

crate::subs! { "Image::ExifTool::XMP" =>
}

use crate::engine::table::Table;
use crate::perl::PStr;

/// `EscapeXML($str)`
///
/// @perl Image::ExifTool::XMP::EscapeXML
pub fn escape_xml(s: &PStr) -> PStr {
    s.clone() // TODO(port)
}

/// `RegisterNamespace($table)`: add the namespace of a table to the lookups, and make
/// the `NAMESPACE` of the table a string.
///
/// @perl Image::ExifTool::XMP::RegisterNamespace
pub fn register_namespace(table: Table) {
    let _ = table; // TODO(port)
}
