// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `SonyIDC.pm`: information of the Sony Image Data Converter, which may include a
//! preview image for each version of the edited image.

use super::exif::image::extract_image;
use crate::engine::table::{add_tag_to_table, table};
use crate::engine::value::ValueType;
use crate::engine::ExifTool;
use crate::perl::{PStr, Sv};
use crate::{groups, rx, taginfo};

/// Extract all IDC preview images. Returns the image of the main SonyIDC directory for the
/// "IDCPreviewImage" tag, if there is one.
///
/// @perl Image::ExifTool::SonyIDC::ExtractPreviews
fn extract_previews(et: &mut ExifTool) -> Option<PStr> {
    let mut preview = None;
    // loop through all available IDC preview images in the order they were found
    // (the key of the tag that was extracted last has no number)
    let start_key = |n: &str| format!("IDCPreviewStart{n}");
    let mut copies: Vec<String> = Vec::new();
    for i in 1.. {
        let number = format!(" ({i})");
        if !et.raw_value(&start_key(&number)).is_defined() {
            break;
        }
        copies.push(number);
    }
    if et.raw_value("IDCPreviewStart").is_defined() {
        copies.push(String::new());
    }
    for number in copies {
        // run through IDC preview images in the same order they were extracted
        let key = PStr::from(start_key(&number));
        let offset = et.get_value(&key, Some(ValueType::ValueConv));
        let len = et.get_value(format!("IDCPreviewLength{number}"), Some(ValueType::ValueConv));
        if !offset.truthy() || !len.truthy() {
            break;
        }
        // get stack version from number in group 1 name
        let group1 = et.get_group(&key, 1);
        let Some(version) = rx!(r"(\d+)$").captures(&group1).map(|m| m.pstr(1)) else {
            preview = extract_image(et, &offset, &len, Some("IDCPreviewImage"));
            continue;
        };
        let tag = format!("IDCPreviewImage{version}");
        let extra = table("Extra");
        if !extra.contains(tag.as_str()) {
            let info = taginfo! {
                "Name" => tag.as_str(),
                "Groups" => groups!(0 => "Composite", 1 => "Composite", 2 => "Preview"),
            };
            add_tag_to_table(extra, tag.as_str(), info, false);
        }
        let image = extract_image(et, &offset, &len, Some(&tag));
        let groups = (et.get_group(&key, 0), et.get_group(&key, 1));
        et.found_tag_in(tag.as_str(), image.map_or(Sv::Undef, Sv::bin), Some(groups.0), Some(groups.1));
    }
    preview
}

crate::subs! { "Image::ExifTool::SonyIDC" =>
    Val ExtractPreviews = |et, _| extract_previews(et).map_or(Sv::Undef, Sv::bin);
}
