// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `XISF.pm`: Extensible Image Serialization Format images of PixInsight.

use super::xmp::{process_xmp, Attrs, ParseOpts};
use crate::engine::binary::{get32u, set_order, Order};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{table, Table};
use crate::engine::ExifTool;
use crate::perl::{Hv, PStr, Sv};
use crate::rx;

crate::subs! { "Image::ExifTool::XISF" =>
    Process ProcessXISF = process_xisf;
}

/// Handle properties in XISF metadata structures, which have their name and value in
/// attributes: `<Property id="XISF:CreatorOS" type="String" value="Linux"/>`. Returns true if
/// the value was changed.
///
/// @perl Image::ExifTool::XISF::HandleXISFAttrs
fn handle_xisf_attrs(names: &mut Vec<PStr>, attrs: &mut Attrs, prop: &mut PStr, val: &mut PStr) -> bool {
    // use "id" as the tag name, "value" as the value, and ignore "type"
    let Some(id) = attrs.get(b"id".as_slice()) else { return false };
    *prop = id.strip_prefix(b"XISF:").map_or_else(|| id.clone(), PStr::from); // remove XISF namespace
    let value = attrs.get(b"value".as_slice()).cloned();
    names.retain(|name| {
        let used = matches!(name.as_bytes(), b"id" | b"value" | b"type");
        if used {
            attrs.shift_remove(name);
        }
        !used
    });
    match value {
        Some(value) => {
            *val = value;
            true
        }
        None => false,
    }
}

/// Read information in a XISF document.
///
/// @perl Image::ExifTool::XISF::ProcessXISF
fn process_xisf(et: &mut ExifTool, dir: &mut DirInfo, _table: Table) -> i64 {
    let Some(raf) = dir.raf.clone() else { return 0 };
    let Some(start) = raf.read_exact(16).filter(|b| b.starts_with(b"XISF0100")) else { return 0 };
    et.set_file_type();
    set_order(Order::Little);
    let Some(header) = raf.read_exact(get32u(&start, 8)) else {
        et.warn("Error reading XISF header");
        return 1;
    };
    et.found_tag("XML", &header);
    let ignored: Hv = ["xisf", "Metadata", "Property"].map(|name| (name.into(), Sv::Int(1))).into_iter().collect();
    let mut dir = DirInfo {
        data_pt: Some(header),
        xmp_opts: Some(ParseOpts { attr_proc: Some(handle_xisf_attrs), ..ParseOpts::default() }),
        ..DirInfo::default()
    }
    .with("IgnoreProp", Sv::hash(ignored));
    process_xmp(et, &mut dir, table("XISF::Main"));

    let geometry = et.raw_value("ImageGeometry").to_pstr();
    if geometry.truthy() {
        // (Perl keeps empty values at the end when the result is assigned to 3 variables)
        let parts = rx!(":").split(&geometry, 4);
        for (i, tag) in ["ImageWidth", "ImageHeight", "NumPlanes"].into_iter().enumerate() {
            et.found_tag(tag, parts.get(i).map_or(Sv::Undef, Sv::from));
        }
    }
    1
}
