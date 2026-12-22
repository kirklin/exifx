// SPDX-License-Identifier: GPL-3.0-or-later
//! Additional XMP namespaces: SEAL signatures, and Camera Raw defaults.

use super::xmp::{found_xmp, process_xmp, Attrs};
use crate::engine::ExifTool;
use crate::engine::dirinfo::DirInfo;
use crate::engine::table::Table;
use crate::value::Str;

/// A property of a SEAL record was found.
fn found_seal(et: &mut ExifTool, table: Table, props: &[Str], val: &Str, attrs: Option<&Attrs>) -> i64 {
    // remove 'seal' container property from name
    let props = match props {
        [first, rest @ ..] if *first == "seal" => rest,
        _ => props,
    };
    found_xmp(et, table, props, val, attrs)
}

/// Read a SEAL record, which is a single XML element
/// with its values in attributes.
pub fn process_seal(et: &mut ExifTool, dir: &mut DirInfo, table: Table) -> i64 {
    dir.xmp_opts.get_or_insert_default().found_proc = Some(found_seal);
    process_xmp(et, dir, table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::table::table;

    #[test]
    fn camera_raw_defaults() {
        let crd = table("XMP::crd");
        let crs = table("XMP::crs");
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
        assert_eq!(process_seal(&mut et, &mut DirInfo::from_data(xml), table("XMP::SEAL")), 1);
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
