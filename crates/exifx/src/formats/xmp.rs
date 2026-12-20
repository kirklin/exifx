// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `XMP.pm`.

crate::subs! { "Image::ExifTool::XMP" =>
}

use crate::engine::raf::Raf;
use crate::engine::table::Table;
use crate::engine::ExifTool;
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

/// `ScanForXMP($et, $raf)`: find XMP anywhere in a file. Returns true if there is any.
///
/// @perl Image::ExifTool::XMP::ScanForXMP
pub fn scan_for_xmp(et: &mut ExifTool, raf: &Raf) -> bool {
    let _ = (et, raf);
    false // TODO(port)
}
