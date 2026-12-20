// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `GeoTiff.pm`: geographic information in TIFF images.

use crate::engine::binary::{format_size, get16u, read_value};
use crate::engine::dirinfo::Parms;
use crate::engine::table::{table, Table};
use crate::engine::value::ValueType;
use crate::engine::ExifTool;
use crate::perl::PStr;
use crate::{pdata, rx};

crate::subs! { "Image::ExifTool::GeoTiff" =>
}

/// Data blocks with GeoTIFF information.
struct Blocks {
    directory: PStr,
    doubles: Option<PStr>,
    ascii: Option<PStr>,
}

/// `ProcessGeoTiff($et)`: extract tags from the GeoTIFF blocks that were found in an IFD.
/// The byte order must be set before calling this function.
///
/// @perl Image::ExifTool::GeoTiff::ProcessGeoTiff
pub fn process_geotiff(et: &mut ExifTool) {
    let dir = et.get_value("GeoTiffDirectory", Some(ValueType::ValueConv));
    if !dir.truthy() {
        return;
    }
    // avoid re-processing if another EXIF directory is found
    let done = et.get("DidGeoTiff");
    if done.is_ref() && done.addr() == dir.addr() {
        return;
    }
    et.set("DidGeoTiff", dir.clone());

    let mut block = |name: &str| et.get_value(name, Some(ValueType::ValueConv)).defined().map(|v| v.data());
    let blocks =
        Blocks { directory: dir.data(), doubles: block("GeoTiffDoubleParams"), ascii: block("GeoTiffAsciiParams") };
    let len = blocks.directory.len() as i64;
    if len >= 8 && len >= 8 * (get16u(&blocks.directory, 6) + 1) {
        process_directory(et, &blocks);
    } else {
        et.warn("Bad GeoTIFF directory");
    }
    // extract block tags only if requested
    if !et.options.request_all.truthy() {
        for name in ["GeoTiffDirectory", "GeoTiffDoubleParams", "GeoTiffAsciiParams"] {
            if !et.req_tag_lookup.contains(name.to_ascii_lowercase().as_bytes()) {
                et.delete_tag(&name.into());
            }
        }
    }
}

/// Extract the tags listed in the directory.
fn process_directory(et: &mut ExifTool, blocks: &Blocks) {
    let dir = &blocks.directory;
    let entries = get16u(dir, 6);
    let has_verbose = et.options.verbose.truthy();
    if has_verbose {
        et.indent.push_str("| ");
        et.verbose_dir("GeoTiff", Some(entries), None);
    }
    // generate version number tag (not a real GeoTiff tag)
    let table = table("GeoTiff::Main");
    if let Some(info) = et.get_tag_info(table, 1) {
        et.found_tag(&info, format!("{}.{}.{}", get16u(dir, 0), get16u(dir, 2), get16u(dir, 4)));
    }
    for i in 0..entries {
        process_entry(et, table, blocks, i);
    }
    if has_verbose {
        et.indent.truncate(et.indent.len().saturating_sub(2));
    }
}

/// Extract one tag of the directory.
fn process_entry(et: &mut ExifTool, table: Table, blocks: &Blocks, index: i64) {
    let dir = &blocks.directory;
    let pt = 8 * (index + 1);
    let tag = get16u(dir, pt);
    let Some(info) = et.get_tag_info(table, tag) else { return };
    let loc = get16u(dir, pt + 2);
    let mut count = get16u(dir, pt + 4);
    let mut offset = get16u(dir, pt + 6);
    let Some(format) = pdata!("GeoTiff.pm/geoTiffFormat").lookup_int(loc).map(|n| n.text()) else {
        et.warn(format!("Unknown GeoTiff location ({loc}) for {}", info.name()));
        return;
    };
    let data = match format {
        "double" => blocks.doubles.as_ref(), // in the double parms
        "string" => blocks.ascii.as_ref(),   // in the ASCII parms
        _ => {
            // in the GeoTiffDirectory data
            if loc == 0 {
                // value is stored in the offset
                count = 1; // (implied by location of 0)
                offset = (pt + 6) / 2; // offset of the "offset" value
            }
            Some(dir)
        }
    };
    let size = format_size(format);
    let Some(data) = data.filter(|d| d.len() as i64 >= size * (offset + count)) else {
        et.warn(format!("Missing {format} data for {}", info.name()));
        return;
    };
    offset *= size;
    let mut val = read_value(data, offset, format, Some(count), Some(data.len() as i64 - offset));
    // remove trailing terminator (NULL or '|') from string value
    if format == "string" {
        if let Some(s) = rx!(r"(\0|\|)$").replace(&val.to_pstr(), |_| PStr::EMPTY) {
            val = s.into();
        }
    }
    if et.options.verbose.truthy() {
        let parms = Parms {
            table: Some(table),
            index: Some(index),
            format: Some(format.into()),
            count: Some(count),
            value: Some(val.clone()),
            ..Parms::at(data, offset, count * size)
        };
        et.verbose_info(Some(&tag.into()), Some(&info), &parms);
    }
    et.found_tag(&info, val);
}
