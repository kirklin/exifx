// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of `iWork.pm`: files of Apple Pages, Numbers and Keynote since iWork '09, which are
//! ZIP archives.

use super::xmp::{unescape_xml, Attrs, ParseOpts};
use super::zip::{handle_member, Zip};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{add_tag_to_table, table, Table};
use crate::engine::tag::TagInfo;
use crate::engine::ExifTool;
use crate::perl::pstr::index;
use crate::perl::{PStr, Sv};
use crate::{pdata, rx};

/// Generate a tag ID for this XML tag.
///
/// @perl Image::ExifTool::iWork::GetTagID
fn get_tag_id(props: &[PStr]) -> Option<PStr> {
    let (first, last) = (props.first()?, props.last()?);
    if rx!(r"^\w+:ID$").is_match(last) {
        return None; // ignore ID tags
    }
    let tag = rx!(r"^.*?:(.*)").captures(first).map_or_else(|| first.clone(), |c| c.pstr(1));
    Some(tag).filter(|t| t.truthy())
}

/// Handle an XML property found by the XMP parser. Returns 1 if a valid tag was found.
///
/// @perl Image::ExifTool::iWork::FoundTag
fn found_tag(et: &mut ExifTool, table: Table, props: &[PStr], val: &PStr, _: Option<&Attrs>) -> i64 {
    if props.is_empty() {
        return 0;
    }
    let verbose = et.verbose();
    if verbose > 1 {
        et.vprint(0, [b"  | - Tag '", &props.join(&b'/')[..], b"'\n"].concat());
    }
    // un-escape XML character entities
    let val = unescape_xml(val);
    // convert from UTF8 to ExifTool Charset
    let val = et.decode(&val, "UTF8");
    let Some(tag) = get_tag_id(props) else { return 0 };

    // add any unknown tags to table
    if !table.contains(&tag) {
        if verbose != 0 {
            et.vprint(0, [b"  [adding ", &tag[..], b"]\n"].concat());
        }
        let mut name = tag.to_vec();
        if let Some(c) = name.first_mut() {
            c.make_ascii_uppercase();
        }
        add_tag_to_table(table, &tag, TagInfo::new(name), false);
    }
    // save the tag
    et.handle_tag(table, &tag, val);
    1
}

/// Try to determine the file type from the names of the files. If the index file had to be
/// read, it is returned with its name.
fn find_type(zip: &mut Zip) -> (Option<&'static str>, Option<(PStr, PStr)>) {
    let types = pdata!("iWork.pm/iWorkType");
    // read the index file
    if let Some(&i) = zip.members_matching(rx!(r"^index\.(xml|apxl)$")).first() {
        let Ok(data) = zip.contents(i) else { return (None, None) };
        let root = rx!(r"^\s*<\?xml version=[^<]+<(\w+:\w+)"; "s").captures(&data);
        let file_type = root.and_then(|c| types.lookup(&c[1])).map(|n| n.text());
        return (file_type, Some((zip.members()[i].name().clone(), data)));
    }
    let Some(&i) = zip.members_matching(rx!(r"(?i)^.*\.(pages|numbers|key)/Index.*")).first() else {
        return (None, None);
    };
    let ext = rx!(r"\.(pages|numbers|key)"; "i").captures(zip.members()[i].name()).map(|c| c[1].to_ascii_uppercase());
    (ext.and_then(|e| types.lookup(e)).map(|n| n.text()), None)
}

/// The "metadata" section of an XML index file, as an XML file of its own.
fn metadata_section(data: &[u8]) -> Option<PStr> {
    let start = rx!(r"<(\w+):metadata>").captures(data)?;
    let end_tag = [b"</", &start[1], b":metadata>"].concat();
    let end = index(data, &end_tag, start.end())? + end_tag.len();
    Some([b"<?xml version=\"1.0\"?>", &data[start.end()..end]].concat().into())
}

/// Extract information from an iWork file. Upon entry to this routine, the file type has
/// already been verified as ZIP.
///
/// @perl Image::ExifTool::iWork::Process_iWork
pub fn process_iwork(et: &mut ExifTool, zip: &mut Zip) {
    // trust type given by file extension if available
    let ext = et.file_ext.clone().unwrap_or_default();
    let mut file_type = pdata!("iWork.pm/iWorkType").lookup(&ext).map(|n| n.text());
    let mut index_file = None;
    if file_type.is_none() {
        (file_type, index_file) = find_type(zip);
    }
    let file_type = file_type.unwrap_or("ZIP"); // assume ZIP by default
    et.set_file_type_to(Some(file_type), pdata!("iWork.pm/mimeType").lookup(file_type).map(|n| n.text()), None);

    for i in 0..zip.len() {
        // get filename of this ZIP member
        let file = zip.members()[i].name().clone();
        et.vprint(0, [b"File: ", &file[..], b"\n"].concat());
        // set the document number and extract ZIP tags
        et.doc_num = Sv::from(i + 1);
        handle_member(et, &zip.members()[i]);

        // process only the index XML and JPEG thumbnail/preview files
        let used = rx!(r"^(index\.(xml|apxl)|QuickLook/Thumbnail\.jpg|[^/]+/preview(-micro|-web)?.jpg)$"; "i");
        if !used.is_match(&file) {
            continue;
        }
        // get the file contents if necessary
        let data = match &mut index_file {
            // use the index file we already loaded
            // (after the metadata was extracted from it, only this is left)
            Some((name, data)) if *name == file => {
                let whole = data.clone();
                *data = if metadata_section(&whole).is_some() { PStr::EMPTY } else { whole.clone() };
                whole
            }
            _ => match zip.contents(i) {
                Ok(data) => data,
                Err(_) => {
                    et.warn([b"Error extracting ", &file[..]].concat());
                    continue;
                }
            },
        };
        // extract JPEG as PreviewImage (should only be QuickLook/Thumbnail.jpg)
        if file.ends_with(b".jpg") {
            let tag = match rx!(r"preview-(\w+)").captures(&file) {
                Some(c) if &c[1] == b"web" => "OtherImage",
                Some(_) => "ThumbnailImage",
                None => "PreviewImage",
            };
            et.found_tag(tag, Sv::new_ref(Sv::bin(data)));
            continue;
        }
        // process "metadata" section of XML index file
        let Some(data) = metadata_section(&data) else { continue };
        let mut dir = DirInfo {
            dir_start: None,
            xmp_opts: Some(ParseOpts { found_proc: Some(found_tag), ..ParseOpts::default() }),
            ..DirInfo::from_data(data)
        };
        et.process_directory(&mut dir, table("iWork::Main"));
    }
    et.doc_num = Sv::Undef;
}

crate::subs! { "Image::ExifTool::iWork" =>
}
