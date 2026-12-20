// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `CaptureOne.pm`: Capture One EIP and COS files. EIP is a ZIP archive with an image
//! (IIQ or TIFF) and some settings files (COS), which are XML.

use super::xmp::{unescape_xml, Attrs, ParseOpts};
use super::zip::{handle_member, Zip};
use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::{Conv, TagInfo};
use crate::engine::ExifTool;
use crate::perl::{tr, PStr, Sv};
use crate::{groups, rx};
use std::collections::HashSet;

/// Handle the attributes of a COS element: use K and V for the name and value of the property.
///
/// @perl Image::ExifTool::CaptureOne::HandleCOSAttrs
fn handle_cos_attrs(names: &mut Vec<PStr>, attrs: &mut Attrs, prop: &mut PStr, val: &mut PStr) -> bool {
    let (Some(k), Some(v)) = (attrs.get(&b"K"[..]).cloned(), attrs.get(&b"V"[..]).cloned()) else { return false };
    if !val.is_empty() {
        return false;
    }
    *prop = k;
    *val = v;
    // remove these attributes from the list
    let is_used = |name: &PStr| name == "K" || name == "V";
    names.retain(|name| !is_used(name));
    attrs.retain(|name, _| !is_used(name));
    true
}

/// Handle a COS property found by the XMP parser.
///
/// @perl Image::ExifTool::CaptureOne::FoundCOS
fn found_cos(et: &mut ExifTool, table: Table, props: &[PStr], val: &PStr, _: Option<&Attrs>) -> i64 {
    let tag = props.last().cloned().unwrap_or_default();
    if !table.contains(&tag) {
        et.vprint(0, [b"  | [adding ", &tag[..], b"]\n"].concat());
        if tag.is_empty() {
            return 0;
        }
        let mut name = tag.to_vec();
        if let Some(c) = name.first_mut() {
            c.make_ascii_uppercase();
        }
        let info = TagInfo::new(tag.clone());
        // try formatting any tag with "Date" in the name as a date
        // (shouldn't affect non-date tags)
        if rx!(r"Date(?![a-z])").is_match(&tr::keep(&name, b"-_a-zA-Z0-9")) {
            info.set_groups(groups!(2 => "Time"));
            info.set_value_conv(Some(Conv::expr("Image::ExifTool::XMP::ConvertXMPDate($val,1)")));
            info.set_print_conv(Some(Conv::expr("$self->ConvertDateTime($val)")));
        }
        add_tag_to_table(table, &tag, info, false);
    }
    // convert from UTF8 to ExifTool Charset
    let val = et.decode(val, "UTF8");
    // un-escape XML character entities
    et.handle_tag(table, &tag, unescape_xml(&val));
    0
}

/// Extract information from a COS file. Returns 0 if this isn't a valid XML file.
///
/// @perl Image::ExifTool::CaptureOne::ProcessCOS
fn process_cos(et: &mut ExifTool, dir: &mut DirInfo, _: Table) -> i64 {
    // process using XMP module, but override handling of attributes and tags
    dir.xmp_opts = Some(ParseOpts { attr_proc: Some(handle_cos_attrs), found_proc: Some(found_cos) });
    et.process_directory(dir, table("CaptureOne::Main"))
}

/// Get the names of the files to process from the manifest with the highest version number
/// (empty if there is no image).
fn read_manifest(zip: &mut Zip) -> HashSet<PStr> {
    let mut files = HashSet::new();
    // (any better ideas?)
    let manifests = zip.members_matching(rx!(r"^manifest\d*.xml$"));
    let last = manifests.into_iter().reduce(|a, b| {
        if zip.members()[a].name() > zip.members()[b].name() { a } else { b }
    });
    let Some(Ok(data)) = last.map(|i| zip.contents(i)) else { return files };
    let mut found_image = false;
    for c in rx!(r"<(RawPath|SettingsPath)>(.*?)</\1>"; "s").captures_iter(&data) {
        let file = c.pstr(2);
        if let Some(c) = rx!(r"\.(cos|iiq|jpe?g|tiff?)$"; "i").captures(&file) {
            found_image |= !c[1].eq_ignore_ascii_case(b"cos");
            files.insert(file); // process this file
        }
    }
    // ignore manifest unless it contained a valid image
    if !found_image {
        files.clear();
    }
    files
}

/// Extract information from a Capture One EIP file. Upon entry to this routine, the file type
/// has already been verified.
///
/// @perl Image::ExifTool::CaptureOne::ProcessEIP
pub fn process_eip(et: &mut ExifTool, zip: &mut Zip) {
    et.set_file_type_to(Some("EIP"), None, None);
    // get file names from the manifest file
    let parse_files = read_manifest(zip);

    // extract meta information from embedded files
    for i in 0..zip.len() {
        // get filename of this ZIP member
        let file = zip.members()[i].name().clone();
        et.vprint(0, [b"File: ", &file[..], b"\n"].concat());
        // set the document number and extract ZIP tags
        et.doc_num = Sv::from(i + 1);
        handle_member(et, &zip.members()[i]);
        let used = if parse_files.is_empty() {
            // reading the manifest didn't work, so look for image files in the
            // root directory and .cos files in the CaptureOne directory
            rx!(r"^([^/]+\.(iiq|jpe?g|tiff?)|CaptureOne/.*\.cos)$"; "i").is_match(&file)
        } else {
            parse_files.contains(&file)
        };
        if !used {
            continue;
        }
        // extract the contents of the file
        // Note: this could use a LOT of memory here for RAW images...
        let Ok(data) = zip.contents(i) else {
            et.warn([b"Error extracting ", &file[..]].concat());
            continue;
        };
        if rx!(r"\.cos$"; "i").is_match(&file) {
            // process Capture One Settings files
            process_cos(et, &mut DirInfo { dir_start: None, ..DirInfo::from_data(data) }, Table::none());
        } else {
            // set HtmlDump error if necessary because it doesn't work with embedded files
            if let Some(dump) = &mut et.html_dump {
                dump.error = Some("Sorry, can't dump images embedded in ZIP files".into());
            }
            // process IIQ, JPEG and TIFF images
            et.extract_embedded(Raf::from_data(data));
        }
    }
    et.doc_num = Sv::Undef;
}

crate::subs! { "Image::ExifTool::CaptureOne" =>
    Process ProcessCOS = process_cos;
}
