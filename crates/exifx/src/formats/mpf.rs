// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `MPF.pm`: Multi-Picture Format information.

use crate::engine::dirinfo::DirInfo;
use crate::engine::raf::Raf;
use crate::engine::registry::find_code;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::value::ValueType;
use crate::engine::ExifTool;
use crate::groups;
use crate::perl::{PStr, Sv};

/// Extract all MP images. This is called when the Composite tags are built.
///
/// @perl Image::ExifTool::MPF::ExtractMPImages
fn extract_mp_images(et: &mut ExifTool) {
    let embedded = et.options.extract_embedded.truthy();
    let mut did_preview = false;
    for i in 1.. {
        // run through MP images in the same order they were extracted
        let xtra = format!(" ({i})");
        let more = et.raw_value(format!("MPImageStart{xtra}")).is_defined();
        let xtra = if more { &xtra[..] } else { "" };
        let mut get = |name: &str| et.get_value(format!("{name}{xtra}"), Some(ValueType::ValueConv));
        let (offset, len) = (get("MPImageStart"), get("MPImageLength"));
        if offset.truthy() && len.truthy() {
            let kind = get("MPImageType").to_int();
            extract_mp_image(et, i, xtra, offset, len, kind & 0x0f_0000 == 0x01_0000, &mut did_preview, embedded);
        }
        if !more {
            break;
        }
    }
}

fn extract_mp_image(
    et: &mut ExifTool,
    i: i64,
    xtra: &str,
    offset: Sv,
    len: Sv,
    is_thumb: bool,
    did_preview: &mut bool,
    embedded: bool,
) {
    let mut tag = format!("MPImage{i}");
    // store first "Large Thumbnail" as a PreviewImage
    if !*did_preview && is_thumb {
        tag = "PreviewImage".into();
        *did_preview = true;
    }
    let save_binary = et.options.binary.clone();
    if embedded {
        et.options.binary = 1.into();
    }
    let base = offset.to_int();
    let extract = find_code("Image::ExifTool::Exif::ExtractImage");
    let val = et.call_code(&extract, &mut [Sv::Et, offset, len, Sv::str(&tag)]);
    if embedded {
        et.options.binary = save_binary;
    }
    let Some(val) = val.ok().and_then(Sv::defined) else { return };
    let extra = table("Extra");
    if !extra.contains(&tag[..]) {
        let info = TagInfo::new(&tag);
        info.set_groups(groups!(0 => "Composite", 1 => "Composite", 2 => "Preview"));
        add_tag_to_table(extra, &tag[..], info, false);
    }
    let start = PStr::from(format!("MPImageStart{xtra}"));
    let mut group = |family| Some(et.get_group(&start, family)).filter(|g| !g.is_empty());
    let (g0, g1) = (group(0), group(1));
    et.found_tag_in(&tag[..], val.clone(), g0, g1);
    // extract information from MP images if ExtractEmbedded option used
    if embedded {
        let old_base = std::mem::replace(&mut et.base, base);
        et.doc_num = i.into();
        et.extract_embedded(Raf::from_data(val.data()));
        et.doc_num = Sv::Undef;
        et.base = old_base;
    }
}

/// Process MP Entry list.
///
/// @perl Image::ExifTool::MPF::ProcessMPImageList
fn process_mp_image_list(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    let num = dir.len() / 16; // (16 bytes per MP Entry)
    dir.dir_len = Some(16);
    let mut success = 0;
    let old_group = et.set_group1.clone();
    for i in 1..=num {
        et.set_group1 = Some(format!("+{i}").into());
        success = et.process_binary_data(dir, table);
        dir.dir_start = Some(dir.start() + 16);
    }
    et.set_group1 = old_group;
    success
}

crate::subs! { "Image::ExifTool::MPF" =>
    Process ProcessMPImageList = process_mp_image_list;
    Val ExtractMPImages = |et, _| { extract_mp_images(et); Sv::Undef };
}
