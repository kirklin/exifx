// SPDX-License-Identifier: GPL-3.0-or-later
//! Additional XMP namespaces (XMP2.pl): SEAL signatures, and Camera Raw defaults.

use super::xmp::{found_xmp, process_xmp, Attrs};
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::{get_tag_table, Table};
use crate::engine::tag::{Groups, TagInfo};
use crate::engine::ExifTool;
use crate::perl::PStr;
use std::rc::Rc;

crate::subs! { "Image::ExifTool::XMP" =>
    Process ProcessSEAL = process_seal;
    Init Init_crd = init_crd;
}

/// `FoundSEAL($et, $tagTablePtr, \@props, $val, \%attrs)`: a property of a SEAL record was
/// found.
///
/// @perl Image::ExifTool::XMP::FoundSEAL
fn found_seal(et: &mut ExifTool, table: Table, props: &[PStr], val: &PStr, attrs: Option<&Attrs>) -> i64 {
    // remove 'seal' container property from name
    let props = match props {
        [first, rest @ ..] if *first == "seal" => rest,
        _ => props,
    };
    found_xmp(et, table, props, val, attrs)
}

/// `ProcessSEAL($et, $dirInfo, $tagTablePtr)`: read a SEAL record, which is a single XML element
/// with its values in attributes.
///
/// @perl Image::ExifTool::XMP::ProcessSEAL
pub fn process_seal(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    dir.xmp_opts.get_or_insert_default().found_proc = Some(found_seal);
    process_xmp(et, dir, table)
}

/// `Init_crd($tagTablePtr)`: the table of the camera raw defaults has the same tags as the one of
/// the camera raw settings.
///
/// @perl Image::ExifTool::XMP::Init_crd
fn init_crd(table: Table) {
    let Some(crs) = get_tag_table("Image::ExifTool::XMP::crs") else { return };
    for id in crs.keys() {
        let Some(crs_info) = crs.info(&id) else { continue };
        let info = TagInfo::clone(&crs_info);
        if let Some(g) = crs_info.groups() {
            info.set_groups(Rc::new(Groups::new(Some("XMP".into()), Some("XMP-crd".into()), g.get(2))));
        }
        table.insert(id, info.into_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_raw_defaults() {
        let crd = get_tag_table("Image::ExifTool::XMP::crd").unwrap();
        let crs = get_tag_table("Image::ExifTool::XMP::crs").unwrap();
        assert_eq!(crd.keys(), crs.keys());
        let info = crd.info("ToneCurve").unwrap();
        assert!(info.table() == Some(crd) && info.has("Avoid"));
        assert_eq!((info.name(), info.list()), ("ToneCurve".into(), Some("Seq".into())));
        assert!(crs.info("ToneCurve").is_some_and(|t| t.table() == Some(crs) && !t.has("Avoid")));
    }

    #[test]
    fn seal() {
        let mut et = ExifTool::new();
        let xml = r#"<seal seal="1" ka="rsa" kv='2' b="F~S,s~f" d="a.org" s="QUJD+/=="/>"#;
        let table = get_tag_table("Image::ExifTool::XMP::SEAL").unwrap();
        assert_eq!(process_seal(&mut et, &mut DirInfo::from_data(xml), table), 1);
        for (tag, val) in [
            ("SEALVersion", "1"),
            ("KeyAlgorithm", "rsa"),
            ("KeyVersion", "2"),
            ("ByteRange", "F~S,s~f"),
            ("Domain", "a.org"),
            ("Signature", "QUJD+/=="),
        ] {
            assert_eq!(et.value.get(tag.as_bytes()).map(|v| v.to_text()).as_deref(), Some(val), "{tag}");
        }
    }
}
